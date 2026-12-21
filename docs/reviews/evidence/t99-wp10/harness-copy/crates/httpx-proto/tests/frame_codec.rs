//! 帧头/帧上限/[`FrameCodec`] 的边界与负例测试（WP-03）。
//!
//! 覆盖：帧类型/阶段隔离、保留 flags、streamId 规则、逐类型长度上限（含 REQUEST 的
//! `maxRequestBodyBytes + 256 KiB` 与 1 GiB 硬上限、192 KiB/128 KiB/64 KiB/40/4/259 等）、
//! 0xFFFFFFFF 长度炸弹在分配前被拒绝、同步 `Read`/`Write`/`BytesMut` 增量切帧、截断与 EOF。

use std::io::{self, Cursor, Read, Write};

use bytes::{Bytes, BytesMut};
use httpx_proto::{
    Flags, Frame, FrameCodec, FrameHeader, FrameLimits, FrameType, Phase, ProtoError, HEADER_LEN,
    INITIAL_WINDOW, MAX_ABORT, MAX_AUTH_OK, MAX_BODY_HARD_LIMIT, MAX_CHUNK, MAX_PREAUTH_HELLO,
    MAX_REJECT, MAX_REQUEST_OVERHEAD, MAX_RESPONSE_FIRST_PAYLOAD, MAX_SSE_HEAD_PAYLOAD,
    MAX_STREAM_ID, MIN_MAX_REQUEST_BODY_BYTES, TARGET_RESULT_LEN, WINDOW_UPDATE_LEN,
};

/// 手工拼装 10 字节帧头（独立于实现，用于构造边界输入）。
fn raw_header(typ: u8, flags: u8, stream_id: u32, length: u32) -> [u8; HEADER_LEN] {
    let mut out = [0u8; HEADER_LEN];
    out[0] = typ;
    out[1] = flags;
    out[2..6].copy_from_slice(&stream_id.to_be_bytes());
    out[6..10].copy_from_slice(&length.to_be_bytes());
    out
}

/// 手工拼装完整帧。
fn raw_frame(typ: u8, flags: u8, stream_id: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = raw_header(typ, flags, stream_id, payload.len() as u32).to_vec();
    out.extend_from_slice(payload);
    out
}

/// 生成一个最小合法头（供逐类型 flags/streamId 测试使用）。
fn minimal_length(typ: FrameType) -> u32 {
    match typ {
        FrameType::Response | FrameType::SseHead => 4,
        FrameType::TargetResult => TARGET_RESULT_LEN as u32,
        FrameType::SseChunk => 1,
        FrameType::Heartbeat | FrameType::SseEnd => 0,
        FrameType::WindowUpdate => WINDOW_UPDATE_LEN as u32,
        FrameType::Request => 0,
        FrameType::Abort => 0,
        FrameType::ClientHello | FrameType::ServerAuthOk | FrameType::ServerReject => 0,
    }
}

fn decode_header(
    typ: u8,
    flags: u8,
    stream_id: u32,
    length: u32,
    limits: &FrameLimits,
) -> Result<FrameHeader, ProtoError> {
    FrameHeader::decode(&raw_header(typ, flags, stream_id, length), limits)
}

#[test]
fn frame_limits_expose_phase_and_per_type_maxima() {
    let pre = FrameLimits::pre_auth();
    assert_eq!(pre.phase(), Phase::PreAuth);
    assert_eq!(pre.max_request_body_bytes(), 0);
    assert_eq!(pre.max_payload_len(FrameType::ClientHello), Some(512));
    assert_eq!(pre.max_payload_len(FrameType::ServerAuthOk), Some(1024));
    assert_eq!(pre.max_payload_len(FrameType::ServerReject), Some(512));
    for typ in [
        FrameType::Request,
        FrameType::Response,
        FrameType::Heartbeat,
        FrameType::Abort,
    ] {
        assert_eq!(
            pre.max_payload_len(typ),
            None,
            "{typ:?} not allowed pre-auth"
        );
    }

    let post = FrameLimits::post_auth(1024).expect("1024 is valid lower bound");
    assert_eq!(post.phase(), Phase::PostAuth);
    assert_eq!(post.max_request_body_bytes(), 1024);
    assert_eq!(
        post.max_payload_len(FrameType::Request),
        Some(1024 + MAX_REQUEST_OVERHEAD)
    );
    assert_eq!(
        post.max_payload_len(FrameType::Response),
        Some(MAX_RESPONSE_FIRST_PAYLOAD)
    );
    assert_eq!(post.max_payload_len(FrameType::Response), Some(196_608));
    assert_eq!(
        post.max_payload_len(FrameType::SseHead),
        Some(MAX_SSE_HEAD_PAYLOAD)
    );
    assert_eq!(post.max_payload_len(FrameType::SseHead), Some(131_072));
    assert_eq!(post.max_payload_len(FrameType::SseChunk), Some(MAX_CHUNK));
    assert_eq!(post.max_payload_len(FrameType::SseChunk), Some(65_536));
    assert_eq!(post.max_payload_len(FrameType::SseEnd), Some(0));
    assert_eq!(post.max_payload_len(FrameType::Heartbeat), Some(0));
    assert_eq!(post.max_payload_len(FrameType::Abort), Some(MAX_ABORT));
    assert_eq!(post.max_payload_len(FrameType::Abort), Some(259));
    assert_eq!(
        post.max_payload_len(FrameType::TargetResult),
        Some(TARGET_RESULT_LEN)
    );
    assert_eq!(
        post.max_payload_len(FrameType::WindowUpdate),
        Some(WINDOW_UPDATE_LEN)
    );
    for typ in [
        FrameType::ClientHello,
        FrameType::ServerAuthOk,
        FrameType::ServerReject,
    ] {
        assert_eq!(
            post.max_payload_len(typ),
            None,
            "{typ:?} not allowed post-auth"
        );
    }

    // 常量与 protocol.md 一致。
    assert_eq!(HEADER_LEN, 10);
    assert_eq!(MAX_PREAUTH_HELLO, 512);
    assert_eq!(MAX_AUTH_OK, 1024);
    assert_eq!(MAX_REJECT, 512);
    assert_eq!(MAX_REQUEST_OVERHEAD, 262_144);
    assert_eq!(MAX_RESPONSE_FIRST_PAYLOAD, 196_608);
    assert_eq!(MAX_SSE_HEAD_PAYLOAD, 131_072);
    assert_eq!(MAX_ABORT, 259);
    assert_eq!(TARGET_RESULT_LEN, 40);
    assert_eq!(WINDOW_UPDATE_LEN, 4);
    assert_eq!(MAX_CHUNK, 65_536);
    assert_eq!(INITIAL_WINDOW, 1_048_576);
    assert_eq!(MAX_BODY_HARD_LIMIT, 1_073_741_824);
    assert_eq!(MIN_MAX_REQUEST_BODY_BYTES, 1024);
    assert_eq!(MAX_STREAM_ID, 0x7FFF_FFFF);
    assert_eq!(Flags::END_STREAM, 0x01);
    assert_eq!(Flags::RESERVED_MASK, 0xFE);
}

#[test]
fn post_auth_limits_validate_max_request_body_range() {
    for bad in [0u32, 1, 1023, 1_073_741_825, u32::MAX] {
        let err = FrameLimits::post_auth(bad).expect_err("out-of-range maxRequestBodyBytes");
        match err {
            ProtoError::InvalidField { field, .. } => assert_eq!(field, "maxRequestBodyBytes"),
            other => panic!("unexpected error for {bad}: {other}"),
        }
        let err = FrameCodec::post_auth(bad).expect_err("FrameCodec rejects bad limit");
        assert!(matches!(
            err,
            ProtoError::InvalidField {
                field: "maxRequestBodyBytes",
                ..
            }
        ));
    }
    assert!(FrameLimits::post_auth(1024).is_ok());
    assert!(FrameLimits::post_auth(1_073_741_824).is_ok());
    let hard = FrameLimits::post_auth(MAX_BODY_HARD_LIMIT as u32).expect("hard limit accepted");
    assert_eq!(
        hard.max_payload_len(FrameType::Request),
        Some(MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD)
    );
    assert_eq!(
        hard.max_payload_len(FrameType::Request),
        Some(1_074_003_968)
    );
    assert_eq!(
        FrameCodec::post_auth(1_073_741_824)
            .expect("codec")
            .limits()
            .max_request_body_bytes(),
        1_073_741_824
    );
}

#[test]
fn header_decode_rejects_short_and_unknown_type() {
    let pre = FrameLimits::pre_auth();
    for len in 0..HEADER_LEN {
        let bytes = raw_header(0x20, 0, 0, 0);
        match FrameHeader::decode(&bytes[..len], &pre) {
            Err(ProtoError::Truncated { context, needed }) => {
                assert_eq!(context, "frame header");
                assert_eq!(needed, HEADER_LEN - len);
            }
            other => panic!("len={len}: expected Truncated, got {other:?}"),
        }
    }
    let post = FrameLimits::post_auth(1024).expect("limits");
    for raw in [0x00u8, 0x0A, 0x0B, 0x1F, 0x23, 0x7F, 0x80, 0xFF] {
        match FrameHeader::decode(&raw_header(raw, 0, 0, 0), &post) {
            Err(ProtoError::UnknownType(found)) => assert_eq!(found, raw),
            other => panic!("type 0x{raw:02X}: expected UnknownType, got {other:?}"),
        }
    }
}

#[test]
fn preauth_headers_enforce_type_flags_stream_and_length() {
    let pre = FrameLimits::pre_auth();

    // 精确上限可通过，超过 1 字节即 TooLarge（覆盖 512/1024/512）。
    for (typ, max) in [
        (FrameType::ClientHello, 512usize),
        (FrameType::ServerAuthOk, 1024usize),
        (FrameType::ServerReject, 512usize),
    ] {
        let ok = decode_header(typ.as_u8(), 0, 0, max as u32, &pre).expect("boundary length valid");
        assert_eq!(ok.typ, typ);
        assert_eq!(ok.length as usize, max);
        let err = decode_header(typ.as_u8(), 0, 0, max as u32 + 1, &pre).expect_err("over limit");
        match err {
            ProtoError::TooLarge {
                field,
                length,
                max: m,
            } => {
                assert_eq!(field, "frame payload");
                assert_eq!(length, max + 1);
                assert_eq!(m, max);
            }
            other => panic!("{typ:?}: expected TooLarge, got {other:?}"),
        }
        // 0xFFFFFFFF 长度炸弹：直接 TooLarge，不会分配/读取。
        assert!(matches!(
            decode_header(typ.as_u8(), 0, 0, u32::MAX, &pre),
            Err(ProtoError::TooLarge { length, .. }) if length == u32::MAX as usize
        ));
        // flags：END_STREAM 与其他保留位均非法（预认证只允许 flags=0）。
        for flags in [0x01u8, 0x02, 0x80, 0xFF] {
            assert!(matches!(
                decode_header(typ.as_u8(), flags, 0, 0, &pre),
                Err(ProtoError::InvalidFlags { .. })
            ));
        }
        // streamId 必须为 0。
        for sid in [1u32, 7, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
            assert!(matches!(
                decode_header(typ.as_u8(), 0, sid, 0, &pre),
                Err(ProtoError::InvalidStreamId { .. })
            ));
        }
    }

    // 预认证阶段不允许任何认证后帧类型（0x01..=0x09）。
    for raw in 0x01u8..=0x09 {
        let typ = FrameType::try_from(raw).expect("post-auth type exists");
        assert!(matches!(
            decode_header(raw, 0, 1, minimal_length(typ), &pre),
            Err(ProtoError::TypeNotAllowed {
                phase: Phase::PreAuth,
                ..
            })
        ));
    }
}

#[test]
fn postauth_headers_enforce_type_phase_flags_and_stream_id() {
    let post = FrameLimits::post_auth(1024).expect("limits");

    // 认证后阶段不允许预认证帧类型。
    for raw in 0x20u8..=0x22 {
        let typ = FrameType::try_from(raw).expect("pre-auth type exists");
        assert!(matches!(
            decode_header(raw, 0, 0, 0, &post),
            Err(ProtoError::TypeNotAllowed {
                phase: Phase::PostAuth,
                ..
            })
        ));
        let _ = typ;
    }

    // 每个认证后类型：合法最小头通过；非 RESPONSE 一律禁止任何 flags；连接级帧要求 sid=0。
    for raw in 0x01u8..=0x09 {
        let typ = FrameType::try_from(raw).expect("post-auth type");
        let len = minimal_length(typ);
        let sid = if typ.is_connection_level() { 0 } else { 1 };
        decode_header(raw, 0, sid, len, &post)
            .unwrap_or_else(|err| panic!("{typ:?} minimal header: {err}"));

        if typ == FrameType::Response {
            decode_header(raw, Flags::END_STREAM, 1, 0, &post).expect("END_STREAM on RESPONSE");
        } else {
            for flags in [0x01u8, 0x02, 0x03, 0x80, 0xFF] {
                assert!(
                    matches!(
                        decode_header(raw, flags, sid, len, &post),
                        Err(ProtoError::InvalidFlags { .. })
                    ),
                    "{typ:?} flags 0x{flags:02X} must be rejected"
                );
            }
        }
        // 保留位 0x02/0x80 对 RESPONSE 也非法。
        if typ == FrameType::Response {
            for flags in [0x02u8, 0x03, 0x80, 0xFF] {
                assert!(matches!(
                    decode_header(raw, flags, 1, 0, &post),
                    Err(ProtoError::InvalidFlags { .. })
                ));
            }
        }

        if typ.is_connection_level() {
            for bad_sid in [1u32, 7, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
                assert!(matches!(
                    decode_header(raw, 0, bad_sid, len, &post),
                    Err(ProtoError::InvalidStreamId { .. })
                ));
            }
        } else {
            for bad_sid in [0u32, 0x8000_0000, 0x8000_0001, u32::MAX] {
                assert!(
                    matches!(
                        decode_header(raw, 0, bad_sid, len, &post),
                        Err(ProtoError::InvalidStreamId { .. })
                    ),
                    "{typ:?} sid {bad_sid:#x} must be rejected"
                );
            }
            for good_sid in [1u32, 7, MAX_STREAM_ID] {
                decode_header(raw, 0, good_sid, len, &post).expect("valid request stream id");
            }
        }
    }
}

#[test]
fn postauth_length_limits_per_type() {
    let post = FrameLimits::post_auth(1024).expect("limits");

    // REQUEST：maxRequestBodyBytes(1024) + 256 KiB = 263168；+1 即 TooLarge。
    let req_max = 1024usize + MAX_REQUEST_OVERHEAD;
    assert_eq!(req_max, 263_168);
    assert!(decode_header(0x01, 0, 1, req_max as u32, &post).is_ok());
    assert!(matches!(
        decode_header(0x01, 0, 1, req_max as u32 + 1, &post),
        Err(ProtoError::TooLarge { length, max, .. }) if length == req_max + 1 && max == req_max
    ));
    // 1 GiB 硬上限场景：maxRequestBodyBytes=1 GiB 时允许 1,074,003,968 字节；+1 TooLarge。
    let hard = FrameLimits::post_auth(MAX_BODY_HARD_LIMIT as u32).expect("hard limits");
    let hard_req_max = MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD;
    assert!(decode_header(0x01, 0, 1, hard_req_max as u32, &hard).is_ok());
    assert!(matches!(
        decode_header(0x01, 0, 1, hard_req_max as u32 + 1, &hard),
        Err(ProtoError::TooLarge { .. })
    ));
    // 0xFFFFFFFF 长度炸弹（即使 maxRequestBodyBytes=1 GiB）在帧头阶段被拒绝。
    assert!(matches!(
        decode_header(0x01, 0, 1, u32::MAX, &hard),
        Err(ProtoError::TooLarge { .. })
    ));

    // RESPONSE：帧头层统一上限 196608；0 与上限均能通过帧头校验（语义由消息/流层判定）。
    for len in [0u32, 196_608] {
        decode_header(0x02, 0, 1, len, &post).expect("RESPONSE frame-level length within limit");
    }
    assert!(matches!(
        decode_header(0x02, 0, 1, 196_609, &post),
        Err(ProtoError::TooLarge {
            length: 196_609,
            max: 196_608,
            ..
        })
    ));

    // SSE_HEAD：131072 上限。
    decode_header(0x03, 0, 1, 131_072, &post).expect("SSE_HEAD at max");
    assert!(matches!(
        decode_header(0x03, 0, 1, 131_073, &post),
        Err(ProtoError::TooLarge {
            length: 131_073,
            max: 131_072,
            ..
        })
    ));

    // SSE_CHUNK：1..=65536，零长度非法。
    assert!(matches!(
        decode_header(0x04, 0, 1, 0, &post),
        Err(ProtoError::InvalidField {
            field: "SSE_CHUNK length",
            ..
        })
    ));
    decode_header(0x04, 0, 1, 1, &post).expect("SSE_CHUNK 1 byte ok");
    decode_header(0x04, 0, 1, 65_536, &post).expect("SSE_CHUNK max ok");
    assert!(matches!(
        decode_header(0x04, 0, 1, 65_537, &post),
        Err(ProtoError::TooLarge {
            length: 65_537,
            max: 65_536,
            ..
        })
    ));

    // SSE_END / HEARTBEAT：必须为空（非空即超过该类型上限 0 → TooLarge, max=0）。
    decode_header(0x05, 0, 1, 0, &post).expect("SSE_END empty");
    assert!(matches!(
        decode_header(0x05, 0, 1, 1, &post),
        Err(ProtoError::TooLarge {
            length: 1,
            max: 0,
            ..
        })
    ));
    decode_header(0x06, 0, 0, 0, &post).expect("HEARTBEAT empty");
    assert!(matches!(
        decode_header(0x06, 0, 0, 1, &post),
        Err(ProtoError::TooLarge {
            length: 1,
            max: 0,
            ..
        })
    ));

    // ABORT：≤259。
    decode_header(0x07, 0, 1, 0, &post).expect("ABORT frame-level zero ok");
    decode_header(0x07, 0, 1, 259, &post).expect("ABORT max");
    assert!(matches!(
        decode_header(0x07, 0, 1, 260, &post),
        Err(ProtoError::TooLarge {
            length: 260,
            max: 259,
            ..
        })
    ));

    // TARGET_RESULT：精确 40（39 -> LengthMismatch，41 -> TooLarge）。
    decode_header(0x08, 0, 1, 40, &post).expect("TARGET_RESULT exact 40");
    assert!(matches!(
        decode_header(0x08, 0, 1, 39, &post),
        Err(ProtoError::LengthMismatch {
            expected: 40,
            actual: 39,
            ..
        })
    ));
    assert!(matches!(
        decode_header(0x08, 0, 1, 41, &post),
        Err(ProtoError::TooLarge {
            length: 41,
            max: 40,
            ..
        })
    ));

    // WINDOW_UPDATE：精确 4（3 -> LengthMismatch，5 -> TooLarge）。
    decode_header(0x09, 0, 1, 4, &post).expect("WINDOW_UPDATE exact 4");
    assert!(matches!(
        decode_header(0x09, 0, 1, 3, &post),
        Err(ProtoError::LengthMismatch {
            expected: 4,
            actual: 3,
            ..
        })
    ));
    assert!(matches!(
        decode_header(0x09, 0, 1, 5, &post),
        Err(ProtoError::TooLarge {
            length: 5,
            max: 4,
            ..
        })
    ));
}

#[test]
fn frame_encode_validates_before_producing_bytes() {
    let post = FrameCodec::post_auth(1024).expect("limits");
    let pre = FrameCodec::pre_auth();

    // 合法心跳帧：恰好 10 字节。
    let hb = Frame::new(FrameType::Heartbeat, 0, 0, Bytes::new());
    let wire = post.encode_frame(&hb).expect("heartbeat frame");
    assert_eq!(wire.as_ref(), &[0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0]);

    // HEARTBEAT 带 payload → 超过该类型上限 0 字节（TooLarge, max=0）。
    let bad = Frame::new(FrameType::Heartbeat, 0, 0, Bytes::from_static(b"x"));
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::TooLarge {
            length: 1,
            max: 0,
            ..
        })
    ));

    // 保留 flags / 非 RESPONSE 的 END_STREAM → InvalidFlags。
    let bad = Frame::new(FrameType::Request, 0x02, 1, Bytes::new());
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::InvalidFlags { .. })
    ));
    let bad = Frame::new(FrameType::Heartbeat, Flags::END_STREAM, 0, Bytes::new());
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::InvalidFlags { .. })
    ));

    // streamId 规则。
    let bad = Frame::new(FrameType::Request, 0, 0, Bytes::new());
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::InvalidStreamId { .. })
    ));
    let bad = Frame::new(FrameType::Heartbeat, 0, 1, Bytes::new());
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::InvalidStreamId { .. })
    ));
    let bad = Frame::new(FrameType::Request, 0, 0x8000_0000, Bytes::new());
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::InvalidStreamId { .. })
    ));

    // SSE_CHUNK 空 payload、超限 payload。
    let bad = Frame::new(FrameType::SseChunk, 0, 1, Bytes::new());
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::InvalidField {
            field: "SSE_CHUNK length",
            ..
        })
    ));
    let bad = Frame::new(
        FrameType::SseChunk,
        0,
        1,
        Bytes::from(vec![0u8; MAX_CHUNK + 1]),
    );
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::TooLarge { max: 65536, .. })
    ));

    // 固定长度消息。
    let bad = Frame::new(FrameType::TargetResult, 0, 1, Bytes::from(vec![0u8; 39]));
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::LengthMismatch {
            expected: 40,
            actual: 39,
            ..
        })
    ));
    let bad = Frame::new(FrameType::WindowUpdate, 0, 1, Bytes::from(vec![0u8; 4]));
    // 4 字节全零 = increment 0 是消息层错误；帧层长度合法，因此 encode_frame 本身通过。
    assert!(post.encode_frame(&bad).is_ok());
    let bad = Frame::new(FrameType::WindowUpdate, 0, 1, Bytes::from(vec![0u8; 3]));
    assert!(matches!(
        post.encode_frame(&bad),
        Err(ProtoError::LengthMismatch {
            expected: 4,
            actual: 3,
            ..
        })
    ));

    // 阶段隔离：预认证 codec 拒绝认证后帧；认证后 codec 拒绝预认证帧。
    let request = Frame::new(FrameType::Request, 0, 1, Bytes::new());
    assert!(matches!(
        pre.encode_frame(&request),
        Err(ProtoError::TypeNotAllowed {
            phase: Phase::PreAuth,
            ..
        })
    ));
    let hello = Frame::new(
        FrameType::ClientHello,
        0,
        0,
        Bytes::from(vec![0u8; MAX_PREAUTH_HELLO + 1]),
    );
    assert!(matches!(
        pre.encode_frame(&hello),
        Err(ProtoError::TooLarge {
            length: 513,
            max: 512,
            ..
        })
    ));
    let hello_ok = Frame::new(
        FrameType::ClientHello,
        0,
        0,
        Bytes::from(vec![0u8; MAX_PREAUTH_HELLO]),
    );
    assert!(pre.encode_frame(&hello_ok).is_ok());
    assert!(matches!(
        post.encode_frame(&hello_ok),
        Err(ProtoError::TypeNotAllowed {
            phase: Phase::PostAuth,
            ..
        })
    ));
}

#[test]
fn frame_decode_exact_rejects_trailing_and_truncation_and_header_errors() {
    let post = FrameLimits::post_auth(1024).expect("limits");
    let frame = Frame::new(FrameType::Response, 0, 7, Bytes::from_static(b"hello"));
    let wire = frame.encode(&post).expect("encode");
    assert_eq!(Frame::decode(&wire, &post).expect("decode"), frame);
    assert!(wire.len() == HEADER_LEN + 5);

    // 少 1 字节 payload → Truncated{context:"frame payload", needed:1}
    let err = Frame::decode(&wire[..wire.len() - 1], &post).expect_err("truncated payload");
    match err {
        ProtoError::Truncated { context, needed } => {
            assert_eq!(context, "frame payload");
            assert_eq!(needed, 1);
        }
        other => panic!("expected Truncated, got {other:?}"),
    }
    // 仅帧头（合法 length=5）→ Truncated needed=5
    match Frame::decode(&wire[..HEADER_LEN], &post) {
        Err(ProtoError::Truncated {
            context: "frame payload",
            needed: 5,
        }) => {}
        other => panic!("expected payload Truncated(5), got {other:?}"),
    }
    // 多余 1 字节 → TrailingBytes
    let mut extra = wire.to_vec();
    extra.push(0);
    match Frame::decode(&extra, &post) {
        Err(ProtoError::TrailingBytes {
            context: "frame",
            extra: 1,
        }) => {}
        other => panic!("expected TrailingBytes(1), got {other:?}"),
    }
    // 帧头非法且输入还带 payload：报告帧头错误，而不是先复制 payload。
    let bad = raw_frame(0x55, 0, 0, b"ignored payload");
    assert!(matches!(
        Frame::decode(&bad, &post),
        Err(ProtoError::UnknownType(0x55))
    ));
    let bad = raw_frame(0x02, 0x02, 7, b"payload");
    assert!(matches!(
        Frame::decode(&bad, &post),
        Err(ProtoError::InvalidFlags { .. })
    ));
    // 声明长度大于实际 payload（即使帧头合法）→ Truncated，needed = 差额。
    let mut short = raw_header(0x02, 0, 7, 100).to_vec();
    short.extend_from_slice(b"12345");
    match Frame::decode(&short, &post) {
        Err(ProtoError::Truncated {
            context: "frame payload",
            needed: 95,
        }) => {}
        other => panic!("expected Truncated(95), got {other:?}"),
    }
    // 不足 10 字节头 → Truncated context=frame header。
    match Frame::decode(&wire[..9], &post) {
        Err(ProtoError::Truncated {
            context: "frame header",
            needed: 1,
        }) => {}
        other => panic!("expected header Truncated(1), got {other:?}"),
    }
}

/// 先返回一次 `Interrupted` 再正常提供数据的读取器，验证 `read_frame` 重试语义。
struct InterruptOnceReader {
    data: Vec<u8>,
    pos: usize,
    interrupted: bool,
}

impl Read for InterruptOnceReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if !self.interrupted {
            self.interrupted = true;
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "simulated EINTR",
            ));
        }
        let remaining = &self.data[self.pos..];
        if remaining.is_empty() {
            return Ok(0);
        }
        let n = remaining.len().min(buf.len());
        buf[..n].copy_from_slice(&remaining[..n]);
        self.pos += n;
        Ok(n)
    }
}

/// 总是失败的写入器，验证 `write_frame` 把 I/O 错误映射为 `ProtoError::Io` 且不 panic。
struct AlwaysFailWriter;

impl Write for AlwaysFailWriter {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("simulated write failure"))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn read_frame_handles_multiple_frames_clean_eof_truncation_and_io_errors() {
    let codec = FrameCodec::post_auth(1024).expect("limits");
    let hb = Frame::new(FrameType::Heartbeat, 0, 0, Bytes::new());
    let resp = Frame::new(FrameType::Response, 0, 7, Bytes::from_static(b"hello"));
    let wu = Frame::new(
        FrameType::WindowUpdate,
        0,
        7,
        Bytes::from_static(&[0, 0, 1, 0]),
    );
    let mut stream = Vec::new();
    stream.extend_from_slice(&codec.encode_frame(&hb).expect("hb"));
    stream.extend_from_slice(&codec.encode_frame(&resp).expect("resp"));
    stream.extend_from_slice(&codec.encode_frame(&wu).expect("wu"));

    // 连续读取三个帧，随后在帧边界得到 Ok(None)（干净 EOF）。
    let mut cursor = Cursor::new(stream.clone());
    assert_eq!(
        codec.read_frame(&mut cursor).expect("frame 1"),
        Some(hb.clone())
    );
    assert_eq!(
        codec.read_frame(&mut cursor).expect("frame 2"),
        Some(resp.clone())
    );
    assert_eq!(
        codec.read_frame(&mut cursor).expect("frame 3"),
        Some(wu.clone())
    );
    assert_eq!(codec.read_frame(&mut cursor).expect("clean EOF"), None);

    // Interrupted 由 read_frame 内部重试，不丢失字节。
    let mut interrupting = InterruptOnceReader {
        data: stream.clone(),
        pos: 0,
        interrupted: false,
    };
    assert_eq!(
        codec.read_frame(&mut interrupting).expect("retry EINTR"),
        Some(hb.clone())
    );
    assert_eq!(
        codec.read_frame(&mut interrupting).expect("second frame"),
        Some(resp.clone())
    );
    assert_eq!(
        codec.read_frame(&mut interrupting).expect("third frame"),
        Some(wu.clone())
    );
    assert_eq!(
        codec.read_frame(&mut interrupting).expect("clean EOF"),
        None
    );

    // 半截帧头 → Truncated(context=frame header)。
    let mut cursor = Cursor::new(stream[..5].to_vec());
    match codec.read_frame(&mut cursor) {
        Err(ProtoError::Truncated {
            context: "frame header",
            needed: 5,
        }) => {}
        other => panic!("expected header Truncated(5), got {other:?}"),
    }
    // 只有心跳帧头的前 7 字节 → needed 3。
    let mut cursor = Cursor::new(stream[..7].to_vec());
    match codec.read_frame(&mut cursor) {
        Err(ProtoError::Truncated {
            context: "frame header",
            needed: 3,
        }) => {}
        other => panic!("expected header Truncated(3), got {other:?}"),
    }
    // 半截 payload：只有 RESPONSE 帧头 + "he" → Truncated(context=frame payload, needed=3)。
    let mut partial = codec.encode_frame(&resp).expect("resp");
    partial.truncate(HEADER_LEN + 2);
    let mut cursor = Cursor::new(partial);
    match codec.read_frame(&mut cursor) {
        Err(ProtoError::Truncated {
            context: "frame payload",
            needed: 3,
        }) => {}
        other => panic!("expected payload Truncated(3), got {other:?}"),
    }

    // 长度炸弹：仅 10 字节帧头（length=0xFFFFFFFF），reader 会立即 EOF；必须报 TooLarge 而非
    // 尝试分配/读取 payload（否则会是 Truncated 或 OOM）。
    let bomb = raw_header(0x01, 0, 1, u32::MAX);
    let mut cursor = Cursor::new(bomb.to_vec());
    match codec.read_frame(&mut cursor) {
        Err(ProtoError::TooLarge {
            field: "frame payload",
            length,
            ..
        }) => {
            assert_eq!(length, u32::MAX as usize);
        }
        other => panic!("expected TooLarge without payload read, got {other:?}"),
    }
    // 非法帧头（未知 type）同样不读取 payload：仅 10 字节头即返回 UnknownType。
    let mut cursor = Cursor::new(raw_header(0xEE, 0, 0, 1_000_000).to_vec());
    assert!(matches!(
        codec.read_frame(&mut cursor),
        Err(ProtoError::UnknownType(0xEE))
    ));
    // 预认证 codec 对认证后帧类型立即 TypeNotAllowed（不读取 payload）。
    let pre = FrameCodec::pre_auth();
    let mut cursor = Cursor::new(raw_header(0x01, 0, 1, 1_000_000).to_vec());
    assert!(matches!(
        pre.read_frame(&mut cursor),
        Err(ProtoError::TypeNotAllowed {
            phase: Phase::PreAuth,
            ..
        })
    ));

    // 写入：write_frame 写完整帧，不 flush、不加额外字节。
    let mut out = Vec::new();
    codec.write_frame(&mut out, &hb).expect("write hb");
    codec.write_frame(&mut out, &resp).expect("write resp");
    let mut expected = Vec::new();
    expected.extend_from_slice(&codec.encode_frame(&hb).expect("hb bytes"));
    expected.extend_from_slice(&codec.encode_frame(&resp).expect("resp bytes"));
    assert_eq!(out, expected);

    // 非法帧不向 writer 写入任何字节。
    let mut untouched = Vec::new();
    let invalid = Frame::new(FrameType::Heartbeat, 0, 1, Bytes::new());
    assert!(matches!(
        codec.write_frame(&mut untouched, &invalid),
        Err(ProtoError::InvalidStreamId { .. })
    ));
    assert!(untouched.is_empty());

    // I/O 写错误映射为 ProtoError::Io，且保留 operation 描述。
    let write_err = codec
        .write_frame(&mut AlwaysFailWriter, &hb)
        .expect_err("write failure");
    match write_err {
        ProtoError::Io { operation, source } => {
            assert_eq!(operation, "writing frame");
            assert_eq!(source.kind(), io::ErrorKind::Other);
        }
        other => panic!("expected ProtoError::Io, got {other:?}"),
    }
}

#[test]
fn decode_from_incremental_bytes_mut_feeds_byte_by_byte() {
    let codec = FrameCodec::post_auth(1024).expect("limits");
    let hb = Frame::new(FrameType::Heartbeat, 0, 0, Bytes::new());
    let resp = Frame::new(
        FrameType::Response,
        Flags::END_STREAM,
        7,
        Bytes::from_static(b"hi!"),
    );
    let sse_end = Frame::new(FrameType::SseEnd, 0, 9, Bytes::new());
    let mut wire = Vec::new();
    for frame in [&hb, &resp, &sse_end] {
        wire.extend_from_slice(&codec.encode_frame(frame).expect("encode"));
    }

    let mut buf = BytesMut::new();
    let mut decoded = Vec::new();
    for (index, byte) in wire.iter().enumerate() {
        buf.extend_from_slice(&[*byte]);
        // 每次喂 1 字节后尽可能多取完整帧；绝不返回错误。
        while let Some(frame) = codec.decode_from(&mut buf).expect("incremental decode") {
            decoded.push(frame);
        }
        let consumed_frames = decoded.len();
        let expected_before_first = index + 1 < HEADER_LEN;
        if expected_before_first {
            assert_eq!(consumed_frames, 0, "no frame before 10-byte header");
        }
    }
    assert_eq!(decoded, vec![hb.clone(), resp.clone(), sse_end.clone()]);
    assert!(buf.is_empty(), "all bytes consumed exactly");

    // 半帧头：Ok(None) 且缓冲区不变。
    let mut partial = BytesMut::from(&raw_header(0x06, 0, 0, 0)[..5]);
    let before = partial.clone();
    assert_eq!(
        codec.decode_from(&mut partial).expect("incomplete header"),
        None
    );
    assert_eq!(partial, before);

    // 半 payload：合法 RESPONSE 头声明 5 字节但只给 2 字节 → Ok(None) 且缓冲区不变。
    let full = codec.encode_frame(&resp).expect("resp bytes");
    let mut partial = BytesMut::from(&full[..HEADER_LEN + 2]);
    let before = partial.clone();
    assert_eq!(
        codec.decode_from(&mut partial).expect("incomplete payload"),
        None
    );
    assert_eq!(partial, before);

    // 帧头一旦可解析但非法 → 立即 Err（即使 payload 未到齐），缓冲不被消费。
    let bomb = raw_header(0x01, 0, 1, u32::MAX);
    let mut buf = BytesMut::from(&bomb[..]);
    assert!(matches!(
        codec.decode_from(&mut buf),
        Err(ProtoError::TooLarge { length, .. }) if length == u32::MAX as usize
    ));
    assert_eq!(buf.len(), HEADER_LEN, "invalid frame bytes stay unconsumed");

    let mut buf = BytesMut::from(&raw_header(0xEE, 0, 0, 0)[..]);
    assert!(matches!(
        codec.decode_from(&mut buf),
        Err(ProtoError::UnknownType(0xEE))
    ));

    // 多个帧粘在一起且后面还有半帧：先返回完整帧，最后 Ok(None) 保留半帧字节。
    let mut buf = BytesMut::new();
    buf.extend_from_slice(&codec.encode_frame(&hb).expect("hb"));
    buf.extend_from_slice(&codec.encode_frame(&sse_end).expect("sse_end"));
    buf.extend_from_slice(&full[..HEADER_LEN + 1]);
    assert_eq!(codec.decode_from(&mut buf).expect("first"), Some(hb));
    assert_eq!(codec.decode_from(&mut buf).expect("second"), Some(sse_end));
    assert_eq!(codec.decode_from(&mut buf).expect("partial third"), None);
    assert_eq!(
        buf.len(),
        HEADER_LEN + 1,
        "partial frame retained in buffer"
    );
}

#[test]
fn decode_from_works_for_preauth_frames_and_rejects_post_auth_types() {
    let pre = FrameCodec::pre_auth();
    // 合法 CLIENT_HELLO 外壳（payload 内容不归 FrameCodec 解释）。
    let hello = Frame::new(FrameType::ClientHello, 0, 0, Bytes::from(vec![0xABu8; 36]));
    let wire = pre.encode_frame(&hello).expect("preauth frame encode");
    assert_eq!(wire[0], 0x20);
    assert_eq!(&wire[2..6], &[0, 0, 0, 0]);
    assert_eq!(&wire[6..10], &[0, 0, 0, 36]);
    let mut buf = BytesMut::from(&wire[..]);
    assert_eq!(
        pre.decode_from(&mut buf).expect("decode hello"),
        Some(hello)
    );
    assert!(buf.is_empty());

    // 预认证 codec 遇到认证后帧头（REQUEST 带 0xFFFFFFFF 长度）：先类型/阶段校验即 TypeNotAllowed。
    let mut buf = BytesMut::from(&raw_header(0x01, 0, 1, u32::MAX)[..]);
    assert!(matches!(
        pre.decode_from(&mut buf),
        Err(ProtoError::TypeNotAllowed {
            phase: Phase::PreAuth,
            ..
        })
    ));
    // 合法 10 字节长的心跳帧仍可在认证后 codec 解码（payload 为空）。
    let post = FrameCodec::post_auth(1024).expect("limits");
    let mut buf = BytesMut::from(&raw_frame(0x06, 0, 0, &[])[..]);
    assert_eq!(
        post.decode_from(&mut buf).expect("heartbeat"),
        Some(Frame::new(FrameType::Heartbeat, 0, 0, Bytes::new()))
    );
    assert!(buf.is_empty());
}
