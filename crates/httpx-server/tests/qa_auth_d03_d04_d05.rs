//! QA-AUTH 真机缺陷 D03/D04/D05 的真实 debug 全链路回归：真实 httpx-server（HTTPS 管理 API）。
//!
//! - D03：占用双栈 `[::]:port` 后 `POST /api/instances/{id}/start` → 409 PORT_IN_USE；`/api/audit`
//!   与 `data_dir/audit/audit.jsonl` 中 `instance.start` failure 审计 detail 含 `errorCode=PORT_IN_USE`、
//!   `field=tunnelPort` 与安全可读 `reason`（无堆栈/源码路径/口令）；释放后 start 成功、审计 detail
//!   保持原样 `{name}`；stop 成功审计保持 `{name}`。
//! - D04：`GET /api/logs` 与 `GET /api/audit` 的 `from`/`to` 为闭区间：用响应中的 `ts` 原文回填
//!   `[ts, ts]` 必含该条；`ts±1ms` 相邻窗口不误含、不遗漏（单边/双边/亚毫秒）；倒序/limit/cursor/
//!   越界空结果保持。
//! - D05：`PATCH /api/config metricsIntervalSeconds` 1→3 与 3→1 后 `/api/metrics/snapshot` 的
//!   `intervalSeconds` 在 ≤2s 内报告新值（实测即时）；后续 `ts` 步长按新周期推进（3s→约 3s 后
//!   才出现下一 tick；1s→约 1s）；`metricsEnabled` false/true ≤2s 切换且累计 counters 不重置。
//!
//! 仅 debug 目标；不触碰 target/release。

use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

fn free_port() -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("ephemeral port");
    listener.local_addr().expect("addr").port()
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "httpx-qa-auth-d03d04d05-{label}-{}",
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

const PY: &str = r##"import http.client, json, os, socket, ssl, sys, time, urllib.parse
from datetime import datetime, timedelta, timezone

mode, port, data_dir, static_dir = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
ctx = ssl._create_unverified_context()


def freeport():
    s = socket.socket()
    s.bind(('127.0.0.1', 0))
    p = s.getsockname()[1]
    s.close()
    return p


def call(method, path, body=None, headers=None, timeout=25):
    c = http.client.HTTPSConnection('127.0.0.1', port, context=ctx, timeout=timeout)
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
        try:
            st, _, _ = call('GET', '/api/health')
            if st == 200:
                return
        except Exception:
            pass
        time.sleep(0.25)
    raise AssertionError('health timeout')


def login():
    st, hs, data = call('POST', '/api/auth/login', {'username': 'admin', 'password': 'Liang12123'})
    assert st == 200, (st, data[:300])
    j = json.loads(data)
    return (hs['set-cookie'].split(';')[0], j['csrfToken'])


def api(session, method, path, body=None, timeout=25):
    h = {'Cookie': session[0]}
    if method not in ('GET', 'HEAD'):
        h['X-CSRF-Token'] = session[1]
    st, _, data = call(method, path, body, h, timeout)
    return st, (json.loads(data) if data else None)


def parse_ts(text):
    return datetime.fromisoformat(text.replace('Z', '+00:00'))


def fmt_ts(dt):
    dt = dt.astimezone(timezone.utc)
    return dt.strftime('%Y-%m-%dT%H:%M:%S.') + '%03dZ' % (dt.microsecond // 1000)


def shift_ms(text, ms):
    return fmt_ts(parse_ts(text) + timedelta(milliseconds=ms))


def q(text):
    return urllib.parse.quote(text, safe='')


wait_health()
session = login()

# ================= D03: failed start audit has safe readable reason (API + audit.jsonl) =================
occ = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
occ.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
occ.bind(('::', 0))
occ.listen(5)
occ_port = occ.getsockname()[1]
proxy_port, target_port = freeport(), freeport()
st, inst = api(session, 'POST', '/api/instances', {'name': 'qa-d03-fail-start', 'proxyPort': proxy_port, 'tunnelPort': occ_port, 'targetScheme': 'http', 'targetHost': '127.0.0.1', 'targetPort': target_port})
assert st == 201, (st, inst)
iid = inst['id']
target_ref = 'instance:' + iid
try:
    st, failed = api(session, 'POST', '/api/instances/' + iid + '/start')
    assert st == 409 and failed['error']['code'] == 'PORT_IN_USE', (st, failed)
    st, audit = api(session, 'GET', '/api/audit?action=instance.start&limit=500')
    assert st == 200, (st, audit)
    evs = [e for e in audit['items'] if e.get('target') == target_ref]
    assert len(evs) == 1, evs
    ev = evs[0]
    assert ev['result'] == 'failure' and ev['actor'] == 'admin' and ev['sourceIp'] in ('127.0.0.1', '::1'), ev
    detail = ev['detail']
    assert detail.get('errorCode') == 'PORT_IN_USE' and detail.get('field') == 'tunnelPort' and detail.get('name') == 'qa-d03-fail-start', detail
    reason = detail.get('reason') or detail.get('message') or detail.get('error')
    assert isinstance(reason, str) and reason, ('failure audit detail must include a readable reason', detail)
    serialized = json.dumps(ev, ensure_ascii=False)
    for forbidden in ('panicked at', '.rs:', 'Traceback', 'RUST_BACKTRACE', 'PRIVATE KEY', 'Liang12123'):
        assert forbidden not in serialized, (forbidden, serialized[:400])
    audit_file = os.path.join(data_dir, 'audit', 'audit.jsonl')
    rows = [json.loads(line) for line in open(audit_file, encoding='utf-8').read().splitlines() if line.strip()]
    file_ev = [r for r in rows if r.get('id') == ev['id']]
    assert len(file_ev) == 1, ('audit.jsonl missing failure event', ev['id'])
    fdetail = file_ev[0]['detail']
    assert file_ev[0]['result'] == 'failure' and fdetail.get('errorCode') == 'PORT_IN_USE' and fdetail.get('field') == 'tunnelPort' and fdetail.get('reason') == detail.get('reason'), file_ev[0]
    print('D03_FAILURE_AUDIT_REASON_OK id=%d errorCode=PORT_IN_USE field=tunnelPort reason_length=%d api_and_audit_jsonl=true' % (ev['id'], len(reason)))
finally:
    occ.close()

# release the port: retry start succeeds; success audit detail stays exactly {"name": ...}.
st, started = api(session, 'POST', '/api/instances/' + iid + '/start')
assert st == 200, (st, started)
st, audit2 = api(session, 'GET', '/api/audit?action=instance.start&limit=500')
evs2 = [e for e in audit2['items'] if e.get('target') == target_ref]
assert len(evs2) == 2, evs2
assert evs2[0]['result'] == 'success' and evs2[0]['detail'] == {'name': 'qa-d03-fail-start'}, evs2[0]
failure_evs = [e for e in evs2 if e['result'] == 'failure']
assert len(failure_evs) == 1 and isinstance(failure_evs[0]['detail'].get('reason'), str) and failure_evs[0]['detail']['reason'], failure_evs
st, _ = api(session, 'POST', '/api/instances/' + iid + '/stop')
assert st == 200, st
st, audit3 = api(session, 'GET', '/api/audit?action=instance.stop&limit=500')
stop_evs = [e for e in audit3['items'] if e.get('target') == target_ref]
assert len(stop_evs) == 1 and stop_evs[0]['result'] == 'success' and stop_evs[0]['detail'] == {'name': 'qa-d03-fail-start'}, stop_evs
print('D03_SUCCESS_AUDIT_UNCHANGED_OK start_success_detail={name} stop_success_detail={name}')
st, _ = api(session, 'DELETE', '/api/instances/' + iid)
assert st == 204, st

# ================= D04: closed from/to intervals for /api/logs and /api/audit =================
def same_log(a, b):
    if 'seq' in a and 'seq' in b:
        return a['seq'] == b['seq']
    return a['ts'] == b['ts'] and a.get('message') == b.get('message') and a.get('module') == b.get('module')


def log_window(frm=None, to=None, limit=500):
    url = '/api/logs?limit=%d' % limit
    if frm is not None:
        url += '&from=' + q(frm)
    if to is not None:
        url += '&to=' + q(to)
    st, j = api(session, 'GET', url)
    assert st == 200, (st, j)
    return j['items']


st, logs = api(session, 'GET', '/api/logs?limit=500')
assert st == 200 and logs['items'], (st, logs if st != 200 else len(logs.get('items', [])))
chosen_log = logs['items'][0]
T = chosen_log['ts']
exact = log_window(T, T)
assert any(same_log(x, chosen_log) for x in exact), ('[ts, ts] must include the boundary log entry', T)
assert all(x['ts'] == T for x in exact), [x['ts'] for x in exact]
tm, tp = shift_ms(T, -1), shift_ms(T, 1)
for frm, to, lo, hi in ((tm, T, tm, T), (T, tp, T, tp), (tm, tp, tm, tp)):
    page = log_window(frm, to)
    assert any(same_log(x, chosen_log) for x in page), ('bounded window must include boundary log', frm, to)
    assert all(lo <= x['ts'] <= hi for x in page), ('log outside closed window', frm, to)
after = log_window(tp, tp)
assert not any(same_log(x, chosen_log) for x in after), 'ts+1ms window must not include the ts entry'
assert all(x['ts'] == tp for x in after)
before = log_window(tm, tm)
assert not any(same_log(x, chosen_log) for x in before), 'ts-1ms window must not include the ts entry'
assert all(x['ts'] == tm for x in before)
from_only = log_window(frm=T)
assert any(same_log(x, chosen_log) for x in from_only) and all(x['ts'] >= T for x in from_only)
to_only = log_window(to=T)
assert any(same_log(x, chosen_log) for x in to_only) and all(x['ts'] <= T for x in to_only)
inside = shift_ms(T, -500)
assert all(x['ts'] <= inside for x in log_window(to=inside)) and not any(same_log(x, chosen_log) for x in log_window(to=inside)), 'sub-ms semantics: to=ts-500ms must exclude ts entry'
assert log_window(frm=shift_ms(T, 3600000)) == [], 'future from must be empty'
assert log_window(to=shift_ms(T, -3600000)) == [], 'past to must be empty'
wide_lo, wide_hi = shift_ms(T, -3600000), shift_ms(T, 3600000)
wide = log_window(wide_lo, wide_hi)
log_key = lambda x: x.get('seq', (x['ts'], x.get('module'), x.get('message')))
assert [log_key(x) for x in wide] == [log_key(x) for x in logs['items']], 'wide closed window must return all logs in descending order'
limited = log_window(wide_lo, wide_hi, limit=2)
assert len(limited) == 2 and [log_key(x) for x in limited] == [log_key(x) for x in logs['items'][:2]], limited
print('D04_LOGS_CLOSED_INTERVAL_OK ts=%s exact_included=true ts_minus_1ms_excluded=true ts_plus_1ms_excluded=true single_sided_and_limit_ok=true' % T)

st, aud_all = api(session, 'GET', '/api/audit?limit=500')
assert st == 200 and aud_all['items'], st
all_ids = [e['id'] for e in aud_all['items']]
chosen_aud = aud_all['items'][0]
cid = chosen_aud['id']
T2 = chosen_aud['ts']


def audit_raw(frm=None, to=None, limit=500):
    url = '/api/audit?limit=%d' % limit
    if frm is not None:
        url += '&from=' + q(frm)
    if to is not None:
        url += '&to=' + q(to)
    st, j = api(session, 'GET', url)
    assert st == 200, (st, j)
    return j


page = audit_raw(T2, T2)
assert cid in [e['id'] for e in page['items']], ('[ts, ts] must include the boundary audit event', cid, T2)
assert all(e['ts'] == T2 for e in page['items'])
tm2, tp2 = shift_ms(T2, -1), shift_ms(T2, 1)
for frm, to, lo, hi in ((tm2, T2, tm2, T2), (T2, tp2, T2, tp2), (tm2, tp2, tm2, tp2)):
    p = audit_raw(frm, to)
    assert cid in [e['id'] for e in p['items']], ('bounded audit window must include boundary event', frm, to)
    assert all(lo <= e['ts'] <= hi for e in p['items']), ('audit outside closed window', frm, to)
p_after = audit_raw(tp2, tp2)
assert cid not in [e['id'] for e in p_after['items']] and all(e['ts'] == tp2 for e in p_after['items'])
p_before = audit_raw(tm2, tm2)
assert cid not in [e['id'] for e in p_before['items']] and all(e['ts'] == tm2 for e in p_before['items'])
p_from = audit_raw(frm=T2)
assert cid in [e['id'] for e in p_from['items']] and all(e['ts'] >= T2 for e in p_from['items'])
p_to = audit_raw(to=T2)
assert cid in [e['id'] for e in p_to['items']] and all(e['ts'] <= T2 for e in p_to['items'])
assert audit_raw(frm=shift_ms(T2, 3600000))['items'] == [], 'future from audit must be empty'
assert audit_raw(to=shift_ms(T2, -3600000))['items'] == [], 'past to audit must be empty'
# descending order + limit/cursor preserved inside a closed window.
bounded = audit_raw(shift_ms(T2, -3600000), shift_ms(T2, 3600000), limit=2)
assert len(bounded['items']) == 2 and [e['id'] for e in bounded['items']] == all_ids[:2], [e['id'] for e in bounded['items']]
assert bounded.get('nextCursor'), 'bounded first page must carry nextCursor'
bounded2 = api(session, 'GET', '/api/audit?limit=2&from=' + q(shift_ms(T2, -3600000)) + '&to=' + q(shift_ms(T2, 3600000)) + '&cursor=' + q(bounded['nextCursor']))[1]
assert [e['id'] for e in bounded2['items']] == all_ids[2:4], [e['id'] for e in bounded2['items']]
print('D04_AUDIT_CLOSED_INTERVAL_OK id=%d ts=%s exact_included=true neighbours_excluded=true single_sided_ok=true limit_cursor_desc_ok=true' % (cid, T2))

# invalid from/to still 422 on both APIs (existing semantics preserved).
for path in ('/api/logs?from=not-a-time&limit=10', '/api/audit?to=not-a-time&limit=10'):
    st, j = api(session, 'GET', path)
    assert st == 422, (path, st, j)

# ================= D05: metricsIntervalSeconds hot change <=2s (snapshot intervalSeconds + tick cadence) =================
def snap():
    st, j = api(session, 'GET', '/api/metrics/snapshot')
    assert st == 200, (st, j)
    return j


def patch_cfg(body):
    st, j = api(session, 'PATCH', '/api/config', body)
    assert st == 200, (st, j)
    return st, j


def wait_snapshot(pred, timeout, what):
    started = time.time()
    last = None
    while time.time() - started < timeout:
        last = snap()
        if pred(last):
            return time.time() - started
        time.sleep(0.04)
    raise AssertionError(('snapshot condition timeout', what, {k: (last or {}).get(k) for k in ('enabled', 'ts', 'intervalSeconds')}))


st, cfg = patch_cfg({'metricsIntervalSeconds': 1})
assert cfg['values']['metricsIntervalSeconds'] == 1 and cfg['effective']['metricsIntervalSeconds'] == 1, cfg
el = wait_snapshot(lambda s: s.get('enabled') is True and s.get('intervalSeconds') == 1, 2.0, '1s interval reported')
assert el <= 2.0, el
print('D05_INTERVAL_1_IMMEDIATE_OK reported_s=%.2f' % el)

ts_list = [snap()['ts']]
started = time.time()
while len(ts_list) < 3 and time.time() - started < 5.0:
    v = snap().get('ts')
    if v != ts_list[-1]:
        ts_list.append(v)
    time.sleep(0.04)
assert len(ts_list) >= 3, ts_list
steps = [b - a for a, b in zip(ts_list, ts_list[1:])]
assert all(1 <= s <= 2 for s in steps), steps
print('D05_INTERVAL_1_TICKS_OK steps=%s' % steps)

# 1 -> 3: snapshot intervalSeconds updates within <=2s (immediately on notify); next tick is ~3s later, not ~1s.
st, cfg = patch_cfg({'metricsIntervalSeconds': 3})
assert cfg['values']['metricsIntervalSeconds'] == 3 and cfg['effective']['metricsIntervalSeconds'] == 3, cfg
el = wait_snapshot(lambda s: s.get('intervalSeconds') == 3, 2.0, '1->3 intervalSeconds=3')
assert el <= 2.0, ('1->3 must report intervalSeconds=3 within <=2s', el)
ts_before = snap()['ts']
tick_elapsed = wait_snapshot(lambda s: s.get('ts') > ts_before, 4.6, '3s cadence next tick')
assert 2.4 <= tick_elapsed <= 4.6, ('next tick after 1->3 must follow new ~3s cadence', tick_elapsed)
after3 = snap()
assert after3['intervalSeconds'] == 3
print('D05_INTERVAL_1_TO_3_OK reported_s=%.2f next_tick_s=%.2f interval_after_tick=3' % (el, tick_elapsed))

# 3 -> 1: snapshot intervalSeconds updates within <=2s; next tick ~1s later.
st, cfg = patch_cfg({'metricsIntervalSeconds': 1})
assert cfg['values']['metricsIntervalSeconds'] == 1, cfg
el = wait_snapshot(lambda s: s.get('intervalSeconds') == 1, 2.0, '3->1 intervalSeconds=1')
assert el <= 2.0, ('3->1 must report intervalSeconds=1 within <=2s', el)
ts_before = snap()['ts']
tick_elapsed = wait_snapshot(lambda s: s.get('ts') > ts_before, 2.5, '1s cadence next tick')
assert 0.5 <= tick_elapsed <= 2.5, ('next tick after 3->1 must follow new ~1s cadence', tick_elapsed)
print('D05_INTERVAL_3_TO_1_OK reported_s=%.2f next_tick_s=%.2f' % (el, tick_elapsed))

# disable -> re-enable: <=2s form switch, counters not reset, interval kept.
before = snap()
before_requests = before['totals'].get('http.requests', 0)
st, _ = patch_cfg({'metricsEnabled': False})
disable_elapsed = wait_snapshot(lambda s: s.get('enabled') is False and set(s.keys()) == {'enabled', 'ts'}, 2.0, 'disable form')
assert disable_elapsed <= 2.0
time.sleep(1.2)
st, _ = patch_cfg({'metricsEnabled': True})
enable_elapsed = wait_snapshot(lambda s: s.get('enabled') is True and isinstance(s.get('totals'), dict) and s.get('intervalSeconds') == 1, 2.0, 're-enable full form')
assert enable_elapsed <= 2.0
after = snap()
assert after['totals'].get('http.requests', 0) == before_requests, ('counters must not reset on re-enable', before_requests, after['totals'].get('http.requests'))
print('D05_DISABLE_REENABLE_OK disable_s=%.2f reenable_s=%.2f counters_preserved=%d interval=1' % (disable_elapsed, enable_elapsed, before_requests))

print('QA_AUTH_D03_D04_D05_OK')
"##;

#[test]
fn real_debug_d03_failed_start_audit_reason_d04_closed_intervals_d05_metrics_interval_hot() {
    let dir = temp_dir("e2e");
    let script = dir.join("qa_auth_d03_d04_d05.py");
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
        .expect("run python D03/D04/D05 helper");
    drop(child);
    assert!(status.success(), "real debug D03/D04/D05 E2E failed");
    let _ = std::fs::remove_dir_all(&dir);
}
