//! tracing subscriber 装配：脱敏后的 stdout fmt 层 + JSONL 文件/内存层 + 可热更新的级别过滤器。
//!
//! 组合：`registry().with(reloadable LevelFilter).with(fmt stdout wrapped by RedactingMakeWriter).with(JsonlFileLayer)`。
//! stdout 的 fmt 层按分块写入；`RedactingMakeWriter` 为每个事件提供 `RedactingLineWriter`，先缓冲
//! **完整行**（遇到 `\n` 才处理；事件结束 Drop 时处理残余），再对整行调用 [`redact_sensitive`] 后写
//! 底层 writer——绝不对 fmt 的分块片段逐块脱敏（避免 `pass` + `word=` 之类的分块绕过）。stdout 与
//! 文件/内存层都执行脱敏兜底，业务代码仍不得把秘密传入 tracing 字段（architecture §10.4/R-115）。
//! `logLevel` 热更新只替换级别过滤器（[`LogLevelHandle::set_level`]），历史已记录事件保留。全局
//! subscriber 每个进程只能安装一次；测试可调用 [`build_subscriber`] / [`init_logging_with_writer`]
//! 配合可捕获 MakeWriter 验证过滤/热切换/脱敏/JSONL 字段。

use std::fmt;
use std::io::{self, Write};

use tracing::level_filters::LevelFilter;
use tracing::{Event, Metadata, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::reload;
use tracing_subscriber::Registry;

use super::layer::{capture_log_event, JsonlFileLayer};
use super::level::LogLevel;
use super::redact::redact_sensitive;
use super::store::LogStore;

/// reload Handle 的具体类型（`Registry` 上第一个 layer 即级别过滤层）。
pub type LevelReloadHandle = reload::Handle<LevelFilter, Registry>;

/// stdout 人类可读格式：UTC 毫秒时间、级别、canonical module（与 API/JSONL 相同映射）与可读
/// message（access 事件含 method/path(无 query)/status/duration_ms/bytes/client_ip/blocked/aborted）。
/// 输出仍由 [`RedactingMakeWriter`] 整行脱敏兜底。
struct CanonicalStdoutFormat;

impl<S, N> FormatEvent<S, N> for CanonicalStdoutFormat
where
    S: Subscriber + for<'lookup> LookupSpan<'lookup>,
    N: for<'writer> FormatFields<'writer> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let metadata = event.metadata();
        let captured = capture_log_event(event);
        let timestamp = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ");
        let structured = captured.stdout_field_suffix();
        writeln!(
            writer,
            "{} {:<5} {}: {}{}",
            timestamp,
            metadata.level(),
            captured.module,
            captured.message,
            structured
        )
    }
}

/// 日志级别热更新句柄（克隆共享同一 reload layer；存入 AppState 供配置热更新/测试使用）。
#[derive(Clone)]
pub struct LogLevelHandle {
    handle: LevelReloadHandle,
}

impl LogLevelHandle {
    /// 将全局过滤级别（stdout 与文件层同时生效）热切换到 `level`。
    pub fn set_level(&self, level: LogLevel) -> Result<(), String> {
        self.handle
            .reload(level.as_level_filter())
            .map_err(|error| format!("日志级别热更新失败: {error}"))
    }
}

/// 日志初始化错误（全局 subscriber 已被安装）。
#[derive(Debug, thiserror::Error)]
pub enum LoggingError {
    /// 本进程已安装过全局 tracing subscriber。
    #[error("全局 tracing subscriber 安装失败: {0}")]
    Install(String),
}

fn redact_line(bytes: &[u8]) -> Vec<u8> {
    let text = String::from_utf8_lossy(bytes);
    redact_sensitive(&text).into_bytes()
}

/// 按完整行缓冲并脱敏的 writer：`write` 只累积字节，遇到 `\n` 才把整行（含换行）交给
/// [`redact_sensitive`] 并写入底层；`flush` 只刷新完整行（不提前输出未完成片段）；Drop 时对残余
/// 不完整行做脱敏兜底后写出。
struct RedactingLineWriter<W: Write> {
    inner: W,
    pending: Vec<u8>,
}

impl<W: Write> RedactingLineWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            pending: Vec::new(),
        }
    }

    fn flush_complete_lines(&mut self) -> io::Result<()> {
        while let Some(position) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=position).collect();
            let redacted = redact_line(&line);
            self.inner.write_all(&redacted)?;
        }
        Ok(())
    }
}

impl<W: Write> Write for RedactingLineWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(buf);
        self.flush_complete_lines()?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flush_complete_lines()?;
        self.inner.flush()
    }
}

impl<W: Write> Drop for RedactingLineWriter<W> {
    fn drop(&mut self) {
        let _ = self.flush_complete_lines();
        if !self.pending.is_empty() {
            let redacted = redact_line(&self.pending);
            self.pending.clear();
            let _ = self.inner.write_all(&redacted);
        }
        let _ = self.inner.flush();
    }
}

/// 包装任意 [`MakeWriter`]，使每个事件 writer 变为按完整行脱敏的 [`RedactingLineWriter`]。
struct RedactingMakeWriter<W> {
    inner: W,
}

impl<W> RedactingMakeWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner }
    }
}

impl<'a, W> MakeWriter<'a> for RedactingMakeWriter<W>
where
    W: MakeWriter<'a>,
{
    type Writer = RedactingLineWriter<W::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingLineWriter::new(self.inner.make_writer())
    }

    fn make_writer_for(&'a self, meta: &Metadata<'_>) -> Self::Writer {
        RedactingLineWriter::new(self.inner.make_writer_for(meta))
    }
}

/// 构造可重载级别的 subscriber 与句柄。`stdout` 为任意 [`MakeWriter`]（生产传 `std::io::stdout`，
/// 测试可传 `std::io::sink` 或内存捕获 writer）；stdout 输出总是经过整行脱敏包装。
pub fn build_subscriber<W>(
    level: LogLevel,
    store: LogStore,
    stdout: W,
) -> (
    impl tracing::Subscriber + Send + Sync + 'static,
    LogLevelHandle,
)
where
    W: for<'writer> MakeWriter<'writer> + Send + Sync + 'static,
{
    let (filter_layer, reload_handle): (reload::Layer<LevelFilter, Registry>, LevelReloadHandle) =
        reload::Layer::new(level.as_level_filter());
    let fmt_layer = tracing_subscriber::fmt::layer()
        .with_writer(RedactingMakeWriter::new(stdout))
        .with_ansi(false)
        .event_format(CanonicalStdoutFormat);
    let subscriber = tracing_subscriber::registry()
        .with(filter_layer)
        .with(fmt_layer)
        .with(JsonlFileLayer::new(store));
    (
        subscriber,
        LogLevelHandle {
            handle: reload_handle,
        },
    )
}

/// 安装进程级全局 subscriber 到指定 stdout writer（stdout fmt 整行脱敏 + JSONL 文件 + 可热更新级别）；
/// 返回级别句柄。生产入口 [`init_logging`] 传 `std::io::stdout`；测试传可捕获 MakeWriter 验证真实
/// 安装路径的 stdout 脱敏。
pub fn init_logging_with_writer<W>(
    level: LogLevel,
    store: LogStore,
    stdout: W,
) -> Result<LogLevelHandle, LoggingError>
where
    W: for<'writer> MakeWriter<'writer> + Send + Sync + 'static,
{
    let (subscriber, handle) = build_subscriber(level, store, stdout);
    tracing::subscriber::set_global_default(subscriber)
        .map_err(|error| LoggingError::Install(error.to_string()))?;
    Ok(handle)
}

/// 安装进程级全局 subscriber（脱敏 stdout fmt + JSONL 文件 + 可热更新级别）；返回级别句柄。
pub fn init_logging(level: LogLevel, store: LogStore) -> Result<LogLevelHandle, LoggingError> {
    init_logging_with_writer(level, store, std::io::stdout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logging::store::{LogQuery, LogStore as QueryStore};
    use serde_json::Value;
    use std::fs;
    use std::sync::{Arc, Mutex, PoisonError};

    #[derive(Clone)]
    struct CaptureBuffer {
        data: Arc<Mutex<Vec<u8>>>,
    }

    impl CaptureBuffer {
        fn new() -> Self {
            Self {
                data: Arc::new(Mutex::new(Vec::new())),
            }
        }

        fn contents(&self) -> String {
            let guard = self.data.lock().unwrap_or_else(PoisonError::into_inner);
            String::from_utf8_lossy(&guard).into_owned()
        }
    }

    struct CaptureWriter {
        data: Arc<Mutex<Vec<u8>>>,
    }

    impl<'a> MakeWriter<'a> for CaptureBuffer {
        type Writer = CaptureWriter;

        fn make_writer(&'a self) -> Self::Writer {
            CaptureWriter {
                data: self.data.clone(),
            }
        }
    }

    impl Write for CaptureWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.data
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn log_level_reload_filters_events_and_jsonl_layer_preserves_fields() {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-logging-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp log dir");
        let store = QueryStore::open(&dir, 100);
        let (subscriber, handle) = build_subscriber(LogLevel::Info, store.clone(), std::io::sink);
        tracing::subscriber::with_default(subscriber, || {
            tracing::debug!("hidden-before-reload");
            tracing::info!(
                instance_id = "inst-1",
                request_id = "req-7",
                "visible-info password=SECRETPW"
            );
            handle.set_level(LogLevel::Debug).expect("reload to debug");
            tracing::debug!("debug-after-reload");
            tracing::warn!("warn-line");
            handle.set_level(LogLevel::Error).expect("reload to error");
            tracing::warn!("hidden-after-error-reload");
            tracing::error!("error-line");
        });
        store.flush();
        let result = store
            .query(&LogQuery::default())
            .expect("query recorded logs");
        let messages: Vec<&str> = result
            .items
            .iter()
            .map(|row| row.message.as_str())
            .collect();
        assert!(
            messages
                .iter()
                .any(|message| message.starts_with("visible-info")),
            "messages={messages:?}"
        );
        assert!(
            messages.contains(&"debug-after-reload"),
            "messages={messages:?}"
        );
        assert!(messages.contains(&"warn-line"), "messages={messages:?}");
        assert!(messages.contains(&"error-line"), "messages={messages:?}");
        assert!(
            !messages
                .iter()
                .any(|message| message.contains("hidden-before-reload")),
            "debug filtered at Info: {messages:?}"
        );
        assert!(
            !messages
                .iter()
                .any(|message| message.contains("hidden-after-error-reload")),
            "warn filtered at Error: {messages:?}"
        );
        assert!(
            !messages.iter().any(|message| message.contains("SECRETPW")),
            "message must be redacted: {messages:?}"
        );
        assert!(
            messages.iter().any(|message| message.contains("***")),
            "redaction marker present: {messages:?}"
        );
        let info = result
            .items
            .iter()
            .find(|row| row.message.starts_with("visible-info"))
            .expect("info record");
        assert_eq!(info.level, LogLevel::Info);
        assert!(
            info.module.ends_with("logging::subscriber::tests"),
            "module={}",
            info.module
        );
        assert_eq!(info.instance_id.as_deref(), Some("inst-1"));
        assert_eq!(info.request_id.as_deref(), Some("req-7"));
        assert!(info.client_id.is_none());

        // JSONL 文件字段：ts/level/module/message + 可选 camelCase 字段；不含 seq；ts 为毫秒 Z。
        let file_text = fs::read_to_string(dir.join("server.log")).expect("server.log readable");
        let lines: Vec<&str> = file_text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        assert!(lines.len() >= 4, "file lines={lines:?}");
        let info_line = lines
            .iter()
            .find_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|value| {
                value["message"]
                    .as_str()
                    .is_some_and(|m| m.starts_with("visible-info"))
            })
            .expect("info JSONL line");
        assert!(info_line["ts"]
            .as_str()
            .is_some_and(|ts| ts.ends_with('Z') && ts.contains('.')));
        assert_eq!(info_line["level"], "info");
        assert!(info_line["module"]
            .as_str()
            .is_some_and(|module| module.ends_with("logging::subscriber::tests")));
        assert_eq!(info_line["instanceId"], "inst-1");
        assert_eq!(info_line["requestId"], "req-7");
        assert!(info_line.get("seq").is_none());
        assert!(info_line.get("clientId").is_none());
        store.shutdown();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn redacting_line_writer_buffers_full_lines_so_split_writes_cannot_bypass() {
        let capture = CaptureBuffer::new();
        {
            let mut writer = RedactingLineWriter::new(CaptureWriter {
                data: capture.data.clone(),
            });
            // 模拟 fmt 层的分块写入：键与值（甚至值本身）被拆成多次 write。
            writer.write_all(b"password=SEC").expect("first fragment");
            assert!(
                capture.contents().is_empty(),
                "incomplete line must not be emitted yet"
            );
            writer
                .write_all(b"RETPW user=alice\nnext line token=\"TOK")
                .expect("second fragment");
            let after_first_line = capture.contents();
            assert!(
                after_first_line.contains("password=*** user=alice"),
                "complete line redacted: {after_first_line}"
            );
            assert!(!after_first_line.contains("SECRETPW"));
            assert!(!after_first_line.contains("next line"));
            assert!(!after_first_line.contains("TOK"));
            writer.write_all(b"ENVALUE\"\n").expect("third fragment");
            // Drop flushes/redacts any residual; here newline already completed line 2.
        }
        let all = capture.contents();
        assert!(!all.contains("TOKENVALUE"), "stdout={all}");
        assert!(
            all.contains("next line token=\"***\""),
            "second line redacted: {all}"
        );
        assert!(all.contains("password=*** user=alice"), "stdout={all}");
    }

    #[test]
    fn stdout_capture_redacts_secrets_for_build_subscriber_and_keeps_plain_text() {
        let store = QueryStore::memory(128);
        let capture = CaptureBuffer::new();
        let (subscriber, _handle) =
            build_subscriber(LogLevel::Info, store.clone(), capture.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!("plain stdout line user=alice");
            tracing::info!("password=SECRETPW");
            tracing::info!(token = "FIELD-TOKEN-SECRET", "token field event");
            tracing::info!("Authorization: Bearer BEARER-SECRET-VALUE");
            tracing::info!("Cookie: sid=COOKIE-SECRET; theme=dark; auth=COOKIE-SECOND");
            tracing::info!("Set-Cookie: sid=SETCOOKIE-SECRET; Path=/; HttpOnly; Secure");
        });
        let stdout = capture.contents();
        let secrets = [
            "SECRETPW",
            "FIELD-TOKEN-SECRET",
            "BEARER-SECRET-VALUE",
            "COOKIE-SECRET",
            "COOKIE-SECOND",
            "SETCOOKIE-SECRET",
        ];
        for secret in secrets {
            assert!(!stdout.contains(secret), "stdout leaked {secret}: {stdout}");
        }
        assert!(
            stdout.contains("plain stdout line user=alice"),
            "plain text must still be printed: {stdout}"
        );
        assert!(
            stdout.contains("***"),
            "redaction markers expected: {stdout}"
        );

        // 内存/JSONL 层同样保存脱敏后的消息（保留并扩展 store 断言）。
        let result = store
            .query(&LogQuery::default())
            .expect("query recorded logs");
        let joined = result
            .items
            .iter()
            .map(|row| row.message.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        for secret in secrets {
            assert!(!joined.contains(secret), "store leaked {secret}: {joined}");
        }
        assert!(joined.contains("plain stdout line user=alice"), "{joined}");
        assert!(joined.contains("***"), "{joined}");
    }

    #[test]
    fn init_logging_with_writer_redacts_global_stdout_secrets() {
        let store = QueryStore::memory(128);
        let capture = CaptureBuffer::new();
        let _handle = init_logging_with_writer(LogLevel::Info, store.clone(), capture.clone())
            .expect("install global subscriber once");
        tracing::info!("global plain stdout line");
        tracing::info!(
            "password=GLOBALPW token=\"GLOBALTOKEN\" Authorization: Bearer GLOBALBEARER Cookie: sid=GLOBALCOOKIE; a=GLOBALCOOKIE2"
        );
        let stdout = capture.contents();
        for secret in [
            "GLOBALPW",
            "GLOBALTOKEN",
            "GLOBALBEARER",
            "GLOBALCOOKIE",
            "GLOBALCOOKIE2",
        ] {
            assert!(
                !stdout.contains(secret),
                "global stdout leaked {secret}: {stdout}"
            );
        }
        assert!(
            stdout.contains("global plain stdout line"),
            "plain global stdout line must remain: {stdout}"
        );
        assert!(
            stdout.contains("***"),
            "global stdout redaction markers: {stdout}"
        );
    }

    #[test]
    fn stdout_capture_uses_canonical_modules_and_matches_store_for_access_auth_debug_config_instance(
    ) {
        let store = QueryStore::memory(128);
        let capture = CaptureBuffer::new();
        let (subscriber, handle) = build_subscriber(LogLevel::Info, store.clone(), capture.clone());
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "httpx_server::bootstrap", "httpx-server 就绪");
            tracing::info!(target: "auth", "admin login success username=admin client_ip=127.0.0.1");
            tracing::warn!(
                target: "auth",
                "admin login failed username=admin client_ip=127.0.0.1 failed_count=1 remaining=4 password=SECRETPW"
            );
            handle.set_level(LogLevel::Debug).expect("debug reload");
            tracing::debug!(target: "auth", "admin login attempt username=admin client_ip=127.0.0.1");
            tracing::info!(
                target: "proxy",
                instance_id = "inst-1",
                method = "GET",
                path = "/ok?secret=query",
                status = 200u64,
                duration_ms = 18u64,
                bytes = 9u64,
                client_ip = "127.0.0.1",
                blocked = false,
                aborted = false,
                "proxy access"
            );
            tracing::info!(
                target: "proxy",
                instance_id = "inst-1",
                method = "GET",
                path = "/blocked?x=1",
                status = 403u64,
                duration_ms = 0u64,
                bytes = 25u64,
                client_ip = "127.0.0.1",
                blocked = true,
                aborted = false,
                "proxy access"
            );
            tracing::info!(target: "config", "config updated changed_fields=logLevel");
            tracing::info!(
                target: "instance",
                instance_id = "inst-1",
                "instance event action=instance.start result=success"
            );
        });
        let stdout = capture.contents();
        assert!(
            stdout.contains(" startup: httpx-server 就绪"),
            "stdout={stdout}"
        );
        assert!(
            !stdout.contains("httpx_server::bootstrap"),
            "stdout={stdout}"
        );
        assert!(
            stdout.contains(" auth: admin login success username=admin client_ip=127.0.0.1"),
            "stdout={stdout}"
        );
        assert!(stdout.contains("WARN  auth: admin login failed username=admin client_ip=127.0.0.1 failed_count=1 remaining=4"), "stdout={stdout}");
        assert!(
            stdout.contains("DEBUG auth: admin login attempt username=admin client_ip=127.0.0.1"),
            "stdout={stdout}"
        );
        assert!(stdout.contains(" access: proxy access method=GET path=/ok status=200 duration_ms=18 bytes=9 client_ip=127.0.0.1 blocked=false aborted=false"), "stdout={stdout}");
        assert!(stdout.contains(" access: proxy access method=GET path=/blocked status=403 duration_ms=0 bytes=25 client_ip=127.0.0.1 blocked=true aborted=false"), "stdout={stdout}");
        assert!(!stdout.contains("proxy: proxy access"), "stdout={stdout}");
        assert!(
            !stdout.contains("secret=query") && !stdout.contains("?x=1"),
            "stdout={stdout}"
        );
        assert!(!stdout.contains("SECRETPW"), "stdout must redact: {stdout}");
        assert!(
            stdout.contains(" config: config updated changed_fields=logLevel"),
            "stdout={stdout}"
        );
        assert!(
            stdout.contains(" instance: instance event action=instance.start result=success"),
            "stdout={stdout}"
        );

        let result = store.query(&LogQuery::default()).expect("query store");
        let modules: std::collections::BTreeSet<&str> =
            result.items.iter().map(|row| row.module.as_str()).collect();
        assert_eq!(
            modules.into_iter().collect::<Vec<_>>(),
            vec!["access", "auth", "config", "instance", "startup"]
        );
        for item in &result.items {
            assert!(
                stdout.contains(&format!(" {}: {}", item.module, item.message)),
                "stdout missing store projection for {:?}: {stdout}",
                item
            );
        }
        let access = result
            .items
            .iter()
            .find(|row| row.module == "access" && row.path.as_deref() == Some("/blocked"))
            .expect("blocked access record");
        assert_eq!(access.status, Some(403));
        assert_eq!(access.blocked, Some(true));
        assert!(result.items.iter().any(|row| row.level == LogLevel::Debug));
    }

    /// F-122-01：非 access 事件的安全结构化字段在 stdout、内存/API 投影与 JSONL 文件三处同源可见
    /// （startup/TLS/监听/就绪/关闭、tunnel 认证/断开 reason/拒绝/监听端口、bans record_count/reason、
    /// 实例成功 instanceId）；敏感字段（password/token/cookie/authorization/body/headers）绝不捕获；
    /// reason 文本经脱敏兜底；既有 access/认证/失败日志格式不回归。
    #[test]
    fn stdout_api_jsonl_share_safe_structured_fields_for_startup_tunnel_bans_and_instance() {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-f122-fields-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp log dir");
        let store = QueryStore::open(&dir, 128);
        let capture = CaptureBuffer::new();
        let (subscriber, _handle) =
            build_subscriber(LogLevel::Info, store.clone(), capture.clone());
        let iid = "11111111-2222-4333-8444-555555555555";
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(
                target: "httpx_server::bootstrap",
                version = "0.1.0",
                data_dir = %"C:\\data\\f122",
                static_dir = %"C:\\static\\f122",
                admin_bind = "127.0.0.1",
                admin_port = 19443u16,
                "httpx-server 启动"
            );
            tracing::info!(
                target: "httpx_server::bootstrap",
                configured_cert = false,
                configured_key = false,
                "TLS 材料已就绪"
            );
            tracing::info!(
                target: "httpx_server::bootstrap",
                local_addr = %"127.0.0.1:19443",
                "管理入口 HTTPS 监听已绑定"
            );
            tracing::info!(
                target: "httpx_server::bootstrap",
                version = "0.1.0",
                data_dir = %"C:\\data\\f122",
                static_dir = %"C:\\static\\f122",
                admin_bind = "127.0.0.1",
                admin_port = 19443u16,
                local_addr = %"127.0.0.1:19443",
                "httpx-server 就绪"
            );
            tracing::info!(
                target: "httpx_server::bootstrap",
                version = "0.1.0",
                data_dir = %"C:\\data\\f122",
                static_dir = %"C:\\static\\f122",
                admin_bind = "127.0.0.1",
                admin_port = 19443u16,
                local_addr = %"127.0.0.1:19443",
                "httpx-server 已关闭"
            );
            tracing::info!(
                target: "tunnel",
                instance_id = %iid,
                port = 19444u16,
                "tunnel listener started"
            );
            tracing::info!(
                target: "tunnel",
                instance_id = %iid,
                client_id = "client-a",
                remote_ip = %"127.0.0.1",
                connected_clients = 1u64,
                "tunnel client authenticated"
            );
            tracing::info!(
                target: "tunnel",
                instance_id = %iid,
                client_id = "client-a",
                remote_ip = %"127.0.0.1",
                connected_clients = 0u64,
                reason = "heartbeat timeout",
                "tunnel client disconnected"
            );
            tracing::warn!(
                target: "tunnel",
                instance_id = %iid,
                remote_ip = %"127.0.0.1",
                reason = %"tunnel authentication failed",
                "tunnel client rejected"
            );
            tracing::info!(
                target: "httpx_server::auth::login_guard",
                record_count = 3u64,
                "bans.json 外部修改已热加载生效"
            );
            tracing::warn!(
                target: "httpx_server::auth::login_guard",
                reason = %"expected value at line 1 column 2",
                "bans.json 非法，保留最近有效状态且不覆盖坏文件"
            );
            tracing::info!(
                target: "instance",
                instance_id = %iid,
                "instance event action=instance.create result=success"
            );
            // Sensitive fields are never in the allowlist and must not reach any channel.
            tracing::info!(
                target: "httpx_server::bootstrap",
                version = "0.1.0",
                password = "SECRETPW",
                token = "SECRETTOKEN",
                cookie = "SECRETCOOKIE",
                authorization = "SECRETBEARER",
                body = "SECRETBODY",
                headers = "SECRETHEADERS",
                "startup sensitive probe"
            );
            tracing::warn!(
                target: "tunnel",
                instance_id = %iid,
                reason = %"password=SECRET-IN-REASON",
                "tunnel client rejected"
            );
        });
        store.flush();
        let result = store
            .query(&LogQuery {
                limit: Some(200),
                ..LogQuery::default()
            })
            .expect("query recorded logs");
        let find = |module: &str, message: &str| {
            result
                .items
                .iter()
                .find(|row| row.module == module && row.message == message)
                .unwrap_or_else(|| panic!("missing record {module}/{message}"))
        };

        let startup = find("startup", "httpx-server 启动");
        assert_eq!(startup.version.as_deref(), Some("0.1.0"));
        assert_eq!(startup.data_dir.as_deref(), Some("C:\\data\\f122"));
        assert_eq!(startup.static_dir.as_deref(), Some("C:\\static\\f122"));
        assert_eq!(startup.admin_bind.as_deref(), Some("127.0.0.1"));
        assert_eq!(startup.admin_port, Some(19443));
        assert!(startup.local_addr.is_none());
        let tls = find("startup", "TLS 材料已就绪");
        assert_eq!(tls.configured_cert, Some(false));
        assert_eq!(tls.configured_key, Some(false));
        let listener = find("startup", "管理入口 HTTPS 监听已绑定");
        assert_eq!(listener.local_addr.as_deref(), Some("127.0.0.1:19443"));
        for message in ["httpx-server 就绪", "httpx-server 已关闭"] {
            let row = find("startup", message);
            assert_eq!(row.version.as_deref(), Some("0.1.0"), "{message}");
            assert_eq!(row.data_dir.as_deref(), Some("C:\\data\\f122"), "{message}");
            assert_eq!(
                row.static_dir.as_deref(),
                Some("C:\\static\\f122"),
                "{message}"
            );
            assert_eq!(row.admin_bind.as_deref(), Some("127.0.0.1"), "{message}");
            assert_eq!(row.admin_port, Some(19443), "{message}");
            assert_eq!(
                row.local_addr.as_deref(),
                Some("127.0.0.1:19443"),
                "{message}"
            );
        }
        let tunnel_started = find("tunnel", "tunnel listener started");
        assert_eq!(tunnel_started.instance_id.as_deref(), Some(iid));
        assert_eq!(tunnel_started.port, Some(19444));
        let authenticated = find("tunnel", "tunnel client authenticated");
        assert_eq!(authenticated.instance_id.as_deref(), Some(iid));
        assert_eq!(authenticated.client_id.as_deref(), Some("client-a"));
        assert_eq!(authenticated.remote_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(authenticated.connected_clients, Some(1));
        assert!(authenticated.reason.is_none());
        let disconnected = find("tunnel", "tunnel client disconnected");
        assert_eq!(disconnected.instance_id.as_deref(), Some(iid));
        assert_eq!(disconnected.client_id.as_deref(), Some("client-a"));
        assert_eq!(disconnected.remote_ip.as_deref(), Some("127.0.0.1"));
        assert_eq!(disconnected.connected_clients, Some(0));
        assert_eq!(disconnected.reason.as_deref(), Some("heartbeat timeout"));
        let rejected = result
            .items
            .iter()
            .find(|row| {
                row.module == "tunnel"
                    && row.message == "tunnel client rejected"
                    && row.reason.as_deref() == Some("tunnel authentication failed")
            })
            .expect("rejected record");
        assert_eq!(rejected.instance_id.as_deref(), Some(iid));
        assert_eq!(rejected.remote_ip.as_deref(), Some("127.0.0.1"));
        assert!(rejected.client_id.is_none());
        assert!(rejected.connected_clients.is_none());
        let bans_ok = find("auth", "bans.json 外部修改已热加载生效");
        assert_eq!(bans_ok.record_count, Some(3));
        assert!(bans_ok.reason.is_none());
        let bans_bad = find("auth", "bans.json 非法，保留最近有效状态且不覆盖坏文件");
        assert!(bans_bad.record_count.is_none());
        assert_eq!(
            bans_bad.reason.as_deref(),
            Some("expected value at line 1 column 2")
        );
        let instance = find(
            "instance",
            "instance event action=instance.create result=success",
        );
        assert_eq!(instance.instance_id.as_deref(), Some(iid));
        let sensitive = find("startup", "startup sensitive probe");
        assert_eq!(sensitive.version.as_deref(), Some("0.1.0"));
        assert!(sensitive.client_id.is_none() && sensitive.reason.is_none());
        let redacted_reason = result
            .items
            .iter()
            .find(|row| {
                row.module == "tunnel"
                    && row.message == "tunnel client rejected"
                    && row.reason.as_deref() != Some("tunnel authentication failed")
            })
            .expect("redacted rejected record");
        let redacted_reason_text = redacted_reason
            .reason
            .as_deref()
            .expect("redacted reason present");
        assert!(
            redacted_reason_text.contains("***")
                && !redacted_reason_text.contains("SECRET-IN-REASON"),
            "reason={redacted_reason_text}"
        );

        // stdout：非 access 行尾追加与 API/JSONL 同名的安全字段；无 legacy target、无敏感值。
        let stdout = capture.contents();
        for expected in [
            " startup: httpx-server 启动 version=0.1.0 data_dir=C:\\data\\f122 static_dir=C:\\static\\f122 admin_bind=127.0.0.1 admin_port=19443",
            " startup: TLS 材料已就绪 configured_cert=false configured_key=false",
            " startup: 管理入口 HTTPS 监听已绑定 local_addr=127.0.0.1:19443",
            " startup: httpx-server 就绪 version=0.1.0 data_dir=C:\\data\\f122 static_dir=C:\\static\\f122 admin_bind=127.0.0.1 admin_port=19443 local_addr=127.0.0.1:19443",
            " startup: httpx-server 已关闭 version=0.1.0 data_dir=C:\\data\\f122 static_dir=C:\\static\\f122 admin_bind=127.0.0.1 admin_port=19443 local_addr=127.0.0.1:19443",
            " tunnel: tunnel listener started instanceId=11111111-2222-4333-8444-555555555555 port=19444",
            " tunnel: tunnel client authenticated instanceId=11111111-2222-4333-8444-555555555555 clientId=client-a remote_ip=127.0.0.1 connected_clients=1",
            " tunnel: tunnel client disconnected instanceId=11111111-2222-4333-8444-555555555555 clientId=client-a remote_ip=127.0.0.1 connected_clients=0 reason=heartbeat timeout",
            " tunnel: tunnel client rejected instanceId=11111111-2222-4333-8444-555555555555 remote_ip=127.0.0.1 reason=tunnel authentication failed",
            " auth: bans.json 外部修改已热加载生效 record_count=3",
            " auth: bans.json 非法，保留最近有效状态且不覆盖坏文件 reason=expected value at line 1 column 2",
            " instance: instance event action=instance.create result=success instanceId=11111111-2222-4333-8444-555555555555",
        ] {
            assert!(stdout.contains(expected), "stdout missing `{expected}`:\n{stdout}");
        }
        assert!(!stdout.contains("httpx_server::bootstrap"), "{stdout}");
        assert!(
            !stdout.contains("httpx_server::auth::login_guard"),
            "{stdout}"
        );
        for secret in [
            "SECRETPW",
            "SECRETTOKEN",
            "SECRETCOOKIE",
            "SECRETBEARER",
            "SECRETBODY",
            "SECRETHEADERS",
            "SECRET-IN-REASON",
        ] {
            assert!(!stdout.contains(secret), "stdout leaked {secret}: {stdout}");
        }
        for item in &result.items {
            assert!(
                stdout.contains(&format!(" {}: {}", item.module, item.message)),
                "stdout missing module/message for API projection: {stdout}"
            );
        }
        let api_text = serde_json::to_string(&result.items).expect("api json");
        assert!(
            !api_text.contains("SECRET"),
            "api leaked secrets: {api_text}"
        );

        // JSONL file：字段名/类型与内存投影一致（camel/显式 rename；数字/布尔为 JSON 原始类型）。
        let file_text = fs::read_to_string(dir.join("server.log")).expect("server.log readable");
        let rows: Vec<Value> = file_text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Value>(line).expect("jsonl row"))
            .collect();
        let file_row = |module: &str, message: &str| {
            rows.iter()
                .find(|row| row["module"] == module && row["message"] == message)
                .unwrap_or_else(|| panic!("missing jsonl row {module}/{message}"))
        };
        let file_startup = file_row("startup", "httpx-server 启动");
        assert_eq!(file_startup["version"], "0.1.0");
        assert_eq!(file_startup["data_dir"], "C:\\data\\f122");
        assert_eq!(file_startup["static_dir"], "C:\\static\\f122");
        assert_eq!(file_startup["admin_bind"], "127.0.0.1");
        assert_eq!(file_startup["admin_port"], 19443);
        assert!(file_startup.get("local_addr").is_none());
        let file_closed = file_row("startup", "httpx-server 已关闭");
        assert_eq!(file_closed["version"], "0.1.0");
        assert_eq!(file_closed["data_dir"], "C:\\data\\f122");
        assert_eq!(file_closed["admin_port"], 19443);
        assert_eq!(file_closed["local_addr"], "127.0.0.1:19443");
        let file_tls = file_row("startup", "TLS 材料已就绪");
        assert_eq!(file_tls["configured_cert"], false);
        assert_eq!(file_tls["configured_key"], false);
        let file_auth = file_row("tunnel", "tunnel client authenticated");
        assert_eq!(file_auth["instanceId"], iid);
        assert_eq!(file_auth["clientId"], "client-a");
        assert_eq!(file_auth["remote_ip"], "127.0.0.1");
        assert_eq!(file_auth["connected_clients"], 1);
        let file_disc = file_row("tunnel", "tunnel client disconnected");
        assert_eq!(file_disc["instanceId"], iid);
        assert_eq!(file_disc["clientId"], "client-a");
        assert_eq!(file_disc["connected_clients"], 0);
        assert_eq!(file_disc["reason"], "heartbeat timeout");
        let file_rej = rows
            .iter()
            .find(|row| {
                row["module"] == "tunnel"
                    && row["message"] == "tunnel client rejected"
                    && row["reason"] == "tunnel authentication failed"
            })
            .expect("jsonl rejected row");
        assert_eq!(file_rej["instanceId"], iid);
        assert_eq!(file_rej["remote_ip"], "127.0.0.1");
        let file_port = file_row("tunnel", "tunnel listener started");
        assert_eq!(file_port["port"], 19444);
        let file_bans = file_row("auth", "bans.json 外部修改已热加载生效");
        assert_eq!(file_bans["record_count"], 3);
        let file_bans_bad = file_row("auth", "bans.json 非法，保留最近有效状态且不覆盖坏文件");
        assert_eq!(file_bans_bad["reason"], "expected value at line 1 column 2");
        let file_instance = file_row(
            "instance",
            "instance event action=instance.create result=success",
        );
        assert_eq!(file_instance["instanceId"], iid);
        assert!(
            !file_text.contains("SECRET"),
            "jsonl leaked secrets: {file_text}"
        );
        store.shutdown();
        let _ = fs::remove_dir_all(&dir);
    }
}
