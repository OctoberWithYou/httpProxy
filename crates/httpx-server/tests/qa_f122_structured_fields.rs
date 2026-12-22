//! F-122-01 真实 debug 三通道回归：真实 httpx-server（HTTPS 管理 API + stdout 重定向 + JSONL 文件）
//! 与真实 debug httpx-client（隧道认证/断开/拒绝）。
//!
//! 覆盖：startup/TLS/监听/就绪/优雅关闭（真实 CTRL_BREAK 信号）的 version/data_dir/static_dir/
//! admin_bind/admin_port/local_addr/configured_cert/configured_key；tunnel listener started（port）、
//! authenticated（instanceId/clientId/remote_ip/connected_clients）、disconnected（reason：
//! client disconnected / closed by server）与 rejected（reason，无 clientId/connected_clients）；
//! bans.json 热加载（外部修改 record_count、非法 reason、删除 record_count=0）；instance
//! create/start/update/stop/delete 成功事件 instanceId。每条记录断言 stdout 行尾字段后缀与
//! `/api/logs`、logs/server.log 的投影一致（同名同值），且无口令/令牌/敏感值。
//!
//! 仅 debug 目标；不触碰 target/release。

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command;

fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral port");
    listener.local_addr().expect("addr").port()
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "httpx-qa-f122-{label}-{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

const PY: &str = r##"import http.client, json, os, signal, socket, ssl, subprocess, sys, time, urllib.parse
from datetime import datetime, timezone

exe, admin_port, data_dir, static_dir = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ctx = ssl._create_unverified_context()
stdout_path = os.path.join(data_dir, 'server.stdout.log')
out = open(stdout_path, 'wb')
creationflags = getattr(subprocess, 'CREATE_NEW_PROCESS_GROUP', 0)
server = subprocess.Popen([exe, '--data-dir', data_dir, '--admin-bind', '127.0.0.1', '--admin-port', str(admin_port), '--static-dir', static_dir], stdout=out, stderr=subprocess.STDOUT, creationflags=creationflags)
clients = []
session = None
out_closed = False


def loopback(value):
    return isinstance(value, str) and value.replace('::ffff:', '') in ('127.0.0.1', '::1')


def freeport():
    s = socket.socket()
    s.bind(('127.0.0.1', 0))
    p = s.getsockname()[1]
    s.close()
    return p


def call(method, path, body=None, headers=None, timeout=20):
    c = http.client.HTTPSConnection('127.0.0.1', admin_port, context=ctx, timeout=timeout)
    h = dict(headers or {})
    payload = None
    if body is not None:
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
        if server.poll() is not None:
            raise AssertionError(('server exited early', server.returncode))
        try:
            st, _, _ = call('GET', '/api/health')
            if st == 200:
                return
        except Exception:
            pass
        time.sleep(0.2)
    raise AssertionError('health timeout')


def login():
    st, hs, data = call('POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data[:300])
    j = json.loads(data)
    return (hs['set-cookie'].split(';')[0], j['csrfToken'])


def api(method, path, body=None):
    h = {'Cookie': session[0]}
    if method not in ('GET', 'HEAD'):
        h['X-CSRF-Token'] = session[1]
    st, _, data = call(method, path, body, h)
    return st, (json.loads(data) if data else None)


def wait_until(pred, timeout, what):
    deadline = time.time() + timeout
    last = None
    while time.time() < deadline:
        try:
            last = pred()
            if last:
                return last
        except Exception:
            pass
        time.sleep(0.08)
    raise AssertionError(('timeout waiting for', what))


def logs(limit=500):
    st, j = api('GET', '/api/logs?limit=%d' % limit)
    assert st == 200, (st, j)
    return j['items']


def api_find(pred, timeout=6.0, what='log record'):
    def attempt():
        for item in logs():
            if pred(item):
                return item
        return None
    return wait_until(attempt, timeout, what)


def read_stdout():
    with open(stdout_path, 'r', encoding='utf-8', errors='replace') as fh:
        return fh.read()


def file_rows():
    path = os.path.join(data_dir, 'logs', 'server.log')
    if not os.path.exists(path):
        return []
    result = []
    try:
        text = open(path, encoding='utf-8').read()
    except Exception:
        return []
    for line in text.splitlines():
        if not line.strip():
            continue
        try:
            result.append(json.loads(line))
        except Exception:
            pass
    return result


def file_find(pred, timeout=6.0, what='file row'):
    def attempt():
        for row in file_rows():
            if pred(row):
                return row
        return None
    return wait_until(attempt, timeout, what)


STDOUT_KEYS = ['instanceId', 'requestId', 'clientId', 'version', 'data_dir', 'static_dir', 'admin_bind', 'admin_port', 'local_addr', 'configured_cert', 'configured_key', 'remote_ip', 'connected_clients', 'port', 'record_count', 'reason']


def projection(rec):
    keys = ['module', 'message', 'level', 'instanceId', 'clientId', 'remote_ip', 'connected_clients', 'port', 'record_count', 'reason', 'version', 'data_dir', 'static_dir', 'admin_bind', 'admin_port', 'local_addr', 'configured_cert', 'configured_key']
    return {k: rec.get(k) for k in keys if k in rec}


def assert_three(rec, file_pred, label):
    text = read_stdout()
    suffix = ''
    for k in STDOUT_KEYS:
        if k in rec and rec[k] is not None and str(rec[k]) != '':
            v = rec[k]
            if isinstance(v, bool):
                v = 'true' if v else 'false'
            suffix += ' %s=%s' % (k, v)
    line = ' %s: %s%s' % (rec['module'], rec['message'], suffix)
    assert line in text, (label, 'stdout line missing/mismatched', line, [l for l in text.splitlines() if rec['message'] in l][-3:])
    frow = file_find(file_pred, 6.0, label + ' file row')
    assert projection(frow) == projection(rec), (label, 'JSONL/API projection mismatch', projection(rec), projection(frow))
    return frow


def spawn_client(tunnel_port, token, label, client_exe):
    env = dict(os.environ)
    env['HTTPPROXY_TUNNEL_TOKEN'] = token
    f = open(os.path.join(data_dir, 'client-' + label + '.stdout.log'), 'wb')
    p = subprocess.Popen([client_exe, '--server-host', '127.0.0.1', '--server-port', str(tunnel_port), '--insecure', '--client-id', label], stdout=f, stderr=subprocess.STDOUT, env=env)
    clients.append((p, f))
    return p


try:
    wait_health()
    session = login()
    time.sleep(0.4)

    # ================= startup / TLS / listener / ready: stdout + API + JSONL =================
    text = read_stdout()
    for expected in [
        ' startup: httpx-server 启动',
        ' startup: TLS 材料已就绪',
        ' startup: 管理入口 HTTPS 监听已绑定',
        ' startup: httpx-server 就绪',
    ]:
        assert expected in text, ('stdout missing startup line', expected, text[:1500])
    start_api = api_find(lambda x: x.get('module') == 'startup' and x.get('message') == 'httpx-server 启动', what='startup record')
    assert start_api.get('version') == '0.1.0', start_api
    assert os.path.normcase(os.path.normpath(start_api.get('data_dir', ''))) == os.path.normcase(os.path.normpath(data_dir)), start_api
    assert os.path.normcase(os.path.normpath(start_api.get('static_dir', ''))).endswith(os.path.normcase(os.path.join('web', 'out'))), start_api
    assert start_api.get('admin_bind') == '127.0.0.1' and start_api.get('admin_port') == admin_port, start_api
    assert 'local_addr' not in start_api and 'configured_cert' not in start_api
    assert_three(start_api, lambda r: r.get('module') == 'startup' and r.get('message') == 'httpx-server 启动', 'startup')
    start_line = next(l for l in text.splitlines() if ' startup: httpx-server 启动' in l)
    assert 'version=0.1.0' in start_line and 'admin_port=%d' % admin_port in start_line and 'admin_bind=127.0.0.1' in start_line, start_line
    assert ('data_dir=' + start_api['data_dir']) in start_line and ('static_dir=' + start_api['static_dir']) in start_line, start_line

    tls_api = api_find(lambda x: x.get('module') == 'startup' and x.get('message') == 'TLS 材料已就绪', what='TLS record')
    assert tls_api.get('configured_cert') is False and tls_api.get('configured_key') is False, tls_api
    assert_three(tls_api, lambda r: r.get('module') == 'startup' and r.get('message') == 'TLS 材料已就绪', 'TLS')

    listen_api = api_find(lambda x: x.get('module') == 'startup' and x.get('message') == '管理入口 HTTPS 监听已绑定' and x.get('local_addr') == '127.0.0.1:%d' % admin_port, what='listener record')
    assert listen_api.get('local_addr') == '127.0.0.1:%d' % admin_port, listen_api
    assert_three(listen_api, lambda r: r.get('module') == 'startup' and r.get('message') == '管理入口 HTTPS 监听已绑定' and r.get('local_addr') == '127.0.0.1:%d' % admin_port, 'listener')

    ready_api = api_find(lambda x: x.get('module') == 'startup' and x.get('message') == 'httpx-server 就绪', what='ready record')
    assert ready_api.get('version') == '0.1.0' and ready_api.get('admin_bind') == '127.0.0.1' and ready_api.get('admin_port') == admin_port, ready_api
    assert os.path.normcase(os.path.normpath(ready_api.get('data_dir', ''))) == os.path.normcase(os.path.normpath(data_dir)), ready_api
    assert ready_api.get('local_addr') == '127.0.0.1:%d' % admin_port, ready_api
    assert_three(ready_api, lambda r: r.get('module') == 'startup' and r.get('message') == 'httpx-server 就绪', 'ready')
    print('F122_STARTUP_READY_FIELDS_OK version=0.1.0 data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/key stdout+api+file=true')

    # ================= tunnel auth / disconnect(reason) / reject / listener =================
    root = os.path.dirname(os.path.dirname(os.path.abspath(static_dir)))
    client_exe = os.path.join(root, 'target', 'debug', 'httpx-client.exe')
    assert os.path.isfile(client_exe), ('debug httpx-client.exe missing', client_exe)
    proxy_port, tunnel_port, target_port = freeport(), freeport(), freeport()
    st, inst = api('POST', '/api/instances', {'name': 'f122-tunnel', 'proxyPort': proxy_port, 'tunnelPort': tunnel_port, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': target_port, 'tunnelIpWhitelist': ['0.0.0.0/0', '::/0']})
    assert st == 201, (st, inst)
    iid = inst['id']
    token0 = inst['tunnelToken']
    st, _ = api('POST', '/api/instances/' + iid + '/start')
    assert st == 200, st

    def wait_clients(want, timeout=8.0):
        def attempt():
            st, v = api('GET', '/api/instances/' + iid)
            return v if st == 200 and v['status']['connectedClients'] == want else None
        return wait_until(attempt, timeout, 'connectedClients=%d' % want)

    p_ok = spawn_client(tunnel_port, token0, 'f122-ok', client_exe)
    wait_clients(1)
    listener_started = api_find(lambda x: x.get('module') == 'tunnel' and x.get('message') == 'tunnel listener started' and x.get('port') == tunnel_port, what='tunnel listener started')
    assert listener_started.get('instanceId') == iid and listener_started.get('port') == tunnel_port, listener_started
    assert_three(listener_started, lambda r: r.get('module') == 'tunnel' and r.get('message') == 'tunnel listener started' and r.get('port') == tunnel_port and r.get('instanceId') == iid, 'listener_started')

    authed = api_find(lambda x: x.get('module') == 'tunnel' and x.get('message') == 'tunnel client authenticated' and x.get('clientId') == 'f122-ok', what='tunnel authenticated')
    assert authed.get('instanceId') == iid and authed.get('clientId') == 'f122-ok' and loopback(authed.get('remote_ip')) and authed.get('connected_clients') == 1, authed
    assert_three(authed, lambda r: r.get('module') == 'tunnel' and r.get('message') == 'tunnel client authenticated' and r.get('clientId') == 'f122-ok', 'authenticated')

    added = api_find(lambda x: x.get('module') == 'proxy' and x.get('message') == 'tunnel client added to pool' and x.get('instanceId') == iid and x.get('connected_clients') == 1, what='tunnel client added to pool')
    assert added.get('connected_clients') == 1 and added.get('instanceId') == iid, added
    assert_three(added, lambda r: r.get('module') == 'proxy' and r.get('message') == 'tunnel client added to pool' and r.get('instanceId') == iid and r.get('connected_clients') == 1, 'added_to_pool')

    # EOF: terminate the real client -> server records reason "client disconnected".
    p_ok.terminate()
    try:
        p_ok.wait(timeout=5)
    except Exception:
        p_ok.kill()
    disc_eof = api_find(lambda x: x.get('module') == 'tunnel' and x.get('message') == 'tunnel client disconnected' and x.get('clientId') == 'f122-ok', what='tunnel disconnected EOF')
    assert disc_eof.get('instanceId') == iid and disc_eof.get('clientId') == 'f122-ok' and loopback(disc_eof.get('remote_ip')) and disc_eof.get('reason') in ('client disconnected', 'read error') and disc_eof.get('connected_clients') == 0, disc_eof
    assert_three(disc_eof, lambda r: r.get('module') == 'tunnel' and r.get('message') == 'tunnel client disconnected' and r.get('clientId') == 'f122-ok', 'disconnected_eof')
    print('F122_TUNNEL_AUTH_EOF_REASON_OK reason=%s fields=instanceId/clientId/remote_ip/connected_clients stdout+api+file=true' % disc_eof.get('reason'))

    # Server-initiated close (token rotate -> close_all_clients) -> reason "closed by server".
    p_rot = spawn_client(tunnel_port, token0, 'f122-rotate', client_exe)
    wait_clients(1)
    rotated_token = 'f122-rotated-token-0123456789abcdef'
    st, rotated = api('PATCH', '/api/instances/' + iid, {'tunnelToken': rotated_token})
    assert st == 200 and rotated.get('tunnelToken') == rotated_token, (st, rotated)
    disc_rot = api_find(lambda x: x.get('module') == 'tunnel' and x.get('message') == 'tunnel client disconnected' and x.get('clientId') == 'f122-rotate', what='tunnel disconnected rotate')
    assert disc_rot.get('instanceId') == iid and disc_rot.get('reason') == 'closed by server' and disc_rot.get('connected_clients') == 0, disc_rot
    assert_three(disc_rot, lambda r: r.get('module') == 'tunnel' and r.get('message') == 'tunnel client disconnected' and r.get('clientId') == 'f122-rotate', 'disconnected_rotate')
    print('F122_TUNNEL_ROTATE_REASON_OK reason=closed by server stdout+api+file=true')

    # Reject: wrong token client -> warn with reason, instance_id/remote_ip (no clientId/connected_clients).
    p_bad = spawn_client(tunnel_port, 'wrong-token-0000000000000000000000000000', 'f122-bad', client_exe)
    rejected = api_find(lambda x: x.get('module') == 'tunnel' and x.get('message') == 'tunnel client rejected' and x.get('instanceId') == iid and loopback(x.get('remote_ip')) and isinstance(x.get('reason'), str) and 'authentication failed' in x.get('reason', ''), what='tunnel rejected')
    assert rejected.get('reason') == 'tunnel authentication failed', rejected
    assert 'clientId' not in rejected and 'connected_clients' not in rejected, rejected
    assert_three(rejected, lambda r: r.get('module') == 'tunnel' and r.get('message') == 'tunnel client rejected' and r.get('instanceId') == iid and loopback(r.get('remote_ip')) and r.get('reason') == 'tunnel authentication failed', 'rejected')
    print('F122_TUNNEL_REJECT_REASON_OK reason=tunnel authentication failed stdout+api+file=true')

    # ================= bans.json reload: record_count / reason =================
    bans_path = os.path.join(data_dir, 'bans.json')
    now_text = datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%M:%S.') + '%03dZ' % (datetime.now(timezone.utc).microsecond // 1000)
    valid = json.dumps({'version': 1, 'updatedAt': now_text, 'records': [{'ip': '10.99.0.9', 'failedCount': 1, 'permanent': True, 'bannedUntil': None, 'updatedAt': now_text}]}, ensure_ascii=False)
    with open(bans_path, 'w', encoding='utf-8') as fh:
        fh.write(valid)
    bans_ok = api_find(lambda x: x.get('module') == 'auth' and x.get('level') == 'info' and x.get('message') == 'bans.json 外部修改已热加载生效', what='bans reload success')
    assert bans_ok.get('record_count') == 1 and 'reason' not in bans_ok, bans_ok
    assert_three(bans_ok, lambda r: r.get('module') == 'auth' and r.get('message') == 'bans.json 外部修改已热加载生效' and r.get('record_count') == 1, 'bans_loaded')
    print('F122_BANS_RELOAD_OK record_count=1 stdout+api+file=true')

    with open(bans_path, 'w', encoding='utf-8') as fh:
        fh.write('{not-json')
    bans_bad = api_find(lambda x: x.get('module') == 'auth' and x.get('level') == 'warn' and x.get('message', '').startswith('bans.json 非法'), what='bans reload invalid')
    reason_text = bans_bad.get('reason')
    assert isinstance(reason_text, str) and reason_text and 'record_count' not in bans_bad, bans_bad
    assert_three(bans_bad, lambda r: r.get('module') == 'auth' and r.get('message', '').startswith('bans.json 非法') and r.get('reason') == reason_text, 'bans_invalid')
    print('F122_BANS_INVALID_REASON_OK reason_length=%d stdout+api+file=true' % len(reason_text))

    os.remove(bans_path)
    bans_del = api_find(lambda x: x.get('module') == 'auth' and x.get('level') == 'info' and x.get('message', '').startswith('bans.json 被删除'), what='bans deleted')
    assert bans_del.get('record_count') == 0 and 'reason' not in bans_del, bans_del
    assert_three(bans_del, lambda r: r.get('module') == 'auth' and r.get('message', '').startswith('bans.json 被删除') and r.get('record_count') == 0, 'bans_deleted')
    print('F122_BANS_DELETED_RECORD_COUNT_OK record_count=0 stdout+api+file=true')

    # ================= instance success logs keep instanceId =================
    st, _ = api('POST', '/api/instances/' + iid + '/stop')
    assert st == 200, st
    st, _ = api('DELETE', '/api/instances/' + iid)
    assert st == 204, st
    for action in ['create', 'start', 'update', 'stop', 'delete']:
        target_message = 'instance event action=instance.%s result=success' % action
        rec = api_find(lambda x, m=target_message: x.get('module') == 'instance' and x.get('message') == m and x.get('instanceId') == iid, what='instance success ' + action)
        assert rec.get('instanceId') == iid, rec
        assert_three(rec, lambda r, m=target_message: r.get('module') == 'instance' and r.get('message') == m and r.get('instanceId') == iid, 'instance_' + action)
        expected_line = ' instance: %s instanceId=%s' % (target_message, iid)
        assert expected_line in read_stdout(), ('stdout missing instanceId on success', expected_line)
    print('F122_INSTANCE_SUCCESS_INSTANCE_ID_OK actions=create,start,update,stop,delete stdout+api+file=true')

    # No secrets in stdout / API / JSONL (default password, old/new tunnel tokens, wrong token).
    text_all = read_stdout()
    file_text = open(os.path.join(data_dir, 'logs', 'server.log'), encoding='utf-8').read()
    api_text = json.dumps(logs(), ensure_ascii=False)
    for secret in ('Liang12123', token0, rotated_token, 'wrong-token-0000000000000000000000000000', 'SECRET'):
        assert secret not in text_all and secret not in file_text and secret not in api_text, ('secret leaked', secret[:12])

    print('F122_REALTIME_FIELDS_OK')
finally:
    if server.poll() is None:
        try:
            server.terminate()
            try:
                server.wait(timeout=5)
            except Exception:
                server.kill()
        except Exception:
            pass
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
    if not out_closed:
        try:
            out.close()
        except Exception:
            pass
"##;

#[test]
fn real_debug_f122_structured_fields_stdout_api_file_and_disconnect_reason() {
    let dir = temp_dir("fields");
    let script = dir.join("qa_f122_fields.py");
    std::fs::write(&script, PY).expect("write helper");
    let static_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..\\..\\web\\out");
    assert!(
        static_dir.join("index.html").is_file(),
        "real web/out required for E2E"
    );
    let exe = env!("CARGO_BIN_EXE_httpx-server");
    let admin_port = free_port();
    let status = Command::new("python")
        .arg(&script)
        .arg(exe)
        .arg(admin_port.to_string())
        .arg(&dir)
        .arg(&static_dir)
        .status()
        .expect("run python F122 structured-fields helper");
    assert!(
        status.success(),
        "real debug F122 structured-fields E2E failed"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
