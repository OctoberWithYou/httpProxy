"""Docker isolated-network E2E orchestrator (optional enhancement; Windows-local suites stay primary).

What it does when Docker is READY:
  * builds/pulls the Rust image (httpx-server + httpx-client) and stdlib tools image
  * brings up the five-network topology in tests/fixtures/docker/docker-compose.yml
  * drives the system through `docker compose exec` probes (no host port publishing)
  * runs scenarios: cross-network reachability, multi-client, disconnect/reconnect,
    login-ban isolation per source IP
  * always collects per-service logs / compose ps / transcript into the run artifacts
  * tears the project down (`down -v --remove-orphans`) unless --keep is given

When Docker is NOT available (CLI missing / daemon unreachable / permission denied /
compose missing):
  * --probe / --plan still work offline (exit 0 for --plan; --probe exits 3)
  * running scenarios writes docker-results.json with every case marked SKIP
    (NEVER PASS), prints a degradation notice and exits 3 (or 0 with --allow-degrade)

Scenarios (see docs/test-plan.md section 4.10):
  DOCKER-01 cross       real cross-subnet path caller -> server proxy -> tunnel -> client -> target;
                        server is not attached to target_net; direct caller -> target TCP must fail
  DOCKER-02 disconnect  stop both clients -> connectedClients 0, instance still running, proxy 503
                        NO_CLIENT_CONNECTED -> start a client -> 200 again, instance `since` unchanged
  DOCKER-03 multi       both clients online, non-idempotent /count requests all unique; stop one
                        client -> the other keeps serving; restart -> both online again
  DOCKER-04 ban         admin-a (172.30.11.21) gets 401x4 + 429 on 5th failure; admin-b
                        (172.30.12.21) still logs in 200; bans list contains only admin-a's IP at
                        failedCount=5; data-plane proxy request still succeeds while admin-a banned

Usage::
    python tests/acceptance/docker_e2e.py --probe
    python tests/acceptance/docker_e2e.py --plan --run-id <id>
    python tests/acceptance/docker_e2e.py --scenario all --run-id <id> [--keep] [--allow-degrade]

Background / non-interactive convention (user requirement 2026-12-20 22:55):
  * only non-interactive CLI is used: `docker compose up -d --build`, `down -v --remove-orphans`,
    `ps`, `logs --no-color`, `exec -T ...` - all with stdin=DEVNULL and CREATE_NO_WINDOW on Windows
    so no console window / foreground UI / interactive login is ever shown;
  * Docker Desktop GUI is never started or touched; PATH is not modified (docker.exe is located
    via HTTPX_DOCKER_BIN / typical install path, see tests/common/docker_env.py);
  * containers, networks and temporary files (token `.env`) created by this script are cleaned
    automatically in `finally`; a post-cleanup check verifies no project containers/networks remain
    (the only exception is explicit `--keep` for debugging, which prints the manual cleanup command).
"""
from __future__ import annotations

import argparse
import json
import os
import re
import secrets
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parent
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)
from config import DEFAULT_ADMIN_PASSWORD, DEFAULT_ADMIN_USER, load_config  # noqa: E402
from docker_env import DEGRADATION_HINT, DockerStatus, background_subprocess_kwargs, probe_docker  # noqa: E402

COMPOSE_REL = Path("tests/fixtures/docker/docker-compose.yml")
RUN_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$")
ADMIN_A_IP = "172.30.11.21"
ADMIN_B_IP = "172.30.12.21"
SERVER_ADMIN = "https://server:9443"
PROXY_BASE = "https://server:20001"
TARGET_HOST = "target"
TARGET_PORT = 18080

SCENARIOS: dict[str, dict[str, Any]] = {
    "cross": {
        "tc": "DOCKER-01", "title": "Real cross-subnet path and target isolation",
        "requirements": ["R-45", "R-56", "R-66", "R-80"],
        "steps": [
            "compose up: edge_net/client_net/target_net/admin_a_net/admin_b_net (all internal)",
            "admin-a creates+starts instance proxyPort=20001 tunnelPort=20002 target=target:18080",
            "wait client-a + client-b authenticated (connectedClients == 2)",
            "caller -> https://server:20001/ok returns 200 body 0123456789 (path: caller->server->tunnel->client->target)",
            "caller -> tcp target:18080 is NOT connected (server not on target_net; caller has no route to target)",
        ],
    },
    "disconnect": {
        "tc": "DOCKER-02", "title": "Client disconnect keeps instance running and new client restores service",
        "requirements": ["R-62", "R-63", "R-64", "R-80"],
        "steps": [
            "both clients online; capture instance.status.since and GET /ok via caller == 200",
            "docker compose stop client-a client-b -> connectedClients 0 within 2s cap (poll)",
            "instance state == running, lastError null, since unchanged",
            "caller GET /ok -> 503 with error.code NO_CLIENT_CONNECTED",
            "docker compose start client-a -> connectedClients 1; caller GET /ok -> 200 again",
            "repeat stop/start for client-b once; instance since still unchanged",
        ],
    },
    "multi": {
        "tc": "DOCKER-03", "title": "Multi-client dispatch and non-idempotent request uniqueness",
        "requirements": ["R-57", "R-62", "R-64"],
        "steps": [
            "both clients online (connectedClients == 2)",
            "caller sends 6 POST /count through proxy -> all 200 with 6 distinct seq values",
            "docker compose stop client-b -> connectedClients 1; 3 more POST /count all 200 with new distinct seq",
            "docker compose start client-b -> connectedClients 2 again",
        ],
    },
    "ban": {
        "tc": "DOCKER-04", "title": "Login ban isolation by real source IP across isolated admin networks",
        "requirements": ["R-20", "R-30", "R-33"],
        "steps": [
            "admin-a login with wrong password x5 -> statuses [401,401,401,401,429]; 5th carries ban.failedCount=5",
            "admin-a login with correct password -> 429 (still banned)",
            "admin-b login with correct password -> 200 (different source IP 172.30.12.21)",
            "admin-b GET /api/bans -> record ip=172.30.11.21 failedCount=5 active=true stage=ban_1m; no record for 172.30.12.21",
            "caller GET /ok still 200 while admin-a is banned (data plane independent of management ban)",
        ],
    },
}


def _now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def validate_run_id(run_id: str) -> str:
    """Return a safe run-id or raise ValueError.

    The run-id becomes an artifacts sub-directory and (via
    :func:`compose_project_name`) the Compose project name, so only a
    conservative whitelist is accepted (F-04).  Dots are allowed in the run-id
    (e.g. a date like ``2026.12.20-01``); the project name normalises them.
    """
    value = str(run_id or "")
    if not RUN_ID_RE.fullmatch(value) or ".." in value:
        raise ValueError(
            "invalid --run-id: must match ^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$ without '..'"
        )
    return value


def compose_project_name(run_id: str) -> str:
    """Derive a Compose-valid project name from a run-id (F-04-R).

    Compose v2 accepts only lowercase ``[a-z0-9_-]`` and requires an
    alphanumeric first character.  Every run of characters outside
    ``[a-z0-9-]`` (notably ``.`` and ``_``) becomes a single ``-``; the result
    is trimmed to start/end alphanumeric and capped at 63 characters.
    """
    safe_run_id = validate_run_id(run_id)
    project = re.sub(r"[^a-z0-9-]+", "-", ("httpx-e2e-" + safe_run_id).lower()).strip("-")
    return project[:63].strip("-")


def resolve_run_dir(artifacts_root: Path, run_id: str, run_dir: str | None = None) -> Path:
    """Resolve and confine the run directory below ``artifacts_root`` (F-04)."""
    root = Path(artifacts_root).resolve()
    candidate = Path(run_dir).resolve() if run_dir else (root / validate_run_id(run_id)).resolve()
    if candidate != root and root not in candidate.parents:
        raise ValueError(f"--run-dir must stay inside the artifacts root {root} (got {candidate})")
    return candidate


def resolve_results_path(artifacts_root: Path, run_dir: Path, results_json: str | None = None) -> Path:
    """Resolve ``--results-json`` and confine it to the run dir / artifacts root (F-06).

    An explicit path outside both roots is rejected with ValueError so the
    orchestrator can never overwrite arbitrary files with evidence.
    """
    default = Path(run_dir) / "docker-results.json"
    if not results_json:
        return default
    candidate = Path(results_json).resolve()
    allowed_roots = (Path(run_dir).resolve(), Path(artifacts_root).resolve())
    if not any(candidate == root or root in candidate.parents for root in allowed_roots):
        raise ValueError(
            f"--results-json must stay inside the artifacts root ({allowed_roots[1]}) or run dir "
            f"({allowed_roots[0]}); got {candidate}"
        )
    return candidate


class DockerScenarioError(RuntimeError):
    pass


class DockerE2E:
    """Compose lifecycle + probe helpers for the isolated-network scenarios."""

    def __init__(self, cfg, status: DockerStatus, run_dir: Path, *, keep: bool = False, up_timeout: float = 900.0) -> None:
        self.cfg = cfg
        self.status = status
        self.run_dir = Path(run_dir)
        self.docker_dir = self.run_dir / "docker"
        self.logs_dir = self.docker_dir / "logs"
        self.docker_dir.mkdir(parents=True, exist_ok=True)
        self.logs_dir.mkdir(parents=True, exist_ok=True)
        self.keep = keep
        self.up_timeout = float(up_timeout)
        self.token = "t_" + secrets.token_hex(12) + "_" + secrets.token_hex(6)  # 16..128 chars, [A-Za-z0-9_-]
        safe_run_id = validate_run_id(cfg.run_id)
        # Compose project names: lowercase [a-z0-9-], start/end alphanumeric, <= 63 chars
        # (dots and underscores from the run-id are normalised to '-': F-04-R).
        self.project = compose_project_name(safe_run_id)
        self.compose_file = cfg.new_root / COMPOSE_REL
        self.env_file = self.docker_dir / ".env"
        self.transcript_path = self.docker_dir / "transcript.log"
        self.docker = (status.docker_bin or "docker")
        # Known secret values masked everywhere in transcripts/logs (token, default test password,
        # and - after a successful login - the session cookie value and CSRF token).
        self._secrets: set[str] = {self.token, DEFAULT_ADMIN_PASSWORD}
        self.cleanup_report: dict[str, Any] = {
            "kept": self.keep, "envFileRemoved": False, "leftoverContainers": [], "leftoverNetworks": [],
            "clean": not self.keep, "note": "",
        }

    # -- temporary env file (ephemeral tunnel token; created/removed by this script) -----------
    def write_env_file(self) -> None:
        """Write the ephemeral token env-file consumed by docker compose (mode 0600 where possible)."""
        self.env_file.parent.mkdir(parents=True, exist_ok=True)
        self.env_file.write_text(f"HTTPX_E2E_TOKEN={self.token}\n", encoding="utf-8")
        try:
            os.chmod(self.env_file, 0o600)
        except OSError:
            pass

    def cleanup_env_file(self, *, force: bool = False) -> bool:
        """Delete the temporary token env-file unless --keep (returns True when removed/absent)."""
        if self.keep and not force:
            return False
        try:
            self.env_file.unlink()
        except FileNotFoundError:
            pass
        removed = not self.env_file.exists()
        self.cleanup_report["envFileRemoved"] = removed
        return removed

    # -- logging / redaction -------------------------------------------------
    _SENSITIVE_KEYS = {
        "setcookie", "set-cookie", "cookie", "csrf", "csrftoken", "csrf_token",
        "x-csrf-token", "token", "tunneltoken", "password", "authorization",
    }
    _REDACT_PATTERNS = (
        (re.compile(r"httpx_admin_session=[^;\s\"',\\]+", re.IGNORECASE), "httpx_admin_session=***"),
        (re.compile(r"(?i)(set-cookie\s*:\s*)[^\r\n]+"), r"\1***"),
        (re.compile(r"(?i)(x-csrf-token\s*[:=]\s*)[^\s\"',;]+"), r"\1***"),
        (re.compile(r'(?i)("csrftoken"\s*:\s*")[^"]*(")'), r"\1***\2"),
        (re.compile(r'(?i)("password"\s*:\s*")[^"]*(")'), r"\1***\2"),
        (re.compile(r"(?i)(authorization\s*:\s*bearer\s+)\S+"), r"\1***"),
        # Defence in depth for JSON that is embedded inside another JSON string
        # (e.g. probe_tool's "text" field): quotes appear escaped as \" (F-01-R).
        (re.compile(r'(?i)(\\"csrftoken\\"\s*:\s*\\")[^"\\]*(\\")'), r"\1***\2"),
        (re.compile(r'(?i)(\\"password\\"\s*:\s*\\")[^"\\]*(\\")'), r"\1***\2"),
        (re.compile(r'(?i)(\\"tunneltoken\\"\s*:\s*\\")[^"\\]*(\\")'), r"\1***\2"),
        (re.compile(r'(?i)(\\"token\\"\s*:\s*\\")[^"\\]*(\\")'), r"\1***\2"),
        (re.compile(r'(?i)(\\"x-csrf-token\\"\s*:\s*\\")[^"\\]*(\\")'), r"\1***\2"),
    )

    def _remember_login_secrets(self, result: dict) -> dict:
        """Extract cookie/CSRF from a successful login probe and register them for redaction."""
        if result.get("status") == 200 and isinstance(result.get("json"), dict):
            cookie = ""
            for raw in result.get("setCookie", []):
                pair = str(raw).split(";", 1)[0]
                if pair.startswith("httpx_admin_session="):
                    cookie = pair
                    value = pair.split("=", 1)[1]
                    if value:
                        self._secrets.add(value)
            csrf = result["json"].get("csrfToken") or ""
            if csrf:
                self._secrets.add(str(csrf))
            result["_cookie"] = cookie
            result["_csrf"] = csrf
        return result

    def _sanitize(self, obj: Any) -> Any:
        """Recursively mask sensitive probe fields BEFORE anything is written to the transcript."""
        if isinstance(obj, dict):
            out: dict = {}
            for key, value in obj.items():
                if str(key).lower() in self._SENSITIVE_KEYS:
                    out[key] = "***"
                else:
                    out[key] = self._sanitize(value)
            return out
        if isinstance(obj, list):
            return [self._sanitize(v) for v in obj]
        if isinstance(obj, str):
            return self._redact(obj)
        return obj

    def _redact(self, text: str) -> str:
        out = text
        for pattern, replacement in self._REDACT_PATTERNS:
            out = pattern.sub(replacement, out)
        for secret in sorted(self._secrets, key=len, reverse=True):
            if secret and len(secret) >= 8:
                out = out.replace(secret, "***")
        return out

    def _log(self, label: str, text: str) -> None:
        with open(self.transcript_path, "a", encoding="utf-8") as fh:
            fh.write(f"\n### [{_now()}] {label}\n{self._redact(text).rstrip()}\n")

    # -- compose plumbing ----------------------------------------------------
    def _base_cmd(self) -> list[str]:
        return [self.docker, "compose", "-p", self.project, "-f", str(self.compose_file), "--env-file", str(self.env_file)]

    def _env(self) -> dict[str, str]:
        env = dict(os.environ)
        env["HTTPX_E2E_TOKEN"] = self.token
        return env

    def compose(self, args: list[str], *, timeout: float = 120.0, check: bool = True,
                log_output: bool = True) -> subprocess.CompletedProcess:
        """Run ``docker compose`` in the background.

        ``log_output=False`` is used by :meth:`exec_probe`: probe stdout carries
        raw HTTP response bodies (probe_tool's ``json`` and escaped ``text``
        fields with cookies/CSRF/tokens), so it must never be written to the
        transcript.  Only the (redacted) command line and rc are logged there;
        probe results are logged after sanitisation via :meth:`_log_probe`.
        """
        cmd = self._base_cmd() + args
        # Command lines may carry --json passwords, tunnel tokens, Cookie / X-CSRF-Token headers:
        # every transcript write goes through _log -> _redact (pattern masks + known secrets).
        self._log("compose", " ".join(cmd))
        proc = subprocess.run(cmd, cwd=str(self.cfg.new_root), env=self._env(), capture_output=True, text=True,
                              encoding="utf-8", errors="replace", timeout=timeout,
                              **background_subprocess_kwargs())
        if log_output:
            self._log(f"compose rc={proc.returncode}", (proc.stdout or "") + "\n" + (proc.stderr or ""))
        else:
            self._log(f"compose rc={proc.returncode}", "(exec probe output suppressed; see sanitized probe summary)")
        if check and proc.returncode != 0:
            raise DockerScenarioError(f"docker compose {' '.join(args)} failed (rc={proc.returncode}): {(proc.stderr or proc.stdout)[-600:]}")
        return proc

    def _log_probe(self, service: str, argv: list[str], result: dict) -> None:
        """Write a sanitized probe summary to the transcript (never the raw probe result)."""
        safe_view = self._sanitize(result)
        self._log(f"probe {service}", " ".join(argv[:3]) + " -> " + json.dumps(safe_view, ensure_ascii=True)[:800])

    def exec_probe(self, service: str, argv: list[str], *, timeout: float = 30.0, log_result: bool = True) -> dict:
        # log_output=False: never write the raw probe stdout/stderr to the transcript (F-01-R).
        proc = self.compose(["exec", "-T", service, "python", "/opt/tools/probe_tool.py", *argv], timeout=timeout,
                            check=False, log_output=False)
        if proc.returncode != 0:
            raise DockerScenarioError(f"probe on {service} failed (rc={proc.returncode}): {(proc.stderr or proc.stdout)[-400:]}")
        lines = [ln for ln in (proc.stdout or "").splitlines() if ln.strip().startswith("{")]
        if not lines:
            raise DockerScenarioError(f"probe on {service} returned no JSON: {proc.stdout[:300]!r} {proc.stderr[:300]!r}")
        result = json.loads(lines[-1])
        # Never log the raw probe result: Set-Cookie / csrfToken / token values can appear before
        # the caller has had a chance to register them in _secrets (F-01).  Login passes
        # log_result=False, registers the values, and only then logs via _log_probe().
        if log_result:
            self._log_probe(service, argv, result)
        return result

    # -- HTTP helpers via probes --------------------------------------------
    def login(self, service: str, username: str, password: str) -> dict:
        argv = ["request", "--url", f"{SERVER_ADMIN}/api/auth/login", "--method", "POST",
                "--json", json.dumps({"username": username, "password": password})]
        # F-01 order: run probe without logging the result -> register cookie/CSRF in _secrets ->
        # only then write the (sanitized) probe summary to the transcript.
        result = self.exec_probe(service, argv, log_result=False)
        result = self._remember_login_secrets(result)
        self._log_probe(service, argv, result)
        return result

    def api(self, service: str, auth: dict, method: str, path: str, body: Any = None) -> dict:
        argv = ["request", "--url", f"{SERVER_ADMIN}{path}", "--method", method,
                "--header", f"Cookie: {auth['_cookie']}", "--header", f"X-CSRF-Token: {auth['_csrf']}"]
        if body is not None:
            argv += ["--json", json.dumps(body)]
        return self.exec_probe(service, argv, timeout=30.0)

    def proxy(self, method: str, path: str, body: str | None = None) -> dict:
        argv = ["request", "--url", f"{PROXY_BASE}{path}", "--method", method, "--timeout", "10"]
        if body is not None:
            argv += ["--body-str", body]
        return self.exec_probe("caller", argv, timeout=30.0)

    def tcp_probe(self, service: str, host: str, port: int) -> dict:
        return self.exec_probe(service, ["tcp", "--host", host, "--port", str(port), "--timeout", "3"], timeout=15.0)

    # -- lifecycle -----------------------------------------------------------
    def up(self) -> None:
        self.write_env_file()
        # Detached background start (`-d`); never attach, never open a UI.
        proc = self.compose(["up", "-d", "--build"], timeout=self.up_timeout, check=False)
        if proc.returncode != 0:
            raise DockerScenarioError(f"compose up failed (rc={proc.returncode}): {(proc.stderr or proc.stdout)[-800:]}")
        deadline = time.monotonic() + 120.0
        last = ""
        while time.monotonic() < deadline:
            res = self.exec_probe("admin-a", ["request", "--url", f"{SERVER_ADMIN}/api/health", "--timeout", "3"])
            if res.get("status") == 200:
                return
            last = str(res)
            time.sleep(1.0)
        raise DockerScenarioError(f"server did not become healthy via admin-a probe: {last}")

    def collect_evidence(self) -> None:
        try:
            ps = self.compose(["ps", "-a"], timeout=30, check=False)
            (self.docker_dir / "compose-ps.txt").write_text(self._redact(ps.stdout or ""), encoding="utf-8")
            for service in ("server", "target", "client-a", "client-b", "caller", "admin-a", "admin-b"):
                proc = self.compose(["logs", "--no-color", "--timestamps", service], timeout=30, check=False)
                (self.logs_dir / f"{service}.log").write_text(self._redact((proc.stdout or "") + (proc.stderr or "")), encoding="utf-8")
        except Exception as exc:  # evidence collection must never mask scenario results
            self._log("collect_evidence failed", str(exc))

    def _cleanup_leftovers(self) -> tuple[list[str], list[str]]:
        """List containers/networks labelled with this compose project after teardown."""
        leftovers: list[list[str]] = []
        for args in (
            ["ps", "-a", "--filter", f"label=com.docker.compose.project={self.project}", "--format", "{{.ID}}"],
            ["network", "ls", "--filter", f"label=com.docker.compose.project={self.project}", "--format", "{{.ID}}"],
        ):
            proc = subprocess.run([self.docker, *args], cwd=str(self.cfg.new_root), env=self._env(),
                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30,
                                  **background_subprocess_kwargs())
            lines = [ln.strip() for ln in (proc.stdout or "").splitlines() if ln.strip()]
            leftovers.append(lines)
        return leftovers[0], leftovers[1]

    def down(self) -> None:
        if self.keep:
            self._log("down skipped", "--keep given; project left running: " + self.project)
            self.cleanup_report["kept"] = True
            self.cleanup_report["clean"] = False
            self.cleanup_report["note"] = (f"--keep: manual cleanup required: docker compose -p {self.project} "
                                           f"-f {self.compose_file} --env-file {self.env_file} down -v --remove-orphans")
            return
        containers: list[str] = []
        networks: list[str] = []
        lookup_failed = False
        try:
            self.compose(["down", "-v", "--remove-orphans"], timeout=120, check=False)
            try:
                containers, networks = self._cleanup_leftovers()
                if containers or networks:
                    # One bounded retry; never leave a project behind silently.
                    self.compose(["down", "-v", "--remove-orphans"], timeout=120, check=False)
                    containers, networks = self._cleanup_leftovers()
            except Exception as exc:  # leftover check itself failed (e.g. CLI timeout): do not let it escape
                lookup_failed = True
                self._log("cleanup leftovers check failed", str(exc))
        except Exception as exc:
            self._log("compose down failed", str(exc))
            try:
                containers, networks = self._cleanup_leftovers()
            except Exception as exc2:  # keep the original down failure + still delete the temp .env below
                lookup_failed = True
                self._log("cleanup leftovers check failed after down error", str(exc2))
        removed = self.cleanup_env_file()
        clean = removed and not containers and not networks and not lookup_failed
        self.cleanup_report.update({
            "envFileRemoved": removed, "leftoverContainers": containers, "leftoverNetworks": networks,
            "clean": clean,
            "note": "auto-cleaned (containers+networks+.env)" if clean else
                    ("CLEANUP UNVERIFIED - leftover check failed; see transcript" if lookup_failed else
                     "CLEANUP INCOMPLETE - see leftoverContainers/leftoverNetworks and transcript"),
        })
        self._log("cleanup", json.dumps(self.cleanup_report, ensure_ascii=True))

    # -- scenario helpers ----------------------------------------------------
    def ensure_instance(self, auth: dict) -> dict:
        create_body = {
            "name": "docker-e2e", "proxyPort": 20001, "tunnelPort": 20002,
            "targetScheme": "http", "targetHost": TARGET_HOST, "targetPort": TARGET_PORT,
            "tunnelToken": self.token, "heartbeatIntervalSeconds": 5,
        }
        res = self.api("admin-a", auth, "POST", "/api/instances", create_body)
        if res.get("status") not in (200, 201, 409):
            raise DockerScenarioError(f"create instance failed: {res.get('status')} {res.get('text', '')[:300]}")
        items = self.api("admin-a", auth, "GET", "/api/instances").get("json", {}).get("items", [])
        inst = next((i for i in items if i.get("name") == "docker-e2e"), None)
        if not inst:
            raise DockerScenarioError("instance docker-e2e not found after create")
        started = self.api("admin-a", auth, "POST", f"/api/instances/{inst['id']}/start")
        if started.get("status") != 200:
            raise DockerScenarioError(f"start instance failed: {started.get('status')} {started.get('text', '')[:300]}")
        self._log("instance", json.dumps({"id": inst["id"], "proxyPort": 20001, "tunnelPort": 20002}))
        return started["json"]

    def instance_status(self, auth: dict, instance_id: str) -> dict:
        res = self.api("admin-a", auth, "GET", f"/api/instances/{instance_id}")
        if res.get("status") != 200:
            raise DockerScenarioError(f"GET instance failed: {res.get('status')}")
        return res["json"]

    def wait_connected(self, auth: dict, instance_id: str, expected: int, timeout: float = 20.0) -> dict:
        deadline = time.monotonic() + timeout
        last: dict = {}
        while time.monotonic() < deadline:
            last = self.instance_status(auth, instance_id)
            if (last.get("status") or {}).get("connectedClients") == expected:
                return last
            time.sleep(0.5)
        raise DockerScenarioError(f"connectedClients did not become {expected}; last={((last.get('status') or {}).get('connectedClients'))}")

    # -- scenarios (each returns list of {"name", "passed", "detail"}) --------
    def scenario_cross(self, auth: dict, inst: dict) -> list[dict]:
        checks: list[dict] = []
        ok = self.proxy("GET", "/ok")
        checks.append({"name": "caller -> proxy /ok via tunnel", "passed": ok.get("status") == 200 and ok.get("text") == "0123456789",
                       "detail": f"status={ok.get('status')} body={ok.get('text', '')[:60]!r}"})
        direct = self.tcp_probe("caller", TARGET_HOST, TARGET_PORT)
        checks.append({"name": "caller cannot reach target directly (isolation)", "passed": direct.get("connected") is False,
                       "detail": f"connected={direct.get('connected')} error={direct.get('error')}"})
        return checks

    def scenario_disconnect(self, auth: dict, inst: dict) -> list[dict]:
        checks: list[dict] = []
        iid = inst["id"]
        before = self.wait_connected(auth, iid, 2)
        since0 = before["status"].get("since")
        checks.append({"name": "two clients online before disconnect", "passed": True, "detail": f"since={since0}"})
        self.compose(["stop", "client-a", "client-b"], timeout=60)
        after_stop = self.wait_connected(auth, iid, 0, timeout=15)
        st = after_stop.get("status") or {}
        checks.append({"name": "connectedClients drops to 0 and instance stays running",
                       "passed": st.get("connectedClients") == 0 and st.get("state") == "running" and not st.get("lastError"),
                       "detail": f"state={st.get('state')} clients={st.get('connectedClients')} lastError={st.get('lastError')}"})
        checks.append({"name": "instance since unchanged (no restart)", "passed": st.get("since") == since0,
                       "detail": f"since before={since0} after={st.get('since')}"})
        refused = self.proxy("GET", "/ok")
        code = ((refused.get("json") or {}).get("error") or {}).get("code") if isinstance(refused.get("json"), dict) else None
        checks.append({"name": "proxy returns 503 NO_CLIENT_CONNECTED while no client is online",
                       "passed": refused.get("status") == 503 and code == "NO_CLIENT_CONNECTED",
                       "detail": f"status={refused.get('status')} code={code}"})
        self.compose(["start", "client-a"], timeout=60)
        one = self.wait_connected(auth, iid, 1, timeout=20)
        checks.append({"name": "new/restarted client-a registers (connectedClients 1)", "passed": True,
                       "detail": f"since={(one.get('status') or {}).get('since')}"})
        restored = self.proxy("GET", "/ok")
        checks.append({"name": "proxy recovers to 200 after client-a starts",
                       "passed": restored.get("status") == 200 and restored.get("text") == "0123456789",
                       "detail": f"status={restored.get('status')}"})
        self.compose(["start", "client-b"], timeout=60)
        self.wait_connected(auth, iid, 2, timeout=20)
        self.compose(["stop", "client-b"], timeout=60)
        self.wait_connected(auth, iid, 1, timeout=15)
        self.compose(["start", "client-b"], timeout=60)
        final = self.wait_connected(auth, iid, 2, timeout=20)
        checks.append({"name": "second stop/start round keeps instance since unchanged",
                       "passed": (final.get("status") or {}).get("since") == since0,
                       "detail": f"since={ (final.get('status') or {}).get('since') }"})
        return checks

    def scenario_multi(self, auth: dict, inst: dict) -> list[dict]:
        checks: list[dict] = []
        iid = inst["id"]
        self.wait_connected(auth, iid, 2)
        seqs: list[int] = []
        statuses: list[Any] = []
        for i in range(6):
            res = self.proxy("POST", "/count", body=f"round1-{i}")
            statuses.append(res.get("status"))
            parsed = res.get("json") if isinstance(res.get("json"), dict) else {}
            if isinstance(parsed, dict) and isinstance(parsed.get("seq"), int):
                seqs.append(parsed["seq"])
        checks.append({"name": "6 non-idempotent /count requests succeed with distinct seq (2 clients)",
                       "passed": statuses == [200] * 6 and len(seqs) == 6 and len(set(seqs)) == 6,
                       "detail": f"statuses={statuses} seqs={seqs}"})
        self.compose(["stop", "client-b"], timeout=60)
        self.wait_connected(auth, iid, 1, timeout=15)
        seqs2: list[int] = []
        statuses2: list[Any] = []
        for i in range(3):
            res = self.proxy("POST", "/count", body=f"round2-{i}")
            statuses2.append(res.get("status"))
            parsed = res.get("json") if isinstance(res.get("json"), dict) else {}
            if isinstance(parsed, dict) and isinstance(parsed.get("seq"), int):
                seqs2.append(parsed["seq"])
        checks.append({"name": "after stopping client-b, remaining client serves 3 more unique requests",
                       "passed": statuses2 == [200] * 3 and len(seqs2) == 3 and len(set(seqs2)) == 3 and not (set(seqs) & set(seqs2)),
                       "detail": f"statuses={statuses2} seqs={seqs2}"})
        self.compose(["start", "client-b"], timeout=60)
        self.wait_connected(auth, iid, 2, timeout=20)
        checks.append({"name": "client-b rejoins and connectedClients returns to 2", "passed": True, "detail": "ok"})
        return checks

    def scenario_ban(self, auth: dict, inst: dict) -> list[dict]:
        checks: list[dict] = []
        statuses: list[Any] = []
        ban_fifth: Any = None
        for _ in range(5):
            res = self.login("admin-a", DEFAULT_ADMIN_USER, "wrong-password-docker")
            statuses.append(res.get("status"))
            if res.get("status") == 429:
                ban_fifth = ((res.get("json") or {}).get("ban") or {})
        checks.append({"name": "admin-a wrong password x5 -> 401,401,401,401,429",
                       "passed": statuses == [401, 401, 401, 401, 429], "detail": f"statuses={statuses}"})
        checks.append({"name": "fifth response carries ban.failedCount=5 permanent=false",
                       "passed": isinstance(ban_fifth, dict) and ban_fifth.get("failedCount") == 5 and ban_fifth.get("permanent") is False,
                       "detail": f"ban={ {k: ban_fifth.get(k) for k in ('ip','failedCount','permanent')} if isinstance(ban_fifth, dict) else ban_fifth }"})
        correct_a = self.login("admin-a", DEFAULT_ADMIN_USER, DEFAULT_ADMIN_PASSWORD)
        checks.append({"name": "admin-a correct password is still rejected 429 while banned",
                       "passed": correct_a.get("status") == 429, "detail": f"status={correct_a.get('status')}"})
        admin_b = self.login("admin-b", DEFAULT_ADMIN_USER, DEFAULT_ADMIN_PASSWORD)
        b_ok = admin_b.get("status") == 200 and bool(admin_b.get("_cookie"))
        checks.append({"name": "admin-b from a different subnet logs in 200 (per-IP isolation)",
                       "passed": b_ok, "detail": f"status={admin_b.get('status')}"})
        if not b_ok:
            return checks
        bans = self.api("admin-b", admin_b, "GET", "/api/bans")
        records = ((bans.get("json") or {}).get("records") or []) if isinstance(bans.get("json"), dict) else []
        rec_a = next((r for r in records if r.get("ip") == ADMIN_A_IP), None)
        rec_b = next((r for r in records if r.get("ip") == ADMIN_B_IP), None)
        checks.append({"name": "bans list records admin-a IP at failedCount=5 active ban_1m and no admin-b IP",
                       "passed": bool(rec_a and rec_a.get("failedCount") == 5 and rec_a.get("stage") == "ban_1m"
                                      and rec_a.get("active") is True and rec_b is None),
                       "detail": f"record_a={rec_a} record_b_present={rec_b is not None}"})
        data = self.proxy("GET", "/ok")
        checks.append({"name": "data plane still serves caller while admin-a is banned",
                       "passed": data.get("status") == 200 and data.get("text") == "0123456789",
                       "detail": f"status={data.get('status')}"})
        return checks

    def run(self, selected: list[str]) -> tuple[list[dict], int]:
        """Run scenarios; returns (docker-results records, exit code)."""
        records: list[dict] = []
        started_all = time.monotonic()
        failure = False
        auth = None
        inst = None
        try:
            self.up()
            auth = self.login("admin-a", DEFAULT_ADMIN_USER, DEFAULT_ADMIN_PASSWORD)
            if auth.get("status") != 200:
                raise DockerScenarioError(f"admin-a bootstrap login failed: status={auth.get('status')}")
            inst = self.ensure_instance(auth)
            self.wait_connected(auth, inst["id"], 2, timeout=30)
            handlers = {"cross": self.scenario_cross, "disconnect": self.scenario_disconnect,
                        "multi": self.scenario_multi, "ban": self.scenario_ban}
            for name in selected:
                scenario = SCENARIOS[name]
                t0 = time.monotonic()
                try:
                    checks = handlers[name](auth, inst)
                    passed = all(c["passed"] for c in checks)
                    failed = [c for c in checks if not c["passed"]]
                    message = "" if passed else "; ".join(f"{c['name']}: {c['detail']}" for c in failed)[:1500]
                except Exception as exc:  # scenario errors are FAIL, never PASS
                    passed, checks, message = False, [], f"scenario raised: {type(exc).__name__}: {exc}"[:1500]
                    self._log(f"scenario {name} error", message)
                message = self._redact(message)  # results file is evidence too: never store secrets in it
                failure = failure or not passed
                records.append({
                    "id": f"docker::{name}", "tc": scenario["tc"], "requirements": scenario["requirements"],
                    "tags": ["docker", "system"], "status": "PASS" if passed else "FAIL",
                    "durationMs": round((time.monotonic() - t0) * 1000.0, 2), "message": message,
                    "checks": checks, "source": "docker",
                })
        except Exception as exc:
            failure = True
            self._log("docker run aborted", f"{type(exc).__name__}: {exc}")
            done = {r["id"].split("::", 1)[1] for r in records}
            for name in selected:
                if name in done:
                    continue
                scenario = SCENARIOS[name]
                records.append({
                    "id": f"docker::{name}", "tc": scenario["tc"], "requirements": scenario["requirements"],
                    "tags": ["docker", "system"], "status": "FAIL",
                    "durationMs": round((time.monotonic() - started_all) * 1000.0, 2),
                    "message": self._redact(
                        f"docker orchestration failed before/while running scenario: {type(exc).__name__}: {exc}"[:1500]
                    ),
                    "checks": [], "source": "docker",
                })
        finally:
            self.collect_evidence()
            self.down()
        cleanup_ok = bool(self.cleanup_report.get("clean", False)) or self.keep
        return records, (1 if (failure or not cleanup_ok) else 0)


def _degraded_records(selected: list[str], status: DockerStatus) -> list[dict]:
    records: list[dict] = []
    for name in selected:
        scenario = SCENARIOS[name]
        records.append({
            "id": f"docker::{name}", "tc": scenario["tc"], "requirements": scenario["requirements"],
            "tags": ["docker", "system"], "status": "SKIP", "durationMs": 0.0,
            "message": f"SKIP(env): Docker unavailable [{status.level}]: {status.detail}. {DEGRADATION_HINT}",
            "checks": [], "source": "docker",
        })
    return records


def _write_results(path: Path, run_id: str, status: DockerStatus, records: list[dict], *, degraded_reason: str = "",
                   cleanup: dict | None = None) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "kind": "docker-results", "runId": run_id, "generatedAt": _now(),
        "docker": status.to_dict(), "degradedReason": degraded_reason, "cleanup": cleanup or {},
        "tests": records,
    }
    path.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    cfg = load_config()
    parser = argparse.ArgumentParser(description="Docker isolated-network E2E orchestrator (optional; degrades explicitly)")
    parser.add_argument("--scenario", default="all", choices=["all", *SCENARIOS.keys()])
    parser.add_argument("--run-id", default="")
    parser.add_argument("--run-dir", default="")
    parser.add_argument("--probe", action="store_true", help="only probe Docker/Compose and print JSON status")
    parser.add_argument("--plan", action="store_true", help="print scenario plans + topology (works offline); exit 0")
    parser.add_argument("--keep", action="store_true", help="keep compose project running for debugging")
    parser.add_argument("--allow-degrade", action="store_true", help="exit 0 when Docker is unavailable (cases are still SKIP)")
    parser.add_argument("--docker-bin", default="")
    parser.add_argument("--up-timeout", type=float, default=900.0)
    parser.add_argument("--results-json", default="")
    args = parser.parse_args(argv)

    raw_run_id = args.run_id or cfg.run_id
    if args.probe:
        run_id, run_dir = raw_run_id, cfg.artifacts_root / "_probe"
        results_path = run_dir / "docker-results.json"
    else:
        try:
            run_id = validate_run_id(raw_run_id)
            run_dir = resolve_run_dir(cfg.artifacts_root, run_id, args.run_dir or None)
            results_path = resolve_results_path(cfg.artifacts_root, run_dir, args.results_json or None)
        except ValueError as exc:
            print(f"docker_e2e: {exc}", file=sys.stderr)
            return 2
    selected = list(SCENARIOS.keys()) if args.scenario == "all" else [args.scenario]
    status = probe_docker(args.docker_bin or cfg.docker_bin or None)

    if args.probe:
        print(json.dumps(status.to_dict(), ensure_ascii=True, indent=2))
        return 0 if status.available else 3
    if args.plan:
        plan = {
            "runId": run_id, "docker": status.to_dict(),
            "composeFile": str(cfg.new_root / COMPOSE_REL),
            "notes": [
                "Docker is optional; Windows-local suites remain the primary acceptance path.",
                "When Docker is unavailable, docker_e2e.py writes SKIP records and exits 3 (never PASS).",
                "No host ports are published; all probes run inside containers via `docker compose exec`.",
                "Background/non-interactive CLI only: compose up -d --build / down -v --remove-orphans / ps / logs / exec -T;",
                "stdin=DEVNULL + CREATE_NO_WINDOW on Windows; no Docker Desktop GUI, no foreground window/login, no PATH change.",
                "docker.exe is located via HTTPX_DOCKER_BIN or typical install paths; containers/networks/temp .env are auto-cleaned.",
            ],
            "topology": {
                "edge_net": {"subnet": "172.30.1.0/24", "members": {"server": "172.30.1.10", "caller": "172.30.1.20"}},
                "client_net": {"subnet": "172.30.2.0/24", "members": {"server": "172.30.2.10", "client-a": "172.30.2.21", "client-b": "172.30.2.22"}},
                "target_net": {"subnet": "172.30.3.0/24", "members": {"target": "172.30.3.10", "client-a": "172.30.3.21", "client-b": "172.30.3.22"},
                               "note": "server is intentionally NOT attached"},
                "admin_a_net": {"subnet": "172.30.11.0/24", "members": {"server": "172.30.11.10", "admin-a": ADMIN_A_IP}},
                "admin_b_net": {"subnet": "172.30.12.0/24", "members": {"server": "172.30.12.10", "admin-b": ADMIN_B_IP}},
            },
            "scenarios": [{"name": name, "tc": SCENARIOS[name]["tc"], "title": SCENARIOS[name]["title"],
                           "requirements": SCENARIOS[name]["requirements"], "steps": SCENARIOS[name]["steps"]}
                          for name in selected],
        }
        print(json.dumps(plan, ensure_ascii=True, indent=2))
        return 0

    if not status.available:
        print(status.summary_line())
        print("DEGRADED: " + DEGRADATION_HINT)
        records = _degraded_records(selected, status)
        _write_results(results_path, run_id, status, records, degraded_reason=f"[{status.level}] {status.detail}")
        print(f"[docker_e2e] wrote {len(records)} SKIP record(s) to {results_path} (NOT PASS)")
        return 0 if args.allow_degrade else 3

    runner = DockerE2E(cfg, status, run_dir, keep=args.keep, up_timeout=args.up_timeout)
    records, rc = runner.run(selected)
    _write_results(results_path, run_id, status, records, cleanup=runner.cleanup_report)
    print(f"[docker_e2e] run={run_id} project={runner.project} results={results_path}")
    for rec in records:
        print(f"  {rec['status']:4s} {rec['id']} ({rec['tc']}) {rec.get('message', '')[:160]}")
    return rc


if __name__ == "__main__":
    sys.exit(main())
