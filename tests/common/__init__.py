"""Shared test infrastructure for the httpProxy Rust/Next.js rewrite (TSE-owned).

Layout (aligned with docs/test-plan.md v1.2 and docs/wbs-wave2.md):
    tests/common      reusable harness (config, HTTP/TLS client, PKI, probes, runner, ...)
    tests/fixtures    shared test doubles (mock target, TCP relay, HPX3 frame helper, docker/)
    tests/acceptance  matrix checker, report summarizer, profile orchestrator, docker scenarios

Run any module as a plain script (``python tests/common/runner.py``) or import it
after putting ``tests/common`` and ``tests/fixtures`` on ``sys.path`` (importing this
package does that automatically for ``tests.common.*`` imports).
"""
from __future__ import annotations

import sys
from pathlib import Path

_COMMON_DIR = Path(__file__).resolve().parent
_FIXTURES_DIR = _COMMON_DIR.parent / "fixtures"
for _p in (str(_COMMON_DIR), str(_FIXTURES_DIR)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

__all__ = ["COMMON_DIR", "FIXTURES_DIR"]
COMMON_DIR = _COMMON_DIR
FIXTURES_DIR = _FIXTURES_DIR