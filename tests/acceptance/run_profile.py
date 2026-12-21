"""Acceptance profile orchestrator (skeleton that becomes the final acceptance driver).

Profiles (docs/test-plan.md sections 6 and 9):
    smoke       S1-S4 smoke subset (runner --tags smoke) + optional Playwright smoke
    p0          all P0-tagged suites + UI specs (if present) + summary
    full        all E2E suites (ban_long excluded unless --run-ban-long) + UI + origin guard + summary
    acceptance  full + ban_long + perf + quality gate (--with-quality) + strict matrix/results gate
    docker      optional isolated-network Docker scenarios (degrades to SKIP, never PASS)

Exit codes:
    0  every required step PASS/SKIP(non-required) and (for acceptance) the strict gate passed
    1  a required step FAILED or the acceptance gate failed (tests failed / first-release gaps)
    2  blocked by preflight (missing binaries/web export or tools) - nothing was executed
    3  docker profile only: Docker unavailable -> cases recorded SKIP (DEGRADED; NOT a pass)

Steps that need missing optional assets (Playwright project, perf script, tests/e2e suites)
are recorded as SKIP with an explicit note; they never become PASS.
"""
from __future__ import annotations

import argparse
import json
import re
import shutil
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
from config import Config, load_config  # noqa: E402
from docker_env import probe_docker  # noqa: E402
import harness  # noqa: E402

PROFILES: dict[str, dict[str, Any]] = {
    "smoke": {"runner": ["--tags", "smoke"], "playwright": True, "perf": False, "origin": False,
              "strict": False, "run_ban_long": False, "docker": False,
              "description": "S1-S4 smoke subset (fast feedback for a new build)"},
    "p0": {"runner": ["--tags", "p0"], "playwright": True, "perf": False, "origin": False,
           "strict": False, "run_ban_long": False, "docker": False,
           "description": "all P0-tagged suites + summary (ban_long only with --run-ban-long)"},
    "full": {"runner": [], "playwright": True, "perf": False, "origin": True,
             "strict": False, "run_ban_long": False, "docker": False,
             "description": "all E2E suites (ban_long excluded unless --run-ban-long) + UI + origin guard"},
    "acceptance": {"runner": [], "playwright": True, "perf": True, "origin": True,
                   "strict": True, "run_ban_long": True, "docker": False,
                   "description": "full + ban_long + perf + strict matrix/results gate (use --with-quality for code quality)"},
    "docker": {"runner": False, "playwright": False, "perf": False, "origin": False,
               "strict": False, "run_ban_long": False, "docker": True,
               "description": "optional Docker isolated-network scenarios (SKIP/BLOCKED when Docker is unavailable)"},
}


def _now() -> str:
    return datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


RUN_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$")


def _safe_run_id(run_id: str) -> str:
    """Run-id is used as an artifacts sub-directory: enforce a strict whitelist."""
    if not RUN_ID_RE.fullmatch(run_id or "") or ".." in (run_id or ""):
        raise ValueError("invalid --run-id: must match ^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$ without '..'")
    return run_id


def _powershell_cargo(cfg: Config, *cargo_args: str) -> list[str]:
    return ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(cfg.cargo_ps1), *cargo_args]


def _tail(text: str, limit: int = 2500) -> str:
    return text if len(text) <= limit else "..." + text[-limit:]


class Orchestrator:
    def __init__(self, cfg: Config, profile: str, run_id: str, args) -> None:
        self.cfg = cfg
        self.profile_name = profile
        self.profile = PROFILES[profile]
        self.run_id = run_id
        self.args = args
        self.run_dir = cfg.artifacts_root / run_id
        self.logs_dir = self.run_dir / "logs"
        self.run_dir.mkdir(parents=True, exist_ok=True)
        self.logs_dir.mkdir(parents=True, exist_ok=True)
        self.steps: list[dict] = []

    # -- logging -------------------------------------------------------------
    def log(self, message: str) -> None:
        line = f"[{_now()}] {message}"
        print(line, flush=True)
        with open(self.run_dir / "orchestrator.log", "a", encoding="utf-8") as fh:
            fh.write(line + "\n")

    # -- step execution ------------------------------------------------------
    def run_step(self, name: str, cmd: list[str], *, cwd: Path | None = None, timeout: float | None = None,
                 required: bool = True, ok_codes: tuple[int, ...] = (0,), env: dict | None = None) -> dict:
        log_path = self.logs_dir / f"{name}.log"
        started = time.time()
        if timeout is None:
            timeout = 3600.0
        try:
            proc = subprocess.run([str(c) for c in cmd], cwd=str(cwd or self.cfg.new_root), env=env,
                                  capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=timeout)
            rc, out, err = proc.returncode, proc.stdout or "", proc.stderr or ""
        except FileNotFoundError as exc:
            rc, out, err = 127, "", f"executable not found: {exc}"
        except subprocess.TimeoutExpired as exc:
            rc, out, err = 124, exc.stdout or "" if isinstance(exc.stdout, str) else "", f"timed out after {timeout}s"
        duration = round(time.time() - started, 2)
        log_path.write_text(f"$ {' '.join(str(c) for c in cmd)}\n\n--- stdout ---\n{out}\n--- stderr ---\n{err}\n", encoding="utf-8")
        if rc in ok_codes:
            status = "PASS" if rc == 0 else ("SKIP" if rc == 5 else "WARN")
        elif rc == 5:
            status = "SKIP"
        else:
            status = "FAIL"
        step = {"name": name, "command": [str(c) for c in cmd], "cwd": str(cwd or self.cfg.new_root), "exitCode": rc,
                "status": status, "required": required, "durationSeconds": duration, "log": str(log_path)}
        self.steps.append(step)
        self.log(f"STEP {name}: {status} (exit={rc}, {duration}s) log={log_path}")
        if out.strip():
            print(_tail(out.strip(), 1800))
        if err.strip() and rc != 0:
            print("[stderr] " + _tail(err.strip(), 1200))
        return step

    # -- preflight -----------------------------------------------------------
    def preflight(self) -> dict:
        cfg = self.cfg
        docker = probe_docker(cfg.docker_bin or None)
        issues: list[str] = []
        notes: list[str] = []
        if self.profile_name == "docker":
            return {"ok": True, "issues": [], "notes": ["docker profile does not require local binaries"],
                    "docker": docker.to_dict(), "serverBinary": cfg.server_available, "clientBinary": cfg.client_available,
                    "webOut": cfg.web_available, "checkedAt": _now()}
        if not cfg.server_available:
            issues.append(f"server binary missing: {cfg.server_bin} (run scripts\\cargo.ps1 build --release --locked)")
        if not cfg.client_available:
            issues.append(f"client binary missing: {cfg.client_bin} (run scripts\\cargo.ps1 build --release --locked)")
        if not cfg.cargo_ps1.is_file():
            notes.append(f"cargo wrapper missing: {cfg.cargo_ps1} (unit/quality steps will SKIP/FAIL if requested)")
        if not cfg.web_available and self.profile.get("playwright"):
            notes.append(f"web export missing: {cfg.web_out / 'index.html'} (Playwright step will be skipped/marked SKIP)")
        info = {
            "ok": not issues, "issues": issues, "notes": notes, "checkedAt": _now(),
            "profile": self.profile_name, "runId": self.run_id,
            "serverBinary": cfg.server_available, "clientBinary": cfg.client_available, "webOut": cfg.web_available,
            "docker": docker.to_dict(), "env": harness.collect_env_info(cfg),
        }
        (self.run_dir / "preflight.json").write_text(json.dumps(info, ensure_ascii=False, indent=2), encoding="utf-8")
        return info

    # -- quality gate --------------------------------------------------------
    def quality_steps(self) -> dict:
        """Run mechanical quality commands from docs/quality-gate.md section 7 (provisional mapping)."""
        cfg = self.cfg
        results: list[dict] = []
        if cfg.cargo_ps1.is_file():
            commands = [
                ("rust_fmt", ["fmt", "--all", "--", "--check"]),
                ("rust_clippy", ["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
                ("rust_test", ["test", "--workspace", "--locked"]),
                ("rust_build_release_locked", ["build", "--release", "--locked"]),
            ]
            for name, cargo_args in commands:
                results.append(self.run_step(f"quality_{name}", _powershell_cargo(cfg, *cargo_args), timeout=3600))
        else:
            results.append({"name": "quality_rust", "status": "SKIP", "exitCode": None,
                            "note": "scripts\\cargo.ps1 missing"})
        web_pkg = cfg.new_root / "web" / "package.json"
        if web_pkg.is_file():
            npm = shutil.which("npm") or "npm"
            web_dir = cfg.new_root / "web"
            for name, npm_args in (("npm_ci", ["ci"]), ("typecheck", ["run", "typecheck"]),
                                   ("lint", ["run", "lint"]), ("build", ["run", "build"])):
                results.append(self.run_step(f"quality_web_{name}", [npm, *npm_args], cwd=web_dir, timeout=1800))
        else:
            results.append({"name": "quality_web", "status": "SKIP", "exitCode": None,
                            "note": "web/package.json not present yet"})
        scan = self.run_step("quality_scan", [sys.executable, str(_HERE / "quality_scan.py"),
                                               "--json-out", str(self.run_dir / "quality-scan.json")],
                             required=False)
        results.append(scan)
        if (self.run_dir / "runner-results.json").is_file():
            res_scan = self.run_step("quality_scan_results", [sys.executable, str(_HERE / "quality_scan.py"),
                                                               "--results", str(self.run_dir / "runner-results.json")],
                                     required=False)
            results.append(res_scan)
        payload = {
            "generatedAt": _now(), "note": "provisional command mapping from docs/quality-gate.md section 7; sync with SE quality-gate before signing",
            "steps": results,
            "allPassed": all(s.get("status") in ("PASS", "SKIP") for s in results) and
                         all(s.get("status") == "PASS" for s in results if s.get("name", "").startswith("quality_rust")
                             or s.get("name", "").startswith("quality_web")),
        }
        (self.run_dir / "quality.json").write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")
        return payload

    # -- plan/dry-run --------------------------------------------------------
    def planned_commands(self) -> list[dict]:
        cfg = self.cfg
        plan: list[dict] = []
        if self.profile_name == "docker":
            plan.append({"name": "docker_e2e", "command": [sys.executable, str(_HERE / "docker_e2e.py"), "--scenario",
                                                           getattr(self.args, "scenario", "all") or "all", "--run-id", self.run_id]})
            return plan
        if self.args.with_unit:
            plan.append({"name": "cargo_test_unit", "command": _powershell_cargo(cfg, "test", "--workspace", "--locked")})
        if self.args.with_quality:
            plan.append({"name": "quality_gate", "command": "rust fmt --check; clippy -D warnings; test --locked; build --release --locked; web npm ci/typecheck/lint/build; quality_scan"})
        runner_args = [sys.executable, str(cfg.common_dir / "runner.py"), "--run-id", self.run_id,
                       "--results-json", str(self.run_dir / "runner-results.json"), *self.profile.get("runner", [])]
        if self.args.run_ban_long or self.profile.get("run_ban_long"):
            runner_args.append("--run-ban-long")
        plan.append({"name": "runner", "command": runner_args})
        if self.profile.get("playwright"):
            plan.append({"name": "playwright", "command": "npx playwright test (cwd tests/e2e/ui/playwright; skipped if not present)"})
        if self.profile.get("perf"):
            plan.append({"name": "perf", "command": [shutil.which("node") or "node", str(cfg.tests_dir / "perf" / "baseline.mjs")]})
        if self.profile.get("origin"):
            plan.append({"name": "origin_guard", "command": [sys.executable, str(_HERE / "origin_guard.py")]})
        plan.append({"name": "summarize", "command": [sys.executable, str(_HERE / "summarize.py"), "--run-id", self.run_id]})
        if self.profile.get("strict"):
            plan.append({"name": "check_matrix_strict", "command": [sys.executable, str(_HERE / "check_matrix.py"),
                                                                     "--results", str(self.run_dir / "report.json"), "--strict-results"]})
        return plan

    # -- main orchestration --------------------------------------------------
    def execute(self) -> int:
        cfg, profile = self.cfg, self.profile
        if profile.get("docker") and not profile.get("runner"):
            return self.execute_docker_only()
        pre = self.preflight()
        if not pre["ok"]:
            for issue in pre["issues"]:
                self.log("PREFLIGHT BLOCKED: " + issue)
            self.steps.append({"name": "preflight", "status": "FAIL", "required": True, "issues": pre["issues"]})
            # Still produce a report skeleton (all NOT RUN) so consumers see the run state.
            self.run_step("summarize", [sys.executable, str(_HERE / "summarize.py"), "--run-id", self.run_id], required=False)
            self._write_orchestration("BLOCKED_PREFLIGHT", exit_code=2)
            return 2
        self.steps.append({"name": "preflight", "status": "PASS", "required": True})
        for note in pre.get("notes", []):
            self.log("preflight note: " + note)
        # Snapshot build fingerprint + env.
        harness.build_fingerprint(cfg, run_dir=self.run_dir)
        if self.args.with_unit:
            self.run_step("cargo_test_unit", _powershell_cargo(cfg, "test", "--workspace", "--locked"), timeout=3600)
        quality = None
        if self.args.with_quality:
            quality = self.quality_steps()
        runner_args = [sys.executable, str(cfg.common_dir / "runner.py"), "--run-id", self.run_id,
                       "--results-json", str(self.run_dir / "runner-results.json"), *profile.get("runner", [])]
        if self.args.run_ban_long or profile.get("run_ban_long"):
            runner_args.append("--run-ban-long")
        runner_step = self.run_step("runner", runner_args, required=True, ok_codes=(0, 5))
        if profile.get("playwright"):
            pw_dir = cfg.tests_dir / "e2e" / "ui" / "playwright"
            if (pw_dir / "package.json").is_file():
                npx = shutil.which("npx") or "npx"
                self.run_step("playwright", [npx, "playwright", "test"], cwd=pw_dir, required=False, timeout=3600)
            else:
                self.steps.append({"name": "playwright", "status": "SKIP", "required": False,
                                   "note": f"Playwright project not present at {pw_dir}"})
                self.log(f"STEP playwright: SKIP ({pw_dir} not present)")
        if profile.get("perf"):
            perf_script = cfg.tests_dir / "perf" / "baseline.mjs"
            if perf_script.is_file():
                self.run_step("perf", [shutil.which("node") or "node", str(perf_script), "--out",
                                       str(self.run_dir / "perf"), "--run-id", self.run_id], required=False, timeout=1800)
            else:
                self.steps.append({"name": "perf", "status": "SKIP", "required": False, "note": f"missing {perf_script}"})
                self.log(f"STEP perf: SKIP ({perf_script} not present)")
        if self.args.with_docker and not profile.get("docker"):
            docker_cmd = [sys.executable, str(_HERE / "docker_e2e.py"), "--scenario", self.args.scenario or "all",
                          "--run-id", self.run_id, "--results-json", str(self.run_dir / "docker-results.json")]
            step = self.run_step("docker_optional", docker_cmd, required=False, ok_codes=(0, 3, 5))
            if step["exitCode"] == 3:
                step["status"] = "SKIP"
                step["note"] = "Docker unavailable -> cases recorded SKIP (never PASS)"
        if profile.get("origin"):
            self.run_step("origin_guard", [sys.executable, str(_HERE / "origin_guard.py"),
                                           "--json-out", str(self.run_dir / "origin-guard.json")], required=True)
        # Always produce the report after test steps.
        self.run_step("summarize", [sys.executable, str(_HERE / "summarize.py"), "--run-id", self.run_id], required=False)
        gate_rc = 0
        if profile.get("strict"):
            gate = self.run_step("check_matrix_strict", [sys.executable, str(_HERE / "check_matrix.py"),
                                                          "--results", str(self.run_dir / "report.json"), "--strict-results"],
                                 required=True)
            if gate["exitCode"] != 0:
                gate_rc = 1
        failed_required = [s for s in self.steps if s.get("required") and s.get("status") == "FAIL"]
        if quality is not None and not quality.get("allPassed", False):
            failed_required.append({"name": "quality_gate"})
        overall = "PASS" if not failed_required and gate_rc == 0 else "FAIL"
        exit_code = 0 if overall == "PASS" else 1
        self._write_orchestration(overall, exit_code=exit_code)
        self.log(f"ORCHESTRATION {overall} profile={self.profile_name} run={self.run_id} exit={exit_code}")
        return exit_code

    def execute_docker_only(self) -> int:
        docker_cmd = [sys.executable, str(_HERE / "docker_e2e.py"), "--scenario", self.args.scenario or "all",
                      "--run-id", self.run_id, "--results-json", str(self.run_dir / "docker-results.json")]
        step = self.run_step("docker_e2e", docker_cmd, required=True, ok_codes=(0, 3))
        degraded = step["exitCode"] == 3
        if degraded:
            step["status"] = "SKIP"
            step["note"] = "Docker unavailable -> SKIP records written; NOT a pass"
            self.log("DOCKER DEGRADED: cases recorded SKIP/BLOCKED(ENV); this run is NOT a pass")
        self.run_step("summarize", [sys.executable, str(_HERE / "summarize.py"), "--run-id", self.run_id], required=False)
        overall = "DEGRADED_SKIP" if degraded else ("PASS" if step["status"] == "PASS" else "FAIL")
        exit_code = 3 if degraded else (0 if step["status"] == "PASS" else 1)
        self._write_orchestration(overall, exit_code=exit_code)
        self.log(f"ORCHESTRATION {overall} profile=docker run={self.run_id} exit={exit_code}")
        return exit_code

    def _write_orchestration(self, overall: str, *, exit_code: int) -> None:
        payload = {
            "runId": self.run_id, "profile": self.profile_name, "overall": overall, "exitCode": exit_code,
            "generatedAt": _now(), "steps": self.steps,
            "signoffNote": "Orchestration result is NOT a signoff. Final acceptance needs owner self-check -> SE review pass -> TSE verification -> PM signature (docs/quality-gate.md).",
        }
        (self.run_dir / "orchestration.json").write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Acceptance profile orchestrator (smoke/p0/full/acceptance/docker)")
    parser.add_argument("--profile", default="smoke", choices=sorted(PROFILES))
    parser.add_argument("--run-id", default="")
    parser.add_argument("--dry-run", action="store_true", help="print planned steps without executing (works with missing binaries)")
    parser.add_argument("--with-unit", action="store_true", help="also run cargo test --workspace --locked")
    parser.add_argument("--with-quality", action="store_true", help="run quality-gate mechanical commands (fmt/clippy/test/build/web/quality_scan)")
    parser.add_argument("--with-docker", action="store_true", help="also run optional Docker isolated-network scenarios (degrade to SKIP)")
    parser.add_argument("--run-ban-long", action="store_true", help="include real 60s ban-long tests")
    parser.add_argument("--scenario", default="", help="Docker scenario for docker profile/--with-docker (all|cross|disconnect|multi|ban)")
    args = parser.parse_args(argv)
    cfg = load_config(run_id=args.run_id or None)
    try:
        _safe_run_id(cfg.run_id)
    except ValueError as exc:
        print(f"run_profile: {exc}", file=sys.stderr)
        return 2
    runner = Orchestrator(cfg, args.profile, cfg.run_id, args)
    if args.dry_run:
        plan = {"runId": cfg.run_id, "profile": args.profile, "description": PROFILES[args.profile]["description"],
                "dockerProbe": probe_docker(cfg.docker_bin or None).to_dict(),
                "steps": runner.planned_commands(),
                "note": "dry-run only; no tests executed and nothing is marked PASS"}
        (runner.run_dir).mkdir(parents=True, exist_ok=True)
        (runner.run_dir / "orchestration-plan.json").write_text(json.dumps(plan, ensure_ascii=False, indent=2), encoding="utf-8")
        print(json.dumps(plan, ensure_ascii=True, indent=2))
        return 0
    return runner.execute()


if __name__ == "__main__":
    sys.exit(main())
