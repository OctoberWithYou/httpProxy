//! 进程级共享状态（[`AppState`]）：配置存储、静态托管、日志存储/级别热更新句柄、指标服务、
//! TLS 材料与启动元信息。WP-08 只由 health/static 使用；WP-09…WP-11 的认证/管理 API/实例管理器会
//! 在其上继续扩展（字段可增，不改变已有语义）。

use std::sync::Arc;

use chrono::{DateTime, Utc};
use httpx_metrics::MetricsService;
use httpx_tls::ServerTlsMaterial;

use crate::admin::static_files::StaticFiles;
use crate::audit::AuditStore;
use crate::auth::login_guard::LoginGuard;
use crate::auth::session::SessionStore;
use crate::config_store::ConfigStore;
use crate::logging::{LogLevelHandle, LogStore};

/// 服务端包版本（health 的 `version` 字段，`env!("CARGO_PKG_VERSION")`）。
pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// 每个管理连接注入的 TCP 对端 IP（不信任 `X-Forwarded-For`；登录计数/会话绑定均取此值）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerIp(pub std::net::IpAddr);

/// 共享应用状态（廉价克隆：内部句柄均为 Arc/克隆共享）。
#[derive(Clone)]
pub struct AppState {
    /// 配置存储骨架（values/effective/只读访问器）。
    pub config: ConfigStore,
    /// 静态资源处理器（staticDir 已绝对化）。
    pub static_files: StaticFiles,
    /// 日志查询/内存缓冲/文件层句柄。
    pub logs: LogStore,
    /// logLevel 热更新句柄（bootstrap 初始化后为 Some；测试可为 None）。
    pub log_level: Option<LogLevelHandle>,
    /// 指标服务（bootstrap 初始化后为 Some；测试可为 None）。
    pub metrics: Option<Arc<MetricsService>>,
    /// 管理入口 TLS 材料（bootstrap 加载后为 Some）。
    pub tls: Option<ServerTlsMaterial>,
    /// 管理员内存会话（重启即清空）。
    pub sessions: SessionStore,
    /// 登录防护与 bans.json 内存状态/watcher 目标。
    pub login_guard: Arc<LoginGuard>,
    /// 审计存储（JSONL + 内存索引）。
    pub audit: AuditStore,
    /// 进程启动时刻（UTC）。
    pub started_at: DateTime<Utc>,
    /// 服务版本。
    pub version: &'static str,
    /// 实例管理器（WP-11 bootstrap 装配后为 Some；单元测试可为 None）。
    pub instances: Option<Arc<crate::instances::InstanceManager>>,
}

impl AppState {
    /// health/版本使用的版本字符串。
    pub fn version(&self) -> &'static str {
        self.version
    }

    /// 日志级别热更新（若已装配）：更新 tracing reload Handle；未装配返回 `Ok(())`（测试状态）。
    pub fn set_log_level(&self, level: crate::logging::LogLevel) -> Result<(), String> {
        match &self.log_level {
            Some(handle) => handle.set_level(level),
            None => Ok(()),
        }
    }
}
