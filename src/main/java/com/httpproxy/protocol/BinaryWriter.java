package com.httpproxy.protocol;

import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;

/**
 * 二进制写入器。
 *
 * <p>整数使用无符号 LEB128 varint；字符串/字节数组用 "1 字节存在标记 + varint 长度 + 内容"， 既保留 null 与空值的区别，又让长度接近 0 的值只占 1
 * 字节。
 */
public final class BinaryWriter {

  private final OutputStream out;

  public BinaryWriter(final OutputStream out) {
    this.out = out;
  }

  public void writeByte(final int value) throws IOException {
    out.write(value);
  }

  /** 无符号 LEB128，最多 10 字节 */
  public void writeVarLong(long value) throws IOException {
    while ((value & ~0x7FL) != 0) {
      out.write((int) ((value & 0x7F) | 0x80));
      value >>>= 7;
    }
    out.write((int) value);
  }

  public void writeNullableString(final String value) throws IOException {
    if (value == null) {
      out.write(0);
      return;
    }
    out.write(1);
    writeString(value);
  }

  public void writeString(final String value) throws IOException {
    final byte[] bytes = value.getBytes(StandardCharsets.UTF_8);
    writeVarLong(bytes.length);
    out.write(bytes);
  }

  public void writeNullableBytes(final byte[] value) throws IOException {
    if (value == null) {
      out.write(0);
      return;
    }
    out.write(1);
    writeVarLong(value.length);
    out.write(value);
  }

  public void writeBytes(final byte[] value) throws IOException {
    writeVarLong(value.length);
    out.write(value);
  }

  public void writeHeaders(final Map<String, List<String>> headers) throws IOException {
    if (headers == null) {
      out.write(0);
      return;
    }
    out.write(1);
    writeVarLong(headers.size());
    for (final Map.Entry<String, List<String>> entry : headers.entrySet()) {
      writeString(entry.getKey());
      final List<String> values = entry.getValue();
      writeVarLong(values.size());
      for (final String value : values) {
        writeString(value);
      }
    }
  }
}
