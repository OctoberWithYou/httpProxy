package com.httpproxy.monitor;

import com.httpproxy.protocol.FrameType;
import java.lang.management.GarbageCollectorMXBean;
import java.lang.management.ManagementFactory;
import java.lang.management.MemoryUsage;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicLongArray;
import java.util.concurrent.atomic.AtomicReference;
import java.util.concurrent.atomic.LongAdder;
import java.util.function.LongSupplier;
import lombok.extern.slf4j.Slf4j;

/**
 * 监控门面。
 *
 * <p>热路径只做 {@link LongAdder}/{@link AtomicLong} 自增和当前周期 map 查找；1 秒采样线程维护速率 窗口，10
 * 秒汇总线程生成快照：覆盖写中文实时文件，同时异步写入 SQLite 时间序列。
 *
 * <p>内存有界：per-IP/per-path 只保留当前周期，汇总后换新表；速率窗口固定 60 个槽；SQLite 队列有界。
 */
@Slf4j
public final class Monitor {

  private static final AtomicBoolean STARTED = new AtomicBoolean(false);
  private static final AtomicBoolean SHUTDOWN_HOOK_REGISTERED = new AtomicBoolean(false);
  private static final Object REPORT_LOCK = new Object();
  private static final Map<String, Long> LAST_TOTALS = new ConcurrentHashMap<>();

  /** 标准 HTTP 方法；其余方法统一归入 OTHER，避免 METHODS 基数无界增长 */
  private static final Set<String> STANDARD_METHODS =
      Set.of("GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT");

  private static volatile boolean enabled = false;
  private static volatile MetricsConfig config;
  private static volatile MetricsFormatter formatter;
  private static volatile MetricsFileWriter fileWriter;
  private static volatile SqliteMetricsStore store;
  private static volatile RateWindow rateWindow;
  private static volatile String role = "unknown";
  private static volatile ScheduledExecutorService sampleScheduler;
  private static volatile ScheduledExecutorService reportScheduler;

  private static final LongAdder HTTP_REQUESTS = new LongAdder();
  private static final LongAdder HTTP_BLOCKED = new LongAdder();
  private static final LongAdder HTTP_REQUEST_BYTES = new LongAdder();
  private static final LongAdder HTTP_RESPONSE_BYTES = new LongAdder();
  private static final LongAdder SSE_EVENTS = new LongAdder();
  private static final LongAdder SSE_BYTES = new LongAdder();
  private static final LongAdder SSE_STREAMS_STARTED = new LongAdder();
  private static final LongAdder SSE_STREAMS_COMPLETED = new LongAdder();
  private static final LongAdder SSE_STREAMS_ABORTED = new LongAdder();
  private static final LongAdder REQUESTS_COMPLETED = new LongAdder();
  private static final LongAdder REQUESTS_FAILED = new LongAdder();
  private static final LongAdder REQUESTS_DURATION_MS = new LongAdder();
  private static final AtomicLong REQUESTS_IN_FLIGHT = new AtomicLong();
  private static final AtomicLong REQUESTS_IN_FLIGHT_PEAK = new AtomicLong();

  private static final LongAdder TUNNEL_OPENS = new LongAdder();
  private static final LongAdder TUNNEL_CLOSES = new LongAdder();
  private static final LongAdder TUNNEL_PACKETS_OUT = new LongAdder();
  private static final LongAdder TUNNEL_PACKETS_IN = new LongAdder();
  private static final LongAdder TUNNEL_BYTES_OUT = new LongAdder();
  private static final LongAdder TUNNEL_BYTES_IN = new LongAdder();
  private static final LongAdder TUNNEL_PAYLOAD_OUT = new LongAdder();
  private static final LongAdder TUNNEL_PAYLOAD_IN = new LongAdder();
  private static final LongAdder TUNNEL_HEARTBEATS_OUT = new LongAdder();
  private static final LongAdder TUNNEL_HEARTBEATS_IN = new LongAdder();
  private static final LongAdder[] TUNNEL_PACKETS_OUT_BY_TYPE =
      new LongAdder[FrameType.values().length];
  private static final LongAdder[] TUNNEL_PACKETS_IN_BY_TYPE =
      new LongAdder[FrameType.values().length];

  private static final LongAdder TARGET_REQUESTS = new LongAdder();
  private static final LongAdder TARGET_REQUEST_BYTES = new LongAdder();
  private static final LongAdder TARGET_RESPONSE_BYTES = new LongAdder();
  private static final LongAdder TARGET_SSE_EVENTS = new LongAdder();
  private static final LongAdder TARGET_SSE_BYTES = new LongAdder();
  private static final LongAdder TARGET_FAILURES = new LongAdder();
  private static final AtomicLong TARGET_IN_FLIGHT = new AtomicLong();
  private static final AtomicLong TARGET_IN_FLIGHT_PEAK = new AtomicLong();

  private static final LongAdder ERRORS = new LongAdder();
  private static final Map<String, LongAdder> ERROR_CATEGORIES = new ConcurrentHashMap<>();
  private static final Map<String, LongAdder> METHODS = new ConcurrentHashMap<>();
  private static final AtomicLongArray STATUS_CODES = new AtomicLongArray(600);
  private static final AtomicLongArray TARGET_STATUS_CODES = new AtomicLongArray(600);

  private static final BucketCounter SERVER_LATENCY = BucketCounter.latency();
  private static final BucketCounter TARGET_LATENCY = BucketCounter.latency();
  private static final BucketCounter TARGET_SSE_DURATION = BucketCounter.latency();
  private static final BucketCounter SSE_DURATION = BucketCounter.latency();
  private static final BucketCounter REQUEST_SIZE = BucketCounter.size();
  private static final BucketCounter RESPONSE_SIZE = BucketCounter.size();
  private static final BucketCounter TARGET_RESPONSE_SIZE = BucketCounter.size();

  private static final AtomicReference<ConcurrentHashMap<String, IpUsage>> IP_MAP =
      new AtomicReference<>(new ConcurrentHashMap<>());
  private static final AtomicReference<ConcurrentHashMap<String, PathUsage>> PATH_MAP =
      new AtomicReference<>(new ConcurrentHashMap<>());

  private static final Map<String, LongSupplier> GAUGES = new ConcurrentHashMap<>();
  private static final Map<String, AtomicLong> GAUGE_PEAKS = new ConcurrentHashMap<>();
  private static volatile List<MetricsSnapshot.IpRow> lastIps = List.of();
  private static volatile List<MetricsSnapshot.PathRow> lastPaths = List.of();

  private static final String[] RATE_NAMES = {
    "http.requests",
    "http.requestBytes",
    "http.responseBytes",
    "sse.events",
    "sse.bytes",
    "tunnel.bytesOut",
    "tunnel.bytesIn",
    "target.requests",
    "errors"
  };

  private static final LongSupplier[] RATE_SUPPLIERS = {
    HTTP_REQUESTS::sum,
    HTTP_REQUEST_BYTES::sum,
    HTTP_RESPONSE_BYTES::sum,
    SSE_EVENTS::sum,
    SSE_BYTES::sum,
    TUNNEL_BYTES_OUT::sum,
    TUNNEL_BYTES_IN::sum,
    TARGET_REQUESTS::sum,
    ERRORS::sum
  };

  private static final List<String> DELTA_NAMES =
      List.of(
          "http.requests",
          "http.blocked",
          "http.requestBytes",
          "http.responseBytes",
          "sse.events",
          "sse.bytes",
          "requests.completed",
          "requests.failed",
          "tunnel.packetsOut",
          "tunnel.packetsIn",
          "tunnel.bytesOut",
          "tunnel.bytesIn",
          "target.requests",
          "target.failures",
          "target.responseBytes",
          "errors");

  static {
    for (int i = 0; i < FrameType.values().length; i++) {
      TUNNEL_PACKETS_OUT_BY_TYPE[i] = new LongAdder();
      TUNNEL_PACKETS_IN_BY_TYPE[i] = new LongAdder();
    }
  }

  private Monitor() {}

  /** 启动监控；重复调用只生效一次 */
  public static void start(final String monitorRole) {
    if (!STARTED.compareAndSet(false, true)) {
      return;
    }
    config = MetricsConfig.fromSystemProperties();
    if (!config.enabled()) {
      log.info("指标监控已关闭");
      return;
    }
    role = monitorRole;
    formatter = new MetricsFormatter(config.fileTopIps(), config.fileTopPaths());
    fileWriter = new MetricsFileWriter(config.file());
    store = new SqliteMetricsStore(config);
    store.start();
    if (SHUTDOWN_HOOK_REGISTERED.compareAndSet(false, true)) {
      // hook 每次读取当前 store，支持测试中 stop 后重新 start
      Runtime.getRuntime()
          .addShutdownHook(
              new Thread(
                  () -> {
                    final SqliteMetricsStore current = store;
                    if (current != null) {
                      current.close();
                    }
                  },
                  "metrics-shutdown"));
    }
    rateWindow = new RateWindow(RATE_NAMES, RATE_SUPPLIERS);
    registerBuiltInGauges();
    enabled = true;

    // 采样与汇总拆成两个独立调度器：趋势查询较慢时不会拖住 1 秒采样
    sampleScheduler = newScheduler("metrics-sampler");
    reportScheduler = newScheduler("metrics-reporter");
    sampleScheduler.scheduleAtFixedRate(Monitor::sample, 1L, 1L, TimeUnit.SECONDS);
    reportScheduler.scheduleAtFixedRate(
        Monitor::report, config.intervalSeconds(), config.intervalSeconds(), TimeUnit.SECONDS);
    log.info(
        "指标监控已启动: 角色={}, 周期={}s, 文件={}, 数据库={}",
        monitorRole,
        config.intervalSeconds(),
        config.file().toAbsolutePath(),
        config.database().toAbsolutePath());
  }

  /** 停止监控并复位静态状态，使测试可以重新 start */
  public static void stop() {
    enabled = false;
    shutdown(sampleScheduler);
    shutdown(reportScheduler);
    // 与 report 互斥后再关闭 store/复位字段，避免 report 正在写文件或落库时被抽空
    synchronized (REPORT_LOCK) {
      final SqliteMetricsStore currentStore = store;
      if (currentStore != null) {
        currentStore.close();
      }
      resetFields();
      resetCounters();
    }
    STARTED.set(false);
  }

  private static ScheduledExecutorService newScheduler(final String threadName) {
    return Executors.newSingleThreadScheduledExecutor(
        runnable -> {
          final Thread thread = new Thread(runnable, threadName);
          thread.setDaemon(true);
          return thread;
        });
  }

  private static void shutdown(final ScheduledExecutorService executor) {
    if (executor == null) {
      return;
    }
    executor.shutdownNow();
    try {
      executor.awaitTermination(2L, TimeUnit.SECONDS);
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
    }
  }

  private static void resetFields() {
    // config 保留：停止瞬间可能仍有已通过 enabled 检查的业务线程读取 maxIps/maxPaths，
    // 下次 start 会用系统属性重新构造，不影响测试重启。
    formatter = null;
    fileWriter = null;
    store = null;
    rateWindow = null;
    role = "unknown";
    sampleScheduler = null;
    reportScheduler = null;
    lastIps = List.of();
    lastPaths = List.of();
    LAST_TOTALS.clear();
    GAUGE_PEAKS.clear();
  }

  private static void resetCounters() {
    HTTP_REQUESTS.reset();
    HTTP_BLOCKED.reset();
    HTTP_REQUEST_BYTES.reset();
    HTTP_RESPONSE_BYTES.reset();
    SSE_EVENTS.reset();
    SSE_BYTES.reset();
    SSE_STREAMS_STARTED.reset();
    SSE_STREAMS_COMPLETED.reset();
    SSE_STREAMS_ABORTED.reset();
    REQUESTS_COMPLETED.reset();
    REQUESTS_FAILED.reset();
    REQUESTS_DURATION_MS.reset();
    REQUESTS_IN_FLIGHT.set(0L);
    REQUESTS_IN_FLIGHT_PEAK.set(0L);
    for (int i = 0; i < TUNNEL_PACKETS_OUT_BY_TYPE.length; i++) {
      TUNNEL_PACKETS_OUT_BY_TYPE[i].reset();
      TUNNEL_PACKETS_IN_BY_TYPE[i].reset();
    }
    TUNNEL_OPENS.reset();
    TUNNEL_CLOSES.reset();
    TUNNEL_PACKETS_OUT.reset();
    TUNNEL_PACKETS_IN.reset();
    TUNNEL_BYTES_OUT.reset();
    TUNNEL_BYTES_IN.reset();
    TUNNEL_PAYLOAD_OUT.reset();
    TUNNEL_PAYLOAD_IN.reset();
    TUNNEL_HEARTBEATS_OUT.reset();
    TUNNEL_HEARTBEATS_IN.reset();
    TARGET_REQUESTS.reset();
    TARGET_REQUEST_BYTES.reset();
    TARGET_RESPONSE_BYTES.reset();
    TARGET_SSE_EVENTS.reset();
    TARGET_SSE_BYTES.reset();
    TARGET_FAILURES.reset();
    TARGET_IN_FLIGHT.set(0L);
    TARGET_IN_FLIGHT_PEAK.set(0L);
    ERRORS.reset();
    ERROR_CATEGORIES.clear();
    METHODS.clear();
    for (int i = 0; i < STATUS_CODES.length(); i++) {
      STATUS_CODES.set(i, 0L);
      TARGET_STATUS_CODES.set(i, 0L);
    }
    SERVER_LATENCY.reset();
    TARGET_LATENCY.reset();
    TARGET_SSE_DURATION.reset();
    SSE_DURATION.reset();
    REQUEST_SIZE.reset();
    RESPONSE_SIZE.reset();
    TARGET_RESPONSE_SIZE.reset();
    IP_MAP.set(new ConcurrentHashMap<>());
    PATH_MAP.set(new ConcurrentHashMap<>());
  }

  public static boolean isEnabled() {
    return enabled;
  }

  public static void registerGauge(final String name, final LongSupplier supplier) {
    GAUGES.put(name, supplier);
  }

  /** 服务端入口：请求总数 + 在途 + per-IP/per-path + 方法 */
  public static void requestStarted(final RequestContext context) {
    if (!enabled) {
      return;
    }
    HTTP_REQUESTS.increment();
    HTTP_REQUEST_BYTES.add(context.requestBytes());
    final long inFlight = REQUESTS_IN_FLIGHT.incrementAndGet();
    REQUESTS_IN_FLIGHT_PEAK.accumulateAndGet(inFlight, Math::max);
    METHODS.computeIfAbsent(normalizeMethod(context.method()), key -> new LongAdder()).increment();
    REQUEST_SIZE.record(context.requestBytes());

    final IpUsage ip = ipUsage(context.ip());
    ip.requests.increment();
    ip.requestBytes.add(context.requestBytes());
    ip.inFlight.incrementAndGet();

    final PathUsage path = pathUsage(context.path());
    path.requests.increment();
    path.requestBytes.add(context.requestBytes());
  }

  /** 白名单拦截 */
  public static void requestBlocked(final String ip) {
    if (!enabled) {
      return;
    }
    // 被拦截的请求不计入 http.requests，保持“总请求/方法/状态”口径一致；
    // 面板通过独立的 blocked 字段展示拦截量。
    HTTP_BLOCKED.increment();
    ipUsage(ip).blocked.increment();
  }

  /** 普通响应完成 */
  public static void requestCompleted(
      final RequestContext context, final int status, final long responseBytes) {
    if (!enabled) {
      return;
    }
    final long elapsedMs = elapsedMs(context);
    recordStatus(status);
    HTTP_RESPONSE_BYTES.add(responseBytes);
    RESPONSE_SIZE.record(responseBytes);
    SERVER_LATENCY.record(elapsedMs);
    REQUESTS_COMPLETED.increment();
    REQUESTS_DURATION_MS.add(elapsedMs);
    finishRequest(context);
    final IpUsage ip = ipUsage(context.ip());
    ip.responseBytes.add(responseBytes);
    pathUsage(context.path()).responseBytes.add(responseBytes);
  }

  public static void sseStreamStarted(final int status) {
    if (!enabled) {
      return;
    }
    SSE_STREAMS_STARTED.increment();
    recordStatus(status);
  }

  /** SSE 事件块 */
  public static void sseEvent(final RequestContext context, final long bytes) {
    if (!enabled) {
      return;
    }
    SSE_EVENTS.increment();
    SSE_BYTES.add(bytes);
    HTTP_RESPONSE_BYTES.add(bytes);
    ipUsage(context.ip()).responseBytes.add(bytes);
    pathUsage(context.path()).responseBytes.add(bytes);
  }

  /** SSE 流正常结束 */
  public static void sseStreamCompleted(final RequestContext context) {
    if (!enabled) {
      return;
    }
    SSE_STREAMS_COMPLETED.increment();
    final long elapsedMs = elapsedMs(context);
    // SSE 时长单独统计，避免长流把普通请求的 P50/P99 淹没
    SSE_DURATION.record(elapsedMs);
    REQUESTS_COMPLETED.increment();
    REQUESTS_DURATION_MS.add(elapsedMs);
    finishRequest(context);
  }

  public static void sseStreamAborted() {
    if (!enabled) {
      return;
    }
    SSE_STREAMS_ABORTED.increment();
  }

  /**
   * 单个 SSE 流的生命周期标记。
   *
   * <p>只有响应头成功发送后（{@link #markStarted(int)}）才允许记录 aborted，从而保证 aborted 不会大于 started；重复的异常回调也只会记一次。
   */
  public static final class SseStreamTracker {
    private final AtomicBoolean headersSent = new AtomicBoolean(false);

    public void markStarted(final int status) {
      headersSent.set(true);
      Monitor.sseStreamStarted(status);
    }

    /** 头已发送时记录一次中断；返回是否实际记录 */
    public boolean abortIfStarted() {
      if (headersSent.compareAndSet(true, false)) {
        Monitor.sseStreamAborted();
        return true;
      }
      return false;
    }

    /** SSE 正常结束，复位标记，确保收尾阶段异常不会误记 aborted */
    public void complete() {
      headersSent.set(false);
    }

    /** 响应头是否已经发送 */
    public boolean headersSent() {
      return headersSent.get();
    }
  }

  /** 请求异常/中断 */
  public static void requestAborted(final RequestContext context, final String category) {
    if (!enabled) {
      return;
    }
    REQUESTS_FAILED.increment();
    error(category);
    SERVER_LATENCY.record(elapsedMs(context));
    finishRequest(context);
    ipUsage(context.ip()).errors.increment();
    pathUsage(context.path()).errors.increment();
  }

  public static void targetStarted(final int requestBytes) {
    if (!enabled) {
      return;
    }
    TARGET_REQUESTS.increment();
    TARGET_REQUEST_BYTES.add(requestBytes);
    final long inFlight = TARGET_IN_FLIGHT.incrementAndGet();
    TARGET_IN_FLIGHT_PEAK.accumulateAndGet(inFlight, Math::max);
  }

  public static void targetCompleted(
      final int status, final long responseBytes, final long elapsedNanos) {
    if (!enabled) {
      return;
    }
    TARGET_STATUS_CODES.incrementAndGet(Math.min(Math.max(status, 0), 599));
    TARGET_RESPONSE_BYTES.add(responseBytes);
    TARGET_RESPONSE_SIZE.record(responseBytes);
    TARGET_LATENCY.record(TimeUnit.NANOSECONDS.toMillis(elapsedNanos));
    decrement(TARGET_IN_FLIGHT);
  }

  /** SSE 目标请求结束：时长单独计入 SSE 桶，不污染普通请求延迟 */
  public static void targetSseCompleted(
      final int status, final long responseBytes, final long elapsedNanos) {
    if (!enabled) {
      return;
    }
    TARGET_STATUS_CODES.incrementAndGet(Math.min(Math.max(status, 0), 599));
    TARGET_RESPONSE_BYTES.add(responseBytes);
    TARGET_RESPONSE_SIZE.record(responseBytes);
    TARGET_SSE_DURATION.record(TimeUnit.NANOSECONDS.toMillis(elapsedNanos));
    decrement(TARGET_IN_FLIGHT);
  }

  public static void targetFailed(final long elapsedNanos) {
    if (!enabled) {
      return;
    }
    TARGET_FAILURES.increment();
    error("target");
    TARGET_LATENCY.record(TimeUnit.NANOSECONDS.toMillis(elapsedNanos));
    decrement(TARGET_IN_FLIGHT);
  }

  public static void targetSseEvent(final long bytes) {
    if (!enabled) {
      return;
    }
    TARGET_SSE_EVENTS.increment();
    TARGET_SSE_BYTES.add(bytes);
  }

  public static void tunnelOpened() {
    if (!enabled) {
      return;
    }
    TUNNEL_OPENS.increment();
  }

  public static void tunnelClosed() {
    if (!enabled) {
      return;
    }
    TUNNEL_CLOSES.increment();
  }

  public static void tunnelPacketSent(final FrameType type, final int payloadBytes) {
    if (!enabled) {
      return;
    }
    TUNNEL_PACKETS_OUT.increment();
    TUNNEL_PAYLOAD_OUT.add(payloadBytes);
    TUNNEL_PACKETS_OUT_BY_TYPE[type.ordinal()].increment();
    if (type == FrameType.HEARTBEAT) {
      TUNNEL_HEARTBEATS_OUT.increment();
    }
  }

  public static void tunnelPacketReceived(final FrameType type, final int payloadBytes) {
    if (!enabled) {
      return;
    }
    TUNNEL_PACKETS_IN.increment();
    TUNNEL_PAYLOAD_IN.add(payloadBytes);
    TUNNEL_PACKETS_IN_BY_TYPE[type.ordinal()].increment();
    if (type == FrameType.HEARTBEAT) {
      TUNNEL_HEARTBEATS_IN.increment();
    }
  }

  public static void tunnelBytesOut(final long bytes) {
    if (!enabled) {
      return;
    }
    TUNNEL_BYTES_OUT.add(bytes);
  }

  public static void tunnelBytesIn(final long bytes) {
    if (!enabled) {
      return;
    }
    TUNNEL_BYTES_IN.add(bytes);
  }

  public static void error(final String category) {
    if (!enabled) {
      return;
    }
    ERRORS.increment();
    ERROR_CATEGORIES.computeIfAbsent(category, key -> new LongAdder()).increment();
  }

  /** 从地址中取出纯 IP（不带端口） */
  public static String normalizeIp(final InetSocketAddress address) {
    if (address == null) {
      return "unknown";
    }
    final InetAddress inetAddress = address.getAddress();
    return inetAddress != null ? inetAddress.getHostAddress() : address.getHostString();
  }

  /** 标准方法原样保留，其余（包括 null/空值）统一归入 OTHER，避免指标基数无界增长 */
  static String normalizeMethod(final String method) {
    return method != null && STANDARD_METHODS.contains(method) ? method : "OTHER";
  }

  /** 将纯数字路径段替换成 #，避免 /users/123 这类路径把基数打爆；v1 这类段保留 */
  public static String normalizePath(final String path) {
    if (path == null || path.isEmpty()) {
      return "/";
    }
    boolean hasDigit = false;
    boolean hasControl = false;
    for (int i = 0; i < path.length(); i++) {
      final char c = path.charAt(i);
      if (c >= '0' && c <= '9') {
        hasDigit = true;
      }
      if (c < 0x20 || c == 0x7F) {
        hasControl = true;
      }
    }
    if (!hasDigit && !hasControl) {
      return path;
    }
    final StringBuilder result = new StringBuilder(Math.min(path.length(), 128));
    int index = 0;
    while (index < path.length() && result.length() < 128) {
      final char current = path.charAt(index);
      if (current == '/') {
        result.append('/');
        index++;
        continue;
      }
      int end = index;
      boolean numeric = true;
      boolean control = false;
      while (end < path.length() && path.charAt(end) != '/') {
        final char segmentChar = path.charAt(end);
        if (segmentChar < '0' || segmentChar > '9') {
          numeric = false;
        }
        if (segmentChar < 0x20 || segmentChar == 0x7F) {
          control = true;
        }
        end++;
      }
      if (numeric && !control && end > index) {
        result.append('#');
      } else {
        for (int i = index; i < end && result.length() < 128; i++) {
          final char value = path.charAt(i);
          result.append(value < 0x20 || value == 0x7F ? '?' : value);
        }
      }
      index = end;
    }
    return result.toString();
  }

  private static void registerBuiltInGauges() {
    registerGauge("threads", () -> (long) ManagementFactory.getThreadMXBean().getThreadCount());
    registerGauge(
        "heapUsedMb",
        () ->
            (Runtime.getRuntime().totalMemory() - Runtime.getRuntime().freeMemory())
                / (1024L * 1024L));
    registerGauge("heapMaxMb", () -> Runtime.getRuntime().maxMemory() / (1024L * 1024L));
  }

  private static void sample() {
    if (!enabled) {
      return;
    }
    try {
      rateWindow.sample();
      for (final Map.Entry<String, LongSupplier> gauge : GAUGES.entrySet()) {
        try {
          final long value = gauge.getValue().getAsLong();
          GAUGE_PEAKS
              .computeIfAbsent(gauge.getKey(), key -> new AtomicLong())
              .accumulateAndGet(value, Math::max);
        } catch (RuntimeException ignored) {
          // 单个 gauge 失败不影响整体采样
        }
      }
    } catch (Throwable e) {
      log.warn("指标采样失败: {}", e.getMessage());
    }
  }

  private static void report() {
    if (!enabled) {
      return;
    }
    synchronized (REPORT_LOCK) {
      // stop() 在同一个锁内关闭/清空这些字段；这里先捕获局部引用，null 表示已停止
      final MetricsFormatter currentFormatter = formatter;
      final MetricsFileWriter currentFileWriter = fileWriter;
      final SqliteMetricsStore currentStore = store;
      if (currentFormatter == null || currentFileWriter == null || currentStore == null) {
        return;
      }
      try {
        final MetricsSnapshot snapshot = buildSnapshot(currentStore, currentFileWriter);
        currentFileWriter.write(currentFormatter.format(snapshot));
        currentStore.offer(snapshot);
      } catch (Throwable e) {
        log.warn("指标汇总失败: {}", e.getMessage());
      }
    }
  }

  private static MetricsSnapshot buildSnapshot(
      final SqliteMetricsStore currentStore, final MetricsFileWriter currentFileWriter) {
    final long nowMillis = System.currentTimeMillis();
    final long nowSeconds = nowMillis / 1000L;
    final Map<String, Long> totals = currentTotals();
    final Map<String, Long> deltas = computeDeltas(totals);
    final Map<String, Double> rates = computeRates();
    final Map<String, Long> trends = computeTrends(nowSeconds, currentStore);
    final List<Long> requestSeries = rateWindow.series("http.requests", 60);
    final List<Long> sseSeries = rateWindow.series("sse.events", 60);
    final Map<String, Long> gauges = computeGauges();
    final Map<String, Long> peaks = readPeaks();

    final Map<String, Long> methods = new HashMap<>();
    METHODS.forEach((key, value) -> methods.put(key, value.sum()));
    final Map<String, Long> statusClasses = statusClasses();
    final Map<String, Long> errors = new HashMap<>();
    ERROR_CATEGORIES.forEach((key, value) -> errors.put(key, value.sum()));
    final Map<String, Long> buckets = new HashMap<>();
    addBuckets(buckets, SERVER_LATENCY, "latency.server");
    addBuckets(buckets, TARGET_LATENCY, "latency.target");
    addBuckets(buckets, TARGET_SSE_DURATION, "duration.targetSse");
    addBuckets(buckets, SSE_DURATION, "duration.sse");
    addBuckets(buckets, REQUEST_SIZE, "size.request");
    addBuckets(buckets, RESPONSE_SIZE, "size.response");
    addBuckets(buckets, TARGET_RESPONSE_SIZE, "size.targetResponse");

    final Map<String, Long> tunnelOut = new HashMap<>();
    final Map<String, Long> tunnelIn = new HashMap<>();
    final FrameType[] types = FrameType.values();
    for (int i = 0; i < types.length; i++) {
      tunnelOut.put(types[i].name(), TUNNEL_PACKETS_OUT_BY_TYPE[i].sum());
      tunnelIn.put(types[i].name(), TUNNEL_PACKETS_IN_BY_TYPE[i].sum());
    }

    final TopRows<MetricsSnapshot.IpRow> ips = snapshotIps();
    final TopRows<MetricsSnapshot.PathRow> paths = snapshotPaths();

    final MetricsSnapshot.JvmSnapshot jvm = jvmSnapshot();
    final MetricsSnapshot.StorageSnapshot storage =
        new MetricsSnapshot.StorageSnapshot(
            currentStore.queued(),
            currentStore.written(),
            currentStore.dropped(),
            currentStore.lastWriteMs(),
            currentFileWriter.failures(),
            currentFileWriter.file().toString(),
            config.database().toAbsolutePath().toString());

    return new MetricsSnapshot(
        nowSeconds,
        role,
        config.intervalSeconds(),
        jvm.uptimeSeconds(),
        totals,
        deltas,
        rates,
        trends,
        requestSeries,
        sseSeries,
        gauges,
        peaks,
        methods,
        statusClasses,
        errors,
        buckets,
        tunnelOut,
        tunnelIn,
        ips.rows(),
        paths.rows(),
        ips.fromPreviousPeriod(),
        paths.fromPreviousPeriod(),
        jvm,
        storage);
  }

  private static Map<String, Long> currentTotals() {
    final Map<String, Long> totals = new LinkedHashMap<>();
    totals.put("http.requests", HTTP_REQUESTS.sum());
    totals.put("http.blocked", HTTP_BLOCKED.sum());
    totals.put("http.requestBytes", HTTP_REQUEST_BYTES.sum());
    totals.put("http.responseBytes", HTTP_RESPONSE_BYTES.sum());
    totals.put("sse.events", SSE_EVENTS.sum());
    totals.put("sse.bytes", SSE_BYTES.sum());
    totals.put("sse.streams.started", SSE_STREAMS_STARTED.sum());
    totals.put("sse.streams.completed", SSE_STREAMS_COMPLETED.sum());
    totals.put("sse.streams.aborted", SSE_STREAMS_ABORTED.sum());
    totals.put("requests.completed", REQUESTS_COMPLETED.sum());
    totals.put("requests.failed", REQUESTS_FAILED.sum());
    totals.put("requests.durationMs", REQUESTS_DURATION_MS.sum());
    totals.put("tunnel.opens", TUNNEL_OPENS.sum());
    totals.put("tunnel.closes", TUNNEL_CLOSES.sum());
    totals.put("tunnel.packetsOut", TUNNEL_PACKETS_OUT.sum());
    totals.put("tunnel.packetsIn", TUNNEL_PACKETS_IN.sum());
    totals.put("tunnel.bytesOut", TUNNEL_BYTES_OUT.sum());
    totals.put("tunnel.bytesIn", TUNNEL_BYTES_IN.sum());
    totals.put("tunnel.payloadOut", TUNNEL_PAYLOAD_OUT.sum());
    totals.put("tunnel.payloadIn", TUNNEL_PAYLOAD_IN.sum());
    totals.put("tunnel.heartbeatsOut", TUNNEL_HEARTBEATS_OUT.sum());
    totals.put("tunnel.heartbeatsIn", TUNNEL_HEARTBEATS_IN.sum());
    totals.put("target.requests", TARGET_REQUESTS.sum());
    totals.put("target.requestBytes", TARGET_REQUEST_BYTES.sum());
    totals.put("target.responseBytes", TARGET_RESPONSE_BYTES.sum());
    totals.put("target.sseEvents", TARGET_SSE_EVENTS.sum());
    totals.put("target.sseBytes", TARGET_SSE_BYTES.sum());
    totals.put("target.failures", TARGET_FAILURES.sum());
    totals.put("latency.server.count", SERVER_LATENCY.count());
    totals.put("latency.server.sumMs", SERVER_LATENCY.sum());
    totals.put("latency.target.count", TARGET_LATENCY.count());
    totals.put("latency.target.sumMs", TARGET_LATENCY.sum());
    totals.put("duration.targetSse.count", TARGET_SSE_DURATION.count());
    totals.put("duration.targetSse.sumMs", TARGET_SSE_DURATION.sum());
    totals.put("duration.sse.count", SSE_DURATION.count());
    totals.put("duration.sse.sumMs", SSE_DURATION.sum());
    totals.put("errors", ERRORS.sum());
    return totals;
  }

  private static Map<String, Long> computeDeltas(final Map<String, Long> totals) {
    final Map<String, Long> deltas = new LinkedHashMap<>();
    for (final String name : DELTA_NAMES) {
      final long current = totals.getOrDefault(name, 0L);
      final long previous = LAST_TOTALS.getOrDefault(name, 0L);
      deltas.put(name, current - previous);
      LAST_TOTALS.put(name, current);
    }
    return deltas;
  }

  private static Map<String, Double> computeRates() {
    final Map<String, Double> rates = new HashMap<>();
    for (final String name : RATE_NAMES) {
      rates.put(name + "@1s", rateWindow.rate(name, 1));
      rates.put(name + "@10s", rateWindow.rate(name, 10));
      rates.put(name + "@1m", rateWindow.rate(name, 60));
    }
    return rates;
  }

  private static Map<String, Long> computeTrends(
      final long nowSeconds, final SqliteMetricsStore currentStore) {
    final Map<String, Long> trends = new HashMap<>();
    if (currentStore == null) {
      return trends;
    }
    mergeTrend(trends, currentStore, nowSeconds - 60L, "1m");
    mergeTrend(trends, currentStore, nowSeconds - 600L, "10m");
    mergeTrend(trends, currentStore, nowSeconds - 3600L, "1h");
    mergeTrend(trends, currentStore, nowSeconds - 86400L, "24h");
    return trends;
  }

  private static void mergeTrend(
      final Map<String, Long> target,
      final SqliteMetricsStore currentStore,
      final long sinceSeconds,
      final String window) {
    for (final Map.Entry<String, Long> entry :
        currentStore.trendTotals(sinceSeconds, role).entrySet()) {
      target.put(entry.getKey() + "@" + window, entry.getValue());
    }
  }

  private static Map<String, Long> computeGauges() {
    final Map<String, Long> gauges = new HashMap<>();
    for (final Map.Entry<String, LongSupplier> gauge : GAUGES.entrySet()) {
      try {
        gauges.put(gauge.getKey(), gauge.getValue().getAsLong());
      } catch (RuntimeException ignored) {
        // 单个 gauge 失败不影响汇总
      }
    }
    gauges.put("requests.inFlight", REQUESTS_IN_FLIGHT.get());
    gauges.put("target.inFlight", TARGET_IN_FLIGHT.get());
    gauges.put("tunnel.active", Math.max(0L, TUNNEL_OPENS.sum() - TUNNEL_CLOSES.sum()));
    gauges.put("latency.server.maxMs", SERVER_LATENCY.max());
    gauges.put("latency.target.maxMs", TARGET_LATENCY.max());
    gauges.put("duration.targetSse.maxMs", TARGET_SSE_DURATION.max());
    gauges.put("duration.sse.maxMs", SSE_DURATION.max());
    return gauges;
  }

  private static Map<String, Long> readPeaks() {
    final Map<String, Long> peaks = new HashMap<>();
    GAUGE_PEAKS.forEach((key, value) -> peaks.put(key, value.getAndSet(0L)));
    peaks.put("requests.inFlight", REQUESTS_IN_FLIGHT_PEAK.getAndSet(0L));
    peaks.put("target.inFlight", TARGET_IN_FLIGHT_PEAK.getAndSet(0L));
    return peaks;
  }

  private static Map<String, Long> statusClasses() {
    final Map<String, Long> classes = new HashMap<>();
    classes.put("1xx", sumRange(STATUS_CODES, 100, 199));
    classes.put("2xx", sumRange(STATUS_CODES, 200, 299));
    classes.put("3xx", sumRange(STATUS_CODES, 300, 399));
    classes.put("4xx", sumRange(STATUS_CODES, 400, 499));
    classes.put("5xx", sumRange(STATUS_CODES, 500, 599));
    classes.put("target.1xx", sumRange(TARGET_STATUS_CODES, 100, 199));
    classes.put("target.2xx", sumRange(TARGET_STATUS_CODES, 200, 299));
    classes.put("target.3xx", sumRange(TARGET_STATUS_CODES, 300, 399));
    classes.put("target.4xx", sumRange(TARGET_STATUS_CODES, 400, 499));
    classes.put("target.5xx", sumRange(TARGET_STATUS_CODES, 500, 599));
    return classes;
  }

  private static long sumRange(
      final AtomicLongArray values, final int fromInclusive, final int toInclusive) {
    long sum = 0;
    for (int i = fromInclusive; i <= toInclusive && i < values.length(); i++) {
      sum += values.get(i);
    }
    return sum;
  }

  private static void addBuckets(
      final Map<String, Long> target, final BucketCounter counter, final String prefix) {
    target.putAll(counter.snapshot(prefix));
    target.put(prefix + ".total", counter.count());
  }

  private static TopRows<MetricsSnapshot.IpRow> snapshotIps() {
    final ConcurrentHashMap<String, IpUsage> previous = IP_MAP.getAndSet(new ConcurrentHashMap<>());
    final List<MetricsSnapshot.IpRow> rows = new ArrayList<>(previous.size());
    previous.forEach(
        (ip, usage) ->
            rows.add(
                new MetricsSnapshot.IpRow(
                    ip,
                    usage.requests.sum(),
                    usage.blocked.sum(),
                    usage.requestBytes.sum(),
                    usage.responseBytes.sum(),
                    usage.errors.sum(),
                    usage.inFlight.get())));
    rows.sort((left, right) -> Long.compare(right.requests(), left.requests()));
    final List<MetricsSnapshot.IpRow> top = topWithOverflow(rows, config.storeTopIps());
    if (!top.isEmpty()) {
      lastIps = top;
      return new TopRows<>(top, false);
    }
    // 本周期没有任何 IP 数据时沿用最近一次非空快照，并标记来源，避免面板静默展示陈旧数据
    return new TopRows<>(lastIps, !lastIps.isEmpty());
  }

  private static TopRows<MetricsSnapshot.PathRow> snapshotPaths() {
    final ConcurrentHashMap<String, PathUsage> previous =
        PATH_MAP.getAndSet(new ConcurrentHashMap<>());
    final List<MetricsSnapshot.PathRow> rows = new ArrayList<>(previous.size());
    previous.forEach(
        (path, usage) ->
            rows.add(
                new MetricsSnapshot.PathRow(
                    path,
                    usage.requests.sum(),
                    usage.requestBytes.sum(),
                    usage.responseBytes.sum(),
                    usage.errors.sum())));
    rows.sort((left, right) -> Long.compare(right.requests(), left.requests()));
    final List<MetricsSnapshot.PathRow> top = topPathsWithOverflow(rows, config.storeTopPaths());
    if (!top.isEmpty()) {
      lastPaths = top;
      return new TopRows<>(top, false);
    }
    return new TopRows<>(lastPaths, !lastPaths.isEmpty());
  }

  /** 一组 Top 数据及其是否来自最近一次非空快照 */
  private record TopRows<T>(List<T> rows, boolean fromPreviousPeriod) {}

  private static List<MetricsSnapshot.IpRow> topWithOverflow(
      final List<MetricsSnapshot.IpRow> rows, final int limit) {
    final List<MetricsSnapshot.IpRow> result = new ArrayList<>(limit + 1);
    MetricsSnapshot.IpRow overflow = null;
    for (final MetricsSnapshot.IpRow row : rows) {
      if ("__overflow__".equals(row.ip())) {
        overflow = row;
      } else if (result.size() < limit) {
        result.add(row);
      }
    }
    if (overflow != null) {
      result.add(overflow);
    }
    return result;
  }

  private static List<MetricsSnapshot.PathRow> topPathsWithOverflow(
      final List<MetricsSnapshot.PathRow> rows, final int limit) {
    final List<MetricsSnapshot.PathRow> result = new ArrayList<>(limit + 1);
    MetricsSnapshot.PathRow overflow = null;
    for (final MetricsSnapshot.PathRow row : rows) {
      if ("__overflow__".equals(row.path())) {
        overflow = row;
      } else if (result.size() < limit) {
        result.add(row);
      }
    }
    if (overflow != null) {
      result.add(overflow);
    }
    return result;
  }

  private static MetricsSnapshot.JvmSnapshot jvmSnapshot() {
    final MemoryUsage heap = ManagementFactory.getMemoryMXBean().getHeapMemoryUsage();
    final MemoryUsage nonHeap = ManagementFactory.getMemoryMXBean().getNonHeapMemoryUsage();
    long gcCount = 0;
    long gcTime = 0;
    for (final GarbageCollectorMXBean gc : ManagementFactory.getGarbageCollectorMXBeans()) {
      gcCount += Math.max(0L, gc.getCollectionCount());
      gcTime += Math.max(0L, gc.getCollectionTime());
    }
    double cpu = -1.0;
    final java.lang.management.OperatingSystemMXBean os =
        ManagementFactory.getOperatingSystemMXBean();
    if (os instanceof com.sun.management.OperatingSystemMXBean sunOs) {
      cpu = sunOs.getProcessCpuLoad();
    }
    return new MetricsSnapshot.JvmSnapshot(
        heap.getUsed() / (1024L * 1024L),
        heap.getCommitted() / (1024L * 1024L),
        heap.getMax() / (1024L * 1024L),
        nonHeap.getUsed() / (1024L * 1024L),
        ManagementFactory.getThreadMXBean().getThreadCount(),
        gcCount,
        gcTime,
        cpu,
        ManagementFactory.getRuntimeMXBean().getUptime() / 1000L,
        ManagementFactory.getClassLoadingMXBean().getLoadedClassCount());
  }

  private static void recordStatus(final int status) {
    if (status >= 0 && status < STATUS_CODES.length()) {
      STATUS_CODES.incrementAndGet(status);
    }
  }

  private static void finishRequest(final RequestContext context) {
    decrement(REQUESTS_IN_FLIGHT);
    ipUsage(context.ip()).finishOneInFlight();
  }

  private static long elapsedMs(final RequestContext context) {
    return TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - context.startNanos());
  }

  private static void decrement(final AtomicLong value) {
    value.updateAndGet(current -> current > 0 ? current - 1 : 0);
  }

  private static IpUsage ipUsage(final String ip) {
    final ConcurrentHashMap<String, IpUsage> map = IP_MAP.get();
    final IpUsage existing = map.get(ip);
    if (existing != null) {
      return existing;
    }
    final String key = map.size() >= config.maxIps() ? "__overflow__" : ip;
    return map.computeIfAbsent(key, ignored -> new IpUsage());
  }

  private static PathUsage pathUsage(final String path) {
    final ConcurrentHashMap<String, PathUsage> map = PATH_MAP.get();
    final PathUsage existing = map.get(path);
    if (existing != null) {
      return existing;
    }
    final String key = map.size() >= config.maxPaths() ? "__overflow__" : path;
    return map.computeIfAbsent(key, ignored -> new PathUsage());
  }
}
