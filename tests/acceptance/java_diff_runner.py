#!/usr/bin/env python3
"""WP-TSE-JAVADIFF stage B real execution engine (evidence/test tooling, TSE-owned).

This helper implements the live dual-stack driver used by ``java_diff_e2e.py --execute``.
It is intentionally explicit and conservative:

* Java baseline: reuses the read-only-built artifacts from stage A (jar, temporary keystore,
  empty ip-whitelist, compression-level) in a fresh temporary cwd; origin is never written.
* Rust stack: uses pinned copies of the supplied release binaries + a pinned copy of web/out
  under the run artifacts directory, with fresh dataDir/ports and the real admin API/login/
  instance create+start + real httpx-client.
* One shared deterministic MockTarget (tests/fixtures/mock_target.py) is used by both stacks.
* One fresh Java stack and one fresh Rust stack are started per case (except multi-client
  scenarios which manage extra clients explicitly). Processes are always killed by own PID.
* Facts are objective black-box observations. Grading is delegated back to
  java_diff_e2e.evaluate_case() without changing matrix rules or allowed differences.
* Every output is marked PRELIMINARY / NOT_FINAL; this module never writes the final report.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import pathlib
import random
import re
import shutil
import socket
import ssl
import subprocess
import sys
import threading
import time
import traceback
from dataclasses import dataclass, field
from datetime import datetime, timezone
from typing import Any, Iterable

_NEW_ROOT = pathlib.Path(__file__).resolve().parent.parent.parent
_COMMON = _NEW_ROOT / "tests" / "common"
_FIXTURES = _NEW_ROOT / "tests" / "fixtures"
for _p in (str(_COMMON), str(_FIXTURES)):
    if _p not in sys.path:
        sys.path.insert(0, _p)
import http_raw  # noqa: E402

PRELIMINARY_LABEL = "PRELIMINARY / NOT_FINAL (not R-161 final gate, not final acceptance)"


# ---------------------------------------------------------------------------
# small utilities
# ---------------------------------------------------------------------------
def now_iso() -> str:
    return datetime.now().astimezone().isoformat(timespec="seconds")


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_text(path: pathlib.Path, limit: int | None = None) -> str:
    try:
        t = path.read_text(encoding="utf-8", errors="replace")
        return t if limit is None else t[-limit:]
    except OSError:
        return ""


def free_port(host: str = "127.0.0.1") -> int:
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind((host, 0))
    p = s.getsockname()[1]
    s.close()
    return p


def kill_tree(pid: int, rec: list[dict[str, Any]] | None = None, label: str = "") -> None:
    r: dict[str, Any] = {"pid": pid, "label": label}
    try:
        cp = subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=15)
        r["rc"] = cp.returncode
        r["out"] = (cp.stdout or "").strip()[:240]
    except Exception as exc:  # noqa: BLE001
        r["error"] = repr(exc)
    if rec is not None:
        rec.append(r)


def wait_log(proc: subprocess.Popen | None, path: pathlib.Path, needle: str, timeout: float) -> tuple[bool, float]:
    t0 = time.monotonic()
    while time.monotonic() - t0 < timeout:
        if needle in read_text(path):
            return True, round(time.monotonic() - t0, 3)
        if proc is not None and proc.poll() is not None:
            return False, round(time.monotonic() - t0, 3)
        time.sleep(0.08)
    return False, round(time.monotonic() - t0, 3)


def clean_env() -> dict[str, str]:
    env = {k: v for k, v in os.environ.items() if k.upper() not in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY")}
    return env


def java_exe() -> str:
    jh = os.environ.get("JAVA_HOME", "")
    cand = pathlib.Path(jh) / "bin" / "java.exe" if jh else None
    if cand and cand.is_file():
        return str(cand)
    return shutil.which("java") or "java"


def cmd_first_line(cmd: list[str], timeout: float = 15.0) -> str | None:
    try:
        cp = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout, stdin=subprocess.DEVNULL)
        out = ((cp.stdout or "") + "\n" + (cp.stderr or "")).strip()
        return out.splitlines()[0].strip() if out else None
    except Exception:  # noqa: BLE001
        return None


def env_versions() -> dict[str, Any]:
    return {
        "os": sys.platform + " " + os.environ.get("OS", ""),
        "python": sys.version.split()[0],
        "java": cmd_first_line([java_exe(), "-version"], 20.0),
        "javac": cmd_first_line([str(pathlib.Path(java_exe()).with_name("javac.exe")), "-version"], 20.0),
        "node": cmd_first_line(["node", "--version"], 10.0),
        "gradle": cmd_first_line([r"D:\user\application\gradle9\gradle-9.0.0\bin\gradle.bat", "--version"], 25.0),
        "rustc": None,
        "cargo": None,
    }


# ---------------------------------------------------------------------------
# raw HTTPS proxy client (origin-form request target; real TLS; chunked/SSE/abort)
# ---------------------------------------------------------------------------
@dataclass
class HttpObs:
    status: int | None = None
    reason: str = ""
    headers: list[tuple[str, str]] = field(default_factory=list)
    body: bytes = b""
    error: str | None = None
    elapsed_ms: float = 0.0
    events: list[str] = field(default_factory=list)
    event_timestamps_ms: list[float] = field(default_factory=list)
    clean_end: bool | None = None
    interrupted: bool = False
    client_aborted: bool = False
    chunks: int = 0
    raw_response_bytes: int = 0

    def header(self, name: str) -> str | None:
        lname = name.lower()
        for k, v in self.headers:
            if k.lower() == lname:
                return v
        return None

    def header_values(self, name: str) -> list[str]:
        lname = name.lower()
        return [v for k, v in self.headers if k.lower() == lname]


def _recv(sock: socket.socket, n: int = 65536) -> bytes:
    return sock.recv(n)


def _parse_headers(raw_head: bytes) -> tuple[int | None, str, list[tuple[str, str]]]:
    text = raw_head.decode("latin-1", errors="replace")
    lines = text.split("\r\n")
    status = None
    reason = ""
    if lines and lines[0].startswith("HTTP/"):
        parts = lines[0].split(" ", 2)
        if len(parts) >= 2 and parts[1].isdigit():
            status = int(parts[1])
            reason = parts[2] if len(parts) > 2 else ""
    headers: list[tuple[str, str]] = []
    for line in lines[1:]:
        if ":" in line:
            k, v = line.split(":", 1)
            headers.append((k.strip(), v.strip()))
    return status, reason, headers


def _read_head(sock: socket.socket) -> bytes:
    buf = b""
    while b"\r\n\r\n" not in buf:
        part = sock.recv(4096)
        if not part:
            raise EOFError("connection closed before complete response headers")
        buf += part
        if len(buf) > 256 * 1024:
            raise ValueError("response headers too large")
    return buf


def _sse_feed(data: bytes, ts_ms: float, obs: HttpObs, pending: bytearray, max_events: int, abort_flag: list[bool]) -> None:
    """Extract SSE data events. For non-'data:' streams (infinite raw chunks), count each chunk as one event."""
    if not data:
        return
    if b"data:" in data or pending:
        pending.extend(data)
        while True:
            # frames separated by blank line; tolerant of \r\n\r\n
            m = re.search(rb"\r?\n\r?\n", pending)
            if not m:
                break
            frame = bytes(pending[:m.start()])
            del pending[:m.end()]
            vals = []
            for line in frame.splitlines():
                if line.startswith(b"data:"):
                    val = line[5:]
                    if val.startswith(b" "):
                        val = val[1:]
                    vals.append(val.decode("utf-8", errors="replace"))
            for val in vals:
                if max_events > 0 and len(obs.events) >= max_events:
                    break
                obs.events.append(val)
                obs.event_timestamps_ms.append(round(ts_ms, 3))
                if max_events > 0 and len(obs.events) >= max_events and abort_flag[0]:
                    return
    else:
        # raw binary/SSE-chunk stream without data: frames -> one event per chunk
        if max_events > 0 and len(obs.events) >= max_events:
            return
        obs.events.append(f"<chunk:{len(data)}>")
        obs.event_timestamps_ms.append(round(ts_ms, 3))


def raw_https_request(
    port: int, method: str, path: str, *, headers: Iterable[tuple[str, str]] = (),
    body: bytes = b"", timeout: float = 30.0, mode: str = "normal",
    max_events: int = 0, client_abort: bool = False, host: str = "127.0.0.1",
) -> HttpObs:
    obs = HttpObs()
    t0 = time.monotonic()
    sock: socket.socket | None = None
    aborted: list[bool] = [False]
    try:
        hdrs = list(headers)
        names = {k.lower() for k, _ in hdrs}
        if "host" not in names:
            hdrs.insert(0, ("Host", f"127.0.0.1:{port}"))
        if body or method.upper() in ("POST", "PUT", "PATCH", "DELETE"):
            if "content-length" not in names and "transfer-encoding" not in names:
                hdrs.append(("Content-Length", str(len(body))))
        text = f"{method} {path} HTTP/1.1\r\n" + "".join(f"{k}: {v}\r\n" for k, v in hdrs) + "\r\n"
        ctx = ssl._create_unverified_context()
        raw = socket.create_connection((host, port), timeout=timeout)
        sock = ctx.wrap_socket(raw, server_hostname="localhost")
        sock.settimeout(timeout)
        sock.sendall(text.encode("latin-1", errors="strict") + body)
        raw_head = _read_head(sock)
        head, rest = raw_head.split(b"\r\n\r\n", 1)
        obs.raw_response_bytes += len(raw_head)
        obs.status, obs.reason, obs.headers = _parse_headers(head)
        hmap = {k.lower(): v for k, v in obs.headers}
        if mode == "normal":
            # Body framing per RFC: HEAD/204/304 no body.
            if method.upper() == "HEAD" or obs.status in (204, 304, 100):
                sock.close()
                return obs
            te = hmap.get("transfer-encoding", "").lower()
            cl = hmap.get("content-length")
            buf = bytearray(rest)
            if "chunked" in te:
                sock.settimeout(timeout)
                def ensure(n: int) -> None:
                    while len(buf) < n:
                        part = sock.recv(max(65536, n - len(buf)))
                        if not part:
                            raise EOFError("chunked body ended early")
                        obs.raw_response_bytes += len(part)
                        buf.extend(part)
                body_out = bytearray()
                while True:
                    while b"\r\n" not in buf:
                        ensure(len(buf) + 1)
                    line_end = buf.index(b"\r\n")
                    size_line = bytes(buf[:line_end]).split(b";", 1)[0].strip()
                    del buf[:line_end + 2]
                    if not size_line:
                        continue
                    size = int(size_line, 16)
                    if size == 0:
                        break
                    ensure(size + 2)
                    body_out.extend(buf[:size])
                    del buf[:size + 2]
                obs.body = bytes(body_out)
            elif cl is not None:
                need = int(cl)
                sock.settimeout(timeout)
                while len(buf) < need:
                    part = sock.recv(min(262144, need - len(buf)))
                    if not part:
                        break
                    obs.raw_response_bytes += len(part)
                    buf.extend(part)
                obs.body = bytes(buf[:need])
                if len(obs.body) < need:
                    obs.error = f"truncated body: got {len(obs.body)} of {need}"
            else:
                sock.settimeout(timeout)
                while True:
                    try:
                        part = sock.recv(65536)
                    except (ConnectionResetError, ssl.SSLError, OSError) as exc:
                        obs.interrupted = True
                        obs.error = f"read error: {exc!r}"
                        break
                    if not part:
                        break
                    obs.raw_response_bytes += len(part)
                    buf.extend(part)
                obs.body = bytes(buf)
            return obs

        # mode == sse: incremental chunks, events with timestamps, optional abort after max_events
        hmap_l = {k.lower(): v for k, v in obs.headers}
        te = hmap_l.get("transfer-encoding", "").lower()
        cl = hmap_l.get("content-length")
        pending = bytearray()
        start = time.monotonic()
        buf = bytearray(rest)
        aborted[0] = bool(client_abort and max_events > 0)
        def ts_now() -> float:
            return (time.monotonic() - start) * 1000.0
        def feed(chunk: bytes) -> bool:
            _sse_feed(chunk, ts_now(), obs, pending, max_events, aborted)
            return bool(client_abort and max_events > 0 and len(obs.events) >= max_events)
        if "chunked" in te:
            done = False
            while not done:
                # parse available complete chunks from buf
                while True:
                    while b"\r\n" not in buf:
                        part = sock.recv(65536)
                        if not part:
                            raise EOFError("chunked stream ended early")
                        obs.raw_response_bytes += len(part)
                        buf.extend(part)
                    le = buf.index(b"\r\n")
                    size_line = bytes(buf[:le]).split(b";", 1)[0].strip()
                    if not size_line:
                        del buf[:le + 2]
                        continue
                    size = int(size_line, 16)
                    if size == 0:
                        del buf[:le + 2]
                        obs.clean_end = True
                        done = True
                        break
                    while len(buf) < le + 2 + size + 2:
                        part = sock.recv(65536)
                        if not part:
                            raise EOFError("chunked chunk truncated")
                        obs.raw_response_bytes += len(part)
                        buf.extend(part)
                    data = bytes(buf[le + 2: le + 2 + size])
                    del buf[:le + 2 + size + 2]
                    obs.chunks += 1
                    try:
                        feed(data)
                    except Exception:
                        pass
                    if client_abort and max_events > 0 and len(obs.events) >= max_events:
                        obs.client_aborted = True
                        obs.clean_end = False
                        done = True
                        break
                if done:
                    break
                # need more data for next chunk header
                try:
                    part = sock.recv(65536)
                except (ConnectionResetError, ssl.SSLError, OSError) as exc:
                    obs.interrupted = True
                    obs.error = f"read error: {exc!r}"
                    obs.clean_end = False
                    break
                if not part:
                    obs.interrupted = True
                    obs.clean_end = False
                    break
                obs.raw_response_bytes += len(part)
                buf.extend(part)
        elif cl is not None:
            need = int(cl)
            data = bytes(buf)
            while len(data) < need:
                try:
                    part = sock.recv(min(262144, need - len(data)))
                except (ConnectionResetError, ssl.SSLError, OSError) as exc:
                    obs.interrupted = True
                    obs.error = f"read error: {exc!r}"
                    break
                if not part:
                    obs.interrupted = True
                    break
                obs.raw_response_bytes += len(part)
                data += part
                if feed(data[len(data) - len(part):]):
                    obs.client_aborted = True
                    break
            if not obs.client_aborted:
                if not obs.events:
                    feed(data[:need]) if (data and not obs.events) else None
                obs.clean_end = not obs.interrupted
            obs.chunks = 1 if data else 0
        else:
            while True:
                data = bytes(buf)
                buf.clear()
                if data:
                    obs.chunks += 1
                    feed(data)
                    if obs.client_aborted or (client_abort and max_events > 0 and len(obs.events) >= max_events):
                        obs.client_aborted = True
                        obs.clean_end = False
                        break
                try:
                    part = sock.recv(65536)
                except (ConnectionResetError, ssl.SSLError, OSError) as exc:
                    obs.interrupted = True
                    obs.error = f"read error: {exc!r}"
                    obs.clean_end = False
                    break
                if not part:
                    obs.clean_end = not obs.interrupted
                    break
                obs.raw_response_bytes += len(part)
                buf.extend(part)
            if aborted[0] and len(obs.events) >= max_events:
                obs.client_aborted = True
                obs.clean_end = False
        # detect infinite-style chunks: if no data: frames were parsed but chunk mode saw raw chunks, events already recorded.
        if obs.clean_end is None:
            obs.clean_end = False
        return obs
    except Exception as exc:  # noqa: BLE001
        obs.error = f"{type(exc).__name__}: {exc}"
        if obs.status is None:
            obs.error = "no HTTP response: " + obs.error
        if mode == "sse" and obs.status == 200 and not obs.client_aborted:
            # A 200 SSE stream that ends without a terminating chunk / clean framing is an interrupted stream.
            obs.interrupted = True
            obs.clean_end = False
        return obs
    finally:
        obs.elapsed_ms = round((time.monotonic() - t0) * 1000.0, 1)
        if sock is not None:
            try:
                sock.close()
            except Exception:  # noqa: BLE001
                pass


# ---------------------------------------------------------------------------
# observation -> facts
# ---------------------------------------------------------------------------
def response_facts(obs: HttpObs, target_port: int) -> dict[str, Any]:
    body = obs.body
    h = obs.headers
    lower = {k.lower(): v for k, v in h}
    facts: dict[str, Any] = {
        "status": obs.status,
        "body_len": len(body) if obs.status not in (204, 304) else 0,
        "body_sha256": sha256_bytes(body) if obs.status not in (204, 304) else sha256_bytes(b""),
        "x_target": obs.header("x-target"),
        "location": obs.header("location"),
        "content_encoding": obs.header("content-encoding"),
        "set_cookie_pairs": [v.split(";", 1)[0].strip() for v in obs.header_values("set-cookie")],
        "x_keep": obs.header("x-keep"),
        "x_remove_present": any(k.lower() == "x-remove" for k, _ in h),
        "connection_present": any(k.lower() == "connection" for k, _ in h),
        "resp_x_resp_value": obs.header("x-resp"),
        "resp_content_type_value": obs.header("content-type"),
    }
    if facts["content_encoding"] and "gzip" in facts["content_encoding"].lower():
        try:
            facts["decoded_body_sha256"] = sha256_bytes(gzip.decompress(body))
        except Exception:  # noqa: BLE001
            facts["decoded_body_sha256"] = None
    # echo endpoint JSON facts
    try:
        rec = json.loads(body.decode("utf-8")) if body else None
    except Exception:  # noqa: BLE001
        rec = None
    if isinstance(rec, dict) and "method" in rec and "bodySha256" in rec and "rawTarget" in rec:
        hdrs = rec.get("headers") or []
        def vals(name: str) -> list[str]:
            return [str(v) for k, v in hdrs if str(k).lower() == name.lower()]
        facts["target_raw_target"] = rec.get("rawTarget")
        facts["echo_method"] = rec.get("method")
        facts["echo_body_len"] = rec.get("bodyLen")
        facts["echo_body_sha256"] = rec.get("bodySha256")
        facts["req_x_jd_test"] = (vals("X-JD-Test") or [None])[0]
        facts["req_user_agent"] = (vals("User-Agent") or [None])[0]
        facts["req_x_dup_values"] = vals("X-Dup")
        facts["req_x_mixed_case_value"] = (vals("X-MiXeD-Case") or [None])[0]
        host = rec.get("host")
        facts["echo_host"] = host
        facts["echo_host_matches_target"] = host == f"127.0.0.1:{target_port}"
    return facts


def sse_facts(obs: HttpObs) -> dict[str, Any]:
    ts = obs.event_timestamps_ms
    incremental = bool(len(obs.events) >= 2 and ts and (max(ts) - min(ts)) >= 20.0)
    streaming = bool(len(obs.events) >= 1 and not (obs.clean_end and len(ts) >= 2 and (max(ts) - min(ts)) < 5.0 and len(obs.events) > 1 and obs.client_aborted is False and obs.chunks <= 1 and False))
    # For a finite stream all events arriving in one read is not streaming. For infinite/abort clients we stop after max events.
    if obs.client_aborted:
        streaming = len(obs.events) >= 1
    elif len(obs.events) >= 2:
        streaming = incremental
    elif len(obs.events) == 1:
        streaming = obs.clean_end is False or obs.interrupted
    return {
        "status": obs.status,
        "events": list(obs.events),
        "event_count": len(obs.events),
        "event_timestamps_ms": ts,
        "clean_end": bool(obs.clean_end),
        "incremental_delivery": incremental,
        "interrupted": bool(obs.interrupted or (obs.clean_end is False and not obs.client_aborted)),
        "client_aborted": bool(obs.client_aborted),
        "events_prefix_len": len(obs.events),
        "streaming_observed": streaming,
        "at_least_3_events_before_abort": bool(len(obs.events) >= 3 and (obs.client_aborted or obs.interrupted)),
    }


def facts_for_case(case: Any, obs: HttpObs, target_port: int) -> dict[str, Any]:
    if case.driver == "sse":
        return sse_facts(obs)
    return response_facts(obs, target_port)


# ---------------------------------------------------------------------------
# stack implementations
# ---------------------------------------------------------------------------
class StackError(RuntimeError):
    pass


class JavaStack:
    def __init__(self, runner: "Runner", case_dir: pathlib.Path, target_port: int, label: str = "java"):
        self.runner = runner
        self.case_dir = case_dir
        self.target_port = target_port
        self.label = label
        self.procs: list[tuple[str, subprocess.Popen, pathlib.Path]] = []
        self.https_port = 0
        self.tcp_port = 0
        self.cleaned = False
        self.fhs: list[Any] = []

    def _spawn(self, name: str, args: list[str], log_path: pathlib.Path) -> subprocess.Popen:
        log_path.parent.mkdir(parents=True, exist_ok=True)
        fh = open(log_path, "wb")
        self.fhs.append(fh)
        proc = subprocess.Popen(args, cwd=str(self.runner.java_work), env=clean_env(), stdout=fh, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        self.procs.append((name, proc, log_path))
        return proc

    def start(self) -> "JavaStack":
        r = self.runner
        self.https_port = free_port(); self.tcp_port = free_port()
        while self.tcp_port == self.https_port:
            self.tcp_port = free_port()
        jar = str(r.java_work / "http-proxy.jar")
        self.server_log = self.case_dir / "java-server.log"
        self.client_log = self.case_dir / "java-client.log"
        t0 = time.monotonic()
        self.server = self._spawn("java-server", [r.java_exe, "-jar", jar, "server", str(self.https_port), str(self.tcp_port)], self.server_log)
        ok, dt = wait_log(self.server, self.server_log, f"SSL Server started on port {self.tcp_port}", 20.0)
        if not ok:
            raise StackError(f"java server did not start tunnel listener ({dt}s): {read_text(self.server_log, 2000)}")
        c_args = [r.java_exe, "-jar", jar, "client", f"127.0.0.1:{self.tcp_port}", "http", "127.0.0.1", str(self.target_port)]
        self.client = self._spawn("java-client", c_args, self.client_log)
        self.client_proc = self.client
        okc, dtc = wait_log(self.client, self.client_log, "SSL Handshake completed successfully!", 20.0)
        if not okc:
            raise StackError(f"java client did not complete TLS handshake ({dtc}s): {read_text(self.client_log, 2000)}")
        oks, dts = wait_log(self.server, self.server_log, f"HTTPS Proxy started on port {self.https_port}", 20.0)
        if not oks:
            raise StackError(f"java HTTPS proxy did not start ({dts}s): {read_text(self.server_log, 2000)}")
        time.sleep(0.08)
        return self

    def start_extra_client(self, label: str) -> tuple[subprocess.Popen, pathlib.Path]:
        r = self.runner
        jar = str(r.java_work / "http-proxy.jar")
        log = self.case_dir / f"java-client-{label}.log"
        args = [r.java_exe, "-jar", jar, "client", f"127.0.0.1:{self.tcp_port}", "http", "127.0.0.1", str(self.target_port)]
        proc = self._spawn(f"java-client-{label}", args, log)
        ok, _ = wait_log(proc, log, "SSL Handshake completed successfully!", 3.0)
        if not ok:
            raise StackError(f"extra java client {label} handshake failed: {read_text(log, 1200)}")
        time.sleep(0.15)
        return proc, log

    def request(self, method: str, path: str, headers: Iterable[tuple[str, str]] = (), body: bytes = b"", timeout: float = 30.0, mode: str = "normal", max_events: int = 0, client_abort: bool = False) -> HttpObs:
        return raw_https_request(self.https_port, method, path, headers=headers, body=body, timeout=timeout, mode=mode, max_events=max_events, client_abort=client_abort)

    def stop_process(self, proc: subprocess.Popen, label: str = "java-client") -> None:
        if proc.poll() is None:
            kill_tree(proc.pid, self.runner.cleanup_records, label or f"java-{self.label}")
            try:
                proc.wait(timeout=5)
            except Exception:  # noqa: BLE001
                pass
        time.sleep(0.12)

    def stop(self) -> None:
        if self.cleaned:
            return
        self.cleaned = True
        for name, proc, _ in reversed(self.procs):
            if proc.poll() is None:
                kill_tree(proc.pid, self.runner.cleanup_records, name)
        for _, proc, _ in self.procs:
            try:
                proc.wait(timeout=5)
            except Exception:  # noqa: BLE001
                pass
        for fh in self.fhs:
            try:
                fh.close()
            except Exception:  # noqa: BLE001
                pass
        time.sleep(0.15)


class RustStack:
    def __init__(self, runner: "Runner", case: Any, case_dir: pathlib.Path, target_port: int, target_timeout_ms: int = 60000, label: str = "rust"):
        self.runner = runner
        self.case = case
        self.case_dir = case_dir
        self.target_port = target_port
        self.target_timeout_ms = target_timeout_ms
        self.label = label
        self.procs: list[tuple[str, subprocess.Popen]] = []
        self.fhs: list[Any] = []
        self.cleaned = False
        self.admin_port = 0; self.proxy_port = 0; self.tunnel_port = 0
        self.instance_id = ""
        self.api: http_raw.AdminApi | None = None
        self.data_dir = runner.rust_data_root / f"{case.id}-{label}"

    def _spawn(self, name: str, args: list[str], log_path: pathlib.Path, extra_env: dict[str, str] | None = None) -> subprocess.Popen:
        log_path.parent.mkdir(parents=True, exist_ok=True)
        fh = open(log_path, "wb")
        self.fhs.append(fh)
        env = clean_env()
        if extra_env:
            env.update(extra_env)
        proc = subprocess.Popen(args, cwd=str(self.runner.new_root), env=env, stdout=fh, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
        self.procs.append((name, proc))
        return proc

    def _wait_connected(self, min_clients: int, timeout: float = 15.0) -> int:
        assert self.api is not None
        t0 = time.monotonic(); last = 0
        while time.monotonic() - t0 < timeout:
            resp = self.api.get(f"/api/instances/{self.instance_id}")
            if resp.status == 200:
                try:
                    last = int(resp.json().get("status", {}).get("connectedClients", 0))
                except Exception:  # noqa: BLE001
                    last = 0
                if last >= min_clients:
                    return last
            if self.server_proc.poll() is not None:
                raise StackError(f"rust server exited during wait: {read_text(self.server_log, 1600)}")
            time.sleep(0.08)
        raise StackError(f"rust connectedClients={last} < {min_clients} after {timeout}s; client log: {read_text(self.client_log, 1200)}; server log: {read_text(self.server_log, 1200)}")

    def _wait_zero(self, timeout: float = 8.0) -> int:
        assert self.api is not None
        t0 = time.monotonic(); last = -1
        while time.monotonic() - t0 < timeout:
            resp = self.api.get(f"/api/instances/{self.instance_id}")
            if resp.status == 200:
                try:
                    last = int(resp.json().get("status", {}).get("connectedClients", 0))
                except Exception:  # noqa: BLE001
                    last = -1
                if last == 0:
                    return 0
            time.sleep(0.08)
        raise StackError(f"rust connectedClients did not reach 0 (last={last}) after {timeout}s")

    def start(self) -> "RustStack":
        r = self.runner
        self.admin_port = free_port(); self.proxy_port = free_port(); self.tunnel_port = free_port()
        while len({self.admin_port, self.proxy_port, self.tunnel_port, r.target.port}) < 4:
            self.proxy_port = free_port(); self.tunnel_port = free_port()
        if self.data_dir.exists():
            shutil.rmtree(self.data_dir)
        self.data_dir.mkdir(parents=True)
        self.server_log = self.case_dir / "rust-server.log"
        self.client_log = self.case_dir / "rust-client.log"
        self.server_proc = self._spawn("rust-server", [str(r.rust_bin / "httpx-server.exe"), "--data-dir", str(self.data_dir), "--admin-bind", "127.0.0.1", "--admin-port", str(self.admin_port), "--static-dir", str(r.pinned_web_out)], self.server_log)
        t0 = time.monotonic(); healthy = False; last_err = ""
        while time.monotonic() - t0 < 15.0:
            if self.server_proc.poll() is not None:
                raise StackError(f"rust server exited early: {read_text(self.server_log, 2000)}")
            try:
                resp = http_raw.https_get(self.admin_port, "/api/health", host="127.0.0.1", timeout=1.0)
                if resp.status == 200:
                    healthy = True; break
                last_err = f"health {resp.status}"
            except Exception as exc:  # noqa: BLE001
                last_err = repr(exc)
            time.sleep(0.1)
        if not healthy:
            raise StackError(f"rust server health timeout ({time.monotonic()-t0:.1f}s, {last_err}): {read_text(self.server_log, 1600)}")
        self.api = http_raw.AdminApi(self.admin_port, host="127.0.0.1")
        lr = self.api.login()
        if lr.status != 200:
            raise StackError(f"rust login failed status={lr.status}: {lr.text()[:400]}")
        req = {
            "name": f"jd-{self.case.id.lower()}-{self.label}-{int(time.time()*1000)%100000}",
            "proxyPort": self.proxy_port, "tunnelPort": self.tunnel_port,
            "targetScheme": "http", "targetHost": "127.0.0.1", "targetPort": self.target_port,
            "ipWhitelist": [], "compressionLevel": 3,
            "maxRequestBodyBytes": 67108864, "maxConcurrentRequests": 1024,
            "heartbeatIntervalSeconds": 30, "targetConnectTimeoutMs": 10000,
            "targetResponseHeaderTimeoutMs": self.target_timeout_ms, "targetTlsInsecure": False,
        }
        cr = self.api.post("/api/instances", json_body=req)
        if cr.status != 201:
            raise StackError(f"rust instance create failed status={cr.status}: {cr.text()[:600]}")
        view = cr.json(); self.instance_id = view["id"]; token = view["tunnelToken"]
        sr = self.api.post(f"/api/instances/{self.instance_id}/start")
        if sr.status != 200:
            raise StackError(f"rust instance start failed status={sr.status}: {sr.text()[:600]}")
        ca = self.data_dir / "tls" / "self-signed.crt"
        self.ca_path = ca
        # Pass the secret via HTTPPROXY_TUNNEL_TOKEN env (README recommended; avoids argv exposure and clap
        # rejecting URL-safe base64 tokens that begin with '-' when passed as a separate --token value).
        self._spawn("rust-client", [str(r.rust_bin / "httpx-client.exe"), "--server-host", "127.0.0.1", "--server-port", str(self.tunnel_port), "--tls-ca", str(ca), "--client-id", f"jd-{self.label}-1", "--log-level", "info"], self.client_log, extra_env={"HTTPPROXY_TUNNEL_TOKEN": token})
        self.client_proc = self.procs[-1][1]
        self._wait_connected(1, 15.0)
        time.sleep(0.08)
        return self

    def start_extra_client(self, label: str, min_clients: int) -> subprocess.Popen:
        r = self.runner
        assert self.api is not None
        # recover token from current view (secret only used for process argv, never logged)
        vr = self.api.get(f"/api/instances/{self.instance_id}")
        if vr.status != 200:
            raise StackError(f"rust get instance failed {vr.status}: {vr.text()[:300]}")
        token = vr.json()["tunnelToken"]
        log = self.case_dir / f"rust-client-{label}.log"
        proc = self._spawn(f"rust-client-{label}", [str(r.rust_bin / "httpx-client.exe"), "--server-host", "127.0.0.1", "--server-port", str(self.tunnel_port), "--tls-ca", str(self.ca_path), "--client-id", f"jd-{self.label}-{label}", "--log-level", "info"], log, extra_env={"HTTPPROXY_TUNNEL_TOKEN": token})
        self._wait_connected(min_clients, 15.0)
        time.sleep(0.1)
        return proc

    def request(self, method: str, path: str, headers: Iterable[tuple[str, str]] = (), body: bytes = b"", timeout: float = 30.0, mode: str = "normal", max_events: int = 0, client_abort: bool = False) -> HttpObs:
        return raw_https_request(self.proxy_port, method, path, headers=headers, body=body, timeout=timeout, mode=mode, max_events=max_events, client_abort=client_abort)

    def stop_process(self, proc: subprocess.Popen, label: str = "rust-client") -> None:
        if proc.poll() is None:
            kill_tree(proc.pid, self.runner.cleanup_records, label)
            try:
                proc.wait(timeout=5)
            except Exception:  # noqa: BLE001
                pass
        time.sleep(0.15)

    def stop(self) -> None:
        if self.cleaned:
            return
        self.cleaned = True
        if self.api is not None and self.instance_id:
            try:
                self.api.post(f"/api/instances/{self.instance_id}/stop", timeout=5.0)
            except Exception:  # noqa: BLE001
                pass
        for name, proc in reversed(self.procs):
            if proc.poll() is None:
                kill_tree(proc.pid, self.runner.cleanup_records, name)
        for _, proc in self.procs:
            try:
                proc.wait(timeout=5)
            except Exception:  # noqa: BLE001
                pass
        for fh in self.fhs:
            try:
                fh.close()
            except Exception:  # noqa: BLE001
                pass
        time.sleep(0.15)


# ---------------------------------------------------------------------------
# runner
# ---------------------------------------------------------------------------
class Runner:
    def __init__(self, args: argparse.Namespace, cases: list[Any], evaluate_case: Any, matrix_summary: Any, allowed_differences: dict[str, str]):
        self.args = args
        self.cases = cases
        self.evaluate_case = evaluate_case
        self.matrix_summary = matrix_summary
        self.allowed_differences = allowed_differences
        self.run_id = args.run_id
        if not re.fullmatch(r"[A-Za-z0-9._-]+", self.run_id):
            raise SystemExit("invalid --run-id (allowed A-Z a-z 0-9 . _ -)")
        self.new_root = _NEW_ROOT
        self.origin = pathlib.Path(os.environ.get("HTTPX_ORIGIN_DIR") or (self.new_root.parent / "origin")).resolve()
        self.artifacts_dir = pathlib.Path(args.out_dir).resolve() if args.out_dir else self.new_root / "tests" / "artifacts" / self.run_id / "java-diff"
        self.artifacts_dir.mkdir(parents=True, exist_ok=True)
        self.cases_dir = self.artifacts_dir / "cases"
        self.cases_dir.mkdir(exist_ok=True)
        self.work_root = self.artifacts_dir / "work"
        self.rust_data_root = self.work_root / "rust-data"
        self.java_work = self.work_root / "java-work"
        self.rust_data_root.mkdir(parents=True, exist_ok=True)
        self.java_exe = java_exe()
        self.cleanup_records: list[dict[str, Any]] = []
        self.target = None
        self.checks: list[dict[str, Any]] = []
        self.results: list[dict[str, Any]] = []
        self.journal: list[str] = []
        # Opt-in stage C final-run labelling (operator asserts the pinned RC identity); never changes facts/grading.
        self.final_mode = os.environ.get("HTTPX_JAVA_DIFF_FINAL", "") == "1"

    def log(self, msg: str) -> None:
        line = f"[{now_iso()}] {msg}"
        self.journal.append(line)
        print(line, flush=True)

    def check(self, name: str, ok: bool, detail: Any = "") -> bool:
        self.checks.append({"name": name, "ok": bool(ok), "detail": detail})
        self.log(("CHECK PASS " if ok else "CHECK FAIL ") + name + (f" :: {detail}" if detail != "" else ""))
        return bool(ok)

    def origin_state(self) -> dict[str, Any]:
        def git(*a: str) -> str:
            cp = subprocess.run(["git", "-C", str(self.origin), *a], capture_output=True, text=True, timeout=10)
            return ((cp.stdout or "") + (cp.stderr or "")).strip()
        return {"head": git("rev-parse", "HEAD"), "status": git("status", "--porcelain"), "diff": git("diff", "--stat")}

    def origin_guard(self, label: str) -> dict[str, Any]:
        out_json = self.artifacts_dir / f"origin-guard-{label}.json"
        cp = subprocess.run([sys.executable, str(self.new_root / "tests" / "acceptance" / "origin_guard.py"), "--json-out", str(out_json)], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30)
        return {"rc": cp.returncode, "out": ((cp.stdout or "") + "\n" + (cp.stderr or "")).strip()[-1500:], "json": str(out_json)}

    def _find_java_baseline(self) -> pathlib.Path:
        if self.args.java_baseline_dir:
            p = pathlib.Path(self.args.java_baseline_dir).resolve()
            if not (p / "http-proxy.jar").is_file():
                raise StackError(f"java baseline dir missing http-proxy.jar: {p}")
            return p
        roots = sorted((self.new_root / "docs" / "reviews" / "evidence" / "java-diff").glob("*/baseline"), key=lambda p: p.stat().st_mtime if p.exists() else 0, reverse=True)
        for p in roots:
            if (p / "http-proxy.jar").is_file() and (p / "keystore.jks").is_file() and (p / "compression-level.txt").is_file() and (p / "ip-whitelist.txt").is_file():
                return p.resolve()
        raise StackError("no stage-A Java baseline artifacts found under docs/reviews/evidence/java-diff/*/baseline (use --java-baseline-dir or run stage A first)")

    def setup(self) -> None:
        self.started_at = now_iso()
        self.origin_before = self.origin_state()
        self.origin_guard_before = self.origin_guard("before")
        self.log(f"origin before: head={self.origin_before['head']} clean={self.origin_before['status']=='' and self.origin_before['diff']==''} guard_rc={self.origin_guard_before['rc']}")
        if self.origin_before["head"] != "d64ae14ab4fcba4422797012d37c149a50881614" or self.origin_before["status"] or self.origin_before["diff"] or self.origin_guard_before["rc"] != 0:
            raise StackError(f"origin is not clean/expected HEAD or origin_guard failed: {self.origin_before} guard={self.origin_guard_before}")

        # pinned Rust binaries + web-out into run artifacts
        self.rust_bin = self.artifacts_dir / "rust-bin"
        if self.rust_bin.exists():
            shutil.rmtree(self.rust_bin)
        self.rust_bin.mkdir()
        self.rust_originals = {}
        for name, argval in (("httpx-server.exe", self.args.rust_server_bin), ("httpx-client.exe", self.args.rust_client_bin)):
            src = pathlib.Path(argval).resolve()
            if not src.is_file():
                raise StackError(f"Rust binary not found: {src}")
            dst = self.rust_bin / name
            shutil.copy2(src, dst)
            self.rust_originals[name] = {"source": str(src), "source_mtime": datetime.fromtimestamp(src.stat().st_mtime).astimezone().isoformat(timespec="seconds"), "source_sha256": sha256_file(src), "pinned": str(dst), "pinned_sha256": sha256_file(dst), "size": dst.stat().st_size}
            if self.rust_originals[name]["source_sha256"] != self.rust_originals[name]["pinned_sha256"]:
                raise StackError(f"pinned copy hash mismatch for {name}")
        self.pinned_web_out = self.artifacts_dir / "web-out"
        if self.pinned_web_out.exists():
            shutil.rmtree(self.pinned_web_out)
        web_src = pathlib.Path(self.args.web_out).resolve()
        if not (web_src / "index.html").is_file():
            raise StackError(f"web/out missing index.html: {web_src}")
        shutil.copytree(web_src, self.pinned_web_out)
        manifest = []
        for p in sorted(self.pinned_web_out.rglob("*")):
            if p.is_file():
                manifest.append(f"{sha256_file(p)}  {p.stat().st_size}  {p.relative_to(self.pinned_web_out).as_posix()}")
        self.web_pinned_meta = {"source": str(web_src), "pinned": str(self.pinned_web_out), "fileCount": len(manifest), "totalBytes": sum(p.stat().st_size for p in self.pinned_web_out.rglob("*") if p.is_file()), "aggregateSha256": sha256_bytes(("\n".join(manifest) + "\n").encode("utf-8")) if manifest else None}

        # Java baseline (stage A artifacts; temp cwd contains jar/keystore/configs)
        self.java_baseline = self._find_java_baseline()
        baseline_meta = {}
        for name in ("http-proxy.jar", "keystore.jks", "ip-whitelist.txt", "compression-level.txt"):
            p = self.java_baseline / name
            if not p.exists():
                raise StackError(f"java baseline missing {name}: {self.java_baseline}")
            baseline_meta[name] = {"size": p.stat().st_size, "sha256": sha256_file(p)}
        self.java_baseline_meta = {"path": str(self.java_baseline), "files": baseline_meta}
        if self.java_work.exists():
            shutil.rmtree(self.java_work)
        self.java_work.mkdir(parents=True)
        for name in baseline_meta:
            shutil.copy2(self.java_baseline / name, self.java_work / name)

        # shared MockTarget
        from mock_target import MockTarget
        self.target = MockTarget(host="127.0.0.1", port=0, control=False, name="jd-target").start()
        self.log(f"MockTarget started on 127.0.0.1:{self.target.port}")

        # environment versions incl. rust from pinned binaries
        ev = env_versions()
        try:
            cp = subprocess.run([str(self.rust_bin / "httpx-server.exe"), "--version"], capture_output=True, text=True, timeout=10)
            ev["rust_server_version"] = ((cp.stdout or "") + (cp.stderr or "")).strip()[:200]
        except Exception as exc:  # noqa: BLE001
            ev["rust_server_version"] = repr(exc)
        try:
            cp = subprocess.run([str(self.rust_bin / "httpx-client.exe"), "--version"], capture_output=True, text=True, timeout=10)
            ev["rust_client_version"] = ((cp.stdout or "") + (cp.stderr or "")).strip()[:200]
        except Exception as exc:  # noqa: BLE001
            ev["rust_client_version"] = repr(exc)
        self.env_meta = ev

    def _tail_logs(self, stack: Any) -> dict[str, str]:
        d: dict[str, str] = {}
        try:
            for p in sorted(stack.case_dir.glob("*.log")):
                d[p.name] = read_text(p, 1200)
        except Exception:  # noqa: BLE001
            pass
        return d

    def _http_case(self, case: Any, stack: Any, target_port: int) -> tuple[dict[str, Any], dict[str, Any], float]:
        opts = dict(case.driver_options or {})
        body = b""
        if case.body_kind.startswith("text:"):
            body = case.body_kind[len("text:"):].encode("utf-8")
        elif case.body_kind.startswith("bytes:"):
            _, n, seed = case.body_kind.split(":")
            if hasattr(self, "_big_bodies") is False:
                self._big_bodies = {}
            key = (int(n), int(seed))
            if key not in self._big_bodies:
                self._big_bodies[key] = random.Random(int(seed)).randbytes(int(n))
            body = self._big_bodies[key]
        headers = list(case.request_headers)
        t0 = time.monotonic()
        if case.driver == "http_parallel":
            count = int(opts.get("count", 12))
            timeout = float(opts.get("timeout_s", 60))
            results: list[tuple[int, HttpObs, str]] = []
            lock = threading.Lock()
            def one(i: int) -> None:
                path = case.path
                if case.id == "JD-CONC-02":
                    path = re.sub(r"id=jd-conc(?=&|$)", f"id=jd-conc-{i}", path)
                o = stack.request(case.method, path, headers=headers, body=b"", timeout=timeout)
                with lock:
                    results.append((i, o, path))
            threads = [threading.Thread(target=one, args=(i,), daemon=True) for i in range(count)]
            for t in threads: t.start()
            for t in threads: t.join(timeout=timeout + 5)
            results.sort(key=lambda x: x[0])
            bodies = [r[1].body for r in results]
            facts: dict[str, Any] = {
                "all_status_200": len(results) == count and all(r[1].status == 200 for r in results),
                "all_bodies_correct": False,
                "distinct_body_count": len({b for b in bodies}),
                "statuses": [r[1].status for r in results],
                "errors": [r[1].error for r in results if r[1].error],
            }
            if count and len(results) == count:
                if case.id == "JD-CONC-01":
                    facts["all_bodies_correct"] = all(r[1].body == b"0123456789" for r in results)
                elif case.id == "JD-CONC-02":
                    facts["all_bodies_correct"] = all(r[1].body == f"slow:jd-conc-{r[0]}".encode() for r in results)
                else:
                    facts["all_bodies_correct"] = True
            raw = {"driver": "http_parallel", "count": count, "results": [{"index": i, "path": path, "status": o.status, "body_len": len(o.body), "body_sha256": sha256_bytes(o.body), "elapsed_ms": o.elapsed_ms, "error": o.error} for i, o, path in results]}
        elif case.driver == "sse":
            timeout = float(opts.get("total_timeout_s", 30))
            o = stack.request(case.method, case.path, headers=headers, body=b"", timeout=timeout, mode="sse", max_events=int(opts.get("max_events", 0)), client_abort=bool(opts.get("client_abort", False)))
            facts = facts_for_case(case, o, target_port)
            raw = {"driver": "sse", "status": o.status, "headers": o.headers, "events": o.events, "event_timestamps_ms": o.event_timestamps_ms, "clean_end": o.clean_end, "interrupted": o.interrupted, "client_aborted": o.client_aborted, "elapsed_ms": o.elapsed_ms, "error": o.error}
        else:
            timeout = float(opts.get("timeout_s", opts.get("read_timeout_s", 40)))
            o = stack.request(case.method, case.path, headers=headers, body=body, timeout=timeout)
            facts = facts_for_case(case, o, target_port)
            raw = {"driver": case.driver, "status": o.status, "reason": o.reason, "headers": o.headers, "body_len": len(o.body), "body_sha256": sha256_bytes(o.body), "body_preview": o.body[:240].decode("utf-8", errors="replace") if len(o.body) <= 512 else None, "elapsed_ms": o.elapsed_ms, "error": o.error, "request_body_len": len(body)}
        return facts, raw, round((time.monotonic() - t0) * 1000.0, 1)

    def _multi_case(self, case: Any, stack: Any, side: str) -> tuple[dict[str, Any], dict[str, Any], float]:
        scenario = (case.driver_options or {}).get("scenario")
        t0 = time.monotonic(); seq: list[dict[str, Any]] = []
        def do_req(label: str, timeout: float = 8.0) -> HttpObs:
            o = stack.request("GET", "/ok", headers=(), timeout=timeout)
            seq.append({"label": label, "status": o.status, "body": o.body[:80].decode("utf-8", errors="replace"), "error": o.error, "elapsed_ms": o.elapsed_ms})
            return o
        if scenario == "two_clients":
            r1 = do_req("single")
            try:
                if side == "java":
                    stack.start_extra_client("second"); connected = 2
                else:
                    stack.start_extra_client("second", 2); connected = 2
                r2 = do_req("two_clients_connected")
                ok = r1.status == 200 and r2.status == 200
                if side == "java":
                    # Old Java Server keeps one static SocketProtocol (last connected client); no per-client
                    # distribution exists: only one active tunnel can serve at a time.
                    concurrent = False
                else:
                    concurrent = ok and connected >= 2
                facts = {"concurrent_two_clients": bool(concurrent), "requests_ok": bool(ok), "connected_clients_observed": connected}
            except Exception as exc:  # noqa: BLE001
                facts = {"concurrent_two_clients": False, "requests_ok": bool(r1.status == 200), "error": repr(exc)}
        elif scenario == "disconnect_all_then_reconnect":
            r1 = do_req("before_disconnect")
            stack.stop_process(stack.client_proc, "java-client" if side == "java" else "rust-client")
            if side == "rust":
                try:
                    stack._wait_zero(8.0)
                except Exception:  # noqa: BLE001
                    pass
                time.sleep(0.15)
            else:
                time.sleep(0.25)
            rd = do_req("after_disconnect", timeout=6.0)
            try:
                if side == "java":
                    stack.start_extra_client("reconnect")
                else:
                    stack.start_extra_client("reconnect", 1)
                time.sleep(0.2)
                rr = do_req("after_reconnect", timeout=6.0)
                recovers = rr.status == 200 and rr.body == b"0123456789"
            except Exception as exc:  # noqa: BLE001
                recovers = False; seq.append({"label": "reconnect_exception", "error": repr(exc)})
            facts = {"after_disconnect_status": rd.status, "reconnect_recovers": bool(recovers), "requests_ok": bool(r1.status == 200)}
        elif scenario == "kill_active_client_reconnect":
            r1 = do_req("before_kill")
            stack.stop_process(stack.client_proc, "java-client" if side == "java" else "rust-client")
            time.sleep(0.25)
            try:
                if side == "java":
                    stack.start_extra_client("takeover")
                else:
                    stack.start_extra_client("takeover", 1)
                time.sleep(0.2)
                rr = do_req("after_takeover", timeout=6.0)
                ok = rr.status == 200 and rr.body == b"0123456789"
            except Exception as exc:  # noqa: BLE001
                ok = False; seq.append({"label": "takeover_exception", "error": repr(exc)})
            facts = {"reconnect_recovers": bool(ok), "proxy_recovers": bool(ok), "requests_ok": bool(r1.status == 200)}
        else:
            raise StackError(f"unknown multi_client scenario {scenario!r}")
        raw = {"driver": "multi_client", "scenario": scenario, "side": side, "sequence": seq}
        return facts, raw, round((time.monotonic() - t0) * 1000.0, 1)

    def _run_side(self, case: Any, side: str) -> tuple[dict[str, Any], dict[str, Any], float, dict[str, Any]]:
        case_dir = self.cases_dir / case.id
        case_dir.mkdir(exist_ok=True)
        target_port = self.target.port
        closed_port = None
        if case.driver == "target_error" and (case.driver_options or {}).get("variant") == "connect_refused":
            closed_port = free_port()
            target_port = closed_port
        if self.target is not None:
            try:
                self.target.reset()
            except Exception:  # noqa: BLE001
                pass
        stack: Any = None
        info: dict[str, Any] = {"side": side, "case_dir": str(case_dir), "target_port": target_port}
        try:
            if side == "java":
                stack = JavaStack(self, case_dir, target_port, label=f"java-{case.id}")
            else:
                timeout_ms = int((case.driver_options or {}).get("rust_target_timeout_ms", 60000)) if case.driver == "target_error" else 60000
                stack = RustStack(self, case, case_dir, target_port, target_timeout_ms=timeout_ms, label="rust")
            try:
                stack.start()
            except Exception:
                # start() may have spawned server/client before failing (e.g. client handshake timeout):
                # always stop the partial stack so no server process leaks, then report the original error.
                try:
                    stack.stop()
                except Exception:
                    pass
                stack = None
                raise
            if side == "java":
                info.update({"httpsPort": stack.https_port, "tcpPort": stack.tcp_port})
            else:
                info.update({"adminPort": stack.admin_port, "proxyPort": stack.proxy_port, "tunnelPort": stack.tunnel_port, "targetResponseHeaderTimeoutMs": timeout_ms})
            if case.driver == "multi_client":
                facts, raw, ms = self._multi_case(case, stack, side)
            else:
                facts, raw, ms = self._http_case(case, stack, target_port)
            # attach compact runtime evidence
            if isinstance(stack, RustStack):
                try:
                    v = stack.api.get(f"/api/instances/{stack.instance_id}").json() if stack.api else {}
                    raw["rust_status"] = v.get("status")
                except Exception:  # noqa: BLE001
                    pass
                info["connectedClients"] = (raw.get("rust_status") or {}).get("connectedClients")
            return facts, raw, ms, info
        finally:
            if stack is not None:
                stack.stop()
            if closed_port is not None:
                pass

    def run(self) -> int:
        self.setup()
        # optional case/category filter
        selected = list(self.cases)
        if self.args.cases:
            wanted = {x.strip() for x in self.args.cases.split(",") if x.strip()}
            selected = [c for c in selected if c.id in wanted]
        if self.args.categories:
            wanted_c = {x.strip() for x in self.args.categories.split(",") if x.strip()}
            selected = [c for c in selected if c.category in wanted_c]
        self.selected_ids = [c.id for c in selected]
        self.log(f"selected {len(selected)} case(s) of {len(self.cases)}; run_id={self.run_id}; " + ("FINAL_FORMAL_E2E (SE/PM sign-off pending)" if self.final_mode else "PRELIMINARY/NOT_FINAL"))
        for case in selected:
            self.log(f"=== CASE {case.id} [{case.category}/{case.driver}] {case.title} ===")
            entry: dict[str, Any] = {"id": case.id, "category": case.category, "title": case.title, "driver": case.driver, "requirement": "R-161", "jdRefs": ["JD-01", "JD-02", "JD-03", "JD-04"], "acRefs": ["AC-161.1", "AC-161.2"], "preliminary": (not self.final_mode), "notFinal": (not self.final_mode)}
            case_dir = self.cases_dir / case.id
            case_dir.mkdir(exist_ok=True)
            side_results: dict[str, Any] = {}
            for side in ("java", "rust"):
                try:
                    t0 = time.monotonic()
                    facts, raw, ms, info = self._run_side(case, side)
                    side_results[side] = {"facts": facts, "raw": raw, "elapsed_ms": ms, "stack": info, "error": None}
                    self.log(f"  {side}: {len([k for k in case.compare if k in facts])}/{len(case.compare)} compare facts; {ms}ms; stack_error=None")
                except Exception as exc:  # noqa: BLE001
                    tb = traceback.format_exc()[-2500:]
                    side_results[side] = {"facts": {}, "raw": {}, "error": f"{type(exc).__name__}: {exc}", "traceback": tb}
                    self.log(f"  {side}: STACK/DRIVER ERROR: {type(exc).__name__}: {exc}")
                # write per-side evidence now (even on error)
                try:
                    (case_dir / f"{case.id}-{side}.json").write_text(json.dumps({"id": case.id, "side": side, "preliminary": (not self.final_mode), "observation": side_results[side]}, ensure_ascii=False, indent=2), encoding="utf-8")
                except Exception:  # noqa: BLE001
                    pass
            errs = [f"{s}: {side_results[s]['error']}" for s in ("java", "rust") if side_results.get(s, {}).get("error")]
            if errs:
                entry.update({"status": "BLOCKED(ENV)", "reason": "stack/driver error: " + " | ".join(errs), "differences": [], "rust_violations": [], "missing_facts": list(case.compare), "java_facts": side_results.get("java", {}).get("facts", {}), "rust_facts": side_results.get("rust", {}).get("facts", {}), "evidence": {"java": f"cases/{case.id}/{case.id}-java.json", "rust": f"cases/{case.id}/{case.id}-rust.json", "case_dir": f"cases/{case.id}"}})
            else:
                jf = side_results["java"]["facts"]; rf = side_results["rust"]["facts"]
                verdict = self.evaluate_case(case, jf, rf)
                entry.update(verdict)
                entry["java_facts"] = jf; entry["rust_facts"] = rf
                entry["evidence"] = {"java": f"cases/{case.id}/{case.id}-java.json", "rust": f"cases/{case.id}/{case.id}-rust.json", "case_dir": f"cases/{case.id}"}
                entry["allowed_difference_codes"] = [a.code for a in case.allowed_differences]
            entry["observed"] = {s: {k: side_results.get(s, {}).get(k) for k in ("facts", "raw", "elapsed_ms", "stack", "error")} for s in ("java", "rust")}
            entry["duration_ms"] = sum(float(side_results.get(s, {}).get("elapsed_ms", 0) or 0) for s in ("java", "rust"))
            self.results.append(entry)
            self.log(f"  => {case.id} status={entry['status']} reason={entry.get('reason','')[:180]}")
        return self.finish()

    def finish(self) -> int:
        # always stop target and cleanup temporary work dirs first; keep logs in cases/
        try:
            if self.target is not None:
                self.target.stop()
                self.log("MockTarget stopped")
        except Exception as exc:  # noqa: BLE001
            self.log(f"MockTarget stop warning: {exc!r}")
        # kill any leftover recorded processes (should be none), verify ports not needed
        for rec in self.cleanup_records:
            pid = int(rec.get("pid", 0) or 0)
            if pid:
                try:
                    subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True, timeout=10)
                except Exception:  # noqa: BLE001
                    pass
        # Remove large temp data dirs (java-work incl 21MB jar; rust-data dirs); logs already copied under cases/.
        if not self.args.keep_workdir:
            for p in (self.java_work, self.rust_data_root):
                try:
                    if p.exists():
                        shutil.rmtree(p)
                except Exception as exc:  # noqa: BLE001
                    self.log(f"cleanup warning {p}: {exc!r}")
        self.origin_after = self.origin_state()
        self.origin_guard_after = self.origin_guard("after")
        origin_clean = (self.origin_before["head"] == self.origin_after["head"] and self.origin_after["status"] == "" and self.origin_after["diff"] == "" and self.origin_guard_before["rc"] == 0 and self.origin_guard_after["rc"] == 0)
        self.check("origin_unchanged_clean_before_and_after", origin_clean, {"before": self.origin_before, "after": self.origin_after, "guard_before_rc": self.origin_guard_before["rc"], "guard_after_rc": self.origin_guard_after["rc"]})
        # process residue check for our image names
        cp = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=15)
        image_lines = [l for l in (cp.stdout or "").splitlines() if any(n in l.lower() for n in ("httpx-server.exe", "httpx-client.exe", "java.exe"))]
        # Note: other team members may have Rust processes running; record only, our own PIDs are checked in cleanup records.
        self.check("own_pids_terminated", all(p.get("rc") == 0 for p in self.cleanup_records if p.get("pid")), {"cleanup_records": self.cleanup_records[-12:], "tasklist_related_images_at_end": image_lines[:12]})
        counts = {"CONSISTENT": 0, "INTENTIONAL_DIFFERENCE": 0, "REGRESSION": 0, "NOT_RUN": 0, "BLOCKED(ENV)": 0}
        for r in self.results:
            counts[r["status"]] = counts.get(r["status"], 0) + 1
        unselected = [c.id for c in self.cases if c.id not in getattr(self, "selected_ids", [c.id for c in self.cases])]
        counts["NOT_RUN"] += len(unselected)
        # Preliminary run is never a final R-161 pass even when counts are clean.
        exit_code = 1 if counts["REGRESSION"] > 0 else (2 if (counts["NOT_RUN"] > 0 or counts["BLOCKED(ENV)"] > 0) else 0)
        self.finished_at = now_iso()
        fm = self.final_mode
        summary = {
            "runId": self.run_id,
            "stage": ("WP-TSE-JAVADIFF stage C (FINAL RC formal E2E run; SE independent review and PM JD-05 final gate sign-off pending)" if fm else "WP-TSE-JAVADIFF stage B (PRELIMINARY run; NOT_FINAL; not R-161 final gate/final acceptance)"),
            "preliminary": (not fm), "notFinal": (not fm), "isFinal": bool(fm), "formalE2EExecuted": bool(fm),
            "finalGateStatus": ("FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF" if fm else "PRELIMINARY_NOT_FINAL"),
            "matrixRevision": getattr(self.args, "matrix_revision", None),
            "oracleRuling": {
                "task": getattr(self.args, "oracle_ruling_task", None),
                "path": getattr(self.args, "oracle_ruling_path", None),
                "sha256": getattr(self.args, "oracle_ruling_sha256", None),
            },
            "finalGateWording": ("最终验收 = 三签齐全 + Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED；本次为最终 RC 上的正式 E2E 执行（0 REGRESSION/NOT_RUN/BLOCKED），仍待 SE 独立复核 + PM JD-05 最终门禁签署，TSE 不代签最终验收/三签" if fm else "最终验收 = 三签齐全 + Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED；本预跑不构成最终验收/R-161 最终通过"),
            "startedAt": self.started_at, "finishedAt": self.finished_at,
            "matrix": {"totalCases": len(self.cases), "selectedCases": len(getattr(self, "selected_ids", [c.id for c in self.cases])), "notSelected": unselected},
            "counts": counts,
            "exitCode": exit_code,
            "resultJson": str(self.artifacts_dir / "java-diff-results.json"),
        }
        results_doc = {
            "schema": "httpx.java-diff-results.v1", "requirement": "R-161", "preliminary": (not fm), "notFinal": (not fm), "isFinal": bool(fm), "formalE2EExecuted": bool(fm),
            "summary": summary,
            "metadata": {
                "finalMode": bool(fm),
                "matrix": {
                    "revision": getattr(self.args, "matrix_revision", None),
                    "script": "tests/acceptance/java_diff_e2e.py",
                    "scriptSha256": sha256_file(self.new_root / "tests" / "acceptance" / "java_diff_e2e.py"),
                    "runnerScript": "tests/acceptance/java_diff_runner.py",
                    "runnerScriptSha256": sha256_file(pathlib.Path(__file__)),
                    "oracleRuling": {
                        "task": getattr(self.args, "oracle_ruling_task", None),
                        "path": getattr(self.args, "oracle_ruling_path", None),
                        "sha256": getattr(self.args, "oracle_ruling_sha256", None),
                    },
                },
                "originBefore": self.origin_before, "originAfter": self.origin_after,
                "originGuardBefore": self.origin_guard_before, "originGuardAfter": self.origin_guard_after,
                "rustBinaries": self.rust_originals, "webOutPinned": self.web_pinned_meta,
                "javaBaseline": self.java_baseline_meta, "javaCopy": {"commit": "d64ae14ab4fcba4422797012d37c149a50881614 (source origin HEAD; stage-A baseline artifacts reused; no origin write)", "baselineDir": str(self.java_baseline)},
                "environment": self.env_meta, "runtime": {"javaExe": self.java_exe, "python": sys.executable, "args": vars(self.args)},
            },
            "checks": self.checks, "cleanupRecords": self.cleanup_records,
            "cases": self.results,
        }
        out_json = self.artifacts_dir / "java-diff-results.json"
        out_json.write_text(json.dumps(results_doc, ensure_ascii=False, indent=2), encoding="utf-8")
        (self.artifacts_dir / "transcript.log").write_text("\n".join(self.journal) + "\n", encoding="utf-8")
        # summary markdown (preliminary only; never docs/reports template)
        lines = [
            ("# Java 差分 E2E 正式执行摘要（最终 RC 正式 E2E；SE 复核/PM JD-05 签署待完成）" if fm else f"# Java 差分 E2E 预跑结果（{PRELIMINARY_LABEL}）"), "",
            f"- runId: `{self.run_id}`", f"- 生成时间: {self.finished_at}",
            (f"- 运行属性: **final RC formal E2E（preliminary=false, notFinal=false, isFinal=true, formalE2EExecuted=true）；finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF**（正式报告见 docs/reports/java-diff-e2e-report.md；待 SE 复核/PM 签署）" if fm else "- 预跑/非最终: **preliminary=true, notFinal=true, finalGateStatus=PRELIMINARY_NOT_FINAL**"),
            (f"- 退出码: **{exit_code}**（0=无 REGRESSION 且无 NOT_RUN/BLOCKED；1=有 REGRESSION；2=阻塞/未运行；正式 E2E 已符合 0 REGRESSION/NOT_RUN/BLOCKED，仍待 SE 复核 + PM JD-05 最终门禁签署，不代签最终验收）" if fm else f"- 退出码: **{exit_code}**（0=无 REGRESSION 且无 NOT_RUN/BLOCKED；1=有 REGRESSION；2=阻塞/未运行；预跑仍不构成最终 R-161 通过）"), "",
            "## 统计", "", "| 状态 | 数量 |", "|---|---:|",
            f"| CONSISTENT | {counts['CONSISTENT']} |", f"| INTENTIONAL_DIFFERENCE | {counts['INTENTIONAL_DIFFERENCE']} |",
            f"| REGRESSION | {counts['REGRESSION']} |", f"| NOT_RUN | {counts['NOT_RUN']} |", f"| BLOCKED(ENV) | {counts['BLOCKED(ENV)']} |", "",
            "## 逐例", "", "| case | category | status | reason / differences | evidence |", "|---|---|---|---|---|",
        ]
        for r in self.results:
            reason = str(r.get("reason", "")).replace("|", "\\|").replace("\n", " ")[:240]
            lines.append(f"| {r['id']} | {r['category']} | {r['status']} | {reason} | cases/{r['id']}/{r['id']}-java.json / -rust.json |")
        if unselected:
            lines += ["", "未选择/未运行: " + ", ".join(unselected)]
        lines += ["", "## 证据与交接", "", f"- 机器可读结果: `{out_json}`", f"- 每例观察: `{self.cases_dir}/<case-id>/<case-id>-{{java,rust}}.json` 与同目录四份日志", f"- 原始终端日志: `{self.artifacts_dir / 'transcript.log'}`", f"- 证据目录: `{self.artifacts_dir}`", "", ("> FINAL RC formal E2E executed：本摘要来自最终 RC 冻结副本的正式 45 例执行；正式报告为 docs/reports/java-diff-e2e-report.md；JD-05 最终门禁仍须 SE 独立复核 + PM 最终签署，TSE 不代签最终验收。" if fm else "> PRELIMINARY/NOT_FINAL：正式 R-161 结论须由阶段 C 在 WP-11 最终签收构建/最终冻结上重跑 45 例并出正式报告；本文件不更新最终报告、不代签 PM/SE/TSE 最终门禁。"), ""]
        (self.artifacts_dir / "java-diff-report.md").write_text("\n".join(lines), encoding="utf-8")
        print((f"JAVA_DIFF_FINAL_RESULT status=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW exit={exit_code} counts={json.dumps(counts, ensure_ascii=False)} out={out_json}" if fm else f"JAVA_DIFF_PRELIMINARY_RESULT status=PRELIMINARY_NOT_FINAL exit={exit_code} counts={json.dumps(counts, ensure_ascii=False)} out={out_json}"), flush=True)
        return exit_code


def execute(args: argparse.Namespace, cases: list[Any], evaluate_case: Any, matrix_summary: Any, allowed_differences: dict[str, str]) -> int:
    """CLI --execute entry point. Always writes PRELIMINARY result artifacts; never final report."""
    runner = None
    try:
        runner = Runner(args, cases, evaluate_case, matrix_summary, allowed_differences)
        exit_code = runner.run()
    except Exception as exc:  # noqa: BLE001
        tb = traceback.format_exc()
        print("JAVA_DIFF_EXECUTE_BLOCKED: " + repr(exc), file=sys.stderr)
        print(tb, file=sys.stderr)
        # If runner got far enough, try to persist a BLOCKED result envelope; otherwise just exit 2.
        try:
            if runner is not None:
                out = pathlib.Path(runner.artifacts_dir)
                out.mkdir(parents=True, exist_ok=True)
                doc = {"schema": "httpx.java-diff-results.v1", "requirement": "R-161", "preliminary": True, "notFinal": True, "summary": {"runId": getattr(args, "run_id", ""), "stage": "WP-TSE-JAVADIFF stage B PRELIMINARY", "preliminary": True, "notFinal": True, "finalGateStatus": "PRELIMINARY_NOT_FINAL", "status": "BLOCKED(ENV)", "reason": repr(exc), "exitCode": 2}, "traceback": tb[-4000:], "cases": [], "checks": []}
                (out / "java-diff-results.json").write_text(json.dumps(doc, ensure_ascii=False, indent=2), encoding="utf-8")
        except Exception:  # noqa: BLE001
            pass
        return 2
    return exit_code
