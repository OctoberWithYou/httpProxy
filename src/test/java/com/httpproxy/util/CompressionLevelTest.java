package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.pojo.Packet;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import org.junit.jupiter.api.Test;

/** 压缩级别解析、窗口映射与高压缩级别往返看护。 */
class CompressionLevelTest {

  @Test
  void normalizesLevelsAndClampsRange() {
    assertEquals(19, SocketProtocol.normalizeCompressionLevel("19"));
    assertEquals(1, SocketProtocol.normalizeCompressionLevel("0"));
    assertEquals(22, SocketProtocol.normalizeCompressionLevel("99"));
    assertEquals(12, SocketProtocol.normalizeCompressionLevel("abc"));
    assertEquals(12, SocketProtocol.normalizeCompressionLevel(null));
    assertEquals(12, SocketProtocol.normalizeCompressionLevel(" "));
  }

  @Test
  void mapsLevelToWindow() {
    assertEquals(19, SocketProtocol.windowLogFor(1));
    assertEquals(19, SocketProtocol.windowLogFor(12));
    assertEquals(20, SocketProtocol.windowLogFor(13));
    assertEquals(21, SocketProtocol.windowLogFor(16));
    assertEquals(22, SocketProtocol.windowLogFor(19));
    assertEquals(22, SocketProtocol.windowLogFor(22));
  }

  @Test
  void highLevelStillRoundTripsPayload() throws IOException {
    final byte[] payload = repetitivePayload(50_000);
    final int previous = SocketProtocol.compressionLevel();
    try {
      SocketProtocol.setCompressionLevel(22);

      final byte[] wire = encode(Packet.request(1L, payload));
      try (SocketProtocol protocol =
          new SocketProtocol(new ByteArrayInputStream(wire), new ByteArrayOutputStream())) {
        final Packet decoded = protocol.receive();
        assertArrayEquals(payload, decoded.payload());
      }
      assertEquals("4MB", SocketProtocol.windowLabel());
    } finally {
      SocketProtocol.setCompressionLevel(previous);
    }
  }

  @Test
  void higherLevelShouldNotIncreaseWireSize() throws IOException {
    final byte[] payload = repetitivePayload(100_000);
    final int previous = SocketProtocol.compressionLevel();
    try {
      SocketProtocol.setCompressionLevel(1);
      final int low = encode(Packet.request(1L, payload)).length;

      SocketProtocol.setCompressionLevel(22);
      final int high = encode(Packet.request(1L, payload)).length;

      assertTrue(high <= low, "level 22 wire size " + high + " should be <= level 1 " + low);
    } finally {
      SocketProtocol.setCompressionLevel(previous);
    }
  }

  @Test
  void activeStreamLevelChangeRollsOverAtFrameBoundary() throws IOException {
    final int previous = SocketProtocol.compressionLevel();
    try {
      SocketProtocol.setCompressionLevel(12);
      final byte[] first = repetitivePayload(20_000);
      final byte[] second = repetitivePayload(30_000);
      final ByteArrayOutputStream out = new ByteArrayOutputStream();
      try (SocketProtocol sender = new SocketProtocol(new ByteArrayInputStream(new byte[0]), out)) {
        sender.send(Packet.request(1L, first));
        sender.applyCompressionLevel(22);
        sender.send(Packet.request(2L, second));
      }

      try (SocketProtocol receiver =
          new SocketProtocol(
              new ByteArrayInputStream(out.toByteArray()), new ByteArrayOutputStream())) {
        assertArrayEquals(first, receiver.receive().payload());
        assertArrayEquals(second, receiver.receive().payload());
      }
    } finally {
      SocketProtocol.setCompressionLevel(previous);
    }
  }

  private static byte[] repetitivePayload(final int size) {
    final StringBuilder text = new StringBuilder(size + 64);
    for (int i = 0; text.length() < size; i++) {
      text.append("{\"id\":")
          .append(i)
          .append(",\"text\":\"hello world document sentence ")
          .append(i)
          .append("\"},");
    }
    return text.toString().getBytes(StandardCharsets.UTF_8);
  }

  private static byte[] encode(final Packet packet) throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    try (SocketProtocol protocol = new SocketProtocol(new ByteArrayInputStream(new byte[0]), out)) {
      protocol.send(packet);
    }
    return out.toByteArray();
  }
}
