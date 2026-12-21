"use client";

import { useCallback, useId, useRef, useState, type ReactNode } from "react";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { CopyButton } from "@/components/CopyButton";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatusBadge } from "@/components/StatusBadge";
import { useToast } from "@/components/Toast";
import { getErrorDetails, getErrorMessage, instancesApi } from "@/lib/api";
import { instanceStateLabel, instanceStateTone } from "@/lib/format";
import type { Instance } from "@/lib/types";
import { describeInstanceError } from "./instancePresentation";
import styles from "./instance.module.css";

export interface TokenPanelProps {
  /** 当前要展示令牌的实例（来自实例列表的实时数据）；切换实例时由父组件以 key 重新挂载。 */
  instance: Instance;
  csrfToken: string | null;
  /** 关闭令牌面板。 */
  onClose(): void;
  /** 令牌轮换成功后回调（父组件据此 Toast 并立即刷新列表）；可返回 Promise。 */
  onRotated(updated: Instance): void | Promise<void>;
}

/**
 * 构造客户端启动命令示例：包含当前实例的真实 tunnelPort 与 tunnelToken，
 * `--server-host` 用占位符提示替换为客户端可达地址，并给出 `--tls-ca`（推荐）与 `--insecure`（仅测试）提示。
 */
export function buildClientCommand(instance: Pick<Instance, "tunnelPort" | "tunnelToken">): string {
  return `httpx-client.exe --server-host <服务器地址> --server-port ${instance.tunnelPort} --token ${instance.tunnelToken} --tls-ca <CA证书路径>`;
}

/**
 * 客户端接入令牌面板（WP-FE-1）：
 * - 等宽展示完整 tunnelToken 与客户端命令示例（均可复制，复制失败有降级提示）。
 * - 「重新生成令牌」经二次确认后调用 `POST /api/instances/{id}/token/rotate`，成功后立即显示新令牌并提示旧令牌失效 / 旧客户端断开。
 * - 轮换失败显示可读错误条（可重试）与错误 Toast。
 *
 * 令牌只保存在组件内存与 props 中，不写入任何持久化存储，也不输出到 console。
 */
export function TokenPanel({ instance, csrfToken, onClose, onRotated }: TokenPanelProps): ReactNode {
  const toast = useToast();
  const titleId = useId();
  /** 轮换后、父组件刷新 props 前的本地令牌覆盖：仅当 props 仍等于轮换前令牌时生效。 */
  const [tokenOverride, setTokenOverride] = useState<{ localToken: string; fromPropToken: string } | null>(null);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [rotating, setRotating] = useState(false);
  const rotatingRef = useRef(false);
  const [rotateError, setRotateError] = useState<unknown | null>(null);
  const [rotationNote, setRotationNote] = useState<string | null>(null);

  const shownToken =
    tokenOverride !== null && instance.tunnelToken === tokenOverride.fromPropToken
      ? tokenOverride.localToken
      : instance.tunnelToken;
  const command = buildClientCommand({ tunnelPort: instance.tunnelPort, tunnelToken: shownToken });

  const openConfirm = useCallback(() => {
    setRotateError(null);
    setConfirmOpen(true);
  }, []);

  const handleRotate = useCallback(async () => {
    if (rotatingRef.current) return;
    rotatingRef.current = true;
    setRotating(true);
    setRotateError(null);
    // 记录轮换请求发出时 props 中的令牌：父组件刷新回来后（props 变为新令牌）自动改用 props 值，
    // 从而同时支持“立即显示新令牌”和“外部（如编辑表单）更新令牌后以 props 为准”。
    const fromPropToken = instance.tunnelToken;
    try {
      const updated = await instancesApi.rotateToken(instance.id, csrfToken);
      setTokenOverride({ localToken: updated.tunnelToken, fromPropToken });
      setConfirmOpen(false);
      setRotationNote(
        "新的令牌已生效：旧令牌已立即失效，已连接的旧客户端已被服务端断开；请使用新令牌重新启动客户端。",
      );
      toast.success(`实例「${instance.name}」的令牌已重新生成，旧客户端将断开连接`);
      await onRotated(updated);
    } catch (error) {
      setConfirmOpen(false);
      setRotateError(error);
      toast.error(`重新生成令牌失败：${getErrorMessage(error, "请稍后重试")}`);
    } finally {
      rotatingRef.current = false;
      setRotating(false);
    }
  }, [csrfToken, instance.id, instance.name, instance.tunnelToken, onRotated, toast]);

  return (
    <section className={styles.tokenPanel} aria-labelledby={titleId}>
      <div className={styles.tokenHeader}>
        <div className={styles.tokenHeading}>
          <h2 id={titleId} className={styles.tokenTitle}>
            客户端接入令牌 · {instance.name}
          </h2>
          <p className={styles.tokenSubtitle}>
            以下内容仅登录后可见；请通过安全渠道交给客户端运维人员，勿写入日志、截图或公共存储。
          </p>
        </div>
        <button type="button" className="btn btn-sm btn-secondary" onClick={onClose} disabled={rotating}>
          关闭面板
        </button>
      </div>

      {rotateError ? (
        <ErrorBanner
          title="令牌轮换失败"
          message={describeInstanceError(rotateError, "重新生成令牌")}
          details={getErrorDetails(rotateError)}
          onRetry={openConfirm}
          retryLabel="重试"
          onDismiss={() => setRotateError(null)}
        />
      ) : null}

      {rotationNote ? (
        <div className="alert alert-success" role="status">
          <span className="alert-icon" aria-hidden="true">
            <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" focusable="false">
              <circle cx="12" cy="12" r="9" />
              <polyline points="8 12.3 11 15.2 16 9.6" />
            </svg>
          </span>
          <div className="alert-content">
            <p className="alert-title">令牌已更新</p>
            <p className="alert-text">{rotationNote}</p>
          </div>
        </div>
      ) : null}

      <div>
        <div className={styles.tokenSectionLabel}>当前隧道令牌（tunnelToken）</div>
        <div className={styles.tokenRow}>
          <div className={styles.tokenMain}>
            <code className={styles.tokenValue} data-testid="tunnel-token-value">
              {shownToken}
            </code>
          </div>
          <CopyButton text={shownToken} label="复制令牌" title="复制完整隧道令牌" />
        </div>
        <div className={styles.tokenMeta}>
          <span>
            隧道端口：<span className="mono">{instance.tunnelPort}</span>
          </span>
          <span aria-hidden="true">·</span>
          <StatusBadge tone={instanceStateTone(instance.status.state)} dot>
            {instanceStateLabel(instance.status.state)}
          </StatusBadge>
          <span aria-hidden="true">·</span>
          <span>
            实例 ID：<span className="mono">{instance.id}</span>
          </span>
        </div>
      </div>

      <div>
        <div className={styles.tokenSectionLabel}>客户端启动命令示例</div>
        <div className={styles.tokenRow}>
          <div className={styles.tokenMain}>
            <pre className={styles.commandBlock} data-testid="client-command-example">
              <code>{command}</code>
            </pre>
          </div>
          <CopyButton text={command} label="复制命令" title="复制客户端启动命令" />
        </div>
      </div>

      <ul className={styles.hintList}>
        <li>
          将 <code>&lt;服务器地址&gt;</code> 替换为客户端可达的管理服务端主机名或 IP；<code>--server-port</code> 与{" "}
          <code>--token</code> 已填入当前实例的隧道端口与令牌。
        </li>
        <li>
          正式证书或自有 CA：使用 <code>--tls-ca &lt;CA证书路径&gt;</code> 指定信任的 PEM CA 证书（推荐，仍校验证书与主机名）。
        </li>
        <li>
          自签证书 / 测试环境：可改用 <code>--insecure</code> 跳过服务端证书校验（不安全，仅测试用，客户端启动时会输出警告）。
        </li>
        <li>
          也可通过环境变量 <code>HTTPPROXY_TUNNEL_TOKEN</code> 传入令牌并省略 <code>--token</code>，避免令牌出现在进程命令行中。
        </li>
        <li>客户端断开后实例不会退出：实例保持运行并等待新的客户端重新连接（无客户端时代理请求返回 503）。</li>
      </ul>

      <div className={styles.tokenFooter}>
        <p className={styles.tokenFooterHint}>
          重新生成令牌会立即作废旧令牌：已连接的客户端将被服务端断开，旧令牌的新连接会被拒绝，需要使用新令牌重启客户端。
        </p>
        <button type="button" className="btn btn-secondary" onClick={openConfirm} disabled={rotating}>
          {rotating ? (
            <Spinner size={14} decorative />
          ) : (
            <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
              <path d="M20 11a8 8 0 1 0-2.3 5.7" />
              <polyline points="20 4 20 11 13 11" />
            </svg>
          )}
          <span>{rotating ? "正在重新生成…" : "重新生成令牌"}</span>
        </button>
      </div>

      <ConfirmDialog
        open={confirmOpen}
        title="重新生成隧道令牌"
        message={`确定重新生成实例「${instance.name}」的隧道令牌吗？旧令牌会立即失效，已连接的客户端将被断开，需要使用新令牌重新连接。`}
        tone="danger"
        confirmLabel="确认重新生成"
        cancelLabel="取消"
        loading={rotating}
        onConfirm={() => void handleRotate()}
        onCancel={() => {
          if (!rotatingRef.current) setConfirmOpen(false);
        }}
      />
    </section>
  );
}
