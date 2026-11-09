package com.httpproxy;

import com.httpproxy.monitor.Monitor;
import com.httpproxy.pojo.HttpRequestRecord;
import com.httpproxy.pojo.HttpResponseRecord;
import com.httpproxy.util.HeaderPolicy;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.Function;
import lombok.extern.slf4j.Slf4j;

/**
 * 客户端侧本地请求转发器。
 *
 * <p>把隧道里收到的请求重新拼成目标服务的 URL 发出去；SSE 响应按块回调，普通响应整体回调。
 *
 * <p>目标地址由 {@link #schema}/{@link #targetHost}/{@link #targetPort} 三个静态字段决定， 保持原有的单目标语义。
 */
@Slf4j
public class HttpClientProxy {

  /** SSE 响应头特征值 */
  private static final String SSE_CONTENT_TYPE = "text/event-stream";

  /** SSE 每次读取的缓冲大小：放大后一次 read 可自然合并多个事件 */
  private static final int SSE_BUFFER_SIZE = 16 * 1024;

  /** 调试日志中允许打印的响应体上限 */
  private static final int DEBUG_BODY_LIMIT = 500;

  private static final HttpClient HTTP_CLIENT = HttpClient.newBuilder().build();

  public static String schema = "http";
  public static String targetHost = "127.0.0.1";
  public static String targetPort = "80";

  private HttpClientProxy() {}

  /**
   * 请求本地目标服务，并把响应按类型回调给调用方。
   *
   * <p>SSE 响应的回调序列固定为：{@code sseStart → sseEvent* → sseEnd}。
   */
  public static void requestLocal(
      final HttpRequestRecord requestRecord, final Function<HttpResponseRecord, Void> callback) {
    final long targetStartNanos = System.nanoTime();
    Monitor.targetStarted(requestRecord.body() != null ? requestRecord.body().length : 0);
    try {
      log.debug(
          "requestLocal: method={}, path={}, headers={}, bodyLen={}",
          requestRecord.method(),
          requestRecord.path(),
          requestRecord.headers(),
          requestRecord.body() != null ? requestRecord.body().length : 0);

      final HttpRequest request = prepareRequest(requestRecord);
      log.debug(
          "requestLocal: prepared request uri={}, method={}", request.uri(), request.method());

      // 同步请求
      log.debug("requestLocal: sending request...");
      final HttpResponse<InputStream> response =
          HTTP_CLIENT.send(request, HttpResponse.BodyHandlers.ofInputStream());
      log.debug(
          "requestLocal: received response statusCode={}, version={}",
          response.statusCode(),
          response.version());

      final Map<String, List<String>> responseHeaders = copyHeaders(response);
      log.debug("requestLocal: response headers={}", responseHeaders);

      final boolean isSse = isSseResponse(responseHeaders);
      log.debug("requestLocal: isSse={}", isSse);

      // 发送端提前过滤服务端必丢的 hop-by-hop / 伪头，减少隧道字节
      final Map<String, List<String>> forwardHeaders =
          HeaderPolicy.filterResponseHeaders(responseHeaders);

      final int responseBytes;
      if (isSse) {
        responseBytes = forwardSse(response, forwardHeaders, callback);
        // SSE 是长流，时长单独统计，避免把普通请求延迟分布淹没
        Monitor.targetSseCompleted(
            response.statusCode(), responseBytes, System.nanoTime() - targetStartNanos);
      } else {
        responseBytes = forwardNormal(response, forwardHeaders, callback);
        Monitor.targetCompleted(
            response.statusCode(), responseBytes, System.nanoTime() - targetStartNanos);
      }
    } catch (Exception e) {
      Monitor.targetFailed(System.nanoTime() - targetStartNanos);
      log.error("Local request forwarding failed: {}", e.getMessage(), e);
      callback.apply(HttpResponseRecord.normal(500, "", "", new HashMap<>(), null));
    }
  }

  /** SSE：先发头，再逐块透传事件，最后发结束标记 */
  private static int forwardSse(
      final HttpResponse<InputStream> response,
      final Map<String, List<String>> responseHeaders,
      final Function<HttpResponseRecord, Void> callback)
      throws Exception {
    log.debug("requestLocal: SSE stream start, calling callback with sseStart");
    callback.apply(
        HttpResponseRecord.sseStart(
            response.statusCode(),
            getReasonPhrase(response.statusCode()),
            response.version().name(),
            responseHeaders));

    // 读取 SSE 流 - 直接透传
    int totalBytes = 0;
    try (InputStream inputStream = response.body()) {
      final byte[] buffer = new byte[SSE_BUFFER_SIZE];
      int bytesRead;
      while ((bytesRead = inputStream.read(buffer)) != -1) {
        final byte[] chunk = Arrays.copyOf(buffer, bytesRead);
        totalBytes += bytesRead;
        Monitor.targetSseEvent(bytesRead);
        log.debug("requestLocal: SSE event bytesRead={}, totalBytes={}", bytesRead, totalBytes);
        callback.apply(HttpResponseRecord.sseEvent(chunk));
      }
      log.debug("requestLocal: SSE stream finished, totalBytes={}", totalBytes);
    }

    log.debug("requestLocal: SSE stream end, calling callback with sseEnd");
    callback.apply(HttpResponseRecord.sseEnd());
    return totalBytes;
  }

  /** 普通响应：整体读入后一次性回调 */
  private static int forwardNormal(
      final HttpResponse<InputStream> response,
      final Map<String, List<String>> responseHeaders,
      final Function<HttpResponseRecord, Void> callback)
      throws Exception {
    log.debug("requestLocal: normal response, reading body...");
    final byte[] body;
    try (InputStream inputStream = response.body()) {
      body = inputStream.readAllBytes();
    }
    log.debug("requestLocal: normal response bodyLen={}", body.length);
    if (body.length < DEBUG_BODY_LIMIT && log.isDebugEnabled()) {
      log.debug(
          "requestLocal: normal response body content: {}",
          new String(body, StandardCharsets.UTF_8));
    }
    log.debug("requestLocal: normal response, calling callback");
    callback.apply(
        HttpResponseRecord.normal(
            response.statusCode(),
            getReasonPhrase(response.statusCode()),
            response.version().name(),
            responseHeaders,
            body));
    log.debug("requestLocal: callback completed");
    return body.length;
  }

  /** 复制响应头为可序列化的 Map（避免持有 HttpResponse 内部视图） */
  private static Map<String, List<String>> copyHeaders(final HttpResponse<InputStream> response) {
    final Map<String, List<String>> responseHeaders = new HashMap<>();
    response
        .headers()
        .map()
        .forEach((name, values) -> responseHeaders.put(name, new ArrayList<>(values)));
    return responseHeaders;
  }

  /** 判断响应是否为 SSE（Content-Type 大小写不敏感、支持多值） */
  static boolean isSseResponse(final Map<String, List<String>> responseHeaders) {
    return responseHeaders.entrySet().stream()
        .filter(e -> e.getKey().equalsIgnoreCase("Content-Type"))
        .anyMatch(e -> e.getValue().stream().anyMatch(v -> v.contains(SSE_CONTENT_TYPE)));
  }

  /** 组装目标服务地址 */
  static String buildTargetUrl(final String path) {
    return String.format("%s://%s:%s%s", schema, targetHost, targetPort, path);
  }

  /** 构造目标请求：方法/请求体/头部逐项映射 */
  private static HttpRequest prepareRequest(final HttpRequestRecord requestRecord) {
    final HttpRequest.Builder builder = HttpRequest.newBuilder();
    final String method = requestRecord.method().toUpperCase();
    final HttpRequest.BodyPublisher bodyPublisher = resolveBodyPublisher(method, requestRecord);
    builder.method(method, bodyPublisher);

    final String fullUrl = buildTargetUrl(requestRecord.path());
    log.debug("Forwarding request to {}", fullUrl);
    builder.uri(URI.create(fullUrl));
    for (final Map.Entry<String, List<String>> header : requestRecord.headers().entrySet()) {
      for (final String value : header.getValue()) {
        if (HeaderPolicy.isRequestHeaderDropped(header.getKey())) {
          continue;
        }
        builder.header(header.getKey(), value);
      }
    }
    return builder.build();
  }

  /** 请求体选择：HEAD/CONNECT/TRACE 固定 noBody，未知方法保持原有异常 */
  private static HttpRequest.BodyPublisher resolveBodyPublisher(
      final String method, final HttpRequestRecord requestRecord) {
    // 方法合法性必须在选择请求体之前判定，保持未知方法一律抛错的原有语义
    return switch (method) {
      case "HEAD", "CONNECT", "TRACE" -> HttpRequest.BodyPublishers.noBody();
      case "GET", "POST", "PUT", "DELETE", "OPTIONS", "PATCH" -> bodyPublisher(requestRecord);
      default ->
          throw new IllegalArgumentException("Unsupported HTTP method: " + requestRecord.method());
    };
  }

  /** 有体则透传字节，无体则发空体 */
  private static HttpRequest.BodyPublisher bodyPublisher(final HttpRequestRecord requestRecord) {
    return (requestRecord.body() == null || requestRecord.body().length == 0)
        ? HttpRequest.BodyPublishers.noBody()
        : HttpRequest.BodyPublishers.ofByteArray(requestRecord.body());
  }

  /** 状态码映射 reason phrase */
  private static String getReasonPhrase(final int statusCode) {
    return switch (statusCode) {
      // 1xx 信息响应
      case 100 -> "Continue";
      case 101 -> "Switching Protocols";
      case 102 -> "Processing";

      // 2xx 成功
      case 200 -> "OK";
      case 201 -> "Created";
      case 202 -> "Accepted";
      case 203 -> "Non-Authoritative Information";
      case 204 -> "No Content";
      case 205 -> "Reset Content";
      case 206 -> "Partial Content";

      // 3xx 重定向
      case 300 -> "Multiple Choices";
      case 301 -> "Moved Permanently";
      case 302 -> "Found";
      case 303 -> "See Other";
      case 304 -> "Not Modified";
      case 307 -> "Temporary Redirect";
      case 308 -> "Permanent Redirect";

      // 4xx 客户端错误
      case 400 -> "Bad Request";
      case 401 -> "Unauthorized";
      case 402 -> "Payment Required";
      case 403 -> "Forbidden";
      case 404 -> "Not Found";
      case 405 -> "Method Not Allowed";
      case 406 -> "Not Acceptable";
      case 407 -> "Proxy Authentication Required";
      case 408 -> "Request Timeout";
      case 409 -> "Conflict";
      case 410 -> "Gone";
      case 411 -> "Length Required";
      case 412 -> "Precondition Failed";
      case 413 -> "Payload Too Large";
      case 414 -> "URI Too Long";
      case 415 -> "Unsupported Media Type";
      case 416 -> "Range Not Satisfiable";
      case 417 -> "Expectation Failed";
      case 429 -> "Too Many Requests";

      // 5xx 服务端错误
      case 500 -> "Internal Server Error";
      case 501 -> "Not Implemented";
      case 502 -> "Bad Gateway";
      case 503 -> "Service Unavailable";
      case 504 -> "Gateway Timeout";
      case 505 -> "HTTP Version Not Supported";

      default -> "";
    };
  }
}
