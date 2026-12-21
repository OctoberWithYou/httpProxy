#!/usr/bin/env python3
"""TSE t147 evidence-only RC snapshot helper.

Writes only under docs/reviews/evidence/t147-final-rc-r2. Captures SHA-256/size/mtime of the
frozen final-RC candidate: all crates/**, root Cargo.toml/Cargo.lock/README/rust-toolchain,
scripts/**, web/src/** + web config/lock, tests source (excluding artifacts/caches), and
web/out/** (separately counted + aggregate computed with the production java-diff runner
recipe: sorted(Path.rglob) WindowsPath ordering, "sha256  size  relpath" joined by \\n + tail \\n).
"""
from __future__ import annotations
import hashlib, json, os, pathlib, subprocess, sys
from datetime import datetime

ROOT = pathlib.Path(r"D:\proxy\new")
ORIGIN = pathlib.Path(r"D:\proxy\origin")
EV = ROOT / "docs" / "reviews" / "evidence" / "t147-final-rc-r2"

GROUPS = [
    ("crates", "crates"),
    ("scripts", "scripts"),
    ("web_src_config", "web/src"),
    ("tests_src", "tests"),
    ("web_out", "web/out"),
]
ROOT_FILES = ["Cargo.toml", "Cargo.lock", "rust-toolchain.toml", "README.md", ".gitignore", ".dockerignore"]
WEB_FILES = ["web/package.json", "web/package-lock.json", "web/next.config.ts", "web/tsconfig.json",
             "web/next-env.d.ts", "web/eslint.config.mjs", "web/README.md"]
SKIP_TESTS = ("__pycache__",)


def sha_file(p: pathlib.Path) -> str:
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def iso_mtime(st: os.stat_result) -> str:
    return datetime.fromtimestamp(st.st_mtime).astimezone().isoformat(timespec="milliseconds")


def included(group: str, rel: str) -> bool:
    if group == "tests_src":
        low = rel.lower()
        if low.startswith("tests/artifacts/") or "/__pycache__/" in low or low.endswith(".pyc") or "/.pytest_cache/" in low:
            return False
    return True


def walk() -> dict:
    files: dict[str, dict] = {}
    def add(group: str, absroot: pathlib.Path):
        for p in sorted(absroot.rglob("*")):
            if not p.is_file():
                continue
            rel = p.relative_to(ROOT).as_posix()
            if not included(group, rel):
                continue
            st = p.stat()
            files[rel] = {"group": group, "size": st.st_size, "sha256": sha_file(p), "mtime": iso_mtime(st)}
    for group, d in GROUPS:
        add(group, ROOT / d)
    for rel in ROOT_FILES + WEB_FILES:
        p = ROOT / pathlib.PurePosixPath(rel).as_posix()
        if p.is_file():
            st = p.stat()
            files[rel] = {"group": "root" if rel in ROOT_FILES else "web_src_config", "size": st.st_size, "sha256": sha_file(p), "mtime": iso_mtime(st)}
        else:
            print(f"WARN missing optional root/web config file: {rel}")

    # Aggregates: sorted by WindowsPath ordering (matches production java-diff runner manifest sort).
    def win_sorted(rels):
        return sorted(rels, key=lambda r: pathlib.PureWindowsPath(r.replace("/", "\\")))
    groups = {}
    for g in ["crates", "root", "scripts", "web_src_config", "tests_src", "web_out"]:
        rels = [r for r in files if files[r]["group"] == g]
        if g == "web_out":
            # exactly the runner recipe: sorted(Path.rglob) WindowsPath ordering on paths relative to web/out
            sub = sorted([r[len("web/out/"):] for r in rels], key=lambda r: pathlib.PureWindowsPath(r.replace("/", "\\")))
            rels = sub
            lines = [f"{files['web/out/' + r]['sha256']}  {files['web/out/' + r]['size']}  {r}" for r in rels]
        else:
            rels = win_sorted(rels)
            lines = [f"{files[r]['sha256']}  {files[r]['size']}  {r}" for r in rels]
        agg = hashlib.sha256(("\n".join(lines) + "\n").encode("utf-8")).hexdigest() if lines else None
        gbytes = sum(files[('web/out/' + r) if g == "web_out" else r]["size"] for r in rels)
        groups[g] = {"count": len(rels), "bytes": gbytes, "aggregate": agg}
    rels = win_sorted(list(files))
    lines = [f"{files[r]['sha256']}  {files[r]['size']}  {r}" for r in rels]
    groups["all_snapshot_files"] = {"count": len(rels), "bytes": sum(files[r]["size"] for r in rels),
                                    "aggregate": hashlib.sha256(("\n".join(lines) + "\n").encode("utf-8")).hexdigest()}
    return files, groups


def git(cwd: pathlib.Path, *args: str) -> str:
    return subprocess.run(["git", "-C", str(cwd), *args], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout.strip()


def binfo(rel: str):
    p = ROOT / rel
    if not p.is_file():
        return None
    st = p.stat()
    return {"path": rel, "size": st.st_size, "mtime": iso_mtime(st), "sha256": sha_file(p)}


def main():
    out_prefix = pathlib.Path(sys.argv[1])
    files, groups = walk()
    git_status = [l for l in git(ROOT, "status", "--porcelain=v1").splitlines() if l]
    origin_status = [l for l in git(ORIGIN, "status", "--porcelain=v1").splitlines() if l]
    snap = {
        "schema": "httpx.t147-final-rc-r2-snapshot.v1",
        "capturedAt": datetime.now().astimezone().isoformat(timespec="milliseconds"),
        "version": "0.1.0",
        "git": {"head": git(ROOT, "rev-parse", "HEAD"), "branch": git(ROOT, "branch", "--show-current"), "status": git_status},
        "origin": {"head": git(ORIGIN, "rev-parse", "HEAD"), "statusClean": not origin_status, "status": origin_status},
        "release": {"server": binfo("target/release/httpx-server.exe"), "client": binfo("target/release/httpx-client.exe")},
        "debug": {"server": binfo("target/debug/httpx-server.exe"), "client": binfo("target/debug/httpx-client.exe")},
        "groups": groups,
        "files": files,
    }
    out_prefix.with_suffix(".json").write_text(json.dumps(snap, ensure_ascii=False, indent=1), encoding="utf-8")
    L = [f"# capturedAt={snap['capturedAt']} gitHead={snap['git']['head']} branch={snap['git']['branch']} originHead={snap['origin']['head']} originClean={snap['origin']['statusClean']}"]
    for k in ("server", "client"):
        x = snap["release"][k]
        if x: L.append(f"release/{k} size={x['size']} mtime={x['mtime']} sha256={x['sha256']}")
    for k in ("server", "client"):
        x = snap["debug"][k]
        if x: L.append(f"debug/{k} size={x['size']} mtime={x['mtime']} sha256={x['sha256']}")
    for g, x in groups.items():
        L.append(f"group/{g} count={x['count']} bytes={x['bytes']} aggregate={x['aggregate']}")
    L.append("git status:")
    L += ["  " + s for s in git_status]
    L.append("origin status:")
    L += ["  " + s for s in origin_status]
    for rel in sorted(files, key=lambda r: pathlib.PureWindowsPath(r.replace("/", "\\"))):
        x = files[rel]
        L.append(f"{x['sha256']}  {x['size']:>10}  {rel}  {x['mtime']}")
    out_prefix.with_suffix(".txt").write_text("\n".join(L) + "\n", encoding="utf-8")
    r = snap["release"]
    print(f"SNAPSHOT {out_prefix} files={len(files)} release.server={r['server']['sha256']} release.client={r['client']['sha256']} "
          f"web_out={groups['web_out']['aggregate']} count={groups['web_out']['count']} bytes={groups['web_out']['bytes']} origin={snap['origin']['head']} clean={snap['origin']['statusClean']}")
    for g, x in groups.items():
        print(f"  {g}: count={x['count']} bytes={x['bytes']} aggregate={x['aggregate']}")


if __name__ == "__main__":
    main()