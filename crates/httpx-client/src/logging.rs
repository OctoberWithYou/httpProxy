//! 客户端日志：stdout 行格式（UTC 毫秒时间、级别、事件）与令牌脱敏兜底（config.md §6.3、R-61/R-65）。
//!
//! 业务代码本身从不记录令牌、Authorization/Cookie 或请求/响应体；作为纵深防御，`tracing` 的
//! stdout 写入器在**每一整行**落盘前再对令牌明文做一次替换（`***`），包括外部依赖可能输出的
//! 错误文本。日志级别由 `--log-level` 固定设置（不读 `RUST_LOG`，避免环境变量绕过级别约束）。

use std::io::{self, Write};
use std::sync::Arc;

use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::fmt::MakeWriter;

use crate::cli::LogLevel;

/// 对文本做令牌脱敏：把令牌的每一次完整出现替换为固定 `***`（不泄露前缀/长度）。
///
/// 空令牌不替换（避免无限/无意义替换）；调用方不应传入空令牌以外的秘密。
pub fn redact_token(text: &str, token: &str) -> String {
    if token.is_empty() {
        return text.to_owned();
    }
    text.replace(token, "***")
}

/// 逐行缓冲并把完整行交给内部 writer 的脱敏包装器。
///
/// `tracing_subscriber::fmt` 可能把一条日志拆成多次 `write`；按行缓冲确保即使令牌跨 write 边界
/// 也能被完整识别并替换。`flush`/`Drop` 会处理没有换行结尾的残余内容。
pub struct RedactingWriter<W: Write> {
    inner: W,
    token: Arc<str>,
    pending: Vec<u8>,
}

impl<W: Write> RedactingWriter<W> {
    /// 用给定底层 writer 与待脱敏令牌（`Arc<str>` 便于多线程/多次 make_writer 共享）创建。
    pub fn new(inner: W, token: Arc<str>) -> Self {
        Self {
            inner,
            token,
            pending: Vec::with_capacity(256),
        }
    }

    fn emit_line(&mut self, line: &[u8]) -> io::Result<()> {
        let text = String::from_utf8_lossy(line);
        let redacted = redact_token(&text, &self.token);
        self.inner.write_all(redacted.as_bytes())
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(buf);
        while let Some(position) = self.pending.iter().position(|&byte| byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=position).collect();
            self.emit_line(&line)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            let line = std::mem::take(&mut self.pending);
            self.emit_line(&line)?;
        }
        self.inner.flush()
    }
}

impl<W: Write> Drop for RedactingWriter<W> {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

/// `tracing_subscriber::fmt` 的 `MakeWriter`：每次输出到 stdout 时都包装令牌脱敏 writer。
#[derive(Clone)]
pub struct RedactingMakeWriter {
    token: Arc<str>,
}

impl RedactingMakeWriter {
    /// 以给定令牌创建 stdout writer 工厂。
    pub fn new(token: &str) -> Self {
        Self {
            token: Arc::from(token),
        }
    }
}

impl<'a> MakeWriter<'a> for RedactingMakeWriter {
    type Writer = RedactingWriter<io::Stdout>;

    fn make_writer(&'a self) -> Self::Writer {
        RedactingWriter::new(io::stdout(), Arc::clone(&self.token))
    }
}

/// UTC 毫秒时间格式：`YYYY-MM-DDTHH:MM:SS.mmmZ`（例如 `2026-12-21T10:30:00.123Z`）。
pub struct UtcMillisTimer;

impl FormatTime for UtcMillisTimer {
    fn format_time(
        &self,
        writer: &mut tracing_subscriber::fmt::format::Writer<'_>,
    ) -> std::fmt::Result {
        write!(
            writer,
            "{}",
            chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ")
        )
    }
}

/// 初始化全局 `tracing` 订阅者：stdout、关闭 ANSI、UTC 毫秒时间、级别与事件语义、无 target 噪声。
///
/// 返回 `Err` 仅当全局订阅者已被设置（进程内只应由 `main` 初始化一次）。输出行示例：
/// `2026-12-21T10:30:00.123Z  INFO 连接中 server_host=127.0.0.1 server_port=443`。
pub fn init_logging(level: LogLevel, token: &str) -> Result<(), String> {
    tracing_subscriber::fmt()
        .with_writer(RedactingMakeWriter::new(token))
        .with_timer(UtcMillisTimer)
        .with_max_level(level.as_tracing())
        .with_target(false)
        .with_ansi(false)
        .try_init()
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_token_replaces_every_full_occurrence_and_handles_empty_token() {
        let token = "0123456789abcdefSECRET";
        assert_eq!(
            redact_token(&format!("a {token} b {token} c"), token),
            "a *** b *** c"
        );
        assert_eq!(redact_token("unchanged", ""), "unchanged");
        // 仅部分子串不应被当成完整令牌误改；完整令牌一定被替换。
        let partial = "prefix0123456789abcdef";
        assert_eq!(redact_token(partial, token), partial);
    }

    #[test]
    fn redacting_writer_buffers_lines_and_removes_token_split_across_writes() {
        let token: Arc<str> = Arc::from("0123456789abcdefSECRET");
        let mut output = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut output, Arc::clone(&token));
            writer
                .write_all(b"2026-12-21T10:00:00.000Z  INFO token=0123456789ab")
                .expect("first partial write");
            writer
                .write_all(b"cdefSECRET host=example.test\n2026-12-21T10:00:01.000Z  WARN retry\n")
                .expect("second write completes first line and adds second");
            writer.flush().expect("flush");
        }
        let text = String::from_utf8(output).expect("utf8 output");
        assert!(!text.contains(token.as_ref()), "token leaked: {text}");
        assert!(text.contains("token=*** host=example.test"), "{text}");
        assert!(text.contains("WARN retry"), "second line preserved: {text}");
        assert_eq!(text.lines().count(), 2);
    }

    #[test]
    fn redacting_writer_flushes_unterminated_tail_on_drop() {
        let token: Arc<str> = Arc::from("0123456789abcdef");
        let mut output = Vec::new();
        {
            let mut writer = RedactingWriter::new(&mut output, Arc::clone(&token));
            writer
                .write_all(b"tail-without-newline token=0123456789abcdef")
                .expect("write");
        }
        let text = String::from_utf8(output).expect("utf8 output");
        assert_eq!(text, "tail-without-newline token=***");
    }

    #[test]
    fn utc_millis_timer_formats_rfc3339_like_utc_with_millis() {
        let mut buffer = String::new();
        let mut writer = tracing_subscriber::fmt::format::Writer::new(&mut buffer);
        UtcMillisTimer
            .format_time(&mut writer)
            .expect("format time");
        assert!(buffer.ends_with('Z'), "timestamp must be UTC Z: {buffer}");
        assert!(
            buffer.contains('T'),
            "timestamp must be RFC3339-like: {buffer}"
        );
        assert!(
            buffer.contains('.'),
            "timestamp must contain millis: {buffer}"
        );
        let bytes = buffer.as_bytes();
        assert_eq!(bytes.len(), 24, "YYYY-MM-DDTHH:MM:SS.mmmZ length: {buffer}");
    }
}
