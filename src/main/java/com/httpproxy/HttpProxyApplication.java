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
    if (args.length > 1) {
      HttpServerProxy.port = Integer.parseInt(args[1]);
      Server.port = Integer.parseInt(args[2]);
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
    Client.start(args[1]);
  }
}
