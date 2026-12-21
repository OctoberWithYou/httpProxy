"use client";

import Link from "next/link";
import { useState, type ReactNode } from "react";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { MetricsPanels } from "@/components/metrics/MetricsPanels";
import {
  describeMetricsError,
  historyRequestKey,
  selectHistoryView,
  selectSnapshotView,
  snapshotRequestKey,
  wrapMetricsRequestError,
  type KeyedHistoryRequest,
  type KeyedSnapshotRequest,
} from "@/components/metrics/metricsModel";
import styles from "@/components/metrics/metrics.module.css";
import { getErrorDetails, instancesApi, metricsApi } from "@/lib/api";
import { formatUnixSeconds, shortenId } from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { InstanceListResponse, MetricsRange, MetricsTrendMetric } from "@/lib/types";

function RefreshIcon(): ReactNode {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d="M20 11a8 8 0 1 0-2.3 5.7" />
      <polyline points="20 4 20 11 13 11" />
    </svg>
  );
}

/**
 * 指标页（WP-FE-2，路由 `/metrics`）。
 *
 * - 实例筛选：下拉「全部实例」+ 各实例；选择实例后快照请求携带 `?instanceId=<uuid>`，历史请求同样携带，
 *   与全部实例的汇总值可区分；实例列表来自 `GET /api/instances`（用于下拉选项）。
 * - 自动刷新：勾选时三个轮询间隔为 5000ms；取消勾选后间隔为 0（仅暂停自动轮询，切换筛选/首次加载仍会请求一次，
 *   手动「刷新」仍可用）。usePolling 负责在途防重入、代际丢弃旧响应与卸载清理。
 * - 快照：`GET /api/metrics/snapshot[?instanceId=]`；`enabled=false` 时显示「指标已关闭」并暂停历史查询；
 *   快照/历史/实例列表失败均显示可读错误条与重试（保留旧数据）。
 * - 请求键缓存（t55 F-03）：快照/历史成功缓存与失败均附带发起请求时的筛选键（快照：instanceId；
 *   历史：instanceId + metric + range）。渲染前由 selectSnapshotView / selectHistoryView 校验键与当前选择一致：
 *   切换实例/指标/范围后，新请求挂起时显示加载态、失败时仅显示当前请求的错误与空态提示，
 *   旧筛选的数据与错误不会冒充当前筛选；同键刷新失败仍可保留同筛选旧数据并配错误条。
 * - 历史趋势：`GET /api/metrics/history?metric=&range=&instanceId=`，随趋势指标/范围/实例筛选与自动刷新联动；
 *   快照数值表使用 `trends`，走势图使用 history 响应（指标/范围不匹配时显示加载态直到新响应到达）。
 */
export default function MetricsPage(): ReactNode {
  const [instanceId, setInstanceId] = useState("");
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [trendMetric, setTrendMetric] = useState<MetricsTrendMetric>("http.requests");
  const [trendRange, setTrendRange] = useState<MetricsRange>("1h");
  const pollMs = autoRefresh ? 5000 : 0;
  const snapshotKey = snapshotRequestKey(instanceId);
  const historyKey = historyRequestKey(instanceId, trendMetric, trendRange);

  const {
    data: instancesData,
    error: instancesError,
    refreshing: instancesRefreshing,
    reload: reloadInstances,
  } = usePolling<InstanceListResponse>(() => instancesApi.list(), [], pollMs);

  const {
    data: snapshotData,
    error: snapshotPollError,
    refreshing: snapshotRefreshing,
    reload: reloadSnapshot,
  } = usePolling<KeyedSnapshotRequest>(
    () =>
      metricsApi
        .snapshot(instanceId === "" ? undefined : instanceId)
        .then(
          (snapshot): KeyedSnapshotRequest => ({
            key: snapshotRequestKey(instanceId),
            instanceId,
            snapshot,
            receivedAt: Date.now(),
          }),
        )
        .catch((error: unknown) => {
          // 失败也附带请求键，渲染前据此判断该错误是否属于当前筛选。
          throw wrapMetricsRequestError(snapshotRequestKey(instanceId), error);
        }),
    [instanceId],
    pollMs,
  );

  const snapshotView = selectSnapshotView(snapshotKey, snapshotData, snapshotPollError);
  const snapshot = snapshotView.snapshot;
  const snapshotError = snapshotView.error;
  const snapshotLoading = snapshotView.status === "loading";
  const enabledSnapshot = snapshot !== null && snapshot.enabled ? snapshot : null;
  const metricsDisabled = snapshot !== null && snapshot.enabled === false;

  const {
    data: historyData,
    error: historyPollError,
    refreshing: historyRefreshing,
    reload: reloadHistory,
  } = usePolling<KeyedHistoryRequest>(
    () =>
      metricsApi
        .history({
          metric: trendMetric,
          range: trendRange,
          instanceId: instanceId === "" ? undefined : instanceId,
        })
        .then(
          (response): KeyedHistoryRequest => ({
            key: historyRequestKey(instanceId, trendMetric, trendRange),
            instanceId,
            metric: trendMetric,
            range: trendRange,
            response,
            receivedAt: Date.now(),
          }),
        )
        .catch((error: unknown) => {
          throw wrapMetricsRequestError(historyRequestKey(instanceId, trendMetric, trendRange), error);
        }),
    [trendMetric, trendRange, instanceId],
    pollMs,
    { enabled: enabledSnapshot !== null },
  );
  const historyView = selectHistoryView(historyKey, historyData, historyPollError);
  const history = historyView.history;
  const historyError = historyView.error;

  const instances = instancesData?.items ?? [];
  const selectedInstance = instanceId === "" ? null : instances.find((item) => item.id === instanceId) ?? null;
  const selectedKnown = instanceId === "" || instances.some((item) => item.id === instanceId);
  const pageRefreshing = snapshotRefreshing || (enabledSnapshot !== null && historyRefreshing);

  const handleRefresh = () => {
    void reloadSnapshot();
    void reloadInstances();
    if (enabledSnapshot !== null) void reloadHistory();
  };

  // 仅展示与当前筛选键一致的快照对应的时间/周期；切换筛选加载中或失败时显示 —。
  const updatedText = snapshot !== null ? formatUnixSeconds(snapshot.ts) : "—";
  const periodText = snapshot === null ? "—" : snapshot.enabled ? `${snapshot.intervalSeconds} 秒` : "—（指标已关闭）";

  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">指标</h1>
          <p className="page-subtitle">查看服务端实时指标快照与历史走势；支持按实例筛选，默认每 5 秒自动刷新。</p>
        </div>
        <div className="page-actions">
          <span className={styles.refreshMeta}>
            更新时间：{updatedText} · 汇总周期：{periodText}
          </span>
          <div className={styles.pickerWrap}>
            <label htmlFor="metrics-instance-select" className={styles.pickerLabel}>
              实例筛选
            </label>
            <select
              id="metrics-instance-select"
              className={`select ${styles.instanceSelect}`}
              value={instanceId}
              onChange={(event) => setInstanceId(event.target.value)}
            >
              <option value="">全部实例</option>
              {instances.map((item) => (
                <option key={item.id} value={item.id}>
                  {item.name}
                </option>
              ))}
              {!selectedKnown ? <option value={instanceId}>{`已选实例（${shortenId(instanceId)}）`}</option> : null}
            </select>
          </div>
          <label className={styles.autoRefreshLabel} htmlFor="metrics-auto-refresh">
            <input
              id="metrics-auto-refresh"
              type="checkbox"
              className={`checkbox ${styles.autoRefreshCheckbox}`}
              checked={autoRefresh}
              onChange={(event) => setAutoRefresh(event.target.checked)}
            />
            自动刷新（5 秒）
          </label>
          <button type="button" className="btn btn-secondary btn-sm" onClick={handleRefresh} disabled={pageRefreshing}>
            {pageRefreshing ? <Spinner size={14} decorative /> : <RefreshIcon />}
            <span>{pageRefreshing ? "刷新中…" : "刷新"}</span>
          </button>
        </div>
      </div>

      {instancesError !== null ? (
        <div className={styles.filterNote} role="status">
          实例列表加载失败，筛选下拉暂仅含全部实例。
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => void reloadInstances()} disabled={instancesRefreshing}>
            重试
          </button>
        </div>
      ) : null}

      {snapshotError !== null ? (
        <ErrorBanner
          title="指标快照加载失败"
          message={describeMetricsError(snapshotError, "无法加载指标快照，请稍后重试")}
          details={getErrorDetails(snapshotError)}
          onRetry={() => void reloadSnapshot()}
          retrying={snapshotRefreshing}
        />
      ) : null}

      {snapshotLoading && snapshot === null ? (
        <div className={styles.chartLoading} role="status">
          <Spinner size={24} label="正在加载指标快照…" />
        </div>
      ) : snapshot === null ? (
        <div className={styles.chartEmpty} role="status">
          指标快照暂不可用，请点击上方「刷新」或错误条中的「重试」。
        </div>
      ) : metricsDisabled ? (
        <div className="alert alert-info" role="status">
          <div className="alert-content">
            <p className="alert-title">指标已关闭</p>
            <p className="alert-text">
              服务端当前关闭了指标采集（metricsEnabled=false），快照仅返回 enabled=false 与 ts（
              {formatUnixSeconds(snapshot.ts)}）。可在 <Link href="/config">配置</Link>{" "}
              页启用后恢复；指标关闭期间实时分区与历史趋势暂不展示，恢复后累计计数不归零。
            </p>
          </div>
        </div>
      ) : enabledSnapshot !== null ? (
        <MetricsPanels
          snapshot={enabledSnapshot}
          history={history}
          historyRefreshing={historyRefreshing}
          historyError={historyError}
          trendMetric={trendMetric}
          trendRange={trendRange}
          onTrendMetricChange={setTrendMetric}
          onTrendRangeChange={setTrendRange}
          onRetryHistory={() => void reloadHistory()}
        />
      ) : null}

      {selectedInstance !== null ? (
        <span className="sr-only">当前按实例 {selectedInstance.name} 筛选指标</span>
      ) : null}
    </div>
  );
}
