package com.httpproxy.monitor;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** 中文面板的布局看护。 */
class MetricsFormatterTest {

  @Test
  void serverPanelContainsServerSections() {
    final String text = new MetricsFormatter(10, 10).format(snapshot("server"));

    assertTrue(text.contains("HTTP 代理监控快照"));
    assertTrue(text.contains("▌ 概览"));
    assertTrue(text.contains("▌ 详细指标"));
    assertTrue(text.contains("▌ 请求"));
    assertTrue(text.contains("▌ 趋势"));
    assertTrue(text.contains("▌ IP TOP 10"));
    assertTrue(text.contains("▌ 路径 TOP 10"));
    assertTrue(text.contains("127.0.0.1"));
    assertTrue(text.contains("/hello"));
    assertTrue(text.contains("▌ 隧道"));
    assertTrue(text.contains("▌ JVM"));
    assertTrue(text.contains("▌ 存储"));
    assertTrue(text.contains("watch -n 1 cat metrics.log"));
    assertFalse(text.contains("▌ 目标端"));
  }

  @Test
  void clientPanelContainsTargetSections() {
    final String text = new MetricsFormatter(10, 10).format(snapshot("client"));

    assertTrue(text.contains("HTTP 代理监控快照"));
    assertTrue(text.contains("▌ 概览"));
    assertTrue(text.contains("▌ 详细指标"));
    assertTrue(text.contains("▌ 目标端"));
    assertTrue(text.contains("SSE时长"));
    assertTrue(text.contains("▌ 趋势"));
    assertTrue(text.contains("▌ 隧道"));
    assertTrue(text.contains("▌ JVM"));
    assertFalse(text.contains("▌ 请求"));
    assertFalse(text.contains("▌ IP TOP"));
  }

  @Test
  void marksReusedPreviousPeriodData() {
    final String text = new MetricsFormatter(10, 10).format(snapshot("server", true, true));

    assertTrue(text.contains("（最近一次非空周期）"));
    assertTrue(text.contains("本周期无 IP 数据"));
    assertTrue(text.contains("本周期无路径数据"));
  }

  private static MetricsSnapshot snapshot(final String role) {
    return snapshot(role, false, false);
  }

  private static MetricsSnapshot snapshot(
      final String role,
      final boolean ipsFromPreviousPeriod,
      final boolean pathsFromPreviousPeriod) {
    final Map<String, Long> totals = new HashMap<>();
    totals.put("http.requests", 7L);
    totals.put("requests.completed", 7L);
    totals.put("http.responseBytes", 615L);
    totals.put("sse.events", 10L);
    totals.put("sse.bytes", 530L);
    totals.put("tunnel.bytesOut", 158L);
    totals.put("tunnel.bytesIn", 461L);
    totals.put("tunnel.payloadOut", 437L);
    totals.put("tunnel.payloadIn", 1530L);
    totals.put("tunnel.opens", 1L);
    totals.put("target.requests", 7L);
    totals.put("target.responseBytes", 615L);
    totals.put("target.sseEvents", 10L);
    totals.put("target.sseBytes", 530L);
    totals.put("latency.server.count", 7L);
    totals.put("latency.server.sumMs", 125L);
    totals.put("latency.target.count", 7L);
    totals.put("latency.target.sumMs", 74L);
    totals.put("duration.sse.count", 2L);
    totals.put("duration.sse.sumMs", 20L);
    totals.put("duration.targetSse.count", 2L);
    totals.put("duration.targetSse.sumMs", 2000L);

    final Map<String, Long> deltas = new HashMap<>();
    deltas.put("http.requests", 7L);
    deltas.put("sse.events", 10L);

    final Map<String, Long> gauges = new HashMap<>();
    gauges.put("requests.inFlight", 0L);
    gauges.put("target.inFlight", 0L);
    gauges.put("tunnel.active", 1L);
    gauges.put("server.tasks", 0L);
    gauges.put("server.packets", 0L);
    gauges.put("latency.server.maxMs", 91L);
    gauges.put("latency.target.maxMs", 59L);
    gauges.put("duration.sse.maxMs", 17L);
    gauges.put("duration.targetSse.maxMs", 1500L);

    final Map<String, Long> buckets = new HashMap<>();
    buckets.put("latency.server.total", 7L);
    buckets.put("latency.server.10ms", 7L);
    buckets.put("latency.target.total", 7L);
    buckets.put("latency.target.10ms", 7L);
    buckets.put("size.request.total", 7L);
    buckets.put("size.request.1KB", 7L);
    buckets.put("size.response.total", 7L);
    buckets.put("size.response.1KB", 7L);

    final Map<String, Long> classes = new HashMap<>();
    classes.put("2xx", 7L);
    classes.put("target.2xx", 7L);

    final Map<String, Long> tunnelOut = new HashMap<>();
    tunnelOut.put("REQUEST", 7L);
    final Map<String, Long> tunnelIn = new HashMap<>();
    tunnelIn.put("RESPONSE", 5L);
    tunnelIn.put("SSE_HEAD", 2L);
    tunnelIn.put("SSE_CHUNK", 10L);
    tunnelIn.put("SSE_END", 2L);

    final Map<String, Long> trend = new HashMap<>();
    trend.put("http.requests@1m", 7L);
    trend.put("target.requests@1m", 7L);

    return new MetricsSnapshot(
        1_700_000_000L,
        role,
        10L,
        3600L,
        totals,
        deltas,
        Map.of(),
        trend,
        List.of(1L, 2L, 3L),
        List.of(1L, 2L),
        gauges,
        Map.of(),
        Map.of("GET", 7L),
        classes,
        Map.of(),
        buckets,
        tunnelOut,
        tunnelIn,
        List.of(new MetricsSnapshot.IpRow("127.0.0.1", 7L, 0L, 0L, 615L, 0L, 0L)),
        List.of(new MetricsSnapshot.PathRow("/hello", 7L, 0L, 615L, 0L)),
        ipsFromPreviousPeriod,
        pathsFromPreviousPeriod,
        new MetricsSnapshot.JvmSnapshot(31L, 512L, 8140L, 27L, 18, 1L, 2L, 0.004, 3600L, 4300),
        new MetricsSnapshot.StorageSnapshot(
            0L, 10L, 0L, 1L, 0L, "/tmp/metrics.log", "/tmp/metrics.db"));
  }
}
