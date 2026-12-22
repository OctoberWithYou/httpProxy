//! 隧道客户端：预认证握手 `perform_client_handshake` 与认证后连接运行 `run_client_connection`。
//!
//! # 握手（`perform_client_handshake`）
//! 发送明文 `CLIENT_HELLO`（令牌只出现在该帧，不在任何日志/错误中输出）→ 在 10s 内读取一帧：
//! `SERVER_AUTH_OK` 成功返回其参数快照；`SERVER_REJECT` 返回 [`ClientHandshakeError::Rejected`]
//! （`AUTH_FAILED` → 调用方退出码 2；`INSTANCE_UNAVAILABLE` → 可重试；其它 → 致命）。
//! 握手帧按“10 字节头 + 精确 payload”读取，不预读随后 zstd 流的字节。
//!
//! # 运行（`run_client_connection`）
//! 认证成功后双向启用 zstd（level = `AUTH_OK.compressionLevel`），`run_client_connection` 拥有
//! 已握手的流并运行到连接关闭/协议错误/`shutdown` 触发：
//! - reader 读 `REQUEST`：每个请求 `spawn` 独立任务，经 [`TargetForwarder`] 发往目标；`REQUEST`
//!   的 `streamId` 在当前活跃集合中重复 → 协议错误关闭连接；无法解析的 `REQUEST` 回复
//!   `ABORT(REQUEST_INVALID)` + `TARGET_RESULT(failed_before_headers)` 后继续。
//! - 响应：普通响应发 `RESPONSE` 首帧 + 后续帧（≤`maxChunkBytes`，末帧 `END_STREAM`）；SSE 发
//!   `SSE_HEAD` + `SSE_CHUNK`（≤`maxChunkBytes`，每帧 flush）+ `SSE_END`；每帧发送前等待该流
//!   发送信用（`WINDOW_UPDATE` 归还），信用不足只挂起该流任务，不阻塞读循环/其它流/心跳。
//!   `send_sse_response` 只合并**立即可用**的目标数据帧（不等待、不增加事件时延）为 ≤`maxChunkBytes`
//!   的块，降低小载荷突发造成的 `SSE_CHUNK` 帧数；孤立/慢速小事件仍立即发送。
//! - 编码失败（t63/F-03）：目标响应头块超限（`ResponseFirst`/`SseHead::encode` 失败）是可恢复的
//!   单流目标失败——`run_request` 统一发送 `ABORT(TARGET_PROTOCOL_ERROR, message≤256B)` +
//!   `TARGET_RESULT(status=0, FailedBeforeHeaders, error_kind=Protocol, request_bytes, duration_ms)`，
//!   随后 `handle_request` 移除该客户端流；连接保持可用，服务端记录 target 失败/credit 并向前端
//!   映射 502。其它发送失败仅发生在连接关闭/取消路径，任务静默结束（由连接收尾统一清理）。
//! - 每个流结束/失败/取消后发送一次 `TARGET_RESULT`（see protocol §6.6），然后移除流状态。
//! - 服务端 `ABORT(DOWNSTREAM_CLOSED)` / `INTERNAL` / `CLIENT_SHUTDOWN`：取消该流目标请求并回
//!   `TARGET_RESULT(outcome=cancelled)`；服务端关闭/心跳超时/写失败：`ClientRunError::Disconnected`
//!   （可退避重连）；协议错误：`ClientRunError::Protocol`；`shutdown`：`ClientRunError::Shutdown`。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::{Bytes, BytesMut};
use futures_util::FutureExt;
use httpx_proto::{
    AbortCode, AbortMsg, ClientHello, ErrorKind, Frame, FrameCodec, FrameType, Heartbeat,
    RequestMsg, ResponseFirst, ServerAuthOk, ServerReject, SseHead,
    TargetOutcome as ProtoTargetOutcome, TargetResultMsg, WindowUpdate,
};
use tokio::io::{AsyncRead, AsyncWrite, WriteHalf};
use tokio::sync::{mpsc, watch, Notify};
use tokio_util::sync::CancellationToken;
use tracing::debug;

use crate::error::{ClientHandshakeError, ClientRunError};
use crate::forward::{TargetFailure, TargetForwarder, TargetResponse};
use crate::handshake::{read_plain_frame, write_plain_frame, PlainReadError, PlainWriteError};
use crate::heartbeat::{heartbeat_death_timeout, heartbeat_is_due, random_heartbeat_gap};
use crate::zstd_stream::{ZstdReader, ZstdWriter};

/// 客户端等待 `SERVER_AUTH_OK`/`SERVER_REJECT` 的超时。
const CLIENT_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// 客户端写出队列容量（帧）。
const CLIENT_WRITER_QUEUE: usize = 256;
/// `RESPONSE` 后续帧/`SSE_CHUNK` 分块上限（protocol §4.2 `maxChunkBytes` 固定值）。
const CHUNK_LIMIT: usize = 65_536;
/// SSE 发送时单次聚集“已就绪”目标数据帧的最大轮询次数：只合并不等待的数据，孤立/慢速小事件
/// 仍立即发出（不增加事件时延）；合并后每帧仍 ≤`maxChunkBytes`，`sseEvents` 按实际发送的
/// `SSE_CHUNK` 帧数计数，与服务端 sse.events 保持一致。
const SSE_READY_DRAIN_LIMIT: usize = 64;

/// 客户端预认证：发送 `CLIENT_HELLO` 并读取一轮 `SERVER_REJECT` / `SERVER_AUTH_OK`。
///
/// 成功返回 [`ServerAuthOk`]（包含目标与连接级参数）；随后应把同一个流交给
/// [`run_client_connection`] 进入 zstd 阶段。令牌不会出现在返回的错误消息中。
///
/// # 错误
/// - [`ClientHandshakeError::Rejected`]：服务端 `SERVER_REJECT`；`code` 供调用方映射退出码；
/// - [`ClientHandshakeError::Timeout`]：10s 内未收到响应；
/// - [`ClientHandshakeError::Io`] / [`ClientHandshakeError::Protocol`]：网络或协议错误。
pub async fn perform_client_handshake<S>(
    stream: &mut S,
    token: &str,
    client_id: &str,
) -> Result<ServerAuthOk, ClientHandshakeError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let pre_codec = FrameCodec::pre_auth();
    let hello = ClientHello {
        token: token.to_owned(),
        client_id: client_id.to_owned(),
    };
    let payload = hello
        .encode()
        .map_err(|err| ClientHandshakeError::Protocol(err.to_string()))?;
    let frame = Frame::new(FrameType::ClientHello, 0, 0, payload);
    match write_plain_frame(stream, &pre_codec, &frame).await {
        Ok(()) => {}
        Err(PlainWriteError::Io(err)) => return Err(ClientHandshakeError::Io(err)),
        Err(PlainWriteError::Protocol(err)) => {
            return Err(ClientHandshakeError::Protocol(err.to_string()));
        }
    }
    let response = match tokio::time::timeout(
        CLIENT_HANDSHAKE_TIMEOUT,
        read_plain_frame(stream, &pre_codec),
    )
    .await
    {
        Err(_elapsed) => return Err(ClientHandshakeError::Timeout),
        Ok(Err(PlainReadError::Io(err))) => return Err(ClientHandshakeError::Io(err)),
        Ok(Err(PlainReadError::Protocol(err))) => {
            return Err(ClientHandshakeError::Protocol(err.to_string()));
        }
        Ok(Ok(frame)) => frame,
    };
    match response.typ {
        FrameType::ServerReject => {
            let reject = ServerReject::decode(&response.payload)
                .map_err(|err| ClientHandshakeError::Protocol(err.to_string()))?;
            Err(ClientHandshakeError::Rejected {
                code: reject.code,
                message: reject.message,
            })
        }
        FrameType::ServerAuthOk => ServerAuthOk::decode(&response.payload)
            .map_err(|err| ClientHandshakeError::Protocol(err.to_string())),
        other => Err(ClientHandshakeError::Protocol(format!(
            "unexpected frame during handshake: {other:?}"
        ))),
    }
}

/// 已认证连接的客户端运行入口：拥有流并运行到连接断开/协议错误/`shutdown`。
///
/// 返回：
/// - [`ClientRunError::Shutdown`]：`shutdown` 被取消（收到信号/正常停止）；
/// - [`ClientRunError::Disconnected`]：服务端关闭、网络断开、心跳超时、写失败（可按退避重连）；
/// - [`ClientRunError::Protocol`]：收到非法帧/非法状态（退出码 1，不重试）。
///
/// 取消/关闭时所有进行中的 `REQUEST` 任务被通知取消（悬挂的信用等待与目标连接被丢弃），
/// 不再发送新的 `TARGET_RESULT`（连接已不可用）。
pub async fn run_client_connection<S>(
    stream: S,
    auth_ok: ServerAuthOk,
    shutdown: CancellationToken,
) -> ClientRunError
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    run_client_connection_inner(stream, auth_ok, shutdown, None).await
}

/// 与 [`run_client_connection`] 相同，同时把当前活跃请求流数量发布到 `activity`（`watch` 通道）。
///
/// 调用方可用它感知“连接是否空闲”：插入 `REQUEST` 流时计数 +1，流结束/取消/出错移除时计数 -1；
/// 仅用于客户端上层在空闲窗口执行周期性重连，不影响 HPX3 wire 协议。
pub async fn run_client_connection_with_activity<S>(
    stream: S,
    auth_ok: ServerAuthOk,
    shutdown: CancellationToken,
    activity: watch::Sender<usize>,
) -> ClientRunError
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    run_client_connection_inner(stream, auth_ok, shutdown, Some(activity)).await
}

async fn run_client_connection_inner<S>(
    stream: S,
    auth_ok: ServerAuthOk,
    shutdown: CancellationToken,
    activity: Option<watch::Sender<usize>>,
) -> ClientRunError
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let forwarder = match TargetForwarder::from_auth_ok(&auth_ok) {
        Ok(forwarder) => Arc::new(forwarder),
        Err(err) => {
            return ClientRunError::Protocol(format!("invalid AUTH_OK target parameters: {err}"));
        }
    };
    let codec = match FrameCodec::post_auth(auth_ok.max_request_body_bytes) {
        Ok(codec) => codec,
        Err(err) => return ClientRunError::Protocol(format!("invalid AUTH_OK limits: {err}")),
    };
    let level = i32::from(auth_ok.compression_level);
    let initial_window = u64::from(auth_ok.initial_stream_window_bytes);
    let max_request_body_bytes = auth_ok.max_request_body_bytes;
    let max_chunk = usize::try_from(auth_ok.max_chunk_bytes)
        .unwrap_or(CHUNK_LIMIT)
        .clamp(1, CHUNK_LIMIT);
    let heartbeat_secs = u64::from(auth_ok.heartbeat_interval_seconds);

    let (reader_half, writer_half) = tokio::io::split(stream);
    let mut reader = ZstdReader::new(reader_half);
    let writer = ZstdWriter::new(writer_half, level);
    let (writer_tx, writer_rx) = mpsc::channel::<Frame>(CLIENT_WRITER_QUEUE);
    let shared = Arc::new(ClientShared {
        writer_tx,
        cancel: CancellationToken::new(),
        streams: Mutex::new(HashMap::new()),
        failure: Mutex::new(None),
        max_request_body_bytes,
        initial_window,
        max_chunk,
        last_rx: Mutex::new(Instant::now()),
        last_tx: Mutex::new(Instant::now()),
        activity,
    });

    let writer_handle = tokio::spawn(client_writer_loop(
        writer,
        Arc::clone(&shared),
        codec.clone(),
        writer_rx,
    ));
    let heartbeat_handle = tokio::spawn(client_heartbeat_loop(Arc::clone(&shared), heartbeat_secs));

    let mut buffer = BytesMut::with_capacity(32 * 1024);
    let mut chunk = [0u8; 16 * 1024];
    'outer: loop {
        loop {
            match codec.decode_from(&mut buffer) {
                Ok(Some(frame)) => {
                    *lock_mutex(&shared.last_rx) = Instant::now();
                    if let Err(err) = handle_server_frame(&shared, &forwarder, frame).await {
                        shared.fail(err);
                    }
                }
                Ok(None) => break,
                Err(err) => {
                    shared.fail(ClientRunError::Protocol(format!(
                        "invalid frame from tunnel server: {err}"
                    )));
                }
            }
            if shared.cancel.is_cancelled() {
                break 'outer;
            }
        }
        let read_result = tokio::select! {
            _ = shutdown.cancelled() => {
                shared.fail(ClientRunError::Shutdown);
                break 'outer;
            }
            _ = shared.cancel.cancelled() => break 'outer,
            result = reader.read(&mut chunk) => result,
        };
        match read_result {
            Ok(0) => {
                shared.fail(ClientRunError::Disconnected(
                    "tunnel server closed the connection".to_owned(),
                ));
                break 'outer;
            }
            Ok(n) => buffer.extend_from_slice(&chunk[..n]),
            Err(err) => {
                shared.fail(ClientRunError::Disconnected(format!(
                    "tunnel read failed: {err}"
                )));
                break 'outer;
            }
        }
    }

    // 收尾：取消并唤醒所有流任务，等待 writer 尽快退出（最多 200ms，超时则 abort）。
    shared.cancel.cancel();
    // 关闭缓存到空闲保持连接池的目标连接，避免隧道会话/周期重连后跨会话泄漏。
    forwarder.clear_idle_connections();
    let wake: Vec<Arc<ClientStream>> = {
        let streams = lock_mutex(&shared.streams);
        streams.values().cloned().collect()
    };
    for stream in wake {
        stream.closed.store(true, Ordering::Release);
        stream.notify.notify_waiters();
    }
    heartbeat_handle.abort();
    let mut writer_handle = writer_handle;
    if tokio::time::timeout(Duration::from_millis(200), &mut writer_handle)
        .await
        .is_err()
    {
        writer_handle.abort();
    }
    let failure = lock_mutex(&shared.failure).take();
    failure.unwrap_or_else(|| ClientRunError::Disconnected("tunnel connection ended".to_owned()))
}

struct ClientShared {
    writer_tx: mpsc::Sender<Frame>,
    cancel: CancellationToken,
    streams: Mutex<HashMap<u32, Arc<ClientStream>>>,
    failure: Mutex<Option<ClientRunError>>,
    max_request_body_bytes: u32,
    initial_window: u64,
    max_chunk: usize,
    last_rx: Mutex<Instant>,
    /// 本端最近一次成功写出任意帧（数据/控制/心跳）的时刻，用于“空闲才发心跳”判定。
    last_tx: Mutex<Instant>,
    /// 可选的活跃请求流数量观察通道（供客户端上层判断连接是否空闲以执行周期重连）。
    activity: Option<watch::Sender<usize>>,
}

impl ClientShared {
    /// 记录首个失败/关闭原因并取消整个连接；唤醒所有等待信用的流任务。
    fn fail(&self, err: ClientRunError) {
        {
            let mut failure = lock_mutex(&self.failure);
            if failure.is_none() {
                *failure = Some(err);
            }
        }
        self.cancel.cancel();
        let streams: Vec<Arc<ClientStream>> = {
            let map = lock_mutex(&self.streams);
            map.values().cloned().collect()
        };
        for stream in streams {
            stream.closed.store(true, Ordering::Release);
            stream.notify.notify_waiters();
        }
    }

    /// 发布当前活跃请求流数量（仅在值变化时通知；无观察通道时为空操作）。
    fn publish_activity(&self) {
        let Some(tx) = &self.activity else {
            return;
        };
        let count = lock_mutex(&self.streams).len();
        let _ = tx.send_if_modified(|current| {
            if *current == count {
                false
            } else {
                *current = count;
                true
            }
        });
    }

    async fn send_frame(&self, frame: Frame) -> Result<(), WaitFailure> {
        self.writer_tx
            .send(frame)
            .await
            .map_err(|_| WaitFailure::Closed)
    }

    async fn send_target_result(
        &self,
        stream_id: u32,
        result: TargetResultMsg,
    ) -> Result<(), WaitFailure> {
        let payload = result.encode().map_err(|_| WaitFailure::Closed)?;
        self.send_frame(Frame::new(FrameType::TargetResult, 0, stream_id, payload))
            .await
    }

    async fn send_abort(
        &self,
        stream_id: u32,
        code: AbortCode,
        message: &str,
    ) -> Result<(), WaitFailure> {
        let payload = AbortMsg {
            code,
            message: truncate_message(message, 256),
        }
        .encode()
        .map_err(|_| WaitFailure::Closed)?;
        self.send_frame(Frame::new(FrameType::Abort, 0, stream_id, payload))
            .await
    }
}

fn truncate_message(message: &str, max: usize) -> String {
    if message.len() <= max {
        return message.to_owned();
    }
    let mut end = max;
    while end > 0 && !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_owned()
}

/// 等待结果：服务端取消该流，或本端连接关闭/写失败。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WaitFailure {
    Cancelled,
    Closed,
}

/// 客户端每流状态：发送信用、取消标志、唤醒器与服务端中止码。
struct ClientStream {
    credit: AtomicU64,
    cancelled: AtomicBool,
    closed: AtomicBool,
    notify: Notify,
    abort_code: Mutex<Option<AbortCode>>,
}

impl ClientStream {
    fn new(initial_window: u64) -> Self {
        Self {
            credit: AtomicU64::new(initial_window),
            cancelled: AtomicBool::new(false),
            closed: AtomicBool::new(false),
            notify: Notify::new(),
            abort_code: Mutex::new(None),
        }
    }

    fn cancel(&self, code: AbortCode) {
        let mut slot = lock_mutex(&self.abort_code);
        if slot.is_none() {
            *slot = Some(code);
        }
        drop(slot);
        self.cancelled.store(true, Ordering::Release);
        self.notify.notify_waiters();
    }

    /// 服务端 `WINDOW_UPDATE`：增加信用；超过 u32 范围视为协议错误。
    fn add_credit(&self, increment: u32) -> Result<(), ()> {
        let mut current = self.credit.load(Ordering::Acquire);
        loop {
            let next = current.checked_add(u64::from(increment)).ok_or(())?;
            if next > u64::from(u32::MAX) {
                return Err(());
            }
            match self.credit.compare_exchange_weak(
                current,
                next,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    self.notify.notify_waiters();
                    return Ok(());
                }
                Err(actual) => current = actual,
            }
        }
    }

    /// 等待并扣减 `need` 字节发送信用；服务端取消或连接关闭时提前返回。
    async fn wait_credit(&self, need: u64) -> Result<(), WaitFailure> {
        if need == 0 {
            return Ok(());
        }
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return Err(WaitFailure::Cancelled);
            }
            if self.closed.load(Ordering::Acquire) {
                return Err(WaitFailure::Closed);
            }
            let mut current = self.credit.load(Ordering::Acquire);
            loop {
                if current < need {
                    break;
                }
                match self.credit.compare_exchange_weak(
                    current,
                    current - need,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                ) {
                    Ok(_) => return Ok(()),
                    Err(actual) => current = actual,
                }
            }
            let notified = self.notify.notified();
            tokio::pin!(notified);
            // 必须在重新检查条件前注册唤醒器（enable），否则在多线程运行时下，“检查余额不足”
            // 与“注册等待”之间到达的 WINDOW_UPDATE 会丢失唤醒并永久挂起该流。
            notified.as_mut().enable();
            if self.cancelled.load(Ordering::Acquire) {
                return Err(WaitFailure::Cancelled);
            }
            if self.closed.load(Ordering::Acquire) {
                return Err(WaitFailure::Closed);
            }
            if self.credit.load(Ordering::Acquire) >= need {
                continue;
            }
            notified.await;
        }
    }

    async fn wait_cancelled(&self) {
        loop {
            if self.cancelled.load(Ordering::Acquire) || self.closed.load(Ordering::Acquire) {
                return;
            }
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.cancelled.load(Ordering::Acquire) || self.closed.load(Ordering::Acquire) {
                return;
            }
            notified.await;
        }
    }
}

fn lock_mutex<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

async fn client_writer_loop<S: AsyncWrite + Unpin>(
    mut writer: ZstdWriter<WriteHalf<S>>,
    shared: Arc<ClientShared>,
    codec: FrameCodec,
    mut rx: mpsc::Receiver<Frame>,
) {
    loop {
        tokio::select! {
            _ = shared.cancel.cancelled() => break,
            frame = rx.recv() => match frame {
                None => break,
                Some(frame) => {
                    let bytes = match codec.encode_frame(&frame) {
                        Ok(bytes) => bytes,
                        Err(err) => {
                            shared.fail(ClientRunError::Protocol(format!(
                                "outbound frame encode error: {err}"
                            )));
                            break;
                        }
                    };
                    if let Err(err) = writer.write_frame(&bytes).await {
                        shared.fail(ClientRunError::Disconnected(format!(
                            "tunnel write failed: {err}"
                        )));
                        break;
                    }
                    *lock_mutex(&shared.last_tx) = Instant::now();
                }
            }
        }
    }
}

async fn client_heartbeat_loop(shared: Arc<ClientShared>, interval_secs: u64) {
    let base = Duration::from_secs(interval_secs.max(1));
    let check_period = (base / 10).clamp(Duration::from_millis(50), Duration::from_millis(500));
    let mut gap = random_heartbeat_gap(base);
    let mut next_heartbeat = tokio::time::Instant::now() + gap;
    let death_timeout = heartbeat_death_timeout(base);
    loop {
        tokio::select! {
            _ = shared.cancel.cancelled() => return,
            _ = tokio::time::sleep(check_period) => {}
        }
        let now = tokio::time::Instant::now();
        if now >= next_heartbeat {
            // 空闲才发：最近一个间隔内本端已写过任意帧（数据/控制/心跳）则跳过本次心跳。
            let last_tx_elapsed = lock_mutex(&shared.last_tx).elapsed();
            if heartbeat_is_due(last_tx_elapsed, gap)
                && shared
                    .writer_tx
                    .send(Frame::new(FrameType::Heartbeat, 0, 0, Heartbeat.encode()))
                    .await
                    .is_err()
            {
                return;
            }
            gap = random_heartbeat_gap(base);
            next_heartbeat = now + gap;
        }
        let elapsed = lock_mutex(&shared.last_rx).elapsed();
        if elapsed > death_timeout {
            shared.fail(ClientRunError::Disconnected(
                "tunnel heartbeat timeout".to_owned(),
            ));
            return;
        }
    }
}

async fn handle_server_frame(
    shared: &Arc<ClientShared>,
    forwarder: &Arc<TargetForwarder>,
    frame: Frame,
) -> Result<(), ClientRunError> {
    let stream_id = frame.stream_id;
    match frame.typ {
        FrameType::Heartbeat => Ok(()),
        FrameType::WindowUpdate => {
            let update = WindowUpdate::decode(&frame.payload)
                .map_err(|err| ClientRunError::Protocol(format!("invalid WINDOW_UPDATE: {err}")))?;
            let stream = {
                let streams = lock_mutex(&shared.streams);
                streams.get(&stream_id).cloned()
            };
            if let Some(stream) = stream {
                if stream.add_credit(update.increment).is_err() {
                    return Err(ClientRunError::Protocol(
                        "send credit exceeds u32 range".to_owned(),
                    ));
                }
            }
            Ok(())
        }
        FrameType::Abort => {
            let abort = AbortMsg::decode(&frame.payload)
                .map_err(|err| ClientRunError::Protocol(format!("invalid ABORT: {err}")))?;
            let stream = {
                let streams = lock_mutex(&shared.streams);
                streams.get(&stream_id).cloned()
            };
            if let Some(stream) = stream {
                stream.cancel(abort.code);
            }
            Ok(())
        }
        FrameType::Request => {
            match RequestMsg::decode(&frame.payload, shared.max_request_body_bytes) {
                Ok(request) => {
                    let stream = Arc::new(ClientStream::new(shared.initial_window));
                    {
                        let mut streams = lock_mutex(&shared.streams);
                        if streams.contains_key(&stream_id) {
                            return Err(ClientRunError::Protocol(format!(
                                "duplicate REQUEST for active stream {stream_id}"
                            )));
                        }
                        streams.insert(stream_id, stream);
                    }
                    shared.publish_activity();
                    let shared_task = Arc::clone(shared);
                    let forwarder_task = Arc::clone(forwarder);
                    tokio::spawn(async move {
                        handle_request(shared_task, forwarder_task, stream_id, request).await;
                    });
                    Ok(())
                }
                Err(err) => {
                    // 客户端无法解析 REQUEST：回 ABORT(REQUEST_INVALID)+TARGET_RESULT(failed)，不关闭连接。
                    debug!(error = %err, stream_id, "invalid REQUEST frame payload");
                    let _ = shared
                        .send_abort(
                            stream_id,
                            AbortCode::RequestInvalid,
                            "invalid REQUEST payload",
                        )
                        .await;
                    let _ = shared
                        .send_target_result(
                            stream_id,
                            TargetResultMsg {
                                status: 0,
                                outcome: ProtoTargetOutcome::FailedBeforeHeaders,
                                error_kind: ErrorKind::Protocol,
                                request_bytes: 0,
                                response_bytes: 0,
                                sse_events: 0,
                                sse_bytes: 0,
                                duration_ms: 0,
                            },
                        )
                        .await;
                    Ok(())
                }
            }
        }
        other => Err(ClientRunError::Protocol(format!(
            "unexpected frame from tunnel server: {other:?}"
        ))),
    }
}

fn elapsed_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

/// 响应发送错误（t63/F-03）：
/// - `Encoding`：目标响应头超出 HPX3 编码上限（如头块 >65,535B）。这是可恢复的**单流目标失败**，
///   由 `run_request` 统一回 `ABORT(TARGET_PROTOCOL_ERROR)` + `TARGET_RESULT(FailedBeforeHeaders,
///   error_kind=Protocol, request_bytes, duration_ms)`，连接与其它流不受影响；
/// - `Closed`：本端 writer 已关闭/连接正在结束，任务静默退出（连接收尾负责清理，无需 TARGET_RESULT）。
#[derive(Debug)]
enum ResponseSendError {
    Encoding(String),
    Closed,
}

/// SSE 已发送计数（供取消/失败终态构造 `TARGET_RESULT`）。
#[derive(Default)]
struct SseCounters {
    sent_bytes: u64,
    sent_events: u32,
    sent_sse_bytes: u64,
}

enum ChunkSend {
    Sent,
    Cancelled,
    Closed,
}

/// 响应发送完成后用于构造 `TARGET_RESULT` 的结果。
enum SendOutcome {
    Completed {
        status: u16,
        response_bytes: u64,
    },
    Cancelled {
        response_bytes: u64,
        sse_events: u32,
        sse_bytes: u64,
    },
}

async fn handle_request(
    shared: Arc<ClientShared>,
    forwarder: Arc<TargetForwarder>,
    stream_id: u32,
    request: RequestMsg,
) {
    let started = Instant::now();
    let stream = {
        let streams = lock_mutex(&shared.streams);
        streams.get(&stream_id).cloned()
    };
    let Some(stream) = stream else {
        return;
    };
    let result = run_request(&shared, &forwarder, stream_id, &stream, &request, started).await;
    if let Err(reason) = result {
        debug!(%reason, stream_id, "tunnel client request task ended with error");
    }
    {
        let mut streams = lock_mutex(&shared.streams);
        streams.remove(&stream_id);
    }
    shared.publish_activity();
}

async fn run_request(
    shared: &Arc<ClientShared>,
    forwarder: &Arc<TargetForwarder>,
    stream_id: u32,
    stream: &Arc<ClientStream>,
    request: &RequestMsg,
    started: Instant,
) -> Result<(), String> {
    let request_bytes = request.body.len() as u64;
    let forward_fut = forwarder.forward(request);
    tokio::pin!(forward_fut);
    let forward_result = tokio::select! {
        result = &mut forward_fut => result,
        _ = stream.wait_cancelled() => {
            // 服务端已发送 ABORT(DOWNSTREAM_CLOSED/INTERNAL/...)：丢弃目标请求，回 cancelled。
            let _ = shared.send_target_result(stream_id, TargetResultMsg {
                status: 0,
                outcome: ProtoTargetOutcome::CancelledByDownstream,
                error_kind: ErrorKind::None,
                request_bytes,
                response_bytes: 0,
                sse_events: 0,
                sse_bytes: 0,
                duration_ms: elapsed_ms(started),
            }).await;
            return Ok(());
        }
    };
    if stream.cancelled.load(Ordering::Acquire) {
        drop(forward_result);
        let _ = shared
            .send_target_result(
                stream_id,
                TargetResultMsg {
                    status: 0,
                    outcome: ProtoTargetOutcome::CancelledByDownstream,
                    error_kind: ErrorKind::None,
                    request_bytes,
                    response_bytes: 0,
                    sse_events: 0,
                    sse_bytes: 0,
                    duration_ms: elapsed_ms(started),
                },
            )
            .await;
        return Ok(());
    }
    match forward_result {
        Err(failure) => {
            match &failure {
                TargetFailure::AfterHeaders {
                    status,
                    response_bytes,
                    duration_ms,
                    ..
                } => {
                    let _ = shared
                        .send_abort(
                            stream_id,
                            AbortCode::TargetFailedAfterHeaders,
                            &failure.abort_message(),
                        )
                        .await;
                    let _ = shared
                        .send_target_result(
                            stream_id,
                            TargetResultMsg {
                                status: *status,
                                outcome: ProtoTargetOutcome::AbortedAfterHeaders,
                                error_kind: ErrorKind::Protocol,
                                request_bytes,
                                response_bytes: *response_bytes,
                                sse_events: 0,
                                sse_bytes: 0,
                                duration_ms: *duration_ms,
                            },
                        )
                        .await;
                }
                other => {
                    let _ = shared
                        .send_abort(stream_id, other.abort_code(), &other.abort_message())
                        .await;
                    let _ = shared
                        .send_target_result(
                            stream_id,
                            TargetResultMsg {
                                status: 0,
                                outcome: ProtoTargetOutcome::FailedBeforeHeaders,
                                error_kind: other.error_kind(),
                                request_bytes,
                                response_bytes: 0,
                                sse_events: 0,
                                sse_bytes: 0,
                                duration_ms: elapsed_ms(started),
                            },
                        )
                        .await;
                }
            }
            Ok(())
        }
        Ok(TargetResponse::Normal {
            status,
            headers,
            body,
            duration_ms,
        }) => {
            let outcome =
                match send_buffered_response(shared, stream_id, stream, status, headers, &body)
                    .await
                {
                    Ok(outcome) => outcome,
                    Err(ResponseSendError::Encoding(detail)) => {
                        // 目标响应头无法编码为 RESPONSE 首帧（如头块 >65,535B）：按单流目标失败
                        // 发送 ABORT+错 TARGET_RESULT，让服务端结束该流并归还 target.inFlight/credit；
                        // 连接与后续请求继续可用（t63/F-03）。
                        send_response_encoding_failure(
                            shared,
                            stream_id,
                            request_bytes,
                            started,
                            &detail,
                        )
                        .await;
                        return Ok(());
                    }
                    Err(ResponseSendError::Closed) => {
                        return Err("buffered response send failed (connection closed)".to_owned());
                    }
                };
            match outcome {
                SendOutcome::Completed {
                    status,
                    response_bytes,
                    ..
                } => {
                    let _ = shared
                        .send_target_result(
                            stream_id,
                            TargetResultMsg {
                                status,
                                outcome: ProtoTargetOutcome::Completed,
                                error_kind: ErrorKind::None,
                                request_bytes,
                                response_bytes,
                                sse_events: 0,
                                sse_bytes: 0,
                                duration_ms,
                            },
                        )
                        .await;
                }
                SendOutcome::Cancelled {
                    response_bytes,
                    sse_events,
                    sse_bytes,
                } => {
                    let _ = shared
                        .send_target_result(
                            stream_id,
                            TargetResultMsg {
                                status: 0,
                                outcome: ProtoTargetOutcome::CancelledByDownstream,
                                error_kind: ErrorKind::None,
                                request_bytes,
                                response_bytes,
                                sse_events,
                                sse_bytes,
                                duration_ms: elapsed_ms(started),
                            },
                        )
                        .await;
                }
            }
            Ok(())
        }
        Ok(TargetResponse::Sse {
            status,
            headers,
            body,
            connection,
        }) => {
            match send_sse_response(
                shared,
                stream_id,
                stream,
                status,
                headers,
                body,
                connection,
                request_bytes,
                started,
            )
            .await
            {
                Ok(()) => Ok(()),
                Err(ResponseSendError::Encoding(detail)) => {
                    send_response_encoding_failure(
                        shared,
                        stream_id,
                        request_bytes,
                        started,
                        &detail,
                    )
                    .await;
                    Ok(())
                }
                Err(ResponseSendError::Closed) => {
                    Err("SSE response send failed (connection closed)".to_owned())
                }
            }
        }
    }
}

/// 目标响应无法编码为隧道帧（当前为 `RESPONSE` 首帧/`SSE_HEAD` 头块超限）的统一单流失败路径：
/// `ABORT(TARGET_PROTOCOL_ERROR, message≤256B)` + `TARGET_RESULT(FailedBeforeHeaders,
/// error_kind=Protocol, status=0)`。服务端据此记 target 失败/credit，代理映射 502；随后
/// `handle_request` 移除客户端流状态，连接继续服务后续请求。
async fn send_response_encoding_failure(
    shared: &Arc<ClientShared>,
    stream_id: u32,
    request_bytes: u64,
    started: Instant,
    detail: &str,
) {
    let message = truncate_message(
        &format!("target response header encoding failed: {detail}"),
        256,
    );
    let _ = shared
        .send_abort(stream_id, AbortCode::TargetProtocolError, &message)
        .await;
    let _ = shared
        .send_target_result(
            stream_id,
            TargetResultMsg {
                status: 0,
                outcome: ProtoTargetOutcome::FailedBeforeHeaders,
                error_kind: ErrorKind::Protocol,
                request_bytes,
                response_bytes: 0,
                sse_events: 0,
                sse_bytes: 0,
                duration_ms: elapsed_ms(started),
            },
        )
        .await;
}

async fn send_buffered_response(
    shared: &Arc<ClientShared>,
    stream_id: u32,
    stream: &Arc<ClientStream>,
    status: u16,
    headers: Vec<httpx_proto::HeaderField>,
    body: &Bytes,
) -> Result<SendOutcome, ResponseSendError> {
    let first_len = body.len().min(CHUNK_LIMIT);
    let first = ResponseFirst {
        status,
        headers,
        body_chunk: body.slice(..first_len),
    };
    let first_payload = first.encode().map_err(|err| {
        ResponseSendError::Encoding(format!("RESPONSE first frame encode failed: {err}"))
    })?;
    let first_end = first_len == body.len();
    if let Err(failure) = stream.wait_credit(first_payload.len() as u64).await {
        return match failure {
            WaitFailure::Cancelled => Ok(SendOutcome::Cancelled {
                response_bytes: 0,
                sse_events: 0,
                sse_bytes: 0,
            }),
            WaitFailure::Closed => Err(ResponseSendError::Closed),
        };
    }
    let flags = if first_end {
        httpx_proto::Flags::END_STREAM
    } else {
        0
    };
    shared
        .send_frame(Frame::new(
            FrameType::Response,
            flags,
            stream_id,
            first_payload,
        ))
        .await
        .map_err(|_| ResponseSendError::Closed)?;
    let mut sent = first_len;
    let mut offset = first_len;
    while offset < body.len() {
        let end = (offset + CHUNK_LIMIT).min(body.len());
        let chunk = body.slice(offset..end);
        let end_stream = end == body.len();
        if let Err(failure) = stream.wait_credit(chunk.len() as u64).await {
            return match failure {
                WaitFailure::Cancelled => Ok(SendOutcome::Cancelled {
                    response_bytes: sent as u64,
                    sse_events: 0,
                    sse_bytes: 0,
                }),
                WaitFailure::Closed => Err(ResponseSendError::Closed),
            };
        }
        let flags = if end_stream {
            httpx_proto::Flags::END_STREAM
        } else {
            0
        };
        shared
            .send_frame(Frame::new(FrameType::Response, flags, stream_id, chunk))
            .await
            .map_err(|_| ResponseSendError::Closed)?;
        sent = end;
        offset = end;
    }
    Ok(SendOutcome::Completed {
        status,
        response_bytes: sent as u64,
    })
}

#[allow(
    clippy::too_many_arguments,
    reason = "内部 SSE 发送循环显式携带请求上下文，避免为每个响应块额外堆分配上下文结构"
)]
async fn send_sse_response(
    shared: &Arc<ClientShared>,
    stream_id: u32,
    stream: &Arc<ClientStream>,
    status: u16,
    headers: Vec<httpx_proto::HeaderField>,
    mut body: hyper::body::Incoming,
    connection: crate::forward::ConnectionGuard,
    request_bytes: u64,
    started: Instant,
) -> Result<(), ResponseSendError> {
    use http_body_util::BodyExt;
    // SseHead 编码失败（头块 >65,535B 等）属于可恢复的单流目标失败：返回明确编码错误，
    // 由 run_request 统一发送 ABORT(TARGET_PROTOCOL_ERROR)+TARGET_RESULT，而不是静默丢弃
    // （t63/F-03）。
    let head_payload = SseHead { status, headers }
        .encode()
        .map_err(|err| ResponseSendError::Encoding(format!("SSE_HEAD encode failed: {err}")))?;
    shared
        .send_frame(Frame::new(FrameType::SseHead, 0, stream_id, head_payload))
        .await
        .map_err(|_| ResponseSendError::Closed)?;

    let mut counters = SseCounters::default();
    let max_chunk = shared.max_chunk;
    let mut pending: BytesMut = BytesMut::new();

    'stream: loop {
        let frame = tokio::select! {
            _ = stream.wait_cancelled() => {
                drop(body);
                drop(connection);
                drop(pending);
                finish_sse_cancelled(shared, stream_id, request_bytes, started, &counters).await;
                return Ok(());
            }
            frame = body.frame() => frame,
        };
        let mut ended = false;
        let mut stream_error: Option<hyper::Error> = None;
        match frame {
            None => ended = true,
            Some(Err(err)) => stream_error = Some(err),
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    pending.extend_from_slice(&data);
                }
            }
        }
        // 只合并“立即可用”的后续数据帧（不等待、不增加事件延迟），把目标的小块突发合并成
        // ≤maxChunkBytes 的 SSE_CHUNK；孤立/慢速的小事件仍立即发出。上限 64 轮防止空数据帧自旋。
        let mut ready_polls = 0usize;
        while !ended
            && stream_error.is_none()
            && pending.len() < max_chunk
            && ready_polls < SSE_READY_DRAIN_LIMIT
        {
            ready_polls += 1;
            if stream.cancelled.load(Ordering::Acquire) {
                break;
            }
            match body.frame().now_or_never() {
                Some(Some(Ok(frame))) => {
                    if let Ok(data) = frame.into_data() {
                        pending.extend_from_slice(&data);
                    }
                }
                Some(Some(Err(err))) => stream_error = Some(err),
                Some(None) => ended = true,
                None => break,
            }
        }
        if let Some(err) = stream_error {
            // 目标在已发 SSE_HEAD 后中断：丢弃尚未发送的已缓冲字节，按已发送计数上报 aborted。
            drop(body);
            drop(connection);
            drop(pending);
            let detail = format!("target SSE body interrupted: {err}");
            finish_sse_aborted(
                shared,
                stream_id,
                status,
                request_bytes,
                started,
                &counters,
                &detail,
            )
            .await;
            return Ok(());
        }
        while pending.len() >= max_chunk {
            let chunk = pending.split_to(max_chunk).freeze();
            match send_sse_chunk_frame(shared, stream_id, stream, chunk, &mut counters).await {
                ChunkSend::Sent => {}
                ChunkSend::Cancelled => {
                    drop(body);
                    drop(connection);
                    drop(pending);
                    finish_sse_cancelled(shared, stream_id, request_bytes, started, &counters)
                        .await;
                    return Ok(());
                }
                ChunkSend::Closed => return Err(ResponseSendError::Closed),
            }
        }
        if ended {
            if !pending.is_empty() {
                let chunk = pending.split().freeze();
                match send_sse_chunk_frame(shared, stream_id, stream, chunk, &mut counters).await {
                    ChunkSend::Sent => {}
                    ChunkSend::Cancelled => {
                        drop(body);
                        drop(connection);
                        finish_sse_cancelled(shared, stream_id, request_bytes, started, &counters)
                            .await;
                        return Ok(());
                    }
                    ChunkSend::Closed => return Err(ResponseSendError::Closed),
                }
            }
            break 'stream;
        }
        if !pending.is_empty() {
            // 无更多立即可用数据：立即发出当前已累积的字节，避免等待/批处理时延。
            let chunk = pending.split().freeze();
            match send_sse_chunk_frame(shared, stream_id, stream, chunk, &mut counters).await {
                ChunkSend::Sent => {}
                ChunkSend::Cancelled => {
                    drop(body);
                    drop(connection);
                    finish_sse_cancelled(shared, stream_id, request_bytes, started, &counters)
                        .await;
                    return Ok(());
                }
                ChunkSend::Closed => return Err(ResponseSendError::Closed),
            }
        }
    }
    drop(body);
    drop(connection);
    drop(pending);
    shared
        .send_frame(Frame::new(FrameType::SseEnd, 0, stream_id, Bytes::new()))
        .await
        .map_err(|_| ResponseSendError::Closed)?;
    let _ = shared
        .send_target_result(
            stream_id,
            TargetResultMsg {
                status,
                outcome: ProtoTargetOutcome::SseCompleted,
                error_kind: ErrorKind::None,
                request_bytes,
                response_bytes: counters.sent_bytes,
                sse_events: counters.sent_events,
                sse_bytes: counters.sent_sse_bytes,
                duration_ms: elapsed_ms(started),
            },
        )
        .await;
    Ok(())
}

/// 发送一个 `SSE_CHUNK`（先等该流发送信用；被服务端取消/连接关闭时不发送）。
async fn send_sse_chunk_frame(
    shared: &Arc<ClientShared>,
    stream_id: u32,
    stream: &Arc<ClientStream>,
    chunk: Bytes,
    counters: &mut SseCounters,
) -> ChunkSend {
    let len = chunk.len();
    match stream.wait_credit(len as u64).await {
        Ok(()) => {}
        Err(WaitFailure::Cancelled) => return ChunkSend::Cancelled,
        Err(WaitFailure::Closed) => return ChunkSend::Closed,
    }
    if shared
        .send_frame(Frame::new(FrameType::SseChunk, 0, stream_id, chunk))
        .await
        .is_err()
    {
        return ChunkSend::Closed;
    }
    counters.sent_bytes += len as u64;
    counters.sent_sse_bytes += len as u64;
    counters.sent_events = counters.sent_events.saturating_add(1);
    ChunkSend::Sent
}

/// 服务端取消（`ABORT(DOWNSTREAM_CLOSED/INTERNAL/CLIENT_SHUTDOWN)`）：结束目标流并回
/// `TARGET_RESULT(outcome=cancelled, error_kind=None, responseBytes=已发, sseBytes=已发)`。
async fn finish_sse_cancelled(
    shared: &Arc<ClientShared>,
    stream_id: u32,
    request_bytes: u64,
    started: Instant,
    counters: &SseCounters,
) {
    let _ = shared
        .send_target_result(
            stream_id,
            TargetResultMsg {
                status: 0,
                outcome: ProtoTargetOutcome::CancelledByDownstream,
                error_kind: ErrorKind::None,
                request_bytes,
                response_bytes: counters.sent_bytes,
                sse_events: counters.sent_events,
                sse_bytes: counters.sent_sse_bytes,
                duration_ms: elapsed_ms(started),
            },
        )
        .await;
}

/// 已发 `SSE_HEAD` 后目标中断：`ABORT(TARGET_FAILED_AFTER_HEADERS, message≤256B)` +
/// `TARGET_RESULT(AbortedAfterHeaders, error_kind=Protocol)`，按已发送计数上报。
async fn finish_sse_aborted(
    shared: &Arc<ClientShared>,
    stream_id: u32,
    status: u16,
    request_bytes: u64,
    started: Instant,
    counters: &SseCounters,
    detail: &str,
) {
    let message = truncate_message(detail, 256);
    let _ = shared
        .send_abort(stream_id, AbortCode::TargetFailedAfterHeaders, &message)
        .await;
    let _ = shared
        .send_target_result(
            stream_id,
            TargetResultMsg {
                status,
                outcome: ProtoTargetOutcome::AbortedAfterHeaders,
                error_kind: ErrorKind::Protocol,
                request_bytes,
                response_bytes: counters.sent_bytes,
                sse_events: counters.sent_events,
                sse_bytes: counters.sent_sse_bytes,
                duration_ms: elapsed_ms(started),
            },
        )
        .await;
}
