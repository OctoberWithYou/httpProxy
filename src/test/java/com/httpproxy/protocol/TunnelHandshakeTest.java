package com.httpproxy.protocol;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import org.junit.jupiter.api.Test;

/** {@link TunnelHandshake} 的握手字节与校验看护。 */
class TunnelHandshakeTest {

  @Test
  void writeThenReadSucceeds() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    TunnelHandshake.write(out);

    assertDoesNotThrow(
        () -> TunnelHandshake.readAndValidate(new ByteArrayInputStream(out.toByteArray())));
  }

  @Test
  void magicMismatchThrows() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    TunnelHandshake.write(out);
    final byte[] header = out.toByteArray();
    header[0] = 'X';

    final IOException error =
        assertThrows(
            IOException.class,
            () -> TunnelHandshake.readAndValidate(new ByteArrayInputStream(header)));
    assertEquals("Unsupported tunnel protocol", error.getMessage());
  }

  @Test
  void versionMismatchThrows() throws IOException {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    TunnelHandshake.write(out);
    final byte[] header = out.toByteArray();
    header[4] = 9;

    assertThrows(
        IOException.class, () -> TunnelHandshake.readAndValidate(new ByteArrayInputStream(header)));
  }

  @Test
  void shortHeaderThrows() {
    final IOException error =
        assertThrows(
            IOException.class,
            () ->
                TunnelHandshake.readAndValidate(
                    new ByteArrayInputStream(new byte[] {'H', 'P', 'X', '2'})));
    assertEquals("Incomplete tunnel handshake", error.getMessage());
  }
}
