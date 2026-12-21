import type { ReactNode } from "react";
import { formatInt } from "@/lib/format";
import styles from "./metrics.module.css";

export interface SparklineProps {
  /** 序列值（旧 → 新）；非有限值或负值会被忽略。 */
  values: readonly number[];
  /** 图表的可访问名称（中文）。 */
  ariaLabel: string;
  /** 无数据时的占位文案。 */
  emptyHint?: string;
  /** viewBox 宽度（实际显示宽度由 CSS 100% 自适应）。 */
  width?: number;
  height?: number;
}

/**
 * 自研轻量 SVG 迷你折线图（无任何图表库依赖）：按最大值归一化到 viewBox，
 * 绘制面积 + 折线；空序列显示可见空态文案；`role="img"` + `<title>` 提供最新/峰值/样本数。
 */
export function Sparkline({
  values,
  ariaLabel,
  emptyHint = "暂无序列数据",
  width = 200,
  height = 44,
}: SparklineProps): ReactNode {
  const safeValues = values.filter((value) => Number.isFinite(value) && value >= 0);
  if (safeValues.length === 0) {
    return <div className={styles.sparklineEmpty}>{emptyHint}</div>;
  }

  const peak = Math.max(...safeValues);
  const latest = safeValues[safeValues.length - 1] ?? 0;
  const scaleMax = Math.max(peak, 1);
  const pad = 3;
  const innerWidth = width - pad * 2;
  const innerHeight = height - pad * 2;
  const denominator = Math.max(safeValues.length - 1, 1);
  const coords: Array<[number, number]> = safeValues.map((value, index) => [
    pad + (safeValues.length === 1 ? innerWidth / 2 : (index / denominator) * innerWidth),
    pad + innerHeight - (value / scaleMax) * innerHeight,
  ]);
  const first = coords[0];
  const last = coords[coords.length - 1];
  if (!first || !last) {
    return <div className={styles.sparklineEmpty}>{emptyHint}</div>;
  }

  const linePath = coords.map(([x, y], index) => `${index === 0 ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`).join(" ");
  const baseline = (pad + innerHeight).toFixed(1);
  const areaPath = `${linePath} L${last[0].toFixed(1)} ${baseline} L${first[0].toFixed(1)} ${baseline} Z`;

  return (
    <svg
      className={styles.sparkline}
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="none"
      role="img"
      aria-label={ariaLabel}
    >
      <title>{`${ariaLabel}：最新 ${formatInt(latest)}，峰值 ${formatInt(peak)}，样本 ${safeValues.length} 个`}</title>
      <path d={areaPath} className={styles.sparklineArea} />
      <path d={linePath} className={styles.sparklineLine} />
      {coords.length === 1 ? <circle cx={first[0]} cy={first[1]} r={2.6} className={styles.sparklineDot} /> : null}
    </svg>
  );
}