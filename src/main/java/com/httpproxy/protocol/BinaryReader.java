package com.httpproxy.protocol;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** 二进制读取器，与 {@link BinaryWriter} 严格对称。 */
public final class BinaryReader {

  private static final int MAX_LENGTH = Integer.MAX_VALUE;

  private final byte[] data;
  private int position;

  public BinaryReader(final byte[] data) {
    this.data = data;
  }

  public boolean hasRemaining() {
    return position < data.length;
  }

  public int readByte() throws IOException {
    ensure(1);
    return data[position++] & 0xFF;
  }

  /** 无符号 LEB128 */
  public long readVarLong() throws IOException {
    long result = 0;
    int shift = 0;
    while (true) {
      final int b = readByte();
      result |= (long) (b & 0x7F) << shift;
      if ((b & 0x80) == 0) {
        return result;
      }
      shift += 7;
      if (shift >= 64) {
        throw new IOException("Invalid varint");
      }
    }
  }

  public String readNullableString() throws IOException {
    if (readByte() == 0) {
      return null;
    }
    return readString();
  }

  public String readString() throws IOException {
    final int length = readLength();
    ensure(length);
    final String value = new String(data, position, length, StandardCharsets.UTF_8);
    position += length;
    return value;
  }

  public byte[] readNullableBytes() throws IOException {
    if (readByte() == 0) {
      return null;
    }
    return readBytes();
  }

  public byte[] readBytes() throws IOException {
    final int length = readLength();
    ensure(length);
    final byte[] value = new byte[length];
    System.arraycopy(data, position, value, 0, length);
    position += length;
    return value;
  }

  public Map<String, List<String>> readHeaders() throws IOException {
    if (readByte() == 0) {
      return null;
    }
    final int count = readLength();
    final Map<String, List<String>> headers = new HashMap<>();
    for (int i = 0; i < count; i++) {
      final String name = readString();
      final int valueCount = readLength();
      final List<String> values = new ArrayList<>(valueCount);
      for (int j = 0; j < valueCount; j++) {
        values.add(readString());
      }
      headers.put(name, values);
    }
    return headers;
  }

  private int readLength() throws IOException {
    final long length = readVarLong();
    if (length < 0 || length > MAX_LENGTH) {
      throw new IOException("Invalid length: " + length);
    }
    return (int) length;
  }

  private void ensure(final int length) throws IOException {
    if (length < 0 || position + length > data.length) {
      throw new IOException("Unexpected end of payload");
    }
  }
}
