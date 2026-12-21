//! tracing Layer：把结构化日志事件写入 [`LogStore`]（内存环形缓冲 + JSONL 文件层）。
//!
//! 字段映射：`message` → `message`；`instance_id`/`instanceId` → `instanceId`；`request_id`/`requestId`
//! → `requestId`；`client_id`/`clientId` → `clientId`；其它 tracing 字段不落日志（避免意外泄露秘密）。
//! `ts` 由事件发生时刻取 UTC，`module` 为 tracing target；`message` 在 `LogStore::append` 中脱敏。

use std::fmt;

use chrono::Utc;
use tracing::field::{Field, Visit};
use tracing::{Event, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

use super::level::LogLevel;
use super::store::{LogRecord, LogStore};

#[derive(Default)]
struct LogFieldVisitor {
    message: Option<String>,
    instance_id: Option<String>,
    request_id: Option<String>,
    client_id: Option<String>,
}

impl LogFieldVisitor {
    fn record_named(&mut self, field: &Field, value: String) {
        match field.name() {
            "message" => self.message = Some(value),
            "instance_id" | "instanceId" => self.instance_id = Some(value),
            "request_id" | "requestId" => self.request_id = Some(value),
            "client_id" | "clientId" => self.client_id = Some(value),
            _ => {}
        }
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
        let mut visitor = LogFieldVisitor::default();
        event.record(&mut visitor);
        let metadata = event.metadata();
        let record = LogRecord {
            ts: Utc::now(),
            level: LogLevel::from_tracing(*metadata.level()),
            module: metadata.target().to_owned(),
            message: visitor
                .message
                .unwrap_or_else(|| "（无消息文本的日志事件）".to_owned()),
            instance_id: visitor.instance_id,
            request_id: visitor.request_id,
            client_id: visitor.client_id,
            seq: 0,
        };
        self.store.append(record);
    }
}
