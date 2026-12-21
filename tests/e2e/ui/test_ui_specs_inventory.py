"""UI 测试资产清单自检：Playwright 项目/配置/12 个 spec 存在、非空、无 .skip/.only/fixme 等禁用标记，
并覆盖 TC-J01…TC-J12、TC-F03/TC-F04/TC-F08、TC-C14(UI) 所需 spec 文件。"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import runner  # noqa: E402
import qa_support as qa  # noqa: E402

EXPECTED_SPECS: dict[str, tuple[str, ...]] = {
    "login.spec.ts": ("TC-J02", "TC-B03", "TC-A05"),
    "session.spec.ts": ("TC-J03", "TC-J11"),
    "overview.spec.ts": ("TC-J04", "TC-C14"),
    "instances.spec.ts": ("TC-J05", "TC-J06", "TC-F03", "TC-F08"),
    "config.spec.ts": ("TC-F04", "TC-F05", "TC-F06"),
    "metrics.spec.ts": ("TC-J07",),
    "logs.spec.ts": ("TC-J08",),
    "audit.spec.ts": ("TC-J09",),
    "bans.spec.ts": ("TC-J10",),
    "robustness.spec.ts": ("TC-J11",),
    "a11y.spec.ts": ("TC-J11",),
    "static.spec.ts": ("TC-J01",),
}
FORBIDDEN = (
    re.compile(r"\btest\.skip\s*\("), re.compile(r"\btest\.only\s*\("), re.compile(r"\btest\.fixme\s*\("),
    re.compile(r"\bdescribe\.(?:skip|only|fixme)\s*\("), re.compile(r"\b(?:xtest|xit|xdescribe)\s*\("),
    re.compile(r"//\s*(?:TODO|FIXME|XXX|HACK)\b"),
)


@runner.tag("ui", "inventory", "meta")
class UISpecsInventoryTest(qa.QaCase):
    """元测试：确认 Playwright 工程与 spec 资产完整且不是占位/跳过用例（不启动 server）。"""

    TC_ID = "UI-INVENTORY"
    REQUIREMENTS = ()

    def test_playwright_project_assets_exist_and_specs_have_no_skip_only_or_empty_tests(self):
        pw = self.cfg.tests_dir / "e2e" / "ui" / "playwright"
        for name in ("package.json", "playwright.config.ts", "helpers.ts"):
            path = pw / name
            self.assertTrue(path.is_file(), f"Playwright project file missing: {path}")
        package = json.loads((pw / "package.json").read_text(encoding="utf-8"))
        self.assertIn("@playwright/test", package.get("devDependencies", {}), "package.json must pin @playwright/test")
        config_text = (pw / "playwright.config.ts").read_text(encoding="utf-8")
        self.assertIn("forbidOnly: true", config_text, "playwright.config.ts must forbid .only")
        self.assertIn("testDir: './specs'", config_text)
        self.assertIn("ignoreHTTPSErrors: true", config_text)
        self.assertIn("width: 1366", config_text, "default viewport must be 1366x768 per R-135/R-159")
        self.assertIn("locale: 'zh-CN'", config_text)

        specs_dir = pw / "specs"
        self.assertTrue(specs_dir.is_dir(), f"specs directory missing: {specs_dir}")
        actual_specs = sorted(p.name for p in specs_dir.glob("*.spec.ts"))
        self.assertEqual(actual_specs, sorted(EXPECTED_SPECS.keys()), f"spec inventory mismatch: {actual_specs}")
        total_tests = 0
        for name, expected_tcs in EXPECTED_SPECS.items():
            path = specs_dir / name
            text = path.read_text(encoding="utf-8")
            self.assertGreater(len(text.strip()), 500, f"{name} looks like a placeholder (too small)")
            for tc in expected_tcs:
                self.assertIn(tc, text, f"{name} must document its mapped TC {tc}")
            test_calls = re.findall(r"(?<![\w.])test\s*\(\s*['\"`]", text)
            self.assertGreaterEqual(len(test_calls), 1, f"{name} must contain real test(...) cases")
            total_tests += len(test_calls)
            for pattern in FORBIDDEN:
                self.assertIsNone(pattern.search(text), f"{name} contains a forbidden skip/only/TODO marker: {pattern.pattern}")
            # Each spec must actually drive the browser page and assert with expect(...).
            self.assertIn("expect(", text, f"{name} must contain real assertions")
            self.assertIn("page", text, f"{name} must drive the UI through the page fixture")
        self.assertGreaterEqual(total_tests, 20, f"expected a meaningful number of UI tests, counted {total_tests}")
        helpers = (pw / "helpers.ts").read_text(encoding="utf-8")
        self.assertIn("SERVER_BIN", helpers)
        self.assertIn("CLIENT_BIN", helpers)
        self.assertIn("WEB_OUT", helpers)
        self.assertIn("newContext", helpers)
        self.assertNotIn("test.skip", helpers, "helpers must not silently skip tests")


if __name__ == "__main__":
    import unittest

    unittest.main()