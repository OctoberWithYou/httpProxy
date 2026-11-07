package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.pojo.HttpRequestRecord;
import com.httpproxy.pojo.HttpResponseRecord;
import java.nio.charset.StandardCharsets;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** {@link HttpSerializer} 的 JSON 往返看护（含二进制体的 Base64 编码）。 */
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
  void requestJsonWireFormatIsStable() {
    final Map<String, List<String>> headers = new LinkedHashMap<>();
    headers.put("X-Test", List.of("v"));
    final HttpRequestRecord original =
        new HttpRequestRecord("GET", "/p", "HTTP/1.1", headers, new byte[] {1, 2, 3});

    final String json =
        new String(HttpSerializer.serializeRequest(original), StandardCharsets.UTF_8);

    // 隧道线上格式黄金用例：依赖升级（尤其 Gson）不得改变报文形状
    assertEquals(
        "{\"method\":\"GET\",\"path\":\"/p\",\"protocol\":\"HTTP/1.1\","
            + "\"headers\":{\"X-Test\":[\"v\"]},\"body\":\"AQID\"}",
        json);
  }

  @Test
  void sseStartJsonWireFormatIsStable() {
    final Map<String, List<String>> headers = new LinkedHashMap<>();
    headers.put("content-type", List.of("text/event-stream"));
    final HttpResponseRecord original = HttpResponseRecord.sseStart(200, "OK", "HTTP_2", headers);

    final String json =
        new String(HttpSerializer.serializeResponse(original), StandardCharsets.UTF_8);

    // body 为 null 时应被省略；字段顺序与既有报文保持一致
    assertEquals(
        "{\"statusCode\":200,\"reasonPhrase\":\"OK\",\"protocol\":\"HTTP_2\","
            + "\"headers\":{\"content-type\":[\"text/event-stream\"]},"
            + "\"isSse\":true,\"isSseEnd\":false}",
        json);
  }

  @Test
  void byteArrayAdapterReadsLegacyBase64AndArrayFormats() {
    final byte[] base64Json =
        "{\"method\":\"GET\",\"path\":\"/p\",\"protocol\":\"HTTP/1.1\",\"headers\":{},\"body\":\"AQID\"}"
            .getBytes(StandardCharsets.UTF_8);
    final byte[] arrayJson =
        "{\"method\":\"GET\",\"path\":\"/p\",\"protocol\":\"HTTP/1.1\",\"headers\":{},\"body\":[1,2,3]}"
            .getBytes(StandardCharsets.UTF_8);

    assertArrayEquals(new byte[] {1, 2, 3}, HttpSerializer.deserializeRequest(base64Json).body());
    assertArrayEquals(new byte[] {1, 2, 3}, HttpSerializer.deserializeRequest(arrayJson).body());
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
  void sseRecordsRoundTrip() {
    final Map<String, List<String>> headers = Map.of("Content-Type", List.of("text/event-stream"));
    final HttpResponseRecord start = HttpResponseRecord.sseStart(200, "OK", "HTTP_2", headers);
    final byte[] chunk = "event: message\ndata: {}\n\n".getBytes(StandardCharsets.UTF_8);
    final HttpResponseRecord event = HttpResponseRecord.sseEvent(chunk);
    final HttpResponseRecord end = HttpResponseRecord.sseEnd();

    final HttpResponseRecord parsedStart =
        HttpSerializer.deserializeResponse(HttpSerializer.serializeResponse(start));
    final HttpResponseRecord parsedEvent =
        HttpSerializer.deserializeResponse(HttpSerializer.serializeResponse(event));
    final HttpResponseRecord parsedEnd =
        HttpSerializer.deserializeResponse(HttpSerializer.serializeResponse(end));

    assertTrue(parsedStart.isSse());
    assertFalse(parsedStart.isSseEnd());
    assertEquals(200, parsedStart.statusCode());
    assertEquals(headers, parsedStart.headers());
    assertNull(parsedStart.body());

    assertTrue(parsedEvent.isSse());
    assertFalse(parsedEvent.isSseEnd());
    assertArrayEquals(chunk, parsedEvent.body());

    assertTrue(parsedEnd.isSse());
    assertTrue(parsedEnd.isSseEnd());
    assertNull(parsedEnd.body());
  }
}
