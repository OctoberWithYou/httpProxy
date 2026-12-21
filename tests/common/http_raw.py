"""Minimal HTTP/1.1 + TLS client built only on the Python standard library.

Why not ``urllib``/``requests``: the tests need exact control over request
targets (``..``, ``%2F``, absolute-form), duplicate headers, chunked bodies,
source IP (``127.0.0.1`` vs ``::1``), TLS version ranges and raw response
bytes.  ``http.client`` normalises some of these, so this module speaks a small
but complete subset of HTTP/1.1 directly over ``socket`` + ``ssl``.

Only stdlib modules are used.  Every request opens a fresh connection and asks
the peer to close (``Connection: close``) - that is deterministic and matches
how the httpx-client talks to targets (one connection per request).
"""
from __future__ import annotations

import json
import re
import socket
import ssl
import time
from dataclasses import dataclass, field
from typing import Iterable, Sequence
from urllib.parse import urlsplit

HeaderList = list[tuple[str, str]]

DEFAULT_TIMEOUT = 15.0
_STATUS_LINE_RE = re.compile(rb"^HTTP/(\d\.\d)\s+(\d{3})(?:\s+(.*))?$")
_COOKIE_RE = re.compile(r"httpx_admin_session=([^;,\s]+)")


class HttpError(Exception):
    """Base error for HTTP/TLS client failures."""


class HttpConnectionError(HttpError):
    """TCP/TLS connection failed (refused, reset, handshake failure, timeout)."""


@dataclass
class HttpResponse:
    """Decoded HTTP response; duplicate headers are preserved in ``headers``."""

    status: int
    reason: str = ""
    http_version: str = "HTTP/1.1"
    headers: HeaderList = field(default_factory=list)
    body: bytes = b""
    elapsed_ms: float = 0.0
    raw_head: bytes = b""

    def header(self, name: str, default: str | None = None) -> str | None:
        """Return the first header value matching ``name`` (case-insensitive)."""
        lname = name.lower()
        for k, v in self.headers:
            if k.lower() == lname:
                return v
        return default

    def headers_all(self, name: str) -> list[str]:
        lname = name.lower()
        return [v for k, v in self.headers if k.lower() == lname]

    @property
    def set_cookie(self) -> list[str]:
        return self.headers_all("set-cookie")

    @property
    def content_type(self) -> str:
        return (self.header("content-type") or "").strip()

    def text(self, encoding: str = "utf-8", errors: str = "replace") -> str:
        return self.body.decode(encoding, errors)

    def json(self):
        """Decode the body as JSON; raises :class:`HttpError` with context."""
        try:
            return json.loads(self.body.decode("utf-8"))
        except Exception as exc:  # pragma: no cover - diagnostic path
            snippet = self.body[:200].decode("utf-8", "replace")
            raise HttpError(
                f"response body is not valid JSON (status={self.status}, body={snippet!r}): {exc}"
            ) from exc

    def error_code(self) -> str | None:
        """Best-effort extraction of ``error.code`` from the management envelope."""
        try:
            data = self.json()
            if isinstance(data, dict) and isinstance(data.get("error"), dict):
                return data["error"].get("code")
        except HttpError:
            return None
        return None

    def __repr__(self) -> str:  # concise debugging output
        ctype = self.header("content-type", "-")
        return f"<HttpResponse {self.status} {self.reason!r} ct={ctype} bytes={len(self.body)}>"


def _header_list(headers: Iterable[tuple[str, str]] | dict[str, str] | None) -> HeaderList:
    if headers is None:
        return []
    if isinstance(headers, dict):
        return [(str(k), str(v)) for k, v in headers.items()]
    return [(str(k), str(v)) for k, v in headers]


def _has(headers: HeaderList, name: str) -> bool:
    lname = name.lower()
    return any(k.lower() == lname for k, _ in headers)


def _default_host_header(host: str, port: int, scheme: str) -> str:
    host_part = f"[{host}]" if ":" in host and not host.startswith("[") else host
    default_port = 443 if scheme == "https" else 80
    return host_part if port == default_port else f"{host_part}:{port}"


def build_request_bytes(
    method: str,
    target: str,
    headers: Iterable[tuple[str, str]] | dict[str, str] | None = None,
    body: bytes | None = None,
    default_host: str | None = None,
    close: bool = True,
) -> bytes:
    """Serialise one HTTP/1.1 request (preserving header order and duplicates)."""
    hdrs = _header_list(headers)
    if default_host and not _has(hdrs, "host"):
        hdrs.insert(0, ("Host", default_host))
    if body is not None and not _has(hdrs, "content-length") and not _has(hdrs, "transfer-encoding"):
        hdrs.append(("Content-Length", str(len(body))))
    if close and not _has(hdrs, "connection"):
        hdrs.append(("Connection", "close"))
    head = f"{method} {target} HTTP/1.1\r\n".encode("latin-1")
    head += b"".join(f"{k}: {v}\r\n".encode("latin-1") for k, v in hdrs)
    head += b"\r\n"
    return head + (body or b"")


def chunked_body(chunks: Sequence[bytes]) -> bytes:
    """Encode ``chunks`` using HTTP/1.1 chunked transfer coding."""
    out = bytearray()
    for chunk in chunks:
        if not chunk:
            continue
        out += f"{len(chunk):x}\r\n".encode("ascii") + chunk + b"\r\n"
    out += b"0\r\n\r\n"
    return bytes(out)


def _map_tls_version(value: str | ssl.TLSVersion | None):
    if value is None:
        return None
    if isinstance(value, ssl.TLSVersion):
        return value
    table = {
        "1.0": ssl.TLSVersion.TLSv1,
        "1.1": ssl.TLSVersion.TLSv1_1,
        "1.2": ssl.TLSVersion.TLSv1_2,
        "1.3": ssl.TLSVersion.TLSv1_3,
        "TLSv1": ssl.TLSVersion.TLSv1,
        "TLSv1.0": ssl.TLSVersion.TLSv1,
        "TLSv1.1": ssl.TLSVersion.TLSv1_1,
        "TLSv1.2": ssl.TLSVersion.TLSv1_2,
        "TLSv1_3": ssl.TLSVersion.TLSv1_3,
        "TLSv1.3": ssl.TLSVersion.TLSv1_3,
    }
    key = str(value).strip()
    if key not in table:
        raise ValueError(f"unknown TLS version {value!r}")
    return table[key]


def make_ssl_context(
    verify: bool = False,
    cafile: str | None = None,
    server_hostname: str | None = None,
    min_tls: str | ssl.TLSVersion | None = None,
    max_tls: str | ssl.TLSVersion | None = None,
) -> ssl.SSLContext:
    """Create a client TLS context.

    ``verify=False`` disables chain and hostname checks (tests against the
    product's self-signed certificate).  ``verify=True`` + ``cafile`` trusts
    the given PEM (test CA or the product's self-signed certificate) and checks
    the hostname.  TLS 1.2/1.3 are the defaults; pass ``min_tls``/``max_tls``
    to probe protocol limits (e.g. ``max_tls="1.1"`` must fail to negotiate).
    """
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    min_v = _map_tls_version(min_tls)
    max_v = _map_tls_version(max_tls)
    ctx.minimum_version = min_v or ssl.TLSVersion.TLSv1_2
    if max_v is not None:
        ctx.maximum_version = max_v
    if verify:
        ctx.check_hostname = True
        ctx.verify_mode = ssl.CERT_REQUIRED
        if cafile:
            ctx.load_verify_locations(cafile=cafile)
        else:
            ctx.load_default_certs()
    else:
        ctx.check_hostname = False
        ctx.verify_mode = ssl.CERT_NONE
    return ctx


def open_tls_socket(
    host: str,
    port: int,
    *,
    verify: bool = False,
    cafile: str | None = None,
    server_hostname: str | None = None,
    min_tls: str | None = None,
    max_tls: str | None = None,
    source_address: tuple[str, int] | None = None,
    timeout: float = DEFAULT_TIMEOUT,
) -> ssl.SSLSocket:
    """Open a TLS socket (caller closes).  Hostname verification uses ``server_hostname``."""
    raw = socket.create_connection((host, port), timeout=timeout, source_address=source_address)
    ctx = make_ssl_context(verify=verify, cafile=cafile, min_tls=min_tls, max_tls=max_tls)
    try:
        return ctx.wrap_socket(raw, server_hostname=server_hostname or host)
    except Exception:
        raw.close()
        raise


def _recv_exact(stream, n: int) -> bytes:
    """Read exactly ``n`` bytes from a buffered file-like (never mix buffered reads with raw recv)."""
    buf = bytearray()
    while len(buf) < n:
        chunk = stream.read(n - len(buf))
        if not chunk:
            raise HttpError(f"connection closed after {len(buf)}/{n} bytes of declared body")
        buf += chunk
    return bytes(buf)


def _read_response(sock: socket.socket, method: str) -> tuple[str, int, str, HeaderList, bytes, bytes]:
    """Read one HTTP/1.1 response from ``sock``; returns version, status, reason, headers, body, raw_head."""
    fp = sock.makefile("rb")
    try:
        while True:
            status_line = fp.readline(65536)
            if not status_line:
                raise HttpError("connection closed before any HTTP response was received")
            m = _STATUS_LINE_RE.match(status_line.rstrip(b"\r\n"))
            if not m:
                raise HttpError(f"malformed HTTP status line: {status_line[:120]!r}")
            version = "HTTP/" + m.group(1).decode("ascii")
            status = int(m.group(2))
            reason = (m.group(3) or b"").decode("latin-1")
            headers: HeaderList = []
            while True:
                line = fp.readline(65536)
                if not line:
                    raise HttpError("connection closed inside response headers")
                if line in (b"\r\n", b"\n"):
                    break
                if b":" not in line:
                    raise HttpError(f"malformed response header: {line[:120]!r}")
                k, v = line.split(b":", 1)
                headers.append((k.decode("latin-1").strip(), v.decode("latin-1").strip()))
            # Skip interim 1xx responses (e.g. 100 Continue) and read the final one.
            if 100 <= status < 200 and status != 101:
                continue
            break
        raw_head = status_line + b"".join(
            f"{k}: {v}\r\n".encode("latin-1") for k, v in headers
        ) + b"\r\n"

        lower = {k.lower(): v for k, v in headers}
        te = lower.get("transfer-encoding", "").lower()
        no_body = method.upper() == "HEAD" or status in (204, 304) or 100 <= status < 200
        if no_body:
            body = b""
        elif "chunked" in te:
            parts = bytearray()
            while True:
                size_line = fp.readline(65536)
                if not size_line:
                    raise HttpError("connection closed before chunk-size line")
                size_txt = size_line.split(b";", 1)[0].strip()
                try:
                    size = int(size_txt, 16)
                except ValueError as exc:
                    raise HttpError(f"bad chunk size {size_line!r}") from exc
                if size == 0:
                    # Consume trailers up to the blank line.
                    while True:
                        trailer = fp.readline(65536)
                        if trailer in (b"\r\n", b"\n", b""):
                            break
                    break
                parts += _recv_exact(fp, size)
                crlf = fp.read(2)
                if crlf != b"\r\n":
                    raise HttpError("missing CRLF after chunk payload")
            body = bytes(parts)
        elif "content-length" in lower:
            body = _recv_exact(fp, int(lower["content-length"]))
        else:
            body = fp.read()  # read to EOF (Connection: close)
        return version, status, reason, headers, body, raw_head
    finally:
        fp.close()


def request(
    port: int,
    method: str,
    path: str,
    *,
    scheme: str = "https",
    host: str = "127.0.0.1",
    headers: Iterable[tuple[str, str]] | dict[str, str] | None = None,
    body: bytes | None = None,
    json_body=None,
    verify: bool = False,
    cafile: str | None = None,
    server_hostname: str | None = None,
    min_tls: str | None = None,
    max_tls: str | None = None,
    source_address: tuple[str, int] | None = None,
    timeout: float = DEFAULT_TIMEOUT,
) -> HttpResponse:
    """Send one HTTP request and return a decoded :class:`HttpResponse`.

    ``path`` is sent verbatim as the request-target (use an absolute-form URL
    to exercise proxy absolute-form handling).  Redirects are never followed.
    """
    hdrs = _header_list(headers)
    if json_body is not None:
        body = json.dumps(json_body, ensure_ascii=False).encode("utf-8")
        if not _has(hdrs, "content-type"):
            hdrs.append(("Content-Type", "application/json"))
    payload = build_request_bytes(
        method, path, hdrs, body, default_host=_default_host_header(host, port, scheme)
    )
    started = time.monotonic()
    try:
        if scheme == "https":
            sock: socket.socket = open_tls_socket(
                host, port, verify=verify, cafile=cafile, server_hostname=server_hostname,
                min_tls=min_tls, max_tls=max_tls, source_address=source_address, timeout=timeout,
            )
        elif scheme == "http":
            sock = socket.create_connection((host, port), timeout=timeout, source_address=source_address)
        else:
            raise ValueError(f"unsupported scheme {scheme!r}")
    except (OSError, ssl.SSLError) as exc:
        raise HttpConnectionError(f"{scheme} connect to {host}:{port} failed: {exc}") from exc
    try:
        sock.settimeout(timeout)
        sock.sendall(payload)
        version, status, reason, resp_headers, resp_body, raw_head = _read_response(sock, method)
    except (OSError, ssl.SSLError, socket.timeout) as exc:
        raise HttpConnectionError(f"{scheme} request to {host}:{port}{path} failed: {exc}") from exc
    finally:
        try:
            sock.close()
        except OSError:
            pass
    return HttpResponse(
        status=status, reason=reason, http_version=version, headers=resp_headers,
        body=resp_body, elapsed_ms=(time.monotonic() - started) * 1000.0, raw_head=raw_head,
    )


def http_request(port: int, method: str, path: str, **kw) -> HttpResponse:
    """Plain HTTP helper (used mainly for the mock target)."""
    kw.pop("scheme", None)
    return request(port, method, path, scheme="http", **kw)


def https_request(port: int, method: str, path: str, **kw) -> HttpResponse:
    """HTTPS helper (default scheme of :func:`request`; kept for readability)."""
    kw.pop("scheme", None)
    return request(port, method, path, scheme="https", **kw)


def http_get(port: int, path: str, **kw) -> HttpResponse:
    return http_request(port, "GET", path, **kw)


def https_get(port: int, path: str, **kw) -> HttpResponse:
    return https_request(port, "GET", path, **kw)


# ---------------------------------------------------------------------------
# Raw probes (bytes in / bytes out) used by security and protocol tests
# ---------------------------------------------------------------------------

def raw_tcp_exchange(
    host: str, port: int, payload: bytes, *, recv_timeout: float = 1.0,
    max_bytes: int = 1 << 20, shutdown_write: bool = False, connect_timeout: float = 3.0,
) -> bytes:
    """Send raw bytes over TCP and collect whatever comes back until close/timeout."""
    sock = socket.create_connection((host, port), timeout=connect_timeout)
    try:
        if payload:
            sock.sendall(payload)
        if shutdown_write:
            try:
                sock.shutdown(socket.SHUT_WR)
            except OSError:
                pass
        sock.settimeout(recv_timeout)
        out = bytearray()
        while len(out) < max_bytes:
            try:
                chunk = sock.recv(65536)
            except (socket.timeout, TimeoutError):
                break
            except ConnectionResetError:
                break
            if not chunk:
                break
            out += chunk
        return bytes(out)
    finally:
        sock.close()


def raw_tls_exchange(
    host: str, port: int, payload: bytes, *, verify: bool = False, cafile: str | None = None,
    server_hostname: str | None = None, min_tls: str | None = None, max_tls: str | None = None,
    recv_timeout: float = 1.0, max_bytes: int = 1 << 20, shutdown_write: bool = False,
    connect_timeout: float = 3.0,
) -> bytes:
    """Send raw bytes over TLS (after handshake) and collect the reply."""
    sock = open_tls_socket(
        host, port, verify=verify, cafile=cafile, server_hostname=server_hostname,
        min_tls=min_tls, max_tls=max_tls, timeout=connect_timeout,
    )
    try:
        if payload:
            sock.sendall(payload)
        if shutdown_write:
            try:
                sock.shutdown(socket.SHUT_WR)
            except OSError:
                pass
        sock.settimeout(recv_timeout)
        out = bytearray()
        while len(out) < max_bytes:
            try:
                chunk = sock.recv(65536)
            except (socket.timeout, TimeoutError):
                break
            except (ConnectionResetError, ssl.SSLError):
                break
            if not chunk:
                break
            out += chunk
        return bytes(out)
    finally:
        sock.close()


def plaintext_probe(host: str, port: int, payload: bytes | None = None, recv_timeout: float = 1.0) -> bytes:
    """Send plaintext HTTP to a TLS-only port; expected result is ``b''`` (no HTTP reply)."""
    data = payload if payload is not None else (
        b"GET / HTTP/1.1\r\nHost: probe\r\nConnection: close\r\n\r\n"
    )
    try:
        return raw_tcp_exchange(host, port, data, recv_timeout=recv_timeout)
    except OSError:
        return b""


def tls_version_handshake(host: str, port: int, version: str, *, timeout: float = 3.0) -> ssl.TLSVersion:
    """Try a TLS handshake restricted to ``version``. Returns negotiated version or raises."""
    sock = open_tls_socket(host, port, verify=False, min_tls=version, max_tls=version, timeout=timeout)
    try:
        return sock.version()
    finally:
        sock.close()


def tls_peer_cert_der(host: str, port: int, *, server_hostname: str | None = None, timeout: float = 5.0) -> bytes:
    """Return the DER-encoded leaf certificate presented by ``host:port``."""
    sock = open_tls_socket(host, port, verify=False, server_hostname=server_hostname, timeout=timeout)
    try:
        der = sock.getpeercert(binary_form=True)
        if not der:
            raise HttpError("peer did not present a certificate")
        return der
    finally:
        sock.close()


class AdminApi:
    """Tiny stateful client for the management API (cookie + CSRF + optional JSON).

    Usage::

        api = AdminApi(admin_port)
        assert api.login().status == 200
        r = api.get("/api/instances")
        r = api.post("/api/instances", json_body={...})   # CSRF header added automatically
        r = api.patch("/api/config", json_body={...})
        r = api.delete("/api/instances/<id>")
    """

    def __init__(
        self, port: int, *, host: str = "127.0.0.1", verify: bool = False, cafile: str | None = None,
        source_address: tuple[str, int] | None = None, server_hostname: str | None = None,
        timeout: float = DEFAULT_TIMEOUT,
    ) -> None:
        self.port = int(port)
        self.host = host
        self.verify = verify
        self.cafile = cafile
        self.source_address = source_address
        self.server_hostname = server_hostname
        self.timeout = timeout
        self.cookie: str | None = None          # full "name=value" pair for the Cookie header
        self.csrf: str | None = None
        self.session: dict | None = None

    # -- low level -----------------------------------------------------------
    def request(
        self, method: str, path: str, *, json_body=None, body: bytes | None = None,
        headers: Iterable[tuple[str, str]] | dict[str, str] | None = None,
        csrf: bool = False, cookies: bool = True, source_address: tuple[str, int] | None = None,
        timeout: float | None = None,
    ) -> HttpResponse:
        hdrs = _header_list(headers)
        if json_body is not None:
            body = json.dumps(json_body, ensure_ascii=False).encode("utf-8")
            if not _has(hdrs, "content-type"):
                hdrs.append(("Content-Type", "application/json"))
        if cookies and self.cookie and not _has(hdrs, "cookie"):
            hdrs.append(("Cookie", self.cookie))
        if csrf:
            if self.csrf is None:
                raise HttpError("AdminApi has no csrf token; log in first")
            if not _has(hdrs, "x-csrf-token"):
                hdrs.append(("X-CSRF-Token", self.csrf))
        return request(
            self.port, method, path, scheme="https", host=self.host, headers=hdrs, body=body,
            verify=self.verify, cafile=self.cafile, server_hostname=self.server_hostname,
            source_address=source_address or self.source_address,
            timeout=timeout or self.timeout,
        )

    def get(self, path: str, **kw) -> HttpResponse:
        kw.pop("csrf", None)
        return self.request("GET", path, csrf=False, **kw)

    def post(self, path: str, *, csrf: bool = True, **kw) -> HttpResponse:
        return self.request("POST", path, csrf=csrf, **kw)

    def patch(self, path: str, *, csrf: bool = True, **kw) -> HttpResponse:
        return self.request("PATCH", path, csrf=csrf, **kw)

    def put(self, path: str, *, csrf: bool = True, **kw) -> HttpResponse:
        return self.request("PUT", path, csrf=csrf, **kw)

    def delete(self, path: str, *, csrf: bool = True, **kw) -> HttpResponse:
        return self.request("DELETE", path, csrf=csrf, **kw)

    # -- authentication helpers ---------------------------------------------
    @staticmethod
    def _extract_cookie(resp: HttpResponse) -> str | None:
        for raw in resp.set_cookie:
            m = _COOKIE_RE.search(raw)
            if m:
                return f"httpx_admin_session={m.group(1)}"
        return None

    def login(
        self, username: str = "admin", password: str = "", *, source_address: tuple[str, int] | None = None,
        headers: Iterable[tuple[str, str]] | None = None, timeout: float | None = None,
    ) -> HttpResponse:
        """POST /api/auth/login.  Stores cookie/CSRF only on HTTP 200."""
        from config import DEFAULT_ADMIN_PASSWORD  # local import avoids a cycle at import time

        pwd = password if password != "" else DEFAULT_ADMIN_PASSWORD
        resp = self.request(
            "POST", "/api/auth/login", json_body={"username": username, "password": pwd},
            csrf=False, cookies=False, source_address=source_address, headers=headers, timeout=timeout,
        )
        if resp.status == 200:
            cookie = self._extract_cookie(resp)
            try:
                data = resp.json()
            except HttpError:
                data = {}
            if cookie and data.get("csrfToken"):
                self.cookie = cookie
                self.csrf = data["csrfToken"]
                self.session = data
        return resp

    def login_ok(self, username: str = "admin", password: str = "", **kw) -> HttpResponse:
        """Login and raise :class:`HttpError` unless the response is HTTP 200."""
        resp = self.login(username, password, **kw)
        if resp.status != 200:
            raise HttpError(f"login failed: {resp!r} body={resp.text()[:300]!r}")
        return resp

    def logout(self) -> HttpResponse:
        resp = self.request("POST", "/api/auth/logout", csrf=True)
        if resp.status == 204:
            self.clear_session()
        return resp

    def clear_session(self) -> None:
        self.cookie = None
        self.csrf = None
        self.session = None

    # -- convenience ---------------------------------------------------------
    def snapshot(self, instance_id: str | None = None):
        path = "/api/metrics/snapshot"
        if instance_id:
            path += f"?instanceId={instance_id}"
        resp = self.get(path)
        if resp.status != 200:
            raise HttpError(f"snapshot failed: {resp!r} body={resp.text()[:200]!r}")
        return resp.json()

    def instances(self) -> list[dict]:
        return self.get("/api/instances").json()["items"]

    def audit(self, **params) -> list[dict]:
        return self._paged("/api/audit", params)

    def logs(self, **params) -> list[dict]:
        return self._paged("/api/logs", params)

    def _paged(self, path: str, params: dict) -> list[dict]:
        items: list[dict] = []
        cursor = None
        for _ in range(100):
            query = {k: v for k, v in params.items() if v is not None}
            if cursor:
                query["cursor"] = cursor
            qs = "&".join(f"{k}={v}" for k, v in query.items())
            resp = self.get(path + ("?" + qs if qs else ""))
            if resp.status != 200:
                raise HttpError(f"{path} failed: {resp!r} body={resp.text()[:200]!r}")
            data = resp.json()
            items.extend(data.get("items", []))
            cursor = data.get("nextCursor")
            if not cursor:
                break
        return items


def parse_url(url: str) -> tuple[str, str, int, str]:
    """Split an https URL into ``(scheme, host, port, path_and_query)``."""
    parts = urlsplit(url)
    port = parts.port or (443 if parts.scheme == "https" else 80)
    target = parts.path or "/"
    if parts.query:
        target += "?" + parts.query
    return parts.scheme, parts.hostname or "127.0.0.1", port, target
