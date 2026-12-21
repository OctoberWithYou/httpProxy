//! 配置存储骨架（`docs/architecture.md` §7.1、`config.md` §3；WP-08 仅启动读取/默认值/有效值）。
//!
//! 启动顺序（architecture §2.3 步骤 3）：读取 `<dataDir>/server.json`；不存在 → 使用内置默认值并在
//! 首次启动时原子写盘；存在但语法/类型/范围非法或 TLS 两字段不成对 → 返回错误使进程退出 1，且
//! **不覆盖**用户文件；缺失字段由 [`ServerConfig`] serde 默认值补齐（内存中，不重写已有文件，保留
//! 用户原始字节）；未知键忽略并经 `warnings` 返回供日志 warn（前向兼容）。完整 PATCH / 热更新 /
//! 动态 `pendingRestart` 由后续 WP-10 在同一 `ConfigStore` 上扩展；本模块提供 `values`/`effective`
//! 只读访问器与 [`ConfigStore::metrics_settings`] 供 WP-08 启动 MetricsService。

use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use chrono::{DateTime, Utc};
use httpx_metrics::MetricsSettings;
use httpx_types::{validate_server_config, LogLevel, ServerConfig, SERVER_WRITABLE_FIELDS};
use serde_json::Value;

use crate::util::atomic_file::{atomic_write, read_to_string, AtomicFileError};

/// `server.json` 文件名。
pub const SERVER_JSON_FILE: &str = "server.json";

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
        }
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
}
