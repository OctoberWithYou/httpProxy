package com.httpproxy;

import java.util.concurrent.locks.Condition;
import java.util.concurrent.locks.ReentrantLock;

/**
 * 启动同步器：让 HTTPS 入口等到首个隧道连接建立后再开始 accept。
 *
 * <p>使用 {@link ReentrantLock} + {@link Condition} 实现一次「连接事件」的传递：
 *
 * <ol>
 *   <li>主线程调用 {@link #waitTcpConnect()} 阻塞等待；
 *   <li>隧道连接线程在登记好 {@code SocketProtocol} 后调用 {@link #notifyHttpProxyStart()}；
 *   <li>唤醒主线程后，连接线程自身继续 {@code await()}，目的是让 try-with-resources 不退出、 从而保持这条隧道 socket 存活。
 * </ol>
 *
 * <p>该「通知后自挂起」的写法是既有实现的刻意行为，本次重构保持不变。
 */
public class Single {

  private static final ReentrantLock LOCK = new ReentrantLock();
  private static final Condition CONDITION = LOCK.newCondition();

  private Single() {}

  /** 等待首个隧道连接建立 */
  public static void waitTcpConnect() throws InterruptedException {
    LOCK.lock();
    try {
      CONDITION.await();
    } finally {
      LOCK.unlock();
    }
  }

  /** 通知 HTTPS 入口可以启动，随后本连接线程挂起以保持 socket */
  public static void notifyHttpProxyStart() throws InterruptedException {
    LOCK.lock();
    try {
      CONDITION.signalAll();
      CONDITION.await();
    } finally {
      LOCK.unlock();
    }
  }
}
