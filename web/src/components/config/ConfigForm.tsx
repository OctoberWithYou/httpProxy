"use client";

import { useCallback, useRef, useState, type ReactNode } from "react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { useToast } from "@/components/Toast";
import { configApi, getErrorDetails, getErrorMessage } from "@/lib/api";
import { useAuth } from "@/lib/auth";
import { usePolling } from "@/lib/polling";
import type { ConfigView } from "@/lib/types";
import { ConfigEditor } from "./ConfigEditor";
import { CONFIG_FIELD_META } from "./configModel";
import styles from "./config.module.css";

/**
 * 服务端配置页主体（WP-FE-2，路由 `/config`）。
 *
 * - 挂载时通过 usePolling 加载一次 `GET /api/config`（intervalMs=0：不轮询）；加载失败显示错误条与「重试加载」。
 * - 保存：ConfigEditor 仅 PATCH 变更字段 → 以 PATCH 返回视图作为最新视图立即刷新
 *   values/effective/pendingRestart，重新挂载编辑器（表单与新视图一致）并 Toast；同时展示保存提示与待重启提示。
 * - 「重新加载」：若表单有未保存修改，先 ConfirmDialog 确认放弃；成功后用最新 GET 视图重建编辑器并清除保存提示；
 *   失败保留当前视图与表单内容并显示错误条（可重试）。
 * - 「存在待重启生效的配置」告警由当前视图的 `pendingRestart` 驱动（刷新后仍存在，重启服务端后消失）。
 */
export function ConfigForm(): ReactNode {
  const { csrfToken } = useAuth();
  const toast = useToast();
  // 配置页不轮询：intervalMs=0 只做挂载时的一次 GET；手动刷新/保存后更新使用下方 latestView。
  const {
    data: polledView,
    error: pollError,
    loading: pollLoading,
  } = usePolling<ConfigView>(() => configApi.get(), [], 0, { pauseWhenHidden: false });

  const [latestView, setLatestView] = useState<ConfigView | null>(null);
  const [reloading, setReloading] = useState(false);
  const [reloadError, setReloadError] = useState<unknown | null>(null);
  const [editorKey, setEditorKey] = useState(0);
  const [dirty, setDirty] = useState(false);
  const [saveNotice, setSaveNotice] = useState<string | null>(null);
  const [reloadConfirmOpen, setReloadConfirmOpen] = useState(false);
  const reloadingRef = useRef(false);

  const view = latestView ?? polledView ?? null;
  const loadError = latestView !== null ? reloadError : (reloadError ?? pollError);
  // 首屏加载态：usePolling 的 loading = refreshing && data === null，首次 effect 执行前 refreshing 仍为 false，
  // 因此「尚无视图且尚无错误」也必须视为加载中，避免首帧闪现误导的「暂不可用」；手动重试期间同样显示加载态。
  // 首次加载失败时 pollError 非空且不在重试 → loading=false，保留 loadError 错误条（可重试）。
  const loading =
    view === null && (pollLoading || pollError === null || (reloading && latestView === null && polledView === null));

  const performReload = useCallback(async () => {
    if (reloadingRef.current) return;
    reloadingRef.current = true;
    setReloading(true);
    try {
      const data = await configApi.get();
      setLatestView(data);
      setReloadError(null);
      setEditorKey((key) => key + 1);
      setDirty(false);
      setSaveNotice(null);
      toast.info("已重新加载服务端配置");
    } catch (error) {
      setReloadError(error);
    } finally {
      reloadingRef.current = false;
      setReloading(false);
    }
  }, [toast]);

  const handleReloadClick = useCallback(() => {
    if (reloadingRef.current) return;
    if (dirty) setReloadConfirmOpen(true);
    else void performReload();
  }, [dirty, performReload]);

  const handleSaved = useCallback(
    (updated: ConfigView) => {
      setLatestView(updated);
      setReloadError(null);
      setEditorKey((key) => key + 1);
      setDirty(false);
      const pendingLabels = updated.pendingRestart.map((field) => CONFIG_FIELD_META[field].label);
      setSaveNotice(
        pendingLabels.length > 0
          ? `配置已保存。以下重启生效项的新值已写入配置，但需重启服务端后生效：${pendingLabels.join("、")}。`
          : "配置已保存；热生效项已立即生效（无待重启生效的变更）。",
      );
      toast.success("配置已保存");
    },
    [toast],
  );

  const pendingLabels = view !== null ? view.pendingRestart.map((field) => CONFIG_FIELD_META[field].label) : [];

  return (
    <div className="stack">
      {pendingLabels.length > 0 ? (
        <div className="alert alert-warning" role="status">
          <div className="alert-content">
            <p className="alert-title">存在待重启生效的配置</p>
            <p className="alert-text">
              以下配置项的新值已保存，但当前进程仍在使用旧生效值，需重启服务端后生效：{pendingLabels.join("、")}
              。重启服务端并重新打开本页后，本提示与对应「待重启生效」徽标会自动消失。
            </p>
          </div>
        </div>
      ) : null}

      {saveNotice !== null ? (
        <div className="alert alert-success" role="status">
          <div className="alert-content">
            <p className="alert-text">{saveNotice}</p>
          </div>
          <button type="button" className="btn btn-sm btn-ghost" onClick={() => setSaveNotice(null)}>
            关闭提示
          </button>
        </div>
      ) : null}

      {loadError !== null ? (
        <ErrorBanner
          title={view === null ? "配置加载失败" : "配置重新加载失败"}
          message={getErrorMessage(loadError, "无法加载服务端配置，请稍后重试")}
          details={getErrorDetails(loadError)}
          onRetry={() => void performReload()}
          retryLabel={view === null ? "重试加载" : "重试"}
          retrying={reloading}
        />
      ) : null}

      {loading ? (
        <div className={styles.loadingCard}>
          <Spinner size={24} label="正在加载服务端配置…" />
        </div>
      ) : view === null ? (
        <div className={styles.loadingCard}>
          <p className="muted">配置暂不可用，请点击上方「重试加载」。</p>
        </div>
      ) : (
        <ConfigEditor
          key={editorKey}
          view={view}
          csrfToken={csrfToken}
          onSaved={handleSaved}
          onDirtyChange={setDirty}
          onReloadClick={handleReloadClick}
          reloading={reloading}
        />
      )}

      <ConfirmDialog
        open={reloadConfirmOpen}
        title="放弃未保存的修改"
        message="重新加载会丢弃当前表单中尚未保存的修改，并读取服务端最新的配置值。确定继续吗？"
        tone="danger"
        confirmLabel="放弃修改并重新加载"
        cancelLabel="继续编辑"
        loading={reloading}
        onConfirm={() => {
          setReloadConfirmOpen(false);
          void performReload();
        }}
        onCancel={() => {
          if (!reloadingRef.current) setReloadConfirmOpen(false);
        }}
      />
    </div>
  );
}
