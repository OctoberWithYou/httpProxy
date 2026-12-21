//! TSE t73 supplementary probe (evidence-only, not a product/test change).
//!
//! Exercises the PUBLIC httpx-tunnel API through the real accept_tunnel <-> run_client_connection
//! duplex path with a real local SSE target:
//!  1) burst SSE (64 small events written at once): client may merge ready target frames into
//!     far fewer SSE_CHUNK wire frames; `target.sseEvents`/`target.sseBytes` must equal actual
//!     chunks/bytes delivered; simulated proxy `sse_event_ctx` per delivered chunk must make
//!     `sse.events` equal actual delivered chunks; reassembled bytes must equal target output.
//!  2) burst SSE 100 x ~1KB events (> maxChunkBytes 64KiB): chunks must be <= 64KiB, payload
//!     exact, metrics frame/byte counts equal actual delivered chunks/bytes (not raw target events).
//!  3) isolated/slow SSE events (first event, 600ms gap, second event): first chunk arrives
//!     immediately (does not wait for batching/timeout), gap is preserved, no added latency.
//!
//! Run: cargo run --offline --release --manifest-path docs/reviews/evidence/t73-wp05/probe/Cargo.toml

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use bytes::Bytes;
use futures_util::StreamExt;
use httpx_metrics::{Metrics, RequestMeta, SnapshotAux, SnapshotSet};
use httpx_proto::{Frame, FrameCodec, FrameHeader, FrameType, SseHead};
use httpx_tunnel::{
    accept_tunnel, perform_client_handshake, run_client_connection, OutboundRequest,
    TunnelAcceptConfig, TunnelResponse, TunnelSession, ZstdReader, ZstdWriter,
};
use httpx_types::{TargetScheme, TargetSpec, TunnelRuntimeConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const TOKEN: &str = "0123456789abcdef";
const MAX_CHUNK: usize = 65_536;

#[derive(Clone)]
struct Target {
    addr: SocketAddr,
    first_written_at: Arc<Mutex<Option<Instant>>>,
}

fn event_body(index: usize, pad: usize) -> Vec<u8> {
    // "data: <index> <pad x's>\n\n" — each call is one SSE event in the target stream.
    let mut line = format!("data: e{index:03} ").into_bytes();
    line.resize(line.len() + pad, b'x');
    line.extend_from_slice(b"\n\n");
    line
}

async fn start_target() -> Target {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind target");
    let addr = listener.local_addr().expect("target addr");
    let first_written_at = Arc::new(Mutex::new(None));
    let first_for_task = Arc::clone(&first_written_at);
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _peer)) = listener.accept().await else {
                break;
            };
            let first = Arc::clone(&first_for_task);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let mut req = Vec::new();
                loop {
                    let Ok(n) = stream.read(&mut buf).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    req.extend_from_slice(&buf[..n]);
                    if req.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let req_text = String::from_utf8_lossy(&req);
                let path = req_text
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
                if stream.write_all(head.as_bytes()).await.is_err() {
                    return;
                }
                let _ = stream.flush().await;
                match path.as_str() {
                    "/burst" => {
                        // 64 events, 24 payload bytes each; one write → target frames ready together.
                        let mut body = Vec::new();
                        for i in 0..64 {
                            body.extend_from_slice(&event_body(i, 8));
                        }
                        let _ = stream.write_all(&body).await;
                        let _ = stream.flush().await;
                    }
                    "/burst-large" => {
                        // 100 events × ~1011 bytes ≈ 101,100 bytes > 64KiB maxChunkBytes.
                        let mut body = Vec::new();
                        for i in 0..100 {
                            body.extend_from_slice(&event_body(i, 992));
                        }
                        // Write in several large slices back-to-back (no sleeps) to encourage
                        // multiple body frames while keeping them immediately ready.
                        for part in body.chunks(16_384) {
                            if stream.write_all(part).await.is_err() {
                                return;
                            }
                            let _ = stream.flush().await;
                            tokio::task::yield_now().await;
                        }
                    }
                    "/slow" => {
                        let first_event = b"data: first\n\n";
                        let second_event = b"data: second\n\n";
                        *first.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                        let _ = stream.write_all(first_event).await;
                        let _ = stream.flush().await;
                        // Long gap: a client that batches by waiting for more data/timer would
                        // delay the first event by ~600ms; immediate forwarding must not.
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        let _ = stream.write_all(second_event).await;
                        let _ = stream.flush().await;
                    }
                    _ => {
                        let _ = stream.write_all(b"data: fallback\n\n").await;
                        let _ = stream.flush().await;
                    }
                }
                let _ = stream.shutdown().await;
            });
        }
    });
    Target {
        addr,
        first_written_at,
    }
}

fn runtime_for(port: u16) -> TunnelRuntimeConfig {
    TunnelRuntimeConfig {
        instance_id: Uuid::new_v4(),
        tunnel_token: TOKEN.to_owned(),
        target: TargetSpec::new(TargetScheme::Http, "127.0.0.1", port, false),
        compression_level: 3,
        max_request_body_bytes: 1024,
        heartbeat_interval_seconds: 30,
        target_connect_timeout_ms: 2000,
        target_response_header_timeout_ms: 2000,
        target_tls_insecure: false,
    }
}

struct Tunnel {
    instance_id: Uuid,
    session: TunnelSession,
    shutdown: CancellationToken,
    client_task: JoinHandle<httpx_tunnel::ClientRunError>,
}

impl Tunnel {
    async fn finish(self) {
        self.shutdown.cancel();
        self.session.close();
        self.client_task.abort();
    }
}

async fn start_tunnel(target_port: u16, metrics: Arc<Metrics>) -> Tunnel {
    let runtime = runtime_for(target_port);
    let instance_id = runtime.instance_id;
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (client_io, server_io) = tokio::io::duplex(512 * 1024);
    let cancel = CancellationToken::new();
    let server_cfg = TunnelAcceptConfig {
        settings,
        metrics,
    };
    let server_task = tokio::spawn(async move {
        let peer: SocketAddr = "127.0.0.1:50001".parse().expect("peer addr");
        accept_tunnel(server_io, server_cfg, peer, cancel).await
    });
    let mut client_io = client_io;
    let auth_ok = perform_client_handshake(&mut client_io, TOKEN, "tse-probe")
        .await
        .expect("client handshake");
    let session = server_task
        .await
        .expect("server task join")
        .expect("accept_tunnel succeeds");
    let shutdown = CancellationToken::new();
    let client_task = tokio::spawn(run_client_connection(client_io, auth_ok, shutdown.clone()));
    Tunnel {
        instance_id,
        session,
        shutdown,
        client_task,
    }
}

fn outbound(path: &str) -> OutboundRequest {
    OutboundRequest {
        method: http::Method::GET,
        raw_target: path.to_owned(),
        headers: http::HeaderMap::new(),
        body: Bytes::new(),
    }
}

fn snapshot(metrics: &Metrics) -> SnapshotSet {
    metrics.build_snapshots(0, 1, &SnapshotAux::default())
}

fn total(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.totals.get(key).copied().unwrap_or(-1)
}

fn gauge(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.gauges.get(key).copied().unwrap_or(-1)
}

struct ProbeResult {
    name: &'static str,
    ok: bool,
    detail: String,
}

async fn run_sse_case(path: &str, expect_gap_ms: Option<u64>) -> ProbeResult {
    let target = start_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics)).await;
    let instance = tunnel.instance_id;
    let ip: IpAddr = "127.0.0.1".parse().expect("ip");
    let ctx = metrics.request_admitted(instance, &RequestMeta::new(ip, path, "GET"));
    let started = Instant::now();
    let response = tokio::time::timeout(Duration::from_secs(5), async {
        tunnel.session.request_with_ctx(outbound(path), ctx.clone()).await
    })
    .await;
    let response = match response {
        Ok(Ok(resp)) => resp,
        other => {
            tunnel.finish().await;
            return ProbeResult {
                name: if path == "/slow" { "slow-isolated-latency" } else if path == "/burst" { "burst-merge" } else { "burst-large-merge" },
                ok: false,
                detail: format!("request failed: {other:?}"),
            };
        }
    };
    let mut chunks = match response {
        TunnelResponse::Streaming { status, chunks, .. } => {
            if status != http::StatusCode::OK {
                tunnel.finish().await;
                return ProbeResult {
                    name: "sse",
                    ok: false,
                    detail: format!("unexpected status {status}"),
                };
            }
            chunks
        }
        other => {
            tunnel.finish().await;
            return ProbeResult {
                name: "sse",
                ok: false,
                detail: format!("expected Streaming response, got {other:?}"),
            };
        }
    };

    let mut chunk_sizes: Vec<usize> = Vec::new();
    let mut received = Vec::new();
    let mut first_chunk_at: Option<Instant> = None;
    let mut second_chunk_at: Option<Instant> = None;
    let mut target_first_at: Option<Instant> = None;
    loop {
        let next = tokio::time::timeout(Duration::from_secs(5), chunks.next()).await;
        let item = match next {
            Ok(item) => item,
            Err(_) => {
                tunnel.finish().await;
                return ProbeResult {
                    name: "sse",
                    ok: false,
                    detail: format!("chunk timeout after {} chunks", chunk_sizes.len()),
                };
            }
        };
        match item {
            Some(Ok(data)) => {
                let now = Instant::now();
                if first_chunk_at.is_none() {
                    first_chunk_at = Some(now);
                    target_first_at = *target.first_written_at.lock().unwrap_or_else(|e| e.into_inner());
                } else if second_chunk_at.is_none() {
                    second_chunk_at = Some(now);
                }
                // Simulate the proxy's per-delivered-chunk SSE metric call (WP-06 caller contract):
                // one call per delivered TunnelChunkStream item.
                metrics.sse_event_ctx(&ctx, data.len() as u64);
                chunk_sizes.push(data.len());
                received.extend_from_slice(&data);
            }
            Some(Err(err)) => {
                tunnel.finish().await;
                return ProbeResult {
                    name: "sse",
                    ok: false,
                    detail: format!("stream error: {err}"),
                };
            }
            None => break,
        }
    }
    let elapsed = started.elapsed();
    metrics.sse_completed_ctx(&ctx, elapsed);
    let snap = snapshot(&metrics);
    let target_events = total(&snap, "target.sseEvents");
    let target_bytes = total(&snap, "target.sseBytes");
    let sse_events = total(&snap, "sse.events");
    let sse_bytes = total(&snap, "sse.bytes");
    let in_flight = gauge(&snap, "target.inFlight");
    let target_failures = total(&snap, "target.failures");
    let requests_completed = total(&snap, "requests.completed");
    tunnel.finish().await;

    let chunk_count = chunk_sizes.len();
    let max_seen = chunk_sizes.iter().copied().max().unwrap_or(0);
    let mut failures = Vec::new();
    if received.len() != target_bytes as usize {
        failures.push(format!("received bytes {} != target.sseBytes {}", received.len(), target_bytes));
    }
    if target_events != chunk_count as i64 {
        failures.push(format!("target.sseEvents {} != delivered chunks {}", target_events, chunk_count));
    }
    if sse_events != chunk_count as i64 || sse_bytes != received.len() as i64 {
        failures.push(format!("simulated proxy sse.events/sse.bytes = {sse_events}/{sse_bytes}, expected {chunk_count}/{}", received.len()));
    }
    if in_flight != 0 || target_failures != 0 || requests_completed != 1 {
        failures.push(format!("gauges/counters inFlight={in_flight}, target.failures={target_failures}, requests.completed={requests_completed}"));
    }
    let mut extra = String::new();
    match path {
        "/burst" => {
            // 64 target SSE events written in one burst; expect far fewer actual SSE_CHUNK frames.
            let expected_bytes: usize = (0..64).map(|i| event_body(i, 8).len()).sum();
            if received.len() != expected_bytes {
                failures.push(format!("burst bytes {} != expected {}", received.len(), expected_bytes));
            }
            if !(1..64).contains(&chunk_count) {
                failures.push(format!("burst chunks {chunk_count} not in 1..64 (merge expected)"));
            }
            extra = format!("target_events=64 actual_chunks={chunk_count} max_chunk={max_seen}");
        }
        "/burst-large" => {
            let expected: Vec<u8> = (0..100).flat_map(|i| event_body(i, 992)).collect();
            if received != expected {
                failures.push(format!("burst-large reassembled bytes mismatch (got {}, expected {})", received.len(), expected.len()));
            }
            if max_seen > MAX_CHUNK {
                failures.push(format!("chunk {max_seen} exceeds maxChunkBytes {MAX_CHUNK}"));
            }
            if !(2..100).contains(&chunk_count) {
                failures.push(format!("burst-large chunks {chunk_count} not in 2..100 (merge/split expected)"));
            }
            extra = format!("target_events=100 target_bytes={} actual_chunks={chunk_count} max_chunk={max_seen}", expected.len());
        }
        "/slow" => {
            let expected = b"data: first\n\ndata: second\n\n";
            if received != expected {
                failures.push(format!("slow reassembled bytes mismatch (got {received:?})"));
            }
            let first_ms = match (target_first_at, first_chunk_at) {
                (Some(t0), Some(t1)) => Some(t1.saturating_duration_since(t0).as_millis() as u64),
                _ => None,
            };
            let gap_ms = match (first_chunk_at, second_chunk_at) {
                (Some(t1), Some(t2)) => Some(t2.saturating_duration_since(t1).as_millis() as u64),
                _ => None,
            };
            if chunk_count != 2 {
                failures.push(format!("slow expected 2 chunks, got {chunk_count}"));
            }
            match first_ms {
                Some(ms) if ms < 450 => {}
                other => failures.push(format!("slow first-chunk latency {:?}ms not <450ms (would indicate batching delay; target gap 600ms)", other)),
            }
            match gap_ms {
                Some(ms) if ms >= 400 && ms <= 2000 => {}
                other => failures.push(format!("slow inter-chunk gap {:?}ms not in 400..2000ms", other)),
            }
            extra = format!("first_chunk_latency_ms={first_ms:?} inter_chunk_gap_ms={gap_ms:?} target_delay_ms={}", expect_gap_ms.unwrap_or(0));
        }
        _ => {}
    }
    ProbeResult {
        name: if path == "/slow" { "slow-isolated-latency" } else if path == "/burst" { "burst-merge" } else { "burst-large-merge" },
        ok: failures.is_empty(),
        detail: format!(
            "{extra} bytes={} target.sseEvents={target_events} target.sseBytes={target_bytes} sse.events={sse_events} sse.bytes={sse_bytes} target.inFlight={in_flight} target.failures={target_failures} requests.completed={requests_completed}{}",
            received.len(),
            if failures.is_empty() { String::new() } else { format!(" FAILURES: {}", failures.join("; ")) }
        ),
    }
}

/// Raw HPX3 peer (using the public httpx-proto + ZstdReader/ZstdWriter, same wire as product)
/// sends exactly alternating 1B/2B SSE_CHUNK frames:
///  - 65,536 frames = 65,536 RLE runs (payload 98,304 B, far below 1 MiB window) must be accepted;
///  - the 65,537th frame exceeds MAX_PENDING_SSE_RUNS (65,536) -> tunnel.receive protocol error
///    + connection closed. This directly exercises the known RLE metadata resource limit.
async fn run_rle_alternating_case() -> ProbeResult {
    let name = "rle-alternating-1b-2b-cap";
    let target = start_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let runtime = runtime_for(target.addr.port());
    let instance = runtime.instance_id;
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (mut client_io, server_io) = tokio::io::duplex(1024 * 1024);
    let cancel = CancellationToken::new();
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50002".parse().expect("raw peer addr");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let auth_ok = perform_client_handshake(&mut client_io, TOKEN, "tse-rle-probe")
        .await
        .expect("raw handshake");
    let session = server_task
        .await
        .expect("server task join")
        .expect("accept_tunnel succeeds");
    let ip: IpAddr = "127.0.0.1".parse().expect("ip");
    let ctx = metrics.request_admitted(instance, &RequestMeta::new(ip, "/rle-alternating", "GET"));
    let session_for_task = session.clone();
    let request_task = tokio::spawn(async move {
        session_for_task
            .request_with_ctx(outbound("/rle-alternating"), ctx)
            .await
    });
    let (read_half, write_half) = tokio::io::split(client_io);
    let mut reader = ZstdReader::new(read_half);
    let mut writer = ZstdWriter::new(write_half, i32::from(auth_ok.compression_level));
    let codec = FrameCodec::post_auth(auth_ok.max_request_body_bytes).expect("post-auth codec");

    // Read frames until the server's REQUEST for our session is observed, to learn stream_id.
    let mut stream_id: Option<u32> = None;
    for _ in 0..8 {
        let mut hb = [0u8; 10];
        let read_h = tokio::time::timeout(Duration::from_secs(3), reader.read_exact(&mut hb)).await;
        let Ok(Ok(())) = read_h else {
            break;
        };
        let Ok(header) = FrameHeader::decode(&hb, codec.limits()) else {
            break;
        };
        let mut payload = vec![0u8; header.length as usize];
        if header.length > 0 && reader.read_exact(&mut payload).await.is_err() {
            break;
        }
        if header.typ == FrameType::Request {
            stream_id = Some(header.stream_id);
            break;
        }
    }
    let Some(sid) = stream_id else {
        session.close();
        return ProbeResult {
            name,
            ok: false,
            detail: "did not observe server REQUEST frame for raw stream".to_owned(),
        };
    };
    let head = SseHead {
        status: 200,
        headers: Vec::new(),
    }
    .encode()
    .expect("encode SSE_HEAD");
    let head_frame = codec
        .encode_frame(&Frame::new(FrameType::SseHead, 0, sid, head))
        .expect("encode SSE_HEAD frame");
    if writer.write_frame(&head_frame).await.is_err() {
        session.close();
        return ProbeResult {
            name,
            ok: false,
            detail: "failed to write SSE_HEAD".to_owned(),
        };
    }
    let response = tokio::time::timeout(Duration::from_secs(3), request_task).await;
    let Ok(Ok(Ok(TunnelResponse::Streaming { chunks, .. }))) = response else {
        session.close();
        return ProbeResult {
            name,
            ok: false,
            detail: "request_with_ctx did not return Streaming after SSE_HEAD".to_owned(),
        };
    };
    let _chunks = chunks; // keep stream alive; do not consume (acceptance relies on payload window)

    // Baseline payloadIn after SSE_HEAD (includes REQUEST/SSE_HEAD frame payloads).
    let baseline_pin = total(&snapshot(&metrics), "tunnel.payloadIn");
    let one = codec
        .encode_frame(&Frame::new(FrameType::SseChunk, 0, sid, Bytes::from_static(&[0xAB])))
        .expect("encode 1B SSE_CHUNK");
    let two = codec
        .encode_frame(&Frame::new(FrameType::SseChunk, 0, sid, Bytes::from_static(&[0xCD, 0xEF])))
        .expect("encode 2B SSE_CHUNK");
    let pairs = 65_536usize / 2;
    let mut batch = Vec::with_capacity(one.len() * pairs + two.len() * pairs);
    for _ in 0..pairs {
        batch.extend_from_slice(&one);
        batch.extend_from_slice(&two);
    }
    // 65,536 frames: alternating 1B,2B → 65,536 runs; payload 98,304 B (<< 1 MiB window).
    if writer.write_frame(&batch).await.is_err() {
        session.close();
        return ProbeResult {
            name,
            ok: false,
            detail: "failed to write 65,536 alternating SSE_CHUNK frames".to_owned(),
        };
    }
    let expected_payload = 65_536usize / 2 * (1 + 2); // 98,304
    let start = Instant::now();
    let mut processed = false;
    loop {
        let snap = snapshot(&metrics);
        let pin = snap.global.totals.get("tunnel.payloadIn").copied().unwrap_or(0);
        if pin >= baseline_pin + expected_payload as i64 {
            processed = true;
            break;
        }
        if session.is_closed() || start.elapsed() > Duration::from_secs(5) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let snap_at_cap = snapshot(&metrics);
    let pin_at_cap = snap_at_cap.global.totals.get("tunnel.payloadIn").copied().unwrap_or(-1) - baseline_pin;
    let err_at_cap = snap_at_cap.global.errors_by_category.get("tunnel.receive").copied().unwrap_or(0);
    let closed_at_cap = session.is_closed();
    let inflight_at_cap = snap_at_cap.global.gauges.get("target.inFlight").copied().unwrap_or(-1);

    // 65,537th frame (1B; previous frame was 2B) would need run #65,537 → must be rejected.
    let _ = writer.write_frame(&one).await;
    let mut closed_after_extra = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(3) {
        if session.is_closed() {
            closed_after_extra = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    let snap_after_extra = snapshot(&metrics);
    let err_after_extra = snap_after_extra.global.errors_by_category.get("tunnel.receive").copied().unwrap_or(0);
    let active_after_extra = snap_after_extra.global.gauges.get("tunnel.active").copied().unwrap_or(-1);
    session.close();

    let mut failures = Vec::new();
    if !processed || pin_at_cap != expected_payload as i64 {
        failures.push(format!("first 65,536 frames not fully processed: processed={processed} payloadIn delta={pin_at_cap}, expected {expected_payload}"));
    }
    if err_at_cap != 0 || closed_at_cap {
        failures.push(format!("cap boundary too early: errors.receive={err_at_cap}, closed={closed_at_cap}"));
    }
    if !closed_after_extra || err_after_extra < 1 {
        failures.push(format!("65,537th alternating frame did not trigger protocol error/close: closed={closed_after_extra}, errors.receive={err_after_extra}"));
    }
    if active_after_extra != 0 {
        failures.push(format!("tunnel.active after protocol close = {active_after_extra}, expected 0"));
    }
    ProbeResult {
        name,
        ok: failures.is_empty(),
        detail: format!(
            "accepted_frames=65536 runs=65536 alternating=1B,2B payload_bytes={pin_at_cap} (<1MiB window 1048576) errors.receive_at_cap={err_at_cap} closed_at_cap={closed_at_cap} target.inFlight_at_cap={inflight_at_cap}; next_1B_frame_closed={closed_after_extra} errors.receive_after={err_after_extra} tunnel.active_after={active_after_extra} supported_window_cap_frames=699051 (would exceed payload window after ~699k alternating frames){}{}",
            if failures.is_empty() { "" } else { " FAILURES: " }, failures.join("; ")
        ),
    }
}

#[tokio::main]
async fn main() {
    let results = vec![
        run_sse_case("/burst", None).await,
        run_sse_case("/burst-large", None).await,
        run_sse_case("/slow", Some(600)).await,
        run_rle_alternating_case().await,
    ];
    let mut all_ok = true;
    for r in &results {
        if !r.ok {
            all_ok = false;
        }
        println!("{} {} :: {}", if r.ok { "PASS" } else { "FAIL" }, r.name, r.detail);
    }
    println!("SUMMARY {} total={} passed={} failed={}", if all_ok { "OK" } else { "FAILED" }, results.len(), results.iter().filter(|r| r.ok).count(), results.iter().filter(|r| !r.ok).count());
    if !all_ok {
        std::process::exit(1);
    }
}
