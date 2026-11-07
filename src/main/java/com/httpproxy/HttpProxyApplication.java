package com.httpproxy;

import com.httpproxy.util.SocketProtocol;
import lombok.extern.slf4j.Slf4j;

/**
 * 程序入口。
 *
 * <p>支持两种角色：
 *
 * <ul>
 *   <li>{@code server [httpsPort tcpPort]}：代理服务器，默认端口 443 / 8443；
 *   <li>{@code client proxyIp[:port] [schema host port]}：客户端，默认转发目标由 {@link HttpClientProxy} 决定。
 * </ul>
 *
 * <p>参数校验与越界行为保持原样，不在本次重构范围内调整。
 */
@Slf4j
public class HttpProxyApplication {

  private static final String ROLE_SERVER = "server";
  private static final String ROLE_CLIENT = "client";

  private HttpProxyApplication() {}

  public static void main(final String[] args) throws Exception {
    if (args.length == 0) {
      printUsage();
      return;
    }
    if (ROLE_SERVER.equals(args[0])) {
      startServer(args);
    } else if (ROLE_CLIENT.equals(args[0])) {
      startClient(args);
    }
  }

  /** 打印用法说明 */
  private static void printUsage() {
    log.info(
        "Usage: java -jar http-proxy.jar [server [httpsPort tcpPort [level]]|client proxyIp[:port] [schema host port [level]]]");
    log.info("  server: 启动代理服务器");
    log.info("    httpsPort: HTTPS 代理端口 (默认 443)");
    log.info("    tcpPort: TCP 长连接端口 (默认 8443)");
    log.info("    level: zstd 压缩级别 1-22 (默认 12，越高压缩比越好、CPU 越高)");
    log.info("    IP白名单从 ip-whitelist.txt 读取（热加载，每10秒轮询）");
    log.info("  client: 启动客户端连接");
    log.info("    proxyIp[:port]: 代理服务器地址");
    log.info("    schema host port: 目标服务地址");
    log.info("    level: zstd 压缩级别 1-22 (默认 12，仅影响本端发送方向)");
  }

  /** 服务端：先起隧道监听线程，再启动 HTTPS 入口（入口内部会等待首个隧道连接） */
  private static void startServer(final String[] args) throws Exception {
    if (args.length > 1) {
      HttpServerProxy.port = Integer.parseInt(args[1]);
      Server.port = Integer.parseInt(args[2]);
    }
    if (args.length > 3) {
      applyCompressionLevel(args[3]);
    } else {
      logCompressionLevel();
    }
    log.info("Starting server...");
    // 线程名保持默认，既有日志按 [Thread-N] 检索
    new Thread(
            () -> {
              try {
                Server.start();
              } catch (Exception e) {
                log.error("Server error", e);
              }
            })
        .start();
    HttpServerProxy.start();
    log.info("Server started.");
  }

  /** 客户端：连接代理服务器，并可选指定本地目标服务 */
  private static void startClient(final String[] args) throws Exception {
    log.info("Starting client...");
    if (args.length > 2) {
      HttpClientProxy.schema = args[2];
      HttpClientProxy.targetHost = args[3];
      HttpClientProxy.targetPort = args[4];
    }
    if (args.length > 5) {
      applyCompressionLevel(args[5]);
    } else {
      logCompressionLevel();
    }
    Client.start(args[1]);
  }

  /** 应用 CLI 压缩级别；非法/越界值告警后回退到可接受范围 */
  static void applyCompressionLevel(final String raw) {
    final int level = SocketProtocol.normalizeCompressionLevel(raw);
    SocketProtocol.setCompressionLevel(level);
    if (!raw.trim().equals(String.valueOf(level))) {
      log.warn(
          "无效的压缩级别 '{}'，已回退到 {} (范围 {}-{})",
          raw,
          level,
          SocketProtocol.MIN_COMPRESSION_LEVEL,
          SocketProtocol.MAX_COMPRESSION_LEVEL);
    }
    logCompressionLevel();
  }

  /** 启动时始终打印生效的压缩参数，未显式配置时也能看到默认值 */
  private static void logCompressionLevel() {
    log.info(
        "压缩级别={}, 窗口={}, 范围={}-{}",
        SocketProtocol.compressionLevel(),
        SocketProtocol.windowLabel(),
        SocketProtocol.MIN_COMPRESSION_LEVEL,
        SocketProtocol.MAX_COMPRESSION_LEVEL);
  }
}
