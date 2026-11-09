package com.httpproxy.monitor;

import com.httpproxy.util.SocketProtocol;
import java.nio.file.Path;
import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/** 把 {@link MetricsSnapshot} 格式化成适合 {@code watch} 查看的中文面板。 */
public final class MetricsFormatter {

  private static final String LINE = "━".repeat(80);
  private static final String DIVIDER = "─".repeat(80);
  private static final DateTimeFormatter TIME_FORMAT =
      DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss").withZone(ZoneId.systemDefault());

  private static final String[] LATENCY_LABELS = {
    "10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s"
  };
  private static final String[] SIZE_LABELS = {"1KB", "10KB", "100KB", "1MB", ">1MB"};
  private static final String[] FRAME_NAMES = {
    "REQUEST", "RESPONSE", "SSE_HEAD", "SSE_CHUNK", "SSE_END", "HEARTBEAT"
  };
  private static final String[] FRAME_LABELS = {"请求", "响应", "SSE头", "SSE块", "SSE结束", "心跳"};
  private static final char[] SPARK_BLOCKS = {'▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'};

  private final int topIps;
  private final int topPaths;

  public MetricsFormatter(final int topIps, final int topPaths) {
    this.topIps = topIps;
    this.topPaths = topPaths;
  }

  public String format(final MetricsSnapshot snapshot) {
    final Map<String, Long> totals = snapshot.totals();
    final Map<String, Long> deltas = snapshot.deltas();
    final Map<String, Long> gauges = snapshot.gauges();
    final Map<String, Long> peaks = snapshot.gaugePeaks();
    final Map<String, Long> buckets = snapshot.buckets();
    final Map<String, Long> classes = snapshot.statusClasses();
    final boolean server = "server".equals(snapshot.role());

    final StringBuilder out = new StringBuilder(8192);
    out.append(LINE).append('\n');
    out.append("  HTTP 代理监控快照\n");
    out.append("  ")
        .append(TIME_FORMAT.format(Instant.ofEpochSecond(snapshot.ts())))
        .append("  ·  ")
        .append(role(snapshot.role()))
        .append("  ·  周期 ")
        .append(snapshot.intervalSeconds())
        .append("s  ·  运行 ")
        .append(uptime(snapshot.uptimeSeconds()))
        .append('\n');
    out.append("  说明  ")
        .append(server ? "服务端侧指标；目标端指标见客户端 metrics.log" : "客户端侧指标；请求/SSE 指标见服务端 metrics.log")
        .append('\n');
    out.append(LINE).append('\n');

    // 概览：只放最关键的容量/健康/趋势信号，尽量一屏看完
    section(out, "概览");
    if (server) {
      appendServerOverview(out, snapshot, totals, deltas, gauges, peaks);
    } else {
      appendClientOverview(out, snapshot, totals, deltas, gauges, peaks);
    }

    out.append('\n').append(DIVIDER).append('\n');
    section(out, "详细指标");

    if (server) {
      section(out, "请求");
      row(out, "方法", joinCounts(snapshot.methods()));
      row(out, "状态", statusLine(classes, ""));
      row(out, "拦截", number(get(totals, "http.blocked")));
      row(
          out,
          "字节",
          "请求 "
              + bytes(get(totals, "http.requestBytes"))
              + "  ·  响应 "
              + bytes(get(totals, "http.responseBytes")));
      row(out, "请求大小", bucketLine(buckets, "size.request", SIZE_LABELS));
      row(out, "响应大小", bucketLine(buckets, "size.response", SIZE_LABELS));
      row(
          out,
          "最近60秒",
          sparkLine(snapshot.requestSeries())
              + "  峰值 "
              + seriesPeak(snapshot.requestSeries())
              + "/s");

      section(out, "趋势");
      row(out, "请求", trendLine(snapshot, "http.requests", false));
      row(out, "请求字节", trendLine(snapshot, "http.requestBytes", true));
      row(out, "响应字节", trendLine(snapshot, "http.responseBytes", true));
      row(out, "SSE 事件", trendLine(snapshot, "sse.events", false));
      row(out, "错误", trendLine(snapshot, "errors", false));

      section(out, "延迟");
      row(out, "服务端", bucketLine(buckets, "latency.server", LATENCY_LABELS));
      row(
          out,
          "",
          "平均 "
              + avg(get(totals, "latency.server.sumMs"), get(totals, "latency.server.count"), "ms")
              + "  ·  最大 "
              + ms(get(gauges, "latency.server.maxMs")));
      row(out, "目标端", bucketLine(buckets, "latency.target", LATENCY_LABELS));
      row(
          out,
          "",
          "平均 "
              + avg(get(totals, "latency.target.sumMs"), get(totals, "latency.target.count"), "ms")
              + "  ·  最大 "
              + ms(get(gauges, "latency.target.maxMs")));
      row(
          out,
          "SSE 时长",
          "平均 "
              + avg(get(totals, "duration.sse.sumMs"), get(totals, "duration.sse.count"), "ms")
              + "  ·  最大 "
              + ms(get(gauges, "duration.sse.maxMs")));

      section(out, "SSE");
      row(
          out,
          "流",
          "开始 "
              + number(get(totals, "sse.streams.started"))
              + "  ·  完成 "
              + number(get(totals, "sse.streams.completed"))
              + "  ·  中断 "
              + number(get(totals, "sse.streams.aborted")));
      row(
          out,
          "事件",
          number(get(totals, "sse.events"))
              + "  (+"
              + number(get(deltas, "sse.events"))
              + ")"
              + "  ·  字节 "
              + bytes(get(totals, "sse.bytes"))
              + "  ·  速率 "
              + rate(getRate(snapshot, "sse.events", "10s")));
      row(out, "平均每流", avg(get(totals, "sse.events"), get(totals, "sse.streams.started"), " 事件"));
      row(
          out,
          "最近60秒",
          sparkLine(snapshot.sseSeries()) + "  峰值 " + seriesPeak(snapshot.sseSeries()) + "/s");
    }

    // 客户端详细区也先展示目标端，再展示隧道，与概览主次一致
    if (!server) {
      section(out, "目标端");
      row(
          out,
          "请求",
          number(get(totals, "target.requests"))
              + "  ·  在途 "
              + get(gauges, "target.inFlight")
              + " (峰值 "
              + get(peaks, "target.inFlight")
              + ")"
              + "  ·  失败 "
              + number(get(totals, "target.failures")));
      row(out, "状态", statusLine(classes, "target."));
      row(
          out,
          "字节",
          "请求 "
              + bytes(get(totals, "target.requestBytes"))
              + "  ·  响应 "
              + bytes(get(totals, "target.responseBytes")));
      row(
          out,
          "SSE",
          "事件 "
              + number(get(totals, "target.sseEvents"))
              + "  ·  字节 "
              + bytes(get(totals, "target.sseBytes")));
      row(out, "延迟分桶", bucketLine(buckets, "latency.target", LATENCY_LABELS));
      row(
          out,
          "延迟",
          "平均 "
              + avg(get(totals, "latency.target.sumMs"), get(totals, "latency.target.count"), "ms")
              + "  ·  最大 "
              + ms(get(gauges, "latency.target.maxMs")));
      row(
          out,
          "SSE时长",
          "平均 "
              + avg(
                  get(totals, "duration.targetSse.sumMs"),
                  get(totals, "duration.targetSse.count"),
                  "ms")
              + "  ·  最大 "
              + ms(get(gauges, "duration.targetSse.maxMs")));

      section(out, "趋势");
      row(out, "目标请求", trendLine(snapshot, "target.requests", false));
      row(out, "响应字节", trendLine(snapshot, "target.responseBytes", true));
      row(out, "错误", trendLine(snapshot, "errors", false));
    }

    section(out, "隧道");
    row(out, "帧出", frameLine(snapshot.tunnelPacketsOut()));
    row(out, "帧入", frameLine(snapshot.tunnelPacketsIn()));
    row(
        out,
        "线上字节",
        "出 "
            + bytes(get(totals, "tunnel.bytesOut"))
            + "  ·  入 "
            + bytes(get(totals, "tunnel.bytesIn")));
    row(
        out,
        "原始字节",
        "出 "
            + bytes(get(totals, "tunnel.payloadOut"))
            + "  ·  入 "
            + bytes(get(totals, "tunnel.payloadIn")));
    row(
        out,
        "压缩率",
        "出 "
            + ratio(get(totals, "tunnel.bytesOut"), get(totals, "tunnel.payloadOut"))
            + "  ·  入 "
            + ratio(get(totals, "tunnel.bytesIn"), get(totals, "tunnel.payloadIn")));
    row(
        out,
        "压缩参数",
        "level " + SocketProtocol.compressionLevel() + "  ·  窗口 " + SocketProtocol.windowLabel());
    row(
        out,
        "心跳",
        "出 "
            + number(get(totals, "tunnel.heartbeatsOut"))
            + "  ·  入 "
            + number(get(totals, "tunnel.heartbeatsIn")));
    row(
        out,
        "连接",
        "活跃 "
            + get(gauges, "tunnel.active")
            + "  ·  打开 "
            + number(get(totals, "tunnel.opens"))
            + "  ·  关闭 "
            + number(get(totals, "tunnel.closes")));
    if (server) {
      row(
          out,
          "队列",
          "tasks "
              + get(gauges, "server.tasks")
              + " (峰值 "
              + get(peaks, "server.tasks")
              + ")"
              + "  ·  packets "
              + get(gauges, "server.packets")
              + " (峰值 "
              + get(peaks, "server.packets")
              + ")");
    }

    if (server) {
      section(out, "IP TOP " + topIps + (snapshot.ipsFromPreviousPeriod() ? "（最近一次非空周期）" : ""));
      if (snapshot.ipsFromPreviousPeriod()) {
        out.append("  注：本周期无 IP 数据，以下为最近一次非空周期\n");
      }
      out.append("  ")
          .append(padRight("IP", 18))
          .append(padLeft("请求", 8))
          .append(padLeft("拦截", 6))
          .append(padLeft("请求字节", 10))
          .append(padLeft("响应字节", 10))
          .append(padLeft("错误", 6))
          .append(padLeft("在途", 6))
          .append('\n');
      out.append("  ").append("─".repeat(66)).append('\n');
      if (snapshot.ips().isEmpty()) {
        out.append("  （暂无数据）\n");
      } else {
        for (final MetricsSnapshot.IpRow row : topIps(snapshot.ips(), topIps)) {
          out.append("  ")
              .append(padRight(fit(row.ip(), 18), 18))
              .append(padLeft(number(row.requests()), 8))
              .append(padLeft(number(row.blocked()), 6))
              .append(padLeft(bytes(row.requestBytes()), 10))
              .append(padLeft(bytes(row.responseBytes()), 10))
              .append(padLeft(number(row.errors()), 6))
              .append(padLeft(number(row.inFlight()), 6))
              .append('\n');
        }
      }

      section(out, "路径 TOP " + topPaths + (snapshot.pathsFromPreviousPeriod() ? "（最近一次非空周期）" : ""));
      if (snapshot.pathsFromPreviousPeriod()) {
        out.append("  注：本周期无路径数据，以下为最近一次非空周期\n");
      }
      out.append("  ")
          .append(padRight("路径", 34))
          .append(padLeft("请求", 8))
          .append(padLeft("请求字节", 10))
          .append(padLeft("响应字节", 10))
          .append(padLeft("错误", 6))
          .append('\n');
      out.append("  ").append("─".repeat(70)).append('\n');
      if (snapshot.paths().isEmpty()) {
        out.append("  （暂无数据）\n");
      } else {
        for (final MetricsSnapshot.PathRow row : topPaths(snapshot.paths(), topPaths)) {
          out.append("  ")
              .append(padRight(fit(row.path(), 34), 34))
              .append(padLeft(number(row.requests()), 8))
              .append(padLeft(bytes(row.requestBytes()), 10))
              .append(padLeft(bytes(row.responseBytes()), 10))
              .append(padLeft(number(row.errors()), 6))
              .append('\n');
        }
      }
    }

    section(out, "错误");
    row(out, "分类", errorLine(snapshot.errorsByCategory()));

    final MetricsSnapshot.JvmSnapshot jvm = snapshot.jvm();
    section(out, "JVM");
    row(
        out,
        "堆",
        jvm.heapUsedMb() + " / " + jvm.heapMaxMb() + " MB  (已提交 " + jvm.heapCommittedMb() + " MB)");
    row(out, "非堆", jvm.nonHeapUsedMb() + " MB");
    row(out, "线程 / GC", jvm.threads() + "  ·  " + jvm.gcCount() + " 次 / " + jvm.gcTimeMs() + " ms");
    row(out, "CPU / 类", cpu(jvm.processCpuLoad()) + "  ·  类 " + number(jvm.loadedClasses()));

    final MetricsSnapshot.StorageSnapshot storage = snapshot.storage();
    section(out, "存储");
    row(
        out,
        "队列",
        storage.queueSize()
            + "  ·  已写 "
            + number(storage.written())
            + "  ·  丢弃 "
            + number(storage.dropped()));
    row(out, "写入耗时", storage.lastWriteMs() + " ms  ·  文件写失败 " + number(storage.fileFailures()));
    row(out, "文件", storage.filePath());
    row(out, "数据库", storage.databasePath());

    out.append('\n').append(LINE).append('\n');
    out.append("  watch -n 1 cat ")
        .append(fileName(storage.filePath()))
        .append("    ·    历史趋势查询请使用 SQLite\n");
    out.append(LINE).append('\n');
    return out.toString();
  }

  /** 服务端概览：请求/SSE 为主 */
  private static void appendServerOverview(
      final StringBuilder out,
      final MetricsSnapshot snapshot,
      final Map<String, Long> totals,
      final Map<String, Long> deltas,
      final Map<String, Long> gauges,
      final Map<String, Long> peaks) {
    row(out, "状态", health(snapshot));
    row(
        out,
        "总请求",
        number(get(totals, "http.requests")) + "  (+" + number(get(deltas, "http.requests")) + ")");
    row(out, "在途 / 峰值", get(gauges, "requests.inFlight") + " / " + get(peaks, "requests.inFlight"));
    row(out, "失败", number(get(totals, "requests.failed")));
    row(out, "拦截", number(get(totals, "http.blocked")));
    row(
        out,
        "速率",
        "10s "
            + rate(getRate(snapshot, "http.requests", "10s"))
            + "  ·  1m "
            + rate(getRate(snapshot, "http.requests", "1m")));
    row(
        out,
        "延迟",
        "平均 "
            + avg(get(totals, "latency.server.sumMs"), get(totals, "latency.server.count"), "ms")
            + "  ·  最大 "
            + ms(get(gauges, "latency.server.maxMs")));
    row(
        out,
        "响应 / 错误",
        bytes(get(totals, "http.responseBytes")) + "  ·  错误 " + number(get(totals, "errors")));
    row(
        out,
        "SSE",
        "事件 "
            + number(get(totals, "sse.events"))
            + "  ·  中断 "
            + number(get(totals, "sse.streams.aborted")));
    row(out, "隧道", tunnelSummary(totals, gauges));
    row(out, "趋势 请求", compactTrendLine(snapshot, "http.requests", false));
    row(out, "趋势 请求字节", compactTrendLine(snapshot, "http.requestBytes", true));
    row(out, "趋势 响应字节", compactTrendLine(snapshot, "http.responseBytes", true));
    row(out, "趋势 错误", compactTrendLine(snapshot, "errors", false));
  }

  /** 客户端概览：目标端请求/延迟/失败为主 */
  private static void appendClientOverview(
      final StringBuilder out,
      final MetricsSnapshot snapshot,
      final Map<String, Long> totals,
      final Map<String, Long> deltas,
      final Map<String, Long> gauges,
      final Map<String, Long> peaks) {
    row(out, "状态", health(snapshot));
    row(
        out,
        "目标请求",
        number(get(totals, "target.requests"))
            + "  (+"
            + number(get(deltas, "target.requests"))
            + ")");
    row(out, "在途 / 峰值", get(gauges, "target.inFlight") + " / " + get(peaks, "target.inFlight"));
    row(out, "失败", number(get(totals, "target.failures")));
    row(
        out,
        "速率",
        "10s "
            + rate(getRate(snapshot, "target.requests", "10s"))
            + "  ·  1m "
            + rate(getRate(snapshot, "target.requests", "1m")));
    row(
        out,
        "延迟",
        "平均 "
            + avg(get(totals, "latency.target.sumMs"), get(totals, "latency.target.count"), "ms")
            + "  ·  最大 "
            + ms(get(gauges, "latency.target.maxMs")));
    row(
        out,
        "响应 / 错误",
        bytes(get(totals, "target.responseBytes")) + "  ·  错误 " + number(get(totals, "errors")));
    row(
        out,
        "SSE",
        "事件 "
            + number(get(totals, "target.sseEvents"))
            + "  ·  字节 "
            + bytes(get(totals, "target.sseBytes")));
    row(out, "隧道", tunnelSummary(totals, gauges));
    row(out, "趋势 目标请求", compactTrendLine(snapshot, "target.requests", false));
    row(out, "趋势 响应字节", compactTrendLine(snapshot, "target.responseBytes", true));
    row(out, "趋势 错误", compactTrendLine(snapshot, "errors", false));
  }

  private static String tunnelSummary(
      final Map<String, Long> totals, final Map<String, Long> gauges) {
    return "出 "
        + ratioCompact(get(totals, "tunnel.bytesOut"), get(totals, "tunnel.payloadOut"))
        + "  ·  入 "
        + ratioCompact(get(totals, "tunnel.bytesIn"), get(totals, "tunnel.payloadIn"))
        + "  ·  活跃 "
        + get(gauges, "tunnel.active")
        + "  ·  level "
        + SocketProtocol.compressionLevel()
        + "/"
        + SocketProtocol.windowLabel();
  }

  private static void section(final StringBuilder out, final String title) {
    out.append('\n').append("▌ ").append(title).append('\n');
  }

  private static void row(final StringBuilder out, final String label, final String value) {
    out.append("  ").append(padRight(label, 14)).append(value).append('\n');
  }

  private static String health(final MetricsSnapshot snapshot) {
    final long failed = get(snapshot.deltas(), "requests.failed");
    final long errors = get(snapshot.deltas(), "errors");
    final long targetFailures = get(snapshot.deltas(), "target.failures");
    return failed > 0 || errors > 0 || targetFailures > 0 ? "● 有错误" : "● 正常";
  }

  private static String trendLine(
      final MetricsSnapshot snapshot, final String metric, final boolean byteMetric) {
    return trendValue(snapshot, metric, "1m", byteMetric)
        + "  ·  10分钟 "
        + trendValue(snapshot, metric, "10m", byteMetric)
        + "  ·  1小时 "
        + trendValue(snapshot, metric, "1h", byteMetric)
        + "  ·  24小时 "
        + trendValue(snapshot, metric, "24h", byteMetric);
  }

  /** 概览用紧凑趋势：1m / 10m / 1h / 24h */
  private static String compactTrendLine(
      final MetricsSnapshot snapshot, final String metric, final boolean byteMetric) {
    return "1m "
        + trendValue(snapshot, metric, "1m", byteMetric)
        + "  ·  10m "
        + trendValue(snapshot, metric, "10m", byteMetric)
        + "  ·  1h "
        + trendValue(snapshot, metric, "1h", byteMetric)
        + "  ·  24h "
        + trendValue(snapshot, metric, "24h", byteMetric);
  }

  private static String trendValue(
      final MetricsSnapshot snapshot,
      final String metric,
      final String window,
      final boolean bytes) {
    final long value = snapshot.trendTotals().getOrDefault(metric + "@" + window, 0L);
    return bytes ? bytes(value) : number(value);
  }

  private static String sparkLine(final List<Long> series) {
    if (series.isEmpty()) {
      return "（采样中）";
    }
    long max = 0;
    for (final long value : series) {
      max = Math.max(max, value);
    }
    if (max <= 0) {
      return "▁".repeat(series.size());
    }
    final StringBuilder out = new StringBuilder(series.size());
    for (final long value : series) {
      final int index = (int) Math.round(value * (SPARK_BLOCKS.length - 1) / (double) max);
      out.append(SPARK_BLOCKS[Math.max(0, Math.min(index, SPARK_BLOCKS.length - 1))]);
    }
    return out.toString();
  }

  private static long seriesPeak(final List<Long> series) {
    long max = 0;
    for (final long value : series) {
      max = Math.max(max, value);
    }
    return max;
  }

  private static List<MetricsSnapshot.IpRow> topIps(
      final List<MetricsSnapshot.IpRow> rows, final int limit) {
    final List<MetricsSnapshot.IpRow> result = new ArrayList<>(Math.min(rows.size(), limit));
    for (int i = 0; i < rows.size() && result.size() < limit; i++) {
      result.add(rows.get(i));
    }
    return result;
  }

  private static List<MetricsSnapshot.PathRow> topPaths(
      final List<MetricsSnapshot.PathRow> rows, final int limit) {
    final List<MetricsSnapshot.PathRow> result = new ArrayList<>(Math.min(rows.size(), limit));
    for (int i = 0; i < rows.size() && result.size() < limit; i++) {
      result.add(rows.get(i));
    }
    return result;
  }

  private static String frameLine(final Map<String, Long> packets) {
    final List<String> parts = new ArrayList<>();
    for (int i = 0; i < FRAME_NAMES.length; i++) {
      final long value = get(packets, FRAME_NAMES[i]);
      if (value > 0 || "REQUEST".equals(FRAME_NAMES[i]) || "RESPONSE".equals(FRAME_NAMES[i])) {
        parts.add(FRAME_LABELS[i] + " " + number(value));
      }
    }
    return String.join("  ·  ", parts);
  }

  private static String bucketLine(
      final Map<String, Long> buckets, final String prefix, final String[] labels) {
    final long total = get(buckets, prefix + ".total");
    final List<String> parts = new ArrayList<>();
    for (final String label : labels) {
      parts.add(label + " " + percent(get(buckets, prefix + "." + label), total));
    }
    return String.join("  ·  ", parts);
  }

  private static String statusLine(final Map<String, Long> classes, final String prefix) {
    return "2xx "
        + number(get(classes, prefix + "2xx"))
        + "  ·  3xx "
        + number(get(classes, prefix + "3xx"))
        + "  ·  4xx "
        + number(get(classes, prefix + "4xx"))
        + "  ·  5xx "
        + number(get(classes, prefix + "5xx"));
  }

  private static String joinCounts(final Map<String, Long> counts) {
    if (counts.isEmpty()) {
      return "无";
    }
    final List<String> parts = new ArrayList<>();
    counts.entrySet().stream()
        .sorted(Map.Entry.<String, Long>comparingByValue().reversed())
        .limit(8)
        .forEach(entry -> parts.add(entry.getKey() + " " + number(entry.getValue())));
    return String.join("  ·  ", parts);
  }

  private static String errorLine(final Map<String, Long> errors) {
    if (errors.isEmpty()) {
      return "无";
    }
    final List<String> parts = new ArrayList<>();
    errors.entrySet().stream()
        .sorted(Map.Entry.<String, Long>comparingByValue().reversed())
        .limit(6)
        .forEach(entry -> parts.add(entry.getKey() + " " + number(entry.getValue())));
    return String.join("  ·  ", parts);
  }

  private static double getRate(
      final MetricsSnapshot snapshot, final String name, final String window) {
    return snapshot.rates().getOrDefault(name + "@" + window, 0.0);
  }

  private static long get(final Map<String, Long> map, final String key) {
    return map.getOrDefault(key, 0L);
  }

  private static String number(final long value) {
    return String.format(Locale.ROOT, "%,d", value);
  }

  private static String bytes(final long value) {
    if (value < 1024) {
      return value + " B";
    }
    final double kb = value / 1024.0;
    if (kb < 1024) {
      return String.format(Locale.ROOT, "%.1f KB", kb);
    }
    final double mb = kb / 1024.0;
    if (mb < 1024) {
      return String.format(Locale.ROOT, "%.1f MB", mb);
    }
    return String.format(Locale.ROOT, "%.2f GB", mb / 1024.0);
  }

  private static String rate(final double value) {
    return String.format(Locale.ROOT, "%.1f/s", value);
  }

  private static String percent(final long part, final long total) {
    if (total <= 0) {
      return "-";
    }
    return String.format(Locale.ROOT, "%.1f%%", part * 100.0 / total);
  }

  private static String ratio(final long wire, final long payload) {
    if (payload <= 0) {
      return "-";
    }
    final double ratio = wire * 100.0 / payload;
    return String.format(Locale.ROOT, "%.1f%% (节省 %.1f%%)", ratio, 100.0 - ratio);
  }

  private static String ratioCompact(final long wire, final long payload) {
    if (payload <= 0) {
      return "-";
    }
    return String.format(Locale.ROOT, "%.1f%%", wire * 100.0 / payload);
  }

  private static String avg(final long sum, final long count, final String unit) {
    if (count <= 0) {
      return "-";
    }
    return String.format(Locale.ROOT, "%.1f%s", (double) sum / count, unit);
  }

  private static String ms(final long value) {
    if (value < 1000) {
      return value + "ms";
    }
    return String.format(Locale.ROOT, "%.1fs", value / 1000.0);
  }

  private static String cpu(final double load) {
    return load < 0 ? "-" : String.format(Locale.ROOT, "%.1f%%", load * 100.0);
  }

  private static String uptime(final long seconds) {
    final long hours = seconds / 3600;
    final long minutes = (seconds % 3600) / 60;
    if (hours > 0) {
      return hours + "小时" + minutes + "分";
    }
    return minutes + "分" + (seconds % 60) + "秒";
  }

  private static String role(final String role) {
    if ("server".equals(role)) {
      return "服务端";
    }
    if ("client".equals(role)) {
      return "客户端";
    }
    return role;
  }

  private static String fileName(final String path) {
    try {
      return Path.of(path).getFileName().toString();
    } catch (RuntimeException e) {
      return path;
    }
  }

  private static String fit(final String value, final int max) {
    if (value == null) {
      return "";
    }
    final StringBuilder safe = new StringBuilder(value.length());
    for (int i = 0; i < value.length(); i++) {
      final char c = value.charAt(i);
      safe.append(c < 0x20 || c == 0x7F ? '?' : c);
    }
    final String clean = safe.toString();
    return clean.length() <= max ? clean : clean.substring(0, max - 3) + "...";
  }

  private static String padRight(final String value, final int width) {
    final int current = displayWidth(value);
    return current >= width ? value : value + " ".repeat(width - current);
  }

  private static String padLeft(final String value, final int width) {
    final int current = displayWidth(value);
    return current >= width ? value : " ".repeat(width - current) + value;
  }

  /** 中文/全角字符按 2 列计算，保证终端对齐 */
  private static int displayWidth(final String value) {
    int width = 0;
    for (int i = 0; i < value.length(); ) {
      final int codePoint = value.codePointAt(i);
      width += isWide(codePoint) ? 2 : 1;
      i += Character.charCount(codePoint);
    }
    return width;
  }

  private static boolean isWide(final int codePoint) {
    return (codePoint >= 0x1100 && codePoint <= 0x115F)
        || (codePoint >= 0x2E80 && codePoint <= 0xA4CF)
        || (codePoint >= 0xAC00 && codePoint <= 0xD7A3)
        || (codePoint >= 0xF900 && codePoint <= 0xFAFF)
        || (codePoint >= 0xFE30 && codePoint <= 0xFE4F)
        || (codePoint >= 0xFF00 && codePoint <= 0xFF60)
        || (codePoint >= 0xFFE0 && codePoint <= 0xFFE6);
  }
}
