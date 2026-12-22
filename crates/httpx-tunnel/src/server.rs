//! 隧道服务端：预认证握手、`TunnelSession`、帧读写任务、每流队列与流控、心跳与指标埋点。
//!
//! # 结构（architecture §9.4）
//! - `accept_tunnel`（在 `httpx-proxy` 的 TLS 监听层完成握手后调用）：10s 内读取明文
//!   `CLIENT_HELLO`（精确按帧读取、不预读 zstd 字节）→ 校验 magic/version/authMethod/字段 →
//!   常量时间比较令牌 → 发送明文 `SERVER_AUTH_OK` 并 flush → 之后双向切换为 zstd（level 来自
//!   `SERVER_AUTH_OK`）。
//! - 认证后每个连接有四个角色：`reader`（增量解压 → 校验帧 → 分发）、`writer`（有界队列 →
//!   逐帧写 zstd → flush → TLS）、`heartbeat`（空闲时按随机化周期发送 `HEARTBEAT` 并检测 `3×interval` 无入站帧）、
//!   以及 `TunnelSession` 句柄（`request` / `request_with_ctx`）。
//! - 每流接收分两类，均有明确硬上界（t63/F-01/F-02 修复）：
//!   * 普通控制/响应事件（`RESPONSE` 帧、`SSE_HEAD`、终态）经每流 unbounded `mpsc` 内存通道，
//!     reader 仅做同步入队，永不等待下游或 writer；
//!   * `SSE_CHUNK` 载荷不逐帧分配事件对象，而是写入每流 `SseQueue`：连续 `BytesMut` 载荷缓冲
//!     的字节数等于 `outstanding_bytes`，严格 ≤ `initialWindow`（1 MiB，超窗即协议错误关闭连接）；
//!     原始帧长度按 RLE 段（`SseRun{len,count}`，8 字节/段）记录在 `VecDeque` 中，段数硬上限
//!     `MAX_PENDING_SSE_RUNS`（65,536 → 元数据 ≤512 KiB）。因此每流 SSE 待消费内存上界约
//!     1 MiB 载荷 + 512 KiB 元数据（与事件个数无关）：1 字节×1 MiB 的极端合法输入只占 1 个
//!     RLE 段（`len=1, count=1,048,576`），不会产生百万个 `StreamEvent`/`Bytes` 对象；下游消费时
//!     仍按原 `SSE_CHUNK` 帧边界逐帧产出并逐帧归还信用，`sse.events` 计数与原始帧数精确一致。
//!     段数超限（大量交替不同长度的未合并小帧）按协议错误关闭连接；客户端 `send_sse_response`
//!     会把已就绪的目标数据帧合并为 ≤`maxChunkBytes` 的 `SSE_CHUNK`，正常客户端不会触发该上限。
//!   * 普通 `RESPONSE` 事件仍经 mpsc 交给 `request_inner` 整包收集（Buffered 语义：响应体本身
//!     无 1 MiB 窗口上界承诺，内存与响应体同阶）；`SSE_CHUNK` 是唯一“协议承诺 1 MiB 有界但按帧
//!     可能百万对象”的路径，已由 `SseQueue` 的载荷字节 + RLE 段数双硬上界彻底消除。
//! - **reader 从不等待 writer 队列**：`RESPONSE` 帧归还的信用在 `handle_response` 中只做
//!   `queue_window_credit`（按流累计到 `pending_credits` + `credit_notify.notify_one()`，纯内存操作）；
//!   writer 任务在可写时（每次写帧前后及被 `credit_notify` 唤醒时）直接取出 pending credits 合并为
//!   `WINDOW_UPDATE` 写出，不占用有限的写出队列，因此 TLS 写阻塞或写出队列满都不会阻塞 reader。
//!   writer 失败/取消由 `mark_closed` 统一处理；reader 观察到取消令牌后静默退出，不把 writer 关闭
//!   误记为 `tunnel.receive` 协议错误（写失败只由 writer 记一次 `tunnel.send`）。
//!
//! # Metrics 归属（t41/t42 约定）
//! - 每条连接认证成功调用一次 `tunnel_opened`，关闭时恰好一次 `tunnel_closed`；每帧
//!   `tunnel_frame_in/out`；底层 TLS 字节由私有 `CountingReader`/`CountingWriter` 统计 wire bytes。
//! - `TunnelSession::request_with_ctx(req, ctx)` 使用代理 `request_admitted` 返回的同一 `RequestCtx`：
//!   `REQUEST` 帧**成功写入并 flush** 后（writer task 回调）若 `ctx.is_tracked()` 调
//!   `metrics.target_dispatched(instance, body_len)` 一次；收到客户端 `TARGET_RESULT` 时调用
//!   `metrics.target_outcome_ctx(&ctx, …)` 一次。对已 `target_dispatched` 但没有 `TARGET_RESULT`
//!   的异常路径（下游断开/Drop 请求 future/连接关闭），本模块补一次
//!   `TargetOutcome::cancelled(0, elapsed)` 以归还 `target.inFlight` 且不重复计目标错误。
//! - tracked ctx 的终态事件（响应末帧/`SSE_END`/`ABORT`）在 `TARGET_RESULT` 处理并调用
//!   `target_outcome_ctx` **之后**才交付给 `request_with_ctx`/`TunnelChunkStream`，保证代理随后调用的
//!   `request_completed_ctx`/`request_failed_ctx`/`sse_*_ctx` 一定晚于 `target_outcome_ctx`，
//!   `TargetErrorCredit` 能被正确消费。`request(req)` 没有 `RequestCtx`：不产生任何 target 指标
//!   （不调用 `target_dispatched`/`target_outcome`），仅适合 metrics disabled、直接单测或兼容调用；
//!   **`httpx-proxy` 采集路径必须使用 `request_with_ctx`**。

use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use bytes::{Bytes, BytesMut};
use futures_util::Stream;
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use httpx_metrics::{FrameKind, Metrics, RequestCtx, TargetOutcome as MetricsTargetOutcome};
use httpx_proto::{
    AbortCode, AbortMsg, ClientHello, Flags, Frame, FrameCodec, FrameType, HeaderField, Heartbeat,
    ProtoError, RejectCode, RequestMsg, ResponseFirst, ServerAuthOk, ServerReject, SseHead,
    TargetOutcome as ProtoTargetOutcome, TargetResultMsg, WindowUpdate, INITIAL_WINDOW, MAX_CHUNK,
    MAX_STREAM_ID,
};
use httpx_types::{TargetScheme as TypesTargetScheme, TunnelRuntimeConfig};
use tokio::io::{AsyncRead, AsyncWrite, ReadHalf, WriteHalf};
use tokio::sync::{mpsc, oneshot, watch, Notify};
use tokio_util::sync::CancellationToken;
use tracing::debug;
use uuid::Uuid;

use crate::error::{TunnelReject, TunnelRequestError, TunnelStreamError};
use crate::handshake::{read_plain_frame, write_plain_frame, PlainReadError, PlainWriteError};
use crate::heartbeat::{heartbeat_death_timeout, heartbeat_is_due, random_heartbeat_gap};
use crate::types::{OutboundRequest, TunnelResponse};
use crate::zstd_stream::{ZstdReader, ZstdWriter};

/// TLS 完成后等待首帧 `CLIENT_HELLO` 的超时（protocol.md §4.1/§5.1）。
pub const PREAUTH_TIMEOUT: Duration = Duration::from_secs(10);

/// 写出通道容量（帧）。承载 REQUEST / Heartbeat / ABORT；WINDOW_UPDATE 信用由 writer 直接补发，
/// 不占用本队列，因此队列满（慢 TLS 写）不会阻塞 reader。有界避免慢写无限堆积。
const WRITER_QUEUE_CAPACITY: usize = 256;
/// 每流 SSE 事件长度 RLE 段数硬上限（每段 8B → 元数据 ≤512 KiB）。载荷字节仍由 `initialWindow`
/// （1 MiB）严格限制；段数/载荷双上界保证每流 SSE 待消费内存有界（≈1.5 MiB + 常数）。
const MAX_PENDING_SSE_RUNS: usize = 65_536;
/// 分配 `SERVER_AUTH_OK.connId` 的进程级单调计数器（仅诊断用途，非安全边界）。
static NEXT_CONN_ID: AtomicU64 = AtomicU64::new(1);

/// `accept_tunnel` 需要的配置：运行时快照热配置 + 指标句柄。
///
/// 每次新连接在握手开始时读取一次 `settings.load_full()` 快照；后续连接内参数固定（协议 §5.2）。
#[derive(Clone)]
pub struct TunnelAcceptConfig {
    /// 实例运行时热配置（令牌/目标/压缩级别/心跳/超时/限额）。
    pub settings: Arc<ArcSwap<TunnelRuntimeConfig>>,
    /// 实例级指标句柄（禁用态内部自动忽略）。
    pub metrics: Arc<Metrics>,
}

/// 已认证隧道的服务端会话句柄（`Clone` 共享同一连接；可放入客户端池）。
#[derive(Clone)]
pub struct TunnelSession {
    inner: Arc<SessionInner>,
}

impl fmt::Debug for TunnelSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TunnelSession")
            .field("instance_id", &self.inner.instance_id)
            .field("client_id", &self.inner.client_id)
            .field("remote_ip", &self.inner.remote_ip)
            .field("closed", &self.is_closed())
            .finish()
    }
}

impl TunnelSession {
    /// 客户端在 `CLIENT_HELLO.clientId` 中提供的诊断 ID（可空）。
    pub fn client_id(&self) -> Option<String> {
        self.inner.client_id.clone()
    }

    /// 隧道对端 IP（由 `accept_tunnel` 的 `peer: SocketAddr` 传入，监听层在 TLS 握手前记录）。
    pub fn remote_ip(&self) -> IpAddr {
        self.inner.remote_ip
    }

    /// 会话是否已关闭（主动 `close()`、心跳超时、协议错误、客户端断开或实例取消）。
    pub fn is_closed(&self) -> bool {
        self.inner.closed.load(Ordering::Acquire)
    }

    /// 订阅关闭状态：当前值 + 关闭时变为 `true` 的通知（`watch::Receiver`）。
    pub fn closed(&self) -> watch::Receiver<bool> {
        self.inner.closed_tx.subscribe()
    }

    /// 会话首次关闭的安全静态原因（仅诊断/日志，不含令牌或请求内容）：
    /// `client disconnected`（对端 EOF/断开）、`heartbeat timeout`、`closed by server`
    /// （令牌轮换/客户端池清理等主动关闭）、`instance cancelled`（实例停止/外部取消）、
    /// `protocol error`、`read error`、`write error`、`outbound encode error`、
    /// `stream id exhaustion` 等；会话尚未关闭时为 `None`。
    pub fn close_reason(&self) -> Option<&'static str> {
        self.inner.close_reason()
    }

    /// 主动关闭连接（令牌轮换/实例停止/客户端池清理）：幂等；取消读写/心跳任务、清空所有流，
    /// 等待中的 `request*` 以 [`TunnelRequestError::ClientGone`] 结束，SSE 流以
    /// [`TunnelStreamError::ClientGone`] 结束。
    pub fn close(&self) {
        self.inner.mark_closed("closed by server");
    }

    /// 发送一个请求并等待响应（**不产生 target 指标**：没有 `RequestCtx` 可归属）。
    ///
    /// 语义与 [`TunnelSession::request_with_ctx`] 完全相同（帧格式、流控、错误映射、返回类型）；
    /// 区别仅在于不调用 `metrics.target_dispatched`/`metrics.target_outcome_ctx`。适用于 metrics
    /// disabled、直接单测或兼容调用；`httpx-proxy` 的采集路径必须使用 `request_with_ctx`。
    pub async fn request(
        &self,
        req: OutboundRequest,
    ) -> Result<TunnelResponse, TunnelRequestError> {
        self.request_inner(req, None).await
    }

    /// 发送一个请求并等待响应，使用代理 `request_admitted` 返回的 [`RequestCtx`] 归属 target 指标。
    ///
    /// 与 [`TunnelSession::request`] 相同的帧/返回/流控行为；额外保证：
    /// - `REQUEST` 成功写入并 flush 后，若 `ctx.is_tracked()` 调用且仅调用一次
    ///   `metrics.target_dispatched(instance, body_len)`；
    /// - 每个已 dispatched 的请求有且仅有一次 `metrics.target_outcome_ctx(&ctx, …)`：正常/失败/
    ///   取消以客户端 `TARGET_RESULT` 为准；下游断开、请求 future 被 Drop、连接关闭等无
    ///   `TARGET_RESULT` 的异常路径由本模块补 `TargetOutcome::cancelled(0, elapsed)`；
    /// - `target_outcome_ctx` 总是在本方法返回终态（`Ok`/`Err`）或 SSE 流产出终态事件之前调用；
    /// - 请求生命周期终态（`request_completed_ctx`/`request_failed_ctx`/`sse_completed_ctx`/
    ///   `sse_aborted_ctx`）仍由代理用同一个 `ctx` 每令牌恰好调用一次。
    ///
    /// `ctx.is_tracked()==false`（接纳时指标禁用）时与 `request` 行为相同且不产生任何 target 指标。
    pub async fn request_with_ctx(
        &self,
        req: OutboundRequest,
        ctx: RequestCtx,
    ) -> Result<TunnelResponse, TunnelRequestError> {
        let tracked = if ctx.is_tracked() { Some(ctx) } else { None };
        self.request_inner(req, tracked).await
    }

    async fn request_inner(
        &self,
        req: OutboundRequest,
        ctx: Option<RequestCtx>,
    ) -> Result<TunnelResponse, TunnelRequestError> {
        if self.is_closed() {
            return Err(TunnelRequestError::ClientGone);
        }
        let body_len = req.body.len() as u64;
        let method = req.method.as_str().to_owned();
        let proto_headers = match header_map_to_fields(&req.headers) {
            Ok(fields) => fields,
            Err(()) => return Err(TunnelRequestError::Internal),
        };
        let message = RequestMsg {
            method,
            raw_target: Bytes::from(req.raw_target.into_bytes()),
            headers: proto_headers,
            body: req.body,
        };
        // 强制使用带协商上限的编码入口（SE t36/WP-03 交接）：body.len() <= maxRequestBodyBytes。
        let payload = match message.encode_with_max_body(self.inner.max_request_body_bytes) {
            Ok(payload) => payload,
            Err(_err) => return Err(TunnelRequestError::Internal),
        };

        let (tx, mut rx) = mpsc::unbounded_channel::<StreamEvent>();
        let stream_id = {
            let mut streams = lock_streams(&self.inner.streams);
            let mut attempts = 0u32;
            loop {
                let raw = self.inner.next_stream_id.fetch_add(1, Ordering::Relaxed);
                let id = raw & MAX_STREAM_ID;
                if id == 0 {
                    continue;
                }
                match streams.entry(id) {
                    Entry::Occupied(_) => {
                        attempts += 1;
                        if attempts > 4096 {
                            drop(streams);
                            self.inner.mark_closed("stream id exhaustion");
                            return Err(TunnelRequestError::Internal);
                        }
                    }
                    Entry::Vacant(slot) => {
                        slot.insert(StreamEntry {
                            tx: tx.clone(),
                            ctx: ctx.clone(),
                            body_len,
                            stage: StreamStage::AwaitingFirst,
                            pending_terminal: None,
                            wire_terminal: false,
                            queued: false,
                            dispatched: false,
                            pending_target_result: None,
                            target_done: false,
                            outstanding_bytes: 0,
                            sse_queue: Arc::new(SseQueue::new()),
                        });
                        break id;
                    }
                }
            }
        };
        // t79：StreamEntry.tx 是在途流唯一剩余的事件发送端，必须在此立即释放局部 `tx`。
        // 否则 `rx.recv().await` 期间本 future 仍隐式持有发送端：客户端断连时 mark_closed
        // 虽 drain 并丢弃 entry.tx，通道仍不会关闭，请求将永久挂起而不是返回 ClientGone。
        // 立即 drop 后，连接关闭（或正常移除 entry）丢弃 entry.tx 时 rx.recv() 即返回 None；
        // guard 的 abort_downstream/outcome 回收路径保持不变（mark_closed 已补 Cancelled）。
        drop(tx);
        let mut guard = RequestGuard {
            inner: Arc::clone(&self.inner),
            stream_id,
            armed: true,
        };

        // 发送 REQUEST 并等待 writer 真正写出 + flush（oneshot ack）。writer 在成功写出时调用
        // on_request_written：仅 tracked ctx 才计数 target_dispatched，并处理已提前到达的 TARGET_RESULT。
        // t63/F-04：仅当 `writer_tx.send().await` 成功（REQUEST 已进入 writer 队列）才置 `queued=true`。
        // 若 future 在 send 等待期间被 Drop，guard 的 abort_downstream 会看到 `!queued && !dispatched`
        // 并直接回滚 StreamEntry（不记 target outcome、不发 ABORT）；tokio mpsc send 取消安全保证
        // 未入队的 REQUEST 不会晚到客户端。
        let (ack_tx, ack_rx) = oneshot::channel();
        let request_frame = Frame::new(FrameType::Request, 0, stream_id, payload);
        if self
            .inner
            .writer_tx
            .send(WriterCmd {
                frame: request_frame,
                ack: Some(ack_tx),
            })
            .await
            .is_err()
        {
            // 保留 guard 武装：!queued && !dispatched 时 Drop 会直接移除 StreamEntry。
            return Err(TunnelRequestError::ClientGone);
        }
        // 入队成功（无 await 间隙，Drop 不会在这里插入）：标记 queued，后续取消走
        // `queued && !dispatched` 的 on_request_written/ABORT 路径。
        {
            let mut streams = lock_streams(&self.inner.streams);
            if let Some(entry) = streams.get_mut(&stream_id) {
                entry.queued = true;
            }
        }
        if ack_rx.await.is_err() {
            // writer 已退出；mark_closed 通常已清空 map，guard Drop 兜底清理/不误记 outcome。
            return Err(TunnelRequestError::ClientGone);
        }

        match rx.recv().await {
            Some(StreamEvent::ResponseFirst { first, end }) => {
                let status = match StatusCode::from_u16(first.status) {
                    Ok(status) => status,
                    Err(_) => {
                        guard.disarm();
                        return Err(TunnelRequestError::Internal);
                    }
                };
                let headers = match fields_to_header_map(&first.headers) {
                    Ok(headers) => headers,
                    Err(()) => {
                        guard.disarm();
                        return Err(TunnelRequestError::Internal);
                    }
                };
                let mut body = BytesMut::from(first.body_chunk.as_ref());
                if end {
                    guard.disarm();
                    return Ok(TunnelResponse::Buffered {
                        status,
                        headers,
                        body: body.freeze(),
                    });
                }
                loop {
                    match rx.recv().await {
                        Some(StreamEvent::ResponseChunk { data, end }) => {
                            body.extend_from_slice(&data);
                            if end {
                                guard.disarm();
                                return Ok(TunnelResponse::Buffered {
                                    status,
                                    headers,
                                    body: body.freeze(),
                                });
                            }
                        }
                        Some(StreamEvent::Abort { code, .. }) => {
                            guard.disarm();
                            return Err(TunnelRequestError::from_abort_code(code));
                        }
                        Some(_other) => {
                            guard.disarm();
                            return Err(TunnelRequestError::Internal);
                        }
                        None => {
                            guard.disarm();
                            return Err(TunnelRequestError::ClientGone);
                        }
                    }
                }
            }
            Some(StreamEvent::SseHead { head, queue }) => {
                let status = match StatusCode::from_u16(head.status) {
                    Ok(status) => status,
                    Err(_) => {
                        guard.disarm();
                        return Err(TunnelRequestError::Internal);
                    }
                };
                let headers = match fields_to_header_map(&head.headers) {
                    Ok(headers) => headers,
                    Err(()) => {
                        guard.disarm();
                        return Err(TunnelRequestError::Internal);
                    }
                };
                let handle = TunnelChunkAbortHandle::new(Arc::clone(&self.inner), stream_id);
                guard.disarm();
                Ok(TunnelResponse::Streaming {
                    status,
                    headers,
                    chunks: TunnelChunkStream {
                        rx,
                        handle,
                        queue,
                        done: false,
                    },
                })
            }
            Some(StreamEvent::Abort { code, .. }) => {
                guard.disarm();
                Err(TunnelRequestError::from_abort_code(code))
            }
            Some(_other) => {
                guard.disarm();
                Err(TunnelRequestError::Internal)
            }
            None => {
                guard.disarm();
                Err(TunnelRequestError::ClientGone)
            }
        }
    }
}

/// 运行中的隧道会话共享状态（`TunnelSession`、reader/writer/heartbeat 任务共用）。
struct SessionInner {
    instance_id: Uuid,
    remote_ip: IpAddr,
    client_id: Option<String>,
    metrics: Arc<Metrics>,
    writer_tx: mpsc::Sender<WriterCmd>,
    cancel: CancellationToken,
    closed_tx: watch::Sender<bool>,
    closed: AtomicBool,
    /// 首次关闭原因（安全静态诊断文本；由 `mark_closed` 在首次关闭时写入，二次关闭不覆盖）。
    close_reason: Mutex<Option<&'static str>>,
    opened: AtomicBool,
    streams: Mutex<HashMap<u32, StreamEntry>>,
    /// 待补发的 `WINDOW_UPDATE` 信用（按流累计字节，`u32` 每流不超过 1 MiB 窗口量级）。
    /// 由 reader/`TunnelChunkStream` 纯内存累加并 `credit_notify.notify_one()`；writer 独占消费。
    pending_credits: Mutex<HashMap<u32, u32>>,
    credit_notify: Notify,
    next_stream_id: AtomicU32,
    max_request_body_bytes: u32,
    initial_window: usize,
    last_rx_millis: Mutex<Instant>,
    /// 本端最近一次成功写出任意帧（数据/控制/心跳/WINDOW_UPDATE）的时刻，用于空闲才发心跳。
    last_tx_millis: Mutex<Instant>,
    started_at: Instant,
}

impl SessionInner {
    /// 记录最近一次收到合法入站帧的时刻（任意帧都刷新心跳活动时间）。
    fn touch(&self) {
        *lock_mutex(&self.last_rx_millis) = Instant::now();
    }

    fn last_rx_elapsed(&self) -> Duration {
        lock_mutex(&self.last_rx_millis).elapsed()
    }

    /// 记录本端最近一次成功写出任意帧的时刻（空闲才发心跳判定用）。
    fn touch_tx(&self) {
        *lock_mutex(&self.last_tx_millis) = Instant::now();
    }

    fn last_tx_elapsed(&self) -> Duration {
        lock_mutex(&self.last_tx_millis).elapsed()
    }

    fn elapsed_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }

    /// 首次关闭原因（尚未关闭时为 `None`）。
    fn close_reason(&self) -> Option<&'static str> {
        *lock_mutex(&self.close_reason)
    }

    /// 非阻塞地提交一帧（用于同步上下文：`abort_downstream` 的 ABORT 等）。写队列满时 spawn 一个
    /// 任务等待入队（每流至多一次 ABORT，数量受活跃流数约束）；连接关闭（receiver dropped）时静默
    /// 放弃。WINDOW_UPDATE 不经过本函数/写队列，而由 `queue_window_credit` 累计后 writer 直接补发。
    fn send_frame_nonblocking(&self, frame: Frame) {
        let cmd = WriterCmd { frame, ack: None };
        match self.writer_tx.try_send(cmd) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(cmd)) => {
                let tx = self.writer_tx.clone();
                if let Ok(handle) = tokio::runtime::Handle::try_current() {
                    handle.spawn(async move {
                        let _ = tx.send(cmd).await;
                    });
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    }

    /// 关闭连接（幂等）：通知 closed watcher、取消全部任务、清空流（丢弃 sender 使等待者得到
    /// `ClientGone`）、为已 dispatch 但无 `TARGET_RESULT` 的 tracked 流补一次 Cancelled outcome
    /// 以归还 target.inFlight，并恰好一次记录 `tunnel_closed`。
    fn mark_closed(&self, reason: &'static str) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        // 仅诊断：保存首个关闭原因（安全静态枚举文本），供代理监听层在 disconnected 日志中携带
        // `reason`（EOF/心跳超时/被服务端关闭/实例停止等）；二次 mark_closed 已早退，不覆盖首因。
        *lock_mutex(&self.close_reason) = Some(reason);
        let _ = self.closed_tx.send(true);
        self.cancel.cancel();
        let drained: Vec<StreamEntry> = {
            let mut streams = lock_streams(&self.streams);
            streams.drain().map(|(_, entry)| entry).collect()
        };
        let elapsed_ms = self.elapsed_ms();
        for mut entry in drained {
            if let Some(ctx) = entry.ctx.take() {
                if entry.dispatched && !entry.target_done {
                    let outcome = match entry.pending_target_result.take() {
                        Some(result) => target_outcome_from(result),
                        None => MetricsTargetOutcome::cancelled(0, elapsed_ms),
                    };
                    self.metrics.target_outcome_ctx(&ctx, &outcome);
                }
            }
        }
        if self.opened.load(Ordering::Acquire) {
            self.metrics.tunnel_closed(self.instance_id);
        }
        debug!(reason, instance = %self.instance_id, "tunnel session closed");
    }

    /// writer 成功写入并 flush 一个 `REQUEST` 帧后调用（writer task 内，保证先于 ack 唤醒请求方）。
    fn on_request_written(&self, stream_id: u32) {
        let mut to_record: Option<(RequestCtx, MetricsTargetOutcome)> = None;
        let mut terminal: Option<(mpsc::UnboundedSender<StreamEvent>, StreamEvent)> = None;
        let mut remove = false;
        {
            let mut streams = lock_streams(&self.streams);
            if let Some(entry) = streams.get_mut(&stream_id) {
                if !entry.dispatched {
                    entry.dispatched = true;
                    if let Some(ctx) = entry.ctx.clone() {
                        self.metrics
                            .target_dispatched(self.instance_id, entry.body_len);
                        if let Some(result) = entry.pending_target_result.take() {
                            entry.target_done = true;
                            to_record = Some((ctx, target_outcome_from(result)));
                            if let Some(event) = entry.pending_terminal.take() {
                                terminal = Some((entry.tx.clone(), event));
                            }
                        }
                    }
                    if entry.wire_terminal && (entry.ctx.is_none() || entry.target_done) {
                        remove = true;
                    }
                }
            }
            if remove {
                streams.remove(&stream_id);
            }
        }
        if let Some((ctx, outcome)) = to_record {
            self.metrics.target_outcome_ctx(&ctx, &outcome);
        }
        if let Some((tx, event)) = terminal {
            deliver_terminal(&tx, event);
        }
    }

    /// 流控：`SSE_CHUNK` 被下游消费后归还该流信用并扣减未归还字节。
    fn credit_stream(&self, stream_id: u32, amount: u32) {
        if amount == 0 {
            return;
        }
        {
            let mut streams = lock_streams(&self.streams);
            if let Some(entry) = streams.get_mut(&stream_id) {
                entry.outstanding_bytes = entry.outstanding_bytes.saturating_sub(amount as usize);
            }
        }
        self.queue_window_credit(stream_id, amount);
    }

    /// 非阻塞归还信用：只把增量累计进 `pending_credits` 并唤醒 writer；不碰 writer 有界队列，
    /// 因此 reader 与 `TunnelChunkStream::poll_next` 永不等待下游 TLS 写或 writer 队列。
    fn queue_window_credit(&self, stream_id: u32, amount: u32) {
        if amount == 0 {
            return;
        }
        {
            let mut pending = lock_mutex(&self.pending_credits);
            let slot = pending.entry(stream_id).or_insert(0);
            *slot = slot.saturating_add(amount);
        }
        self.credit_notify.notify_one();
    }

    /// 下游断开/Drop：发送一次 `ABORT(DOWNSTREAM_CLOSED)`、终止该流；如已 dispatch 且尚未有
    /// `TARGET_RESULT`，立即补 `TargetOutcome::cancelled`（之后迟到的 TARGET_RESULT 被忽略）。
    fn abort_downstream(&self, stream_id: u32) {
        let mut to_record: Option<(RequestCtx, MetricsTargetOutcome)> = None;
        {
            let mut streams = lock_streams(&self.streams);
            let Some(entry) = streams.get_mut(&stream_id) else {
                return;
            };
            if entry.wire_terminal {
                return;
            }
            // t63/F-04：REQUEST 尚未进入 writer 队列（future 在 `writer_tx.send().await` 等待期间被
            // Drop；tokio mpsc send 取消安全，消息未入队）→ 客户端从未见到该 streamId：直接回滚
            // StreamEntry，不记 target outcome，也不发送 ABORT(7)。对 `queued && !dispatched`
            // （已入队、writer 尚未写出）保持 on_request_written 路径：保留 entry 并发送 ABORT(7)。
            if !entry.queued && !entry.dispatched {
                streams.remove(&stream_id);
                return;
            }
            entry.wire_terminal = true;
            entry.stage = StreamStage::Done;
            entry.pending_terminal = None;
            if entry.dispatched && !entry.target_done {
                entry.target_done = true;
                if let Some(ctx) = entry.ctx.clone() {
                    let outcome = match entry.pending_target_result.take() {
                        Some(result) => target_outcome_from(result),
                        None => MetricsTargetOutcome::cancelled(0, self.elapsed_ms()),
                    };
                    to_record = Some((ctx, outcome));
                }
            }
            if entry.ctx.is_none() || entry.target_done {
                streams.remove(&stream_id);
            }
        }
        if let Some((ctx, outcome)) = to_record {
            self.metrics.target_outcome_ctx(&ctx, &outcome);
        }
        if let Ok(payload) = (AbortMsg {
            code: AbortCode::DownstreamClosed,
            message: "downstream closed".to_owned(),
        })
        .encode()
        {
            self.send_frame_nonblocking(Frame::new(FrameType::Abort, 0, stream_id, payload));
        }
    }

    /// 认证后入站帧状态机（纯同步内存操作，不等待 writer/队列；reader 循环因此永不被下游阻塞）。
    fn handle_inbound(&self, frame: Frame) -> Result<(), String> {
        let stream_id = frame.stream_id;
        match frame.typ {
            FrameType::Heartbeat => Ok(()),
            FrameType::WindowUpdate => {
                // v1 仅 S→C；C→S 的 WINDOW_UPDATE 协议保留但服务端忽略（帧层已校验精确 4 字节）。
                let _ = WindowUpdate::decode(&frame.payload).map_err(|err| err.to_string())?;
                Ok(())
            }
            FrameType::Request => Err("client must not send REQUEST frames".to_owned()),
            FrameType::Response => self.handle_response(stream_id, frame.payload, frame.flags),
            FrameType::SseHead => self.handle_sse_head(stream_id, &frame.payload),
            FrameType::SseChunk => self.handle_sse_chunk(stream_id, frame.payload),
            FrameType::SseEnd => self.handle_sse_end(stream_id),
            FrameType::Abort => self.handle_abort(stream_id, &frame.payload),
            FrameType::TargetResult => self.handle_target_result(stream_id, &frame.payload),
            other => Err(format!("unexpected inbound frame type {other:?}")),
        }
    }

    fn handle_response(&self, stream_id: u32, payload: Bytes, flags: u8) -> Result<(), String> {
        let end = flags & Flags::END_STREAM != 0;
        let payload_len = payload.len();
        let mut send_now: Option<StreamEvent> = None;
        let mut terminal: Option<(mpsc::UnboundedSender<StreamEvent>, StreamEvent)> = None;
        let mut deferred: Option<StreamEvent> = None;
        let mut remove_now = false;
        {
            let mut streams = lock_streams(&self.streams);
            let Some(entry) = streams.get_mut(&stream_id) else {
                // 已关闭/未知流的迟到 RESPONSE：忽略（protocol §7.5），不关闭连接。
                return Ok(());
            };
            if entry.wire_terminal || entry.stage == StreamStage::Done {
                return Ok(());
            }
            match entry.stage {
                StreamStage::AwaitingFirst => {
                    let first = ResponseFirst::decode(&payload).map_err(|err| err.to_string())?;
                    if end {
                        entry.wire_terminal = true;
                        entry.stage = StreamStage::Done;
                        let event = StreamEvent::ResponseFirst { first, end: true };
                        if entry.ctx.is_some() && !entry.target_done {
                            deferred = Some(event);
                        } else {
                            terminal = Some((entry.tx.clone(), event));
                            remove_now = true;
                        }
                    } else {
                        entry.stage = StreamStage::BufferingNormal;
                        send_now = Some(StreamEvent::ResponseFirst { first, end: false });
                    }
                }
                StreamStage::BufferingNormal => {
                    // 同流第 2+ 个 RESPONSE：交付前必须校验纯体块 1..=65536 字节。
                    httpx_proto::validate_response_body_chunk(&payload)
                        .map_err(|err| err.to_string())?;
                    if end {
                        entry.wire_terminal = true;
                        entry.stage = StreamStage::Done;
                        let event = StreamEvent::ResponseChunk {
                            data: payload,
                            end: true,
                        };
                        if entry.ctx.is_some() && !entry.target_done {
                            deferred = Some(event);
                        } else {
                            terminal = Some((entry.tx.clone(), event));
                            remove_now = true;
                        }
                    } else {
                        send_now = Some(StreamEvent::ResponseChunk {
                            data: payload,
                            end: false,
                        });
                    }
                }
                StreamStage::Streaming => {
                    return Err("RESPONSE frame received while an SSE stream is active".to_owned());
                }
                StreamStage::Done => return Ok(()),
            }
            if let Some(event) = deferred {
                entry.pending_terminal = Some(event);
            }
            if let Some(event) = send_now {
                let _ = entry.tx.send(event);
            }
            if remove_now {
                streams.remove(&stream_id);
            }
        }
        if let Some((tx, event)) = terminal {
            deliver_terminal(&tx, event);
        }
        // 所有到达此处的 RESPONSE 帧（首帧/后续帧、含末帧）都已在通过校验后入队；立即把整帧
        // payload 长度的信用累计到 pending_credits，由 writer 可写时合并为 WINDOW_UPDATE 补发。
        // 此调用纯内存 + Notify，不 await writer 队列（t63/F-02）。
        let increment = u32::try_from(payload_len)
            .map_err(|_| "WINDOW_UPDATE increment overflow".to_owned())?;
        self.queue_window_credit(stream_id, increment);
        Ok(())
    }

    fn handle_sse_head(&self, stream_id: u32, payload: &[u8]) -> Result<(), String> {
        let head = SseHead::decode(payload).map_err(|err| err.to_string())?;
        let mut streams = lock_streams(&self.streams);
        let Some(entry) = streams.get_mut(&stream_id) else {
            return Ok(());
        };
        if entry.wire_terminal || entry.stage == StreamStage::Done {
            return Ok(());
        }
        if entry.stage != StreamStage::AwaitingFirst {
            return Err("SSE_HEAD after response frames already started".to_owned());
        }
        let event = StreamEvent::SseHead {
            head,
            queue: Arc::clone(&entry.sse_queue),
        };
        let _ = entry.tx.send(event);
        entry.stage = StreamStage::Streaming;
        Ok(())
    }

    fn handle_sse_chunk(&self, stream_id: u32, payload: Bytes) -> Result<(), String> {
        let len = payload.len();
        let mut streams = lock_streams(&self.streams);
        let Some(entry) = streams.get_mut(&stream_id) else {
            return Ok(());
        };
        if entry.wire_terminal || entry.stage == StreamStage::Done {
            return Ok(());
        }
        if entry.stage != StreamStage::Streaming {
            return Err("SSE_CHUNK before SSE_HEAD".to_owned());
        }
        let next = entry.outstanding_bytes.saturating_add(len);
        if next > self.initial_window {
            return Err("SSE flow-control window exceeded".to_owned());
        }
        // 载荷写入连续字节缓冲 + 事件长度 RLE；不逐帧分配 StreamEvent/Bytes 对象。
        entry
            .sse_queue
            .push(&payload)
            .map_err(|()| "SSE pending event metadata limit exceeded".to_owned())?;
        entry.outstanding_bytes = next;
        Ok(())
    }

    fn handle_sse_end(&self, stream_id: u32) -> Result<(), String> {
        let mut streams = lock_streams(&self.streams);
        let mut terminal: Option<(mpsc::UnboundedSender<StreamEvent>, StreamEvent)> = None;

        let mut remove = false;
        let Some(entry) = streams.get_mut(&stream_id) else {
            return Ok(());
        };
        if entry.wire_terminal || entry.stage == StreamStage::Done {
            return Ok(());
        }
        if entry.stage != StreamStage::Streaming {
            return Err("SSE_END before SSE_HEAD".to_owned());
        }
        entry.stage = StreamStage::Done;
        entry.wire_terminal = true;
        if entry.ctx.is_some() && !entry.target_done {
            entry.pending_terminal = Some(StreamEvent::SseEnd);
        } else {
            terminal = Some((entry.tx.clone(), StreamEvent::SseEnd));
            if entry.ctx.is_none() || entry.target_done {
                remove = true;
            }
        }

        if remove {
            streams.remove(&stream_id);
        }
        drop(streams);
        if let Some((tx, event)) = terminal {
            deliver_terminal(&tx, event);
        }
        Ok(())
    }

    fn handle_abort(&self, stream_id: u32, payload: &[u8]) -> Result<(), String> {
        let abort = AbortMsg::decode(payload).map_err(|err| err.to_string())?;
        let mut streams = lock_streams(&self.streams);
        let mut terminal: Option<(mpsc::UnboundedSender<StreamEvent>, StreamEvent)> = None;

        let mut remove = false;
        let Some(entry) = streams.get_mut(&stream_id) else {
            // 未知/已关闭流的迟到 ABORT：忽略（protocol §7.5）。
            return Ok(());
        };
        if entry.wire_terminal {
            return Ok(());
        }
        entry.stage = StreamStage::Done;
        entry.wire_terminal = true;
        let event = StreamEvent::Abort { code: abort.code };
        if entry.ctx.is_some() && !entry.target_done {
            entry.pending_terminal = Some(event);
        } else {
            terminal = Some((entry.tx.clone(), event));
            if entry.ctx.is_none() || entry.target_done {
                remove = true;
            }
        }

        if remove {
            streams.remove(&stream_id);
        }
        drop(streams);
        if let Some((tx, event)) = terminal {
            deliver_terminal(&tx, event);
        }
        Ok(())
    }

    fn handle_target_result(&self, stream_id: u32, payload: &[u8]) -> Result<(), String> {
        let result = TargetResultMsg::decode(payload).map_err(|err| err.to_string())?;
        let mut record: Option<(RequestCtx, MetricsTargetOutcome)> = None;
        let mut terminal: Option<(mpsc::UnboundedSender<StreamEvent>, StreamEvent)> = None;
        {
            let mut streams = lock_streams(&self.streams);
            let mut remove = false;
            if let Some(entry) = streams.get_mut(&stream_id) {
                if entry.ctx.is_some() {
                    if entry.dispatched {
                        if !entry.target_done {
                            entry.target_done = true;
                            if let Some(ctx) = entry.ctx.clone() {
                                record = Some((ctx, target_outcome_from(result)));
                            }
                            if let Some(event) = entry.pending_terminal.take() {
                                terminal = Some((entry.tx.clone(), event));
                            }
                        }
                    } else if entry.pending_target_result.is_none() {
                        // TARGET_RESULT 比 writer 的写出回调更早到达：暂存，待 on_request_written
                        // 先调用 target_dispatched 后再记录 outcome（保证 inFlight 先增后减）。
                        entry.pending_target_result = Some(result);
                    }
                    if entry.wire_terminal && entry.target_done {
                        remove = true;
                    }
                }
            }
            if remove {
                streams.remove(&stream_id);
            }
        }
        if let Some((ctx, outcome)) = record {
            self.metrics.target_outcome_ctx(&ctx, &outcome);
        }
        if let Some((tx, event)) = terminal {
            deliver_terminal(&tx, event);
        }
        Ok(())
    }
}

/// 帧写出命令（带可选 ack：仅 `REQUEST` 需要确认已 flush 后才计 target_dispatched）。
struct WriterCmd {
    frame: Frame,
    ack: Option<oneshot::Sender<()>>,
}

/// 每流 SSE 待消费载荷 + 帧长度 RLE 元数据（模块文档“每流接收分两类”）。
///
/// 载荷按到达顺序写入连续 `BytesMut`；消费时用 `split_to(len).freeze()` 零拷贝切出原始帧，
/// 因此交付给 `TunnelChunkStream` 的仍是**一个 `SSE_CHUNK` 帧 = 一个 chunk = 一个 sse event**。
/// 元数据以 RLE 段（`len,count`）压缩：连续相同长度的帧（如 1 字节×1 MiB）合并为单段 O(1) 内存；
/// 段数硬上限 `MAX_PENDING_SSE_RUNS` 给出与载荷字节数并列的第二条内存上界。
#[derive(Debug)]
struct SseQueue {
    inner: Mutex<SseQueueState>,
}

#[derive(Debug)]
struct SseQueueState {
    bytes: BytesMut,
    runs: VecDeque<SseRun>,
    waker: Option<Waker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SseRun {
    len: u32,
    count: u32,
}

impl SseQueue {
    fn new() -> Self {
        Self {
            inner: Mutex::new(SseQueueState {
                bytes: BytesMut::new(),
                runs: VecDeque::new(),
                waker: None,
            }),
        }
    }

    /// 追加一个已通过窗口校验的 `SSE_CHUNK` 载荷；段数超过硬上限返回 `Err(())`（协议错误）。
    fn push(&self, payload: &[u8]) -> Result<(), ()> {
        let len = u32::try_from(payload.len()).map_err(|_| ())?;
        if len == 0 {
            return Err(());
        }
        let waker = {
            let mut state = lock_mutex(&self.inner);
            let merge_with_last = state
                .runs
                .back()
                .is_some_and(|last| last.len == len && last.count < u32::MAX);
            if merge_with_last {
                if let Some(last) = state.runs.back_mut() {
                    last.count += 1;
                }
            } else {
                if state.runs.len() >= MAX_PENDING_SSE_RUNS {
                    return Err(());
                }
                state.runs.push_back(SseRun { len, count: 1 });
            }
            state.bytes.extend_from_slice(payload);
            state.waker.take()
        };
        if let Some(waker) = waker {
            waker.wake();
        }
        Ok(())
    }

    /// 取出最前面的原始 `SSE_CHUNK` 帧（如果有），不注册唤醒器。
    fn pop(&self) -> Option<Bytes> {
        let mut state = lock_mutex(&self.inner);
        pop_sse_frame(&mut state)
    }

    /// 若队列非空则取出队首帧；否则在队列锁内登记 `waker` 后返回 `None`，避免与 `push` 丢唤醒。
    fn pop_or_register(&self, waker: &Waker) -> Option<Bytes> {
        let mut state = lock_mutex(&self.inner);
        if let Some(chunk) = pop_sse_frame(&mut state) {
            return Some(chunk);
        }
        state.waker = Some(waker.clone());
        None
    }
}

fn pop_sse_frame(state: &mut SseQueueState) -> Option<Bytes> {
    let run = state.runs.front_mut()?;
    let len = run.len as usize;
    if run.count <= 1 {
        state.runs.pop_front();
    } else {
        run.count -= 1;
    }
    Some(state.bytes.split_to(len).freeze())
}

/// 每流事件（由 reader 投递、`request_inner` 或 `TunnelChunkStream` 消费）。
#[derive(Debug)]
enum StreamEvent {
    ResponseFirst { first: ResponseFirst, end: bool },
    ResponseChunk { data: Bytes, end: bool },
    SseHead { head: SseHead, queue: Arc<SseQueue> },
    SseEnd,
    Abort { code: AbortCode },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StreamStage {
    AwaitingFirst,
    BufferingNormal,
    Streaming,
    Done,
}

struct StreamEntry {
    tx: mpsc::UnboundedSender<StreamEvent>,
    /// 仅当 `request_with_ctx` 传入 tracked ctx 时为 `Some`；`request()`/untracked 为 `None`。
    ctx: Option<RequestCtx>,
    body_len: u64,
    stage: StreamStage,
    pending_terminal: Option<StreamEvent>,
    wire_terminal: bool,
    /// `REQUEST` 已成功进入 writer 队列（`writer_tx.send(Ok)`）；区分“仅等待入队”的取消泄漏。
    queued: bool,
    dispatched: bool,
    pending_target_result: Option<TargetResultMsg>,
    target_done: bool,
    outstanding_bytes: usize,
    /// `SSE_CHUNK` 的连续载荷 + RLE 帧长度元数据（受 1 MiB 窗口 + 段数硬上限双约束）。
    sse_queue: Arc<SseQueue>,
}

/// `request_inner` 的 Drop 守卫：future 在收到首帧前被取消（下游断开）时发送
/// `ABORT(DOWNSTREAM_CLOSED)` 并清理该流；正常返回前调用 `disarm()`。
struct RequestGuard {
    inner: Arc<SessionInner>,
    stream_id: u32,
    armed: bool,
}

impl RequestGuard {
    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        if self.armed {
            self.inner.abort_downstream(self.stream_id);
        }
    }
}

/// `SSE` 流取消句柄（`Clone`）：`abort()` 幂等发送 `ABORT(DOWNSTREAM_CLOSED)` 并让流终止。
#[derive(Clone)]
pub struct TunnelChunkAbortHandle {
    inner: Arc<SessionInner>,
    stream_id: u32,
    flags: Arc<StreamFlags>,
}

struct StreamFlags {
    cancelled: AtomicBool,
    completed: AtomicBool,
}

impl TunnelChunkAbortHandle {
    fn new(inner: Arc<SessionInner>, stream_id: u32) -> Self {
        Self {
            inner,
            stream_id,
            flags: Arc::new(StreamFlags {
                cancelled: AtomicBool::new(false),
                completed: AtomicBool::new(false),
            }),
        }
    }

    /// 下游断开/取消（幂等）：通知客户端停止该流的目标请求并清理服务端流状态。
    /// 已正常完成（已消费 `SSE_END`）或已被客户端中止时不做任何事。
    pub fn abort(&self) {
        if self.flags.completed.load(Ordering::Acquire)
            || self.flags.cancelled.swap(true, Ordering::AcqRel)
        {
            return;
        }
        self.inner.abort_downstream(self.stream_id);
    }

    fn credit(&self, length: usize) {
        if length == 0 || length > u32::MAX as usize {
            return;
        }
        self.inner.credit_stream(self.stream_id, length as u32);
    }
}

/// SSE 响应块流：`Stream<Item = Result<Bytes, TunnelStreamError>> + Send + Unpin + 'static`。
///
/// 每次 `poll_next` 从 `SseQueue` 取出一个**原始 `SSE_CHUNK` 帧**的字节切片（合并存储但按帧边界
/// 零拷贝切分，因此 sse event 计数仍为每帧一次），并立即向客户端归还该帧等长的信用
/// （`WINDOW_UPDATE`，由 writer 非阻塞补发队列发出），从而把下游消费速度传导回客户端发送窗口。
/// `SSE_END`（仅在队列中此前到达的所有帧都交付完之后）正常返回 `None`；客户端 `ABORT` 产出一次
/// `Err(TunnelStreamError::Aborted(code))` 后结束；连接在结束前关闭产出 `Err(ClientGone)`。
/// `Drop`（未正常结束）或显式 [`TunnelChunkStream::abort`] 会发送 `ABORT(DOWNSTREAM_CLOSED)`（幂等）。
pub struct TunnelChunkStream {
    rx: mpsc::UnboundedReceiver<StreamEvent>,
    handle: TunnelChunkAbortHandle,
    queue: Arc<SseQueue>,
    done: bool,
}

impl TunnelChunkStream {
    /// 显式取消（幂等）；通常由代理的 Drop 守卫在流被丢弃时调用。也可通过
    /// [`TunnelChunkStream::abort_handle`] 预先取得句柄交给守卫（流本体可移入 `Body::from_stream`）。
    pub fn abort(&self) {
        self.handle.abort();
    }

    /// 取得可克隆的取消句柄（不拥有流），供代理在下游断开/Drop 守卫中调用 `abort()`。
    pub fn abort_handle(&self) -> TunnelChunkAbortHandle {
        self.handle.clone()
    }
}

impl Stream for TunnelChunkStream {
    type Item = Result<Bytes, TunnelStreamError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.done {
            return Poll::Ready(None);
        }
        // SSE_CHUNK 一律先于终态事件交付（reader 按序写入队列/终态通道）；队列为空时先登记唤醒器
        // 再轮询终态通道，避免“检查为空→push→注册”窗口丢唤醒。
        if let Some(data) = this.queue.pop() {
            this.handle.credit(data.len());
            return Poll::Ready(Some(Ok(data)));
        }
        if let Some(data) = this.queue.pop_or_register(cx.waker()) {
            this.handle.credit(data.len());
            return Poll::Ready(Some(Ok(data)));
        }
        match this.rx.poll_recv(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(StreamEvent::SseEnd)) => {
                this.done = true;
                this.handle.flags.completed.store(true, Ordering::Release);
                Poll::Ready(None)
            }
            Poll::Ready(Some(StreamEvent::Abort { code, .. })) => {
                this.done = true;
                this.handle.flags.completed.store(true, Ordering::Release);
                Poll::Ready(Some(Err(TunnelStreamError::Aborted(code))))
            }
            Poll::Ready(Some(_other)) => {
                this.done = true;
                this.handle.flags.completed.store(true, Ordering::Release);
                Poll::Ready(Some(Err(TunnelStreamError::Protocol(
                    "unexpected stream event on SSE stream".to_owned(),
                ))))
            }
            Poll::Ready(None) => {
                this.done = true;
                if this.handle.flags.cancelled.load(Ordering::Acquire) {
                    Poll::Ready(None)
                } else {
                    Poll::Ready(Some(Err(TunnelStreamError::ClientGone)))
                }
            }
        }
    }
}

impl Drop for TunnelChunkStream {
    fn drop(&mut self) {
        if !self.done {
            self.handle.abort();
        }
    }
}

impl fmt::Debug for TunnelChunkStream {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TunnelChunkStream")
            .field("done", &self.done)
            .finish_non_exhaustive()
    }
}

/// 把终态事件送入每流队列（unbounded 内存通道，受协议窗口/状态机约束，永不阻塞 reader）。
fn deliver_terminal(tx: &mpsc::UnboundedSender<StreamEvent>, event: StreamEvent) {
    let _ = tx.send(event);
}

fn lock_streams(
    mutex: &Mutex<HashMap<u32, StreamEntry>>,
) -> std::sync::MutexGuard<'_, HashMap<u32, StreamEntry>> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 将 `httpx-proto::TargetResultMsg` 映射为指标口径的 `TargetOutcome`（protocol §6.6）。
fn target_outcome_from(result: TargetResultMsg) -> MetricsTargetOutcome {
    let status = result.status;
    let duration_ms = result.duration_ms;
    match result.outcome {
        ProtoTargetOutcome::Completed => {
            MetricsTargetOutcome::completed(status, result.response_bytes, duration_ms)
        }
        ProtoTargetOutcome::SseCompleted => MetricsTargetOutcome::sse_completed(
            status,
            result.response_bytes,
            u64::from(result.sse_events),
            result.sse_bytes,
            duration_ms,
        ),
        ProtoTargetOutcome::FailedBeforeHeaders => {
            MetricsTargetOutcome::failed(status, duration_ms)
        }
        ProtoTargetOutcome::AbortedAfterHeaders => MetricsTargetOutcome::aborted(
            status,
            result.response_bytes,
            u64::from(result.sse_events),
            result.sse_bytes,
            duration_ms,
        ),
        ProtoTargetOutcome::CancelledByDownstream => {
            MetricsTargetOutcome::cancelled(status, duration_ms)
        }
    }
}

/// 协议帧类型 → 指标 `FrameKind`（仅认证后 9 种业务/控制帧；预认证帧不计入隧道 by-type）。
fn metrics_frame_kind(typ: FrameType) -> Option<FrameKind> {
    match typ {
        FrameType::Request => Some(FrameKind::Request),
        FrameType::Response => Some(FrameKind::Response),
        FrameType::SseHead => Some(FrameKind::SseHead),
        FrameType::SseChunk => Some(FrameKind::SseChunk),
        FrameType::SseEnd => Some(FrameKind::SseEnd),
        FrameType::Heartbeat => Some(FrameKind::Heartbeat),
        FrameType::Abort => Some(FrameKind::Abort),
        FrameType::TargetResult => Some(FrameKind::TargetResult),
        FrameType::WindowUpdate => Some(FrameKind::WindowUpdate),
        FrameType::ClientHello | FrameType::ServerAuthOk | FrameType::ServerReject => None,
    }
}

/// `http::HeaderMap` → 线缆 `HeaderField` 列表（每组同名值保序；名称/值按原始字节）。
fn header_map_to_fields(headers: &HeaderMap) -> Result<Vec<HeaderField>, ()> {
    let mut fields = Vec::new();
    for name in headers.keys() {
        let values: Vec<Bytes> = headers
            .get_all(name)
            .iter()
            .map(|value| Bytes::copy_from_slice(value.as_bytes()))
            .collect();
        fields.push(HeaderField::new(
            Bytes::copy_from_slice(name.as_str().as_bytes()),
            values,
        ));
    }
    Ok(fields)
}

/// 线缆 `HeaderField` 列表 → `http::HeaderMap`（非法名称/值返回 `Err(())`）。
fn fields_to_header_map(fields: &[HeaderField]) -> Result<HeaderMap, ()> {
    let mut headers = HeaderMap::new();
    for field in fields {
        let name = HeaderName::from_bytes(&field.name).map_err(|_| ())?;
        for value in &field.values {
            let value = HeaderValue::from_bytes(value).map_err(|_| ())?;
            headers.append(name.clone(), value);
        }
    }
    Ok(headers)
}

/// 常量时间令牌比较（长度不同立即返回 false；长度本身在线缆上可见，不属秘密）。
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn build_auth_ok(runtime: &TunnelRuntimeConfig) -> Result<ServerAuthOk, String> {
    let scheme = match runtime.target.scheme {
        TypesTargetScheme::Http => httpx_proto::TargetScheme::Http,
        TypesTargetScheme::Https => httpx_proto::TargetScheme::Https,
    };
    let max_body = u32::try_from(runtime.max_request_body_bytes)
        .map_err(|_| "maxRequestBodyBytes exceeds u32".to_owned())?;
    let ok = ServerAuthOk {
        conn_id: NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed),
        target_scheme: scheme,
        target_host: runtime.target.host.clone(),
        target_port: runtime.target.port,
        compression_level: runtime.compression_level,
        heartbeat_interval_seconds: u32::from(runtime.heartbeat_interval_seconds),
        max_request_body_bytes: max_body,
        target_connect_timeout_ms: runtime.target_connect_timeout_ms,
        target_response_header_timeout_ms: runtime.target_response_header_timeout_ms,
        target_tls_insecure: runtime.target_tls_insecure,
        initial_stream_window_bytes: INITIAL_WINDOW,
        max_chunk_bytes: MAX_CHUNK as u32,
    };
    ok.encode().map_err(|err| err.to_string())?;
    Ok(ok)
}

async fn send_reject<S: AsyncWrite + Unpin>(
    stream: &mut S,
    codec: &FrameCodec,
    code: RejectCode,
    message: &str,
) -> Result<(), ()> {
    let payload = ServerReject {
        code,
        message: message.to_owned(),
    }
    .encode()
    .map_err(|_| ())?;
    let frame = Frame::new(FrameType::ServerReject, 0, 0, payload);
    write_plain_frame(stream, codec, &frame)
        .await
        .map_err(|_| ())
}

/// 统计 zstd 压缩后实际写往 TLS 的字节（`tunnel.bytesOut`）。
struct CountingWriter<W> {
    inner: W,
    metrics: Arc<Metrics>,
    instance_id: Uuid,
}

impl<W: AsyncWrite + Unpin> AsyncWrite for CountingWriter<W> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        match Pin::new(&mut this.inner).poll_write(cx, buf) {
            Poll::Ready(Ok(n)) => {
                if n > 0 {
                    this.metrics.tunnel_wire_out(this.instance_id, n as u64);
                }
                Poll::Ready(Ok(n))
            }
            other => other,
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

/// 统计从 TLS 实际读入的压缩字节（`tunnel.bytesIn`）。
struct CountingReader<R> {
    inner: R,
    metrics: Arc<Metrics>,
    instance_id: Uuid,
}

impl<R: AsyncRead + Unpin> AsyncRead for CountingReader<R> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let before = buf.filled().len();
        match Pin::new(&mut this.inner).poll_read(cx, buf) {
            Poll::Ready(Ok(())) => {
                let n = buf.filled().len().saturating_sub(before);
                if n > 0 {
                    this.metrics.tunnel_wire_in(this.instance_id, n as u64);
                }
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}

/// 把 reader/消费者累计的窗口信用合并为每流一条 `WINDOW_UPDATE` 直接写出（不经过写出队列）。
///
/// 只有 writer 任务调用；返回 `false` 表示已写出失败并 `mark_closed`（`tunnel.send` 仅记一次）
/// 或取消令牌已触发，writer 循环应静默退出。
async fn flush_pending_credits<S: AsyncWrite + Unpin>(
    writer: &mut ZstdWriter<CountingWriter<WriteHalf<S>>>,
    inner: &Arc<SessionInner>,
    codec: &FrameCodec,
) -> bool {
    if inner.cancel.is_cancelled() {
        return false;
    }
    // 每次只取一个快照（每流一条合并后的 WINDOW_UPDATE）：写期间新到的信用由 writer 循环下一轮
    // （或 credit_notify 唤醒）继续补发，避免持续入站 RESPONSE 时 flush 循环饿死 REQUEST/Heartbeat。
    let batch: Vec<(u32, u32)> = {
        let mut pending = lock_mutex(&inner.pending_credits);
        if pending.is_empty() {
            return true;
        }
        pending.drain().collect()
    };
    for (stream_id, amount) in batch {
        if amount == 0 {
            continue;
        }
        let Ok(payload) = WindowUpdate::new(amount).and_then(|update| update.encode()) else {
            continue;
        };
        let frame = Frame::new(FrameType::WindowUpdate, 0, stream_id, payload);
        let bytes = match codec.encode_frame(&frame) {
            Ok(bytes) => bytes,
            Err(err) => {
                debug!(error = %err, "tunnel outbound WINDOW_UPDATE encode error");
                inner.metrics.error(Some(inner.instance_id), "tunnel.send");
                inner.mark_closed("outbound encode error");
                return false;
            }
        };
        if let Err(err) = writer.write_frame(&bytes).await {
            debug!(error = %err, "tunnel zstd/wire write error while flushing credit");
            inner.metrics.error(Some(inner.instance_id), "tunnel.send");
            inner.mark_closed("write error");
            return false;
        }
        inner.touch_tx();
        inner.metrics.tunnel_frame_out(
            inner.instance_id,
            FrameKind::WindowUpdate,
            frame.payload.len() as u64,
        );
        if inner.cancel.is_cancelled() {
            return false;
        }
    }
    true
}

/// 写入任务：从有界队列取帧（REQUEST/Heartbeat/ABORT）→ 帧编码 → zstd 写+flush；并在可写时
/// 优先补发 `pending_credits` 中累计的 WINDOW_UPDATE（不占队列，容量由 pending 累计实现）。
async fn writer_loop<S: AsyncWrite + Unpin>(
    mut writer: ZstdWriter<CountingWriter<WriteHalf<S>>>,
    inner: Arc<SessionInner>,
    codec: FrameCodec,
    mut rx: mpsc::Receiver<WriterCmd>,
) {
    loop {
        if !flush_pending_credits(&mut writer, &inner, &codec).await {
            return;
        }
        tokio::select! {
            biased;
            _ = inner.cancel.cancelled() => break,
            cmd = rx.recv() => match cmd {
                None => break,
                Some(WriterCmd { frame, ack }) => {
                    let typ = frame.typ;
                    let stream_id = frame.stream_id;
                    let payload_len = frame.payload.len() as u64;
                    let bytes = match codec.encode_frame(&frame) {
                        Ok(bytes) => bytes,
                        Err(err) => {
                            debug!(error = %err, "tunnel outbound frame encode error");
                            inner.metrics.error(Some(inner.instance_id), "tunnel.send");
                            drop(ack);
                            inner.mark_closed("outbound encode error");
                            break;
                        }
                    };
                    if let Err(err) = writer.write_frame(&bytes).await {
                        debug!(error = %err, "tunnel zstd/wire write error");
                        inner.metrics.error(Some(inner.instance_id), "tunnel.send");
                        drop(ack);
                        inner.mark_closed("write error");
                        break;
                    }
                    inner.touch_tx();
                    if let Some(kind) = metrics_frame_kind(typ) {
                        inner.metrics.tunnel_frame_out(inner.instance_id, kind, payload_len);
                    }
                    if typ == FrameType::Request {
                        inner.on_request_written(stream_id);
                        if let Some(ack) = ack {
                            let _ = ack.send(());
                        }
                    }
                }
            },
            _ = inner.credit_notify.notified() => {
                if !flush_pending_credits(&mut writer, &inner, &codec).await {
                    return;
                }
            }
        }
    }
}

/// 读取任务：zstd 增量解码 → `FrameCodec::decode_from` 切帧 → 逐帧分发；协议违规关闭整条连接。
async fn reader_loop<S: AsyncRead + Unpin>(
    mut reader: ZstdReader<CountingReader<ReadHalf<S>>>,
    inner: Arc<SessionInner>,
    codec: FrameCodec,
) {
    let mut buffer = BytesMut::with_capacity(32 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    loop {
        loop {
            // writer 已关闭/取消（mark_closed）或实例取消：静默退出，不记 tunnel.receive。
            if inner.cancel.is_cancelled() {
                return;
            }
            match codec.decode_from(&mut buffer) {
                Ok(Some(frame)) => {
                    inner.touch();
                    if let Some(kind) = metrics_frame_kind(frame.typ) {
                        inner.metrics.tunnel_frame_in(
                            inner.instance_id,
                            kind,
                            frame.payload.len() as u64,
                        );
                    }
                    if let Err(reason) = inner.handle_inbound(frame) {
                        debug!(reason = %reason, "tunnel inbound protocol violation");
                        inner
                            .metrics
                            .error(Some(inner.instance_id), "tunnel.receive");
                        inner.mark_closed("protocol error");
                        return;
                    }
                    if inner.cancel.is_cancelled() {
                        return;
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    debug!(error = %err, "tunnel inbound frame decode error");
                    inner
                        .metrics
                        .error(Some(inner.instance_id), "tunnel.receive");
                    inner.mark_closed("protocol error");
                    return;
                }
            }
        }
        let read_result = tokio::select! {
            _ = inner.cancel.cancelled() => return,
            result = reader.read(&mut chunk) => result,
        };
        match read_result {
            Ok(0) => {
                if inner.cancel.is_cancelled() {
                    return;
                }
                inner
                    .metrics
                    .error(Some(inner.instance_id), "tunnel.connection");
                inner.mark_closed("client disconnected");
                return;
            }
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(err) => {
                if inner.cancel.is_cancelled() {
                    return;
                }
                debug!(error = %err, "tunnel inbound read error");
                inner
                    .metrics
                    .error(Some(inner.instance_id), "tunnel.connection");
                inner.mark_closed("read error");
                return;
            }
        }
    }
}

/// 心跳任务：空闲时按 `[0.5,1.5]×interval` 随机周期发送 `HEARTBEAT`，并在
/// `3×interval + 宽限` 无任何合法入站帧时判定对端死亡。
async fn heartbeat_loop(inner: Arc<SessionInner>, interval_secs: u64) {
    let base = Duration::from_secs(interval_secs.max(1));
    let check_period = (base / 10).clamp(Duration::from_millis(50), Duration::from_millis(500));
    let mut gap = random_heartbeat_gap(base);
    let mut next_heartbeat = tokio::time::Instant::now() + gap;
    let death_timeout = heartbeat_death_timeout(base);
    loop {
        tokio::select! {
            _ = inner.cancel.cancelled() => return,
            _ = tokio::time::sleep(check_period) => {}
        }
        let now = tokio::time::Instant::now();
        if now >= next_heartbeat {
            // 空闲才发：最近一个间隔内本端已写过任意帧（含 WINDOW_UPDATE/数据/控制/心跳）则跳过。
            if heartbeat_is_due(inner.last_tx_elapsed(), gap) {
                let frame = Frame::new(FrameType::Heartbeat, 0, 0, Heartbeat.encode());
                if inner
                    .writer_tx
                    .send(WriterCmd { frame, ack: None })
                    .await
                    .is_err()
                {
                    return;
                }
            }
            gap = random_heartbeat_gap(base);
            next_heartbeat = now + gap;
        }
        if inner.last_rx_elapsed() > death_timeout {
            debug!("tunnel peer heartbeat timeout");
            inner
                .metrics
                .error(Some(inner.instance_id), "tunnel.heartbeat");
            inner.mark_closed("heartbeat timeout");
            return;
        }
    }
}

/// 接受一条已完成 TLS 握手的隧道连接并完成 HPX3 预认证；成功后启动会话任务。
///
/// # 参数
/// - `stream`：已完成 TLS 1.2/1.3 握手的双向流（`TlsStream<TcpStream>`、`tokio::io::duplex` 等）。
/// - `cfg`：实例运行时的 [`TunnelAcceptConfig`]（握手开始时快照一次 `settings`）。
/// - `peer`：TCP 对端地址（监听层在 TLS 握手前记录）；其 IP 成为 [`TunnelSession::remote_ip`]。
/// - `cancel`：实例级取消令牌；触发后已建立的会话被关闭（幂等）。
///
/// # 行为
/// - 10s 内必须读到完整 `CLIENT_HELLO`（超时直接关闭、不发送 `SERVER_REJECT`）。
/// - 预认证帧畸形/超限 → 尽力发送 `SERVER_REJECT(PROTOCOL_ERROR)`；magic/version/authMethod/
///   字段非法/首帧非 `CLIENT_HELLO` → `SERVER_REJECT(BAD_VERSION)`；令牌长度非法或不匹配 →
///   `SERVER_REJECT(AUTH_FAILED)`。错误消息为固定通用文本，不含令牌。
/// - 成功后发送 `SERVER_AUTH_OK` 并 flush，随后双向启用 zstd（level 来自运行时快照）。
/// - 返回的 [`TunnelSession`] 可 `Clone` 共享；`tunnel_opened` 在认证成功时调用一次，
///   连接结束时 `tunnel_closed` 恰好一次。
pub async fn accept_tunnel<S>(
    mut stream: S,
    cfg: TunnelAcceptConfig,
    peer: SocketAddr,
    cancel: CancellationToken,
) -> Result<TunnelSession, TunnelReject>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let pre_codec = FrameCodec::pre_auth();
    let runtime = cfg.settings.load_full();

    let first = tokio::select! {
        _ = cancel.cancelled() => return Err(TunnelReject::Cancelled),
        result = tokio::time::timeout(PREAUTH_TIMEOUT, read_plain_frame(&mut stream, &pre_codec)) => {
            match result {
                Err(_elapsed) => return Err(TunnelReject::PreAuthTimeout),
                Ok(Err(PlainReadError::Io(err))) => return Err(TunnelReject::Io(err)),
                Ok(Err(PlainReadError::Protocol(err))) => {
                    let _ = send_reject(&mut stream, &pre_codec, RejectCode::ProtocolError, "malformed pre-authentication frame").await;
                    return Err(TunnelReject::Protocol(err.to_string()));
                }
                Ok(Ok(frame)) => frame,
            }
        }
    };
    if first.typ != FrameType::ClientHello {
        let _ = send_reject(
            &mut stream,
            &pre_codec,
            RejectCode::BadVersion,
            "first frame must be CLIENT_HELLO",
        )
        .await;
        return Err(TunnelReject::BadHello(
            "first frame is not CLIENT_HELLO".to_owned(),
        ));
    }
    let hello = match ClientHello::decode(&first.payload) {
        Ok(hello) => hello,
        Err(err) => {
            let use_auth_failed = matches!(&err, ProtoError::InvalidField { field: "token", .. });
            let use_bad_version = matches!(
                &err,
                ProtoError::InvalidMagic { .. }
                    | ProtoError::UnsupportedVersion { .. }
                    | ProtoError::UnsupportedAuthMethod { .. }
                    | ProtoError::InvalidField { .. }
                    | ProtoError::InvalidUtf8 { .. }
                    | ProtoError::TooLarge { .. }
            );
            let (code, message, reject) = if use_auth_failed {
                (
                    RejectCode::AuthFailed,
                    "token missing, wrong length, or rejected",
                    TunnelReject::AuthFailed,
                )
            } else if use_bad_version {
                (
                    RejectCode::BadVersion,
                    "invalid CLIENT_HELLO field",
                    TunnelReject::BadHello(err.to_string()),
                )
            } else {
                (
                    RejectCode::ProtocolError,
                    "malformed CLIENT_HELLO",
                    TunnelReject::Protocol(err.to_string()),
                )
            };
            let _ = send_reject(&mut stream, &pre_codec, code, message).await;
            return Err(reject);
        }
    };
    if !constant_time_eq(hello.token.as_bytes(), runtime.tunnel_token.as_bytes()) {
        let _ = send_reject(
            &mut stream,
            &pre_codec,
            RejectCode::AuthFailed,
            "token rejected",
        )
        .await;
        return Err(TunnelReject::AuthFailed);
    }
    let auth_ok = match build_auth_ok(&runtime) {
        Ok(ok) => ok,
        Err(reason) => {
            let _ = send_reject(
                &mut stream,
                &pre_codec,
                RejectCode::Internal,
                "instance configuration is not usable for tunnel negotiation",
            )
            .await;
            return Err(TunnelReject::Unavailable(reason));
        }
    };
    let auth_payload = match auth_ok.encode() {
        Ok(payload) => payload,
        Err(err) => {
            let _ = send_reject(
                &mut stream,
                &pre_codec,
                RejectCode::Internal,
                "instance configuration is not usable for tunnel negotiation",
            )
            .await;
            return Err(TunnelReject::Unavailable(err.to_string()));
        }
    };
    let auth_frame = Frame::new(FrameType::ServerAuthOk, 0, 0, auth_payload);
    match write_plain_frame(&mut stream, &pre_codec, &auth_frame).await {
        Ok(()) => {}
        Err(PlainWriteError::Io(err)) => return Err(TunnelReject::Io(err)),
        Err(PlainWriteError::Protocol(err)) => {
            return Err(TunnelReject::Unavailable(err.to_string()));
        }
    }

    // 认证成功：后续所有 TLS 应用数据都属于 zstd 流。
    let instance_id = runtime.instance_id;
    let metrics = Arc::clone(&cfg.metrics);
    let max_request_body_bytes = auth_ok.max_request_body_bytes;
    let level = i32::from(auth_ok.compression_level);
    let initial_window = auth_ok.initial_stream_window_bytes as usize;
    let heartbeat_secs = u64::from(auth_ok.heartbeat_interval_seconds);
    let codec = match FrameCodec::post_auth(max_request_body_bytes) {
        Ok(codec) => codec,
        Err(err) => {
            metrics.error(Some(instance_id), "tunnel.client");
            return Err(TunnelReject::Unavailable(err.to_string()));
        }
    };

    let (reader_half, writer_half) = tokio::io::split(stream);
    let counting_reader = CountingReader {
        inner: reader_half,
        metrics: Arc::clone(&metrics),
        instance_id,
    };
    let counting_writer = CountingWriter {
        inner: writer_half,
        metrics: Arc::clone(&metrics),
        instance_id,
    };
    let zstd_reader = ZstdReader::new(counting_reader);
    let zstd_writer = ZstdWriter::new(counting_writer, level);

    let (writer_tx, writer_rx) = mpsc::channel::<WriterCmd>(WRITER_QUEUE_CAPACITY);
    let (closed_tx, _closed_rx) = watch::channel(false);
    metrics.tunnel_opened(instance_id);

    let inner = Arc::new(SessionInner {
        instance_id,
        remote_ip: peer.ip(),
        client_id: if hello.client_id.is_empty() {
            None
        } else {
            Some(hello.client_id)
        },
        metrics,
        writer_tx,
        cancel: CancellationToken::new(),
        closed_tx,
        closed: AtomicBool::new(false),
        close_reason: Mutex::new(None),
        opened: AtomicBool::new(true),
        streams: Mutex::new(HashMap::new()),
        pending_credits: Mutex::new(HashMap::new()),
        credit_notify: Notify::new(),
        next_stream_id: AtomicU32::new(1),
        max_request_body_bytes,
        initial_window,
        last_rx_millis: Mutex::new(Instant::now()),
        last_tx_millis: Mutex::new(Instant::now()),
        started_at: Instant::now(),
    });

    // 外部取消（实例 stop）watcher：触发时关闭会话；会话自身关闭时 watcher 退出。
    {
        let inner_watch = Arc::clone(&inner);
        let external_cancel = cancel.clone();
        tokio::spawn(async move {
            let mut closed_rx = inner_watch.closed_tx.subscribe();
            tokio::select! {
                _ = external_cancel.cancelled() => inner_watch.mark_closed("instance cancelled"),
                _ = async {
                    while closed_rx.changed().await.is_ok() {
                        if *closed_rx.borrow() {
                            break;
                        }
                    }
                } => {}
            }
        });
    }
    tokio::spawn(writer_loop(
        zstd_writer,
        Arc::clone(&inner),
        codec.clone(),
        writer_rx,
    ));
    tokio::spawn(reader_loop(zstd_reader, Arc::clone(&inner), codec));
    tokio::spawn(heartbeat_loop(Arc::clone(&inner), heartbeat_secs));

    Ok(TunnelSession { inner })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use httpx_metrics::{RequestMeta, SnapshotAux};

    fn test_inner(
        metrics: Arc<Metrics>,
        initial_window: usize,
        writer_capacity: usize,
    ) -> (Arc<SessionInner>, mpsc::Receiver<WriterCmd>) {
        let (writer_tx, writer_rx) = mpsc::channel(writer_capacity);
        let (closed_tx, _closed_rx) = watch::channel(false);
        let inner = Arc::new(SessionInner {
            instance_id: Uuid::new_v4(),
            remote_ip: "127.0.0.1".parse().expect("loopback ip"),
            client_id: None,
            metrics,
            writer_tx,
            cancel: CancellationToken::new(),
            closed_tx,
            closed: AtomicBool::new(false),
            close_reason: Mutex::new(None),
            opened: AtomicBool::new(false),
            streams: Mutex::new(HashMap::new()),
            pending_credits: Mutex::new(HashMap::new()),
            credit_notify: Notify::new(),
            next_stream_id: AtomicU32::new(1),
            max_request_body_bytes: 1024,
            initial_window,
            last_rx_millis: Mutex::new(Instant::now()),
            last_tx_millis: Mutex::new(Instant::now()),
            started_at: Instant::now(),
        });
        (inner, writer_rx)
    }

    fn insert_test_stream(
        inner: &Arc<SessionInner>,
        id: u32,
    ) -> mpsc::UnboundedReceiver<StreamEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut streams = lock_streams(&inner.streams);
        streams.insert(
            id,
            StreamEntry {
                tx,
                ctx: None,
                body_len: 0,
                stage: StreamStage::AwaitingFirst,
                pending_terminal: None,
                wire_terminal: false,
                queued: false,
                dispatched: false,
                pending_target_result: None,
                target_done: false,
                outstanding_bytes: 0,
                sse_queue: Arc::new(SseQueue::new()),
            },
        );
        rx
    }

    #[test]
    fn sse_queue_one_byte_window_is_single_rle_run_and_fifo() {
        let queue = SseQueue::new();
        let total = 1_048_576usize;
        for _ in 0..total {
            queue.push(&[0xAB]).expect("one-byte frame within window");
        }
        {
            let state = lock_mutex(&queue.inner);
            assert_eq!(state.bytes.len(), total);
            assert_eq!(
                state.runs.len(),
                1,
                "1-byte frames coalesce into one RLE run"
            );
            assert_eq!(
                state.runs[0],
                SseRun {
                    len: 1,
                    count: total as u32
                }
            );
            let metadata_bytes = state.runs.len() * std::mem::size_of::<SseRun>();
            assert!(
                metadata_bytes <= 16,
                "million one-byte frames must not become million queued events (metadata={metadata_bytes}B)"
            );
        }
        for _ in 0..total {
            let chunk = queue.pop().expect("frame in order");
            assert_eq!(chunk.len(), 1);
            assert_eq!(chunk[0], 0xAB);
        }
        assert!(queue.pop().is_none());
    }

    #[test]
    fn sse_queue_rle_preserves_mixed_frame_boundaries_and_run_cap_is_hard() {
        let queue = SseQueue::new();
        let lengths = [1usize, 2, 2, 3, 1, 1, 1, 4];
        let mut expected = Vec::new();
        let mut pushed = 0usize;
        for &len in lengths.iter().cycle() {
            let byte = (pushed % 251) as u8;
            let payload = vec![byte; len];
            if queue.push(&payload).is_err() {
                break;
            }
            expected.push((byte, len));
            pushed += 1;
        }
        assert!(
            pushed < MAX_PENDING_SSE_RUNS * 2,
            "alternating lengths must hit the RLE run cap (pushed={pushed})"
        );
        {
            let state = lock_mutex(&queue.inner);
            assert_eq!(state.runs.len(), MAX_PENDING_SSE_RUNS);
            assert!(state.bytes.len() < 1_048_576);
        }
        for (byte, len) in expected {
            let chunk = queue.pop().expect("queued frame");
            assert_eq!(chunk.len(), len);
            assert!(chunk.iter().all(|&b| b == byte));
        }
        assert!(queue.pop().is_none());
    }

    #[tokio::test]
    async fn server_accepts_one_byte_sse_window_compactly_and_resumes_in_order() {
        let metrics = Arc::new(Metrics::enabled());
        let window = 1_048_576usize;
        let (inner, _writer_rx) = test_inner(Arc::clone(&metrics), window, 4);
        let stream_id = 7u32;
        let mut rx = insert_test_stream(&inner, stream_id);
        let head = SseHead {
            status: 200,
            headers: Vec::new(),
        }
        .encode()
        .expect("encode SSE_HEAD");
        inner
            .handle_inbound(Frame::new(FrameType::SseHead, 0, stream_id, head))
            .expect("SSE_HEAD accepted");
        let queue = match rx.recv().await.expect("SSE_HEAD event") {
            StreamEvent::SseHead { queue, .. } => queue,
            other => panic!("unexpected event: {other:?}"),
        };
        let handle = TunnelChunkAbortHandle::new(Arc::clone(&inner), stream_id);
        let mut chunks = TunnelChunkStream {
            rx,
            handle,
            queue,
            done: false,
        };
        let one_byte = Bytes::from_static(&[0xAB]);
        for _ in 0..window {
            inner
                .handle_inbound(Frame::new(
                    FrameType::SseChunk,
                    0,
                    stream_id,
                    one_byte.clone(),
                ))
                .expect("1-byte SSE_CHUNK within 1 MiB window");
        }
        {
            let streams = lock_streams(&inner.streams);
            let entry = streams.get(&stream_id).expect("stream entry");
            assert_eq!(entry.outstanding_bytes, window);
            let state = lock_mutex(&entry.sse_queue.inner);
            assert_eq!(state.runs.len(), 1);
            assert_eq!(state.bytes.len(), window);
            assert!(
                state.runs.len() * std::mem::size_of::<SseRun>() <= 16,
                "pending SSE metadata stays O(1) for one-byte frames"
            );
        }
        // 超过窗口的第 1,048,577 个字节是协议错误（拒绝，不分配/入队）。
        assert!(inner
            .handle_inbound(Frame::new(FrameType::SseChunk, 0, stream_id, one_byte))
            .is_err());

        // 下游恢复：按原始帧边界逐帧交付 1,048,576 个 1 字节块，每帧归还 1 字节信用。
        let mut delivered = 0usize;
        while delivered < window {
            let item = chunks.next().await.expect("chunk before end");
            let data = item.expect("ordered chunk");
            assert_eq!(data.len(), 1);
            assert_eq!(data[0], 0xAB);
            delivered += 1;
        }
        assert_eq!(delivered, window);
        {
            let streams = lock_streams(&inner.streams);
            let entry = streams.get(&stream_id).expect("stream entry still active");
            assert_eq!(entry.outstanding_bytes, 0);
        }
        let pending = lock_mutex(&inner.pending_credits).get(&stream_id).copied();
        assert_eq!(
            pending,
            Some(window as u32),
            "all 1 MiB of consumed SSE payload must be queued as pending credit"
        );
        inner
            .handle_inbound(Frame::new(FrameType::SseEnd, 0, stream_id, Bytes::new()))
            .expect("SSE_END accepted");
        assert!(chunks.next().await.is_none(), "stream ends after SSE_END");
        assert!(lock_streams(&inner.streams).get(&stream_id).is_none());
    }

    fn outbound_request(method: &str, target: &str) -> OutboundRequest {
        OutboundRequest {
            method: http::Method::from_bytes(method.as_bytes()).expect("method"),
            raw_target: target.to_owned(),
            headers: HeaderMap::new(),
            body: Bytes::new(),
        }
    }

    #[tokio::test]
    async fn request_cancelled_before_enqueue_rolls_back_entry_without_target_metrics() {
        let metrics = Arc::new(Metrics::enabled());
        let (inner, mut writer_rx) = test_inner(Arc::clone(&metrics), INITIAL_WINDOW as usize, 1);
        let session = TunnelSession {
            inner: Arc::clone(&inner),
        };
        // 占满 writer 队列（无 writer 消费者）：后续 request_inner 的 send().await 处于等待入队。
        inner
            .writer_tx
            .try_send(WriterCmd {
                frame: Frame::new(FrameType::Heartbeat, 0, 0, Heartbeat.encode()),
                ack: None,
            })
            .expect("prefill writer queue");
        let ip = "127.0.0.1".parse().expect("ip");
        for attempt in 0..50u32 {
            let ctx = metrics.request_admitted(
                inner.instance_id,
                &RequestMeta::new(ip, format!("/cancel/{attempt}"), "POST"),
            );
            assert!(ctx.is_tracked());
            let session_task = session.clone();
            let task = tokio::spawn(async move {
                session_task
                    .request_with_ctx(outbound_request("POST", "/never-sent"), ctx)
                    .await
            });
            // 让任务运行到 writer_tx.send(...).await 的 Pending 点，然后 Drop future。
            tokio::task::yield_now().await;
            tokio::task::yield_now().await;
            task.abort();
            let _ = task.await;
            assert!(
                lock_streams(&inner.streams).is_empty(),
                "attempt {attempt}: cancelled pre-enqueue request must not retain StreamEntry"
            );
        }
        // 只有预填的 dummy 在队列里；没有为被取消的请求排入 REQUEST 或 ABORT。
        let dummy = writer_rx.try_recv().expect("prefill command remains");
        assert_eq!(dummy.frame.typ, FrameType::Heartbeat);
        assert!(writer_rx.try_recv().is_err());
        let snap = metrics.build_snapshots(0, 1, &SnapshotAux::default());
        assert_eq!(
            snap.global
                .totals
                .get("target.requests")
                .copied()
                .unwrap_or(0),
            0,
            "no target_dispatched for pre-enqueue cancellations"
        );
        assert_eq!(
            snap.global
                .gauges
                .get("target.inFlight")
                .copied()
                .unwrap_or(0),
            0
        );
        assert_eq!(
            snap.global
                .totals
                .get("target.failures")
                .copied()
                .unwrap_or(0),
            0
        );

        // 队列释放后同一 session 的后续请求仍正常完成（模拟 writer 写出 + 响应到达）。
        let session_task = session.clone();
        let request_task = tokio::spawn(async move {
            session_task
                .request(outbound_request("GET", "/after-cancel"))
                .await
        });
        tokio::task::yield_now().await;
        let cmd = writer_rx
            .try_recv()
            .expect("REQUEST enqueued after queue drained");
        assert_eq!(cmd.frame.typ, FrameType::Request);
        let stream_id = cmd.frame.stream_id;
        inner.on_request_written(stream_id);
        if let Some(ack) = cmd.ack {
            let _ = ack.send(());
        }
        let first = ResponseFirst {
            status: 200,
            headers: Vec::new(),
            body_chunk: Bytes::from_static(b"ok"),
        }
        .encode()
        .expect("response first frame");
        inner
            .handle_inbound(Frame::new(
                FrameType::Response,
                Flags::END_STREAM,
                stream_id,
                first,
            ))
            .expect("response delivered");
        let response = tokio::time::timeout(Duration::from_secs(2), request_task)
            .await
            .expect("request future reserved")
            .expect("join")
            .expect("request succeeds after cancellations");
        match response {
            TunnelResponse::Buffered { status, body, .. } => {
                assert_eq!(status.as_u16(), 200);
                assert_eq!(body.as_ref(), b"ok");
            }
            other => panic!("unexpected response: {other:?}"),
        }
        assert!(lock_streams(&inner.streams).is_empty());
    }

    #[test]
    fn close_reason_keeps_first_mark_closed_reason_and_is_visible_on_session() {
        let metrics = Arc::new(Metrics::disabled());
        let (inner, _writer_rx) = test_inner(metrics, 1024, 4);
        let session = TunnelSession {
            inner: Arc::clone(&inner),
        };
        assert_eq!(session.close_reason(), None);
        assert!(!session.is_closed());
        inner.mark_closed("heartbeat timeout");
        assert!(session.is_closed());
        assert_eq!(inner.close_reason(), Some("heartbeat timeout"));
        assert_eq!(session.close_reason(), Some("heartbeat timeout"));
        // 二次 mark_closed / close() 不得覆盖首个原因（监听层 disconnected 日志读取首个原因）。
        inner.mark_closed("closed by server");
        session.close();
        assert_eq!(inner.close_reason(), Some("heartbeat timeout"));
        assert_eq!(session.close_reason(), Some("heartbeat timeout"));
    }

    #[test]
    fn close_reason_reports_explicit_server_close_and_client_disconnect_reasons() {
        let metrics = Arc::new(Metrics::disabled());
        let (inner_a, _rx_a) = test_inner(Arc::clone(&metrics), 1024, 4);
        let session_a = TunnelSession {
            inner: Arc::clone(&inner_a),
        };
        session_a.close();
        assert_eq!(session_a.close_reason(), Some("closed by server"));

        let (inner_b, _rx_b) = test_inner(metrics, 1024, 4);
        let session_b = TunnelSession {
            inner: Arc::clone(&inner_b),
        };
        inner_b.mark_closed("client disconnected");
        assert_eq!(session_b.close_reason(), Some("client disconnected"));
        inner_b.mark_closed("heartbeat timeout");
        assert_eq!(session_b.close_reason(), Some("client disconnected"));
    }
}
