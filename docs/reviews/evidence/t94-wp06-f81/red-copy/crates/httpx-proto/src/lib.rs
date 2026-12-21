//! `httpx-proto` —— HPX3 v3（`HPX3` / version 3）线缆编解码，纯同步、无网络/TLS/运行时依赖。
//!
//! 负责工作包：WP-03（architecture §4.3 / §5.5，规范见 `docs/protocol.md`）。本 crate 是
//! 服务端与客户端共享的**唯一**线缆编解码来源：只做内存中的字节 ↔ 结构转换，不执行系统调用、
//! 不启动线程/任务、不依赖 `tokio` 或 TLS。
//!
//! # 模块
//! - [`frame`]：帧类型 [`FrameType`]、标志 [`Flags`]、10 字节帧头 [`FrameHeader`]、阶段/长度
//!   上限 [`FrameLimits`]、完整帧 [`Frame`] 与同步编解码器 [`FrameCodec`]（`BytesMut` 增量切帧、
//!   `Read`、`Write` 三种入口）。
//! - [`codec`]：大端整数、`bstr`、`str`、头部块 [`HeaderField`] 与 [`Reader`] / [`Writer`]；
//!   头部块 65535 字节总长、条数/名称/值数量/值内容限制在此统一实现。
//! - [`messages`]：预认证消息 [`ClientHello`]、[`ServerAuthOk`]、[`ServerReject`]；认证后消息
//!   [`RequestMsg`]、[`ResponseFirst`]、[`SseHead`]、[`AbortMsg`]、[`TargetResultMsg`]、
//!   [`WindowUpdate`]、[`Heartbeat`]，以及枚举元数据 [`AbortCode`] / [`RejectCode`] /
//!   [`ErrorKind`] / [`TargetOutcome`] / [`TargetScheme`]。
//! - [`error`]：[`ProtoError`]（截断/超长/非法帧头/非法字段等类型化错误）。
//!
//! # 严格性（protocol.md §3/§4/§11）
//! - **先校验再分配**：解析帧头后立即校验 type/阶段/flags/streamId/length；超限或非法帧不会
//!   触发与 `length` 成比例的分配或读取。`0xFFFFFFFF` 之类的长度炸弹在帧头阶段即被拒绝。
//! - **精确长度**：固定长度消息（`TARGET_RESULT` 40 字节、`WINDOW_UPDATE` 4 字节、
//!   `HEARTBEAT`/`SSE_END` 空 payload、`SSE_CHUNK` 非空且 ≤65536、`ABORT` ≤259）在帧头与
//!   消息层双重校验；可变消息拒绝多余字节（[`ProtoError::TrailingBytes`]）。
//! - **严格字段**：预认证 magic/version/authMethod、枚举取值、数值范围、UTF-8、方法白名单、
//!   头部块限制都在 `encode` 与 `decode` 两侧执行；错误不包含秘密内容，不 panic。
//! - **阶段隔离**：预认证只允许 0x20..=0x22（未压缩明文）；认证后只允许 0x01..=0x09，
//!   类型跨阶段使用即 [`ProtoError::TypeNotAllowed`]。
//!
//! # 示例
//! ```
//! use httpx_proto::{Frame, FrameCodec, FrameType, Heartbeat};
//!
//! let codec = FrameCodec::post_auth(1024).expect("valid maxRequestBodyBytes");
//! let frame = Frame::new(FrameType::Heartbeat, 0, 0, Heartbeat.encode());
//! let bytes = codec.encode_frame(&frame).expect("valid heartbeat frame");
//! assert_eq!(bytes.as_ref(), &[0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
//! let decoded = codec.decode_frame(&bytes).expect("decode heartbeat");
//! assert_eq!(decoded, frame);
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod codec;
pub mod error;
pub mod frame;
pub mod messages;

pub use codec::{
    HeaderField, Reader, Writer, MAX_BSTR_LEN, MAX_HEADERS, MAX_HEADERS_BLOCK_LEN,
    MAX_HEADER_NAME_LEN, MAX_HEADER_VALUES, MAX_HEADER_VALUE_LEN,
};
pub use error::ProtoError;
pub use frame::{
    Flags, Frame, FrameCodec, FrameHeader, FrameLimits, FrameType, Phase, HEADER_LEN,
    INITIAL_WINDOW, MAX_ABORT, MAX_AUTH_OK, MAX_BODY_HARD_LIMIT, MAX_CHUNK, MAX_PREAUTH_HELLO,
    MAX_REJECT, MAX_REQUEST_OVERHEAD, MAX_RESPONSE_FIRST_PAYLOAD, MAX_SSE_HEAD_PAYLOAD,
    MAX_STREAM_ID, MIN_MAX_REQUEST_BODY_BYTES, TARGET_RESULT_LEN, WINDOW_UPDATE_LEN,
};
pub use messages::{
    validate_response_body_chunk, validate_sse_chunk, AbortCode, AbortMsg, ClientHello, ErrorKind,
    Heartbeat, RejectCode, RequestMsg, ResponseFirst, ServerAuthOk, ServerReject, SseHead,
    TargetOutcome, TargetResultMsg, TargetScheme, WindowUpdate, AUTH_METHOD_TOKEN, HELLO_MAGIC,
    MAX_ABORT_MESSAGE_LEN, MAX_CLIENT_ID_LEN, MAX_COMPRESSION_LEVEL,
    MAX_HEARTBEAT_INTERVAL_SECONDS, MAX_REJECT_MESSAGE_LEN, MAX_TARGET_CONNECT_TIMEOUT_MS,
    MAX_TARGET_HOST_LEN, MAX_TARGET_RESPONSE_HEADER_TIMEOUT_MS, MAX_TOKEN_LEN,
    MIN_COMPRESSION_LEVEL, MIN_HEARTBEAT_INTERVAL_SECONDS, MIN_TARGET_CONNECT_TIMEOUT_MS,
    MIN_TARGET_RESPONSE_HEADER_TIMEOUT_MS, MIN_TOKEN_LEN, PROTOCOL_VERSION,
};
