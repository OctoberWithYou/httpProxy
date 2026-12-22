//! `httpx-tunnel` —— HPX3 v3 隧道数据面：zstd 逐帧流、多路复用、信用流控、心跳、服务端会话、
//! 客户端连接循环与 hyper HTTP/1.1 目标转发（WP-05，architecture §9.4/§9.5/§9.6，`docs/protocol.md`）。
//!
//! # 模块
//! - [`zstd_stream`]：认证后双向 zstd 流包装（每帧写后同步 flush、接收端增量解码）。
//! - [`server`]：[`accept_tunnel`] 完成预认证（10s 超时、`CLIENT_HELLO` 校验、常量时间令牌比较、
//!   `SERVER_AUTH_OK`/`SERVER_REJECT`、zstd 切换），返回可克隆的 [`TunnelSession`]。每连接
//!   reader/writer/heartbeat 任务；`TunnelSession::request_with_ctx`（代理采集路径）按协议发送
//!   `REQUEST`、聚合 `RESPONSE` 或桥接 SSE 为 [`TunnelChunkStream`]。
//! - [`client`]：[`perform_client_handshake`] 完成客户端预认证；[`run_client_connection`] 运行
//!   认证后连接：接收 `REQUEST` 并发调用 [`TargetForwarder`]，发送 `RESPONSE`/`SSE_*`/`ABORT`/
//!   `TARGET_RESULT`，按 `WINDOW_UPDATE` 遵守发送信用窗口，并运行心跳。
//! - [`forward`]：[`TargetForwarder`] 用 hyper 1 HTTP/1.1 + tokio-rustls 直连实例固定目标，保留
//!   原始 request-target，连接/响应头超时与错误分类映射到 `ABORT`/`TARGET_RESULT`。
//! - [`error`]：类型化错误 [`TunnelReject`] / [`TunnelRequestError`] / [`TunnelStreamError`] /
//!   [`ClientHandshakeError`] / [`ClientRunError`]。
//!
//! # 强制调用约定（SE t36/t42 交接）
//! - 发送 `REQUEST` 使用 `RequestMsg::encode_with_max_body(maxRequestBodyBytes)`（[`server`] 已强制）；
//! - 收到同一流第 2+ 个 `RESPONSE` 帧在交付前调用 `validate_response_body_chunk`（1..=65536）；
//! - 代理采集路径使用 [`TunnelSession::request_with_ctx`] 传入 `request_admitted` 返回的
//!   `RequestCtx`，使 `target_dispatched`/`target_outcome_ctx` 精确归属该请求；`TunnelSession::request`
//!   不产生 target 指标，仅适合 metrics disabled、直接单测或兼容调用；
//! - `TARGET_RESULT` 的 `target_outcome_ctx` 总在请求终态/SSE 终态事件之前记录；异常断连由本模块补
//!   `Cancelled` outcome 归还 `target.inFlight`；
//! - `tunnelToken` 不进入任何日志、错误文本或指标标签（`ClientHello` 的 `Debug` 已脱敏）。
//!
//! # 快速接线
//! ```no_run
//! use std::sync::Arc;
//! use std::net::SocketAddr;
//! use arc_swap::ArcSwap;
//! use httpx_metrics::Metrics;
//! use httpx_tunnel::{accept_tunnel, TunnelAcceptConfig};
//! use tokio_util::sync::CancellationToken;
//! # async fn demo<S>(stream: S, settings: Arc<ArcSwap<httpx_types::TunnelRuntimeConfig>>, peer: SocketAddr, cancel: CancellationToken) -> Result<(), httpx_tunnel::TunnelReject>
//! # where S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static {
//! let cfg = TunnelAcceptConfig { settings, metrics: Arc::new(Metrics::disabled()) };
//! let session = accept_tunnel(stream, cfg, peer, cancel).await?;
//! let _closed = session.closed();
//! # let _ = session;
//! # Ok::<(), httpx_tunnel::TunnelReject>(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod client;
pub mod error;
pub mod forward;
mod handshake;
mod heartbeat;
pub mod server;
mod types;
pub mod zstd_stream;

pub use client::{
    perform_client_handshake, run_client_connection, run_client_connection_with_activity,
};
pub use error::{
    ClientHandshakeError, ClientRunError, TunnelReject, TunnelRequestError, TunnelStreamError,
};
pub use forward::{ConnectionGuard, TargetFailure, TargetForwarder, TargetResponse};
pub use server::{
    accept_tunnel, TunnelAcceptConfig, TunnelChunkAbortHandle, TunnelChunkStream, TunnelSession,
    PREAUTH_TIMEOUT,
};
pub use types::{OutboundRequest, TunnelResponse};
pub use zstd_stream::{ZstdReader, ZstdWriter};
