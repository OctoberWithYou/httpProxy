"""TC-B18：并发登录失败的计数原子性、封禁只设置一次与影响范围（R-33）。

断言来源：docs/requirements.md AC-33.1–AC-33.3、docs/api-contract.md §4.1、test-plan §8.3 并发段。
每组并发请求经线程屏障同时发出；每轮使用新基线 id 过滤审计，重复 3 轮排除调度偶然。
"""
from __future__ import annotations

import json
import sys
import threading
import time
from concurrent.futures import ThreadPoolExecutor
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


def _parallel_bad_logins(server: harness.ServerHandle, n: int) -> list[http_raw.HttpResponse]:
    barrier = threading.Barrier(n)

    def attempt(_index: int) -> http_raw.HttpResponse:
        barrier.wait(timeout=10.0)
        return qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)

    with ThreadPoolExecutor(max_workers=n) as pool:
        results = list(pool.map(attempt, range(n)))
    return results


def _clear_via_external_expiry_and_login(case: qa.QaCase, server: harness.ServerHandle, admin: http_raw.AdminApi) -> None:
    past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
    case.external_bans(server, [{
        "ip": VICTIM, "failedCount": 5, "permanent": False, "bannedUntil": past, "updatedAt": qa.rfc3339(),
    }])
    case.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
                       timeout=4.5, what="external expiry before clearing")
    ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
    case.assertStatus(ok, 200, "successful login clears the record between concurrency rounds")
    case.assertIsNone(case.api_ban_record(admin, VICTIM))


@runner.tag("ban", "auth", "p0")
class TCB18ConcurrentBanTest(qa.QaCase):
    """TC-B18：并发 4 次全计数、并发 8 次恰 4×401+4×429、封禁仅一次、会话失效仅本 IP（R-33）。"""

    TC_ID = "TC-B18"
    REQUIREMENTS = ("R-33",)

    def test_concurrent_four_failures_are_counted_without_loss_or_duplication(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for round_no in range(1, 4):
            baseline = self.max_audit_id(admin)
            self.assertIsNone(self.api_ban_record(admin, VICTIM), f"round {round_no}: baseline must be clean")
            responses = _parallel_bad_logins(server, 4)
            statuses = sorted(r.status for r in responses)
            self.assertEqual(statuses, [401, 401, 401, 401], f"round {round_no}: concurrent 4 failures statuses={statuses}")
            counts: list[int] = []
            for resp in responses:
                body = self.assert_error(resp, 401, "INVALID_CREDENTIALS")
                counts.append(body["failedCount"])
                self.assertEqual(body["remainingAttempts"], 5 - body["failedCount"])
                self.assertFalse(resp.set_cookie)
            self.assertEqual(sorted(counts), [1, 2, 3, 4],
                             f"round {round_no}: concurrent failures must be serialized without lost/duplicated counts: {counts}")
            rec = self.api_ban_record(admin, VICTIM)
            self.assertEqual(rec["failedCount"], 4, f"round {round_no}: final failedCount must be 4")
            self.assertIs(rec["active"], False)
            self.assertEqual(rec["stage"], "counting")
            self.assertIsNone(self.ban_record(server)["bannedUntil"])
            failures = self.audit_since(admin, baseline, action="auth.login.failure")
            self.assertEqual(len(failures), 4, f"round {round_no}: exactly 4 failure audit events expected")
            self.assertEqual(sorted(ev["detail"]["failedCount"] for ev in failures), [1, 2, 3, 4])
            self.assertTrue(all(ev["detail"].get("triggeredBan") is False for ev in failures))
            self.assertEqual(self.audit_since(admin, baseline, action="auth.login.blocked"), [])
            # Clear by a successful login from the same IP before the next round.
            self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 200, f"round {round_no}: clear")
            self.assertIsNone(self.api_ban_record(admin, VICTIM))

    def test_concurrent_eight_failures_yield_four_401_and_four_429_with_single_lock(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for round_no in range(1, 4):
            baseline = self.max_audit_id(admin)
            self.assertIsNone(self.api_ban_record(admin, VICTIM), f"round {round_no}: baseline must be clean")
            before = qa.utcnow()
            responses = _parallel_bad_logins(server, 8)
            after = qa.utcnow()
            ok = [r for r in responses if r.status == 401]
            banned = [r for r in responses if r.status == 429]
            self.assertEqual(len(ok), 4, f"round {round_no}: expected exactly 4×401, got {[r.status for r in responses]}")
            self.assertEqual(len(banned), 4, f"round {round_no}: expected exactly 4×429, got {[r.status for r in responses]}")
            counts = []
            for resp in ok:
                body = self.assert_error(resp, 401, "INVALID_CREDENTIALS")
                counts.append(body["failedCount"])
                self.assertEqual(body["remainingAttempts"], 5 - body["failedCount"])
                self.assertFalse(resp.set_cookie)
            self.assertEqual(sorted(counts), [1, 2, 3, 4], f"round {round_no}: 401 failedCounts must be 1..4 exactly once: {counts}")

            locked_untils: set[str] = set()
            for resp in banned:
                body = self.assert_error(resp, 429, "IP_BANNED")
                ban = body["ban"]
                self.assertEqual(ban["failedCount"], 5, f"round {round_no}: every 429 must report failedCount=5 (count stops at threshold)")
                self.assertIs(ban["permanent"], False)
                locked = self.assert_rfc3339(ban["lockedUntil"], "ban.lockedUntil")
                locked_untils.add(ban["lockedUntil"])
                self.assertIsInstance(ban["retryAfterSeconds"], int)
                self.assertGreaterEqual(ban["retryAfterSeconds"], 1)
                self.assertLessEqual(ban["retryAfterSeconds"], 60)
                header = resp.header("retry-after")
                self.assertIsNotNone(header, f"round {round_no}: 429 must include Retry-After")
                self.assertLessEqual(abs(int(header) - ban["retryAfterSeconds"]), 1)
                self.assertFalse(resp.set_cookie, f"round {round_no}: locked 429 must not issue cookie")
                self.assertNotIn("user", body)
                self.assertNotIn("csrfToken", body)
            self.assertEqual(len(locked_untils), 1, f"round {round_no}: bannedUntil must be set once, got {locked_untils!r}")
            locked_text = next(iter(locked_untils))
            locked_dt = qa.parse_ts(locked_text)
            self.assertGreaterEqual((locked_dt - before).total_seconds(), 60.0 - 4.0, f"round {round_no}: lock must be ≈ +60s")
            self.assertLessEqual((locked_dt - after).total_seconds(), 60.0 + 4.0, f"round {round_no}: lock must not be extended by concurrent attempts")

            rec = self.api_ban_record(admin, VICTIM)
            self.assertEqual(rec["failedCount"], 5)
            self.assertIs(rec["active"], True)
            self.assertEqual(rec["stage"], "ban_1m")
            self.assertEqual(rec["bannedUntil"], locked_text)
            file_rec = self.ban_record(server)
            self.assertEqual(file_rec["failedCount"], 5)
            self.assertEqual(file_rec["bannedUntil"], locked_text)

            failures = self.audit_since(admin, baseline, action="auth.login.failure")
            self.assertEqual(len(failures), 5, f"round {round_no}: expected 5 auth.login.failure events, got {len(failures)}")
            self.assertEqual(sorted(ev["detail"]["failedCount"] for ev in failures), [1, 2, 3, 4, 5])
            triggers = [ev for ev in failures if ev["detail"].get("triggeredBan") is True]
            self.assertEqual(len(triggers), 1, f"round {round_no}: exactly one failure may trigger the ban")
            self.assertEqual(triggers[0]["detail"].get("failedCount"), 5)
            self.assertEqual(triggers[0]["detail"].get("banStage"), "1m")
            self.assertEqual(triggers[0]["detail"].get("lockedUntil"), locked_text)
            self.assertEqual(sum(1 for ev in failures if ev["detail"].get("triggeredBan") is False), 4)
            blocked = self.audit_since(admin, baseline, action="auth.login.blocked")
            self.assertEqual(len(blocked), 3, f"round {round_no}: exactly 3 auth.login.blocked events expected, got {len(blocked)}")
            for ev in blocked:
                self.assertEqual(ev["result"], "denied")
                self.assertEqual(ev["detail"].get("failedCount"), 5)
                self.assertIs(ev["detail"].get("permanent"), False)
                self.assertEqual(ev["detail"].get("lockedUntil"), locked_text)

            if round_no < 3:
                _clear_via_external_expiry_and_login(self, server, admin)

    def test_ban_invalidates_only_the_banned_ips_sessions(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        api_a = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_a.login_ok()
        api_b = http_raw.AdminApi(server.admin_port, host=ADMIN_HOST)
        api_b.login_ok()
        self.assertStatus(api_a.get("/api/instances"), 200, "session A valid before ban")
        self.assertStatus(api_b.get("/api/instances"), 200, "session B valid before ban")

        for _ in range(4):
            self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401)
        fifth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        self.assertStatus(fifth, 429, "5th failure from IP A triggers ban")
        locked_until = fifth.json()["ban"]["lockedUntil"]

        # IP A's existing session is invalidated by its own ban; IP B's session is untouched.
        self.assert_error(api_a.get("/api/instances"), 401, "UNAUTHENTICATED")
        self.assert_error(api_a.get("/api/auth/session"), 401, "UNAUTHENTICATED")
        self.assert_error(api_a.request("POST", "/api/instances", csrf=True, json_body={}), 401, "UNAUTHENTICATED")
        self.assertStatus(api_b.get("/api/instances"), 200, "session B must remain valid when IP A is banned")
        self.assertStatus(api_b.get("/api/config"), 200)
        self.assertStatus(api_b.patch("/api/config", json_body={"logLevel": "debug"}), 200,
                          "admin operations from non-banned IP keep working")

        # IP A cannot obtain a new session during the lock, even with correct credentials.
        relogin = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        body = self.assert_error(relogin, 429, "IP_BANNED")
        self.assertEqual(body["ban"]["lockedUntil"], locked_until)
        self.assertFalse(relogin.set_cookie)
        # IP B is still able to authenticate with correct credentials.
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=ADMIN_HOST), 200,
                          "IP B can still log in while IP A is banned")
        rec = self.api_ban_record(api_b, VICTIM)
        self.assertEqual(rec["failedCount"], 5)
        self.assertIs(rec["active"], True)
        self.assertIsNone(self.api_ban_record(api_b, ADMIN_HOST), "IP B must not have a record")
        # Admin API remains fully usable from IP B: create instance + audit check.
        created = qa.create_instance(api_b, "after-ban", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201, "non-banned IP can still use the control plane")
        serialized = json.dumps(api_b.audit(action="auth.login.blocked", limit=500), ensure_ascii=False)
        self.assertIn(VICTIM, serialized)
        self.assertNotIn(qa.ADMIN_PASSWORD, serialized)