"""Shared fixtures package (mock target, controllable TCP relay, HPX3 frame helper, docker/)."""
from __future__ import annotations

import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_COMMON = _HERE.parent / "common"
for _p in (str(_HERE), str(_COMMON)):
    if _p not in sys.path:
        sys.path.insert(0, _p)