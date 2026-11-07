package com.httpproxy.monitor;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.function.LongSupplier;

/** 速率窗口：采样线程每秒把累计计数差值写入 60 个槽，汇总线程从中计算 1s/10s/60s 平均速率。 */
public final class RateWindow {

  private static final int SLOTS = 60;

  private final String[] names;
  private final LongSupplier[] suppliers;
  private final long[][] samples;
  private final long[] lastValues;
  private int cursor = -1;
  private int filled;

  public RateWindow(final String[] names, final LongSupplier[] suppliers) {
    if (names.length != suppliers.length) {
      throw new IllegalArgumentException("names and suppliers length mismatch");
    }
    this.names = names.clone();
    this.suppliers = suppliers.clone();
    this.samples = new long[names.length][SLOTS];
    this.lastValues = new long[names.length];
  }

  /** 由采样线程每秒调用一次 */
  public synchronized void sample() {
    cursor = (cursor + 1) % SLOTS;
    if (filled < SLOTS) {
      filled++;
    }
    for (int i = 0; i < names.length; i++) {
      final long current = suppliers[i].getAsLong();
      samples[i][cursor] = current - lastValues[i];
      lastValues[i] = current;
    }
  }

  /** 返回最近 seconds 秒的平均每秒速率 */
  public synchronized double rate(final String name, final int seconds) {
    final int index = indexOf(name);
    if (index < 0 || seconds <= 0) {
      return 0.0;
    }
    final int window = Math.min(seconds, filled);
    if (window == 0) {
      return 0.0;
    }
    long sum = 0;
    for (int i = 0; i < window; i++) {
      final int slot = (cursor - i + SLOTS) % SLOTS;
      sum += samples[index][slot];
    }
    return (double) sum / window;
  }

  private int indexOf(final String name) {
    for (int i = 0; i < names.length; i++) {
      if (names[i].equals(name)) {
        return i;
      }
    }
    return -1;
  }

  /** 返回最近 seconds 秒的每秒增量，按时间正序；用于迷你趋势图 */
  public synchronized List<Long> series(final String name, final int seconds) {
    final int index = indexOf(name);
    if (index < 0 || seconds <= 0 || filled == 0) {
      return Collections.emptyList();
    }
    final int window = Math.min(seconds, filled);
    final List<Long> result = new ArrayList<>(window);
    for (int i = window - 1; i >= 0; i--) {
      final int slot = (cursor - i + SLOTS) % SLOTS;
      result.add(samples[index][slot]);
    }
    return result;
  }
}
