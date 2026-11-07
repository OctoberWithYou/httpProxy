package com.httpproxy.monitor;

import java.util.concurrent.atomic.LongAdder;

/** 单个路径在当前统计周期内的用量。 */
final class PathUsage {

  final LongAdder requests = new LongAdder();
  final LongAdder requestBytes = new LongAdder();
  final LongAdder responseBytes = new LongAdder();
  final LongAdder errors = new LongAdder();
}
