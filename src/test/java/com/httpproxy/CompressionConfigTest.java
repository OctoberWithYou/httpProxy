package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import org.junit.jupiter.api.Test;

/** 压缩配置文件解析看护。 */
class CompressionConfigTest {

  @Test
  void parsesLevelKeyAndBareValue() {
    assertEquals(22, CompressionConfig.parseLevel("level=22"));
    assertEquals(1, CompressionConfig.parseLevel("# comment\n\nlevel=1\n"));
    assertEquals(19, CompressionConfig.parseLevel("19"));
    assertEquals(12, CompressionConfig.parseLevel("  level = 12  "));
  }

  @Test
  void rejectsInvalidOrOutOfRangeConfig() {
    assertNull(CompressionConfig.parseLevel("level=0"));
    assertNull(CompressionConfig.parseLevel("level=23"));
    assertNull(CompressionConfig.parseLevel("level=abc"));
    assertNull(CompressionConfig.parseLevel("other=12"));
    assertNull(CompressionConfig.parseLevel(""));
    assertNull(CompressionConfig.parseLevel(null));
  }
}
