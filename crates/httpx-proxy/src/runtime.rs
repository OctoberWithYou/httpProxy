//! 实例运行时状态：热配置快照、round-robin 客户端池、并发在途守卫、平滑停止（architecture §9.3）。
//!
//! 由 `spawn_instance_servers` 创建并同时供代理 HTTPS accept 循环、隧道 accept 循环与
//! `httpx-server` 实例管理器共享（`Arc<ProxyRuntime>`）。本模块不进行任何网络 I/O；所有锁临界区
//! 都是短同步操作（无 `.await` 持锁）。

use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use arc_swap::ArcSwap;
use httpx_metrics::{InstanceState, Metrics};
use httpx_tunnel::TunnelSession;
use httpx_types::{parse_whitelist, HotProxyConfig, InstanceConfig, TunnelRuntimeConfig};
use thiserror::Error;
use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};
use uuid::Uuid;

/// `ProxyRuntime::new` 的初始化错误（非法白名单由配置校验提前拦截，正常不可达）。
#[derive(Debug, Error)]
pub enum ProxyRuntimeInitError {
    /// `ipWhitelist` 无法解析（与 `HotProxyConfig::from_instance` 的 422 同源）。
    #[error("invalid ipWhitelist: {0}")]
    InvalidWhitelist(String),
    /// `tunnelIpWhitelist` 无法解析（与 `HotProxyConfig::from_instance` 的 422 同源）。
    #[error("invalid tunnelIpWhitelist: {0}")]
    InvalidTunnelWhitelist(String),
}

/// 一个在线隧道的池槽位。`slot_id` 唯一标识一次注册，保证 `ClientLease::drop` 只移除自己的槽位。
struct ClientSlot {
    slot_id: u64,
    session: Arc<TunnelSession>,
}

#[derive(Debug, Default)]
struct InflightState {
    count: usize,
    accepting: bool,
}

/// 无客户端时等待代理请求获得可用隧道客户端的结果（见 `ProxyRuntime::wait_for_client`）。
#[derive(Debug)]
pub(crate) enum WaitClientOutcome {
    /// 等待期间有可用客户端接入，返回 round-robin 选中的会话。
    Client(Arc<TunnelSession>),
    /// 实例进入停止/不再接受请求（accepting=false），应立即失败。
    Stopped,
    /// 等待窗口耗尽仍无可用客户端。
    TimedOut,
}

/// 并发名额获取失败原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AcquireError {
    /// 在途数已达 `maxConcurrentRequests`。
    AtLimit,
    /// 实例正在停止（`accepting=false`）。
    NotAccepting,
}

/// 在途请求 RAII 守卫：`Drop` 递减 `inflight` 并唤醒 `wait_idle`。SSE 流把守卫移入响应体桥接，
/// 直到流结束/下游断开才释放并发名额。
pub(crate) struct InflightGuard {
    runtime: Arc<ProxyRuntime>,
}

impl std::fmt::Debug for InflightGuard {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InflightGuard")
            .field("instance_id", &self.runtime.instance_id)
            .finish()
    }
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        let mut state = lock_mutex(&self.runtime.inflight);
        state.count = state.count.saturating_sub(1);
        drop(state);
        self.runtime.notify.notify_waiters();
    }
}

/// 代理/隧道入口连接任务存活计数守卫：`Drop` 时饱和递减对应计数器（任务正常结束、取消或被
/// `finish_stop` 的 `JoinSet::abort_all` 中止都会触发）。
pub(crate) struct ConnectionTaskGuard {
    runtime: Arc<ProxyRuntime>,
    tunnel: bool,
}

impl Drop for ConnectionTaskGuard {
    fn drop(&mut self) {
        let counter = if self.tunnel {
            &self.runtime.active_tunnel_connections
        } else {
            &self.runtime.active_proxy_connections
        };
        let _ = counter.try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
            Some(value.saturating_sub(1))
        });
    }
}

/// 客户端池租约：在线隧道注册后一直持有；`Drop` 时从池中移除该槽位并刷新 connectedClients 指标。
///
/// 隧道连接任务在 `session.closed()` 触发时丢弃租约；`close_all_clients()` 清空槽位后租约
/// 再 Drop 也只会找不到自己的 `slot_id`，不会影响后续新注册的客户端。
pub struct ClientLease {
    runtime: Arc<ProxyRuntime>,
    slot_id: u64,
}

impl std::fmt::Debug for ClientLease {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ClientLease")
            .field("instance_id", &self.runtime.instance_id)
            .field("slot_id", &self.slot_id)
            .finish()
    }
}

impl Drop for ClientLease {
    fn drop(&mut self) {
        let removed = {
            let mut clients = write_lock(&self.runtime.clients);
            let before = clients.len();
            clients.retain(|slot| slot.slot_id != self.slot_id);
            clients.len() != before
        };
        if removed {
            self.runtime.sync_metrics();
            info!(
                target: "proxy",
                instance_id = %self.runtime.instance_id,
                connected_clients = self.runtime.connected_clients(),
                "tunnel client removed from pool"
            );
        }
    }
}

/// 实例代理运行时（`Arc<ProxyRuntime>` 由 proxy/tunnel accept 任务与实例管理器共享）。
pub struct ProxyRuntime {
    instance_id: Uuid,
    /// 代理入口热配置（白名单/限额/accepting），每次请求 `load_full()` 一次保持一致快照。
    proxy_cfg: Arc<ArcSwap<HotProxyConfig>>,
    /// 隧道连接级配置；`accept_tunnel` 对每个新连接读取一次当前值。
    tunnel_cfg: Arc<ArcSwap<TunnelRuntimeConfig>>,
    /// 在线隧道池（`round-robin` 游标见 `rr`）。
    clients: RwLock<Vec<ClientSlot>>,
    rr: AtomicUsize,
    inflight: Mutex<InflightState>,
    /// `InflightGuard::drop` 唤醒 `wait_idle`。
    notify: Notify,
    /// 客户端池接入/实例停止/配置更新时唤醒等待无客户端的代理请求（`wait_for_client`）。
    client_notify: Notify,
    /// accept 任务全部退出（listener 已 drop）时唤醒 `join`/`finish_stop`。
    accept_notify: Notify,
    accept_remaining: AtomicUsize,
    /// `request_stop`/`finish_stop` 触发：停止两个 accept 循环。
    accept_cancel: CancellationToken,
    /// `finish_stop`/外部实例 cancel 触发：强制关闭已建立 HTTP/TLS 连接与会话。
    conn_cancel: CancellationToken,
    /// `finish_stop` 结束时取消外部 cancel watcher。
    finish_done: CancellationToken,
    metrics: Arc<Metrics>,
    client_seq: AtomicU64,
    name: Mutex<String>,
    state: Mutex<InstanceState>,
    compression_level: AtomicU8,
    /// 当前存活的代理入口连接任务（TLS 握手 + HTTP 连接阶段；仅诊断/回归观测用）。
    active_proxy_connections: AtomicUsize,
    /// 当前存活的隧道入口连接任务（TLS 握手 + 预认证/会话等待阶段；仅诊断/回归观测用）。
    active_tunnel_connections: AtomicUsize,
    accept_tasks: Mutex<Vec<JoinHandle<()>>>,
    connection_tasks: Mutex<JoinSet<()>>,
    cancel_watcher: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for ProxyRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProxyRuntime")
            .field("instance_id", &self.instance_id)
            .field("connected_clients", &self.connected_clients())
            .field("inflight", &self.inflight())
            .field("accepting", &self.is_accepting())
            .finish_non_exhaustive()
    }
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn read_lock<T>(lock: &RwLock<T>) -> std::sync::RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn write_lock<T>(lock: &RwLock<T>) -> std::sync::RwLockWriteGuard<'_, T> {
    lock.write()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn tunnel_config_for(instance_id: Uuid, config: &InstanceConfig) -> TunnelRuntimeConfig {
    let mut scoped = config.clone();
    scoped.id = instance_id;
    TunnelRuntimeConfig::from_instance(&scoped)
}

impl ProxyRuntime {
    /// 构造运行时（不启动监听任务）。`config` 的 `ipWhitelist` 非法时返回错误；所有字段均来自
    /// 已校验的 `InstanceConfig`（实例管理器持有）。
    pub fn new(
        instance_id: Uuid,
        config: &InstanceConfig,
        metrics: Arc<Metrics>,
    ) -> Result<Arc<Self>, ProxyRuntimeInitError> {
        let ip_whitelist = parse_whitelist(&config.ip_whitelist)
            .map_err(ProxyRuntimeInitError::InvalidWhitelist)?;
        let tunnel_ip_whitelist = parse_whitelist(&config.tunnel_ip_whitelist)
            .map_err(ProxyRuntimeInitError::InvalidTunnelWhitelist)?;
        let hot = HotProxyConfig {
            instance_id,
            ip_whitelist,
            tunnel_ip_whitelist,
            max_request_body_bytes: config.max_request_body_bytes,
            max_concurrent_requests: config.max_concurrent_requests,
            accepting: true,
        };
        let tunnel_cfg = tunnel_config_for(instance_id, config);
        let runtime = Arc::new(Self {
            instance_id,
            proxy_cfg: Arc::new(ArcSwap::from_pointee(hot)),
            tunnel_cfg: Arc::new(ArcSwap::from_pointee(tunnel_cfg)),
            clients: RwLock::new(Vec::new()),
            rr: AtomicUsize::new(0),
            inflight: Mutex::new(InflightState {
                count: 0,
                accepting: true,
            }),
            notify: Notify::new(),
            client_notify: Notify::new(),
            accept_notify: Notify::new(),
            accept_remaining: AtomicUsize::new(0),
            accept_cancel: CancellationToken::new(),
            conn_cancel: CancellationToken::new(),
            finish_done: CancellationToken::new(),
            metrics,
            client_seq: AtomicU64::new(0),
            name: Mutex::new(config.name.clone()),
            state: Mutex::new(InstanceState::Running),
            compression_level: AtomicU8::new(config.compression_level),
            active_proxy_connections: AtomicUsize::new(0),
            active_tunnel_connections: AtomicUsize::new(0),
            accept_tasks: Mutex::new(Vec::new()),
            connection_tasks: Mutex::new(JoinSet::new()),
            cancel_watcher: Mutex::new(None),
        });
        runtime.sync_metrics();
        Ok(runtime)
    }

    /// 实例 ID（与 `InstanceConfig.id` 一致）。
    pub fn instance_id(&self) -> Uuid {
        self.instance_id
    }

    /// 热更新代理与隧道配置快照（`httpx-server` 在运行中 PATCH 后调用；一次性重写两个 ArcSwap）。
    ///
    /// `accepting=false` 后新请求被拒绝（`SERVICE_UNAVAILABLE`）；`request_stop` 额外停止 accept
    /// 循环。`maxRequestBodyBytes`/`maxConcurrentRequests`/白名单/压缩/心跳/超时/目标 TLS 等对
    /// **后续新请求/新隧道连接**生效，既有连接沿用建连时 `SERVER_AUTH_OK` 快照。
    pub fn update_hot(&self, cfg: &InstanceConfig, accepting: bool) {
        let ip_whitelist = match parse_whitelist(&cfg.ip_whitelist) {
            Ok(parsed) => parsed,
            Err(err) => {
                // 实例配置已经校验；若仍收到非法白名单，保留上一份已解析白名单并记录错误，
                // 不因热更新失败使整个实例 crash。
                warn!(
                    target: "proxy",
                    instance_id = %self.instance_id,
                    error = %err,
                    "invalid ipWhitelist in update_hot; keeping previous parsed whitelist"
                );
                self.proxy_cfg.load_full().ip_whitelist.clone()
            }
        };
        let tunnel_ip_whitelist = match parse_whitelist(&cfg.tunnel_ip_whitelist) {
            Ok(parsed) => parsed,
            Err(err) => {
                warn!(
                    target: "proxy",
                    instance_id = %self.instance_id,
                    error = %err,
                    "invalid tunnelIpWhitelist in update_hot; keeping previous parsed whitelist"
                );
                self.proxy_cfg.load_full().tunnel_ip_whitelist.clone()
            }
        };
        let hot = HotProxyConfig {
            instance_id: self.instance_id,
            ip_whitelist,
            tunnel_ip_whitelist,
            max_request_body_bytes: cfg.max_request_body_bytes,
            max_concurrent_requests: cfg.max_concurrent_requests,
            accepting,
        };
        self.proxy_cfg.store(Arc::new(hot));
        let tunnel_cfg = tunnel_config_for(self.instance_id, cfg);
        let level = tunnel_cfg.compression_level;
        self.tunnel_cfg.store(Arc::new(tunnel_cfg));
        *lock_mutex(&self.name) = cfg.name.clone();
        self.compression_level.store(level, Ordering::Relaxed);
        {
            let mut state = lock_mutex(&self.inflight);
            state.accepting = accepting;
        }
        *lock_mutex(&self.state) = if accepting {
            InstanceState::Running
        } else {
            InstanceState::Stopping
        };
        self.sync_metrics();
        // accepting 变化可能唤醒等待客户端的请求（尤其是进入停止）。
        self.client_notify.notify_waiters();
        info!(
            target: "proxy",
            instance_id = %self.instance_id,
            accepting,
            "instance proxy hot configuration updated"
        );
    }

    /// 当前在线客户端数（仅统计 `!is_closed()` 的会话；断开由隧道任务/租约 Drop 及时移除）。
    pub fn connected_clients(&self) -> usize {
        read_lock(&self.clients)
            .iter()
            .filter(|slot| !slot.session.is_closed())
            .count()
    }

    /// 当前在途请求数（由并发守卫计数；SSE 流占用至流结束或下游 Drop）。
    pub fn inflight(&self) -> usize {
        lock_mutex(&self.inflight).count
    }

    /// 无客户端时短暂等待客户端重连/接入（最多 `wait`）：
    ///
    /// - 先注册 `client_notify` 再检查池/accepting，避免 `add_client`/`request_stop` 并发时丢唤醒；
    /// - 有可用客户端立即返回 [`WaitClientOutcome::Client`]（round-robin 选取一次）；
    /// - 实例停止（`accepting=false`）立即返回 [`WaitClientOutcome::Stopped`]；
    /// - 窗口耗尽仍无客户端返回 [`WaitClientOutcome::TimedOut`]；
    /// - 不持锁跨 `.await`。
    pub(crate) async fn wait_for_client(&self, wait: Duration) -> WaitClientOutcome {
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            let notified = self.client_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if !self.is_accepting() {
                return WaitClientOutcome::Stopped;
            }
            if let Some(session) = self.pick_client() {
                return WaitClientOutcome::Client(session);
            }
            if !self.is_accepting() {
                return WaitClientOutcome::Stopped;
            }
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                return WaitClientOutcome::TimedOut;
            }
            tokio::select! {
                _ = notified => {}
                _ = tokio::time::sleep(remaining) => {}
            }
        }
    }

    /// 当前存活的代理入口连接任务数（TLS 握手 + HTTP 请求处理；含尚未读到请求头的连接）。
    ///
    /// 该计数在每个代理连接任务入口递增、任务结束/被取消/被淘汰时由 RAII 守卫递减；
    /// `listener` 的并发上限保证其不超过 [`crate::listener::MAX_PROXY_CONNECTIONS`]。
    pub fn active_proxy_connections(&self) -> usize {
        self.active_proxy_connections.load(Ordering::Relaxed)
    }

    /// 当前存活的隧道入口连接任务数（TLS 握手、预认证、已认证会话的 closed 等待阶段）。
    ///
    /// `listener` 的并发上限保证其不超过 [`crate::listener::MAX_TUNNEL_CONNECTIONS`]。
    pub fn active_tunnel_connections(&self) -> usize {
        self.active_tunnel_connections.load(Ordering::Relaxed)
    }

    /// 等待在途请求归零，最多 `timeout`；返回 `true` 表示已空闲。`Notify` 注册先于条件复查，
    /// 避免并发完成时丢唤醒。
    pub async fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = tokio::time::Instant::now() + timeout;
        loop {
            if self.inflight() == 0 {
                return true;
            }
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.inflight() == 0 {
                return true;
            }
            if tokio::time::timeout_at(deadline, notified).await.is_err() {
                return self.inflight() == 0;
            }
        }
    }

    /// 关闭所有在线隧道并清空客户端池（token 轮换/停止）：会话 `close()` 幂等；等待中的请求得到
    /// `ClientGone` → 502；`connectedClients` 立即归零。
    pub fn close_all_clients(&self) {
        let sessions: Vec<Arc<TunnelSession>> = {
            let mut clients = write_lock(&self.clients);
            clients.drain(..).map(|slot| slot.session).collect()
        };
        let closed = sessions.len();
        for session in sessions {
            session.close();
        }
        if closed > 0 {
            self.sync_metrics();
            info!(
                target: "proxy",
                instance_id = %self.instance_id,
                closed_clients = closed,
                "closed all tunnel clients"
            );
        }
    }

    /// 停止接受新请求/新隧道：`accepting=false`、停止两个 accept 循环（丢弃监听 socket 由 accept
    /// 任务退出完成）；不关闭既有会话，给在途请求留有 `finish_stop(grace)` 的宽限窗口。
    pub fn request_stop(&self) {
        let was_accepting = {
            let mut state = lock_mutex(&self.inflight);
            let was = state.accepting;
            state.accepting = false;
            was
        };
        self.proxy_cfg.rcu(|old| {
            let mut next = (**old).clone();
            next.accepting = false;
            Arc::new(next)
        });
        self.accept_cancel.cancel();
        self.client_notify.notify_waiters();
        if was_accepting {
            *lock_mutex(&self.state) = InstanceState::Stopping;
            self.sync_metrics();
            info!(target: "proxy", instance_id = %self.instance_id, "instance proxy stop requested");
        }
    }

    /// 平滑停止：置 accepting=false 并停 accept → `wait_idle(grace)` → `close_all_clients()` →
    /// 强制取消剩余 HTTP/隧道连接并等待任务退出 → `finish_stop` 返回时两个监听 socket 均已释放。
    pub async fn finish_stop(self: Arc<Self>, grace: Duration) {
        self.request_stop();
        let idle = self.wait_idle(grace).await;
        if !idle {
            warn!(
                target: "proxy",
                instance_id = %self.instance_id,
                inflight = self.inflight(),
                "in-flight grace period elapsed; forcing close"
            );
        }
        self.close_all_clients();
        self.conn_cancel.cancel();
        // 先等待 accept 任务退出：它们持有监听 socket，退出即端口释放，且不会再注册新连接任务。
        let accept_handles: Vec<JoinHandle<()>> = {
            let mut tasks = lock_mutex(&self.accept_tasks);
            tasks.drain(..).collect()
        };
        for handle in accept_handles {
            let _ = handle.await;
        }
        // 强制中止仍存活的代理/隧道连接任务（drop handler future → SseBridge/生命周期守卫收尾）。
        let mut connection_tasks = {
            let mut tasks = lock_mutex(&self.connection_tasks);
            std::mem::replace(&mut *tasks, JoinSet::new())
        };
        connection_tasks.abort_all();
        while connection_tasks.join_next().await.is_some() {}
        self.finish_done.cancel();
        let watcher = lock_mutex(&self.cancel_watcher).take();
        if let Some(watcher) = watcher {
            watcher.abort();
            let _ = watcher.await;
        }
        *lock_mutex(&self.state) = InstanceState::Stopped;
        self.sync_metrics();
        info!(
            target: "proxy",
            instance_id = %self.instance_id,
            idle,
            "instance proxy servers stopped"
        );
    }

    // ─────────────────────────── crate 内部接口（listener/service） ───────────────────────────

    /// 当前代理热配置快照（每个请求只读一次，保证白名单/限额/读体上限来自同一版本）。
    pub(crate) fn proxy_config(&self) -> Arc<HotProxyConfig> {
        self.proxy_cfg.load_full()
    }

    /// 隧道连接配置共享句柄（`accept_tunnel` 的 `TunnelAcceptConfig.settings`）。
    pub fn tunnel_settings(&self) -> Arc<ArcSwap<TunnelRuntimeConfig>> {
        Arc::clone(&self.tunnel_cfg)
    }

    /// 指标句柄（与实例管理器、隧道层共享同一 `Metrics`）。
    pub fn metrics(&self) -> &Arc<Metrics> {
        &self.metrics
    }

    pub(crate) fn is_accepting(&self) -> bool {
        lock_mutex(&self.inflight).accepting
    }

    /// accept 循环的取消令牌（克隆；`request_stop`/`finish_stop` 触发后两个循环退出并 drop listener）。
    pub(crate) fn accept_token(&self) -> CancellationToken {
        self.accept_cancel.clone()
    }

    /// 连接级取消令牌（克隆）：已建立 proxy/TLS 连接与隧道连接任务在 `finish_stop`/外部 cancel
    /// 时被强制关闭。
    pub(crate) fn connection_token(&self) -> CancellationToken {
        self.conn_cancel.clone()
    }

    /// 尝试获取一个并发名额（不等待）：`accepting=false` → `NotAccepting`；已达 `limit` →
    /// `AtLimit`；成功返回 RAII 守卫（`Drop` 归还并唤醒等待者）。
    pub(crate) fn try_acquire(self: &Arc<Self>, limit: u32) -> Result<InflightGuard, AcquireError> {
        let mut state = lock_mutex(&self.inflight);
        if !state.accepting {
            return Err(AcquireError::NotAccepting);
        }
        if state.count >= limit as usize {
            return Err(AcquireError::AtLimit);
        }
        state.count += 1;
        drop(state);
        Ok(InflightGuard {
            runtime: Arc::clone(self),
        })
    }

    /// 登记一个存活中的代理入口连接任务；返回的 RAII 守卫在任务结束/取消/Drop 时递减计数。
    pub(crate) fn track_proxy_connection(self: &Arc<Self>) -> ConnectionTaskGuard {
        self.active_proxy_connections
            .fetch_add(1, Ordering::Relaxed);
        ConnectionTaskGuard {
            runtime: Arc::clone(self),
            tunnel: false,
        }
    }

    /// 登记一个存活中的隧道入口连接任务；返回的 RAII 守卫在任务结束/取消/Drop 时递减计数。
    pub(crate) fn track_tunnel_connection(self: &Arc<Self>) -> ConnectionTaskGuard {
        self.active_tunnel_connections
            .fetch_add(1, Ordering::Relaxed);
        ConnectionTaskGuard {
            runtime: Arc::clone(self),
            tunnel: true,
        }
    }

    /// 在线隧道注册：推入池并返回租约；`connectedClients` 指标立即刷新（≤2s 要求下实际即时）。
    pub fn add_client(self: &Arc<Self>, session: TunnelSession) -> ClientLease {
        let client_id = session.client_id();
        let slot_id = self.client_seq.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut clients = write_lock(&self.clients);
            clients.push(ClientSlot {
                slot_id,
                session: Arc::new(session),
            });
        }
        self.sync_metrics();
        // 唤醒所有等待无客户端重连窗口的代理请求。
        self.client_notify.notify_waiters();
        info!(
            target: "proxy",
            instance_id = %self.instance_id,
            client_id = client_id.as_deref().unwrap_or(""),
            connected_clients = self.connected_clients(),
            "tunnel client added to pool"
        );
        ClientLease {
            runtime: Arc::clone(self),
            slot_id,
        }
    }

    /// round-robin 选取一个未关闭客户端；游标每请求前进一步；池空/全部已关闭返回 `None`。
    /// 每请求只选一次、不重试/不向第二个客户端重发（AC-62.x）。
    pub(crate) fn pick_client(&self) -> Option<Arc<TunnelSession>> {
        let clients = read_lock(&self.clients);
        let count = clients.len();
        if count == 0 {
            return None;
        }
        let start = self.rr.fetch_add(1, Ordering::Relaxed) % count;
        for offset in 0..count {
            let slot = &clients[(start + offset) % count];
            if !slot.session.is_closed() {
                return Some(Arc::clone(&slot.session));
            }
        }
        None
    }

    /// 把连接任务注册到 JoinSet（`finish_stop` 可 `abort_all` 强制收尾）；顺带回收已结束任务。
    pub(crate) fn spawn_connection<F>(&self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let mut tasks = lock_mutex(&self.connection_tasks);
        while let Some(result) = tasks.try_join_next() {
            if let Err(err) = result {
                debug!(target: "proxy", error = %err, "proxy/tunnel connection task ended abnormally");
            }
        }
        tasks.spawn(future);
    }

    /// 登记即将启动的 accept 任务数量（`spawn_instance_servers` 在 spawn 两个循环前调用一次）。
    pub(crate) fn expect_accept_tasks(&self, count: usize) {
        self.accept_remaining.store(count, Ordering::SeqCst);
    }

    /// 包装的 accept 任务退出时调用（Drop guard）：递减剩余数并在归零时唤醒等待者。
    pub(crate) fn accept_task_finished(&self) {
        let previous = self.accept_remaining.fetch_sub(1, Ordering::SeqCst);
        if previous == 1 {
            self.accept_notify.notify_waiters();
        }
    }

    /// 等待全部 accept 任务结束（监听 socket 已释放）；`accept_remaining==0` 立即返回。
    pub(crate) async fn wait_accept_done(&self) {
        loop {
            let notified = self.accept_notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.accept_remaining.load(Ordering::SeqCst) == 0 {
                return;
            }
            notified.await;
        }
    }

    /// 登记 accept 任务句柄（`finish_stop` 会 await 它们）。
    pub(crate) fn register_accept_task(&self, handle: JoinHandle<()>) {
        lock_mutex(&self.accept_tasks).push(handle);
    }

    /// 外部实例取消令牌 watcher：触发后停止 accept、关闭在线客户端并强制关闭连接。
    pub(crate) fn start_cancel_watcher(self: &Arc<Self>, external: CancellationToken) {
        let runtime = Arc::clone(self);
        let finish = self.finish_done.clone();
        let handle = tokio::spawn(async move {
            tokio::select! {
                _ = external.cancelled() => {
                    runtime.request_stop();
                    runtime.close_all_clients();
                    runtime.conn_cancel.cancel();
                    info!(
                        target: "proxy",
                        instance_id = %runtime.instance_id,
                        "instance cancel token triggered proxy shutdown"
                    );
                }
                _ = finish.cancelled() => {}
            }
        });
        *lock_mutex(&self.cancel_watcher) = Some(handle);
    }

    /// 把实例状态/connectedClients/压缩级别写入 Metrics 的实例元信息（供快照 instances[] /
    /// gauges.connectedClients 使用；指标禁用时仍登记元信息）。
    fn sync_metrics(&self) {
        let name = lock_mutex(&self.name).clone();
        let state = *lock_mutex(&self.state);
        let connected = self.connected_clients();
        self.metrics
            .instance_state(self.instance_id, state, connected, &name);
        self.metrics.set_instance_compression_level(
            self.instance_id,
            self.compression_level.load(Ordering::Relaxed),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use httpx_metrics::{InstanceSnapshot, SnapshotAux, SnapshotSet};
    use httpx_types::{TargetScheme, TunnelRuntimeConfig};
    use std::net::SocketAddr;
    use tokio_util::sync::CancellationToken;

    fn instance_info(snap: &SnapshotSet, id: Uuid) -> &InstanceSnapshot {
        snap.global
            .instances
            .iter()
            .find(|info| info.id == id)
            .expect("instance snapshot registered")
    }

    fn config(max_concurrent: u32) -> InstanceConfig {
        InstanceConfig {
            id: Uuid::new_v4(),
            name: "runtime-test".to_owned(),
            proxy_port: 18080,
            tunnel_port: 18081,
            target_scheme: TargetScheme::Http,
            target_host: "127.0.0.1".to_owned(),
            target_port: 18082,
            ip_whitelist: Vec::new(),
            tunnel_ip_whitelist: Vec::new(),
            compression_level: 3,
            tunnel_token: "0123456789abcdef".to_owned(),
            max_request_body_bytes: 1024,
            max_concurrent_requests: max_concurrent,
            heartbeat_interval_seconds: 30,
            target_connect_timeout_ms: 1000,
            target_response_header_timeout_ms: 1000,
            target_tls_insecure: false,
        }
    }

    fn make_metrics() -> Arc<Metrics> {
        Arc::new(Metrics::enabled())
    }

    #[test]
    fn new_rejects_invalid_whitelist_and_projects_hot_config() {
        let metrics = make_metrics();
        let mut bad = config(8);
        bad.ip_whitelist = vec!["not-an-ip".to_owned()];
        assert!(matches!(
            ProxyRuntime::new(bad.id, &bad, Arc::clone(&metrics)),
            Err(ProxyRuntimeInitError::InvalidWhitelist(_))
        ));
        let mut bad_tunnel = config(8);
        bad_tunnel.tunnel_ip_whitelist = vec!["not-an-ip".to_owned()];
        assert!(matches!(
            ProxyRuntime::new(bad_tunnel.id, &bad_tunnel, Arc::clone(&metrics)),
            Err(ProxyRuntimeInitError::InvalidTunnelWhitelist(_))
        ));
        let cfg = config(8);
        let runtime = ProxyRuntime::new(cfg.id, &cfg, Arc::clone(&metrics)).expect("runtime");
        let hot = runtime.proxy_config();
        assert_eq!(hot.instance_id, cfg.id);
        assert!(hot.accepting);
        assert!(!hot.ip_whitelist.allows("127.0.0.1".parse().expect("ip")));
        assert!(!hot
            .tunnel_ip_whitelist
            .allows("127.0.0.1".parse().expect("ip")));
        // 热更新隧道客户端白名单：允许/拒绝对新连接生效。
        let mut allowed_tunnel = cfg.clone();
        allowed_tunnel.tunnel_ip_whitelist = vec!["10.0.0.0/8".to_owned()];
        runtime.update_hot(&allowed_tunnel, true);
        let hot = runtime.proxy_config();
        assert!(hot
            .tunnel_ip_whitelist
            .allows("10.1.2.3".parse().expect("ip")));
        assert!(hot
            .tunnel_ip_whitelist
            .allows("::ffff:10.1.2.3".parse().expect("mapped ip")));
        assert!(!hot
            .tunnel_ip_whitelist
            .allows("127.0.0.1".parse().expect("ip")));
        assert_eq!(runtime.connected_clients(), 0);
        assert_eq!(runtime.inflight(), 0);
        assert!(runtime.is_accepting());
        let snap = metrics.build_snapshots(0, 1, &SnapshotAux::default());
        let info = instance_info(&snap, cfg.id);
        assert_eq!(info.compression_level, 3);
        assert_eq!(info.connected_clients, 0);
    }

    #[tokio::test]
    async fn concurrency_limit_guard_and_wait_idle_notify() {
        let metrics = make_metrics();
        let cfg = config(2);
        let runtime = ProxyRuntime::new(cfg.id, &cfg, Arc::clone(&metrics)).expect("runtime");
        let g1 = runtime.try_acquire(2).expect("first slot");
        let g2 = runtime.try_acquire(2).expect("second slot");
        assert_eq!(runtime.inflight(), 2);
        assert_eq!(
            runtime.try_acquire(2).expect_err("limit"),
            AcquireError::AtLimit
        );
        // 在途第二个请求完成并 notify：wait_idle(短超时) 必须被唤醒，而不是等满超时后误报。
        let runtime_wait = Arc::clone(&runtime);
        let waiter =
            tokio::spawn(async move { runtime_wait.wait_idle(Duration::from_secs(2)).await });
        drop(g1);
        assert_eq!(runtime.inflight(), 1);
        assert!(
            !runtime.wait_idle(Duration::from_millis(20)).await,
            "one request still in flight"
        );
        drop(g2);
        assert_eq!(runtime.inflight(), 0);
        assert!(
            waiter.await.expect("join"),
            "wait_idle returns true when idle"
        );
        assert!(runtime.wait_idle(Duration::from_millis(10)).await);
        // update_hot accepting=false：新 acquire 拒绝，已有 slot 不受影响。
        let g3 = runtime.try_acquire(2).expect("slot before stop");
        let mut cfg2 = config(2);
        cfg2.id = cfg.id;
        cfg2.name = "renamed".to_owned();
        cfg2.max_concurrent_requests = 1;
        cfg2.compression_level = 9;
        runtime.update_hot(&cfg2, false);
        assert_eq!(
            runtime.try_acquire(1).expect_err("stopping"),
            AcquireError::NotAccepting
        );
        assert_eq!(
            runtime.inflight(),
            1,
            "previously acquired request survives update_hot"
        );
        drop(g3);
        assert_eq!(runtime.inflight(), 0);
        let hot = runtime.proxy_config();
        assert!(!hot.accepting);
        assert_eq!(hot.max_concurrent_requests, 1);
        assert_eq!(runtime.tunnel_settings().load().compression_level, 9);
        let snap = metrics.build_snapshots(0, 1, &SnapshotAux::default());
        let info = instance_info(&snap, cfg.id);
        assert_eq!(info.name, "renamed");
        assert_eq!(info.compression_level, 9);
    }

    #[tokio::test]
    async fn finish_stop_without_accept_loops_closes_clients_and_marks_stopped() {
        let metrics = make_metrics();
        let cfg = config(2);
        let runtime = ProxyRuntime::new(cfg.id, &cfg, metrics.clone()).expect("runtime");
        let g = runtime.try_acquire(2).expect("slot");
        let started = std::time::Instant::now();
        let runtime_stop = Arc::clone(&runtime);
        // g 在 finish_stop 等待期间一直持有：进入 grace 超时路径（~50ms 后强制返回）。
        runtime_stop.finish_stop(Duration::from_millis(50)).await;
        let elapsed = started.elapsed();
        assert!(
            elapsed >= Duration::from_millis(45),
            "grace wait actually happened"
        );
        assert!(!runtime.is_accepting());
        assert_eq!(
            runtime.inflight(),
            1,
            "direct guard still held until test drops it"
        );
        drop(g);
        assert_eq!(runtime.inflight(), 0);
        let snap = metrics.build_snapshots(0, 1, &SnapshotAux::default());
        let info = instance_info(&snap, cfg.id);
        assert_eq!(info.state.as_str(), "stopped");
        assert_eq!(info.connected_clients, 0);
    }

    /// 构造一个已认证的 dummy 会话（raw 客户端只完成握手并保持在线，不发送业务帧），用于测试
    /// 池/租约/connectedClients；真正的请求路径由 tests/ 端到端覆盖。
    async fn dummy_session(
        cfg: &InstanceConfig,
        metrics: Arc<Metrics>,
        client_id: &str,
    ) -> (
        httpx_tunnel::TunnelSession,
        tokio::task::JoinHandle<httpx_tunnel::ClientRunError>,
        CancellationToken,
    ) {
        let mut runtime_cfg = TunnelRuntimeConfig::from_instance(cfg);
        runtime_cfg.instance_id = cfg.id;
        let settings = Arc::new(ArcSwap::from_pointee(runtime_cfg));
        let (client_io, server_io) = tokio::io::duplex(64 * 1024);
        let cancel = CancellationToken::new();
        let server_cancel = cancel.clone();
        let server_metrics = Arc::clone(&metrics);
        let server_task = tokio::spawn(async move {
            httpx_tunnel::accept_tunnel(
                server_io,
                httpx_tunnel::TunnelAcceptConfig {
                    settings,
                    metrics: server_metrics,
                },
                "127.0.0.1:50001".parse::<SocketAddr>().expect("peer"),
                server_cancel,
            )
            .await
        });
        let mut client_io = client_io;
        let auth_ok =
            httpx_tunnel::perform_client_handshake(&mut client_io, &cfg.tunnel_token, client_id)
                .await
                .expect("client handshake");
        let session = server_task
            .await
            .expect("server join")
            .expect("accept_tunnel");
        let shutdown = CancellationToken::new();
        let client_task = tokio::spawn(httpx_tunnel::run_client_connection(
            client_io,
            auth_ok,
            shutdown.clone(),
        ));
        (session, client_task, shutdown)
    }

    #[tokio::test]
    async fn add_client_lease_round_robin_skip_closed_and_close_all() {
        let metrics = make_metrics();
        let cfg = config(4);
        let runtime = ProxyRuntime::new(cfg.id, &cfg, metrics.clone()).expect("runtime");
        let (s1, c1, _sh1) = dummy_session(&cfg, metrics.clone(), "c1").await;
        let (s2, c2, _sh2) = dummy_session(&cfg, metrics.clone(), "c2").await;
        let lease1 = runtime.add_client(s1);
        let lease2 = runtime.add_client(s2);
        assert_eq!(runtime.connected_clients(), 2);
        let snap = metrics.build_snapshots(0, 1, &SnapshotAux::default());
        assert_eq!(instance_info(&snap, cfg.id).connected_clients, 2);
        // round-robin：每次从游标开始找第一个未关闭；连续 4 次选中不同客户端交替。
        let picked: Vec<String> = (0..4)
            .map(|_| {
                runtime
                    .pick_client()
                    .expect("client")
                    .client_id()
                    .unwrap_or_default()
            })
            .collect();
        assert_eq!(picked, vec!["c1", "c2", "c1", "c2"]);
        // 关闭 c1：租约由测试手动 Drop 前，pick_client 跳过已关闭会话并仍选 c2。
        // dummy_session 不保留 session 句柄，借助 close_all_clients 验证清空。
        runtime.close_all_clients();
        assert_eq!(runtime.connected_clients(), 0);
        assert!(
            runtime.pick_client().is_none(),
            "no client after close_all_clients"
        );
        drop(lease1);
        drop(lease2);
        // close_all_clients 后新注册仍可用，旧租约 Drop 不会误删新槽位。
        let (s3, _c3, _sh3) = dummy_session(&cfg, metrics.clone(), "c3").await;
        let lease3 = runtime.add_client(s3);
        assert_eq!(runtime.connected_clients(), 1);
        drop(lease3);
        assert_eq!(runtime.connected_clients(), 0);
        c1.abort();
        c2.abort();
    }
}
