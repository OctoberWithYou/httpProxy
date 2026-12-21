/**
 * 指标页的纯展示模型：趋势指标元数据、分桶/延迟/错误分类定义与格式化辅助。
 * 所有数值来自 `GET /api/metrics/snapshot` 或 `GET /api/metrics/history`，不包含任何演示数据。
 */

import { formatBytes, formatInt, formatNumber, formatPercent } from "@/lib/format";
import { ApiClientError, getErrorMessage } from "@/lib/api";
import type {
  MetricsBuckets,
  MetricsHistoryResponse,
  MetricsRange,
  MetricsSnapshot,
  MetricsTrendMetric,
  MetricsTrendWindow,
} from "@/lib/types";
import { METRICS_TREND_METRICS, METRICS_TREND_WINDOWS } from "@/lib/types";

export type TrendValueKind = "count" | "bytes";

/**
 * 指标接口错误的消息格式化：`ApiClientError` 附带错误码（如 `INTERNAL_ERROR` / `NOT_FOUND`），
 * 其他异常回退为 `getErrorMessage`；用于指标页错误条，保证可读中文 + 错误码一致呈现。
 */
export function describeMetricsError(error: unknown, fallback: string): string {
  if (error instanceof ApiClientError) {
    const message = error.message || fallback;
    return `${message}（错误码：${error.code}）`;
  }
  return getErrorMessage(error, fallback);
}

// ---------------------------------------------------------------------------
// 请求键与缓存匹配（t55 F-03）
// 快照/历史缓存附带发起请求时的筛选键（实例 + 指标 + 范围）；渲染前必须与当前选择一致，
// 避免切换实例/指标/范围后，新请求挂起或失败时把旧筛选的数据当作当前筛选展示。
// ---------------------------------------------------------------------------

/** 快照请求缓存：附带请求键（instanceId 归一化；"" 表示全部实例）与成功接收时间。 */
export interface KeyedSnapshotRequest {
  key: string;
  instanceId: string;
  snapshot: MetricsSnapshot;
  receivedAt: number;
}

/** 历史请求缓存：附带请求键（instanceId + metric + range）与成功接收时间。 */
export interface KeyedHistoryRequest {
  key: string;
  instanceId: string;
  metric: MetricsTrendMetric;
  range: MetricsRange;
  response: MetricsHistoryResponse;
  receivedAt: number;
}

/** 带请求键的失败：usePolling 保留 error 直到下一次成功，键用于判断错误是否属于当前筛选。 */
export interface KeyedMetricsError {
  readonly __keyedMetricsError: true;
  key: string;
  error: unknown;
}

/** 快照请求键：仅由实例筛选决定（"" = 全部实例）。 */
export function snapshotRequestKey(instanceId: string): string {
  return `snapshot|instance=${instanceId}`;
}

/** 历史请求键：由实例筛选 + 趋势指标 + 趋势范围共同决定。 */
export function historyRequestKey(instanceId: string, metric: MetricsTrendMetric, range: MetricsRange): string {
  return `history|instance=${instanceId}|metric=${metric}|range=${range}`;
}

/** 为一次请求的失败附上请求键，供渲染前判断该错误是否属于当前筛选。 */
export function wrapMetricsRequestError(key: string, error: unknown): KeyedMetricsError {
  return { __keyedMetricsError: true, key, error };
}

export function isKeyedMetricsError(error: unknown): error is KeyedMetricsError {
  if (typeof error !== "object" || error === null) return false;
  if (!("__keyedMetricsError" in error) || error.__keyedMetricsError !== true) return false;
  return "key" in error && typeof error.key === "string";
}

/**
 * 提取属于当前请求键的错误：
 * - 带键错误：仅键完全相等才返回内部错误，旧筛选的错误丢弃（返回 null）；
 * - 无键错误：保守视为当前错误（避免静默吞掉未预期的异常）。
 */
export function extractCurrentMetricsError(error: unknown, currentKey: string): unknown | null {
  if (error === null || error === undefined) return null;
  if (isKeyedMetricsError(error)) return error.key === currentKey ? error.error : null;
  return error;
}

export interface SnapshotView {
  status: "ready" | "loading" | "error";
  /** 仅当缓存键与当前快照键一致（且可展示）时为快照；否则为 null（不展示旧筛选数据）。 */
  snapshot: MetricsSnapshot | null;
  /** 仅属于当前请求键的错误；同键刷新失败时可为旧（同筛选）数据附带的错误条。 */
  error: unknown | null;
  /** 曾收到过其他请求键的缓存数据（已被隐藏，不参与当前渲染）。 */
  hasStaleData: boolean;
}

/**
 * 依据当前快照请求键选择可渲染状态：
 * - 键一致 → ready（同键刷新失败时仍返回同筛选旧数据 + 当前错误，允许旧数据配错误提示）；
 * - 键不一致/尚无数据且存在当前键错误 → error（不暴露旧缓存）；
 * - 键不一致/尚无数据且无当前键错误 → loading（新请求挂起或尚未发起；旧筛选错误被忽略）。
 */
export function selectSnapshotView(
  currentKey: string,
  data: KeyedSnapshotRequest | null,
  pollError: unknown | null,
): SnapshotView {
  const matched = data !== null && data.key === currentKey ? data : null;
  const currentError = extractCurrentMetricsError(pollError, currentKey);
  if (matched !== null) {
    return { status: "ready", snapshot: matched.snapshot, error: currentError, hasStaleData: false };
  }
  if (currentError !== null) {
    return { status: "error", snapshot: null, error: currentError, hasStaleData: data !== null };
  }
  return { status: "loading", snapshot: null, error: null, hasStaleData: data !== null };
}

export interface HistoryView {
  status: "ready" | "loading" | "error";
  /** 仅当缓存键与当前（实例+指标+范围）一致且回包 metric/range 复核通过时为历史响应；否则 null。 */
  history: MetricsHistoryResponse | null;
  /** 仅属于当前历史请求键的错误。 */
  error: unknown | null;
  hasStaleData: boolean;
}

/**
 * 依据当前历史请求键（实例 + 指标 + 范围）选择可渲染状态：
 * - 键一致且响应自带的 metric/range 与请求一致 → ready；
 * - 键一致但回包 metric/range 不一致 → 不展示（loading，等待下一轮一致的响应）；
 * - 键不一致/尚无数据且存在当前键错误 → error（不展示旧筛选的历史数据）；
 * - 否则 loading（包括旧筛选错误尚未被新请求结果覆盖的情况，旧错误不会冒泡到当前筛选）。
 */
export function selectHistoryView(
  currentKey: string,
  data: KeyedHistoryRequest | null,
  pollError: unknown | null,
): HistoryView {
  const currentError = extractCurrentMetricsError(pollError, currentKey);
  const matched = data !== null && data.key === currentKey ? data : null;
  if (matched !== null) {
    if (matched.response.metric === matched.metric && matched.response.range === matched.range) {
      return { status: "ready", history: matched.response, error: currentError, hasStaleData: false };
    }
    return { status: "loading", history: null, error: null, hasStaleData: true };
  }
  if (currentError !== null) {
    return { status: "error", history: null, error: currentError, hasStaleData: data !== null };
  }
  return { status: "loading", history: null, error: null, hasStaleData: data !== null };
}

export interface TrendMetricMeta {
  key: MetricsTrendMetric;
  label: string;
  kind: TrendValueKind;
  description: string;
}

/** 5 个趋势指标（快照 trends 数值表与历史走势图共用）。 */
export const TREND_METRIC_META: Record<MetricsTrendMetric, TrendMetricMeta> = {
  "http.requests": { key: "http.requests", label: "请求总数", kind: "count", description: "入口 HTTP 请求累计次数" },
  "http.requestBytes": { key: "http.requestBytes", label: "请求字节", kind: "bytes", description: "入口请求体累计字节数" },
  "http.responseBytes": { key: "http.responseBytes", label: "响应字节", kind: "bytes", description: "下游响应体累计字节数" },
  "sse.events": { key: "sse.events", label: "SSE 事件数", kind: "count", description: "SSE 数据块/事件计数" },
  errors: { key: "errors", label: "错误数", kind: "count", description: "服务端错误累计数" },
};

/** 历史走势图可选指标（与 TREND_METRIC_META 一致，均受 /api/metrics/history 支持）。 */
export const TREND_CHART_METRICS: readonly MetricsTrendMetric[] = METRICS_TREND_METRICS;

export const TREND_TABLE_WINDOWS: readonly MetricsTrendWindow[] = METRICS_TREND_WINDOWS;

export const METRICS_RANGE_LABELS: Record<MetricsRange, string> = {
  "1m": "最近 1 分钟",
  "10m": "最近 10 分钟",
  "1h": "最近 1 小时",
  "24h": "最近 24 小时",
};

/** 按指标类型格式化趋势值：count → 整数；bytes → B/KB/MB/GB。 */
export function formatTrendValue(kind: TrendValueKind, value: number | null | undefined): string {
  return kind === "bytes" ? formatBytes(value) : formatInt(value);
}

/** 趋势表某个单元格的值（快照 trends 键形如 `<metric>@<window>`）。 */
export function trendCellValue(trends: Record<string, number>, metric: MetricsTrendMetric, window: MetricsTrendWindow): number {
  return trends[`${metric}@${window}`] ?? 0;
}

/** 平均值：sumMs / count；count 为 0 或数据非法时返回 null（展示为 —）。 */
export function averageMs(sumMs: number, count: number): number | null {
  if (!Number.isFinite(sumMs) || !Number.isFinite(count) || count <= 0) return null;
  return sumMs / count;
}

/** 安全比率：denominator <= 0 或非法时返回 null。 */
export function safeRatio(numerator: number, denominator: number): number | null {
  if (!Number.isFinite(numerator) || !Number.isFinite(denominator) || denominator <= 0) return null;
  return numerator / denominator;
}

/** 压缩率（wire / payload）：保留最多 3 位小数并追加 ×；无法计算时为 —。 */
export function formatCompressionRatio(ratio: number | null): string {
  if (ratio === null) return "—";
  return `${formatNumber(ratio, 3)}×`;
}

/** 压缩节省百分比：`(1 - wire/payload) × 100`；无法计算时为 —。 */
export function formatCompressionSaving(ratio: number | null): string {
  if (ratio === null) return "—";
  return formatPercent((1 - ratio) * 100, 1);
}

/** 延迟/耗时序列（前缀 + totals 计数键 + 最大值 gauge 键 + 中文名称）。 */
export interface LatencySeriesMeta {
  prefix: "latency.server" | "latency.target" | "duration.targetSse" | "duration.sse";
  label: string;
  description: string;
  countKey:
    | "latency.server.count"
    | "latency.server.sumMs"
    | "latency.target.count"
    | "latency.target.sumMs"
    | "duration.targetSse.count"
    | "duration.targetSse.sumMs"
    | "duration.sse.count"
    | "duration.sse.sumMs";
  sumKey: LatencySeriesMeta["countKey"];
  maxGaugeKey: "latency.server.maxMs" | "latency.target.maxMs" | "duration.targetSse.maxMs" | "duration.sse.maxMs";
}

export const LATENCY_SERIES: readonly LatencySeriesMeta[] = [
  {
    prefix: "latency.server",
    label: "服务端处理耗时",
    description: "入口请求从接收到响应完成的处理耗时",
    countKey: "latency.server.count",
    sumKey: "latency.server.sumMs",
    maxGaugeKey: "latency.server.maxMs",
  },
  {
    prefix: "latency.target",
    label: "目标请求耗时",
    description: "经隧道到目标服务并收到响应的耗时",
    countKey: "latency.target.count",
    sumKey: "latency.target.sumMs",
    maxGaugeKey: "latency.target.maxMs",
  },
  {
    prefix: "duration.targetSse",
    label: "目标 SSE 耗时",
    description: "目标 SSE 流从开始到结束的耗时",
    countKey: "duration.targetSse.count",
    sumKey: "duration.targetSse.sumMs",
    maxGaugeKey: "duration.targetSse.maxMs",
  },
  {
    prefix: "duration.sse",
    label: "下游 SSE 耗时",
    description: "下游 SSE 流从响应头到结束的耗时",
    countKey: "duration.sse.count",
    sumKey: "duration.sse.sumMs",
    maxGaugeKey: "duration.sse.maxMs",
  },
];

export const LATENCY_BUCKET_SUFFIXES = ["10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s"] as const;

/** 大小分桶序列（前缀 → 中文名称）。 */
export const SIZE_BUCKET_SERIES: readonly { prefix: "size.request" | "size.response" | "size.targetResponse"; label: string }[] = [
  { prefix: "size.request", label: "请求体大小" },
  { prefix: "size.response", label: "响应体大小" },
  { prefix: "size.targetResponse", label: "目标响应大小" },
];

export const SIZE_BUCKET_SUFFIXES = ["1KB", "10KB", "100KB", "1MB", ">1MB"] as const;

export function bucketCount(buckets: MetricsBuckets, prefix: string, suffix: string): number {
  return buckets[`${prefix}.${suffix}`] ?? 0;
}

/** 方法计数展示顺序（与契约 methods 键一致）。 */
export const METHOD_KEYS = ["GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT", "OTHER"] as const;

/** 状态类展示顺序：代理入口 1xx…5xx + 目标侧 target.1xx…target.5xx。 */
export const STATUS_CLASS_KEYS = [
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
] as const;

/** 错误分类固定优先顺序（契约/requirements R-106 的已知类别）；服务端追加的其他类别会排在后面。 */
export const ERROR_CATEGORY_ORDER = [
  "target",
  "tunnel.client",
  "tunnel.receive",
  "tunnel.send",
  "tunnel.heartbeat",
  "tunnel.connection",
  "handle.error",
  "dispatch",
  "server.fatal",
] as const;

export const ERROR_CATEGORY_LABELS: Record<string, string> = {
  target: "目标请求失败",
  "tunnel.client": "隧道客户端",
  "tunnel.receive": "隧道接收",
  "tunnel.send": "隧道发送",
  "tunnel.heartbeat": "隧道心跳",
  "tunnel.connection": "隧道连接",
  "handle.error": "请求处理异常",
  dispatch: "调度分发",
  "server.fatal": "服务端致命错误",
};

export interface ErrorCategoryRow {
  key: string;
  label: string;
  count: number;
}

/** 合并已知错误分类（缺失补 0）与服务端追加的未知分类，保持已知顺序。 */
export function buildErrorCategoryRows(errorsByCategory: Record<string, number>): ErrorCategoryRow[] {
  const known: ReadonlySet<string> = new Set<string>(ERROR_CATEGORY_ORDER);
  const rows: ErrorCategoryRow[] = ERROR_CATEGORY_ORDER.map((key) => ({
    key,
    label: ERROR_CATEGORY_LABELS[key] ?? key,
    count: errorsByCategory[key] ?? 0,
  }));
  for (const [key, count] of Object.entries(errorsByCategory)) {
    if (!known.has(key)) rows.push({ key, label: ERROR_CATEGORY_LABELS[key] ?? key, count });
  }
  return rows;
}

/** 百分比展示（CPU 等）：保留 2 位小数。 */
export function formatCpuPercent(value: number): string {
  return formatPercent(value, 2);
}
