//! SQLite 指标存储契约测试：建表/视图、写库内容（零值跳过、无 total、instance_id）、history/trend 查询、
//! 保留期清理、有界队列满丢弃、DB 不可写故障隔离与恢复、批量分块。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use httpx_metrics::*;
use rusqlite::Connection;
use uuid::Uuid;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "httpx-metrics-store-{label}-{}",
            Uuid::new_v4().simple()
        )))
    }

    fn root(&self) -> &Path {
        &self.0
    }

    fn db_path(&self) -> PathBuf {
        self.0.join("metrics").join("metrics.db")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn meta(address: &str, path: &str, method: &str) -> RequestMeta {
    RequestMeta::new(address.parse().expect("test IP"), path, method)
}

fn trivial_batch() -> StoreBatch {
    let metrics = Metrics::enabled();
    let set = metrics.build_snapshots(epoch_seconds_now(), 10, &SnapshotAux::default());
    StoreBatch::from_snapshot_set(&set)
}

/// 含一个真实实例快照的批次（`storage.written` 按真实实例快照行数计数，因此空批次不会增加 written）。
fn sample_batch() -> StoreBatch {
    let metrics = Metrics::enabled();
    let instance = id(42);
    metrics.instance_state(instance, InstanceState::Running, 0, "queue-test");
    metrics.request_admitted(instance, &meta("127.0.0.1", "/queued", "GET"));
    metrics.request_completed(instance, 200, 2, Duration::from_millis(1));
    let set = metrics.build_snapshots(epoch_seconds_now(), 10, &SnapshotAux::default());
    StoreBatch::from_snapshot_set(&set)
}

fn wait_until(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if predicate() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    predicate()
}

fn query_i64(connection: &Connection, sql: &str) -> i64 {
    connection
        .query_row(sql, [], |row| row.get::<_, i64>(0))
        .expect("scalar query")
}

#[test]
fn schema_tables_views_and_written_rows_match_contract() {
    let temp = TempDir::new("schema");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let expected_path = std::path::absolute(&db_path).expect("absolute db path");
    assert_eq!(store.stats().db_path, expected_path.to_string_lossy());
    assert!(
        db_path.exists(),
        "database file is created during initialization"
    );

    // 表结构与视图（精确名称）。
    let connection = Connection::open(&db_path).expect("open sqlite for assertions");
    let mut objects = Vec::new();
    {
        let mut stmt = connection
            .prepare("SELECT type, name FROM sqlite_master WHERE type IN ('table','view')")
            .expect("prepare");
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .expect("query");
        for row in rows {
            objects.push(row.expect("row"));
        }
    }
    for table in ["metric_samples", "ip_usage", "path_usage", "error_stats"] {
        assert!(
            objects
                .iter()
                .any(|(kind, name)| kind == "table" && name == table),
            "missing table {table}"
        );
    }
    for view in ["v_requests_10s", "v_requests_1m", "v_metric_1m"] {
        assert!(
            objects
                .iter()
                .any(|(kind, name)| kind == "view" && name == view),
            "missing view {view}"
        );
    }
    let journal_mode: String = connection
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .expect("journal mode");
    assert_eq!(journal_mode.to_lowercase(), "wal");
    drop(connection);

    // 产生一个有代表性的周期：1 次成功 GET /ok（请求体 10B、响应 10B、目标耗时 5ms、服务端 3ms）+ 隧道帧。
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    metrics.request_admitted(a, &meta("127.0.0.1", "/ok", "GET"));
    metrics.request_body_read(a, 10);
    metrics.target_dispatched(a, 10);
    metrics.target_outcome(a, &TargetOutcome::completed(200, 10, 5));
    metrics.request_completed(a, 200, 10, Duration::from_millis(3));
    metrics.tunnel_opened(a);
    metrics.tunnel_frame_out(a, FrameKind::Request, 10);
    metrics.sample();
    let ts = epoch_seconds_now() - 5;
    let set = metrics.build_snapshots(ts, 10, &SnapshotAux::default());
    let batch = StoreBatch::from_snapshot_set(&set);
    assert!(store.try_enqueue(batch), "queue accepts the batch");
    store.close();

    let stats = store.stats();
    assert_eq!(stats.written, 1, "one instance snapshot written");
    assert_eq!(stats.dropped, 0);
    assert_eq!(stats.write_failures, 0);
    assert_eq!(stats.queue_size, 0);
    assert!(stats.last_write_ms <= 60_000);

    let check = Connection::open(&db_path).expect("reopen sqlite for assertions");
    // 零值跳过 / 禁止 total。
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(*) FROM metric_samples WHERE value = 0"
        ),
        0
    );
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(*) FROM metric_samples WHERE kind = 'total'"
        ),
        0
    );
    let mut kinds: Vec<String> = Vec::new();
    {
        let mut stmt = check
            .prepare("SELECT DISTINCT kind FROM metric_samples ORDER BY kind")
            .expect("prepare kinds");
        for row in stmt
            .query_map([], |row| row.get::<_, String>(0))
            .expect("query kinds")
        {
            kinds.push(row.expect("kind"));
        }
    }
    for kind in &kinds {
        assert!(
            ["delta", "gauge", "gaugePeak", "rate", "bucket", "count"].contains(&kind.as_str()),
            "unexpected kind {kind}"
        );
    }
    for expected_kind in ["delta", "gauge", "rate", "bucket", "count"] {
        assert!(
            kinds.iter().any(|kind| kind == expected_kind),
            "expected kind {expected_kind} in {kinds:?}"
        );
    }
    // delta：http.requests=1、target.responseBytes=10、errors 无行。
    let delta_requests: f64 = check
        .query_row(
            "SELECT SUM(value) FROM metric_samples WHERE kind='delta' AND name='http.requests'",
            [],
            |row| row.get(0),
        )
        .expect("sum delta requests");
    assert_eq!(delta_requests, 1.0);
    let delta_target_bytes: f64 = check
        .query_row("SELECT SUM(value) FROM metric_samples WHERE kind='delta' AND name='target.responseBytes'", [], |row| row.get(0))
        .expect("sum delta target bytes");
    assert_eq!(delta_target_bytes, 10.0);
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(*) FROM metric_samples WHERE kind='delta' AND name='errors'"
        ),
        0
    );
    // rate：name 去掉 @，dim 为窗口。
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE kind='rate' AND name='http.requests' AND dim='1s'"), 1);
    // bucket：name 为前缀、dim 为桶标签。
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE kind='bucket' AND name='latency.server' AND dim='10ms' AND value=1"), 1);
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE kind='bucket' AND name='size.response' AND dim='1KB' AND value=1"), 1);
    // count：方法/状态类/隧道帧类型。
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE kind='count' AND name='http.method' AND dim='GET' AND value=1"), 1);
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE kind='count' AND name='http.statusClass' AND dim='2xx' AND value=1"), 1);
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE kind='count' AND name='tunnel.packetsOut' AND dim='REQUEST' AND value=1"), 1);
    // instance_id = 实例 UUID 文本（无 NULL）。
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(*) FROM metric_samples WHERE instance_id IS NULL"
        ),
        0
    );
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM metric_samples WHERE instance_id <> '00000000-0000-0000-0000-000000000001'"), 0);
    // ip_usage / path_usage 全局行；errorsByCategory 全零时不写 error_stats。
    let (ip, requests, req_bytes, resp_bytes): (String, i64, i64, i64) = check
        .query_row("SELECT ip, requests, request_bytes, response_bytes FROM ip_usage WHERE ts=?1 AND role='server'", [ts], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .expect("ip_usage row");
    assert_eq!(
        (ip.as_str(), requests, req_bytes, resp_bytes),
        ("127.0.0.1", 1, 10, 10)
    );
    let path: String = check
        .query_row(
            "SELECT path FROM path_usage WHERE ts=?1 AND role='server' AND requests=1",
            [ts],
            |row| row.get(0),
        )
        .expect("path_usage row");
    assert_eq!(path, "/ok");
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM error_stats"), 0);
    // 视图查询。
    let (bucket, role, requests): (i64, String, i64) = check
        .query_row(
            "SELECT bucket, role, CAST(requests AS INTEGER) FROM v_requests_1m WHERE bucket=?1",
            [ts / 60 * 60],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .expect("v_requests_1m row");
    assert_eq!(
        (bucket, role.as_str(), requests),
        (ts / 60 * 60, "server", 1)
    );
    assert_eq!(
        query_i64(
            &check,
            "SELECT CAST(SUM(value) AS INTEGER) FROM v_metric_1m WHERE name='http.requests'"
        ),
        1
    );
    assert_eq!(query_i64(&check, "SELECT COUNT(*) FROM v_requests_10s"), 1);
    drop(check);
    store.close(); // 幂等
}

fn seed_history(store: &MetricsStore) -> (Uuid, Uuid, i64) {
    let base = (epoch_seconds_now() / 60) * 60 - 180; // 60 秒整数倍且在保留期内
    let a = id(11);
    let b = id(12);
    let metrics = Metrics::enabled();
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    metrics.instance_state(b, InstanceState::Running, 0, "api-b");

    // 周期 1（base）：a 2 次成功，b 1 次失败（no_client）。
    for _ in 0..2 {
        metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
        metrics.request_completed(a, 200, 5, Duration::from_millis(1));
    }
    metrics.request_admitted(b, &meta("10.0.0.8", "/b", "GET"));
    metrics.request_failed(b, Some(503), "no_client", Duration::from_millis(1));
    let set = metrics.build_snapshots(base, 10, &SnapshotAux::default());
    assert!(store.try_enqueue(StoreBatch::from_snapshot_set(&set)));

    // 周期 2（base+10）：a 再 3 次成功（与周期 1 同一分钟桶）。
    for _ in 0..3 {
        metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
        metrics.request_completed(a, 200, 5, Duration::from_millis(1));
    }
    let set = metrics.build_snapshots(base + 10, 10, &SnapshotAux::default());
    assert!(store.try_enqueue(StoreBatch::from_snapshot_set(&set)));

    // 周期 3（base+70）：a 4 次成功（下一个分钟桶）。
    for _ in 0..4 {
        metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
        metrics.request_completed(a, 200, 5, Duration::from_millis(1));
    }
    let set = metrics.build_snapshots(base + 70, 10, &SnapshotAux::default());
    assert!(store.try_enqueue(StoreBatch::from_snapshot_set(&set)));
    store.close();
    (a, b, base)
}

#[test]
fn history_and_trend_queries_cover_ranges_buckets_and_instance_filter() {
    let temp = TempDir::new("history");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let (a, b, base) = seed_history(&store);
    assert_eq!(store.stats().write_failures, 0);
    assert_eq!(store.stats().dropped, 0);

    // 趋势：since 过滤与实例过滤。
    let since_future = store.trend_totals(base + 65, None);
    assert_eq!(since_future.get("http.requests").copied(), Some(4));
    let since_future_a = store.trend_totals(base + 65, Some(a));
    assert_eq!(since_future_a.get("http.requests").copied(), Some(4));
    let since_future_b = store.trend_totals(base + 65, Some(b));
    assert!(since_future_b.is_empty());
    let all = store.trend_totals(base, None);
    assert_eq!(all.get("http.requests").copied(), Some(10));
    assert_eq!(all.get("http.responseBytes").copied(), Some(45));
    assert_eq!(all.get("requests.failed").copied(), Some(1));
    let all_a = store.trend_totals(base, Some(a));
    assert_eq!(all_a.get("http.requests").copied(), Some(9));
    assert_eq!(all_a.get("requests.failed").copied(), None);
    let all_b = store.trend_totals(base, Some(b));
    assert_eq!(all_b.get("http.requests").copied(), Some(1));
    assert_eq!(all_b.get("requests.failed").copied(), Some(1));

    let now = base + 100;
    // 1m：原始周期桶，stepSeconds = 当前汇总周期 10。
    let one_minute = store
        .history("http.requests", Some("1m"), None, now, 10)
        .expect("valid query");
    assert_eq!(one_minute.metric, "http.requests");
    assert_eq!(one_minute.range, "1m");
    assert_eq!(one_minute.step_seconds, 10);
    assert_eq!(
        one_minute.points,
        vec![HistoryPoint {
            ts: base + 70,
            value: 4
        }]
    );
    let one_minute_a = store
        .history("http.requests", Some("1m"), Some(a), now, 10)
        .expect("valid query");
    assert_eq!(
        one_minute_a.points,
        vec![HistoryPoint {
            ts: base + 70,
            value: 4
        }]
    );
    let one_minute_b = store
        .history("http.requests", Some("1m"), Some(b), now, 10)
        .expect("valid query");
    assert!(
        one_minute_b.points.is_empty(),
        "b has no data in the last 60s"
    );

    // 10m / 1h / 24h：60 秒桶；同一分钟内的两个周期合并。
    let ten_minutes = store
        .history("http.requests", Some("10m"), None, now, 10)
        .expect("valid query");
    assert_eq!(ten_minutes.step_seconds, 60);
    assert_eq!(ten_minutes.range, "10m");
    assert_eq!(
        ten_minutes.points,
        vec![
            HistoryPoint { ts: base, value: 6 },
            HistoryPoint {
                ts: base + 60,
                value: 4
            }
        ]
    );
    let ten_minutes_a = store
        .history("http.requests", Some("10m"), Some(a), now, 10)
        .expect("valid query");
    assert_eq!(
        ten_minutes_a.points,
        vec![
            HistoryPoint { ts: base, value: 5 },
            HistoryPoint {
                ts: base + 60,
                value: 4
            }
        ]
    );
    let ten_minutes_b = store
        .history("http.requests", Some("10m"), Some(b), now, 10)
        .expect("valid query");
    assert_eq!(
        ten_minutes_b.points,
        vec![HistoryPoint { ts: base, value: 1 }]
    );
    let one_hour = store
        .history("http.requests", Some("1h"), None, now, 10)
        .expect("valid query");
    assert_eq!(one_hour.points, ten_minutes.points);
    assert_eq!(one_hour.step_seconds, 60);
    let day = store
        .history("http.requests", Some("24h"), None, now, 10)
        .expect("valid query");
    assert_eq!(day.points, ten_minutes.points);
    let default_range = store
        .history("http.requests", None, None, now, 10)
        .expect("default range is 1h");
    assert_eq!(default_range.range, "1h");
    assert_eq!(default_range.step_seconds, 60);
    assert_eq!(default_range.points, ten_minutes.points);
    // 其他被支持的 metric。
    let response_bytes = store
        .history("http.responseBytes", Some("1m"), None, now, 10)
        .expect("valid metric");
    assert_eq!(
        response_bytes.points,
        vec![HistoryPoint {
            ts: base + 70,
            value: 20
        }]
    );
    let errors = store
        .history("errors", Some("10m"), None, now, 10)
        .expect("valid metric");
    assert!(errors.points.is_empty());
    let bytes_out = store
        .history("tunnel.bytesOut", Some("10m"), None, now, 10)
        .expect("valid metric");
    assert!(bytes_out.points.is_empty());
    // 1m 的 stepSeconds 跟随当前汇总周期。
    let interval_five = store
        .history("http.requests", Some("1m"), None, now, 5)
        .expect("valid query");
    assert_eq!(interval_five.step_seconds, 5);

    // 参数校验错误。
    assert!(matches!(
        store.history("nope", Some("1h"), None, now, 10),
        Err(HistoryQueryError::InvalidMetric(_))
    ));
    assert!(matches!(
        store.history("http.requests", Some("5m"), None, now, 10),
        Err(HistoryQueryError::InvalidRange(_))
    ));
    assert!(matches!(
        store.history("http.requests", Some(""), None, now, 10),
        Err(HistoryQueryError::InvalidRange(_))
    ));
    assert!(matches!(
        store.history("nope", Some("5m"), None, now, 10),
        Err(HistoryQueryError::InvalidMetric(_))
    ));
    assert_eq!(
        HistoryMetric::parse("tunnel.bytesIn")
            .expect("known metric")
            .as_str(),
        "tunnel.bytesIn"
    );
    assert!(HistoryMetric::parse("http.method").is_err());
    assert_eq!(
        HistoryRange::parse("24h")
            .expect("known range")
            .window_seconds(),
        86_400
    );
    assert_eq!(
        HistoryRange::parse("1m")
            .expect("known range")
            .step_seconds(10),
        10
    );
    assert_eq!(
        HistoryRange::parse("1h")
            .expect("known range")
            .step_seconds(10),
        60
    );

    // 不存在的实例 ID：聚合结果为空（实例存在性由调用方查实例管理器后映射 404）。
    let unknown = store
        .history("http.requests", Some("10m"), Some(id(999)), now, 10)
        .expect("valid UUID query");
    assert!(unknown.points.is_empty());

    // 视图 v_requests_1m / v_metric_1m 与 10s 原始视图可查，分钟桶与 history 一致。
    let check = Connection::open(&db_path).expect("open sqlite for view assertions");
    let mut buckets = Vec::new();
    {
        let mut stmt = check
            .prepare("SELECT bucket, CAST(requests AS INTEGER) FROM v_requests_1m ORDER BY bucket")
            .expect("prepare");
        for row in stmt
            .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            .expect("query")
        {
            buckets.push(row.expect("view row"));
        }
    }
    assert_eq!(buckets, vec![(base, 6), (base + 60, 4)]);
    let metric_sum: i64 = check
        .query_row(
            "SELECT CAST(SUM(value) AS INTEGER) FROM v_metric_1m WHERE name='http.requests'",
            [],
            |row| row.get(0),
        )
        .expect("v_metric_1m sum");
    assert_eq!(metric_sum, 10);
    let raw_rows = query_i64(&check, "SELECT COUNT(*) FROM v_requests_10s");
    assert_eq!(raw_rows, 4, "a@base, b@base, a@base+10, a@base+70");
}

#[test]
fn retention_cleanup_removes_old_rows_in_all_four_tables_direct_and_via_writer() {
    let temp = TempDir::new("retention");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let now = epoch_seconds_now();
    let old_ts = now - 2 * 86_400;
    let cutoff_row_ts = now - 86_400; // 恰好等于 cutoff，不应被删除（严格 ts < cutoff）
    let new_ts = now;

    let insert_rows = |ts: i64, tag: &str| {
        let connection = Connection::open(&db_path).expect("open sqlite for seeding");
        connection
            .execute(
                "INSERT OR REPLACE INTO metric_samples(ts, role, kind, name, dim, value, instance_id) VALUES (?1,'server','delta',?2,NULL,1,NULL)",
                rusqlite::params![ts, format!("seed.{tag}")],
            )
            .expect("seed metric_samples");
        connection
            .execute(
                "INSERT OR REPLACE INTO ip_usage(ts, role, ip, requests, blocked, request_bytes, response_bytes, errors, in_flight) VALUES (?1,'server',?2,1,0,0,0,0,0)",
                rusqlite::params![ts, format!("ip-{tag}")],
            )
            .expect("seed ip_usage");
        connection
            .execute(
                "INSERT OR REPLACE INTO path_usage(ts, role, path, requests, request_bytes, response_bytes, errors) VALUES (?1,'server',?2,1,0,0,0)",
                rusqlite::params![ts, format!("path-{tag}")],
            )
            .expect("seed path_usage");
        connection
            .execute(
                "INSERT OR REPLACE INTO error_stats(ts, role, category, count) VALUES (?1,'server',?2,1)",
                rusqlite::params![ts, format!("cat-{tag}")],
            )
            .expect("seed error_stats");
    };
    insert_rows(old_ts, "old");
    insert_rows(cutoff_row_ts, "cutoff");
    insert_rows(new_ts, "new");

    // 直接清理 API：ts < now - 1*86400 的四表旧行被删除，cutoff 与新行保留。
    let deleted = store.cleanup_expired(now, 1).expect("cleanup succeeds");
    assert_eq!(
        deleted, 4,
        "one old row removed from each of the four tables"
    );
    let check = Connection::open(&db_path).expect("open sqlite for assertions");
    for table in ["metric_samples", "ip_usage", "path_usage", "error_stats"] {
        assert_eq!(
            query_i64(
                &check,
                &format!("SELECT COUNT(*) FROM {table} WHERE ts = {old_ts}")
            ),
            0,
            "{table} old row removed"
        );
        assert_eq!(
            query_i64(
                &check,
                &format!("SELECT COUNT(*) FROM {table} WHERE ts = {cutoff_row_ts}")
            ),
            1,
            "{table} cutoff row kept"
        );
        assert_eq!(
            query_i64(
                &check,
                &format!("SELECT COUNT(*) FROM {table} WHERE ts = {new_ts}")
            ),
            1,
            "{table} new row kept"
        );
    }
    drop(check);

    // 写线程自动清理：热更新保留天数 + request_cleanup，随下一批写入执行。
    insert_rows(old_ts, "old2");
    store.set_retention_days(1);
    store.request_cleanup();
    let batch = trivial_batch();
    assert!(store.try_enqueue(batch));
    store.close();
    let check = Connection::open(&db_path).expect("open sqlite for post-writer assertions");
    for table in ["metric_samples", "ip_usage", "path_usage", "error_stats"] {
        assert_eq!(
            query_i64(
                &check,
                &format!("SELECT COUNT(*) FROM {table} WHERE ts = {old_ts}")
            ),
            0,
            "{table} old rows removed by writer"
        );
        assert_eq!(
            query_i64(
                &check,
                &format!("SELECT COUNT(*) FROM {table} WHERE ts = {new_ts}")
            ),
            1,
            "{table} new row kept by writer"
        );
    }
    assert_eq!(store.stats().write_failures, 0);
}

#[test]
fn queue_full_drops_batches_without_blocking_and_counts_dropped() {
    let temp = TempDir::new("queue");
    let db_path = temp.db_path();
    let store = MetricsStore::open_with_capacity(&db_path, 2);
    // 用外部连接持有写锁，使写线程的下一次事务在 busy_timeout 内阻塞，从而稳定填满队列。
    let blocker = Connection::open(&db_path).expect("open blocker connection");
    blocker
        .execute_batch("BEGIN IMMEDIATE;")
        .expect("acquire write lock");

    let batch = sample_batch();
    let started = Instant::now();
    let mut accepted = 0usize;
    let mut rejected = 0usize;
    for _ in 0..40 {
        if store.try_enqueue(batch.clone()) {
            accepted += 1;
        } else {
            rejected += 1;
        }
    }
    let elapsed = started.elapsed();
    assert!(
        rejected >= 1,
        "capacity 2 queue must reject some of 40 rapid batches"
    );
    assert_eq!(accepted + rejected, 40);
    assert!(
        elapsed < Duration::from_secs(1),
        "try_enqueue must never block (took {elapsed:?})"
    );
    let stats_during = store.stats();
    assert_eq!(stats_during.dropped, rejected as u64);
    assert_eq!(
        stats_during.queue_size,
        accepted.saturating_sub(1),
        "one accepted batch may already be in flight"
    );
    assert!(stats_during.written <= accepted as u64);

    blocker
        .execute_batch("ROLLBACK;")
        .expect("release write lock");
    drop(blocker);
    store.close();
    let stats = store.stats();
    assert_eq!(stats.dropped, rejected as u64);
    assert_eq!(stats.queue_size, 0);
    assert_eq!(
        stats.write_failures, 0,
        "released lock lets writer finish all accepted batches"
    );
    assert_eq!(
        stats.written, accepted as u64,
        "all accepted batches are drained on close"
    );
}

#[test]
fn unwritable_database_is_isolated_and_recovers_on_next_batch() {
    let temp = TempDir::new("unwritable");
    // 把 `metrics` 目录位置替换为同名文件，使 `<tmp>/metrics/metrics.db` 无法创建。
    let metrics_path = temp.root().join("metrics");
    std::fs::create_dir_all(temp.root()).expect("create temp root");
    std::fs::write(&metrics_path, b"not a directory").expect("create blocker file");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let initial_failures = store.stats().write_failures;
    assert!(
        initial_failures >= 1,
        "initial open failure must be counted, got {initial_failures}"
    );
    assert_eq!(store.stats().written, 0);

    let batch = sample_batch();
    assert!(
        store.try_enqueue(batch.clone()),
        "enqueue itself never blocks or panics on a broken database"
    );
    assert!(
        wait_until(Duration::from_secs(3), || store.stats().write_failures
            > initial_failures),
        "writer records the failed batch"
    );
    assert_eq!(store.stats().written, 0);
    assert_eq!(store.stats().dropped, 0);

    // 修复路径：移除同名文件；下一批到达时写线程重连/建库并成功写入。
    std::fs::remove_file(&metrics_path).expect("remove blocker file");
    assert!(
        store.try_enqueue(batch),
        "second batch after fixing the path"
    );
    assert!(
        wait_until(Duration::from_secs(5), || store.stats().written >= 1),
        "writer reconnects and writes the next batch"
    );
    assert!(db_path.exists(), "database is created after recovery");
    assert_eq!(store.stats().dropped, 0);
    let failures_after_recovery = store.stats().write_failures;
    assert!(failures_after_recovery >= initial_failures);
    // 后续查询正常。
    let response = store
        .history("http.requests", Some("1h"), None, epoch_seconds_now(), 10)
        .expect("valid query");
    assert_eq!(
        response.points.iter().map(|point| point.value).sum::<i64>(),
        1,
        "recovered batch is queryable via history"
    );
    store.close();
    store.close();
}

#[test]
fn batches_larger_than_sixteen_snapshots_are_chunked_and_counted() {
    let temp = TempDir::new("chunks");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let metrics = Metrics::enabled();
    let base_id = id(100);
    metrics.instance_state(base_id, InstanceState::Running, 0, "base");
    metrics.request_admitted(base_id, &meta("127.0.0.1", "/chunk", "GET"));
    metrics.request_completed(base_id, 200, 2, Duration::from_millis(1));
    let snapshot = metrics
        .build_snapshots(epoch_seconds_now() - 5, 10, &SnapshotAux::default())
        .global;
    // 20 个真实实例快照 + 1 个系统伪实例快照 = 21 行，应按 16 + 5 分两个事务写入；
    // storage.written 按契约只统计真实实例快照（instance_id IS NOT NULL），系统伪实例不计入。
    let mut instances = Vec::new();
    for index in 0..20u128 {
        instances.push((id(1_000 + index), snapshot.clone()));
    }
    let batch = StoreBatch {
        global: snapshot.clone(),
        instances,
        system: Some(snapshot),
    };
    assert!(store.try_enqueue(batch));
    store.close();
    let stats = store.stats();
    assert_eq!(
        stats.written, 20,
        "20 real instance snapshots; system pseudo-instance is not counted"
    );
    assert_eq!(stats.write_failures, 0);
    assert!(
        stats.last_write_ms < 5_000,
        "lastWriteMs is the most recent successful chunk elapsed, got {}",
        stats.last_write_ms
    );
    let check = Connection::open(&db_path).expect("open sqlite for assertions");
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(DISTINCT instance_id) FROM metric_samples WHERE instance_id IS NOT NULL"
        ),
        20
    );
    let per_instance_rows: i64 = check
        .query_row(
            "SELECT COUNT(*) FROM metric_samples WHERE instance_id='00000000-0000-0000-0000-0000000003e8'",
            [],
            |row| row.get(0),
        )
        .expect("count rows for one instance");
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(*) FROM metric_samples WHERE instance_id IS NULL"
        ),
        per_instance_rows,
        "system snapshot rows use NULL instance_id"
    );
    assert!(per_instance_rows > 0, "chunked rows were committed");
}

#[test]
fn written_counts_only_real_instance_snapshots_and_ignores_system_pseudo_instance_rows() {
    let temp = TempDir::new("written-system");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let metrics = Metrics::enabled();
    let instance = id(42);
    metrics.instance_state(instance, InstanceState::Running, 0, "real-instance");
    metrics.request_admitted(instance, &meta("127.0.0.1", "/written", "GET"));
    metrics.request_completed(instance, 200, 2, Duration::from_millis(1));
    let ts = epoch_seconds_now() - 5;
    let set = metrics.build_snapshots(ts, 10, &SnapshotAux::default());
    let real_snapshot = set.per_instance[&instance].clone();
    let global = set.global.clone();
    // 批次 1：1 个真实实例快照 + 1 个 system 伪实例快照（系统级行写入 instance_id=NULL）。
    let batch_with_system = StoreBatch {
        global: global.clone(),
        instances: vec![(instance, real_snapshot.clone())],
        system: Some(real_snapshot.clone()),
    };
    // 批次 2：只有 system 伪实例快照（没有真实实例），仍应成功写库但不增加 written。
    let system_only = StoreBatch {
        global: global.clone(),
        instances: Vec::new(),
        system: Some(real_snapshot),
    };
    assert!(store.try_enqueue(batch_with_system));
    assert!(store.try_enqueue(system_only));
    store.close();

    let stats = store.stats();
    assert_eq!(
        stats.written, 1,
        "only the single real instance snapshot counts toward written"
    );
    assert_eq!(stats.write_failures, 0);
    assert_eq!(stats.dropped, 0);
    let check = Connection::open(&db_path).expect("open sqlite for written assertions");
    let real_rows = query_i64(
        &check,
        "SELECT COUNT(*) FROM metric_samples WHERE instance_id='00000000-0000-0000-0000-00000000002a'",
    );
    assert!(real_rows > 0, "real instance snapshot rows were written");
    let null_rows = query_i64(
        &check,
        "SELECT COUNT(*) FROM metric_samples WHERE instance_id IS NULL",
    );
    assert_eq!(
        null_rows,
        real_rows * 2,
        "both system pseudo-instance snapshots were written (batch 1 + system-only batch 2) with instance_id NULL, but neither counts toward written"
    );
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(DISTINCT instance_id) FROM metric_samples WHERE instance_id IS NOT NULL"
        ),
        1
    );
}

#[test]
fn partial_chunk_failure_counts_only_committed_real_snapshots_and_reports_failure() {
    let temp = TempDir::new("chunk-failure");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let good_ts = epoch_seconds_now() - 6;
    let bad_ts = good_ts + 1;
    let metrics = Metrics::enabled();
    let base_id = id(500);
    metrics.instance_state(base_id, InstanceState::Running, 0, "chunk-failure");
    metrics.request_admitted(base_id, &meta("127.0.0.1", "/chunk-fail", "GET"));
    metrics.request_completed(base_id, 200, 2, Duration::from_millis(1));
    let mut good_snapshot = metrics
        .build_snapshots(good_ts, 10, &SnapshotAux::default())
        .global;
    let mut bad_snapshot = good_snapshot.clone();
    bad_snapshot.ts = bad_ts;
    good_snapshot.ts = good_ts;

    // 用外部连接创建触发器：仅拒绝 bad_ts 的 metric_samples 插入，使第 2 个 chunk（4 个真实实例 +
    // 1 个 system）失败回滚，而第 1 个 chunk（16 个真实实例 + global usage 行）成功提交。
    let guard = Connection::open(&db_path).expect("open sqlite for trigger");
    guard
        .execute_batch(&format!(
            "CREATE TRIGGER fail_bad_ts BEFORE INSERT ON metric_samples WHEN NEW.ts = {bad_ts} BEGIN SELECT RAISE(ABORT, 'forced chunk failure'); END;"
        ))
        .expect("create failure trigger");

    let mut instances = Vec::new();
    for index in 0..16u128 {
        instances.push((id(2_000 + index), good_snapshot.clone()));
    }
    for index in 16..20u128 {
        instances.push((id(2_000 + index), bad_snapshot.clone()));
    }
    let batch = StoreBatch {
        global: good_snapshot.clone(),
        instances,
        system: Some(bad_snapshot.clone()),
    };
    assert!(store.try_enqueue(batch));
    store.close();

    let stats = store.stats();
    assert_eq!(
        stats.written, 16,
        "only the 16 real snapshots in the first committed chunk count"
    );
    assert_eq!(
        stats.write_failures, 1,
        "the second chunk failure is recorded once"
    );
    assert_eq!(stats.dropped, 0);
    assert!(
        stats.last_write_ms < 5_000,
        "lastWriteMs reflects the last successful chunk (first chunk), got {}",
        stats.last_write_ms
    );
    let check = Connection::open(&db_path).expect("open sqlite for chunk-failure assertions");
    assert_eq!(
        query_i64(
            &check,
            &format!("SELECT COUNT(DISTINCT instance_id) FROM metric_samples WHERE ts = {good_ts} AND instance_id IS NOT NULL")
        ),
        16,
        "first chunk committed its 16 real snapshots"
    );
    assert_eq!(
        query_i64(
            &check,
            &format!("SELECT COUNT(*) FROM metric_samples WHERE ts = {bad_ts}")
        ),
        0,
        "failed second chunk rolled back completely (including its system snapshot rows)"
    );
    assert_eq!(
        query_i64(
            &check,
            &format!("SELECT COUNT(*) FROM ip_usage WHERE ts = {good_ts} AND ip = '127.0.0.1'")
        ),
        1,
        "global usage rows are committed with the first chunk"
    );
    drop(guard);
}

#[test]
fn failed_batch_does_not_overwrite_last_write_ms_or_written() {
    let temp = TempDir::new("last-write");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    assert!(store.try_enqueue(sample_batch()));
    assert!(
        wait_until(Duration::from_secs(5), || {
            let stats = store.stats();
            stats.written >= 1 && stats.queue_size == 0
        }),
        "initial successful batch is written before locking"
    );
    let before = store.stats();
    assert_eq!(before.write_failures, 0);

    // 持有 SQLite 写锁超过 writer 的 busy_timeout(5s)，让下一批写事务失败；失败不得覆盖
    // lastWriteMs（保持上一次成功写入值）也不得增加 written。
    let blocker = Connection::open(&db_path).expect("open blocker connection");
    blocker
        .execute_batch("BEGIN IMMEDIATE;")
        .expect("hold SQLite write lock");
    assert!(store.try_enqueue(sample_batch()));
    let failed = wait_until(Duration::from_secs(9), || store.stats().write_failures >= 1);
    assert!(failed, "writer must report the busy-timeout failure");
    let after_failure = store.stats();
    assert_eq!(after_failure.write_failures, 1);
    assert_eq!(
        after_failure.last_write_ms, before.last_write_ms,
        "a failed batch must not overwrite lastWriteMs with its own (failed) elapsed time"
    );
    assert_eq!(after_failure.written, before.written);
    blocker
        .execute_batch("ROLLBACK;")
        .expect("release write lock");
    drop(blocker);
    store.close();
}

#[test]
fn history_and_trends_degrade_to_empty_when_database_file_is_missing_or_corrupt() {
    let temp = TempDir::new("missing");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let batch = trivial_batch();
    assert!(store.try_enqueue(batch));
    store.close();
    assert!(db_path.exists());
    std::fs::remove_file(&db_path).expect("remove database file");
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{}", db_path.display(), suffix));
        if sidecar.exists() {
            let _ = std::fs::remove_file(sidecar);
        }
    }
    let response = store
        .history("http.requests", Some("1h"), None, epoch_seconds_now(), 10)
        .expect("valid params never fail");
    assert!(response.points.is_empty());
    assert!(store.trend_totals(0, None).is_empty());

    // 损坏的数据库文件同样返回空数据而不是错误/panic。
    std::fs::write(&db_path, b"this is not a sqlite database file").expect("write corrupt db");
    let response = store
        .history("http.requests", Some("1h"), None, epoch_seconds_now(), 10)
        .expect("valid params never fail");
    assert!(response.points.is_empty());
    assert!(store.trend_totals(0, Some(id(1))).is_empty());
}

#[test]
fn error_stats_rows_come_from_global_errors_by_category() {
    let temp = TempDir::new("errors");
    let db_path = temp.db_path();
    let store = MetricsStore::open(&db_path);
    let metrics = Metrics::enabled();
    let a = id(7);
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    metrics.request_admitted(a, &meta("127.0.0.1", "/fail", "GET"));
    metrics.target_dispatched(a, 0);
    metrics.target_outcome(a, &TargetOutcome::failed(0, 4));
    metrics.request_failed(a, Some(502), "target", Duration::from_millis(5));
    let ts = epoch_seconds_now() - 5;
    let set = metrics.build_snapshots(ts, 10, &SnapshotAux::default());
    assert!(store.try_enqueue(StoreBatch::from_snapshot_set(&set)));
    store.close();
    let check = Connection::open(&db_path).expect("open sqlite");
    let (category, count): (String, i64) = check
        .query_row(
            "SELECT category, count FROM error_stats WHERE ts=?1 AND role='server'",
            [ts],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .expect("error_stats row");
    assert_eq!((category.as_str(), count), ("target", 1));
    assert_eq!(
        query_i64(&check, "SELECT COUNT(*) FROM error_stats WHERE count = 0"),
        0
    );
    // 错误分类不重复写为 metric_samples count 行。
    assert_eq!(
        query_i64(
            &check,
            "SELECT COUNT(*) FROM metric_samples WHERE kind='count' AND name='errors'"
        ),
        0
    );
    let delta_errors: f64 = check
        .query_row(
            "SELECT SUM(value) FROM metric_samples WHERE kind='delta' AND name='errors'",
            [],
            |row| row.get(0),
        )
        .expect("delta errors");
    assert_eq!(delta_errors, 1.0);
}
