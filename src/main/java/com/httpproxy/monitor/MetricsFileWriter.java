package com.httpproxy.monitor;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.concurrent.atomic.AtomicLong;
import lombok.extern.slf4j.Slf4j;

/** 以原子覆盖方式写实时快照文件，保证 {@code watch -n 1 cat metrics.log} 看到的是完整最新内容。 */
@Slf4j
public final class MetricsFileWriter {

  private final Path file;
  private final Path temp;
  private final AtomicLong failures = new AtomicLong();

  public MetricsFileWriter(final Path file) {
    this.file = file.toAbsolutePath();
    // 临时文件名带 PID，避免多个进程写同一目录时互相覆盖临时文件
    this.temp =
        this.file.resolveSibling(this.file.getFileName() + ".tmp." + ProcessHandle.current().pid());
    try {
      final Path parent = this.file.getParent();
      if (parent != null) {
        Files.createDirectories(parent);
      }
    } catch (IOException e) {
      log.warn("Metrics directory create failed: {}", e.getMessage());
    }
  }

  public void write(final String content) {
    try {
      Files.writeString(
          temp,
          content,
          StandardCharsets.UTF_8,
          StandardOpenOption.CREATE,
          StandardOpenOption.TRUNCATE_EXISTING,
          StandardOpenOption.WRITE);
      replace();
    } catch (IOException e) {
      failures.incrementAndGet();
      log.warn("Metrics file write failed: {}", e.getMessage());
    }
  }

  public long failures() {
    return failures.get();
  }

  public Path file() {
    return file;
  }

  private void replace() {
    for (int attempt = 0; attempt < 3; attempt++) {
      try {
        Files.move(temp, file, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
        return;
      } catch (AtomicMoveNotSupportedException e) {
        try {
          moveWithoutAtomic();
        } catch (IOException fallback) {
          failures.incrementAndGet();
          log.warn("Metrics file replace failed: {}", fallback.getMessage());
        }
        return;
      } catch (IOException e) {
        if (attempt == 2) {
          try {
            moveWithoutAtomic();
            return;
          } catch (IOException fallback) {
            failures.incrementAndGet();
            log.warn("Metrics file replace failed: {}", fallback.getMessage());
            return;
          }
        }
        try {
          Thread.sleep(10L);
        } catch (InterruptedException interrupted) {
          Thread.currentThread().interrupt();
          return;
        }
      }
    }
  }

  private void moveWithoutAtomic() throws IOException {
    Files.move(temp, file, StandardCopyOption.REPLACE_EXISTING);
  }
}
