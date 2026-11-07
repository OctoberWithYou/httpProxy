package com.httpproxy.util;

import com.httpproxy.pojo.Packet;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.util.concurrent.locks.ReentrantLock;
import lombok.extern.slf4j.Slf4j;

/**
 * 隧道帧读写协议。
 *
 * <p>帧格式：{@code [8 字节 sessionId][8 字节 size][size 字节 data]}，多线程共享同一对 流时，读、写各由一把锁串行化。
 *
 * <p>注意：{@link #receive()} 对心跳包与「sessionId 头不足 8 字节」都返回 {@code null}， 调用方按「继续等待」处理；异常文案保持原样，便于日志检索。
 */
@Slf4j
public class SocketProtocol {

  /** 帧头单字段长度：8 字节 */
  private static final int HEADER_FIELD_LENGTH = Long.BYTES;

  /** 连接已关闭 */
  private static final String ERR_CONNECTION_CLOSED = "Connection closed.";

  /** size 字段缺失 */
  private static final String ERR_MISSING_SIZE = "Incomplete packet: missing size bytes.";

  /** data 字段不完整 */
  private static final String ERR_INCOMPLETE_DATA = "Incomplete packet data received.";

  private final InputStream inputStream;
  private final OutputStream outputStream;
  private final ReentrantLock inputStreamLock = new ReentrantLock();
  private final ReentrantLock outputStreamLock = new ReentrantLock();

  public SocketProtocol(final InputStream inputStream, final OutputStream outputStream) {
    this.inputStream = inputStream;
    this.outputStream = outputStream;
  }

  /** 发送数据包，协议格式：[8 字节 sessionId][8 字节 size][N 字节 data] */
  public void send(final Packet packet) throws IOException {
    outputStreamLock.lock();
    try {
      // sessionId 与 size 都是写死的 8 字节
      outputStream.write(packet.sessionIdBytes());
      outputStream.write(packet.sizeBytes());

      final byte[] data = packet.data();
      if (data != null && data.length > 0) {
        outputStream.write(data);
      }
      outputStream.flush();

      if (packet.isHeartbeat()) {
        log.info("Sent heartbeat packet");
      }
    } finally {
      outputStreamLock.unlock();
    }
  }

  /** 发送心跳包 */
  public void sendHeartbeat() throws IOException {
    send(Packet.HEARTBEAT);
  }

  /**
   * 接收数据包。
   *
   * <p>读取顺序：sessionId → size → data；心跳包在内部消化并返回 {@code null}。
   *
   * @return 业务数据包；心跳包或 sessionId 头不完整时为 {@code null}
   * @throws IOException 连接关闭或帧不完整
   */
  public Packet receive() throws IOException {
    inputStreamLock.lock();
    try {
      final byte[] sessionIdBytes = readSessionIdBytes();
      if (sessionIdBytes == null) {
        return null;
      }
      final long sessionId = ByteBuffer.wrap(sessionIdBytes).getLong();

      final byte[] sizeBytes = readSizeBytes();
      long dataLength = ByteBuffer.wrap(sizeBytes).getLong();
      if (dataLength < 0) {
        dataLength = 0;
      }

      final byte[] data = readData(dataLength);
      final Packet packet = new Packet(sessionId, sessionIdBytes, dataLength, sizeBytes, data);

      // 心跳包特殊处理：记录日志并返回 null 让调用方继续等待
      if (packet.isHeartbeat()) {
        log.info("Received heartbeat packet");
        return null;
      }
      return packet;
    } finally {
      inputStreamLock.unlock();
    }
  }

  /** 读取 sessionId 头；连接直接关闭抛异常，读到半截返回 null */
  private byte[] readSessionIdBytes() throws IOException {
    final byte[] bytes = new byte[HEADER_FIELD_LENGTH];
    final int readBytes = inputStream.readNBytes(bytes, 0, HEADER_FIELD_LENGTH);
    if (readBytes == -1 || readBytes == 0) {
      throw new IOException(ERR_CONNECTION_CLOSED);
    }
    return readBytes < HEADER_FIELD_LENGTH ? null : bytes;
  }

  /** 读取 size 头；任何不足 8 字节的情况都视为帧损坏 */
  private byte[] readSizeBytes() throws IOException {
    final byte[] bytes = new byte[HEADER_FIELD_LENGTH];
    final int readBytes = inputStream.readNBytes(bytes, 0, HEADER_FIELD_LENGTH);
    if (readBytes < HEADER_FIELD_LENGTH) {
      throw new IOException(ERR_MISSING_SIZE);
    }
    return bytes;
  }

  /** 读取 data 区；长度由对端声明，保持原有行为不做上限校验 */
  private byte[] readData(final long dataLength) throws IOException {
    final byte[] data = new byte[(int) dataLength];
    if (dataLength > 0) {
      final int readBytes = inputStream.readNBytes(data, 0, (int) dataLength);
      if (readBytes < dataLength) {
        throw new IOException(ERR_INCOMPLETE_DATA);
      }
    }
    return data;
  }
}
