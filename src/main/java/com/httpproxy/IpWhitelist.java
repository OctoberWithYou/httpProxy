package com.httpproxy;

import java.io.IOException;
import java.net.InetAddress;
import java.net.UnknownHostException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.Set;
import lombok.Getter;
import lombok.extern.slf4j.Slf4j;

/**
 * IP 白名单管理。
 *
 * <p>配置文件每行一个条目，支持单个 IP 与 CIDR（如 {@code 192.168.1.1}、{@code 10.0.0.0/24}）， 也支持逗号分隔与 {@code #}
 * 注释；文件为空或不存在时白名单关闭（放行全部）。
 *
 * <p>热加载：守护线程每 10 秒轮询一次，内容未变化时不做任何替换。
 */
@Slf4j
public class IpWhitelist {

  /** 配置文件路径 */
  private static final String CONFIG_FILE = "ip-whitelist.txt";

  /** 配置文件路径常量形式，避免轮询时重复解析字符串 */
  private static final Path CONFIG_PATH = Path.of(CONFIG_FILE);

  /** 轮询间隔（毫秒） */
  private static final int POLL_INTERVAL = 10000;

  /** 允许的 IP 列表 */
  private static volatile Set<String> allowedIpSet = new HashSet<>();

  /** 允许的 CIDR 网段列表 */
  private static volatile Set<CidrBlock> allowedCidrSet = new HashSet<>();

  /** 是否启用白名单 */
  @Getter private static volatile boolean enabled = false;

  /** 上次配置内容（用于检测变化） */
  private static String lastConfigContent = null;

  private IpWhitelist() {}

  /** 初始化 IP 白名单并启动热加载线程 */
  public static void init() {
    loadFromFile();
    startHotReloadThread();
  }

  /** 启动热加载线程 */
  private static void startHotReloadThread() {
    final Thread reloadThread =
        new Thread(
            () -> {
              while (true) {
                try {
                  Thread.sleep(POLL_INTERVAL);
                  loadFromFile();
                } catch (InterruptedException e) {
                  log.info("Hot reload thread interrupted");
                  break;
                }
              }
            },
            "ip-whitelist-reload");
    reloadThread.setDaemon(true);
    reloadThread.start();
    log.info("IP whitelist hot reload thread started (interval: {}ms)", POLL_INTERVAL);
  }

  /** 从配置文件加载；文件不存在时保留当前规则 */
  private static void loadFromFile() {
    if (!Files.exists(CONFIG_PATH)) {
      if (enabled) {
        log.debug("Config file not found: {}, keeping current whitelist", CONFIG_FILE);
      }
      return;
    }

    try {
      final String content = Files.readString(CONFIG_PATH).trim();
      if (content.equals(lastConfigContent)) {
        // 配置未变化，跳过
        return;
      }

      lastConfigContent = content;
      log.info("Loading IP whitelist from file: {}", CONFIG_FILE);
      loadFromString(content);
    } catch (IOException e) {
      log.warn("Failed to read config file: {}", e.getMessage());
    }
  }

  /** 从字符串加载配置（供测试使用） */
  public static void loadFromString(final String ips) {
    if (ips == null || ips.isBlank()) {
      enabled = false;
      log.info("IP whitelist disabled");
      return;
    }

    final String[] lines = ips.split("[,\n]");
    final WhitelistRules rules = parseRules(lines);

    allowedIpSet = rules.ips();
    allowedCidrSet = rules.cidrBlocks();
    enabled = !rules.ips().isEmpty() || !rules.cidrBlocks().isEmpty();
    if (enabled) {
      log.info(
          "IP whitelist updated: {} IPs, {} CIDR blocks",
          allowedIpSet.size(),
          allowedCidrSet.size());
    } else {
      log.info("IP whitelist disabled (no valid IPs configured)");
    }
  }

  /** 解析配置行，空行与注释行直接跳过 */
  private static WhitelistRules parseRules(final String[] lines) {
    // 保持默认容量：HashSet 迭代顺序会影响 getAllowedIps() 的输出
    final Set<String> ips = new HashSet<>();
    final Set<CidrBlock> cidrBlocks = new HashSet<>();

    for (final String raw : lines) {
      final String item = raw.trim();
      if (item.isEmpty() || item.startsWith("#")) {
        continue;
      }
      if (item.contains("/")) {
        cidrBlocks.add(new CidrBlock(item));
        log.info("Added CIDR block: {}", item);
      } else {
        ips.add(item);
        log.info("Added IP: {}", item);
      }
    }
    return new WhitelistRules(ips, cidrBlocks);
  }

  /**
   * 检查 IP 是否在白名单中。
   *
   * @param clientIp 客户端地址原文，兼容 {@code /1.2.3.4:5678}、{@code 1.2.3.4/1.2.3.4:5678}、 {@code
   *     [::1]:8080} 等格式
   * @return 白名单未启用或命中时返回 true
   */
  public static boolean isAllowed(final String clientIp) {
    if (!enabled) {
      return true;
    }

    final String ip = extractIp(clientIp);

    if (allowedIpSet.contains(ip)) {
      return true;
    }
    return matchesCidr(clientIp, ip);
  }

  /** 从地址原文中剥离主机名前缀与端口，得到纯 IP */
  private static String extractIp(final String clientIp) {
    String ip = clientIp;

    // 形如 hostname/ip:port 时取最后一个 / 之后的部分
    if (ip.contains("/")) {
      ip = ip.substring(ip.lastIndexOf("/") + 1);
    }

    // 去除端口（IPv6 形如 [::1]:8080）
    if (ip.startsWith("[") && ip.contains("]:")) {
      ip = ip.substring(1, ip.indexOf("]:"));
    } else if (!ip.startsWith("[") && ip.matches("^[\\d.]+:\\d+$")) {
      // 去除端口（IPv4 形如 1.2.3.4:8080）
      ip = ip.substring(0, ip.lastIndexOf(":"));
    }

    return ip.trim();
  }

  /** 逐个 CIDR 网段匹配；非法地址按原逻辑告警并拒绝 */
  private static boolean matchesCidr(final String clientIp, final String ip) {
    try {
      final InetAddress addr = InetAddress.getByName(ip);
      for (final CidrBlock cidr : allowedCidrSet) {
        if (cidr.contains(addr)) {
          return true;
        }
      }
    } catch (UnknownHostException e) {
      log.warn("Invalid client IP format: {} -> {}", clientIp, ip);
      return false;
    }
    return false;
  }

  /** 获取白名单配置摘要 */
  public static String getAllowedIps() {
    final StringBuilder sb = new StringBuilder();
    sb.append(allowedIpSet);
    if (!allowedCidrSet.isEmpty()) {
      sb.append(", CIDR: ");
      for (final CidrBlock cidr : allowedCidrSet) {
        sb.append(cidr).append(" ");
      }
    }
    return sb.toString();
  }

  /** 一次解析得到的规则集合 */
  private record WhitelistRules(Set<String> ips, Set<CidrBlock> cidrBlocks) {}

  /** CIDR 网段（仅用于前缀匹配） */
  private static final class CidrBlock {
    private final byte[] network;
    private final byte[] mask;
    private final String cidr;

    CidrBlock(final String cidr) {
      this.cidr = cidr;
      final String[] parts = cidr.split("/");
      try {
        final InetAddress addr = InetAddress.getByName(parts[0]);
        this.network = addr.getAddress();
        final int prefixLen = Integer.parseInt(parts[1]);
        this.mask = createMask(network.length, prefixLen);
      } catch (Exception e) {
        throw new IllegalArgumentException("Invalid CIDR: " + cidr);
      }
    }

    /** 按前缀长度生成地址掩码 */
    private static byte[] createMask(final int addrLen, final int prefixLen) {
      final byte[] mask = new byte[addrLen];
      final int fullBytes = prefixLen / 8;
      final int partialBits = prefixLen % 8;

      for (int i = 0; i < fullBytes; i++) {
        mask[i] = (byte) 0xFF;
      }
      if (partialBits > 0 && fullBytes < addrLen) {
        mask[fullBytes] = (byte) (0xFF << (8 - partialBits));
      }
      return mask;
    }

    boolean contains(final InetAddress addr) {
      final byte[] bytes = addr.getAddress();
      if (bytes.length != network.length) {
        return false;
      }
      for (int i = 0; i < bytes.length; i++) {
        if ((bytes[i] & mask[i]) != (network[i] & mask[i])) {
          return false;
        }
      }
      return true;
    }

    @Override
    public String toString() {
      return cidr;
    }
  }
}
