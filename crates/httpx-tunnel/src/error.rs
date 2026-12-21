//! `httpx-tunnel` 的类型化错误。
//!
//! - [`TunnelReject`]：服务端 `accept_tunnel` 预认证失败原因（供 `httpx-proxy` 记录/计 `tunnel.client`）。
//! - [`TunnelRequestError`]：`TunnelSession::request` 的失败分类（`httpx-proxy` 映射为 502/504）。
//! - [`TunnelStreamError`]：`TunnelChunkStream`（SSE）流中途错误。
//! - [`ClientHandshakeError`] / [`ClientRunError`]：客户端握手与连接运行错误（`httpx-client` 映射退出码/重试）。
//!
//! 所有错误文本均不含 `tunnelToken`、请求体、响应体或 Authorization/Cookie 内容。

use std::io;

use httpx_proto::{AbortCode, ProtoError, RejectCode};
use thiserror::Error;

/// `accept_tunnel` 预认证失败的分类。
#[derive(Debug, Error)]
pub enum TunnelReject {
    /// TLS 后 10 秒内未收到完整 `CLIENT_HELLO`（协议要求不发送 `SERVER_REJECT`，直接关闭）。
    #[error("pre-authentication timed out before a complete CLIENT_HELLO")]
    PreAuthTimeout,
    /// 实例取消令牌或连接关闭导致握手被取消。
    #[error("pre-authentication cancelled")]
    Cancelled,
    /// 预认证期间底层读写失败（含对端提前关闭）。
    #[error("I/O error during pre-authentication: {0}")]
    Io(#[source] io::Error),
    /// 预认证帧畸形/超上限/非 `CLIENT_HELLO` 首帧等；已尽力发送 `SERVER_REJECT`。
    #[error("pre-authentication protocol error: {0}")]
    Protocol(String),
    /// `CLIENT_HELLO` magic/version/authMethod/字段非法；已尽力发送 `SERVER_REJECT`。
    #[error("CLIENT_HELLO rejected: {0}")]
    BadHello(String),
    /// 令牌缺失/长度非法/不匹配/已轮换；已发送 `SERVER_REJECT(AUTH_FAILED)`。
    #[error("tunnel authentication failed")]
    AuthFailed,
    /// 运行时快照无法构造合法的 `SERVER_AUTH_OK`（配置异常，已尽力发送 `SERVER_REJECT(INTERNAL)`）。
    #[error("tunnel instance unavailable or misconfigured: {0}")]
    Unavailable(String),
}

/// `TunnelSession::request` / `request_with_ctx` 的失败分类（architecture §9.5 映射到下游 502/504）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum TunnelRequestError {
    /// 隧道客户端在完成该请求前断开/会话已关闭（下游映射 502）。
    #[error("tunnel client disconnected before completing the request")]
    ClientGone,
    /// 目标连接被拒/DNS/网络不可达（502）。
    #[error("target unreachable")]
    TargetUnreachable,
    /// 建立目标连接超时（504）。
    #[error("target connect timed out")]
    TargetConnectTimeout,
    /// 等待目标响应头超时（504）。
    #[error("target response header timed out")]
    TargetResponseTimeout,
    /// 目标 TLS 握手/证书校验失败（502）。
    #[error("target TLS error")]
    TargetTls,
    /// 目标 HTTP 协议错误（502）。
    #[error("target protocol error")]
    TargetProtocol,
    /// 已发送响应头后目标失败（仅流终止）。
    #[error("target failed after response headers")]
    TargetFailedAfterHeaders,
    /// 下游取消/断开（`ABORT(DOWNSTREAM_CLOSED)`）。
    #[error("request cancelled by downstream")]
    Cancelled,
    /// 内部错误（协议不可解析的响应、编码失败等；502）。
    #[error("internal tunnel error")]
    Internal,
}

impl TunnelRequestError {
    /// 将客户端发来的 `ABORT(code)` 映射为请求错误分类（architecture §9.5 / protocol §6.5）。
    pub fn from_abort_code(code: AbortCode) -> Self {
        match code {
            AbortCode::TargetUnreachable => Self::TargetUnreachable,
            AbortCode::TargetConnectTimeout => Self::TargetConnectTimeout,
            AbortCode::TargetResponseTimeout => Self::TargetResponseTimeout,
            AbortCode::TargetTlsError => Self::TargetTls,
            AbortCode::TargetProtocolError => Self::TargetProtocol,
            AbortCode::TargetFailedAfterHeaders => Self::TargetFailedAfterHeaders,
            // protocol §6.5：仅 DOWNSTREAM_CLOSED 映射为 Cancelled；REQUEST_INVALID（客户端无法
            // 解析/处理 REQUEST）属于响应头前的 502 BAD_GATEWAY 类失败。
            AbortCode::DownstreamClosed => Self::Cancelled,
            AbortCode::RequestInvalid => Self::TargetProtocol,
            AbortCode::Internal | AbortCode::ClientShutdown => Self::Internal,
        }
    }
}

/// `TunnelChunkStream`（SSE 响应流）中途错误。
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TunnelStreamError {
    /// 隧道客户端发送 `ABORT(code)` 终止了该流（例如目标在响应头后失败）。
    #[error("tunnel stream aborted by client: {0:?}")]
    Aborted(AbortCode),
    /// 隧道连接在 `SSE_END` 之前关闭（客户端断开/心跳超时/发送失败）。
    #[error("tunnel client disconnected before the SSE stream completed")]
    ClientGone,
    /// 流期间收到协议不允许的事件顺序（内部防御）。
    #[error("tunnel protocol error while streaming: {0}")]
    Protocol(String),
}

/// 客户端预认证握手（`perform_client_handshake`）失败分类。
#[derive(Debug, Error)]
pub enum ClientHandshakeError {
    /// 预认证期间 I/O 错误。
    #[error("I/O error during tunnel handshake: {0}")]
    Io(#[source] io::Error),
    /// 对端响应帧/消息不符合 HPX3 v3。
    #[error("protocol error during tunnel handshake: {0}")]
    Protocol(String),
    /// 等待 `SERVER_AUTH_OK`/`SERVER_REJECT` 超时。
    #[error("tunnel handshake timed out")]
    Timeout,
    /// 调用方取消（信号/关闭）。
    #[error("tunnel handshake cancelled")]
    Cancelled,
    /// 服务端返回 `SERVER_REJECT`；`code` 决定 `httpx-client` 退出码/是否可重试。
    #[error("tunnel authentication rejected ({code:?}): {message}")]
    Rejected {
        /// 服务端拒绝码（`BAD_VERSION` / `AUTH_FAILED` / `INSTANCE_UNAVAILABLE` / `PROTOCOL_ERROR` / `INTERNAL`）。
        code: RejectCode,
        /// 服务端消息（≤256 字节，不含秘密）。
        message: String,
    },
}

impl From<ProtoError> for ClientHandshakeError {
    fn from(err: ProtoError) -> Self {
        Self::Protocol(err.to_string())
    }
}

/// `run_client_connection` 结束原因（`httpx-client` 据此决定重连退避或致命退出）。
#[derive(Debug, Error)]
pub enum ClientRunError {
    /// 连接被服务端关闭/网络断开/心跳超时/写失败：可退避重连。
    #[error("tunnel connection closed: {0}")]
    Disconnected(String),
    /// 协议错误或不可恢复的本地编码错误：退出码 1，不重试。
    #[error("tunnel protocol error: {0}")]
    Protocol(String),
    /// 调用方触发关闭（信号/正常停止）：正常退出。
    #[error("tunnel client shut down")]
    Shutdown,
}
