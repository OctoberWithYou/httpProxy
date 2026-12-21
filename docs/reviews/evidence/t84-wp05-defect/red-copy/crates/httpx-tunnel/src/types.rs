//! 跨 crate 公共请求/响应数据类型（architecture §5.4）。

use bytes::Bytes;
use http::{HeaderMap, Method, StatusCode};

use crate::server::TunnelChunkStream;

/// 代理层交给隧道会话的上游请求（方法、原始 request-target、已过滤请求头、完整请求体）。
///
/// 字段与 architecture §5.4 一致；`raw_target` 是不经 WHATWG URL 规范化的原始 path+query 字符串
/// （`httpx-tunnel::forward` 会原样拼入上游 URI，保留 `%xx` 大小写、点段、`//` 与空 query）。
#[derive(Debug, Clone)]
pub struct OutboundRequest {
    /// HTTP 方法（已由入口限制为 7 个允许方法之一的大写形式）。
    pub method: Method,
    /// 原始 request-target（path+query；通常以 `/` 开头）。
    pub raw_target: String,
    /// 已由代理入口过滤后的请求头（不包含 hop-by-hop/受限头/Host/伪头）。
    pub headers: HeaderMap,
    /// 完整请求体（已受 `maxRequestBodyBytes` 限制）。
    pub body: Bytes,
}

/// `TunnelSession::request` / `request_with_ctx` 的响应（architecture §5.4）。
pub enum TunnelResponse {
    /// 普通 HTTP 响应：隧道层已收集完整响应体（`RESPONSE` 帧直到 `END_STREAM`）。
    Buffered {
        /// 目标 HTTP 状态码。
        status: StatusCode,
        /// 目标响应头（未过滤的原始头，多值保留）。
        headers: HeaderMap,
        /// 完整响应体。
        body: Bytes,
    },
    /// SSE 响应：已收到 `SSE_HEAD`，`chunks` 逐块产出后续 `SSE_CHUNK`，直到 `SSE_END`。
    Streaming {
        /// 目标 HTTP 状态码。
        status: StatusCode,
        /// 目标响应头（未过滤的原始头，多值保留）。
        headers: HeaderMap,
        /// SSE 数据块流；`Drop`/显式 `abort()` 会向客户端发送 `ABORT(DOWNSTREAM_CLOSED)`（幂等）。
        chunks: TunnelChunkStream,
    },
}

impl std::fmt::Debug for TunnelResponse {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Buffered {
                status,
                headers,
                body,
            } => formatter
                .debug_struct("TunnelResponse::Buffered")
                .field("status", status)
                .field("headers", headers)
                .field("body_len", &body.len())
                .finish(),
            Self::Streaming {
                status, headers, ..
            } => formatter
                .debug_struct("TunnelResponse::Streaming")
                .field("status", status)
                .field("headers", headers)
                .finish_non_exhaustive(),
        }
    }
}
