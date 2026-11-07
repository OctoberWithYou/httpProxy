package com.httpproxy;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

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

  @Test
  void createsDefaultConfigWhenMissing(@TempDir final Path directory) throws IOException {
    final Path file = directory.resolve("compression-level.txt");

    assertTrue(CompressionConfig.createDefaultIfMissing(file));
    assertTrue(Files.readString(file).contains("level=22"));
    assertFalse(CompressionConfig.createDefaultIfMissing(file));
  }
}
