//! 服务端启动/优雅关闭编排（WP-08，architecture §2.3/§2.4）。
//!
//! 启动顺序：解析 CLI/env → 创建 dataDir 及 tls/logs/audit/metrics 子目录 → 读取/初始化 server.json
//! → 初始化日志（stdout fmt + JSONL 文件 + 可重载级别）→ 准备 TLS（配置 PEM 或自签）→ 启动
//! MetricsService（建库/零快照/调度）→ 绑定管理入口（wildcard 双栈：IPv4 必须成功、IPv6 可降级；
//! 具体字面量单栈）→ 启动 HTTPS 管理任务（health/静态/未知 API 404 骨架）→ 日志保留期后台任务 →
//! 等待 Ctrl+C/SIGTERM → 取消监听/连接（5s 宽限）→ 停止指标服务（排空存储）→ flush/关闭日志 writer → 退出 0。
//! 配置非法/TLS 失败/端口绑定失败等启动错误返回 [`BootstrapError`]，由 `main` 输出 stderr 并退出 1。

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use axum::Router;
use chrono::Utc;
use httpx_metrics::MetricsService;
use socket2::{Domain, Protocol, Socket, Type};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::admin::build_router;
use crate::admin::static_files::StaticFiles;
use crate::audit::AuditStore;
use crate::cli::Cli;
use crate::config_store::{log_level_from_config, ConfigError, ConfigStore};
use crate::logging::{init_logging, LogStore, LoggingError, DEFAULT_LOG_BUFFER_CAPACITY};
use crate::state::{AppState, SERVER_VERSION};
use crate::tls_glue::{self, TlsGlueError};

/// 启动/运行致命错误（`main` 以退出码 1 结束；消息不含秘密）。
#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    /// 无法读取当前工作目录以绝对化相对路径。
    #[error("无法确定当前工作目录: {0}")]
    CurrentDir(std::io::Error),
    /// 创建/检查数据目录失败（不可写等）。
    #[error("数据目录不可用 {path}: {source}")]
    DataDir {
        /// 失败路径。
        path: PathBuf,
        /// 底层 I/O 错误。
        #[source]
        source: std::io::Error,
    },
    /// server.json 读取/校验/初始化失败。
    #[error(transparent)]
    Config(#[from] ConfigError),
    /// tracing 全局 subscriber 安装失败。
    #[error(transparent)]
    Logging(#[from] LoggingError),
    /// TLS 材料加载/生成失败。
    #[error(transparent)]
    Tls(#[from] TlsGlueError),
    /// 审计存储打开/加载失败。
    #[error(transparent)]
    Audit(#[from] crate::audit::AuditError),
    /// instances.json 加载/校验失败（启动致命）。
    #[error(transparent)]
    Instance(#[from] crate::instances::InstanceLoadError),
    /// adminBind 不是合法 IP 字面量。
    #[error("非法 adminBind: {0}")]
    InvalidBind(String),
    /// 管理入口监听绑定失败（如端口被占用/无权限）。
    #[error("管理入口绑定失败 {addr}: {source}")]
    Bind {
        /// 目标地址（`bind:port`）。
        addr: String,
        /// 底层 I/O 错误。
        #[source]
        source: std::io::Error,
    },
    /// 读取已绑定监听地址失败。
    #[error("读取监听地址失败: {0}")]
    LocalAddr(std::io::Error),
}

/// 经 CLI/env/cwd 解析后的启动路径与本次覆盖项（覆盖不写回 server.json）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerOptions {
    /// 绝对 dataDir（尚未创建）。
    pub data_dir: PathBuf,
    /// 绝对 staticDir（可不存在）。
    pub static_dir: PathBuf,
    /// `--admin-bind` 覆盖（值已由 clap 校验）。
    pub admin_bind_override: Option<String>,
    /// `--admin-port` 覆盖（值已由 clap 校验）。
    pub admin_port_override: Option<u16>,
}

impl ServerOptions {
    /// 解析 CLI 选项与 env（仅 dataDir 支持 `HTTPPROXY_DATA_DIR`）并按当前 cwd 绝对化路径。
    pub fn resolve(cli: &Cli) -> Result<Self, BootstrapError> {
        let cwd = std::env::current_dir().map_err(BootstrapError::CurrentDir)?;
        let data_dir_raw = cli.resolved_data_dir();
        let static_dir_raw = cli
            .static_dir
            .clone()
            .unwrap_or_else(|| PathBuf::from("./web/out"));
        Ok(Self {
            data_dir: absolute_against(&cwd, &data_dir_raw),
            static_dir: absolute_against(&cwd, &static_dir_raw),
            admin_bind_override: cli.admin_bind.clone(),
            admin_port_override: cli.admin_port,
        })
    }
}

/// 纯函数：相对路径相对 `cwd` 拼接；绝对路径原样返回（不做规范化以免触及不存在的文件）。
pub fn absolute_against(cwd: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    }
}

/// 已绑定的管理入口监听器集合与降级告警（IPv6 不可用时 warnings 非空但 listeners 仍有 IPv4）。
#[derive(Debug)]
pub struct BoundAdmin {
    /// 已绑定并设为非阻塞的 tokio listener（IPv4 在前）。
    pub listeners: Vec<TcpListener>,
    /// IPv6 降级等告警文本。
    pub warnings: Vec<String>,
}

fn bind_single(ip: IpAddr, port: u16) -> std::io::Result<TcpListener> {
    let domain = match ip {
        IpAddr::V4(_) => Domain::IPV4,
        IpAddr::V6(_) => Domain::IPV6,
    };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    // 允许在旧连接处于 TIME_WAIT/FIN_WAIT 时重新绑定监听端口，避免进程被 OOM 杀掉后
    // systemd 重启循环里因“Address already in use”长时间无法恢复（不允许多个活跃监听并存）。
    // Windows 上 SO_REUSEADDR 语义不同（允许重复绑定），仅在 Unix 设置。
    #[cfg(unix)]
    socket.set_reuse_address(true)?;
    if ip.is_ipv6() {
        // 双栈规则要求 IPv6 listener 只接受 IPv6（与独立 IPv4 listener 并存）；显式 IPv6 字面量同样单栈。
        socket.set_only_v6(true)?;
    }
    let address = SocketAddr::new(ip, port);
    socket.bind(&address.into())?;
    socket.listen(1024)?;
    socket.set_nonblocking(true)?;
    let std_listener: std::net::TcpListener = socket.into();
    TcpListener::from_std(std_listener)
}

/// 按 `docs/config.md` §2.2 绑定管理入口：
/// - `0.0.0.0` / `::`（通配）：先绑定 IPv4 `0.0.0.0:port`（必须成功），再绑定 IPv6 `[::]:port`
///   并设置 `IPV6_V6ONLY=true`；IPv6 失败（如系统不支持/不可用）仅记 warning 降级为 IPv4。
/// - 具体 IPv4/IPv6 字面量：仅绑定该地址的单 listener（IPv6 显式 `IPV6_V6ONLY=true`）。
///
/// 端口被占用等错误返回 [`BootstrapError::Bind`]（main 退出 1）。`port=0` 仅供测试（OS 选择端口，
/// IPv6 使用 IPv4 实际选中的端口；CLI 已在参数层拒绝 0）。
pub fn bind_admin_listeners(bind: &str, port: u16) -> Result<BoundAdmin, BootstrapError> {
    let ip: IpAddr = bind
        .parse()
        .map_err(|_| BootstrapError::InvalidBind(bind.to_owned()))?;
    if ip.is_unspecified() {
        let ipv4 = Ipv4Addr::UNSPECIFIED;
        let v4_listener =
            bind_single(IpAddr::V4(ipv4), port).map_err(|source| BootstrapError::Bind {
                addr: format!("{ipv4}:{port}"),
                source,
            })?;
        let actual_port = v4_listener
            .local_addr()
            .map_err(BootstrapError::LocalAddr)?
            .port();
        let mut listeners = vec![v4_listener];
        let mut warnings = Vec::new();
        match bind_single(IpAddr::V6(Ipv6Addr::UNSPECIFIED), actual_port) {
            Ok(v6_listener) => listeners.push(v6_listener),
            Err(error) => warnings.push(format!(
                "IPv6 管理监听 [::]:{actual_port} 绑定失败，降级为仅 IPv4: {error}"
            )),
        }
        Ok(BoundAdmin {
            listeners,
            warnings,
        })
    } else {
        let listener = bind_single(ip, port).map_err(|source| BootstrapError::Bind {
            addr: format!("{ip}:{port}"),
            source,
        })?;
        Ok(BoundAdmin {
            listeners: vec![listener],
            warnings: Vec::new(),
        })
    }
}

fn ensure_data_directories(options: &ServerOptions) -> Result<(), BootstrapError> {
    let mut directories = vec![options.data_dir.clone()];
    for child in ["tls", "logs", "audit", "metrics"] {
        directories.push(options.data_dir.join(child));
    }
    for directory in directories {
        std::fs::create_dir_all(&directory).map_err(|source| BootstrapError::DataDir {
            path: directory.clone(),
            source,
        })?;
    }
    Ok(())
}

/// 读取当前 [`ConfigStore`] 的 `logRetentionDays` 并执行一轮日志保留期清理。
///
/// 启动首清与每小时任务都在运行期调用本函数并读取共享 config 的当前 `values`；WP-10 实现 PATCH
/// 热更新（更新 `values.log_retention_days`）后，下一清理轮次即按新值生效，而不是启动快照值。
pub fn cleanup_logs_with_config(
    log_store: &LogStore,
    config: &ConfigStore,
    now: SystemTime,
) -> usize {
    log_store.cleanup_retention(config.values().log_retention_days, now)
}

/// 启动日志保留期的周期性清理任务：每个 tick 重新读取当前配置值（不捕获启动时数值）。
/// `interval` 生产为 1 小时；测试用较短间隔验证热更新后下一轮生效。
pub(crate) fn spawn_log_retention_task(
    config: ConfigStore,
    log_store: LogStore,
    cancel: CancellationToken,
    interval: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await; // 首个立即 tick：启动首次清理已单独执行；之后按 interval 周期执行
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = ticker.tick() => {
                    let removed = cleanup_logs_with_config(&log_store, &config, SystemTime::now());
                    if removed > 0 {
                        tracing::info!(removed, "日志保留期清理：已删除过期轮转文件");
                    }
                }
            }
        }
    })
}

/// 启动审计保留期的周期性清理任务：每轮读取当前 `auditRetentionDays`，调用
/// `AuditStore::cleanup_retention` 原子重写；失败仅 warn，下轮重试。
pub(crate) fn spawn_audit_retention_task(
    audit: AuditStore,
    config: ConfigStore,
    cancel: CancellationToken,
    interval: Duration,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await;
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                _ = ticker.tick() => {
                    let days = config.values().audit_retention_days;
                    match audit.cleanup_retention(days, Utc::now()).await {
                        Ok(removed) if removed > 0 => {
                            tracing::info!(removed, "审计保留期清理：已删除过期事件");
                        }
                        Ok(_) => {}
                        Err(error) => {
                            tracing::warn!(error = %error, "审计保留期清理失败，下轮重试");
                        }
                    }
                }
            }
        }
    })
}

/// 关闭第一阶段：取消管理监听专用令牌并等待 listener 任务排空（外层 ≤6s；每个 listener 内部
/// 连接宽限 5s）。本阶段**不**取消 MetricsService，因此在途管理请求仍可访问指标状态。
pub async fn drain_admin_listeners(
    listener_cancel: CancellationToken,
    listener_tasks: Vec<JoinHandle<()>>,
) {
    listener_cancel.cancel();
    let drain = async {
        for task in listener_tasks {
            let _ = task.await;
        }
    };
    if tokio::time::timeout(Duration::from_secs(6), drain)
        .await
        .is_err()
    {
        tracing::warn!("管理入口优雅关闭 drain 超过 6s 外层预算；继续关闭后台服务");
    }
}

/// 优雅关闭日志的安全元数据（版本、实际数据目录/静态目录、生效管理绑定与监听地址）；由 [`run`]
/// 在启动时构造并传入关闭编排，使最终 `httpx-server 已关闭` 日志与启动/就绪日志一样携带版本、
/// 数据目录、管理地址（R-117；仅安全配置值/路径/地址，不含任何秘密或密钥内容）。
#[derive(Clone, Debug)]
pub struct ShutdownLogContext {
    /// 服务端版本。
    pub version: &'static str,
    /// 实际数据目录（展示路径）。
    pub data_dir: String,
    /// 实际静态文件目录（展示路径）。
    pub static_dir: String,
    /// 生效的管理入口绑定地址。
    pub admin_bind: String,
    /// 生效的管理入口端口。
    pub admin_port: u16,
    /// 管理入口实际监听地址（`ip:port`）。
    pub local_addr: String,
}

impl ShutdownLogContext {
    /// 写入最终关闭日志（target=httpx_server::bootstrap → 规范化 module=startup）。
    fn log_closed(&self) {
        tracing::info!(
            version = self.version,
            data_dir = %self.data_dir,
            static_dir = %self.static_dir,
            admin_bind = %self.admin_bind,
            admin_port = self.admin_port,
            local_addr = %self.local_addr,
            "httpx-server 已关闭"
        );
    }
}

/// 有序优雅关闭编排（architecture §2.4）：
/// 1. `listener_cancel` 取消并 await 管理监听/在途请求 drain（外层 ≤6s）；此阶段指标服务保持运行；
/// 2. 取消 metrics 专用令牌 → `metrics.shutdown()` → 等待 `is_stopped()`（≤5s，最终 report 入队并排空 store）；
/// 3. 取消 retention 任务并 await；
/// 4. 写关闭日志、flush 并关闭日志 writer。
#[allow(
    clippy::too_many_arguments,
    reason = "ordered shutdown keeps each stage handle explicit so tests can inject in-flight work"
)]
pub async fn shutdown_ordered(
    listener_cancel: CancellationToken,
    listener_tasks: Vec<JoinHandle<()>>,
    metrics_cancel: CancellationToken,
    metrics: Arc<MetricsService>,
    retention_cancel: CancellationToken,
    retention_task: JoinHandle<()>,
    log_store: LogStore,
    log_context: ShutdownLogContext,
) {
    shutdown_ordered_with_background(
        listener_cancel,
        listener_tasks,
        metrics_cancel,
        metrics,
        retention_cancel,
        retention_task,
        log_store,
        Vec::new(),
        log_context,
    )
    .await;
}

/// 同 [`shutdown_ordered`]，并在取消 retention 令牌后等待额外的后台任务（bans watcher、审计保留期
/// 任务等；它们应使用 `retention_cancel` 的 child token）退出，再 flush/关闭日志。
#[allow(
    clippy::too_many_arguments,
    reason = "ordered shutdown keeps each stage handle explicit so tests can inject in-flight requests"
)]
pub async fn shutdown_ordered_with_background(
    listener_cancel: CancellationToken,
    listener_tasks: Vec<JoinHandle<()>>,
    metrics_cancel: CancellationToken,
    metrics: Arc<MetricsService>,
    retention_cancel: CancellationToken,
    retention_task: JoinHandle<()>,
    log_store: LogStore,
    background_tasks: Vec<JoinHandle<()>>,
    log_context: ShutdownLogContext,
) {
    drain_admin_listeners(listener_cancel, listener_tasks).await;

    metrics_cancel.cancel();
    metrics.shutdown();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !metrics.is_stopped() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    if !metrics.is_stopped() {
        tracing::warn!("指标服务关闭等待超过 5s");
    }

    retention_cancel.cancel();
    let _ = retention_task.await;
    for task in background_tasks {
        let _ = task.await;
    }

    log_context.log_closed();
    log_store.flush();
    log_store.shutdown();
}

/// architecture §2.4 完整关闭编排（WP-11 run 使用）：
/// 1. 立即置 InstanceManager 关闭门控（阻止 auto_resume 继续调度新实例）并 drain 管理连接（≤6s）；
/// 2. await auto_resume_task（受门控最多只完成在途单个 start），随后 `shutdown_all` 并行停止全部实例
///    （JoinSet，每实例 R-41 语义，共享 ≤10s deadline；到点强制取消/finish_stop 并最终一致性收尾）；
/// 3. 实例全部停止且端口释放后，取消并 join 保留期清理与后台任务（bans watcher/audit retention）；
/// 4. 取消并 join metrics（最终 report 入队 + store 排空，≤5s）；
/// 5. 写关闭日志、flush 并关闭日志 writer。
#[allow(
    clippy::too_many_arguments,
    reason = "ordered shutdown keeps each stage handle explicit so tests can inject in-flight work"
)]
pub async fn shutdown_ordered_with_instances(
    listener_cancel: CancellationToken,
    listener_tasks: Vec<JoinHandle<()>>,
    instance_manager: Arc<crate::instances::InstanceManager>,
    auto_resume_task: JoinHandle<()>,
    metrics_cancel: CancellationToken,
    metrics: Arc<MetricsService>,
    retention_cancel: CancellationToken,
    retention_task: JoinHandle<()>,
    log_store: LogStore,
    background_tasks: Vec<JoinHandle<()>>,
    log_context: ShutdownLogContext,
) {
    instance_manager.begin_shutdown();
    drain_admin_listeners(listener_cancel, listener_tasks).await;

    // Auto-resume observes the gate before scheduling each target; await completion so no start can
    // race with (or arrive after) the parallel stop phase below.
    let _ = auto_resume_task.await;
    let stop_started = Instant::now();
    let results = instance_manager
        .shutdown_all(
            &crate::instances::RequestActor::system(),
            Duration::from_secs(10),
        )
        .await;
    for (id, result) in &results {
        if let Err(error) = result {
            tracing::warn!(%id, code = %error.code, "关闭阶段停止实例失败");
        }
    }
    tracing::info!(
        elapsed_ms = stop_started.elapsed().as_millis() as u64,
        stopped = results.len(),
        "实例并行关闭阶段完成"
    );

    retention_cancel.cancel();
    let _ = retention_task.await;
    for task in background_tasks {
        let _ = task.await;
    }

    metrics_cancel.cancel();
    metrics.shutdown();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !metrics.is_stopped() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    if !metrics.is_stopped() {
        tracing::warn!("指标服务关闭等待超过 5s");
    }

    log_context.log_closed();
    log_store.flush();
    log_store.shutdown();
}

/// 运行服务端直到收到退出信号；正常优雅关闭返回 `Ok(())`，启动致命错误返回 [`BootstrapError`]。
pub async fn run(cli: Cli) -> Result<(), BootstrapError> {
    let options = ServerOptions::resolve(&cli)?;
    ensure_data_directories(&options)?;

    // server.json：缺失 → 写默认；已有合法配置 → 不重写；未知键 warnings 在日志就绪后 warn。
    let (config, config_warnings) = ConfigStore::load_or_initialize(
        &options.data_dir,
        options.static_dir.clone(),
        options.admin_bind_override.clone(),
        options.admin_port_override,
    )?;
    let values = config.values();

    // 日志：stdout fmt + JSONL 文件层 + reload Handle；启动日志只含版本/路径/地址，不含秘密。
    let log_store = LogStore::open(options.data_dir.join("logs"), DEFAULT_LOG_BUFFER_CAPACITY);
    let log_level_handle =
        init_logging(log_level_from_config(values.log_level), log_store.clone())?;
    for warning in &config_warnings {
        tracing::warn!("{warning}");
    }
    let removed = cleanup_logs_with_config(&log_store, &config, SystemTime::now());
    if removed > 0 {
        tracing::info!(removed, "日志保留期清理：已删除过期轮转文件");
    }
    tracing::info!(
        version = SERVER_VERSION,
        data_dir = %options.data_dir.display(),
        static_dir = %options.static_dir.display(),
        admin_bind = %config.effective_admin_bind(),
        admin_port = config.effective_admin_port(),
        "httpx-server 启动"
    );

    // TLS：配置 PEM 校验加载或自签生成/复用；失败即启动失败，不回退不覆盖。
    let loaded_tls = tls_glue::load_server_tls(&values, &options.data_dir)?;
    tracing::info!(
        configured_cert = loaded_tls.cert_file.is_some(),
        configured_key = loaded_tls.key_file.is_some(),
        "TLS 材料已就绪"
    );

    // 审计存储与登录防护（architecture §2.3 步骤 6）：先加载审计（id 续接）与 bans.json；
    // 启动非法 bans 文件仅 warn（空记录 + 保留坏文件，watcher 修复后加载，不产生 reload 审计）。
    let audit = AuditStore::open(options.data_dir.join("audit").join("audit.jsonl"))?;
    let (login_guard, guard_warnings) =
        crate::auth::login_guard::load_with_system_clock(options.data_dir.join("bans.json")).await;
    for warning in &guard_warnings {
        tracing::warn!("{warning}");
    }
    if let Err(error) = audit
        .cleanup_retention(values.audit_retention_days, Utc::now())
        .await
    {
        tracing::warn!(error = %error, "审计保留期首次清理失败，后续周期重试");
    }

    // 指标服务：建库/建表/零快照 + 采集/汇总任务；配置 provider 读取当前 values（WP-10 热更新复用）。
    let metrics_cancel = CancellationToken::new();
    let metrics_config = config.clone();
    let metrics = Arc::new(MetricsService::start(
        move || metrics_config.metrics_settings(),
        config.metrics_db_path(),
        metrics_cancel.child_token(),
    ));

    // 实例管理器：显式与 ConfigStore 共享同一 TopologyLock（O-1）；instances.json 非法启动失败。
    let admin_ports: crate::instances::AdminPortProvider = {
        let config = config.clone();
        Arc::new(move || (config.effective_admin_port(), config.values().admin_port))
    };
    let (instance_manager, instance_warnings) =
        crate::instances::InstanceManager::load_or_initialize_with_topology(
            options.data_dir.clone(),
            loaded_tls.material.clone(),
            metrics.clone(),
            audit.clone(),
            admin_ports,
            config.topology_lock(),
        )?;
    for warning in &instance_warnings {
        tracing::warn!("{warning}");
    }
    let instance_manager = Arc::new(instance_manager);
    config.set_topology_lock(instance_manager.topology_lock());
    let ports_manager = instance_manager.clone();
    config.set_effects(Arc::new(crate::config_store::RuntimeConfigEffects {
        log_level: Some(log_level_handle.clone()),
        metrics: Some(metrics.clone()),
        audit: Some(audit.clone()),
        instance_ports: Some(Arc::new(move || {
            ports_manager
                .list()
                .iter()
                .flat_map(|view| [view.config.proxy_port, view.config.tunnel_port])
                .collect()
        })),
    }));

    let sessions = crate::auth::session::SessionStore::new();
    let state = AppState {
        config: config.clone(),
        static_files: StaticFiles::new(config.static_dir()),
        logs: log_store.clone(),
        log_level: Some(log_level_handle),
        metrics: Some(metrics.clone()),
        tls: Some(loaded_tls.material.clone()),
        sessions: sessions.clone(),
        login_guard: login_guard.clone(),
        audit: audit.clone(),
        started_at: Utc::now(),
        version: SERVER_VERSION,
        instances: Some(instance_manager.clone()),
    };
    let router: Router = build_router(state);

    // 绑定管理入口（步骤 8）：端口占用/冲突/非法 → 启动失败退出 1。
    let bound = bind_admin_listeners(
        &config.effective_admin_bind(),
        config.effective_admin_port(),
    )?;
    for warning in &bound.warnings {
        tracing::warn!("{warning}");
    }
    let listener_cancel = CancellationToken::new();
    let mut listener_tasks: Vec<JoinHandle<()>> = Vec::new();
    let mut first_local_addr: Option<std::net::SocketAddr> = None;
    for listener in bound.listeners {
        let local_addr = listener.local_addr().map_err(BootstrapError::LocalAddr)?;
        if first_local_addr.is_none() {
            first_local_addr = Some(local_addr);
        }
        tracing::info!(%local_addr, "管理入口 HTTPS 监听已绑定");
        listener_tasks.push(tokio::spawn(tls_glue::serve_admin_listener(
            listener,
            loaded_tls.material.clone(),
            router.clone(),
            listener_cancel.child_token(),
        )));
    }

    // 日志保留期每小时清理（启动首清已按配置执行）；每轮重新读取当前 ConfigStore。
    let retention_cancel = CancellationToken::new();
    let retention_task = spawn_log_retention_task(
        config.clone(),
        log_store.clone(),
        retention_cancel.clone(),
        Duration::from_secs(3600),
    );
    let audit_retention_task = spawn_audit_retention_task(
        audit.clone(),
        config.clone(),
        retention_cancel.child_token(),
        Duration::from_secs(3600),
    );
    let bans_watcher_task = crate::auth::login_guard::start_bans_watcher(
        login_guard.clone(),
        audit.clone(),
        sessions.clone(),
        retention_cancel.child_token(),
    );
    // 管理入口先就绪后后台 auto_resume（不等待客户端、不阻塞 health）；失败隔离仅 warn。
    let resume_manager = instance_manager.clone();
    let auto_resume_task = tokio::spawn(async move {
        let results = resume_manager.auto_resume().await;
        for (id, result) in results {
            if let Err(error) = result {
                if resume_manager.is_shutting_down() {
                    tracing::debug!(%id, code = %error.code, "自动恢复因关闭门控取消");
                } else {
                    tracing::warn!(%id, code = %error.code, "实例自动恢复失败");
                }
            }
        }
    });

    // 关闭日志上下文（版本/数据目录/静态目录/生效管理绑定/实际监听地址）同时用于就绪日志，
    // 并在收到退出信号后传给关闭编排写入最终 `httpx-server 已关闭`（R-117：启动/就绪/关闭含
    // 版本、数据目录、管理地址；仅安全配置值/路径/地址）。
    let log_context = ShutdownLogContext {
        version: SERVER_VERSION,
        data_dir: options.data_dir.display().to_string(),
        static_dir: options.static_dir.display().to_string(),
        admin_bind: config.effective_admin_bind(),
        admin_port: config.effective_admin_port(),
        local_addr: first_local_addr.map_or_else(
            || {
                format!(
                    "{}:{}",
                    config.effective_admin_bind(),
                    config.effective_admin_port()
                )
            },
            |addr| addr.to_string(),
        ),
    };
    tracing::info!(
        version = log_context.version,
        data_dir = %log_context.data_dir,
        static_dir = %log_context.static_dir,
        admin_bind = %log_context.admin_bind,
        admin_port = log_context.admin_port,
        local_addr = %log_context.local_addr,
        "httpx-server 就绪"
    );
    shutdown_signal().await;
    tracing::info!("收到退出信号，开始优雅关闭");
    // 立即置关闭门控，阻止 auto_resume 继续启动新实例（在途的单个 start 由关闭编排 await）。
    instance_manager.begin_shutdown();

    // 优雅关闭顺序（architecture §2.4）：admin drain → await auto_resume → 并行停止全部实例（≤10s）
    // → 取消/join 保留期与 bans/audit 后台任务 → 停止 metrics（最终 report 入队/排空）→ flush 日志。
    shutdown_ordered_with_instances(
        listener_cancel,
        listener_tasks,
        instance_manager.clone(),
        auto_resume_task,
        metrics_cancel,
        metrics,
        retention_cancel,
        retention_task,
        log_store,
        vec![audit_retention_task, bans_watcher_task],
        log_context,
    )
    .await;
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut terminate = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                match terminate.as_mut() {
                    Some(stream) => { stream.recv().await; }
                    None => { std::future::pending::<()>().await; }
                }
            } => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::LogRotationConfig;
    use axum::routing::get;
    use axum::Json;
    use httpx_metrics::{MetricsSettings, MetricsStore, RequestMeta};
    use httpx_types::ServerConfig;
    use std::fs;
    use std::net::{IpAddr, Ipv4Addr};
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::sync::Notify;

    #[test]
    fn relative_paths_are_resolved_against_cwd_and_absolute_paths_preserved() {
        let cwd = Path::new("C:\\work\\httpx");
        assert_eq!(
            absolute_against(cwd, Path::new("./data")),
            cwd.join("./data")
        );
        assert_eq!(
            absolute_against(cwd, Path::new("web/out")),
            cwd.join("web/out")
        );
        assert_eq!(
            absolute_against(cwd, Path::new("D:\\abs\\data")),
            PathBuf::from("D:\\abs\\data")
        );
    }

    #[test]
    fn invalid_admin_bind_fails_startup_validation() {
        let error =
            bind_admin_listeners("localhost", 19443).expect_err("hostname is not an IP literal");
        assert!(matches!(error, BootstrapError::InvalidBind(_)));
        let error = bind_admin_listeners("999.1.1.1", 19443).expect_err("invalid IPv4");
        assert!(matches!(error, BootstrapError::InvalidBind(_)));
    }

    #[tokio::test]
    async fn explicit_ipv4_bind_is_single_stack_and_port_zero_is_chosen_by_os() {
        let bound = bind_admin_listeners("127.0.0.1", 0).expect("bind loopback");
        assert_eq!(bound.listeners.len(), 1);
        assert!(bound.warnings.is_empty());
        let addr = bound.listeners[0].local_addr().expect("local addr");
        assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_ne!(addr.port(), 0);
    }

    #[tokio::test]
    async fn wildcard_bind_prioritizes_ipv4_and_may_degrade_ipv6_with_warning() {
        let bound = bind_admin_listeners("0.0.0.0", 0).expect("wildcard bind");
        assert!(!bound.listeners.is_empty());
        let v4 = bound.listeners[0].local_addr().expect("v4 addr");
        assert_eq!(v4.ip(), IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        assert_ne!(v4.port(), 0);
        if let Some(v6_listener) = bound.listeners.get(1) {
            let v6 = v6_listener.local_addr().expect("v6 addr");
            assert_eq!(v6.ip(), IpAddr::V6(Ipv6Addr::UNSPECIFIED));
            assert_eq!(
                v6.port(),
                v4.port(),
                "both wildcard listeners share the same effective port"
            );
        } else {
            assert!(
                !bound.warnings.is_empty(),
                "IPv6 degradation must produce a warning"
            );
        }
    }

    #[tokio::test]
    async fn port_conflict_is_reported_as_bind_error() {
        let first = bind_admin_listeners("127.0.0.1", 0).expect("first bind");
        let port = first.listeners[0].local_addr().expect("addr").port();
        let error = bind_admin_listeners("127.0.0.1", port).expect_err("second bind must fail");
        assert!(
            matches!(error, BootstrapError::Bind { .. }),
            "unexpected error: {error}"
        );
        drop(first);
        let reused = bind_admin_listeners("127.0.0.1", port).expect("port released after drop");
        drop(reused);
    }

    fn temp_bootstrap_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-bootstrap-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp bootstrap dir");
        dir
    }

    fn seed_old_rotated_log(dir: &Path) -> PathBuf {
        fs::write(dir.join("server.log"), b"").expect("seed current log file");
        let old = dir.join("server.log.1");
        fs::write(&old, b"").expect("seed old rotated log file");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&old)
            .expect("open old rotated log for mtime");
        file.set_modified(SystemTime::now() - Duration::from_secs(10 * 86_400))
            .expect("set rotated log mtime to 10 days ago");
        old
    }

    fn config_with_retention_days(days: u16, dir: &Path) -> ConfigStore {
        ConfigStore::new_for_runtime(
            ServerConfig {
                log_retention_days: days,
                ..ServerConfig::default()
            },
            dir.to_path_buf(),
            dir.join("web-out"),
            None,
            None,
        )
    }

    #[test]
    fn startup_retention_cleanup_uses_configured_days_not_hardcoded_default() {
        for (days, should_survive) in [(30u16, true), (7u16, false), (1u16, false)] {
            let dir = temp_bootstrap_dir(&format!("retention-{days}"));
            let old_rotated = seed_old_rotated_log(&dir);
            // 模拟启动：open 不做清理；随后 bootstrap 按配置值执行首清。
            let store = LogStore::open_with_rotation(&dir, 100, LogRotationConfig::default());
            assert!(
                old_rotated.exists(),
                "days={days}: LogStore::open must not pre-delete the 10-day-old rotated file"
            );
            let config = config_with_retention_days(days, &dir);
            let removed = cleanup_logs_with_config(&store, &config, SystemTime::now());
            assert_eq!(
                old_rotated.exists(),
                should_survive,
                "days={days}: 10-day-old rotated log survival mismatch (removed={removed})"
            );
            assert_eq!(removed, usize::from(!should_survive), "days={days}");
            assert!(
                dir.join("server.log").exists(),
                "current log is never removed"
            );
            store.shutdown();
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[tokio::test]
    async fn hourly_retention_task_rereads_current_config_after_hot_update() {
        let dir = temp_bootstrap_dir("retention-hot");
        let old_rotated = seed_old_rotated_log(&dir);
        let store = LogStore::open_with_rotation(&dir, 100, LogRotationConfig::default());
        let config = config_with_retention_days(30, &dir);
        let cancel = CancellationToken::new();
        let task = spawn_log_retention_task(
            config.clone(),
            store.clone(),
            cancel.clone(),
            Duration::from_millis(30),
        );
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(
            old_rotated.exists(),
            "logRetentionDays=30 must keep a 10-day-old rotated file across cleanup rounds"
        );
        // 模拟 WP-10 热更新 logRetentionDays 30 → 7：下一轮清理必须读取新值并删除旧文件。
        config.replace_values_for_test(ServerConfig {
            log_retention_days: 7,
            ..ServerConfig::default()
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        while old_rotated.exists() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            !old_rotated.exists(),
            "next cleanup round after hot update to logRetentionDays=7 must delete the 10-day-old rotated file"
        );
        assert!(dir.join("server.log").exists());
        cancel.cancel();
        let _ = tokio::time::timeout(Duration::from_secs(1), task).await;
        store.shutdown();
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn graceful_shutdown_keeps_metrics_available_during_admin_drain_and_persists_final_snapshot_afterward(
    ) {
        let dir = temp_bootstrap_dir("shutdown");
        let metrics_dir = dir.join("metrics");
        fs::create_dir_all(&metrics_dir).expect("create metrics dir");
        let db_path = metrics_dir.join("metrics.db");
        let metrics_cancel = CancellationToken::new();
        let metrics = Arc::new(MetricsService::start(
            || MetricsSettings {
                enabled: true,
                interval_seconds: 3600,
                ..MetricsSettings::default()
            },
            db_path.clone(),
            metrics_cancel.child_token(),
        ));
        // 产生真实指标活动，确保关闭时的最终快照有可落库内容。
        let metrics_handle = metrics.metrics();
        let instance = uuid::Uuid::new_v4();
        metrics_handle.instance_state(
            instance,
            httpx_metrics::InstanceState::Running,
            0,
            "shutdown-test",
        );
        let ip: IpAddr = "127.0.0.1".parse().expect("loopback ip");
        let ctx = metrics_handle
            .request_admitted(instance, &RequestMeta::new(ip, "/api/slow-metrics", "GET"));
        metrics_handle.request_body_read_ctx(&ctx, 1);
        metrics_handle.request_completed_ctx(&ctx, 200, 2, Duration::from_millis(1));

        let tls_root = dir.join("tls-root");
        fs::create_dir_all(&tls_root).expect("create tls root");
        let material = httpx_tls::load_or_generate_server_tls(None, None, &tls_root)
            .expect("TLS material for shutdown test");
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind shutdown test listener");
        let addr = listener.local_addr().expect("shutdown listener addr");
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let router = {
            let metrics = metrics.clone();
            let entered = entered.clone();
            let release = release.clone();
            Router::new().route(
                "/api/slow-metrics",
                get(move || {
                    let metrics = metrics.clone();
                    let entered = entered.clone();
                    let release = release.clone();
                    async move {
                        entered.notify_one();
                        release.notified().await;
                        let latest = metrics.latest();
                        let api_value = metrics.api_value(None);
                        Json(serde_json::json!({
                            "stopped": metrics.is_stopped(),
                            "hasMetrics": api_value.is_some(),
                            "enabled": latest.enabled,
                        }))
                    }
                }),
            )
        };
        let listener_cancel = CancellationToken::new();
        let listener_task = tokio::spawn(tls_glue::serve_admin_listener(
            listener,
            material,
            router,
            listener_cancel.child_token(),
        ));
        let client = tokio::spawn(async move {
            let connector = httpx_tls::build_client_tls_connector("127.0.0.1", None, true)
                .expect("client connector");
            let name = httpx_tls::server_name("127.0.0.1").expect("server name");
            let tcp = tokio::net::TcpStream::connect(addr)
                .await
                .expect("connect shutdown test listener");
            let mut tls = connector.connect(name, tcp).await.expect("tls connect");
            tls.write_all(
                b"GET /api/slow-metrics HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
            )
            .await
            .expect("write slow request");
            let mut response = Vec::new();
            tls.read_to_end(&mut response)
                .await
                .expect("read slow response");
            response
        });
        tokio::time::timeout(Duration::from_secs(5), entered.notified())
            .await
            .expect("in-flight handler entered");

        let retention_cancel = CancellationToken::new();
        let retention_task = {
            let cancel = retention_cancel.clone();
            tokio::spawn(async move {
                cancel.cancelled().await;
            })
        };
        let log_store = LogStore::memory(64);
        let shutdown_log_context = ShutdownLogContext {
            version: SERVER_VERSION,
            data_dir: "test-data".to_owned(),
            static_dir: "test-static".to_owned(),
            admin_bind: "127.0.0.1".to_owned(),
            admin_port: addr.port(),
            local_addr: addr.to_string(),
        };
        let shutdown = tokio::spawn(shutdown_ordered(
            listener_cancel.clone(),
            vec![listener_task],
            metrics_cancel.clone(),
            metrics.clone(),
            retention_cancel.clone(),
            retention_task,
            log_store,
            shutdown_log_context,
        ));
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert!(
            listener_cancel.is_cancelled(),
            "ordered shutdown must cancel the admin listener token first"
        );
        assert!(
            !metrics.is_stopped(),
            "metrics must remain running while the in-flight admin request is draining"
        );
        release.notify_one();

        let response = tokio::time::timeout(Duration::from_secs(5), client)
            .await
            .expect("in-flight response before drain timeout")
            .expect("client task");
        let response_text = String::from_utf8_lossy(&response);
        assert!(
            response_text.starts_with("HTTP/1.1 200"),
            "response={response_text}"
        );
        let (_, body) = response_text
            .split_once("\r\n\r\n")
            .expect("response headers/body separator");
        let body: serde_json::Value =
            serde_json::from_str(body.trim()).expect("slow metrics JSON body");
        assert_eq!(
            body["stopped"],
            serde_json::json!(false),
            "in-flight request must observe running metrics during drain: {body}"
        );
        assert_eq!(body["hasMetrics"], serde_json::json!(true));
        assert_eq!(body["enabled"], serde_json::json!(true));

        tokio::time::timeout(Duration::from_secs(8), shutdown)
            .await
            .expect("ordered shutdown must finish within budget")
            .expect("shutdown task join");
        assert!(
            metrics.is_stopped(),
            "metrics must stop only after drain completed"
        );

        // 最终快照在 drain 之后落盘：重开指标库读取历史，必须包含测试请求产生的 http.requests。
        let reopened = MetricsStore::open(&db_path);
        let history = reopened
            .history(
                "http.requests",
                Some("1h"),
                None,
                Utc::now().timestamp(),
                10,
            )
            .expect("metrics history query");
        let total: i64 = history.points.iter().map(|point| point.value).sum();
        assert!(
            total >= 1,
            "final metrics snapshot persisted after drain must contain the recorded request; points={:?}",
            history.points
        );
        reopened.close();
        let _ = fs::remove_dir_all(&dir);
    }
}
