package com.httpproxy.monitor;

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
    final String[] previous = new String[PROPERTIES.length];
    for (int i = 0; i < PROPERTIES.length; i++) {
      previous[i] = System.getProperty(PROPERTIES[i]);
    }
    System.setProperty("httpproxy.metrics.enabled", "true");
    System.setProperty("httpproxy.metrics.interval.seconds", "1");
    System.setProperty("httpproxy.metrics.file", file.toString());
    System.setProperty("httpproxy.metrics.db", database.toString());
    try {
      Monitor.start("server");

      final RequestContext normal =
          new RequestContext("127.0.0.1", "/hello", "GET", 0, System.nanoTime());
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
      Monitor.tunnelOpened();
      Monitor.tunnelPacketSent(FrameType.REQUEST, 10);
      Monitor.tunnelPacketReceived(FrameType.RESPONSE, 20);

      await(() -> contains(file, "127.0.0.1"), 8);
      final String report = Files.readString(file, StandardCharsets.UTF_8);
      assertTrue(report.contains("HTTP 代理监控快照"));
      assertTrue(report.contains("▌ 请求"));
      assertTrue(report.contains("▌ 趋势"));
      assertTrue(report.contains("127.0.0.1"));
      assertTrue(report.contains("/hello"));
      assertTrue(report.contains("▌ 存储"));

      await(() -> count(database, "metric_samples") > 0, 8);
      assertTrue(count(database, "metric_samples") > 0);
      assertTrue(count(database, "ip_usage") > 0);
      assertTrue(count(database, "path_usage") > 0);

      try (Connection connection =
              DriverManager.getConnection("jdbc:sqlite:" + database.toAbsolutePath());
          Statement statement = connection.createStatement();
          ResultSet rows = statement.executeQuery("SELECT COUNT(*) FROM v_metric_1m")) {
        assertTrue(rows.next());
      }
    } finally {
      Monitor.stop();
      for (int i = 0; i < PROPERTIES.length; i++) {
        if (previous[i] == null) {
          System.clearProperty(PROPERTIES[i]);
        } else {
          System.setProperty(PROPERTIES[i], previous[i]);
        }
      }
      deleteRecursively(dir);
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
    try (Connection connection =
            DriverManager.getConnection("jdbc:sqlite:" + database.toAbsolutePath());
        Statement statement = connection.createStatement();
        ResultSet rows = statement.executeQuery("SELECT COUNT(*) FROM " + table)) {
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
