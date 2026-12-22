//! 服务端与实例配置模型、默认值/范围常量、严格 JSON 解析、校验与 `apply` 纯函数。
//!
//! 唯一契约来源：`docs/config.md` §3（`server.json` 15 个可写字段）与 §4（`instances.json` 实例
//! 配置与只读视图），以及 `docs/api-contract.md` §4.4/§4.5。本模块只包含纯逻辑、不做 I/O：
//!
//! - **服务端配置**：[`ServerConfig`]（15 个可写字段，`Default` 即契约默认值）、
//!   [`ServerConfigPatch`]（每个可写字段一个 `Option`；TLS 两个字段用 `Option<Option<String>>`
//!   区分「未提交」`None` 与「显式清空为 null」`Some(None)`）。HTTP 入口应先用
//!   [`parse_server_patch_json`] 对原始 JSON 做严格类型/范围/未知字段解析（收集全部字段错误），
//!   再用 [`validate_server_patch`] 校验最终状态（TLS 成对性、`adminPort` 与实例端口冲突），
//!   通过后用 [`apply_server_patch`] 得到新配置；PEM 文件可读性与证书/私钥配对由 `httpx-tls`
//!   在 server 层补充校验。
//! - **实例配置**：[`InstanceCreate`] / [`InstancePatch`]（请求 DTO，`deny_unknown_fields`）、
//!   [`InstanceConfig`]（持久化模型）、[`InstanceStatus`] / [`InstanceState`] /
//!   [`DesiredState`] / [`InstanceView`]（响应视图）。HTTP 入口用 [`parse_instance_create_json`] /
//!   [`parse_instance_patch_json`] 严格解析并收集字段错误，再依次调用
//!   [`validate_instance_create`] / [`validate_instance_patch`]（422 字段/规则校验）、
//!   [`validate_instance_create_conflicts`] / [`validate_instance_patch_conflicts`]（409 名称/端口
//!   冲突与运行中结构字段拒绝），最后用 [`apply_instance_create`] / [`apply_instance_patch`]
//!   原子合并并规范化（`name` trim、`targetHost` 规范化、`ipWhitelist` trim/去注释/去重）。
//! - **热配置投影**：[`HotProxyConfig`]、[`TunnelRuntimeConfig`]（architecture §5.1）。
//!
//! 所有校验/解析函数都不修改输入；错误以 [`ApiError`] 返回（422/409/400 及 `details[].field`）。

use std::fmt;
use std::net::IpAddr;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::error::{ApiError, FieldError};
use crate::net::{parse_whitelist, ParsedWhitelist};
use crate::target::{normalize_target_host, validate_target_host, TargetSpec};
use crate::time::rfc3339_millis;

// ---------------------------------------------------------------------------
// 默认值与范围常量（与 docs/config.md §3.2 / §4.2 逐项一致）
// ---------------------------------------------------------------------------

/// 服务端配置默认 `adminBind`：`0.0.0.0`（通配，管理入口同时尝试 IPv4/IPv6）。
pub const DEFAULT_ADMIN_BIND: &str = "0.0.0.0";
/// 服务端配置默认 `adminPort`：`9443`。
pub const DEFAULT_ADMIN_PORT: u16 = 9443;
/// 服务端配置默认 `sessionTtlSeconds`：`43200`（12 小时）。
pub const DEFAULT_SESSION_TTL_SECONDS: u32 = 43_200;
/// 服务端配置默认 `logLevel`：`info`。
pub const DEFAULT_LOG_LEVEL: LogLevel = LogLevel::Info;
/// 服务端配置默认 `logRetentionDays`：`7`。
pub const DEFAULT_LOG_RETENTION_DAYS: u16 = 7;
/// 服务端配置默认 `auditRetentionDays`：`90`。
pub const DEFAULT_AUDIT_RETENTION_DAYS: u16 = 90;
/// 服务端配置默认 `metricsEnabled`：`true`。
pub const DEFAULT_METRICS_ENABLED: bool = true;
/// 服务端配置默认 `metricsIntervalSeconds`：`10`。
pub const DEFAULT_METRICS_INTERVAL_SECONDS: u16 = 10;
/// 服务端配置默认 `metricsRetentionDays`：`7`。
pub const DEFAULT_METRICS_RETENTION_DAYS: u16 = 7;
/// 服务端配置默认 `metricsMaxIps`：`10000`。
pub const DEFAULT_METRICS_MAX_IPS: u32 = 10_000;
/// 服务端配置默认 `metricsMaxPaths`：`1000`。
pub const DEFAULT_METRICS_MAX_PATHS: u32 = 1_000;
/// 服务端配置默认 `metricsStoreTopIps`：`100`。
pub const DEFAULT_METRICS_STORE_TOP_IPS: u16 = 100;
/// 服务端配置默认 `metricsStoreTopPaths`：`100`。
pub const DEFAULT_METRICS_STORE_TOP_PATHS: u16 = 100;

/// 端口号下界（`adminPort`/`proxyPort`/`tunnelPort`/`targetPort` 共用）：`1`。
pub const PORT_MIN: u16 = 1;
/// 端口号上界：`65535`。
pub const PORT_MAX: u16 = 65535;
/// `adminPort` 下界。
pub const ADMIN_PORT_MIN: u16 = PORT_MIN;
/// `adminPort` 上界。
pub const ADMIN_PORT_MAX: u16 = PORT_MAX;
/// `sessionTtlSeconds` 下界：`10`。
pub const SESSION_TTL_SECONDS_MIN: u32 = 10;
/// `sessionTtlSeconds` 上界：`604800`（7 天）。
pub const SESSION_TTL_SECONDS_MAX: u32 = 604_800;
/// `logRetentionDays` 下界：`1`。
pub const LOG_RETENTION_DAYS_MIN: u16 = 1;
/// `logRetentionDays` 上界：`365`。
pub const LOG_RETENTION_DAYS_MAX: u16 = 365;
/// `auditRetentionDays` 下界：`1`。
pub const AUDIT_RETENTION_DAYS_MIN: u16 = 1;
/// `auditRetentionDays` 上界：`3650`。
pub const AUDIT_RETENTION_DAYS_MAX: u16 = 3650;
/// `metricsIntervalSeconds` 下界：`1`。
pub const METRICS_INTERVAL_SECONDS_MIN: u16 = 1;
/// `metricsIntervalSeconds` 上界：`3600`。
pub const METRICS_INTERVAL_SECONDS_MAX: u16 = 3600;
/// `metricsRetentionDays` 下界：`1`。
pub const METRICS_RETENTION_DAYS_MIN: u16 = 1;
/// `metricsRetentionDays` 上界：`365`。
pub const METRICS_RETENTION_DAYS_MAX: u16 = 365;
/// `metricsMaxIps` 下界：`1`。
pub const METRICS_MAX_IPS_MIN: u32 = 1;
/// `metricsMaxIps` 上界：`1000000`。
pub const METRICS_MAX_IPS_MAX: u32 = 1_000_000;
/// `metricsMaxPaths` 下界：`1`。
pub const METRICS_MAX_PATHS_MIN: u32 = 1;
/// `metricsMaxPaths` 上界：`1000000`。
pub const METRICS_MAX_PATHS_MAX: u32 = 1_000_000;
/// `metricsStoreTopIps` 下界：`1`。
pub const METRICS_STORE_TOP_IPS_MIN: u16 = 1;
/// `metricsStoreTopIps` 上界：`10000`。
pub const METRICS_STORE_TOP_IPS_MAX: u16 = 10_000;
/// `metricsStoreTopPaths` 下界：`1`。
pub const METRICS_STORE_TOP_PATHS_MIN: u16 = 1;
/// `metricsStoreTopPaths` 上界：`10000`。
pub const METRICS_STORE_TOP_PATHS_MAX: u16 = 10_000;
/// `tlsCertFile` / `tlsKeyFile` 路径字符串允许的最大字符数：`1024`。
pub const TLS_FILE_PATH_MAX_CHARS: usize = 1024;

/// 实例配置默认 `targetScheme`：`http`。
pub const DEFAULT_TARGET_SCHEME: TargetScheme = TargetScheme::Http;
/// 实例配置默认 `compressionLevel`：`12`。
pub const DEFAULT_COMPRESSION_LEVEL: u8 = 12;
/// 实例配置默认 `maxRequestBodyBytes`：`67108864`（64 MiB）。
pub const DEFAULT_MAX_REQUEST_BODY_BYTES: u64 = 67_108_864;
/// 实例配置默认 `maxConcurrentRequests`：`1024`。
pub const DEFAULT_MAX_CONCURRENT_REQUESTS: u32 = 1024;
/// 实例配置默认 `heartbeatIntervalSeconds`：`30`。
pub const DEFAULT_HEARTBEAT_INTERVAL_SECONDS: u16 = 30;
/// 实例配置默认 `targetConnectTimeoutMs`：`10000`。
pub const DEFAULT_TARGET_CONNECT_TIMEOUT_MS: u32 = 10_000;
/// 实例配置默认 `targetResponseHeaderTimeoutMs`：`60000`。
pub const DEFAULT_TARGET_RESPONSE_HEADER_TIMEOUT_MS: u32 = 60_000;
/// 实例配置默认 `targetTlsInsecure`：`false`。
pub const DEFAULT_TARGET_TLS_INSECURE: bool = false;
/// 实例 `desiredState` 默认（创建时）：`stopped`。
pub const DEFAULT_DESIRED_STATE: DesiredState = DesiredState::Stopped;

/// 实例名称（trim 后）最小字符数：`1`。
pub const NAME_MIN_CHARS: usize = 1;
/// 实例名称（trim 后）最大字符数：`64`。
pub const NAME_MAX_CHARS: usize = 64;
/// 实例 `tunnelToken` 显式值最小长度：`16` 个字符。
pub const TUNNEL_TOKEN_MIN_LEN: usize = 16;
/// 实例 `tunnelToken` 显式值最大长度：`128` 个字符。
pub const TUNNEL_TOKEN_MAX_LEN: usize = 128;
/// 服务端自动生成的 `tunnelToken` 长度：`43` 个 base64url 字符（32 随机字节，无填充）。
pub const TUNNEL_TOKEN_GENERATED_LEN: usize = 43;
/// `compressionLevel` 下界：`1`。
pub const COMPRESSION_LEVEL_MIN: u8 = 1;
/// `compressionLevel` 上界：`22`。
pub const COMPRESSION_LEVEL_MAX: u8 = 22;
/// `maxRequestBodyBytes` 下界：`1024`（1 KiB）。
pub const MAX_REQUEST_BODY_BYTES_MIN: u64 = 1024;
/// `maxRequestBodyBytes` 上界：`1073741824`（1 GiB）。
pub const MAX_REQUEST_BODY_BYTES_MAX: u64 = 1_073_741_824;
/// `maxConcurrentRequests` 下界：`1`。
pub const MAX_CONCURRENT_REQUESTS_MIN: u32 = 1;
/// `maxConcurrentRequests` 上界：`65536`。
pub const MAX_CONCURRENT_REQUESTS_MAX: u32 = 65_536;
/// `heartbeatIntervalSeconds` 下界：`1`。
pub const HEARTBEAT_INTERVAL_SECONDS_MIN: u16 = 1;
/// `heartbeatIntervalSeconds` 上界：`3600`。
pub const HEARTBEAT_INTERVAL_SECONDS_MAX: u16 = 3600;
/// `targetConnectTimeoutMs` 下界：`100`。
pub const TARGET_CONNECT_TIMEOUT_MS_MIN: u32 = 100;
/// `targetConnectTimeoutMs` 上界：`600000`。
pub const TARGET_CONNECT_TIMEOUT_MS_MAX: u32 = 600_000;
/// `targetResponseHeaderTimeoutMs` 下界：`100`。
pub const TARGET_RESPONSE_HEADER_TIMEOUT_MS_MIN: u32 = 100;
/// `targetResponseHeaderTimeoutMs` 上界：`3600000`。
pub const TARGET_RESPONSE_HEADER_TIMEOUT_MS_MAX: u32 = 3_600_000;

/// 服务端配置 15 个可写字段的规范 JSON 名（顺序即 `GET /api/config` 的 `values`/`effective`/`applyMode`
/// 顺序与 `server.json` 写盘顺序）。
pub const SERVER_WRITABLE_FIELDS: [&str; 15] = [
    "adminBind",
    "adminPort",
    "tlsCertFile",
    "tlsKeyFile",
    "sessionTtlSeconds",
    "logLevel",
    "logRetentionDays",
    "auditRetentionDays",
    "metricsEnabled",
    "metricsIntervalSeconds",
    "metricsRetentionDays",
    "metricsMaxIps",
    "metricsMaxPaths",
    "metricsStoreTopIps",
    "metricsStoreTopPaths",
];
/// 重启生效字段（按契约顺序）：`adminBind`、`adminPort`、`tlsCertFile`、`tlsKeyFile`。
pub const SERVER_RESTART_FIELDS: [&str; 4] =
    ["adminBind", "adminPort", "tlsCertFile", "tlsKeyFile"];
/// 热生效字段（按契约顺序）：其余 11 个可写字段。
pub const SERVER_HOT_FIELDS: [&str; 11] = [
    "sessionTtlSeconds",
    "logLevel",
    "logRetentionDays",
    "auditRetentionDays",
    "metricsEnabled",
    "metricsIntervalSeconds",
    "metricsRetentionDays",
    "metricsMaxIps",
    "metricsMaxPaths",
    "metricsStoreTopIps",
    "metricsStoreTopPaths",
];
/// 只读部署/版本字段：`dataDir`、`staticDir`、`metricsDbPath`、`version`。
pub const SERVER_READONLY_FIELDS: [&str; 4] = ["dataDir", "staticDir", "metricsDbPath", "version"];
/// `GET /api/config` 中只读的视图/元信息键（不得出现在 `PATCH /api/config` 请求体中）。
pub const SERVER_VIEW_FIELDS: [&str; 4] = ["effective", "pendingRestart", "applyMode", "readOnly"];

/// 实例配置字段的规范 JSON 名（16 个可配置字段，顺序与 `Instance` 响应一致）。
pub const INSTANCE_CONFIG_FIELDS: [&str; 16] = [
    "name",
    "proxyPort",
    "tunnelPort",
    "targetScheme",
    "targetHost",
    "targetPort",
    "ipWhitelist",
    "tunnelIpWhitelist",
    "compressionLevel",
    "tunnelToken",
    "maxRequestBodyBytes",
    "maxConcurrentRequests",
    "heartbeatIntervalSeconds",
    "targetConnectTimeoutMs",
    "targetResponseHeaderTimeoutMs",
    "targetTlsInsecure",
];
/// `POST /api/instances` 的必填字段。
pub const INSTANCE_REQUIRED_FIELDS: [&str; 5] = [
    "name",
    "proxyPort",
    "tunnelPort",
    "targetHost",
    "targetPort",
];
/// 实例创建/更新请求体中禁止出现的只读/运行时字段（`status` 子字段 `connectedClients` 亦不得出现在顶层）。
pub const INSTANCE_READONLY_FIELDS: [&str; 4] =
    ["id", "status", "desiredState", "connectedClients"];
/// 运行中（running）不可修改的实例结构字段。
pub const INSTANCE_STRUCTURAL_FIELDS: [&str; 5] = [
    "proxyPort",
    "tunnelPort",
    "targetScheme",
    "targetHost",
    "targetPort",
];

/// `logLevel` 枚举（JSON 精确小写：`trace`/`debug`/`info`/`warn`/`error`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// `trace`：最详细日志。
    Trace,
    /// `debug`：调试日志。
    Debug,
    /// `info`（默认）：常规运行日志。
    #[default]
    Info,
    /// `warn`：告警及以上。
    Warn,
    /// `error`：仅错误。
    Error,
}

impl LogLevel {
    /// 全部合法级别（由低到高：`trace < debug < info < warn < error`）。
    pub const ALL: [LogLevel; 5] = [
        LogLevel::Trace,
        LogLevel::Debug,
        LogLevel::Info,
        LogLevel::Warn,
        LogLevel::Error,
    ];

    /// 返回 JSON 中的小写名称。
    pub const fn as_str(self) -> &'static str {
        match self {
            LogLevel::Trace => "trace",
            LogLevel::Debug => "debug",
            LogLevel::Info => "info",
            LogLevel::Warn => "warn",
            LogLevel::Error => "error",
        }
    }
}

impl fmt::Display for LogLevel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LogLevel {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "trace" => Ok(LogLevel::Trace),
            "debug" => Ok(LogLevel::Debug),
            "info" => Ok(LogLevel::Info),
            "warn" => Ok(LogLevel::Warn),
            "error" => Ok(LogLevel::Error),
            _ => Err("必须是 trace、debug、info、warn、error 之一".to_owned()),
        }
    }
}

/// 目标协议枚举（JSON 精确小写：`http`/`https`）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TargetScheme {
    /// 明文 HTTP 目标。
    #[default]
    Http,
    /// HTTPS 目标（证书校验由 `targetTlsInsecure` 控制）。
    Https,
}

impl TargetScheme {
    /// 返回 JSON 中的小写名称（`http` / `https`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            TargetScheme::Http => "http",
            TargetScheme::Https => "https",
        }
    }

    /// 该协议的默认端口：`http` → 80，`https` → 443（`Host` 头在默认端口时省略端口）。
    pub const fn default_port(self) -> u16 {
        match self {
            TargetScheme::Http => 80,
            TargetScheme::Https => 443,
        }
    }
}

impl fmt::Display for TargetScheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for TargetScheme {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "http" => Ok(TargetScheme::Http),
            "https" => Ok(TargetScheme::Https),
            _ => Err("必须是 http 或 https 之一".to_owned()),
        }
    }
}

/// 实例期望状态（持久化于 `instances.json`，由 start/stop 驱动，PATCH 不可直接写）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DesiredState {
    /// 期望停止（默认）。
    #[default]
    Stopped,
    /// 期望运行。
    Running,
}

impl DesiredState {
    /// 返回 JSON 中的小写名称（`stopped` / `running`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            DesiredState::Stopped => "stopped",
            DesiredState::Running => "running",
        }
    }
}

impl fmt::Display for DesiredState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// 实例运行状态（`status.state`）；`stopped`/`running` 为稳定态，`starting`/`stopping` 为过渡态。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceState {
    /// 已停止（两个监听端口均关闭；稳定态）。
    Stopped,
    /// 运行中（监听已就绪；稳定态）。
    Running,
    /// 启动中（过渡态）。
    Starting,
    /// 停止中（过渡态）。
    Stopping,
}

impl InstanceState {
    /// 返回 JSON 中的小写名称。
    pub const fn as_str(self) -> &'static str {
        match self {
            InstanceState::Stopped => "stopped",
            InstanceState::Running => "running",
            InstanceState::Starting => "starting",
            InstanceState::Stopping => "stopping",
        }
    }

    /// 是否为稳定态（`stopped` 或 `running`）。
    pub const fn is_stable(self) -> bool {
        matches!(self, InstanceState::Stopped | InstanceState::Running)
    }
}

impl fmt::Display for InstanceState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

// ---------------------------------------------------------------------------
// 服务端配置
// ---------------------------------------------------------------------------

/// 服务端配置 `server.json`：15 个可写字段（camelCase，平铺）。
///
/// `Default` 精确等于 `docs/config.md` §3.1 的全默认示例。反序列化缺失字段时取对应默认值
/// （旧文件补全，R-96/R-98），未知字段按 serde 默认行为忽略（前向兼容）；但整数/布尔/枚举的
/// JSON 类型仍是严格校验的。范围与成对约束需另行调用 [`ServerConfig::validate`] /
/// [`validate_server_config`]（`PATCH` 请使用 [`parse_server_patch_json`] + [`validate_server_patch`]）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServerConfig {
    /// 管理入口绑定地址：IPv4/IPv6 字面量（默认 `0.0.0.0`；`::` 为 IPv6 通配）。重启生效。
    pub admin_bind: String,
    /// 管理入口端口（1–65535，默认 `9443`）；不得与任何已持久化实例端口冲突。重启生效。
    pub admin_port: u16,
    /// 自定义 TLS 证书 PEM 路径（相对 `dataDir` 或绝对），与 `tls_key_file` 必须成对；`None` 表示自签。
    pub tls_cert_file: Option<String>,
    /// 自定义 TLS 私钥 PEM 路径，与 `tls_cert_file` 必须成对；`None` 表示自签。
    pub tls_key_file: Option<String>,
    /// 会话有效期秒数（10–604800，默认 `43200`）；热生效，仅新签发会话。
    pub session_ttl_seconds: u32,
    /// 日志最低级别（默认 `info`）；热生效。
    pub log_level: LogLevel,
    /// 日志保留天数（1–365，默认 `7`）；热生效。
    pub log_retention_days: u16,
    /// 审计保留天数（1–3650，默认 `90`）；热生效。
    pub audit_retention_days: u16,
    /// 是否启用指标采集与落库（默认 `true`）；热生效 ≤2s。
    pub metrics_enabled: bool,
    /// 指标汇总周期秒数（1–3600，默认 `10`）；热生效 ≤2s。
    pub metrics_interval_seconds: u16,
    /// 指标历史保留天数（1–365，默认 `7`）；热生效。
    pub metrics_retention_days: u16,
    /// 每周期内存中不同 IP 键上限（1–1000000，默认 `10000`）；热生效。
    pub metrics_max_ips: u32,
    /// 每周期内存中不同路径键上限（1–1000000，默认 `1000`）；热生效。
    pub metrics_max_paths: u32,
    /// 每周期返回的 Top IP 普通行上限（1–10000，默认 `100`）；热生效。
    pub metrics_store_top_ips: u16,
    /// 每周期返回的 Top 路径普通行上限（1–10000，默认 `100`）；热生效。
    pub metrics_store_top_paths: u16,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            admin_bind: DEFAULT_ADMIN_BIND.to_owned(),
            admin_port: DEFAULT_ADMIN_PORT,
            tls_cert_file: None,
            tls_key_file: None,
            session_ttl_seconds: DEFAULT_SESSION_TTL_SECONDS,
            log_level: DEFAULT_LOG_LEVEL,
            log_retention_days: DEFAULT_LOG_RETENTION_DAYS,
            audit_retention_days: DEFAULT_AUDIT_RETENTION_DAYS,
            metrics_enabled: DEFAULT_METRICS_ENABLED,
            metrics_interval_seconds: DEFAULT_METRICS_INTERVAL_SECONDS,
            metrics_retention_days: DEFAULT_METRICS_RETENTION_DAYS,
            metrics_max_ips: DEFAULT_METRICS_MAX_IPS,
            metrics_max_paths: DEFAULT_METRICS_MAX_PATHS,
            metrics_store_top_ips: DEFAULT_METRICS_STORE_TOP_IPS,
            metrics_store_top_paths: DEFAULT_METRICS_STORE_TOP_PATHS,
        }
    }
}

impl ServerConfig {
    /// 校验当前配置的字段范围、`adminBind` 字面量与 TLS 成对性（422；不含文件读取与端口冲突）。
    pub fn validate(&self) -> Result<(), ApiError> {
        validate_server_config(self)
    }
}

/// `PATCH /api/config` 的类型化补丁：15 个可写字段各一个 `Option`，`None` 表示未提交。
///
/// TLS 两个字段使用 `Option<Option<String>>`：`None` = 未提交；`Some(None)` = 显式提交 `null`
/// （清空为自动自签）；`Some(Some(path))` = 设置为该路径。序列化时未提交字段省略，`Some(None)`
/// 输出 `null`；反序列化（`deny_unknown_fields`）对非 TLS 字段拒绝 `null`，并对未知/只读键报错。
/// TLS 字段必须在同一 PATCH 中成对提交（同时出现或同时不出现）且合并后的最终状态同为 null 或同为
/// 非 null（`api-contract.md` §4.5「只给一个或最终不成对 → 422」；QA TC-F07 亦验证单独提交
/// `tlsCertFile: null` 被拒绝）；成对性由 [`validate_server_patch`] 校验。
/// 注意：typed 反序列化在第一个类型错误处失败；HTTP 层需要一次性收集所有字段错误时应使用
/// [`parse_server_patch_json`]（等价严格解析并返回 `details[]`）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ServerConfigPatch {
    /// 新 `adminBind`（未提交为 `None`）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub admin_bind: Option<String>,
    /// 新 `adminPort`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub admin_port: Option<u16>,
    /// 新 `tlsCertFile`：`Some(None)` 显式清空为 `null`，`Some(Some(path))` 设置路径。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub tls_cert_file: Option<Option<String>>,
    /// 新 `tlsKeyFile`：语义同 `tls_cert_file`；必须与 `tls_cert_file` 在同一 PATCH 中成对提交，且最终状态同为 null 或同为非 null。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_double_option"
    )]
    pub tls_key_file: Option<Option<String>>,
    /// 新 `sessionTtlSeconds`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub session_ttl_seconds: Option<u32>,
    /// 新 `logLevel`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub log_level: Option<LogLevel>,
    /// 新 `logRetentionDays`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub log_retention_days: Option<u16>,
    /// 新 `auditRetentionDays`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub audit_retention_days: Option<u16>,
    /// 新 `metricsEnabled`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_enabled: Option<bool>,
    /// 新 `metricsIntervalSeconds`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_interval_seconds: Option<u16>,
    /// 新 `metricsRetentionDays`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_retention_days: Option<u16>,
    /// 新 `metricsMaxIps`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_max_ips: Option<u32>,
    /// 新 `metricsMaxPaths`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_max_paths: Option<u32>,
    /// 新 `metricsStoreTopIps`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_store_top_ips: Option<u16>,
    /// 新 `metricsStoreTopPaths`。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub metrics_store_top_paths: Option<u16>,
}

impl ServerConfigPatch {
    /// 是否没有提交任何字段（空补丁 `{}` 为无操作）。
    pub fn is_empty(&self) -> bool {
        self.admin_bind.is_none()
            && self.admin_port.is_none()
            && self.tls_cert_file.is_none()
            && self.tls_key_file.is_none()
            && self.session_ttl_seconds.is_none()
            && self.log_level.is_none()
            && self.log_retention_days.is_none()
            && self.audit_retention_days.is_none()
            && self.metrics_enabled.is_none()
            && self.metrics_interval_seconds.is_none()
            && self.metrics_retention_days.is_none()
            && self.metrics_max_ips.is_none()
            && self.metrics_max_paths.is_none()
            && self.metrics_store_top_ips.is_none()
            && self.metrics_store_top_paths.is_none()
    }
}

/// 校验完整服务端配置（字段范围、`adminBind` 字面量、TLS 路径字符串与成对性）；只读/部署字段不在
/// 本结构内。成功返回 `Ok(())`；失败返回 422 `VALIDATION_FAILED`、消息「配置校验失败」并汇总全部
/// 字段错误。证书文件的可读性与证书/私钥配对由 `httpx-tls` 在 server 层校验。
pub fn validate_server_config(config: &ServerConfig) -> Result<(), ApiError> {
    let details = collect_server_config_errors(config);
    if details.is_empty() {
        Ok(())
    } else {
        Err(ApiError::validation("配置校验失败", details))
    }
}

/// 纯函数合并：按补丁字段覆盖当前配置并返回新配置；不修改 `current`，不做校验（调用方应先调用
/// [`validate_server_patch`]）。
pub fn apply_server_patch(current: &ServerConfig, patch: &ServerConfigPatch) -> ServerConfig {
    let mut next = current.clone();
    if let Some(value) = &patch.admin_bind {
        next.admin_bind = value.clone();
    }
    if let Some(value) = patch.admin_port {
        next.admin_port = value;
    }
    if let Some(value) = &patch.tls_cert_file {
        next.tls_cert_file = value.clone();
    }
    if let Some(value) = &patch.tls_key_file {
        next.tls_key_file = value.clone();
    }
    if let Some(value) = patch.session_ttl_seconds {
        next.session_ttl_seconds = value;
    }
    if let Some(value) = patch.log_level {
        next.log_level = value;
    }
    if let Some(value) = patch.log_retention_days {
        next.log_retention_days = value;
    }
    if let Some(value) = patch.audit_retention_days {
        next.audit_retention_days = value;
    }
    if let Some(value) = patch.metrics_enabled {
        next.metrics_enabled = value;
    }
    if let Some(value) = patch.metrics_interval_seconds {
        next.metrics_interval_seconds = value;
    }
    if let Some(value) = patch.metrics_retention_days {
        next.metrics_retention_days = value;
    }
    if let Some(value) = patch.metrics_max_ips {
        next.metrics_max_ips = value;
    }
    if let Some(value) = patch.metrics_max_paths {
        next.metrics_max_paths = value;
    }
    if let Some(value) = patch.metrics_store_top_ips {
        next.metrics_store_top_ips = value;
    }
    if let Some(value) = patch.metrics_store_top_paths {
        next.metrics_store_top_paths = value;
    }
    next
}

/// 校验 `PATCH /api/config` 的类型化补丁与最终状态（纯函数，不落盘）。
///
/// 校验项与顺序：
/// 1. 合并后的最终配置逐字段校验（范围、`adminBind`、TLS 路径字符串，收集全部错误）并检查 TLS
///    成对性：补丁必须同时提交 `tlsCertFile` 与 `tlsKeyFile`（同一 PATCH 中同时出现或同时不出现），
///    且 `current + patch` 的最终状态必须 `(tlsCertFile == null) == (tlsKeyFile == null)`。任一不满足
///    → 422 并指向这两个字段（`api-contract.md` §4.5「只给一个或最终不成对 → 422」；QA TC-F07 验证
///    默认自签状态下单独提交 `tlsCertFile: null` 亦被拒绝）。仅当补丁同时提交两个字段时才可能轮换
///    证书/私钥或成对清空；
/// 2. 若提交了 `adminPort` 且新值不同于当前 `values.adminPort`，新值不得出现在 `instance_ports`
///    （调用方传入所有已持久化实例的 `proxyPort`/`tunnelPort`，以及必要的去重列表）中，否则返回
///    409 `PORT_CONFLICT`（`details[].field="adminPort"`）。`adminPort` 与 `effective.adminPort`
///    的 CLI 覆盖冲突由 server 启动/绑定流程处理。
///
/// 证书文件存在性/可读性/PEM 配对在 server 层调用 `httpx-tls` 校验，不属于本纯函数职责。
pub fn validate_server_patch(
    current: &ServerConfig,
    patch: &ServerConfigPatch,
    instance_ports: &[u16],
) -> Result<(), ApiError> {
    let candidate = apply_server_patch(current, patch);
    let mut details = collect_server_config_errors(&candidate);
    if patch.tls_cert_file.is_some() != patch.tls_key_file.is_some() {
        push_unique_detail(&mut details, "tlsCertFile", TLS_PAIR_SUBMIT_MESSAGE);
        push_unique_detail(&mut details, "tlsKeyFile", TLS_PAIR_SUBMIT_MESSAGE);
    }
    if !details.is_empty() {
        return Err(ApiError::validation("配置校验失败", details));
    }
    if let Some(new_port) = patch.admin_port {
        if new_port != current.admin_port && instance_ports.contains(&new_port) {
            return Err(ApiError::port_conflict(vec![FieldError::new(
                "adminPort",
                format!("端口 {new_port} 已被已配置实例占用"),
            )]));
        }
    }
    Ok(())
}

/// 严格解析 `PATCH /api/config` 的原始 JSON（`serde_json::Value`）为 [`ServerConfigPatch`]。
///
/// 与 typed 反序列化相比，本函数按字段独立校验并**一次收集全部错误**（`details[]`）：
/// - 非 JSON 对象 → 400 `BAD_REQUEST`；
/// - 未知键、只读/视图键（`dataDir`/`staticDir`/`metricsDbPath`/`version`/`effective`/
///   `pendingRestart`/`applyMode`/`readOnly`）→ 422，`field` 为该键名；
/// - 整数字段只接受 JSON 整数（`"10"`、`10.5`、`true`、`null` 均为 422「必须是整数」），越界为
///   422「必须在 min–max 之间」；布尔只接受 JSON bool；枚举必须精确小写；`adminBind` 必须是
///   IPv4/IPv6 字面量；TLS 字段接受 `null`（清空）或非空且 ≤1024 字符的字符串。
///
/// 本函数只做字段级解析/校验；TLS 成对性、与当前配置合并后的检查以及 `adminPort` 端口冲突由
/// [`validate_server_patch`] 负责。
pub fn parse_server_patch_json(value: &Value) -> Result<ServerConfigPatch, ApiError> {
    let Some(object) = value.as_object() else {
        return Err(ApiError::bad_request("请求体必须是 JSON 对象"));
    };
    let mut patch = ServerConfigPatch::default();
    let mut details = Vec::new();

    // 保持单函数穷尽 match：每个臂与 config.md §3.2 的 15 个可写字段一一对应，并在同一处收集全部
    // 字段错误；拆成多个解析函数反而会分散字段表、增加严格类型规则漂移的风险。
    for (key, raw) in object {
        let field = key.as_str();
        match field {
            "adminBind" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_admin_bind_value(text, &mut details);
                    patch.admin_bind = Some(text.to_owned());
                }
            }
            "adminPort" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(ADMIN_PORT_MIN),
                    u64::from(ADMIN_PORT_MAX),
                    &mut details,
                ) {
                    patch.admin_port = Some(parsed as u16);
                }
            }
            "tlsCertFile" => {
                patch.tls_cert_file = parse_nullable_tls_path(field, raw, &mut details);
            }
            "tlsKeyFile" => {
                patch.tls_key_file = parse_nullable_tls_path(field, raw, &mut details);
            }
            "sessionTtlSeconds" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(SESSION_TTL_SECONDS_MIN),
                    u64::from(SESSION_TTL_SECONDS_MAX),
                    &mut details,
                ) {
                    patch.session_ttl_seconds = Some(parsed as u32);
                }
            }
            "logLevel" => {
                if let Some(level) = parse_log_level_value(raw, &mut details) {
                    patch.log_level = Some(level);
                }
            }
            "logRetentionDays" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(LOG_RETENTION_DAYS_MIN),
                    u64::from(LOG_RETENTION_DAYS_MAX),
                    &mut details,
                ) {
                    patch.log_retention_days = Some(parsed as u16);
                }
            }
            "auditRetentionDays" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(AUDIT_RETENTION_DAYS_MIN),
                    u64::from(AUDIT_RETENTION_DAYS_MAX),
                    &mut details,
                ) {
                    patch.audit_retention_days = Some(parsed as u16);
                }
            }
            "metricsEnabled" => {
                if let Some(enabled) = expect_bool(field, raw, &mut details) {
                    patch.metrics_enabled = Some(enabled);
                }
            }
            "metricsIntervalSeconds" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(METRICS_INTERVAL_SECONDS_MIN),
                    u64::from(METRICS_INTERVAL_SECONDS_MAX),
                    &mut details,
                ) {
                    patch.metrics_interval_seconds = Some(parsed as u16);
                }
            }
            "metricsRetentionDays" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(METRICS_RETENTION_DAYS_MIN),
                    u64::from(METRICS_RETENTION_DAYS_MAX),
                    &mut details,
                ) {
                    patch.metrics_retention_days = Some(parsed as u16);
                }
            }
            "metricsMaxIps" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(METRICS_MAX_IPS_MIN),
                    u64::from(METRICS_MAX_IPS_MAX),
                    &mut details,
                ) {
                    patch.metrics_max_ips = Some(parsed as u32);
                }
            }
            "metricsMaxPaths" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(METRICS_MAX_PATHS_MIN),
                    u64::from(METRICS_MAX_PATHS_MAX),
                    &mut details,
                ) {
                    patch.metrics_max_paths = Some(parsed as u32);
                }
            }
            "metricsStoreTopIps" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(METRICS_STORE_TOP_IPS_MIN),
                    u64::from(METRICS_STORE_TOP_IPS_MAX),
                    &mut details,
                ) {
                    patch.metrics_store_top_ips = Some(parsed as u16);
                }
            }
            "metricsStoreTopPaths" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(METRICS_STORE_TOP_PATHS_MIN),
                    u64::from(METRICS_STORE_TOP_PATHS_MAX),
                    &mut details,
                ) {
                    patch.metrics_store_top_paths = Some(parsed as u16);
                }
            }
            other => {
                let is_readonly =
                    SERVER_READONLY_FIELDS.contains(&other) || SERVER_VIEW_FIELDS.contains(&other);
                let message = if is_readonly {
                    "该字段为只读/视图字段，不可在 PATCH /api/config 中提交"
                } else {
                    "未知字段，不可在 PATCH /api/config 中提交"
                };
                details.push(FieldError::new(other, message));
            }
        }
    }

    if details.is_empty() {
        Ok(patch)
    } else {
        Err(ApiError::validation("配置校验失败", details))
    }
}

// ---------------------------------------------------------------------------
// 实例配置：请求 DTO、持久化模型与视图
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Debug 脱敏辅助（tunnelToken 属秘密，不得出现在日志/错误上下文/panic 输出）
// ---------------------------------------------------------------------------

/// 私有 `Debug` 包装：固定输出 `"***"`，不读取/不显示被包装令牌的任何字符、前缀或长度。
struct RedactedToken;

impl fmt::Debug for RedactedToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("\"***\"")
    }
}

/// 私有可选令牌 `Debug` 包装：`None` 输出 `None`，`Some` 输出 `Some("***")`（不泄露存在之外的
/// 任何信息，也不输出长度）。参数仅为是否存在令牌的布尔值，包装本身不持有令牌内容。
struct RedactedOptionalToken(bool);

impl fmt::Debug for RedactedOptionalToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0 {
            formatter.write_str("Some(\"***\")")
        } else {
            formatter.write_str("None")
        }
    }
}

/// `POST /api/instances` 请求体（创建实例）。
///
/// 必填：`name`、`proxy_port`、`tunnel_port`、`target_host`、`target_port`；可选字段缺省取
/// `docs/config.md` §4.2 默认值；`tunnel_token` 缺省为 `None`（由服务端生成 43 字符 base64url
/// 令牌）。未知/只读字段由 `#[serde(deny_unknown_fields)]` 拒绝；HTTP 层推荐使用
/// [`parse_instance_create_json`] 以获得精确到字段的 422 明细。缺省值：`targetScheme=http`、
/// `ipWhitelist=[]`、`compressionLevel=12`、`maxRequestBodyBytes=67108864`、
/// `maxConcurrentRequests=1024`、`heartbeatIntervalSeconds=30`、`targetConnectTimeoutMs=10000`、
/// `targetResponseHeaderTimeoutMs=60000`、`targetTlsInsecure=false`。
///
/// `Debug` 为手写脱敏实现：`tunnel_token` 只输出 `Some("***")` 或 `None`（不含明文/前缀/长度），
/// 其余字段正常显示；可安全用于 `{:?}`/`{:#?}` 日志与错误上下文。相等比较、序列化与校验仍使用
/// 真实令牌值。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstanceCreate {
    /// 实例名称：trim 后 1–64 个字符，不允许控制字符；唯一性按 trim + ASCII 小写比较
    /// （仅 ASCII A–Z 折叠，非 ASCII 字符按原字符比较）。
    pub name: String,
    /// 代理入口端口（1–65535，结构字段）；必须与 `tunnel_port` 不同。
    pub proxy_port: u16,
    /// 隧道端口（1–65535，结构字段）；必须与 `proxy_port` 不同。
    pub tunnel_port: u16,
    /// 目标协议，缺省 `http`（结构字段）。
    #[serde(default = "default_target_scheme")]
    pub target_scheme: TargetScheme,
    /// 目标主机（1–253 字符；主机名/IPv4/不带方括号的 IPv6；结构字段）。
    pub target_host: String,
    /// 目标端口（1–65535，结构字段）。
    pub target_port: u16,
    /// IP/CIDR 白名单原始条目（代理入口来源）；缺省 `[]`。保存时按 [`parse_whitelist`] 规范化。
    #[serde(default)]
    pub ip_whitelist: Vec<String>,
    /// 隧道客户端来源 IP/CIDR 白名单原始条目；缺省 `[]`。保存时按 [`parse_whitelist`] 规范化。
    #[serde(default)]
    pub tunnel_ip_whitelist: Vec<String>,
    /// zstd 压缩级别（1–22，缺省 `12`）。
    #[serde(default = "default_compression_level")]
    pub compression_level: u8,
    /// 显式隧道令牌（16–128 字符，仅 `[A-Za-z0-9_-]`）；`None` 表示由服务端生成。属秘密：
    /// `Debug` 脱敏为 `Some("***")`/`None`；序列化/相等比较仍使用真实值。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub tunnel_token: Option<String>,
    /// 请求体大小上限字节数（1024–1073741824，缺省 `67108864`）。
    #[serde(default = "default_max_request_body_bytes")]
    pub max_request_body_bytes: u64,
    /// 并发在途请求上限（1–65536，缺省 `1024`）。
    #[serde(default = "default_max_concurrent_requests")]
    pub max_concurrent_requests: u32,
    /// 隧道心跳间隔秒数（1–3600，缺省 `30`）。
    #[serde(default = "default_heartbeat_interval_seconds")]
    pub heartbeat_interval_seconds: u16,
    /// 目标连接超时毫秒数（100–600000，缺省 `10000`）。
    #[serde(default = "default_target_connect_timeout_ms")]
    pub target_connect_timeout_ms: u32,
    /// 目标响应头超时毫秒数（100–3600000，缺省 `60000`）。
    #[serde(default = "default_target_response_header_timeout_ms")]
    pub target_response_header_timeout_ms: u32,
    /// 是否跳过目标 HTTPS 证书校验（缺省 `false`）。
    #[serde(default = "default_target_tls_insecure")]
    pub target_tls_insecure: bool,
}

impl fmt::Debug for InstanceCreate {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InstanceCreate")
            .field("name", &self.name)
            .field("proxy_port", &self.proxy_port)
            .field("tunnel_port", &self.tunnel_port)
            .field("target_scheme", &self.target_scheme)
            .field("target_host", &self.target_host)
            .field("target_port", &self.target_port)
            .field("ip_whitelist", &self.ip_whitelist)
            .field("tunnel_ip_whitelist", &self.tunnel_ip_whitelist)
            .field("compression_level", &self.compression_level)
            .field(
                "tunnel_token",
                &RedactedOptionalToken(self.tunnel_token.is_some()),
            )
            .field("max_request_body_bytes", &self.max_request_body_bytes)
            .field("max_concurrent_requests", &self.max_concurrent_requests)
            .field(
                "heartbeat_interval_seconds",
                &self.heartbeat_interval_seconds,
            )
            .field("target_connect_timeout_ms", &self.target_connect_timeout_ms)
            .field(
                "target_response_header_timeout_ms",
                &self.target_response_header_timeout_ms,
            )
            .field("target_tls_insecure", &self.target_tls_insecure)
            .finish()
    }
}

/// `PATCH /api/instances/{id}` 请求体：所有可配置字段均为可选，`None` 表示未提交。
///
/// 非 `Option` 零值/空串仍按各字段规则校验（例如 `name: ""` 为 422）；未知/只读字段由
/// `#[serde(deny_unknown_fields)]` 拒绝。HTTP 层推荐使用 [`parse_instance_patch_json`] 获取逐字段
/// 422 明细。结构字段（`proxyPort`/`tunnelPort`/`targetScheme`/`targetHost`/`targetPort`）在
/// running 时提交与当前不同的值由 [`validate_instance_patch_conflicts`] 以 409 `INSTANCE_RUNNING`
/// 拒绝；提交相同值视为未修改。
///
/// `Debug` 为手写脱敏实现：`tunnel_token` 只输出 `Some("***")` 或 `None`（不含明文/前缀/长度），
/// 其余字段正常显示；可安全用于 `{:?}`/`{:#?}` 日志与错误上下文。相等比较与序列化仍使用真实令牌值。
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstancePatch {
    /// 新名称。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub name: Option<String>,
    /// 新代理入口端口（结构字段）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub proxy_port: Option<u16>,
    /// 新隧道端口（结构字段）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub tunnel_port: Option<u16>,
    /// 新目标协议（结构字段）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub target_scheme: Option<TargetScheme>,
    /// 新目标主机（结构字段）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub target_host: Option<String>,
    /// 新目标端口（结构字段）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub target_port: Option<u16>,
    /// 新代理入口白名单原始条目（保存时规范化）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub ip_whitelist: Option<Vec<String>>,
    /// 新隧道客户端来源白名单原始条目（保存时规范化）。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub tunnel_ip_whitelist: Option<Vec<String>>,
    /// 新压缩级别。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub compression_level: Option<u8>,
    /// 新隧道令牌（显式值 16–128 字符；变更后旧令牌立即失效并断开旧隧道）。属秘密：`Debug`
    /// 脱敏为 `Some("***")`/`None`；序列化/相等比较仍使用真实值。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub tunnel_token: Option<String>,
    /// 新请求体大小上限。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub max_request_body_bytes: Option<u64>,
    /// 新并发上限。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub max_concurrent_requests: Option<u32>,
    /// 新心跳间隔。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub heartbeat_interval_seconds: Option<u16>,
    /// 新目标连接超时。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub target_connect_timeout_ms: Option<u32>,
    /// 新目标响应头超时。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub target_response_header_timeout_ms: Option<u32>,
    /// 新目标 TLS 不安全开关。
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_some"
    )]
    pub target_tls_insecure: Option<bool>,
}

impl fmt::Debug for InstancePatch {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InstancePatch")
            .field("name", &self.name)
            .field("proxy_port", &self.proxy_port)
            .field("tunnel_port", &self.tunnel_port)
            .field("target_scheme", &self.target_scheme)
            .field("target_host", &self.target_host)
            .field("target_port", &self.target_port)
            .field("ip_whitelist", &self.ip_whitelist)
            .field("tunnel_ip_whitelist", &self.tunnel_ip_whitelist)
            .field("compression_level", &self.compression_level)
            .field(
                "tunnel_token",
                &RedactedOptionalToken(self.tunnel_token.is_some()),
            )
            .field("max_request_body_bytes", &self.max_request_body_bytes)
            .field("max_concurrent_requests", &self.max_concurrent_requests)
            .field(
                "heartbeat_interval_seconds",
                &self.heartbeat_interval_seconds,
            )
            .field("target_connect_timeout_ms", &self.target_connect_timeout_ms)
            .field(
                "target_response_header_timeout_ms",
                &self.target_response_header_timeout_ms,
            )
            .field("target_tls_insecure", &self.target_tls_insecure)
            .finish()
    }
}

impl InstancePatch {
    /// 是否没有提交任何字段（空补丁 `{}` 为无操作，返回当前实例视图）。
    pub fn is_empty(&self) -> bool {
        self.name.is_none()
            && self.proxy_port.is_none()
            && self.tunnel_port.is_none()
            && self.target_scheme.is_none()
            && self.target_host.is_none()
            && self.target_port.is_none()
            && self.ip_whitelist.is_none()
            && self.tunnel_ip_whitelist.is_none()
            && self.compression_level.is_none()
            && self.tunnel_token.is_none()
            && self.max_request_body_bytes.is_none()
            && self.max_concurrent_requests.is_none()
            && self.heartbeat_interval_seconds.is_none()
            && self.target_connect_timeout_ms.is_none()
            && self.target_response_header_timeout_ms.is_none()
            && self.target_tls_insecure.is_none()
    }
}

/// 实例持久化配置（`instances.json` 的条目，不含 `desiredState`/`status`）。
///
/// 字段与 `docs/config.md` §4.2 一一对应（camelCase）。`id` 为服务端生成的 UUID v4；构造时推荐
/// 使用 [`apply_instance_create`] 以完成校验与规范化。反序列化缺失的可选字段时取契约默认值，
/// 未知字段忽略（前向兼容）；完整校验使用 [`validate_instance_config`]。
///
/// `Debug` 为手写脱敏实现：`tunnel_token` 固定输出 `"***"`（不输出明文/前缀/长度），其余字段正常
/// 显示；可安全用于 `{:?}`/`{:#?}` 日志与错误上下文。相等比较、序列化与校验仍使用真实令牌值。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceConfig {
    /// 实例 UUID（创建时由服务端生成，不可变）。
    pub id: Uuid,
    /// 实例名称（规范化后为 trim 结果；唯一性按 trim + ASCII 小写比较，非 ASCII 字符按原字符比较）。
    pub name: String,
    /// 代理入口端口（结构字段）。
    pub proxy_port: u16,
    /// 隧道端口（结构字段）。
    pub tunnel_port: u16,
    /// 目标协议（结构字段）。
    #[serde(default = "default_target_scheme")]
    pub target_scheme: TargetScheme,
    /// 目标主机（结构字段；规范化后为小写主机名或规范 IP 文本）。
    pub target_host: String,
    /// 目标端口（结构字段）。
    pub target_port: u16,
    /// 规范化后的代理入口来源 IP/CIDR 白名单（空 = 默认拒绝；显式通配放行全部）。
    #[serde(default)]
    pub ip_whitelist: Vec<String>,
    /// 规范化后的隧道客户端来源 IP/CIDR 白名单（空 = 默认拒绝；显式通配放行全部）。
    #[serde(default)]
    pub tunnel_ip_whitelist: Vec<String>,
    /// zstd 压缩级别（1–22）。
    #[serde(default = "default_compression_level")]
    pub compression_level: u8,
    /// 隧道令牌（服务端生成 43 字符或显式 16–128 字符；属秘密，仅经管理 API 返回）。`Debug`
    /// 固定脱敏为 `"***"`；序列化/相等比较仍使用真实值。
    pub tunnel_token: String,
    /// 请求体大小上限字节数。
    #[serde(default = "default_max_request_body_bytes")]
    pub max_request_body_bytes: u64,
    /// 并发在途请求上限。
    #[serde(default = "default_max_concurrent_requests")]
    pub max_concurrent_requests: u32,
    /// 隧道心跳间隔秒数。
    #[serde(default = "default_heartbeat_interval_seconds")]
    pub heartbeat_interval_seconds: u16,
    /// 目标连接超时毫秒数。
    #[serde(default = "default_target_connect_timeout_ms")]
    pub target_connect_timeout_ms: u32,
    /// 目标响应头超时毫秒数。
    #[serde(default = "default_target_response_header_timeout_ms")]
    pub target_response_header_timeout_ms: u32,
    /// 是否跳过目标 HTTPS 证书校验。
    #[serde(default = "default_target_tls_insecure")]
    pub target_tls_insecure: bool,
}

impl fmt::Debug for InstanceConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InstanceConfig")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("proxy_port", &self.proxy_port)
            .field("tunnel_port", &self.tunnel_port)
            .field("target_scheme", &self.target_scheme)
            .field("target_host", &self.target_host)
            .field("target_port", &self.target_port)
            .field("ip_whitelist", &self.ip_whitelist)
            .field("tunnel_ip_whitelist", &self.tunnel_ip_whitelist)
            .field("compression_level", &self.compression_level)
            .field("tunnel_token", &RedactedToken)
            .field("max_request_body_bytes", &self.max_request_body_bytes)
            .field("max_concurrent_requests", &self.max_concurrent_requests)
            .field(
                "heartbeat_interval_seconds",
                &self.heartbeat_interval_seconds,
            )
            .field("target_connect_timeout_ms", &self.target_connect_timeout_ms)
            .field(
                "target_response_header_timeout_ms",
                &self.target_response_header_timeout_ms,
            )
            .field("target_tls_insecure", &self.target_tls_insecure)
            .finish()
    }
}

impl InstanceConfig {
    /// 校验完整实例配置（名称、端口范围与互异、目标主机/端口、白名单、数值范围与令牌格式）。
    pub fn validate(&self) -> Result<(), ApiError> {
        validate_instance_config(self)
    }
}

/// 实例运行时状态（`Instance` 响应的 `status` 对象，只读、不持久化）。
///
/// `since` 使用 [`rfc3339_millis`] 适配器序列化为 UTC RFC3339 毫秒（`...sssZ`）；反序列化接受
/// `Z` 或数字偏移并转为 UTC。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStatus {
    /// 当前状态（稳定态 `stopped`/`running`，过渡态 `starting`/`stopping`）。
    pub state: InstanceState,
    /// 进入当前状态的 UTC 时间（毫秒精度）。
    #[serde(with = "rfc3339_millis")]
    pub since: DateTime<Utc>,
    /// 最近一次启动失败原因；成功 start/stop 后为 `None`（JSON `null`）。
    pub last_error: Option<String>,
    /// 已认证在线客户端数（≤2s 反映变化）。
    pub connected_clients: usize,
}

/// 实例对外统一视图（`GET/POST/PATCH/start/stop/rotate` 的响应对象）：配置字段平铺 +
/// `desiredState` + `status`。序列化字段顺序与 `docs/api-contract.md` §4.4 示例一致。
///
/// `Debug` 为手写脱敏实现：输出 `config`（其 `tunnel_token` 已脱敏为 `"***"`）、`desired_state`、`status`，
/// 不输出令牌明文/前缀/长度；可安全用于 `{:?}`/`{:#?}` 日志与错误上下文。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceView {
    /// 实例配置字段（camelCase 平铺）；`Debug` 经 [`InstanceConfig`] 的脱敏实现输出（token 为 `"***"`）。
    #[serde(flatten)]
    pub config: InstanceConfig,
    /// 期望状态（持久化；由 start/stop 驱动）。
    pub desired_state: DesiredState,
    /// 运行时状态（只读）。
    pub status: InstanceStatus,
}

impl fmt::Debug for InstanceView {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InstanceView")
            .field("config", &self.config)
            .field("desired_state", &self.desired_state)
            .field("status", &self.status)
            .finish()
    }
}

impl InstanceView {
    /// 由配置、期望状态与运行时状态组装完整视图。
    pub fn new(
        config: InstanceConfig,
        desired_state: DesiredState,
        status: InstanceStatus,
    ) -> Self {
        Self {
            config,
            desired_state,
            status,
        }
    }
}

// ---------------------------------------------------------------------------
// 实例配置：校验、apply 与冲突检查
// ---------------------------------------------------------------------------

/// 校验 `POST /api/instances` 的类型化请求（纯字段/规则校验，不含与其他实例的 409 冲突检查）。
///
/// 收集全部 422 错误：`name`（trim 后 1–64 字符、无控制字符）、端口范围（1–65535）与
/// `proxyPort != tunnelPort`（错误字段为 `tunnelPort`）、`targetHost` 语法、`targetPort` 范围、
/// `ipWhitelist` 每项为合法 IP/CIDR、`compressionLevel`/`maxRequestBodyBytes`/
/// `maxConcurrentRequests`/`heartbeatIntervalSeconds`/`targetConnectTimeoutMs`/
/// `targetResponseHeaderTimeoutMs` 范围，以及显式 `tunnelToken` 的格式（16–128 字符
/// `[A-Za-z0-9_-]`）。成功返回 `Ok(())`；失败返回 422 `VALIDATION_FAILED`、消息「请求参数校验失败」。
pub fn validate_instance_create(req: &InstanceCreate) -> Result<(), ApiError> {
    let mut details = Vec::new();
    validate_name_value(&req.name, &mut details);
    validate_inclusive(
        "proxyPort",
        u64::from(req.proxy_port),
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        &mut details,
    );
    validate_inclusive(
        "tunnelPort",
        u64::from(req.tunnel_port),
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        &mut details,
    );
    push_equal_ports_detail(req.proxy_port, req.tunnel_port, &mut details);
    validate_target_host_value(&req.target_host, &mut details);
    validate_inclusive(
        "targetPort",
        u64::from(req.target_port),
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        &mut details,
    );
    validate_whitelist_value(&req.ip_whitelist, &mut details);
    validate_tunnel_whitelist_value(&req.tunnel_ip_whitelist, &mut details);
    validate_inclusive(
        "compressionLevel",
        u64::from(req.compression_level),
        u64::from(COMPRESSION_LEVEL_MIN),
        u64::from(COMPRESSION_LEVEL_MAX),
        &mut details,
    );
    if let Some(token) = &req.tunnel_token {
        validate_tunnel_token_value(token, &mut details);
    }
    validate_inclusive(
        "maxRequestBodyBytes",
        req.max_request_body_bytes,
        MAX_REQUEST_BODY_BYTES_MIN,
        MAX_REQUEST_BODY_BYTES_MAX,
        &mut details,
    );
    validate_inclusive(
        "maxConcurrentRequests",
        u64::from(req.max_concurrent_requests),
        u64::from(MAX_CONCURRENT_REQUESTS_MIN),
        u64::from(MAX_CONCURRENT_REQUESTS_MAX),
        &mut details,
    );
    validate_inclusive(
        "heartbeatIntervalSeconds",
        u64::from(req.heartbeat_interval_seconds),
        u64::from(HEARTBEAT_INTERVAL_SECONDS_MIN),
        u64::from(HEARTBEAT_INTERVAL_SECONDS_MAX),
        &mut details,
    );
    validate_inclusive(
        "targetConnectTimeoutMs",
        u64::from(req.target_connect_timeout_ms),
        u64::from(TARGET_CONNECT_TIMEOUT_MS_MIN),
        u64::from(TARGET_CONNECT_TIMEOUT_MS_MAX),
        &mut details,
    );
    validate_inclusive(
        "targetResponseHeaderTimeoutMs",
        u64::from(req.target_response_header_timeout_ms),
        u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MIN),
        u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MAX),
        &mut details,
    );
    finish_instance_validation(details)
}

/// [`validate_instance_create`] 的架构命名别名（`architecture §5.1/§6.2` 使用的 `validate_create`）。
///
/// 仅做字段/规则级校验（422）；名称与端口冲突请随后调用
/// [`validate_instance_create_conflicts`]（409）。
pub fn validate_create(req: &InstanceCreate) -> Result<(), ApiError> {
    validate_instance_create(req)
}

/// 校验完整实例配置（字段/规则级 422；用于服务端启动加载 `instances.json` 的逐条校验）。
///
/// 与 [`validate_instance_create`] 相同的字段规则，并且 `tunnel_token` 必填（必须为合法的
/// 16–128 字符令牌）；名称与白名单按已保存值校验。不检查与其他实例/管理端口的冲突。
pub fn validate_instance_config(config: &InstanceConfig) -> Result<(), ApiError> {
    let details = collect_instance_config_errors(config);
    if details.is_empty() {
        Ok(())
    } else {
        Err(ApiError::validation("实例配置校验失败", details))
    }
}

/// 校验 `PATCH /api/instances/{id}` 的字段/规则级错误（422）：把补丁合并进 `current` 后按完整实例
/// 配置规则校验（名称、端口范围与互异、目标、白名单、数值范围、令牌）；不修改输入。不检查 409
/// 冲突（名称/端口冲突与 running 结构字段由 [`validate_instance_patch_conflicts`] 负责）。
/// 失败返回 422 `VALIDATION_FAILED`、消息「请求参数校验失败」。
pub fn validate_instance_patch(
    current: &InstanceConfig,
    patch: &InstancePatch,
) -> Result<(), ApiError> {
    let candidate = merge_instance_patch(current, patch);
    finish_instance_validation(collect_instance_config_errors(&candidate))
}

/// [`validate_instance_patch`] 的架构命名别名（`architecture §5.1/§6.2` 使用的 `validate_patch`）。
///
/// 仅做合并后的字段/规则级校验（422）；名称/端口冲突与运行中结构字段限制请随后调用
/// [`validate_instance_patch_conflicts`]（409）。
pub fn validate_patch(current: &InstanceConfig, patch: &InstancePatch) -> Result<(), ApiError> {
    validate_instance_patch(current, patch)
}

/// 纯函数原子应用实例补丁：先做 [`validate_instance_patch`] 的 422 校验，再合并并规范化
/// （`name` 去除首尾空白、`target_host` 规范化、`ip_whitelist` 去空白/注释/去重），返回新配置；
/// 不修改 `current`。不检查 409 冲突——调用方应先完成 [`validate_instance_patch_conflicts`]。
pub fn apply_instance_patch(
    current: &InstanceConfig,
    patch: &InstancePatch,
) -> Result<InstanceConfig, ApiError> {
    validate_instance_patch(current, patch)?;
    let mut next = merge_instance_patch(current, patch);
    normalize_instance_fields(&mut next)?;
    Ok(next)
}

/// [`apply_instance_patch`] 的架构命名别名（`architecture §5.1` 使用的 `apply_patch`）。
pub fn apply_patch(
    current: &InstanceConfig,
    patch: &InstancePatch,
) -> Result<InstanceConfig, ApiError> {
    apply_instance_patch(current, patch)
}

/// 由创建请求构造持久化配置：先做 [`validate_instance_create`] 校验，再填充默认值/显式令牌
/// （`req.tunnel_token` 为 `None` 时使用 `generated_token`，服务端须生成 43 字符 base64url 令牌），
/// 并规范化 `name`/`target_host`/`ip_whitelist`。`id` 由调用方生成 UUID v4。不修改输入。
pub fn apply_instance_create(
    req: &InstanceCreate,
    id: Uuid,
    generated_token: &str,
) -> Result<InstanceConfig, ApiError> {
    validate_instance_create(req)?;
    let tunnel_token = req
        .tunnel_token
        .clone()
        .unwrap_or_else(|| generated_token.to_owned());
    let mut config = InstanceConfig {
        id,
        name: req.name.clone(),
        proxy_port: req.proxy_port,
        tunnel_port: req.tunnel_port,
        target_scheme: req.target_scheme,
        target_host: req.target_host.clone(),
        target_port: req.target_port,
        ip_whitelist: req.ip_whitelist.clone(),
        tunnel_ip_whitelist: req.tunnel_ip_whitelist.clone(),
        compression_level: req.compression_level,
        tunnel_token,
        max_request_body_bytes: req.max_request_body_bytes,
        max_concurrent_requests: req.max_concurrent_requests,
        heartbeat_interval_seconds: req.heartbeat_interval_seconds,
        target_connect_timeout_ms: req.target_connect_timeout_ms,
        target_response_header_timeout_ms: req.target_response_header_timeout_ms,
        target_tls_insecure: req.target_tls_insecure,
    };
    normalize_instance_fields(&mut config)?;
    if let Err(message) = validate_tunnel_token(&config.tunnel_token) {
        return Err(ApiError::validation_field("tunnelToken", message));
    }
    Ok(config)
}

/// 校验 `POST /api/instances` 的 409 冲突（纯函数）：名称与现有实例重复（trim + ASCII 小写比较，
/// 非 ASCII 字符按原字符比较）→
/// 409 `NAME_CONFLICT`（`details[].field="name"`）；否则 `proxyPort`/`tunnelPort` 与任一
/// `admin_ports`（调用方传入 `effective.adminPort` 与 `values.adminPort`）或 `existing` 中其他实例
/// 的任一端口冲突 → 409 `PORT_CONFLICT`（`details[].field` 为冲突的 `proxyPort`/`tunnelPort`）。
/// 应在 [`validate_instance_create`] 通过后调用。
pub fn validate_instance_create_conflicts(
    req: &InstanceCreate,
    existing: &[InstanceConfig],
    admin_ports: &[u16],
) -> Result<(), ApiError> {
    let name_key = normalize_name_key(&req.name);
    if existing
        .iter()
        .any(|instance| normalize_name_key(&instance.name) == name_key)
    {
        return Err(ApiError::name_conflict(
            "name",
            format!("实例名称 {:?} 已存在", req.name.trim()),
        ));
    }
    let mut details = Vec::new();
    collect_port_conflicts(
        req.proxy_port,
        req.tunnel_port,
        None,
        existing,
        admin_ports,
        &mut details,
    );
    if details.is_empty() {
        Ok(())
    } else {
        Err(ApiError::port_conflict(details))
    }
}

/// 校验 `PATCH /api/instances/{id}` 的 409 冲突与运行中限制（纯函数）；应在
/// [`validate_instance_patch`]（422）通过后调用。检查顺序遵循 `docs/api-contract.md` §4.4.1
/// 「冲突 → running 业务失败」：
/// 1. 名称与 `existing` 中其他实例（`id != current.id`）重复（trim + ASCII 小写，非 ASCII 字符按原
///    字符比较）→ 409 `NAME_CONFLICT`；
/// 2. 合并后的 `proxyPort`/`tunnelPort` 与 `admin_ports` 或 `existing` 中其他实例任一端口冲突 →
///    409 `PORT_CONFLICT`；
/// 3. `is_running == true` 且提交了与当前值不同的结构字段（`proxyPort`/`tunnelPort`/`targetScheme`/
///    `targetHost`（按规范化值比较）/`targetPort`）→ 409 `INSTANCE_RUNNING`，`details` 列出每个被
///    拒绝的字段；提交相同值视为未修改，允许与热字段一起生效。
///
/// 调用方需保证 `current` 来自 `existing` 中同 `id` 的条目（自身端口不视为冲突）。
pub fn validate_instance_patch_conflicts(
    current: &InstanceConfig,
    patch: &InstancePatch,
    is_running: bool,
    existing: &[InstanceConfig],
    admin_ports: &[u16],
) -> Result<(), ApiError> {
    if let Some(new_name) = &patch.name {
        let name_key = normalize_name_key(new_name);
        if existing.iter().any(|instance| {
            instance.id != current.id && normalize_name_key(&instance.name) == name_key
        }) {
            return Err(ApiError::name_conflict(
                "name",
                format!("实例名称 {:?} 已存在", new_name.trim()),
            ));
        }
    }

    let proxy_port = patch.proxy_port.unwrap_or(current.proxy_port);
    let tunnel_port = patch.tunnel_port.unwrap_or(current.tunnel_port);
    let mut port_details = Vec::new();
    collect_port_conflicts(
        proxy_port,
        tunnel_port,
        Some(current.id),
        existing,
        admin_ports,
        &mut port_details,
    );
    if !port_details.is_empty() {
        return Err(ApiError::port_conflict(port_details));
    }

    if is_running {
        let mut details = Vec::new();
        if let Some(value) = patch.proxy_port {
            if value != current.proxy_port {
                details.push(FieldError::new("proxyPort", RUNNING_STRUCTURAL_MESSAGE));
            }
        }
        if let Some(value) = patch.tunnel_port {
            if value != current.tunnel_port {
                details.push(FieldError::new("tunnelPort", RUNNING_STRUCTURAL_MESSAGE));
            }
        }
        if let Some(value) = patch.target_scheme {
            if value != current.target_scheme {
                details.push(FieldError::new("targetScheme", RUNNING_STRUCTURAL_MESSAGE));
            }
        }
        if let Some(value) = &patch.target_host {
            if normalize_target_host(value) != normalize_target_host(&current.target_host) {
                details.push(FieldError::new("targetHost", RUNNING_STRUCTURAL_MESSAGE));
            }
        }
        if let Some(value) = patch.target_port {
            if value != current.target_port {
                details.push(FieldError::new("targetPort", RUNNING_STRUCTURAL_MESSAGE));
            }
        }
        if !details.is_empty() {
            return Err(ApiError::instance_running(details));
        }
    }
    Ok(())
}

/// 严格解析 `POST /api/instances` 的原始 JSON 为 [`InstanceCreate`]。
///
/// - 非 JSON 对象 → 400 `BAD_REQUEST`；
/// - 必填字段缺失 → 400 `BAD_REQUEST`（`api-contract.md` §1.3/§2：缺必需字段导致结构不可解析；
///   消息列出缺失字段名，不附带 `details`，因为 `details` 仅用于 422 校验/409 冲突类错误）；
/// - 字段类型/范围/枚举/名称/`targetHost`/白名单/令牌错误与只读字段（`id`/`status`/`desiredState`/
///   `connectedClients`）、未知字段的错误一次性汇总到 `details[]`（422 `VALIDATION_FAILED`）；
/// - `proxyPort == tunnelPort` → 422，`details[].field="tunnelPort"`；
/// - 缺省的可选字段按契约默认值填入；`tunnelToken` 省略为 `None`（由服务端生成）。
///
/// 本函数已包含字段/规则校验（422）与必需结构检查（400）；与其它实例的名称/端口冲突（409）请随后调用
/// [`validate_instance_create_conflicts`]。
pub fn parse_instance_create_json(value: &Value) -> Result<InstanceCreate, ApiError> {
    let Some(object) = value.as_object() else {
        return Err(ApiError::bad_request("请求体必须是 JSON 对象"));
    };
    let mut details = Vec::new();
    let mut name: Option<String> = None;
    let mut proxy_port: Option<u16> = None;
    let mut tunnel_port: Option<u16> = None;
    let mut target_scheme = DEFAULT_TARGET_SCHEME;
    let mut target_host: Option<String> = None;
    let mut target_port: Option<u16> = None;
    let mut ip_whitelist = Vec::new();
    let mut tunnel_ip_whitelist = Vec::new();
    let mut compression_level = DEFAULT_COMPRESSION_LEVEL;
    let mut tunnel_token: Option<String> = None;
    let mut max_request_body_bytes = DEFAULT_MAX_REQUEST_BODY_BYTES;
    let mut max_concurrent_requests = DEFAULT_MAX_CONCURRENT_REQUESTS;
    let mut heartbeat_interval_seconds = DEFAULT_HEARTBEAT_INTERVAL_SECONDS;
    let mut target_connect_timeout_ms = DEFAULT_TARGET_CONNECT_TIMEOUT_MS;
    let mut target_response_header_timeout_ms = DEFAULT_TARGET_RESPONSE_HEADER_TIMEOUT_MS;
    let mut target_tls_insecure = DEFAULT_TARGET_TLS_INSECURE;

    // 保持单函数穷尽 match：创建 DTO 的全部字段、默认值、严格类型/范围规则与 config.md §4.2、
    // api-contract §4.4 的字段表逐项对应，并在同一处汇总所有字段错误（缺失必填字段在循环后补齐）。
    for (key, raw) in object {
        let field = key.as_str();
        match field {
            "name" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_name_value(text, &mut details);
                    name = Some(text.to_owned());
                }
            }
            "proxyPort" => proxy_port = expect_port(field, raw, &mut details),
            "tunnelPort" => tunnel_port = expect_port(field, raw, &mut details),
            "targetScheme" => {
                if let Some(scheme) = parse_target_scheme_value(raw, &mut details) {
                    target_scheme = scheme;
                }
            }
            "targetHost" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_target_host_value(text, &mut details);
                    target_host = Some(text.to_owned());
                }
            }
            "targetPort" => target_port = expect_port(field, raw, &mut details),
            "ipWhitelist" => {
                if let Some(list) = collect_whitelist_value("ipWhitelist", raw, &mut details) {
                    ip_whitelist = list;
                }
            }
            "tunnelIpWhitelist" => {
                if let Some(list) = collect_whitelist_value("tunnelIpWhitelist", raw, &mut details)
                {
                    tunnel_ip_whitelist = list;
                }
            }
            "compressionLevel" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(COMPRESSION_LEVEL_MIN),
                    u64::from(COMPRESSION_LEVEL_MAX),
                    &mut details,
                ) {
                    compression_level = parsed as u8;
                }
            }
            "tunnelToken" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_tunnel_token_value(text, &mut details);
                    tunnel_token = Some(text.to_owned());
                }
            }
            "maxRequestBodyBytes" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    MAX_REQUEST_BODY_BYTES_MIN,
                    MAX_REQUEST_BODY_BYTES_MAX,
                    &mut details,
                ) {
                    max_request_body_bytes = parsed;
                }
            }
            "maxConcurrentRequests" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(MAX_CONCURRENT_REQUESTS_MIN),
                    u64::from(MAX_CONCURRENT_REQUESTS_MAX),
                    &mut details,
                ) {
                    max_concurrent_requests = parsed as u32;
                }
            }
            "heartbeatIntervalSeconds" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(HEARTBEAT_INTERVAL_SECONDS_MIN),
                    u64::from(HEARTBEAT_INTERVAL_SECONDS_MAX),
                    &mut details,
                ) {
                    heartbeat_interval_seconds = parsed as u16;
                }
            }
            "targetConnectTimeoutMs" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(TARGET_CONNECT_TIMEOUT_MS_MIN),
                    u64::from(TARGET_CONNECT_TIMEOUT_MS_MAX),
                    &mut details,
                ) {
                    target_connect_timeout_ms = parsed as u32;
                }
            }
            "targetResponseHeaderTimeoutMs" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MIN),
                    u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MAX),
                    &mut details,
                ) {
                    target_response_header_timeout_ms = parsed as u32;
                }
            }
            "targetTlsInsecure" => {
                if let Some(flag) = expect_bool(field, raw, &mut details) {
                    target_tls_insecure = flag;
                }
            }
            other => details.push(FieldError::new(other, instance_extra_field_message(other))),
        }
    }

    // api-contract §1.3/§2：缺必需字段导致结构不可解析 → 400 BAD_REQUEST（优先于字段级 422）。
    // details 仅用于校验/冲突类错误，因此缺失字段名写入 message，不放入 details。
    let missing: Vec<&str> = INSTANCE_REQUIRED_FIELDS
        .iter()
        .copied()
        .filter(|required| !object.contains_key(*required))
        .collect();
    if !missing.is_empty() {
        return Err(ApiError::bad_request(format!(
            "实例创建请求体缺少必填字段: {}",
            missing.join(", ")
        )));
    }
    if let (Some(parsed_proxy), Some(parsed_tunnel)) = (proxy_port, tunnel_port) {
        push_equal_ports_detail(parsed_proxy, parsed_tunnel, &mut details);
    }
    if !details.is_empty() {
        return Err(ApiError::validation("请求参数校验失败", details));
    }

    let (Some(name), Some(proxy_port), Some(tunnel_port), Some(target_host), Some(target_port)) =
        (name, proxy_port, tunnel_port, target_host, target_port)
    else {
        return Err(ApiError::internal("实例创建请求缺少必填字段"));
    };
    Ok(InstanceCreate {
        name,
        proxy_port,
        tunnel_port,
        target_scheme,
        target_host,
        target_port,
        ip_whitelist,
        tunnel_ip_whitelist,
        compression_level,
        tunnel_token,
        max_request_body_bytes,
        max_concurrent_requests,
        heartbeat_interval_seconds,
        target_connect_timeout_ms,
        target_response_header_timeout_ms,
        target_tls_insecure,
    })
}

/// 严格解析 `PATCH /api/instances/{id}` 的原始 JSON 为 [`InstancePatch`]。
///
/// - 非 JSON 对象 → 400 `BAD_REQUEST`；
/// - 空对象 `{}` 返回全 `None` 补丁（无操作）；
/// - 已提交字段逐一做类型/范围/名称/`targetHost`/白名单/令牌校验，与只读/未知字段错误一起汇总为
///   422 `VALIDATION_FAILED`（`details[].field` 为字段名）；
/// - 跨当前实例的规则（`proxyPort == tunnelPort`、409 冲突与 running 结构字段）由
///   [`validate_instance_patch`] / [`validate_instance_patch_conflicts`] 负责。
pub fn parse_instance_patch_json(value: &Value) -> Result<InstancePatch, ApiError> {
    let Some(object) = value.as_object() else {
        return Err(ApiError::bad_request("请求体必须是 JSON 对象"));
    };
    let mut patch = InstancePatch::default();
    let mut details = Vec::new();

    // 保持单函数穷尽 match：PATCH 可提交的 16 个字段与创建 DTO 使用相同的严格解析规则，便于逐项
    // 对照 config.md §4.2；跨字段/与当前实例相关的规则由 validate_instance_patch* 负责。
    for (key, raw) in object {
        let field = key.as_str();
        match field {
            "name" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_name_value(text, &mut details);
                    patch.name = Some(text.to_owned());
                }
            }
            "proxyPort" => patch.proxy_port = expect_port(field, raw, &mut details),
            "tunnelPort" => patch.tunnel_port = expect_port(field, raw, &mut details),
            "targetScheme" => {
                if let Some(scheme) = parse_target_scheme_value(raw, &mut details) {
                    patch.target_scheme = Some(scheme);
                }
            }
            "targetHost" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_target_host_value(text, &mut details);
                    patch.target_host = Some(text.to_owned());
                }
            }
            "targetPort" => patch.target_port = expect_port(field, raw, &mut details),
            "ipWhitelist" => {
                if let Some(list) = collect_whitelist_value("ipWhitelist", raw, &mut details) {
                    patch.ip_whitelist = Some(list);
                }
            }
            "tunnelIpWhitelist" => {
                if let Some(list) = collect_whitelist_value("tunnelIpWhitelist", raw, &mut details)
                {
                    patch.tunnel_ip_whitelist = Some(list);
                }
            }
            "compressionLevel" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(COMPRESSION_LEVEL_MIN),
                    u64::from(COMPRESSION_LEVEL_MAX),
                    &mut details,
                ) {
                    patch.compression_level = Some(parsed as u8);
                }
            }
            "tunnelToken" => {
                if let Some(text) = expect_string(field, raw, &mut details) {
                    validate_tunnel_token_value(text, &mut details);
                    patch.tunnel_token = Some(text.to_owned());
                }
            }
            "maxRequestBodyBytes" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    MAX_REQUEST_BODY_BYTES_MIN,
                    MAX_REQUEST_BODY_BYTES_MAX,
                    &mut details,
                ) {
                    patch.max_request_body_bytes = Some(parsed);
                }
            }
            "maxConcurrentRequests" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(MAX_CONCURRENT_REQUESTS_MIN),
                    u64::from(MAX_CONCURRENT_REQUESTS_MAX),
                    &mut details,
                ) {
                    patch.max_concurrent_requests = Some(parsed as u32);
                }
            }
            "heartbeatIntervalSeconds" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(HEARTBEAT_INTERVAL_SECONDS_MIN),
                    u64::from(HEARTBEAT_INTERVAL_SECONDS_MAX),
                    &mut details,
                ) {
                    patch.heartbeat_interval_seconds = Some(parsed as u16);
                }
            }
            "targetConnectTimeoutMs" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(TARGET_CONNECT_TIMEOUT_MS_MIN),
                    u64::from(TARGET_CONNECT_TIMEOUT_MS_MAX),
                    &mut details,
                ) {
                    patch.target_connect_timeout_ms = Some(parsed as u32);
                }
            }
            "targetResponseHeaderTimeoutMs" => {
                if let Some(parsed) = expect_uint(
                    field,
                    raw,
                    u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MIN),
                    u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MAX),
                    &mut details,
                ) {
                    patch.target_response_header_timeout_ms = Some(parsed as u32);
                }
            }
            "targetTlsInsecure" => {
                patch.target_tls_insecure = expect_bool(field, raw, &mut details)
            }
            other => details.push(FieldError::new(other, instance_extra_field_message(other))),
        }
    }

    if details.is_empty() {
        Ok(patch)
    } else {
        Err(ApiError::validation("请求参数校验失败", details))
    }
}

// ---------------------------------------------------------------------------
// 热配置投影（architecture §5.1）
// ---------------------------------------------------------------------------

/// 代理入口运行时的热配置快照（`ArcSwap<HotProxyConfig>` 的值）：白名单（已解析）与请求限额。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotProxyConfig {
    /// 所属实例 ID。
    pub instance_id: Uuid,
    /// 已解析的代理入口白名单（空 = 默认拒绝）。
    pub ip_whitelist: ParsedWhitelist,
    /// 已解析的隧道客户端来源白名单（空 = 默认拒绝）。
    pub tunnel_ip_whitelist: ParsedWhitelist,
    /// 请求体大小上限字节数。
    pub max_request_body_bytes: u64,
    /// 并发在途请求上限。
    pub max_concurrent_requests: u32,
    /// 是否接受新请求（`stop` 流程置 `false` 后新请求被拒绝）。
    pub accepting: bool,
}

impl HotProxyConfig {
    /// 由实例配置投影热配置；白名单非法时返回 422（正常持久化配置不会出现）。
    pub fn from_instance(config: &InstanceConfig, accepting: bool) -> Result<Self, ApiError> {
        let ip_whitelist = parse_whitelist(&config.ip_whitelist)
            .map_err(|message| ApiError::validation_field("ipWhitelist", message))?;
        let tunnel_ip_whitelist = parse_whitelist(&config.tunnel_ip_whitelist)
            .map_err(|message| ApiError::validation_field("tunnelIpWhitelist", message))?;
        Ok(Self {
            instance_id: config.id,
            ip_whitelist,
            tunnel_ip_whitelist,
            max_request_body_bytes: config.max_request_body_bytes,
            max_concurrent_requests: config.max_concurrent_requests,
            accepting,
        })
    }
}

/// 隧道运行时的热配置快照（`ArcSwap<TunnelRuntimeConfig>` 的值）：令牌、目标规格、压缩/心跳/
/// 超时与目标 TLS 不安全开关。
///
/// `Debug` 为手写脱敏实现：`tunnel_token` 固定输出 `"***"`（不输出明文/前缀/长度），其余字段正常
/// 显示；可安全用于 `{:?}`/`{:#?}` 日志与错误上下文。相等比较仍使用真实令牌值。
#[derive(Clone, PartialEq, Eq)]
pub struct TunnelRuntimeConfig {
    /// 所属实例 ID。
    pub instance_id: Uuid,
    /// 当前隧道令牌（客户端 `CLIENT_HELLO` 认证用；属秘密，`Debug` 固定脱敏为 `"***"`）。
    pub tunnel_token: String,
    /// 目标规格（`host` 已规范化；`target.tls_insecure` 与顶层 `target_tls_insecure` 一致）。
    pub target: TargetSpec,
    /// zstd 压缩级别（1–22）。
    pub compression_level: u8,
    /// 请求体大小上限字节数。
    pub max_request_body_bytes: u64,
    /// 心跳间隔秒数。
    pub heartbeat_interval_seconds: u16,
    /// 目标连接超时毫秒数。
    pub target_connect_timeout_ms: u32,
    /// 目标响应头超时毫秒数。
    pub target_response_header_timeout_ms: u32,
    /// 是否跳过目标 HTTPS 证书校验。
    pub target_tls_insecure: bool,
}

impl fmt::Debug for TunnelRuntimeConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TunnelRuntimeConfig")
            .field("instance_id", &self.instance_id)
            .field("tunnel_token", &RedactedToken)
            .field("target", &self.target)
            .field("compression_level", &self.compression_level)
            .field("max_request_body_bytes", &self.max_request_body_bytes)
            .field(
                "heartbeat_interval_seconds",
                &self.heartbeat_interval_seconds,
            )
            .field("target_connect_timeout_ms", &self.target_connect_timeout_ms)
            .field(
                "target_response_header_timeout_ms",
                &self.target_response_header_timeout_ms,
            )
            .field("target_tls_insecure", &self.target_tls_insecure)
            .finish()
    }
}

impl TunnelRuntimeConfig {
    /// 由实例配置投影隧道运行配置（纯函数；`target.host` 经 [`normalize_target_host`] 规范化）。
    pub fn from_instance(config: &InstanceConfig) -> Self {
        let host = normalize_target_host(&config.target_host);
        Self {
            instance_id: config.id,
            tunnel_token: config.tunnel_token.clone(),
            target: TargetSpec {
                scheme: config.target_scheme,
                host,
                port: config.target_port,
                tls_insecure: config.target_tls_insecure,
            },
            compression_level: config.compression_level,
            max_request_body_bytes: config.max_request_body_bytes,
            heartbeat_interval_seconds: config.heartbeat_interval_seconds,
            target_connect_timeout_ms: config.target_connect_timeout_ms,
            target_response_header_timeout_ms: config.target_response_header_timeout_ms,
            target_tls_insecure: config.target_tls_insecure,
        }
    }
}

// ---------------------------------------------------------------------------
// serde 辅助：区分「字段缺失」与「显式 null」
// ---------------------------------------------------------------------------

/// `#[serde(default, deserialize_with = "deserialize_some")]`：字段缺失用 `None`；字段出现时必须
/// 是合法的 `T`（显式 `null` 对非可空字段是类型错误，而不是被当作未提交）。
fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}

/// `#[serde(default, deserialize_with = "deserialize_double_option")]`：字段缺失为 `None`；字段
/// 出现时接受 `null`（`Some(None)`）或 `T`（`Some(Some(T))`）。用于 TLS 成对字段的显式清空。
fn deserialize_double_option<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

fn default_target_scheme() -> TargetScheme {
    DEFAULT_TARGET_SCHEME
}

fn default_compression_level() -> u8 {
    DEFAULT_COMPRESSION_LEVEL
}

fn default_max_request_body_bytes() -> u64 {
    DEFAULT_MAX_REQUEST_BODY_BYTES
}

fn default_max_concurrent_requests() -> u32 {
    DEFAULT_MAX_CONCURRENT_REQUESTS
}

fn default_heartbeat_interval_seconds() -> u16 {
    DEFAULT_HEARTBEAT_INTERVAL_SECONDS
}

fn default_target_connect_timeout_ms() -> u32 {
    DEFAULT_TARGET_CONNECT_TIMEOUT_MS
}

fn default_target_response_header_timeout_ms() -> u32 {
    DEFAULT_TARGET_RESPONSE_HEADER_TIMEOUT_MS
}

fn default_target_tls_insecure() -> bool {
    DEFAULT_TARGET_TLS_INSECURE
}

// ---------------------------------------------------------------------------
// 私有校验/解析辅助
// ---------------------------------------------------------------------------

const TLS_PAIR_MESSAGE: &str =
    "tlsCertFile 与 tlsKeyFile 必须同时为 null（自动自签）或同时提供（PEM 证书与私钥成对）";
const TLS_PAIR_SUBMIT_MESSAGE: &str =
    "tlsCertFile 与 tlsKeyFile 必须成对提交（同时为 null 或同时提供）";
const RUNNING_STRUCTURAL_MESSAGE: &str = "实例运行中（running），不可修改结构字段；请先停止实例";
const TUNNEL_TOKEN_RULE_MESSAGE: &str =
    "tunnelToken 长度必须为 16–128 个字符，且只能包含字母、数字、下划线或连字符（[A-Za-z0-9_-]）";
const LOG_LEVEL_RULE_MESSAGE: &str = "必须是 trace、debug、info、warn、error 之一";
const TARGET_SCHEME_RULE_MESSAGE: &str = "必须是 http 或 https 之一";

fn push_unique_detail(details: &mut Vec<FieldError>, field: &'static str, message: &str) {
    if !details.iter().any(|detail| detail.field == field) {
        details.push(FieldError::new(field, message.to_owned()));
    }
}

fn validate_inclusive(
    field: &'static str,
    value: u64,
    min: u64,
    max: u64,
    details: &mut Vec<FieldError>,
) {
    if value < min || value > max {
        details.push(FieldError::new(field, format!("必须在 {min}–{max} 之间")));
    }
}

fn validate_admin_bind_value(value: &str, details: &mut Vec<FieldError>) {
    if value.parse::<IpAddr>().is_err() {
        details.push(FieldError::new(
            "adminBind",
            "必须是合法的 IPv4/IPv6 字面量（如 0.0.0.0、::、127.0.0.1），不能包含端口、主机名或空白",
        ));
    }
}

fn validate_tls_path_value(field: &str, value: Option<&str>, details: &mut Vec<FieldError>) {
    if let Some(path) = value {
        if path.trim().is_empty() {
            details.push(FieldError::new(
                field,
                "必须为 null 或非空字符串（PEM 文件路径）",
            ));
        } else if path.chars().count() > TLS_FILE_PATH_MAX_CHARS {
            details.push(FieldError::new(
                field,
                format!("路径长度不能超过 {TLS_FILE_PATH_MAX_CHARS} 个字符"),
            ));
        }
    }
}

fn collect_server_config_errors(config: &ServerConfig) -> Vec<FieldError> {
    let mut details = Vec::new();
    validate_admin_bind_value(&config.admin_bind, &mut details);
    validate_inclusive(
        "adminPort",
        u64::from(config.admin_port),
        u64::from(ADMIN_PORT_MIN),
        u64::from(ADMIN_PORT_MAX),
        &mut details,
    );
    validate_tls_path_value("tlsCertFile", config.tls_cert_file.as_deref(), &mut details);
    validate_tls_path_value("tlsKeyFile", config.tls_key_file.as_deref(), &mut details);
    if config.tls_cert_file.is_some() != config.tls_key_file.is_some() {
        push_unique_detail(&mut details, "tlsCertFile", TLS_PAIR_MESSAGE);
        push_unique_detail(&mut details, "tlsKeyFile", TLS_PAIR_MESSAGE);
    }
    validate_inclusive(
        "sessionTtlSeconds",
        u64::from(config.session_ttl_seconds),
        u64::from(SESSION_TTL_SECONDS_MIN),
        u64::from(SESSION_TTL_SECONDS_MAX),
        &mut details,
    );
    validate_inclusive(
        "logRetentionDays",
        u64::from(config.log_retention_days),
        u64::from(LOG_RETENTION_DAYS_MIN),
        u64::from(LOG_RETENTION_DAYS_MAX),
        &mut details,
    );
    validate_inclusive(
        "auditRetentionDays",
        u64::from(config.audit_retention_days),
        u64::from(AUDIT_RETENTION_DAYS_MIN),
        u64::from(AUDIT_RETENTION_DAYS_MAX),
        &mut details,
    );
    validate_inclusive(
        "metricsIntervalSeconds",
        u64::from(config.metrics_interval_seconds),
        u64::from(METRICS_INTERVAL_SECONDS_MIN),
        u64::from(METRICS_INTERVAL_SECONDS_MAX),
        &mut details,
    );
    validate_inclusive(
        "metricsRetentionDays",
        u64::from(config.metrics_retention_days),
        u64::from(METRICS_RETENTION_DAYS_MIN),
        u64::from(METRICS_RETENTION_DAYS_MAX),
        &mut details,
    );
    validate_inclusive(
        "metricsMaxIps",
        u64::from(config.metrics_max_ips),
        u64::from(METRICS_MAX_IPS_MIN),
        u64::from(METRICS_MAX_IPS_MAX),
        &mut details,
    );
    validate_inclusive(
        "metricsMaxPaths",
        u64::from(config.metrics_max_paths),
        u64::from(METRICS_MAX_PATHS_MIN),
        u64::from(METRICS_MAX_PATHS_MAX),
        &mut details,
    );
    validate_inclusive(
        "metricsStoreTopIps",
        u64::from(config.metrics_store_top_ips),
        u64::from(METRICS_STORE_TOP_IPS_MIN),
        u64::from(METRICS_STORE_TOP_IPS_MAX),
        &mut details,
    );
    validate_inclusive(
        "metricsStoreTopPaths",
        u64::from(config.metrics_store_top_paths),
        u64::from(METRICS_STORE_TOP_PATHS_MIN),
        u64::from(METRICS_STORE_TOP_PATHS_MAX),
        &mut details,
    );
    details
}

fn validate_name_value(name: &str, details: &mut Vec<FieldError>) {
    if name.chars().any(char::is_control) {
        details.push(FieldError::new("name", "name 不能包含控制字符"));
        return;
    }
    let length = name.trim().chars().count();
    if length < NAME_MIN_CHARS {
        details.push(FieldError::new(
            "name",
            "name 不能为空（去除首尾空白后至少 1 个字符）",
        ));
    } else if length > NAME_MAX_CHARS {
        details.push(FieldError::new(
            "name",
            format!("name 去除首尾空白后的长度必须在 {NAME_MIN_CHARS}–{NAME_MAX_CHARS} 个字符之间"),
        ));
    }
}

/// 名称唯一性键：trim 后仅对 ASCII `A`–`Z` 做小写折叠（`config.md` §4.2“不区分大小写（ASCII）”）。
/// 非 ASCII 字符（例如 `Ä` 与 `ä`）保持原字符比较，因此二者是不同名称；不使用 Unicode lowercase。
fn normalize_name_key(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

fn validate_target_host_value(host: &str, details: &mut Vec<FieldError>) {
    if let Err(message) = validate_target_host(host) {
        details.push(FieldError::new("targetHost", message));
    }
}

fn validate_whitelist_value(list: &[String], details: &mut Vec<FieldError>) {
    if let Err(message) = parse_whitelist(list) {
        details.push(FieldError::new("ipWhitelist", message));
    }
}

fn validate_tunnel_whitelist_value(list: &[String], details: &mut Vec<FieldError>) {
    if let Err(message) = parse_whitelist(list) {
        details.push(FieldError::new("tunnelIpWhitelist", message));
    }
}

fn validate_tunnel_token_value(token: &str, details: &mut Vec<FieldError>) {
    if let Err(message) = validate_tunnel_token(token) {
        details.push(FieldError::new("tunnelToken", message));
    }
}

/// 校验显式 `tunnelToken`：长度 16–128 个字符（ASCII），且每个字节属于 `[A-Za-z0-9_-]`。
/// 服务端自动生成的 43 字符 base64url 令牌（无填充）满足该规则。错误消息不含令牌原文。
pub fn validate_tunnel_token(token: &str) -> Result<(), String> {
    let length_ok = (TUNNEL_TOKEN_MIN_LEN..=TUNNEL_TOKEN_MAX_LEN).contains(&token.len());
    let charset_ok = token
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-');
    if length_ok && charset_ok {
        Ok(())
    } else {
        Err(TUNNEL_TOKEN_RULE_MESSAGE.to_owned())
    }
}

fn push_equal_ports_detail(proxy_port: u16, tunnel_port: u16, details: &mut Vec<FieldError>) {
    if proxy_port == tunnel_port && proxy_port >= PORT_MIN {
        details.push(FieldError::new(
            "tunnelPort",
            "tunnelPort 不能与 proxyPort 相同",
        ));
    }
}

fn finish_instance_validation(details: Vec<FieldError>) -> Result<(), ApiError> {
    if details.is_empty() {
        Ok(())
    } else {
        Err(ApiError::validation("请求参数校验失败", details))
    }
}

fn collect_instance_config_errors(config: &InstanceConfig) -> Vec<FieldError> {
    let mut details = Vec::new();
    validate_name_value(&config.name, &mut details);
    validate_inclusive(
        "proxyPort",
        u64::from(config.proxy_port),
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        &mut details,
    );
    validate_inclusive(
        "tunnelPort",
        u64::from(config.tunnel_port),
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        &mut details,
    );
    push_equal_ports_detail(config.proxy_port, config.tunnel_port, &mut details);
    validate_target_host_value(&config.target_host, &mut details);
    validate_inclusive(
        "targetPort",
        u64::from(config.target_port),
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        &mut details,
    );
    validate_whitelist_value(&config.ip_whitelist, &mut details);
    validate_tunnel_whitelist_value(&config.tunnel_ip_whitelist, &mut details);
    validate_inclusive(
        "compressionLevel",
        u64::from(config.compression_level),
        u64::from(COMPRESSION_LEVEL_MIN),
        u64::from(COMPRESSION_LEVEL_MAX),
        &mut details,
    );
    validate_tunnel_token_value(&config.tunnel_token, &mut details);
    validate_inclusive(
        "maxRequestBodyBytes",
        config.max_request_body_bytes,
        MAX_REQUEST_BODY_BYTES_MIN,
        MAX_REQUEST_BODY_BYTES_MAX,
        &mut details,
    );
    validate_inclusive(
        "maxConcurrentRequests",
        u64::from(config.max_concurrent_requests),
        u64::from(MAX_CONCURRENT_REQUESTS_MIN),
        u64::from(MAX_CONCURRENT_REQUESTS_MAX),
        &mut details,
    );
    validate_inclusive(
        "heartbeatIntervalSeconds",
        u64::from(config.heartbeat_interval_seconds),
        u64::from(HEARTBEAT_INTERVAL_SECONDS_MIN),
        u64::from(HEARTBEAT_INTERVAL_SECONDS_MAX),
        &mut details,
    );
    validate_inclusive(
        "targetConnectTimeoutMs",
        u64::from(config.target_connect_timeout_ms),
        u64::from(TARGET_CONNECT_TIMEOUT_MS_MIN),
        u64::from(TARGET_CONNECT_TIMEOUT_MS_MAX),
        &mut details,
    );
    validate_inclusive(
        "targetResponseHeaderTimeoutMs",
        u64::from(config.target_response_header_timeout_ms),
        u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MIN),
        u64::from(TARGET_RESPONSE_HEADER_TIMEOUT_MS_MAX),
        &mut details,
    );
    details
}

fn merge_instance_patch(current: &InstanceConfig, patch: &InstancePatch) -> InstanceConfig {
    let mut next = current.clone();
    if let Some(value) = &patch.name {
        next.name = value.clone();
    }
    if let Some(value) = patch.proxy_port {
        next.proxy_port = value;
    }
    if let Some(value) = patch.tunnel_port {
        next.tunnel_port = value;
    }
    if let Some(value) = patch.target_scheme {
        next.target_scheme = value;
    }
    if let Some(value) = &patch.target_host {
        next.target_host = value.clone();
    }
    if let Some(value) = patch.target_port {
        next.target_port = value;
    }
    if let Some(value) = &patch.ip_whitelist {
        next.ip_whitelist = value.clone();
    }
    if let Some(value) = &patch.tunnel_ip_whitelist {
        next.tunnel_ip_whitelist = value.clone();
    }
    if let Some(value) = patch.compression_level {
        next.compression_level = value;
    }
    if let Some(value) = &patch.tunnel_token {
        next.tunnel_token = value.clone();
    }
    if let Some(value) = patch.max_request_body_bytes {
        next.max_request_body_bytes = value;
    }
    if let Some(value) = patch.max_concurrent_requests {
        next.max_concurrent_requests = value;
    }
    if let Some(value) = patch.heartbeat_interval_seconds {
        next.heartbeat_interval_seconds = value;
    }
    if let Some(value) = patch.target_connect_timeout_ms {
        next.target_connect_timeout_ms = value;
    }
    if let Some(value) = patch.target_response_header_timeout_ms {
        next.target_response_header_timeout_ms = value;
    }
    if let Some(value) = patch.target_tls_insecure {
        next.target_tls_insecure = value;
    }
    next
}

fn normalize_instance_fields(config: &mut InstanceConfig) -> Result<(), ApiError> {
    config.name = config.name.trim().to_owned();
    config.target_host = normalize_target_host(&config.target_host);
    let parsed = parse_whitelist(&config.ip_whitelist)
        .map_err(|message| ApiError::validation_field("ipWhitelist", message))?;
    config.ip_whitelist = parsed.normalized_strings();
    let parsed_tunnel = parse_whitelist(&config.tunnel_ip_whitelist)
        .map_err(|message| ApiError::validation_field("tunnelIpWhitelist", message))?;
    config.tunnel_ip_whitelist = parsed_tunnel.normalized_strings();
    Ok(())
}

fn collect_port_conflicts(
    proxy_port: u16,
    tunnel_port: u16,
    exclude_id: Option<Uuid>,
    existing: &[InstanceConfig],
    admin_ports: &[u16],
    details: &mut Vec<FieldError>,
) {
    for (field, port) in [("proxyPort", proxy_port), ("tunnelPort", tunnel_port)] {
        if admin_ports.contains(&port) {
            details.push(FieldError::new(
                field,
                format!("端口 {port} 与 adminPort 冲突"),
            ));
            continue;
        }
        for instance in existing {
            if Some(instance.id) == exclude_id {
                continue;
            }
            if instance.proxy_port == port {
                details.push(FieldError::new(
                    field,
                    format!("端口 {port} 已被实例 {:?} 的 proxyPort 占用", instance.name),
                ));
                break;
            }
            if instance.tunnel_port == port {
                details.push(FieldError::new(
                    field,
                    format!(
                        "端口 {port} 已被实例 {:?} 的 tunnelPort 占用",
                        instance.name
                    ),
                ));
                break;
            }
        }
    }
}

fn instance_extra_field_message(field: &str) -> &'static str {
    if INSTANCE_READONLY_FIELDS.contains(&field) {
        "该字段为只读/运行时字段，不可在创建或更新请求中提交"
    } else {
        "未知字段，不可在创建或更新请求中提交"
    }
}

fn expect_string<'a>(
    field: &str,
    value: &'a Value,
    details: &mut Vec<FieldError>,
) -> Option<&'a str> {
    match value {
        Value::String(text) => Some(text),
        _ => {
            details.push(FieldError::new(field, "必须是字符串"));
            None
        }
    }
}

fn expect_bool(field: &str, value: &Value, details: &mut Vec<FieldError>) -> Option<bool> {
    match value {
        Value::Bool(flag) => Some(*flag),
        _ => {
            details.push(FieldError::new(field, "必须是布尔值（true/false）"));
            None
        }
    }
}

/// 严格读取 JSON 整数并检查闭区间范围：只接受 JSON number 且为整数（`10.0`、`"10"`、`true`、
/// `null` 均为「必须是整数」）；超出 `min..=max` 为范围错误。
fn expect_uint(
    field: &str,
    value: &Value,
    min: u64,
    max: u64,
    details: &mut Vec<FieldError>,
) -> Option<u64> {
    match value {
        Value::Number(number) => match number.as_u64() {
            Some(parsed) if (min..=max).contains(&parsed) => Some(parsed),
            Some(_) => {
                details.push(FieldError::new(field, format!("必须在 {min}–{max} 之间")));
                None
            }
            None => {
                details.push(FieldError::new(field, "必须是整数"));
                None
            }
        },
        _ => {
            details.push(FieldError::new(field, "必须是整数"));
            None
        }
    }
}

fn expect_port(field: &str, value: &Value, details: &mut Vec<FieldError>) -> Option<u16> {
    expect_uint(
        field,
        value,
        u64::from(PORT_MIN),
        u64::from(PORT_MAX),
        details,
    )
    .map(|parsed| parsed as u16)
}

fn expect_string_array(
    field: &str,
    value: &Value,
    details: &mut Vec<FieldError>,
) -> Option<Vec<String>> {
    let Value::Array(items) = value else {
        details.push(FieldError::new(
            field,
            "必须是字符串数组（每个元素为 IP 或 CIDR 字符串）",
        ));
        return None;
    };
    let mut strings = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Value::String(text) => strings.push(text.clone()),
            _ => {
                details.push(FieldError::new(
                    field,
                    "数组元素必须是字符串（每个元素为单个 IP 或 CIDR）",
                ));
                return None;
            }
        }
    }
    Some(strings)
}

fn collect_whitelist_value(
    field: &str,
    value: &Value,
    details: &mut Vec<FieldError>,
) -> Option<Vec<String>> {
    let list = expect_string_array(field, value, details)?;
    if let Err(message) = parse_whitelist(&list) {
        details.push(FieldError::new(field, message));
        return None;
    }
    Some(list)
}

fn parse_log_level_value(value: &Value, details: &mut Vec<FieldError>) -> Option<LogLevel> {
    match value {
        Value::String(text) => match text.parse::<LogLevel>() {
            Ok(level) => Some(level),
            Err(_) => {
                details.push(FieldError::new("logLevel", LOG_LEVEL_RULE_MESSAGE));
                None
            }
        },
        _ => {
            details.push(FieldError::new("logLevel", LOG_LEVEL_RULE_MESSAGE));
            None
        }
    }
}

fn parse_target_scheme_value(value: &Value, details: &mut Vec<FieldError>) -> Option<TargetScheme> {
    match value {
        Value::String(text) => match text.parse::<TargetScheme>() {
            Ok(scheme) => Some(scheme),
            Err(_) => {
                details.push(FieldError::new("targetScheme", TARGET_SCHEME_RULE_MESSAGE));
                None
            }
        },
        _ => {
            details.push(FieldError::new("targetScheme", TARGET_SCHEME_RULE_MESSAGE));
            None
        }
    }
}

/// 解析 TLS 路径字段：`null` → `Some(None)`；非空且 ≤1024 字符的字符串 → `Some(Some(path))`；
/// 其它类型/空串/超长 → 记录字段错误并返回 `None`。
fn parse_nullable_tls_path(
    field: &str,
    value: &Value,
    details: &mut Vec<FieldError>,
) -> Option<Option<String>> {
    match value {
        Value::Null => Some(None),
        Value::String(text) => {
            let mut field_details = Vec::new();
            validate_tls_path_value(field, Some(text), &mut field_details);
            if field_details.is_empty() {
                Some(Some(text.clone()))
            } else {
                details.extend(field_details);
                None
            }
        }
        _ => {
            details.push(FieldError::new(
                field,
                "必须为 null 或非空字符串（PEM 文件路径，≤1024 字符）",
            ));
            None
        }
    }
}
