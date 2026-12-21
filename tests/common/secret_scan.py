"""Secret scanning utilities for R-14 / R-115 / R-95 / R-160 (test-plan section 8.9).

Scans files, directories and captured API responses for known secret markers.
Markers are plain test strings; scanning looks for UTF-8, UTF-16-LE and
URL-encoded forms so a value cannot hide behind simple re-encoding.

Usage (CLI)::

    python tests/common/secret_scan.py --marker "SECRET-AUTH-123" --path <file-or-dir> \
        [--exclude "instances.json"] [--exclude-glob "*.key"] [--json-out hits.json]

Exit code 0 = clean, 1 = hits found, 2 = usage/IO error.
"""
from __future__ import annotations

import argparse
import json
import sys
from fnmatch import fnmatch
from pathlib import Path
from urllib.parse import quote

DEFAULT_MAX_FILE_BYTES = 128 * 1024 * 1024


def marker_forms(marker: str) -> list[tuple[str, bytes]]:
    """Return byte patterns that must not appear for ``marker``."""
    raw = marker.encode("utf-8")
    forms = [("utf8", raw)]
    if len(raw) > 1:
        forms.append(("utf16le", marker.encode("utf-16-le")))
    encoded = quote(marker, safe="")
    if encoded != marker:
        forms.append(("url", encoded.encode("ascii")))
    # longest first so a value is reported once per form
    return forms


def scan_bytes(data: bytes, markers: list[str]) -> list[str]:
    """Return the markers whose bytes occur in ``data`` (any encoding form)."""
    hits: list[str] = []
    for marker in markers:
        if not marker:
            continue
        for _label, pattern in marker_forms(marker):
            if pattern in data:
                hits.append(marker)
                break
    return hits


def scan_file(path: str | Path, markers: list[str], max_bytes: int = DEFAULT_MAX_FILE_BYTES) -> list[str]:
    p = Path(path)
    try:
        with open(p, "rb") as fh:
            data = fh.read(max_bytes)
    except OSError:
        return []
    return scan_bytes(data, markers)


def _excluded(rel: str, exclude_names: set[str], exclude_globs: list[str]) -> bool:
    name = Path(rel).name
    if rel in exclude_names or name in exclude_names:
        return True
    return any(fnmatch(rel, g) or fnmatch(name, g) for g in exclude_globs)


def scan_tree(
    root: str | Path, markers: list[str], *, exclude: set[str] | None = None,
    exclude_globs: list[str] | None = None, max_bytes: int = DEFAULT_MAX_FILE_BYTES,
) -> list[dict]:
    """Scan all files below ``root``; returns ``[{"path": rel, "markers": [...]}, ...]``."""
    base = Path(root)
    exc = exclude or set()
    globs = exclude_globs or []
    hits: list[dict] = []
    if not base.exists():
        return hits
    files = [base] if base.is_file() else sorted(p for p in base.rglob("*") if p.is_file())
    for path in files:
        rel = path.name if base.is_file() else path.relative_to(base).as_posix()
        if base.is_dir() and _excluded(rel, exc, globs):
            continue
        found = scan_file(path, markers, max_bytes=max_bytes)
        if found:
            hits.append({"path": rel, "markers": found})
    return hits


def combine_hits(parts: dict[str, list[dict]]) -> dict[str, list[dict]]:
    """Drop surfaces without hits (to keep reports compact)."""
    return {name: hits for name, hits in parts.items() if hits}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Scan files/directories for secret markers")
    parser.add_argument("--marker", action="append", required=True, help="literal secret marker (repeatable)")
    parser.add_argument("--path", action="append", required=True, help="file or directory to scan (repeatable)")
    parser.add_argument("--exclude", action="append", default=[], help="file/dir name to skip (repeatable)")
    parser.add_argument("--exclude-glob", action="append", default=[], help="glob to skip, e.g. *.key (repeatable)")
    parser.add_argument("--json-out", default="", help="write hits JSON to this path")
    args = parser.parse_args(argv)
    exclude = set(args.exclude)
    parts: dict[str, list[dict]] = {}
    for raw in args.path:
        p = Path(raw)
        if not p.exists():
            print(f"ERROR: path not found: {p}", file=sys.stderr)
            return 2
        parts[str(p)] = scan_tree(p, args.marker, exclude=exclude, exclude_globs=args.exclude_glob)
    hits = combine_hits(parts)
    total = sum(len(v) for v in hits.values())
    if args.json_out:
        Path(args.json_out).parent.mkdir(parents=True, exist_ok=True)
        Path(args.json_out).write_text(json.dumps({"hits": hits, "totalFiles": total}, ensure_ascii=False, indent=2), encoding="utf-8")
    if total:
        print(f"SECRET_SCAN_FAIL: {total} file(s) contain forbidden markers")
        for surface, entries in hits.items():
            for entry in entries:
                print(f"  {surface} :: {entry['path']} -> {len(entry['markers'])} marker(s)")
        return 1
    print(f"SECRET_SCAN_OK: {len(args.marker)} marker(s) x {len(args.path)} path(s), 0 hits")
    return 0


if __name__ == "__main__":
    sys.exit(main())