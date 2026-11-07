package com.httpproxy.pojo;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.protocol.FrameType;
import org.junit.jupiter.api.Test;

/** {@link Packet} 的帧类型与工厂方法看护。 */
class PacketTest {

  @Test
  void requestFactorySetsTypeAndPayload() {
    final byte[] payload = {1, 2, 3};
    final Packet packet = Packet.request(42L, payload);

    assertEquals(FrameType.REQUEST, packet.type());
    assertEquals(42L, packet.sessionId());
    assertArrayEquals(payload, packet.payload());
    assertFalse(packet.isHeartbeat());
  }

  @Test
  void nullPayloadBecomesEmpty() {
    final Packet packet = new Packet(FrameType.SSE_CHUNK, 1L, null);

    assertEquals(0, packet.payload().length);
  }

  @Test
  void sseFactoriesUseExpectedTypes() {
    assertEquals(FrameType.SSE_HEAD, Packet.sseHead(1L, new byte[0]).type());
    assertEquals(FrameType.SSE_CHUNK, Packet.sseChunk(1L, new byte[0]).type());
    assertEquals(FrameType.SSE_END, Packet.sseEnd(1L).type());
    assertEquals(FrameType.RESPONSE, Packet.response(1L, new byte[0]).type());
  }

  @Test
  void heartbeatSingletonUsesSentinel() {
    assertTrue(Packet.HEARTBEAT.isHeartbeat());
    assertEquals(FrameType.HEARTBEAT, Packet.HEARTBEAT.type());
    assertEquals(-1L, Packet.HEARTBEAT.sessionId());
    assertEquals(0, Packet.HEARTBEAT.payload().length);
  }
}
