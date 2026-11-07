package com.httpproxy.monitor;

/**
 * 单个请求的指标上下文。
 *
 * @param ip 归一化后的客户端 IP
 * @param path 归一化后的请求路径
 * @param method 请求方法
 * @param requestBytes 请求体字节数
 * @param startNanos 请求进入 Server 的时间
 */
public record RequestContext(
    String ip, String path, String method, int requestBytes, long startNanos) {}
