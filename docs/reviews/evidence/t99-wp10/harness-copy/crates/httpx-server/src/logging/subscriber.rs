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

use std::io::{self, Write};

use tracing::level_filters::LevelFilter;
use tracing::Metadata;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::reload;
use tracing_subscriber::Registry;

use super::layer::JsonlFileLayer;
use super::level::LogLevel;
use super::redact::redact_sensitive;
use super::store::LogStore;

/// reload Handle 的具体类型（`Registry` 上第一个 layer 即级别过滤层）。
pub type LevelReloadHandle = reload::Handle<LevelFilter, Registry>;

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
        .with_ansi(false);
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
}
