"""HPX3 v3 raw protocol probes (pre-auth plaintext; post-auth frames via Node zstd helper).

Everything here follows ``docs/protocol.md`` v3:
  * frame header = 10 bytes big-endian ``u8 type | u8 flags | u32 streamId | u32 length``
  * pre-auth frames are plaintext: CLIENT_HELLO 0x20 (<=512 B), SERVER_AUTH_OK 0x21
    (<=1024 B), SERVER_REJECT 0x22 (<=512 B)
  * after SERVER_AUTH_OK both directions are continuous zstd streams; frames
    0x01..0x09 live inside those streams.  ``encode_post_auth_frames`` delegates
    compression to ``tests/fixtures/hpx3_fixture.mjs`` (Node 24 built-in zlib).
"""
from __future__ import annotations

import json
import shutil
import socket
import ssl
import struct
import subprocess
import time

import http_raw
from config import load_config

FRAME_HEADER_SIZE = 10
T_CLIENT_HELLO = 0x20
T_SERVER_AUTH_OK = 0x21
T_SERVER_REJECT = 0x22

T_REQUEST = 0x01
T_RESPONSE = 0x02
T_SSE_HEAD = 0x03
T_SSE_CHUNK = 0x04
T_SSE_END = 0x05
T_HEARTBEAT = 0x06
T_ABORT = 0x07
T_TARGET_RESULT = 0x08
T_WINDOW_UPDATE = 0x09

FRAME_TYPE_NAMES = {
    T_REQUEST: "REQUEST", T_RESPONSE: "RESPONSE", T_SSE_HEAD: "SSE_HEAD", T_SSE_CHUNK: "SSE_CHUNK",
    T_SSE_END: "SSE_END", T_HEARTBEAT: "HEARTBEAT", T_ABORT: "ABORT", T_TARGET_RESULT: "TARGET_RESULT",
    T_WINDOW_UPDATE: "WINDOW_UPDATE", T_CLIENT_HELLO: "CLIENT_HELLO", T_SERVER_AUTH_OK: "SERVER_AUTH_OK",
    T_SERVER_REJECT: "SERVER_REJECT",
}

# Payload limits from protocol.md section 4 (used by negative probe builders).
PREAUTH_LIMITS = {T_CLIENT_HELLO: 512, T_SERVER_AUTH_OK: 1024, T_SERVER_REJECT: 512}
MAX_CHUNK_BYTES = 65536
INITIAL_STREAM_WINDOW = 1048576


class ProbeError(Exception):
    """Protocol probe could not be completed (not necessarily a product defect)."""


# ---------------------------------------------------------------------------
# Encoding helpers
# ---------------------------------------------------------------------------

def bstr(data: bytes | str) -> bytes:
    raw = data.encode("utf-8") if isinstance(data, str) else bytes(data)
    if len(raw) > 0xFFFF:
        raise ValueError("bstr too long")
    return struct.pack(">H", len(raw)) + raw


def frame(ftype: int, payload: bytes = b"", *, flags: int = 0, stream_id: int = 0, length: int | None = None) -> bytes:
    """Build a raw HPX3 frame.  ``length`` may lie about the payload (negative probes)."""
    declared = len(payload) if length is None else int(length)
    return struct.pack(">BBII", ftype & 0xFF, flags & 0xFF, stream_id & 0xFFFFFFFF, declared & 0xFFFFFFFF) + payload


def parse_frame_header(data: bytes) -> tuple[int, int, int, int]:
    if len(data) < FRAME_HEADER_SIZE:
        raise ProbeError(f"short frame header ({len(data)} bytes)")
    return struct.unpack(">BBII", data[:FRAME_HEADER_SIZE])


def client_hello_payload(
    token: str, client_id: str = "", *, magic: bytes = b"HPX3", version: int = 3, auth_method: int = 1,
) -> bytes:
    return magic + struct.pack(">HB", int(version), int(auth_method)) + bstr(token) + bstr(client_id)


def client_hello_frame(token: str, client_id: str = "", *, flags: int = 0, stream_id: int = 0, **kw) -> bytes:
    return frame(T_CLIENT_HELLO, client_hello_payload(token, client_id, **kw), flags=flags, stream_id=stream_id)


class _Cursor:
    def __init__(self, data: bytes) -> None:
        self.data = data
        self.pos = 0

    def take(self, n: int) -> bytes:
        if self.pos + n > len(self.data):
            raise ProbeError(f"truncated payload: need {n} bytes at offset {self.pos}, have {len(self.data)}")
        out = self.data[self.pos:self.pos + n]
        self.pos += n
        return out

    def u8(self) -> int:
        return self.take(1)[0]

    def u16(self) -> int:
        return struct.unpack(">H", self.take(2))[0]

    def u32(self) -> int:
        return struct.unpack(">I", self.take(4))[0]

    def u64(self) -> int:
        return struct.unpack(">Q", self.take(8))[0]

    def bstr(self) -> bytes:
        return self.take(self.u16())

    @property
    def remaining(self) -> int:
        return len(self.data) - self.pos


def parse_auth_ok(payload: bytes) -> dict:
    """Decode SERVER_AUTH_OK payload per protocol.md section 5.2."""
    cur = _Cursor(payload)
    magic = cur.take(4)
    version = cur.u16()
    if magic != b"HPX3" or version != 3:
        raise ProbeError(f"not an HPX3 v3 SERVER_AUTH_OK (magic={magic!r}, version={version})")
    conn_id = cur.u64()
    scheme_byte = cur.u8()
    target_host = cur.bstr().decode("utf-8", "replace")
    target_port = cur.u16()
    compression_level = cur.u8()
    heartbeat = cur.u32()
    max_request_body = cur.u32()
    connect_timeout = cur.u32()
    header_timeout = cur.u32()
    insecure = bool(cur.u8())
    window = cur.u32()
    max_chunk = cur.u32()
    return {
        "connId": conn_id,
        "targetScheme": "https" if scheme_byte == 1 else "http",
        "targetHost": target_host,
        "targetPort": target_port,
        "compressionLevel": compression_level,
        "heartbeatIntervalSeconds": heartbeat,
        "maxRequestBodyBytes": max_request_body,
        "targetConnectTimeoutMs": connect_timeout,
        "targetResponseHeaderTimeoutMs": header_timeout,
        "targetTlsInsecure": insecure,
        "initialStreamWindowBytes": window,
        "maxChunkBytes": max_chunk,
        "trailingBytes": cur.remaining,
    }


# ---------------------------------------------------------------------------
# Socket-level probe helpers
# ---------------------------------------------------------------------------

def _recv_exact(sock: socket.socket, n: int) -> bytes:
    buf = bytearray()
    while len(buf) < n:
        chunk = sock.recv(n - len(buf))
        if not chunk:
            raise ProbeError(f"connection closed after {len(buf)}/{n} bytes")
        buf += chunk
    return bytes(buf)


def read_frame(sock: socket.socket, *, timeout: float = 5.0, max_payload: int = 1 << 20) -> dict:
    """Read one raw frame (pre-auth plaintext or already-decompressed bytes)."""
    sock.settimeout(timeout)
    header = _recv_exact(sock, FRAME_HEADER_SIZE)
    ftype, flags, stream_id, length = parse_frame_header(header)
    if length > max_payload:
        raise ProbeError(f"refusing to read declared length {length} (> {max_payload})")
    payload = _recv_exact(sock, length) if length else b""
    return {"type": ftype, "typeName": FRAME_TYPE_NAMES.get(ftype, f"0x{ftype:02x}"), "flags": flags,
            "streamId": stream_id, "length": length, "payload": payload}


def open_tunnel_socket(port: int, *, host: str = "127.0.0.1", verify: bool = False, cafile: str | None = None,
                       server_hostname: str | None = None, timeout: float = 5.0) -> ssl.SSLSocket:
    return http_raw.open_tls_socket(
        host, port, verify=verify, cafile=cafile, server_hostname=server_hostname, timeout=timeout,
    )


def probe_tunnel_auth(port: int, token: str, client_id: str = "probe", *, host: str = "127.0.0.1",
                      verify: bool = False, cafile: str | None = None, server_hostname: str | None = None,
                      timeout: float = 5.0) -> dict:
    """Complete the pre-auth handshake and decode SERVER_AUTH_OK / SERVER_REJECT.

    Returns ``{"kind": "SERVER_AUTH_OK", "ok": True, "auth": {...}, ...}`` or
    ``{"kind": "SERVER_REJECT", "ok": False, "raw": "<hex>"}``.  The socket is
    closed afterwards (probe does not enter the zstd phase).
    """
    started = time.monotonic()
    sock = open_tunnel_socket(port, host=host, verify=verify, cafile=cafile,
                              server_hostname=server_hostname, timeout=timeout)
    try:
        sock.sendall(client_hello_frame(token, client_id))
        result = read_frame(sock, timeout=timeout)
    finally:
        try:
            sock.close()
        except OSError:
            pass
    result["elapsedMs"] = (time.monotonic() - started) * 1000.0
    if result["type"] == T_SERVER_AUTH_OK:
        result["kind"] = "SERVER_AUTH_OK"
        result["ok"] = True
        result["auth"] = parse_auth_ok(result["payload"])
    elif result["type"] == T_SERVER_REJECT:
        result["kind"] = "SERVER_REJECT"
        result["ok"] = False
        result["raw"] = result["payload"].hex()
    else:
        result["kind"] = "UNEXPECTED"
        result["ok"] = False
    return result


def raw_tls_send_collect(port: int, payload: bytes, *, host: str = "127.0.0.1", timeout: float = 2.0,
                         verify: bool = False, cafile: str | None = None, server_hostname: str | None = None,
                         max_bytes: int = 65536) -> dict:
    """TLS-connect, send arbitrary bytes, collect the reply until close/timeout."""
    info: dict = {"sent": len(payload), "replyHex": "", "replyLen": 0, "closed": False, "error": None}
    try:
        sock = open_tunnel_socket(port, host=host, verify=verify, cafile=cafile,
                                  server_hostname=server_hostname, timeout=timeout)
    except Exception as exc:
        info["error"] = f"connect: {exc}"
        return info
    try:
        sock.sendall(payload)
        sock.settimeout(timeout)
        buf = bytearray()
        while len(buf) < max_bytes:
            try:
                chunk = sock.recv(4096)
            except (socket.timeout, TimeoutError):
                break
            except (ConnectionResetError, ssl.SSLError, OSError):
                info["closed"] = True
                break
            if not chunk:
                info["closed"] = True
                break
            buf += chunk
        info["replyHex"] = bytes(buf).hex()
        info["replyLen"] = len(buf)
    except (ConnectionResetError, ssl.SSLError, OSError) as exc:
        info["closed"] = True
        info["error"] = f"send/recv: {exc}"
    finally:
        try:
            sock.close()
        except OSError:
            pass
    return info


# ---------------------------------------------------------------------------
# Negative-pre-auth payload library (protocol.md sections 4.1, 5, 11)
# ---------------------------------------------------------------------------

def invalid_magic_hello(token: str = "x" * 43) -> bytes:
    return client_hello_frame(token, magic=b"HPX2")


def wrong_version_hello(token: str = "x" * 43, version: int = 2) -> bytes:
    return client_hello_frame(token, version=version)


def wrong_auth_method_hello(token: str = "x" * 43) -> bytes:
    return client_hello_frame(token, auth_method=2)


def reserved_flags_hello(token: str = "x" * 43) -> bytes:
    return client_hello_frame(token, flags=0x01)


def nonzero_stream_hello(token: str = "x" * 43) -> bytes:
    return client_hello_frame(token, stream_id=1)


def oversized_preauth_header(ftype: int = T_CLIENT_HELLO, length: int = 0xFFFFFFFF) -> bytes:
    """10-byte frame header claiming a huge payload (server must reject before allocating)."""
    return struct.pack(">BBII", ftype, 0, 0, length)


def business_frame_as_first() -> bytes:
    return frame(T_REQUEST, b"", stream_id=1)


def truncated_hello() -> bytes:
    full = client_hello_frame("y" * 43, "probe")
    return full[:18]


def legacy_hpx2_handshake() -> bytes:
    """Old Java v2 plaintext handshake prefix (HPX2 + version/compression bytes)."""
    return b"HPX2" + bytes([1, 1, 0, 0])


def ssrf_absolute_form_request(target_url: str = "https://evil.example:444/abs/path?q=1",
                               host_header: str = "evil.example") -> bytes:
    """Raw TLS HTTP/1.1 request in absolute-form for open-proxy tests (R-67)."""
    return http_raw.build_request_bytes(
        "GET", target_url, [("Host", host_header), ("X-Probe", "absolute-form")], None,
        default_host=None, close=True,
    )


# ---------------------------------------------------------------------------
# Post-auth zstd frame fixtures (Node 24 built-in zlib)
# ---------------------------------------------------------------------------

def encode_post_auth_frames(frames: list[dict] | None = None, *, raw_hex: str | None = None,
                            node_bin: str | None = None) -> bytes:
    """Compress arbitrary post-auth frame bytes into one zstd stream via the Node helper.

    ``frames`` items: ``{"type": int, "flags": int, "streamId": int, "payloadHex": str,
    "lengthOverride": int?}``.  Alternatively pass ``raw_hex`` of already-encoded
    plaintext frames.  Requires Node >= 22.15 (zlib.zstdCompressSync); raises
    :class:`ProbeError` when Node is unavailable so tests can record SKIP.
    """
    cfg = load_config()
    node = node_bin or shutil.which("node")
    helper = cfg.fixtures_dir / "hpx3_fixture.mjs"
    if not node:
        raise ProbeError("Node.js not found; required for post-auth zstd frame fixtures")
    if not helper.is_file():
        raise ProbeError(f"missing fixture helper {helper}")
    spec = {"frames": frames or [], "rawHex": raw_hex}
    proc = subprocess.run([node, str(helper)], input=json.dumps(spec), capture_output=True, text=True, timeout=20)
    if proc.returncode != 0:
        raise ProbeError(f"hpx3_fixture.mjs failed (rc={proc.returncode}): {proc.stderr.strip() or proc.stdout.strip()}")
    try:
        result = json.loads(proc.stdout)
    except Exception as exc:
        raise ProbeError(f"hpx3_fixture.mjs returned invalid JSON: {proc.stdout[:200]!r}") from exc
    return bytes.fromhex(result["zstdHex"])
