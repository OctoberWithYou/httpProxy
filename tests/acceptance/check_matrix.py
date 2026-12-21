"""Traceability-matrix coverage checker for docs/test-plan.md section 7.

Checks (exit 0 = structure complete; it does NOT mean every test passed):
  * requirements.md defines the 160 baseline requirements R-01..R-160 exactly once
    (requirements.md v1.1 additionally defines the acceptance supplement R-161,
    which is deliberately NOT part of the R-01..R-160 main matrix/stats)
  * test-plan section 7 has exactly one matrix row per R-01..R-160 (no gaps/duplicates/unknown rows)
  * first-release rows keep the baseline priority (P0/P1/P2) and reference both AC
    endpoints (AC-xx.1 .. AC-xx.<n>) of their requirement
  * every R row names one primary owner (TSE / qa-auth / qa-proxy) and at least one TC
  * every TC referenced by a row is defined (row or cross-cutting table)
  * independent supplementary coverage check for the v1.1 acceptance supplement
    R-161 (Java differential E2E): requirements.md defines R-161 (P0) with all of
    AC-161.1..AC-161.3, and test-plan section "8.12-0 R-161 验收补充矩阵" maps
    R-161 + JD-01..JD-05 to those ACs (every JD row present, links to R-161,
    references its expected ACs, owner TSE). The supplement is reported in
    ``report["supplementary"]`` and never enters the R-01..R-160 ``matrix`` rows
    or ``stats`` (the main matrix remains 160 rows / 144 first-release rows /
    137 TCs); a supplement failure is appended to ``errors`` and makes the
    checker exit 1, but does not alter the main-matrix statistics. Passing this
    structural check NEVER means R-161 was actually executed/passed.
With ``--results report.json`` it also checks that R-01..R-144 each have a result
status; ``--strict-results`` additionally rejects NOT RUN / missing statuses
(used by the final acceptance profile).

Usage::
    python tests/acceptance/check_matrix.py
    python tests/acceptance/check_matrix.py --results tests/artifacts/<run>/report.json --strict-results
    python tests/acceptance/check_matrix.py --json-out tests/artifacts/matrix-coverage.json
"""
from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parent
_COMMON = _TESTS / "common"
if str(_COMMON) not in sys.path:
    sys.path.insert(0, str(_COMMON))
from config import load_config  # noqa: E402

OWNERS = ("TSE", "qa-auth", "qa-proxy")
VALID_RESULT_STATUSES = {
    "PASS", "FAIL", "PARTIAL", "BLOCKED", "SKIP", "NOT RUN", "NOT_MET_P2", "CONDITIONAL",
}
_R_RE = re.compile(r"^#### (R-\d+) · (.*)$", re.M)
_AC_RE = re.compile(r"AC-(\d+)\.(\d+)")
_TC_RE = re.compile(r"TC-[A-Z]\d{2}")
SUPPLEMENTARY_REQUIREMENT = "R-161"
SUPPLEMENTARY_JD_ITEMS = ("JD-01", "JD-02", "JD-03", "JD-04", "JD-05")
SUPPLEMENTARY_AC_ITEMS = ("AC-161.1", "AC-161.2", "AC-161.3")
# requirements.md v1.1 §9.1 / test-plan §8.12-0: JD row -> ACs it must reference.
_SUPPLEMENTARY_EXPECTED_JD_AC = {
    "JD-01": ("AC-161.3",),
    "JD-02": ("AC-161.1", "AC-161.2"),
    "JD-03": ("AC-161.2",),
    "JD-04": ("AC-161.1", "AC-161.3"),
    "JD-05": ("AC-161.2",),
}
_SUPP_HEADING_RE = re.compile(r"^####\s+8\.12-0\b.*$", re.M)
_SUPP_RANGE_RE = re.compile(r"AC-161\.1\s*(?:–|-|~|至|\.\.)\s*AC-161\.3")


def split_cells(line: str) -> list[str]:
    """Split a pipe-table row; ``\\|`` is treated as an escaped literal pipe."""
    s = line.strip()
    if s.startswith("|"):
        s = s[1:]
    if s.endswith("|"):
        s = s[:-1]
    return [c.strip().replace("\\|", "|") for c in re.split(r"(?<!\\)\|", s)]


def parse_requirements(path: Path) -> dict[str, dict]:
    """Return {R-id: {priority, stage, ac_count, title}} parsed from requirements.md."""
    text = path.read_text(encoding="utf-8")
    parts = re.split(_R_RE, text)
    out: dict[str, dict] = {}
    for i in range(1, len(parts), 3):
        rid, title, body = parts[i], parts[i + 1], parts[i + 2]
        num = int(rid.split("-")[1])
        acs = [int(b) for a, b in _AC_RE.findall(body) if int(a) == num]
        m = re.search(r"（(P\d) ·", title)
        if m:
            priority, stage = m.group(1), "首版"
        elif "非目标" in title:
            priority, stage = "L", "非目标"
        else:
            priority, stage = "L", "后续"
        out[rid] = {"priority": priority, "stage": stage, "ac_count": len(set(acs)),
                    "title": title.strip()}
    return out


def parse_test_plan(path: Path) -> dict:
    """Parse the acceptance matrix and TC definitions from test-plan.md."""
    text = path.read_text(encoding="utf-8")
    marker = "## 7. 验收矩阵"
    start = text.find(marker)
    if start < 0:
        raise ValueError("test-plan.md has no '## 7. 验收矩阵' section")
    end = text.find("\n## 8.", start)
    section7 = text[start:end if end > 0 else len(text)]
    rows: dict[str, dict] = {}
    duplicates: list[str] = []
    bad_rows: list[str] = []
    for line in section7.splitlines():
        if not line.startswith("| R-"):
            continue
        cells = split_cells(line)
        if len(cells) != 6:
            bad_rows.append(line[:100])
            continue
        rid = cells[0]
        if rid in rows:
            duplicates.append(rid)
            continue
        rows[rid] = {"priority": cells[1], "tcTitle": cells[2], "verification": cells[3],
                     "owner": cells[4], "automation": cells[5]}
    # TC definitions: third column of R rows + first column of cross-cutting tables.
    defined: set[str] = set()
    for row in rows.values():
        m = _TC_RE.match(row["tcTitle"])
        if m:
            defined.add(m.group(0))
    for line in text.splitlines():
        if line.startswith("| TC-"):
            cells = split_cells(line)
            m = _TC_RE.match(cells[0]) if cells else None
            if m:
                defined.add(m.group(0))
    return {"rows": rows, "duplicates": duplicates, "badRows": bad_rows, "definedTcs": sorted(defined)}


def primary_owner(cell: str) -> str | None:
    candidates = sorted((cell.find(name), name) for name in OWNERS if name in cell)
    return candidates[0][1] if candidates else None


def _ac_coverage(text: str, expected: tuple[str, ...] = SUPPLEMENTARY_AC_ITEMS) -> set[str]:
    """Return which expected AC ids are referenced; compact ``AC-161.1–AC-161.3`` counts as all three."""
    found = {ac for ac in expected if ac in text}
    if _SUPP_RANGE_RE.search(text):
        found.update(expected)
    return found


def validate_supplementary(reqs: dict[str, dict], req_text: str, plan_text: str, main_rows: dict[str, dict]) -> dict:
    """Independent R-161/JD coverage check (requirements v1.1 §9.1 + test-plan §8.12-0).

    Never adds rows to the R-01..R-160 main matrix and never changes main ``stats``; failures are returned in
    ``errors`` (and appended to the report's ``errors`` by :func:`validate`). Structural coverage only — exit 0
    does NOT mean R-161 was executed or passed.
    """
    errors: list[str] = []
    prefix = "R-161 supplement: "

    # --- requirements.md: R-161 (P0) with AC-161.1..AC-161.3 in its own section ---
    r161 = reqs.get(SUPPLEMENTARY_REQUIREMENT)
    req_acs: set[str] = set()
    if not r161:
        errors.append(prefix + "requirements.md is missing R-161 (acceptance supplement, requirements v1.1 §9.1)")
    else:
        if r161.get("priority") != "P0":
            errors.append(prefix + f"requirements R-161 priority must be P0, got {r161.get('priority')!r}")
        m = re.search(r"^#### R-161 · (.*)$", req_text, re.M)
        if not m:
            errors.append(prefix + "requirements.md has no '#### R-161 · ...' section heading")
        else:
            rest = req_text[m.end():]
            nxt = re.search(r"^#{2,4} ", rest, re.M)
            body = rest[: nxt.start()] if nxt else rest
            req_acs = _ac_coverage(body)
            missing_acs = [a for a in SUPPLEMENTARY_AC_ITEMS if a not in req_acs]
            if missing_acs:
                errors.append(prefix + "requirements R-161 section missing AC definitions: " + ", ".join(missing_acs))
        if r161.get("ac_count") != len(SUPPLEMENTARY_AC_ITEMS):
            errors.append(prefix + f"requirements R-161 parsed AC count is {r161.get('ac_count')}, expected {len(SUPPLEMENTARY_AC_ITEMS)}")
        if not re.search(r"^## 9\.1\s+验收补充 R-161", req_text, re.M):
            errors.append(prefix + "requirements.md missing '## 9.1 验收补充 R-161' heading")

    # --- test-plan §8.12-0 supplementary matrix table ---
    r161_row_found = False
    r161_priority = ""
    r161_acs: set[str] = set()
    jd_rows_found: list[str] = []
    rows_by_jd: dict[str, dict[str, str]] = {}
    ac_coverage: dict[str, list[str]] = {}
    heading = _SUPP_HEADING_RE.search(plan_text)
    if not heading:
        errors.append(prefix + "test-plan.md missing '#### 8.12-0 R-161 验收补充矩阵' section")
    else:
        rest = plan_text[heading.end():]
        nxt = re.search(r"^#{2,4} ", rest, re.M)
        section = rest[: nxt.start()] if nxt else rest
        for line in section.splitlines():
            if not line.startswith("|"):
                continue
            cells = split_cells(line)
            if len(cells) < 6:
                if cells and (cells[0].lstrip("*` ").startswith("R-161") or cells[0].lstrip("*` ").startswith("JD-")):
                    errors.append(prefix + f"§8.12-0 row does not have 6 columns: {line[:80]!r}")
                continue
            key = cells[0].replace("*", "").replace("`", "").strip()
            if key.startswith("R-161"):
                if r161_row_found:
                    errors.append(prefix + "duplicate R-161 row in test-plan §8.12-0")
                r161_row_found = True
                r161_priority = cells[1]
                r161_acs = _ac_coverage(cells[2])
                jd_refs = {jd for jd in SUPPLEMENTARY_JD_ITEMS if jd in line}
                jd_range = re.search(r"JD-01\s*(?:…|\.\.\.|–|-|~|至)\s*JD-05", line)
                if not (jd_refs == set(SUPPLEMENTARY_JD_ITEMS) or jd_range):
                    errors.append(prefix + "R-161 row must map JD-01..JD-05 (e.g. 'JD-01…JD-05')")
                if primary_owner(cells[4]) != "TSE":
                    errors.append(prefix + f"R-161 row primary owner must be TSE, got {cells[4]!r}")
            elif re.match(r"^JD-\d{2}$", key):
                if key in rows_by_jd:
                    errors.append(prefix + f"duplicate {key} row in test-plan §8.12-0")
                    continue
                rows_by_jd[key] = {"priority": cells[1], "ac": cells[2], "evidence": cells[3], "owner": cells[4], "note": cells[5], "raw": line}
        if not r161_row_found:
            errors.append(prefix + "test-plan §8.12-0 missing R-161 row")
        else:
            if "P0" not in r161_priority.upper():
                errors.append(prefix + f"R-161 row priority/stage must mention P0, got {r161_priority!r}")
            missing = [a for a in SUPPLEMENTARY_AC_ITEMS if a not in r161_acs]
            if missing:
                errors.append(prefix + "R-161 row does not reference AC: " + ", ".join(missing))
        for jd in SUPPLEMENTARY_JD_ITEMS:
            row = rows_by_jd.get(jd)
            if row is None:
                errors.append(prefix + f"test-plan §8.12-0 missing row for {jd}")
                continue
            jd_rows_found.append(jd)
            covered = _ac_coverage(row["ac"])
            ac_coverage[jd] = sorted(covered, key=SUPPLEMENTARY_AC_ITEMS.index)
            if "R-161" not in row["raw"]:
                errors.append(prefix + f"{jd} row must map to R-161")
            if primary_owner(row["owner"]) != "TSE":
                errors.append(prefix + f"{jd} row primary owner must be TSE, got {row['owner']!r}")
            expected = set(_SUPPLEMENTARY_EXPECTED_JD_AC[jd])
            missing = sorted(expected - covered)
            if missing:
                errors.append(prefix + f"{jd} row missing expected AC mapping: " + ", ".join(missing))
            extra = sorted(covered - set(SUPPLEMENTARY_AC_ITEMS))
            if extra:
                errors.append(prefix + f"{jd} row references unknown AC: " + ", ".join(extra))
        covered_union = {a for jd in ac_coverage.values() for a in jd}
        missing_union = [a for a in SUPPLEMENTARY_AC_ITEMS if a not in covered_union]
        if missing_union:
            errors.append(prefix + "JD rows do not collectively cover AC: " + ", ".join(missing_union))
    extra_jds = sorted(set(rows_by_jd) - set(SUPPLEMENTARY_JD_ITEMS))
    if extra_jds:
        errors.append(prefix + "unexpected JD row(s) in §8.12-0: " + ", ".join(extra_jds))
    if SUPPLEMENTARY_REQUIREMENT in main_rows:
        errors.append(prefix + "R-161 must not be mixed into the R-01..R-160 main matrix rows")
    return {
        "requirement": SUPPLEMENTARY_REQUIREMENT,
        "ok": not errors,
        "errors": errors,
        "priority": r161.get("priority") if r161 else None,
        "requirementsAcCount": r161.get("ac_count") if r161 else None,
        "acItems": sorted(req_acs, key=SUPPLEMENTARY_AC_ITEMS.index),
        "jdItems": list(SUPPLEMENTARY_JD_ITEMS),
        "r161RowFound": r161_row_found,
        "jdRowsFound": jd_rows_found,
        "acCoverage": ac_coverage,
        "inMainMatrix": SUPPLEMENTARY_REQUIREMENT in main_rows,
        "countedInMainStats": False,
        "note": "R-161/JD structural coverage only (not execution/pass); does not enter R-01..R-160 matrix rows or stats",
    }


def validate(plan_path: Path, req_path: Path) -> dict:
    """Validate coverage structure; returns a JSON-friendly report (never raises for content gaps)."""
    errors: list[str] = []
    try:
        reqs = parse_requirements(req_path)
    except OSError as exc:
        return {"ok": False, "errors": [f"cannot read requirements: {exc}"], "stats": {}, "matrix": []}
    try:
        plan = parse_test_plan(plan_path)
    except (OSError, ValueError) as exc:
        return {"ok": False, "errors": [f"cannot read test plan: {exc}"], "stats": {}, "matrix": []}
    rows, defined = plan["rows"], set(plan["definedTcs"])
    expected = [f"R-{i:02d}" for i in range(1, 161)]
    for rid in expected:
        if rid not in reqs:
            errors.append(f"requirements.md is missing {rid}")
    missing = [rid for rid in expected if rid not in rows]
    extra = sorted(set(rows) - set(expected))
    if missing:
        errors.append("matrix rows missing: " + ", ".join(missing))
    if extra:
        errors.append("matrix rows not in requirements: " + ", ".join(extra))
    if plan["duplicates"]:
        errors.append("duplicate matrix rows: " + ", ".join(plan["duplicates"]))
    if plan["badRows"]:
        errors.append(f"{len(plan['badRows'])} matrix row(s) do not have 6 columns")

    matrix: list[dict] = []
    referenced_tcs: set[str] = set()
    owner_counts: Counter = Counter()
    ac_endpoints_ok = 0
    for rid in expected:
        if rid not in rows:
            continue
        row = rows[rid]
        req = reqs.get(rid, {"priority": "?", "stage": "?", "ac_count": 0, "title": ""})
        tcs = sorted(set(_TC_RE.findall(row["tcTitle"])))
        referenced_tcs.update(tcs)
        owner = primary_owner(row["owner"])
        if owner:
            owner_counts[owner] += 1
        else:
            errors.append(f"{rid}: primary owner missing/unknown in {row['owner']!r}")
        if not tcs:
            errors.append(f"{rid}: no TC id in test item column")
        for tc in tcs:
            if tc not in defined:
                errors.append(f"{rid}: referenced {tc} is not defined")
        if req["priority"] in ("P0", "P1", "P2"):
            if row["priority"] != req["priority"]:
                errors.append(f"{rid}: priority {row['priority']!r} != baseline {req['priority']!r}")
            rn = rid.split("-")[1]
            n = req["ac_count"]
            verification = row["verification"]
            if f"AC-{rn}.1" not in verification or (n and f"AC-{rn}.{n}" not in verification):
                errors.append(f"{rid}: AC endpoints AC-{rn}.1..AC-{rn}.{n} not all referenced")
            else:
                ac_endpoints_ok += 1
        else:
            if not any(k in row["priority"] for k in ("后续", "非目标")):
                errors.append(f"{rid}: boundary row stage cell should mention 后续/非目标, got {row['priority']!r}")
        matrix.append({
            "requirement": rid, "priority": req["priority"], "stage": req["stage"],
            "owner": owner, "tcs": tcs, "tcTitle": row["tcTitle"], "title": req["title"],
        })

    undefined_defined = sorted(t for t in defined if not _TC_RE.fullmatch(t))
    if undefined_defined:
        errors.append("malformed TC definitions: " + ", ".join(undefined_defined))
    unused_tcs = sorted(defined - referenced_tcs)

    stats = {
        "requirementsTotal": len(reqs),
        "firstRelease": sum(1 for r in reqs.values() if r["priority"] in ("P0", "P1", "P2")),
        "priorities": dict(Counter(r["priority"] for r in reqs.values())),
        "matrixRows": len(rows),
        "firstReleaseRows": sum(1 for m in matrix if m["priority"] in ("P0", "P1", "P2")),
        "boundaryRows": sum(1 for m in matrix if m["priority"] == "L"),
        "acEndpointsOk": ac_endpoints_ok,
        "acTotal": sum(r["ac_count"] for r in reqs.values()),
        "owners": dict(owner_counts),
        "tcsDefined": len(defined),
        "tcsReferenced": len(referenced_tcs),
        "tcsDefinedButUnreferenced": unused_tcs,
    }
    # Independent acceptance-supplement coverage (requirements v1.1 §9.1 R-161 + test-plan §8.12-0).
    # It never adds rows to ``matrix`` or changes the main ``stats`` above; failures only append to ``errors``.
    supplement = validate_supplementary(reqs, req_path.read_text(encoding="utf-8"), plan_path.read_text(encoding="utf-8"), rows)
    errors.extend(supplement["errors"])
    return {"ok": not errors, "errors": errors, "stats": stats, "matrix": matrix, "supplementary": supplement}


def apply_results(report: dict, results_path: Path, strict: bool) -> None:
    """Merge R-level statuses from a summarize.py report; adds errors for gaps when strict."""
    try:
        data = json.loads(results_path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as exc:
        report["errors"].append(f"cannot read results file {results_path}: {exc}")
        report["ok"] = False
        return
    entries = data.get("matrix") or data.get("requirements") or []
    status_by_r: dict[str, str] = {}
    if isinstance(entries, dict):
        for rid, val in entries.items():
            status_by_r[rid] = val.get("status", "NOT RUN") if isinstance(val, dict) else str(val)
    else:
        for entry in entries:
            rid = entry.get("requirement") or entry.get("r") or entry.get("id")
            if rid:
                status_by_r[rid] = entry.get("status", "NOT RUN")
    counts: Counter = Counter()
    gaps: list[str] = []
    for item in report["matrix"]:
        rid = item["requirement"]
        status = status_by_r.get(rid, "NOT RUN") if results_path else "NOT RUN"
        item["status"] = status
        counts[status] += 1
        if item["priority"] in ("P0", "P1", "P2") and status in ("NOT RUN", "MISSING", ""):
            gaps.append(rid)
    report.setdefault("stats", {})["resultStatusCounts"] = dict(counts)
    report["stats"]["resultGapsFirstRelease"] = len(gaps)
    if strict and gaps:
        preview = ", ".join(gaps[:20]) + (" ..." if len(gaps) > 20 else "")
        report["errors"].append(f"{len(gaps)} first-release requirement(s) have no result status: {preview}")
        report["ok"] = False


def print_summary(report: dict) -> None:
    s = report.get("stats", {})
    print("== check_matrix ==")
    if s:
        print(f"requirements={s.get('requirementsTotal')} first_release={s.get('firstRelease')} priorities={s.get('priorities')}")
        print(f"matrix_rows={s.get('matrixRows')} first_release_rows={s.get('firstReleaseRows')} boundary_rows={s.get('boundaryRows')}")
        print(f"ac_endpoints_ok={s.get('acEndpointsOk')}/{s.get('firstReleaseRows')} ac_total={s.get('acTotal')}")
        print(f"owners={s.get('owners')} tcs_defined={s.get('tcsDefined')} tcs_referenced={s.get('tcsReferenced')}")
        sup = report.get("supplementary") or {}
        if sup:
            cov = ",".join(f"{jd}:{'+'.join(ac) or '-'}" for jd, ac in sup.get("acCoverage", {}).items())
            print(
                f"supplementary={sup.get('requirement')} ok={sup.get('ok')} priority={sup.get('priority')} "
                f"ac_items={','.join(sup.get('acItems', []))} jd_rows_found={len(sup.get('jdRowsFound', []))}/5 "
                f"ac_coverage=[{cov}] counted_in_main_stats={sup.get('countedInMainStats')} "
                "note=supplement coverage only, NOT execution/pass"
            )
        if "resultStatusCounts" in s:
            print(f"result_status_counts={s['resultStatusCounts']} first_release_gaps={s.get('resultGapsFirstRelease')}")
    for err in report.get("errors", [])[:40]:
        print("ERROR: " + err)
    if len(report.get("errors", [])) > 40:
        print(f"... and {len(report['errors']) - 40} more error(s)")
    print("COVERAGE: " + ("OK" if report.get("ok") else "INCOMPLETE"))
    print("NOTE: coverage OK means the matrix is complete; it is NOT a pass verdict for any requirement.")


def main(argv: list[str] | None = None) -> int:
    cfg = load_config()
    parser = argparse.ArgumentParser(
        description="Validate test-plan acceptance-matrix coverage (main R-01..R-160) plus independent R-161/JD-01..JD-05 supplement coverage"
    )
    parser.add_argument("--requirements", default=str(cfg.requirements_md))
    parser.add_argument("--test-plan", default=str(cfg.test_plan_md))
    parser.add_argument("--results", default="", help="summarize.py report.json (enables result-status gap reporting)")
    parser.add_argument("--strict-results", action="store_true", help="fail when any R-01..R-144 has no result status")
    parser.add_argument("--json-out", default="", help="write the full JSON report here")
    args = parser.parse_args(argv)

    report = validate(Path(args.test_plan), Path(args.requirements))
    if args.results:
        apply_results(report, Path(args.results), args.strict_results)
    elif args.strict_results:
        report["errors"].append("--strict-results requires --results report.json")
        report["ok"] = False
    print_summary(report)
    if args.json_out:
        out = Path(args.json_out)
        out.parent.mkdir(parents=True, exist_ok=True)
        out.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
        print(f"json_out={out}")
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
