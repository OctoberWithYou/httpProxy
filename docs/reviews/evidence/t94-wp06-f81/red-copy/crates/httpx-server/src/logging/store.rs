//! 日志记录模型、内存环形缓冲 [`LogStore`]、查询过滤/游标分页与文件回退（architecture §10.4）。
//!
//! - 写入：每条日志由 tracing JSONL 层构造 [`LogRecord`]（脱敏后）→ `LogStore::append` 同步写入
//!   内存环形缓冲（默认 20,000 条，超出丢最旧）并尽力投递到 [`LogFileWriter`] 有界通道（满则丢弃
//!   并累计 `dropped_lines`，不阻塞业务）；落盘行立即可查（内存优先、同周期 flush）。
//! - 查询：`LogQuery` 支持 `limit`（默认 100，范围 1–500，非法 → `LogQueryError::InvalidLimit`）、
//!   不透明 base64url `cursor`（无效 → `InvalidCursor`）、最低 `level`、大小写不敏感 `q`（message 或
//!   module）、精确 `instanceId`、闭区间 `from/to`。结果按 `(ts, seq)` 降序；当内存候选不足一页时
//!   回退读取轮转文件并与内存合并（按 `(ts, seq)` 去重），保证翻页跨越环形缓冲边界不重不漏。
//! - 脱敏兜底：写入与查询返回前都对 message 调用 [`redact_sensitive`]；业务代码仍不得把秘密传入
//!   日志字段。

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::file::{
    cleanup_rotated_logs, log_files_chronological, LogFileWriter, LogRotationConfig,
};
use super::level::LogLevel;
use super::redact::redact_sensitive;

/// 默认内存环形缓冲容量（最近 20,000 条）。
pub const DEFAULT_LOG_BUFFER_CAPACITY: usize = 20_000;
/// `limit` 默认值。
pub const LOG_LIMIT_DEFAULT: usize = 100;
/// `limit` 最大值。
pub const LOG_LIMIT_MAX: usize = 500;

/// 一条结构化日志记录。JSONL 字段：`ts`（UTC RFC3339 毫秒 + `Z`）、`level`、`module`、`message`，
/// 可选 `instanceId`/`requestId`/`clientId`；`seq` 为进程内/文件顺序号，仅用于排序与游标，不写入文件。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRecord {
    /// 事件时间（UTC；序列化为毫秒固定 3 位 + Z）。
    #[serde(with = "httpx_types::time::rfc3339_millis")]
    pub ts: DateTime<Utc>,
    /// 日志级别。
    pub level: LogLevel,
    /// 模块/目标（tracing `target`）。
    pub module: String,
    /// 已脱敏/待兜底脱敏的消息文本。
    pub message: String,
    /// 可选实例 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    /// 可选请求 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// 可选客户端 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_id: Option<String>,
    /// 单调顺序号（内存/文件记录顺序，用于 `(ts, seq)` 排序与游标；不序列化到 JSONL）。
    #[serde(skip)]
    pub seq: u64,
}

impl LogRecord {
    /// 构造一条当前时刻的日志记录（`seq=0`，由 [`LogStore::append`] 赋值）。
    pub fn now(
        level: LogLevel,
        module: impl Into<String>,
        message: impl Into<String>,
        instance_id: Option<String>,
        request_id: Option<String>,
        client_id: Option<String>,
    ) -> Self {
        Self {
            ts: Utc::now(),
            level,
            module: module.into(),
            message: message.into(),
            instance_id,
            request_id,
            client_id,
            seq: 0,
        }
    }

    fn sort_key(&self) -> (i64, u64) {
        (self.ts.timestamp_millis(), self.seq)
    }
}

/// `/api/logs` 查询条件（已解析的强类型字段；查询参数非法由调用方/查询函数映射 422）。
#[derive(Clone, Debug, Default)]
pub struct LogQuery {
    /// 每页条数；`None` 默认 100；必须 1–500。
    pub limit: Option<usize>,
    /// 上一页返回的 `nextCursor`（不透明 base64url）。
    pub cursor: Option<String>,
    /// 最低级别（返回 >= 该级别）。
    pub level: Option<LogLevel>,
    /// 大小写不敏感子串（message 或 module）。
    pub q: Option<String>,
    /// 精确匹配 `instanceId`（缺失字段视为不匹配）。
    pub instance_id: Option<String>,
    /// 起始时间（含）。
    pub from: Option<DateTime<Utc>>,
    /// 结束时间（含）。
    pub to: Option<DateTime<Utc>>,
}

/// 日志查询参数错误（映射到管理 API 422 `details[].field`）。
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LogQueryError {
    /// `limit` 不在 1–500。
    #[error("limit 必须在 1–500 之间")]
    InvalidLimit,
    /// `cursor` 不是本模块签发的不透明游标。
    #[error("无效的 cursor")]
    InvalidCursor,
}

impl LogQueryError {
    /// 对应查询参数名（`limit` / `cursor`）。
    pub const fn field(&self) -> &'static str {
        match self {
            LogQueryError::InvalidLimit => "limit",
            LogQueryError::InvalidCursor => "cursor",
        }
    }
}

/// 日志查询结果：`items` 按 `(ts, seq)` 降序；`next_cursor` 为 `None` 表示无更旧数据。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogQueryResult {
    /// 当前页记录（message 已经过脱敏兜底）。
    pub items: Vec<LogRecord>,
    /// 下一页游标（base64url；不透明）。
    pub next_cursor: Option<String>,
}

struct LogStoreInner {
    records: Mutex<VecDeque<LogRecord>>,
    capacity: usize,
    next_seq: AtomicU64,
    logs_dir: Option<PathBuf>,
    writer: Option<LogFileWriter>,
    dropped_lines: AtomicU64,
}

/// 日志查询存储句柄（廉价克隆；内存环形缓冲 + 可选 JSONL 文件层）。
#[derive(Clone)]
pub struct LogStore {
    inner: Arc<LogStoreInner>,
}

impl LogStore {
    /// 仅内存的日志存储（测试/嵌入用）；容量至少 1。
    pub fn memory(capacity: usize) -> Self {
        Self::from_parts(None, None, capacity.max(1), Vec::new(), 1)
    }

    /// 打开 `<dataDir>/logs`：加载现有日志尾部到内存缓冲（最近 N 条），启动专用文件 writer 线程
    /// （默认 16 MiB 轮转 / 最多 10 个历史文件）。
    ///
    /// **不做保留期清理**：清理必须由调用方在配置加载后以当前 `logRetentionDays` 调用
    /// [`LogStore::cleanup_retention`]（bootstrap 启动时与每小时任务均如此），绝不能用硬编码默认天数
    /// 在打开阶段先删除日志，否则较大的保留期配置（如 30/365 天）会失效。
    pub fn open(log_dir: impl Into<PathBuf>, capacity: usize) -> Self {
        Self::open_with_rotation(log_dir, capacity, LogRotationConfig::default())
    }

    /// 同 [`LogStore::open`]，可指定轮转参数（测试验证小阈值轮转）。
    pub fn open_with_rotation(
        log_dir: impl Into<PathBuf>,
        capacity: usize,
        rotation: LogRotationConfig,
    ) -> Self {
        let log_dir = log_dir.into();
        let capacity = capacity.max(1);
        let _ = fs::create_dir_all(&log_dir);
        let all_records = read_file_records(&log_dir);
        let total = all_records.len();
        let skip = total.saturating_sub(capacity);
        let tail: Vec<LogRecord> = all_records.into_iter().skip(skip).collect();
        let next_seq = tail.last().map_or(1, |record| record.seq.saturating_add(1));
        let writer = match LogFileWriter::spawn(&log_dir, rotation) {
            Ok(writer) => Some(writer),
            Err(_) => {
                // 文件 writer 失败不阻止启动：内存日志仍可查询；stderr 仅给出一次提示。
                eprintln!("httpx-server: 日志文件 writer 启动失败，仅保留内存缓冲");
                None
            }
        };
        Self::from_parts(Some(log_dir), writer, capacity, tail, next_seq)
    }

    fn from_parts(
        logs_dir: Option<PathBuf>,
        writer: Option<LogFileWriter>,
        capacity: usize,
        records: Vec<LogRecord>,
        next_seq: u64,
    ) -> Self {
        let ring: VecDeque<LogRecord> = records.into_iter().collect();
        Self {
            inner: Arc::new(LogStoreInner {
                records: Mutex::new(ring),
                capacity,
                next_seq: AtomicU64::new(next_seq.max(1)),
                logs_dir,
                writer,
                dropped_lines: AtomicU64::new(0),
            }),
        }
    }

    /// 追加一条日志：对 message 再做一次脱敏兜底，赋 `seq`，写入内存环形缓冲（超容量丢最旧），
    /// 并尽力非阻塞投递 JSONL 行到文件 writer（失败计入 `dropped_lines` 并 stderr 告警，不阻塞）。
    pub fn append(&self, mut record: LogRecord) -> LogRecord {
        record.message = redact_sensitive(&record.message);
        record.seq = self.inner.next_seq.fetch_add(1, Ordering::Relaxed);
        {
            let mut records = self
                .inner
                .records
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            records.push_back(record.clone());
            while records.len() > self.inner.capacity {
                records.pop_front();
            }
        }
        if let Some(writer) = &self.inner.writer {
            match serde_json::to_string(&record) {
                Ok(line) => {
                    if !writer.try_send_line(line) {
                        let dropped = self.inner.dropped_lines.fetch_add(1, Ordering::Relaxed) + 1;
                        if dropped == 1 || dropped.is_multiple_of(1000) {
                            eprintln!("httpx-server: 日志文件队列已满，已丢弃 {dropped} 行（内存缓冲仍可用）");
                        }
                    }
                }
                Err(error) => {
                    let _ = self.inner.dropped_lines.fetch_add(1, Ordering::Relaxed);
                    eprintln!("httpx-server: 日志记录序列化失败: {error}");
                }
            }
        }
        record
    }

    /// 阻塞等待文件 writer 处理完此前已入队行并 flush（优雅关闭/确定性测试）。
    pub fn flush(&self) {
        if let Some(writer) = &self.inner.writer {
            writer.flush();
        }
    }

    /// 关闭文件 writer 线程并 join（幂等；可由任意克隆调用）。
    pub fn shutdown(&self) {
        if let Some(writer) = &self.inner.writer {
            writer.shutdown();
        }
    }

    /// 日志目录（若配置了文件层）。
    pub fn logs_dir(&self) -> Option<&Path> {
        self.inner.logs_dir.as_deref()
    }

    /// 当前内存缓冲记录数。
    pub fn len(&self) -> usize {
        self.inner
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// 当前内存缓冲是否为空。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 因文件 writer 通道满/序列化失败而丢弃的文件日志行数（内存查询不受影响）。
    pub fn dropped_lines(&self) -> u64 {
        self.inner.dropped_lines.load(Ordering::Relaxed)
    }

    /// 执行保留期清理（删除过期轮转文件，不删当前 `server.log`），返回删除数量。
    pub fn cleanup_retention(&self, retention_days: u16, now: SystemTime) -> usize {
        self.inner.logs_dir.as_deref().map_or(0, |dir| {
            cleanup_rotated_logs(dir, retention_days, now).unwrap_or(0)
        })
    }

    /// 查询日志（`GET /api/logs` 的核心逻辑）：见模块文档。校验失败返回 `LogQueryError`；
    /// 返回前对每条 message 再执行一次脱敏兜底。
    pub fn query(&self, query: &LogQuery) -> Result<LogQueryResult, LogQueryError> {
        let limit = query.limit.unwrap_or(LOG_LIMIT_DEFAULT);
        if !(1..=LOG_LIMIT_MAX).contains(&limit) {
            return Err(LogQueryError::InvalidLimit);
        }
        let cursor = query.cursor.as_deref().map(decode_cursor).transpose()?;
        let lower_q = query.q.as_ref().map(|value| value.to_lowercase());

        let memory_snapshot: Vec<LogRecord> = self
            .inner
            .records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect();
        let memory_candidates: Vec<LogRecord> = memory_snapshot
            .iter()
            .filter(|record| record_matches(record, query, lower_q.as_deref(), cursor))
            .cloned()
            .collect();

        // 内存候选不足一页时回退读取文件与内存合并（保证翻页跨环形缓冲边界不重不漏）。
        let mut candidates = if memory_candidates.len() <= limit {
            if let Some(log_dir) = &self.inner.logs_dir {
                // 合并文件与内存时按事件身份去重（ts/level/module/message/ids），内存副本优先：
                // 轮转/保留期会删除旧文件并使文件行号重排，不能仅靠 seq 作为唯一身份。
                let mut memory_counts: HashMap<RecordIdentity, usize> = HashMap::new();
                for record in &memory_snapshot {
                    *memory_counts.entry(record_identity(record)).or_insert(0) += 1;
                }
                let mut merged: Vec<LogRecord> = memory_snapshot.clone();
                for record in read_file_records(log_dir) {
                    let identity = record_identity(&record);
                    let remaining_memory_copies = memory_counts.entry(identity).or_insert(0);
                    if *remaining_memory_copies > 0 {
                        *remaining_memory_copies -= 1;
                    } else {
                        merged.push(record);
                    }
                }
                merged
                    .into_iter()
                    .filter(|record| record_matches(record, query, lower_q.as_deref(), cursor))
                    .collect()
            } else {
                memory_candidates
            }
        } else {
            memory_candidates
        };
        candidates.sort_by_key(|record| std::cmp::Reverse(record.sort_key()));

        let next_cursor = if candidates.len() > limit {
            candidates.get(limit - 1).map(encode_cursor)
        } else {
            None
        };
        candidates.truncate(limit);
        for record in &mut candidates {
            record.message = redact_sensitive(&record.message);
        }
        Ok(LogQueryResult {
            items: candidates,
            next_cursor,
        })
    }
}

fn record_matches(
    record: &LogRecord,
    query: &LogQuery,
    lower_q: Option<&str>,
    cursor: Option<(i64, u64)>,
) -> bool {
    if let Some(minimum) = query.level {
        if record.level < minimum {
            return false;
        }
    }
    if let Some(instance_id) = &query.instance_id {
        if record.instance_id.as_deref() != Some(instance_id.as_str()) {
            return false;
        }
    }
    if let Some(from) = query.from {
        if record.ts < from {
            return false;
        }
    }
    if let Some(to) = query.to {
        if record.ts > to {
            return false;
        }
    }
    if let Some(needle) = lower_q {
        if !record.message.to_lowercase().contains(needle)
            && !record.module.to_lowercase().contains(needle)
        {
            return false;
        }
    }
    if let Some(cursor_key) = cursor {
        if record.sort_key() >= cursor_key {
            return false;
        }
    }
    true
}

fn encode_cursor(record: &LogRecord) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}:{}", record.ts.timestamp_millis(), record.seq))
}

fn decode_cursor(raw: &str) -> Result<(i64, u64), LogQueryError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(raw.as_bytes())
        .map_err(|_| LogQueryError::InvalidCursor)?;
    let text = String::from_utf8(bytes).map_err(|_| LogQueryError::InvalidCursor)?;
    let (ts_text, seq_text) = text.split_once(':').ok_or(LogQueryError::InvalidCursor)?;
    let ts = ts_text
        .parse::<i64>()
        .map_err(|_| LogQueryError::InvalidCursor)?;
    let seq = seq_text
        .parse::<u64>()
        .map_err(|_| LogQueryError::InvalidCursor)?;
    Ok((ts, seq))
}

type RecordIdentity = (
    i64,
    u8,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// 记录身份（用于文件/内存去重）：时间（毫秒）、级别、模块、消息与可选 ID；不包含可重排的 seq。
fn record_identity(record: &LogRecord) -> RecordIdentity {
    (
        record.ts.timestamp_millis(),
        record.level as u8,
        record.module.clone(),
        record.message.clone(),
        record.instance_id.clone(),
        record.request_id.clone(),
        record.client_id.clone(),
    )
}

/// 按时间顺序读取全部日志文件（最旧轮转到当前），逐行解析有效 JSONL 记录；`seq` 按当前保留文件
/// 内的行序 1..=count 赋值（仅作文件副本的排序/游标键；与内存合并时按 [`record_identity`] 去重）。
fn read_file_records(log_dir: &Path) -> Vec<LogRecord> {
    let mut records = Vec::new();
    for (_, path) in log_files_chronological(log_dir) {
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        for line in content.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let Ok(mut record) = serde_json::from_str::<LogRecord>(line) else {
                continue;
            };
            record.message = redact_sensitive(&record.message);
            records.push(record);
        }
    }
    for (index, record) in records.iter_mut().enumerate() {
        record.seq = 1 + index as u64;
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use std::time::Duration;

    fn temp_log_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "httpx-server-logs-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn record(
        ts: DateTime<Utc>,
        level: LogLevel,
        module: &str,
        message: &str,
        instance: Option<&str>,
    ) -> LogRecord {
        LogRecord {
            ts,
            level,
            module: module.to_owned(),
            message: message.to_owned(),
            instance_id: instance.map(str::to_owned),
            request_id: None,
            client_id: None,
            seq: 0,
        }
    }

    #[test]
    fn memory_query_filters_paginates_and_validates_limit_and_cursor() {
        let store = LogStore::memory(100);
        let base = Utc
            .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
            .single()
            .expect("ts");
        let rows = [
            record(
                base,
                LogLevel::Info,
                "proxy",
                "first request",
                Some("inst-a"),
            ),
            record(
                base + chrono::Duration::milliseconds(1),
                LogLevel::Debug,
                "config",
                "debug detail",
                Some("inst-a"),
            ),
            record(
                base + chrono::Duration::milliseconds(2),
                LogLevel::Warn,
                "proxy",
                "second slower",
                None,
            ),
            record(
                base + chrono::Duration::seconds(1),
                LogLevel::Error,
                "storage",
                "disk write failed",
                Some("inst-b"),
            ),
            record(
                base + chrono::Duration::seconds(2),
                LogLevel::Info,
                "proxy",
                "tunnelToken=SECRET123 password=pw done",
                Some("inst-a"),
            ),
        ];
        for row in rows {
            store.append(row);
        }
        assert_eq!(store.len(), 5);

        let all = store.query(&LogQuery::default()).expect("query all");
        assert_eq!(all.items.len(), 5);
        assert!(all.next_cursor.is_none());
        assert!(
            all.items
                .windows(2)
                .all(|pair| pair[0].sort_key() > pair[1].sort_key()),
            "descending (ts, seq)"
        );
        let latest = &all.items[0];
        assert!(latest.message.contains("***"));
        assert!(!latest.message.contains("SECRET123"));
        assert!(!latest.message.contains("password=pw"));

        let warn = store
            .query(&LogQuery {
                level: Some(LogLevel::Warn),
                ..LogQuery::default()
            })
            .expect("level");
        assert_eq!(
            warn.items.iter().map(|row| row.level).collect::<Vec<_>>(),
            vec![LogLevel::Info, LogLevel::Error, LogLevel::Warn]
                .into_iter()
                .filter(|level| *level >= LogLevel::Warn)
                .collect::<Vec<_>>()
        );
        assert!(warn.items.iter().all(|row| row.level >= LogLevel::Warn));

        let q = store
            .query(&LogQuery {
                q: Some("SLOWER".to_owned()),
                ..LogQuery::default()
            })
            .expect("q");
        assert_eq!(q.items.len(), 1);
        assert_eq!(q.items[0].module, "proxy");
        let q_module = store
            .query(&LogQuery {
                q: Some("STOR".to_owned()),
                ..LogQuery::default()
            })
            .expect("module q");
        assert_eq!(q_module.items.len(), 1);
        assert_eq!(q_module.items[0].module, "storage");

        let only_a = store
            .query(&LogQuery {
                instance_id: Some("inst-a".to_owned()),
                ..LogQuery::default()
            })
            .expect("instance");
        assert_eq!(only_a.items.len(), 3);
        assert!(only_a
            .items
            .iter()
            .all(|row| row.instance_id.as_deref() == Some("inst-a")));

        let from_to = store
            .query(&LogQuery {
                from: Some(base + chrono::Duration::milliseconds(1)),
                to: Some(base + chrono::Duration::seconds(1)),
                ..LogQuery::default()
            })
            .expect("range");
        assert_eq!(from_to.items.len(), 3, "from/to are inclusive");

        // 分页：每页 2 条，游标不重不漏直到 next_cursor=None。
        let mut cursor = None;
        let mut collected = Vec::new();
        loop {
            let page = store
                .query(&LogQuery {
                    limit: Some(2),
                    cursor: cursor.clone(),
                    ..LogQuery::default()
                })
                .expect("page");
            collected.extend(page.items.iter().map(|row| row.seq).collect::<Vec<_>>());
            if let Some(next) = page.next_cursor {
                cursor = Some(next);
            } else {
                assert!(page.items.len() <= 2);
                break;
            }
        }
        assert_eq!(
            collected,
            vec![5, 4, 3, 2, 1],
            "all records once in descending seq order"
        );

        for bad_limit in [Some(0), Some(501)] {
            let error = store
                .query(&LogQuery {
                    limit: bad_limit,
                    ..LogQuery::default()
                })
                .expect_err("invalid limit");
            assert_eq!(error, LogQueryError::InvalidLimit);
            assert_eq!(error.field(), "limit");
        }
        for bad_cursor in [
            "",
            "!!!not-base64!!!",
            &URL_SAFE_NO_PAD.encode("abc"),
            &URL_SAFE_NO_PAD.encode("1:x"),
        ] {
            let error = store
                .query(&LogQuery {
                    cursor: Some(bad_cursor.to_owned()),
                    ..LogQuery::default()
                })
                .expect_err("invalid cursor");
            assert_eq!(error, LogQueryError::InvalidCursor);
            assert_eq!(error.field(), "cursor");
        }
    }

    #[test]
    fn ring_buffer_evicts_oldest_and_assigns_monotonic_seq() {
        let store = LogStore::memory(3);
        let ts = Utc
            .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
            .single()
            .expect("ts");
        for index in 0..5 {
            store.append(record(
                ts + chrono::Duration::seconds(index),
                LogLevel::Info,
                "test",
                &format!("msg-{index}"),
                None,
            ));
        }
        assert_eq!(store.len(), 3);
        let result = store.query(&LogQuery::default()).expect("query");
        let messages: Vec<&str> = result
            .items
            .iter()
            .map(|row| row.message.as_str())
            .collect();
        assert_eq!(messages, vec!["msg-4", "msg-3", "msg-2"]);
        assert_eq!(
            result.items.iter().map(|row| row.seq).collect::<Vec<_>>(),
            vec![5, 4, 3]
        );
    }

    #[test]
    fn jsonl_file_rotation_retention_and_file_fallback_query() {
        let dir = temp_log_dir("rotation");
        let store = LogStore::open_with_rotation(
            &dir,
            3,
            LogRotationConfig {
                max_bytes: 160,
                max_rotated_files: 2,
            },
        );
        let base = Utc
            .with_ymd_and_hms(2026, 12, 20, 12, 0, 0)
            .single()
            .expect("ts");
        for index in 0..12 {
            store.append(record(
                base + chrono::Duration::milliseconds(index),
                if index % 3 == 0 {
                    LogLevel::Warn
                } else {
                    LogLevel::Info
                },
                "rotation-test",
                &format!("record-{index:02} payload-{}", "x".repeat(80)),
                Some("inst-rot"),
            ));
        }
        store.flush();
        let current = dir.join("server.log");
        assert!(current.exists(), "current log file must exist");
        assert!(
            dir.join("server.log.1").exists(),
            "small max_bytes must rotate at least once"
        );
        assert!(
            !dir.join("server.log.3").exists(),
            "max_rotated_files=2 caps generations"
        );
        // JSONL 字段与脱敏：字段 ts/level/module/message/(camelCase optional ids)，不含 seq；ts 毫秒 Z。
        let content = fs::read_to_string(&current).expect("read current log");
        let last_line = content.lines().last().expect("current log not empty");
        let value: serde_json::Value = serde_json::from_str(last_line).expect("JSONL line");
        assert!(value
            .get("ts")
            .and_then(|v| v.as_str())
            .is_some_and(|s| s.ends_with(".000Z") || s.contains('Z')));
        assert_eq!(value["level"], "info");
        assert_eq!(value["module"], "rotation-test");
        assert!(value["message"]
            .as_str()
            .expect("message")
            .starts_with("record-"));
        assert_eq!(value["instanceId"], "inst-rot");
        assert!(
            value.get("seq").is_none(),
            "seq is internal and not persisted"
        );
        assert!(value.get("requestId").is_none());

        // 文件回退：新 LogStore 内存仅装 1 条，但查询可合并轮转文件返回更旧的记录。
        let reopened = LogStore::open_with_rotation(
            &dir,
            1,
            LogRotationConfig {
                max_bytes: 1024 * 1024,
                max_rotated_files: 2,
            },
        );
        assert_eq!(reopened.len(), 1);
        let full = reopened
            .query(&LogQuery {
                limit: Some(50),
                ..LogQuery::default()
            })
            .expect("file fallback");
        assert!(
            full.items.len() > 1,
            "file fallback must supply records older than the 1-entry memory ring"
        );
        assert!(full
            .items
            .windows(2)
            .all(|pair| pair[0].sort_key() > pair[1].sort_key()));
        let latest = full.items.first().expect("latest record");
        assert_eq!(
            latest.message,
            format!("record-11 payload-{}", "x".repeat(80))
        );
        // 分页使用文件合并结果时也不重不漏。
        let page1 = reopened
            .query(&LogQuery {
                limit: Some(2),
                ..LogQuery::default()
            })
            .expect("page1");
        let page2 = reopened
            .query(&LogQuery {
                limit: Some(2),
                cursor: page1.next_cursor.clone(),
                ..LogQuery::default()
            })
            .expect("page2");
        let mut seqs: Vec<u64> = page1
            .items
            .iter()
            .chain(page2.items.iter())
            .map(|row| row.seq)
            .collect();
        let unique = {
            let mut sorted = seqs.clone();
            sorted.sort_unstable();
            sorted.dedup();
            sorted
        };
        assert_eq!(unique.len(), seqs.len(), "pages must not duplicate records");
        seqs.clear();
        reopened.shutdown();

        // 保留期清理：仅删除过期轮转文件，当前 server.log 永不删除。
        let rotated_before = log_files_chronological(&dir)
            .iter()
            .filter(|(gen, _)| *gen > 0)
            .count();
        assert!(rotated_before >= 1);
        let future = SystemTime::now() + Duration::from_secs(30 * 86_400);
        let removed = cleanup_rotated_logs(&dir, 7, future).expect("cleanup");
        assert_eq!(removed, rotated_before);
        assert!(
            current.exists(),
            "current server.log is never deleted by retention cleanup"
        );
        assert_eq!(
            log_files_chronological(&dir)
                .iter()
                .filter(|(gen, _)| *gen > 0)
                .count(),
            0
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_does_not_delete_rotated_logs_and_cleanup_respects_caller_retention() {
        let dir = temp_log_dir("retention-open");
        fs::write(dir.join("server.log"), b"").expect("seed current log");
        let old_rotated = dir.join("server.log.1");
        fs::write(&old_rotated, b"").expect("seed old rotated log");
        let file = fs::OpenOptions::new()
            .write(true)
            .open(&old_rotated)
            .expect("open rotated for mtime");
        file.set_modified(SystemTime::now() - Duration::from_secs(10 * 86_400))
            .expect("set mtime to 10 days ago");
        drop(file);

        let store = LogStore::open_with_rotation(&dir, 100, LogRotationConfig::default());
        assert!(
            old_rotated.exists(),
            "open* must not delete rotated logs using a hardcoded default retention"
        );
        let now = SystemTime::now();
        assert_eq!(
            store.cleanup_retention(30, now),
            0,
            "logRetentionDays=30 must keep a 10-day-old rotated file"
        );
        assert!(old_rotated.exists());
        assert_eq!(
            store.cleanup_retention(7, now),
            1,
            "logRetentionDays=7 must delete a 10-day-old rotated file"
        );
        assert!(!old_rotated.exists());
        assert!(
            dir.join("server.log").exists(),
            "current log is never deleted"
        );
        store.shutdown();
        let _ = fs::remove_dir_all(&dir);
    }
}
