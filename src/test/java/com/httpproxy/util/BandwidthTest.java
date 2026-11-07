package com.httpproxy.util;

import static org.junit.jupiter.api.Assertions.assertTrue;

import com.httpproxy.pojo.HttpRequestRecord;
import com.httpproxy.pojo.Packet;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import org.junit.jupiter.api.Test;

/**
 * 带宽回归看护：以重构前的 JSON + Base64 + 16 字节帧头为基线，断言 v2 二进制 + zstd 的线上字节数。
 *
 * <p>这里构造的是旧协议的精确 JSON 形状（Gson 默认省略 null 字段），因此基线是可比的。
 */
class BandwidthTest {

  @Test
  void sseStreamUsesMuchLessBandwidthThanLegacyJson() throws Exception {
    final int frames = 100;
    long legacy = 0;
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    final SocketProtocol protocol = new SocketProtocol(new ByteArrayInputStream(new byte[0]), out);
    for (int i = 0; i < frames; i++) {
      final byte[] chunk = sseChunk(i);
      legacy += legacySseFrameSize(chunk);
      protocol.send(Packet.sseChunk(i, chunk));
    }
    protocol.close();
    final byte[] wire = out.toByteArray();

    System.out.printf(
        "SSE bandwidth: legacy=%d, new=%d, ratio=%.2f%n",
        legacy, wire.length, (double) wire.length / legacy);
    assertTrue(wire.length < legacy * 0.35);
  }

  @Test
  void largeJsonRequestUsesMuchLessBandwidthThanLegacyJson() throws Exception {
    final StringBuilder builder = new StringBuilder();
    for (int i = 0; builder.length() < 100_000; i++) {
      builder
          .append("{\"id\":")
          .append(i)
          .append(",\"text\":\"document sentence number ")
          .append(i)
          .append(" with some varied content ")
          .append(i * 31L)
          .append("\"},");
    }
    final byte[] body = builder.toString().getBytes(StandardCharsets.UTF_8);
    final Map<String, List<String>> headers = new LinkedHashMap<>();
    headers.put("Content-Type", List.of("application/json"));
    final HttpRequestRecord record =
        new HttpRequestRecord("POST", "/apps/anthropic/v1/messages", "HTTP/1.1", headers, body);

    final byte[] payload = HttpSerializer.serializeRequest(record);
    final byte[] wire = encode(Packet.request(1L, payload));
    final long legacy = 16L + legacyRequestJsonSize(record);

    System.out.printf(
        "Request bandwidth: legacy=%d, new=%d, ratio=%.2f%n",
        legacy, wire.length, (double) wire.length / legacy);
    assertTrue(wire.length < legacy * 0.25);
  }

  @Test
  void incompressibleBinaryBodyStillBenefitsFromRemovingBase64() throws Exception {
    final byte[] body = new byte[64 * 1024];
    new Random(42L).nextBytes(body);
    final Map<String, List<String>> headers = new LinkedHashMap<>();
    headers.put("Content-Type", List.of("application/octet-stream"));
    final HttpRequestRecord record =
        new HttpRequestRecord("POST", "/upload", "HTTP/1.1", headers, body);

    final byte[] payload = HttpSerializer.serializeRequest(record);
    final byte[] wire = encode(Packet.request(1L, payload));
    final long legacy = 16L + legacyRequestJsonSize(record);

    System.out.printf(
        "Binary bandwidth: legacy=%d, new=%d, ratio=%.2f%n",
        legacy, wire.length, (double) wire.length / legacy);
    // 不可压缩数据上 zstd 几乎不省，但去掉 Base64 本身就能降到约 0.75
    assertTrue(wire.length < legacy * 0.85);
  }

  private static byte[] sseChunk(final int index) {
    return ("event: message_delta\n"
            + "data: {\"type\":\"content_block_delta\",\"index\":"
            + index
            + ",\"delta\":{\"type\":\"text_delta\",\"text\":\"token-"
            + index
            + "-"
            + (index * 7919 % 1000)
            + "\"}}\n\n")
        .getBytes(StandardCharsets.UTF_8);
  }

  private static long legacySseFrameSize(final byte[] chunk) {
    final int base64 = ((chunk.length + 2) / 3) * 4;
    final String json =
        "{\"statusCode\":0,\"body\":\""
            + "x".repeat(base64)
            + "\",\"isSse\":true,\"isSseEnd\":false}";
    return 16L + json.length();
  }

  private static long legacyRequestJsonSize(final HttpRequestRecord record) {
    final StringBuilder json = new StringBuilder();
    json.append("{\"method\":\"")
        .append(record.method())
        .append("\",\"path\":\"")
        .append(record.path())
        .append("\",\"protocol\":\"")
        .append(record.protocol())
        .append("\",\"headers\":{");
    boolean firstHeader = true;
    for (final Map.Entry<String, List<String>> entry : record.headers().entrySet()) {
      if (!firstHeader) {
        json.append(',');
      }
      firstHeader = false;
      json.append('"').append(entry.getKey()).append("\":[");
      for (int i = 0; i < entry.getValue().size(); i++) {
        if (i > 0) {
          json.append(',');
        }
        json.append('"').append(entry.getValue().get(i)).append('"');
      }
      json.append(']');
    }
    json.append("},\"body\":\"")
        .append(Base64.getEncoder().encodeToString(record.body()))
        .append("\"}");
    return json.toString().getBytes(StandardCharsets.UTF_8).length;
  }

  private static byte[] encode(final Packet packet) throws Exception {
    final ByteArrayOutputStream out = new ByteArrayOutputStream();
    final SocketProtocol protocol = new SocketProtocol(new ByteArrayInputStream(new byte[0]), out);
    protocol.send(packet);
    protocol.close();
    return out.toByteArray();
  }
}
