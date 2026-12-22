//! WP-11 real-process E2E：真实 httpx-server 二进制 + 真实 HTTPS 管理 API。
//! 覆盖 O-1 共享 TopologyLock 并发（adminPort vs create / patch 实例端口）、两文件与重启
//! load 一致性、config 热字段真实 PATCH、metrics/logs/audit/bans 查询真实入口。

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use httpx_metrics::{MetricsService, MetricsSettings};
use httpx_types::{DesiredState, InstanceCreate, InstanceState};
use tokio_util::sync::CancellationToken;

use httpx_server::audit::AuditStore;
use httpx_server::bootstrap::{shutdown_ordered_with_instances, ShutdownLogContext};
use httpx_server::config_store::new_topology_lock;
use httpx_server::instances::{fixed_admin_ports, InstanceManager, RequestActor};
use httpx_server::logging::LogStore;

fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral port");
    listener.local_addr().expect("addr").port()
}

fn free_ports(count: usize) -> Vec<u16> {
    let listeners: Vec<TcpListener> = (0..count)
        .map(|_| TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral port"))
        .collect();
    listeners
        .iter()
        .map(|listener| listener.local_addr().expect("addr").port())
        .collect()
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "httpx-wp11-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn spawn_server(data_dir: &PathBuf, admin_port: u16, static_dir: &PathBuf) -> ChildGuard {
    let exe = env!("CARGO_BIN_EXE_httpx-server");
    let stdout_file = std::fs::File::create(data_dir.join("server.stdout.log"))
        .expect("create server stdout capture");
    let child = Command::new(exe)
        .arg("--data-dir")
        .arg(data_dir)
        .arg("--admin-bind")
        .arg("127.0.0.1")
        .arg("--admin-port")
        .arg(admin_port.to_string())
        .arg("--static-dir")
        .arg(static_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn httpx-server");
    ChildGuard(child)
}

const PY: &str = r#"
import concurrent.futures, http.client, http.server, json, os, socket, ssl, subprocess, sys, threading, time, urllib.parse
mode, port, data_dir, static_dir = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ctx = ssl._create_unverified_context()
def call(port, method, path, body=None, headers=None):
    c = http.client.HTTPSConnection('127.0.0.1', port, context=ctx, timeout=15)
    h = dict(headers or {})
    payload = None
    if body is not None:
        payload = json.dumps(body).encode()
        h['Content-Type'] = 'application/json'
    c.request(method, path, body=payload, headers=h)
    r = c.getresponse(); data = r.read(); out = (r.status, r.getheader('Set-Cookie'), data); c.close(); return out
def wait_health():
    deadline = time.time() + 30
    while time.time() < deadline:
        try:
            st, _, data = call(port, 'GET', '/api/health')
            if st == 200:
                j = json.loads(data); assert j == {'status': 'ok', 'version': '0.1.0'}, j; return
        except Exception:
            pass
        time.sleep(0.3)
    raise AssertionError('health timeout')
def login():
    st, cookie, data = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data[:300])
    j = json.loads(data)
    return cookie.split(';')[0], j['csrfToken'], j
def api(session, method, path, body=None, expect=None):
    headers = {'Cookie': session[0]}
    if method not in ('GET', 'HEAD'):
        headers['X-CSRF-Token'] = session[1]
    st, _, data = call(port, method, path, body, headers)
    if expect is not None:
        assert st == expect, (method, path, st, data[:400])
    return st, (json.loads(data) if data else None)
def raw_call(method, path, payload=None, headers=None, chunked=False):
    c = http.client.HTTPSConnection('127.0.0.1', port, context=ctx, timeout=30)
    h = dict(headers or {})
    if chunked:
        def gen():
            step = 65536
            for i in range(0, len(payload), step):
                yield payload[i:i + step]
        c.request(method, path, body=gen(), headers=h, encode_chunked=True)
    else:
        if payload is not None:
            h.setdefault('Content-Type', 'application/json')
        c.request(method, path, body=payload, headers=h)
    r = c.getresponse(); data = r.read()
    out = (r.status, {k.lower(): v for k, v in r.getheaders()}, data); c.close(); return out
def assert_json_413(st, headers, data):
    assert st == 413, (st, data[:300])
    ct = headers.get('content-type', '').lower()
    assert ct.startswith('application/json'), ct
    assert 'text/plain' not in ct
    j = json.loads(data)
    assert j.get('error', {}).get('code') == 'PAYLOAD_TOO_LARGE', j
    assert b'Failed to buffer' not in data and b'Length limit exceeded' not in data
def padded_login(size):
    prefix = b'{"username":"admin","password":"Liang12123","pad":"'
    suffix = b'"}'
    return prefix + b'a' * (size - len(prefix) - len(suffix)) + suffix
def padded_json(size, field='pad'):
    prefix = ('{"' + field + '":"').encode()
    suffix = b'"}'
    return prefix + b'x' * (size - len(prefix) - len(suffix)) + suffix
def freeport():
    s = socket.socket(); s.bind(('127.0.0.1', 0)); p = s.getsockname()[1]; s.close(); return p
wait_health()
if mode == 'race':
    session = login()
    assert json.loads(call(port, 'GET', '/api/health')[2])['status'] == 'ok'
    # 401 before 403: protected write without CSRF but valid cookie -> 403; without cookie -> 401
    st, _, _ = call(port, 'PATCH', '/api/config', {'logLevel': 'warn'}, {'Cookie': session[0]})
    assert st == 403, st
    st, _, _ = call(port, 'PATCH', '/api/config', {'logLevel': 'warn'})
    assert st == 401, st
    # ---- F-01 unified 1 MiB JSON body guard: exact 1 MiB enters business, over-limit (CL + chunked) is JSON 413 ----
    exact = 1024 * 1024
    st, hd, data = raw_call('POST', '/api/auth/login', padded_login(exact), {'Content-Type': 'application/json'})
    assert st == 200, ('login exact 1MiB must succeed', st, data[:300])
    st, hd, data = raw_call('POST', '/api/auth/login', padded_login(exact + 1))
    assert_json_413(st, hd, data)
    st, hd, data = raw_call('POST', '/api/auth/login', padded_login(int(2.2 * exact)))
    assert_json_413(st, hd, data)
    st, hd, data = raw_call('PATCH', '/api/config', padded_json(exact), {'Cookie': session[0], 'X-CSRF-Token': session[1]})
    assert st == 422, ('config exact 1MiB must reach validation', st, data[:300])
    assert json.loads(data)['error']['code'] == 'VALIDATION_FAILED'
    for size in (exact + 1, int(1.1 * exact), int(2.2 * exact)):
        st, hd, data = raw_call('PATCH', '/api/config', padded_json(size), {'Cookie': session[0], 'X-CSRF-Token': session[1]})
        assert_json_413(st, hd, data)
    for path, verb in (('/api/config', 'PATCH'), ('/api/instances', 'POST')):
        st, hd, data = raw_call(verb, path, padded_json(exact + 1), {'Cookie': session[0], 'X-CSRF-Token': session[1]})
        assert_json_413(st, hd, data)
    # chunked cumulative overflow (no Content-Length) for login/config/instances
    chunked_headers = {'Content-Type': 'application/json', 'Cookie': session[0], 'X-CSRF-Token': session[1]}
    st, hd, data = raw_call('POST', '/api/auth/login', padded_login(exact + 1), chunked=True)
    assert_json_413(st, hd, data)
    for path, verb in (('/api/config', 'PATCH'), ('/api/instances', 'POST')):
        st, hd, data = raw_call(verb, path, padded_json(int(1.1 * exact)), chunked_headers, chunked=True)
        assert_json_413(st, hd, data)
    # ---- F-103-01: streaming discard must let standard clients receive JSON 413 for >16 MiB bodies ----
    huge_17 = 17 * exact
    huge_20 = 20 * exact
    auth_headers = {'Cookie': session[0], 'X-CSRF-Token': session[1]}
    huge_times = []
    for size in (huge_17, huge_20):
        started_huge = time.time()
        st, hd, data = raw_call('POST', '/api/auth/login', padded_login(size))
        huge_times.append((size, round(time.time() - started_huge, 3)))
        assert_json_413(st, hd, data)
    started_chunked = time.time()
    st, hd, data = raw_call('POST', '/api/auth/login', padded_login(huge_17), chunked=True)
    chunked_17_elapsed = round(time.time() - started_chunked, 3)
    assert_json_413(st, hd, data)
    auth_huge_times = {}
    for path, verb in (('/api/config', 'PATCH'), ('/api/instances', 'POST')):
        started_auth = time.time()
        st, hd, data = raw_call(verb, path, padded_json(huge_17), auth_headers)
        auth_huge_times[path] = round(time.time() - started_auth, 3)
        assert_json_413(st, hd, data)
    # unauthenticated unknown API path: body guard protects before routing, still JSON 413
    started_unknown = time.time()
    st, hd, data = raw_call('POST', '/api/unknown-huge-body', padded_json(huge_17))
    unknown_17_elapsed = round(time.time() - started_unknown, 3)
    assert_json_413(st, hd, data)
    # slow/incomplete body: bounded by server read budget (~5s), then JSON 413 (no unbounded hang)
    import socket
    raw = socket.create_connection(('127.0.0.1', port), timeout=15)
    slow = ctx.wrap_socket(raw, server_hostname='127.0.0.1')
    slow_head = (
        b'POST /api/auth/login HTTP/1.1\r\nHost: 127.0.0.1\r\n'
        b'Content-Type: application/json\r\nContent-Length: ' + str(huge_20).encode() +
        b'\r\nConnection: close\r\n\r\n'
    )
    slow.sendall(slow_head + b'{"x":"' + b'a' * 65536)
    slow.settimeout(15)
    slow_resp = b''
    started_slow = time.time()
    try:
        while len(slow_resp) < 200000:
            chunk = slow.recv(65536)
            if not chunk:
                break
            slow_resp += chunk
    except (socket.timeout, ssl.SSLError, OSError):
        pass
    slow_elapsed = time.time() - started_slow
    slow.close()
    assert slow_elapsed < 12.0, ('slow body must be time-bounded', slow_elapsed)
    assert slow_elapsed >= 3.0, ('slow body should hit the 5s read budget', slow_elapsed)
    assert b'413' in slow_resp.split(b'\r\n', 1)[0], (slow_elapsed, slow_resp[:300])
    assert b'PAYLOAD_TOO_LARGE' in slow_resp and b'application/json' in slow_resp.lower(), (slow_elapsed, slow_resp[:400])
    print('F103_STREAM_OK login_CL=' + str(huge_times) + ' chunked_17s=' + str(chunked_17_elapsed) +
          ' auth_17s=' + str(auth_huge_times) + ' unknown_17s=' + str(unknown_17_elapsed) +
          ' slow_incomplete_s=' + str(round(slow_elapsed, 2)) +
          ' response=413 application/json PAYLOAD_TOO_LARGE')
    # ---- F-02 protected 405 fallback inside auth/csrf layers: 401 -> 403 -> 405+Allow JSON, no side effects ----
    before_audit_st, before_audit = api(session, 'GET', '/api/audit?limit=500', expect=200)
    for verb, path in (
        ('DELETE', '/api/config'),
        ('POST', '/api/config'),
        ('GET', '/api/auth/logout'),
        ('PUT', '/api/bans'),
        ('GET', '/api/instances/00000000-0000-4000-8000-000000000000/token/rotate'),
    ):
        st, hd, data = raw_call(verb, path)
        assert st == 401, (verb, path, st, data[:200])
        assert json.loads(data)['error']['code'] == 'UNAUTHENTICATED'
        assert hd.get('content-type', '').startswith('application/json')
        assert 'allow' not in hd, ('401 must not leak Allow', verb, path, hd)
        st, hd, data = raw_call(verb, path, headers={'Cookie': session[0]})
        if verb in ('POST', 'PUT', 'PATCH', 'DELETE'):
            assert st == 403, (verb, path, st, data[:200])
            assert json.loads(data)['error']['code'] == 'CSRF_INVALID'
        st, hd, data = raw_call(verb, path, headers={'Cookie': session[0], 'X-CSRF-Token': session[1]})
        assert st == 405, (verb, path, st, data[:300])
        j = json.loads(data); assert j['error']['code'] == 'METHOD_NOT_ALLOWED', j
        assert hd.get('allow'), hd
        assert 'text/plain' not in hd.get('content-type', '')
    # GET /api/auth/logout with valid session (safe method, no CSRF) -> 405 Allow POST
    st, hd, data = raw_call('GET', '/api/auth/logout', headers={'Cookie': session[0]})
    assert st == 405 and 'POST' in hd.get('allow', '') and b'METHOD_NOT_ALLOWED' in data, (st, hd, data[:200])
    # supported unsafe methods missing CSRF remain 403
    st, hd, data = raw_call('POST', '/api/auth/logout', headers={'Cookie': session[0]})
    assert st == 403 and b'CSRF_INVALID' in data, (st, data[:200])
    # public wrong methods: 405 + Allow JSON without auth
    for verb, path, allow in (('POST', '/api/health', 'GET'), ('GET', '/api/auth/login', 'POST')):
        st, hd, data = raw_call(verb, path)
        assert st == 405 and allow in hd.get('allow', '') and json.loads(data)['error']['code'] == 'METHOD_NOT_ALLOWED', (verb, path, st, hd, data[:200])
    # unknown API: unauth 401, authenticated 404
    st, hd, data = raw_call('GET', '/api/no-such-route')
    assert st == 401 and json.loads(data)['error']['code'] == 'UNAUTHENTICATED', (st, data[:200])
    st, hd, data = raw_call('GET', '/api/no-such-route', headers={'Cookie': session[0]})
    assert st == 404 and json.loads(data)['error']['code'] == 'NOT_FOUND', (st, data[:200])
    after_audit_st, after_audit = api(session, 'GET', '/api/audit?limit=500', expect=200)
    assert len(before_audit['items']) == len(after_audit['items']), ('401/403/405 requests must not write audit', len(before_audit['items']), len(after_audit['items']))
    # ---- F-04 query boundary parameters ----
    for q in ('', '?instanceId=', '?instanceId=%20%20', '?instanceId=++'):
        st, hd, data = raw_call('GET', '/api/metrics/snapshot' + q, headers={'Cookie': session[0]})
        assert st == 200, ('snapshot global', q, st, data[:200])
        j = json.loads(data); assert j.get('enabled') is True, (q, j)
    for q in ('?instanceId=not-a-uuid', '?instanceId=%20bad%20'):
        st, hd, data = raw_call('GET', '/api/metrics/snapshot' + q, headers={'Cookie': session[0]})
        assert st == 422 and json.loads(data)['error']['code'] == 'VALIDATION_FAILED', (q, st, data[:200])
        assert any(d.get('field') == 'instanceId' for d in json.loads(data)['error'].get('details', []))
    for q in ('&instanceId=', '&instanceId=%20%20', '&instanceId=not-a-uuid'):
        st, hd, data = raw_call('GET', '/api/metrics/history?metric=http.requests&range=1h' + q, headers={'Cookie': session[0]})
        assert st == 422, (q, st, data[:200])
        j = json.loads(data); assert j['error']['code'] == 'VALIDATION_FAILED'
        assert any(d.get('field') == 'instanceId' for d in j['error'].get('details', [])), j
    for q in ('?instanceId=', '?instanceId=%20%20', '?instanceId=not-a-uuid'):
        st, hd, data = raw_call('GET', '/api/logs' + q, headers={'Cookie': session[0]})
        assert st == 422, ('logs invalid instanceId', q, st, data[:200])
        j = json.loads(data); assert j['error']['code'] == 'VALIDATION_FAILED'
        assert any(d.get('field') == 'instanceId' for d in j['error'].get('details', [])), j
    upper = '00000000-0000-4000-8000-00000000ABCD'
    spaced = '  ' + upper + '  '
    st, hd, data = raw_call('GET', '/api/logs?instanceId=' + urllib.parse.quote(spaced), headers={'Cookie': session[0]})
    assert st == 200 and 'items' in json.loads(data), (st, data[:200])
    # 1 MiB management JSON limit -> 413 JSON envelope (body > 1 MiB)
    st, big = api(session, 'PATCH', '/api/config', {'pad': 'x' * 1100000})
    assert st == 413 and big['error']['code'] == 'PAYLOAD_TOO_LARGE', (st, big)
    # strict config field validation 422 and unknown instance 404
    st, badcfg = api(session, 'PATCH', '/api/config', {'logLevel': 'verbose'})
    assert st == 422 and badcfg['error']['code'] == 'VALIDATION_FAILED', (st, badcfg)
    assert any(d.get('field') == 'logLevel' for d in badcfg['error'].get('details', [])), badcfg
    st, missing = api(session, 'GET', '/api/instances/00000000-0000-4000-8000-000000000000')
    assert st == 404 and missing['error']['code'] == 'NOT_FOUND', (st, missing)
    # defined path + unsupported method -> 405 with Allow and JSON envelope
    mc = http.client.HTTPSConnection('127.0.0.1', port, context=ctx, timeout=10)
    mc.request('DELETE', '/api/config', headers={'Cookie': session[0], 'X-CSRF-Token': session[1]})
    mr = mc.getresponse(); mdata = mr.read(); mallow = mr.getheader('Allow'); mc.close()
    assert mr.status == 405, (mr.status, mdata[:300], mallow)
    assert mallow and 'GET' in mallow and 'PATCH' in mallow, mallow
    assert b'METHOD_NOT_ALLOWED' in mdata, mdata[:300]
    # O-1 race 1: PATCH adminPort=P vs POST instance proxyPort=P
    P, Q = freeport(), freeport()
    def do_cfg():
        return api(session, 'PATCH', '/api/config', {'adminPort': P})
    def do_create():
        return api(session, 'POST', '/api/instances', {'name': 'race-create', 'proxyPort': P, 'tunnelPort': Q, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': 18080})
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as ex:
        fc = ex.submit(do_cfg); fi = ex.submit(do_create); rc = fc.result(); ri = fi.result()
    statuses = sorted([rc[0], ri[0]])
    assert statuses in ([200, 409], [201, 409]), ('race1', rc, ri)
    loser = rc if rc[0] == 409 else ri
    assert loser[1]['error']['code'] == 'PORT_CONFLICT', loser
    _, listing = api(session, 'GET', '/api/instances', expect=200)
    items = listing['items']
    if ri[0] == 201:
        inst_id = ri[1]['id']
        assert any(x['id'] == inst_id for x in items)
    else:
        A, B = freeport(), freeport()
        st, created = api(session, 'POST', '/api/instances', {'name': 'race-existing', 'proxyPort': A, 'tunnelPort': B, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': 18080}, expect=201)
        inst_id = created['id']
    st, hd, data = raw_call('PATCH', '/api/instances/' + inst_id, padded_json(int(1.1 * exact)), {'Cookie': session[0], 'X-CSRF-Token': session[1]})
    assert_json_413(st, hd, data)
    # O-1 race 2: PATCH adminPort=P2 vs PATCH instance proxyPort=P2
    P2 = freeport()
    def do_cfg2():
        return api(session, 'PATCH', '/api/config', {'adminPort': P2})
    def do_patch():
        return api(session, 'PATCH', '/api/instances/' + inst_id, {'proxyPort': P2})
    with concurrent.futures.ThreadPoolExecutor(max_workers=2) as ex:
        fc = ex.submit(do_cfg2); fi = ex.submit(do_patch); rc2 = fc.result(); ri2 = fi.result()
    statuses2 = sorted([rc2[0], ri2[0]])
    assert statuses2 == [200, 409], ('race2', rc2, ri2)
    loser2 = rc2 if rc2[0] == 409 else ri2
    assert loser2[1]['error']['code'] == 'PORT_CONFLICT', loser2
    # persisted files: no adminPort/instance port conflict; unique instance ports; valid json
    server = json.loads(open(os.path.join(data_dir, 'server.json'), encoding='utf-8').read())
    instances = json.loads(open(os.path.join(data_dir, 'instances.json'), encoding='utf-8').read())
    assert server['version'] if 'version' in server else True
    ports = [v for x in instances['instances'] for v in (x['proxyPort'], x['tunnelPort'])]
    assert len(ports) == len(set(ports)), ('duplicate instance ports', ports)
    assert server['adminPort'] not in ports, ('persisted conflict', server['adminPort'], ports)
    # non-port operations still responsive (no deadlock) + full API surface queries
    st, cfg = api(session, 'GET', '/api/config', expect=200)
    assert set(cfg['values'].keys()) >= {'adminPort', 'logLevel', 'sessionTtlSeconds'}, cfg['values'].keys()
    st, snap = api(session, 'GET', '/api/metrics/snapshot', expect=200)
    assert snap.get('enabled') is True, snap
    st, hist = api(session, 'GET', '/api/metrics/history?metric=http.requests&range=1h', expect=200)
    assert 'points' in hist, hist
    st, logs = api(session, 'GET', '/api/logs?limit=5', expect=200)
    assert 'items' in logs and 'nextCursor' in logs, logs
    st, audit = api(session, 'GET', '/api/audit?limit=20', expect=200)
    assert 'items' in audit and 'nextCursor' in audit, audit
    st, bans = api(session, 'GET', '/api/bans', expect=200)
    assert isinstance(bans, dict), bans
    st, bad = api(session, 'GET', '/api/metrics/history?metric=nope&range=1h')
    assert st == 422 and bad['error']['code'] == 'VALIDATION_FAILED', (st, bad)
    # hot config PATCH: sessionTtlSeconds affects only subsequent login; logLevel/metrics/retention effective updated
    old_expires = None
    st, updated = api(session, 'PATCH', '/api/config', {'logLevel': 'debug', 'sessionTtlSeconds': 120, 'metricsIntervalSeconds': 2, 'logRetentionDays': 3, 'auditRetentionDays': 5, 'metricsRetentionDays': 4}, expect=200)
    eff = updated['effective']; vals = updated['values']
    assert vals['sessionTtlSeconds'] == 120 and eff['sessionTtlSeconds'] == 120, (vals, eff)
    assert vals['logLevel'] == 'debug' and eff['logLevel'] == 'debug'
    assert vals['metricsIntervalSeconds'] == 2 and eff['metricsIntervalSeconds'] == 2
    assert vals['logRetentionDays'] == 3 and vals['auditRetentionDays'] == 5 and vals['metricsRetentionDays'] == 4
    # existing session still valid; new login gets TTL=120s (expiresAt-createdAt)
    st, _ = api(session, 'GET', '/api/config', expect=200)
    st, cookie2, data2 = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data2)
    j2 = json.loads(data2)
    assert 'Max-Age=120' in cookie2, (cookie2, j2.keys())
    assert 'expiresAt' in j2 and 'csrfToken' in j2, j2
    st, audit2 = api(session, 'GET', '/api/audit?limit=50', expect=200)
    assert any(x.get('action') == 'config.update' for x in audit2['items']), audit2['items'][:2]
    # audit detail includes changedFields and no secrets
    cu = [x for x in audit2['items'] if x.get('action') == 'config.update'][-1]
    assert 'changedFields' in json.dumps(cu.get('detail', {})), cu
    # 静态资源鉴权：未登录不得获取 web/out 页面/资源；/login 为自包含极简登录页；
    # 登录后带 Cookie 才可加载页面与 SPA 回退；已登录 RSC 缺失仍 404。
    st, _, _ = call(port, 'GET', '/')
    assert st in (401, 303, 302), (st,)
    st, _, _ = call(port, 'GET', '/instances')
    assert st in (401, 303, 302), (st,)
    st, _, body = call(port, 'GET', '/_next/static/chunks/app.js')
    assert st in (401, 404), (st, body[:120])
    st, _, login_html = call(port, 'GET', '/login')
    assert st == 200 and b'<html' in login_html.lower(), (st, login_html[:120])
    assert b'/api/auth/login' in login_html
    assert b'httpProxy' not in login_html and '代理'.encode() not in login_html and '隧道'.encode() not in login_html
    assert b'<script src' not in login_html and b'<link' not in login_html
    st, _, html = call(port, 'GET', '/', headers={'Cookie': session[0]})
    assert st == 200 and b'<html' in html.lower(), (st, html[:120])
    st, _, html2 = call(port, 'GET', '/instances', headers={'Cookie': session[0]})
    assert st == 200 and b'<html' in html2.lower(), (st, html2[:120])
    st, _, body = call(port, 'GET', '/__next.AB.MISSING.txt', headers={'Cookie': session[0]})
    assert st == 404 and b'<html' not in body.lower(), (st, body[:120])
    # ---- D02: PATCH tunnelToken emits instance.update(tunnelToken:"changed") + instance.token.rotate{rotated:true} ----
    st, before_patch = api(session, 'GET', '/api/instances/' + inst_id, expect=200)
    old_token = before_patch['tunnelToken']
    new_token = 'patched-token-QA-0123456789abcdef'
    st, patched = api(session, 'PATCH', '/api/instances/' + inst_id, {'tunnelToken': new_token}, expect=200)
    assert patched['tunnelToken'] == new_token
    st, audit_d02 = api(session, 'GET', '/api/audit?limit=500', expect=200)
    target = 'instance:' + inst_id
    updates = [x for x in audit_d02['items'] if x.get('action') == 'instance.update' and x.get('target') == target]
    assert updates, ('missing instance.update', audit_d02['items'][:5])
    upd_detail = updates[0].get('detail', {})
    assert 'tunnelToken' in upd_detail.get('changedFields', []), upd_detail
    assert upd_detail.get('tunnelToken') == 'changed', upd_detail
    assert upd_detail.get('tunnelToken') != '***', upd_detail
    assert updates[0].get('actor') == 'admin' and updates[0].get('sourceIp') == '127.0.0.1' and updates[0].get('result') == 'success', updates[0]
    rotates = [x for x in audit_d02['items'] if x.get('action') == 'instance.token.rotate' and x.get('target') == target]
    assert len(rotates) == 1, rotates
    assert rotates[0].get('detail') == {'rotated': True}, rotates[0]
    assert rotates[0].get('actor') == 'admin' and rotates[0].get('sourceIp') == '127.0.0.1' and rotates[0].get('result') == 'success', rotates[0]
    audit_d02_text = json.dumps(audit_d02)
    assert old_token not in audit_d02_text and new_token not in audit_d02_text, 'tunnel tokens must never leak to audit'
    # ---- D01: fixed modules, startup/auth/config/instance events, debug visible, warn suppression/restore ----
    st, logs_d01 = api(session, 'GET', '/api/logs?limit=500', expect=200)
    log_items = logs_d01['items']
    allowed_modules = {'auth', 'config', 'instance', 'tunnel', 'proxy', 'access', 'client', 'metrics', 'storage', 'admin', 'audit', 'startup'}
    modules_seen = {x.get('module') for x in log_items}
    assert modules_seen <= allowed_modules, ('non-fixed/legacy modules', modules_seen)
    assert 'startup' in modules_seen and 'httpx_server::bootstrap' not in modules_seen, modules_seen
    assert any(x.get('module') == 'startup' and ('httpx-server 就绪' in x.get('message', '') or 'httpx-server 启动' in x.get('message', '')) for x in log_items), 'startup log module/message missing'
    assert any(x.get('module') == 'auth' and x.get('level') == 'info' and 'admin login success' in x.get('message', '') and 'username=admin' in x.get('message', '') and 'client_ip=127.0.0.1' in x.get('message', '') for x in log_items), 'login success auth log missing'
    assert any(x.get('module') == 'config' and 'config updated' in x.get('message', '') and 'changed_fields=' in x.get('message', '') for x in log_items), 'config update log missing'
    assert any(x.get('module') == 'instance' and 'instance event' in x.get('message', '') for x in log_items), 'instance lifecycle log missing'
    debug_items = [x for x in log_items if x.get('level') == 'debug']
    assert len(debug_items) >= 1, 'after PATCH logLevel=debug real activity must produce debug entries'
    st, debug_query = api(session, 'GET', '/api/logs?limit=500&level=debug', expect=200)
    assert any(x.get('level') == 'debug' for x in debug_query['items']), 'debug entries must be queryable via /api/logs?level=debug'
    d01_text = json.dumps(log_items)
    assert 'Liang12123' not in d01_text, 'default password leaked into logs'
    assert session[0].split('=', 1)[1] not in d01_text and session[1] not in d01_text, 'session/csrf leaked into logs'
    # warn suppresses info/debug; restore info resumes visibility
    count_before_warn = len(log_items)
    st, warn_cfg = api(session, 'PATCH', '/api/config', {'logLevel': 'warn'}, expect=200)
    assert warn_cfg['values']['logLevel'] == 'warn' and warn_cfg['effective']['logLevel'] == 'warn'
    # The PATCH request itself passed auth middleware while the old debug level was still active;
    # let those entries land, then verify subsequent activity produces no info/debug entries.
    time.sleep(0.2)
    st, logs_warn_base = api(session, 'GET', '/api/logs?limit=500', expect=200)
    st, _ = api(session, 'GET', '/api/config', expect=200)
    time.sleep(0.2)
    st, logs_warn = api(session, 'GET', '/api/logs?limit=500', expect=200)
    assert len(logs_warn['items']) == len(logs_warn_base['items']), ('warn should suppress new info/debug entries', len(logs_warn_base['items']), len(logs_warn['items']), logs_warn['items'][:3])
    st, info_cfg = api(session, 'PATCH', '/api/config', {'logLevel': 'info'}, expect=200)
    assert info_cfg['values']['logLevel'] == 'info'
    st, _ = api(session, 'GET', '/api/config', expect=200)
    time.sleep(0.15)
    st, logs_info = api(session, 'GET', '/api/logs?limit=500', expect=200)
    assert len(logs_info['items']) > len(logs_warn['items']), 'restoring info must resume log entries'
    assert any(x.get('module') == 'config' and x.get('level') == 'info' and 'config updated' in x.get('message', '') for x in logs_info['items'][:6]), 'config update info log not visible after restore'
    # auth failure log (401) then blocked rejection (429) with key fields; clear bans via hot-reload afterwards
    bans_path = os.path.join(data_dir, 'bans.json')
    try:
        os.remove(bans_path)
    except FileNotFoundError:
        pass
    time.sleep(1.0)
    wrong_password = 'WrongPassword-DO-NOT-LOG-119'
    st, _, wrong_resp = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': wrong_password})
    assert st == 401, (st, wrong_resp[:300])
    wrong_json = json.loads(wrong_resp)
    assert wrong_json['failedCount'] == 1 and wrong_json['remainingAttempts'] == 4, wrong_json
    time.sleep(0.2)
    st, failed_logs = api(session, 'GET', '/api/logs?limit=200&q=admin%20login%20failed', expect=200)
    assert any(x.get('module') == 'auth' and x.get('level') == 'warn' and 'admin login failed' in x.get('message', '') and 'username=admin' in x.get('message', '') and 'client_ip=127.0.0.1' in x.get('message', '') and 'failed_count=1' in x.get('message', '') and 'remaining=4' in x.get('message', '') and 'triggered=false' in x.get('message', '') for x in failed_logs['items']), failed_logs['items'][:3]
    assert wrong_password not in json.dumps(failed_logs), 'wrong password leaked into logs'
    for attempt in range(4):
        st, _, data = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': wrong_password})
        if attempt < 3:
            assert st == 401, (attempt, st, data[:200])
        else:
            assert st == 429, (attempt, st, data[:200])
    # blocked attempt with correct password is still rejected and logged (module=auth warn)
    st, _, blocked_resp = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 429, (st, blocked_resp[:300])
    st, _, _ = raw_call('GET', '/api/config', headers={'Cookie': session[0]})
    assert st == 401, 'ban trigger must invalidate existing sessions'
    time.sleep(0.8)
    log_file_path = os.path.join(data_dir, 'logs', 'server.log')
    file_rows = [json.loads(line) for line in open(log_file_path, encoding='utf-8').read().splitlines() if line.strip()]
    assert any(r.get('module') == 'auth' and r.get('level') == 'warn' and 'admin login blocked' in r.get('message', '') and 'username=admin' in r.get('message', '') and 'client_ip=127.0.0.1' in r.get('message', '') and 'failed_count=5' in r.get('message', '') and 'locked_until=' in r.get('message', '') and 'permanent=false' in r.get('message', '') for r in file_rows), 'blocked auth log missing from server.log'
    file_mods = {r.get('module') for r in file_rows}
    assert file_mods <= allowed_modules and 'httpx_server::bootstrap' not in file_mods, file_mods
    assert wrong_password not in json.dumps(file_rows) and 'Liang12123' not in json.dumps(file_rows), 'password leaked to log file'
    # remove bans file -> watcher hot-reloads empty state, logged as auth; login works again
    os.remove(bans_path)
    time.sleep(1.2)
    st, cookie3, data3 = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data3[:300])
    session3 = (cookie3.split(';')[0], json.loads(data3)['csrfToken'])
    st, blocked_logs = api(session3, 'GET', '/api/logs?limit=200&q=admin%20login%20blocked', expect=200)
    assert any(x.get('module') == 'auth' and x.get('level') == 'warn' and 'admin login blocked' in x.get('message', '') and 'locked_until=' in x.get('message', '') and 'permanent=false' in x.get('message', '') for x in blocked_logs['items']), blocked_logs['items'][:3]
    st, reload_logs = api(session3, 'GET', '/api/logs?limit=500&q=bans.json', expect=200)
    assert any(x.get('module') == 'auth' and 'bans.json' in x.get('message', '') for x in reload_logs['items']), reload_logs['items'][:3]
    # logout log + fresh login for querying; final modules/file consistency
    st, _, logout_body = raw_call('POST', '/api/auth/logout', headers={'Cookie': session3[0], 'X-CSRF-Token': session3[1]})
    assert st == 204, (st, logout_body[:200])
    st, cookie4, data4 = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data4[:300])
    session4 = (cookie4.split(';')[0], json.loads(data4)['csrfToken'])
    st, logout_logs = api(session4, 'GET', '/api/logs?limit=500&q=admin%20logout', expect=200)
    assert any(x.get('module') == 'auth' and x.get('level') == 'info' and 'admin logout' in x.get('message', '') and 'client_ip=127.0.0.1' in x.get('message', '') for x in logout_logs['items']), logout_logs['items'][:3]
    st, final_logs = api(session4, 'GET', '/api/logs?limit=500', expect=200)
    final_text = json.dumps(final_logs)
    assert 'Liang12123' not in final_text and wrong_password not in final_text
    assert session4[0].split('=', 1)[1] not in final_text and session4[1] not in final_text
    time.sleep(0.8)
    final_file_rows = [json.loads(line) for line in open(log_file_path, encoding='utf-8').read().splitlines() if line.strip()]
    assert {r.get('module') for r in final_file_rows} <= allowed_modules
    assert any(r.get('module') == 'startup' for r in final_file_rows)
    assert any(r.get('module') == 'auth' and 'admin logout' in r.get('message', '') for r in final_file_rows)
    # ---- F-120-01: stdout uses canonical modules/readable access formatting (admin path) ----
    stdout_path = os.path.join(data_dir, 'server.stdout.log')
    stdout_text = open(stdout_path, encoding='utf-8').read()
    assert 'httpx_server::bootstrap' not in stdout_text, 'legacy bootstrap module leaked to stdout'
    assert ' startup: httpx-server ' in stdout_text, 'startup stdout line missing canonical module'
    assert ' auth: admin login success username=admin client_ip=127.0.0.1' in stdout_text, 'auth success stdout missing'
    assert 'WARN  auth: admin login failed username=admin client_ip=127.0.0.1 failed_count=1 remaining=4' in stdout_text, 'auth failure stdout missing/wrong format'
    assert 'DEBUG auth: admin login attempt username=admin client_ip=127.0.0.1' in stdout_text, 'auth debug stdout missing'
    assert ' auth: admin login blocked username=admin client_ip=127.0.0.1 failed_count=5' in stdout_text, 'auth blocked stdout missing'
    assert ' config: config updated changed_fields=' in stdout_text, 'config stdout line missing'
    assert ' instance: instance event action=' in stdout_text, 'instance stdout line missing'
    assert 'proxy: proxy access' not in stdout_text
    assert 'Liang12123' not in stdout_text and wrong_password not in stdout_text, 'password leaked to stdout'
    assert session4[0].split('=', 1)[1] not in stdout_text and session4[1] not in stdout_text, 'session/csrf leaked to stdout'
    print('D01_STDOUT_OK modules_fixed=True auth_success_failure_debug=True config_instance=True')
    # ---- F-120-02: instance business failure logs include safe errorCode/field/reason; success logs retained ----
    # update failure (422 validation)
    st, bad_update = api(session4, 'PATCH', '/api/instances/' + inst_id, {'name': ''})
    assert st == 422 and bad_update['error']['code'] == 'VALIDATION_FAILED', (st, bad_update)
    # create failure (422 validation)
    st, bad_create = api(session4, 'POST', '/api/instances', {'name': 'bad-create-failure', 'proxyPort': 0, 'tunnelPort': freeport(), 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': 18080})
    assert st == 422 and bad_create['error']['code'] == 'VALIDATION_FAILED', (st, bad_create)
    # create failure (409 PORT_CONFLICT via manager business validation) with same schema-valid ports as existing instance
    dup_proxy = before_patch['proxyPort']
    st, bad_conflict = api(session4, 'POST', '/api/instances', {'name': 'bad-create-conflict', 'proxyPort': dup_proxy, 'tunnelPort': freeport(), 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': 18080})
    assert st == 409 and bad_conflict['error']['code'] == 'PORT_CONFLICT', (st, bad_conflict)
    # delete failure (409 INSTANCE_RUNNING) on a temporary running instance, then stop + delete success
    tmp_proxy, tmp_tunnel = freeport(), freeport()
    st, tmp_inst = api(session4, 'POST', '/api/instances', {'name': 'fail-delete-running', 'proxyPort': tmp_proxy, 'tunnelPort': tmp_tunnel, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': 18080}, expect=201)
    tmp_id = tmp_inst['id']
    api(session4, 'POST', '/api/instances/' + tmp_id + '/start', expect=200)
    st, bad_delete = api(session4, 'DELETE', '/api/instances/' + tmp_id)
    assert st == 409 and bad_delete['error']['code'] == 'INSTANCE_RUNNING', (st, bad_delete)
    api(session4, 'POST', '/api/instances/' + tmp_id + '/stop', expect=200)
    st, _ = api(session4, 'DELETE', '/api/instances/' + tmp_id)
    assert st == 204, st
    # start failure (409 PORT_IN_USE): occupy an IPv6 dual-stack wildcard port
    occ = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
    occ.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
    occ.bind(('::', 0)); occ.listen(5)
    occ_port = occ.getsockname()[1]
    st, fail_inst = api(session4, 'POST', '/api/instances', {'name': 'fail-start-occupied', 'proxyPort': occ_port, 'tunnelPort': freeport(), 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': 18080}, expect=201)
    fail_id = fail_inst['id']
    st, bad_start = api(session4, 'POST', '/api/instances/' + fail_id + '/start')
    assert st == 409 and bad_start['error']['code'] == 'PORT_IN_USE', (st, bad_start)
    occ.close()
    st, _ = api(session4, 'DELETE', '/api/instances/' + fail_id)
    assert st == 204, st
    time.sleep(0.3)
    st, fail_logs = api(session4, 'GET', '/api/logs?limit=500&q=result=failure', expect=200)
    fail_items = fail_logs['items']
    def failure_line(action, code, field, iid=None, name=None, items=None):
        for item in (fail_items if items is None else items):
            msg = item.get('message', '')
            if item.get('module') != 'instance' or item.get('level') != 'warn': continue
            if ('instance event action=' + action + ' result=failure') not in msg: continue
            if ('errorCode=' + code) not in msg or ('field=' + field) not in msg or 'reason=' not in msg: continue
            if iid is not None and item.get('instanceId') != iid: continue
            if name is not None and ('name=' + name) not in msg: continue
            return item
        raise AssertionError(('missing failure log', action, code, field, iid, fail_items[:12]))
    assert failure_line('instance.create', 'VALIDATION_FAILED', 'proxyPort'), fail_items[:12]
    assert failure_line('instance.create', 'PORT_CONFLICT', 'proxyPort', name='bad-create-conflict'), fail_items[:12]
    assert failure_line('instance.update', 'VALIDATION_FAILED', 'name', iid=inst_id), fail_items[:8]
    assert failure_line('instance.delete', 'INSTANCE_RUNNING', 'id', iid=tmp_id), fail_items[:8]
    assert failure_line('instance.start', 'PORT_IN_USE', 'proxyPort', iid=fail_id, name='fail-start-occupied'), fail_items[:8]
    fail_text = json.dumps(fail_items)
    for secret in ('Liang12123', wrong_password, old_token, new_token):
        assert secret not in fail_text, 'instance failure logs leaked sensitive value'
    # start/stop on a non-existent instance are failures too: 404 NOT_FOUND must be logged with errorCode/field/reason.
    unknown_id = '00000000-0000-4000-8000-0000000000aa'
    st, nf_start = api(session4, 'POST', '/api/instances/' + unknown_id + '/start')
    assert st == 404 and nf_start['error']['code'] == 'NOT_FOUND', (st, nf_start)
    st, nf_stop = api(session4, 'POST', '/api/instances/' + unknown_id + '/stop')
    assert st == 404 and nf_stop['error']['code'] == 'NOT_FOUND', (st, nf_stop)
    # malformed JSON bodies for create/update are request failures too (400 BAD_REQUEST) and must be logged.
    auth_headers = {'Cookie': session4[0], 'X-CSRF-Token': session4[1]}
    st, _, bad_json_create = raw_call('POST', '/api/instances', b'{"name": "broken"', headers=auth_headers)
    assert st == 400 and json.loads(bad_json_create)['error']['code'] == 'BAD_REQUEST', (st, bad_json_create[:300])
    st, _, bad_json_update = raw_call('PATCH', '/api/instances/' + inst_id, b'{not-json', headers=auth_headers)
    assert st == 400 and json.loads(bad_json_update)['error']['code'] == 'BAD_REQUEST', (st, bad_json_update[:300])
    time.sleep(0.3)
    st, nf_logs = api(session4, 'GET', '/api/logs?limit=500&q=errorCode=NOT_FOUND', expect=200)
    nf_item_start = failure_line('instance.start', 'NOT_FOUND', 'start', iid=unknown_id, items=nf_logs['items'])
    nf_item_stop = failure_line('instance.stop', 'NOT_FOUND', 'stop', iid=unknown_id, items=nf_logs['items'])
    assert 'reason=not_found (instance does not exist)' in nf_item_start['message'], nf_item_start
    assert 'reason=not_found (instance does not exist)' in nf_item_stop['message'], nf_item_stop
    st, bad_json_logs = api(session4, 'GET', '/api/logs?limit=500&q=errorCode=BAD_REQUEST', expect=200)
    bad_create_item = failure_line('instance.create', 'BAD_REQUEST', 'parse', items=bad_json_logs['items'])
    bad_update_item = failure_line('instance.update', 'BAD_REQUEST', 'parse', iid=inst_id, items=bad_json_logs['items'])
    assert 'reason=bad_request (malformed or structurally invalid request body)' in bad_create_item['message'], bad_create_item
    assert 'reason=bad_request (malformed or structurally invalid request body)' in bad_update_item['message'], bad_update_item
    assert json.dumps(nf_logs).count('tunnelToken') == 0 and json.dumps(bad_json_logs).count('tunnelToken') == 0
    assert auth_headers['X-CSRF-Token'] not in json.dumps(nf_logs) + json.dumps(bad_json_logs), 'csrf token leaked into failure logs'
    # server.log and stdout must also carry the failure errorCode/field/reason (and success logs remain)
    time.sleep(0.7)
    rows_final = [json.loads(line) for line in open(log_file_path, encoding='utf-8').read().splitlines() if line.strip()]
    assert any(r.get('module') == 'instance' and 'action=instance.start result=failure errorCode=PORT_IN_USE field=proxyPort' in r.get('message', '') for r in rows_final), 'PORT_IN_USE failure log missing from server.log'
    stdout_final = open(stdout_path, encoding='utf-8').read()
    assert ' instance: instance event action=instance.start result=failure errorCode=PORT_IN_USE field=proxyPort name=fail-start-occupied reason=port_in_use' in stdout_final, 'PORT_IN_USE failure log missing from stdout'
    assert ' instance: instance event action=instance.create result=failure errorCode=VALIDATION_FAILED field=proxyPort name=- reason=validation_failed' in stdout_final
    assert ' instance: instance event action=instance.create result=failure errorCode=PORT_CONFLICT field=proxyPort name=bad-create-conflict reason=port_conflict' in stdout_final
    assert ' instance: instance event action=instance.update result=failure errorCode=VALIDATION_FAILED field=name' in stdout_final
    assert ' instance: instance event action=instance.delete result=failure errorCode=INSTANCE_RUNNING field=id' in stdout_final
    assert ' instance: instance event action=instance.start result=failure errorCode=NOT_FOUND field=start name=- reason=not_found (instance does not exist)' in stdout_final, 'NOT_FOUND start failure log missing from stdout'
    assert ' instance: instance event action=instance.stop result=failure errorCode=NOT_FOUND field=stop name=- reason=not_found (instance does not exist)' in stdout_final, 'NOT_FOUND stop failure log missing from stdout'
    assert ' instance: instance event action=instance.create result=failure errorCode=BAD_REQUEST field=parse name=- reason=bad_request' in stdout_final, 'BAD_REQUEST create failure log missing from stdout'
    assert ' instance: instance event action=instance.update result=failure errorCode=BAD_REQUEST field=parse name=- reason=bad_request' in stdout_final, 'BAD_REQUEST update failure log missing from stdout'
    assert any(r.get('module') == 'instance' and 'action=instance.start result=failure errorCode=NOT_FOUND field=start' in r.get('message', '') for r in rows_final), 'NOT_FOUND start failure log missing from server.log'
    assert any(r.get('module') == 'instance' and 'action=instance.stop result=failure errorCode=NOT_FOUND field=stop' in r.get('message', '') for r in rows_final), 'NOT_FOUND stop failure log missing from server.log'
    assert any(r.get('module') == 'instance' and 'action=instance.create result=failure errorCode=BAD_REQUEST field=parse' in r.get('message', '') for r in rows_final), 'BAD_REQUEST create failure log missing from server.log'
    assert any(r.get('module') == 'instance' and 'action=instance.update result=failure errorCode=BAD_REQUEST field=parse' in r.get('message', '') for r in rows_final), 'BAD_REQUEST update failure log missing from server.log'
    st, all_final_logs = api(session4, 'GET', '/api/logs?limit=500', expect=200)
    success_actions = ['instance.create', 'instance.update', 'instance.delete', 'instance.start', 'instance.stop']
    for action in success_actions:
        assert any(x.get('module') == 'instance' and x.get('level') == 'info' and ('instance event action=' + action + ' result=success') in x.get('message', '') for x in all_final_logs['items']), ('success log missing', action)
    print('F120_INSTANCE_FAIL_LOGS_OK create=VALIDATION_FAILED update=VALIDATION_FAILED delete=INSTANCE_RUNNING start=PORT_IN_USE stdout_file_api=True')
    print('D01_LOGS_OK modules=' + str(sorted(file_mods)) + ' debug_seen=' + str(len(debug_items)) + ' warn_suppressed=True blocked_logged=True')
    print('RACE_OK')
elif mode == 'verify_restart':
    session = login()
    st, cfg = api(session, 'GET', '/api/config', expect=200)
    st, listing = api(session, 'GET', '/api/instances', expect=200)
    server = json.loads(open(os.path.join(data_dir, 'server.json'), encoding='utf-8').read())
    instances = json.loads(open(os.path.join(data_dir, 'instances.json'), encoding='utf-8').read())
    assert cfg['values']['adminPort'] == server['adminPort'], (cfg['values']['adminPort'], server['adminPort'])
    assert cfg['values']['sessionTtlSeconds'] == 120, cfg['values']['sessionTtlSeconds']
    assert len(listing['items']) == len(instances['instances']), (len(listing['items']), len(instances['instances']))
    ports = [v for x in listing['items'] for v in (x['proxyPort'], x['tunnelPort'])]
    assert len(ports) == len(set(ports)) and server['adminPort'] not in ports, (server['adminPort'], ports)
    print('RESTART_OK')
elif mode == 'access':
    # F-120-01 permanent real-proxy regression: real debug client + target + debug server stdout/API/file.
    class AccessTarget(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            body = b'OK-ACCESS'
            self.send_response(200)
            self.send_header('Content-Length', str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        def log_message(self, *args):
            pass
    target_port = freeport()
    target = http.server.ThreadingHTTPServer(('127.0.0.1', target_port), AccessTarget)
    threading.Thread(target=target.serve_forever, daemon=True).start()
    root = os.path.dirname(os.path.dirname(os.path.abspath(static_dir)))
    client_exe = os.path.join(root, 'target', 'debug', 'httpx-client.exe')
    assert os.path.isfile(client_exe), ('debug httpx-client.exe missing', client_exe)
    session = login()
    proxy_port, tunnel_port = freeport(), freeport()
    st, inst = api(session, 'POST', '/api/instances', {'name': 'access-e2e', 'proxyPort': proxy_port, 'tunnelPort': tunnel_port, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': target_port, 'ipWhitelist': ['0.0.0.0/0', '::/0'], 'tunnelIpWhitelist': ['0.0.0.0/0', '::/0']}, expect=201)
    iid = inst['id']; token = inst['tunnelToken']
    api(session, 'POST', '/api/instances/' + iid + '/start', expect=200)
    client_out = open(os.path.join(data_dir, 'client.stdout.log'), 'wb')
    env = dict(os.environ); env['HTTPPROXY_TUNNEL_TOKEN'] = token
    client = subprocess.Popen([client_exe, '--server-host', '127.0.0.1', '--server-port', str(tunnel_port), '--insecure', '--client-id', 'e2e-access'], stdout=client_out, stderr=subprocess.STDOUT, env=env)
    ok = False
    try:
        deadline = time.time() + 20; view = None
        while time.time() < deadline:
            _, view = api(session, 'GET', '/api/instances/' + iid, expect=200)
            if view['status']['connectedClients'] >= 1: break
            time.sleep(0.25)
        assert view['status']['connectedClients'] >= 1, view['status']
        st, _, body = call(proxy_port, 'GET', '/ok?secret=query')
        assert st == 200 and body == b'OK-ACCESS', (st, body[:200])
        api(session, 'PATCH', '/api/instances/' + iid, {'ipWhitelist': ['10.0.0.1']}, expect=200)
        time.sleep(0.3)
        st, _, body = call(proxy_port, 'GET', '/blocked?x=1')
        assert st == 403, (st, body[:200])
        time.sleep(0.5)
        st, logs = api(session, 'GET', '/api/logs?limit=500', expect=200)
        access = [x for x in logs['items'] if x.get('module') == 'access']
        allowed = [x for x in access if x.get('path') == '/ok' and x.get('status') == 200]
        blocked = [x for x in access if x.get('path') == '/blocked' and x.get('status') == 403]
        assert allowed and blocked, access
        a, b = allowed[0], blocked[0]
        assert a.get('method') == 'GET' and a.get('instanceId') == iid and a.get('client_ip') == '127.0.0.1' and isinstance(a.get('duration_ms'), int) and isinstance(a.get('bytes'), int) and a['bytes'] > 0 and a.get('blocked') is False and a.get('aborted') is False, a
        assert 'proxy access method=GET path=/ok status=200' in a.get('message', '') and 'duration_ms=' in a['message'] and 'bytes=' in a['message'] and 'client_ip=127.0.0.1' in a['message'], a
        assert b.get('method') == 'GET' and b.get('instanceId') == iid and b.get('client_ip') == '127.0.0.1' and isinstance(b.get('duration_ms'), int) and isinstance(b.get('bytes'), int) and b.get('blocked') is True, b
        assert 'proxy access method=GET path=/blocked status=403' in b.get('message', ''), b
        mods = {x.get('module') for x in logs['items']}
        allowed_modules = {'auth', 'config', 'instance', 'tunnel', 'proxy', 'access', 'client', 'metrics', 'storage', 'admin', 'audit', 'startup'}
        assert mods <= allowed_modules and 'access' in mods and 'startup' in mods and 'httpx_server::bootstrap' not in mods, mods
        assert 'secret=query' not in json.dumps(logs), 'query leaked into API logs'
        api(session, 'POST', '/api/instances/' + iid + '/stop', expect=200)
        time.sleep(0.8)
        rows = [json.loads(line) for line in open(os.path.join(data_dir, 'logs', 'server.log'), encoding='utf-8').read().splitlines() if line.strip()]
        fa = [r for r in rows if r.get('module') == 'access' and r.get('path') == '/ok' and r.get('status') == 200]
        fb = [r for r in rows if r.get('module') == 'access' and r.get('path') == '/blocked' and r.get('status') == 403]
        assert fa and fb, [r for r in rows if r.get('module') == 'access']
        assert fa[0].get('method') == 'GET' and fa[0].get('instanceId') == iid and fa[0].get('client_ip') == '127.0.0.1' and isinstance(fa[0].get('duration_ms'), int) and isinstance(fa[0].get('bytes'), int), fa[0]
        assert fb[0].get('blocked') is True and 'path=/blocked status=403' in fb[0].get('message', ''), fb[0]
        stdout_path = os.path.join(data_dir, 'server.stdout.log')
        stdout_text = open(stdout_path, encoding='utf-8').read()
        assert 'httpx_server::bootstrap' not in stdout_text, 'legacy bootstrap target in stdout'
        assert 'proxy: proxy access' not in stdout_text, 'legacy proxy target for access event in stdout'
        assert ' startup: httpx-server ' in stdout_text, 'startup canonical module missing from stdout'
        assert ' auth: admin login success' in stdout_text, 'auth canonical module missing from stdout'
        assert ' instance: instance event action=' in stdout_text, 'instance canonical module missing from stdout'
        assert ' access: proxy access method=GET path=/ok status=200' in stdout_text, 'stdout allowed access line missing canonical module/fields'
        assert ' access: proxy access method=GET path=/blocked status=403' in stdout_text, 'stdout blocked access line missing canonical module/fields'
        allowed_line = [line for line in stdout_text.splitlines() if ' access: proxy access method=GET path=/ok status=200' in line][0]
        for token_part in ('duration_ms=', 'bytes=', 'client_ip=127.0.0.1', 'blocked=false', 'aborted=false'):
            assert token_part in allowed_line, (token_part, allowed_line)
        blocked_line = [line for line in stdout_text.splitlines() if ' access: proxy access method=GET path=/blocked status=403' in line][0]
        assert 'blocked=true' in blocked_line and 'duration_ms=' in blocked_line and 'bytes=' in blocked_line and 'client_ip=127.0.0.1' in blocked_line, blocked_line
        assert 'secret=query' not in stdout_text and '?x=1' not in stdout_text, 'query leaked into stdout access log'
        assert any(' proxy: ' in line for line in stdout_text.splitlines()), 'non-access proxy canonical module lines missing from stdout'
        assert 'Liang12123' not in stdout_text and token not in stdout_text, 'secret leaked into stdout'
        print('F120_ACCESS_OK stdout_modules=[access,proxy,startup,auth,instance] access_api=' + str(len(access)) + ' access_file=' + str(len(fa) + len(fb)) + ' blocked_stdout=true query_stripped=true')
        ok = True
    finally:
        if client.poll() is None:
            client.terminate()
            try: client.wait(timeout=5)
            except Exception: client.kill()
        client_out.close()
        target.shutdown()
        if not ok:
            print('ACCESS_MODE_TEMP_KEPT=' + data_dir)
else:
    raise SystemExit('unknown mode')
"#;

#[test]
fn real_process_shared_topology_concurrency_restart_and_api_surface() {
    let dir = temp_dir("e2e");
    let script = dir.join("wp11_e2e.py");
    std::fs::write(&script, PY).expect("write helper");
    let static_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..\\..\\web\\out");
    assert!(
        static_dir.join("index.html").is_file(),
        "real web/out required for E2E"
    );
    let admin_port = free_port();
    let child = spawn_server(&dir, admin_port, &static_dir);
    let status = Command::new("python")
        .arg(&script)
        .arg("race")
        .arg(admin_port.to_string())
        .arg(&dir)
        .arg(&static_dir)
        .status()
        .expect("run python race helper");
    assert!(status.success(), "real-process race/API helper failed");
    drop(child);
    // Real restart with the same dataDir: persisted server.json/instances.json must load cleanly.
    let admin_port2 = free_port();
    let child2 = spawn_server(&dir, admin_port2, &static_dir);
    let status2 = Command::new("python")
        .arg(&script)
        .arg("verify_restart")
        .arg(admin_port2.to_string())
        .arg(&dir)
        .arg(&static_dir)
        .status()
        .expect("run python restart helper");
    assert!(status2.success(), "restart verification failed");
    drop(child2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn real_debug_proxy_access_logs_stdout_api_and_file() {
    let dir = temp_dir("access-e2e");
    let script = dir.join("wp11_access.py");
    std::fs::write(&script, PY).expect("write access helper");
    let static_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..\\..\\web\\out");
    assert!(
        static_dir.join("index.html").is_file(),
        "real web/out required for E2E"
    );
    let admin_port = free_port();
    let child = spawn_server(&dir, admin_port, &static_dir);
    let status = Command::new("python")
        .arg(&script)
        .arg("access")
        .arg(admin_port.to_string())
        .arg(&dir)
        .arg(&static_dir)
        .status()
        .expect("run python access helper");
    drop(child);
    assert!(
        status.success(),
        "real debug proxy access stdout/API/file E2E failed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn create_req(name: &str, proxy_port: u16, tunnel_port: u16) -> InstanceCreate {
    InstanceCreate {
        name: name.to_owned(),
        proxy_port,
        tunnel_port,
        target_scheme: Default::default(),
        target_host: "127.0.0.1".to_owned(),
        target_port: 18080,
        ip_whitelist: Vec::new(),
        tunnel_ip_whitelist: vec!["0.0.0.0/0".to_owned(), "::/0".to_owned()],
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn graceful_shutdown_gates_auto_resume_stops_instances_in_parallel_and_releases_ports() {
    let dir = temp_dir("shutdown");
    let tls = httpx_tls::load_or_generate_server_tls(None, None, &dir).expect("test tls");
    let metrics_cancel = CancellationToken::new();
    let metrics = Arc::new(MetricsService::start(
        || MetricsSettings {
            enabled: true,
            interval_seconds: 3600,
            ..MetricsSettings::default()
        },
        dir.join("metrics.db"),
        metrics_cancel.child_token(),
    ));
    let audit = AuditStore::open(dir.join("audit").join("audit.jsonl")).expect("audit store");
    let (manager, warnings) = InstanceManager::load_or_initialize_with_topology(
        &dir,
        tls.clone(),
        metrics.clone(),
        audit.clone(),
        fixed_admin_ports(9443, 9443),
        new_topology_lock(),
    )
    .expect("load manager");
    assert!(warnings.is_empty());
    let admin_actor = RequestActor::admin("127.0.0.1");
    let ports = free_ports(6);
    let mut ids = Vec::new();
    for index in 0..3 {
        let view = manager
            .create(
                create_req(
                    &format!("shutdown-{index}"),
                    ports[index * 2],
                    ports[index * 2 + 1],
                ),
                &admin_actor,
            )
            .await
            .expect("create instance");
        ids.push(view.config.id);
    }
    drop(manager);
    // Seed desiredState=running for all three instances while they are stopped.
    let path = dir.join("instances.json");
    let mut raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("read instances"))
            .expect("parse instances");
    for instance in raw["instances"].as_array_mut().expect("instances array") {
        instance["desiredState"] = serde_json::Value::String("running".to_owned());
    }
    std::fs::write(
        &path,
        serde_json::to_string_pretty(&raw).expect("serialize"),
    )
    .expect("seed");

    let (manager, _) = InstanceManager::load_or_initialize_with_topology(
        &dir,
        tls,
        metrics.clone(),
        audit.clone(),
        fixed_admin_ports(9443, 9443),
        new_topology_lock(),
    )
    .expect("reload manager");
    let manager = Arc::new(manager);
    // Pre-start one instance (desired running) and hold an in-flight raw TCP connection to its proxy
    // port so graceful stop must exercise the R-41 grace/force path.
    let first = manager
        .start(ids[0], &admin_actor)
        .await
        .expect("pre-start first");
    assert_eq!(first.status.state, InstanceState::Running);
    let in_flight =
        std::net::TcpStream::connect(("127.0.0.1", ports[0])).expect("in-flight TCP connection");
    let resume_manager = manager.clone();
    let auto_resume_task = tokio::spawn(async move {
        let _ = resume_manager.auto_resume().await;
    });
    // Let auto_resume begin starting the remaining desired-running instances, then start shutdown.
    tokio::task::yield_now().await;

    let listener_cancel = CancellationToken::new();
    let listener_token = listener_cancel.clone();
    let listener_task = tokio::spawn(async move {
        listener_token.cancelled().await;
    });
    let retention_cancel = CancellationToken::new();
    let retention_token = retention_cancel.clone();
    let retention_task = tokio::spawn(async move {
        retention_token.cancelled().await;
    });
    let bg_one_token = retention_cancel.child_token();
    let bg_one = tokio::spawn(async move {
        bg_one_token.cancelled().await;
    });
    let bg_two_token = retention_cancel.child_token();
    let bg_two = tokio::spawn(async move {
        bg_two_token.cancelled().await;
    });
    let log_store = LogStore::memory(64);
    let shutdown_log_context = ShutdownLogContext {
        version: httpx_server::state::SERVER_VERSION,
        data_dir: dir.display().to_string(),
        static_dir: "test-static".to_owned(),
        admin_bind: "127.0.0.1".to_owned(),
        admin_port: 9443,
        local_addr: "127.0.0.1:9443".to_owned(),
    };
    let started = Instant::now();
    tokio::time::timeout(
        Duration::from_secs(12),
        shutdown_ordered_with_instances(
            listener_cancel,
            vec![listener_task],
            manager.clone(),
            auto_resume_task,
            metrics_cancel,
            metrics.clone(),
            retention_cancel,
            retention_task,
            log_store,
            vec![bg_one, bg_two],
            shutdown_log_context,
        ),
    )
    .await
    .expect("shutdown must complete within 12s outer test guard");
    let elapsed = started.elapsed();
    println!("graceful shutdown elapsed_ms={}", elapsed.as_millis());
    assert!(
        elapsed <= Duration::from_secs(10),
        "graceful shutdown must finish within 10s, took {elapsed:?}"
    );
    assert!(
        metrics.is_stopped(),
        "metrics service must be stopped/joined"
    );
    drop(in_flight);

    // Gate: a late auto_resume must not start anything.
    let late = manager.auto_resume().await;
    assert!(
        late.is_empty(),
        "shutdown gate must prevent late auto_resume: {late:?}"
    );
    tokio::time::sleep(Duration::from_millis(150)).await;

    // Every instance final state: Stopped / desired Stopped / runtime None; both ports releasable.
    let views = manager.list();
    assert_eq!(views.len(), 3);
    for view in &views {
        assert_eq!(
            view.status.state,
            InstanceState::Stopped,
            "id={}",
            view.config.id
        );
        assert_eq!(
            view.desired_state,
            DesiredState::Stopped,
            "id={}",
            view.config.id
        );
        assert_eq!(view.status.connected_clients, 0);
        assert!(view.status.last_error.is_none());
        assert!(
            TcpListener::bind(("0.0.0.0", view.config.proxy_port)).is_ok(),
            "proxy port {} must be released",
            view.config.proxy_port
        );
        assert!(
            TcpListener::bind(("0.0.0.0", view.config.tunnel_port)).is_ok(),
            "tunnel port {} must be released",
            view.config.tunnel_port
        );
    }
    // Persisted instances.json must also show desiredState=stopped for all entries.
    let persisted: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("persisted instances"))
            .expect("parse persisted");
    for instance in persisted["instances"].as_array().expect("array") {
        assert_eq!(instance["desiredState"], "stopped");
    }
    // Every instance must have an instance.stop success audit event from the shutdown path.
    let audit_text =
        std::fs::read_to_string(dir.join("audit").join("audit.jsonl")).expect("audit log");
    for id in &ids {
        let target = format!("instance:{id}");
        let found = audit_text.lines().any(|line| {
            serde_json::from_str::<serde_json::Value>(line)
                .ok()
                .is_some_and(|event| {
                    event["action"] == "instance.stop"
                        && event["target"] == target
                        && event["result"] == "success"
                })
        });
        assert!(found, "missing instance.stop success audit for {id}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
