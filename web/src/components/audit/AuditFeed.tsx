"use client";

import { Fragment, useMemo, useRef, useState, type ReactNode } from "react";
import { CopyButton } from "@/components/CopyButton";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { auditApi, getErrorDetails } from "@/lib/api";
import {
  auditActionLabel,
  auditResultLabel,
  auditResultTone,
  formatDateTime,
  formatTime,
} from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { AuditAction, AuditItem, AuditQuery, AuditResponse, AuditResult } from "@/lib/types";
import {
  AUDIT_PAGE_SIZE,
  appendLoadedAuditTail,
  buildAuditViewItems,
  describeAuditError,
  formatAuditDetail,
  resolveAuditNextCursor,
  resolveAuditTailAfterManualRefresh,
  type AuditTail,
} from "./auditModel";
import styles from "./audit.module.css";

const EMPTY_ITEMS: readonly AuditItem[] = [];

export interface AuditFeedProps {
  /** 动作精确筛选（"" = 全部动作）。 */
  action: AuditAction | "";
  /** 结果筛选（"" = 全部结果）。 */
  result: AuditResult | "";
  /** 已应用的关键字（已 trim；"" = 不筛选）。 */
  keyword: string;
  /** 是否存在任一已应用筛选（空态文案）。 */
  filterActive: boolean;
}

/**
 * 审计事件列表（WP-FE-3，只读）：
 * - 第一页通过 usePolling 每 5 秒（可暂停）自动刷新；「加载更多」使用 cursor 追加更早事件
 *   （不透明 cursor 原样回传、不解析）。
 * - 已加载尾部集合（t60 F-01，按 id 同构）：首次 loadMore 时把「当时的第一页快照 + cursor 页」存入 tail，
 *   后续 loadMore 继续累计追加；nextCursor 单独保存最近 cursor 页的 nextCursor，不随自动刷新重置。
 *   渲染用 buildAuditViewItems(实时第一页, tail) 按 id 去重合并，自动刷新只替换第一页，滑出旧第一页的条目由 tail 补齐。
 * - 详情默认折叠，点击「展开详情」后以格式化 JSON（2 空格缩进）展示并可复制；再次点击「收起详情」。
 * - 手动刷新：只有第一页成功刷新后才清空 tail；失败保留 tail 与旧第一页（已加载历史不丢失，错误条可重试）。
 *   空/加载/错误态可见、可重试；全程无编辑/删除控件。
 */
export function AuditFeed({ action, result, keyword, filterActive }: AuditFeedProps): ReactNode {
  const [autoRefresh, setAutoRefresh] = useState(true);
  const pollMs = autoRefresh ? 5000 : 0;

  const query: AuditQuery = {
    limit: AUDIT_PAGE_SIZE,
    ...(action === "" ? {} : { action }),
    ...(result === "" ? {} : { result }),
    ...(keyword === "" ? {} : { q: keyword }),
  };
  /** 第一页成功响应计数：手动刷新前后比较，用于判断 reload 是否真正成功（决定是否清空 tail）。 */
  const firstPageSuccessCountRef = useRef(0);

  const {
    data,
    error,
    refreshing,
    lastUpdatedAt,
    reload,
  } = usePolling<AuditResponse>(
    () =>
      auditApi.list(query).then((response) => {
        firstPageSuccessCountRef.current += 1;
        return response;
      }),
    [action, result, keyword],
    pollMs,
  );

  const [tail, setTail] = useState<AuditTail | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadMoreError, setLoadMoreError] = useState<unknown | null>(null);
  const [expandedIds, setExpandedIds] = useState<ReadonlySet<number>>(() => new Set<number>());
  const loadingMoreRef = useRef(false);

  const first = data ?? null;
  const firstItems: readonly AuditItem[] = first?.items ?? EMPTY_ITEMS;
  const items = useMemo(() => buildAuditViewItems(firstItems, tail), [firstItems, tail]);
  const nextCursor = resolveAuditNextCursor(tail, first?.nextCursor ?? null);
  const hasMore = nextCursor !== null;
  // 首次 effect 执行前 refreshing=false；无数据且无错误时统一按加载中展示，避免闪现误导的暂不可用文案。
  const initialLoading = first === null && error === null;

  const handleRefresh = async () => {
    const successBefore = firstPageSuccessCountRef.current;
    setLoadMoreError(null);
    await reload();
    // 手动刷新成功（第一页成功响应计数增加）后才清空 tail；失败保留旧 tail 与当前第一页，已加载历史不丢。
    const succeeded = firstPageSuccessCountRef.current > successBefore;
    setTail((previous) => resolveAuditTailAfterManualRefresh(previous, succeeded));
  };

  const handleLoadMore = async () => {
    const cursorToUse = resolveAuditNextCursor(tail, first?.nextCursor ?? null);
    if (cursorToUse === null || loadingMoreRef.current) return;
    // 首次 loadMore：捕获「发起请求时的第一页快照」，与 cursor 页一起存入 tail；已有 tail 时只追加 cursor 页。
    const firstPageSnapshot: readonly AuditItem[] = tail === null ? firstItems : EMPTY_ITEMS;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    setLoadMoreError(null);
    try {
      // 不透明 cursor 原样回传：tail 存在时用 tail 自己的 nextCursor（C2），不使用自动刷新后的 first.nextCursor（C1'）。
      const page = await auditApi.list({ ...query, cursor: cursorToUse });
      setTail((previous) => appendLoadedAuditTail(previous, firstPageSnapshot, page));
    } catch (caught) {
      setLoadMoreError(caught);
    } finally {
      loadingMoreRef.current = false;
      setLoadingMore(false);
    }
  };

  const toggleExpanded = (id: number) => {
    setExpandedIds((previous) => {
      const next = new Set<number>(previous);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  return (
    <section className="card" aria-labelledby="audit-list-title">
      <div className="card-header">
        <div>
          <h2 className="card-title" id="audit-list-title">
            审计事件
          </h2>
          <p className="card-subtitle">
            只读（不提供修改或删除）· 最新在上 · 每页 {AUDIT_PAGE_SIZE} 条 · 已加载 {items.length} 条
            {hasMore ? "（还有更早事件）" : "（已到末尾）"}
            {filterActive ? " · 已应用筛选" : ""}
          </p>
        </div>
        <div className={styles.listActions}>
          <span className={styles.updatedAt}>
            最近更新：{lastUpdatedAt !== null ? formatTime(lastUpdatedAt) : "—"}
          </span>
          <label className={styles.autoRefreshLabel} htmlFor="audit-auto-refresh">
            <input
              id="audit-auto-refresh"
              type="checkbox"
              className={`checkbox ${styles.autoRefreshCheckbox}`}
              checked={autoRefresh}
              onChange={(event) => setAutoRefresh(event.target.checked)}
            />
            自动刷新（5 秒）
          </label>
          <button
            type="button"
            className="btn btn-secondary btn-sm"
            onClick={() => void handleRefresh()}
            disabled={refreshing || loadingMore}
          >
            {refreshing ? <Spinner size={14} decorative /> : null}
            <span>{refreshing ? "刷新中…" : "刷新"}</span>
          </button>
        </div>
      </div>

      <div className="card-body">
        {error !== null ? (
          <div className={styles.bannerGap}>
            <ErrorBanner
              title="审计记录加载失败"
              message={describeAuditError(error, "无法加载审计记录，请稍后重试")}
              details={getErrorDetails(error)}
              onRetry={() => void handleRefresh()}
              retrying={refreshing}
            />
          </div>
        ) : null}

        {initialLoading ? (
          <div className={styles.loadingBox} role="status">
            <Spinner size={24} label="正在加载审计记录…" />
          </div>
        ) : first === null ? (
          <div className="empty-state">
            <p className="empty-state-title">暂无审计事件</p>
            <p className="empty-state-text">审计记录暂不可用，请点击上方「刷新」重试。</p>
          </div>
        ) : items.length === 0 ? (
          <div className="empty-state">
            <p className="empty-state-title">暂无审计事件</p>
            <p className="empty-state-text">
              {filterActive
                ? "当前筛选条件下没有匹配的审计事件；可点击「清空筛选」或调整动作、结果、关键字后重试。"
                : "还没有审计事件；登录、封禁、实例启停、配置修改等操作会产生审计记录。"}
            </p>
          </div>
        ) : (
          <div className="table-wrap">
            <table className={`table ${styles.auditTable}`}>
              <caption className="sr-only">审计事件列表（按时间倒序，最新在上；详情可展开）</caption>
              <thead>
                <tr>
                  <th scope="col">时间</th>
                  <th scope="col">操作者</th>
                  <th scope="col">来源 IP</th>
                  <th scope="col">动作</th>
                  <th scope="col">对象</th>
                  <th scope="col">结果</th>
                  <th scope="col" className={styles.detailCell}>
                    详情
                  </th>
                </tr>
              </thead>
              <tbody>
                {items.map((item) => {
                  const isExpanded = expandedIds.has(item.id);
                  const detailJson = formatAuditDetail(item.detail);
                  const actionChinese = auditActionLabel(item.action);
                  return (
                    <Fragment key={item.id}>
                      <tr data-audit-id={item.id}>
                        <td className={styles.timeCell}>
                          <time dateTime={item.ts} title={item.ts}>
                            {formatDateTime(item.ts)}
                          </time>
                        </td>
                        <td className={styles.actorCell}>{item.actor}</td>
                        <td className={styles.ipCell}>{item.sourceIp}</td>
                        <td className={styles.actionCell}>
                          {actionChinese !== item.action ? (
                            <div className={styles.actionLabel}>{actionChinese}</div>
                          ) : null}
                          <code className={styles.actionCode}>{item.action}</code>
                        </td>
                        <td className={styles.targetCell}>
                          <code className={styles.targetCode}>{item.target}</code>
                        </td>
                        <td className={styles.resultCell}>
                          <StatusBadge tone={auditResultTone(item.result)} dot>
                            {auditResultLabel(item.result)}
                          </StatusBadge>
                          <div className={styles.resultRaw}>{item.result}</div>
                        </td>
                        <td className={styles.detailCell}>
                          <button
                            type="button"
                            className={`btn btn-secondary btn-sm ${styles.detailToggle}`}
                            aria-expanded={isExpanded}
                            aria-controls={isExpanded ? `audit-detail-${item.id}` : undefined}
                            onClick={() => toggleExpanded(item.id)}
                          >
                            {isExpanded ? "收起详情" : "展开详情"}
                          </button>
                        </td>
                      </tr>
                      {isExpanded ? (
                        <tr className={styles.detailRow}>
                          <td colSpan={7}>
                            <div id={`audit-detail-${item.id}`} className={styles.detailPanel}>
                              <div className={styles.detailHeader}>
                                <span>{`详情 JSON（审计 #${item.id}，已由后端脱敏）`}</span>
                                <CopyButton
                                  text={detailJson}
                                  label="复制 JSON"
                                  copiedLabel="已复制"
                                  errorLabel="复制失败"
                                  className="btn btn-secondary btn-sm"
                                />
                              </div>
                              <pre className={styles.detailJson}>{detailJson}</pre>
                            </div>
                          </td>
                        </tr>
                      ) : null}
                    </Fragment>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}

        {loadMoreError !== null ? (
          <div className={styles.loadMoreError}>
            <ErrorBanner
              title="加载更早审计记录失败"
              message={describeAuditError(loadMoreError, "无法加载更早的审计记录，请稍后重试")}
              details={getErrorDetails(loadMoreError)}
              onRetry={() => void handleLoadMore()}
              retryLabel="重试加载更多"
              retrying={loadingMore}
            />
          </div>
        ) : null}

        {first !== null && items.length > 0 ? (
          <div className={styles.listFooter}>
            <span className={styles.footerMeta}>
              {hasMore
                ? "还有更早的审计事件可加载（cursor 分页，追加更早条目且不重复已显示内容）。"
                : "已显示全部审计事件。"}
            </span>
            {hasMore ? (
              <button
                type="button"
                className="btn btn-secondary btn-sm"
                onClick={() => void handleLoadMore()}
                disabled={loadingMore || refreshing}
              >
                {loadingMore ? <Spinner size={14} decorative /> : null}
                <span>{loadingMore ? "加载中…" : "加载更多"}</span>
              </button>
            ) : null}
          </div>
        ) : null}
      </div>
    </section>
  );
}
