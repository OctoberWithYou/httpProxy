//! QA-PROXY-01/02 真实 debug 端到端回归：真实 httpx-server + 既有 debug httpx-client + Python HTTPS/TLS/明文目标。
//!
//! QA-PROXY-01：运行中 PATCH 实际改变请求级 AUTH_OK 快照字段（`targetTlsInsecure`、
//! `targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`）时，服务端在
//! `update_hot` 后关闭既有隧道客户端；同一 client 进程按既有退避（首等 1s）自动重连取得新 AUTH_OK
//! （≤2.2s 容差，实测打印）。仅 `compressionLevel`/`heartbeatIntervalSeconds`（连接级 K-07）或
//! `ipWhitelist`/`maxConcurrentRequests`/`name`/no-op 变化**不**触发断连。实例不重启
//! （state/since/desiredState/tunnelToken 不变；仅 `instance.update` 审计、无 `instance.token.rotate`）。
//! 双客户端全部重连恢复；`since` 不变；旧快照无法满足的效果逐一验证：自签 HTTPS 目标
//! insecure=false→502、PATCH true 后同客户端 200；响应头超时 5000→300ms 后 `/hang-headers` 约 0.3s
//! 返回 504（旧快照会拖到 5s）；请求体上限 1024→4096 后 3000B POST 成功、调回 1024 后 1025B→413。
//!
//! QA-PROXY-02：HTTPS 目标指向只 accept/读 ClientHello 却不回复的明文端口（`targetConnectTimeoutMs`
//! =1000）→ 约 1s（≤4s）返回 502 `BAD_GATEWAY`（不再 504），目标收到 0 个 HTTP 请求；TCP 拒绝→502。
//!
//! 依赖既有 `target/debug/httpx-client.exe`（client crate 未改，debug 目标；不触碰 `target/release`）。

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral port");
    listener.local_addr().expect("addr").port()
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "httpx-qa-proxy-{label}-{}",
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

const PY: &str = r##"import http.client, http.server, json, os, socket, ssl, subprocess, sys, threading, time
mode, port, data_dir, static_dir = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ctx = ssl._create_unverified_context()


def freeport():
    s = socket.socket()
    s.bind(('127.0.0.1', 0))
    p = s.getsockname()[1]
    s.close()
    return p


def call(port, method, path, body=None, headers=None, timeout=25):
    c = http.client.HTTPSConnection('127.0.0.1', port, context=ctx, timeout=timeout)
    h = dict(headers or {})
    payload = None
    if body is not None:
        if isinstance(body, (bytes, bytearray)):
            payload = bytes(body)
        else:
            payload = json.dumps(body).encode()
            h['Content-Type'] = 'application/json'
    c.request(method, path, body=payload, headers=h)
    r = c.getresponse()
    data = r.read()
    hs = {k.lower(): v for k, v in r.getheaders()}
    c.close()
    return r.status, hs, data


def wait_health():
    deadline = time.time() + 30
    while time.time() < deadline:
        try:
            st, _, _ = call(port, 'GET', '/api/health')
            if st == 200:
                return
        except Exception:
            pass
        time.sleep(0.25)
    raise AssertionError('health timeout')


def login():
    st, hs, data = call(port, 'POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data[:300])
    j = json.loads(data)
    return (hs['set-cookie'].split(';')[0], j['csrfToken'])


def api(session, method, path, body=None):
    h = {'Cookie': session[0]}
    if method not in ('GET', 'HEAD'):
        h['X-CSRF-Token'] = session[1]
    st, _, data = call(port, method, path, body, h)
    return st, (json.loads(data) if data else None)


def err_code(body):
    try:
        return json.loads(body)['error']['code']
    except Exception:
        return None


def proxy_get(proxy_port, path, timeout=25):
    t0 = time.time()
    c = http.client.HTTPSConnection('127.0.0.1', proxy_port, context=ctx, timeout=timeout)
    c.request('GET', path)
    r = c.getresponse()
    data = r.read()
    c.close()
    return r.status, data, time.time() - t0


def proxy_post(proxy_port, path, payload, timeout=25):
    t0 = time.time()
    c = http.client.HTTPSConnection('127.0.0.1', proxy_port, context=ctx, timeout=timeout)
    c.request('POST', path, body=payload, headers={'Content-Type': 'application/octet-stream'})
    r = c.getresponse()
    data = r.read()
    c.close()
    return r.status, data, time.time() - t0


def create(session, body):
    st, j = api(session, 'POST', '/api/instances', body)
    assert st == 201, ('create instance failed', st, j)
    return j


def start_inst(session, iid):
    st, v = api(session, 'POST', '/api/instances/' + iid + '/start')
    assert st == 200, ('start instance failed', st, v)
    return v


def get_inst(session, iid):
    st, v = api(session, 'GET', '/api/instances/' + iid)
    assert st == 200, (st, v)
    return v


def wait_clients(session, iid, want, timeout=10.0):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        last = get_inst(session, iid)['status']['connectedClients']
        if last == want:
            return last
        time.sleep(0.03)
    raise AssertionError(('connectedClients did not reach', want, 'last', last))


def audit_items(session):
    st, j = api(session, 'GET', '/api/audit?limit=500')
    assert st == 200, (st, j)
    return j['items']


def max_audit_id(items):
    return max([x['id'] for x in items] or [0])


clients = []


def spawn_client(tunnel_port, token, label, exe):
    env = dict(os.environ)
    env['HTTPPROXY_TUNNEL_TOKEN'] = token
    f = open(os.path.join(data_dir, 'client-' + label + '.stdout.log'), 'wb')
    p = subprocess.Popen([exe, '--server-host', '127.0.0.1', '--server-port', str(tunnel_port), '--insecure', '--client-id', label], stdout=f, stderr=subprocess.STDOUT, env=env)
    clients.append((p, f))
    return p


def assert_clients_alive(procs, label):
    for p in procs:
        assert p.poll() is None, ('client exited unexpectedly', label, p.returncode)


# ---- targets ----
cert = os.path.join(data_dir, 'tls', 'self-signed.crt')
key = os.path.join(data_dir, 'tls', 'self-signed.key')
assert os.path.isfile(cert) and os.path.isfile(key), 'server self-signed TLS material missing'
target_state = {'ok': 0, 'echo': 0, 'hang': 0}


class TlsTarget(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def _send(self, status, body, ctype='application/octet-stream'):
        self.send_response(status)
        self.send_header('Content-Type', ctype)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        if self.path.startswith('/hang-headers'):
            target_state['hang'] += 1
            time.sleep(3.0)
            try:
                self._send(200, b'LATE-HEADERS')
            except Exception:
                pass
            return
        if self.path.startswith('/ok'):
            target_state['ok'] += 1
            self._send(200, b'SELF-SIGNED-OK-0123456789')
            return
        self._send(404, b'nf')

    def do_POST(self):
        n = int(self.headers.get('Content-Length', '0') or '0')
        body = self.rfile.read(n) if n else b''
        if self.path.startswith('/echo'):
            target_state['echo'] += 1
            self._send(200, json.dumps({'len': len(body)}).encode(), 'application/json')
            return
        self._send(404, b'nf')

    def log_message(self, *a):
        pass


class QuietThreadingHTTPServer(http.server.ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        pass  # expected: strict self-signed handshakes are deliberately aborted by the client


https_srv = QuietThreadingHTTPServer(('127.0.0.1', 0), TlsTarget)
sslctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
sslctx.load_cert_chain(certfile=cert, keyfile=key)
https_srv.socket = sslctx.wrap_socket(https_srv.socket, server_side=True)
https_port = https_srv.server_address[1]
threading.Thread(target=https_srv.serve_forever, daemon=True).start()

# Plaintext listener that accepts and reads (TLS ClientHello) but never replies and never sees HTTP.
plain_state = {'accepts': 0, 'bytes': 0, 'http_requests': 0}
plain_listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
plain_listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
plain_listener.bind(('127.0.0.1', 0))
plain_listener.listen(32)
plain_port = plain_listener.getsockname()[1]
stop_flag = threading.Event()


def plain_hold(conn):
    conn.settimeout(15.0)
    data = b''
    try:
        while len(data) <= 262144:
            chunk = conn.recv(4096)
            if not chunk:
                return
            data += chunk
            plain_state['bytes'] = max(plain_state['bytes'], len(data))
            if b'\r\n\r\n' in data:
                plain_state['http_requests'] += 1
                break
        while conn.recv(4096):
            pass
    except Exception:
        pass
    finally:
        try:
            conn.close()
        except Exception:
            pass


def plain_loop():
    plain_listener.settimeout(0.2)
    while not stop_flag.is_set():
        try:
            conn, _ = plain_listener.accept()
        except socket.timeout:
            continue
        except OSError:
            break
        plain_state['accepts'] += 1
        threading.Thread(target=plain_hold, args=(conn,), daemon=True).start()


threading.Thread(target=plain_loop, daemon=True).start()

# Bound-but-not-listening TCP port: OS refuses connections (no listener) while the port stays reserved.
refuse_sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
refuse_sock.bind(('127.0.0.1', 0))
refuse_port = refuse_sock.getsockname()[1]

try:
    wait_health()
    session = login()
    root = os.path.dirname(os.path.dirname(os.path.abspath(static_dir)))
    client_exe = os.path.join(root, 'target', 'debug', 'httpx-client.exe')
    assert os.path.isfile(client_exe), ('debug httpx-client.exe missing', client_exe)

    # ===== QA-PROXY-02: HTTPS target -> silent plaintext port (TCP established, TLS handshake timeout) =====
    plain_proxy, plain_tunnel = freeport(), freeport()
    plain_inst = create(session, {'name': 'qa-proxy02-plaintext', 'proxyPort': plain_proxy, 'tunnelPort': plain_tunnel, 'targetScheme': 'https', 'targetHost': '127.0.0.1', 'targetPort': plain_port, 'tunnelIpWhitelist': ['0.0.0.0/0', '::/0'], 'targetTlsInsecure': True, 'targetConnectTimeoutMs': 1000, 'targetResponseHeaderTimeoutMs': 3000})
    plain_id = plain_inst['id']
    start_inst(session, plain_id)
    plain_client = spawn_client(plain_tunnel, plain_inst['tunnelToken'], 'plain', client_exe)
    wait_clients(session, plain_id, 1)
    st, body, elapsed = proxy_get(plain_proxy, '/plaintext-probe?x=1', timeout=15)
    assert st == 502 and err_code(body) == 'BAD_GATEWAY', ('https->plaintext must be 502 BAD_GATEWAY', st, body[:300])
    assert 0.8 <= elapsed <= 4.0, ('TLS handshake timeout should fire ~1000ms (<=4s)', elapsed)
    assert plain_state['http_requests'] == 0, ('plaintext target must receive zero HTTP requests', plain_state)
    assert plain_state['accepts'] >= 1 and plain_state['bytes'] > 0, ('plaintext target must have observed TLS ClientHello bytes', plain_state)
    pv = get_inst(session, plain_id)
    assert pv['status']['state'] == 'running' and pv['status']['connectedClients'] == 1, pv['status']
    assert plain_client.poll() is None
    print('QA_PROXY_02_TLS_PHASE_OK elapsed=%.2f status=502 code=BAD_GATEWAY target_http=%d clienthello_bytes=%d' % (elapsed, plain_state['http_requests'], plain_state['bytes']))

    # Default 10000ms budget: PATCH targetConnectTimeoutMs 1000 -> 10000 on the existing client (must reconnect),
    # then the same silent plaintext target yields 502 after ~10s (bounded, not hanging) with zero HTTP at target.
    t0 = time.time()
    st, patched = api(session, 'PATCH', '/api/instances/' + plain_id, {'targetConnectTimeoutMs': 10000})
    assert st == 200 and patched['status']['state'] == 'running' and patched['tunnelToken'] == plain_inst['tunnelToken'], (st, patched)
    assert get_inst(session, plain_id)['status']['connectedClients'] == 0, 'plaintext instance client must be closed on targetConnectTimeoutMs change'
    wait_clients(session, plain_id, 1, timeout=4.0)
    plain_reconnect = time.time() - t0
    assert plain_reconnect <= 2.2, ('plaintext instance reconnect too slow', plain_reconnect)
    assert plain_client.poll() is None
    st, body, elapsed = proxy_get(plain_proxy, '/plaintext-probe-default-budget', timeout=25)
    assert st == 502 and err_code(body) == 'BAD_GATEWAY', ('https->plaintext with default 10000ms budget must be 502 BAD_GATEWAY', st, body[:300])
    assert 9.0 <= elapsed <= 12.0, ('default budget TLS handshake timeout should fire ~10000ms and stay bounded', elapsed)
    assert plain_state['http_requests'] == 0, ('plaintext target must still receive zero HTTP requests', plain_state)
    print('QA_PROXY_02_TLS_PHASE_DEFAULT_BUDGET_OK elapsed=%.2f status=502 code=BAD_GATEWAY reconnect_s=%.2f target_http=%d' % (elapsed, plain_reconnect, plain_state['http_requests']))
    st, _ = api(session, 'POST', '/api/instances/' + plain_id + '/stop')
    assert st == 200, st

    # ===== QA-PROXY-02: TCP refused (no listener) -> 502 =====
    ref_proxy, ref_tunnel = freeport(), freeport()
    ref_inst = create(session, {'name': 'qa-proxy02-refused', 'proxyPort': ref_proxy, 'tunnelPort': ref_tunnel, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': refuse_port, 'tunnelIpWhitelist': ['0.0.0.0/0', '::/0'], 'targetConnectTimeoutMs': 8000, 'targetResponseHeaderTimeoutMs': 3000})
    ref_id = ref_inst['id']
    start_inst(session, ref_id)
    ref_client = spawn_client(ref_tunnel, ref_inst['tunnelToken'], 'refused', client_exe)
    wait_clients(session, ref_id, 1)
    st, body, elapsed = proxy_get(ref_proxy, '/refused-probe', timeout=20)
    assert st == 502 and err_code(body) == 'BAD_GATEWAY', ('refused TCP target must be 502 BAD_GATEWAY', st, body[:300])
    assert elapsed < 6.0, ('TCP refusal must be handled before the large connect budget', elapsed)
    assert ref_client.poll() is None
    print('QA_PROXY_02_REFUSED_OK elapsed=%.2f status=502 code=BAD_GATEWAY' % elapsed)
    st, _ = api(session, 'POST', '/api/instances/' + ref_id + '/stop')
    assert st == 200, st

    # ===== QA-PROXY-02: TCP connect timeout to unroutable TEST-NET-1 blackhole -> still 504 GATEWAY_TIMEOUT =====
    bh_proxy, bh_tunnel = freeport(), freeport()
    bh_inst = create(session, {'name': 'qa-proxy02-blackhole', 'proxyPort': bh_proxy, 'tunnelPort': bh_tunnel, 'targetScheme': 'http', 'targetHost': '192.0.2.1', 'targetPort': 81, 'tunnelIpWhitelist': ['0.0.0.0/0', '::/0'], 'targetConnectTimeoutMs': 500, 'targetResponseHeaderTimeoutMs': 3000})
    bh_id = bh_inst['id']
    start_inst(session, bh_id)
    bh_client = spawn_client(bh_tunnel, bh_inst['tunnelToken'], 'blackhole', client_exe)
    wait_clients(session, bh_id, 1)
    st, body, elapsed = proxy_get(bh_proxy, '/blackhole-probe', timeout=10)
    assert st == 504 and err_code(body) == 'GATEWAY_TIMEOUT', ('TCP connect timeout to blackhole must stay 504 GATEWAY_TIMEOUT', st, body[:300])
    assert 0.3 <= elapsed <= 3.0, ('TCP connect timeout should fire near the configured 500ms', elapsed)
    assert bh_client.poll() is None
    print('QA_PROXY_02_TCP_CONNECT_TIMEOUT_504_OK elapsed=%.2f status=504 code=GATEWAY_TIMEOUT' % elapsed)
    st, _ = api(session, 'POST', '/api/instances/' + bh_id + '/stop')
    assert st == 200, st

    # ===== QA-PROXY-01: main instance with HTTPS self-signed target, two existing clients =====
    proxy_port, tunnel_port = freeport(), freeport()
    main = create(session, {'name': 'qa-hot-fields', 'proxyPort': proxy_port, 'tunnelPort': tunnel_port, 'targetScheme': 'https', 'targetHost': '127.0.0.1', 'targetPort': https_port, 'ipWhitelist': ['0.0.0.0/0', '::/0'], 'tunnelIpWhitelist': ['0.0.0.0/0', '::/0'], 'compressionLevel': 12, 'maxRequestBodyBytes': 1024, 'maxConcurrentRequests': 1024, 'heartbeatIntervalSeconds': 30, 'targetConnectTimeoutMs': 1000, 'targetResponseHeaderTimeoutMs': 5000, 'targetTlsInsecure': False})
    iid = main['id']
    token = main['tunnelToken']
    target_ref = 'instance:' + iid
    start_inst(session, iid)
    view = get_inst(session, iid)
    since0 = view['status']['since']
    assert view['status']['state'] == 'running' and view['desiredState'] == 'running' and view['tunnelToken'] == token
    p1 = spawn_client(tunnel_port, token, 'hot-a', client_exe)
    p2 = spawn_client(tunnel_port, token, 'hot-b', client_exe)
    procs = [p1, p2]
    wait_clients(session, iid, 2)

    # Strict self-signed target is rejected today (same clients remain connected; request failure != reconnect).
    st, body, elapsed = proxy_get(proxy_port, '/ok')
    assert st == 502 and err_code(body) == 'BAD_GATEWAY', ('self-signed target must be 502 before insecure patch', st, body[:300])
    assert get_inst(session, iid)['status']['connectedClients'] == 2
    print('QA_PROXY_01_STRICT_SELF_SIGNED_502_OK elapsed=%.2f' % elapsed)


    def closed_log_count():
        st, j = api(session, 'GET', '/api/logs?limit=500&q=closed%20all%20tunnel%20clients')
        assert st == 200, (st, j)
        return sum(1 for x in j['items'] if x.get('module') == 'proxy' and 'closed all tunnel clients' in x.get('message', ''))


    closed_logs = closed_log_count()
    closed_logs_base = closed_logs


    def trigger_patch(patch_body, label, expect_fields):
        global closed_logs
        before_audit = max_audit_id(audit_items(session))
        t0 = time.time()
        st, patched = api(session, 'PATCH', '/api/instances/' + iid, patch_body)
        assert st == 200, ('trigger PATCH failed', label, st, patched)
        assert patched['tunnelToken'] == token and patched['status']['state'] == 'running' and patched['status']['since'] == since0 and patched['desiredState'] == 'running', (label, patched['status'])
        immediate = get_inst(session, iid)['status']['connectedClients']
        assert immediate == 0, ('connectedClients must drop immediately after PATCH close_all_clients', label, immediate)
        wait_clients(session, iid, 2, timeout=4.0)
        elapsed = time.time() - t0
        assert elapsed <= 2.2, ('reconnect exceeded 2.2s tolerance', label, elapsed)
        assert_clients_alive(procs, label)
        cur = get_inst(session, iid)
        assert cur['status']['connectedClients'] == 2 and cur['status']['state'] == 'running' and cur['status']['since'] == since0 and cur['desiredState'] == 'running' and cur['tunnelToken'] == token, (label, cur['status'])
        new_audit = [e for e in audit_items(session) if e['id'] > before_audit and e.get('target') == target_ref]
        assert len(new_audit) == 1 and new_audit[0]['action'] == 'instance.update' and new_audit[0]['result'] == 'success', (label, new_audit)
        changed = new_audit[0]['detail'].get('changedFields')
        assert set(changed or []) == set(expect_fields), ('audit changedFields mismatch', label, changed, expect_fields)
        count = closed_log_count()
        assert count == closed_logs + 1, ('expected exactly one close_all_clients log per trigger', label, closed_logs, count)
        closed_logs = count
        return elapsed


    def expect_no_reconnect(patch_body, label, expect_fields):
        before_audit = max_audit_id(audit_items(session))
        st, patched = api(session, 'PATCH', '/api/instances/' + iid, patch_body)
        assert st == 200, ('non-trigger PATCH failed', label, st, patched)
        assert patched['status']['state'] == 'running' and patched['status']['since'] == since0 and patched['status']['connectedClients'] == 2 and patched['tunnelToken'] == token and patched['desiredState'] == 'running', (label, patched['status'])
        for _ in range(4):
            cur = get_inst(session, iid)['status']['connectedClients']
            assert cur == 2, ('connectedClients dropped for non-reconnect field', label, cur)
            time.sleep(0.05)
        assert closed_log_count() == closed_logs, ('unexpected close_all_clients log', label)
        new_audit = [e for e in audit_items(session) if e['id'] > before_audit and e.get('target') == target_ref]
        if expect_fields:
            assert len(new_audit) == 1 and new_audit[0]['action'] == 'instance.update' and new_audit[0]['detail'].get('changedFields') == expect_fields, (label, new_audit)
        else:
            assert not new_audit, ('no-op PATCH must not emit audit', label, new_audit)
        assert_clients_alive(procs, label)


    # Trigger 1: targetTlsInsecure=false -> true: old clients are closed, reconnect with new AUTH_OK, same process 200.
    elapsed = trigger_patch({'targetTlsInsecure': True}, 'targetTlsInsecure', ['targetTlsInsecure'])
    st, body, req_elapsed = proxy_get(proxy_port, '/ok')
    assert st == 200 and body == b'SELF-SIGNED-OK-0123456789', ('same existing client must get 200 after insecure hot patch', st, body[:300])
    print('QA_PROXY_01_TLS_INSECURE_OK reconnect_s=%.2f same_client_200=true clients=2 since_unchanged=true' % elapsed)

    # Negative cases: connection-scoped / server-side-read fields must not force reconnect.
    for body in [{'compressionLevel': 15}, {'heartbeatIntervalSeconds': 20}, {'ipWhitelist': ['127.0.0.1']}, {'tunnelIpWhitelist': ['127.0.0.1']}, {'maxConcurrentRequests': 512}, {'name': 'qa-hot-fields-renamed'}]:
        expect_no_reconnect(body, ','.join(body.keys()), list(body.keys()))
    print('QA_PROXY_01_NEGATIVES_OK compressionLevel heartbeatIntervalSeconds ipWhitelist maxConcurrentRequests name')

    # No-op PATCH: already true, no disconnect, no audit, no close log.
    expect_no_reconnect({'targetTlsInsecure': True}, 'no-op-targetTlsInsecure', [])
    print('QA_PROXY_01_NOOP_OK unchanged_value_no_disconnect_no_audit')
    st, body, _ = proxy_get(proxy_port, '/ok')
    assert st == 200 and body == b'SELF-SIGNED-OK-0123456789'

    # Trigger 2: targetResponseHeaderTimeoutMs 5000 -> 300: same clients must now get 504 in ~0.3s (old snapshot would take 5s).
    elapsed = trigger_patch({'targetResponseHeaderTimeoutMs': 300}, 'targetResponseHeaderTimeoutMs', ['targetResponseHeaderTimeoutMs'])
    st, body, req_elapsed = proxy_get(proxy_port, '/hang-headers?maxWaitMs=10000', timeout=15)
    assert st == 504 and err_code(body) == 'GATEWAY_TIMEOUT', ('hang-headers must be 504 GATEWAY_TIMEOUT', st, body[:300])
    assert 0.2 <= req_elapsed <= 2.0, ('response header timeout must use new 300ms value (old snapshot=5000ms)', req_elapsed)
    print('QA_PROXY_01_HEADER_TIMEOUT_OK reconnect_s=%.2f request_s=%.2f status=504 code=GATEWAY_TIMEOUT' % (elapsed, req_elapsed))

    # Trigger 3: maxRequestBodyBytes 1024 -> 4096: existing client can now POST 3000B (old codec/session limit 1024 would 502).
    elapsed = trigger_patch({'maxRequestBodyBytes': 4096}, 'maxRequestBodyBytes-up', ['maxRequestBodyBytes'])
    st, body, req_elapsed = proxy_post(proxy_port, '/echo', b'x' * 3000)
    assert st == 200 and json.loads(body)['len'] == 3000, ('3000B body must succeed after maxRequestBodyBytes 1024->4096 hot patch', st, body[:300])
    print('QA_PROXY_01_MAX_BODY_UP_OK reconnect_s=%.2f status=200 body_len=3000' % elapsed)

    # Trigger 4: maxRequestBodyBytes 4096 -> 1024: 1025B body now 413 PAYLOAD_TOO_LARGE.
    elapsed = trigger_patch({'maxRequestBodyBytes': 1024}, 'maxRequestBodyBytes-down', ['maxRequestBodyBytes'])
    st, body, req_elapsed = proxy_post(proxy_port, '/echo', b'y' * 1025)
    assert st == 413 and err_code(body) == 'PAYLOAD_TOO_LARGE', ('1025B body must be 413 after maxRequestBodyBytes 4096->1024 hot patch', st, body[:300])
    print('QA_PROXY_01_MAX_BODY_DOWN_OK reconnect_s=%.2f status=413 code=PAYLOAD_TOO_LARGE' % elapsed)

    # Trigger 5: targetConnectTimeoutMs 1000 -> 1500 mixed with connection-scoped compressionLevel: reconnect (both clients),
    # audit changedFields contains both, instance still serving, no restart/token rotation.
    elapsed = trigger_patch({'targetConnectTimeoutMs': 1500, 'compressionLevel': 16}, 'targetConnectTimeoutMs-mixed', ['compressionLevel', 'targetConnectTimeoutMs'])
    st, body, _ = proxy_get(proxy_port, '/ok')
    assert st == 200 and body == b'SELF-SIGNED-OK-0123456789'
    print('QA_PROXY_01_CONNECT_TIMEOUT_RECONNECT_OK reconnect_s=%.2f mixed_with_compressionLevel=true same_client_200=true' % elapsed)

    # Final invariants: no restart, token unchanged, both clients alive/recovered, no rotate audit, 5 close logs total.
    final = get_inst(session, iid)
    assert final['status']['state'] == 'running' and final['status']['since'] == since0 and final['desiredState'] == 'running' and final['tunnelToken'] == token and final['status']['connectedClients'] == 2, final['status']
    assert_clients_alive(procs, 'final')
    rotates = [e for e in audit_items(session) if e.get('target') == target_ref and e['action'] == 'instance.token.rotate']
    assert not rotates, ('hot request-scoped PATCH must not emit token.rotate audit', rotates)
    updates = [e for e in audit_items(session) if e.get('target') == target_ref and e['action'] == 'instance.update']
    assert len(updates) == 10, ('expected 5 trigger + 5 negative instance.update audits, no-op none', len(updates))
    assert closed_log_count() == closed_logs + 0, 'no extra close_all_clients log after final checks'
    assert closed_logs == closed_logs_base + 5, ('expected exactly 5 new close_all_clients logs from the 5 triggers', closed_logs_base, closed_logs)
    print('QA_PROXY_HOT_REALTIME_OK tlsInsecure+headerTimeout+maxBodyUp+maxBodyDown+connectTimeout=5 triggers reconnect <=2.2s; negatives=5+noop no reconnect; audits=10 updates/0 rotates; clients=2 same_pids=true since_unchanged=true')
finally:
    for p, f in clients:
        try:
            if p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=5)
                except Exception:
                    p.kill()
        except Exception:
            pass
        try:
            f.close()
        except Exception:
            pass
    stop_flag.set()
    try:
        plain_listener.close()
    except Exception:
        pass
    try:
        refuse_sock.close()
    except Exception:
        pass
    try:
        https_srv.shutdown()
        https_srv.server_close()
    except Exception:
        pass
"##;

#[test]
fn real_debug_proxy_hot_fields_reconnect_and_tls_phase_mapping() {
    let dir = temp_dir("hot");
    let script = dir.join("qa_proxy_hot.py");
    std::fs::write(&script, PY).expect("write helper");
    let static_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..\\..\\web\\out");
    assert!(
        static_dir.join("index.html").is_file(),
        "real web/out required for E2E"
    );
    let admin_port = free_port();
    let child = spawn_server(&dir, admin_port, &static_dir);
    let status = Command::new("python")
        .arg(&script)
        .arg("run")
        .arg(admin_port.to_string())
        .arg(&dir)
        .arg(&static_dir)
        .status()
        .expect("run python proxy hot reconnect helper");
    drop(child);
    assert!(
        status.success(),
        "real debug proxy hot reconnect / TLS phase E2E failed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
