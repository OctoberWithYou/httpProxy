//! HPX3 v3 黄金测试向量（十六进制字面量）。
//!
//! 每个字面量都按 `docs/protocol.md` §3–§6 的字段布局独立推导（大端整数、`bstr` = `u16 len` +
//! 字节、`headers` = `u16 count` + 逐字段 `bstr name` + `u16 valueCount` + 逐值 `bstr value`、
//! 帧头 = `type/flags/streamId/length` 各 1/1/4/4 字节），再与实现输出逐字节比较。
//! 覆盖 §5.1/§5.2/§5.3/§6.1/§6.2/§6.3/§6.4/§6.5/§6.6/§6.7 的正例，供 WP-05 与 QA 协议探针
//! 对照使用。

use bytes::Bytes;
use httpx_proto::{
    AbortCode, AbortMsg, ClientHello, ErrorKind, Flags, Frame, FrameCodec, FrameHeader,
    FrameLimits, FrameType, HeaderField, Heartbeat, RejectCode, RequestMsg, ResponseFirst,
    ServerAuthOk, ServerReject, SseHead, TargetOutcome, TargetResultMsg, TargetScheme,
    WindowUpdate,
};

/// 去掉空白并转小写，便于把多行十六进制字面量与 `hex_dump` 输出比较。
fn compact(text: &str) -> String {
    text.chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        .to_lowercase()
}

/// 小写、无分隔的十六进制转储。
fn hex_dump(data: &[u8]) -> String {
    data.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 断言字节与十六进制字面量完全一致。
fn assert_hex(actual: &[u8], expected_hex: &str) {
    assert_eq!(hex_dump(actual), compact(expected_hex));
}

/// 编码消息 payload → 与黄金字面量比较 → 解码回原结构 → 复核 re-encode 字节一致。
fn assert_payload_roundtrip<T>(message: &T, expected_payload_hex: &str) -> Bytes
where
    T: PartialEq + std::fmt::Debug + EncodePayload,
{
    let payload = message.encode_payload().expect("golden message encodes");
    assert_hex(&payload, expected_payload_hex);
    let decoded = T::decode_payload(&payload).expect("golden payload decodes");
    assert_eq!(&decoded, message);
    let reencoded = decoded.encode_payload().expect("re-encode");
    assert_eq!(reencoded, payload);
    payload
}

/// 消息 payload 编码/解码的统一测试辅助 trait（测试内部使用）。
trait EncodePayload: Sized {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError>;
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError>;
}

impl EncodePayload for ClientHello {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        ClientHello::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        ClientHello::decode(payload)
    }
}
impl EncodePayload for ServerAuthOk {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        ServerAuthOk::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        ServerAuthOk::decode(payload)
    }
}
impl EncodePayload for ServerReject {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        ServerReject::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        ServerReject::decode(payload)
    }
}
impl EncodePayload for ResponseFirst {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        ResponseFirst::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        ResponseFirst::decode(payload)
    }
}
impl EncodePayload for SseHead {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        SseHead::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        SseHead::decode(payload)
    }
}
impl EncodePayload for AbortMsg {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        AbortMsg::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        AbortMsg::decode(payload)
    }
}
impl EncodePayload for TargetResultMsg {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        TargetResultMsg::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        TargetResultMsg::decode(payload)
    }
}
impl EncodePayload for WindowUpdate {
    fn encode_payload(&self) -> Result<Bytes, httpx_proto::ProtoError> {
        WindowUpdate::encode(self)
    }
    fn decode_payload(payload: &[u8]) -> Result<Self, httpx_proto::ProtoError> {
        WindowUpdate::decode(payload)
    }
}

/// 将 payload 包装为帧、经 `FrameCodec` 编码并核对完整帧十六进制；再解码核对往返一致。
fn assert_frame_golden(
    codec: &FrameCodec,
    typ: FrameType,
    flags: u8,
    stream_id: u32,
    payload: Bytes,
    expected_frame_hex: &str,
) -> Frame {
    let frame = Frame::new(typ, flags, stream_id, payload);
    let wire = codec.encode_frame(&frame).expect("golden frame encodes");
    assert_hex(&wire, expected_frame_hex);
    let decoded = codec.decode_frame(&wire).expect("golden frame decodes");
    assert_eq!(decoded, frame);
    frame
}

// ───────────────────────────── 帧头 ─────────────────────────────

#[test]
fn golden_frame_header_big_endian_and_boundaries() {
    let post = FrameLimits::post_auth(1024).expect("valid limits");

    // RESPONSE 末帧，streamId=2^31-1，length=196608（192 KiB 上限）：02 01 7fffffff 00030000
    let max_response =
        FrameHeader::new(FrameType::Response, Flags::END_STREAM, 0x7FFF_FFFF, 196_608);
    assert_hex(&max_response.encode(), "02 01 7fffffff 00030000");
    assert_eq!(
        FrameHeader::decode(&max_response.encode(), &post).expect("max RESPONSE header valid"),
        max_response
    );

    // RESPONSE 非末帧：02 00 00000007 00030000
    let response = FrameHeader::new(FrameType::Response, 0, 7, 196_608);
    assert_hex(&response.encode(), "02 00 00000007 00030000");
    assert_eq!(
        FrameHeader::decode(&response.encode(), &post).expect("RESPONSE header valid"),
        response
    );

    // REQUEST：streamId=0x01020304、length=0x00000102，证明 4 字节字段均为大端。
    let request = FrameHeader::new(FrameType::Request, 0, 0x0102_0304, 0x0000_0102);
    assert_hex(&request.encode(), "01 00 01020304 00000102");
    assert_eq!(
        FrameHeader::decode(&request.encode(), &post).expect("REQUEST header valid"),
        request
    );

    // 心跳：全零头 06 00 00000000 00000000（10 字节，无 payload）
    let heartbeat = FrameHeader::new(FrameType::Heartbeat, 0, 0, 0);
    assert_hex(&heartbeat.encode(), "06 00 00000000 00000000");
    assert_eq!(
        FrameHeader::decode(&heartbeat.encode(), &post).expect("HEARTBEAT header valid"),
        heartbeat
    );
}

#[test]
fn golden_frame_type_codes_and_names() {
    let table: [(FrameType, u8, &str, bool); 12] = [
        (FrameType::Request, 0x01, "REQUEST", false),
        (FrameType::Response, 0x02, "RESPONSE", false),
        (FrameType::SseHead, 0x03, "SSE_HEAD", false),
        (FrameType::SseChunk, 0x04, "SSE_CHUNK", false),
        (FrameType::SseEnd, 0x05, "SSE_END", false),
        (FrameType::Heartbeat, 0x06, "HEARTBEAT", false),
        (FrameType::Abort, 0x07, "ABORT", false),
        (FrameType::TargetResult, 0x08, "TARGET_RESULT", false),
        (FrameType::WindowUpdate, 0x09, "WINDOW_UPDATE", false),
        (FrameType::ClientHello, 0x20, "CLIENT_HELLO", true),
        (FrameType::ServerAuthOk, 0x21, "SERVER_AUTH_OK", true),
        (FrameType::ServerReject, 0x22, "SERVER_REJECT", true),
    ];
    for (typ, code, name, pre_auth) in table {
        assert_eq!(typ.as_u8(), code);
        assert_eq!(FrameType::from_u8(code), Some(typ));
        assert_eq!(FrameType::try_from(code).expect("known type"), typ);
        assert_eq!(typ.name(), name);
        assert_eq!(typ.is_pre_auth(), pre_auth);
    }
}

// ───────────────────────────── 预认证消息 ─────────────────────────────

#[test]
fn golden_client_hello() {
    let message = ClientHello {
        token: "0123456789abcdef".to_owned(),
        client_id: "qa-client".to_owned(),
    };
    let payload = assert_payload_roundtrip(
        &message,
        "48505833 0003 01
         0010 30313233343536373839616263646566
         0009 71612d636c69656e74",
    );
    let codec = FrameCodec::pre_auth();
    assert_frame_golden(
        &codec,
        FrameType::ClientHello,
        0,
        0,
        payload,
        "20 00 00000000 00000024
         48505833 0003 01
         0010 30313233343536373839616263646566
         0009 71612d636c69656e74",
    );
}

#[test]
fn golden_server_auth_ok() {
    let message = ServerAuthOk {
        conn_id: 0x0102_0304_0506_0708,
        target_scheme: TargetScheme::Https,
        target_host: "target.example.test".to_owned(),
        target_port: 8443,
        compression_level: 12,
        heartbeat_interval_seconds: 30,
        max_request_body_bytes: 1_048_576,
        target_connect_timeout_ms: 10_000,
        target_response_header_timeout_ms: 60_000,
        target_tls_insecure: false,
        initial_stream_window_bytes: 1_048_576,
        max_chunk_bytes: 65_536,
    };
    let payload = assert_payload_roundtrip(
        &message,
        "48505833 0003
         0102030405060708
         01
         0013 7461726765742e6578616d706c652e74657374
         20fb 0c
         0000001e 00100000 00002710 0000ea60 00 00100000 00010000",
    );
    let codec = FrameCodec::pre_auth();
    assert_frame_golden(
        &codec,
        FrameType::ServerAuthOk,
        0,
        0,
        payload,
        "21 00 00000000 00000040
         48505833 0003
         0102030405060708
         01
         0013 7461726765742e6578616d706c652e74657374
         20fb 0c
         0000001e 00100000 00002710 0000ea60 00 00100000 00010000",
    );
}

#[test]
fn golden_server_reject() {
    let message = ServerReject {
        code: RejectCode::AuthFailed,
        message: "token rejected".to_owned(),
    };
    let payload = assert_payload_roundtrip(&message, "02 000e 746f6b656e2072656a6563746564");
    let codec = FrameCodec::pre_auth();
    assert_frame_golden(
        &codec,
        FrameType::ServerReject,
        0,
        0,
        payload,
        "22 00 00000000 00000011
         02 000e 746f6b656e2072656a6563746564",
    );
}

// ───────────────────────────── 认证后消息 ─────────────────────────────

#[test]
fn golden_request() {
    let message = RequestMsg {
        method: "POST".to_owned(),
        raw_target: Bytes::from_static(b"/api/items?x=1&y=%2F"),
        headers: vec![
            HeaderField::single("accept", "application/json"),
            HeaderField::new(
                "x-multi",
                vec![Bytes::from_static(b"a"), Bytes::from_static(b"b")],
            ),
        ],
        body: Bytes::from_static(b"hello"),
    };
    // RequestMsg::decode 需要 maxRequestBodyBytes，因此单独编码/解码（不走通用 payload helper）。
    let payload = message.encode().expect("golden REQUEST encodes");
    assert_hex(
        &payload,
        "0004 504f5354
         0014 2f6170692f6974656d733f783d3126793d253246
         0002
           0006 616363657074 0001 0010 6170706c69636174696f6e2f6a736f6e
           0007 782d6d756c7469 0002 0001 61 0001 62
         00000005 68656c6c6f",
    );
    let decoded =
        RequestMsg::decode(&payload, 1024).expect("golden REQUEST decodes with 1024 limit");
    assert_eq!(decoded, message);
    assert_eq!(decoded.encode().expect("re-encode REQUEST"), payload);

    let codec = FrameCodec::post_auth(1024).expect("limits");
    assert_frame_golden(
        &codec,
        FrameType::Request,
        0,
        7,
        payload,
        "01 00 00000007 00000054
         0004 504f5354
         0014 2f6170692f6974656d733f783d3126793d253246
         0002
           0006 616363657074 0001 0010 6170706c69636174696f6e2f6a736f6e
           0007 782d6d756c7469 0002 0001 61 0001 62
         00000005 68656c6c6f",
    );
}

#[test]
fn golden_response_first_and_continuation() {
    let message = ResponseFirst {
        status: 200,
        headers: vec![
            HeaderField::single("content-type", "text/plain"),
            HeaderField::new(
                "x-two",
                vec![Bytes::from_static(b"1"), Bytes::from_static(b"2")],
            ),
        ],
        body_chunk: Bytes::from_static(b"body!"),
    };
    let payload = assert_payload_roundtrip(
        &message,
        "00c8
         0002
           000c 636f6e74656e742d74797065 0001 000a 746578742f706c61696e
           0005 782d74776f 0002 0001 31 0001 32
         626f647921",
    );
    let codec = FrameCodec::post_auth(1024).expect("limits");
    let first = assert_frame_golden(
        &codec,
        FrameType::Response,
        Flags::END_STREAM,
        7,
        payload,
        "02 01 00000007 00000034
         00c8
         0002
           000c 636f6e74656e742d74797065 0001 000a 746578742f706c61696e
           0005 782d74776f 0002 0001 31 0001 32
         626f647921",
    );
    assert_eq!(first.flags, Flags::END_STREAM);

    // 后续 RESPONSE 帧：纯响应体块（1..=65536 字节），flags=0。
    let continuation = assert_frame_golden(
        &codec,
        FrameType::Response,
        0,
        7,
        Bytes::from_static(b"next-chunk"),
        "02 00 00000007 0000000a 6e6578742d6368756e6b",
    );
    httpx_proto::validate_response_body_chunk(&continuation.payload)
        .expect("continuation payload is a valid body chunk");
}

#[test]
fn golden_sse_stream() {
    let codec = FrameCodec::post_auth(1024).expect("limits");

    let head = SseHead {
        status: 200,
        headers: vec![
            HeaderField::single("content-type", "text/event-stream"),
            HeaderField::single("cache-control", "no-cache"),
        ],
    };
    let head_payload = assert_payload_roundtrip(
        &head,
        "00c8
         0002
           000c 636f6e74656e742d74797065 0001 0011 746578742f6576656e742d73747265616d
           000d 63616368652d636f6e74726f6c 0001 0008 6e6f2d6361636865",
    );
    assert_frame_golden(
        &codec,
        FrameType::SseHead,
        0,
        9,
        head_payload,
        "03 00 00000009 00000042
         00c8
         0002
           000c 636f6e74656e742d74797065 0001 0011 746578742f6576656e742d73747265616d
           000d 63616368652d636f6e74726f6c 0001 0008 6e6f2d6361636865",
    );

    // SSE_CHUNK：原始字节 "data: 00\n\n"（10 字节）。
    let chunk = Bytes::from_static(b"data: 00\n\n");
    assert_hex(&chunk, "646174613a2030300a0a");
    httpx_proto::validate_sse_chunk(&chunk).expect("non-empty chunk <= 65536");
    assert_frame_golden(
        &codec,
        FrameType::SseChunk,
        0,
        9,
        chunk,
        "04 00 00000009 0000000a 646174613a2030300a0a",
    );

    // SSE_END：空 payload。
    assert_frame_golden(
        &codec,
        FrameType::SseEnd,
        0,
        9,
        Bytes::new(),
        "05 00 00000009 00000000",
    );
}

#[test]
fn golden_heartbeat_and_window_update() {
    let codec = FrameCodec::post_auth(1024).expect("limits");

    // HEARTBEAT：10 字节全零帧头后的空 payload；Heartbeat 消息编码为空字节。
    let heartbeat = Heartbeat;
    assert_eq!(Heartbeat::LEN, 0);
    assert!(heartbeat.encode().is_empty());
    assert_eq!(Heartbeat::decode(&[]).expect("empty heartbeat"), Heartbeat);
    assert_frame_golden(
        &codec,
        FrameType::Heartbeat,
        0,
        0,
        heartbeat.encode(),
        "06 00 00000000 00000000",
    );

    // WINDOW_UPDATE：increment=65536 → 00010000；streamId=9。
    let update = WindowUpdate { increment: 65_536 };
    let payload = assert_payload_roundtrip(&update, "00010000");
    assert_frame_golden(
        &codec,
        FrameType::WindowUpdate,
        0,
        9,
        payload,
        "09 00 00000009 00000004 00010000",
    );
}

#[test]
fn golden_abort() {
    let message = AbortMsg {
        code: AbortCode::TargetFailedAfterHeaders,
        message: "target reset".to_owned(),
    };
    let payload = assert_payload_roundtrip(&message, "06 000c 746172676574207265736574");
    let codec = FrameCodec::post_auth(1024).expect("limits");
    assert_frame_golden(
        &codec,
        FrameType::Abort,
        0,
        9,
        payload,
        "07 00 00000009 0000000f 06 000c 746172676574207265736574",
    );
}

#[test]
fn golden_target_result() {
    let message = TargetResultMsg {
        status: 200,
        outcome: TargetOutcome::SseCompleted,
        error_kind: ErrorKind::None,
        request_bytes: 11,
        response_bytes: 22,
        sse_events: 3,
        sse_bytes: 44,
        duration_ms: 55,
    };
    let payload = assert_payload_roundtrip(
        &message,
        "00c8 01 00
         000000000000000b
         0000000000000016
         00000003
         000000000000002c
         0000000000000037",
    );
    assert_eq!(payload.len(), TargetResultMsg::LEN);
    assert_eq!(TargetResultMsg::LEN, 40);
    let codec = FrameCodec::post_auth(1024).expect("limits");
    assert_frame_golden(
        &codec,
        FrameType::TargetResult,
        0,
        9,
        payload,
        "08 00 00000009 00000028
         00c8 01 00
         000000000000000b
         0000000000000016
         00000003
         000000000000002c
         0000000000000037",
    );
}
