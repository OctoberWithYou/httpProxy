"""qa-auth 覆盖映射自检（元测试，不启动 server）。

从 docs/test-plan.md §7 验收矩阵解析主责为 qa-auth 的 70 行 / 62 个不同 TC，以及协作用例
（TC-A05、TC-A06、TC-C15、TC-K07），再对 tests/e2e/{auth,config,instances,ui,security} 做
unittest 发现，断言：
  * 每个主责 TC 至少映射到一个真实 TestCase 类（TC_ID 或 ALSO_COVERS），且该类至少有一个 test_* 方法；
  * 协作用例同样有落点；
  * 声明的 TC_ID 都是矩阵中的合法 TC（或已知元测试标识）；
  * 测试类都带 REQUIREMENTS，且没有空测试类。
"""
from __future__ import annotations

import ast
import re
import sys
import unittest
from collections import defaultdict
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import runner  # noqa: E402
import qa_support as qa  # noqa: E402

SUITES = ("auth", "config", "instances", "ui", "security")
META_IDS = {"UI-INVENTORY", "QA-COVERAGE", "SEC-ADMIN"}
EXPECTED_PRIMARY_TC_COUNT = 62
EXPECTED_ASSIST = {"TC-A05", "TC-A06", "TC-C15", "TC-K07"}


def parse_matrix(plan_text: str) -> tuple[dict[str, list[str]], dict[str, list[str]], set[str]]:
    """Return (primary{tc: [R...]}, assist{tc: [R...]}, all_tcs)."""
    primary: dict[str, list[str]] = defaultdict(list)
    assist: dict[str, list[str]] = defaultdict(list)
    all_tcs: set[str] = set()
    for line in plan_text.splitlines():
        if not line.startswith("| R-"):
            continue
        cells = [c.strip() for c in line.strip().strip("|").split("|")]
        if len(cells) < 6:
            continue
        rid = cells[0]
        tcs = re.findall(r"TC-[A-K]\d+", cells[2])
        all_tcs.update(tcs)
        owner = cells[4]
        if owner.startswith("qa-auth"):
            for tc in tcs:
                primary[tc].append(rid)
        elif "qa-auth" in owner:
            for tc in tcs:
                assist[tc].append(rid)
        # R-148 has no TC id in the matrix item column; ignore it here.
    return dict(primary), dict(assist), all_tcs


def discover_classes(tests_dir: Path) -> dict[str, dict]:
    """Discover test classes under the five qa-auth suites: {qualname: info}."""
    loader = unittest.TestLoader()
    classes: dict[str, dict] = {}
    for suite_name in SUITES:
        start = tests_dir / "e2e" / suite_name
        if not start.is_dir():
            continue
        suite = loader.discover(str(start), pattern="test_*.py")
        stack = [suite]
        while stack:
            item = stack.pop()
            if isinstance(item, unittest.TestSuite):
                stack.extend(list(item))
                continue
            cls = type(item)
            qual = f"{suite_name}.{cls.__module__}.{cls.__name__}"
            if qual not in classes:
                methods = [m for m in dir(cls) if m.startswith("test_") and callable(getattr(cls, m, None))]
                tc_ids: list[str] = []
                raw = getattr(cls, "TC_ID", None)
                if isinstance(raw, str):
                    tc_ids.append(raw)
                elif isinstance(raw, (list, tuple)):
                    tc_ids.extend(str(x) for x in raw)
                also = getattr(cls, "ALSO_COVERS", ())
                if isinstance(also, str):
                    tc_ids.append(also)
                else:
                    tc_ids.extend(str(x) for x in also)
                classes[qual] = {
                    "name": cls.__name__, "module": cls.__module__, "suite": suite_name,
                    "file": sys.modules.get(cls.__module__).__file__ if cls.__module__ in sys.modules else "",
                    "tc_ids": tc_ids, "requirements": tuple(getattr(cls, "REQUIREMENTS", ()) or ()),
                    "methods": methods,
                }
    return classes


def discover_spec_coverage(tests_dir: Path) -> dict[str, list[dict]]:
    """Map TC ids documented in Playwright specs (tests/e2e/ui/playwright/specs/*.spec.ts)."""
    coverage: dict[str, list[dict]] = defaultdict(list)
    specs_dir = tests_dir / "e2e" / "ui" / "playwright" / "specs"
    if not specs_dir.is_dir():
        return {}
    for path in sorted(specs_dir.glob("*.spec.ts")):
        text = path.read_text(encoding="utf-8")
        tests = re.findall(r"(?<![\w.])test\s*\(\s*['\"`]([^'\"`]+)['\"`]", text)
        for tc in sorted(set(re.findall(r"TC-[A-K]\d+", text))):
            coverage[tc].append({
                "name": f"playwright/{path.name}", "module": path.name, "suite": "ui", "file": str(path),
                "tc_ids": [tc], "requirements": tuple(sorted(set(re.findall(r"R-\d+", text)))), "methods": tests,
            })
    return coverage


@runner.tag("meta", "coverage", "p0")
class QaAuthCoverageMapTest(qa.QaCase):
    """元测试：test-plan 中 qa-auth 的 TC 全部落到真实测试类；映射清单可重复生成。"""

    TC_ID = "QA-COVERAGE"
    REQUIREMENTS = ()

    def test_every_assigned_tc_maps_to_a_non_empty_test_class(self):
        plan_text = self.cfg.test_plan_md.read_text(encoding="utf-8")
        primary, assist, all_tcs = parse_matrix(plan_text)
        self.assertEqual(len(primary), EXPECTED_PRIMARY_TC_COUNT,
                         f"test-plan should assign 62 distinct TCs to qa-auth as primary, parsed {len(primary)}: {sorted(primary)}")
        self.assertTrue(EXPECTED_ASSIST <= set(assist), f"assist TC parsing mismatch: {sorted(assist)}")
        classes = discover_classes(self.cfg.tests_dir)
        self.assertGreaterEqual(len(classes), 40, f"expected a substantial number of test classes, found {len(classes)}")

        by_tc: dict[str, list[dict]] = defaultdict(list)
        for info in classes.values():
            for tc in info["tc_ids"]:
                by_tc[tc].append(info)
        spec_coverage = discover_spec_coverage(self.cfg.tests_dir)
        for tc, infos in spec_coverage.items():
            for info in infos:
                by_tc[tc].append(info)

        missing = sorted(tc for tc in primary if tc not in by_tc)
        self.assertEqual(missing, [], f"qa-auth primary TCs without any test class: {missing}")
        self.assertEqual(by_tc.get("QC-NOT-A-TC", []), [])

        for info in classes.values():
            self.assertTrue(info["methods"], f"test class {info['name']} has no test_* methods (empty shell)")
            real_tcs = [tc for tc in info["tc_ids"] if tc in all_tcs]
            for tc in info["tc_ids"]:
                self.assertTrue(tc in all_tcs or tc in META_IDS,
                                f"{info['name']} declares unknown TC id {tc!r} (not in test-plan §7 and not a meta id)")
            if real_tcs:
                self.assertTrue(info["requirements"],
                                f"{info['name']} declares TC(s) {real_tcs} but no REQUIREMENTS mapping")
            elif info["tc_ids"] and not set(info["tc_ids"]) <= META_IDS:
                self.fail(f"{info['name']} declares only unknown TC ids {info['tc_ids']}")

        # Every primary TC is mapped by at least one class whose methods are real (non-placeholder bodies).
        for tc in sorted(primary):
            infos = by_tc[tc]
            self.assertTrue(infos, f"{tc} not mapped")
            for info in infos:
                if not info["file"] or not str(info["file"]).endswith(".py"):
                    continue  # Playwright specs are TypeScript; their test() inventory is checked by test_ui_specs_inventory.py
                source = Path(info["file"]).read_text(encoding="utf-8")
                tree = ast.parse(source)
                funcs = {node.name: node for node in ast.walk(tree) if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef))} if tree else {}
                for method in info["methods"]:
                    node = funcs.get(method)
                    self.assertIsNotNone(node, f"{info['name']}.{method} definition not found")
                    body = list(node.body)
                    if body and isinstance(body[0], ast.Expr) and isinstance(getattr(body[0], "value", None), ast.Constant) and isinstance(body[0].value.value, str):
                        body = body[1:]  # a leading docstring is not a test body
                    real_statements = [stmt for stmt in body if not isinstance(stmt, ast.Pass)]
                    self.assertTrue(real_statements, f"{info['name']}.{method} is an empty placeholder (docstring/pass only)")

        assist_covered = {tc: len(by_tc.get(tc, [])) for tc in sorted(EXPECTED_ASSIST)}
        for tc, count in assist_covered.items():
            self.assertGreaterEqual(count, 1, f"assist TC {tc} has no qa-auth test class coverage")

        self.save_json("qa-auth-coverage.json", {
            "testPlan": str(self.cfg.test_plan_md),
            "primaryTcCount": len(primary),
            "primaryTcs": {tc: {"requirements": sorted(set(primary[tc])), "classes": [i["name"] + "." + m for i in by_tc[tc] for m in i["methods"]]} for tc in sorted(primary)},
            "assistTcs": {tc: {"requirements": sorted(set(assist.get(tc, []))), "classes": [i["name"] for i in by_tc.get(tc, [])]} for tc in sorted(EXPECTED_ASSIST)},
            "suites": {s: {"classes": sum(1 for i in classes.values() if i["suite"] == s),
                           "testMethods": sum(len(i["methods"]) for i in classes.values() if i["suite"] == s)} for s in SUITES},
            "playwrightSpecs": {k: {"tests": len(v[0]["methods"])} for k, v in sorted(spec_coverage.items())},
            "classes": {k: {"tcIds": v["tc_ids"], "requirements": list(v["requirements"]), "methods": v["methods"]} for k, v in sorted(classes.items())},
        })