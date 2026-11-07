package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;

import com.sun.net.httpserver.HttpServer;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.SecureRandom;
import java.security.cert.X509Certificate;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.TimeUnit;
import java.util.stream.Collectors;
import javax.net.ssl.SSLContext;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;
import org.junit.jupiter.api.Assumptions;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.Timeout;

/**
 * 端到端一致性测试：真实起 Server/Client 两个进程 + 本地假目标，验证普通请求与 SSE 经过「HTTPS 入口 → v2 隧道（二进制 + zstd）→
 * 本地目标」后，下游收到的状态、头、字节与目标 完全一致。
 *
 * <p>测试会在临时目录用 keytool 生成自签名证书；keytool 不可用时跳过。
 */
class TunnelEndToEndTest {

  private static final String KEYSTORE_PASSWORD = "changeit";

  @Test
  @Timeout(90)
  void proxyPreservesHttpAndSseBytes() throws Exception {
    final Path tempDir = Files.createTempDirectory("http-proxy-e2e");
    HttpServer target = null;
    ExecutorService targetExecutor = null;
    Process server = null;
    Process client = null;
    try {
      createKeystore(tempDir);

      targetExecutor = Executors.newCachedThreadPool();
      target = startTarget(targetExecutor);
      final int targetPort = target.getAddress().getPort();
      final int httpsPort = freePort();
      final int tcpPort = freePort();
      final String classpath = absoluteClasspath();
      final String java = javaExecutable();

      final Path serverLog = tempDir.resolve("server.log");
      server =
          launch(
              java,
              classpath,
              tempDir,
              serverLog,
              "server",
              String.valueOf(httpsPort),
              String.valueOf(tcpPort));
      awaitLog(serverLog, "SSL Server started on port", server);

      final Path clientLog = tempDir.resolve("client.log");
      client =
          launch(
              java,
              classpath,
              tempDir,
              clientLog,
              "client",
              "127.0.0.1:" + tcpPort,
              "http",
              "127.0.0.1",
              String.valueOf(targetPort));
      awaitLog(clientLog, "SSL Handshake completed successfully", client);

      final HttpClient http = trustAllClient();
      final URI base = URI.create("https://127.0.0.1:" + httpsPort);
      awaitReady(http, base.resolve("/echo"));

      // 普通请求：目标把 method/URI/X-Test 回显，验证请求经过隧道后仍保持语义
      final HttpResponse<String> normal =
          http.send(
              HttpRequest.newBuilder(base.resolve("/echo?x=1"))
                  .header("X-Test", "value")
                  .timeout(Duration.ofSeconds(10))
                  .GET()
                  .build(),
              HttpResponse.BodyHandlers.ofString());
      assertEquals(200, normal.statusCode());
      assertEquals("GET /echo?x=1 X-Test=value body=", normal.body());
      assertEquals("yes", normal.headers().firstValue("X-Target").orElse(null));

      // SSE：事件字节与顺序必须和假目标写出的一致
      final HttpResponse<InputStream> sse =
          http.send(
              HttpRequest.newBuilder(base.resolve("/sse"))
                  .timeout(Duration.ofSeconds(10))
                  .GET()
                  .build(),
              HttpResponse.BodyHandlers.ofInputStream());
      assertEquals(200, sse.statusCode());
      assertEquals("text/event-stream", sse.headers().firstValue("Content-Type").orElse(null));
      final byte[] actual;
      try (InputStream body = sse.body()) {
        actual = body.readAllBytes();
      }
      assertArrayEquals(expectedSseBytes(), actual);
    } finally {
      destroy(client);
      destroy(server);
      if (target != null) {
        target.stop(0);
      }
      if (targetExecutor != null) {
        targetExecutor.shutdownNow();
      }
      deleteRecursively(tempDir);
    }
  }

  private static HttpServer startTarget(final ExecutorService executor) throws IOException {
    final HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", 0), 0);
    server.createContext(
        "/echo",
        exchange -> {
          final String body =
              exchange.getRequestMethod()
                  + " "
                  + exchange.getRequestURI()
                  + " X-Test="
                  + exchange.getRequestHeaders().getFirst("X-Test")
                  + " body="
                  + new String(exchange.getRequestBody().readAllBytes(), StandardCharsets.UTF_8);
          final byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
          exchange.getResponseHeaders().set("Content-Type", "text/plain");
          exchange.getResponseHeaders().set("X-Target", "yes");
          exchange.sendResponseHeaders(200, bytes.length);
          try (OutputStream out = exchange.getResponseBody()) {
            out.write(bytes);
          }
        });
    server.createContext(
        "/sse",
        exchange -> {
          exchange.getResponseHeaders().set("Content-Type", "text/event-stream");
          exchange.getResponseHeaders().set("Cache-Control", "no-cache");
          exchange.sendResponseHeaders(200, 0);
          try (OutputStream out = exchange.getResponseBody()) {
            out.write(expectedSseBytes());
            out.flush();
          }
        });
    server.setExecutor(executor);
    server.start();
    return server;
  }

  private static byte[] expectedSseBytes() {
    return ("event: message\ndata: {\"i\":0}\n\n"
            + "event: message\ndata: {\"i\":1}\n\n"
            + "event: message\ndata: {\"i\":2}\n\n")
        .getBytes(StandardCharsets.UTF_8);
  }

  private static Process launch(
      final String java,
      final String classpath,
      final Path workingDir,
      final Path logFile,
      final String... args)
      throws IOException {
    final List<String> command = new ArrayList<>();
    command.add(java);
    // 两个子进程共用临时目录，关闭监控避免 metrics.log/metrics.db 互相争用
    command.add("-Dhttpproxy.metrics.enabled=false");
    command.add("-cp");
    command.add(classpath);
    command.add("com.httpproxy.HttpProxyApplication");
    command.addAll(Arrays.asList(args));
    return new ProcessBuilder(command)
        .directory(workingDir.toFile())
        .redirectErrorStream(true)
        .redirectOutput(logFile.toFile())
        .start();
  }

  private static void createKeystore(final Path dir) throws Exception {
    final Path keytool =
        Path.of(System.getProperty("java.home"), "bin", isWindows() ? "keytool.exe" : "keytool");
    final Process process =
        new ProcessBuilder(
                keytool.toString(),
                "-genkeypair",
                "-alias",
                "httpProxyCert",
                "-keyalg",
                "RSA",
                "-keysize",
                "2048",
                "-validity",
                "365",
                "-keystore",
                "keystore.jks",
                "-storepass",
                KEYSTORE_PASSWORD,
                "-keypass",
                KEYSTORE_PASSWORD,
                "-dname",
                "CN=localhost, OU=Development, O=HttpProxy, L=City, ST=State, C=CN",
                "-ext",
                "SAN=dns:localhost,ip:127.0.0.1",
                "-noprompt")
            .directory(dir.toFile())
            .redirectErrorStream(true)
            .redirectOutput(dir.resolve("keytool.log").toFile())
            .start();
    final boolean finished = process.waitFor(30, TimeUnit.SECONDS);
    if (!finished) {
      // 超时后必须销毁进程，避免 keytool 残留卡住临时目录清理
      process.destroyForcibly();
      process.waitFor(5, TimeUnit.SECONDS);
    }
    Assumptions.assumeTrue(
        finished && process.exitValue() == 0, "keytool unavailable; skipping E2E test");
  }

  private static HttpClient trustAllClient() throws Exception {
    final TrustManager[] trustManagers =
        new TrustManager[] {
          new X509TrustManager() {
            @Override
            public void checkClientTrusted(final X509Certificate[] chain, final String authType) {}

            @Override
            public void checkServerTrusted(final X509Certificate[] chain, final String authType) {}

            @Override
            public X509Certificate[] getAcceptedIssuers() {
              return new X509Certificate[0];
            }
          }
        };
    final SSLContext sslContext = SSLContext.getInstance("TLS");
    sslContext.init(null, trustManagers, new SecureRandom());
    return HttpClient.newBuilder().sslContext(sslContext).build();
  }

  private static void awaitReady(final HttpClient http, final URI uri) throws Exception {
    final long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30);
    Throwable last = null;
    while (System.nanoTime() < deadline) {
      try {
        final HttpResponse<String> response =
            http.send(
                HttpRequest.newBuilder(uri).timeout(Duration.ofSeconds(2)).GET().build(),
                HttpResponse.BodyHandlers.ofString());
        if (response.statusCode() == 200) {
          return;
        }
      } catch (Exception e) {
        last = e;
      }
      Thread.sleep(200);
    }
    throw new AssertionError("proxy did not become ready", last);
  }

  private static void awaitLog(final Path logFile, final String needle, final Process process)
      throws Exception {
    final long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(30);
    while (System.nanoTime() < deadline) {
      if (!process.isAlive()) {
        throw new AssertionError(
            "process exited before '" + needle + "'; log:\n" + readLog(logFile));
      }
      if (Files.exists(logFile)) {
        try {
          // 日志可能包含平台默认编码的中文，用 ISO-8859-1 读取可保证 ASCII 关键字匹配
          final String content = Files.readString(logFile, StandardCharsets.ISO_8859_1);
          if (content.contains(needle)) {
            return;
          }
        } catch (IOException ignored) {
          // 文件正在写入，重试
        }
      }
      Thread.sleep(100);
    }
    throw new AssertionError("timeout waiting for log '" + needle + "'; log:\n" + readLog(logFile));
  }

  private static String readLog(final Path logFile) {
    try {
      return Files.exists(logFile)
          ? Files.readString(logFile, StandardCharsets.ISO_8859_1)
          : "<no log>";
    } catch (IOException e) {
      return "<failed to read log: " + e.getMessage() + ">";
    }
  }

  private static String absoluteClasspath() {
    return Arrays.stream(System.getProperty("java.class.path").split(File.pathSeparator))
        .map(entry -> Path.of(entry).toAbsolutePath().toString())
        .collect(Collectors.joining(File.pathSeparator));
  }

  private static String javaExecutable() {
    return Path.of(System.getProperty("java.home"), "bin", isWindows() ? "java.exe" : "java")
        .toString();
  }

  private static boolean isWindows() {
    return System.getProperty("os.name").toLowerCase().contains("win");
  }

  private static int freePort() throws IOException {
    try (ServerSocket socket = new ServerSocket(0)) {
      socket.setReuseAddress(true);
      return socket.getLocalPort();
    }
  }

  private static void destroy(final Process process) {
    if (process == null) {
      return;
    }
    process.destroyForcibly();
    try {
      process.waitFor(10, TimeUnit.SECONDS);
    } catch (InterruptedException e) {
      Thread.currentThread().interrupt();
    }
  }

  private static void deleteRecursively(final Path root) {
    if (root == null || !Files.exists(root)) {
      return;
    }
    try (var paths = Files.walk(root)) {
      paths
          .sorted(Comparator.reverseOrder())
          .forEach(
              path -> {
                try {
                  Files.deleteIfExists(path);
                } catch (IOException ignored) {
                  // 临时目录清理失败不影响测试结论
                }
              });
    } catch (IOException ignored) {
      // 临时目录清理失败不影响测试结论
    }
  }
}
