"use client";

import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from "react";

export type ToastKind = "success" | "error" | "info";

export interface ToastOptions {
  /** 默认 info；`success()` / `error()` / `info()` 已预设。 */
  kind?: ToastKind;
  /** 自动消失毫秒数；默认成功/信息 4500ms、错误 8000ms；传 0 表示不自动消失（仍需手动关闭）。 */
  durationMs?: number;
}

export interface ToastApi {
  /** 通用展示；返回 toast id（可用于 dismiss）。 */
  show(message: string, options?: ToastOptions): number;
  success(message: string, options?: Omit<ToastOptions, "kind">): number;
  error(message: string, options?: Omit<ToastOptions, "kind">): number;
  info(message: string, options?: Omit<ToastOptions, "kind">): number;
  dismiss(id: number): void;
}

interface ToastItem {
  id: number;
  kind: ToastKind;
  message: string;
}

const ToastContext = createContext<ToastApi | null>(null);

/** 获取 Toast API（需位于根布局的 `<ToastProvider>` 内）。 */
export function useToast(): ToastApi {
  const ctx = useContext(ToastContext);
  if (!ctx) throw new Error("useToast 必须在 <ToastProvider> 内使用");
  return ctx;
}

function ToastIcon({ kind }: { kind: ToastKind }): ReactNode {
  if (kind === "success") {
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
        <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.8" />
        <polyline points="8 12.3 11 15.2 16 9.6" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
      </svg>
    );
  }
  if (kind === "error") {
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
        <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.8" />
        <line x1="12" y1="7.5" x2="12" y2="13" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" />
        <circle cx="12" cy="16.4" r="1.1" fill="currentColor" />
      </svg>
    );
  }
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
      <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.8" />
      <line x1="12" y1="11" x2="12" y2="16.5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" />
      <circle cx="12" cy="7.8" r="1.1" fill="currentColor" />
    </svg>
  );
}

/**
 * 全局 Toast 容器（在根布局挂载一次）。
 * 页面通过 `const toast = useToast(); toast.success("已保存");` 使用。
 */
export function ToastProvider({ children }: { children: ReactNode }): ReactNode {
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const nextIdRef = useRef(1);
  const timersRef = useRef(new Map<number, ReturnType<typeof setTimeout>>());

  const dismiss = useCallback((id: number) => {
    const timer = timersRef.current.get(id);
    if (timer !== undefined) {
      clearTimeout(timer);
      timersRef.current.delete(id);
    }
    setToasts((previous) => previous.filter((item) => item.id !== id));
  }, []);

  const show = useCallback((message: string, options: ToastOptions = {}): number => {
    const kind = options.kind ?? "info";
    const durationMs = options.durationMs ?? (kind === "error" ? 8000 : 4500);
    const id = nextIdRef.current;
    nextIdRef.current += 1;

    setToasts((previous) => {
      const next = [...previous, { id, kind, message }];
      // 最多同时显示 4 条；被挤掉的最旧条目无需额外清理定时器（到点 dismiss 为空操作）。
      return next.length > 4 ? next.slice(next.length - 4) : next;
    });

    if (durationMs > 0) {
      const timer = setTimeout(() => {
        timersRef.current.delete(id);
        setToasts((previous) => previous.filter((item) => item.id !== id));
      }, durationMs);
      timersRef.current.set(id, timer);
    }
    return id;
  }, []);

  useEffect(() => {
    const timers = timersRef.current;
    return () => {
      for (const timer of timers.values()) clearTimeout(timer);
      timers.clear();
    };
  }, []);

  const api = useMemo<ToastApi>(
    () => ({
      show,
      success: (message, options) => show(message, { ...options, kind: "success" }),
      error: (message, options) => show(message, { ...options, kind: "error" }),
      info: (message, options) => show(message, { ...options, kind: "info" }),
      dismiss,
    }),
    [show, dismiss],
  );

  return (
    <ToastContext.Provider value={api}>
      {children}
      <div className="toast-viewport" aria-live="polite" aria-atomic="false">
        {toasts.map((toast) => (
          <div key={toast.id} className={`toast toast-${toast.kind}`} role={toast.kind === "error" ? "alert" : "status"}>
            <span className="toast-icon" aria-hidden="true">
              <ToastIcon kind={toast.kind} />
            </span>
            <span className="toast-message">{toast.message}</span>
            <button type="button" className="toast-close" onClick={() => dismiss(toast.id)} aria-label="关闭提示">
              ×
            </button>
          </div>
        ))}
      </div>
    </ToastContext.Provider>
  );
}