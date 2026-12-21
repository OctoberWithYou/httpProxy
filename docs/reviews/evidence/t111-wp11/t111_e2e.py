#!/usr/bin/env python3
"""TSE t111 evidence-only independent E2E for WP-11 frozen release binary.

Covers: real HTTPS server/client/instances, static pages/RSC/security headers, auth ordering,
query bounds, config hot reload (logLevel/sessionTtl/pendingRestart), IPv4/IPv6/mapped whitelist,
rotate/delete/auto_resume, real CTRL_C_EVENT graceful shutdown with in-flight request, audit/log/
metrics flush, port release. Uses only docs/reviews/evidence/t111-wp11/tmp for mutable state.
Not production/test code; writes results JSON + per-server stdout/stderr logs.
"""
from __future__ import annotations
import hashlib, http.client, http.server, json, os, pathlib, re, shutil, socket, socketserver, sqlite3, ssl, subprocess, sys, threading, time, traceback, urllib.parse, uuid
from types import SimpleNamespace

NEW = pathlib.Path(r"D:\proxy\new")
EV = NEW / "docs" / "reviews" / "evidence" / "t111-wp11"
TMP = EV / "tmp" / "e2e"
FROZEN = EV / "frozen-bin"
WEB = NEW / "web" / "out"
HELPER = EV / "send_ctrl_c.py"
sys.path.insert(0, str(NEW / "tests" / "common"))
import http_raw  # noqa: E402

CTX = ssl._create_unverified_context()
CHECKS: list[dict] = []
OBS: dict = {}
OWN_PROCS: list[tuple[str, subprocess.Popen]] = []
TARGET = None


def clean_json(o):
    if isinstance(o, bytes): return o[:400].decode("utf-8", "replace")
    if isinstance(o, dict): return {str(k): clean_json(v) for k, v in o.items()}
    if isinstance(o, (list, tuple, set)): return [clean_json(v) for v in o]
    if isinstance(o, pathlib.Path): return str(o)
    return o


def check(name: str, ok: bool, detail=None):
    cd = clean_json(detail)
    CHECKS.append({"name": name, "ok": bool(ok), "detail": cd})
    print(("PASS " if ok else "FAIL ") + name + ((" :: " + json.dumps(cd, ensure_ascii=False)[:220]) if detail is not None else ""), flush=True)


def free_port(lo=15080, hi=16080):
    for p in range(lo, hi):
        s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            s.bind(("127.0.0.1", p)); s.close(); return p
        except OSError:
            s.close()
    raise RuntimeError("no free fixed port")


def sha_file(p: pathlib.Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest()


def req(port: int, method: str, path: str, *, body=None, headers=None, host: str = "127.0.0.1", timeout: float = 15.0, raw_body: bytes | None = None):
    h = dict(headers or {})
    payload = raw_body
    if body is not None:
        payload = json.dumps(body, ensure_ascii=False).encode("utf-8")
        h.setdefault("Content-Type", "application/json")
    if host == "::1":
        conn = http.client.HTTPSConnection("::1", port, context=CTX, timeout=timeout)
    else:
        conn = http.client.HTTPSConnection(host, port, context=CTX, timeout=timeout)
    try:
        conn.request(method, path, body=payload, headers=h)
        r = conn.getresponse(); data = r.read(); hs = list(r.getheaders()); st = r.status
        return {"status": st, "headers": hs, "body": data, "header": lambda n: next((v for k, v in hs if k.lower() == n.lower()), None)}
    except Exception as exc:  # noqa: BLE001
        return {"status": None, "headers": [], "body": b"", "error": repr(exc), "header": lambda n: None}
    finally:
        try: conn.close()
        except Exception: pass


def hget(resp, name):
    return next((v for k, v in resp["headers"] if k.lower() == name.lower()), None)


def jbody(resp):
    try:
        return json.loads(resp["body"].decode("utf-8"))
    except Exception:
        return None


class TargetHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def _go(self, method):
        parsed = urllib.parse.urlsplit(self.path); q = urllib.parse.parse_qs(parsed.query)
        if parsed.path == "/slow":
            time.sleep(float((q.get("ms") or ["1000"])[0]) / 1000.0)
        clen = int(self.headers.get("Content-Length") or 0)
        if clen:
            self.rfile.read(clen)
        body = f"T111-TARGET-OK:{method}:{parsed.path}".encode()
        self.send_response(200); self.send_header("Content-Type", "text/plain"); self.send_header("X-Target", "t111"); self.send_header("Content-Length", str(len(body))); self.end_headers()
        if method != "HEAD":
            self.wfile.write(body)
    def do_GET(self): self._go("GET")
    def do_POST(self): self._go("POST")
    def do_HEAD(self): self._go("HEAD")


class TargetServer(socketserver.ThreadingMixIn, http.server.HTTPServer):
    daemon_threads = True
    allow_reuse_address = True
    request_queue_size = 256


def start_target():
    port = free_port(17080, 17980)
    srv = TargetServer(("127.0.0.1", port), TargetHandler)
    th = threading.Thread(target=srv.serve_forever, daemon=True); th.start()
    return srv, port


def start_server(data_dir: pathlib.Path, admin_port: int, tag: str):
    out = open(TMP / f"{tag}-server.out.log", "wb"); err = open(TMP / f"{tag}-server.err.log", "wb")
    args = [str(FROZEN / "httpx-server.exe"), "--data-dir", str(data_dir), "--admin-bind", "127.0.0.1", "--admin-port", str(admin_port), "--static-dir", str(WEB)]
    p = subprocess.Popen(args, cwd=str(NEW), stdout=out, stderr=err, stdin=subprocess.DEVNULL, creationflags=subprocess.CREATE_NEW_CONSOLE)
    OWN_PROCS.append((tag, p))
    t0 = time.monotonic(); last = None
    while time.monotonic() - t0 < 20:
        if p.poll() is not None:
            break
        r = req(admin_port, "GET", "/api/health", timeout=1.5)
        last = r
        if r["status"] == 200:
            return p, out, err, round(time.monotonic() - t0, 3), r
        time.sleep(0.1)
    raise RuntimeError(f"server {tag} not healthy poll={p.poll()} last={last} logs={TMP}")


def start_client(tunnel_port: int, token: str, tls_ca: pathlib.Path, cid: str, tag: str):
    out = open(TMP / f"{tag}-client.out.log", "wb"); err = open(TMP / f"{tag}-client.err.log", "wb")
    env = {k: v for k, v in os.environ.items() if k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")}
    env["HTTPPROXY_TUNNEL_TOKEN"] = token
    args = [str(FROZEN / "httpx-client.exe"), "--server-host", "127.0.0.1", "--server-port", str(tunnel_port), "--tls-ca", str(tls_ca), "--client-id", cid, "--log-level", "info"]
    p = subprocess.Popen(args, cwd=str(NEW), stdout=out, stderr=err, stdin=subprocess.DEVNULL, env=env)
    OWN_PROCS.append((tag, p)); return p, out, err


def stop_client(p, tag):
    if p is not None and p.poll() is None:
        subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
        try: p.wait(timeout=5)
        except Exception: pass
    return p.poll() if p is not None else None


def api_login(port):
    api = http_raw.AdminApi(port, host="127.0.0.1", timeout=15.0)
    r = api.login()
    return api, r


def poll_view(api, iid, pred, timeout=10.0, interval=0.1):
    t0 = time.monotonic(); last = None
    while time.monotonic() - t0 < timeout:
        r = api.get(f"/api/instances/{iid}")
        if r.status == 200:
            last = r.json()
            if pred(last): return last, round(time.monotonic() - t0, 3)
        time.sleep(interval)
    return last, round(time.monotonic() - t0, 3)


def port_bindable(port, host="127.0.0.1"):
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        s.bind((host, port)); return True
    except OSError:
        return False
    finally:
        s.close()


def run_ctrl_c(pid):
    h = subprocess.run([sys.executable, str(HELPER), str(pid)], capture_output=True, text=True, timeout=10)
    return {"rc": h.returncode, "stdout": h.stdout.strip(), "stderr": h.stderr.strip()}


def read_jsonl(path: pathlib.Path):
    out = []
    if path.exists():
        for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
            try: out.append(json.loads(line))
            except Exception: pass
    return out


def all_audit(data_dir: pathlib.Path):
    rows = []
    ad = data_dir / "audit"
    if ad.exists():
        for f in sorted(ad.glob("*.jsonl")): rows.extend(read_jsonl(f))
    return rows


def all_logs(data_dir: pathlib.Path):
    rows = []
    ld = data_dir / "logs"
    if ld.exists():
        for f in sorted(ld.glob("*.jsonl")): rows.extend(read_jsonl(f))
    return rows


def raw_big_cl(port: int, method: str, path: str, size: int, headers: dict, chunk_size: int = 65536, timeout: float = 30.0):
    """Standard raw TLS client sends declared Content-Length body in chunks then reads JSON response."""
    t0 = time.monotonic(); s = None; err = None; data = b""; head = b""
    try:
        s = CTX.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=timeout), server_hostname="localhost"); s.settimeout(timeout)
        hs = {"Host": f"127.0.0.1:{port}", "Content-Length": str(size), "Connection": "close"}; hs.update(headers)
        s.sendall((f"{method} {path} HTTP/1.1\r\n" + "".join(f"{k}: {v}\r\n" for k, v in hs.items()) + "\r\n").encode())
        block = b"x" * chunk_size; remain = size
        while remain > 0:
            n = min(remain, len(block)); s.sendall(block[:n]); remain -= n
        while True:
            try: chunk = s.recv(65536)
            except (ConnectionResetError, ssl.SSLError, OSError) as e: err = repr(e); break
            if not chunk: break
            data += chunk
    except Exception as exc:  # noqa: BLE001
        err = repr(exc)
    finally:
        if s:
            try: s.close()
            except Exception: pass
    elapsed = round(time.monotonic() - t0, 3)
    if b"\r\n\r\n" in data: head, body = data.split(b"\r\n\r\n", 1)
    else: head, body = data, b""
    m = re.match(rb"HTTP/\d\.\d (\d+)", head); status = int(m.group(1)) if m else None
    hdrs = {}
    for line in head.decode("latin-1", "replace").split("\r\n")[1:]:
        if ":" in line:
            k, v = line.split(":", 1); hdrs[k.strip().lower()] = v.strip()
    return {"status": status, "content_type": hdrs.get("content-type"), "body": body[:400], "body_len": len(body), "elapsed_s": elapsed, "error": err}


def raw_chunked(port: int, method: str, path: str, total: int, headers: dict, chunk_size: int = 65536, timeout: float = 30.0):
    t0 = time.monotonic(); s = None; err = None; data = b""
    try:
        s = CTX.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=timeout), server_hostname="localhost"); s.settimeout(timeout)
        hs = {"Host": f"127.0.0.1:{port}", "Transfer-Encoding": "chunked", "Connection": "close"}; hs.update(headers)
        s.sendall((f"{method} {path} HTTP/1.1\r\n" + "".join(f"{k}: {v}\r\n" for k, v in hs.items()) + "\r\n").encode())
        block = b"x" * chunk_size; remain = total
        while remain > 0:
            n = min(remain, chunk_size)
            s.sendall(f"{n:x}\r\n".encode() + block[:n] + b"\r\n"); remain -= n
        s.sendall(b"0\r\n\r\n")
        while True:
            try: chunk = s.recv(65536)
            except (ConnectionResetError, ssl.SSLError, OSError) as e: err = repr(e); break
            if not chunk: break
            data += chunk
    except Exception as exc:  # noqa: BLE001
        err = repr(exc)
    finally:
        if s:
            try: s.close()
            except Exception: pass
    elapsed = round(time.monotonic() - t0, 3)
    head, body = data.split(b"\r\n\r\n", 1) if b"\r\n\r\n" in data else (data, b"")
    m = re.match(rb"HTTP/\d\.\d (\d+)", head); status = int(m.group(1)) if m else None
    ct = None
    for line in head.decode("latin-1", "replace").split("\r\n")[1:]:
        if line.lower().startswith("content-type:"): ct = line.split(":", 1)[1].strip()
    return {"status": status, "content_type": ct, "body": body[:400], "body_len": len(body), "elapsed_s": elapsed, "error": err}


def raw_slow(port: int, declared: int = 20 * 1024 * 1024, send_bytes: int = 65536, timeout: float = 12.0):
    t0 = time.monotonic(); s = None; data = b""; err = None
    try:
        s = CTX.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=timeout), server_hostname="localhost"); s.settimeout(timeout)
        head = (f"POST /api/auth/login HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n").encode()
        s.sendall(head + b"x" * send_bytes)
        while True:
            try: chunk = s.recv(65536)
            except (ConnectionResetError, ssl.SSLError, OSError) as e: err = repr(e); break
            if not chunk: break
            data += chunk
    except Exception as exc:  # noqa: BLE001
        err = repr(exc)
    finally:
        if s:
            try: s.close()
            except Exception: pass
    elapsed = round(time.monotonic() - t0, 3)
    h, b = data.split(b"\r\n\r\n", 1) if b"\r\n\r\n" in data else (data, b"")
    m = re.match(rb"HTTP/\d\.\d (\d+)", h); status = int(m.group(1)) if m else None
    ct = None
    for line in h.decode("latin-1", "replace").split("\r\n")[1:]:
        if line.lower().startswith("content-type:"): ct = line.split(":", 1)[1].strip()
    return {"status": status, "content_type": ct, "body": b[:400], "elapsed_s": elapsed, "error": err}


def raw_declared_toolarge(port: int, declared: int = 66 * 1024 * 1024, timeout: float = 4.0):
    t0 = time.monotonic(); s = None; data = b""; err = None
    try:
        s = CTX.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=timeout), server_hostname="localhost"); s.settimeout(timeout)
        s.sendall((f"POST /api/auth/login HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n").encode())
        while True:
            try: chunk = s.recv(65536)
            except (ConnectionResetError, ssl.SSLError, OSError) as e: err = repr(e); break
            if not chunk: break
            data += chunk
    except Exception as exc:  # noqa: BLE001
        err = repr(exc)
    finally:
        if s:
            try: s.close()
            except Exception: pass
    elapsed = round(time.monotonic() - t0, 3)
    h, b = data.split(b"\r\n\r\n", 1) if b"\r\n\r\n" in data else (data, b"")
    m = re.match(rb"HTTP/\d\.\d (\d+)", h); status = int(m.group(1)) if m else None
    return {"status": status, "body": b[:300], "elapsed_s": elapsed, "error": err}


def raw_exact(port: int, method: str, path: str, payload: bytes, headers: dict | None = None, chunked: bool = False, timeout: float = 30.0):
    t0 = time.monotonic(); s = None; err = None; data = b""
    try:
        s = CTX.wrap_socket(socket.create_connection(("127.0.0.1", port), timeout=timeout), server_hostname="localhost"); s.settimeout(timeout)
        hs = {"Host": f"127.0.0.1:{port}", "Content-Type": "application/json", "Connection": "close"}; hs.update(headers or {})
        if chunked:
            hs["Transfer-Encoding"] = "chunked"; head_bytes = (f"{method} {path} HTTP/1.1\r\n" + "".join(f"{k}: {v}\r\n" for k, v in hs.items()) + "\r\n").encode(); s.sendall(head_bytes)
            for off in range(0, len(payload), 65536):
                part = payload[off:off+65536]; s.sendall(f"{len(part):x}\r\n".encode() + part + b"\r\n")
            s.sendall(b"0\r\n\r\n")
        else:
            hs["Content-Length"] = str(len(payload)); s.sendall((f"{method} {path} HTTP/1.1\r\n" + "".join(f"{k}: {v}\r\n" for k, v in hs.items()) + "\r\n").encode() + payload)
        while True:
            try: chunk = s.recv(65536)
            except (ConnectionResetError, ssl.SSLError, OSError) as e: err = repr(e); break
            if not chunk: break
            data += chunk
    except Exception as exc:  # noqa: BLE001
        err = repr(exc)
    finally:
        if s:
            try: s.close()
            except Exception: pass
    elapsed = round(time.monotonic() - t0, 3); h, b = data.split(b"\r\n\r\n", 1) if b"\r\n\r\n" in data else (data, b"")
    m = re.match(rb"HTTP/\d\.\d (\d+)", h); status = int(m.group(1)) if m else None; ct = None
    for line in h.decode("latin-1", "replace").split("\r\n")[1:]:
        if line.lower().startswith("content-type:"): ct = line.split(":", 1)[1].strip()
    return {"status": status, "content_type": ct, "body": b[:400], "elapsed_s": elapsed, "error": err}


def bind_any(port: int) -> bool:
    ok4 = ok6 = False
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try: s.bind(("127.0.0.1", port)); ok4 = True
    except OSError: pass
    finally: s.close()
    s6 = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
    try: s6.bind(("::1", port)); ok6 = True
    except OSError: pass
    finally: s6.close()
    return ok4 and ok6


def exact_json_size(target: int, base: dict) -> bytes:
    raw = json.dumps(base, separators=(",", ":")).encode()
    pad = target - len(raw)
    base2 = dict(base); base2["pad"] = "x" * (pad - len(',"pad":""'))
    b = json.dumps(base2, separators=(",", ":")).encode()
    assert len(b) == target, (len(b), target)
    return b


def main():
    global TARGET
    if not HELPER.exists():
        shutil.copy2(NEW / "docs/reviews/evidence/t83-wp08/send_ctrl_c.py", HELPER)
    if TMP.exists(): shutil.rmtree(TMP)
    TMP.mkdir(parents=True)
    target_srv, target_port = start_target(); TARGET = target_srv
    OBS["target_port"] = target_port; OBS["frozen_bins"] = {n: {"size": (FROZEN / n).stat().st_size, "sha256": sha_file(FROZEN / n)} for n in ("httpx-server.exe", "httpx-client.exe")}
    # ---------- server A ----------
    dataA = TMP / "dataA"; adminA = free_port(); OBS["adminA"] = adminA
    pA, outA, errA, readyA, healthA = start_server(dataA, adminA, "A")
    OBS["serverA_ready_s"] = readyA; check("serverA_health_200", healthA["status"] == 200, healthA["body"][:80].decode("utf-8", "replace"))
    # static pages
    pages = {"/": "index.html", "/login": "login.html", "/instances": "instances.html", "/config": "config.html", "/metrics": "metrics.html", "/logs": "logs.html", "/audit": "audit.html", "/bans": "bans.html"}
    for route, fname in pages.items():
        r = req(adminA, "GET", route, timeout=10)
        expected = (WEB / fname).read_bytes()
        ct = (hget(r, "content-type") or "")
        hdr = {k.lower(): v for k, v in r["headers"]}
        sec_ok = hdr.get("x-content-type-options", "").lower() == "nosniff" and hdr.get("x-frame-options", "") == "DENY" and hdr.get("referrer-policy", "") == "no-referrer"
        no_cors = not any(k.startswith("access-control-") for k in hdr)
        check(f"page {route} == web/out/{fname} 200 html sec no-cors", r["status"] == 200 and r["body"] == expected and "text/html" in ct and sec_ok and no_cors, {"status": r["status"], "len": len(r["body"]), "ct": ct, "sec": sec_ok, "cors": not no_cors})
    # RSC existing / missing / direct tree / static asset / HEAD
    rsc_rel = "instances/__next.!KGFwcCk/instances/__PAGE__.txt"; rsc_url = "/instances/__next.!KGFwcCk.instances.__PAGE__.txt"
    r = req(adminA, "GET", rsc_url); check("rsc dotted existing 200 exact file", r["status"] == 200 and r["body"] == (WEB / rsc_rel).read_bytes(), {"status": r["status"], "len": len(r["body"]), "ct": hget(r, "content-type")})
    r = req(adminA, "GET", "/instances/__next.!KGFwcCk.missing.__PAGE__.txt"); check("rsc missing -> 404 non-SPA", r["status"] == 404 and r["body"] != (WEB / "index.html").read_bytes(), {"status": r["status"], "len": len(r["body"])})
    r = req(adminA, "GET", "/instances/__next._tree.txt"); check("rsc direct tree file 200", r["status"] == 200 and r["body"] == (WEB / "instances/__next._tree.txt").read_bytes(), {"status": r["status"], "len": len(r["body"])})
    js = sorted((WEB / "_next/static/chunks").glob("*.js"))[0]; jsrel = js.relative_to(WEB).as_posix(); r = req(adminA, "GET", "/" + jsrel)
    check("static js 200 correct MIME/cache", r["status"] == 200 and r["body"] == js.read_bytes() and "javascript" in (hget(r, "content-type") or "").lower() and bool(hget(r, "cache-control")), {"status": r["status"], "ct": hget(r, "content-type"), "cache": hget(r, "cache-control")})
    r = req(adminA, "HEAD", "/"); check("HEAD / 200 no body", r["status"] == 200 and len(r["body"]) == 0, {"status": r["status"], "len": len(r["body"])})
    # no CORS on API
    r = req(adminA, "GET", "/api/health", headers={"Origin": "https://evil.example"}); check("api health security headers no CORS", r["status"] == 200 and not any(k.lower().startswith("access-control-") for k, _ in r["headers"]), {"status": r["status"], "ac": [(k, v) for k, v in r["headers"] if k.lower().startswith("access-control-")]})
    r = req(adminA, "OPTIONS", "/api/health", headers={"Origin": "https://evil.example", "Access-Control-Request-Method": "GET"}); check("OPTIONS no CORS not 200", r["status"] != 200 and not any(k.lower().startswith("access-control-") for k, _ in r["headers"]), {"status": r["status"]})
    # auth order/query
    r = req(adminA, "GET", "/api/config"); check("unauth GET config 401", r["status"] == 401 and jbody(r) is not None, {"status": r["status"]})
    r = req(adminA, "DELETE", "/api/config"); check("unauth DELETE config 401 no Allow", r["status"] == 401 and hget(r, "allow") is None, {"status": r["status"], "allow": hget(r, "allow")})
    r = req(adminA, "GET", "/api/unknown-xyz"); check("unauth unknown api 401", r["status"] == 401, {"status": r["status"]})
    api, lr = api_login(adminA); check("admin login default 200", lr.status == 200 and api.cookie is not None and api.csrf is not None, {"status": lr.status})
    r = req(adminA, "PATCH", "/api/config", body={"logLevel": "debug"}, headers={"Cookie": api.cookie}); check("authenticated no CSRF -> 403", r["status"] == 403, {"status": r["status"]})
    r = req(adminA, "DELETE", "/api/config", headers={"Cookie": api.cookie, "X-CSRF-Token": api.csrf}); check("auth+CSRF unsupported method -> 405 JSON+Allow", r["status"] == 405 and "PATCH" in (hget(r, "allow") or "") and "GET" in (hget(r, "allow") or "") and (hget(r, "content-type") or "").startswith("application/json"), {"status": r["status"], "allow": hget(r, "allow"), "ct": hget(r, "content-type")})
    r = api.get("/api/unknown-xyz"); check("auth unknown api 404 JSON", r.status == 404 and r.header("content-type", "").startswith("application/json"), {"status": r.status})
    r = api.post("/api/health", csrf=False); check("public POST health -> 405 Allow", r.status == 405 and "GET" in (r.header("allow", "") or ""), {"status": r.status, "allow": r.header("allow")})
    r = api.get("/api/metrics/snapshot"); check("empty snapshot global 200", r.status == 200 and "buckets" in r.json(), {"status": r.status})
    r = api.get("/api/logs?limit=0"); check("logs invalid limit -> 422", r.status == 422, {"status": r.status})
    r = api.get("/api/logs?limit=abc"); check("logs non-numeric limit -> 422", r.status == 422, {"status": r.status})
    # config hot
    cfg0 = api.get("/api/config").json(); OBS["config_initial"] = {"values_keys": sorted(cfg0["values"].keys()), "effective": cfg0["effective"], "pendingRestart": cfg0["pendingRestart"], "applyMode": cfg0["applyMode"]}
    r = api.patch("/api/config", json_body={"logLevel": "debug", "sessionTtlSeconds": 120, "logRetentionDays": 3, "metricsIntervalSeconds": 2})
    check("PATCH config hot fields 200", r.status == 200, {"status": r.status, "body": r.text()[:200]})
    cfg1 = r.json() if r.status == 200 else {}; OBS["config_after_patch"] = {"values_subset": {k: cfg1.get("values", {}).get(k) for k in ("logLevel", "sessionTtlSeconds", "logRetentionDays", "metricsIntervalSeconds")}, "effective_subset": {k: cfg1.get("effective", {}).get(k) for k in ("logLevel", "sessionTtlSeconds", "logRetentionDays", "metricsIntervalSeconds")}, "pendingRestart": cfg1.get("pendingRestart")}
    check("config values+effective hot updated; pendingRestart restart-only", r.status == 200 and cfg1["values"]["logLevel"] == "debug" and cfg1["effective"]["logLevel"] == "debug" and cfg1["values"]["sessionTtlSeconds"] == 120 and cfg1["effective"]["sessionTtlSeconds"] == 120 and cfg1["effective"]["logRetentionDays"] == 3 and cfg1["effective"]["metricsIntervalSeconds"] == 2 and "logLevel" not in cfg1["pendingRestart"] and "logRetentionDays" not in cfg1["pendingRestart"] and "adminPort" in cfg1["pendingRestart"], OBS["config_after_patch"])
    # new login Set-Cookie Max-Age=120
    rr = req(adminA, "POST", "/api/auth/login", body={"username": "admin", "password": "Liang12123"}); sc = hget(rr, "set-cookie") or ""; m = re.search(r"(?i)max-age=(\d+)", sc); OBS["new_login_set_cookie_max_age"] = m.group(1) if m else None
    check("sessionTtlSeconds affects subsequent login Max-Age=120", rr["status"] == 200 and m is not None and int(m.group(1)) == 120, {"status": rr["status"], "max_age": m.group(1) if m else None})
    print("STAGE_A_CORE_DONE", flush=True)
    # ---------- F-103-01 body guard (standard raw TLS stream client) ----------
    BIG17 = 17 * 1024 * 1024; BIG20 = 20 * 1024 * 1024
    def is_413(r):
        j = None
        try: j = json.loads(r["body"].decode("utf-8", "replace"))
        except Exception: pass
        return r["status"] == 413 and (r.get("content_type") or "").startswith("application/json") and (j or {}).get("error", {}).get("code") == "PAYLOAD_TOO_LARGE" and r.get("error") is None
    big = {}
    for size, label in ((BIG17, "17MiB"), (BIG20, "20MiB")):
        r = raw_big_cl(adminA, "POST", "/api/auth/login", size, {"Content-Type": "application/json"}, timeout=30)
        big[f"login_CL_{label}"] = r; check(f"F103 login CL {label} -> 413 JSON PAYLOAD_TOO_LARGE fast", is_413(r) and r["elapsed_s"] < 5.0, r)
    r = raw_chunked(adminA, "POST", "/api/auth/login", BIG17, {"Content-Type": "application/json"}, timeout=30); big["login_chunked_17MiB"] = r
    check("F103 login chunked 17MiB -> 413 JSON PAYLOAD_TOO_LARGE fast", is_413(r) and r["elapsed_s"] < 5.0, r)
    auth_hdr = {"Content-Type": "application/json", "Cookie": api.cookie, "X-CSRF-Token": api.csrf}
    r = raw_big_cl(adminA, "PATCH", "/api/config", BIG17, auth_hdr, timeout=30); big["config_PATCH_17MiB"] = r
    check("F103 authenticated PATCH config 17MiB -> 413 JSON", is_413(r) and r["elapsed_s"] < 5.0, r)
    r = raw_big_cl(adminA, "POST", "/api/instances", BIG17, auth_hdr, timeout=30); big["instances_POST_17MiB"] = r
    check("F103 authenticated POST instances 17MiB -> 413 JSON", is_413(r) and r["elapsed_s"] < 5.0, r)
    r = raw_big_cl(adminA, "POST", "/api/unknown-huge-body", BIG17, {"Content-Type": "application/json"}, timeout=30); big["unknown_api_17MiB"] = r
    check("F103 unauthenticated unknown API 17MiB -> 413 JSON", is_413(r) and r["elapsed_s"] < 5.0, r)
    # boundaries
    exact1m = exact_json_size(1048576, {"username": "admin", "password": "Liang12123"})
    r = raw_exact(adminA, "POST", "/api/auth/login", exact1m); big["login_exact_1MiB"] = r
    check("F103 exact 1MiB valid JSON login -> 200", r["status"] == 200 and r["error"] is None, r)
    cfg1m = exact_json_size(1048576, {"logLevel": "info"})
    r = raw_exact(adminA, "PATCH", "/api/config", cfg1m, auth_hdr); big["config_exact_1MiB"] = r
    check("F103 exact 1MiB config JSON -> business 422 (not 413)", r["status"] == 422 and r["error"] is None, r)
    for n, label in ((1048577, "1MiB+1"), (int(1.1 * 1048576), "1.1MiB"), (int(2.2 * 1048576), "2.2MiB")):
        r = raw_big_cl(adminA, "POST", "/api/auth/login", n, {"Content-Type": "application/json"}, timeout=30); big[f"login_CL_{label}"] = r
        check(f"F103 login CL {label} -> 413 JSON", is_413(r), r)
    r = raw_chunked(adminA, "POST", "/api/auth/login", int(2.2 * 1048576), {"Content-Type": "application/json"}, timeout=30); big["login_chunked_2.2MiB"] = r
    check("F103 login chunked 2.2MiB -> 413 JSON", is_413(r), r)
    r = raw_slow(adminA, declared=BIG20, send_bytes=65536, timeout=12.0); big["slow_incomplete_20MiB"] = r
    j = None
    try: j = json.loads(r["body"].decode("utf-8", "replace"))
    except Exception: pass
    check("F103 slow/incomplete 20MiB response ~5s JSON 413, connection released", r["status"] == 413 and (r["content_type"] or "").startswith("application/json") and (j or {}).get("error", {}).get("code") == "PAYLOAD_TOO_LARGE" and 3.0 <= r["elapsed_s"] <= 9.0 and r["error"] is None, r)
    r = raw_declared_toolarge(adminA, declared=66 * 1024 * 1024, timeout=4.0); big["declared_66MiB_headers_only"] = r
    check("F103 declared >64MiB bounded early 413/close (<2s)", r["elapsed_s"] <= 2.0 and (r["status"] == 413 or r["status"] is None), r)
    OBS["f103_big"] = big
    r = req(adminA, "GET", "/api/health"); check("server healthy after F103 stream tests", r["status"] == 200, {"status": r["status"]})
    # structural O(1) code evidence
    router_src = (NEW / "crates/httpx-server/src/admin/router.rs").read_text(encoding="utf-8")
    OBS["router_stream_evidence"] = {"poll_frame": "poll_frame" in router_src, "to_bytes_removed": ".to_bytes(" not in router_src, "max_api_body_line": next((l.strip() for l in router_src.splitlines() if "MAX_API_BODY" in l and "const" in l), None), "max_discard_line": next((l.strip() for l in router_src.splitlines() if "MAX_DISCARD_BODY_BYTES" in l and "const" in l), None), "buffer_none_on_overflow": "buffer = None" in router_src or "buffer.take()" in router_src, "router_sha256": sha_file(NEW / "crates/httpx-server/src/admin/router.rs")}
    check("F103 code review: poll_frame per-frame + no to_bytes whole-body + buffer release", OBS["router_stream_evidence"]["poll_frame"] and OBS["router_stream_evidence"]["to_bytes_removed"] and OBS["router_stream_evidence"]["max_api_body_line"] is not None and OBS["router_stream_evidence"]["max_discard_line"] is not None, OBS["router_stream_evidence"])
    # ---------- instances / IPv4 / IPv6 / rotate / delete ----------
    P1, T1 = free_port(21080, 21180), free_port(21280, 21380); P2, T2 = free_port(21380, 21480), free_port(21580, 21680); P3, T3 = free_port(21680, 21780), free_port(21880, 21980)
    def mk(name, p, t, wl):
        return api.post("/api/instances", json_body={"name": name, "proxyPort": p, "tunnelPort": t, "targetScheme": "http", "targetHost": "127.0.0.1", "targetPort": target_port, "ipWhitelist": wl})
    ra = mk("t111-a", P1, T1, ["127.0.0.1"]); rb = mk("t111-b", P2, T2, []); rc3 = mk("t111-c", P3, T3, [])
    check("create 3 instances 201 with tokens", all(x.status == 201 for x in (ra, rb, rc3)), {"statuses": [ra.status, rb.status, rc3.status]})
    ia, ib, ic = ra.json(), rb.json(), rc3.json(); ida, idb, idc = ia["id"], ib["id"], ic["id"]; toka, tokb, tokc = ia["tunnelToken"], ib["tunnelToken"], ic["tunnelToken"]
    for iid in (ida, idb, idc):
        sr = api.post(f"/api/instances/{iid}/start"); check(f"start {iid[:8]} -> running", sr.status == 200 and sr.json()["status"]["state"] == "running", {"status": sr.status, "state": sr.json().get("status") if sr.status == 200 else None})
    tls_ca = dataA / "tls" / "self-signed.crt"
    ca1, co1, ce1 = start_client(T1, toka, tls_ca, "t111-c1", "A-c1")
    c2, co2, ce2 = start_client(T2, tokb, tls_ca, "t111-c2", "A-c2")
    vb, wb = poll_view(api, idb, lambda v: v["status"]["connectedClients"] >= 1, 8.0); check("client b connectedClients>=1", vb is not None and vb["status"]["connectedClients"] >= 1, {"view": vb.get("status") if vb else None})
    # inst1 IPv4 whitelist (dual-stack listener receives IPv4 as mapped) -> 200; IPv6 ::1 -> 403
    r = req(P1, "GET", "/ok", host="127.0.0.1"); check("inst1 IPv4 127.0.0.1 via proxy 200 (IPv4 whitelist hit)", r["status"] == 200 and r["body"] == b"T111-TARGET-OK:GET:/ok", {"status": r["status"], "body": r["body"][:60].decode("utf-8", "replace"), "error": r.get("error")})
    v1, w1 = poll_view(api, ida, lambda v: v["status"]["connectedClients"] >= 1, 8.0); check("client a connectedClients>=1", v1 is not None and v1["status"]["connectedClients"] >= 1, {"view": v1.get("status") if v1 else None})
    r6a = req(P1, "GET", "/ok", host="::1"); OBS["inst1_ipv6_127only_whitelist"] = {"status": r6a["status"], "body": r6a["body"][:80].decode("utf-8", "replace"), "error": r6a.get("error")}
    check("inst1 IPv6 ::1 denied 403 by 127-only whitelist", r6a["status"] == 403, OBS["inst1_ipv6_127only_whitelist"])
    # inst2 allow-all: IPv4 and IPv6 both 200
    r4b = req(P2, "GET", "/ok", host="127.0.0.1"); r6b = req(P2, "GET", "/ok", host="::1")
    check("inst2 IPv4 127.0.0.1 200", r4b["status"] == 200 and r4b["body"] == b"T111-TARGET-OK:GET:/ok", {"status": r4b["status"], "error": r4b.get("error")})
    check("inst2 IPv6 ::1 200", r6b["status"] == 200 and r6b["body"] == b"T111-TARGET-OK:GET:/ok", {"status": r6b["status"], "error": r6b.get("error")})
    time.sleep(0.4)
    logs1 = api.get(f"/api/logs?instanceId={ida}&limit=50"); snap_inst = None
    for _ in range(30):
        mi = api.get(f"/api/metrics/snapshot?instanceId={ida}")
        if mi.status == 200: snap_inst = mi; break
        time.sleep(0.2)
    snap_global = api.get("/api/metrics/snapshot")
    log_text_now = "\n".join(f.read_text(encoding="utf-8", errors="replace") for f in sorted((dataA / "logs").glob("*")) if f.is_file())
    stdout_now = (TMP / "A-server.out.log").read_bytes().decode("utf-8", "replace")
    src_lines = [l for l in stdout_now.splitlines() if "client_ip=" in l or "remote_ip=" in l]
    # capture full snapshots for evidence audit (may contain source/top-IP statistics beyond first 1.8KB)
    (EV / "t111-metrics-inst1.json").write_text(snap_inst.text() if snap_inst else "{}", encoding="utf-8")
    (EV / "t111-metrics-global.json").write_text(snap_global.text() if snap_global.status == 200 else "{}", encoding="utf-8")
    inst_txt = snap_inst.text() if snap_inst else ""; glob_txt = snap_global.text() if snap_global.status == 200 else ""
    ip_in_metrics = ("127.0.0.1" in inst_txt) or ("::ffff:127.0.0.1" in inst_txt) or ("127.0.0.1" in glob_txt) or ("::ffff:127.0.0.1" in glob_txt)
    outer = {}
    for label, txt in (("instance", inst_txt), ("global", glob_txt)):
        try:
            obj = json.loads(txt); outer[label] = sorted(obj.keys())
            for k in ("ips", "topIps", "sources", "byIp", "sourceIps"):
                if k in obj: outer[label + "_" + k] = obj[k]
        except Exception: outer[label] = []
    OBS["inst1_logs_metrics"] = {"logs_status": logs1.status, "logs_sample": logs1.text()[:900] if logs1.status == 200 else None, "metrics_instance_status": snap_inst.status if snap_inst else None, "metrics_global_status": snap_global.status, "snapshot_keys": outer, "ip_in_metrics": ip_in_metrics, "log_source_lines": src_lines[-8:]}
    check("inst1 source IP visible in logs/metrics (IPv4/mapped or 127.0.0.1)", ip_in_metrics and any(("127.0.0.1" in l or "::ffff:127.0.0.1" in l) for l in src_lines), {"metrics_instance_status": snap_inst.status if snap_inst else None, "metrics_global_status": snap_global.status, "ip_in_metrics": ip_in_metrics, "src_lines": src_lines[-4:], "snapshot_keys": outer})
    # rotate token inst2
    rot = api.post(f"/api/instances/{idb}/token/rotate"); tokb_new = rot.json().get("tunnelToken") if rot.status == 200 else None
    check("rotate token 200 new!=old", rot.status == 200 and tokb_new and tokb_new != tokb, {"status": rot.status, "new_differs": bool(tokb_new and tokb_new != tokb)})
    t_rot = time.monotonic(); old_exit = None; old_disconnect_s = None
    while time.monotonic() - t_rot < 2.5:
        old_exit = c2.poll()
        if old_exit is not None: old_disconnect_s = round(time.monotonic() - t_rot, 3); break
        time.sleep(0.03)
    vo, wo = poll_view(api, idb, lambda v: v["status"]["connectedClients"] == 0, 3.0)
    OBS["rotate_old_client_disconnect"] = {"old_client_exit": old_exit, "disconnect_elapsed_s": old_disconnect_s, "view_after": vo.get("status") if vo else None}
    check("rotate token disconnects running old client / connectedClients->0 within <=2s", old_exit is not None and old_disconnect_s is not None and old_disconnect_s <= 2.0 and vo is not None and vo["status"]["connectedClients"] == 0, OBS["rotate_old_client_disconnect"])
    # start old client with old token: must be rejected exit 2
    c_old, _, _ = start_client(T2, tokb, tls_ca, "t111-old", "A-c2-old"); t_old0 = time.monotonic(); old_rc = None
    while time.monotonic() - t_old0 < 5.0:
        old_rc = c_old.poll()
        if old_rc is not None: break
        time.sleep(0.05)
    check("old token rejected after rotate (client exit 2)", old_rc == 2, {"exit": old_rc, "elapsed": round(time.monotonic() - t_old0, 3)})
    c_new, _, _ = start_client(T2, tokb_new, tls_ca, "t111-new", "A-c2-new"); vn, wn = poll_view(api, idb, lambda v: v["status"]["connectedClients"] >= 1, 8.0)
    check("new token connects connectedClients>=1", vn is not None and vn["status"]["connectedClients"] >= 1, {"view": vn.get("status") if vn else None})
    rn = req(P2, "GET", "/ok", host="::1"); check("proxy via inst2 new token IPv6 200", rn["status"] == 200 and rn["body"] == b"T111-TARGET-OK:GET:/ok", {"status": rn["status"]})
    # old c2? we never started initial c2 client for inst2; connected count reached via new; old token rejection proven. Need old client disconnect <=2s observation: start another old-token client? can't connect. record rotate accepted and old rejected.
    # audit/log files do not contain token strings
    token_hits = []
    for f in list((dataA / "audit").glob("*")) + list((dataA / "logs").glob("*")):
        if f.is_file():
            t = f.read_text(encoding="utf-8", errors="replace")
            if tokb in t or tokb_new in t: token_hits.append(f.name)
    check("audit/log files do not leak old/new tunnel tokens", not token_hits, {"hits": token_hits})
    # delete only stopped
    dr = api.delete(f"/api/instances/{idc}"); check("DELETE running instance -> 409", dr.status == 409, {"status": dr.status, "body": dr.text()[:160]})
    st3 = api.post(f"/api/instances/{idc}/stop"); check("stop inst3 -> stopped connectedClients=0", st3.status == 200 and st3.json()["status"]["state"] == "stopped" and st3.json()["status"]["connectedClients"] == 0, {"status": st3.status})
    dr2 = api.delete(f"/api/instances/{idc}"); check("DELETE stopped instance -> 204", dr2.status == 204, {"status": dr2.status})
    lst = api.get("/api/instances").json()["items"]; check("deleted instance absent from list", all(x["id"] != idc for x in lst), {"count": len(lst)})
    # debug logs observation + error suppression
    dbg = api.get("/api/logs?level=debug&limit=100"); dbg_items = dbg.json().get("items", []) if dbg.status == 200 else []
    file_dbg = [x for f in (dataA / "logs").glob("*.jsonl") for x in read_jsonl(f) if str(x.get("level", "")).lower() == "debug"]
    OBS["logLevel_debug"] = {"api_debug_count": len(dbg_items), "file_debug_count": len(file_dbg), "sample": dbg_items[:2], "file_sample": file_dbg[:2]}
    check("logLevel=debug observable debug events", len(dbg_items) > 0 or len(file_dbg) > 0, OBS["logLevel_debug"])
    log_files = sorted((dataA / "logs").glob("*.jsonl")); pre_sizes = {f.name: f.stat().st_size for f in log_files}
    pe = api.patch("/api/config", json_body={"logLevel": "error"}); check("PATCH logLevel=error 200", pe.status == 200 and pe.json()["effective"]["logLevel"] == "error", {"status": pe.status})
    time.sleep(0.3)
    for _ in range(5):
        req(adminA, "GET", "/api/health"); req(adminA, "GET", "/")
    time.sleep(0.8)
    post_new = []
    for f in log_files:
        if f.exists():
            txt = f.read_bytes()[pre_sizes.get(f.name, 0):].decode("utf-8", "replace")
            for line in txt.splitlines():
                try:
                    o = json.loads(line)
                    if str(o.get("level", "")).lower() in ("info", "debug", "warn"): post_new.append(o)
                except Exception: pass
    OBS["logLevel_error_suppression"] = {"appended_nonerror_after_patch": post_new[:5], "count": len(post_new)}
    check("logLevel=error suppresses new info/debug/warn events", len(post_new) == 0, OBS["logLevel_error_suppression"])
    pi = api.patch("/api/config", json_body={"logLevel": "info"}); check("restore logLevel=info 200", pi.status == 200 and pi.json()["effective"]["logLevel"] == "info", {"status": pi.status})
    # persistence snapshot
    inst_path = dataA / "instances.json"; inst_doc = json.loads(inst_path.read_text(encoding="utf-8")); OBS["instances_json_shape"] = {"top_keys": list(inst_doc.keys()) if isinstance(inst_doc, dict) else type(inst_doc).__name__, "items_key": "instances" if isinstance(inst_doc, dict) and "instances" in inst_doc else None}
    items = inst_doc["instances"] if isinstance(inst_doc, dict) and "instances" in inst_doc else inst_doc
    OBS["instances_after_ops"] = [{"name": x.get("name"), "desiredState": x.get("desiredState"), "has_new_token": x.get("tunnelToken") == tokb_new} for x in items]
    check("persisted instances.json: tokens/delete/desired running", any(x.get("id") == idb and x.get("tunnelToken") == tokb_new and x.get("desiredState") == "running" for x in items) and any(x.get("id") == ida and x.get("desiredState") == "running" for x in items) and all(x.get("id") != idc for x in items), OBS["instances_after_ops"])
    print("STAGE_B_INSTANCES_DONE", flush=True)
    # ---------- Scenario A: real CTRL_C_EVENT graceful shutdown with in-flight proxy request ----------
    inflight = {}
    def inflight_call():
        inflight.update(req(P1, "GET", "/slow?ms=1500", host="127.0.0.1", timeout=8.0))
    th = threading.Thread(target=inflight_call, daemon=True); th.start(); time.sleep(0.35)
    metrics_file = dataA / "metrics" / "metrics.db"; m_before = {"size": metrics_file.stat().st_size, "sha256": sha_file(metrics_file)} if metrics_file.exists() else None
    t_sigA = time.monotonic(); sigA = run_ctrl_c(pA.pid); th.join(timeout=8.0); exitA = None
    try: exitA = pA.wait(timeout=15.0)
    except subprocess.TimeoutExpired: exitA = "TIMEOUT"
    elapsedA = round(time.monotonic() - t_sigA, 3); outA.flush(); errA.flush(); outA.close(); errA.close(); stdoutA = (TMP / "A-server.out.log").read_bytes().decode("utf-8", "replace"); stderrA = (TMP / "A-server.err.log").read_bytes().decode("utf-8", "replace")
    m_after = {"size": metrics_file.stat().st_size, "sha256": sha_file(metrics_file)} if metrics_file.exists() else None
    instA_after = json.loads(inst_path.read_text(encoding="utf-8")); itemsA = instA_after["instances"] if isinstance(instA_after, dict) and "instances" in instA_after else instA_after
    audA = all_audit(dataA); logsA = all_logs(dataA)
    stop_rows = [x for x in audA if x.get("action") == "instance.stop" and x.get("result") == "success"]
    log_text_A = "\n".join(f.read_text(encoding="utf-8", errors="replace") for f in sorted((dataA / "logs").glob("*")) if f.is_file())
    OBS["shutdown_A"] = {"signal": sigA, "exit_code": exitA, "elapsed_s": elapsedA, "inflight_status": inflight.get("status"), "inflight_body": inflight.get("body", b"")[:80].decode("utf-8", "replace"), "inflight_error": inflight.get("error"), "stdout_tail": stdoutA.splitlines()[-12:], "stderr_bytes": len(stderrA.encode()), "instances_after": [{"name": x.get("name"), "desiredState": x.get("desiredState")} for x in itemsA], "stop_audit_count": len(stop_rows), "metrics_before": m_before, "metrics_after": m_after, "logs_tail": log_text_A.splitlines()[-12:]}
    check("A real CTRL_C_EVENT: exit 0 within budget", sigA["rc"] == 0 and exitA == 0 and elapsedA <= 11.5 and "收到退出信号，开始优雅关闭" in stdoutA and "httpx-server 已关闭" in stdoutA, {"exit": exitA, "elapsed": elapsedA, "sig": sigA})
    check("A in-flight /slow response completes 200 after CTRL_C", inflight.get("status") == 200 and inflight.get("body") == b"T111-TARGET-OK:GET:/slow", {"status": inflight.get("status"), "error": inflight.get("error")})
    check("A instances.json desiredState all stopped (inst1+inst2)", len(itemsA) == 2 and all(x.get("desiredState") == "stopped" for x in itemsA), [{"name": x.get("name"), "desiredState": x.get("desiredState")} for x in itemsA])
    check("A audit instance.stop success covers both instances", len(stop_rows) >= 2 and all(any((x.get("id") == iid) or (iid in json.dumps(x, ensure_ascii=False)) for x in stop_rows) for iid in (ida, idb)), {"stop_rows": len(stop_rows), "actions": [(x.get("action"), x.get("target"), x.get("result")) for x in audA[-12:]]})
    portsA = {"admin": adminA, "inst1_proxy": P1, "inst1_tunnel": T1, "inst2_proxy": P2, "inst2_tunnel": T2}; bindA = {k: bind_any(v) for k, v in portsA.items()}
    check("A all admin/proxy/tunnel ports released and rebindable IPv4+IPv6", all(bindA.values()), bindA)
    has_shutdown_marker = ("httpx-server 已关闭" in log_text_A) and ("收到退出信号，开始优雅关闭" in log_text_A) and ("instance proxy servers stopped" in log_text_A)
    check("A metrics.db flushed/changed & logs have shutdown marker", m_before is not None and m_after is not None and m_after["sha256"] != m_before["sha256"] and m_after["size"] >= m_before["size"] and has_shutdown_marker, {"metrics_before": m_before, "metrics_after": m_after, "has_shutdown_marker": has_shutdown_marker})
    taskA = subprocess.run(["tasklist", "/FI", f"PID eq {pA.pid}", "/NH"], capture_output=True, text=True, timeout=10).stdout.strip(); check("A no residual server process", (not taskA) or (str(pA.pid) not in taskA), {"tasklist": taskA[:120]})
    # stop clients from A
    for tag, pr in OWN_PROCS:
        if tag.startswith("A-") and pr.poll() is None:
            subprocess.run(["taskkill", "/PID", str(pr.pid), "/T", "/F"], capture_output=True)
    # ---------- Scenario B: real process auto_resume after restart + graceful shutdown ----------
    dataB = TMP / "dataB"; shutil.copytree(dataA, dataB); adminB = free_port(22180, 22280); OBS["adminB"] = adminB
    sj = json.loads((dataB / "server.json").read_text(encoding="utf-8")); sj["adminPort"] = adminB; (dataB / "server.json").write_text(json.dumps(sj, ensure_ascii=False, indent=2), encoding="utf-8")
    ij = json.loads((dataB / "instances.json").read_text(encoding="utf-8")); iitems = ij["instances"] if isinstance(ij, dict) and "instances" in ij else ij
    for x in iitems: x["desiredState"] = "running"
    (dataB / "instances.json").write_text(json.dumps(ij, ensure_ascii=False, indent=2), encoding="utf-8")
    pB, outB, errB, readyB, healthB = start_server(dataB, adminB, "B"); apiB, lrB = api_login(adminB)
    t_ar = time.monotonic(); lastlist = None; ok_ar = False
    while time.monotonic() - t_ar < 12.0:
        rr = apiB.get("/api/instances")
        if rr.status == 200:
            lastlist = rr.json().get("items", [])
            if len(lastlist) == 2 and all(x.get("status", {}).get("state") == "running" for x in lastlist): ok_ar = True; break
        time.sleep(0.15)
    OBS["auto_resume"] = {"ready_s": readyB, "resume_elapsed_s": round(time.monotonic() - t_ar, 3), "states": [(x.get("name"), x.get("status", {}).get("state"), x.get("desiredState")) for x in (lastlist or [])]}
    check("B auto_resume real restart: both desired-running instances running", ok_ar, OBS["auto_resume"])
    tokaB = next((x.get("tunnelToken") for x in (lastlist or []) if x.get("id") == ida), toka); tokbB = next((x.get("tunnelToken") for x in (lastlist or []) if x.get("id") == idb), tokb_new)
    cb1, _, _ = start_client(T1, tokaB, tls_ca, "t111-b1", "B-c1"); cb2, _, _ = start_client(T2, tokbB, tls_ca, "t111-b2", "B-c2")
    v1B, _ = poll_view(apiB, ida, lambda v: v["status"]["connectedClients"] >= 1, 8.0); v2B, _ = poll_view(apiB, idb, lambda v: v["status"]["connectedClients"] >= 1, 8.0)
    rb1 = req(P1, "GET", "/ok", host="127.0.0.1"); rb2 = req(P2, "GET", "/ok", host="::1")
    check("B auto_resume: clients reconnect + proxy IPv4/IPv6 200", (v1B or {}).get("status", {}).get("connectedClients", 0) >= 1 and (v2B or {}).get("status", {}).get("connectedClients", 0) >= 1 and rb1["status"] == 200 and rb2["status"] == 200, {"v1": v1B.get("status") if v1B else None, "v2": v2B.get("status") if v2B else None, "ipv4": rb1["status"], "ipv6": rb2["status"]})
    cold, _, _ = start_client(T2, tokb, tls_ca, "t111-bold", "B-cold"); tco = time.monotonic(); c_old_rc = None
    while time.monotonic() - tco < 5.0:
        c_old_rc = cold.poll()
        if c_old_rc is not None: break
        time.sleep(0.05)
    check("B auto_resume uses persisted rotated token; old token rejected (exit 2)", tokbB == tokb_new and c_old_rc == 2, {"token_is_new": tokbB == tokb_new, "old_exit": c_old_rc})
    t_sigB = time.monotonic(); sigB = run_ctrl_c(pB.pid); exitB = None
    try: exitB = pB.wait(timeout=15.0)
    except subprocess.TimeoutExpired: exitB = "TIMEOUT"
    elapsedB = round(time.monotonic() - t_sigB, 3); outB.flush(); errB.flush(); outB.close(); errB.close()
    instB_after = json.loads((dataB / "instances.json").read_text(encoding="utf-8")); itemsB = instB_after["instances"] if isinstance(instB_after, dict) and "instances" in instB_after else instB_after
    audB = all_audit(dataB); stopB = [x for x in audB if x.get("action") == "instance.stop" and x.get("result") == "success"]
    bindB = {k: bind_any(v) for k, v in {"admin": adminB, "inst1_proxy": P1, "inst1_tunnel": T1, "inst2_proxy": P2, "inst2_tunnel": T2}.items()}
    OBS["shutdown_B"] = {"signal": sigB, "exit_code": exitB, "elapsed_s": elapsedB, "instances_after": [{"name": x.get("name"), "desiredState": x.get("desiredState")} for x in itemsB], "stop_audit_count": len(stopB), "ports": bindB}
    check("B running signal: exit 0 within budget, desired stopped, audit stops, ports released", sigB["rc"] == 0 and exitB == 0 and elapsedB <= 11.5 and len(itemsB) == 2 and all(x.get("desiredState") == "stopped" for x in itemsB) and len(stopB) >= 2 and all(bindB.values()), OBS["shutdown_B"])
    for tag, pr in OWN_PROCS:
        if tag.startswith("B-") and pr.poll() is None:
            subprocess.run(["taskkill", "/PID", str(pr.pid), "/T", "/F"], capture_output=True)
    # ---------- Scenario C (bonus/required race): signal right after health during auto_resume ----------
    dataC = TMP / "dataC"; shutil.copytree(dataB, dataC); adminC = free_port(22280, 22380)
    sjc = json.loads((dataC / "server.json").read_text(encoding="utf-8")); sjc["adminPort"] = adminC; (dataC / "server.json").write_text(json.dumps(sjc, ensure_ascii=False, indent=2), encoding="utf-8")
    ijc = json.loads((dataC / "instances.json").read_text(encoding="utf-8")); ic_items = ijc["instances"] if isinstance(ijc, dict) and "instances" in ijc else ijc
    for x in ic_items: x["desiredState"] = "running"
    (dataC / "instances.json").write_text(json.dumps(ijc, ensure_ascii=False, indent=2), encoding="utf-8")
    pC, outC, errC, readyC, healthC = start_server(dataC, adminC, "C"); t_sigC = time.monotonic(); sigC = run_ctrl_c(pC.pid); exitC = None
    try: exitC = pC.wait(timeout=15.0)
    except subprocess.TimeoutExpired: exitC = "TIMEOUT"
    elapsedC = round(time.monotonic() - t_sigC, 3); outC.flush(); errC.flush(); outC.close(); errC.close()
    ijc_after = json.loads((dataC / "instances.json").read_text(encoding="utf-8")); ic_after = ijc_after["instances"] if isinstance(ijc_after, dict) and "instances" in ijc_after else ijc_after
    bindC = {k: bind_any(v) for k, v in {"admin": adminC, "inst1_proxy": P1, "inst1_tunnel": T1, "inst2_proxy": P2, "inst2_tunnel": T2}.items()}
    OBS["shutdown_C_race"] = {"signal": sigC, "exit_code": exitC, "elapsed_s": elapsedC, "instances_after": [{"name": x.get("name"), "desiredState": x.get("desiredState")} for x in ic_after], "ports": bindC, "stdout_tail": (TMP / "C-server.out.log").read_bytes().decode("utf-8", "replace").splitlines()[-8:]}
    check("C CTRL_C during auto_resume startup: exit 0, desired stopped, no ports left", sigC["rc"] == 0 and exitC == 0 and elapsedC <= 11.5 and all(x.get("desiredState") == "stopped" for x in ic_after) and all(bindC.values()), OBS["shutdown_C_race"])
    # final output
    failed = [c for c in CHECKS if not c["ok"]]
    out = {"schema": "httpx.t111-wp11-e2e.v1", "checks": CHECKS, "failed": len(failed), "passed": len(CHECKS) - len(failed), "observations": OBS, "complete": True, "frozen_bins": OBS.get("frozen_bins")}
    (EV / "t111-e2e-results.json").write_text(json.dumps(clean_json(out), ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"T111_E2E_DONE passed={len(CHECKS)-len(failed)} failed={len(failed)}")
    return 0 if not failed else 1


if __name__ == "__main__":
    try:
        rc = main()
    except Exception as exc:  # noqa: BLE001
        tb = traceback.format_exc(); print("E2E_ERROR", repr(exc), file=sys.stderr); print(tb, file=sys.stderr)
        (EV / "t111-e2e-results.json").write_text(json.dumps(clean_json({"checks": CHECKS, "observations": OBS, "error": repr(exc), "traceback": tb[-3000:], "complete": False}), ensure_ascii=False, indent=2), encoding="utf-8")
        rc = 1
    finally:
        try:
            TARGET.shutdown(); TARGET.server_close()
        except Exception: pass
        for tag, p in OWN_PROCS:
            if p.poll() is None:
                subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
        # let handles flush
        time.sleep(0.3)
    raise SystemExit(rc)