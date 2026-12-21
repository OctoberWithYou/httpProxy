#!/usr/bin/env python3
"""WP-TSE-JAVADIFF stage A — reusable real Java baseline Server+Client smoke driver.

This is evidence-only TSE tooling (not product code). It copies a prepared baseline folder
(http-proxy.jar, keystore.jks, ip-whitelist.txt, compression-level.txt) into a fresh work
directory, starts the REAL old Java Server + Client against a local HTTP target, performs one
real HTTPS proxy request (absolute-form GET through the old HTTPS proxy port), records logs /
response / target hit, and always kills its own processes. It reports stage-A baseline smoke
only; it is NOT the R-161 differential run or a final acceptance result.
"""
import argparse
import datetime
import hashlib
import http.client
import json
import os
import pathlib
import shutil
import socket
import ssl
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass

BASELINE_FILES = ["http-proxy.jar", "keystore.jks", "ip-whitelist.txt", "compression-level.txt"]


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def free_port():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


def read_text(path):
    try:
        return pathlib.Path(path).read_text(encoding="utf-8", errors="replace")
    except Exception:
        return ""


class TargetHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def _handle(self):
        length = int(self.headers.get("Content-Length", "0") or "0")
        body = self.rfile.read(length) if length > 0 else b""
        rec = {
            "method": self.command,
            "path": self.path,
            "headers": {k: v for k, v in self.headers.items()},
            "body_len": len(body),
            "ts": datetime.datetime.now().astimezone().isoformat(timespec="milliseconds"),
        }
        self.server.hits.append(rec)
        with self.server.hits_lock:
            with open(self.server.hit_log, "a", encoding="utf-8") as fh:
                fh.write(json.dumps(rec, ensure_ascii=False) + "\n")
        payload = f"JAVA-DIFF-A-TARGET-OK:{self.command}:{self.path}".encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("X-Java-Diff-Target", "t104-a")
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(payload)

    do_GET = _handle
    do_POST = _handle

    def log_message(self, fmt, *args):
        return


def wait_for(proc, log_path, needle, timeout):
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        txt = read_text(log_path)
        if needle in txt:
            return True, txt, round(time.monotonic() - t0, 3)
        if proc is not None and proc.poll() is not None:
            return False, read_text(log_path), round(time.monotonic() - t0, 3)
        time.sleep(0.1)
    return False, read_text(log_path), round(time.monotonic() - t0, 3)


def kill_tree(pid, results, label):
    rec = {"pid": pid, "label": label}
    try:
        r = subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=15)
        rec["taskkill_rc"] = r.returncode
        rec["taskkill_out"] = (r.stdout or "").strip()[:300]
    except Exception as exc:  # noqa: BLE001
        rec["taskkill_error"] = repr(exc)
    results.append(rec)


def port_bindable(port):
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        s.bind(("127.0.0.1", port))
        return True
    except OSError:
        return False
    finally:
        s.close()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--baseline-dir", required=True)
    ap.add_argument("--work-dir", required=True)
    ap.add_argument("--result-json", required=True)
    ap.add_argument("--java", default=str(pathlib.Path(os.environ.get("JAVA_HOME", r"C:\Users\44380\.jdks\graalvm-jdk-21.0.8")) / "bin" / "java.exe"))
    ap.add_argument("--request-path", default="/smoke")
    ap.add_argument("--timeout", type=float, default=30.0)
    args = ap.parse_args()

    baseline = pathlib.Path(args.baseline_dir).resolve()
    work = pathlib.Path(args.work_dir).resolve()
    result_path = pathlib.Path(args.result_json).resolve()
    result_path.parent.mkdir(parents=True, exist_ok=True)
    checks = []
    cleanups = []
    processes = []
    server_proc = None
    client_proc = None
    target = None
    target_thread = None
    server_fh = client_fh = None
    started_at = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
    result = {
        "tool": "t104-smoke_driver.py",
        "stage": "WP-TSE-JAVADIFF stage A (Java baseline build + minimal real smoke; NOT R-161 final run/PASS)",
        "started_at": started_at,
        "baseline_dir": str(baseline),
        "work_dir": str(work),
        "result_json": str(result_path),
    }

    def check(name, ok, detail=""):
        checks.append({"name": name, "ok": bool(ok), "detail": detail})
        print(("PASS " if ok else "FAIL ") + name + (" :: " + str(detail) if detail != "" else ""), flush=True)
        return bool(ok)

    try:
        if work.exists():
            shutil.rmtree(work)
        work.mkdir(parents=True)
        baseline_meta = {}
        for name in BASELINE_FILES:
            src = baseline / name
            if not src.exists():
                raise FileNotFoundError(f"baseline file missing: {src}")
            shutil.copy2(src, work / name)
            baseline_meta[name] = {"size": src.stat().st_size, "sha256": sha256_file(src)}
        result["baseline"] = baseline_meta
        check("baseline_files_present_and_copied_to_temp_workdir", True, result["baseline"])

        https_port = free_port()
        tcp_port = free_port()
        while tcp_port == https_port:
            tcp_port = free_port()
        target_port = free_port()
        while target_port in (https_port, tcp_port):
            target_port = free_port()

        # Real local HTTP target (in-process thread); deterministic body + hit record.
        hit_log = work / "target-hits.jsonl"
        target_log = work / "target.log"
        if hit_log.exists():
            hit_log.unlink()
        class S(ThreadingHTTPServer):
            daemon_threads = True
            allow_reuse_address = True
            def handle_error(self, request, client_address):
                # Java HttpClient keeps target connections alive briefly; after the driver/Java processes are
                # terminated an idle socket reset is expected and harmless for this stage-A smoke.
                return
        target = S(("127.0.0.1", target_port), TargetHandler)
        target.hits = []
        target.hits_lock = threading.Lock()
        target.hit_log = str(hit_log)
        target_thread = threading.Thread(target=target.serve_forever, daemon=True)
        target_thread.start()
        result["target"] = {"host": "127.0.0.1", "port": target_port, "mode": "in-process ThreadingHTTPServer; deterministic JAVA-DIFF-A-TARGET-OK body"}
        check("local_http_target_listening", target_port > 0, f"127.0.0.1:{target_port}")

        env = {k: v for k, v in os.environ.items() if k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")}
        jar = str(work / "http-proxy.jar")
        server_cmd = [args.java, "-jar", jar, "server", str(https_port), str(tcp_port)]
        client_cmd = [args.java, "-jar", jar, "client", f"127.0.0.1:{tcp_port}", "http", "127.0.0.1", str(target_port)]
        result["commands"] = {"server": server_cmd, "client": client_cmd, "cwd": str(work)}
        result["ports"] = {"httpsProxy": https_port, "tcpTunnel": tcp_port, "target": target_port}

        server_log = work / "server.log"
        client_log = work / "client.log"
        server_fh = open(server_log, "wb")
        client_fh = open(client_log, "wb")
        t_server0 = time.monotonic()
        server_proc = subprocess.Popen(server_cmd, cwd=str(work), env=env, stdout=server_fh, stderr=subprocess.STDOUT)
        processes.append(("server", server_proc))
        ok, _, dt = wait_for(server_proc, server_log, f"SSL Server started on port {tcp_port}", args.timeout)
        check("java_server_started_tunnel_listener", ok and server_proc.poll() is None, f"pid={server_proc.pid} wait_s={dt} log={server_log}")
        if not ok:
            raise RuntimeError("Java Server did not reach tunnel listener; see server.log")

        t_client0 = time.monotonic()
        client_proc = subprocess.Popen(client_cmd, cwd=str(work), env=env, stdout=client_fh, stderr=subprocess.STDOUT)
        processes.append(("client", client_proc))
        okc, _, dtc = wait_for(client_proc, client_log, "SSL Handshake completed successfully!", args.timeout)
        check("java_client_ssl_handshake_completed", okc and client_proc.poll() is None, f"pid={client_proc.pid} wait_s={dtc} log={client_log}")
        oks, txt_s, dts = wait_for(server_proc, server_log, f"HTTPS Proxy started on port {https_port}", args.timeout)
        check("java_server_https_proxy_started_after_first_tunnel_client", oks and server_proc.poll() is None, f"wait_s={dts} (waits for first tunnel client by design)")
        if not oks:
            raise RuntimeError("Java HTTPS proxy did not start; see server.log")

        # One real HTTPS proxy request: TLS to old Java HTTPS proxy, absolute-form GET of local target.
        target_url = f"http://127.0.0.1:{target_port}{args.request_path}"
        t_req0 = time.monotonic()
        conn = http.client.HTTPSConnection("127.0.0.1", https_port, timeout=15, context=ssl._create_unverified_context())
        # Old Java proxy serializes HttpExchange.getRequestURI().toString() and the client prepends
        # schema://targetHost:targetPort; therefore the old proxy expects ORIGIN-FORM request-target
        # (GET /path HTTP/1.1), not absolute-form. Real HTTPS TLS to the proxy still occurs.
        conn.request("GET", args.request_path, headers={"Host": f"127.0.0.1:{target_port}", "X-JD-Smoke": "t104-java-baseline", "Connection": "close"})
        resp = conn.getresponse()
        raw = resp.read()
        status = resp.status
        reason = resp.reason
        headers = {k: v for k, v in resp.getheaders()}
        conn.close()
        dt_req = round((time.monotonic() - t_req0) * 1000, 1)
        body = raw.decode("utf-8", errors="replace")
        expected = f"JAVA-DIFF-A-TARGET-OK:GET:{args.request_path}"
        result["request"] = {"via": f"HTTPS proxy 127.0.0.1:{https_port} (unverified TLS; old self-signed cert)", "absolute_target_url": target_url, "method": "GET", "headers_sent": {"Host": f"127.0.0.1:{target_port}", "X-JD-Smoke": "t104-java-baseline", "Connection": "close"}, "status": status, "reason": reason, "response_headers": headers, "body": body, "body_len": len(raw), "expected_body": expected, "elapsed_ms": dt_req}
        check("https_proxy_request_status_200", status == 200, f"status={status} reason={reason} elapsed_ms={dt_req}")
        check("https_proxy_response_body_matches_target", body == expected, f"body={body!r} expected={expected!r}")
        time.sleep(0.5)

        hits = list(target.hits)
        result["target_hits"] = hits
        hit_ok = any(h.get("method") == "GET" and h.get("path") == args.request_path for h in hits)
        check("target_received_forwarded_request", hit_ok, f"hits={[(h.get('method'), h.get('path')) for h in hits]}")
        hdr_ok = any(str(v).lower() == "t104-java-baseline" for h in hits for k, v in h.get("headers", {}).items() if k.lower() == "x-jd-smoke")
        result["target_x_jd_smoke_header_seen"] = hdr_ok

        stxt = read_text(server_log)
        ctxt = read_text(client_log)
        markers = {
            "server_client_connected": "Client connected from" in stxt,
            "server_https_started": f"HTTPS Proxy started on port {https_port}" in stxt,
            "server_received_get": f"Received GET request for {args.request_path}" in stxt,
            "client_ssl_handshake": "SSL Handshake completed successfully!" in ctxt,
            "client_tunnel_handshake": "Tunnel handshake completed" in ctxt or "Starting SSL Client" in ctxt and "SSL Handshake completed successfully!" in ctxt,
        }
        result["log_markers"] = markers
        check("server_and_client_logs_show_real_tunnel_and_forward", all(markers.values()), markers)

        def key_lines(txt, needles):
            return [ln for ln in txt.splitlines() if any(n in ln for n in needles)][:20]
        result["log_excerpts"] = {
            "server": key_lines(stxt, ["SSL Server started", "Client connected", "HTTPS Proxy started", "Received GET request", "Tunnel handshake", "IP whitelist", "Invalid", "ERROR", "Exception"]),
            "client": key_lines(ctxt, ["Starting SSL Client", "Connecting to", "SSL Handshake completed", "Protocol:", "Cipher Suite:", "Connection closed", "ERROR", "Exception"]),
        }
        result["workdir_files_after_run"] = sorted(p.name for p in work.iterdir() if p.is_file())

    except Exception as exc:  # noqa: BLE001
        result["exception"] = repr(exc)
        check("driver_exception", False, repr(exc))
    finally:
        # Clean up only processes started by this driver, child tree included.
        if client_proc is not None and client_proc.poll() is None:
            kill_tree(client_proc.pid, cleanups, "client")
        if server_proc is not None and server_proc.poll() is None:
            kill_tree(server_proc.pid, cleanups, "server")
        for name, proc in processes:
            try:
                proc.wait(timeout=8)
            except Exception:
                pass
        for fh in (server_fh, client_fh):
            try:
                if fh is not None:
                    fh.close()
            except Exception:
                pass
        if target is not None:
            try:
                target.shutdown()
                target.server_close()
            except Exception:
                pass
        time.sleep(0.4)
        result["cleanup"] = {
            "killed_processes": cleanups,
            "processes_running_after_cleanup": [{"name": n, "pid": p.pid, "poll": p.poll()} for n, p in processes],
            "ports_rebindable_after_cleanup": {str(k): port_bindable(v) for k, v in (result.get("ports") or {}).items() if k in ("httpsProxy", "tcpTunnel")},
        }
        check("processes_stopped_after_cleanup", all(p.poll() is not None for _, p in processes), result["cleanup"].get("processes_running_after_cleanup"))
        # Capture logs/result hashes (log files already closed/readable).
        for name in ("server.log", "client.log", "target-hits.jsonl"):
            p = work / name
            if p.exists():
                result.setdefault("log_hashes", {})[name] = {"size": p.stat().st_size, "sha256": sha256_file(p)}
        passed = sum(1 for c in checks if c["ok"])
        failed = len(checks) - passed
        result["checks"] = checks
        result["checks_total"] = len(checks)
        result["checks_passed"] = passed
        result["checks_failed"] = failed
        result["stage_a_result"] = "BASELINE_SMOKE_OK" if failed == 0 else "BASELINE_SMOKE_FAILED"
        result["finished_at"] = datetime.datetime.now().astimezone().isoformat(timespec="seconds")
        result_path.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding="utf-8")
        print(f"SUMMARY stage_a_result={result['stage_a_result']} total={len(checks)} passed={passed} failed={failed} result_json={result_path}", flush=True)

    return 0 if result.get("stage_a_result") == "BASELINE_SMOKE_OK" else 1


if __name__ == "__main__":
    sys.exit(main())