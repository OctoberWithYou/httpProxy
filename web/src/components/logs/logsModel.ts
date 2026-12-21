/**
 * 日志页纯模型：分页大小、最低级别筛选项、条目去重合并与错误消息格式化。
 * 规则来源：api-contract §4.9（`GET /api/logs`，cursor 分页、最新在上、level 为最低级别）。
 */

import { ApiClientError, getErrorMessage } from "@/lib/api";
import { logLevelLabel } from "@/lib/format";
import type { LogItem, LogLevel, LogsResponse } from "@/lib/types";
import { LOG_LEVELS } from "@/lib/types";

/** 每页请求条数（契约 limit 1..=500；50 条一页便于按需「加载更多」）。 */
export const LOG_PAGE_SIZE = 50;

export interface LogLevelFilterOption {
  value: LogLevel | "";
  label: string;
}

/** 最低级别下拉：全部级别 + trace/debug/info/warn/error（返回 ≥ 该级别的事件）。 */
export const LOG_LEVEL_FILTER_OPTIONS: readonly LogLevelFilterOption[] = [
  { value: "", label: "全部级别" },
  ...LOG_LEVELS.map((level) => ({
    value: level,
    label: `${level}（${logLevelLabel(level)}）及以上`,
  })),
];

/** 日志表格级别徽标的展示文案：原始级别大写 + 中文标签（如 `WARN 警告`）。 */
export function logLevelBadgeText(level: string): string {
  return `${level.toUpperCase()} ${logLevelLabel(level)}`;
}

/**
 * 日志条目的稳定内容键：由时间/级别/模块/实例/请求/client/内容组成。
 * 日志条目没有 id；仅用于跨页合并时消除同一网关日志在刷新边界上的重复，不用于展示。
 */
export function logItemKey(item: LogItem): string {
  return [
    item.ts,
    item.level,
    item.module,
    item.instanceId ?? "",
    item.requestId ?? "",
    item.clientId ?? "",
    item.message,
  ].join("\u0001");
}

/**
 * 合并「最新第一页」与已加载的更早分页条目，保持顺序（第一页在前、更早页在后）并按内容键去重。
 * 当自动刷新使第一页变化时，仍保留用户已展开的更早日志；与第一页重叠的边界条目只保留一次。
 */
export function mergeLogItems(firstPage: readonly LogItem[], olderPages: readonly LogItem[]): LogItem[] {
  const seen = new Set<string>();
  const merged: LogItem[] = [];
  for (const item of [...firstPage, ...olderPages]) {
    const key = logItemKey(item);
    if (seen.has(key)) continue;
    seen.add(key);
    merged.push(item);
  }
  return merged;
}

// ---------------------------------------------------------------------------
// 已加载尾部集合（t60 F-01）：
// 自动刷新会移动第一页窗口（例如 N1..N5,L1..L45），若只保存 cursor 返回的更早页（L51..L100），
// 旧第一页滑出的 L46..L50 会永久缺失。因此把「首次 loadMore 时的第一页快照 + 各 cursor 页」
// 累计为 tail 集合，并把最近 cursor 页的 nextCursor 单独保存，不随自动刷新重置。
// ---------------------------------------------------------------------------

/** 已加载尾部集合：累计的第一页快照 + 更早 cursor 页；nextCursor 只取最近一次 cursor 页的 nextCursor。 */
export interface LogTail {
  items: LogItem[];
  nextCursor: string | null;
}

/**
 * 追加一次 loadMore 的结果：
 * - previous=null（首次 loadMore）：以「发起请求时的第一页快照」为尾部起点，与 cursor 页合并去重；
 * - previous!=null（后续 loadMore）：只向已有 tail 追加 cursor 页（不再重复加入第一页快照）；
 * - nextCursor 只取本次 cursor 页返回的 nextCursor。
 */
export function appendLoadedLogTail(
  previous: LogTail | null,
  firstPageSnapshot: readonly LogItem[],
  cursorPage: LogsResponse,
): LogTail {
  const base = previous !== null ? previous.items : firstPageSnapshot;
  return { items: mergeLogItems(base, cursorPage.items), nextCursor: cursorPage.nextCursor };
}

/** 渲染视图：实时第一页 + 已加载尾部集合去重合并（第一页优先；自动刷新只替换第一页，不丢 tail）。 */
export function buildLogViewItems(firstPage: readonly LogItem[], tail: LogTail | null): LogItem[] {
  return mergeLogItems(firstPage, tail !== null ? tail.items : []);
}

/** 下一次 loadMore 使用的 cursor：tail 已存在时用 tail 自己的 nextCursor（不受自动刷新后的 first.nextCursor 影响）。 */
export function resolveLogNextCursor(tail: LogTail | null, firstNextCursor: string | null): string | null {
  return tail !== null ? tail.nextCursor : firstNextCursor;
}

/** 手动刷新后的 tail 处理：仅当第一页刷新成功才清空 tail；失败保留旧 tail（已加载历史不丢失）。 */
export function resolveLogTailAfterManualRefresh(tail: LogTail | null, succeeded: boolean): LogTail | null {
  return succeeded ? null : tail;
}

/** 是否应用了任一筛选条件（用于空态提示与「清空筛选」按钮状态）。 */
export function hasActiveLogFilters(level: LogLevel | "", keyword: string, instanceId: string): boolean {
  return level !== "" || keyword !== "" || instanceId !== "";
}

/** 日志接口错误的消息格式化：附带错误码（如 INTERNAL_ERROR / INVALID_CURSOR），其余异常回退 getErrorMessage。 */
export function describeLogsError(error: unknown, fallback: string): string {
  if (error instanceof ApiClientError) {
    return `${error.message || fallback}（错误码：${error.code}）`;
  }
  return getErrorMessage(error, fallback);
}
