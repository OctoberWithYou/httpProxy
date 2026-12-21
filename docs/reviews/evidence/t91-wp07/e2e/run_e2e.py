"""TSE t91 WP-07 httpx-client real-binary E2E (evidence-only; not a product test).

Uses the actual built target/debug/httpx-client.exe against local real TLS endpoints with a
TSE-generated test CA/server certificate (cryptography library) to verify:
  A. default system roots reject our self-signed CA -> exit 3, no token leak;
  B. --tls-ca + --server-host localhost completes real TLS handshake, then EOF retry/backoff,
     graceful CTRL_BREAK_EVENT during backoff -> exit 0 timely;
  C. --insecure against closed 127.0.0.1:1 stays alive, first line WARN insecure, backoff
     1s/2s logs, correct UTC-millisecond format, no token/files/listening socket; signal exit 0;
     --log-level error suppresses WARN/INFO;
  D. short (<16) and overlong (>128) token -> exit 2 before any TCP connection/auth frame,
     no token leak;
  E. genuine CTRL_BREAK_EVENT during authentication wait (TLS done, CLIENT_HELLO sent, server
     holds without reply) -> exit 0 timely, no token leak, no residual process.

Full real WP-11 server + instance manager integration (AUTH_FAILED/BAD_VERSION/PROTOCOL_ERROR/
INTERNAL/INSTANCE_UNAVAILABLE mappings, authenticated disconnect backoff reset, server stop/
restart) is recorded as a limitation, not claimed as executed here.
"""
import datetime
import ipaddress
import json
import os
import pathlib
import re
import signal
import socket
import ssl
import subprocess
import sys
import threading
import time

from cryptography import x509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID

ROOT = pathlib.Path(r"D:\proxy\new")
EV = ROOT / "docs/reviews/evidence/t91-wp07"
E2E = EV / "e2e"
CERTS = E2E / "certs"
EXE = ROOT / "target/debug/httpx-client.exe"
HELPER = EV / "send_ctrl_c.py"
TOKEN = "TULPATOKEN0123456789ABCDEF"  # valid 16..128, distinctive sentinel
SHORT = "short_secret_12"  # 15 bytes
LONG = "L" * 129
CHECKS = []
try:
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except Exception:
    pass
LINE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z\s+(TRACE|DEBUG|INFO|WARN|ERROR)\s+")


def check(name, ok, detail=""):
    CHECKS.append({"name": name, "ok": bool(ok), "detail": detail})
    print(("PASS " if ok else "FAIL ") + name + (" :: " + str(detail) if detail else ""), flush=True)
    return bool(ok)


def make_certs():
    CERTS.mkdir(parents=True, exist_ok=True)
    ca_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    srv_key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    now = datetime.datetime.now(datetime.timezone.utc)
    ca_name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "TSE t91 Test CA")])
    ca_cert = (
        x509.CertificateBuilder()
        .subject_name(ca_name).issuer_name(ca_name)
        .public_key(ca_key.public_key()).serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
        .add_extension(x509.BasicConstraints(ca=True, path_length=None), critical=True)
        .add_extension(x509.KeyUsage(digital_signature=True, content_commitment=False, key_encipherment=False, data_encipherment=False, key_agreement=False, key_cert_sign=True, crl_sign=True, encipher_only=False, decipher_only=False), critical=True)
        .add_extension(x509.SubjectKeyIdentifier.from_public_key(ca_key.public_key()), critical=False)
        .sign(ca_key, hashes.SHA256())
    )
    srv_name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "localhost")])
    srv_cert = (
        x509.CertificateBuilder()
        .subject_name(srv_name).issuer_name(ca_name)
        .public_key(srv_key.public_key()).serial_number(x509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(days=1)).not_valid_after(now + datetime.timedelta(days=30))
        .add_extension(x509.BasicConstraints(ca=False, path_length=None), critical=True)
        .add_extension(x509.KeyUsage(digital_signature=True, content_commitment=False, key_encipherment=True, data_encipherment=False, key_agreement=False, key_cert_sign=False, crl_sign=False, encipher_only=False, decipher_only=False), critical=True)
        .add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), critical=False)
        .add_extension(x509.SubjectAlternativeName([x509.DNSName("localhost"), x509.IPAddress(ipaddress.IPv4Address("127.0.0.1")), x509.IPAddress(ipaddress.IPv6Address("::1"))]), critical=False)
        .add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(ca_key.public_key()), critical=False)
        .sign(ca_key, hashes.SHA256())
    )
    ca_pem = ca_cert.public_bytes(serialization.Encoding.PEM)
    srv_pem = srv_cert.public_bytes(serialization.Encoding.PEM)
    key_pem = srv_key.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
    (CERTS / "ca.pem").write_bytes(ca_pem)
    (CERTS / "server.crt").write_bytes(srv_pem)
    (CERTS / "server.key").write_bytes(key_pem)
    return ca_pem, srv_pem, key_pem


class TlsServer:
    def __init__(self, mode):
        self.mode = mode
        self.listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.listener.bind(("127.0.0.1", 0))
        self.listener.listen(16)
        self.listener.settimeout(0.2)
        self.port = self.listener.getsockname()[1]
        self.stop = threading.Event()
        self.tls_ok = 0
        self.tls_errors = 0
        self.bytes_received = 0
        self.auth_waiting = threading.Event()
        self.versions = []
        self.thread = threading.Thread(target=self._run, daemon=True)

    def _run(self):
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(str(CERTS / "server.crt"), str(CERTS / "server.key"))
        ctx.minimum_version = ssl.TLSVersion.TLSv1_2
        while not self.stop.is_set():
            try:
                conn, _ = self.listener.accept()
            except socket.timeout:
                continue
            except OSError:
                break
            try:
                conn.settimeout(3.0)
                tls = ctx.wrap_socket(conn, server_side=True)
                self.tls_ok += 1
                self.versions.append(tls.version())
                if self.mode == "hold":
                    try:
                        data = tls.recv(4096)
                        self.bytes_received += len(data)
                        if data:
                            self.auth_waiting.set()
                        # Hold the connection in authentication wait without replying.
                        tls.settimeout(0.2)
                        while not self.stop.is_set():
                            try:
                                more = tls.recv(4096)
                                if not more:
                                    break
                                self.bytes_received += len(more)
                            except socket.timeout:
                                continue
                            except Exception:
                                break
                    except Exception:
                        pass
                else:
                    # Read whatever arrives briefly (CLIENT_HELLO if client got past TLS), then close.
                    tls.settimeout(0.4)
                    try:
                        data = tls.recv(4096)
                        self.bytes_received += len(data)
                    except Exception:
                        pass
                    time.sleep(0.15)
                try:
                    tls.close()
                except Exception:
                    pass
            except Exception:
                self.tls_errors += 1
                try:
                    conn.close()
                except Exception:
                    pass
            if self.mode != "hold":
                continue

    def start(self):
        self.thread.start()
        return self

    def close(self):
        self.stop.set()
        try:
            self.listener.close()
        except Exception:
            pass
        self.thread.join(timeout=2)


def launch(name, args, token, extra_env=None):
    run_dir = E2E / ("run-" + name)
    if run_dir.exists():
        for q in run_dir.iterdir():
            if q.is_file():
                q.unlink()
    else:
        run_dir.mkdir(parents=True)
    env = {k: v for k, v in os.environ.items() if k != "HTTPPROXY_TUNNEL_TOKEN"}
    if token is not None:
        env["HTTPPROXY_TUNNEL_TOKEN"] = token
    if extra_env:
        env.update(extra_env)
    out_path = run_dir / "stdout.log"
    err_path = run_dir / "stderr.log"
    out_f = open(out_path, "wb")
    err_f = open(err_path, "wb")
    p = subprocess.Popen([str(EXE)] + args, stdout=out_f, stderr=err_f, cwd=str(run_dir), env=env, creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
    return {"name": name, "proc": p, "run_dir": run_dir, "out_path": out_path, "err_path": err_path, "out_f": out_f, "err_f": err_f, "started": time.monotonic(), "args": args}


def read_text(path):
    try:
        return path.read_bytes().decode("utf-8", errors="replace")
    except Exception:
        return ""


def wait_log(ctx, needle, timeout=8.0):
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        txt = read_text(ctx["out_path"])
        if needle in txt:
            return True, txt, time.monotonic() - t0
        if ctx["proc"].poll() is not None:
            return False, read_text(ctx["out_path"]), time.monotonic() - t0
        time.sleep(0.05)
    return False, read_text(ctx["out_path"]), time.monotonic() - t0


def finish(ctx, timeout=8.0):
    try:
        rc = ctx["proc"].wait(timeout=timeout)
        timed_out = False
    except subprocess.TimeoutExpired:
        rc = ctx["proc"].poll()
        timed_out = True
    for f in (ctx["out_f"], ctx["err_f"]):
        try:
            f.flush(); f.close()
        except Exception:
            pass
    return {"rc": rc, "timed_out": timed_out, "out": read_text(ctx["out_path"]), "err": read_text(ctx["err_path"]), "files": sorted(q.name for q in ctx["run_dir"].iterdir() if q.is_file() and q.name not in ("stdout.log", "stderr.log"))}


def send_break(ctx):
    t0 = time.monotonic()
    try:
        os.kill(ctx["proc"].pid, signal.CTRL_BREAK_EVENT)
    except Exception as exc:  # noqa: BLE001
        return {"sent": False, "error": repr(exc), "rc": None, "elapsed": None}
    res = finish(ctx, timeout=6.0)
    res["elapsed"] = round(time.monotonic() - t0, 3)
    res["sent"] = True
    return res


def no_token(out, err, files_text, token=TOKEN):
    blobs = [out or "", err or ""] + list(files_text or [])
    return all(token not in b for b in blobs)


def line_format_ok(out):
    lines = [l for l in (out or "").splitlines() if l.strip()]
    bad = [l for l in lines if not LINE_RE.match(l)]
    return len(lines) > 0 and not bad, bad[:3]


def main():
    if not EXE.exists():
        raise SystemExit("missing exe")
    (E2E / "run-A-systemroot").mkdir(parents=True, exist_ok=True)
    # regenerate certs for this run
    make_certs()
    all_outputs = []
    summary = {}

    # ---------- A: system roots reject our test CA -> exit 3 ----------
    srv = TlsServer("close_after_tls").start()
    ctx = launch("A-systemroot", ["--server-host", "localhost", "--server-port", str(srv.port), "--client-id", "tse-sysroot"], TOKEN)
    try:
        rc = ctx["proc"].wait(timeout=10)
        res = finish(ctx, timeout=1)
    except subprocess.TimeoutExpired:
        res = send_break(ctx)
    srv.close()
    all_outputs.append(res["out"])
    fmt_ok, bad = line_format_ok(res["out"])
    check("A_system_root_self_signed_exit_3", res["rc"] == 3 and not res.get("timed_out"), {"rc": res["rc"], "out": res["out"][:900], "err": res["err"][:300], "server_tls_ok": srv.tls_ok, "server_tls_errors": srv.tls_errors})
    check("A_no_token_and_no_files_and_line_format", no_token(res["out"], res["err"], []) and not res["files"] and fmt_ok, {"files": res["files"], "line_format_ok": fmt_ok, "bad_lines": bad, "token_in_out": TOKEN in res["out"], "token_in_err": TOKEN in res["err"]})
    summary["A"] = {"rc": res["rc"], "stdout_lines": res["out"].splitlines()[:6], "tls_ok": srv.tls_ok, "tls_errors": srv.tls_errors}

    # ---------- B: --tls-ca + localhost TLS handshake completes, EOF -> retry/backoff, signal exit 0 ----------
    srv = TlsServer("close_after_tls").start()
    ctx = launch("B-tlsca", ["--server-host", "localhost", "--server-port", str(srv.port), "--tls-ca", str(CERTS / "ca.pem"), "--client-id", "tse-tlsca-01", "--log-level", "info"], TOKEN)
    ok_tls, txt_tls, dt_tls = wait_log(ctx, "TLS 握手完成", timeout=6)
    ok_retry, txt_retry, dt_retry = wait_log(ctx, "退避重试", timeout=8)
    sig = send_break(ctx)
    srv.close()
    all_outputs.append(sig["out"])
    fmt_ok, bad = line_format_ok(sig["out"])
    check("B_tls_ca_localhost_handshake_completed", ok_tls and srv.tls_ok >= 1 and "TLS 握手完成" in txt_tls and TOKEN not in txt_tls, {"tls_log_found": ok_tls, "tls_log_s": round(dt_tls, 2), "server_tls_ok": srv.tls_ok, "tls_versions": srv.versions[:3], "server_bytes_received": srv.bytes_received, "log": txt_tls[:900]})
    check("B_eof_retry_then_ctrl_break_exit_0", ok_retry and sig.get("sent") and sig["rc"] == 0 and not sig.get("timed_out") and sig.get("elapsed", 99) < 3.0, {"retry_found": ok_retry, "retry_delay_s": round(dt_retry, 2), "signal_elapsed_s": sig.get("elapsed"), "rc": sig["rc"], "err": sig["err"][:200]})
    check("B_graceful_log_and_no_token_format", "收到退出信号" in sig["out"] and TOKEN not in sig["out"] and TOKEN not in sig["err"] and not sig["files"] and fmt_ok, {"has_graceful": "收到退出信号" in sig["out"], "files": sig["files"], "fmt_ok": fmt_ok, "bad": bad, "tail": sig["out"].splitlines()[-4:]})
    summary["B"] = {"tls_log_s": round(dt_tls, 2), "retry_s": round(dt_retry, 2), "signal": {"rc": sig["rc"], "elapsed": sig.get("elapsed")}, "lines": sig["out"].splitlines()[:12]}

    # ---------- C: --insecure against closed 127.0.0.1:1, alive, WARN first line, backoff 1s/2s, no listen/token/files ----------
    # confirm port 1 closed
    port1_closed = False
    try:
        s = socket.create_connection(("127.0.0.1", 1), timeout=0.5)
        s.close()
    except Exception:
        port1_closed = True
    ctx = launch("C-insecure", ["--server-host", "127.0.0.1", "--server-port", "1", "--insecure", "--client-id", "tse-insecure-02"], TOKEN, extra_env={"RUST_LOG": "trace"})
    ok_r1, _, dt_r1 = wait_log(ctx, "第 1 次退避重试", timeout=5)
    alive_after_r1 = ctx["proc"].poll() is None
    # sample netstat while alive (look for LISTENING owned by client pid)
    pid = ctx["proc"].pid
    try:
        ns = subprocess.run(["netstat", "-ano", "-p", "tcp"], capture_output=True, text=True, timeout=5).stdout
        ns_lines = [l.strip() for l in ns.splitlines() if re.search(rf"\s{pid}$", l.strip())]
    except Exception as exc:  # noqa: BLE001
        ns_lines = ["netstat error: " + repr(exc)]
    ok_r2, txt_r2, dt_r2 = wait_log(ctx, "第 2 次退避重试", timeout=6)
    alive_after_r2 = ctx["proc"].poll() is None
    sig_c = send_break(ctx)
    all_outputs.append(sig_c["out"])
    fmt_ok, bad = line_format_ok(sig_c["out"])
    lines = [l for l in sig_c["out"].splitlines() if l.strip()]
    first = lines[0] if lines else ""
    check("C_insecure_alive_through_1s_and_2s_backoffs", port1_closed and ok_r1 and alive_after_r1 and ok_r2 and alive_after_r2, {"port1_closed": port1_closed, "retry1_s": round(dt_r1, 2), "retry2_s": round(dt_r2, 2), "alive_r1": alive_after_r1, "alive_r2": alive_after_r2})
    check("C_first_line_warn_insecure_utc_format", first.startswith(tuple(("WARN",))) or (" WARN " in first and "已跳过服务端证书校验（不安全，仅用于测试）" in first) if False else (("WARN" in first) and "已跳过服务端证书校验（不安全，仅用于测试）" in first and bool(LINE_RE.match(first))), {"first_line": first, "fmt_ok": fmt_ok, "bad": bad, "all_lines": len(lines)})
    check("C_backoff_logs_1s_then_2s", "第 1 次退避重试（1 秒后重连）" in sig_c["out"] and "第 2 次退避重试（2 秒后重连）" in sig_c["out"], {"has_1s": "第 1 次退避重试（1 秒后重连）" in sig_c["out"], "has_2s": "第 2 次退避重试（2 秒后重连）" in sig_c["out"]})
    check("C_no_listen_socket_and_no_files_and_no_token", not any("LISTENING" in l.upper() for l in ns_lines) and not sig_c["files"] and no_token(sig_c["out"], sig_c["err"], []), {"netstat_pid_lines": ns_lines[:5], "files": sig_c["files"], "token_in_out": TOKEN in sig_c["out"]})
    check("C_ctrl_break_during_backoff_exit_0_timely", sig_c.get("sent") and sig_c["rc"] == 0 and not sig_c.get("timed_out") and sig_c.get("elapsed", 99) < 2.0 and "收到退出信号" in sig_c["out"], {"rc": sig_c["rc"], "elapsed": sig_c.get("elapsed"), "tail": sig_c["out"].splitlines()[-3:]})
    summary["C"] = {"retry1_s": round(dt_r1, 2), "retry2_s": round(dt_r2, 2), "signal_elapsed": sig_c.get("elapsed"), "lines": sig_c["out"].splitlines()[:8]}

    # ---------- C2: --log-level error suppresses WARN/insecure ----------
    ctx = launch("C2-log-error", ["--server-host", "127.0.0.1", "--server-port", "1", "--insecure", "--log-level", "error"], TOKEN)
    time.sleep(0.9)
    alive_c2 = ctx["proc"].poll() is None
    out_c2_so_far = read_text(ctx["out_path"])
    sig_c2 = send_break(ctx)
    all_outputs.append(sig_c2["out"])
    check("C2_log_level_error_suppresses_warn_info_alive", alive_c2 and out_c2_so_far.strip() == "" and sig_c2["rc"] == 0 and TOKEN not in sig_c2["out"] + sig_c2["err"], {"alive_0_9s": alive_c2, "stdout_before_signal": out_c2_so_far[:200], "after_signal": sig_c2["out"][:200], "rc": sig_c2["rc"]})
    summary["C2"] = {"alive": alive_c2, "stdout_before": out_c2_so_far, "rc": sig_c2["rc"]}

    # ---------- D: invalid token lengths -> exit 2 before any TCP connection/auth frame ----------
    dres = {}
    for tag, tok in (("short15", SHORT), ("long129", LONG)):
        lst = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        lst.bind(("127.0.0.1", 0)); lst.listen(4); lst.settimeout(0.25)
        port = lst.getsockname()[1]
        t0 = time.monotonic()
        ctx = launch("D-" + tag, ["--server-host", "127.0.0.1", "--server-port", str(port), "--client-id", "tse-token-" + tag], tok)
        res = finish(ctx, timeout=4)
        res["elapsed"] = round(time.monotonic() - t0, 3)
        accepted = 0
        while True:
            try:
                c, _ = lst.accept(); accepted += 1; c.close()
            except socket.timeout:
                break
            except Exception:
                break
        lst.close()
        all_outputs.append(res["out"])
        fmt_ok, bad = line_format_ok(res["out"])
        ok = res["rc"] == 2 and not res["timed_out"] and accepted == 0 and tok not in res["out"] + res["err"] and not res["files"] and fmt_ok and ("令牌被拒绝" in res["out"])
        check("D_" + tag + "_exit_2_no_connect_no_token", ok, {"rc": res["rc"], "elapsed": res["elapsed"], "accepted_tcp": accepted, "token_in_out": tok in res["out"] + res["err"], "out": res["out"][:500], "files": res["files"]})
        dres[tag] = {"rc": res["rc"], "accepted_tcp": accepted, "elapsed": res["elapsed"], "out": res["out"].splitlines()[:3]}
    summary["D"] = dres

    # ---------- E: CTRL_BREAK_EVENT during authentication wait (TLS done, CLIENT_HELLO sent, no reply) ----------
    srv = TlsServer("hold").start()
    ctx = launch("E-authwait", ["--server-host", "localhost", "--server-port", str(srv.port), "--tls-ca", str(CERTS / "ca.pem"), "--client-id", "tse-authwait-03"], TOKEN)
    ok_tls_e, txt_e, dt_tls_e = wait_log(ctx, "TLS 握手完成", timeout=6)
    got_auth = srv.auth_waiting.wait(timeout=5)
    time.sleep(0.3)
    alive_e = ctx["proc"].poll() is None
    auth_not_yet = "认证成功" not in read_text(ctx["out_path"])
    sig_e = send_break(ctx)
    srv.close()
    all_outputs.append(sig_e["out"])
    fmt_ok, bad = line_format_ok(sig_e["out"])
    check("E_tls_done_client_hello_sent_waiting_auth", ok_tls_e and got_auth and srv.bytes_received > 0 and alive_e and auth_not_yet, {"tls_log": ok_tls_e, "server_got_client_bytes": srv.bytes_received, "alive": alive_e, "auth_not_yet": auth_not_yet, "out": txt_e[:700]})
    check("E_ctrl_break_during_auth_exit_0_timely_no_token", sig_e.get("sent") and sig_e["rc"] == 0 and not sig_e.get("timed_out") and sig_e.get("elapsed", 99) < 2.0 and "收到退出信号" in sig_e["out"] and TOKEN not in sig_e["out"] + sig_e["err"] and not sig_e["files"] and fmt_ok, {"rc": sig_e["rc"], "elapsed": sig_e.get("elapsed"), "files": sig_e["files"], "fmt_ok": fmt_ok, "tail": sig_e["out"].splitlines()[-4:]})
    summary["E"] = {"tls_log_s": round(dt_tls_e, 2), "server_client_bytes": srv.bytes_received, "signal_elapsed": sig_e.get("elapsed"), "rc": sig_e["rc"], "lines": sig_e["out"].splitlines()[:8]}

    # ---------- cross-scenario log safety checks ----------
    joined = "\n".join(all_outputs)
    forbidden = ["Authorization:", "Cookie:", "HTTPPROXY_TUNNEL_TOKEN="]
    check("F_all_logs_no_token_authorization_cookie_body", TOKEN not in joined and SHORT not in joined and LONG not in joined and all(x not in joined for x in forbidden), {"token_absent": TOKEN not in joined, "short_absent": SHORT not in joined, "long_absent": LONG not in joined, "forbidden_hits": [x for x in forbidden if x in joined]})
    # confirm no residual client processes
    tl = subprocess.run(["tasklist", "/FI", "IMAGENAME eq httpx-client.exe", "/NH"], capture_output=True, text=True, timeout=10)
    check("G_no_residual_client_processes", "httpx-client.exe" not in (tl.stdout or ""), {"tasklist": (tl.stdout or "").strip()[:160]})

    out = {"when": datetime.datetime.now().astimezone().isoformat(timespec="seconds"), "checks_total": len(CHECKS), "checks_passed": sum(1 for c in CHECKS if c["ok"]), "checks_failed": sum(1 for c in CHECKS if not c["ok"]), "summary": summary, "checks": CHECKS}
    (EV / "e2e-results.json").write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
    print("SUMMARY", json.dumps({"total": len(CHECKS), "passed": out["checks_passed"], "failed": out["checks_failed"]}), flush=True)
    return 0 if all(c["ok"] for c in CHECKS) else 1


if __name__ == "__main__":
    sys.exit(main())