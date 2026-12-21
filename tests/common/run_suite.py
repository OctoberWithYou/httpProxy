"""Compatibility alias: ``run_suite.py`` == ``runner.py`` (see test-plan section 9.2)."""
from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from runner import main  # noqa: E402

if __name__ == "__main__":
    sys.exit(main())