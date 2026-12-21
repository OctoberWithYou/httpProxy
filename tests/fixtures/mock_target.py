"""Controllable upstream target ("Mock Target") for data-plane and metrics tests.

Three listeners (all loopback by default; HTTP/TLS are independent):
    http://127.0.0.1:<port>            programmable target endpoints
    https://127.0.0.1:<tls_port>       optional TLS listener (test PKI / self-signed)
    http://127.0.0.1:<control_port>    control API - never routed through the proxy

The HTTP parser is deliberately raw: it preserves the exact request-target,
method spelling, header order/duplicates and body bytes, so path-fidelity and
header-filtering requirements (R-67, R-70, R-71) can be asserted byte-exactly.

Route summary (full table in docs/test-plan.md section 4.5):
    /ok /a /b /echo /hash /bytes /binary /status/<code> /redirect /cookies /hop
    /gzip /br /deflate /empty200 /204 /304 /json /sse /sse/mixedcase /sse/infinite
    /sse/abort /sse-count /slow /hang /hang-headers /count /counter
    /close-before-headers /malformed /close-mid-body /delay-body /slow-upload

Control API (JSON): GET /health, /stats, /emits ; POST /reset,
POST /release?gate=hang, POST /gate/reset?name=hang, POST /stop.

In-process use::

    from mock_target import MockTarget
    t = MockTarget().start()
    port = t.port
    ...
    t.reset(); t.release("hang"); t.stats(); t.stop()

Standalone (also used inside the Docker tools image)::

    python mock_target.py --host 0.0.0.0 --port 18080 --control-port 18081
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import random
import socket
import socketserver
import ssl
import struct
import sys
import tempfile
import threading
import time
import zlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlsplit

_COMMON = Path(__file__).resolve().parent.parent / "common"
if str(_COMMON) not in sys.path:
    sys.path.insert(0, str(_COMMON))

_REASONS = {
    200: "OK", 201: "Created", 204: "No Content", 301: "Moved Permanently", 302: "Found",
    304: "Not Modified", 400: "Bad Request", 401: "Unauthorized", 403: "Forbidden", 404: "Not Found",
    405: "Method Not Allowed", 413: "Payload Too Large", 418: "I'm a teapot", 426: "Upgrade Required",
    429: "Too Many Requests", 500: "Internal Server Error", 502: "Bad Gateway", 503: "Service Unavailable",
    504: "Gateway Timeout",
}

_GZIP_PLAIN = b"httpx-gzip-payload-" * 64
_GZIP_BYTES = gzip.compress(_GZIP_PLAIN, compresslevel=6, mtime=0)
_DEFLATE_BYTES = zlib.compress(_GZIP_PLAIN)
_BR_BYTES = b"BR-OPAQUE-\x00\x01\xff" * 12
_SSE_EVENT = "data: {:02d}\n\n"  # 10 bytes for event indexes 0..99


class TargetState:
    """Thread-safe counters and control gates shared by all target listeners."""

    def __init__(self) -> None:
        self.lock = threading.RLock()
        self._gates: dict[str, threading.Event] = {}
        self.stop_event = threading.Event()
        self.reset()

    # -- lifecycle -----------------------------------------------------------
    def reset(self) -> None:
        with self.lock:
            self.hits: dict[str, int] = {}
            self.requests: list[dict] = []
            self.emits: list[dict] = []
            self.closed_events: list[dict] = []
            self.total_requests = 0
            self.connections = 0
            self.active = 0
            self.max_active = 0
            self.count_seq = 0
            self.started_at = time.time()

    def gate(self, name: str) -> threading.Event:
        with self.lock:
            ev = self._gates.get(name)
            if ev is None:
                ev = threading.Event()
                self._gates[name] = ev
            return ev

    def release(self, name: str = "hang") -> None:
        self.gate(name).set()

    def reset_gate(self, name: str = "hang") -> None:
        self.gate(name).clear()

    def release_all(self) -> None:
        with self.lock:
            gates = list(self._gates.values())
        for ev in gates:
            ev.set()

    # -- recording -----------------------------------------------------------
    def connection_opened(self) -> None:
        with self.lock:
            self.connections += 1
            self.active += 1
            self.max_active = max(self.max_active, self.active)

    def connection_closed(self) -> None:
        with self.lock:
            self.active = max(0, self.active - 1)

    def record_request(self, *, method: str, raw_target: str, path: str, headers: list, body: bytes) -> dict:
        lower = {k.lower(): v for k, v in headers}
        rec = {
            "method": method,
            "rawTarget": raw_target,
            "path": path,
            "headers": [[k, v] for k, v in headers],
            "bodyLen": len(body),
            "bodySha256": hashlib.sha256(body).hexdigest(),
            "host": lower.get("host"),
            "acceptEncoding": lower.get("accept-encoding"),
            "tsMono": time.monotonic_ns(),
        }
        with self.lock:
            self.total_requests += 1
            self.hits[path] = self.hits.get(path, 0) + 1
            self.requests.append(rec)
            if len(self.requests) > 500:
                self.requests = self.requests[-500:]
        return rec

    def record_emit(self, route: str, stream_id: str, event: int, size: int) -> None:
        with self.lock:
            self.emits.append({"route": route, "id": stream_id, "event": event, "bytes": size, "tsNs": time.monotonic_ns()})
            if len(self.emits) > 5000:
                self.emits = self.emits[-5000:]

    def record_closed(self, detail: str, raw_target: str = "") -> None:
        with self.lock:
            self.closed_events.append({"tsNs": time.monotonic_ns(), "detail": detail, "rawTarget": raw_target})
            if len(self.closed_events) > 500:
                self.closed_events = self.closed_events[-500:]

    def snapshot(self) -> dict:
        with self.lock:
            return {
                "hits": dict(self.hits),
                "totalRequests": self.total_requests,
                "requests": list(self.requests),
                "connections": self.connections,
                "active": self.active,
                "maxActive": self.max_active,
                "emits": list(self.emits),
                "closedEvents": list(self.closed_events),
                "countSeq": self.count_seq,
                "gates": {k: ev.is_set() for k, ev in self._gates.items()},
                "startedAt": self.started_at,
            }


# ---------------------------------------------------------------------------
# Raw HTTP helpers
# ---------------------------------------------------------------------------

def _split_request(raw: bytes):
    head, _, rest = raw.partition(b"\r\n\r\n")
    lines = head.split(b"\r\n")
    if not lines or lines[0].count(b" ") < 2:
        raise ValueError("malformed HTTP request line")
    method, raw_target, _version = lines[0].decode("latin-1").split(" ", 2)
    headers: list[tuple[str, str]] = []
    for line in lines[1:]:
        if b":" not in line:
            continue
        k, v = line.split(b":", 1)
        headers.append((k.decode("latin-1").strip(), v.decode("latin-1").strip()))
    return method, raw_target, headers, rest


def _read_chunked(sock: socket.socket, initial: bytes) -> bytes:
    buf = bytearray(initial)
    out = bytearray()
    pos = 0

    def need(n: int) -> None:
        while len(buf) < n:
            chunk = sock.recv(65536)
            if not chunk:
                raise ConnectionError("eof inside chunked request body")
            buf.extend(chunk)

    while True:
        while True:
            idx = buf.find(b"\r\n", pos)
            if idx != -1:
                break
            chunk = sock.recv(65536)
            if not chunk:
                raise ConnectionError("eof before chunk size")
            buf.extend(chunk)
        size_line = bytes(buf[pos:idx]).split(b";", 1)[0].strip()
        size = int(size_line, 16)
        pos = idx + 2
        if size == 0:
            break
        need(pos + size + 2)
        out += buf[pos:pos + size]
        pos += size + 2
    return bytes(out)


def _read_body(sock: socket.socket, headers: list[tuple[str, str]], rest: bytes) -> bytes:
    lower = {k.lower(): v for k, v in headers}
    if "chunked" in lower.get("transfer-encoding", "").lower():
        return _read_chunked(sock, rest)
    length = int(lower.get("content-length", "0") or 0)
    data = bytearray(rest)
    while len(data) < length:
        chunk = sock.recv(min(65536, length - len(data)))
        if not chunk:
            break
        data.extend(chunk)
    return bytes(data[:length])


def _send_response(sock: socket.socket, method: str, status: int, headers: list[tuple[str, str]], body: bytes = b"") -> None:
    reason = _REASONS.get(status, "Status")
    hdrs = list(headers)
    lower = {k.lower() for k, _ in hdrs}
    if status not in (204, 304) and not (100 <= status < 200) and "content-length" not in lower and "transfer-encoding" not in lower:
        hdrs.append(("Content-Length", str(len(body))))
    if "connection" not in lower:
        hdrs.append(("Connection", "close"))
    head = f"HTTP/1.1 {status} {reason}\r\n" + "".join(f"{k}: {v}\r\n" for k, v in hdrs) + "\r\n"
    sock.sendall(head.encode("latin-1"))
    if method.upper() != "HEAD" and body and status not in (204, 304) and not (100 <= status < 200):
        sock.sendall(body)


def _send_json(sock: socket.socket, method: str, status: int, obj, extra_headers: list[tuple[str, str]] | None = None) -> None:
    body = json.dumps(obj, ensure_ascii=True, separators=(",", ":")).encode("utf-8")
    headers = [("Content-Type", "application/json")] + list(extra_headers or [])
    _send_response(sock, method, status, headers, body)


def _send_chunk(sock: socket.socket, data: bytes) -> None:
    """Send one HTTP/1.1 chunk (empty data writes the terminating zero chunk)."""
    if not data:
        sock.sendall(b"0\r\n\r\n")
        return
    sock.sendall(f"{len(data):x}\r\n".encode("ascii") + data + b"\r\n")


def _send_sse_head(sock: socket.socket, content_type: str = "text/event-stream; charset=utf-8") -> None:
    head = (
        "HTTP/1.1 200 OK\r\n"
        f"Content-Type: {content_type}\r\n"
        "Cache-Control: no-cache\r\n"
        "Transfer-Encoding: chunked\r\n"
        "Connection: close\r\n"
        "\r\n"
    )
    sock.sendall(head.encode("latin-1"))


def _rst_close(sock: socket.socket) -> None:
    """Close with SO_LINGER(1, 0) so the peer observes a TCP RST."""
    try:
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
    except OSError:
        pass
    try:
        sock.close()
    except OSError:
        pass


# ---------------------------------------------------------------------------
# Target request handler
# ---------------------------------------------------------------------------

class _TargetHandler(socketserver.BaseRequestHandler):
    """Raw socket handler for the programmable target endpoints (see module docstring)."""

    def handle(self) -> None:  # noqa: C901 - a routing table is naturally branchy
        sock: socket.socket = self.request
        app: "MockTarget" = self.server.app  # type: ignore[attr-defined]
        state = app.state
        state.connection_opened()
        raw_target = ""
        try:
            sock.settimeout(30.0)
            buf = bytearray()
            while b"\r\n\r\n" not in buf:
                chunk = sock.recv(65536)
                if not chunk:
                    return
                buf.extend(chunk)
                if len(buf) > 131072:
                    _send_response(sock, "GET", 400, [("Content-Type", "text/plain")], b"header too large")
                    return
            self._first_bytes = bytes(buf)
            self._serve(sock, app, state)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError, ssl.SSLError, socket.timeout, OSError) as exc:
            state.record_closed(f"{type(exc).__name__}: {exc}", raw_target)
        finally:
            state.connection_closed()
            try:
                sock.close()
            except OSError:
                pass

    # ------------------------------------------------------------------
    def _serve(self, sock: socket.socket, app: "MockTarget", state: TargetState) -> None:
        method, raw_target, headers, rest = _split_request(self._first_bytes)
        parsed = urlsplit(raw_target)
        path = parsed.path or "/"
        # Path-fidelity probes append percent-encoded/odd segments after /echo
        # (e.g. /echo%2F1//a/../b).  Route those to the echo endpoint while
        # still reporting the exact rawTarget and path in the response.
        route = path
        lower_path = path.lower()
        if lower_path == "/echo" or lower_path.startswith("/echo%2f") or lower_path.startswith("/echo/"):
            route = "/echo"
        query = parse_qs(parsed.query, keep_blank_values=True)
        q = lambda name, default=None: (query.get(name) or [default])[0]  # noqa: E731

        # Slow upload must read its body incrementally before the generic body reader.
        if path == "/slow-upload":
            body = self._read_slow_upload(sock, headers, rest, float(q("ms", "200") or 200))
            state.record_request(method=method, raw_target=raw_target, path=path, headers=headers, body=body)
            _send_json(sock, method, 200, {"len": len(body), "sha256": hashlib.sha256(body).hexdigest()})
            return

        body = _read_body(sock, headers, rest)
        record = state.record_request(method=method, raw_target=raw_target, path=route, headers=headers, body=body)

        # ---- fixed small endpoints -------------------------------------
        if route == "/ok":
            _send_response(sock, method, 200, [("Content-Type", "text/plain"), ("X-Target", "ok")], b"0123456789")
        elif route == "/a":
            _send_response(sock, method, 200, [("Content-Type", "text/plain")], b"A" * 100)
        elif route == "/b":
            _send_response(sock, method, 200, [("Content-Type", "text/plain")], b"B" * 20)
        elif route == "/json":
            _send_response(sock, method, 200, [("Content-Type", "application/json")], b'{"ok":true,"json":true}')
        elif route == "/echo":
            _send_json(sock, method, 200, record)
        elif route == "/hash":
            _send_json(sock, method, 200, {
                "len": len(body), "sha256": hashlib.sha256(body).hexdigest(),
                "headHex": body[:16].hex(), "tailHex": body[-16:].hex() if body else "",
            })
        elif path in ("/bytes", "/binary"):
            n = int(q("n", "1024") or 1024)
            seed = int(q("seed", "0") or 0)
            if n < 0 or n > 64 * 1024 * 1024:
                _send_response(sock, method, 400, [("Content-Type", "text/plain")], b"bad n")
                return
            payload = random.Random(seed).randbytes(n)
            _send_response(sock, method, 200, [("Content-Type", "application/octet-stream")], payload)
        elif path == "/gzip":
            _send_response(sock, method, 200, [("Content-Type", "text/plain"), ("Content-Encoding", "gzip")], _GZIP_BYTES)
        elif path == "/br":
            _send_response(sock, method, 200, [("Content-Type", "text/plain"), ("Content-Encoding", "br")], _BR_BYTES)
        elif path == "/deflate":
            _send_response(sock, method, 200, [("Content-Type", "text/plain"), ("Content-Encoding", "deflate")], _DEFLATE_BYTES)
        elif path == "/empty200":
            _send_response(sock, method, 200, [("Content-Type", "text/plain")], b"")
        elif path == "/204":
            _send_response(sock, method, 204, [], b"")
        elif path == "/304":
            _send_response(sock, method, 304, [("ETag", '"v1"')], b"")
        elif path == "/redirect":
            _send_response(sock, method, 302, [("Location", q("to", "/redirected") or "/redirected")], b"redirect")
        elif path == "/cookies":
            _send_response(sock, method, 200, [
                ("Content-Type", "text/plain"), ("X-Resp", "v"),
                ("Set-Cookie", "a=1; Path=/"), ("Set-Cookie", "b=2; Path=/"),
            ], b"cookies")
        elif path == "/hop":
            _send_response(sock, method, 200, [
                ("Content-Type", "text/plain"), ("Connection", "X-Remove"), ("X-Remove", "1"),
                ("Keep-Alive", "timeout=5"), ("Upgrade", "websocket"),
                ("Proxy-Authenticate", "Basic"), ("X-Keep", "keep"),
            ], b"hop")
        elif path.startswith("/status/"):
            try:
                code = int(path.rsplit("/", 1)[-1])
            except ValueError:
                code = 200
            payload = (q("body", f"status-{code}") or "").encode("utf-8")
            ctype = q("ct", "text/plain") or "text/plain"
            _send_response(sock, method, code, [("Content-Type", ctype)], payload)

        # ---- timing / blocking endpoints -------------------------------
        elif path == "/slow":
            ms = float(q("ms", "0") or 0)
            if ms > 0:
                time.sleep(ms / 1000.0)
            payload = f"slow:{q('id', '') or ''}".encode("utf-8")
            _send_response(sock, method, 200, [("Content-Type", "text/plain")], payload)
        elif path in ("/hang", "/hang-headers"):
            gate = state.gate(q("gate", "hang") or "hang")
            max_wait = float(q("maxWaitMs", "30000") or 30000) / 1000.0
            gate.wait(timeout=max_wait)
            _send_response(sock, method, 200, [("Content-Type", "text/plain")], b"released")

        # ---- non-idempotent counters -----------------------------------
        elif path in ("/count", "/counter"):
            with state.lock:
                state.count_seq += 1
                seq = state.count_seq
            _send_json(sock, method, 200, {"seq": seq, "len": len(body), "sha256": hashlib.sha256(body).hexdigest()},
                       extra_headers=[("Cache-Control", "no-store")])

        # ---- server-sent events ----------------------------------------
        elif path == "/sse-count":
            with state.lock:
                state.count_seq += 1
                seq = state.count_seq
            _send_sse_head(sock)
            payload = f"data: {seq}\n\n".encode("ascii")
            _send_chunk(sock, payload)
            state.record_emit(path, q("id", "count") or "count", 0, len(payload))
            _send_chunk(sock, b"")
        elif path in ("/sse", "/sse/mixedcase"):
            self._serve_sse(sock, state, path, q)
        elif path == "/sse/infinite":
            self._serve_sse_infinite(sock, app, state, path, q)
        elif path == "/sse/abort":
            self._serve_sse_abort(sock, state, path, q)

        # ---- abrupt close / malformed ----------------------------------
        elif path == "/close-before-headers":
            _rst_close(sock)
        elif path == "/malformed":
            sock.sendall(b"THIS IS NOT HTTP\r\n\r\n")
        elif path == "/close-mid-body":
            head = (
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n"
                "Content-Length: 1000\r\nConnection: close\r\n\r\n"
            )
            sock.sendall(head.encode("latin-1") + b"x" * 100)
            time.sleep(0.05)
            _rst_close(sock)
        elif path == "/delay-body":
            ms = float(q("ms", "200") or 200)
            head = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 20\r\nConnection: close\r\n\r\n"
            sock.sendall(head.encode("latin-1") + b"a" * 10)
            time.sleep(ms / 1000.0)
            sock.sendall(b"b" * 10)
        else:
            _send_json(sock, method, 404, {"error": "not_found", "rawTarget": raw_target})

    # ------------------------------------------------------------------
    def _serve_sse(self, sock: socket.socket, state: TargetState, path: str, q) -> None:
        events = max(0, int(q("events", "3") or 3))
        gap_ms = float(q("gapMs", "60") or 0)
        stream_id = q("id", "sse") or "sse"
        gate_name = q("gate") or None
        start_delay_ms = float(q("startDelayMs", "0") or 0)
        if start_delay_ms > 0:
            time.sleep(start_delay_ms / 1000.0)
        ctype = "Text/Event-Stream" if path == "/sse/mixedcase" else "text/event-stream; charset=utf-8"
        _send_sse_head(sock, ctype)
        for i in range(events):
            payload = _SSE_EVENT.format(i).encode("ascii")
            _send_chunk(sock, payload)
            state.record_emit(path, stream_id, i, len(payload))
            if i == 0 and gate_name:
                state.gate(gate_name).wait(timeout=30.0)
            if i < events - 1 and gap_ms > 0:
                time.sleep(gap_ms / 1000.0)
        _send_chunk(sock, b"")

    def _serve_sse_infinite(self, sock: socket.socket, app: "MockTarget", state: TargetState, path: str, q) -> None:
        size = int(q("size", "65536") or 65536)
        interval_ms = float(q("intervalMs", "0") or 0)
        stream_id = q("id", "infinite") or "infinite"
        _send_sse_head(sock)
        seq = 0
        while not state.stop_event.is_set() and not app.stop_event.is_set():
            prefix = f"{seq:08d}".encode("ascii")
            payload = (prefix * ((size // len(prefix)) + 1))[:size]
            _send_chunk(sock, payload)
            if seq < 10 or seq % 32 == 0:
                state.record_emit(path, stream_id, seq, len(payload))
            seq += 1
            if interval_ms > 0:
                time.sleep(interval_ms / 1000.0)

    def _serve_sse_abort(self, sock: socket.socket, state: TargetState, path: str, q) -> None:
        gap_ms = float(q("gapMs", "60") or 60)
        stream_id = q("id", "abort") or "abort"
        _send_sse_head(sock)
        for i in range(2):
            payload = _SSE_EVENT.format(i).encode("ascii")
            _send_chunk(sock, payload)
            state.record_emit(path, stream_id, i, len(payload))
            if i == 0 and gap_ms > 0:
                time.sleep(gap_ms / 1000.0)
        time.sleep(0.02)
        _rst_close(sock)

    def _read_slow_upload(self, sock: socket.socket, headers: list[tuple[str, str]], rest: bytes, ms: float) -> bytes:
        lower = {k.lower(): v for k, v in headers}
        length = int(lower.get("content-length", "0") or 0)
        data = bytearray(rest)
        if length <= 0:
            return bytes(data)
        chunk_size = max(1, length // 4)
        while len(data) < length:
            if len(data) >= chunk_size and (len(data) % chunk_size) == 0:
                time.sleep(max(0.0, ms / 4000.0))
            chunk = sock.recv(min(65536, length - len(data)))
            if not chunk:
                break
            data.extend(chunk)
        return bytes(data[:length])


class _TargetTCPServer(socketserver.ThreadingMixIn, socketserver.TCPServer):
    """Thread-per-connection TCP server shared by the HTTP and TLS listeners."""
    daemon_threads = True
    allow_reuse_address = True
    request_queue_size = 128

    def __init__(self, addr, handler, app: "MockTarget") -> None:
        self.app = app
        super().__init__(addr, handler)

    def handle_error(self, request, client_address) -> None:  # keep test output clean on RSTs
        return


class _TargetTLSServer(_TargetTCPServer):
    ssl_context: ssl.SSLContext | None = None

    def get_request(self):
        sock, addr = super().get_request()
        if self.ssl_context is not None:
            sock = self.ssl_context.wrap_socket(sock, server_side=True)
        return sock, addr


# ---------------------------------------------------------------------------
# Control API
# ---------------------------------------------------------------------------

class _ControlHandler(BaseHTTPRequestHandler):
    server_version = "MockTargetControl/1.0"

    def log_message(self, fmt, *args):  # silence default stderr access logs
        return

    def _send(self, code: int, obj) -> None:
        body = json.dumps(obj, ensure_ascii=True).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def _app(self) -> "MockTarget":
        return self.server.app  # type: ignore[attr-defined]

    def do_GET(self):  # noqa: N802
        parsed = urlsplit(self.path)
        app = self._app()
        if parsed.path == "/health":
            self._send(200, {"ok": True})
        elif parsed.path in ("/stats", "/state"):
            self._send(200, app.state.snapshot())
        elif parsed.path == "/emits":
            self._send(200, {"emits": app.state.snapshot()["emits"]})
        else:
            self._send(404, {"error": "not_found"})

    def do_POST(self):  # noqa: N802
        parsed = urlsplit(self.path)
        q = parse_qs(parsed.query)
        app = self._app()
        length = int(self.headers.get("Content-Length", "0") or 0)
        raw = self.rfile.read(length) if length else b""
        try:
            payload = json.loads(raw.decode("utf-8")) if raw else {}
        except Exception:
            payload = {}  # malformed/empty control JSON: treat as no fields instead of crashing the server thread
        if parsed.path == "/reset":
            app.state.reset()
            self._send(200, {"ok": True})
        elif parsed.path == "/release":
            name = (q.get("gate") or [payload.get("gate", "hang")])[0]
            app.state.release(str(name))
            self._send(200, {"ok": True, "gate": name})
        elif parsed.path == "/gate/reset":
            name = (q.get("name") or [payload.get("name", "hang")])[0]
            app.state.reset_gate(str(name))
            self._send(200, {"ok": True, "gate": name})
        elif parsed.path in ("/config", "/release-all"):
            for name in payload.get("release", []) or []:
                app.state.release(str(name))
            self._send(200, {"ok": True})
        elif parsed.path == "/stop":
            app.state.stop_event.set()
            self._send(200, {"ok": True, "stopping": True})
        else:
            self._send(404, {"error": "not_found"})


class _ControlServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True

    def __init__(self, addr, handler, app: "MockTarget") -> None:
        self.app = app
        super().__init__(addr, handler)


# ---------------------------------------------------------------------------
# Public facade
# ---------------------------------------------------------------------------

class MockTarget:
    """Start/stop the programmable target.  Use as a context manager or call start()/stop()."""

    def __init__(
        self, host: str = "127.0.0.1", port: int = 0, *, control: bool = True, control_port: int = 0,
        tls: bool = False, tls_port: int = 0, tls_certfile: str | None = None, tls_keyfile: str | None = None,
        tls_host: str | None = None, tls_self_signed: bool = False, name: str = "mock-target",
    ) -> None:
        self.host = host
        self.requested_port = int(port)
        self.control = control
        self.requested_control_port = int(control_port)
        self.tls = bool(tls or tls_certfile or tls_self_signed)
        self.requested_tls_port = int(tls_port)
        self.tls_host = tls_host or host
        self.tls_certfile = tls_certfile
        self.tls_keyfile = tls_keyfile
        self.tls_self_signed = tls_self_signed
        self.name = name
        self.state = TargetState()
        self.stop_event = threading.Event()
        self.port: int | None = None
        self.tls_port: int | None = None
        self.control_port: int | None = None
        self._servers: list = []
        self._threads: list[threading.Thread] = []
        self._temp_dir: str | None = None

    # -- lifecycle -----------------------------------------------------------
    def start(self) -> "MockTarget":
        self.stop_event.clear()
        self.state.stop_event.clear()
        http_server = _TargetTCPServer((self.host, self.requested_port), _TargetHandler, self)
        self.port = int(http_server.server_address[1])
        self._servers.append(http_server)
        if self.tls:
            cert, key = self._resolve_tls_material()
            ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            ctx.minimum_version = ssl.TLSVersion.TLSv1_2
            ctx.load_cert_chain(certfile=cert, keyfile=key)
            tls_server = _TargetTLSServer((self.tls_host, self.requested_tls_port), _TargetHandler, self)
            tls_server.ssl_context = ctx
            self.tls_port = int(tls_server.server_address[1])
            self.tls_certfile, self.tls_keyfile = cert, key
            self._servers.append(tls_server)
        if self.control:
            control_server = _ControlServer(("127.0.0.1", self.requested_control_port), _ControlHandler, self)
            self.control_port = int(control_server.server_address[1])
            self._servers.append(control_server)
        for server in self._servers:
            thread = threading.Thread(target=server.serve_forever, kwargs={"poll_interval": 0.05},
                                      name=f"{self.name}-{getattr(server, 'server_address', ('', 0))[1]}", daemon=True)
            thread.start()
            self._threads.append(thread)
        return self

    def _resolve_tls_material(self) -> tuple[str, str]:
        if self.tls_certfile and self.tls_keyfile:
            return self.tls_certfile, self.tls_keyfile
        from pki import generate_self_signed

        material = generate_self_signed(cn="mock-target", san_dns=("localhost",),
                                        san_ips=("127.0.0.1", "::1"))
        self._temp_dir = tempfile.mkdtemp(prefix="httpx-target-tls-")
        cert = os.path.join(self._temp_dir, "target.crt")
        key = os.path.join(self._temp_dir, "target.key")
        with open(cert, "wb") as fh:
            fh.write(material["cert_pem"])
        with open(key, "wb") as fh:
            fh.write(material["key_pem"])
        return cert, key

    def stop(self) -> None:
        self.stop_event.set()
        self.state.stop_event.set()
        self.state.release_all()
        for server in self._servers:
            try:
                server.shutdown()
                server.server_close()
            except Exception:
                # Best-effort shutdown: a listener may already be closed after an RST/TLS error;
                # continue stopping the remaining listeners and threads so stop() always finishes.
                pass
        for thread in self._threads:
            thread.join(timeout=2.0)
        self._servers.clear()
        self._threads.clear()

    def __enter__(self) -> "MockTarget":
        return self.start()

    def __exit__(self, exc_type, exc, tb) -> None:
        self.stop()

    # -- convenience ---------------------------------------------------------
    def url(self, path: str = "/") -> str:
        return f"http://{self.host}:{self.port}{path}"

    def tls_url(self, path: str = "/") -> str:
        if self.tls_port is None:
            raise RuntimeError("TLS listener is not enabled on this MockTarget")
        return f"https://{self.tls_host}:{self.tls_port}{path}"

    def control_url(self, path: str = "/stats") -> str:
        if self.control_port is None:
            raise RuntimeError("control listener is not enabled on this MockTarget")
        return f"http://127.0.0.1:{self.control_port}{path}"

    def stats(self) -> dict:
        return self.state.snapshot()

    def reset(self) -> None:
        self.state.reset()

    def release(self, gate: str = "hang") -> None:
        self.state.release(gate)

    def emits(self) -> list[dict]:
        return list(self.state.snapshot()["emits"])

    def requests(self) -> list[dict]:
        return list(self.state.snapshot()["requests"])

    def hits(self) -> dict[str, int]:
        return dict(self.state.snapshot()["hits"])


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Run the shared mock target as a standalone process")
    parser.add_argument("--host", default="127.0.0.1")
    parser.add_argument("--port", type=int, default=18080)
    parser.add_argument("--control-port", type=int, default=0, help="0 disables the control listener")
    parser.add_argument("--tls-port", type=int, default=0, help="0 disables the TLS listener")
    parser.add_argument("--tls-certfile", default=None)
    parser.add_argument("--tls-keyfile", default=None)
    parser.add_argument("--tls-self-signed", action="store_true")
    args = parser.parse_args(argv)
    target = MockTarget(
        host=args.host, port=args.port, control=args.control_port != 0, control_port=args.control_port,
        tls=bool(args.tls_port or args.tls_self_signed or args.tls_certfile), tls_port=args.tls_port,
        tls_certfile=args.tls_certfile, tls_keyfile=args.tls_keyfile, tls_self_signed=args.tls_self_signed,
        name="mock-target",
    ).start()
    print(json.dumps({"event": "listening", "host": target.host, "port": target.port,
                      "tlsPort": target.tls_port, "controlPort": target.control_port}), flush=True)
    try:
        while True:
            time.sleep(0.5)
    except KeyboardInterrupt:
        pass
    finally:
        target.stop()
    return 0


if __name__ == "__main__":
    sys.exit(main())
