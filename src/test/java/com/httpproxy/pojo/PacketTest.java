package com.httpproxy.pojo;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import org.junit.jupiter.api.Test;

/** {@link Packet} 的线上编码看护。 */
class PacketTest {

  @Test
  void convenienceConstructorEncodesHeader() {
    final byte[] data = "abc".getBytes(StandardCharsets.UTF_8);
    final Packet packet = new Packet(42L, data);

    assertEquals(42L, packet.sessionId());
    assertEquals(3L, packet.size());
    assertArrayEquals(data, packet.data());
    assertEquals(8, packet.sessionIdBytes().length);
    assertEquals(8, packet.sizeBytes().length);
    assertEquals(42L, ByteBuffer.wrap(packet.sessionIdBytes()).getLong());
    assertEquals(3L, ByteBuffer.wrap(packet.sizeBytes()).getLong());
    assertFalse(packet.isHeartbeat());
  }

  @Test
  void heartbeatSingletonUsesSentinelId() {
    assertTrue(Packet.HEARTBEAT.isHeartbeat());
    assertEquals(-1L, Packet.HEARTBEAT.sessionId());
    assertEquals(0L, Packet.HEARTBEAT.size());
    assertEquals(0, Packet.HEARTBEAT.data().length);
  }
}
