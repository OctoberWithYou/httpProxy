//! 类型化协议错误 [`ProtoError`]。
//!
//! 所有解码/校验函数只返回本错误类型，不 panic、不越界；错误消息只包含字段名、长度/取值与原因，
//! 不包含令牌、请求体或响应体内容。帧级变体（[`ProtoError::UnknownType`]、
//! [`ProtoError::TypeNotAllowed`]、[`ProtoError::InvalidFlags`]、[`ProtoError::InvalidStreamId`]、
//! [`ProtoError::TooLarge`] 等）在读取/分配 payload 之前就会产生。

use thiserror::Error;

use crate::frame::{FrameType, Phase};

/// HPX3 v3 编解码与帧校验错误。
#[derive(Debug, Error)]
pub enum ProtoError {
    /// 输入在读取 `context` 时提前结束，还需要 `needed` 个字节。
    #[error("truncated input while reading {context}: need {needed} more byte(s)")]
    Truncated {
        /// 正在读取的字段或结构名。
        context: &'static str,
        /// 仍缺少的字节数。
        needed: usize,
    },

    /// `str` 字段（或 `bstr` 按 UTF-8 解释的字段）不是合法 UTF-8。
    #[error("invalid UTF-8 in {field}")]
    InvalidUtf8 {
        /// 出错的字段名。
        field: &'static str,
    },

    /// 预认证消息的魔数不是 `HPX3`。
    #[error("invalid HPX3 magic {found:02X?} (expected 48 50 58 33)")]
    InvalidMagic {
        /// 实际读到的 4 字节魔数。
        found: [u8; 4],
    },

    /// 预认证消息的版本号不是 3。
    #[error("unsupported HPX3 version {found} (expected 3)")]
    UnsupportedVersion {
        /// 实际读到的版本号。
        found: u16,
    },

    /// 预认证消息的认证方式不是 1（实例令牌）。
    #[error("unsupported auth method {found} (expected 1 = instance token)")]
    UnsupportedAuthMethod {
        /// 实际读到的 authMethod。
        found: u8,
    },

    /// 帧头中的 type 不属于 HPX3 v3 定义的任何帧类型。
    #[error("unknown frame type 0x{0:02X}")]
    UnknownType(u8),

    /// 帧类型在语法上存在，但不允许出现在当前阶段（预认证 / 认证后）。
    #[error("frame type {frame_type:?} is not allowed during {phase:?}")]
    TypeNotAllowed {
        /// 帧类型。
        frame_type: FrameType,
        /// 当前解析阶段。
        phase: Phase,
    },

    /// flags 含保留位，或 `END_STREAM` 出现在非 `RESPONSE` 帧上。
    #[error("invalid flags 0x{flags:02X} for frame type {frame_type:?}")]
    InvalidFlags {
        /// 帧类型。
        frame_type: FrameType,
        /// 实际 flags 字节。
        flags: u8,
    },

    /// streamId 违反规则：连接级帧必须为 0；请求流帧必须位于 `1..=2^31-1`。
    #[error("invalid stream id {stream_id} for frame type {frame_type:?}")]
    InvalidStreamId {
        /// 帧类型。
        frame_type: FrameType,
        /// 实际 streamId。
        stream_id: u32,
    },

    /// 字段或 payload 长度超过协议允许上限。
    #[error("{field} length {length} exceeds maximum {max}")]
    TooLarge {
        /// 超限的字段或结构名。
        field: &'static str,
        /// 实际长度。
        length: usize,
        /// 协议允许的最大长度。
        max: usize,
    },

    /// 长度与协议要求不一致（固定长度消息、`bodyLen` 与剩余 payload 等）。
    #[error("{field} length mismatch: expected {expected}, actual {actual}")]
    LengthMismatch {
        /// 长度不匹配的字段或结构名。
        field: &'static str,
        /// 期望长度。
        expected: usize,
        /// 实际长度。
        actual: usize,
    },

    /// 消息/帧解析完成后还有多余字节。
    #[error("{context} has {extra} unexpected trailing byte(s)")]
    TrailingBytes {
        /// 被解析的结构名。
        context: &'static str,
        /// 多余字节数。
        extra: usize,
    },

    /// 字段取值/格式不合法（枚举越界、状态码越界、头名称/值含禁用字符、令牌长度非法等）。
    #[error("invalid {field}: {reason}")]
    InvalidField {
        /// 出错的字段名。
        field: &'static str,
        /// 人类可读的原因（不含秘密内容）。
        reason: String,
    },

    /// 底层 `Read`/`Write` 返回的 I/O 错误（编解码函数本身不执行任何系统调用）。
    #[error("I/O error while {operation}: {source}")]
    Io {
        /// 正在进行的同步读写操作描述。
        operation: &'static str,
        /// 底层 I/O 错误。
        #[source]
        source: std::io::Error,
    },
}

impl ProtoError {
    /// 构造 [`ProtoError::InvalidField`]（crate 内部便捷函数）。
    pub(crate) fn invalid(field: &'static str, reason: impl Into<String>) -> Self {
        Self::InvalidField {
            field,
            reason: reason.into(),
        }
    }
}
