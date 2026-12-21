import type { ReactNode } from "react";
import { formatBytes, formatDateTime, formatInt, formatTime } from "@/lib/format";
import type { MetricsHistoryPoint, MetricsRange } from "@/lib/types";
import { METRICS_RANGE_LABELS, type TrendValueKind } from "./metricsModel";
import styles from "./metrics.module.css";

export interface TrendChartProps {
  /** 历史数据点（来自 `/api/metrics/history`，按 ts 升序；组件会再次按 ts 排序）。 */
  points: readonly MetricsHistoryPoint[];
  /** 时间范围（决定 X 轴时间格式与空态文案）。 */
  range: MetricsRange;
  /** 指标中文名称（用于可访问名称/空态说明）。 */
  label: string;
  /** count → 整数刻度；bytes → B/KB/MB/GB 刻度。 */
  kind: TrendValueKind;
}

const VIEW_WIDTH = 760;
const VIEW_HEIGHT = 260;
const MARGIN_LEFT = 64;
const MARGIN_RIGHT = 18;
const MARGIN_TOP = 16;
const MARGIN_BOTTOM = 34;

function formatTick(kind: TrendValueKind, value: number): string {
  return kind === "bytes" ? formatBytes(value) : formatInt(Math.round(value));
}

function formatXAxis(tsSeconds: number, range: MetricsRange): string {
  const ms = tsSeconds * 1000;
  return range === "24h" ? formatDateTime(ms).slice(5, 16) : formatTime(ms);
}

/**
 * 自研轻量 SVG 历史趋势折线图（无任何图表库依赖）：
 * - 面积 + 折线 + 5 条水平网格线 + Y 轴数值刻度（bytes 用 B/KB/MB/GB，计数用整数）+ 最多 5 个 X 轴本地时间刻度；
 * - 数据点 ≤48 个时绘制圆点并在 `<title>` 中给出本地时间与精确值；单点数据绘制单圆点；
 * - 无数据时显示空态文案（"暂无历史数据…"），不绘制误导性图形；
 * - `role="img"` + aria-label 描述指标、范围、样本数、最新值与峰值。
 */
export function TrendChart({ points, range, label, kind }: TrendChartProps): ReactNode {
  const formatValue = (value: number): string => (kind === "bytes" ? formatBytes(value) : formatInt(value));
  const sorted = points
    .filter((point) => Number.isFinite(point.ts) && Number.isFinite(point.value))
    .slice()
    .sort((a, b) => a.ts - b.ts);

  if (sorted.length === 0) {
    return (
      <div className={styles.chartEmpty} role="status">
        暂无历史数据：{METRICS_RANGE_LABELS[range]}内没有采样点。产生流量并等待指标汇总周期后，此处会显示走势。
      </div>
    );
  }

  const plotWidth = VIEW_WIDTH - MARGIN_LEFT - MARGIN_RIGHT;
  const plotHeight = VIEW_HEIGHT - MARGIN_TOP - MARGIN_BOTTOM;
  const values = sorted.map((point) => Math.max(point.value, 0));
  const rawMax = values.length > 0 ? Math.max(...values) : 0;
  const rawLatest = sorted[sorted.length - 1]?.value ?? 0;
  const yMax = rawMax > 0 ? rawMax : 1;
  const xFor = (index: number): number =>
    sorted.length === 1 ? MARGIN_LEFT + plotWidth / 2 : MARGIN_LEFT + (index / (sorted.length - 1)) * plotWidth;
  const yFor = (value: number): number => MARGIN_TOP + plotHeight - (Math.max(value, 0) / yMax) * plotHeight;

  const coords: Array<[number, number]> = values.map((value, index) => [xFor(index), yFor(value)]);
  const linePath = coords.map(([x, y], index) => `${index === 0 ? "M" : "L"}${x.toFixed(1)} ${y.toFixed(1)}`).join(" ");
  const firstCoord = coords[0];
  const lastCoord = coords[coords.length - 1];
  const baseline = (MARGIN_TOP + plotHeight).toFixed(1);
  const areaPath =
    coords.length > 1 && firstCoord && lastCoord
      ? `${linePath} L${lastCoord[0].toFixed(1)} ${baseline} L${firstCoord[0].toFixed(1)} ${baseline} Z`
      : "";

  const yTicks = [0, 0.25, 0.5, 0.75, 1];
  const xTickIndexes: number[] = [];
  const candidateIndexes = [0, 0.25, 0.5, 0.75, 1].map((ratio) => Math.round(ratio * (sorted.length - 1)));
  for (const index of candidateIndexes) {
    if (index >= 0 && index < sorted.length && !xTickIndexes.includes(index)) xTickIndexes.push(index);
  }
  xTickIndexes.sort((a, b) => a - b);

  const showDots = sorted.length <= 48;
  const lastPoint = sorted[sorted.length - 1];
  const ariaLabel = `${label}历史趋势图（${METRICS_RANGE_LABELS[range]}）：${sorted.length} 个数据点，最新 ${formatValue(rawLatest)}，峰值 ${formatValue(rawMax)}`;

  return (
    <svg
      className={styles.chartSvg}
      viewBox={`0 0 ${VIEW_WIDTH} ${VIEW_HEIGHT}`}
      role="img"
      aria-label={ariaLabel}
      data-testid="metrics-trend-chart"
    >
      <title>{ariaLabel}</title>
      {yTicks.map((ratio) => {
        const y = yFor(yMax * ratio);
        return (
          <g key={`y-${ratio}`}>
            <line
              x1={MARGIN_LEFT}
              x2={VIEW_WIDTH - MARGIN_RIGHT}
              y1={y}
              y2={y}
              className={ratio === 0 ? styles.chartAxisLine : styles.chartGridLine}
            />
            <text x={MARGIN_LEFT - 8} y={y + 4} textAnchor="end" className={styles.chartTick}>
              {formatTick(kind, yMax * ratio)}
            </text>
          </g>
        );
      })}
      {xTickIndexes.map((index) => {
        const point = sorted[index];
        if (!point) return null;
        const ratio = sorted.length === 1 ? 0.5 : index / (sorted.length - 1);
        const anchor = ratio <= 0.02 ? "start" : ratio >= 0.98 ? "end" : "middle";
        return (
          <text
            key={`x-${point.ts}`}
            x={xFor(index)}
            y={VIEW_HEIGHT - 10}
            textAnchor={anchor}
            className={styles.chartTick}
          >
            {formatXAxis(point.ts, range)}
          </text>
        );
      })}
      {areaPath ? <path d={areaPath} className={styles.chartArea} /> : null}
      <path d={linePath} className={styles.chartLine} />
      {showDots
        ? sorted.map((point, index) => {
            const coord = coords[index];
            if (!coord) return null;
            return (
              <circle key={`dot-${point.ts}-${index}`} cx={coord[0]} cy={coord[1]} r={3} className={styles.chartDot}>
                <title>{`${formatDateTime(point.ts * 1000)}：${formatValue(point.value)}`}</title>
              </circle>
            );
          })
        : null}
      {!showDots && lastCoord ? (
        <circle cx={lastCoord[0]} cy={lastCoord[1]} r={3.4} className={styles.chartDot}>
          <title>{`${lastPoint ? formatDateTime(lastPoint.ts * 1000) : ""}：${formatValue(rawLatest)}`}</title>
        </circle>
      ) : null}
    </svg>
  );
}