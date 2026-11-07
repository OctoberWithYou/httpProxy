package com.httpproxy.protocol;

import java.io.IOException;

/** 隧道帧类型。{@code code} 是线上字节，新增类型只能追加，不能改旧值。 */
public enum FrameType {
  /** 服务端 → 客户端的 HTTP 请求 */
  REQUEST(1),
  /** 客户端 → 服务端的普通 HTTP 响应 */
  RESPONSE(2),
  /** SSE 响应头 */
  SSE_HEAD(3),
  /** SSE 事件数据块 */
  SSE_CHUNK(4),
  /** SSE 流结束 */
  SSE_END(5),
  /** 心跳 */
  HEARTBEAT(6);

  private final int code;

  FrameType(final int code) {
    this.code = code;
  }

  public int code() {
    return code;
  }

  public static FrameType fromCode(final int code) throws IOException {
    return switch (code) {
      case 1 -> REQUEST;
      case 2 -> RESPONSE;
      case 3 -> SSE_HEAD;
      case 4 -> SSE_CHUNK;
      case 5 -> SSE_END;
      case 6 -> HEARTBEAT;
      default -> throw new IOException("Unknown frame type: " + code);
    };
  }
}
