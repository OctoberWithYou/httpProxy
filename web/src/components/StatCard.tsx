import type { ReactNode } from "react";
import styles from "./instance/statCard.module.css";

/** 统计卡色调。 */
export type StatCardTone = "default" | "primary" | "success" | "warning" | "danger" | "info";

export interface StatCardProps {
  /** 指标名称（中文）。 */
  label: string;
  /** 指标值（已格式化文本或节点）。 */
  value: ReactNode;
  /** 辅助说明（来源、窗口、状态等）。 */
  hint?: ReactNode;
  /** 图标（内联 SVG；装饰性，aria-hidden）。 */
  icon?: ReactNode;
  /** 色调，默认 default。 */
  tone?: StatCardTone;
  /** 加载中：值区域使用弱化占位样式。 */
  loading?: boolean;
  className?: string;
}

/**
 * 总览统计卡（纯展示组件，不请求数据）。WP-FE-1 新增。
 * 样式为组件级 CSS Module，位于 `components/instance/statCard.module.css`（FE-1 inScope 仅允许新增该目录下样式）。
 */
export function StatCard({
  label,
  value,
  hint,
  icon,
  tone = "default",
  loading = false,
  className,
}: StatCardProps): ReactNode {
  const classes = [styles.card, styles[tone], loading ? styles.loading : "", className].filter(Boolean).join(" ");
  return (
    <div className={classes} aria-busy={loading || undefined}>
      <div className={styles.top}>
        <span className={styles.label}>{label}</span>
        {icon ? (
          <span className={styles.icon} aria-hidden="true">
            {icon}
          </span>
        ) : null}
      </div>
      <div className={styles.value}>{value}</div>
      {hint ? <div className={styles.hint}>{hint}</div> : null}
    </div>
  );
}