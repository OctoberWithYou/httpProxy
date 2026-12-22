//! 代理入口请求管线与 SSE 桥接（architecture §9.2，api-contract §5）。
//!
//! 对每个 HTTPS 请求按严格顺序执行：来源 IP / raw request-target → accepting 检查 → 白名单 →
//! `request_admitted` → 并发名额 → 方法白名单 → 读取请求体（限额）→ 过滤请求头 → round-robin
//! 隧道派发 → 响应过滤/回写（Buffered 或 SSE 流式桥接）→ Metrics 与访问日志。任何提前返回/取消
//! 路径都由私有 `RequestLifecycle` / `SseBridge` 的 Drop 守卫完成终态计数与并发名额释放。
//!
//! Metrics 一律使用 `request_admitted` 返回的同一 [`RequestCtx`] 与 `*_ctx` 方法：
//! `request_body_read_ctx` → `target_dispatched`/`target_outcome_ctx`（在 `httpx-tunnel` 内）→
//! `sse_started`（无令牌，仅 tracked ctx）→ `sse_event_ctx`/`sse_completed_ctx`/`sse_aborted_ctx`
//! 或 `request_completed_ctx`/`request_failed_ctx`。`sse_aborted_ctx`/`sse_completed_ctx` 已是 SSE
//! 请求的终态（已含 `requests.failed/completed` 与 in-flight 归还），不再重复调用
//! `request_failed_ctx`，避免重复计数。

use std::fmt;
use std::io;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::body::{Body as AxumBody, HttpBody};
use bytes::{Bytes, BytesMut};
use futures_util::Stream;
use http::header::{ALLOW, CONTENT_LENGTH, CONTENT_TYPE};
use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode};
use http_body_util::BodyExt;
use httpx_metrics::{Metrics, RequestCtx, RequestMeta};
use httpx_tunnel::{
    OutboundRequest, TunnelChunkStream, TunnelRequestError, TunnelResponse, TunnelStreamError,
};
use httpx_types::normalize_ip;
use serde_json::json;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::headers;
use crate::runtime::{AcquireError, InflightGuard, ProxyRuntime, WaitClientOutcome};

/// 无在线隧道客户端时，代理请求等待客户端接入/重连的短窗口。
///
/// 覆盖客户端周期重连、配置热更新断连重连、服务端重启后客户端退避重连等空窗；窗口耗尽仍无
/// 可用客户端才返回 `503 NO_CLIENT_CONNECTED`。实例停止/accepting=false 会立即唤醒等待并失败。
const NO_CLIENT_WAIT: Duration = Duration::from_secs(3);

/// 响应体类型：`axum::body::Body` 擦除 `Full<Bytes>` 与 SSE 流，并直接实现 hyper 需要的
/// `http_body::Body`（无需本 crate 直接依赖 `http-body`）。
pub type ProxyBody = AxumBody;

/// 访问日志字段（仅记录实例、方法、无 query 的路径、状态、耗时、响应字节、来源 IP；绝不记录
/// query 值、请求/响应头、请求/响应体或任何令牌）。
#[derive(Clone)]
struct AccessInfo {
    instance_id: Uuid,
    method: String,
    path: String,
    client_ip: String,
}

fn log_access(
    access: &AccessInfo,
    status: u16,
    elapsed: Duration,
    bytes: u64,
    blocked: bool,
    aborted: bool,
) {
    info!(
        target: "proxy",
        instance_id = %access.instance_id,
        method = %access.method,
        path = %access.path,
        status,
        duration_ms = elapsed.as_millis() as u64,
        bytes,
        client_ip = %access.client_ip,
        blocked,
        aborted,
        "proxy access"
    );
}

/// 从请求 URI 提取原始 path+query（不做解码/点段规范化；绝对形式 URI 也仅取 `path_and_query`，
/// 其 authority 绝不参与路由）。缺失时按 architecture §9.2 归一为 `/`。
fn raw_target_from_uri(uri: &http::Uri) -> String {
    uri.path_and_query()
        .map(|path_and_query| path_and_query.as_str().to_owned())
        .unwrap_or_else(|| "/".to_owned())
}

/// 构造 JSON 错误信封响应（`{"error":{"code","message"}}`，`Content-Type:
/// application/json; charset=utf-8`），同时返回响应体字节数供访问日志/Metrics 使用。
fn json_error(status: StatusCode, code: &str, message: &str) -> (Response<ProxyBody>, u64) {
    let payload = json!({"error": {"code": code, "message": message}});
    let bytes = serde_json::to_vec(&payload).unwrap_or_else(|_| {
        br#"{"error":{"code":"INTERNAL_ERROR","message":"internal error"}}"#.to_vec()
    });
    let bytes = Bytes::from(bytes);
    let len = bytes.len() as u64;
    let mut response = Response::new(ProxyBody::from(bytes));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("application/json; charset=utf-8"),
    );
    (response, len)
}

/// `TunnelRequestError` → 下游 HTTP 状态/错误码/通用消息/指标 category（architecture §9.5）。
///
/// - `Target*` 失败：`category="target"`，用于消费 `target_outcome_ctx` 在 Failed/Aborted 时登记
///   的待抵扣额度（避免 errors.target 重复计；target.failures 只由 tunnel 计一次）；
/// - `ClientGone`：502，`category="tunnel.client"`（故障类，计入 errors.tunnel.client）；
/// - `Internal`：502，`category="handle.error"`；
/// - `Cancelled`：仅下游已取消，502 + 非故障类 `downstream_closed`。
///
/// 消息均为固定通用文本，不回显目标主机、请求头、请求体或令牌。
struct MappedError {
    status: StatusCode,
    code: &'static str,
    message: &'static str,
    category: &'static str,
}

fn map_tunnel_error(err: TunnelRequestError) -> MappedError {
    match err {
        TunnelRequestError::ClientGone => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "上游隧道客户端连接已断开",
            category: "tunnel.client",
        },
        TunnelRequestError::TargetUnreachable => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "无法连接目标服务",
            category: "target",
        },
        TunnelRequestError::TargetConnectTimeout => MappedError {
            status: StatusCode::GATEWAY_TIMEOUT,
            code: "GATEWAY_TIMEOUT",
            message: "连接目标服务超时",
            category: "target",
        },
        TunnelRequestError::TargetResponseTimeout => MappedError {
            status: StatusCode::GATEWAY_TIMEOUT,
            code: "GATEWAY_TIMEOUT",
            message: "等待目标响应超时",
            category: "target",
        },
        TunnelRequestError::TargetTls => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "目标服务 TLS 握手失败",
            category: "target",
        },
        TunnelRequestError::TargetProtocol => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "目标服务返回了非法响应",
            category: "target",
        },
        TunnelRequestError::TargetFailedAfterHeaders => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "目标服务响应中断",
            category: "target",
        },
        TunnelRequestError::Cancelled => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "请求已取消",
            category: "downstream_closed",
        },
        TunnelRequestError::Internal => MappedError {
            status: StatusCode::BAD_GATEWAY,
            code: "BAD_GATEWAY",
            message: "上游处理失败",
            category: "handle.error",
        },
    }
}

/// 已接纳请求的生命周期守卫：持有 `RequestCtx`、并发名额和访问日志上下文；显式终态方法将
/// `finished=true` 并取走 `ctx`/`inflight`。若 handler future 被 Drop（下游断开/连接取消）而
/// 尚未终态，Drop 记一次 `request_failed_ctx(ctx, None, "downstream_closed", elapsed)`（非故障类，
/// 不加 errors；归还 metrics in-flight 与运行并发名额）并记录 aborted 访问日志。
struct RequestLifecycle {
    runtime: Arc<ProxyRuntime>,
    ctx: Option<RequestCtx>,
    inflight: Option<InflightGuard>,
    access: AccessInfo,
    started: Instant,
    finished: bool,
}

impl RequestLifecycle {
    fn new(
        runtime: Arc<ProxyRuntime>,
        ctx: RequestCtx,
        access: AccessInfo,
        started: Instant,
        inflight: Option<InflightGuard>,
    ) -> Self {
        Self {
            runtime,
            ctx: Some(ctx),
            inflight,
            access,
            started,
            finished: false,
        }
    }

    fn record_body_read(&self, bytes: u64) {
        if let Some(ctx) = &self.ctx {
            self.runtime.metrics().request_body_read_ctx(ctx, bytes);
        }
    }

    fn complete_buffered(&mut self, status: u16, bytes: u64) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(ctx) = self.ctx.take() {
            let elapsed = self.started.elapsed();
            self.runtime
                .metrics()
                .request_completed_ctx(&ctx, status, bytes, elapsed);
            log_access(&self.access, status, elapsed, bytes, false, false);
        }
        self.inflight.take();
    }

    fn fail(&mut self, status: u16, category: &str, bytes: u64) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(ctx) = self.ctx.take() {
            let elapsed = self.started.elapsed();
            self.runtime
                .metrics()
                .request_failed_ctx(&ctx, Some(status), category, elapsed);
            log_access(&self.access, status, elapsed, bytes, false, false);
        }
        self.inflight.take();
    }

    /// SSE 响应头下发前调用：只有 tracked ctx 才记无令牌事件 `sse_started`（disabled/untracked 跳过）。
    fn record_sse_started(&self, status: u16) {
        if let Some(ctx) = &self.ctx {
            if ctx.is_tracked() {
                self.runtime
                    .metrics()
                    .sse_started(ctx.instance_id(), status);
            }
        }
    }

    /// 进入 SSE 流式响应：把 ctx / 并发名额 / 访问上下文移交给 `SseBridge`，之后由流本身负责
    /// 终态（正常 `sse_completed_ctx`、错误或 Drop `sse_aborted_ctx` + `chunks.abort()`）。
    fn take_for_sse(&mut self, status: u16, chunks: TunnelChunkStream) -> SseBridge {
        self.finished = true;
        let ctx = self.ctx.take();
        let inflight = self.inflight.take();
        SseBridge {
            chunks,
            ctx,
            inflight,
            metrics: Arc::clone(self.runtime.metrics()),
            access: self.access.clone(),
            started: self.started,
            status,
            bytes: 0,
            finished: false,
        }
    }
}

impl Drop for RequestLifecycle {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(ctx) = self.ctx.take() {
            let elapsed = self.started.elapsed();
            self.runtime
                .metrics()
                .request_failed_ctx(&ctx, None, "downstream_closed", elapsed);
            log_access(&self.access, 0, elapsed, 0, false, true);
        }
        self.inflight.take();
    }
}

/// SSE 响应体桥接：包装 `TunnelChunkStream` 作为 hyper `Body` 的流式数据源。
///
/// - 每产出一个 `Bytes` 块：`sse_event_ctx(&ctx, len)`（`sse.events+1`、`sse.bytes`、
///   `http.responseBytes`、per-IP/path responseBytes）；
/// - 正常结束（`SSE_END` → `None`）：`sse_completed_ctx(&ctx, elapsed)`（completed+1、duration.sse、
///   metrics in-flight 归还）并记非 aborted 访问日志；
/// - 上游错误（目标已发头后失败/隧道断开等）：`sse_aborted_ctx(&ctx, elapsed)` 并向 hyper 返回
///   body error，使下游观察到异常终止而非正常结束；
/// - 下游 Drop（客户端断开/连接被取消/强制停止）：先 `chunks.abort()`（幂等发送
///   `ABORT(DOWNSTREAM_CLOSED)`，tunnel 内补 `target_outcome_ctx(Cancelled)` 并清理），再
///   `sse_aborted_ctx(&ctx, elapsed)`。所有终态都释放持有到流结束的并发名额。
struct SseBridge {
    chunks: TunnelChunkStream,
    ctx: Option<RequestCtx>,
    inflight: Option<InflightGuard>,
    metrics: Arc<Metrics>,
    access: AccessInfo,
    started: Instant,
    status: u16,
    bytes: u64,
    finished: bool,
}

impl Stream for SseBridge {
    type Item = Result<Bytes, io::Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.finished {
            return Poll::Ready(None);
        }
        match Pin::new(&mut this.chunks).poll_next(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(Ok(data))) => {
                let len = data.len() as u64;
                this.bytes = this.bytes.saturating_add(len);
                if let Some(ctx) = &this.ctx {
                    this.metrics.sse_event_ctx(ctx, len);
                }
                Poll::Ready(Some(Ok(data)))
            }
            Poll::Ready(Some(Err(err))) => {
                this.finished = true;
                let elapsed = this.started.elapsed();
                if let Some(ctx) = this.ctx.take() {
                    this.metrics.sse_aborted_ctx(&ctx, elapsed);
                }
                log_access(&this.access, this.status, elapsed, this.bytes, false, true);
                this.inflight.take();
                let message = match err {
                    TunnelStreamError::Aborted(_) => "upstream SSE stream aborted",
                    TunnelStreamError::ClientGone => "tunnel client disconnected",
                    TunnelStreamError::Protocol(_) => "upstream SSE protocol error",
                };
                Poll::Ready(Some(Err(io::Error::other(message))))
            }
            Poll::Ready(None) => {
                this.finished = true;
                let elapsed = this.started.elapsed();
                if let Some(ctx) = this.ctx.take() {
                    this.metrics.sse_completed_ctx(&ctx, elapsed);
                }
                log_access(&this.access, this.status, elapsed, this.bytes, false, false);
                this.inflight.take();
                Poll::Ready(None)
            }
        }
    }
}

impl Drop for SseBridge {
    fn drop(&mut self) {
        if self.finished {
            return;
        }
        self.finished = true;
        // 下游断开/连接被强制取消：幂等通知隧道客户端取消目标请求（ABORT DOWNSTREAM_CLOSED）。
        self.chunks.abort();
        let elapsed = self.started.elapsed();
        if let Some(ctx) = self.ctx.take() {
            self.metrics.sse_aborted_ctx(&ctx, elapsed);
        }
        log_access(&self.access, self.status, elapsed, self.bytes, false, true);
        self.inflight.take();
    }
}

/// 声明式 `Content-Length`（仅单个合法十进制值；超限预检用）。
fn declared_content_length(headers: &HeaderMap) -> Option<u64> {
    let value = headers.get(CONTENT_LENGTH)?;
    let text = value.to_str().ok()?;
    text.trim().parse::<u64>().ok()
}

enum BodyReadError {
    TooLarge,
    ReadFailed(String),
}

/// 读取完整请求体并执行 `maxBody` 限额：已知 Content-Length 超限在调用前直接拒绝；分块/未知
/// 长度逐块累计，一旦超过上限立即停止读取并返回 `TooLarge`（不保留超限数据）。
async fn read_request_body<B>(mut body: B, limit: u64) -> Result<Bytes, BodyReadError>
where
    B: HttpBody<Data = Bytes> + Unpin,
    B::Error: fmt::Display,
{
    let mut buffer = BytesMut::new();
    let mut total: u64 = 0;
    loop {
        match body.frame().await {
            None => return Ok(buffer.freeze()),
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    let len = data.len() as u64;
                    total = total.saturating_add(len);
                    if total > limit {
                        return Err(BodyReadError::TooLarge);
                    }
                    buffer.extend_from_slice(&data);
                }
            }
            Some(Err(err)) => return Err(BodyReadError::ReadFailed(err.to_string())),
        }
    }
}

/// 处理一个已完成 TLS 握手的下游 HTTP 请求（hyper service 入口；也可被单元测试以 `Full<Bytes>`/
/// 自定义 `HttpBody` 直接调用）。
///
/// `peer_ip` 是 TLS 握手前记录的 TCP 对端地址 IP；所有响应（含错误 JSON/白名单 403 文本）
/// 都返回 `Response<ProxyBody>`，正常路径永不 panic/不泄露秘密。并发名额在 SSE 场景下由响应体
/// 流持有到流结束/下游 Drop，因此调用方必须实际 poll/写出响应体（hyper 自动完成）。
pub async fn handle_request<B>(
    runtime: Arc<ProxyRuntime>,
    peer_ip: IpAddr,
    req: Request<B>,
) -> Response<ProxyBody>
where
    B: HttpBody<Data = Bytes> + Unpin + Send + 'static,
    B::Error: fmt::Display,
{
    let started = Instant::now();
    let instance = runtime.instance_id();
    let client_ip = normalize_ip(peer_ip);
    let method_raw = req.method().as_str().to_owned();
    let raw_target = raw_target_from_uri(req.uri());
    let path_raw = headers::path_without_query(&raw_target).to_owned();
    let access = AccessInfo {
        instance_id: instance,
        method: method_raw.clone(),
        path: path_raw.clone(),
        client_ip,
    };

    // 热配置快照在每个请求入口读取一次：白名单、并发上限、读体上限与 accepting 来自同一版本。
    let hot = runtime.proxy_config();
    if !runtime.is_accepting() || !hot.accepting {
        let (response, bytes) = json_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "SERVICE_UNAVAILABLE",
            "实例正在停止，暂不可用",
        );
        log_access(&access, 503, started.elapsed(), bytes, false, false);
        return response;
    }

    // 白名单：不读请求体、不接纳（http.requests 不增加）、不联系目标；403 文本响应严格匹配契约。
    if !hot.ip_whitelist.allows(peer_ip) {
        runtime.metrics().request_blocked(instance, peer_ip);
        // 显式 warn 事件：把被拦截的来源 IP 与路径写进可读 message，便于在日志页直接看到/搜索
        // 需要放行的来源 IP（同时保留 client_ip/blocked 等结构化字段）。
        warn!(
            target: "proxy",
            instance_id = %instance,
            method = %method_raw,
            path = %path_raw,
            status = 403,
            client_ip = %access.client_ip,
            blocked = true,
            "IP 不在白名单，请求被拦截 client_ip={} method={} path={}",
            access.client_ip,
            access.method,
            access.path
        );
        let body = Bytes::from_static(b"Forbidden: IP not allowed");
        let mut response = Response::new(ProxyBody::from(body.clone()));
        *response.status_mut() = StatusCode::FORBIDDEN;
        response
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("text/plain"));
        log_access(
            &access,
            403,
            started.elapsed(),
            body.len() as u64,
            true,
            false,
        );
        return response;
    }

    // 接纳：`request_admitted` 必须在白名单之后；ctx 保存并贯穿所有后续 `*_ctx` 埋点。
    let ctx = runtime.metrics().request_admitted(
        instance,
        &RequestMeta::new(peer_ip, path_raw.clone(), method_raw.clone()),
    );
    let tunnel_ctx = ctx.clone();
    let guard = match runtime.try_acquire(hot.max_concurrent_requests) {
        Ok(guard) => guard,
        Err(err) => {
            let mut lifecycle =
                RequestLifecycle::new(Arc::clone(&runtime), ctx, access.clone(), started, None);
            let (status, code, message, category) = match err {
                AcquireError::AtLimit => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "CONCURRENCY_LIMIT",
                    "并发请求数已达上限",
                    "limit.concurrent",
                ),
                AcquireError::NotAccepting => (
                    StatusCode::SERVICE_UNAVAILABLE,
                    "SERVICE_UNAVAILABLE",
                    "实例正在停止，暂不可用",
                    "service_unavailable",
                ),
            };
            let (response, bytes) = json_error(status, code, message);
            lifecycle.fail(status.as_u16(), category, bytes);
            return response;
        }
    };
    let mut lifecycle = RequestLifecycle::new(
        Arc::clone(&runtime),
        ctx,
        access.clone(),
        started,
        Some(guard),
    );

    // 方法白名单（区分大小写）：CONNECT/TRACE/BREW/小写 get → 405 + Allow；不读体、不派发。
    if !headers::is_allowed_method(req.method()) {
        let (mut response, bytes) = json_error(
            StatusCode::METHOD_NOT_ALLOWED,
            "METHOD_NOT_ALLOWED",
            "请求方法不允许",
        );
        response
            .headers_mut()
            .insert(ALLOW, HeaderValue::from_static(headers::ALLOW_HEADER_VALUE));
        lifecycle.fail(405, "method", bytes);
        return response;
    }

    let (parts, incoming) = req.into_parts();
    let max_body = hot.max_request_body_bytes;
    // 已知 Content-Length 超限直接 413（不读取/不丢弃缓冲体、不派发）。
    if let Some(declared) = declared_content_length(&parts.headers) {
        if declared > max_body {
            let (response, bytes) = json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                "请求体超过大小限制",
            );
            lifecycle.fail(413, "body.too_large", bytes);
            return response;
        }
    }
    let filtered_request_headers = headers::filter_request_headers(&parts.headers);
    let body = match read_request_body(incoming, max_body).await {
        Ok(body) => body,
        Err(BodyReadError::TooLarge) => {
            let (response, bytes) = json_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "PAYLOAD_TOO_LARGE",
                "请求体超过大小限制",
            );
            lifecycle.fail(413, "body.too_large", bytes);
            return response;
        }
        Err(BodyReadError::ReadFailed(reason)) => {
            debug!(target: "proxy", error = %reason, "failed to read downstream request body");
            let (response, bytes) =
                json_error(StatusCode::BAD_REQUEST, "BAD_REQUEST", "无法读取请求体");
            lifecycle.fail(400, "request.body_read", bytes);
            return response;
        }
    };
    // 成功读取完整请求体（含 0 字节）后计入 requestBytes/size.request；413 不调用（计 0）。
    lifecycle.record_body_read(body.len() as u64);

    // round-robin 选一个在线隧道；池空/全部关闭时先等待一个短窗口（NO_CLIENT_WAIT）等待客户端
    // 接入/重连，窗口耗尽仍无客户端才返回 503 NO_CLIENT_CONNECTED（不重试、不联系目标）。
    // 等待发生在方法/读体校验之后，保持 405/413 与并发上限的原有优先级；等待期间释放并发
    // 名额（不占用 maxConcurrentRequests），客户端接入后重新获取名额并正常派发；实例停止
    // （accepting=false）会立即唤醒返回 503 SERVICE_UNAVAILABLE。
    let session = match runtime.pick_client() {
        Some(session) => session,
        None => {
            lifecycle.inflight.take();
            match runtime.wait_for_client(NO_CLIENT_WAIT).await {
                WaitClientOutcome::Client(session) => {
                    match runtime.try_acquire(hot.max_concurrent_requests) {
                        Ok(guard) => {
                            lifecycle.inflight = Some(guard);
                            session
                        }
                        Err(err) => {
                            let (status, code, message, category) = match err {
                                AcquireError::AtLimit => (
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    "CONCURRENCY_LIMIT",
                                    "并发请求数已达上限",
                                    "limit.concurrent",
                                ),
                                AcquireError::NotAccepting => (
                                    StatusCode::SERVICE_UNAVAILABLE,
                                    "SERVICE_UNAVAILABLE",
                                    "实例正在停止，暂不可用",
                                    "service_unavailable",
                                ),
                            };
                            let (response, bytes) = json_error(status, code, message);
                            lifecycle.fail(status.as_u16(), category, bytes);
                            return response;
                        }
                    }
                }
                WaitClientOutcome::Stopped => {
                    let (response, bytes) = json_error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "SERVICE_UNAVAILABLE",
                        "实例正在停止，暂不可用",
                    );
                    lifecycle.fail(503, "service_unavailable", bytes);
                    return response;
                }
                WaitClientOutcome::TimedOut => {
                    let (response, bytes) = json_error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "NO_CLIENT_CONNECTED",
                        "当前没有可用客户端连接",
                    );
                    lifecycle.fail(503, "no_client", bytes);
                    return response;
                }
            }
        }
    };
    let outbound = OutboundRequest {
        method: parts.method.clone(),
        raw_target,
        headers: filtered_request_headers,
        body,
    };
    // 同时监听 `session.closed()`：隧道连接断开/心跳超时/被 close 时立即把在途请求收敛为
    // ClientGone（502），不等待 request future 自行返回。`biased` 优先消费已就绪的真实结果，
    // 避免请求恰好完成与会话关闭同时就绪时误报 502。丢弃 request future 会触发其 RequestGuard
    // （ABORT/Drop 清理）；服务端 mark_closed/abort_downstream 保证 target_outcome(Cancelled) 恰一次。
    let mut session_closed = session.closed();
    let request_future = session.request_with_ctx(outbound, tunnel_ctx);
    tokio::pin!(request_future);
    let tunnel_result = tokio::select! {
        biased;
        result = &mut request_future => result,
        _ = async {
            loop {
                if *session_closed.borrow() {
                    break;
                }
                if session_closed.changed().await.is_err() {
                    break;
                }
            }
        } => Err(TunnelRequestError::ClientGone),
    };

    match tunnel_result {
        Ok(TunnelResponse::Buffered {
            status,
            headers: response_headers,
            body,
        }) => {
            let mut headers = headers::filter_response_headers(&response_headers);
            let suppress_body = parts.method == Method::HEAD
                || status == StatusCode::NO_CONTENT
                || status == StatusCode::NOT_MODIFIED;
            let body = if suppress_body {
                // HEAD：目标体为空（即使异常目标给了体也不下发）；204/304 无体语义。
                Bytes::new()
            } else {
                // 普通 buffered 响应删除目标 Content-Length，由 hyper 按实际体长重建。
                headers.remove(CONTENT_LENGTH);
                body
            };
            let bytes = body.len() as u64;
            let mut response = Response::new(ProxyBody::from(body));
            *response.status_mut() = status;
            *response.headers_mut() = headers;
            lifecycle.complete_buffered(status.as_u16(), bytes);
            response
        }
        Ok(TunnelResponse::Streaming {
            status,
            headers: response_headers,
            chunks,
        }) => {
            let mut headers = headers::filter_response_headers(&response_headers);
            headers.remove(CONTENT_LENGTH);
            lifecycle.record_sse_started(status.as_u16());
            let bridge = lifecycle.take_for_sse(status.as_u16(), chunks);
            let body = ProxyBody::from_stream(bridge);
            let mut response = Response::new(body);
            *response.status_mut() = status;
            *response.headers_mut() = headers;
            response
        }
        Err(err) => {
            let mapped = map_tunnel_error(err);
            let (response, bytes) = json_error(mapped.status, mapped.code, mapped.message);
            lifecycle.fail(mapped.status.as_u16(), mapped.category, bytes);
            response
        }
    }
}
