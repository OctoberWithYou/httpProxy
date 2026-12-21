"""qa-auth 共享测试助手（仅依赖 TSE 的 tests/common 与 tests/fixtures，不修改它们）。

本模块只被 qa-auth 负责的 tests/e2e/{auth,config,instances,ui,security} 用例导入：
  * 契约常量（config.md §3/§4、api-contract.md §4）：字段清单、默认值、范围、action 码；
  * 时间/断言/轮询/登录/封禁文件/审计/日志/实例/客户端 的薄封装；
  * 所有断言口径来自 docs/requirements.md 的 AC、docs/api-contract.md、docs/config.md，
    不读取实现内部状态，不修改系统时钟，不重试状态变更请求。

命名约定：helper 函数以动词开头；TestCase 继承 :class:`QaCase` 并声明 ``TC_ID`` /
``REQUIREMENTS``，通过 ``@runner.tag(...)`` 声明标签（供 tests/common/runner.py 过滤）。
"""
from __future__ import annotations

import json
import os
import re
import secrets
import socket
import sys
import time
import unittest
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Callable, Iterable

_TESTS_DIR = Path(__file__).resolve().parents[3] / "tests"
for _extra in (str(_TESTS_DIR / "common"), str(_TESTS_DIR / "fixtures")):
    if _extra not in sys.path:
        sys.path.insert(0, _extra)

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import secret_scan  # noqa: E402
from config import DEFAULT_ADMIN_PASSWORD, DEFAULT_ADMIN_USER  # noqa: E402

ADMIN_USER = DEFAULT_ADMIN_USER
ADMIN_PASSWORD = DEFAULT_ADMIN_PASSWORD

# ---------------------------------------------------------------------------
# Contract constants (config.md §3/§4, api-contract.md §4)
# ---------------------------------------------------------------------------

WRITABLE_CONFIG_FIELDS: tuple[str, ...] = (
    "adminBind", "adminPort", "tlsCertFile", "tlsKeyFile", "sessionTtlSeconds",
    "logLevel", "logRetentionDays", "auditRetentionDays", "metricsEnabled",
    "metricsIntervalSeconds", "metricsRetentionDays", "metricsMaxIps", "metricsMaxPaths",
    "metricsStoreTopIps", "metricsStoreTopPaths",
)
DEFAULT_CONFIG: dict[str, Any] = {
    "adminBind": "0.0.0.0",
    "adminPort": 9443,
    "tlsCertFile": None,
    "tlsKeyFile": None,
    "sessionTtlSeconds": 43200,
    "logLevel": "info",
    "logRetentionDays": 7,
    "auditRetentionDays": 90,
    "metricsEnabled": True,
    "metricsIntervalSeconds": 10,
    "metricsRetentionDays": 7,
    "metricsMaxIps": 10000,
    "metricsMaxPaths": 1000,
    "metricsStoreTopIps": 100,
    "metricsStoreTopPaths": 100,
}
RESTART_FIELDS: tuple[str, ...] = ("adminBind", "adminPort", "tlsCertFile", "tlsKeyFile")
HOT_FIELDS: tuple[str, ...] = tuple(f for f in WRITABLE_CONFIG_FIELDS if f not in RESTART_FIELDS)
READONLY_FIELDS: tuple[str, ...] = ("dataDir", "staticDir", "metricsDbPath", "version")
APPLY_MODE: dict[str, str] = {f: ("restart" if f in RESTART_FIELDS else "hot") for f in WRITABLE_CONFIG_FIELDS}
# (min, max) for every numeric writable config field (config.md §3.2).
CONFIG_RANGES: dict[str, tuple[int, int]] = {
    "sessionTtlSeconds": (10, 604800),
    "logRetentionDays": (1, 365),
    "auditRetentionDays": (1, 3650),
    "metricsIntervalSeconds": (1, 3600),
    "metricsRetentionDays": (1, 365),
    "metricsMaxIps": (1, 1000000),
    "metricsMaxPaths": (1, 1000000),
    "metricsStoreTopIps": (1, 10000),
    "metricsStoreTopPaths": (1, 10000),
}
# adminPort has its own range (1..65535) and participates in CLI override/pendingRestart.
ADMIN_PORT_RANGE = (1, 65535)
VALID_LOG_LEVELS = ("trace", "debug", "info", "warn", "error")

# Instance optional defaults (config.md §4.2); tunnelToken is generated server-side.
INSTANCE_OPTIONAL_DEFAULTS: dict[str, Any] = {
    "targetScheme": "http",
    "ipWhitelist": [],
    "compressionLevel": 12,
    "maxRequestBodyBytes": 67108864,
    "maxConcurrentRequests": 1024,
    "heartbeatIntervalSeconds": 30,
    "targetConnectTimeoutMs": 10000,
    "targetResponseHeaderTimeoutMs": 60000,
    "targetTlsInsecure": False,
}
INSTANCE_CONFIG_FIELDS: tuple[str, ...] = (
    "name", "proxyPort", "tunnelPort", "targetScheme", "targetHost", "targetPort",
    "ipWhitelist", "compressionLevel", "tunnelToken", "maxRequestBodyBytes",
    "maxConcurrentRequests", "heartbeatIntervalSeconds", "targetConnectTimeoutMs",
    "targetResponseHeaderTimeoutMs", "targetTlsInsecure",
)
INSTANCE_READONLY_FIELDS: tuple[str, ...] = ("id", "desiredState", "status")
INSTANCE_OBJECT_KEYS: set[str] = set(INSTANCE_CONFIG_FIELDS) | set(INSTANCE_READONLY_FIELDS)

# Audit action codes (api-contract.md §4.10).
AUDIT_ACTIONS: tuple[str, ...] = (
    "auth.login.success", "auth.login.failure", "auth.login.blocked", "auth.logout",
    "config.update", "instance.create", "instance.update", "instance.delete",
    "instance.start", "instance.stop", "instance.token.rotate", "bans.reload",
)
LOG_MODULES: tuple[str, ...] = (
    "auth", "config", "instance", "tunnel", "proxy", "access", "client", "metrics",
    "storage", "admin", "audit", "startup",
)

_RFC3339_MS_Z = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")
_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_B64URL43 = re.compile(r"^[A-Za-z0-9_-]{43}$")
_UUID_RE = re.compile(r"^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$", re.I)


# ---------------------------------------------------------------------------
# Time helpers
# ---------------------------------------------------------------------------

def utcnow() -> datetime:
    return datetime.now(timezone.utc)


def rfc3339(dt: datetime | None = None) -> str:
    """UTC RFC3339 with millisecond precision and trailing ``Z``."""
    value = (dt or utcnow()).astimezone(timezone.utc)
    return value.strftime("%Y-%m-%dT%H:%M:%S.") + f"{value.microsecond // 1000:03d}Z"


def parse_ts(text: str) -> datetime:
    """Parse contract timestamp ``YYYY-MM-DDTHH:MM:SS.mmmZ`` (strict)."""
    if not isinstance(text, str) or not _RFC3339_MS_Z.match(text):
        raise ValueError(f"not an RFC3339 millisecond-UTC timestamp: {text!r}")
    return datetime.strptime(text, "%Y-%m-%dT%H:%M:%S.%fZ").replace(tzinfo=timezone.utc)


def is_rfc3339_z(value: Any) -> bool:
    try:
        parse_ts(value)
        return True
    except ValueError:
        return False


def seconds_between(earlier: datetime, later: datetime) -> float:
    return (later - earlier).total_seconds()


def unique(prefix: str = "qa") -> str:
    return f"{prefix}-{secrets.token_hex(4)}"


# ---------------------------------------------------------------------------
# HTTP helpers
# ---------------------------------------------------------------------------

def login_raw(
    server: harness.ServerHandle,
    username: str = ADMIN_USER,
    password: str = ADMIN_PASSWORD,
    *,
    host: str | None = None,
    headers: Iterable[tuple[str, str]] | None = None,
    body: bytes | None = None,
    json_body: Any = "__default__",
    source_address: tuple[str, int] | None = None,
    timeout: float = 15.0,
) -> http_raw.HttpResponse:
    """Single raw ``POST /api/auth/login`` (never follows/retries, never stores cookie)."""
    payload = {"username": username, "password": password} if json_body == "__default__" else json_body
    return http_raw.https_request(
        server.admin_port, "POST", "/api/auth/login", host=host or server.admin_host,
        headers=headers, body=body, json_body=None if body is not None else payload,
        source_address=source_address, timeout=timeout,
    )


def admin_api(server: harness.ServerHandle, host: str | None = None) -> http_raw.AdminApi:
    """Return an ``AdminApi`` logged in with the default administrator."""
    api = http_raw.AdminApi(server.admin_port, host=host or server.admin_host)
    api.login_ok()
    return api


def try_login(server: harness.ServerHandle, host: str | None = None) -> http_raw.HttpResponse:
    """One raw login with default admin credentials; caller inspects status."""
    return login_raw(server, host=host)


def admin_session(server: harness.ServerHandle, host: str | None = None) -> http_raw.HttpResponse:
    """Raw successful login response of the default administrator (for cookie/csrf checks)."""
    return login_raw(server, host=host)


def create_instance(
    api: http_raw.AdminApi, name: str, proxy_port: int, tunnel_port: int, target_port: int,
    *, target_host: str = "127.0.0.1", **overrides: Any,
) -> http_raw.HttpResponse:
    body: dict[str, Any] = {
        "name": name, "proxyPort": int(proxy_port), "tunnelPort": int(tunnel_port),
        "targetHost": target_host, "targetPort": int(target_port),
    }
    body.update(overrides)
    return api.post("/api/instances", json_body=body)


class _PortOccupier:
    """Holds one or more listening sockets as a single close()-able occupier."""

    def __init__(self, socks: list[socket.socket]) -> None:
        self._socks = socks

    def close(self) -> None:
        for sock in self._socks:
            try:
                sock.close()
            except OSError:
                pass


def occupy_port(port: int, host: str | None = None) -> Any:
    """Hold an externally listening port (fault injection).

    The final RC binds instance ports as a single ``[::]:port`` dual-stack listener (v6only=false,
    SE-approved architecture §8.3 plan B), while the admin listener binds IPv4 0.0.0.0 and IPv6 [::]
    separately.  On Windows an IPv4-only occupier does not conflict with the dual-stack instance bind and
    an IPv6 dual-stack occupier does not block the separate admin IPv4 bind, so the occupier claims BOTH
    an IPv6 dual-stack wildcard socket and an IPv4 wildcard socket on the port.  Callers release it with
    :func:`release_socket` or ``.close()``.
    """
    socks: list[socket.socket] = []
    last_error: OSError | None = None
    v6 = socket.socket(socket.AF_INET6, socket.SOCK_STREAM)
    try:
        v6.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 0)
        v6.bind(("::", int(port)))
        v6.listen(8)
        socks.append(v6)
    except OSError as exc:
        last_error = exc
        v6.close()
    v4 = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    try:
        v4.bind((host or "0.0.0.0", int(port)))
        v4.listen(8)
        socks.append(v4)
    except OSError as exc:
        last_error = last_error or exc
        v4.close()
    if not socks:
        raise last_error or OSError(f"could not occupy port {port}")
    return _PortOccupier(socks) if len(socks) > 1 else socks[0]


class FileRangeLock:
    """Windows mandatory byte-range lock (LockFileEx) used as runtime storage fault injection.

    Why: the final server keeps ``audit/audit.jsonl`` and ``logs/server.log`` open with a persistent
    append handle, so a post-open ACL deny (icacls) no longer affects writes through that handle.
    An exclusive byte-range lock over ``[EOF, EOF+length)`` makes the server's next append fail with
    ERROR_LOCK_VIOLATION (33) on Windows (mandatory locks), which is a deterministic, reversible
    runtime write-failure injection.  Release with :meth:`release` in ``finally``/``addCleanup``.
    """

    def __init__(self, path: str | os.PathLike, length: int = 1024 * 1024) -> None:
        self.path = Path(path)
        self.length = int(length)
        self._fd: int | None = None
        self._ov: Any = None
        self._offset = 0

    def acquire(self) -> "FileRangeLock":
        if os.name != "nt":
            raise harness.HarnessError("FileRangeLock requires Windows mandatory byte-range locks")
        import ctypes
        import msvcrt
        from ctypes import wintypes

        self._offset = self.path.stat().st_size
        self._fd = os.open(str(self.path), os.O_RDWR)
        handle = msvcrt.get_osfhandle(self._fd)
        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)

        class OVERLAPPED(ctypes.Structure):
            _fields_ = [("Internal", ctypes.c_void_p), ("InternalHigh", ctypes.c_void_p),
                        ("Offset", wintypes.DWORD), ("OffsetHigh", wintypes.DWORD), ("hEvent", wintypes.HANDLE)]

        ov = OVERLAPPED()
        ov.Offset = self._offset & 0xFFFFFFFF
        ov.OffsetHigh = (self._offset >> 32) & 0xFFFFFFFF
        kernel32.LockFileEx.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
        kernel32.LockFileEx.restype = wintypes.BOOL
        ok = kernel32.LockFileEx(wintypes.HANDLE(handle), 0x1 | 0x2, 0,
                                 self.length & 0xFFFFFFFF, (self.length >> 32) & 0xFFFFFFFF, ctypes.byref(ov))
        if not ok:
            err = ctypes.get_last_error()
            os.close(self._fd)
            self._fd = None
            raise OSError(err, f"LockFileEx failed for {self.path} at offset {self._offset}")
        self._ov = ov
        return self

    def release(self) -> None:
        if self._fd is None:
            return
        import ctypes
        import msvcrt
        from ctypes import wintypes

        try:
            handle = msvcrt.get_osfhandle(self._fd)
            kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
            kernel32.UnlockFileEx.argtypes = [wintypes.HANDLE, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p]
            kernel32.UnlockFileEx.restype = wintypes.BOOL
            kernel32.UnlockFileEx(wintypes.HANDLE(handle), 0, self.length & 0xFFFFFFFF, (self.length >> 32) & 0xFFFFFFFF, ctypes.byref(self._ov))
        finally:
            try:
                os.close(self._fd)
            finally:
                self._fd = None
                self._ov = None


def release_socket(sock: Any) -> None:
    if sock is not None:
        try:
            sock.close()
        except OSError:
            pass


def copy_file(src: str | Path, dst: str | Path) -> Path:
    target = Path(dst)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(Path(src).read_bytes())
    return target


# ---------------------------------------------------------------------------
# Assertion / polling helpers usable inside QaCase
# ---------------------------------------------------------------------------

class QaCase(harness.HarnessCase):
    """``HarnessCase`` plus qa-auth contract assertions and process/API helpers."""

    maxDiff = None

    # -- server / api --------------------------------------------------------
    def start_api_server(self, *, wildcard: bool = False, **kw: Any) -> harness.ServerHandle:
        """Start a server on an isolated dataDir; ``wildcard=True`` binds 0.0.0.0+[::]."""
        kw.setdefault("admin_bind", None if wildcard else "127.0.0.1")
        return self.start_server(**kw)

    def admin(self, server: harness.ServerHandle, *, host: str | None = None) -> http_raw.AdminApi:
        return admin_api(server, host=host)

    def raw_login(
        self, server: harness.ServerHandle, username: str = ADMIN_USER,
        password: str = ADMIN_PASSWORD, **kw: Any,
    ) -> http_raw.HttpResponse:
        return login_raw(server, username, password, **kw)

    # -- error envelopes -----------------------------------------------------
    def assert_error(self, resp: http_raw.HttpResponse, status: int, code: str) -> dict:
        """Assert HTTP status + JSON error envelope (message, code) with JSON content type."""
        self.assertStatus(resp, status)
        ctype = resp.content_type.lower()
        self.assertTrue(ctype.startswith("application/json"), f"error response must be JSON, got Content-Type={resp.content_type!r}, body={resp.text()[:300]!r}")
        self.assertIn("charset=utf-8", ctype, f"JSON content type must declare utf-8: {resp.content_type!r}")
        body = resp.json()
        self.assertIsInstance(body, dict, f"error envelope must be a JSON object, got {type(body).__name__}")
        err = body.get("error")
        self.assertIsInstance(err, dict, f"missing error envelope: {body!r}")
        self.assertEqual(err.get("code"), code, f"expected error.code={code!r}, got {err.get('code')!r} in {body!r}")
        self.assertIsInstance(err.get("message"), str, f"error.message must be a string: {err!r}")
        self.assertTrue(err.get("message"), "error.message must not be empty")
        return body

    def assert_rfc3339(self, value: Any, what: str = "timestamp") -> datetime:
        self.assertTrue(is_rfc3339_z(value), f"{what} must be UTC RFC3339 with 3-digit millis + Z, got {value!r}")
        return parse_ts(value)

    def assert_near_now(self, value: Any, tolerance: float = 3.0, what: str = "timestamp") -> datetime:
        parsed = self.assert_rfc3339(value, what)
        delta = abs(seconds_between(parsed, utcnow()))
        self.assertLessEqual(delta, tolerance, f"{what}={value} deviates {delta:.2f}s from local UTC clock (> {tolerance}s)")
        return parsed

    # -- bans ----------------------------------------------------------------
    def read_bans_file(self, server: harness.ServerHandle) -> dict:
        path = server.path("bans.json")
        self.assertTrue(path.is_file(), f"bans.json must exist at fixed path {path}")
        data = json.loads(path.read_text(encoding="utf-8"))
        self.assertIsInstance(data, dict, "bans.json must be a JSON object")
        return data

    def bans_api(self, api: http_raw.AdminApi) -> dict:
        resp = api.get("/api/bans")
        self.assertStatus(resp, 200, "GET /api/bans")
        data = resp.json()
        self.assertIsInstance(data.get("records"), list, f"/api/bans must contain records[]: {data!r}")
        self.assertIn("lastLoadedAt", data, f"/api/bans missing lastLoadedAt: {data!r}")
        return data

    def ban_record(self, server: harness.ServerHandle, ip: str = "127.0.0.1") -> dict | None:
        for rec in self.read_bans_file(server).get("records", []):
            if rec.get("ip") == ip:
                return rec
        return None

    def api_ban_record(self, api: http_raw.AdminApi, ip: str = "127.0.0.1") -> dict | None:
        for rec in self.bans_api(api).get("records", []):
            if rec.get("ip") == ip:
                return rec
        return None

    def wait_bans_api(
        self, api: http_raw.AdminApi, predicate: Callable[[dict], Any], *, timeout: float = 4.5,
        what: str = "bans API condition",
    ) -> dict:
        """Poll ``GET /api/bans`` until ``predicate(data)`` is truthy (bounded)."""
        def probe() -> dict | None:
            data = self.bans_api(api)
            return data if predicate(data) else None

        ok, last = harness.poll_until(probe, timeout=timeout, interval=0.1)
        if not ok:
            raise AssertionError(f"timed out after {timeout}s waiting for {what}; last={last!r}")
        return last

    def external_bans(
        self, server: harness.ServerHandle, records: Iterable[dict], *, updated_at: str | None = None,
    ) -> dict:
        """Atomically replace ``bans.json`` from outside (hot-reload contract)."""
        return harness.write_bans_atomic(server.path("bans.json"), records, updated_at=updated_at)

    def ban_table(self, api: http_raw.AdminApi) -> dict:
        """Return ``{ip: record}`` from ``GET /api/bans``."""
        return {rec["ip"]: rec for rec in self.bans_api(api)["records"]}

    # -- audit ---------------------------------------------------------------
    def max_audit_id(self, api: http_raw.AdminApi) -> int:
        items = api.audit(limit=500)
        return max((int(it["id"]) for it in items), default=0)

    def audit_since(self, api: http_raw.AdminApi, since_id: int = 0, *, action: str | None = None) -> list[dict]:
        params: dict[str, Any] = {"limit": 500}
        if action:
            params["action"] = action
        items = api.audit(**params)
        return [it for it in items if int(it.get("id", 0)) > since_id]

    def wait_audit(
        self, api: http_raw.AdminApi, *, since_id: int = 0, action: str | None = None,
        predicate: Callable[[dict], Any] | None = None, timeout: float = 4.5, what: str = "audit event",
    ) -> dict:
        """Poll the audit API until at least one matching event with id > since_id exists."""
        def probe() -> dict | None:
            for item in self.audit_since(api, since_id, action=action):
                if predicate is None or predicate(item):
                    return item
            return None

        ok, last = harness.poll_until(probe, timeout=timeout, interval=0.1)
        if not ok:
            raise AssertionError(f"timed out after {timeout}s waiting for {what} (since_id={since_id}, action={action}); last={last!r}")
        return last

    def wait_audit_count(
        self, api: http_raw.AdminApi, count: int, *, since_id: int = 0, action: str | None = None,
        predicate: Callable[[dict], Any] | None = None, timeout: float = 4.5, what: str = "audit events",
    ) -> list[dict]:
        def probe() -> list[dict] | None:
            items = [it for it in self.audit_since(api, since_id, action=action) if predicate is None or predicate(it)]
            return items if len(items) >= count else None

        ok, last = harness.poll_until(probe, timeout=timeout, interval=0.1)
        if not ok:
            raise AssertionError(f"timed out after {timeout}s waiting for {count} {what}; last={last!r}")
        return last

    def assert_audit_item_shape(self, item: dict) -> None:
        """api-contract.md §4.10: id/ts/actor/sourceIp/action/target/result/detail."""
        for key in ("id", "ts", "actor", "sourceIp", "action", "target", "result", "detail"):
            self.assertIn(key, item, f"audit item missing {key!r}: {item!r}")
        self.assertIsInstance(item["id"], int, f"audit id must be an integer: {item!r}")
        self.assert_rfc3339(item["ts"], "audit.ts")
        for key in ("actor", "sourceIp", "action", "target", "result"):
            self.assertIsInstance(item[key], str, f"audit.{key} must be a string: {item!r}")
        self.assertIn(item["result"], ("success", "failure", "denied"), f"audit.result invalid: {item!r}")
        self.assertIsInstance(item["detail"], dict, f"audit.detail must be a JSON object: {item!r}")
        self.assertIn(item["action"], AUDIT_ACTIONS, f"unknown audit action {item['action']!r}")

    def assert_no_secret_leak(self, text: str, secrets_list: Iterable[str], surface: str) -> None:
        for secret in secrets_list:
            if secret:
                self.assertNotIn(secret, text, f"secret marker leaked on {surface}: {secret[:12]}…")

    # -- logs ----------------------------------------------------------------
    def logs_all(self, api: http_raw.AdminApi, **params: Any) -> list[dict]:
        params.setdefault("limit", 500)
        return api.logs(**params)

    def wait_logs(
        self, api: http_raw.AdminApi, predicate: Callable[[list[dict]], Any], *, timeout: float = 4.5,
        what: str = "log condition", **params: Any,
    ) -> list[dict]:
        params.setdefault("limit", 500)

        def probe() -> list[dict] | None:
            items = api.logs(**params)
            return items if predicate(items) else None

        ok, last = harness.poll_until(probe, timeout=timeout, interval=0.15)
        if not ok:
            raise AssertionError(f"timed out after {timeout}s waiting for {what}; last={str(last)[:400]!r}")
        return last

    def assert_log_item_shape(self, item: dict, *, check_module: bool = True) -> None:
        for key in ("ts", "level", "module", "message"):
            self.assertIn(key, item, f"log item missing {key!r}: {item!r}")
        self.assert_rfc3339(item["ts"], "log.ts")
        self.assertIn(item["level"], ("trace", "debug", "info", "warn", "error"), f"invalid log level: {item!r}")
        if check_module:
            self.assertIn(item["module"], LOG_MODULES, f"unknown log module {item['module']!r}: {item!r}")
        else:
            self.assertIsInstance(item["module"], str)
            self.assertTrue(item["module"], f"log module must be non-empty: {item!r}")
        self.assertIsInstance(item["message"], str, f"log message must be string: {item!r}")
        for optional in ("instanceId", "requestId", "clientId"):
            if item.get(optional) is not None:
                self.assertIsInstance(item[optional], str, f"log.{optional} must be string/null: {item!r}")

    # -- instances / clients -------------------------------------------------
    def get_instance(self, api: http_raw.AdminApi, inst_id: str) -> dict:
        resp = api.get(f"/api/instances/{inst_id}")
        self.assertStatus(resp, 200, f"GET /api/instances/{inst_id}")
        return resp.json()

    def assert_instance_shape(self, inst: dict) -> None:
        """api-contract.md §4.4 / config.md §4.2: all fields always present with right types."""
        self.assertEqual(set(inst.keys()), INSTANCE_OBJECT_KEYS, f"instance object keys mismatch: {sorted(inst.keys())}")
        for key in ("id", "name", "targetScheme", "targetHost", "tunnelToken", "desiredState"):
            self.assertIsInstance(inst[key], str, f"instance.{key} must be string: {inst.get(key)!r}")
        self.assertRegex(inst["id"], _UUID_RE, f"instance.id must be UUID v4: {inst['id']!r}")
        self.assertIn(inst["desiredState"], ("stopped", "running"), f"instance.desiredState invalid: {inst['desiredState']!r}")
        self.assertIn(inst["targetScheme"], ("http", "https"))
        for key in ("proxyPort", "tunnelPort", "targetPort", "compressionLevel", "maxRequestBodyBytes",
                    "maxConcurrentRequests", "heartbeatIntervalSeconds", "targetConnectTimeoutMs",
                    "targetResponseHeaderTimeoutMs"):
            self.assertIsInstance(inst[key], int, f"instance.{key} must be integer: {inst.get(key)!r}")
            self.assertNotIsInstance(inst[key], bool, f"instance.{key} must not be boolean")
        self.assertIsInstance(inst["ipWhitelist"], list, "instance.ipWhitelist must be a list")
        for entry in inst["ipWhitelist"]:
            self.assertIsInstance(entry, str, "instance.ipWhitelist entries must be strings")
        self.assertIsInstance(inst["targetTlsInsecure"], bool, "instance.targetTlsInsecure must be boolean")
        self.assertRegex(inst["tunnelToken"], _B64URL43, "instance.tunnelToken must be 43-char base64url")
        status = inst["status"]
        self.assertIsInstance(status, dict, "instance.status must be an object")
        self.assertEqual(set(status.keys()), {"state", "since", "lastError", "connectedClients"}, f"status keys mismatch: {status!r}")
        self.assertIn(status["state"], ("stopped", "running", "starting", "stopping"), f"invalid state: {status['state']!r}")
        self.assert_rfc3339(status["since"], "instance.status.since")
        self.assertTrue(status["lastError"] is None or isinstance(status["lastError"], str), f"lastError must be null|string: {status!r}")
        self.assertIsInstance(status["connectedClients"], int, "connectedClients must be integer")
        self.assertGreaterEqual(status["connectedClients"], 0)
        for forbidden in ("password", "csrfToken", "session", "cookie"):
            self.assertNotIn(forbidden, inst, f"instance object must not expose {forbidden!r}")

    def wait_instance_state(
        self, api: http_raw.AdminApi, inst_id: str, state: str, *, timeout: float = 6.0,
        connected: int | None = None,
    ) -> dict:
        what = f"instance {inst_id} state=={state}" + ("" if connected is None else f" connectedClients=={connected}")

        def probe() -> dict | None:
            resp = api.get(f"/api/instances/{inst_id}")
            if resp.status != 200:
                return None
            data = resp.json()
            if data.get("status", {}).get("state") != state:
                return None
            if connected is not None and data["status"].get("connectedClients") != connected:
                return None
            return data

        ok, last = harness.poll_until(probe, timeout=timeout, interval=0.1)
        if not ok:
            raise AssertionError(f"timed out after {timeout}s waiting for {what}; last={str(last)[:400]!r}")
        return last

    def wait_connected(self, api: http_raw.AdminApi, inst_id: str, expected: int, *, timeout: float = 8.0) -> dict:
        return self.wait_instance_state(api, inst_id, "running", timeout=timeout, connected=expected)

    def start_stack(
        self, api: http_raw.AdminApi, *, name: str | None = None, target: Any = None,
        target_port: int | None = None, connect: bool = True, client_id: str | None = None,
        extra_instance: dict[str, Any] | None = None,
    ) -> dict:
        """Create + start an isolated HTTP mock-target / instance / (optional) client stack.

        Returns ``{"instance", "target", "proxy_port", "tunnel_port", "client"}``.  The target
        and client processes are registered with the case for automatic teardown.
        """
        if target is None and target_port is None:
            target = self.start_target()
        if target_port is None:
            self.assertIsNotNone(target, "a target or target_port is required")
            target_port = target.port
        name = name or unique("stack")
        proxy_port = self.ports.lease()
        tunnel_port = self.ports.lease()
        body_extra = dict(extra_instance or {})
        resp = create_instance(api, name, proxy_port, tunnel_port, int(target_port), **body_extra)
        if resp.status != 201:
            raise AssertionError(f"stack instance create failed: {resp!r} body={resp.text()[:400]!r}")
        inst = resp.json()
        start = api.post(f"/api/instances/{inst['id']}/start")
        if start.status != 200:
            raise AssertionError(f"stack instance start failed: {start!r} body={start.text()[:400]!r}")
        client = None
        if connect:
            client = self.connect_client(api, inst, client_id=client_id)
        return {
            "instance": api.get(f"/api/instances/{inst['id']}").json(), "target": target,
            "proxy_port": proxy_port, "tunnel_port": tunnel_port, "client": client,
        }

    def connect_client(
        self, api: http_raw.AdminApi, inst: dict, *, client_id: str | None = None,
        token: str | None = None, wait_connected: bool = True, log_level: str = "info",
    ) -> harness.ProcessHandle:
        """Start ``httpx-client`` against an instance tunnel port and wait for its registration."""
        harness.skip_if_missing_client(self.cfg)
        client_id = client_id or unique("cli")
        handle = self.start_client(
            server_port=inst["tunnelPort"], token=token or inst["tunnelToken"], insecure=True,
            client_id=client_id, log_level=log_level, label=f"client-{client_id}",
        )
        if wait_connected:
            ok, last = harness.poll_until(
                lambda: self.get_instance(api, inst["id"])["status"]["connectedClients"] >= 1,
                timeout=10.0, interval=0.1,
            )
            if not ok:
                raise AssertionError(
                    f"client {client_id} did not connect within 10s; state={last!r}; {handle.logs_text(3000)}"
                )
        return handle

    def stack_request(self, stack: dict, method: str, path: str, **kw: Any) -> http_raw.HttpResponse:
        """Send one HTTPS request to the stack's proxy port (caller asserts status/body)."""
        return http_raw.https_request(stack["proxy_port"], method, path, **kw)

    # -- artifacts -----------------------------------------------------------
    def save_json(self, name: str, payload: Any) -> Path:
        path = self.artifact_path(name)
        path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
        return path


# ---------------------------------------------------------------------------
# Small standalone helpers used by several suites
# ---------------------------------------------------------------------------

def wait_until_truthy(fn: Callable[[], Any], timeout: float = 5.0, interval: float = 0.1, what: str = "condition") -> Any:
    ok, last = harness.poll_until(fn, timeout=timeout, interval=interval)
    if not ok:
        raise AssertionError(f"timed out after {timeout}s waiting for {what}; last={last!r}")
    return last


def socket_refused_or_timeout(port: int, host: str = "127.0.0.1") -> bool:
    """True when nothing is listening: actively refused (Windows ~2s) — timeout is NOT accepted."""
    return harness.tcp_refused(host, port)


def total_from(records: Iterable[dict]) -> int:
    return sum(int(r.get("failedCount", 0)) for r in records)


def wrong_login_sequence(case: QaCase, server: harness.ServerHandle, count: int, *, password: str = "wrong-password-qa") -> list[http_raw.HttpResponse]:
    """Perform ``count`` consecutive bad logins from the server's default host (no retry)."""
    return [login_raw(server, ADMIN_USER, password) for _ in range(count)]


def assert_no_cors_headers(case: unittest.TestCase, resp: http_raw.HttpResponse, what: str = "") -> None:
    for name, _value in resp.headers:
        lname = name.lower()
        case.assertFalse(lname.startswith("access-control-"), f"{what}: unexpected CORS header {name}: {_value}")


def assert_security_headers(case: unittest.TestCase, resp: http_raw.HttpResponse, what: str = "") -> None:
    case.assertEqual((resp.header("x-content-type-options") or "").lower(), "nosniff", f"{what}: missing X-Content-Type-Options: nosniff")
    xfo = resp.header("x-frame-options")
    csp = resp.header("content-security-policy") or ""
    case.assertTrue((xfo or "").upper() == "DENY" or "frame-ancestors" in csp and "'none'" in csp,
                    f"{what}: missing X-Frame-Options: DENY (or CSP frame-ancestors 'none'); xfo={xfo!r} csp={csp!r}")
    case.assertEqual((resp.header("referrer-policy") or "").lower(), "no-referrer", f"{what}: missing Referrer-Policy: no-referrer")


def scan_text_for_secrets(case: unittest.TestCase, text: str, markers: Iterable[str], surface: str) -> None:
    hits = secret_scan.scan_bytes(text.encode("utf-8", "replace"), [m for m in markers if m])
    case.assertFalse(hits, f"secret marker(s) leaked on {surface}: {[h[:16] + '…' for h in hits]}")


def wait_for_file(path: Path, timeout: float = 8.0, what: str = "file") -> Path:
    ok, _ = harness.poll_until(lambda: path.is_file() and path.stat().st_size >= 0, timeout=timeout, interval=0.1)
    if not ok:
        raise AssertionError(f"timed out waiting for {what} at {path}")
    return path