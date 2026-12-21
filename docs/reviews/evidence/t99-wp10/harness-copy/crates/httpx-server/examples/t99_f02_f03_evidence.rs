//! TSE t99 evidence-only harness (not production code): independent multi-round F-02 write
//! transaction stress and F-03 shared topology-lock races via the public ConfigStore /
//! InstanceManager domain APIs, always exercising the real filesystem persistence and reload.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use httpx_metrics::{MetricsService, MetricsSettings};
use httpx_server::audit::AuditStore;
use httpx_server::config_store::{new_topology_lock, ConfigStore, RuntimeConfigEffects};
use httpx_server::instances::{fixed_admin_ports, InstanceManager, RequestActor};
use httpx_types::{DesiredState, InstanceCreate, InstancePatch, InstanceState, ServerConfig, TargetScheme};
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral bind");
    listener.local_addr().expect("local addr").port()
}

fn create_req(name: &str, proxy_port: u16, tunnel_port: u16) -> InstanceCreate {
    InstanceCreate {
        name: name.to_owned(),
        proxy_port,
        tunnel_port,
        target_scheme: TargetScheme::Http,
        target_host: "127.0.0.1".to_owned(),
        target_port: 18080,
        ip_whitelist: Vec::new(),
        compression_level: 12,
        tunnel_token: None,
        max_request_body_bytes: 67_108_864,
        max_concurrent_requests: 1024,
        heartbeat_interval_seconds: 30,
        target_connect_timeout_ms: 10_000,
        target_response_header_timeout_ms: 60_000,
        target_tls_insecure: false,
    }
}

struct Setup {
    config: ConfigStore,
    manager: InstanceManager,
    metrics: Arc<MetricsService>,
    cancel: CancellationToken,
}

fn setup(dir: &Path) -> Result<Setup, String> {
    fs::create_dir_all(dir).map_err(|e| format!("mkdir: {e}"))?;
    let tls = httpx_tls::load_or_generate_server_tls(None, None, dir).map_err(|e| format!("tls: {e}"))?;
    let cancel = CancellationToken::new();
    let metrics = Arc::new(MetricsService::start(
        || MetricsSettings { enabled: true, interval_seconds: 3600, ..MetricsSettings::default() },
        dir.join("metrics").join("metrics.db"),
        cancel.clone(),
    ));
    let audit = AuditStore::open(dir.join("audit").join("audit.jsonl")).map_err(|e| format!("audit: {e}"))?;
    let (config, warnings) = ConfigStore::load_or_initialize(dir, dir.join("static"), None, None).map_err(|e| format!("config: {e}"))?;
    if !warnings.is_empty() { return Err(format!("config warnings: {warnings:?}")); }
    let config_ports = config.clone();
    let admin_ports: httpx_server::instances::AdminPortProvider = Arc::new(move || {
        (config_ports.effective_admin_port(), config_ports.values().admin_port)
    });
    let (manager, warnings) = InstanceManager::load_or_initialize_with_topology(
        dir.to_path_buf(), tls, metrics.clone(), audit.clone(), admin_ports, config.topology_lock(),
    ).map_err(|e| format!("manager: {e}"))?;
    if !warnings.is_empty() { return Err(format!("manager warnings: {warnings:?}")); }
    let mgr_ports = manager.clone();
    config.set_effects(Arc::new(RuntimeConfigEffects {
        audit: Some(audit),
        instance_ports: Some(Arc::new(move || {
            mgr_ports.list().iter().flat_map(|v| [v.config.proxy_port, v.config.tunnel_port]).collect()
        })),
        ..RuntimeConfigEffects::default()
    }));
    Ok(Setup { config, manager, metrics, cancel })
}

struct Reloaded {
    admin_port: u16,
    log_level: String,
    manager: InstanceManager,
    views: Vec<httpx_types::InstanceView>,
    metrics: Arc<MetricsService>,
    cancel: CancellationToken,
}

fn reload(dir: &Path) -> Result<Reloaded, String> {
    let raw = fs::read_to_string(dir.join("server.json")).map_err(|e| format!("read server.json: {e}"))?;
    let saved: ServerConfig = serde_json::from_str(&raw).map_err(|e| format!("parse server.json: {e}"))?;
    let log_level = serde_json::from_str::<Value>(&raw).ok().and_then(|v| v.get("logLevel").and_then(|x| x.as_str()).map(str::to_owned)).unwrap_or_default();
    let tls = httpx_tls::load_or_generate_server_tls(None, None, dir).map_err(|e| format!("reload tls: {e}"))?;
    let cancel = CancellationToken::new();
    let metrics = Arc::new(MetricsService::start(
        || MetricsSettings { enabled: true, interval_seconds: 3600, ..MetricsSettings::default() },
        dir.join("metrics").join("reload.db"),
        cancel.clone(),
    ));
    let audit = AuditStore::open(dir.join("audit").join("reload-audit.jsonl")).map_err(|e| format!("reload audit: {e}"))?;
    let (manager, warnings) = InstanceManager::load_or_initialize_with_topology(
        dir.to_path_buf(), tls, metrics.clone(), audit, fixed_admin_ports(saved.admin_port, saved.admin_port), new_topology_lock(),
    ).map_err(|e| format!("reload manager: {e}"))?;
    if !warnings.is_empty() { return Err(format!("reload warnings: {warnings:?}")); }
    let views = manager.list();
    Ok(Reloaded { admin_port: saved.admin_port, log_level, manager, views, metrics, cancel })
}

fn ports_unique(admin_port: u16, views: &[httpx_types::InstanceView]) -> bool {
    let mut all = vec![admin_port];
    for v in views {
        all.push(v.config.proxy_port);
        all.push(v.config.tunnel_port);
    }
    let unique: HashSet<u16> = all.iter().copied().collect();
    unique.len() == all.len()
}

async fn f02_round(dir: PathBuf) -> Result<Value, String> {
    let s = setup(&dir)?;
    let actor = RequestActor::admin("127.0.0.1");
    let a = s.manager.create(create_req("alpha", free_port(), free_port()), &actor).await.map_err(|e| format!("create A: {:?}", e))?;
    let b = s.manager.create(create_req("beta", free_port(), free_port()), &actor).await.map_err(|e| format!("create B: {:?}", e))?;
    let (aid, bid) = (a.config.id, b.config.id);
    let (a_tok, b_tok) = (a.config.tunnel_token.clone(), b.config.tunnel_token.clone());
    let new_b_port = free_port();
    let c_proxy = free_port();
    let c_tunnel = free_port();

    let m1 = s.manager.clone();
    let j1 = tokio::spawn(async move { m1.patch(aid, &InstancePatch { name: Some("alpha-renamed".to_owned()), compression_level: Some(7), ..InstancePatch::default() }, &RequestActor::admin("127.0.0.1")).await });
    let m2 = s.manager.clone();
    let j2 = tokio::spawn(async move { m2.patch(bid, &InstancePatch { name: Some("beta-renamed".to_owned()), proxy_port: Some(new_b_port), ..InstancePatch::default() }, &RequestActor::admin("127.0.0.1")).await });
    let m3 = s.manager.clone();
    let j3 = tokio::spawn(async move { m3.create(create_req("gamma", c_proxy, c_tunnel), &RequestActor::admin("127.0.0.1")).await });
    let m4 = s.manager.clone();
    let j4 = tokio::spawn(async move { m4.rotate_token(aid, &RequestActor::admin("127.0.0.1")).await });
    let m5 = s.manager.clone();
    let j5 = tokio::spawn(async move { m5.rotate_token(bid, &RequestActor::admin("127.0.0.1")).await });
    let joined = tokio::time::timeout(Duration::from_secs(15), async { tokio::join!(j1, j2, j3, j4, j5) })
        .await.map_err(|_| "F02 timeout/deadlock".to_owned())?;
    let v1 = joined.0.map_err(|e| format!("join1 {e}"))?.map_err(|e| format!("patch A: {:?}", e))?;
    let v2 = joined.1.map_err(|e| format!("join2 {e}"))?.map_err(|e| format!("patch B: {:?}", e))?;
    let v3 = joined.2.map_err(|e| format!("join3 {e}"))?.map_err(|e| format!("create C: {:?}", e))?;
    let v4 = joined.3.map_err(|e| format!("join4 {e}"))?.map_err(|e| format!("rotate A: {:?}", e))?;
    let v5 = joined.4.map_err(|e| format!("join5 {e}"))?.map_err(|e| format!("rotate B: {:?}", e))?;

    let mut errs: Vec<String> = Vec::new();
    if v1.config.name != "alpha-renamed" || v1.config.compression_level != 7 { errs.push("patch A fields lost".into()); }
    if v2.config.name != "beta-renamed" || v2.config.proxy_port != new_b_port { errs.push("patch B fields lost".into()); }
    if v3.config.name != "gamma" { errs.push("create C lost".into()); }
    if v4.config.tunnel_token == a_tok || v4.config.tunnel_token == b_tok { errs.push("rotate A did not replace token".into()); }
    if v5.config.tunnel_token == b_tok || v5.config.tunnel_token == v4.config.tunnel_token { errs.push("rotate B did not replace token / duplicate token".into()); }

    let memory = s.manager.list();
    let r = reload(&dir)?;
    if memory.len() != 3 || r.views.len() != 3 { errs.push(format!("instance count memory={} reload={}", memory.len(), r.views.len())); }
    let mem: HashMap<_, _> = memory.iter().map(|v| (v.config.id, v.clone())).collect();
    let rmap: HashMap<_, _> = r.views.iter().map(|v| (v.config.id, v.clone())).collect();
    for (id, mv) in &mem {
        match rmap.get(id) {
            Some(rv) => {
                if rv.config != mv.config { errs.push(format!("reload config mismatch for {id}")); }
                if rv.desired_state != DesiredState::Stopped { errs.push(format!("reload desired state mismatch for {id}")); }
            }
            None => errs.push(format!("missing reloaded id {id}")),
        }
    }
    let mut tokens_reloaded: Vec<String> = rmap.values().map(|v| v.config.tunnel_token.clone()).collect();
    tokens_reloaded.sort();
    let mut tokens_memory: Vec<String> = mem.values().map(|v| v.config.tunnel_token.clone()).collect();
    tokens_memory.sort();
    if tokens_reloaded != tokens_memory { errs.push("reload tokens differ from memory".into()); }
    if tokens_reloaded.contains(&a_tok) || tokens_reloaded.contains(&b_tok) { errs.push("old rotated token resurrected in reload".into()); }
    let uniq_tokens: HashSet<_> = tokens_reloaded.iter().cloned().collect();
    if uniq_tokens.len() != 3 { errs.push("tokens not unique after rotations".into()); }
    if !ports_unique(r.admin_port, &r.views) { errs.push("duplicate ports after concurrent writes".into()); }

    // persisted gamma ports must be bindable: start/stop on reloaded manager
    let gamma_id = v3.config.id;
    let started = tokio::time::timeout(Duration::from_secs(10), r.manager.start(gamma_id, &actor)).await
        .map_err(|_| "F02 reloaded start timeout".to_owned())?
        .map_err(|e| format!("F02 reloaded start gamma: {:?}", e))?;
    if started.status.state != InstanceState::Running { errs.push("gamma not running after reload start".into()); }
    let stopped = tokio::time::timeout(Duration::from_secs(10), r.manager.stop(gamma_id, &actor)).await
        .map_err(|_| "F02 reloaded stop timeout".to_owned())?
        .map_err(|e| format!("F02 reloaded stop gamma: {:?}", e))?;
    if stopped.status.state != InstanceState::Stopped { errs.push("gamma not stopped".into()); }

    r.metrics.shutdown(); r.cancel.cancel();
    s.metrics.shutdown(); s.cancel.cancel();
    tokio::time::sleep(Duration::from_millis(30)).await;
    if !errs.is_empty() { return Err(errs.join("; ")); }
    Ok(json!({"instances": 3, "memory_reload_equal": true, "old_tokens_resurrected": false, "tokens_unique": true, "ports_unique": true, "gamma_start_on_reload": "running->stopped"}))
}

async fn f03_admin_vs_create(dir: PathBuf, name: &str, use_tunnel_port: bool, instance_first: bool) -> Result<Value, String> {
    let s = setup(&dir)?;
    let actor = RequestActor::admin("127.0.0.1");
    let p = free_port();
    let req = if use_tunnel_port { create_req(name, free_port(), p) } else { create_req(name, p, free_port()) };
    let body = json!({"adminPort": p});
    let (cres, ires) = tokio::time::timeout(Duration::from_secs(10), async {
        if instance_first {
            let (ir, cr) = tokio::join!(s.manager.create(req, &actor), s.config.patch(&body, "admin", "127.0.0.1"));
            (cr, ir)
        } else {
            tokio::join!(s.config.patch(&body, "admin", "127.0.0.1"), s.manager.create(req, &actor))
        }
    }).await.map_err(|_| format!("{name} timeout/deadlock"))?;
    let mut errs: Vec<String> = Vec::new();
    if cres.is_ok() == ires.is_ok() { errs.push(format!("exactly one must win: config_ok={} create_ok={}", cres.is_ok(), ires.is_ok())); }
    let loser_ok = match (&cres, &ires) {
        (Ok(_), Err(e)) | (Err(e), Ok(_)) => e.status == 409 && e.code == "PORT_CONFLICT",
        _ => false,
    };
    if !loser_ok { errs.push(format!("loser not 409 PORT_CONFLICT: config={:?} create={:?}", cres.as_ref().err().map(|e| (e.status.as_u16(), e.code)), ires.as_ref().err().map(|e| (e.status.as_u16(), e.code)))); }
    let r = reload(&dir)?;
    if !ports_unique(r.admin_port, &r.views) { errs.push("reload duplicate admin/instance ports".into()); }
    if cres.is_ok() {
        if r.admin_port != p || !r.views.is_empty() { errs.push("config won but saved adminPort != P or instance unexpectedly present".into()); }
    } else if ires.is_ok() {
        let found = r.views.iter().any(|v| if use_tunnel_port { v.config.tunnel_port == p } else { v.config.proxy_port == p });
        if !found || r.admin_port == p { errs.push("create won but reloaded instance lacks P or adminPort==P".into()); }
    }
    r.metrics.shutdown(); r.cancel.cancel(); s.metrics.shutdown(); s.cancel.cancel();
    tokio::time::sleep(Duration::from_millis(30)).await;
    if !errs.is_empty() { return Err(errs.join("; ")); }
    Ok(json!({"race": if use_tunnel_port {"adminPort vs create.tunnelPort"} else {"adminPort vs create.proxyPort"}, "p": p, "config_won": cres.is_ok(), "create_won": ires.is_ok(), "saved_admin_port": r.admin_port, "instances": r.views.len(), "ports_unique": true}))
}

async fn f03_admin_vs_patch_proxy(dir: PathBuf, instance_first: bool) -> Result<Value, String> {
    let s = setup(&dir)?;
    let actor = RequestActor::admin("127.0.0.1");
    let a = s.manager.create(create_req("race-patch", free_port(), free_port()), &actor).await.map_err(|e| format!("create A: {:?}", e))?;
    let aid = a.config.id;
    let old_proxy = a.config.proxy_port;
    let p = free_port();
    let body = json!({"adminPort": p});
    let patch = InstancePatch { proxy_port: Some(p), ..InstancePatch::default() };
    let (cres, ires) = tokio::time::timeout(Duration::from_secs(10), async {
        if instance_first {
            let (ir, cr) = tokio::join!(s.manager.patch(aid, &patch, &actor), s.config.patch(&body, "admin", "127.0.0.1"));
            (cr, ir)
        } else {
            tokio::join!(s.config.patch(&body, "admin", "127.0.0.1"), s.manager.patch(aid, &patch, &actor))
        }
    }).await.map_err(|_| "admin-vs-patch timeout/deadlock".to_owned())?;
    let mut errs: Vec<String> = Vec::new();
    if cres.is_ok() == ires.is_ok() { errs.push(format!("exactly one must win: config_ok={} patch_ok={}", cres.is_ok(), ires.is_ok())); }
    let loser_ok = match (&cres, &ires) { (Ok(_), Err(e)) | (Err(e), Ok(_)) => e.status == 409 && e.code == "PORT_CONFLICT", _ => false };
    if !loser_ok { errs.push("loser not 409 PORT_CONFLICT".into()); }
    let r = reload(&dir)?;
    if !ports_unique(r.admin_port, &r.views) || r.views.len() != 1 { errs.push("reload ports not unique or instance count != 1".into()); }
    let view = r.views.first().ok_or("missing reloaded instance")?;
    if cres.is_ok() {
        if r.admin_port != p || view.config.proxy_port != old_proxy { errs.push("config won but adminPort != P or instance proxyPort changed".into()); }
    } else if view.config.proxy_port != p || r.admin_port == p { errs.push("instance won but proxyPort != P or adminPort == P".into()); }
    r.metrics.shutdown(); r.cancel.cancel(); s.metrics.shutdown(); s.cancel.cancel();
    tokio::time::sleep(Duration::from_millis(30)).await;
    if !errs.is_empty() { return Err(errs.join("; ")); }
    Ok(json!({"race": "adminPort vs instance patch proxyPort", "p": p, "config_won": cres.is_ok(), "patch_won": ires.is_ok(), "saved_admin_port": r.admin_port, "instance_proxy_port": view.config.proxy_port, "ports_unique": true}))
}

async fn f03_non_port(dir: PathBuf) -> Result<Value, String> {
    let s = setup(&dir)?;
    let actor = RequestActor::admin("127.0.0.1");
    let _a = s.manager.create(create_req("existing", free_port(), free_port()), &actor).await.map_err(|e| format!("create A: {:?}", e))?;
    let body = json!({"logLevel": "debug"});
    let req = create_req("non-port", free_port(), free_port());
    let t0 = Instant::now();
    let (cres, ires) = tokio::time::timeout(Duration::from_secs(10), async {
        tokio::join!(s.config.patch(&body, "admin", "127.0.0.1"), s.manager.create(req, &actor))
    }).await.map_err(|_| "non-port timeout/deadlock".to_owned())?;
    let elapsed_ms = t0.elapsed().as_millis() as u64;
    let mut errs: Vec<String> = Vec::new();
    if cres.is_err() { errs.push(format!("config logLevel patch failed: {:?}", cres.as_ref().err().map(|e| (e.status.as_u16(), e.code)))); }
    if ires.is_err() { errs.push(format!("instance create failed: {:?}", ires.as_ref().err().map(|e| (e.status.as_u16(), e.code)))); }
    let r = reload(&dir)?;
    if r.log_level != "debug" || r.views.len() != 2 || !ports_unique(r.admin_port, &r.views) { errs.push("reload non-port consistency failed".into()); }
    r.metrics.shutdown(); r.cancel.cancel(); s.metrics.shutdown(); s.cancel.cancel();
    tokio::time::sleep(Duration::from_millis(30)).await;
    if !errs.is_empty() { return Err(errs.join("; ")); }
    Ok(json!({"race": "logLevel + create", "both_ok": true, "elapsed_ms": elapsed_ms, "saved_log_level": r.log_level, "instances": r.views.len(), "ports_unique": true}))
}

struct Report { checks: Vec<Value> }
impl Report {
    fn check(&mut self, name: &str, result: Result<Value, String>) {
        let ok = result.is_ok();
        let detail = match result { Ok(v) => v, Err(e) => json!({"error": e}) };
        println!("{} {} :: {}", if ok { "PASS" } else { "FAIL" }, name, detail);
        self.checks.push(json!({"name": name, "ok": ok, "detail": detail}));
    }
}

#[tokio::main(flavor = "multi_thread", worker_threads = 4)]
async fn main() {
    let root = PathBuf::from(std::env::var("T99_CONC_DIR").unwrap_or_else(|_| "t99-concurrency-run".to_owned()));
    if root.exists() { fs::remove_dir_all(&root).expect("clean conc dir"); }
    fs::create_dir_all(&root).expect("create conc dir");
    let mut report = Report { checks: Vec::new() };
    for round in 1..=8 {
        let dir = root.join(format!("f02-r{round:02}"));
        let t0 = Instant::now();
        let res = f02_round(dir).await.map(|mut v| { v["round"] = json!(round); v["elapsed_ms"] = json!(t0.elapsed().as_millis() as u64); v });
        report.check(&format!("F02_mixed_concurrent_writes_round_{round:02}"), res);
    }
    for round in 1..=6 {
        let instance_first = round % 2 == 0;
        for (suffix, name, use_tunnel) in [
            ("admin-create-proxy", "race-proxy", false),
            ("admin-create-tunnel", "race-tunnel", true),
        ] {
            let dir = root.join(format!("f03-r{round:02}-{suffix}"));
            let t0 = Instant::now();
            let res = f03_admin_vs_create(dir, name, use_tunnel, instance_first).await.map(|mut v| { v["round"] = json!(round); v["instance_first"] = json!(instance_first); v["elapsed_ms"] = json!(t0.elapsed().as_millis() as u64); v });
            report.check(&format!("F03_{suffix}_round_{round:02}"), res);
        }
        let dir = root.join(format!("f03-r{round:02}-admin-patch-proxy"));
        let t0 = Instant::now();
        let res = f03_admin_vs_patch_proxy(dir, instance_first).await.map(|mut v| { v["round"] = json!(round); v["instance_first"] = json!(instance_first); v["elapsed_ms"] = json!(t0.elapsed().as_millis() as u64); v });
        report.check(&format!("F03_admin-patch-proxy_round_{round:02}"), res);
        let dir = root.join(format!("f03-r{round:02}-non-port"));
        let res = f03_non_port(dir).await.map(|mut v| { v["round"] = json!(round); v });
        report.check(&format!("F03_non_port_logLevel_create_round_{round:02}"), res);
    }
    let passed = report.checks.iter().filter(|c| c["ok"] == true).count();
    let failed = report.checks.len() - passed;
    println!("SUMMARY total={} passed={} failed={}", report.checks.len(), passed, failed);
    let out = json!({"harness": "t99_f02_f03_evidence", "f02_rounds": 8, "f03_rounds": 6, "checks_total": report.checks.len(), "checks_passed": passed, "checks_failed": failed, "checks": report.checks});
    fs::write(root.join("f02-f03-results.json"), serde_json::to_string_pretty(&out).unwrap_or_default()).expect("write results");
    std::process::exit(if failed == 0 { 0 } else { 1 });
}