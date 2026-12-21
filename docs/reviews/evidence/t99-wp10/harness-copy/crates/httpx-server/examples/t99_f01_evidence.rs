//! TSE t99 evidence-only harness (not production code).
//! Runs the real WP-10 InstanceManager domain service with real self-signed TLS,
//! real spawn_instance_servers listeners, real httpx-client.exe tunnel client and a real local
//! HTTP target, to verify PM scheme-B dual-stack proxy/tunnel behaviour, IPv4-mapped whitelist
//! canonicalization, IPv6 proxy success and atomic PORT_IN_USE handling.

use std::fs;
use std::net::{SocketAddr, TcpListener as StdTcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use httpx_metrics::{MetricsService, MetricsSettings};
use httpx_server::audit::AuditStore;
use httpx_server::instances::{fixed_admin_ports, InstanceManager, RequestActor};
use httpx_types::{DesiredState, InstanceCreate, InstancePatch, InstanceState, TargetScheme};
use serde_json::{json, Value};
use socket2::{Domain, Protocol, Socket, Type};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio_rustls::rustls;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::TlsConnector;
use tokio_util::sync::CancellationToken;

fn bind_dual_stack(port: u16) -> std::io::Result<StdTcpListener> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_only_v6(false)?;
    socket.set_reuse_address(false)?;
    socket.bind(&SocketAddr::from(([0u16; 8], port)).into())?;
    socket.listen(1024)?;
    let listener: StdTcpListener = socket.into();
    listener.set_nonblocking(true)?;
    Ok(listener)
}

fn free_port() -> u16 {
    let l = bind_dual_stack(0).expect("ephemeral dual-stack bind");
    l.local_addr().expect("local addr").port()
}

fn pem_cert_der(pem: &str) -> Vec<u8> {
    let b64: String = pem
        .lines()
        .filter(|l| !l.trim_start().starts_with("-----"))
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(b64)
        .expect("decode self-signed cert PEM")
}

fn create_req(name: &str, proxy_port: u16, tunnel_port: u16, target_port: u16, whitelist: Vec<&str>) -> InstanceCreate {
    InstanceCreate {
        name: name.to_owned(),
        proxy_port,
        tunnel_port,
        target_scheme: TargetScheme::Http,
        target_host: "127.0.0.1".to_owned(),
        target_port,
        ip_whitelist: whitelist.into_iter().map(str::to_owned).collect(),
        compression_level: 3,
        tunnel_token: None,
        max_request_body_bytes: 67_108_864,
        max_concurrent_requests: 1024,
        heartbeat_interval_seconds: 30,
        target_connect_timeout_ms: 10_000,
        target_response_header_timeout_ms: 60_000,
        target_tls_insecure: false,
    }
}

fn spawn_client(
    exe: &Path,
    host: &str,
    port: u16,
    token: &str,
    cert: &Path,
    id: &str,
    out_path: &Path,
    err_path: &Path,
) -> Child {
    let out = fs::File::create(out_path).expect("client stdout file");
    let err = fs::File::create(err_path).expect("client stderr file");
    Command::new(exe)
        .arg("--server-host").arg(host)
        .arg("--server-port").arg(port.to_string())
        .arg("--token").arg(token)
        .arg("--tls-ca").arg(cert)
        .arg("--client-id").arg(id)
        .arg("--log-level").arg("info")
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .spawn()
        .expect("spawn real httpx-client.exe")
}

async fn tls_https_proxy_get(
    host: &str,
    proxy_port: u16,
    target_port: u16,
    path: &str,
    cert_der: &[u8],
) -> Result<(u16, String), String> {
    let mut roots = rustls::RootCertStore::empty();
    roots
        .add(CertificateDer::from(cert_der.to_vec()))
        .map_err(|e| format!("root add: {e}"))?;
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));
    let tcp = TcpStream::connect((host, proxy_port))
        .await
        .map_err(|e| format!("tcp {host}:{proxy_port}: {e}"))?;
    let server_name = ServerName::try_from("localhost".to_owned()).map_err(|e| format!("sni: {e}"))?;
    let mut tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| format!("tls {host}:{proxy_port}: {e}"))?;
    let req = format!(
        "GET http://127.0.0.1:{target_port}{path} HTTP/1.1\r\nHost: 127.0.0.1:{target_port}\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(req.as_bytes()).await.map_err(|e| format!("write: {e}"))?;
    tls.flush().await.map_err(|e| format!("flush: {e}"))?;
    let mut buf = Vec::new();
    tls.read_to_end(&mut buf).await.map_err(|e| format!("read: {e}"))?;
    let text = String::from_utf8_lossy(&buf).into_owned();
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("no status: {}", text.chars().take(240).collect::<String>()))?;
    let body = text.split_once("\r\n\r\n").map(|(_, b)| b.to_owned()).unwrap_or_default();
    Ok((status, body))
}

async fn tls_handshake_only(host: &str, port: u16, cert_der: &[u8]) -> Result<String, String> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from(cert_der.to_vec())).map_err(|e| format!("root add: {e}"))?;
    let config = rustls::ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));
    let tcp = TcpStream::connect((host, port)).await.map_err(|e| format!("tcp {host}:{port}: {e}"))?;
    let sni = ServerName::try_from("localhost".to_owned()).map_err(|e| format!("sni: {e}"))?;
    let tls = connector.connect(sni, tcp).await.map_err(|e| format!("tls {host}:{port}: {e}"))?;
    let info = format!("{:?}", tls.get_ref().1.protocol_version());
    Ok(info)
}

async fn wait_connected(manager: &InstanceManager, id: uuid::Uuid, min: usize, timeout: Duration) -> Result<usize, String> {
    let t0 = Instant::now();
    loop {
        let view = manager.get(id).map_err(|e| format!("get: {:?}", e))?;
        let n = view.status.connected_clients;
        if n >= min {
            return Ok(n);
        }
        if t0.elapsed() > timeout {
            return Err(format!("connected_clients={n} < {min} after {:?}", timeout));
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

fn has_field(line: &str, key: &str, value: &str) -> bool {
    line.contains(&format!("{key}={value}")) || line.contains(&format!("{key}=\"{value}\""))
}

fn audit_events(path: &Path) -> Vec<Value> {
    read_text(path)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}

struct Report {
    checks: Vec<Value>,
}
impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: impl Into<Value>) -> bool {
        let detail = detail.into();
        println!("{} {} :: {}", if ok { "PASS" } else { "FAIL" }, name, detail);
        self.checks.push(json!({"name": name, "ok": ok, "detail": detail}));
        ok
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    let run_dir = PathBuf::from(std::env::var("T99_RUN_DIR").unwrap_or_else(|_| "t99-f01-run".to_owned()));
    if run_dir.exists() {
        fs::remove_dir_all(&run_dir).expect("clean run dir");
    }
    fs::create_dir_all(&run_dir).expect("create run dir");
    let log_path = run_dir.join("harness-tracing.log");
    let log_file = Arc::new(fs::File::create(&log_path).expect("trace log"));
    let lf = log_file.clone();
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_target(true)
        .with_max_level(tracing::Level::DEBUG)
        .with_writer(move || lf.try_clone().expect("clone trace log"))
        .init();

    let client_exe = PathBuf::from(std::env::var("T99_CLIENT_EXE").unwrap_or_else(|_| r"D:\proxy\new\target\debug\httpx-client.exe".to_owned()));
    let mut report = Report { checks: Vec::new() };

    // ---- real local HTTP target ----
    let target_listener = TcpListener::bind("127.0.0.1:0").await.expect("target bind");
    let target_port = target_listener.local_addr().expect("target addr").port();
    let target_hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let hits_bg = target_hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = target_listener.accept().await else { break };
            let hits = hits_bg.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let mut req = Vec::new();
                loop {
                    match sock.read(&mut buf).await {
                        Ok(0) => break,
                        Ok(n) => {
                            req.extend_from_slice(&buf[..n]);
                            if req.windows(4).any(|w| w == b"\r\n\r\n") { break; }
                        }
                        Err(_) => break,
                    }
                }
                let text = String::from_utf8_lossy(&req).into_owned();
                let path = text.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/").to_owned();
                hits.lock().await.push(path.clone());
                let body = format!("T99-TARGET-OK:{path}");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(), body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    // ---- real TLS material / metrics / audit / manager ----
    let tls = httpx_tls::load_or_generate_server_tls(None, None, &run_dir).expect("self-signed TLS material");
    let cert_path = tls.cert_path.clone();
    let cert_der = pem_cert_der(&read_text(&cert_path));
    let metrics_cancel = CancellationToken::new();
    let metrics = Arc::new(MetricsService::start(
        || MetricsSettings { enabled: true, interval_seconds: 1, ..MetricsSettings::default() },
        run_dir.join("metrics").join("metrics.db"),
        metrics_cancel.clone(),
    ));
    let audit_path = run_dir.join("audit").join("audit.jsonl");
    let audit = AuditStore::open(&audit_path).expect("audit open");
    let (manager, warnings) = InstanceManager::load_or_initialize_with_topology(
        run_dir.clone(),
        tls.clone(),
        metrics.clone(),
        audit.clone(),
        fixed_admin_ports(19443, 19443),
        httpx_server::config_store::new_topology_lock(),
    ).expect("load manager");
    report.check("setup_manager_warnings_empty", warnings.is_empty(), json!(warnings));
    println!("INFO target_port={target_port} cert={} client_exe={}", cert_path.display(), client_exe.display());

    let actor = RequestActor::admin("127.0.0.1");
    let client_dir = run_dir.join("clients");
    fs::create_dir_all(&client_dir).expect("client dir");

    // ---- A: IPv4-mapped peer on single IPv6 dual-stack socket, whitelist [127.0.0.1] ----
    let a_proxy = free_port();
    let a_tunnel = free_port();
    let view_a = manager.create(create_req("t99-v4-mapped", a_proxy, a_tunnel, target_port, vec!["127.0.0.1"]), &actor).await.expect("create A");
    let id_a = view_a.config.id;
    let token_a = view_a.config.tunnel_token.clone();
    let started_a = manager.start(id_a, &actor).await.expect("start A (real spawn_instance_servers)");
    report.check("A_start_running_real_listeners", started_a.status.state == InstanceState::Running && started_a.desired_state == DesiredState::Running && started_a.status.connected_clients == 0, json!({"id": id_a, "state": started_a.status.state.as_str(), "desired": started_a.desired_state.as_str(), "proxyPort": a_proxy, "tunnelPort": a_tunnel}));

    let mut child4 = spawn_client(&client_exe, "127.0.0.1", a_tunnel, &token_a, &cert_path, "t99-v4-client", &client_dir.join("v4.out"), &client_dir.join("v4.err"));
    let conn4 = wait_connected(&manager, id_a, 1, Duration::from_secs(15)).await;
    report.check("A_real_client_ipv4_tunnel_connected", conn4.is_ok(), json!({"wait": conn4.as_ref().map_err(|e| e.clone()), "client_out": read_text(&client_dir.join("v4.out")).chars().take(700).collect::<String>(), "client_err": read_text(&client_dir.join("v4.err")).chars().take(400).collect::<String>()}));

    let r4 = tls_https_proxy_get("127.0.0.1", a_proxy, target_port, "/t99-ipv4-mapped", &cert_der).await;
    report.check("A_ipv4_https_proxy_forward_200_target_response", matches!(&r4, Ok((200, b)) if b.contains("T99-TARGET-OK:/t99-ipv4-mapped")), json!({"result": r4.as_ref().map(|(s,b)| json!({"status": s, "body": b})).map_err(|e| e.clone())}));
    let r6_deny = tls_https_proxy_get("::1", a_proxy, target_port, "/t99-ipv6-denied", &cert_der).await;
    report.check("A_ipv6_not_in_v4_whitelist_403_forbidden", matches!(&r6_deny, Ok((403, b)) if b.contains("Forbidden: IP not allowed")), json!({"result": r6_deny.as_ref().map(|(s,b)| json!({"status": s, "body": b})).map_err(|e| e.clone())}));
    let hits_after_a = target_hits.lock().await.clone();
    report.check("A_target_hits_only_allowed_ipv4_not_denied_ipv6", hits_after_a.contains(&"/t99-ipv4-mapped".to_owned()) && !hits_after_a.contains(&"/t99-ipv6-denied".to_owned()), json!(hits_after_a));

    let log_a = read_text(&log_path);
    let access: Vec<&str> = log_a.lines().filter(|l| l.contains("proxy access")).collect();
    let v4_line = access.iter().find(|l| l.contains("path=/t99-ipv4-mapped"));
    let deny_line = access.iter().find(|l| l.contains("path=/t99-ipv6-denied"));
    report.check("A_access_log_v4_mapped_canonicalized_to_127.0.0.1", v4_line.is_some_and(|l| has_field(l, "client_ip", "127.0.0.1") && l.contains("status=200") && l.contains("blocked=false")), json!({"line": v4_line.map(|s| s.to_string())}));
    report.check("A_access_log_ipv6_blocked_403_client_ip_::1", deny_line.is_some_and(|l| has_field(l, "client_ip", "::1") && l.contains("status=403") && l.contains("blocked=true")), json!({"line": deny_line.map(|s| s.to_string())}));
    report.check("A_no_access_log_uses_mapped_form_::ffff:127.0.0.1", access.iter().all(|l| !has_field(l, "client_ip", "::ffff:127.0.0.1")), json!({"access_lines": access.len()}));

    // metrics per-IP rows: canonical IPv4 requests + IPv6 blocked (wait one 1s aggregation cycle)
    let mut rows_a: Vec<(String, i64, i64)> = Vec::new();
    for _ in 0..35 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let set = metrics.latest();
        if let Some(s) = set.snapshot_for(Some(id_a)) {
            rows_a = s.ips.iter().map(|r| (r.ip.clone(), r.requests, r.blocked)).collect();
            if rows_a.iter().any(|(ip, req, _)| ip == "127.0.0.1" && *req >= 1) && rows_a.iter().any(|(ip, _, blk)| ip == "::1" && *blk >= 1) { break; }
        }
    }
    report.check("A_metrics_ip_rows_normalized_v4_request_and_v6_blocked", rows_a.iter().any(|(ip, req, _)| ip == "127.0.0.1" && *req >= 1) && rows_a.iter().any(|(ip, _, blk)| ip == "::1" && *blk >= 1) && rows_a.iter().all(|(ip, _, _)| ip != "::ffff:127.0.0.1"), json!({"rows": rows_a}));

    // ---- B: hot patch whitelist (non-structural) to include ::1, then IPv6 real HTTPS proxy forward 200 ----
    let patch = InstancePatch { ip_whitelist: Some(vec!["127.0.0.1".to_owned(), "::1".to_owned()]), ..InstancePatch::default() };
    let patched = manager.patch(id_a, &patch, &actor).await;
    let patched_ok = matches!(&patched, Ok(v) if v.status.state == InstanceState::Running && v.config.ip_whitelist == vec!["127.0.0.1".to_owned(), "::1".to_owned()] && v.config.tunnel_token == token_a && v.config.proxy_port == a_proxy && v.config.tunnel_port == a_tunnel);
    report.check("B_hot_patch_ip_whitelist_running_keeps_token_ports", patched_ok, json!({"result": patched.as_ref().map(|v| json!({"state": v.status.state.as_str(), "whitelist": v.config.ip_whitelist, "ports": [v.config.proxy_port, v.config.tunnel_port]})).map_err(|e| format!("{:?}", e))}));
    tokio::time::sleep(Duration::from_millis(150)).await;
    let r6 = tls_https_proxy_get("::1", a_proxy, target_port, "/t99-ipv6-ok", &cert_der).await;
    report.check("B_ipv6_https_proxy_forward_200_target_response", matches!(&r6, Ok((200, b)) if b.contains("T99-TARGET-OK:/t99-ipv6-ok")), json!({"result": r6.as_ref().map(|(s,b)| json!({"status": s, "body": b})).map_err(|e| e.clone())}));
    let r4b = tls_https_proxy_get("127.0.0.1", a_proxy, target_port, "/t99-ipv4-after-patch", &cert_der).await;
    report.check("B_ipv4_still_forward_200_after_patch", matches!(&r4b, Ok((200, b)) if b.contains("T99-TARGET-OK:/t99-ipv4-after-patch")), json!({"result": r4b.as_ref().map(|(s,b)| json!({"status": s, "body": b})).map_err(|e| e.clone())}));
    let hits_after_b = target_hits.lock().await.clone();
    report.check("B_target_hits_include_ipv6_ok_and_v4_after_patch", hits_after_b.contains(&"/t99-ipv6-ok".to_owned()) && hits_after_b.contains(&"/t99-ipv4-after-patch".to_owned()) && !hits_after_b.contains(&"/t99-ipv6-denied".to_owned()), json!(hits_after_b));
    let log_b = read_text(&log_path);
    let access_b: Vec<&str> = log_b.lines().filter(|l| l.contains("proxy access")).collect();
    let v6_line = access_b.iter().find(|l| l.contains("path=/t99-ipv6-ok"));
    report.check("B_access_log_ipv6_200_client_ip_::1_normalized", v6_line.is_some_and(|l| has_field(l, "client_ip", "::1") && l.contains("status=200") && l.contains("blocked=false")), json!({"line": v6_line.map(|s| s.to_string())}));

    // ---- tunnelPort both families: raw TLS handshake over ::1 + real IPv6 client ----
    let raw6 = tls_handshake_only("::1", a_tunnel, &cert_der).await;
    report.check("C_tunnel_port_ipv6_raw_tls_handshake_ok", raw6.is_ok(), json!({"tls": raw6.as_ref().map_err(|e| e.clone())}));
    let mut child6 = spawn_client(&client_exe, "::1", a_tunnel, &token_a, &cert_path, "t99-v6-client", &client_dir.join("v6.out"), &client_dir.join("v6.err"));
    let conn6 = wait_connected(&manager, id_a, 2, Duration::from_secs(15)).await;
    let v6out = read_text(&client_dir.join("v6.out"));
    let v6err = read_text(&client_dir.join("v6.err"));
    report.check("C_real_client_ipv6_tunnel_connected_connected_clients_2", conn6.is_ok() && v6out.contains("TLS 握手完成") && v6out.contains("认证成功"), json!({"connected": conn6.as_ref().map_err(|e| e.clone()), "client_out": v6out.chars().take(900).collect::<String>(), "client_err": v6err.chars().take(400).collect::<String>()}));
    let r4c = tls_https_proxy_get("127.0.0.1", a_proxy, target_port, "/t99-ipv4-two-clients", &cert_der).await;
    report.check("C_proxy_forward_still_200_with_two_clients", matches!(&r4c, Ok((200, b)) if b.contains("T99-TARGET-OK:/t99-ipv4-two-clients")), json!({"result": r4c.as_ref().map(|(s,b)| json!({"status": s, "body": b})).map_err(|e| e.clone())}));

    // metrics rows after IPv6 admitted
    let mut rows_b: Vec<(String, i64, i64)> = Vec::new();
    for _ in 0..35 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let set = metrics.latest();
        if let Some(s) = set.snapshot_for(Some(id_a)) {
            rows_b = s.ips.iter().map(|r| (r.ip.clone(), r.requests, r.blocked)).collect();
            if rows_b.iter().any(|(ip, req, _)| ip == "::1" && *req >= 1) && rows_b.iter().any(|(ip, req, _)| ip == "127.0.0.1" && *req >= 2) { break; }
        }
    }
    report.check("B_metrics_ip_rows_v6_admitted_and_v4_requests_accumulated", rows_b.iter().any(|(ip, req, _)| ip == "::1" && *req >= 1) && rows_b.iter().any(|(ip, req, _)| ip == "127.0.0.1" && *req >= 2) && rows_b.iter().all(|(ip, _, _)| ip != "::ffff:127.0.0.1"), json!({"rows": rows_b}));

    let log_all = read_text(&log_path);
    report.check("C_no_addr_not_available_fallback_warning_in_real_run", !log_all.contains("IPv6 双栈监听不可用"), json!({"warn_present": log_all.contains("IPv6 双栈监听不可用")}));

    // stop A and reap clients
    let stop_a = manager.stop(id_a, &actor).await.expect("stop A");
    report.check("D_stop_A_stopped_ports_released", stop_a.status.state == InstanceState::Stopped && stop_a.desired_state == DesiredState::Stopped && stop_a.status.connected_clients == 0, json!({"state": stop_a.status.state.as_str()}));
    let _ = child4.kill(); let _ = child4.wait();
    let _ = child6.kill(); let _ = child6.wait();

    // ---- E: proxyPort occupied -> 409 PORT_IN_USE, Stopped/desired Stopped/lastError, audit failure, both ports atomically released, restart succeeds ----
    let b_proxy = free_port();
    let b_tunnel = free_port();
    let id_b = manager.create(create_req("t99-occupy-proxy", b_proxy, b_tunnel, target_port, vec![]), &actor).await.expect("create B").config.id;
    let blocker_proxy = bind_dual_stack(b_proxy).expect("occupy proxyPort dual-stack");
    let before_audit = audit_events(&audit_path).len();
    let fail_proxy = manager.start(id_b, &actor).await;
    let view_b = manager.get(id_b).expect("get B");
    let err_ok = matches!(&fail_proxy, Err(e) if e.status == 409 && e.code == "PORT_IN_USE");
    let view_ok = view_b.status.state == InstanceState::Stopped
        && view_b.desired_state == DesiredState::Stopped
        && view_b.status.last_error.as_deref().is_some_and(|m| m.contains("PORT_IN_USE") && m.contains("proxyPort") && m.contains(&b_proxy.to_string()));
    let audit_ok = audit_events(&audit_path).into_iter().skip(before_audit).any(|e| e["action"] == "instance.start" && e["result"] == "failure" && e["detail"]["errorCode"] == "PORT_IN_USE" && e["detail"]["field"] == "proxyPort");
    report.check("E_proxy_occupied_start_409_PORT_IN_USE_Stopped_lastError_audit_failure", err_ok && view_ok && audit_ok, json!({"error": fail_proxy.as_ref().err().map(|e| json!({"status": e.status.as_u16(), "code": e.code, "message": e.message})), "view": {"state": view_b.status.state.as_str(), "desired": view_b.desired_state.as_str(), "lastError": view_b.status.last_error}, "audit_ok": audit_ok}));
    drop(blocker_proxy);
    let rb_proxy = bind_dual_stack(b_proxy);
    let rb_tunnel = bind_dual_stack(b_tunnel);
    report.check("E_proxy_failure_releases_both_ports_immediately_rebindable", rb_proxy.is_ok() && rb_tunnel.is_ok(), json!({"proxy_rebind": rb_proxy.as_ref().map(|l| l.local_addr().ok()).map_err(|e| e.to_string()), "tunnel_rebind": rb_tunnel.as_ref().map(|l| l.local_addr().ok()).map_err(|e| e.to_string())}));
    drop(rb_proxy); drop(rb_tunnel);
    let restart_b = manager.start(id_b, &actor).await;
    let restart_b_ok = matches!(&restart_b, Ok(v) if v.status.state == InstanceState::Running && v.status.last_error.is_none());
    report.check("E_after_release_restart_B_succeeds_running", restart_b_ok, json!({"result": restart_b.as_ref().map(|v| json!({"state": v.status.state.as_str(), "lastError": v.status.last_error})).map_err(|e| format!("{:?}", e))}));
    let _ = manager.stop(id_b, &actor).await;

    // ---- F: tunnelPort occupied (proxy binds first then fails) -> atomic release of proxy, 409, audit failure, restart succeeds ----
    let c_proxy = free_port();
    let c_tunnel = free_port();
    let id_c = manager.create(create_req("t99-occupy-tunnel", c_proxy, c_tunnel, target_port, vec![]), &actor).await.expect("create C").config.id;
    let blocker_tunnel = bind_dual_stack(c_tunnel).expect("occupy tunnelPort dual-stack");
    let before_audit_c = audit_events(&audit_path).len();
    let fail_tunnel = manager.start(id_c, &actor).await;
    let view_c = manager.get(id_c).expect("get C");
    let err_c_ok = matches!(&fail_tunnel, Err(e) if e.status == 409 && e.code == "PORT_IN_USE");
    let view_c_ok = view_c.status.state == InstanceState::Stopped
        && view_c.desired_state == DesiredState::Stopped
        && view_c.status.last_error.as_deref().is_some_and(|m| m.contains("PORT_IN_USE") && m.contains("tunnelPort") && m.contains(&c_tunnel.to_string()));
    let audit_c_ok = audit_events(&audit_path).into_iter().skip(before_audit_c).any(|e| e["action"] == "instance.start" && e["result"] == "failure" && e["detail"]["errorCode"] == "PORT_IN_USE" && e["detail"]["field"] == "tunnelPort");
    report.check("F_tunnel_occupied_start_409_PORT_IN_USE_Stopped_lastError_audit_failure", err_c_ok && view_c_ok && audit_c_ok, json!({"error": fail_tunnel.as_ref().err().map(|e| json!({"status": e.status.as_u16(), "code": e.code, "message": e.message})), "view": {"state": view_c.status.state.as_str(), "desired": view_c.desired_state.as_str(), "lastError": view_c.status.last_error}, "audit_ok": audit_c_ok}));
    drop(blocker_tunnel);
    let rb_c_proxy = bind_dual_stack(c_proxy);
    let rb_c_tunnel = bind_dual_stack(c_tunnel);
    report.check("F_tunnel_failure_atomically_releases_already_bound_proxy_and_tunnel_rebindable", rb_c_proxy.is_ok() && rb_c_tunnel.is_ok(), json!({"proxy_rebind": rb_c_proxy.as_ref().map(|l| l.local_addr().ok()).map_err(|e| e.to_string()), "tunnel_rebind": rb_c_tunnel.as_ref().map(|l| l.local_addr().ok()).map_err(|e| e.to_string())}));
    drop(rb_c_proxy); drop(rb_c_tunnel);
    let restart_c = manager.start(id_c, &actor).await;
    let restart_c_ok = matches!(&restart_c, Ok(v) if v.status.state == InstanceState::Running && v.status.last_error.is_none());
    report.check("F_after_release_restart_C_succeeds_running", restart_c_ok, json!({"result": restart_c.as_ref().map(|v| json!({"state": v.status.state.as_str(), "lastError": v.status.last_error})).map_err(|e| format!("{:?}", e))}));
    let _ = manager.stop(id_c, &actor).await;

    let passed = report.checks.iter().filter(|c| c["ok"] == true).count();
    let failed = report.checks.len() - passed;
    println!("SUMMARY total={} passed={} failed={}", report.checks.len(), passed, failed);
    let out = json!({"harness": "t99_f01_evidence", "run_dir": run_dir, "target_port": target_port, "checks_total": report.checks.len(), "checks_passed": passed, "checks_failed": failed, "checks": report.checks, "target_hits": target_hits.lock().await.clone()});
    fs::write(run_dir.join("f01-results.json"), serde_json::to_string_pretty(&out).unwrap_or_default()).expect("write results");
    metrics.shutdown();
    metrics_cancel.cancel();
    tokio::time::sleep(Duration::from_millis(80)).await;
    std::process::exit(if failed == 0 { 0 } else { 1 });
}