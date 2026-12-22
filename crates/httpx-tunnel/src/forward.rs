//! 目标转发器：对单个 `REQUEST` 用 hyper 1 HTTP/1.1 + tokio-rustls 直连实例固定目标。
//!
//! 约定（architecture §9.6 / protocol.md §6）：
//! - 按目标 key（scheme/host/port/tlsInsecure）维护有界 HTTP/1.1 keep-alive 空闲连接池
//!   （每 key 最多 4 条、总上限 8 条、空闲 90s 过期；取出前检查连接可用性，过期/已关闭连接丢弃），
//!   优先复用；不自动重试、不自动重定向/解压/添加 `Accept-Encoding`、`User-Agent`、
//!   `X-Forwarded-*`；仅当复用的空闲连接在请求尚未派发前即不可用时回退新建连接一次（无字节发出）；
//! - 仅完整正常读完响应体、响应允许持久连接（HTTP/1.1 未带 `Connection: close`，或 HTTP/1.0 带
//!   `Connection: keep-alive`）且连接未被关闭时才回池；响应中途错误/取消/超时、SSE 流式响应
//!   一律关闭底层连接不复用；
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

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use http::header::{CONNECTION, CONTENT_TYPE, HOST};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, Uri, Version};
use http_body_util::{BodyExt, Full};
use httpx_proto::{AbortCode, ErrorKind, HeaderField, RequestMsg, ServerAuthOk};
use httpx_tls::{build_target_tls_config, server_name};
use httpx_types::{TargetScheme, TargetSpec};
use hyper::body::Incoming;
use hyper::client::conn::http1::SendRequest;
use hyper_util::rt::TokioIo;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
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
/// 内含 `JoinHandle`，不实现 `Clone`。普通响应完整读完且连接可复用时通过内部 `take_handle`
/// 解除 abort 并回池；SSE 响应中它随 `TargetResponse::Sse` 存活到响应体读完或被取消
/// （Drop 即取消目标请求并关闭底层连接，流式连接不复用）。
pub struct ConnectionGuard {
    handle: Option<JoinHandle<()>>,
}

impl ConnectionGuard {
    fn new(handle: JoinHandle<()>) -> Self {
        Self {
            handle: Some(handle),
        }
    }

    /// 解除守卫并取出连接任务句柄（回池路径使用；之后由连接池/空闲连接负责 abort）。
    fn take_handle(&mut self) -> Option<JoinHandle<()>> {
        self.handle.take()
    }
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
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
    }
}

impl std::fmt::Debug for ConnectionGuard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ConnectionGuard")
            .field(
                "finished",
                &self
                    .handle
                    .as_ref()
                    .is_none_or(tokio::task::JoinHandle::is_finished),
            )
            .finish()
    }
}

/// 目标 HTTP/1.1 请求体类型（完整缓冲 Bytes）。
type OutgoingBody = Full<Bytes>;
/// hyper HTTP/1.1 客户端发送端（可复用连接）。
type Http1Sender = SendRequest<OutgoingBody>;

/// 每 key 最多保留的空闲连接数。
const POOL_MAX_IDLE_PER_KEY: usize = 4;
/// 空闲连接总数上限（防止多 key 场景无界增长）。
const POOL_MAX_IDLE_TOTAL: usize = 8;
/// 空闲连接最长保留时间（超过则在取出/放入时清理并关闭）。
const POOL_IDLE_TIMEOUT: Duration = Duration::from_secs(90);
/// 取出复用连接前等待 hyper dispatch 就绪的最短预算（超时/已关闭则丢弃该连接）。
const POOL_READY_TIMEOUT: Duration = Duration::from_millis(50);

/// 连接池 key：scheme/host/port/tlsInsecure 任一不同均不复用。
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PoolKey {
    scheme: &'static str,
    host: String,
    port: u16,
    tls_insecure: bool,
}

/// 连接池参数（测试可缩小上限/超时）。
#[derive(Clone, Copy, Debug)]
struct PoolConfig {
    max_idle_per_key: usize,
    max_idle_total: usize,
    idle_timeout: Duration,
    ready_timeout: Duration,
}

impl Default for PoolConfig {
    fn default() -> Self {
        Self {
            max_idle_per_key: POOL_MAX_IDLE_PER_KEY,
            max_idle_total: POOL_MAX_IDLE_TOTAL,
            idle_timeout: POOL_IDLE_TIMEOUT,
            ready_timeout: POOL_READY_TIMEOUT,
        }
    }
}

/// 池中的一条空闲 keep-alive 连接：`sender` 用于下一请求，`handle` 持有连接驱动任务
/// （Drop 时 abort 关闭底层 TCP/TLS，除非通过 `into_parts` 取回并继续使用）。
struct IdleConn {
    sender: Option<Http1Sender>,
    handle: Option<JoinHandle<()>>,
    idle_since: Instant,
}

impl IdleConn {
    fn new(sender: Http1Sender, handle: JoinHandle<()>) -> Self {
        Self {
            sender: Some(sender),
            handle: Some(handle),
            idle_since: Instant::now(),
        }
    }

    fn into_parts(mut self) -> (Http1Sender, JoinHandle<()>) {
        let sender = self.sender.take().expect("idle connection sender present");
        let handle = self.handle.take().expect("idle connection handle present");
        (sender, handle)
    }

    fn is_expired(&self, now: Instant, idle_timeout: Duration) -> bool {
        now.saturating_duration_since(self.idle_since) > idle_timeout
    }
}

impl Drop for IdleConn {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.abort();
        }
        // sender 与 handle 一起释放；abort 确保底层连接立即关闭。
        let _ = self.sender.take();
    }
}

struct PoolState {
    idle: HashMap<PoolKey, VecDeque<IdleConn>>,
    total_idle: usize,
}

impl PoolState {
    fn purge_expired(&mut self, now: Instant, idle_timeout: Duration) {
        let mut removed = 0usize;
        for queue in self.idle.values_mut() {
            let before = queue.len();
            queue.retain(|conn| !conn.is_expired(now, idle_timeout));
            removed += before - queue.len();
        }
        self.total_idle = self.total_idle.saturating_sub(removed);
        self.idle.retain(|_, queue| !queue.is_empty());
    }

    fn pop_oldest_globally(&mut self) -> bool {
        let mut best_key: Option<PoolKey> = None;
        let mut best_time: Option<Instant> = None;
        for (key, queue) in &self.idle {
            if let Some(front) = queue.front() {
                if best_time.is_none_or(|time| front.idle_since < time) {
                    best_time = Some(front.idle_since);
                    best_key = Some(key.clone());
                }
            }
        }
        let Some(key) = best_key else {
            return false;
        };
        if let Some(queue) = self.idle.get_mut(&key) {
            if queue.pop_front().is_some() {
                self.total_idle = self.total_idle.saturating_sub(1);
            }
            if queue.is_empty() {
                self.idle.remove(&key);
            }
            return true;
        }
        false
    }
}

/// 有界 keep-alive 空闲连接池（按 key 隔离；入池/取用/清空均不跨 await 持锁）。
struct ConnectionPool {
    state: Mutex<PoolState>,
    config: PoolConfig,
}

impl ConnectionPool {
    fn new(config: PoolConfig) -> Self {
        Self {
            state: Mutex::new(PoolState {
                idle: HashMap::new(),
                total_idle: 0,
            }),
            config,
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, PoolState> {
        self.state
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// 取出该 key 最旧的一条未过期连接（调用方负责可用性检查）。
    fn take_candidate(&self, key: &PoolKey) -> Option<IdleConn> {
        let mut state = self.lock_state();
        state.purge_expired(Instant::now(), self.config.idle_timeout);
        let (conn, now_empty) = {
            let queue = state.idle.get_mut(key)?;
            let conn = queue.pop_front();
            (conn, queue.is_empty())
        };
        if conn.is_some() {
            state.total_idle = state.total_idle.saturating_sub(1);
        }
        if now_empty {
            state.idle.remove(key);
        }
        conn
    }

    /// 归还一条可复用连接；超过每 key 或总上限时关闭最旧连接。
    fn put(&self, key: PoolKey, sender: Http1Sender, handle: JoinHandle<()>) {
        let now = Instant::now();
        let mut state = self.lock_state();
        state.purge_expired(now, self.config.idle_timeout);
        if self.config.max_idle_per_key == 0 || self.config.max_idle_total == 0 {
            drop(state);
            drop(IdleConn::new(sender, handle));
            return;
        }
        // 先腾出总上限/每 key 上限空间，再放入新连接。
        let key_len = state.idle.get(&key).map_or(0, VecDeque::len);
        if key_len >= self.config.max_idle_per_key {
            let evicted = state
                .idle
                .get_mut(&key)
                .and_then(VecDeque::pop_front)
                .is_some();
            if evicted {
                state.total_idle = state.total_idle.saturating_sub(1);
            }
        }
        while state.total_idle >= self.config.max_idle_total && state.pop_oldest_globally() {}
        state
            .idle
            .entry(key)
            .or_default()
            .push_back(IdleConn::new(sender, handle));
        state.total_idle += 1;
    }

    /// 清空所有空闲连接并关闭底层连接（连接结束/周期重连/转发器销毁时调用）。
    fn clear(&self) {
        let drained: Vec<IdleConn> = {
            let mut state = self.lock_state();
            let mut all = Vec::new();
            for (_, mut queue) in state.idle.drain() {
                all.extend(queue.drain(..));
            }
            state.total_idle = 0;
            all
        };
        drop(drained); // Drop IdleConn → abort 连接任务关闭底层连接
    }

    #[cfg(test)]
    fn idle_len(&self) -> usize {
        self.lock_state().total_idle
    }
}

impl Drop for ConnectionPool {
    fn drop(&mut self) {
        self.clear();
    }
}

/// 目标转发器（`Clone` 廉价：`TargetSpec`、超时、可选 HTTPS `ClientConfig` 与共享连接池）。
#[derive(Clone)]
pub struct TargetForwarder {
    target: TargetSpec,
    connect_timeout: Duration,
    response_header_timeout: Duration,
    tls_config: Option<Arc<rustls::ClientConfig>>,
    pool: Arc<ConnectionPool>,
}

impl TargetForwarder {
    /// 构造转发器；HTTPS 目标在此预构建 rustls `ClientConfig`（native roots 或 `insecure` 危险
    /// verifier，ALPN `http/1.1`）。构建失败返回 [`TargetFailure::Tls`]/[`TargetFailure::Internal`]。
    pub fn new(
        target: TargetSpec,
        connect_timeout: Duration,
        response_header_timeout: Duration,
    ) -> Result<Self, TargetFailure> {
        Self::with_pool_config(
            target,
            connect_timeout,
            response_header_timeout,
            PoolConfig::default(),
        )
    }

    fn with_pool_config(
        target: TargetSpec,
        connect_timeout: Duration,
        response_header_timeout: Duration,
        pool_config: PoolConfig,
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
            pool: Arc::new(ConnectionPool::new(pool_config)),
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

    /// 清理并关闭当前所有空闲 keep-alive 连接（tunnel 连接结束/周期重连时调用，避免跨会话泄漏）。
    pub fn clear_idle_connections(&self) {
        self.pool.clear();
    }

    fn pool_key(&self) -> PoolKey {
        PoolKey {
            scheme: match self.target.scheme {
                TargetScheme::Http => "http",
                TargetScheme::Https => "https",
            },
            host: self.target.host.clone(),
            port: self.target.port,
            tls_insecure: self.target.tls_insecure,
        }
    }

    /// 从池中取出一条当前仍可用的同 key 空闲连接；过期/已关闭/未就绪的连接关闭丢弃。
    async fn take_pooled(&self, key: &PoolKey) -> Option<(Http1Sender, ConnectionGuard)> {
        loop {
            let conn = self.pool.take_candidate(key)?;
            let (mut sender, handle) = conn.into_parts();
            if handle.is_finished() || sender.is_closed() {
                handle.abort();
                continue;
            }
            // HTTP/1 连接在响应体读完后由驱动任务切回空闲；短暂等待 dispatch ready，
            // 超时/错误说明该连接已不可用，丢弃后继续取或新建。
            match tokio::time::timeout(self.pool.config.ready_timeout, sender.ready()).await {
                Ok(Ok(())) => return Some((sender, ConnectionGuard::new(handle))),
                _ => handle.abort(),
            }
        }
    }

    /// 新建一条到目标的 TCP（必要时 TLS）+ hyper HTTP/1.1 连接，保留原有阶段分类语义。
    async fn connect_fresh(&self) -> Result<(Http1Sender, ConnectionGuard), TargetFailure> {
        let target = &self.target;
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
        let (sender, conn) = match tokio::time::timeout_at(
            handshake_deadline,
            hyper::client::conn::http1::handshake::<_, OutgoingBody>(TokioIo::new(stream)),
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
        let handle = tokio::spawn(async move {
            let _ = conn.await;
        });
        Ok((sender, ConnectionGuard::new(handle)))
    }

    /// 构造发往目标的 hyper 请求（保留原方法/URI/请求头过滤后透传 + 强制 Host 语义）。
    fn build_hyper_request(
        &self,
        request: &RequestMsg,
        method: Method,
        uri: Uri,
    ) -> Result<Request<OutgoingBody>, TargetFailure> {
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
            let host = HeaderValue::from_str(&self.target.authority())
                .map_err(|err| TargetFailure::Internal(format!("invalid Host authority: {err}")))?;
            headers.insert(HOST, host);
        }
        builder
            .body(Full::new(request.body.clone()))
            .map_err(|err| TargetFailure::InvalidRequest(err.to_string()))
    }

    /// 转发一个 `REQUEST`（完整缓冲的请求体）：普通响应整包返回，SSE 返回响应体流。
    ///
    /// 连接复用：优先取同目标 key 的空闲 keep-alive 连接；无可用空闲连接时新建。仅当复用的
    /// 空闲连接在请求尚未派发前即不可用（`TrySendError` 带回未发送的请求）时才丢弃该连接并
    /// 使用新连接发送一次；已派发的请求绝不自动重试。
    ///
    /// 取消语义：调用方 Drop 本 future 会取消进行中的连接/握手/请求；SSE 响应体通过
    /// [`ConnectionGuard`] 在 Drop 时关闭底层连接（取消目标请求，流式连接不复用）。
    pub async fn forward(&self, request: &RequestMsg) -> Result<TargetResponse, TargetFailure> {
        let started = Instant::now();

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
        let request_forbids_reuse = request_forbids_reuse(request);
        let hyper_request = self.build_hyper_request(request, method, uri)?;

        let key = self.pool_key();
        let mut sender: Http1Sender;
        let mut guard: ConnectionGuard;
        let mut from_pool = false;
        match self.take_pooled(&key).await {
            Some((pooled_sender, pooled_guard)) => {
                sender = pooled_sender;
                guard = pooled_guard;
                from_pool = true;
            }
            None => {
                let (fresh_sender, fresh_guard) = self.connect_fresh().await?;
                sender = fresh_sender;
                guard = fresh_guard;
            }
        }

        let mut pending_request = Some(hyper_request);
        let response = loop {
            let req = pending_request
                .take()
                .expect("request available before send attempt");
            match tokio::time::timeout(self.response_header_timeout, sender.try_send_request(req))
                .await
            {
                Err(_elapsed) => return Err(TargetFailure::ResponseTimeout),
                Ok(Ok(response)) => break response,
                Ok(Err(mut err)) => {
                    // 只有从池中复用的连接在请求尚未派发前失败（错误带回原请求）才允许丢弃该连接
                    // 并用新连接发送一次；该请求尚未向目标写出任何字节，不构成重试。
                    if from_pool {
                        if let Some(req) = err.take_message() {
                            drop(guard);
                            drop(sender);
                            let (fresh_sender, fresh_guard) = self.connect_fresh().await?;
                            sender = fresh_sender;
                            guard = fresh_guard;
                            from_pool = false;
                            pending_request = Some(req);
                            continue;
                        }
                    }
                    return Err(TargetFailure::Protocol(err.into_error().to_string()));
                }
            }
        };
        let status = response.status().as_u16();
        let version = response.version();
        let response_headers = response.headers().clone();
        let response_reusable = !request_forbids_reuse
            && response_allows_reuse(version, &response_headers)
            && status != 101;
        let headers = header_map_to_fields(&response_headers);
        let is_sse = is_event_stream(&response_headers);
        let mut body = response.into_body();
        if is_sse {
            // SSE/流式响应不参与连接复用：连接守卫随响应体存活，结束后/取消时 abort 关闭连接。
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
                    // 响应体中途中断：Drop guard 会 abort 连接任务，该连接不得回池。
                    return Err(TargetFailure::AfterHeaders {
                        status,
                        response_bytes: buffer.len() as u64,
                        duration_ms: elapsed_ms(started),
                        message: err.to_string(),
                    });
                }
            }
        }
        drop(body);
        // 响应完整读完且目标允许持久连接、连接未被关闭 → 解除守卫并回池；否则关闭连接。
        if response_reusable && !sender.is_closed() {
            if let Some(handle) = guard.take_handle() {
                self.pool.put(key, sender, handle);
            }
        } else {
            drop(sender);
            drop(guard);
        }
        Ok(TargetResponse::Normal {
            status,
            headers,
            body: buffer.freeze(),
            duration_ms: elapsed_ms(started),
        })
    }
}

/// 请求头是否显式要求关闭/升级连接（此类请求完成后不复用连接）。
fn request_forbids_reuse(request: &RequestMsg) -> bool {
    for field in &request.headers {
        if field.name.eq_ignore_ascii_case(b"upgrade") {
            return true;
        }
        if field.name.eq_ignore_ascii_case(b"connection")
            && field
                .values
                .iter()
                .any(|value| header_value_has_token(value, b"close"))
        {
            return true;
        }
    }
    false
}

/// 响应是否允许复用连接：HTTP/1.1 未带 `Connection: close`；HTTP/1.0 需显式 `keep-alive`；
/// 其它版本（如未知/HTTP2）不复用。
fn response_allows_reuse(version: Version, headers: &HeaderMap) -> bool {
    match version {
        Version::HTTP_11 => !connection_header_has_token(headers, b"close"),
        Version::HTTP_10 => connection_header_has_token(headers, b"keep-alive"),
        _ => false,
    }
}

fn connection_header_has_token(headers: &HeaderMap, token: &[u8]) -> bool {
    headers
        .get_all(CONNECTION)
        .iter()
        .any(|value| header_value_has_token(value.as_bytes(), token))
}

/// 逗号分隔的 Connection 头值中是否包含指定 token（ASCII 大小写不敏感、忽略空白）。
fn header_value_has_token(value: &[u8], token: &[u8]) -> bool {
    value.split(|byte| *byte == b',').any(|part| {
        let trimmed: &[u8] = {
            let mut start = 0usize;
            let mut end = part.len();
            while start < end && part[start].is_ascii_whitespace() {
                start += 1;
            }
            while end > start && part[end - 1].is_ascii_whitespace() {
                end -= 1;
            }
            &part[start..end]
        };
        trimmed.eq_ignore_ascii_case(token)
    })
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

    struct TestReply {
        head: String,
        body: Vec<u8>,
        close: bool,
        delay: Duration,
    }

    impl TestReply {
        fn keepalive(body: impl Into<Vec<u8>>) -> Self {
            let body = body.into();
            Self {
                head: format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len()),
                body,
                close: false,
                delay: Duration::ZERO,
            }
        }

        fn with_close(mut self) -> Self {
            self.head = self
                .head
                .replacen("\r\n\r\n", "\r\nConnection: close\r\n\r\n", 1);
            self.close = true;
            self
        }

        fn with_delay(mut self, delay: Duration) -> Self {
            self.delay = delay;
            self
        }
    }

    struct PoolTestTarget {
        addr: std::net::SocketAddr,
        accepts: Arc<std::sync::atomic::AtomicUsize>,
        shutdown: tokio_util::sync::CancellationToken,
        task: JoinHandle<()>,
    }

    impl PoolTestTarget {
        fn port(&self) -> u16 {
            self.addr.port()
        }

        fn accepts(&self) -> usize {
            self.accepts.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl Drop for PoolTestTarget {
        fn drop(&mut self) {
            self.shutdown.cancel();
            self.task.abort();
        }
    }

    async fn start_pool_target<F>(handler: F) -> PoolTestTarget
    where
        F: Fn(&str) -> TestReply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind pool test target");
        let addr = listener.local_addr().expect("pool target addr");
        let accepts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let accepts_task = Arc::clone(&accepts);
        let shutdown = tokio_util::sync::CancellationToken::new();
        let shutdown_task = shutdown.clone();
        let handler = Arc::new(handler);
        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_task.cancelled() => break,
                    accepted = listener.accept() => {
                        let Ok((mut stream, _peer)) = accepted else { break; };
                        accepts_task.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let handler = Arc::clone(&handler);
                        let shutdown_conn = shutdown_task.clone();
                        tokio::spawn(async move {
                            loop {
                                let raw = tokio::select! {
                                    _ = shutdown_conn.cancelled() => return,
                                    bytes = read_request_headers(&mut stream) => bytes,
                                };
                                let head = String::from_utf8_lossy(&raw);
                                let request_line = head.lines().next().unwrap_or_default();
                                let target = request_line
                                    .split_whitespace()
                                    .nth(1)
                                    .unwrap_or_default();
                                let reply = handler(target);
                                if !reply.delay.is_zero() {
                                    tokio::time::sleep(reply.delay).await;
                                }
                                if stream.write_all(reply.head.as_bytes()).await.is_err() {
                                    return;
                                }
                                if stream.write_all(&reply.body).await.is_err() {
                                    return;
                                }
                                if stream.flush().await.is_err() {
                                    return;
                                }
                                if reply.close {
                                    let _ = stream.shutdown().await;
                                    return;
                                }
                            }
                        });
                    }
                }
            }
        });
        PoolTestTarget {
            addr,
            accepts,
            shutdown,
            task,
        }
    }

    fn pooled_http_forwarder(port: u16, config: PoolConfig) -> TargetForwarder {
        TargetForwarder::with_pool_config(
            TargetSpec::new(TargetScheme::Http, "127.0.0.1", port, false),
            Duration::from_secs(2),
            Duration::from_secs(2),
            config,
        )
        .expect("build pooled http forwarder")
    }

    fn normal_body(response: TargetResponse) -> (u16, Bytes) {
        match response {
            TargetResponse::Normal { status, body, .. } => (status, body),
            other => panic!("expected Normal response, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn sequential_requests_reuse_one_keepalive_connection() {
        let target = start_pool_target(|_| TestReply::keepalive(b"OK")).await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());

        let (status, body) = normal_body(
            forwarder
                .forward(&get_request("/one"))
                .await
                .expect("first request"),
        );
        assert_eq!(status, 200);
        assert_eq!(body.as_ref(), b"OK");
        assert_eq!(target.accepts(), 1);
        assert_eq!(forwarder.pool.idle_len(), 1);

        let (status, body) = normal_body(
            forwarder
                .forward(&get_request("/two"))
                .await
                .expect("second request"),
        );
        assert_eq!(status, 200);
        assert_eq!(body.as_ref(), b"OK");
        assert_eq!(
            target.accepts(),
            1,
            "sequential keep-alive requests must reuse the pooled connection"
        );
        assert_eq!(forwarder.pool.idle_len(), 1);
    }

    #[tokio::test]
    async fn connection_close_response_is_not_returned_to_pool() {
        let target = start_pool_target(|path| match path {
            "/close" => TestReply::keepalive(b"BYE").with_close(),
            _ => TestReply::keepalive(b"NEXT"),
        })
        .await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());

        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/close"))
                .await
                .expect("close response"),
        );
        assert_eq!(body.as_ref(), b"BYE");
        assert_eq!(target.accepts(), 1);
        assert_eq!(forwarder.pool.idle_len(), 0);

        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/next"))
                .await
                .expect("next request"),
        );
        assert_eq!(body.as_ref(), b"NEXT");
        assert_eq!(
            target.accepts(),
            2,
            "Connection: close response must not be reused"
        );
    }

    #[tokio::test]
    async fn chunked_response_is_reused_after_terminal_chunk() {
        let target = start_pool_target(|_| TestReply {
            head: "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_owned(),
            body: b"2\r\nOK\r\n0\r\n\r\n".to_vec(),
            close: false,
            delay: Duration::ZERO,
        })
        .await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());

        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/chunk-1"))
                .await
                .expect("first chunked response"),
        );
        assert_eq!(body.as_ref(), b"OK");
        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/chunk-2"))
                .await
                .expect("second chunked response"),
        );
        assert_eq!(body.as_ref(), b"OK");
        assert_eq!(target.accepts(), 1, "chunked keep-alive should be reused");
    }

    #[tokio::test]
    async fn concurrent_requests_use_separate_connections_and_all_succeed() {
        let target = start_pool_target(|path| {
            TestReply::keepalive(format!("ok:{path}")).with_delay(Duration::from_millis(120))
        })
        .await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());

        let req_a = get_request("/a");
        let req_b = get_request("/b");
        let (first, second) = tokio::join!(forwarder.forward(&req_a), forwarder.forward(&req_b));
        let (_, body_a) = normal_body(first.expect("concurrent request a"));
        let (_, body_b) = normal_body(second.expect("concurrent request b"));
        assert_eq!(body_a.as_ref(), b"ok:/a");
        assert_eq!(body_b.as_ref(), b"ok:/b");
        assert_eq!(
            target.accepts(),
            2,
            "concurrent requests cannot share one in-flight HTTP/1 connection"
        );
        assert_eq!(forwarder.pool.idle_len(), 2);
    }

    #[tokio::test]
    async fn pool_limits_bound_idle_connections_and_evict_oldest() {
        let target = start_pool_target(|path| {
            TestReply::keepalive(format!("ok:{path}")).with_delay(Duration::from_millis(80))
        })
        .await;
        let config = PoolConfig {
            max_idle_per_key: 2,
            max_idle_total: 2,
            ..PoolConfig::default()
        };
        let forwarder = pooled_http_forwarder(target.port(), config);
        let req_a = get_request("/a");
        let req_b = get_request("/b");
        let req_c = get_request("/c");
        let (a, b, c) = tokio::join!(
            forwarder.forward(&req_a),
            forwarder.forward(&req_b),
            forwarder.forward(&req_c)
        );
        normal_body(a.expect("request a"));
        normal_body(b.expect("request b"));
        normal_body(c.expect("request c"));
        assert_eq!(target.accepts(), 3);
        assert_eq!(
            forwarder.pool.idle_len(),
            2,
            "per-key/total idle cap must close excess connections"
        );
        // 后续请求仍复用池中连接，不新建 TCP。
        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/reuse"))
                .await
                .expect("reuse after cap"),
        );
        assert_eq!(body.as_ref(), b"ok:/reuse");
        assert_eq!(target.accepts(), 3);
    }

    #[tokio::test]
    async fn idle_timeout_closes_expired_connection() {
        let target = start_pool_target(|_| TestReply::keepalive(b"OK")).await;
        let config = PoolConfig {
            idle_timeout: Duration::from_millis(80),
            ..PoolConfig::default()
        };
        let forwarder = pooled_http_forwarder(target.port(), config);
        normal_body(forwarder.forward(&get_request("/one")).await.expect("one"));
        normal_body(forwarder.forward(&get_request("/two")).await.expect("two"));
        assert_eq!(target.accepts(), 1);
        tokio::time::sleep(Duration::from_millis(160)).await;
        normal_body(
            forwarder
                .forward(&get_request("/three"))
                .await
                .expect("three"),
        );
        assert_eq!(
            target.accepts(),
            2,
            "expired idle connection must be closed and replaced"
        );
        assert_eq!(forwarder.pool.idle_len(), 1);
    }

    #[tokio::test]
    async fn interrupted_body_connection_is_not_reused() {
        let target = start_pool_target(|path| match path {
            "/interrupt" => TestReply {
                head: "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n".to_owned(),
                body: b"short".to_vec(),
                close: true,
                delay: Duration::ZERO,
            },
            _ => TestReply::keepalive(b"AFTER"),
        })
        .await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());
        let failure = forwarder
            .forward(&get_request("/interrupt"))
            .await
            .expect_err("truncated body must fail after headers");
        assert!(matches!(failure, TargetFailure::AfterHeaders { .. }));
        assert_eq!(forwarder.pool.idle_len(), 0);

        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/after"))
                .await
                .expect("request after interrupted body"),
        );
        assert_eq!(body.as_ref(), b"AFTER");
        assert_eq!(target.accepts(), 2);
    }

    #[tokio::test]
    async fn response_header_timeout_connection_is_not_reused() {
        let target = start_pool_target(|path| match path {
            "/slow-headers" => TestReply::keepalive(b"LATE").with_delay(Duration::from_millis(250)),
            _ => TestReply::keepalive(b"FAST"),
        })
        .await;
        let forwarder = TargetForwarder::with_pool_config(
            TargetSpec::new(TargetScheme::Http, "127.0.0.1", target.port(), false),
            Duration::from_millis(1000),
            Duration::from_millis(80),
            PoolConfig::default(),
        )
        .expect("forwarder");
        let failure = forwarder
            .forward(&get_request("/slow-headers"))
            .await
            .expect_err("slow response headers must timeout");
        assert!(matches!(failure, TargetFailure::ResponseTimeout));
        assert_eq!(forwarder.pool.idle_len(), 0);

        // 放宽响应头超时后再发请求：不得复用已取消的连接（新连接 + 正常响应）。
        let relaxed = TargetForwarder::with_pool_config(
            TargetSpec::new(TargetScheme::Http, "127.0.0.1", target.port(), false),
            Duration::from_millis(1000),
            Duration::from_millis(1000),
            PoolConfig::default(),
        )
        .expect("relaxed forwarder");
        let (_, body) = normal_body(
            relaxed
                .forward(&get_request("/fast"))
                .await
                .expect("fast request"),
        );
        assert_eq!(body.as_ref(), b"FAST");
        assert_eq!(target.accepts(), 2);
    }

    #[tokio::test]
    async fn sse_response_closes_connection_and_is_not_reused() {
        let target = start_pool_target(|path| match path {
            "/sse" => TestReply {
                head: "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\n".to_owned(),
                body: b"data: one\n\n".to_vec(),
                close: false,
                delay: Duration::ZERO,
            },
            _ => TestReply::keepalive(b"AFTER-SSE"),
        })
        .await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());
        let response = forwarder
            .forward(&get_request("/sse"))
            .await
            .expect("SSE response");
        match response {
            TargetResponse::Sse {
                status,
                mut body,
                connection,
                ..
            } => {
                assert_eq!(status, 200);
                let frame = body.frame().await.expect("SSE data frame");
                assert_eq!(
                    frame.expect("SSE frame ok").into_data().expect("data"),
                    "data: one\n\n"
                );
                drop(body);
                drop(connection);
            }
            other => panic!("expected Sse response, got {other:?}"),
        }
        assert_eq!(forwarder.pool.idle_len(), 0, "SSE must not enter pool");
        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/after-sse"))
                .await
                .expect("request after SSE"),
        );
        assert_eq!(body.as_ref(), b"AFTER-SSE");
        assert_eq!(
            target.accepts(),
            2,
            "SSE connection must be closed and next request opens a new connection"
        );
    }

    #[tokio::test]
    async fn stale_idle_connection_closed_by_peer_is_replaced_before_sending() {
        let target = start_pool_target(|path| match path {
            "/stale" => TestReply {
                // 响应本身是 keep-alive（无 Connection: close），但目标随后立即关闭 TCP：
                // 下次复用前必须发现连接不可用并改用新连接，请求仍成功。
                head: "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\n".to_owned(),
                body: b"STALE".to_vec(),
                close: true,
                delay: Duration::ZERO,
            },
            _ => TestReply::keepalive(b"RECOVERED"),
        })
        .await;
        let forwarder = pooled_http_forwarder(target.port(), PoolConfig::default());
        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/stale"))
                .await
                .expect("stale first response"),
        );
        assert_eq!(body.as_ref(), b"STALE");
        tokio::time::sleep(Duration::from_millis(80)).await;
        let (_, body) = normal_body(
            forwarder
                .forward(&get_request("/recover"))
                .await
                .expect("request must recover from stale idle connection"),
        );
        assert_eq!(body.as_ref(), b"RECOVERED");
        assert_eq!(target.accepts(), 2);
    }

    #[test]
    fn pool_key_distinguishes_scheme_host_port_and_insecure() {
        let make = |scheme: TargetScheme, host: &str, port: u16, insecure: bool| {
            let forwarder = TargetForwarder::new(
                TargetSpec::new(scheme, host, port, insecure),
                Duration::from_secs(1),
                Duration::from_secs(1),
            )
            .expect("http forwarder");
            forwarder.pool_key()
        };
        let base = make(TargetScheme::Http, "example.invalid", 80, false);
        assert_eq!(base, make(TargetScheme::Http, "example.invalid", 80, false));
        assert_ne!(base, make(TargetScheme::Http, "example.invalid", 81, false));
        assert_ne!(base, make(TargetScheme::Http, "other.invalid", 80, false));
        let https = make(TargetScheme::Https, "example.invalid", 443, false);
        assert_ne!(
            https,
            make(TargetScheme::Https, "example.invalid", 443, true)
        );
        assert_ne!(base, https);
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
