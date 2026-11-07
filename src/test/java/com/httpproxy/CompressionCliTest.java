package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertEquals;

import com.httpproxy.util.SocketProtocol;
import org.junit.jupiter.api.Test;

/** CLI 压缩级别应用与回退看护。 */
class CompressionCliTest {

  @Test
  void appliesNormalizedLevelAndFallsBackForInvalidInput() {
    final int previous = SocketProtocol.compressionLevel();
    try {
      HttpProxyApplication.applyCompressionLevel("19");
      assertEquals(19, SocketProtocol.compressionLevel());
      assertEquals("4MB", SocketProtocol.windowLabel());

      HttpProxyApplication.applyCompressionLevel("abc");
      assertEquals(SocketProtocol.DEFAULT_COMPRESSION_LEVEL, SocketProtocol.compressionLevel());
      assertEquals("512KB", SocketProtocol.windowLabel());
    } finally {
      SocketProtocol.setCompressionLevel(previous);
    }
  }
}
