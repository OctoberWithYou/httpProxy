"use client";

import type { ReactNode } from "react";
import { CopyButton } from "@/components/CopyButton";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { formatInt, instanceStateLabel, instanceStateTone, shortenId } from "@/lib/format";
import type { Instance } from "@/lib/types";
import { formatInstanceTarget } from "./instancePresentation";
import styles from "./instance.module.css";

/** 实例行内操作类型（与页面级 busy 状态共用）。 */
export type InstanceRowAction = "start" | "stop" | "delete";

/** 当前正在执行的实例操作；用于禁用重复点击并在对应按钮上显示 loading。 */
export interface InstanceBusyState {
  id: string;
  action: InstanceRowAction;
}

export interface InstanceTableProps {
  instances: Instance[];
  /** 正在执行的操作（同一时刻仅允许一个行内状态变更操作）。 */
  busy: InstanceBusyState | null;
  /** 当前展开令牌面板的实例 id。 */
  tokenTargetId: string | null;
  onStart(instance: Instance): void;
  onStop(instance: Instance): void;
  onEdit(instance: Instance): void;
  onDelete(instance: Instance): void;
  onToggleTokens(instance: Instance): void;
}

/**
 * 实例管理页表格：名称、ID（短显示 + 复制完整值）、代理/隧道端口、目标、状态、在线客户端与操作。
 * 纯展示 + 回调，不直接请求 API。
 */
export function InstanceTable({
  instances,
  busy,
  tokenTargetId,
  onStart,
  onStop,
  onEdit,
  onDelete,
  onToggleTokens,
}: InstanceTableProps): ReactNode {
  const anyBusy = busy !== null;

  return (
    <div className="table-wrap">
      <table className="table">
        <caption className="sr-only">
          实例列表：名称、ID、代理端口、隧道端口、目标、状态、在线客户端与操作
        </caption>
        <thead>
          <tr>
            <th scope="col">名称</th>
            <th scope="col">ID</th>
            <th scope="col">代理端口</th>
            <th scope="col">隧道端口</th>
            <th scope="col">目标</th>
            <th scope="col">状态</th>
            <th scope="col">在线客户端</th>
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
            const isStopped = state === "stopped";
            const deleteDisabled = anyBusy || !isStopped;
            const deleteTitle = !isStopped ? "需先停止实例" : "删除实例";
            const tokenOpen = tokenTargetId === instance.id;
            const targetText = formatInstanceTarget(instance);

            return (
              <tr key={instance.id}>
                <td>
                  <div className={styles.nameCell}>{instance.name}</div>
                  <div className={styles.subText}>
                    期望状态：{instance.desiredState === "running" ? "运行中" : "已停止"}
                  </div>
                </td>
                <td>
                  <div className={styles.idCell}>
                    <span className={`mono ${styles.shortId}`} title={instance.id}>
                      {shortenId(instance.id)}
                    </span>
                    <CopyButton text={instance.id} label="复制" title="复制完整实例 ID" />
                  </div>
                </td>
                <td>
                  <span className="mono">{instance.proxyPort}</span>
                </td>
                <td>
                  <span className="mono">{instance.tunnelPort}</span>
                </td>
                <td>
                  <span className={styles.targetCell} title={targetText}>
                    {targetText}
                  </span>
                </td>
                <td>
                  <div className={styles.statusCell}>
                    <StatusBadge tone={instanceStateTone(state)} dot>
                      {instanceStateLabel(state)}
                    </StatusBadge>
                    {instance.status.lastError ? (
                      <span className={styles.statusError} title={instance.status.lastError}>
                        {instance.status.lastError}
                      </span>
                    ) : null}
                  </div>
                </td>
                <td>
                  <span className={styles.clientCount}>{formatInt(instance.status.connectedClients)}</span>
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
                          onClick={() => onStop(instance)}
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
                        onClick={() => onStart(instance)}
                        disabled={anyBusy}
                      >
                        启动
                      </button>
                    )}
                    <button
                      type="button"
                      className="btn btn-sm btn-secondary"
                      onClick={() => onEdit(instance)}
                      disabled={anyBusy}
                    >
                      编辑
                    </button>
                    <button
                      type="button"
                      className={`btn btn-sm btn-secondary${tokenOpen ? ` ${styles.tokenButtonActive}` : ""}`}
                      onClick={() => onToggleTokens(instance)}
                      disabled={anyBusy}
                      aria-expanded={tokenOpen}
                    >
                      {tokenOpen ? "收起令牌" : "令牌"}
                    </button>
                    <span className={styles.deleteWrap} title={!isStopped ? "需先停止实例" : undefined}>
                      <button
                        type="button"
                        className={`btn btn-sm btn-secondary ${styles.dangerGhost}`}
                        onClick={() => onDelete(instance)}
                        disabled={deleteDisabled}
                        title={deleteTitle}
                      >
                        删除
                      </button>
                    </span>
                  </div>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}