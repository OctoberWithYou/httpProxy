import type { ReactNode } from "react";
import type { BadgeTone } from "@/lib/types";

export interface StatusBadgeProps {
  children: ReactNode;
  /** 色调，默认 neutral。 */
  tone?: BadgeTone;
  /** 是否在前方显示状态圆点。 */
  dot?: boolean;
  className?: string;
  title?: string;
}

/**
 * 通用状态徽标。
 *
 * 常配合 `format.ts` 的映射函数使用，例如：
 * `<StatusBadge tone={instanceStateTone(state)} dot>{instanceStateLabel(state)}</StatusBadge>`。
 */
export function StatusBadge({ children, tone = "neutral", dot = false, className, title }: StatusBadgeProps): ReactNode {
  const classes = ["badge", `badge-${tone}`, className].filter(Boolean).join(" ");
  return (
    <span className={classes} title={title}>
      {dot ? <span className="badge-dot" aria-hidden="true" /> : null}
      {children}
    </span>
  );
}