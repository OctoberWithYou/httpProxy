"use client";

import { useMemo, useRef, useState, type ReactNode } from "react";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { getErrorDetails, logsApi } from "@/lib/api";
import { formatDateTime, formatTime, logLevelTone, shortenId } from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { LogItem, LogLevel, LogsQuery, LogsResponse } from "@/lib/types";
import {
  LOG_PAGE_SIZE,
  appendLoadedLogTail,
  buildLogViewItems,
  describeLogsError,
  logLevelBadgeText,
  resolveLogNextCursor,
  resolveLogTailAfterManualRefresh,
  type LogTail,
} from "./logsModel";
import styles from "./logs.module.css";

const EMPTY_ITEMS: readonly LogItem[] = [];

export interface LogsFeedProps {
  /** 最低级别（"" = 全部）。 */
  level: LogLevel | "";
  /** 已应用的关键字（已 trim；"" = 不筛选）。 */
  keyword: string;
  /** 实例 UUID（"" = 全部实例）。 */
  instanceId: string;
  /** 是否存在任一已应用筛选（用于空态文案）。 */
  filterActive: boolean;
}

/**
 * 日志列表（WP-FE-3）：第一页通过 usePolling 每 5 秒（可暂停）自动刷新；「加载更多」使用 cursor
 * 追加更早日志（不透明 cursor 原样回传、不解析）。
 * 已加载尾部集合（t60 F-01）：首次 loadMore 时把「当时的第一页快照 + cursor 页」存入 tail，后续 loadMore
 * 继续累计追加；nextCursor 单独保存最近 cursor 页的 nextCursor，不随自动刷新重置。渲染用
 * buildLogViewItems(实时第一页, tail) 去重合并，因此自动刷新只替换第一页，滑出旧第一页的条目仍由 tail 补齐。
 * 手动「刷新」：只有第一页成功刷新后才清空 tail；失败保留 tail 与旧第一页（已加载历史不丢失，错误条可重试）。
 * 组件以筛选条件为 key，筛选变化时整体重置；在途防重入：第一页由 usePolling 去重，加载更多用 ref 同步防重入。
 */
export function LogsFeed({ level, keyword, instanceId, filterActive }: LogsFeedProps): ReactNode {
  const [autoRefresh, setAutoRefresh] = useState(true);
  const pollMs = autoRefresh ? 5000 : 0;

  const query: LogsQuery = {
    limit: LOG_PAGE_SIZE,
    ...(level === "" ? {} : { level }),
    ...(keyword === "" ? {} : { q: keyword }),
    ...(instanceId === "" ? {} : { instanceId }),
  };
  /** 第一页成功响应计数：手动刷新前后比较，用于判断 reload 是否真正成功（决定是否清空 tail）。 */
  const firstPageSuccessCountRef = useRef(0);

  const {
    data,
    error,
    refreshing,
    lastUpdatedAt,
    reload,
  } = usePolling<LogsResponse>(
    () =>
      logsApi.list(query).then((response) => {
        firstPageSuccessCountRef.current += 1;
        return response;
      }),
    [level, keyword, instanceId],
    pollMs,
  );

  const [tail, setTail] = useState<LogTail | null>(null);
  const [loadingMore, setLoadingMore] = useState(false);
  const [loadMoreError, setLoadMoreError] = useState<unknown | null>(null);
  const loadingMoreRef = useRef(false);

  const first = data ?? null;
  const firstItems: readonly LogItem[] = first?.items ?? EMPTY_ITEMS;
  const items = useMemo(() => buildLogViewItems(firstItems, tail), [firstItems, tail]);
  const nextCursor = resolveLogNextCursor(tail, first?.nextCursor ?? null);
  const hasMore = nextCursor !== null;
  // usePolling 在首次 effect 执行前 refreshing=false；因此在「无数据且无错误」时直接视为加载中，
  // 避免首帧或筛选切换瞬间闪现「暂不可用」误导文案。
  const initialLoading = first === null && error === null;

  const handleRefresh = async () => {
    const successBefore = firstPageSuccessCountRef.current;
    setLoadMoreError(null);
    await reload();
    // 手动刷新成功（第一页成功响应计数增加）后才清空 tail；失败时保留旧 tail 与当前第一页，已加载历史不丢。
    const succeeded = firstPageSuccessCountRef.current > successBefore;
    setTail((previous) => resolveLogTailAfterManualRefresh(previous, succeeded));
  };

  const handleLoadMore = async () => {
    const cursorToUse = resolveLogNextCursor(tail, first?.nextCursor ?? null);
    if (cursorToUse === null || loadingMoreRef.current) return;
    // 首次 loadMore：捕获「发起请求时的第一页快照」，与 cursor 页一起存入 tail（即使响应期间自动刷新移动了第一页）。
    // 已有 tail：只追加 cursor 页，绝不重新捕获第一页快照。
    const firstPageSnapshot: readonly LogItem[] = tail === null ? firstItems : EMPTY_ITEMS;
    loadingMoreRef.current = true;
    setLoadingMore(true);
    setLoadMoreError(null);
    try {
      // 不透明 cursor 原样回传：tail 存在时用 tail 自己的 nextCursor（C2），不使用自动刷新后的 first.nextCursor（C1'）。
      const page = await logsApi.list({ ...query, cursor: cursorToUse });
      setTail((previous) => appendLoadedLogTail(previous, firstPageSnapshot, page));
    } catch (caught) {
      setLoadMoreError(caught);
    } finally {
      loadingMoreRef.current = false;
      setLoadingMore(false);
    }
  };

  return (
    <section className="card" aria-labelledby="logs-list-title">
      <div className="card-header">
        <div>
          <h2 className="card-title" id="logs-list-title">
            日志列表
          </h2>
          <p className="card-subtitle">
            最新在上 · 每页 {LOG_PAGE_SIZE} 条 · 已加载 {items.length} 条
            {hasMore ? "（还有更早日志）" : "（已到末尾）"}
            {filterActive ? " · 已应用筛选" : ""}
          </p>
        </div>
        <div className={styles.listActions}>
          <span className={styles.updatedAt}>
            最近更新：{lastUpdatedAt !== null ? formatTime(lastUpdatedAt) : "—"}
          </span>
          <label className={styles.autoRefreshLabel} htmlFor="logs-auto-refresh">
            <input
              id="logs-auto-refresh"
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
              title="日志加载失败"
              message={describeLogsError(error, "无法加载运行日志，请稍后重试")}
              details={getErrorDetails(error)}
              onRetry={() => void handleRefresh()}
              retrying={refreshing}
            />
          </div>
        ) : null}

        {initialLoading ? (
          <div className={styles.loadingBox} role="status">
            <Spinner size={24} label="正在加载运行日志…" />
          </div>
        ) : first === null ? (
          <div className="empty-state">
            <p className="empty-state-title">暂无日志</p>
            <p className="empty-state-text">日志暂不可用，请点击上方「刷新」重试。</p>
          </div>
        ) : items.length === 0 ? (
          <div className="empty-state">
            <p className="empty-state-title">暂无日志</p>
            <p className="empty-state-text">
              {filterActive
                ? "当前筛选条件下没有匹配的日志；可点击「清空筛选」或调整最低级别、实例、关键字后重试。"
                : "还没有运行日志；服务端产生日志后会在此显示（最新在上）。"}
            </p>
          </div>
        ) : (
          <div className="table-wrap">
            <table className={`table ${styles.logsTable}`}>
              <caption className="sr-only">运行日志列表（按时间倒序，最新在上）</caption>
              <thead>
                <tr>
                  <th scope="col">时间</th>
                  <th scope="col">级别</th>
                  <th scope="col">模块</th>
                  <th scope="col">实例</th>
                  <th scope="col">内容</th>
                </tr>
              </thead>
              <tbody>
                {items.map((item, index) => (
                  <tr key={`${item.ts}-${index}`}>
                    <td className={styles.timeCell}>
                      <time dateTime={item.ts} title={item.ts}>
                        {formatDateTime(item.ts)}
                      </time>
                    </td>
                    <td>
                      <StatusBadge tone={logLevelTone(item.level)} dot>
                        {logLevelBadgeText(item.level)}
                      </StatusBadge>
                    </td>
                    <td>
                      <code className={styles.moduleCode}>{item.module}</code>
                    </td>
                    <td className={styles.instanceCell}>
                      {item.instanceId ? (
                        <code title={item.instanceId}>{shortenId(item.instanceId)}</code>
                      ) : (
                        <span className="muted">—</span>
                      )}
                    </td>
                    <td className={styles.messageCell}>
                      <div className={styles.messageText}>{item.message}</div>
                      {item.requestId || item.clientId ? (
                        <div className={styles.messageMeta}>
                          {item.requestId ? (
                            <span title={item.requestId}>{`requestId：${shortenId(item.requestId, 12, 6)}`}</span>
                          ) : null}
                          {item.clientId ? (
                            <span title={item.clientId}>{`clientId：${shortenId(item.clientId, 12, 6)}`}</span>
                          ) : null}
                        </div>
                      ) : null}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}

        {loadMoreError !== null ? (
          <div className={styles.loadMoreError}>
            <ErrorBanner
              title="加载更早日志失败"
              message={describeLogsError(loadMoreError, "无法加载更早的日志，请稍后重试")}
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
                ? "还有更早的日志可加载（cursor 分页，追加更早条目且不重复已显示内容）。"
                : "已显示全部日志。"}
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
