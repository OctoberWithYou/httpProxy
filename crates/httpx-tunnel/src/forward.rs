//! 目标转发器：对单个 `REQUEST` 用 hyper 1 HTTP/1.1 + tokio-rustls 直连实例固定目标。
//!
//! 约定（architecture §9.6 / protocol.md §6）：
//! - 每次请求建立独立 TCP（必要时 TLS）连接，不池化、不重试、不自动重定向/解压/添加
//!   `Accept-Encoding`、`User-Agent`、`X-Forwarded-*`；
//! - 上游请求行使 origin-form：`request.uri()` 直接设为保留原始 `%xx` 大小写、点段、`//`、空 query
//!   的 `raw_target`（非 `/` 开头时前补 `/`，`*` 除外），由 hyper 原样序列化到请求行；连接目标是
//!   实例固定的 `targetHost:targetPort`（不解析 URI 中的 authority）；`Host` 头按
//!   `TargetSpec::authority()` 设置（默认端口省略、IPv6 加方括号）；
//! - 目标连接预算（`targetConnectTimeoutMs`）共享覆盖 TCP 建连与 TLS 握手，但失败按发生阶段
//!   分类：TCP 建连超时→`ConnectTimeout`（下游 504）；TCP 已建立后的 TLS 握手超时或握手/证书
//!   错误→`Tls`（下游 502）；TLS 之后的 hyper HTTP/1 握手超时/错误→`Protocol`（下游 502）。
//!   等待目标响应头受 `targetResponseHeaderTimeoutMs` 约束（超时→`ResponseTimeout`，下游 504）；
//!   目标响应头含 `text/event-stream` 时返回 SSE 响应（响应体交给调用方流式读取），否则完整
//!   收集响应体后返回；
//! - 失败统一分类为 [`TargetFailure`]（映射 `ABORT` code / `TARGET_RESULT.errorKind`），
//!   错误文本不含请求头/请求体/令牌。

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use http::header::{CONTENT_TYPE, HOST};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Uri};
use http_body_util::{BodyExt, Full};
use httpx_proto::{AbortCode, ErrorKind, HeaderField, RequestMsg, ServerAuthOk};
use httpx_tls::{build_target_tls_config, server_name};
use httpx_types::{TargetScheme, TargetSpec};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

/// 目标转发失败分类（`AfterHeaders` 用于已收到响应头后的普通响应体读取失败）。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TargetFailure {
    /// 目标连接被拒/DNS/网络不可达。
    #[error("target unreachable: {0}")]
    Unreachable(String),
    /// 目标 TCP 建立连接（尚未 established）超过 `targetConnectTimeoutMs`；仅用于 TCP connect 阶段。
    #[error("target connect timed out")]
    ConnectTimeout,
    /// 等待目标响应头超过 `targetResponseHeaderTimeoutMs`。
    #[error("target response header timed out")]
    ResponseTimeout,
    /// 目标 HTTPS 在 TCP 已建立后的 TLS 握手超时，或握手/证书校验失败（下游 502）。
    #[error("target TLS error: {0}")]
    Tls(String),
    /// 目标 HTTP 协议错误（TLS 之后的 HTTP/1 握手超时/错误、连接在响应头前异常关闭/畸形响应）。
    #[error("target protocol error: {0}")]
    Protocol(String),
    /// 已收到响应头后读取普通响应体失败（status/已收字节/duration 供 TARGET_RESULT 使用）。
    #[error("target body interrupted after headers (status {status}, {response_bytes} bytes received): {message}")]
    AfterHeaders {
        /// 已收到的目标状态码。
        status: u16,
        /// 中断前已收到的响应体字节数。
        response_bytes: u64,
        /// 从开始转发到失败的毫秒数。
        duration_ms: u64,
        /// 底层错误摘要。
        message: String,
    },
    /// 客户端收到无法处理的 `REQUEST`（非法方法、rawTarget 非 UTF-8/非法 URI、非法头）。
    #[error("invalid request for forwarding: {0}")]
    InvalidRequest(String),
    /// 本地内部错误（TLS 配置/超时参数等）。
    #[error("internal forwarder error: {0}")]
    Internal(String),
}

impl TargetFailure {
    /// 对应的 `ABORT.code`。
    pub fn abort_code(&self) -> AbortCode {
        match self {
            Self::Unreachable(_) => AbortCode::TargetUnreachable,
            Self::ConnectTimeout => AbortCode::TargetConnectTimeout,
            Self::ResponseTimeout => AbortCode::TargetResponseTimeout,
            Self::Tls(_) => AbortCode::TargetTlsError,
            Self::Protocol(_) => AbortCode::TargetProtocolError,
            Self::AfterHeaders { .. } => AbortCode::TargetFailedAfterHeaders,
            Self::InvalidRequest(_) => AbortCode::RequestInvalid,
            Self::Internal(_) => AbortCode::Internal,
        }
    }

    /// 对应的 `TARGET_RESULT.errorKind`（protocol §6.6）。
    pub fn error_kind(&self) -> ErrorKind {
        match self {
            Self::Unreachable(_) => ErrorKind::Unreachable,
            Self::ConnectTimeout => ErrorKind::ConnectTimeout,
            Self::ResponseTimeout => ErrorKind::ResponseTimeout,
            Self::Tls(_) => ErrorKind::Tls,
            Self::Protocol(_) => ErrorKind::Protocol,
            Self::AfterHeaders { .. } => ErrorKind::Protocol,
            Self::InvalidRequest(_) => ErrorKind::None,
            Self::Internal(_) => ErrorKind::Internal,
        }
    }

    /// `ABORT.message` 使用的简短诊断（≤256 字节，不含任何秘密）。
    pub fn abort_message(&self) -> String {
        let text = self.to_string();
        truncate_utf8(&text, 256)
    }
}

/// 截断到最多 `max` 字节且保持 UTF-8 边界；用于 `ABORT`/`TARGET_RESULT` 诊断消息。
fn truncate_utf8(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_owned()
}

/// 目标转发成功结果。
pub enum TargetResponse {
    /// 普通响应：已完整收集响应体（未做内容解码/改写）。
    Normal {
        /// 目标 HTTP 状态码。
        status: u16,
        /// 目标响应头（原始多值）。
        headers: Vec<HeaderField>,
        /// 完整响应体。
        body: Bytes,
        /// 目标侧耗时毫秒。
        duration_ms: u64,
    },
    /// SSE 响应：响应头已到，响应体由调用方逐帧读取并转为 `SSE_CHUNK`。
    Sse {
        /// 目标 HTTP 状态码。
        status: u16,
        /// 目标响应头（原始多值）。
        headers: Vec<HeaderField>,
        /// hyper 响应体（读取 Data 帧）。
        body: Incoming,
        /// hyper 连接驱动守卫；丢弃时 abort 驱动任务并关闭底层连接（取消目标请求）。
        connection: ConnectionGuard,
    },
}

/// 持有 hyper 连接驱动任务；Drop 时 abort（响应体取消/超时/完成后关闭连接）。
///
/// 内含 `JoinHandle`，不实现 `Clone`。正常收集完普通响应体后 Drop 它释放连接；SSE 响应中
/// 它随 `TargetResponse::Sse` 存活到响应体读完或被取消（Drop 即取消目标请求）。
pub struct ConnectionGuard {
    handle: tokio::task::JoinHandle<()>,
}

impl std::fmt::Debug for TargetResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Normal {
                status,
                headers,
                body,
                duration_ms,
            } => formatter
                .debug_struct("TargetResponse::Normal")
                .field("status", status)
                .field("headers_len", &headers.len())
                .field("body_len", &body.len())
                .field("duration_ms", duration_ms)
                .finish(),
            Self::Sse {
                status,
                headers,
                connection,
                ..
            } => formatter
                .debug_struct("TargetResponse::Sse")
                .field("status", status)
                .field("headers_len", &headers.len())
                .field("connection", connection)
                .finish_non_exhaustive(),
        }
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

impl std::fmt::Debug for ConnectionGuard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ConnectionGuard")
            .field("finished", &self.handle.is_finished())
            .finish()
    }
}

/// 目标转发器（`Clone` 廉价：仅 `TargetSpec`、超时与可选 HTTPS `ClientConfig`）。
#[derive(Clone)]
pub struct TargetForwarder {
    target: TargetSpec,
    connect_timeout: Duration,
    response_header_timeout: Duration,
    tls_config: Option<Arc<rustls::ClientConfig>>,
}

impl TargetForwarder {
    /// 构造转发器；HTTPS 目标在此预构建 rustls `ClientConfig`（native roots 或 `insecure` 危险
    /// verifier，ALPN `http/1.1`）。构建失败返回 [`TargetFailure::Tls`]/[`TargetFailure::Internal`]。
    pub fn new(
        target: TargetSpec,
        connect_timeout: Duration,
        response_header_timeout: Duration,
    ) -> Result<Self, TargetFailure> {
        let tls_config = match target.scheme {
            TargetScheme::Http => None,
            TargetScheme::Https => {
                let config = build_target_tls_config(&target.host, target.tls_insecure)
                    .map_err(|err| TargetFailure::Tls(err.to_string()))?;
                Some(Arc::new(config))
            }
        };
        Ok(Self {
            target,
            connect_timeout,
            response_header_timeout,
            tls_config,
        })
    }

    /// 按 `SERVER_AUTH_OK` 快照构造转发器（客户端连接运行期使用）。
    pub fn from_auth_ok(auth_ok: &ServerAuthOk) -> Result<Self, TargetFailure> {
        let scheme = match auth_ok.target_scheme {
            httpx_proto::TargetScheme::Http => TargetScheme::Http,
            httpx_proto::TargetScheme::Https => TargetScheme::Https,
        };
        let target = TargetSpec::new(
            scheme,
            auth_ok.target_host.clone(),
            auth_ok.target_port,
            auth_ok.target_tls_insecure,
        );
        Self::new(
            target,
            Duration::from_millis(u64::from(auth_ok.target_connect_timeout_ms)),
            Duration::from_millis(u64::from(auth_ok.target_response_header_timeout_ms)),
        )
    }

    /// 当前转发目标（只读）。
    pub fn target(&self) -> &TargetSpec {
        &self.target
    }

    /// 转发一个 `REQUEST`（完整缓冲的请求体）：普通响应整包返回，SSE 返回响应体流。
    ///
    /// 取消语义：调用方 Drop 本 future 会取消进行中的连接/握手/请求；SSE 响应体通过
    /// [`ConnectionGuard`] 在 Drop 时关闭底层连接（取消目标请求）。
    pub async fn forward(&self, request: &RequestMsg) -> Result<TargetResponse, TargetFailure> {
        let started = Instant::now();
        let target = &self.target;

        let raw_target = std::str::from_utf8(&request.raw_target).map_err(|_| {
            TargetFailure::InvalidRequest("rawTarget is not valid UTF-8".to_owned())
        })?;
        // hyper 1 的 http1 客户端按 `req.uri()` 原样写成请求行；上游源站要求 origin-form，因此这里
        // 只把 raw_target 本身解析为 Uri（不拼 scheme/authority），连接目标由 TCP 连接决定，Host
        // 头单独按 TargetSpec::authority() 设置。`%xx` 大小写、点段、`//`、空 query 均原样上线。
        let origin_form = if raw_target == "*" {
            "*".to_owned()
        } else if raw_target.starts_with('/') {
            raw_target.to_owned()
        } else {
            format!("/{raw_target}")
        };
        let uri = Uri::try_from(origin_form.as_str())
            .map_err(|err| TargetFailure::InvalidRequest(format!("invalid request URI: {err}")))?;
        let method = Method::from_bytes(request.method.as_bytes())
            .map_err(|err| TargetFailure::InvalidRequest(format!("invalid method: {err}")))?;

        // 预算：TCP 建连与 TLS 握手共享 `targetConnectTimeoutMs` deadline；分类按阶段，
        // TCP 建连超时→ConnectTimeout（504），TCP 已建立后的 TLS 握手超时/失败→Tls（502）。
        let connect_deadline = tokio::time::Instant::now() + self.connect_timeout;
        let tcp = match tokio::time::timeout_at(
            connect_deadline,
            TcpStream::connect((target.host.as_str(), target.port)),
        )
        .await
        {
            Err(_elapsed) => return Err(TargetFailure::ConnectTimeout),
            Ok(Err(err)) => return Err(TargetFailure::Unreachable(err.to_string())),
            Ok(Ok(stream)) => stream,
        };

        let stream: Box<dyn IoStream> = match &self.tls_config {
            None => Box::new(tcp),
            Some(config) => {
                let server_name =
                    server_name(&target.host).map_err(|err| TargetFailure::Tls(err.to_string()))?;
                let connector = TlsConnector::from(Arc::clone(config));
                match tokio::time::timeout_at(connect_deadline, connector.connect(server_name, tcp))
                    .await
                {
                    // TCP 已 established：握手未在共享预算内完成属于 TLS 阶段失败（下游 502
                    // TARGET_TLS_ERROR），不得归为 TCP connect timeout（504）。
                    Err(_elapsed) => {
                        return Err(TargetFailure::Tls(
                            "TLS handshake timed out after TCP connect".to_owned(),
                        ))
                    }
                    Ok(Err(err)) => return Err(TargetFailure::Tls(err.to_string())),
                    Ok(Ok(tls_stream)) => Box::new(tls_stream),
                }
            }
        };

        // TLS 之后的 hyper HTTP/1 客户端握手不等待目标响应；其超时/错误属于协议/内部错误
        // （下游 502），不归 TCP ConnectTimeout，也不占用响应头超时语义。
        let handshake_deadline = tokio::time::Instant::now() + self.connect_timeout;
        let (mut sender, conn) = match tokio::time::timeout_at(
            handshake_deadline,
            hyper::client::conn::http1::handshake(TokioIo::new(stream)),
        )
        .await
        {
            Err(_elapsed) => {
                return Err(TargetFailure::Protocol(
                    "HTTP/1 handshake with target timed out".to_owned(),
                ))
            }
            Ok(Err(err)) => return Err(TargetFailure::Protocol(err.to_string())),
            Ok(Ok(pair)) => pair,
        };
        let guard = ConnectionGuard {
            handle: tokio::spawn(async move {
                let _ = conn.await;
            }),
        };

        let mut builder = Request::builder().method(method).uri(uri);
        {
            let headers = builder.headers_mut().ok_or_else(|| {
                TargetFailure::Internal("failed to build request headers".to_owned())
            })?;
            for field in &request.headers {
                let name = HeaderName::from_bytes(&field.name).map_err(|err| {
                    TargetFailure::InvalidRequest(format!("invalid header name: {err}"))
                })?;
                for value in &field.values {
                    let value = HeaderValue::from_bytes(value).map_err(|err| {
                        TargetFailure::InvalidRequest(format!("invalid header value: {err}"))
                    })?;
                    headers.append(name.clone(), value);
                }
            }
            let host = HeaderValue::from_str(&target.authority())
                .map_err(|err| TargetFailure::Internal(format!("invalid Host authority: {err}")))?;
            headers.insert(HOST, host);
        }
        let hyper_request = builder
            .body(Full::new(request.body.clone()))
            .map_err(|err| TargetFailure::InvalidRequest(err.to_string()))?;

        let response = match tokio::time::timeout(
            self.response_header_timeout,
            sender.send_request(hyper_request),
        )
        .await
        {
            Err(_elapsed) => return Err(TargetFailure::ResponseTimeout),
            Ok(Err(err)) => return Err(TargetFailure::Protocol(err.to_string())),
            Ok(Ok(response)) => response,
        };
        let status = response.status().as_u16();
        let response_headers = response.headers().clone();
        let headers = header_map_to_fields(&response_headers);
        let is_sse = is_event_stream(&response_headers);
        let mut body = response.into_body();
        if is_sse {
            return Ok(TargetResponse::Sse {
                status,
                headers,
                body,
                connection: guard,
            });
        }
        let mut buffer = BytesMut::new();
        loop {
            match body.frame().await {
                None => break,
                Some(Ok(frame)) => {
                    if let Ok(data) = frame.into_data() {
                        buffer.extend_from_slice(&data);
                    }
                }
                Some(Err(err)) => {
                    return Err(TargetFailure::AfterHeaders {
                        status,
                        response_bytes: buffer.len() as u64,
                        duration_ms: elapsed_ms(started),
                        message: err.to_string(),
                    });
                }
            }
        }
        drop(guard);
        Ok(TargetResponse::Normal {
            status,
            headers,
            body: buffer.freeze(),
            duration_ms: elapsed_ms(started),
        })
    }
}

/// 对象安全的双向异步流（plain TCP 与 TLS 流统一交给 hyper 驱动）。
trait IoStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IoStream for T {}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

/// `Content-Type` 任一值大小写不敏感包含 `text/event-stream` → SSE 模式（protocol §6.3）。
fn is_event_stream(headers: &HeaderMap) -> bool {
    headers.get_all(CONTENT_TYPE).iter().any(|value| {
        String::from_utf8_lossy(value.as_bytes())
            .to_ascii_lowercase()
            .contains("text/event-stream")
    })
}

/// `http::HeaderMap` → 原始 `HeaderField` 列表（保留同名多值与原始值字节；名称由 hyper 小写化）。
fn header_map_to_fields(headers: &HeaderMap) -> Vec<HeaderField> {
    let mut fields = Vec::new();
    for name in headers.keys() {
        let values: Vec<Bytes> = headers
            .get_all(name)
            .iter()
            .map(|value| Bytes::copy_from_slice(value.as_bytes()))
            .collect();
        fields.push(HeaderField::new(
            Bytes::copy_from_slice(name.as_str().as_bytes()),
            values,
        ));
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::oneshot;

    fn get_request(target: &str) -> RequestMsg {
        RequestMsg {
            method: "GET".to_owned(),
            raw_target: Bytes::copy_from_slice(target.as_bytes()),
            headers: Vec::new(),
            body: Bytes::new(),
        }
    }

    fn https_forwarder(
        port: u16,
        connect_timeout_ms: u64,
        response_header_timeout_ms: u64,
    ) -> TargetForwarder {
        TargetForwarder::new(
            TargetSpec::new(TargetScheme::Https, "127.0.0.1", port, true),
            Duration::from_millis(connect_timeout_ms),
            Duration::from_millis(response_header_timeout_ms),
        )
        .expect("build https forwarder")
    }

    fn http_forwarder(
        port: u16,
        connect_timeout_ms: u64,
        response_header_timeout_ms: u64,
    ) -> TargetForwarder {
        TargetForwarder::new(
            TargetSpec::new(TargetScheme::Http, "127.0.0.1", port, false),
            Duration::from_millis(connect_timeout_ms),
            Duration::from_millis(response_header_timeout_ms),
        )
        .expect("build http forwarder")
    }

    async fn read_request_headers(stream: &mut TcpStream) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let read = stream.read(&mut chunk).await.expect("read request bytes");
            if read == 0 {
                break;
            }
            buffer.extend_from_slice(&chunk[..read]);
            if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        buffer
    }

    /// QA-PROXY-02：TCP 已建立后，目标为明文端口且不回复 ClientHello → TLS 握手在共享
    /// `targetConnectTimeoutMs` 预算内超时，必须归 `Tls`/`TARGET_TLS_ERROR`/`ErrorKind::Tls`
    /// （下游 502），而不是 `ConnectTimeout`（504）；目标收到的是 TLS ClientHello，而非 HTTP。
    #[tokio::test]
    async fn tls_handshake_timeout_after_tcp_connect_is_target_tls_error_not_connect_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind silent plaintext target");
        let port = listener.local_addr().expect("addr").port();
        let (hello_tx, hello_rx) = oneshot::channel::<[u8; 5]>();
        let holder = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let mut prefix = [0u8; 5];
            stream
                .read_exact(&mut prefix)
                .await
                .expect("read TLS record prefix");
            let _ = hello_tx.send(prefix);
            // 明文监听只 accept/读、不回复 ServerHello，直到对端握手超时关闭。
            let mut sink = [0u8; 512];
            while stream
                .read(&mut sink)
                .await
                .map(|read| read > 0)
                .unwrap_or(false)
            {}
        });

        let forwarder = https_forwarder(port, 300, 5000);
        let started = Instant::now();
        let failure = forwarder
            .forward(&get_request("/plaintext"))
            .await
            .expect_err("silent plaintext peer must time out during TLS handshake");
        let elapsed = started.elapsed();
        match &failure {
            TargetFailure::Tls(message) => assert!(
                message.contains("TLS handshake timed out after TCP connect"),
                "unexpected TLS failure message: {message}"
            ),
            other => panic!("expected TLS-phase failure, got {other:?}"),
        }
        assert_eq!(failure.abort_code(), AbortCode::TargetTlsError);
        assert_eq!(failure.error_kind(), ErrorKind::Tls);
        assert!(
            elapsed >= Duration::from_millis(250),
            "must use the shared connect budget: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "must not hang: {elapsed:?}"
        );

        let prefix = hello_rx
            .await
            .expect("plaintext target observed the TLS ClientHello prefix");
        assert_eq!(
            prefix[0], 0x16,
            "first byte must be a TLS handshake record, got {prefix:?}"
        );
        holder.abort();
    }

    /// TCP 拒绝仍为 `Unreachable`（502）；TLS 握手阶段对端 EOF/IO 错误仍为 `Tls`（502），
    /// 不降级为 504。
    #[tokio::test]
    async fn refused_tcp_is_unreachable_and_tls_peer_eof_is_tls_error() {
        let closed_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind temporary port");
        let closed_port = closed_listener.local_addr().expect("addr").port();
        drop(closed_listener);
        // Windows 回环对关闭端口会在约 2s 的 SYN 重试后才返回拒绝；用足够宽的 connect 预算，
        // 让 OS 的拒绝错误（而非 deadline）决定分类 → Unreachable。预算很小的真实超时仍走
        // ConnectTimeout（见 tcp_connect_timeout_still_maps_to_connect_timeout）。
        let forwarder = http_forwarder(closed_port, 8000, 1000);
        let failure = forwarder
            .forward(&get_request("/refused"))
            .await
            .expect_err("refused TCP port must fail");
        assert!(
            matches!(failure, TargetFailure::Unreachable(_)),
            "refused TCP must stay Unreachable, got {failure:?}"
        );
        assert_eq!(failure.abort_code(), AbortCode::TargetUnreachable);
        assert_eq!(failure.error_kind(), ErrorKind::Unreachable);

        let closing_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind closing TLS peer");
        let closing_port = closing_listener.local_addr().expect("addr").port();
        let closer = tokio::spawn(async move {
            if let Ok((stream, _)) = closing_listener.accept().await {
                drop(stream);
            }
        });
        let failure = https_forwarder(closing_port, 1000, 1000)
            .forward(&get_request("/eof"))
            .await
            .expect_err("TLS peer closing during handshake must fail");
        assert!(
            matches!(failure, TargetFailure::Tls(_)),
            "TLS handshake I/O error must stay TLS (502), got {failure:?}"
        );
        assert_eq!(failure.abort_code(), AbortCode::TargetTlsError);
        assert_eq!(failure.error_kind(), ErrorKind::Tls);
        closer.abort();
    }

    /// TCP 建连阶段超时（TEST-NET-1 不可路由地址，SYN 无响应）必须仍是 `ConnectTimeout`
    /// （ABORT 2 / TARGET_CONNECT_TIMEOUT / 下游 504），不能被 TLS 阶段修复影响。
    #[tokio::test]
    async fn tcp_connect_timeout_to_blackhole_stays_connect_timeout() {
        let forwarder = TargetForwarder::new(
            TargetSpec::new(TargetScheme::Http, "192.0.2.1", 81, false),
            Duration::from_millis(300),
            Duration::from_secs(2),
        )
        .expect("build blackhole forwarder");
        let started = Instant::now();
        let failure = forwarder
            .forward(&get_request("/blackhole"))
            .await
            .expect_err("unroutable blackhole TCP connect must time out");
        let elapsed = started.elapsed();
        assert!(
            matches!(failure, TargetFailure::ConnectTimeout),
            "TCP connect timeout must stay ConnectTimeout (504), got {failure:?}"
        );
        assert_eq!(failure.abort_code(), AbortCode::TargetConnectTimeout);
        assert_eq!(failure.error_kind(), ErrorKind::ConnectTimeout);
        assert!(
            elapsed >= Duration::from_millis(250),
            "must wait for the configured TCP connect budget: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_secs(3),
            "must not hang: {elapsed:?}"
        );
    }

    /// 请求已发出后的响应头等待超时仍为 `ResponseTimeout`（504）；正常 HTTP 200 透传保持。
    #[tokio::test]
    async fn response_header_timeout_stays_response_timeout_and_normal_http_still_succeeds() {
        let hang_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind hanging-headers target");
        let hang_port = hang_listener.local_addr().expect("addr").port();
        let hang = tokio::spawn(async move {
            let (mut stream, _) = hang_listener.accept().await.expect("accept");
            let headers = read_request_headers(&mut stream).await;
            assert!(
                headers.starts_with(b"GET /hang-headers "),
                "unexpected request line: {headers:?}"
            );
            tokio::time::sleep(Duration::from_secs(2)).await;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nOK")
                .await;
        });
        let started = Instant::now();
        let failure = http_forwarder(hang_port, 1500, 200)
            .forward(&get_request("/hang-headers"))
            .await
            .expect_err("slow response headers must hit ResponseTimeout");
        let elapsed = started.elapsed();
        assert!(
            matches!(failure, TargetFailure::ResponseTimeout),
            "slow response headers must stay ResponseTimeout (504), got {failure:?}"
        );
        assert_eq!(failure.abort_code(), AbortCode::TargetResponseTimeout);
        assert_eq!(failure.error_kind(), ErrorKind::ResponseTimeout);
        assert!(
            elapsed >= Duration::from_millis(150),
            "must wait for the configured header timeout: {elapsed:?}"
        );
        assert!(
            elapsed < Duration::from_millis(1500),
            "header timeout must fire before the 2s target reply: {elapsed:?}"
        );
        hang.abort();

        let ok_listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind ok target");
        let ok_port = ok_listener.local_addr().expect("addr").port();
        let ok = tokio::spawn(async move {
            let (mut stream, _) = ok_listener.accept().await.expect("accept");
            let headers = read_request_headers(&mut stream).await;
            assert!(
                headers.starts_with(b"GET /ok "),
                "unexpected request line: {headers:?}"
            );
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nHELLO",
                )
                .await
                .expect("write response");
            let _ = stream.shutdown().await;
        });
        let response = http_forwarder(ok_port, 1000, 1000)
            .forward(&get_request("/ok"))
            .await
            .expect("normal HTTP target must still succeed");
        match response {
            TargetResponse::Normal { status, body, .. } => {
                assert_eq!(status, 200);
                assert_eq!(body.as_ref(), b"HELLO");
            }
            other => panic!("unexpected response: {other:?}"),
        }
        ok.await.expect("ok target task");
    }

    /// 阶段分类映射表：Tls/Protocol/Unreachable→502 类错误；ConnectTimeout/ResponseTimeout→504 类错误。
    #[test]
    fn phase_failure_mapping_keeps_connect_and_response_timeouts_on_gateway_timeout() {
        let tls_timeout =
            TargetFailure::Tls("TLS handshake timed out after TCP connect".to_owned());
        assert_eq!(tls_timeout.abort_code(), AbortCode::TargetTlsError);
        assert_eq!(tls_timeout.error_kind(), ErrorKind::Tls);
        assert!(tls_timeout.abort_message().len() <= 256);
        assert!(tls_timeout.abort_message().contains("timed out"));

        let http1_timeout =
            TargetFailure::Protocol("HTTP/1 handshake with target timed out".to_owned());
        assert_eq!(http1_timeout.abort_code(), AbortCode::TargetProtocolError);
        assert_eq!(http1_timeout.error_kind(), ErrorKind::Protocol);

        assert_eq!(
            TargetFailure::ConnectTimeout.abort_code(),
            AbortCode::TargetConnectTimeout
        );
        assert_eq!(
            TargetFailure::ConnectTimeout.error_kind(),
            ErrorKind::ConnectTimeout
        );
        assert_eq!(
            TargetFailure::ResponseTimeout.abort_code(),
            AbortCode::TargetResponseTimeout
        );
        assert_eq!(
            TargetFailure::ResponseTimeout.error_kind(),
            ErrorKind::ResponseTimeout
        );
        assert_eq!(
            TargetFailure::Unreachable("refused".to_owned()).abort_code(),
            AbortCode::TargetUnreachable
        );
    }
}
