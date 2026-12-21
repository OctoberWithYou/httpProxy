#!/usr/bin/env python3
"""Compare two t137 snapshots (append-only evidence helper)."""
from __future__ import annotations
import json, pathlib, sys

a = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
b = json.loads(pathlib.Path(sys.argv[2]).read_text(encoding="utf-8"))
changed = sorted(k for k in a["files"] if k in b["files"] and (a["files"][k]["sha256"] != b["files"][k]["sha256"] or a["files"][k]["size"] != b["files"][k]["size"]))
missing = sorted(k for k in a["files"] if k not in b["files"])
added = sorted(k for k in b["files"] if k not in a["files"])
mtime_changed = sorted(k for k in a["files"] if k in b["files"] and a["files"][k]["mtime"] != b["files"][k]["mtime"])
L = [f"initial_captured={a['capturedAt']}", f"later_captured={b['capturedAt']}",
     f"files_compared={len(a['files'])} later={len(b['files'])}",
     f"changed={changed}", f"missing={missing}", f"added={added}", f"mtimeChanged={mtime_changed}"]
for g in ["crates", "root", "scripts", "web_src_config", "tests_src", "web_out", "all_snapshot_files"]:
    x, y = a["groups"][g], b["groups"][g]
    L.append(f"group/{g} initial={x['aggregate']} later={y['aggregate']} equal={x == y} count={x['count']}/{y['count']} bytes={x['bytes']}/{y['bytes']}")
for bn in ["server", "client"]:
    x, y = a["release"][bn], b["release"][bn]
    L.append(f"release/{bn} initial={x['sha256']}/{x['size']}/{x['mtime']} later={y['sha256']}/{y['size']}/{y['mtime']} equal={x == y}")
L.append(f"git_head initial={a['git']['head']} later={b['git']['head']} equal={a['git']['head'] == b['git']['head']}")
L.append(f"git_status initial={a['git']['status']} later={b['git']['status']} equal={a['git']['status'] == b['git']['status']}")
L.append(f"origin_head initial={a['origin']['head']} later={b['origin']['head']} equal={a['origin']['head'] == b['origin']['head']}")
L.append(f"origin_clean initial={a['origin']['statusClean']} later={b['origin']['statusClean']}")
out = "\n".join(L)
if len(sys.argv) > 3:
    pathlib.Path(sys.argv[3]).write_text(out + "\n", encoding="utf-8")
print(out)