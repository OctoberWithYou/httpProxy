"use client";

import { useCallback, useEffect, useId, useRef, useSyncExternalStore, type MouseEvent as ReactMouseEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Spinner } from "./Spinner";

export interface ConfirmDialogProps {
  /** 是否打开。关闭时组件不渲染任何内容。 */
  open: boolean;
  /** 对话框标题（同时作为可访问名称）。 */
  title: string;
  /** 说明文案（可读中文）。 */
  message?: ReactNode;
  /** 额外内容（如补充说明、风险提示）。 */
  children?: ReactNode;
  confirmLabel?: string;
  cancelLabel?: string;
  /** 确认按钮色调：危险操作（删除 / 轮换令牌）用 danger。 */
  tone?: "primary" | "danger";
  /** 确认操作进行中：按钮禁用、显示「处理中…」，Esc / 遮罩点击不再关闭。 */
  loading?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

const FOCUSABLE_SELECTOR = [
  "button:not([disabled])",
  "[href]",
  "input:not([disabled])",
  "select:not([disabled])",
  "textarea:not([disabled])",
  '[tabindex]:not([tabindex="-1"])',
].join(",");

// Portal 只能渲染到真实 DOM：用 useSyncExternalStore 在 SSR/水合阶段返回 false、
// 客户端返回 true（官方推荐的“是否已挂载到客户端”判定方式），避免在 effect 中 setState 触发级联渲染。
function subscribeNoop(): () => void {
  return () => {
    // 快照是常量，无需订阅外部数据源；返回的空清理函数仅满足 useSyncExternalStore 接口。
  };
}

const getClientSnapshot = (): boolean => true;
const getServerSnapshot = (): boolean => false;

function useIsClient(): boolean {
  return useSyncExternalStore(subscribeNoop, getClientSnapshot, getServerSnapshot);
}

/**
 * 二次确认对话框：Portal 渲染到 body；打开时聚焦对话框，Tab 循环焦点，
 * Esc / 点击遮罩取消，关闭后恢复原先焦点；`loading` 期间锁定交互。
 */
export function ConfirmDialog({
  open,
  title,
  message,
  children,
  confirmLabel = "确认",
  cancelLabel = "取消",
  tone = "primary",
  loading = false,
  onConfirm,
  onCancel,
}: ConfirmDialogProps): ReactNode {
  const isClient = useIsClient();
  const titleId = useId();
  const bodyId = useId();
  const dialogRef = useRef<HTMLDivElement | null>(null);
  const previousFocusRef = useRef<Element | null>(null);

  // 打开时记录原焦点并把焦点移入对话框；关闭 / 卸载时恢复。
  useEffect(() => {
    if (!open || !isClient) return;
    previousFocusRef.current = document.activeElement;
    const dialog = dialogRef.current;
    if (dialog) {
      dialog.focus({ preventScroll: true });
    }
    return () => {
      const previous = previousFocusRef.current;
      previousFocusRef.current = null;
      if (previous instanceof HTMLElement && previous.isConnected) {
        previous.focus({ preventScroll: true });
      }
    };
  }, [open, isClient]);

  // 锁定背景滚动。
  useEffect(() => {
    if (!open || !isClient) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = "hidden";
    return () => {
      document.body.style.overflow = previousOverflow;
    };
  }, [open, isClient]);

  // 键盘：Esc 取消；Tab 在对话框内循环。
  useEffect(() => {
    if (!open || !isClient) return;
    const handleKeyDown = (event: KeyboardEvent) => {
      const dialog = dialogRef.current;
      if (!dialog) return;

      if (event.key === "Escape") {
        event.preventDefault();
        if (!loading) onCancel();
        return;
      }

      if (event.key !== "Tab") return;
      const focusable = Array.from(dialog.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
      if (focusable.length === 0) {
        event.preventDefault();
        dialog.focus({ preventScroll: true });
        return;
      }
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      if (!first || !last) {
        event.preventDefault();
        dialog.focus({ preventScroll: true });
        return;
      }
      const active = document.activeElement;
      const inside = active instanceof Node && dialog.contains(active);
      if (event.shiftKey) {
        if (!inside || active === first || active === dialog) {
          event.preventDefault();
          last.focus();
        }
      } else if (!inside || active === last) {
        event.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", handleKeyDown, true);
    return () => document.removeEventListener("keydown", handleKeyDown, true);
  }, [open, isClient, loading, onCancel]);

  const handleOverlayMouseDown = useCallback(
    (event: ReactMouseEvent<HTMLDivElement>) => {
      if (event.target === event.currentTarget && !loading) onCancel();
    },
    [loading, onCancel],
  );

  if (!open || !isClient) return null;

  const dialog = (
    <div className="modal-overlay" onMouseDown={handleOverlayMouseDown}>
      <div
        ref={dialogRef}
        className="modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        aria-describedby={bodyId}
        aria-busy={loading || undefined}
        tabIndex={-1}
      >
        <h2 id={titleId} className="modal-title">
          {title}
        </h2>
        <div id={bodyId} className="modal-body">
          {message ? <div className="modal-message">{message}</div> : null}
          {children}
        </div>
        <div className="modal-actions">
          <button type="button" className="btn btn-secondary" onClick={onCancel} disabled={loading}>
            {cancelLabel}
          </button>
          <button
            type="button"
            className={tone === "danger" ? "btn btn-danger" : "btn btn-primary"}
            onClick={onConfirm}
            disabled={loading}
          >
            {loading ? (
              <>
                <Spinner size={14} decorative />
                <span>处理中…</span>
              </>
            ) : (
              confirmLabel
            )}
          </button>
        </div>
      </div>
    </div>
  );

  return createPortal(dialog, document.body);
}
