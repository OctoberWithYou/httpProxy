package com.httpproxy;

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
    CompressionConfig.init();
    if (ROLE_SERVER.equals(args[0])) {
      startServer(args);
    } else if (ROLE_CLIENT.equals(args[0])) {
      startClient(args);
    } else {
      log.error("未知角色: {}", args[0]);
      printUsage();
    }
  }

  /** 打印用法说明 */
  private static void printUsage() {
    log.info(
        "Usage: java -jar http-proxy.jar [server [httpsPort tcpPort]|client proxyIp[:port] [schema host port]]");
    log.info("  server: 启动代理服务器");
    log.info("    httpsPort: HTTPS 代理端口 (默认 443)");
    log.info("    tcpPort: TCP 长连接端口 (默认 8443)");
    log.info("    IP白名单从 ip-whitelist.txt 读取（热加载，每10秒轮询）");
    log.info("    压缩级别从 compression-level.txt 读取（热加载，每10秒轮询）");
    log.info("  client: 启动客户端连接");
    log.info("    proxyIp[:port]: 代理服务器地址");
    log.info("    schema host port: 目标服务地址");
  }

  /** 服务端：先起隧道监听线程，再启动 HTTPS 入口（入口内部会等待首个隧道连接） */
  private static void startServer(final String[] args) throws Exception {
    if (args.length >= 2) {
      HttpServerProxy.port = parsePort(args[1], HttpServerProxy.port);
    }
    if (args.length >= 3) {
      Server.port = parsePort(args[2], Server.port);
    }
    if (args.length > 3) {
      log.warn("忽略多余参数，server 用法: server [httpsPort tcpPort]");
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
    if (args.length == 2) {
      Client.start(args[1]);
      return;
    }
    if (args.length == 5) {
      HttpClientProxy.schema = args[2];
      HttpClientProxy.targetHost = args[3];
      HttpClientProxy.targetPort = args[4];
      Client.start(args[1]);
      return;
    }
    log.error("client 参数不完整，需要: client proxyIp[:port] [schema host port]");
    printUsage();
  }

  /** 解析端口；非法值告警并回退默认端口 */
  static int parsePort(final String raw, final int fallback) {
    try {
      final int port = Integer.parseInt(raw);
      if (port > 0 && port <= 65535) {
        return port;
      }
    } catch (NumberFormatException ignored) {
      // 落到下面的告警
    }
    log.warn("无效端口 '{}'，使用默认 {}", raw, fallback);
    return fallback;
  }
}
