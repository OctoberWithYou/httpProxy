"""Acceptance orchestration package (TSE-owned): matrix check, summarize, profiles, Docker E2E, origin guard."""
from __future__ import annotations

import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parent
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)