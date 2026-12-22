//! `httpx-client` —— 无界面隧道客户端：CLI、TLS 连接/认证、自动重连退避、退出码与脱敏日志
//! （WP-07；architecture §9.6；config.md §6；requirements R-52/R-53/R-60/R-61/R-65）。
//!
//! # 运行时阶段
//! 1. 解析/校验 CLI（[`cli`]）：缺必填、未知参数（含任何目标参数）、非法端口/日志级别/
//!    clientId、非法 host 或丢失令牌 → 退出码 4，不发起连接；`--help`/`--version` → 0。
//! 2. 初始化脱敏日志（[`logging`]）：stdout 行格式 `UTC 毫秒时间 + 级别 + 事件`；`--insecure`
//!    启动时 warn 一次“不安全/跳过证书校验”；令牌在日志写入器内整行再脱敏一次。
//! 3. 构建 TLS connector（[`prepare_connector`]）：`--tls-ca` 替换系统根、仍校验证书/主机名；
//!    `--insecure` 显式跳过链/主机名/有效期校验；默认系统根 + 主机名校验；SNI/校验目标为
//!    `--server-host`（IP 字面量按 IP SAN）。
//! 4. 主循环（[`run_client_loop`]）：TCP 连接（10s 超时）→ TLS 握手（10s 超时）→
//!    `perform_client_handshake` → `run_client_connection`；认证成功后重置退避。退避序列
//!    `[1,2,4,8,16,30,30,…]` 秒；退避等待与各连接阶段均可被 `shutdown`（Ctrl+C / Unix SIGTERM）
//!    立即打断并退出 0。认证成功后为每条连接随机选择 `[2h,6h]` 生存期，到期主动优雅关闭并按
//!    正常流程（短暂随机延迟后）重连，避免单条 TLS 长连接寿命过长形成固定指纹。
//! 5. 退出码：0 正常退出；1 其他致命（协议/内部错误/BAD_VERSION/PROTOCOL_ERROR/INTERNAL 拒绝）；
//!    2 令牌被拒（AUTH_FAILED，含令牌格式非法/被轮换）；3 TLS 证书或主机名校验失败；
//!    4 参数/用法错误。DNS 失败、连接被拒/超时、TLS 握手网络错误、已认证后的断开/心跳超时/
//!    服务端重启/停止、`INSTANCE_UNAVAILABLE` 均不退出，按退避重连。
//!
//! # 秘密与日志
//! 令牌只出现在 `CLIENT_HELLO` 的加密通道载荷中；本 crate 不记录令牌、Authorization/Cookie 或
//! 请求/响应体。错误文本经 [`logging::redact_token`] 兜底脱敏。日志级别由 `--log-level` 固定，
//! 不读取 `RUST_LOG`。

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod cli;
pub mod logging;

use std::io;
use std::time::Duration;

use httpx_tls::TlsError;
use httpx_tunnel::{
    perform_client_handshake, run_client_connection_with_activity, ClientHandshakeError,
    ClientRunError,
};
use rand::Rng;
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::TlsConnector;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

pub use cli::{
    parse_cli, parse_server_port, usage_hint, Cli, CliParseOutcome, ClientSettings, LogLevel,
    ENV_TOKEN, EXIT_AUTH_REJECTED, EXIT_FATAL, EXIT_OK, EXIT_TLS_VERIFY, EXIT_USAGE,
    MAX_CLIENT_ID_BYTES, MAX_TOKEN_BYTES, MIN_TOKEN_BYTES,
};
pub use logging::{
    init_logging, redact_token, RedactingMakeWriter, RedactingWriter, UtcMillisTimer,
};

/// TCP 连接服务端超时（architecture §9.6：连接超时 10s；失败/超时按退避重试）。
pub const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// TLS 握手总超时（10s；证书/主机名校验失败立即退出 3，其余网络/超时错误按退避重试）。
pub const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// 重连退避序列（秒）；认证成功后重置回首项 1s，末项 30s 持续重复。
pub const BACKOFF_SECONDS: [u64; 6] = [1, 2, 4, 8, 16, 30];
/// `--insecure` 启动时输出一次（warn 级别）的明确不安全警告（config.md §6.3 / AC-65.1）。
pub const INSECURE_WARNING: &str = "已跳过服务端证书校验（不安全，仅用于测试）";
/// 认证成功后单条连接随机生存期下限（2 小时）：避免单条 TLS 长连接寿命过长形成指纹。
pub const SESSION_LIFETIME_MIN_SECS: u64 = 2 * 60 * 60;
/// 认证成功后单条连接随机生存期上限（6 小时）。
pub const SESSION_LIFETIME_MAX_SECS: u64 = 6 * 60 * 60;
/// 周期性重连前的短暂随机延迟上限（毫秒）；正常重连不进入失败退避序列。
pub const PERIODIC_RECONNECT_MAX_DELAY_MILLIS: u64 = 2_000;
/// 周期重连要求连接连续空闲的确认窗口（毫秒）：生存期到期后需连续空闲该时长才断开重连，
/// 避免打断在途请求/SSE 流；期间仍正常接收新请求。
pub const PERIODIC_RECONNECT_IDLE_MIN_MILLIS: u64 = 2_000;

/// 把 `[0.0, 1.0]` 采样值映射为 `[2h, 6h]` 的连接生存期（纯函数便于单测边界）。
pub fn session_lifetime_from_unit(unit: f64) -> Duration {
    let clamped = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let min = SESSION_LIFETIME_MIN_SECS as f64;
    let max = SESSION_LIFETIME_MAX_SECS as f64;
    Duration::from_secs((min + (max - min) * clamped).round() as u64)
}

/// 随机选择本连接生存期：`uniform(2h, 6h)`。
pub fn random_session_lifetime() -> Duration {
    let unit: f64 = rand::rng().random_range(0.0..=1.0);
    session_lifetime_from_unit(unit)
}

/// 把 `[0.0, 1.0]` 采样值映射为 `[0, 2s]` 的周期重连延迟（纯函数）。
pub fn periodic_reconnect_delay_from_unit(unit: f64) -> Duration {
    let clamped = if unit.is_finite() {
        unit.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let millis = (PERIODIC_RECONNECT_MAX_DELAY_MILLIS as f64 * clamped).round() as u64;
    Duration::from_millis(millis)
}

/// 随机选择周期重连前的短暂延迟：`uniform(0, 2s)`。
pub fn random_periodic_reconnect_delay() -> Duration {
    let unit: f64 = rand::rng().random_range(0.0..=1.0);
    periodic_reconnect_delay_from_unit(unit)
}

/// 退避计时器：产出 `[1,2,4,8,16,30,30,…]` 秒；`reset` 后回到 1s（认证成功时调用）。
#[derive(Debug, Clone, Default)]
pub struct Backoff {
    next_index: usize,
}

impl Backoff {
    /// 从首项 1s 开始的新退避序列。
    pub fn new() -> Self {
        Self { next_index: 0 }
    }

    /// 重置为序列首项（收到 `SERVER_AUTH_OK` 即认证成功时调用）。
    pub fn reset(&mut self) {
        self.next_index = 0;
    }

    /// 取下一次退避时长并推进游标；超过末项 30s 后持续返回 30s。
    pub fn next_delay(&mut self) -> Duration {
        let index = self.next_index.min(BACKOFF_SECONDS.len() - 1);
        let seconds = BACKOFF_SECONDS[index];
        self.next_index = self.next_index.saturating_add(1);
        Duration::from_secs(seconds)
    }
}

/// 连接初始化（connector 构建）错误：用法错误退出 4，其他本地初始化失败退出 1。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientInitError {
    /// 用户提供的参数/CA 文件无效（`--tls-ca` 不可读/不是有效 PEM、非法主机名等）→ 退出码 4。
    Usage(String),
    /// 系统信任根不可用或内部 TLS 配置构建失败 → 退出码 1。
    Fatal(String),
}

impl ClientInitError {
    /// 对应进程退出码（Usage → 4；Fatal → 1）。
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_) => EXIT_USAGE,
            Self::Fatal(_) => EXIT_FATAL,
        }
    }

    /// 不含秘密的错误原因文本。
    pub fn reason(&self) -> &str {
        match self {
            Self::Usage(message) | Self::Fatal(message) => message,
        }
    }
}

/// 一次连接尝试/运行的结果（由纯映射函数产生，便于单测退出码/重试策略）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttemptOutcome {
    /// 收到退出信号/取消：正常退出 0。
    Shutdown,
    /// 可重试（不退出）：DNS/TCP/TLS 网络错误、认证超时/IO、`INSTANCE_UNAVAILABLE`、认证后断开/
    /// 心跳超时/服务端停止。`authenticated=true` 表示本轮已收到 `SERVER_AUTH_OK`，主循环据此
    /// 先把退避重置为 1s。
    Retryable {
        /// 不含秘密的断开/失败原因（写日志）。
        reason: String,
        /// 本轮是否曾认证成功（收到 `SERVER_AUTH_OK`）。
        authenticated: bool,
    },
    /// 认证后连接生存期到期：主动优雅关闭并按正常流程快速重连（不计失败、不进入退避序列）。
    PeriodicReconnect {
        /// 不含秘密的原因（写日志）。
        reason: String,
    },
    /// 不可重试的致命错误：按 `exit_code` 退出（1/2/3）。
    Fatal {
        /// 进程退出码（1 其他致命、2 令牌被拒、3 TLS 校验失败）。
        exit_code: u8,
        /// 不含秘密的原因文本（写日志）。
        reason: String,
    },
}

/// 构建隧道客户端 TLS connector（`--tls-ca`/`--insecure`/默认系统根），并预先校验 host 语法。
///
/// 错误映射：非法主机名、自定义 CA 不可读/无效 → [`ClientInitError::Usage`]（退出 4，不发起连接）；
/// 系统根不可用/内部配置构建失败 → [`ClientInitError::Fatal`]（退出 1）。
pub fn prepare_connector(settings: &ClientSettings) -> Result<TlsConnector, ClientInitError> {
    if let Err(err) = httpx_tls::server_name(&settings.server_host) {
        return Err(ClientInitError::Usage(format!("非法 --server-host: {err}")));
    }
    match httpx_tls::build_client_tls_connector(
        &settings.server_host,
        settings.tls_ca.as_deref(),
        settings.insecure,
    ) {
        Ok(connector) => Ok(connector),
        Err(err) => {
            // --tls-ca 的路径/PEM 问题属于用户参数无效（4）；系统根/内部配置失败属于本地初始化
            // 错误（1）。无论哪类都不回显任何秘密（TlsError 只含路径/原因）。
            let usage_error = matches!(
                &err,
                TlsError::InvalidServerName { .. }
                    | TlsError::ReadCaFile { .. }
                    | TlsError::InvalidCaPem { .. }
                    | TlsError::NoCaCertificates { .. }
            );
            let reason = format!("TLS 客户端初始化失败: {err}");
            if usage_error {
                Err(ClientInitError::Usage(reason))
            } else {
                Err(ClientInitError::Fatal(reason))
            }
        }
    }
}

/// 判断 TLS 握手 I/O 错误是否属于**证书链/主机名校验失败**（退出码 3，不重试）。
///
/// tokio-rustls 把 rustls 的 `InvalidCertificate`/证书告警包装为 `io::ErrorKind::InvalidData`
/// （Display 含 `invalid peer certificate: ...` 或 `UnknownCA` 等）。这里以错误文本关键词 +
/// `InvalidData` 识别，避免让证书校验失败被当成可重试的网络错误而无限重试。
pub fn is_tls_certificate_failure(err: &io::Error) -> bool {
    let text = err.to_string().to_ascii_lowercase();
    text.contains("certificate")
        || text.contains("unknownca")
        || text.contains("unknown issuer")
        || text.contains("not valid for name")
}

/// 把 TLS 握手 I/O 错误映射为退出码/重试策略：
/// - 证书/主机名校验失败 → Fatal 3；
/// - 其他 `InvalidData`（rustls 协议/告警错误，如协议版本不兼容）→ Fatal 1；
/// - 连接重置/EOF/超时等网络错误 → Retryable（不退出）。
pub fn classify_tls_handshake_error(err: &io::Error) -> AttemptOutcome {
    if is_tls_certificate_failure(err) {
        AttemptOutcome::Fatal {
            exit_code: EXIT_TLS_VERIFY,
            reason: format!("TLS 证书或主机名校验失败: {err}"),
        }
    } else if err.kind() == io::ErrorKind::InvalidData {
        AttemptOutcome::Fatal {
            exit_code: EXIT_FATAL,
            reason: format!("TLS 协议握手失败: {err}"),
        }
    } else {
        AttemptOutcome::Retryable {
            reason: format!("TLS 握手网络错误: {err}"),
            authenticated: false,
        }
    }
}

/// 把 `SERVER_REJECT` 拒绝码名称映射为退出码/重试策略（architecture §9.6）：
/// - `AUTH_FAILED` → Fatal 2（令牌被拒/已轮换，不重试）；
/// - `INSTANCE_UNAVAILABLE` → Retryable（实例暂不可用，退避重连）；
/// - `BAD_VERSION`/`PROTOCOL_ERROR`/`INTERNAL`/其他 → Fatal 1（不重试）。
pub fn classify_reject_code(code_name: &str, message: &str) -> AttemptOutcome {
    match code_name {
        "AUTH_FAILED" => AttemptOutcome::Fatal {
            exit_code: EXIT_AUTH_REJECTED,
            reason: "令牌被拒绝（AUTH_FAILED）；请检查令牌是否正确或是否已轮换".to_owned(),
        },
        "INSTANCE_UNAVAILABLE" => AttemptOutcome::Retryable {
            reason: format!("实例不可用（INSTANCE_UNAVAILABLE）: {message}"),
            authenticated: false,
        },
        other => AttemptOutcome::Fatal {
            exit_code: EXIT_FATAL,
            reason: format!("服务端拒绝认证（{other}）: {message}"),
        },
    }
}

/// 把预认证阶段错误映射为退出码/重试策略：
/// - `Rejected` → [`classify_reject_code`]；`Timeout`/`Io` → Retryable；`Protocol` → Fatal 1；
/// - `Cancelled` → Shutdown（退出 0）。
pub fn classify_handshake_error(err: ClientHandshakeError) -> AttemptOutcome {
    match err {
        ClientHandshakeError::Rejected { code, message } => {
            classify_reject_code(code.name(), &message)
        }
        ClientHandshakeError::Timeout => AttemptOutcome::Retryable {
            reason: "等待服务端认证响应超时（10s）".to_owned(),
            authenticated: false,
        },
        ClientHandshakeError::Io(err) => AttemptOutcome::Retryable {
            reason: format!("认证握手 I/O 错误: {err}"),
            authenticated: false,
        },
        ClientHandshakeError::Protocol(message) => AttemptOutcome::Fatal {
            exit_code: EXIT_FATAL,
            reason: format!("认证握手协议错误: {message}"),
        },
        ClientHandshakeError::Cancelled => AttemptOutcome::Shutdown,
    }
}

/// 把已认证连接运行结束原因映射为退出码/重试策略：
/// - `Shutdown` → Shutdown（退出 0）；
/// - `Disconnected`（服务端关闭/停止/重启/心跳超时/读失败）→ Retryable 且
///   `authenticated=true`（主循环重置退避到 1s）；
/// - `Protocol`（非法帧/内部编码错误）→ Fatal 1。
pub fn classify_run_error(err: ClientRunError) -> AttemptOutcome {
    match err {
        ClientRunError::Shutdown => AttemptOutcome::Shutdown,
        ClientRunError::Disconnected(reason) => AttemptOutcome::Retryable {
            reason: format!("连接断开: {reason}"),
            authenticated: true,
        },
        ClientRunError::Protocol(reason) => AttemptOutcome::Fatal {
            exit_code: EXIT_FATAL,
            reason: format!("隧道协议错误: {reason}"),
        },
    }
}

/// 等待周期性重连窗口：先等待 `lifetime` 到期，再等到连接**无活跃请求且连续空闲 `idle`**。
///
/// - 到期后若仍有在途流（`activity > 0`），等待其归零；期间不主动拒绝/阻塞新请求；
/// - 归零后需连续保持空闲 `idle`；期间若有新请求开始，重新等待空闲；
/// - 返回 `true` 表示可以执行周期性重连；返回 `false` 表示收到 `shutdown` 或活动通道关闭
///   （隧道连接已结束，由调用方按实际连接结果处理）。
async fn wait_for_periodic_reconnect(
    lifetime: Duration,
    mut activity: watch::Receiver<usize>,
    idle: Duration,
    shutdown: &CancellationToken,
) -> bool {
    tokio::select! {
        biased;
        _ = shutdown.cancelled() => return false,
        _ = tokio::time::sleep(lifetime) => {}
    }
    info!(
        lifetime_secs = lifetime.as_secs(),
        "连接生存期到期，等待连接空闲后周期性重连"
    );
    loop {
        if shutdown.is_cancelled() {
            return false;
        }
        if *activity.borrow_and_update() != 0 {
            tokio::select! {
                biased;
                _ = shutdown.cancelled() => return false,
                result = activity.wait_for(|active| *active == 0) => {
                    if result.is_err() {
                        return false;
                    }
                }
            }
            continue;
        }
        tokio::select! {
            biased;
            _ = shutdown.cancelled() => return false,
            _ = tokio::time::sleep(idle) => {
                if *activity.borrow_and_update() == 0 {
                    return true;
                }
            }
            changed = activity.changed() => {
                if changed.is_err() {
                    return false;
                }
            }
        }
    }
}

/// 单次连接生命周期：TCP（10s 超时）→ TLS（10s 超时）→ 认证 → 运行；所有等待均可被 `shutdown`
/// 打断并立即 drop 当前流（关闭 TCP/TLS）。结果为纯策略枚举，由 [`run_client_loop`] 决定退避/退出。
async fn connect_and_run(
    settings: &ClientSettings,
    connector: &TlsConnector,
    shutdown: &CancellationToken,
) -> AttemptOutcome {
    let tcp = tokio::select! {
        biased;
        _ = shutdown.cancelled() => return AttemptOutcome::Shutdown,
        result = tokio::time::timeout(
            TCP_CONNECT_TIMEOUT,
            TcpStream::connect((settings.server_host.as_str(), settings.server_port)),
        ) => match result {
            Ok(Ok(stream)) => {
                // 小帧（心跳/请求/响应）延时不因 Nagle 合并；失败不影响连接功能。
                let _ = stream.set_nodelay(true);
                debug!(
                    server_host = %settings.server_host,
                    server_port = settings.server_port,
                    "TCP 已连接"
                );
                stream
            }
            Ok(Err(err)) => {
                return AttemptOutcome::Retryable {
                    reason: format!("TCP 连接失败: {err}"),
                    authenticated: false,
                };
            }
            Err(_elapsed) => {
                return AttemptOutcome::Retryable {
                    reason: format!("TCP 连接超时（{}s）", TCP_CONNECT_TIMEOUT.as_secs()),
                    authenticated: false,
                };
            }
        }
    };

    // 每次连接从 --server-host 重新构造 SNI/主机名校验目标（IP 字面量按 IP SAN）。
    let server_name = match httpx_tls::server_name(&settings.server_host) {
        Ok(name) => name,
        Err(err) => {
            return AttemptOutcome::Fatal {
                exit_code: EXIT_USAGE,
                reason: format!("非法 --server-host: {err}"),
            };
        }
    };
    let mut tls = tokio::select! {
        biased;
        _ = shutdown.cancelled() => return AttemptOutcome::Shutdown,
        result = tokio::time::timeout(
            TLS_HANDSHAKE_TIMEOUT,
            connector.connect(server_name, tcp),
        ) => match result {
            Ok(Ok(stream)) => {
                info!(
                    server_host = %settings.server_host,
                    server_port = settings.server_port,
                    "TLS 握手完成"
                );
                stream
            }
            Ok(Err(err)) => return classify_tls_handshake_error(&err),
            Err(_elapsed) => {
                return AttemptOutcome::Retryable {
                    reason: format!("TLS 握手超时（{}s）", TLS_HANDSHAKE_TIMEOUT.as_secs()),
                    authenticated: false,
                };
            }
        }
    };

    let auth_result = tokio::select! {
        biased;
        _ = shutdown.cancelled() => return AttemptOutcome::Shutdown,
        result = perform_client_handshake(&mut tls, &settings.token, &settings.client_id) => result,
    };
    let auth_ok = match auth_result {
        Ok(auth_ok) => auth_ok,
        Err(err) => return classify_handshake_error(err),
    };
    info!(
        conn_id = auth_ok.conn_id,
        target_scheme = ?auth_ok.target_scheme,
        target_host = %auth_ok.target_host,
        target_port = auth_ok.target_port,
        heartbeat_seconds = auth_ok.heartbeat_interval_seconds,
        compression_level = auth_ok.compression_level,
        "认证成功"
    );

    // 每条已认证连接随机选择 2h–6h 生存期；到期后不立即断开，而是进入 draining：等待所有
    // 在途请求完成并连续空闲 2s 后再优雅关闭、按正常流程快速重连，避免打断在途请求/SSE；
    // 持续有流量时重连顺延到下一个空闲窗口。全局 shutdown 仍优先并立即退出 Shutdown。
    let lifetime = random_session_lifetime();
    info!(
        lifetime_secs = lifetime.as_secs(),
        "本次连接生存期（到期后空闲窗口周期性重连）"
    );
    let conn_shutdown = shutdown.child_token();
    let (activity_tx, activity_rx) = watch::channel(0usize);
    // run_client_connection 拥有 TLS 流并响应 shutdown；收到信号会清理内部任务并返回 Shutdown。
    let mut run = Box::pin(run_client_connection_with_activity(
        tls,
        auth_ok,
        conn_shutdown.clone(),
        activity_tx,
    ));
    let idle_window = Duration::from_millis(PERIODIC_RECONNECT_IDLE_MIN_MILLIS);
    let mut draining = Box::pin(wait_for_periodic_reconnect(
        lifetime,
        activity_rx,
        idle_window,
        &shutdown,
    ));
    tokio::select! {
        biased;
        _ = shutdown.cancelled() => {
            conn_shutdown.cancel();
            let _ = (&mut run).await;
            AttemptOutcome::Shutdown
        }
        result = &mut run => classify_run_error(result),
        idle_ready = &mut draining => {
            if shutdown.is_cancelled() {
                conn_shutdown.cancel();
                let _ = (&mut run).await;
                return AttemptOutcome::Shutdown;
            }
            if idle_ready {
                info!(
                    lifetime_secs = lifetime.as_secs(),
                    "连接已空闲，执行周期性重连"
                );
                conn_shutdown.cancel();
                let run_result = (&mut run).await;
                if shutdown.is_cancelled() {
                    AttemptOutcome::Shutdown
                } else if matches!(run_result, ClientRunError::Shutdown) {
                    AttemptOutcome::PeriodicReconnect {
                        reason: format!(
                            "连接生存期到期（{} 秒）且连接空闲，周期性重连",
                            lifetime.as_secs()
                        ),
                    }
                } else {
                    classify_run_error(run_result)
                }
            } else {
                // 活动通道关闭（隧道连接已结束）或 shutdown：按连接真实结果分类。
                let run_result = (&mut run).await;
                if shutdown.is_cancelled() {
                    AttemptOutcome::Shutdown
                } else {
                    classify_run_error(run_result)
                }
            }
        }
    }
}

/// 前台运行客户端主循环，直到收到 `shutdown`（返回 0）或不可重试错误（返回 1/2/3）。
///
/// - 每次失败可重试时记录原因与第 n 次退避、等待 `1/2/4/8/16/30/…` 秒后可被信号打断；
/// - 上一轮已认证成功（`authenticated=true`）时先把退避重置为 1s 并重置重试计数；
/// - 认证/连接阶段收到信号：取消 `shutdown` 后所有 `select!` 立即退出并 drop 流，日志记录正常退出。
pub async fn run_client_loop(
    settings: ClientSettings,
    connector: TlsConnector,
    shutdown: CancellationToken,
) -> u8 {
    let mut backoff = Backoff::new();
    let mut retry_attempt: u32 = 0;
    loop {
        if shutdown.is_cancelled() {
            info!(exit_code = EXIT_OK, "收到退出信号，正常退出");
            return EXIT_OK;
        }
        info!(
            server_host = %settings.server_host,
            server_port = settings.server_port,
            client_id = %settings.client_id,
            "连接中"
        );
        let outcome = connect_and_run(&settings, &connector, &shutdown).await;
        match outcome {
            AttemptOutcome::Shutdown => {
                info!(exit_code = EXIT_OK, "收到退出信号，正常退出");
                return EXIT_OK;
            }
            AttemptOutcome::PeriodicReconnect { reason } => {
                backoff.reset();
                retry_attempt = 0;
                let delay = random_periodic_reconnect_delay();
                info!(
                    reason = %reason,
                    delay_ms = delay.as_millis() as u64,
                    "周期性重连（不经过失败退避）"
                );
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => {
                        info!(exit_code = EXIT_OK, "周期性重连等待期间收到退出信号，正常退出");
                        return EXIT_OK;
                    }
                    _ = tokio::time::sleep(delay) => {}
                }
            }
            AttemptOutcome::Fatal { exit_code, reason } => {
                error!(exit_code, reason = %reason, "不可重试错误，客户端退出");
                return exit_code;
            }
            AttemptOutcome::Retryable {
                reason,
                authenticated,
            } => {
                if authenticated {
                    backoff.reset();
                    retry_attempt = 0;
                }
                let delay = backoff.next_delay();
                retry_attempt = retry_attempt.saturating_add(1);
                let delay_secs = delay.as_secs();
                warn!(
                    reason = %reason,
                    retry_attempt,
                    delay_secs,
                    "第 {} 次退避重试（{} 秒后重连）",
                    retry_attempt,
                    delay_secs
                );
                tokio::select! {
                    biased;
                    _ = shutdown.cancelled() => {
                        info!(exit_code = EXIT_OK, "退避等待期间收到退出信号，正常退出");
                        return EXIT_OK;
                    }
                    _ = tokio::time::sleep(delay) => {}
                }
            }
        }
    }
}

async fn ctrl_c_or_pending() {
    match tokio::signal::ctrl_c().await {
        Ok(()) => {}
        Err(err) => {
            // 无法注册 Ctrl+C 时不能把它当成“收到退出信号”；记录并永久等待，不误退 0。
            warn!(error = %err, "无法注册 Ctrl+C 信号处理");
            std::future::pending::<()>().await;
        }
    }
}

/// 等待退出信号：Ctrl+C（所有平台）、Unix SIGTERM、Windows CTRL_BREAK；收到后调用方取消 `shutdown`。
///
/// Windows 无 SIGTERM；额外监听 CTRL_BREAK 以便测试/服务管理器通过进程组优雅停止（与 Ctrl+C
/// 同样映射为退出码 0）。信号注册失败时记录 warn 并保持等待，不误判为收到退出信号。
pub async fn wait_for_shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut sigterm) => {
                tokio::select! {
                    _ = ctrl_c_or_pending() => {}
                    _ = sigterm.recv() => {}
                }
            }
            Err(err) => {
                warn!(error = %err, "无法注册 SIGTERM 信号处理，仅监听 Ctrl+C");
                ctrl_c_or_pending().await;
            }
        }
    }
    #[cfg(windows)]
    {
        use tokio::signal::windows::ctrl_break;
        match ctrl_break() {
            Ok(mut ctrl_break) => {
                tokio::select! {
                    _ = ctrl_c_or_pending() => {}
                    _ = ctrl_break.recv() => {}
                }
            }
            Err(err) => {
                warn!(error = %err, "无法注册 CTRL_BREAK 信号处理，仅监听 Ctrl+C");
                ctrl_c_or_pending().await;
            }
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        ctrl_c_or_pending().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_sequence_matches_contract_and_resets() {
        let mut backoff = Backoff::new();
        let sequence: Vec<u64> = (0..9).map(|_| backoff.next_delay().as_secs()).collect();
        assert_eq!(sequence, vec![1, 2, 4, 8, 16, 30, 30, 30, 30]);
        backoff.reset();
        assert_eq!(
            backoff.next_delay().as_secs(),
            1,
            "auth success resets to 1s"
        );
        assert_eq!(backoff.next_delay().as_secs(), 2);
    }

    #[test]
    fn session_lifetime_samples_cover_two_to_six_hours_and_vary() {
        assert_eq!(
            session_lifetime_from_unit(0.0),
            Duration::from_secs(2 * 3600)
        );
        assert_eq!(
            session_lifetime_from_unit(0.5),
            Duration::from_secs(4 * 3600)
        );
        assert_eq!(
            session_lifetime_from_unit(1.0),
            Duration::from_secs(6 * 3600)
        );
        assert_eq!(
            session_lifetime_from_unit(-5.0),
            Duration::from_secs(2 * 3600)
        );
        assert_eq!(
            session_lifetime_from_unit(9.0),
            Duration::from_secs(6 * 3600)
        );
        let mut min = Duration::MAX;
        let mut max = Duration::ZERO;
        for _ in 0..64 {
            let lifetime = random_session_lifetime();
            assert!(lifetime >= Duration::from_secs(SESSION_LIFETIME_MIN_SECS));
            assert!(lifetime <= Duration::from_secs(SESSION_LIFETIME_MAX_SECS));
            min = min.min(lifetime);
            max = max.max(lifetime);
        }
        assert!(
            min < max,
            "session lifetime must be randomized per connection"
        );
    }

    #[tokio::test]
    async fn periodic_reconnect_waits_for_active_streams_then_idle_window() {
        let (tx, rx) = watch::channel(1usize);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(async move {
            wait_for_periodic_reconnect(
                Duration::from_millis(10),
                rx,
                Duration::from_millis(80),
                &shutdown,
            )
            .await
        });
        // 有在途流时到期也不返回。
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!task.is_finished(), "must not reconnect with active stream");
        tx.send(0).unwrap();
        // 流结束但空闲窗口尚未满足。
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!task.is_finished(), "must wait for the idle window");
        let ready = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("idle window completes")
            .expect("join");
        assert!(ready, "idle window reached");
    }

    #[tokio::test]
    async fn periodic_reconnect_new_stream_during_idle_window_restarts_wait() {
        let (tx, rx) = watch::channel(0usize);
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(async move {
            wait_for_periodic_reconnect(
                Duration::from_millis(10),
                rx,
                Duration::from_millis(100),
                &shutdown,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(40)).await;
        tx.send(1).unwrap();
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!task.is_finished());
        tx.send(0).unwrap();
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !task.is_finished(),
            "idle timer must restart after a new stream"
        );
        let ready = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .expect("idle window completes")
            .expect("join");
        assert!(ready);
    }

    #[tokio::test]
    async fn periodic_reconnect_immediate_when_already_idle() {
        let (_tx, rx) = watch::channel(0usize);
        let shutdown = CancellationToken::new();
        let started = tokio::time::Instant::now();
        let ready = wait_for_periodic_reconnect(
            Duration::from_millis(10),
            rx,
            Duration::from_millis(20),
            &shutdown,
        )
        .await;
        assert!(ready);
        assert!(started.elapsed() >= Duration::from_millis(20));
    }

    #[tokio::test]
    async fn periodic_reconnect_shutdown_wins_immediately() {
        let (_tx, rx) = watch::channel(1usize);
        let shutdown = CancellationToken::new();
        let cancel = shutdown.clone();
        let task = tokio::spawn(async move {
            wait_for_periodic_reconnect(
                Duration::from_secs(3600),
                rx,
                Duration::from_secs(30),
                &cancel,
            )
            .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        shutdown.cancel();
        let ready = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("shutdown interrupts promptly")
            .expect("join");
        assert!(!ready, "shutdown must abort periodic reconnect wait");
    }

    #[test]
    fn periodic_reconnect_delay_is_zero_to_two_seconds() {
        assert_eq!(periodic_reconnect_delay_from_unit(0.0), Duration::ZERO);
        assert_eq!(
            periodic_reconnect_delay_from_unit(1.0),
            Duration::from_millis(PERIODIC_RECONNECT_MAX_DELAY_MILLIS)
        );
        for _ in 0..64 {
            let delay = random_periodic_reconnect_delay();
            assert!(delay <= Duration::from_millis(PERIODIC_RECONNECT_MAX_DELAY_MILLIS));
        }
    }

    #[test]
    fn tls_handshake_classification_maps_certificate_errors_to_exit_3_and_network_to_retry() {
        let unknown_issuer = io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid peer certificate: UnknownIssuer",
        );
        assert!(is_tls_certificate_failure(&unknown_issuer));
        match classify_tls_handshake_error(&unknown_issuer) {
            AttemptOutcome::Fatal { exit_code, reason } => {
                assert_eq!(exit_code, EXIT_TLS_VERIFY);
                assert!(
                    reason.contains("证书") || reason.contains("主机名"),
                    "{reason}"
                );
            }
            other => panic!("unknown issuer must be fatal exit 3, got {other:?}"),
        }
        let hostname_mismatch = io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid peer certificate: NotValidForName",
        );
        assert!(matches!(
            classify_tls_handshake_error(&hostname_mismatch),
            AttemptOutcome::Fatal {
                exit_code: EXIT_TLS_VERIFY,
                ..
            }
        ));
        let alert_unknown_ca = io::Error::new(
            io::ErrorKind::InvalidData,
            "received fatal alert: UnknownCA",
        );
        assert!(matches!(
            classify_tls_handshake_error(&alert_unknown_ca),
            AttemptOutcome::Fatal {
                exit_code: EXIT_TLS_VERIFY,
                ..
            }
        ));
        let protocol_mismatch = io::Error::new(
            io::ErrorKind::InvalidData,
            "received fatal alert: ProtocolVersion",
        );
        assert!(matches!(
            classify_tls_handshake_error(&protocol_mismatch),
            AttemptOutcome::Fatal {
                exit_code: EXIT_FATAL,
                ..
            }
        ));
        for kind in [
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::TimedOut,
            io::ErrorKind::UnexpectedEof,
        ] {
            let err = io::Error::new(kind, "network failure");
            assert!(!is_tls_certificate_failure(&err));
            match classify_tls_handshake_error(&err) {
                AttemptOutcome::Retryable { authenticated, .. } => assert!(!authenticated),
                other => panic!("{kind:?} must be retryable, got {other:?}"),
            }
        }
    }

    #[test]
    fn reject_and_run_error_mapping_matches_exit_codes_and_retry_policy() {
        match classify_reject_code("AUTH_FAILED", "authentication failed") {
            AttemptOutcome::Fatal { exit_code, reason } => {
                assert_eq!(exit_code, EXIT_AUTH_REJECTED);
                assert!(reason.contains("令牌被拒"), "{reason}");
            }
            other => panic!("AUTH_FAILED must be exit 2, got {other:?}"),
        }
        match classify_reject_code("INSTANCE_UNAVAILABLE", "starting") {
            AttemptOutcome::Retryable {
                authenticated,
                reason,
            } => {
                assert!(!authenticated);
                assert!(reason.contains("INSTANCE_UNAVAILABLE"), "{reason}");
            }
            other => panic!("INSTANCE_UNAVAILABLE must retry, got {other:?}"),
        }
        for code in ["BAD_VERSION", "PROTOCOL_ERROR", "INTERNAL", "SOMETHING_NEW"] {
            assert!(matches!(
                classify_reject_code(code, "x"),
                AttemptOutcome::Fatal {
                    exit_code: EXIT_FATAL,
                    ..
                }
            ));
        }
        assert!(matches!(
            classify_handshake_error(ClientHandshakeError::Timeout),
            AttemptOutcome::Retryable {
                authenticated: false,
                ..
            }
        ));
        assert!(matches!(
            classify_handshake_error(ClientHandshakeError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "eof"
            ))),
            AttemptOutcome::Retryable {
                authenticated: false,
                ..
            }
        ));
        assert!(matches!(
            classify_handshake_error(ClientHandshakeError::Protocol("bad frame".to_owned())),
            AttemptOutcome::Fatal {
                exit_code: EXIT_FATAL,
                ..
            }
        ));
        assert_eq!(
            classify_handshake_error(ClientHandshakeError::Cancelled),
            AttemptOutcome::Shutdown
        );
        match classify_run_error(ClientRunError::Disconnected("server closed".to_owned())) {
            AttemptOutcome::Retryable {
                authenticated,
                reason,
            } => {
                assert!(authenticated, "disconnect after auth resets backoff");
                assert!(reason.contains("连接断开"), "{reason}");
            }
            other => panic!("Disconnected must retry, got {other:?}"),
        }
        assert!(matches!(
            classify_run_error(ClientRunError::Protocol("bad frame".to_owned())),
            AttemptOutcome::Fatal {
                exit_code: EXIT_FATAL,
                ..
            }
        ));
        assert_eq!(
            classify_run_error(ClientRunError::Shutdown),
            AttemptOutcome::Shutdown
        );
    }

    #[test]
    fn prepare_connector_maps_bad_ca_and_bad_host_to_usage_errors() {
        let base = ClientSettings {
            server_host: "127.0.0.1".to_owned(),
            server_port: 443,
            token: "0123456789abcdef".to_owned(),
            tls_ca: None,
            insecure: false,
            client_id: String::new(),
            log_level: LogLevel::Info,
        };
        let mut missing_ca = base.clone();
        missing_ca.tls_ca = Some(std::path::PathBuf::from(
            "definitely-missing-httpx-client-ca-file.pem",
        ));
        match prepare_connector(&missing_ca) {
            Err(err) => {
                assert_eq!(err.exit_code(), EXIT_USAGE);
                assert!(matches!(err, ClientInitError::Usage(_)));
            }
            Ok(_) => panic!("missing CA file must fail connector construction"),
        }
        let mut bad_host = base;
        bad_host.server_host = "bad host!!".to_owned();
        let err = match prepare_connector(&bad_host) {
            Err(err) => err,
            Ok(_) => panic!("invalid host must fail connector construction"),
        };
        assert_eq!(err.exit_code(), EXIT_USAGE);
        // insecure 模式忽略 tls_ca（不读取不存在的文件），可成功构建 connector。
        let mut insecure_missing_ca = ClientSettings {
            server_host: "127.0.0.1".to_owned(),
            server_port: 443,
            token: "0123456789abcdef".to_owned(),
            tls_ca: Some(std::path::PathBuf::from(
                "definitely-missing-httpx-client-ca-file.pem",
            )),
            insecure: true,
            client_id: String::new(),
            log_level: LogLevel::Info,
        };
        assert!(prepare_connector(&insecure_missing_ca).is_ok());
        insecure_missing_ca.insecure = false;
        assert!(prepare_connector(&insecure_missing_ca).is_err());
    }

    #[tokio::test]
    async fn run_client_loop_exits_zero_immediately_when_shutdown_already_cancelled() {
        let connector = httpx_tls::build_client_tls_connector("127.0.0.1", None, true)
            .expect("insecure connector");
        let settings = ClientSettings {
            server_host: "127.0.0.1".to_owned(),
            server_port: 1,
            token: "0123456789abcdef".to_owned(),
            tls_ca: None,
            insecure: true,
            client_id: "unit-test".to_owned(),
            log_level: LogLevel::Info,
        };
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let started = std::time::Instant::now();
        let code = run_client_loop(settings, connector, shutdown).await;
        assert_eq!(code, EXIT_OK);
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "signal exit must be immediate"
        );
    }
}
