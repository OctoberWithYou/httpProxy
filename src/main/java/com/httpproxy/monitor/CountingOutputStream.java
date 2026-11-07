package com.httpproxy.monitor;

import java.io.FilterOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.concurrent.atomic.AtomicLong;

/**
 * 统计底层流实际写出字节数（压缩后的线上字节）。
 *
 * <p>写流由单线程加锁访问，使用 {@link AtomicLong} 的 {@code get()} 计算增量，避免 {@code LongAdder.sum()} 的遍历开销。
 */
public final class CountingOutputStream extends FilterOutputStream {

  private final AtomicLong bytes = new AtomicLong();

  public CountingOutputStream(final OutputStream out) {
    super(out);
  }

  @Override
  public void write(final int value) throws IOException {
    out.write(value);
    bytes.incrementAndGet();
  }

  @Override
  public void write(final byte[] buffer, final int offset, final int length) throws IOException {
    out.write(buffer, offset, length);
    bytes.addAndGet(length);
  }

  /** 已写出的总字节数 */
  public long count() {
    return bytes.get();
  }
}
