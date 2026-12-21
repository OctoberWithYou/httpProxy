"use client";

import { useCallback, useEffect, useRef, useState, type ReactNode } from "react";

export interface CopyButtonProps {
  /** 要复制的文本（如令牌、ID、客户端命令）。 */
  text: string;
  /** 按钮文案，默认「复制」。 */
  label?: string;
  /** 复制成功后的按钮文案，默认「已复制」。 */
  copiedLabel?: string;
  /** 复制失败时展示的降级提示文案。 */
  errorLabel?: string;
  className?: string;
  disabled?: boolean;
  title?: string;
}

type CopyState = "idle" | "copied" | "failed";

/**
 * 写入剪贴板：优先 `navigator.clipboard.writeText`（需安全上下文），
 * 失败或在非安全上下文下降级为隐藏 textarea + `document.execCommand("copy")`。
 */
async function writeClipboard(text: string): Promise<void> {
  if (typeof navigator !== "undefined" && navigator.clipboard && typeof navigator.clipboard.writeText === "function") {
    try {
      await navigator.clipboard.writeText(text);
      return;
    } catch {
      // 权限被拒 / 非聚焦文档等：继续尝试降级方案。
    }
  }
  if (typeof document === "undefined") throw new Error("clipboard unavailable");

  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.setAttribute("aria-hidden", "true");
  textarea.style.position = "fixed";
  textarea.style.top = "0";
  textarea.style.left = "-9999px";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);

  try {
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, textarea.value.length);
    const ok = document.execCommand("copy");
    if (!ok) throw new Error("copy command rejected");
  } finally {
    document.body.removeChild(textarea);
  }
}

function CopyIcon(): ReactNode {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
      <rect x="9" y="9" width="11" height="11" rx="2" stroke="currentColor" strokeWidth="1.8" />
      <path d="M5 15V6a2 2 0 0 1 2-2h8" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  );
}

function CheckIcon(): ReactNode {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
      <polyline points="4.5 12.5 9.5 17.5 19.5 6.5" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/**
 * 复制按钮：成功后在按钮上短暂显示「已复制」；失败时在按钮旁显示可见的降级提示
 * （请手动选择文本复制），不会静默失败。
 */
export function CopyButton({
  text,
  label = "复制",
  copiedLabel = "已复制",
  errorLabel = "复制失败，请手动选择文本复制",
  className,
  disabled = false,
  title,
}: CopyButtonProps): ReactNode {
  const [state, setState] = useState<CopyState>("idle");
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(
    () => () => {
      if (timerRef.current !== null) clearTimeout(timerRef.current);
    },
    [],
  );

  const scheduleReset = useCallback((delayMs: number) => {
    if (timerRef.current !== null) clearTimeout(timerRef.current);
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      setState("idle");
    }, delayMs);
  }, []);

  const handleClick = useCallback(async () => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    try {
      await writeClipboard(text);
      setState("copied");
      scheduleReset(2000);
    } catch {
      setState("failed");
      scheduleReset(5000);
    }
  }, [text, scheduleReset]);

  const isDisabled = disabled || text.length === 0;

  return (
    <span className={["copy-button-wrap", className].filter(Boolean).join(" ")}>
      <button
        type="button"
        className="btn btn-sm btn-secondary copy-button"
        onClick={() => void handleClick()}
        disabled={isDisabled}
        title={title ?? label}
      >
        {state === "copied" ? <CheckIcon /> : <CopyIcon />}
        <span>{state === "copied" ? copiedLabel : label}</span>
      </button>
      {state === "failed" ? (
        <span className="copy-button-feedback is-error" role="alert">
          {errorLabel}
        </span>
      ) : null}
    </span>
  );
}
