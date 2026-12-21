"""TC-A11 / TC-B01…TC-B06：管理员认证、会话、Cookie、CSRF、登出与认证时间口径。

断言来源：docs/api-contract.md §1.2/§4.1/§4.2/§4.3、docs/config.md §3.2、docs/requirements.md
R-11/R-13/R-15…R-19/R-149。每个用例使用独立 dataDir 与动态端口（HarnessCase）。
"""
from __future__ import annotations

import json
import re
import sys
import time
from datetime import timedelta
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402

HEX64 = re.compile(r"^[0-9a-f]{64}$")


def _parse_cookie(resp: http_raw.HttpResponse) -> tuple[str, str, dict[str, str]]:
    """Return ``(set_cookie_raw, session_id, attrs)`` from the login response."""
    cookies = resp.set_cookie
    assert cookies, f"login response must carry Set-Cookie; headers={resp.headers!r}"
    raw = next((c for c in cookies if c.startswith("httpx_admin_session=")), cookies[0])
    parts = [p.strip() for p in raw.split(";")]
    name, _, value = parts[0].partition("=")
    attrs: dict[str, str] = {}
    for part in parts[1:]:
        key, _, val = part.partition("=")
        attrs[key.strip().lower()] = val.strip()
    return raw, value, attrs


def _api_with(server: harness.ServerHandle, sid: str, csrf: str | None = None) -> http_raw.AdminApi:
    api = http_raw.AdminApi(server.admin_port, host=server.admin_host)
    api.cookie = f"httpx_admin_session={sid}"
    api.csrf = csrf
    return api


@runner.tag("auth", "time", "ban", "p1")
class TCA11AuthClockTest(qa.QaCase):
    """TC-A11：API 时间 RFC3339 UTC、1 分钟档 Retry-After 与实际剩余一致（R-11）。"""

    TC_ID = "TC-A11"
    REQUIREMENTS = ("R-11",)

    def test_api_timestamps_are_utc_rfc3339_and_near_now(self):
        server = self.start_api_server()
        api = self.admin(server)
        login = qa.admin_session(server)
        self.assertStatus(login, 200, "admin login")
        body = login.json()

        before = qa.utcnow()
        resp = api.patch("/api/config", json_body={"logLevel": "debug"})
        self.assertStatus(resp, 200, "PATCH logLevel")
        after = qa.utcnow()

        expires_at = self.assert_rfc3339(body["expiresAt"], "login.expiresAt")
        self.assertGreaterEqual((expires_at - before).total_seconds(), qa.DEFAULT_CONFIG["sessionTtlSeconds"] - 3.0)
        self.assertLessEqual((expires_at - after).total_seconds(), qa.DEFAULT_CONFIG["sessionTtlSeconds"] + 3.0)

        inst_resp = qa.create_instance(api, "clock-inst", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(inst_resp, 201, "create instance")
        inst = inst_resp.json()
        since = self.assert_near_now(inst["status"]["since"], tolerance=4.0, what="instance.status.since")

        audit = self.audit_since(api)
        self.assertTrue(audit, "audit must not be empty after login + PATCH + create")
        for item in audit:
            self.assert_audit_item_shape(item)
            self.assert_near_now(item["ts"], tolerance=10.0, what="audit.ts")

        logs = self.logs_all(api)
        self.assertTrue(logs, "logs must not be empty")
        for item in logs:
            # R-11 covers timestamps here; the fixed module-name set is asserted in the log suites.
            self.assert_log_item_shape(item, check_module=False)
            self.assert_near_now(item["ts"], tolerance=15.0, what="log.ts")

        cfg = api.get("/api/config").json()
        self.assertTrue(qa.is_rfc3339_z(cfg["values"].get("updatedAt", qa.rfc3339())), "sanity")
        self.assertTrue(qa.is_rfc3339_z(self.bans_api(api)["lastLoadedAt"]), "bans.lastLoadedAt must be RFC3339 Z")
        # All explicit contract timestamps end with Z and carry millisecond precision.
        for value, label in ((body["expiresAt"], "expiresAt"), (inst["status"]["since"], "since")):
            self.assertRegex(value, r"Z$", f"{label} must be UTC with trailing Z: {value!r}")
        self.assertGreaterEqual(since, before - timedelta(seconds=5))

    def test_retry_after_and_retry_after_seconds_track_server_clock(self):
        # The ban target is 127.0.0.1; the verification session must come from ::1 (ban invalidates the banned IP's sessions).
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host="::1")
        for _ in range(4):
            r = qa.login_raw(server, "admin", "wrong-password-qa")
            self.assertStatus(r, 401)
        before_trigger = qa.utcnow()
        fifth = qa.login_raw(server, "admin", "wrong-password-qa")
        after_trigger = qa.utcnow()
        body = self.assert_error(fifth, 429, "IP_BANNED")
        ban = body["ban"]
        self.assertEqual(ban["failedCount"], 5)
        self.assertFalse(ban["permanent"])
        locked = self.assert_rfc3339(ban["lockedUntil"], "ban.lockedUntil")
        self.assertGreaterEqual((locked - before_trigger).total_seconds(), 60.0 - 3.0)
        self.assertLessEqual((locked - after_trigger).total_seconds(), 60.0 + 3.0)
        retry_header = fifth.header("retry-after")
        self.assertIsNotNone(retry_header, "temporary ban must return a Retry-After header")
        self.assertRegex(retry_header, r"^\d+$", f"Retry-After must be integer seconds, got {retry_header!r}")
        self.assertIsInstance(ban["retryAfterSeconds"], int)
        self.assertGreaterEqual(ban["retryAfterSeconds"], 1)
        self.assertLessEqual(ban["retryAfterSeconds"], 60)
        self.assertLessEqual(abs(int(retry_header) - ban["retryAfterSeconds"]), 1,
                             f"Retry-After={retry_header} vs retryAfterSeconds={ban['retryAfterSeconds']}")

        first_retry = int(retry_header)
        time.sleep(1.3)
        again = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD)
        body2 = self.assert_error(again, 429, "IP_BANNED")
        self.assertEqual(body2["ban"]["lockedUntil"], ban["lockedUntil"], "lockedUntil must be stable during lock")
        second_header = again.header("retry-after")
        self.assertIsNotNone(second_header)
        self.assertLessEqual(int(second_header), first_retry, "Retry-After must not increase during lock")
        self.assertGreaterEqual(int(second_header), max(1, first_retry - 3),
                                f"Retry-After should follow real elapsed seconds: first={first_retry}, second={second_header}")
        # LockedUntil is the single source of truth: retryAfterSeconds == ceil((lockedUntil - now)/1s) ±1
        remaining = (locked - qa.utcnow()).total_seconds()
        self.assertLessEqual(abs(body2["ban"]["retryAfterSeconds"] - remaining), 2.5,
                             f"retryAfterSeconds={body2['ban']['retryAfterSeconds']} vs remaining={remaining:.2f}s")
        self.assertEqual(self.api_ban_record(admin)["bannedUntil"], ban["lockedUntil"])


@runner.tag("auth", "p0")
class TCB01FixedAdminTest(qa.QaCase):
    """TC-B01：固定唯一管理员 admin/Liang12123，无用户管理入口（R-13、R-149）。"""

    TC_ID = "TC-B01"
    REQUIREMENTS = ("R-13", "R-149")

    def test_default_admin_login_succeeds_on_fresh_data_dir(self):
        server = self.start_api_server()
        resp = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(resp, 200, "default admin login on fresh dataDir")
        body = resp.json()
        self.assertEqual(body["user"].get("username"), "admin")
        self.assertEqual(body["user"].get("role"), "admin")
        self.assertTrue(HEX64.match(body.get("csrfToken", "")), f"csrfToken must be 64 hex: {body.get('csrfToken')!r}")
        raw_cookie, sid, _attrs = _parse_cookie(resp)
        self.assertTrue(HEX64.match(sid), f"session id must be 64 hex, got {sid!r}")
        self.assertIn("httpx_admin_session=", raw_cookie)

    def test_credential_variants_rejected_counted_and_cleared_by_success(self):
        server = self.start_api_server()
        variants = [
            ("Admin", qa.ADMIN_PASSWORD),
            ("ADMIN", qa.ADMIN_PASSWORD),
            ("admin ", qa.ADMIN_PASSWORD),
            (" admin", qa.ADMIN_PASSWORD),
            ("admin", "liang12123"),
            ("admin", "LIANG12123"),
            ("admin", qa.ADMIN_PASSWORD + " "),
            ("", qa.ADMIN_PASSWORD),
            ("admin", ""),
            ("", ""),
        ]
        for username, password in variants:
            resp = qa.login_raw(server, username, password)
            label = f"username={username!r} password={'<correct>' if password == qa.ADMIN_PASSWORD else '<variant>'}"
            body = self.assert_error(resp, 401, "INVALID_CREDENTIALS")
            self.assertEqual(body.get("failedCount"), 1, f"{label}: every isolated wrong attempt counts from 1")
            self.assertEqual(body.get("remainingAttempts"), 4, f"{label}: remainingAttempts must be 4")
            self.assertFalse(resp.set_cookie, f"{label}: failed login must not issue any cookie")
            # Successful login clears the record so every variant is measured from a clean baseline.
            ok = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
            self.assertStatus(ok, 200, f"clear after {label}")

    def test_no_user_management_endpoints_exist(self):
        server = self.start_api_server()
        api = self.admin(server)
        probes = [
            ("GET", "/api/users"), ("POST", "/api/users"), ("GET", "/api/users/admin"),
            ("PATCH", "/api/users/admin"), ("DELETE", "/api/users/admin"),
            ("POST", "/api/auth/register"), ("POST", "/api/auth/change-password"),
            ("POST", "/api/auth/password"), ("POST", "/api/auth/forgot-password"),
            ("POST", "/api/auth/reset-password"), ("POST", "/api/auth/mfa"),
            ("POST", "/api/auth/sso"), ("POST", "/api/auth/refresh"),
            ("GET", "/api/roles"), ("GET", "/api/user"), ("POST", "/api/invite"),
        ]
        for method, path in probes:
            resp = api.request(method, path, csrf=True, json_body={} if method in ("POST", "PATCH", "DELETE") else None)
            self.assertIn(resp.status, (404, 405),
                          f"{method} {path} must not exist (R-149), got {resp.status}: {resp.text()[:200]}")
            code = resp.error_code()
            self.assertIn(code, ("NOT_FOUND", "METHOD_NOT_ALLOWED"),
                          f"{method} {path} must use a JSON error envelope, got {code!r} body={resp.text()[:200]}")
        cfg = api.get("/api/config").json()
        forbidden = ("user", "password", "rbac", "role", "sso", "oidc", "mfa", "captcha", "register", "signup")
        for surface in ("values", "readOnly", "applyMode"):
            for key in cfg[surface]:
                self.assertFalse(any(word in key.lower() for word in forbidden),
                                 f"config surface {surface} must not expose user-management field {key!r}")
        self.assertEqual(set(cfg["values"].keys()), set(qa.WRITABLE_CONFIG_FIELDS))
        server_json = json.loads(server.path("server.json").read_text(encoding="utf-8"))
        self.assertEqual(set(server_json.keys()), set(qa.WRITABLE_CONFIG_FIELDS),
                         "server.json must only persist the 15 writable fields (no ban/user switches)")


@runner.tag("auth", "p0")
class TCB02LoginApiTest(qa.QaCase):
    """TC-B02：登录接口成功/失败/畸形请求与 405（R-15）。"""

    TC_ID = "TC-B02"
    REQUIREMENTS = ("R-15",)

    def test_success_shape_ttl_and_distinct_csrf_tokens(self):
        server = self.start_api_server()
        before = qa.utcnow()
        r1 = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(r1, 200)
        after = qa.utcnow()
        body = r1.json()
        self.assertEqual(body["user"].get("username"), "admin")
        self.assertIn("role", body["user"])
        csrf1 = body.get("csrfToken", "")
        self.assertRegex(csrf1, HEX64, "csrfToken must be 64 lowercase hex")
        expires = self.assert_rfc3339(body.get("expiresAt"), "expiresAt")
        self.assertGreaterEqual((expires - before).total_seconds(), qa.DEFAULT_CONFIG["sessionTtlSeconds"] - 3.0)
        self.assertLessEqual((expires - after).total_seconds(), qa.DEFAULT_CONFIG["sessionTtlSeconds"] + 3.0)
        self.assertTrue(r1.set_cookie, "successful login must set the session cookie")

        r2 = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(r2, 200)
        body2 = r2.json()
        self.assertNotEqual(body2["csrfToken"], csrf1, "each login must issue a fresh csrfToken")
        _raw, sid1, _ = _parse_cookie(r1)
        _raw2, sid2, _ = _parse_cookie(r2)
        self.assertNotEqual(sid1, sid2, "each login must issue a distinct session id")

    def test_invalid_credentials_shape_is_uniform_and_issues_no_cookie(self):
        server = self.start_api_server()
        wrong_pw = qa.login_raw(server, "admin", "definitely-wrong-pw")
        body_pw = self.assert_error(wrong_pw, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_pw.get("failedCount"), 1)
        self.assertEqual(body_pw.get("remainingAttempts"), 4)
        self.assertFalse(wrong_pw.set_cookie, "401 must not issue a Set-Cookie")
        self.assertNotIn("user", body_pw)
        self.assertNotIn("csrfToken", body_pw)

        self.assertStatus(qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD), 200, "success clears")
        wrong_user = qa.login_raw(server, "not-the-admin", qa.ADMIN_PASSWORD)
        body_un = self.assert_error(wrong_user, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_un.get("failedCount"), 1)
        self.assertEqual(body_un.get("remainingAttempts"), 4)
        self.assertEqual(set(body_un.keys()), set(body_pw.keys()), "wrong-user and wrong-password bodies must be isomorphic")
        self.assertEqual(body_un["error"].get("message"), body_pw["error"].get("message"),
                         "message must not reveal whether username or password was wrong")
        self.assertFalse(wrong_user.set_cookie)

    def test_malformed_login_requests_are_400_and_never_counted(self):
        server = self.start_api_server()
        api = self.admin(server)
        cases: list[tuple[str, dict]] = [
            ("invalid json", {"body": b"{"}),
            ("empty body", {"body": b""}),
            ("json array", {"body": b"[]"}),
            ("json string", {"body": b'"admin"'}),
            ("missing password", {"json_body": {"username": "admin"}}),
            ("missing username", {"json_body": {"password": qa.ADMIN_PASSWORD}}),
            ("empty object", {"json_body": {}}),
            ("username wrong type", {"json_body": {"username": 1, "password": "x"}}),
            ("password wrong type", {"json_body": {"username": "admin", "password": ["x"]}}),
            ("username null", {"json_body": {"username": None, "password": "x"}}),
            ("password bool", {"json_body": {"username": "admin", "password": True}}),
        ]
        for label, kw in cases:
            resp = qa.login_raw(server, body=kw.get("body"), json_body=kw.get("json_body", "__default__"))
            if kw.get("json_body", "__default__") is None and "body" not in kw:
                raise AssertionError(f"test bug: {label}")
            self.assert_error(resp, 400, "BAD_REQUEST")
            self.assertFalse(resp.set_cookie, f"{label}: 400 must not issue a session cookie")
            records = self.bans_api(api)["records"]
            self.assertEqual(records, [], f"{label}: malformed login must not create a ban record, got {records!r}")
        # A subsequent valid wrong credential still starts from failedCount=1 (nothing was counted before).
        after = qa.login_raw(server, "admin", "wrong-pw-after-malformed")
        body = self.assert_error(after, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)

    def test_get_login_is_405_with_allow_post(self):
        server = self.start_api_server()
        anon = server.new_api(login=False)
        resp = anon.get("/api/auth/login")
        self.assert_error(resp, 405, "METHOD_NOT_ALLOWED")
        allow = (resp.header("allow") or "").upper()
        self.assertIn("POST", [p.strip() for p in allow.split(",") if p.strip()],
                      f"405 must carry Allow: POST, got {resp.header('allow')!r}")


@runner.tag("auth", "cookie", "p1")
class TCB03SessionCookieTest(qa.QaCase):
    """TC-B03：Cookie 属性、会话/CSRF 随机性、双会话并存与会话 ID 不泄露（R-16）。"""

    TC_ID = "TC-B03"
    REQUIREMENTS = ("R-16",)

    def test_set_cookie_attributes_and_token_shape(self):
        server = self.start_api_server()
        resp = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(resp, 200)
        raw, sid, attrs = _parse_cookie(resp)
        self.assertRegex(sid, HEX64, f"httpx_admin_session value must be 64 hex: {raw!r}")
        self.assertIn("httponly", attrs, f"cookie must be HttpOnly: {raw!r}")
        self.assertIn("secure", attrs, f"cookie must be Secure: {raw!r}")
        self.assertEqual(attrs.get("samesite", "").lower(), "strict", f"cookie must be SameSite=Strict: {raw!r}")
        self.assertEqual(attrs.get("path"), "/", f"cookie Path must be /: {raw!r}")
        self.assertEqual(attrs.get("max-age"), str(qa.DEFAULT_CONFIG["sessionTtlSeconds"]),
                         f"cookie Max-Age must equal sessionTtlSeconds: {raw!r}")
        self.assertRegex(resp.json()["csrfToken"], HEX64)

    def test_two_logins_get_distinct_sessions_and_both_work(self):
        server = self.start_api_server()
        r1 = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        r2 = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(r1, 200)
        self.assertStatus(r2, 200)
        _raw1, sid1, _a1 = _parse_cookie(r1)
        _raw2, sid2, _a2 = _parse_cookie(r2)
        csrf1, csrf2 = r1.json()["csrfToken"], r2.json()["csrfToken"]
        self.assertNotEqual(sid1, sid2)
        self.assertNotEqual(csrf1, csrf2)
        a1, a2 = _api_with(server, sid1, csrf1), _api_with(server, sid2, csrf2)
        self.assertStatus(a1.get("/api/instances"), 200, "session 1 usable")
        self.assertStatus(a2.get("/api/instances"), 200, "session 2 usable")
        s1 = a1.get("/api/auth/session")
        self.assertStatus(s1, 200)
        self.assertEqual(s1.json()["csrfToken"], csrf1, "/api/auth/session must return the same csrfToken as login")
        self.assertEqual(s1.json().get("expiresAt"), r1.json()["expiresAt"])

    def test_session_id_and_csrf_not_exposed_in_logs_audit_metrics_or_data_files(self):
        server = self.start_api_server()
        login = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(login, 200)
        _raw, sid, _attrs = _parse_cookie(login)
        csrf = login.json()["csrfToken"]
        api = _api_with(server, sid, csrf)
        self.assertStatus(api.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        qa.create_instance(api, "sid-scan", self.ports.lease(), self.ports.lease(), 9)
        api.get("/api/metrics/snapshot")
        api.get("/api/health")

        # Response bodies/headers of all non-auth endpoints must not carry the session id.
        for path in ("/api/instances", "/api/config", "/api/metrics/snapshot", "/api/logs", "/api/audit", "/api/bans"):
            resp = api.get(path)
            self.assertStatus(resp, 200, f"GET {path}")
            self.assertNotIn(sid, resp.text(), f"session id leaked in body of {path}")
            for name, value in resp.headers:
                if name.lower() == "set-cookie":
                    continue
                self.assertNotIn(sid, value, f"session id leaked in header {name} of {path}")
        session_resp = api.get("/api/auth/session")
        self.assertNotIn(sid, session_resp.text(), "session id must not be in /api/auth/session body")

        logs_text = json.dumps(self.logs_all(api), ensure_ascii=False)
        audit_text = json.dumps(self.audit_since(api), ensure_ascii=False)
        self.assertNotIn(sid, logs_text, "session id leaked in logs API")
        self.assertNotIn(csrf, logs_text, "csrf token leaked in logs API")
        self.assertNotIn(sid, audit_text, "session id leaked in audit API")
        self.assertNotIn(csrf, audit_text, "csrf token leaked in audit API")
        snapshot_text = api.get("/api/metrics/snapshot").text()
        self.assertNotIn(sid, snapshot_text)
        self.assertNotIn(csrf, snapshot_text)

        # Persistent data files must never contain the live session id / csrf token.
        hits_sid: list[str] = []
        hits_csrf: list[str] = []
        for path in sorted(p for p in server.data_dir.rglob("*") if p.is_file()):
            raw_bytes = path.read_bytes()
            if sid.encode() in raw_bytes:
                hits_sid.append(path.relative_to(server.data_dir).as_posix())
            if csrf.encode() in raw_bytes:
                hits_csrf.append(path.relative_to(server.data_dir).as_posix())
        self.assertEqual(hits_sid, [], f"session id must never be persisted to dataDir: {hits_sid}")
        self.assertEqual(hits_csrf, [], f"csrf token must never be persisted to dataDir: {hits_csrf}")


@runner.tag("auth", "p0")
class TCB04SessionValidationTest(qa.QaCase):
    """TC-B04：受保护端点 401、会话查询、伪造 Cookie、TTL 过期与重启失效（R-17）。"""

    TC_ID = "TC-B04"
    REQUIREMENTS = ("R-17",)

    def test_protected_endpoints_require_authentication(self):
        server = self.start_api_server()
        anon = server.new_api(login=False)
        protected = [
            "/api/instances", "/api/config", "/api/metrics/snapshot", "/api/logs", "/api/audit",
            "/api/bans", "/api/instances/0b0e7a52-6f6e-4b0a-9d5e-2f0c1a2b3c4d",
            "/api/metrics/history?metric=http.requests&range=1m",
        ]
        for path in protected:
            resp = anon.get(path)
            body = self.assert_error(resp, 401, "UNAUTHENTICATED")
            for business_key in ("items", "values", "effective", "records", "totals", "enabled", "lastLoadedAt"):
                self.assertNotIn(business_key, body, f"401 for {path} must not include business data {business_key!r}")
        self.assert_error(anon.get("/api/auth/session"), 401, "UNAUTHENTICATED")
        self.assert_error(anon.post("/api/instances", csrf=False, json_body={}), 401, "UNAUTHENTICATED")

    def test_session_endpoint_matches_login_and_forged_cookies_rejected(self):
        server = self.start_api_server()
        login = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(login, 200)
        _raw, sid, _attrs = _parse_cookie(login)
        csrf = login.json()["csrfToken"]
        api = _api_with(server, sid, csrf)
        sess = api.get("/api/auth/session")
        self.assertStatus(sess, 200, "GET /api/auth/session with valid cookie")
        data = sess.json()
        self.assertIs(data.get("authenticated"), True)
        self.assertEqual(data["user"].get("username"), "admin")
        self.assertEqual(data["csrfToken"], csrf)
        self.assertEqual(data["expiresAt"], login.json()["expiresAt"])

        forged_values = ["0" * 64, sid[:-1] + ("0" if sid[-1] != "0" else "1"), "abc123", "", "x" * 64]
        for value in forged_values:
            forged = http_raw.AdminApi(server.admin_port, host=server.admin_host)
            forged.cookie = f"httpx_admin_session={value}"
            label = value[:8] + "…" if value else "<empty>"
            self.assert_error(forged.get("/api/instances"), 401, "UNAUTHENTICATED")
            self.assert_error(forged.get("/api/auth/session"), 401, "UNAUTHENTICATED")
            forged.csrf = csrf
            self.assert_error(forged.patch("/api/config", json_body={"logLevel": "debug"}), 401, "UNAUTHENTICATED")
            # Re-issue a fresh check that error messages never echo the cookie value.
            r = forged.get("/api/auth/session")
            self.assertNotIn(value or "___", r.text(), f"forged cookie {label} echoed in response")

    def test_session_ttl_10_seconds_expires_and_relogin_recovers(self):
        server = self.start_api_server()
        admin = self.admin(server)
        patched = admin.patch("/api/config", json_body={"sessionTtlSeconds": 10})
        self.assertStatus(patched, 200, "PATCH sessionTtlSeconds=10")
        self.assertEqual(patched.json()["values"]["sessionTtlSeconds"], 10)

        before = qa.utcnow()
        login = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(login, 200)
        after = qa.utcnow()
        expires = self.assert_rfc3339(login.json()["expiresAt"], "expiresAt")
        self.assertGreaterEqual((expires - before).total_seconds(), 10.0 - 2.0, "new session TTL must be ~10s")
        self.assertLessEqual((expires - after).total_seconds(), 10.0 + 2.0, "new session TTL must be ~10s")
        _raw, sid, attrs = _parse_cookie(login)
        self.assertEqual(attrs.get("max-age"), "10", "Max-Age must reflect the hot sessionTtlSeconds")
        short = _api_with(server, sid, login.json()["csrfToken"])
        self.assertStatus(short.get("/api/instances"), 200, "fresh 10s session works before expiry")

        # Existing session created before the patch keeps its original TTL and stays valid.
        self.assertStatus(admin.get("/api/instances"), 200, "pre-existing session unaffected by new TTL")

        wait = max(0.0, (expires - qa.utcnow()).total_seconds()) + 1.0
        time.sleep(wait)
        expired = short.get("/api/instances")
        self.assert_error(expired, 401, "UNAUTHENTICATED")
        self.assert_error(short.get("/api/auth/session"), 401, "UNAUTHENTICATED")
        self.assert_error(short.patch("/api/config", json_body={"logLevel": "debug"}), 401, "UNAUTHENTICATED")
        # Re-login recovers while the old cookie stays dead.
        relogin = qa.login_raw(server, qa.ADMIN_USER, qa.ADMIN_PASSWORD)
        self.assertStatus(relogin, 200, "re-login after expiry")
        _raw2, sid2, _ = _parse_cookie(relogin)
        fresh = _api_with(server, sid2, relogin.json()["csrfToken"])
        self.assertStatus(fresh.get("/api/instances"), 200, "new session works after expiry")
        self.assert_error(short.get("/api/instances"), 401, "UNAUTHENTICATED")

    def test_restart_invalidates_old_sessions_and_relogin_works(self):
        server = self.start_api_server()
        api = self.admin(server)
        old_cookie = api.cookie
        self.assertStatus(api.get("/api/instances"), 200)
        server.stop_self(timeout=10.0)
        self.assertFalse(server.is_running(), "server must stop for restart scenario")
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port)
        old = http_raw.AdminApi(restarted.admin_port, host=restarted.admin_host)
        old.cookie = old_cookie
        self.assert_error(old.get("/api/auth/session"), 401, "UNAUTHENTICATED")
        self.assert_error(old.get("/api/instances"), 401, "UNAUTHENTICATED")
        fresh = self.admin(restarted)
        self.assertStatus(fresh.get("/api/instances"), 200, "re-login after restart works")


@runner.tag("auth", "logout", "p1")
class TCB05LogoutTest(qa.QaCase):
    """TC-B05：登出 204/清 Cookie/旧 Cookie 失效/双会话隔离/CSRF/审计（R-18）。"""

    TC_ID = "TC-B05"
    REQUIREMENTS = ("R-18",)

    def test_logout_clears_cookie_invalidates_session_and_audits(self):
        server = self.start_api_server()
        admin = self.admin(server)
        api = self.admin(server)
        old_cookie, csrf = api.cookie, api.csrf
        self.assertStatus(api.get("/api/instances"), 200)
        resp = api.request("POST", "/api/auth/logout", csrf=True)
        self.assertStatus(resp, 204, "logout")
        self.assertEqual(resp.body, b"", "204 logout must have an empty body")
        clearing = [c for c in resp.set_cookie if c.startswith("httpx_admin_session=")]
        self.assertTrue(clearing, f"logout must send a clearing Set-Cookie, got {resp.set_cookie!r}")
        raw = clearing[0]
        self.assertRegex(raw, r"(?i)max-age\s*=\s*0\b", f"clearing cookie must set Max-Age=0: {raw!r}")
        self.assertRegex(raw, r"httpx_admin_session=;", f"clearing cookie must have empty value: {raw!r}")

        stale = http_raw.AdminApi(server.admin_port, host=server.admin_host)
        stale.cookie = old_cookie
        stale.csrf = csrf
        self.assert_error(stale.get("/api/auth/session"), 401, "UNAUTHENTICATED")
        self.assert_error(stale.get("/api/instances"), 401, "UNAUTHENTICATED")
        self.assert_error(stale.patch("/api/config", json_body={"logLevel": "debug"}), 401, "UNAUTHENTICATED")

        events = admin.audit(action="auth.logout")
        self.assertEqual(len(events), 1, f"exactly one auth.logout event expected, got {events!r}")
        ev = events[0]
        self.assert_audit_item_shape(ev)
        self.assertEqual(ev["actor"], "admin")
        self.assertEqual(ev["target"], "auth")
        self.assertEqual(ev["result"], "success")
        self.assertEqual(ev["sourceIp"], "127.0.0.1")
        self.assertIsInstance(ev["detail"], dict)
        self.assertNotIn(qa.ADMIN_PASSWORD, json.dumps(ev, ensure_ascii=False))

    def test_logout_only_ends_current_session(self):
        server = self.start_api_server()
        a = self.admin(server)
        b = self.admin(server)
        self.assertNotEqual(a.cookie, b.cookie)
        self.assertStatus(a.request("POST", "/api/auth/logout", csrf=True), 204)
        self.assert_error(a.get("/api/instances"), 401, "UNAUTHENTICATED")
        self.assertStatus(b.get("/api/instances"), 200, "session B must survive logout of session A")
        self.assertStatus(b.get("/api/auth/session"), 200)
        events = b.audit(action="auth.logout")
        self.assertEqual(len(events), 1, "only A's logout is audited")

    def test_logout_without_or_with_wrong_csrf_is_403_and_keeps_session(self):
        server = self.start_api_server()
        api = self.admin(server)
        missing = api.request("POST", "/api/auth/logout", csrf=False)
        self.assert_error(missing, 403, "CSRF_INVALID")
        wrong = api.request("POST", "/api/auth/logout", csrf=False, headers=[("X-CSRF-Token", "0" * 64)])
        self.assert_error(wrong, 403, "CSRF_INVALID")
        wrong2 = api.request("POST", "/api/auth/logout", csrf=False, headers=[("X-CSRF-Token", "not-a-token")])
        self.assert_error(wrong2, 403, "CSRF_INVALID")
        self.assertStatus(api.get("/api/instances"), 200, "session must remain valid after failed CSRF logout")
        self.assertEqual(api.audit(action="auth.logout"), [], "no auth.logout audit for rejected requests")
        self.assertStatus(api.request("POST", "/api/auth/logout", csrf=True), 204)

    def test_unauthenticated_logout_is_401_before_csrf(self):
        server = self.start_api_server()
        anon = server.new_api(login=False)
        self.assert_error(anon.request("POST", "/api/auth/logout", csrf=False), 401, "UNAUTHENTICATED")
        self.assert_error(
            anon.request("POST", "/api/auth/logout", csrf=False, headers=[("X-CSRF-Token", "0" * 64)]),
            401, "UNAUTHENTICATED",
        )
        fake = http_raw.AdminApi(server.admin_port, host=server.admin_host)
        fake.cookie = "httpx_admin_session=" + "0" * 64
        fake.csrf = "0" * 64
        self.assert_error(fake.request("POST", "/api/auth/logout", csrf=True), 401, "UNAUTHENTICATED")


@runner.tag("auth", "csrf", "p1")
class TCB06CsrfTest(qa.QaCase):
    """TC-B06：写端点 CSRF 防护矩阵、认证优先、无副作用与会话隔离（R-19）。"""

    TC_ID = "TC-B06"
    REQUIREMENTS = ("R-19",)

    def _setup(self):
        server = self.start_api_server()
        api = self.admin(server)
        inst = qa.create_instance(api, "csrf-inst", self.ports.lease(), self.ports.lease(), 9).json()
        return server, api, inst

    def test_every_write_endpoint_requires_valid_csrf_and_has_no_side_effect(self):
        server, api, inst = self._setup()
        iid = inst["id"]
        baseline = self.max_audit_id(api)
        name = inst["name"]
        writes = [
            ("POST", "/api/instances", {"name": "csrf-should-not-exist", "proxyPort": self.ports.lease(),
                                        "tunnelPort": self.ports.lease(), "targetHost": "127.0.0.1", "targetPort": 9}),
            ("PATCH", f"/api/instances/{iid}", {"name": "csrf-renamed", "compressionLevel": 15}),
            ("POST", f"/api/instances/{iid}/start", None),
            ("POST", f"/api/instances/{iid}/stop", None),
            ("POST", f"/api/instances/{iid}/token/rotate", None),
            ("DELETE", f"/api/instances/{iid}", None),
            ("PATCH", "/api/config", {"logLevel": "debug"}),
        ]
        for method, path, payload in writes:
            for label, headers in (("missing", None), ("wrong", [("X-CSRF-Token", "f" * 64)]),
                                   ("garbage", [("X-CSRF-Token", "not-hex")])):
                resp = api.request(method, path, json_body=payload, csrf=False, headers=headers or [])
                body = self.assert_error(resp, 403, "CSRF_INVALID")
                self.assertEqual(set(body.keys()), {"error"}, f"{method} {path} ({label}): CSRF error must be a plain envelope")

        # No state changed and no success audit was written for the rejected writes.
        detail = self.get_instance(api, iid)
        self.assertEqual(detail["name"], name)
        self.assertEqual(detail["compressionLevel"], 12)
        self.assertEqual(detail["tunnelToken"], inst["tunnelToken"])
        self.assertEqual(detail["status"]["state"], "stopped")
        self.assertEqual(len(api.instances()), 1, "POST /api/instances without CSRF must not create an instance")
        cfg = api.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "info", "PATCH /api/config without CSRF must not change values")
        new_events = self.audit_since(api, baseline)
        self.assertEqual(new_events, [], f"CSRF rejections must not write audit events, got {new_events!r}")

        # With the correct header the same operations succeed.
        self.assertStatus(api.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        self.assertStatus(api.post(f"/api/instances/{iid}/start"), 200)
        self.assertStatus(api.post(f"/api/instances/{iid}/token/rotate"), 200)
        self.assertStatus(api.post(f"/api/instances/{iid}/stop"), 200)
        self.assertStatus(api.delete(f"/api/instances/{iid}"), 204)

    def test_csrf_from_another_session_forged_or_missing_headers_rejected(self):
        server, api_a, inst = self._setup()
        api_b = self.admin(server)
        self.assertNotEqual(api_a.csrf, api_b.csrf)
        path = "/api/config"
        cross = api_a.request("PATCH", path, json_body={"logLevel": "debug"}, csrf=False,
                              headers=[("X-CSRF-Token", api_b.csrf)])
        self.assert_error(cross, 403, "CSRF_INVALID")
        forged = api_a.request("PATCH", path, json_body={"logLevel": "debug"}, csrf=False,
                               headers=[("X-CSRF-Token", "a" * 64)])
        self.assert_error(forged, 403, "CSRF_INVALID")
        missing = api_a.request("PATCH", path, json_body={"logLevel": "debug"}, csrf=False)
        self.assert_error(missing, 403, "CSRF_INVALID")
        self.assertEqual(api_a.get("/api/config").json()["values"]["logLevel"], "info")
        good = api_a.request("PATCH", path, json_body={"logLevel": "debug"}, csrf=True)
        self.assertStatus(good, 200, "own valid csrf succeeds after failures")
        self.assertEqual(api_a.get("/api/config").json()["values"]["logLevel"], "debug")
        # B's session still works with B's token
        self.assertStatus(api_b.patch("/api/config", json_body={"logLevel": "info"}), 200)

    def test_authentication_precedes_csrf(self):
        server, api, inst = self._setup()
        iid = inst["id"]
        anon = server.new_api(login=False)
        endpoints = [
            ("POST", "/api/instances", {"name": "x"}),
            ("PATCH", f"/api/instances/{iid}", {"name": "x"}),
            ("POST", f"/api/instances/{iid}/start", None),
            ("DELETE", f"/api/instances/{iid}", None),
            ("PATCH", "/api/config", {"logLevel": "debug"}),
        ]
        valid_csrf = api.csrf
        for method, path, payload in endpoints:
            for token in (None, valid_csrf, "0" * 64):
                headers = [("X-CSRF-Token", token)] if token else []
                resp = anon.request(method, path, json_body=payload, csrf=False, headers=headers)
                self.assert_error(resp, 401, "UNAUTHENTICATED")
        bad = http_raw.AdminApi(server.admin_port, host=server.admin_host)
        bad.cookie = "httpx_admin_session=" + "1" * 64
        bad.csrf = valid_csrf
        self.assert_error(bad.patch("/api/config", json_body={"logLevel": "debug"}), 401, "UNAUTHENTICATED")
        # No side effects from any of the 401 attempts.
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "stopped")
        self.assertEqual(api.get("/api/config").json()["values"]["logLevel"], "info")

    def test_get_head_options_never_require_csrf(self):
        server, api, inst = self._setup()
        self.assertStatus(api.get("/api/instances"), 200, "GET without CSRF header")
        self.assertStatus(api.get("/api/config"), 200)
        head = api.request("HEAD", "/api/instances", csrf=False)
        self.assertNotEqual(head.status, 403, f"HEAD must never be rejected with CSRF_INVALID: {head!r}")
        self.assertIn(head.status, (200, 405), f"HEAD /api/instances unexpected status {head.status}")
        options = api.request("OPTIONS", "/api/instances", csrf=False,
                              headers=[("Origin", "https://evil.example"), ("Access-Control-Request-Method", "POST")])
        self.assertNotEqual(options.status, 403, f"OPTIONS must never be rejected with CSRF_INVALID: {options!r}")
        self.assertIn(options.status, (200, 204, 405), f"OPTIONS /api/instances unexpected status {options.status}")
        qa.assert_no_cors_headers(self, options, "OPTIONS preflight")
        # A read via a different session without any CSRF token is still allowed.
        other = self.admin(server)
        self.assertStatus(other.request("GET", "/api/bans", csrf=False), 200)