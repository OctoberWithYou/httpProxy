package com.httpproxy.util;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.TypeAdapter;
import com.google.gson.stream.JsonReader;
import com.google.gson.stream.JsonToken;
import com.google.gson.stream.JsonWriter;
import com.httpproxy.pojo.HttpRequestRecord;
import com.httpproxy.pojo.HttpResponseRecord;
import com.sun.net.httpserver.Headers;
import com.sun.net.httpserver.HttpExchange;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.Base64;
import java.util.HashMap;
import lombok.extern.slf4j.Slf4j;

/**
 * HTTP 请求/响应的 JSON 编解码。
 *
 * <p>{@code byte[]} 固定以 Base64 字符串写入隧道，隧道两端因此可以原样传输二进制体。
 */
@Slf4j
public class HttpSerializer {

  private static final Gson GSON =
      new GsonBuilder().registerTypeAdapter(byte[].class, new Base64ByteArrayAdapter()).create();

  /** 调试日志中允许打印的响应体上限 */
  private static final int DEBUG_BODY_LIMIT = 500;

  private HttpSerializer() {}

  /** 将 {@link HttpExchange} 序列化为 JSON 字节数组 */
  public static byte[] serializeRequest(final HttpExchange exchange) throws IOException {
    final Headers requestHeaders = exchange.getRequestHeaders();

    // 请求体先整体读入内存，与原有实现保持一致
    final byte[] body = exchange.getRequestBody().readAllBytes();

    final HttpRequestRecord message =
        new HttpRequestRecord(
            exchange.getRequestMethod(),
            exchange.getRequestURI().toString(),
            exchange.getProtocol(),
            new HashMap<>(requestHeaders),
            body);
    return serializeRequest(message);
  }

  /** 将请求记录序列化为 JSON 字节数组 */
  public static byte[] serializeRequest(final HttpRequestRecord message) {
    final String json = GSON.toJson(message);
    log.debug("serialize request {} from server", json.length());
    return json.getBytes(StandardCharsets.UTF_8);
  }

  /** 将字节数组反序列化为请求记录 */
  public static HttpRequestRecord deserializeRequest(final byte[] data) {
    final String json = new String(data, StandardCharsets.UTF_8);
    log.debug("deserialize request length={} from server", json.length());
    final HttpRequestRecord record = GSON.fromJson(json, HttpRequestRecord.class);
    log.debug(
        "deserialize request: method={}, path={}, headers={}, bodyLen={}",
        record.method(),
        record.path(),
        record.headers(),
        record.body() != null ? record.body().length : 0);
    return record;
  }

  /** 将响应记录序列化为 JSON 字节数组 */
  public static byte[] serializeResponse(final HttpResponseRecord response) {
    final String json = GSON.toJson(response);
    log.debug("serialize response length={} from server", json.length());
    log.debug(
        "serialize response: statusCode={}, reasonPhrase={}, protocol={}, isSse={}, isSseEnd={}, headers={}, bodyLen={}",
        response.statusCode(),
        response.reasonPhrase(),
        response.protocol(),
        response.isSse(),
        response.isSseEnd(),
        response.headers(),
        response.body() != null ? response.body().length : 0);
    return json.getBytes(StandardCharsets.UTF_8);
  }

  /** 将字节数组反序列化为响应记录 */
  public static HttpResponseRecord deserializeResponse(final byte[] data) {
    final String json = new String(data, StandardCharsets.UTF_8);
    log.debug("deserialize response length={} from server", json.length());
    final HttpResponseRecord record = GSON.fromJson(json, HttpResponseRecord.class);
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
    if (record.body() != null && record.body().length < DEBUG_BODY_LIMIT) {
      log.debug(
          "deserialize response body content: {}",
          new String(record.body(), StandardCharsets.UTF_8));
    }
    return record;
  }

  /**
   * {@code byte[]} 的 Base64 编解码。
   *
   * <p>坑：Gson 2.15.0 起默认把 {@code byte[]} 序列化成 JSON 数组（如 {@code [1,2,3]}），会改变隧道
   * 报文格式并显著放大体积；这里显式注册适配器，锁定原有 Base64 字符串格式，同时兼容读取数组格式。
   */
  private static final class Base64ByteArrayAdapter extends TypeAdapter<byte[]> {

    @Override
    public void write(final JsonWriter out, final byte[] value) throws IOException {
      if (value == null) {
        out.nullValue();
        return;
      }
      out.value(Base64.getEncoder().encodeToString(value));
    }

    @Override
    public byte[] read(final JsonReader in) throws IOException {
      if (in.peek() == JsonToken.NULL) {
        in.nextNull();
        return null;
      }
      if (in.peek() == JsonToken.BEGIN_ARRAY) {
        final ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        in.beginArray();
        while (in.hasNext()) {
          buffer.write((byte) in.nextInt());
        }
        in.endArray();
        return buffer.toByteArray();
      }
      return Base64.getDecoder().decode(in.nextString());
    }
  }
}
