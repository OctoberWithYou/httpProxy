package com.httpproxy.util;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;

/**
 * 隧道传输的头过滤策略。
 *
 * <p>这些头在接收端本来就会被丢弃（由 HttpClient 或 HttpServer 自行管理），因此在发送端就 直接过滤，避免占用隧道带宽。过滤规则与重构前接收端的规则完全一致，不改变最终
 * HTTP 语义。
 */
public final class HeaderPolicy {

  /** 客户端重建目标请求时不能透传的头 */
  private static final Set<String> REQUEST_DROP_HEADERS =
      Set.of(
          "connection",
          "content-length",
          "expect",
          "host",
          "upgrade",
          "transfer-encoding",
          "proxy-authorization",
          "proxy-connection",
          "keep-alive",
          "te",
          "trailer");

  /** 服务端回写下游响应时不能透传的 hop-by-hop 头 */
  private static final Set<String> RESPONSE_DROP_HEADERS =
      Set.of(
          "connection",
          "keep-alive",
          "proxy-authenticate",
          "proxy-authorization",
          "te",
          "trailer",
          "transfer-encoding",
          "upgrade");

  private HeaderPolicy() {}

  public static boolean isRequestHeaderDropped(final String name) {
    return REQUEST_DROP_HEADERS.contains(name.toLowerCase(Locale.ROOT));
  }

  public static boolean isHopByHopResponseHeader(final String name) {
    return RESPONSE_DROP_HEADERS.contains(name.toLowerCase(Locale.ROOT));
  }

  /** HTTP/2 伪头部以冒号开头 */
  public static boolean isHttp2PseudoHeader(final String name) {
    return name.startsWith(":");
  }

  /** 请求方向：去掉客户端必丢的头 */
  public static Map<String, List<String>> filterRequestHeaders(
      final Map<String, List<String>> headers) {
    final Map<String, List<String>> result = new HashMap<>();
    for (final Map.Entry<String, List<String>> entry : headers.entrySet()) {
      if (isRequestHeaderDropped(entry.getKey())) {
        continue;
      }
      result.put(entry.getKey(), new ArrayList<>(entry.getValue()));
    }
    return result;
  }

  /** 响应方向：去掉服务端必丢的 hop-by-hop 头与 HTTP/2 伪头 */
  public static Map<String, List<String>> filterResponseHeaders(
      final Map<String, List<String>> headers) {
    final Map<String, List<String>> result = new HashMap<>();
    for (final Map.Entry<String, List<String>> entry : headers.entrySet()) {
      final String name = entry.getKey();
      if (isHopByHopResponseHeader(name) || isHttp2PseudoHeader(name.toLowerCase(Locale.ROOT))) {
        continue;
      }
      result.put(name, new ArrayList<>(entry.getValue()));
    }
    return result;
  }
}
