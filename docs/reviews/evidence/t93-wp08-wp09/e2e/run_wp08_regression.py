"""TSE t83 WP-08 httpx-server real-process E2E (evidence-only; not a product test change).

Starts the built target/debug/httpx-server.exe with a temporary data dir, real web/out static
dir, wildcard bind (dual-stack or logged IPv6 downgrade) and a free port, then verifies:
HTTPS /api/health + security headers + no CORS; real static pages/RSC dotted mapping/fallback/
missing RSC 404/asset cache headers/HEAD/405; traversal rejection; plaintext HTTP rejected;
dataDir artifacts; default 10s slow-TLS & slow-header timeouts while health stays 200; default
256 admin connection limit and slot release; and graceful shutdown via a genuine Windows
CTRL_C_EVENT (console attach helper) with an in-flight large response, exit code 0, final
metrics snapshot persistence, log flush, port release and no surviving process.
"""
import datetime
import hashlib
import http.client
import json
import os
import pathlib
import re
import shutil
import socket
import ssl
import subprocess
import sys
import threading
import time

ROOT = pathlib.Path(r"D:\proxy\new")
EV = ROOT / "docs/reviews/evidence/t93-wp08-wp09"
TMP = EV / "tmp-wp08-regression"
DATA = TMP / "data"
STATIC = ROOT / "web/out"
EXE = ROOT / "target/debug/httpx-server.exe"
HELPER = EV / "send_ctrl_c.py"
CTX = ssl._create_unverified_context()
CHECKS = []
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass


def check(name, ok, detail=""):
    CHECKS.append({"name": name, "ok": bool(ok), "detail": detail})
    print(("PASS " if ok else "FAIL ") + name + (" :: " + str(detail) if detail else ""), flush=True)
    return bool(ok)


def sha(path):
    return hashlib.sha256(pathlib.Path(path).read_bytes()).hexdigest()


def https_request(port, method, path, host="127.0.0.1", headers=None, timeout=5):
    conn = http.client.HTTPSConnection(host, port, context=CTX, timeout=timeout)
    try:
        conn.request(method, path, headers=headers or {})
        resp = conn.getresponse()
        body = resp.read()
        hlist = resp.getheaders()
        hdrs = {k.lower(): v for k, v in hlist}
        return {"status": resp.status, "headers": hdrs, "headers_raw": hlist, "body": body, "error": None}
    except Exception as exc:  # noqa: BLE001
        return {"status": None, "headers": {}, "headers_raw": [], "body": b"", "error": repr(exc)}
    finally:
        try:
            conn.close()
        except Exception:
            pass


def sec_headers_ok(h):
    no_cors = not any(k.startswith("access-control-") for k in h)
    return (
        h.get("x-content-type-options") == "nosniff"
        and h.get("x-frame-options") == "DENY"
        and h.get("referrer-policy") == "no-referrer"
        and no_cors
    )


def raw_tls_exchange(port, request_bytes, read_timeout=5, rcvbuf=None, read_delay=0.0):
    s = socket.create_connection(("127.0.0.1", port), timeout=5)
    if rcvbuf:
        s.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, rcvbuf)
    tls = CTX.wrap_socket(s, server_hostname="127.0.0.1")
    tls.settimeout(read_timeout)
    tls.sendall(request_bytes)
    if read_delay:
        time.sleep(read_delay)
    data = b""
    err = None
    while True:
        try:
            chunk = tls.recv(65536)
        except Exception as exc:  # noqa: BLE001
            err = repr(exc)
            break
        if not chunk:
            break
        data += chunk
    try:
        tls.close()
    except Exception:
        pass
    return data, err


def parse_http(data):
    idx = data.find(b"\r\n\r\n")
    if idx < 0:
        return {"status": None, "headers": {}, "body": data, "head": data[:200]}
    head = data[:idx].decode("latin1", errors="replace")
    lines = head.split("\r\n")
    status = None
    m = re.match(r"HTTP/\d\.\d (\d+)", lines[0]) if lines else None
    if m:
        status = int(m.group(1))
    hdrs = {}
    for line in lines[1:]:
        if ":" in line:
            k, v = line.split(":", 1)
            hdrs[k.strip().lower()] = v.strip()
    return {"status": status, "headers": hdrs, "body": data[idx + 4 :], "head": head[:400]}


def pick_free_port():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind(("0.0.0.0", 0))
    port = s.getsockname()[1]
    s.close()
    return port


def wait_health(port, timeout=15):
    t0 = time.monotonic()
    last = None
    while time.monotonic() - t0 < timeout:
        r = https_request(port, "GET", "/api/health", timeout=1.5)
        if r["status"] == 200:
            return True, r, time.monotonic() - t0
        last = r
        time.sleep(0.15)
    return False, last, time.monotonic() - t0


def main():
    if not EXE.exists():
        raise SystemExit("missing exe " + str(EXE))
    if not (STATIC / "index.html").exists():
        raise SystemExit("missing web/out")
    if TMP.exists():
        shutil.rmtree(TMP)
    TMP.mkdir(parents=True)
    port = pick_free_port()
    stdout_path = TMP / "stdout.log"
    stderr_path = TMP / "stderr.log"
    out_f = open(stdout_path, "wb")
    err_f = open(stderr_path, "wb")
    args = [
        str(EXE), "--data-dir", str(DATA), "--admin-bind", "0.0.0.0",
        "--admin-port", str(port), "--static-dir", str(STATIC),
    ]
    print("START", args, "port", port, flush=True)
    p = subprocess.Popen(
        args, stdout=out_f, stderr=err_f, cwd=str(ROOT), creationflags=subprocess.CREATE_NEW_CONSOLE
    )
    checks = CHECKS
    try:
        ok, health, startup_s = wait_health(port)
        check("startup_health_200", ok and health and health["status"] == 200, {"startup_s": round(startup_s, 2), "body": health["body"].decode("utf-8", "replace") if health else None, "pid": p.pid, "port": port})
        if not ok:
            raise RuntimeError("server did not become healthy")

        # ---- 1. /api/health + security headers + no CORS ----
        r = https_request(port, "GET", "/api/health", headers={"Origin": "https://evil.example", "Connection": "close"})
        body = r["body"].decode("utf-8", "replace")
        check("health_status_200_json", r["status"] == 200 and body == '{"status":"ok","version":"0.1.0"}', body)
        check("health_security_headers_no_cors", sec_headers_ok(r["headers"]), {k: r["headers"].get(k) for k in ("x-content-type-options", "x-frame-options", "referrer-policy", "content-type")})
        check("health_no_cors_with_origin", not any(k.startswith("access-control-") for k in r["headers"]), {k: v for k, v in r["headers"].items() if k.startswith("access-control-")})
        r = https_request(port, "OPTIONS", "/api/health", headers={"Origin": "https://evil.example", "Access-Control-Request-Method": "GET", "Access-Control-Request-Headers": "content-type"})
        check("options_no_cors_not_200", r["status"] != 200 and not any(k.startswith("access-control-") for k in r["headers"]), {"status": r["status"], "headers": {k: v for k, v in r["headers"].items() if k.startswith("access-control-")}})

        # ---- 2. dual-stack / IPv6 behavior ----
        v6 = https_request(port, "GET", "/api/health", host="::1", timeout=3)
        v6_ok = v6["status"] == 200
        # check logs written so far for listener bind lines / IPv6 downgrade warning
        time.sleep(0.2)
        so_now = stdout_path.read_bytes().decode("utf-8", "replace")
        bind_lines = [l for l in so_now.splitlines() if "管理入口 HTTPS 监听已绑定" in l]
        v6_warn = [l for l in so_now.splitlines() if "IPv6" in l and ("降级" in l or "失败" in l)]
        check("dual_stack_or_degradation", (v6_ok and len(bind_lines) >= 2) or (len(v6_warn) >= 1 and len(bind_lines) >= 1), {"ipv6_health": v6["status"], "ipv6_error": v6["error"], "bind_lines": bind_lines, "ipv6_warnings": v6_warn})

        # ---- 3. static real out: pages, path.html/index fallback, RSC dotted mapping, missing RSC, assets ----
        idx_bytes = (STATIC / "index.html").read_bytes()
        cases = [
            ("root_index", "/", idx_bytes, "text/html"),
            ("path_html_instances", "/instances", (STATIC / "instances.html").read_bytes(), "text/html"),
            ("path_html_logs", "/logs", (STATIC / "logs.html").read_bytes(), "text/html"),
            ("path_html_config", "/config", (STATIC / "config.html").read_bytes(), "text/html"),
            ("path_html_metrics", "/metrics", (STATIC / "metrics.html").read_bytes(), "text/html"),
            ("direct_html_instances", "/instances.html", (STATIC / "instances.html").read_bytes(), "text/html"),
            ("spa_index_fallback", "/definitely-not-a-route", idx_bytes, "text/html"),
        ]
        for name, path, expected, ctype in cases:
            r = https_request(port, "GET", path, headers={"Connection": "close"})
            h = r["headers"]
            check("static_" + name, r["status"] == 200 and r["body"] == expected and ctype in h.get("content-type", "") and sec_headers_ok(h),
                  {"path": path, "status": r["status"], "bytes": len(r["body"]), "expected_bytes": len(expected), "content_type": h.get("content-type"), "cache_control": h.get("cache-control"), "sec_headers_ok": sec_headers_ok(h)})
            if path in ("/", "/instances", "/definitely-not-a-route"):
                check("static_nocache_" + name, "no-cache" in h.get("cache-control", ""), {"cache_control": h.get("cache-control")})

        rsc_cases = [
            ("rsc_nested_instances", "/instances/__next.!KGFwcCk.instances.__PAGE__.txt", STATIC / "instances/__next.!KGFwcCk/instances/__PAGE__.txt"),
            ("rsc_root_index", "/__next.!KGFwcCk.__PAGE__.txt", STATIC / "__next.!KGFwcCk/__PAGE__.txt"),
            ("rsc_direct_tree", "/instances/__next._tree.txt", STATIC / "instances/__next._tree.txt"),
        ]
        for name, path, fpath in rsc_cases:
            expected = fpath.read_bytes()
            r = https_request(port, "GET", path, headers={"Connection": "close"})
            check("static_" + name, r["status"] == 200 and r["body"] == expected and sec_headers_ok(r["headers"]),
                  {"path": path, "status": r["status"], "bytes": len(r["body"]), "expected_bytes": len(expected), "content_type": r["headers"].get("content-type"), "cache_control": r["headers"].get("cache-control"), "target": str(fpath.relative_to(STATIC))})
        missing_paths = [
            "/instances/__next.!KGFwcCk.missing.__PAGE__.txt",
            "/missing/__next.!KGFwcCk.__PAGE__.txt",
            "/__next.!KGFwcCk.NOPE.__PAGE__.txt",
        ]
        for i, path in enumerate(missing_paths):
            r = https_request(port, "GET", path, headers={"Connection": "close"})
            check("missing_rsc_404_" + str(i), r["status"] == 404 and r["body"] != idx_bytes and sec_headers_ok(r["headers"]) and "text/plain" in r["headers"].get("content-type", ""),
                  {"path": path, "status": r["status"], "content_type": r["headers"].get("content-type"), "bytes": len(r["body"]), "equals_index": r["body"] == idx_bytes, "body": r["body"][:80].decode("utf-8", "replace")})

        # static asset immutable cache + exact bytes
        asset = sorted((STATIC / "_next/static").rglob("*.js"), key=lambda q: q.stat().st_size, reverse=True)[0]
        asset_url = "/" + asset.relative_to(STATIC).as_posix()
        r = https_request(port, "GET", asset_url, headers={"Connection": "close"})
        cc = r["headers"].get("cache-control", "")
        check("static_immutable_asset", r["status"] == 200 and r["body"] == asset.read_bytes() and "immutable" in cc and "max-age=31536000" in cc and sec_headers_ok(r["headers"]),
              {"path": asset_url, "status": r["status"], "bytes": len(r["body"]), "cache_control": cc, "content_type": r["headers"].get("content-type")})

        # API unknown 404 JSON, POST 405, HEAD semantics
        r = https_request(port, "GET", "/api/unknown", headers={"Connection": "close"})
        j = r["body"].decode("utf-8", "replace")
        check("unknown_api_404_json", r["status"] == 404 and "application/json" in r["headers"].get("content-type", "") and '"code":"NOT_FOUND"' in j and sec_headers_ok(r["headers"]), {"status": r["status"], "content_type": r["headers"].get("content-type"), "body": j[:140]})
        r = https_request(port, "POST", "/api/health", headers={"Connection": "close", "Origin": "https://evil.example"})
        check("post_api_health_405_no_cors", r["status"] == 405 and sec_headers_ok(r["headers"]), {"status": r["status"], "allow": r["headers"].get("allow")})
        r = https_request(port, "HEAD", "/", headers={"Connection": "close"})
        cl = r["headers"].get("content-length")
        check("head_root_200_empty_body_content_length", r["status"] == 200 and r["body"] == b"" and cl == str(len(idx_bytes)), {"status": r["status"], "body_len": len(r["body"]), "content_length": cl, "expected": len(idx_bytes)})
        r = https_request(port, "POST", "/", headers={"Connection": "close"})
        check("post_static_405_allow", r["status"] == 405 and r["headers"].get("allow", "").replace(" ", "") == "GET,HEAD", {"status": r["status"], "allow": r["headers"].get("allow")})

        # ---- 4. traversal rejection + plaintext HTTP ----
        traversal = [
            "/../Cargo.toml",
            "/%2e%2e/Cargo.toml",
            "/..%2fCargo.toml",
            "/..%5cCargo.toml",
            "/%2e%2e%5cCargo.toml",
            "/C:%5cWindows/win.ini",
            "/%00",
        ]
        for i, path in enumerate(traversal):
            req = f"GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n".encode("latin1")
            data, err = raw_tls_exchange(port, req)
            parsed = parse_http(data)
            text = parsed["body"].decode("latin1", "replace")
            bad_content = any(marker in text for marker in ("[workspace]", "[fonts]", "members =", "package.name"))
            ok = parsed["status"] == 400 and not bad_content and parsed["headers"].get("x-content-type-options") == "nosniff" and parsed["headers"].get("x-frame-options") == "DENY"
            check("traversal_400_no_leak_" + str(i), ok, {"path": path, "status": parsed["status"], "body": text[:90], "headers_sec": {k: parsed["headers"].get(k) for k in ("x-content-type-options", "x-frame-options", "referrer-policy")}, "err": err})

        # plaintext HTTP sent to TLS port: must be rejected without any HTTP response bytes
        s = socket.create_connection(("127.0.0.1", port), timeout=5)
        s.settimeout(3)
        s.sendall(b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        plain_data = b""
        plain_err = None
        try:
            while True:
                chunk = s.recv(4096)
                if not chunk:
                    break
                plain_data += chunk
        except Exception as exc:  # noqa: BLE001
            plain_err = repr(exc)
        s.close()
        # rustls may answer a plaintext HTTP request with a TLS alert record (content type 0x15) and
        # close; the contract is that no HTTP response bytes are ever produced.
        is_tls_alert_or_empty = len(plain_data) == 0 or (plain_data[0] == 0x15 and len(plain_data) <= 16)
        check("plaintext_http_rejected", b"HTTP/" not in plain_data and b"200" not in plain_data and is_tls_alert_or_empty, {"bytes": len(plain_data), "hex": plain_data.hex(), "err": plain_err})

        # ---- 5. dataDir artifacts ----
        def tree(base):
            return sorted(str(q.relative_to(base)).replace("\\", "/") for q in base.rglob("*") if q.is_file())
        files_before = tree(DATA)
        server_json = json.loads((DATA / "server.json").read_text(encoding="utf-8"))
        crt = DATA / "tls" / "self-signed.crt"
        key = DATA / "tls" / "self-signed.key"
        logf = DATA / "logs" / "server.log"
        mdb = DATA / "metrics" / "metrics.db"
        audit_dir = DATA / "audit"
        check("datadir_server_json_valid", isinstance(server_json, dict) and "adminPort" in server_json and "logRetentionDays" in server_json, {k: server_json.get(k) for k in ("adminBind", "adminPort", "logLevel", "logRetentionDays", "metricsEnabled", "sessionTtlSeconds")})
        check("datadir_tls_self_signed_pem", crt.exists() and key.exists() and crt.stat().st_size > 300 and key.stat().st_size > 200 and crt.read_bytes().lstrip().startswith(b"-----BEGIN CERTIFICATE-----") and b"PRIVATE KEY-----" in key.read_bytes(), {"crt": crt.stat().st_size if crt.exists() else None, "key": key.stat().st_size if key.exists() else None})
        check("datadir_logs_metrics_audit", logf.exists() and logf.stat().st_size > 0 and mdb.exists() and mdb.stat().st_size > 0 and audit_dir.is_dir(), {"files": files_before, "log_bytes": logf.stat().st_size if logf.exists() else None, "metrics_db_bytes": mdb.stat().st_size if mdb.exists() else None, "audit_is_dir": audit_dir.is_dir()})
        log_txt = logf.read_bytes().decode("utf-8", "replace")
        check("startup_logs_in_file", "httpx-server 启动" in log_txt and "httpx-server 就绪" in log_txt, {"log_lines": len(log_txt.splitlines()), "log_bytes": len(log_txt.encode())})

        # ---- 6. default 10s slow TLS + slow HTTP header timeouts, health stays 200 ----
        slow = {}
        def slow_tls_probe():
            s = socket.create_connection(("127.0.0.1", port), timeout=5)
            s.settimeout(15)
            s.sendall(b"\x16\x03\x01\x00\x40\x01")  # partial TLS ClientHello, never completed
            t0 = time.monotonic()
            data = b""
            err = None
            while True:
                try:
                    chunk = s.recv(1024)
                except Exception as exc:  # noqa: BLE001
                    err = repr(exc)
                    break
                if not chunk:
                    break
                data += chunk
            slow["tls"] = {"elapsed_s": round(time.monotonic() - t0, 3), "bytes": len(data), "err": err}
            s.close()
        def slow_header_probe():
            s = socket.create_connection(("127.0.0.1", port), timeout=5)
            tls = CTX.wrap_socket(s, server_hostname="127.0.0.1")
            tls.settimeout(15)
            tls.sendall(b"GET /api/health HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Slow: ")  # incomplete header
            t0 = time.monotonic()
            data = b""
            err = None
            while True:
                try:
                    chunk = tls.recv(1024)
                except Exception as exc:  # noqa: BLE001
                    err = repr(exc)
                    break
                if not chunk:
                    break
                data += chunk
            slow["header"] = {"elapsed_s": round(time.monotonic() - t0, 3), "bytes": len(data), "err": err}
            try:
                tls.close()
            except Exception:
                pass
        th1 = threading.Thread(target=slow_tls_probe, name="slow-tls")
        th2 = threading.Thread(target=slow_header_probe, name="slow-header")
        th1.start()
        th2.start()
        time.sleep(0.5)
        normal_during = []
        for _ in range(2):
            t0 = time.monotonic()
            r = https_request(port, "GET", "/api/health", timeout=3)
            normal_during.append({"status": r["status"], "elapsed_ms": round((time.monotonic() - t0) * 1000, 1)})
        check("health_200_while_slow_connections_pending", all(x["status"] == 200 for x in normal_during), normal_during)
        th1.join(timeout=16)
        th2.join(timeout=16)
        tls_res = slow.get("tls", {})
        hdr_res = slow.get("header", {})
        check("slow_tls_partial_clienthello_times_out_10s", 8.5 <= tls_res.get("elapsed_s", 0) <= 12.5 and tls_res.get("bytes", 999) == 0, tls_res)
        check("slow_incomplete_header_times_out_10s", 8.5 <= hdr_res.get("elapsed_s", 0) <= 12.5 and hdr_res.get("bytes", 999) == 0, hdr_res)
        r = https_request(port, "GET", "/api/health", timeout=3)
        check("health_200_after_slow_connections_closed", r["status"] == 200, {"status": r["status"]})

        # ---- 7. default max_connections=256: fill slots, 257th rejected, release one -> health works ----
        idle = []
        limit_exc = None
        try:
            for _ in range(256):
                s = socket.create_connection(("127.0.0.1", port), timeout=3)
                idle.append(s)
        except Exception as exc:  # noqa: BLE001
            limit_exc = repr(exc)
        time.sleep(0.6)
        over = https_request(port, "GET", "/api/health", timeout=2.5)
        over_rejected = over["status"] != 200
        if idle:
            idle.pop().close()
        time.sleep(0.35)
        after_release = https_request(port, "GET", "/api/health", timeout=4)
        for s in idle:
            try:
                s.close()
            except Exception:
                pass
        time.sleep(0.35)
        after_all = https_request(port, "GET", "/api/health", timeout=4)
        check("max_connections_256_rejects_257th", len(idle) + 1 == 256 and over_rejected, {"idle_opened": 256, "opened_remaining": len(idle), "open_exc": limit_exc, "over_status": over["status"], "over_error": over["error"]})
        check("connection_slot_released_after_close", after_release["status"] == 200, {"status": after_release["status"], "error": after_release["error"]})
        check("health_200_after_idle_connections_closed", after_all["status"] == 200, {"status": after_all["status"]})

        # ---- 8. real CTRL_C_EVENT graceful shutdown with in-flight large response ----
        # snapshot pre-signal metrics/log state
        mdb_before = {"size": mdb.stat().st_size, "sha256": sha(mdb)}
        log_before = {"size": logf.stat().st_size, "sha256": sha(logf)}
        big = asset
        big_url = "/" + big.relative_to(STATIC).as_posix()
        big_expected = big.read_bytes()
        inflight = socket.create_connection(("127.0.0.1", port), timeout=5)
        inflight.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 4096)
        inflight_tls = CTX.wrap_socket(inflight, server_hostname="127.0.0.1")
        inflight_tls.settimeout(12)
        # Big response: do not read yet so the response write is still in flight when signal arrives.
        inflight_tls.sendall(f"GET {big_url} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n".encode())
        time.sleep(0.35)
        t_sig = time.monotonic()
        helper = subprocess.run([sys.executable, str(HELPER), str(p.pid)], capture_output=True, text=True, timeout=10)
        signal_delivery = {"helper_rc": helper.returncode, "stdout": helper.stdout.strip(), "stderr": helper.stderr.strip()}
        time.sleep(0.35)  # let graceful_shutdown begin while response is unread/in flight
        if helper.returncode == 0:
            inflight_data = b""
            inflight_err = None
            try:
                while True:
                    chunk = inflight_tls.recv(65536)
                    if not chunk:
                        break
                    inflight_data += chunk
            except Exception as exc:  # noqa: BLE001
                inflight_err = repr(exc)
            try:
                inflight_tls.close()
            except Exception:
                pass
            parsed = parse_http(inflight_data)
            check("inflight_large_response_completes_after_ctrl_c", parsed["status"] == 200 and parsed["body"] == big_expected and parsed["body"] != idx_bytes, {"path": big_url, "status": parsed["status"], "bytes": len(parsed["body"]), "expected_bytes": len(big_expected), "exact": parsed["body"] == big_expected, "err": inflight_err})
        else:
            try:
                inflight_tls.close()
            except Exception:
                pass
            check("inflight_large_response_completes_after_ctrl_c", False, {"reason": "signal helper failed", "helper": signal_delivery})
        try:
            exit_code = p.wait(timeout=15)
            exit_elapsed = round(time.monotonic() - t_sig, 3)
        except subprocess.TimeoutExpired:
            exit_code = "TIMEOUT"
            exit_elapsed = round(time.monotonic() - t_sig, 3)
            p.kill()
            p.wait()
        out_f.flush()
        err_f.flush()
        stdout_txt = stdout_path.read_bytes().decode("utf-8", "replace")
        stderr_txt = stderr_path.read_bytes().decode("utf-8", "replace")
        (TMP / "stdout-tail.txt").write_text("\n".join(stdout_txt.splitlines()[-30:]) + "\n", encoding="utf-8")
        check("real_ctrl_c_graceful_exit_0", signal_delivery["helper_rc"] == 0 and exit_code == 0 and "收到退出信号，开始优雅关闭" in stdout_txt and "httpx-server 已关闭" in stdout_txt,
              {"signal": signal_delivery, "exit_code": exit_code, "exit_elapsed_s": exit_elapsed, "log_lines": len(stdout_txt.splitlines()), "stderr_bytes": len(stderr_txt.encode())})
        # order in log: signal line before closed line and before process exit
        check("shutdown_log_order", stdout_txt.find("收到退出信号，开始优雅关闭") >= 0 and stdout_txt.find("httpx-server 已关闭") > stdout_txt.find("收到退出信号，开始优雅关闭"), {"tail": stdout_txt.splitlines()[-3:]})
        # final metrics snapshot persisted; log flush complete
        mdb_after = {"size": mdb.stat().st_size, "sha256": sha(mdb)}
        log_txt_after = logf.read_bytes().decode("utf-8", "replace")
        log_after = {"size": logf.stat().st_size, "sha256": sha(logf)}
        check("final_metrics_snapshot_persisted", mdb.exists() and mdb.stat().st_size > 0 and mdb_after["sha256"] != mdb_before["sha256"], {"before": mdb_before, "after": mdb_after})
        check("logs_flushed_shutdown_marker", "httpx-server 已关闭" in log_txt_after and "收到退出信号，开始优雅关闭" in log_txt_after and log_after["size"] > log_before["size"], {"before": log_before, "after": log_after, "last_lines": log_txt_after.splitlines()[-3:]})
        # port released / no surviving process
        released = False
        bind_err = None
        try:
            probe = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            probe.bind(("127.0.0.1", port))
            probe.close()
            released = True
        except Exception as exc:  # noqa: BLE001
            bind_err = repr(exc)
        tl = subprocess.run(["tasklist", "/FI", f"PID eq {p.pid}", "/NH"], capture_output=True, text=True, timeout=10)
        task_text = (tl.stdout or "").strip()
        still_alive = str(p.pid) in task_text
        check("port_released_after_exit", released, {"port": port, "bind_error": bind_err})
        check("no_residual_process", p.poll() is not None and not still_alive, {"pid": p.pid, "poll": p.poll(), "tasklist": task_text[:160]})
        files_after = tree(DATA)
        (TMP / "datadir-files.json").write_text(json.dumps({"before": files_before, "after": files_after, "server_json": server_json}, ensure_ascii=False, indent=2), encoding="utf-8")
        summary = {"when": datetime.datetime.now().astimezone().isoformat(timespec="seconds"), "port": port, "pid": p.pid, "checks_total": len(checks), "checks_passed": sum(1 for c in checks if c["ok"]), "checks_failed": sum(1 for c in checks if not c["ok"]), "slow": slow, "normal_during_slow": normal_during, "in_flight_asset": big_url, "data_files_before": files_before, "data_files_after": files_after, "metrics_db_before": mdb_before, "metrics_db_after": mdb_after}
    except Exception as exc:  # noqa: BLE001
        check("harness_exception", False, repr(exc))
        if p.poll() is None:
            try:
                helper = subprocess.run([sys.executable, str(HELPER), str(p.pid)], capture_output=True, text=True, timeout=10)
                p.wait(timeout=10)
            except Exception:
                p.kill()
                p.wait()
        summary = {"when": datetime.datetime.now().astimezone().isoformat(timespec="seconds"), "port": port, "pid": p.pid, "checks_total": len(checks), "checks_passed": sum(1 for c in checks if c["ok"]), "checks_failed": sum(1 for c in checks if not c["ok"]), "exception": repr(exc)}
    finally:
        try:
            out_f.close()
            err_f.close()
        except Exception:
            pass
    (EV / "e2e-results.json").write_text(json.dumps({"summary": summary, "checks": checks}, ensure_ascii=False, indent=2), encoding="utf-8")
    print("SUMMARY", json.dumps({"total": len(checks), "passed": sum(1 for c in checks if c["ok"]), "failed": sum(1 for c in checks if not c["ok"])}, ensure_ascii=False), flush=True)
    return 0 if all(c["ok"] for c in checks) else 1


if __name__ == "__main__":
    sys.exit(main())
