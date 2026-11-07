package com.httpproxy;

import static org.junit.jupiter.api.Assertions.*;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class IpWhitelistTest {

  @AfterEach
  void resetWhitelist() {
    // 白名单是静态状态，避免污染其他测试（尤其是热加载/监控测试）
    IpWhitelist.loadFromString("");
  }

  @Test
  void testDisabled() {
    IpWhitelist.loadFromString("");
    assertFalse(IpWhitelist.isEnabled());
    assertTrue(IpWhitelist.isAllowed("121.15.186.83:53414"));
    assertTrue(IpWhitelist.isAllowed("any-ip"));
  }

  @Test
  void testSingleIp() {
    IpWhitelist.loadFromString("192.168.1.100");
    assertTrue(IpWhitelist.isEnabled());

    // 匹配
    assertTrue(IpWhitelist.isAllowed("/192.168.1.100:8080"));
    assertTrue(IpWhitelist.isAllowed("192.168.1.100/192.168.1.100:8080"));
    assertTrue(IpWhitelist.isAllowed("192.168.1.100"));

    // 不匹配
    assertFalse(IpWhitelist.isAllowed("/192.168.1.101:8080"));
    assertFalse(IpWhitelist.isAllowed("192.168.1.101/192.168.1.101:8080"));
    assertFalse(IpWhitelist.isAllowed("192.168.1.101"));
  }

  @Test
  void testMultipleIps() {
    IpWhitelist.loadFromString("192.168.1.100,10.0.0.50");
    assertTrue(IpWhitelist.isEnabled());

    // 匹配
    assertTrue(IpWhitelist.isAllowed("/192.168.1.100:8080"));
    assertTrue(IpWhitelist.isAllowed("/10.0.0.50:1234"));

    // 不匹配
    assertFalse(IpWhitelist.isAllowed("/192.168.1.101:8080"));
    assertFalse(IpWhitelist.isAllowed("/10.0.0.51:1234"));
  }

  @Test
  void testCidr() {
    IpWhitelist.loadFromString("192.168.1.0/24");
    assertTrue(IpWhitelist.isEnabled());

    // 在网段内
    assertTrue(IpWhitelist.isAllowed("/192.168.1.1:8080"));
    assertTrue(IpWhitelist.isAllowed("/192.168.1.100:8080"));
    assertTrue(IpWhitelist.isAllowed("/192.168.1.255:8080"));

    // 不在网段内
    assertFalse(IpWhitelist.isAllowed("/192.168.2.1:8080"));
    assertFalse(IpWhitelist.isAllowed("/10.0.0.1:8080"));
  }

  @Test
  void testIpAndCidr() {
    IpWhitelist.loadFromString("192.168.1.100,10.0.0.0/8");
    assertTrue(IpWhitelist.isEnabled());

    // 单个 IP 匹配
    assertTrue(IpWhitelist.isAllowed("/192.168.1.100:8080"));

    // CIDR 网段匹配
    assertTrue(IpWhitelist.isAllowed("/10.0.0.1:8080"));
    assertTrue(IpWhitelist.isAllowed("/10.255.255.255:8080"));

    // 不匹配
    assertFalse(IpWhitelist.isAllowed("/192.168.1.101:8080"));
    assertFalse(IpWhitelist.isAllowed("/11.0.0.1:8080"));
  }

  @Test
  void testActualFormat() {
    IpWhitelist.loadFromString("121.15.186.83");
    assertTrue(IpWhitelist.isEnabled());

    // 实际 exchange.getRemoteAddress().toString() 格式
    assertTrue(IpWhitelist.isAllowed("121.15.186.83/121.15.186.83:53414"));
    assertTrue(IpWhitelist.isAllowed("/121.15.186.83:53414"));

    // 不匹配
    assertFalse(IpWhitelist.isAllowed("121.15.186.84/121.15.186.84:53414"));
  }

  @Test
  void testIpv6() {
    IpWhitelist.loadFromString("::1");
    assertTrue(IpWhitelist.isEnabled());

    // IPv6 localhost
    assertTrue(IpWhitelist.isAllowed("/[::1]:8080"));
    assertTrue(IpWhitelist.isAllowed("::1"));
  }

  @Test
  void testCommentLines() {
    IpWhitelist.loadFromString("# 这是注释\n192.168.1.100\n# 另一个注释\n10.0.0.1");
    assertTrue(IpWhitelist.isEnabled());

    // 匹配
    assertTrue(IpWhitelist.isAllowed("/192.168.1.100:8080"));
    assertTrue(IpWhitelist.isAllowed("/10.0.0.1:8080"));

    // 不匹配
    assertFalse(IpWhitelist.isAllowed("/192.168.1.101:8080"));
  }

  @Test
  void testBlankConfigDisablesWhitelist() {
    IpWhitelist.loadFromString("192.168.1.100");
    assertTrue(IpWhitelist.isEnabled());

    IpWhitelist.loadFromString("");

    assertFalse(IpWhitelist.isEnabled());
    assertTrue(IpWhitelist.isAllowed("8.8.8.8:1234"));
  }

  @Test
  void testSummaryContainsConfiguredRules() {
    IpWhitelist.loadFromString("10.0.0.1\n10.0.0.0/8");

    final String summary = IpWhitelist.getAllowedIps();

    assertTrue(summary.contains("10.0.0.1"));
    assertTrue(summary.contains("10.0.0.0/8"));
  }

  @Test
  void invalidCidrKeepsPreviousRulesAndDoesNotThrow() {
    IpWhitelist.loadFromString("10.0.0.1");
    assertTrue(IpWhitelist.isEnabled());

    // 非法 CIDR 不应抛出（抛出会杀死热加载线程），且应保留旧规则
    assertDoesNotThrow(() -> IpWhitelist.loadFromString("10.0.0.0/99"));
    assertDoesNotThrow(() -> IpWhitelist.loadFromString("10.0.0.0/abc"));
    assertDoesNotThrow(() -> IpWhitelist.loadFromString("10.0.0.0/8/9"));

    assertTrue(IpWhitelist.isEnabled());
    assertTrue(IpWhitelist.isAllowed("10.0.0.1"));
    assertFalse(IpWhitelist.isAllowed("10.0.0.2"));
  }

  @Test
  void invalidCidrInNewConfigDoesNotReplaceValidRules() {
    IpWhitelist.loadFromString("192.168.1.0/24");

    assertDoesNotThrow(() -> IpWhitelist.loadFromString("192.168.1.0/24,10.0.0.0/8/9"));

    assertTrue(IpWhitelist.isAllowed("192.168.1.10"));
    assertFalse(IpWhitelist.isAllowed("8.8.8.8"));
  }

  @Test
  void createsDefaultConfigWhenMissing(@TempDir final Path directory) throws IOException {
    final Path file = directory.resolve("ip-whitelist.txt");

    assertTrue(IpWhitelist.createDefaultIfMissing(file));
    assertTrue(Files.readString(file).contains("IP 白名单"));
    assertFalse(IpWhitelist.createDefaultIfMissing(file));
  }
}
