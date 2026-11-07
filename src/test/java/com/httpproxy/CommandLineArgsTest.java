package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Test;

/** 命令行端口解析看护。 */
class CommandLineArgsTest {

  @Test
  void parsesValidPorts() {
    assertEquals(8444, HttpProxyApplication.parsePort("8444", 443));
    assertEquals(65535, HttpProxyApplication.parsePort("65535", 8443));
  }

  @Test
  void fallsBackForInvalidPorts() {
    assertEquals(443, HttpProxyApplication.parsePort("abc", 443));
    assertEquals(443, HttpProxyApplication.parsePort("0", 443));
    assertEquals(443, HttpProxyApplication.parsePort("65536", 443));
  }
}
