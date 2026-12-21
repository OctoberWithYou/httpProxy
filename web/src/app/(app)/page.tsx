"use client";

import Link from "next/link";
import { useCallback, useState, type ReactNode } from "react";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatCard } from "@/components/StatCard";
import { StatusBadge } from "@/components/StatusBadge";
import { useToast } from "@/components/Toast";
import { describeInstanceError, formatInstanceTarget } from "@/components/instance/instancePresentation";
import styles from "@/components/instance/instance.module.css";
import { getErrorDetails, getErrorMessage, instancesApi, metricsApi } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { formatDuration, formatInt, formatRate, formatTime, instanceStateLabel, instanceStateTone, shortenId } from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { ErrorDetail, Instance, InstanceListResponse, MetricsSnapshot } from "@/lib/types";

function RefreshIcon(): ReactNode {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d="M20 11a8 8 0 1 0-2.3 5.7" />
      <polyline points="20 4 20 11 13 11" />
    </svg>
  );
}

function StatIcon({ children }: { children: ReactNode }): ReactNode {
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      {children}
    </svg>
  );
}

const SERVER_ICON = (
  <StatIcon>
    <rect x="3" y="4" width="18" height="7" rx="2" />
    <rect x="3" y="13" width="18" height="7" rx="2" />
    <line x1="7" y1="7.5" x2="7.02" y2="7.5" />
    <line x1="7" y1="16.5" x2="7.02" y2="16.5" />
  </StatIcon>
);
const PLAY_ICON = (
  <StatIcon>
    <circle cx="12" cy="12" r="9" />
    <polygon points="10 8.2 16 12 10 15.8 10 8.2" fill="currentColor" stroke="none" />
  </StatIcon>
);
const USERS_ICON = (
  <StatIcon>
    <circle cx="9" cy="8" r="3.2" />
    <path d="M2.8 20c0-3.3 2.8-5.4 6.2-5.4s6.2 2.1 6.2 5.4" />
    <path d="M16 5.2a3.2 3.2 0 0 1 0 5.6" />
    <path d="M18.3 14.9c1.8.7 3 2.3 3 4.4" />
  </StatIcon>
);
const CLOCK_ICON = (
  <StatIcon>
    <circle cx="12" cy="12" r="9" />
    <polyline points="12 7 12 12 15.5 14" />
  </StatIcon>
);
const ACTIVITY_ICON = (
  <StatIcon>
    <polyline points="3 12 7 12 9.5 5 13.5 19 16 12 21 12" />
  </StatIcon>
);
const GAUGE_ICON = (
  <StatIcon>
    <path d="M4 16a8 8 0 1 1 16 0" />
    <line x1="12" y1="16" x2="16.2" y2="10.5" />
    <circle cx="12" cy="16" r="1.4" fill="currentColor" stroke="none" />
  </StatIcon>
);
const ALERT_ICON = (
  <StatIcon>
    <circle cx="12" cy="12" r="9" />
    <line x1="12" y1="7.5" x2="12" y2="13" />
    <circle cx="12" cy="16.4" r="1.05" fill="currentColor" stroke="none" />
  </StatIcon>
);

/**
 * 总览页（WP-FE-1，路由 `/`，由 FE-0 根入口页扩展为正式仪表盘）。
 *
 * - 数据来自真实同源 API：`GET /api/instances` 与 `GET /api/metrics/snapshot`，各自 usePolling 5 秒自动刷新
 *   （可暂停；手动刷新同时触发两者，usePolling 负责在途防重入）。
 * - 统计卡：实例总数、运行中实例、在线客户端、服务运行时长（uptime）、累计请求数、当前请求速率、错误数。
 * - 实例概览表：名称、代理/隧道端口、状态徽标、在线客户端、最近错误（lastError）与快捷启动/停止；
 *   操作成功后立即刷新实例与指标，失败显示可读错误条（含错误码与处置建议）并 Toast。
 * - 首次加载显示 loading；无实例显示空态；请求失败显示错误条与重试（保留旧数据）；指标关闭时显示「指标已关闭」提示。
 */
export default function OverviewPage(): ReactNode {
  const { csrfToken } = useAuth();
  const toast = useToast();
  const [autoRefresh, setAutoRefresh] = useState(true);
  const [busy, setBusy] = useState<{ id: string; action: "start" | "stop" } | null>(null);
  const [actionError, setActionError] = useState<{ message: string; details: ErrorDetail[] } | null>(null);

  const {
    data: instancesData,
    error: instancesError,
    loading: instancesLoading,
    refreshing: instancesRefreshing,
    lastUpdatedAt: instancesUpdatedAt,
    reload: reloadInstances,
  } = usePolling<InstanceListResponse>(() => instancesApi.list(), [], 5000, { enabled: autoRefresh });

  const {
    data: metricsData,
    error: metricsError,
    refreshing: metricsRefreshing,
    reload: reloadMetrics,
  } = usePolling<MetricsSnapshot>(() => metricsApi.snapshot(), [], 5000, { enabled: autoRefresh });

  const instances = instancesData?.items ?? null;
  const snapshot = metricsData ?? null;
  const enabledSnapshot = snapshot !== null && snapshot.enabled ? snapshot : null;
  const metricsDisabled = snapshot !== null && snapshot.enabled === false;
  const metricsLoading = metricsRefreshing && snapshot === null;

  const totalInstances = instances?.length ?? 0;
  const runningInstances = instances?.filter((item) => item.status.state === "running").length ?? 0;
  const transitionalInstances =
    instances?.filter((item) => item.status.state === "starting" || item.status.state === "stopping").length ?? 0;
  const stoppedInstances = Math.max(0, totalInstances - runningInstances - transitionalInstances);
  const totalClients = instances?.reduce((sum, item) => sum + item.status.connectedClients, 0) ?? 0;
  const refreshing = instancesRefreshing || metricsRefreshing;

  /**
   * 变更操作后立即刷新：usePolling.reload() 在已有在途轮询时会复用旧的在途 Promise
   * （可能早于本次变更发出），因此连续调用两次保证第二次拿到的是变更之后发出的新请求。
   */
  const refreshNow = useCallback(async () => {
    const refreshInstancesNow = async (): Promise<void> => {
      await reloadInstances();
      await reloadInstances();
    };
    const refreshMetricsNow = async (): Promise<void> => {
      await reloadMetrics();
      await reloadMetrics();
    };
    await Promise.all([refreshInstancesNow(), refreshMetricsNow()]);
  }, [reloadInstances, reloadMetrics]);

  const handleRefresh = () => {
    void Promise.all([reloadInstances(), reloadMetrics()]);
  };

  const handleQuickAction = async (instance: Instance, action: "start" | "stop") => {
    if (busy !== null) return;
    setActionError(null);
    setBusy({ id: instance.id, action });
    try {
      const updated =
        action === "start"
          ? await instancesApi.start(instance.id, csrfToken)
          : await instancesApi.stop(instance.id, csrfToken);
      toast.success(`实例「${updated.name}」已${action === "start" ? "启动" : "停止"}`);
      await refreshNow();
    } catch (err) {
      const label = action === "start" ? "启动实例" : "停止实例";
      setActionError({ message: describeInstanceError(err, label), details: getErrorDetails(err) });
      toast.error(`${label}失败：${getErrorMessage(err, "请稍后重试")}`);
      void refreshNow();
    } finally {
      setBusy(null);
    }
  };

  const metricsHint = (base: string): string => {
    if (metricsDisabled) return "指标已关闭（可在配置页启用）";
    if (enabledSnapshot === null) return metricsError !== null ? "指标加载失败，请重试" : "指标加载中…";
    return `${base} · 汇总周期 ${enabledSnapshot.intervalSeconds} 秒`;
  };

  const errorsTotal = enabledSnapshot !== null ? enabledSnapshot.totals.errors : 0;

  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">总览</h1>
          <p className="page-subtitle">查看实例运行状态、在线客户端与核心指标；默认每 5 秒自动刷新。</p>
        </div>
        <div className="page-actions">
          <span className={styles.refreshMeta}>
            最近更新：{instancesUpdatedAt !== null ? formatTime(instancesUpdatedAt) : "—"}
          </span>
          <label className={styles.autoRefreshLabel} htmlFor="overview-auto-refresh">
            <input
              id="overview-auto-refresh"
              type="checkbox"
              className={`checkbox ${styles.autoRefreshCheckbox}`}
              checked={autoRefresh}
              onChange={(event) => setAutoRefresh(event.target.checked)}
            />
            自动刷新（5 秒）
          </label>
          <button type="button" className="btn btn-secondary btn-sm" onClick={handleRefresh} disabled={refreshing}>
            {refreshing ? <Spinner size={14} decorative /> : <RefreshIcon />}
            <span>{refreshing ? "刷新中…" : "刷新"}</span>
          </button>
        </div>
      </div>

      {actionError ? (
        <ErrorBanner
          title="实例操作未完成"
          message={actionError.message}
          details={actionError.details}
          onRetry={() => {
            setActionError(null);
            void refreshNow();
          }}
          retryLabel="刷新数据"
          onDismiss={() => setActionError(null)}
        />
      ) : null}

      {metricsDisabled ? (
        <div className="alert alert-info" role="status">
          <div className="alert-content">
            <p className="alert-title">指标已关闭</p>
            <p className="alert-text">
              服务端当前关闭了指标采集（metricsEnabled=false），运行时长、请求与错误统计暂不可用；可在{" "}
              <Link href="/config">配置</Link> 页启用后恢复。
            </p>
          </div>
        </div>
      ) : null}

      {instancesError ? (
        <ErrorBanner
          title="实例列表加载失败"
          message={getErrorMessage(instancesError, "无法加载实例列表，请稍后重试")}
          details={getErrorDetails(instancesError)}
          onRetry={() => void reloadInstances()}
          retrying={instancesRefreshing}
        />
      ) : null}

      {metricsError ? (
        <ErrorBanner
          title="指标加载失败"
          message={getErrorMessage(metricsError, "无法加载指标快照，请稍后重试")}
          details={getErrorDetails(metricsError)}
          onRetry={() => void reloadMetrics()}
          retrying={metricsRefreshing}
        />
      ) : null}

      <div className="stat-grid">
        <StatCard
          label="实例总数"
          value={instances !== null ? formatInt(totalInstances) : "—"}
          hint={
            instances !== null
              ? `运行中 ${runningInstances} · 已停止 ${stoppedInstances}`
              : instancesLoading
                ? "加载中…"
                : "暂无数据"
          }
          icon={SERVER_ICON}
          tone="primary"
          loading={instancesLoading}
        />
        <StatCard
          label="运行中实例"
          value={instances !== null ? formatInt(runningInstances) : "—"}
          hint={
            instances !== null
              ? transitionalInstances > 0
                ? `启动中 / 停止中 ${transitionalInstances} 个`
                : "状态为 running 的实例数"
              : instancesLoading
                ? "加载中…"
                : "暂无数据"
          }
          icon={PLAY_ICON}
          tone="success"
          loading={instancesLoading}
        />
        <StatCard
          label="在线客户端"
          value={instances !== null ? formatInt(totalClients) : "—"}
          hint={
            instances !== null
              ? "各实例 connectedClients 之和"
              : instancesLoading
                ? "加载中…"
                : "暂无数据"
          }
          icon={USERS_ICON}
          tone="info"
          loading={instancesLoading}
        />
        <StatCard
          label="服务运行时长"
          value={enabledSnapshot !== null ? formatDuration(enabledSnapshot.uptimeSeconds) : "—"}
          hint={metricsHint("来自指标快照 uptimeSeconds")}
          icon={CLOCK_ICON}
          tone="default"
          loading={metricsLoading}
        />
        <StatCard
          label="累计请求数"
          value={enabledSnapshot !== null ? formatInt(enabledSnapshot.totals["http.requests"]) : "—"}
          hint={metricsHint("http.requests 累计值")}
          icon={ACTIVITY_ICON}
          tone="default"
          loading={metricsLoading}
        />
        <StatCard
          label="当前请求速率"
          value={
            enabledSnapshot !== null
              ? formatRate(enabledSnapshot.rates["http.requests@10s"], 2, " 次/秒")
              : "—"
          }
          hint={metricsHint("10 秒窗口平均")}
          icon={GAUGE_ICON}
          tone="info"
          loading={metricsLoading}
        />
        <StatCard
          label="错误数"
          value={enabledSnapshot !== null ? formatInt(errorsTotal) : "—"}
          hint={
            enabledSnapshot !== null
              ? `失败请求 ${formatInt(enabledSnapshot.totals["requests.failed"])} 次 · errors 累计`
              : metricsHint("errors 累计值")
          }
          icon={ALERT_ICON}
          tone={enabledSnapshot !== null && errorsTotal > 0 ? "danger" : "default"}
          loading={metricsLoading}
        />
      </div>

      <section className="card" aria-labelledby="overview-instances-title">
        <div className="card-header">
          <div>
            <h2 className="card-title" id="overview-instances-title">实例概览</h2>
            <p className="card-subtitle">名称、端口、状态、在线客户端与最近错误；可直接启动 / 停止实例。</p>
          </div>
          <Link href="/instances" className="btn btn-secondary btn-sm">
            管理全部实例
          </Link>
        </div>

        {instancesLoading && instances === null ? (
          <div className={styles.loadingBox}>
            <Spinner size={24} label="正在加载实例列表…" />
          </div>
        ) : instances === null ? (
          <div className={styles.loadingBox}>
            <p className="muted">实例列表暂不可用，请点击上方「刷新」重试。</p>
          </div>
        ) : instances.length === 0 ? (
          <div className="card-body">
            <div className="empty-state">
              <span className="empty-state-icon" aria-hidden="true">
                <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" focusable="false">
                  <rect x="3" y="4" width="18" height="7" rx="2" />
                  <rect x="3" y="13" width="18" height="7" rx="2" />
                  <line x1="7" y1="7.5" x2="7.02" y2="7.5" />
                  <line x1="7" y1="16.5" x2="7.02" y2="16.5" />
                </svg>
              </span>
              <p className="empty-state-title">暂无实例</p>
              <p className="empty-state-text">
                还没有配置任何代理或隧道实例。前往实例管理创建第一个实例并启动，即可在此查看状态、连接数与指标。
              </p>
              <div className={styles.emptyActions}>
                <Link href="/instances" className="btn btn-primary btn-sm">
                  前往实例管理创建
                </Link>
              </div>
            </div>
          </div>
        ) : (
          <div className="card-body">
            <div className="table-wrap">
              <table className="table">
                <caption className="sr-only">
                  实例概览：名称、端口、状态、在线客户端、最近错误与快捷启停操作
                </caption>
                <thead>
                  <tr>
                    <th scope="col">名称</th>
                    <th scope="col">端口</th>
                    <th scope="col">状态</th>
                    <th scope="col">在线客户端</th>
                    <th scope="col">最近错误</th>
                    <th scope="col">操作</th>
                  </tr>
                </thead>
                <tbody>
                  {instances.map((instance) => {
                    const state = instance.status.state;
                    const pendingAction = busy?.id === instance.id ? busy.action : null;
                    const isStarting = state === "starting" || pendingAction === "start";
                    const isStopping = state === "stopping" || pendingAction === "stop";
                    const showStop = state === "running" || state === "stopping" || pendingAction === "stop";
                    const anyBusy = busy !== null;
                    return (
                      <tr key={instance.id}>
                        <td>
                          <div className={styles.nameCell}>{instance.name}</div>
                          <div className={styles.subText}>
                            {shortenId(instance.id)} · {formatInstanceTarget(instance)}
                          </div>
                        </td>
                        <td>
                          <div className={styles.portLine}>
                            <span className={styles.portTag}>代理</span>
                            <span className="mono">{instance.proxyPort}</span>
                          </div>
                          <div className={styles.portLine}>
                            <span className={styles.portTag}>隧道</span>
                            <span className="mono">{instance.tunnelPort}</span>
                          </div>
                        </td>
                        <td>
                          <StatusBadge tone={instanceStateTone(state)} dot>
                            {instanceStateLabel(state)}
                          </StatusBadge>
                        </td>
                        <td>
                          <span className={styles.clientCount}>{formatInt(instance.status.connectedClients)}</span>
                        </td>
                        <td>
                          {instance.status.lastError ? (
                            <span className={styles.lastError} title={instance.status.lastError}>
                              {instance.status.lastError}
                            </span>
                          ) : (
                            <span className="muted">—</span>
                          )}
                        </td>
                        <td>
                          <div className={styles.actions}>
                            {showStop ? (
                              isStopping ? (
                                <button type="button" className="btn btn-sm btn-secondary" disabled>
                                  <Spinner size={12} decorative />
                                  <span>停止中…</span>
                                </button>
                              ) : (
                                <button
                                  type="button"
                                  className="btn btn-sm btn-secondary"
                                  onClick={() => void handleQuickAction(instance, "stop")}
                                  disabled={anyBusy}
                                >
                                  停止
                                </button>
                              )
                            ) : isStarting ? (
                              <button type="button" className="btn btn-sm btn-secondary" disabled>
                                <Spinner size={12} decorative />
                                <span>启动中…</span>
                              </button>
                            ) : (
                              <button
                                type="button"
                                className="btn btn-sm btn-secondary"
                                onClick={() => void handleQuickAction(instance, "start")}
                                disabled={anyBusy}
                              >
                                启动
                              </button>
                            )}
                            <Link href="/instances" className="btn btn-sm btn-ghost">
                              详情
                            </Link>
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </section>
    </div>
  );
}