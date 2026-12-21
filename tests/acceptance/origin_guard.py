"""Read-only guard for ``origin/`` (Java reference implementation).

Verifies:
  * ``git -C <origin> status --porcelain`` is empty
  * ``git -C <origin> rev-parse HEAD`` equals the frozen baseline commit
  * ``git -C <origin> diff --stat`` is empty
  * SHA-256 manifest of source files (src/, gradle/, top-level files, root gradle
    wrappers, configuration text files) still matches ``origin_manifest.json``
Generated/VCS directories (``.git``, ``build``, ``.gradle``) are excluded from the
manifest to keep hashing fast; git status/diff still cover tracked content.

Usage::
    python tests/acceptance/origin_guard.py                 # verify (exit 0 clean)
    python tests/acceptance/origin_guard.py --json-out x.json
    python tests/acceptance/origin_guard.py --update-manifest   # only when re-baselining is explicitly approved
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

EXPECTED_HEAD = "d64ae14ab4fcba4422797012d37c149a50881614"
DEFAULT_ORIGIN = r"D:\proxy\origin"
MANIFEST_PATH = Path(__file__).resolve().parent / "origin_manifest.json"
EXCLUDED_DIRS = {".git", "build", ".gradle", "__pycache__"}


def origin_dir(override: str | None = None) -> Path:
    return Path(override or os.environ.get("HTTPX_ORIGIN_DIR") or DEFAULT_ORIGIN)


def _git(origin: Path, *args: str) -> tuple[int, str, str]:
    proc = subprocess.run(["git", "-C", str(origin), *args], capture_output=True, text=True,
                          encoding="utf-8", errors="replace", timeout=60)
    return proc.returncode, (proc.stdout or "").strip(), (proc.stderr or "").strip()


def compute_manifest(origin: Path) -> dict[str, str]:
    files: dict[str, str] = {}
    for root, dirs, names in os.walk(origin):
        dirs[:] = sorted(d for d in dirs if d not in EXCLUDED_DIRS)
        for name in sorted(names):
            full = Path(root) / name
            if not full.is_file():
                continue
            rel = full.relative_to(origin).as_posix()
            h = hashlib.sha256()
            with open(full, "rb") as fh:
                for chunk in iter(lambda: fh.read(1 << 20), b""):
                    h.update(chunk)
            files[rel] = h.hexdigest()
    return files


def verify(origin: Path, manifest_path: Path, expected_head: str = EXPECTED_HEAD) -> dict:
    errors: list[str] = []
    warnings: list[str] = []
    if not origin.is_dir():
        return {"ok": False, "errors": [f"origin directory not found: {origin}"], "warnings": []}
    rc, status, err = _git(origin, "status", "--porcelain")
    if rc != 0:
        errors.append(f"git status failed: {err}")
    elif status:
        errors.append("git status --porcelain is not empty: " + "; ".join(status.splitlines()[:10]))
    rc, head, err = _git(origin, "rev-parse", "HEAD")
    if rc != 0:
        errors.append(f"git rev-parse HEAD failed: {err}")
    elif head != expected_head:
        errors.append(f"HEAD changed: expected {expected_head}, got {head}")
    rc, diff, err = _git(origin, "diff", "--stat")
    if rc == 0 and diff:
        errors.append("git diff --stat is not empty")
    # --stat hides unstaged-only differences in some edge cases; also check raw diff exit/output.
    rc, rawdiff, _ = _git(origin, "diff", "--name-only")
    if rc == 0 and rawdiff:
        errors.append("git diff --name-only is not empty: " + ", ".join(rawdiff.splitlines()[:10]))

    manifest_files: dict[str, str] = {}
    if manifest_path.is_file():
        data = json.loads(manifest_path.read_text(encoding="utf-8"))
        manifest_files = data.get("files", {})
        current = compute_manifest(origin)
        missing = sorted(set(manifest_files) - set(current))
        added = sorted(set(current) - set(manifest_files))
        changed = sorted(k for k in set(manifest_files) & set(current) if manifest_files[k] != current[k])
        if missing:
            errors.append(f"{len(missing)} manifest file(s) missing: " + ", ".join(missing[:10]))
        if added:
            errors.append(f"{len(added)} unexpected file(s) in origin: " + ", ".join(added[:10]))
        if changed:
            errors.append(f"{len(changed)} file(s) differ from manifest: " + ", ".join(changed[:10]))
    else:
        warnings.append(f"manifest not found at {manifest_path}; only git checks were performed")
    return {
        "ok": not errors, "errors": errors, "warnings": warnings,
        "origin": str(origin), "head": head if rc == 0 or head else None,
        "expectedHead": expected_head,
        "manifestFiles": len(manifest_files),
        "checkedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    }


def write_manifest(origin: Path, manifest_path: Path) -> dict:
    rc, head, err = _git(origin, "rev-parse", "HEAD")
    if rc != 0:
        raise RuntimeError(f"cannot read origin HEAD: {err}")
    files = compute_manifest(origin)
    data = {
        "origin": str(origin), "head": head, "capturedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "excludedDirs": sorted(EXCLUDED_DIRS), "fileCount": len(files), "files": files,
    }
    manifest_path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    return data


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Verify that origin/ is untouched (git + SHA-256 manifest)")
    parser.add_argument("--origin", default="", help="origin directory (default %s)" % DEFAULT_ORIGIN)
    parser.add_argument("--manifest", default=str(MANIFEST_PATH))
    parser.add_argument("--expected-head", default=EXPECTED_HEAD)
    parser.add_argument("--update-manifest", action="store_true", help="re-baseline the manifest (requires explicit approval)")
    parser.add_argument("--json-out", default="")
    args = parser.parse_args(argv)
    origin = origin_dir(args.origin or None)
    manifest = Path(args.manifest)
    if args.update_manifest:
        data = write_manifest(origin, manifest)
        print(f"[origin_guard] manifest updated: files={data['fileCount']} head={data['head']}")
    report = verify(origin, manifest, args.expected_head)
    if args.json_out:
        out = Path(args.json_out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"[origin_guard] origin={report['origin']} head={report.get('head')} manifest_files={report['manifestFiles']}")
    for warning in report["warnings"]:
        print("WARN: " + warning)
    for error in report["errors"]:
        print("ERROR: " + error)
    print("ORIGIN_GUARD: " + ("CLEAN" if report["ok"] else "MODIFIED"))
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())