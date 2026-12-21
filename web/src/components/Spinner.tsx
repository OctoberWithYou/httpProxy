import type { ReactNode } from "react";

export interface SpinnerProps {
  /** 图标边长（像素）。默认 16。 */
  size?: number;
  /** 可读文案；默认「加载中」。仅装饰（外层已有文字）时配合 `decorative`。 */
  label?: string;
  className?: string;
  /** 仅显示旋转图标并对辅助技术隐藏（用于按钮内等已有可读文本的场景）。 */
  decorative?: boolean;
}

/** 轻量加载指示器（内联 SVG + CSS 动画，无外部资源）。 */
export function Spinner({ size = 16, label = "加载中", className, decorative = false }: SpinnerProps): ReactNode {
  const classes = ["spinner-wrap", className].filter(Boolean).join(" ");
  return (
    <span
      className={classes}
      role={decorative ? undefined : "status"}
      aria-label={decorative ? undefined : label}
      aria-hidden={decorative ? true : undefined}
    >
      <svg className="spinner" width={size} height={size} viewBox="0 0 24 24" fill="none" aria-hidden="true" focusable="false">
        <circle cx="12" cy="12" r="9.5" stroke="currentColor" strokeOpacity="0.22" strokeWidth="3" />
        <path d="M21.5 12a9.5 9.5 0 0 0-9.5-9.5" stroke="currentColor" strokeWidth="3" strokeLinecap="round" />
      </svg>
      {!decorative && label ? <span className="spinner-label">{label}</span> : null}
    </span>
  );
}