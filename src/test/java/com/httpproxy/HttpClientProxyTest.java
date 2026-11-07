package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** {@link HttpClientProxy} 的 SSE 判定与目标地址拼接看护。 */
class HttpClientProxyTest {

  @Test
  void detectsSseContentTypeCaseInsensitively() {
    assertTrue(HttpClientProxy.isSseResponse(Map.of("Content-Type", List.of("text/event-stream"))));
    assertTrue(
        HttpClientProxy.isSseResponse(
            Map.of("content-type", List.of("text/event-stream; charset=utf-8"))));
    assertTrue(
        HttpClientProxy.isSseResponse(
            Map.of("Content-Type", List.of("application/json", "text/event-stream"))));
  }

  @Test
  void rejectsNonSseResponses() {
    assertFalse(HttpClientProxy.isSseResponse(Map.of("Content-Type", List.of("application/json"))));
    assertFalse(HttpClientProxy.isSseResponse(Map.of()));
  }

  @Test
  void buildsTargetUrlFromStaticConfig() {
    final String originalSchema = HttpClientProxy.schema;
    final String originalHost = HttpClientProxy.targetHost;
    final String originalPort = HttpClientProxy.targetPort;
    try {
      HttpClientProxy.schema = "https";
      HttpClientProxy.targetHost = "ai-green.yasdb.com";
      HttpClientProxy.targetPort = "443";

      assertEquals(
          "https://ai-green.yasdb.com:443/apps/anthropic/v1/messages?beta=1",
          HttpClientProxy.buildTargetUrl("/apps/anthropic/v1/messages?beta=1"));
    } finally {
      HttpClientProxy.schema = originalSchema;
      HttpClientProxy.targetHost = originalHost;
      HttpClientProxy.targetPort = originalPort;
    }
  }
}
