package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;

import com.httpproxy.pojo.Packet;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import org.junit.jupiter.api.Test;

/** {@link SocketProtocol} 的帧布局、心跳与异常文案看护。 */
class SocketProtocolTest {

  private static final int HEADER_LENGTH = 16;

  @Test
  void sendProducesDocumentedFrameLayout() throws IOException {
    final byte[] data = "hello".getBytes(StandardCharsets.UTF_8);
    final ByteArrayOutputStream out = new ByteArrayOutputStream();

    new SocketProtocol(new ByteArrayInputStream(new byte[0]), out).send(new Packet(7L, data));

    final byte[] wire = out.toByteArray();
    assertEquals(HEADER_LENGTH + data.length, wire.length);
    final ByteBuffer buffer = ByteBuffer.wrap(wire);
    assertEquals(7L, buffer.getLong());
    assertEquals(data.length, buffer.getLong());
    final byte[] payload = new byte[data.length];
    buffer.get(payload);
    assertArrayEquals(data, payload);
  }

  @Test
  void receiveRoundTrip() throws IOException {
    final byte[] data = "payload".getBytes(StandardCharsets.UTF_8);
    final SocketProtocol protocol = receiveFrom(frame(9L, data));

    final Packet packet = protocol.receive();

    assertNotNull(packet);
    assertEquals(9L, packet.sessionId());
    assertEquals(data.length, packet.size());
    assertArrayEquals(data, packet.data());
  }

  @Test
  void heartbeatIsConsumedAndReturnsNull() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    new SocketProtocol(new ByteArrayInputStream(new byte[0]), out).sendHeartbeat();

    assertNull(receiveFrom(out.toByteArray()).receive());
  }

  @Test
  void shortSessionIdHeaderReturnsNull() throws IOException {
    final SocketProtocol protocol = receiveFrom(new byte[] {1, 2, 3});
    assertNull(protocol.receive());
  }

  @Test
  void emptyStreamThrowsConnectionClosed() {
    final IOException error =
        assertThrows(IOException.class, () -> receiveFrom(new byte[0]).receive());
    assertEquals("Connection closed.", error.getMessage());
  }

  @Test
  void missingSizeBytesThrows() {
    final byte[] onlySessionId = ByteBuffer.allocate(8).putLong(1L).array();
    final IOException error =
        assertThrows(IOException.class, () -> receiveFrom(onlySessionId).receive());
    assertEquals("Incomplete packet: missing size bytes.", error.getMessage());
  }

  @Test
  void incompleteDataThrows() {
    // 声明 5 字节 data，实际只给 2 字节
    final byte[] wire = new byte[HEADER_LENGTH + 2];
    ByteBuffer.wrap(wire).putLong(1L).putLong(5L);

    final IOException error = assertThrows(IOException.class, () -> receiveFrom(wire).receive());
    assertEquals("Incomplete packet data received.", error.getMessage());
  }

  @Test
  void negativeSizeTreatedAsEmptyData() throws IOException {
    final byte[] wire = new byte[HEADER_LENGTH];
    ByteBuffer.wrap(wire).putLong(1L).putLong(-5L);

    final Packet packet = receiveFrom(wire).receive();

    assertNotNull(packet);
    assertEquals(0L, packet.size());
    assertEquals(0, packet.data().length);
  }

  private static byte[] frame(final long sessionId, final byte[] data) throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    new SocketProtocol(new ByteArrayInputStream(new byte[0]), out)
        .send(new Packet(sessionId, data));
    return out.toByteArray();
  }

  private static SocketProtocol receiveFrom(final byte[] wire) {
    return new SocketProtocol(new ByteArrayInputStream(wire), new ByteArrayOutputStream());
  }
}
