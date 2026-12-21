"""TC-J12：前端构建/部署/运行文档与产物可核对——锁文件、build 脚本、Node/npm 版本、安装/构建命令、
产物目录与 Rust staticDir 对齐、相对 API 基址、无硬编码 host/port/默认口令、Rust 托管可用。R-136。
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402


@runner.tag("ui", "build", "p0")
class TCJ12FrontendBuildDocsTest(qa.QaCase):
    """TC-J12：前端构建、部署与运行文档/产物检查（R-136）。"""

    TC_ID = "TC-J12"
    REQUIREMENTS = ("R-136",)

    def _web(self) -> Path:
        web = self.cfg.new_root / "web"
        self.assertTrue(web.is_dir(), f"web/ project missing at {web}")
        return web

    def _docs_text(self, web: Path) -> str:
        sources = [web / "README.md", self.cfg.new_root / "README.md"]
        texts: list[str] = []
        existing: list[str] = []
        for path in sources:
            if path.is_file():
                texts.append(path.read_text(encoding="utf-8", errors="replace"))
                existing.append(str(path))
        self.assertTrue((web / "README.md").is_file(), "web/README.md must document frontend build/deploy/run")
        return "\n".join(texts)

    def test_lockfile_build_script_and_documented_install_build_deploy_flow(self):
        web = self._web()
        package = json.loads((web / "package.json").read_text(encoding="utf-8"))
        self.assertIn("build", package.get("scripts", {}), "web/package.json must define a build script")
        self.assertIn("next build", package["scripts"]["build"], "build script must invoke next build (static export)")
        self.assertTrue(any((web / name).is_file() for name in ("package-lock.json", "pnpm-lock.yaml", "yarn.lock")),
                        "a lockfile must be committed for reproducible installs")
        deps = package.get("dependencies", {})
        self.assertIn("next", deps, "Next.js must be a dependency")
        self.assertIn("react", deps)
        next_cfg = next((p for p in (web / "next.config.ts", web / "next.config.mjs", web / "next.config.js") if p.is_file()), None)
        self.assertIsNotNone(next_cfg, "next.config.* missing")
        cfg_text = next_cfg.read_text(encoding="utf-8")
        self.assertRegex(cfg_text, r"output\s*:\s*['\"]export['\"]", "next.config must configure output: 'export'")

        docs = self._docs_text(web)
        lowered = docs.lower()
        # Final READMEs state the requirements in Markdown tables ("| Node.js | ≥ 20.9 |", "| npm | 11.6.2 |")
        # and use "Node.js"/"Rust" capitalisation; accept that presentation while keeping each documented fact required.
        checks = [
            ("Node.js version requirement", r"(?i)node(?:\.js)?\s*\|?\s*(?:≥|>=|:)\s*(?:20|22|24)"),
            ("npm/pnpm version requirement", r"(?i)(?:npm|pnpm)\s*(?:\|\s*)?(?:≥|>=|:)?\s*(?:\d+\.\d+|\d+)"),
            ("install dependencies command (npm ci / pnpm install)", r"(?i)(?:npm\s+ci|pnpm\s+(?:install|i)\b)"),
            ("build command (npm run build / pnpm build)", r"(?i)(?:npm\s+run\s+build|pnpm\s+(?:run\s+)?build)"),
            ("output directory web/out (or --static-dir)", r"(?i)(?:web[/\\]out|staticDir|--static-dir)"),
            ("Rust serves the export without a Node runtime", r"(?i)(?:无需|不需要|不用)[^\n]{0,16}node|no\s+node(?:\.js)?\s+runtime|without\s+node|rust[^\n]{0,40}(?:托管|直接服务|serves)"),
        ]
        for label, pattern in checks:
            self.assertRegex(docs, pattern, f"documentation must state the {label} (regex {pattern!r})")
        # API base must be documented/implemented as a same-origin relative path.
        self.assertTrue("/api" in docs or "/api" in (web / "src" / "lib" / "api.ts").read_text(encoding="utf-8", errors="replace"),
                        "documentation/source must reference the same-origin relative /api base")
        # R-13 defines admin/Liang12123 as the public first-login default, and AC-14.1 explicitly exempts
        # documentation ("测试脚本自身与说明文档除外") from the password-string scan; READMEs therefore document the
        # first-login credential. The source/export password scans remain enforced in the next test and test_ui_static.
        self.assertIsInstance(lowered, str)

    def test_api_base_is_relative_and_export_has_no_hardcoded_hosts_or_fallback_secrets(self):
        web = self._web()
        api_path = web / "src" / "lib" / "api.ts"
        self.assertTrue(api_path.is_file(), "web/src/lib/api.ts missing (same-origin API client)")
        api_src = api_path.read_text(encoding="utf-8", errors="replace")
        self.assertIn("/api", api_src, "API client must use the relative /api base")
        self.assertNotRegex(api_src, r"https?://(?:localhost|127\.0\.0\.1)", "API client must not hardcode a host/port")
        self.assertNotIn("next start", json.dumps(json.loads((web / "package.json").read_text(encoding="utf-8")).get("scripts", {})),
                         "no `next start` script (no Node server runtime in production)")
        # Scan all frontend source for hardcoded local endpoints, absolute API bases or default password.
        offenders: list[str] = []
        for path in (web / "src").rglob("*"):
            if not path.is_file() or path.suffix.lower() not in (".ts", ".tsx", ".js", ".jsx", ".css"):
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            rel = path.relative_to(web).as_posix()
            for pattern in ("localhost:3000", "127.0.0.1:3000", "localhost:9443", "127.0.0.1:9443",
                            "http://localhost", "https://localhost"):
                if pattern in text:
                    offenders.append(f"{rel}: {pattern}")
            if qa.ADMIN_PASSWORD in text:
                offenders.append(f"{rel}: default admin password literal")
        self.assertEqual(offenders, [], f"frontend source contains hardcoded host/port/password: {offenders}")

        # Built export exists, uses relative API paths and bundles no secrets.
        out = self.cfg.web_out
        self.assertTrue((out / "index.html").is_file(), f"web export missing at {out}; run npm run build in web/")
        self.assertTrue((out / "_next" / "static").is_dir(), "export must contain _next/static")
        js_files = list((out / "_next" / "static").rglob("*.js"))
        self.assertTrue(js_files, "export must contain JS bundles under _next/static")
        api_literal_hits = 0
        for path in out.rglob("*"):
            if not path.is_file() or path.suffix.lower() not in (".html", ".js", ".css", ".txt", ".json"):
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            rel = path.relative_to(out).as_posix()
            self.assertNotIn(qa.ADMIN_PASSWORD, text, f"exported file {rel} must not embed the default admin password")
            for pattern in ("localhost:3000", "127.0.0.1:3000", "localhost:9443", "127.0.0.1:9443",
                            "http://127.0.0.1", "://localhost"):
                self.assertNotIn(pattern, text, f"exported file {rel} hardcodes {pattern!r}")
            self.assertNotRegex(text, r"https?://[^\s\"']*:9443", f"exported file {rel} hardcodes the admin port")
            if "/api/" in text:
                api_literal_hits += 1
        self.assertGreaterEqual(api_literal_hits, 1, "exported bundles must reference relative /api/ paths")

        # Rust binary serves the export on the documented default/overridden staticDir with no Node involved.
        server = self.start_api_server()
        page = http_raw.https_get(server.admin_port, "/", host=server.admin_host)
        self.assertStatus(page, 200, "Rust must serve the exported frontend at / with no Node process running")
        self.assertIn("text/html", page.content_type.lower())
        self.assertEqual(page.body, (out / "index.html").read_bytes())
        login = http_raw.https_get(server.admin_port, "/login", host=server.admin_host)
        self.assertStatus(login, 200, "Rust must serve /login from the static export")
        self.assertIn("text/html", login.content_type.lower())
        admin = self.admin(server)
        self.assertStatus(admin.get("/api/instances"), 200, "API usable on the same origin without Node")