package com.httpproxy.monitor;

import java.nio.file.Path;

/** 监控模块配置，全部来自系统属性，未配置时使用默认值。 */
public final class MetricsConfig {

  private final boolean enabled;
  private final long intervalSeconds;
  private final Path file;
  private final Path database;
  private final int retentionDays;
  private final int maxIps;
  private final int maxPaths;
  private final int storeTopIps;
  private final int storeTopPaths;
  private final int fileTopIps;
  private final int fileTopPaths;

  private MetricsConfig() {
    this.enabled = Boolean.parseBoolean(value("httpproxy.metrics.enabled", "true"));
    this.intervalSeconds = positiveLong("httpproxy.metrics.interval.seconds", 10L);
    this.file = Path.of(value("httpproxy.metrics.file", "metrics.log"));
    this.database = Path.of(value("httpproxy.metrics.db", "metrics/metrics.db"));
    this.retentionDays = (int) positiveLong("httpproxy.metrics.retention.days", 7L);
    this.maxIps = (int) positiveLong("httpproxy.metrics.maxIps", 10_000L);
    this.maxPaths = (int) positiveLong("httpproxy.metrics.maxPaths", 1_000L);
    this.storeTopIps = (int) positiveLong("httpproxy.metrics.storeTopIps", 100L);
    this.storeTopPaths = (int) positiveLong("httpproxy.metrics.storeTopPaths", 100L);
    this.fileTopIps = (int) positiveLong("httpproxy.metrics.fileTopIps", 10L);
    this.fileTopPaths = (int) positiveLong("httpproxy.metrics.fileTopPaths", 10L);
  }

  public static MetricsConfig fromSystemProperties() {
    return new MetricsConfig();
  }

  public boolean enabled() {
    return enabled;
  }

  public long intervalSeconds() {
    return intervalSeconds;
  }

  public Path file() {
    return file;
  }

  public Path database() {
    return database;
  }

  public int retentionDays() {
    return retentionDays;
  }

  public int maxIps() {
    return maxIps;
  }

  public int maxPaths() {
    return maxPaths;
  }

  public int storeTopIps() {
    return storeTopIps;
  }

  public int storeTopPaths() {
    return storeTopPaths;
  }

  public int fileTopIps() {
    return fileTopIps;
  }

  public int fileTopPaths() {
    return fileTopPaths;
  }

  private static String value(final String key, final String defaultValue) {
    final String value = System.getProperty(key);
    return value == null || value.isBlank() ? defaultValue : value.trim();
  }

  private static long positiveLong(final String key, final long defaultValue) {
    final Long value = Long.getLong(key);
    return value != null && value > 0 ? value : defaultValue;
  }
}
