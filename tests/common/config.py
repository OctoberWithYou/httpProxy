"""Configuration and path resolution for the TSE/QA test harness.

This is the single adapter between test code and the machine layout.  Every
path can be overridden through an ``HTTPX_*`` environment variable so tests do
not need to be edited when a work package lands in a different folder.

Defaults mirror ``docs/test-plan.md`` section 9.1 and ``architecture.md`` 4/13.3.
"""
from __future__ import annotations

import os
import secrets
import time
from dataclasses import dataclass
from pathlib import Path

COMMON_DIR = Path(__file__).resolve().parent
TESTS_DIR = COMMON_DIR.parent
_RUNTIME_ROOT = TESTS_DIR.parent

DEFAULT_ADMIN_USER = "admin"
# Test input only: the product never persists or logs this literal (R-14/R-115).
DEFAULT_ADMIN_PASSWORD = "Liang12123"
DEFAULT_ADMIN_PORT = 9443

# Tags that are excluded from a default run because they take a long real wait.
BAN_LONG_TAG = "ban_long"


def _env_flag(name: str, default: bool = False) -> bool:
    raw = os.environ.get(name)
    if raw is None:
        return default
    return raw.strip().lower() in ("1", "true", "yes", "on")


def default_run_id() -> str:
    """Return a short sortable run id (timestamp + random suffix)."""
    return time.strftime("%Y%m%d-%H%M%S") + "-" + secrets.token_hex(2)


_PROCESS_RUN_ID = default_run_id()


def _resolve_paths() -> tuple[Path, Path, Path]:
    """Resolve (new_root, common_dir, fixtures_dir), honouring HTTPX_REPO_ROOT."""
    override = os.environ.get("HTTPX_REPO_ROOT")
    if override:
        root = Path(override).resolve()
        tests = root / "tests"
        return root, tests / "common", tests / "fixtures"
    return _RUNTIME_ROOT, COMMON_DIR, TESTS_DIR / "fixtures"


@dataclass(frozen=True)
class Config:
    """Immutable snapshot of runtime settings for one test run."""

    new_root: Path
    tests_dir: Path
    common_dir: Path
    fixtures_dir: Path
    acceptance_dir: Path
    server_bin: Path
    client_bin: Path
    web_out: Path
    artifacts_root: Path
    run_id: str
    keep_artifacts: bool = False
    run_ban_long: bool = False
    graceful_signal: str = "console_ctrl"
    ui_channel: str = "msedge"
    default_admin_port: int = DEFAULT_ADMIN_PORT
    docker_bin: str = ""
    run_ban_long_env: bool = False

    # ---- derived locations -------------------------------------------------
    @property
    def run_dir(self) -> Path:
        return self.artifacts_root / self.run_id

    @property
    def pki_dir(self) -> Path:
        return self.run_dir / "pki"

    @property
    def docs_dir(self) -> Path:
        return self.new_root / "docs"

    @property
    def requirements_md(self) -> Path:
        return self.docs_dir / "requirements.md"

    @property
    def test_plan_md(self) -> Path:
        return self.docs_dir / "test-plan.md"

    @property
    def cargo_ps1(self) -> Path:
        return self.new_root / "scripts" / "cargo.ps1"

    @property
    def server_available(self) -> bool:
        return self.server_bin.is_file()

    @property
    def client_available(self) -> bool:
        return self.client_bin.is_file()

    @property
    def web_available(self) -> bool:
        return (self.web_out / "index.html").is_file()

    def ensure_run_dir(self) -> Path:
        """Create the run directory (and PKI dir) if needed and return it."""
        self.run_dir.mkdir(parents=True, exist_ok=True)
        return self.run_dir

    def to_dict(self) -> dict:
        return {
            "new_root": str(self.new_root),
            "tests_dir": str(self.tests_dir),
            "server_bin": str(self.server_bin),
            "client_bin": str(self.client_bin),
            "web_out": str(self.web_out),
            "artifacts_root": str(self.artifacts_root),
            "run_id": self.run_id,
            "keep_artifacts": self.keep_artifacts,
            "run_ban_long": self.run_ban_long,
            "graceful_signal": self.graceful_signal,
            "ui_channel": self.ui_channel,
            "default_admin_port": self.default_admin_port,
            "docker_bin": self.docker_bin,
        }


def load_config(run_id: str | None = None, artifacts_dir: str | os.PathLike | None = None) -> Config:
    """Build a :class:`Config` from environment variables and explicit overrides."""
    new_root, common_dir, fixtures_dir = _resolve_paths()
    tests_dir = common_dir.parent

    def _path(env_name: str, default: Path) -> Path:
        raw = os.environ.get(env_name, "").strip()
        return Path(raw).expanduser().resolve() if raw else default

    server_bin = _path("HTTPX_SERVER_BIN", new_root / "target" / "release" / "httpx-server.exe")
    client_bin = _path("HTTPX_CLIENT_BIN", new_root / "target" / "release" / "httpx-client.exe")
    web_out = _path("HTTPX_WEB_OUT", new_root / "web" / "out")
    if artifacts_dir is not None:
        artifacts_root = Path(artifacts_dir).expanduser().resolve()
    else:
        artifacts_root = _path("HTTPX_ARTIFACTS_DIR", tests_dir / "artifacts")
    resolved_run_id = str(run_id or os.environ.get("HTTPX_RUN_ID") or "").strip() or _PROCESS_RUN_ID
    try:
        default_port = int(os.environ.get("HTTPX_DEFAULT_ADMIN_PORT", DEFAULT_ADMIN_PORT))
    except ValueError:
        default_port = DEFAULT_ADMIN_PORT
    return Config(
        new_root=new_root,
        tests_dir=tests_dir,
        common_dir=common_dir,
        fixtures_dir=fixtures_dir,
        acceptance_dir=tests_dir / "acceptance",
        server_bin=server_bin,
        client_bin=client_bin,
        web_out=web_out,
        artifacts_root=artifacts_root,
        run_id=resolved_run_id,
        keep_artifacts=_env_flag("HTTPX_KEEP_ARTIFACTS"),
        run_ban_long=_env_flag("HTTPX_RUN_BAN_LONG"),
        graceful_signal=os.environ.get("HTTPX_GRACEFUL_SIGNAL", "console_ctrl"),
        ui_channel=os.environ.get("HTTPX_UI_CHANNEL", "msedge"),
        default_admin_port=default_port,
        docker_bin=os.environ.get("HTTPX_DOCKER_BIN", ""),
    )


def repo_root_for_tests() -> Path:
    """Return the ``new/`` repository root (independent of ``HTTPX_REPO_ROOT``)."""
    return _RUNTIME_ROOT
