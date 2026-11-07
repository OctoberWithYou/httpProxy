package com.httpproxy.pojo;

import java.util.List;
import java.util.Map;

/**
 * 隧道内传输的 HTTP 请求。
 *
 * <p>{@code path} 保存 {@code HttpExchange#getRequestURI()} 的原文；{@code body} 由 Gson 以 Base64
 * 编码，进入隧道后可以原样还原二进制体。
 *
 * @param method 请求方法
 * @param path 请求路径（含查询串）
 * @param protocol HTTP 协议版本
 * @param headers 请求头
 * @param body 请求体
 */
public record HttpRequestRecord(
    String method, String path, String protocol, Map<String, List<String>> headers, byte[] body) {}
