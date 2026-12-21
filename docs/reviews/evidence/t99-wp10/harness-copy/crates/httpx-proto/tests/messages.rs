//! 消息与基础类型（`Reader`/`Writer`/`headers`）的边界、截断与非法输入测试（WP-03）。
//!
//! 每个消息类型均覆盖：字段上下界正例、截断、超长、非法枚举/取值、非法 UTF-8（适用处）、
//! 多余字节，以及枚举映射元数据。所有非法输入必须返回 `Err(ProtoError)` 且不 panic。

use bytes::Bytes;
use httpx_proto::{
    validate_response_body_chunk, validate_sse_chunk, AbortCode, AbortMsg, ClientHello, ErrorKind,
    Frame, FrameCodec, FrameType, HeaderField, Heartbeat, ProtoError, Reader, RejectCode,
    RequestMsg, ResponseFirst, ServerAuthOk, ServerReject, SseHead, TargetOutcome, TargetResultMsg,
    TargetScheme, WindowUpdate, Writer, AUTH_METHOD_TOKEN, HELLO_MAGIC, MAX_ABORT, MAX_AUTH_OK,
    MAX_BODY_HARD_LIMIT, MAX_CHUNK, MAX_CLIENT_ID_LEN, MAX_HEADERS, MAX_HEADERS_BLOCK_LEN,
    MAX_HEADER_NAME_LEN, MAX_HEADER_VALUES, MAX_PREAUTH_HELLO, MAX_REJECT, MAX_REQUEST_OVERHEAD,
    MAX_RESPONSE_FIRST_PAYLOAD, MAX_SSE_HEAD_PAYLOAD, MAX_TARGET_HOST_LEN, MAX_TOKEN_LEN,
    MIN_MAX_REQUEST_BODY_BYTES, MIN_TOKEN_LEN, PROTOCOL_VERSION,
};

// ───────────────────────────── 通用断言辅助 ─────────────────────────────

fn assert_invalid_field(err: ProtoError, expected_field: &'static str) {
    match err {
        ProtoError::InvalidField { field, .. } => {
            assert_eq!(field, expected_field, "unexpected invalid field name");
        }
        other => panic!("expected InvalidField({expected_field}), got {other}"),
    }
}

fn assert_too_large(err: ProtoError, expected_field: &'static str, expected_max: usize) {
    match err {
        ProtoError::TooLarge { field, max, .. } => {
            assert_eq!(field, expected_field, "unexpected TooLarge field name");
            assert_eq!(max, expected_max, "unexpected TooLarge max");
        }
        other => panic!("expected TooLarge({expected_field}, max={expected_max}), got {other}"),
    }
}

fn assert_truncated(err: ProtoError) {
    assert!(
        matches!(err, ProtoError::Truncated { .. }),
        "expected Truncated, got {err}"
    );
}

fn field_text(name: &str, values: &[&str]) -> HeaderField {
    HeaderField::new(
        Bytes::copy_from_slice(name.as_bytes()),
        values
            .iter()
            .map(|value| Bytes::copy_from_slice(value.as_bytes()))
            .collect(),
    )
}

fn valid_hello() -> ClientHello {
    ClientHello {
        token: "0123456789abcdef".to_owned(),
        client_id: "qa-client".to_owned(),
    }
}

fn valid_auth_ok() -> ServerAuthOk {
    ServerAuthOk {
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
    }
}

fn valid_response_first() -> ResponseFirst {
    ResponseFirst {
        status: 200,
        headers: vec![field_text("content-type", &["text/plain"])],
        body_chunk: Bytes::from_static(b"abc"),
    }
}

fn valid_sse_head() -> SseHead {
    SseHead {
        status: 200,
        headers: vec![field_text("content-type", &["text/event-stream"])],
    }
}

// ───────────────────────────── Reader / Writer 基础类型 ─────────────────────────────

#[test]
fn reader_writer_big_endian_roundtrip_and_truncation() {
    let mut writer = Writer::new();
    assert!(writer.is_empty());
    assert_eq!(writer.len(), 0);
    writer.write_u8(0x12);
    writer.write_u16(0x3456);
    writer.write_u32(0x789A_BCDE);
    writer.write_u64(0x0102_0304_0506_0708);
    writer.write_bstr(b"hi").expect("short bstr");
    writer.write_str("ok").expect("short str");
    writer.write_bytes(&[0xFF]);
    let encoded = writer.as_slice().to_vec();
    assert_eq!(
        encoded,
        vec![
            0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07,
            0x08, 0x00, 0x02, b'h', b'i', 0x00, 0x02, b'o', b'k', 0xFF
        ]
    );
    let frozen = writer.into_bytes();
    assert_eq!(frozen.as_ref(), encoded.as_slice());

    let mut reader = Reader::new(&encoded);
    assert_eq!(reader.remaining(), encoded.len());
    assert!(!reader.is_empty());
    assert_eq!(reader.read_u8("u8").expect("u8"), 0x12);
    assert_eq!(reader.read_u16("u16").expect("u16"), 0x3456);
    assert_eq!(reader.read_u32("u32").expect("u32"), 0x789A_BCDE);
    assert_eq!(reader.read_u64("u64").expect("u64"), 0x0102_0304_0506_0708);
    assert_eq!(reader.read_bstr("bstr").expect("bstr"), b"hi");
    assert_eq!(reader.read_str("str").expect("str"), "ok");
    assert_eq!(reader.read_bytes(1, "tail").expect("tail"), &[0xFF]);
    assert_eq!(reader.remaining(), 0);
    assert!(reader.is_empty());
    assert_eq!(reader.position(), encoded.len());
    reader.finish("all").expect("fully consumed");

    // 截断：每个定长整数读取都报告准确缺口（needed = 目标宽度 - 可用字节数）。
    for (len, needed) in [(0usize, 1usize), (1, 1), (2, 2), (4, 4)] {
        let data = vec![0u8; len];
        let result = match len {
            0 => Reader::new(&data).read_u8("ctx"),
            1 => Err(Reader::new(&data)
                .read_u16("ctx")
                .expect_err("truncated u16")),
            2 => Err(Reader::new(&data)
                .read_u32("ctx")
                .expect_err("truncated u32")),
            _ => Err(Reader::new(&data)
                .read_u64("ctx")
                .expect_err("truncated u64")),
        };
        match result {
            Err(ProtoError::Truncated {
                context: "ctx",
                needed: n,
            }) => assert_eq!(n, needed),
            other => panic!("len={len}: expected Truncated({needed}), got {other:?}"),
        }
    }
    // read_bstr：声明 5 字节但只剩 2 字节 → Truncated needed=3；连长度前缀都不足 → Truncated needed=1。
    let mut reader = Reader::new(&[0x00, 0x05, b'a', b'b']);
    match reader.read_bstr("field") {
        Err(ProtoError::Truncated {
            context: "field",
            needed: 3,
        }) => {}
        other => panic!("expected bstr Truncated(3), got {other:?}"),
    }
    let mut reader = Reader::new(&[0x00]);
    match reader.read_bstr("field") {
        Err(ProtoError::Truncated {
            context: "field",
            needed: 1,
        }) => {}
        other => panic!("expected bstr length Truncated(1), got {other:?}"),
    }
    // 出错时游标不变：读取 u32 失败后仍可从原位置读 u8。
    let mut reader = Reader::new(&[0xAB, 0x01]);
    assert!(reader.read_u32("big").is_err());
    assert_eq!(reader.position(), 0);
    assert_eq!(reader.read_u8("first").expect("still at start"), 0xAB);

    // read_str 的非法 UTF-8 → InvalidUtf8{field}。
    let raw = [0x00, 0x02, 0xFF, 0xFE];
    let mut reader = Reader::new(&raw);
    assert!(matches!(
        reader.read_str("headerName"),
        Err(ProtoError::InvalidUtf8 {
            field: "headerName"
        })
    ));
    let mut reader = Reader::new(&raw);
    assert!(matches!(
        reader.read_string("headerName"),
        Err(ProtoError::InvalidUtf8 {
            field: "headerName"
        })
    ));

    // finish：有剩余字节 → TrailingBytes{context, extra}。
    match Reader::new(&[1, 2, 3]).finish("MESSAGE") {
        Err(ProtoError::TrailingBytes {
            context: "MESSAGE",
            extra: 3,
        }) => {}
        other => panic!("expected TrailingBytes(3), got {other:?}"),
    }

    // Writer::write_bstr 边界：65535 成功；65536 返回 TooLarge 且不写入任何字节。
    let mut writer = Writer::with_capacity(8);
    writer.write_u8(0xAA);
    let big = vec![b'x'; 65_535];
    writer.write_bstr(&big).expect("65535-byte bstr accepted");
    assert_eq!(writer.len(), 1 + 2 + 65_535);
    let mut writer = Writer::new();
    let too_big = vec![b'x'; 65_536];
    assert_too_large(
        writer
            .write_bstr(&too_big)
            .expect_err("65536-byte bstr rejected"),
        "bstr",
        65_535,
    );
    assert!(
        writer.is_empty(),
        "failed write_bstr must not write a length prefix"
    );
    assert!(Writer::default().is_empty());
}

// ───────────────────────────── 头部块 headers ─────────────────────────────

#[test]
fn header_block_roundtrip_preserves_raw_bytes_and_multi_values() {
    let headers = vec![
        HeaderField::single("X-Keep-Case", Bytes::from_static(b"Value  with  spaces")),
        HeaderField::new(
            "x-multi",
            vec![
                Bytes::new(),
                Bytes::from_static(b"a"),
                Bytes::from_static(b"b"),
            ],
        ),
        // 值按原始字节透传（可含非 UTF-8 字节），名称/值保持不规范化。
        HeaderField::single("x-binary", Bytes::from_static(&[0x80, 0xFF, 0x01])),
    ];
    let mut writer = Writer::new();
    writer.write_headers(&headers).expect("valid headers");
    let raw = writer.into_bytes();
    let mut reader = Reader::new(&raw);
    let decoded = reader.read_headers("headers").expect("decode headers");
    assert_eq!(decoded, headers);
    assert!(reader.is_empty());

    // 空头部块编码为 u16 count = 0（2 字节 00 00）。
    let mut writer = Writer::new();
    writer.write_headers(&[]).expect("empty headers");
    assert_eq!(writer.as_slice(), &[0x00, 0x00]);
    let mut reader = Reader::new(&[0x00, 0x00]);
    assert_eq!(
        reader.read_headers("headers").expect("empty block"),
        Vec::new()
    );
}

#[test]
fn header_block_encode_boundaries_and_invalid_content() {
    // 条数上界：512 条最小合法字段可编码；513 条 → TooLarge(headers count, max 512)。
    let minimal = |index: usize| HeaderField::single(format!("h{index}"), Bytes::new());
    let max_headers: Vec<HeaderField> = (0..MAX_HEADERS).map(minimal).collect();
    let mut writer = Writer::new();
    writer
        .write_headers(&max_headers)
        .expect("512 headers accepted");
    let mut reader = Reader::new(writer.as_slice());
    assert_eq!(
        reader
            .read_headers("headers")
            .expect("512 headers decode")
            .len(),
        MAX_HEADERS
    );
    let too_many: Vec<HeaderField> = (0..=MAX_HEADERS).map(minimal).collect();
    let mut writer = Writer::new();
    writer.write_u8(0xAA);
    assert_too_large(
        writer
            .write_headers(&too_many)
            .expect_err("513 headers rejected"),
        "headers count",
        MAX_HEADERS,
    );
    assert_eq!(
        writer.as_slice(),
        &[0xAA],
        "failed write_headers leaves buffer unchanged"
    );

    // 名称：空 / 256 通过 / 257 超限 / 禁用字符 NUL CR LF 冒号。
    let mut writer = Writer::new();
    assert_invalid_field(
        writer
            .write_headers(&[HeaderField::single("", "v")])
            .expect_err("empty name"),
        "header name",
    );
    assert!(writer.is_empty());
    let name_256 = vec![b'a'; MAX_HEADER_NAME_LEN];
    let mut writer = Writer::new();
    writer
        .write_headers(&[HeaderField::new(
            name_256.clone(),
            vec![Bytes::from_static(b"v")],
        )])
        .expect("256-byte name accepted");
    let mut reader = Reader::new(writer.as_slice());
    assert_eq!(
        reader
            .read_headers("headers")
            .expect("decode 256-byte name")[0]
            .name,
        name_256
    );
    let name_257 = vec![b'a'; MAX_HEADER_NAME_LEN + 1];
    let mut writer = Writer::new();
    assert_too_large(
        writer
            .write_headers(&[HeaderField::new(name_257, vec![Bytes::from_static(b"v")])])
            .expect_err("257-byte name rejected"),
        "header name",
        MAX_HEADER_NAME_LEN,
    );
    for bad_name in [
        Bytes::from_static(b"bad\0name"),
        Bytes::from_static(b"bad\rname"),
        Bytes::from_static(b"bad\nname"),
        Bytes::from_static(b"bad:name"),
    ] {
        let mut writer = Writer::new();
        assert_invalid_field(
            writer
                .write_headers(&[HeaderField::new(
                    bad_name.clone(),
                    vec![Bytes::from_static(b"v")],
                )])
                .expect_err("forbidden name byte"),
            "header name",
        );
        assert!(writer.is_empty());
    }

    // 值数量：1..=64；0 个 → InvalidField(header values)；65 个 → TooLarge(header valueCount, max 64)。
    let mut writer = Writer::new();
    assert_invalid_field(
        writer
            .write_headers(&[HeaderField::new("x-empty", Vec::new())])
            .expect_err("zero values"),
        "header values",
    );
    let values_64: Vec<Bytes> = (0..MAX_HEADER_VALUES)
        .map(|index| Bytes::from(format!("v{index}")))
        .collect();
    let mut writer = Writer::new();
    writer
        .write_headers(&[HeaderField::new("x-many", values_64.clone())])
        .expect("64 values accepted");
    let mut reader = Reader::new(writer.as_slice());
    assert_eq!(
        reader.read_headers("headers").expect("decode 64 values")[0].values,
        values_64
    );
    let values_65: Vec<Bytes> = (0..=MAX_HEADER_VALUES).map(|_| Bytes::new()).collect();
    let mut writer = Writer::new();
    assert_too_large(
        writer
            .write_headers(&[HeaderField::new("x-too-many", values_65)])
            .expect_err("65 values rejected"),
        "header valueCount",
        MAX_HEADER_VALUES,
    );

    // 单个值：65535 字节本身合法，但加上块头后超过 65535 → headers block 错误。
    let mut writer = Writer::new();
    let huge_value = vec![b'v'; 65_535];
    assert_too_large(
        writer
            .write_headers(&[HeaderField::single("x", huge_value)])
            .expect_err("oversized header block"),
        "headers block",
        MAX_HEADERS_BLOCK_LEN,
    );
    // 精确块边界：2(count) + (2+1)(name "a") + 2(valueCount) + (2+len)(value) = 9 + len。
    // len=65526 → 65535 恰好通过；len=65527 → 65536 超限。
    let mut writer = Writer::new();
    writer
        .write_headers(&[HeaderField::single("a", vec![b'v'; 65_526])])
        .expect("block of exactly 65535 bytes accepted");
    assert_eq!(writer.len(), MAX_HEADERS_BLOCK_LEN);
    let mut reader = Reader::new(writer.as_slice());
    assert_eq!(
        reader.read_headers("headers").expect("decode max block")[0].values[0].len(),
        65_526
    );
    let mut writer = Writer::new();
    assert_too_large(
        writer
            .write_headers(&[HeaderField::single("a", vec![b'v'; 65_527])])
            .expect_err("block of 65536 bytes rejected"),
        "headers block",
        MAX_HEADERS_BLOCK_LEN,
    );
    assert!(
        writer.is_empty(),
        "failed write_headers must not write a length prefix"
    );

    // 值中的禁用字节 CR/LF/NUL。
    for bad_value in [
        Bytes::from_static(b"bad\rvalue"),
        Bytes::from_static(b"bad\nvalue"),
        Bytes::from_static(b"bad\0value"),
    ] {
        let mut writer = Writer::new();
        assert_invalid_field(
            writer
                .write_headers(&[HeaderField::new("x", vec![bad_value])])
                .expect_err("forbidden value byte"),
            "header value",
        );
        assert!(writer.is_empty());
    }
}

#[test]
fn header_block_decode_rejects_limits_and_bad_content() {
    // count 513 → TooLarge(headers count, max 512)。
    let mut raw = Writer::new();
    raw.write_u16(513);
    let mut reader = Reader::new(raw.as_slice());
    assert_too_large(
        reader.read_headers("headers").expect_err("count 513"),
        "headers count",
        512,
    );

    // 空名称 → InvalidField(header name)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"").expect("empty name bytes");
    raw.write_u16(1);
    raw.write_bstr(b"v").expect("value");
    let mut reader = Reader::new(raw.as_slice());
    assert_invalid_field(
        reader.read_headers("headers").expect_err("empty name"),
        "header name",
    );

    // 名称 257 字节 → TooLarge(header name, max 256)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(&vec![b'a'; 257]).expect("257-byte name");
    raw.write_u16(1);
    raw.write_bstr(b"v").expect("value");
    let mut reader = Reader::new(raw.as_slice());
    assert_too_large(
        reader.read_headers("headers").expect_err("long name"),
        "header name",
        256,
    );

    // 名称含冒号 → InvalidField(header name)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"bad:name").expect("name");
    raw.write_u16(1);
    raw.write_bstr(b"v").expect("value");
    let mut reader = Reader::new(raw.as_slice());
    assert_invalid_field(
        reader.read_headers("headers").expect_err("colon name"),
        "header name",
    );

    // valueCount=0 → InvalidField(header values)；65 → TooLarge(header valueCount, max 64)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"x").expect("name");
    raw.write_u16(0);
    let mut reader = Reader::new(raw.as_slice());
    assert_invalid_field(
        reader.read_headers("headers").expect_err("zero values"),
        "header values",
    );

    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"x").expect("name");
    raw.write_u16(65);
    let mut reader = Reader::new(raw.as_slice());
    assert_too_large(
        reader.read_headers("headers").expect_err("65 values"),
        "header valueCount",
        64,
    );

    // 值含 CR → InvalidField(header value)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"x").expect("name");
    raw.write_u16(1);
    raw.write_bstr(b"bad\rvalue").expect("value");
    let mut reader = Reader::new(raw.as_slice());
    assert_invalid_field(
        reader.read_headers("headers").expect_err("CR in value"),
        "header value",
    );

    // 值含 NUL → InvalidField(header value)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"x").expect("name");
    raw.write_u16(1);
    raw.write_bstr(b"bad\0value").expect("value");
    let mut reader = Reader::new(raw.as_slice());
    assert_invalid_field(
        reader.read_headers("headers").expect_err("NUL in value"),
        "header value",
    );

    // 整块编码长度 65536（value len 65527，加上 9 字节块开销）→ TooLarge(headers block, max 65535)。
    let mut raw = Writer::new();
    raw.write_u16(1);
    raw.write_bstr(b"a").expect("name");
    raw.write_u16(1);
    raw.write_u16(65_527);
    raw.write_bytes(&vec![b'v'; 65_527]);
    let mut reader = Reader::new(raw.as_slice());
    assert_too_large(
        reader
            .read_headers("headers")
            .expect_err("oversized decoded block"),
        "headers block",
        65_535,
    );

    // 截断：声明 1 条字段但只有 count → Truncated；名称长度声明超过剩余 → Truncated。
    let mut reader = Reader::new(&[0x00, 0x01]);
    assert_truncated(reader.read_headers("headers").expect_err("missing field"));
    let mut reader = Reader::new(&[0x00, 0x01, 0x00, 0x05, b'a']);
    assert_truncated(reader.read_headers("headers").expect_err("short name"));

    // read_headers 只消费头部块；后续字节留给调用方（finish 报 TrailingBytes）。
    let mut raw = Writer::new();
    raw.write_headers(&[field_text("x", &["y"])])
        .expect("headers");
    raw.write_u8(0xEE);
    let mut reader = Reader::new(raw.as_slice());
    assert_eq!(reader.read_headers("MESSAGE").expect("headers").len(), 1);
    assert_eq!(reader.remaining(), 1);
    assert!(matches!(
        reader.finish("MESSAGE"),
        Err(ProtoError::TrailingBytes {
            context: "MESSAGE",
            extra: 1
        })
    ));
}

// ───────────────────────────── CLIENT_HELLO ─────────────────────────────

/// 手工构造 CLIENT_HELLO payload（允许 token/clientId 为任意原始字节以测试 UTF-8 校验）。
fn raw_hello(token: &[u8], client_id: &[u8]) -> Vec<u8> {
    let mut writer = Writer::new();
    writer.write_bytes(&HELLO_MAGIC);
    writer.write_u16(PROTOCOL_VERSION);
    writer.write_u8(AUTH_METHOD_TOKEN);
    writer.write_bstr(token).expect("token fits bstr");
    writer.write_bstr(client_id).expect("clientId fits bstr");
    writer.as_slice().to_vec()
}

#[test]
fn client_hello_boundaries_and_field_errors() {
    // token 16..=128 字节；clientId 0..=64 字节。
    for token_len in [MIN_TOKEN_LEN, MAX_TOKEN_LEN] {
        let token = "t".repeat(token_len);
        let client_id = "c".repeat(MAX_CLIENT_ID_LEN);
        let hello = ClientHello { token, client_id };
        let payload = hello.encode().expect("boundary hello encodes");
        assert!(payload.len() <= MAX_PREAUTH_HELLO);
        assert_eq!(
            ClientHello::decode(&payload).expect("boundary hello decodes"),
            hello
        );
    }
    // 空 clientId 允许。
    let hello = ClientHello {
        token: "0123456789abcdef".to_owned(),
        client_id: String::new(),
    };
    let payload = hello.encode().expect("empty clientId ok");
    assert_eq!(ClientHello::decode(&payload).expect("decode"), hello);
    // 非 ASCII UTF-8 按字节计长：6 个汉字 = 18 字节 token（处于 16..=128 内，合法）。
    let hello = ClientHello {
        token: "令牌令牌令牌".to_owned(),
        client_id: "客户端".to_owned(),
    };
    assert_eq!(hello.token.len(), 18);
    let payload = hello.encode().expect("UTF-8 token ok");
    assert_eq!(ClientHello::decode(&payload).expect("decode"), hello);

    // 编码侧：token 15/129 → InvalidField(token)；clientId 65 → TooLarge(clientId, max 64)。
    for bad_len in [0usize, 1, MIN_TOKEN_LEN - 1, MAX_TOKEN_LEN + 1, 300] {
        let hello = ClientHello {
            token: "t".repeat(bad_len),
            client_id: String::new(),
        };
        assert_invalid_field(hello.encode().expect_err("bad token length"), "token");
    }
    let hello = ClientHello {
        token: "t".repeat(16),
        client_id: "c".repeat(65),
    };
    assert_too_large(hello.encode().expect_err("long clientId"), "clientId", 64);

    // 解码侧：token 15/129 → InvalidField(token)；clientId 65 → TooLarge(clientId)。
    for bad_len in [0usize, 15, 129, 300] {
        let raw = raw_hello(&vec![b't'; bad_len], b"");
        assert_invalid_field(
            ClientHello::decode(&raw).expect_err("bad token length"),
            "token",
        );
    }
    let raw = raw_hello(&[b't'; 16], &[b'c'; 65]);
    assert_too_large(
        ClientHello::decode(&raw).expect_err("long clientId"),
        "clientId",
        64,
    );

    // magic 非法 → InvalidMagic{found}。
    let mut raw = raw_hello(b"0123456789abcdef", b"");
    raw[0..4].copy_from_slice(b"HPX2");
    match ClientHello::decode(&raw) {
        Err(ProtoError::InvalidMagic { found }) => assert_eq!(&found, b"HPX2"),
        other => panic!("expected InvalidMagic, got {other:?}"),
    }
    // version 2/4 → UnsupportedVersion{found}。
    for version in [0u16, 2, 4, 0xFFFF] {
        let mut raw = raw_hello(b"0123456789abcdef", b"");
        raw[4..6].copy_from_slice(&version.to_be_bytes());
        match ClientHello::decode(&raw) {
            Err(ProtoError::UnsupportedVersion { found }) => assert_eq!(found, version),
            other => panic!("version {version}: expected UnsupportedVersion, got {other:?}"),
        }
    }
    // authMethod 0/2 → UnsupportedAuthMethod{found}。
    for method in [0u8, 2, 0xFF] {
        let mut raw = raw_hello(b"0123456789abcdef", b"");
        raw[6] = method;
        match ClientHello::decode(&raw) {
            Err(ProtoError::UnsupportedAuthMethod { found }) => assert_eq!(found, method),
            other => panic!("method {method}: expected UnsupportedAuthMethod, got {other:?}"),
        }
    }
    // 非法 UTF-8：token / clientId。
    let raw = raw_hello(&[0xFF; 16], b"");
    assert!(matches!(
        ClientHello::decode(&raw),
        Err(ProtoError::InvalidUtf8 { field: "token" })
    ));
    let raw = raw_hello(b"0123456789abcdef", &[0xFF, 0xFE]);
    assert!(matches!(
        ClientHello::decode(&raw),
        Err(ProtoError::InvalidUtf8 { field: "clientId" })
    ));
    // 多余字节 → TrailingBytes(CLIENT_HELLO)。
    let mut raw = raw_hello(b"0123456789abcdef", b"qa");
    raw.push(0);
    assert!(matches!(
        ClientHello::decode(&raw),
        Err(ProtoError::TrailingBytes {
            context: "CLIENT_HELLO",
            extra: 1
        })
    ));
    // payload > 512 → 解析前 TooLarge。
    let oversized = vec![0u8; MAX_PREAUTH_HELLO + 1];
    assert_too_large(
        ClientHello::decode(&oversized).expect_err("oversized hello"),
        "CLIENT_HELLO payload",
        512,
    );
    let limit = vec![0u8; MAX_PREAUTH_HELLO];
    assert!(
        ClientHello::decode(&limit).is_err(),
        "512-byte zeros pass length gate then fail magic"
    );
    // 所有真前缀（截断）都必须报错。
    let payload = valid_hello().encode().expect("hello");
    for cut in 0..payload.len() {
        assert!(
            ClientHello::decode(&payload[..cut]).is_err(),
            "prefix len {cut} must fail"
        );
    }
}

// ───────────────────────────── SERVER_AUTH_OK ─────────────────────────────

/// SERVER_AUTH_OK 编码中各字段的起始偏移（host 长度 L）：返回 (port, comp, heartbeat, maxBody,
/// connectTimeout, responseTimeout, insecure)；window = insecure+1，chunk = insecure+5。
fn auth_ok_offsets(host_len: usize) -> (usize, usize, usize, usize, usize, usize, usize) {
    let base = 17 + host_len;
    (
        base,
        base + 2,
        base + 3,
        base + 7,
        base + 11,
        base + 15,
        base + 19,
    )
}

#[test]
fn server_auth_ok_boundaries_and_roundtrip() {
    // 最小边界值。
    let min = ServerAuthOk {
        conn_id: 0,
        target_scheme: TargetScheme::Http,
        target_host: "a".to_owned(),
        target_port: 1,
        compression_level: 1,
        heartbeat_interval_seconds: 1,
        max_request_body_bytes: MIN_MAX_REQUEST_BODY_BYTES,
        target_connect_timeout_ms: 100,
        target_response_header_timeout_ms: 100,
        target_tls_insecure: false,
        initial_stream_window_bytes: 1_048_576,
        max_chunk_bytes: 65_536,
    };
    let payload = min.encode().expect("min auth ok");
    assert_eq!(ServerAuthOk::decode(&payload).expect("decode min"), min);
    assert!(payload.len() < MAX_AUTH_OK);

    // 最大边界值：host 253、端口 65535、压缩 22、心跳 3600、maxBody 1 GiB、超时上限。
    let max = ServerAuthOk {
        conn_id: u64::MAX,
        target_scheme: TargetScheme::Https,
        target_host: "h".repeat(MAX_TARGET_HOST_LEN),
        target_port: 65_535,
        compression_level: 22,
        heartbeat_interval_seconds: 3_600,
        max_request_body_bytes: MAX_BODY_HARD_LIMIT as u32,
        target_connect_timeout_ms: 600_000,
        target_response_header_timeout_ms: 3_600_000,
        target_tls_insecure: true,
        initial_stream_window_bytes: 1_048_576,
        max_chunk_bytes: 65_536,
    };
    let payload = max.encode().expect("max auth ok");
    assert_eq!(payload.len(), 45 + MAX_TARGET_HOST_LEN);
    assert!(payload.len() <= MAX_AUTH_OK);
    let decoded = ServerAuthOk::decode(&payload).expect("decode max");
    assert_eq!(decoded, max);
    assert!(decoded.target_tls_insecure);

    // 所有压缩级别 1..=22 与心跳上下界之外的值在 encode 被拒。
    assert_eq!(TargetScheme::Http.as_u8(), 0);
    assert_eq!(TargetScheme::Https.as_u8(), 1);
    assert_eq!(TargetScheme::Http.name(), "http");
    assert_eq!(TargetScheme::Https.name(), "https");
    assert_eq!(TargetScheme::try_from(0).expect("http"), TargetScheme::Http);
    assert_eq!(
        TargetScheme::try_from(1).expect("https"),
        TargetScheme::Https
    );
    assert_invalid_field(
        TargetScheme::try_from(2).expect_err("scheme 2"),
        "targetScheme",
    );
    assert_invalid_field(
        TargetScheme::try_from(255).expect_err("scheme 255"),
        "targetScheme",
    );
}

#[test]
fn server_auth_ok_encode_rejects_out_of_range_fields() {
    type Mutation = fn(&mut ServerAuthOk);
    let cases: &[(Mutation, &'static str)] = &[
        (|m| m.target_host.clear(), "targetHost"),
        (
            |m| m.target_host = "h".repeat(MAX_TARGET_HOST_LEN + 1),
            "targetHost",
        ),
        (|m| m.target_port = 0, "targetPort"),
        (|m| m.compression_level = 0, "compressionLevel"),
        (|m| m.compression_level = 23, "compressionLevel"),
        (
            |m| m.heartbeat_interval_seconds = 0,
            "heartbeatIntervalSeconds",
        ),
        (
            |m| m.heartbeat_interval_seconds = 3_601,
            "heartbeatIntervalSeconds",
        ),
        (|m| m.max_request_body_bytes = 1023, "maxRequestBodyBytes"),
        (
            |m| m.max_request_body_bytes = 1_073_741_825,
            "maxRequestBodyBytes",
        ),
        (
            |m| m.target_connect_timeout_ms = 99,
            "targetConnectTimeoutMs",
        ),
        (
            |m| m.target_connect_timeout_ms = 600_001,
            "targetConnectTimeoutMs",
        ),
        (
            |m| m.target_response_header_timeout_ms = 99,
            "targetResponseHeaderTimeoutMs",
        ),
        (
            |m| m.target_response_header_timeout_ms = 3_600_001,
            "targetResponseHeaderTimeoutMs",
        ),
        (
            |m| m.initial_stream_window_bytes = 1_048_575,
            "initialStreamWindowBytes",
        ),
        (
            |m| m.initial_stream_window_bytes = 1_048_577,
            "initialStreamWindowBytes",
        ),
        (|m| m.max_chunk_bytes = 65_535, "maxChunkBytes"),
        (|m| m.max_chunk_bytes = 65_537, "maxChunkBytes"),
    ];
    for (mutate, expected_field) in cases {
        let mut message = valid_auth_ok();
        mutate(&mut message);
        let err = message
            .encode()
            .expect_err("invalid AUTH_OK field must fail encode");
        match err {
            ProtoError::InvalidField { field, .. } | ProtoError::TooLarge { field, .. } => {
                assert_eq!(field, *expected_field);
            }
            other => panic!("{expected_field}: unexpected error {other}"),
        }
    }
}

#[test]
fn server_auth_ok_decode_rejects_invalid_raw_fields() {
    let base_ok = valid_auth_ok();
    let host_len = base_ok.target_host.len();
    let valid = base_ok.encode().expect("valid AUTH_OK");
    let (port_off, comp_off, heartbeat_off, max_body_off, connect_off, resp_off, insecure_off) =
        auth_ok_offsets(host_len);
    assert_eq!((port_off, comp_off, insecure_off), (36, 38, 55));
    assert_eq!(valid.len(), 64);

    // 偏移/取值辅助：直接把指定位置的字节改成新值后解码。
    let decode_with = |offset: usize, bytes: &[u8]| {
        let mut raw = valid.to_vec();
        raw[offset..offset + bytes.len()].copy_from_slice(bytes);
        ServerAuthOk::decode(&raw)
    };

    // magic / version。
    let mut raw = valid.to_vec();
    raw[0..4].copy_from_slice(b"HPX2");
    assert!(matches!(
        ServerAuthOk::decode(&raw),
        Err(ProtoError::InvalidMagic { .. })
    ));
    for bad_version in [2u16, 4] {
        let mut raw = valid.to_vec();
        raw[4..6].copy_from_slice(&bad_version.to_be_bytes());
        assert!(
            matches!(ServerAuthOk::decode(&raw), Err(ProtoError::UnsupportedVersion { found }) if found == bad_version)
        );
    }
    // targetScheme（偏移 14）。
    let err = decode_with(14, &[2]).expect_err("scheme 2");
    assert_invalid_field(err, "targetScheme");
    // 非法 UTF-8 targetHost（把主机首字节改成 0xFF）。
    let err = decode_with(17, &[0xFF]).expect_err("bad targetHost utf8");
    assert!(matches!(
        err,
        ProtoError::InvalidUtf8 {
            field: "targetHost"
        }
    ));
    // targetHost 为空：把长度字段改为 0 并移除主机字节（重建 payload）。
    let mut raw = valid.to_vec();
    raw[15..17].copy_from_slice(&[0, 0]);
    raw.drain(17..17 + host_len);
    assert_invalid_field(
        ServerAuthOk::decode(&raw).expect_err("empty host"),
        "targetHost",
    );
    // targetHost 254 字节：把主机扩展为 254 字节（其余字段右移）。
    let mut raw = valid.to_vec();
    raw[15..17].copy_from_slice(&(254u16).to_be_bytes());
    raw.splice(17..17 + host_len, std::iter::repeat_n(b'h', 254));
    assert_too_large(
        ServerAuthOk::decode(&raw).expect_err("254-byte host"),
        "targetHost",
        MAX_TARGET_HOST_LEN,
    );

    // targetPort = 0。
    assert_invalid_field(
        decode_with(port_off, &[0, 0]).expect_err("port 0"),
        "targetPort",
    );
    // compressionLevel 0 / 23。
    assert_invalid_field(
        decode_with(comp_off, &[0]).expect_err("compression 0"),
        "compressionLevel",
    );
    assert_invalid_field(
        decode_with(comp_off, &[23]).expect_err("compression 23"),
        "compressionLevel",
    );
    // heartbeat 0 / 3601。
    assert_invalid_field(
        decode_with(heartbeat_off, &[0, 0, 0, 0]).expect_err("heartbeat 0"),
        "heartbeatIntervalSeconds",
    );
    assert_invalid_field(
        decode_with(heartbeat_off, &3_601u32.to_be_bytes()).expect_err("heartbeat 3601"),
        "heartbeatIntervalSeconds",
    );
    // maxRequestBodyBytes 1023 / 1 GiB+1。
    assert_invalid_field(
        decode_with(max_body_off, &1023u32.to_be_bytes()).expect_err("maxBody 1023"),
        "maxRequestBodyBytes",
    );
    assert_invalid_field(
        decode_with(max_body_off, &1_073_741_825u32.to_be_bytes()).expect_err("maxBody > 1GiB"),
        "maxRequestBodyBytes",
    );
    // connectTimeout 99 / 600001；responseTimeout 99 / 3600001。
    assert_invalid_field(
        decode_with(connect_off, &99u32.to_be_bytes()).expect_err("connect 99"),
        "targetConnectTimeoutMs",
    );
    assert_invalid_field(
        decode_with(connect_off, &600_001u32.to_be_bytes()).expect_err("connect 600001"),
        "targetConnectTimeoutMs",
    );
    assert_invalid_field(
        decode_with(resp_off, &99u32.to_be_bytes()).expect_err("resp 99"),
        "targetResponseHeaderTimeoutMs",
    );
    assert_invalid_field(
        decode_with(resp_off, &3_600_001u32.to_be_bytes()).expect_err("resp 3600001"),
        "targetResponseHeaderTimeoutMs",
    );
    // targetTlsInsecure 2。
    assert_invalid_field(
        decode_with(insecure_off, &[2]).expect_err("insecure 2"),
        "targetTlsInsecure",
    );
    // initialStreamWindowBytes / maxChunkBytes 非 v1 固定值。
    assert_invalid_field(
        decode_with(insecure_off + 1, &1_048_575u32.to_be_bytes()).expect_err("window != 1MiB"),
        "initialStreamWindowBytes",
    );
    assert_invalid_field(
        decode_with(insecure_off + 5, &65_535u32.to_be_bytes()).expect_err("chunk != 64KiB"),
        "maxChunkBytes",
    );
    // 多余字节 / 截断 / 超长 payload。
    let mut trailing = valid.to_vec();
    trailing.push(0);
    assert!(matches!(
        ServerAuthOk::decode(&trailing),
        Err(ProtoError::TrailingBytes {
            context: "SERVER_AUTH_OK",
            extra: 1
        })
    ));
    for cut in 0..valid.len() {
        assert!(
            ServerAuthOk::decode(&valid[..cut]).is_err(),
            "prefix len {cut} must fail"
        );
    }
    let oversized = vec![0u8; MAX_AUTH_OK + 1];
    assert_too_large(
        ServerAuthOk::decode(&oversized).expect_err("oversized auth ok"),
        "SERVER_AUTH_OK payload",
        1024,
    );
}

// ───────────────────────────── SERVER_REJECT ─────────────────────────────

#[test]
fn server_reject_boundaries_codes_and_errors() {
    let expected = [
        (RejectCode::BadVersion, 1u8, "BAD_VERSION", Some(1u8)),
        (RejectCode::AuthFailed, 2, "AUTH_FAILED", Some(2)),
        (
            RejectCode::InstanceUnavailable,
            3,
            "INSTANCE_UNAVAILABLE",
            None,
        ),
        (RejectCode::ProtocolError, 4, "PROTOCOL_ERROR", Some(1)),
        (RejectCode::Internal, 5, "INTERNAL", Some(1)),
    ];
    for (code, raw, name, exit) in expected {
        assert_eq!(code.as_u8(), raw);
        assert_eq!(code.name(), name);
        assert_eq!(code.client_exit_code(), exit);
        assert_eq!(RejectCode::try_from(raw).expect("known reject code"), code);
        let message = ServerReject {
            code,
            message: format!("reason-{raw}"),
        };
        let payload = message.encode().expect("encode reject");
        assert_eq!(
            ServerReject::decode(&payload).expect("decode reject"),
            message
        );
    }
    for bad in [0u8, 6, 7, 255] {
        assert_invalid_field(
            RejectCode::try_from(bad).expect_err("unknown reject code"),
            "code",
        );
        let raw = [bad, 0x00, 0x00];
        assert_invalid_field(
            ServerReject::decode(&raw).expect_err("raw bad reject code"),
            "code",
        );
    }

    // message 0..=256 字节。
    let empty = ServerReject {
        code: RejectCode::Internal,
        message: String::new(),
    };
    let payload = empty.encode().expect("empty message");
    assert_eq!(payload.as_ref(), &[5, 0, 0]);
    assert_eq!(ServerReject::decode(&payload).expect("decode empty"), empty);
    let long = ServerReject {
        code: RejectCode::ProtocolError,
        message: "m".repeat(256),
    };
    let payload = long.encode().expect("256-byte message");
    assert_eq!(payload.len(), 3 + 256);
    assert_eq!(ServerReject::decode(&payload).expect("decode 256"), long);
    let too_long = ServerReject {
        code: RejectCode::ProtocolError,
        message: "m".repeat(257),
    };
    assert_too_large(
        too_long.encode().expect_err("257-byte message"),
        "message",
        256,
    );
    // 解码方：message 257 字节（payload 260 ≤ 512）在字段层被拒。
    let mut raw = Writer::new();
    raw.write_u8(4);
    raw.write_bstr(&vec![b'm'; 257]).expect("bstr 257");
    assert_too_large(
        ServerReject::decode(raw.as_slice()).expect_err("decode 257-byte message"),
        "message",
        256,
    );
    // 非法 UTF-8 message。
    let mut raw = Writer::new();
    raw.write_u8(2);
    raw.write_bstr(&[0xFF, 0xFE]).expect("invalid utf8");
    assert!(matches!(
        ServerReject::decode(raw.as_slice()),
        Err(ProtoError::InvalidUtf8 { field: "message" })
    ));
    // 多余字节。
    let mut trailing = ServerReject {
        code: RejectCode::AuthFailed,
        message: "no".to_owned(),
    }
    .encode()
    .expect("encode")
    .to_vec();
    trailing.push(0);
    assert!(matches!(
        ServerReject::decode(&trailing),
        Err(ProtoError::TrailingBytes {
            context: "SERVER_REJECT",
            extra: 1
        })
    ));
    // 截断：空 payload 以及有效 payload 的全部真前缀。
    assert_truncated(ServerReject::decode(&[]).expect_err("empty reject"));
    let valid = ServerReject {
        code: RejectCode::AuthFailed,
        message: "token rejected".to_owned(),
    }
    .encode()
    .expect("valid reject");
    for cut in 0..valid.len() {
        assert!(
            ServerReject::decode(&valid[..cut]).is_err(),
            "prefix len {cut} must fail"
        );
    }
    // payload > 512 → 解析前 TooLarge。
    let oversized = vec![0u8; MAX_REJECT + 1];
    assert_too_large(
        ServerReject::decode(&oversized).expect_err("oversized reject"),
        "SERVER_REJECT payload",
        512,
    );
}

// ───────────────────────────── REQUEST ─────────────────────────────

#[test]
fn request_roundtrip_all_methods_and_boundary_fields() {
    // 7 个允许的方法。
    for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        let message = RequestMsg {
            method: method.to_owned(),
            raw_target: Bytes::from_static(b"/x?y=%2F..//"),
            headers: vec![field_text("x-test", &["1", "2"])],
            body: Bytes::from_static(b"payload"),
        };
        let payload = message.encode().expect("encode request");
        assert_eq!(
            RequestMsg::decode(&payload, 1024).expect("decode request"),
            message
        );
    }

    // 空 rawTarget、空 headers、空 body 均合法（是否允许由入口层决定；线缆层只做长度/语法校验）。
    let bare = RequestMsg {
        method: "GET".to_owned(),
        raw_target: Bytes::new(),
        headers: Vec::new(),
        body: Bytes::new(),
    };
    let payload = bare.encode().expect("bare request");
    assert_eq!(payload.len(), 2 + 3 + 2 + 2 + 4);
    assert_eq!(
        RequestMsg::decode(&payload, 1024).expect("decode bare"),
        bare
    );

    // rawTarget 65535 字节上限。
    let long_target = RequestMsg {
        method: "GET".to_owned(),
        raw_target: Bytes::from(vec![b'a'; 65_535]),
        headers: Vec::new(),
        body: Bytes::new(),
    };
    let payload = long_target.encode().expect("65535-byte rawTarget");
    assert!(payload.len() > 65_535);
    assert_eq!(
        RequestMsg::decode(&payload, 1024).expect("decode long target"),
        long_target
    );
    let too_long_target = RequestMsg {
        raw_target: Bytes::from(vec![b'a'; 65_536]),
        ..bare.clone()
    };
    assert_too_large(
        too_long_target.encode().expect_err("65536-byte rawTarget"),
        "rawTarget",
        65_535,
    );

    // 请求体等于 maxRequestBodyBytes 时解码成功；超过 1 字节 → bodyLen TooLarge。
    let max_body = 1024usize;
    let at_limit = RequestMsg {
        method: "POST".to_owned(),
        body: Bytes::from(vec![0x5A; max_body]),
        ..bare.clone()
    };
    let payload = at_limit.encode().expect("encode at limit");
    assert_eq!(
        RequestMsg::decode(&payload, max_body as u32).expect("decode at limit"),
        at_limit
    );
    let over_limit = RequestMsg {
        method: "POST".to_owned(),
        body: Bytes::from(vec![0x5A; max_body + 1]),
        ..bare.clone()
    };
    let payload = over_limit
        .encode()
        .expect("encode validates hard limit only");
    assert_too_large(
        RequestMsg::decode(&payload, max_body as u32).expect_err("bodyLen over connection max"),
        "bodyLen",
        max_body,
    );
    // 更大的 maxRequestBodyBytes（仍 ≤ 硬上限）允许同一 payload。
    assert_eq!(
        RequestMsg::decode(&payload, 2048).expect("decode with larger max"),
        over_limit
    );

    // 解码参数 maxRequestBodyBytes 必须位于 1024..=1 GiB。
    for bad_max in [0u32, 1, 1023, 1_073_741_825] {
        assert_invalid_field(
            RequestMsg::decode(&payload, bad_max).expect_err("bad maxRequestBodyBytes param"),
            "maxRequestBodyBytes",
        );
    }
    assert!(RequestMsg::decode(&payload, MAX_BODY_HARD_LIMIT as u32).is_ok());
}

#[test]
fn request_rejects_bad_method_headers_lengths_and_truncation() {
    let bare = RequestMsg {
        method: "GET".to_owned(),
        raw_target: Bytes::from_static(b"/"),
        headers: Vec::new(),
        body: Bytes::new(),
    };

    // 编码侧：非法方法。
    for bad_method in [
        "get", "Get", "TRACE", "CONNECT", "GET ", " GET", "", "OPTIONS2", "DEL",
    ] {
        let message = RequestMsg {
            method: bad_method.to_owned(),
            ..bare.clone()
        };
        assert_invalid_field(message.encode().expect_err("bad method"), "method");
    }
    // 编码侧：头部非法（空名称）→ 透传 header 错误，且不返回字节。
    let bad_headers = RequestMsg {
        headers: vec![HeaderField::single("", "v")],
        ..bare.clone()
    };
    assert_invalid_field(bad_headers.encode().expect_err("bad header"), "header name");

    // 解码侧：非法方法（把合法 "GET" 的 G 改成小写 g）。
    let mut payload = bare.encode().expect("encode GET").to_vec();
    assert_eq!(&payload[..5], &[0x00, 0x03, b'G', b'E', b'T']);
    payload[2] = b'g';
    assert_invalid_field(
        RequestMsg::decode(&payload, 1024).expect_err("lowercase method"),
        "method",
    );
    // 解码侧：未知 TRACE 方法。
    let mut raw = Writer::new();
    raw.write_str("TRACE").expect("method");
    raw.write_bstr(b"/").expect("target");
    raw.write_headers(&[]).expect("headers");
    raw.write_u32(0);
    assert_invalid_field(
        RequestMsg::decode(raw.as_slice(), 1024).expect_err("TRACE rejected"),
        "method",
    );

    // 解码侧：bodyLen 小于实际剩余字节 / 大于实际剩余字节 → LengthMismatch。
    let make_raw = |declared_body_len: u32, actual_body: &[u8]| {
        let mut writer = Writer::new();
        writer.write_str("POST").expect("method");
        writer.write_bstr(b"/x").expect("target");
        writer.write_headers(&[]).expect("headers");
        writer.write_u32(declared_body_len);
        writer.write_bytes(actual_body);
        writer.as_slice().to_vec()
    };
    match RequestMsg::decode(&make_raw(5, b"hi"), 1024) {
        Err(ProtoError::LengthMismatch {
            field: "REQUEST body",
            expected: 5,
            actual: 2,
        }) => {}
        other => panic!("short body: expected LengthMismatch(5,2), got {other:?}"),
    }
    match RequestMsg::decode(&make_raw(2, b"hello"), 1024) {
        Err(ProtoError::LengthMismatch {
            field: "REQUEST body",
            expected: 2,
            actual: 5,
        }) => {}
        other => panic!("extra body bytes: expected LengthMismatch(2,5), got {other:?}"),
    }
    // bodyLen 超过 maxRequestBodyBytes → TooLarge(bodyLen)，即使 payload 本身很短。
    assert_too_large(
        RequestMsg::decode(&make_raw(1025, b""), 1024).expect_err("declared bodyLen over max"),
        "bodyLen",
        1024,
    );

    // 解码侧：头部块含非法名称（冒号）→ InvalidField(header name)。
    let mut raw = Writer::new();
    raw.write_str("GET").expect("method");
    raw.write_bstr(b"/").expect("target");
    raw.write_u16(1);
    raw.write_bstr(b"bad:name").expect("name");
    raw.write_u16(1);
    raw.write_bstr(b"v").expect("value");
    raw.write_u32(0);
    assert_invalid_field(
        RequestMsg::decode(raw.as_slice(), 1024).expect_err("bad header name"),
        "header name",
    );

    // payload 超过 maxRequestBodyBytes + 256 KiB → 解析前 TooLarge(REQUEST payload)。
    let oversized = vec![0u8; 1024 + MAX_REQUEST_OVERHEAD + 1];
    assert_too_large(
        RequestMsg::decode(&oversized, 1024).expect_err("oversized REQUEST payload"),
        "REQUEST payload",
        1024 + MAX_REQUEST_OVERHEAD,
    );

    // 截断：合法 payload 的每个真前缀都应报错（Truncated 或字段层 LengthMismatch）。
    let valid = RequestMsg {
        method: "POST".to_owned(),
        raw_target: Bytes::from_static(b"/submit?x=1"),
        headers: vec![field_text("content-type", &["text/plain"])],
        body: Bytes::from_static(b"hello"),
    }
    .encode()
    .expect("valid request");
    for cut in 0..valid.len() {
        assert!(
            RequestMsg::decode(&valid[..cut], 1024).is_err(),
            "prefix len {cut} must fail"
        );
    }
    // 空 payload → Truncated（method bstr 长度缺失）。
    assert_truncated(RequestMsg::decode(&[], 1024).expect_err("empty request payload"));
}

// ───────────────────────────── RESPONSE_FIRST / SSE_HEAD ─────────────────────────────

#[test]
fn response_first_boundaries_and_invalid_inputs() {
    // status 100..=599 边界可往返。
    for status in [100u16, 204, 304, 599] {
        let message = ResponseFirst {
            status,
            headers: vec![field_text("x", &["y"])],
            body_chunk: Bytes::from_static(b"body"),
        };
        let payload = message.encode().expect("encode response first");
        assert_eq!(ResponseFirst::decode(&payload).expect("decode"), message);
    }
    for bad_status in [0u16, 1, 99, 600, 65535] {
        let message = ResponseFirst {
            status: bad_status,
            headers: Vec::new(),
            body_chunk: Bytes::new(),
        };
        assert_invalid_field(message.encode().expect_err("bad status encode"), "status");
        // 解码侧：手工构造 status + headers count 0。
        let raw = [
            bad_status.to_be_bytes()[0],
            bad_status.to_be_bytes()[1],
            0,
            0,
        ];
        assert_invalid_field(
            ResponseFirst::decode(&raw).expect_err("bad status decode"),
            "status",
        );
    }

    // bodyChunk 0 与 65536 字节可往返；65537 → TooLarge(bodyChunk, 65536)。
    let empty = ResponseFirst {
        status: 204,
        headers: Vec::new(),
        body_chunk: Bytes::new(),
    };
    let payload = empty.encode().expect("empty body");
    assert_eq!(payload.as_ref(), &[0x00, 0xCC, 0x00, 0x00]);
    assert_eq!(
        ResponseFirst::decode(&payload).expect("decode empty"),
        empty
    );
    let max_chunk = ResponseFirst {
        status: 200,
        headers: Vec::new(),
        body_chunk: Bytes::from(vec![0x42; MAX_CHUNK]),
    };
    let payload = max_chunk.encode().expect("65536-byte body chunk");
    assert_eq!(payload.len(), 2 + 2 + MAX_CHUNK);
    assert_eq!(
        ResponseFirst::decode(&payload).expect("decode max chunk"),
        max_chunk
    );
    let too_big = ResponseFirst {
        body_chunk: Bytes::from(vec![0x42; MAX_CHUNK + 1]),
        ..empty.clone()
    };
    assert_too_large(
        too_big.encode().expect_err("65537-byte body chunk"),
        "bodyChunk",
        MAX_CHUNK,
    );
    // 解码侧：200 + 空 headers + 65537 字节体 → TooLarge(bodyChunk)。
    let mut raw = vec![0x00, 0xC8, 0x00, 0x00];
    raw.extend(std::iter::repeat_n(0x42, MAX_CHUNK + 1));
    assert_too_large(
        ResponseFirst::decode(&raw).expect_err("oversized decoded body chunk"),
        "bodyChunk",
        MAX_CHUNK,
    );

    // payload > 196608 → 解析前 TooLarge(RESPONSE payload, 196608)。
    let oversized = vec![0u8; MAX_RESPONSE_FIRST_PAYLOAD + 1];
    assert_too_large(
        ResponseFirst::decode(&oversized).expect_err("oversized RESPONSE payload"),
        "RESPONSE payload",
        MAX_RESPONSE_FIRST_PAYLOAD,
    );

    // 截断：RESPONSE 首帧 payload 的尾部全部归属 bodyChunk（无长度字段），因此
    // 只有切在 headers 结束之前的真前缀才非法；切在 body 区域的前缀是合法的“更短 body”首帧。
    let valid = valid_response_first()
        .encode()
        .expect("valid response first");
    let body_start = valid.len() - valid_response_first().body_chunk.len();
    // 2 字节 status + 头部块（u16 count=1 → 2 + name(2+12) + valueCount 2 + value(2+10) = 30）。
    assert_eq!(body_start, 32);
    for cut in 0..body_start {
        assert!(
            ResponseFirst::decode(&valid[..cut]).is_err(),
            "prefix len {cut} must fail"
        );
    }
    for cut in body_start..valid.len() {
        let shortened = ResponseFirst::decode(&valid[..cut])
            .expect("prefix inside body is a valid shorter body");
        assert_eq!(shortened.status, 200);
        assert_eq!(shortened.headers, valid_response_first().headers);
        assert_eq!(shortened.body_chunk.len(), cut - body_start);
    }
    assert_truncated(ResponseFirst::decode(&[]).expect_err("empty response first"));
    assert_truncated(ResponseFirst::decode(&[0x00]).expect_err("one-byte status"));
}

#[test]
fn sse_head_boundaries_and_invalid_inputs() {
    for status in [100u16, 200, 599] {
        let message = SseHead {
            status,
            headers: vec![field_text("cache-control", &["no-cache"])],
        };
        let payload = message.encode().expect("encode SSE_HEAD");
        assert_eq!(SseHead::decode(&payload).expect("decode SSE_HEAD"), message);
    }
    for bad_status in [0u16, 99, 600] {
        let message = SseHead {
            status: bad_status,
            headers: Vec::new(),
        };
        assert_invalid_field(message.encode().expect_err("bad status encode"), "status");
        let raw = bad_status.to_be_bytes();
        assert_invalid_field(
            SseHead::decode(&[raw[0], raw[1], 0, 0]).expect_err("bad status decode"),
            "status",
        );
    }
    // 空 headers 合法。
    let bare = SseHead {
        status: 200,
        headers: Vec::new(),
    };
    let payload = bare.encode().expect("bare SSE_HEAD");
    assert_eq!(payload.as_ref(), &[0x00, 0xC8, 0x00, 0x00]);
    assert_eq!(SseHead::decode(&payload).expect("decode bare"), bare);

    // 多余字节 → TrailingBytes(SSE_HEAD)。
    let mut trailing = payload.to_vec();
    trailing.push(0);
    assert!(matches!(
        SseHead::decode(&trailing),
        Err(ProtoError::TrailingBytes {
            context: "SSE_HEAD",
            extra: 1
        })
    ));
    // payload > 131072 → TooLarge(SSE_HEAD payload, 131072)。
    let oversized = vec![0u8; MAX_SSE_HEAD_PAYLOAD + 1];
    assert_too_large(
        SseHead::decode(&oversized).expect_err("oversized SSE_HEAD"),
        "SSE_HEAD payload",
        MAX_SSE_HEAD_PAYLOAD,
    );
    // 截断。
    let valid = valid_sse_head().encode().expect("valid SSE_HEAD");
    for cut in 0..valid.len() {
        assert!(
            SseHead::decode(&valid[..cut]).is_err(),
            "prefix len {cut} must fail"
        );
    }
    assert_truncated(SseHead::decode(&[]).expect_err("empty SSE_HEAD"));
}

#[test]
fn raw_chunk_validators_enforce_1_to_65536() {
    let one = [0x11u8];
    let max = vec![0x22u8; MAX_CHUNK];
    let too_big = vec![0x33u8; MAX_CHUNK + 1];
    validate_response_body_chunk(&one).expect("1-byte response chunk valid");
    validate_response_body_chunk(&max).expect("65536-byte response chunk valid");
    assert_invalid_field(
        validate_response_body_chunk(&[]).expect_err("empty response chunk"),
        "RESPONSE bodyChunk",
    );
    assert_too_large(
        validate_response_body_chunk(&too_big).expect_err("oversized response chunk"),
        "RESPONSE bodyChunk",
        MAX_CHUNK,
    );
    validate_sse_chunk(&one).expect("1-byte SSE chunk valid");
    validate_sse_chunk(&max).expect("65536-byte SSE chunk valid");
    assert_invalid_field(
        validate_sse_chunk(&[]).expect_err("empty SSE chunk"),
        "SSE_CHUNK payload",
    );
    assert_too_large(
        validate_sse_chunk(&too_big).expect_err("oversized SSE chunk"),
        "SSE_CHUNK payload",
        MAX_CHUNK,
    );
}

// ───────────────────────────── ABORT 与枚举元数据 ─────────────────────────────

#[test]
fn abort_boundaries_and_invalid_inputs() {
    for raw in 1u8..=10 {
        let code = AbortCode::try_from(raw).expect("valid abort code");
        assert_eq!(code.as_u8(), raw);
        assert_eq!(AbortCode::from_u8(raw), Some(code));
        let message = AbortMsg {
            code,
            message: format!("diag-{raw}"),
        };
        let payload = message.encode().expect("encode abort");
        assert_eq!(AbortMsg::decode(&payload).expect("decode abort"), message);
    }
    for bad in [0u8, 11, 12, 255] {
        assert!(AbortCode::from_u8(bad).is_none());
        assert_invalid_field(
            AbortCode::try_from(bad).expect_err("invalid abort code"),
            "code",
        );
        let raw = [bad, 0x00, 0x00];
        assert_invalid_field(
            AbortMsg::decode(&raw).expect_err("raw invalid abort code"),
            "code",
        );
    }

    // message 0..=256 字节；最大 payload = 1 + 2 + 256 = 259。
    let empty = AbortMsg {
        code: AbortCode::Internal,
        message: String::new(),
    };
    let payload = empty.encode().expect("empty abort message");
    assert_eq!(payload.as_ref(), &[8, 0, 0]);
    assert_eq!(AbortMsg::decode(&payload).expect("decode empty"), empty);
    let max = AbortMsg {
        code: AbortCode::ClientShutdown,
        message: "m".repeat(256),
    };
    let payload = max.encode().expect("256-byte abort message");
    assert_eq!(payload.len(), MAX_ABORT);
    assert_eq!(
        AbortMsg::decode(&payload).expect("decode 256-byte abort"),
        max
    );

    let too_long = AbortMsg {
        code: AbortCode::Internal,
        message: "m".repeat(257),
    };
    assert_too_large(
        too_long.encode().expect_err("257-byte abort message"),
        "message",
        256,
    );
    // 解码：payload 260 字节（1 + 2 + 257）超过 ABORT 上限 259 → TooLarge(ABORT payload)。
    let mut raw = Writer::new();
    raw.write_u8(8);
    raw.write_bstr(&vec![b'm'; 257]).expect("bstr 257");
    assert_eq!(raw.len(), 260);
    assert_too_large(
        AbortMsg::decode(raw.as_slice()).expect_err("260-byte ABORT payload"),
        "ABORT payload",
        MAX_ABORT,
    );

    // 非法 UTF-8 message。
    let mut raw = Writer::new();
    raw.write_u8(1);
    raw.write_bstr(&[0xFF, 0xFE]).expect("invalid utf8");
    assert!(matches!(
        AbortMsg::decode(raw.as_slice()),
        Err(ProtoError::InvalidUtf8 { field: "message" })
    ));
    // 多余字节。
    let mut trailing = AbortMsg {
        code: AbortCode::Internal,
        message: "x".to_owned(),
    }
    .encode()
    .expect("encode")
    .to_vec();
    trailing.push(0);
    assert!(matches!(
        AbortMsg::decode(&trailing),
        Err(ProtoError::TrailingBytes {
            context: "ABORT",
            extra: 1
        })
    ));
    // 截断。
    assert_truncated(AbortMsg::decode(&[]).expect_err("empty abort"));
    let valid = AbortMsg {
        code: AbortCode::TargetFailedAfterHeaders,
        message: "target reset".to_owned(),
    }
    .encode()
    .expect("valid abort");
    for cut in 0..valid.len() {
        assert!(
            AbortMsg::decode(&valid[..cut]).is_err(),
            "prefix len {cut} must fail"
        );
    }
}

#[test]
fn abort_code_metadata_matches_protocol_table() {
    use AbortCode::*;
    // (code, name, c2s, s2c, downstream_status, error_kind, terminates_stream_only)
    type AbortMetadata = (
        AbortCode,
        &'static str,
        bool,
        bool,
        Option<u16>,
        Option<ErrorKind>,
        bool,
    );
    let table: [AbortMetadata; 10] = [
        (
            TargetUnreachable,
            "TARGET_UNREACHABLE",
            true,
            false,
            Some(502),
            Some(ErrorKind::Unreachable),
            false,
        ),
        (
            TargetConnectTimeout,
            "TARGET_CONNECT_TIMEOUT",
            true,
            false,
            Some(504),
            Some(ErrorKind::ConnectTimeout),
            false,
        ),
        (
            TargetResponseTimeout,
            "TARGET_RESPONSE_TIMEOUT",
            true,
            false,
            Some(504),
            Some(ErrorKind::ResponseTimeout),
            false,
        ),
        (
            TargetTlsError,
            "TARGET_TLS_ERROR",
            true,
            false,
            Some(502),
            Some(ErrorKind::Tls),
            false,
        ),
        (
            TargetProtocolError,
            "TARGET_PROTOCOL_ERROR",
            true,
            false,
            Some(502),
            Some(ErrorKind::Protocol),
            false,
        ),
        (
            TargetFailedAfterHeaders,
            "TARGET_FAILED_AFTER_HEADERS",
            true,
            false,
            None,
            None,
            true,
        ),
        (
            DownstreamClosed,
            "DOWNSTREAM_CLOSED",
            false,
            true,
            None,
            None,
            true,
        ),
        (
            Internal,
            "INTERNAL",
            true,
            true,
            Some(502),
            Some(ErrorKind::Internal),
            false,
        ),
        (
            ClientShutdown,
            "CLIENT_SHUTDOWN",
            true,
            false,
            Some(502),
            Some(ErrorKind::ClientShutdown),
            false,
        ),
        (
            RequestInvalid,
            "REQUEST_INVALID",
            true,
            false,
            Some(502),
            None,
            false,
        ),
    ];
    assert_eq!(table.len(), 10);
    for (index, (code, name, c2s, s2c, status, error_kind, stream_only)) in
        table.into_iter().enumerate()
    {
        let raw = (index + 1) as u8;
        assert_eq!(code.as_u8(), raw);
        assert_eq!(code.name(), name);
        assert_eq!(code.is_client_to_server(), c2s, "{name} c2s");
        assert_eq!(code.is_server_to_client(), s2c, "{name} s2c");
        assert_eq!(code.downstream_status(), status, "{name} downstream status");
        assert_eq!(code.error_kind(), error_kind, "{name} error kind");
        assert_eq!(
            code.terminates_stream_only(),
            stream_only,
            "{name} stream-only"
        );
    }
    // ErrorKind 反向映射：None → None；其余对应回 AbortCode。
    assert_eq!(ErrorKind::None.abort_code(), None);
    assert_eq!(ErrorKind::Unreachable.abort_code(), Some(TargetUnreachable));
    assert_eq!(
        ErrorKind::ConnectTimeout.abort_code(),
        Some(TargetConnectTimeout)
    );
    assert_eq!(
        ErrorKind::ResponseTimeout.abort_code(),
        Some(TargetResponseTimeout)
    );
    assert_eq!(ErrorKind::Tls.abort_code(), Some(TargetTlsError));
    assert_eq!(ErrorKind::Protocol.abort_code(), Some(TargetProtocolError));
    assert_eq!(ErrorKind::Internal.abort_code(), Some(Internal));
    assert_eq!(ErrorKind::ClientShutdown.abort_code(), Some(ClientShutdown));
}

#[test]
fn target_outcome_and_error_kind_codes_and_names() {
    let outcomes = [
        (TargetOutcome::Completed, 0u8, "completed"),
        (TargetOutcome::SseCompleted, 1, "sse_completed"),
        (
            TargetOutcome::FailedBeforeHeaders,
            2,
            "failed_before_headers",
        ),
        (
            TargetOutcome::AbortedAfterHeaders,
            3,
            "aborted_after_headers",
        ),
        (
            TargetOutcome::CancelledByDownstream,
            4,
            "cancelled_by_downstream",
        ),
    ];
    for (outcome, raw, name) in outcomes {
        assert_eq!(outcome.as_u8(), raw);
        assert_eq!(outcome.name(), name);
        assert_eq!(
            TargetOutcome::try_from(raw).expect("known outcome"),
            outcome
        );
    }
    for bad in [5u8, 6, 255] {
        assert_invalid_field(
            TargetOutcome::try_from(bad).expect_err("bad outcome"),
            "outcome",
        );
    }

    let kinds = [
        (ErrorKind::None, 0u8, "none"),
        (ErrorKind::Unreachable, 1, "unreachable"),
        (ErrorKind::ConnectTimeout, 2, "connect_timeout"),
        (ErrorKind::ResponseTimeout, 3, "response_timeout"),
        (ErrorKind::Tls, 4, "tls"),
        (ErrorKind::Protocol, 5, "protocol"),
        (ErrorKind::Internal, 6, "internal"),
        (ErrorKind::ClientShutdown, 7, "client_shutdown"),
    ];
    for (kind, raw, name) in kinds {
        assert_eq!(kind.as_u8(), raw);
        assert_eq!(kind.name(), name);
        assert_eq!(ErrorKind::try_from(raw).expect("known error kind"), kind);
    }
    for bad in [8u8, 9, 255] {
        assert_invalid_field(
            ErrorKind::try_from(bad).expect_err("bad errorKind"),
            "errorKind",
        );
    }
}

// ───────────────────────────── TARGET_RESULT ─────────────────────────────

#[test]
fn target_result_boundaries_all_outcomes_and_error_kinds() {
    // 零值形态：status=0（未获得响应头）、Completed、None、全 0。
    let zero = TargetResultMsg {
        status: 0,
        outcome: TargetOutcome::Completed,
        error_kind: ErrorKind::None,
        request_bytes: 0,
        response_bytes: 0,
        sse_events: 0,
        sse_bytes: 0,
        duration_ms: 0,
    };
    let payload = zero.encode().expect("zero target result");
    assert_eq!(payload.len(), 40);
    assert_eq!(payload.as_ref(), &[0u8; 40]);
    assert_eq!(
        TargetResultMsg::decode(&payload).expect("decode zero"),
        zero
    );

    // 所有 outcome × errorKind 组合均可编解码（length 恒 40）。
    for outcome_raw in 0u8..=4 {
        for error_raw in 0u8..=7 {
            let message = TargetResultMsg {
                status: if outcome_raw == 0 { 200 } else { 0 },
                outcome: TargetOutcome::try_from(outcome_raw).expect("outcome"),
                error_kind: ErrorKind::try_from(error_raw).expect("error kind"),
                request_bytes: 11,
                response_bytes: 22,
                sse_events: 3,
                sse_bytes: 44,
                duration_ms: 55,
            };
            let payload = message.encode().expect("encode combination");
            assert_eq!(payload.len(), 40);
            assert_eq!(
                TargetResultMsg::decode(&payload).expect("decode combination"),
                message
            );
        }
    }

    // 最大字段值。
    let max = TargetResultMsg {
        status: 599,
        outcome: TargetOutcome::CancelledByDownstream,
        error_kind: ErrorKind::ClientShutdown,
        request_bytes: u64::MAX,
        response_bytes: u64::MAX,
        sse_events: u32::MAX,
        sse_bytes: u64::MAX,
        duration_ms: u64::MAX,
    };
    let payload = max.encode().expect("max target result");
    assert_eq!(payload.len(), TargetResultMsg::LEN);
    assert_eq!(TargetResultMsg::decode(&payload).expect("decode max"), max);
}

#[test]
fn target_result_rejects_bad_status_enums_and_lengths() {
    let base = TargetResultMsg {
        status: 200,
        outcome: TargetOutcome::SseCompleted,
        error_kind: ErrorKind::None,
        request_bytes: 11,
        response_bytes: 22,
        sse_events: 3,
        sse_bytes: 44,
        duration_ms: 55,
    };
    let valid = base.encode().expect("valid target result");
    assert_eq!(valid.len(), 40);

    // status 非法：0 与 100..=599 之外。
    for bad_status in [1u16, 99, 600, 65_535] {
        let err = TargetResultMsg {
            status: bad_status,
            ..base
        }
        .encode()
        .expect_err("bad status encode");
        assert_invalid_field(err, "status");
    }
    // 解码：status 位于 payload 前 2 字节。
    for bad_status in [1u16, 99, 600, 65_535] {
        let mut raw = valid.to_vec();
        raw[0..2].copy_from_slice(&bad_status.to_be_bytes());
        assert_invalid_field(
            TargetResultMsg::decode(&raw).expect_err("bad status decode"),
            "status",
        );
    }
    // outcome 5 → InvalidField(outcome)（编码需通过枚举构造，直接用原始字节测试解码；TryFrom 已测）。
    let mut raw = valid.to_vec();
    raw[2] = 5;
    assert_invalid_field(
        TargetResultMsg::decode(&raw).expect_err("outcome 5"),
        "outcome",
    );
    // errorKind 8 → InvalidField(errorKind)。
    let mut raw = valid.to_vec();
    raw[3] = 8;
    assert_invalid_field(
        TargetResultMsg::decode(&raw).expect_err("errorKind 8"),
        "errorKind",
    );

    // 长度不为 40 → LengthMismatch(TARGET_RESULT payload, 40, actual)。
    for bad_len in [0usize, 1, 39, 41, 100] {
        let raw = vec![0u8; bad_len];
        match TargetResultMsg::decode(&raw) {
            Err(ProtoError::LengthMismatch {
                field: "TARGET_RESULT payload",
                expected: 40,
                actual,
            }) => {
                assert_eq!(actual, bad_len);
            }
            other => panic!("len {bad_len}: expected LengthMismatch(40,{bad_len}), got {other:?}"),
        }
    }
}

// ───────────────────────────── WINDOW_UPDATE / HEARTBEAT ─────────────────────────────

#[test]
fn window_update_and_heartbeat_boundaries() {
    // increment 1 与 u32::MAX 可往返；0 非法。
    for increment in [1u32, 2, 65_536, u32::MAX] {
        let update = WindowUpdate::new(increment).expect("non-zero increment");
        let payload = update.encode().expect("encode WINDOW_UPDATE");
        assert_eq!(payload.as_ref(), &increment.to_be_bytes());
        assert_eq!(
            WindowUpdate::decode(&payload).expect("decode WINDOW_UPDATE"),
            update
        );
    }
    assert_invalid_field(WindowUpdate::new(0).expect_err("new(0)"), "increment");
    let zero = WindowUpdate { increment: 0 };
    assert_invalid_field(zero.encode().expect_err("encode increment 0"), "increment");
    assert_invalid_field(
        WindowUpdate::decode(&[0, 0, 0, 0]).expect_err("decode increment 0"),
        "increment",
    );
    // 长度 3 / 5 → LengthMismatch(expected 4)。
    for raw in [vec![0u8; 3], vec![0u8; 5], Vec::new()] {
        match WindowUpdate::decode(&raw) {
            Err(ProtoError::LengthMismatch {
                field: "WINDOW_UPDATE payload",
                expected: 4,
                actual,
            }) => {
                assert_eq!(actual, raw.len());
            }
            other => panic!(
                "len {}: expected LengthMismatch(4), got {other:?}",
                raw.len()
            ),
        }
    }

    // HEARTBEAT：空 payload；非空 → LengthMismatch(expected 0)。
    let heartbeat = Heartbeat;
    assert_eq!(heartbeat.encode(), Bytes::new());
    assert_eq!(Heartbeat::decode(&[]).expect("empty heartbeat"), Heartbeat);
    match Heartbeat::decode(&[0]) {
        Err(ProtoError::LengthMismatch {
            field: "HEARTBEAT payload",
            expected: 0,
            actual: 1,
        }) => {}
        other => panic!("expected LengthMismatch(0,1), got {other:?}"),
    }
}

// ───────────────────────────── t35：ClientHello Debug 脱敏与 REQUEST 协商上限 ─────────────────────────────

#[test]
fn client_hello_debug_redacts_token() {
    let token = "0123456789abcdef-super-secret-token-value";
    let hello = ClientHello {
        token: token.to_owned(),
        client_id: "qa-client".to_owned(),
    };

    // `{:?}` 不含 token 完整明文、也不含任何前缀片段；包含结构名、脱敏标记与 client_id。
    let debug = format!("{:?}", hello);
    assert!(
        !debug.contains(token),
        "Debug output leaked the token: {debug}"
    );
    assert!(
        !debug.contains("0123456789abcdef"),
        "Debug output leaked a token prefix: {debug}"
    );
    assert!(
        debug.contains("ClientHello"),
        "Debug output should name the struct: {debug}"
    );
    assert!(
        debug.contains("***"),
        "Debug output should contain the redaction marker: {debug}"
    );
    assert!(
        debug.contains("qa-client"),
        "Debug output should keep client_id: {debug}"
    );
    assert_eq!(
        debug, "ClientHello { token: \"***\", client_id: \"qa-client\" }",
        "Debug format must use the fixed redaction placeholder"
    );

    // 美化格式 `{:#?}` 同样脱敏（tracing 的 `?` / pretty debug 都安全）。
    let pretty = format!("{:#?}", hello);
    assert!(!pretty.contains(token) && !pretty.contains("0123456789abcdef"));
    assert!(
        pretty.contains("***") && pretty.contains("qa-client") && pretty.contains("ClientHello")
    );

    // 脱敏不改变 Clone/PartialEq/Eq 语义：token 仍参与相等比较。
    let cloned = hello.clone();
    assert_eq!(cloned, hello);
    let different_token = ClientHello {
        token: "fedcba9876543210".to_owned(),
        ..hello.clone()
    };
    assert_ne!(hello, different_token);

    // 不同 token 内容/长度产生完全相同的 Debug 输出（不泄露内容、前缀或长度）。
    let longer_token = ClientHello {
        token: format!("{token}-different-length-suffix"),
        client_id: "qa-client".to_owned(),
    };
    assert_eq!(format!("{:?}", longer_token), debug);
    assert_ne!(longer_token, hello, "token still participates in Eq");

    // 非秘密的 client_id 正常显示；没有 token 内容。
    let other_client = ClientHello {
        token: token.to_owned(),
        client_id: "another-client".to_owned(),
    };
    let other_debug = format!("{:?}", other_client);
    assert!(!other_debug.contains(token));
    assert!(other_debug.contains("another-client") && other_debug.contains("***"));
}

#[test]
fn request_encode_with_max_body_enforces_negotiated_limit() {
    let base = RequestMsg {
        method: "GET".to_owned(),
        raw_target: Bytes::from_static(b"/"),
        headers: Vec::new(),
        body: Bytes::new(),
    };
    let max = 1024u32;

    // max=1024、body=1024：恰好等于协商上限 → encode_with_max_body 成功，decode(1024) 往返。
    let at_limit = RequestMsg {
        method: "POST".to_owned(),
        body: Bytes::from(vec![0xAB; max as usize]),
        ..base.clone()
    };
    let payload = at_limit
        .encode_with_max_body(max)
        .expect("body == maxRequestBodyBytes must be accepted");
    assert_eq!(payload.len(), 1039, "payload = 15-byte overhead + body");
    assert!(payload.len() <= max as usize + MAX_REQUEST_OVERHEAD);
    assert_eq!(
        RequestMsg::decode(&payload, max).expect("decode at negotiated max"),
        at_limit
    );
    // 该 payload 也满足硬上限入口 encode()，两条编码路径对同一输入产生相同字节。
    assert_eq!(
        at_limit.encode().expect("hard-limit encode"),
        payload,
        "encode_with_max_body must produce the same bytes as encode() for valid input"
    );

    // body=1025 且总长（约 1040 字节）仍远小于 max+256KiB：encode_with_max_body 必须拒绝。
    let over = RequestMsg {
        method: "POST".to_owned(),
        body: Bytes::from(vec![0xAB; max as usize + 1]),
        ..base.clone()
    };
    let err = over
        .encode_with_max_body(max)
        .expect_err("body == max+1 must be rejected by encode_with_max_body");
    match err {
        ProtoError::TooLarge {
            field: "body",
            length: 1025,
            max: 1024,
        } => {}
        other => panic!("expected TooLarge(body, 1025, 1024), got: {other}"),
    }

    // 反例（SE t34 报告）：max=1024、body=2000 → 同样被 encode_with_max_body 拒绝。
    let counterexample = RequestMsg {
        method: "GET".to_owned(),
        raw_target: Bytes::from_static(b"/"),
        headers: Vec::new(),
        body: Bytes::from(vec![0u8; 2000]),
    };
    match counterexample.encode_with_max_body(1024) {
        Err(ProtoError::TooLarge {
            field: "body",
            length: 2000,
            max: 1024,
        }) => {}
        other => panic!("expected TooLarge(body, 2000, 1024), got: {other:?}"),
    }

    // 说明为什么必须用 encode_with_max_body：仅硬上限的 encode() 与 FrameCodec::post_auth(max)
    // 只检查 1 GiB / 帧总长 ≤ max+256KiB，不解析 bodyLen，因此会接受 body=1025 的帧；而接收端
    // RequestMsg::decode(payload, 1024) 会拒绝。这是文档已明确标注的职责边界（发送侧用带 max 入口）。
    let raw = over
        .encode()
        .expect("encode() only enforces the 1 GiB hard limit");
    assert!(raw.len() <= max as usize + MAX_REQUEST_OVERHEAD);
    let codec = FrameCodec::post_auth(max).expect("valid limits");
    let frame = Frame::new(FrameType::Request, 0, 1, raw.clone());
    let wire = codec
        .encode_frame(&frame)
        .expect("FrameCodec::post_auth only bounds total frame length");
    assert_eq!(
        codec.decode_frame(&wire).expect("frame layer decodes"),
        frame
    );
    match RequestMsg::decode(&raw, max) {
        Err(ProtoError::TooLarge {
            field: "bodyLen",
            length: 1025,
            max: 1024,
        }) => {}
        other => panic!("expected receiver TooLarge(bodyLen, 1025, 1024), got: {other:?}"),
    }
    // 同一个 over 在协商上限为 1025 时被 encode_with_max_body 与 decode 同时接受（边界两侧）。
    let payload_1025 = over
        .encode_with_max_body(1025)
        .expect("body == maxRequestBodyBytes(1025) accepted");
    assert_eq!(
        RequestMsg::decode(&payload_1025, 1025).expect("decode at 1025"),
        over
    );

    // 顺序：合法 max 下，body 超协商上限先于 method/头部校验被报告（先强制 body≤max 再校验其余字段）。
    let bad_method_and_over_body = RequestMsg {
        method: "get".to_owned(),
        body: Bytes::from(vec![0u8; 1025]),
        ..base.clone()
    };
    match bad_method_and_over_body.encode_with_max_body(1024) {
        Err(ProtoError::TooLarge {
            field: "body",
            length: 1025,
            max: 1024,
        }) => {}
        other => panic!("expected body limit error before method validation, got: {other:?}"),
    }

    // 非法协商参数：0 / 1023 / 1 GiB+1 → InvalidField(maxRequestBodyBytes)，先于其他字段校验。
    for bad_max in [0u32, 1, 1023, 1_073_741_825] {
        match at_limit.encode_with_max_body(bad_max) {
            Err(ProtoError::InvalidField {
                field: "maxRequestBodyBytes",
                ..
            }) => {}
            other => panic!(
                "bad_max={bad_max}: expected InvalidField(maxRequestBodyBytes), got: {other:?}"
            ),
        }
    }
    // 非法参数优先：即使方法与 body 也非法，仍先报告协商参数错误。
    let all_bad = RequestMsg {
        method: "get".to_owned(),
        body: Bytes::from(vec![0u8; 2000]),
        ..base.clone()
    };
    match all_bad.encode_with_max_body(1023) {
        Err(ProtoError::InvalidField {
            field: "maxRequestBodyBytes",
            ..
        }) => {}
        other => panic!("expected maxRequestBodyBytes error first, got: {other:?}"),
    }

    // 合法边界：1024（下界）与 1 GiB（硬上限）均可编码；小 body 往返成功。
    let small = RequestMsg {
        method: "POST".to_owned(),
        body: Bytes::from_static(b"ok"),
        ..base.clone()
    };
    for good_max in [1024u32, MAX_BODY_HARD_LIMIT as u32] {
        let encoded = small
            .encode_with_max_body(good_max)
            .unwrap_or_else(|err| panic!("max {good_max} must be accepted: {err}"));
        assert_eq!(encoded, small.encode().expect("same bytes as encode()"));
        assert_eq!(
            RequestMsg::decode(&encoded, good_max).expect("decode"),
            small
        );
    }

    // 其余字段校验与 encode() 一致：非法 method / 非法头部仍按原字段报错。
    let bad_method = RequestMsg {
        method: "get".to_owned(),
        ..base.clone()
    };
    match bad_method.encode_with_max_body(1024) {
        Err(ProtoError::InvalidField {
            field: "method", ..
        }) => {}
        other => panic!("expected method error, got: {other:?}"),
    }
    let bad_headers = RequestMsg {
        headers: vec![HeaderField::single("", "v")],
        ..base
    };
    match bad_headers.encode_with_max_body(1024) {
        Err(ProtoError::InvalidField {
            field: "header name",
            ..
        }) => {}
        other => panic!("expected header name error, got: {other:?}"),
    }
}
