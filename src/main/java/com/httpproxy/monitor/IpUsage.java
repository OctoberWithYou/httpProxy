package com.httpproxy.monitor;

import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.LongAdder;

/** 单个 IP 在当前统计周期内的用量。 */
final class IpUsage {

  final LongAdder requests = new LongAdder();
  final LongAdder blocked = new LongAdder();
  final LongAdder requestBytes = new LongAdder();
  final LongAdder responseBytes = new LongAdder();
  final LongAdder errors = new LongAdder();
  final AtomicLong inFlight = new AtomicLong();

  void finishOneInFlight() {
    inFlight.updateAndGet(value -> value > 0 ? value - 1 : 0);
  }
}
