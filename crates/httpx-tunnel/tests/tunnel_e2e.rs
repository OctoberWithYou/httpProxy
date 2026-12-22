//! `httpx-tunnel` 端到端集成测试（WP-05）：真实 `accept_tunnel` ↔ `run_client_connection`
//! 经 `tokio::io::duplex` 内存流（zstd 双向流）对话，客户端经 `TargetForwarder` 访问本机
//! mock HTTP/SSE 目标服务。覆盖握手令牌拒绝、缓冲响应/多帧/raw 路径保真、SSE 逐块流、
//! 目标错误/超时映射、并发乱序、metrics `RequestCtx` 归属与异常取消回收。

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use bytes::Bytes;
use futures_util::future::join_all;
use futures_util::StreamExt;
use httpx_metrics::{Metrics, RequestMeta, SnapshotAux, SnapshotSet};
use httpx_proto::{
    ErrorKind, Frame, FrameCodec, FrameHeader, FrameType, RejectCode, RequestMsg, ResponseFirst,
    ServerAuthOk, ServerReject, SseHead, TargetOutcome as ProtoTargetOutcome, TargetResultMsg,
    WindowUpdate,
};
use httpx_tunnel::{
    accept_tunnel, perform_client_handshake, run_client_connection, ClientHandshakeError,
    ClientRunError, OutboundRequest, TargetForwarder, TunnelAcceptConfig, TunnelReject,
    TunnelRequestError, TunnelResponse, TunnelSession, ZstdReader, ZstdWriter,
};
use httpx_types::{TargetScheme, TargetSpec, TunnelRuntimeConfig};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

const TOKEN: &str = "0123456789abcdef";

fn runtime_for(port: u16) -> TunnelRuntimeConfig {
    TunnelRuntimeConfig {
        instance_id: uuid::Uuid::new_v4(),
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

// ───────────────────────────── mock 目标 HTTP 服务器 ─────────────────────────────

#[derive(Debug, Clone)]
struct CapturedRequest {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

struct MockTarget {
    addr: SocketAddr,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    completed_order: Arc<Mutex<Vec<String>>>,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl Drop for MockTarget {
    fn drop(&mut self) {
        self.shutdown.cancel();
        self.task.abort();
    }
}

fn pattern(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    let mut out = Vec::with_capacity(len);
    for _ in 0..len {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        out.push((state >> 33) as u8);
    }
    out
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn start_mock_target() -> MockTarget {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock target");
    let addr = listener.local_addr().expect("mock target addr");
    let captured = Arc::new(Mutex::new(Vec::new()));
    let completed_order = Arc::new(Mutex::new(Vec::new()));
    let shutdown = CancellationToken::new();
    let captured_task = Arc::clone(&captured);
    let order_task = Arc::clone(&completed_order);
    let cancel_task = shutdown.clone();
    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_task.cancelled() => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else { break; };
                    let captured_conn = Arc::clone(&captured_task);
                    let order_conn = Arc::clone(&order_task);
                    tokio::spawn(async move {
                        let _ = handle_mock_connection(stream, captured_conn, order_conn).await;
                    });
                }
            }
        }
    });
    MockTarget {
        addr,
        captured,
        completed_order,
        shutdown,
        task,
    }
}

async fn handle_mock_connection<S: AsyncRead + AsyncWrite + Unpin>(
    mut stream: S,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    completed_order: Arc<Mutex<Vec<String>>>,
) -> std::io::Result<()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        if let Some(position) = find_subslice(&buffer, b"\r\n\r\n") {
            break position;
        }
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let mut body = buffer[header_end + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split(' ');
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    let mut content_length = 0usize;
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            let name = name.trim().to_ascii_lowercase();
            let value = value.trim().to_owned();
            if name == "content-length" {
                content_length = value.parse().unwrap_or(0);
            }
            headers.push((name, value));
        }
    }
    while body.len() < content_length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let record = CapturedRequest {
        method: method.clone(),
        target: target.clone(),
        headers,
        body: body.clone(),
    };
    captured
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .push(record);

    if target == "/huge-headers" || target == "/huge-headers-sse" {
        // 目标响应头块 >65,535B（HPX3 ResponseFirst/SseHead 头块编码上限）：hyper HTTP/1.1
        // 客户端可接受，但客户端无法编码为隧道响应帧 —— 用于 F-03 单流编码失败恢复回归。
        let sse = target.ends_with("-sse");
        let mut head = if sse {
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n".to_owned()
        } else {
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n"
                .to_owned()
        };
        for index in 0..64u32 {
            head.push_str(&format!("X-Huge-{index:02}: {}\r\n", "a".repeat(1100)));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).await?;
        stream.flush().await?;
        if sse {
            stream.write_all(b"data: huge-header-event\n\n").await?;
        } else {
            stream.write_all(b"ok").await?;
        }
        stream.flush().await?;
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if target == "/slow" {
        tokio::time::sleep(Duration::from_millis(450)).await;
        return write_mock_response(
            &mut stream,
            "200 OK",
            &[("Content-Type", "text/plain")],
            b"slow",
        )
        .await;
    }
    if target == "/sse-big" {
        let head =
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        stream.flush().await?;
        let payload = pattern(65_536, 77);
        for _ in 0..24 {
            if stream.write_all(&payload).await.is_err() || stream.flush().await.is_err() {
                return Ok(());
            }
        }
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if target == "/sse" {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        stream.flush().await?;
        for index in 0..6u32 {
            let event = format!("data: {index}\n\n");
            stream.write_all(event.as_bytes()).await?;
            stream.flush().await?;
            tokio::time::sleep(Duration::from_millis(12)).await;
        }
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if target == "/big" {
        let body = pattern(160_000, 41);
        return write_mock_response(
            &mut stream,
            "200 OK",
            &[("Content-Type", "application/octet-stream")],
            &body,
        )
        .await;
    }
    if target == "/interrupt" {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 100\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(b"only-ten-b").await?;
        stream.flush().await?;
        tokio::time::sleep(Duration::from_millis(30)).await;
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if let Some(rest) = target.strip_prefix("/delay/") {
        let millis: u64 = rest.parse().unwrap_or(0);
        tokio::time::sleep(Duration::from_millis(millis)).await;
        completed_order
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(target.clone());
        let body = format!("delayed:{target}");
        return write_mock_response(
            &mut stream,
            "200 OK",
            &[("Content-Type", "text/plain")],
            body.as_bytes(),
        )
        .await;
    }
    let response_body = if body.is_empty() {
        format!("{method} {target}").into_bytes()
    } else {
        body
    };
    write_mock_response(
        &mut stream,
        "200 OK",
        &[
            ("Content-Type", "text/plain"),
            ("X-Mock", "yes"),
            ("X-Multi", "one"),
            ("X-Multi", "two"),
        ],
        &response_body,
    )
    .await
}

async fn write_mock_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    status: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> std::io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body).await?;
    stream.flush().await?;
    let _ = stream.shutdown().await;
    Ok(())
}

// ───────────────────────────── 隧道测试夹具 ─────────────────────────────

struct TunnelHandle {
    instance_id: uuid::Uuid,
    session: TunnelSession,
    shutdown: CancellationToken,
    client_task: JoinHandle<ClientRunError>,
}

impl Drop for TunnelHandle {
    fn drop(&mut self) {
        self.shutdown.cancel();
        self.session.close();
        self.client_task.abort();
    }
}

async fn start_tunnel(
    target_port: u16,
    metrics: Arc<Metrics>,
    tune: impl FnOnce(&mut TunnelRuntimeConfig),
) -> TunnelHandle {
    let mut runtime = runtime_for(target_port);
    tune(&mut runtime);
    let instance_id = runtime.instance_id;
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (client_io, server_io) = tokio::io::duplex(512 * 1024);
    let cancel = CancellationToken::new();
    let server_cfg = TunnelAcceptConfig {
        settings: Arc::clone(&settings),
        metrics: Arc::clone(&metrics),
    };
    let server_cancel = cancel.clone();
    let server_task = tokio::spawn(async move {
        let peer: SocketAddr = "127.0.0.1:50000".parse().expect("peer addr");
        accept_tunnel(server_io, server_cfg, peer, server_cancel).await
    });
    let mut client_io = client_io;
    let auth_ok = perform_client_handshake(&mut client_io, TOKEN, "qa-client")
        .await
        .expect("client handshake succeeds");
    let session = server_task
        .await
        .expect("server task join")
        .expect("accept_tunnel succeeds");
    let shutdown = CancellationToken::new();
    let client_task = tokio::spawn(run_client_connection(client_io, auth_ok, shutdown.clone()));
    TunnelHandle {
        instance_id,
        session,
        shutdown,
        client_task,
    }
}

fn request(method: &str, target: &str, headers: &[(&str, &str)], body: &[u8]) -> OutboundRequest {
    let mut header_map = http::HeaderMap::new();
    for (name, value) in headers {
        header_map.append(
            http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
            http::HeaderValue::from_str(value).expect("header value"),
        );
    }
    OutboundRequest {
        method: http::Method::from_bytes(method.as_bytes()).expect("method"),
        raw_target: target.to_owned(),
        headers: header_map,
        body: bytes::Bytes::copy_from_slice(body),
    }
}

fn snapshot(metrics: &Metrics) -> SnapshotSet {
    metrics.build_snapshots(0, 1, &SnapshotAux::default())
}

// ───────────────────────────── 测试 ─────────────────────────────

#[tokio::test]
async fn handshake_wrong_token_is_rejected_with_auth_failed() {
    let target = start_mock_target().await;
    let runtime = runtime_for(target.addr.port());
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (mut client_io, server_io) = tokio::io::duplex(16 * 1024);
    let cancel = CancellationToken::new();
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings,
            metrics: Arc::new(Metrics::disabled()),
        };
        let peer: SocketAddr = "127.0.0.1:50001".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let client_result = perform_client_handshake(&mut client_io, "wrong-token-0000", "qa").await;
    match client_result {
        Err(ClientHandshakeError::Rejected { code, .. }) => {
            assert_eq!(code, RejectCode::AuthFailed);
        }
        other => panic!("expected AUTH_FAILED rejection, got {other:?}"),
    }
    let server_result = server_task.await.expect("server join");
    assert!(matches!(server_result, Err(TunnelReject::AuthFailed)));
}

#[tokio::test]
async fn buffered_roundtrip_preserves_raw_target_headers_body_and_big_multiframe_body() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;

    let raw_target = "/echo/%2F..//keep?x=1&y=%2f&empty=";
    let req = request(
        "POST",
        raw_target,
        &[
            ("x-custom", "one"),
            ("x-custom", "two"),
            ("X-Mixed-Case", "Value"),
        ],
        b"hello through the tunnel",
    );
    let response = tunnel
        .session
        .request(req)
        .await
        .expect("buffered response");
    match response {
        TunnelResponse::Buffered {
            status,
            headers,
            body,
        } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.as_ref(), b"hello through the tunnel");
            let multi: Vec<&str> = headers
                .get_all("x-multi")
                .iter()
                .map(|value| value.to_str().expect("ascii header"))
                .collect();
            assert_eq!(multi, vec!["one", "two"]);
            assert_eq!(
                headers.get("x-mock").and_then(|v| v.to_str().ok()),
                Some("yes")
            );
        }
        other => panic!("expected Buffered response, got {other:?}"),
    }
    {
        let captured = target.captured.lock().unwrap_or_else(|p| p.into_inner());
        let first = captured.first().expect("mock target captured request");
        assert_eq!(first.method, "POST");
        assert_eq!(
            first.target, raw_target,
            "raw request-target must be preserved verbatim"
        );
        assert_eq!(first.body, b"hello through the tunnel");
        let customs: Vec<&str> = first
            .headers
            .iter()
            .filter(|(name, _)| name == "x-custom")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(
            customs,
            vec!["one", "two"],
            "multi-value request header preserved"
        );
        assert!(first.headers.iter().any(|(name, _)| name == "x-mixed-case"));
        let host = first
            .headers
            .iter()
            .find(|(name, _)| name == "host")
            .map(|(_, value)| value.as_str());
        assert_eq!(
            host,
            Some(format!("127.0.0.1:{}", target.addr.port()).as_str())
        );
        assert!(
            first
                .headers
                .iter()
                .all(|(name, _)| name != "accept-encoding"),
            "forwarder must not add Accept-Encoding"
        );
    }

    // 160000 字节普通响应：首帧含前缀 + 后续 ≤65536 字节 RESPONSE 帧 + WINDOW_UPDATE。
    let big = tunnel
        .session
        .request(request("GET", "/big", &[], &[]))
        .await
        .expect("big response");
    match big {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.len(), 160_000);
            assert_eq!(body.as_ref(), pattern(160_000, 41).as_slice());
        }
        other => panic!("expected Buffered big response, got {other:?}"),
    }

    let snap = snapshot(&metrics);
    assert_eq!(
        snap.global
            .totals
            .get("target.requests")
            .copied()
            .unwrap_or(0),
        0,
        "plain request() has no RequestCtx and must not record target metrics"
    );
    assert_eq!(
        snap.global
            .gauges
            .get("target.inFlight")
            .copied()
            .unwrap_or(0),
        0
    );
    let packets_out = &snap.global.tunnel.packets_out_by_type;
    let packets_in = &snap.global.tunnel.packets_in_by_type;
    assert!(packets_out.get("REQUEST").copied().unwrap_or(0) >= 2);
    // 普通响应：首帧 1 个 RESPONSE；160000 字节体 = 首帧 65536 + 65536 + 28928 → RESPONSE 共 4 帧。
    assert!(packets_in.get("RESPONSE").copied().unwrap_or(0) >= 4);
    // WINDOW_UPDATE 信用可由 writer 合并累计补发（protocol §8.2 允许）：至少一条归还帧。
    assert!(packets_out.get("WINDOW_UPDATE").copied().unwrap_or(0) >= 1);
    // 2 个 REQUEST + ≥1 条合并的 WINDOW_UPDATE 出站帧。
    assert!(
        snap.global
            .totals
            .get("tunnel.packetsOut")
            .copied()
            .unwrap_or(0)
            >= 3
    );
    assert!(
        snap.global
            .totals
            .get("tunnel.bytesOut")
            .copied()
            .unwrap_or(0)
            > 0
    );
    assert!(snap.global.totals.get("tunnel.opens").copied().unwrap_or(0) >= 1);
}

#[tokio::test]
async fn sse_stream_roundtrip_yields_chunks() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::disabled());
    let tunnel = start_tunnel(target.addr.port(), metrics, |_| {}).await;
    let response = tunnel
        .session
        .request(request("GET", "/sse", &[], &[]))
        .await
        .expect("SSE response");
    match response {
        TunnelResponse::Streaming {
            status,
            headers,
            mut chunks,
        } => {
            assert_eq!(status, http::StatusCode::OK);
            let content_type = headers
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            assert!(content_type.contains("text/event-stream"));
            let mut received = Vec::new();
            let mut count = 0usize;
            loop {
                let next = tokio::time::timeout(Duration::from_secs(5), chunks.next())
                    .await
                    .expect("SSE chunk timeout");
                match next {
                    Some(Ok(data)) => {
                        count += 1;
                        received.extend_from_slice(&data);
                    }
                    Some(Err(err)) => panic!("unexpected SSE stream error: {err}"),
                    None => break,
                }
            }
            assert!(count >= 2, "expected multiple SSE chunks, got {count}");
            let expected: Vec<u8> = (0..6u32)
                .flat_map(|index| format!("data: {index}\n\n").into_bytes())
                .collect();
            assert_eq!(received, expected);
        }
        other => panic!("expected Streaming response, got {other:?}"),
    }
}

#[tokio::test]
async fn target_timeout_unreachable_and_interrupted_body_map_to_request_errors() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::disabled());

    // 响应头超时：mock /slow 450ms，AUTH_OK 下发 targetResponseHeaderTimeoutMs=150。
    let timeout_tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |rt| {
        rt.target_response_header_timeout_ms = 150;
    })
    .await;
    let err = timeout_tunnel
        .session
        .request(request("GET", "/slow", &[], &[]))
        .await
        .expect_err("slow response must trigger ResponseTimeout");
    assert_eq!(err, TunnelRequestError::TargetResponseTimeout);

    // 普通响应体中途截断：Content-Length=100 只发送 10 字节后关闭 → 已发头后目标失败。
    let interrupt_tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;
    let err = interrupt_tunnel
        .session
        .request(request("GET", "/interrupt", &[], &[]))
        .await
        .expect_err("interrupted body must fail after headers");
    assert_eq!(err, TunnelRequestError::TargetFailedAfterHeaders);

    // 目标端口不可达（绑定后立即释放端口）：ConnectTimeout 或 Unreachable 均属连接失败；这里
    // 期望 TargetUnreachable（本机拒绝连接立即返回）。
    let closed_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind temp port");
    let closed_port = closed_listener.local_addr().expect("addr").port();
    drop(closed_listener);
    let unreachable_tunnel = start_tunnel(closed_port, Arc::clone(&metrics), |rt| {
        rt.target_connect_timeout_ms = 5000
    })
    .await;
    let err = unreachable_tunnel
        .session
        .request(request("GET", "/x", &[], &[]))
        .await
        .expect_err("closed target port must fail");
    assert!(
        matches!(
            err,
            TunnelRequestError::TargetUnreachable | TunnelRequestError::TargetConnectTimeout
        ),
        "closed target port must map to connection failure, got {err:?}"
    );
}

#[tokio::test]
async fn concurrent_requests_complete_out_of_order_with_matching_bodies() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::disabled());
    let tunnel = start_tunnel(target.addr.port(), metrics, |_| {}).await;
    let delays = [180u64, 20, 120, 10, 80, 30];
    let futures = delays.into_iter().map(|delay| {
        let session = tunnel.session.clone();
        async move {
            let path = format!("/delay/{delay}");
            let response = session
                .request(request("GET", &path, &[], &[]))
                .await
                .unwrap_or_else(|err| panic!("request {path} failed: {err}"));
            match response {
                TunnelResponse::Buffered { status, body, .. } => {
                    assert_eq!(status, http::StatusCode::OK);
                    assert_eq!(body.as_ref(), format!("delayed:{path}").as_bytes());
                }
                other => panic!("unexpected response for {path}: {other:?}"),
            }
        }
    });
    join_all(futures).await;
    let order = target
        .completed_order
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    assert_eq!(order.len(), 6);
    assert_eq!(
        order[0], "/delay/10",
        "fastest request should complete first: {order:?}"
    );
    assert_eq!(
        order[5], "/delay/180",
        "slowest request should complete last: {order:?}"
    );
}

#[tokio::test]
async fn metrics_request_ctx_attributes_target_results_and_consumes_error_credit() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;
    let instance = tunnel.instance_id;
    let ip = "127.0.0.1".parse::<std::net::IpAddr>().expect("ip");

    // 1) 正常 Buffered 请求：admit(ctx) → request_with_ctx → target_outcome_ctx 先于返回/终态。
    let ctx_ok = metrics.request_admitted(instance, &RequestMeta::new(ip, "/ok", "GET"));
    let response = tunnel
        .session
        .request_with_ctx(request("GET", "/ok", &[], &[]), ctx_ok.clone())
        .await
        .expect("normal tracked response");
    let response_len = match response {
        TunnelResponse::Buffered { body, .. } => body.len() as u64,
        other => panic!("expected Buffered, got {other:?}"),
    };
    let mid = snapshot(&metrics);
    assert_eq!(
        mid.global
            .totals
            .get("target.requests")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        mid.global
            .totals
            .get("target.responseBytes")
            .copied()
            .unwrap_or(0),
        response_len as i64
    );
    assert_eq!(
        mid.global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        mid.global
            .gauges
            .get("target.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );
    assert_eq!(
        mid.global.totals.get("tunnel.opens").copied().unwrap_or(0),
        1
    );
    assert!(
        mid.global
            .tunnel
            .packets_out_by_type
            .get("REQUEST")
            .copied()
            .unwrap_or(0)
            >= 1
    );
    assert!(
        mid.global
            .tunnel
            .packets_in_by_type
            .get("TARGET_RESULT")
            .copied()
            .unwrap_or(0)
            >= 1
    );
    // 代理随后调终态：同一 ctx 恰好一次。
    metrics.request_completed_ctx(&ctx_ok, 200, response_len, Duration::from_millis(2));
    let after_ok = snapshot(&metrics);
    let instance_snap = after_ok
        .per_instance
        .get(&instance)
        .expect("instance snapshot exists");
    assert_eq!(
        instance_snap
            .totals
            .get("http.requests")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        instance_snap
            .totals
            .get("requests.completed")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        instance_snap
            .totals
            .get("requests.failed")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        after_ok
            .global
            .gauges
            .get("requests.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );

    // 2) 目标已发头后中断：TARGET_RESULT(Aborted) → target_outcome_ctx 计 errors.target=1 并登记
    //    credit；proxy 的 request_failed_ctx("target") 必须消费 credit，不重复计全局/per-IP/path errors。
    let ctx_fail = metrics.request_admitted(instance, &RequestMeta::new(ip, "/interrupt", "GET"));
    let err = tunnel
        .session
        .request_with_ctx(request("GET", "/interrupt", &[], &[]), ctx_fail.clone())
        .await
        .expect_err("interrupted target body must fail");
    assert_eq!(err, TunnelRequestError::TargetFailedAfterHeaders);
    let before_terminal = snapshot(&metrics);
    assert_eq!(
        before_terminal
            .global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        1,
        "target_outcome_ctx(Aborted) must be recorded before request_with_ctx returns Err"
    );
    assert_eq!(
        before_terminal
            .global
            .errors_by_category
            .get("target")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        before_terminal
            .global
            .gauges
            .get("target.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );
    metrics.request_failed_ctx(&ctx_fail, Some(502), "target", Duration::from_millis(3));
    let after_fail = snapshot(&metrics);
    assert_eq!(
        after_fail
            .global
            .errors_by_category
            .get("target")
            .copied()
            .unwrap_or(0),
        1,
        "request_failed_ctx('target') must consume target error credit (count exactly once)"
    );
    let instance_snap = after_fail
        .per_instance
        .get(&instance)
        .expect("instance snapshot exists");
    assert_eq!(
        instance_snap
            .totals
            .get("requests.failed")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        instance_snap
            .totals
            .get("requests.completed")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        after_fail
            .global
            .gauges
            .get("requests.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );
    // per-IP / per-path errors 同样只计一次（目标失败由 target_outcome_ctx 归属，终态消费 credit）。
    let ip_errors: i64 = after_fail.global.ips.iter().map(|row| row.errors).sum();
    assert_eq!(
        ip_errors, 1,
        "per-IP target errors must be counted exactly once"
    );
    let path_errors: i64 = after_fail.global.paths.iter().map(|row| row.errors).sum();
    assert_eq!(
        path_errors, 1,
        "per-path target errors must be counted exactly once"
    );

    // 3) 下游 Drop 未完成请求：RequestGuard 发送 ABORT(DOWNSTREAM_CLOSED)，tunnel 在无
    //    TARGET_RESULT 的异常路径补 target_outcome_ctx(Cancelled)：target.inFlight 归零且不加错误。
    let ctx_drop = metrics.request_admitted(instance, &RequestMeta::new(ip, "/delay/400", "GET"));
    let session_for_drop = tunnel.session.clone();
    let dropped = tokio::spawn(async move {
        let _ = session_for_drop
            .request_with_ctx(request("GET", "/delay/400", &[], &[]), ctx_drop.clone())
            .await;
    });
    // 等待 REQUEST 真正写出（target_dispatched → target.requests=3, inFlight=1）。
    let mut dispatched = false;
    for _ in 0..200 {
        let snap = snapshot(&metrics);
        if snap
            .global
            .totals
            .get("target.requests")
            .copied()
            .unwrap_or(0)
            >= 3
            && snap
                .global
                .gauges
                .get("target.inFlight")
                .copied()
                .unwrap_or(0)
                >= 1
        {
            dispatched = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        dispatched,
        "dropped request must have been dispatched first"
    );
    dropped.abort();
    let _ = dropped.await;
    let mut reaped = false;
    for _ in 0..200 {
        let snap = snapshot(&metrics);
        if snap
            .global
            .gauges
            .get("target.inFlight")
            .copied()
            .unwrap_or(-1)
            == 0
        {
            reaped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        reaped,
        "tunnel must synthesize Cancelled outcome to clear target.inFlight on drop"
    );
    let after_drop = snapshot(&metrics);
    assert_eq!(
        after_drop
            .global
            .errors_by_category
            .get("target")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        after_drop
            .global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        after_drop
            .global
            .totals
            .get("target.requests")
            .copied()
            .unwrap_or(0),
        3
    );
}

#[tokio::test]
async fn target_forwarder_directly_maps_bad_request_and_timeouts() {
    // 直接验证 TargetForwarder 的错误分类（不经过隧道），并与 AbortCode/ErrorKind 映射对齐。
    let target = start_mock_target().await;
    let forwarder = TargetForwarder::new(
        TargetSpec::new(TargetScheme::Http, "127.0.0.1", target.addr.port(), false),
        Duration::from_millis(2000),
        Duration::from_millis(100),
    )
    .expect("forwarder");
    let slow = RequestMsg {
        method: "GET".to_owned(),
        raw_target: bytes::Bytes::from_static(b"/slow"),
        headers: Vec::new(),
        body: bytes::Bytes::new(),
    };
    let err = forwarder
        .forward(&slow)
        .await
        .expect_err("slow headers must time out");
    assert_eq!(
        err.abort_code(),
        httpx_proto::AbortCode::TargetResponseTimeout
    );
    assert_eq!(err.error_kind(), ErrorKind::ResponseTimeout);

    let bad = RequestMsg {
        method: "GET".to_owned(),
        raw_target: bytes::Bytes::from_static(b"/bad path with spaces"),
        headers: Vec::new(),
        body: bytes::Bytes::new(),
    };
    let err = forwarder
        .forward(&bad)
        .await
        .expect_err("invalid URI must fail locally");
    assert_eq!(err.abort_code(), httpx_proto::AbortCode::RequestInvalid);
    assert_eq!(err.error_kind(), ErrorKind::None);
}

#[tokio::test]
async fn disabled_metrics_and_untracked_ctx_produce_no_metrics() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::disabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;
    let ip = "127.0.0.1".parse::<std::net::IpAddr>().expect("ip");
    let ctx = metrics.request_admitted(
        tunnel.instance_id,
        &RequestMeta::new(ip, "/disabled", "GET"),
    );
    assert!(
        !ctx.is_tracked(),
        "disabled metrics must hand out untracked ctx"
    );
    let response = tunnel
        .session
        .request_with_ctx(request("GET", "/disabled?ok=1", &[], &[]), ctx.clone())
        .await
        .expect("untracked ctx request behaves like request()");
    let len = match response {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            body.len() as u64
        }
        other => panic!("unexpected response: {other:?}"),
    };
    metrics.request_completed_ctx(&ctx, 200, len, Duration::from_millis(1));
    let snap = snapshot(&metrics);
    for key in [
        "tunnel.opens",
        "tunnel.packetsOut",
        "tunnel.bytesOut",
        "target.requests",
        "http.requests",
        "requests.completed",
    ] {
        assert_eq!(
            snap.global.totals.get(key).copied().unwrap_or(0),
            0,
            "disabled metrics must not record {key}"
        );
    }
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
            .gauges
            .get("tunnel.active")
            .copied()
            .unwrap_or(0),
        0
    );
}

#[tokio::test]
async fn eight_mib_request_and_response_roundtrip_across_credit_window() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |rt| {
        rt.max_request_body_bytes = 8 * 1024 * 1024;
        rt.compression_level = 3;
    })
    .await;
    let payload = pattern(8 * 1024 * 1024, 1234);
    let response = tokio::time::timeout(
        Duration::from_secs(30),
        tunnel
            .session
            .request(request("POST", "/echo?size=8m", &[], &payload)),
    )
    .await
    .expect("8 MiB roundtrip must finish in time")
    .expect("8 MiB request/response succeeds");
    match response {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.len(), payload.len());
            assert_eq!(
                body.as_ref(),
                payload.as_slice(),
                "8 MiB random payload must roundtrip byte-for-byte"
            );
        }
        other => panic!("expected Buffered 8 MiB response, got {other:?}"),
    }
    {
        let captured = target.captured.lock().unwrap_or_else(|p| p.into_inner());
        let first = captured.first().expect("target captured 8 MiB request");
        assert_eq!(first.method, "POST");
        assert_eq!(first.target, "/echo?size=8m");
        assert_eq!(first.body.len(), payload.len());
        assert_eq!(first.body, payload);
        let content_length = first
            .headers
            .iter()
            .find(|(name, _)| name == "content-length")
            .map(|(_, value)| value.as_str());
        let expected_length = (8 * 1024 * 1024).to_string();
        assert_eq!(content_length, Some(expected_length.as_str()));
    }
    // 8 MiB 远超 1 MiB 窗口：必须发生多轮 WINDOW_UPDATE 才能完成。
    let snap = snapshot(&metrics);
    assert!(
        snap.global
            .tunnel
            .packets_in_by_type
            .get("RESPONSE")
            .copied()
            .unwrap_or(0)
            >= 128,
        "8 MiB response must arrive as 128 RESPONSE frames"
    );
    // WINDOW_UPDATE 可按流合并累计（protocol §8.2）：8 MiB 响应期间信用多轮归还，但出站
    // WINDOW_UPDATE 帧数取决于 writer 调度/合并，不再要求等于 RESPONSE 帧数；功能上的逐字节
    // 一致已证明信用循环完整。精确总额归还由 raw 客户端回归测试逐 increment 求和验证。
    assert!(
        snap.global
            .tunnel
            .packets_out_by_type
            .get("WINDOW_UPDATE")
            .copied()
            .unwrap_or(0)
            >= 1,
        "server must return RESPONSE credit (merged WINDOW_UPDATE) for an 8 MiB response"
    );
}

#[tokio::test]
async fn negotiated_max_request_body_is_enforced_before_sending() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::disabled());
    let tunnel = start_tunnel(target.addr.port(), metrics, |_| {}).await; // maxRequestBodyBytes=1024
    let ok = tunnel
        .session
        .request(request("POST", "/echo", &[], &[b'x'; 1024]))
        .await
        .expect("body exactly at limit must be accepted");
    assert!(matches!(ok, TunnelResponse::Buffered { body, .. } if body.len() == 1024));
    let before = target
        .captured
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .len();
    let err = tunnel
        .session
        .request(request("POST", "/echo", &[], &[b'y'; 1025]))
        .await
        .expect_err("body over negotiated maxRequestBodyBytes must be rejected locally");
    assert_eq!(err, TunnelRequestError::Internal);
    let after = target
        .captured
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .len();
    assert_eq!(
        after, before,
        "oversized REQUEST must not be sent to the target"
    );
}

#[tokio::test]
async fn https_target_uses_tokio_rustls_and_insecure_switch() {
    let dir = std::env::temp_dir().join(format!("httpx-tunnel-https-{}", uuid::Uuid::new_v4()));
    let material = httpx_tls::load_or_generate_server_tls(None, None, &dir)
        .expect("generate self-signed TLS material for mock target");
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind TLS mock target");
    let addr = listener.local_addr().expect("TLS mock addr");
    let captured = Arc::new(Mutex::new(Vec::new()));
    let order = Arc::new(Mutex::new(Vec::new()));
    let cancel = CancellationToken::new();
    let acceptor = material.acceptor.clone();
    let captured_task = Arc::clone(&captured);
    let order_task = Arc::clone(&order);
    let cancel_task = cancel.clone();
    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_task.cancelled() => break,
                accepted = listener.accept() => {
                    let Ok((tcp, _peer)) = accepted else { break; };
                    let acceptor = acceptor.clone();
                    let captured_conn = Arc::clone(&captured_task);
                    let order_conn = Arc::clone(&order_task);
                    tokio::spawn(async move {
                        if let Ok(tls) = acceptor.accept(tcp).await {
                            let _ = handle_mock_connection(tls, captured_conn, order_conn).await;
                        }
                    });
                }
            }
        }
    });

    // targetTlsInsecure=true：显式跳过目标校验，自签 HTTPS 目标可访问。
    let insecure_tunnel = start_tunnel(addr.port(), Arc::new(Metrics::disabled()), |rt| {
        rt.target = TargetSpec::new(TargetScheme::Https, "127.0.0.1", addr.port(), true);
        rt.target_tls_insecure = true;
    })
    .await;
    let response = insecure_tunnel
        .session
        .request(request("GET", "/echo?tls=insecure", &[], &[]))
        .await
        .expect("insecure HTTPS target must be reachable");
    match response {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.as_ref(), b"GET /echo?tls=insecure");
        }
        other => panic!("expected Buffered HTTPS response, got {other:?}"),
    }
    assert!(captured
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .iter()
        .any(|req| req.target == "/echo?tls=insecure"));

    // 默认（targetTlsInsecure=false）：自签目标不被系统根信任 → TargetTls（502）。
    let strict_tunnel = start_tunnel(addr.port(), Arc::new(Metrics::disabled()), |rt| {
        rt.target = TargetSpec::new(TargetScheme::Https, "127.0.0.1", addr.port(), false);
        rt.target_tls_insecure = false;
    })
    .await;
    let err = strict_tunnel
        .session
        .request(request("GET", "/echo", &[], &[]))
        .await
        .expect_err("self-signed HTTPS target must be rejected by default");
    assert_eq!(err, TunnelRequestError::TargetTls);

    drop(insecure_tunnel);
    drop(strict_tunnel);
    cancel.cancel();
    task.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn server_closes_silent_peer_after_three_heartbeat_intervals() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let mut runtime = runtime_for(target.addr.port());
    runtime.heartbeat_interval_seconds = 1;
    let instance = runtime.instance_id;
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (mut client_io, server_io) = tokio::io::duplex(64 * 1024);
    let cancel = CancellationToken::new();
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50002".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let started = std::time::Instant::now();
    let _auth_ok = perform_client_handshake(&mut client_io, TOKEN, "silent-peer")
        .await
        .expect("handshake ok");
    let session = server_task
        .await
        .expect("server task join")
        .expect("accept_tunnel ok");
    assert!(!session.is_closed());
    let mut closed = session.closed();
    let observed = tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            if *closed.borrow() {
                break true;
            }
            if closed.changed().await.is_err() {
                break *closed.borrow();
            }
        }
    })
    .await
    .expect("heartbeat timeout must close connection within 8s");
    let elapsed = started.elapsed();
    assert!(observed, "session must report closed");
    assert_eq!(
        session.close_reason(),
        Some("heartbeat timeout"),
        "first close reason must be recorded for tunnel client disconnected logs"
    );
    assert!(
        elapsed >= Duration::from_millis(2800) && elapsed <= Duration::from_secs(6),
        "silent peer should be closed around 3×1s (+grace), took {elapsed:?}"
    );
    // 静默客户端保持连接存活（不关闭 client_io），证明关闭来自服务端心跳判定而非 EOF。
    drop(client_io);
    let snap = snapshot(&metrics);
    assert_eq!(
        snap.global
            .errors_by_category
            .get("tunnel.heartbeat")
            .copied()
            .unwrap_or(0),
        1,
        "heartbeat timeout must be classified once as tunnel.heartbeat"
    );
    assert_eq!(
        snap.global.totals.get("tunnel.opens").copied().unwrap_or(0),
        1
    );
    assert_eq!(
        snap.global
            .gauges
            .get("tunnel.active")
            .copied()
            .unwrap_or(-1),
        0
    );
    assert!(
        snap.global
            .tunnel
            .packets_out_by_type
            .get("HEARTBEAT")
            .copied()
            .unwrap_or(0)
            >= 1,
        "server must have sent at least one periodic HEARTBEAT frame before declaring timeout"
    );
    let _ = instance;
}

#[tokio::test]
async fn malformed_pre_auth_frames_are_rejected_without_killing_instances() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let runtime = runtime_for(target.addr.port());
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let pre = FrameCodec::pre_auth();

    // 1) 首帧为非法类型（REQUEST 0x01，预认证阶段不允许）→ SERVER_REJECT(PROTOCOL_ERROR)。
    let (mut client_io, server_io) = tokio::io::duplex(16 * 1024);
    let cancel = CancellationToken::new();
    let server_settings = Arc::clone(&settings);
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings: server_settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50004".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let illegal_header = [0x01u8, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    client_io
        .write_all(&illegal_header)
        .await
        .expect("write illegal preauth header");
    client_io.flush().await.expect("flush");
    let mut response_header = [0u8; 10];
    tokio::time::timeout(
        Duration::from_secs(2),
        client_io.read_exact(&mut response_header),
    )
    .await
    .expect("server must answer illegal first frame with SERVER_REJECT")
    .expect("read reject header");
    let header = FrameHeader::decode(&response_header, pre.limits()).expect("valid reject header");
    assert_eq!(header.typ, httpx_proto::FrameType::ServerReject);
    let mut reject_payload = vec![0u8; header.length as usize];
    client_io
        .read_exact(&mut reject_payload)
        .await
        .expect("read reject payload");
    let reject = ServerReject::decode(&reject_payload).expect("decode server reject");
    assert_eq!(reject.code, RejectCode::ProtocolError);
    assert!(matches!(
        server_task.await.expect("join"),
        Err(TunnelReject::Protocol(_))
    ));

    // 2) CLIENT_HELLO magic 非法 → SERVER_REJECT(BAD_VERSION)，且不打印/回显令牌内容。
    let (mut client_io, server_io) = tokio::io::duplex(16 * 1024);
    let cancel = CancellationToken::new();
    let server_settings = Arc::clone(&settings);
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings: server_settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50005".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let mut hello_payload = httpx_proto::ClientHello {
        token: TOKEN.to_owned(),
        client_id: "bad-magic".to_owned(),
    }
    .encode()
    .expect("encode hello")
    .to_vec();
    hello_payload[..4].copy_from_slice(b"BAD!");
    let hello_payload = bytes::Bytes::from(hello_payload);
    let frame = httpx_proto::Frame::new(httpx_proto::FrameType::ClientHello, 0, 0, hello_payload);
    let raw = pre.encode_frame(&frame).expect("preauth frame");
    client_io
        .write_all(&raw)
        .await
        .expect("write bad magic hello");
    client_io.flush().await.expect("flush");
    let mut response_header = [0u8; 10];
    tokio::time::timeout(
        Duration::from_secs(2),
        client_io.read_exact(&mut response_header),
    )
    .await
    .expect("server must answer bad magic with SERVER_REJECT")
    .expect("read reject header");
    let header = FrameHeader::decode(&response_header, pre.limits()).expect("valid reject header");
    assert_eq!(header.typ, httpx_proto::FrameType::ServerReject);
    let mut reject_payload = vec![0u8; header.length as usize];
    client_io
        .read_exact(&mut reject_payload)
        .await
        .expect("read reject payload");
    let reject = ServerReject::decode(&reject_payload).expect("decode server reject");
    assert_eq!(reject.code, RejectCode::BadVersion);
    assert!(
        !reject.message.contains(TOKEN),
        "SERVER_REJECT message must never echo the token"
    );
    assert!(matches!(
        server_task.await.expect("join"),
        Err(TunnelReject::BadHello(_))
    ));

    // 3) 声明超大长度（FrameHeader 上限 512）→ 在读取 payload 前拒绝为 PROTOCOL_ERROR，不 OOM。
    let (mut client_io, server_io) = tokio::io::duplex(16 * 1024);
    let cancel = CancellationToken::new();
    let server_settings = Arc::clone(&settings);
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings: server_settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50006".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    // type=CLIENT_HELLO(0x20), flags=0, streamId=0, length=0x007F_FFFF (8,388,607 >> 512 上限)。
    let oversized_header = [0x20u8, 0, 0, 0, 0, 0, 0, 0x7F, 0xFF, 0xFF];
    client_io
        .write_all(&oversized_header)
        .await
        .expect("write oversized header");
    let mut response_header = [0u8; 10];
    tokio::time::timeout(
        Duration::from_secs(2),
        client_io.read_exact(&mut response_header),
    )
    .await
    .expect("server must reject oversized declared length without waiting for payload")
    .expect("read reject header");
    let header = FrameHeader::decode(&response_header, pre.limits()).expect("valid reject header");
    assert_eq!(header.typ, httpx_proto::FrameType::ServerReject);
    assert!(header.length <= 512);
    let mut reject_payload = vec![0u8; header.length as usize];
    client_io
        .read_exact(&mut reject_payload)
        .await
        .expect("read reject payload");
    let reject = ServerReject::decode(&reject_payload).expect("decode server reject");
    assert_eq!(reject.code, RejectCode::ProtocolError);
    assert!(matches!(
        server_task.await.expect("join"),
        Err(TunnelReject::Protocol(_))
    ));
}

#[tokio::test]
async fn compression_levels_1_and_22_negotiate_and_roundtrip() {
    let target = start_mock_target().await;
    for level in [1u8, 22u8] {
        let metrics = Arc::new(Metrics::disabled());
        let tunnel = start_tunnel(target.addr.port(), metrics, |rt| {
            rt.compression_level = level;
            rt.max_request_body_bytes = 64 * 1024;
        })
        .await;
        let body = format!("level-{level}-payload-").repeat(200).into_bytes();
        let path = format!("/echo?level={level}");
        let response = tokio::time::timeout(
            Duration::from_secs(5),
            tunnel.session.request(request("POST", &path, &[], &body)),
        )
        .await
        .unwrap_or_else(|_| panic!("level {level} request timed out"))
        .unwrap_or_else(|err| panic!("level {level} request failed: {err}"));
        match response {
            TunnelResponse::Buffered {
                status, body: got, ..
            } => {
                assert_eq!(status, http::StatusCode::OK);
                assert_eq!(
                    got.as_ref(),
                    body.as_slice(),
                    "level {level} roundtrip must be lossless"
                );
            }
            other => panic!("unexpected response at level {level}: {other:?}"),
        }
    }
}

#[tokio::test]
async fn slow_sse_consumer_pauses_after_window_and_resumes_while_other_stream_completes() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;

    let response = tunnel
        .session
        .request(request("GET", "/sse-big", &[], &[]))
        .await
        .expect("SSE big stream established");
    let TunnelResponse::Streaming { mut chunks, .. } = response else {
        panic!("expected Streaming response");
    };

    // 不消费 chunks：等待 SSE_CHUNK 入站数停止增长（客户端 1 MiB 信用耗尽），且尚未归还任何信用。
    let mut last_chunks = 0i64;
    let mut stable_rounds = 0;
    for _ in 0..200 {
        tokio::time::sleep(Duration::from_millis(20)).await;
        let snap = snapshot(&metrics);
        let chunk_frames = snap
            .global
            .tunnel
            .packets_in_by_type
            .get("SSE_CHUNK")
            .copied()
            .unwrap_or(0);
        let window_updates = snap
            .global
            .tunnel
            .packets_out_by_type
            .get("WINDOW_UPDATE")
            .copied()
            .unwrap_or(0);
        assert_eq!(
            window_updates, 0,
            "SSE credit must not be returned before consumption"
        );
        if chunk_frames > 0 && chunk_frames == last_chunks {
            stable_rounds += 1;
            if stable_rounds >= 4 {
                break;
            }
        } else {
            stable_rounds = 0;
        }
        last_chunks = chunk_frames;
    }
    let stalled = snapshot(&metrics);
    let chunks_at_stall = stalled
        .global
        .tunnel
        .packets_in_by_type
        .get("SSE_CHUNK")
        .copied()
        .unwrap_or(0);
    assert!(chunks_at_stall >= 1, "some SSE chunks should have flowed");
    let payload_in = stalled
        .global
        .totals
        .get("tunnel.payloadIn")
        .copied()
        .unwrap_or(0);
    assert!(
        payload_in <= 1_048_576 + 8_192,
        "server must not accept more than the 1 MiB window without returning credit (payloadIn={payload_in})"
    );

    // 同一连接的另一普通流仍可完成（慢 SSE 消费者不阻塞其他流）。
    let echo = tokio::time::timeout(
        Duration::from_secs(3),
        tunnel
            .session
            .request(request("GET", "/echo?while_sse_stalled", &[], &[])),
    )
    .await
    .expect("other stream must not be blocked by slow SSE consumer")
    .expect("echo on same tunnel");
    match echo {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.as_ref(), b"GET /echo?while_sse_stalled");
        }
        other => panic!("expected Buffered echo, got {other:?}"),
    }
    let after_echo = snapshot(&metrics);
    // 普通 RESPONSE 帧的 payload 也会被服务器立即回 WINDOW_UPDATE（protocol §8.2），因此这里
    // 记录该基线；SSE_CHUNK 的信用在消费者空闲期间不得再增加。
    let window_updates_after_echo = after_echo
        .global
        .tunnel
        .packets_out_by_type
        .get("WINDOW_UPDATE")
        .copied()
        .unwrap_or(0);
    assert!(
        window_updates_after_echo >= 1,
        "normal RESPONSE frames are credited immediately"
    );
    tokio::time::sleep(Duration::from_millis(80)).await;
    let still_idle = snapshot(&metrics);
    assert_eq!(
        still_idle
            .global
            .tunnel
            .packets_out_by_type
            .get("WINDOW_UPDATE")
            .copied()
            .unwrap_or(0),
        window_updates_after_echo,
        "SSE credit must still be unreleased while consumer idle"
    );
    assert_eq!(
        still_idle
            .global
            .tunnel
            .packets_in_by_type
            .get("SSE_CHUNK")
            .copied()
            .unwrap_or(0),
        chunks_at_stall,
        "client must stay stalled at the credit window while consumer is idle"
    );

    // 消费数据块 → 服务器归还等长信用 → 客户端恢复发送后续 SSE_CHUNK。首个数据块可能小于
    // 客户端正在等待信用的下一块（最多 65536 字节），因此持续消费若干块（总计足以覆盖一个
    // 最大块）再观察客户端恢复发送；每消费一块服务器都应回一个 WINDOW_UPDATE。
    let mut advanced = false;
    let mut consumed = 0usize;
    let mut consumed_bytes = 0usize;
    'consume: for _ in 0..96 {
        let chunk = tokio::time::timeout(Duration::from_secs(2), chunks.next())
            .await
            .expect("chunk available while draining")
            .expect("stream not ended")
            .expect("chunk ok");
        assert!(!chunk.is_empty());
        consumed += 1;
        consumed_bytes += chunk.len();
        for _ in 0..10 {
            tokio::time::sleep(Duration::from_millis(5)).await;
            let snap = snapshot(&metrics);
            let window_updates = snap
                .global
                .tunnel
                .packets_out_by_type
                .get("WINDOW_UPDATE")
                .copied()
                .unwrap_or(0);
            let chunk_frames = snap
                .global
                .tunnel
                .packets_in_by_type
                .get("SSE_CHUNK")
                .copied()
                .unwrap_or(0);
            if window_updates > window_updates_after_echo && chunk_frames > chunks_at_stall {
                advanced = true;
                break 'consume;
            }
        }
        if consumed_bytes >= 65_536 * 2 {
            // 已归还至少 128 KiB 信用，足以覆盖任何单个待发块（≤65536）并多出一块。
            // 再多给客户端一点调度时间后结束观察。
            for _ in 0..40 {
                tokio::time::sleep(Duration::from_millis(5)).await;
                let snap = snapshot(&metrics);
                if snap
                    .global
                    .tunnel
                    .packets_in_by_type
                    .get("SSE_CHUNK")
                    .copied()
                    .unwrap_or(0)
                    > chunks_at_stall
                {
                    advanced = true;
                    break 'consume;
                }
            }
        }
    }
    let final_snap = snapshot(&metrics);
    let final_wu = final_snap
        .global
        .tunnel
        .packets_out_by_type
        .get("WINDOW_UPDATE")
        .copied()
        .unwrap_or(0);
    let final_chunks = final_snap
        .global
        .tunnel
        .packets_in_by_type
        .get("SSE_CHUNK")
        .copied()
        .unwrap_or(0);
    assert!(
        advanced,
        "consuming chunks must return credit and resume SSE_CHUNK sending: consumed={consumed} consumed_bytes={consumed_bytes} baseline_wu={window_updates_after_echo} chunks_at_stall={chunks_at_stall} final_wu={final_wu} final_chunks={final_chunks} closed={} errors={:?}",
        tunnel.session.is_closed(),
        final_snap.global.errors_by_category
    );
    // 丢弃流触发 ABORT(DOWNSTREAM_CLOSED)，结束目标请求；不影响后续清理。
    drop(chunks);
}

#[tokio::test]
async fn malformed_post_auth_frame_from_client_closes_connection_with_metric() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let runtime = runtime_for(target.addr.port());
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (mut client_io, server_io) = tokio::io::duplex(64 * 1024);
    let cancel = CancellationToken::new();
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50003".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let auth_ok = perform_client_handshake(&mut client_io, TOKEN, "malicious-client")
        .await
        .expect("handshake ok");
    let session = server_task
        .await
        .expect("server join")
        .expect("accept_tunnel ok");
    // 绕过 run_client_connection，直接以 zstd 发送一个方向非法的 REQUEST（C→S 不应出现）。
    let (_read_half, write_half) = tokio::io::split(client_io);
    let mut writer = ZstdWriter::new(write_half, i32::from(auth_ok.compression_level));
    let limits =
        httpx_proto::FrameLimits::post_auth(auth_ok.max_request_body_bytes).expect("limits");
    let illegal =
        httpx_proto::Frame::new(httpx_proto::FrameType::Request, 0, 1, bytes::Bytes::new())
            .encode(&limits)
            .expect("frame-level valid REQUEST");
    writer
        .write_frame(&illegal)
        .await
        .expect("send malicious frame");

    let mut closed = session.closed();
    let observed = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if *closed.borrow() {
                break true;
            }
            if closed.changed().await.is_err() {
                break *closed.borrow();
            }
        }
    })
    .await
    .expect("protocol violation must close connection");
    assert!(observed);
    tokio::time::sleep(Duration::from_millis(30)).await;
    let snap = snapshot(&metrics);
    assert!(
        snap.global
            .errors_by_category
            .get("tunnel.receive")
            .copied()
            .unwrap_or(0)
            >= 1,
        "protocol violation must be classified as tunnel.receive"
    );
    assert_eq!(
        snap.global.totals.get("tunnel.opens").copied().unwrap_or(0),
        1
    );
    assert_eq!(
        snap.global
            .gauges
            .get("tunnel.active")
            .copied()
            .unwrap_or(-1),
        0
    );
    drop(writer);
}

// ───────────────────────────── raw 测试客户端（t63 回归） ─────────────────────────────

type RawZstdReader = ZstdReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>;
type RawZstdWriter = ZstdWriter<tokio::io::WriteHalf<tokio::io::DuplexStream>>;

/// 直接驱动 HPX3 帧/zstd 的测试对端：用于构造真实客户端 `run_client_connection` 不会产生的
/// 恶意/极端输入（1 字节 SSE_CHUNK、writer 阻塞、慢读/不读等）。
struct RawPeer {
    reader: RawZstdReader,
    writer: RawZstdWriter,
    codec: FrameCodec,
}

impl RawPeer {
    fn new(stream: tokio::io::DuplexStream, auth_ok: &ServerAuthOk) -> Self {
        let (read_half, write_half) = tokio::io::split(stream);
        Self {
            reader: ZstdReader::new(read_half),
            writer: ZstdWriter::new(write_half, i32::from(auth_ok.compression_level)),
            codec: FrameCodec::post_auth(auth_ok.max_request_body_bytes).expect("post-auth codec"),
        }
    }

    async fn send(&mut self, typ: FrameType, flags: u8, stream_id: u32, payload: Bytes) {
        let raw = self
            .codec
            .encode_frame(&Frame::new(typ, flags, stream_id, payload))
            .expect("encode raw frame");
        self.writer
            .write_frame(&raw)
            .await
            .expect("write raw frame");
    }

    async fn read(&mut self) -> Frame {
        let mut header_bytes = [0u8; 10];
        self.reader
            .read_exact(&mut header_bytes)
            .await
            .expect("read raw frame header");
        let header = FrameHeader::decode(&header_bytes, self.codec.limits()).expect("valid header");
        let mut payload = vec![0u8; header.length as usize];
        if header.length > 0 {
            self.reader
                .read_exact(&mut payload)
                .await
                .expect("read raw frame payload");
        }
        Frame::new(
            header.typ,
            header.flags,
            header.stream_id,
            Bytes::from(payload),
        )
    }
}

async fn start_raw_server(
    target_port: u16,
    metrics: Arc<Metrics>,
    duplex_capacity: usize,
    tune: impl FnOnce(&mut TunnelRuntimeConfig),
) -> (TunnelSession, RawPeer, uuid::Uuid) {
    let mut runtime = runtime_for(target_port);
    tune(&mut runtime);
    let instance = runtime.instance_id;
    let settings = Arc::new(ArcSwap::from_pointee(runtime));
    let (mut client_io, server_io) = tokio::io::duplex(duplex_capacity);
    let cancel = CancellationToken::new();
    let server_metrics = Arc::clone(&metrics);
    let server_task = tokio::spawn(async move {
        let cfg = TunnelAcceptConfig {
            settings,
            metrics: server_metrics,
        };
        let peer: SocketAddr = "127.0.0.1:50100".parse().expect("peer");
        accept_tunnel(server_io, cfg, peer, cancel).await
    });
    let auth_ok = perform_client_handshake(&mut client_io, TOKEN, "raw-peer")
        .await
        .expect("raw peer handshake");
    let session = server_task
        .await
        .expect("server join")
        .expect("accept_tunnel ok");
    let peer = RawPeer::new(client_io, &auth_ok);
    (session, peer, instance)
}

#[tokio::test]
async fn reader_stays_responsive_while_writer_blocked_and_flushes_pending_credits() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let (session, mut peer, _instance) =
        start_raw_server(target.addr.port(), Arc::clone(&metrics), 256, |rt| {
            rt.heartbeat_interval_seconds = 1;
        })
        .await;

    // 1) 首个请求：raw 对端读到 REQUEST 帧后获知 streamId，然后停止读取 server→client 方向。
    let session0 = session.clone();
    let req0_task = tokio::spawn(async move {
        session0
            .request(request("POST", "/raw-credit", &[], &[b'a'; 64]))
            .await
    });
    let stream_id = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let frame = peer.read().await;
            if frame.typ == FrameType::Request {
                break frame.stream_id;
            }
        }
    })
    .await
    .expect("first REQUEST frame arrives");

    // 2) 大量后续请求占满 writer 队列并让 writer 阻塞在 256B duplex 写（raw 对端不再读取）。
    let mut flood = Vec::new();
    for index in 0..320u32 {
        let session_clone = session.clone();
        flood.push(tokio::spawn(async move {
            session_clone
                .request(request("GET", &format!("/fill/{index}"), &[], &[]))
                .await
        }));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;

    // 3) writer 阻塞/队列满期间，reader 仍必须处理该流的 RESPONSE 帧（首帧 + 1500 个 1 字节续帧）。
    let first = ResponseFirst {
        status: 200,
        headers: Vec::new(),
        body_chunk: Bytes::new(),
    }
    .encode()
    .expect("encode ResponseFirst");
    let first_len = first.len() as u64;
    peer.send(FrameType::Response, 0, stream_id, first).await;
    const BODY_BYTES: usize = 1500;
    for index in 0..BODY_BYTES {
        let payload = Bytes::copy_from_slice(&[(index % 251) as u8]);
        let flags = if index + 1 == BODY_BYTES {
            httpx_proto::Flags::END_STREAM
        } else {
            0
        };
        peer.send(FrameType::Response, flags, stream_id, payload)
            .await;
    }
    let req0 = tokio::time::timeout(Duration::from_secs(5), req0_task)
        .await
        .expect("request must complete while writer is blocked")
        .expect("join")
        .expect("tracked plain request succeeds");
    match req0 {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.len(), BODY_BYTES);
            for (index, byte) in body.iter().enumerate() {
                assert_eq!(*byte, (index % 251) as u8);
            }
        }
        other => panic!("expected Buffered response, got {other:?}"),
    }

    // 4) 持续发 HEARTBEAT 超过旧 2×1s 心跳窗口；reader 必须持续刷新 last_rx，不能误报心跳/接收错误。
    for _ in 0..10 {
        peer.send(FrameType::Heartbeat, 0, 0, Bytes::new()).await;
        tokio::time::sleep(Duration::from_millis(260)).await;
    }
    assert!(
        !session.is_closed(),
        "reader kept processing inbound frames; session must stay open while writer is blocked"
    );
    let stalled = snapshot(&metrics);
    for category in ["tunnel.heartbeat", "tunnel.receive", "tunnel.send"] {
        assert_eq!(
            stalled
                .global
                .errors_by_category
                .get(category)
                .copied()
                .unwrap_or(0),
            0,
            "{category} must not be misreported while writer is blocked"
        );
    }
    assert!(
        stalled
            .global
            .tunnel
            .packets_in_by_type
            .get("HEARTBEAT")
            .copied()
            .unwrap_or(0)
            >= 10,
        "reader must have processed every inbound HEARTBEAT while writer was blocked"
    );
    assert!(
        stalled
            .global
            .tunnel
            .packets_in_by_type
            .get("RESPONSE")
            .copied()
            .unwrap_or(0)
            > BODY_BYTES as i64,
        "reader must have processed every inbound RESPONSE frame while writer was blocked"
    );

    // 5) 解除阻塞（raw 开始读取）：writer 先排空队列，再把 pending_credits 合并补发；按流累计
    //    WINDOW_UPDATE increment 必须精确等于该流收到的 RESPONSE payload 总字节数。
    let expected_credit = first_len + BODY_BYTES as u64;
    let total_credit = tokio::time::timeout(Duration::from_secs(10), async {
        let mut sum = 0u64;
        while sum < expected_credit {
            let frame = peer.read().await;
            if frame.typ == FrameType::WindowUpdate && frame.stream_id == stream_id {
                let update = WindowUpdate::decode(&frame.payload).expect("decode WINDOW_UPDATE");
                sum += u64::from(update.increment);
            }
        }
        sum
    })
    .await
    .expect("all pending credits must be flushed after peer resumes reading");
    assert_eq!(total_credit, expected_credit);

    tokio::time::sleep(Duration::from_millis(50)).await;
    let after = snapshot(&metrics);
    for category in ["tunnel.heartbeat", "tunnel.receive", "tunnel.send"] {
        assert_eq!(
            after
                .global
                .errors_by_category
                .get(category)
                .copied()
                .unwrap_or(0),
            0,
            "{category} must stay zero after pending credit is flushed"
        );
    }
    assert!(!session.is_closed());

    for task in &flood {
        task.abort();
    }
    for task in flood {
        let _ = task.await;
    }
    session.close();
}

#[tokio::test]
async fn inflight_request_returns_client_gone_when_raw_client_disconnects_before_any_response() {
    // t79 回归：REQUEST 已被目标派发后，raw 客户端不发送 RESPONSE/ABORT/TARGET_RESULT 直接断开
    // （drop 全部 duplex 半部 → 服务端 reader 立即 EOF）。修复前 request_inner 的本地 tx 让
    // rx.recv() 永不返回，request_with_ctx 会挂起到目标超时（测试设为 30s）；修复后应在 ≤2s 内
    // 返回 ClientGone，且 mark_closed 补的 Cancelled outcome 归还 target.inFlight（不计失败/错误）。
    let metrics = Arc::new(Metrics::enabled());
    let (session, mut peer, instance) =
        start_raw_server(1, Arc::clone(&metrics), 64 * 1024, |rt| {
            rt.target_response_header_timeout_ms = 30_000;
        })
        .await;
    let ip = "127.0.0.1".parse::<std::net::IpAddr>().expect("ip");
    let ctx = metrics.request_admitted(instance, &RequestMeta::new(ip, "/raw-disconnect", "GET"));
    let session_for_task = session.clone();
    let ctx_for_task = ctx.clone();
    let request_task = tokio::spawn(async move {
        session_for_task
            .request_with_ctx(request("GET", "/raw-disconnect", &[], &[]), ctx_for_task)
            .await
    });
    // 读到 REQUEST 说明服务端 writer 已写出并 flush（raw 客户端全程不回应任何帧）。
    let stream_id = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let frame = peer.read().await;
            if frame.typ == FrameType::Request {
                break frame.stream_id;
            }
        }
    })
    .await
    .expect("REQUEST frame reaches raw client");
    assert_ne!(stream_id, 0);
    // 等 on_request_written 的 target_dispatched 生效（target.inFlight=1）后再断开，确保覆盖
    // “已派发、等待响应”的在途路径，而不是尚未入队的早退路径。
    let mut dispatched = false;
    for _ in 0..200 {
        let snap = snapshot(&metrics);
        if snap.global.gauges.get("target.inFlight").copied() == Some(1)
            && snap.global.totals.get("target.requests").copied() == Some(1)
        {
            dispatched = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        dispatched,
        "tracked request counted at target_dispatched before disconnect"
    );

    let disconnect_started = Instant::now();
    // 无 FIN 语义的帧级断开：drop RawPeer 的 reader+writer 两个 half → 服务端读端 EOF。
    drop(peer);
    let result = tokio::time::timeout(Duration::from_secs(2), request_task)
        .await
        .expect("request_with_ctx must return within 2s after abrupt client disconnect")
        .expect("request task join");
    let elapsed = disconnect_started.elapsed();
    assert!(
        elapsed <= Duration::from_secs(2),
        "bounded disconnect error, took {elapsed:?}"
    );
    assert!(
        matches!(result, Err(TunnelRequestError::ClientGone)),
        "expected Err(ClientGone) after raw disconnect, got {result:?}"
    );
    assert!(session.is_closed(), "session marked closed after peer EOF");
    let closed_watch = session.closed();
    assert!(
        *closed_watch.borrow(),
        "closed watch receiver observes true"
    );

    // mark_closed 在 drop entry.tx 前补 Cancelled outcome；等 tunnel_closed 落账后一次性断言。
    let mut settled = None;
    for _ in 0..200 {
        let snap = snapshot(&metrics);
        if snap.global.totals.get("tunnel.closes").copied() == Some(1)
            && snap.global.gauges.get("target.inFlight").copied() == Some(0)
        {
            settled = Some(snap);
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let settled = settled.expect("mark_closed settles tunnel.closes and target.inFlight");
    assert_eq!(
        settled.global.totals.get("target.requests").copied(),
        Some(1)
    );
    assert_eq!(
        settled.global.gauges.get("target.inFlight").copied(),
        Some(0)
    );
    assert_eq!(
        settled.global.totals.get("target.failures").copied(),
        Some(0)
    );
    // 客户端 abrupt EOF 本身恰好记一次 tunnel.connection（非 target 失败、无重复/无误分类）。
    assert_eq!(settled.global.totals.get("errors").copied(), Some(1));
    assert_eq!(
        settled
            .global
            .errors_by_category
            .get("tunnel.connection")
            .copied(),
        Some(1)
    );
    for category in [
        "target",
        "tunnel.receive",
        "tunnel.heartbeat",
        "tunnel.client",
    ] {
        assert_eq!(
            settled
                .global
                .errors_by_category
                .get(category)
                .copied()
                .unwrap_or(0),
            0,
            "abrupt client disconnect must not be misclassified as {category}"
        );
    }
    assert_eq!(
        settled
            .global
            .errors_by_category
            .get("target")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(settled.global.totals.get("tunnel.opens").copied(), Some(1));
    assert_eq!(settled.global.totals.get("tunnel.closes").copied(), Some(1));
    assert_eq!(settled.global.gauges.get("tunnel.active").copied(), Some(0));
    assert_eq!(
        settled
            .global
            .tunnel
            .packets_out_by_type
            .get("REQUEST")
            .copied(),
        Some(1)
    );
    assert_eq!(
        settled
            .global
            .tunnel
            .packets_in_by_type
            .get("TARGET_RESULT")
            .copied()
            .unwrap_or(0),
        0,
        "raw client sent no TARGET_RESULT; Cancelled outcome came from mark_closed"
    );
    assert_eq!(
        settled
            .global
            .tunnel
            .packets_in_by_type
            .get("ABORT")
            .copied()
            .unwrap_or(0),
        0,
        "raw client sent no ABORT; EOF alone must wake the pending request"
    );
    // 已关闭会话不会接受新请求（不会重新插入 entry）。
    let after_close = session
        .request(request("GET", "/after-close", &[], &[]))
        .await;
    assert!(matches!(after_close, Err(TunnelRequestError::ClientGone)));

    // 服务端/新会话仍可正常工作：重建真实客户端 + mock 目标并完成一次普通请求。
    let target = start_mock_target().await;
    let next = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;
    let response = next
        .session
        .request(request("GET", "/ok", &[], &[]))
        .await
        .expect("new tunnel after abrupt disconnect serves requests");
    match response {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.as_ref(), b"GET /ok");
        }
        other => panic!("expected Buffered response from new tunnel, got {other:?}"),
    }
    // target.requests 在新会话正常请求后为 2；旧会话未重复记 outcome/失败。
    let final_snap = snapshot(&metrics);
    assert_eq!(
        final_snap.global.totals.get("target.requests").copied(),
        Some(1),
        "only the tracked in-flight request counts target.requests; the follow-up untracked request succeeds without adding target metrics"
    );
    assert_eq!(
        final_snap
            .global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(final_snap.global.totals.get("errors").copied(), Some(1));
    assert_eq!(
        final_snap.global.gauges.get("target.inFlight").copied(),
        Some(0)
    );
}

#[tokio::test]
async fn inflight_request_returns_client_gone_when_real_client_shuts_down_during_delayed_target() {
    // t79 回归（真实 run_client_connection）：目标 /delay/15000 挂起 15s（响应头超时设 30s 以排除
    // target 超时干扰）；客户端 shutdown 断开后 in-flight request_with_ctx 必须在 ≤2s 内返回
    // Err(ClientGone)，而不是等目标响应；同时无重复 target outcome / credit / error。
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let mut tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |rt| {
        rt.target_response_header_timeout_ms = 30_000;
    })
    .await;
    let instance = tunnel.instance_id;
    let ip = "127.0.0.1".parse::<std::net::IpAddr>().expect("ip");
    let ctx = metrics.request_admitted(instance, &RequestMeta::new(ip, "/delay/15000", "GET"));
    let session_for_task = tunnel.session.clone();
    let ctx_for_task = ctx.clone();
    let request_task = tokio::spawn(async move {
        session_for_task
            .request_with_ctx(request("GET", "/delay/15000", &[], &[]), ctx_for_task)
            .await
    });
    let mut target_received = false;
    for _ in 0..400 {
        let seen = {
            let captured = target
                .captured
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            captured.iter().any(|item| item.target == "/delay/15000")
        };
        if seen {
            let snap = snapshot(&metrics);
            if snap.global.gauges.get("target.inFlight").copied() == Some(1) {
                target_received = true;
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        target_received,
        "delayed target accepted the REQUEST and target.inFlight=1 before client shutdown"
    );
    assert!(
        !tunnel.session.is_closed(),
        "session stays open while delayed target is in flight"
    );

    let disconnect_started = Instant::now();
    // 只取消真实客户端的 shutdown（不调用 server session.close()）：客户端清理任务并 drop 整条
    // duplex 流，不发送该流的 TARGET_RESULT/RESPONSE；服务端必须仅凭 EOF 收敛在途请求。
    tunnel.shutdown.cancel();
    let client_result = tokio::time::timeout(Duration::from_secs(3), &mut tunnel.client_task)
        .await
        .expect("real client task exits after shutdown")
        .expect("client task join");
    assert!(matches!(client_result, ClientRunError::Shutdown));
    let result = tokio::time::timeout(Duration::from_secs(2), request_task)
        .await
        .expect("request_with_ctx must return within 2s after real client shutdown")
        .expect("request task join");
    let elapsed = disconnect_started.elapsed();
    assert!(
        elapsed <= Duration::from_secs(2),
        "in-flight request must be bounded after real client shutdown, took {elapsed:?}"
    );
    assert!(
        matches!(result, Err(TunnelRequestError::ClientGone)),
        "expected Err(ClientGone), got {result:?}"
    );
    assert!(
        tunnel.session.is_closed(),
        "server session marked closed on client EOF"
    );

    let mut settled = None;
    for _ in 0..200 {
        let snap = snapshot(&metrics);
        if snap.global.totals.get("tunnel.closes").copied() == Some(1)
            && snap.global.gauges.get("target.inFlight").copied() == Some(0)
        {
            settled = Some(snap);
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let settled = settled.expect("server settlements after real client shutdown");
    assert_eq!(
        settled.global.totals.get("target.requests").copied(),
        Some(1)
    );
    assert_eq!(
        settled.global.gauges.get("target.inFlight").copied(),
        Some(0)
    );
    assert_eq!(
        settled.global.totals.get("target.failures").copied(),
        Some(0)
    );
    // 客户端 abrupt EOF 本身恰好记一次 tunnel.connection（非 target 失败、无重复/无误分类）。
    assert_eq!(settled.global.totals.get("errors").copied(), Some(1));
    assert_eq!(
        settled
            .global
            .errors_by_category
            .get("tunnel.connection")
            .copied(),
        Some(1)
    );
    for category in [
        "target",
        "tunnel.receive",
        "tunnel.heartbeat",
        "tunnel.client",
    ] {
        assert_eq!(
            settled
                .global
                .errors_by_category
                .get(category)
                .copied()
                .unwrap_or(0),
            0,
            "abrupt client disconnect must not be misclassified as {category}"
        );
    }
    assert_eq!(
        settled
            .global
            .errors_by_category
            .get("target")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(settled.global.totals.get("tunnel.opens").copied(), Some(1));
    assert_eq!(settled.global.totals.get("tunnel.closes").copied(), Some(1));
    assert_eq!(settled.global.gauges.get("tunnel.active").copied(), Some(0));

    // 同一 mock 目标/指标上重建真实客户端并成功请求，证明服务端未遗留任务/状态且可继续服务。
    let next = start_tunnel(target.addr.port(), Arc::clone(&metrics), |_| {}).await;
    let response = next
        .session
        .request(request("GET", "/ok", &[], &[]))
        .await
        .expect("new real tunnel serves after previous client disconnected");
    match response {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.as_ref(), b"GET /ok");
        }
        other => panic!("expected Buffered response, got {other:?}"),
    }
    let final_snap = snapshot(&metrics);
    assert_eq!(
        final_snap.global.totals.get("target.requests").copied(),
        Some(1),
        "only the tracked in-flight request counts target.requests; the follow-up untracked request succeeds without adding target metrics"
    );
    assert_eq!(
        final_snap
            .global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(final_snap.global.totals.get("errors").copied(), Some(1));
    assert_eq!(
        final_snap.global.gauges.get("target.inFlight").copied(),
        Some(0)
    );
    assert_eq!(
        final_snap.global.gauges.get("tunnel.active").copied(),
        Some(1)
    );
}

#[tokio::test]
async fn writer_failure_records_tunnel_send_once_and_reader_does_not_misreport_protocol_error() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let (session, peer, _instance) =
        start_raw_server(target.addr.port(), Arc::clone(&metrics), 256, |_| {}).await;
    // 不读取 server→client：大量 REQUEST 填满 256B duplex，writer 阻塞在写 TLS/duplex。
    let mut tasks = Vec::new();
    for index in 0..400u32 {
        let session_clone = session.clone();
        tasks.push(tokio::spawn(async move {
            session_clone
                .request(request("GET", &format!("/fail/{index}"), &[], &[]))
                .await
        }));
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(!session.is_closed());
    // 对端消失：writer 写失败只记 tunnel.send 一次；reader 静默退出，不能记 tunnel.receive。
    drop(peer);
    let mut closed = session.closed();
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if *closed.borrow() {
                break;
            }
            if closed.changed().await.is_err() {
                break;
            }
        }
    })
    .await
    .expect("session must close after peer disappears");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(session.is_closed());
    let snap = snapshot(&metrics);
    assert_eq!(
        snap.global
            .errors_by_category
            .get("tunnel.send")
            .copied()
            .unwrap_or(0),
        1,
        "writer failure must be recorded exactly once as tunnel.send"
    );
    assert_eq!(
        snap.global
            .errors_by_category
            .get("tunnel.receive")
            .copied()
            .unwrap_or(0),
        0,
        "writer closure must not be misreported as inbound tunnel.receive protocol error"
    );
    assert_eq!(
        snap.global.totals.get("tunnel.opens").copied().unwrap_or(0),
        1
    );
    assert_eq!(
        snap.global
            .gauges
            .get("tunnel.active")
            .copied()
            .unwrap_or(-1),
        0
    );
    for task in &tasks {
        task.abort();
    }
    for task in tasks {
        let _ = task.await;
    }
}

#[tokio::test]
async fn oversized_target_response_headers_fail_single_stream_and_connection_survives() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let tunnel = start_tunnel(target.addr.port(), Arc::clone(&metrics), |rt| {
        rt.max_request_body_bytes = 8 * 1024;
    })
    .await;
    let instance = tunnel.instance_id;
    let ip = "127.0.0.1".parse::<std::net::IpAddr>().expect("ip");

    for (index, (path, expected_failures)) in [("/huge-headers", 1i64), ("/huge-headers-sse", 2i64)]
        .into_iter()
        .enumerate()
    {
        let ctx = metrics.request_admitted(instance, &RequestMeta::new(ip, path, "GET"));
        let result = tokio::time::timeout(
            Duration::from_secs(3),
            tunnel
                .session
                .request_with_ctx(request("GET", path, &[], &[]), ctx.clone()),
        )
        .await
        .unwrap_or_else(|_| {
            panic!("{path}: request_with_ctx hung on oversized target response headers")
        });
        let err = result.expect_err("oversized target response headers must fail the stream");
        assert!(
            matches!(
                err,
                TunnelRequestError::TargetProtocol | TunnelRequestError::Internal
            ),
            "{path}: expected TargetProtocol/Internal, got {err:?}"
        );
        let before_terminal = snapshot(&metrics);
        assert_eq!(
            before_terminal
                .global
                .gauges
                .get("target.inFlight")
                .copied()
                .unwrap_or(-1),
            0,
            "{path}: target.inFlight must be zero after encoding failure"
        );
        assert_eq!(
            before_terminal
                .global
                .totals
                .get("target.failures")
                .copied()
                .unwrap_or(0),
            expected_failures,
            "{path}: target.failures recorded once"
        );
        assert_eq!(
            before_terminal
                .global
                .errors_by_category
                .get("target")
                .copied()
                .unwrap_or(0),
            expected_failures,
            "{path}: errors.target recorded once by target_outcome_ctx"
        );
        // build_snapshots 会取走并重置当前周期表：本周期该次失败由 target_outcome_ctx 归属的
        // per-IP/per-path errors 各应为 1（同一 IP/路径的累积值在各次快照间被取走）。
        let before_ip_errors: i64 = before_terminal
            .global
            .ips
            .iter()
            .map(|row| row.errors)
            .sum();
        let before_path_errors: i64 = before_terminal
            .global
            .paths
            .iter()
            .map(|row| row.errors)
            .sum();
        assert_eq!(
            before_ip_errors, 1,
            "{path}: per-IP target error attributed once"
        );
        assert_eq!(
            before_path_errors, 1,
            "{path}: per-path target error attributed once"
        );
        // 代理终态 request_failed_ctx("target") 消费 credit，不重复计错（全局 errors.target 不再增加；
        // 周期表为空时快照可能沿用上一非空周期行，故以全局计数 + requests.failed 为准确认）。
        metrics.request_failed_ctx(&ctx, Some(502), "target", Duration::from_millis(1));
        let after_terminal = snapshot(&metrics);
        assert_eq!(
            after_terminal
                .global
                .errors_by_category
                .get("target")
                .copied()
                .unwrap_or(0),
            expected_failures,
            "{path}: credit must be consumed exactly once"
        );
        let instance_snap = after_terminal
            .per_instance
            .get(&instance)
            .expect("instance snapshot");
        assert_eq!(
            instance_snap
                .totals
                .get("requests.failed")
                .copied()
                .unwrap_or(0),
            index as i64 + 1,
            "{path}: failed request recorded"
        );
        assert_eq!(
            after_terminal
                .global
                .gauges
                .get("target.inFlight")
                .copied()
                .unwrap_or(-1),
            0,
            "{path}: inFlight stays zero"
        );
    }
    // 两次失败后同一连接仍可正常请求（客户端移除失败流，服务端清理 entry；隧道未关闭）。
    assert!(!tunnel.session.is_closed());
    let ctx_ok = metrics.request_admitted(instance, &RequestMeta::new(ip, "/after-huge", "GET"));
    let response = tokio::time::timeout(
        Duration::from_secs(3),
        tunnel.session.request_with_ctx(
            request("GET", "/echo?after=huge_headers", &[], &[]),
            ctx_ok.clone(),
        ),
    )
    .await
    .expect("subsequent request must not hang")
    .expect("subsequent request succeeds on the same tunnel");
    let body_len = match response {
        TunnelResponse::Buffered { status, body, .. } => {
            assert_eq!(status, http::StatusCode::OK);
            assert_eq!(body.as_ref(), b"GET /echo?after=huge_headers");
            body.len() as u64
        }
        other => panic!("expected Buffered response after failures, got {other:?}"),
    };
    metrics.request_completed_ctx(&ctx_ok, 200, body_len, Duration::from_millis(1));
    let done = snapshot(&metrics);
    assert_eq!(
        done.global
            .totals
            .get("target.requests")
            .copied()
            .unwrap_or(0),
        3
    );
    assert_eq!(
        done.global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        2
    );
    assert_eq!(
        done.global
            .errors_by_category
            .get("target")
            .copied()
            .unwrap_or(0),
        2
    );
    assert_eq!(
        done.global
            .gauges
            .get("target.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );
    // 成功请求所在周期无错误；先前两次失败已在各自周期按一次计入全局/per-IP/per-path。
    let done_ip_errors: i64 = done.global.ips.iter().map(|row| row.errors).sum();
    let done_path_errors: i64 = done.global.paths.iter().map(|row| row.errors).sum();
    assert_eq!(
        done_ip_errors, 0,
        "successful period carries no duplicate errors"
    );
    assert_eq!(
        done_path_errors, 0,
        "successful period carries no duplicate errors"
    );
    assert_eq!(
        done.global
            .gauges
            .get("tunnel.active")
            .copied()
            .unwrap_or(0),
        1
    );
}

#[tokio::test]
async fn raw_peer_one_byte_sse_window_is_bounded_ordered_and_returns_credit() {
    let target = start_mock_target().await;
    let metrics = Arc::new(Metrics::enabled());
    let (session, mut peer, instance) =
        start_raw_server(target.addr.port(), Arc::clone(&metrics), 64 * 1024, |_| {}).await;
    let ip = "127.0.0.1".parse::<std::net::IpAddr>().expect("ip");
    let ctx = metrics.request_admitted(instance, &RequestMeta::new(ip, "/raw-sse-1b", "GET"));
    let ctx_for_task = ctx.clone();
    let session_task = session.clone();
    let request_task = tokio::spawn(async move {
        session_task
            .request_with_ctx(request("GET", "/raw-sse-1b", &[], &[]), ctx_for_task)
            .await
    });
    let stream_id = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let frame = peer.read().await;
            if frame.typ == FrameType::Request {
                break frame.stream_id;
            }
        }
    })
    .await
    .expect("REQUEST frame for raw SSE test");
    let head = SseHead {
        status: 200,
        headers: Vec::new(),
    }
    .encode()
    .expect("encode SSE_HEAD");
    peer.send(FrameType::SseHead, 0, stream_id, head).await;
    let response = tokio::time::timeout(Duration::from_secs(3), request_task)
        .await
        .expect("SSE_HEAD delivered")
        .expect("join")
        .expect("tracked request returns Streaming");
    let mut chunks = match response {
        TunnelResponse::Streaming {
            status,
            headers,
            chunks,
        } => {
            assert_eq!(status, http::StatusCode::OK);
            assert!(headers.is_empty());
            chunks
        }
        other => panic!("expected Streaming, got {other:?}"),
    };

    // 1 字节 × 1,048,576 帧填满 1 MiB 窗口（单次 zstd 写入，避免测试自身每帧 flush 的开销）。
    const WINDOW: usize = 1_048_576;
    let one = peer
        .codec
        .encode_frame(&Frame::new(
            FrameType::SseChunk,
            0,
            stream_id,
            Bytes::from_static(&[0xAB]),
        ))
        .expect("encode one-byte SSE_CHUNK");
    assert_eq!(one.len(), 11, "10B header + 1B payload");
    let mut batch = Vec::with_capacity(one.len() * WINDOW);
    for _ in 0..WINDOW {
        batch.extend_from_slice(&one);
    }
    peer.writer
        .write_frame(&batch)
        .await
        .expect("write 1 MiB one-byte SSE frames in one zstd write");

    // 等待 reader 处理完整窗口（若存在百万事件分配/阻塞会在此超时或后续失败）。
    let mut processed = false;
    for _ in 0..800 {
        let snap = snapshot(&metrics);
        let frames = snap
            .global
            .tunnel
            .packets_in_by_type
            .get("SSE_CHUNK")
            .copied()
            .unwrap_or(0);
        if frames >= WINDOW as i64 {
            processed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        processed,
        "server reader must process all 1,048,576 one-byte SSE_CHUNK frames"
    );
    let stalled = snapshot(&metrics);
    assert!(
        !session.is_closed(),
        "full 1 MiB of one-byte frames must not close session"
    );
    assert_eq!(
        stalled
            .global
            .tunnel
            .packets_out_by_type
            .get("WINDOW_UPDATE")
            .copied()
            .unwrap_or(0),
        0,
        "no SSE credit may be returned before downstream consumes"
    );
    for category in [
        "tunnel.receive",
        "tunnel.send",
        "tunnel.heartbeat",
        "target",
    ] {
        assert_eq!(
            stalled
                .global
                .errors_by_category
                .get(category)
                .copied()
                .unwrap_or(0),
            0,
            "1-byte frames within window must not be a protocol error ({category})"
        );
    }

    // 下游恢复消费：按原始帧边界逐帧交付 1,048,576 个 1 字节块（顺序/边界正确）。
    for index in 0..WINDOW {
        let item = tokio::time::timeout(Duration::from_secs(5), chunks.next())
            .await
            .unwrap_or_else(|_| panic!("timeout waiting for chunk {index}"))
            .unwrap_or_else(|| panic!("SSE stream ended early at chunk {index}"))
            .expect("ordered one-byte chunk");
        assert_eq!(item.len(), 1, "original SSE frame boundaries preserved");
        assert_eq!(item[0], 0xAB);
    }
    // 窗口信用全部以 pending_credits 合并补发；raw 读取 server→client，按 increment 求和精确 = 1 MiB。
    let expected_credit = WINDOW as u64;
    let total_credit = tokio::time::timeout(Duration::from_secs(10), async {
        let mut sum = 0u64;
        while sum < expected_credit {
            let frame = peer.read().await;
            if frame.typ == FrameType::WindowUpdate && frame.stream_id == stream_id {
                let update = WindowUpdate::decode(&frame.payload).expect("decode WINDOW_UPDATE");
                sum += u64::from(update.increment);
            }
        }
        sum
    })
    .await
    .expect("all 1 MiB SSE credit must be returned after downstream resumes");
    assert_eq!(total_credit, expected_credit);

    // 结束流：SSE_END + TARGET_RESULT(SseCompleted, sseEvents=1,048,576) —— tracked ctx 下
    // 服务端先记录 target_outcome（target.sseEvents/sseBytes），再交付 SseEnd。
    peer.send(FrameType::SseEnd, 0, stream_id, Bytes::new())
        .await;
    let target_result = TargetResultMsg {
        status: 200,
        outcome: ProtoTargetOutcome::SseCompleted,
        error_kind: ErrorKind::None,
        request_bytes: 0,
        response_bytes: WINDOW as u64,
        sse_events: WINDOW as u32,
        sse_bytes: WINDOW as u64,
        duration_ms: 123,
    }
    .encode()
    .expect("encode TARGET_RESULT");
    peer.send(FrameType::TargetResult, 0, stream_id, target_result)
        .await;
    let end = tokio::time::timeout(Duration::from_secs(3), chunks.next())
        .await
        .expect("SSE_END delivered after TARGET_RESULT");
    assert!(
        end.is_none(),
        "clean SSE end expected after SSE_END, got {end:?}"
    );
    metrics.sse_completed_ctx(&ctx, Duration::from_millis(1));
    let done = snapshot(&metrics);
    assert_eq!(
        done.global
            .totals
            .get("target.sseEvents")
            .copied()
            .unwrap_or(0),
        WINDOW as i64,
        "target.sseEvents must count every one-byte SSE_CHUNK frame"
    );
    assert_eq!(
        done.global
            .totals
            .get("target.sseBytes")
            .copied()
            .unwrap_or(0),
        WINDOW as i64
    );
    assert_eq!(
        done.global
            .gauges
            .get("target.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );
    assert_eq!(
        done.global
            .totals
            .get("target.failures")
            .copied()
            .unwrap_or(0),
        0
    );
    let instance_snap = done.per_instance.get(&instance).expect("instance snapshot");
    assert_eq!(
        instance_snap
            .totals
            .get("requests.completed")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        instance_snap
            .totals
            .get("requests.failed")
            .copied()
            .unwrap_or(0),
        0
    );
    assert_eq!(
        done.global
            .gauges
            .get("requests.inFlight")
            .copied()
            .unwrap_or(-1),
        0
    );
    assert_eq!(
        done.global
            .gauges
            .get("tunnel.active")
            .copied()
            .unwrap_or(0),
        1
    );
    for category in [
        "tunnel.receive",
        "tunnel.send",
        "tunnel.heartbeat",
        "target",
    ] {
        assert_eq!(
            done.global
                .errors_by_category
                .get(category)
                .copied()
                .unwrap_or(0),
            0,
            "no errors expected after clean raw 1-byte SSE stream ({category})"
        );
    }
    session.close();
}
