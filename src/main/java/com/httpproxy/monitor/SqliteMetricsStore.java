package com.httpproxy.monitor;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Connection;
import java.sql.DriverManager;
import java.sql.PreparedStatement;
import java.sql.ResultSet;
import java.sql.SQLException;
import java.sql.Statement;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.BlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicLong;
import lombok.extern.slf4j.Slf4j;

/**
 * 指标异步落库。
 *
 * <p>汇总线程只把快照放进有界队列，写库由独立线程完成；队列满时直接丢弃并计数，绝不阻塞业务。 SQLite 使用 WAL + 批量事务，表结构面向时间序列查询：
 *
 * <ul>
 *   <li>{@code metric_samples(ts, role, kind, name, dim, value)}：增量/速率/gauge/分桶；
 *   <li>{@code ip_usage}、{@code path_usage}：每个周期的 Top N + overflow；
 *   <li>{@code error_stats}：错误分类计数。
 * </ul>
 */
@Slf4j
public final class SqliteMetricsStore implements AutoCloseable {

  private static final int QUEUE_CAPACITY = 64;
  private static final int BATCH_SIZE = 16;

  private final Path database;
  private final int retentionDays;
  private final BlockingQueue<MetricsSnapshot> queue = new ArrayBlockingQueue<>(QUEUE_CAPACITY);
  private final AtomicLong written = new AtomicLong();
  private final AtomicLong dropped = new AtomicLong();
  private final AtomicLong lastWriteMs = new AtomicLong();
  private final AtomicBoolean running = new AtomicBoolean(true);
  private final Thread writer;

  private Connection writeConnection;
  private Connection readConnection;
  private volatile boolean schemaReady;
  private long lastRetentionSecond;

  public SqliteMetricsStore(final MetricsConfig config) {
    this.database = config.database().toAbsolutePath();
    this.retentionDays = config.retentionDays();
    this.writer = new Thread(this::runWriter, "metrics-writer");
    this.writer.setDaemon(true);
  }

  public void start() {
    try {
      final Path parent = database.getParent();
      if (parent != null) {
        Files.createDirectories(parent);
      }
    } catch (IOException e) {
      log.warn("Metrics database directory create failed: {}", e.getMessage());
    }
    writer.start();
    log.debug("Metrics SQLite store started: {}", database);
  }

  /** 非阻塞入队；返回 false 表示队列满已丢弃 */
  public boolean offer(final MetricsSnapshot snapshot) {
    if (!running.get()) {
      return false;
    }
    if (queue.offer(snapshot)) {
      return true;
    }
    dropped.incrementAndGet();
    return false;
  }

  public long queued() {
    return queue.size();
  }

  public long written() {
    return written.get();
  }

  public long dropped() {
    return dropped.get();
  }

  public long lastWriteMs() {
    return lastWriteMs.get();
  }

  /**
   * 查询某个时间点之后、按指标名聚合的增量总量，用于文件里的 1m/10m/1h/24h 趋势。
   *
   * @param sinceSeconds epoch 秒
   * @param role 指标角色（server/client），避免两个进程写同一数据库时趋势互相污染
   * @return name -> 增量总和；数据库未就绪时返回空 map
   */
  public Map<String, Long> trendTotals(final long sinceSeconds, final String role) {
    final Map<String, Long> result = new HashMap<>();
    if (!schemaReady) {
      return result;
    }
    try {
      final Connection connection = readConnection();
      try (PreparedStatement statement =
          connection.prepareStatement(
              "SELECT name, SUM(value) FROM metric_samples "
                  + "WHERE kind='delta' AND ts >= ? AND role = ? GROUP BY name")) {
        statement.setLong(1, sinceSeconds);
        statement.setString(2, role);
        try (ResultSet rows = statement.executeQuery()) {
          while (rows.next()) {
            result.put(rows.getString(1), rows.getLong(2));
          }
        }
      }
    } catch (Exception e) {
      log.debug("Metrics trend query failed: {}", e.getMessage());
    }
    return result;
  }

  @Override
  public void close() {
    if (!running.compareAndSet(true, false)) {
      return;
    }
    writer.interrupt();
    try {
      writer.join(2000L);
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
    }
    closeQuietly(writeConnection);
    closeQuietly(readConnection);
  }

  private void runWriter() {
    try {
      while (running.get()) {
        final MetricsSnapshot first;
        try {
          first = queue.poll(1L, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
          Thread.currentThread().interrupt();
          break;
        }
        if (first == null) {
          continue;
        }
        final List<MetricsSnapshot> batch = new ArrayList<>(BATCH_SIZE);
        batch.add(first);
        queue.drainTo(batch, BATCH_SIZE - 1);
        final long start = System.nanoTime();
        try {
          writeBatch(batch);
          written.addAndGet(batch.size());
          lastWriteMs.set(TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - start));
        } catch (Exception e) {
          log.warn("Metrics write failed: {}", e.getMessage());
          closeQuietly(writeConnection);
          writeConnection = null;
        }
      }
    } finally {
      drainRemaining();
      closeQuietly(writeConnection);
    }
  }

  private void drainRemaining() {
    final List<MetricsSnapshot> remaining = new ArrayList<>();
    queue.drainTo(remaining);
    if (remaining.isEmpty()) {
      return;
    }
    try {
      writeBatch(remaining);
      written.addAndGet(remaining.size());
    } catch (Exception e) {
      dropped.addAndGet(remaining.size());
      log.warn("Metrics final write failed: {}", e.getMessage());
    }
  }

  private void writeBatch(final List<MetricsSnapshot> batch) throws SQLException {
    final Connection connection = connection();
    connection.setAutoCommit(false);
    try (PreparedStatement metric =
        connection.prepareStatement(
            "INSERT INTO metric_samples(ts, role, kind, name, dim, value) VALUES(?, ?, ?, ?, ?, ?)")) {
      try (PreparedStatement ip =
              connection.prepareStatement(
                  "INSERT OR REPLACE INTO ip_usage(ts, role, ip, requests, blocked, "
                      + "request_bytes, response_bytes, errors, in_flight) VALUES(?, ?, ?, ?, ?, ?, ?, ?, ?)");
          PreparedStatement path =
              connection.prepareStatement(
                  "INSERT OR REPLACE INTO path_usage(ts, role, path, requests, "
                      + "request_bytes, response_bytes, errors) VALUES(?, ?, ?, ?, ?, ?, ?)");
          PreparedStatement error =
              connection.prepareStatement(
                  "INSERT OR REPLACE INTO error_stats(ts, role, category, count) VALUES(?, ?, ?, ?)")) {
        for (final MetricsSnapshot snapshot : batch) {
          insertMetrics(metric, snapshot);
          insertIps(ip, snapshot);
          insertPaths(path, snapshot);
          insertErrors(error, snapshot);
        }
        metric.executeBatch();
        ip.executeBatch();
        path.executeBatch();
        error.executeBatch();
        connection.commit();
      }
    } catch (SQLException e) {
      // rollback 失败不能覆盖原始的 commit/写入异常
      try {
        connection.rollback();
      } catch (SQLException rollbackFailure) {
        e.addSuppressed(rollbackFailure);
      }
      throw e;
    } finally {
      // 恢复自动提交失败也不能覆盖原始异常，只记录调试日志
      try {
        connection.setAutoCommit(true);
      } catch (SQLException restoreFailure) {
        log.debug("Metrics connection autoCommit restore failed: {}", restoreFailure.getMessage());
      }
    }
    maybeRetention(connection);
  }

  private void insertMetrics(final PreparedStatement statement, final MetricsSnapshot snapshot)
      throws SQLException {
    final long ts = snapshot.ts();
    final String role = snapshot.role();
    // 累计 totals 不再每周期落库：趋势统一基于 delta 计算，避免数据库无限膨胀
    insertMap(statement, ts, role, "delta", snapshot.deltas(), null);
    insertMap(statement, ts, role, "gauge", snapshot.gauges(), null);
    insertMap(statement, ts, role, "gaugePeak", snapshot.gaugePeaks(), null);
    for (final Map.Entry<String, Double> rate : snapshot.rates().entrySet()) {
      final String key = rate.getKey();
      final int at = key.lastIndexOf('@');
      final String name = at > 0 ? key.substring(0, at) : key;
      final String dim = at > 0 ? key.substring(at + 1) : null;
      insertMetric(statement, ts, role, "rate", name, dim, rate.getValue());
    }
    for (final Map.Entry<String, Long> bucket : snapshot.buckets().entrySet()) {
      final String key = bucket.getKey();
      final int dot = key.lastIndexOf('.');
      final String name = dot > 0 ? key.substring(0, dot) : key;
      final String dim = dot > 0 ? key.substring(dot + 1) : null;
      insertMetric(statement, ts, role, "bucket", name, dim, bucket.getValue());
    }
    for (final Map.Entry<String, Long> method : snapshot.methods().entrySet()) {
      insertMetric(statement, ts, role, "count", "http.method", method.getKey(), method.getValue());
    }
    for (final Map.Entry<String, Long> status : snapshot.statusClasses().entrySet()) {
      insertMetric(
          statement, ts, role, "count", "http.statusClass", status.getKey(), status.getValue());
    }
    for (final Map.Entry<String, Long> packets : snapshot.tunnelPacketsOut().entrySet()) {
      insertMetric(
          statement, ts, role, "count", "tunnel.packetsOut", packets.getKey(), packets.getValue());
    }
    for (final Map.Entry<String, Long> packets : snapshot.tunnelPacketsIn().entrySet()) {
      insertMetric(
          statement, ts, role, "count", "tunnel.packetsIn", packets.getKey(), packets.getValue());
    }
  }

  private void insertMap(
      final PreparedStatement statement,
      final long ts,
      final String role,
      final String kind,
      final Map<String, Long> values,
      final String dim)
      throws SQLException {
    for (final Map.Entry<String, Long> entry : values.entrySet()) {
      insertMetric(statement, ts, role, kind, entry.getKey(), dim, entry.getValue());
    }
  }

  private void insertMetric(
      final PreparedStatement statement,
      final long ts,
      final String role,
      final String kind,
      final String name,
      final String dim,
      final double value)
      throws SQLException {
    if (value == 0.0d) {
      // 零值没有信息量，跳过写入以控制 SQLite 体积
      return;
    }
    statement.setLong(1, ts);
    statement.setString(2, role);
    statement.setString(3, kind);
    statement.setString(4, name);
    statement.setString(5, dim);
    statement.setDouble(6, value);
    statement.addBatch();
  }

  private void insertIps(final PreparedStatement statement, final MetricsSnapshot snapshot)
      throws SQLException {
    if (snapshot.ipsFromPreviousPeriod()) {
      // 最近一次非空快照已落过库，文件名/面板继续展示，但不要按新 ts 重复写一份
      return;
    }
    for (final MetricsSnapshot.IpRow row : snapshot.ips()) {
      statement.setLong(1, snapshot.ts());
      statement.setString(2, snapshot.role());
      statement.setString(3, row.ip());
      statement.setLong(4, row.requests());
      statement.setLong(5, row.blocked());
      statement.setLong(6, row.requestBytes());
      statement.setLong(7, row.responseBytes());
      statement.setLong(8, row.errors());
      statement.setLong(9, row.inFlight());
      statement.addBatch();
    }
  }

  private void insertPaths(final PreparedStatement statement, final MetricsSnapshot snapshot)
      throws SQLException {
    if (snapshot.pathsFromPreviousPeriod()) {
      // 同上：避免空闲周期反复写入最近一次非空快照
      return;
    }
    for (final MetricsSnapshot.PathRow row : snapshot.paths()) {
      statement.setLong(1, snapshot.ts());
      statement.setString(2, snapshot.role());
      statement.setString(3, row.path());
      statement.setLong(4, row.requests());
      statement.setLong(5, row.requestBytes());
      statement.setLong(6, row.responseBytes());
      statement.setLong(7, row.errors());
      statement.addBatch();
    }
  }

  private void insertErrors(final PreparedStatement statement, final MetricsSnapshot snapshot)
      throws SQLException {
    for (final Map.Entry<String, Long> entry : snapshot.errorsByCategory().entrySet()) {
      statement.setLong(1, snapshot.ts());
      statement.setString(2, snapshot.role());
      statement.setString(3, entry.getKey());
      statement.setLong(4, entry.getValue());
      statement.addBatch();
    }
  }

  private void maybeRetention(final Connection connection) {
    final long now = System.currentTimeMillis() / 1000L;
    if (now - lastRetentionSecond < 3600L) {
      return;
    }
    lastRetentionSecond = now;
    final long cutoff = now - (long) retentionDays * 86400L;
    try (PreparedStatement metric =
            connection.prepareStatement("DELETE FROM metric_samples WHERE ts < ?");
        PreparedStatement ip = connection.prepareStatement("DELETE FROM ip_usage WHERE ts < ?");
        PreparedStatement path =
            connection.prepareStatement("DELETE FROM path_usage WHERE ts < ?");
        PreparedStatement error =
            connection.prepareStatement("DELETE FROM error_stats WHERE ts < ?")) {
      metric.setLong(1, cutoff);
      ip.setLong(1, cutoff);
      path.setLong(1, cutoff);
      error.setLong(1, cutoff);
      metric.executeUpdate();
      ip.executeUpdate();
      path.executeUpdate();
      error.executeUpdate();
    } catch (SQLException e) {
      log.warn("Metrics retention failed: {}", e.getMessage());
    }
  }

  private Connection connection() throws SQLException {
    if (writeConnection == null || writeConnection.isClosed()) {
      writeConnection = open(database, false);
      createSchema(writeConnection);
      schemaReady = true;
    }
    return writeConnection;
  }

  private Connection readConnection() throws SQLException {
    if (readConnection == null || readConnection.isClosed()) {
      readConnection = open(database, true);
    }
    return readConnection;
  }

  private static Connection open(final Path path, final boolean readOnly) throws SQLException {
    final Connection connection = DriverManager.getConnection("jdbc:sqlite:" + path);
    try (Statement statement = connection.createStatement()) {
      statement.execute("PRAGMA journal_mode=WAL");
      statement.execute("PRAGMA synchronous=NORMAL");
      statement.execute("PRAGMA busy_timeout=5000");
      if (readOnly) {
        statement.execute("PRAGMA query_only=ON");
      }
    }
    return connection;
  }

  private static void createSchema(final Connection connection) throws SQLException {
    try (Statement statement = connection.createStatement()) {
      statement.execute(
          "CREATE TABLE IF NOT EXISTS metric_samples("
              + "ts INTEGER NOT NULL, role TEXT NOT NULL, kind TEXT NOT NULL, "
              + "name TEXT NOT NULL, dim TEXT, value REAL NOT NULL)");
      statement.execute(
          "CREATE INDEX IF NOT EXISTS idx_metric_samples_name_ts " + "ON metric_samples(name, ts)");
      statement.execute("CREATE INDEX IF NOT EXISTS idx_metric_samples_ts ON metric_samples(ts)");
      // 趋势查询固定按 kind='delta' + ts 范围过滤，复合索引避免全表扫描
      statement.execute(
          "CREATE INDEX IF NOT EXISTS idx_metric_samples_kind_ts ON metric_samples(kind, ts)");
      statement.execute(
          "CREATE TABLE IF NOT EXISTS ip_usage("
              + "ts INTEGER NOT NULL, role TEXT NOT NULL, ip TEXT NOT NULL, "
              + "requests INTEGER NOT NULL, blocked INTEGER NOT NULL, "
              + "request_bytes INTEGER NOT NULL, response_bytes INTEGER NOT NULL, "
              + "errors INTEGER NOT NULL, in_flight INTEGER NOT NULL, "
              + "PRIMARY KEY(ts, role, ip))");
      statement.execute(
          "CREATE TABLE IF NOT EXISTS path_usage("
              + "ts INTEGER NOT NULL, role TEXT NOT NULL, path TEXT NOT NULL, "
              + "requests INTEGER NOT NULL, request_bytes INTEGER NOT NULL, "
              + "response_bytes INTEGER NOT NULL, errors INTEGER NOT NULL, "
              + "PRIMARY KEY(ts, role, path))");
      statement.execute(
          "CREATE TABLE IF NOT EXISTS error_stats("
              + "ts INTEGER NOT NULL, role TEXT NOT NULL, category TEXT NOT NULL, "
              + "count INTEGER NOT NULL, PRIMARY KEY(ts, role, category))");
      statement.execute(
          "CREATE VIEW IF NOT EXISTS v_requests_10s AS "
              + "SELECT ts, role, value AS requests FROM metric_samples "
              + "WHERE kind='delta' AND name='http.requests'");
      statement.execute(
          "CREATE VIEW IF NOT EXISTS v_requests_1m AS "
              + "SELECT ts / 60 * 60 AS bucket, role, SUM(value) AS requests "
              + "FROM metric_samples WHERE kind='delta' AND name='http.requests' "
              + "GROUP BY bucket, role");
      statement.execute(
          "CREATE VIEW IF NOT EXISTS v_metric_1m AS "
              + "SELECT ts / 60 * 60 AS bucket, role, name, SUM(value) AS value "
              + "FROM metric_samples WHERE kind='delta' "
              + "GROUP BY bucket, role, name");
    }
  }

  private static void closeQuietly(final Connection connection) {
    if (connection == null) {
      return;
    }
    try {
      connection.close();
    } catch (SQLException ignored) {
      // 关闭失败不影响进程
    }
  }
}
