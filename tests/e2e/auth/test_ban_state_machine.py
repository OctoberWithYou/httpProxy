"""TC-B07…TC-B11：按来源 IP 递增封禁状态机（真实二进制 + 真实 60s 等待的 ban_long 用例）。

断言来源：docs/api-contract.md §4.1/§4.6、docs/config.md §5、docs/requirements.md
R-20…R-26 的 AC 序列与 test-plan §8.1（P1–P4 阶段）。

封禁对象固定为 ``127.0.0.1``（经 TCP 来源 IP），管理会话固定从 ``::1`` 发起，这样封禁
127.0.0.1 会话失效后仍可查询 /api/bans 与 /api/audit（server 以通配地址双栈监听）。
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

VICTIM = "127.0.0.1"
ADMIN_HOST = "::1"
BAN_KEYS = {"ip", "failedCount", "permanent", "lockedUntil", "retryAfterSeconds"}


def wrong(server: harness.ServerHandle, n: int = 1, *, password: str = "wrong-password-qa") -> list[http_raw.HttpResponse]:
    return [qa.login_raw(server, "admin", password, host=VICTIM) for _ in range(n)]


def expire_victim_externally(case: qa.QaCase, server: harness.ServerHandle, admin: http_raw.AdminApi,
                             expected_count: int, expected_stage: str, ip: str = VICTIM) -> str:
    """External atomic edit: set ``bannedUntil`` in the past, keep failedCount; wait hot reload."""
    record = case.ban_record(server, ip)
    case.assertIsNotNone(record, f"precondition: bans.json must contain a record for {ip}")
    assert record is not None
    case.assertEqual(record["failedCount"], expected_count)
    past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
    updated = {
        "ip": ip, "failedCount": record["failedCount"], "permanent": False,
        "bannedUntil": past, "updatedAt": qa.rfc3339(),
    }
    previous_loaded = case.bans_api(admin)["lastLoadedAt"]
    case.external_bans(server, [updated])

    def predicate(data: dict) -> bool:
        for rec in data["records"]:
            if rec["ip"] == ip:
                return rec.get("active") is False and rec.get("stage") == expected_stage
        return False

    data = case.wait_bans_api(admin, predicate, timeout=4.5,
                              what=f"{ip} active=false stage={expected_stage} after external expiry")
    rec = next(r for r in data["records"] if r["ip"] == ip)
    case.assertEqual(rec["bannedUntil"], past, "expired record keeps the original bannedUntil value")
    case.assertEqual(rec["failedCount"], expected_count)
    case.assertGreaterEqual(rec["updatedAt"], previous_loaded)
    return past


def assert_ban_payload(case: qa.QaCase, resp: http_raw.HttpResponse, *, failed_count: int, permanent: bool,
                       locked_until: str | None = None) -> dict:
    """Assert a 429 IP_BANNED response body/headers and return its ``ban`` object."""
    body = case.assert_error(resp, 429, "IP_BANNED")
    case.assertIn("ban", body, f"429 must carry the ban object: {body!r}")
    ban = body["ban"]
    for key in BAN_KEYS:
        case.assertIn(key, ban, f"ban object missing {key!r}: {ban!r}")
    case.assertEqual(ban.get("ip"), VICTIM)
    case.assertEqual(ban.get("failedCount"), failed_count)
    case.assertIs(ban.get("permanent"), permanent)
    case.assertFalse(resp.set_cookie, "429 must never issue a session cookie")
    for forbidden in ("user", "csrfToken"):
        case.assertNotIn(forbidden, body, f"429 body must not contain {forbidden!r}")
    if permanent:
        case.assertIsNone(ban.get("lockedUntil"), "permanent ban lockedUntil must be null")
        case.assertIsNone(ban.get("retryAfterSeconds"), "permanent ban retryAfterSeconds must be null")
    else:
        case.assert_rfc3339(ban.get("lockedUntil"), "ban.lockedUntil")
        if locked_until is not None:
            case.assertEqual(ban["lockedUntil"], locked_until, "lockedUntil must not change while locked")
    return ban


@runner.tag("ban", "auth", "p0")
class TCB07FailedCountTest(qa.QaCase):
    """TC-B07：失败 1–4 次提示、IP 归属、XFF 被忽略与规范 IP 键（R-20、R-21）。"""

    TC_ID = "TC-B07"
    REQUIREMENTS = ("R-20", "R-21")

    def test_first_four_failures_sequence_hints_and_clear(self):
        server = self.start_api_server()
        api = self.admin(server)
        baseline = self.max_audit_id(api)
        expected_steps = [(1, 4), (2, 3), (3, 2), (4, 1)]
        for idx, (count, remaining) in enumerate(expected_steps, start=1):
            resp = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
            body = self.assert_error(resp, 401, "INVALID_CREDENTIALS")
            self.assertEqual(body.get("failedCount"), count, f"failure #{idx} failedCount")
            self.assertEqual(body.get("remainingAttempts"), remaining, f"failure #{idx} remainingAttempts")
            self.assertFalse(resp.set_cookie, f"failure #{idx}: 401 must not set a cookie")
            self.assertNotIn("user", body)
            self.assertNotIn("csrfToken", body)
            # bans.json is authoritative and updated before the 401 is returned.
            doc = self.read_bans_file(server)
            self.assertEqual(doc.get("version"), 1, "bans.json version must be 1")
            self.assert_rfc3339(doc.get("updatedAt"), "bans.json updatedAt")
            record = self.ban_record(server)
            self.assertIsNotNone(record, f"failure #{idx}: record for {VICTIM} must exist immediately")
            self.assertEqual(record["failedCount"], count)
            self.assertIs(record["permanent"], False)
            self.assertIsNone(record["bannedUntil"], "counting records (1–4) keep bannedUntil=null")
            self.assert_rfc3339(record["updatedAt"], "record.updatedAt")
            api_rec = self.api_ban_record(api)
            self.assertEqual(api_rec["failedCount"], count)
            self.assertIs(api_rec["active"], False)
            self.assertEqual(api_rec["stage"], "counting")

        fails = self.audit_since(api, baseline, action="auth.login.failure")
        self.assertEqual(len(fails), 4, f"four auth.login.failure events expected, got {fails!r}")
        self.assertEqual({it["detail"].get("failedCount") for it in fails}, {1, 2, 3, 4})
        for it in fails:
            self.assertIs(it["detail"].get("triggeredBan"), False, f"non-triggering failures must set triggeredBan=false: {it!r}")
            self.assertEqual(it["result"], "failure")
            self.assertEqual(it["target"], "auth")
            self.assertEqual(it["sourceIp"], VICTIM)

        # Correct credentials right after the 4th failure succeed and clear the record.
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "correct login after 4 failures")
        self.assertEqual(ok.json()["user"]["username"], "admin")
        self.assertRegex(ok.json()["csrfToken"], r"^[0-9a-f]{64}$")
        self.assertIn("expiresAt", ok.json())
        self.assertTrue(ok.set_cookie)
        self.assertIsNone(self.ban_record(server), "successful login must remove the IP record from bans.json")
        self.assertEqual(self.read_bans_file(server)["records"], [])
        self.assertEqual(self.bans_api(api)["records"], [])
        # Counter restarts from 1.
        again = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        body = self.assert_error(again, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)

    def test_username_and_password_failures_are_isomorphic_and_both_count(self):
        server = self.start_api_server()
        api = self.admin(server)
        wrong_user = qa.login_raw(server, "not-admin", qa.ADMIN_PASSWORD, host=VICTIM)
        body_user = self.assert_error(wrong_user, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_user["failedCount"], 1)
        self.assertEqual(body_user["remainingAttempts"], 4)
        self.assertEqual(self.ban_record(server)["failedCount"], 1)

        wrong_pw = qa.login_raw(server, "admin", "totally-wrong-pw", host=VICTIM)
        body_pw = self.assert_error(wrong_pw, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_pw["failedCount"], 2)
        self.assertEqual(body_pw["remainingAttempts"], 3)
        self.assertEqual(self.ban_record(server)["failedCount"], 2)
        self.assertEqual(set(body_user.keys()), set(body_pw.keys()), "both failure shapes must have identical keys")
        self.assertEqual(body_user["error"]["message"], body_pw["error"]["message"],
                         "error message must not distinguish wrong username from wrong password")
        self.assertFalse(wrong_user.set_cookie)
        self.assertFalse(wrong_pw.set_cookie)
        fails = self.audit_since(api, 0, action="auth.login.failure")
        self.assertEqual(len(fails), 2)
        self.assertEqual({it["actor"] for it in fails}, {"not-admin", "admin"})

    def test_ip_attribution_dual_stack_xff_ignored_and_canonical_keys(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        self.assertTrue(harness.tls_handshake_ok("::1", server.admin_port), "server must listen on ::1 for dual-source-IP test")

        # A = 127.0.0.1 with a forged forwarding header; B = ::1.
        resp_a = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM,
                              headers=[("X-Forwarded-For", "198.51.100.9"), ("X-Real-IP", "198.51.100.10")])
        body_a = self.assert_error(resp_a, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_a["failedCount"], 1)
        resp_b = qa.login_raw(server, "admin", "wrong-password-qa", host=ADMIN_HOST)
        body_b = self.assert_error(resp_b, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_b["failedCount"], 1)

        data = self.bans_api(admin)
        by_ip = {rec["ip"]: rec for rec in data["records"]}
        self.assertEqual(set(by_ip.keys()), {VICTIM, "::1"},
                         f"X-Forwarded-For must not change attribution; got {sorted(by_ip)}")
        self.assertEqual(by_ip[VICTIM]["failedCount"], 1, "IP A count must stay 1 after IP B failure")
        self.assertEqual(by_ip["::1"]["failedCount"], 1)
        self.assertNotIn("198.51.100.9", json.dumps(data), "forged forwarding IP must never become a ban key")

        raw_text = server.path("bans.json").read_text(encoding="utf-8")
        doc = json.loads(raw_text)
        self.assertEqual([r["ip"] for r in doc["records"]], ["127.0.0.1", "::1"],
                         "bans.json records must be canonical IPs sorted ascending")
        self.assertNotIn("198.51.100.9", raw_text)
        self.assertNotIn("::ffff:127.0.0.1", raw_text, "IPv4-mapped addresses must normalize to IPv4 keys")
        # A further failure from A keeps A's count independent of B.
        third = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        body = self.assert_error(third, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 2)
        by_ip = self.ban_table(admin)
        self.assertEqual(by_ip[VICTIM]["failedCount"], 2)
        self.assertEqual(by_ip["::1"]["failedCount"], 1)
        self.assertEqual(by_ip[VICTIM]["stage"], "counting")


@runner.tag("ban", "auth", "p0")
class TCB08Ban60sTest(qa.QaCase):
    """TC-B08（不含真实到期等待）：第 5 次→429/60s、锁定期不计数不延长、418(400) 不影响（R-22、R-23）。"""

    TC_ID = "TC-B08"
    REQUIREMENTS = ("R-22", "R-23")

    def _trigger_fifth(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        statuses = []
        last = None
        for _ in range(5):
            last = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
            statuses.append(last.status)
        return server, admin, baseline, statuses, last

    def test_fifth_failure_returns_429_with_60s_ban_payload_and_files(self):
        before = qa.utcnow()
        server, admin, baseline, statuses, fifth = self._trigger_fifth()
        after = qa.utcnow()
        self.assertEqual(statuses, [401, 401, 401, 401, 429], f"failure status sequence must be exact, got {statuses}")
        ban = assert_ban_payload(self, fifth, failed_count=5, permanent=False)
        locked = self.assert_rfc3339(ban["lockedUntil"], "ban.lockedUntil")
        self.assertGreaterEqual((locked - before).total_seconds(), 60.0 - 4.0, "lockedUntil must be ≈ trigger time + 60s")
        self.assertLessEqual((locked - after).total_seconds(), 60.0 + 4.0, "lockedUntil must be ≈ trigger time + 60s")
        self.assertIsInstance(ban["retryAfterSeconds"], int)
        self.assertGreaterEqual(ban["retryAfterSeconds"], 1)
        self.assertLessEqual(ban["retryAfterSeconds"], 60)
        retry_header = fifth.header("retry-after")
        self.assertIsNotNone(retry_header, "temporary ban must include Retry-After")
        self.assertRegex(retry_header, r"^\d+$")
        self.assertLessEqual(abs(int(retry_header) - ban["retryAfterSeconds"]), 1,
                             f"Retry-After={retry_header} vs retryAfterSeconds={ban['retryAfterSeconds']}")
        # Error message reflects the temporary-ban semantics.
        self.assertIn("封禁", fifth.json()["error"]["message"])

        record = self.ban_record(server)
        self.assertIsNotNone(record)
        self.assertEqual(record["failedCount"], 5)
        self.assertIs(record["permanent"], False)
        self.assertEqual(record["bannedUntil"], ban["lockedUntil"], "bans.json bannedUntil must equal lockedUntil")
        api_rec = self.api_ban_record(admin)
        self.assertIs(api_rec["active"], True)
        self.assertEqual(api_rec["stage"], "ban_1m")
        self.assertEqual(api_rec["bannedUntil"], ban["lockedUntil"])
        last_loaded = self.assert_rfc3339(self.bans_api(admin)["lastLoadedAt"], "lastLoadedAt")
        self.assertLessEqual(abs((last_loaded - after).total_seconds()), 5.0)

        fails = self.audit_since(admin, baseline, action="auth.login.failure")
        self.assertEqual(len(fails), 5, f"exactly 5 auth.login.failure events expected, got {len(fails)}")
        trigger = next(it for it in fails if it["detail"].get("triggeredBan") is True)
        self.assertEqual(trigger["detail"].get("failedCount"), 5)
        self.assertEqual(trigger["detail"].get("banStage"), "1m")
        self.assertEqual(trigger["detail"].get("lockedUntil"), ban["lockedUntil"])
        self.assertEqual(trigger["result"], "failure")
        self.assertEqual(self.audit_since(admin, baseline, action="auth.login.blocked"), [],
                         "the triggering failure must be recorded only as auth.login.failure, not blocked")

    def test_locked_attempts_all_429_do_not_count_extend_or_issue_cookie(self):
        server, admin, baseline, statuses, fifth = self._trigger_fifth()
        self.assertEqual(statuses[-1], 429)
        locked_until = fifth.json()["ban"]["lockedUntil"]
        file_before = server.path("bans.json").read_bytes()

        sequence = [("admin", qa.ADMIN_PASSWORD)] * 4 + [("wrong-user", "x")] * 2 + [("admin", "bad-password")] * 4
        retry_values: list[int] = []
        for idx, (username, password) in enumerate(sequence):
            resp = qa.login_raw(server, username, password, host=VICTIM)
            ban = assert_ban_payload(self, resp, failed_count=5, permanent=False, locked_until=locked_until)
            self.assertEqual(ban["ip"], VICTIM)
            self.assertIsInstance(ban["retryAfterSeconds"], int)
            self.assertGreaterEqual(ban["retryAfterSeconds"], 1, f"attempt {idx}: retryAfterSeconds out of range")
            self.assertLessEqual(ban["retryAfterSeconds"], 60, f"attempt {idx}: retryAfterSeconds out of range")
            header = resp.header("retry-after")
            self.assertIsNotNone(header, f"attempt {idx}: missing Retry-After")
            self.assertRegex(header, r"^\d+$")
            self.assertLessEqual(abs(int(header) - ban["retryAfterSeconds"]), 1)
            retry_values.append(ban["retryAfterSeconds"])

        self.assertEqual(retry_values, sorted(retry_values, reverse=True),
                         f"Retry-After/retryAfterSeconds must be monotonically non-increasing during lock: {retry_values}")
        # State did not change across the ten locked attempts.
        self.assertEqual(server.path("bans.json").read_bytes(), file_before,
                         "locked attempts must not rewrite bans.json (no counting, no extension)")
        api_rec = self.api_ban_record(admin)
        self.assertEqual(api_rec["failedCount"], 5)
        self.assertEqual(api_rec["bannedUntil"], locked_until)
        self.assertIs(api_rec["active"], True)

        fails = self.audit_since(admin, baseline, action="auth.login.failure")
        self.assertEqual(len(fails), 5, "locked attempts must not add auth.login.failure events")
        blocked = self.audit_since(admin, baseline, action="auth.login.blocked")
        self.assertEqual(len(blocked), 10, f"each locked 429 must emit one auth.login.blocked, got {len(blocked)}")
        for ev in blocked:
            self.assertEqual(ev["result"], "denied")
            self.assertEqual(ev["target"], "auth")
            self.assertEqual(ev["sourceIp"], VICTIM)
            self.assertEqual(ev["detail"].get("failedCount"), 5)
            self.assertIs(ev["detail"].get("permanent"), False)
            self.assertEqual(ev["detail"].get("lockedUntil"), locked_until)
            self.assertIsNotNone(ev["detail"].get("lockedUntil"), "temporary blocked detail lockedUntil must be non-null")
        serialized = json.dumps(self.audit_since(admin, baseline), ensure_ascii=False)
        self.assertNotIn(qa.ADMIN_PASSWORD, serialized, "audit must never contain the admin password")
        self.assertNotIn("bad-password", serialized, "audit must never contain submitted passwords")

    def test_invalid_json_during_lock_is_400_and_leaves_ban_untouched(self):
        server, admin, baseline, _statuses, fifth = self._trigger_fifth()
        locked_until = fifth.json()["ban"]["lockedUntil"]
        for label, body in (("syntax", b"{"), ("wrong type", b'{"username": 1, "password": "x"}'),
                            ("array", b"[]"), ("missing", b'{"username": "admin"}')):
            resp = qa.login_raw(server, host=VICTIM, body=body, json_body=None)
            self.assert_error(resp, 400, "BAD_REQUEST")
            self.assertFalse(resp.set_cookie)
            rec = self.api_ban_record(admin)
            self.assertEqual(rec["failedCount"], 5, f"{label}: 400 during lock must not change count")
            self.assertEqual(rec["bannedUntil"], locked_until, f"{label}: 400 during lock must not extend lock")
            self.assertEqual(self.ban_record(server)["bannedUntil"], locked_until)
        self.assertEqual(self.audit_since(admin, baseline, action="auth.login.blocked"), [],
                         "400 during lock must not add blocked audit events")
        self.assertEqual(len(self.audit_since(admin, baseline, action="auth.login.failure")), 5)
        still = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        assert_ban_payload(self, still, failed_count=5, permanent=False, locked_until=locked_until)


@runner.tag("ban", "auth", "p0", "ban_long")
class TCB08BanLongExpiryTest(qa.QaCase):
    """TC-B08（真实等待）：锁定期内正确口令 429；lockedUntil 之后无需任何操作即可登录 200（R-22）。"""

    TC_ID = "TC-B08"
    REQUIREMENTS = ("R-22",)

    def test_real_60s_lock_expires_and_allows_login(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for _ in range(4):
            self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401)
        fifth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        ban = assert_ban_payload(self, fifth, failed_count=5, permanent=False)
        locked = self.assert_rfc3339(ban["lockedUntil"], "ban.lockedUntil")

        # Still inside the lock (at least ~1s before expiry): correct credentials are refused.
        remaining = (locked - qa.utcnow()).total_seconds()
        if remaining > 1.5:
            time.sleep(remaining - 1.5)
        inside = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        inside_ban = assert_ban_payload(self, inside, failed_count=5, permanent=False, locked_until=ban["lockedUntil"])
        self.assertEqual(inside_ban["lockedUntil"], ban["lockedUntil"])

        # Wait until lockedUntil + 1s using the server-provided timestamp (no external mutation).
        deadline = locked + timedelta(seconds=1.0)
        while qa.utcnow() < deadline:
            time.sleep(min(0.5, max(0.05, (deadline - qa.utcnow()).total_seconds())))
        unlocked = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(unlocked, 200, "correct credentials must succeed at lockedUntil + 1s without any external action")
        self.assertTrue(unlocked.set_cookie, "successful login after expiry must set the session cookie")
        self.assertRegex(unlocked.json()["csrfToken"], r"^[0-9a-f]{64}$")
        self.assertIsNone(self.ban_record(server), "bans.json record must be removed after login clears it")
        self.assertEqual(self.bans_api(admin)["records"], [])
        success = self.audit_since(admin, 0, action="auth.login.success")
        self.assertTrue(any(ev["sourceIp"] == VICTIM for ev in success), "auth.login.success must record the real source IP")
        self.assertEqual(self.ban_table(admin).get("::1"), None)


@runner.tag("ban", "auth", "p0")
class TCB09Accumulation10mTest(qa.QaCase):
    """TC-B09：累计 6–9、第 10 次→600s、加速到期与清零/续累计分支（R-24）。"""

    TC_ID = "TC-B09"
    REQUIREMENTS = ("R-24",)

    def test_external_expiry_then_counts_6_to_9_and_10_triggers_600s(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        for _ in range(4):
            self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401)
        fifth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        assert_ban_payload(self, fifth, failed_count=5, permanent=False)

        expire_victim_externally(self, server, admin, expected_count=5, expected_stage="ban_1m")
        reload_events = self.audit_since(admin, baseline, action="bans.reload")
        self.assertTrue(any(ev["result"] == "success" and ev["actor"] == "system" for ev in reload_events),
                        "external valid edit must emit bans.reload success with actor=system")
        self.assertEqual(len(self.audit_since(admin, baseline, action="auth.login.failure")), 5,
                         "external expiry must not trigger auth.login.failure")

        for count, remaining in ((6, 4), (7, 3), (8, 2), (9, 1)):
            resp = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
            body = self.assert_error(resp, 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], count)
            self.assertEqual(body["remainingAttempts"], remaining)
            record = self.ban_record(server)
            self.assertEqual(record["failedCount"], count)
            self.assertIs(record["permanent"], False)
            self.assertIsNone(record["bannedUntil"], "after new failures in 6–9 the stale expiry timestamp is cleared")
            rec = self.api_ban_record(admin)
            self.assertIs(rec["active"], False)
            self.assertEqual(rec["stage"], "ban_1m")

        before_10 = qa.utcnow()
        tenth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        after_10 = qa.utcnow()
        ban = assert_ban_payload(self, tenth, failed_count=10, permanent=False)
        self.assertEqual(set(ban.keys()), BAN_KEYS, f"temporary ban payload keys mismatch: {sorted(ban.keys())}")
        locked = self.assert_rfc3339(ban["lockedUntil"], "ban.lockedUntil")
        self.assertGreaterEqual((locked - before_10).total_seconds(), 600.0 - 4.0, "10th failure must lock ≈ 600s")
        self.assertLessEqual((locked - after_10).total_seconds(), 600.0 + 4.0, "10th failure must lock ≈ 600s")
        self.assertIsInstance(ban["retryAfterSeconds"], int)
        self.assertGreaterEqual(ban["retryAfterSeconds"], 1)
        self.assertLessEqual(ban["retryAfterSeconds"], 600)
        header = tenth.header("retry-after")
        self.assertIsNotNone(header)
        self.assertLessEqual(abs(int(header) - ban["retryAfterSeconds"]), 1)
        record = self.ban_record(server)
        self.assertEqual(record["failedCount"], 10)
        self.assertEqual(record["bannedUntil"], ban["lockedUntil"])
        rec = self.api_ban_record(admin)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "ban_10m")

        # Locked: even the correct password gets 429 and changes nothing.
        locked_try = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        assert_ban_payload(self, locked_try, failed_count=10, permanent=False, locked_until=ban["lockedUntil"])
        self.assertEqual(self.api_ban_record(admin)["failedCount"], 10)
        self.assertEqual(self.api_ban_record(admin)["bannedUntil"], ban["lockedUntil"])

        # Trigger audit details cover the 10m stage.
        failures = self.audit_since(admin, baseline, action="auth.login.failure")
        trigger10 = next(it for it in failures if it["detail"].get("triggeredBan") is True and it["detail"].get("failedCount") == 10)
        self.assertEqual(trigger10["detail"].get("banStage"), "10m")
        self.assertEqual(trigger10["detail"].get("lockedUntil"), ban["lockedUntil"])

        # Second external expiry keeps stage ban_10m with active=false and the past timestamp retained.
        expire_victim_externally(self, server, admin, expected_count=10, expected_stage="ban_10m")

        # Branch A: correct login clears everything; next failure restarts at 1.
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "correct login after external 10m expiry")
        self.assertIsNone(self.ban_record(server))
        self.assertIsNone(self.api_ban_record(admin))
        restart = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        body = self.assert_error(restart, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)

    def test_branch_b_from_expired_10_continues_to_11(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for _ in range(5):
            qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        expire_victim_externally(self, server, admin, expected_count=5, expected_stage="ban_1m")
        for expected in (6, 7, 8, 9):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
        assert_ban_payload(self, qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), failed_count=10, permanent=False)
        self.assertEqual(self.api_ban_record(admin)["stage"], "ban_10m")
        expire_victim_externally(self, server, admin, expected_count=10, expected_stage="ban_10m")
        eleventh = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        body = self.assert_error(eleventh, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 11)
        self.assertEqual(body["remainingAttempts"], 4)
        record = self.ban_record(server)
        self.assertEqual(record["failedCount"], 11)
        self.assertIs(record["permanent"], False)
        self.assertIsNone(record["bannedUntil"])
        rec = self.api_ban_record(admin)
        self.assertIs(rec["active"], False)
        self.assertEqual(rec["stage"], "ban_10m")

    def test_success_at_6_and_9_clears_to_zero(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for _ in range(5):
            qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        self.assertEqual(self.api_ban_record(admin)["failedCount"], 5)
        expire_victim_externally(self, server, admin, expected_count=5, expected_stage="ban_1m")
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 6)
        self.assertEqual(body["remainingAttempts"], 4)
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 200, "success at count 6 clears")
        self.assertIsNone(self.api_ban_record(admin))
        self.assertIsNone(self.ban_record(server))
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)

        # Drive to 9 from count=1: 2,3,4 (401), 5 (429), external expiry, then 6,7,8,9 (401).
        for expected in (2, 3, 4):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
        assert_ban_payload(self, qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), failed_count=5, permanent=False)
        expire_victim_externally(self, server, admin, expected_count=5, expected_stage="ban_1m")
        for expected, remaining in ((6, 4), (7, 3), (8, 2), (9, 1)):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            self.assertEqual(body["remainingAttempts"], remaining)
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "success at count 9 clears")
        self.assertIsNone(self.api_ban_record(admin))
        self.assertIsNone(self.ban_record(server))
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)


@runner.tag("ban", "auth", "p0")
class TCB10PermanentBanTest(qa.QaCase):
    """TC-B10：11–14 累计、第 15 次→永久、重启保持与运维恢复（R-25）。"""

    TC_ID = "TC-B10"
    REQUIREMENTS = ("R-25",)

    def _drive_to_ten_expired(self, server, admin):
        for _ in range(5):
            qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        expire_victim_externally(self, server, admin, expected_count=5, expected_stage="ban_1m")
        for expected in (6, 7, 8, 9):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
        assert_ban_payload(self, qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), failed_count=10, permanent=False)
        expire_victim_externally(self, server, admin, expected_count=10, expected_stage="ban_10m")

    def test_11_to_15_permanent_payload_restart_and_recovery(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        self._drive_to_ten_expired(server, admin)

        for count, remaining in ((11, 4), (12, 3), (13, 2), (14, 1)):
            resp = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
            body = self.assert_error(resp, 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], count)
            self.assertEqual(body["remainingAttempts"], remaining)
            record = self.ban_record(server)
            self.assertEqual(record["failedCount"], count)
            self.assertIs(record["permanent"], False)
            self.assertIsNone(record["bannedUntil"])
            self.assertIs(self.api_ban_record(admin)["active"], False)

        baseline = self.max_audit_id(admin)
        fifteenth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        ban = assert_ban_payload(self, fifteenth, failed_count=15, permanent=True)
        self.assertEqual(set(ban.keys()), BAN_KEYS, f"permanent ban payload keys mismatch: {sorted(ban.keys())}")
        # Materialized file state immediately after the 429.
        record = self.ban_record(server)
        self.assertEqual(record["failedCount"], 15)
        self.assertIs(record["permanent"], True)
        self.assertIsNone(record["bannedUntil"])
        rec = self.api_ban_record(admin)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "permanent")
        self.assertIs(rec["permanent"], True)
        self.assertIsNone(rec["bannedUntil"])
        # Triggering failure audit for permanent stage.
        failures = self.audit_since(admin, baseline, action="auth.login.failure")
        self.assertEqual(len(failures), 1)
        det = failures[0]["detail"]
        self.assertIs(det.get("triggeredBan"), True)
        self.assertEqual(det.get("banStage"), "permanent")
        self.assertEqual(det.get("failedCount"), 15)
        self.assertIsNone(det.get("lockedUntil"), "permanent triggeredBan lockedUntil must be null")

        # Five mixed attempts after permanent are all 429, count stays 15, no cookies.
        mixed = [("admin", qa.ADMIN_PASSWORD), ("admin", "bad-password"), ("other-user", qa.ADMIN_PASSWORD),
                 ("admin", qa.ADMIN_PASSWORD), ("admin", "another-bad")]
        for username, password in mixed:
            resp = qa.login_raw(server, username, password, host=VICTIM)
            body = assert_ban_payload(self, resp, failed_count=15, permanent=True)
            self.assertEqual(set(body.keys()), BAN_KEYS)
            header = resp.header("retry-after")
            if header is not None:
                self.assertRegex(header, r"^\d+$", f"if Retry-After is present on permanent ban it must be integer seconds: {header!r}")
        self.assertEqual(self.api_ban_record(admin)["failedCount"], 15)
        blocked = self.audit_since(admin, baseline, action="auth.login.blocked")
        self.assertEqual(len(blocked), 5, f"five blocked events expected after permanent ban, got {len(blocked)}")
        for ev in blocked:
            self.assertEqual(ev["result"], "denied")
            self.assertIs(ev["detail"].get("permanent"), True)
            self.assertIsNone(ev["detail"].get("lockedUntil"))
            self.assertEqual(ev["detail"].get("failedCount"), 15)
        # The baseline includes the triggering 15th failure itself; locked attempts must add no NEW failure events.
        failures_after_lock = self.audit_since(admin, baseline, action="auth.login.failure")
        self.assertEqual(len(failures_after_lock), 1,
                         f"attempts during permanent lock must not add failure events; only the trigger is expected, got {failures_after_lock!r}")
        self.assertIs(failures_after_lock[0]["detail"].get("triggeredBan"), True)
        self.assertEqual(failures_after_lock[0]["detail"].get("failedCount"), 15)

        # Restart (graceful stop + start on the same dataDir/adminPort): permanent ban persists.
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        again = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        body = assert_ban_payload(self, again, failed_count=15, permanent=True)
        self.assertEqual(body["ip"], VICTIM)
        rec = self.api_ban_record(admin2)
        self.assertEqual(rec["failedCount"], 15)
        self.assertIs(rec["permanent"], True)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "permanent")
        self.assertEqual(self.ban_record(restarted)["failedCount"], 15)
        self.assertIs(self.ban_record(restarted)["permanent"], True)
        history = admin2.audit(action="auth.login.blocked", limit=500)
        self.assertGreaterEqual(len(history), 5, "blocked audit history must survive restart")

        # Operator recovery: external delete + hot reload -> login succeeds, count restarts at 1.
        self.external_bans(restarted, [])
        self.wait_bans_api(admin2, lambda d: d["records"] == [], timeout=4.5, what="records cleared after external delete")
        ok = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "correct login after operator removed the permanent record")
        self.assertIsNone(self.ban_record(restarted))
        body = self.assert_error(qa.login_raw(restarted, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)

        # Alternative operator edit: permanent:false failedCount:2 -> next failure becomes 3.
        self.external_bans(restarted, [{
            "ip": VICTIM, "failedCount": 2, "permanent": False, "bannedUntil": None, "updatedAt": qa.rfc3339(),
        }])
        self.wait_bans_api(
            admin2, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 2 for r in d["records"]),
            timeout=4.5, what="external rewrite to failedCount=2",
        )
        body = self.assert_error(qa.login_raw(restarted, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 3)
        self.assertEqual(body["remainingAttempts"], 2)

    def test_external_failed_count_15_without_permanent_flag_normalizes_to_permanent(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        server.stop_self(timeout=10.0)
        # Pre-seed a record with failedCount>=15 and permanent=false: must load (not reject) and normalize.
        harness.atomic_write_json(server.path("bans.json"), {
            "version": 1, "updatedAt": qa.rfc3339(),
            "records": [{"ip": VICTIM, "failedCount": 15, "permanent": False, "bannedUntil": None, "updatedAt": qa.rfc3339()}],
        })
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-normalized")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        rec = self.api_ban_record(admin2)
        self.assertIsNotNone(rec, "failedCount>=15 with permanent=false must be normalized, not rejected")
        self.assertIs(rec["permanent"], True)
        self.assertIsNone(rec["bannedUntil"])
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "permanent")
        resp = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        ban = assert_ban_payload(self, resp, failed_count=15, permanent=True)
        self.assertEqual(ban["ip"], VICTIM)


@runner.tag("ban", "auth", "p0")
class TCB11SuccessClearsTest(qa.QaCase):
    """TC-B11：成功登录清零（4 档、9 档）、成功审计按序含来源 IP、文件在 200 前已更新（R-26）。"""

    TC_ID = "TC-B11"
    REQUIREMENTS = ("R-26",)

    def test_success_after_4_failures_clears_file_api_and_audit_order(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        for count in (1, 2, 3, 4):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], count)
        self.assertEqual(self.ban_record(server)["failedCount"], 4)
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "success after 4 failures")
        # No waiting: file and API are already updated when 200 arrives.
        self.assertIsNone(self.ban_record(server), "bans.json must be cleared before the 200 response is visible")
        self.assertIsNone(self.api_ban_record(admin))
        self.assertEqual(self.bans_api(admin)["records"], [])
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)

        events = self.audit_since(admin, baseline)
        successes = [ev for ev in events if ev["action"] == "auth.login.success"]
        self.assertEqual(len(successes), 1, f"exactly one success event since baseline expected, got {successes!r}")
        self.assertEqual(successes[0]["sourceIp"], VICTIM)
        self.assertEqual(successes[0]["actor"], "admin")
        self.assertEqual(successes[0]["target"], "auth")
        self.assertEqual(successes[0]["result"], "success")
        self.assertIsInstance(successes[0]["detail"], dict)
        # Ordering: the success event id lies between failure events 4 and 5 (i.e. it occurred in sequence).
        failures = sorted([ev for ev in events if ev["action"] == "auth.login.failure"], key=lambda ev: ev["id"])
        self.assertEqual(len(failures), 5)
        self.assertLess(failures[3]["id"], successes[0]["id"])
        self.assertLess(successes[0]["id"], failures[4]["id"])
        listed = admin.audit(action="auth.login.success", limit=500)
        self.assertEqual([ev["id"] for ev in listed], sorted([ev["id"] for ev in listed], reverse=True), "audit list must be newest first")

    def test_success_at_9_clears_only_own_ip(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        for _ in range(5):
            qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        self.assertEqual(self.api_ban_record(admin)["failedCount"], 5)
        expire_victim_externally(self, server, admin, expected_count=5, expected_stage="ban_1m")
        for expected, remaining in ((6, 4), (7, 3), (8, 2), (9, 1)):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            self.assertEqual(body["remainingAttempts"], remaining)
        # A second IP (::1) has its own single failure; it must survive the victim's successful clear.
        body_other = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host="::1"), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body_other["failedCount"], 1)
        self.assertIsNotNone(self.api_ban_record(admin, "::1"))

        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "success at count 9 clears victim only")
        file_doc = self.read_bans_file(server)
        self.assertEqual([r["ip"] for r in file_doc["records"]], ["::1"], "only the victim record is cleared from bans.json")
        by_ip = self.ban_table(admin)
        self.assertNotIn(VICTIM, by_ip)
        self.assertEqual(by_ip["::1"]["failedCount"], 1, "IP B record must be unaffected by IP A's login")
        self.assertEqual(by_ip["::1"]["stage"], "counting")
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.assertEqual(body["remainingAttempts"], 4)

        events = self.audit_since(admin, baseline)
        successes = [ev for ev in events if ev["action"] == "auth.login.success"]
        self.assertEqual(len(successes), 1, f"one success expected since baseline (admin login precedes it), got {successes!r}")
        self.assertEqual(successes[0]["sourceIp"], VICTIM)
        self.assertEqual(successes[0]["detail"].get("username"), "admin")
        # Success event appears in order after the 9th failure: id strictly greater than all failures before it.
        victim_failures = sorted(
            [ev for ev in events if ev["action"] == "auth.login.failure" and ev["sourceIp"] == VICTIM],
            key=lambda ev: ev["id"],
        )
        before_success = [ev for ev in victim_failures if ev["id"] < successes[0]["id"]]
        after_success = [ev for ev in victim_failures if ev["id"] > successes[0]["id"]]
        self.assertEqual(before_success[-1]["detail"].get("failedCount"), 9,
                         "the failure right before the successful clear must be the 9th accumulated failure")
        self.assertEqual(len(after_success), 1, "the post-clear wrong login is the only failure after the success event")
        self.assertEqual(after_success[0]["detail"].get("failedCount"), 1, "counter restarts at 1 after the clear")