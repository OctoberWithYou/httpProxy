package com.httpproxy.monitor;

import java.util.LinkedHashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.LongAdder;

/** 固定阈值分桶计数器。 */
public final class BucketCounter {

  private final long[] thresholds;
  private final String[] labels;
  private final LongAdder[] buckets;
  private final LongAdder count = new LongAdder();
  private final LongAdder sum = new LongAdder();
  private final AtomicLong max = new AtomicLong();

  private BucketCounter(final long[] thresholds, final String[] labels) {
    this.thresholds = thresholds;
    this.labels = labels;
    this.buckets = new LongAdder[labels.length];
    for (int i = 0; i < buckets.length; i++) {
      buckets[i] = new LongAdder();
    }
  }

  /** 延迟分桶，单位毫秒 */
  public static BucketCounter latency() {
    return new BucketCounter(
        new long[] {10, 50, 100, 500, 1000, 5000},
        new String[] {"10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s"});
  }

  /** 大小分桶，单位字节 */
  public static BucketCounter size() {
    return new BucketCounter(
        new long[] {1024, 10 * 1024, 100 * 1024, 1024 * 1024},
        new String[] {"1KB", "10KB", "100KB", "1MB", ">1MB"});
  }

  public void record(final long value) {
    int index = thresholdIndex(value);
    buckets[index].increment();
    count.increment();
    sum.add(value);
    max.accumulateAndGet(value, Math::max);
  }

  public long count() {
    return count.sum();
  }

  public long sum() {
    return sum.sum();
  }

  public long max() {
    return max.get();
  }

  /** 返回 label -> 累计计数 */
  public Map<String, Long> snapshot(final String prefix) {
    final Map<String, Long> result = new LinkedHashMap<>();
    for (int i = 0; i < labels.length; i++) {
      result.put(prefix + "." + labels[i], buckets[i].sum());
    }
    return result;
  }

  /** 复位全部计数（仅用于 Monitor.stop 后重新 start 的测试场景） */
  public void reset() {
    for (final LongAdder bucket : buckets) {
      bucket.reset();
    }
    count.reset();
    sum.reset();
    max.set(0L);
  }

  private int thresholdIndex(final long value) {
    for (int i = 0; i < thresholds.length; i++) {
      if (value <= thresholds[i]) {
        return i;
      }
    }
    return thresholds.length;
  }
}
