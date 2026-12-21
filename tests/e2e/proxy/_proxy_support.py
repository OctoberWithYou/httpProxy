"""qa-proxy shared helpers (data plane / tunnel / lifecycle / metrics).

Owner: qa-proxy.  This module is test-support code only and never modifies
production code or the shared TSE fixtures.  It builds on top of
``tests/common`` (harness, http_raw, probes, metrics_oracle, pki, secret_scan)
and ``tests/fixtures`` (mock_target, tcp_relay) without changing them.

Every E2E case here gets its own dataDir, dynamically leased ports, its own
MockTarget / scripted origin and its own server/client processes; all handles
are registered with ``HarnessCase`` and force-stopped in tearDown.
"""
from __future__ import annotations

import ctypes
import hashlib
import json
import os
import random
import re
import secrets
import socket
import ssl
import struct
import subprocess
import sys
import threading
import time
import zlib
from datetime import datetime, timezone
from pathlib import Path
from urllib.parse import quote, urlencode

_HERE = Path(__file__).resolve().parent
_TESTS_DIR = _HERE.parents[1]
for _p in (str(_TESTS_DIR / "common"), str(_TESTS_DIR / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import harness  # noqa: E402
import http_raw  # noqa: E402
import metrics_oracle  # noqa: E402
import pki  # noqa: E402
import probes  # noqa: E402
import secret_scan  # noqa: E402
from config import DEFAULT_ADMIN_PASSWORD, DEFAULT_ADMIN_USER, load_config  # noqa: E402
from http_raw import AdminApi, HttpConnectionError, HttpError, HttpResponse  # noqa: E402
import mock_target as mock_target_module  # noqa: E402
from mock_target import MockTarget  # noqa: E402
from tcp_relay import TcpRelay  # noqa: E402

__all__ = [
    "ProxyCase", "Client", "LiveHttpResponse", "StreamTruncated", "RawScriptServer",
    "PortBlocker", "sha256_hex", "rand_bytes", "compressible_bytes", "same_headers",
    "working_set_bytes", "pe_subsystem", "make_big_responder", "make_rich_sse_handler",
    "harness", "http_raw", "probes", "metrics_oracle", "pki", "secret_scan", "MockTarget",
    "TcpRelay", "AdminApi", "HttpResponse", "HttpError", "HttpConnectionError",
    "DEFAULT_ADMIN_PASSWORD", "DEFAULT_ADMIN_USER", "mock_target_module",
    "secrets", "listening_pids_from_netstat", "parse_log_timestamp_ms",
]


# ---------------------------------------------------------------------------
# Small pure helpers
# ---------------------------------------------------------------------------

def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def rand_bytes(n: int, seed: int) -> bytes:
    """Deterministic bytes for repeatable size/hash assertions."""
    return random.Random(int(seed)).randbytes(int(n))


_COMPRESS_UNIT = b"httpx-compressible-payload-0123456789-abcdefghijklmnopqrstuvwxyz\n"


def compressible_bytes(n: int, unit: bytes = _COMPRESS_UNIT) -> bytes:
    return (unit * (n // len(unit) + 1))[:n]


def same_headers(headers: list, name: str) -> list[str]:
    """Return all values for ``name`` (case-insensitive) preserving order."""
    lname = name.lower()
    return [str(v) for k, v in headers if str(k).lower() == lname]


def header_names(headers: list) -> list[str]:
    return [str(k).lower() for k, _ in headers]


def pe_subsystem(path: str | os.PathLike) -> int | None:
    """Return the PE OptionalHeader.Subsystem (3 = console/CUI, 2 = GUI)."""
    try:
        data = Path(path).read_bytes()
        if data[:2] != b"MZ":
            return None
        pe_off = struct.unpack_from("<I", data, 0x3C)[0]
        if data[pe_off:pe_off + 4] != b"PE\x00\x00":
            return None
        opt_off = pe_off + 24
        return struct.unpack_from("<H", data, opt_off + 68)[0]
    except (OSError, struct.error):
        return None


def working_set_bytes(pid: int) -> int | None:
    """OS working-set size of a process (Windows ctypes; None when unavailable)."""
    if os.name != "nt":
        return None
    try:
        import ctypes.wintypes as wt

        class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
            _fields_ = [
                ("cb", wt.DWORD), ("PageFaultCount", wt.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t),
            ]

        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        kernel32.OpenProcess.restype = wt.HANDLE
        kernel32.OpenProcess.argtypes = [wt.DWORD, wt.BOOL, wt.DWORD]
        handle = kernel32.OpenProcess(0x0400 | 0x0010, False, int(pid))
        if not handle:
            return None
        try:
            counters = PROCESS_MEMORY_COUNTERS()
            counters.cb = ctypes.sizeof(counters)
            psapi.GetProcessMemoryInfo.argtypes = [wt.HANDLE, ctypes.POINTER(PROCESS_MEMORY_COUNTERS), wt.DWORD]
            if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
                return None
            return int(counters.WorkingSetSize)
        finally:
            kernel32.CloseHandle(handle)
    except Exception:
        return None


def listening_pids_from_netstat() -> dict[int, list[str]]:
    """Parse ``netstat -ano`` LISTENING rows into ``{pid: [addr, ...]}`` (IPv4+IPv6)."""
    out: dict[int, list[str]] = {}
    try:
        proc = subprocess.run(["netstat", "-ano"], capture_output=True, text=True, timeout=15)
    except Exception:
        return out
    for line in (proc.stdout or "").splitlines():
        parts = line.split()
        if len(parts) < 5:
            continue
        if parts[0].upper() not in ("TCP", "TCPV6"):
            continue
        if parts[3].upper() != "LISTENING":
            continue
        try:
            pid = int(parts[4])
        except ValueError:
            continue
        out.setdefault(pid, []).append(parts[1])
    return out


_TIMESTAMP_RE = re.compile(r"(\d{4}-\d{2}-\d{2})[T ](\d{2}:\d{2}:\d{2})(?:\.(\d{1,9}))?\s*Z?")


def parse_log_timestamp_ms(line: str) -> float | None:
    """Parse the first UTC-style timestamp in a log line into epoch milliseconds."""
    m = _TIMESTAMP_RE.search(line)
    if not m:
        return None
    date_part, time_part, frac = m.group(1), m.group(2), m.group(3) or ""
    try:
        dt = datetime.strptime(f"{date_part} {time_part}", "%Y-%m-%d %H:%M:%S").replace(tzinfo=timezone.utc)
    except ValueError:
        return None
    millis = int((frac + "000")[:3]) if frac else 0
    return dt.timestamp() * 1000.0 + millis


# ---------------------------------------------------------------------------
# Port occupancy helper
# ---------------------------------------------------------------------------

class PortBlocker:
    """Exclusively bind a TCP port (0.0.0.0) to model an external process."""

    def __init__(self, port: int, host: str = "0.0.0.0") -> None:
        self.port = int(port)
        self.host = host
        self.sock: socket.socket | None = None
        self._sockets: list[socket.socket] = []

    def __enter__(self) -> "PortBlocker":
        exclusive = getattr(socket, "SO_EXCLUSIVEADDRUSE", None)
        # The product's instance listeners are single [::]:port dual-stack sockets (IPV6_V6ONLY=false,
        # PM/SE-approved scheme B in httpx-server instances::bind_dual_stack_port).  On Windows a
        # v4-only blocker (and even a v6only=1 blocker) can be bypassed by a later v6only=0 bind; only a
        # dual-stack [::] socket with SO_EXCLUSIVEADDRUSE genuinely owns the port for both families.
        # Fall back to an IPv4 exclusive listener when IPv6 is unavailable.
        dual: socket.socket | None = None
        try:
            candidate = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
            candidate.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
            if exclusive is not None:
                candidate.setsockopt(socket.SOL_SOCKET, exclusive, 1)
            candidate.bind(("::", self.port))
            candidate.listen(1024)
            dual = candidate
        except OSError:
            try:
                candidate.close()
            except Exception:
                pass
        if dual is not None:
            self._sockets = [dual]
            self.sock = dual
            return self
        v4 = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            if exclusive is not None:
                v4.setsockopt(socket.SOL_SOCKET, exclusive, 1)
            v4.bind((self.host, self.port))
            v4.listen(1)
        except OSError:
            v4.close()
            raise
        self._sockets = [v4]
        self.sock = v4
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        for sock in self._sockets:
            try:
                sock.close()
            except OSError:
                pass
        self._sockets.clear()
        self.sock = None


# ---------------------------------------------------------------------------
# Incremental HTTP/1.1 response reader (TLS to the proxyPort)
# ---------------------------------------------------------------------------

class StreamTruncated(Exception):
    """The response ended without a valid terminator (premature EOF/RST)."""


class LiveHttpResponse:
    """TLS connection to an instance proxyPort with incremental response parsing.

    Used for SSE timing, slow consumers and truncation semantics where
    ``http_raw.request`` (read-to-end) is not sufficient.  Supports chunked,
    Content-Length, close-delimited and bodyless responses.  Normal end:
    ``pump``/``read_to_end`` return ``b""``.  Premature EOF/RST raises
    :class:`StreamTruncated`; timeout raises ``TimeoutError``.
    """

    def __init__(self, port: int, method: str = "GET", path: str = "/", headers=None, body: bytes | None = None,
                 *, host: str = "127.0.0.1", connect_host: str | None = None, timeout: float = 10.0,
                 source_address: tuple[str, int] | None = None, verify: bool = False, rcvbuf: int = 0) -> None:
        self.port = int(port)
        self.method = method.upper()
        self.path = path
        self.host = host
        self.timeout = float(timeout)
        raw = socket.create_connection((connect_host or host, self.port), timeout=self.timeout, source_address=source_address)
        if rcvbuf:
            try:
                raw.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, int(rcvbuf))
            except OSError:
                pass
        ctx = http_raw.make_ssl_context(verify=verify)
        try:
            self.sock: ssl.SSLSocket = ctx.wrap_socket(raw, server_hostname=host)
        except Exception:
            raw.close()
            raise
        self.sock.settimeout(self.timeout)
        host_part = f"[{host}]" if ":" in host and not host.startswith("[") else host
        default_host = host_part if self.port == 443 else f"{host_part}:{self.port}"
        self.sent_at_ns = time.monotonic_ns()
        self.sock.sendall(http_raw.build_request_bytes(method, path, headers or [], body, default_host=default_host))
        self.buf = bytearray()
        self.eof = False
        self.error: BaseException | None = None
        self.status: int | None = None
        self.reason = ""
        self.headers: list[tuple[str, str]] = []
        self.headers_at_ns: int | None = None
        self.body = bytearray()
        self.closed = False
        self._head_parsed = False
        self._chunked = False
        self._cl_remaining: int | None = None
        self._no_body = False
        self._done = False
        self._chunk_state = "size"
        self._chunk_remaining = 0
        self.ended_at_ns: int | None = None

    # -- socket ------------------------------------------------------------
    def _fill(self, timeout: float) -> bool:
        if timeout is None or timeout <= 0:
            raise TimeoutError("timed out waiting for response data")
        self.sock.settimeout(max(0.001, float(timeout)))
        try:
            data = self.sock.recv(65536)
        except (socket.timeout, TimeoutError):
            raise TimeoutError("timed out waiting for response data")
        except (ConnectionResetError, ssl.SSLError, OSError) as exc:
            self.error = exc
            self.eof = True
            return False
        if not data:
            self.eof = True
            return False
        self.buf.extend(data)
        return True

    # -- head --------------------------------------------------------------
    def read_head(self, timeout: float | None = None) -> "LiveHttpResponse":
        if self._head_parsed:
            return self
        deadline = time.monotonic() + (self.timeout if timeout is None else float(timeout))
        while b"\r\n\r\n" not in self.buf:
            rem = deadline - time.monotonic()
            if rem <= 0:
                raise TimeoutError("timed out waiting for response headers")
            try:
                ok = self._fill(rem)
            except TimeoutError:
                raise TimeoutError("timed out waiting for response headers")
            if not ok:
                raise StreamTruncated(
                    f"connection closed before response headers (error={self.error!r}, received={bytes(self.buf)[:160]!r})"
                )
        head, _, rest = bytes(self.buf).partition(b"\r\n\r\n")
        self.buf = bytearray(rest)
        lines = head.split(b"\r\n")
        m = re.match(rb"^HTTP/(\d\.\d)\s+(\d{3})(?:\s+(.*))?$", lines[0])
        if not m:
            raise ValueError(f"malformed HTTP status line: {lines[0]!r}")
        self.status = int(m.group(2))
        self.reason = (m.group(3) or b"").decode("latin-1")
        for line in lines[1:]:
            if b":" not in line:
                continue
            k, v = line.split(b":", 1)
            self.headers.append((k.decode("latin-1").strip(), v.decode("latin-1").strip()))
        self.headers_at_ns = time.monotonic_ns()
        self._head_parsed = True
        lower = {k.lower(): v for k, v in self.headers}
        te = lower.get("transfer-encoding", "").lower()
        self._chunked = "chunked" in te
        self._no_body = self.method == "HEAD" or self.status in (204, 304) or 100 <= (self.status or 0) < 200
        if not self._no_body and not self._chunked and "content-length" in lower:
            try:
                self._cl_remaining = int(lower["content-length"])
            except ValueError:
                self._cl_remaining = None
        if self._no_body:
            self._done = True
        return self

    def header(self, name: str, default: str | None = None) -> str | None:
        lname = name.lower()
        for k, v in self.headers:
            if k.lower() == lname:
                return v
        return default

    def headers_all(self, name: str) -> list[str]:
        lname = name.lower()
        return [v for k, v in self.headers if k.lower() == lname]

    # -- body --------------------------------------------------------------
    def _pump_buffered(self):
        if self._done:
            return b""
        if self._chunked:
            while True:
                if self._chunk_state == "size":
                    idx = self.buf.find(b"\r\n")
                    if idx < 0:
                        if len(self.buf) > 16384:
                            raise ValueError("chunk size line too long")
                        return None
                    line = bytes(self.buf[:idx])
                    del self.buf[:idx + 2]
                    try:
                        size = int(line.split(b";", 1)[0].strip(), 16)
                    except ValueError as exc:
                        raise ValueError(f"bad chunk size line {line!r}") from exc
                    if size == 0:
                        self._chunk_state = "trailer"
                        continue
                    self._chunk_remaining = size
                    self._chunk_state = "data"
                    continue
                if self._chunk_state == "trailer":
                    if self.buf.startswith(b"\r\n"):
                        del self.buf[:2]
                        self._done = True
                        self.ended_at_ns = time.monotonic_ns()
                        return b""
                    idx = self.buf.find(b"\r\n")
                    if idx < 0:
                        if len(self.buf) > 65536:
                            raise ValueError("chunk trailer too long")
                        return None
                    del self.buf[:idx + 2]
                    continue
                if self._chunk_state == "data":
                    if not self.buf:
                        return None
                    take = min(len(self.buf), self._chunk_remaining)
                    out = bytes(self.buf[:take])
                    del self.buf[:take]
                    self._chunk_remaining -= take
                    if self._chunk_remaining == 0:
                        self._chunk_state = "crlf"
                    return out
                if self._chunk_state == "crlf":
                    if len(self.buf) < 2:
                        return None
                    if bytes(self.buf[:2]) != b"\r\n":
                        raise ValueError(f"missing CRLF after chunk payload: {bytes(self.buf[:2])!r}")
                    del self.buf[:2]
                    self._chunk_state = "size"
                    continue
        if self._cl_remaining is not None:
            if self._cl_remaining == 0:
                self._done = True
                self.ended_at_ns = time.monotonic_ns()
                return b""
            if self.buf:
                take = min(len(self.buf), self._cl_remaining)
                out = bytes(self.buf[:take])
                del self.buf[:take]
                self._cl_remaining -= take
                if self._cl_remaining == 0:
                    self._done = True
                    self.ended_at_ns = time.monotonic_ns()
                return out
            return None
        # close-delimited or no length
        if self.buf:
            out = bytes(self.buf)
            self.buf.clear()
            return out
        if self.eof:
            if self.error is not None:
                raise StreamTruncated(f"connection reset before clean end: {self.error!r}")
            self._done = True
            self.ended_at_ns = time.monotonic_ns()
            return b""
        return None

    def pump(self, timeout: float | None = None) -> bytes:
        """Return next decoded body bytes; ``b''`` means normal end."""
        if not self._head_parsed:
            self.read_head(timeout)
        deadline = time.monotonic() + (self.timeout if timeout is None else float(timeout))
        while True:
            data = self._pump_buffered()
            if data is not None:
                if data:
                    self.body.extend(data)
                return data
            rem = deadline - time.monotonic()
            if rem <= 0:
                raise TimeoutError("timed out waiting for response body data")
            ok = self._fill(rem)
            if not ok:
                data = self._pump_buffered()
                if data:
                    self.body.extend(data)
                    return data
                if self._chunked or self._cl_remaining is not None:
                    raise StreamTruncated(
                        f"response ended prematurely (chunked={self._chunked}, cl_remaining={self._cl_remaining}, error={self.error!r})"
                    )
                continue

    def read_until(self, predicate, timeout: float | None = None) -> int:
        """Read until ``predicate(bytes(self.body))`` is true; returns arrival monotonic_ns."""
        if not self._head_parsed:
            self.read_head(timeout)
        deadline = time.monotonic() + (self.timeout if timeout is None else float(timeout))
        while True:
            if predicate(bytes(self.body)):
                return time.monotonic_ns()
            rem = deadline - time.monotonic()
            if rem <= 0:
                raise TimeoutError(
                    f"timed out waiting for body predicate; got {len(self.body)} bytes: {bytes(self.body)[:200]!r}"
                )
            data = self.pump(rem)
            if data == b"":
                if predicate(bytes(self.body)):
                    return time.monotonic_ns()
                raise StreamTruncated(f"stream ended before predicate; body={bytes(self.body)[:200]!r}")

    def read_to_end(self, timeout: float | None = None) -> bytes:
        if not self._head_parsed:
            self.read_head(timeout)
        deadline = time.monotonic() + (self.timeout if timeout is None else float(timeout))
        while True:
            rem = deadline - time.monotonic()
            if rem <= 0:
                raise TimeoutError(f"timed out reading response body ({len(self.body)} bytes so far)")
            data = self.pump(rem)
            if data == b"":
                return bytes(self.body)

    def close(self) -> None:
        if self.closed:
            return
        self.closed = True
        try:
            self.sock.close()
        except OSError:
            pass

    def __enter__(self) -> "LiveHttpResponse":
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()


# ---------------------------------------------------------------------------
# Scripted raw TCP origin (custom SSE payloads, big compressible responses)
# ---------------------------------------------------------------------------

class RawScriptServer:
    """Tiny threaded TCP origin; ``handler(conn, request_dict)`` writes raw bytes."""

    def __init__(self, handler, *, host: str = "127.0.0.1", name: str = "raw-script") -> None:
        self.handler = handler
        self.host = host
        self.name = name
        self.port: int | None = None
        self.request_count = 0
        self._lock = threading.Lock()
        self._stop = threading.Event()
        self._sock: socket.socket | None = None
        self._accept_thread: threading.Thread | None = None
        self._threads: list[threading.Thread] = []
        self._connections: list[socket.socket] = []

    def start(self) -> "RawScriptServer":
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind((self.host, 0))
        sock.listen(64)
        sock.settimeout(0.2)
        self._sock = sock
        self.port = int(sock.getsockname()[1])
        self._accept_thread = threading.Thread(target=self._accept_loop, name=f"{self.name}-{self.port}", daemon=True)
        self._accept_thread.start()
        return self

    def stop(self) -> None:
        self._stop.set()
        try:
            if self._sock is not None:
                self._sock.close()
        except OSError:
            pass
        with self._lock:
            conns = list(self._connections)
            self._connections.clear()
        for conn in conns:
            try:
                conn.close()
            except OSError:
                pass
        for t in list(self._threads):
            t.join(timeout=1.0)

    def _accept_loop(self) -> None:
        while not self._stop.is_set():
            try:
                conn, _addr = self._sock.accept()  # type: ignore[union-attr]
            except socket.timeout:
                continue
            except OSError:
                break
            with self._lock:
                self._connections.append(conn)
            t = threading.Thread(target=self._run, args=(conn,), daemon=True)
            self._threads.append(t)
            t.start()
            if len(self._threads) > 256:
                self._threads = [x for x in self._threads if x.is_alive()]

    def _run(self, conn: socket.socket) -> None:
        try:
            conn.settimeout(15.0)
            data = bytearray()
            while b"\r\n\r\n" not in data:
                chunk = conn.recv(65536)
                if not chunk:
                    break
                data.extend(chunk)
                if len(data) > 131072:
                    break
            head, _, rest = bytes(data).partition(b"\r\n\r\n")
            lines = head.split(b"\r\n")
            headers: dict[str, str] = {}
            for line in lines[1:]:
                if b":" in line:
                    k, v = line.split(b":", 1)
                    headers[k.decode("latin-1").strip().lower()] = v.decode("latin-1").strip()
            body = bytearray(rest)
            if "content-length" in headers:
                try:
                    need = int(headers["content-length"])
                except ValueError:
                    need = 0
                while len(body) < need:
                    chunk = conn.recv(min(65536, need - len(body)))
                    if not chunk:
                        break
                    body.extend(chunk)
                body = body[:need]
            request = {
                "line": lines[0].decode("latin-1"),
                "method": (lines[0].split(b" ")[0].decode("latin-1") if lines else ""),
                "target": (lines[0].split(b" ")[1].decode("latin-1") if lines and lines[0].count(b" ") >= 2 else "/"),
                "headers": headers,
                "body": bytes(body),
            }
            with self._lock:
                self.request_count += 1
            if self._stop.is_set():
                return
            self.handler(conn, request)
        except (OSError, ValueError):
            pass
        finally:
            try:
                conn.close()
            except OSError:
                pass
            with self._lock:
                try:
                    self._connections.remove(conn)
                except ValueError:
                    pass


def make_big_responder(payload: bytes, *, content_type: str = "text/plain", path_prefix: str = "/big"):
    """Return a RawScriptServer handler answering GET/HEAD with ``payload``."""
    head = (
        f"HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {len(payload)}\r\n"
        "Connection: close\r\n\r\n"
    ).encode("latin-1")

    def handler(conn: socket.socket, req: dict) -> None:
        target = req.get("target", "/")
        if target.startswith(path_prefix):
            conn.sendall(head)
            if req.get("method") != "HEAD":
                conn.sendall(payload)
            return
        body = b"not-found"
        conn.sendall(
            b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain\r\nContent-Length: 9\r\nConnection: close\r\n\r\n" + body
        )

    return handler


def make_rich_sse_handler(gap_seconds: float = 0.06):
    """Rich SSE stream: event/id/retry/comment/multi-line data, UTF-8 split across chunks."""
    chunks = [
        b": keep-alive comment\n\nevent: greet\nid: 7\nretry: 1500\ndata: hello " + "世".encode("utf-8")[:1],
        "世".encode("utf-8")[1:] + b"\ndata: second line\n\n",
        b": trailing comment\n\ndata: final\n\n",
    ]
    expected = b"".join(chunks)

    def handler(conn: socket.socket, req: dict) -> None:
        head = (
            "HTTP/1.1 200 OK\r\n"
            "Content-Type: text/event-stream; charset=utf-8\r\n"
            "Cache-Control: no-cache\r\n"
            "Transfer-Encoding: chunked\r\n"
            "Connection: close\r\n\r\n"
        ).encode("latin-1")
        conn.sendall(head)
        for i, chunk in enumerate(chunks):
            conn.sendall(f"{len(chunk):x}\r\n".encode("ascii") + chunk + b"\r\n")
            if i < len(chunks) - 1:
                time.sleep(gap_seconds)
        conn.sendall(b"0\r\n\r\n")

    handler.expected_bytes = expected  # type: ignore[attr-defined]
    return handler, expected


# ---------------------------------------------------------------------------
# Client bundle
# ---------------------------------------------------------------------------

class Client:
    """A started ``httpx-client`` process (optionally behind a TcpRelay)."""

    def __init__(self, proc: harness.ProcessHandle, relay: TcpRelay | None, client_id: str, token: str) -> None:
        self.proc = proc
        self.relay = relay
        self.client_id = client_id
        self.token = token

    @property
    def pid(self) -> int:
        return self.proc.pid

    def is_running(self) -> bool:
        return self.proc.is_running()

    def wait(self, timeout: float | None = None) -> int | None:
        return self.proc.wait(timeout=timeout)

    def kill(self) -> int | None:
        return self.proc.kill_tree()

    def logs(self, max_bytes: int = 200000) -> str:
        return self.proc.stdout_text(max_bytes) + "\n" + self.proc.stderr_text(max_bytes)

    def relay_stats(self) -> dict | None:
        return self.relay.stats() if self.relay is not None else None


# ---------------------------------------------------------------------------
# Base test case
# ---------------------------------------------------------------------------

class ProxyCase(harness.HarnessCase):
    """HarnessCase with qa-proxy conveniences; requires both release binaries."""

    NEEDS_CLIENT = True

    def setUp(self) -> None:
        cfg = load_config(self.RUN_ID)
        harness.skip_if_missing_server(cfg)
        if self.NEEDS_CLIENT:
            harness.skip_if_missing_client(cfg)
        super().setUp()
        self._name_seq = 0

    # -- artifacts ---------------------------------------------------------
    def dump(self, name: str, data) -> Path:
        path = self.artifact_path(name)
        if isinstance(data, (dict, list)):
            path.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")
        elif isinstance(data, bytes):
            path.write_bytes(data)
        else:
            path.write_text(str(data), encoding="utf-8")
        return path

    def add_cleanup_obj(self, obj) -> None:
        self._fixture_cleanups.append(obj)

    def next_name(self, prefix: str = "inst") -> str:
        self._name_seq += 1
        return f"{prefix}-{self._name_seq}-{secrets.token_hex(2)}"

    # -- API / instance helpers -------------------------------------------
    def new_api(self, server: harness.ServerHandle, *, host: str | None = None) -> AdminApi:
        api = server.new_api(host=host)
        api.login_ok()
        return api

    def make_instance(self, api: AdminApi, target=None, *, start: bool = False, target_port: int | None = None,
                      target_host: str = "127.0.0.1", **overrides) -> dict:
        name = overrides.pop("name", None) or self.next_name("inst")
        proxy_port = overrides.pop("proxyPort", None)
        tunnel_port = overrides.pop("tunnelPort", None)
        if proxy_port is None:
            proxy_port = self.ports.lease(dual=True)
        if tunnel_port is None:
            tunnel_port = self.ports.lease(dual=True)
        if target_port is None:
            if target is None:
                raise ValueError("make_instance needs target or target_port")
            target_port = int(target.port)
        body = {
            "name": name,
            "proxyPort": int(proxy_port),
            "tunnelPort": int(tunnel_port),
            "targetHost": target_host,
            "targetPort": int(target_port),
        }
        body.update(overrides)
        resp = api.post("/api/instances", json_body=body)
        self.assertStatus(resp, 201, f"create instance {name}")
        inst = resp.json()
        if start:
            inst = self.start_instance(api, inst["id"])
        return inst

    def start_instance(self, api: AdminApi, iid: str, expected: int = 200) -> dict:
        resp = api.post(f"/api/instances/{iid}/start")
        self.assertStatus(resp, expected, "start instance")
        return resp.json()

    def stop_instance(self, api: AdminApi, iid: str, expected: int = 200) -> dict:
        resp = api.post(f"/api/instances/{iid}/stop")
        self.assertStatus(resp, expected, "stop instance")
        return resp.json()

    def get_instance(self, api: AdminApi, iid: str, expected: int = 200) -> dict:
        resp = api.get(f"/api/instances/{iid}")
        self.assertStatus(resp, expected, "get instance")
        return resp.json()

    def patch_instance(self, api: AdminApi, iid: str, fields: dict, expected: int = 200):
        resp = api.patch(f"/api/instances/{iid}", json_body=fields)
        self.assertStatus(resp, expected, "patch instance")
        return resp.json() if expected == 200 else resp

    def rotate_token(self, api: AdminApi, iid: str) -> dict:
        resp = api.post(f"/api/instances/{iid}/token/rotate")
        self.assertStatus(resp, 200, "rotate token")
        return resp.json()

    def delete_instance(self, api: AdminApi, iid: str, expected: int = 204):
        resp = api.delete(f"/api/instances/{iid}")
        self.assertStatus(resp, expected, "delete instance")
        return resp

    def patch_config(self, api: AdminApi, fields: dict, expected: int = 200):
        resp = api.patch("/api/config", json_body=fields)
        self.assertStatus(resp, expected, "patch config")
        return resp.json() if expected == 200 else resp

    def enable_fast_metrics(self, api: AdminApi, interval: int = 1) -> dict:
        return self.patch_config(api, {"metricsIntervalSeconds": int(interval)})

    def prepare_data_dir(self, name: str, server_json: dict | None = None) -> Path:
        """Create an isolated dataDir and optionally seed server.json before startup."""
        data_dir = self.run_dir / name
        data_dir.mkdir(parents=True, exist_ok=True)
        if server_json is not None:
            (data_dir / "server.json").write_text(json.dumps(server_json, ensure_ascii=False, indent=2), encoding="utf-8")
        return data_dir

    def tls_server_with_bundle(self, bundle: pki.PkiBundle, *, label: str = "tls-server",
                               which: str = "localhost_only") -> tuple[harness.ServerHandle, AdminApi]:
        """Start a server configured (via seeded server.json) with a test-CA leaf cert."""
        if which == "localhost_only":
            cert, key = bundle.server_localhost_only_chain, bundle.server_localhost_only_key
        else:
            cert, key = bundle.server_chain, bundle.server_key
        data_dir = self.prepare_data_dir(f"{label}-data", {"tlsCertFile": cert, "tlsKeyFile": key})
        server = self.start_server(data_dir=data_dir, label=label)
        api = self.new_api(server)
        return server, api

    # -- polling -----------------------------------------------------------
    def wait_for(self, fn, *, timeout: float = 5.0, interval: float = 0.05, what: str = "condition"):
        return harness.wait_until(fn, timeout=timeout, interval=interval, what=what)

    def wait_instance(self, api: AdminApi, iid: str, pred, *, timeout: float = 5.0, what: str = "instance predicate") -> dict:
        last: dict = {}

        def check():
            resp = api.get(f"/api/instances/{iid}")
            if resp.status != 200:
                return False
            inst = resp.json()
            last.clear()
            last.update(inst)
            return bool(pred(inst))

        ok, val = harness.poll_until(check, timeout=timeout, interval=0.05)
        if not ok:
            self.fail(f"timed out after {timeout}s waiting for {what}; last instance={last!r}; value={val!r}")
        return dict(last)

    def wait_connected(self, api: AdminApi, iid: str, expected: int, *, timeout: float = 5.0) -> dict:
        return self.wait_instance(
            api, iid,
            lambda i: int((i.get("status") or {}).get("connectedClients", -1)) == int(expected),
            timeout=timeout, what=f"connectedClients == {expected}",
        )

    def wait_state(self, api: AdminApi, iid: str, state: str, *, timeout: float = 5.0) -> dict:
        return self.wait_instance(
            api, iid, lambda i: (i.get("status") or {}).get("state") == state,
            timeout=timeout, what=f"state == {state}",
        )

    def wait_client_reconnected(self, api: AdminApi, iid: str, *, expected_clients: int = 1,
                                timeout: float = 2.2, drop_timeout: float = 1.2,
                                what: str = "client reconnect after hot PATCH") -> dict:
        """Observe the forced tunnel close and the automatic client reconnect (SE t123 semantics).

        Request-level hot fields (targetTlsInsecure / targetConnectTimeoutMs /
        targetResponseHeaderTimeoutMs / maxRequestBodyBytes) are applied by closing existing tunnels in
        PATCH; each client then reconnects with its existing backoff (first wait ~1s) and receives a new
        SERVER_AUTH_OK.  This helper waits until ``connectedClients`` drops below ``expected_clients``
        and then returns to it.  It returns timing facts; callers assert ``dropped`` and the <=2.2s
        budget (SE t123: target <=2s, test tolerance 2.2s).
        """
        started = time.monotonic()
        dropped = False
        drop_at: float | None = None
        last = expected_clients
        deadline = started + max(float(timeout), 0.1)
        drop_deadline = started + min(float(timeout), float(drop_timeout))
        while time.monotonic() < deadline:
            try:
                inst = api.get(f"/api/instances/{iid}")
                cur = int(((inst.json() if inst.status == 200 else {}).get("status") or {}).get("connectedClients", expected_clients))
            except Exception:
                cur = expected_clients
            last = cur
            now = time.monotonic()
            if not dropped and cur < expected_clients:
                dropped = True
                drop_at = now
            if dropped and cur >= expected_clients:
                return {"dropped": True, "dropSeconds": round((drop_at or now) - started, 3),
                        "reconnectSeconds": round(now - started, 3)}
            if not dropped and now >= drop_deadline:
                return {"dropped": False, "dropSeconds": None, "reconnectSeconds": None, "last": last}
            time.sleep(0.015)
        self.fail(f"timed out after {timeout}s waiting for {what}; expected_clients={expected_clients}, "
                  f"dropped={dropped}, last connectedClients={last}")

    def patch_hot_and_wait_reconnect(self, api: AdminApi, iid: str, fields: dict, *,
                                     expected_clients: int = 1, timeout: float = 2.2,
                                     what: str | None = None) -> dict:
        """PATCH a request-level hot field set and require forced close + auto-reconnect <= timeout.

        Asserts the SE t123 semantics: instance stays running, since/desiredState/tunnelToken unchanged,
        connectedClients observed below expected then back to expected, total PATCH->reconnect time
        within budget.  Returns timing and instance views for evidence dumps.
        """
        what = what or f"request-level hot PATCH {sorted(fields)}"
        before = self.get_instance(api, iid)
        started = time.monotonic()
        patched = self.patch_instance(api, iid, fields)
        observed = self.wait_client_reconnected(api, iid, expected_clients=expected_clients, timeout=timeout, what=what)
        total = time.monotonic() - started
        self.assertTrue(observed.get("dropped"),
                        f"{what}: PATCH returned 200 but existing tunnel(s) were never closed "
                        f"(connectedClients never dropped below {expected_clients}; observed={observed!r})")
        self.assertLessEqual(total, timeout,
                             f"{what}: reconnect took {total:.2f}s (budget {timeout}s)")
        after = self.get_instance(api, iid)
        self.assertEqual(after["status"]["state"], "running", f"{what}: instance must stay running")
        self.assertEqual(after["status"]["since"], before["status"]["since"],
                         f"{what}: request-level hot PATCH must not restart the instance")
        self.assertEqual(after["desiredState"], before["desiredState"])
        self.assertEqual(after["tunnelToken"], before["tunnelToken"],
                         f"{what}: request-level hot PATCH must not rotate the tunnel token")
        self.assertEqual(after["status"]["connectedClients"], expected_clients,
                         f"{what}: all clients must reconnect (expected {expected_clients})")
        return {"before": before, "patched": patched, "after": after, "dropped": True,
                "dropSeconds": observed.get("dropSeconds"), "reconnectSeconds": round(total, 3)}

    def monitor_connected_stays(self, api: AdminApi, iid: str, *, expected: int = 1,
                                duration: float = 1.35, interval: float = 0.025,
                                what: str = "connection must stay up") -> dict:
        """Poll connectedClients for ``duration`` (> client first reconnect backoff 1s) and fail on any drop.

        Used for negative hot-field checks (connection-level compression/heartbeat and in-memory
        fields ipWhitelist/name/maxConcurrentRequests must not trigger close_all_clients).
        """
        started = time.monotonic()
        samples = 0
        minimum = expected
        while time.monotonic() - started < duration:
            cur = int(self.get_instance(api, iid)["status"]["connectedClients"])
            samples += 1
            minimum = min(minimum, cur)
            if cur != expected:
                self.fail(f"{what}: connectedClients changed to {cur} (expected constant {expected}) "
                          f"at {time.monotonic() - started:.2f}s after hot PATCH — forced disconnect detected")
            time.sleep(interval)
        return {"samples": samples, "minConnectedClients": minimum, "durationSeconds": round(duration, 2)}

    # -- clients -----------------------------------------------------------
    def connect_client(self, api: AdminApi, inst: dict, *, client_id: str | None = None, via_relay: bool = False,
                       log_level: str = "info", insecure: bool = True, token: str | None = None,
                       server_host: str = "127.0.0.1", tls_ca: str | None = None, env_token: bool = True,
                       label: str | None = None, expect_count: int | None = 1, timeout: float = 5.0,
                       extra_args: list[str] | None = None) -> Client:
        cid = client_id or f"cli-{secrets.token_hex(2)}"
        use_token = token if token is not None else inst["tunnelToken"]
        port = int(inst["tunnelPort"])
        relay: TcpRelay | None = None
        if via_relay:
            relay = TcpRelay(server_host, port).start()
            self.add_cleanup_obj(relay)
            port = int(relay.port)
        proc = self.start_client(
            server_port=port, server_host=server_host, token=use_token, client_id=cid, log_level=log_level,
            insecure=insecure, tls_ca=tls_ca, env_token=env_token, label=label or f"client-{cid}",
            extra_args=extra_args,
        )
        bundle = Client(proc=proc, relay=relay, client_id=cid, token=use_token)
        if expect_count is not None:
            self.wait_connected(api, inst["id"], int(expect_count), timeout=timeout)
        return bundle

    def run_client_cli(self, args: list, *, timeout: float = 15.0, extra_env: dict | None = None):
        """Run httpx-client to completion; returns ``(returncode, stdout, stderr)`` (text)."""
        env = harness.clean_env(extra_env or {})
        # URL-safe instance tokens may begin with '-' (base64url alphabet).  A separate argv value
        # after --token would then be parsed by clap as an option (harness argv defect found by TSE
        # t112); the equivalent --token=<value> form is always parsed as the token value.  Runtime
        # client processes in this suite use HTTPPROXY_TUNNEL_TOKEN instead.
        normalized: list[str] = []
        i = 0
        while i < len(args):
            if str(args[i]) == "--token" and i + 1 < len(args):
                normalized.append(f"--token={args[i + 1]}")
                i += 2
                continue
            normalized.append(str(args[i]))
            i += 1
        completed = subprocess.run(
            [str(self.cfg.client_bin), *normalized], cwd=str(self.cfg.new_root), env=env,
            capture_output=True, timeout=timeout,
        )
        return (
            completed.returncode,
            completed.stdout.decode("utf-8", "replace"),
            completed.stderr.decode("utf-8", "replace"),
        )

    # -- proxy data-plane helpers -----------------------------------------
    def proxy(self, inst_or_port, method: str = "GET", path: str = "/", *, headers=None, body: bytes | None = None,
              timeout: float = 20.0, source_address: tuple[str, int] | None = None, host: str = "127.0.0.1") -> HttpResponse:
        port = inst_or_port["proxyPort"] if isinstance(inst_or_port, dict) else int(inst_or_port)
        return http_raw.https_request(
            port, method, path, headers=headers, body=body, host=host, timeout=timeout, source_address=source_address,
        )

    def open_stream(self, inst_or_port, method: str = "GET", path: str = "/", *, headers=None, body: bytes | None = None,
                    timeout: float = 15.0, rcvbuf: int = 0, source_address=None, host: str = "127.0.0.1") -> LiveHttpResponse:
        port = inst_or_port["proxyPort"] if isinstance(inst_or_port, dict) else int(inst_or_port)
        return LiveHttpResponse(
            port, method, path, headers=headers, body=body, host=host, timeout=timeout, rcvbuf=rcvbuf,
            source_address=source_address,
        )

    def assert_proxy_error(self, resp: HttpResponse, status: int, code: str) -> dict:
        self.assertStatus(resp, status, f"proxy error {code}")
        self.assertEqual(
            (resp.header("content-type") or "").strip().lower(), "application/json; charset=utf-8",
            f"proxy error {code} Content-Type mismatch; headers={resp.headers!r}",
        )
        body = resp.json()
        self.assertIsInstance(body.get("error"), dict, f"missing error envelope: {body!r}")
        self.assertEqual(body["error"].get("code"), code, f"unexpected error code in {body!r}")
        self.assertIsInstance(body["error"].get("message"), str, f"message must be a string: {body!r}")
        self.assertTrue(body["error"]["message"].strip(), f"message must not be blank: {body!r}")
        return body

    def assert_forbidden_403(self, resp: HttpResponse) -> None:
        self.assertStatus(resp, 403, "ipWhitelist rejection")
        self.assertTrue(
            (resp.header("content-type") or "").strip().lower().startswith("text/plain"),
            f"whitelist 403 must be text/plain, got {resp.header('content-type')!r}",
        )
        self.assertEqual(resp.body, b"Forbidden: IP not allowed", f"whitelist body mismatch: {resp.body!r}")

    # -- target control helpers -------------------------------------------
    def target_stats(self, target) -> dict:
        if hasattr(target, "stats"):
            return target.stats()
        return {}

    def wait_target_requests(self, target, path: str | None = None, count: int = 1, *, timeout: float = 5.0) -> dict:
        def check():
            st = self.target_stats(target)
            if path is None:
                ok = int(st.get("totalRequests", 0)) >= count
            else:
                ok = int((st.get("hits") or {}).get(path, 0)) >= count
            return st if ok else False

        ok, val = harness.poll_until(check, timeout=timeout, interval=0.03)
        if not ok:
            self.fail(f"timed out waiting for target path={path!r} hits>={count}; stats={val!r}")
        return val

    # -- metrics helpers ---------------------------------------------------
    def snapshot(self, api: AdminApi, instance_id: str | None = None) -> dict:
        if instance_id is None:
            return api.snapshot(instance_id)
        # The per-instance snapshot entry is created by the first aggregation period after the
        # instance starts; before that the API correctly answers 404.  Test baselines taken right
        # after start/client-connect therefore wait briefly for the entry to exist.
        ok, value = harness.poll_until(lambda: api.snapshot(instance_id), timeout=8.0, interval=0.1)
        if not ok:
            self.fail(f"per-instance metrics snapshot for {instance_id} did not become available within 8s: {value!r}")
        return value

    def wait_snapshot(self, api: AdminApi, pred, *, instance_id: str | None = None, timeout: float = 15.0,
                      what: str = "snapshot predicate") -> dict:
        last: dict = {}

        def check():
            snap = api.snapshot(instance_id)
            last.clear()
            if isinstance(snap, dict):
                last.update(snap)
            return bool(pred(snap))

        ok, val = harness.poll_until(check, timeout=timeout, interval=0.1)
        if not ok:
            self.fail(f"timed out after {timeout}s waiting for {what}; last snapshot={last!r}")
        return dict(last)

    def wait_totals(self, api: AdminApi, baseline: dict, expected: dict, *, instance_id: str | None = None,
                    timeout: float = 15.0, what: str | None = None) -> dict:
        """Wait until every expected totals delta is reached (exact match on listed keys)."""
        def pred(snap):
            if not snap.get("enabled"):
                return False
            delta = metrics_oracle.numeric_delta(baseline, snap.get("totals") or {})
            return all(delta.get(k, 0) == v for k, v in expected.items())

        return self.wait_snapshot(api, pred, instance_id=instance_id, timeout=timeout,
                                  what=what or f"totals deltas {expected}")

    def assert_totals_delta(self, before: dict, after_snapshot: dict, expected: dict) -> dict:
        actual = metrics_oracle.numeric_delta(before, after_snapshot.get("totals") or {})
        problems = []
        for key in sorted(set(expected) | set(actual)):
            want = expected.get(key, 0) if key in expected else actual.get(key, 0)
            got = actual.get(key, 0)
            if key in expected and got != want:
                problems.append(f"{key}: expected delta {want}, got {got}")
        if problems:
            self.fail("totals delta mismatch:\n  " + "\n  ".join(problems) + f"\nactual deltas={actual!r}")
        return actual

    def row_for(self, rows: list[dict], key: str, value: str) -> dict | None:
        for row in rows or []:
            if row.get(key) == value:
                return row
        return None

    def group_delta(self, before_snapshot: dict, after_snapshot: dict, group: str, key: str) -> int:
        """Delta of a nested snapshot map (methods/statusClasses/errorsByCategory/...)."""
        return (int(((after_snapshot.get(group) or {}).get(key, 0)))
                - int(((before_snapshot.get(group) or {}).get(key, 0))))

    # -- logs --------------------------------------------------------------
    def wait_log(self, api: AdminApi, pred, *, timeout: float = 3.0, params: dict | None = None,
                 what: str = "log entry") -> list[dict]:
        deadline = time.monotonic() + timeout
        last: list[dict] = []
        while True:
            try:
                last = api.logs(**({"limit": 500} | (params or {})))
            except Exception as exc:  # transient while server busy
                last = []
                last_err = exc
            matched = [it for it in last if pred(it)]
            if matched:
                return matched
            if time.monotonic() >= deadline:
                self.fail(f"timed out after {timeout}s waiting for {what}; {len(last)} log items; last={last[:6]!r}")
            time.sleep(0.1)

    def wait_client_log(self, client: Client, pattern: str, *, timeout: float = 3.0, what: str | None = None) -> str:
        rx = re.compile(pattern, re.IGNORECASE)

        def client_text() -> str:
            if hasattr(client, "logs"):
                return client.logs()
            # ProcessHandle.logs_text prefixes a header containing the artifact file path (which
            # includes labels such as "backoff"/"retry"); match only real stdout/stderr content.
            return client.stdout_text(500000) + "\n" + client.stderr_text(500000)

        def check():
            text = client_text()
            return text if rx.search(text) else ""

        ok, val = harness.poll_until(check, timeout=timeout, interval=0.05, ignore_exceptions=(OSError,))
        if not ok:
            self.fail(f"timed out waiting for client log /{pattern}/; logs=\n{client_text()[-8000:]}")
        return str(val)


def proxy_error_leak_check(case: ProxyCase, resp: HttpResponse, forbidden: list[str]) -> None:
    """Shared E20 leak assertions on raw proxy error bytes/headers."""
    raw = resp.raw_head + b"\n" + resp.body
    lowered = raw.lower()
    for word in (b"panicked at", b".rs:", b"traceback", b"sqlite", b"stack backtrace"):
        case.assertNotIn(word, lowered, f"internal detail {word!r} leaked in proxy error response: {raw[:500]!r}")
    text = raw.decode("utf-8", "replace")
    for secret in forbidden:
        if secret:
            case.assertNotIn(secret, text, f"secret leaked in proxy error response: {raw[:500]!r}")
