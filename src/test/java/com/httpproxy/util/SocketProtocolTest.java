package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.pojo.Packet;
import com.httpproxy.protocol.FrameType;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import org.junit.jupiter.api.Test;

/** {@link SocketProtocol} 的 zstd 流、帧往返与心跳看护。 */
class SocketProtocolTest {

  @Test
  void roundTripMultipleFrames() throws IOException {
    final byte[] first = "first".getBytes(StandardCharsets.UTF_8);
    final byte[] second = "second".getBytes(StandardCharsets.UTF_8);
    final byte[] wire = encode(Packet.request(1L, first), Packet.sseChunk(2L, second));

    try (SocketProtocol protocol = decode(wire)) {
      final Packet firstPacket = protocol.receive();
      final Packet secondPacket = protocol.receive();

      assertEquals(FrameType.REQUEST, firstPacket.type());
      assertEquals(1L, firstPacket.sessionId());
      assertArrayEquals(first, firstPacket.payload());
      assertEquals(FrameType.SSE_CHUNK, secondPacket.type());
      assertEquals(2L, secondPacket.sessionId());
      assertArrayEquals(second, secondPacket.payload());
    }
  }

  @Test
  void heartbeatReturnsNull() throws IOException {
    final byte[] wire = encode(Packet.HEARTBEAT);

    try (SocketProtocol protocol = decode(wire)) {
      assertNull(protocol.receive());
    }
  }

  @Test
  void repetitiveSseStreamIsCompressed() throws IOException {
    final byte[] chunk =
        ("event: message_delta\n"
                + "data: {\"type\":\"content_block_delta\",\"index\":0,"
                + "\"delta\":{\"type\":\"text_delta\",\"text\":\"hello world\"}}\n\n")
            .getBytes(StandardCharsets.UTF_8);
    final int frames = 100;

    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    try (SocketProtocol protocol = new SocketProtocol(new ByteArrayInputStream(new byte[0]), out)) {
      for (int i = 0; i < frames; i++) {
        protocol.send(Packet.sseChunk(i, chunk));
      }
    }

    final int uncompressed = chunk.length * frames;
    assertTrue(
        out.size() < uncompressed / 2,
        "expected zstd to at least halve repetitive SSE stream, got "
            + out.size()
            + " for "
            + uncompressed);
  }

  @Test
  void compressedStreamPreservesPayloadBytes() throws IOException {
    // 用一段二进制 SSE 数据验证压缩不会改变字节内容
    final byte[] chunk = new byte[4096];
    for (int i = 0; i < chunk.length; i++) {
      chunk[i] = (byte) (i * 17);
    }
    final byte[] wire = encode(Packet.sseChunk(9L, chunk));

    try (SocketProtocol protocol = decode(wire)) {
      final Packet packet = protocol.receive();

      assertEquals(9L, packet.sessionId());
      assertArrayEquals(chunk, packet.payload());
    }
  }

  private static byte[] encode(final Packet... packets) throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    try (SocketProtocol protocol = new SocketProtocol(new ByteArrayInputStream(new byte[0]), out)) {
      for (final Packet packet : packets) {
        protocol.send(packet);
      }
    }
    return out.toByteArray();
  }

  private static SocketProtocol decode(final byte[] wire) throws IOException {
    return new SocketProtocol(new ByteArrayInputStream(wire), new ByteArrayOutputStream());
  }
}
