"""TC-J01 / TC-A05（协作面）：Next.js 静态导出产物检查、Rust 同源托管 SPA/静态资产/MIME/缓存、无 Node 运行依赖、
无外链 CDN、无硬编码主机端口与默认口令；staticDir 缺失时 API 仍可用且静态明确 404。R-124、R-05。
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

EXTERNAL_CDN_HOSTS = (
    "cdn.jsdelivr.net", "unpkg.com", "cdnjs.cloudflare.com", "fonts.googleapis.com", "fonts.gstatic.com",
    "use.typekit.net", "google-analytics.com", "googletagmanager.com", "bootstrapcdn.com", "jsdelivr.net",
)
HARDCODED_HOST_PATTERNS = (
    "localhost:3000", "127.0.0.1:3000", "localhost:9443", "127.0.0.1:9443", "://localhost", "http://127.0.0.1",
)


def _web_root(case: qa.QaCase) -> Path:
    return case.cfg.new_root / "web"


def _assert_export_present(case: qa.QaCase) -> Path:
    out = case.cfg.web_out
    case.assertTrue((out / "index.html").is_file(), f"static export missing: {out / 'index.html'} (run npm run build in new/web)")
    case.assertTrue((out / "_next" / "static").is_dir(), f"static export missing _next/static under {out}")
    return out


@runner.tag("ui", "static", "p0")
class TCJ01StaticExportTest(qa.QaCase):
    """TC-J01：Next.js output:'export' 静态产物 + Rust 直接同源托管、无 Node/外链、离线资源完整（R-124、R-05）。"""

    TC_ID = "TC-J01"
    REQUIREMENTS = ("R-124", "R-05")
    ALSO_COVERS = ("TC-A05",)

    def test_next_config_is_static_export_and_outputs_have_no_node_server_artifacts(self):
        web = _web_root(self)
        config_candidates = [web / "next.config.ts", web / "next.config.mjs", web / "next.config.js"]
        config_file = next((p for p in config_candidates if p.is_file()), None)
        self.assertIsNotNone(config_file, f"next.config.(ts|mjs|js) missing under {web}")
        config_text = config_file.read_text(encoding="utf-8")
        self.assertRegex(config_text, r"output\s*:\s*['\"]export['\"]", "next.config must set output: 'export' (static export)")
        self.assertNotIn("standalone", config_text.replace(" ", ""), "next.config must not use output: 'standalone'")
        package = json.loads((web / "package.json").read_text(encoding="utf-8"))
        scripts = package.get("scripts", {})
        self.assertIn("build", scripts, "web/package.json must define a build script")
        self.assertIn("next build", scripts["build"], "build script must be `next build` (produces the static export)")
        self.assertIn("next", package.get("dependencies", {}), "Next.js dependency missing")
        lock = next((p for p in (web / "package-lock.json", web / "pnpm-lock.yaml", web / "yarn.lock") if p.is_file()), None)
        self.assertIsNotNone(lock, "lockfile (package-lock.json / pnpm-lock.yaml) required for reproducible builds")
        self.assertIn("node", json.dumps(package.get("engines", {})).lower(), "package.json should declare the supported Node version")
        # No Next.js server-only artifacts (API routes / route handlers / SSR server bundle).
        for forbidden in (web / "src" / "pages" / "api", web / "src" / "app" / "api"):
            self.assertFalse(forbidden.exists(), f"API routes are forbidden in a static export: {forbidden}")
        route_files = [p for p in (web / "src" / "app").rglob("route.*")] if (web / "src" / "app").is_dir() else []
        self.assertEqual(route_files, [], f"route handlers are not allowed (static export): {route_files}")

        out = _assert_export_present(self)
        self.assertFalse((out / "server.js").exists(), "static export must not contain server.js")
        self.assertFalse((web / ".next" / "standalone").exists(), "no standalone server output may exist")
        files = [p for p in out.rglob("*") if p.is_file()]
        rels = [p.relative_to(out).as_posix() for p in files]
        exts = {p.suffix.lower() for p in files}
        for required in (".html", ".js", ".css"):
            self.assertIn(required, exts, f"static export must contain {required} assets; got extensions {sorted(exts)}")
        self.assertTrue(any(r.startswith("_next/static/") for r in rels), "hashed JS/CSS bundles under _next/static are required")
        html_files = [p for p in files if p.suffix.lower() == ".html"]
        self.assertGreaterEqual(len(html_files), 2, f"expected multiple exported HTML routes (index/login/...), got {[p.name for p in html_files]}")

        # No external CDN / online fonts / remote scripts in any exported file or source.
        problems: list[str] = []
        for path in files:
            if path.suffix.lower() not in (".html", ".js", ".css", ".txt", ".json"):
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            rel = path.relative_to(out).as_posix()
            if path.suffix.lower() == ".html":
                if re.search(r"<(?:script|link|img|iframe|source|video|audio)[^>]+(?:src|href)\s*=\s*['\"]https?://", text, re.I):
                    problems.append(f"{rel}: external script/style/image URL")
            if path.suffix.lower() == ".css" and re.search(r"(?:url\(|@import)\s*['\"]?https?://", text, re.I):
                problems.append(f"{rel}: external CSS url()/@import")
            for host in EXTERNAL_CDN_HOSTS:
                if host in text:
                    problems.append(f"{rel}: references external CDN host {host}")
            for pattern in HARDCODED_HOST_PATTERNS:
                if pattern in text:
                    problems.append(f"{rel}: hardcoded host/port pattern {pattern!r}")
        self.assertEqual(problems[:10], [], f"static export violates offline/same-origin/no-hardcoded-host rules: {problems[:10]}")
        src_dir = web / "src"
        if src_dir.is_dir():
            for path in src_dir.rglob("*"):
                if path.is_file() and path.suffix.lower() in (".ts", ".tsx", ".js", ".jsx", ".css"):
                    text = path.read_text(encoding="utf-8", errors="replace")
                    self.assertNotIn("next/font/google", text, f"{path.relative_to(web)} must not load online Google Fonts")
                    self.assertNotIn(qa.ADMIN_PASSWORD, text, f"{path.relative_to(web)} must not contain the default admin password")
                    for pattern in ("localhost:3000", "127.0.0.1:9443", "127.0.0.1:3000"):
                        self.assertNotIn(pattern, text, f"{path.relative_to(web)} hardcodes {pattern!r}; API base must be relative /api")
        # Default admin password must never be embedded in the exported frontend.
        password_hits = [p.relative_to(out).as_posix() for p in files
                         if qa.ADMIN_PASSWORD.encode() in p.read_bytes()]
        self.assertEqual(password_hits, [], f"static export must not contain the default admin password: {password_hits}")

    def test_rust_serves_spa_static_assets_mime_cache_headers_same_origin_without_node(self):
        out = _assert_export_present(self)
        index_bytes = (out / "index.html").read_bytes()
        server = self.start_api_server()
        port, host = server.admin_port, server.admin_host
        login_page = http_raw.https_get(port, "/", host=host)
        self.assertStatus(login_page, 200, "GET / without cookie must serve the static SPA shell")
        self.assertIn("text/html", login_page.content_type.lower())
        self.assertIn("charset=utf-8", login_page.content_type.lower())
        self.assertEqual(login_page.body, index_bytes, "GET / must return the exported index.html byte-for-byte")
        cache = (login_page.header("cache-control") or "").lower()
        self.assertIn("no-cache", cache, f"index.html cache-control must be no-cache, got {cache!r}")

        # Final contract (architecture §6.2 / api-contract §4.11): real file first — the static export ships a
        # dedicated prerendered document per management route (out/<route>.html, e.g. instances.html); only a
        # route without an exported document falls back to index.html. Assert byte-for-byte against the exact file.
        for route in ("/login", "/instances", "/config", "/metrics", "/logs", "/audit", "/bans"):
            resp = http_raw.https_get(port, route, host=host)
            self.assertStatus(resp, 200, f"GET {route} (static route, no cookie)")
            self.assertIn("text/html", resp.content_type.lower(), f"{route} must be served as HTML")
            self.assertTrue(resp.body.lstrip().lower().startswith(b"<!doctype html") or b"<html" in resp.body[:600].lower(),
                            f"{route} must return an HTML document")
            exported = out / f"{route.lstrip('/')}.html"
            expected = exported.read_bytes() if exported.is_file() else index_bytes
            self.assertEqual(resp.body, expected,
                             f"{route} must serve {exported.name if exported.is_file() else 'index.html'} byte-for-byte")
            route_cache = (resp.header("cache-control") or "").lower()
            self.assertIn("no-cache", route_cache, f"{route} document must be no-cache, got {route_cache!r}")
        # A route with no exported document falls back to the exported index.html (SPA deep-link fallback).
        fallback = http_raw.https_get(port, "/no-such-exported-route", host=host)
        self.assertStatus(fallback, 200, "unknown app route must SPA-fallback to index.html")
        self.assertEqual(fallback.body, index_bytes, "unknown route must fall back to index.html byte-for-byte")
        fallback_cache = (fallback.header("cache-control") or "").lower()
        self.assertIn("no-cache", fallback_cache, f"SPA fallback must be no-cache, got {fallback_cache!r}")

        # Extract real static asset URLs referenced by the index HTML and fetch them.
        html_text = index_bytes.decode("utf-8", errors="replace")
        asset_urls = sorted(set(re.findall(r'(?:src|href)="(/_next/static/[^"]+)"', html_text)))
        self.assertTrue(any(u.endswith(".js") for u in asset_urls), f"index.html must reference built JS bundles, found {asset_urls[:5]}")
        self.assertTrue(any(u.endswith(".css") for u in asset_urls), f"index.html must reference built CSS bundles, found {asset_urls[:5]}")
        fetched = 0
        for url in asset_urls[:12]:
            resp = http_raw.https_get(port, url, host=host)
            self.assertStatus(resp, 200, f"GET static asset {url}")
            self.assertGreater(len(resp.body), 0, f"static asset {url} must not be empty")
            ctype = resp.content_type.lower()
            if url.endswith(".js"):
                self.assertTrue("javascript" in ctype, f"{url} must be served as JavaScript, got {ctype!r}")
            elif url.endswith(".css"):
                self.assertTrue("text/css" in ctype, f"{url} must be served as text/css, got {ctype!r}")
            cc = (resp.header("cache-control") or "").lower()
            for token in ("public", "max-age=31536000", "immutable"):
                self.assertIn(token, cc, f"{url} must carry long immutable caching (missing {token!r}): {cc!r}")
            self.assertIn("charset=utf-8", ctype, f"{url}: text assets must declare charset=utf-8, got {ctype!r}")
            qa.assert_security_headers(self, resp, f"static asset {url}")
            qa.assert_no_cors_headers(self, resp, f"static asset {url}")
            fetched += 1
        self.assertGreaterEqual(fetched, 2)

        # The API works on the same origin without any Node process; missing static file must not 500.
        self.assertStatus(http_raw.https_get(port, "/api/health", host=host), 200, "same-origin API health without Node")
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD), 200, "same-origin API login without Node")
        missing = http_raw.https_get(port, "/_next/static/does-not-exist-file.js", host=host)
        self.assertIn(missing.status, (200, 404), f"missing hashed asset must be 404 (or explicit SPA fallback), got {missing.status}")
        if missing.status == 200:
            self.assertEqual(missing.body, index_bytes, "SPA fallback for a missing asset must return index.html, not arbitrary content")
        else:
            self.assertNotIn(b"panicked", missing.body)
        # Path traversal / NUL must never serve files outside staticDir.
        for bad_target in ("/../server.json", "/%2e%2e/server.json", "/..%2f..%2fserver.json", "/a%00b"):
            resp = http_raw.https_get(port, bad_target, host=host)
            self.assertIn(resp.status, (400, 404), f"GET {bad_target} must be rejected with 400/404, got {resp.status}")
            self.assertNotIn(b'"version"', resp.body[:200], f"GET {bad_target} must not expose files outside staticDir")
        # Non-GET/HEAD on static routes -> 405.
        post_root = http_raw.https_request(port, "POST", "/", host=host, json_body={})
        self.assertEqual(post_root.status, 405, f"POST / on static routes must be 405, got {post_root.status}")
        allow = (post_root.header("allow") or "").upper()
        self.assertTrue("GET" in allow and "HEAD" in allow, f"405 Allow should include GET and HEAD, got {post_root.header('allow')!r}")

    def test_missing_static_dir_keeps_api_available_and_returns_404(self):
        server = self.start_api_server(static_dir=self.run_dir / "no-such-static-dir")
        port, host = server.admin_port, server.admin_host
        for path in ("/", "/login", "/instances"):
            resp = http_raw.https_get(port, path, host=host)
            self.assertEqual(resp.status, 404, f"with missing staticDir, GET {path} must return 404, got {resp.status}")
            self.assertNotIn(b"<html", resp.body[:300].lower(), "static 404 must not return an HTML page")
            self.assertNotIn(b"panicked", resp.body)
        self.assertStatus(http_raw.https_get(port, "/api/health", host=host), 200, "API health works when staticDir is missing")
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD), 200, "login works when staticDir is missing")
        admin = self.admin(server)
        self.assertStatus(admin.get("/api/instances"), 200, "authenticated API works when staticDir is missing")
        self.assertEqual(admin.get("/api/instances").json(), {"items": []})