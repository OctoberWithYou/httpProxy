"""Tag-aware unittest runner for the TSE/QA E2E suites.

Features
  * ``@tag("auth", "p0")`` decorator on test methods (or classes) - see tests/common/README.md
  * discover tests from ``tests/e2e`` (override with ``--start-dir``)
  * selection: ``--tags a,b`` (OR), ``--exclude-tags c,d``; ``ban_long`` is excluded
    by default and only runs with ``--run-ban-long`` (or HTTPX_RUN_BAN_LONG=1)
  * per-test JSON results (runner-results.json) consumed by tests/acceptance/summarize.py
  * exit codes: 0 all passed (skips allowed but reported), 1 failures/errors, 5 no tests found

This runner is intentionally dependency-free (stdlib only) and works both when
invoked directly (``python tests/common/runner.py``) and via ``run_suite.py``.
"""
from __future__ import annotations

import argparse
import json
import os
import sys
import time
import unittest
from pathlib import Path
from typing import Iterable

_COMMON_DIR = Path(__file__).resolve().parent
if str(_COMMON_DIR) not in sys.path:
    sys.path.insert(0, str(_COMMON_DIR))
_FIXTURES_DIR = _COMMON_DIR.parent / "fixtures"
if str(_FIXTURES_DIR) not in sys.path:
    sys.path.insert(0, str(_FIXTURES_DIR))

from config import BAN_LONG_TAG, load_config


def tag(*tags: str):
    """Attach selection tags to a test method or TestCase class."""
    def decorator(obj):
        existing = list(getattr(obj, "_httpx_tags", ()))
        for item in tags:
            if item not in existing:
                existing.append(item)
        obj._httpx_tags = tuple(existing)
        return obj
    return decorator


def collect_tags(test: unittest.TestCase) -> set[str]:
    tags: set[str] = set(getattr(type(test), "_httpx_tags", ()))
    method = getattr(test, test._testMethodName, None)
    tags.update(getattr(method, "_httpx_tags", ()))
    return tags


def iter_tests(suite: unittest.TestSuite) -> Iterable[unittest.TestCase]:
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from iter_tests(item)
        else:
            yield item


def flatten_suite(suite: unittest.TestSuite) -> unittest.TestSuite:
    flat = unittest.TestSuite()
    for test in iter_tests(suite):
        flat.addTest(test)
    return flat


def select_tests(
    suite: unittest.TestSuite, include_tags: set[str], exclude_tags: set[str], *, run_ban_long: bool = False,
) -> tuple[unittest.TestSuite, list[dict]]:
    """Filter a suite by tags; returns (selected suite, excluded metadata)."""
    selected = unittest.TestSuite()
    excluded: list[dict] = []
    for test in iter_tests(suite):
        tags = collect_tags(test)
        reason = None
        if BAN_LONG_TAG in tags and not run_ban_long:
            reason = "ban_long requires --run-ban-long"
        elif tags & exclude_tags:
            reason = "excluded by --exclude-tags: " + ",".join(sorted(tags & exclude_tags))
        elif include_tags and not (tags & include_tags):
            reason = "no requested tag"
        if reason:
            excluded.append({"id": test.id(), "tags": sorted(tags), "reason": reason})
        else:
            selected.addTest(test)
    return selected, excluded


class RecordingTextResult(unittest.TextTestResult):
    """TextTestResult that also records a JSON-friendly entry per test."""

    def __init__(self, stream, descriptions, verbosity):  # noqa: D107 - unittest signature
        super().__init__(stream, descriptions, verbosity)
        self.records: list[dict] = []
        self._starts: dict[int, float] = {}

    # -- internal ------------------------------------------------------------
    def _start(self, test: unittest.TestCase) -> None:
        self._starts[id(test)] = time.monotonic()

    def _duration_ms(self, test: unittest.TestCase) -> float:
        return round((time.monotonic() - self._starts.pop(id(test), time.monotonic())) * 1000.0, 2)

    def _record(self, test: unittest.TestCase, status: str, message: str = "") -> None:
        tc = getattr(test, "TC_ID", None) or getattr(type(test), "TC_ID", None)
        reqs = getattr(test, "REQUIREMENTS", None) or getattr(type(test), "REQUIREMENTS", ()) or ()
        if isinstance(reqs, str):
            reqs = (reqs,)
        self.records.append({
            "id": test.id(),
            "tc": tc,
            "requirements": list(reqs),
            "tags": sorted(collect_tags(test)),
            "status": status,
            "durationMs": self._duration_ms(test),
            "message": message[:2000],
        })

    # -- TestResult overrides ------------------------------------------------
    def startTest(self, test):  # noqa: N802 - unittest API
        self._start(test)
        super().startTest(test)

    def addSuccess(self, test):  # noqa: N802
        super().addSuccess(test)
        self._record(test, "PASS")

    def addFailure(self, test, err):  # noqa: N802
        super().addFailure(test, err)
        self._record(test, "FAIL", self._exc_info_to_string(err, test))

    def addError(self, test, err):  # noqa: N802
        super().addError(test, err)
        self._record(test, "FAIL", self._exc_info_to_string(err, test))

    def addSkip(self, test, reason):  # noqa: N802
        super().addSkip(test, reason)
        self._record(test, "SKIP", str(reason))

    def addExpectedFailure(self, test, err):  # noqa: N802
        super().addExpectedFailure(test, err)
        self._record(test, "PASS", "expected failure")

    def addUnexpectedSuccess(self, test):  # noqa: N802
        super().addUnexpectedSuccess(test)
        self._record(test, "FAIL", "unexpected success")


def discover_suites(start_dirs: list[Path], pattern: str, loader: unittest.TestLoader) -> tuple[unittest.TestSuite, list[str]]:
    suite = unittest.TestSuite()
    notices: list[str] = []
    for start in start_dirs:
        if not start.is_dir():
            notices.append(f"start dir not found (skipped): {start}")
            continue
        found = loader.discover(str(start), pattern=pattern)
        count = sum(1 for _ in iter_tests(found))
        if count == 0:
            notices.append(f"no tests matched in {start}")
        suite.addTests(found)
    return flatten_suite(suite), notices


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Tag-aware unittest runner for httpProxy E2E suites")
    parser.add_argument("--tags", default="", help="comma separated tags to include (OR); empty = all")
    parser.add_argument("--exclude-tags", default="", help="comma separated tags to exclude")
    parser.add_argument("--run-ban-long", action="store_true", help="also run tests tagged ban_long (real 60s waits)")
    parser.add_argument("--start-dir", action="append", default=[], help="suite directory (repeatable); default tests/e2e")
    parser.add_argument("--pattern", default="test_*.py", help="unittest discovery pattern")
    parser.add_argument("--run-id", default="", help="artifact run id (default HTTPX_RUN_ID or generated)")
    parser.add_argument("--results-json", default="", help="output results file (default <artifacts>/<run>/runner-results.json)")
    parser.add_argument("--list-tags", action="store_true", help="only list discovered tests/tags and exit")
    parser.add_argument("--fail-fast", action="store_true", help="stop on first failure/error")
    parser.add_argument("--verbosity", type=int, default=2)
    args = parser.parse_args(argv)

    cfg = load_config(run_id=args.run_id or None)
    include = {t.strip() for t in args.tags.split(",") if t.strip()}
    exclude = {t.strip() for t in args.exclude_tags.split(",") if t.strip()}
    run_ban_long = bool(args.run_ban_long or os.environ.get("HTTPX_RUN_BAN_LONG", "").strip() in ("1", "true", "yes"))
    start_dirs = [Path(p).resolve() for p in args.start_dir] if args.start_dir else [cfg.tests_dir / "e2e"]

    loader = unittest.TestLoader()
    # Discovery needs the repository root on sys.path so tests can `from tests.common import ...`.
    if str(cfg.new_root) not in sys.path:
        sys.path.insert(0, str(cfg.new_root))
    suite, notices = discover_suites(start_dirs, args.pattern, loader)
    for notice in notices:
        print(f"[runner] {notice}")
    all_tests = list(iter_tests(suite))
    selected, excluded = select_tests(suite, include, exclude, run_ban_long=run_ban_long)

    if args.list_tags:
        tag_counts: dict[str, int] = {}
        for test in all_tests:
            for t in collect_tags(test):
                tag_counts[t] = tag_counts.get(t, 0) + 1
        print(json.dumps({
            "runId": cfg.run_id, "discovered": len(all_tests), "selected": selected.countTestCases(),
            "tagCounts": dict(sorted(tag_counts.items())),
            "tests": [{"id": t.id(), "tags": sorted(collect_tags(t)), "tc": getattr(t, "TC_ID", None)} for t in all_tests],
            "excluded": len(excluded),
        }, ensure_ascii=True, indent=2))
        return 0

    if selected.countTestCases() == 0:
        print(f"[runner] NO TESTS SELECTED (discovered={len(all_tests)}; include={sorted(include)} exclude={sorted(exclude)})")
        # Still write an empty result file so summarize can report "not run" honestly.
        _write_results(args, cfg, [], excluded, notices, 0)
        return 5

    runner = unittest.TextTestRunner(
        verbosity=args.verbosity, resultclass=RecordingTextResult, failfast=args.fail_fast,
        stream=sys.stdout,
    )
    started = time.time()
    result: RecordingTextResult = runner.run(selected)  # type: ignore[assignment]
    finished = time.time()
    _write_results(args, cfg, result.records, excluded, notices, finished - started, started=started, finished=finished)
    failed = len(result.failures) + len(result.errors)
    skipped = len(result.skipped)
    print(f"[runner] run={cfg.run_id} total={result.testsRun} failed={failed} skipped={skipped} duration={finished - started:.1f}s")
    if args.results_json:
        print(f"[runner] results: {args.results_json}")
    else:
        print(f"[runner] results: {cfg.run_dir / 'runner-results.json'}")
    return 0 if result.wasSuccessful() else 1


def _write_results(
    args, cfg, records: list[dict], excluded: list[dict], notices: list[str], duration: float,
    *, started: float | None = None, finished: float | None = None,
) -> None:
    target = Path(args.results_json) if args.results_json else (cfg.run_dir / "runner-results.json")
    target.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "runId": cfg.run_id,
        "kind": "runner-results",
        "startedAt": started or time.time(),
        "finishedAt": finished or time.time(),
        "durationSeconds": round(duration, 2),
        "selectedTags": [t for t in args.tags.split(",") if t.strip()],
        "excludedTags": [t for t in args.exclude_tags.split(",") if t.strip()],
        "runBanLong": bool(args.run_ban_long),
        "notices": notices,
        "tests": records,
        "excluded": excluded,
    }
    target.write_text(json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8")


if __name__ == "__main__":
    sys.exit(main())
