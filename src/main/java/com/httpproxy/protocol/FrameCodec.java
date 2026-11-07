package com.httpproxy.protocol;

import com.httpproxy.pojo.Packet;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/**
 * 帧编解码。
 *
 * <p>帧格式：{@code type(1B) + flags(1B)}；非心跳帧再跟 {@code sessionId(varint) + payloadLen(varint) +
 * payload}。心跳帧只有 2 字节。
 *
 * <p>本类只负责"解压后的字节流 ↔ Packet"，压缩由 {@link com.httpproxy.util.SocketProtocol} 外层的 zstd 流完成。
 */
public final class FrameCodec {

  /** 单帧 payload 上限：与旧实现按 int 分配的上限保持一致 */
  public static final int MAX_PAYLOAD_LENGTH = Integer.MAX_VALUE;

  private static final int FLAGS = 0;

  private FrameCodec() {}

  public static void write(final OutputStream out, final Packet packet) throws IOException {
    final BinaryWriter writer = new BinaryWriter(out);
    writer.writeByte(packet.type().code());
    writer.writeByte(FLAGS);
    if (packet.isHeartbeat()) {
      return;
    }
    writer.writeVarLong(packet.sessionId());
    writer.writeVarLong(packet.payload().length);
    out.write(packet.payload());
  }

  public static Packet read(final InputStream in) throws IOException {
    final int typeCode = in.read();
    if (typeCode == -1) {
      throw new IOException("Connection closed.");
    }
    final int flags = in.read();
    if (flags == -1) {
      throw new IOException("Incomplete packet: missing size bytes.");
    }
    final FrameType type = FrameType.fromCode(typeCode);
    if (type == FrameType.HEARTBEAT) {
      return Packet.HEARTBEAT;
    }

    final long sessionId = readVarLong(in, "Connection closed.");
    final long length = readVarLong(in, "Incomplete packet: missing size bytes.");
    if (length < 0 || length > MAX_PAYLOAD_LENGTH) {
      throw new IOException("Incomplete packet: missing size bytes.");
    }

    final byte[] payload = new byte[(int) length];
    final int readBytes = in.readNBytes(payload, 0, payload.length);
    if (readBytes < payload.length) {
      throw new IOException("Incomplete packet data received.");
    }
    return new Packet(type, sessionId, payload);
  }

  private static long readVarLong(final InputStream in, final String eofMessage)
      throws IOException {
    long result = 0;
    int shift = 0;
    while (true) {
      final int b = in.read();
      if (b == -1) {
        throw new IOException(eofMessage);
      }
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
}
