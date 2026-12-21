//! 配置存储骨架（`docs/architecture.md` §7.1、`config.md` §3；WP-08 仅启动读取/默认值/有效值）。
//!
//! 启动顺序（architecture §2.3 步骤 3）：读取 `<dataDir>/server.json`；不存在 → 使用内置默认值并在
//! 首次启动时原子写盘；存在但语法/类型/范围非法或 TLS 两字段不成对 → 返回错误使进程退出 1，且
//! **不覆盖**用户文件；缺失字段由 [`ServerConfig`] serde 默认值补齐（内存中，不重写已有文件，保留
//! 用户原始字节）；未知键忽略并经 `warnings` 返回供日志 warn（前向兼容）。完整 PATCH / 热更新 /
//! 动态 `pendingRestart` 由后续 WP-10 在同一 `ConfigStore` 上扩展；本模块提供 `values`/`effective`
//! 只读访问器与 [`ConfigStore::metrics_settings`] 供 WP-08 启动 MetricsService。

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, PoisonError, RwLock};

use chrono::{DateTime, Utc};
use httpx_metrics::{MetricsService, MetricsSettings};
use httpx_types::{
    apply_server_patch, parse_server_patch_json, validate_server_config, validate_server_patch,
    ApiError, LogLevel, ServerConfig, SERVER_WRITABLE_FIELDS,
};
use serde::Serialize;
use serde_json::Value;

use crate::audit::{AuditAction, AuditDraft, AuditResult, AuditStore};
use crate::logging::LogLevelHandle;
use crate::state::SERVER_VERSION;
use crate::util::atomic_file::{atomic_write, read_to_string, AtomicFileError};

/// `server.json` 文件名。
pub const SERVER_JSON_FILE: &str = "server.json";

/// 配置与实例共享的拓扑写协调锁（FP-03/WP-10）：ConfigStore 修改 `adminPort` 与 InstanceManager
/// 端口/生命周期写路径共用同一 `Arc<tokio::sync::Mutex<()>>`，统一锁序
/// `topology_lock →（patch_lock | op_lock → persist_lock → table）`，避免 adminPort↔实例端口
/// 校验-写盘-提交窗口产生不可启动配置。
pub type TopologyLock = Arc<tokio::sync::Mutex<()>>;

/// 新建拓扑协调锁（WP-11 用同一把锁装配 ConfigStore 与 InstanceManager）。
pub fn new_topology_lock() -> TopologyLock {
    Arc::new(tokio::sync::Mutex::new(()))
}

/// 盒装 async future 别名（trait object 兼容的审计钩子返回类型）。
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// `config.update` 审计事件数据（仅含实际变化字段的新值；调用方/内部脱敏；不包含秘密）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigUpdateEvent {
    /// 操作者（通常 `admin`）。
    pub actor: String,
    /// 来源 IP。
    pub source_ip: String,
    /// 实际变化字段（camelCase，按 `ServerConfig` 顺序）。
    pub changed_fields: Vec<String>,
    /// 变化字段的新值（非敏感值/tls 路径字符串）。
    pub new_values: serde_json::Map<String, Value>,
}

impl ConfigUpdateEvent {
    /// 审计 detail：`changedFields` 数组 + 变化字段的新值。
    pub fn detail(&self) -> Value {
        let mut map = self.new_values.clone();
        map.insert(
            "changedFields".to_owned(),
            Value::Array(
                self.changed_fields
                    .iter()
                    .map(|field| Value::String(field.clone()))
                    .collect(),
            ),
        );
        Value::Object(map)
    }

    /// 转为 `AuditDraft`（action=config.update, target=config, result=success）。
    pub fn into_draft(self) -> AuditDraft {
        let detail = self.detail();
        AuditDraft::new(
            self.actor,
            self.source_ip,
            AuditAction::ConfigUpdate,
            "config",
            AuditResult::Success,
            detail,
        )
    }
}

/// 配置热生效/资源查询钩子（WP-10 以 trait 解耦已签模块；WP-11 用 [`RuntimeConfigEffects`] 或
/// 自定义实现装配 tracing reload、MetricsService、AuditStore 与 InstanceManager 端口查询）。
pub trait ConfigEffects: Send + Sync {
    /// 当前全部已持久化实例的 proxy/tunnel 端口（供 `adminPort` 冲突检查）。
    fn instance_ports(&self) -> Vec<u16> {
        Vec::new()
    }
    /// 应用 `logLevel`（tracing reload Handle）；失败仅告警不撤销配置。
    fn apply_log_level(&self, _level: LogLevel) -> Result<(), String> {
        Ok(())
    }
    /// 通知指标服务配置已变化（内部读 ConfigStore 新 values 重配）。
    fn notify_metrics_changed(&self) {}
    /// 持久化 `config.update` 审计；Err → handler 返回 500（配置已落盘/生效）。
    fn record_config_update<'a>(
        &'a self,
        _event: ConfigUpdateEvent,
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async { Ok(()) })
    }
}

struct NoopEffects;
impl ConfigEffects for NoopEffects {}

/// 真实运行时钩子适配器（WP-11 装配）：日志 reload Handle、MetricsService、AuditStore、实例端口
/// 查询闭包；字段均可选，未装配项为 no-op。
#[derive(Clone, Default)]
pub struct RuntimeConfigEffects {
    /// 日志级别 reload 句柄。
    pub log_level: Option<LogLevelHandle>,
    /// 指标服务（调用 notify_config_changed）。
    pub metrics: Option<Arc<MetricsService>>,
    /// 审计存储（追加 config.update）。
    pub audit: Option<AuditStore>,
    /// 实例端口查询（返回全部实例 proxyPort/tunnelPort）。
    pub instance_ports: Option<Arc<dyn Fn() -> Vec<u16> + Send + Sync>>,
}

impl ConfigEffects for RuntimeConfigEffects {
    fn instance_ports(&self) -> Vec<u16> {
        self.instance_ports
            .as_ref()
            .map_or_else(Vec::new, |provider| provider())
    }

    fn apply_log_level(&self, level: LogLevel) -> Result<(), String> {
        match &self.log_level {
            Some(handle) => handle.set_level(log_level_from_config(level)),
            None => Ok(()),
        }
    }

    fn notify_metrics_changed(&self) {
        if let Some(metrics) = &self.metrics {
            metrics.notify_config_changed();
        }
    }

    fn record_config_update<'a>(
        &'a self,
        event: ConfigUpdateEvent,
    ) -> BoxFuture<'a, Result<(), String>> {
        let audit = self.audit.clone();
        Box::pin(async move {
            match audit {
                Some(store) => store
                    .append(event.into_draft())
                    .await
                    .map(|_| ())
                    .map_err(|error| error.to_string()),
                None => Ok(()),
            }
        })
    }
}

/// `effective` 字段（15 个当前运行时生效值 + 4 个只读部署/版本项）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveConfig {
    /// 当前管理入口监听地址。
    pub admin_bind: String,
    /// 当前管理入口端口。
    pub admin_port: u16,
    /// 当前实际加载的证书路径（None=自签）。
    pub tls_cert_file: Option<String>,
    /// 当前实际加载的私钥路径（None=自签）。
    pub tls_key_file: Option<String>,
    /// 新会话 TTL（热值）。
    pub session_ttl_seconds: u32,
    /// 当前日志级别（热值）。
    pub log_level: LogLevel,
    /// 日志保留天数（热值）。
    pub log_retention_days: u16,
    /// 审计保留天数（热值）。
    pub audit_retention_days: u16,
    /// 指标启用（热值）。
    pub metrics_enabled: bool,
    /// 指标汇总间隔秒（热值）。
    pub metrics_interval_seconds: u16,
    /// 指标保留天数（热值）。
    pub metrics_retention_days: u16,
    /// 指标 IP 上限（热值）。
    pub metrics_max_ips: u32,
    /// 指标路径上限（热值）。
    pub metrics_max_paths: u32,
    /// 指标 Top IP 数（热值）。
    pub metrics_store_top_ips: u16,
    /// 指标 Top 路径数（热值）。
    pub metrics_store_top_paths: u16,
    /// 只读：绝对 dataDir。
    pub data_dir: String,
    /// 只读：绝对 staticDir。
    pub static_dir: String,
    /// 只读：指标数据库绝对路径。
    pub metrics_db_path: String,
    /// 只读：服务端版本。
    pub version: String,
}

/// 15 字段生效方式固定映射。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyMode {
    /// adminBind 重启生效。
    pub admin_bind: &'static str,
    /// adminPort 重启生效。
    pub admin_port: &'static str,
    /// tlsCertFile 重启生效。
    pub tls_cert_file: &'static str,
    /// tlsKeyFile 重启生效。
    pub tls_key_file: &'static str,
    /// sessionTtlSeconds 热生效（仅新会话）。
    pub session_ttl_seconds: &'static str,
    /// logLevel 热生效。
    pub log_level: &'static str,
    /// logRetentionDays 热生效（后续清理轮次）。
    pub log_retention_days: &'static str,
    /// auditRetentionDays 热生效（后续清理轮次）。
    pub audit_retention_days: &'static str,
    /// metricsEnabled 热生效。
    pub metrics_enabled: &'static str,
    /// metricsIntervalSeconds 热生效。
    pub metrics_interval_seconds: &'static str,
    /// metricsRetentionDays 热生效。
    pub metrics_retention_days: &'static str,
    /// metricsMaxIps 热生效。
    pub metrics_max_ips: &'static str,
    /// metricsMaxPaths 热生效。
    pub metrics_max_paths: &'static str,
    /// metricsStoreTopIps 热生效。
    pub metrics_store_top_ips: &'static str,
    /// metricsStoreTopPaths 热生效。
    pub metrics_store_top_paths: &'static str,
}

impl Default for ApplyMode {
    fn default() -> Self {
        Self {
            admin_bind: "restart",
            admin_port: "restart",
            tls_cert_file: "restart",
            tls_key_file: "restart",
            session_ttl_seconds: "hot",
            log_level: "hot",
            log_retention_days: "hot",
            audit_retention_days: "hot",
            metrics_enabled: "hot",
            metrics_interval_seconds: "hot",
            metrics_retention_days: "hot",
            metrics_max_ips: "hot",
            metrics_max_paths: "hot",
            metrics_store_top_ips: "hot",
            metrics_store_top_paths: "hot",
        }
    }
}

/// 只读部署/版本项。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadOnlyConfig {
    /// 绝对 dataDir。
    pub data_dir: String,
    /// 绝对 staticDir。
    pub static_dir: String,
    /// 指标数据库绝对路径。
    pub metrics_db_path: String,
    /// 服务端版本。
    pub version: String,
}

/// `GET /api/config` 与 PATCH 成功响应视图（字段顺序固定）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigView {
    /// 持久化 values（15 字段）。
    pub values: ServerConfig,
    /// 当前运行时生效值（19 字段）。
    pub effective: EffectiveConfig,
    /// 待重启字段（adminBind/adminPort/tlsCertFile/tlsKeyFile 顺序）。
    pub pending_restart: Vec<&'static str>,
    /// 生效方式固定映射。
    pub apply_mode: ApplyMode,
    /// 只读项。
    pub read_only: ReadOnlyConfig,
}

/// 配置加载/持久化错误（启动致命错误，main 以退出码 1 结束）。消息仅含字段/路径/解析原因，不含秘密。
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// 读取 `server.json` 失败。
    #[error("读取 server.json 失败: {0}")]
    Read(AtomicFileError),
    /// 内容不是合法 JSON object 或字段/类型/范围/TLS 成对性校验失败。
    #[error("server.json 非法: {0}")]
    Invalid(String),
    /// 首次启动写入默认 `server.json` 失败。
    #[error("写入默认 server.json 失败: {0}")]
    Write(AtomicFileError),
}

#[derive(Clone)]
struct ConfigState {
    values: ServerConfig,
    effective_admin_bind: String,
    effective_admin_port: u16,
    effective_tls_cert_file: Option<String>,
    effective_tls_key_file: Option<String>,
    data_dir: PathBuf,
    static_dir: PathBuf,
    metrics_db_path: PathBuf,
    started_at: DateTime<Utc>,
}

/// 配置存储骨架句柄（廉价克隆、线程安全）。目前只读；WP-10 将在同一句柄上添加 PATCH 与热生效钩子。
#[derive(Clone)]
pub struct ConfigStore {
    inner: Arc<RwLock<ConfigState>>,
    patch_lock: Arc<tokio::sync::Mutex<()>>,
    effects: Arc<RwLock<Arc<dyn ConfigEffects>>>,
    topology_lock: Arc<RwLock<TopologyLock>>,
}

impl ConfigStore {
    /// 构造运行时配置快照：`values` 来自 `server.json`/默认，CLI 覆盖仅用于 effective admin 两个字段
    /// （不写回 values）。`static_dir` 已由 bootstrap 规范化为绝对路径。
    pub fn new_for_runtime(
        values: ServerConfig,
        data_dir: PathBuf,
        static_dir: PathBuf,
        admin_bind_override: Option<String>,
        admin_port_override: Option<u16>,
    ) -> Self {
        let effective_admin_bind = admin_bind_override.unwrap_or_else(|| values.admin_bind.clone());
        let effective_admin_port = admin_port_override.unwrap_or(values.admin_port);
        let metrics_db_path = data_dir.join("metrics").join("metrics.db");
        let effective_tls_cert_file = values.tls_cert_file.clone();
        let effective_tls_key_file = values.tls_key_file.clone();
        Self {
            inner: Arc::new(RwLock::new(ConfigState {
                values,
                effective_admin_bind,
                effective_admin_port,
                effective_tls_cert_file,
                effective_tls_key_file,
                data_dir,
                static_dir,
                metrics_db_path,
                started_at: Utc::now(),
            })),
            patch_lock: Arc::new(tokio::sync::Mutex::new(())),
            effects: Arc::new(RwLock::new(Arc::new(NoopEffects))),
            topology_lock: Arc::new(RwLock::new(new_topology_lock())),
        }
    }

    /// 当前共享拓扑写锁句柄（交给 [`crate::instances::InstanceManager`] 共享）。
    pub fn topology_lock(&self) -> TopologyLock {
        self.topology_lock
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// 装配与 InstanceManager 相同的拓扑写锁（WP-11 在开始服务前调用；如 manager 已用其它锁，
    /// 可反过来把 config.topology_lock() 传给 `load_or_initialize_with_topology`）。
    pub fn set_topology_lock(&self, lock: TopologyLock) {
        *self
            .topology_lock
            .write()
            .unwrap_or_else(PoisonError::into_inner) = lock;
    }

    /// 装配配置热生效/审计/实例端口钩子（WP-11 调用；可在任意时刻替换，立即对后续 PATCH 生效）。
    pub fn set_effects(&self, effects: Arc<dyn ConfigEffects>) {
        *self.effects.write().unwrap_or_else(PoisonError::into_inner) = effects;
    }

    /// 读取或初始化 `<data_dir>/server.json` 并构造 [`ConfigStore`]。
    ///
    /// 返回 `(store, warnings)`：warnings 为未知键提示（调用方在日志初始化后 warn 输出）。
    /// 文件不存在 → 用默认值原子写盘；存在 → 不重写，缺失字段补默认、未知键忽略并 warn；任何非法
    /// 内容返回 [`ConfigError::Invalid`] 且不改动文件。
    pub fn load_or_initialize(
        data_dir: &Path,
        static_dir: PathBuf,
        admin_bind_override: Option<String>,
        admin_port_override: Option<u16>,
    ) -> Result<(Self, Vec<String>), ConfigError> {
        let path = data_dir.join(SERVER_JSON_FILE);
        let mut warnings = Vec::new();
        let existing = read_to_string(&path).map_err(ConfigError::Read)?;
        let values = match existing {
            None => {
                let defaults = ServerConfig::default();
                write_server_json(&path, &defaults)?;
                defaults
            }
            Some(text) => {
                let raw: Value = serde_json::from_str(&text)
                    .map_err(|error| ConfigError::Invalid(format!("JSON 语法错误: {error}")))?;
                let Some(object) = raw.as_object() else {
                    return Err(ConfigError::Invalid("顶层必须是 JSON object".to_owned()));
                };
                for key in object.keys() {
                    if !SERVER_WRITABLE_FIELDS.contains(&key.as_str()) {
                        warnings.push(format!("server.json 未知字段 {key:?} 已忽略（前向兼容）"));
                    }
                }
                let values: ServerConfig = serde_json::from_value(raw).map_err(|error| {
                    ConfigError::Invalid(format!("字段类型/取值解析失败: {error}"))
                })?;
                if let Err(error) = validate_server_config(&values) {
                    let details = error
                        .details
                        .iter()
                        .map(|detail| format!("{}: {}", detail.field, detail.message))
                        .collect::<Vec<_>>()
                        .join("; ");
                    return Err(ConfigError::Invalid(if details.is_empty() {
                        error.message
                    } else {
                        format!("{}: {}", error.message, details)
                    }));
                }
                values
            }
        };
        let store = Self::new_for_runtime(
            values,
            data_dir.to_path_buf(),
            static_dir,
            admin_bind_override,
            admin_port_override,
        );
        Ok((store, warnings))
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, ConfigState> {
        self.inner.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, ConfigState> {
        self.inner.write().unwrap_or_else(PoisonError::into_inner)
    }

    fn effects_snapshot(&self) -> Arc<dyn ConfigEffects> {
        self.effects
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn effective_for(state: &ConfigState) -> EffectiveConfig {
        let values = &state.values;
        EffectiveConfig {
            admin_bind: state.effective_admin_bind.clone(),
            admin_port: state.effective_admin_port,
            tls_cert_file: state.effective_tls_cert_file.clone(),
            tls_key_file: state.effective_tls_key_file.clone(),
            session_ttl_seconds: values.session_ttl_seconds,
            log_level: values.log_level,
            log_retention_days: values.log_retention_days,
            audit_retention_days: values.audit_retention_days,
            metrics_enabled: values.metrics_enabled,
            metrics_interval_seconds: values.metrics_interval_seconds,
            metrics_retention_days: values.metrics_retention_days,
            metrics_max_ips: values.metrics_max_ips,
            metrics_max_paths: values.metrics_max_paths,
            metrics_store_top_ips: values.metrics_store_top_ips,
            metrics_store_top_paths: values.metrics_store_top_paths,
            data_dir: state.data_dir.display().to_string(),
            static_dir: state.static_dir.display().to_string(),
            metrics_db_path: state.metrics_db_path.display().to_string(),
            version: SERVER_VERSION.to_owned(),
        }
    }

    fn pending_restart_for(state: &ConfigState) -> Vec<&'static str> {
        let mut pending = Vec::new();
        if state.values.admin_bind != state.effective_admin_bind {
            pending.push("adminBind");
        }
        if state.values.admin_port != state.effective_admin_port {
            pending.push("adminPort");
        }
        if state.values.tls_cert_file != state.effective_tls_cert_file {
            pending.push("tlsCertFile");
        }
        if state.values.tls_key_file != state.effective_tls_key_file {
            pending.push("tlsKeyFile");
        }
        pending
    }

    /// 完整配置视图（`GET /api/config` 外形）。
    pub fn get_view(&self) -> ConfigView {
        let state = self.read();
        let effective = Self::effective_for(&state);
        let pending_restart = Self::pending_restart_for(&state);
        let read_only = ReadOnlyConfig {
            data_dir: effective.data_dir.clone(),
            static_dir: effective.static_dir.clone(),
            metrics_db_path: effective.metrics_db_path.clone(),
            version: effective.version.clone(),
        };
        ConfigView {
            values: state.values.clone(),
            effective,
            pending_restart,
            apply_mode: ApplyMode::default(),
            read_only,
        }
    }

    /// 当前运行时生效值（19 字段）。
    pub fn effective(&self) -> EffectiveConfig {
        let state = self.read();
        Self::effective_for(&state)
    }

    /// 生效方式固定映射。
    pub fn apply_mode(&self) -> ApplyMode {
        ApplyMode::default()
    }

    /// 只读部署/版本项。
    pub fn read_only(&self) -> ReadOnlyConfig {
        let effective = self.effective();
        ReadOnlyConfig {
            data_dir: effective.data_dir,
            static_dir: effective.static_dir,
            metrics_db_path: effective.metrics_db_path,
            version: effective.version,
        }
    }

    /// 严格 PATCH（architecture §7.2，单次持 `patch_lock` 串行、原子）：
    /// 解析/严格类型/未知键/只读字段 → 字段+TLS 成对/真实 PEM 校验/端口冲突 → 无变化直接 200 →
    /// 原子写 server.json 成功 → 提交 values（重启字段 effective 不变、热字段即时生效）→
    /// 触发钩子（logLevel reload 失败仅告警、MetricsService 通知、config.update 审计失败→500）。
    pub async fn patch(
        &self,
        value: &Value,
        actor: &str,
        source_ip: &str,
    ) -> Result<ConfigView, ApiError> {
        let patch = parse_server_patch_json(value)?;
        // 锁序：topology_lock → patch_lock；仅 adminPort 拓扑写入需要全局拓扑锁，非端口配置并发不受影响。
        let topology_lock = self.topology_lock();
        let _topology_guard = if patch.admin_port.is_some() {
            Some(topology_lock.lock().await)
        } else {
            None
        };
        let _patch_guard = self.patch_lock.lock().await;
        let (current, data_dir) = {
            let state = self.read();
            (state.values.clone(), state.data_dir.clone())
        };
        let effects = self.effects_snapshot();
        validate_server_patch(&current, &patch, &effects.instance_ports())?;
        let candidate = apply_server_patch(&current, &patch);

        if (patch.tls_cert_file.is_some() || patch.tls_key_file.is_some())
            && candidate.tls_cert_file.is_some()
            && candidate.tls_key_file.is_some()
        {
            let (Some(cert), Some(key)) = (
                candidate.tls_cert_file.as_deref(),
                candidate.tls_key_file.as_deref(),
            ) else {
                return Err(ApiError::internal("内部错误"));
            };
            if let Err(error) = httpx_tls::validate_server_tls_pair(cert, key, &data_dir) {
                let message = format!("TLS 证书/私钥校验失败: {error}");
                return Err(ApiError::validation_field("tlsCertFile", message.clone())
                    .with_field("tlsKeyFile", message));
            }
        }

        let mut changed_fields = Vec::new();
        let mut new_values = serde_json::Map::new();
        let current_value = serde_json::to_value(&current).unwrap_or(Value::Null);
        let candidate_value = serde_json::to_value(&candidate).unwrap_or(Value::Null);
        if let (Some(old_map), Some(new_map)) =
            (current_value.as_object(), candidate_value.as_object())
        {
            for field in SERVER_WRITABLE_FIELDS {
                if let (Some(old), Some(new)) = (old_map.get(field), new_map.get(field)) {
                    if old != new {
                        changed_fields.push(field.to_string());
                        new_values.insert(field.to_string(), new.clone());
                    }
                }
            }
        }
        if changed_fields.is_empty() {
            tracing::debug!(target: "config", "config patch without effective changes");
            return Ok(self.get_view());
        }

        let path = data_dir.join(SERVER_JSON_FILE);
        write_server_json(&path, &candidate).map_err(|error| {
            tracing::error!(error = %error, "server.json 持久化失败");
            ApiError::internal("配置持久化失败")
        })?;
        {
            let mut state = self.write();
            state.values = candidate.clone();
            // 重启字段 effective 保持启动时值；热字段没有独立副本，直接读取新 values。
        }

        if changed_fields.iter().any(|field| field == "logLevel") {
            if let Err(error) = effects.apply_log_level(candidate.log_level) {
                tracing::warn!(error = %error, "日志级别热更新失败（配置值已保存）");
            }
        }
        if changed_fields.iter().any(|field| {
            matches!(
                field.as_str(),
                "metricsEnabled"
                    | "metricsIntervalSeconds"
                    | "metricsMaxIps"
                    | "metricsMaxPaths"
                    | "metricsStoreTopIps"
                    | "metricsStoreTopPaths"
            )
        }) {
            effects.notify_metrics_changed();
        }
        let changed_fields_log = changed_fields.join(",");
        tracing::info!(target: "config", "config updated changed_fields={changed_fields_log}");
        tracing::debug!(target: "config", "config patch committed changed_fields={changed_fields_log}");
        let event = ConfigUpdateEvent {
            actor: actor.to_owned(),
            source_ip: source_ip.to_owned(),
            changed_fields,
            new_values,
        };
        if let Err(error) = effects.record_config_update(event).await {
            tracing::error!(error = %error, "config.update 审计写入失败");
            return Err(ApiError::internal("审计写入失败"));
        }
        Ok(self.get_view())
    }

    /// `values`：`server.json` 的 15 个可写字段（缺失字段已补默认；不含 CLI 临时覆盖）。
    pub fn values(&self) -> ServerConfig {
        self.read().values.clone()
    }

    /// 本次进程实际生效的管理监听地址（CLI 覆盖或 values.adminBind）。
    pub fn effective_admin_bind(&self) -> String {
        self.read().effective_admin_bind.clone()
    }

    /// 本次进程实际生效的管理端口（CLI 覆盖或 values.adminPort）。
    pub fn effective_admin_port(&self) -> u16 {
        self.read().effective_admin_port
    }

    /// 启动时实际加载的 TLS 配置路径（`None` 表示自签材料）。
    pub fn effective_tls_files(&self) -> (Option<String>, Option<String>) {
        let state = self.read();
        (
            state.effective_tls_cert_file.clone(),
            state.effective_tls_key_file.clone(),
        )
    }

    /// 绝对化的数据目录。
    pub fn data_dir(&self) -> PathBuf {
        self.read().data_dir.clone()
    }

    /// 绝对化的静态目录（可不存在；静态处理器返回 404 而不阻止启动）。
    pub fn static_dir(&self) -> PathBuf {
        self.read().static_dir.clone()
    }

    /// 派生指标数据库路径 `<dataDir>/metrics/metrics.db`。
    pub fn metrics_db_path(&self) -> PathBuf {
        self.read().metrics_db_path.clone()
    }

    /// 进程启动时刻（UTC）。
    pub fn started_at(&self) -> DateTime<Utc> {
        self.read().started_at
    }

    /// 依据 values 与 effective 计算待重启字段（adminBind/adminPort/tlsCertFile/tlsKeyFile）。
    pub fn pending_restart(&self) -> Vec<&'static str> {
        let state = self.read();
        let mut pending = Vec::new();
        if state.values.admin_bind != state.effective_admin_bind {
            pending.push("adminBind");
        }
        if state.values.admin_port != state.effective_admin_port {
            pending.push("adminPort");
        }
        if state.values.tls_cert_file != state.effective_tls_cert_file {
            pending.push("tlsCertFile");
        }
        if state.values.tls_key_file != state.effective_tls_key_file {
            pending.push("tlsKeyFile");
        }
        pending
    }

    /// 将服务端配置投影为指标服务配置（WP-08 启动 MetricsService 用；WP-10 热更新时复用）。
    pub fn metrics_settings(&self) -> MetricsSettings {
        let values = self.read().values.clone();
        MetricsSettings {
            enabled: values.metrics_enabled,
            interval_seconds: values.metrics_interval_seconds,
            max_ips: values.metrics_max_ips,
            max_paths: values.metrics_max_paths,
            store_top_ips: values.metrics_store_top_ips,
            store_top_paths: values.metrics_store_top_paths,
            retention_days: values.metrics_retention_days,
        }
    }

    /// 仅测试用：替换 `values`（模拟 WP-10 PATCH 热更新后的共享配置视图）；effective 不变。
    #[cfg(test)]
    pub(crate) fn replace_values_for_test(&self, values: ServerConfig) {
        self.inner
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .values = values;
    }
}

/// 把 `LogLevel`（types）转换为日志模块级别；默认 info。
pub fn log_level_from_config(level: LogLevel) -> crate::logging::LogLevel {
    match level {
        LogLevel::Trace => crate::logging::LogLevel::Trace,
        LogLevel::Debug => crate::logging::LogLevel::Debug,
        LogLevel::Info => crate::logging::LogLevel::Info,
        LogLevel::Warn => crate::logging::LogLevel::Warn,
        LogLevel::Error => crate::logging::LogLevel::Error,
    }
}

/// 原子写出 `server.json`（pretty JSON + 末尾换行；字段顺序即 `ServerConfig` 声明顺序）。
pub fn write_server_json(path: &Path, values: &ServerConfig) -> Result<(), ConfigError> {
    let mut bytes = serde_json::to_vec_pretty(values)
        .map_err(|error| ConfigError::Invalid(format!("序列化 server.json 失败: {error}")))?;
    bytes.push(b'\n');
    atomic_write(path, &bytes).map_err(ConfigError::Write)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-config-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn missing_server_json_is_created_with_defaults_and_not_overwritten_later() {
        let dir = temp_dir("defaults");
        let static_dir = dir.join("web-out");
        let (store, warnings) =
            ConfigStore::load_or_initialize(&dir, static_dir.clone(), None, None)
                .expect("initialize");
        assert!(warnings.is_empty());
        let path = dir.join(SERVER_JSON_FILE);
        let text = fs::read_to_string(&path).expect("server.json created");
        assert!(text.ends_with('\n'));
        let parsed: Value = serde_json::from_str(&text).expect("valid JSON");
        assert_eq!(
            parsed,
            serde_json::to_value(ServerConfig::default()).expect("serialize defaults")
        );
        assert_eq!(store.values(), ServerConfig::default());
        assert_eq!(store.static_dir(), static_dir);
        assert_eq!(
            store.metrics_db_path(),
            dir.join("metrics").join("metrics.db")
        );
        assert!(store.pending_restart().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn existing_valid_config_is_preserved_missing_fields_default_and_overrides_do_not_write_back() {
        let dir = temp_dir("existing");
        let path = dir.join(SERVER_JSON_FILE);
        let partial = r#"{"logLevel":"debug","adminPort":19443,"unknownFutureKey":123}"#;
        fs::write(&path, partial).expect("seed partial config");
        let (store, warnings) = ConfigStore::load_or_initialize(
            &dir,
            dir.join("static"),
            Some("127.0.0.1".to_owned()),
            Some(19999),
        )
        .expect("load partial config");
        assert_eq!(
            fs::read_to_string(&path).expect("file remains"),
            partial,
            "existing file bytes must not be rewritten"
        );
        assert_eq!(store.values().log_level, LogLevel::Debug);
        assert_eq!(store.values().admin_port, 19443);
        assert_eq!(
            store.values().admin_bind,
            "0.0.0.0",
            "missing field filled with default"
        );
        assert_eq!(store.values().metrics_interval_seconds, 10);
        assert_eq!(store.effective_admin_bind(), "127.0.0.1");
        assert_eq!(store.effective_admin_port(), 19999);
        assert_eq!(store.pending_restart(), vec!["adminBind", "adminPort"]);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("unknownFutureKey"));
        let settings = store.metrics_settings();
        assert!(settings.enabled);
        assert_eq!(settings.interval_seconds, 10);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_server_json_fails_without_overwriting_file() {
        let dir = temp_dir("invalid");
        let path = dir.join(SERVER_JSON_FILE);
        for bad in [
            "{not json",
            r#"[1,2,3]"#,
            r#"{"logLevel":"verbose"}"#,
            r#"{"metricsIntervalSeconds":0}"#,
            r#"{"adminBind":"localhost"}"#,
            r#"{"tlsCertFile":"only-cert.pem"}"#,
            r#"{"adminPort":"9443"}"#,
        ] {
            fs::write(&path, bad).expect("seed invalid config");
            let error = ConfigStore::load_or_initialize(&dir, dir.join("static"), None, None)
                .err()
                .expect("invalid server.json must fail startup");
            assert!(
                matches!(error, ConfigError::Invalid(_)),
                "bad={bad} error={error:?}"
            );
            assert_eq!(
                fs::read_to_string(&path).expect("file remains"),
                bad,
                "invalid file must not be overwritten"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[derive(Default)]
    struct MockEffects {
        ports: std::sync::Mutex<Vec<u16>>,
        log_levels: std::sync::Mutex<Vec<LogLevel>>,
        metrics_notifies: std::sync::atomic::AtomicUsize,
        audit_events: std::sync::Mutex<Vec<ConfigUpdateEvent>>,
        fail_audit: std::sync::atomic::AtomicBool,
        fail_log: std::sync::atomic::AtomicBool,
    }

    impl ConfigEffects for MockEffects {
        fn instance_ports(&self) -> Vec<u16> {
            self.ports
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }

        fn apply_log_level(&self, level: LogLevel) -> Result<(), String> {
            self.log_levels
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(level);
            if self.fail_log.load(std::sync::atomic::Ordering::Relaxed) {
                Err("mock log reload failed".to_owned())
            } else {
                Ok(())
            }
        }

        fn notify_metrics_changed(&self) {
            self.metrics_notifies
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }

        fn record_config_update<'a>(
            &'a self,
            event: ConfigUpdateEvent,
        ) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async move {
                if self.fail_audit.load(std::sync::atomic::Ordering::Relaxed) {
                    return Err("mock audit failed".to_owned());
                }
                self.audit_events
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(event);
                Ok(())
            })
        }
    }

    fn wp10_store(label: &str) -> (PathBuf, ConfigStore, Arc<MockEffects>) {
        let dir = std::env::temp_dir().join(format!(
            "httpx-wp10-config-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("temp config dir");
        let store = ConfigStore::new_for_runtime(
            ServerConfig::default(),
            dir.clone(),
            dir.join("web-out"),
            None,
            None,
        );
        let effects = Arc::new(MockEffects::default());
        store.set_effects(effects.clone());
        (dir, store, effects)
    }

    #[tokio::test]
    async fn patch_rejects_unknown_readonly_type_range_and_collects_all_errors_without_side_effects(
    ) {
        let (dir, store, effects) = wp10_store("validation");
        let actor = "admin";
        let cases: Vec<(Value, Vec<&str>)> = vec![
            (json!({"unknownField": 1}), vec!["unknownField"]),
            (json!({"dataDir": "C:/x"}), vec!["dataDir"]),
            (json!({"staticDir": "x"}), vec!["staticDir"]),
            (json!({"version": "1"}), vec!["version"]),
            (
                json!({"sessionTtlSeconds": "10"}),
                vec!["sessionTtlSeconds"],
            ),
            (
                json!({"sessionTtlSeconds": 10.5}),
                vec!["sessionTtlSeconds"],
            ),
            (json!({"sessionTtlSeconds": 9}), vec!["sessionTtlSeconds"]),
            (
                json!({"sessionTtlSeconds": 604801}),
                vec!["sessionTtlSeconds"],
            ),
            (json!({"logLevel": "INFO"}), vec!["logLevel"]),
            (json!({"metricsEnabled": 1}), vec!["metricsEnabled"]),
            (
                json!({"metricsIntervalSeconds": 0}),
                vec!["metricsIntervalSeconds"],
            ),
            (json!({"metricsMaxIps": 1_000_001}), vec!["metricsMaxIps"]),
            (json!({"adminBind": "localhost"}), vec!["adminBind"]),
            (json!({"adminPort": 0}), vec!["adminPort"]),
            (
                json!({"logLevel": "verbose", "metricsIntervalSeconds": 0, "tlsCertFile": "only.pem"}),
                vec!["logLevel", "metricsIntervalSeconds"],
            ),
        ];
        for (body, expected_fields) in cases {
            let error = store
                .patch(&body, actor, "127.0.0.1")
                .await
                .expect_err("invalid patch must fail");
            assert_eq!(error.status, 422, "body={body} error={error:?}");
            assert_eq!(error.code, "VALIDATION_FAILED", "body={body}");
            for field in expected_fields {
                assert!(
                    error.details.iter().any(|detail| detail.field == field),
                    "body={body} missing field {field}: {:?}",
                    error.details
                );
            }
        }
        assert_eq!(store.values(), ServerConfig::default());
        assert!(effects
            .audit_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty());
        assert!(
            !dir.join(SERVER_JSON_FILE).exists(),
            "failed patches must not write server.json"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn patch_applies_all_fields_persists_hooks_pending_restart_and_noop() {
        let (dir, store, effects) = wp10_store("apply");
        let path = dir.join(SERVER_JSON_FILE);
        let body = json!({
            "sessionTtlSeconds": 120,
            "logLevel": "debug",
            "logRetentionDays": 30,
            "auditRetentionDays": 60,
            "metricsEnabled": false,
            "metricsIntervalSeconds": 5,
            "metricsRetentionDays": 14,
            "metricsMaxIps": 500,
            "metricsMaxPaths": 100,
            "metricsStoreTopIps": 10,
            "metricsStoreTopPaths": 20,
            "adminBind": "127.0.0.1",
            "adminPort": 9555
        });
        let view = store
            .patch(&body, "admin", "127.0.0.1")
            .await
            .expect("valid patch");
        assert_eq!(view.values.session_ttl_seconds, 120);
        assert_eq!(view.values.log_level, LogLevel::Debug);
        assert_eq!(view.values.log_retention_days, 30);
        assert_eq!(view.values.audit_retention_days, 60);
        assert!(!view.values.metrics_enabled);
        assert_eq!(view.values.metrics_interval_seconds, 5);
        assert_eq!(view.values.metrics_retention_days, 14);
        assert_eq!(view.values.metrics_max_ips, 500);
        assert_eq!(view.values.metrics_max_paths, 100);
        assert_eq!(view.values.metrics_store_top_ips, 10);
        assert_eq!(view.values.metrics_store_top_paths, 20);
        assert_eq!(view.values.admin_bind, "127.0.0.1");
        assert_eq!(view.values.admin_port, 9555);
        assert_eq!(
            view.effective.admin_bind, "0.0.0.0",
            "restart field effective unchanged"
        );
        assert_eq!(
            view.effective.admin_port, 9443,
            "restart field effective unchanged"
        );
        assert_eq!(view.effective.session_ttl_seconds, 120);
        assert_eq!(view.effective.log_level, LogLevel::Debug);
        assert_eq!(view.pending_restart, vec!["adminBind", "adminPort"]);
        assert_eq!(view.apply_mode.admin_port, "restart");
        assert_eq!(view.apply_mode.log_level, "hot");
        assert_eq!(view.read_only.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(view.read_only.data_dir, dir.display().to_string());
        assert_eq!(
            view.read_only.metrics_db_path,
            dir.join("metrics").join("metrics.db").display().to_string()
        );

        let disk: ServerConfig =
            serde_json::from_str(&fs::read_to_string(&path).expect("server.json"))
                .expect("valid disk json");
        assert_eq!(disk, view.values, "disk persisted full new values");
        assert_eq!(
            effects
                .log_levels
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .as_slice(),
            &[LogLevel::Debug]
        );
        assert_eq!(
            effects
                .metrics_notifies
                .load(std::sync::atomic::Ordering::Relaxed),
            1
        );
        let events = effects
            .audit_events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].changed_fields.len(), 13);
        assert_eq!(events[0].new_values.get("adminPort"), Some(&json!(9555)));
        assert_eq!(events[0].new_values.get("logLevel"), Some(&json!("debug")));
        let audit_draft = events[0].clone().into_draft();
        assert_eq!(audit_draft.action, AuditAction::ConfigUpdate);
        assert_eq!(audit_draft.target, "config");
        assert_eq!(
            audit_draft.detail["changedFields"]
                .as_array()
                .expect("changedFields")
                .len(),
            13
        );

        // Empty / same-value patches: 200, no disk write, no audit, no hooks.
        let bytes_before = fs::read(&path).expect("read server");
        let notifies_before = effects
            .metrics_notifies
            .load(std::sync::atomic::Ordering::Relaxed);
        let noop_view = store
            .patch(&json!({}), "admin", "127.0.0.1")
            .await
            .expect("empty patch");
        assert_eq!(noop_view, view);
        let _ = store
            .patch(
                &json!({"adminPort": 9555, "logLevel": "debug"}),
                "admin",
                "127.0.0.1",
            )
            .await
            .expect("same patch");
        assert_eq!(fs::read(&path).expect("read server"), bytes_before);
        assert_eq!(
            effects
                .metrics_notifies
                .load(std::sync::atomic::Ordering::Relaxed),
            notifies_before
        );
        assert_eq!(
            effects
                .audit_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            1
        );

        // Restart field updated again: values changes, effective/pending recomputed.
        let view = store
            .patch(&json!({"adminPort": 9666}), "admin", "127.0.0.1")
            .await
            .expect("restart patch");
        assert_eq!(view.values.admin_port, 9666);
        assert_eq!(view.effective.admin_port, 9443);
        assert_eq!(view.pending_restart, vec!["adminBind", "adminPort"]);
        assert_eq!(
            effects
                .audit_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            2
        );

        // log reload failure only warns; config still committed and audit still written (2→3).
        effects
            .fail_log
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let view = store
            .patch(&json!({"logLevel": "warn"}), "admin", "127.0.0.1")
            .await
            .expect("log patch with warning");
        assert_eq!(view.values.log_level, LogLevel::Warn);
        assert_eq!(
            effects
                .audit_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            3
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn patch_tls_pem_pair_port_conflict_audit_failure_and_persist_failure() {
        let (dir, store, effects) = wp10_store("tls");
        let path = dir.join(SERVER_JSON_FILE);
        // Generate a real self-signed pair under <dataDir>/tls.
        let _material =
            httpx_tls::load_or_generate_server_tls(None, None, &dir).expect("generate tls pair");
        *effects.ports.lock().unwrap_or_else(PoisonError::into_inner) = vec![20001];

        let error = store
            .patch(&json!({"adminPort": 20001}), "admin", "127.0.0.1")
            .await
            .expect_err("admin port conflict");
        assert_eq!(error.status, 409);
        assert_eq!(error.code, "PORT_CONFLICT");
        assert_eq!(error.details[0].field, "adminPort");

        let error = store
            .patch(
                &json!({"tlsCertFile": "tls/self-signed.crt"}),
                "admin",
                "127.0.0.1",
            )
            .await
            .expect_err("unpaired tls");
        assert_eq!(error.status, 422);
        assert!(error
            .details
            .iter()
            .any(|detail| detail.field == "tlsCertFile"));
        assert!(error
            .details
            .iter()
            .any(|detail| detail.field == "tlsKeyFile"));

        let error = store
            .patch(
                &json!({"tlsCertFile": "missing-cert.pem", "tlsKeyFile": "missing-key.pem"}),
                "admin",
                "127.0.0.1",
            )
            .await
            .expect_err("missing pem pair");
        assert_eq!(error.status, 422);
        assert!(error
            .details
            .iter()
            .any(|detail| detail.field == "tlsCertFile"));
        assert!(error
            .details
            .iter()
            .any(|detail| detail.field == "tlsKeyFile"));
        assert_eq!(
            store.values().tls_cert_file,
            None,
            "failed TLS patch must not commit"
        );

        let view = store
            .patch(
                &json!({"tlsCertFile": "tls/self-signed.crt", "tlsKeyFile": "tls/self-signed.key"}),
                "admin",
                "127.0.0.1",
            )
            .await
            .expect("valid pem pair");
        assert_eq!(
            view.values.tls_cert_file.as_deref(),
            Some("tls/self-signed.crt")
        );
        assert_eq!(
            view.values.tls_key_file.as_deref(),
            Some("tls/self-signed.key")
        );
        assert_eq!(
            view.effective.tls_cert_file, None,
            "runtime effective TLS remains startup self-signed"
        );
        assert_eq!(view.effective.tls_key_file, None);
        assert_eq!(view.pending_restart, vec!["tlsCertFile", "tlsKeyFile"]);
        let disk: ServerConfig =
            serde_json::from_str(&fs::read_to_string(&path).expect("server file")).expect("disk");
        assert_eq!(disk.tls_key_file.as_deref(), Some("tls/self-signed.key"));

        let view = store
            .patch(
                &json!({"tlsCertFile": null, "tlsKeyFile": null}),
                "admin",
                "127.0.0.1",
            )
            .await
            .expect("clear tls pair");
        assert_eq!(view.values.tls_cert_file, None);
        assert_eq!(view.values.tls_key_file, None);
        assert!(
            !view.pending_restart.contains(&"tlsCertFile"),
            "values back to startup effective self-signed"
        );
        assert!(!view.pending_restart.contains(&"tlsKeyFile"));

        // Audit hook failure → 500 after config committed/persisted.
        effects
            .fail_audit
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let error = store
            .patch(&json!({"logLevel": "warn"}), "admin", "127.0.0.1")
            .await
            .expect_err("audit failure");
        assert_eq!(error.status, 500);
        assert_eq!(
            store.values().log_level,
            LogLevel::Warn,
            "config remains committed after audit failure"
        );
        let disk: ServerConfig =
            serde_json::from_str(&fs::read_to_string(&path).expect("server file")).expect("disk");
        assert_eq!(disk.log_level, LogLevel::Warn);
        effects
            .fail_audit
            .store(false, std::sync::atomic::Ordering::Relaxed);

        // Persistence failure → 500, memory unchanged; restore and retry succeeds.
        let before = store.values();
        fs::remove_file(&path).expect("remove server file");
        fs::create_dir_all(path.join("blocking")).expect("blocking dir");
        let error = store
            .patch(&json!({"sessionTtlSeconds": 111}), "admin", "127.0.0.1")
            .await
            .expect_err("persist failure");
        assert_eq!(error.status, 500);
        assert_eq!(
            store.values(),
            before,
            "persist failure must not commit memory"
        );
        fs::remove_dir_all(&path).expect("unblock path");
        let view = store
            .patch(&json!({"sessionTtlSeconds": 111}), "admin", "127.0.0.1")
            .await
            .expect("retry after restore");
        assert_eq!(view.values.session_ttl_seconds, 111);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn concurrent_hot_patches_are_serialized_without_losing_updates() {
        let (dir, store, effects) = wp10_store("concurrent");
        let body_a = json!({"sessionTtlSeconds": 200});
        let body_b = json!({"logRetentionDays": 21});
        let (a, b) = tokio::join!(
            store.patch(&body_a, "admin", "127.0.0.1"),
            store.patch(&body_b, "admin", "127.0.0.1")
        );
        a.expect("patch a");
        b.expect("patch b");
        let view = store.get_view();
        assert_eq!(view.values.session_ttl_seconds, 200);
        assert_eq!(view.values.log_retention_days, 21);
        assert_eq!(
            effects
                .audit_events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .len(),
            2
        );
        let disk: ServerConfig =
            serde_json::from_str(&fs::read_to_string(dir.join(SERVER_JSON_FILE)).expect("disk"))
                .expect("json");
        assert_eq!(disk.session_ttl_seconds, 200);
        assert_eq!(disk.log_retention_days, 21);
        let _ = fs::remove_dir_all(&dir);
    }
}
