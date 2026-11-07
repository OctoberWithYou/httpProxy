package com.httpproxy.monitor;

import java.lang.management.ManagementFactory;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.LongAdder;
import java.util.function.LongSupplier;
import lombok.extern.slf4j.Slf4j;

/**
 * 轻量监控门面：各环节只做 {@link LongAdder} 自增，守护线程按固定间隔打印一行汇总日志。
 *
 * <p>指标分三类：
 *
 * <ul>
 *   <li>HTTP 入口：请求数、被白名单拦截数、请求/响应字节数、完成/失败数与耗时；
 *   <li>隧道：各方向帧数、线上压缩字节、原始 payload 字节、心跳数、连接开关数；
 *   <li>目标端：请求数、请求/响应字节、SSE 事件数、失败数；
 *   <li>JVM：线程数与堆使用量，由内置 gauge 提供。
 * </ul>
 *
 * <p>间隔默认 30 秒，可用 {@code -Dhttpproxy.monitor.interval.seconds=10} 调整。
 */
@Slf4j
public final class Monitor {

  private static final long DEFAULT_INTERVAL_SECONDS = 30L;
  private static final String INTERVAL_PROPERTY = "httpproxy.monitor.interval.seconds";

  private static final AtomicBoolean STARTED = new AtomicBoolean(false);
  private static volatile String role = "unknown";
  private static volatile long intervalSeconds = DEFAULT_INTERVAL_SECONDS;

  private static final LongAdder HTTP_REQUESTS = new LongAdder();
  private static final LongAdder HTTP_BLOCKED = new LongAdder();
  private static final LongAdder HTTP_REQUEST_BYTES = new LongAdder();
  private static final LongAdder HTTP_RESPONSE_BYTES = new LongAdder();
  private static final LongAdder SSE_EVENTS = new LongAdder();
  private static final LongAdder SSE_BYTES = new LongAdder();
  private static final LongAdder REQUESTS_COMPLETED = new LongAdder();
  private static final LongAdder REQUESTS_FAILED = new LongAdder();
  private static final LongAdder REQUESTS_DURATION_MS = new LongAdder();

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

  private static final LongAdder TARGET_REQUESTS = new LongAdder();
  private static final LongAdder TARGET_REQUEST_BYTES = new LongAdder();
  private static final LongAdder TARGET_RESPONSE_BYTES = new LongAdder();
  private static final LongAdder TARGET_SSE_EVENTS = new LongAdder();
  private static final LongAdder TARGET_SSE_BYTES = new LongAdder();
  private static final LongAdder TARGET_FAILURES = new LongAdder();

  private static final LongAdder ERRORS = new LongAdder();

  private static final List<Counter> COUNTERS =
      List.of(
          new Counter("http.requests", HTTP_REQUESTS),
          new Counter("http.blocked", HTTP_BLOCKED),
          new Counter("http.requestBytes", HTTP_REQUEST_BYTES),
          new Counter("http.responseBytes", HTTP_RESPONSE_BYTES),
          new Counter("sse.events", SSE_EVENTS),
          new Counter("sse.bytes", SSE_BYTES),
          new Counter("requests.completed", REQUESTS_COMPLETED),
          new Counter("requests.failed", REQUESTS_FAILED),
          new Counter("requests.durationMs", REQUESTS_DURATION_MS),
          new Counter("tunnel.opens", TUNNEL_OPENS),
          new Counter("tunnel.closes", TUNNEL_CLOSES),
          new Counter("tunnel.packetsOut", TUNNEL_PACKETS_OUT),
          new Counter("tunnel.packetsIn", TUNNEL_PACKETS_IN),
          new Counter("tunnel.bytesOut", TUNNEL_BYTES_OUT),
          new Counter("tunnel.bytesIn", TUNNEL_BYTES_IN),
          new Counter("tunnel.payloadOut", TUNNEL_PAYLOAD_OUT),
          new Counter("tunnel.payloadIn", TUNNEL_PAYLOAD_IN),
          new Counter("tunnel.heartbeatsOut", TUNNEL_HEARTBEATS_OUT),
          new Counter("tunnel.heartbeatsIn", TUNNEL_HEARTBEATS_IN),
          new Counter("target.requests", TARGET_REQUESTS),
          new Counter("target.requestBytes", TARGET_REQUEST_BYTES),
          new Counter("target.responseBytes", TARGET_RESPONSE_BYTES),
          new Counter("target.sseEvents", TARGET_SSE_EVENTS),
          new Counter("target.sseBytes", TARGET_SSE_BYTES),
          new Counter("target.failures", TARGET_FAILURES),
          new Counter("errors", ERRORS));

  private static final Map<String, LongSupplier> GAUGES = new ConcurrentHashMap<>();
  private static final Map<String, Long> LAST_VALUES = new ConcurrentHashMap<>();

  private Monitor() {}

  /** 启动定时报表；重复调用只生效一次 */
  public static void start(final String monitorRole) {
    if (!STARTED.compareAndSet(false, true)) {
      return;
    }
    role = monitorRole;
    intervalSeconds = resolveInterval();
    registerGauge("threads", () -> (long) ManagementFactory.getThreadMXBean().getThreadCount());
    registerGauge(
        "heapUsedMb",
        () ->
            (Runtime.getRuntime().totalMemory() - Runtime.getRuntime().freeMemory())
                / (1024L * 1024L));
    registerGauge("heapMaxMb", () -> Runtime.getRuntime().maxMemory() / (1024L * 1024L));

    final ScheduledExecutorService executor =
        Executors.newSingleThreadScheduledExecutor(
            runnable -> {
              final Thread thread = new Thread(runnable, "monitor-reporter");
              thread.setDaemon(true);
              return thread;
            });
    executor.scheduleAtFixedRate(
        Monitor::report, intervalSeconds, intervalSeconds, TimeUnit.SECONDS);
    log.info("Monitor started: role={}, interval={}s", role, intervalSeconds);
  }

  /** 注册一个动态指标；同名会覆盖 */
  public static void registerGauge(final String name, final LongSupplier supplier) {
    GAUGES.put(name, supplier);
  }

  public static void httpRequestReceived() {
    HTTP_REQUESTS.increment();
  }

  public static void httpRequestBlocked() {
    HTTP_BLOCKED.increment();
  }

  public static void httpRequestBytes(final long bytes) {
    add(HTTP_REQUEST_BYTES, bytes);
  }

  public static void httpResponseBytes(final long bytes) {
    add(HTTP_RESPONSE_BYTES, bytes);
  }

  public static void sseEvent(final long bytes) {
    SSE_EVENTS.increment();
    add(SSE_BYTES, bytes);
  }

  public static void requestCompleted(final long elapsedNanos) {
    REQUESTS_COMPLETED.increment();
    add(REQUESTS_DURATION_MS, TimeUnit.NANOSECONDS.toMillis(elapsedNanos));
  }

  public static void requestFailed() {
    REQUESTS_FAILED.increment();
    ERRORS.increment();
  }

  public static void tunnelOpened() {
    TUNNEL_OPENS.increment();
  }

  public static void tunnelClosed() {
    TUNNEL_CLOSES.increment();
  }

  public static void tunnelPacketSent(final boolean heartbeat, final int payloadBytes) {
    TUNNEL_PACKETS_OUT.increment();
    add(TUNNEL_PAYLOAD_OUT, payloadBytes);
    if (heartbeat) {
      TUNNEL_HEARTBEATS_OUT.increment();
    }
  }

  public static void tunnelPacketReceived(final boolean heartbeat, final int payloadBytes) {
    TUNNEL_PACKETS_IN.increment();
    add(TUNNEL_PAYLOAD_IN, payloadBytes);
    if (heartbeat) {
      TUNNEL_HEARTBEATS_IN.increment();
    }
  }

  public static void tunnelBytesOut(final long bytes) {
    add(TUNNEL_BYTES_OUT, bytes);
  }

  public static void tunnelBytesIn(final long bytes) {
    add(TUNNEL_BYTES_IN, bytes);
  }

  public static void targetRequestStarted() {
    TARGET_REQUESTS.increment();
  }

  public static void targetRequestBytes(final long bytes) {
    add(TARGET_REQUEST_BYTES, bytes);
  }

  public static void targetResponseBytes(final long bytes) {
    add(TARGET_RESPONSE_BYTES, bytes);
  }

  public static void targetSseEvent(final long bytes) {
    TARGET_SSE_EVENTS.increment();
    add(TARGET_SSE_BYTES, bytes);
  }

  public static void targetFailed() {
    TARGET_FAILURES.increment();
    ERRORS.increment();
  }

  public static void error() {
    ERRORS.increment();
  }

  private static long resolveInterval() {
    final Long configured = Long.getLong(INTERVAL_PROPERTY);
    return configured != null && configured > 0 ? configured : DEFAULT_INTERVAL_SECONDS;
  }

  private static void add(final LongAdder adder, final long value) {
    if (value > 0) {
      adder.add(value);
    }
  }

  private static void report() {
    try {
      final StringBuilder line = new StringBuilder(1024);
      line.append("monitor role=")
          .append(role)
          .append(" interval=")
          .append(intervalSeconds)
          .append('s');
      for (final Counter counter : COUNTERS) {
        final long current = counter.adder().sum();
        final long previous = LAST_VALUES.getOrDefault(counter.name(), 0L);
        LAST_VALUES.put(counter.name(), current);
        line.append(' ')
            .append(counter.name())
            .append('=')
            .append(current)
            .append("(+")
            .append(current - previous)
            .append(')');
      }
      for (final Map.Entry<String, LongSupplier> gauge : GAUGES.entrySet()) {
        line.append(' ').append(gauge.getKey()).append('=');
        try {
          line.append(gauge.getValue().getAsLong());
        } catch (RuntimeException e) {
          line.append('?');
        }
      }
      log.info(line.toString());
    } catch (Throwable e) {
      // 报表失败不能杀死定时任务
      log.warn("Monitor report failed: {}", e.getMessage());
    }
  }

  /** 计数器名称与对应的累加器 */
  private record Counter(String name, LongAdder adder) {}
}
