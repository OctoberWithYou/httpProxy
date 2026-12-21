//! SQLite 指标历史存储（`<dataDir>/metrics/metrics.db`）：四张表、三个视图、独立写线程与有界队列。
//!
//! 设计口径：`docs/architecture.md` §10.3、`docs/requirements.md` R-107/R-108/R-109/R-110、
//! `docs/api-contract.md` §4.8。
//!
//! - **异步有界**：reporter 调 [`MetricsStore::try_enqueue`] 将本周期快照批次放入
//!   `sync_channel(64)`；队列满立即返回 `false` 并递增 `storage.dropped`，绝不阻塞业务/汇总。
//! - **独立写线程**：后台 `std::thread` 持有 SQLite 连接；每批快照最多 16 个实例分块、每块一个事务；
//!   写入失败回滚、`write_failures+1`、记录 `storage` 目标错误日志并丢弃连接，下批重连恢复。
//! - **WAL**：`journal_mode=WAL`、`synchronous=NORMAL`、`busy_timeout=5000`，允许标准 SQLite 工具只读并发查询。
//! - **保留期**：写线程在首次批处理/每隔 ≥3600s/收到强制清理请求时删除四表中早于
//!   `now - metricsRetentionDays*86400` 的行；[`MetricsStore::cleanup_expired`] 供服务启动/测试直接触发。
//! - **只读查询**：[`MetricsStore::trend_totals`] 与 [`MetricsStore::history`] 使用只读连接（`SQLITE_OPEN_READ_ONLY`）；
//!   数据库缺失/读取失败时记录 debug 日志并返回空数据（不返回 500）。
//! - **写入内容**：每实例 `metric_samples`（`delta/gauge/gaugePeak/rate/bucket/count`，`instance_id` 为实例
//!   UUID 文本，系统级为 `NULL`，绝不写 `kind='total'`，所有 `value=0` 行跳过）；全局快照的
//!   `ips/paths`（非沿用周期时）写 `ip_usage/path_usage`，`errorsByCategory` 非零项写 `error_stats`。
//! - **统计口径**：`storage.written` 只统计成功提交的真实实例快照（`instance_id IS NOT NULL`，每个
//!   实例快照计 1）；`system` 伪实例行（`instance_id=NULL`）与仅全局 usage 行的事务不计入 `written`。
//!   `storage.lastWriteMs` 是最近成功提交的单个事务/chunk 的耗时毫秒数：>16 快照分批写入时取最后
//!   一个成功提交的 chunk；失败事务不更新它（保持上一次成功值；整批失败且无成功 chunk 时保持旧值）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags};
use uuid::Uuid;

use crate::registry::{
    FrameKind, DELTA_KEYS, LATENCY_BUCKET_LABELS, LATENCY_BUCKET_PREFIXES, SIZE_BUCKET_LABELS,
    SIZE_BUCKET_PREFIXES,
};
use crate::snapshot::{HistoryPoint, HistoryResponse, Snapshot, StorageMetrics};

/// 有界写队列容量（批次数；`architecture §10.3` 固定 64）。
pub const STORE_QUEUE_CAPACITY: usize = 64;
/// 单个写事务最多包含的实例快照数（architecture §10.3：每批最多 16 个实例快照）。
pub const STORE_BATCH_MAX_SNAPSHOTS: usize = 16;
/// 自动保留期清理的最小间隔秒数（每小时至少一次）。
pub const RETENTION_INTERVAL_SECONDS: i64 = 3600;
/// 默认保留天数（与 `metricsRetentionDays` 默认值一致；服务运行时会用配置值覆盖）。
pub const DEFAULT_RETENTION_DAYS: u16 = 7;

/// 精确 DDL（`docs/architecture.md` §10.3，允许追加列/索引）。
pub const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS metric_samples(
  ts INTEGER NOT NULL, role TEXT NOT NULL, kind TEXT NOT NULL,
  name TEXT NOT NULL, dim TEXT, value REAL NOT NULL, instance_id TEXT);
CREATE INDEX IF NOT EXISTS idx_metric_samples_name_ts ON metric_samples(name, ts);
CREATE INDEX IF NOT EXISTS idx_metric_samples_ts ON metric_samples(ts);
CREATE INDEX IF NOT EXISTS idx_metric_samples_kind_ts ON metric_samples(kind, ts);
CREATE INDEX IF NOT EXISTS idx_metric_samples_instance_kind_ts ON metric_samples(instance_id, kind, ts);

CREATE TABLE IF NOT EXISTS ip_usage(
  ts INTEGER NOT NULL, role TEXT NOT NULL, ip TEXT NOT NULL,
  requests INTEGER NOT NULL, blocked INTEGER NOT NULL,
  request_bytes INTEGER NOT NULL, response_bytes INTEGER NOT NULL,
  errors INTEGER NOT NULL, in_flight INTEGER NOT NULL,
  PRIMARY KEY(ts, role, ip));
CREATE TABLE IF NOT EXISTS path_usage(
  ts INTEGER NOT NULL, role TEXT NOT NULL, path TEXT NOT NULL,
  requests INTEGER NOT NULL, request_bytes INTEGER NOT NULL,
  response_bytes INTEGER NOT NULL, errors INTEGER NOT NULL,
  PRIMARY KEY(ts, role, path));
CREATE TABLE IF NOT EXISTS error_stats(
  ts INTEGER NOT NULL, role TEXT NOT NULL, category TEXT NOT NULL, count INTEGER NOT NULL,
  PRIMARY KEY(ts, role, category));

CREATE VIEW IF NOT EXISTS v_requests_10s AS
  SELECT ts, role, value AS requests FROM metric_samples
  WHERE kind='delta' AND name='http.requests';
CREATE VIEW IF NOT EXISTS v_requests_1m AS
  SELECT ts / 60 * 60 AS bucket, role, SUM(value) AS requests
  FROM metric_samples WHERE kind='delta' AND name='http.requests'
  GROUP BY bucket, role;
CREATE VIEW IF NOT EXISTS v_metric_1m AS
  SELECT ts / 60 * 60 AS bucket, role, name, SUM(value) AS value
  FROM metric_samples WHERE kind='delta'
  GROUP BY bucket, role, name;
"#;

/// 存储层类型化错误（仅用于需要显式结果的公开 API，如 [`MetricsStore::cleanup_expired`]）。
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// SQLite 操作失败。
    #[error("SQLite 操作失败: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// 目录/文件 I/O 失败。
    #[error("存储 I/O 失败: {0}")]
    Io(#[from] std::io::Error),
}

/// 交给写线程的一个周期批次：全局快照（写 `ip_usage/path_usage/error_stats`）、每实例快照
/// （写 `metric_samples`，`instance_id = 实例 UUID`）与可选系统级快照（`instance_id = NULL`）。
#[derive(Clone, Debug)]
pub struct StoreBatch {
    /// 全局快照（提供全局 Top IP/路径行与错误分类行）。
    pub global: Snapshot,
    /// 每实例快照列表（`(instance_id, snapshot)`）。
    pub instances: Vec<(Uuid, Snapshot)>,
    /// 系统级快照（仅当存在系统级错误等非零指标时；写库时 `instance_id=NULL`）。
    pub system: Option<Snapshot>,
}

impl StoreBatch {
    /// 由一次汇总的 [`crate::snapshot::SnapshotSet`] 构造待写批次。
    pub fn from_snapshot_set(set: &crate::snapshot::SnapshotSet) -> Self {
        Self {
            global: set.global.clone(),
            instances: set
                .per_instance
                .iter()
                .map(|(id, snapshot)| (*id, snapshot.clone()))
                .collect(),
            system: set.system.clone(),
        }
    }
}

/// 当前 Unix epoch 秒（`ts` 统一单位）。
pub fn epoch_seconds_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

/// `GET /api/metrics/history` 的合法 `metric` 取值（16 个 delta 指标名；至少覆盖契约要求的 8 个）。
pub const HISTORY_METRICS: [&str; 16] = DELTA_KEYS;

/// 历史查询指标（已验证的 delta 指标名）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HistoryMetric {
    name: &'static str,
}

impl HistoryMetric {
    /// 解析并验证 `metric` 查询参数；未知值返回带上下文的错误（handler 映射 422 `field="metric"`）。
    pub fn parse(value: &str) -> Result<Self, String> {
        HISTORY_METRICS
            .iter()
            .find(|name| **name == value)
            .map(|name| Self { name })
            .ok_or_else(|| {
                format!(
                    "不支持的 metric {value:?}；可选：{}",
                    HISTORY_METRICS.join(", ")
                )
            })
    }

    /// 指标名（与 `metric_samples.name` 一致）。
    pub const fn as_str(self) -> &'static str {
        self.name
    }
}

/// 历史查询时间范围（默认 `1h`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryRange {
    /// `1m`：最近 60 秒，按原始汇总周期分组，`stepSeconds` 为当前汇总周期。
    OneMinute,
    /// `10m`：最近 600 秒，60 秒桶，`stepSeconds=60`。
    TenMinutes,
    /// `1h`：最近 3600 秒，60 秒桶。
    OneHour,
    /// `24h`：最近 86400 秒，60 秒桶。
    TwentyFourHours,
}

impl HistoryRange {
    /// 解析 `range` 查询参数（`1m|10m|1h|24h`）。
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "1m" => Ok(HistoryRange::OneMinute),
            "10m" => Ok(HistoryRange::TenMinutes),
            "1h" => Ok(HistoryRange::OneHour),
            "24h" => Ok(HistoryRange::TwentyFourHours),
            _ => Err(format!("不支持的 range {value:?}；可选：1m、10m、1h、24h")),
        }
    }

    /// 契约字符串（`1m`/`10m`/`1h`/`24h`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            HistoryRange::OneMinute => "1m",
            HistoryRange::TenMinutes => "10m",
            HistoryRange::OneHour => "1h",
            HistoryRange::TwentyFourHours => "24h",
        }
    }

    /// 查询窗口秒数。
    pub const fn window_seconds(self) -> i64 {
        match self {
            HistoryRange::OneMinute => 60,
            HistoryRange::TenMinutes => 600,
            HistoryRange::OneHour => 3600,
            HistoryRange::TwentyFourHours => 86_400,
        }
    }

    /// 相邻点步长秒数：`1m` 用当前汇总周期（至少 1）；其余为 60 秒桶。
    pub const fn step_seconds(self, interval_seconds: u16) -> u32 {
        match self {
            HistoryRange::OneMinute => {
                if interval_seconds == 0 {
                    1
                } else {
                    interval_seconds as u32
                }
            }
            _ => 60,
        }
    }
}

/// 历史查询参数错误（handler 据此返回 422 `VALIDATION_FAILED`，`details[].field` 为 `metric`/`range`）。
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum HistoryQueryError {
    /// `metric` 非法。
    #[error("{0}")]
    InvalidMetric(String),
    /// `range` 非法。
    #[error("{0}")]
    InvalidRange(String),
}

#[derive(Debug)]
struct StoreStats {
    queued: AtomicUsize,
    written: AtomicU64,
    dropped: AtomicU64,
    last_write_ms: AtomicU64,
    write_failures: AtomicU64,
}

enum StoreMsg {
    Batch(Box<StoreBatch>),
    Shutdown(mpsc::SyncSender<()>),
}

struct StoreShared {
    db_path: PathBuf,
    stats: Arc<StoreStats>,
    sender: SyncSender<StoreMsg>,
    closing: AtomicBool,
    retention_days: AtomicU16,
    cleanup_requested: AtomicBool,
    writer: Mutex<Option<JoinHandle<()>>>,
}

/// 指标历史存储句柄（廉价克隆；`try_enqueue`/只读查询/`close` 共享同一写线程与队列）。
#[derive(Clone)]
pub struct MetricsStore {
    shared: Arc<StoreShared>,
}

impl MetricsStore {
    /// 打开（或创建）指标数据库并启动写线程；队列容量使用默认 64。
    ///
    /// 即使数据库初始打开/建表失败也会返回可用句柄：失败已计入 `storage.writeFailures` 并记录
    /// 错误日志；写线程会在后续批次到达时重试连接（R-110 故障隔离）。本函数等待写线程完成首次
    /// 初始化尝试（最多约 15 秒）后返回，便于调用方立即进行只读查询。
    pub fn open(db_path: impl AsRef<Path>) -> Self {
        Self::open_with_capacity(db_path, STORE_QUEUE_CAPACITY)
    }

    /// 同 [`MetricsStore::open`]，但可指定有界队列容量（测试队列满丢弃/容量行为时使用）。
    pub fn open_with_capacity(db_path: impl AsRef<Path>, queue_capacity: usize) -> Self {
        let raw_path = db_path.as_ref();
        let absolute = std::path::absolute(raw_path).unwrap_or_else(|_| raw_path.to_path_buf());
        let stats = Arc::new(StoreStats {
            queued: AtomicUsize::new(0),
            written: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            last_write_ms: AtomicU64::new(0),
            write_failures: AtomicU64::new(0),
        });
        let (sender, receiver) = mpsc::sync_channel::<StoreMsg>(queue_capacity.max(1));
        let (init_sender, init_receiver) = mpsc::sync_channel::<bool>(1);
        let shared = Arc::new(StoreShared {
            db_path: absolute,
            stats: Arc::clone(&stats),
            sender,
            closing: AtomicBool::new(false),
            retention_days: AtomicU16::new(DEFAULT_RETENTION_DAYS),
            cleanup_requested: AtomicBool::new(true),
            writer: Mutex::new(None),
        });
        let thread_shared = Arc::clone(&shared);
        let spawn_result = thread::Builder::new()
            .name("httpx-metrics-store".to_owned())
            .spawn(move || writer_main(thread_shared, receiver, init_sender));
        match spawn_result {
            Ok(handle) => {
                if let Ok(mut guard) = shared.writer.lock() {
                    *guard = Some(handle);
                }
            }
            Err(error) => {
                stats.write_failures.fetch_add(1, Ordering::Relaxed);
                tracing::error!(target: "storage", error = %error, "failed to spawn metrics store writer thread");
            }
        }
        // 等待首次初始化结果；失败已由写线程记账，这里只等待不传播错误。
        let _ = init_receiver.recv_timeout(Duration::from_secs(15));
        Self { shared }
    }

    /// 规范化后的数据库路径（`<dataDir>/metrics/metrics.db` 的绝对路径）。
    pub fn db_path(&self) -> &Path {
        &self.shared.db_path
    }

    /// 当前存储健康统计快照（`storage` 对象）。
    pub fn stats(&self) -> StorageMetrics {
        let stats = &self.shared.stats;
        StorageMetrics {
            queue_size: stats.queued.load(Ordering::Relaxed),
            written: stats.written.load(Ordering::Relaxed),
            dropped: stats.dropped.load(Ordering::Relaxed),
            last_write_ms: stats.last_write_ms.load(Ordering::Relaxed),
            write_failures: stats.write_failures.load(Ordering::Relaxed),
            db_path: self.shared.db_path.to_string_lossy().into_owned(),
        }
    }

    /// 设置保留天数（`metricsRetentionDays` 热更新；0 按 1 处理）。
    pub fn set_retention_days(&self, retention_days: u16) {
        self.shared
            .retention_days
            .store(retention_days.max(1), Ordering::Relaxed);
    }

    /// 请求写线程在下一批写入后立即执行一次保留期清理（配置热更新或服务启动时调用）。
    pub fn request_cleanup(&self) {
        self.shared.cleanup_requested.store(true, Ordering::Release);
    }

    /// 非阻塞入队一个周期批次：成功返回 `true`；队列满或已关闭时递增 `dropped` 并返回 `false`。
    pub fn try_enqueue(&self, batch: StoreBatch) -> bool {
        if self.shared.closing.load(Ordering::Acquire) {
            return false;
        }
        let stats = &self.shared.stats;
        stats.queued.fetch_add(1, Ordering::AcqRel);
        match self
            .shared
            .sender
            .try_send(StoreMsg::Batch(Box::new(batch)))
        {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                stats.queued.fetch_sub(1, Ordering::AcqRel);
                stats.dropped.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(target: "storage", "metrics store queue full; dropped one snapshot batch");
                false
            }
            Err(TrySendError::Disconnected(_)) => {
                stats.queued.fetch_sub(1, Ordering::AcqRel);
                stats.dropped.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(target: "storage", "metrics store writer unavailable; dropped one snapshot batch");
                false
            }
        }
    }

    /// 关闭写线程：排空队列中已入队的批次、等待写线程退出并 join；幂等（重复调用无副作用）。
    ///
    /// 关闭后 `try_enqueue` 直接返回 `false`（不再计入 dropped）。
    pub fn close(&self) {
        if self.shared.closing.swap(true, Ordering::AcqRel) {
            return;
        }
        let (ack_sender, ack_receiver) = mpsc::sync_channel::<()>(1);
        if self
            .shared
            .sender
            .send(StoreMsg::Shutdown(ack_sender))
            .is_ok()
        {
            let _ = ack_receiver.recv_timeout(Duration::from_secs(10));
        }
        if let Ok(mut guard) = self.shared.writer.lock() {
            if let Some(handle) = guard.take() {
                let _ = handle.join();
            }
        }
    }

    /// 直接执行一次保留期清理（四张表 `ts < now_epoch - retention_days*86400` 的行全部删除），返回
    /// 删除的总行数。用于服务启动清理与单测（写线程的自动清理逻辑与之一致）。
    pub fn cleanup_expired(&self, now_epoch: i64, retention_days: u16) -> Result<u64, StoreError> {
        let connection = connect_and_initialize(&self.shared.db_path)?;
        delete_expired(&connection, now_epoch, retention_days)
    }

    /// 查询 `kind='delta'` 在 `since_epoch` 之后按指标名汇总的历史增量和（全局或按实例过滤）。
    /// 数据库不存在/读取失败时记录 debug 日志并返回空映射（不阻塞 reporter）。
    pub fn trend_totals(&self, since_epoch: i64, instance: Option<Uuid>) -> BTreeMap<String, i64> {
        match self.query_trend_totals(since_epoch, instance) {
            Ok(map) => map,
            Err(error) => {
                tracing::debug!(target: "storage", error = %error, "metrics trend query failed; returning empty trends");
                BTreeMap::new()
            }
        }
    }

    fn query_trend_totals(
        &self,
        since_epoch: i64,
        instance: Option<Uuid>,
    ) -> Result<BTreeMap<String, i64>, rusqlite::Error> {
        let connection = open_read_only(&self.shared.db_path)?;
        let mut map = BTreeMap::new();
        match instance {
            Some(id) => {
                let mut statement = connection.prepare(
                    "SELECT name, SUM(value) FROM metric_samples WHERE kind='delta' AND ts>=?1 AND instance_id=?2 GROUP BY name",
                )?;
                let rows = statement.query_map(params![since_epoch, id.to_string()], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
                })?;
                for row in rows {
                    let (name, value) = row?;
                    map.insert(name, value.round() as i64);
                }
            }
            None => {
                let mut statement = connection.prepare(
                    "SELECT name, SUM(value) FROM metric_samples WHERE kind='delta' AND ts>=?1 GROUP BY name",
                )?;
                let rows = statement.query_map(params![since_epoch], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
                })?;
                for row in rows {
                    let (name, value) = row?;
                    map.insert(name, value.round() as i64);
                }
            }
        }
        Ok(map)
    }

    /// 查询 `GET /api/metrics/history`：`metric` 必须属于 [`HISTORY_METRICS`]，`range` 省略时默认 `1h`。
    ///
    /// 窗口 `since = now_epoch - range.window_seconds()`；`1m` 按原始周期 `ts` 分组
    /// （`stepSeconds = max(1, interval_seconds)`），`10m/1h/24h` 按 60 秒桶 `ts/60*60` 分组
    /// （`stepSeconds = 60`）；`points` 按 `ts` 升序，只返回有数据的桶。数据库不可用/读取失败时
    /// 记录 debug 日志并返回 `points: []`（接口仍为 200）。`instance` 为 `Some(id)` 时仅汇总该实例。
    pub fn history(
        &self,
        metric: &str,
        range: Option<&str>,
        instance: Option<Uuid>,
        now_epoch: i64,
        interval_seconds: u16,
    ) -> Result<HistoryResponse, HistoryQueryError> {
        let parsed_metric =
            HistoryMetric::parse(metric).map_err(HistoryQueryError::InvalidMetric)?;
        let parsed_range = match range {
            None => HistoryRange::OneHour,
            Some(value) => HistoryRange::parse(value).map_err(HistoryQueryError::InvalidRange)?,
        };
        let since_epoch = now_epoch.saturating_sub(parsed_range.window_seconds());
        let step_seconds = parsed_range.step_seconds(interval_seconds);
        let points = match self.query_history(
            parsed_metric.as_str(),
            parsed_range,
            instance,
            since_epoch,
        ) {
            Ok(points) => points,
            Err(error) => {
                tracing::debug!(target: "storage", error = %error, "metrics history query failed; returning empty points");
                Vec::new()
            }
        };
        Ok(HistoryResponse {
            metric: parsed_metric.as_str().to_owned(),
            range: parsed_range.as_str().to_owned(),
            step_seconds,
            points,
        })
    }

    fn query_history(
        &self,
        metric: &str,
        range: HistoryRange,
        instance: Option<Uuid>,
        since_epoch: i64,
    ) -> Result<Vec<HistoryPoint>, rusqlite::Error> {
        let connection = open_read_only(&self.shared.db_path)?;
        let mut points = Vec::new();
        match (range, instance) {
            (HistoryRange::OneMinute, Some(id)) => {
                let mut stmt = connection.prepare(
                    "SELECT ts, SUM(value) FROM metric_samples WHERE kind='delta' AND name=?1 AND ts>=?2 AND instance_id=?3 GROUP BY ts ORDER BY ts",
                )?;
                let rows = stmt.query_map(params![metric, since_epoch, id.to_string()], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                })?;
                for row in rows {
                    let (ts, value) = row?;
                    points.push(HistoryPoint {
                        ts,
                        value: value.round() as i64,
                    });
                }
            }
            (HistoryRange::OneMinute, None) => {
                let mut stmt = connection.prepare(
                    "SELECT ts, SUM(value) FROM metric_samples WHERE kind='delta' AND name=?1 AND ts>=?2 GROUP BY ts ORDER BY ts",
                )?;
                let rows = stmt.query_map(params![metric, since_epoch], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                })?;
                for row in rows {
                    let (ts, value) = row?;
                    points.push(HistoryPoint {
                        ts,
                        value: value.round() as i64,
                    });
                }
            }
            (_, Some(id)) => {
                let mut stmt = connection.prepare(
                    "SELECT ts / 60 * 60 AS bucket, SUM(value) FROM metric_samples WHERE kind='delta' AND name=?1 AND ts>=?2 AND instance_id=?3 GROUP BY bucket ORDER BY bucket",
                )?;
                let rows = stmt.query_map(params![metric, since_epoch, id.to_string()], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                })?;
                for row in rows {
                    let (ts, value) = row?;
                    points.push(HistoryPoint {
                        ts,
                        value: value.round() as i64,
                    });
                }
            }
            (_, None) => {
                let mut stmt = connection.prepare(
                    "SELECT ts / 60 * 60 AS bucket, SUM(value) FROM metric_samples WHERE kind='delta' AND name=?1 AND ts>=?2 GROUP BY bucket ORDER BY bucket",
                )?;
                let rows = stmt.query_map(params![metric, since_epoch], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                })?;
                for row in rows {
                    let (ts, value) = row?;
                    points.push(HistoryPoint {
                        ts,
                        value: value.round() as i64,
                    });
                }
            }
        }
        Ok(points)
    }
}

// ---------------------------------------------------------------------------
// 写线程实现
// ---------------------------------------------------------------------------

fn writer_main(
    shared: Arc<StoreShared>,
    receiver: Receiver<StoreMsg>,
    init_sender: SyncSender<bool>,
) {
    let mut connection: Option<Connection> = match connect_and_initialize(&shared.db_path) {
        Ok(conn) => {
            let _ = init_sender.send(true);
            Some(conn)
        }
        Err(error) => {
            shared.stats.write_failures.fetch_add(1, Ordering::Relaxed);
            tracing::error!(target: "storage", error = %error, path = %shared.db_path.display(), "failed to open metrics database; will retry on next batch");
            let _ = init_sender.send(false);
            None
        }
    };
    let mut last_retention_epoch: i64 = 0;

    while let Ok(message) = receiver.recv() {
        match message {
            StoreMsg::Batch(batch) => {
                shared.stats.queued.fetch_sub(1, Ordering::AcqRel);
                process_batch(&shared, &mut connection, &batch);
                maybe_run_retention(&shared, &mut connection, &mut last_retention_epoch);
            }
            StoreMsg::Shutdown(acknowledge) => {
                let _ = acknowledge.send(());
                break;
            }
        }
    }
}

fn connect_and_initialize(db_path: &Path) -> Result<Connection, StoreError> {
    if let Some(parent) = db_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let connection = Connection::open(db_path)?;
    configure_connection(&connection)?;
    connection.execute_batch(SCHEMA_SQL)?;
    Ok(connection)
}

fn configure_connection(connection: &Connection) -> Result<(), rusqlite::Error> {
    connection.busy_timeout(Duration::from_millis(5000))?;
    // `journal_mode=WAL` 返回一行结果，使用 query_row 读取；失败（如只读文件）向上传播。
    let _mode: String = connection.query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))?;
    connection.execute_batch("PRAGMA synchronous=NORMAL;")?;
    Ok(())
}

fn open_read_only(db_path: &Path) -> Result<Connection, rusqlite::Error> {
    let connection = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    connection.busy_timeout(Duration::from_millis(5000))?;
    Ok(connection)
}

fn process_batch(shared: &StoreShared, connection: &mut Option<Connection>, batch: &StoreBatch) {
    if connection.is_none() {
        match connect_and_initialize(&shared.db_path) {
            Ok(conn) => *connection = Some(conn),
            Err(error) => {
                shared.stats.write_failures.fetch_add(1, Ordering::Relaxed);
                tracing::error!(target: "storage", error = %error, "metrics database unavailable; dropping batch");
                return;
            }
        }
    }
    let mut rows: Vec<(Option<Uuid>, &Snapshot)> = batch
        .instances
        .iter()
        .map(|(id, snapshot)| (Some(*id), snapshot))
        .collect();
    if let Some(system) = &batch.system {
        rows.push((None, system));
    }
    if rows.is_empty() {
        if let Some(conn) = connection.as_mut() {
            let chunk_started = Instant::now();
            match write_chunk(conn, &[], Some(&batch.global)) {
                Ok(written_instances) => {
                    record_chunk_success(&shared.stats, written_instances, chunk_started)
                }
                Err(error) => {
                    shared.stats.write_failures.fetch_add(1, Ordering::Relaxed);
                    tracing::error!(target: "storage", error = %error, "failed to write metrics usage rows");
                    *connection = None;
                }
            }
        }
    } else {
        for (chunk_index, chunk) in rows.chunks(STORE_BATCH_MAX_SNAPSHOTS).enumerate() {
            let global = if chunk_index == 0 {
                Some(&batch.global)
            } else {
                None
            };
            let Some(conn) = connection.as_mut() else {
                break;
            };
            let chunk_started = Instant::now();
            match write_chunk(conn, chunk, global) {
                Ok(written_instances) => {
                    record_chunk_success(&shared.stats, written_instances, chunk_started);
                }
                Err(error) => {
                    shared.stats.write_failures.fetch_add(1, Ordering::Relaxed);
                    tracing::error!(target: "storage", error = %error, "failed to write metrics snapshot batch; will reconnect on next batch");
                    *connection = None;
                    break;
                }
            }
        }
    }
}

/// 一个 chunk 事务成功提交后更新 `storage.written`（仅真实实例快照数）与 `storage.lastWriteMs`
/// （覆盖为最近成功提交 chunk 的耗时；失败 chunk 不调用本函数，旧值保持）。
fn record_chunk_success(stats: &StoreStats, written_instances: usize, started: Instant) {
    if written_instances > 0 {
        stats
            .written
            .fetch_add(written_instances as u64, Ordering::Relaxed);
    }
    let elapsed_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    stats.last_write_ms.store(elapsed_ms, Ordering::Relaxed);
}

fn write_chunk(
    connection: &mut Connection,
    rows: &[(Option<Uuid>, &Snapshot)],
    global: Option<&Snapshot>,
) -> Result<usize, rusqlite::Error> {
    let transaction = connection.transaction()?;
    for (instance_id, snapshot) in rows {
        write_snapshot_rows(&transaction, *instance_id, snapshot)?;
    }
    if let Some(global_snapshot) = global {
        write_global_usage_rows(&transaction, global_snapshot)?;
    }
    transaction.commit()?;
    // 按契约字面：`written` 只计真实实例快照（instance_id IS NOT NULL）；system 伪实例行虽然写库
    // （instance_id=NULL），但不计入 written。
    Ok(rows
        .iter()
        .filter(|(instance_id, _)| instance_id.is_some())
        .count())
}

fn insert_sample(
    statement: &mut rusqlite::Statement<'_>,
    ts: i64,
    kind: &str,
    name: &str,
    dim: Option<&str>,
    value: f64,
    instance_id: Option<&str>,
) -> Result<(), rusqlite::Error> {
    statement.execute(params![ts, "server", kind, name, dim, value, instance_id])?;
    Ok(())
}

fn write_snapshot_rows(
    transaction: &rusqlite::Transaction<'_>,
    instance_id: Option<Uuid>,
    snapshot: &Snapshot,
) -> Result<(), rusqlite::Error> {
    let instance_text = instance_id.map(|id| id.to_string());
    let instance_param = instance_text.as_deref();
    let ts = snapshot.ts;
    let mut insert = transaction.prepare(
        "INSERT INTO metric_samples(ts, role, kind, name, dim, value, instance_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;

    // delta / gauge / gaugePeak：dim 为 NULL。
    for (kind, map) in [
        ("delta", &snapshot.deltas),
        ("gauge", &snapshot.gauges),
        ("gaugePeak", &snapshot.gauge_peaks),
    ] {
        for (name, value) in map {
            if *value != 0 {
                insert_sample(
                    &mut insert,
                    ts,
                    kind,
                    name,
                    None,
                    *value as f64,
                    instance_param,
                )?;
            }
        }
    }
    // rate：name 去掉 `@<window>`，dim 为窗口标签。
    for (key, value) in &snapshot.rates {
        if *value != 0.0 {
            if let Some((name, window)) = key.split_once('@') {
                insert_sample(
                    &mut insert,
                    ts,
                    "rate",
                    name,
                    Some(window),
                    *value,
                    instance_param,
                )?;
            }
        }
    }
    // bucket：name 为前缀（如大小/延迟），dim 为桶标签（含 `total`）。
    for prefix in LATENCY_BUCKET_PREFIXES {
        for label in LATENCY_BUCKET_LABELS
            .iter()
            .copied()
            .chain(std::iter::once("total"))
        {
            let key = format!("{prefix}.{label}");
            if let Some(value) = snapshot.buckets.get(&key) {
                if *value != 0 {
                    insert_sample(
                        &mut insert,
                        ts,
                        "bucket",
                        prefix,
                        Some(label),
                        *value as f64,
                        instance_param,
                    )?;
                }
            }
        }
    }
    for prefix in SIZE_BUCKET_PREFIXES {
        for label in SIZE_BUCKET_LABELS
            .iter()
            .copied()
            .chain(std::iter::once("total"))
        {
            let key = format!("{prefix}.{label}");
            if let Some(value) = snapshot.buckets.get(&key) {
                if *value != 0 {
                    insert_sample(
                        &mut insert,
                        ts,
                        "bucket",
                        prefix,
                        Some(label),
                        *value as f64,
                        instance_param,
                    )?;
                }
            }
        }
    }
    // count：方法、状态类、按帧类型的隧道帧计数（错误分类写 error_stats，不写 count 行）。
    for (method, value) in &snapshot.methods {
        if *value != 0 {
            insert_sample(
                &mut insert,
                ts,
                "count",
                "http.method",
                Some(method),
                *value as f64,
                instance_param,
            )?;
        }
    }
    for (class, value) in &snapshot.status_classes {
        if *value != 0 {
            insert_sample(
                &mut insert,
                ts,
                "count",
                "http.statusClass",
                Some(class),
                *value as f64,
                instance_param,
            )?;
        }
    }
    for kind in FrameKind::ALL {
        let name = kind.as_str();
        if let Some(value) = snapshot.tunnel.packets_out_by_type.get(name) {
            if *value != 0 {
                insert_sample(
                    &mut insert,
                    ts,
                    "count",
                    "tunnel.packetsOut",
                    Some(name),
                    *value as f64,
                    instance_param,
                )?;
            }
        }
        if let Some(value) = snapshot.tunnel.packets_in_by_type.get(name) {
            if *value != 0 {
                insert_sample(
                    &mut insert,
                    ts,
                    "count",
                    "tunnel.packetsIn",
                    Some(name),
                    *value as f64,
                    instance_param,
                )?;
            }
        }
    }
    Ok(())
}

fn write_global_usage_rows(
    transaction: &rusqlite::Transaction<'_>,
    global: &Snapshot,
) -> Result<(), rusqlite::Error> {
    let ts = global.ts;
    if !global.ips_from_previous_period && !global.ips.is_empty() {
        let mut insert = transaction.prepare(
            "INSERT OR REPLACE INTO ip_usage(ts, role, ip, requests, blocked, request_bytes, response_bytes, errors, in_flight) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )?;
        for row in &global.ips {
            insert.execute(params![
                ts,
                "server",
                row.ip,
                row.requests,
                row.blocked,
                row.request_bytes,
                row.response_bytes,
                row.errors,
                row.in_flight
            ])?;
        }
    }
    if !global.paths_from_previous_period && !global.paths.is_empty() {
        let mut insert = transaction.prepare(
            "INSERT OR REPLACE INTO path_usage(ts, role, path, requests, request_bytes, response_bytes, errors) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?;
        for row in &global.paths {
            insert.execute(params![
                ts,
                "server",
                row.path,
                row.requests,
                row.request_bytes,
                row.response_bytes,
                row.errors
            ])?;
        }
    }
    let mut insert_error = transaction.prepare(
        "INSERT OR REPLACE INTO error_stats(ts, role, category, count) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (category, count) in &global.errors_by_category {
        if *count != 0 {
            insert_error.execute(params![ts, "server", category, count])?;
        }
    }
    Ok(())
}

fn maybe_run_retention(
    shared: &StoreShared,
    connection: &mut Option<Connection>,
    last_retention_epoch: &mut i64,
) {
    let now = epoch_seconds_now();
    let forced = shared.cleanup_requested.swap(false, Ordering::AcqRel);
    let due = *last_retention_epoch == 0
        || forced
        || now - *last_retention_epoch >= RETENTION_INTERVAL_SECONDS;
    if !due {
        return;
    }
    let Some(conn) = connection.as_ref() else {
        return;
    };
    let days = shared.retention_days.load(Ordering::Relaxed);
    match delete_expired(conn, now, days) {
        Ok(deleted) => {
            *last_retention_epoch = now;
            if deleted > 0 {
                tracing::debug!(target: "storage", deleted, retention_days = days, "metrics retention cleanup removed expired rows");
            }
        }
        Err(error) => {
            shared.stats.write_failures.fetch_add(1, Ordering::Relaxed);
            tracing::error!(target: "storage", error = %error, "metrics retention cleanup failed; will retry later");
        }
    }
}

fn delete_expired(
    connection: &Connection,
    now_epoch: i64,
    retention_days: u16,
) -> Result<u64, StoreError> {
    let cutoff = now_epoch.saturating_sub(i64::from(retention_days.max(1)) * 86_400);
    let mut deleted: u64 = 0;
    for table in ["metric_samples", "ip_usage", "path_usage", "error_stats"] {
        let statement = format!("DELETE FROM {table} WHERE ts < ?1");
        deleted += connection.execute(&statement, params![cutoff])? as u64;
    }
    Ok(deleted)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_stats() -> StoreStats {
        StoreStats {
            queued: AtomicUsize::new(0),
            written: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            last_write_ms: AtomicU64::new(0),
            write_failures: AtomicU64::new(0),
        }
    }

    #[test]
    fn last_write_ms_and_written_follow_last_successful_chunk_semantics() {
        let stats = fresh_stats();
        let slow_chunk_started = Instant::now() - Duration::from_millis(40);
        // Chunk 1（如 16 个真实实例快照）：慢事务，40ms+。
        record_chunk_success(&stats, 16, slow_chunk_started);
        let after_first = stats.last_write_ms.load(Ordering::Relaxed);
        assert!(
            after_first >= 40,
            "first chunk elapsed should be at least 40ms, got {after_first}"
        );
        assert_eq!(stats.written.load(Ordering::Relaxed), 16);

        // Chunk 2（如剩余 4 个真实实例 + system）：快事务覆盖 lastWriteMs，而不是累加整批耗时。
        record_chunk_success(&stats, 4, Instant::now());
        let after_second = stats.last_write_ms.load(Ordering::Relaxed);
        assert!(after_second < after_first, "last successful chunk must overwrite lastWriteMs: first={after_first} second={after_second}");
        assert_eq!(stats.written.load(Ordering::Relaxed), 20);

        // 仅全局 usage 行/system 伪实例的 chunk 成功：written 不增加（0 个真实实例快照），但 lastWriteMs
        // 仍是最近成功提交事务的耗时。失败事务从不调用本函数，故保留旧值。
        record_chunk_success(&stats, 0, slow_chunk_started);
        assert_eq!(stats.written.load(Ordering::Relaxed), 20);
        assert!(stats.last_write_ms.load(Ordering::Relaxed) >= 40);
    }
}
