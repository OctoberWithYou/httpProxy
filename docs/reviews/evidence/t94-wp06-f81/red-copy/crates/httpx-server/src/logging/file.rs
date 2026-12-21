//! JSONL 日志文件 writer：专用阻塞线程 + 有界通道（8192 条），写前按大小轮转 `server.log`→
//! `server.log.1..10`，每条 flush 使查询立即可见；轮转/历史文件按 `logRetentionDays` 清理（当前
//! `server.log` 永不删除）。通道满时发送方丢弃该行并计数（不阻塞业务），并在告警中说明。

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime};

/// 当前日志文件名（`<dataDir>/logs/server.log`）。
pub const LOG_FILE_NAME: &str = "server.log";
/// 默认单文件轮转阈值：16 MiB。
pub const DEFAULT_MAX_LOG_BYTES: u64 = 16 * 1024 * 1024;
/// 默认最多保留的轮转文件数（`server.log.1..N`）。
pub const DEFAULT_MAX_ROTATED_FILES: usize = 10;
/// 默认日志保留天数（可被配置 `logRetentionDays` 覆盖）。
pub const DEFAULT_LOG_RETENTION_DAYS: u16 = 7;
/// 日志 writer 有界通道容量（architecture §10.4）。
pub const LOG_CHANNEL_CAPACITY: usize = 8192;

/// 轮转参数（测试可用较小阈值验证；生产默认 16 MiB / 10 个）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRotationConfig {
    /// 当前文件大小达到该字节数后，下一次写入前轮转。
    pub max_bytes: u64,
    /// 保留的轮转文件数量上限（`server.log.1..N`）。
    pub max_rotated_files: usize,
}

impl Default for LogRotationConfig {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_LOG_BYTES,
            max_rotated_files: DEFAULT_MAX_ROTATED_FILES,
        }
    }
}

enum WriterMsg {
    Line(String),
    Flush(SyncSender<()>),
    Shutdown(SyncSender<()>),
}

struct WriterHandle {
    sender: SyncSender<WriterMsg>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// 日志文件 writer 句柄（克隆共享同一线程/通道；`flush`/`shutdown` 幂等）。
#[derive(Clone)]
pub struct LogFileWriter {
    inner: Arc<WriterHandle>,
}

impl LogFileWriter {
    /// 创建日志目录并启动 writer 线程（文件以追加方式打开/创建；启动时若不存在则创建）。
    pub fn spawn(log_dir: impl Into<PathBuf>, config: LogRotationConfig) -> io::Result<Self> {
        let log_dir = log_dir.into();
        fs::create_dir_all(&log_dir)?;
        // 启动即确保当前文件存在（空文件也是可查询的日志目录布局）。
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_dir.join(LOG_FILE_NAME))?;
        let (sender, receiver) = mpsc::sync_channel::<WriterMsg>(LOG_CHANNEL_CAPACITY);
        let thread_dir = log_dir.clone();
        let handle = thread::Builder::new()
            .name("httpx-server-log-writer".to_owned())
            .spawn(move || writer_loop(thread_dir, config, receiver))?;
        Ok(Self {
            inner: Arc::new(WriterHandle {
                sender,
                thread: Mutex::new(Some(handle)),
            }),
        })
    }

    /// 非阻塞投递一行（不含换行；writer 会追加 `\n`）。通道满返回 `false`（调用方计 dropped）。
    pub fn try_send_line(&self, line: String) -> bool {
        self.inner.sender.try_send(WriterMsg::Line(line)).is_ok()
    }

    /// 阻塞等待此前已入队的行全部写入并 flush（用于优雅关闭与确定性测试）；通道满/线程退出时
    /// 有界等待，不永久阻塞。
    pub fn flush(&self) {
        let (ack_sender, ack_receiver) = mpsc::sync_channel::<()>(1);
        if self.inner.sender.send(WriterMsg::Flush(ack_sender)).is_ok() {
            let _ = ack_receiver.recv_timeout(Duration::from_secs(5));
        }
    }

    /// 关闭 writer：先排空已入队行（FIFO Shutdown 消息），等待线程退出并 join；幂等。
    pub fn shutdown(&self) {
        let (ack_sender, ack_receiver) = mpsc::sync_channel::<()>(1);
        if self
            .inner
            .sender
            .send(WriterMsg::Shutdown(ack_sender))
            .is_ok()
        {
            let _ = ack_receiver.recv_timeout(Duration::from_secs(5));
        }
        let handle = self
            .inner
            .thread
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(handle) = handle {
            let _ = handle.join();
        }
    }
}

struct OpenLog {
    file: File,
    bytes_written: u64,
}

fn open_current(log_dir: &Path) -> io::Result<OpenLog> {
    let path = log_dir.join(LOG_FILE_NAME);
    let file = OpenOptions::new().create(true).append(true).open(&path)?;
    let bytes_written = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    Ok(OpenLog {
        file,
        bytes_written,
    })
}

fn rotate_current(log_dir: &Path, max_rotated_files: usize) -> io::Result<()> {
    let current = log_dir.join(LOG_FILE_NAME);
    if max_rotated_files == 0 {
        // 不允许保留轮转文件：直接截断当前文件（保持当前日志可写）。
        if current.exists() {
            OpenOptions::new()
                .write(true)
                .truncate(true)
                .open(&current)?;
        }
        return Ok(());
    }
    let oldest = log_dir.join(format!("{LOG_FILE_NAME}.{max_rotated_files}"));
    if oldest.exists() {
        fs::remove_file(&oldest)?;
    }
    for generation in (1..max_rotated_files).rev() {
        let from = log_dir.join(format!("{LOG_FILE_NAME}.{generation}"));
        let to = log_dir.join(format!("{LOG_FILE_NAME}.{}", generation + 1));
        if from.exists() {
            fs::rename(&from, &to)?;
        }
    }
    if current.exists() {
        fs::rename(&current, log_dir.join(format!("{LOG_FILE_NAME}.1")))?;
    }
    Ok(())
}

fn write_one_line(
    state: &mut OpenLog,
    log_dir: &Path,
    config: LogRotationConfig,
    line: &str,
) -> io::Result<()> {
    // architecture §10.4：写前检查当前文件大小 ≥ 阈值 → 轮转；单行可令文件略超阈值，下一行再轮转。
    if config.max_bytes > 0 && state.bytes_written >= config.max_bytes {
        rotate_current(log_dir, config.max_rotated_files)?;
        *state = open_current(log_dir)?;
    }
    state.file.write_all(line.as_bytes())?;
    state.file.write_all(b"\n")?;
    state.file.flush()?;
    state.bytes_written = state.bytes_written.saturating_add(line.len() as u64 + 1);
    Ok(())
}

fn writer_loop(log_dir: PathBuf, config: LogRotationConfig, receiver: Receiver<WriterMsg>) {
    let mut state = open_current(&log_dir).ok();
    while let Ok(message) = receiver.recv() {
        match message {
            WriterMsg::Line(line) => {
                if state.is_none() {
                    // 启动/上次写入失败后重试打开；失败则丢弃该行（内存 LogStore 仍可查询）。
                    state = open_current(&log_dir).ok();
                }
                let Some(open) = state.as_mut() else { continue };
                if let Err(error) = write_one_line(open, &log_dir, config, &line) {
                    // 文件层故障不得导致进程退出；内存缓冲仍保留记录。仅向 stderr 告警一次类信息。
                    eprintln!("httpx-server: 日志写入失败: {error}");
                    state = None;
                }
            }
            WriterMsg::Flush(ack) => {
                if let Some(open) = state.as_mut() {
                    let _ = open.file.flush();
                }
                let _ = ack.send(());
            }
            WriterMsg::Shutdown(ack) => {
                if let Some(open) = state.as_mut() {
                    let _ = open.file.flush();
                }
                let _ = ack.send(());
                break;
            }
        }
    }
}

/// 列出 `log_dir` 中所有日志文件（chronological：最旧轮转 → 较新轮转 → 当前 `server.log`）。
/// 返回 `(generation, path)`，其中 `generation=0` 为当前文件，`1..N` 为轮转文件。
pub fn log_files_chronological(log_dir: &Path) -> Vec<(u32, PathBuf)> {
    let mut rotated: Vec<(u32, PathBuf)> = Vec::new();
    let mut current: Option<PathBuf> = None;
    let Ok(entries) = fs::read_dir(log_dir) else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == LOG_FILE_NAME {
            current = Some(entry.path());
        } else if let Some(suffix) = name.strip_prefix("server.log.") {
            if let Ok(generation) = suffix.parse::<u32>() {
                if generation > 0 {
                    rotated.push((generation, entry.path()));
                }
            }
        }
    }
    // 最旧的是最大编号；依次到 .1；当前文件最后。
    rotated.sort_by_key(|(generation, _)| std::cmp::Reverse(*generation));
    let mut files = rotated;
    if let Some(path) = current {
        files.push((0, path));
    }
    files
}

fn is_rotated_log_file(name: &str) -> bool {
    name.strip_prefix("server.log.")
        .and_then(|suffix| suffix.parse::<u32>().ok())
        .is_some_and(|generation| generation > 0)
}

/// 日志保留期清理（启动时 + 每小时）：仅删除 `server.log.N` 历史/轮转文件中修改时间早于
/// `now - retention_days*86400` 的文件；当前 `server.log` 永不删除。返回删除数量。
pub fn cleanup_rotated_logs(
    log_dir: &Path,
    retention_days: u16,
    now: SystemTime,
) -> io::Result<usize> {
    let retention_seconds = u64::from(retention_days.max(1)) * 86_400;
    let Some(cutoff) = now.checked_sub(Duration::from_secs(retention_seconds)) else {
        return Ok(0);
    };
    let Ok(entries) = fs::read_dir(log_dir) else {
        return Ok(0);
    };
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_rotated_log_file(&name) {
            continue;
        }
        let path = entry.path();
        let Ok(metadata) = fs::metadata(&path) else {
            continue;
        };
        let Ok(modified) = metadata.modified() else {
            continue;
        };
        if modified < cutoff && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}
