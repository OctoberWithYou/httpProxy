//! HPX3 v3 消息：预认证握手与认证后业务/控制帧 payload 的严格编解码（纯函数、无 I/O）。
//!
//! 约定：
//! - 各消息的 `encode()` 只产出**payload**（不含 10 字节帧头）；用 [`crate::Frame`] /
//!   [`crate::FrameCodec`] 加帧头与发送。`decode(payload)` 接收帧头之后的 payload 字节。
//! - `encode` 在写入前校验全部字段范围/长度/字符约束；`decode` 先检查整体长度上限，再逐字段
//!   读取并校验，任何截断/超长/非法字段/多余字节都返回 [`ProtoError`]，不 panic、不按声明长度
//!   做无界分配。
//! - 多字节整数全部大端；`bstr` 为 `u16 len` + 字节；`str` 为 UTF-8 的 `bstr`。
//! - `REQUEST` 的 `raw_target` 按协议是原始字节 `bstr`（保留 `%xx`、点段、`//`、空 query），
//!   因此类型为 [`Bytes`] 而非 `String`；`method`、`target_host` 等是 UTF-8 `str`。
//! - 枚举取值与范围元数据（[`AbortCode`]、[`ErrorKind`]、[`TargetOutcome`] 等）集中在本模块，
//!   供 `httpx-tunnel`/`httpx-proxy` 映射下游状态与指标，不重复硬编码。
//! - 秘密脱敏：[`ClientHello`] 的 `Debug` 为手写实现，`token` 固定显示为 `***`（不输出明文、前缀
//!   或长度），可安全用于 `{:?}`/`{:#?}` 日志与错误上下文；其余类型使用默认 `Debug`。
//! - `REQUEST` 的协商上限：[`RequestMsg::encode`] 只施加 1 GiB 硬上限；[`crate::FrameCodec::post_auth`]
//!   只约束帧总长 ≤ `maxRequestBodyBytes + 256 KiB`（不解析 `bodyLen`）。**发送侧必须使用**
//!   [`RequestMsg::encode_with_max_body`]（传入 `SERVER_AUTH_OK.maxRequestBodyBytes`），接收端
//!   [`RequestMsg::decode`] 强制 `bodyLen <= maxRequestBodyBytes`。

use bytes::Bytes;

use crate::codec::{HeaderField, Reader, Writer};
use crate::error::ProtoError;
use crate::frame::{
    INITIAL_WINDOW, MAX_ABORT, MAX_AUTH_OK, MAX_BODY_HARD_LIMIT, MAX_CHUNK, MAX_PREAUTH_HELLO,
    MAX_REJECT, MAX_REQUEST_OVERHEAD, MAX_RESPONSE_FIRST_PAYLOAD, MAX_SSE_HEAD_PAYLOAD,
    MIN_MAX_REQUEST_BODY_BYTES, TARGET_RESULT_LEN, WINDOW_UPDATE_LEN,
};

/// 预认证消息的 4 字节魔数：`"HPX3"`（`48 50 58 33`）。
pub const HELLO_MAGIC: [u8; 4] = *b"HPX3";
/// HPX3 协议版本号（仅 version=3）。
pub const PROTOCOL_VERSION: u16 = 3;
/// 唯一支持的认证方式：`1` = 实例 `tunnelToken`。
pub const AUTH_METHOD_TOKEN: u8 = 1;

/// `CLIENT_HELLO.token` 的最小字节长度。
pub const MIN_TOKEN_LEN: usize = 16;
/// `CLIENT_HELLO.token` 的最大字节长度。
pub const MAX_TOKEN_LEN: usize = 128;
/// `CLIENT_HELLO.clientId` 的最大字节长度（可为空）。
pub const MAX_CLIENT_ID_LEN: usize = 64;
/// `SERVER_AUTH_OK.targetHost` 的最大字节长度（最小 1）。
pub const MAX_TARGET_HOST_LEN: usize = 253;
/// `SERVER_AUTH_OK.compressionLevel` 最小值（zstd 级别 1）。
pub const MIN_COMPRESSION_LEVEL: u8 = 1;
/// `SERVER_AUTH_OK.compressionLevel` 最大值（zstd 级别 22）。
pub const MAX_COMPRESSION_LEVEL: u8 = 22;
/// `heartbeatIntervalSeconds` 最小值（秒）。
pub const MIN_HEARTBEAT_INTERVAL_SECONDS: u32 = 1;
/// `heartbeatIntervalSeconds` 最大值（秒）。
pub const MAX_HEARTBEAT_INTERVAL_SECONDS: u32 = 3600;
/// `targetConnectTimeoutMs` 最小值（毫秒）。
pub const MIN_TARGET_CONNECT_TIMEOUT_MS: u32 = 100;
/// `targetConnectTimeoutMs` 最大值（毫秒）。
pub const MAX_TARGET_CONNECT_TIMEOUT_MS: u32 = 600_000;
/// `targetResponseHeaderTimeoutMs` 最小值（毫秒）。
pub const MIN_TARGET_RESPONSE_HEADER_TIMEOUT_MS: u32 = 100;
/// `targetResponseHeaderTimeoutMs` 最大值（毫秒）。
pub const MAX_TARGET_RESPONSE_HEADER_TIMEOUT_MS: u32 = 3_600_000;
/// `SERVER_REJECT.message` 的最大 UTF-8 字节长度。
pub const MAX_REJECT_MESSAGE_LEN: usize = 256;
/// `ABORT.message` 的最大 UTF-8 字节长度。
pub const MAX_ABORT_MESSAGE_LEN: usize = 256;

/// 目标协议方案（`SERVER_AUTH_OK.targetScheme`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TargetScheme {
    /// `0` = HTTP。
    Http = 0,
    /// `1` = HTTPS。
    Https = 1,
}

impl TargetScheme {
    /// 线上字节值。
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// 小写方案名（`"http"` / `"https"`）。
    pub const fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

impl TryFrom<u8> for TargetScheme {
    type Error = ProtoError;

    /// 仅 0/1 合法；其余返回 [`ProtoError::InvalidField`]（`field = "targetScheme"`）。
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Http),
            1 => Ok(Self::Https),
            other => Err(ProtoError::invalid(
                "targetScheme",
                format!("must be 0 (http) or 1 (https), got {other}"),
            )),
        }
    }
}

/// `SERVER_REJECT.code`（protocol.md §5.3）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RejectCode {
    /// `1`：magic/version/authMethod/字段非法或首帧非 `CLIENT_HELLO` → 客户端退出码 1，不重试。
    BadVersion = 1,
    /// `2`：令牌缺失/不匹配/长度非法/已轮换 → 客户端退出码 2，不重试。
    AuthFailed = 2,
    /// `3`：实例正在停止/不可服务 → 客户端按可重试连接失败处理（退避重连）。
    InstanceUnavailable = 3,
    /// `4`：预认证帧畸形/超上限 → 客户端退出码 1，不重试。
    ProtocolError = 4,
    /// `5`：服务端内部错误 → 客户端退出码 1，不重试。
    Internal = 5,
}

impl RejectCode {
    /// 协议/日志名称。
    pub const fn name(self) -> &'static str {
        match self {
            Self::BadVersion => "BAD_VERSION",
            Self::AuthFailed => "AUTH_FAILED",
            Self::InstanceUnavailable => "INSTANCE_UNAVAILABLE",
            Self::ProtocolError => "PROTOCOL_ERROR",
            Self::Internal => "INTERNAL",
        }
    }

    /// 线上字节值（1..=5）。
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// 客户端收到该拒绝码时的退出码（`INSTANCE_UNAVAILABLE` 可重试，返回 `None`）。
    pub const fn client_exit_code(self) -> Option<u8> {
        match self {
            Self::BadVersion | Self::ProtocolError | Self::Internal => Some(1),
            Self::AuthFailed => Some(2),
            Self::InstanceUnavailable => None,
        }
    }
}

impl TryFrom<u8> for RejectCode {
    type Error = ProtoError;

    /// 仅 1..=5 合法；其余返回 [`ProtoError::InvalidField`]（`field = "code"`）。
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::BadVersion),
            2 => Ok(Self::AuthFailed),
            3 => Ok(Self::InstanceUnavailable),
            4 => Ok(Self::ProtocolError),
            5 => Ok(Self::Internal),
            other => Err(ProtoError::invalid(
                "code",
                format!("unknown SERVER_REJECT code {other}"),
            )),
        }
    }
}

/// `ABORT.code`（1..=10）与下游映射/方向元数据（protocol.md §6.5）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum AbortCode {
    /// `1`：目标连接被拒/DNS 失败/网络不可达 → 未发头时下游 502。
    TargetUnreachable = 1,
    /// `2`：建立目标连接超时 → 未发头时下游 504。
    TargetConnectTimeout = 2,
    /// `3`：等待目标响应头超时 → 未发头时下游 504。
    TargetResponseTimeout = 3,
    /// `4`：目标 TLS 握手/证书校验失败 → 未发头时下游 502。
    TargetTlsError = 4,
    /// `5`：目标返回畸形 HTTP/头前异常重置 → 未发头时下游 502。
    TargetProtocolError = 5,
    /// `6`：已发送 `SSE_HEAD` 或 `RESPONSE` 首帧后目标失败/中断 → 仅终止下游流。
    TargetFailedAfterHeaders = 6,
    /// `7`：下游 HTTP 客户端断开/取消该请求（S→C）→ 客户端取消目标请求。
    DownstreamClosed = 7,
    /// `8`：内部错误/无法分类（双向）→ 未发头时下游 502；已发头则终止下游。
    Internal = 8,
    /// `9`：客户端进程即将退出/连接被主动关闭 → 未发头时下游 502；已发头则终止下游。
    ClientShutdown = 9,
    /// `10`：客户端无法解析/处理该 `REQUEST` → 未发头时下游 502。
    RequestInvalid = 10,
}

impl AbortCode {
    /// 由线上字节值解析；仅 1..=10 合法，其余返回 `None`。
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::TargetUnreachable),
            2 => Some(Self::TargetConnectTimeout),
            3 => Some(Self::TargetResponseTimeout),
            4 => Some(Self::TargetTlsError),
            5 => Some(Self::TargetProtocolError),
            6 => Some(Self::TargetFailedAfterHeaders),
            7 => Some(Self::DownstreamClosed),
            8 => Some(Self::Internal),
            9 => Some(Self::ClientShutdown),
            10 => Some(Self::RequestInvalid),
            _ => None,
        }
    }

    /// 线上字节值（1..=10）。
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// 协议/日志名称（与 §6.5 表格一致，带 `TARGET_`/`DOWNSTREAM_` 等前缀）。
    pub const fn name(self) -> &'static str {
        match self {
            Self::TargetUnreachable => "TARGET_UNREACHABLE",
            Self::TargetConnectTimeout => "TARGET_CONNECT_TIMEOUT",
            Self::TargetResponseTimeout => "TARGET_RESPONSE_TIMEOUT",
            Self::TargetTlsError => "TARGET_TLS_ERROR",
            Self::TargetProtocolError => "TARGET_PROTOCOL_ERROR",
            Self::TargetFailedAfterHeaders => "TARGET_FAILED_AFTER_HEADERS",
            Self::DownstreamClosed => "DOWNSTREAM_CLOSED",
            Self::Internal => "INTERNAL",
            Self::ClientShutdown => "CLIENT_SHUTDOWN",
            Self::RequestInvalid => "REQUEST_INVALID",
        }
    }

    /// 服务端**尚未**写出下游响应头时，该 `ABORT` 应映射到的 HTTP 状态码
    /// （`502`/`504`）；已发头后仅终止下游流或不应由服务端映射的码返回 `None`。
    pub const fn downstream_status(self) -> Option<u16> {
        match self {
            Self::TargetUnreachable
            | Self::TargetTlsError
            | Self::TargetProtocolError
            | Self::Internal
            | Self::ClientShutdown
            | Self::RequestInvalid => Some(502),
            Self::TargetConnectTimeout | Self::TargetResponseTimeout => Some(504),
            Self::TargetFailedAfterHeaders | Self::DownstreamClosed => None,
        }
    }

    /// 是否允许由客户端发往服务端（C→S）：1–6、8、9、10。
    pub const fn is_client_to_server(self) -> bool {
        matches!(
            self,
            Self::TargetUnreachable
                | Self::TargetConnectTimeout
                | Self::TargetResponseTimeout
                | Self::TargetTlsError
                | Self::TargetProtocolError
                | Self::TargetFailedAfterHeaders
                | Self::Internal
                | Self::ClientShutdown
                | Self::RequestInvalid
        )
    }

    /// 是否允许由服务端发往客户端（S→C）：`DOWNSTREAM_CLOSED`(7) 与 `INTERNAL`(8)。
    pub const fn is_server_to_client(self) -> bool {
        matches!(self, Self::DownstreamClosed | Self::Internal)
    }

    /// 是否只终止流而不产出 HTTP 状态码（6：已发头后目标失败；7：下游已断开）。
    pub const fn terminates_stream_only(self) -> bool {
        matches!(
            self,
            Self::TargetFailedAfterHeaders | Self::DownstreamClosed
        )
    }

    /// 对应的 [`ErrorKind`]（`TARGET_RESULT.errorKind` 与失败 `ABORT` 的对应关系，§6.6）：
    /// 1→1、2→2、3→3、4→4、5→5、8→6、9→7；6/7/10 无固定对应（返回 `None`）。
    pub const fn error_kind(self) -> Option<ErrorKind> {
        match self {
            Self::TargetUnreachable => Some(ErrorKind::Unreachable),
            Self::TargetConnectTimeout => Some(ErrorKind::ConnectTimeout),
            Self::TargetResponseTimeout => Some(ErrorKind::ResponseTimeout),
            Self::TargetTlsError => Some(ErrorKind::Tls),
            Self::TargetProtocolError => Some(ErrorKind::Protocol),
            Self::Internal => Some(ErrorKind::Internal),
            Self::ClientShutdown => Some(ErrorKind::ClientShutdown),
            Self::TargetFailedAfterHeaders | Self::DownstreamClosed | Self::RequestInvalid => None,
        }
    }
}

impl TryFrom<u8> for AbortCode {
    type Error = ProtoError;

    /// 仅 1..=10 合法；其余返回 [`ProtoError::InvalidField`]（`field = "code"`）。
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::from_u8(value)
            .ok_or_else(|| ProtoError::invalid("code", format!("unknown ABORT code {value}")))
    }
}

/// `TARGET_RESULT.outcome`（protocol.md §6.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TargetOutcome {
    /// `0`：普通响应完整结束。
    Completed = 0,
    /// `1`：SSE 流正常结束（`SSE_END`）。
    SseCompleted = 1,
    /// `2`：响应头到达前失败。
    FailedBeforeHeaders = 2,
    /// `3`：已发送响应头后中止/失败。
    AbortedAfterHeaders = 3,
    /// `4`：被下游取消（收到 `ABORT(DOWNSTREAM_CLOSED)` 后）。
    CancelledByDownstream = 4,
}

impl TargetOutcome {
    /// 线上字节值（0..=4）。
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// 指标/日志名称。
    pub const fn name(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::SseCompleted => "sse_completed",
            Self::FailedBeforeHeaders => "failed_before_headers",
            Self::AbortedAfterHeaders => "aborted_after_headers",
            Self::CancelledByDownstream => "cancelled_by_downstream",
        }
    }
}

impl TryFrom<u8> for TargetOutcome {
    type Error = ProtoError;

    /// 仅 0..=4 合法；其余返回 [`ProtoError::InvalidField`]（`field = "outcome"`）。
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Completed),
            1 => Ok(Self::SseCompleted),
            2 => Ok(Self::FailedBeforeHeaders),
            3 => Ok(Self::AbortedAfterHeaders),
            4 => Ok(Self::CancelledByDownstream),
            other => Err(ProtoError::invalid(
                "outcome",
                format!("unknown TARGET_RESULT outcome {other}"),
            )),
        }
    }
}

/// `TARGET_RESULT.errorKind`（protocol.md §6.6）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ErrorKind {
    /// `0`：无错误。
    None = 0,
    /// `1`：目标不可达（连接拒绝/DNS/网络）。
    Unreachable = 1,
    /// `2`：目标连接超时。
    ConnectTimeout = 2,
    /// `3`：目标响应头超时。
    ResponseTimeout = 3,
    /// `4`：目标 TLS 失败。
    Tls = 4,
    /// `5`：目标协议错误。
    Protocol = 5,
    /// `6`：内部错误。
    Internal = 6,
    /// `7`：客户端关闭。
    ClientShutdown = 7,
}

impl ErrorKind {
    /// 线上字节值（0..=7）。
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// 指标/日志名称。
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Unreachable => "unreachable",
            Self::ConnectTimeout => "connect_timeout",
            Self::ResponseTimeout => "response_timeout",
            Self::Tls => "tls",
            Self::Protocol => "protocol",
            Self::Internal => "internal",
            Self::ClientShutdown => "client_shutdown",
        }
    }

    /// 对应的失败 `ABORT` 码（§6.6 映射：1→1…5→5、6→`Internal`(8)、7→`ClientShutdown`(9)；
    /// `None` 无 `ABORT`）。
    pub const fn abort_code(self) -> Option<AbortCode> {
        match self {
            Self::None => None,
            Self::Unreachable => Some(AbortCode::TargetUnreachable),
            Self::ConnectTimeout => Some(AbortCode::TargetConnectTimeout),
            Self::ResponseTimeout => Some(AbortCode::TargetResponseTimeout),
            Self::Tls => Some(AbortCode::TargetTlsError),
            Self::Protocol => Some(AbortCode::TargetProtocolError),
            Self::Internal => Some(AbortCode::Internal),
            Self::ClientShutdown => Some(AbortCode::ClientShutdown),
        }
    }
}

impl TryFrom<u8> for ErrorKind {
    type Error = ProtoError;

    /// 仅 0..=7 合法；其余返回 [`ProtoError::InvalidField`]（`field = "errorKind"`）。
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::None),
            1 => Ok(Self::Unreachable),
            2 => Ok(Self::ConnectTimeout),
            3 => Ok(Self::ResponseTimeout),
            4 => Ok(Self::Tls),
            5 => Ok(Self::Protocol),
            6 => Ok(Self::Internal),
            7 => Ok(Self::ClientShutdown),
            other => Err(ProtoError::invalid(
                "errorKind",
                format!("unknown TARGET_RESULT errorKind {other}"),
            )),
        }
    }
}

// ───────────────────────────── 内部校验辅助 ─────────────────────────────

/// 校验 `maxRequestBodyBytes` 位于 `1024..=1073741824`。
fn validate_max_request_body_bytes(value: u32) -> Result<(), ProtoError> {
    validate_u32_range(
        "maxRequestBodyBytes",
        value,
        MIN_MAX_REQUEST_BODY_BYTES,
        MAX_BODY_HARD_LIMIT as u32,
    )
}

/// 校验 `u32` 字段位于闭区间 `min..=max`。
fn validate_u32_range(
    field: &'static str,
    value: u32,
    min: u32,
    max: u32,
) -> Result<(), ProtoError> {
    if value < min || value > max {
        return Err(ProtoError::invalid(
            field,
            format!("must be in {min}..={max}, got {value}"),
        ));
    }
    Ok(())
}

/// 校验 HTTP 状态码位于 `100..=599`。
fn validate_status(status: u16) -> Result<(), ProtoError> {
    if (100..=599).contains(&status) {
        Ok(())
    } else {
        Err(ProtoError::invalid(
            "status",
            format!("must be in 100..=599, got {status}"),
        ))
    }
}

/// 校验 `TARGET_RESULT.status`：`0`（未获得目标响应头）或 `100..=599`。
fn validate_target_result_status(status: u16) -> Result<(), ProtoError> {
    if status == 0 || (100..=599).contains(&status) {
        Ok(())
    } else {
        Err(ProtoError::invalid(
            "status",
            format!("must be 0 or in 100..=599, got {status}"),
        ))
    }
}

/// 校验 `REQUEST.method` 恰为协议允许的 7 个大写方法之一。
fn validate_method(method: &str) -> Result<(), ProtoError> {
    if matches!(
        method,
        "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
    ) {
        Ok(())
    } else {
        Err(ProtoError::invalid(
            "method",
            "must be one of GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS (uppercase)",
        ))
    }
}

// ───────────────────────────── 预认证消息 ─────────────────────────────

/// `CLIENT_HELLO`（type `0x20`，C→S）：令牌与客户端诊断标识。
///
/// `Debug` 已脱敏：`token` 固定显示为 `"***"`（不输出明文、前缀或长度），`client_id` 等非秘密
/// 字段正常显示；可安全用于日志/错误上下文（`{:?}` / `{:#?}`）。`Clone`/`PartialEq`/`Eq`
/// 语义不变，`token` 仍参与相等比较。
#[derive(Clone, PartialEq, Eq)]
pub struct ClientHello {
    /// 实例 `tunnelToken`（UTF-8，字节长度 16..=128）。属于秘密：不得写入日志/指标/审计；
    /// 本类型的 `Debug` 输出固定脱敏为 `***`，不泄露内容、前缀或长度。
    pub token: String,
    /// 客户端诊断 ID（UTF-8，字节长度 0..=64，可空；不要求唯一）。
    pub client_id: String,
}

impl std::fmt::Debug for ClientHello {
    /// 输出结构名、脱敏后的 `token`（固定为 `"***"`，不含令牌内容、前缀或长度）与
    /// `client_id`，避免 `{:?}`/`{:#?}` 把实例 `tunnelToken` 带入日志或错误上下文。
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ClientHello")
            .field("token", &"***")
            .field("client_id", &self.client_id)
            .finish()
    }
}

impl ClientHello {
    /// 编码为 `CLIENT_HELLO` payload（不含帧头）。
    ///
    /// 校验：`token` 字节长度 16..=128、`client_id` ≤64；总长恒 ≤512（最大 203）。
    ///
    /// # 错误
    /// `token` 长度越界 → [`ProtoError::InvalidField`]（`field = "token"`）；`client_id` 过长 →
    /// [`ProtoError::TooLarge`]（`field = "clientId"`）。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        let token_len = self.token.len();
        if !(MIN_TOKEN_LEN..=MAX_TOKEN_LEN).contains(&token_len) {
            return Err(ProtoError::invalid(
                "token",
                format!("length {token_len} must be in 16..=128"),
            ));
        }
        let client_len = self.client_id.len();
        if client_len > MAX_CLIENT_ID_LEN {
            return Err(ProtoError::TooLarge {
                field: "clientId",
                length: client_len,
                max: MAX_CLIENT_ID_LEN,
            });
        }
        let mut writer = Writer::with_capacity(11 + token_len + client_len);
        writer.write_bytes(&HELLO_MAGIC);
        writer.write_u16(PROTOCOL_VERSION);
        writer.write_u8(AUTH_METHOD_TOKEN);
        writer.write_bstr(self.token.as_bytes())?;
        writer.write_bstr(self.client_id.as_bytes())?;
        Ok(writer.into_bytes())
    }

    /// 从 `CLIENT_HELLO` payload 解码（不含帧头）。
    ///
    /// 校验 magic/version/authMethod、token 长度 16..=128、clientId ≤64、UTF-8 与无多余字节；
    /// payload 超过 512 字节时在解析前直接拒绝。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；magic/version/
    /// authMethod/字段非法 → 对应 [`ProtoError`] 变体。服务端可把 `field = "token"` 的
    /// [`ProtoError::InvalidField`] 映射为 `SERVER_REJECT(AUTH_FAILED)`。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() > MAX_PREAUTH_HELLO {
            return Err(ProtoError::TooLarge {
                field: "CLIENT_HELLO payload",
                length: payload.len(),
                max: MAX_PREAUTH_HELLO,
            });
        }
        let mut reader = Reader::new(payload);
        let magic = reader.read_array::<4>("CLIENT_HELLO.magic")?;
        if magic != HELLO_MAGIC {
            return Err(ProtoError::InvalidMagic { found: magic });
        }
        let version = reader.read_u16("CLIENT_HELLO.version")?;
        if version != PROTOCOL_VERSION {
            return Err(ProtoError::UnsupportedVersion { found: version });
        }
        let auth_method = reader.read_u8("CLIENT_HELLO.authMethod")?;
        if auth_method != AUTH_METHOD_TOKEN {
            return Err(ProtoError::UnsupportedAuthMethod { found: auth_method });
        }
        let token = reader.read_string("token")?;
        let token_len = token.len();
        if !(MIN_TOKEN_LEN..=MAX_TOKEN_LEN).contains(&token_len) {
            return Err(ProtoError::invalid(
                "token",
                format!("length {token_len} must be in 16..=128"),
            ));
        }
        let client_id = reader.read_string("clientId")?;
        if client_id.len() > MAX_CLIENT_ID_LEN {
            return Err(ProtoError::TooLarge {
                field: "clientId",
                length: client_id.len(),
                max: MAX_CLIENT_ID_LEN,
            });
        }
        reader.finish("CLIENT_HELLO")?;
        Ok(Self { token, client_id })
    }
}

/// `SERVER_AUTH_OK`（type `0x21`，S→C）：认证成功与本连接的固定参数快照。
///
/// `initial_stream_window_bytes` 在 v1 恒为 [`INITIAL_WINDOW`]（1,048,576），
/// `max_chunk_bytes` 恒为 [`MAX_CHUNK`]（65,536）；编解码对这两个字段做固定值校验。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerAuthOk {
    /// 服务端为隧道连接分配的诊断 ID（非安全边界）。
    pub conn_id: u64,
    /// 目标协议方案（http/https）。
    pub target_scheme: TargetScheme,
    /// 目标主机（UTF-8，字节长度 1..=253）。
    pub target_host: String,
    /// 目标端口（1..=65535）。
    pub target_port: u16,
    /// 本次连接双向 zstd 编码级别（1..=22）。
    pub compression_level: u8,
    /// 心跳周期（秒，1..=3600）。
    pub heartbeat_interval_seconds: u32,
    /// 本连接允许的最大 `REQUEST` 请求体字节数（1024..=1,073,741,824）。
    pub max_request_body_bytes: u32,
    /// 目标连接超时（毫秒，100..=600,000）。
    pub target_connect_timeout_ms: u32,
    /// 目标响应头超时（毫秒，100..=3,600,000）。
    pub target_response_header_timeout_ms: u32,
    /// 是否跳过目标证书校验（`targetTlsInsecure`，仅影响该实例目标 TLS）。
    pub target_tls_insecure: bool,
    /// 每流初始信用窗口字节数；v1 固定 [`INITIAL_WINDOW`]。
    pub initial_stream_window_bytes: u32,
    /// 后续 `RESPONSE` 帧 / `SSE_CHUNK` 的最大字节数；v1 固定 [`MAX_CHUNK`]。
    pub max_chunk_bytes: u32,
}

impl ServerAuthOk {
    /// 校验所有字段范围与固定值（编码与解码共用）。
    fn validate_fields(&self) -> Result<(), ProtoError> {
        let host_len = self.target_host.len();
        if host_len == 0 {
            return Err(ProtoError::invalid("targetHost", "must not be empty"));
        }
        if host_len > MAX_TARGET_HOST_LEN {
            return Err(ProtoError::TooLarge {
                field: "targetHost",
                length: host_len,
                max: MAX_TARGET_HOST_LEN,
            });
        }
        if self.target_port == 0 {
            return Err(ProtoError::invalid(
                "targetPort",
                "must be in 1..=65535, got 0",
            ));
        }
        if !(MIN_COMPRESSION_LEVEL..=MAX_COMPRESSION_LEVEL).contains(&self.compression_level) {
            return Err(ProtoError::invalid(
                "compressionLevel",
                format!("must be in 1..=22, got {}", self.compression_level),
            ));
        }
        validate_u32_range(
            "heartbeatIntervalSeconds",
            self.heartbeat_interval_seconds,
            MIN_HEARTBEAT_INTERVAL_SECONDS,
            MAX_HEARTBEAT_INTERVAL_SECONDS,
        )?;
        validate_max_request_body_bytes(self.max_request_body_bytes)?;
        validate_u32_range(
            "targetConnectTimeoutMs",
            self.target_connect_timeout_ms,
            MIN_TARGET_CONNECT_TIMEOUT_MS,
            MAX_TARGET_CONNECT_TIMEOUT_MS,
        )?;
        validate_u32_range(
            "targetResponseHeaderTimeoutMs",
            self.target_response_header_timeout_ms,
            MIN_TARGET_RESPONSE_HEADER_TIMEOUT_MS,
            MAX_TARGET_RESPONSE_HEADER_TIMEOUT_MS,
        )?;
        if self.initial_stream_window_bytes != INITIAL_WINDOW {
            return Err(ProtoError::invalid(
                "initialStreamWindowBytes",
                format!(
                    "v1 requires fixed {INITIAL_WINDOW}, got {}",
                    self.initial_stream_window_bytes
                ),
            ));
        }
        if self.max_chunk_bytes != MAX_CHUNK as u32 {
            return Err(ProtoError::invalid(
                "maxChunkBytes",
                format!(
                    "v1 requires fixed {MAX_CHUNK}, got {}",
                    self.max_chunk_bytes
                ),
            ));
        }
        Ok(())
    }

    /// 编码为 `SERVER_AUTH_OK` payload（不含帧头）。
    ///
    /// # 错误
    /// 任一字段越界/为固定值之外的取值时返回 [`ProtoError::InvalidField`] 或
    /// [`ProtoError::TooLarge`]（`field` 为协议字段名）。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        self.validate_fields()?;
        let payload_len = 45 + self.target_host.len();
        let mut writer = Writer::with_capacity(payload_len);
        writer.write_bytes(&HELLO_MAGIC);
        writer.write_u16(PROTOCOL_VERSION);
        writer.write_u64(self.conn_id);
        writer.write_u8(self.target_scheme.as_u8());
        writer.write_str(&self.target_host)?;
        writer.write_u16(self.target_port);
        writer.write_u8(self.compression_level);
        writer.write_u32(self.heartbeat_interval_seconds);
        writer.write_u32(self.max_request_body_bytes);
        writer.write_u32(self.target_connect_timeout_ms);
        writer.write_u32(self.target_response_header_timeout_ms);
        writer.write_u8(u8::from(self.target_tls_insecure));
        writer.write_u32(self.initial_stream_window_bytes);
        writer.write_u32(self.max_chunk_bytes);
        Ok(writer.into_bytes())
    }

    /// 从 `SERVER_AUTH_OK` payload 解码（不含帧头）。
    ///
    /// 校验 magic/version、全部字段范围、固定值字段（`initialStreamWindowBytes=1048576`、
    /// `maxChunkBytes=65536`）、UTF-8 与无多余字节；payload 超过 1024 字节时在解析前拒绝。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；字段非法 →
    /// [`ProtoError::InvalidField`]；magic/version → 对应变体。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() > MAX_AUTH_OK {
            return Err(ProtoError::TooLarge {
                field: "SERVER_AUTH_OK payload",
                length: payload.len(),
                max: MAX_AUTH_OK,
            });
        }
        let mut reader = Reader::new(payload);
        let magic = reader.read_array::<4>("SERVER_AUTH_OK.magic")?;
        if magic != HELLO_MAGIC {
            return Err(ProtoError::InvalidMagic { found: magic });
        }
        let version = reader.read_u16("SERVER_AUTH_OK.version")?;
        if version != PROTOCOL_VERSION {
            return Err(ProtoError::UnsupportedVersion { found: version });
        }
        let conn_id = reader.read_u64("SERVER_AUTH_OK.connId")?;
        let target_scheme = TargetScheme::try_from(reader.read_u8("SERVER_AUTH_OK.targetScheme")?)?;
        let target_host = reader.read_string("targetHost")?;
        let target_port = reader.read_u16("SERVER_AUTH_OK.targetPort")?;
        let compression_level = reader.read_u8("SERVER_AUTH_OK.compressionLevel")?;
        let heartbeat_interval_seconds =
            reader.read_u32("SERVER_AUTH_OK.heartbeatIntervalSeconds")?;
        let max_request_body_bytes = reader.read_u32("SERVER_AUTH_OK.maxRequestBodyBytes")?;
        let target_connect_timeout_ms = reader.read_u32("SERVER_AUTH_OK.targetConnectTimeoutMs")?;
        let target_response_header_timeout_ms =
            reader.read_u32("SERVER_AUTH_OK.targetResponseHeaderTimeoutMs")?;
        let insecure_raw = reader.read_u8("SERVER_AUTH_OK.targetTlsInsecure")?;
        let target_tls_insecure = match insecure_raw {
            0 => false,
            1 => true,
            other => {
                return Err(ProtoError::invalid(
                    "targetTlsInsecure",
                    format!("must be 0 or 1, got {other}"),
                ));
            }
        };
        let initial_stream_window_bytes =
            reader.read_u32("SERVER_AUTH_OK.initialStreamWindowBytes")?;
        let max_chunk_bytes = reader.read_u32("SERVER_AUTH_OK.maxChunkBytes")?;
        let message = Self {
            conn_id,
            target_scheme,
            target_host,
            target_port,
            compression_level,
            heartbeat_interval_seconds,
            max_request_body_bytes,
            target_connect_timeout_ms,
            target_response_header_timeout_ms,
            target_tls_insecure,
            initial_stream_window_bytes,
            max_chunk_bytes,
        };
        message.validate_fields()?;
        reader.finish("SERVER_AUTH_OK")?;
        Ok(message)
    }
}

/// `SERVER_REJECT`（type `0x22`，S→C）：认证/协议拒绝原因，发送后服务端关闭 TLS。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerReject {
    /// 拒绝码（1..=5）。
    pub code: RejectCode,
    /// 人类可读消息（UTF-8，字节长度 0..=256；不得包含 secret/token）。
    pub message: String,
}

impl ServerReject {
    /// 编码为 `SERVER_REJECT` payload（不含帧头）。
    ///
    /// # 错误
    /// `message` 超过 256 字节 → [`ProtoError::TooLarge`]（`field = "message"`）。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        if self.message.len() > MAX_REJECT_MESSAGE_LEN {
            return Err(ProtoError::TooLarge {
                field: "message",
                length: self.message.len(),
                max: MAX_REJECT_MESSAGE_LEN,
            });
        }
        let mut writer = Writer::with_capacity(3 + self.message.len());
        writer.write_u8(self.code.as_u8());
        writer.write_str(&self.message)?;
        Ok(writer.into_bytes())
    }

    /// 从 `SERVER_REJECT` payload 解码（不含帧头）。
    ///
    /// 校验 payload ≤512、code ∈ 1..=5、message 为 UTF-8 且 ≤256 字节、无多余字节。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；非法 code →
    /// [`ProtoError::InvalidField`]（`field = "code"`）；非法 UTF-8 → [`ProtoError::InvalidUtf8`]。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() > MAX_REJECT {
            return Err(ProtoError::TooLarge {
                field: "SERVER_REJECT payload",
                length: payload.len(),
                max: MAX_REJECT,
            });
        }
        let mut reader = Reader::new(payload);
        let code = RejectCode::try_from(reader.read_u8("SERVER_REJECT.code")?)?;
        let message = reader.read_string("message")?;
        if message.len() > MAX_REJECT_MESSAGE_LEN {
            return Err(ProtoError::TooLarge {
                field: "message",
                length: message.len(),
                max: MAX_REJECT_MESSAGE_LEN,
            });
        }
        reader.finish("SERVER_REJECT")?;
        Ok(Self { code, message })
    }
}

// ───────────────────────────── 认证后消息 ─────────────────────────────

/// `REQUEST`（type `0x01`，S→C，每流恰一帧）：完整请求（方法、原始目标、已过滤头、完整请求体）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestMsg {
    /// HTTP 方法：`GET`/`HEAD`/`POST`/`PUT`/`PATCH`/`DELETE`/`OPTIONS` 之一（大写）。
    pub method: String,
    /// 原始 path+query 字节（`bstr`，≤65535 字节；保留 `%xx` 大小写、点段、`//`、空 query）。
    pub raw_target: Bytes,
    /// 已由入口过滤的请求头（保持原始名称/值/多值顺序）。
    pub headers: Vec<HeaderField>,
    /// 请求体原始字节（0..=`maxRequestBodyBytes`）。
    pub body: Bytes,
}

impl RequestMsg {
    /// 编码为 `REQUEST` payload（不含帧头），**仅施加协议硬上限**。
    ///
    /// 校验：method 属于允许集合；`raw_target` ≤65535 字节；头部块合法且 ≤65535 字节编码；
    /// `body` ≤ [`MAX_BODY_HARD_LIMIT`]（1 GiB）；总 payload ≤
    /// `MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD`。
    ///
    /// 本方法**不校验**连接协商的 `maxRequestBodyBytes`（签名中不含该参数）：
    /// [`crate::FrameCodec::post_auth`] 的编码校验也只约束帧总长 ≤
    /// `maxRequestBodyBytes + 256 KiB`，不会解析 payload 内的 `bodyLen`。因此 **WP-05/06 等
    /// 发送侧必须使用 [`RequestMsg::encode_with_max_body`]**（或在发送前自行确认
    /// `body.len() <= maxRequestBodyBytes` 且总长 ≤ `maxRequestBodyBytes + 256 KiB`）；否则可能
    /// 产出会被对端 [`RequestMsg::decode`]（强制 `bodyLen <= maxRequestBodyBytes`）拒绝的帧。
    /// 本方法保留给已知满足协商上限的场景与测试/黄金向量使用。
    ///
    /// # 错误
    /// 超限 → [`ProtoError::TooLarge`]；非法 method/头部 → [`ProtoError::InvalidField`]。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        self.encode_with_limits(
            MAX_BODY_HARD_LIMIT,
            MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD,
        )
    }

    /// 以连接协商的 `maxRequestBodyBytes`（来自 `SERVER_AUTH_OK`）编码 `REQUEST` payload。
    ///
    /// 这是 **WP-05/06 发送侧应使用的入口**：与 [`RequestMsg::encode`] 不同，它在编码前先按
    /// 协商上限校验：
    /// 1. `max_request_body_bytes` 必须位于 `1024..=1,073,741,824`，否则返回
    ///    [`ProtoError::InvalidField`]（`field = "maxRequestBodyBytes"`）；
    /// 2. `body.len() <= max_request_body_bytes`，否则返回 [`ProtoError::TooLarge`]
    ///    （`field = "body"`, `length = body.len()`, `max = max_request_body_bytes`）；
    /// 3. 编码后总 payload ≤ `max_request_body_bytes + MAX_REQUEST_OVERHEAD`，否则返回
    ///    [`ProtoError::TooLarge`]（`field = "REQUEST payload"`）。在其余字段均合法的前提下，
    ///    方法/`rawTarget`/头部块/`bodyLen` 的协议开销合计不超过 131085 字节，恒小于
    ///    [`MAX_REQUEST_OVERHEAD`]（262144），因此正常情况下第 2 条是决定性上限；第 3 条作为
    ///    与 [`RequestMsg::decode`] 对称的防御性总长校验保留。
    ///
    /// 其余字段校验与编码字节和 [`RequestMsg::encode`] 完全一致；失败时不返回任何字节。
    ///
    /// # 错误
    /// 非法协商参数 → [`ProtoError::InvalidField`]（`field = "maxRequestBodyBytes"`）；请求体或总长
    /// 超过协商上限 → [`ProtoError::TooLarge`]；非法 method/头部 → [`ProtoError::InvalidField`]。
    pub fn encode_with_max_body(&self, max_request_body_bytes: u32) -> Result<Bytes, ProtoError> {
        validate_max_request_body_bytes(max_request_body_bytes)?;
        let max_body = max_request_body_bytes as usize;
        // 紧接参数校验之后强制协商请求体上限（与 RequestMsg::decode 的 bodyLen 上限对称），
        // 再进入共同实现校验其余字段与总 payload；避免在 body 已超限时做头部编码计算。
        if self.body.len() > max_body {
            return Err(ProtoError::TooLarge {
                field: "body",
                length: self.body.len(),
                max: max_body,
            });
        }
        self.encode_with_limits(max_body, max_body + MAX_REQUEST_OVERHEAD)
    }

    /// 按给定请求体上限与总 payload 上限执行校验并编码（[`RequestMsg::encode`] 与
    /// [`RequestMsg::encode_with_max_body`] 的共同实现）。
    ///
    /// 调用方须保证 `body_limit <= MAX_BODY_HARD_LIMIT` 且 `payload_limit` 与协商值一致；两个公开
    /// 入口已分别以硬上限/协商值传入并在写入缓冲前完成全部校验。
    fn encode_with_limits(
        &self,
        body_limit: usize,
        payload_limit: usize,
    ) -> Result<Bytes, ProtoError> {
        validate_method(&self.method)?;
        if self.raw_target.len() > u16::MAX as usize {
            return Err(ProtoError::TooLarge {
                field: "rawTarget",
                length: self.raw_target.len(),
                max: u16::MAX as usize,
            });
        }
        if self.body.len() > body_limit {
            return Err(ProtoError::TooLarge {
                field: "body",
                length: self.body.len(),
                max: body_limit,
            });
        }
        // 先校验头部块并得到其编码长度（不写缓冲）。
        let headers_len = crate::codec::validate_headers(&self.headers)?;
        let payload_len =
            2 + self.method.len() + 2 + self.raw_target.len() + headers_len + 4 + self.body.len();
        if payload_len > payload_limit {
            return Err(ProtoError::TooLarge {
                field: "REQUEST payload",
                length: payload_len,
                max: payload_limit,
            });
        }
        let body_len = u32::try_from(self.body.len()).map_err(|_| ProtoError::TooLarge {
            field: "body",
            length: self.body.len(),
            max: u32::MAX as usize,
        })?;
        let mut writer = Writer::with_capacity(payload_len);
        writer.write_str(&self.method)?;
        writer.write_bstr(&self.raw_target)?;
        writer.write_headers(&self.headers)?;
        writer.write_u32(body_len);
        writer.write_bytes(&self.body);
        Ok(writer.into_bytes())
    }

    /// 从 `REQUEST` payload 解码（不含帧头）。
    ///
    /// # 参数
    /// - `payload`：帧头 `length` 指定的全部 payload 字节。
    /// - `max_request_body_bytes`：`SERVER_AUTH_OK` 下发的本连接最大请求体字节数
    ///   （1024..=1,073,741,824）。
    ///
    /// 校验顺序：参数范围 → payload ≤ `maxRequestBodyBytes + 262144` → method 合法性 →
    /// `rawTarget` bstr → 头部块（含 65535 编码上限）→ `bodyLen` ≤ `maxRequestBodyBytes` →
    /// 剩余 payload 字节数必须恰等于 `bodyLen`（不足/多余均报错）。
    ///
    /// 与发送侧的对称关系：接收端在此强制 `bodyLen <= max_request_body_bytes`，因此 WP-05/06 编码
    /// `REQUEST` 时应调用 [`RequestMsg::encode_with_max_body`] 并传入同一个 `maxRequestBodyBytes`；
    /// 仅用 [`RequestMsg::encode`] 或 [`crate::FrameCodec::post_auth`] 的帧总长校验不足以保证对端接受。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；长度超限 → [`ProtoError::TooLarge`]；`bodyLen` 与剩余
    /// 字节不一致 → [`ProtoError::LengthMismatch`]；非法 method/头部 → [`ProtoError::InvalidField`]。
    pub fn decode(payload: &[u8], max_request_body_bytes: u32) -> Result<Self, ProtoError> {
        validate_max_request_body_bytes(max_request_body_bytes)?;
        let max_payload = max_request_body_bytes as usize + MAX_REQUEST_OVERHEAD;
        if payload.len() > max_payload {
            return Err(ProtoError::TooLarge {
                field: "REQUEST payload",
                length: payload.len(),
                max: max_payload,
            });
        }
        let mut reader = Reader::new(payload);
        let method = reader.read_string("method")?;
        validate_method(&method)?;
        let raw_target = Bytes::copy_from_slice(reader.read_bstr("rawTarget")?);
        let headers = reader.read_headers("headers")?;
        let body_len = reader.read_u32("bodyLen")? as usize;
        let max_body = max_request_body_bytes as usize;
        if body_len > max_body {
            return Err(ProtoError::TooLarge {
                field: "bodyLen",
                length: body_len,
                max: max_body,
            });
        }
        let remaining = reader.remaining();
        if remaining != body_len {
            return Err(ProtoError::LengthMismatch {
                field: "REQUEST body",
                expected: body_len,
                actual: remaining,
            });
        }
        let body = Bytes::copy_from_slice(reader.read_bytes(body_len, "REQUEST.body")?);
        reader.finish("REQUEST")?;
        Ok(Self {
            method,
            raw_target,
            headers,
            body,
        })
    }
}

/// `RESPONSE` 首帧（type `0x02`，C→S）：状态码 + 响应头 + 响应体前缀（可为空）。
///
/// 后续 `RESPONSE` 帧 payload 是纯响应体块（1..=65536 字节），直接用
/// [`validate_response_body_chunk`] 校验后用 [`crate::Frame`] 发送。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseFirst {
    /// 目标 HTTP 状态码（100..=599）。
    pub status: u16,
    /// 目标响应头（未过滤的原始头；名称/值/多值原样）。
    pub headers: Vec<HeaderField>,
    /// 响应体前缀（0..=65536 字节；与 headers 合计受首帧 payload ≤196608 约束）。
    pub body_chunk: Bytes,
}

impl ResponseFirst {
    /// 编码为 `RESPONSE` 首帧 payload（不含帧头；是否置 `END_STREAM` 由调用方决定）。
    ///
    /// # 错误
    /// status 越界、头部块非法/超限、`body_chunk` >65536 或总 payload >196608 时返回
    /// [`ProtoError`]。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        validate_status(self.status)?;
        let headers_len = crate::codec::validate_headers(&self.headers)?;
        if self.body_chunk.len() > MAX_CHUNK {
            return Err(ProtoError::TooLarge {
                field: "bodyChunk",
                length: self.body_chunk.len(),
                max: MAX_CHUNK,
            });
        }
        let payload_len = 2 + headers_len + self.body_chunk.len();
        if payload_len > MAX_RESPONSE_FIRST_PAYLOAD {
            return Err(ProtoError::TooLarge {
                field: "RESPONSE payload",
                length: payload_len,
                max: MAX_RESPONSE_FIRST_PAYLOAD,
            });
        }
        let mut writer = Writer::with_capacity(payload_len);
        writer.write_u16(self.status);
        writer.write_headers(&self.headers)?;
        writer.write_bytes(&self.body_chunk);
        Ok(writer.into_bytes())
    }

    /// 从 `RESPONSE` 首帧 payload 解码（不含帧头）。
    ///
    /// 校验 payload ≤196608、status ∈ 100..=599、头部块合法且 ≤65535 编码、剩余全部字节为
    /// `body_chunk` 且 ≤65536。payload 的剩余字节全部归属响应体前缀，因此不存在“多余字节”。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；status/头部非法 →
    /// [`ProtoError::InvalidField`]；非法 UTF-8（仅名称/值不按 UTF-8 解释，因此不会出现）。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() > MAX_RESPONSE_FIRST_PAYLOAD {
            return Err(ProtoError::TooLarge {
                field: "RESPONSE payload",
                length: payload.len(),
                max: MAX_RESPONSE_FIRST_PAYLOAD,
            });
        }
        let mut reader = Reader::new(payload);
        let status = reader.read_u16("status")?;
        validate_status(status)?;
        let headers = reader.read_headers("headers")?;
        let remaining = reader.remaining();
        if remaining > MAX_CHUNK {
            return Err(ProtoError::TooLarge {
                field: "bodyChunk",
                length: remaining,
                max: MAX_CHUNK,
            });
        }
        let body_chunk = Bytes::copy_from_slice(reader.read_bytes(remaining, "bodyChunk")?);
        Ok(Self {
            status,
            headers,
            body_chunk,
        })
    }
}

/// `SSE_HEAD`（type `0x03`，C→S）：SSE 响应状态码 + 响应头。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseHead {
    /// 目标 HTTP 状态码（100..=599）。
    pub status: u16,
    /// 目标响应头（未过滤的原始头）。
    pub headers: Vec<HeaderField>,
}

impl SseHead {
    /// 编码为 `SSE_HEAD` payload（不含帧头）。
    ///
    /// # 错误
    /// status 越界、头部块非法/超限或总 payload >131072 时返回 [`ProtoError`]。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        validate_status(self.status)?;
        let headers_len = crate::codec::validate_headers(&self.headers)?;
        let payload_len = 2 + headers_len;
        if payload_len > MAX_SSE_HEAD_PAYLOAD {
            return Err(ProtoError::TooLarge {
                field: "SSE_HEAD payload",
                length: payload_len,
                max: MAX_SSE_HEAD_PAYLOAD,
            });
        }
        let mut writer = Writer::with_capacity(payload_len);
        writer.write_u16(self.status);
        writer.write_headers(&self.headers)?;
        Ok(writer.into_bytes())
    }

    /// 从 `SSE_HEAD` payload 解码（不含帧头）。
    ///
    /// 校验 payload ≤131072、status ∈ 100..=599、头部块合法、无多余字节。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；status/头部非法 →
    /// [`ProtoError::InvalidField`]；尾部多余字节 → [`ProtoError::TrailingBytes`]。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() > MAX_SSE_HEAD_PAYLOAD {
            return Err(ProtoError::TooLarge {
                field: "SSE_HEAD payload",
                length: payload.len(),
                max: MAX_SSE_HEAD_PAYLOAD,
            });
        }
        let mut reader = Reader::new(payload);
        let status = reader.read_u16("status")?;
        validate_status(status)?;
        let headers = reader.read_headers("headers")?;
        reader.finish("SSE_HEAD")?;
        Ok(Self { status, headers })
    }
}

/// `ABORT`（type `0x07`，双向）：流中止/取消原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbortMsg {
    /// 中止码（1..=10，见 [`AbortCode`]）。
    pub code: AbortCode,
    /// 诊断消息（UTF-8，字节长度 0..=256；仅供日志，不得包含 secret/token/请求体）。
    pub message: String,
}

impl AbortMsg {
    /// 编码为 `ABORT` payload（不含帧头；最大 1+2+256 = 259 字节）。
    ///
    /// # 错误
    /// `message` 超过 256 字节 → [`ProtoError::TooLarge`]（`field = "message"`）。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        if self.message.len() > MAX_ABORT_MESSAGE_LEN {
            return Err(ProtoError::TooLarge {
                field: "message",
                length: self.message.len(),
                max: MAX_ABORT_MESSAGE_LEN,
            });
        }
        let mut writer = Writer::with_capacity(3 + self.message.len());
        writer.write_u8(self.code.as_u8());
        writer.write_str(&self.message)?;
        Ok(writer.into_bytes())
    }

    /// 从 `ABORT` payload 解码（不含帧头）。
    ///
    /// 校验 payload ≤259、code ∈ 1..=10、message 为 UTF-8 且 ≤256 字节、无多余字节。
    ///
    /// # 错误
    /// 截断 → [`ProtoError::Truncated`]；超限 → [`ProtoError::TooLarge`]；非法 code →
    /// [`ProtoError::InvalidField`]（`field = "code"`）；非法 UTF-8 → [`ProtoError::InvalidUtf8`]；
    /// 尾部多余字节 → [`ProtoError::TrailingBytes`]。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() > MAX_ABORT {
            return Err(ProtoError::TooLarge {
                field: "ABORT payload",
                length: payload.len(),
                max: MAX_ABORT,
            });
        }
        let mut reader = Reader::new(payload);
        let code = AbortCode::try_from(reader.read_u8("ABORT.code")?)?;
        let message = reader.read_string("message")?;
        if message.len() > MAX_ABORT_MESSAGE_LEN {
            return Err(ProtoError::TooLarge {
                field: "message",
                length: message.len(),
                max: MAX_ABORT_MESSAGE_LEN,
            });
        }
        reader.finish("ABORT")?;
        Ok(Self { code, message })
    }
}

/// `TARGET_RESULT`（type `0x08`，C→S，每请求恰一次）：目标侧结果与统计，固定 40 字节。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TargetResultMsg {
    /// 目标最终状态码；未获得目标响应头时为 0，否则 100..=599。
    pub status: u16,
    /// 结果分类（0..=4）。
    pub outcome: TargetOutcome,
    /// 错误种类（0..=7；与失败 `ABORT` 的对应关系见 [`AbortCode::error_kind`]）。
    pub error_kind: ErrorKind,
    /// 发往目标的请求体字节数。
    pub request_bytes: u64,
    /// 目标响应体已发送字节数（SSE 为事件字节总和；失败时为已发送部分）。
    pub response_bytes: u64,
    /// 客户端发出的 `SSE_CHUNK` 帧数（非 SSE 为 0）。
    pub sse_events: u32,
    /// `SSE_CHUNK` 字节总和（非 SSE 为 0）。
    pub sse_bytes: u64,
    /// 目标侧耗时（毫秒）。
    pub duration_ms: u64,
}

impl TargetResultMsg {
    /// 固定编码长度（40 字节）。
    pub const LEN: usize = TARGET_RESULT_LEN;

    /// 编码为 `TARGET_RESULT` payload（固定 40 字节，不含帧头）。
    ///
    /// # 错误
    /// `status` 既不为 0 也不在 100..=599 时返回 [`ProtoError::InvalidField`]。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        validate_target_result_status(self.status)?;
        let mut writer = Writer::with_capacity(TARGET_RESULT_LEN);
        writer.write_u16(self.status);
        writer.write_u8(self.outcome.as_u8());
        writer.write_u8(self.error_kind.as_u8());
        writer.write_u64(self.request_bytes);
        writer.write_u64(self.response_bytes);
        writer.write_u32(self.sse_events);
        writer.write_u64(self.sse_bytes);
        writer.write_u64(self.duration_ms);
        Ok(writer.into_bytes())
    }

    /// 从 `TARGET_RESULT` payload 解码（必须恰为 40 字节）。
    ///
    /// 校验长度、`status`（0 或 100..=599）、`outcome` ∈ 0..=4、`errorKind` ∈ 0..=7。
    /// 不对 `sseEvents`/`sseBytes`/`outcome` 的跨字段一致性做额外推断（协议允许 0 事件 SSE，
    /// 统计口径由发送方保证）。
    ///
    /// # 错误
    /// 长度不为 40 → [`ProtoError::LengthMismatch`]；枚举/状态码越界 →
    /// [`ProtoError::InvalidField`]（`field` 为 `"status"` / `"outcome"` / `"errorKind"`）。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() != TARGET_RESULT_LEN {
            return Err(ProtoError::LengthMismatch {
                field: "TARGET_RESULT payload",
                expected: TARGET_RESULT_LEN,
                actual: payload.len(),
            });
        }
        let mut reader = Reader::new(payload);
        let status = reader.read_u16("status")?;
        validate_target_result_status(status)?;
        let outcome = TargetOutcome::try_from(reader.read_u8("outcome")?)?;
        let error_kind = ErrorKind::try_from(reader.read_u8("errorKind")?)?;
        let request_bytes = reader.read_u64("requestBytes")?;
        let response_bytes = reader.read_u64("responseBytes")?;
        let sse_events = reader.read_u32("sseEvents")?;
        let sse_bytes = reader.read_u64("sseBytes")?;
        let duration_ms = reader.read_u64("durationMs")?;
        reader.finish("TARGET_RESULT")?;
        Ok(Self {
            status,
            outcome,
            error_kind,
            request_bytes,
            response_bytes,
            sse_events,
            sse_bytes,
            duration_ms,
        })
    }
}

/// `WINDOW_UPDATE`（type `0x09`，v1 为 S→C）：归还该流发送信用 `increment` 字节，固定 4 字节。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowUpdate {
    /// 归还的信用字节数，必须 `> 0`。
    pub increment: u32,
}

impl WindowUpdate {
    /// 构造并校验 `increment > 0`。
    ///
    /// # 错误
    /// `increment == 0` 返回 [`ProtoError::InvalidField`]（`field = "increment"`）。
    pub fn new(increment: u32) -> Result<Self, ProtoError> {
        let message = Self { increment };
        message.validate()?;
        Ok(message)
    }

    /// 校验 `increment > 0`（编码与解码共用）。
    fn validate(&self) -> Result<(), ProtoError> {
        if self.increment == 0 {
            return Err(ProtoError::invalid("increment", "must be greater than 0"));
        }
        Ok(())
    }

    /// 编码为 `WINDOW_UPDATE` payload（4 字节大端 `increment`）。
    ///
    /// # 错误
    /// `increment == 0` → [`ProtoError::InvalidField`]（`field = "increment"`）。
    pub fn encode(&self) -> Result<Bytes, ProtoError> {
        self.validate()?;
        let mut writer = Writer::with_capacity(WINDOW_UPDATE_LEN);
        writer.write_u32(self.increment);
        Ok(writer.into_bytes())
    }

    /// 从 `WINDOW_UPDATE` payload 解码（必须恰为 4 字节且 `increment > 0`）。
    ///
    /// # 错误
    /// 长度不为 4 → [`ProtoError::LengthMismatch`]；`increment == 0` →
    /// [`ProtoError::InvalidField`]（`field = "increment"`）。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.len() != WINDOW_UPDATE_LEN {
            return Err(ProtoError::LengthMismatch {
                field: "WINDOW_UPDATE payload",
                expected: WINDOW_UPDATE_LEN,
                actual: payload.len(),
            });
        }
        let mut reader = Reader::new(payload);
        let increment = reader.read_u32("increment")?;
        let message = Self { increment };
        message.validate()?;
        Ok(message)
    }
}

/// `HEARTBEAT`（type `0x06`，双向）：空 payload 的单位型消息。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Heartbeat;

impl Heartbeat {
    /// 固定 payload 长度（0 字节）。
    pub const LEN: usize = 0;

    /// 编码为空的 `HEARTBEAT` payload。
    pub fn encode(&self) -> Bytes {
        Bytes::new()
    }

    /// 校验并解码 `HEARTBEAT` payload：必须为空。
    ///
    /// # 错误
    /// 非空 payload → [`ProtoError::LengthMismatch`]（`expected = 0`）。
    pub fn decode(payload: &[u8]) -> Result<Self, ProtoError> {
        if payload.is_empty() {
            Ok(Self)
        } else {
            Err(ProtoError::LengthMismatch {
                field: "HEARTBEAT payload",
                expected: 0,
                actual: payload.len(),
            })
        }
    }
}

/// 校验 `RESPONSE` **后续帧**（纯响应体块）的 payload 长度：必须为 `1..=65536` 字节。
///
/// 首帧用 [`ResponseFirst::decode`]/[`ResponseFirst::encode`]；本函数供流层在收到同一流
/// 第二个及之后的 `RESPONSE` 帧时调用。帧头层只校验 ≤196608 的统一上限。
///
/// # 错误
/// 空 payload → [`ProtoError::InvalidField`]（`field = "RESPONSE bodyChunk"`）；
/// 超过 65536 → [`ProtoError::TooLarge`]。
pub fn validate_response_body_chunk(payload: &[u8]) -> Result<(), ProtoError> {
    if payload.is_empty() {
        return Err(ProtoError::invalid(
            "RESPONSE bodyChunk",
            "must not be empty",
        ));
    }
    if payload.len() > MAX_CHUNK {
        return Err(ProtoError::TooLarge {
            field: "RESPONSE bodyChunk",
            length: payload.len(),
            max: MAX_CHUNK,
        });
    }
    Ok(())
}

/// 校验 `SSE_CHUNK`（type `0x04`）payload 长度：必须为 `1..=65536` 字节。
///
/// 与帧头校验规则一致，供直接处理消息载荷的调用方显式校验。
///
/// # 错误
/// 空 payload → [`ProtoError::InvalidField`]（`field = "SSE_CHUNK payload"`）；
/// 超过 65536 → [`ProtoError::TooLarge`]。
pub fn validate_sse_chunk(payload: &[u8]) -> Result<(), ProtoError> {
    if payload.is_empty() {
        return Err(ProtoError::invalid(
            "SSE_CHUNK payload",
            "must not be empty",
        ));
    }
    if payload.len() > MAX_CHUNK {
        return Err(ProtoError::TooLarge {
            field: "SSE_CHUNK payload",
            length: payload.len(),
            max: MAX_CHUNK,
        });
    }
    Ok(())
}
