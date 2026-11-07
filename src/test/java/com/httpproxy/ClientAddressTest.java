package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

/** {@link Client#parseServerAddress(String)} 的地址解析看护。 */
class ClientAddressTest {

  @Test
  void parsesHostAndExplicitPort() {
    final Client.ServerEndpoint endpoint = Client.parseServerAddress("proxy.example:9443");

    assertEquals("proxy.example", endpoint.host());
    assertEquals(9443, endpoint.port());
  }

  @Test
  void defaultsPortWhenAbsent() {
    final Client.ServerEndpoint endpoint = Client.parseServerAddress("proxy.example");

    assertEquals("proxy.example", endpoint.host());
    assertEquals(8443, endpoint.port());
  }

  @Test
  void keepsOriginalSplitSemanticsForIpv6() {
    // 原实现按 ":" split 后长度不为 2，因此整串当作 host，端口回落默认值
    final Client.ServerEndpoint endpoint = Client.parseServerAddress("[::1]:9443");

    assertEquals("[::1]:9443", endpoint.host());
    assertEquals(8443, endpoint.port());
  }
}
