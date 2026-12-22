/**
 * httpProxy 管理 API DTO 类型定义（v1）。
 *
 * 与 `docs/api-contract.md` v1.0 一一对应：字段名、类型、可空性与枚举取值保持一致。
 * 本文件只包含类型与契约常量，不包含任何请求逻辑；请求封装见 `api.ts`。
 */

// ---------------------------------------------------------------------------
// 通用 / 错误
// ---------------------------------------------------------------------------

/** 管理 API 已知错误码（`error.code`）。 */
export type ErrorCode =
  | "BAD_REQUEST"
  | "UNAUTHENTICATED"
  | "INVALID_CREDENTIALS"
  | "CSRF_INVALID"
  | "NOT_FOUND"
  | "METHOD_NOT_ALLOWED"
  | "PORT_CONFLICT"
  | "PORT_IN_USE"
  | "NAME_CONFLICT"
  | "INSTANCE_RUNNING"
  | "PAYLOAD_TOO_LARGE"
  | "VALIDATION_FAILED"
  | "IP_BANNED"
  | "INTERNAL_ERROR";

/** 前端本地补充的错误码（非服务端返回）。 */
export type ClientErrorCode = "NETWORK_ERROR" | "INVALID_RESPONSE" | "ABORTED";

/** 校验 / 冲突类错误中的字段级明细。 */
export interface ErrorDetail {
  field: string;
  message: string;
}

/** 错误信封中的 `error` 对象。 */
export interface ErrorBody {
  code: ErrorCode | (string & {});
  message: string;
  details?: ErrorDetail[];
}

/** 所有非 2xx 管理 API 响应的统一错误信封。 */
export interface ErrorEnvelope {
  error: ErrorBody;
}

/** 管理 API 使用的 HTTP 方法。 */
export type HttpMethod = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

/** 界面徽标 / 状态色调。 */
export type BadgeTone = "neutral" | "success" | "warning" | "danger" | "info" | "muted";

// ---------------------------------------------------------------------------
// 认证 / 会话 / 健康检查（api-contract §4.1–§4.3）
// ---------------------------------------------------------------------------

export interface User {
  username: string;
  role: string;
}

export interface LoginRequest {
  username: string;
  password: string;
}

/** `POST /api/auth/login` 成功 200。 */
export interface LoginResponse {
  user: User;
  csrfToken: string;
  expiresAt: string;
}

/** `GET /api/auth/session` 有效会话 200。 */
export interface SessionResponse {
  authenticated: true;
  user: User;
  csrfToken: string;
  expiresAt: string;
}

/** 凭据错误且未触发封禁：401 `INVALID_CREDENTIALS`。 */
export interface LoginFailedResponse extends ErrorEnvelope {
  error: ErrorBody & { code: "INVALID_CREDENTIALS" };
  /** 本次失败后的累计次数（1–4、6–9、11–14）。 */
  failedCount: number;
  /** 距离下一档封禁阈值的剩余次数。 */
  remainingAttempts: number;
}

/** 登录 429 `IP_BANNED` 响应中的封禁信息。 */
export interface BanInfo {
  ip: string;
  failedCount: number;
  permanent: boolean;
  /** 临时封禁到期时间（UTC RFC3339 毫秒）；永久封禁为 `null`。 */
  lockedUntil: string | null;
  /** 临时封禁剩余秒数；永久封禁为 `null`。 */
  retryAfterSeconds: number | null;
}

/** 触发封禁或锁定期内登录：429 `IP_BANNED`。 */
export interface LoginBannedResponse extends ErrorEnvelope {
  error: ErrorBody & { code: "IP_BANNED" };
  ban: BanInfo;
}

/** `GET /api/health`（公共）。 */
export interface HealthResponse {
  status: string;
  version: string;
}

// ---------------------------------------------------------------------------
// 实例（api-contract §4.4 / config.md §4）
// ---------------------------------------------------------------------------

export type InstanceState = "stopped" | "running" | "starting" | "stopping";
export type DesiredState = "stopped" | "running";
export type TargetScheme = "http" | "https";

export const INSTANCE_STATES: readonly InstanceState[] = ["stopped", "running", "starting", "stopping"];
export const TARGET_SCHEMES: readonly TargetScheme[] = ["http", "https"];

/** 实例运行时状态（只读）。 */
export interface InstanceStatus {
  state: InstanceState;
  /** 进入当前状态的时间（UTC RFC3339 毫秒）。 */
  since: string;
  /** 最近一次启动失败原因；无则为 `null`。 */
  lastError: string | null;
  /** 已认证在线客户端数。 */
  connectedClients: number;
}

/** 全部实例端点统一返回的 Instance 外形。 */
export interface Instance {
  id: string;
  name: string;
  proxyPort: number;
  tunnelPort: number;
  targetScheme: TargetScheme;
  targetHost: string;
  targetPort: number;
  ipWhitelist: string[];
  tunnelIpWhitelist: string[];
  compressionLevel: number;
  /** 完整明文令牌（仅登录后的管理 API 返回；前端只在内存中展示）。 */
  tunnelToken: string;
  maxRequestBodyBytes: number;
  maxConcurrentRequests: number;
  heartbeatIntervalSeconds: number;
  targetConnectTimeoutMs: number;
  targetResponseHeaderTimeoutMs: number;
  targetTlsInsecure: boolean;
  desiredState: DesiredState;
  status: InstanceStatus;
}

/** 实例 16 个可配置字段（`InstancePatch` 可提交的字段集合）。 */
export interface InstanceConfigFields {
  name: string;
  proxyPort: number;
  tunnelPort: number;
  targetScheme: TargetScheme;
  targetHost: string;
  targetPort: number;
  ipWhitelist: string[];
  tunnelIpWhitelist: string[];
  compressionLevel: number;
  tunnelToken: string;
  maxRequestBodyBytes: number;
  maxConcurrentRequests: number;
  heartbeatIntervalSeconds: number;
  targetConnectTimeoutMs: number;
  targetResponseHeaderTimeoutMs: number;
  targetTlsInsecure: boolean;
}

/** `POST /api/instances`：5 个必填字段 + 其余可选（缺省取服务端默认值；`tunnelToken` 缺省自动生成）。 */
export interface InstanceCreate
  extends Pick<InstanceConfigFields, "name" | "proxyPort" | "tunnelPort" | "targetHost" | "targetPort">,
    Partial<
      Pick<
        InstanceConfigFields,
        | "targetScheme"
        | "ipWhitelist"
        | "tunnelIpWhitelist"
        | "compressionLevel"
        | "tunnelToken"
        | "maxRequestBodyBytes"
        | "maxConcurrentRequests"
        | "heartbeatIntervalSeconds"
        | "targetConnectTimeoutMs"
        | "targetResponseHeaderTimeoutMs"
        | "targetTlsInsecure"
      >
    > {}

/** `PATCH /api/instances/{id}`：只提交需要修改的字段。 */
export type InstancePatch = Partial<InstanceConfigFields>;

/** `GET /api/instances`。 */
export interface InstanceListResponse {
  items: Instance[];
}

// ---------------------------------------------------------------------------
// 服务端配置（api-contract §4.5 / config.md §3）
// ---------------------------------------------------------------------------

export const LOG_LEVELS = ["trace", "debug", "info", "warn", "error"] as const;
export type LogLevel = (typeof LOG_LEVELS)[number];

/** 15 个可写服务端配置字段（固定顺序同契约示例）。 */
export const SERVER_CONFIG_WRITABLE_FIELDS = [
  "adminBind",
  "adminPort",
  "tlsCertFile",
  "tlsKeyFile",
  "sessionTtlSeconds",
  "logLevel",
  "logRetentionDays",
  "auditRetentionDays",
  "metricsEnabled",
  "metricsIntervalSeconds",
  "metricsRetentionDays",
  "metricsMaxIps",
  "metricsMaxPaths",
  "metricsStoreTopIps",
  "metricsStoreTopPaths",
] as const;
export type ServerConfigField = (typeof SERVER_CONFIG_WRITABLE_FIELDS)[number];

/** 重启生效的 4 个字段（`pendingRestart` 只可能包含它们）。 */
export const SERVER_CONFIG_RESTART_FIELDS = ["adminBind", "adminPort", "tlsCertFile", "tlsKeyFile"] as const;
export type ServerConfigRestartField = (typeof SERVER_CONFIG_RESTART_FIELDS)[number];

/** 只读部署 / 版本项。 */
export const SERVER_CONFIG_READONLY_FIELDS = ["dataDir", "staticDir", "metricsDbPath", "version"] as const;
export type ServerConfigReadOnlyField = (typeof SERVER_CONFIG_READONLY_FIELDS)[number];

/** `server.json` 中持久化的 15 个可写字段。 */
export interface ServerConfigValues {
  adminBind: string;
  adminPort: number;
  tlsCertFile: string | null;
  tlsKeyFile: string | null;
  sessionTtlSeconds: number;
  logLevel: LogLevel;
  logRetentionDays: number;
  auditRetentionDays: number;
  metricsEnabled: boolean;
  metricsIntervalSeconds: number;
  metricsRetentionDays: number;
  metricsMaxIps: number;
  metricsMaxPaths: number;
  metricsStoreTopIps: number;
  metricsStoreTopPaths: number;
}

/** 4 个只读部署 / 版本项。 */
export interface ServerConfigReadOnly {
  dataDir: string;
  staticDir: string;
  metricsDbPath: string;
  version: string;
}

/** 当前运行时生效值：15 个可写字段 + 4 个只读项。 */
export type ServerConfigEffective = ServerConfigValues & ServerConfigReadOnly;

export type ConfigApplyMode = "hot" | "restart";

/** 每个可写字段的生效方式（固定映射）。 */
export type ConfigApplyModeMap = Record<ServerConfigField, ConfigApplyMode>;

/** `GET /api/config` 与 `PATCH /api/config` 的 200 响应视图。 */
export interface ConfigView {
  values: ServerConfigValues;
  effective: ServerConfigEffective;
  pendingRestart: ServerConfigRestartField[];
  applyMode: ConfigApplyModeMap;
  readOnly: ServerConfigReadOnly;
}

/** `PATCH /api/config` 请求体：15 个可写字段的任意子集。 */
export type ServerConfigPatch = Partial<ServerConfigValues>;

// ---------------------------------------------------------------------------
// 封禁记录（api-contract §4.6）
// ---------------------------------------------------------------------------

export const BAN_STAGES = ["counting", "ban_1m", "ban_10m", "permanent"] as const;
export type BanStage = (typeof BAN_STAGES)[number];

export interface BanRecord {
  ip: string;
  failedCount: number;
  permanent: boolean;
  /** 封禁到期时间（UTC RFC3339 毫秒）；永久封禁或从未封禁为 `null`。 */
  bannedUntil: string | null;
  /** 按服务端当前时间计算是否处于生效封禁中。 */
  active: boolean;
  stage: BanStage;
  updatedAt: string;
}

/** `GET /api/bans`。 */
export interface BansResponse {
  records: BanRecord[];
  lastLoadedAt: string;
}

// ---------------------------------------------------------------------------
// 指标（api-contract §4.8 / requirements §6.6）
// ---------------------------------------------------------------------------

export const METRICS_RANGES = ["1m", "10m", "1h", "24h"] as const;
export type MetricsRange = (typeof METRICS_RANGES)[number];

export const METRICS_RATE_WINDOWS = ["1s", "10s", "1m"] as const;
export type MetricsRateWindow = (typeof METRICS_RATE_WINDOWS)[number];

export const METRICS_TREND_WINDOWS = ["1m", "10m", "1h", "24h"] as const;
export type MetricsTrendWindow = (typeof METRICS_TREND_WINDOWS)[number];

/** 趋势指标（快照 `trends` 与历史趋势图可选的 5 个指标）。 */
export const METRICS_TREND_METRICS = [
  "http.requests",
  "http.requestBytes",
  "http.responseBytes",
  "sse.events",
  "errors",
] as const;
export type MetricsTrendMetric = (typeof METRICS_TREND_METRICS)[number];

/** 速率源指标（快照 `rates` 的 9 个来源）。 */
export const METRICS_RATE_METRICS = [
  "http.requests",
  "http.requestBytes",
  "http.responseBytes",
  "sse.events",
  "sse.bytes",
  "tunnel.bytesOut",
  "tunnel.bytesIn",
  "target.requests",
  "errors",
] as const;
export type MetricsRateMetric = (typeof METRICS_RATE_METRICS)[number];

/** `GET /api/metrics/history` 至少支持的指标。 */
export const METRICS_HISTORY_METRICS = [
  "http.requests",
  "http.requestBytes",
  "http.responseBytes",
  "sse.events",
  "errors",
  "tunnel.bytesOut",
  "tunnel.bytesIn",
  "target.requests",
] as const;
export type MetricsHistoryMetric = (typeof METRICS_HISTORY_METRICS)[number];

export const TUNNEL_PACKET_TYPES = [
  "REQUEST",
  "RESPONSE",
  "SSE_HEAD",
  "SSE_CHUNK",
  "SSE_END",
  "HEARTBEAT",
  "ABORT",
  "TARGET_RESULT",
  "WINDOW_UPDATE",
] as const;
export type TunnelPacketType = (typeof TUNNEL_PACKET_TYPES)[number];

export type TunnelPacketCounts = Record<TunnelPacketType, number> & Record<string, number>;

/** 累计计数（totals）：契约列出的键始终存在，允许服务端追加新键。 */
export interface MetricsTotals {
  "http.requests": number;
  "http.blocked": number;
  "http.requestBytes": number;
  "http.responseBytes": number;
  "sse.events": number;
  "sse.bytes": number;
  "sse.streams.started": number;
  "sse.streams.completed": number;
  "sse.streams.aborted": number;
  "requests.completed": number;
  "requests.failed": number;
  "requests.durationMs": number;
  "tunnel.opens": number;
  "tunnel.closes": number;
  "tunnel.packetsOut": number;
  "tunnel.packetsIn": number;
  "tunnel.bytesOut": number;
  "tunnel.bytesIn": number;
  "tunnel.payloadOut": number;
  "tunnel.payloadIn": number;
  "tunnel.heartbeatsOut": number;
  "tunnel.heartbeatsIn": number;
  "target.requests": number;
  "target.requestBytes": number;
  "target.responseBytes": number;
  "target.sseEvents": number;
  "target.sseBytes": number;
  "target.failures": number;
  errors: number;
  "latency.server.count": number;
  "latency.server.sumMs": number;
  "latency.target.count": number;
  "latency.target.sumMs": number;
  "duration.targetSse.count": number;
  "duration.targetSse.sumMs": number;
  "duration.sse.count": number;
  "duration.sse.sumMs": number;
  [key: string]: number;
}

/** 相对上一汇总周期的增量。 */
export interface MetricsDeltas {
  "http.requests": number;
  "http.blocked": number;
  "http.requestBytes": number;
  "http.responseBytes": number;
  "sse.events": number;
  "sse.bytes": number;
  "requests.completed": number;
  "requests.failed": number;
  "tunnel.packetsOut": number;
  "tunnel.packetsIn": number;
  "tunnel.bytesOut": number;
  "tunnel.bytesIn": number;
  "target.requests": number;
  "target.failures": number;
  "target.responseBytes": number;
  errors: number;
  [key: string]: number;
}

/** 9 个源指标 × 3 个窗口（`<metric>@1s` / `@10s` / `@1m`）的速率（可含小数）。 */
export type MetricsRates = Record<`${MetricsRateMetric}@${MetricsRateWindow}`, number> & Record<string, number>;

/** 5 个趋势指标 × 4 个窗口（`<metric>@1m` … `@24h`）的汇总值。 */
export type MetricsTrends = Record<`${MetricsTrendMetric}@${MetricsTrendWindow}`, number> & Record<string, number>;

/** 当前瞬时值。 */
export interface MetricsGauges {
  "requests.inFlight": number;
  "target.inFlight": number;
  "tunnel.active": number;
  connectedClients: number;
  "latency.server.maxMs": number;
  "latency.target.maxMs": number;
  "duration.targetSse.maxMs": number;
  "duration.sse.maxMs": number;
  [key: string]: number;
}

/** 每汇总周期峰值（读取不清零，由汇总周期重置）。 */
export interface MetricsGaugePeaks {
  "requests.inFlight": number;
  "target.inFlight": number;
  [key: string]: number;
}

/** 按 HTTP 方法计数。 */
export interface MetricsMethods {
  GET: number;
  POST: number;
  PUT: number;
  DELETE: number;
  PATCH: number;
  HEAD: number;
  OPTIONS: number;
  TRACE: number;
  CONNECT: number;
  OTHER: number;
  [key: string]: number;
}

/** 响应状态类计数（代理入口 + 目标侧）。 */
export interface MetricsStatusClasses {
  "1xx": number;
  "2xx": number;
  "3xx": number;
  "4xx": number;
  "5xx": number;
  "target.1xx": number;
  "target.2xx": number;
  "target.3xx": number;
  "target.4xx": number;
  "target.5xx": number;
  [key: string]: number;
}

/** 直方图分桶（延迟 / 耗时 / 大小）。 */
export interface MetricsBuckets {
  "latency.server.10ms": number;
  "latency.server.50ms": number;
  "latency.server.100ms": number;
  "latency.server.500ms": number;
  "latency.server.1s": number;
  "latency.server.5s": number;
  "latency.server.>5s": number;
  "latency.server.total": number;
  "latency.target.10ms": number;
  "latency.target.50ms": number;
  "latency.target.100ms": number;
  "latency.target.500ms": number;
  "latency.target.1s": number;
  "latency.target.5s": number;
  "latency.target.>5s": number;
  "latency.target.total": number;
  "duration.targetSse.10ms": number;
  "duration.targetSse.50ms": number;
  "duration.targetSse.100ms": number;
  "duration.targetSse.500ms": number;
  "duration.targetSse.1s": number;
  "duration.targetSse.5s": number;
  "duration.targetSse.>5s": number;
  "duration.targetSse.total": number;
  "duration.sse.10ms": number;
  "duration.sse.50ms": number;
  "duration.sse.100ms": number;
  "duration.sse.500ms": number;
  "duration.sse.1s": number;
  "duration.sse.5s": number;
  "duration.sse.>5s": number;
  "duration.sse.total": number;
  "size.request.1KB": number;
  "size.request.10KB": number;
  "size.request.100KB": number;
  "size.request.1MB": number;
  "size.request.>1MB": number;
  "size.request.total": number;
  "size.response.1KB": number;
  "size.response.10KB": number;
  "size.response.100KB": number;
  "size.response.1MB": number;
  "size.response.>1MB": number;
  "size.response.total": number;
  "size.targetResponse.1KB": number;
  "size.targetResponse.10KB": number;
  "size.targetResponse.100KB": number;
  "size.targetResponse.1MB": number;
  "size.targetResponse.>1MB": number;
  "size.targetResponse.total": number;
  [key: string]: number;
}

/** 隧道帧计数与压缩参数。 */
export interface MetricsTunnel {
  packetsOutByType: TunnelPacketCounts;
  packetsInByType: TunnelPacketCounts;
  compressionLevel: number;
  /** 流控窗口文本：`512KB` / `1MB` / `2MB` / `4MB`。 */
  window: string;
}

/** IP TOP 行。 */
export interface MetricsIpUsage {
  ip: string;
  requests: number;
  blocked: number;
  requestBytes: number;
  responseBytes: number;
  errors: number;
  inFlight: number;
}

/** 路径 TOP 行。 */
export interface MetricsPathUsage {
  path: string;
  requests: number;
  requestBytes: number;
  responseBytes: number;
  errors: number;
}

/** `instances[]` 中每个实例的累计值（至少含 7 个键，允许追加）。 */
export interface MetricsInstanceTotals {
  "http.requests": number;
  "requests.completed": number;
  "requests.failed": number;
  "http.responseBytes": number;
  "target.requests": number;
  "tunnel.active": number;
  errors: number;
  [key: string]: number;
}

/** 快照中的逐实例摘要。 */
export interface MetricsInstanceSummary {
  id: string;
  name: string;
  state: InstanceState;
  connectedClients: number;
  totals: MetricsInstanceTotals;
  /** 可选：该实例当前压缩级别 / 窗口。 */
  compressionLevel?: number;
  window?: string;
}

/** 进程级运行时指标。 */
export interface MetricsProcess {
  uptimeSeconds: number;
  cpuPercent: number;
  rssBytes: number;
  threads: number;
}

/** 指标存储写入状态（进程级）。 */
export interface MetricsStorage {
  queueSize: number;
  written: number;
  dropped: number;
  lastWriteMs: number;
  writeFailures: number;
  dbPath: string;
}

/** 指标启用时的完整快照。 */
export interface MetricsSnapshotEnabled {
  enabled: true;
  /** 最近一次汇总周期的时间（epoch 秒）。 */
  ts: number;
  role: string;
  intervalSeconds: number;
  uptimeSeconds: number;
  totals: MetricsTotals;
  deltas: MetricsDeltas;
  rates: MetricsRates;
  trends: MetricsTrends;
  /** 最近 ≤60 个 1 秒增量（旧 → 新）。 */
  requestSeries: number[];
  sseSeries: number[];
  gauges: MetricsGauges;
  gaugePeaks: MetricsGaugePeaks;
  methods: MetricsMethods;
  statusClasses: MetricsStatusClasses;
  errorsByCategory: Record<string, number>;
  buckets: MetricsBuckets;
  tunnel: MetricsTunnel;
  ips: MetricsIpUsage[];
  ipsFromPreviousPeriod: boolean;
  paths: MetricsPathUsage[];
  pathsFromPreviousPeriod: boolean;
  instances: MetricsInstanceSummary[];
  process: MetricsProcess;
  storage: MetricsStorage;
}

/** 指标关闭时的简化快照（其余字段省略）。 */
export interface MetricsSnapshotDisabled {
  enabled: false;
  ts: number;
}

/** `GET /api/metrics/snapshot`：按 `enabled` 区分的可辨识联合。 */
export type MetricsSnapshot = MetricsSnapshotEnabled | MetricsSnapshotDisabled;

export interface MetricsHistoryQuery {
  metric: MetricsHistoryMetric;
  /** 缺省 `1h`。 */
  range?: MetricsRange;
  instanceId?: string;
}

export interface MetricsHistoryPoint {
  ts: number;
  value: number;
}

/** `GET /api/metrics/history` 200。 */
export interface MetricsHistoryResponse {
  metric: string;
  range: MetricsRange;
  stepSeconds: number;
  points: MetricsHistoryPoint[];
}

// ---------------------------------------------------------------------------
// 日志（api-contract §4.9）
// ---------------------------------------------------------------------------

export interface LogItem {
  /** UTC RFC3339 毫秒。 */
  ts: string;
  level: LogLevel;
  module: string;
  message: string;
  instanceId?: string | null;
  requestId?: string | null;
  clientId?: string | null;
}

/** `GET /api/logs`：最新在上，`nextCursor=null` 表示没有更多。 */
export interface LogsResponse {
  items: LogItem[];
  nextCursor: string | null;
}

export interface LogsQuery {
  /** 1..=500，默认 100。 */
  limit?: number;
  cursor?: string;
  /** 最低级别（返回 ≥ 该级别的事件）。 */
  level?: LogLevel;
  /** 大小写不敏感子串，匹配 message 或 module。 */
  q?: string;
  instanceId?: string;
  /** UTC RFC3339（闭区间）。 */
  from?: string;
  to?: string;
}

// ---------------------------------------------------------------------------
// 审计（api-contract §4.10）
// ---------------------------------------------------------------------------

export const AUDIT_ACTIONS = [
  "auth.login.success",
  "auth.login.failure",
  "auth.login.blocked",
  "auth.logout",
  "config.update",
  "instance.create",
  "instance.update",
  "instance.delete",
  "instance.start",
  "instance.stop",
  "instance.token.rotate",
  "bans.reload",
] as const;
export type AuditAction = (typeof AUDIT_ACTIONS)[number];

export const AUDIT_RESULTS = ["success", "failure", "denied"] as const;
export type AuditResult = (typeof AUDIT_RESULTS)[number];

export interface AuditItem {
  /** 十进制数字 id（单调递增）。 */
  id: number;
  ts: string;
  actor: string;
  sourceIp: string;
  action: AuditAction | (string & {});
  target: string;
  result: AuditResult;
  detail: Record<string, unknown>;
}

/** `GET /api/audit`：最新在上。 */
export interface AuditResponse {
  items: AuditItem[];
  nextCursor: string | null;
}

export interface AuditQuery {
  /** 1..=500，默认 100。 */
  limit?: number;
  cursor?: string;
  action?: AuditAction;
  result?: AuditResult;
  q?: string;
  from?: string;
  to?: string;
}