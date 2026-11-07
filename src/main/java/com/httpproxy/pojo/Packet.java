package com.httpproxy.pojo;

import com.httpproxy.protocol.FrameType;

/**
 * 隧道帧对象。
 *
 * <p>{@code type} 决定 {@code payload} 的编码方式；心跳帧的 payload 恒为空，且线上不携带 sessionId 与长度字段。
 *
 * @param type 帧类型
 * @param sessionId 会话 ID；心跳帧固定为 {@link #HEARTBEAT_SESSION_ID}
 * @param payload 帧负载
 */
public record Packet(FrameType type, long sessionId, byte[] payload) {

  /** 心跳包的 sessionId 标识（仅内存语义，线上不传输） */
  public static final long HEARTBEAT_SESSION_ID = -1L;

  /** 无数据心跳包单例 */
  public static final Packet HEARTBEAT =
      new Packet(FrameType.HEARTBEAT, HEARTBEAT_SESSION_ID, new byte[0]);

  public Packet {
    if (payload == null) {
      payload = new byte[0];
    }
  }

  /** 判断是否为心跳包 */
  public boolean isHeartbeat() {
    return type == FrameType.HEARTBEAT;
  }

  public static Packet request(final long sessionId, final byte[] payload) {
    return new Packet(FrameType.REQUEST, sessionId, payload);
  }

  public static Packet response(final long sessionId, final byte[] payload) {
    return new Packet(FrameType.RESPONSE, sessionId, payload);
  }

  public static Packet sseHead(final long sessionId, final byte[] payload) {
    return new Packet(FrameType.SSE_HEAD, sessionId, payload);
  }

  public static Packet sseChunk(final long sessionId, final byte[] payload) {
    return new Packet(FrameType.SSE_CHUNK, sessionId, payload);
  }

  public static Packet sseEnd(final long sessionId) {
    return new Packet(FrameType.SSE_END, sessionId, new byte[0]);
  }
}
