//! `MetricsService`：指标调度服务 —— 初始零快照、1s 速率采样、周期汇总、热配置通知与关闭排空。
//!
//! 运行模型（`docs/architecture.md` §10.2）：
//! - `sampler` 任务每 1 秒调用 [`Metrics::sample`] 更新 60 槽速率窗口；
//! - `reporter` 任务在 `next_tick = 上次 tick + intervalSeconds` 时构建快照：查询 SQLite 趋势、
//!   采样进程/存储指标、调用 [`Metrics::build_snapshots`]、更新 `latest` 并**非阻塞**入队写库；
//! - [`MetricsService::notify_config_changed`] 唤醒 reporter 立即应用 enabled/interval/limits/retention
//!   配置（`metricsEnabled=false` 立即输出禁用简化快照；interval 实际变化时立即发布一份新周期的
//!   完整快照，`/api/metrics/snapshot` 的 `intervalSeconds`/`ts` 即时刷新，并从该时刻按新周期排
//!   下一次 tick；≤2s 生效）；禁用期间不采样、不汇总、不落库，累计计数器不归零、不补记停用期间流量；
//! - 取消 `CancellationToken`（或调用 [`MetricsService::shutdown`]）后：reporter 做最后一次快照入队
//!   （启用时）、[`MetricsStore::close`] 排空队列写库并 join 写线程，sampler 退出；[`MetricsService::wait_for_shutdown`]
//!   等待两个任务结束。所有失败被捕获记日志，不使任务退出。

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use sysinfo::{Pid, ProcessesToUpdate, System};
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::registry::{Metrics, TREND_WINDOWS};
use crate::snapshot::{ProcessMetrics, SnapshotAux, SnapshotSet};
use crate::store::{epoch_seconds_now, MetricsStore, StoreBatch};

/// 指标服务的运行配置（由 `config_provider` 每次读取当前服务端配置投影而来）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MetricsSettings {
    /// `metricsEnabled`：是否采集/汇总/落库。
    pub enabled: bool,
    /// `metricsIntervalSeconds`：汇总周期秒数（1–3600；最小按 1 处理）。
    pub interval_seconds: u16,
    /// `metricsMaxIps`：每周期内存 IP 键上限。
    pub max_ips: u32,
    /// `metricsMaxPaths`：每周期内存路径键上限。
    pub max_paths: u32,
    /// `metricsStoreTopIps`：快照 Top IP 普通行上限。
    pub store_top_ips: u16,
    /// `metricsStoreTopPaths`：快照 Top 路径普通行上限。
    pub store_top_paths: u16,
    /// `metricsRetentionDays`：历史库保留天数。
    pub retention_days: u16,
}

impl Default for MetricsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            interval_seconds: 10,
            max_ips: 10_000,
            max_paths: 1_000,
            store_top_ips: 100,
            store_top_paths: 100,
            retention_days: 7,
        }
    }
}

/// 进程健康采样器（基于 `sysinfo`；构造时记录启动时刻，`collect` 在 `&mut self` 上刷新）。
struct ProcessCollector {
    system: Option<System>,
    pid: Pid,
    started: Instant,
}

impl ProcessCollector {
    fn new() -> Self {
        Self {
            system: System::new().ok(),
            pid: Pid::from_u32(std::process::id()),
            started: Instant::now(),
        }
    }

    fn collect(&mut self) -> ProcessMetrics {
        let uptime_seconds = self.started.elapsed().as_secs().max(1);
        let process = match self.system.as_mut() {
            Some(system) => {
                let _ = system.refresh_processes(ProcessesToUpdate::Some(&[self.pid]), true);
                system.process(self.pid)
            }
            None => None,
        };
        let rss_bytes = process.map_or(1, |value| value.memory().max(1));
        let cpu_percent = process.map_or(0.0, |value| f64::from(value.cpu_usage().max(0.0)));
        let threads = process.map_or(1, |value| {
            value.tasks().map_or(1, |tasks| tasks.len().max(1) as u64)
        });
        ProcessMetrics {
            uptime_seconds,
            cpu_percent,
            rss_bytes,
            threads,
        }
    }
}

/// 指标服务内部共享状态（供 `MetricsService` 的访问器与 `shutdown` 使用）。
struct ServiceShared {
    config_notify: Notify,
    stopped_notify: Notify,
    stopped: AtomicBool,
    interval_seconds: AtomicU32,
}

fn write_latest(latest: &RwLock<SnapshotSet>, value: SnapshotSet) {
    let mut guard = latest
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *guard = value;
}

fn read_latest(latest: &RwLock<SnapshotSet>) -> SnapshotSet {
    latest
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

/// 把配置应用到指标句柄与存储（enabled、限额、保留天数）。
fn apply_settings(metrics: &Metrics, store: &MetricsStore, settings: &MetricsSettings) {
    metrics.set_enabled(settings.enabled);
    metrics.configure_limits(
        settings.max_ips,
        settings.max_paths,
        u32::from(settings.store_top_ips),
        u32::from(settings.store_top_paths),
    );
    store.set_retention_days(settings.retention_days);
}

/// 立即把新的汇总周期写入最新快照（`SnapshotSet` 顶层与其中实际被 `/api/metrics/snapshot`
/// 序列化的 global / per-instance / system `Snapshot.interval_seconds`），不等待下一次 tick。
fn refresh_snapshot_interval(set: &mut SnapshotSet, interval: u32) {
    set.interval_seconds = interval;
    set.global.interval_seconds = interval;
    for snapshot in set.per_instance.values_mut() {
        snapshot.interval_seconds = interval;
    }
    if let Some(system) = set.system.as_mut() {
        system.interval_seconds = interval;
    }
}

/// 收集趋势（1m/10m/1h/24h 历史增量和）、进程与存储指标，构建 `build_snapshots` 的辅助数据。
fn collect_aux(
    metrics: &Metrics,
    store: &MetricsStore,
    process: &mut ProcessCollector,
    now_epoch: i64,
) -> SnapshotAux {
    let mut aux = SnapshotAux {
        trends_global: Default::default(),
        trends_by_instance: Default::default(),
        process: process.collect(),
        storage: store.stats(),
    };
    let instance_ids = metrics.instance_ids();
    for (label, window_seconds) in TREND_WINDOWS {
        let since = now_epoch.saturating_sub(window_seconds);
        for (name, value) in store.trend_totals(since, None) {
            aux.trends_global.insert(format!("{name}@{label}"), value);
        }
        for id in &instance_ids {
            let totals = store.trend_totals(since, Some(*id));
            if totals.is_empty() {
                continue;
            }
            let entry = aux.trends_by_instance.entry(*id).or_default();
            for (name, value) in totals {
                entry.insert(format!("{name}@{label}"), value);
            }
        }
    }
    aux
}

/// 构建一次完整快照（不修改 `latest`、不入队）；供初始零快照、周期 tick、最终 tick 复用。
fn build_full_snapshot(
    metrics: &Metrics,
    store: &MetricsStore,
    process: &mut ProcessCollector,
    now_epoch: i64,
    interval_seconds: u32,
) -> SnapshotSet {
    let aux = collect_aux(metrics, store, process, now_epoch);
    metrics.build_snapshots(now_epoch, interval_seconds, &aux)
}

/// 指标调度服务句柄。
///
/// 通过 [`MetricsService::start`] 创建；`metrics()` 交给数据面埋点，`store()` 交给管理 API 做
/// history/trend 查询，`api_value()`/`latest()` 提供快照；配置变更后调用 `notify_config_changed()`；
/// 关闭时调用 `shutdown()` 并 `wait_for_shutdown().await`（或取消传入的 `CancellationToken` 后再等待）。
pub struct MetricsService {
    metrics: Metrics,
    store: MetricsStore,
    latest: Arc<RwLock<SnapshotSet>>,
    shared: Arc<ServiceShared>,
    cancel: CancellationToken,
    reporter: JoinHandle<()>,
    sampler: JoinHandle<()>,
}

impl MetricsService {
    /// 启动指标服务（必须在 Tokio 运行时上下文中调用）。
    ///
    /// - `config_provider`：每次调用返回当前 `MetricsSettings`（通常投影自 `ConfigStore.values`）；
    /// - `metrics_db_path`：SQLite 文件路径（通常为 `<dataDir>/metrics/metrics.db`；父目录由 store 自动创建）；
    /// - `cancel`：外部取消令牌；取消后 reporter 做最终快照并入队、关闭 store 排空队列，随后任务退出。
    ///
    /// 启动时立即生成零值初始快照（`ts = 启动时刻`、`intervalSeconds` 当前值；若初始配置为禁用，
    /// 快照按禁用简化形态返回）；首个周期 tick 在 `intervalSeconds` 之后。
    pub fn start<F>(
        config_provider: F,
        metrics_db_path: impl Into<PathBuf>,
        cancel: CancellationToken,
    ) -> Self
    where
        F: Fn() -> MetricsSettings + Send + Sync + 'static,
    {
        let initial = config_provider();
        let metrics = Metrics::new(initial.enabled);
        metrics.configure_limits(
            initial.max_ips,
            initial.max_paths,
            u32::from(initial.store_top_ips),
            u32::from(initial.store_top_paths),
        );
        let db_path = metrics_db_path.into();
        let store = MetricsStore::open(&db_path);
        store.set_retention_days(initial.retention_days);
        store.request_cleanup();

        let mut process = ProcessCollector::new();
        let now = epoch_seconds_now();
        let interval = u32::from(initial.interval_seconds.max(1));
        let mut initial_set = build_full_snapshot(&metrics, &store, &mut process, now, interval);
        initial_set.enabled = initial.enabled;
        initial_set.ts = now;
        initial_set.interval_seconds = interval;
        let latest = Arc::new(RwLock::new(initial_set));
        let shared = Arc::new(ServiceShared {
            config_notify: Notify::new(),
            stopped_notify: Notify::new(),
            stopped: AtomicBool::new(false),
            interval_seconds: AtomicU32::new(interval),
        });
        let service_cancel = cancel.child_token();

        // ── sampler：每 1s 对速率窗口采样（禁用时 Metrics::sample 自身直接返回） ──
        let sampler_metrics = metrics.clone();
        let sampler_cancel = service_cancel.clone();
        let sampler = tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_secs(1));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            ticker.tick().await;
            loop {
                tokio::select! {
                    _ = sampler_cancel.cancelled() => break,
                    _ = ticker.tick() => sampler_metrics.sample(),
                }
            }
        });

        // ── reporter：周期汇总 + 热配置 + 关闭排空 ──
        let reporter_metrics = metrics.clone();
        let reporter_store = store.clone();
        let reporter_latest = Arc::clone(&latest);
        let reporter_shared = Arc::clone(&shared);
        let reporter_cancel = service_cancel.clone();
        let reporter = tokio::spawn(async move {
            let mut process = process;
            let settings = config_provider();
            let mut next_tick = tokio::time::Instant::now()
                + Duration::from_secs(u64::from(settings.interval_seconds.max(1)));
            loop {
                let notified = reporter_shared.config_notify.notified();
                tokio::select! {
                    _ = reporter_cancel.cancelled() => {
                        let final_settings = config_provider();
                        if final_settings.enabled {
                            apply_settings(&reporter_metrics, &reporter_store, &final_settings);
                            let now = epoch_seconds_now();
                            let interval = u32::from(final_settings.interval_seconds.max(1));
                            let set = build_full_snapshot(&reporter_metrics, &reporter_store, &mut process, now, interval);
                            write_latest(&reporter_latest, set.clone());
                            let _ = reporter_store.try_enqueue(StoreBatch::from_snapshot_set(&set));
                        }
                        reporter_store.close();
                        reporter_shared.stopped.store(true, Ordering::Release);
                        reporter_shared.stopped_notify.notify_waiters();
                        break;
                    }
                    _ = notified => {
                        let new_settings = config_provider();
                        apply_settings(&reporter_metrics, &reporter_store, &new_settings);
                        reporter_store.request_cleanup();
                        let interval = u32::from(new_settings.interval_seconds.max(1));
                        reporter_shared.interval_seconds.store(interval, Ordering::Relaxed);
                        next_tick = tokio::time::Instant::now() + Duration::from_secs(u64::from(interval));
                        if !new_settings.enabled {
                            let mut current = read_latest(&reporter_latest);
                            current.enabled = false;
                            current.ts = epoch_seconds_now();
                            refresh_snapshot_interval(&mut current, interval);
                            write_latest(&reporter_latest, current);
                        } else {
                            let current = read_latest(&reporter_latest);
                            if current.interval_seconds != interval {
                                // interval 实际变化：立即发布一份新周期的完整快照（ts=now、新
                                // intervalSeconds、最新累计 counters），等价于一次提前的 tick：
                                // `/api/metrics/snapshot` 在 notify 后立刻报告新周期（≤2s 热生效），
                                // 之后的 tick 从本时刻起按新周期重排与推进（1→3 后下一 tick ~3s，
                                // 不再等待旧周期，也不沿用旧 ts 造成首步长失真）。
                                let now = epoch_seconds_now();
                                let set = build_full_snapshot(
                                    &reporter_metrics,
                                    &reporter_store,
                                    &mut process,
                                    now,
                                    interval,
                                );
                                write_latest(&reporter_latest, set.clone());
                                let _ = reporter_store
                                    .try_enqueue(StoreBatch::from_snapshot_set(&set));
                            } else {
                                // interval 未变（如禁用→恢复或其它 metrics 限额/保留期变更）：
                                // 立即恢复/保持完整快照外形并刷新 intervalSeconds，不额外发布样本。
                                let mut refreshed = current;
                                refreshed.enabled = true;
                                refresh_snapshot_interval(&mut refreshed, interval);
                                write_latest(&reporter_latest, refreshed);
                            }
                        }
                    }
                    _ = tokio::time::sleep_until(next_tick) => {
                        let tick_settings = config_provider();
                        apply_settings(&reporter_metrics, &reporter_store, &tick_settings);
                        let interval = u32::from(tick_settings.interval_seconds.max(1));
                        reporter_shared.interval_seconds.store(interval, Ordering::Relaxed);
                        let now = epoch_seconds_now();
                        if tick_settings.enabled {
                            let set = build_full_snapshot(&reporter_metrics, &reporter_store, &mut process, now, interval);
                            write_latest(&reporter_latest, set.clone());
                            let _ = reporter_store.try_enqueue(StoreBatch::from_snapshot_set(&set));
                        } else {
                            let mut current = read_latest(&reporter_latest);
                            current.enabled = false;
                            current.ts = now;
                            current.interval_seconds = interval;
                            write_latest(&reporter_latest, current);
                        }
                        next_tick = tokio::time::Instant::now() + Duration::from_secs(u64::from(interval));
                    }
                }
            }
        });

        Self {
            metrics,
            store,
            latest,
            shared,
            cancel: service_cancel,
            reporter,
            sampler,
        }
    }

    /// 数据面埋点句柄（克隆共享同一状态；交给 `httpx-proxy`/`httpx-tunnel`）。
    pub fn metrics(&self) -> Metrics {
        self.metrics.clone()
    }

    /// 历史存储句柄（用于 `history`/`trend_totals`/`stats` 只读查询）。
    pub fn store(&self) -> MetricsStore {
        self.store.clone()
    }

    /// 最近一次发布的最新快照集合（克隆）。
    pub fn latest(&self) -> SnapshotSet {
        read_latest(&self.latest)
    }

    /// 生成 `GET /api/metrics/snapshot[?instanceId=]` 的响应 JSON 值。
    ///
    /// 禁用态返回 `Some({"enabled":false,"ts":...})`；启用态无 `instanceId` 返回全局快照；带
    /// `instanceId` 返回该实例快照（尚未进入快照的实例返回 `None`，调用方应先校验实例存在并映射 404）。
    pub fn api_value(&self, instance: Option<Uuid>) -> Option<serde_json::Value> {
        read_latest(&self.latest).api_value(instance)
    }

    /// 通知 reporter 配置已变更（`metricsEnabled`/`metricsIntervalSeconds`/限额/保留期）：
    /// 立即应用新配置并重排下一次 tick（从当前时刻按新周期计；禁用态立即切到简化快照）；
    /// interval 实际变化时立即发布一份新周期的完整快照，`/api/metrics/snapshot` 的
    /// `intervalSeconds`/`ts` 即时刷新（无需等待下一次 tick）。
    pub fn notify_config_changed(&self) {
        self.shared.config_notify.notify_one();
    }

    /// 当前已知的汇总周期秒数（reporter 正在使用的值）。
    pub fn interval_seconds(&self) -> u32 {
        self.shared.interval_seconds.load(Ordering::Relaxed)
    }

    /// 请求关闭：取消内部令牌，通知 sampler/reporter 退出（reporter 会做最终快照入队并排空写队列）。
    /// 之后用 [`MetricsService::wait_for_shutdown`] 等待任务结束。幂等。
    pub fn shutdown(&self) {
        self.cancel.cancel();
    }

    /// 是否已完成关闭（reporter 已排空写队列并退出）。
    pub fn is_stopped(&self) -> bool {
        self.shared.stopped.load(Ordering::Acquire)
    }

    /// 等待服务完全停止（reporter 已关闭 store 并 join 写线程、sampler 已退出）；应在 `shutdown()`
    /// 或取消外部 `CancellationToken` 之后调用。消费 `self`。
    pub async fn wait_for_shutdown(self) {
        while !self.shared.stopped.load(Ordering::Acquire) {
            let notified = self.shared.stopped_notify.notified();
            if self.shared.stopped.load(Ordering::Acquire) {
                break;
            }
            notified.await;
        }
        let _ = self.reporter.await;
        let _ = self.sampler.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_match_server_config_defaults() {
        let settings = MetricsSettings::default();
        assert!(settings.enabled);
        assert_eq!(settings.interval_seconds, 10);
        assert_eq!(settings.max_ips, 10_000);
        assert_eq!(settings.max_paths, 1_000);
        assert_eq!(settings.store_top_ips, 100);
        assert_eq!(settings.store_top_paths, 100);
        assert_eq!(settings.retention_days, 7);
    }
}
