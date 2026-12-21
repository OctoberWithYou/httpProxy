"""Heuristic test-code quality scanner (quality-gate.md TQ-01..TQ-04 assistance).

This is a *heuristic* pre-check for the mechanical parts of the test quality bar;
human review by SE/TSE is still required for readability, assertion quality and
structure.  It intentionally scans only test suites (default: tests/e2e and
tests/perf), not the TSE harness itself.

Checks
  python:   unittest.skip/skipIf/skipUnless decorators, self.skipTest(...),
            expectedFailure, empty test bodies ("def test_x(...): pass"),
            raise NotImplementedError inside tests, TODO/FIXME markers
  typescript: test.skip / test.fixme / test.only / describe.only / it.skip / xtest / xit
  results:  optional --results runner-results.json -> lists SKIPPED tests (final
            acceptance must have zero skipped tests)

Usage::
    python tests/acceptance/quality_scan.py
    python tests/acceptance/quality_scan.py --results tests/artifacts/<run>/runner-results.json
Exit 0 = no findings, 1 = findings, 2 = bad usage/missing path.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parent
_COMMON = _TESTS / "common"
if str(_COMMON) not in sys.path:
    sys.path.insert(0, str(_COMMON))
from config import load_config  # noqa: E402

PY_PATTERNS = [
    ("PY_SKIP_DECORATOR", re.compile(r"@\s*(?:unittest\.)?(?:skip|skipIf|skipUnless|expectedFailure)\b")),
    ("PY_SKIP_CALL", re.compile(r"\bself\.skipTest\s*\(")),
    ("PY_TODO_MARKER", re.compile(r"#\s*(?:TODO|FIXME|XXX|HACK)\b")),
    ("PY_NOT_IMPLEMENTED", re.compile(r"raise\s+NotImplementedError\b")),
]
PY_EMPTY_TEST = re.compile(r"def\s+(test_[A-Za-z0-9_]*)\s*\([^)]*\)[^:]*:\s*(?:#[^\n]*)?\n\s*(?:pass|\"\"\"[^\"]*\"\"\"|'''[^']*''')\s*(?:\n|$)")
TS_PATTERNS = [
    ("TS_SKIP_ONLY", re.compile(r"\b(?:test|it|describe)\.(?:skip|fixme|only)\s*\(")),
    ("TS_XTEST", re.compile(r"\b(?:xtest|xit|xdescribe)\s*\(")),
    ("TS_TODO_MARKER", re.compile(r"//\s*(?:TODO|FIXME|XXX|HACK)\b")),
]


def scan_file(path: Path) -> list[dict]:
    findings: list[dict] = []
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        return [{"file": str(path), "line": 0, "rule": "READ_ERROR", "detail": str(exc)}]
    lines = text.splitlines()
    is_ts = path.suffix.lower() in (".ts", ".tsx", ".js", ".jsx", ".mjs")
    patterns = TS_PATTERNS if is_ts else PY_PATTERNS
    for lineno, line in enumerate(lines, 1):
        for rule, pattern in patterns:
            if pattern.search(line):
                findings.append({"file": str(path), "line": lineno, "rule": rule, "detail": line.strip()[:160]})
    if not is_ts:
        for m in PY_EMPTY_TEST.finditer(text):
            lineno = text.count("\n", 0, m.start()) + 1
            findings.append({"file": str(path), "line": lineno, "rule": "PY_EMPTY_TEST", "detail": m.group(1)})
    return findings


def scan_paths(paths: list[Path]) -> tuple[int, list[dict]]:
    scanned = 0
    findings: list[dict] = []
    for base in paths:
        if not base.exists():
            continue
        files = [base] if base.is_file() else sorted(p for p in base.rglob("*") if p.is_file())
        for path in files:
            if path.suffix.lower() not in (".py", ".ts", ".tsx", ".js", ".jsx", ".mjs"):
                continue
            if "node_modules" in path.parts or "__pycache__" in path.parts:
                continue
            scanned += 1
            findings.extend(scan_file(path))
    return scanned, findings


def scan_results(results_json: Path) -> list[dict]:
    findings: list[dict] = []
    try:
        data = json.loads(results_json.read_text(encoding="utf-8"))
    except Exception as exc:
        return [{"file": str(results_json), "line": 0, "rule": "RESULTS_UNREADABLE", "detail": str(exc)}]
    for item in data.get("tests", []):
        if str(item.get("status", "")).upper() in ("SKIP", "SKIPPED"):
            findings.append({
                "file": str(results_json), "line": 0, "rule": "SKIPPED_TEST",
                "detail": f"{item.get('id')}: {str(item.get('message', ''))[:140]}",
            })
    return findings


def main(argv: list[str] | None = None) -> int:
    cfg = load_config()
    parser = argparse.ArgumentParser(description="Heuristic test-quality scan (skips, empty tests, TODO markers)")
    parser.add_argument("--path", action="append", default=[], help="file/dir to scan (default tests/e2e and tests/perf)")
    parser.add_argument("--results", default="", help="runner-results.json: report SKIPPED tests as findings")
    parser.add_argument("--json-out", default="")
    args = parser.parse_args(argv)
    paths = [Path(p) for p in args.path] if args.path else [cfg.tests_dir / "e2e", cfg.tests_dir / "perf"]
    scanned, findings = scan_paths(paths)
    if args.results:
        findings.extend(scan_results(Path(args.results)))
    if not scanned and not args.results:
        print("QUALITY_SCAN_NOTE: no test targets found yet (tests/e2e and tests/perf not populated); nothing to scan")
    out = {"scannedFiles": scanned, "findings": findings, "targets": [str(p) for p in paths]}
    if args.json_out:
        Path(args.json_out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json_out).write_text(json.dumps(out, ensure_ascii=False, indent=2), encoding="utf-8")
    for f in findings:
        loc = f"{f['file']}:{f['line']}" if f.get("line") else f["file"]
        print(f"FINDING [{f['rule']}] {loc} :: {f['detail']}")
    print(f"QUALITY_SCAN: {'OK' if not findings else 'FINDINGS'} scanned_files={scanned} findings={len(findings)}")
    print("NOTE: heuristic only; SE/TSE must still review readability, assertion independence and structure (TQ-01..TQ-04).")
    return 0 if not findings else 1


if __name__ == "__main__":
    sys.exit(main())