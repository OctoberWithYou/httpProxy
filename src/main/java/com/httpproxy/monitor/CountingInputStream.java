package com.httpproxy.monitor;

import java.io.FilterInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.util.concurrent.atomic.AtomicLong;

/**
 * 统计底层流实际读入字节数（压缩后的线上字节）。
 *
 * <p>读流由单线程加锁访问，使用 {@link AtomicLong} 的 {@code get()} 计算增量，避免 {@code LongAdder.sum()} 的遍历开销。
 */
public final class CountingInputStream extends FilterInputStream {

  private final AtomicLong bytes = new AtomicLong();

  public CountingInputStream(final InputStream in) {
    super(in);
  }

  @Override
  public int read() throws IOException {
    final int value = super.read();
    if (value != -1) {
      bytes.incrementAndGet();
    }
    return value;
  }

  @Override
  public int read(final byte[] buffer, final int offset, final int length) throws IOException {
    final int read = super.read(buffer, offset, length);
    if (read > 0) {
      bytes.addAndGet(read);
    }
    return read;
  }

  /** 已读入的总字节数 */
  public long count() {
    return bytes.get();
  }
}
