//! `httpx-proxy` 端到端测试（WP-06）：真实 `handle_request` 管线 + 真实 `httpx-tunnel` 服务端会话 +
//! 真实 `run_client_connection`（经内存 duplex）+ 本机 mock HTTP/SSE 目标；另有真实自签 TLS
//! proxy/tunnel 两端口监听测试（`spawn_instance_servers`）。
//!
//! 覆盖：白名单 403 文本/热更新、方法 405+Allow、413（Content-Length/分块）、503 无客户端/并发上限、
//! 请求头/响应头过滤与多值保真、raw 路径/方法/体/大响应/空体/HEAD/204/304、SSE 逐块/正常结束/
//! 目标异常/下游 Drop 取消、round-robin 与不重发、目标错误 502/504 指标 credit 只计一次、Metrics
//! `RequestCtx` 全链路、真实 TLS 监听/隧道认证/断连重连/停止释放端口。

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use axum::body::Body as AxumBody;
use bytes::Bytes;
use http::{HeaderMap, Method, Request, StatusCode};
use http_body_util::{BodyExt, Full};
use httpx_metrics::{Metrics, SnapshotAux, SnapshotSet};
use httpx_proxy::{
    handle_request, spawn_instance_servers, ClientLease, InstanceListeners, ProxyRuntime,
    HTTP_HEADER_READ_TIMEOUT, MAX_HTTP_HEADERS, MAX_HTTP_HEADER_SIZE, MAX_PROXY_CONNECTIONS,
    MAX_TUNNEL_CONNECTIONS, TLS_HANDSHAKE_TIMEOUT,
};
use httpx_tls::{build_client_tls_connector, load_or_generate_server_tls, server_name};
use httpx_tunnel::{
    accept_tunnel, perform_client_handshake, run_client_connection, ClientHandshakeError,
    ClientRunError, TunnelAcceptConfig, TunnelSession,
};
use httpx_types::{InstanceConfig, TargetScheme, TunnelRuntimeConfig};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};
use uuid::Uuid;

const TOKEN: &str = "0123456789abcdef";
const TEST_IP: &str = "127.0.0.1";

// ───────────────────────────── 指标读取辅助 ─────────────────────────────

fn snapshot(metrics: &Metrics) -> SnapshotSet {
    metrics.build_snapshots(0, 1, &SnapshotAux::default())
}

fn total(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.totals.get(key).copied().unwrap_or(0)
}

fn gauge(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.gauges.get(key).copied().unwrap_or(0)
}

fn gauge_peak(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.gauge_peaks.get(key).copied().unwrap_or(0)
}

fn error_count(snap: &SnapshotSet, category: &str) -> i64 {
    snap.global
        .errors_by_category
        .get(category)
        .copied()
        .unwrap_or(0)
}

fn bucket(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.buckets.get(key).copied().unwrap_or(0)
}

fn class_count(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.status_classes.get(key).copied().unwrap_or(0)
}

fn method_count(snap: &SnapshotSet, key: &str) -> i64 {
    snap.global.methods.get(key).copied().unwrap_or(0)
}

fn instance_total(snap: &SnapshotSet, id: Uuid, key: &str) -> i64 {
    snap.global
        .instances
        .iter()
        .find(|info| info.id == id)
        .and_then(|info| info.totals.get(key).copied())
        .unwrap_or(0)
}

fn error_code(body: &[u8]) -> String {
    let value: serde_json::Value = serde_json::from_slice(body).expect("error body is valid JSON");
    value["error"]["code"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

// ───────────────────────────── mock HTTP/SSE 目标 ─────────────────────────────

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
    sse_aborted: Arc<AtomicBool>,
    shutdown: CancellationToken,
    task: JoinHandle<()>,
}

impl Drop for MockTarget {
    fn drop(&mut self) {
        self.shutdown.cancel();
        self.task.abort();
    }
}

impl MockTarget {
    fn captured(&self) -> Vec<CapturedRequest> {
        self.captured
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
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

async fn start_target(label: &str) -> MockTarget {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind mock target");
    let addr = listener.local_addr().expect("target addr");
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sse_aborted = Arc::new(AtomicBool::new(false));
    let shutdown = CancellationToken::new();
    let captured_task = Arc::clone(&captured);
    let aborted_task = Arc::clone(&sse_aborted);
    let cancel_task = shutdown.clone();
    let label_owned = label.to_owned();
    let task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_task.cancelled() => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else { break; };
                    let captured_conn = Arc::clone(&captured_task);
                    let aborted_conn = Arc::clone(&aborted_task);
                    let label_conn = label_owned.clone();
                    tokio::spawn(async move {
                        let _ = handle_target_connection(stream, captured_conn, label_conn, aborted_conn).await;
                    });
                }
            }
        }
    });
    MockTarget {
        addr,
        captured,
        sse_aborted,
        shutdown,
        task,
    }
}

fn reason_phrase(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        302 => "Found",
        304 => "Not Modified",
        404 => "Not Found",
        503 => "Service Unavailable",
        _ => "OK",
    }
}

async fn write_target_response(
    stream: &mut TcpStream,
    status: u16,
    headers: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!(
        "HTTP/1.1 {status} {}\r\nConnection: close\r\n",
        reason_phrase(status)
    );
    let has_length = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-length"));
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    if !has_length {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await?;
    let _ = stream.shutdown().await;
    Ok(())
}

async fn handle_target_connection(
    mut stream: TcpStream,
    captured: Arc<Mutex<Vec<CapturedRequest>>>,
    label: String,
    sse_aborted: Arc<AtomicBool>,
) -> io::Result<()> {
    stream.set_nodelay(true)?;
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
    captured
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .push(CapturedRequest {
            method: method.clone(),
            target: target.clone(),
            headers,
            body: body.clone(),
        });

    let path = target.split('?').next().unwrap_or("");
    if path == "/close-without-response" {
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if method == "HEAD" {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 4321\r\nX-Resp: head\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        stream.flush().await?;
        let _ = stream.shutdown().await;
        return Ok(());
    }

    let path = target.split('?').next().unwrap_or("");
    if path == "/ok" {
        return write_target_response(
            &mut stream,
            200,
            &[("Content-Type", "text/plain"), ("X-Resp", "v")],
            b"0123456789",
        )
        .await;
    }
    if path == "/label" {
        return write_target_response(
            &mut stream,
            200,
            &[("Content-Type", "text/plain"), ("X-Target-Label", &label)],
            label.as_bytes(),
        )
        .await;
    }
    if let Some(rest) = path.strip_prefix("/status/") {
        let code: u16 = rest.parse().unwrap_or(200);
        if code == 204 {
            let head = "HTTP/1.1 204 No Content\r\nX-Resp: v\r\nConnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).await?;
            stream.flush().await?;
            let _ = stream.shutdown().await;
            return Ok(());
        }
        if code == 304 {
            let head = "HTTP/1.1 304 Not Modified\r\nContent-Length: 77\r\nX-Resp: v\r\nConnection: close\r\n\r\n";
            stream.write_all(head.as_bytes()).await?;
            stream.flush().await?;
            let _ = stream.shutdown().await;
            return Ok(());
        }
        let body = if code == 302 {
            b"redirect-body".to_vec()
        } else {
            format!("target-body-{code}").into_bytes()
        };
        let mut head = format!(
            "HTTP/1.1 {code} {}\r\nContent-Type: text/plain\r\nX-Resp: v\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\nContent-Length: {}\r\nConnection: close\r\n",
            reason_phrase(code),
            body.len()
        );
        if code == 302 {
            head.push_str("Location: /elsewhere\r\n");
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(&body).await?;
        stream.flush().await?;
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if path == "/resp-filter" {
        let body = b"filter-me";
        let head = format!(
            "HTTP/1.1 200 OK\r\nConnection: close, X-Remove\r\nX-Remove: 1\r\nKeep-Alive: timeout=5\r\nUpgrade: websocket\r\nProxy-Authenticate: Basic\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nX-Resp: v\r\nSet-Cookie: a=1\r\nSet-Cookie: b=2\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(body).await?;
        stream.flush().await?;
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if path == "/gzip-ish" {
        let mut body = vec![0x1f, 0x8b, 0x08, 0x00];
        body.extend_from_slice(&pattern(96, 5));
        return write_target_response(
            &mut stream,
            200,
            &[
                ("Content-Type", "application/octet-stream"),
                ("Content-Encoding", "gzip"),
                ("X-Opaque", "1"),
            ],
            &body,
        )
        .await;
    }
    if path == "/empty" {
        return write_target_response(
            &mut stream,
            200,
            &[("Content-Type", "text/plain"), ("X-Resp", "empty")],
            b"",
        )
        .await;
    }
    if path == "/after-headers-error" {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 100\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(b"only-ten-b").await?;
        stream.flush().await?;
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if path == "/sse-error" {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nX-SSE: yes\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        let event = b"data: first\n\n";
        let frame = format!("{:X}\r\n", event.len());
        stream.write_all(frame.as_bytes()).await?;
        stream.write_all(event).await?;
        stream.write_all(b"\r\n").await?;
        stream.flush().await?;
        tokio::time::sleep(Duration::from_millis(15)).await;
        // 不写终止 0-chunk 直接关闭：hyper 客户端观察到 chunked 响应体异常中断。
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if path == "/sse-infinite" {
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nX-SSE: yes\r\nConnection: close\r\n\r\n";
        if stream.write_all(head.as_bytes()).await.is_err() {
            sse_aborted.store(true, Ordering::SeqCst);
            return Ok(());
        }
        let _ = stream.flush().await;
        let mut index = 0u64;
        loop {
            let event = format!("data: tick-{index}\n\n");
            if stream.write_all(event.as_bytes()).await.is_err() || stream.flush().await.is_err() {
                sse_aborted.store(true, Ordering::SeqCst);
                return Ok(());
            }
            index += 1;
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
    if let Some(rest) = path.strip_prefix("/sse/") {
        let events: u32 = rest.parse().unwrap_or(1);
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=UTF-8\r\nX-SSE: yes\r\nConnection: close\r\n\r\n";
        stream.write_all(head.as_bytes()).await?;
        stream.flush().await?;
        for index in 0..events {
            let event = format!("data: e{index}\n\n");
            stream.write_all(event.as_bytes()).await?;
            stream.flush().await?;
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        let _ = stream.shutdown().await;
        return Ok(());
    }
    if path == "/slow" {
        tokio::time::sleep(Duration::from_millis(400)).await;
        return write_target_response(
            &mut stream,
            200,
            &[("Content-Type", "text/plain")],
            b"slow-ok",
        )
        .await;
    }
    if let Some(rest) = path.strip_prefix("/slow/") {
        let millis: u64 = rest.parse().unwrap_or(0);
        tokio::time::sleep(Duration::from_millis(millis)).await;
        return write_target_response(
            &mut stream,
            200,
            &[("Content-Type", "text/plain")],
            b"slow-ok",
        )
        .await;
    }
    if path == "/never" {
        tokio::time::sleep(Duration::from_secs(30)).await;
        return write_target_response(&mut stream, 200, &[("Content-Type", "text/plain")], b"late")
            .await;
    }
    if let Some(rest) = path.strip_prefix("/big/") {
        let size: usize = rest.parse().unwrap_or(0);
        let body = pattern(size, 41);
        return write_target_response(
            &mut stream,
            200,
            &[
                ("Content-Type", "application/octet-stream"),
                ("X-Big", "yes"),
            ],
            &body,
        )
        .await;
    }
    if path.starts_with("/echo") {
        let response_body = if body.is_empty() {
            format!("{method} {target}").into_bytes()
        } else {
            body
        };
        return write_target_response(
            &mut stream,
            200,
            &[
                ("Content-Type", "application/octet-stream"),
                ("X-Echo", "yes"),
                ("X-Resp", "v"),
            ],
            &response_body,
        )
        .await;
    }
    let response_body = format!("{method} {target}").into_bytes();
    write_target_response(
        &mut stream,
        200,
        &[("Content-Type", "text/plain"), ("X-Target-Label", &label)],
        &response_body,
    )
    .await
}

// ───────────────────────────── 运行时/隧道会话辅助 ─────────────────────────────

fn base_config(target_port: u16) -> InstanceConfig {
    InstanceConfig {
        id: Uuid::new_v4(),
        name: "proxy-test".to_owned(),
        proxy_port: 18080,
        tunnel_port: 18081,
        target_scheme: TargetScheme::Http,
        target_host: "127.0.0.1".to_owned(),
        target_port,
        ip_whitelist: vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()],
        tunnel_ip_whitelist: vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()],
        compression_level: 3,
        tunnel_token: TOKEN.to_owned(),
        max_request_body_bytes: 1024 * 1024,
        max_concurrent_requests: 16,
        heartbeat_interval_seconds: 30,
        target_connect_timeout_ms: 2000,
        target_response_header_timeout_ms: 2000,
        target_tls_insecure: false,
    }
}

fn settings_for(config: &InstanceConfig, target_port: u16) -> Arc<ArcSwap<TunnelRuntimeConfig>> {
    let mut scoped = config.clone();
    scoped.target_port = target_port;
    Arc::new(ArcSwap::from_pointee(TunnelRuntimeConfig::from_instance(
        &scoped,
    )))
}

struct SessionDriver {
    shutdown: CancellationToken,
    task: Option<JoinHandle<ClientRunError>>,
}

impl SessionDriver {
    /// 优雅关闭客户端连接循环（取消 shutdown → `run_client_connection` 清理其内部 writer 任务并
    /// drop 整个 duplex 流；服务端随即观察到 EOF/会话关闭）。不直接 abort 外层任务，避免其分离的
    /// 内部 writer 任务仍持有流写半部导致测试假象。
    fn shutdown(&mut self) {
        self.shutdown.cancel();
    }
}

impl Drop for SessionDriver {
    fn drop(&mut self) {
        self.shutdown.cancel();
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

async fn create_session(
    settings: Arc<ArcSwap<TunnelRuntimeConfig>>,
    metrics: Arc<Metrics>,
    client_id: &str,
) -> (TunnelSession, SessionDriver) {
    let token = settings.load_full().tunnel_token.clone();
    let (mut client_io, server_io) = tokio::io::duplex(2 * 1024 * 1024);
    let cancel = CancellationToken::new();
    let server_task = tokio::spawn(async move {
        accept_tunnel(
            server_io,
            TunnelAcceptConfig { settings, metrics },
            "127.0.0.1:51000".parse::<SocketAddr>().expect("peer"),
            cancel,
        )
        .await
    });
    let auth_ok = perform_client_handshake(&mut client_io, &token, client_id)
        .await
        .expect("raw client handshake ok");
    let session = server_task
        .await
        .expect("server task join")
        .expect("accept_tunnel ok");
    let shutdown = CancellationToken::new();
    let task = tokio::spawn(run_client_connection(client_io, auth_ok, shutdown.clone()));
    (
        session,
        SessionDriver {
            shutdown,
            task: Some(task),
        },
    )
}

async fn runtime_with_session(
    target: &MockTarget,
    metrics: Arc<Metrics>,
    tune: impl FnOnce(&mut InstanceConfig),
) -> (Arc<ProxyRuntime>, ClientLease, SessionDriver) {
    let mut config = base_config(target.addr.port());
    tune(&mut config);
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let (session, driver) =
        create_session(runtime.tunnel_settings(), Arc::clone(&metrics), "client-1").await;
    let lease = runtime.add_client(session);
    (runtime, lease, driver)
}

async fn add_extra_session(
    runtime: &Arc<ProxyRuntime>,
    metrics: Arc<Metrics>,
    config: &InstanceConfig,
    target_port: u16,
    client_id: &str,
) -> (ClientLease, SessionDriver) {
    let settings = settings_for(config, target_port);
    let (session, driver) = create_session(settings, metrics, client_id).await;
    let lease = runtime.add_client(session);
    (lease, driver)
}

// ───────────────────────────── 请求/响应辅助 ─────────────────────────────

fn full_request(
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Request<Full<Bytes>> {
    let mut builder = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).expect("test method"))
        .uri(target);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    builder
        .body(Full::new(Bytes::copy_from_slice(body)))
        .expect("build request")
}

async fn send_full(
    runtime: &Arc<ProxyRuntime>,
    ip: IpAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> (StatusCode, HeaderMap, Bytes) {
    let response = handle_request(
        Arc::clone(runtime),
        ip,
        full_request(method, target, headers, body),
    )
    .await;
    let (parts, body) = response.into_parts();
    let bytes = body
        .collect()
        .await
        .expect("collect response body")
        .to_bytes();
    (parts.status, parts.headers, bytes)
}

fn stream_request(target: &str, chunks: Vec<Bytes>) -> Request<AxumBody> {
    let stream = futures_util::stream::iter(chunks.into_iter().map(Ok::<Bytes, io::Error>));
    Request::builder()
        .method(Method::POST)
        .uri(target)
        .body(AxumBody::from_stream(stream))
        .expect("build streaming request")
}

fn header_values(headers: &HeaderMap, name: &str) -> Vec<String> {
    headers
        .get_all(name)
        .iter()
        .map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
        .collect()
}

// ───────────────────────────── 测试 ─────────────────────────────

#[tokio::test]
async fn basic_get_post_preserves_headers_path_body_and_records_metrics() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) =
        runtime_with_session(&target, Arc::clone(&metrics), |_| {}).await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    let (status, headers, body) = send_full(
        &runtime,
        ip,
        "GET",
        "/ok?secret=1&x=2",
        &[
            ("Host", "evil.example"),
            ("Connection", "X-Hop"),
            ("X-Hop", "drop"),
            ("Proxy-Connection", "keep-alive"),
            ("X-Custom", "a"),
            ("X-Multi", "1"),
            ("X-Multi", "2"),
            ("Authorization", "Bearer t"),
            ("X-Forwarded-Host", "evil.example"),
            ("Accept-Encoding", "gzip"),
        ],
        b"",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("v")
    );
    assert!(!headers.contains_key("connection"));
    assert!(!headers.contains_key("transfer-encoding"));
    let captured = target.captured();
    let first = captured.first().expect("first captured request");
    assert_eq!(first.method, "GET");
    assert_eq!(first.target, "/ok?secret=1&x=2", "raw path+query preserved");
    assert!(first.body.is_empty());
    let get_header = |name: &str| -> Vec<&str> {
        first
            .headers
            .iter()
            .filter(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
            .collect()
    };
    assert_eq!(get_header("x-custom"), vec!["a"]);
    assert_eq!(get_header("x-multi"), vec!["1", "2"]);
    assert_eq!(get_header("authorization"), vec!["Bearer t"]);
    assert_eq!(get_header("x-forwarded-host"), vec!["evil.example"]);
    assert_eq!(get_header("accept-encoding"), vec!["gzip"]);
    assert!(
        get_header("x-hop").is_empty(),
        "Connection-listed header stripped"
    );
    assert!(get_header("proxy-connection").is_empty());
    assert!(
        get_header("x-forwarded-for").is_empty(),
        "proxy adds no X-Forwarded-*"
    );
    let expected_host = format!("127.0.0.1:{}", target.addr.port());
    assert_eq!(
        get_header("host"),
        vec![expected_host.as_str()],
        "Host rewritten to configured target authority"
    );

    let payload = pattern(256, 7);
    let (status, headers, echo_body) = send_full(
        &runtime,
        ip,
        "POST",
        "/echo?x=1",
        &[("X-Custom", "v")],
        &payload,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get("x-echo").and_then(|v| v.to_str().ok()),
        Some("yes")
    );
    assert_eq!(echo_body.as_ref(), payload.as_slice());
    let captured = target.captured();
    assert_eq!(captured.len(), 2);
    assert_eq!(captured[1].method, "POST");
    assert_eq!(captured[1].target, "/echo?x=1");
    assert_eq!(captured[1].body, payload);

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 2);
    assert_eq!(total(&snap, "requests.completed"), 2);
    assert_eq!(total(&snap, "requests.failed"), 0);
    assert_eq!(total(&snap, "http.blocked"), 0);
    assert_eq!(total(&snap, "http.requestBytes"), 256);
    assert_eq!(total(&snap, "http.responseBytes"), 266);
    assert_eq!(total(&snap, "target.requests"), 2);
    assert_eq!(total(&snap, "target.responseBytes"), 266);
    assert_eq!(total(&snap, "target.failures"), 0);
    assert_eq!(total(&snap, "errors"), 0);
    assert_eq!(method_count(&snap, "GET"), 1);
    assert_eq!(method_count(&snap, "POST"), 1);
    assert_eq!(class_count(&snap, "2xx"), 2);
    assert_eq!(class_count(&snap, "target.2xx"), 2);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    assert_eq!(gauge(&snap, "connectedClients"), 1);
    assert_eq!(gauge(&snap, "tunnel.active"), 1);
    assert_eq!(bucket(&snap, "latency.server.total"), 2);
    assert_eq!(bucket(&snap, "latency.target.total"), 2);
    assert_eq!(bucket(&snap, "size.request.total"), 2);
    assert_eq!(bucket(&snap, "size.response.total"), 2);
    assert_eq!(
        instance_total(&snap, runtime.instance_id(), "http.requests"),
        2
    );
    assert_eq!(
        instance_total(&snap, runtime.instance_id(), "requests.completed"),
        2
    );
    assert_eq!(
        instance_total(&snap, runtime.instance_id(), "target.requests"),
        2
    );
    let ip_row = snap
        .global
        .ips
        .iter()
        .find(|row| row.ip == TEST_IP)
        .expect("per-IP row");
    assert_eq!(ip_row.requests, 2);
    assert_eq!(ip_row.request_bytes, 256);
    assert_eq!(ip_row.response_bytes, 266);
    assert_eq!(ip_row.errors, 0);
    let path_ok = snap
        .global
        .paths
        .iter()
        .find(|row| row.path == "/ok")
        .expect("path /ok");
    assert_eq!(path_ok.requests, 1);
    assert_eq!(path_ok.response_bytes, 10);
    let path_echo = snap
        .global
        .paths
        .iter()
        .find(|row| row.path == "/echo")
        .expect("path /echo");
    assert_eq!(path_echo.requests, 1);
    assert_eq!(path_echo.response_bytes, 256);
}

#[tokio::test]
async fn no_client_waits_for_client_reconnect_window_then_dispatches() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let mut config = base_config(target.addr.port());
    config.max_concurrent_requests = 1;
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    // 无客户端请求进入等待窗口；等待期间不占用并发名额（max_concurrent_requests=1 时
    // 另一个无效方法请求仍能立即完成 405，而不是 CONCURRENCY_LIMIT）。
    let waiter_runtime = Arc::clone(&runtime);
    let waiter =
        tokio::spawn(async move { send_full(&waiter_runtime, ip, "GET", "/ok", &[], b"").await });
    tokio::time::sleep(Duration::from_millis(120)).await;
    let (status, _, _) = tokio::time::timeout(
        Duration::from_secs(1),
        send_full(&runtime, ip, "CONNECT", "/ok", &[], b""),
    )
    .await
    .expect(
        "invalid-method request must not wait for client and must not be blocked by concurrency",
    );
    assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);

    // 窗口内客户端接入：等待中的请求被唤醒并成功派发。
    let (session, _driver) = create_session(
        runtime.tunnel_settings(),
        Arc::clone(&metrics),
        "late-client",
    )
    .await;
    let _lease = runtime.add_client(session);
    let started = Instant::now();
    let (status, _, body) = tokio::time::timeout(Duration::from_secs(2), waiter)
        .await
        .expect("waiting request completes after client connects")
        .expect("join");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "must resume immediately after client connect"
    );
    assert_eq!(target.captured().len(), 1);
}

#[tokio::test]
async fn concurrent_no_client_requests_all_wake_and_dispatch_after_connect() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let config = base_config(target.addr.port());
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    let mut waiters = Vec::new();
    for _ in 0..3 {
        let rt = Arc::clone(&runtime);
        waiters.push(tokio::spawn(async move {
            send_full(&rt, ip, "GET", "/ok", &[], b"").await
        }));
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    let (session, _driver) = create_session(
        runtime.tunnel_settings(),
        Arc::clone(&metrics),
        "late-client",
    )
    .await;
    let _lease = runtime.add_client(session);
    for waiter in waiters {
        let (status, _, body) = tokio::time::timeout(Duration::from_secs(3), waiter)
            .await
            .expect("waiting request completes")
            .expect("join");
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_ref(), b"0123456789");
    }
    assert_eq!(target.captured().len(), 3);
}

#[tokio::test]
async fn no_client_wait_is_cancelled_immediately_on_instance_stop() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let config = base_config(target.addr.port());
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    let waiter_runtime = Arc::clone(&runtime);
    let waiter =
        tokio::spawn(async move { send_full(&waiter_runtime, ip, "GET", "/ok", &[], b"").await });
    tokio::time::sleep(Duration::from_millis(120)).await;
    let started = Instant::now();
    runtime.request_stop();
    let (status, _, body) = tokio::time::timeout(Duration::from_secs(1), waiter)
        .await
        .expect("stop must wake waiting request promptly")
        .expect("join");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_code(&body), "SERVICE_UNAVAILABLE");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "stop must not wait for no-client window"
    );
    assert!(target.captured().is_empty());
}

#[tokio::test]
async fn no_client_method_whitelist_and_body_limits() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let mut config = base_config(target.addr.port());
    config.max_request_body_bytes = 1024;
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    // 无客户端：GET 无体与 POST 空体均在读完体后、派发前等待无客户端窗口（约 3s），
    // 窗口耗尽仍无客户端才返回 503 NO_CLIENT_CONNECTED。
    let started = Instant::now();
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let waited = started.elapsed();
    assert!(
        waited >= Duration::from_millis(2_800) && waited < Duration::from_secs(5),
        "no-client wait window should be ~3s, got {waited:?}"
    );
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(error_code(&body), "NO_CLIENT_CONNECTED");
    assert!(
        target.captured().is_empty(),
        "no client => target not contacted"
    );
    let (status, _, body) = send_full(&runtime, ip, "POST", "/echo", &[], b"").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_code(&body), "NO_CLIENT_CONNECTED");

    // 接入真实客户端（真实 run_client_connection → 本机目标）。
    let (session, _driver) =
        create_session(runtime.tunnel_settings(), Arc::clone(&metrics), "client-1").await;
    let _lease = runtime.add_client(session);

    // 1024 字节（= 上限）POST 正常转发。
    let ok_payload = pattern(1024, 9);
    let (status, _headers, body) = send_full(&runtime, ip, "POST", "/echo", &[], &ok_payload).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), ok_payload.as_slice());
    let target_count_after_ok = target.captured().len();
    assert_eq!(target_count_after_ok, 1);

    // 1025 字节带 Content-Length → 413 PAYLOAD_TOO_LARGE，目标不收到请求。
    let (status, headers, body) =
        send_full(&runtime, ip, "POST", "/echo", &[], &vec![b'x'; 1025]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(error_code(&body), "PAYLOAD_TOO_LARGE");
    assert_eq!(
        target.captured().len(),
        target_count_after_ok,
        "413 not forwarded"
    );
    let _ = body;

    // 分块（无 Content-Length）2048 字节 > 1024 → 逐块读到超限立即 413，不转发。
    let response = handle_request(
        Arc::clone(&runtime),
        ip,
        stream_request(
            "/echo",
            vec![Bytes::from(vec![b'x'; 1200]), Bytes::from(vec![b'y'; 848])],
        ),
    )
    .await;
    let (parts, body) = response.into_parts();
    assert_eq!(parts.status, StatusCode::PAYLOAD_TOO_LARGE);
    let body = body.collect().await.expect("collect 413").to_bytes();
    assert_eq!(error_code(&body), "PAYLOAD_TOO_LARGE");
    assert_eq!(target.captured().len(), target_count_after_ok);

    // 分块 600+424=1024 字节 ≤上限 → 正常转发，目标收到合并后的完整字节。
    let response = handle_request(
        Arc::clone(&runtime),
        ip,
        stream_request(
            "/echo",
            vec![Bytes::from(vec![b'a'; 600]), Bytes::from(vec![b'b'; 424])],
        ),
    )
    .await;
    let (parts, body) = response.into_parts();
    assert_eq!(parts.status, StatusCode::OK);
    let body = body
        .collect()
        .await
        .expect("collect chunked echo")
        .to_bytes();
    let mut expected = vec![b'a'; 600];
    expected.extend(vec![b'b'; 424]);
    assert_eq!(body.as_ref(), expected.as_slice());
    assert_eq!(target.captured().len(), 2);

    // 方法白名单：CONNECT/TRACE/BREW/小写 get → 405 + Allow + JSON；不读体、不转发。
    for method in ["CONNECT", "TRACE", "BREW", "get"] {
        let uri = if method == "CONNECT" {
            "http://evil.example:443"
        } else {
            "/ok"
        };
        let (status, headers, body) =
            send_full(&runtime, ip, method, uri, &[], &[b'z'; 2048]).await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
        assert_eq!(
            headers.get("allow").and_then(|v| v.to_str().ok()),
            Some("GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS")
        );
        assert_eq!(
            headers.get("content-type").and_then(|v| v.to_str().ok()),
            Some("application/json; charset=utf-8")
        );
        assert_eq!(error_code(&body), "METHOD_NOT_ALLOWED", "{method}");
    }
    assert_eq!(target.captured().len(), 2, "405 methods never reach target");

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 10);
    assert_eq!(total(&snap, "requests.completed"), 2);
    assert_eq!(total(&snap, "requests.failed"), 8);
    assert_eq!(total(&snap, "http.requestBytes"), 2048);
    assert_eq!(total(&snap, "http.responseBytes"), 2048);
    assert_eq!(total(&snap, "http.blocked"), 0);
    assert_eq!(total(&snap, "target.requests"), 2);
    assert_eq!(total(&snap, "target.responseBytes"), 2048);
    assert_eq!(
        total(&snap, "errors"),
        0,
        "no_client/413/405 are proxy rejection classes"
    );
    assert_eq!(class_count(&snap, "2xx"), 2);
    assert_eq!(class_count(&snap, "4xx"), 6);
    assert_eq!(class_count(&snap, "5xx"), 2);
    assert_eq!(method_count(&snap, "GET"), 1);
    assert_eq!(method_count(&snap, "POST"), 5);
    assert_eq!(method_count(&snap, "CONNECT"), 1);
    assert_eq!(method_count(&snap, "TRACE"), 1);
    assert_eq!(method_count(&snap, "OTHER"), 2);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    assert_eq!(gauge(&snap, "connectedClients"), 1);
}

#[tokio::test]
async fn whitelist_blocks_with_text_and_hot_update_applies() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) =
        runtime_with_session(&target, Arc::clone(&metrics), |_| {}).await;
    let loopback: IpAddr = TEST_IP.parse().expect("ip");
    let allowed: IpAddr = "10.1.2.3".parse().expect("ip");
    let mapped: IpAddr = "::ffff:10.1.2.3".parse().expect("mapped ip");
    let mut config = base_config(target.addr.port());
    config.ip_whitelist = vec!["10.0.0.0/8".to_owned()];
    runtime.update_hot(&config, true);

    let (status, headers, body) = send_full(&runtime, loopback, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("text/plain")
    );
    assert_eq!(body.as_ref(), b"Forbidden: IP not allowed");
    assert!(
        target.captured().is_empty(),
        "blocked request never contacts target"
    );

    let (status, _, body) = send_full(&runtime, allowed, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    let (status, _, body) = send_full(&runtime, mapped, "GET", "/ok", &[], b"").await;
    assert_eq!(
        status,
        StatusCode::OK,
        "IPv4-mapped IPv6 normalized before whitelist match"
    );
    assert_eq!(body.as_ref(), b"0123456789");
    assert_eq!(target.captured().len(), 2);

    // 热更新为空白名单：默认拒绝（不放行任何来源），新请求立即按新规则执行（无需重启）。
    config.ip_whitelist = Vec::new();
    runtime.update_hot(&config, true);
    let (status, _, _) = send_full(&runtime, loopback, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(target.captured().len(), 2);

    let snap = snapshot(&metrics);
    assert_eq!(
        total(&snap, "http.requests"),
        2,
        "blocked request not admitted"
    );
    assert_eq!(total(&snap, "requests.completed"), 2);
    assert_eq!(total(&snap, "requests.failed"), 0);
    assert_eq!(total(&snap, "http.blocked"), 2);
    assert_eq!(total(&snap, "target.requests"), 2);
    assert_eq!(class_count(&snap, "2xx"), 2);
    assert_eq!(class_count(&snap, "4xx"), 0);
    assert_eq!(total(&snap, "errors"), 0);
    let loopback_row = snap
        .global
        .ips
        .iter()
        .find(|row| row.ip == TEST_IP)
        .expect("loopback row");
    assert_eq!(loopback_row.blocked, 2);
    assert_eq!(loopback_row.requests, 0);
    let allowed_row = snap
        .global
        .ips
        .iter()
        .find(|row| row.ip == "10.1.2.3")
        .expect("allowed row");
    assert_eq!(allowed_row.requests, 2);
    assert_eq!(allowed_row.response_bytes, 20);
    let path_row = snap
        .global
        .paths
        .iter()
        .find(|row| row.path == "/ok")
        .expect("path row");
    assert_eq!(path_row.requests, 2);
    assert_eq!(path_row.response_bytes, 20);
}

#[tokio::test]
async fn concurrency_limit_rejects_third_request_and_sse_holds_slot_until_end() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) = runtime_with_session(&target, Arc::clone(&metrics), |cfg| {
        cfg.max_concurrent_requests = 2;
    })
    .await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    let runtime_a = Arc::clone(&runtime);
    let slow_a =
        tokio::spawn(async move { send_full(&runtime_a, ip, "GET", "/slow/300", &[], b"").await });
    let runtime_b = Arc::clone(&runtime);
    let slow_b =
        tokio::spawn(async move { send_full(&runtime_b, ip, "GET", "/slow/300", &[], b"").await });
    // 等待两个慢请求已接纳并占用名额（目标收到 2 个 /slow/300）。
    let mut admitted = false;
    for _ in 0..200 {
        if runtime.inflight() == 2 && target.captured().len() >= 2 {
            admitted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(admitted, "two slow requests must occupy both slots");
    let third_started = Instant::now();
    let (status, _, body) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(third_started.elapsed() < Duration::from_millis(500));
    assert_eq!(error_code(&body), "CONCURRENCY_LIMIT");
    assert_eq!(target.captured().len(), 2, "third request not forwarded");
    let (status_a, _, body_a) = slow_a.await.expect("join a");
    let (status_b, _, body_b) = slow_b.await.expect("join b");
    assert_eq!(status_a, StatusCode::OK);
    assert_eq!(status_b, StatusCode::OK);
    assert_eq!(body_a.as_ref(), b"slow-ok");
    assert_eq!(body_b.as_ref(), b"slow-ok");
    assert_eq!(runtime.inflight(), 0);
    let (status, _, _) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::OK);

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 4);
    assert_eq!(total(&snap, "requests.completed"), 3);
    assert_eq!(total(&snap, "requests.failed"), 1);
    assert_eq!(total(&snap, "target.requests"), 3);
    assert_eq!(class_count(&snap, "5xx"), 1);
    assert_eq!(
        total(&snap, "errors"),
        0,
        "CONCURRENCY_LIMIT not an error category"
    );
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    // 被并发上限拒绝的请求在 request_admitted 中短暂计入 in-flight 后立即 request_failed_ctx
    // （http.requests/failed/5xx 计数契约），因此峰值可能为 limit+1；至少达到 maxConcurrentRequests。
    assert!(gauge_peak(&snap, "requests.inFlight") >= 2);
}

#[tokio::test]
async fn sse_stream_holds_concurrency_slot_until_consumed() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) = runtime_with_session(&target, Arc::clone(&metrics), |cfg| {
        cfg.max_concurrent_requests = 1;
    })
    .await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    let response = handle_request(
        Arc::clone(&runtime),
        ip,
        full_request("GET", "/sse/5", &[], b""),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        runtime.inflight(),
        1,
        "SSE body holds the slot until consumed/ended"
    );
    // 流尚未读完：并发名额被 SSE 占用，新请求立即 503 CONCURRENCY_LIMIT。
    let (status, _, body) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_code(&body), "CONCURRENCY_LIMIT");
    // 消费完整 SSE 流 → 名额释放。
    let (parts, body) = response.into_parts();
    assert_eq!(parts.status, StatusCode::OK);
    let sse_bytes = body.collect().await.expect("collect SSE").to_bytes();
    let expected: Vec<u8> = (0..5u32)
        .flat_map(|index| format!("data: e{index}\n\n").into_bytes())
        .collect();
    assert_eq!(sse_bytes.as_ref(), expected.as_slice());
    assert_eq!(runtime.inflight(), 0);
    let (status, _, _) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::OK);

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 3);
    assert_eq!(total(&snap, "requests.completed"), 2);
    assert_eq!(total(&snap, "requests.failed"), 1);
    assert_eq!(total(&snap, "sse.streams.started"), 1);
    assert_eq!(total(&snap, "sse.streams.completed"), 1);
    assert_eq!(total(&snap, "sse.streams.aborted"), 0);
    assert_eq!(total(&snap, "sse.events"), 5);
    assert_eq!(total(&snap, "sse.bytes"), 50);
    assert_eq!(total(&snap, "target.sseEvents"), 5);
    assert_eq!(total(&snap, "target.sseBytes"), 50);
    assert_eq!(total(&snap, "http.responseBytes"), 50 + 10);
    assert_eq!(total(&snap, "target.requests"), 2);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
}

#[tokio::test]
async fn buffered_fidelity_status_headers_head_204_304_empty_gzip_raw_path_and_big_body() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) =
        runtime_with_session(&target, Arc::clone(&metrics), |_| {}).await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    // raw path+query 逐字符保真（%2F 大小写、点段、重复斜杠、重复参数、空值）。
    let raw_path = "/echo%2F1//a/../b?x=%20&x=2&y=";
    let (status, _, body) = send_full(&runtime, ip, "GET", raw_path, &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body.as_ref(),
        format!("GET {raw_path}").as_bytes(),
        "target receives raw path+query verbatim"
    );
    let captured = target.captured();
    assert_eq!(captured.last().expect("captured").target, raw_path);

    // absolute-form URI：只取 path_and_query 转发到配置目标；Host 为配置目标 authority，不连接 evil。
    let (status, _, body) = send_full(
        &runtime,
        ip,
        "GET",
        "https://evil.example:444/echo-abs/path?q=1",
        &[
            ("Host", "evil.example"),
            ("X-Forwarded-Host", "evil.example"),
        ],
        b"",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"GET /echo-abs/path?q=1");
    {
        let captured = target.captured();
        let last = captured.last().expect("captured absolute-form");
        assert_eq!(last.target, "/echo-abs/path?q=1");
        let hosts: Vec<&str> = last
            .headers
            .iter()
            .filter(|(name, _)| name == "host")
            .map(|(_, value)| value.as_str())
            .collect();
        let expected_host = format!("127.0.0.1:{}", target.addr.port());
        assert_eq!(
            hosts,
            vec![expected_host.as_str()],
            "evil.example authority ignored"
        );
        let forwarded_hosts: Vec<&str> = last
            .headers
            .iter()
            .filter(|(name, _)| name == "x-forwarded-host")
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(
            forwarded_hosts,
            vec!["evil.example"],
            "caller header untouched, never used for routing"
        );
    }

    // 目标状态码/头/体原样透传；多值 Set-Cookie 保序；302 不跟随。
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/status/201", &[], b"").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body.as_ref(), b"target-body-201");
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("v")
    );
    assert_eq!(header_values(&headers, "set-cookie"), vec!["a=1", "b=2"]);
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/status/302", &[], b"").await;
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(
        headers.get("location").and_then(|v| v.to_str().ok()),
        Some("/elsewhere")
    );
    assert_eq!(body.as_ref(), b"redirect-body");
    let (status, _, body) = send_full(&runtime, ip, "GET", "/status/404", &[], b"").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body.as_ref(), b"target-body-404");
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/status/503", &[], b"").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body.as_ref(), b"target-body-503");
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("v")
    );
    assert!(
        target
            .captured()
            .iter()
            .all(|request| request.target != "/elsewhere"),
        "302 is relayed, never followed"
    );

    // 204/304 无体语义；304 保留目标 Content-Length；304/204 不凭空产生响应体。
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/status/204", &[], b"").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(body.is_empty());
    assert!(!headers.contains_key("transfer-encoding"));
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/status/304", &[], b"").await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("77"),
        "304 preserves target Content-Length"
    );
    // 空体 200。
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/empty", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert!(
        !headers.contains_key("content-length"),
        "buffered 200 lets hyper derive Content-Length"
    );
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("empty")
    );

    // HEAD：无体、保留目标 Content-Length。
    let (status, headers, body) = send_full(&runtime, ip, "HEAD", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("4321")
    );
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("head")
    );
    {
        let captured = target.captured();
        let last = captured.last().expect("captured HEAD");
        assert_eq!(last.method, "HEAD");
        assert_eq!(last.target, "/ok");
        assert!(last.body.is_empty());
    }

    // 响应头过滤：移除 Connection 逐项列出的 X-Remove 及 Keep-Alive/Upgrade/Proxy-Authenticate；
    // 其余 X-Resp/Set-Cookie/Content-Type 原样。
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/resp-filter", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"filter-me");
    for gone in [
        "connection",
        "x-remove",
        "keep-alive",
        "upgrade",
        "proxy-authenticate",
        "transfer-encoding",
    ] {
        assert!(
            !headers.contains_key(gone),
            "response header {gone} must be stripped"
        );
    }
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("v")
    );
    assert_eq!(header_values(&headers, "set-cookie"), vec!["a=1", "b=2"]);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("text/plain")
    );
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        None,
        "buffered response Content-Length is rebuilt by hyper"
    );

    // gzip 字节不透明、Content-Encoding 保留；代理不自动添加 Accept-Encoding。
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/gzip-ish", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    let mut expected_gzip = vec![0x1f, 0x8b, 0x08, 0x00];
    expected_gzip.extend_from_slice(&pattern(96, 5));
    assert_eq!(body.as_ref(), expected_gzip.as_slice());
    assert_eq!(
        headers
            .get("content-encoding")
            .and_then(|v| v.to_str().ok()),
        Some("gzip")
    );
    assert_eq!(
        headers.get("x-opaque").and_then(|v| v.to_str().ok()),
        Some("1")
    );
    {
        let captured = target.captured();
        let last = captured.last().expect("captured gzip request");
        assert_eq!(last.target, "/gzip-ish");
        assert!(
            last.headers
                .iter()
                .all(|(name, _)| name != "accept-encoding"),
            "proxy must not inject Accept-Encoding"
        );
    }

    // 大缓冲响应（150 KB）逐字节一致；目标原始字节无改写。
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/big/150000", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get("x-big").and_then(|v| v.to_str().ok()),
        Some("yes")
    );
    assert_eq!(body.len(), 150_000);
    assert_eq!(body.as_ref(), pattern(150_000, 41).as_slice());

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 13);
    assert_eq!(total(&snap, "requests.completed"), 13);
    assert_eq!(total(&snap, "requests.failed"), 0);
    assert_eq!(total(&snap, "target.failures"), 0);
    assert_eq!(total(&snap, "errors"), 0);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    assert!(snap
        .global
        .ips
        .iter()
        .any(|row| row.ip == TEST_IP && row.errors == 0));
}

#[tokio::test]
async fn sse_normal_metrics_target_error_and_downstream_cancel() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) =
        runtime_with_session(&target, Arc::clone(&metrics), |_| {}).await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    // A. 正常 SSE：3 个事件、每个 10 字节；逐帧及时到达；结束为干净 None。
    let started = Instant::now();
    let response = handle_request(
        Arc::clone(&runtime),
        ip,
        full_request("GET", "/sse/3", &[], b""),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .contains("text/event-stream"));
    assert_eq!(
        response
            .headers()
            .get("x-sse")
            .and_then(|v| v.to_str().ok()),
        Some("yes")
    );
    assert!(!response.headers().contains_key("content-length"));
    assert!(
        !response.headers().contains_key("transfer-encoding"),
        "hyper sets chunked on wire"
    );
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "headers delivered before stream ends"
    );
    let mut body = response.into_body();
    let mut collected = Vec::new();
    let mut frame_count = 0usize;
    let mut first_frame_at: Option<Duration> = None;
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .expect("SSE frame arrives promptly (no buffering until end)");
        match frame {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    if first_frame_at.is_none() {
                        first_frame_at = Some(started.elapsed());
                    }
                    frame_count += 1;
                    collected.extend_from_slice(&data);
                }
            }
            Some(Err(err)) => panic!("normal SSE ended with body error: {err}"),
            None => break,
        }
    }
    assert_eq!(
        frame_count, 3,
        "each target event is delivered as one SSE chunk/event"
    );
    let expected: Vec<u8> = (0..3u32)
        .flat_map(|index| format!("data: e{index}\n\n").into_bytes())
        .collect();
    assert_eq!(collected, expected);
    assert!(
        first_frame_at.expect("first frame seen") < Duration::from_millis(500),
        "first event delivered promptly while stream still open"
    );
    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 1);
    assert_eq!(total(&snap, "requests.completed"), 1);
    assert_eq!(total(&snap, "requests.failed"), 0);
    assert_eq!(total(&snap, "sse.streams.started"), 1);
    assert_eq!(total(&snap, "sse.streams.completed"), 1);
    assert_eq!(total(&snap, "sse.streams.aborted"), 0);
    assert_eq!(total(&snap, "sse.events"), 3);
    assert_eq!(total(&snap, "sse.bytes"), 30);
    assert_eq!(total(&snap, "target.sseEvents"), 3);
    assert_eq!(total(&snap, "target.sseBytes"), 30);
    assert_eq!(total(&snap, "target.requests"), 1);
    assert_eq!(total(&snap, "target.responseBytes"), 30);
    assert_eq!(total(&snap, "http.responseBytes"), 30);
    assert_eq!(total(&snap, "errors"), 0);
    assert_eq!(class_count(&snap, "2xx"), 1);
    assert_eq!(class_count(&snap, "target.2xx"), 1);
    assert_eq!(bucket(&snap, "duration.sse.total"), 1);
    assert_eq!(bucket(&snap, "duration.targetSse.total"), 1);
    assert_eq!(
        bucket(&snap, "latency.server.total"),
        0,
        "SSE does not add latency.server"
    );
    assert_eq!(
        bucket(&snap, "latency.target.total"),
        0,
        "SSE target uses duration.targetSse"
    );
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    let ip_row = snap
        .global
        .ips
        .iter()
        .find(|row| row.ip == TEST_IP)
        .expect("per-IP row");
    assert_eq!(ip_row.requests, 1);
    assert_eq!(ip_row.response_bytes, 30);
    let path_row = snap
        .global
        .paths
        .iter()
        .find(|row| row.path == "/sse/#")
        .expect("normalized path /sse/#");
    assert_eq!(path_row.requests, 1);
    assert_eq!(path_row.response_bytes, 30);

    // B. 目标在已发送 SSE 头与一个事件后异常断开：下游读到首块后必须观察到 body error（非干净结束）。
    let response = handle_request(
        Arc::clone(&runtime),
        ip,
        full_request("GET", "/sse-error", &[], b""),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let mut got = Vec::new();
    let mut got_error = false;
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(3), body.frame())
            .await
            .expect("SSE error stream terminates in time");
        match frame {
            Some(Ok(frame)) => {
                if let Ok(data) = frame.into_data() {
                    got.extend_from_slice(&data);
                }
            }
            Some(Err(_)) => {
                got_error = true;
                break;
            }
            None => break,
        }
    }
    assert_eq!(got, b"data: first\n\n");
    assert!(
        got_error,
        "target abnormal EOF must surface as downstream body error, not clean end"
    );
    // 等 target_outcome/sse_aborted 落账（事件循环调度）。
    let mut aborted_ready = false;
    for _ in 0..100 {
        let current = snapshot(&metrics);
        if total(&current, "sse.streams.aborted") == 1 && gauge(&current, "requests.inFlight") == 0
        {
            aborted_ready = true;
            // 尚未快照的指标已在此快照中读取：直接在该快照上做 B 阶段累计断言。
            assert_eq!(total(&current, "sse.streams.started"), 2);
            assert_eq!(total(&current, "sse.streams.completed"), 1);
            assert_eq!(total(&current, "sse.events"), 4);
            assert_eq!(total(&current, "sse.bytes"), 43);
            assert_eq!(total(&current, "target.sseEvents"), 4);
            assert_eq!(total(&current, "target.sseBytes"), 43);
            assert_eq!(total(&current, "target.failures"), 1);
            assert_eq!(error_count(&current, "target"), 1);
            assert_eq!(total(&current, "requests.failed"), 1);
            assert_eq!(total(&current, "requests.completed"), 1);
            assert_eq!(total(&current, "http.requests"), 2);
            assert_eq!(total(&current, "http.responseBytes"), 43);
            assert_eq!(total(&current, "target.requests"), 2);
            assert_eq!(gauge(&current, "requests.inFlight"), 0);
            assert_eq!(gauge(&current, "target.inFlight"), 0);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        aborted_ready,
        "SSE target-error terminal metrics must be recorded once"
    );
    // 上一轮循环最后一次 snap 已消耗周期；不会影响全局累计计数。

    // C. 下游中途断开持续 SSE：Drop 守卫取消上游（ABORT DOWNSTREAM_CLOSED）、释放名额、计 aborted。
    let response = handle_request(
        Arc::clone(&runtime),
        ip,
        full_request("GET", "/sse-infinite", &[], b""),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let mut body = response.into_body();
    let mut seen_chunk = false;
    for _ in 0..20 {
        let frame = tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .expect("infinite SSE first frame arrives");
        if let Some(Ok(frame)) = frame {
            if let Ok(data) = frame.into_data() {
                if !data.is_empty() {
                    seen_chunk = true;
                    break;
                }
            }
        }
    }
    assert!(
        seen_chunk,
        "infinite SSE produced at least one chunk before cancellation"
    );
    assert_eq!(
        runtime.inflight(),
        1,
        "SSE still open occupies its concurrency slot"
    );
    drop(body);
    let mut target_stopped = false;
    for _ in 0..200 {
        if target.sse_aborted.load(Ordering::SeqCst) {
            target_stopped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        target_stopped,
        "Drop guard must cancel upstream target request (ABORT -> client closes target conn)"
    );
    let mut final_snap: Option<SnapshotSet> = None;
    for _ in 0..200 {
        let current = snapshot(&metrics);
        if total(&current, "sse.streams.aborted") == 2 && gauge(&current, "requests.inFlight") == 0
        {
            final_snap = Some(current);
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let snap = final_snap.expect("downstream-cancel terminal metrics recorded");
    assert_eq!(total(&snap, "sse.streams.started"), 3);
    assert_eq!(total(&snap, "sse.streams.completed"), 1);
    assert_eq!(total(&snap, "sse.streams.aborted"), 2);
    assert_eq!(total(&snap, "requests.completed"), 1);
    assert_eq!(total(&snap, "requests.failed"), 2);
    assert_eq!(total(&snap, "http.requests"), 3);
    assert_eq!(
        total(&snap, "target.failures"),
        1,
        "downstream cancel must not count as target failure"
    );
    assert_eq!(
        error_count(&snap, "target"),
        1,
        "target error only from the target-aborted stream"
    );
    assert_eq!(error_count(&snap, "tunnel.client"), 0);
    assert_eq!(error_count(&snap, "tunnel.receive"), 0);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    assert_eq!(runtime.inflight(), 0);
}

#[tokio::test]
async fn tunnel_target_errors_map_502_504_and_metrics_credit_counted_once() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) = runtime_with_session(&target, Arc::clone(&metrics), |cfg| {
        cfg.target_response_header_timeout_ms = 100;
    })
    .await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    // 目标接受连接后不返回响应头即关闭：客户端 ABORT(TARGET_PROTOCOL_ERROR) → 502 BAD_GATEWAY。
    let (status, headers, body) =
        send_full(&runtime, ip, "GET", "/close-without-response", &[], b"").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(error_code(&body), "BAD_GATEWAY");

    // 目标 400ms 才回头，AUTH_OK 下发 targetResponseHeaderTimeoutMs=100 → 504 GATEWAY_TIMEOUT。
    let started = Instant::now();
    let (status, headers, body) = send_full(&runtime, ip, "GET", "/slow", &[], b"").await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(error_code(&body), "GATEWAY_TIMEOUT");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "timeout mapped promptly"
    );

    // 目标已发头后响应体中断（普通响应）：aborted_after_headers → 服务端返回 TargetFailedAfterHeaders → 502。
    let (status, _, body) = send_full(&runtime, ip, "GET", "/after-headers-error", &[], b"").await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(error_code(&body), "BAD_GATEWAY");

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 3);
    assert_eq!(total(&snap, "requests.failed"), 3);
    assert_eq!(total(&snap, "requests.completed"), 0);
    assert_eq!(total(&snap, "target.requests"), 3);
    assert_eq!(
        total(&snap, "target.failures"),
        3,
        "each target failure counted once"
    );
    assert_eq!(
        error_count(&snap, "target"),
        3,
        "proxy request_failed_ctx('target') consumed credits, no double count"
    );
    assert_eq!(total(&snap, "errors"), 3);
    assert_eq!(total(&snap, "http.responseBytes"), 0);
    assert_eq!(class_count(&snap, "5xx"), 3);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    let ip_row = snap
        .global
        .ips
        .iter()
        .find(|row| row.ip == TEST_IP)
        .expect("per-IP row");
    assert_eq!(ip_row.requests, 3);
    assert_eq!(
        ip_row.errors, 3,
        "per-IP errors once each (no double count)"
    );
    let expected_paths = ["/close-without-response", "/slow", "/after-headers-error"];
    for path in expected_paths {
        let row = snap
            .global
            .paths
            .iter()
            .find(|row| row.path == path)
            .expect("path row");
        assert_eq!(row.requests, 1, "path {path}");
        assert_eq!(row.errors, 1, "path {path} errors once");
    }
}

#[tokio::test]
async fn round_robin_balances_skips_closed_and_never_retries_a_failed_client() {
    let target_a = start_target("A").await;
    let target_b = start_target("B").await;
    let metrics = Arc::new(Metrics::enabled());
    let config = base_config(target_a.addr.port());
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let (lease_a, mut driver_a) = add_extra_session(
        &runtime,
        Arc::clone(&metrics),
        &config,
        target_a.addr.port(),
        "client-a",
    )
    .await;
    let (_lease_b, _driver_b) = add_extra_session(
        &runtime,
        Arc::clone(&metrics),
        &config,
        target_b.addr.port(),
        "client-b",
    )
    .await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");
    assert_eq!(runtime.connected_clients(), 2);

    // 6 个顺序请求按 round-robin 交替由 A/B 目标应答；每个请求只到达一个目标一次。
    let mut labels = Vec::new();
    for index in 0..6u32 {
        let (status, _, body) =
            send_full(&runtime, ip, "GET", &format!("/label?i={index}"), &[], b"").await;
        assert_eq!(status, StatusCode::OK);
        labels.push(String::from_utf8_lossy(&body).into_owned());
    }
    assert_eq!(labels, vec!["A", "B", "A", "B", "A", "B"]);
    assert_eq!(target_a.captured().len(), 3);
    assert_eq!(target_b.captured().len(), 3);
    let mut seen_targets: Vec<String> = target_a
        .captured()
        .into_iter()
        .chain(target_b.captured())
        .map(|request| request.target)
        .collect();
    seen_targets.sort();
    seen_targets.dedup();
    assert_eq!(
        seen_targets.len(),
        6,
        "each request forwarded exactly once (no duplicate delivery)"
    );

    // 断开客户端 A：池中仍由 B 服务；不自动重启实例；connectedClients 减少。
    driver_a.shutdown();
    let mut gone = false;
    for _ in 0..200 {
        if runtime.connected_clients() == 1 {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(gone, "closed session skipped/removed promptly");
    drop(lease_a);
    for index in 0..4u32 {
        let (status, _, body) = send_full(
            &runtime,
            ip,
            "GET",
            &format!("/label?after={index}"),
            &[],
            b"",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body.as_ref(), b"B");
    }
    assert_eq!(
        target_a.captured().len(),
        3,
        "closed client A receives no new requests"
    );
    assert_eq!(target_b.captured().len(), 7);

    // 新客户端接入恢复双客户端；两个目标重新都收到请求。
    let (_lease_a2, _driver_a2) = add_extra_session(
        &runtime,
        Arc::clone(&metrics),
        &config,
        target_a.addr.port(),
        "client-a2",
    )
    .await;
    assert_eq!(runtime.connected_clients(), 2);
    let mut recovered_labels = Vec::new();
    for index in 0..4u32 {
        let (status, _, body) = send_full(
            &runtime,
            ip,
            "GET",
            &format!("/label?recovered={index}"),
            &[],
            b"",
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        recovered_labels.push(String::from_utf8_lossy(&body).into_owned());
    }
    assert!(recovered_labels.contains(&"A".to_owned()));
    assert!(recovered_labels.contains(&"B".to_owned()));
    assert_eq!(target_a.captured().len(), 5);
    assert_eq!(target_b.captured().len(), 9);

    // 不重试：池中选中的客户端目标失败时不得改投另一个在线客户端。
    let target_good = start_target("GOOD").await;
    let mut config2 = base_config(target_good.addr.port());
    config2.target_connect_timeout_ms = 150;
    let metrics2 = Arc::new(Metrics::enabled());
    let runtime2 =
        ProxyRuntime::new(config2.id, &config2, Arc::clone(&metrics2)).expect("runtime2");
    // 先注册坏客户端（目标端口已释放），再注册好客户端。
    let dead_listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind dead port");
    let dead_port = dead_listener.local_addr().expect("dead addr").port();
    drop(dead_listener);
    let (_lease_bad, _driver_bad) = add_extra_session(
        &runtime2,
        Arc::clone(&metrics2),
        &config2,
        dead_port,
        "client-bad",
    )
    .await;
    let (_lease_good, _driver_good) = add_extra_session(
        &runtime2,
        Arc::clone(&metrics2),
        &config2,
        target_good.addr.port(),
        "client-good",
    )
    .await;
    let (status1, _, body1) = send_full(&runtime2, ip, "GET", "/label?bad=1", &[], b"").await;
    assert!(
        status1 == StatusCode::BAD_GATEWAY || status1 == StatusCode::GATEWAY_TIMEOUT,
        "dead target maps to 502/504, got {status1}"
    );
    assert!(matches!(
        error_code(&body1).as_str(),
        "BAD_GATEWAY" | "GATEWAY_TIMEOUT"
    ));
    assert_eq!(
        target_good.captured().len(),
        0,
        "failed client request must not be retried to GOOD"
    );
    let (status2, _, body2) = send_full(&runtime2, ip, "GET", "/label?good=1", &[], b"").await;
    assert_eq!(status2, StatusCode::OK);
    assert_eq!(body2.as_ref(), b"GOOD");
    assert_eq!(
        target_good.captured().len(),
        1,
        "exactly one target call for the good client request"
    );
    let snap2 = snapshot(&metrics2);
    assert_eq!(total(&snap2, "http.requests"), 2);
    assert_eq!(total(&snap2, "requests.completed"), 1);
    assert_eq!(total(&snap2, "requests.failed"), 1);
    assert_eq!(
        total(&snap2, "target.requests"),
        2,
        "bad request dispatched to its selected client, failed there"
    );
    assert_eq!(total(&snap2, "target.failures"), 1);
    assert_eq!(error_count(&snap2, "target"), 1);
    assert_eq!(total(&snap2, "errors"), 1);
    assert_eq!(gauge(&snap2, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap2, "target.inFlight"), 0);

    let snap = snapshot(&metrics);
    assert_eq!(gauge(&snap, "connectedClients"), 2);
    assert_eq!(total(&snap, "http.requests"), 14);
    assert_eq!(total(&snap, "requests.completed"), 14);
    assert_eq!(total(&snap, "requests.failed"), 0);
}

// ───────────────────────────── 真实 TLS 监听/客户端辅助 ─────────────────────────────

async fn tls_connect(addr: SocketAddr) -> tokio_rustls::client::TlsStream<TcpStream> {
    let connector = build_client_tls_connector("127.0.0.1", None, true).expect("tls connector");
    let name = server_name("127.0.0.1").expect("server name");
    let tcp = TcpStream::connect(addr).await.expect("tcp connect");
    connector.connect(name, tcp).await.expect("tls connect")
}

struct HttpsClient {
    sender: hyper::client::conn::http1::SendRequest<Full<Bytes>>,
    task: JoinHandle<()>,
}

impl Drop for HttpsClient {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl HttpsClient {
    async fn connect(addr: SocketAddr) -> Self {
        let tls = tls_connect(addr).await;
        let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
            .await
            .expect("hyper client handshake");
        let task = tokio::spawn(async move {
            let _ = conn.await;
        });
        Self { sender, task }
    }

    async fn request(
        &mut self,
        method: &str,
        uri: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> io::Result<(StatusCode, HeaderMap, Bytes)> {
        let mut builder = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).expect("method"))
            .uri(uri)
            .header("Host", "proxy.local");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(Full::new(Bytes::copy_from_slice(body)))
            .map_err(|err| io::Error::other(err.to_string()))?;
        let response = self
            .sender
            .send_request(request)
            .await
            .map_err(|err| io::Error::other(err.to_string()))?;
        let (parts, body) = response.into_parts();
        let bytes = body
            .collect()
            .await
            .map_err(|err| io::Error::other(err.to_string()))?
            .to_bytes();
        Ok((parts.status, parts.headers, bytes))
    }
}

async fn https_one(
    addr: SocketAddr,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> io::Result<(StatusCode, HeaderMap, Bytes)> {
    let mut client = HttpsClient::connect(addr).await;
    client.request(method, uri, headers, body).await
}

struct TlsInstance {
    proxy_addr: SocketAddr,
    tunnel_addr: SocketAddr,
    config: InstanceConfig,
    metrics: Arc<Metrics>,
    runtime: Arc<ProxyRuntime>,
    join: Option<JoinHandle<()>>,
    cancel: CancellationToken,
    temp_dir: std::path::PathBuf,
}

impl Drop for TlsInstance {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.temp_dir);
    }
}

impl TlsInstance {
    async fn start(target_port: u16, tune: impl FnOnce(&mut InstanceConfig)) -> Self {
        let temp_dir = std::env::temp_dir().join(format!("httpx-proxy-tls-{}", Uuid::new_v4()));
        let material = load_or_generate_server_tls(None, None, &temp_dir)
            .expect("generate self-signed TLS material");
        let proxy_std = std::net::TcpListener::bind("127.0.0.1:0").expect("bind proxy port");
        let tunnel_std = std::net::TcpListener::bind("127.0.0.1:0").expect("bind tunnel port");
        proxy_std.set_nonblocking(true).expect("proxy nonblocking");
        tunnel_std
            .set_nonblocking(true)
            .expect("tunnel nonblocking");
        let proxy_addr = proxy_std.local_addr().expect("proxy addr");
        let tunnel_addr = tunnel_std.local_addr().expect("tunnel addr");
        let mut config = base_config(target_port);
        config.proxy_port = proxy_addr.port();
        config.tunnel_port = tunnel_addr.port();
        config.name = "tls-instance".to_owned();
        tune(&mut config);
        let metrics = Arc::new(Metrics::enabled());
        let cancel = CancellationToken::new();
        let handles = spawn_instance_servers(
            config.id,
            config.clone(),
            InstanceListeners {
                proxy: proxy_std,
                tunnel: tunnel_std,
            },
            material.acceptor.clone(),
            material.tunnel_acceptor.clone(),
            Arc::clone(&metrics),
            cancel.clone(),
        )
        .expect("spawn instance servers");
        Self {
            proxy_addr,
            tunnel_addr,
            config,
            metrics,
            runtime: handles.runtime,
            join: Some(handles.join),
            cancel,
            temp_dir,
        }
    }

    async fn connect_tunnel(
        &self,
        client_id: &str,
    ) -> (JoinHandle<ClientRunError>, CancellationToken) {
        let mut tls = tls_connect(self.tunnel_addr).await;
        let auth_ok = perform_client_handshake(&mut tls, &self.config.tunnel_token, client_id)
            .await
            .expect("valid TLS tunnel handshake");
        let shutdown = CancellationToken::new();
        let task = tokio::spawn(run_client_connection(tls, auth_ok, shutdown.clone()));
        (task, shutdown)
    }
}

#[tokio::test]
async fn tls_listeners_auth_rejection_connect_disconnect_reconnect_and_stop_releases_ports() {
    let target = start_target("TLS").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;

    // 错误令牌经真实 TLS tunnel 端口：客户端 AUTH_FAILED；服务端 tunnel.client+1、opens 不增。
    let mut bad_tls = tls_connect(instance.tunnel_addr).await;
    let bad = perform_client_handshake(&mut bad_tls, "wrong-token-0000", "bad-client").await;
    match bad {
        Err(ClientHandshakeError::Rejected { code, .. }) => {
            assert_eq!(code, httpx_proto::RejectCode::AuthFailed);
        }
        other => panic!("expected AUTH_FAILED rejection, got {other:?}"),
    }
    drop(bad_tls);
    let mut rejected_ready = false;
    for _ in 0..100 {
        let snap = snapshot(&instance.metrics);
        if error_count(&snap, "tunnel.client") >= 1 {
            assert_eq!(total(&snap, "tunnel.opens"), 0);
            assert_eq!(gauge(&snap, "tunnel.active"), 0);
            rejected_ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(rejected_ready, "auth rejection recorded as tunnel.client");
    assert_eq!(instance.runtime.connected_clients(), 0);

    // 有效 TLS 客户端接入。
    let (first_task, first_shutdown) = instance.connect_tunnel("tls-client-1").await;
    let mut connected = false;
    for _ in 0..200 {
        if instance.runtime.connected_clients() == 1 {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(connected, "authenticated TLS client added to runtime pool");
    let snap = snapshot(&instance.metrics);
    assert_eq!(total(&snap, "tunnel.opens"), 1);
    assert_eq!(gauge(&snap, "tunnel.active"), 1);
    assert_eq!(gauge(&snap, "connectedClients"), 1);

    // 真实 HTTPS 客户端（同类自签证书 + insecure 客户端校验）：GET/POST keep-alive 同一连接。
    let mut https = HttpsClient::connect(instance.proxy_addr).await;
    let (status, headers, body) = https
        .request("GET", "/ok?secret=1", &[("X-Custom", "tls")], b"")
        .await
        .expect("HTTPS GET /ok");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("10")
    );
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("v")
    );
    let payload = pattern(512, 3);
    let (status, headers, body) = https
        .request("POST", "/echo", &[("X-Custom", "tls")], &payload)
        .await
        .expect("HTTPS POST /echo on keep-alive connection");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), payload.as_slice());
    assert_eq!(
        headers.get("content-length").and_then(|v| v.to_str().ok()),
        Some("512")
    );
    {
        let captured = target.captured();
        let last = captured.last().expect("captured TLS POST");
        assert_eq!(last.method, "POST");
        assert_eq!(last.target, "/echo");
        let hosts: Vec<&str> = last
            .headers
            .iter()
            .filter(|(name, _)| name == "host")
            .map(|(_, value)| value.as_str())
            .collect();
        let expected_host = format!("127.0.0.1:{}", target.addr.port());
        assert_eq!(hosts, vec![expected_host.as_str()]);
    }

    // 客户端停止（关闭 TLS 流）→ 池自动移除（≤2s）→ 下一个请求等待约 3s 窗口后 503 NO_CLIENT_CONNECTED。
    first_shutdown.cancel();
    let first_result = tokio::time::timeout(Duration::from_secs(3), first_task)
        .await
        .expect("client task exits")
        .expect("join");
    assert!(matches!(first_result, ClientRunError::Shutdown));
    let mut gone = false;
    for _ in 0..200 {
        if instance.runtime.connected_clients() == 0 {
            gone = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(gone, "disconnected client removed from pool");
    let (status, headers, body) = https
        .request("GET", "/ok", &[], b"")
        .await
        .expect("HTTPS request with no client");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(error_code(&body), "NO_CLIENT_CONNECTED");
    assert!(instance.runtime.connected_clients() == 0);
    // 新客户端重连（同端口同令牌）→ 恢复 200。
    let (second_task, _second_shutdown) = instance.connect_tunnel("tls-client-2").await;
    let mut reconnected = false;
    for _ in 0..200 {
        if instance.runtime.connected_clients() == 1 {
            reconnected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        reconnected,
        "new TLS client reconnects to same running instance"
    );
    let (status, _, body) = https
        .request("GET", "/ok", &[], b"")
        .await
        .expect("HTTPS after reconnect");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");

    // 挂起长请求中 stop：request_stop 后 keep-alive 新请求 503 SERVICE_UNAVAILABLE（不计入统计），
    // finish_stop(250ms) 宽限后强制关闭连接并在返回前释放两个端口。
    let proxy_addr = instance.proxy_addr;
    let hanging =
        tokio::spawn(async move { https_one(proxy_addr, "GET", "/never", &[], b"").await });
    let mut hang_dispatched = false;
    for _ in 0..200 {
        if instance.runtime.inflight() >= 1
            && target
                .captured()
                .iter()
                .any(|request| request.target == "/never")
        {
            hang_dispatched = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(hang_dispatched, "hanging request admitted and dispatched");
    instance.runtime.request_stop();
    let (status, _, body) = https
        .request("GET", "/ok", &[], b"")
        .await
        .expect("keep-alive request during stopping");
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(error_code(&body), "SERVICE_UNAVAILABLE");
    let stop_started = Instant::now();
    Arc::clone(&instance.runtime)
        .finish_stop(Duration::from_millis(250))
        .await;
    let stop_elapsed = stop_started.elapsed();
    assert!(
        stop_elapsed >= Duration::from_millis(200) && stop_elapsed < Duration::from_secs(2),
        "finish_stop honors grace then forces close: {stop_elapsed:?}"
    );
    let hanging_aborted = tokio::time::timeout(Duration::from_secs(2), hanging)
        .await
        .expect("hanging request task finishes")
        .expect("join");
    assert!(
        hanging_aborted.is_err()
            || !matches!(
                hanging_aborted.as_ref().map(|(status, _, _)| *status),
                Ok(StatusCode::OK)
            ),
        "hanging request must not complete 200 after forced stop"
    );
    let join_handle = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join_handle)
        .await
        .expect("accept tasks done")
        .expect("join accept tasks");
    // 端口已释放，可立即重新绑定。
    let rebound_proxy = std::net::TcpListener::bind(instance.proxy_addr);
    let rebound_tunnel = std::net::TcpListener::bind(instance.tunnel_addr);
    assert!(
        rebound_proxy.is_ok(),
        "proxy port released after finish_stop"
    );
    assert!(
        rebound_tunnel.is_ok(),
        "tunnel port released after finish_stop"
    );
    drop(rebound_proxy);
    drop(rebound_tunnel);
    // 第二个隧道客户端在 stop 时被关闭 → 任务退出，active 归零、connectedClients 0。
    let second_result = tokio::time::timeout(Duration::from_secs(2), second_task)
        .await
        .expect("stop closes tunnel client connection")
        .expect("join second client");
    assert!(matches!(second_result, ClientRunError::Disconnected(_)));
    let mut stopped_ready = false;
    for _ in 0..100 {
        let snap = snapshot(&instance.metrics);
        if gauge(&snap, "tunnel.active") == 0 && gauge(&snap, "connectedClients") == 0 {
            assert_eq!(total(&snap, "tunnel.opens"), 2);
            assert_eq!(total(&snap, "tunnel.closes"), 2);
            assert_eq!(total(&snap, "http.requests"), 5);
            assert_eq!(total(&snap, "requests.completed"), 3);
            assert_eq!(total(&snap, "requests.failed"), 2);
            assert_eq!(total(&snap, "target.requests"), 4);
            assert_eq!(total(&snap, "target.failures"), 0);
            assert_eq!(error_count(&snap, "target"), 0);
            assert!(error_count(&snap, "tunnel.client") >= 1);
            // 至少包含 no-client 的 503；强制停止时挂起请求若在取消前映射为 ClientGone 还会再有 502。
            assert!(class_count(&snap, "5xx") >= 1);
            assert_eq!(gauge(&snap, "requests.inFlight"), 0);
            assert_eq!(gauge(&snap, "target.inFlight"), 0);
            let info = snap
                .global
                .instances
                .iter()
                .find(|info| info.id == instance.config.id)
                .expect("instance info");
            assert_eq!(info.connected_clients, 0);
            stopped_ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(stopped_ready, "stop settles metrics to closed/zero gauges");
}

#[tokio::test]
async fn client_loss_during_inflight_request_returns_502_and_new_client_recovers() {
    let target = start_target("A").await;
    let metrics = Arc::new(Metrics::enabled());
    let config = base_config(target.addr.port());
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let (session, mut driver) =
        create_session(runtime.tunnel_settings(), Arc::clone(&metrics), "client-1").await;
    let lease = runtime.add_client(session);
    let ip: IpAddr = TEST_IP.parse().expect("ip");

    let runtime_request = Arc::clone(&runtime);
    let request_task =
        tokio::spawn(
            async move { send_full(&runtime_request, ip, "GET", "/never", &[], b"").await },
        );
    let mut dispatched = false;
    for _ in 0..300 {
        if runtime.inflight() >= 1
            && target
                .captured()
                .iter()
                .any(|request| request.target == "/never")
        {
            dispatched = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        dispatched,
        "hanging request dispatched to target before client loss"
    );
    assert_eq!(target.captured().len(), 1);

    // 客户端断连（关闭 TLS/duplex 流）：在途 request_with_ctx 返回 ClientGone → 代理 502 BAD_GATEWAY。
    driver.shutdown();
    let (status, headers, body) = tokio::time::timeout(Duration::from_secs(5), request_task)
        .await
        .expect("in-flight request must not hang after client loss")
        .expect("join request task");
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json; charset=utf-8")
    );
    assert_eq!(error_code(&body), "BAD_GATEWAY");
    assert_eq!(
        target.captured().len(),
        1,
        "no resend to any other client/target"
    );
    let mut removed = false;
    for _ in 0..200 {
        if runtime.connected_clients() == 0 {
            removed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(removed, "closed session not counted as connected");
    drop(lease);

    // 新客户端接入后实例仍 running，新请求成功。
    let (session2, _driver2) =
        create_session(runtime.tunnel_settings(), Arc::clone(&metrics), "client-2").await;
    let _lease2 = runtime.add_client(session2);
    assert_eq!(runtime.connected_clients(), 1);
    let (status, _, body) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");

    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 2);
    assert_eq!(total(&snap, "requests.completed"), 1);
    assert_eq!(total(&snap, "requests.failed"), 1);
    assert_eq!(
        total(&snap, "target.requests"),
        2,
        "interrupted /never and recovered /ok each dispatched exactly once"
    );
    assert_eq!(
        total(&snap, "target.failures"),
        0,
        "client loss is cancellation, not target failure"
    );
    assert_eq!(error_count(&snap, "target"), 0);
    assert!(
        error_count(&snap, "tunnel.client") >= 1,
        "ClientGone mapped to tunnel.client error category"
    );
    assert_eq!(class_count(&snap, "2xx"), 1);
    assert_eq!(class_count(&snap, "5xx"), 1);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    assert_eq!(gauge(&snap, "connectedClients"), 1);
}

#[tokio::test]
async fn external_cancel_closes_running_clients_and_stops_listeners() {
    let target = start_target("C").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let (task, _shutdown) = instance.connect_tunnel("cancel-client").await;
    let mut connected = false;
    for _ in 0..200 {
        if instance.runtime.connected_clients() == 1 {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(connected, "client connected before external cancel");
    let (status, _, body) = https_one(instance.proxy_addr, "GET", "/ok", &[], b"")
        .await
        .expect("HTTPS request before cancel");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");

    // 外部实例取消令牌：watcher 停 accept、关客户端、强制取消连接 → 客户端任务退出、端口释放。
    instance.cancel.cancel();
    let client_result = tokio::time::timeout(Duration::from_secs(3), task)
        .await
        .expect("tunnel client task exits after external cancel")
        .expect("join client task");
    assert!(matches!(client_result, ClientRunError::Disconnected(_)));
    let join_handle = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(3), join_handle)
        .await
        .expect("accept loops stop on external cancel")
        .expect("join accept tasks");
    let mut closed = false;
    for _ in 0..100 {
        if instance.runtime.connected_clients() == 0 {
            closed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(closed, "external cancel clears client pool");
    let rebound_proxy = std::net::TcpListener::bind(instance.proxy_addr);
    let rebound_tunnel = std::net::TcpListener::bind(instance.tunnel_addr);
    assert!(
        rebound_proxy.is_ok(),
        "proxy port released after external cancel"
    );
    assert!(
        rebound_tunnel.is_ok(),
        "tunnel port released after external cancel"
    );
    drop(rebound_proxy);
    drop(rebound_tunnel);
    // 后续 finish_stop 幂等收尾（运行时不泄漏任务），指标归零。
    Arc::clone(&instance.runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let snap = snapshot(&instance.metrics);
    assert_eq!(total(&snap, "tunnel.opens"), 1);
    assert_eq!(total(&snap, "tunnel.closes"), 1);
    assert_eq!(gauge(&snap, "tunnel.active"), 0);
    assert_eq!(gauge(&snap, "connectedClients"), 0);
    assert_eq!(total(&snap, "http.requests"), 1);
    assert_eq!(total(&snap, "requests.completed"), 1);
    assert_eq!(total(&snap, "requests.failed"), 0);
}

#[tokio::test]
async fn eight_mib_buffered_response_roundtrip_and_followup_small_request() {
    let target = start_target("BIG").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) =
        runtime_with_session(&target, Arc::clone(&metrics), |_| {}).await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");
    let started = Instant::now();
    let (status, headers, body) = tokio::time::timeout(
        Duration::from_secs(30),
        send_full(&runtime, ip, "GET", "/big/8388608", &[], b""),
    )
    .await
    .expect("8 MiB proxy response finishes in time");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get("x-big").and_then(|v| v.to_str().ok()),
        Some("yes")
    );
    assert_eq!(body.len(), 8_388_608);
    assert_eq!(body.as_ref(), pattern(8_388_608, 41).as_slice());
    assert!(
        started.elapsed() < Duration::from_secs(20),
        "8 MiB response relayed without pathological stalls"
    );
    let (status, _, small) = send_full(&runtime, ip, "GET", "/ok", &[], b"").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(small.as_ref(), b"0123456789");
    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 2);
    assert_eq!(total(&snap, "requests.completed"), 2);
    assert_eq!(total(&snap, "requests.failed"), 0);
    assert_eq!(total(&snap, "http.responseBytes"), 8_388_608 + 10);
    assert_eq!(total(&snap, "target.requests"), 2);
    assert_eq!(total(&snap, "target.responseBytes"), 8_388_608 + 10);
    assert_eq!(total(&snap, "target.failures"), 0);
    assert_eq!(total(&snap, "errors"), 0);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
    assert_eq!(bucket(&snap, "size.response.total"), 2);
}

#[tokio::test]
async fn plaintext_http_to_proxy_tls_port_never_gets_an_http_response() {
    let target = start_target("A").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let mut tcp = TcpStream::connect(instance.proxy_addr)
        .await
        .expect("plain tcp connect to proxy port");
    tcp.write_all(b"GET /ok HTTP/1.1\r\nHost: proxy.local\r\n\r\n")
        .await
        .expect("write plaintext request");
    tcp.flush().await.expect("flush");
    let mut buffer = [0u8; 128];
    if let Ok(Ok(n)) = tokio::time::timeout(Duration::from_secs(2), tcp.read(&mut buffer)).await {
        assert!(
            n == 0 || !buffer[..n].starts_with(b"HTTP/"),
            "plaintext request to TLS port must not receive an HTTP response"
        );
    }
    assert!(
        target.captured().is_empty(),
        "plaintext never reaches target"
    );
    assert_eq!(instance.runtime.connected_clients(), 0);
    Arc::clone(&instance.runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let join = instance.join.take().expect("join");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loop exits")
        .expect("join");
}

#[tokio::test]
async fn all_supported_methods_are_forwarded_with_method_preserved() {
    let target = start_target("M").await;
    let metrics = Arc::new(Metrics::enabled());
    let (runtime, _lease, _driver) =
        runtime_with_session(&target, Arc::clone(&metrics), |_| {}).await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");
    for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        let (status, _, body) = send_full(&runtime, ip, method, "/echo-method", &[], b"").await;
        assert_eq!(status, StatusCode::OK, "method {method}");
        if method == "HEAD" {
            assert!(body.is_empty(), "HEAD response has no body");
        } else {
            assert_eq!(
                body.as_ref(),
                format!("{method} /echo-method").as_bytes(),
                "method {method} preserved to target"
            );
        }
    }
    let captured = target.captured();
    let methods: Vec<&str> = captured
        .iter()
        .map(|request| request.method.as_str())
        .collect();
    assert_eq!(
        methods,
        vec!["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]
    );
    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 7);
    assert_eq!(total(&snap, "requests.completed"), 7);
    assert_eq!(total(&snap, "target.requests"), 7);
    assert_eq!(total(&snap, "errors"), 0);
    for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"] {
        assert_eq!(method_count(&snap, method), 1, "methods[{method}]");
    }
}

#[tokio::test]
async fn twenty_concurrent_posts_are_unique_and_forwarded_exactly_once() {
    let target_a = start_target("A").await;
    let target_b = start_target("B").await;
    let metrics = Arc::new(Metrics::enabled());
    let mut config = base_config(target_a.addr.port());
    config.max_concurrent_requests = 32;
    let runtime = ProxyRuntime::new(config.id, &config, Arc::clone(&metrics)).expect("runtime");
    let (_lease_a, _driver_a) = add_extra_session(
        &runtime,
        Arc::clone(&metrics),
        &config,
        target_a.addr.port(),
        "client-a",
    )
    .await;
    let (_lease_b, _driver_b) = add_extra_session(
        &runtime,
        Arc::clone(&metrics),
        &config,
        target_b.addr.port(),
        "client-b",
    )
    .await;
    let ip: IpAddr = TEST_IP.parse().expect("ip");
    let mut tasks = Vec::new();
    for index in 0..20u32 {
        let runtime_clone = Arc::clone(&runtime);
        tasks.push(tokio::spawn(async move {
            let payload = format!("unique-body-{index:02}").into_bytes();
            let path = format!("/echo?nonce={index}");
            let (status, _, body) = send_full(
                &runtime_clone,
                ip,
                "POST",
                &path,
                &[("X-Nonce", "n")],
                &payload,
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(
                body.as_ref(),
                payload.as_slice(),
                "response matches its own request"
            );
            (index, path, payload)
        }));
    }
    let mut completed = Vec::new();
    for task in tasks {
        completed.push(task.await.expect("join concurrent request"));
    }
    assert_eq!(completed.len(), 20);
    let captured_a = target_a.captured();
    let captured_b = target_b.captured();
    assert_eq!(
        captured_a.len(),
        10,
        "round-robin balances 20 concurrent requests"
    );
    assert_eq!(captured_b.len(), 10);
    assert_eq!(
        captured_a.len() + captured_b.len(),
        20,
        "each request forwarded exactly once"
    );
    let mut seen_targets: Vec<String> = captured_a
        .iter()
        .chain(captured_b.iter())
        .map(|request| request.target.clone())
        .collect();
    seen_targets.sort();
    seen_targets.dedup();
    assert_eq!(seen_targets.len(), 20);
    for index in 0..20u32 {
        let expected_path = format!("/echo?nonce={index}");
        let expected_body = format!("unique-body-{index:02}").into_bytes();
        let found_a = captured_a
            .iter()
            .filter(|request| request.target == expected_path && request.body == expected_body)
            .count();
        let found_b = captured_b
            .iter()
            .filter(|request| request.target == expected_path && request.body == expected_body)
            .count();
        assert_eq!(
            found_a + found_b,
            1,
            "request {index} delivered exactly once"
        );
    }
    let snap = snapshot(&metrics);
    assert_eq!(total(&snap, "http.requests"), 20);
    assert_eq!(total(&snap, "requests.completed"), 20);
    assert_eq!(total(&snap, "requests.failed"), 0);
    assert_eq!(total(&snap, "target.requests"), 20);
    assert_eq!(total(&snap, "target.failures"), 0);
    assert_eq!(total(&snap, "errors"), 0);
    assert_eq!(gauge(&snap, "requests.inFlight"), 0);
    assert_eq!(gauge(&snap, "target.inFlight"), 0);
}

// ───────────────────────────── t80 / F-01 回归：TLS 后慢头/半开连接与连接并发上限 ─────────────────────────────

/// 从原始 TLS 流持续读取，直到对端关闭（EOF/错误）或 `budget` 用尽；返回（已读字节，是否已关闭）。
async fn read_until_closed<S>(stream: &mut S, budget: Duration) -> (Vec<u8>, bool)
where
    S: AsyncRead + Unpin,
{
    let deadline = Instant::now() + budget;
    let mut output = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let now = Instant::now();
        if now >= deadline {
            return (output, false);
        }
        match tokio::time::timeout(deadline - now, stream.read(&mut buffer)).await {
            Ok(Ok(0)) => return (output, true),
            Ok(Ok(n)) => output.extend_from_slice(&buffer[..n]),
            Ok(Err(_)) => return (output, true),
            Err(_) => return (output, false),
        }
    }
}

#[tokio::test]
async fn tls_http_header_read_timeout_closes_silent_and_trickle_header_connections_and_releases_slots(
) {
    assert_eq!(
        HTTP_HEADER_READ_TIMEOUT, TLS_HANDSHAKE_TIMEOUT,
        "HTTP header deadline aligns with the 10s TLS handshake timeout"
    );
    let target = start_target("HDR-TIMEOUT").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let proxy_addr = instance.proxy_addr;
    let runtime = Arc::clone(&instance.runtime);
    let (tunnel_task, _tunnel_shutdown) = instance.connect_tunnel("header-timeout-client").await;
    let mut connected = false;
    for _ in 0..200 {
        if runtime.connected_clients() == 1 {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(connected, "tunnel client connected for /ok requests");
    let (status, _, body) = https_one(proxy_addr, "GET", "/ok", &[], b"")
        .await
        .expect("initial normal /ok");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");

    // 1) 完成 TLS 后完全不发 HTTP 头的连接；2) 完成 TLS 后只发首字节 'G'，之后每 400ms 仅发 1 字节
    //    'X'（永不出现 \r\n\r\n，且每次间隔远小于 10s，专门验证头读取总时限而不是按字节 idle 超时）。
    let silent = tls_connect(proxy_addr).await;
    let slow = tls_connect(proxy_addr).await;
    let (mut slow_read, mut slow_write) = tokio::io::split(slow);
    slow_write
        .write_all(b"G")
        .await
        .expect("write first partial header byte");
    slow_write.flush().await.expect("flush partial header");
    let started = Instant::now();
    let trickle_writes = Arc::new(AtomicUsize::new(0));
    let writes_for_task = Arc::clone(&trickle_writes);
    let trickle_task = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(400)).await;
            if slow_write.write_all(b"X").await.is_err() || slow_write.flush().await.is_err() {
                break;
            }
            writes_for_task.fetch_add(1, Ordering::Relaxed);
        }
    });
    let mut active_two = false;
    for _ in 0..400 {
        if runtime.active_proxy_connections() == 2 {
            active_two = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        active_two,
        "silent + trickle TLS connections occupy two proxy connection tasks, got {}",
        runtime.active_proxy_connections()
    );

    // 两条慢连接在占用任务期间，不阻塞正常 HTTPS 请求（并发名额远未耗尽）。
    let (status, _, body) = tokio::time::timeout(
        Duration::from_secs(3),
        https_one(proxy_addr, "GET", "/ok", &[], b""),
    )
    .await
    .expect("normal /ok must succeed while two slow-header connections are open")
    .expect("normal /ok during slow headers");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    let budget = HTTP_HEADER_READ_TIMEOUT + Duration::from_secs(4);

    let mut silent = silent;
    let (silent_bytes, silent_closed) = read_until_closed(&mut silent, budget).await;
    let silent_elapsed = started.elapsed();
    assert!(
        silent_closed,
        "silent TLS-then-no-HTTP-headers client must be closed by header_read_timeout, got {} bytes",
        silent_bytes.len()
    );
    assert!(
        silent_bytes.is_empty() || silent_bytes.starts_with(b"HTTP/1.1 408"),
        "silent header timeout response must be empty or 408, got: {:?}",
        String::from_utf8_lossy(&silent_bytes)
    );
    assert!(
        silent_elapsed >= HTTP_HEADER_READ_TIMEOUT - Duration::from_secs(1),
        "silent connection closed too early (elapsed {silent_elapsed:?})"
    );
    assert!(
        silent_elapsed <= HTTP_HEADER_READ_TIMEOUT + Duration::from_secs(4),
        "silent connection exceeded header timeout bound (elapsed {silent_elapsed:?})"
    );

    let (slow_bytes, slow_closed) = read_until_closed(&mut slow_read, budget).await;
    let slow_elapsed = started.elapsed();
    assert!(
        slow_closed,
        "trickle-header client must be closed by total header_read_timeout, got {} bytes",
        slow_bytes.len()
    );
    assert!(
        slow_bytes.is_empty() || slow_bytes.starts_with(b"HTTP/1.1 408"),
        "slow header timeout response must be empty or 408, got: {:?}",
        String::from_utf8_lossy(&slow_bytes)
    );
    assert!(
        slow_elapsed >= HTTP_HEADER_READ_TIMEOUT - Duration::from_secs(1),
        "trickle connection closed too early / timeout reset per byte? elapsed {slow_elapsed:?}"
    );
    assert!(
        slow_elapsed <= HTTP_HEADER_READ_TIMEOUT + Duration::from_secs(4),
        "trickle connection exceeded header timeout bound (elapsed {slow_elapsed:?})"
    );
    let writes = trickle_writes.load(Ordering::Relaxed);
    assert!(
        writes >= 5,
        "trickle client actually sent repeated bytes before closure, writes={writes}"
    );
    trickle_task.abort();
    let _ = trickle_task.await;

    let mut released = false;
    for _ in 0..200 {
        if runtime.active_proxy_connections() == 0 {
            released = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        released,
        "timed-out proxy connection tasks must release slots/guards, active={}",
        runtime.active_proxy_connections()
    );
    // 超时后正常请求仍可用；目标只收到正常 /ok，未被半成品请求污染。
    let (status, _, body) = https_one(proxy_addr, "GET", "/ok", &[], b"")
        .await
        .expect("normal /ok after slow-header timeouts");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    assert_eq!(
        target.captured().len(),
        3,
        "only the three complete normal /ok requests reached target"
    );
    assert!(target
        .captured()
        .iter()
        .all(|request| request.target == "/ok"));
    assert_eq!(
        runtime.connected_clients(),
        1,
        "tunnel client unaffected by proxy bad connections"
    );

    Arc::clone(&instance.runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let stop_result = tokio::time::timeout(Duration::from_secs(3), tunnel_task)
        .await
        .expect("tunnel client exits on stop")
        .expect("join tunnel client");
    assert!(matches!(stop_result, ClientRunError::Disconnected(_)));
    let join = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loops stop")
        .expect("join accept loops");
}

#[tokio::test]
async fn flood_of_half_open_and_slow_header_connections_is_bounded_and_ok_still_succeeds() {
    let target = start_target("FLOOD").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let proxy_addr = instance.proxy_addr;
    let runtime = Arc::clone(&instance.runtime);
    let (tunnel_task, _tunnel_shutdown) = instance.connect_tunnel("flood-client").await;
    let mut connected = false;
    for _ in 0..200 {
        if runtime.connected_clients() == 1 {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(connected);

    // 采样监控：任何时刻存活代理连接任务不得超过 MAX_PROXY_CONNECTIONS。
    let monitor_stop = Arc::new(AtomicBool::new(false));
    let monitor_max = Arc::new(AtomicUsize::new(0));
    let monitor_runtime = Arc::clone(&runtime);
    let monitor_stop_task = Arc::clone(&monitor_stop);
    let monitor_max_task = Arc::clone(&monitor_max);
    let monitor = tokio::spawn(async move {
        while !monitor_stop_task.load(Ordering::Relaxed) {
            let current = monitor_runtime.active_proxy_connections();
            monitor_max_task.fetch_max(current, Ordering::Relaxed);
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    });

    // 1) 用 MAX_PROXY_CONNECTIONS 条“TCP 已连但不发 ClientHello”的半开连接填满名额。
    let mut raw_clients = Vec::with_capacity(MAX_PROXY_CONNECTIONS + 32);
    for _ in 0..MAX_PROXY_CONNECTIONS {
        raw_clients.push(
            TcpStream::connect(proxy_addr)
                .await
                .expect("raw half-open TCP connect"),
        );
    }
    let mut filled = false;
    for _ in 0..600 {
        if runtime.active_proxy_connections() == MAX_PROXY_CONNECTIONS {
            filled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        filled,
        "half-open flood fills exactly the connection limit, active={}",
        runtime.active_proxy_connections()
    );
    assert!(runtime.active_proxy_connections() <= MAX_PROXY_CONNECTIONS);

    // 2) 名额已满时再接入 16 条完成 TLS、只发部分头的慢连接：FIFO 淘汰最旧半开待定连接腾位，
    //    活跃任务数仍严格有界（旧的待定连接被服务端取消关闭）。
    let mut slow_tls_clients = Vec::with_capacity(16);
    for _ in 0..16 {
        let mut tls = tls_connect(proxy_addr).await;
        tls.write_all(b"G")
            .await
            .expect("write partial header on slow TLS flood client");
        tls.flush().await.expect("flush partial header");
        slow_tls_clients.push(tls);
    }
    let mut refilled = false;
    for _ in 0..600 {
        if runtime.active_proxy_connections() == MAX_PROXY_CONNECTIONS {
            refilled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        refilled,
        "slow TLS connections replace evicted pending slots; active={}",
        runtime.active_proxy_connections()
    );

    // 3) 再发起 32 条超过上限的 TCP 半开连接：每条都触发一次淘汰，服务端任务数不增长。
    for _ in 0..32 {
        raw_clients.push(
            TcpStream::connect(proxy_addr)
                .await
                .expect("over-limit raw connect"),
        );
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(
        runtime.active_proxy_connections() <= MAX_PROXY_CONNECTIONS,
        "over-limit connections must never raise active tasks above limit"
    );

    // 4) 名额全部被半开/慢头待定连接占用时，正常 HTTPS /ok 仍必须成功（新连接淘汰最旧待定连接）。
    let started = Instant::now();
    let (status, headers, body) = tokio::time::timeout(
        Duration::from_secs(3),
        https_one(proxy_addr, "GET", "/ok", &[], b""),
    )
    .await
    .expect("normal /ok must not be starved while pending flood fills all slots")
    .expect("normal /ok under pending flood");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    assert_eq!(
        headers.get("x-resp").and_then(|v| v.to_str().ok()),
        Some("v")
    );
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "normal request served promptly under flood: {:?}",
        started.elapsed()
    );
    assert_eq!(
        target.captured().len(),
        1,
        "only the normal /ok reached the target"
    );
    assert_eq!(target.captured()[0].target, "/ok");
    assert!(
        runtime.active_proxy_connections() <= MAX_PROXY_CONNECTIONS,
        "active proxy connection tasks remain bounded after normal request"
    );
    monitor_stop.store(true, Ordering::Relaxed);
    monitor.await.expect("monitor join");
    let observed_max = monitor_max.load(Ordering::Relaxed);
    assert!(
        observed_max <= MAX_PROXY_CONNECTIONS,
        "monitor observed {observed_max} active proxy connections > limit {MAX_PROXY_CONNECTIONS}"
    );
    assert!(
        observed_max >= 1,
        "monitor actually sampled active connections"
    );

    // 5) 停止实例：全部半开/慢头任务与隧道会话必须迅速终止并释放守卫计数与端口（不等待 10s 超时）。
    let stop_started = Instant::now();
    Arc::clone(&runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    assert!(
        stop_started.elapsed() < Duration::from_secs(2),
        "finish_stop must abort flood tasks promptly, took {:?}",
        stop_started.elapsed()
    );
    let mut drained = false;
    for _ in 0..200 {
        if runtime.active_proxy_connections() == 0 && runtime.active_tunnel_connections() == 0 {
            drained = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        drained,
        "all flood/tunnel connection guards released after stop (proxy={}, tunnel={})",
        runtime.active_proxy_connections(),
        runtime.active_tunnel_connections()
    );
    let tunnel_result = tokio::time::timeout(Duration::from_secs(2), tunnel_task)
        .await
        .expect("tunnel client exits on stop")
        .expect("join tunnel client");
    assert!(matches!(tunnel_result, ClientRunError::Disconnected(_)));
    let join = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loops stop")
        .expect("join accept loops");
    let rebound_proxy = std::net::TcpListener::bind(proxy_addr);
    let rebound_tunnel = std::net::TcpListener::bind(instance.tunnel_addr);
    assert!(
        rebound_proxy.is_ok(),
        "proxy port released after flood teardown"
    );
    assert!(
        rebound_tunnel.is_ok(),
        "tunnel port released after flood teardown"
    );
    drop(raw_clients);
    drop(slow_tls_clients);
}

#[tokio::test]
async fn oversized_or_too_many_http_headers_are_rejected_with_431_and_do_not_affect_normal_requests(
) {
    let target = start_target("HEADERS").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let proxy_addr = instance.proxy_addr;
    let runtime = Arc::clone(&instance.runtime);
    let (tunnel_task, _tunnel_shutdown) = instance.connect_tunnel("headers-client").await;
    let mut connected = false;
    for _ in 0..200 {
        if runtime.connected_clients() == 1 {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(connected);

    // 头数量超限：1 个 Host + (MAX_HTTP_HEADERS+1) 个极小头字段 → 431 并关闭。
    let mut too_many = tls_connect(proxy_addr).await;
    let mut request = String::from("GET /ok HTTP/1.1\r\nHost: proxy.local\r\n");
    for index in 0..=MAX_HTTP_HEADERS {
        request.push_str(&format!("X-H{index}: v\r\n"));
    }
    request.push_str("\r\n");
    too_many
        .write_all(request.as_bytes())
        .await
        .expect("write too-many-headers request");
    too_many.flush().await.expect("flush too-many-headers");
    let (response, closed) = read_until_closed(&mut too_many, Duration::from_secs(2)).await;
    let text = String::from_utf8_lossy(&response);
    assert!(
        closed,
        "too many headers must close the connection, got: {text}"
    );
    assert!(
        text.starts_with("HTTP/1.1 431"),
        "too many headers must yield 431, got: {text}"
    );

    // 单头超限：X-Big 值长度 > MAX_HTTP_HEADER_SIZE → 431 并关闭（不分配无界解析缓冲/不转发）。
    let mut too_large = tls_connect(proxy_addr).await;
    let big_value = "a".repeat(MAX_HTTP_HEADER_SIZE + 512);
    let request = format!("GET /ok HTTP/1.1\r\nHost: proxy.local\r\nX-Big: {big_value}\r\n\r\n");
    too_large
        .write_all(request.as_bytes())
        .await
        .expect("write oversized-header request");
    too_large.flush().await.expect("flush oversized-header");
    let (response, closed) = read_until_closed(&mut too_large, Duration::from_secs(2)).await;
    let text = String::from_utf8_lossy(&response);
    assert!(
        closed,
        "oversized header must close the connection, got: {text}"
    );
    assert!(
        text.starts_with("HTTP/1.1 431"),
        "oversized header must yield 431, got: {text}"
    );

    assert!(
        target.captured().is_empty(),
        "rejected headers never reach target"
    );
    let mut released = false;
    for _ in 0..200 {
        if runtime.active_proxy_connections() == 0 {
            released = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(released, "malformed-header connection tasks release slots");
    let (status, _, body) = https_one(proxy_addr, "GET", "/ok", &[], b"")
        .await
        .expect("normal /ok after malformed headers");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    assert_eq!(target.captured().len(), 1);
    assert_eq!(target.captured()[0].target, "/ok");

    Arc::clone(&runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let tunnel_result = tokio::time::timeout(Duration::from_secs(2), tunnel_task)
        .await
        .expect("tunnel client exits")
        .expect("join tunnel client");
    assert!(matches!(tunnel_result, ClientRunError::Disconnected(_)));
    let join = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loops stop")
        .expect("join accept loops");
}

#[tokio::test]
async fn stalled_tls_handshakes_are_cancelled_promptly_on_connection_cancel_for_proxy_and_tunnel() {
    let target = start_target("CANCEL-TLS").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    // 两个端口各建立一条 TCP 连接但绝不发送 ClientHello：TLS 握手将停滞在 10s 超时之前。
    let _stalled_proxy = TcpStream::connect(instance.proxy_addr)
        .await
        .expect("stalled proxy TCP connect");
    let _stalled_tunnel = TcpStream::connect(instance.tunnel_addr)
        .await
        .expect("stalled tunnel TCP connect");
    let mut tracked = false;
    for _ in 0..200 {
        if instance.runtime.active_proxy_connections() == 1
            && instance.runtime.active_tunnel_connections() == 1
        {
            tracked = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(
        tracked,
        "both stalled TLS handshakes tracked (proxy={}, tunnel={})",
        instance.runtime.active_proxy_connections(),
        instance.runtime.active_tunnel_connections()
    );

    // 连接级取消（外部实例 cancel → watcher 取消 conn_token）必须在毫秒级中止两端口 TLS 握手，
    // 而不是等 TLS_HANDSHAKE_TIMEOUT=10s；取消不记为 tunnel.client 失败。
    let cancel_started = Instant::now();
    instance.cancel.cancel();
    let mut cancelled = false;
    for _ in 0..400 {
        if instance.runtime.active_proxy_connections() == 0
            && instance.runtime.active_tunnel_connections() == 0
        {
            cancelled = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let cancel_elapsed = cancel_started.elapsed();
    assert!(
        cancelled,
        "stalled TLS handshakes must exit on conn_token cancel without waiting 10s (proxy={}, tunnel={})",
        instance.runtime.active_proxy_connections(),
        instance.runtime.active_tunnel_connections()
    );
    assert!(
        cancel_elapsed < Duration::from_secs(2),
        "TLS handshake cancel took too long: {cancel_elapsed:?}"
    );
    assert!(
        cancel_elapsed < TLS_HANDSHAKE_TIMEOUT,
        "cancel path must beat the 10s TLS handshake timeout"
    );
    let snap = snapshot(&instance.metrics);
    assert_eq!(
        error_count(&snap, "tunnel.client"),
        0,
        "shutdown-cancelled TLS handshake must not be counted as tunnel.client failure"
    );
    assert_eq!(total(&snap, "tunnel.opens"), 0);
    assert_eq!(gauge(&snap, "tunnel.active"), 0);

    let join = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loops stop on cancel")
        .expect("join accept loops");
    Arc::clone(&instance.runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let rebound_proxy = std::net::TcpListener::bind(instance.proxy_addr);
    let rebound_tunnel = std::net::TcpListener::bind(instance.tunnel_addr);
    assert!(
        rebound_proxy.is_ok(),
        "proxy port released after cancelled handshakes"
    );
    assert!(
        rebound_tunnel.is_ok(),
        "tunnel port released after cancelled handshakes"
    );
}

// ───────────────────────────── t90 / F-81-01 回归：主动取消待定隧道连接不误记 tunnel.client ─────────────────────────────

/// 测试用 tracing 捕获：记录事件级别、target 与 message 字段（不依赖 tracing-subscriber，不新增依赖）。
#[derive(Debug, Clone)]
struct CapturedLog {
    level: Level,
    target: String,
    message: String,
}

struct MessageVisitor {
    message: String,
}

impl Visit for MessageVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = value.to_owned();
        }
    }
}

struct CaptureSubscriber {
    events: Arc<Mutex<Vec<CapturedLog>>>,
    next_span_id: AtomicU64,
}

impl CaptureSubscriber {
    fn new() -> (Self, Arc<Mutex<Vec<CapturedLog>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                events: Arc::clone(&events),
                next_span_id: AtomicU64::new(1),
            },
            events,
        )
    }
}

impl Subscriber for CaptureSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _span: &Attributes<'_>) -> Id {
        Id::from_u64(self.next_span_id.fetch_add(1, Ordering::Relaxed))
    }

    fn record(&self, _span: &Id, _values: &Record<'_>) {}

    fn record_follows_from(&self, _span: &Id, _follows: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut visitor = MessageVisitor {
            message: String::new(),
        };
        event.record(&mut visitor);
        self.events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(CapturedLog {
                level: *event.metadata().level(),
                target: event.metadata().target().to_owned(),
                message: visitor.message,
            });
    }

    fn enter(&self, _span: &Id) {}

    fn exit(&self, _span: &Id) {}
}

fn captured_logs(events: &Mutex<Vec<CapturedLog>>) -> Vec<CapturedLog> {
    events
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
}

fn tunnel_warn_or_error_logs(logs: &[CapturedLog]) -> Vec<CapturedLog> {
    logs.iter()
        .filter(|log| log.target == "tunnel" && matches!(log.level, Level::WARN | Level::ERROR))
        .cloned()
        .collect()
}

fn tunnel_debug_contains(logs: &[CapturedLog], needle: &str) -> bool {
    let needle = needle.to_ascii_lowercase();
    logs.iter().any(|log| {
        log.target == "tunnel"
            && log.level == Level::DEBUG
            && log.message.to_ascii_lowercase().contains(&needle)
    })
}

fn tunnel_rejected_warn_count(logs: &[CapturedLog]) -> usize {
    logs.iter()
        .filter(|log| {
            log.target == "tunnel"
                && log.level == Level::WARN
                && log
                    .message
                    .to_ascii_lowercase()
                    .contains("tunnel client rejected")
        })
        .count()
}

async fn wait_for_condition(mut condition: impl FnMut() -> bool, label: &str) {
    for _ in 0..600 {
        if condition() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("timed out waiting for: {label}");
}

#[tokio::test(flavor = "current_thread")]
async fn pending_preauth_tunnel_connections_evicted_or_cancelled_do_not_count_tunnel_client_errors()
{
    // 当前线程 runtime + 线程局部捕获 subscriber：验证 listener 的 warn/debug 行为而不新增依赖。
    let (subscriber, captured) = CaptureSubscriber::new();
    let dispatch = tracing::Dispatch::new(subscriber);
    let _guard = tracing::dispatcher::set_default(&dispatch);

    let target = start_target("T90-EVICT").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let runtime = Arc::clone(&instance.runtime);
    let tunnel_addr = instance.tunnel_addr;

    // 1) 用 MAX_TUNNEL_CONNECTIONS 条“TLS 已完成但绝不发送 CLIENT_HELLO”的待定连接填满隧道入口名额。
    let mut stalled = Vec::with_capacity(MAX_TUNNEL_CONNECTIONS);
    for _ in 0..MAX_TUNNEL_CONNECTIONS {
        stalled.push(tls_connect(tunnel_addr).await);
    }
    wait_for_condition(
        || runtime.active_tunnel_connections() == MAX_TUNNEL_CONNECTIONS,
        "all tunnel slots occupied by TLS-complete pre-auth pending connections",
    )
    .await;
    let filled_snap = snapshot(&instance.metrics);
    assert_eq!(error_count(&filled_snap, "tunnel.client"), 0);
    assert_eq!(total(&filled_snap, "tunnel.opens"), 0);
    assert_eq!(gauge(&filled_snap, "tunnel.active"), 0);
    assert_eq!(runtime.connected_clients(), 0);
    assert_eq!(target.captured().len(), 0);

    // 2) 第 65 条真实隧道客户端（完成 TLS+CLIENT_HELLO 认证）触发入口容量淘汰最旧的待定连接：
    //    accept_tunnel 返回 Err(TunnelReject::Cancelled)，只应有 debug 淘汰文案，不记 tunnel.client、不 warn。
    let (tunnel_task, _tunnel_shutdown) = instance.connect_tunnel("evicts-pending-preauth").await;
    wait_for_condition(
        || {
            runtime.connected_clients() == 1
                && tunnel_debug_contains(
                    &captured_logs(&captured),
                    "evicted by admission control before authentication",
                )
        },
        "replacement client authenticated and eviction logged at debug",
    )
    .await;
    let logs_after_eviction = captured_logs(&captured);
    let tunnel_warns = tunnel_warn_or_error_logs(&logs_after_eviction);
    assert!(
        tunnel_warns.is_empty(),
        "evicted pre-auth tunnel connection must not warn/error: {tunnel_warns:?}"
    );
    let evicted_snap = snapshot(&instance.metrics);
    assert_eq!(
        error_count(&evicted_snap, "tunnel.client"),
        0,
        "TunnelReject::Cancelled due to admission eviction must not count tunnel.client"
    );
    assert_eq!(total(&evicted_snap, "errors"), 0);
    assert_eq!(
        total(&evicted_snap, "tunnel.opens"),
        1,
        "only authenticated client opens"
    );
    assert_eq!(total(&evicted_snap, "tunnel.closes"), 0);
    assert_eq!(gauge(&evicted_snap, "tunnel.active"), 1);
    assert_eq!(gauge(&evicted_snap, "connectedClients"), 1);
    assert_eq!(runtime.connected_clients(), 1);
    assert_eq!(runtime.active_tunnel_connections(), MAX_TUNNEL_CONNECTIONS);

    // 淘汰发生后替代客户端立即可正常转发代理请求。
    let (status, _, body) = tokio::time::timeout(
        Duration::from_secs(3),
        https_one(instance.proxy_addr, "GET", "/ok", &[], b""),
    )
    .await
    .expect("HTTPS request after pending-tunnel eviction")
    .expect("normal /ok after eviction");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");

    // 3) 外部 cancel：运行时连接级令牌取消，剩余的 63 条待定预认证隧道连接全部被取消（debug shutdown 文案），
    //    已认证客户端会话关闭；无 tunnel.client 误记、无 warn、无 tunnel_opened；active/connected 归零。
    instance.cancel.cancel();
    wait_for_condition(
        || {
            runtime.active_tunnel_connections() == 0
                && runtime.connected_clients() == 0
                && tunnel_debug_contains(
                    &captured_logs(&captured),
                    "cancelled by instance shutdown",
                )
        },
        "pending pre-auth tasks cancelled with debug shutdown log and counters drained",
    )
    .await;
    let tunnel_result = tokio::time::timeout(Duration::from_secs(2), tunnel_task)
        .await
        .expect("authenticated client task exits after external cancel")
        .expect("join authenticated client task");
    assert!(matches!(tunnel_result, ClientRunError::Disconnected(_)));
    let logs_after_cancel = captured_logs(&captured);
    let tunnel_warns = tunnel_warn_or_error_logs(&logs_after_cancel);
    assert!(
        tunnel_warns.is_empty(),
        "shutdown-cancelled pre-auth tunnel connections must not warn/error: {tunnel_warns:?}"
    );
    let cancelled_snap = snapshot(&instance.metrics);
    assert_eq!(
        error_count(&cancelled_snap, "tunnel.client"),
        0,
        "TunnelReject::Cancelled due to shutdown must not count tunnel.client"
    );
    assert_eq!(total(&cancelled_snap, "errors"), 0);
    assert_eq!(total(&cancelled_snap, "tunnel.opens"), 1);
    assert_eq!(total(&cancelled_snap, "tunnel.closes"), 1);
    assert_eq!(gauge(&cancelled_snap, "tunnel.active"), 0);
    assert_eq!(gauge(&cancelled_snap, "connectedClients"), 0);
    assert_eq!(runtime.active_tunnel_connections(), 0);
    assert_eq!(runtime.active_proxy_connections(), 0);

    let join = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loops stop on external cancel")
        .expect("join accept loops");
    Arc::clone(&runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    drop(stalled);

    // 4) 取消收尾后启动全新实例：正常隧道客户端接入、认证并转发 /ok 仍成功（无残留状态影响后续）。
    let mut replacement = TlsInstance::start(target.addr.port(), |_| {}).await;
    let (replacement_task, _replacement_shutdown) = replacement
        .connect_tunnel("after-cancel-new-instance")
        .await;
    wait_for_condition(
        || replacement.runtime.connected_clients() == 1,
        "new instance accepts a normal authenticated tunnel client",
    )
    .await;
    let (status, _, body) = https_one(replacement.proxy_addr, "GET", "/ok", &[], b"")
        .await
        .expect("HTTPS /ok via new instance after cancellation");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    let replacement_snap = snapshot(&replacement.metrics);
    assert_eq!(error_count(&replacement_snap, "tunnel.client"), 0);
    assert_eq!(total(&replacement_snap, "tunnel.opens"), 1);
    assert_eq!(gauge(&replacement_snap, "tunnel.active"), 1);
    Arc::clone(&replacement.runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let replacement_result = tokio::time::timeout(Duration::from_secs(2), replacement_task)
        .await
        .expect("replacement tunnel client exits on stop")
        .expect("join replacement tunnel client");
    assert!(matches!(
        replacement_result,
        ClientRunError::Disconnected(_)
    ));
    let replacement_join = replacement.join.take().expect("replacement accept join");
    tokio::time::timeout(Duration::from_secs(2), replacement_join)
        .await
        .expect("replacement accept loops stop")
        .expect("join replacement accept loops");
}

#[tokio::test(flavor = "current_thread")]
async fn real_tunnel_rejects_other_than_cancel_still_count_tunnel_client_and_warn() {
    let (subscriber, captured) = CaptureSubscriber::new();
    let dispatch = tracing::Dispatch::new(subscriber);
    let _guard = tracing::dispatcher::set_default(&dispatch);

    let target = start_target("T90-REJECT").await;
    let mut instance = TlsInstance::start(target.addr.port(), |_| {}).await;
    let runtime = Arc::clone(&instance.runtime);
    let tunnel_addr = instance.tunnel_addr;

    // 1) 隧道端口上的 TLS 握手失败（明文 HTTP 发到 TLS 端口）：accept_tls Failed 分支仍计 tunnel.client。
    let mut plain = TcpStream::connect(tunnel_addr)
        .await
        .expect("plain TCP connect to tunnel port");
    plain
        .write_all(b"GET / HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .expect("write plaintext to tunnel TLS port");
    plain.flush().await.expect("flush plaintext");
    let _ = plain.shutdown().await;
    wait_for_condition(
        || error_count(&snapshot(&instance.metrics), "tunnel.client") >= 1,
        "TLS handshake failure counted as tunnel.client",
    )
    .await;
    drop(plain);

    // 2) 合法 TLS 后使用 16 字符错误令牌：accept_tunnel 返回 Rejected(AUTH_FAILED)，仍计 tunnel.client+warn。
    let mut bad_tls = tls_connect(tunnel_addr).await;
    let bad = perform_client_handshake(&mut bad_tls, "wrong-token-0000", "bad-client").await;
    match bad {
        Err(ClientHandshakeError::Rejected { code, .. }) => {
            assert_eq!(code, httpx_proto::RejectCode::AuthFailed);
        }
        other => panic!("expected AUTH_FAILED rejection, got {other:?}"),
    }
    drop(bad_tls);
    wait_for_condition(
        || error_count(&snapshot(&instance.metrics), "tunnel.client") >= 2,
        "AUTH_FAILED rejection counted as tunnel.client",
    )
    .await;

    // 3) 合法 TLS 后发送非法预认证首帧（10 字节全零，magic/version 非法）：非取消拒绝仍计 tunnel.client+warn。
    let mut junk = tls_connect(tunnel_addr).await;
    junk.write_all(&[0u8; 10])
        .await
        .expect("write invalid pre-auth frame header");
    junk.flush().await.expect("flush invalid header");
    wait_for_condition(
        || error_count(&snapshot(&instance.metrics), "tunnel.client") >= 3,
        "illegal CLIENT_HELLO/pre-auth frame counted as tunnel.client",
    )
    .await;
    drop(junk);
    wait_for_condition(
        || runtime.active_tunnel_connections() == 0,
        "rejected tunnel connections release active count",
    )
    .await;

    // 4) 隧道端口 TLS 握手超时（TCP 已连接但从不发 ClientHello）：accept_tls TimedOut 分支（未在 t90
    //    改动）仍在 TLS_HANDSHAKE_TIMEOUT=10s 后计 tunnel.client 并输出 warn（原逻辑保留）。
    let silent = TcpStream::connect(tunnel_addr)
        .await
        .expect("silent TCP connect to tunnel port");
    let timeout_started = Instant::now();
    let mut timed_out_counted = false;
    for _ in 0..2800 {
        if error_count(&snapshot(&instance.metrics), "tunnel.client") >= 4 {
            timed_out_counted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let timeout_elapsed = timeout_started.elapsed();
    assert!(
        timed_out_counted,
        "silent TLS handshake on tunnel port must time out and count tunnel.client"
    );
    assert!(
        timeout_elapsed >= TLS_HANDSHAKE_TIMEOUT - Duration::from_secs(1)
            && timeout_elapsed <= TLS_HANDSHAKE_TIMEOUT + Duration::from_secs(4),
        "tunnel TLS handshake timeout elapsed out of bounds: {timeout_elapsed:?}"
    );
    drop(silent);
    wait_for_condition(
        || runtime.active_tunnel_connections() == 0,
        "timed-out tunnel handshake releases active count",
    )
    .await;

    // 给日志事件一个落账窗口，然后断言：非取消拒绝仍 warn，且计数恰为 4、无 tunnel_opened。
    tokio::time::sleep(Duration::from_millis(30)).await;
    let logs = captured_logs(&captured);
    let rejected_warns = tunnel_rejected_warn_count(&logs);
    assert!(
        rejected_warns >= 2,
        "AUTH_FAILED and illegal pre-auth frame must still emit 'tunnel client rejected' WARN; logs={logs:?}"
    );
    let reject_snap = snapshot(&instance.metrics);
    assert_eq!(
        error_count(&reject_snap, "tunnel.client"),
        4,
        "TLS Failed + TLS TimedOut + AUTH_FAILED + illegal pre-auth frame each count once"
    );
    assert_eq!(
        total(&reject_snap, "tunnel.opens"),
        0,
        "rejected connections never open"
    );
    assert_eq!(gauge(&reject_snap, "tunnel.active"), 0);
    assert_eq!(gauge(&reject_snap, "connectedClients"), 0);
    assert_eq!(runtime.connected_clients(), 0);

    // 4) 后续正常隧道客户端/请求仍成功；合法客户端不新增 tunnel.client 计数。
    let (tunnel_task, _tunnel_shutdown) = instance.connect_tunnel("after-rejects").await;
    wait_for_condition(
        || runtime.connected_clients() == 1,
        "normal tunnel client connects after rejections",
    )
    .await;
    let (status, _, body) = https_one(instance.proxy_addr, "GET", "/ok", &[], b"")
        .await
        .expect("normal /ok after tunnel rejections");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_ref(), b"0123456789");
    let post_snap = snapshot(&instance.metrics);
    assert_eq!(error_count(&post_snap, "tunnel.client"), 4);
    assert_eq!(total(&post_snap, "tunnel.opens"), 1);
    assert_eq!(gauge(&post_snap, "tunnel.active"), 1);
    assert_eq!(gauge(&post_snap, "connectedClients"), 1);
    assert_eq!(target.captured().len(), 1);

    Arc::clone(&runtime)
        .finish_stop(Duration::from_millis(100))
        .await;
    let tunnel_result = tokio::time::timeout(Duration::from_secs(2), tunnel_task)
        .await
        .expect("normal tunnel client exits on stop")
        .expect("join normal tunnel client");
    assert!(matches!(tunnel_result, ClientRunError::Disconnected(_)));
    let join = instance.join.take().expect("accept join handle");
    tokio::time::timeout(Duration::from_secs(2), join)
        .await
        .expect("accept loops stop")
        .expect("join accept loops");
}

#[tokio::test]
async fn tunnel_ip_whitelist_blocks_before_tls_and_hot_update_controls_new_connections() {
    let target = start_target("TWL").await;
    let instance = TlsInstance::start(target.addr.port(), |cfg| {
        cfg.tunnel_ip_whitelist = vec!["10.0.0.0/8".to_owned()];
    })
    .await;

    // 来源 127.0.0.1 不在白名单：TCP 被接受后立即关闭，TLS 握手前即失败；不进入认证/在线池。
    let tcp = TcpStream::connect(instance.tunnel_addr)
        .await
        .expect("tcp connect accepted");
    let connector = build_client_tls_connector("127.0.0.1", None, true).expect("tls connector");
    let name = server_name("127.0.0.1").expect("server name");
    let denied = connector.connect(name.clone(), tcp).await;
    assert!(
        denied.is_err(),
        "whitelist-denied tunnel connection must be dropped before TLS completes"
    );
    let mut blocked_ready = false;
    for _ in 0..100 {
        let snap = snapshot(&instance.metrics);
        if error_count(&snap, "tunnel.client") >= 1 {
            blocked_ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        blocked_ready,
        "denied tunnel connection counted as tunnel.client"
    );
    assert_eq!(instance.runtime.connected_clients(), 0);
    assert_eq!(total(&snapshot(&instance.metrics), "tunnel.opens"), 0);

    // 热更新为允许回环（使用 IPv4-mapped 形式验证规范化匹配）：新连接可完成 TLS+认证。
    let mut allow_loopback = instance.config.clone();
    allow_loopback.tunnel_ip_whitelist = vec!["::ffff:127.0.0.1".to_owned()];
    instance.runtime.update_hot(&allow_loopback, true);
    let (task, shutdown) = instance.connect_tunnel("allowed-loopback").await;
    let mut connected = false;
    for _ in 0..200 {
        if instance.runtime.connected_clients() == 1 {
            connected = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(connected, "hot-updated tunnel whitelist allows new client");
    shutdown.cancel();
    let _ = tokio::time::timeout(Duration::from_secs(2), task).await;
    for _ in 0..200 {
        if instance.runtime.connected_clients() == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    // 热更新为空列表：默认拒绝所有隧道客户端来源（新连接失败）。
    let mut empty = instance.config.clone();
    empty.tunnel_ip_whitelist = Vec::new();
    instance.runtime.update_hot(&empty, true);
    let tcp = TcpStream::connect(instance.tunnel_addr)
        .await
        .expect("tcp connect accepted");
    let denied = connector.connect(name, tcp).await;
    assert!(
        denied.is_err(),
        "empty tunnelIpWhitelist denies all tunnel client sources by default"
    );
    assert_eq!(instance.runtime.connected_clients(), 0);
}
