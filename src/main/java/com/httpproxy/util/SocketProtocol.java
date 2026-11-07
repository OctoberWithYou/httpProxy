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
 * <p>压缩参数：level 12、窗口 512KB，{@code closeFrameOnFlush=false} 让字典跨帧保留； 每写完一帧立即
 * flush，保证接收端能马上解出该帧，不引入批处理延迟。
 */
@Slf4j
public class SocketProtocol implements Closeable {

  private static final int COMPRESSION_LEVEL = 12;

  /** 512KB 窗口 = 2^19 */
  private static final int WINDOW_LOG = 19;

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
    this.countingInput = new CountingInputStream(rawInput);
    this.countingOutput = new CountingOutputStream(rawOutput);
    this.inputStream = new ZstdInputStreamNoFinalizer(countingInput);
    this.outputStream = new ZstdOutputStreamNoFinalizer(countingOutput, COMPRESSION_LEVEL);
    this.outputStream.setCloseFrameOnFlush(false);
    this.outputStream.setWindowLog(WINDOW_LOG);
    Monitor.tunnelOpened();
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
      Monitor.tunnelPacketSent(packet.isHeartbeat(), packet.payload().length);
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
      Monitor.tunnelPacketReceived(packet.isHeartbeat(), packet.payload().length);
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
