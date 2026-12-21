"use client";

import type { ReactNode } from "react";
import { ErrorBanner } from "@/components/ErrorBanner";
import { Spinner } from "@/components/Spinner";
import { StatCard, type StatCardTone } from "@/components/StatCard";
import { StatusBadge } from "@/components/StatusBadge";
import { getErrorDetails } from "@/lib/api";
import {
  formatBytes,
  formatBytesRate,
  formatDuration,
  formatInt,
  formatMethod,
  formatMs,
  formatRate,
} from "@/lib/format";
import { METRICS_RANGES, METRICS_TREND_METRICS, TUNNEL_PACKET_TYPES } from "@/lib/types";
import type {
  MetricsHistoryResponse,
  MetricsRange,
  MetricsSnapshotEnabled,
  MetricsTrendMetric,
} from "@/lib/types";
import { Sparkline } from "./Sparkline";
import { TrendChart } from "./TrendChart";
import {
  ERROR_CATEGORY_LABELS,
  LATENCY_BUCKET_SUFFIXES,
  LATENCY_SERIES,
  METHOD_KEYS,
  METRICS_RANGE_LABELS,
  SIZE_BUCKET_SERIES,
  SIZE_BUCKET_SUFFIXES,
  STATUS_CLASS_KEYS,
  TREND_CHART_METRICS,
  TREND_METRIC_META,
  TREND_TABLE_WINDOWS,
  averageMs,
  bucketCount,
  buildErrorCategoryRows,
  describeMetricsError,
  formatCompressionRatio,
  formatCompressionSaving,
  formatCpuPercent,
  formatTrendValue,
  safeRatio,
  trendCellValue,
} from "./metricsModel";
import styles from "./metrics.module.css";

type TileTone = "danger" | "warning" | "success" | "muted";

function toneClass(tone: TileTone | undefined): string {
  switch (tone) {
    case "danger":
      return styles.dangerValue ?? "";
    case "warning":
      return styles.warningValue ?? "";
    case "success":
      return styles.successValue ?? "";
    case "muted":
      return styles.mutedValue ?? "";
    default:
      return "";
  }
}

function Tile({
  label,
  value,
  hint,
  tone,
}: {
  label: string;
  value: ReactNode;
  hint?: ReactNode;
  tone?: TileTone;
}): ReactNode {
  const extra = toneClass(tone);
  return (
    <div className={styles.tile}>
      <div className={styles.tileLabel}>{label}</div>
      <div className={`${styles.tileValue ?? ""}${extra ? ` ${extra}` : ""}`}>{value}</div>
      {hint ? <div className={styles.tileHint}>{hint}</div> : null}
    </div>
  );
}

function Panel({
  id,
  title,
  subtitle,
  actions,
  children,
}: {
  id: string;
  title: string;
  subtitle?: string;
  actions?: ReactNode;
  children: ReactNode;
}): ReactNode {
  const titleId = `metrics-${id}-title`;
  return (
    <section className="card" aria-labelledby={titleId} data-metrics-panel={id}>
      <div className="card-header">
        <div>
          <h2 className="card-title" id={titleId}>
            {title}
          </h2>
          {subtitle ? <p className="card-subtitle">{subtitle}</p> : null}
        </div>
        {actions ? <div className={styles.inlineBadges}>{actions}</div> : null}
      </div>
      <div className="card-body">{children}</div>
    </section>
  );
}

function EmptyHint({ title, text }: { title: string; text: string }): ReactNode {
  return (
    <div className="empty-state">
      <p className="empty-state-title">{title}</p>
      <p className="empty-state-text">{text}</p>
    </div>
  );
}

export interface MetricsPanelsProps {
  /** 指标启用时的完整快照（来自 `GET /api/metrics/snapshot[?instanceId=]`）。 */
  snapshot: MetricsSnapshotEnabled;
  /** 当前指标/范围/实例筛选对应的历史响应；不匹配时为 null/旧值（由本组件判定并显示加载态）。 */
  history: MetricsHistoryResponse | null;
  historyRefreshing: boolean;
  historyError: unknown | null;
  trendMetric: MetricsTrendMetric;
  trendRange: MetricsRange;
  onTrendMetricChange(metric: MetricsTrendMetric): void;
  onTrendRangeChange(range: MetricsRange): void;
  onRetryHistory(): void;
}

/**
 * 指标快照与历史趋势展示面板（WP-FE-2）：
 * 概览、请求、趋势（数值表 + /api/metrics/history 联动 SVG 走势图）、延迟、SSE、隧道、IP TOP、
 * 路径 TOP、错误分类、运行时、存储共 11 个分区。全部数值来自 API 快照/历史响应，无任何演示数据；
 * 空数组/零值显示 0 或空态；图表为自研 SVG（Sparkline / TrendChart），不依赖外部图表库。
 */
export function MetricsPanels({
  snapshot,
  history,
  historyRefreshing,
  historyError,
  trendMetric,
  trendRange,
  onTrendMetricChange,
  onTrendRangeChange,
  onRetryHistory,
}: MetricsPanelsProps): ReactNode {
  const t = snapshot.totals;
  const d = snapshot.deltas;
  const r = snapshot.rates;
  const g = snapshot.gauges;
  const gp = snapshot.gaugePeaks;
  const b = snapshot.buckets;

  const activeSseStreams = Math.max(
    0,
    t["sse.streams.started"] - t["sse.streams.completed"] - t["sse.streams.aborted"],
  );
  const ratioOut = safeRatio(t["tunnel.bytesOut"], t["tunnel.payloadOut"]);
  const ratioIn = safeRatio(t["tunnel.bytesIn"], t["tunnel.payloadIn"]);
  const errorRows = buildErrorCategoryRows(snapshot.errorsByCategory);
  const errorCategorySum = errorRows.reduce((sum, row) => sum + row.count, 0);

  const activeTrendMeta = TREND_METRIC_META[trendMetric];
  const historyMatches = history !== null && history.metric === trendMetric && history.range === trendRange;

  let chartContent: ReactNode;
  if (historyMatches && history !== null) {
    chartContent = (
      <>
        {historyError !== null ? (
          <div className={styles.chartError}>
            <ErrorBanner
              title="历史趋势刷新失败"
              message={describeMetricsError(historyError, "无法加载历史趋势数据，请稍后重试")}
              details={getErrorDetails(historyError)}
              onRetry={onRetryHistory}
              retrying={historyRefreshing}
            />
          </div>
        ) : null}
        <TrendChart points={history.points} range={history.range} label={activeTrendMeta.label} kind={activeTrendMeta.kind} />
        <div className={styles.chartMeta}>
          <span>
            范围：{METRICS_RANGE_LABELS[trendRange]}（{trendRange}）
          </span>
          <span aria-hidden="true">·</span>
          <span>步长：{history.stepSeconds} 秒</span>
          <span aria-hidden="true">·</span>
          <span>数据点：{history.points.length} 个</span>
          {historyRefreshing ? (
            <>
              <span aria-hidden="true">·</span>
              <Spinner size={12} decorative />
              <span>刷新中…</span>
            </>
          ) : null}
        </div>
      </>
    );
  } else if (historyError !== null) {
    chartContent = (
      <>
        <div className={styles.chartError}>
          <ErrorBanner
            title="历史趋势加载失败"
            message={describeMetricsError(historyError, "无法加载历史趋势数据，请稍后重试")}
            details={getErrorDetails(historyError)}
            onRetry={onRetryHistory}
            retrying={historyRefreshing}
          />
        </div>
        <div className={styles.chartEmpty} role="status">
          历史数据暂不可用，请点击上方「重试」。
        </div>
      </>
    );
  } else {
    chartContent = (
      <div className={styles.chartLoading} role="status">
        <Spinner size={20} label="正在加载历史趋势…" />
      </div>
    );
  }

  const overviewCards: Array<{ label: string; value: string; hint: string; tone: StatCardTone }> = [
    {
      label: "请求总数",
      value: formatInt(t["http.requests"]),
      hint: `完成 ${formatInt(t["requests.completed"])} · 失败 ${formatInt(t["requests.failed"])} · 拦截 ${formatInt(t["http.blocked"])}`,
      tone: "primary",
    },
    {
      label: "当前请求速率",
      value: formatRate(r["http.requests@10s"], 2, " 次/秒"),
      hint: `@1s ${formatRate(r["http.requests@1s"], 2, " 次/秒")} · @1m ${formatRate(r["http.requests@1m"], 2, " 次/秒")}`,
      tone: "info",
    },
    {
      label: "请求字节",
      value: formatBytes(t["http.requestBytes"]),
      hint: `速率 ${formatBytesRate(r["http.requestBytes@10s"])} · @1m ${formatBytesRate(r["http.requestBytes@1m"])}`,
      tone: "default",
    },
    {
      label: "响应字节",
      value: formatBytes(t["http.responseBytes"]),
      hint: `速率 ${formatBytesRate(r["http.responseBytes@10s"])} · @1m ${formatBytesRate(r["http.responseBytes@1m"])}`,
      tone: "default",
    },
    {
      label: "错误数",
      value: formatInt(t.errors),
      hint: `失败请求 ${formatInt(t["requests.failed"])} · 目标失败 ${formatInt(t["target.failures"])}`,
      tone: t.errors > 0 ? "danger" : "success",
    },
    {
      label: "在途请求",
      value: formatInt(g["requests.inFlight"]),
      hint: `峰值 ${formatInt(gp["requests.inFlight"])} · 目标在途 ${formatInt(g["target.inFlight"])}（峰值 ${formatInt(gp["target.inFlight"])}）`,
      tone: g["requests.inFlight"] > 0 ? "warning" : "default",
    },
    {
      label: "在线客户端",
      value: formatInt(g["connectedClients"]),
      hint: `活动隧道 ${formatInt(g["tunnel.active"])} · 拦截请求 ${formatInt(t["http.blocked"])}`,
      tone: "info",
    },
    {
      label: "目标请求",
      value: formatInt(t["target.requests"]),
      hint: `目标响应字节 ${formatBytes(t["target.responseBytes"])} · 目标失败 ${formatInt(t["target.failures"])}`,
      tone: "default",
    },
  ];

  return (
    <div className={styles.panels}>
      <Panel id="overview" title="概览" subtitle="累计请求/字节/错误、当前速率、在途与在线客户端；来自 /api/metrics/snapshot。">
        <div className="stat-grid">
          {overviewCards.map((card) => (
            <StatCard key={card.label} label={card.label} value={card.value} hint={card.hint} tone={card.tone} />
          ))}
        </div>
      </Panel>

      <Panel id="requests" title="请求" subtitle="按方法/状态类的请求分布、拦截与字节、最近 60 秒请求序列与大小分桶。">
        <div className={styles.tileGrid}>
          <Tile label="请求增量（本周期）" value={formatInt(d["http.requests"])} hint={`累计 ${formatInt(t["http.requests"])} · 失败增量 ${formatInt(d["requests.failed"])}`} />
          <Tile label="拦截请求（http.blocked）" value={formatInt(t["http.blocked"])} hint={`本周期增量 ${formatInt(d["http.blocked"])}`} />
          <Tile label="请求体字节（http.requestBytes）" value={formatBytes(t["http.requestBytes"])} hint={`本周期增量 ${formatBytes(d["http.requestBytes"])} · 速率 ${formatBytesRate(r["http.requestBytes@10s"])}`} />
          <Tile label="响应体字节（http.responseBytes）" value={formatBytes(t["http.responseBytes"])} hint={`本周期增量 ${formatBytes(d["http.responseBytes"])} · 速率 ${formatBytesRate(r["http.responseBytes@10s"])}`} />
          <Tile label="失败请求（requests.failed）" value={formatInt(t["requests.failed"])} hint={`完成 ${formatInt(t["requests.completed"])} · 累计耗时 ${formatMs(t["requests.durationMs"])}`} />
          <Tile label="目标请求（target.requests）" value={formatInt(t["target.requests"])} hint={`目标失败 ${formatInt(t["target.failures"])} · 响应字节 ${formatBytes(t["target.responseBytes"])}`} />
        </div>

        <div className={styles.subSection}>
          <div className={styles.subTitle}>按 HTTP 方法（methods）</div>
          <div className={styles.methodGrid}>
            {METHOD_KEYS.map((method) => (
              <div key={method} className={styles.chip}>
                <span className={styles.chipLabel}>{formatMethod(method)}</span>
                <span className={styles.chipValue}>{formatInt(snapshot.methods[method])}</span>
              </div>
            ))}
          </div>
        </div>

        <div className={styles.subSection}>
          <div className={styles.subTitle}>响应状态类（statusClasses：代理入口 / 目标侧）</div>
          <div className={styles.methodGrid}>
            {STATUS_CLASS_KEYS.map((key) => (
              <div key={key} className={styles.chip}>
                <span className={styles.chipLabel}>{key.startsWith("target.") ? `目标 ${key.slice(7)}` : `代理 ${key}`}</span>
                <span className={styles.chipValue}>{formatInt(snapshot.statusClasses[key] ?? 0)}</span>
              </div>
            ))}
          </div>
        </div>

        <div className={styles.chartRow}>
          <div className={styles.chartBox}>
            <div className={styles.chartLabel}>最近请求序列（requestSeries，1 秒增量，旧 → 新，最多 60 个样本）</div>
            <Sparkline values={snapshot.requestSeries} ariaLabel="最近请求序列迷你图" emptyHint="暂无请求序列数据" />
          </div>
        </div>

        <div className={styles.subSection}>
          <div className={styles.subTitle}>请求 / 响应大小分桶（buckets）</div>
          <div className="table-wrap">
            <table className="table">
              <caption className="sr-only">请求体、响应体与目标响应的大小分桶计数（1KB、10KB、100KB、1MB、大于 1MB 与合计）</caption>
              <thead>
                <tr>
                  <th scope="col">大小分桶</th>
                  {SIZE_BUCKET_SUFFIXES.map((suffix) => (
                    <th key={suffix} scope="col" className={styles.numCell}>
                      {suffix}
                    </th>
                  ))}
                  <th scope="col" className={styles.numCell}>
                    合计
                  </th>
                </tr>
              </thead>
              <tbody>
                {SIZE_BUCKET_SERIES.map((series) => (
                  <tr key={series.prefix}>
                    <td>
                      <div className={styles.rowHeader}>{series.label}</div>
                      <div className={styles.subText}>{series.prefix}</div>
                    </td>
                    {SIZE_BUCKET_SUFFIXES.map((suffix) => (
                      <td key={suffix} className={styles.numCell}>
                        {formatInt(bucketCount(b, series.prefix, suffix))}
                      </td>
                    ))}
                    <td className={styles.numCell}>{formatInt(bucketCount(b, series.prefix, "total"))}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </Panel>

      <Panel
        id="trends"
        title="趋势"
        subtitle="5 个趋势指标的 1m / 10m / 1h / 24h 汇总值（快照 trends），以及可切换指标与范围的历史走势图（/api/metrics/history）。"
      >
        <div className="table-wrap">
          <table className="table">
            <caption className="sr-only">趋势汇总：5 个指标在 1m、10m、1h、24h 窗口内的累计值</caption>
            <thead>
              <tr>
                <th scope="col">指标</th>
                {TREND_TABLE_WINDOWS.map((window) => (
                  <th key={window} scope="col" className={styles.numCell}>
                    {window}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {METRICS_TREND_METRICS.map((metric) => {
                const meta = TREND_METRIC_META[metric];
                return (
                  <tr key={metric}>
                    <td>
                      <div className={styles.rowHeader}>{meta.label}</div>
                      <div className={styles.subText}>{metric}</div>
                    </td>
                    {TREND_TABLE_WINDOWS.map((window) => (
                      <td key={window} className={styles.numCell}>
                        {formatTrendValue(meta.kind, trendCellValue(snapshot.trends, metric, window))}
                      </td>
                    ))}
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>

        <div className={styles.subSection}>
          <div className={styles.chartHeader}>
            <div>
              <div className={styles.subTitle}>历史走势图</div>
              <p className={styles.subHint}>
                选择指标与时间范围后请求 /api/metrics/history（随实例筛选与自动刷新联动）；无采样点时显示空态。
              </p>
            </div>
            <div className={styles.chartControls}>
              <div className={styles.controlGroup}>
                <label htmlFor="metrics-trend-metric" className="field-label">
                  趋势指标
                </label>
                <select
                  id="metrics-trend-metric"
                  className="select"
                  value={trendMetric}
                  onChange={(event) => {
                    const next = TREND_CHART_METRICS.find((item) => item === event.target.value);
                    if (next) onTrendMetricChange(next);
                  }}
                >
                  {TREND_CHART_METRICS.map((metric) => (
                    <option key={metric} value={metric}>
                      {TREND_METRIC_META[metric].label}（{metric}）
                    </option>
                  ))}
                </select>
              </div>
              <div className={styles.controlGroup}>
                <label htmlFor="metrics-trend-range" className="field-label">
                  趋势范围
                </label>
                <select
                  id="metrics-trend-range"
                  className="select"
                  value={trendRange}
                  onChange={(event) => {
                    const next = METRICS_RANGES.find((item) => item === event.target.value);
                    if (next) onTrendRangeChange(next);
                  }}
                >
                  {METRICS_RANGES.map((range) => (
                    <option key={range} value={range}>
                      {METRICS_RANGE_LABELS[range]}（{range}）
                    </option>
                  ))}
                </select>
              </div>
            </div>
          </div>
          {chartContent}
        </div>
      </Panel>

      <Panel id="latency" title="延迟" subtitle="服务端处理、目标请求、目标 SSE 与下游 SSE 的平均/最大耗时及时间桶分布（单位 ms；桶计数为样本数）。">
        <div className="table-wrap">
          <table className="table">
            <caption className="sr-only">延迟与耗时：平均、最大、样本数及各时间桶计数</caption>
            <thead>
              <tr>
                <th scope="col">类型</th>
                <th scope="col" className={styles.numCell}>
                  平均
                </th>
                <th scope="col" className={styles.numCell}>
                  最大
                </th>
                <th scope="col" className={styles.numCell}>
                  样本数
                </th>
                {LATENCY_BUCKET_SUFFIXES.map((suffix) => (
                  <th key={suffix} scope="col" className={styles.numCell}>
                    {suffix}
                  </th>
                ))}
                <th scope="col" className={styles.numCell}>
                  合计
                </th>
              </tr>
            </thead>
            <tbody>
              {LATENCY_SERIES.map((series) => {
                const count = t[series.countKey];
                const sum = t[series.sumKey];
                const avg = averageMs(sum, count);
                const max = g[series.maxGaugeKey];
                return (
                  <tr key={series.prefix}>
                    <td>
                      <div className={styles.rowHeader}>{series.label}</div>
                      <div className={styles.subText}>{series.description}</div>
                    </td>
                    <td className={styles.numCell}>{avg === null ? "—" : formatMs(avg)}</td>
                    <td className={styles.numCell}>{formatMs(max)}</td>
                    <td className={styles.numCell}>{formatInt(count)}</td>
                    {LATENCY_BUCKET_SUFFIXES.map((suffix) => (
                      <td key={suffix} className={styles.numCell}>
                        {formatInt(bucketCount(b, series.prefix, suffix))}
                      </td>
                    ))}
                    <td className={styles.numCell}>{formatInt(bucketCount(b, series.prefix, "total"))}</td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </Panel>

      <Panel id="sse" title="SSE" subtitle="SSE 流数量、事件与字节计数、速率、耗时与最近事件序列（sseSeries）。">
        <div className={styles.tileGrid}>
          <Tile label="SSE 事件总数（sse.events）" value={formatInt(t["sse.events"])} hint={`本周期增量 ${formatInt(d["sse.events"])}`} />
          <Tile label="SSE 字节总数（sse.bytes）" value={formatBytes(t["sse.bytes"])} hint={`本周期增量 ${formatBytes(d["sse.bytes"])} · 速率 ${formatBytesRate(r["sse.bytes@10s"])}`} />
          <Tile label="事件速率（@10s）" value={formatRate(r["sse.events@10s"], 2, " 次/秒")} hint={`@1s ${formatRate(r["sse.events@1s"], 2, " 次/秒")} · @1m ${formatRate(r["sse.events@1m"], 2, " 次/秒")}`} />
          <Tile label="字节速率（@10s）" value={formatBytesRate(r["sse.bytes@10s"])} hint={`@1m ${formatBytesRate(r["sse.bytes@1m"])}`} />
          <Tile label="进行中的 SSE 流" value={formatInt(activeSseStreams)} hint={`已开始 ${formatInt(t["sse.streams.started"])} · 已完成 ${formatInt(t["sse.streams.completed"])} · 已中止 ${formatInt(t["sse.streams.aborted"])}`} />
          <Tile
            label="下游 SSE 平均耗时"
            value={averageMs(t["duration.sse.sumMs"], t["duration.sse.count"]) === null ? "—" : formatMs(averageMs(t["duration.sse.sumMs"], t["duration.sse.count"]))}
            hint={`最大 ${formatMs(g["duration.sse.maxMs"])} · 样本 ${formatInt(t["duration.sse.count"])}`}
          />
          <Tile
            label="目标 SSE 平均耗时"
            value={averageMs(t["duration.targetSse.sumMs"], t["duration.targetSse.count"]) === null ? "—" : formatMs(averageMs(t["duration.targetSse.sumMs"], t["duration.targetSse.count"]))}
            hint={`最大 ${formatMs(g["duration.targetSse.maxMs"])} · 样本 ${formatInt(t["duration.targetSse.count"])}`}
          />
          <Tile label="SSE 流（开始 / 完成 / 中止）" value={`${formatInt(t["sse.streams.started"])} / ${formatInt(t["sse.streams.completed"])} / ${formatInt(t["sse.streams.aborted"])}`} hint="sse.streams.started / completed / aborted" />
        </div>
        <div className={styles.chartRow}>
          <div className={styles.chartBox}>
            <div className={styles.chartLabel}>SSE 事件序列（sseSeries，1 秒增量，旧 → 新）</div>
            <Sparkline values={snapshot.sseSeries} ariaLabel="SSE 事件序列迷你图" emptyHint="暂无 SSE 事件序列数据" />
          </div>
        </div>
      </Panel>

      <Panel id="tunnel" title="隧道" subtitle="隧道连接、心跳、帧类型计数、线上/原始载荷字节与压缩率（wire/payload）、压缩级别与流控窗口。">
        <div className={styles.tileGrid}>
          <Tile label="活动隧道（tunnel.active）" value={formatInt(g["tunnel.active"])} hint={`累计打开 ${formatInt(t["tunnel.opens"])} · 关闭 ${formatInt(t["tunnel.closes"])}`} />
          <Tile label="在线客户端（connectedClients）" value={formatInt(g["connectedClients"])} hint="已认证的在线客户端数" />
          <Tile label="压缩级别 / 流控窗口" value={`${formatInt(snapshot.tunnel.compressionLevel)} / ${snapshot.tunnel.window}`} hint="tunnel.compressionLevel / tunnel.window" />
          <Tile label="心跳（发出 / 收到）" value={`${formatInt(t["tunnel.heartbeatsOut"])} / ${formatInt(t["tunnel.heartbeatsIn"])}`} hint="tunnel.heartbeatsOut / tunnel.heartbeatsIn" />
          <Tile label="在途请求 / 队列" value={formatInt(g["requests.inFlight"])} hint={`峰值 ${formatInt(gp["requests.inFlight"])} · 目标在途 ${formatInt(g["target.inFlight"])}（峰值 ${formatInt(gp["target.inFlight"])}）`} tone={g["requests.inFlight"] > 0 ? "warning" : undefined} />
          <Tile label="线上发送（wire out）" value={formatBytes(t["tunnel.bytesOut"])} hint={`速率 ${formatBytesRate(r["tunnel.bytesOut@10s"])} · @1m ${formatBytesRate(r["tunnel.bytesOut@1m"])}`} />
          <Tile label="线上接收（wire in）" value={formatBytes(t["tunnel.bytesIn"])} hint={`速率 ${formatBytesRate(r["tunnel.bytesIn@10s"])} · @1m ${formatBytesRate(r["tunnel.bytesIn@1m"])}`} />
          <Tile label="原始载荷发送（payload out）" value={formatBytes(t["tunnel.payloadOut"])} hint="压缩前业务帧 payload 字节数（tunnel.payloadOut）" />
          <Tile label="原始载荷接收（payload in）" value={formatBytes(t["tunnel.payloadIn"])} hint="压缩前业务帧 payload 字节数（tunnel.payloadIn）" />
          <Tile label="压缩率 · 发出（wire / payload）" value={formatCompressionRatio(ratioOut)} hint={`节省 ${formatCompressionSaving(ratioOut)} · tunnel.bytesOut / tunnel.payloadOut`} />
          <Tile label="压缩率 · 接收（wire / payload）" value={formatCompressionRatio(ratioIn)} hint={`节省 ${formatCompressionSaving(ratioIn)} · tunnel.bytesIn / tunnel.payloadIn`} />
        </div>

        <div className={styles.subSection}>
          <div className={styles.subTitle}>
            按帧类型统计
            <span className={styles.subTitleNote}>
              帧总数：发出 {formatInt(t["tunnel.packetsOut"])} · 接收 {formatInt(t["tunnel.packetsIn"])}（tunnel.packetsOut / packetsIn）
            </span>
          </div>
          <div className="table-wrap">
            <table className="table">
              <caption className="sr-only">隧道帧计数：按帧类型的发出与接收次数</caption>
              <thead>
                <tr>
                  <th scope="col">帧类型</th>
                  <th scope="col" className={styles.numCell}>
                    发出（packetsOutByType）
                  </th>
                  <th scope="col" className={styles.numCell}>
                    接收（packetsInByType）
                  </th>
                  <th scope="col" className={styles.numCell}>
                    合计
                  </th>
                </tr>
              </thead>
              <tbody>
                {TUNNEL_PACKET_TYPES.map((type) => {
                  const outCount = snapshot.tunnel.packetsOutByType[type] ?? 0;
                  const inCount = snapshot.tunnel.packetsInByType[type] ?? 0;
                  return (
                    <tr key={type}>
                      <td className={styles.rowHeader}>{type}</td>
                      <td className={styles.numCell}>{formatInt(outCount)}</td>
                      <td className={styles.numCell}>{formatInt(inCount)}</td>
                      <td className={styles.numCell}>{formatInt(outCount + inCount)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      </Panel>

      <div className={styles.splitGrid}>
        <Panel
          id="ips"
          title="IP TOP"
          subtitle="按请求数降序的来源 IP（快照 ips[]；__overflow__ 表示超出基数上限的汇总行）。"
          actions={snapshot.ipsFromPreviousPeriod ? <StatusBadge tone="info">沿用上一周期数据</StatusBadge> : undefined}
        >
          {snapshot.ips.length === 0 ? (
            <EmptyHint title="暂无 IP 统计" text="产生代理请求并完成一个指标汇总周期后，这里会显示来源 IP 的请求数、拦截、字节与错误。" />
          ) : (
            <div className="table-wrap">
              <table className="table">
                <caption className="sr-only">IP TOP：请求数、拦截、请求字节、响应字节、错误与在途</caption>
                <thead>
                  <tr>
                    <th scope="col">IP</th>
                    <th scope="col" className={styles.numCell}>请求数</th>
                    <th scope="col" className={styles.numCell}>拦截</th>
                    <th scope="col" className={styles.numCell}>请求字节</th>
                    <th scope="col" className={styles.numCell}>响应字节</th>
                    <th scope="col" className={styles.numCell}>错误</th>
                    <th scope="col" className={styles.numCell}>在途</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshot.ips.map((row) => (
                    <tr key={row.ip}>
                      <td className={row.ip === "__overflow__" ? styles.overflowText : styles.ipCell}>
                        {row.ip === "__overflow__" ? "其他（__overflow__）" : row.ip}
                      </td>
                      <td className={styles.numCell}>{formatInt(row.requests)}</td>
                      <td className={styles.numCell}>{formatInt(row.blocked)}</td>
                      <td className={styles.numCell}>{formatBytes(row.requestBytes)}</td>
                      <td className={styles.numCell}>{formatBytes(row.responseBytes)}</td>
                      <td className={`${styles.numCell ?? ""}${row.errors > 0 ? ` ${styles.dangerValue ?? ""}` : ""}`}>{formatInt(row.errors)}</td>
                      <td className={styles.numCell}>{formatInt(row.inFlight)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Panel>

        <Panel
          id="paths"
          title="路径 TOP"
          subtitle="按请求数降序的规范化路径（快照 paths[]；__overflow__ 为超出基数上限的汇总行）。"
          actions={snapshot.pathsFromPreviousPeriod ? <StatusBadge tone="info">沿用上一周期数据</StatusBadge> : undefined}
        >
          {snapshot.paths.length === 0 ? (
            <EmptyHint title="暂无路径统计" text="产生代理请求并完成一个指标汇总周期后，这里会显示规范化路径的请求数、字节与错误。" />
          ) : (
            <div className="table-wrap">
              <table className="table">
                <caption className="sr-only">路径 TOP：请求数、请求字节、响应字节与错误</caption>
                <thead>
                  <tr>
                    <th scope="col">路径</th>
                    <th scope="col" className={styles.numCell}>请求数</th>
                    <th scope="col" className={styles.numCell}>请求字节</th>
                    <th scope="col" className={styles.numCell}>响应字节</th>
                    <th scope="col" className={styles.numCell}>错误</th>
                  </tr>
                </thead>
                <tbody>
                  {snapshot.paths.map((row) => (
                    <tr key={row.path}>
                      <td className={row.path === "__overflow__" ? styles.overflowText : styles.pathCell}>
                        {row.path === "__overflow__" ? "其他（__overflow__）" : row.path}
                      </td>
                      <td className={styles.numCell}>{formatInt(row.requests)}</td>
                      <td className={styles.numCell}>{formatBytes(row.requestBytes)}</td>
                      <td className={styles.numCell}>{formatBytes(row.responseBytes)}</td>
                      <td className={`${styles.numCell ?? ""}${row.errors > 0 ? ` ${styles.dangerValue ?? ""}` : ""}`}>{formatInt(row.errors)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </Panel>
      </div>

      <Panel
        id="errors"
        title="错误分类"
        subtitle="服务端错误按类别累计（errorsByCategory）；代理主动拒绝（白名单、413、并发上限、无客户端）不计入错误分类。"
        actions={
          <>
            <StatusBadge tone={t.errors > 0 ? "danger" : "neutral"}>errors 总数 {formatInt(t.errors)}</StatusBadge>
            <StatusBadge tone="neutral">分类合计 {formatInt(errorCategorySum)}</StatusBadge>
          </>
        }
      >
        {t.errors === 0 && errorCategorySum === 0 ? (
          <p className={styles.subHint}>当前没有错误（errors = 0）；下表保留已知分类的 0 值以便对照。</p>
        ) : null}
        <div className="table-wrap">
          <table className="table">
            <caption className="sr-only">错误分类计数（errorsByCategory）</caption>
            <thead>
              <tr>
                <th scope="col">错误分类</th>
                <th scope="col">标识</th>
                <th scope="col" className={styles.numCell}>次数</th>
              </tr>
            </thead>
            <tbody>
              {errorRows.map((row) => (
                <tr key={row.key}>
                  <td className={row.count > 0 ? styles.dangerValue : undefined}>
                    {row.label}
                    {row.key in ERROR_CATEGORY_LABELS ? null : "（扩展分类）"}
                  </td>
                  <td className={styles.subText}>{row.key}</td>
                  <td className={`${styles.numCell ?? ""}${row.count > 0 ? ` ${styles.dangerValue ?? ""}` : ""}`}>{formatInt(row.count)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Panel>

      <div className={styles.splitGrid}>
        <Panel id="runtime" title="运行时" subtitle="进程级健康指标（process）；不随实例筛选变化。">
          <div className={styles.tileGrid}>
            <Tile label="运行时长（uptime）" value={formatDuration(snapshot.process.uptimeSeconds)} hint="process.uptimeSeconds" />
            <Tile label="CPU 使用率" value={formatCpuPercent(snapshot.process.cpuPercent)} hint="process.cpuPercent" />
            <Tile label="常驻内存（RSS）" value={formatBytes(snapshot.process.rssBytes)} hint="process.rssBytes" />
            <Tile label="线程数" value={formatInt(snapshot.process.threads)} hint="process.threads" />
          </div>
        </Panel>

        <Panel id="storage" title="存储" subtitle="指标历史写入 SQLite 的健康状态（storage）；进程级，不随实例筛选变化。">
          <div className={styles.tileGrid}>
            <Tile label="写队列长度（queueSize）" value={formatInt(snapshot.storage.queueSize)} tone={snapshot.storage.queueSize > 0 ? "warning" : undefined} hint="有界队列中等待写入的快照批次" />
            <Tile label="已写入（written）" value={formatInt(snapshot.storage.written)} hint="成功写入的实例快照批次数" />
            <Tile label="丢弃数（dropped）" value={formatInt(snapshot.storage.dropped)} tone={snapshot.storage.dropped > 0 ? "danger" : undefined} hint="队列满时丢弃的批次" />
            <Tile label="最后写入耗时" value={formatMs(snapshot.storage.lastWriteMs)} hint="最近一批写入 SQLite 的耗时" />
            <Tile label="写入失败次数（writeFailures）" value={formatInt(snapshot.storage.writeFailures)} tone={snapshot.storage.writeFailures > 0 ? "danger" : undefined} hint="写库/建库失败累计" />
          </div>
          <div className={styles.storagePath}>
            <div className={styles.storagePathLabel}>指标数据库路径（storage.dbPath）</div>
            <code className={styles.storagePathValue}>{snapshot.storage.dbPath}</code>
          </div>
        </Panel>
      </div>
    </div>
  );
}
