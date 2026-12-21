#!/usr/bin/env python
"""TC-K01 (R-137, P2) performance reference baseline CLI.

Usage (from D:\\proxy\\new):
    python tests\\perf\\run_baseline.py --out tests\\artifacts\\<run-id>\\perf --run-id <run-id>
    python tests\\perf\\run_baseline.py --report tests\\perf\\baseline-report.md

Exit codes: 0 = baseline completed and functional correctness criteria passed; 1 = a
functional/data-integrity criterion failed or runtime error; 2 = environment missing
(release binaries not built) — never reported as PASS.
"""
from __future__ import annotations

import argparse
import shutil
import sys
from pathlib import Path

_HERE = Path(__file__).resolve().parent
for _p in (str(_HERE), str(_HERE.parents[0] / "common"), str(_HERE.parents[0] / "fixtures")):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import perf_lib  # noqa: E402
from config import load_config  # noqa: E402


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="httpProxy Rust performance reference baseline (TC-K01 / R-137, P2)")
    parser.add_argument("--out", default="", help="output directory (default <artifacts>/<run-id>/perf)")
    parser.add_argument("--run-id", default="", help="run id shared with the acceptance artifacts")
    parser.add_argument("--report", default="", help="also copy the markdown report to this path")
    parser.add_argument("--s1-seconds", type=float, default=15.0, help="S1 duration seconds (default 15)")
    parser.add_argument("--s1-concurrency", type=int, default=50, help="S1 concurrent workers (default 50)")
    parser.add_argument("--s2-count", type=int, default=200, help="S2 sequential request count (default 200)")
    parser.add_argument("--warmup", type=int, default=100, help="warmup sequential requests (default 100)")
    args = parser.parse_args(argv)

    cfg = load_config(run_id=args.run_id or None)
    out = Path(args.out).resolve() if args.out else (cfg.run_dir / "perf")
    try:
        report = perf_lib.run_baseline(out_dir=out, run_id=args.run_id or cfg.run_id, s1_seconds=args.s1_seconds,
                                       s1_concurrency=args.s1_concurrency, s2_count=args.s2_count,
                                       warmup=args.warmup, cfg=cfg)
    except perf_lib.PerfUnavailable as exc:
        print(f"PERF_SKIP(env): {exc}")
        return 2
    except Exception as exc:  # noqa: BLE001
        print(f"PERF_FAIL: {type(exc).__name__}: {exc}")
        return 1

    if args.report:
        target = Path(args.report)
        if not target.is_absolute():
            target = (cfg.new_root / target)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(out / "report.md", target)
        print(f"[perf] report copied to {target}")
    s1 = report["scenarios"]["S1"]
    s2 = report["scenarios"]["S2"]
    s3 = report["scenarios"]["S3"]
    s4 = report["scenarios"]["S4"]
    print(f"[perf] run={report['runId']} out={out}")
    print(f"[perf] S1 total={s1['total']} success={s1['success']} errors={s1['errors']} rps={s1['throughputRps']} "
          f"p50={s1['latencyMs']['p50Ms']}ms p95={s1['latencyMs']['p95Ms']}ms p99={s1['latencyMs']['p99Ms']}ms")
    print(f"[perf] S2 success={s2['success']}/{s2['count']} p50={s2['latencyMs']['p50Ms']}ms p95={s2['latencyMs']['p95Ms']}ms")
    print(f"[perf] S3 upload={s3['upload']['seconds']}s verified={s3['upload']['verified']} "
          f"download={s3['download']['seconds']}s verified={s3['download']['verified']} total={s3['totalSeconds']}s")
    print(f"[perf] S4 chunks={s4['decodedChunks']}/30 bytesExact={s4['bytesExact']} "
          f"p50={s4['additionalLatencyMs']['p50Ms']}ms p95={s4['additionalLatencyMs']['p95Ms']}ms")
    print(f"[perf] functionalOk={report['functionalOk']} referenceAllMet={report['reference']['allMet']}")
    print(f"[perf] report: {out / 'report.json'} ; {out / 'report.md'}")
    return 0 if report["functionalOk"] else 1


if __name__ == "__main__":
    sys.exit(main())