//! tracing Layer：把结构化日志事件写入 [`LogStore`]（内存环形缓冲 + JSONL 文件层）。
//!
//! 字段映射：`message` → `message`；`instance_id`/`instanceId` → `instanceId`；`request_id`/`requestId`
//! → `requestId`；`client_id`/`clientId` → `clientId`；访问事件额外保留 `method`、无 query `path`、
//! `status`、`duration_ms`、`bytes`、`client_ip`、`blocked`、`aborted` 到日志记录/JSONL/API。其它
//! tracing 字段不落日志（避免意外泄露秘密）。`module` 规范化为固定集合（startup/access/auth 等）。

use std::fmt;

use chrono::Utc;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

use super::level::LogLevel;
use super::redact::redact_sensitive;
use super::store::{LogRecord, LogStore};

/// 代理访问事件的消息文本（proxy crate 已有事件约定）。
pub const PROXY_ACCESS_MESSAGE: &str = "proxy access";

/// 把 tracing target/消息规范化为固定日志模块集合（config.md §7.1 / architecture §5.5）。
/// 生产事件映射到 `startup`/`access`/`auth`/`config`/`instance`/`admin` 等；测试 target
/// （含 `::tests`）和非生产测试标签保持原样以避免破坏隔离单测。
pub fn canonical_log_module(target: &str, message: &str) -> String {
    let access = message == PROXY_ACCESS_MESSAGE;
    if target == "proxy" && access {
        return "access".to_owned();
    }
    match target {
        "startup" | "auth" | "config" | "instance" | "tunnel" | "proxy" | "access" | "client"
        | "metrics" | "storage" | "admin" | "audit" => return target.to_owned(),
        "httpx_server::bootstrap" => return "startup".to_owned(),
        "httpx_server::auth::login_guard" | "httpx_server::admin::handlers::auth" => {
            return "auth".to_owned()
        }
        "httpx_server::config_store" => return "config".to_owned(),
        "httpx_server::instances" => return "instance".to_owned(),
        "httpx_server::audit" => return "audit".to_owned(),
        "httpx_server::tls_glue"
        | "httpx_server::admin::router"
        | "httpx_server::admin::handlers::api"
        | "httpx_server::admin::middleware" => return "admin".to_owned(),
        "httpx_server::logging" => return "storage".to_owned(),
        _ => {}
    }
    if target.contains("::tests") || target.ends_with("::tests") {
        return target.to_owned();
    }
    if target.starts_with("httpx_server::logging::") {
        return "storage".to_owned();
    }
    if target.starts_with("httpx_proxy") {
        return if access {
            "access".to_owned()
        } else {
            "proxy".to_owned()
        };
    }
    if target.starts_with("httpx_tunnel") {
        return "tunnel".to_owned();
    }
    if target.starts_with("httpx_metrics") {
        return "metrics".to_owned();
    }
    if target.starts_with("httpx_server::") {
        if target.contains("::auth") {
            return "auth".to_owned();
        }
        if target.contains("config") {
            return "config".to_owned();
        }
        if target.contains("instances") {
            return "instance".to_owned();
        }
        if target.contains("audit") {
            return "audit".to_owned();
        }
        if target.contains("metrics") {
            return "metrics".to_owned();
        }
        return "admin".to_owned();
    }
    target.to_owned()
}

/// 访问路径脱敏/规范化：丢弃 query/fragment（访问日志绝不含 query），过滤控制字符并限制长度。
fn sanitize_access_path(raw: &str) -> String {
    raw.split(['?', '#'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|character| !character.is_control())
        .take(1024)
        .collect()
}

fn sanitize_short_text(raw: &str, max_chars: usize) -> String {
    raw.chars()
        .filter(|character| !character.is_control())
        .take(max_chars)
        .collect()
}

/// 新增安全结构化字段的文本规范化：先按 R-115 脱敏兜底，再过滤控制字符并限制长度。
fn sanitize_structured_text(raw: &str, max_chars: usize) -> String {
    sanitize_short_text(&redact_sensitive(raw), max_chars)
}

/// tracing 对 `Option<T>` 字段可能以 `Some(value)` 形式 Debug 记录；解析数字/布尔前去掉该包装。
fn trace_scalar(raw: &str) -> &str {
    raw.strip_prefix("Some(")
        .and_then(|value| value.strip_suffix(')'))
        .unwrap_or(raw)
}

fn parse_trace_u16(raw: Option<&str>) -> Option<u16> {
    raw.map(trace_scalar).and_then(|value| value.parse().ok())
}

fn parse_trace_u64(raw: Option<&str>) -> Option<u64> {
    raw.map(trace_scalar).and_then(|value| value.parse().ok())
}

fn parse_trace_bool(raw: Option<&str>) -> Option<bool> {
    match raw.map(trace_scalar) {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    }
}

fn clean_text(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

fn push_stdout_text(
    fields: &mut Vec<(&'static str, String)>,
    name: &'static str,
    value: &Option<String>,
) {
    if let Some(value) = value {
        if !value.is_empty() {
            fields.push((name, value.clone()));
        }
    }
}

#[derive(Default)]
struct LogFieldVisitor {
    message: Option<String>,
    instance_id: Option<String>,
    request_id: Option<String>,
    client_id: Option<String>,
    method: Option<String>,
    path: Option<String>,
    status: Option<String>,
    duration_ms: Option<String>,
    bytes: Option<String>,
    client_ip: Option<String>,
    blocked: Option<String>,
    aborted: Option<String>,
    version: Option<String>,
    data_dir: Option<String>,
    static_dir: Option<String>,
    admin_bind: Option<String>,
    admin_port: Option<String>,
    local_addr: Option<String>,
    configured_cert: Option<String>,
    configured_key: Option<String>,
    remote_ip: Option<String>,
    connected_clients: Option<String>,
    port: Option<String>,
    record_count: Option<String>,
    reason: Option<String>,
}

impl LogFieldVisitor {
    fn record_named(&mut self, field: &Field, value: String) {
        match field.name() {
            "message" => self.message = Some(value),
            "instance_id" | "instanceId" => self.instance_id = Some(value),
            "request_id" | "requestId" => self.request_id = Some(value),
            "client_id" | "clientId" => self.client_id = Some(value),
            "method" => self.method = Some(sanitize_short_text(&value, 16)),
            "path" => self.path = Some(sanitize_access_path(&value)),
            "status" => self.status = Some(sanitize_short_text(&value, 8)),
            "duration_ms" | "durationMs" => {
                self.duration_ms = Some(sanitize_short_text(&value, 20))
            }
            "bytes" => self.bytes = Some(sanitize_short_text(&value, 20)),
            "client_ip" | "clientIp" => self.client_ip = Some(sanitize_short_text(&value, 64)),
            "blocked" => self.blocked = Some(sanitize_short_text(&value, 8)),
            "aborted" => self.aborted = Some(sanitize_short_text(&value, 8)),
            // 启动/就绪/关闭、TLS 配置、管理入口监听（仅安全配置值/路径/地址）。
            "version" => self.version = Some(sanitize_structured_text(&value, 32)),
            "data_dir" => self.data_dir = Some(sanitize_structured_text(&value, 1024)),
            "static_dir" => self.static_dir = Some(sanitize_structured_text(&value, 1024)),
            "admin_bind" => self.admin_bind = Some(sanitize_structured_text(&value, 128)),
            "admin_port" => self.admin_port = Some(sanitize_short_text(&value, 20)),
            "local_addr" => self.local_addr = Some(sanitize_structured_text(&value, 128)),
            "configured_cert" => self.configured_cert = Some(sanitize_short_text(&value, 16)),
            "configured_key" => self.configured_key = Some(sanitize_short_text(&value, 16)),
            // 隧道/监听/bans 事件（来源 IP、在线数、端口、记录数、安全原因）。
            "remote_ip" | "remoteIp" => self.remote_ip = Some(sanitize_structured_text(&value, 64)),
            "connected_clients" | "connectedClients" => {
                self.connected_clients = Some(sanitize_short_text(&value, 20))
            }
            "port" => self.port = Some(sanitize_short_text(&value, 10)),
            "record_count" | "recordCount" => {
                self.record_count = Some(sanitize_short_text(&value, 20))
            }
            "reason" => self.reason = Some(sanitize_structured_text(&value, 256)),
            _ => {}
        }
    }

    fn access_message(&self, base: &str) -> String {
        let mut message = base.to_owned();
        let fields = [
            ("method", self.method.as_deref()),
            ("path", self.path.as_deref()),
            ("status", self.status.as_deref()),
            ("duration_ms", self.duration_ms.as_deref()),
            ("bytes", self.bytes.as_deref()),
            ("client_ip", self.client_ip.as_deref()),
            ("blocked", self.blocked.as_deref()),
            ("aborted", self.aborted.as_deref()),
        ];
        for (name, value) in fields {
            if let Some(value) = value {
                if !value.is_empty() {
                    message.push(' ');
                    message.push_str(name);
                    message.push('=');
                    message.push_str(value);
                }
            }
        }
        message
    }

    /// 非 access 事件在 stdout 人类可读行尾追加的安全结构化字段（与 LogRecord/JSONL 字段同名同值）。
    fn stdout_structured_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields: Vec<(&'static str, String)> = Vec::new();
        push_stdout_text(&mut fields, "instanceId", &self.instance_id);
        push_stdout_text(&mut fields, "requestId", &self.request_id);
        push_stdout_text(&mut fields, "clientId", &self.client_id);
        push_stdout_text(&mut fields, "version", &self.version);
        push_stdout_text(&mut fields, "data_dir", &self.data_dir);
        push_stdout_text(&mut fields, "static_dir", &self.static_dir);
        push_stdout_text(&mut fields, "admin_bind", &self.admin_bind);
        if let Some(value) = parse_trace_u16(self.admin_port.as_deref()) {
            fields.push(("admin_port", value.to_string()));
        }
        push_stdout_text(&mut fields, "local_addr", &self.local_addr);
        if let Some(value) = parse_trace_bool(self.configured_cert.as_deref()) {
            fields.push(("configured_cert", value.to_string()));
        }
        if let Some(value) = parse_trace_bool(self.configured_key.as_deref()) {
            fields.push(("configured_key", value.to_string()));
        }
        push_stdout_text(&mut fields, "remote_ip", &self.remote_ip);
        if let Some(value) = parse_trace_u64(self.connected_clients.as_deref()) {
            fields.push(("connected_clients", value.to_string()));
        }
        if let Some(value) = parse_trace_u16(self.port.as_deref()) {
            fields.push(("port", value.to_string()));
        }
        if let Some(value) = parse_trace_u64(self.record_count.as_deref()) {
            fields.push(("record_count", value.to_string()));
        }
        push_stdout_text(&mut fields, "reason", &self.reason);
        fields
    }
}

/// 一次 tracing 事件的规范化结果（canonical module、可读 message 与已捕获字段）；供 stdout
/// 格式化层与 JSONL 层共用，保证两者 module/message/访问字段一致。
pub(crate) struct CapturedLogEvent {
    pub(crate) module: String,
    pub(crate) message: String,
    visitor: LogFieldVisitor,
}

impl CapturedLogEvent {
    /// stdout 行尾追加的安全结构化字段后缀（` key=value ...`）。access 事件的关键字段已在
    /// canonical access message 中（保持原有 stdout 行格式不变），这里返回空串；其它事件输出
    /// 与 API/JSONL 同源的 `instanceId/clientId/version/data_dir/.../reason` 等安全字段。
    pub(crate) fn stdout_field_suffix(&self) -> String {
        if self.module == "access" {
            return String::new();
        }
        let mut suffix = String::new();
        for (name, value) in self.visitor.stdout_structured_fields() {
            suffix.push(' ');
            suffix.push_str(name);
            suffix.push('=');
            suffix.push_str(&value);
        }
        suffix
    }
}

/// 从 tracing Event 提取规范化 module 与可读 message（stdout 与 JSONL 共用）。
pub(crate) fn capture_log_event(event: &Event<'_>) -> CapturedLogEvent {
    let mut visitor = LogFieldVisitor::default();
    event.record(&mut visitor);
    let metadata = event.metadata();
    let raw_message = visitor
        .message
        .clone()
        .unwrap_or_else(|| "（无消息文本的日志事件）".to_owned());
    let module = canonical_log_module(metadata.target(), &raw_message);
    let message = if module == "access" && raw_message == PROXY_ACCESS_MESSAGE {
        visitor.access_message(&raw_message)
    } else {
        raw_message
    };
    CapturedLogEvent {
        module,
        message,
        visitor,
    }
}

impl Visit for LogFieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.record_named(field, format!("{value:?}"));
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        self.record_named(field, value.to_owned());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.record_named(field, value.to_string());
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.record_named(field, value.to_string());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.record_named(field, value.to_string());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.record_named(field, value.to_string());
    }
}

/// JSONL 日志层：每个 tracing 事件追加到 `LogStore`（随后由 writer 线程落盘）。
pub struct JsonlFileLayer {
    store: LogStore,
}

impl JsonlFileLayer {
    /// 以共享日志存储构造层。
    pub fn new(store: LogStore) -> Self {
        Self { store }
    }
}

impl<S: Subscriber> Layer<S> for JsonlFileLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let captured = capture_log_event(event);
        let metadata = event.metadata();
        let CapturedLogEvent {
            module,
            message,
            visitor,
        } = captured;
        let record = LogRecord {
            ts: Utc::now(),
            level: LogLevel::from_tracing(*metadata.level()),
            module,
            message,
            instance_id: visitor.instance_id,
            request_id: visitor.request_id,
            client_id: visitor.client_id,
            method: visitor.method.filter(|value| !value.is_empty()),
            path: visitor.path.filter(|value| !value.is_empty()),
            status: visitor
                .status
                .as_deref()
                .and_then(|value| value.parse::<u16>().ok()),
            duration_ms: visitor
                .duration_ms
                .as_deref()
                .and_then(|value| value.parse::<u64>().ok()),
            bytes: visitor
                .bytes
                .as_deref()
                .and_then(|value| value.parse::<u64>().ok()),
            client_ip: visitor.client_ip.filter(|value| !value.is_empty()),
            blocked: visitor
                .blocked
                .as_deref()
                .and_then(|value| value.parse::<bool>().ok()),
            aborted: visitor
                .aborted
                .as_deref()
                .and_then(|value| value.parse::<bool>().ok()),
            version: clean_text(visitor.version),
            data_dir: clean_text(visitor.data_dir),
            static_dir: clean_text(visitor.static_dir),
            admin_bind: clean_text(visitor.admin_bind),
            admin_port: parse_trace_u16(visitor.admin_port.as_deref()),
            local_addr: clean_text(visitor.local_addr),
            configured_cert: parse_trace_bool(visitor.configured_cert.as_deref()),
            configured_key: parse_trace_bool(visitor.configured_key.as_deref()),
            remote_ip: clean_text(visitor.remote_ip),
            connected_clients: parse_trace_u64(visitor.connected_clients.as_deref()),
            port: parse_trace_u16(visitor.port.as_deref()),
            record_count: parse_trace_u64(visitor.record_count.as_deref()),
            reason: clean_text(visitor.reason),
            seq: 0,
        };
        self.store.append(record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tracing_subscriber::layer::SubscriberExt;

    #[test]
    fn canonical_modules_map_startup_access_auth_and_leave_test_targets() {
        assert_eq!(
            canonical_log_module("httpx_server::bootstrap", "httpx-server 就绪"),
            "startup"
        );
        assert_eq!(canonical_log_module("proxy", "proxy access"), "access");
        assert_eq!(
            canonical_log_module("proxy", "proxy listener started"),
            "proxy"
        );
        assert_eq!(
            canonical_log_module("httpx_server::auth::login_guard", "bans reload"),
            "auth"
        );
        assert_eq!(
            canonical_log_module("httpx_server::config_store", "config"),
            "config"
        );
        assert_eq!(
            canonical_log_module("httpx_server::instances", "instance"),
            "instance"
        );
        assert_eq!(
            canonical_log_module("httpx_server::tls_glue", "tls"),
            "admin"
        );
        assert_eq!(
            canonical_log_module("httpx_server::logging::subscriber::tests", "test"),
            "httpx_server::logging::subscriber::tests"
        );
        assert_eq!(
            canonical_log_module("rotation-test", "test"),
            "rotation-test"
        );
    }

    #[test]
    fn access_path_drops_query_and_fragment_and_visitor_formats_readable_fields() {
        assert_eq!(sanitize_access_path("/ok?a=secret#frag"), "/ok");
        assert_eq!(sanitize_access_path("/blocked"), "/blocked");
        let visitor = LogFieldVisitor {
            method: Some("GET".to_owned()),
            path: Some(sanitize_access_path("/ok?token=hidden")),
            status: Some("200".to_owned()),
            duration_ms: Some("17".to_owned()),
            bytes: Some("10".to_owned()),
            client_ip: Some("127.0.0.1".to_owned()),
            blocked: Some("false".to_owned()),
            aborted: Some("false".to_owned()),
            ..LogFieldVisitor::default()
        };
        let message = visitor.access_message(PROXY_ACCESS_MESSAGE);
        assert_eq!(
            message,
            "proxy access method=GET path=/ok status=200 duration_ms=17 bytes=10 client_ip=127.0.0.1 blocked=false aborted=false"
        );
        assert!(!message.contains("token=hidden"));
    }

    #[test]
    fn access_event_keeps_structured_fields_in_memory_and_file_projection() {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-layer-access-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        let store = LogStore::open(&dir, 64);
        let subscriber = tracing_subscriber::registry().with(JsonlFileLayer::new(store.clone()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(
                target: "proxy",
                instance_id = "inst-access-1",
                method = "GET",
                path = "/ok?secret=query",
                status = 200u64,
                duration_ms = 17u64,
                bytes = 10u64,
                client_ip = "127.0.0.1",
                blocked = false,
                aborted = false,
                "proxy access"
            );
        });
        let result = store
            .query(&super::super::store::LogQuery {
                limit: Some(10),
                ..Default::default()
            })
            .expect("query");
        let item = result.items.first().expect("access record");
        assert_eq!(item.module, "access");
        assert_eq!(item.method.as_deref(), Some("GET"));
        assert_eq!(item.path.as_deref(), Some("/ok"));
        assert_eq!(item.status, Some(200));
        assert_eq!(item.duration_ms, Some(17));
        assert_eq!(item.bytes, Some(10));
        assert_eq!(item.client_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(item.blocked, Some(false));
        assert_eq!(item.aborted, Some(false));
        assert_eq!(item.instance_id.as_deref(), Some("inst-access-1"));
        assert!(item
            .message
            .starts_with("proxy access method=GET path=/ok status=200"));
        assert!(item
            .message
            .contains("duration_ms=17 bytes=10 client_ip=127.0.0.1"));
        assert!(!item.message.contains("secret=query"));
        store.flush();
        store.shutdown();
        let file = std::fs::read_to_string(dir.join("server.log")).expect("server.log");
        let row: serde_json::Value =
            serde_json::from_str(file.lines().next().expect("line")).expect("jsonl");
        assert_eq!(row["module"], "access");
        assert_eq!(row["method"], "GET");
        assert_eq!(row["path"], "/ok");
        assert_eq!(row["status"], 200);
        assert_eq!(row["duration_ms"], 17);
        assert_eq!(row["bytes"], 10);
        assert_eq!(row["client_ip"], "127.0.0.1");
        assert_eq!(row["instanceId"], "inst-access-1");
        assert!(row["message"]
            .as_str()
            .is_some_and(|message| message.contains("method=GET path=/ok")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
