package com.httpproxy.protocol;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Arrays;

/**
 * 连接建立后、压缩流之前的明文握手。
 *
 * <p>格式固定 8 字节：{@code magic(4B "HPX2") + version(1B) + compression(1B) + reserved(2B)}。
 * 握手不压缩，双方完成握手后才把后续字节流包进 zstd。
 */
public final class TunnelHandshake {

  public static final int HEADER_LENGTH = 8;

  private static final byte[] MAGIC = {'H', 'P', 'X', '2'};
  private static final int VERSION = 1;
  private static final int COMPRESSION_ZSTD = 1;

  private TunnelHandshake() {}

  /** 发送本端握手 */
  public static void write(final OutputStream out) throws IOException {
    final byte[] header = new byte[HEADER_LENGTH];
    System.arraycopy(MAGIC, 0, header, 0, MAGIC.length);
    header[4] = (byte) VERSION;
    header[5] = (byte) COMPRESSION_ZSTD;
    out.write(header);
    out.flush();
  }

  /** 读取并校验对端握手 */
  public static void readAndValidate(final InputStream in) throws IOException {
    final byte[] header = in.readNBytes(HEADER_LENGTH);
    if (header.length < HEADER_LENGTH) {
      throw new IOException("Incomplete tunnel handshake");
    }
    if (!Arrays.equals(Arrays.copyOf(header, MAGIC.length), MAGIC)) {
      throw new IOException("Unsupported tunnel protocol");
    }
    final int version = header[4] & 0xFF;
    final int compression = header[5] & 0xFF;
    if (version != VERSION || compression != COMPRESSION_ZSTD) {
      throw new IOException(
          "Unsupported tunnel protocol version=" + version + ", compression=" + compression);
    }
  }
}
