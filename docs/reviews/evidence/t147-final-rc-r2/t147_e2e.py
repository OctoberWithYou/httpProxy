#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""TSE t147 independent E2E against the FROZEN final-RC release binaries (real processes, real HTTPS, real client).

Evidence-only helper: reads target/release/httpx-{server,client}.exe into evidence/frozen-bin
(verifies SHA-256 == initial snapshot identity) and runs them. Writes only under
docs/reviews/evidence/t147-final-rc-r2/** (tmp data dirs, e2e-logs, results JSON, run log).

Run A (core-logs): static/RSC/security-header spot checks; D01 access logs (/ok 200 with query/Auth/Cookie
markers, whitelist /blocked 403); auth success/failure/triggered-ban/429-blocked/logout entries; debug entries
in debug level; F-122-01 startup/TLS/listener/ready (+shutdown) fields; instance success logs instanceId;
F-120-02 instance create/update/delete/start/stop failure logs (errorCode/field/reason) + start PORT_IN_USE;
tunnel listener/auth/added-pool/EOF-disconnect(reason)/rotate(reason closed by server)/rejected(reason);
bans.json reload record_count/reason/deleted; graceful CTRL_C_EVENT with 2 running instances + in-flight /slow.
Run B (audit-metrics): D03 failed start audit detail; D02 PATCH tunnelToken -> update(changed)+rotate(rotated:true),
explicit rotate -> rotate only, no plaintext token in audit API/JSONL/logs; D04 logs/audit from=to=ts closed
interval (+/-1ms, single-sided, limit/cursor); D05 metricsIntervalSeconds 1<->3 <=2s + tick cadence +
metricsEnabled disable/enable counters preserved.
Run C (proxy): QA-PROXY-02 https->silent plaintext ~1000ms 502 BAD_GATEWAY with 0 target HTTP; TCP refused 502;
blackhole short connect timeout 504 (or OS-immediate 502 recorded as condition); QA-PROXY-01 hot request-scoped
fields (targetTlsInsecure, targetResponseHeaderTimeoutMs, maxRequestBodyBytes up/down, targetConnectTimeoutMs)
force old clients to reconnect <=2.2s and take effect on the same client; connection-scoped fields do not
disconnect; whole-machine IPv4 127.0.0.1 + IPv6 ::1 forwarding 200, token rotate old clients disconnect <=2s,
old token rejected, new token works.
"""
from __future__ import annotations
import hashlib, http.client, http.server, json, os, pathlib, re, shutil, socket, socketserver, ssl, subprocess, sys, threading, time, traceback, urllib.parse, uuid
from datetime import datetime, timedelta, timezone

NEW = pathlib.Path(r"D:\proxy\new")
EV = NEW / "docs" / "reviews" / "evidence" / "t147-final-rc-r2"
BIN = EV / "frozen-bin"
TMP = EV / "tmp"
ELOG = EV / "e2e-logs"
WEB = NEW / "web" / "out"
HELPER = EV / "send_ctrl_c.py"
T111_HELPER = NEW / "docs" / "reviews" / "evidence" / "t111-wp11" / "send_ctrl_c.py"
EXPECTED_SERVER = "6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881"
EXPECTED_CLIENT = "bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32"
PASSWORD = "Liang12123"
CTX = ssl._create_unverified_context()
USED_PORTS: set[int] = set()
CHECKS: list[dict] = []
OBS: dict = {}
SERVERS: dict = {}
CLIENTS: list[dict] = []
SECRETS: list[str] = []
ADMIN_PORT: int = 0
RUNLOGS = None


class FailFast(Exception):
    pass


def log(msg: str):
    line = f"[{datetime.now().strftime('%H:%M:%S')}] {msg}"
    try:
        print(line, flush=True)
    except Exception:
        pass
    if RUNLOGS is not None:
        RUNLOGS.write(line + "\n"); RUNLOGS.flush()


def clean_json(o):
    try:
        s = json.dumps(o, ensure_ascii=False, default=str)
        return json.loads(s)
    except Exception:
        return repr(o)


def check(name: str, ok: bool, detail=None):
    d = clean_json(detail)
    CHECKS.append({"name": name, "ok": bool(ok), "detail": d})
    txt = ""
    if detail is not None:
        txt = " :: " + json.dumps(d, ensure_ascii=False)[:360]
    log(("PASS " if ok else "FAIL ") + name + txt)


def ensure(name: str, cond, detail=None):
    check(name, bool(cond), detail)
    if not cond:
        raise FailFast(name)


def sha_file(p: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def free_port() -> int:
    for _ in range(1000):
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            s.bind(("127.0.0.1", 0)); p = s.getsockname()[1]
        finally:
            s.close()
        if p not in USED_PORTS:
            USED_PORTS.add(p); return p
    raise RuntimeError("no free port")


def port_bindable(port: int, host: str = "127.0.0.1") -> bool:
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        s.bind((host, port)); return True
    except OSError:
        return False
    finally:
        s.close()


def hget(resp, name):
    for k, v in resp.get("headers", []):
        if k.lower() == name.lower():
            return v
    return None


def jbody(resp):
    try:
        return json.loads(resp["body"].decode("utf-8"))
    except Exception:
        return None


def err_code(resp):
    j = jbody(resp)
    if isinstance(j, dict):
        return (j.get("error") or {}).get("code")
    return None


def treq(port, method, path, body=None, headers=None, host="127.0.0.1", timeout=20.0, source=None):
    h = dict(headers or {})
    payload = None
    if body is not None:
        if isinstance(body, (bytes, bytearray)):
            payload = bytes(body)
        else:
            payload = json.dumps(body, ensure_ascii=False).encode("utf-8")
            h.setdefault("Content-Type", "application/json")
    kw = dict(context=CTX, timeout=timeout)
    if source:
        kw["source_address"] = (source, 0)
    conn = http.client.HTTPSConnection(host, port, **kw)
    try:
        conn.request(method, path, body=payload, headers=h)
        r = conn.getresponse(); data = r.read()
        return {"status": r.status, "headers": [(k, v) for k, v in r.getheaders()], "body": data}
    except Exception as exc:  # noqa: BLE001
        return {"status": None, "headers": [], "body": b"", "error": repr(exc)}
    finally:
        try:
            conn.close()
        except Exception:
            pass


def login(port, source=None):
    r = treq(port, "POST", "/api/auth/login", body={"username": "admin", "password": PASSWORD}, source=source)
    sc = hget(r, "set-cookie") or ""
    j = jbody(r) or {}
    return {"cookie": sc.split(";")[0] if sc else "", "csrf": j.get("csrfToken"), "resp": r, "source": source}


def api(session, method, path, body=None, timeout=25.0, source=None):
    h = {"Cookie": session["cookie"]}
    if method not in ("GET", "HEAD"):
        h["X-CSRF-Token"] = session["csrf"]
    return treq(ADMIN_PORT, method, path, body=body, headers=h, timeout=timeout, source=source if source is not None else session.get("source"))


def qv(s: str) -> str:
    return urllib.parse.quote(s, safe="")


def wait_until(pred, timeout=8.0, what="condition", interval=0.08):
    t0 = time.monotonic(); last = None
    while time.monotonic() - t0 < timeout:
        try:
            last = pred()
        except Exception as exc:  # noqa: BLE001
            last = None
        if last:
            return last
        time.sleep(interval)
    raise TimeoutError(f"timeout waiting for {what} (last={clean_json(last)!r})")


# ----------------------------------------------------------------------------- targets
class HttpTargetState:
    def __init__(self):
        self.lock = threading.Lock()
        self.requests = []


HTTP_T = HttpTargetState()
HTTP_T_SRV = None
HTTP_T_PORT = 0
HTTPS_T = HttpTargetState()
HTTPS_T_SRV = None
HTTPS_T_PORT = 0
PLAIN_STATE = {"accepts": 0, "bytes": 0, "http_requests": 0}
PLAIN_STOP = threading.Event()
PLAIN_LISTENER = None
REFUSE_SOCK = None


class TargetHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    state = None

    def log_message(self, *a):
        pass

    def _go(self, method):
        parsed = urllib.parse.urlsplit(self.path)
        n = int(self.headers.get("Content-Length") or 0)
        body_in = self.rfile.read(n) if n else b""
        with self.state.lock:
            self.state.requests.append({"method": method, "path": parsed.path, "query": parsed.query,
                                        "had_auth": "Authorization" in self.headers, "had_cookie": "Cookie" in self.headers})
        if parsed.path == "/slow":
            q = urllib.parse.parse_qs(parsed.query)
            time.sleep(float((q.get("ms") or ["1500"])[0]) / 1000.0)
        if parsed.path.startswith("/hang-headers"):
            time.sleep(3.0)
            try:
                body = b"LATE-HEADERS"
                self.send_response(200); self.send_header("Content-Type", "text/plain"); self.send_header("Content-Length", str(len(body))); self.end_headers()
                if method != "HEAD":
                    self.wfile.write(body)
            except Exception:
                pass
            return
        if parsed.path == "/echo":
            body = json.dumps({"len": len(body_in)}).encode(); ctype = "application/json"
        elif self.state is HTTPS_T:
            body = b"SELF-SIGNED-OK-0123456789"; ctype = "text/plain"
        else:
            body = f"T137-TARGET-OK:{method}:{parsed.path}".encode(); ctype = "text/plain"
        try:
            self.send_response(200); self.send_header("Content-Type", ctype); self.send_header("Content-Length", str(len(body))); self.end_headers()
            if method != "HEAD":
                self.wfile.write(body)
        except Exception:
            pass

    def do_GET(self):
        self._go("GET")

    def do_POST(self):
        self._go("POST")

    def do_HEAD(self):
        self._go("HEAD")


def _handler_for(state):
    return type("H", (TargetHandler,), {"state": state})


class QuietThreadingHTTPServer(http.server.ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True
    request_queue_size = 256

    def handle_error(self, request, client_address):
        pass


def start_http_target():
    global HTTP_T_SRV, HTTP_T_PORT
    srv = QuietThreadingHTTPServer(("127.0.0.1", 0), _handler_for(HTTP_T))
    srv.daemon_threads = True
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    HTTP_T_SRV = srv; HTTP_T_PORT = srv.server_address[1]
    USED_PORTS.add(HTTP_T_PORT)
    return srv, HTTP_T_PORT


def start_https_target(cert_path: pathlib.Path, key_path: pathlib.Path):
    global HTTPS_T_SRV, HTTPS_T_PORT
    srv = QuietThreadingHTTPServer(("127.0.0.1", 0), _handler_for(HTTPS_T))
    sslctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    sslctx.load_cert_chain(certfile=str(cert_path), keyfile=str(key_path))
    srv.socket = sslctx.wrap_socket(srv.socket, server_side=True)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    HTTPS_T_SRV = srv; HTTPS_T_PORT = srv.server_address[1]
    USED_PORTS.add(HTTPS_T_PORT)
    return srv, HTTPS_T_PORT


def start_silent_plaintext():
    """Accepts TCP, reads TLS ClientHello bytes, never replies, counts any HTTP-looking request."""
    global PLAIN_LISTENER
    PLAIN_STOP.clear()
    PLAIN_STATE.update({"accepts": 0, "bytes": 0, "http_requests": 0})
    lst = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    lst.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    lst.bind(("127.0.0.1", 0)); lst.listen(32)
    port = lst.getsockname()[1]; USED_PORTS.add(port)
    PLAIN_LISTENER = lst

    def hold(conn):
        conn.settimeout(20.0); data = b""
        try:
            while len(data) <= 262144:
                chunk = conn.recv(4096)
                if not chunk:
                    return
                data += chunk
                PLAIN_STATE["bytes"] = max(PLAIN_STATE["bytes"], len(data))
                if b"\r\n\r\n" in data:
                    PLAIN_STATE["http_requests"] += 1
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

    def loop():
        lst.settimeout(0.2)
        while not PLAIN_STOP.is_set():
            try:
                conn, _ = lst.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            PLAIN_STATE["accepts"] += 1
            threading.Thread(target=hold, args=(conn,), daemon=True).start()

    threading.Thread(target=loop, daemon=True).start()
    return port


def dual_stack_listener():
    while True:
        s = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
        s.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        s.bind(("::", 0)); s.listen(5)
        p = s.getsockname()[1]
        if p not in USED_PORTS:
            USED_PORTS.add(p); return s, p
        s.close()


# ----------------------------------------------------------------------------- server/client processes
def stdout_text(tag: str) -> str:
    return SERVERS[tag]["out_path"].read_text(encoding="utf-8", errors="replace")


def stderr_text(tag: str) -> str:
    return SERVERS[tag]["err_path"].read_text(encoding="utf-8", errors="replace")


def start_server(tag: str):
    global ADMIN_PORT
    data_dir = TMP / tag
    data_dir.mkdir(parents=True, exist_ok=True)
    admin = free_port(); ADMIN_PORT = admin
    out_path = ELOG / f"{tag}-server.out.log"; err_path = ELOG / f"{tag}-server.err.log"
    out = open(out_path, "wb"); err = open(err_path, "wb")
    args = [str(BIN / "httpx-server.exe"), "--data-dir", str(data_dir), "--admin-bind", "127.0.0.1",
            "--admin-port", str(admin), "--static-dir", str(WEB)]
    p = subprocess.Popen(args, cwd=str(NEW), stdout=out, stderr=err, stdin=subprocess.DEVNULL,
                         creationflags=subprocess.CREATE_NEW_CONSOLE)
    SERVERS[tag] = {"p": p, "out": out, "err": err, "data": data_dir, "admin": admin,
                    "out_path": out_path, "err_path": err_path}
    t0 = time.monotonic()
    while time.monotonic() - t0 < 25:
        if p.poll() is not None:
            raise RuntimeError(f"server {tag} exited early rc={p.returncode}: {stderr_text(tag)[:300]}")
        r = treq(admin, "GET", "/api/health", timeout=1.5)
        if r["status"] == 200:
            return round(time.monotonic() - t0, 3)
        time.sleep(0.1)
    raise RuntimeError(f"server {tag} health timeout")


def ctrl_c(tag: str):
    p = SERVERS[tag]["p"]
    h = subprocess.run([sys.executable, str(HELPER), str(p.pid)], capture_output=True, text=True, timeout=15)
    return {"rc": h.returncode, "stdout": h.stdout.strip(), "stderr": h.stderr.strip()}


def wait_exit(p, timeout=20.0):
    t0 = time.monotonic()
    try:
        rc = p.wait(timeout=timeout)
        return rc, round(time.monotonic() - t0, 3)
    except subprocess.TimeoutExpired:
        return None, round(time.monotonic() - t0, 3)


def close_server_handles(tag: str):
    srv = SERVERS.get(tag)
    if not srv:
        return
    for k in ("out", "err"):
        try:
            srv[k].close()
        except Exception:
            pass


def stop_server(tag: str, graceful=True, timeout=20.0):
    srv = SERVERS.get(tag)
    if not srv:
        return None
    p = srv["p"]
    if p.poll() is not None:
        close_server_handles(tag)
        return {"rc": p.poll(), "elapsed": 0.0, "signal": None, "already_exited": True}
    sig = None
    if graceful:
        t0 = time.monotonic(); sig = ctrl_c(tag); rc, _ = wait_exit(p, timeout); el = round(time.monotonic() - t0, 3)
        if rc is not None:
            close_server_handles(tag)
            return {"rc": rc, "elapsed": el, "signal": sig}
    try:
        p.kill()
    except Exception:
        pass
    try:
        p.wait(timeout=8)
    except Exception:
        pass
    close_server_handles(tag)
    return {"rc": p.poll(), "elapsed": None, "signal": sig, "killed": True}


def start_client(tag: str, tunnel_port: int, token: str, client_id: str, ca_path: pathlib.Path):
    env = {k: v for k, v in os.environ.items() if k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")}
    env["HTTPPROXY_TUNNEL_TOKEN"] = token
    out_path = ELOG / f"{tag}-client-{client_id}.log"
    f = open(out_path, "wb")
    args = [str(BIN / "httpx-client.exe"), "--server-host", "127.0.0.1", "--server-port", str(tunnel_port),
            "--tls-ca", str(ca_path), "--client-id", client_id, "--log-level", "info"]
    p = subprocess.Popen(args, cwd=str(NEW), stdout=f, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env)
    CLIENTS.append({"tag": tag, "cid": client_id, "p": p, "f": f})
    return p


def terminate_proc(p, timeout=5.0):
    if p is None:
        return None
    if p.poll() is None:
        try:
            p.terminate()
        except Exception:
            pass
        try:
            p.wait(timeout=timeout)
        except Exception:
            try:
                p.kill()
            except Exception:
                pass
    return p.poll()


def kill_tag_clients(tag: str):
    for c in CLIENTS:
        if c["tag"] == tag:
            terminate_proc(c["p"])
            try:
                c["f"].close()
            except Exception:
                pass


def wait_client_exit(p, timeout=4.0):
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        rc = p.poll()
        if rc is not None:
            return rc, round(time.monotonic() - t0, 3)
        time.sleep(0.02)
    return None, round(time.monotonic() - t0, 3)


def find_ca(tag: str) -> pathlib.Path:
    tls = TMP / tag / "tls"
    p = tls / "self-signed.crt"
    if p.is_file():
        return p
    cands = sorted(tls.glob("*.crt"))
    if not cands:
        raise RuntimeError(f"no self-signed cert under {tls}")
    return cands[0]


def find_key(tag: str) -> pathlib.Path:
    tls = TMP / tag / "tls"
    p = tls / "self-signed.key"
    if p.is_file():
        return p
    cands = sorted(tls.glob("*.key"))
    if not cands:
        raise RuntimeError(f"no self-signed key under {tls}")
    return cands[0]


# ----------------------------------------------------------------------------- log / audit helpers
def read_jsonl(path: pathlib.Path):
    out = []
    if path.exists():
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            line = line.strip()
            if not line:
                continue
            try:
                out.append(json.loads(line))
            except Exception:
                pass
    return out


def file_rows(tag: str):
    return read_jsonl(TMP / tag / "logs" / "server.log")


def audit_rows(tag: str):
    return read_jsonl(TMP / tag / "audit" / "audit.jsonl")


def file_text(tag: str) -> str:
    p = TMP / tag / "logs" / "server.log"
    return p.read_text(encoding="utf-8", errors="replace") if p.exists() else ""


def audit_text(tag: str) -> str:
    p = TMP / tag / "audit" / "audit.jsonl"
    return p.read_text(encoding="utf-8", errors="replace") if p.exists() else ""


def api_logs(session, limit=500):
    r = api(session, "GET", f"/api/logs?limit={limit}")
    if r["status"] != 200:
        raise RuntimeError(f"api logs failed: {r['status']} {r['body'][:200]!r}")
    return jbody(r)["items"]


def api_audit(session, query="", limit=500):
    path = f"/api/audit?limit={limit}" + (("&" + query) if query else "")
    r = api(session, "GET", path)
    if r["status"] != 200:
        raise RuntimeError(f"api audit failed: {r['status']} {r['body'][:200]!r}")
    return jbody(r)["items"]


def api_find(session, pred, timeout=8.0, what="api log record"):
    def attempt():
        for it in api_logs(session):
            if pred(it):
                return it
        return None
    return wait_until(attempt, timeout, what)


def file_find(tag: str, pred, timeout=8.0, what="server.log record"):
    def attempt():
        for it in file_rows(tag):
            if pred(it):
                return it
        return None
    return wait_until(attempt, timeout, what)


PROJ_KEYS = ["module", "message", "level", "instanceId", "clientId", "requestId", "remote_ip", "connected_clients",
             "port", "record_count", "reason", "version", "data_dir", "static_dir", "admin_bind", "admin_port",
             "local_addr", "configured_cert", "configured_key", "method", "path", "status", "duration_ms", "bytes",
             "client_ip", "blocked", "aborted"]


def projection(rec: dict) -> dict:
    return {k: rec[k] for k in PROJ_KEYS if k in rec and rec[k] is not None}


STDOUT_KEYS = ["instanceId", "requestId", "clientId", "version", "data_dir", "static_dir", "admin_bind", "admin_port",
               "local_addr", "configured_cert", "configured_key", "remote_ip", "connected_clients", "port",
               "record_count", "reason"]


def expected_stdout_fragment(rec: dict) -> str:
    # Access lines keep the canonical access message inline (method/path/status/duration_ms/bytes/client_ip/blocked/aborted)
    # and carry NO structured suffix (layer.rs stdout_field_suffix() == "" for module access); non-access lines append
    # the same safe structured fields as API/JSONL.
    suffix = ""
    if rec.get("module") != "access":
        for k in STDOUT_KEYS:
            v = rec.get(k)
            if v is None:
                continue
            if isinstance(v, bool):
                v = "true" if v else "false"
            suffix += f" {k}={v}"
    return f" {rec['module']}: {rec['message']}{suffix}"


def assert_three(session, tag, rec, label, file_timeout=8.0, want_stdout=True):
    """Assert API record has an exact canonical stdout line and an equal-projection JSONL row."""
    if want_stdout:
        frag = expected_stdout_fragment(rec)
        text = stdout_text(tag)
        if rec.get("module") == "access":
            ok = any(ln.endswith(frag) for ln in text.splitlines())
        else:
            ok = frag in text
        check(f"{label}: stdout canonical module/message/fields line", ok, None if ok else {"fragment": frag[:300], "stdout_len": len(text)})
        if not ok:
            raise FailFast(label + " stdout")
    proj = projection(rec)
    try:
        frow = file_find(tag, lambda r: projection(r) == proj, timeout=file_timeout, what=label)
    except TimeoutError as exc:
        check(f"{label}: server.log JSONL projection == API projection", False, str(exc))
        raise FailFast(label + " file")
    check(f"{label}: server.log JSONL projection == API projection", True, None)
    return frow


def inst_view(session, iid):
    r = api(session, "GET", f"/api/instances/{iid}")
    return jbody(r) if r["status"] == 200 else None


def wait_view(session, iid, pred, timeout=8.0, what="instance view"):
    def attempt():
        v = inst_view(session, iid)
        return v if (isinstance(v, dict) and pred(v)) else None
    return wait_until(attempt, timeout, what)


def wait_clients(session, iid, want, timeout=10.0):
    v = wait_view(session, iid, lambda v: v["status"]["connectedClients"] == want, timeout, f"connectedClients={want}")
    return round(time.monotonic(), 3), v


def closed_log_count(session):
    r = api(session, "GET", "/api/logs?limit=500&q=" + qv("closed all tunnel clients"))
    if r["status"] != 200:
        raise RuntimeError("logs q failed")
    return sum(1 for x in jbody(r)["items"] if "closed all tunnel clients" in (x.get("message") or ""))


def create_inst(session, name, proxy, tunnel, target_port, **extra):
    body = {"name": name, "proxyPort": proxy, "tunnelPort": tunnel, "targetScheme": "http",
            "targetHost": "127.0.0.1", "targetPort": target_port}
    body.update(extra)
    return api(session, "POST", "/api/instances", body)


def proxy_get(proxy_port, path, host="127.0.0.1", timeout=25.0, headers=None):
    t0 = time.monotonic()
    r = treq(proxy_port, "GET", path, host=host, timeout=timeout, headers=headers)
    return r, round(time.monotonic() - t0, 3)


def proxy_post(proxy_port, path, payload, host="127.0.0.1", timeout=25.0):
    t0 = time.monotonic()
    r = treq(proxy_port, "POST", path, body=payload, host=host, timeout=timeout, headers={"Content-Type": "application/octet-stream"})
    return r, round(time.monotonic() - t0, 3)


def max_audit_id(session):
    items = api_audit(session)
    return max([e["id"] for e in items] or [0])


def new_audit_events(session, before_id, target=None):
    evs = [e for e in api_audit(session) if e["id"] > before_id]
    if target is not None:
        evs = [e for e in evs if e.get("target") == target]
    return sorted(evs, key=lambda e: e["id"])


def scan_no_secrets(label: str, texts: dict, secrets: list[str]):
    hits = []
    for name, text in texts.items():
        if not isinstance(text, str):
            continue
        for sec in secrets:
            if sec and sec in text:
                hits.append({"channel": name, "secret": sec[:14] + "..."})
    check(f"{label}: no secrets/markers in {','.join(texts.keys())}", not hits, {"hits": hits[:8]})
    return hits


def copy_run_artifacts(tag: str):
    for src, dst in ((TMP / tag / "logs" / "server.log", ELOG / f"{tag}-server.jsonl"),
                     (TMP / tag / "audit" / "audit.jsonl", ELOG / f"{tag}-audit.jsonl")):
        try:
            if src.exists():
                shutil.copyfile(src, dst)
        except Exception:
            pass


# ============================================================================= RUN A
def run_core():
    tag = "A"
    log("=== RUN A core-logs: start server A ===")
    ready_s = start_server(tag)
    OBS["runs"] = OBS.get("runs", {}); OBS["runs"]["A"] = {"ready_s": ready_s}
    s = login(ADMIN_PORT)
    ensure("A_admin login default 200 (cookie+csrf)", s["resp"]["status"] == 200 and s["cookie"] and s["csrf"], {"status": s["resp"]["status"]})
    SECRETS.append(PASSWORD)
    SECRETS.append(s["cookie"].split("=", 1)[1] if "=" in s["cookie"] else "")
    SECRETS.append(s["csrf"] or "")
    time.sleep(0.35)

    # ---------------- static / admin surface spot checks
    pages = {"/": "index.html", "/login": "login.html", "/instances": "instances.html", "/config": "config.html",
             "/metrics": "metrics.html", "/logs": "logs.html", "/audit": "audit.html", "/bans": "bans.html"}
    for route, fname in pages.items():
        r = treq(ADMIN_PORT, "GET", route)
        expected = (WEB / fname).read_bytes()
        ct = hget(r, "content-type") or ""
        hdr = {k.lower(): v for k, v in r["headers"]}
        sec_ok = hdr.get("x-content-type-options", "").lower() == "nosniff" and hdr.get("x-frame-options", "") == "DENY" and hdr.get("referrer-policy", "") == "no-referrer"
        no_cors = not any(k.startswith("access-control-") for k in hdr)
        ensure(f"A_page {route} == web/out/{fname} 200 html sec-headers no-cors",
               r["status"] == 200 and r["body"] == expected and "text/html" in ct and sec_ok and no_cors,
               {"status": r["status"], "len": len(r["body"]), "ct": ct, "sec": sec_ok, "no_cors": no_cors})
    rsc_rel = "instances/__next.!KGFwcCk/instances/__PAGE__.txt"; rsc_url = "/instances/__next.!KGFwcCk.instances.__PAGE__.txt"
    r = treq(ADMIN_PORT, "GET", rsc_url)
    ensure("A_rsc dotted existing 200 exact file", r["status"] == 200 and r["body"] == (WEB / rsc_rel).read_bytes(), {"status": r["status"], "len": len(r["body"])})
    r = treq(ADMIN_PORT, "GET", "/instances/__next.!KGFwcCk.missing.__PAGE__.txt")
    ensure("A_rsc missing -> 404 non-SPA", r["status"] == 404 and r["body"] != (WEB / "index.html").read_bytes(), {"status": r["status"], "len": len(r["body"])})
    r = treq(ADMIN_PORT, "GET", "/instances/__next._tree.txt")
    ensure("A_rsc direct tree file 200 exact", r["status"] == 200 and r["body"] == (WEB / "instances/__next._tree.txt").read_bytes(), {"status": r["status"], "len": len(r["body"])})
    js = sorted((WEB / "_next/static/chunks").glob("*.js"))[0]; jsrel = js.relative_to(WEB).as_posix()
    r = treq(ADMIN_PORT, "GET", "/" + jsrel)
    ensure("A_static js 200 exact MIME javascript immutable cache",
           r["status"] == 200 and r["body"] == js.read_bytes() and "javascript" in (hget(r, "content-type") or "").lower() and "immutable" in (hget(r, "cache-control") or ""),
           {"status": r["status"], "ct": hget(r, "content-type"), "cache": hget(r, "cache-control")})
    r = treq(ADMIN_PORT, "HEAD", "/")
    ensure("A_HEAD / 200 no body", r["status"] == 200 and len(r["body"]) == 0, {"status": r["status"], "len": len(r["body"])})
    r = treq(ADMIN_PORT, "GET", "/api/health", headers={"Origin": "https://evil.example"})
    ensure("A_api health 200 no CORS access-control headers", r["status"] == 200 and not any(k.lower().startswith("access-control-") for k, _ in r["headers"]), {"status": r["status"]})
    r = treq(ADMIN_PORT, "OPTIONS", "/api/health", headers={"Origin": "https://evil.example", "Access-Control-Request-Method": "GET"})
    ensure("A_OPTIONS preflight not 200 and no CORS headers", r["status"] != 200 and not any(k.lower().startswith("access-control-") for k, _ in r["headers"]), {"status": r["status"]})
    r = treq(ADMIN_PORT, "GET", "/api/config")
    ensure("A_unauth GET config 401", r["status"] == 401, {"status": r["status"]})
    r = treq(ADMIN_PORT, "DELETE", "/api/config")
    ensure("A_unauth DELETE config 401 no Allow", r["status"] == 401 and hget(r, "allow") is None, {"status": r["status"], "allow": hget(r, "allow")})
    r = treq(ADMIN_PORT, "GET", "/api/unknown-xyz")
    ensure("A_unauth unknown api 401", r["status"] == 401, {"status": r["status"]})
    r = treq(ADMIN_PORT, "PATCH", "/api/config", body={"logLevel": "debug"}, headers={"Cookie": s["cookie"]})
    ensure("A_authenticated no CSRF -> 403", r["status"] == 403, {"status": r["status"]})
    r = treq(ADMIN_PORT, "DELETE", "/api/config", headers={"Cookie": s["cookie"], "X-CSRF-Token": s["csrf"]})
    ensure("A_auth+CSRF unsupported method -> 405 JSON+Allow",
           r["status"] == 405 and "PATCH" in (hget(r, "allow") or "") and "GET" in (hget(r, "allow") or "") and (hget(r, "content-type") or "").startswith("application/json"),
           {"status": r["status"], "allow": hget(r, "allow"), "ct": hget(r, "content-type")})
    r = api(s, "GET", "/api/unknown-xyz")
    ensure("A_auth unknown api 404 JSON", r["status"] == 404 and (hget(r, "content-type") or "").startswith("application/json"), {"status": r["status"]})
    r = treq(ADMIN_PORT, "POST", "/api/health", headers={"Cookie": s["cookie"], "X-CSRF-Token": s["csrf"]})
    ensure("A_public POST health -> 405 Allow GET", r["status"] == 405 and "GET" in (hget(r, "allow") or ""), {"status": r["status"], "allow": hget(r, "allow")})

    # ---------------- F-122-01: startup / TLS / listener / ready (stdout + API + server.log)
    data_dir_s = str(TMP / tag)
    norm = lambda p: os.path.normcase(os.path.normpath(p or ""))
    rec_start = api_find(s, lambda x: x.get("module") == "startup" and x.get("message") == "httpx-server 启动", 8, "startup log")
    ensure("A_startup record: version=0.1.0 + actual data_dir/static_dir + admin_bind/admin_port (no local_addr/cert on this event)",
           rec_start.get("version") == "0.1.0" and norm(rec_start.get("data_dir")) == norm(data_dir_s) and norm(rec_start.get("static_dir")).endswith(norm("web\\out"))
           and rec_start.get("admin_bind") == "127.0.0.1" and rec_start.get("admin_port") == ADMIN_PORT and "local_addr" not in rec_start and "configured_cert" not in rec_start,
           {k: rec_start.get(k) for k in ("module", "level", "version", "data_dir", "static_dir", "admin_bind", "admin_port")})
    assert_three(s, tag, rec_start, "A_startup")
    rec_tls = api_find(s, lambda x: x.get("module") == "startup" and x.get("message") == "TLS 材料已就绪", 8, "tls log")
    ensure("A_TLS record: configured_cert=false configured_key=false (generated self-signed)", rec_tls.get("configured_cert") is False and rec_tls.get("configured_key") is False, {k: rec_tls.get(k) for k in ("configured_cert", "configured_key")})
    assert_three(s, tag, rec_tls, "A_tls")
    rec_listen = api_find(s, lambda x: x.get("module") == "startup" and x.get("message") == "管理入口 HTTPS 监听已绑定" and x.get("local_addr") == f"127.0.0.1:{ADMIN_PORT}", 8, "listener log")
    ensure("A_listener record: local_addr=127.0.0.1:<admin_port>", rec_listen.get("local_addr") == f"127.0.0.1:{ADMIN_PORT}", {"local_addr": rec_listen.get("local_addr")})
    assert_three(s, tag, rec_listen, "A_listener")
    rec_ready = api_find(s, lambda x: x.get("module") == "startup" and x.get("message") == "httpx-server 就绪", 10, "ready log")
    ensure("A_ready record: version=0.1.0 data_dir/static_dir admin_bind/admin_port/local_addr",
           rec_ready.get("version") == "0.1.0" and norm(rec_ready.get("data_dir")) == norm(data_dir_s) and norm(rec_ready.get("static_dir")).endswith(norm("web\\out"))
           and rec_ready.get("admin_bind") == "127.0.0.1" and rec_ready.get("admin_port") == ADMIN_PORT and rec_ready.get("local_addr") == f"127.0.0.1:{ADMIN_PORT}",
           {k: rec_ready.get(k) for k in ("version", "data_dir", "static_dir", "admin_bind", "admin_port", "local_addr")})
    assert_three(s, tag, rec_ready, "A_ready")

    # ---------------- plain HTTP target + main instance + real release client
    _, tport_http = start_http_target()
    OBS["http_target_port"] = tport_http
    p1, t1 = free_port(), free_port()
    r = create_inst(s, "t147-a-main", p1, t1, tport_http, ipWhitelist=["127.0.0.1"])
    ensure("A_create main instance 201", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    inst = jbody(r); iid = inst["id"]; token0 = inst["tunnelToken"]; SECRETS.append(token0)
    r = api(s, "POST", f"/api/instances/{iid}/start")
    ensure("A_start main instance 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"], "state": (jbody(r) or {}).get("status")})
    ca = find_ca(tag); key = find_key(tag)
    rec_list = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel listener started" and x.get("port") == t1 and x.get("instanceId") == iid, 8, "tunnel listener started")
    ensure("A_tunnel listener started record port=<tunnelPort> instanceId", rec_list.get("port") == t1 and rec_list.get("instanceId") == iid, {k: rec_list.get(k) for k in ("instanceId", "port")})
    assert_three(s, tag, rec_list, "A_tunnel_listener")
    p_a_main = start_client(tag, t1, token0, "a-main", ca)
    wait_clients(s, iid, 1, 10)
    rec_auth = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel client authenticated" and x.get("clientId") == "a-main", 8, "tunnel authenticated")
    ensure("A_tunnel authenticated record: instanceId/clientId/remote_ip=loopback/connected_clients=1",
           rec_auth.get("instanceId") == iid and rec_auth.get("clientId") == "a-main" and str(rec_auth.get("remote_ip", "")).replace("::ffff:", "") in ("127.0.0.1", "::1") and rec_auth.get("connected_clients") == 1,
           {k: rec_auth.get(k) for k in ("instanceId", "clientId", "remote_ip", "connected_clients")})
    assert_three(s, tag, rec_auth, "A_tunnel_authenticated")
    rec_added = api_find(s, lambda x: x.get("module") == "proxy" and x.get("message") == "tunnel client added to pool" and x.get("instanceId") == iid and x.get("connected_clients") == 1, 8, "client added to pool")
    assert_three(s, tag, rec_added, "A_tunnel_added_pool")

    # ---------------- D01: access log /ok 200 with query/Auth/Cookie markers (no leak, canonical module=access)
    marker_q = "SECRET_QUERY_ABC"; marker_auth = "Bearer SECRET_AUTH_XYZ"; marker_cookie = "sid=SECRET_COOKIE_XYZ"
    SECRETS.extend([marker_q, "SECRET_AUTH_XYZ", "SECRET_COOKIE_XYZ"])
    r, el = proxy_get(p1, f"/ok?token={marker_q}&x=1", headers={"Authorization": marker_auth, "Cookie": marker_cookie})
    ensure("A_D01 proxy /ok 200 via real client (query+Authorization+Cookie markers sent)", r["status"] == 200 and r["body"] == b"T137-TARGET-OK:GET:/ok", {"status": r["status"], "body": r["body"][:80].decode("utf-8", "replace")})
    with HTTP_T.lock:
        last_req = HTTP_T.requests[-1] if HTTP_T.requests else {}
    check("A_target received Authorization/Cookie forwarded (proxy is not stripping)", last_req.get("had_auth") is True and last_req.get("had_cookie") is True, last_req)
    rec_acc = api_find(s, lambda x: x.get("module") == "access" and (x.get("message") or "").startswith("proxy access") and " path=/ok " in (x.get("message") or "") and " status=200 " in (x.get("message") or ""), 8, "access /ok 200")
    ensure("A_D01 access record canonical: module=access method=GET path=/ok(no query) status=200 duration_ms/bytes/client_ip/blocked=false/aborted=false",
           rec_acc.get("module") == "access" and rec_acc.get("method") == "GET" and rec_acc.get("path") == "/ok" and rec_acc.get("status") == 200
           and isinstance(rec_acc.get("duration_ms"), int) and rec_acc.get("duration_ms") >= 0 and rec_acc.get("bytes") == len(r["body"]) and rec_acc.get("client_ip") == "127.0.0.1"
           and rec_acc.get("blocked") is False and rec_acc.get("aborted") is False,
           {k: rec_acc.get(k) for k in ("module", "level", "method", "path", "status", "duration_ms", "bytes", "client_ip", "blocked", "aborted")})
    ensure("A_D01 access message: method/path(no query) placed inline and no query/token markers",
           f"proxy access method=GET path=/ok status=200 duration_ms={rec_acc['duration_ms']} bytes={rec_acc['bytes']} client_ip=127.0.0.1 blocked=false aborted=false" == rec_acc.get("message"),
           {"message": rec_acc.get("message")})
    assert_three(s, tag, rec_acc, "A_access_ok")

    # ---------------- D01: whitelist /blocked 403; ipWhitelist hot change must not disconnect (QA-PROXY-01 negative)
    closed0 = closed_log_count(s)
    before_id = max_audit_id(s)
    r = api(s, "PATCH", f"/api/instances/{iid}", {"ipWhitelist": ["10.0.0.0/8"]})
    ensure("A_PATCH ipWhitelist ['10.0.0.0/8'] 200 (no reconnect field)", r["status"] == 200, {"status": r["status"]})
    for _ in range(5):
        cur = inst_view(s, iid)["status"]["connectedClients"]
        if cur != 1:
            break
        time.sleep(0.06)
    ensure("A_ipWhitelist change keeps existing tunnel connected (connectedClients stays 1, no close_all log)",
           cur == 1 and closed_log_count(s) == closed0 and p_a_main.poll() is None, {"connectedClients": cur, "closed_logs": closed_log_count(s), "closed0": closed0})
    r, el = proxy_get(p1, f"/blocked?token={marker_q}")
    ensure("A_D01 proxy /blocked 403 whitelist deny (body 'Forbidden: IP not allowed')", r["status"] == 403 and r["body"] == b"Forbidden: IP not allowed", {"status": r["status"], "body": r["body"][:80].decode("utf-8", "replace"), "elapsed": el})
    rec_blk = api_find(s, lambda x: x.get("module") == "access" and (x.get("message") or "").startswith("proxy access") and " path=/blocked " in (x.get("message") or "") and " status=403 " in (x.get("message") or ""), 8, "access /blocked 403")
    ensure("A_D01 access blocked record: module=access method=GET path=/blocked status=403 blocked=true aborted=false bytes/client_ip/duration_ms",
           rec_blk.get("module") == "access" and rec_blk.get("method") == "GET" and rec_blk.get("path") == "/blocked" and rec_blk.get("status") == 403
           and rec_blk.get("blocked") is True and rec_blk.get("aborted") is False and rec_blk.get("bytes") == len(r["body"]) and rec_blk.get("client_ip") == "127.0.0.1" and isinstance(rec_blk.get("duration_ms"), int),
           {k: rec_blk.get(k) for k in ("module", "method", "path", "status", "duration_ms", "bytes", "client_ip", "blocked", "aborted")})
    ensure("A_D01 blocked access message inline fields", f"proxy access method=GET path=/blocked status=403 duration_ms={rec_blk['duration_ms']} bytes={rec_blk['bytes']} client_ip=127.0.0.1 blocked=true aborted=false" == rec_blk.get("message"), {"message": rec_blk.get("message")})
    assert_three(s, tag, rec_blk, "A_access_blocked")
    r = api(s, "PATCH", f"/api/instances/{iid}", {"ipWhitelist": ["127.0.0.1"]})
    ensure("A_PATCH ipWhitelist back to ['127.0.0.1'] 200", r["status"] == 200, {"status": r["status"]})
    t0 = time.monotonic(); ok_ok = False
    while time.monotonic() - t0 < 2.5:
        rr, _ = proxy_get(p1, "/ok")
        if rr["status"] == 200:
            ok_ok = True; break
        time.sleep(0.05)
    ensure("A_hot whitelist restore allows 127.0.0.1 again within <=2.5s (same client, no reconnect)", ok_ok, {"elapsed_s": round(time.monotonic() - t0, 3)})

    # ---------------- D01 auth entries: success / failure / 429 blocked / logout
    rec_ok = api_find(s, lambda x: x.get("module") == "auth" and x.get("message") == "admin login success username=admin client_ip=127.0.0.1", 6, "auth login success log")
    ensure("A_auth login success record: module=auth level=info canonical message", rec_ok.get("level") == "info" and rec_ok.get("module") == "auth", {k: rec_ok.get(k) for k in ("module", "level", "message")})
    assert_three(s, tag, rec_ok, "A_auth_login_success")
    statuses = []
    for i in range(5):
        rr = treq(ADMIN_PORT, "POST", "/api/auth/login", body={"username": "admin", "password": "wrong-password-t147"}, source="127.0.0.2")
        statuses.append((rr["status"], err_code(rr)))
    ensure("A_auth 5 wrong-password attempts from 127.0.0.2 -> 401x4 then 429 IP_BANNED (first ban stage triggers at failed_count=5)",
           [x[0] for x in statuses[:4]] == [401, 401, 401, 401] and all(x[1] == "INVALID_CREDENTIALS" for x in statuses[:4]) and statuses[4] == (429, "IP_BANNED"),
           {"statuses": statuses})
    rr = treq(ADMIN_PORT, "POST", "/api/auth/login", body={"username": "admin", "password": PASSWORD}, source="127.0.0.2")
    ensure("A_auth 6th attempt from banned 127.0.0.2 (even correct password) -> 429 IP_BANNED", rr["status"] == 429 and err_code(rr) == "IP_BANNED", {"status": rr["status"], "code": err_code(rr)})
    rec_fail = api_find(s, lambda x: x.get("module") == "auth" and x.get("level") == "warn" and (x.get("message") or "").startswith("admin login failed username=admin client_ip=127.0.0.2 failed_count=5 "), 6, "auth login failed log")
    ensure("A_auth login failed record: module=auth level=warn failed_count=5 triggered=true permanent=false client_ip=127.0.0.2",
           rec_fail.get("level") == "warn" and "failed_count=5" in rec_fail.get("message", "") and "triggered=true" in rec_fail.get("message", "") and "permanent=false" in rec_fail.get("message", "") and "locked_until=" in rec_fail.get("message", ""), {"message": rec_fail.get("message")})
    assert_three(s, tag, rec_fail, "A_auth_login_failed")
    rec_blk_auth = api_find(s, lambda x: x.get("module") == "auth" and x.get("level") == "warn" and (x.get("message") or "").startswith("admin login blocked username=admin client_ip=127.0.0.2 "), 6, "auth login blocked log")
    ensure("A_auth login blocked record: module=auth level=warn failed_count=5 permanent=false retry_after", "failed_count=5" in rec_blk_auth.get("message", "") and "permanent=false" in rec_blk_auth.get("message", "") and "retry_after=" in rec_blk_auth.get("message", ""), {"message": rec_blk_auth.get("message")})
    assert_three(s, tag, rec_blk_auth, "A_auth_login_blocked")
    s2 = login(ADMIN_PORT)
    ensure("A_auth secondary login (for logout) 200", s2["resp"]["status"] == 200, {"status": s2["resp"]["status"]})
    r = api(s2, "POST", "/api/auth/logout")
    ensure("A_auth logout 204", r["status"] == 204, {"status": r["status"]})
    rec_out = api_find(s, lambda x: x.get("module") == "auth" and x.get("message") == "admin logout username=admin client_ip=127.0.0.1", 6, "auth logout log")
    ensure("A_auth logout record: module=auth level=info", rec_out.get("level") == "info", {k: rec_out.get(k) for k in ("module", "level", "message")})
    assert_three(s, tag, rec_out, "A_auth_logout")
    r = api(s2, "GET", "/api/config")
    check("A_logout session no longer valid (GET config 401)", r["status"] == 401, {"status": r["status"]})

    # ---------------- D01 debug entries
    r = api(s, "PATCH", "/api/config", {"logLevel": "debug"})
    ensure("A_PATCH logLevel=debug 200", r["status"] == 200 and jbody(r)["effective"]["logLevel"] == "debug", {"status": r["status"], "effective": (jbody(r) or {}).get("effective", {}).get("logLevel")})
    s_dbg = login(ADMIN_PORT)
    ensure("A_debug-mode fresh login 200", s_dbg["resp"]["status"] == 200, {"status": s_dbg["resp"]["status"]})
    rec_dbg = api_find(s, lambda x: x.get("level") == "debug" and x.get("module") == "auth" and (x.get("message") or "").startswith("admin login attempt username=admin client_ip=127.0.0.1"), 6, "debug log")
    check("A_D01 debug record: API level=debug module=auth message 'admin login attempt ...'", rec_dbg.get("level") == "debug" and rec_dbg.get("module") == "auth", {"level": rec_dbg.get("level"), "message": rec_dbg.get("message")})
    ensure("A_D01 debug record: stdout DEBUG line canonical", (" DEBUG auth: admin login attempt username=admin client_ip=127.0.0.1" in stdout_text(tag)), {"stdout_has_DEBUG": " DEBUG " in stdout_text(tag)})
    try:
        frow_dbg = file_find(tag, lambda r: r.get("level") == "debug" and r.get("module") == "auth" and (r.get("message") or "").startswith("admin login attempt username=admin client_ip=127.0.0.1"), 6, "debug file row")
        check("A_D01 debug record: server.log JSONL row level=debug module=auth", frow_dbg.get("level") == "debug" and projection(frow_dbg) == projection(rec_dbg), None)
    except TimeoutError as exc:
        check("A_D01 debug record: server.log JSONL row level=debug module=auth", False, str(exc))
    dbg_api = sum(1 for x in api_logs(s) if x.get("level") == "debug")
    dbg_file = sum(1 for x in file_rows(tag) if x.get("level") == "debug")
    dbg_out = sum(1 for ln in stdout_text(tag).splitlines() if " DEBUG " in ln)
    OBS["debug_counts"] = {"api": dbg_api, "file": dbg_file, "stdout": dbg_out}
    check("A_D01 debug mode produces debug entries in API, server.log and stdout (counts > 0)", dbg_api > 0 and dbg_file > 0 and dbg_out > 0, OBS["debug_counts"])
    r = api(s, "PATCH", "/api/config", {"logLevel": "info"})
    ensure("A_PATCH logLevel back to info 200", r["status"] == 200 and jbody(r)["effective"]["logLevel"] == "info", {"status": r["status"]})

    # ---------------- F-122-01/instance success: update/stop/delete + instanceId on create/start
    r = api(s, "PATCH", f"/api/instances/{iid}", {"compressionLevel": 15})
    ensure("A_PATCH compressionLevel 15 200 (no reconnect)", r["status"] == 200 and inst_view(s, iid)["status"]["connectedClients"] == 1, {"status": r["status"]})
    rec_create = api_find(s, lambda x: x.get("module") == "instance" and x.get("message") == "instance event action=instance.create result=success" and x.get("instanceId") == iid, 8, "instance.create success log")
    rec_start = api_find(s, lambda x: x.get("module") == "instance" and x.get("message") == "instance event action=instance.start result=success" and x.get("instanceId") == iid, 8, "instance.start success log")
    rec_update = api_find(s, lambda x: x.get("module") == "instance" and x.get("message") == "instance event action=instance.update result=success" and x.get("instanceId") == iid, 8, "instance.update success log")
    for rec, label, act in ((rec_create, "A_inst_create_success", "create"), (rec_start, "A_inst_start_success", "start"), (rec_update, "A_inst_update_success", "update")):
        ensure(f"{label}: record has instanceId (level info, canonical message)", rec.get("instanceId") == iid and rec.get("level") == "info" and rec.get("message") == f"instance event action=instance.{act} result=success", {"instanceId": rec.get("instanceId"), "level": rec.get("level")})
        assert_three(s, tag, rec, label, file_timeout=6)
    # temp instance: start -> stop -> delete (success logs with instanceId)
    tp, tt = free_port(), free_port()
    r = create_inst(s, "t147-a-temp", tp, tt, tport_http, ipWhitelist=[])
    ensure("A_create temp instance 201", r["status"] == 201, {"status": r["status"]})
    tid = jbody(r)["id"]
    r = api(s, "POST", f"/api/instances/{tid}/start"); ensure("A_start temp instance 200", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    r = api(s, "POST", f"/api/instances/{tid}/stop"); ensure("A_stop temp instance 200", r["status"] == 200 and jbody(r)["status"]["state"] == "stopped", {"status": r["status"]})
    r = api(s, "DELETE", f"/api/instances/{tid}"); ensure("A_delete temp instance 204", r["status"] == 204, {"status": r["status"]})
    rec_stop = api_find(s, lambda x: x.get("module") == "instance" and x.get("message") == "instance event action=instance.stop result=success" and x.get("instanceId") == tid, 8, "instance.stop success log")
    rec_del = api_find(s, lambda x: x.get("module") == "instance" and x.get("message") == "instance event action=instance.delete result=success" and x.get("instanceId") == tid, 8, "instance.delete success log")
    for rec, label in ((rec_stop, "A_inst_stop_success"), (rec_del, "A_inst_delete_success")):
        ensure(f"{label}: record has instanceId", rec.get("instanceId") == tid and rec.get("level") == "info", {"instanceId": rec.get("instanceId")})
        assert_three(s, tag, rec, label, file_timeout=6)

    # ---------------- F-120-02: instance failure logs contain safe errorCode/field/reason (+instanceId where id known)
    def failure_record(pred, timeout, what):
        return api_find(s, lambda x: x.get("module") == "instance" and x.get("level") == "warn" and "result=failure" in (x.get("message") or "") and pred(x), timeout, what)

    # (a) create duplicate name -> 409 NAME_CONFLICT (no instanceId yet)
    r = create_inst(s, "t147-a-main", free_port(), free_port(), tport_http)
    ensure("A_fail create duplicate name -> 409 NAME_CONFLICT", r["status"] == 409 and err_code(r) == "NAME_CONFLICT", {"status": r["status"], "code": err_code(r)})
    rec_f1 = failure_record(lambda x: "action=instance.create result=failure errorCode=NAME_CONFLICT" in x.get("message", "") and "name=t147-a-main" in x.get("message", ""), 6, "instance.create failure log")
    ensure("A_F120-02 create failure log: errorCode=NAME_CONFLICT + field + safe static reason, no instanceId",
           re.search(r"errorCode=NAME_CONFLICT field=\S+ name=t147-a-main reason=name_conflict ", rec_f1.get("message", "") + " ") is not None and not rec_f1.get("instanceId"), {"message": rec_f1.get("message")})
    assert_three(s, tag, rec_f1, "A_inst_create_failure")
    # (a2) create invalid JSON body -> 400 BAD_REQUEST
    r = treq(ADMIN_PORT, "POST", "/api/instances", body=b"{bad-json", headers={"Cookie": s["cookie"], "X-CSRF-Token": s["csrf"], "Content-Type": "application/json"})
    ensure("A_fail create invalid JSON -> 400 BAD_REQUEST", r["status"] == 400 and err_code(r) == "BAD_REQUEST", {"status": r["status"], "code": err_code(r)})
    rec_f1b = failure_record(lambda x: "action=instance.create result=failure errorCode=BAD_REQUEST" in x.get("message", ""), 6, "instance.create parse failure log")
    ensure("A_F120-02 create parse failure log: errorCode=BAD_REQUEST + field=parse + reason=bad_request", "field=parse" in rec_f1b.get("message", "") and "reason=bad_request " in rec_f1b.get("message", "") + " ", {"message": rec_f1b.get("message")})
    assert_three(s, tag, rec_f1b, "A_inst_create_parse_failure")
    # (b) update validation failure -> 422 VALIDATION_FAILED with instanceId
    r = api(s, "PATCH", f"/api/instances/{iid}", {"proxyPort": "not-a-number"})
    up_code = err_code(r)
    ensure("A_fail update bad type -> validation error 422/400 with error.code", r["status"] in (400, 422) and up_code in ("VALIDATION_FAILED", "BAD_REQUEST"), {"status": r["status"], "code": up_code})
    rec_f2 = failure_record(lambda x: x.get("instanceId") == iid and f"action=instance.update result=failure errorCode={up_code} " in x.get("message", ""), 6, "instance.update failure log")
    ensure("A_F120-02 update failure log: instanceId + errorCode + field + static safe reason (no stack/path/secret)",
           rec_f2.get("instanceId") == iid and re.search(r"errorCode=[A-Z_]+ field=\S+ name=- reason=[a-z_]+ ", rec_f2.get("message", "") + " ") is not None, {"message": rec_f2.get("message")})
    assert_three(s, tag, rec_f2, "A_inst_update_failure", file_timeout=6)
    # (c) delete running -> 409 INSTANCE_RUNNING
    r = api(s, "DELETE", f"/api/instances/{iid}")
    ensure("A_fail delete running -> 409 INSTANCE_RUNNING", r["status"] == 409 and err_code(r) == "INSTANCE_RUNNING", {"status": r["status"], "code": err_code(r)})
    rec_f3 = failure_record(lambda x: x.get("instanceId") == iid and "action=instance.delete result=failure errorCode=INSTANCE_RUNNING" in x.get("message", ""), 6, "instance.delete failure log")
    ensure("A_F120-02 delete failure log: instanceId + errorCode=INSTANCE_RUNNING + field + reason=instance_running",
           rec_f3.get("instanceId") == iid and re.search(r"errorCode=INSTANCE_RUNNING field=\S+ name=- reason=instance_running ", rec_f3.get("message", "") + " ") is not None, {"message": rec_f3.get("message")})
    assert_three(s, tag, rec_f3, "A_inst_delete_failure", file_timeout=6)
    # (d) start port occupied -> 409 PORT_IN_USE (tunnel port held by dual-stack [::] listener)
    occ, occ_port = dual_stack_listener()
    ppf = free_port()
    r = create_inst(s, "t147-a-portfail", ppf, occ_port, tport_http, ipWhitelist=[])
    ensure("A_create portfail instance 201", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    pfid = jbody(r)["id"]
    r = api(s, "POST", f"/api/instances/{pfid}/start")
    ensure("A_fail start port occupied -> 409 PORT_IN_USE", r["status"] == 409 and err_code(r) == "PORT_IN_USE", {"status": r["status"], "code": err_code(r), "body": r["body"][:160].decode("utf-8", "replace")})
    rec_f4 = failure_record(lambda x: x.get("instanceId") == pfid and "action=instance.start result=failure errorCode=PORT_IN_USE" in x.get("message", ""), 6, "instance.start PORT_IN_USE failure log")
    ensure("A_F120-02 start PORT_IN_USE log: instanceId + errorCode=PORT_IN_USE + field=tunnelPort + name + static safe reason",
           rec_f4.get("instanceId") == pfid and re.search(r"errorCode=PORT_IN_USE field=tunnelPort name=t147-a-portfail reason=port_in_use \(listener bind failed or port occupied\)", rec_f4.get("message", "")) is not None, {"message": rec_f4.get("message")})
    assert_three(s, tag, rec_f4, "A_inst_start_PORT_IN_USE_failure", file_timeout=6)
    pv = inst_view(s, pfid)
    check("A_start failure leaves instance stopped with non-empty lastError, desiredState stopped", pv["status"]["state"] == "stopped" and pv["desiredState"] == "stopped" and bool(pv["status"]["lastError"]), {"state": pv["status"]["state"], "lastError": pv["status"]["lastError"]})
    occ.close()
    r = api(s, "DELETE", f"/api/instances/{pfid}")
    ensure("A_delete failed-start (stopped) instance 204", r["status"] == 204, {"status": r["status"]})
    # (e) stop unknown id -> 404 NOT_FOUND failure log
    rand_id = str(uuid.uuid4())
    r = api(s, "POST", f"/api/instances/{rand_id}/stop")
    ensure("A_fail stop unknown id -> 404 NOT_FOUND", r["status"] == 404 and err_code(r) == "NOT_FOUND", {"status": r["status"], "code": err_code(r)})
    rec_f5 = failure_record(lambda x: x.get("instanceId") == rand_id and "action=instance.stop result=failure errorCode=NOT_FOUND" in x.get("message", ""), 6, "instance.stop failure log")
    ensure("A_F120-02 stop failure log: instanceId + errorCode=NOT_FOUND + field=stop + reason=not_found",
           rec_f5.get("instanceId") == rand_id and re.search(r"errorCode=NOT_FOUND field=stop name=- reason=not_found \(instance does not exist\)", rec_f5.get("message", "")) is not None, {"message": rec_f5.get("message")})
    assert_three(s, tag, rec_f5, "A_inst_stop_NOT_FOUND_failure", file_timeout=6)
    # (f) delete unknown id + update unknown id -> 404 failure logs
    rand_id2 = str(uuid.uuid4())
    r = api(s, "DELETE", f"/api/instances/{rand_id2}")
    ensure("A_fail delete unknown id -> 404 NOT_FOUND", r["status"] == 404, {"status": r["status"]})
    rec_f6 = failure_record(lambda x: x.get("instanceId") == rand_id2 and "action=instance.delete result=failure errorCode=NOT_FOUND" in x.get("message", ""), 6, "instance.delete NOT_FOUND failure log")
    ensure("A_F120-02 delete unknown failure log: instanceId + errorCode=NOT_FOUND + reason=not_found", rec_f6.get("instanceId") == rand_id2 and "reason=not_found" in rec_f6.get("message", ""), {"message": rec_f6.get("message")})
    rand_id3 = str(uuid.uuid4())
    r = api(s, "PATCH", f"/api/instances/{rand_id3}", {"compressionLevel": 16})
    ensure("A_fail update unknown id -> 404 NOT_FOUND", r["status"] == 404, {"status": r["status"]})
    rec_f7 = failure_record(lambda x: x.get("instanceId") == rand_id3 and "action=instance.update result=failure errorCode=NOT_FOUND" in x.get("message", ""), 6, "instance.update NOT_FOUND failure log")
    ensure("A_F120-02 update unknown failure log: instanceId + errorCode=NOT_FOUND + reason=not_found", rec_f7.get("instanceId") == rand_id3 and "reason=not_found" in rec_f7.get("message", ""), {"message": rec_f7.get("message")})
    # safety of every failure log message
    generic_re = re.compile(r"action=instance\.\w+ result=failure errorCode=[A-Z_]+ field=\S+ name=\S* reason=")
    for rec_f, label in ((rec_f1, "create"), (rec_f1b, "create-parse"), (rec_f2, "update"), (rec_f3, "delete"), (rec_f4, "start"), (rec_f5, "stop"), (rec_f6, "delete-404"), (rec_f7, "update-404")):
        msg = rec_f.get("message", "")
        bad = any(tok in msg for tok in (".rs:", "panicked", "Traceback", "RUST_BACKTRACE", "PRIVATE KEY", PASSWORD, token0, "SECRET"))
        check(f"A_F120-02 failure log ({label}): safe static errorCode/field/reason without stack/paths/secrets", generic_re.search(msg) is not None and not bad, {"message": msg[:240]})

    # ---------------- F-122-01: tunnel EOF disconnect reason (terminate real client) + rotate reason + rejected reason
    closed_before_eof = closed_log_count(s)
    p_a_main.terminate()
    try:
        p_a_main.wait(timeout=5)
    except Exception:
        p_a_main.kill()
    v = wait_view(s, iid, lambda v: v["status"]["connectedClients"] == 0, 8, "connectedClients=0 after client EOF")
    rec_eof = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel client disconnected" and x.get("clientId") == "a-main", 8, "tunnel disconnected EOF")
    ensure("A_tunnel EOF disconnected record: instanceId/clientId/remote_ip/reason in (client disconnected|read error)/connected_clients=0",
           rec_eof.get("instanceId") == iid and rec_eof.get("clientId") == "a-main" and rec_eof.get("reason") in ("client disconnected", "read error") and rec_eof.get("connected_clients") == 0 and str(rec_eof.get("remote_ip", "")).replace("::ffff:", "") in ("127.0.0.1", "::1"),
           {k: rec_eof.get(k) for k in ("instanceId", "clientId", "remote_ip", "reason", "connected_clients")})
    assert_three(s, tag, rec_eof, "A_tunnel_disconnected_eof")
    OBS["eof_reason"] = rec_eof.get("reason")
    # rotate via PATCH tunnelToken -> old client disconnected reason 'closed by server'
    token_rot = "t147-Rot-A-0123456789abcdef_-xyz"; SECRETS.append(token_rot)
    p_a_rot = start_client(tag, t1, token0, "a-rot", ca)
    wait_clients(s, iid, 1, 10)
    t0 = time.monotonic()
    r = api(s, "PATCH", f"/api/instances/{iid}", {"tunnelToken": token_rot})
    ensure("A_PATCH tunnelToken (rotate) 200, new token, running/since unchanged", r["status"] == 200 and jbody(r)["tunnelToken"] == token_rot and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    rc_rot, el_rot = wait_client_exit(p_a_rot, 4.0)
    v = wait_view(s, iid, lambda v: v["status"]["connectedClients"] == 0, 4.0, "connectedClients=0 after rotate")
    el_rot_total = round(time.monotonic() - t0, 3)
    ensure("A_rotate: existing client process exits and connectedClients->0 within <=2.2s (old token rejected on retry)", rc_rot is not None and el_rot_total <= 2.2, {"exit": rc_rot, "exit_elapsed": el_rot, "total_elapsed_s": el_rot_total})
    rec_disc_rot = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel client disconnected" and x.get("clientId") == "a-rot", 8, "tunnel disconnected rotate")
    ensure("A_tunnel rotate disconnected record: reason='closed by server', connected_clients=0", rec_disc_rot.get("reason") == "closed by server" and rec_disc_rot.get("instanceId") == iid and rec_disc_rot.get("connected_clients") == 0, {k: rec_disc_rot.get(k) for k in ("instanceId", "clientId", "reason", "connected_clients")})
    assert_three(s, tag, rec_disc_rot, "A_tunnel_disconnected_rotate")
    OBS["rotate_reason"] = rec_disc_rot.get("reason"); OBS["rotate_old_client_disconnect_s"] = el_rot_total
    # rejected: wrong token real client
    p_a_bad = start_client(tag, t1, "wrong-token-0000000000000000000000000000", "a-bad", ca)
    rc_bad, el_bad = wait_client_exit(p_a_bad, 5.0)
    rec_rej = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel client rejected" and x.get("instanceId") == iid and str(x.get("remote_ip", "")).replace("::ffff:", "") in ("127.0.0.1", "::1"), 8, "tunnel rejected")
    ensure("A_tunnel rejected record: warn, instanceId/remote_ip/reason='tunnel authentication failed', no clientId/connected_clients",
           rec_rej.get("level") == "warn" and rec_rej.get("reason") == "tunnel authentication failed" and "clientId" not in rec_rej and "connected_clients" not in rec_rej, {k: rec_rej.get(k) for k in ("level", "module", "instanceId", "remote_ip", "reason", "clientId", "connected_clients")})
    assert_three(s, tag, rec_rej, "A_tunnel_rejected")
    check("A_wrong-token client exits non-zero quickly (tunnel auth rejected)", rc_bad is not None and rc_bad != 0, {"exit": rc_bad, "elapsed_s": el_bad})
    # new (rotated) token works: connect real client a-new
    p_a_new = start_client(tag, t1, token_rot, "a-new", ca)
    wait_clients(s, iid, 1, 10)
    rr, _ = proxy_get(p1, "/ok?x=1")
    check("A_rotated token new client serves /ok 200 (same instance still running)", rr["status"] == 200 and rr["body"] == b"T137-TARGET-OK:GET:/ok", {"status": rr["status"]})
    ensure("A_rotated token new client proxy /ok 200", rr["status"] == 200, {"status": rr["status"]})

    # ---------------- second instance (for graceful shutdown with 2 running instances)
    p2, t2 = free_port(), free_port()
    r = create_inst(s, "t147-a-two", p2, t2, tport_http, ipWhitelist=[])
    ensure("A_create second instance 201", r["status"] == 201, {"status": r["status"]})
    iid2 = jbody(r)["id"]; token2 = jbody(r)["tunnelToken"]; SECRETS.append(token2)
    r = api(s, "POST", f"/api/instances/{iid2}/start")
    ensure("A_start second instance 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    p_a_two = start_client(tag, t2, token2, "a-two", ca)
    wait_clients(s, iid2, 1, 10)
    rr, _ = proxy_get(p2, "/ok")
    ensure("A_second instance proxy /ok 200", rr["status"] == 200, {"status": rr["status"]})

    # ---------------- F-122-01: bans.json reload record_count / reason (success / invalid / deleted), three channels + audit
    bans_path = TMP / tag / "bans.json"
    now = datetime.now(timezone.utc); now_text = now.strftime("%Y-%m-%dT%H:%M:%S.") + "%03dZ" % (now.microsecond // 1000)
    valid = {"version": 1, "updatedAt": now_text, "records": [{"ip": "10.99.0.9", "failedCount": 1, "permanent": True, "bannedUntil": None, "updatedAt": now_text}]}
    bans_path.write_text(json.dumps(valid, ensure_ascii=False), encoding="utf-8")
    rec_bans_ok = api_find(s, lambda x: x.get("module") == "auth" and x.get("level") == "info" and x.get("message") == "bans.json 外部修改已热加载生效" and x.get("record_count") == 1, 10, "bans reload success log")
    ensure("A_bans reload success record: module=auth info record_count=1 no reason", rec_bans_ok.get("record_count") == 1 and "reason" not in rec_bans_ok, {k: rec_bans_ok.get(k) for k in ("module", "level", "message", "record_count", "reason")})
    assert_three(s, tag, rec_bans_ok, "A_bans_reload_ok")
    rec_aud_b = api_find_audit(s, lambda e: e.get("action") == "bans.reload" and e.get("result") == "success" and (e.get("detail") or {}).get("recordCount") == 1, 6, "audit bans.reload success")
    check("A_audit bans.reload success: actor=system sourceIp=system target=bans detail.recordCount=1", rec_aud_b.get("actor") == "system" and rec_aud_b.get("sourceIp") == "system" and rec_aud_b.get("target") == "bans" and (rec_aud_b.get("detail") or {}).get("recordCount") == 1, {"actor": rec_aud_b.get("actor"), "sourceIp": rec_aud_b.get("sourceIp"), "detail": rec_aud_b.get("detail")})
    bans_path.write_text("{not-json", encoding="utf-8")
    rec_bans_bad = api_find(s, lambda x: x.get("module") == "auth" and x.get("level") == "warn" and (x.get("message") or "").startswith("bans.json 非法"), 10, "bans reload invalid log")
    rtext = rec_bans_bad.get("reason")
    ensure("A_bans invalid record: module=auth warn reason non-empty, no record_count", isinstance(rtext, str) and len(rtext) > 0 and "record_count" not in rec_bans_bad, {k: rec_bans_bad.get(k) for k in ("module", "level", "message", "reason", "record_count")})
    assert_three(s, tag, rec_bans_bad, "A_bans_reload_invalid")
    rec_aud_bf = api_find_audit(s, lambda e: e.get("action") == "bans.reload" and e.get("result") == "failure", 6, "audit bans.reload failure")
    check("A_audit bans.reload failure: actor=system target=bans detail.reason non-empty", rec_aud_bf.get("actor") == "system" and rec_aud_bf.get("target") == "bans" and bool((rec_aud_bf.get("detail") or {}).get("reason")), {"detail": rec_aud_bf.get("detail")})
    bans_path.unlink()
    rec_bans_del = api_find(s, lambda x: x.get("module") == "auth" and x.get("level") == "info" and (x.get("message") or "").startswith("bans.json 被删除") and x.get("record_count") == 0, 10, "bans deleted log")
    ensure("A_bans deleted record: module=auth info record_count=0 no reason", rec_bans_del.get("record_count") == 0 and "reason" not in rec_bans_del, {k: rec_bans_del.get(k) for k in ("module", "level", "message", "record_count", "reason")})
    assert_three(s, tag, rec_bans_del, "A_bans_deleted")

    # ---------------- Graceful real CTRL_C_EVENT with 2 running instances + in-flight /slow request
    insts_before = json.loads((TMP / tag / "instances.json").read_text(encoding="utf-8"))
    desired_before = {x.get("id") or x.get("name"): x.get("desiredState") for x in insts_before.get("instances", [])}
    OBS["instances_json_before_shutdown"] = [{"name": x.get("name"), "desiredState": x.get("desiredState")} for x in insts_before.get("instances", [])]
    ensure("A_instances.json before shutdown: main+two desiredState running", all(x.get("desiredState") == "running" for x in insts_before.get("instances", [])) and len(insts_before.get("instances", [])) == 2, OBS["instances_json_before_shutdown"])
    ensure("A_connectedClients before shutdown: a-new on main, a-two on two", inst_view(s, iid)["status"]["connectedClients"] == 1 and inst_view(s, iid2)["status"]["connectedClients"] == 1, {"main": inst_view(s, iid)["status"]["connectedClients"], "two": inst_view(s, iid2)["status"]["connectedClients"]})
    # snapshot API-visible logs/audit BEFORE shutdown (API is gone after CTRL_C_EVENT): kept for final secret scan
    api_logs_before_shutdown = json.dumps(api_logs(s, 500), ensure_ascii=False)
    api_audit_before_shutdown = json.dumps(api_audit(s, "", 500), ensure_ascii=False)
    OBS["A_api_log_items_before_shutdown"] = len(json.loads(api_logs_before_shutdown))
    OBS["A_api_audit_items_before_shutdown"] = len(json.loads(api_audit_before_shutdown))
    stop_audit_before = max([e["id"] for e in audit_rows(tag) if e.get("action") == "instance.stop" and e.get("result") == "success"] or [0])
    holder = {}

    def slow_req():
        holder["resp"], holder["elapsed"] = proxy_get(p1, "/slow?ms=1500", timeout=30)

    th = threading.Thread(target=slow_req, daemon=True); th.start()
    wait_until(lambda: any(q.get("path") == "/slow" for q in list(HTTP_T.requests)), 5, "in-flight /slow reached target")
    time.sleep(0.15)
    t0 = time.monotonic(); sig = ctrl_c(tag); rc, _ = wait_exit(SERVERS[tag]["p"], 25); el_shutdown = round(time.monotonic() - t0, 3)
    OBS["shutdown"] = {"signal": sig, "exit": rc, "elapsed_s": el_shutdown}
    ensure("A_graceful CTRL_C_EVENT: server exit 0 within budget (<=15s)", sig.get("rc") == 0 and "ok=True" in sig.get("stdout", "") and rc == 0 and el_shutdown <= 15.0, OBS["shutdown"])
    th.join(timeout=15)
    check("A_graceful in-flight /slow response completes 200 after CTRL_C", th.is_alive() is False and holder.get("resp", {}).get("status") == 200 and holder.get("resp", {}).get("body") == b"T137-TARGET-OK:GET:/slow", {"status": holder.get("resp", {}).get("status"), "body": (holder.get("resp", {}).get("body") or b"")[:60].decode("utf-8", "replace"), "elapsed_s": holder.get("elapsed")})
    close_server_handles(tag)
    time.sleep(0.4)
    insts_after = json.loads((TMP / tag / "instances.json").read_text(encoding="utf-8"))
    OBS["instances_json_after_shutdown"] = [{"name": x.get("name"), "desiredState": x.get("desiredState")} for x in insts_after.get("instances", [])]
    ensure("A_graceful: instances.json desiredState all stopped for main+two", len(insts_after.get("instances", [])) == 2 and all(x.get("desiredState") == "stopped" for x in insts_after.get("instances", [])), OBS["instances_json_after_shutdown"])
    new_stops = [e for e in audit_rows(tag) if e.get("action") == "instance.stop" and e.get("result") == "success" and e.get("id", 0) > stop_audit_before]
    stopped_targets = {e.get("target") for e in new_stops}
    ensure("A_graceful: audit instance.stop success rows persisted for both instances", f"instance:{iid}" in stopped_targets and f"instance:{iid2}" in stopped_targets, {"stop_targets": sorted(stopped_targets), "count": len(new_stops)})
    ports = {"admin": port_bindable(ADMIN_PORT), "main_proxy": port_bindable(p1), "main_tunnel": port_bindable(t1), "two_proxy": port_bindable(p2), "two_tunnel": port_bindable(t2)}
    ensure("A_graceful: admin/proxy/tunnel ports released (bindable)", all(ports.values()), ports)
    ensure("A_graceful: server process gone (no residual)", SERVERS[tag]["p"].poll() is not None, {"poll": SERVERS[tag]["p"].poll()})
    # shutdown logs: 'httpx-server 已关闭' fields in stdout + JSONL (API no longer reachable after exit)
    file_rows_after = file_rows(tag)
    rec_closed = None
    for row in file_rows_after:
        if row.get("module") == "startup" and row.get("message") == "httpx-server 已关闭":
            rec_closed = row
    ensure("A_shutdown log record exists in server.log (module=startup 'httpx-server 已关闭')", rec_closed is not None, {"found": rec_closed is not None})
    ensure("A_shutdown log fields: version=0.1.0 + data_dir/static_dir/admin_bind/admin_port/local_addr",
           rec_closed.get("version") == "0.1.0" and norm(rec_closed.get("data_dir")) == norm(data_dir_s) and norm(rec_closed.get("static_dir")).endswith(norm("web\\out"))
           and rec_closed.get("admin_bind") == "127.0.0.1" and rec_closed.get("admin_port") == ADMIN_PORT and rec_closed.get("local_addr") == f"127.0.0.1:{ADMIN_PORT}",
           {k: rec_closed.get(k) for k in ("module", "level", "version", "data_dir", "static_dir", "admin_bind", "admin_port", "local_addr")})
    txt = stdout_text(tag)
    frag = expected_stdout_fragment(rec_closed)
    ensure("A_shutdown log stdout canonical line with same fields", frag in txt, {"fragment": frag[:300]})
    ensure("A_shutdown stdout has signal + parallel shutdown completion lines", " startup: 收到退出信号，开始优雅关闭" in txt and " startup: 实例并行关闭阶段完成" in txt, {"signal_line": " startup: 收到退出信号，开始优雅关闭" in txt, "parallel_line": " startup: 实例并行关闭阶段完成" in txt})
    rows_sig = [r for r in file_rows_after if r.get("module") == "startup" and r.get("message") == "收到退出信号，开始优雅关闭"]
    check("A_shutdown JSONL has '收到退出信号，开始优雅关闭' (module=startup)", len(rows_sig) >= 1, {"rows": len(rows_sig)})

    # ---------------- final secret scans (stdout/server.log/audit log; API logs captured before shutdown)
    SECRETS.extend(["wrong-token-0000000000000000000000000000", "wrong-password-t147"])
    scan_no_secrets("A_three-channel", {"stdout": stdout_text(tag), "server.log": file_text(tag), "api.logs(before shutdown)": api_logs_before_shutdown}, list(dict.fromkeys(SECRETS)))
    scan_no_secrets("A_audit", {"audit.jsonl": audit_text(tag), "api.audit(before shutdown)": api_audit_before_shutdown}, list(dict.fromkeys(SECRETS)))
    check("A_stdout canonical modules only (no raw target names like 'httpx_server::bootstrap:' or 'INFO proxy: proxy access')",
          (" httpx_server::" not in stdout_text(tag)) and (" INFO proxy: proxy access " not in stdout_text(tag)) and (" INFO proxy: tunnel " not in stdout_text(tag)),
          {"raw_bootstrap_target": " httpx_server::" in stdout_text(tag), "raw_proxy_access": " INFO proxy: proxy access " in stdout_text(tag)})
    OBS["A_stdout_bytes"] = len(stdout_text(tag).encode("utf-8")); OBS["A_file_rows"] = len(file_rows_after)
    log("=== RUN A DONE ===")


def api_find_audit(session, pred, timeout=6.0, what="audit record"):
    def attempt():
        for e in api_audit(session):
            if pred(e):
                return e
        return None
    return wait_until(attempt, timeout, what)


# ============================================================================= RUN B
def ts_parse(text: str) -> datetime:
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


def ts_fmt(dt: datetime) -> str:
    dt = dt.astimezone(timezone.utc)
    return dt.strftime("%Y-%m-%dT%H:%M:%S.") + "%03dZ" % (dt.microsecond // 1000)


def ts_shift(text: str, ms: int) -> str:
    return ts_fmt(ts_parse(text) + timedelta(milliseconds=ms))


def run_audit_metrics():
    tag = "B"
    log("=== RUN B audit-metrics: start server B ===")
    ready_s = start_server(tag)
    OBS["runs"]["B"] = {"ready_s": ready_s}
    s = login(ADMIN_PORT)
    ensure("B_admin login 200", s["resp"]["status"] == 200 and s["cookie"] and s["csrf"], {"status": s["resp"]["status"]})
    SECRETS.append(PASSWORD); SECRETS.append(s["cookie"].split("=", 1)[1] if "=" in s["cookie"] else ""); SECRETS.append(s["csrf"] or "")
    time.sleep(0.35)

    # ---------------- D03 failed start audit (errorCode + readable reason) in API and audit.jsonl
    occ, occ_port = dual_stack_listener()
    pp, tp = free_port(), free_port()
    r = create_inst(s, "qa-d03-fail-start", pp, occ_port, free_port())
    ensure("B_D03 create instance with occupied tunnelPort 201", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    inst = jbody(r); iid = inst["id"]; tref = "instance:" + iid
    try:
        r = api(s, "POST", f"/api/instances/{iid}/start")
        ensure("B_D03 start occupied -> 409 PORT_IN_USE", r["status"] == 409 and err_code(r) == "PORT_IN_USE", {"status": r["status"], "code": err_code(r)})
        st_audit = api_audit(s, "action=instance.start")
        evs = [e for e in st_audit if e.get("target") == tref]
        ensure("B_D03 exactly one instance.start failure audit event", len(evs) == 1 and evs[0]["result"] == "failure" and evs[0]["actor"] == "admin", {"events": evs})
        ev = evs[0]; detail = ev.get("detail") or {}
        reason = detail.get("reason") or detail.get("message") or detail.get("error")
        ensure("B_D03 audit failure detail: errorCode=PORT_IN_USE field=tunnelPort name=qa-d03-fail-start + readable reason",
               detail.get("errorCode") == "PORT_IN_USE" and detail.get("field") == "tunnelPort" and detail.get("name") == "qa-d03-fail-start" and isinstance(reason, str) and len(reason) > 0,
               {"detail": detail})
        serialized = json.dumps(ev, ensure_ascii=False)
        forbidden_hits = [f for f in ("panicked at", ".rs:", "Traceback", "RUST_BACKTRACE", "PRIVATE KEY", PASSWORD) if f in serialized]
        ensure("B_D03 audit failure serialization free of stack/paths/password", not forbidden_hits, {"hits": forbidden_hits})
        file_ev = [x for x in audit_rows(tag) if x.get("id") == ev["id"]]
        fdetail = (file_ev[0].get("detail") if file_ev else {}) or {}
        ensure("B_D03 audit.jsonl row matches: result=failure errorCode=PORT_IN_USE field=tunnelPort same reason",
               len(file_ev) == 1 and file_ev[0].get("result") == "failure" and fdetail.get("errorCode") == "PORT_IN_USE" and fdetail.get("field") == "tunnelPort" and fdetail.get("reason") == detail.get("reason"),
               {"file_detail": fdetail})
        OBS["D03"] = {"id": ev["id"], "detail": detail}
    finally:
        occ.close()
    r = api(s, "POST", f"/api/instances/{iid}/start")
    ensure("B_D03 after release: retry start 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    evs2 = [e for e in api_audit(s, "action=instance.start") if e.get("target") == tref]
    ensure("B_D03 success audit detail is exactly {name}; failure audit kept", len(evs2) == 2 and evs2[0]["result"] == "success" and evs2[0]["detail"] == {"name": "qa-d03-fail-start"} and evs2[1]["result"] == "failure" and isinstance((evs2[1].get("detail") or {}).get("reason"), str), {"events": evs2})
    r = api(s, "POST", f"/api/instances/{iid}/stop")
    ensure("B_D03 stop 200", r["status"] == 200 and jbody(r)["status"]["state"] == "stopped", {"status": r["status"]})
    stop_evs = [e for e in api_audit(s, "action=instance.stop") if e.get("target") == tref]
    ensure("B_D03 stop success audit detail exactly {name}", len(stop_evs) == 1 and stop_evs[0]["detail"] == {"name": "qa-d03-fail-start"}, {"events": stop_evs})
    r = api(s, "DELETE", f"/api/instances/{iid}")
    ensure("B_D03 delete 204", r["status"] == 204, {"status": r["status"]})

    # ---------------- D02 token audit: PATCH tunnelToken -> update changed + rotate rotated:true, explicit rotate only rotate
    _, tport_http = start_http_target()
    pp, tp = free_port(), free_port()
    r = create_inst(s, "t147-b-main", pp, tp, tport_http)
    ensure("B_D02 create main instance 201", r["status"] == 201, {"status": r["status"]})
    inst = jbody(r); iid = inst["id"]; token0 = inst["tunnelToken"]; tref = "instance:" + iid; SECRETS.append(token0)
    r = api(s, "POST", f"/api/instances/{iid}/start")
    ensure("B_D02 start 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    since0 = inst_view(s, iid)["status"]["since"]
    ca = find_ca(tag)
    p_old = start_client(tag, tp, token0, "b-old", ca)
    wait_clients(s, iid, 1, 10)
    patched_token = "t147-PatchToken-0123456789abcdef_ABCDEFG"; SECRETS.append(patched_token)
    before_id = max_audit_id(s)
    t0 = time.monotonic()
    r = api(s, "PATCH", f"/api/instances/{iid}", {"tunnelToken": patched_token})
    ensure("B_D02 PATCH tunnelToken 200 new token, state running/since unchanged", r["status"] == 200 and jbody(r)["tunnelToken"] == patched_token and jbody(r)["status"]["state"] == "running" and jbody(r)["status"]["since"] == since0, {"status": r["status"], "state": (jbody(r) or {}).get("status", {}).get("state")})
    rc_old, el_old = wait_client_exit(p_old, 4.0)
    wait_view(s, iid, lambda v: v["status"]["connectedClients"] == 0, 4.0, "connectedClients=0 after token PATCH")
    el_patch_disc = round(time.monotonic() - t0, 3)
    ensure("B_D02 old client disconnected by PATCH tunnelToken <=2.2s", rc_old is not None and el_patch_disc <= 2.2, {"exit": rc_old, "elapsed_s": el_patch_disc})
    evs = new_audit_events(s, before_id, tref)
    ensure("B_D02 PATCH tunnelToken produces exactly two audit events: instance.update then instance.token.rotate",
           [e["action"] for e in evs] == ["instance.update", "instance.token.rotate"] and all(e["result"] == "success" for e in evs), {"events": [{"id": e["id"], "action": e["action"], "detail": e.get("detail")} for e in evs]})
    upd, rot = evs[0], evs[1]
    ensure("B_D02 update first: detail.changedFields == ['tunnelToken'] (no token value)", (upd.get("detail") or {}).get("changedFields") == ["tunnelToken"], {"detail": upd.get("detail")})
    ensure("B_D02 rotate second: detail.rotated is True (no token value)", (rot.get("detail") or {}).get("rotated") is True and set((rot.get("detail") or {}).keys()) == {"rotated"}, {"detail": rot.get("detail")})
    ensure("B_D02 audit ordering by id: update.id < rotate.id", upd["id"] < rot["id"], {"update_id": upd["id"], "rotate_id": rot["id"]})
    audit_api_text = api(s, "GET", "/api/audit?limit=500")["body"].decode("utf-8", "replace")
    audit_file_txt = audit_text(tag)
    ensure("B_D02 audit API JSON + audit.jsonl contain NO plaintext old/new token", token0 not in audit_api_text and patched_token not in audit_api_text and token0 not in audit_file_txt and patched_token not in audit_file_txt, {"old_in_api": token0 in audit_api_text, "new_in_api": patched_token in audit_api_text, "old_in_file": token0 in audit_file_txt, "new_in_file": patched_token in audit_file_txt})
    logs_api_text = json.dumps(api_logs(s, 500), ensure_ascii=False)
    ensure("B_D02 logs API/stdout/server.log contain NO plaintext old/new token", token0 not in logs_api_text and patched_token not in logs_api_text and patched_token not in stdout_text(tag) and patched_token not in file_text(tag), {"new_in_api_logs": patched_token in logs_api_text})
    # old token rejected; new token works
    p_oldtok = start_client(tag, tp, token0, "b-oldtok", ca)
    rc_ot, el_ot = wait_client_exit(p_oldtok, 5.0)
    check("B_D02 old token rejected after PATCH (client exits non-zero)", rc_ot is not None and rc_ot != 0, {"exit": rc_ot, "elapsed_s": el_ot})
    p_new = start_client(tag, tp, patched_token, "b-new", ca)
    wait_clients(s, iid, 1, 10)
    rr, _ = proxy_get(pp, "/ok")
    ensure("B_D02 new token works: real client connected + proxy /ok 200", rr["status"] == 200, {"status": rr["status"]})
    # explicit rotate: only one new rotate event (no update)
    before_id2 = max_audit_id(s)
    t0 = time.monotonic()
    r = api(s, "POST", f"/api/instances/{iid}/token/rotate")
    ensure("B_D02 explicit POST token/rotate 200 new token != old", r["status"] == 200 and jbody(r)["tunnelToken"] not in (patched_token, token0), {"status": r["status"]})
    token_r = jbody(r)["tunnelToken"]; SECRETS.append(token_r)
    rc_new, el_new = wait_client_exit(p_new, 4.0)
    wait_view(s, iid, lambda v: v["status"]["connectedClients"] == 0, 4.0, "connectedClients=0 after explicit rotate")
    el_rot_disc = round(time.monotonic() - t0, 3)
    ensure("B_D02 explicit rotate: old client exits and connectedClients->0 <=2.2s", rc_new is not None and el_rot_disc <= 2.2, {"exit": rc_new, "elapsed_s": el_rot_disc})
    evs2 = new_audit_events(s, before_id2, tref)
    ensure("B_D02 explicit rotate adds exactly ONE audit event: instance.token.rotate rotated:true (no update)",
           len(evs2) == 1 and evs2[0]["action"] == "instance.token.rotate" and (evs2[0].get("detail") or {}).get("rotated") is True, {"events": [{"id": e["id"], "action": e["action"], "detail": e.get("detail")} for e in evs2]})
    audit_api_text2 = api(s, "GET", "/api/audit?limit=500")["body"].decode("utf-8", "replace")
    ensure("B_D02 explicit rotate: audit API + audit.jsonl contain NO plaintext rotated token",
           token_r not in audit_api_text2 and token_r not in audit_text(tag) and token_r not in stdout_text(tag) and token_r not in file_text(tag), {"in_audit_api": token_r in audit_api_text2, "in_audit_file": token_r in audit_text(tag)})
    p_new2 = start_client(tag, tp, token_r, "b-new2", ca)
    wait_clients(s, iid, 1, 10)
    OBS["D02"] = {"patch_disconnect_s": el_patch_disc, "explicit_rotate_disconnect_s": el_rot_disc, "update_id": upd["id"], "rotate_id": rot["id"]}

    # ---------------- D04 closed from/to intervals on /api/logs and /api/audit
    logs_all = api_logs(s, 500)
    ensure("B_D04 /api/logs limit=500 non-empty", len(logs_all) > 0, {"count": len(logs_all)})
    chosen_log = logs_all[0]; T = chosen_log["ts"]
    same_log = lambda a, b: (a["seq"] == b["seq"]) if ("seq" in a and "seq" in b) else (a["ts"] == b["ts"] and a.get("module") == b.get("module") and a.get("message") == b.get("message") and a.get("instanceId") == b.get("instanceId"))

    def log_window(frm=None, to=None, limit=500):
        url = f"/api/logs?limit={limit}"
        if frm is not None:
            url += "&from=" + qv(frm)
        if to is not None:
            url += "&to=" + qv(to)
        rr = api(s, "GET", url)
        if rr["status"] != 200:
            raise RuntimeError(f"log window failed {rr['status']} {rr['body'][:120]!r}")
        return jbody(rr)["items"]

    exact = log_window(T, T)
    ensure("B_D04 logs [ts,ts] closed interval includes the boundary entry; all returned ts==T", any(same_log(x, chosen_log) for x in exact) and all(x["ts"] == T for x in exact), {"ts": T, "returned": len(exact)})
    tm, tp_ = ts_shift(T, -1), ts_shift(T, 1)
    win_ok = True; win_detail = {}
    for frm, to in ((tm, T), (T, tp_), (tm, tp_)):
        page = log_window(frm, to)
        ok = any(same_log(x, chosen_log) for x in page) and all(frm <= x["ts"] <= to for x in page)
        win_detail[f"{frm}..{to}"] = {"n": len(page), "ok": ok}
        win_ok = win_ok and ok
    ensure("B_D04 logs closed windows [ts-1ms,ts]/[ts,ts+1ms]/[ts-1ms,ts+1ms] include boundary and contain nothing outside", win_ok, win_detail)
    after = log_window(tp_, tp_); before = log_window(tm, tm)
    ensure("B_D04 logs ts-1ms and ts+1ms single-ms windows exclude the ts entry", (not any(same_log(x, chosen_log) for x in after)) and all(x["ts"] == tp_ for x in after) and (not any(same_log(x, chosen_log) for x in before)) and all(x["ts"] == tm for x in before), {"after_n": len(after), "before_n": len(before)})
    from_only = log_window(frm=T); to_only = log_window(to=T)
    ensure("B_D04 logs single-sided from=T includes + >=T; to=T includes + <=T", any(same_log(x, chosen_log) for x in from_only) and all(x["ts"] >= T for x in from_only) and any(same_log(x, chosen_log) for x in to_only) and all(x["ts"] <= T for x in to_only), {"from_n": len(from_only), "to_n": len(to_only)})
    ensure("B_D04 logs future from and far-past to windows are empty", log_window(frm=ts_shift(T, 3600000)) == [] and log_window(to=ts_shift(T, -3600000)) == [], {})
    wide = log_window(ts_shift(T, -3600000), ts_shift(T, 3600000))
    ensure("B_D04 logs wide closed window returns all logs in identical descending order", wide == logs_all, {"wide_n": len(wide), "all_n": len(logs_all)})
    limited = log_window(ts_shift(T, -3600000), ts_shift(T, 3600000), limit=2)
    ensure("B_D04 logs wide window + limit=2 keeps descending top-2", len(limited) == 2 and limited == logs_all[:2], {"n": len(limited)})
    OBS["D04_logs_ts"] = T
    # audit
    aud_all = api_audit(s, "", 500)
    ensure("B_D04 /api/audit limit=500 non-empty", len(aud_all) > 0, {"count": len(aud_all)})
    chosen_aud = aud_all[0]; cid = chosen_aud["id"]; T2 = chosen_aud["ts"]

    def audit_raw(frm=None, to=None, limit=500, cursor=None):
        url = f"/api/audit?limit={limit}"
        if frm is not None:
            url += "&from=" + qv(frm)
        if to is not None:
            url += "&to=" + qv(to)
        if cursor is not None:
            url += "&cursor=" + qv(cursor)
        rr = api(s, "GET", url)
        if rr["status"] != 200:
            raise RuntimeError(f"audit window failed {rr['status']} {rr['body'][:120]!r}")
        return jbody(rr)

    page = audit_raw(T2, T2)
    ensure("B_D04 audit [ts,ts] closed interval includes boundary event; all ts==T", cid in [e["id"] for e in page["items"]] and all(e["ts"] == T2 for e in page["items"]), {"ts": T2, "id": cid, "returned": len(page["items"])})
    tm2, tp2 = ts_shift(T2, -1), ts_shift(T2, 1)
    win_ok2 = True; win_detail2 = {}
    for frm, to in ((tm2, T2), (T2, tp2), (tm2, tp2)):
        p = audit_raw(frm, to)
        ok = cid in [e["id"] for e in p["items"]] and all(frm <= e["ts"] <= to for e in p["items"])
        win_detail2[f"{frm}..{to}"] = {"n": len(p["items"]), "ok": ok}
        win_ok2 = win_ok2 and ok
    ensure("B_D04 audit closed windows include boundary and contain nothing outside", win_ok2, win_detail2)
    p_after = audit_raw(tp2, tp2); p_before = audit_raw(tm2, tm2)
    ensure("B_D04 audit ts-1ms and ts+1ms single-ms windows exclude the ts entry", cid not in [e["id"] for e in p_after["items"]] and all(e["ts"] == tp2 for e in p_after["items"]) and cid not in [e["id"] for e in p_before["items"]] and all(e["ts"] == tm2 for e in p_before["items"]), {"after_n": len(p_after["items"]), "before_n": len(p_before["items"])})
    p_from = audit_raw(frm=T2); p_to = audit_raw(to=T2)
    ensure("B_D04 audit single-sided from=T/to=T inclusive", cid in [e["id"] for e in p_from["items"]] and all(e["ts"] >= T2 for e in p_from["items"]) and cid in [e["id"] for e in p_to["items"]] and all(e["ts"] <= T2 for e in p_to["items"]), {"from_n": len(p_from["items"]), "to_n": len(p_to["items"])})
    ensure("B_D04 audit future from and far-past to windows are empty", audit_raw(frm=ts_shift(T2, 3600000))["items"] == [] and audit_raw(to=ts_shift(T2, -3600000))["items"] == [], {})
    all_ids = [e["id"] for e in aud_all]
    bounded = audit_raw(ts_shift(T2, 3600000) if False else None, None)  # placeholder no-op
    wide_lo, wide_hi = ts_shift(T2, -3600000), ts_shift(T2, 3600000)
    b1 = audit_raw(wide_lo, wide_hi, limit=2)
    b2 = audit_raw(wide_lo, wide_hi, limit=2, cursor=b1.get("nextCursor"))
    ensure("B_D04 audit closed window + limit=2/cursor keeps descending order and paging (ids[:2], ids[2:4])",
           [e["id"] for e in b1["items"]] == all_ids[:2] and bool(b1.get("nextCursor")) and [e["id"] for e in b2["items"]] == all_ids[2:4], {"p1": [e["id"] for e in b1["items"]], "p2": [e["id"] for e in b2["items"]], "all": all_ids[:4]})
    # invalid from/to still 422 on both APIs
    bad1 = api(s, "GET", "/api/logs?from=not-a-time&limit=10"); bad2 = api(s, "GET", "/api/audit?to=not-a-time&limit=10")
    ensure("B_D04 invalid from/to still 422 VALIDATION_FAILED on logs/audit", bad1["status"] == 422 and bad2["status"] == 422 and err_code(bad1) == "VALIDATION_FAILED" and err_code(bad2) == "VALIDATION_FAILED", {"logs": bad1["status"], "audit": bad2["status"]})
    OBS["D04_audit_ts"] = T2; OBS["D04_audit_id"] = cid

    # ---------------- D05 metricsIntervalSeconds 1<->3 <=2s + cadence + metricsEnabled disable/enable counters preserved
    def snap():
        rr = api(s, "GET", "/api/metrics/snapshot")
        if rr["status"] != 200:
            raise RuntimeError(f"snapshot failed {rr['status']}")
        return jbody(rr)

    def patch_cfg(body):
        rr = api(s, "PATCH", "/api/config", body)
        if rr["status"] != 200:
            raise RuntimeError(f"PATCH config failed {rr['status']} {rr['body'][:160]!r}")
        return jbody(rr)

    def wait_snapshot(pred, timeout, what):
        t0 = time.monotonic(); last = None
        while time.monotonic() - t0 < timeout:
            last = snap()
            if pred(last):
                return round(time.monotonic() - t0, 3)
            time.sleep(0.04)
        raise TimeoutError(f"snapshot condition timeout {what} {last and {k: last.get(k) for k in ('enabled', 'ts', 'intervalSeconds')}}")

    cfg = patch_cfg({"metricsIntervalSeconds": 1})
    ensure("B_D05 PATCH metricsIntervalSeconds=1 -> values/effective 1", cfg["values"]["metricsIntervalSeconds"] == 1 and cfg["effective"]["metricsIntervalSeconds"] == 1, {"values": cfg["values"]["metricsIntervalSeconds"], "effective": cfg["effective"]["metricsIntervalSeconds"]})
    el1 = wait_snapshot(lambda x: x.get("enabled") is True and x.get("intervalSeconds") == 1, 2.0, "1s interval reported")
    ensure("B_D05 1s interval reported in snapshot within <=2s", el1 <= 2.0, {"reported_s": el1})
    ts_list = [snap()["ts"]]; started = time.monotonic()
    while len(ts_list) < 3 and time.monotonic() - started < 6.0:
        v = snap().get("ts")
        if v != ts_list[-1]:
            ts_list.append(v)
        time.sleep(0.04)
    steps = [b - a for a, b in zip(ts_list, ts_list[1:])]
    ensure("B_D05 1s cadence: 3 distinct ts values with 1<=step<=2s", len(ts_list) >= 3 and all(1 <= s_ <= 2 for s_ in steps), {"ts": ts_list, "steps": steps})
    cfg = patch_cfg({"metricsIntervalSeconds": 3})
    ensure("B_D05 PATCH metricsIntervalSeconds=3 -> values/effective 3", cfg["values"]["metricsIntervalSeconds"] == 3 and cfg["effective"]["metricsIntervalSeconds"] == 3, {})
    el13 = wait_snapshot(lambda x: x.get("intervalSeconds") == 3, 2.0, "1->3 intervalSeconds=3")
    ensure("B_D05 1->3: snapshot intervalSeconds=3 within <=2s", el13 <= 2.0, {"reported_s": el13})
    ts_before = snap()["ts"]; tick_el = wait_snapshot(lambda x: x.get("ts") > ts_before, 4.6, "3s cadence next tick")
    ensure("B_D05 1->3: next tick follows new ~3s cadence (2.4s..4.6s)", 2.4 <= tick_el <= 4.6 and snap()["intervalSeconds"] == 3, {"next_tick_s": tick_el, "interval_after_tick": snap()["intervalSeconds"]})
    cfg = patch_cfg({"metricsIntervalSeconds": 1})
    el31 = wait_snapshot(lambda x: x.get("intervalSeconds") == 1, 2.0, "3->1 intervalSeconds=1")
    ensure("B_D05 3->1: snapshot intervalSeconds=1 within <=2s", el31 <= 2.0, {"reported_s": el31})
    ts_before = snap()["ts"]; tick_el2 = wait_snapshot(lambda x: x.get("ts") > ts_before, 2.5, "1s cadence next tick")
    ensure("B_D05 3->1: next tick follows new ~1s cadence (0.5s..2.5s)", 0.5 <= tick_el2 <= 2.5, {"next_tick_s": tick_el2})
    # traffic so counters are non-trivial before disable/enable
    for i in range(3):
        rr, _ = proxy_get(pp, "/ok?traffic=%d" % i)
        time.sleep(0.05)
    reqs_before = 0
    t0 = time.monotonic()
    while time.monotonic() - t0 < 4.0:
        before = snap()
        reqs_before = (before.get("totals") or {}).get("http.requests", 0)
        if reqs_before >= 3:
            break
        time.sleep(0.1)
    ensure("B_D05 proxy traffic accounted in totals.http.requests before disable (>=3)", reqs_before >= 3, {"http_requests": reqs_before, "totals_keys": sorted((before.get("totals") or {}).keys())[:12]})
    patch_cfg({"metricsEnabled": False})
    disable_el = wait_snapshot(lambda x: x.get("enabled") is False and set(x.keys()) == {"enabled", "ts"}, 2.0, "disable form")
    ensure("B_D05 metricsEnabled=false -> reduced {enabled:false, ts} snapshot within <=2s", disable_el <= 2.0, {"disable_s": disable_el})
    time.sleep(1.2)
    cfg = patch_cfg({"metricsEnabled": True})
    enable_el = wait_snapshot(lambda x: x.get("enabled") is True and isinstance(x.get("totals"), dict) and x.get("intervalSeconds") == 1, 2.0, "re-enable full form")
    after = snap()
    reqs_after = (after.get("totals") or {}).get("http.requests", 0)
    ensure("B_D05 metricsEnabled=true -> full snapshot with intervalSeconds=1 within <=2s and counters preserved (http.requests unchanged)",
           enable_el <= 2.0 and reqs_after == reqs_before, {"enable_s": enable_el, "before": reqs_before, "after": reqs_after, "intervalSeconds": after.get("intervalSeconds")})
    OBS["D05"] = {"interval1_s": el1, "interval1_to_3_s": el13, "next_tick_3s_s": tick_el, "interval3_to_1_s": el31, "next_tick_1s_s": tick_el2, "disable_s": disable_el, "reenable_s": enable_el, "http_requests_preserved": reqs_after}
    SECRETS.extend([patched_token, token_r])
    api_text = json.dumps(api_logs(s, 500), ensure_ascii=False); audit_api_text = json.dumps(api_audit(s, "", 500), ensure_ascii=False)
    scan_no_secrets("B_three-channel", {"stdout": stdout_text(tag), "server.log": file_text(tag), "api.logs": api_text}, list(dict.fromkeys(SECRETS)))
    scan_no_secrets("B_audit", {"audit.jsonl": audit_text(tag), "api.audit": audit_api_text}, list(dict.fromkeys(SECRETS)))
    log("=== RUN B DONE ===")


# ============================================================================= RUN C
def run_proxy():
    tag = "C"
    log("=== RUN C proxy: start server C ===")
    ready_s = start_server(tag)
    OBS["runs"]["C"] = {"ready_s": ready_s}
    s = login(ADMIN_PORT)
    ensure("C_admin login 200", s["resp"]["status"] == 200 and s["cookie"] and s["csrf"], {"status": s["resp"]["status"]})
    SECRETS.append(PASSWORD); SECRETS.append(s["cookie"].split("=", 1)[1] if "=" in s["cookie"] else ""); SECRETS.append(s["csrf"] or "")
    time.sleep(0.35)
    _, tport_http = start_http_target()
    ca = find_ca(tag); key = find_key(tag)
    _, tport_https = start_https_target(ca, key)
    plain_port = start_silent_plaintext()
    global REFUSE_SOCK
    REFUSE_SOCK = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    REFUSE_SOCK.bind(("127.0.0.1", 0)); refuse_port = REFUSE_SOCK.getsockname()[1]; USED_PORTS.add(refuse_port)
    OBS["targets"] = {"http": tport_http, "https": tport_https, "silent_plaintext": plain_port, "refused": refuse_port}

    # ---------------- QA-PROXY-02 (a): https target -> silent plaintext port, 1000ms budget -> 502 BAD_GATEWAY ~1s, 0 target HTTP
    pp, tp = free_port(), free_port()
    r = create_inst(s, "t147-c-plaintext", pp, tp, plain_port, targetScheme="https", targetTlsInsecure=True, targetConnectTimeoutMs=1000, targetResponseHeaderTimeoutMs=3000)
    ensure("C_QA-PROXY-02 create plaintext-probe instance 201", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    inst = jbody(r); iid = inst["id"]; tok = inst["tunnelToken"]; SECRETS.append(tok)
    r = api(s, "POST", f"/api/instances/{iid}/start"); ensure("C_QA-PROXY-02 start plaintext instance 200", r["status"] == 200, {"status": r["status"]})
    p_plain = start_client(tag, tp, tok, "c-plain", ca); wait_clients(s, iid, 1, 10)
    rr, el = proxy_get(pp, "/plaintext-probe?x=1", timeout=15)
    ensure("C_QA-PROXY-02 https->silent plaintext: 502 BAD_GATEWAY (not 504) with ~1000ms budget",
           rr["status"] == 502 and err_code(rr) == "BAD_GATEWAY" and 0.8 <= el <= 4.0, {"status": rr["status"], "code": err_code(rr), "elapsed_s": el, "body": rr["body"][:160].decode("utf-8", "replace")})
    ensure("C_QA-PROXY-02 plaintext target received 0 HTTP requests but observed TLS ClientHello bytes; instance still running/connected",
           PLAIN_STATE["http_requests"] == 0 and PLAIN_STATE["accepts"] >= 1 and PLAIN_STATE["bytes"] > 0 and inst_view(s, iid)["status"]["state"] == "running" and inst_view(s, iid)["status"]["connectedClients"] == 1 and p_plain.poll() is None,
           {"plain_state": dict(PLAIN_STATE), "view": inst_view(s, iid)["status"]})
    OBS["QA_PROXY_02_https_to_plaintext"] = {"status": rr["status"], "code": err_code(rr), "elapsed_s": el, "target": dict(PLAIN_STATE)}
    r = api(s, "POST", f"/api/instances/{iid}/stop"); ensure("C_QA-PROXY-02 stop plaintext instance 200", r["status"] == 200, {"status": r["status"]})
    terminate_proc(p_plain)

    # ---------------- QA-PROXY-02 (b): TCP refused -> 502 quickly
    pp, tp = free_port(), free_port()
    r = create_inst(s, "t147-c-refused", pp, tp, refuse_port, targetConnectTimeoutMs=8000, targetResponseHeaderTimeoutMs=3000)
    ensure("C_QA-PROXY-02 create refused instance 201", r["status"] == 201, {"status": r["status"]})
    inst = jbody(r); iid = inst["id"]; tok = inst["tunnelToken"]; SECRETS.append(tok)
    r = api(s, "POST", f"/api/instances/{iid}/start"); ensure("C_QA-PROXY-02 start refused instance 200", r["status"] == 200, {"status": r["status"]})
    p_ref = start_client(tag, tp, tok, "c-refused", ca); wait_clients(s, iid, 1, 10)
    rr, el = proxy_get(pp, "/refused-probe", timeout=20)
    ensure("C_QA-PROXY-02 TCP refused: 502 BAD_GATEWAY quickly (before large connect budget)",
           rr["status"] == 502 and err_code(rr) == "BAD_GATEWAY" and el < 6.0, {"status": rr["status"], "code": err_code(rr), "elapsed_s": el})
    OBS["QA_PROXY_02_refused"] = {"status": rr["status"], "code": err_code(rr), "elapsed_s": el}
    r = api(s, "POST", f"/api/instances/{iid}/stop"); ensure("C_QA-PROXY-02 stop refused instance 200", r["status"] == 200, {"status": r["status"]})
    terminate_proc(p_ref)

    # ---------------- QA-PROXY-02 (c): TCP blackhole (192.0.2.1:81) short connect timeout -> 504 GATEWAY_TIMEOUT (or OS-immediate 502 condition)
    pp, tp = free_port(), free_port()
    r = create_inst(s, "t147-c-blackhole", pp, tp, 81, targetHost="192.0.2.1", targetConnectTimeoutMs=500, targetResponseHeaderTimeoutMs=3000)
    ensure("C_QA-PROXY-02 create blackhole instance 201", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    inst = jbody(r); iid = inst["id"]; tok = inst["tunnelToken"]; SECRETS.append(tok)
    r = api(s, "POST", f"/api/instances/{iid}/start"); ensure("C_QA-PROXY-02 start blackhole instance 200", r["status"] == 200, {"status": r["status"]})
    p_bh = start_client(tag, tp, tok, "c-blackhole", ca); wait_clients(s, iid, 1, 10)
    rr, el = proxy_get(pp, "/blackhole-probe", timeout=10)
    if rr["status"] == 504 and err_code(rr) == "GATEWAY_TIMEOUT" and 0.3 <= el <= 3.0:
        check("C_QA-PROXY-02 TCP blackhole 192.0.2.1:81 with 500ms connect timeout -> 504 GATEWAY_TIMEOUT ~0.5s", True, {"status": rr["status"], "code": err_code(rr), "elapsed_s": el})
        OBS["QA_PROXY_02_tcp_blackhole"] = {"status": 504, "code": "GATEWAY_TIMEOUT", "elapsed_s": el, "condition": None}
    elif rr["status"] == 502 and err_code(rr) == "BAD_GATEWAY" and el < 1.5:
        check("C_QA-PROXY-02 TCP blackhole -> OS-immediate unreachable 502 BAD_GATEWAY (documented condition; 504 not exercised on this host)", True, {"status": rr["status"], "code": err_code(rr), "elapsed_s": el, "condition": "os_immediate_unreachable"})
        OBS["QA_PROXY_02_tcp_blackhole"] = {"status": 502, "code": "BAD_GATEWAY", "elapsed_s": el, "condition": "os_immediate_unreachable_502"}
    else:
        ensure("C_QA-PROXY-02 TCP blackhole -> 504 GATEWAY_TIMEOUT near 500ms (or OS-immediate 502 condition)", False, {"status": rr["status"], "code": err_code(rr), "elapsed_s": el, "body": rr["body"][:160].decode("utf-8", "replace")})
    ensure("C_QA-PROXY-02 blackhole client still alive after 504/502", p_bh.poll() is None, {"poll": p_bh.poll()})
    r = api(s, "POST", f"/api/instances/{iid}/stop"); ensure("C_QA-PROXY-02 stop blackhole instance 200", r["status"] == 200, {"status": r["status"]})
    terminate_proc(p_bh)

    # ---------------- QA-PROXY-01 main instance (HTTPS self-signed target, two existing real release clients)
    pp, tp = free_port(), free_port()
    r = create_inst(s, "t147-c-hot", pp, tp, tport_https, targetScheme="https", ipWhitelist=[], compressionLevel=12, maxRequestBodyBytes=1024,
                    maxConcurrentRequests=1024, heartbeatIntervalSeconds=30, targetConnectTimeoutMs=1000, targetResponseHeaderTimeoutMs=5000, targetTlsInsecure=False)
    ensure("C_QA-PROXY-01 create hot instance 201", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    inst = jbody(r); iid = inst["id"]; token = inst["tunnelToken"]; tref = "instance:" + iid; SECRETS.append(token)
    r = api(s, "POST", f"/api/instances/{iid}/start"); ensure("C_QA-PROXY-01 start 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    view = inst_view(s, iid); since0 = view["status"]["since"]
    ensure("C_QA-PROXY-01 running: desiredState running, token unchanged", view["desiredState"] == "running" and view["tunnelToken"] == token, {"desiredState": view["desiredState"]})
    p1 = start_client(tag, tp, token, "c-hot-a", ca); p2 = start_client(tag, tp, token, "c-hot-b", ca); procs = [p1, p2]
    wait_clients(s, iid, 2, 10)
    rr, el = proxy_get(pp, "/ok")
    ensure("C_QA-PROXY-01 strict self-signed target: same clients get 502 BAD_GATEWAY and stay connected (2)",
           rr["status"] == 502 and err_code(rr) == "BAD_GATEWAY" and inst_view(s, iid)["status"]["connectedClients"] == 2, {"status": rr["status"], "code": err_code(rr), "elapsed_s": el})
    closed_base = closed_log_count(s); closed_seen = closed_base

    def trigger_patch(patch_body, label, expect_fields):
        nonlocal closed_seen
        before = max_audit_id(s); t0 = time.monotonic()
        rr = api(s, "PATCH", f"/api/instances/{iid}", patch_body)
        if rr["status"] != 200:
            raise RuntimeError(f"trigger PATCH {label} failed {rr['status']} {rr['body'][:200]!r}")
        patched = jbody(rr)
        ensure(f"C_QA-PROXY-01 trigger [{label}] PATCH 200: token/since/desiredState unchanged, state running",
               patched["tunnelToken"] == token and patched["status"]["state"] == "running" and patched["status"]["since"] == since0 and patched["desiredState"] == "running",
               {"label": label, "changedFields": (new_audit_events(s, before, tref) or [{}])[0].get("detail")})
        immediate = inst_view(s, iid)["status"]["connectedClients"]
        ensure(f"C_QA-PROXY-01 trigger [{label}] immediately closes existing tunnel clients (connectedClients==0 right after PATCH)", immediate == 0, {"label": label, "immediate_connected": immediate})
        wait_clients(s, iid, 2, 4.0)
        el_reconnect = round(time.monotonic() - t0, 3)
        alive = all(p.poll() is None for p in procs)
        cur = inst_view(s, iid)
        ensure(f"C_QA-PROXY-01 trigger [{label}] both existing client processes auto-reconnect within <=2.2s; state/since/token unchanged",
               el_reconnect <= 2.2 and alive and cur["status"]["connectedClients"] == 2 and cur["status"]["state"] == "running" and cur["status"]["since"] == since0 and cur["tunnelToken"] == token and cur["desiredState"] == "running",
               {"label": label, "reconnect_s": el_reconnect, "clients_alive": alive})
        evs = new_audit_events(s, before, tref)
        ensure(f"C_QA-PROXY-01 trigger [{label}] audit: exactly one instance.update success with changedFields={sorted(expect_fields)}",
               len(evs) == 1 and evs[0]["action"] == "instance.update" and evs[0]["result"] == "success" and set((evs[0].get("detail") or {}).get("changedFields") or []) == set(expect_fields),
               {"label": label, "events": [(e["action"], e.get("detail")) for e in evs]})
        cnt = closed_log_count(s)
        ensure(f"C_QA-PROXY-01 trigger [{label}] exactly one close_all_clients log per trigger", cnt == closed_seen + 1, {"label": label, "closed_before": closed_seen, "closed_now": cnt})
        closed_seen = cnt
        return el_reconnect

    def expect_no_reconnect(patch_body, label, expect_fields):
        nonlocal closed_seen
        before = max_audit_id(s)
        rr = api(s, "PATCH", f"/api/instances/{iid}", patch_body)
        if rr["status"] != 200:
            raise RuntimeError(f"negative PATCH {label} failed {rr['status']} {rr['body'][:200]!r}")
        patched = jbody(rr)
        ensure(f"C_QA-PROXY-01 negative [{label}] PATCH 200: running/since/token/desiredState unchanged, connectedClients still 2",
               patched["status"]["state"] == "running" and patched["status"]["since"] == since0 and patched["status"]["connectedClients"] == 2 and patched["tunnelToken"] == token and patched["desiredState"] == "running",
               {"label": label, "status": patched["status"]})
        seen = []
        for _ in range(5):
            seen.append(inst_view(s, iid)["status"]["connectedClients"]); time.sleep(0.06)
        ensure(f"C_QA-PROXY-01 negative [{label}] NO disconnect: connectedClients stays 2 across 5 samples (~0.3s)", all(x == 2 for x in seen), {"label": label, "samples": seen})
        ensure(f"C_QA-PROXY-01 negative [{label}] no close_all_clients log", closed_log_count(s) == closed_seen, {"label": label})
        evs = new_audit_events(s, before, tref)
        if expect_fields:
            ensure(f"C_QA-PROXY-01 negative [{label}] audit: exactly one instance.update changedFields={expect_fields}",
                   len(evs) == 1 and evs[0]["action"] == "instance.update" and (evs[0].get("detail") or {}).get("changedFields") == expect_fields, {"label": label, "events": [(e["action"], e.get("detail")) for e in evs]})
        else:
            ensure(f"C_QA-PROXY-01 negative [{label}] no-op PATCH emits no audit", len(evs) == 0, {"label": label, "events": evs})
        ensure(f"C_QA-PROXY-01 negative [{label}] both client processes still alive", all(p.poll() is None for p in procs), {"label": label})

    # Trigger 1: targetTlsInsecure false -> true (same clients reconnect with new AUTH_OK; same existing client gets 200)
    el_tls = trigger_patch({"targetTlsInsecure": True}, "targetTlsInsecure", ["targetTlsInsecure"])
    rr, req_el = proxy_get(pp, "/ok")
    ensure("C_QA-PROXY-01 same existing client after targetTlsInsecure=true -> 200 SELF-SIGNED-OK-0123456789", rr["status"] == 200 and rr["body"] == b"SELF-SIGNED-OK-0123456789", {"status": rr["status"], "body": rr["body"][:80].decode("utf-8", "replace"), "request_s": req_el})
    OBS["QA_PROXY_01"] = {"targetTlsInsecure_reconnect_s": el_tls}
    # Negatives (connection-scoped / server-side-read fields must not disconnect)
    for body, label in (({"compressionLevel": 15}, "compressionLevel"), ({"heartbeatIntervalSeconds": 20}, "heartbeatIntervalSeconds"), ({"ipWhitelist": ["127.0.0.1"]}, "ipWhitelist"), ({"maxConcurrentRequests": 512}, "maxConcurrentRequests"), ({"name": "t147-c-hot-renamed"}, "name")):
        expect_no_reconnect(body, label, list(body.keys()))
    check("C_QA-PROXY-01 non-reconnect fields (compressionLevel/heartbeatIntervalSeconds/ipWhitelist/maxConcurrentRequests/name) do NOT disconnect existing clients", True, {"fields": ["compressionLevel", "heartbeatIntervalSeconds", "ipWhitelist", "maxConcurrentRequests", "name"]})
    # No-op PATCH (already true) -> no disconnect, no audit, no close log
    expect_no_reconnect({"targetTlsInsecure": True}, "no-op-targetTlsInsecure", [])
    rr, _ = proxy_get(pp, "/ok")
    ensure("C_QA-PROXY-01 after negatives+noop: same clients still serve /ok 200", rr["status"] == 200 and rr["body"] == b"SELF-SIGNED-OK-0123456789", {"status": rr["status"]})
    # Trigger 2: targetResponseHeaderTimeoutMs 5000 -> 300: /hang-headers returns 504 ~0.3s on same client
    el_hdr = trigger_patch({"targetResponseHeaderTimeoutMs": 300}, "targetResponseHeaderTimeoutMs", ["targetResponseHeaderTimeoutMs"])
    rr, req_el = proxy_get(pp, "/hang-headers?maxWaitMs=10000", timeout=15)
    ensure("C_QA-PROXY-01 targetResponseHeaderTimeoutMs 5000->300: same existing client /hang-headers -> 504 GATEWAY_TIMEOUT in 0.2..2.0s (new AUTH_OK, not old 5s)",
           rr["status"] == 504 and err_code(rr) == "GATEWAY_TIMEOUT" and 0.2 <= req_el <= 2.0, {"status": rr["status"], "code": err_code(rr), "elapsed_s": req_el})
    OBS["QA_PROXY_01"]["headerTimeout_reconnect_s"] = el_hdr; OBS["QA_PROXY_01"]["header_timeout_request_s"] = req_el
    # Trigger 3: maxRequestBodyBytes 1024 -> 4096: 3000B POST succeeds on same client
    el_up = trigger_patch({"maxRequestBodyBytes": 4096}, "maxRequestBodyBytes-up", ["maxRequestBodyBytes"])
    rr, req_el = proxy_post(pp, "/echo", b"x" * 3000)
    ensure("C_QA-PROXY-01 maxRequestBodyBytes 1024->4096: same existing client POST 3000B -> 200 len=3000",
           rr["status"] == 200 and (jbody(rr) or {}).get("len") == 3000, {"status": rr["status"], "body": rr["body"][:120].decode("utf-8", "replace"), "elapsed_s": req_el})
    # Trigger 4: maxRequestBodyBytes 4096 -> 1024: 1025B POST -> 413 PAYLOAD_TOO_LARGE
    el_down = trigger_patch({"maxRequestBodyBytes": 1024}, "maxRequestBodyBytes-down", ["maxRequestBodyBytes"])
    rr, req_el = proxy_post(pp, "/echo", b"y" * 1025)
    ensure("C_QA-PROXY-01 maxRequestBodyBytes 4096->1024: same existing client POST 1025B -> 413 PAYLOAD_TOO_LARGE",
           rr["status"] == 413 and err_code(rr) == "PAYLOAD_TOO_LARGE", {"status": rr["status"], "code": err_code(rr)})
    # Trigger 5: targetConnectTimeoutMs 1000 -> 1500 mixed with compressionLevel 16: reconnect, both audit fields, same client 200
    el_ct = trigger_patch({"targetConnectTimeoutMs": 1500, "compressionLevel": 16}, "targetConnectTimeoutMs-mixed", ["compressionLevel", "targetConnectTimeoutMs"])
    rr, _ = proxy_get(pp, "/ok")
    ensure("C_QA-PROXY-01 targetConnectTimeoutMs 1000->1500 (+compressionLevel) reconnect; same existing client /ok 200", rr["status"] == 200 and rr["body"] == b"SELF-SIGNED-OK-0123456789", {"status": rr["status"]})
    OBS["QA_PROXY_01"].update({"maxRequestBodyBytes_up_reconnect_s": el_up, "maxRequestBodyBytes_down_reconnect_s": el_down, "connectTimeout_reconnect_s": el_ct})
    # Final invariants: no restart, token unchanged, 2 clients alive, no rotate audit, 10 updates (5 trigger + 5 negative), 5 new close logs
    final = inst_view(s, iid)
    ensure("C_QA-PROXY-01 final invariants: state running, since unchanged, desired running, token unchanged, 2 clients connected",
           final["status"]["state"] == "running" and final["status"]["since"] == since0 and final["desiredState"] == "running" and final["tunnelToken"] == token and final["status"]["connectedClients"] == 2 and all(p.poll() is None for p in procs),
           {"status": final["status"], "since0": since0})
    all_aud = api_audit(s, "", 500)
    rotates = [e for e in all_aud if e.get("target") == tref and e["action"] == "instance.token.rotate"]
    updates = [e for e in all_aud if e.get("target") == tref and e["action"] == "instance.update"]
    ensure("C_QA-PROXY-01 final audit: 0 token.rotate, exactly 10 instance.update (5 triggers + 5 negatives, no-op none)", len(rotates) == 0 and len(updates) == 10, {"rotate": len(rotates), "updates": len(updates)})
    ensure("C_QA-PROXY-01 final close_all_clients logs: exactly 5 new (one per trigger)", closed_log_count(s) == closed_base + 5 and closed_seen == closed_base + 5, {"closed_base": closed_base, "closed_now": closed_log_count(s)})

    # ---------------- whole-machine: IPv4 127.0.0.1 + IPv6 ::1 forwarding on the same running instance
    before = max_audit_id(s)
    rr = api(s, "PATCH", f"/api/instances/{iid}", {"ipWhitelist": []})
    ensure("C_whole ipWhitelist -> [] 200 (hot, no reconnect)", rr["status"] == 200 and inst_view(s, iid)["status"]["connectedClients"] == 2, {"status": rr["status"]})
    r4, el4 = proxy_get(pp, "/ok", host="127.0.0.1")
    r6, el6 = proxy_get(pp, "/ok", host="::1")
    ensure("C_whole IPv4 127.0.0.1 HTTPS proxy -> 200 (real release server/client)", r4["status"] == 200 and r4["body"] == b"SELF-SIGNED-OK-0123456789", {"status": r4["status"], "elapsed_s": el4, "error": r4.get("error")})
    ensure("C_whole IPv6 ::1 HTTPS proxy -> 200 (real release server/client)", r6["status"] == 200 and r6["body"] == b"SELF-SIGNED-OK-0123456789", {"status": r6["status"], "elapsed_s": el6, "error": r6.get("error")})
    rec_acc6 = api_find(s, lambda x: x.get("module") == "access" and (x.get("message") or "").startswith("proxy access") and " path=/ok " in (x.get("message") or "") and x.get("client_ip") == "::1", 6, "access ipv6 client_ip=::1")
    check("C_whole IPv6 access log record: module=access client_ip=::1 status=200 blocked=false", rec_acc6.get("client_ip") == "::1" and rec_acc6.get("status") == 200 and rec_acc6.get("blocked") is False, {k: rec_acc6.get(k) for k in ("client_ip", "status", "blocked")})
    OBS["whole_ipv4_ipv6"] = {"ipv4_status": r4["status"], "ipv6_status": r6["status"], "ipv6_host_header": "::1"}

    # ---------------- whole-machine: token rotation (POST token/rotate) -> old clients disconnect <=2s, old token rejected, new token works
    t0 = time.monotonic()
    rr = api(s, "POST", f"/api/instances/{iid}/token/rotate")
    ensure("C_whole POST token/rotate 200 (new token)", rr["status"] == 200 and jbody(rr)["tunnelToken"] not in (token,), {"status": rr["status"]})
    token2 = jbody(rr)["tunnelToken"]; SECRETS.append(token2)
    rc1, _ = wait_client_exit(p1, 4.0); rc2, _ = wait_client_exit(p2, 4.0)
    wait_view(s, iid, lambda v: v["status"]["connectedClients"] == 0, 4.0, "connectedClients=0 after rotate")
    el_whole_rot = round(time.monotonic() - t0, 3)
    ensure("C_whole rotate: both existing clients exit and connectedClients->0 within <=2.2s (instance stays running, same since)",
           rc1 is not None and rc2 is not None and el_whole_rot <= 2.2 and inst_view(s, iid)["status"]["state"] == "running" and inst_view(s, iid)["status"]["since"] == since0, {"exit1": rc1, "exit2": rc2, "elapsed_s": el_whole_rot})
    p_oldtok = start_client(tag, tp, token, "c-oldtok", ca); rc_ot, el_ot = wait_client_exit(p_oldtok, 5.0)
    ensure("C_whole old token rejected after rotate: client exits non-zero quickly", rc_ot is not None and rc_ot != 0, {"exit": rc_ot, "elapsed_s": el_ot})
    p_new = start_client(tag, tp, token2, "c-new", ca); wait_clients(s, iid, 1, 10)
    r4n, _ = proxy_get(pp, "/ok", host="127.0.0.1"); r6n, _ = proxy_get(pp, "/ok", host="::1")
    ensure("C_whole new token: real client connects, IPv4+IPv6 proxy /ok 200 again", r4n["status"] == 200 and r6n["status"] == 200, {"ipv4": r4n["status"], "ipv6": r6n["status"]})
    OBS["whole_rotate"] = {"elapsed_s": el_whole_rot, "old_token_exit": rc_ot, "new_ipv4": r4n["status"], "new_ipv6": r6n["status"]}
    # logs for rotate reason
    rec_disc = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel client disconnected" and x.get("clientId") in ("c-hot-a", "c-hot-b") and x.get("reason") == "closed by server", 6, "rotate disconnect reason log")
    check("C_whole tunnel disconnected reason='closed by server' for rotated client", rec_disc.get("reason") == "closed by server" and rec_disc.get("connected_clients") == 0, {k: rec_disc.get(k) for k in ("clientId", "reason", "connected_clients")})
    audit_api_text = json.dumps(api_audit(s, "", 500), ensure_ascii=False)
    scan_no_secrets("C_whole", {"stdout": stdout_text(tag), "server.log": file_text(tag), "api.logs": json.dumps(api_logs(s, 500), ensure_ascii=False)}, [token, token2])
    scan_no_secrets("C_whole_audit", {"audit.jsonl": audit_text(tag), "api.audit": audit_api_text}, [token, token2])

    # -------- cleanup run C
    for nm in ("p_new", "p_plain", "p_ref", "p_bh", "p1", "p2"):
        try:
            terminate_proc(locals().get(nm))
        except Exception:
            pass
    res = stop_server(tag, graceful=True, timeout=20)
    check("C_shutdown clean exit 0 after CTRL_C_EVENT", res.get("rc") == 0, res)
    log("=== RUN C DONE ===")


def run_c1():
    tag = "D"
    log("=== RUN D c1-hyphen-token: start server D (new final RC) ===")
    ready_s = start_server(tag)
    OBS["runs"]["D"] = {"ready_s": ready_s}
    s = login(ADMIN_PORT)
    ensure("D_admin login 200", s["resp"]["status"] == 200 and s["cookie"] and s["csrf"], {"status": s["resp"]["status"]})
    SECRETS.append(PASSWORD); SECRETS.append(s["cookie"].split("=", 1)[1] if "=" in s["cookie"] else ""); SECRETS.append(s["csrf"] or "")
    time.sleep(0.35)
    _, tport_http = start_http_target()
    ca = find_ca(tag)
    hyphen_token = "-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA"      # QA-AUTH-C1 real repro token (43 chars, starts '-')
    dd_token = "--Ab0_-0123456789abcdefghijklmnopqrstuvwxyz"            # 43-char server-token shape starting '--'
    SECRETS.extend([hyphen_token, dd_token])
    b64 = re.compile(r"^[A-Za-z0-9_-]+$")
    ensure("D_token fixtures: QA repro token is 43 chars base64url starting with '-'; '--' token is 43 chars base64url starting with '--'",
           len(hyphen_token) == 43 and len(dd_token) == 43 and hyphen_token.startswith("-") and not hyphen_token.startswith("--")
           and b64.match(hyphen_token) is not None and dd_token.startswith("--") and b64.match(dd_token) is not None,
           {"hyphen_len": len(hyphen_token), "dd_len": len(dd_token)})
    pp, tp = free_port(), free_port()
    r = create_inst(s, "t147-d-c1", pp, tp, tport_http, ipWhitelist=[])
    ensure("D_C1 create instance (201, default generated token)", r["status"] == 201, {"status": r["status"], "code": err_code(r)})
    inst = jbody(r); iid = inst["id"]; token0 = inst["tunnelToken"]; SECRETS.append(token0)
    r = api(s, "POST", f"/api/instances/{iid}/start")
    ensure("D_C1 start instance 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    since0 = inst_view(s, iid)["status"]["since"]
    # PATCH tunnelToken -> hyphen-leading 43-char token while running (hot token change)
    before_id = max_audit_id(s)
    r = api(s, "PATCH", f"/api/instances/{iid}", {"tunnelToken": hyphen_token})
    ensure("D_C1 PATCH tunnelToken -> QA repro '-Cfn9…' (43 chars) 200; running/since unchanged; token returned verbatim",
           r["status"] == 200 and jbody(r)["tunnelToken"] == hyphen_token and jbody(r)["status"]["state"] == "running" and jbody(r)["status"]["since"] == since0,
           {"status": r["status"], "state": (jbody(r) or {}).get("status", {}).get("state")})
    evs = new_audit_events(s, before_id, "instance:" + iid)
    ensure("D_C1 PATCH hyphen token audit: instance.update changedFields=['tunnelToken'] then instance.token.rotate rotated:true; no plaintext token",
           [e["action"] for e in evs] == ["instance.update", "instance.token.rotate"] and (evs[0].get("detail") or {}).get("changedFields") == ["tunnelToken"]
           and (evs[1].get("detail") or {}).get("rotated") is True and hyphen_token not in json.dumps(evs, ensure_ascii=False),
           {"events": [(e["action"], e.get("detail")) for e in evs]})
    OBS["C1"] = {}

    def start_client_cli(tag_, tunnel_port, token, cid, ca_path, mode):
        env = {k: v for k, v in os.environ.items() if k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")}
        env.pop("HTTPPROXY_TUNNEL_TOKEN", None)
        out_path = ELOG / f"{tag_}-client-{cid}.log"
        f = open(out_path, "wb")
        base = [str(BIN / "httpx-client.exe")]
        if mode == "space":
            # exact acceptance form: --token <leading-hyphen token> in space form
            args = base + ["--server-host", "127.0.0.1", "--server-port", str(tunnel_port), "--token", token, "--insecure", "--client-id", cid]
        elif mode == "equals":
            args = base + ["--server-host", "127.0.0.1", "--server-port", str(tunnel_port), "--token=" + token, "--insecure", "--client-id", cid]
        elif mode == "env":
            env["HTTPPROXY_TUNNEL_TOKEN"] = token
            args = base + ["--server-host", "127.0.0.1", "--server-port", str(tunnel_port), "--tls-ca", str(ca_path), "--client-id", cid, "--log-level", "info"]
        else:
            raise ValueError(mode)
        p = subprocess.Popen(args, cwd=str(NEW), stdout=f, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, env=env)
        CLIENTS.append({"tag": tag_, "cid": cid, "p": p, "f": f})
        return p, out_path

    # ---- C1 core: new release client in SPACE form `--token <QA repro token>` really connects and proxies
    p_space, log_space = start_client_cli(tag, tp, hyphen_token, "c1-space", ca, "space")
    wait_clients(s, iid, 1, 10)
    v = inst_view(s, iid)
    ensure("D_C1 SPACE form `--token -Cfn9…`: new release client parses and connects (connectedClients=1, process alive)",
           v["status"]["connectedClients"] == 1 and v["status"]["state"] == "running" and p_space.poll() is None,
           {"connectedClients": v["status"]["connectedClients"], "client_poll": p_space.poll()})
    rec_auth = api_find(s, lambda x: x.get("module") == "tunnel" and x.get("message") == "tunnel client authenticated" and x.get("clientId") == "c1-space", 8, "c1-space tunnel authenticated")
    ensure("D_C1 space-form client authenticated on tunnel: instanceId matches, remote loopback, connected_clients=1",
           rec_auth.get("instanceId") == iid and rec_auth.get("connected_clients") == 1 and str(rec_auth.get("remote_ip", "")).replace("::ffff:", "") in ("127.0.0.1", "::1"),
           {k: rec_auth.get(k) for k in ("clientId", "instanceId", "remote_ip", "connected_clients")})
    rr, el = proxy_get(pp, "/ok?c1=space")
    ensure("D_C1 SPACE form client proxies HTTPS request -> 200 with correct target body (T137-TARGET-OK:GET:/ok)",
           rr["status"] == 200 and rr["body"] == b"T137-TARGET-OK:GET:/ok", {"status": rr["status"], "body": rr["body"][:80].decode("utf-8", "replace"), "elapsed_s": el})
    rec_acc = api_find(s, lambda x: x.get("module") == "access" and (x.get("message") or "").startswith("proxy access") and " path=/ok " in (x.get("message") or "") and " status=200 " in (x.get("message") or ""), 8, "c1 access ok")
    check("D_C1 access log for space-form client request: module=access status=200 blocked=false aborted=false client_ip=127.0.0.1",
          rec_acc.get("status") == 200 and rec_acc.get("blocked") is False and rec_acc.get("client_ip") == "127.0.0.1", {k: rec_acc.get(k) for k in ("module", "method", "path", "status", "blocked", "client_ip")})
    time.sleep(0.25)
    txt_space = log_space.read_text(encoding="utf-8", errors="replace")
    ensure("D_C1 space-form client log: started+connected (no clap 'unexpected argument', no 'error:' line, no token plaintext)",
           "httpx-client" in txt_space and "conn_id=" in txt_space and "unexpected argument" not in txt_space and "error:" not in txt_space.lower() and hyphen_token not in txt_space,
           {"log_len": len(txt_space), "unexpected_argument": "unexpected argument" in txt_space, "error_colon": "error:" in txt_space.lower(), "token_in_log": hyphen_token in txt_space})
    OBS["C1"]["space_form"] = {"connectedClients": 1, "proxy_status": rr["status"], "proxy_body": rr["body"].decode("utf-8", "replace"), "proxy_elapsed_s": el, "client_log_bytes": len(txt_space)}

    # ---- equals form `--token=<hyphen token>`
    p_eq, log_eq = start_client_cli(tag, tp, hyphen_token, "c1-equals", ca, "equals")
    wait_clients(s, iid, 2, 10)
    ensure("D_C1 EQUALS form `--token=<hyphen token>`: second new release client connects (connectedClients=2)",
           inst_view(s, iid)["status"]["connectedClients"] == 2 and p_eq.poll() is None, {"connectedClients": inst_view(s, iid)["status"]["connectedClients"]})
    rr, el = proxy_get(pp, "/ok?c1=space+equals")
    check("D_C1 proxy request with space+equals clients connected -> 200", rr["status"] == 200 and rr["body"] == b"T137-TARGET-OK:GET:/ok", {"status": rr["status"], "elapsed_s": el})
    time.sleep(0.2)
    txt_eq = log_eq.read_text(encoding="utf-8", errors="replace")
    check("D_C1 equals-form client log has connected marker, no 'unexpected argument'/'error:' and no token plaintext",
          "unexpected argument" not in txt_eq and "error:" not in txt_eq.lower() and hyphen_token not in txt_eq and "conn_id=" in txt_eq, {"log_len": len(txt_eq)})
    OBS["C1"]["equals_form"] = {"connectedClients": 2, "client_log_bytes": len(txt_eq)}

    # ---- env form HTTPPROXY_TUNNEL_TOKEN (with --tls-ca real verification)
    p_env, log_env = start_client_cli(tag, tp, hyphen_token, "c1-env", ca, "env")
    wait_clients(s, iid, 3, 10)
    ensure("D_C1 ENV form HTTPPROXY_TUNNEL_TOKEN (with --tls-ca): third new release client connects (connectedClients=3)",
           inst_view(s, iid)["status"]["connectedClients"] == 3 and p_env.poll() is None, {"connectedClients": inst_view(s, iid)["status"]["connectedClients"]})
    rr, el = proxy_get(pp, "/ok?c1=all-three")
    ensure("D_C1 proxy request with all three token-source clients connected -> 200 correct body", rr["status"] == 200 and rr["body"] == b"T137-TARGET-OK:GET:/ok", {"status": rr["status"], "elapsed_s": el})
    time.sleep(0.2)
    txt_env = log_env.read_text(encoding="utf-8", errors="replace")
    check("D_C1 env-form client log: connected, no 'unexpected argument'/'error:', no token plaintext",
          "unexpected argument" not in txt_env and "error:" not in txt_env.lower() and hyphen_token not in txt_env and "conn_id=" in txt_env, {"log_len": len(txt_env)})
    OBS["C1"]["env_form"] = {"connectedClients": 3, "client_log_bytes": len(txt_env)}
    for cid in ("c1-space", "c1-equals", "c1-env"):
        r2 = api_find(s, lambda x, c=cid: x.get("module") == "tunnel" and x.get("message") == "tunnel client authenticated" and x.get("clientId") == c, 8, "authenticated " + cid)
        check(f"D_C1 tunnel authenticated log for {cid}", r2.get("instanceId") == iid, {"clientId": r2.get("clientId"), "connected_clients": r2.get("connected_clients")})

    # ---- '--'-leading 43-char server-token-shaped value in SPACE form (second instance, explicit token at create)
    pp2, tp2 = free_port(), free_port()
    r = create_inst(s, "t147-d-c1-dd", pp2, tp2, tport_http, tunnelToken=dd_token, ipWhitelist=[])
    ensure("D_C1 create second instance with explicit '--'-leading 43-char base64url token 201", r["status"] == 201 and jbody(r)["tunnelToken"] == dd_token, {"status": r["status"], "code": err_code(r)})
    iid2 = jbody(r)["id"]
    r = api(s, "POST", f"/api/instances/{iid2}/start")
    ensure("D_C1 start second instance 200 running", r["status"] == 200 and jbody(r)["status"]["state"] == "running", {"status": r["status"]})
    p_dd, log_dd = start_client_cli(tag, tp2, dd_token, "c1-dd", ca, "space")
    wait_clients(s, iid2, 1, 10)
    ensure("D_C1 SPACE form `--token --Ab0_-…` (43-char '--'-leading token shape): connects and process alive",
           inst_view(s, iid2)["status"]["connectedClients"] == 1 and p_dd.poll() is None, {"connectedClients": inst_view(s, iid2)["status"]["connectedClients"]})
    rr, el = proxy_get(pp2, "/ok?c1=dd")
    ensure("D_C1 '--'-leading token space-form client proxies HTTPS -> 200 correct body", rr["status"] == 200 and rr["body"] == b"T137-TARGET-OK:GET:/ok", {"status": rr["status"]})
    time.sleep(0.2)
    txt_dd = log_dd.read_text(encoding="utf-8", errors="replace")
    check("D_C1 '--'-leading token client log: connected, no 'unexpected argument'/'error:', no token plaintext",
          "unexpected argument" not in txt_dd and "error:" not in txt_dd.lower() and dd_token not in txt_dd and "conn_id=" in txt_dd, {"log_len": len(txt_dd)})
    OBS["C1"]["dd_leading_space_form"] = {"connectedClients": 1, "proxy_status": rr["status"], "client_log_bytes": len(txt_dd)}

    # ---- invalid usage / AC-52.4: unknown options are not swallowed; hyphen token space form passes clap into host validation
    def run_cli(args, timeout=12):
        env = {k: v for k, v in os.environ.items() if k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")}
        env.pop("HTTPPROXY_TUNNEL_TOKEN", None)
        t0 = time.monotonic()
        try:
            cp = subprocess.run([str(BIN / "httpx-client.exe")] + args, cwd=str(NEW), capture_output=True, timeout=timeout, env=env)
            return {"rc": cp.returncode, "out": cp.stdout.decode("utf-8", "replace"), "err": cp.stderr.decode("utf-8", "replace"), "elapsed_s": round(time.monotonic() - t0, 3)}
        except subprocess.TimeoutExpired:
            return {"rc": None, "out": "", "err": "", "elapsed_s": round(time.monotonic() - t0, 3), "timeout": True}

    bad_cases = [
        ("--token followed by --target", ["--server-host", "127.0.0.1", "--server-port", str(tp), "--token", "--target", "127.0.0.1:1", "--insecure", "--client-id", "c1-bad-target"]),
        ("--target unknown option alongside hyphen token", ["--server-host", "127.0.0.1", "--server-port", str(tp), "--target", "127.0.0.1:1", "--token", hyphen_token, "--insecure", "--client-id", "c1-bad-target2"]),
        ("--schema unknown option alongside hyphen token", ["--server-host", "127.0.0.1", "--server-port", str(tp), "--schema", "foo", "--token", hyphen_token, "--insecure", "--client-id", "c1-bad-schema"]),
        ("--host unknown option alongside hyphen token", ["--server-host", "127.0.0.1", "--server-port", str(tp), "--host", "x", "--token", hyphen_token, "--insecure", "--client-id", "c1-bad-host"]),
        ("--token followed by --insecure flag (flag not swallowed as value)", ["--server-host", "127.0.0.1", "--server-port", str(tp), "--token", "--insecure", "--client-id", "c1-bad-insecure"]),
    ]
    bad_results = {}
    for label, args in bad_cases:
        res = run_cli(args)
        combined = res["out"] + res["err"]
        bad_results[label] = {"rc": res["rc"], "output_head": (res["err"] or res["out"]).strip()[:220], "elapsed_s": res["elapsed_s"], "token_leaked": hyphen_token in combined}
        ensure(f"D_C1 invalid usage [{label}] -> exit 4, option not swallowed, no token plaintext", res["rc"] == 4 and hyphen_token not in combined, bad_results[label])
    res = run_cli(["--server-host", "bad host!!", "--server-port", str(tp), "--token", hyphen_token, "--insecure", "--client-id", "c1-badhost"])
    combined = res["out"] + res["err"]
    hb = {"rc": res["rc"], "output_head": (res["err"] or res["out"]).strip()[:240], "elapsed_s": res["elapsed_s"], "unexpected_argument": "unexpected argument" in combined, "token_leaked": hyphen_token in combined}
    bad_results["hyphen token space form passes clap into host validation"] = hb
    ensure("D_C1 hyphen token space form passes clap into host validation: invalid --server-host -> exit 4, no 'unexpected argument', no token plaintext",
           res["rc"] == 4 and "unexpected argument" not in combined and hyphen_token not in combined, hb)
    # help/version still work
    res_h = run_cli(["--help"]); res_v = run_cli(["--version"])
    check("D_C1 --help exit 0 and lists --token; --version exit 0", res_h["rc"] == 0 and "--token" in (res_h["out"] + res_h["err"]) and res_v["rc"] == 0, {"help_rc": res_h["rc"], "version_rc": res_v["rc"], "version_out": (res_v["out"] or res_v["err"]).strip()[:80]})
    OBS["C1"]["invalid_usages"] = bad_results

    # ---- no token plaintext in any server channel / client logs; graceful shutdown of server D
    api_logs_d = json.dumps(api_logs(s, 500), ensure_ascii=False)
    api_audit_d = json.dumps(api_audit(s, "", 500), ensure_ascii=False)
    scan_no_secrets("D_C1 server channels", {"stdout": stdout_text(tag), "server.log": file_text(tag), "api.logs": api_logs_d, "audit.jsonl": audit_text(tag), "api.audit": api_audit_d}, list(dict.fromkeys(SECRETS)))
    for cid, txt in (("c1-space", txt_space), ("c1-equals", txt_eq), ("c1-env", txt_env), ("c1-dd", txt_dd)):
        check(f"D_C1 client log {cid}: no QA repro token / dd token plaintext", hyphen_token not in txt and dd_token not in txt, {"cid": cid})
    t0 = time.monotonic(); sig = ctrl_c(tag); rc_d, _ = wait_exit(SERVERS[tag]["p"], 25); el_shutdown_d = round(time.monotonic() - t0, 3)
    close_server_handles(tag)
    OBS["C1"]["shutdown"] = {"signal": sig, "exit": rc_d, "elapsed_s": el_shutdown_d}
    ensure("D_C1 real CTRL_C_EVENT graceful shutdown of server D: exit 0 within budget", sig.get("rc") == 0 and "ok=True" in sig.get("stdout", "") and rc_d == 0 and el_shutdown_d <= 15.0, OBS["C1"]["shutdown"])
    log("=== RUN D DONE ===")# ============================================================================= main
def main():
    global RUNLOGS, HTTP_T_SRV, HTTPS_T_SRV, REFUSE_SOCK, PLAIN_LISTENER
    for d in (TMP, BIN, ELOG):
        if d.exists():
            shutil.rmtree(d)
        d.mkdir(parents=True)
    RUNLOGS = open(EV / "t147-e2e-run.log", "w", encoding="utf-8")
    log(f"TSE t147 release E2E start {datetime.now().astimezone().isoformat(timespec='seconds')}")
    # frozen binaries: copy target/release into evidence/frozen-bin and verify identity against the initial snapshot
    ident = {}
    for name, expected in (("httpx-server.exe", EXPECTED_SERVER), ("httpx-client.exe", EXPECTED_CLIENT)):
        src = NEW / "target" / "release" / name
        dst = BIN / name
        shutil.copy2(src, dst)
        h_src = sha_file(src); h_dst = sha_file(dst)
        ident[name] = {"source_sha256": h_src, "frozen_copy_sha256": h_dst, "size": dst.stat().st_size, "expected": expected}
        check(f"frozen-bin {name} copy hash == target/release == initial snapshot identity ({expected[:12]}...)", h_src == expected and h_dst == expected, ident[name])
    OBS["frozen_bins"] = ident
    shutil.copyfile(T111_HELPER, HELPER)
    log(f"helper send_ctrl_c.py copied; sha256={sha_file(HELPER)}")
    for fn, tag in ((run_core, "A"), (run_audit_metrics, "B"), (run_proxy, "C"), (run_c1, "D")):
        try:
            fn()
        except FailFast as exc:
            log(f"RUN {tag} stopped at failed check: {exc}")
        except Exception as exc:  # noqa: BLE001
            tb = traceback.format_exc()
            log(f"RUN {tag} EXCEPTION: {exc}\n{tb}")
            CHECKS.append({"name": f"run_{tag}_completed_without_exception", "ok": False, "detail": {"error": repr(exc), "traceback": tb[-3000:]}})
        finally:
            try:
                kill_tag_clients(tag)
            except Exception:
                pass
            try:
                if tag in SERVERS:
                    if SERVERS[tag]["p"].poll() is None:
                        stop_server(tag, graceful=False)
                    else:
                        close_server_handles(tag)
            except Exception:
                pass
            try:
                copy_run_artifacts(tag)
            except Exception:
                pass
            # close per-run target servers (keep no residual threads/listeners)
            for obj in (HTTP_T_SRV, HTTPS_T_SRV):
                try:
                    if obj is not None:
                        obj.shutdown(); obj.server_close()
                except Exception:
                    pass
            HTTP_T_SRV = None; HTTPS_T_SRV = None
            try:
                if NOT_STOP.is_set() is False:
                    pass
            except Exception:
                pass
            try:
                if PLAIN_LISTENER is not None:
                    PLAIN_STOP.set(); PLAIN_LISTENER.close(); PLAIN_LISTENER = None
            except Exception:
                pass
            try:
                if REFUSE_SOCK is not None:
                    REFUSE_SOCK.close()
            except Exception:
                pass
            REFUSE_SOCK = None
            HTTP_T.requests.clear(); HTTPS_T.requests.clear()
    # verify frozen-bin unchanged after all runs & target/release unchanged
    end_ident = {}
    for name, expected in (("httpx-server.exe", EXPECTED_SERVER), ("httpx-client.exe", EXPECTED_CLIENT)):
        end_ident[name] = {"target_release_sha256": sha_file(NEW / "target" / "release" / name), "frozen_copy_sha256": sha_file(BIN / name)}
    check("after-E2E: target/release binaries unchanged vs frozen identity (server/client)",
          end_ident["httpx-server.exe"]["target_release_sha256"] == EXPECTED_SERVER and end_ident["httpx-client.exe"]["target_release_sha256"] == EXPECTED_CLIENT
          and end_ident["httpx-server.exe"]["frozen_copy_sha256"] == EXPECTED_SERVER and end_ident["httpx-client.exe"]["frozen_copy_sha256"] == EXPECTED_CLIENT, end_ident)
    OBS["end_identity"] = end_ident
    failed = [c for c in CHECKS if not c["ok"]]
    res = {"schema": "httpx.t147-final-rc-r2-release-e2e.v1", "finishedAt": datetime.now().astimezone().isoformat(timespec="seconds"),
           "frozen_bins": ident, "total": len(CHECKS), "passed": len(CHECKS) - len(failed), "failed": len(failed), "checks": CHECKS, "observations": OBS}
    (EV / "t147-e2e-results.json").write_text(json.dumps(res, ensure_ascii=False, indent=1), encoding="utf-8")
    summary = [f"finishedAt={res['finishedAt']}", f"total={res['total']} passed={res['passed']} failed={res['failed']}"]
    summary += [f"FAILED: {c['name']} :: {json.dumps(c['detail'], ensure_ascii=False)[:300]}" for c in failed]
    summary.append("observations=" + json.dumps(OBS, ensure_ascii=False)[:3000])
    (EV / "t147-e2e-summary.txt").write_text("\n".join(summary) + "\n", encoding="utf-8")
    log(f"TSE t147 release E2E finished: total={res['total']} passed={res['passed']} failed={res['failed']}")
    for c in failed:
        log(f"FAILED: {c['name']}")
    # cleanup tmp data dirs only when everything passed (keep for diagnosis on failure)
    if not failed:
        try:
            shutil.rmtree(TMP)
            log("tmp data dirs cleaned (all checks passed)")
        except Exception as exc:  # noqa: BLE001
            log(f"tmp cleanup failed: {exc}")
    CHECKS.clear()
    RUNLOGS.close()
    return 0 if not failed else 1


NOT_STOP = threading.Event()

if __name__ == "__main__":
    try:
        rc = main()
    except Exception:
        traceback.print_exc()
        rc = 2
    sys.exit(rc)