"""Public harness: ports, polling, artifacts, real server/client processes, case base class.

Design rules (docs/test-plan.md sections 4.3, 8.0, 9):
  * Every test/case gets its own dataDir and dynamically leased ports.
  * Only ``httpx-server.exe`` / ``httpx-client.exe`` are started here; targets and
    network faults come from ``tests/fixtures`` (mock_target, tcp_relay).
  * Helpers never modify the system clock and never retry state-changing API calls.
  * When binaries are not built yet, helpers raise ``BinaryNotAvailable`` and
    ``skip_if_missing_*`` turns that into an explicit unittest skip (SKIP is
    never a PASS in acceptance reports).
"""
from __future__ import annotations

import hashlib
import json
import os
import platform
import secrets
import shutil
import signal
import socket
import ssl
import subprocess
import sys
import threading
import time
import unittest
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable, Iterable

from config import Config, DEFAULT_ADMIN_PASSWORD, DEFAULT_ADMIN_USER, load_config
import http_raw
from http_raw import AdminApi, HttpError, HttpResponse

WINDOWS = os.name == "nt"
PROXY_ENV_KEYS = ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "http_proxy", "https_proxy", "all_proxy", "no_proxy")
_CTRL_C_EVENT = 0
_CTRL_BREAK_EVENT = 1


# ---------------------------------------------------------------------------
# Exceptions
# ---------------------------------------------------------------------------

class HarnessError(Exception):
    """Generic harness misuse or environment failure."""


class BinaryNotAvailable(HarnessError):
    """The product binary (or web export) a test needs has not been built yet."""


class WaitTimeout(HarnessError):
    """A polled condition did not become true within its deadline."""

    def __init__(self, what: str, timeout: float, last: Any = None) -> None:
        self.what = what
        self.timeout = timeout
        self.last = last
        super().__init__(f"timed out after {timeout}s waiting for {what}; last={last!r}")


class ServerStartError(HarnessError):
    """The server process exited or never became healthy during startup."""

    def __init__(self, message: str, handle: "ServerHandle | None" = None) -> None:
        self.handle = handle
        super().__init__(message)


# ---------------------------------------------------------------------------
# Ports
# ---------------------------------------------------------------------------

_PORT_LOCK = threading.Lock()
_LEASED_PORTS: set[int] = set()


def free_port(host: str = "127.0.0.1") -> int:
    """Return an OS-assigned currently free TCP port on ``host``."""
    family = socket.AF_INET6 if ":" in host else socket.AF_INET
    with socket.socket(family, socket.SOCK_STREAM) as s:
        s.bind((host, 0))
        return int(s.getsockname()[1])


def free_dual_stack_port() -> int:
    """Return a port that can be bound on both 0.0.0.0 and [::] (IPV6_V6ONLY)."""
    for _ in range(100):
        with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as v4:
            v4.bind(("0.0.0.0", 0))
            port = int(v4.getsockname()[1])
            try:
                with socket.socket(socket.AF_INET6, socket.SOCK_STREAM) as v6:
                    v6.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
                    v6.bind(("::", port))
                    return port
            except OSError:
                continue
    raise HarnessError("could not find a dual-stack free TCP port")


def lease_port(dual: bool = False) -> int:
    """Allocate a free port not handed out earlier in this process."""
    with _PORT_LOCK:
        for _ in range(200):
            port = free_dual_stack_port() if dual else free_port()
            if port not in _LEASED_PORTS:
                _LEASED_PORTS.add(port)
                return port
    raise HarnessError("port allocator exhausted")


def release_port(port: int) -> None:
    with _PORT_LOCK:
        _LEASED_PORTS.discard(int(port))


class PortAllocator:
    """Process-local port bookkeeping (one instance per test case is fine)."""

    def __init__(self) -> None:
        self.used: set[int] = set()

    def lease(self, dual: bool = False) -> int:
        with _PORT_LOCK:
            for _ in range(200):
                port = free_dual_stack_port() if dual else free_port()
                if port not in _LEASED_PORTS and port not in self.used:
                    _LEASED_PORTS.add(port)
                    self.used.add(port)
                    return port
        raise HarnessError("port allocator exhausted")

    def reserve(self, port: int) -> int:
        with _PORT_LOCK:
            _LEASED_PORTS.add(int(port))
            self.used.add(int(port))
            return int(port)

    def release(self, port: int) -> None:
        with _PORT_LOCK:
            _LEASED_PORTS.discard(int(port))
            self.used.discard(int(port))


# ---------------------------------------------------------------------------
# Polling / socket helpers
# ---------------------------------------------------------------------------

def poll_until(
    fn: Callable[[], Any], timeout: float = 5.0, interval: float = 0.05,
    ignore_exceptions: tuple[type[BaseException], ...] = (OSError, ssl.SSLError, HttpError, ConnectionError, TimeoutError),
) -> tuple[bool, Any]:
    """Poll ``fn`` until truthy or timeout; returns ``(ok, last_value_or_exception)``."""
    deadline = time.monotonic() + timeout
    last: Any = None
    while True:
        try:
            last = fn()
            if last:
                return True, last
        except ignore_exceptions as exc:
            last = exc
        if time.monotonic() >= deadline:
            return False, last
        time.sleep(interval)


def wait_until(fn: Callable[[], Any], timeout: float = 5.0, interval: float = 0.05, what: str = "condition") -> Any:
    """Poll until truthy; return the truthy value or raise :class:`WaitTimeout`."""
    ok, last = poll_until(fn, timeout=timeout, interval=interval)
    if not ok:
        raise WaitTimeout(what, timeout, last)
    return last


def tcp_connectable(host: str, port: int, timeout: float = 0.5) -> bool:
    try:
        with socket.create_connection((host, int(port)), timeout=timeout):
            return True
    except OSError:
        return False


def tcp_refused(host: str, port: int, timeout: float = 4.0) -> bool:
    """True only when the TCP connect is actively refused (not timeout).

    Windows loopback reports ``ConnectionRefusedError`` only after its SYN
    retransmission (~2s), so callers must allow at least ~3s here.  A timeout
    is deliberately reported as False so "listener vanished" is not confused
    with "port silently drops packets".
    """
    try:
        with socket.create_connection((host, int(port)), timeout=timeout):
            return False
    except ConnectionRefusedError:
        return True
    except OSError:
        return False


def tls_handshake_ok(host: str, port: int, *, verify: bool = False, cafile: str | None = None, timeout: float = 1.5) -> bool:
    try:
        sock = http_raw.open_tls_socket(host, int(port), verify=verify, cafile=cafile, timeout=timeout)
        sock.close()
        return True
    except (OSError, ssl.SSLError, HttpError):
        return False


# ---------------------------------------------------------------------------
# Filesystem helpers
# ---------------------------------------------------------------------------

def rfc3339_now(dt: datetime | None = None) -> str:
    """UTC RFC3339 with millisecond precision and trailing ``Z``."""
    dt = dt or datetime.now(timezone.utc)
    return dt.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.") + f"{dt.microsecond // 1000:03d}Z"


def atomic_write_bytes(path: str | os.PathLike, data: bytes) -> None:
    """Write ``data`` to a sibling temp file, fsync, then atomically replace."""
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    tmp = target.with_name(f".{target.name}.tmp.{os.getpid()}.{secrets.token_hex(4)}")
    with open(tmp, "wb") as fh:
        fh.write(data)
        fh.flush()
        os.fsync(fh.fileno())
    os.replace(tmp, target)


def atomic_write_text(path: str | os.PathLike, text: str) -> None:
    atomic_write_bytes(path, text.encode("utf-8"))


def atomic_write_json(path: str | os.PathLike, obj: Any) -> None:
    atomic_write_bytes(path, (json.dumps(obj, ensure_ascii=False, indent=2) + "\n").encode("utf-8"))


def write_raw(path: str | os.PathLike, data: bytes) -> None:
    """Plain (non-atomic) write used to simulate editors / corrupted files."""
    target = Path(path)
    target.parent.mkdir(parents=True, exist_ok=True)
    with open(target, "wb") as fh:
        fh.write(data)


def read_json(path: str | os.PathLike) -> Any:
    return json.loads(Path(path).read_text(encoding="utf-8"))


def write_bans_atomic(
    path: str | os.PathLike, records: Iterable[dict], updated_at: str | None = None,
    version: int = 1, sort_by_ip: bool = True,
) -> dict:
    """Atomically write a canonical ``bans.json`` (same layout the server writes)."""
    recs = []
    for item in records:
        rec = {
            "ip": item["ip"],
            "failedCount": int(item["failedCount"]),
            "permanent": bool(item.get("permanent", False)),
            "bannedUntil": item.get("bannedUntil"),
            "updatedAt": item.get("updatedAt") or updated_at or rfc3339_now(),
        }
        recs.append(rec)
    if sort_by_ip:
        recs.sort(key=lambda r: r["ip"])
    doc = {"version": version, "updatedAt": updated_at or rfc3339_now(), "records": recs}
    atomic_write_text(path, json.dumps(doc, ensure_ascii=False, indent=2) + "\n")
    return doc


def sha256_file(path: str | os.PathLike) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def tail_text(path: str | os.PathLike, max_bytes: int = 4000) -> str:
    try:
        data = Path(path).read_bytes()
    except OSError:
        return ""
    return data[-max_bytes:].decode("utf-8", "replace")


def deny_write(path: str | os.PathLike) -> None:
    """Best-effort Windows ACL deny-write on a file/dir (fault injection).

    Uses ``icacls <path> /deny *S-1-1-0:(W)`` (Everyone SID, language neutral).
    Restore with :func:`allow_write`. Raises :class:`HarnessError` on failure so
    callers can record an explicit CONDITIONAL/SKIP instead of guessing.
    """
    if not WINDOWS:
        target = Path(path)
        mode = target.stat().st_mode
        target.chmod(mode & ~0o222)
        return
    result = subprocess.run(
        ["icacls", str(path), "/deny", "*S-1-1-0:(W)"], capture_output=True, text=True, timeout=20,
    )
    if result.returncode != 0:
        raise HarnessError(f"icacls deny-write failed for {path}: {result.stderr.strip() or result.stdout.strip()}")


def allow_write(path: str | os.PathLike) -> None:
    """Undo :func:`deny_write`."""
    if not WINDOWS:
        target = Path(path)
        target.chmod(target.stat().st_mode | 0o200)
        return
    result = subprocess.run(
        ["icacls", str(path), "/remove:d", "*S-1-1-0"], capture_output=True, text=True, timeout=20,
    )
    if result.returncode != 0:
        raise HarnessError(f"icacls allow-write failed for {path}: {result.stderr.strip() or result.stdout.strip()}")


# ---------------------------------------------------------------------------
# Environment / process helpers
# ---------------------------------------------------------------------------

def clean_env(extra: dict[str, str | None] | None = None) -> dict[str, str]:
    """Copy the current environment without proxy variables; apply ``extra`` (None deletes)."""
    env = dict(os.environ)
    for key in PROXY_ENV_KEYS:
        env.pop(key, None)
    for key, value in (extra or {}).items():
        if value is None:
            env.pop(key, None)
        else:
            env[key] = str(value)
    return env


def _safe_version(args: list[str], cwd: str | os.PathLike | None = None, timeout: float = 10.0) -> str | None:
    try:
        proc = subprocess.run(args, cwd=str(cwd) if cwd else None, capture_output=True, text=True, timeout=timeout)
        out = (proc.stdout or proc.stderr or "").strip().splitlines()
        return out[0].strip() if out else None
    except Exception:
        return None


def cargo_version(cfg: Config | None = None) -> str | None:
    """Best-effort cargo version through the project wrapper (never raises)."""
    cfg = cfg or load_config()
    if WINDOWS and cfg.cargo_ps1.is_file():
        return _safe_version(
            ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(cfg.cargo_ps1), "--version"],
            cwd=cfg.new_root, timeout=25.0,
        )
    return _safe_version(["cargo", "--version"])


def rustc_version() -> str | None:
    exe = shutil.which("rustc")
    if exe:
        return _safe_version([exe, "--version"])
    fixed = Path(r"D:\user\application\.cargo\bin\rustc.exe")
    if fixed.is_file():
        return _safe_version([str(fixed), "--version"])
    return None


def collect_env_info(cfg: Config | None = None) -> dict:
    """Collect toolchain/OS facts plus the Docker probe (best effort, never raises)."""
    cfg = cfg or load_config()
    info: dict[str, Any] = {
        "capturedAt": rfc3339_now(),
        "platform": platform.platform(),
        "os": f"{platform.system()} {platform.release()} ({platform.version()})",
        "machine": platform.machine(),
        "cpuCount": os.cpu_count(),
        "python": sys.version.split()[0],
        "pythonExecutable": sys.executable,
        "node": _safe_version(["node", "--version"]),
        "npm": _safe_version(["npm", "--version"]),
        "cargo": cargo_version(cfg),
        "rustc": rustc_version(),
        "git": _safe_version(["git", "--version"]),
        "curl": _safe_version(["curl.exe", "--version"]) or _safe_version(["curl", "--version"]),
        "config": cfg.to_dict(),
        "serverBinaryPresent": cfg.server_available,
        "clientBinaryPresent": cfg.client_available,
        "webOutPresent": cfg.web_available,
    }
    try:
        from docker_env import probe_docker

        info["docker"] = probe_docker(cfg.docker_bin or None).to_dict()
    except Exception as exc:  # diagnostics only
        info["docker"] = {"available": False, "level": "PROBE_ERROR", "detail": str(exc)}
    return info


def directory_manifest(root: str | os.PathLike, max_files: int = 5000) -> dict:
    """SHA-256 manifest ``{relative_path: sha256}`` plus a stable aggregate digest."""
    base = Path(root)
    files: dict[str, str] = {}
    if not base.exists():
        return {"exists": False, "count": 0, "aggregateSha256": None, "files": {}}
    for path in sorted(p for p in base.rglob("*") if p.is_file()):
        if len(files) >= max_files:
            break
        rel = path.relative_to(base).as_posix()
        files[rel] = sha256_file(path)
    aggregate = hashlib.sha256(
        "".join(f"{k}:{v}\n" for k, v in sorted(files.items())).encode("utf-8")
    ).hexdigest()
    return {"exists": True, "count": len(files), "aggregateSha256": aggregate, "files": files}


def git_head(repo: str | os.PathLike) -> str | None:
    try:
        proc = subprocess.run(["git", "-C", str(repo), "rev-parse", "HEAD"], capture_output=True, text=True, timeout=10)
        return proc.stdout.strip() or None if proc.returncode == 0 else None
    except Exception:
        return None


def build_fingerprint(cfg: Config | None = None, run_dir: str | os.PathLike | None = None) -> dict:
    """Fingerprint binaries + web export + environment; optionally write build.json."""
    cfg = cfg or load_config()
    out = cfg.run_dir if run_dir is None else Path(run_dir)
    out.mkdir(parents=True, exist_ok=True)
    web = directory_manifest(cfg.web_out)
    fingerprint = {
        "capturedAt": rfc3339_now(),
        "runId": cfg.run_id,
        "newRoot": str(cfg.new_root),
        "gitHead": git_head(cfg.new_root),
        "server": {
            "path": str(cfg.server_bin), "present": cfg.server_available,
            "sha256": sha256_file(cfg.server_bin) if cfg.server_available else None,
            "size": cfg.server_bin.stat().st_size if cfg.server_available else None,
        },
        "client": {
            "path": str(cfg.client_bin), "present": cfg.client_available,
            "sha256": sha256_file(cfg.client_bin) if cfg.client_available else None,
            "size": cfg.client_bin.stat().st_size if cfg.client_available else None,
        },
        "webOut": {
            "path": str(cfg.web_out), "exists": web["exists"], "count": web["count"],
            "aggregateSha256": web["aggregateSha256"],
        },
        "env": collect_env_info(cfg),
    }
    atomic_write_json(out / "build.json", fingerprint)
    return fingerprint


def run_command(args: list[str], *, cwd: str | os.PathLike | None = None, env: dict | None = None,
                timeout: float | None = None) -> subprocess.CompletedProcess:
    """Run a command (captured text output); does not raise on non-zero exit."""
    return subprocess.run(
        [str(a) for a in args], cwd=str(cwd) if cwd else None, env=env, capture_output=True,
        text=True, encoding="utf-8", errors="replace", timeout=timeout,
    )


def send_console_ctrl(pid: int, event: str = "break") -> bool:
    """Send CTRL_BREAK_EVENT/CTRL_C_EVENT to a new process group (Windows only)."""
    if not WINDOWS:
        try:
            os.kill(pid, signal.SIGTERM)
            return True
        except OSError:
            return False
    try:
        import ctypes

        kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
        sig = _CTRL_BREAK_EVENT if event == "break" else _CTRL_C_EVENT
        ok = bool(kernel32.GenerateConsoleCtrlEvent(sig, int(pid)))
        return ok
    except Exception:
        return False


def kill_pid_tree(pid: int) -> None:
    """Force-kill a process tree (taskkill /F /T on Windows, SIGKILL elsewhere)."""
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/T", "/PID", str(int(pid))], capture_output=True, timeout=20)
    else:  # pragma: no cover - Windows is the acceptance platform
        try:
            os.kill(int(pid), signal.SIGKILL)
        except OSError:
            pass


# ---------------------------------------------------------------------------
# Process handles
# ---------------------------------------------------------------------------

class ProcessHandle:
    """A started child process with log files, forced kill and graceful stop."""

    def __init__(self, proc: subprocess.Popen, args: list[str], stdout_path: Path, stderr_path: Path, *, label: str = "") -> None:
        self.proc = proc
        self.args = [str(a) for a in args]
        self.stdout_path = Path(stdout_path)
        self.stderr_path = Path(stderr_path)
        self.label = label or Path(self.args[0]).stem
        self.started_at = time.time()

    @property
    def pid(self) -> int:
        return int(self.proc.pid)

    @property
    def returncode(self) -> int | None:
        return self.proc.returncode

    def poll(self) -> int | None:
        return self.proc.poll()

    def is_running(self) -> bool:
        return self.proc.poll() is None

    def wait(self, timeout: float | None = None) -> int | None:
        try:
            return self.proc.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            return None

    def stdout_text(self, max_bytes: int = 20000) -> str:
        return tail_text(self.stdout_path, max_bytes)

    def stderr_text(self, max_bytes: int = 20000) -> str:
        return tail_text(self.stderr_path, max_bytes)

    def logs_text(self, max_bytes: int = 20000) -> str:
        return f"--- stdout ({self.stdout_path}) ---\n{self.stdout_text(max_bytes)}\n--- stderr ---\n{self.stderr_text(max_bytes)}"

    def stop_graceful(self, timeout: float = 5.0, event: str = "break") -> int | None:
        """Send the console control event; force-kill on timeout. Returns exit code or None."""
        if not self.is_running():
            return self.poll()
        send_console_ctrl(self.pid, event)
        rc = self.wait(timeout=timeout)
        if rc is None:
            self.kill_tree()
            rc = self.wait(timeout=5.0)
        return rc

    def kill_tree(self) -> int | None:
        if self.is_running():
            kill_pid_tree(self.pid)
        return self.wait(timeout=5.0)

    # alias used in test-plan pseudocode
    kill = kill_tree

    def __repr__(self) -> str:
        state = "running" if self.is_running() else f"exit={self.poll()}"
        return f"<{type(self).__name__} {self.label} pid={self.pid} {state}>"


class ServerHandle(ProcessHandle):
    """Started ``httpx-server`` process plus its connection coordinates."""

    def __init__(self, proc: subprocess.Popen, args: list[str], stdout_path: Path, stderr_path: Path, *,
                 admin_port: int, admin_host: str, data_dir: Path, static_dir: Path | None,
                 run_dir: Path, label: str = "server") -> None:
        super().__init__(proc, args, stdout_path, stderr_path, label=label)
        self.admin_port = int(admin_port)
        self.admin_host = admin_host
        self.data_dir = Path(data_dir)
        self.static_dir = Path(static_dir) if static_dir else None
        self.run_dir = Path(run_dir)

    # -- HTTP helpers --------------------------------------------------------
    def new_api(self, *, host: str | None = None, login: bool = False, password: str = DEFAULT_ADMIN_PASSWORD,
                username: str = DEFAULT_ADMIN_USER, **kw) -> AdminApi:
        api = AdminApi(self.admin_port, host=host or self.admin_host, **kw)
        if login:
            api.login_ok(username=username, password=password)
        return api

    def health(self, timeout: float = 3.0):
        return http_raw.https_get(self.admin_port, "/api/health", host=self.admin_host, timeout=timeout)

    def base_url(self, host: str | None = None) -> str:
        h = host or self.admin_host
        if ":" in h and not h.startswith("["):
            h = f"[{h}]"
        return f"https://{h}:{self.admin_port}"

    # -- convenience file paths ---------------------------------------------
    def path(self, *parts: str) -> Path:
        return self.data_dir.joinpath(*parts)

    def stop_self(self, timeout: float = 10.0) -> int | None:
        return self.stop_graceful(timeout=timeout)


def _tail_or_none(path: Path) -> str:
    return tail_text(path, 2000) or "(empty)"


def start_server(
    *,
    data_dir: str | os.PathLike | None = None,
    run_dir: str | os.PathLike | None = None,
    admin_port: int | None = None,
    admin_bind: str | None = "127.0.0.1",
    static_dir: str | os.PathLike | None = None,
    use_default_admin_port: bool = False,
    use_default_bind: bool = False,
    use_default_static: bool = False,
    extra_args: Iterable[str] | None = None,
    env: dict[str, str | None] | None = None,
    cwd: str | os.PathLike | None = None,
    wait_ready: bool = True,
    health_timeout: float = 10.0,
    label: str = "server",
    allocator: PortAllocator | None = None,
    cfg: Config | None = None,
    extra_env: dict[str, str | None] | None = None,
) -> ServerHandle:
    """Start the real ``httpx-server`` binary against an isolated dataDir/ports.

    Defaults: lease ``admin_port``, bind ``127.0.0.1``, pass ``--static-dir`` with
    the configured web export path (a missing directory is tolerated by the
    product).  For wildcard dual-stack tests pass ``admin_bind=None`` (or
    ``use_default_bind=True``) to omit ``--admin-bind``; for the default-view
    test pass ``use_default_admin_port=True`` (no ``--admin-port`` override).
    """
    cfg = cfg or load_config()
    if not cfg.server_available:
        raise BinaryNotAvailable(
            f"server binary not found at {cfg.server_bin}; build it with "
            f"'powershell -NoProfile -ExecutionPolicy Bypass -File scripts\\cargo.ps1 build --release --locked'"
        )
    run_dir_path = Path(run_dir) if run_dir is not None else cfg.run_dir
    run_dir_path.mkdir(parents=True, exist_ok=True)
    data_path = Path(data_dir) if data_dir is not None else run_dir_path / f"{label}-data"
    if data_dir is None and data_path.exists():
        data_path = run_dir_path / f"{label}-data-{secrets.token_hex(3)}"

    if use_default_admin_port:
        port = int(cfg.default_admin_port)
    elif admin_port is not None:
        port = int(admin_port)
    else:
        port = allocator.lease() if allocator is not None else lease_port()

    args: list[str] = [str(cfg.server_bin), "--data-dir", str(data_path)]
    if not use_default_admin_port:
        args += ["--admin-port", str(port)]
    bind = None if use_default_bind else admin_bind
    if bind is not None:
        args += ["--admin-bind", str(bind)]
    static_path: Path | None = None
    if not use_default_static:
        static_path = Path(static_dir) if static_dir is not None else cfg.web_out
        args += ["--static-dir", str(static_path)]
    args += [str(a) for a in (extra_args or [])]

    stdout_path = run_dir_path / f"{label}.stdout.log"
    stderr_path = run_dir_path / f"{label}.stderr.log"
    merged_env = clean_env()
    merged_env.update(extra_env or {})
    merged_env.update(env or {})
    creationflags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) if WINDOWS else 0
    with open(stdout_path, "wb") as out_fh, open(stderr_path, "wb") as err_fh:
        proc = subprocess.Popen(
            args, cwd=str(cwd or cfg.new_root), env=merged_env, stdout=out_fh, stderr=err_fh,
            stdin=subprocess.DEVNULL, creationflags=creationflags,
        )
    health_host = "::1" if bind == "::" else "127.0.0.1"
    handle = ServerHandle(
        proc, args, stdout_path, stderr_path, admin_port=port, admin_host=health_host,
        data_dir=data_path, static_dir=static_path, run_dir=run_dir_path, label=label,
    )
    if wait_ready:
        deadline = time.monotonic() + health_timeout
        last_err: Any = None
        while time.monotonic() < deadline:
            if proc.poll() is not None:
                # If the caller intentionally passed a conflicting/missing config, surface it as a normal exit.
                raise ServerStartError(
                    f"server exited early with code {proc.returncode} during startup\n"
                    f"cmd: {' '.join(args)}\n{handle.logs_text(3000)}", handle,
                )
            try:
                resp = http_raw.https_get(port, "/api/health", host=health_host, timeout=1.5)
                if resp.status == 200:
                    return handle
                last_err = f"health status {resp.status}"
            except Exception as exc:  # not ready yet
                last_err = exc
            time.sleep(0.1)
        # timeout: leave the process running so callers can inspect it, but raise
        raise ServerStartError(
            f"server did not become healthy within {health_timeout}s (last error: {last_err})\n"
            f"cmd: {' '.join(args)}\n{handle.logs_text(3000)}", handle,
        )
    return handle


def start_client(
    *,
    server_port: int,
    token: str | None = None,
    server_host: str = "127.0.0.1",
    client_id: str | None = None,
    log_level: str = "info",
    tls_ca: str | os.PathLike | None = None,
    insecure: bool = False,
    env_token: bool = False,
    extra_args: Iterable[str] | None = None,
    env: dict[str, str | None] | None = None,
    run_dir: str | os.PathLike | None = None,
    label: str | None = None,
    cfg: Config | None = None,
) -> ProcessHandle:
    """Start the real ``httpx-client`` binary (no GUI, no target parameters).

    ``token`` is passed via ``--token`` unless ``env_token=True``, which uses
    ``HTTPPROXY_TUNNEL_TOKEN`` (the README-recommended production form).
    """
    cfg = cfg or load_config()
    if not cfg.client_available:
        raise BinaryNotAvailable(
            f"client binary not found at {cfg.client_bin}; build it with "
            f"'scripts\\cargo.ps1 build --release --locked'"
        )
    run_dir_path = Path(run_dir) if run_dir is not None else cfg.run_dir
    run_dir_path.mkdir(parents=True, exist_ok=True)
    client_label = label or f"client-{client_id or secrets.token_hex(2)}"
    args: list[str] = [
        str(cfg.client_bin), "--server-host", str(server_host), "--server-port", str(int(server_port)),
        "--log-level", str(log_level),
    ]
    if client_id:
        args += ["--client-id", str(client_id)]
    if tls_ca:
        args += ["--tls-ca", str(tls_ca)]
    if insecure:
        args += ["--insecure"]
    merged_env = clean_env()
    if token and env_token:
        merged_env["HTTPPROXY_TUNNEL_TOKEN"] = token
    elif token:
        args += ["--token", token]
    merged_env.update(extra_env_for_client(env))
    args += [str(a) for a in (extra_args or [])]
    stdout_path = run_dir_path / f"{client_label}.stdout.log"
    stderr_path = run_dir_path / f"{client_label}.stderr.log"
    creationflags = getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0) if WINDOWS else 0
    with open(stdout_path, "wb") as out_fh, open(stderr_path, "wb") as err_fh:
        proc = subprocess.Popen(
            args, cwd=str(cfg.new_root), env=merged_env, stdout=out_fh, stderr=err_fh,
            stdin=subprocess.DEVNULL, creationflags=creationflags,
        )
    return ProcessHandle(proc, args, stdout_path, stderr_path, label=client_label)


def extra_env_for_client(env: dict[str, str | None] | None) -> dict[str, str]:
    return {k: str(v) for k, v in (env or {}).items() if v is not None}


# ---------------------------------------------------------------------------
# Metrics stabilization helper
# ---------------------------------------------------------------------------

def quiesce(api: AdminApi, timeout: float = 30.0, interval: float = 0.2, stable_periods: int = 2) -> dict:
    """Poll the snapshot until ``stable_periods`` consecutive periods show identical totals.

    Returns the latest full snapshot.  Uses the server's own ``ts`` period
    boundaries, so it works for any ``metricsIntervalSeconds`` >= 1.
    """
    deadline = time.monotonic() + timeout
    last_totals: dict | None = None
    prev_ts: int | None = None
    stable = 0
    while time.monotonic() < deadline:
        snap = api.snapshot()
        if not snap.get("enabled", False):
            raise HarnessError("metrics are disabled; cannot quiesce (enable metricsEnabled first)")
        ts = snap.get("ts")
        if prev_ts is not None and ts != prev_ts:
            if last_totals is not None and snap.get("totals") == last_totals:
                stable += 1
                if stable >= stable_periods:
                    return api.snapshot()
            else:
                stable = 0
        prev_ts = ts
        last_totals = snap.get("totals")
        time.sleep(interval)
    raise WaitTimeout(f"metrics to become quiet ({stable_periods} stable periods)", timeout, last_totals)


# ---------------------------------------------------------------------------
# Binary guards for tests
# ---------------------------------------------------------------------------

def skip_if_missing_server(cfg: Config | None = None) -> None:
    cfg = cfg or load_config()
    if not cfg.server_available:
        raise unittest.SkipTest(f"SKIP(env): server binary missing at {cfg.server_bin}")


def skip_if_missing_client(cfg: Config | None = None) -> None:
    cfg = cfg or load_config()
    if not cfg.client_available:
        raise unittest.SkipTest(f"SKIP(env): client binary missing at {cfg.client_bin}")


# ---------------------------------------------------------------------------
# unittest base class used by QA suites
# ---------------------------------------------------------------------------

class HarnessCase(unittest.TestCase):
    """Convenience base class: isolated artifacts dir, port allocator, auto cleanup.

    Subclass it and use ``self.start_server(...)``, ``self.start_client(...)``,
    ``self.start_target(...)`` and ``self.api_for(server)``.  Started processes
    and fixtures are force-stopped in ``tearDown`` even when assertions fail.
    """

    RUN_ID: str | None = None
    TC_ID: str | None = None
    REQUIREMENTS: tuple[str, ...] = ()

    def setUp(self) -> None:
        super().setUp()
        self.cfg = load_config(run_id=self.RUN_ID)
        self.cfg.ensure_run_dir()
        self.test_name = self.id().split(".")[-1]
        self.run_dir = self.cfg.run_dir / self.test_name
        self.run_dir.mkdir(parents=True, exist_ok=True)
        self.ports = PortAllocator()
        # NOTE: do not call this ``_cleanups`` - that name is unittest.TestCase's
        # internal addCleanup stack (tuples), and overwriting it breaks teardown.
        self._fixture_cleanups: list[Any] = []

    def tearDown(self) -> None:
        for item in reversed(self._fixture_cleanups):
            try:
                if isinstance(item, ProcessHandle):
                    if item.is_running():
                        item.kill_tree()
                elif hasattr(item, "stop"):
                    item.stop()
            except Exception:
                # Best-effort teardown: keep stopping the remaining fixtures and never mask the
                # original assertion failure with a cleanup error (the process registry is still
                # inspected by callers/artifacts when a kill fails).
                pass
        super().tearDown()

    # -- fixture starters ----------------------------------------------------
    def start_server(self, **kw) -> ServerHandle:
        kw.setdefault("run_dir", self.run_dir)
        kw.setdefault("cfg", self.cfg)
        kw.setdefault("allocator", self.ports)
        handle = start_server(**kw)
        self._fixture_cleanups.append(handle)
        return handle

    def start_client(self, **kw) -> ProcessHandle:
        kw.setdefault("run_dir", self.run_dir)
        kw.setdefault("cfg", self.cfg)
        handle = start_client(**kw)
        self._fixture_cleanups.append(handle)
        return handle

    def start_target(self, **kw):
        """Start a shared :class:`tests.fixtures.mock_target.MockTarget`."""
        from mock_target import MockTarget

        target = MockTarget(**kw)
        target.start()
        self._fixture_cleanups.append(target)
        return target

    def api_for(self, server: ServerHandle, *, login: bool = True, **kw) -> AdminApi:
        return server.new_api(login=login, **kw)

    # -- assertion shortcuts -------------------------------------------------
    def assertStatus(self, resp: HttpResponse, expected: int, msg: str = "") -> None:
        if resp.status != expected:
            self.fail(f"{msg + ': ' if msg else ''}expected HTTP {expected}, got {resp!r} body={resp.text()[:500]!r}")

    def assertErrorEnvelope(self, resp: HttpResponse, status: int, code: str) -> None:
        self.assertStatus(resp, status)
        body = resp.json()
        self.assertIsInstance(body.get("error"), dict, f"missing error envelope: {body!r}")
        self.assertEqual(body["error"].get("code"), code, f"unexpected error code in {body!r}")

    def artifact_path(self, *parts: str) -> Path:
        path = self.run_dir.joinpath(*parts)
        path.parent.mkdir(parents=True, exist_ok=True)
        return path
