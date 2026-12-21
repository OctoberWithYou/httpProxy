"""Docker / Compose availability probe with explicit, graded degradation.

The Windows-local harness is the primary acceptance environment.  Docker is an
*optional* additional capability for isolated-network system E2E: when Docker
is unavailable the Docker suites must record SKIPPED/BLOCKED(ENV) and must
never be counted as PASS.

Probe levels:
    READY                 docker CLI + daemon reachable + compose plugin usable
    CLI_MISSING           docker executable not found (PATH / HTTPX_DOCKER_BIN / typical paths)
    DAEMON_UNREACHABLE    CLI exists but cannot connect to the Docker engine
    PERMISSION_DENIED     engine reachable but access denied for this user
    COMPOSE_MISSING       docker works but `docker compose version` fails
    DAEMON_ERROR          other docker failure (captured in ``detail``)

CLI::

    python tests/common/docker_env.py            # human-readable probe
    python tests/common/docker_env.py --json     # machine-readable (exit 0 if READY else 3)

Execution convention (user requirement, 2026-12-20 22:55): Docker is driven ONLY
through non-interactive CLI commands running in the background (compose up -d /
down / ps / logs / exec -T).  This module never launches Docker Desktop GUI,
never opens a foreground window or interactive login, never edits PATH, and
locates docker.exe via HTTPX_DOCKER_BIN -> PATH -> typical install paths.
"""
from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
from dataclasses import asdict, dataclass, field
from datetime import datetime, timezone
from pathlib import Path


def _now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


@dataclass
class DockerStatus:
    available: bool
    level: str
    docker_bin: str | None = None
    docker_version: str | None = None
    compose_version: str | None = None
    detail: str = ""
    degradation_hint: str = ""
    probed_at: str = field(default_factory=_now)
    checked: list[str] = field(default_factory=list)

    def to_dict(self) -> dict:
        return asdict(self)

    def summary_line(self) -> str:
        state = "READY" if self.available else f"UNAVAILABLE[{self.level}]"
        extra = f" ({self.detail})" if self.detail else ""
        return f"docker={state}{extra}"


class DockerUnavailable(RuntimeError):
    def __init__(self, status: DockerStatus) -> None:
        self.status = status
        self.degradation_hint = status.degradation_hint
        super().__init__(
            f"Docker unavailable [{status.level}]: {status.detail}. {status.degradation_hint}"
        )


DEGRADATION_HINT = (
    "Docker suites are optional and additive; keep using the Windows-local harness "
    "(tests/e2e/*, tests/common/runner.py). Record Docker cases as SKIPPED/BLOCKED(ENV) "
    "in reports; never mark them PASS. Re-run once Docker Desktop/engine is installed "
    "and `docker version` + `docker compose version` succeed."
)

_TYPICAL_DOCKER_PATHS = (
    r"C:\Program Files\Docker\Docker\resources\bin\docker.exe",
    r"C:\ProgramData\DockerDesktop\version-bin\docker.exe",
    "/usr/bin/docker",
    "/usr/local/bin/docker",
    "/Applications/Docker.app/Contents/Resources/bin/docker",
)


def background_subprocess_kwargs() -> dict:
    """subprocess kwargs that keep Docker CLI work off the desktop (no console window, no stdin)."""
    return {
        "stdin": subprocess.DEVNULL,
        "creationflags": getattr(subprocess, "CREATE_NO_WINDOW", 0) if os.name == "nt" else 0,
    }


def find_docker(override: str | None = None) -> str | None:
    """Locate the docker CLI: explicit override > HTTPX_DOCKER_BIN > PATH > typical paths.

    PATH is only inspected, never modified; the Docker Desktop GUI is never started.
    """
    for candidate in (override, os.environ.get("HTTPX_DOCKER_BIN")):
        if candidate:
            p = Path(candidate)
            if p.is_file():
                return str(p)
            found = shutil.which(candidate)
            if found:
                return found
    found = shutil.which("docker")
    if found:
        return found
    for path in _TYPICAL_DOCKER_PATHS:
        if Path(path).is_file():
            return path
    return None


def _run(args: list[str], timeout: float = 15.0) -> tuple[int, str, str]:
    try:
        proc = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace",
                              timeout=timeout, **background_subprocess_kwargs())
        return proc.returncode, (proc.stdout or "").strip(), (proc.stderr or "").strip()
    except FileNotFoundError as exc:
        return 127, "", str(exc)
    except subprocess.TimeoutExpired:
        return 124, "", f"timed out after {timeout}s"
    except OSError as exc:
        return 126, "", str(exc)


def _classify_failure(stderr: str, stdout: str) -> tuple[str, str]:
    text = f"{stderr}\n{stdout}".lower()
    if any(k in text for k in ("permission denied", "access is denied", "access denied", "not authorised", "not authorized")):
        return "PERMISSION_DENIED", (stderr or stdout)[:400]
    if any(k in text for k in (
        "cannot connect to the docker daemon", "error during connect", "is the docker daemon running",
        "docker daemon is not running", "failed to connect to the docker api", "open //./pipe/docker_engine",
        "connection refused", "no such file or directory", "the system cannot find the file specified",
    )):
        return "DAEMON_UNREACHABLE", (stderr or stdout)[:400]
    return "DAEMON_ERROR", (stderr or stdout or "unknown docker error")[:400]


def probe_docker(docker_bin: str | None = None, *, timeout: float = 15.0, compose_timeout: float = 20.0) -> DockerStatus:
    """Probe Docker CLI, daemon reachability/permission and Compose v2 plugin."""
    checked: list[str] = []
    exe = find_docker(docker_bin)
    if not exe:
        checked.append("locate docker CLI: not found in PATH, HTTPX_DOCKER_BIN or typical install paths")
        return DockerStatus(
            available=False, level="CLI_MISSING", detail="docker executable not found",
            degradation_hint=DEGRADATION_HINT, checked=checked,
        )
    checked.append(f"docker CLI: {exe}")

    # `docker version --format ...` contacts the daemon for Server.Version.
    rc, out, err = _run([exe, "version", "--format", "{{.Client.Version}}|{{.Server.Version}}"], timeout=timeout)
    checked.append("docker version --format: rc=%d" % rc)
    if rc != 0:
        level, detail = _classify_failure(err, out)
        return DockerStatus(
            available=False, level=level, docker_bin=exe, detail=detail,
            degradation_hint=DEGRADATION_HINT, checked=checked,
        )
    client_ver, _, server_ver = out.partition("|")
    client_ver = client_ver.strip() or None
    server_ver = server_ver.strip() or None

    rc, out, err = _run([exe, "compose", "version"], timeout=compose_timeout)
    checked.append("docker compose version: rc=%d" % rc)
    if rc != 0:
        level, detail = _classify_failure(err, out)
        if level == "DAEMON_ERROR":
            level = "COMPOSE_MISSING" if ("unknown" in detail.lower() or "not a docker command" in detail.lower() or "compose" in detail.lower()) else level
        return DockerStatus(
            available=False, level=level, docker_bin=exe, docker_version=server_ver, detail=detail,
            degradation_hint=DEGRADATION_HINT + " Compose v2 plugin ('docker compose') is required.", checked=checked,
        )
    compose_ver = out.splitlines()[0].strip() if out else None

    # Final permission/daemon sanity check: list networks (read-only).
    rc, out, err = _run([exe, "network", "ls", "--format", "{{.Name}}"], timeout=timeout)
    checked.append("docker network ls: rc=%d" % rc)
    if rc != 0:
        level, detail = _classify_failure(err, out)
        return DockerStatus(
            available=False, level=level, docker_bin=exe, docker_version=server_ver,
            compose_version=compose_ver, detail=detail, degradation_hint=DEGRADATION_HINT, checked=checked,
        )
    return DockerStatus(
        available=True, level="READY", docker_bin=exe, docker_version=server_ver,
        compose_version=compose_ver, detail=f"client={client_ver} server={server_ver}",
        degradation_hint="", checked=checked,
    )


def require_docker(docker_bin: str | None = None) -> DockerStatus:
    status = probe_docker(docker_bin)
    if not status.available:
        raise DockerUnavailable(status)
    return status


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Probe Docker/Compose availability for isolated-network E2E")
    parser.add_argument("--json", action="store_true", help="print JSON status")
    parser.add_argument("--allow-degrade", action="store_true", help="always exit 0 (degraded runs are recorded, not passed)")
    args = parser.parse_args(argv)
    status = probe_docker()
    if args.json:
        print(json.dumps(status.to_dict(), ensure_ascii=True, indent=2))
    else:
        print(status.summary_line())
        if not status.available:
            print("DEGRADED: " + status.degradation_hint)
    if status.available:
        return 0
    return 0 if args.allow_degrade else 3


if __name__ == "__main__":
    sys.exit(main())
