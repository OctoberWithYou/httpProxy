//! 监听与连接驱动：proxy HTTPS 端口 + tunnel TLS 端口两个 accept 循环、hyper 1 HTTP/1.1 驱动、
//! 隧道 TLS 握手（10s 超时）+ `accept_tunnel` 认证 + 客户端池注册（architecture §5.4/§9.2/§9.3）。
//!
//! 两个 accept 循环共享同一个 `Arc<ProxyRuntime>`：`request_stop`/`finish_stop` 通过运行时内部
//! 取消令牌停止 accept；`finish_stop` await 两个任务句柄，确保两个 `TcpListener` 均已 drop（端口
//! 释放）后才返回。已建立连接任务登记在运行时的 `JoinSet`，`finish_stop` 在宽限超时后 `abort_all`
//! 强制收尾；每个隧道连接持有一个 `ClientLease`，在 `session.closed()` 触发时 Drop 并从池中移除。

use std::collections::VecDeque;
use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use httpx_metrics::Metrics;
use httpx_tunnel::{accept_tunnel, TunnelAcceptConfig, TunnelReject};
use httpx_types::{normalize_ip, InstanceConfig};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};
use uuid::Uuid;

use crate::runtime::{ProxyRuntime, ProxyRuntimeInitError};
use crate::service;

/// TLS 握手超时（proxy 与 tunnel 端口；WBS WP-06 隧道端口固定 10s，proxy 采用同一防慢握手上限）。
pub const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// 请求头读取总时限（与 [`TLS_HANDSHAKE_TIMEOUT`] 对齐的 10s）。
///
/// 覆盖从 TLS 建立后开始读取请求行到完整请求头块（`\r\n\r\n`）到达的总时长：客户端完成 TLS 后
/// 不发送头、只发半行请求头或每若干秒只发 1 字节的慢速头，都会在到期后被 hyper 关闭连接并释放
/// 连接任务/名额；不会像仅覆盖 TLS 阶段的握手超时那样让慢连接无限占用资源。
pub const HTTP_HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// 单个请求允许的最大请求头字段数（超限由 hyper 返回 431 并关闭连接）。
///
/// 显式固定为 100（与 hyper 默认一致，避免依赖依赖库默认值变化）：大量极小头也会消耗解析/存储，
/// 限制字段数使每连接解析开销有明确上界。
pub const MAX_HTTP_HEADERS: usize = 100;

/// 请求头块（请求行 + 全部头字段）的最大字节数：32 KiB，超限返回 431 并关闭连接。
///
/// 常规代理请求头通常 <8 KiB，32 KiB 为 Authorization/Cookie/多值头留足余量；同时显式限制远低于
/// hyper 默认约 400 KiB 的连接缓冲，防止超大或慢速头部推高每连接内存。
pub const MAX_HTTP_HEADER_SIZE: usize = 32 * 1024;

/// 每个代理连接（hyper HTTP/1 读缓冲）的最大缓冲字节数：64 KiB。
///
/// 必须不小于 hyper 的最小值 8192，且大于 [`MAX_HTTP_HEADER_SIZE`] 以便完整容纳上限内的头块；
/// 请求体通过帧/流式读取逐块处理，不需要扩大整连接缓冲。每个慢/空闲连接的内存占用因此有硬上界。
pub const MAX_HTTP_BUFFER_SIZE: usize = 64 * 1024;

/// 每个实例同时存活的代理入口连接任务上限（TLS 握手中 + HTTP 连接/keep-alive）：256。
///
/// 每个任务最多持有 TLS 会话与 64 KiB HTTP 读缓冲；256 个连接使任务数与内存有硬上界（即使面对
/// 大量半开 TCP、慢 TLS 或 TLS 后不发头的慢 HTTP 连接）。
///
/// 名额已满时，accept 循环淘汰最旧的“尚未完成 TLS + 首个完整请求头”的待定连接以给新连接让路；
/// 已开始处理请求的连接（established）不会被淘汰，如果名额全被已建立连接占用则拒绝新 TCP
/// （立即关闭）。这样慢头/半开连接洪水不会饿死正常的新请求（新请求到达时淘汰一个待定慢连接并
/// 立即握手/处理），同时连接总量严格不超过本上限。
pub const MAX_PROXY_CONNECTIONS: usize = 256;

/// 每个实例同时存活的隧道入口连接任务上限（TLS 握手中 + 预认证 + 已认证会话）：64。
///
/// 与代理入口同样使用 Semaphore + 待定连接淘汰：大量半开 TLS/预认证隧道连接被限制在 64 个任务内，
/// 新到达的合法隧道客户端可淘汰最旧待定连接；已认证在线客户端不会被淘汰。
pub const MAX_TUNNEL_CONNECTIONS: usize = 64;

/// 淘汰一个待定连接后等待其释放 Semaphore permit 的最长时间。
///
/// 被淘汰连接通过 per-connection `CancellationToken` 在 TLS 握手或 HTTP 头读取的 `select!` 中立即
/// 退出（正常在毫秒级释放 permit）；500ms 上限防止异常调度下 accept 循环被无限阻塞，超时则丢弃
/// 新连接、由旧任务继续完成取消清理。
const ADMISSION_EVICTION_WAIT: Duration = Duration::from_millis(500);

/// 已绑定并设为非阻塞的两个监听 socket（由实例管理器在启动时绑定并传入；`spawn_instance_servers`
/// 负责转换为 tokio listener 并在 stop 时释放）。
pub struct InstanceListeners {
    /// 代理 HTTPS 入口监听（下游客户端）。
    pub proxy: std::net::TcpListener,
    /// 隧道 TLS 入口监听（httpx-client）。
    pub tunnel: std::net::TcpListener,
}

/// `spawn_instance_servers` 的返回值：共享运行时句柄 + accept 任务全部退出（监听 socket 已释放）
/// 后完成的 join handle。
pub struct InstanceServerHandles {
    /// 与 `httpx-server` 实例管理器共享的代理运行时。
    pub runtime: Arc<ProxyRuntime>,
    /// accept 循环全部退出（正常停止后）时完成；管理器可持有并在 stop 时 await/abort。
    pub join: JoinHandle<()>,
}

/// 待定连接记录：per-connection 取消令牌，用于在名额已满时淘汰最旧的尚未完成首请求头/TLS 认证的连接。
struct PendingEntry {
    id: u64,
    cancel: CancellationToken,
}

/// 待定（未完成 TLS + 首个完整 HTTP 头 / 未完成隧道认证）连接注册表，FIFO 淘汰顺序。
struct PendingRegistry {
    next_id: AtomicU64,
    entries: Mutex<VecDeque<PendingEntry>>,
}

impl PendingRegistry {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            next_id: AtomicU64::new(0),
            entries: Mutex::new(VecDeque::new()),
        })
    }

    fn register(self: &Arc<Self>, cancel: CancellationToken) -> Arc<PendingConnection> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        lock_pending(&self.entries).push_back(PendingEntry { id, cancel });
        Arc::new(PendingConnection {
            registry: Arc::clone(self),
            id,
            pending: AtomicBool::new(true),
        })
    }

    fn remove(&self, id: u64) {
        lock_pending(&self.entries).retain(|entry| entry.id != id);
    }

    /// 淘汰最旧待定连接：取消其 per-connection 令牌使其退出握手/头读取并释放 permit。
    /// 没有待定连接（名额全由已建立连接占用）时返回 `false`。
    fn evict_oldest(&self) -> bool {
        let oldest = lock_pending(&self.entries).pop_front();
        match oldest {
            Some(entry) => {
                entry.cancel.cancel();
                true
            }
            None => false,
        }
    }
}

fn lock_pending(
    entries: &Mutex<VecDeque<PendingEntry>>,
) -> std::sync::MutexGuard<'_, VecDeque<PendingEntry>> {
    entries
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 单个连接任务的待定状态守卫：
/// - 首次完整请求头交给 `service_fn`（或隧道 `accept_tunnel` 认证成功）时调用 `mark_established`；
/// - 在此之前连接任务结束/被取消/被淘汰时由 `Drop` 从注册表移除（幂等）。
struct PendingConnection {
    registry: Arc<PendingRegistry>,
    id: u64,
    pending: AtomicBool,
}

impl PendingConnection {
    fn mark_established(&self) {
        if self.pending.swap(false, Ordering::AcqRel) {
            self.registry.remove(self.id);
        }
    }
}

impl Drop for PendingConnection {
    fn drop(&mut self) {
        self.mark_established();
    }
}

/// 入口连接并发准入：`Semaphore` 硬上限 + 待定连接 FIFO 淘汰注册表。
struct ConnectionAdmission {
    semaphore: Arc<Semaphore>,
    pending: Arc<PendingRegistry>,
}

impl ConnectionAdmission {
    fn new(limit: usize) -> Arc<Self> {
        Arc::new(Self {
            semaphore: Arc::new(Semaphore::new(limit)),
            pending: PendingRegistry::new(),
        })
    }

    /// 获取一个连接 permit：
    /// 1. 有空闲名额：`try_acquire_owned` 立即取得；
    /// 2. 名额已满：尝试淘汰最旧待定连接（取消其令牌），等待其释放 permit（至多
    ///    [`ADMISSION_EVICTION_WAIT`]）；
    /// 3. 没有待定连接可淘汰（全部为已建立连接）或等待释放超时：返回 `None`，调用方丢弃新 TCP。
    async fn acquire(&self) -> Option<OwnedSemaphorePermit> {
        if let Ok(permit) = Arc::clone(&self.semaphore).try_acquire_owned() {
            return Some(permit);
        }
        if !self.pending.evict_oldest() {
            return None;
        }
        match tokio::time::timeout(
            ADMISSION_EVICTION_WAIT,
            Arc::clone(&self.semaphore).acquire_owned(),
        )
        .await
        {
            Ok(Ok(permit)) => Some(permit),
            _ => None,
        }
    }

    fn register(&self, cancel: CancellationToken) -> Arc<PendingConnection> {
        self.pending.register(cancel)
    }
}

/// TLS 握手结果分类（proxy/tunnel 共用）：取消由实例停止驱动，不计入失败指标。
enum TlsAcceptError {
    Cancelled,
    TimedOut,
    Failed(io::Error),
}

/// TLS 握手同时受 10s 总时限与连接级 `conn_token` 约束：
/// - `biased` 先检查取消，保证实例停止/外部 cancel 时即使对端已发完整 ClientHello 也不再继续；
/// - 正常握手超过 [`TLS_HANDSHAKE_TIMEOUT`] 归为超时；
/// - 分支被 cancel 抢占时 drop 整个 acceptor future，底层 TCP 随之关闭（不会泄漏 fd/任务）。
async fn accept_tls(
    acceptor: &TlsAcceptor,
    tcp: TcpStream,
    conn_token: &CancellationToken,
) -> Result<tokio_rustls::server::TlsStream<TcpStream>, TlsAcceptError> {
    let handshake = tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(tcp));
    tokio::select! {
        biased;
        _ = conn_token.cancelled() => Err(TlsAcceptError::Cancelled),
        result = handshake => match result {
            Ok(Ok(stream)) => Ok(stream),
            Ok(Err(err)) => Err(TlsAcceptError::Failed(err)),
            Err(_elapsed) => Err(TlsAcceptError::TimedOut),
        }
    }
}

/// 包装 accept 任务的退出计数守卫：任务返回/被取消/panic unwind 时递减 `accept_remaining` 并
/// 唤醒 `wait_accept_done`（进而完成 `InstanceServerHandles.join`）。
struct AcceptFinishGuard(Arc<ProxyRuntime>);

impl Drop for AcceptFinishGuard {
    fn drop(&mut self) {
        self.0.accept_task_finished();
    }
}

async fn run_accept_task<F>(runtime: Arc<ProxyRuntime>, future: F)
where
    F: Future<Output = ()>,
{
    let _finish = AcceptFinishGuard(Arc::clone(&runtime));
    future.await;
}

/// 启动实例的 proxy + tunnel 两个监听任务：
///
/// - 构造 `ProxyRuntime`（白名单/限额/压缩/隧道连接参数投影，校验 `ipWhitelist`）；
/// - proxy 端口：并发准入（[`MAX_PROXY_CONNECTIONS`]）→ TLS 握手（10s 超时且响应连接取消）→
///   hyper 1 HTTP/1.1 `serve_connection`（显式 [`HTTP_HEADER_READ_TIMEOUT`] / [`MAX_HTTP_HEADERS`] /
///   [`MAX_HTTP_HEADER_SIZE`] / [`MAX_HTTP_BUFFER_SIZE`]，Slowloris/半开连接有界）→
///   [`service::handle_request`]；
/// - tunnel 端口：并发准入（[`MAX_TUNNEL_CONNECTIONS`]）→ TLS 握手（[`TLS_HANDSHAKE_TIMEOUT`]，响应
///   连接取消）→ `accept_tunnel`（预认证/令牌/心跳/帧任务）→ 成功则
///   `runtime.add_client(session)` 取得 `ClientLease` 并等待 `session.closed()` 后 Drop；失败记录
///   `metrics.error(Some(instance), "tunnel.client")` 与不含令牌的日志；
/// - 每个新隧道连接通过共享 `Arc<ArcSwap<TunnelRuntimeConfig>>` 读取当时的令牌/目标/压缩等参数；
/// - 外部 `cancel` 触发时 watcher 停止 accept、关闭在线客户端并强制关闭连接。
///
/// - `acceptor` / `tunnel_acceptor`：分别用于代理入口（HTTP/1.1，不协商 ALPN）与隧道端口
///   （HPX3，声明 ALPN `h2`/`http/1.1` 并启用会话恢复缓存）的 TLS acceptor；
/// - 返回时两个监听 socket 已由调用方绑定并立即能 accept（任务已 spawn，无额外启动等待）。
pub fn spawn_instance_servers(
    instance_id: Uuid,
    config: InstanceConfig,
    listeners: InstanceListeners,
    acceptor: TlsAcceptor,
    tunnel_acceptor: TlsAcceptor,
    metrics: Arc<Metrics>,
    cancel: CancellationToken,
) -> Result<InstanceServerHandles, io::Error> {
    let runtime = ProxyRuntime::new(instance_id, &config, metrics).map_err(|err| match err {
        ProxyRuntimeInitError::InvalidWhitelist(message)
        | ProxyRuntimeInitError::InvalidTunnelWhitelist(message) => {
            io::Error::new(io::ErrorKind::InvalidInput, message)
        }
    })?;

    listeners.proxy.set_nonblocking(true)?;
    listeners.tunnel.set_nonblocking(true)?;
    let proxy_listener = TcpListener::from_std(listeners.proxy)?;
    let tunnel_listener = TcpListener::from_std(listeners.tunnel)?;

    runtime.start_cancel_watcher(cancel.clone());
    runtime.expect_accept_tasks(2);
    let proxy_admission = ConnectionAdmission::new(MAX_PROXY_CONNECTIONS);
    let tunnel_admission = ConnectionAdmission::new(MAX_TUNNEL_CONNECTIONS);

    let proxy_runtime = Arc::clone(&runtime);
    let proxy_acceptor = acceptor.clone();
    let proxy_cancel = cancel.clone();
    let proxy_guard_runtime = Arc::clone(&runtime);
    let proxy_handle = tokio::spawn(async move {
        run_accept_task(
            proxy_guard_runtime,
            proxy_accept_loop(
                proxy_runtime,
                proxy_listener,
                proxy_acceptor,
                proxy_cancel,
                proxy_admission,
            ),
        )
        .await;
    });
    runtime.register_accept_task(proxy_handle);

    let tunnel_runtime = Arc::clone(&runtime);
    let tunnel_guard_runtime = Arc::clone(&runtime);
    let tunnel_handle = tokio::spawn(async move {
        run_accept_task(
            tunnel_guard_runtime,
            tunnel_accept_loop(
                tunnel_runtime,
                tunnel_listener,
                tunnel_acceptor,
                cancel,
                tunnel_admission,
            ),
        )
        .await;
    });
    runtime.register_accept_task(tunnel_handle);

    let join_runtime = Arc::clone(&runtime);
    let join = tokio::spawn(async move {
        join_runtime.wait_accept_done().await;
    });
    Ok(InstanceServerHandles { runtime, join })
}

async fn proxy_accept_loop(
    runtime: Arc<ProxyRuntime>,
    listener: TcpListener,
    acceptor: TlsAcceptor,
    external_cancel: CancellationToken,
    admission: Arc<ConnectionAdmission>,
) {
    let accept_cancel = runtime.accept_token();
    let conn_token = runtime.connection_token();
    info!(
        target: "proxy",
        instance_id = %runtime.instance_id(),
        port = listener.local_addr().ok().map(|addr| addr.port()),
        "proxy listener started"
    );
    loop {
        tokio::select! {
            biased;
            _ = accept_cancel.cancelled() => break,
            _ = external_cancel.cancelled() => break,
            accepted = listener.accept() => match accepted {
                Ok((tcp, peer)) => {
                    if !runtime.is_accepting() {
                        // 停止期间已 accept 的连接直接丢弃（新连接被拒绝/复位）。
                        drop(tcp);
                        continue;
                    }
                    let Some(permit) = admission.acquire().await else {
                        // 没有空闲名额且无待定连接可淘汰（全部为已建立连接）：直接丢弃新 TCP。
                        debug!(
                            target: "proxy",
                            instance_id = %runtime.instance_id(),
                            remote_ip = %peer.ip(),
                            limit = MAX_PROXY_CONNECTIONS,
                            "proxy connection rejected: connection limit reached"
                        );
                        drop(tcp);
                        continue;
                    };
                    if !runtime.is_accepting() {
                        drop(permit);
                        drop(tcp);
                        continue;
                    }
                    let conn_cancel = conn_token.child_token();
                    let pending = admission.register(conn_cancel.clone());
                    let conn_runtime = Arc::clone(&runtime);
                    let conn_acceptor = acceptor.clone();
                    runtime.spawn_connection(async move {
                        // permit 持有至连接任务结束/取消/被淘汰；pending 在首个完整请求头解析前
                        // 可被淘汰，解析后 mark_established 从候选队列移除。
                        let _permit = permit;
                        serve_proxy_connection(
                            conn_runtime,
                            conn_acceptor,
                            tcp,
                            peer,
                            conn_cancel,
                            pending,
                        )
                        .await;
                    });
                }
                Err(err) => {
                    if accept_cancel.is_cancelled() || external_cancel.is_cancelled() {
                        break;
                    }
                    warn!(
                        target: "proxy",
                        instance_id = %runtime.instance_id(),
                        error = %err,
                        "proxy accept error; retrying"
                    );
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
        }
    }
    debug!(target: "proxy", instance_id = %runtime.instance_id(), "proxy accept loop stopped");
}

async fn serve_proxy_connection(
    runtime: Arc<ProxyRuntime>,
    acceptor: TlsAcceptor,
    tcp: TcpStream,
    peer: SocketAddr,
    conn_token: CancellationToken,
    pending: Arc<PendingConnection>,
) {
    let _active = runtime.track_proxy_connection();
    let tls = match accept_tls(&acceptor, tcp, &conn_token).await {
        Ok(stream) => stream,
        Err(TlsAcceptError::Cancelled) => {
            debug!(
                target: "proxy",
                instance_id = %runtime.instance_id(),
                remote_ip = %peer.ip(),
                "proxy TLS handshake cancelled by shutdown"
            );
            return;
        }
        Err(TlsAcceptError::Failed(err)) => {
            debug!(
                target: "proxy",
                instance_id = %runtime.instance_id(),
                remote_ip = %peer.ip(),
                error = %err,
                "proxy TLS handshake failed"
            );
            return;
        }
        Err(TlsAcceptError::TimedOut) => {
            debug!(
                target: "proxy",
                instance_id = %runtime.instance_id(),
                remote_ip = %peer.ip(),
                "proxy TLS handshake timed out"
            );
            return;
        }
    };
    let io = TokioIo::new(tls);
    let service_runtime = Arc::clone(&runtime);
    let peer_ip = peer.ip();
    let service_pending = Arc::clone(&pending);
    let service = service_fn(move |req| {
        // 完整请求头已解析并进入服务：不再是待定连接（不会成为名额淘汰候选）。
        service_pending.mark_established();
        let runtime = Arc::clone(&service_runtime);
        async move { Ok::<_, Infallible>(service::handle_request(runtime, peer_ip, req).await) }
    });
    // Why：hyper 只有在显式提供 Timer 后才会执行 header_read_timeout（未配置 Timer 时配置该超时
    // 会在连接驱动中 panic）；TokioTimer 让 10s 头读取总时限真实生效。显式 max_headers /
    // max_header_size 在解析阶段拒绝过多/过大请求头（431 并关闭），max_buf_size 为每连接读缓冲
    // 设硬上界，避免慢速/半开连接无界占用任务与内存。
    let mut builder = http1::Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(HTTP_HEADER_READ_TIMEOUT)
        .max_headers(MAX_HTTP_HEADERS)
        .max_header_size(MAX_HTTP_HEADER_SIZE)
        .max_buf_size(MAX_HTTP_BUFFER_SIZE);
    let connection = builder.serve_connection(io, service);
    tokio::pin!(connection);
    tokio::select! {
        _ = conn_token.cancelled() => {
            debug!(
                target: "proxy",
                instance_id = %runtime.instance_id(),
                remote_ip = %peer.ip(),
                "proxy connection closed by shutdown"
            );
        }
        result = &mut connection => {
            if let Err(err) = result {
                debug!(
                    target: "proxy",
                    instance_id = %runtime.instance_id(),
                    remote_ip = %peer.ip(),
                    error = %err,
                    "proxy HTTP connection ended with error"
                );
            }
        }
    }
}

async fn tunnel_accept_loop(
    runtime: Arc<ProxyRuntime>,
    listener: TcpListener,
    acceptor: TlsAcceptor,
    external_cancel: CancellationToken,
    admission: Arc<ConnectionAdmission>,
) {
    let accept_cancel = runtime.accept_token();
    let conn_token = runtime.connection_token();
    info!(
        target: "tunnel",
        instance_id = %runtime.instance_id(),
        port = listener.local_addr().ok().map(|addr| addr.port()),
        "tunnel listener started"
    );
    loop {
        tokio::select! {
            biased;
            _ = accept_cancel.cancelled() => break,
            _ = external_cancel.cancelled() => break,
            accepted = listener.accept() => match accepted {
                Ok((tcp, peer)) => {
                    if !runtime.is_accepting() {
                        drop(tcp);
                        continue;
                    }
                    // 隧道客户端来源 IP 白名单：在准入/TLS 握手/认证之前按 TCP 对端 IP 判断；
                    // 未命中直接关闭 TCP，不占 connectedClients、不进入认证，客户端按网络错误退避重试。
                    let hot = runtime.proxy_config();
                    if !hot.tunnel_ip_whitelist.allows(peer.ip()) {
                        runtime
                            .metrics()
                            .error(Some(runtime.instance_id()), "tunnel.client");
                        let client_ip = normalize_ip(peer.ip());
                        warn!(
                            target: "tunnel",
                            instance_id = %runtime.instance_id(),
                            remote_ip = %peer.ip(),
                            client_ip = %client_ip,
                            reason = "ip_not_allowed",
                            "隧道客户端 IP 不在白名单，拒绝连接 client_ip={} reason=ip_not_allowed",
                            client_ip
                        );
                        drop(tcp);
                        continue;
                    }
                    let Some(permit) = admission.acquire().await else {
                        debug!(
                            target: "tunnel",
                            instance_id = %runtime.instance_id(),
                            remote_ip = %peer.ip(),
                            limit = MAX_TUNNEL_CONNECTIONS,
                            "tunnel connection rejected: connection limit reached"
                        );
                        drop(tcp);
                        continue;
                    };
                    if !runtime.is_accepting() {
                        drop(permit);
                        drop(tcp);
                        continue;
                    }
                    let conn_cancel = conn_token.child_token();
                    let pending = admission.register(conn_cancel.clone());
                    let conn_runtime = Arc::clone(&runtime);
                    let conn_acceptor = acceptor.clone();
                    runtime.spawn_connection(async move {
                        let _permit = permit;
                        serve_tunnel_connection(
                            conn_runtime,
                            conn_acceptor,
                            tcp,
                            peer,
                            conn_cancel,
                            pending,
                        )
                        .await;
                    });
                }
                Err(err) => {
                    if accept_cancel.is_cancelled() || external_cancel.is_cancelled() {
                        break;
                    }
                    warn!(
                        target: "tunnel",
                        instance_id = %runtime.instance_id(),
                        error = %err,
                        "tunnel accept error; retrying"
                    );
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            }
        }
    }
    debug!(target: "tunnel", instance_id = %runtime.instance_id(), "tunnel accept loop stopped");
}

async fn serve_tunnel_connection(
    runtime: Arc<ProxyRuntime>,
    acceptor: TlsAcceptor,
    tcp: TcpStream,
    peer: SocketAddr,
    conn_token: CancellationToken,
    pending: Arc<PendingConnection>,
) {
    let _active = runtime.track_tunnel_connection();
    let instance_id = runtime.instance_id();
    let tls = match accept_tls(&acceptor, tcp, &conn_token).await {
        Ok(stream) => stream,
        Err(TlsAcceptError::Cancelled) => {
            // 实例停止/外部取消导致的握手取消不属于隧道客户端失败，不增加 tunnel.client。
            debug!(
                target: "tunnel",
                instance_id = %instance_id,
                remote_ip = %peer.ip(),
                "tunnel TLS handshake cancelled by shutdown"
            );
            return;
        }
        Err(TlsAcceptError::Failed(err)) => {
            // TLS 握手失败不产生隧道会话（不调用 tunnel_opened）；按客户端连接失败分类。
            runtime.metrics().error(Some(instance_id), "tunnel.client");
            debug!(
                target: "tunnel",
                instance_id = %instance_id,
                remote_ip = %peer.ip(),
                error = %err,
                "tunnel TLS handshake failed"
            );
            return;
        }
        Err(TlsAcceptError::TimedOut) => {
            runtime.metrics().error(Some(instance_id), "tunnel.client");
            warn!(
                target: "tunnel",
                instance_id = %instance_id,
                remote_ip = %peer.ip(),
                "tunnel TLS handshake timed out"
            );
            return;
        }
    };
    let config = TunnelAcceptConfig {
        settings: runtime.tunnel_settings(),
        metrics: Arc::clone(runtime.metrics()),
    };
    // conn_token 是运行时连接级取消令牌的子令牌：finish_stop/外部 cancel 会触发 accept_tunnel
    // 内部的取消 watcher → mark_closed → session.closed() 为 true；本任务随后 drop lease 退出。
    let session_cancel = conn_token.child_token();
    match accept_tunnel(tls, config, peer, session_cancel).await {
        Ok(session) => {
            // 隧道认证完成，成为已建立连接：不再进入待定淘汰队列。
            pending.mark_established();
            let client_id = session.client_id();
            let mut closed = session.closed();
            // 保留一份会话句柄用于读取首次关闭原因（安全静态文本：client disconnected /
            // heartbeat timeout / closed by server / instance cancelled / protocol error …）。
            let close_reason_probe = session.clone();
            let lease = runtime.add_client(session);
            info!(
                target: "tunnel",
                instance_id = %instance_id,
                client_id = client_id.as_deref().unwrap_or(""),
                remote_ip = %peer.ip(),
                connected_clients = runtime.connected_clients(),
                "tunnel client authenticated"
            );
            loop {
                if *closed.borrow() {
                    break;
                }
                if closed.changed().await.is_err() {
                    break;
                }
            }
            // 会话关闭（客户端断开/心跳超时/令牌轮换/实例停止）→ 移除在线槽位。
            drop(lease);
            info!(
                target: "tunnel",
                instance_id = %instance_id,
                client_id = client_id.as_deref().unwrap_or(""),
                remote_ip = %peer.ip(),
                connected_clients = runtime.connected_clients(),
                reason = close_reason_text(close_reason_probe.close_reason()),
                "tunnel client disconnected"
            );
        }
        Err(TunnelReject::Cancelled) => {
            // t90 / F-81-01：主动取消（实例停止/外部取消或入口容量淘汰待定连接）发生在 TLS 已完成
            // 但预认证 CLIENT_HELLO 尚未完成的待定阶段，不是隧道客户端故障：仅 debug 记录并返回，
            // 不增加 tunnel.client、不 warn。用运行时连接级令牌是否取消区分 shutdown 与容量淘汰；
            // 两种情况都不产生 tunnel_opened，不改变数据面/连接上限/active 语义。
            if runtime.connection_token().is_cancelled() {
                debug!(
                    target: "tunnel",
                    instance_id = %instance_id,
                    remote_ip = %peer.ip(),
                    "tunnel pre-authentication cancelled by instance shutdown"
                );
            } else {
                debug!(
                    target: "tunnel",
                    instance_id = %instance_id,
                    remote_ip = %peer.ip(),
                    "pending tunnel connection evicted by admission control before authentication"
                );
            }
        }
        Err(reject) => {
            // 认证失败/协议错误/预认证超时/IO 等真实拒绝：不产生 tunnel_opened；错误文本不含令牌。
            // 保持原逻辑：计一次 tunnel.client 并 warn（TLS 握手阶段的 Failed/TimedOut 在
            // accept_tls 调用处已按原逻辑处理，此分支只针对 accept_tunnel 的非取消拒绝）。
            runtime.metrics().error(Some(instance_id), "tunnel.client");
            warn!(
                target: "tunnel",
                instance_id = %instance_id,
                remote_ip = %peer.ip(),
                reason = %reject,
                "tunnel client rejected"
            );
        }
    }
}

/// 隧道断开日志的安全原因文本：会话首次关闭原因（安全静态枚举文本；见
/// `httpx_tunnel::TunnelSession::close_reason`），缺失（例如会话尚未标记关闭/实现变更）时
/// 回退为 `"unknown"`。仅诊断，不含令牌/请求内容。
fn close_reason_text(reason: Option<&'static str>) -> &'static str {
    reason.unwrap_or("unknown")
}

#[cfg(test)]
mod tests {
    use super::close_reason_text;

    #[test]
    fn close_reason_text_preserves_known_safe_reasons_and_defaults_to_unknown() {
        for reason in [
            "client disconnected",
            "heartbeat timeout",
            "closed by server",
            "instance cancelled",
            "protocol error",
            "read error",
            "write error",
            "outbound encode error",
            "stream id exhaustion",
        ] {
            assert_eq!(close_reason_text(Some(reason)), reason);
        }
        assert_eq!(close_reason_text(None), "unknown");
    }
}
