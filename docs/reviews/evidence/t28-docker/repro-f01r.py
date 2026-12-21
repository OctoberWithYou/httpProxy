#!/usr/bin/env python3
"""TSE independent reproduction of t19 F-01-R / t24 fix (t28 verification).

Drives the REAL DockerE2E.login() path in tests/acceptance/docker_e2e.py with
subprocess.run mocked to return a realistic probe_tool.py login response
(compact JSON whose `text` field is the escaped JSON response body containing
csrfToken). No Docker CLI, container, image or network call is made. All output
(transcript/artifacts) is written below docs/reviews/evidence/t28-docker/.
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
import types
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[4]          # D:\proxy\new
EVID = ROOT / "docs" / "reviews" / "evidence" / "t28-docker"
sys.path[:0] = [str(ROOT / "tests" / "common"), str(ROOT / "tests" / "acceptance"), str(ROOT / "tests" / "fixtures")]

import docker_e2e  # noqa: E402
import docker_env  # noqa: E402
import secret_scan  # noqa: E402


def main() -> int:
    cookie = "REPROCOOKIESESSION1234567890"
    csrf = "REPROCSRFTOKEN1234567890"
    body = json.dumps({"user": {"username": "admin", "role": "admin"}, "csrfToken": csrf,
                       "expiresAt": "2026-12-21T00:00:00.000Z"}, separators=(",", ":"))
    probe_result = {
        "status": 200,
        "headers": [["Set-Cookie", f"httpx_admin_session={cookie}; Path=/; HttpOnly; SameSite=Strict"],
                    ["Content-Type", "application/json"]],
        "json": json.loads(body),
        "text": body,  # probe_tool.py puts the raw HTTP body here -> escaped again in the JSON output
        "setCookie": [f"httpx_admin_session={cookie}; Path=/; HttpOnly; SameSite=Strict"],
        "elapsedMs": 5.0,
    }
    probe_stdout = json.dumps(probe_result, ensure_ascii=True, separators=(",", ":")) + "\n"
    assert '\\"csrfToken\\":\\"' + csrf in probe_stdout, "fixture must contain escaped csrfToken"

    run_dir = EVID / "repro-run"
    shutil.rmtree(run_dir, ignore_errors=True)  # fresh evidence dir inside docs/reviews/evidence/t28-docker
    cfg = types.SimpleNamespace(run_id="t28-repro-01", new_root=ROOT, artifacts_root=EVID,
                                docker_bin=docker_env.find_docker() or "docker")
    status = docker_env.DockerStatus(available=True, level="READY", docker_bin=cfg.docker_bin)
    runner = docker_e2e.DockerE2E(cfg, status, run_dir)
    with mock.patch.object(docker_e2e.subprocess, "run",
                           return_value=subprocess.CompletedProcess(["docker"], 0, stdout=probe_stdout, stderr="")) as mocked:
        result = runner.login("admin-a", docker_e2e.DEFAULT_ADMIN_USER, docker_e2e.DEFAULT_ADMIN_PASSWORD)
    transcript = runner.transcript_path.read_text(encoding="utf-8")
    tokens = {
        "LOGIN_STATUS": result.get("status") == 200,
        "COOKIE_REMEMBERED": cookie in runner._secrets,
        "CSRF_REMEMBERED": csrf in runner._secrets,
        "SUBPROCESS_CALLS": mocked.call_count,
        "TRANSCRIPT_LEAK_CSRF_ESCAPED": ('\\"csrfToken\\":\\"' + csrf) in transcript,
        "TRANSCRIPT_LEAK_CSRF_PLAIN": ('"csrfToken":"' + csrf) in transcript or ('"csrfToken": "' + csrf) in transcript,
        "TRANSCRIPT_LEAK_COOKIE": cookie in transcript,
        "TRANSCRIPT_LEAK_PASSWORD": docker_e2e.DEFAULT_ADMIN_PASSWORD in transcript,
        "TRANSCRIPT_LEAK_TOKEN": runner.token in transcript,
        "HAS_SUPPRESSED_NOTE": "exec probe output suppressed; see sanitized probe summary" in transcript,
        "HAS_SANITIZED_PROBE": ("probe admin-a" in transcript) and ('\\"csrfToken\\":\\"***\\"' in transcript),
    }
    markers = [cookie, csrf, docker_e2e.DEFAULT_ADMIN_PASSWORD, runner.token]
    hits = secret_scan.scan_tree(run_dir, markers)
    tokens["ARTIFACTS_SCAN_HITS"] = len(hits)
    tokens["RAW_COMPACT_STDOUT_IN_TRANSCRIPT"] = ('"elapsedMs":5.0' in transcript) or ('"text":"' in transcript)
    for key, value in tokens.items():
        print(f"{key} {value}")
    ok = (tokens["LOGIN_STATUS"] and tokens["COOKIE_REMEMBERED"] and tokens["CSRF_REMEMBERED"]
          and tokens["SUBPROCESS_CALLS"] == 1
          and not tokens["TRANSCRIPT_LEAK_CSRF_ESCAPED"] and not tokens["TRANSCRIPT_LEAK_CSRF_PLAIN"]
          and not tokens["TRANSCRIPT_LEAK_COOKIE"] and not tokens["TRANSCRIPT_LEAK_PASSWORD"]
          and not tokens["TRANSCRIPT_LEAK_TOKEN"] and tokens["HAS_SUPPRESSED_NOTE"] and tokens["HAS_SANITIZED_PROBE"]
          and tokens["ARTIFACTS_SCAN_HITS"] == 0 and not tokens["RAW_COMPACT_STDOUT_IN_TRANSCRIPT"])
    print(f"TRANSCRIPT_PATH {runner.transcript_path.relative_to(ROOT).as_posix()}")
    print("REPRO_RESULT " + ("OK" if ok else "FAILED"))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())