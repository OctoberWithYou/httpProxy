package com.httpproxy.protocol;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.pojo.Packet;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import org.junit.jupiter.api.Test;

/** {@link FrameCodec} 的帧布局、心跳与异常文案看护。 */
class FrameCodecTest {

  @Test
  void writesDocumentedFrameLayout() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();

    FrameCodec.write(out, Packet.request(7L, new byte[] {'a', 'b', 'c'}));

    // type=REQUEST(1), flags=0, sessionId=7, length=3, payload
    assertArrayEquals(new byte[] {1, 0, 7, 3, 'a', 'b', 'c'}, out.toByteArray());
  }

  @Test
  void heartbeatIsTwoBytes() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();

    FrameCodec.write(out, Packet.HEARTBEAT);

    assertArrayEquals(new byte[] {6, 0}, out.toByteArray());
  }

  @Test
  void roundTripPreservesTypeSessionAndPayload() throws IOException {
    final byte[] payload = {0, 1, -1, 127, -128};
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    FrameCodec.write(out, Packet.sseChunk(123456L, payload));

    final Packet packet = FrameCodec.read(new ByteArrayInputStream(out.toByteArray()));

    assertEquals(FrameType.SSE_CHUNK, packet.type());
    assertEquals(123456L, packet.sessionId());
    assertArrayEquals(payload, packet.payload());
  }

  @Test
  void heartbeatReadsAsSingleton() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    FrameCodec.write(out, Packet.HEARTBEAT);

    assertTrue(FrameCodec.read(new ByteArrayInputStream(out.toByteArray())).isHeartbeat());
  }

  @Test
  void unknownTypeThrows() {
    final IOException error =
        assertThrows(
            IOException.class, () -> FrameCodec.read(new ByteArrayInputStream(new byte[] {99, 0})));
    assertEquals("Unknown frame type: 99", error.getMessage());
  }

  @Test
  void emptyStreamThrowsConnectionClosed() {
    final IOException error =
        assertThrows(
            IOException.class, () -> FrameCodec.read(new ByteArrayInputStream(new byte[0])));
    assertEquals("Connection closed.", error.getMessage());
  }

  @Test
  void missingFlagsThrowsIncompletePacket() {
    final IOException error =
        assertThrows(
            IOException.class, () -> FrameCodec.read(new ByteArrayInputStream(new byte[] {1})));
    assertEquals("Incomplete packet: missing size bytes.", error.getMessage());
  }

  @Test
  void truncatedSessionIdThrowsConnectionClosed() {
    final IOException error =
        assertThrows(
            IOException.class, () -> FrameCodec.read(new ByteArrayInputStream(new byte[] {1, 0})));
    assertEquals("Connection closed.", error.getMessage());
  }

  @Test
  void truncatedPayloadThrowsIncompleteData() {
    final IOException error =
        assertThrows(
            IOException.class,
            () -> FrameCodec.read(new ByteArrayInputStream(new byte[] {1, 0, 7, 5, 'a'})));
    assertEquals("Incomplete packet data received.", error.getMessage());
  }

  @Test
  void varintRoundTripHandlesLargeSessionIds() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    FrameCodec.write(out, Packet.request(Long.MAX_VALUE, new byte[0]));

    final Packet packet = FrameCodec.read(new ByteArrayInputStream(out.toByteArray()));

    assertEquals(Long.MAX_VALUE, packet.sessionId());
  }
}
