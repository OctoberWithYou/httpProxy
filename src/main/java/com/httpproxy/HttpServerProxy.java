package com.httpproxy;

import com.httpproxy.monitor.Monitor;
import com.sun.net.httpserver.HttpsConfigurator;
import com.sun.net.httpserver.HttpsParameters;
import com.sun.net.httpserver.HttpsServer;
import java.io.FileInputStream;
import java.net.InetSocketAddress;
import java.security.KeyStore;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import javax.net.ssl.SSLContext;
import lombok.extern.slf4j.Slf4j;

/**
 * 服务端 HTTPS 入口。
 *
 * <p>启动顺序固定为：白名单初始化 → 构建 SSLContext → 创建 HttpsServer → 等待首个隧道连接 → 启动收包线程 → 真正开始 accept。
 *
 * <p>注意：{@link Single#waitTcpConnect()} 会阻塞到 Client 连上 TCP 端口为止，这是原有启动时序， 本次重构保持不变。
 */
@Slf4j
public class HttpServerProxy {

  private static final String KEYSTORE_PATH = "keystore.jks";
  private static final String KEYSTORE_PASSWORD = "changeit";

  public static int port = 443;

  private HttpServerProxy() {}

  public static void start() throws Exception {
    CompressionConfig.init();
    Monitor.start("server");
    log.info("Starting HttpServerProxy...");

    // 初始化 IP 白名单（从配置文件读取，支持热加载）
    IpWhitelist.init();

    final SSLContext sslContext = initSSLContext(KEYSTORE_PATH, KEYSTORE_PASSWORD);

    // 线程池名称保持默认，既有日志按 [pool-N-thread-M] 检索
    final ExecutorService threadPool = Executors.newCachedThreadPool();

    final HttpsServer httpsServer = HttpsServer.create(new InetSocketAddress(port), 0);
    httpsServer.setHttpsConfigurator(createHttpsConfigurator(sslContext));

    // 注册处理器：所有路径都交给 ForwardRequestHandler 处理
    final ForwardRequestHandler handler = new ForwardRequestHandler();
    httpsServer.createContext("/", handler);

    httpsServer.setExecutor(threadPool);
    Single.waitTcpConnect();
    handler.startReceive();
    httpsServer.start();

    log.info("HTTPS Proxy started on port {}", port);
  }

  /** HTTPS 参数配置：沿用 JDK 默认的加密套件与协议版本 */
  private static HttpsConfigurator createHttpsConfigurator(final SSLContext sslContext) {
    return new HttpsConfigurator(sslContext) {
      @Override
      public void configure(final HttpsParameters params) {
        try {
          final SSLContext context = getSSLContext();
          final var engine = context.createSSLEngine();
          params.setCipherSuites(engine.getEnabledCipherSuites());
          params.setProtocols(engine.getEnabledProtocols());
          params.setNeedClientAuth(false);
        } catch (Exception e) {
          throw new RuntimeException("Failed to configure HTTPS", e);
        }
      }
    };
  }

  /** 初始化 SSLContext */
  private static SSLContext initSSLContext(final String path, final String password)
      throws Exception {
    final KeyStore keyStore = KeyStore.getInstance("JKS");
    try (var fis = new FileInputStream(path)) {
      keyStore.load(fis, password.toCharArray());
    }
    final var keyManagerFactory = javax.net.ssl.KeyManagerFactory.getInstance("SunX509");
    keyManagerFactory.init(keyStore, password.toCharArray());
    final SSLContext sslContext = SSLContext.getInstance("TLS");
    sslContext.init(keyManagerFactory.getKeyManagers(), null, null);
    return sslContext;
  }
}
