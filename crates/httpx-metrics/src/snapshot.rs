//! 指标快照的序列化模型：与 `docs/api-contract.md` §4.8 的 `GET /api/metrics/snapshot` JSON 字段一致。
//!
//! - [`Snapshot`]：启用态完整快照（全局或按实例过滤后的同一外形）；
//! - [`InstanceSnapshot`]：`instances[]` 中的单实例摘要；
//! - [`SnapshotSet`]：`MetricsService` 持有的最近汇总结果（全局快照 + 每实例快照 + 可选系统级快照），
//!   负责按 `instanceId` 选择返回体以及 `enabled=false` 简化形态；
//! - [`HistoryPoint`] / [`HistoryResponse`]：`GET /api/metrics/history` 响应 DTO。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// 整数指标映射（totals / deltas / trends / gauges / gaugePeaks / methods / statusClasses /
/// errorsByCategory / buckets）；键名使用契约中的点分名称（如 `http.requests`、`latency.server.10ms`）。
pub type MetricMap = BTreeMap<String, i64>;
/// 速率映射（`<source>@1s|@10s|@1m` → 每秒平均速率，可为小数）。
pub type RateMap = BTreeMap<String, f64>;

/// 启用态完整快照（`GET /api/metrics/snapshot` 200 的 JSON 外形）。
///
/// 所有顶层字段始终存在（空数据时计数为 0、数组为空或只含零值键）。`ts` 为最近一次汇总周期的
/// epoch 秒；`role` 固定 `"server"`。序列化使用 camelCase 字段名。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// 固定为 `true`（禁用态由 [`SnapshotSet::api_value`] 输出简化 `{"enabled":false,"ts":...}`）。
    pub enabled: bool,
    /// 最近一次汇总周期的 epoch 秒。
    pub ts: i64,
    /// 固定 `"server"`（单进程同时承担入口与目标侧指标）。
    pub role: String,
    /// 当前汇总周期秒数。
    pub interval_seconds: u32,
    /// 进程运行秒数（进程级，不随 `instanceId` 改变）。
    pub uptime_seconds: u64,
    /// 累计计数（键集合见 [`crate::registry::TOTALS_KEYS`]）。
    pub totals: MetricMap,
    /// 相对上一汇总周期的增量（键集合见 [`crate::registry::DELTA_KEYS`]）。
    pub deltas: MetricMap,
    /// 1s/10s/1m 平均每秒速率（9 个速率源 × 3 个窗口，共 27 键）。
    pub rates: RateMap,
    /// 1m/10m/1h/24h 历史增量趋势（5 个指标 × 4 个窗口，共 20 键；无历史为 0）。
    pub trends: MetricMap,
    /// 最近 ≤60 个每秒请求增量（旧→新）。
    pub request_series: Vec<i64>,
    /// 最近 ≤60 个每秒 SSE 事件增量（旧→新）。
    pub sse_series: Vec<i64>,
    /// 当前 gauge（`requests.inFlight`、`target.inFlight`、`tunnel.active`、`connectedClients`、
    /// 各 `*.maxMs`）。
    pub gauges: MetricMap,
    /// 本汇总周期峰值（`requests.inFlight`、`target.inFlight`；读取不清零，下个汇总周期重置）。
    pub gauge_peaks: MetricMap,
    /// 方法计数（9 个标准方法 + `OTHER`，始终全部存在）。
    pub methods: MetricMap,
    /// 下游状态类 `1xx…5xx` 与目标状态类 `target.1xx…target.5xx`（10 键始终存在）。
    pub status_classes: MetricMap,
    /// 错误分类累计（故障类；代理拒绝类不计入）。
    pub errors_by_category: MetricMap,
    /// 延迟/时长/大小分桶累计（键形如 `latency.server.total`、`size.request.10KB`）。
    pub buckets: MetricMap,
    /// 隧道摘要（按帧类型计数、当前压缩级别与窗口）。
    pub tunnel: TunnelSnapshot,
    /// Top IP 行（按 `requests` 降序、同值 ip 升序；`__overflow__` 行如有则排最后）。
    pub ips: Vec<IpUsageRow>,
    /// `ips` 是否沿用最近一次非空周期。
    pub ips_from_previous_period: bool,
    /// Top 路径行（按 `requests` 降序、同值 path 升序；`__overflow__` 行如有则排最后）。
    pub paths: Vec<PathUsageRow>,
    /// `paths` 是否沿用最近一次非空周期。
    pub paths_from_previous_period: bool,
    /// 实例摘要列表（全局快照含全部已登记实例；带 `instanceId` 时仅含该实例）。
    pub instances: Vec<InstanceSnapshot>,
    /// 进程健康指标（进程级）。
    pub process: ProcessMetrics,
    /// 存储健康指标（进程级）。
    pub storage: StorageMetrics,
}

/// `instances[]` 的单实例摘要（api-contract §4.8 / §6.6；附带每实例当前压缩级别与窗口）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceSnapshot {
    /// 实例 UUID。
    pub id: Uuid,
    /// 实例名称（未登记信息时为空串）。
    pub name: String,
    /// 运行时状态。
    pub state: crate::registry::InstanceState,
    /// 已认证在线客户端数（实时）。
    pub connected_clients: usize,
    /// 实例 totals 的最小子集：`http.requests, requests.completed, requests.failed,
    /// http.responseBytes, target.requests, tunnel.active, errors`（始终全部存在）。
    pub totals: MetricMap,
    /// 实例当前生效压缩级别（1–22；未登记时为默认 12）。
    pub compression_level: u8,
    /// 由 `compression_level` 推导的窗口标签（`512KB`/`1MB`/`2MB`/`4MB`）。
    pub window: String,
}

/// `snapshot.tunnel`：按帧类型的收发计数与当前生效压缩参数。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelSnapshot {
    /// 出站帧计数（按帧类型名，9 个键始终存在）。
    pub packets_out_by_type: BTreeMap<String, i64>,
    /// 入站帧计数（按帧类型名，9 个键始终存在）。
    pub packets_in_by_type: BTreeMap<String, i64>,
    /// 当前生效压缩级别（全局快照取创建顺序最新实例；无实例时为 12）。
    pub compression_level: u8,
    /// `compressionLevel` 对应的 zstd 窗口标签。
    pub window: String,
}

/// `ips[]` 的一行：单 IP 的周期计数（IP 已规范化；溢出行为 `"__overflow__"`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpUsageRow {
    /// 规范化 IP 文本或 `"__overflow__"`。
    pub ip: String,
    /// 已接纳请求数（`http.requests` 口径，不含白名单拦截）。
    pub requests: i64,
    /// 白名单拦截数（`http.blocked` 口径）。
    pub blocked: i64,
    /// 实际读取的请求体字节数。
    pub request_bytes: i64,
    /// 写出的响应体字节数（含 SSE 事件字节）。
    pub response_bytes: i64,
    /// 故障类错误数（代理拒绝类不计）。
    pub errors: i64,
    /// 当前在途请求数。
    pub in_flight: i64,
}

/// `paths[]` 的一行：规范化路径的周期计数（溢出行为 `"__overflow__"`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PathUsageRow {
    /// 规范化路径文本（`normalize_path` 结果）或 `"__overflow__"`。
    pub path: String,
    /// 已接纳请求数。
    pub requests: i64,
    /// 实际读取的请求体字节数。
    pub request_bytes: i64,
    /// 写出的响应体字节数（含 SSE 事件字节）。
    pub response_bytes: i64,
    /// 故障类错误数。
    pub errors: i64,
}

/// `process`：进程健康指标（`uptimeSeconds > 0`、`rssBytes > 0`、`threads >= 1`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessMetrics {
    /// 进程已运行秒数（至少为 1）。
    pub uptime_seconds: u64,
    /// 进程 CPU 使用百分比（可为 0.0；按采样间隔计算）。
    pub cpu_percent: f64,
    /// 当前常驻内存字节数（至少为 1）。
    pub rss_bytes: u64,
    /// 进程线程数（至少为 1）。
    pub threads: u64,
}

impl Default for ProcessMetrics {
    fn default() -> Self {
        // 默认值保持契约不变量（>0 / >=1），服务运行时会用 sysinfo 真实采样覆盖。
        Self {
            uptime_seconds: 1,
            cpu_percent: 0.0,
            rss_bytes: 1,
            threads: 1,
        }
    }
}

/// `storage`：SQLite 指标存储健康状态（进程级）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageMetrics {
    /// 当前队列中等待写入的批次数量。
    pub queue_size: usize,
    /// 已成功写入数据库的真实实例快照数（每个实例每周期计 1；`system` 伪实例行与仅全局
    /// usage 行的事务不计入）。
    pub written: u64,
    /// 因队列满或通道关闭而丢弃的批次数。
    pub dropped: u64,
    /// 最近成功提交的单个写事务（chunk）耗时毫秒数；>16 快照分批时取最后成功提交的 chunk，
    /// 失败事务不覆盖（保持上一次成功值）。
    pub last_write_ms: u64,
    /// 写库/建库失败次数。
    pub write_failures: u64,
    /// 指标数据库绝对/规范化路径（`<dataDir>/metrics/metrics.db`）。
    pub db_path: String,
}

/// 构建快照时由 `MetricsService` 提供的进程级/历史辅助数据。
#[derive(Clone, Debug, Default)]
pub struct SnapshotAux {
    /// 全局趋势映射：`<metric>@1m|@10m|@1h|@24h` → 历史增量之和（缺省 0）。
    pub trends_global: MetricMap,
    /// 每实例趋势映射（缺省时该实例所有趋势键为 0）。
    pub trends_by_instance: BTreeMap<Uuid, MetricMap>,
    /// 进程健康指标。
    pub process: ProcessMetrics,
    /// 存储健康指标。
    pub storage: StorageMetrics,
}

/// 最近一次汇总结果：全局快照、每实例快照与可选系统级快照。
///
/// `enabled=false` 时 `api_value` 返回契约规定的简化形态 `{"enabled":false,"ts":<now>}`；
/// 启用态无 `instanceId` 返回 `global`，有 `instanceId` 返回对应 `per_instance` 快照（不存在时
/// 返回 `None`，由调用方先校验实例存在后映射 404）。`per_instance` 与 `system` 不参与自身 JSON
/// 序列化（供 API 选择输出的只有 [`Snapshot`]）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotSet {
    /// 指标是否启用（禁用态精简输出）。
    pub enabled: bool,
    /// 最近汇总周期 epoch 秒（禁用态为切换时刻的 now）。
    pub ts: i64,
    /// 当前汇总周期秒数。
    pub interval_seconds: u32,
    /// 全局快照（启用态有效；禁用时保留最近值但 API 不输出）。
    pub global: Snapshot,
    /// 每实例快照（不参与 SnapshotSet 序列化，避免重复/膨胀）。
    #[serde(skip)]
    pub per_instance: BTreeMap<Uuid, Snapshot>,
    /// 系统级错误等无实例归属的指标快照（仅当存在非零系统计数时 `Some`；写库时 `instance_id=NULL`）。
    #[serde(skip)]
    pub system: Option<Snapshot>,
}

impl SnapshotSet {
    /// 禁用态 API 返回体：`{"enabled": false, "ts": <ts>}`。
    pub fn disabled_value(ts: i64) -> serde_json::Value {
        serde_json::json!({"enabled": false, "ts": ts})
    }

    /// 按 `instanceId` 选择快照：`None` → 全局；`Some(id)` → 该实例（不存在返回 `None`）。
    /// 指标禁用时返回 `None`（API 应输出禁用简化体，见 [`SnapshotSet::api_value`]）。
    pub fn snapshot_for(&self, instance: Option<Uuid>) -> Option<&Snapshot> {
        if !self.enabled {
            return None;
        }
        match instance {
            None => Some(&self.global),
            Some(id) => self.per_instance.get(&id),
        }
    }

    /// 生成 `GET /api/metrics/snapshot` 的 JSON 值：禁用态返回简化体；启用态按实例过滤返回完整
    /// 快照；`Some(id)` 且无该实例快照时返回 `None`。
    pub fn api_value(&self, instance: Option<Uuid>) -> Option<serde_json::Value> {
        if !self.enabled {
            return Some(Self::disabled_value(self.ts));
        }
        let snapshot = self.snapshot_for(instance)?;
        serde_json::to_value(snapshot).ok()
    }
}

/// `GET /api/metrics/history` 的一个数据点（`ts` 为 epoch 秒，`value` 为整数增量和）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryPoint {
    /// 周期/桶的起始 epoch 秒（`10m/1h/24h` 为 60 秒桶 `ts/60*60`）。
    pub ts: i64,
    /// `kind='delta'` 的增量和（整数）。
    pub value: i64,
}

/// `GET /api/metrics/history` 的 200 响应体。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryResponse {
    /// 指标名（如 `http.requests`）。
    pub metric: String,
    /// 时间范围：`1m` / `10m` / `1h` / `24h`。
    pub range: String,
    /// 相邻数据点的步长秒数：`1m` 为当前汇总周期；`10m/1h/24h` 为 60。
    pub step_seconds: u32,
    /// 有数据的点（按 `ts` 升序；缺失桶不补 0；无数据为空数组）。
    pub points: Vec<HistoryPoint>,
}
