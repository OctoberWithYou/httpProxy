package com.httpproxy;

import com.httpproxy.monitor.Monitor;
import com.httpproxy.protocol.TunnelHandshake;
import com.httpproxy.util.SocketProtocol;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.security.KeyStore;
import java.util.concurrent.Executors;
import javax.net.ssl.KeyManagerFactory;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLServerSocket;
import javax.net.ssl.SSLSocket;
import lombok.extern.slf4j.Slf4j;

/**
 * 服务端隧道监听器（默认 8443）。
 *
 * <p>接受 Client 的 TLS 长连接，保存协议对象并启动心跳；首个连接还会唤醒 {@link HttpServerProxy} 的启动流程。
 *
 * <p>自签名证书使用说明：
 *
 * <ol>
 *   <li>生成证书：{@code keytool -genkeypair -alias httpProxyCert -keyalg RSA -keysize 2048 -validity
 *       365 -keystore keystore.jks -storepass changeit -keypass changeit -dname "CN=localhost,
 *       OU=Development, O=HttpProxy, L=City, ST=State, C=CN"}
 *   <li>客户端信任证书：先 {@code keytool -exportcert} 导出，再 {@code keytool -importcert} 导入 信任库；生产环境建议使用 CA
 *       签发的正式证书。
 * </ol>
 */
@Slf4j
public class Server {

  private static final String KEYSTORE_PATH = "keystore.jks";
  private static final String KEYSTORE_PASSWORD = "changeit";

  /** 心跳间隔（毫秒） */
  private static final int HEARTBEAT_INTERVAL = 30000;

  /** 握手超时（毫秒）：只建连不发握手的客户端会被及时断开 */
  private static final int HANDSHAKE_TIMEOUT_MILLIS = 10000;

  /** 当前隧道协议对象；由首个连接写入，HTTPS 入口在同步点之后读取 */
  private static volatile SocketProtocol socketProtocols;

  public static int port = 8443;

  private Server() {}

  public static void start() throws Exception {
    CompressionConfig.init();
    final SSLContext sslContext = initSSLContext(KEYSTORE_PATH, KEYSTORE_PASSWORD);
    final var sslServerSocketFactory = sslContext.getServerSocketFactory();

    // 线程池名称保持默认，既有日志按 [pool-N-thread-M] 检索
    final var socketThreadPool = Executors.newSingleThreadExecutor();
    try (var sslServerSocket = (SSLServerSocket) sslServerSocketFactory.createServerSocket()) {
      sslServerSocket.bind(new InetSocketAddress(port));
      sslServerSocket.setEnabledProtocols(new String[] {"TLSv1.2", "TLSv1.3"});

      log.info("SSL Server started on port {}", port);

      while (true) {
        final Socket clientSocket = sslServerSocket.accept();
        // 启用 TCP Keep-Alive 与低延迟
        clientSocket.setKeepAlive(true);
        clientSocket.setTcpNoDelay(true);
        log.debug("TCP Keep-Alive enabled for client");

        socketThreadPool.submit(() -> handleClient(clientSocket));
      }
    } catch (Throwable e) {
      Monitor.error("server.fatal");
      log.error("Server Error {}", e.getMessage(), e);
      throw e;
    } finally {
      socketThreadPool.shutdown();
    }
  }

  /** 处理单个隧道连接：输出会话信息、登记协议对象、启动心跳并唤醒启动流程 */
  private static void handleClient(final Socket clientSocket) {
    SocketProtocol tunnel = null;
    try (clientSocket) {
      // 握手阶段必须有读超时，避免空连接长期占用连接线程
      clientSocket.setSoTimeout(HANDSHAKE_TIMEOUT_MILLIS);
      final var sslSession = ((SSLSocket) clientSocket).getSession();
      final String clientIp = clientSocket.getInetAddress().toString();
      final String protocol = sslSession.getProtocol();
      final String cipherSuite = sslSession.getCipherSuite();

      log.info(
          "Client connected from {} | Protocol: {} | Cipher: {}", clientIp, protocol, cipherSuite);

      final InputStream rawInput = clientSocket.getInputStream();
      final OutputStream rawOutput = clientSocket.getOutputStream();
      TunnelHandshake.readAndValidate(rawInput);
      TunnelHandshake.write(rawOutput);
      // 握手完成后进入长连接阶段，取消读超时
      clientSocket.setSoTimeout(0);
      log.debug("Tunnel handshake completed from {}", clientIp);

      tunnel = new SocketProtocol(rawInput, rawOutput);
      socketProtocols = tunnel;

      startHeartbeatThread(tunnel, clientIp);

      Single.notifyHttpProxyStart();
    } catch (IOException e) {
      Monitor.error("tunnel.client");
      log.warn("Client Error {}", e.getMessage(), e);
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
      throw new RuntimeException(e);
    } finally {
      if (tunnel != null) {
        try {
          tunnel.close();
        } catch (IOException ignored) {
          // 连接已在关闭流程中，忽略清理异常
        }
      }
      log.info("Client disconnected");
    }
  }

  /** 启动心跳发送线程 */
  private static void startHeartbeatThread(final SocketProtocol protocol, final String clientIp) {
    final Thread heartbeatThread =
        new Thread(
            () -> {
              try {
                while (true) {
                  Thread.sleep(HEARTBEAT_INTERVAL);
                  protocol.sendHeartbeat();
                  log.info("Heartbeat sent to {}", clientIp);
                }
              } catch (InterruptedException e) {
                log.info("Heartbeat thread interrupted for {}", clientIp);
                Thread.currentThread().interrupt();
              } catch (IOException e) {
                log.warn("Heartbeat failed for {}: {}", clientIp, e.getMessage());
                Monitor.error("tunnel.heartbeat");
              }
            },
            "heartbeat-" + clientIp);
    heartbeatThread.setDaemon(true);
    heartbeatThread.start();
  }

  /** 初始化 SSL 上下文 */
  private static SSLContext initSSLContext(final String keystorePath, final String password)
      throws Exception {
    final KeyStore keyStore = KeyStore.getInstance("JKS");
    try (var keystoreFile = new FileInputStream(keystorePath)) {
      keyStore.load(keystoreFile, password.toCharArray());
    }

    final KeyManagerFactory keyManagerFactory =
        KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
    keyManagerFactory.init(keyStore, password.toCharArray());

    final SSLContext sslContext = SSLContext.getInstance("TLS");
    sslContext.init(keyManagerFactory.getKeyManagers(), null, null);
    return sslContext;
  }

  public static SocketProtocol getSocketProtocols() {
    return socketProtocols;
  }
}
