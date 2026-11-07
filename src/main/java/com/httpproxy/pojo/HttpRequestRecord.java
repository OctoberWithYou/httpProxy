package com.httpproxy.pojo;

import java.util.List;
import java.util.Map;

/**
 * 隧道内传输的 HTTP 请求。
 *
 * <p>{@code path} 保存 {@code HttpExchange#getRequestURI()} 的原文；{@code body} 在隧道内以原始字节 传输（见 {@code
 * com.httpproxy.protocol.BinaryWriter}），不再做 Base64。
 *
 * @param method 请求方法
 * @param path 请求路径（含查询串）
 * @param protocol HTTP 协议版本
 * @param headers 请求头
 * @param body 请求体
 */
public record HttpRequestRecord(
    String method, String path, String protocol, Map<String, List<String>> headers, byte[] body) {}
