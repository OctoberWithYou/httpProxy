package com.httpproxy;

import com.httpproxy.monitor.Monitor;
import com.httpproxy.pojo.Packet;
import com.httpproxy.protocol.FrameType;
import com.httpproxy.protocol.TunnelHandshake;
import com.httpproxy.util.HttpSerializer;
import com.httpproxy.util.SocketProtocol;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.security.SecureRandom;
import java.security.cert.X509Certificate;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLHandshakeException;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;
import lombok.extern.slf4j.Slf4j;

/**
 * 客户端隧道（使用阻塞式 SSLSocket）。
 *
 * <p>建立一条到代理服务器的 TLS 长连接，收到请求后转给本地目标服务，并把响应按原 sessionId 回传；响应处理放在缓存线程池里并发执行。
 *
 * <p>证书校验：当前实现无条件信任服务端证书（自签名场景），仅保证链路加密，不做服务端身份认证； 这是既有行为，本次重构不改变。
 */
@Slf4j
public class Client {

  /** 心跳间隔（毫秒） */
  private static final int HEARTBEAT_INTERVAL = 30000;

  /** 默认隧道端口 */
  private static final int DEFAULT_SERVER_PORT = 8443;

  private Client() {}

  public static void start(final String serverAddress) throws Exception {
    CompressionConfig.init();
    Monitor.start("client");
    final ServerEndpoint endpoint = parseServerAddress(serverAddress);

    log.info("Starting SSL Client (SSLSocket mode)");

    final SSLContext sslContext = initTrustAllSslContext();
    final var sslSocketFactory = sslContext.getSocketFactory();

    log.info("Connecting to {}:{}...", endpoint.host(), endpoint.port());

    SocketProtocol socketProtocol = null;
    try (var sslSocket =
        (SSLSocket) sslSocketFactory.createSocket(endpoint.host(), endpoint.port())) {
      // 启用 TCP Keep-Alive 与低延迟
      sslSocket.setKeepAlive(true);
      sslSocket.setTcpNoDelay(true);
      log.debug("TCP Keep-Alive enabled");

      // 启动 SSL 握手
      sslSocket.startHandshake();

      log.info("SSL Handshake completed successfully!");

      logSessionInfo(sslSocket);

      final InputStream rawInput = sslSocket.getInputStream();
      final OutputStream rawOutput = sslSocket.getOutputStream();
      TunnelHandshake.write(rawOutput);
      TunnelHandshake.readAndValidate(rawInput);
      log.debug("Tunnel handshake completed");

      final SocketProtocol protocol = new SocketProtocol(rawInput, rawOutput);
      socketProtocol = protocol;

      startHeartbeatThread(protocol, endpoint.host());

      // 线程池名称保持默认，既有日志按 [pool-N-thread-M] 检索
      final ExecutorService service = Executors.newCachedThreadPool();

      while (true) {
        final Packet receive = protocol.receive();
        if (receive == null) {
          continue;
        }
        log.debug("Received request {} from server", receive);
        service.submit(() -> handleServerRequest(protocol, receive));
      }
    } catch (SSLHandshakeException e) {
      log.error("SSL Handshake Failed: {}", e.getMessage());
      log.info("\n可能的原因：");
      log.info("1. 服务器证书未导入信任库");
      log.info("2. 证书已过期或域名不匹配");
      log.info("\n解决方案：");
      log.info("- 确保证书已正确导入 truststore.jks");
      log.info("- 检查证书有效期和 CN/SAN 配置");
      throw e;
    } catch (IOException e) {
      Monitor.error("tunnel.connection");
      log.error("Connection Error: {}", e.getMessage(), e);
      throw e;
    } finally {
      if (socketProtocol != null) {
        try {
          socketProtocol.close();
        } catch (IOException ignored) {
          // 连接已在关闭流程中，忽略清理异常
        }
      }
      log.info("Connection closed.");
    }
  }

  /** 处理来自服务端的单个请求：反序列化 → 请求本地 → 回传响应 */
  private static void handleServerRequest(
      final SocketProtocol socketProtocol, final Packet receive) {
    if (receive.type() != FrameType.REQUEST) {
      log.debug("Ignoring unexpected frame type: {}", receive.type());
      return;
    }
    final var request = HttpSerializer.deserializeRequest(receive.payload());
    HttpClientProxy.requestLocal(
        request,
        httpResponseRecord -> {
          final Packet packet =
              HttpSerializer.toResponsePacket(receive.sessionId(), httpResponseRecord);
          log.debug("Sending response {} to server...", packet);
          try {
            socketProtocol.send(packet);
          } catch (IOException e) {
            log.error("Error sending response to server: {}", e.getMessage());
            throw new RuntimeException(e);
          }
          return null;
        });
  }

  /** 解析 {@code host[:port]}；保持原有 split 语义 */
  static ServerEndpoint parseServerAddress(final String address) {
    final String[] parts = address.split(":");
    if (parts.length == 2) {
      return new ServerEndpoint(parts[0], Integer.parseInt(parts[1]));
    }
    return new ServerEndpoint(address, DEFAULT_SERVER_PORT);
  }

  /** 打印已协商的协议、套件与服务端主体 */
  private static void logSessionInfo(final SSLSocket sslSocket) throws IOException {
    final var sslSession = sslSocket.getSession();
    log.info("Protocol: {}", sslSession.getProtocol());
    log.info("Cipher Suite: {}", sslSession.getCipherSuite());
    log.info("Server Principal: {}", sslSession.getPeerPrincipal());
  }

  /** 启动心跳发送线程 */
  private static void startHeartbeatThread(final SocketProtocol protocol, final String serverHost) {
    final Thread heartbeatThread =
        new Thread(
            () -> {
              try {
                while (true) {
                  Thread.sleep(HEARTBEAT_INTERVAL);
                  protocol.sendHeartbeat();
                  log.info("Heartbeat sent to {}", serverHost);
                }
              } catch (InterruptedException e) {
                log.info("Heartbeat thread interrupted for {}", serverHost);
                Thread.currentThread().interrupt();
              } catch (IOException e) {
                log.warn("Heartbeat failed for {}: {}", serverHost, e.getMessage());
                Monitor.error("tunnel.heartbeat");
              }
            },
            "heartbeat-" + serverHost);
    heartbeatThread.setDaemon(true);
    heartbeatThread.start();
  }

  /**
   * 初始化无条件信任的 SSLContext。
   *
   * <p>原实现保留了 truststore 分支但恒为关闭状态；这里直接固化既有行为：信任任意服务端证书。
   */
  private static SSLContext initTrustAllSslContext() throws Exception {
    final TrustManager[] trustManagers =
        new TrustManager[] {
          new X509TrustManager() {
            @Override
            public void checkClientTrusted(final X509Certificate[] chain, final String authType) {}

            @Override
            public void checkServerTrusted(final X509Certificate[] chain, final String authType) {
              // 什么都不做，即表示信任任何证书
            }

            @Override
            public X509Certificate[] getAcceptedIssuers() {
              return new X509Certificate[0];
            }
          }
        };
    final SSLContext sslContext = SSLContext.getInstance("TLS");
    sslContext.init(null, trustManagers, new SecureRandom());
    return sslContext;
  }

  /** 服务器地址 */
  record ServerEndpoint(String host, int port) {}
}
