//! HPX3 v3 帧：10 字节帧头、帧类型/标志、按阶段与类型的长度上限，以及同步 [`FrameCodec`]。
//!
//! # 帧布局（protocol.md §3）
//! ```text
//! u8  type        // 帧类型（预认证 0x20..=0x22；认证后 0x01..=0x09）
//! u8  flags       // 仅 bit0 = END_STREAM（仅 RESPONSE 使用）；其余位必须为 0
//! u32 streamId    // 0 = 连接级控制帧；请求流帧 = requestId（1..=2^31-1）
//! u32 length      // 紧随其后的 payload 字节数
//! payload[length]
//! ```
//! 所有整数均为网络字节序（大端）。解析顺序固定为：**先读满 10 字节帧头 →
//! 校验 type/阶段/flags/streamId/length → 再按已校验的长度分配并读取 payload**；任何超限或
//! 非法帧都不会触发与 `length` 成比例的分配或读取。
//!
//! # 阶段
//! - [`Phase::PreAuth`]：仅允许 `CLIENT_HELLO` / `SERVER_AUTH_OK` / `SERVER_REJECT`，`flags=0`、
//!   `streamId=0`，长度上限分别为 512 / 1024 / 512。
//! - [`Phase::PostAuth`]：仅允许 0x01..=0x09；`REQUEST` 上限为
//!   `maxRequestBodyBytes + 256 KiB`（`maxRequestBodyBytes` 来自 `SERVER_AUTH_OK`），`RESPONSE`
//!   首帧上限 192 KiB（后续帧 ≤ 64 KiB 由流层用 [`crate::validate_response_body_chunk`] 校验），
//!   `SSE_HEAD` ≤ 128 KiB，`SSE_CHUNK` 为 1..=65536 字节，`SSE_END`/`HEARTBEAT` 必须为空，
//!   `ABORT` ≤ 259 字节，`TARGET_RESULT` 精确 40 字节，`WINDOW_UPDATE` 精确 4 字节。
//!
//! [`FrameCodec`] 只处理帧外壳；各帧 payload 的字段结构由 [`crate::messages`] 中的消息类型
//! 编解码。`REQUEST` 的完整合法性需要同时满足帧上限与 [`crate::RequestMsg::decode`] 的字段校验。

use std::io::{self, Read, Write};

use bytes::{BufMut, Bytes, BytesMut};

use crate::error::ProtoError;

/// 通用帧头长度（字节）。
pub const HEADER_LEN: usize = 10;

/// `CLIENT_HELLO` 编码后 payload 上限（§4.1）。
pub const MAX_PREAUTH_HELLO: usize = 512;
/// `SERVER_AUTH_OK` 编码后 payload 上限（§4.1）。
pub const MAX_AUTH_OK: usize = 1024;
/// `SERVER_REJECT` 编码后 payload 上限（§4.1）。
pub const MAX_REJECT: usize = 512;

/// `REQUEST` payload 中除请求体外的编码余量上限（256 KiB，§4.2）。
pub const MAX_REQUEST_OVERHEAD: usize = 262_144;
/// `RESPONSE` 首帧 payload 上限（192 KiB，§4.2）。
pub const MAX_RESPONSE_FIRST_PAYLOAD: usize = 196_608;
/// `SSE_HEAD` payload 上限（128 KiB，§4.2）。
pub const MAX_SSE_HEAD_PAYLOAD: usize = 131_072;
/// `ABORT` payload 上限：`u8 code + bstr message(≤256)` = 259 字节（§4.2/§6.5）。
pub const MAX_ABORT: usize = 259;
/// `TARGET_RESULT` payload 固定长度（§6.6）。
pub const TARGET_RESULT_LEN: usize = 40;
/// `WINDOW_UPDATE` payload 固定长度（§6.7）。
pub const WINDOW_UPDATE_LEN: usize = 4;
/// v1 单块上限：后续 `RESPONSE` 帧与 `SSE_CHUNK` payload 最大字节数（64 KiB）。
pub const MAX_CHUNK: usize = 65_536;
/// v1 每流初始信用窗口字节数（1 MiB，`SERVER_AUTH_OK.initialStreamWindowBytes` 固定值）。
pub const INITIAL_WINDOW: u32 = 1_048_576;
/// `maxRequestBodyBytes` 的协议硬上限（1 GiB，§4.2/§5.2）。
pub const MAX_BODY_HARD_LIMIT: usize = 1_073_741_824;
/// `maxRequestBodyBytes` 的协议下限（1024 字节，§5.2）。
pub const MIN_MAX_REQUEST_BODY_BYTES: u32 = 1024;
/// 请求流帧允许的最大 `streamId`（`2^31 - 1`，§3/§7.1）。
pub const MAX_STREAM_ID: u32 = 0x7FFF_FFFF;

/// 帧标志常量：`Flags::END_STREAM`（0x01，仅 `RESPONSE` 可使用）。
///
/// 其余位（`0xFE`）均为保留位，出现非零即协议错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Flags;

impl Flags {
    /// 末帧标志：仅 `RESPONSE` 帧允许置位，表示该流响应体完整结束。
    pub const END_STREAM: u8 = 0x01;
    /// 保留位掩码（除 `END_STREAM` 外的全部位；置位即协议错误）。
    pub const RESERVED_MASK: u8 = !Self::END_STREAM;
}

/// 帧所属的连接阶段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    /// 预认证阶段：TLS 之上的明文帧（未压缩），仅 `CLIENT_HELLO`/`SERVER_AUTH_OK`/`SERVER_REJECT`。
    PreAuth,
    /// 认证后阶段：zstd 流内的业务/控制帧（0x01..=0x09）。
    PostAuth,
}

/// HPX3 v3 帧类型（`type` 字节）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FrameType {
    /// `0x01`：请求（S→C，每流恰一帧，携带完整请求与请求体）。
    Request = 0x01,
    /// `0x02`：普通响应（C→S，首帧含 status+headers+体前缀，后续帧纯体）。
    Response = 0x02,
    /// `0x03`：SSE 响应头/状态（C→S）。
    SseHead = 0x03,
    /// `0x04`：SSE 数据块（C→S，1..=65536 字节非空原始字节）。
    SseChunk = 0x04,
    /// `0x05`：SSE 正常结束（C→S，空 payload）。
    SseEnd = 0x05,
    /// `0x06`：心跳（双向，空 payload，streamId=0）。
    Heartbeat = 0x06,
    /// `0x07`：流中止/取消（双向，`u8 code + bstr message`）。
    Abort = 0x07,
    /// `0x08`：目标侧结果/统计（C→S，精确 40 字节）。
    TargetResult = 0x08,
    /// `0x09`：归还流控信用（v1 为 S→C，精确 4 字节）。
    WindowUpdate = 0x09,
    /// `0x20`：预认证客户端问候（C→S）。
    ClientHello = 0x20,
    /// `0x21`：预认证认证成功及连接参数（S→C）。
    ServerAuthOk = 0x21,
    /// `0x22`：预认证认证/协议拒绝（S→C）。
    ServerReject = 0x22,
}

impl FrameType {
    /// 由线上 `type` 字节得到帧类型；未定义的类型返回 `None`。
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0x01 => Some(Self::Request),
            0x02 => Some(Self::Response),
            0x03 => Some(Self::SseHead),
            0x04 => Some(Self::SseChunk),
            0x05 => Some(Self::SseEnd),
            0x06 => Some(Self::Heartbeat),
            0x07 => Some(Self::Abort),
            0x08 => Some(Self::TargetResult),
            0x09 => Some(Self::WindowUpdate),
            0x20 => Some(Self::ClientHello),
            0x21 => Some(Self::ServerAuthOk),
            0x22 => Some(Self::ServerReject),
            _ => None,
        }
    }

    /// 线上 `type` 字节。
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// 该帧类型所属的连接阶段。
    pub const fn phase(self) -> Phase {
        match self {
            Self::ClientHello | Self::ServerAuthOk | Self::ServerReject => Phase::PreAuth,
            _ => Phase::PostAuth,
        }
    }

    /// 是否为预认证阶段帧（0x20..=0x22）。
    pub const fn is_pre_auth(self) -> bool {
        matches!(self.phase(), Phase::PreAuth)
    }

    /// 是否为连接级帧（`CLIENT_HELLO`/`SERVER_AUTH_OK`/`SERVER_REJECT`/`HEARTBEAT`），
    /// 此类帧的 `streamId` 必须为 0。
    pub const fn is_connection_level(self) -> bool {
        matches!(
            self,
            Self::ClientHello | Self::ServerAuthOk | Self::ServerReject | Self::Heartbeat
        )
    }

    /// 是否为按 `requestId` 归属的请求流帧（认证后除 `HEARTBEAT` 外的全部类型）。
    pub const fn is_stream_frame(self) -> bool {
        !self.is_connection_level()
    }

    /// 是否计入每流信用窗口（仅 `RESPONSE` 与 `SSE_CHUNK`，§8.1）。
    pub const fn is_flow_controlled(self) -> bool {
        matches!(self, Self::Response | Self::SseChunk)
    }

    /// 协议/指标使用的类型名（§13；预认证帧不计入隧道 by-type，仅用于日志诊断）。
    pub const fn name(self) -> &'static str {
        match self {
            Self::Request => "REQUEST",
            Self::Response => "RESPONSE",
            Self::SseHead => "SSE_HEAD",
            Self::SseChunk => "SSE_CHUNK",
            Self::SseEnd => "SSE_END",
            Self::Heartbeat => "HEARTBEAT",
            Self::Abort => "ABORT",
            Self::TargetResult => "TARGET_RESULT",
            Self::WindowUpdate => "WINDOW_UPDATE",
            Self::ClientHello => "CLIENT_HELLO",
            Self::ServerAuthOk => "SERVER_AUTH_OK",
            Self::ServerReject => "SERVER_REJECT",
        }
    }
}

impl TryFrom<u8> for FrameType {
    type Error = ProtoError;

    /// 未定义的类型字节返回 [`ProtoError::UnknownType`]。
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::from_u8(value).ok_or(ProtoError::UnknownType(value))
    }
}

/// 帧解析/编码上下文：所处阶段与 `maxRequestBodyBytes`（来自 `SERVER_AUTH_OK`，仅认证后使用）。
///
/// 通过 [`FrameLimits::pre_auth`] / [`FrameLimits::post_auth`] 构造，保证内部取值合法。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameLimits {
    phase: Phase,
    max_request_body_bytes: u32,
}

impl FrameLimits {
    /// 预认证阶段上下文：仅允许 0x20..=0x22，`maxRequestBodyBytes` 不适用（内部记为 0）。
    pub const fn pre_auth() -> Self {
        Self {
            phase: Phase::PreAuth,
            max_request_body_bytes: 0,
        }
    }

    /// 认证后阶段上下文；`max_request_body_bytes` 必须位于 `1024..=1073741824`。
    ///
    /// # 错误
    /// 越界时返回 [`ProtoError::InvalidField`]（`field = "maxRequestBodyBytes"`）。
    pub fn post_auth(max_request_body_bytes: u32) -> Result<Self, ProtoError> {
        if max_request_body_bytes < MIN_MAX_REQUEST_BODY_BYTES
            || max_request_body_bytes as usize > MAX_BODY_HARD_LIMIT
        {
            return Err(ProtoError::invalid(
                "maxRequestBodyBytes",
                format!("must be in 1024..=1073741824, got {max_request_body_bytes}"),
            ));
        }
        Ok(Self {
            phase: Phase::PostAuth,
            max_request_body_bytes,
        })
    }

    /// 当前阶段。
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    /// `SERVER_AUTH_OK` 下发的 `maxRequestBodyBytes`（预认证上下文为 0）。
    pub const fn max_request_body_bytes(&self) -> u32 {
        self.max_request_body_bytes
    }

    /// 给定帧类型在当前上下文中的 payload 长度上限；该阶段不允许的类型返回 `None`。
    pub const fn max_payload_len(&self, frame_type: FrameType) -> Option<usize> {
        match (self.phase, frame_type) {
            (Phase::PreAuth, FrameType::ClientHello) => Some(MAX_PREAUTH_HELLO),
            (Phase::PreAuth, FrameType::ServerAuthOk) => Some(MAX_AUTH_OK),
            (Phase::PreAuth, FrameType::ServerReject) => Some(MAX_REJECT),
            (Phase::PostAuth, FrameType::Request) => {
                Some(self.max_request_body_bytes as usize + MAX_REQUEST_OVERHEAD)
            }
            (Phase::PostAuth, FrameType::Response) => Some(MAX_RESPONSE_FIRST_PAYLOAD),
            (Phase::PostAuth, FrameType::SseHead) => Some(MAX_SSE_HEAD_PAYLOAD),
            (Phase::PostAuth, FrameType::SseChunk) => Some(MAX_CHUNK),
            (Phase::PostAuth, FrameType::SseEnd | FrameType::Heartbeat) => Some(0),
            (Phase::PostAuth, FrameType::Abort) => Some(MAX_ABORT),
            (Phase::PostAuth, FrameType::TargetResult) => Some(TARGET_RESULT_LEN),
            (Phase::PostAuth, FrameType::WindowUpdate) => Some(WINDOW_UPDATE_LEN),
            _ => None,
        }
    }
}

/// 已解析的 10 字节帧头（字段均经过当前 [`FrameLimits`] 校验）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameHeader {
    /// 帧类型。
    pub typ: FrameType,
    /// 标志字节（仅 `RESPONSE` 可为 0 或 `Flags::END_STREAM`，其余必须为 0）。
    pub flags: u8,
    /// 流 ID（连接级帧为 0；请求流帧为 1..=2^31-1）。
    pub stream_id: u32,
    /// payload 字节数（已经过类型上限与固定长度校验）。
    pub length: u32,
}

impl FrameHeader {
    /// 直接构造帧头；不进行校验（校验请用 [`FrameHeader::validate`] 或在解析/编码时进行）。
    pub const fn new(typ: FrameType, flags: u8, stream_id: u32, length: u32) -> Self {
        Self {
            typ,
            flags,
            stream_id,
            length,
        }
    }

    /// 解析并校验 10 字节帧头；`bytes` 至少 10 字节，超出部分被忽略。
    ///
    /// 校验顺序：type（未知 → [`ProtoError::UnknownType`]）→ 阶段允许性
    /// （[`ProtoError::TypeNotAllowed`]）→ flags（[`ProtoError::InvalidFlags`]）→ streamId
    /// （[`ProtoError::InvalidStreamId`]）→ length（[`ProtoError::TooLarge`] /
    /// [`ProtoError::LengthMismatch`] / [`ProtoError::InvalidField`]）。本函数不分配内存。
    ///
    /// # 错误
    /// `bytes.len() < 10` 返回 [`ProtoError::Truncated`]；其余见上述校验。
    pub fn decode(bytes: &[u8], limits: &FrameLimits) -> Result<Self, ProtoError> {
        if bytes.len() < HEADER_LEN {
            return Err(ProtoError::Truncated {
                context: "frame header",
                needed: HEADER_LEN - bytes.len(),
            });
        }
        let raw_type = bytes[0];
        let frame_type = FrameType::from_u8(raw_type).ok_or(ProtoError::UnknownType(raw_type))?;
        let flags = bytes[1];
        let stream_id = u32::from_be_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
        let length = u32::from_be_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]);
        let header = Self {
            typ: frame_type,
            flags,
            stream_id,
            length,
        };
        header.validate(limits)?;
        Ok(header)
    }

    /// 编码为 10 字节大端帧头（不进行校验）。
    pub fn encode(&self) -> [u8; HEADER_LEN] {
        let mut out = [0u8; HEADER_LEN];
        out[0] = self.typ.as_u8();
        out[1] = self.flags;
        out[2..6].copy_from_slice(&self.stream_id.to_be_bytes());
        out[6..10].copy_from_slice(&self.length.to_be_bytes());
        out
    }

    /// 按当前 [`FrameLimits`] 校验帧头各字段（语义同 [`FrameHeader::decode`]，不解析字节）。
    pub fn validate(&self, limits: &FrameLimits) -> Result<(), ProtoError> {
        let Some(max) = limits.max_payload_len(self.typ) else {
            return Err(ProtoError::TypeNotAllowed {
                frame_type: self.typ,
                phase: limits.phase(),
            });
        };
        // 保留位必须为 0；END_STREAM 只允许出现在认证后 RESPONSE 帧。
        let end_stream = self.flags & Flags::END_STREAM != 0;
        if self.flags & Flags::RESERVED_MASK != 0 || (end_stream && self.typ != FrameType::Response)
        {
            return Err(ProtoError::InvalidFlags {
                frame_type: self.typ,
                flags: self.flags,
            });
        }
        if self.typ.is_connection_level() {
            if self.stream_id != 0 {
                return Err(ProtoError::InvalidStreamId {
                    frame_type: self.typ,
                    stream_id: self.stream_id,
                });
            }
        } else if self.stream_id == 0 || self.stream_id > MAX_STREAM_ID {
            return Err(ProtoError::InvalidStreamId {
                frame_type: self.typ,
                stream_id: self.stream_id,
            });
        }
        let length = self.length as usize;
        if length > max {
            return Err(ProtoError::TooLarge {
                field: "frame payload",
                length,
                max,
            });
        }
        match self.typ {
            FrameType::SseChunk if length == 0 => {
                return Err(ProtoError::invalid(
                    "SSE_CHUNK length",
                    "must be in 1..=65536",
                ));
            }
            FrameType::SseEnd | FrameType::Heartbeat if length != 0 => {
                return Err(ProtoError::LengthMismatch {
                    field: "frame payload length",
                    expected: 0,
                    actual: length,
                });
            }
            FrameType::TargetResult if length != TARGET_RESULT_LEN => {
                return Err(ProtoError::LengthMismatch {
                    field: "TARGET_RESULT payload length",
                    expected: TARGET_RESULT_LEN,
                    actual: length,
                });
            }
            FrameType::WindowUpdate if length != WINDOW_UPDATE_LEN => {
                return Err(ProtoError::LengthMismatch {
                    field: "WINDOW_UPDATE payload length",
                    expected: WINDOW_UPDATE_LEN,
                    actual: length,
                });
            }
            _ => {}
        }
        Ok(())
    }
}

/// 一个完整帧：帧头字段 + payload 字节（payload 的字段结构由 [`crate::messages`] 解释）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// 帧类型。
    pub typ: FrameType,
    /// 标志字节。
    pub flags: u8,
    /// 流 ID。
    pub stream_id: u32,
    /// payload 原始字节；长度上限与固定长度规则由编码/解码时的 [`FrameLimits`] 校验。
    pub payload: Bytes,
}

impl Frame {
    /// 构造帧（不校验；编码时校验）。
    pub fn new(typ: FrameType, flags: u8, stream_id: u32, payload: impl Into<Bytes>) -> Self {
        Self {
            typ,
            flags,
            stream_id,
            payload: payload.into(),
        }
    }

    /// 由自身字段与 `payload.len()` 计算并校验帧头。
    ///
    /// # 错误
    /// payload 长度超出 `u32` 表示范围或违反 `limits` 规则时返回 [`ProtoError`]。
    pub fn header(&self, limits: &FrameLimits) -> Result<FrameHeader, ProtoError> {
        let length = u32::try_from(self.payload.len()).map_err(|_| ProtoError::TooLarge {
            field: "frame payload",
            length: self.payload.len(),
            max: u32::MAX as usize,
        })?;
        let header = FrameHeader {
            typ: self.typ,
            flags: self.flags,
            stream_id: self.stream_id,
            length,
        };
        header.validate(limits)?;
        Ok(header)
    }

    /// 编码为完整帧字节（10 字节头 + payload）；校验失败时不返回任何字节。
    pub fn encode(&self, limits: &FrameLimits) -> Result<Bytes, ProtoError> {
        let header = self.header(limits)?;
        let mut out = BytesMut::with_capacity(HEADER_LEN + self.payload.len());
        out.put_slice(&header.encode());
        out.put_slice(&self.payload);
        Ok(out.freeze())
    }

    /// 解析**恰好一个**完整帧；不足返回 [`ProtoError::Truncated`]，多余字节返回
    /// [`ProtoError::TrailingBytes`]。流式/缓冲增量解析请用 [`FrameCodec::decode_from`] 或
    /// [`FrameCodec::read_frame`]。
    ///
    /// 帧头校验失败时不会读取/复制 payload（即使输入提供了 payload）。
    pub fn decode(bytes: &[u8], limits: &FrameLimits) -> Result<Self, ProtoError> {
        let header = FrameHeader::decode(bytes, limits)?;
        let total = HEADER_LEN + header.length as usize;
        if bytes.len() < total {
            return Err(ProtoError::Truncated {
                context: "frame payload",
                needed: total - bytes.len(),
            });
        }
        if bytes.len() > total {
            return Err(ProtoError::TrailingBytes {
                context: "frame",
                extra: bytes.len() - total,
            });
        }
        Ok(Self {
            typ: header.typ,
            flags: header.flags,
            stream_id: header.stream_id,
            payload: Bytes::copy_from_slice(&bytes[HEADER_LEN..total]),
        })
    }
}

/// 同步帧编解码器：绑定一个 [`FrameLimits`] 上下文，提供字节缓冲、`Read`、`Write` 三种入口。
///
/// 所有入口共享同一套“先校验帧头、后触碰 payload”的规则：
/// - [`FrameCodec::decode_from`]：从 `BytesMut` 增量切帧，头部不完整或 payload 不完整时返回
///   `Ok(None)` 等待更多字节；**帧头一旦可解析且非法立即返回错误**（不等 payload 到齐）；
/// - [`FrameCodec::read_frame`]：从同步 `Read` 读取；在帧边界遇到干净 EOF 返回 `Ok(None)`，
///   半帧 EOF 返回 [`ProtoError::Truncated`]；帧头非法时不会继续读取 payload；
/// - [`FrameCodec::write_frame`] / [`FrameCodec::encode_frame`]：编码前执行与解码相同的校验。
#[derive(Debug, Clone)]
pub struct FrameCodec {
    limits: FrameLimits,
}

impl FrameCodec {
    /// 用已构造的上下文创建编解码器。
    pub const fn new(limits: FrameLimits) -> Self {
        Self { limits }
    }

    /// 预认证阶段编解码器（仅 0x20..=0x22，未压缩明文帧）。
    pub const fn pre_auth() -> Self {
        Self {
            limits: FrameLimits::pre_auth(),
        }
    }

    /// 认证后阶段编解码器；`max_request_body_bytes` 取自 `SERVER_AUTH_OK`。
    ///
    /// # 错误
    /// 越界时返回 [`ProtoError::InvalidField`]。
    pub fn post_auth(max_request_body_bytes: u32) -> Result<Self, ProtoError> {
        Ok(Self {
            limits: FrameLimits::post_auth(max_request_body_bytes)?,
        })
    }

    /// 当前生效的上限上下文。
    pub const fn limits(&self) -> &FrameLimits {
        &self.limits
    }

    /// 把帧编码为完整字节（不写入任何 writer）。
    pub fn encode_frame(&self, frame: &Frame) -> Result<Bytes, ProtoError> {
        frame.encode(&self.limits)
    }

    /// 解码恰好一个完整帧（语义同 [`Frame::decode`]）。
    pub fn decode_frame(&self, bytes: &[u8]) -> Result<Frame, ProtoError> {
        Frame::decode(bytes, &self.limits)
    }

    /// 从同步 reader 读取一个帧。
    ///
    /// 返回 `Ok(None)` 表示在**帧边界**遇到 EOF（正常连接结束）；若只读到部分帧头/部分 payload
    /// 则返回 [`ProtoError::Truncated`]。帧头校验失败时返回相应错误且不再读取 payload。
    /// 阻塞/I/O 语义由调用方提供的 `Read` 决定；本函数不执行 flush、不设超时。
    ///
    /// # 错误
    /// 非法帧头/长度返回对应 [`ProtoError`]；`Read` 自身错误包装为 [`ProtoError::Io`]。
    pub fn read_frame<R: Read + ?Sized>(
        &self,
        reader: &mut R,
    ) -> Result<Option<Frame>, ProtoError> {
        let mut header_bytes = [0u8; HEADER_LEN];
        let mut filled = 0usize;
        while filled < HEADER_LEN {
            match reader.read(&mut header_bytes[filled..]) {
                Ok(0) => {
                    if filled == 0 {
                        return Ok(None);
                    }
                    return Err(ProtoError::Truncated {
                        context: "frame header",
                        needed: HEADER_LEN - filled,
                    });
                }
                Ok(n) => filled += n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(source) => {
                    return Err(ProtoError::Io {
                        operation: "reading frame header",
                        source,
                    });
                }
            }
        }
        // 先校验再分配：非法帧头在这里直接返回，绝不读取或分配 length 字节。
        let header = FrameHeader::decode(&header_bytes, &self.limits)?;
        let length = header.length as usize;
        let mut payload = vec![0u8; length];
        let mut filled = 0usize;
        while filled < length {
            match reader.read(&mut payload[filled..]) {
                Ok(0) => {
                    return Err(ProtoError::Truncated {
                        context: "frame payload",
                        needed: length - filled,
                    });
                }
                Ok(n) => filled += n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(source) => {
                    return Err(ProtoError::Io {
                        operation: "reading frame payload",
                        source,
                    });
                }
            }
        }
        Ok(Some(Frame {
            typ: header.typ,
            flags: header.flags,
            stream_id: header.stream_id,
            payload: Bytes::from(payload),
        }))
    }

    /// 把帧写入同步 writer（一次 `write_all`，不 flush；调用方负责 flush 与压缩流边界）。
    ///
    /// # 错误
    /// 帧校验失败返回对应 [`ProtoError`]（此时不写入任何字节）；写入失败包装为
    /// [`ProtoError::Io`]。
    pub fn write_frame<W: Write + ?Sized>(
        &self,
        writer: &mut W,
        frame: &Frame,
    ) -> Result<(), ProtoError> {
        let bytes = self.encode_frame(frame)?;
        writer.write_all(&bytes).map_err(|source| ProtoError::Io {
            operation: "writing frame",
            source,
        })
    }

    /// 从 `BytesMut` 缓冲区增量解析一个帧（零拷贝 payload）。
    ///
    /// - 可用字节不足 10：返回 `Ok(None)`，缓冲区不变；
    /// - 帧头可解析但非法：立即返回错误（不等待 payload），缓冲区不变；
    /// - payload 不完整：返回 `Ok(None)`，缓冲区不变；
    /// - 完整帧：从缓冲区头部切走该帧并返回（余下字节留给下一次调用）。
    ///
    /// # 错误
    /// 帧头校验失败返回对应 [`ProtoError`]。
    pub fn decode_from(&self, buf: &mut BytesMut) -> Result<Option<Frame>, ProtoError> {
        if buf.len() < HEADER_LEN {
            return Ok(None);
        }
        let header = FrameHeader::decode(&buf[..HEADER_LEN], &self.limits)?;
        let total = HEADER_LEN + header.length as usize;
        if buf.len() < total {
            return Ok(None);
        }
        let frame_bytes = buf.split_to(total).freeze();
        let payload = frame_bytes.slice(HEADER_LEN..);
        Ok(Some(Frame {
            typ: header.typ,
            flags: header.flags,
            stream_id: header.stream_id,
            payload,
        }))
    }
}
