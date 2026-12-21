/**
 * 展示格式化工具：字节 / 速率 / 耗时 / 本地时间 / 倒计时 / 中文标签映射。
 *
 * 仅做纯函数转换，不访问持久化存储；时间一律按浏览器本地时区展示。
 */

import type {
  AuditAction,
  AuditResult,
  BadgeTone,
  BanRecord,
  BanStage,
  InstanceState,
  LogLevel,
} from "./types";

// ---------------------------------------------------------------------------
// 数字 / 字节 / 速率 / 耗时 / 时长
// ---------------------------------------------------------------------------

const numberFormatters = new Map<number, Intl.NumberFormat>();

function numberFormat(maximumFractionDigits: number): Intl.NumberFormat {
  const digits = Math.max(0, Math.min(20, Math.trunc(maximumFractionDigits)));
  let formatter = numberFormatters.get(digits);
  if (!formatter) {
    formatter = new Intl.NumberFormat("zh-CN", {
      maximumFractionDigits: digits,
      minimumFractionDigits: 0,
    });
    numberFormatters.set(digits, formatter);
  }
  return formatter;
}

function isFiniteNumber(value: number | null | undefined): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

/** 千分位数字（默认 0 位小数）：`12345 → "12,345"`；非有限值 → `"—"`。 */
export function formatNumber(value: number | null | undefined, maximumFractionDigits = 0): string {
  if (!isFiniteNumber(value)) return "—";
  return numberFormat(maximumFractionDigits).format(value);
}

/** 整数字段（计数、总数等）。 */
export function formatInt(value: number | null | undefined): string {
  return formatNumber(value, 0);
}

/** 小数字段（速率、CPU 百分比等）。 */
export function formatDecimal(value: number | null | undefined, digits = 2): string {
  return formatNumber(value, digits);
}

const BYTE_UNITS = ["B", "KB", "MB", "GB", "TB", "PB"] as const;

/**
 * 字节格式化（1024 进制）：`B / KB / MB / GB / TB`。
 * 未指定小数位时：整字节不带小数，其余按数量级取 0–2 位小数。
 */
export function formatBytes(value: number | null | undefined, decimals?: number): string {
  if (!isFiniteNumber(value)) return "—";
  const negative = value < 0;
  let amount = Math.abs(value);
  let unitIndex = 0;
  while (amount >= 1024 && unitIndex < BYTE_UNITS.length - 1) {
    amount /= 1024;
    unitIndex += 1;
  }
  let digits: number;
  if (decimals !== undefined) digits = decimals;
  else if (unitIndex === 0) digits = 0;
  else if (amount >= 100) digits = 0;
  else if (amount >= 10) digits = 1;
  else digits = 2;
  const text = `${numberFormat(digits).format(amount)} ${BYTE_UNITS[unitIndex]}`;
  return negative ? `-${text}` : text;
}

/** 字节速率：`formatBytes(value) + "/s"`。 */
export function formatBytesRate(value: number | null | undefined): string {
  const text = formatBytes(value);
  return text === "—" ? text : `${text}/s`;
}

/** 通用速率（如 QPS）：默认保留 2 位小数并追加 `/s`。 */
export function formatRate(value: number | null | undefined, digits = 2, suffix = "/s"): string {
  if (!isFiniteNumber(value)) return "—";
  return `${numberFormat(digits).format(value)}${suffix}`;
}

/** 百分比：`0.8 → "0.8%"`。 */
export function formatPercent(value: number | null | undefined, digits = 1): string {
  if (!isFiniteNumber(value)) return "—";
  return `${numberFormat(digits).format(value)}%`;
}

/** 毫秒耗时：`< 1000ms` 显示 `ms`，否则自动换算为 `s`。 */
export function formatMs(value: number | null | undefined): string {
  if (!isFiniteNumber(value)) return "—";
  const abs = Math.abs(value);
  if (abs === 0) return "0 ms";
  if (abs < 1) return `${numberFormat(3).format(value)} ms`;
  if (abs < 10) return `${numberFormat(2).format(value)} ms`;
  if (abs < 100) return `${numberFormat(1).format(value)} ms`;
  if (abs < 1000) return `${numberFormat(0).format(value)} ms`;
  return `${numberFormat(2).format(value / 1000)} s`;
}

/** 秒级时长（如 uptime）：`X 天 X 小时 X 分` / `X 小时 X 分 X 秒` / `X 分 X 秒` / `X 秒`。 */
export function formatDuration(seconds: number | null | undefined): string {
  if (!isFiniteNumber(seconds) || seconds < 0) return "—";
  const total = Math.floor(seconds);
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (days > 0) return `${days} 天 ${hours} 小时 ${minutes} 分`;
  if (hours > 0) return `${hours} 小时 ${minutes} 分 ${secs} 秒`;
  if (minutes > 0) return `${minutes} 分 ${secs} 秒`;
  return `${secs} 秒`;
}

// ---------------------------------------------------------------------------
// 本地时间 / 倒计时
// ---------------------------------------------------------------------------

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

function toLocalDate(value: string | number | Date | null | undefined): Date | null {
  if (value === null || value === undefined || value === "") return null;
  const date = value instanceof Date ? value : new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
}

/** 本地时间：`YYYY-MM-DD HH:mm:ss`；空值 / 非法时间 → `"—"`。 */
export function formatDateTime(value: string | number | Date | null | undefined): string {
  const date = toLocalDate(value);
  if (!date) return "—";
  return `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())} ${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`;
}

/** 本地时间（仅时分秒）：`HH:mm:ss`。 */
export function formatTime(value: string | number | Date | null | undefined): string {
  const date = toLocalDate(value);
  if (!date) return "—";
  return `${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}`;
}

/** epoch 秒（如指标 `ts`、历史点 `ts`）→ 本地时间。 */
export function formatUnixSeconds(ts: number | null | undefined): string {
  if (!isFiniteNumber(ts)) return "—";
  return formatDateTime(ts * 1000);
}

/** 倒计时格式：`mm:ss`；满 1 小时为 `hh:mm:ss`；负数按 0 处理。 */
export function formatCountdown(totalSeconds: number | null | undefined): string {
  if (!isFiniteNumber(totalSeconds)) return "00:00";
  const total = Math.max(0, Math.ceil(totalSeconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  if (hours > 0) return `${pad2(hours)}:${pad2(minutes)}:${pad2(seconds)}`;
  return `${pad2(minutes)}:${pad2(seconds)}`;
}

/**
 * 距离目标时刻的剩余秒数（向上取整，最小 0）。
 * `target` 可为 ISO 时间字符串或毫秒时间戳；`now` 可注入便于测试。
 */
export function remainingSecondsUntil(target: string | number | null | undefined, now: number = Date.now()): number {
  if (target === null || target === undefined || target === "") return 0;
  const deadline = typeof target === "number" ? target : Date.parse(target);
  if (Number.isNaN(deadline)) return 0;
  return Math.max(0, Math.ceil((deadline - now) / 1000));
}

// ---------------------------------------------------------------------------
// HTTP 方法中文映射
// ---------------------------------------------------------------------------

/** 方法中文释义（键为规范大写方法名；`OTHER` 为其它方法归类）。 */
export const HTTP_METHOD_LABELS: Record<string, string> = {
  GET: "获取",
  HEAD: "仅响应头",
  POST: "提交",
  PUT: "全量更新",
  PATCH: "部分更新",
  DELETE: "删除",
  OPTIONS: "预检",
  TRACE: "回显",
  CONNECT: "隧道连接",
  OTHER: "其他",
};

/** HTTP 方法中文释义：`GET → "获取"`；未知方法原样返回。 */
export function methodLabel(method: string): string {
  return HTTP_METHOD_LABELS[method.toUpperCase()] ?? method;
}

/** 供下拉 / 表格使用的方法展示：`GET（获取）`。 */
export function formatMethod(method: string): string {
  const label = methodLabel(method);
  return label === method ? method : `${method}（${label}）`;
}

// ---------------------------------------------------------------------------
// 实例状态中文映射
// ---------------------------------------------------------------------------

export const INSTANCE_STATE_LABELS: Record<InstanceState, string> = {
  stopped: "已停止",
  running: "运行中",
  starting: "启动中",
  stopping: "停止中",
};

export function instanceStateLabel(state: string): string {
  return INSTANCE_STATE_LABELS[state as InstanceState] ?? state;
}

export function instanceStateTone(state: string): BadgeTone {
  switch (state) {
    case "running":
      return "success";
    case "starting":
    case "stopping":
      return "warning";
    case "stopped":
      return "neutral";
    default:
      return "neutral";
  }
}

// ---------------------------------------------------------------------------
// 日志级别中文映射
// ---------------------------------------------------------------------------

export const LOG_LEVEL_LABELS: Record<LogLevel, string> = {
  trace: "追踪",
  debug: "调试",
  info: "信息",
  warn: "警告",
  error: "错误",
};

export function logLevelLabel(level: string): string {
  return LOG_LEVEL_LABELS[level as LogLevel] ?? level.toUpperCase();
}

export function logLevelTone(level: string): BadgeTone {
  switch (level) {
    case "trace":
      return "muted";
    case "debug":
      return "info";
    case "info":
      return "success";
    case "warn":
      return "warning";
    case "error":
      return "danger";
    default:
      return "neutral";
  }
}

// ---------------------------------------------------------------------------
// 封禁状态中文映射（R-134）
// ---------------------------------------------------------------------------

export const BAN_STAGE_LABELS: Record<BanStage, string> = {
  counting: "计数中",
  ban_1m: "1 分钟封禁中",
  ban_10m: "10 分钟封禁中",
  permanent: "永久封禁",
};

/**
 * 封禁记录展示状态：
 * 永久封禁 / 1 分钟封禁中 / 10 分钟封禁中 / 计数中 / 已到期（临时封禁到期但 stage 保留累计档位）。
 */
export function banStatusLabel(record: Pick<BanRecord, "active" | "permanent" | "stage">): string {
  if (record.permanent || record.stage === "permanent") return "永久封禁";
  if (!record.active) return record.stage === "counting" ? "计数中" : "已到期";
  return BAN_STAGE_LABELS[record.stage] ?? record.stage;
}

export function banStatusTone(record: Pick<BanRecord, "active" | "permanent" | "stage">): BadgeTone {
  if (record.permanent || record.stage === "permanent") return "danger";
  if (!record.active) return record.stage === "counting" ? "neutral" : "muted";
  if (record.stage === "ban_1m") return "warning";
  if (record.stage === "ban_10m") return "danger";
  return "info";
}

// ---------------------------------------------------------------------------
// 审计动作 / 结果中文映射（R-133）
// ---------------------------------------------------------------------------

export const AUDIT_ACTION_LABELS: Record<AuditAction, string> = {
  "auth.login.success": "登录成功",
  "auth.login.failure": "登录失败",
  "auth.login.blocked": "封禁期间登录被拒",
  "auth.logout": "退出登录",
  "config.update": "修改服务端配置",
  "instance.create": "创建实例",
  "instance.update": "更新实例",
  "instance.delete": "删除实例",
  "instance.start": "启动实例",
  "instance.stop": "停止实例",
  "instance.token.rotate": "轮换实例令牌",
  "bans.reload": "重载封禁记录",
};

/** 审计动作中文标签；未知动作回退为原始机器码。 */
export function auditActionLabel(action: string): string {
  return (AUDIT_ACTION_LABELS as Record<string, string>)[action] ?? action;
}

export const AUDIT_RESULT_LABELS: Record<AuditResult, string> = {
  success: "成功",
  failure: "失败",
  denied: "拒绝",
};

export function auditResultLabel(result: string): string {
  return (AUDIT_RESULT_LABELS as Record<string, string>)[result] ?? result;
}

export function auditResultTone(result: string): BadgeTone {
  switch (result) {
    case "success":
      return "success";
    case "failure":
      return "danger";
    case "denied":
      return "warning";
    default:
      return "neutral";
  }
}

// ---------------------------------------------------------------------------
// 其它
// ---------------------------------------------------------------------------

/** 中间截断长 ID：`0b0e7a52…3c4d`（可配合 CopyButton 使用）。 */
export function shortenId(id: string, head = 8, tail = 4): string {
  if (id.length <= head + tail + 1) return id;
  return `${id.slice(0, head)}…${id.slice(-tail)}`;
}