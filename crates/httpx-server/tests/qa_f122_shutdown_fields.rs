//! F-122-01 关闭日志字段真实集成测试（独立测试进程）：安装与生产 `init_logging_with_writer`
//! 相同的全局 tracing subscriber（stdout 捕获 + LogStore 内存/JSONL 文件层），调用真实
//! `shutdown_ordered(..., ShutdownLogContext)`，断言最终 `httpx-server 已关闭` 在 stdout、内存
//! 投影（`/api/logs` 同源）与 `logs/server.log` 三处均携带 version/data_dir/static_dir/
//! admin_bind/admin_port/local_addr（R-117），且不泄漏秘密。仅 debug 目标。

use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use httpx_metrics::{MetricsService, MetricsSettings};
use httpx_server::bootstrap::{shutdown_ordered, ShutdownLogContext};
use httpx_server::logging::{init_logging_with_writer, LogLevel, LogQuery, LogStore};
use httpx_server::state::SERVER_VERSION;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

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

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for CaptureBuffer {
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shutdown_closed_log_carries_version_data_dir_admin_address_in_stdout_memory_and_jsonl() {
    let dir = std::env::temp_dir().join(format!("httpx-f122-shutdown-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let store = LogStore::open(dir.join("logs"), 64);
    let capture = CaptureBuffer::new();
    let _handle = init_logging_with_writer(LogLevel::Info, store.clone(), capture.clone())
        .expect("install global subscriber once");

    let metrics_cancel = CancellationToken::new();
    let metrics = Arc::new(MetricsService::start(
        || MetricsSettings {
            enabled: false,
            interval_seconds: 1,
            ..MetricsSettings::default()
        },
        dir.join("metrics.db"),
        metrics_cancel.child_token(),
    ));
    let listener_cancel = CancellationToken::new();
    let retention_cancel = CancellationToken::new();
    let retention_token = retention_cancel.clone();
    let retention_task = tokio::spawn(async move {
        retention_token.cancelled().await;
    });
    let data_dir_text = "D:\\data\\f122-shutdown";
    let static_dir_text = "D:\\static\\f122-out";
    let log_context = ShutdownLogContext {
        version: SERVER_VERSION,
        data_dir: data_dir_text.to_owned(),
        static_dir: static_dir_text.to_owned(),
        admin_bind: "127.0.0.1".to_owned(),
        admin_port: 19443,
        local_addr: "127.0.0.1:19443".to_owned(),
    };
    tokio::time::timeout(
        Duration::from_secs(8),
        shutdown_ordered(
            listener_cancel,
            Vec::new(),
            metrics_cancel,
            metrics,
            retention_cancel,
            retention_task,
            store.clone(),
            log_context,
        ),
    )
    .await
    .expect("real shutdown_ordered must finish within budget");

    // 内存投影（/api/logs 使用同一 LogRecord 序列化）。
    let result = store
        .query(&LogQuery {
            limit: Some(50),
            ..LogQuery::default()
        })
        .expect("query recorded logs");
    let closed = result
        .items
        .iter()
        .find(|row| row.module == "startup" && row.message == "httpx-server 已关闭")
        .expect("closed log record must exist");
    assert_eq!(closed.version.as_deref(), Some(SERVER_VERSION));
    assert_eq!(closed.data_dir.as_deref(), Some(data_dir_text));
    assert_eq!(closed.static_dir.as_deref(), Some(static_dir_text));
    assert_eq!(closed.admin_bind.as_deref(), Some("127.0.0.1"));
    assert_eq!(closed.admin_port, Some(19443));
    assert_eq!(closed.local_addr.as_deref(), Some("127.0.0.1:19443"));

    // stdout：同一事件的人类可读行携带相同安全字段（非 access 行尾 key=value）。
    let stdout = capture.contents();
    let expected = format!(
        " startup: httpx-server 已关闭 version={SERVER_VERSION} data_dir={data_dir_text} static_dir={static_dir_text} admin_bind=127.0.0.1 admin_port=19443 local_addr=127.0.0.1:19443"
    );
    assert!(
        stdout.contains(&expected),
        "stdout missing structured closed line `{expected}`:\n{stdout}"
    );
    assert!(!stdout.contains("httpx_server::bootstrap"), "{stdout}");
    assert!(!stdout.contains("PRIVATE KEY"), "{stdout}");

    // JSONL 文件：与内存投影字段同名同值（数字为 JSON number）。
    let file_text = std::fs::read_to_string(dir.join("logs").join("server.log"))
        .expect("server.log must exist after shutdown flush");
    let closed_row = file_text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("jsonl row"))
        .find(|row| row["module"] == "startup" && row["message"] == "httpx-server 已关闭")
        .expect("closed JSONL row must exist");
    assert_eq!(closed_row["version"], SERVER_VERSION);
    assert_eq!(closed_row["data_dir"], data_dir_text);
    assert_eq!(closed_row["static_dir"], static_dir_text);
    assert_eq!(closed_row["admin_bind"], "127.0.0.1");
    assert_eq!(closed_row["admin_port"], 19443);
    assert_eq!(closed_row["local_addr"], "127.0.0.1:19443");
    assert_eq!(closed_row["level"], "info");

    let _ = std::fs::remove_dir_all(&dir);
    println!("F122_SHUTDOWN_FIELDS_OK stdout+memory+jsonl=true version={SERVER_VERSION}");
}
