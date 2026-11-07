package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.pojo.HttpRequestRecord;
import com.httpproxy.pojo.HttpResponseRecord;
import com.httpproxy.pojo.Packet;
import com.httpproxy.protocol.FrameType;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** {@link HttpSerializer} 的二进制编解码与帧类型选择看护。 */
class HttpSerializerTest {

  @Test
  void requestRoundTripPreservesAllFields() {
    final Map<String, List<String>> headers = new LinkedHashMap<>();
    headers.put("Content-Type", List.of("application/json"));
    headers.put("X-Multi", List.of("a", "b"));
    final byte[] body = {0, 1, 2, -1, 127, -128};
    final HttpRequestRecord original =
        new HttpRequestRecord(
            "POST", "/apps/anthropic/v1/messages?beta=1", "HTTP/1.1", headers, body);

    final HttpRequestRecord parsed =
        HttpSerializer.deserializeRequest(HttpSerializer.serializeRequest(original));

    assertEquals(original.method(), parsed.method());
    assertEquals(original.path(), parsed.path());
    assertEquals(original.protocol(), parsed.protocol());
    assertEquals(original.headers(), parsed.headers());
    assertArrayEquals(original.body(), parsed.body());
  }

  @Test
  void requestPreservesNullAndEmptyBodies() {
    final HttpRequestRecord nullBody =
        new HttpRequestRecord("GET", "/p", "HTTP/1.1", Map.of(), null);
    final HttpRequestRecord emptyBody =
        new HttpRequestRecord("GET", "/p", "HTTP/1.1", Map.of(), new byte[0]);

    assertNull(HttpSerializer.deserializeRequest(HttpSerializer.serializeRequest(nullBody)).body());
    assertEquals(
        0,
        HttpSerializer.deserializeRequest(HttpSerializer.serializeRequest(emptyBody))
            .body()
            .length);
  }

  @Test
  void normalResponseRoundTrip() {
    final Map<String, List<String>> headers = Map.of("content-type", List.of("text/plain"));
    final byte[] body = "hello".getBytes(StandardCharsets.UTF_8);
    final HttpResponseRecord original =
        HttpResponseRecord.normal(201, "Created", "HTTP_2", headers, body);

    final HttpResponseRecord parsed =
        HttpSerializer.deserializeResponse(HttpSerializer.serializeResponse(original));

    assertEquals(201, parsed.statusCode());
    assertEquals("Created", parsed.reasonPhrase());
    assertEquals("HTTP_2", parsed.protocol());
    assertEquals(headers, parsed.headers());
    assertArrayEquals(body, parsed.body());
    assertFalse(parsed.isSse());
    assertFalse(parsed.isSseEnd());
  }

  @Test
  void sseHeadRoundTrip() {
    final Map<String, List<String>> headers = Map.of("Content-Type", List.of("text/event-stream"));
    final HttpResponseRecord original = HttpResponseRecord.sseStart(200, "OK", "HTTP_2", headers);

    final HttpResponseRecord parsed =
        HttpSerializer.deserializeSseHead(HttpSerializer.serializeSseHead(original));

    assertTrue(parsed.isSse());
    assertFalse(parsed.isSseEnd());
    assertEquals(200, parsed.statusCode());
    assertEquals("OK", parsed.reasonPhrase());
    assertEquals("HTTP_2", parsed.protocol());
    assertEquals(headers, parsed.headers());
    assertNull(parsed.body());
  }

  @Test
  void toResponsePacketSelectsFrameType() {
    final Map<String, List<String>> headers = Map.of("Content-Type", List.of("text/event-stream"));
    final byte[] chunk = "data: {}\n\n".getBytes(StandardCharsets.UTF_8);

    assertEquals(
        FrameType.RESPONSE,
        HttpSerializer.toResponsePacket(
                1L, HttpResponseRecord.normal(200, "OK", "HTTP/1.1", Map.of(), new byte[0]))
            .type());
    assertEquals(
        FrameType.SSE_HEAD,
        HttpSerializer.toResponsePacket(
                1L, HttpResponseRecord.sseStart(200, "OK", "HTTP_2", headers))
            .type());
    assertEquals(
        FrameType.SSE_CHUNK,
        HttpSerializer.toResponsePacket(1L, HttpResponseRecord.sseEvent(chunk)).type());
    assertEquals(
        FrameType.SSE_END, HttpSerializer.toResponsePacket(1L, HttpResponseRecord.sseEnd()).type());
  }

  @Test
  void toResponseRecordRoundTripsEachFrameType() {
    final byte[] chunk = "data: {}\n\n".getBytes(StandardCharsets.UTF_8);
    final Map<String, List<String>> headers = Map.of("content-type", List.of("text/event-stream"));

    final HttpResponseRecord normal =
        HttpSerializer.toResponseRecord(
            Packet.response(
                1L,
                HttpSerializer.serializeResponse(
                    HttpResponseRecord.normal(204, "No Content", "HTTP/1.1", Map.of(), null))));
    assertEquals(204, normal.statusCode());
    assertFalse(normal.isSse());

    final HttpResponseRecord head =
        HttpSerializer.toResponseRecord(
            Packet.sseHead(
                1L,
                HttpSerializer.serializeSseHead(
                    HttpResponseRecord.sseStart(200, "OK", "HTTP_2", headers))));
    assertTrue(head.isSse());
    assertFalse(head.isSseEnd());
    assertEquals(headers, head.headers());

    final HttpResponseRecord event = HttpSerializer.toResponseRecord(Packet.sseChunk(1L, chunk));
    assertTrue(event.isSse());
    assertArrayEquals(chunk, event.body());

    final HttpResponseRecord end = HttpSerializer.toResponseRecord(Packet.sseEnd(1L));
    assertTrue(end.isSse());
    assertTrue(end.isSseEnd());
  }

  @Test
  void binaryPayloadDoesNotBase64ExpandBody() {
    final byte[] body = new byte[10_000];
    for (int i = 0; i < body.length; i++) {
      body[i] = (byte) (i * 31);
    }
    final HttpRequestRecord record =
        new HttpRequestRecord("POST", "/upload", "HTTP/1.1", Map.of("X-Test", List.of("v")), body);

    final byte[] payload = HttpSerializer.serializeRequest(record);

    // 二进制协议直接放原始字节；旧 JSON + Base64 至少是 1.33 倍
    assertTrue(payload.length < body.length + 512);
  }
}
