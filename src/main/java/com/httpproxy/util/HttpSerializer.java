package com.httpproxy.util;

import com.httpproxy.pojo.HttpRequestRecord;
import com.httpproxy.pojo.HttpResponseRecord;
import com.httpproxy.pojo.Packet;
import com.httpproxy.protocol.BinaryReader;
import com.httpproxy.protocol.BinaryWriter;
import com.sun.net.httpserver.HttpExchange;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.List;
import java.util.Map;
import lombok.extern.slf4j.Slf4j;

/**
 * HTTP 请求/响应的自定义二进制编解码（隧道 v2，不再使用 Gson/JSON）。
 *
 * <p>编码规则见 {@link BinaryWriter}；请求与普通响应各自一个 payload，SSE 拆成 HEAD/CHUNK/END 三种帧，CHUNK 直接放原始字节，避免
 * Base64。
 */
@Slf4j
public class HttpSerializer {

  /** 调试日志中允许打印的响应体上限 */
  private static final int DEBUG_BODY_LIMIT = 500;

  /** 小对象预估容量 */
  private static final int INITIAL_BUFFER_SIZE = 256;

  private HttpSerializer() {}

  /** 将 {@link HttpExchange} 序列化为二进制 payload（请求方向已提前过滤必丢头） */
  public static byte[] serializeRequest(final HttpExchange exchange) throws IOException {
    // 请求体整体读入内存，与原有实现保持一致
    final byte[] body = exchange.getRequestBody().readAllBytes();
    final Map<String, List<String>> headers =
        HeaderPolicy.filterRequestHeaders(exchange.getRequestHeaders());
    final HttpRequestRecord record =
        new HttpRequestRecord(
            exchange.getRequestMethod(),
            exchange.getRequestURI().toString(),
            exchange.getProtocol(),
            headers,
            body);
    return serializeRequest(record);
  }

  /** 将请求记录编码为二进制 payload */
  public static byte[] serializeRequest(final HttpRequestRecord record) {
    final ByteArrayOutputStream buffer = newBuffer(record.body());
    final BinaryWriter writer = new BinaryWriter(buffer);
    try {
      writer.writeNullableString(record.method());
      writer.writeNullableString(record.path());
      writer.writeNullableString(record.protocol());
      writer.writeHeaders(record.headers());
      writer.writeNullableBytes(record.body());
    } catch (IOException e) {
      // ByteArrayOutputStream 不会抛 IO，这里只做防御
      throw new IllegalStateException("Failed to serialize request", e);
    }
    final byte[] data = buffer.toByteArray();
    log.debug("serialize request {} from server", data.length);
    return data;
  }

  /** 将二进制 payload 解码为请求记录 */
  public static HttpRequestRecord deserializeRequest(final byte[] data) {
    final BinaryReader reader = new BinaryReader(data);
    try {
      final HttpRequestRecord record =
          new HttpRequestRecord(
              reader.readNullableString(),
              reader.readNullableString(),
              reader.readNullableString(),
              reader.readHeaders(),
              reader.readNullableBytes());
      log.debug("deserialize request length={} from server", data.length);
      log.debug(
          "deserialize request: method={}, path={}, headers={}, bodyLen={}",
          record.method(),
          record.path(),
          record.headers(),
          record.body() != null ? record.body().length : 0);
      return record;
    } catch (IOException e) {
      throw new IllegalStateException("Failed to deserialize request", e);
    }
  }

  /** 将普通响应编码为二进制 payload */
  public static byte[] serializeResponse(final HttpResponseRecord response) {
    final ByteArrayOutputStream buffer = newBuffer(response.body());
    final BinaryWriter writer = new BinaryWriter(buffer);
    try {
      writer.writeVarLong(response.statusCode());
      writer.writeNullableString(response.reasonPhrase());
      writer.writeNullableString(response.protocol());
      writer.writeHeaders(response.headers());
      writer.writeNullableBytes(response.body());
    } catch (IOException e) {
      throw new IllegalStateException("Failed to serialize response", e);
    }
    final byte[] data = buffer.toByteArray();
    log.debug("serialize response length={} from server", data.length);
    log.debug(
        "serialize response: statusCode={}, reasonPhrase={}, protocol={}, isSse={}, isSseEnd={}, headers={}, bodyLen={}",
        response.statusCode(),
        response.reasonPhrase(),
        response.protocol(),
        response.isSse(),
        response.isSseEnd(),
        response.headers(),
        response.body() != null ? response.body().length : 0);
    return data;
  }

  /** 将二进制 payload 解码为普通响应 */
  public static HttpResponseRecord deserializeResponse(final byte[] data) {
    final BinaryReader reader = new BinaryReader(data);
    try {
      final HttpResponseRecord record =
          new HttpResponseRecord(
              (int) reader.readVarLong(),
              reader.readNullableString(),
              reader.readNullableString(),
              reader.readHeaders(),
              reader.readNullableBytes(),
              false,
              false);
      log.debug("deserialize response length={} from server", data.length);
      log.debug(
          "deserialize response: statusCode={}, reasonPhrase={}, protocol={}, isSse={}, isSseEnd={}, headers={}, bodyLen={}",
          record.statusCode(),
          record.reasonPhrase(),
          record.protocol(),
          record.isSse(),
          record.isSseEnd(),
          record.headers(),
          record.body() != null ? record.body().length : 0);
      if (record.headers() != null) {
        log.debug("deserialize response headers detail: {}", record.headers());
      }
      debugBody(record.body());
      return record;
    } catch (IOException e) {
      throw new IllegalStateException("Failed to deserialize response", e);
    }
  }

  /** 将 SSE 响应头编码为二进制 payload */
  public static byte[] serializeSseHead(final HttpResponseRecord response) {
    final ByteArrayOutputStream buffer = newBuffer(null);
    final BinaryWriter writer = new BinaryWriter(buffer);
    try {
      writer.writeVarLong(response.statusCode());
      writer.writeNullableString(response.reasonPhrase());
      writer.writeNullableString(response.protocol());
      writer.writeHeaders(response.headers());
    } catch (IOException e) {
      throw new IllegalStateException("Failed to serialize SSE head", e);
    }
    final byte[] data = buffer.toByteArray();
    log.debug("serialize sse head length={}, statusCode={}", data.length, response.statusCode());
    return data;
  }

  /** 将二进制 payload 解码为 SSE 响应头 */
  public static HttpResponseRecord deserializeSseHead(final byte[] data) {
    final BinaryReader reader = new BinaryReader(data);
    try {
      final HttpResponseRecord record =
          HttpResponseRecord.sseStart(
              (int) reader.readVarLong(),
              reader.readNullableString(),
              reader.readNullableString(),
              reader.readHeaders());
      log.debug("deserialize sse head length={}, statusCode={}", data.length, record.statusCode());
      return record;
    } catch (IOException e) {
      throw new IllegalStateException("Failed to deserialize SSE head", e);
    }
  }

  /** 按记录语义选择帧类型并编码 */
  public static Packet toResponsePacket(final long sessionId, final HttpResponseRecord response) {
    if (!response.isSse()) {
      return Packet.response(sessionId, serializeResponse(response));
    }
    if (response.isSseEnd()) {
      return Packet.sseEnd(sessionId);
    }
    if (response.headers() != null) {
      return Packet.sseHead(sessionId, serializeSseHead(response));
    }
    final byte[] body = response.body() == null ? new byte[0] : response.body();
    return Packet.sseChunk(sessionId, body);
  }

  /** 按帧类型解码为响应记录 */
  public static HttpResponseRecord toResponseRecord(final Packet packet) {
    return switch (packet.type()) {
      case RESPONSE -> deserializeResponse(packet.payload());
      case SSE_HEAD -> deserializeSseHead(packet.payload());
      case SSE_CHUNK -> HttpResponseRecord.sseEvent(packet.payload());
      case SSE_END -> HttpResponseRecord.sseEnd();
      default ->
          throw new IllegalArgumentException("Unexpected response frame type: " + packet.type());
    };
  }

  /** 调试日志：只在小响应体且 DEBUG 打开时构造字符串 */
  private static void debugBody(final byte[] body) {
    if (body != null && body.length < DEBUG_BODY_LIMIT && log.isDebugEnabled()) {
      log.debug("deserialize response body content: {}", new String(body, StandardCharsets.UTF_8));
    }
  }

  /** 按 body 大小预估缓冲区，避免大响应反复扩容 */
  private static ByteArrayOutputStream newBuffer(final byte[] body) {
    final int bodyLength = body == null ? 0 : body.length;
    return new ByteArrayOutputStream(
        Math.max(INITIAL_BUFFER_SIZE, bodyLength + INITIAL_BUFFER_SIZE));
  }
}
