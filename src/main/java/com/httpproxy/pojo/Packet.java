package com.httpproxy.pojo;

import java.nio.ByteBuffer;

/**
 * 隧道数据包。
 *
 * <p>线上格式固定为（大端）：
 *
 * <pre>
 * +-----------+-----------+--------------+
 * | sessionId | size      | data         |
 * | (8 bytes) | (8 bytes) | (size bytes) |
 * +-----------+-----------+--------------+
 * </pre>
 *
 * <p>{@code sessionId = -1} 表示心跳包；{@code size} 只描述 data 的长度。
 *
 * @param sessionId 会话 ID，心跳包为 {@link #HEARTBEAT_SESSION_ID}
 * @param sessionIdBytes sessionId 的 8 字节大端编码
 * @param size data 实际长度
 * @param sizeBytes size 的 8 字节大端编码
 * @param data 实际数据
 */
public record Packet(
    long sessionId, byte[] sessionIdBytes, long size, byte[] sizeBytes, byte[] data) {

  /** 帧头单字段长度：sessionId 与 size 各占 8 字节 */
  public static final int HEADER_FIELD_LENGTH = Long.BYTES;

  /** 心跳包的 sessionId 标识 */
  public static final long HEARTBEAT_SESSION_ID = -1L;

  /** 无数据心跳包单例 */
  public static final Packet HEARTBEAT = new Packet(HEARTBEAT_SESSION_ID, new byte[0]);

  /**
   * 便捷构造：由业务数据自动补齐 sessionId 与 size 的字节编码。
   *
   * @param sessionId 会话 ID
   * @param data 实际数据，不能为 null
   */
  public Packet(final long sessionId, final byte[] data) {
    this(sessionId, encodeLong(sessionId), data.length, encodeLong(data.length), data);
  }

  /** 判断是否为心跳包 */
  public boolean isHeartbeat() {
    return sessionId == HEARTBEAT_SESSION_ID;
  }

  /** 大端编码 long，固定 8 字节 */
  private static byte[] encodeLong(final long value) {
    return ByteBuffer.allocate(HEADER_FIELD_LENGTH).putLong(value).array();
  }
}
