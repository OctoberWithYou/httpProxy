//! 指标注册表：[`Metrics`] 句柄、全部埋点方法、原子计数、分桶、速率窗口、周期 IP/路径表与
//! [`Metrics::build_snapshots`] 快照汇总。
//!
//! 语义口径来源：`docs/requirements.md` R-99…R-112（尤其 R-101…R-106）、`docs/architecture.md`
//! §10.1/§10.2、`docs/api-contract.md` §4.8。设计约束（R-110）：业务路径只做内存原子计数与短临界区
//! 映射更新，绝不做磁盘 I/O；所有 `Metrics` 句柄克隆共享同一状态。
//!
//! 并发与归属：`request_admitted` 为每个已接纳请求返回一个 [`RequestCtx`] 令牌（含规范化 IP/路径键与
//! 请求序号；`Clone`）。调用方保存令牌并在 body read / completed / failed / SSE event / completed /
//! aborted / target outcome 时调用对应的 `*_ctx` 方法：per-IP/per-path 的 requestBytes、responseBytes、
//! errors 与 inFlight 按令牌精确归属，不依赖完成顺序；即使请求在汇总快照换表之后才完成，也会按令牌
//! 的 IP/路径键在当前周期重新插入行并累加请求/响应字节与错误，`in_flight` 用 saturating 方式递减
//! （新周期 `requests=0` 但响应字节/错误仍可见）。旧的 `request_*`/`sse_*`/`target_outcome` 无令牌
//! 签名保留仅作兼容：它们对每实例 active 栈执行 LIFO 读栈顶/弹栈，只适合单请求顺序调用（或单并发），
//! **不用于多并发请求**；多并发与热禁用切换必须使用 `_ctx` 入口。
//!
//! 禁用语义（`metricsEnabled=false`）：禁用期间新接纳的请求不计数，`request_admitted` 返回
//! `is_tracked()==false` 的令牌，后续所有 `*_ctx` 调用为 no-op（调用方应对这类请求跳过 `target_dispatched`/
//! `sse_started` 等无令牌事件）。对禁用前已接纳的 tracked 请求，禁用期间发生的 completed/failed/
//! sse_completed/sse_aborted/target_outcome/tunnel_closed 仍执行结构性回收：递减请求/target 在途（全局+
//! 每实例）、从 active 栈移除令牌、对 per-IP/per-path `inFlight` 做 saturating 递减、`tunnel.closes`
//! 对已打开隧道配对递增（故禁用期间仅结构性 `tunnel.closes` 可能增加；其余 totals/deltas 不增长、
//! 不补记禁用期流量），但不记录 completed/failed/status/bucket/latency/errors/target 结果等采集项。

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::snapshot::{
    InstanceSnapshot, IpUsageRow, MetricMap, PathUsageRow, RateMap, Snapshot, SnapshotAux,
    SnapshotSet, TunnelSnapshot,
};

// ---------------------------------------------------------------------------
// 对外常量（键集合与阈值；供快照构建、SQLite 写入与单测共用）
// ---------------------------------------------------------------------------

/// 缓存行对指标键的最大长度（`normalize_path` 结果）。
pub const NORMALIZED_PATH_MAX_CHARS: usize = 128;

/// 标准方法键（固定顺序；快照 `methods` 始终包含全部 10 个键）。
pub const METHOD_KEYS: [&str; 10] = [
    "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT", "OTHER",
];

/// 状态类键（下游 5 个 + 目标 5 个；快照 `statusClasses` 始终包含全部 10 个键）。
pub const STATUS_CLASS_KEYS: [&str; 10] = [
    "1xx",
    "2xx",
    "3xx",
    "4xx",
    "5xx",
    "target.1xx",
    "target.2xx",
    "target.3xx",
    "target.4xx",
    "target.5xx",
];

/// 内置故障类错误分类（`errorsByCategory` 预置为 0；只有这些类别经 `request_failed` 计入 `errors`）。
pub const ERROR_CATEGORIES: [&str; 9] = [
    "target",
    "tunnel.client",
    "tunnel.receive",
    "tunnel.send",
    "tunnel.heartbeat",
    "tunnel.connection",
    "handle.error",
    "dispatch",
    "server.fatal",
];

/// `errorsByCategory` 动态类别上限（超过上限的新类别归入 `"other"`，防止基数爆炸）。
pub const MAX_ERROR_CATEGORIES: usize = 64;

/// 9 个速率源（顺序与 `RATE_SOURCES` 一致）。
pub const RATE_SOURCES: [&str; 9] = [
    "http.requests",
    "http.requestBytes",
    "http.responseBytes",
    "sse.events",
    "sse.bytes",
    "tunnel.bytesOut",
    "tunnel.bytesIn",
    "target.requests",
    "errors",
];

/// 速率窗口标签与对应秒数（`@1s`/`@10s`/`@1m`）。
pub const RATE_WINDOWS: [(&str, usize); 3] = [("1s", 1), ("10s", 10), ("1m", 60)];

/// 趋势源指标（5 个）。
pub const TREND_METRICS: [&str; 5] = [
    "http.requests",
    "http.requestBytes",
    "http.responseBytes",
    "sse.events",
    "errors",
];

/// 趋势窗口标签与对应秒数（`@1m`/`@10m`/`@1h`/`@24h`）。
pub const TREND_WINDOWS: [(&str, i64); 4] =
    [("1m", 60), ("10m", 600), ("1h", 3600), ("24h", 86400)];

/// 延迟/时长分桶阈值（毫秒）：值 `≤` 阈值落入该桶；`>5000` 落入 `>5s`。
pub const LATENCY_BUCKET_THRESHOLDS_MS: [u64; 6] = [10, 50, 100, 500, 1000, 5000];
/// 延迟/时长分桶标签（7 个，对应 6 个阈值 + 溢出桶）。
pub const LATENCY_BUCKET_LABELS: [&str; 7] = ["10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s"];
/// 大小分桶阈值（字节）：值 `≤` 阈值落入该桶；`>1048576` 落入 `>1MB`。
pub const SIZE_BUCKET_THRESHOLDS_BYTES: [u64; 4] = [1024, 10240, 102400, 1048576];
/// 大小分桶标签（5 个，对应 4 个阈值 + 溢出桶）。
pub const SIZE_BUCKET_LABELS: [&str; 5] = ["1KB", "10KB", "100KB", "1MB", ">1MB"];

/// 延迟/时长桶前缀（每个前缀输出 7 个桶 + `.total`）。
pub const LATENCY_BUCKET_PREFIXES: [&str; 4] = [
    "latency.server",
    "latency.target",
    "duration.targetSse",
    "duration.sse",
];
/// 大小桶前缀（每个前缀输出 5 个桶 + `.total`）。
pub const SIZE_BUCKET_PREFIXES: [&str; 3] =
    ["size.request", "size.response", "size.targetResponse"];

/// `totals` 的 37 个键（累计计数与 4 个延迟/时长前缀的 `count`/`sumMs`；全部始终存在）。
pub const TOTALS_KEYS: [&str; 37] = [
    "http.requests",
    "http.blocked",
    "http.requestBytes",
    "http.responseBytes",
    "sse.events",
    "sse.bytes",
    "sse.streams.started",
    "sse.streams.completed",
    "sse.streams.aborted",
    "requests.completed",
    "requests.failed",
    "requests.durationMs",
    "tunnel.opens",
    "tunnel.closes",
    "tunnel.packetsOut",
    "tunnel.packetsIn",
    "tunnel.bytesOut",
    "tunnel.bytesIn",
    "tunnel.payloadOut",
    "tunnel.payloadIn",
    "tunnel.heartbeatsOut",
    "tunnel.heartbeatsIn",
    "target.requests",
    "target.requestBytes",
    "target.responseBytes",
    "target.sseEvents",
    "target.sseBytes",
    "target.failures",
    "errors",
    "latency.server.count",
    "latency.server.sumMs",
    "latency.target.count",
    "latency.target.sumMs",
    "duration.targetSse.count",
    "duration.targetSse.sumMs",
    "duration.sse.count",
    "duration.sse.sumMs",
];

/// `deltas` 的 16 个键（相对上一汇总周期的增量；全部始终存在）。
pub const DELTA_KEYS: [&str; 16] = [
    "http.requests",
    "http.blocked",
    "http.requestBytes",
    "http.responseBytes",
    "sse.events",
    "sse.bytes",
    "requests.completed",
    "requests.failed",
    "tunnel.packetsOut",
    "tunnel.packetsIn",
    "tunnel.bytesOut",
    "tunnel.bytesIn",
    "target.requests",
    "target.failures",
    "target.responseBytes",
    "errors",
];

const RATE_SOURCE_COUNT: usize = 9;
const RATE_SLOTS: usize = 60;
const DELTA_COUNT: usize = 16;
const METHOD_COUNT: usize = 10;
const STATUS_TABLE_LEN: usize = 600;
const BUCKET_SLOTS: usize = 8;
const COUNTER_COUNT: usize = 29;
const OVERFLOW_KEY: &str = "__overflow__";
const DEFAULT_COMPRESSION_LEVEL: u8 = 12;
/// 每实例最多暂存的 target 失败抵扣额度数（防止调用方只发 target_outcome 不发终态时无界增长；
/// 正常配对（Failed/Aborted → request_failed("target")/sse_aborted/request_completed）会及时消费/清理）。
const MAX_PENDING_TARGET_CREDITS: usize = 4096;

// ---------------------------------------------------------------------------
// 埋点共享类型
// ---------------------------------------------------------------------------

/// 单个上游请求的接纳元数据（`Metrics::request_admitted` 入参）。
///
/// `ip` 为代理入口的 TCP 对端地址（内部按 IPv4-mapped→IPv4 规范化）；`path` 为不含 query 的原始
/// 路径（内部用 [`normalize_path`] 规范化）；`method` 为原始方法（内部用 [`normalize_method`]）。
/// `request_bytes` 为预留字段：请求体字节数以 `Metrics::request_body_read` 为准，
/// `request_admitted` **不会**把它计入 `http.requestBytes`（避免与读取阶段重复计数）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestMeta {
    /// 入口 TCP 对端 IP（用于 per-IP 统计）。
    pub ip: IpAddr,
    /// 原始路径（不含 query）。
    pub path: String,
    /// 原始 HTTP 方法。
    pub method: String,
    /// 预留：声明的请求体字节数；计数以 `request_body_read` 为准，本字段不参与累计。
    pub request_bytes: u64,
}

impl RequestMeta {
    /// 以 ip/path/method 构造元数据（`request_bytes` 置 0）。
    pub fn new(ip: IpAddr, path: impl Into<String>, method: impl Into<String>) -> Self {
        Self {
            ip,
            path: path.into(),
            method: method.into(),
            request_bytes: 0,
        }
    }
}

/// 单次已接纳请求的指标归属令牌，由 [`Metrics::request_admitted`] 返回（廉价 `Clone`）。
///
/// 调用方（`httpx-proxy`/`httpx-tunnel`）在接纳请求时保存该令牌，并在请求生命周期中把它传给
/// [`Metrics::request_body_read_ctx`]、[`Metrics::request_completed_ctx`]、[`Metrics::request_failed_ctx`]、
/// [`Metrics::sse_event_ctx`]、[`Metrics::sse_completed_ctx`]、[`Metrics::sse_aborted_ctx`] 与
/// [`Metrics::target_outcome_ctx`]。令牌内部携带规范化后的 IP 键、路径键、所属实例与请求序号，
/// 使并发交错完成时每个请求的 per-IP/per-path 字节、错误与在途计数仍精确归属自己的行；令牌可跨
/// 汇总周期使用（快照换表后完成会在新周期重新插入对应行）。
///
/// 约定：
/// - `is_tracked() == false` 表示接纳时指标被禁用：该请求未计入任何指标，后续 `*_ctx` 调用均为 no-op；
///   调用方应同时跳过该请求关联的无令牌事件（`target_dispatched`、`sse_started`、`tunnel_*` 等），
///   或先检查 [`RequestCtx::is_tracked`] / [`Metrics::is_enabled`]；
/// - 每个令牌只属于一个请求；终态（completed / failed / sse_completed / sse_aborted）应对同一令牌
///   只调用一次；`target_outcome_ctx` 可在终态前调用（失败/中止的 target 错误只计一次，终态消费其
///   待抵扣额度并清理）；
/// - 令牌由创建它的 [`Metrics`] 句柄（或其共享同一状态的克隆，如 `MetricsService::metrics()`）使用，
///   不可跨独立的 `Metrics` 实例使用；
/// - 字段私有；`Debug` 输出不包含具体 path/IP 文本（避免把请求路径意外写入日志）。
#[derive(Clone)]
pub struct RequestCtx {
    instance: Uuid,
    id: u64,
    ip_key: IpKey,
    path_key: PathKey,
    tracked: bool,
}

impl RequestCtx {
    /// 所属实例 ID（即调用 `request_admitted(instance, ..)` 时的实例）。
    pub fn instance_id(&self) -> Uuid {
        self.instance
    }

    /// 是否为被指标采集的请求：`false` 表示接纳时 `metricsEnabled=false`，所有 `*_ctx` 调用为 no-op。
    pub fn is_tracked(&self) -> bool {
        self.tracked
    }
}

impl std::fmt::Debug for RequestCtx {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RequestCtx")
            .field("instance", &self.instance)
            .field("request_id", &self.id)
            .field("tracked", &self.tracked)
            .finish_non_exhaustive()
    }
}

/// HPX3 帧类型（隧道指标按类型计数；9 个键始终出现在快照 `tunnel.*ByType` 中）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum FrameKind {
    /// `REQUEST`（代理 → 客户端，请求业务帧）。
    Request = 0,
    /// `RESPONSE`（客户端 → 代理，普通响应）。
    Response,
    /// `SSE_HEAD`（客户端 → 代理，SSE 响应头）。
    SseHead,
    /// `SSE_CHUNK`（客户端 → 代理，SSE 数据块）。
    SseChunk,
    /// `SSE_END`（客户端 → 代理，SSE 正常结束）。
    SseEnd,
    /// `HEARTBEAT`（双向心跳；payload 为 0）。
    Heartbeat,
    /// `ABORT`。
    Abort,
    /// `TARGET_RESULT`（客户端 → 代理，目标侧结果统计）。
    TargetResult,
    /// `WINDOW_UPDATE`。
    WindowUpdate,
}

impl FrameKind {
    /// 全部帧类型（顺序即快照 `*ByType` 的键顺序）。
    pub const ALL: [FrameKind; 9] = [
        FrameKind::Request,
        FrameKind::Response,
        FrameKind::SseHead,
        FrameKind::SseChunk,
        FrameKind::SseEnd,
        FrameKind::Heartbeat,
        FrameKind::Abort,
        FrameKind::TargetResult,
        FrameKind::WindowUpdate,
    ];

    /// 返回契约中的帧类型名（如 `"SSE_CHUNK"`）。
    pub const fn as_str(self) -> &'static str {
        match self {
            FrameKind::Request => "REQUEST",
            FrameKind::Response => "RESPONSE",
            FrameKind::SseHead => "SSE_HEAD",
            FrameKind::SseChunk => "SSE_CHUNK",
            FrameKind::SseEnd => "SSE_END",
            FrameKind::Heartbeat => "HEARTBEAT",
            FrameKind::Abort => "ABORT",
            FrameKind::TargetResult => "TARGET_RESULT",
            FrameKind::WindowUpdate => "WINDOW_UPDATE",
        }
    }

    /// 按契约名称查找帧类型（未知返回 `None`）。
    pub fn from_name(name: &str) -> Option<Self> {
        FrameKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == name)
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// 目标侧请求的最终结果分类（`Metrics::target_outcome` 入参）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TargetOutcomeKind {
    /// 普通响应完整完成。
    Completed,
    /// SSE 响应正常结束。
    SseCompleted,
    /// 目标侧失败（连接/超时/证书/客户端中途失败等）。
    Failed,
    /// 目标侧流中断/中止。
    Aborted,
    /// 下游主动取消（不计 `target.failures` 与 `errors`）。
    Cancelled,
}

/// 目标侧单次请求的统计结果（由隧道客户端根据 `TARGET_RESULT` 构造，传入
/// [`Metrics::target_outcome`]；`status = 0` 表示未收到目标响应头）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetOutcome {
    /// 结果分类。
    pub kind: TargetOutcomeKind,
    /// 目标返回的 HTTP 状态码；`0` 表示没有状态码（不计 `target.*` 状态类）。
    pub status: u16,
    /// 目标响应体字节数（普通响应或 SSE 累计字节）。
    pub response_bytes: u64,
    /// 目标侧 SSE 事件（`SSE_CHUNK`）数。
    pub sse_events: u64,
    /// 目标侧 SSE 字节数。
    pub sse_bytes: u64,
    /// 目标侧耗时毫秒（普通响应记 `latency.target`，SSE 记 `duration.targetSse`）。
    pub duration_ms: u64,
}

impl TargetOutcome {
    /// 普通响应完整完成。
    pub fn completed(status: u16, response_bytes: u64, duration_ms: u64) -> Self {
        Self {
            kind: TargetOutcomeKind::Completed,
            status,
            response_bytes,
            sse_events: 0,
            sse_bytes: 0,
            duration_ms,
        }
    }

    /// SSE 响应正常结束。
    pub fn sse_completed(
        status: u16,
        response_bytes: u64,
        sse_events: u64,
        sse_bytes: u64,
        duration_ms: u64,
    ) -> Self {
        Self {
            kind: TargetOutcomeKind::SseCompleted,
            status,
            response_bytes,
            sse_events,
            sse_bytes,
            duration_ms,
        }
    }

    /// 目标侧失败（`status` 可为 0）。
    pub fn failed(status: u16, duration_ms: u64) -> Self {
        Self {
            kind: TargetOutcomeKind::Failed,
            status,
            response_bytes: 0,
            sse_events: 0,
            sse_bytes: 0,
            duration_ms,
        }
    }

    /// 目标侧中止/流中断（可携带已收到的 SSE 计数与状态码）。
    pub fn aborted(
        status: u16,
        response_bytes: u64,
        sse_events: u64,
        sse_bytes: u64,
        duration_ms: u64,
    ) -> Self {
        Self {
            kind: TargetOutcomeKind::Aborted,
            status,
            response_bytes,
            sse_events,
            sse_bytes,
            duration_ms,
        }
    }

    /// 下游主动取消（不计失败/错误）。
    pub fn cancelled(status: u16, duration_ms: u64) -> Self {
        Self {
            kind: TargetOutcomeKind::Cancelled,
            status,
            response_bytes: 0,
            sse_events: 0,
            sse_bytes: 0,
            duration_ms,
        }
    }
}

/// 实例运行状态（与 `httpx-types::InstanceState` 同形；httpx-metrics 不依赖业务 crate，故在此镜像定义，
/// server 层在调用 [`Metrics::instance_state`] 时转换）。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceState {
    /// 已停止。
    #[default]
    Stopped,
    /// 运行中。
    Running,
    /// 启动中（过渡态）。
    Starting,
    /// 停止中（过渡态）。
    Stopping,
}

impl InstanceState {
    /// 返回契约小写名称。
    pub const fn as_str(self) -> &'static str {
        match self {
            InstanceState::Stopped => "stopped",
            InstanceState::Running => "running",
            InstanceState::Starting => "starting",
            InstanceState::Stopping => "stopping",
        }
    }
}

/// 压缩级别对应的 zstd 窗口标签：1–12→`512KB`、13–15→`1MB`、16–18→`2MB`、19–22→`4MB`。
/// 超出范围的值回退为 `512KB`（配置层已校验 1–22）。
pub fn compression_window(compression_level: u8) -> &'static str {
    match compression_level {
        13..=15 => "1MB",
        16..=18 => "2MB",
        19..=22 => "4MB",
        _ => "512KB",
    }
}

/// 指标用路径规范化（与 architecture §10.1 / requirements R-105 一致；与 `httpx-types::net::normalize_path`
/// 同逻辑，WP-01 完成后可由其复用）。
///
/// 空（或仅查询串）→ `/`；查询串不参与；按 `/` 分段，非空且全为 ASCII 数字的段替换为 `#`；其它段中
/// 的 ASCII 控制字符（`< 0x20` 或 `0x7F`）逐个替换为 `?`；百分号编码原样保留；结果超过 128 个字符时
/// 按字符边界截断。
pub fn normalize_path(path: &str) -> String {
    let without_query = path.split_once('?').map_or(path, |(before, _)| before);
    if without_query.is_empty() {
        return "/".to_owned();
    }
    let mut normalized = String::with_capacity(without_query.len());
    for (index, segment) in without_query.split('/').enumerate() {
        if index > 0 {
            normalized.push('/');
        }
        if !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()) {
            normalized.push('#');
        } else if segment.bytes().any(|byte| byte < 0x20 || byte == 0x7F) {
            normalized.extend(
                segment
                    .chars()
                    .map(|ch| if ch.is_ascii_control() { '?' } else { ch }),
            );
        } else {
            normalized.push_str(segment);
        }
    }
    if normalized.chars().count() > NORMALIZED_PATH_MAX_CHARS {
        normalized.chars().take(NORMALIZED_PATH_MAX_CHARS).collect()
    } else {
        normalized
    }
}

/// 指标用方法规范化：9 个标准方法（大写精确匹配）原样返回，其余一律 `OTHER`。
pub fn normalize_method(method: &str) -> &'static str {
    match method {
        "GET" => "GET",
        "POST" => "POST",
        "PUT" => "PUT",
        "DELETE" => "DELETE",
        "PATCH" => "PATCH",
        "HEAD" => "HEAD",
        "OPTIONS" => "OPTIONS",
        "TRACE" => "TRACE",
        "CONNECT" => "CONNECT",
        _ => "OTHER",
    }
}

fn method_index(method: &str) -> usize {
    let normalized = normalize_method(method);
    METHOD_KEYS
        .iter()
        .position(|key| *key == normalized)
        .unwrap_or(METHOD_COUNT - 1)
}

// ---------------------------------------------------------------------------
// 内部原子计数器
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug)]
#[repr(usize)]
enum Counter {
    HttpRequests = 0,
    HttpBlocked,
    HttpRequestBytes,
    HttpResponseBytes,
    SseEvents,
    SseBytes,
    SseStreamsStarted,
    SseStreamsCompleted,
    SseStreamsAborted,
    RequestsCompleted,
    RequestsFailed,
    RequestsDurationMs,
    TunnelOpens,
    TunnelCloses,
    TunnelPacketsOut,
    TunnelPacketsIn,
    TunnelBytesOut,
    TunnelBytesIn,
    TunnelPayloadOut,
    TunnelPayloadIn,
    TunnelHeartbeatsOut,
    TunnelHeartbeatsIn,
    TargetRequests,
    TargetRequestBytes,
    TargetResponseBytes,
    TargetSseEvents,
    TargetSseBytes,
    TargetFailures,
    Errors,
}

/// 与 [`Counter`] 枚举顺序一一对应的 totals 键。
const COUNTER_TOTAL_KEYS: [&str; COUNTER_COUNT] = [
    "http.requests",
    "http.blocked",
    "http.requestBytes",
    "http.responseBytes",
    "sse.events",
    "sse.bytes",
    "sse.streams.started",
    "sse.streams.completed",
    "sse.streams.aborted",
    "requests.completed",
    "requests.failed",
    "requests.durationMs",
    "tunnel.opens",
    "tunnel.closes",
    "tunnel.packetsOut",
    "tunnel.packetsIn",
    "tunnel.bytesOut",
    "tunnel.bytesIn",
    "tunnel.payloadOut",
    "tunnel.payloadIn",
    "tunnel.heartbeatsOut",
    "tunnel.heartbeatsIn",
    "target.requests",
    "target.requestBytes",
    "target.responseBytes",
    "target.sseEvents",
    "target.sseBytes",
    "target.failures",
    "errors",
];

/// 16 个 delta 指标对应的计数器（顺序与 [`DELTA_KEYS`] 一致）。
const DELTA_COUNTERS: [Counter; DELTA_COUNT] = [
    Counter::HttpRequests,
    Counter::HttpBlocked,
    Counter::HttpRequestBytes,
    Counter::HttpResponseBytes,
    Counter::SseEvents,
    Counter::SseBytes,
    Counter::RequestsCompleted,
    Counter::RequestsFailed,
    Counter::TunnelPacketsOut,
    Counter::TunnelPacketsIn,
    Counter::TunnelBytesOut,
    Counter::TunnelBytesIn,
    Counter::TargetRequests,
    Counter::TargetFailures,
    Counter::TargetResponseBytes,
    Counter::Errors,
];

/// 9 个速率源对应的计数器（顺序与 [`RATE_SOURCES`] 一致）。
const RATE_COUNTERS: [Counter; RATE_SOURCE_COUNT] = [
    Counter::HttpRequests,
    Counter::HttpRequestBytes,
    Counter::HttpResponseBytes,
    Counter::SseEvents,
    Counter::SseBytes,
    Counter::TunnelBytesOut,
    Counter::TunnelBytesIn,
    Counter::TargetRequests,
    Counter::Errors,
];

/// 一个实例（或系统伪实例）的 29 个累计原子计数。
struct Counters {
    values: [AtomicU64; COUNTER_COUNT],
}

impl Counters {
    fn new() -> Self {
        Self {
            values: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }

    fn inc(&self, counter: Counter) {
        self.values[counter as usize].fetch_add(1, Ordering::Relaxed);
    }

    fn add(&self, counter: Counter, amount: u64) {
        if amount != 0 {
            self.values[counter as usize].fetch_add(amount, Ordering::Relaxed);
        }
    }

    /// 仅当当前值小于 `ceiling` 时 +1（并发安全）；返回是否递增。用于禁用期为已打开隧道配对
    /// 记录 `tunnel.closes`，避免把禁用期间从未计入 opens 的连接或重复 close 计入。
    fn increment_below(&self, counter: Counter, ceiling: u64) -> bool {
        self.values[counter as usize]
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                if value < ceiling {
                    Some(value + 1)
                } else {
                    None
                }
            })
            .is_ok()
    }

    fn get(&self, counter: Counter) -> u64 {
        self.values[counter as usize].load(Ordering::Relaxed)
    }

    fn get_index(&self, index: usize) -> u64 {
        self.values[index].load(Ordering::Relaxed)
    }

    fn any_nonzero(&self) -> bool {
        self.values
            .iter()
            .any(|value| value.load(Ordering::Relaxed) != 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BucketKind {
    Latency,
    Size,
}

impl BucketKind {
    const fn thresholds(self) -> &'static [u64] {
        match self {
            BucketKind::Latency => &LATENCY_BUCKET_THRESHOLDS_MS,
            BucketKind::Size => &SIZE_BUCKET_THRESHOLDS_BYTES,
        }
    }

    const fn labels(self) -> &'static [&'static str] {
        match self {
            BucketKind::Latency => &LATENCY_BUCKET_LABELS,
            BucketKind::Size => &SIZE_BUCKET_LABELS,
        }
    }
}

/// 桶计数器：固定阈值（`≤` 阈值落桶）+ 溢出桶；累计各桶计数、总和与最大值。
///
/// 延迟阈值 `[10,50,100,500,1000,5000]` ms 对应标签 `10ms…5s,>5s`；大小阈值
/// `[1024,10240,102400,1048576]` B 对应标签 `1KB…1MB,>1MB`。`record(10ms)` 落 `10ms` 桶，
/// `record(5001)` 落 `>5s` 桶，`record(1024)` 落 `1KB` 桶。
pub struct BucketCounter {
    kind: BucketKind,
    counts: [AtomicU64; BUCKET_SLOTS],
    sum: AtomicU64,
    max: AtomicU64,
}

impl BucketCounter {
    fn new(kind: BucketKind) -> Self {
        Self {
            kind,
            counts: std::array::from_fn(|_| AtomicU64::new(0)),
            sum: AtomicU64::new(0),
            max: AtomicU64::new(0),
        }
    }

    fn bucket_index(&self, value: u64) -> usize {
        let thresholds = self.kind.thresholds();
        for (index, threshold) in thresholds.iter().enumerate() {
            if value <= *threshold {
                return index;
            }
        }
        thresholds.len()
    }

    /// 记录一次观测值（毫秒或字节）。
    pub fn record(&self, value: u64) {
        let index = self.bucket_index(value);
        self.counts[index].fetch_add(1, Ordering::Relaxed);
        self.sum.fetch_add(value, Ordering::Relaxed);
        self.max.fetch_max(value, Ordering::Relaxed);
    }

    /// 所有桶的观测总次数（含溢出桶）。
    pub fn total_count(&self) -> u64 {
        (0..self.kind.labels().len())
            .map(|index| self.counts[index].load(Ordering::Relaxed))
            .sum()
    }

    /// 所有观测值之和（延迟为 ms、大小为字节）。
    pub fn sum(&self) -> u64 {
        self.sum.load(Ordering::Relaxed)
    }

    /// 观测到的最大值（无观测为 0）。
    pub fn max(&self) -> u64 {
        self.max.load(Ordering::Relaxed)
    }

    /// 把 `<prefix>.<bucket label>` 与 `<prefix>.total` 写入快照 `buckets` 映射。
    pub fn write_to(&self, prefix: &str, map: &mut MetricMap) {
        let labels = self.kind.labels();
        for (index, label) in labels.iter().enumerate() {
            map.insert(
                format!("{prefix}.{label}"),
                self.counts[index].load(Ordering::Relaxed) as i64,
            );
        }
        map.insert(format!("{prefix}.total"), self.total_count() as i64);
    }
}

/// 7 个桶计数器集合（4 个延迟/时长 + 3 个大小）。
struct Buckets {
    latency_server: BucketCounter,
    latency_target: BucketCounter,
    duration_target_sse: BucketCounter,
    duration_sse: BucketCounter,
    size_request: BucketCounter,
    size_response: BucketCounter,
    size_target_response: BucketCounter,
}

impl Buckets {
    fn new() -> Self {
        Self {
            latency_server: BucketCounter::new(BucketKind::Latency),
            latency_target: BucketCounter::new(BucketKind::Latency),
            duration_target_sse: BucketCounter::new(BucketKind::Latency),
            duration_sse: BucketCounter::new(BucketKind::Latency),
            size_request: BucketCounter::new(BucketKind::Size),
            size_response: BucketCounter::new(BucketKind::Size),
            size_target_response: BucketCounter::new(BucketKind::Size),
        }
    }

    fn any_nonzero(&self) -> bool {
        [
            &self.latency_server,
            &self.latency_target,
            &self.duration_target_sse,
            &self.duration_sse,
            &self.size_request,
            &self.size_response,
            &self.size_target_response,
        ]
        .iter()
        .any(|bucket| bucket.total_count() != 0)
    }

    fn write_to(&self, map: &mut MetricMap) {
        self.latency_server.write_to("latency.server", map);
        self.latency_target.write_to("latency.target", map);
        self.duration_target_sse.write_to("duration.targetSse", map);
        self.duration_sse.write_to("duration.sse", map);
        self.size_request.write_to("size.request", map);
        self.size_response.write_to("size.response", map);
        self.size_target_response
            .write_to("size.targetResponse", map);
    }
}

/// 60 槽/秒环形速率窗口：每 1 秒对 9 个速率源的累计值做差并写入；同时保留 `http.requests` 与
/// `sse.events` 的每秒增量序列（旧→新，≤60 个）。
struct RateWindowState {
    last: [u64; RATE_SOURCE_COUNT],
    ring: [[u64; RATE_SLOTS]; RATE_SOURCE_COUNT],
    pos: usize,
    filled: usize,
}

impl RateWindowState {
    fn new() -> Self {
        Self {
            last: [0; RATE_SOURCE_COUNT],
            ring: [[0; RATE_SLOTS]; RATE_SOURCE_COUNT],
            pos: 0,
            filled: 0,
        }
    }

    fn sample(&mut self, current: [u64; RATE_SOURCE_COUNT]) {
        let slot = if self.filled == 0 {
            0
        } else {
            (self.pos + 1) % RATE_SLOTS
        };
        for source in 0..RATE_SOURCE_COUNT {
            let delta = current[source].saturating_sub(self.last[source]);
            self.ring[source][slot] = delta;
            self.last[source] = current[source];
        }
        self.pos = slot;
        if self.filled < RATE_SLOTS {
            self.filled += 1;
        }
    }

    fn rate(&self, source: usize, window: usize) -> f64 {
        let slots = window.min(self.filled);
        if slots == 0 {
            return 0.0;
        }
        let mut sum = 0u64;
        for offset in 0..slots {
            let index = (self.pos + RATE_SLOTS - offset) % RATE_SLOTS;
            sum = sum.saturating_add(self.ring[source][index]);
        }
        sum as f64 / slots as f64
    }

    fn series(&self, source: usize) -> Vec<i64> {
        (0..self.filled)
            .map(|position| {
                let offset = self.filled - 1 - position;
                let index = (self.pos + RATE_SLOTS - offset) % RATE_SLOTS;
                self.ring[source][index] as i64
            })
            .collect()
    }

    fn rates_map(&self) -> RateMap {
        let mut map = RateMap::new();
        for (index, source) in RATE_SOURCES.iter().enumerate() {
            for (label, seconds) in RATE_WINDOWS {
                map.insert(format!("{source}@{label}"), self.rate(index, seconds));
            }
        }
        map
    }
}

// ---------------------------------------------------------------------------
// 每周期 IP / 路径映射
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default)]
struct IpUsage {
    requests: u64,
    blocked: u64,
    request_bytes: u64,
    response_bytes: u64,
    errors: u64,
    in_flight: i64,
}

impl IpUsage {
    fn is_zero(&self) -> bool {
        self.requests == 0
            && self.blocked == 0
            && self.request_bytes == 0
            && self.response_bytes == 0
            && self.errors == 0
            && self.in_flight == 0
    }

    fn add(&mut self, other: &IpUsage) {
        self.requests = self.requests.saturating_add(other.requests);
        self.blocked = self.blocked.saturating_add(other.blocked);
        self.request_bytes = self.request_bytes.saturating_add(other.request_bytes);
        self.response_bytes = self.response_bytes.saturating_add(other.response_bytes);
        self.errors = self.errors.saturating_add(other.errors);
        self.in_flight = self.in_flight.saturating_add(other.in_flight);
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct PathUsage {
    requests: u64,
    request_bytes: u64,
    response_bytes: u64,
    errors: u64,
    in_flight: i64,
}

impl PathUsage {
    fn is_zero(&self) -> bool {
        self.requests == 0
            && self.request_bytes == 0
            && self.response_bytes == 0
            && self.errors == 0
            && self.in_flight == 0
    }

    fn add(&mut self, other: &PathUsage) {
        self.requests = self.requests.saturating_add(other.requests);
        self.request_bytes = self.request_bytes.saturating_add(other.request_bytes);
        self.response_bytes = self.response_bytes.saturating_add(other.response_bytes);
        self.errors = self.errors.saturating_add(other.errors);
        self.in_flight = self.in_flight.saturating_add(other.in_flight);
    }
}

#[derive(Clone, Debug, Default)]
struct RawIps {
    map: HashMap<IpAddr, IpUsage>,
    overflow: IpUsage,
}

impl RawIps {
    /// 是否没有任何实际数据：按值判断（所有行与 overflow 均为零），全零占位行不算数据。
    ///
    /// 跨周期零字节终态（例如 HEAD/204 的 completed、非故障无字节 failed、SSE 零字节）或禁用期
    /// 结构回收可能留下零值条目；若只判断 `map.is_empty()` 会把这些周期误判为“有数据”，导致
    /// `ips` 输出为空、`*FromPreviousPeriod=false` 并覆盖 `previous_*`，违反 R-105 上一非空周期沿用。
    fn is_empty(&self) -> bool {
        self.overflow.is_zero() && self.map.values().all(IpUsage::is_zero)
    }

    fn merge_from(&mut self, other: &RawIps) {
        for (ip, usage) in &other.map {
            self.map.entry(*ip).or_default().add(usage);
        }
        self.overflow.add(&other.overflow);
    }
}

#[derive(Clone, Debug, Default)]
struct RawPaths {
    map: HashMap<String, PathUsage>,
    overflow: PathUsage,
}

impl RawPaths {
    /// 是否没有任何实际数据（按值判断，全零占位行不算数据；语义同 [`RawIps::is_empty`]）。
    fn is_empty(&self) -> bool {
        self.overflow.is_zero() && self.map.values().all(PathUsage::is_zero)
    }

    fn merge_from(&mut self, other: &RawPaths) {
        for (path, usage) in &other.map {
            self.map.entry(path.clone()).or_default().add(usage);
        }
        self.overflow.add(&other.overflow);
    }
}

#[derive(Default)]
struct PeriodMaps {
    ips: RawIps,
    paths: RawPaths,
}

#[derive(Clone, Debug)]
enum IpKey {
    Address(IpAddr),
    Overflow,
}

#[derive(Clone, Debug)]
enum PathKey {
    Path(String),
    Overflow,
}

fn canonical_ip(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => IpAddr::V4(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => IpAddr::V6(v6),
        },
    }
}

/// 单次 target 失败/中止已计入全局 `errors["target"]` 的待抵扣额度：
/// 随后的 `request_failed(category="target")` 消费它以免重复增加全局错误；`per_ip_path_counted`
/// 记录 target_outcome 当时是否已按请求上下文给 per-IP/per-path `errors` +1，从而终态不再重复加。
#[derive(Clone, Copy, Debug)]
struct TargetErrorCredit {
    request_id: Option<u64>,
    per_ip_path_counted: bool,
}

/// 一次 per-IP/per-path 行更新：字段为增量（saturating），`complete_in_flight` 表示对行 `in_flight`
/// 做 saturating_sub(1)。
///
/// 跨周期归属：若令牌键在当前周期表不存在且存在任一实际数据增量（request_bytes/response_bytes/
/// errors 非零），按令牌键重新插入默认行并应用（新周期 `requests=0` 但响应字节/错误可见）。
/// 若键不存在且实际数据增量全为 0（仅 `complete_in_flight`，例如跨周期零字节终态或禁用期结构回收），
/// 不创建全零占位行——零占位不算“本周期有数据”，不得抑制 R-105 的上一非空周期 `ips/paths` 沿用；
/// 若键已存在，仍对既有行做 `in_flight` saturating 递减。
#[derive(Clone, Copy, Debug, Default)]
struct UsageDelta {
    request_bytes: u64,
    response_bytes: u64,
    errors: u64,
    complete_in_flight: bool,
}

fn apply_ip_usage_delta(usage: &mut IpUsage, delta: UsageDelta) {
    usage.request_bytes = usage.request_bytes.saturating_add(delta.request_bytes);
    usage.response_bytes = usage.response_bytes.saturating_add(delta.response_bytes);
    usage.errors = usage.errors.saturating_add(delta.errors);
    if delta.complete_in_flight {
        usage.in_flight = usage.in_flight.saturating_sub(1).max(0);
    }
}

fn apply_path_usage_delta(usage: &mut PathUsage, delta: UsageDelta) {
    usage.request_bytes = usage.request_bytes.saturating_add(delta.request_bytes);
    usage.response_bytes = usage.response_bytes.saturating_add(delta.response_bytes);
    usage.errors = usage.errors.saturating_add(delta.errors);
    if delta.complete_in_flight {
        usage.in_flight = usage.in_flight.saturating_sub(1).max(0);
    }
}

fn apply_ip_delta(period: &mut PeriodMaps, key: &IpKey, delta: UsageDelta) {
    let has_measurements =
        delta.request_bytes != 0 || delta.response_bytes != 0 || delta.errors != 0;
    match key {
        IpKey::Address(address) => {
            if has_measurements {
                let usage = period.ips.map.entry(*address).or_default();
                apply_ip_usage_delta(usage, delta);
            } else if let Some(usage) = period.ips.map.get_mut(address) {
                // 键已存在（本周期已有真实数据）才做结构性 in_flight 递减；缺失键不插全零占位行。
                apply_ip_usage_delta(usage, delta);
            }
        }
        IpKey::Overflow => apply_ip_usage_delta(&mut period.ips.overflow, delta),
    }
}

fn apply_path_delta(period: &mut PeriodMaps, key: &PathKey, delta: UsageDelta) {
    let has_measurements =
        delta.request_bytes != 0 || delta.response_bytes != 0 || delta.errors != 0;
    match key {
        PathKey::Path(text) => {
            if has_measurements {
                let usage = period.paths.map.entry(text.clone()).or_default();
                apply_path_usage_delta(usage, delta);
            } else if let Some(usage) = period.paths.map.get_mut(text) {
                // 键已存在（本周期已有真实数据）才做结构性 in_flight 递减；缺失键不插全零占位行。
                apply_path_usage_delta(usage, delta);
            }
        }
        PathKey::Overflow => apply_path_usage_delta(&mut period.paths.overflow, delta),
    }
}

fn finalize_ips(raw: &RawIps, store_top: usize) -> Vec<IpUsageRow> {
    let mut rows: Vec<IpUsageRow> = raw
        .map
        .iter()
        .filter(|(_, usage)| !usage.is_zero())
        .map(|(ip, usage)| IpUsageRow {
            ip: ip.to_string(),
            requests: usage.requests as i64,
            blocked: usage.blocked as i64,
            request_bytes: usage.request_bytes as i64,
            response_bytes: usage.response_bytes as i64,
            errors: usage.errors as i64,
            in_flight: usage.in_flight,
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .requests
            .cmp(&left.requests)
            .then_with(|| left.ip.cmp(&right.ip))
    });
    if store_top > 0 {
        rows.truncate(store_top);
    } else {
        rows.clear();
    }
    if !raw.overflow.is_zero() {
        rows.push(IpUsageRow {
            ip: OVERFLOW_KEY.to_owned(),
            requests: raw.overflow.requests as i64,
            blocked: raw.overflow.blocked as i64,
            request_bytes: raw.overflow.request_bytes as i64,
            response_bytes: raw.overflow.response_bytes as i64,
            errors: raw.overflow.errors as i64,
            in_flight: raw.overflow.in_flight,
        });
    }
    rows
}

fn finalize_paths(raw: &RawPaths, store_top: usize) -> Vec<PathUsageRow> {
    let mut rows: Vec<PathUsageRow> = raw
        .map
        .iter()
        .filter(|(_, usage)| !usage.is_zero())
        .map(|(path, usage)| PathUsageRow {
            path: path.clone(),
            requests: usage.requests as i64,
            request_bytes: usage.request_bytes as i64,
            response_bytes: usage.response_bytes as i64,
            errors: usage.errors as i64,
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .requests
            .cmp(&left.requests)
            .then_with(|| left.path.cmp(&right.path))
    });
    if store_top > 0 {
        rows.truncate(store_top);
    } else {
        rows.clear();
    }
    if !raw.overflow.is_zero() {
        rows.push(PathUsageRow {
            path: OVERFLOW_KEY.to_owned(),
            requests: raw.overflow.requests as i64,
            request_bytes: raw.overflow.request_bytes as i64,
            response_bytes: raw.overflow.response_bytes as i64,
            errors: raw.overflow.errors as i64,
        });
    }
    rows
}

// ---------------------------------------------------------------------------
// 每实例指标状态
// ---------------------------------------------------------------------------

struct InstanceMetrics {
    counters: Counters,
    in_flight: AtomicI64,
    in_flight_peak: AtomicU64,
    target_in_flight: AtomicI64,
    target_in_flight_peak: AtomicU64,
    methods: [AtomicU64; METHOD_COUNT],
    status: [AtomicU64; STATUS_TABLE_LEN],
    target_status: [AtomicU64; STATUS_TABLE_LEN],
    tunnel_packets_out: [AtomicU64; 9],
    tunnel_packets_in: [AtomicU64; 9],
    errors_by_category: Mutex<BTreeMap<String, u64>>,
    buckets: Buckets,
    rate: Mutex<RateWindowState>,
    period: Mutex<PeriodMaps>,
    previous_ips: Mutex<Option<RawIps>>,
    previous_paths: Mutex<Option<RawPaths>>,
    active: Mutex<Vec<RequestCtx>>,
    delta_previous: Mutex<[u64; DELTA_COUNT]>,
    pending_target_error_credits: Mutex<Vec<TargetErrorCredit>>,
}

impl InstanceMetrics {
    fn new() -> Self {
        let mut errors_by_category = BTreeMap::new();
        for category in ERROR_CATEGORIES {
            errors_by_category.insert(category.to_owned(), 0);
        }
        Self {
            counters: Counters::new(),
            in_flight: AtomicI64::new(0),
            in_flight_peak: AtomicU64::new(0),
            target_in_flight: AtomicI64::new(0),
            target_in_flight_peak: AtomicU64::new(0),
            methods: std::array::from_fn(|_| AtomicU64::new(0)),
            status: std::array::from_fn(|_| AtomicU64::new(0)),
            target_status: std::array::from_fn(|_| AtomicU64::new(0)),
            tunnel_packets_out: std::array::from_fn(|_| AtomicU64::new(0)),
            tunnel_packets_in: std::array::from_fn(|_| AtomicU64::new(0)),
            errors_by_category: Mutex::new(errors_by_category),
            buckets: Buckets::new(),
            rate: Mutex::new(RateWindowState::new()),
            period: Mutex::new(PeriodMaps::default()),
            previous_ips: Mutex::new(None),
            previous_paths: Mutex::new(None),
            active: Mutex::new(Vec::new()),
            delta_previous: Mutex::new([0; DELTA_COUNT]),
            pending_target_error_credits: Mutex::new(Vec::new()),
        }
    }

    fn rate_values(&self) -> [u64; RATE_SOURCE_COUNT] {
        std::array::from_fn(|index| self.counters.get(RATE_COUNTERS[index]))
    }

    fn sample_rate(&self) {
        let current = self.rate_values();
        lock_mutex(&self.rate).sample(current);
    }

    fn record_error(&self, category: &str) {
        self.counters.inc(Counter::Errors);
        let mut categories = lock_mutex(&self.errors_by_category);
        let key = if categories.contains_key(category) || categories.len() < MAX_ERROR_CATEGORIES {
            category.to_owned()
        } else {
            "other".to_owned()
        };
        *categories.entry(key).or_insert(0) += 1;
    }

    fn take_deltas(&self) -> [u64; DELTA_COUNT] {
        let mut previous = lock_mutex(&self.delta_previous);
        let mut deltas = [0u64; DELTA_COUNT];
        for (index, counter) in DELTA_COUNTERS.iter().enumerate() {
            let current = self.counters.get(*counter);
            deltas[index] = current.saturating_sub(previous[index]);
            previous[index] = current;
        }
        deltas
    }

    fn has_activity(&self) -> bool {
        self.counters.any_nonzero()
            || self.in_flight.load(Ordering::Relaxed) != 0
            || self.target_in_flight.load(Ordering::Relaxed) != 0
            || self.buckets.any_nonzero()
            || self
                .status
                .iter()
                .any(|value| value.load(Ordering::Relaxed) != 0)
            || self
                .target_status
                .iter()
                .any(|value| value.load(Ordering::Relaxed) != 0)
            || self
                .methods
                .iter()
                .any(|value| value.load(Ordering::Relaxed) != 0)
            || lock_mutex(&self.errors_by_category)
                .values()
                .any(|count| *count != 0)
    }

    fn push_active(&self, context: RequestCtx) {
        lock_mutex(&self.active).push(context);
    }

    /// 按请求序号移除 active 令牌（`*_ctx` 终态使用；并发完成顺序任意）。
    fn take_active_by_id(&self, id: u64) -> Option<RequestCtx> {
        let mut active = lock_mutex(&self.active);
        let position = active.iter().rposition(|context| context.id == id)?;
        Some(active.remove(position))
    }

    /// 旧兼容签名用：LIFO 弹出最近接纳的仍活动请求（仅单请求顺序/单并发可用）。
    fn take_active_legacy(&self) -> Option<RequestCtx> {
        lock_mutex(&self.active).pop()
    }

    /// 旧兼容签名用：读取 active 栈顶（仅单请求顺序/单并发可用）。
    fn peek_active_legacy(&self) -> Option<RequestCtx> {
        lock_mutex(&self.active).last().cloned()
    }

    fn push_target_error_credit(&self, credit: TargetErrorCredit) {
        let mut credits = lock_mutex(&self.pending_target_error_credits);
        if credits.len() >= MAX_PENDING_TARGET_CREDITS {
            credits.remove(0);
        }
        credits.push(credit);
    }

    /// 消费一个 target 失败/中止待抵扣额度。`request_id=Some` 时优先精确匹配同一请求；也接受无请求
    /// 序号的旧式额度（旧 `target_outcome` 在空 active 栈上调用）。`request_id=None` 的旧式终态先在
    /// 无序号额度中查找，否则按 LIFO 消费最近额度（维持旧兼容单并发语义）。
    fn take_target_error_credit(&self, request_id: Option<u64>) -> Option<TargetErrorCredit> {
        let mut credits = lock_mutex(&self.pending_target_error_credits);
        if let Some(id) = request_id {
            if let Some(position) = credits
                .iter()
                .position(|credit| credit.request_id == Some(id))
            {
                return Some(credits.remove(position));
            }
            if let Some(position) = credits
                .iter()
                .position(|credit| credit.request_id.is_none())
            {
                return Some(credits.remove(position));
            }
            return None;
        }
        if let Some(position) = credits
            .iter()
            .rposition(|credit| credit.request_id.is_none())
        {
            return Some(credits.remove(position));
        }
        credits.pop()
    }

    /// 清理某请求尚未消费的 target 失败额度（终态完成/失败/SSE 结束/被禁用期间的终态回收时调用），
    /// 防止额度残留导致后续无关请求误抵扣。
    fn clear_target_error_credits_for(&self, request_id: Option<u64>) {
        let Some(id) = request_id else {
            return;
        };
        lock_mutex(&self.pending_target_error_credits)
            .retain(|credit| credit.request_id != Some(id));
    }

    /// 在途 +1 并更新峰值；返回新的在途值。
    fn increment_in_flight(&self) {
        let current = self.in_flight.fetch_add(1, Ordering::AcqRel) + 1;
        if current > 0 {
            self.in_flight_peak
                .fetch_max(current as u64, Ordering::Relaxed);
        }
    }

    fn decrement_in_flight(&self) {
        let _ = self
            .in_flight
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some(if value > 0 { value - 1 } else { 0 })
            });
    }

    fn increment_target_in_flight(&self) {
        let current = self.target_in_flight.fetch_add(1, Ordering::AcqRel) + 1;
        if current > 0 {
            self.target_in_flight_peak
                .fetch_max(current as u64, Ordering::Relaxed);
        }
    }

    fn decrement_target_in_flight(&self) {
        let _ = self
            .target_in_flight
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some(if value > 0 { value - 1 } else { 0 })
            });
    }

    /// 记录下游状态码（100–599）；范围外的状态码忽略。
    fn record_downstream_status(&self, status: u16) {
        if let Some(slot) = self.status.get(usize::from(status)) {
            slot.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 记录目标状态码（100–599）；`0` 或范围外忽略。
    fn record_target_status(&self, status: u16) {
        if status > 0 {
            if let Some(slot) = self.target_status.get(usize::from(status)) {
                slot.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// 按内部状态码表计算 5 个状态类计数。
fn class_counts(table: &[AtomicU64; STATUS_TABLE_LEN]) -> [u64; 5] {
    let mut classes = [0u64; 5];
    for (class, slot) in classes.iter_mut().enumerate() {
        let base = (class + 1) * 100;
        let mut sum = 0u64;
        for slot in &table[base..base + 100] {
            sum = sum.saturating_add(slot.load(Ordering::Relaxed));
        }
        *slot = sum;
    }
    classes
}

// ---------------------------------------------------------------------------
// 实例信息与 Metrics 句柄
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct InstanceInfo {
    name: String,
    state: InstanceState,
    connected_clients: usize,
    compression_level: u8,
}

impl Default for InstanceInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            state: InstanceState::Stopped,
            connected_clients: 0,
            compression_level: DEFAULT_COMPRESSION_LEVEL,
        }
    }
}

struct MetricsInner {
    instances: RwLock<HashMap<Uuid, Arc<InstanceMetrics>>>,
    system: Arc<InstanceMetrics>,
    global_rate: Mutex<RateWindowState>,
    global_in_flight: AtomicI64,
    global_in_flight_peak: AtomicU64,
    global_target_in_flight: AtomicI64,
    global_target_in_flight_peak: AtomicU64,
    info: RwLock<HashMap<Uuid, InstanceInfo>>,
    order: Mutex<Vec<Uuid>>,
    max_ips: AtomicU32,
    max_paths: AtomicU32,
    store_top_ips: AtomicU32,
    store_top_paths: AtomicU32,
    previous_global_ips: Mutex<Option<RawIps>>,
    previous_global_paths: Mutex<Option<RawPaths>>,
    next_request_id: AtomicU64,
}

/// 指标注册表句柄（廉价克隆；所有克隆共享同一份计数状态）。
///
/// 通过 [`Metrics::new`] / [`Metrics::enabled`] / [`Metrics::disabled`] 创建；通常由
/// `MetricsService` 创建并经 `service.metrics()` 提供给 `httpx-proxy`/`httpx-tunnel` 埋点。
#[derive(Clone)]
pub struct Metrics {
    enabled: Arc<AtomicBool>,
    inner: Arc<MetricsInner>,
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read_lock<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write_lock<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

fn max_ips_default() -> u32 {
    10_000
}
fn max_paths_default() -> u32 {
    1_000
}
fn store_top_ips_default() -> u32 {
    100
}
fn store_top_paths_default() -> u32 {
    100
}

impl Metrics {
    /// 创建启用的新指标注册表（默认限额：maxIps 10000、maxPaths 1000、storeTop 100/100）。
    pub fn enabled() -> Self {
        Self::new(true)
    }

    /// 创建禁用的指标句柄：禁用期间新接纳请求返回 `is_tracked()==false` 的令牌且不计数（其余采集
    /// 入口为 no-op；`MetricsService` 在 `metricsEnabled=false` 时使用；重新启用后从零继续累计）。
    pub fn disabled() -> Self {
        Self::new(false)
    }

    /// 创建指定启用状态的新指标注册表。
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(enabled)),
            inner: Arc::new(MetricsInner {
                instances: RwLock::new(HashMap::new()),
                system: Arc::new(InstanceMetrics::new()),
                global_rate: Mutex::new(RateWindowState::new()),
                global_in_flight: AtomicI64::new(0),
                global_in_flight_peak: AtomicU64::new(0),
                global_target_in_flight: AtomicI64::new(0),
                global_target_in_flight_peak: AtomicU64::new(0),
                info: RwLock::new(HashMap::new()),
                order: Mutex::new(Vec::new()),
                max_ips: AtomicU32::new(max_ips_default()),
                max_paths: AtomicU32::new(max_paths_default()),
                store_top_ips: AtomicU32::new(store_top_ips_default()),
                store_top_paths: AtomicU32::new(store_top_paths_default()),
                previous_global_ips: Mutex::new(None),
                previous_global_paths: Mutex::new(None),
                next_request_id: AtomicU64::new(0),
            }),
        }
    }

    /// 指标是否启用。禁用时新请求不计数（`request_admitted` 返回 `is_tracked()==false` 的令牌，其
    /// `*_ctx` 调用为 no-op）；禁用前已接纳请求的终态调用仍回收 in-flight/target.in-flight、active
    /// 令牌、per-IP/per-path inFlight，并对已打开隧道配对递增 `tunnel.closes`（结构性状态），其余
    /// 采集项不增长。`instance_state` 等元信息更新不受影响。
    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// 设置启用状态（由 `MetricsService` 随配置热更新调用）；累计计数器不清零、不补记停用期间流量。
    ///
    /// 采用“结构性状态与采集门控解耦”而非清空状态：禁用期间新接纳请求不计数（untracked 令牌）；禁用
    /// 前已接纳请求的终态/目标结果仍递减 in-flight、回收 active 令牌与 per-IP/path inFlight、配对
    /// `tunnel.closes`；重新启用后 gauge 立即反映真实在途，无需清零历史计数或 peak 采集。峰值
    /// （gaugePeaks）仍只由汇总周期 `build_snapshots` 读取并重置，禁用本身不改动它。
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    /// 配置每周期基数与 Top 限额（热更新；下个周期/下次插入起生效）：
    /// `max_ips`/`max_paths` 为每周期内存键上限，`store_top_ips`/`store_top_paths` 为快照普通行上限。
    /// 0 值按 1 处理。
    pub fn configure_limits(
        &self,
        max_ips: u32,
        max_paths: u32,
        store_top_ips: u32,
        store_top_paths: u32,
    ) {
        self.inner.max_ips.store(max_ips.max(1), Ordering::Relaxed);
        self.inner
            .max_paths
            .store(max_paths.max(1), Ordering::Relaxed);
        self.inner
            .store_top_ips
            .store(store_top_ips.max(1), Ordering::Relaxed);
        self.inner
            .store_top_paths
            .store(store_top_paths.max(1), Ordering::Relaxed);
    }

    fn instance(&self, instance: Uuid) -> Arc<InstanceMetrics> {
        if let Some(existing) = read_lock(&self.inner.instances).get(&instance) {
            return Arc::clone(existing);
        }
        let mut map = write_lock(&self.inner.instances);
        Arc::clone(
            map.entry(instance)
                .or_insert_with(|| Arc::new(InstanceMetrics::new())),
        )
    }

    fn existing_instance(&self, instance: Uuid) -> Option<Arc<InstanceMetrics>> {
        read_lock(&self.inner.instances).get(&instance).cloned()
    }

    /// 终态/目标结果旧签名使用的实例查找：启用时允许惰性创建实例状态；禁用时只对已经存在的
    /// 实例做结构性回收，避免为禁用期间从未采集过的事件新建空实例。
    fn legacy_instance(&self, instance: Uuid) -> Option<Arc<InstanceMetrics>> {
        if self.is_enabled() {
            Some(self.instance(instance))
        } else {
            self.existing_instance(instance)
        }
    }

    fn decrement_global_in_flight(&self) {
        let _ =
            self.inner
                .global_in_flight
                .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                    Some(if value > 0 { value - 1 } else { 0 })
                });
    }

    fn decrement_global_target_in_flight(&self) {
        let _ = self.inner.global_target_in_flight.try_update(
            Ordering::AcqRel,
            Ordering::Acquire,
            |value| Some(if value > 0 { value - 1 } else { 0 }),
        );
    }

    /// 记录/更新实例的运行状态信息（供快照 `instances[]`、`gauges.connectedClients` 与全局
    /// `tunnel.compressionLevel` 使用）。首次登记的实例顺序即“创建顺序”，全局快照压缩级别取最后
    /// 登记（最新创建）的实例。可在指标禁用时调用（仅元信息，不计入任何指标）。
    pub fn instance_state(
        &self,
        instance: Uuid,
        state: InstanceState,
        connected_clients: usize,
        name: &str,
    ) {
        let mut info_map = write_lock(&self.inner.info);
        let existed = if let Some(entry) = info_map.get_mut(&instance) {
            entry.state = state;
            entry.connected_clients = connected_clients;
            entry.name = name.to_owned();
            true
        } else {
            info_map.insert(
                instance,
                InstanceInfo {
                    name: name.to_owned(),
                    state,
                    connected_clients,
                    compression_level: DEFAULT_COMPRESSION_LEVEL,
                },
            );
            false
        };
        drop(info_map);
        if !existed {
            let mut order = lock_mutex(&self.inner.order);
            if !order.contains(&instance) {
                order.push(instance);
            }
        }
    }

    /// 记录实例当前生效的压缩级别（供快照 `tunnel.compressionLevel/window` 与 `instances[]` 使用）。
    /// 可在 [`Metrics::instance_state`] 之前或之后调用。
    pub fn set_instance_compression_level(&self, instance: Uuid, compression_level: u8) {
        let mut info_map = write_lock(&self.inner.info);
        let existed = if let Some(entry) = info_map.get_mut(&instance) {
            entry.compression_level = compression_level;
            true
        } else {
            info_map.insert(
                instance,
                InstanceInfo {
                    compression_level,
                    ..InstanceInfo::default()
                },
            );
            false
        };
        drop(info_map);
        if !existed {
            let mut order = lock_mutex(&self.inner.order);
            if !order.contains(&instance) {
                order.push(instance);
            }
        }
    }

    /// 读取实例当前登记信息中的压缩级别（未登记返回 `None`）。
    pub fn instance_compression_level(&self, instance: Uuid) -> Option<u8> {
        read_lock(&self.inner.info)
            .get(&instance)
            .map(|info| info.compression_level)
    }

    /// 返回所有已知实例 ID（已登记信息的实例按创建顺序在前，仅有指标数据的实例按 UUID 字符串序在后）。
    /// `MetricsService` 用它按实例查询历史趋势、组装每实例快照。
    pub fn instance_ids(&self) -> Vec<Uuid> {
        let info_map = read_lock(&self.inner.info);
        let metrics_map = read_lock(&self.inner.instances);
        let order = lock_mutex(&self.inner.order).clone();
        let mut ids: Vec<Uuid> = Vec::new();
        for id in &order {
            if (info_map.contains_key(id) || metrics_map.contains_key(id)) && !ids.contains(id) {
                ids.push(*id);
            }
        }
        let mut remaining: Vec<Uuid> = info_map
            .keys()
            .chain(metrics_map.keys())
            .filter(|id| !ids.contains(id))
            .copied()
            .collect();
        remaining.sort_by_key(|id| id.to_string());
        remaining.dedup();
        ids.extend(remaining);
        ids
    }

    // -----------------------------------------------------------------------
    // 请求埋点
    // -----------------------------------------------------------------------

    fn intern_ip_key(period: &mut PeriodMaps, ip: IpAddr, max_ips: usize) -> IpKey {
        if period.ips.map.contains_key(&ip) {
            return IpKey::Address(ip);
        }
        if period.ips.map.len() < max_ips {
            period.ips.map.insert(ip, IpUsage::default());
            IpKey::Address(ip)
        } else {
            IpKey::Overflow
        }
    }

    fn intern_path_key(period: &mut PeriodMaps, path: String, max_paths: usize) -> PathKey {
        if period.paths.map.contains_key(&path) {
            return PathKey::Path(path);
        }
        if period.paths.map.len() < max_paths {
            period.paths.map.insert(path.clone(), PathUsage::default());
            PathKey::Path(path)
        } else {
            PathKey::Overflow
        }
    }

    /// 请求已被代理入口接纳（通过白名单之后），返回必须保存并传递给各 `*_ctx` 埋点的归属令牌
    /// [`RequestCtx`]。启用时：`http.requests+1`、`methods[normalize_method]+1`、在途 +1 并更新峰值、
    /// per-IP/per-path `requests+1`（受 `metricsMaxIps`/`metricsMaxPaths` 基数限制，超限归入
    /// `__overflow__`），令牌入 active 栈。白名单拦截的请求不得调用本方法（只调用 `request_blocked`）。
    ///
    /// 禁用时：不计数、不创建实例状态、不入栈，直接返回 `is_tracked()==false` 的令牌；该令牌后续
    /// 所有 `*_ctx` 调用均为 no-op。调用方仍应统一保存返回的令牌以简化代码。
    ///
    /// 返回类型由 `()` 改为 [`RequestCtx`] 是向后兼容的源码级扩展：旧语句式调用（忽略返回值）
    /// 仍可编译，但它们只能依赖旧的 LIFO 兼容方法完成归属（不适用于多并发）。
    pub fn request_admitted(&self, instance: Uuid, meta: &RequestMeta) -> RequestCtx {
        let ip = canonical_ip(meta.ip);
        let path = normalize_path(&meta.path);
        if !self.is_enabled() {
            return RequestCtx {
                instance,
                id: 0,
                ip_key: IpKey::Address(ip),
                path_key: PathKey::Path(path),
                tracked: false,
            };
        }
        let im = self.instance(instance);
        let id = self.inner.next_request_id.fetch_add(1, Ordering::Relaxed) + 1;
        im.counters.inc(Counter::HttpRequests);
        im.methods[method_index(&meta.method)].fetch_add(1, Ordering::Relaxed);
        im.increment_in_flight();
        let global_in_flight = self.inner.global_in_flight.fetch_add(1, Ordering::AcqRel) + 1;
        if global_in_flight > 0 {
            self.inner
                .global_in_flight_peak
                .fetch_max(global_in_flight as u64, Ordering::Relaxed);
        }

        let max_ips = self.inner.max_ips.load(Ordering::Relaxed) as usize;
        let max_paths = self.inner.max_paths.load(Ordering::Relaxed) as usize;
        let mut period = lock_mutex(&im.period);
        let ip_key = Self::intern_ip_key(&mut period, ip, max_ips);
        let path_key = Self::intern_path_key(&mut period, path, max_paths);
        match &ip_key {
            IpKey::Address(address) => {
                let usage = period.ips.map.entry(*address).or_default();
                usage.requests = usage.requests.saturating_add(1);
                usage.in_flight = usage.in_flight.saturating_add(1);
            }
            IpKey::Overflow => {
                period.ips.overflow.requests = period.ips.overflow.requests.saturating_add(1);
                period.ips.overflow.in_flight = period.ips.overflow.in_flight.saturating_add(1);
            }
        }
        match &path_key {
            PathKey::Path(text) => {
                let usage = period.paths.map.entry(text.clone()).or_default();
                usage.requests = usage.requests.saturating_add(1);
                usage.in_flight = usage.in_flight.saturating_add(1);
            }
            PathKey::Overflow => {
                period.paths.overflow.requests = period.paths.overflow.requests.saturating_add(1);
                period.paths.overflow.in_flight = period.paths.overflow.in_flight.saturating_add(1);
            }
        }
        let context = RequestCtx {
            instance,
            id,
            ip_key: ip_key.clone(),
            path_key: path_key.clone(),
            tracked: true,
        };
        drop(period);
        im.push_active(context.clone());
        context
    }

    /// 白名单拦截一次请求：`http.blocked+1`、per-IP `blocked+1`。不计 `http.requests`、`methods`、
    /// `statusClasses`、`target.*` 与 per-path。
    pub fn request_blocked(&self, instance: Uuid, ip: IpAddr) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.inc(Counter::HttpBlocked);
        let ip = canonical_ip(ip);
        let max_ips = self.inner.max_ips.load(Ordering::Relaxed) as usize;
        let mut period = lock_mutex(&im.period);
        if period.ips.map.contains_key(&ip) {
            if let Some(usage) = period.ips.map.get_mut(&ip) {
                usage.blocked = usage.blocked.saturating_add(1);
            }
        } else if period.ips.map.len() < max_ips {
            period.ips.map.insert(
                ip,
                IpUsage {
                    blocked: 1,
                    ..IpUsage::default()
                },
            );
        } else {
            period.ips.overflow.blocked = period.ips.overflow.blocked.saturating_add(1);
        }
    }

    /// 请求体读取阶段（令牌版本，推荐）：记录实际读取字节数（`http.requestBytes += bytes`、per-IP/
    /// per-path `requestBytes += bytes`、`size.request` 桶记录一次）。应在每次完整读取请求体后调用
    /// 一次（无请求体也可传 0，使 `size.request.total` 计入该请求）。令牌键在当前周期表缺失时
    /// （请求跨快照周期）按令牌 IP/path 重新插入行并累加 requestBytes（`requests` 保持 0）。
    /// 未 tracked（接纳时禁用）或当前禁用时为 no-op。
    pub fn request_body_read_ctx(&self, ctx: &RequestCtx, bytes: u64) {
        if !ctx.is_tracked() || !self.is_enabled() {
            return;
        }
        let im = self.instance(ctx.instance);
        im.counters.add(Counter::HttpRequestBytes, bytes);
        im.buckets.size_request.record(bytes);
        if bytes == 0 {
            return;
        }
        let delta = UsageDelta {
            request_bytes: bytes,
            ..UsageDelta::default()
        };
        let mut period = lock_mutex(&im.period);
        apply_ip_delta(&mut period, &ctx.ip_key, delta);
        apply_path_delta(&mut period, &ctx.path_key, delta);
    }

    /// 请求体读取阶段（旧兼容签名）：对 per-IP/per-path 归属读取每实例 active 栈顶的 LIFO 近似；
    /// 仅适合单请求顺序调用（或单并发），多并发必须使用 [`Metrics::request_body_read_ctx`]。
    pub fn request_body_read(&self, instance: Uuid, bytes: u64) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.add(Counter::HttpRequestBytes, bytes);
        im.buckets.size_request.record(bytes);
        if bytes == 0 {
            return;
        }
        if let Some(context) = im.peek_active_legacy() {
            let delta = UsageDelta {
                request_bytes: bytes,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
        }
    }

    /// 普通请求被代理完整、正常地交付给下游（令牌版本，推荐）：`requests.completed+1`、下游状态类 +1、
    /// `http.responseBytes += response_bytes`、per-IP/per-path `responseBytes += bytes` 且 `inFlight`
    /// saturating 递减、`size.response` 记录、`latency.server` 记录耗时、`requests.durationMs += elapsed_ms`、
    /// 请求/target 之外的全局请求在途 -1，并从 active 栈移除该令牌、清理未消费的 target 失败额度。
    ///
    /// 跨周期：若令牌键在当前周期表不存在（准入周期已快照、请求在下一周期完成），则重新插入该
    /// IP/path 行：`requests=0`，累加 `response_bytes`，`in_flight` 从 0 saturating 到 0。禁用期间调用
    /// 仅做结构性回收（递减请求/target 之外的 in-flight 与 per-IP/path inFlight、移除令牌/额度），
    /// 不增加任何采集计数/桶/行字节。未 tracked 令牌为 no-op。
    pub fn request_completed_ctx(
        &self,
        ctx: &RequestCtx,
        status: u16,
        response_bytes: u64,
        elapsed: Duration,
    ) {
        if !ctx.is_tracked() {
            return;
        }
        let im = self.instance(ctx.instance);
        let _ = im.take_active_by_id(ctx.id);
        self.finish_request_completed(&im, Some(ctx), status, response_bytes, elapsed);
    }

    /// 普通请求完成（旧兼容签名）：per-IP/per-path 归属按每实例 active 栈 LIFO 弹栈近似；仅适合
    /// 单请求顺序调用，多并发必须使用 [`Metrics::request_completed_ctx`]。禁用时仍对已接纳请求做
    /// 结构性回收（递减 in-flight、弹栈、per-IP/path inFlight 递减），不记录采集计数。
    pub fn request_completed(
        &self,
        instance: Uuid,
        status: u16,
        response_bytes: u64,
        elapsed: Duration,
    ) {
        if let Some(im) = self.legacy_instance(instance) {
            let ctx = im.take_active_legacy();
            self.finish_request_completed(&im, ctx.as_ref(), status, response_bytes, elapsed);
        }
    }

    fn finish_request_completed(
        &self,
        im: &InstanceMetrics,
        ctx: Option<&RequestCtx>,
        status: u16,
        response_bytes: u64,
        elapsed: Duration,
    ) {
        let enabled = self.is_enabled();
        if let Some(context) = ctx {
            im.clear_target_error_credits_for(Some(context.id));
        }
        if enabled {
            let elapsed_ms = duration_millis(elapsed);
            im.counters.inc(Counter::RequestsCompleted);
            im.record_downstream_status(status);
            im.counters.add(Counter::HttpResponseBytes, response_bytes);
            im.buckets.size_response.record(response_bytes);
            im.buckets.latency_server.record(elapsed_ms);
            im.counters.add(Counter::RequestsDurationMs, elapsed_ms);
        }
        im.decrement_in_flight();
        self.decrement_global_in_flight();
        if let Some(context) = ctx {
            let delta = UsageDelta {
                response_bytes: if enabled { response_bytes } else { 0 },
                complete_in_flight: true,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
        }
    }

    /// 已接纳但未完成/失败的请求（令牌版本，推荐）：`requests.failed+1`、若 `status=Some(code)` 下游
    /// 状态类 +1、`latency.server` 记录、`requests.durationMs` 累加、请求在途 -1，并从 active 栈移除
    /// 令牌/清理额度；仅当 `category` 属于故障类 [`ERROR_CATEGORIES`] 时计入 `errors`/`errorsByCategory`
    /// 与 per-IP/per-path `errors`（`"method"`、`"body.too_large"`、`"limit.concurrent"`、`"no_client"`、
    /// `"downstream_closed"` 等代理拒绝类不计入 `errors`）。
    ///
    /// `category="target"` 与 [`Metrics::target_outcome_ctx`] 的 Failed/Aborted 配套防重：
    /// target_outcome 已计全局 `errors["target"]`，且若当时有请求令牌则同时计 per-IP/per-path errors；
    /// 这里的终态按请求序号消费待抵扣额度，跳过已计过的全局错误与（当 `per_ip_path_counted` 为真时）
    /// per-IP/per-path errors，但仍计 `requests.failed`、状态类、耗时与 in-flight 递减。若未先调
    /// target_outcome，或 target_outcome 当时没有请求令牌，则本方法补计缺少的错误（全局；有令牌时
    /// 也含 per-IP/per-path）。禁用期间仅做结构性回收与额度清理，不计任何采集项。
    pub fn request_failed_ctx(
        &self,
        ctx: &RequestCtx,
        status: Option<u16>,
        category: &str,
        elapsed: Duration,
    ) {
        if !ctx.is_tracked() {
            return;
        }
        let im = self.instance(ctx.instance);
        let _ = im.take_active_by_id(ctx.id);
        self.finish_request_failed(&im, Some(ctx), status, category, elapsed);
    }

    /// 已接纳请求失败（旧兼容签名）：per-IP/per-path 归属按每实例 active 栈 LIFO 弹栈近似；仅适合
    /// 单请求顺序调用，多并发必须使用 [`Metrics::request_failed_ctx`]。禁用时仍做结构性回收。
    pub fn request_failed(
        &self,
        instance: Uuid,
        status: Option<u16>,
        category: &str,
        elapsed: Duration,
    ) {
        if let Some(im) = self.legacy_instance(instance) {
            let ctx = im.take_active_legacy();
            self.finish_request_failed(&im, ctx.as_ref(), status, category, elapsed);
        }
    }

    fn finish_request_failed(
        &self,
        im: &InstanceMetrics,
        ctx: Option<&RequestCtx>,
        status: Option<u16>,
        category: &str,
        elapsed: Duration,
    ) {
        let enabled = self.is_enabled();
        let ctx_id = ctx.map(|context| context.id);
        let mut add_per_ip_errors = false;
        if enabled {
            let elapsed_ms = duration_millis(elapsed);
            im.counters.inc(Counter::RequestsFailed);
            if let Some(code) = status {
                im.record_downstream_status(code);
            }
            let is_fault = ERROR_CATEGORIES.contains(&category);
            if category == "target" {
                let (already_counted, already_per_ip) = match im.take_target_error_credit(ctx_id) {
                    Some(credit) => (true, credit.per_ip_path_counted),
                    None => (false, false),
                };
                if !already_counted {
                    im.record_error("target");
                }
                if ctx.is_some() && !already_per_ip {
                    add_per_ip_errors = true;
                }
            } else {
                im.clear_target_error_credits_for(ctx_id);
                if is_fault {
                    im.record_error(category);
                    if ctx.is_some() {
                        add_per_ip_errors = true;
                    }
                }
            }
            im.buckets.latency_server.record(elapsed_ms);
            im.counters.add(Counter::RequestsDurationMs, elapsed_ms);
        } else {
            im.clear_target_error_credits_for(ctx_id);
        }
        im.decrement_in_flight();
        self.decrement_global_in_flight();
        if let Some(context) = ctx {
            let delta = UsageDelta {
                errors: if add_per_ip_errors { 1 } else { 0 },
                complete_in_flight: true,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
        }
    }

    // -----------------------------------------------------------------------
    // SSE 埋点
    // -----------------------------------------------------------------------

    /// 下游 SSE 响应头成功下发：`sse.streams.started+1`，状态码计入下游状态类。
    pub fn sse_started(&self, instance: Uuid, status: u16) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.inc(Counter::SseStreamsStarted);
        im.record_downstream_status(status);
    }

    /// 下游写出一个 SSE 数据块（令牌版本，推荐）：`sse.events+1`、`sse.bytes += bytes`、
    /// `http.responseBytes += bytes`、该请求 per-IP/per-path `responseBytes += bytes`。跨周期时按
    /// 令牌键在当前周期重新插入行并累加 responseBytes（`requests` 保持 0）。禁用或未 tracked 时 no-op。
    pub fn sse_event_ctx(&self, ctx: &RequestCtx, bytes: u64) {
        if !ctx.is_tracked() || !self.is_enabled() {
            return;
        }
        let im = self.instance(ctx.instance);
        im.counters.inc(Counter::SseEvents);
        im.counters.add(Counter::SseBytes, bytes);
        im.counters.add(Counter::HttpResponseBytes, bytes);
        if bytes == 0 {
            return;
        }
        let delta = UsageDelta {
            response_bytes: bytes,
            ..UsageDelta::default()
        };
        let mut period = lock_mutex(&im.period);
        apply_ip_delta(&mut period, &ctx.ip_key, delta);
        apply_path_delta(&mut period, &ctx.path_key, delta);
    }

    /// 下游写出一个 SSE 数据块（旧兼容签名）：per-IP/per-path 归属读取 active 栈顶的 LIFO 近似；
    /// 仅适合单请求顺序调用，多并发必须使用 [`Metrics::sse_event_ctx`]。
    pub fn sse_event(&self, instance: Uuid, bytes: u64) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.inc(Counter::SseEvents);
        im.counters.add(Counter::SseBytes, bytes);
        im.counters.add(Counter::HttpResponseBytes, bytes);
        if bytes == 0 {
            return;
        }
        if let Some(context) = im.peek_active_legacy() {
            let delta = UsageDelta {
                response_bytes: bytes,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
        }
    }

    /// SSE 流正常结束（令牌版本，推荐）：`sse.streams.completed+1`、`duration.sse` 记录耗时、
    /// `requests.completed+1`、`requests.durationMs += elapsed_ms`、请求在途 -1（不记 `latency.server`，
    /// SSE 时长单列），移除 active 令牌并清理未消费的 target 失败额度。禁用期间仅做结构性回收。
    pub fn sse_completed_ctx(&self, ctx: &RequestCtx, elapsed: Duration) {
        if !ctx.is_tracked() {
            return;
        }
        let im = self.instance(ctx.instance);
        let _ = im.take_active_by_id(ctx.id);
        self.finish_sse_completed(&im, Some(ctx), elapsed);
    }

    /// SSE 流正常结束（旧兼容签名）：LIFO 弹栈近似，仅单请求顺序可用；多并发用 [`Metrics::sse_completed_ctx`]。
    pub fn sse_completed(&self, instance: Uuid, elapsed: Duration) {
        if let Some(im) = self.legacy_instance(instance) {
            let ctx = im.take_active_legacy();
            self.finish_sse_completed(&im, ctx.as_ref(), elapsed);
        }
    }

    fn finish_sse_completed(
        &self,
        im: &InstanceMetrics,
        ctx: Option<&RequestCtx>,
        elapsed: Duration,
    ) {
        let enabled = self.is_enabled();
        if let Some(context) = ctx {
            im.clear_target_error_credits_for(Some(context.id));
        }
        if enabled {
            let elapsed_ms = duration_millis(elapsed);
            im.counters.inc(Counter::SseStreamsCompleted);
            im.buckets.duration_sse.record(elapsed_ms);
            im.counters.inc(Counter::RequestsCompleted);
            im.counters.add(Counter::RequestsDurationMs, elapsed_ms);
        }
        im.decrement_in_flight();
        self.decrement_global_in_flight();
        if let Some(context) = ctx {
            let delta = UsageDelta {
                complete_in_flight: true,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
        }
    }

    /// SSE 流异常中止（令牌版本，推荐；下游断开/客户端断连/目标异常/代理错误，每个流最多一次）：
    /// `sse.streams.aborted+1`、`requests.failed+1`、`duration.sse` 记录耗时、`requests.durationMs` 累加、
    /// 请求在途 -1、移除 active 令牌并清理 target 失败待抵扣额度；**本身不增加** `errors`/`errorsByCategory`
    /// 或 per-IP/per-path errors（若中止源于目标失败，错误已由先行的 [`Metrics::target_outcome_ctx`]
    /// Failed/Aborted 计入全局与 per-IP/per-path，二者保持一致），不记 `latency.server`。禁用期间仅做
    /// 结构性回收。
    pub fn sse_aborted_ctx(&self, ctx: &RequestCtx, elapsed: Duration) {
        if !ctx.is_tracked() {
            return;
        }
        let im = self.instance(ctx.instance);
        let _ = im.take_active_by_id(ctx.id);
        self.finish_sse_aborted(&im, Some(ctx), elapsed);
    }

    /// SSE 流异常中止（旧兼容签名）：LIFO 弹栈近似，仅单请求顺序可用；多并发用 [`Metrics::sse_aborted_ctx`]。
    pub fn sse_aborted(&self, instance: Uuid, elapsed: Duration) {
        if let Some(im) = self.legacy_instance(instance) {
            let ctx = im.take_active_legacy();
            self.finish_sse_aborted(&im, ctx.as_ref(), elapsed);
        }
    }

    fn finish_sse_aborted(
        &self,
        im: &InstanceMetrics,
        ctx: Option<&RequestCtx>,
        elapsed: Duration,
    ) {
        let enabled = self.is_enabled();
        if let Some(context) = ctx {
            im.clear_target_error_credits_for(Some(context.id));
        }
        if enabled {
            let elapsed_ms = duration_millis(elapsed);
            im.counters.inc(Counter::SseStreamsAborted);
            im.buckets.duration_sse.record(elapsed_ms);
            im.counters.inc(Counter::RequestsFailed);
            im.counters.add(Counter::RequestsDurationMs, elapsed_ms);
        }
        im.decrement_in_flight();
        self.decrement_global_in_flight();
        if let Some(context) = ctx {
            let delta = UsageDelta {
                complete_in_flight: true,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
        }
    }

    // -----------------------------------------------------------------------
    // 隧道埋点
    // -----------------------------------------------------------------------

    /// 一条隧道认证成功并打开：`tunnel.opens+1`（令牌错误/TLS 失败的连接不得调用）。
    pub fn tunnel_opened(&self, instance: Uuid) {
        if !self.is_enabled() {
            return;
        }
        self.instance(instance).counters.inc(Counter::TunnelOpens);
    }

    /// 一条已打开的隧道关闭：`tunnel.closes+1`（`tunnel.active = opens - closes`）。
    ///
    /// 禁用期间仍执行结构性回收：对禁用前已计入 `tunnel.opens` 且尚未关闭的隧道（`closes < opens`）
    /// 递增 `tunnel.closes`，使重新启用后的 `tunnel.active` 归零；不为禁用期间从未计入 opens 的连接
    /// 或重复 close 增加 closes（`tunnel.closes` 是禁用期唯一可能增长的 totals 计数，属结构性例外）。
    pub fn tunnel_closed(&self, instance: Uuid) {
        if self.is_enabled() {
            self.instance(instance).counters.inc(Counter::TunnelCloses);
            return;
        }
        if let Some(im) = self.existing_instance(instance) {
            let opens = im.counters.get(Counter::TunnelOpens);
            im.counters.increment_below(Counter::TunnelCloses, opens);
        }
    }

    /// 出站业务帧/心跳帧：`tunnel.packetsOut+1`、按类型计数 +1、`tunnel.payloadOut += payload_len`、
    /// 心跳帧另计 `tunnel.heartbeatsOut`（HEARTBEAT 的 payload 为 0）。
    pub fn tunnel_frame_out(&self, instance: Uuid, typ: FrameKind, payload_len: u64) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.inc(Counter::TunnelPacketsOut);
        im.counters.add(Counter::TunnelPayloadOut, payload_len);
        im.tunnel_packets_out[typ.index()].fetch_add(1, Ordering::Relaxed);
        if typ == FrameKind::Heartbeat {
            im.counters.inc(Counter::TunnelHeartbeatsOut);
        }
    }

    /// 入站业务帧/心跳帧：`tunnel.packetsIn+1`、按类型计数 +1、`tunnel.payloadIn += payload_len`、
    /// 心跳帧另计 `tunnel.heartbeatsIn`。
    pub fn tunnel_frame_in(&self, instance: Uuid, typ: FrameKind, payload_len: u64) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.inc(Counter::TunnelPacketsIn);
        im.counters.add(Counter::TunnelPayloadIn, payload_len);
        im.tunnel_packets_in[typ.index()].fetch_add(1, Ordering::Relaxed);
        if typ == FrameKind::Heartbeat {
            im.counters.inc(Counter::TunnelHeartbeatsIn);
        }
    }

    /// 隧道底层（zstd 压缩后）TLS 实际写出字节：`tunnel.bytesOut += bytes`。
    pub fn tunnel_wire_out(&self, instance: Uuid, bytes: u64) {
        if !self.is_enabled() {
            return;
        }
        self.instance(instance)
            .counters
            .add(Counter::TunnelBytesOut, bytes);
    }

    /// 隧道底层（zstd 压缩后）TLS 实际读入字节：`tunnel.bytesIn += bytes`。
    pub fn tunnel_wire_in(&self, instance: Uuid, bytes: u64) {
        if !self.is_enabled() {
            return;
        }
        self.instance(instance)
            .counters
            .add(Counter::TunnelBytesIn, bytes);
    }

    // -----------------------------------------------------------------------
    // 目标侧埋点
    // -----------------------------------------------------------------------

    /// 代理向目标派发请求（隧道客户端发出 `REQUEST` 帧）：`target.requests+1`、
    /// `target.requestBytes += request_bytes`、`target.inFlight+1` 并更新峰值。
    pub fn target_dispatched(&self, instance: Uuid, request_bytes: u64) {
        if !self.is_enabled() {
            return;
        }
        let im = self.instance(instance);
        im.counters.inc(Counter::TargetRequests);
        im.counters.add(Counter::TargetRequestBytes, request_bytes);
        im.increment_target_in_flight();
        let global_in_flight = self
            .inner
            .global_target_in_flight
            .fetch_add(1, Ordering::AcqRel)
            + 1;
        if global_in_flight > 0 {
            self.inner
                .global_target_in_flight_peak
                .fetch_max(global_in_flight as u64, Ordering::Relaxed);
        }
    }

    /// 目标侧请求结果（令牌版本，推荐）：按 [`TargetOutcome`] 更新目标状态类、响应字节/SSE 计数、
    /// 耗时桶、失败与目标错误，并 `target.inFlight-1`。`Failed`/`Aborted` 时除全局
    /// `errors` / `errorsByCategory["target"]`、`target.failures` 外，还按该令牌给 per-IP/per-path
    /// `errors +1`（跨周期按键重新插入行），并登记带请求序号的待抵扣额度供随后
    /// [`Metrics::request_failed_ctx`]（category="target"）或 [`Metrics::sse_aborted_ctx`] 消费/清理，
    /// 避免重复错误。`Completed`/`SseCompleted`/`Cancelled` 不记错误。禁用期间仅做结构性 target
    /// in-flight 回收（不记任何计数/错误/额度）；未 tracked 令牌为 no-op。
    pub fn target_outcome_ctx(&self, ctx: &RequestCtx, outcome: &TargetOutcome) {
        if !ctx.is_tracked() {
            return;
        }
        let im = self.instance(ctx.instance);
        self.finish_target_outcome(&im, Some(ctx), outcome);
    }

    /// 目标侧请求结果（旧兼容签名）：`Failed`/`Aborted` 的 per-IP/per-path 归属读取 active 栈顶的
    /// LIFO 近似；仅适合单请求顺序调用，多并发必须使用 [`Metrics::target_outcome_ctx`]。禁用时仍
    /// 对已有实例做 target in-flight 结构性回收。
    pub fn target_outcome(&self, instance: Uuid, outcome: &TargetOutcome) {
        if let Some(im) = self.legacy_instance(instance) {
            let ctx = if self.is_enabled() {
                im.peek_active_legacy()
            } else {
                None
            };
            self.finish_target_outcome(&im, ctx.as_ref(), outcome);
        }
    }

    fn finish_target_outcome(
        &self,
        im: &InstanceMetrics,
        ctx: Option<&RequestCtx>,
        outcome: &TargetOutcome,
    ) {
        let enabled = self.is_enabled();
        if enabled {
            im.record_target_status(outcome.status);
            match outcome.kind {
                TargetOutcomeKind::Completed => {
                    im.counters
                        .add(Counter::TargetResponseBytes, outcome.response_bytes);
                    im.buckets
                        .size_target_response
                        .record(outcome.response_bytes);
                    im.buckets.latency_target.record(outcome.duration_ms);
                }
                TargetOutcomeKind::SseCompleted => {
                    im.counters
                        .add(Counter::TargetResponseBytes, outcome.response_bytes);
                    im.buckets
                        .size_target_response
                        .record(outcome.response_bytes);
                    im.buckets.duration_target_sse.record(outcome.duration_ms);
                    im.counters
                        .add(Counter::TargetSseEvents, outcome.sse_events);
                    im.counters.add(Counter::TargetSseBytes, outcome.sse_bytes);
                }
                TargetOutcomeKind::Failed => {
                    im.counters.inc(Counter::TargetFailures);
                    im.buckets.latency_target.record(outcome.duration_ms);
                    im.record_error("target");
                    self.credit_target_failure(im, ctx);
                }
                TargetOutcomeKind::Aborted => {
                    im.counters.inc(Counter::TargetFailures);
                    im.counters
                        .add(Counter::TargetSseEvents, outcome.sse_events);
                    im.counters.add(Counter::TargetSseBytes, outcome.sse_bytes);
                    if outcome.sse_events > 0 || outcome.sse_bytes > 0 {
                        im.buckets.duration_target_sse.record(outcome.duration_ms);
                    } else {
                        im.buckets.latency_target.record(outcome.duration_ms);
                    }
                    im.record_error("target");
                    self.credit_target_failure(im, ctx);
                }
                TargetOutcomeKind::Cancelled => {
                    if outcome.sse_events > 0 || outcome.sse_bytes > 0 {
                        im.buckets.duration_target_sse.record(outcome.duration_ms);
                    } else {
                        im.buckets.latency_target.record(outcome.duration_ms);
                    }
                }
            }
        }
        im.decrement_target_in_flight();
        self.decrement_global_target_in_flight();
    }

    /// target 失败/中止已计入全局 errors 后的 per-IP/path 归属与待抵扣额度登记。
    fn credit_target_failure(&self, im: &InstanceMetrics, ctx: Option<&RequestCtx>) {
        let tracked_ctx = ctx.filter(|context| context.is_tracked());
        let mut per_ip_path_counted = false;
        if let Some(context) = tracked_ctx {
            let delta = UsageDelta {
                errors: 1,
                ..UsageDelta::default()
            };
            let mut period = lock_mutex(&im.period);
            apply_ip_delta(&mut period, &context.ip_key, delta);
            apply_path_delta(&mut period, &context.path_key, delta);
            per_ip_path_counted = true;
        }
        im.push_target_error_credit(TargetErrorCredit {
            request_id: tracked_ctx.map(|context| context.id),
            per_ip_path_counted,
        });
    }

    /// 通用错误累计：`errors+1`、`errorsByCategory[category]+1`。`instance=None` 记入系统伪实例（只计入
    /// 全局快照，不出现在 `instances[]`/每实例快照中）。禁用时忽略。
    pub fn error(&self, instance: Option<Uuid>, category: &str) {
        if !self.is_enabled() {
            return;
        }
        match instance {
            Some(id) => self.instance(id).record_error(category),
            None => self.inner.system.record_error(category),
        }
    }

    // -----------------------------------------------------------------------
    // 采样与快照
    // -----------------------------------------------------------------------

    /// 1 秒采样（由 `MetricsService` 的 sampler 任务每 1 秒调用）：对每个实例与全局速率源求累计值
    /// 相对上次采样的差，写入 60 槽环形窗口；禁用时直接返回。
    pub fn sample(&self) {
        if !self.is_enabled() {
            return;
        }
        let instances: Vec<Arc<InstanceMetrics>> = read_lock(&self.inner.instances)
            .values()
            .map(Arc::clone)
            .collect();
        let mut global = [0u64; RATE_SOURCE_COUNT];
        for im in &instances {
            im.sample_rate();
            let values = im.rate_values();
            for (sum, value) in global.iter_mut().zip(values) {
                *sum = sum.saturating_add(value);
            }
        }
        self.inner.system.sample_rate();
        let system_values = self.inner.system.rate_values();
        for (sum, value) in global.iter_mut().zip(system_values) {
            *sum = sum.saturating_add(value);
        }
        lock_mutex(&self.inner.global_rate).sample(global);
    }

    /// 构建完整快照集合（全局 + 每实例 + 可选系统级），并重置本周期峰值/增量基线/周期 IP/路径表。
    ///
    /// - `ts`：本周期 epoch 秒；`interval_seconds`：当前汇总周期；
    /// - `aux`：趋势（历史库查询结果）、进程与存储指标（由 `MetricsService` 提供；单测可用默认值）；
    /// - 返回的 [`SnapshotSet::global`] 为全局快照（`instances[]` 含全部已登记实例），
    ///   [`SnapshotSet::per_instance`] 为每实例快照；
    /// - `gaugePeaks` 在本调用时读取并清零（即“读取快照不清零、由汇总周期重置”）；
    /// - `ips/paths` 本周期无数据时沿用最近一次非空周期并置 `*FromPreviousPeriod=true`；
    /// - 全局 `tunnel.compressionLevel` 取创建顺序最新的已登记实例（无实例为 12）。
    pub fn build_snapshots(
        &self,
        ts: i64,
        interval_seconds: u32,
        aux: &SnapshotAux,
    ) -> SnapshotSet {
        let info_map: HashMap<Uuid, InstanceInfo> = read_lock(&self.inner.info).clone();
        let metrics_map: HashMap<Uuid, Arc<InstanceMetrics>> = read_lock(&self.inner.instances)
            .iter()
            .map(|(id, im)| (*id, Arc::clone(im)))
            .collect();
        let order = lock_mutex(&self.inner.order).clone();
        let mut ids: Vec<Uuid> = Vec::new();
        for id in &order {
            if (info_map.contains_key(id) || metrics_map.contains_key(id)) && !ids.contains(id) {
                ids.push(*id);
            }
        }
        let mut remaining: Vec<Uuid> = info_map
            .keys()
            .chain(metrics_map.keys())
            .filter(|id| !ids.contains(id))
            .copied()
            .collect();
        remaining.sort_by_key(|id| id.to_string());
        remaining.dedup();
        ids.extend(remaining);

        let store_top_ips = self.inner.store_top_ips.load(Ordering::Relaxed) as usize;
        let store_top_paths = self.inner.store_top_paths.load(Ordering::Relaxed) as usize;

        let mut per_instance: BTreeMap<Uuid, Snapshot> = BTreeMap::new();
        let mut summaries: Vec<InstanceSnapshot> = Vec::new();
        let mut merged_ips = RawIps::default();
        let mut merged_paths = RawPaths::default();
        let mut any_ips = false;
        let mut any_paths = false;
        let empty_metrics = InstanceMetrics::new();

        for id in &ids {
            let info = info_map.get(id);
            let im_ref: &InstanceMetrics = match metrics_map.get(id) {
                Some(im) => im.as_ref(),
                None => &empty_metrics,
            };
            let trends = aux.trends_by_instance.get(id);
            let built = build_one(
                im_ref,
                Some(*id),
                info,
                trends,
                ts,
                interval_seconds,
                aux,
                store_top_ips,
                store_top_paths,
                true,
            );
            if let Some(summary) = built.0.instances.first() {
                summaries.push(summary.clone());
            }
            if let Some(raw) = built.1 {
                merged_ips.merge_from(&raw);
                any_ips = true;
            }
            if let Some(raw) = built.2 {
                merged_paths.merge_from(&raw);
                any_paths = true;
            }
            per_instance.insert(*id, built.0);
        }

        let system_active = self.inner.system.has_activity();
        let system_built = build_one(
            &self.inner.system,
            None,
            None,
            None,
            ts,
            interval_seconds,
            aux,
            store_top_ips,
            store_top_paths,
            false,
        );
        let system_snapshot = if system_active {
            Some(system_built.0.clone())
        } else {
            None
        };
        if let Some(raw) = system_built.1 {
            merged_ips.merge_from(&raw);
            any_ips = true;
        }
        if let Some(raw) = system_built.2 {
            merged_paths.merge_from(&raw);
            any_paths = true;
        }

        let (global_ips, global_ips_previous) = if any_ips {
            *lock_mutex(&self.inner.previous_global_ips) = Some(merged_ips.clone());
            (finalize_ips(&merged_ips, store_top_ips), false)
        } else {
            let previous = lock_mutex(&self.inner.previous_global_ips).clone();
            match previous {
                Some(raw) => (finalize_ips(&raw, store_top_ips), true),
                None => (Vec::new(), false),
            }
        };
        let (global_paths, global_paths_previous) = if any_paths {
            *lock_mutex(&self.inner.previous_global_paths) = Some(merged_paths.clone());
            (finalize_paths(&merged_paths, store_top_paths), false)
        } else {
            let previous = lock_mutex(&self.inner.previous_global_paths).clone();
            match previous {
                Some(raw) => (finalize_paths(&raw, store_top_paths), true),
                None => (Vec::new(), false),
            }
        };

        let all_snapshots: Vec<&Snapshot> = per_instance
            .values()
            .chain(system_snapshot.iter())
            .collect();

        let mut totals = zero_map(&TOTALS_KEYS);
        let mut deltas = zero_map(&DELTA_KEYS);
        let mut methods = zero_map(&METHOD_KEYS);
        let mut status_classes = zero_map(&STATUS_CLASS_KEYS);
        let mut buckets = zero_buckets_map();
        let mut errors_by_category = zero_errors_map();
        let mut tunnel_out: BTreeMap<String, i64> = FrameKind::ALL
            .iter()
            .map(|kind| (kind.as_str().to_owned(), 0))
            .collect();
        let mut tunnel_in: BTreeMap<String, i64> = FrameKind::ALL
            .iter()
            .map(|kind| (kind.as_str().to_owned(), 0))
            .collect();
        let mut gauges = zero_gauges_map();
        let mut gauge_peaks = MetricMap::new();
        gauge_peaks.insert(
            "requests.inFlight".to_owned(),
            self.inner.global_in_flight_peak.swap(0, Ordering::AcqRel) as i64,
        );
        gauge_peaks.insert(
            "target.inFlight".to_owned(),
            self.inner
                .global_target_in_flight_peak
                .swap(0, Ordering::AcqRel) as i64,
        );

        for snapshot in &all_snapshots {
            add_map(&mut totals, &snapshot.totals);
            add_map(&mut deltas, &snapshot.deltas);
            add_map(&mut methods, &snapshot.methods);
            add_map(&mut status_classes, &snapshot.status_classes);
            add_map(&mut buckets, &snapshot.buckets);
            add_map(&mut errors_by_category, &snapshot.errors_by_category);
            for (key, value) in &snapshot.tunnel.packets_out_by_type {
                if let Some(slot) = tunnel_out.get_mut(key) {
                    *slot += *value;
                }
            }
            for (key, value) in &snapshot.tunnel.packets_in_by_type {
                if let Some(slot) = tunnel_in.get_mut(key) {
                    *slot += *value;
                }
            }
            for key in [
                "requests.inFlight",
                "target.inFlight",
                "tunnel.active",
                "connectedClients",
            ] {
                if let (Some(sum), Some(value)) = (gauges.get_mut(key), snapshot.gauges.get(key)) {
                    *sum += *value;
                }
            }
            for key in [
                "latency.server.maxMs",
                "latency.target.maxMs",
                "duration.targetSse.maxMs",
                "duration.sse.maxMs",
            ] {
                if let (Some(max), Some(value)) = (gauges.get_mut(key), snapshot.gauges.get(key)) {
                    *max = (*max).max(*value);
                }
            }
        }
        // 未登记/零实例时 connectedClients 仍应反映所有已登记实例的实时连接数。
        if let Some(slot) = gauges.get_mut("connectedClients") {
            *slot = info_map
                .values()
                .map(|info| info.connected_clients as i64)
                .sum();
        }

        let newest_compression = order
            .last()
            .and_then(|id| info_map.get(id))
            .map(|info| info.compression_level)
            .unwrap_or(DEFAULT_COMPRESSION_LEVEL);
        let global_tunnel = TunnelSnapshot {
            packets_out_by_type: tunnel_out,
            packets_in_by_type: tunnel_in,
            compression_level: newest_compression,
            window: compression_window(newest_compression).to_owned(),
        };

        let global_rate = lock_mutex(&self.inner.global_rate);
        let rates = global_rate.rates_map();
        let request_series = global_rate.series(0);
        let sse_series = global_rate.series(3);
        drop(global_rate);

        let global = Snapshot {
            enabled: true,
            ts,
            role: "server".to_owned(),
            interval_seconds,
            uptime_seconds: aux.process.uptime_seconds,
            totals,
            deltas,
            rates,
            trends: format_trends(Some(&aux.trends_global)),
            request_series,
            sse_series,
            gauges,
            gauge_peaks,
            methods,
            status_classes,
            errors_by_category,
            buckets,
            tunnel: global_tunnel,
            ips: global_ips,
            ips_from_previous_period: global_ips_previous,
            paths: global_paths,
            paths_from_previous_period: global_paths_previous,
            instances: summaries,
            process: aux.process.clone(),
            storage: aux.storage.clone(),
        };

        SnapshotSet {
            enabled: true,
            ts,
            interval_seconds,
            global,
            per_instance,
            system: system_snapshot,
        }
    }
}

fn duration_millis(elapsed: Duration) -> u64 {
    elapsed.as_millis().min(u128::from(u64::MAX)) as u64
}

fn zero_map(keys: &[&str]) -> MetricMap {
    keys.iter().map(|key| ((*key).to_owned(), 0)).collect()
}

fn zero_buckets_map() -> MetricMap {
    let mut map = MetricMap::new();
    for prefix in LATENCY_BUCKET_PREFIXES {
        for label in LATENCY_BUCKET_LABELS {
            map.insert(format!("{prefix}.{label}"), 0);
        }
        map.insert(format!("{prefix}.total"), 0);
    }
    for prefix in SIZE_BUCKET_PREFIXES {
        for label in SIZE_BUCKET_LABELS {
            map.insert(format!("{prefix}.{label}"), 0);
        }
        map.insert(format!("{prefix}.total"), 0);
    }
    map
}

fn zero_errors_map() -> MetricMap {
    ERROR_CATEGORIES
        .iter()
        .map(|category| ((*category).to_owned(), 0))
        .collect()
}

fn zero_gauges_map() -> MetricMap {
    [
        "requests.inFlight",
        "target.inFlight",
        "tunnel.active",
        "connectedClients",
        "latency.server.maxMs",
        "latency.target.maxMs",
        "duration.targetSse.maxMs",
        "duration.sse.maxMs",
    ]
    .into_iter()
    .map(|key| (key.to_owned(), 0))
    .collect()
}

fn add_map(target: &mut MetricMap, source: &MetricMap) {
    for (key, value) in source {
        *target.entry(key.clone()).or_insert(0) += *value;
    }
}

fn format_trends(trends: Option<&MetricMap>) -> MetricMap {
    let mut map = MetricMap::new();
    for metric in TREND_METRICS {
        for (label, _) in TREND_WINDOWS {
            let key = format!("{metric}@{label}");
            let value = trends
                .and_then(|values| values.get(&key))
                .copied()
                .unwrap_or(0);
            map.insert(key, value);
        }
    }
    map
}

/// 构建单个实例（或系统伪实例）的快照；返回快照、本周期取出的原始 IP 表与原始路径表（供全局合并）。
// 内部函数一次接收构建上下文；拆成参数结构体反而会让调用点更冗长，故仅在此处局部放行。
#[allow(clippy::too_many_arguments)]
fn build_one(
    im: &InstanceMetrics,
    instance_id: Option<Uuid>,
    info: Option<&InstanceInfo>,
    trends: Option<&MetricMap>,
    ts: i64,
    interval_seconds: u32,
    aux: &SnapshotAux,
    store_top_ips: usize,
    store_top_paths: usize,
    include_summary: bool,
) -> (Snapshot, Option<RawIps>, Option<RawPaths>) {
    let mut totals = zero_map(&TOTALS_KEYS);
    for (index, key) in COUNTER_TOTAL_KEYS.iter().enumerate() {
        totals.insert((*key).to_owned(), im.counters.get_index(index) as i64);
    }
    totals.insert(
        "latency.server.count".to_owned(),
        im.buckets.latency_server.total_count() as i64,
    );
    totals.insert(
        "latency.server.sumMs".to_owned(),
        im.buckets.latency_server.sum() as i64,
    );
    totals.insert(
        "latency.target.count".to_owned(),
        im.buckets.latency_target.total_count() as i64,
    );
    totals.insert(
        "latency.target.sumMs".to_owned(),
        im.buckets.latency_target.sum() as i64,
    );
    totals.insert(
        "duration.targetSse.count".to_owned(),
        im.buckets.duration_target_sse.total_count() as i64,
    );
    totals.insert(
        "duration.targetSse.sumMs".to_owned(),
        im.buckets.duration_target_sse.sum() as i64,
    );
    totals.insert(
        "duration.sse.count".to_owned(),
        im.buckets.duration_sse.total_count() as i64,
    );
    totals.insert(
        "duration.sse.sumMs".to_owned(),
        im.buckets.duration_sse.sum() as i64,
    );

    let delta_values = im.take_deltas();
    let mut deltas = MetricMap::new();
    for (key, value) in DELTA_KEYS.iter().zip(delta_values) {
        deltas.insert((*key).to_owned(), value as i64);
    }

    let (rates, request_series, sse_series) = {
        let rate = lock_mutex(&im.rate);
        (rate.rates_map(), rate.series(0), rate.series(3))
    };

    let in_flight = im.in_flight.load(Ordering::Relaxed).max(0);
    let target_in_flight = im.target_in_flight.load(Ordering::Relaxed).max(0);
    let opens = im.counters.get(Counter::TunnelOpens);
    let closes = im.counters.get(Counter::TunnelCloses);
    let tunnel_active = opens.saturating_sub(closes);
    let connected_clients = info.map_or(0, |value| value.connected_clients);
    let mut gauges = MetricMap::new();
    gauges.insert("requests.inFlight".to_owned(), in_flight);
    gauges.insert("target.inFlight".to_owned(), target_in_flight);
    gauges.insert("tunnel.active".to_owned(), tunnel_active as i64);
    gauges.insert("connectedClients".to_owned(), connected_clients as i64);
    gauges.insert(
        "latency.server.maxMs".to_owned(),
        im.buckets.latency_server.max() as i64,
    );
    gauges.insert(
        "latency.target.maxMs".to_owned(),
        im.buckets.latency_target.max() as i64,
    );
    gauges.insert(
        "duration.targetSse.maxMs".to_owned(),
        im.buckets.duration_target_sse.max() as i64,
    );
    gauges.insert(
        "duration.sse.maxMs".to_owned(),
        im.buckets.duration_sse.max() as i64,
    );

    let mut gauge_peaks = MetricMap::new();
    gauge_peaks.insert(
        "requests.inFlight".to_owned(),
        im.in_flight_peak.swap(0, Ordering::AcqRel) as i64,
    );
    gauge_peaks.insert(
        "target.inFlight".to_owned(),
        im.target_in_flight_peak.swap(0, Ordering::AcqRel) as i64,
    );

    let methods: MetricMap = METHOD_KEYS
        .iter()
        .enumerate()
        .map(|(index, key)| {
            (
                (*key).to_owned(),
                im.methods[index].load(Ordering::Relaxed) as i64,
            )
        })
        .collect();
    let downstream_classes = class_counts(&im.status);
    let target_classes = class_counts(&im.target_status);
    let mut status_classes = MetricMap::new();
    for (index, key) in STATUS_CLASS_KEYS.iter().take(5).enumerate() {
        status_classes.insert((*key).to_owned(), downstream_classes[index] as i64);
    }
    for (index, key) in STATUS_CLASS_KEYS.iter().skip(5).enumerate() {
        status_classes.insert((*key).to_owned(), target_classes[index] as i64);
    }
    let errors_by_category: MetricMap = lock_mutex(&im.errors_by_category)
        .iter()
        .map(|(category, count)| (category.clone(), *count as i64))
        .collect();
    let mut buckets = MetricMap::new();
    im.buckets.write_to(&mut buckets);

    let packets_out_by_type: BTreeMap<String, i64> = FrameKind::ALL
        .iter()
        .map(|kind| {
            (
                kind.as_str().to_owned(),
                im.tunnel_packets_out[kind.index()].load(Ordering::Relaxed) as i64,
            )
        })
        .collect();
    let packets_in_by_type: BTreeMap<String, i64> = FrameKind::ALL
        .iter()
        .map(|kind| {
            (
                kind.as_str().to_owned(),
                im.tunnel_packets_in[kind.index()].load(Ordering::Relaxed) as i64,
            )
        })
        .collect();
    let compression_level = info.map_or(DEFAULT_COMPRESSION_LEVEL, |value| value.compression_level);

    // 取出本周期 IP / 路径原始表；空则沿用它上一次非空周期。
    let (taken_ips, taken_paths) = {
        let mut period = lock_mutex(&im.period);
        (
            std::mem::take(&mut period.ips),
            std::mem::take(&mut period.paths),
        )
    };
    let (ips, ips_previous, raw_ips) = if !taken_ips.is_empty() {
        let rows = finalize_ips(&taken_ips, store_top_ips);
        *lock_mutex(&im.previous_ips) = Some(taken_ips.clone());
        (rows, false, Some(taken_ips))
    } else {
        match lock_mutex(&im.previous_ips).clone() {
            Some(previous) => (finalize_ips(&previous, store_top_ips), true, None),
            None => (Vec::new(), false, None),
        }
    };
    let (paths, paths_previous, raw_paths) = if !taken_paths.is_empty() {
        let rows = finalize_paths(&taken_paths, store_top_paths);
        *lock_mutex(&im.previous_paths) = Some(taken_paths.clone());
        (rows, false, Some(taken_paths))
    } else {
        match lock_mutex(&im.previous_paths).clone() {
            Some(previous) => (finalize_paths(&previous, store_top_paths), true, None),
            None => (Vec::new(), false, None),
        }
    };

    let instances = if include_summary {
        match instance_id {
            Some(id) => {
                let summary_info = info.cloned().unwrap_or_default();
                let mut summary_totals = MetricMap::new();
                for key in [
                    "http.requests",
                    "requests.completed",
                    "requests.failed",
                    "http.responseBytes",
                    "target.requests",
                    "tunnel.active",
                    "errors",
                ] {
                    let value = if key == "tunnel.active" {
                        tunnel_active as i64
                    } else {
                        totals.get(key).copied().unwrap_or(0)
                    };
                    summary_totals.insert(key.to_owned(), value);
                }
                vec![InstanceSnapshot {
                    id,
                    name: summary_info.name,
                    state: summary_info.state,
                    connected_clients: summary_info.connected_clients,
                    totals: summary_totals,
                    compression_level,
                    window: compression_window(compression_level).to_owned(),
                }]
            }
            None => Vec::new(),
        }
    } else {
        Vec::new()
    };

    let snapshot = Snapshot {
        enabled: true,
        ts,
        role: "server".to_owned(),
        interval_seconds,
        uptime_seconds: aux.process.uptime_seconds,
        totals,
        deltas,
        rates,
        trends: format_trends(trends),
        request_series,
        sse_series,
        gauges,
        gauge_peaks,
        methods,
        status_classes,
        errors_by_category,
        buckets,
        tunnel: TunnelSnapshot {
            packets_out_by_type,
            packets_in_by_type,
            compression_level,
            window: compression_window(compression_level).to_owned(),
        },
        ips,
        ips_from_previous_period: ips_previous,
        paths,
        paths_from_previous_period: paths_previous,
        instances,
        process: aux.process.clone(),
        storage: aux.storage.clone(),
    };
    (snapshot, raw_ips, raw_paths)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_path_and_method_follow_contract_examples() {
        assert_eq!(normalize_path(""), "/");
        assert_eq!(normalize_path("/users/123"), "/users/#");
        assert_eq!(normalize_path("/users/456"), "/users/#");
        assert_eq!(normalize_path("/users/abc"), "/users/abc");
        assert_eq!(normalize_path("/items/42?x=1"), "/items/#");
        assert_eq!(normalize_path("/files/%E4%B8%AD/12"), "/files/%E4%B8%AD/#");
        assert_eq!(normalize_path("/a/b\u{0001}c"), "/a/b?c");
        let long = format!("/{}", "x".repeat(300));
        assert_eq!(normalize_path(&long).chars().count(), 128);
        for method in [
            "GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT",
        ] {
            assert_eq!(normalize_method(method), method);
        }
        assert_eq!(normalize_method("BREW"), "OTHER");
        assert_eq!(normalize_method("get"), "OTHER");
    }

    #[test]
    fn bucket_thresholds_are_inclusive_and_overflow_goes_to_last_label() {
        let latency = BucketCounter::new(BucketKind::Latency);
        latency.record(10);
        assert_eq!(latency.total_count(), 1);
        assert_eq!(latency.bucket_index(0), 0);
        assert_eq!(latency.bucket_index(10), 0);
        assert_eq!(latency.bucket_index(11), 1);
        assert_eq!(latency.bucket_index(5000), 5);
        assert_eq!(latency.bucket_index(5001), 6);
        assert_eq!(latency.total_count(), 1);
        let size = BucketCounter::new(BucketKind::Size);
        assert_eq!(size.bucket_index(1024), 0);
        assert_eq!(size.bucket_index(1025), 1);
        assert_eq!(size.bucket_index(1048576), 3);
        assert_eq!(size.bucket_index(1048577), 4);
        size.record(1024);
        size.record(2048);
        assert_eq!(size.total_count(), 2);
        assert_eq!(size.sum(), 3072);
        assert_eq!(size.max(), 2048);
        let mut map = MetricMap::new();
        size.write_to("size.request", &mut map);
        assert_eq!(map["size.request.1KB"], 1);
        assert_eq!(map["size.request.10KB"], 1);
        assert_eq!(map["size.request.total"], 2);
        assert_eq!(map["size.request.>1MB"], 0);
    }

    #[test]
    fn rate_window_averages_over_filled_slots_and_keeps_order_old_to_new() {
        let mut window = RateWindowState::new();
        let mut current = [0u64; RATE_SOURCE_COUNT];
        assert_eq!(window.rate(0, 1), 0.0);
        assert!(window.series(0).is_empty());
        current[0] = 5;
        window.sample(current);
        assert_eq!(window.rate(0, 1), 5.0);
        assert_eq!(window.rate(0, 10), 5.0, "only filled slots count");
        current[0] = 8;
        window.sample(current);
        assert_eq!(window.rate(0, 1), 3.0);
        assert_eq!(window.rate(0, 10), 4.0);
        assert_eq!(window.series(0), vec![5, 3]);
        for _ in 0..70 {
            current[0] += 1;
            window.sample(current);
        }
        assert_eq!(window.filled, RATE_SLOTS);
        let series = window.series(0);
        assert_eq!(series.len(), RATE_SLOTS);
        assert!(series.iter().all(|value| *value == 1));
        // 9 个速率源 × 3 个窗口 = 27 个键。
        assert_eq!(window.rates_map().len(), 27);
    }

    #[test]
    fn compression_window_mapping_matches_contract() {
        assert_eq!(compression_window(1), "512KB");
        assert_eq!(compression_window(12), "512KB");
        assert_eq!(compression_window(13), "1MB");
        assert_eq!(compression_window(15), "1MB");
        assert_eq!(compression_window(16), "2MB");
        assert_eq!(compression_window(18), "2MB");
        assert_eq!(compression_window(19), "4MB");
        assert_eq!(compression_window(22), "4MB");
    }

    #[test]
    fn frame_kind_names_roundtrip() {
        assert_eq!(FrameKind::ALL.len(), 9);
        for kind in FrameKind::ALL {
            assert_eq!(FrameKind::from_name(kind.as_str()), Some(kind));
        }
        assert_eq!(FrameKind::from_name("UNKNOWN"), None);
        assert!(ERROR_CATEGORIES.contains(&"target"));
        assert!(ERROR_CATEGORIES.contains(&"server.fatal"));
        assert_eq!(TOTALS_KEYS.len(), 37);
        assert_eq!(DELTA_KEYS.len(), 16);
    }
}
