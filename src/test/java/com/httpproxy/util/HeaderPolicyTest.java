package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** {@link HeaderPolicy} 的发送端头过滤看护。 */
class HeaderPolicyTest {

  @Test
  void requestHeadersDropHeadersTheClientWouldDiscard() {
    final Map<String, List<String>> headers =
        Map.of(
            "Content-Type", List.of("application/json"),
            "Host", List.of("ai-green.yasdb.com"),
            "Content-Length", List.of("10"),
            "Connection", List.of("keep-alive"),
            "X-Trace", List.of("v"));

    final Map<String, List<String>> filtered = HeaderPolicy.filterRequestHeaders(headers);

    assertEquals(List.of("application/json"), filtered.get("Content-Type"));
    assertEquals(List.of("v"), filtered.get("X-Trace"));
    assertFalse(filtered.containsKey("Host"));
    assertFalse(filtered.containsKey("Content-Length"));
    assertFalse(filtered.containsKey("Connection"));
  }

  @Test
  void responseHeadersDropHopByHopAndPseudoHeaders() {
    final Map<String, List<String>> headers =
        Map.of(
            "Content-Type", List.of("text/event-stream"),
            "Connection", List.of("keep-alive"),
            "Transfer-Encoding", List.of("chunked"),
            ":status", List.of("200"),
            "X-Request-Id", List.of("abc"));

    final Map<String, List<String>> filtered = HeaderPolicy.filterResponseHeaders(headers);

    assertEquals(List.of("text/event-stream"), filtered.get("Content-Type"));
    assertEquals(List.of("abc"), filtered.get("X-Request-Id"));
    assertFalse(filtered.containsKey("Connection"));
    assertFalse(filtered.containsKey("Transfer-Encoding"));
    assertFalse(filtered.containsKey(":status"));
  }

  @Test
  void headerChecksAreCaseInsensitive() {
    assertTrue(HeaderPolicy.isRequestHeaderDropped("HOST"));
    assertTrue(HeaderPolicy.isHopByHopResponseHeader("Transfer-Encoding"));
    assertTrue(HeaderPolicy.isHttp2PseudoHeader(":path"));
    assertFalse(HeaderPolicy.isRequestHeaderDropped("Content-Type"));
  }
}
