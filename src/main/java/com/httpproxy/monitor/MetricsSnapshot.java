package com.httpproxy.monitor;

import java.util.List;
import java.util.Map;

/**
 * 一个 10 秒周期的指标快照。
 *
 * <p>同一份快照同时用于写实时文件和异步落库：文件只展示摘要，SQLite 保存完整时间序列。
 */
public record MetricsSnapshot(
    long ts,
    String role,
    long intervalSeconds,
    long uptimeSeconds,
    Map<String, Long> totals,
    Map<String, Long> deltas,
    Map<String, Double> rates,
    Map<String, Long> trendTotals,
    List<Long> requestSeries,
    List<Long> sseSeries,
    Map<String, Long> gauges,
    Map<String, Long> gaugePeaks,
    Map<String, Long> methods,
    Map<String, Long> statusClasses,
    Map<String, Long> errorsByCategory,
    Map<String, Long> buckets,
    Map<String, Long> tunnelPacketsOut,
    Map<String, Long> tunnelPacketsIn,
    List<IpRow> ips,
    List<PathRow> paths,
    boolean ipsFromPreviousPeriod,
    boolean pathsFromPreviousPeriod,
    JvmSnapshot jvm,
    StorageSnapshot storage) {

  public MetricsSnapshot {
    ips = List.copyOf(ips);
    paths = List.copyOf(paths);
    requestSeries = List.copyOf(requestSeries);
    sseSeries = List.copyOf(sseSeries);
  }

  /** 单个 IP 在本周期的用量 */
  public record IpRow(
      String ip,
      long requests,
      long blocked,
      long requestBytes,
      long responseBytes,
      long errors,
      long inFlight) {}

  /** 单个路径在本周期的用量 */
  public record PathRow(
      String path, long requests, long requestBytes, long responseBytes, long errors) {}

  /** JVM 相关指标 */
  public record JvmSnapshot(
      long heapUsedMb,
      long heapCommittedMb,
      long heapMaxMb,
      long nonHeapUsedMb,
      int threads,
      long gcCount,
      long gcTimeMs,
      double processCpuLoad,
      long uptimeSeconds,
      int loadedClasses) {}

  /** 监控自身与存储健康度 */
  public record StorageSnapshot(
      long queueSize,
      long written,
      long dropped,
      long lastWriteMs,
      long fileFailures,
      String filePath,
      String databasePath) {}
}
