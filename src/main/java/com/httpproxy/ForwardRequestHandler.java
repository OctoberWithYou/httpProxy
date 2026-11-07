package com.httpproxy;

import com.httpproxy.monitor.Monitor;
import com.httpproxy.pojo.HttpResponseRecord;
import com.httpproxy.pojo.Packet;
import com.httpproxy.util.HeaderPolicy;
import com.httpproxy.util.HttpSerializer;
import com.httpproxy.util.SocketProtocol;
import com.sun.net.httpserver.Headers;
import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpHandler;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.atomic.AtomicLong;
import java.util.function.Function;
import lombok.extern.slf4j.Slf4j;

/**
 * 代理入口的请求处理器。
 *
 * <p>职责链：
 *
 * <ol>
 *   <li>HTTP 入口进来的请求先做 IP 白名单校验；
 *   <li>按自增 sessionId 序列化后经隧道发给 Client；
 *   <li>隧道回来的包按 sessionId 找到对应的 {@link HttpExchange} 回写；
 *   <li>SSE 响应按「头 → 事件 → 结束」多包回写，普通响应一次性回写。
 * </ol>
 *
 * <p>收包与分发各占一个独立线程，线程名保持 {@code receive-packet} / {@code httpxProxy-receive-apply}，与既有日志检索方式兼容。
 */
@Slf4j
public class ForwardRequestHandler implements HttpHandler {

  private static final AtomicLong SESSION_IDS = new AtomicLong(0);

  /** 收包线程与分发线程之间的交接队列（保持无界，不做背压） */
  private static final LinkedBlockingQueue<Packet> PACKETS = new LinkedBlockingQueue<>();

  /** sessionId → 响应回调 */
  private static final Map<Long, Function<Packet, Void>> TASKS = new ConcurrentHashMap<>();

  static {
    Monitor.registerGauge("server.tasks", () -> (long) TASKS.size());
    Monitor.registerGauge("server.packets", () -> (long) PACKETS.size());
  }

  /** 拒绝响应体 */
  private static final String FORBIDDEN_BODY = "Forbidden: IP not allowed";

  private SocketProtocol socketProtocols;

  ForwardRequestHandler() {}

  /** 启动收包与分发线程，返回隧道协议对象 */
  public SocketProtocol startReceive() {
    socketProtocols = Server.getSocketProtocols();
    startPacketReceiver();
    startPacketDispatcher();
    return socketProtocols;
  }

  /** 收包线程：隧道 → 本地队列 */
  private void startPacketReceiver() {
    final Thread receiver =
        new Thread(
            () -> {
              try {
                while (true) {
                  final Packet receive = socketProtocols.receive();
                  if (receive == null) {
                    continue;
                  }
                  PACKETS.put(receive);
                }
              } catch (IOException e) {
                Monitor.error();
                log.error("Error receiving packet: {}", e.getMessage());
                throw new RuntimeException(e);
              } catch (InterruptedException e) {
                Monitor.error();
                log.error("Error receiving packet: {}", e.getMessage());
                Thread.currentThread().interrupt();
                throw new RuntimeException(e);
              }
            },
            "receive-packet");
    receiver.start();
  }

  /** 分发线程：本地队列 → 按 sessionId 找回调 */
  private void startPacketDispatcher() {
    final Thread dispatcher =
        new Thread(
            () -> {
              try {
                while (true) {
                  final Packet packet = PACKETS.take();
                  final Function<Packet, Void> task = TASKS.get(packet.sessionId());
                  if (task != null) {
                    task.apply(packet);
                  } else {
                    log.debug("No task found for sessionId: {}", packet.sessionId());
                  }
                }
              } catch (InterruptedException e) {
                Monitor.error();
                log.error("Error receiving packet: {}", e.getMessage());
                Thread.currentThread().interrupt();
                throw new RuntimeException(e);
              }
            },
            "httpxProxy-receive-apply");
    dispatcher.start();
  }

  @Override
  public void handle(final HttpExchange exchange) throws IOException {
    Monitor.httpRequestReceived();
    if (!isAllowed(exchange)) {
      Monitor.httpRequestBlocked();
      log.warn("Blocked request from {} (IP not in whitelist)", exchange.getRemoteAddress());
      writeForbidden(exchange);
      return;
    }

    final long sessionId = SESSION_IDS.getAndIncrement();
    log.info(
        "Received {} request for {} from {}",
        exchange.getRequestMethod(),
        exchange.getRequestURI().getPath(),
        exchange.getRemoteAddress());

    final byte[] request = HttpSerializer.serializeRequest(exchange);
    final Packet packet = Packet.request(sessionId, request);
    if (log.isTraceEnabled()) {
      log.trace("Sending request data: {}", new String(request, StandardCharsets.UTF_8));
    }

    // 必须先登记回调再发送：快速响应若在 put 之前到达会被丢弃，导致 task 永久残留
    final long startNanos = System.nanoTime();
    Monitor.httpRequestBytes(request.length);
    TASKS.put(sessionId, receiveCallback(sessionId, exchange, startNanos));
    try {
      socketProtocols.send(packet);
    } catch (IOException e) {
      cleanupFailedRequest(sessionId, exchange);
      throw e;
    } catch (RuntimeException e) {
      cleanupFailedRequest(sessionId, exchange);
      throw e;
    }
  }

  /** 发送失败时清理已登记的回调与 exchange */
  private static void cleanupFailedRequest(final long sessionId, final HttpExchange exchange) {
    TASKS.remove(sessionId);
    try {
      exchange.close();
    } catch (Exception e) {
      log.error("Error closing exchange: {}", e.getMessage());
    }
  }

  /** IP 白名单校验；关闭时放行全部 */
  private boolean isAllowed(final HttpExchange exchange) {
    return IpWhitelist.isAllowed(exchange.getRemoteAddress().toString());
  }

  /** 白名单拒绝：直接 403，不读取请求体 */
  private void writeForbidden(final HttpExchange exchange) throws IOException {
    exchange.getResponseHeaders().set("Content-Type", "text/plain");
    exchange.sendResponseHeaders(403, 0);
    exchange.getResponseBody().write(FORBIDDEN_BODY.getBytes());
    exchange.close();
  }

  /** 构造单个 session 的响应回调 */
  private Function<Packet, Void> receiveCallback(
      final long sessionId, final HttpExchange exchange, final long startNanos) {
    return receive -> {
      try {
        log.debug(
            "receiveCallback triggered for sessionId={}",
            receive != null ? receive.sessionId() : "null");
        if (log.isTraceEnabled()) {
          log.trace(
              "Received response data: {}",
              receive != null ? new String(receive.payload(), StandardCharsets.UTF_8) : "null");
        }
        if (receive == null) {
          log.warn("receive is null, sending 500 error");
          exchange.sendResponseHeaders(500, -1);
          exchange.close();
          TASKS.remove(sessionId);
          Monitor.requestFailed();
          return null;
        }

        final HttpResponseRecord response = HttpSerializer.toResponseRecord(receive);

        log.debug(
            "Processing response: isSse={}, isSseEnd={}, statusCode={}, hasHeaders={}, hasBody={}",
            response.isSse(),
            response.isSseEnd(),
            response.statusCode(),
            response.headers() != null,
            response.body() != null);

        if (response.isSse()) {
          handleSseResponse(exchange, receive.sessionId(), response, startNanos);
        } else {
          handleNormalResponse(exchange, receive.sessionId(), response, startNanos);
        }
        return null;
      } catch (Throwable e) {
        Monitor.requestFailed();
        log.error(
            "Error handling request: sessionId={}, error={}",
            receive != null ? receive.sessionId() : "null",
            e.getMessage(),
            e);
        closeQuietly(exchange, receive);
        return null;
      }
    };
  }

  /** SSE 响应：头包下发响应头，事件包写体并 flush，结束包关闭 exchange */
  private void handleSseResponse(
      final HttpExchange exchange,
      final long sessionId,
      final HttpResponseRecord response,
      final long startNanos)
      throws IOException {
    if (!response.isSseEnd() && response.headers() != null) {
      log.debug("SSE stream start: setting headers");
      copyResponseHeaders(exchange, response.headers());
      log.debug(
          "SSE stream start: sending response headers with statusCode={}, contentLength=0 (chunked)",
          response.statusCode());
      exchange.sendResponseHeaders(response.statusCode(), 0); // chunked 模式
      log.debug("SSE stream start: headers sent successfully");
    } else if (!response.isSseEnd() && response.body() != null) {
      log.debug("SSE event: writing body length={}", response.body().length);
      exchange.getResponseBody().write(response.body());
      exchange.getResponseBody().flush();
      Monitor.sseEvent(response.body().length);
      Monitor.httpResponseBytes(response.body().length);
      log.debug("SSE event: body written and flushed");
    } else if (response.isSseEnd()) {
      log.debug("SSE stream end: closing exchange for sessionId={}", sessionId);
      exchange.close();
      TASKS.remove(sessionId);
      Monitor.requestCompleted(System.nanoTime() - startNanos);
      log.debug("SSE stream end: task removed for sessionId={}", sessionId);
      return;
    }
    // SSE 流未结束，继续等待下一个包
    log.debug("SSE stream continuing, waiting for next packet");
  }

  /** 普通响应：整包写回并清理 task */
  private void handleNormalResponse(
      final HttpExchange exchange,
      final long sessionId,
      final HttpResponseRecord response,
      final long startNanos)
      throws IOException {
    log.debug("Normal response: processing");
    if (response.headers() != null) {
      copyResponseHeaders(exchange, response.headers());
    }

    final byte[] responseBody = response.body();
    final int contentLength = responseBody == null ? 0 : responseBody.length;

    log.debug(
        "Normal response: statusCode={}, contentLength={}, hasBody={}",
        response.statusCode(),
        contentLength,
        responseBody != null);
    log.debug(
        "Normal response: exchange response headers before send: {}",
        exchange.getResponseHeaders());

    exchange.sendResponseHeaders(response.statusCode(), contentLength);
    log.debug("Normal response: headers sent");

    if (responseBody != null) {
      exchange.getResponseBody().write(responseBody);
      log.debug("Normal response: body written length={}", responseBody.length);
    }
    exchange.close();
    Monitor.httpResponseBytes(contentLength);
    Monitor.requestCompleted(System.nanoTime() - startNanos);
    log.debug("Normal response: exchange closed for sessionId={}", sessionId);
    TASKS.remove(sessionId);
    log.debug("Normal response: task removed for sessionId={}", sessionId);
  }

  /** 拷贝响应头，过滤 hop-by-hop 与 HTTP/2 伪头部 */
  private static void copyResponseHeaders(
      final HttpExchange exchange, final Map<String, List<String>> headers) {
    final Headers responseHeaders = exchange.getResponseHeaders();
    for (final Map.Entry<String, List<String>> entry : headers.entrySet()) {
      final String headerName = entry.getKey().toLowerCase();
      if (HeaderPolicy.isHopByHopResponseHeader(headerName)) {
        log.debug("Skipping hop-by-hop header: {}", headerName);
        continue;
      }
      if (HeaderPolicy.isHttp2PseudoHeader(headerName)) {
        log.debug("Skipping HTTP/2 pseudo header: {}", headerName);
        continue;
      }
      for (final String value : entry.getValue()) {
        responseHeaders.add(entry.getKey(), value);
        log.debug("Adding header: {}={}", entry.getKey(), value);
      }
    }
  }

  /** 异常兜底：关闭 exchange 并移除 task，清理失败只记日志 */
  private static void closeQuietly(final HttpExchange exchange, final Packet receive) {
    try {
      exchange.close();
      if (receive != null) {
        TASKS.remove(receive.sessionId());
      }
    } catch (Exception ex) {
      log.error("Error closing exchange: {}", ex.getMessage());
    }
  }
}
