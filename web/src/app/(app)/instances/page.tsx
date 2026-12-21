"use client";

import { useCallback, useMemo, useState, type ReactNode } from "react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { useToast } from "@/components/Toast";
import { InstanceForm } from "@/components/instance/InstanceForm";
import { InstanceTable, type InstanceBusyState } from "@/components/instance/InstanceTable";
import { TokenPanel } from "@/components/instance/TokenPanel";
import { describeInstanceError } from "@/components/instance/instancePresentation";
import styles from "@/components/instance/instance.module.css";
import { getErrorDetails, getErrorMessage, instancesApi } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { formatTime } from "@/lib/format";
import { usePolling } from "@/lib/polling";
import type { ErrorDetail, Instance, InstanceListResponse } from "@/lib/types";

type FormState = { mode: "create" } | { mode: "edit"; instance: Instance };

interface ActionError {
  message: string;
  details: ErrorDetail[];
}

function RefreshIcon(): ReactNode {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
      <path d="M20 11a8 8 0 1 0-2.3 5.7" />
      <polyline points="20 4 20 11 13 11" />
    </svg>
  );
}

function PlusIcon(): ReactNode {
  return (
    <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true" focusable="false">
      <line x1="12" y1="5" x2="12" y2="19" />
      <line x1="5" y1="12" x2="19" y2="12" />
    </svg>
  );
}

/**
 * 实例管理页（WP-FE-1，路由 `/instances`）。
 *
 * - 数据来自 `GET /api/instances`（usePolling：默认 5 秒自动刷新、可暂停、手动刷新防重入、失败保留旧数据）。
 * - 行内启动 / 停止 / 删除（仅 stopped，可二次确认）调用真实 API 后立即刷新列表并 Toast；
 *   失败显示可读错误条（含错误码与处置建议）并刷新以反映服务端状态 / lastError。
 * - 「新建实例 / 编辑」打开 InstanceForm 抽屉；「令牌」在列表下方展开 TokenPanel（完整令牌、客户端命令、轮换）。
 */
export default function InstancesPage(): ReactNode {
  const { csrfToken } = useAuth();
  const toast = useToast();
  const [autoRefresh, setAutoRefresh] = useState(true);
  const { data, error, loading, refreshing, lastUpdatedAt, reload } = usePolling<InstanceListResponse>(
    () => instancesApi.list(),
    [],
    5000,
    { enabled: autoRefresh },
  );

  const instances = data?.items ?? null;
  const runningCount = instances?.filter((item) => item.status.state === "running").length ?? 0;

  const [busy, setBusy] = useState<InstanceBusyState | null>(null);
  const [actionError, setActionError] = useState<ActionError | null>(null);
  const [formState, setFormState] = useState<FormState | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<Instance | null>(null);
  const [tokenTargetId, setTokenTargetId] = useState<string | null>(null);

  const selectedTokenInstance = useMemo(
    () =>
      tokenTargetId !== null && instances !== null
        ? instances.find((item) => item.id === tokenTargetId) ?? null
        : null,
    [instances, tokenTargetId],
  );

  const openCreateForm = useCallback(() => {
    setActionError(null);
    setFormState({ mode: "create" });
  }, []);

  const closeForm = useCallback(() => {
    setFormState(null);
  }, []);

  /**
   * 变更操作后立即刷新：usePolling.reload() 在已有在途轮询时会复用旧的在途 Promise
   * （可能早于本次变更发出），因此连续调用两次保证第二次拿到的是变更之后发出的新请求。
   */
  const refreshNow = useCallback(async () => {
    await reload();
    await reload();
  }, [reload]);

  const handleSaved = useCallback(
    async (saved: Instance, mode: "create" | "edit") => {
      setFormState(null);
      toast.success(mode === "create" ? `实例「${saved.name}」已创建` : `实例「${saved.name}」已保存修改`);
      await refreshNow();
    },
    [refreshNow, toast],
  );

  /** 启动 / 停止：提交期间 busy 防重复点击；成功后 Toast + 立即刷新；失败显示可读错误并刷新。 */
  const runToggleAction = async (instance: Instance, action: "start" | "stop") => {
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

  /** 删除仅允许 stopped：按钮已禁用，这里再兜底拦截并给出「需先停止实例」提示。 */
  const handleDeleteRequest = (instance: Instance) => {
    if (instance.status.state !== "stopped") {
      setActionError({
        message: `删除实例失败：实例「${instance.name}」正在运行（错误码：INSTANCE_RUNNING）。请先停止实例后再删除。`,
        details: [],
      });
      toast.error("需先停止实例后才能删除");
      return;
    }
    setActionError(null);
    setDeleteTarget(instance);
  };

  const handleDeleteConfirm = async () => {
    if (deleteTarget === null || busy !== null) return;
    const target = deleteTarget;
    setBusy({ id: target.id, action: "delete" });
    setActionError(null);
    try {
      await instancesApi.remove(target.id, csrfToken);
      toast.success(`实例「${target.name}」已删除`);
      setDeleteTarget(null);
      setFormState((current) =>
        current !== null && current.mode === "edit" && current.instance.id === target.id ? null : current,
      );
      setTokenTargetId((current) => (current === target.id ? null : current));
      await refreshNow();
    } catch (err) {
      setDeleteTarget(null);
      setActionError({ message: describeInstanceError(err, "删除实例"), details: getErrorDetails(err) });
      toast.error(`删除实例失败：${getErrorMessage(err, "请稍后重试")}`);
      void refreshNow();
    } finally {
      setBusy(null);
    }
  };

  const deleting = busy?.action === "delete";

  return (
    <div className="stack">
      <div className="page-header">
        <div className="page-heading">
          <h1 className="page-title">实例管理</h1>
          <p className="page-subtitle">
            创建、配置、启停与删除代理/隧道实例，查看并轮换客户端接入令牌；默认每 5 秒自动刷新。
          </p>
        </div>
        <div className="page-actions">
          <span className={styles.refreshMeta}>最近更新：{lastUpdatedAt !== null ? formatTime(lastUpdatedAt) : "—"}</span>
          <label className={styles.autoRefreshLabel} htmlFor="instances-auto-refresh">
            <input
              id="instances-auto-refresh"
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
            onClick={() => void reload()}
            disabled={refreshing}
          >
            {refreshing ? <Spinner size={14} decorative /> : <RefreshIcon />}
            <span>{refreshing ? "刷新中…" : "刷新"}</span>
          </button>
          <button type="button" className="btn btn-primary btn-sm" onClick={openCreateForm}>
            <PlusIcon />
            <span>新建实例</span>
          </button>
        </div>
      </div>

      {actionError ? (
        <ErrorBanner
          title="操作未完成"
          message={actionError.message}
          details={actionError.details}
          onRetry={() => {
            setActionError(null);
            void reload();
          }}
          retryLabel="刷新数据"
          onDismiss={() => setActionError(null)}
        />
      ) : null}

      {error ? (
        <ErrorBanner
          title="实例列表加载失败"
          message={getErrorMessage(error, "无法加载实例列表，请稍后重试")}
          details={getErrorDetails(error)}
          onRetry={() => void reload()}
          retrying={refreshing}
        />
      ) : null}

      <section className="card" aria-labelledby="instances-table-title">
        <div className="card-header">
          <div>
            <h2 className="card-title" id="instances-table-title">实例列表</h2>
            <p className="card-subtitle">
              {instances === null ? "正在加载实例数据…" : `共 ${instances.length} 个实例 · 运行中 ${runningCount} 个`}
            </p>
          </div>
        </div>

        {loading && instances === null ? (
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
                还没有配置任何代理或隧道实例。点击「新建实例」填写目标与端口，创建后即可启动并接入客户端。
              </p>
              <div className={styles.emptyActions}>
                <button type="button" className="btn btn-primary btn-sm" onClick={openCreateForm}>
                  新建实例
                </button>
              </div>
            </div>
          </div>
        ) : (
          <div className="card-body">
            <InstanceTable
              instances={instances}
              busy={busy}
              tokenTargetId={tokenTargetId}
              onStart={(instance) => void runToggleAction(instance, "start")}
              onStop={(instance) => void runToggleAction(instance, "stop")}
              onEdit={(instance) => {
                setActionError(null);
                setFormState({ mode: "edit", instance });
              }}
              onDelete={handleDeleteRequest}
              onToggleTokens={(instance) => setTokenTargetId((current) => (current === instance.id ? null : instance.id))}
            />
          </div>
        )}
      </section>

      {selectedTokenInstance ? (
        <TokenPanel
          key={selectedTokenInstance.id}
          instance={selectedTokenInstance}
          csrfToken={csrfToken}
          onClose={() => setTokenTargetId(null)}
          onRotated={() => refreshNow()}
        />
      ) : null}

      {formState !== null ? (
        formState.mode === "create" ? (
          <InstanceForm key="create" mode="create" csrfToken={csrfToken} onCancel={closeForm} onSaved={handleSaved} />
        ) : (
          <InstanceForm
            key={`edit-${formState.instance.id}`}
            mode="edit"
            initialInstance={formState.instance}
            csrfToken={csrfToken}
            onCancel={closeForm}
            onSaved={handleSaved}
          />
        )
      ) : null}

      <ConfirmDialog
        open={deleteTarget !== null}
        title="删除实例"
        message={
          deleteTarget !== null
            ? `确定删除实例「${deleteTarget.name}」吗？删除后该实例的配置与隧道令牌将无法恢复，正在使用其令牌的客户端也会断开。`
            : ""
        }
        tone="danger"
        confirmLabel="确认删除"
        cancelLabel="取消"
        loading={deleting}
        onConfirm={() => void handleDeleteConfirm()}
        onCancel={() => {
          if (!deleting) setDeleteTarget(null);
        }}
      />
    </div>
  );
}
