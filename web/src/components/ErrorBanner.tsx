"use client";

import type { ReactNode } from "react";
import type { ErrorDetail } from "@/lib/types";

export interface ErrorBannerProps {
  /** 主要错误文案（可读中文）。 */
  message: ReactNode;
  /** 标题，默认「操作失败」；页面加载失败可传「加载失败」。 */
  title?: string;
  /** 字段级错误明细（通常来自 `getErrorDetails(error)`）。 */
  details?: ErrorDetail[];
  /** 提供后显示重试按钮。 */
  onRetry?: () => void;
  retryLabel?: string;
  /** 重试请求进行中（按钮禁用并显示「重试中…」）。 */
  retrying?: boolean;
  /** 提供后显示关闭按钮。 */
  onDismiss?: () => void;
  className?: string;
}

/** 非阻塞错误提示条：可读中文错误 + 可选字段明细 + 重试入口。 */
export function ErrorBanner({
  message,
  title = "操作失败",
  details,
  onRetry,
  retryLabel = "重试",
  retrying = false,
  onDismiss,
  className,
}: ErrorBannerProps): ReactNode {
  return (
    <div className={["error-banner", className].filter(Boolean).join(" ")} role="alert">
      <svg className="error-banner-icon" width="18" height="18" viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
        <circle cx="12" cy="12" r="9" stroke="currentColor" strokeWidth="1.8" />
        <line x1="12" y1="7.5" x2="12" y2="13" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" />
        <circle cx="12" cy="16.4" r="1.1" fill="currentColor" />
      </svg>
      <div className="error-banner-content">
        {title ? <p className="error-banner-title">{title}</p> : null}
        <div className="error-banner-message">{message}</div>
        {details && details.length > 0 ? (
          <ul className="error-banner-details">
            {details.map((detail, index) => (
              <li key={`${detail.field}-${index}`}>
                {detail.field ? <span className="mono">{detail.field}</span> : null}
                {detail.field && detail.message ? "：" : null}
                {detail.message}
              </li>
            ))}
          </ul>
        ) : null}
        {onRetry ? (
          <div className="error-banner-actions">
            <button type="button" className="btn btn-sm btn-secondary" onClick={onRetry} disabled={retrying}>
              {retrying ? "重试中…" : retryLabel}
            </button>
          </div>
        ) : null}
      </div>
      {onDismiss ? (
        <button type="button" className="error-banner-dismiss" onClick={onDismiss} aria-label="关闭错误提示">
          ×
        </button>
      ) : null}
    </div>
  );
}