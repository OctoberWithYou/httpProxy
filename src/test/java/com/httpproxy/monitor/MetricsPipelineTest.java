package com.httpproxy.monitor;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.protocol.FrameType;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.ResultSet;
import java.sql.Statement;
import java.util.Comparator;
import java.util.concurrent.TimeUnit;
import java.util.function.BooleanSupplier;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

/** 监控全链路的进程内验证：热路径计数 → 中文文件 → SQLite 时间序列。 */
@Timeout(20)
class MetricsPipelineTest {

  private static final String[] PROPERTIES = {
    "httpproxy.metrics.enabled",
    "httpproxy.metrics.interval.seconds",
    "httpproxy.metrics.file",
    "httpproxy.metrics.db"
  };

  @Test
  void writesReadableFileAndSqliteTrendData() throws Exception {
    final Path dir = Files.createTempDirectory("metrics-pipeline");
    final Path file = dir.resolve("metrics.log");
    final Path database = dir.resolve("metrics.db");
    final String[] previous = saveProperties();
    System.setProperty("httpproxy.metrics.enabled", "true");
    System.setProperty("httpproxy.metrics.interval.seconds", "1");
    System.setProperty("httpproxy.metrics.file", file.toString());
    System.setProperty("httpproxy.metrics.db", database.toString());
    try {
      Monitor.start("server");

      final RequestContext normal =
          new RequestContext("127.0.0.1", "/hello", "GET", 123, System.nanoTime());
      Monitor.requestStarted(normal);
      Monitor.requestCompleted(normal, 200, 123L);

      final RequestContext sse =
          new RequestContext("127.0.0.1", "/sse", "GET", 0, System.nanoTime());
      Monitor.requestStarted(sse);
      Monitor.sseStreamStarted(200);
      Monitor.sseEvent(sse, 50L);
      Monitor.sseStreamCompleted(sse);

      Monitor.targetStarted(0);
      Monitor.targetCompleted(200, 100L, 1_000_000L);
      Monitor.targetStarted(0);
      Monitor.targetSseCompleted(200, 50L, 2_000_000L);
      Monitor.tunnelOpened();
      Monitor.tunnelPacketSent(FrameType.REQUEST, 10);
      Monitor.tunnelPacketReceived(FrameType.RESPONSE, 20);

      // 非标准方法必须归入 OTHER，不能把 METHODS 基数打爆
      final RequestContext custom =
          new RequestContext("127.0.0.1", "/custom", "BREW", 0, System.nanoTime());
      Monitor.requestStarted(custom);
      Monitor.requestCompleted(custom, 200, 0L);

      await(() -> contains(file, "127.0.0.1"), 8);
      final String report = Files.readString(file, StandardCharsets.UTF_8);
      assertTrue(report.contains("HTTP 代理监控快照"));
      assertTrue(report.contains("▌ 概览"));
      assertTrue(report.contains("▌ 详细指标"));
      assertTrue(report.contains("▌ 请求"));
      assertTrue(report.contains("▌ 趋势"));
      assertTrue(report.contains("127.0.0.1"));
      assertTrue(report.contains("/hello"));
      assertTrue(report.contains("OTHER"));
      assertTrue(report.contains("▌ 存储"));

      await(() -> count(database, "metric_samples") > 0, 8);
      assertTrue(count(database, "metric_samples") > 0);
      assertTrue(count(database, "ip_usage") > 0);
      assertTrue(count(database, "path_usage") > 0);
      assertTrue(
          scalar(
                  database,
                  "SELECT COUNT(*) FROM metric_samples "
                      + "WHERE kind='bucket' AND name='duration.targetSse'")
              > 0);

      // 零值指标被跳过；趋势所需的 delta 仍然完整
      assertEquals(0L, scalar(database, "SELECT COUNT(*) FROM metric_samples WHERE value = 0"));
      // 不再写累计 totals
      assertEquals(0L, scalar(database, "SELECT COUNT(*) FROM metric_samples WHERE kind='total'"));
      // 请求字节必须真实累加（回归：曾漏计导致面板显示 0 B）
      await(
          () ->
              scalar(
                      database,
                      "SELECT COALESCE(SUM(value),0) FROM metric_samples "
                          + "WHERE kind='delta' AND name='http.requestBytes'")
                  > 0,
          8);
      assertEquals(
          123L,
          scalar(
              database,
              "SELECT COALESCE(SUM(value),0) FROM metric_samples "
                  + "WHERE kind='delta' AND name='http.requestBytes'"));
      final String requestsDelta =
          "SELECT SUM(value) FROM metric_samples "
              + "WHERE kind='delta' AND name='http.requests' AND role='server'";
      await(() -> scalar(database, requestsDelta) == 3L, 8);
      assertEquals(3L, scalar(database, requestsDelta));
      assertTrue(
          scalar(
                  database,
                  "SELECT COUNT(*) FROM metric_samples "
                      + "WHERE kind='count' AND name='http.method' AND dim='OTHER'")
              >= 1L);
      // (kind, ts) 复合索引存在，保证 1m/10m/1h/24h 窗口查询可用
      assertEquals(
          1L,
          scalar(
              database,
              "SELECT COUNT(*) FROM sqlite_master WHERE type='index' "
                  + "AND name='idx_metric_samples_kind_ts'"));

      // 直接验证 1 分钟趋势视图按 role 过滤后仍可用
      final String viewRequests =
          "SELECT SUM(value) FROM v_metric_1m WHERE name='http.requests' AND role='server'";
      await(() -> scalar(database, viewRequests) == 3L, 8);
      assertEquals(3L, scalar(database, viewRequests));

      try (Connection connection =
              DriverManager.getConnection("jdbc:sqlite:" + database.toAbsolutePath());
          Statement statement = connection.createStatement();
          ResultSet rows =
              statement.executeQuery("SELECT COUNT(*) FROM v_requests_1m WHERE role='server'")) {
        assertTrue(rows.next());
        assertTrue(rows.getLong(1) > 0L);
      }
    } finally {
      Monitor.stop();
      restoreProperties(previous);
      deleteRecursively(dir);
    }
  }

  @Test
  void stopResetsStateAndAllowsRestart() throws Exception {
    final Path dir = Files.createTempDirectory("metrics-restart");
    final Path file = dir.resolve("metrics.log");
    final Path database = dir.resolve("metrics.db");
    final String[] previous = saveProperties();
    System.setProperty("httpproxy.metrics.enabled", "true");
    System.setProperty("httpproxy.metrics.interval.seconds", "1");
    System.setProperty("httpproxy.metrics.file", file.toString());
    System.setProperty("httpproxy.metrics.db", database.toString());
    try {
      Monitor.start("server");
      assertTrue(Monitor.isEnabled());
      final RequestContext first =
          new RequestContext("10.0.0.1", "/first", "GET", 0, System.nanoTime());
      Monitor.requestStarted(first);
      Monitor.requestCompleted(first, 200, 1L);
      await(() -> contains(file, "10.0.0.1"), 8);

      Monitor.stop();
      assertFalse(Monitor.isEnabled());

      // 完整复位后必须可以重新 start，且新周期数据能重新写入
      Monitor.start("server");
      assertTrue(Monitor.isEnabled());
      final RequestContext second =
          new RequestContext("10.0.0.2", "/second", "GET", 0, System.nanoTime());
      Monitor.requestStarted(second);
      Monitor.requestCompleted(second, 200, 1L);
      await(() -> contains(file, "10.0.0.2"), 8);
    } finally {
      Monitor.stop();
      restoreProperties(previous);
      deleteRecursively(dir);
    }
  }

  private static String[] saveProperties() {
    final String[] previous = new String[PROPERTIES.length];
    for (int i = 0; i < PROPERTIES.length; i++) {
      previous[i] = System.getProperty(PROPERTIES[i]);
    }
    return previous;
  }

  private static void restoreProperties(final String[] previous) {
    for (int i = 0; i < PROPERTIES.length; i++) {
      if (previous[i] == null) {
        System.clearProperty(PROPERTIES[i]);
      } else {
        System.setProperty(PROPERTIES[i], previous[i]);
      }
    }
  }

  private static boolean contains(final Path file, final String text) {
    try {
      return Files.exists(file) && Files.readString(file, StandardCharsets.UTF_8).contains(text);
    } catch (IOException e) {
      return false;
    }
  }

  private static long count(final Path database, final String table) {
    return scalar(database, "SELECT COUNT(*) FROM " + table);
  }

  private static long scalar(final Path database, final String sql) {
    try (Connection connection =
            DriverManager.getConnection("jdbc:sqlite:" + database.toAbsolutePath());
        Statement statement = connection.createStatement();
        ResultSet rows = statement.executeQuery(sql)) {
      return rows.next() ? rows.getLong(1) : 0L;
    } catch (Exception e) {
      return 0L;
    }
  }

  private static void await(final BooleanSupplier condition, final int timeoutSeconds)
      throws InterruptedException {
    final long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(timeoutSeconds);
    while (System.nanoTime() < deadline) {
      if (condition.getAsBoolean()) {
        return;
      }
      Thread.sleep(100L);
    }
    throw new AssertionError("condition not met within " + timeoutSeconds + "s");
  }

  private static void deleteRecursively(final Path root) {
    if (root == null || !Files.exists(root)) {
      return;
    }
    try (var paths = Files.walk(root)) {
      paths
          .sorted(Comparator.reverseOrder())
          .forEach(
              path -> {
                try {
                  Files.deleteIfExists(path);
                } catch (IOException ignored) {
                  // 临时目录清理失败不影响测试结论
                }
              });
    } catch (IOException ignored) {
      // 临时目录清理失败不影响测试结论
    }
  }
}
