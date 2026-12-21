"""Summarize raw test results into report.json / report.md using the plan matrix.

Inputs inside a run directory (any may be absent):
    runner-results.json   produced by tests/common/runner.py (unittest suites)
    docker-results.json   produced by tests/acceptance/docker_e2e.py (SKIP when Docker unavailable)
    perf/report.json      optional performance baseline summary (recorded, not gating)
    build.json            optional build fingerprint (copied into report)

Verdict aggregation (never upgrades missing evidence to PASS):
    test record: PASS | FAIL | SKIP
    TC:  any FAIL -> FAIL ; some records SKIP / partial -> PARTIAL ; all mapped records PASS -> PASS ; none -> NOT RUN
    R :  any mapped TC FAIL -> FAIL ; all mapped TCs PASS -> PASS ; any PARTIAL -> PARTIAL ;
         any SKIP -> SKIP ; any BLOCKED/CONDITIONAL -> BLOCKED ; else NOT RUN
Only PASS counts as passing.  SKIP/PARTIAL/NOT RUN/BLOCKED are reported as gaps.

Usage::
    python tests/acceptance/summarize.py --run-id <id>
    python tests/acceptance/summarize.py --run-dir tests/artifacts/<id> [--require-covered] [--fail-on-fail]
"""
from __future__ import annotations

import argparse
import json
import sys
from collections import Counter, defaultdict
from datetime import datetime, timezone
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parent
for _p in (str(_TESTS / "common"), str(_TESTS / "acceptance")):
    if _p not in sys.path:
        sys.path.insert(0, _p)
from config import load_config  # noqa: E402
import check_matrix  # noqa: E402

ALL_REQUIREMENTS = [f"R-{i:02d}" for i in range(1, 161)]


def _norm_status(raw: str) -> str:
    value = str(raw or "").strip().upper().replace("-", "_").replace(" ", "_")
    mapping = {
        "PASSED": "PASS", "PASS": "PASS", "OK": "PASS",
        "FAILED": "FAIL", "FAIL": "FAIL", "ERROR": "FAIL",
        "SKIPPED": "SKIP", "SKIP": "SKIP",
        "PARTIAL": "PARTIAL", "BLOCKED": "BLOCKED", "CONDITIONAL": "CONDITIONAL",
        "NOT_RUN": "NOT RUN", "NOTRUN": "NOT RUN",
        "NOT_MET_P2": "NOT_MET_P2", "NOT_MET(P2)": "NOT_MET_P2",
    }
    return mapping.get(value, value or "UNKNOWN")


def load_test_records(run_dir: Path) -> tuple[list[dict], list[str]]:
    """Read runner/docker/per-TC result files; returns normalized records and source notices."""
    records: list[dict] = []
    notices: list[str] = []
    runner_file = run_dir / "runner-results.json"
    if runner_file.is_file():
        data = json.loads(runner_file.read_text(encoding="utf-8"))
        for item in data.get("tests", []):
            records.append({
                "id": item.get("id", ""), "tc": item.get("tc"), "requirements": item.get("requirements", []),
                "tags": item.get("tags", []), "status": _norm_status(item.get("status")),
                "durationMs": item.get("durationMs"), "message": item.get("message", ""), "source": "runner",
            })
        notices.extend(data.get("notices", []))
    else:
        notices.append("runner-results.json not found")
    docker_file = run_dir / "docker-results.json"
    if docker_file.is_file():
        data = json.loads(docker_file.read_text(encoding="utf-8"))
        for item in data.get("tests", []):
            records.append({
                "id": item.get("id", ""), "tc": item.get("tc"), "requirements": item.get("requirements", []),
                "tags": item.get("tags", ["docker"]), "status": _norm_status(item.get("status")),
                "durationMs": item.get("durationMs"), "message": item.get("message", ""), "source": "docker",
            })
        if data.get("degradedReason"):
            notices.append("docker: " + str(data["degradedReason"]))
    # Per-case result.json files (e.g. produced by dedicated acceptance scripts).
    for result_file in sorted(run_dir.rglob("result.json")):
        if result_file.parent == run_dir and result_file.name == "report.json":
            continue
        try:
            item = json.loads(result_file.read_text(encoding="utf-8"))
        except Exception as exc:  # keep diagnostic, do not crash report
            notices.append(f"ignored invalid {result_file}: {exc}")
            continue
        if not isinstance(item, dict) or "tc" not in item:
            continue
        records.append({
            "id": str(result_file.relative_to(run_dir)), "tc": item.get("tc"),
            "requirements": item.get("requirements", []), "tags": item.get("tags", []),
            "status": _norm_status(item.get("verdict") or item.get("status")),
            "durationMs": item.get("durationMs"), "message": item.get("notes", ""), "source": "result.json",
        })
    return records, notices


def aggregate_tc(records: list[dict], tcs: list[str]) -> dict[str, dict]:
    by_tc: dict[str, list[dict]] = defaultdict(list)
    for rec in records:
        tc = rec.get("tc")
        if tc:
            by_tc[str(tc)].append(rec)
    out: dict[str, dict] = {}
    for tc in tcs:
        recs = by_tc.get(tc, [])
        statuses = [r["status"] for r in recs]
        if not recs:
            status = "NOT RUN"
        elif "FAIL" in statuses:
            status = "FAIL"
        elif statuses and all(s == "PASS" for s in statuses):
            status = "PASS"
        elif "PASS" in statuses:
            status = "PARTIAL"
        elif all(s == "SKIP" for s in statuses):
            status = "SKIP"
        elif "SKIP" in statuses:
            status = "PARTIAL"
        else:
            status = statuses[0] if statuses else "NOT RUN"
        out[tc] = {"status": status, "records": len(recs), "tests": [
            {"id": r["id"], "status": r["status"], "durationMs": r.get("durationMs")} for r in recs
        ]}
    return out


def aggregate_requirement(tc_statuses: list[str]) -> str:
    if not tc_statuses:
        return "NOT RUN"
    if "FAIL" in tc_statuses:
        return "FAIL"
    if all(s == "PASS" for s in tc_statuses):
        return "PASS"
    if "PARTIAL" in tc_statuses or "PASS" in tc_statuses:
        return "PARTIAL"
    if "BLOCKED" in tc_statuses or "CONDITIONAL" in tc_statuses:
        return "BLOCKED"
    if all(s == "SKIP" for s in tc_statuses):
        return "SKIP"
    return "NOT RUN"


def build_report(run_id: str, run_dir: Path, plan_path: Path, req_path: Path, records: list[dict], notices: list[str]) -> dict:
    coverage = check_matrix.validate(plan_path, req_path)
    matrix_rows = {row["requirement"]: row for row in coverage["matrix"]}
    all_tcs = sorted({tc for row in matrix_rows.values() for tc in row["tcs"]})
    tc_results = aggregate_tc(records, all_tcs)
    matrix: list[dict] = []
    for rid in ALL_REQUIREMENTS:
        row = matrix_rows.get(rid)
        if not row:
            matrix.append({"requirement": rid, "priority": "?", "stage": "?", "owner": None, "tcs": [],
                           "status": "NOT RUN", "tcResults": {}})
            continue
        statuses = [tc_results[tc]["status"] for tc in row["tcs"]]
        matrix.append({
            "requirement": rid, "priority": row["priority"], "stage": row["stage"], "owner": row["owner"],
            "tcs": row["tcs"], "status": aggregate_requirement(statuses),
            "tcResults": {tc: tc_results[tc]["status"] for tc in row["tcs"]},
            "title": row.get("title", ""),
        })
    def _count(prios: tuple[str, ...]) -> dict:
        c = Counter(m["status"] for m in matrix if m["priority"] in prios)
        return {k: c.get(k, 0) for k in ("PASS", "FAIL", "PARTIAL", "SKIP", "BLOCKED", "NOT RUN") if c.get(k, 0)}
    first_release = [m for m in matrix if m["priority"] in ("P0", "P1", "P2")]
    gaps = [m["requirement"] for m in first_release if m["status"] != "PASS"]
    p2_not_met = [m["requirement"] for m in matrix if m["priority"] == "P2" and m["status"] == "NOT_MET_P2"]
    build = None
    if (run_dir / "build.json").is_file():
        try:
            build = json.loads((run_dir / "build.json").read_text(encoding="utf-8"))
        except Exception:
            build = None
    perf = None
    if (run_dir / "perf" / "report.json").is_file():
        try:
            perf = json.loads((run_dir / "perf" / "report.json").read_text(encoding="utf-8"))
        except Exception:
            perf = None
    report = {
        "kind": "acceptance-report-skeleton",
        "runId": run_id,
        "runDir": str(run_dir),
        "generatedAt": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "matrixCoverageOk": coverage["ok"],
        "matrixErrors": coverage["errors"],
        "build": build,
        "notices": notices,
        "summary": {
            "requirementsTotal": len(matrix),
            "firstRelease": {"total": len(first_release), **_count(("P0", "P1", "P2"))},
            "p0": _count(("P0",)), "p1": _count(("P1",)), "p2": _count(("P2",)),
            "boundary": _count(("L",)),
            "firstReleaseGaps": gaps,
            "p2NotMet": p2_not_met,
            "testsTotal": len(records),
            "testStatuses": dict(Counter(r["status"] for r in records)),
            "skippedTests": [r["id"] for r in records if r["status"] == "SKIP"],
            "signoff": {"required": ["SE", "TSE", "PM"], "status": "NOT_SIGNED",
                        "note": "Automated summary only. Final acceptance requires docs/reviews/final-signoff.md three-sign gate."},
        },
        "matrix": matrix,
        "tcResults": tc_results,
        "tests": records,
        "perf": perf,
        "defects": [],
    }
    return report


def render_markdown(report: dict) -> str:
    s = report["summary"]
    lines: list[str] = []
    lines.append("# 验收结果汇总（自动化骨架报告）")
    lines.append("")
    lines.append("> 本报告由 `tests/acceptance/summarize.py` 生成，**自动化汇总不等于验收通过**。")
    lines.append("> 最终验收须按 `docs/quality-gate.md` 完成 owner 自检 → SE 评审 pass → TSE 验证 → PM 签署三签（`docs/reviews/final-signoff.md`）；缺签不得宣称通过。")
    lines.append("")
    lines.append(f"- runId: `{report['runId']}`")
    lines.append(f"- generatedAt: `{report['generatedAt']}`")
    lines.append(f"- matrixCoverageOk: `{report['matrixCoverageOk']}`")
    if report.get("build"):
        b = report["build"]
        lines.append(f"- build: server=`{(b.get('server') or {}).get('sha256')}` client=`{(b.get('client') or {}).get('sha256')}` webOut=`{(b.get('webOut') or {}).get('aggregateSha256')}`")
    lines.append("")
    lines.append("## 1. 自动化结果概览（按基线优先级）")
    lines.append("")
    lines.append("| 范围 | 总数 | PASS | FAIL | PARTIAL | SKIP | BLOCKED | NOT RUN |")
    lines.append("|---|---|---|---|---|---|---|---|")
    def row(label: str, d: dict, total: int) -> str:
        return f"| {label} | {total} | {d.get('PASS', 0)} | {d.get('FAIL', 0)} | {d.get('PARTIAL', 0)} | {d.get('SKIP', 0)} | {d.get('BLOCKED', 0)} | {d.get('NOT RUN', 0)} |"
    base = {"P0": 62, "P1": 77, "P2": 5, "L": 16}
    lines.append(row("首版合计", s["firstRelease"], s["firstRelease"]["total"]))
    lines.append(row("P0", s["p0"], base["P0"]))
    lines.append(row("P1", s["p1"], base["P1"]))
    lines.append(row("P2", s["p2"], base["P2"]))
    lines.append(row("边界 R-145…R-160", s["boundary"], base["L"]))
    lines.append("")
    lines.append(f"- 测试记录：{s['testsTotal']} 条，状态分布 `{s['testStatuses']}`；SKIP 用例 {len(s.get('skippedTests', []))} 条（SKIP 不计 PASS）。")
    lines.append(f"- 首版未达 PASS 的 R（{len(s['firstReleaseGaps'])} 条）：{', '.join(s['firstReleaseGaps']) if s['firstReleaseGaps'] else '无'}")
    lines.append(f"- P2 未达标记录：{', '.join(s['p2NotMet']) if s['p2NotMet'] else '无'}")
    if report.get("notices"):
        lines.append("- 采集提示：")
        for n in report["notices"]:
            lines.append(f"  - {n}")
    lines.append("")
    lines.append("## 2. 需求—测试项—结果矩阵（R-01…R-160）")
    lines.append("")
    lines.append("| 需求 | 优先级 | 主责 | 映射 TC | 结果 |")
    lines.append("|---|---|---|---|---|")
    for m in report["matrix"]:
        tcs = ", ".join(f"{tc}:{m['tcResults'].get(tc, 'NOT RUN')}" for tc in m["tcs"]) or "-"
        lines.append(f"| {m['requirement']} | {m['priority']} | {m['owner'] or '-'} | {tcs} | **{m['status']}** |")
    lines.append("")
    lines.append("## 3. 测试记录明细")
    lines.append("")
    if report["tests"]:
        lines.append("| 测试/用例 | TC | 状态 | 耗时ms | 标签 | 说明 |")
        lines.append("|---|---|---|---|---|---|")
        for r in report["tests"]:
            msg = str(r.get("message") or "").replace("\n", " ").replace("|", "\\|")[:120]
            lines.append(f"| {r['id']} | {r.get('tc') or '-'} | {r['status']} | {r.get('durationMs') if r.get('durationMs') is not None else '-'} | {','.join(r.get('tags', []))} | {msg} |")
    else:
        lines.append("（无测试记录：NOT RUN）")
    lines.append("")
    lines.append("## 4. 三签栏位（最终验收用；缺一不得标记通过）")
    lines.append("")
    lines.append("| 签位 | 角色 | 结论 | 日期 | 版本/哈希 | 备注 |")
    lines.append("|---|---|---|---|---|---|")
    for role in ("SE 评审（代码/架构质量）", "TSE 验证（验收矩阵/测试结论）", "PM 最终签署"):
        lines.append(f"| 待签 | {role} | pending | - | - | 自动化报告不代签 |")
    lines.append("")
    lines.append("- 最终结论：`NOT_SIGNED`（仅当三签齐全且针对同一最终快照时，方可在 `docs/reviews/final-signoff.md` 标记 PASSED）。")
    lines.append("- 质量证据（fmt/clippy -D warnings/test/build、前端 typecheck/lint/build、测试代码质量 TQ-01…TQ-04）见 `tests/artifacts/<run>/quality.json` 与 `docs/reviews/`。")
    lines.append("")
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    cfg = load_config()
    parser = argparse.ArgumentParser(description="Aggregate test results into report.json/report.md")
    parser.add_argument("--run-id", default="", help="run id under tests/artifacts (default HTTPX_RUN_ID/current)")
    parser.add_argument("--run-dir", default="", help="explicit run directory (overrides --run-id)")
    parser.add_argument("--results-json", default="", help="explicit runner-results.json path (copied into a temp view)")
    parser.add_argument("--test-plan", default=str(cfg.test_plan_md))
    parser.add_argument("--requirements", default=str(cfg.requirements_md))
    parser.add_argument("--json-out", default="", help="report.json output (default <run-dir>/report.json)")
    parser.add_argument("--md-out", default="", help="report.md output (default <run-dir>/report.md)")
    parser.add_argument("--require-covered", action="store_true", help="gate: all R-01..R-144 must be PASS (final acceptance)")
    parser.add_argument("--fail-on-fail", action="store_true", help="gate: exit 1 when any R has FAIL")
    args = parser.parse_args(argv)

    run_id = args.run_id or cfg.run_id
    run_dir = Path(args.run_dir) if args.run_dir else (cfg.artifacts_root / run_id)
    run_dir.mkdir(parents=True, exist_ok=True)
    if args.results_json:
        # Isolated view dir so we never overwrite the source results file.
        view = run_dir
        runner_data = Path(args.results_json)
        if runner_data.resolve() != (run_dir / "runner-results.json").resolve():
            (run_dir / "runner-results.json").write_bytes(runner_data.read_bytes())
    records, notices = load_test_records(run_dir)
    report = build_report(run_id, run_dir, Path(args.test_plan), Path(args.requirements), records, notices)
    report["gates"] = {"requireCovered": args.require_covered, "failOnFail": args.fail_on_fail}
    json_out = Path(args.json_out) if args.json_out else run_dir / "report.json"
    md_out = Path(args.md_out) if args.md_out else run_dir / "report.md"
    json_out.parent.mkdir(parents=True, exist_ok=True)
    md_out.parent.mkdir(parents=True, exist_ok=True)
    json_out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    md_out.write_text(render_markdown(report), encoding="utf-8")

    s = report["summary"]
    print(f"[summarize] run={run_id} tests={s['testsTotal']} first_release_gaps={len(s['firstReleaseGaps'])}")
    print(f"[summarize] P0={s['p0']} P1={s['p1']} P2={s['p2']} boundary={s['boundary']}")
    print(f"[summarize] report.json -> {json_out}")
    print(f"[summarize] report.md   -> {md_out}")
    exit_code = 0
    if args.fail_on_fail and (s["p0"].get("FAIL", 0) or s["p1"].get("FAIL", 0)):
        print("[summarize] GATE FAIL: at least one P0/P1 requirement has FAIL status")
        exit_code = 1
    if args.require_covered:
        gaps = s["firstReleaseGaps"]
        if gaps:
            print(f"[summarize] GATE FAIL: {len(gaps)} first-release requirement(s) are not PASS")
            exit_code = 1
    return exit_code


if __name__ == "__main__":
    sys.exit(main())
