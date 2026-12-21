//! `MetricsService` 契约测试：初始零快照、周期发布/落库/历史、热禁用与恢复不丢累计且不补记停用流量、
//! 配置通知重排周期、关闭时最终入队并排空写队列、进程/存储健康字段。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use httpx_metrics::*;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        Self(std::env::temp_dir().join(format!(
            "httpx-metrics-service-{label}-{}",
            Uuid::new_v4().simple()
        )))
    }

    fn db_path(&self) -> PathBuf {
        self.0.join("data").join("metrics").join("metrics.db")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn shared_settings(initial: MetricsSettings) -> Arc<Mutex<MetricsSettings>> {
    Arc::new(Mutex::new(initial))
}

fn provider(
    settings: &Arc<Mutex<MetricsSettings>>,
) -> impl Fn() -> MetricsSettings + Send + Sync + 'static {
    let shared = Arc::clone(settings);
    move || *shared.lock().expect("settings lock")
}

async fn wait_until_async(timeout: Duration, mut predicate: impl FnMut() -> bool) -> bool {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if predicate() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

fn meta(path: &str) -> RequestMeta {
    RequestMeta::new("127.0.0.1".parse().expect("test IP"), path, "GET")
}

fn one_success(metrics: &Metrics, instance: Uuid, path: &str, bytes: u64) {
    metrics.request_admitted(instance, &meta(path));
    metrics.request_body_read(instance, 0);
    metrics.target_dispatched(instance, 0);
    metrics.target_outcome(instance, &TargetOutcome::completed(200, bytes, 2));
    metrics.request_completed(instance, 200, bytes, Duration::from_millis(3));
}

fn db_ends_with_metrics_db(path: &Path) -> bool {
    let text = path.to_string_lossy().replace('\\', "/");
    text.ends_with("/data/metrics/metrics.db")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn service_publishes_initial_and_periodic_snapshots_persists_history_and_drains_on_shutdown()
{
    let temp = TempDir::new("lifecycle");
    let db_path = temp.db_path();
    let settings = shared_settings(MetricsSettings {
        enabled: true,
        interval_seconds: 1,
        ..MetricsSettings::default()
    });
    let cancel = CancellationToken::new();
    let service = MetricsService::start(provider(&settings), &db_path, cancel.clone());
    let store = service.store();

    // ── 初始零快照（尚未到首个 tick） ──
    let initial = service.latest();
    assert!(initial.enabled);
    assert!(initial.global.enabled);
    assert_eq!(initial.global.role, "server");
    assert_eq!(initial.global.interval_seconds, 1);
    assert_eq!(initial.ts, initial.global.ts);
    assert!(initial.global.ts > 0);
    for key in TOTALS_KEYS {
        assert_eq!(initial.global.totals[key], 0, "initial totals {key}");
    }
    for key in DELTA_KEYS {
        assert_eq!(initial.global.deltas[key], 0, "initial deltas {key}");
    }
    assert_eq!(initial.global.methods.len(), 10);
    assert_eq!(initial.global.status_classes.len(), 10);
    assert_eq!(initial.global.rates.len(), 27);
    assert_eq!(initial.global.trends.len(), 20);
    assert!(initial.global.instances.is_empty());
    assert!(initial.per_instance.is_empty());
    assert!(initial.system.is_none());
    assert!(initial.global.ips.is_empty());
    assert!(initial.global.paths.is_empty());
    assert_eq!(initial.global.tunnel.compression_level, 12);
    assert_eq!(initial.global.tunnel.window, "512KB");
    assert_eq!(initial.global.tunnel.packets_out_by_type.len(), 9);
    // 进程/存储健康字段。
    let process = &initial.global.process;
    assert!(process.uptime_seconds > 0);
    assert!(process.cpu_percent >= 0.0);
    assert!(process.rss_bytes > 0);
    assert!(process.threads >= 1);
    let storage = &initial.global.storage;
    assert_eq!(storage.queue_size, 0);
    assert_eq!(storage.written, 0);
    assert_eq!(storage.dropped, 0);
    assert_eq!(storage.write_failures, 0);
    assert!(Path::new(&storage.db_path).is_absolute());
    assert!(
        db_ends_with_metrics_db(&db_path),
        "db path must be <dataDir>/metrics/metrics.db: {}",
        db_path.display()
    );
    assert!(
        db_path.exists(),
        "metrics service creates the SQLite database at startup"
    );

    let initial_value = service.api_value(None).expect("initial api value");
    assert_eq!(initial_value["enabled"], true);
    assert_eq!(initial_value["role"], "server");
    assert_eq!(initial_value["totals"]["http.requests"], 0);
    assert!(initial_value["instances"]
        .as_array()
        .is_some_and(Vec::is_empty));

    // ── 产生流量，等待周期发布（interval=1s） ──
    let metrics = service.metrics();
    assert!(metrics.is_enabled());
    let a = Uuid::from_u128(0xAA);
    metrics.instance_state(a, InstanceState::Running, 1, "api-a");
    one_success(&metrics, a, "/ok", 10);
    let published = wait_until_async(Duration::from_secs(4), || {
        let latest = service.latest();
        latest.ts > initial.ts && latest.global.totals["http.requests"] == 1
    })
    .await;
    assert!(
        published,
        "first periodic tick must publish totals within ~1s"
    );

    let latest = service.latest();
    assert_eq!(latest.global.totals["http.requests"], 1);
    assert_eq!(latest.global.totals["requests.completed"], 1);
    assert_eq!(latest.global.totals["http.responseBytes"], 10);
    assert_eq!(latest.global.totals["target.requests"], 1);
    assert_eq!(latest.global.deltas["http.requests"], 1);
    assert_eq!(latest.global.instances.len(), 1);
    assert_eq!(latest.global.instances[0].id, a);
    assert_eq!(latest.global.instances[0].name, "api-a");
    assert_eq!(latest.global.instances[0].state, InstanceState::Running);
    assert_eq!(latest.global.instances[0].connected_clients, 1);
    assert_eq!(latest.global.gauges["connectedClients"], 1);
    assert_eq!(latest.global.ips.len(), 1);
    assert_eq!(latest.global.ips[0].ip, "127.0.0.1");
    assert_eq!(latest.global.paths[0].path, "/ok");
    assert_eq!(
        latest.global.process.uptime_seconds,
        latest.global.uptime_seconds
    );
    let api_value = service.api_value(None).expect("global api value");
    assert_eq!(api_value["totals"]["http.requests"], 1);
    let instance_value = service.api_value(Some(a)).expect("instance api value");
    assert_eq!(instance_value["totals"]["http.requests"], 1);
    assert_eq!(
        instance_value["instances"].as_array().map(Vec::len),
        Some(1)
    );
    assert!(service.api_value(Some(Uuid::from_u128(0xDEAD))).is_none());

    // ── 异步写库：storage.written 增加且 history 可查 ──
    let written = wait_until_async(Duration::from_secs(4), || store.stats().written >= 1).await;
    assert!(
        written,
        "writer persists the published snapshot: {:?}",
        store.stats()
    );
    let stored = store.stats();
    assert_eq!(stored.write_failures, 0);
    assert_eq!(stored.dropped, 0);
    assert_eq!(stored.queue_size, 0);
    let now = epoch_seconds_now();
    let history = store
        .history("http.requests", Some("1m"), None, now, 1)
        .expect("history query is valid");
    assert_eq!(
        history.points.iter().map(|point| point.value).sum::<i64>(),
        1
    );
    let per_instance = store
        .history("http.requests", Some("1m"), Some(a), now, 1)
        .expect("valid query");
    assert_eq!(
        per_instance
            .points
            .iter()
            .map(|point| point.value)
            .sum::<i64>(),
        1
    );

    // ── 第二周期无新事件：deltas 归零，totals 保持 ──
    let first_tick_ts = latest.ts;
    let next_tick = wait_until_async(Duration::from_secs(3), || {
        service.latest().ts > first_tick_ts
    })
    .await;
    assert!(next_tick, "a second tick fires after another interval");
    let second = service.latest();
    assert_eq!(second.global.totals["http.requests"], 1);
    assert_eq!(second.global.deltas["http.requests"], 0);
    assert!(second.global.ips_from_previous_period);
    assert_eq!(second.global.ips.len(), 1);

    // ── 关闭：取消令牌 → 最终快照入队 → 写队列排空 → 任务退出 ──
    one_success(&metrics, a, "/final", 20);
    cancel.cancel();
    service.wait_for_shutdown().await;
    let final_stats = store.stats();
    assert_eq!(final_stats.write_failures, 0);
    assert_eq!(final_stats.dropped, 0);
    assert_eq!(final_stats.queue_size, 0);
    let history_after = store
        .history("http.requests", Some("1m"), None, epoch_seconds_now(), 1)
        .expect("valid query");
    assert_eq!(
        history_after
            .points
            .iter()
            .map(|point| point.value)
            .sum::<i64>(),
        2,
        "final snapshot is enqueued and drained before exit"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn service_hot_disable_and_reenable_keeps_counters_and_skips_disabled_traffic() {
    let temp = TempDir::new("toggle");
    let db_path = temp.db_path();
    let settings = shared_settings(MetricsSettings {
        enabled: true,
        interval_seconds: 1,
        ..MetricsSettings::default()
    });
    let service = MetricsService::start(provider(&settings), &db_path, CancellationToken::new());
    let store = service.store();
    let metrics = service.metrics();
    let a = Uuid::from_u128(0xBB);
    metrics.instance_state(a, InstanceState::Running, 0, "api-b");

    one_success(&metrics, a, "/before", 5);
    assert!(
        wait_until_async(Duration::from_secs(4), || service.latest().global.totals
            ["http.requests"]
            == 1)
        .await,
        "baseline request published"
    );
    assert!(wait_until_async(Duration::from_secs(4), || store.stats().written >= 1).await);

    // 热禁用：通知后立即返回禁用简化快照（≤2s，实际毫秒级）。
    settings.lock().expect("settings lock").enabled = false;
    service.notify_config_changed();
    let disabled = wait_until_async(Duration::from_secs(2), || {
        service.api_value(None).is_some_and(|value| {
            value == serde_json::json!({"enabled": false, "ts": value["ts"].clone()})
        }) && service
            .api_value(None)
            .is_some_and(|value| value["enabled"] == false)
    })
    .await;
    assert!(
        disabled,
        "notify_config_changed switches the API to the disabled form within 2s"
    );
    assert!(!metrics.is_enabled());
    let disabled_value = service.api_value(None).expect("disabled value");
    assert_eq!(
        disabled_value.as_object().map(|object| object.len()),
        Some(2),
        "disabled form only has enabled and ts"
    );
    assert_eq!(disabled_value["enabled"], false);
    assert!(disabled_value["ts"].as_i64().is_some_and(|ts| ts > 0));
    // 禁用前发布的数据仍保留在 latest 中（快照被禁用形态遮蔽，不重置累计）。
    assert_eq!(service.latest().global.totals["http.requests"], 1);

    let written_before = store.stats().written;
    // 禁用期间进入的请求不采集。
    for _ in 0..3 {
        one_success(&metrics, a, "/disabled", 9);
    }
    tokio::time::sleep(Duration::from_millis(1400)).await;
    assert_eq!(
        store.stats().written,
        written_before,
        "disabled ticks neither build nor persist samples"
    );
    assert_eq!(
        service.latest().global.totals["http.requests"],
        1,
        "disabled traffic is not counted"
    );
    assert_eq!(service.api_value(None).expect("disabled")["enabled"], false);

    // 热恢复：≤2s 内恢复完整快照；累计从停用前的 1 继续，不补记禁用期间的 3 次。
    settings.lock().expect("settings lock").enabled = true;
    service.notify_config_changed();
    let reenabled = wait_until_async(Duration::from_secs(2), || {
        service
            .api_value(None)
            .is_some_and(|value| value["enabled"] == true && value.get("totals").is_some())
    })
    .await;
    assert!(
        reenabled,
        "re-enable restores the full snapshot form within 2s"
    );
    one_success(&metrics, a, "/after", 7);
    let resumed = wait_until_async(Duration::from_secs(4), || {
        let latest = service.latest();
        latest.global.totals["http.requests"] == 2
            && latest.global.totals["http.responseBytes"] == 12
    })
    .await;
    assert!(
        resumed,
        "new traffic after re-enable is counted cumulatively on top of pre-disable totals"
    );
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let latest = service.latest();
    assert_eq!(
        latest.global.totals["http.requests"], 2,
        "disabled-period requests never appear later"
    );
    assert_eq!(latest.global.totals["http.responseBytes"], 12);
    assert_eq!(
        latest.global.deltas["http.requests"], 0,
        "after the publishing tick a quiet period has zero deltas"
    );
    assert!(store.stats().written > written_before);

    service.shutdown();
    service.wait_for_shutdown().await;
    // 历史库中只有启用期间的两次请求（禁用期间的 3 次从未入库）。
    let history = store
        .history("http.requests", Some("1m"), Some(a), epoch_seconds_now(), 1)
        .expect("valid query");
    assert_eq!(
        history.points.iter().map(|point| point.value).sum::<i64>(),
        2
    );
    assert_eq!(store.stats().write_failures, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn service_starts_disabled_and_interval_change_via_notify_reschedules_next_tick() {
    // 初始禁用：API 直接返回禁用简化体，不采样不落库。
    let temp = TempDir::new("disabled-start");
    let db_path = temp.db_path();
    let settings = shared_settings(MetricsSettings {
        enabled: false,
        interval_seconds: 1,
        ..MetricsSettings::default()
    });
    let service = MetricsService::start(provider(&settings), &db_path, CancellationToken::new());
    let store = service.store();
    let metrics = service.metrics();
    assert!(!metrics.is_enabled());
    let value = service.api_value(None).expect("disabled value");
    assert_eq!(value["enabled"], false);
    assert_eq!(value.as_object().map(|object| object.len()), Some(2));
    let a = Uuid::from_u128(0xCC);
    one_success(&metrics, a, "/ignored", 3);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(
        store.stats().written,
        0,
        "disabled at startup: no writes even after a period"
    );
    assert!(service
        .latest()
        .global
        .totals
        .values()
        .all(|value| *value == 0));

    // 启用并采用较长周期 60s：notify 立即启用，但不应该等 60s 才更新；随后把周期改为 1s 验证重排。
    {
        let mut guard = settings.lock().expect("settings lock");
        guard.enabled = true;
        guard.interval_seconds = 60;
    }
    service.notify_config_changed();
    assert!(wait_until_async(Duration::from_secs(2), || metrics.is_enabled()).await);
    let enabled_ts = service.latest().ts;
    one_success(&metrics, a, "/after-enable", 4);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        service.latest().totals_http_requests_for_test(),
        0,
        "with a 60s interval no tick has fired yet"
    );
    // 把周期热改为 1s：从 notify 时刻起 1s 后排下一次 tick。
    settings.lock().expect("settings lock").interval_seconds = 1;
    service.notify_config_changed();
    let ticked = wait_until_async(Duration::from_millis(2500), || {
        service.latest().ts > enabled_ts
    })
    .await;
    assert!(
        ticked,
        "interval change takes effect from the notify moment (≤2s)"
    );
    let latest = service.latest();
    assert_eq!(latest.interval_seconds, 1);
    assert_eq!(service.interval_seconds(), 1);
    assert_eq!(latest.global.totals["http.requests"], 1);
    assert_eq!(latest.global.totals["http.responseBytes"], 4);
    assert!(wait_until_async(Duration::from_secs(4), || store.stats().written >= 1).await);

    service.shutdown();
    service.wait_for_shutdown().await;
    assert_eq!(store.stats().write_failures, 0);
    assert_eq!(store.stats().dropped, 0);
}

trait SnapshotTestExt {
    fn totals_http_requests_for_test(&self) -> i64;
}

impl SnapshotTestExt for SnapshotSet {
    fn totals_http_requests_for_test(&self) -> i64 {
        self.global
            .totals
            .get("http.requests")
            .copied()
            .unwrap_or(-1)
    }
}
