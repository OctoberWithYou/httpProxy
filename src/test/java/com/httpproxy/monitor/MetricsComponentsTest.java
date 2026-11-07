package com.httpproxy.monitor;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.LongSupplier;
import org.junit.jupiter.api.Test;

/** 监控基础组件的看护测试。 */
class MetricsComponentsTest {

  @Test
  void rateWindowComputesPerSecondAndSeries() {
    final AtomicLong counter = new AtomicLong();
    final RateWindow window = new RateWindow(new String[] {"x"}, new LongSupplier[] {counter::get});

    counter.set(5L);
    window.sample();
    counter.set(15L);
    window.sample();
    counter.set(30L);
    window.sample();

    assertEquals(15.0, window.rate("x", 1), 0.001);
    assertEquals(10.0, window.rate("x", 3), 0.001);
    assertEquals(List.of(5L, 10L, 15L), window.series("x", 3));
  }

  @Test
  void bucketCounterTracksBucketsSumAndMax() {
    final BucketCounter latency = BucketCounter.latency();
    latency.record(5L);
    latency.record(40L);
    latency.record(6000L);

    assertEquals(3L, latency.count());
    assertEquals(6045L, latency.sum());
    assertEquals(6000L, latency.max());

    final Map<String, Long> buckets = latency.snapshot("latency");
    assertEquals(1L, buckets.get("latency.10ms"));
    assertEquals(1L, buckets.get("latency.50ms"));
    assertEquals(1L, buckets.get("latency.>5s"));
  }

  @Test
  void normalizesNumericPathSegmentsOnly() {
    assertEquals("/users/#/messages", Monitor.normalizePath("/users/123/messages"));
    assertEquals(
        "/apps/anthropic/v1/messages", Monitor.normalizePath("/apps/anthropic/v1/messages"));
    assertEquals("/", Monitor.normalizePath(null));
    assertEquals("/", Monitor.normalizePath(""));
    assertEquals("/a?b", Monitor.normalizePath("/a\rb"));
    assertEquals("/x/123?", Monitor.normalizePath("/x/123\r"));
  }

  @Test
  void normalizesIpWithoutPort() throws Exception {
    final InetSocketAddress address =
        new InetSocketAddress(InetAddress.getByName("127.0.0.1"), 12345);

    assertEquals("127.0.0.1", Monitor.normalizeIp(address));
    assertEquals("unknown", Monitor.normalizeIp(null));
  }

  @Test
  void rateWindowIgnoresUnknownMetric() {
    final AtomicLong counter = new AtomicLong();
    final RateWindow window = new RateWindow(new String[] {"x"}, new LongSupplier[] {counter::get});

    counter.set(10L);
    window.sample();

    assertEquals(0.0, window.rate("missing", 1), 0.001);
    assertTrue(window.series("missing", 1).isEmpty());
  }

  @Test
  void normalizesMethodsToStandardOrOther() {
    for (final String method :
        List.of("GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT")) {
      assertEquals(method, Monitor.normalizeMethod(method));
    }
    assertEquals("OTHER", Monitor.normalizeMethod("BREW"));
    assertEquals("OTHER", Monitor.normalizeMethod("get"));
    assertEquals("OTHER", Monitor.normalizeMethod(""));
    assertEquals("OTHER", Monitor.normalizeMethod(null));
  }

  @Test
  void sseTrackerOnlyAbortsAfterHeadersSent() {
    final Monitor.SseStreamTracker tracker = new Monitor.SseStreamTracker();

    assertFalse(tracker.headersSent());
    // 头未发送的异常不能计入 aborted
    assertFalse(tracker.abortIfStarted());

    tracker.markStarted(200);
    assertTrue(tracker.headersSent());
    tracker.complete();
    assertFalse(tracker.headersSent());
    // 正常完成后再异常不能误记 aborted
    assertFalse(tracker.abortIfStarted());

    tracker.markStarted(200);
    assertTrue(tracker.headersSent());
    assertTrue(tracker.abortIfStarted());
    // 同一个流重复异常只记一次
    assertFalse(tracker.abortIfStarted());
  }
}
