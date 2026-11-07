package com.httpproxy;

import com.httpproxy.util.SocketProtocol;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.concurrent.atomic.AtomicBoolean;
import lombok.extern.slf4j.Slf4j;

/**
 * 压缩级别动态配置。
 *
 * <p>配置文件默认 {@code compression-level.txt}，每 10 秒轮询一次；内容变化且合法时，更新全局级别， 并对所有活动隧道在 zstd 帧边界重开压缩流（接收端
 * continuous 模式可继续读取），无需重启。
 *
 * <p>格式：{@code level=22} 或单独一行 {@code 22}，支持 {@code #} 注释。启动时文件不存在会自动创建 {@code level=22}
 * 模板；创建失败时使用默认级别 12。
 */
@Slf4j
public final class CompressionConfig {

  private static final String CONFIG_FILE = "compression-level.txt";
  private static final Path CONFIG_PATH = Path.of(CONFIG_FILE);
  private static final long POLL_INTERVAL = resolvePollMillis();
  private static final String DEFAULT_CONFIG =
      "# zstd 压缩级别配置\n" + "# 范围 1-22，修改后 10 秒内自动生效\n" + "# 越高压缩比越好，CPU 越高；22 为最高\n" + "level=22\n";

  private static final AtomicBoolean STARTED = new AtomicBoolean(false);
  private static volatile String lastContent = null;

  private CompressionConfig() {}

  /** 启动配置加载与热更新；重复调用只生效一次 */
  public static void init() {
    if (!STARTED.compareAndSet(false, true)) {
      return;
    }
    loadFromFile(true);
    startWatcher();
  }

  private static void loadFromFile(final boolean initial) {
    if (!Files.exists(CONFIG_PATH)) {
      if (!initial) {
        return;
      }
      if (createDefaultIfMissing(CONFIG_PATH)) {
        log.info("压缩配置文件不存在，已创建默认文件: {} (level=22)", CONFIG_PATH.toAbsolutePath());
      }
      if (!Files.exists(CONFIG_PATH)) {
        log.info(
            "压缩配置文件创建失败，使用默认 level={}, 窗口={}",
            SocketProtocol.compressionLevel(),
            SocketProtocol.windowLabel());
        return;
      }
    }
    try {
      final String content = Files.readString(CONFIG_PATH).trim();
      if (content.equals(lastContent)) {
        return;
      }
      lastContent = content;
      final Integer level = parseLevel(content);
      if (level == null) {
        log.warn("压缩配置无效（格式: level=1-22），保留当前 level={}", SocketProtocol.compressionLevel());
        return;
      }
      final int previous = SocketProtocol.compressionLevel();
      SocketProtocol.setCompressionLevel(level);
      final int applied = SocketProtocol.applyCompressionLevelToActive(level);
      if (previous == level) {
        log.info("压缩配置已加载: level={}, 窗口={}, 活动连接={}", level, SocketProtocol.windowLabel(), applied);
      } else {
        log.info(
            "压缩级别已更新: {} -> {}, 窗口={}, 活动连接={}",
            previous,
            level,
            SocketProtocol.windowLabel(),
            applied);
      }
    } catch (IOException e) {
      log.warn("读取压缩配置失败: {}", e.getMessage());
    }
  }

  /** 解析配置内容；非法返回 null */
  static Integer parseLevel(final String content) {
    if (content == null) {
      return null;
    }
    for (final String line : content.split("\\R")) {
      final String text = line.trim();
      if (text.isEmpty() || text.startsWith("#")) {
        continue;
      }
      String value = text;
      final int equals = text.indexOf('=');
      if (equals >= 0) {
        final String key = text.substring(0, equals).trim();
        if (!"level".equalsIgnoreCase(key)) {
          continue;
        }
        value = text.substring(equals + 1).trim();
      }
      try {
        final int level = Integer.parseInt(value);
        if (level < SocketProtocol.MIN_COMPRESSION_LEVEL
            || level > SocketProtocol.MAX_COMPRESSION_LEVEL) {
          return null;
        }
        return level;
      } catch (NumberFormatException e) {
        return null;
      }
    }
    return null;
  }

  private static void startWatcher() {
    final Thread watcher =
        new Thread(
            () -> {
              while (true) {
                try {
                  Thread.sleep(POLL_INTERVAL);
                  loadFromFile(false);
                } catch (InterruptedException e) {
                  log.info("压缩配置热更新线程已中断");
                  break;
                }
              }
            },
            "compression-config-reload");
    watcher.setDaemon(true);
    watcher.start();
    log.info("压缩配置热更新已启动: 文件={}, 轮询={}ms", CONFIG_FILE, POLL_INTERVAL);
  }

  private static long resolvePollMillis() {
    final Long seconds = Long.getLong("httpproxy.compression.reload.seconds");
    return (seconds != null && seconds > 0 ? seconds : 10L) * 1000L;
  }

  /** 配置文件不存在时创建默认模板；返回是否由本次调用创建 */
  static boolean createDefaultIfMissing(final Path path) {
    if (Files.exists(path)) {
      return false;
    }
    try {
      Files.writeString(
          path,
          DEFAULT_CONFIG,
          StandardCharsets.UTF_8,
          StandardOpenOption.CREATE_NEW,
          StandardOpenOption.WRITE);
      return true;
    } catch (FileAlreadyExistsException e) {
      // 另一个进程同时创建，直接使用现有文件
      return false;
    } catch (IOException e) {
      log.warn("创建压缩配置文件失败: {}", e.getMessage());
      return false;
    }
  }
}
