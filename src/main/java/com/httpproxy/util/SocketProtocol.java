package com.httpproxy.util;

import com.github.luben.zstd.ZstdInputStreamNoFinalizer;
import com.github.luben.zstd.ZstdOutputStreamNoFinalizer;
import com.httpproxy.monitor.CountingInputStream;
import com.httpproxy.monitor.CountingOutputStream;
import com.httpproxy.monitor.Monitor;
import com.httpproxy.pojo.Packet;
import com.httpproxy.protocol.FrameCodec;
import java.io.Closeable;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.locks.ReentrantLock;
import lombok.extern.slf4j.Slf4j;

/**
 * 隧道帧读写协议（v2）。
 *
 * <p>线上结构：连接握手（明文 8 字节）→ 双向各自一条持续 zstd 流 → 流内是 {@link FrameCodec} 帧。
 *
 * <p>压缩参数：默认 level 12、窗口 512KB；level 可通过 CLI 配置（1-22），窗口随 level 放大。 {@code closeFrameOnFlush=false}
 * 让字典跨帧保留；每写完一帧立即 flush，保证接收端能马上解出该帧， 不引入批处理延迟。
 */
@Slf4j
public class SocketProtocol implements Closeable {

  public static final int MIN_COMPRESSION_LEVEL = 1;
  public static final int MAX_COMPRESSION_LEVEL = 22;
  public static final int DEFAULT_COMPRESSION_LEVEL = 12;

  /** 默认 512KB 窗口 = 2^19，与改造前保持一致 */
  private static final int DEFAULT_WINDOW_LOG = 19;

  private static volatile int compressionLevel = DEFAULT_COMPRESSION_LEVEL;

  private final CountingInputStream countingInput;
  private final CountingOutputStream countingOutput;
  private final ZstdInputStreamNoFinalizer inputStream;
  private final ZstdOutputStreamNoFinalizer outputStream;
  private final AtomicBoolean closed = new AtomicBoolean(false);
  private final ReentrantLock inputStreamLock = new ReentrantLock();
  private final ReentrantLock outputStreamLock = new ReentrantLock();

  /**
   * 包装一对已握手完成的原始流。
   *
   * @throws IOException 初始化 zstd 流失败
   */
  public SocketProtocol(final InputStream rawInput, final OutputStream rawOutput)
      throws IOException {
    final int level = compressionLevel;
    this.countingInput = new CountingInputStream(rawInput);
    this.countingOutput = new CountingOutputStream(rawOutput);
    this.inputStream = new ZstdInputStreamNoFinalizer(countingInput);
    this.outputStream = new ZstdOutputStreamNoFinalizer(countingOutput, level);
    this.outputStream.setCloseFrameOnFlush(false);
    this.outputStream.setWindowLog(windowLogFor(level));
    Monitor.tunnelOpened();
  }

  /** 当前压缩级别 */
  public static int compressionLevel() {
    return compressionLevel;
  }

  /** 设置压缩级别；超出 1-22 会被钳制 */
  public static void setCompressionLevel(final int level) {
    compressionLevel = clamp(level);
  }

  /** 解析 CLI 压缩级别；空/非法值返回默认值 */
  public static int normalizeCompressionLevel(final String raw) {
    if (raw == null || raw.isBlank()) {
      return DEFAULT_COMPRESSION_LEVEL;
    }
    try {
      return clamp(Integer.parseInt(raw.trim()));
    } catch (NumberFormatException e) {
      return DEFAULT_COMPRESSION_LEVEL;
    }
  }

  /** 级别越高使用越大的 zstd 窗口：≤12 为 512KB，13-15 为 1MB，16-18 为 2MB，19+ 为 4MB */
  public static int windowLogFor(final int level) {
    if (level <= 12) {
      return DEFAULT_WINDOW_LOG;
    }
    if (level <= 15) {
      return 20;
    }
    if (level <= 18) {
      return 21;
    }
    return 22;
  }

  /** 当前窗口的人类可读描述，用于面板 */
  public static String windowLabel() {
    final int kb = 1 << (windowLogFor(compressionLevel) - 10);
    return kb >= 1024 ? (kb / 1024) + "MB" : kb + "KB";
  }

  private static int clamp(final int level) {
    return Math.max(MIN_COMPRESSION_LEVEL, Math.min(MAX_COMPRESSION_LEVEL, level));
  }

  /** 发送数据包 */
  public void send(final Packet packet) throws IOException {
    outputStreamLock.lock();
    try {
      final long bytesBefore = countingOutput.count();
      FrameCodec.write(outputStream, packet);
      // 只 flush 到 zstd 块边界，不结束压缩帧，字典继续跨帧生效
      outputStream.flush();
      Monitor.tunnelBytesOut(countingOutput.count() - bytesBefore);
      Monitor.tunnelPacketSent(packet.type(), packet.payload().length);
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
   * @return 业务帧；心跳帧在内部消化并返回 {@code null}
   * @throws IOException 连接关闭或帧不完整
   */
  public Packet receive() throws IOException {
    inputStreamLock.lock();
    try {
      final long bytesBefore = countingInput.count();
      final Packet packet = FrameCodec.read(inputStream);
      Monitor.tunnelBytesIn(countingInput.count() - bytesBefore);
      Monitor.tunnelPacketReceived(packet.type(), packet.payload().length);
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

  @Override
  public void close() throws IOException {
    if (!closed.compareAndSet(false, true)) {
      return;
    }
    Monitor.tunnelClosed();
    IOException failure = null;
    outputStreamLock.lock();
    try {
      outputStream.close();
    } catch (IOException e) {
      failure = e;
    } finally {
      outputStreamLock.unlock();
    }
    inputStreamLock.lock();
    try {
      inputStream.close();
    } catch (IOException e) {
      if (failure == null) {
        failure = e;
      } else {
        failure.addSuppressed(e);
      }
    } finally {
      inputStreamLock.unlock();
    }
    if (failure != null) {
      throw failure;
    }
  }
}
