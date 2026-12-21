/**
 * 审计页纯模型：固定 action/result 筛选项（中文 + 原始码）、分页合并去重、详情 JSON 格式化与错误消息。
 * 规则来源：api-contract §4.10（`GET /api/audit`，最新在上、cursor 分页、只读）。
 */

import { ApiClientError, getErrorMessage } from "@/lib/api";
import { auditActionLabel, auditResultLabel } from "@/lib/format";
import type { AuditAction, AuditItem, AuditResponse, AuditResult } from "@/lib/types";
import { AUDIT_ACTIONS, AUDIT_RESULTS } from "@/lib/types";

/** 每页请求条数（契约 limit 1..=500；50 条一页配合「加载更多」）。 */
export const AUDIT_PAGE_SIZE = 50;

export interface AuditActionOption {
  value: AuditAction | "";
  label: string;
}

/** 动作下拉：全部动作 + 契约固定 action 列表（中文说明 + 原始码）。 */
export const AUDIT_ACTION_FILTER_OPTIONS: readonly AuditActionOption[] = [
  { value: "", label: "全部动作" },
  ...AUDIT_ACTIONS.map((action) => ({
    value: action,
    label: `${auditActionLabel(action)}（${action}）`,
  })),
];

export interface AuditResultOption {
  value: AuditResult | "";
  label: string;
}

/** 结果下拉：全部结果 + success/failure/denied（中文 + 原始码）。 */
export const AUDIT_RESULT_FILTER_OPTIONS: readonly AuditResultOption[] = [
  { value: "", label: "全部结果" },
  ...AUDIT_RESULTS.map((result) => ({
    value: result,
    label: `${auditResultLabel(result)}（${result}）`,
  })),
];

/** 是否应用了任一筛选条件（空态文案与「清空筛选」按钮状态）。 */
export function hasActiveAuditFilters(action: AuditAction | "", result: AuditResult | "", keyword: string): boolean {
  return action !== "" || result !== "" || keyword !== "";
}

/**
 * 合并「最新第一页」与已加载的更早分页，保持顺序（最新在前）并按审计 id 去重；
 * 自动刷新保留用户已加载的更早事件，重复边界只保留一次。
 */
export function mergeAuditItems(firstPage: readonly AuditItem[], olderPages: readonly AuditItem[]): AuditItem[] {
  const seen = new Set<number>();
  const merged: AuditItem[] = [];
  for (const item of [...firstPage, ...olderPages]) {
    if (seen.has(item.id)) continue;
    seen.add(item.id);
    merged.push(item);
  }
  return merged;
}

// ---------------------------------------------------------------------------
// 已加载尾部集合（t60 F-01，审计按 id 同构）：
// 自动刷新会移动第一页窗口；若只保存 cursor 返回的更早页，旧第一页滑出的条目会永久缺失。
// 把「首次 loadMore 时的第一页快照 + 各 cursor 页」累计为 tail 集合（按 id 去重），
// 最近 cursor 页的 nextCursor 单独保存，不随自动刷新重置。
// ---------------------------------------------------------------------------

/** 已加载尾部集合：累计的第一页快照 + 更早 cursor 页；nextCursor 只取最近一次 cursor 页的 nextCursor。 */
export interface AuditTail {
  items: AuditItem[];
  nextCursor: string | null;
}

/**
 * 追加一次 loadMore 的结果：
 * - previous=null（首次 loadMore）：以「发起请求时的第一页快照」为尾部起点，与 cursor 页按 id 合并去重；
 * - previous!=null（后续 loadMore）：只向已有 tail 追加 cursor 页（不再重复加入第一页快照）；
 * - nextCursor 只取本次 cursor 页返回的 nextCursor。
 */
export function appendLoadedAuditTail(
  previous: AuditTail | null,
  firstPageSnapshot: readonly AuditItem[],
  cursorPage: AuditResponse,
): AuditTail {
  const base = previous !== null ? previous.items : firstPageSnapshot;
  return { items: mergeAuditItems(base, cursorPage.items), nextCursor: cursorPage.nextCursor };
}

/** 渲染视图：实时第一页 + 已加载尾部集合按 id 去重合并（第一页优先；自动刷新只替换第一页，不丢 tail）。 */
export function buildAuditViewItems(firstPage: readonly AuditItem[], tail: AuditTail | null): AuditItem[] {
  return mergeAuditItems(firstPage, tail !== null ? tail.items : []);
}

/** 下一次 loadMore 使用的 cursor：tail 已存在时用 tail 自己的 nextCursor（不受自动刷新后的 first.nextCursor 影响）。 */
export function resolveAuditNextCursor(tail: AuditTail | null, firstNextCursor: string | null): string | null {
  return tail !== null ? tail.nextCursor : firstNextCursor;
}

/** 手动刷新后的 tail 处理：仅当第一页刷新成功才清空 tail；失败保留旧 tail（已加载历史不丢失）。 */
export function resolveAuditTailAfterManualRefresh(tail: AuditTail | null, succeeded: boolean): AuditTail | null {
  return succeeded ? null : tail;
}

/** 详情 JSON 的展示文本：格式化缩进 2 空格；序列化异常时退回字符串形式，不抛出。 */
export function formatAuditDetail(detail: Record<string, unknown> | null | undefined): string {
  if (detail === null || detail === undefined) return "{}";
  try {
    const text = JSON.stringify(detail, null, 2);
    return text ?? "{}";
  } catch {
    return String(detail);
  }
}

/** 审计接口错误的消息格式化：附带错误码（如 INTERNAL_ERROR / INVALID_CURSOR），其余回退 getErrorMessage。 */
export function describeAuditError(error: unknown, fallback: string): string {
  if (error instanceof ApiClientError) {
    return `${error.message || fallback}（错误码：${error.code}）`;
  }
  return getErrorMessage(error, fallback);
}
