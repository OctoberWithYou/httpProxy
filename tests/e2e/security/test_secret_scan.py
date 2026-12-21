"""TC-K07（qa-auth 协作面）：秘密标记注入与多表面扫描——口令/会话/CSRF/tunnelToken/Authorization/Cookie/请求体/query
不得出现在日志 API/文件、审计 API/文件、指标 API、数据目录（按契约允许的例外除外）、静态产物与客户端输出中。

断言来源：docs/requirements.md R-14/R-115、docs/architecture.md §11.5、docs/api-contract.md §4.9/§4.10、test-plan §8.9。
"""
from __future__ import annotations

import json
import secrets
import sys
import time
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import secret_scan  # noqa: E402
import qa_support as qa  # noqa: E402

VICTIM = "127.0.0.1"
ADMIN_HOST = "::1"


def _sid_from_cookie(cookie: str | None) -> str:
    if not cookie:
        return ""
    return cookie.split("=", 1)[1] if cookie.startswith("httpx_admin_session=") else cookie


def _raw_proxy(proxy_port: int, method: str, target: str, headers: list[tuple[str, str]], body: bytes | None = None,
               timeout: float = 20.0) -> bytes:
    payload = http_raw.build_request_bytes(method, target, headers, body, default_host=f"127.0.0.1:{proxy_port}")
    return http_raw.raw_tls_exchange("127.0.0.1", proxy_port, payload, recv_timeout=timeout, max_bytes=1 << 20)


@runner.tag("security", "secrets", "p1")
class TCK07SecretScanTest(qa.QaCase):
    """TC-K07：真实服务器+客户端+代理流量注入秘密标记，扫描日志/审计/指标/数据目录/静态产物/客户端输出。"""

    TC_ID = "TC-K07"
    REQUIREMENTS = ("R-115", "R-14")

    def test_secret_markers_never_appear_on_any_surface(self):
        harness.skip_if_missing_client(self.cfg)
        runid = secrets.token_hex(3)
        password = qa.ADMIN_PASSWORD
        m_badpass = f"SECRET-PASS-{runid}"
        m_auth = f"SECRET-AUTH-{runid}"
        m_cookie = f"SECRET-COOKIE-{runid}"
        m_body = f"SECRET-BODY-{runid}"
        m_query = f"SECRET-QUERY-{runid}"
        wrong_user = f"scanuser-{runid}"

        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        sid_admin = _sid_from_cookie(admin.cookie)
        csrf_admin = admin.csrf or ""
        self.assertEqual(len(sid_admin), 64)
        self.assertEqual(len(csrf_admin), 64)

        target = self.start_target()
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, qa.unique("secret-inst"), p, t, target.port)
        self.assertStatus(created, 201)
        inst = created.json()
        iid, token = inst["id"], inst["tunnelToken"]
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        client = self.connect_client(admin, inst, client_id=f"scan-{runid}", log_level="trace")

        # Successful login from 127.0.0.1 (captures a second session id/csrf that must also never leak).
        login1 = qa.login_raw(server, "admin", password, host=VICTIM)
        self.assertStatus(login1, 200)
        api_v = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v.login_ok()
        sid1, csrf1 = _sid_from_cookie(api_v.cookie), api_v.csrf or ""
        self.assertEqual(len(sid1), 64)

        # Failed login with a submitted username and a secret password marker (username is kept, password never).
        failed = qa.login_raw(server, wrong_user, m_badpass, host=VICTIM)
        self.assert_error(failed, 401, "INVALID_CREDENTIALS")
        self.assertFalse(failed.set_cookie)

        # Proxy request carrying secret markers in Authorization, Cookie, JSON body and query string.
        headers = [
            ("Host", "127.0.0.1"), ("Authorization", f"Bearer {m_auth}"),
            ("Cookie", f"sid={m_cookie}"), ("Content-Type", "application/json"),
        ]
        body = json.dumps({"marker": m_body}).encode("utf-8")
        reply1 = _raw_proxy(p, "POST", f"/echo?token={m_query}", headers, body)
        self.assertTrue(reply1.startswith(b"HTTP/1.1 200"), f"proxy /echo must return 200: {reply1[:160]!r}")

        # Whitelist-blocked request also carries markers (must be logged without query/header/body values).
        self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["10.0.0.0/8"]}), 200)
        time.sleep(0.4)
        reply_blocked = _raw_proxy(p, "GET", f"/blocked?token={m_query}", [("Host", "127.0.0.1"), ("Authorization", f"Bearer {m_auth}"),
                                                                      ("Cookie", f"sid={m_cookie}")])
        self.assertTrue(reply_blocked.startswith(b"HTTP/1.1 403"), f"whitelist block must answer 403: {reply_blocked[:160]!r}")
        self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": []}), 200)

        # Second pass at trace level (server logLevel=trace + client --log-level trace).
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "trace"}), 200)
        harness.poll_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "trace", timeout=2.5, interval=0.1)
        time.sleep(0.2)
        login2 = qa.login_raw(server, "admin", password, host=VICTIM)
        self.assertStatus(login2, 200)
        api_v2 = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v2.login_ok()
        sid2, csrf2 = _sid_from_cookie(api_v2.cookie), api_v2.csrf or ""
        reply2 = _raw_proxy(p, "POST", f"/echo?token={m_query}", headers, body)
        self.assertTrue(reply2.startswith(b"HTTP/1.1 200"), f"trace-level proxy /echo must return 200: {reply2[:160]!r}")

        # Flush barrier: the three proxied requests must be visible as proxy access entries before scanning.
        # (Whether access-log messages carry method/path/status and use the fixed `access` module is asserted
        # separately in the log suites; this secret-leak scan only needs the request-log entries to exist.)
        self.wait_logs(admin, lambda items: sum(1 for it in items if "proxy access" in it["message"]) >= 3,
                       timeout=5.0, what="proxy access log entries for the secret-scan requests")
        time.sleep(0.6)

        request_markers = [m_auth, m_cookie, m_body, m_query, m_badpass]
        session_markers = [sid_admin, sid1, sid2, csrf_admin, csrf1, csrf2]
        all_markers = [password, token] + request_markers + session_markers + ["PRIVATE KEY"]
        non_token_markers = [password] + request_markers + session_markers

        logs_items = self.logs_all(admin)
        logs_text = json.dumps(logs_items, ensure_ascii=False)
        audit_items = admin.audit(limit=500)
        audit_text = json.dumps(audit_items, ensure_ascii=False)
        snapshot_texts = "\n".join([
            admin.get("/api/metrics/snapshot").text(),
            admin.get(f"/api/metrics/snapshot?instanceId={iid}").text(),
            admin.get("/api/metrics/history?metric=http.requests&range=1m").text(),
            admin.get("/api/bans").text(),
            admin.get("/api/health").text(),
            admin.get("/api/config").text(),
        ])
        error_texts = "\n".join([
            failed.text(),
            admin.get("/api/does-not-exist").text(),
            admin.patch("/api/config", json_body={"logLevel": "verbose"}).text(),
            admin.request("PATCH", "/api/config", json_body={"logLevel": "debug"}, csrf=False).text(),
        ])
        instance_texts = admin.get("/api/instances").text() + "\n" + admin.get(f"/api/instances/{iid}").text()
        self.assertIn(token, instance_texts, "sanity: authenticated instance API is the allowed place for the tunnelToken")

        api_surfaces = {
            "logs API (all levels/pages)": logs_text,
            "audit API": audit_text,
            "metrics snapshot/history/bans/health/config API": snapshot_texts,
            "error responses": error_texts,
        }
        for surface, text in api_surfaces.items():
            qa.scan_text_for_secrets(self, text, all_markers, f"API surface: {surface}")
        # Instance API: allowed to carry tunnelToken, forbidden to carry any other secret.
        qa.scan_text_for_secrets(self, instance_texts, [m for m in all_markers if m != token], "instance API (non-token secrets)")

        # Audit keeps the submitted username but never the password.
        failures = [ev for ev in audit_items if ev["action"] == "auth.login.failure" and ev["actor"] == wrong_user]
        self.assertTrue(failures, f"failed-login audit must keep submitted username {wrong_user!r} as actor")
        self.assertFalse(any(m_badpass in it["message"] for it in logs_items), "password marker must never appear in log messages")
        self.assertIn(wrong_user, logs_text + audit_text, "submitted username should be traceable in logs/audit for forensics")

        # Searching logs by any secret marker must not return matching log entries.
        for marker in (password, token, m_auth, m_cookie, m_body, m_query, m_badpass, sid1, csrf1):
            resp = admin.get(f"/api/logs?q={marker}&limit=500")
            self.assertStatus(resp, 200, "GET /api/logs?q=<marker>")
            self.assertNotIn(marker, resp.text(), f"GET /api/logs?q=<marker> must not echo or return entries containing {marker[:14]}…")
            self.assertEqual(resp.json()["items"], [], f"no log entry may match secret marker query {marker[:14]}…")

        # Persistent data directory scan (UTF-8/UTF-16LE/URL-encoded forms).
        data_dir = server.data_dir
        hits_a = secret_scan.scan_tree(data_dir, non_token_markers)
        self.assertEqual(hits_a, [], f"secret markers leaked into dataDir files: {hits_a!r}")
        hits_key = secret_scan.scan_tree(data_dir, ["PRIVATE KEY"], exclude={"self-signed.key"})
        self.assertEqual(hits_key, [], f"PRIVATE KEY content leaked outside the allowed TLS key file: {hits_key!r}")
        hits_token = secret_scan.scan_tree(data_dir, [token])
        token_paths = sorted(h["path"] for h in hits_token)
        self.assertTrue(set(token_paths) <= {"instances.json"},
                        f"full tunnelToken may only be persisted in instances.json (architecture §11.5), found in {token_paths}")
        self.assertIn("instances.json", token_paths, "sanity: instances.json persists the tunnelToken by design")
        # The explicit log/audit files must exist and be clean too (covered above, asserted for clarity).
        for rel in ("logs/server.log", "audit/audit.jsonl"):
            path = data_dir / rel
            self.assertTrue(path.is_file(), f"{rel} must exist for the scan")
            found = secret_scan.scan_file(path, all_markers)
            self.assertEqual(found, [], f"{rel} contains forbidden markers: {found!r}")
        # Logs JSONL lines are valid JSON objects and none contains a forbidden marker.
        for line in (data_dir / "logs" / "server.log").read_text(encoding="utf-8").splitlines():
            if line.strip():
                entry = json.loads(line)
                self.assertIsInstance(entry, dict)
                qa.scan_text_for_secrets(self, line, all_markers, "logs/server.log line")

        # Static export (served by Rust, no server-side secrets/data embedded).
        web_out = self.cfg.web_out
        self.assertTrue((web_out / "index.html").is_file(), f"static export missing at {web_out}; build the frontend before running this suite")
        static_hits = secret_scan.scan_tree(web_out, all_markers)
        self.assertEqual(static_hits, [], f"static export contains forbidden secrets: {static_hits[:5]!r}")

        # Client output (started with --log-level trace) must never contain the full token or request markers.
        client_text = client.stdout_text(500000) + "\n" + client.stderr_text(500000)
        self.assertTrue(client_text.strip(), "client must have written diagnostic output at trace level")
        qa.scan_text_for_secrets(self, client_text, [password, token] + request_markers + session_markers + ["PRIVATE KEY"], "client stdout/stderr")
        # TLS private key file is allowed to contain PRIVATE KEY; everything else in the tree is not.
        self.assertIn("PRIVATE KEY", (data_dir / "tls" / "self-signed.key").read_text(encoding="utf-8"))

        evidence = {
            "runId": runid,
            "markersInjected": {"count": len(all_markers), "categories": ["password", "sessionId", "csrfToken", "tunnelToken", "authorization", "cookie", "body", "query", "badPassword", "privateKey"]},
            "surfacesScanned": ["logs API", "audit API", "metrics API", "bans/health/config/error APIs", "instance API (non-token)",
                                 "dataDir tree", "logs/server.log", "audit/audit.jsonl", "static export", "client stdout/stderr", "/api/logs?q=<marker>"],
            "allowedLocationsConfirmed": {"tunnelToken": token_paths, "privateKey": ["tls/self-signed.key"]},
            "hits": {"dataDirNonToken": hits_a, "privateKeyOutsideKeyFile": hits_key, "static": static_hits},
            "logEntriesObserved": len(logs_items),
            "auditEntriesObserved": len(audit_items),
        }
        self.save_json("secret-scan-evidence.json", evidence)

    def test_failed_login_username_traceable_password_never_logged_or_audited(self):
        runid = secrets.token_hex(3)
        wrong_user = f"forensic-{runid}"
        secret_pw = f"SECRET-PASS-{runid}"
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        resp = qa.login_raw(server, wrong_user, secret_pw, host=VICTIM)
        self.assert_error(resp, 401, "INVALID_CREDENTIALS")
        failure = self.wait_audit(admin, action="auth.login.failure", timeout=4.0, what="failed login audit event")
        self.assertEqual(failure["actor"], wrong_user, "failed-login audit actor must be the submitted username")
        self.assertEqual(failure["sourceIp"], VICTIM)
        self.assertEqual(failure["result"], "failure")
        logs = self.logs_all(admin)
        blob = json.dumps(logs, ensure_ascii=False)
        self.assertNotIn(secret_pw, blob, "password submitted in a failed login must never be logged")
        self.assertNotIn(secret_pw, json.dumps(admin.audit(limit=500), ensure_ascii=False), "password must never be audited")
        self.assertNotIn(secret_pw, resp.text(), "failed login response must not echo the password")
        q = admin.get(f"/api/logs?q={secret_pw}")
        self.assertStatus(q, 200)
        self.assertEqual(q.json()["items"], [], "searching logs by the submitted password must match nothing")
        # The raw log file and audit file on disk are equally clean.
        for rel in ("logs/server.log", "audit/audit.jsonl"):
            self.assertEqual(secret_scan.scan_file(server.data_dir / rel, [secret_pw, qa.ADMIN_PASSWORD]), [],
                             f"{rel} contains a password value")