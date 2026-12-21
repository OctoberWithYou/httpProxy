"""TC-B12…TC-B15：bans.json 规范持久化、外部热加载、异常/删除/启动缺失与封禁查询 API。

断言来源：docs/config.md §5.1–§5.6、docs/api-contract.md §4.1/§4.6/§4.10、requirements
R-27…R-30（+ R-09 的文件路径/原子写由 test_data_persistence.py 覆盖）。对象固定 127.0.0.1，
管理会话固定来自 ::1（通配双栈监听）。
"""
from __future__ import annotations

import json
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


def _rec(ip: str, count: int, *, permanent: bool = False, banned_until: str | None = None,
         updated_at: str | None = None, **extra) -> dict:
    record = {"ip": ip, "failedCount": count, "permanent": permanent,
              "bannedUntil": banned_until, "updatedAt": updated_at or qa.rfc3339()}
    record.update(extra)
    return record


def _fail(server: harness.ServerHandle, n: int = 1, *, host: str = VICTIM, password: str = "wrong-password-qa") -> list[http_raw.HttpResponse]:
    return [qa.login_raw(server, "admin", password, host=host) for _ in range(n)]


def _expire_external(case: qa.QaCase, server: harness.ServerHandle, admin: http_raw.AdminApi, expected_count: int) -> None:
    rec = case.ban_record(server, VICTIM)
    case.assertIsNotNone(rec)
    past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
    case.external_bans(server, [_rec(VICTIM, expected_count, banned_until=past)])
    case.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
                       timeout=4.5, what=f"{VICTIM} externally expired at count {expected_count}")


def _consistent(case: qa.QaCase, server: harness.ServerHandle, admin: http_raw.AdminApi, ip: str = VICTIM) -> dict | None:
    """Assert file and API agree for ``ip`` and return the API record (or None)."""
    file_rec = case.ban_record(server, ip)
    api_rec = case.api_ban_record(admin, ip)
    if file_rec is None:
        case.assertIsNone(api_rec, "file has no record but API still returns one")
        return None
    case.assertIsNotNone(api_rec, "file has a record but API does not return it")
    for key in ("ip", "failedCount", "permanent", "bannedUntil", "updatedAt"):
        case.assertEqual(api_rec[key], file_rec[key], f"file vs API mismatch on {key!r} for {ip}")
    return api_rec


@runner.tag("ban", "persist", "p0")
class TCB12BansFilePersistenceTest(qa.QaCase):
    """TC-B12：bans.json 规范格式/阶段落盘、重启保持、到期解锁与启动加载永久记录（R-27）。"""

    TC_ID = "TC-B12"
    REQUIREMENTS = ("R-27",)

    def test_file_shape_and_stage_values_written_before_each_response(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)

        # 1st failure -> canonical pretty JSON file with exactly the contract fields.
        body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        path = server.path("bans.json")
        text = path.read_text(encoding="utf-8")
        self.assertTrue(text.endswith("\n"), "bans.json must end with a newline (pretty 2-space format)")
        self.assertTrue(text.startswith('{\n  "version": 1,'), f"bans.json must be pretty-printed with 2-space indent: {text[:80]!r}")
        doc = json.loads(text)
        self.assertEqual(set(doc.keys()), {"version", "updatedAt", "records"})
        self.assertEqual(doc["version"], 1)
        self.assert_rfc3339(doc["updatedAt"], "bans.json updatedAt")
        self.assertEqual(len(doc["records"]), 1)
        record = doc["records"][0]
        self.assertEqual(set(record.keys()), {"ip", "failedCount", "permanent", "bannedUntil", "updatedAt"})
        self.assertEqual(record["ip"], VICTIM)
        self.assertEqual(record["failedCount"], 1)
        self.assertIs(record["permanent"], False)
        self.assertIsNone(record["bannedUntil"])
        self.assert_rfc3339(record["updatedAt"], "record.updatedAt")
        _consistent(self, server, admin)

        # 2..4 -> 401 counting records keep bannedUntil=null.
        for expected in (2, 3, 4):
            body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            rec = self.ban_record(server)
            self.assertEqual(rec["failedCount"], expected)
            self.assertIsNone(rec["bannedUntil"])

        # 5th -> 429; the file already holds failedCount=5 and bannedUntil == lockedUntil.
        before5 = qa.utcnow()
        fifth = _fail(server, 1)[0]
        self.assertStatus(fifth, 429)
        ban5 = fifth.json()["ban"]
        locked5 = qa.parse_ts(ban5["lockedUntil"])
        self.assertGreaterEqual((locked5 - before5).total_seconds(), 60.0 - 4.0)
        self.assertLessEqual((locked5 - before5).total_seconds(), 60.0 + 4.0)
        rec = self.ban_record(server)
        self.assertEqual(rec["failedCount"], 5)
        self.assertEqual(rec["bannedUntil"], ban5["lockedUntil"])
        self.assertIs(rec["permanent"], False)
        api_rec = _consistent(self, server, admin)
        self.assertIs(api_rec["active"], True)
        self.assertEqual(api_rec["stage"], "ban_1m")

        # Accelerate the 1m expiry externally, accumulate 6..9, then the 10th -> 600s.
        _expire_external(self, server, admin, 5)
        for expected in (6, 7, 8, 9):
            body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            self.assertIsNone(self.ban_record(server)["bannedUntil"], "server clears expired bannedUntil on new failures")
        before10 = qa.utcnow()
        tenth = _fail(server, 1)[0]
        self.assertStatus(tenth, 429)
        ban10 = tenth.json()["ban"]
        self.assertEqual(ban10["failedCount"], 10)
        self.assertIs(ban10["permanent"], False)
        locked10 = qa.parse_ts(ban10["lockedUntil"])
        self.assertGreaterEqual((locked10 - before10).total_seconds(), 600.0 - 4.0)
        self.assertLessEqual((locked10 - before10).total_seconds(), 600.0 + 4.0)
        rec = self.ban_record(server)
        self.assertEqual(rec["failedCount"], 10)
        self.assertEqual(rec["bannedUntil"], ban10["lockedUntil"])
        self.assertEqual(self.api_ban_record(admin)["stage"], "ban_10m")

        # Accelerate the 10m expiry externally, accumulate 11..14, then the 15th -> permanent.
        _expire_external(self, server, admin, 10)
        for expected, remaining in ((11, 4), (12, 3), (13, 2), (14, 1)):
            body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            self.assertEqual(body["remainingAttempts"], remaining)
        fifteenth = _fail(server, 1)[0]
        self.assertStatus(fifteenth, 429)
        ban15 = fifteenth.json()["ban"]
        self.assertEqual(ban15["failedCount"], 15)
        self.assertIs(ban15["permanent"], True)
        self.assertIsNone(ban15["lockedUntil"])
        rec = self.ban_record(server)
        self.assertEqual(rec["failedCount"], 15)
        self.assertIs(rec["permanent"], True)
        self.assertIsNone(rec["bannedUntil"])
        api_rec = _consistent(self, server, admin)
        self.assertEqual(api_rec["stage"], "permanent")
        self.assertIs(api_rec["active"], True)
        # Still a standard JSON document after all stages.
        doc = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(doc["version"], 1)
        self.assertEqual(len(doc["records"]), 1)

    def test_two_failures_survive_restart_and_next_three_trigger_60s_ban(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for expected in (1, 2):
            body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        rec = _consistent(self, restarted, admin2)
        self.assertEqual(rec["failedCount"], 2, "failedCount must survive a graceful restart")
        self.assertIs(rec["active"], False)
        self.assertEqual(rec["stage"], "counting")
        statuses = [r.status for r in _fail(restarted, 3)]
        self.assertEqual(statuses, [401, 401, 429], f"2 persisted + 3 new failures must trigger on the 5th: {statuses}")
        rec = self.ban_record(restarted)
        self.assertEqual(rec["failedCount"], 5)
        self.assertIs(rec["permanent"], False)
        locked = qa.parse_ts(rec["bannedUntil"])
        delta = (locked - qa.utcnow()).total_seconds()
        self.assertGreaterEqual(delta, 55.0, "bannedUntil should be ≈ +60s from the third new failure")
        self.assertLessEqual(delta, 62.0)
        api_rec = self.api_ban_record(admin2)
        self.assertIs(api_rec["active"], True)
        self.assertEqual(api_rec["stage"], "ban_1m")

    def test_manual_permanent_record_is_loaded_at_startup(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        server.stop_self(timeout=10.0)
        harness.atomic_write_json(server.path("bans.json"), {
            "version": 1, "updatedAt": qa.rfc3339(),
            "records": [_rec(VICTIM, 15, permanent=True, banned_until=None)],
        })
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-preseeded")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        rec = _consistent(self, restarted, admin2)
        self.assertEqual(rec["failedCount"], 15)
        self.assertIs(rec["permanent"], True)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "permanent")
        resp = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assert_error(resp, 429, "IP_BANNED")
        ban = resp.json()["ban"]
        self.assertIs(ban["permanent"], True)
        self.assertIsNone(ban["lockedUntil"])
        self.assertEqual(ban["failedCount"], 15)
        self.assertFalse(resp.set_cookie)


@runner.tag("ban", "auth", "p0", "ban_long")
class TCB12RestartExpiryLongTest(qa.QaCase):
    """TC-B12（真实等待）：1 分钟封禁重启后到期前 429、到点无需操作自动可登录（R-27.4 / R-11.2）。"""

    TC_ID = "TC-B12"
    REQUIREMENTS = ("R-27", "R-11")

    def test_ban_survives_restart_and_unlocks_at_locked_until(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        for _ in range(4):
            self.assertStatus(_fail(server, 1)[0], 401)
        fifth = _fail(server, 1)[0]
        self.assertStatus(fifth, 429)
        locked_until = fifth.json()["ban"]["lockedUntil"]
        locked = qa.parse_ts(locked_until)

        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        self.assertEqual(self.ban_record(restarted)["bannedUntil"], locked_until)

        remaining = (locked - qa.utcnow()).total_seconds()
        if remaining > 1.5:
            time.sleep(remaining - 1.5)
        still = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assert_error(still, 429, "IP_BANNED")
        self.assertEqual(still.json()["ban"]["lockedUntil"], locked_until, "lock must persist across restart")
        self.assertEqual(still.json()["ban"]["failedCount"], 5)
        self.assertFalse(still.set_cookie)

        deadline = locked + timedelta(seconds=1.0)
        while qa.utcnow() < deadline:
            time.sleep(min(0.5, max(0.05, (deadline - qa.utcnow()).total_seconds())))
        ok = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "after restart, lockedUntil expiry alone must allow login")
        self.assertIsNone(self.ban_record(restarted))
        self.assertEqual(self.bans_api(admin2)["records"], [])
        self.assertTrue(any(ev["sourceIp"] == VICTIM for ev in admin2.audit(action="auth.login.success", limit=500)))


@runner.tag("ban", "reload", "p0")
class TCB13ExternalHotReloadTest(qa.QaCase):
    """TC-B13：bans.json 外部原子修改 ≤2s 热加载（永久/解除/计数 4/计数 7）与审计日志（R-28）。"""

    TC_ID = "TC-B13"
    REQUIREMENTS = ("R-28",)

    def test_external_permanent_add_hot_loads_with_audit_and_log(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        started = time.monotonic()
        self.external_bans(server, [_rec(VICTIM, 15, permanent=True, banned_until=None)])
        data = self.wait_bans_api(
            admin, lambda d: any(r["ip"] == VICTIM and r["active"] is True and r["stage"] == "permanent" for r in d["records"]),
            timeout=4.0, what="external permanent record hot-loaded",
        )
        elapsed = time.monotonic() - started
        self.assertLessEqual(elapsed, 3.5, f"hot reload must be observable within ~2s (+tolerance), took {elapsed:.2f}s")
        rec = next(r for r in data["records"] if r["ip"] == VICTIM)
        self.assertIs(rec["permanent"], True)
        self.assertIsNone(rec["bannedUntil"])
        self.assertEqual(rec["failedCount"], 15)
        self.assert_rfc3339(data["lastLoadedAt"], "lastLoadedAt")

        resp = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        ban = self.assert_error(resp, 429, "IP_BANNED")["ban"]
        self.assertIs(ban["permanent"], True)
        self.assertEqual(ban["failedCount"], 15)
        self.assertFalse(resp.set_cookie)

        reloads = self.audit_since(admin, baseline, action="bans.reload")
        self.assertEqual(len(reloads), 1, f"one bans.reload audit expected for one external edit, got {reloads!r}")
        ev = reloads[0]
        self.assert_audit_item_shape(ev)
        self.assertEqual(ev["actor"], "system")
        self.assertEqual(ev["sourceIp"], "system")
        self.assertEqual(ev["target"], "bans")
        self.assertEqual(ev["result"], "success")
        self.assertGreaterEqual(ev["detail"].get("recordCount"), 1)
        self.assertIs(ev["detail"].get("changed"), True)
        logs = self.wait_logs(
            admin, lambda items: any("bans" in it["message"].lower() for it in items), timeout=3.5,
            what="info log entry for bans.json reload",
        )
        matching = [it for it in logs if "bans" in it["message"].lower()]
        self.assertTrue(any(it["level"] == "info" for it in matching), f"hot reload must emit an info log: {matching[:3]!r}")
        self.assertFalse(any(qa.ADMIN_PASSWORD in it["message"] for it in logs))

    def test_external_remove_or_past_expiry_unlocks_immediately(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        self.external_bans(server, [_rec(VICTIM, 15, permanent=True, banned_until=None)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is True for r in d["records"]),
                           timeout=4.0, what="permanent record loaded")
        loaded_before = self.bans_api(admin)["lastLoadedAt"]

        # (a) external rewrite to an already-expired record with failedCount=5.
        past = qa.rfc3339(qa.utcnow() - timedelta(seconds=5))
        self.external_bans(server, [_rec(VICTIM, 5, banned_until=past)])
        data = self.wait_bans_api(
            admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
            timeout=4.0, what="past bannedUntil hot-loaded as inactive",
        )
        rec = next(r for r in data["records"] if r["ip"] == VICTIM)
        self.assertEqual(rec["stage"], "ban_1m")
        self.assertEqual(rec["bannedUntil"], past)
        self.assertGreaterEqual(data["lastLoadedAt"], loaded_before)
        self.assertNotEqual(data["lastLoadedAt"], "1970-01-01T00:00:00.000Z")
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "correct login succeeds once the external record is expired")
        self.assertIsNone(self.ban_record(server))

        # (b) external permanent again, then external delete -> unlocked and record gone.
        self.external_bans(server, [_rec(VICTIM, 15, permanent=True, banned_until=None)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is True for r in d["records"]),
                           timeout=4.0, what="permanent record reloaded")
        loaded_mid = self.bans_api(admin)["lastLoadedAt"]
        self.external_bans(server, [])
        data = self.wait_bans_api(admin, lambda d: d["records"] == [], timeout=4.0, what="external delete hot-loaded")
        self.assertGreaterEqual(data["lastLoadedAt"], loaded_mid)
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "correct login succeeds after the record was removed externally")

    def test_external_count_4_makes_next_failure_trigger_60s_ban(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        self.external_bans(server, [_rec(VICTIM, 4)])
        self.wait_bans_api(
            admin, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 4 and r["active"] is False and r["stage"] == "counting" for r in d["records"]),
            timeout=4.0, what="external failedCount=4 loaded",
        )
        before = qa.utcnow()
        resp = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        ban = self.assert_error(resp, 429, "IP_BANNED")["ban"]
        self.assertEqual(ban["failedCount"], 5)
        self.assertIs(ban["permanent"], False)
        locked = qa.parse_ts(ban["lockedUntil"])
        self.assertGreaterEqual((locked - before).total_seconds(), 60.0 - 4.0)
        self.assertLessEqual((locked - before).total_seconds(), 60.0 + 4.0)
        rec = self.ban_record(server)
        self.assertEqual(rec["failedCount"], 5)
        self.assertEqual(rec["bannedUntil"], ban["lockedUntil"])
        self.assertEqual(self.api_ban_record(admin)["stage"], "ban_1m")

    def test_external_count_7_accumulates_8_9_then_10_triggers_600s_ban(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        self.external_bans(server, [_rec(VICTIM, 7)])
        self.wait_bans_api(
            admin, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 7 and r["active"] is False for r in d["records"]),
            timeout=4.0, what="external failedCount=7 loaded",
        )
        for expected, remaining in ((8, 2), (9, 1)):
            body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected, f"external count 7 + failures must reach {expected}")
            self.assertEqual(body["remainingAttempts"], remaining)
            self.assertIsNone(self.ban_record(server)["bannedUntil"])
        before = qa.utcnow()
        tenth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        ban = self.assert_error(tenth, 429, "IP_BANNED")["ban"]
        self.assertEqual(ban["failedCount"], 10)
        self.assertIs(ban["permanent"], False)
        self.assertLessEqual(ban["retryAfterSeconds"], 600)
        self.assertGreaterEqual(ban["retryAfterSeconds"], 1)
        locked = qa.parse_ts(ban["lockedUntil"])
        self.assertGreaterEqual((locked - before).total_seconds(), 600.0 - 4.0)
        self.assertLessEqual((locked - before).total_seconds(), 600.0 + 4.0)
        rec = self.api_ban_record(admin)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "ban_10m")
        self.assertEqual(self.ban_record(server)["bannedUntil"], ban["lockedUntil"])

    def test_self_writes_never_emit_bans_reload_or_drift(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        for expected in (1, 2, 3, 4):
            body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            rec = _consistent(self, server, admin)
            self.assertEqual(rec["failedCount"], expected)
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200)
        self.assertIsNone(_consistent(self, server, admin))
        for _ in range(4):
            self.assertStatus(_fail(server, 1)[0], 401)
        fifth = _fail(server, 1)[0]
        self.assertStatus(fifth, 429)
        locked_until = fifth.json()["ban"]["lockedUntil"]
        rec = _consistent(self, server, admin)
        self.assertEqual(rec["failedCount"], 5)
        self.assertEqual(rec["bannedUntil"], locked_until)
        self.assertIs(rec["active"], True)
        self.assertEqual(self.audit_since(admin, baseline, action="bans.reload"), [],
                         "server's own failure/ban writes must not emit bans.reload")

        # Only the explicit external edit triggers exactly one reload event; unlock via success clears.
        _expire_external(self, server, admin, 5)
        ok = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "success after external expiry")
        rec = _consistent(self, server, admin)
        self.assertIsNone(rec)
        self.assertEqual(self.read_bans_file(server)["records"], [])
        body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1, "no stale in-memory count may resurface after clear")
        self.assertEqual(_consistent(self, server, admin)["failedCount"], 1)
        reloads = self.audit_since(admin, baseline, action="bans.reload")
        self.assertEqual(len(reloads), 1, f"exactly one bans.reload (the external edit) expected, got {reloads!r}")
        self.assertEqual(reloads[0]["detail"].get("recordCount"), 1)
        self.assertIs(reloads[0]["detail"].get("changed"), True)


@runner.tag("ban", "reload", "p1")
class TCB14ReloadAnomaliesTest(qa.QaCase):
    """TC-B14：热加载非法 JSON/混合非法条目保留旧状态、运行中删除重建、启动缺失与未知字段（R-29）。"""

    TC_ID = "TC-B14"
    REQUIREMENTS = ("R-29",)

    def _ban_five(self, server: harness.ServerHandle) -> str:
        for _ in range(4):
            self.assertStatus(_fail(server, 1)[0], 401)
        fifth = _fail(server, 1)[0]
        self.assertStatus(fifth, 429)
        return fifth.json()["ban"]["lockedUntil"]

    def test_invalid_json_preserves_state_failure_once_and_recovers_after_fix(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        locked_until = self._ban_five(server)
        bad = b'{not json\n'
        harness.write_raw(server.path("bans.json"), bad)
        t0 = time.monotonic()
        failure = self.wait_audit(
            admin, since_id=baseline, action="bans.reload", predicate=lambda ev: ev["result"] == "failure",
            timeout=4.0, what="bans.reload failure for invalid JSON",
        )
        elapsed = time.monotonic() - t0
        self.assertLessEqual(elapsed, 3.5, f"invalid reload must be observed within ~2s (+tolerance), took {elapsed:.2f}s")
        self.assertEqual(failure["actor"], "system")
        self.assertEqual(failure["sourceIp"], "system")
        self.assertEqual(failure["target"], "bans")
        self.assertTrue(isinstance(failure["detail"].get("reason"), str) and failure["detail"]["reason"],
                        f"failure detail must contain a non-empty reason: {failure['detail']!r}")

        # Old state is preserved: API still active ban, correct login still 429 with same lockedUntil.
        rec = self.api_ban_record(admin)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["failedCount"], 5)
        self.assertEqual(rec["bannedUntil"], locked_until)
        still = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assert_error(still, 429, "IP_BANNED")
        self.assertEqual(still.json()["ban"]["lockedUntil"], locked_until)
        self.assertStatus(server.health(), 200, "process must stay healthy after a bad bans.json")
        self.assertEqual(server.path("bans.json").read_bytes(), bad, "server must not rewrite the bad file")

        warn_logs = self.wait_logs(
            admin, lambda items: any(it["level"] == "warn" and ("bans" in it["message"].lower() or "json" in it["message"].lower()) for it in items),
            timeout=3.5, what="warn log for bad bans.json",
        )
        self.assertTrue(any(it["level"] == "warn" for it in warn_logs))

        # Same bad bytes must not produce repeated failure audits/warnings.
        time.sleep(1.3)
        failures = self.audit_since(admin, baseline, action="bans.reload")
        self.assertEqual(len(failures), 1, f"same bad content must be reported exactly once, got {failures!r}")

        # Fix the file with a valid record -> hot reload success observable <= ~2s.
        fixed = harness.write_bans_atomic(server.path("bans.json"), [_rec(VICTIM, 5, banned_until=locked_until)])
        t1 = time.monotonic()
        success = self.wait_audit(
            admin, since_id=baseline, action="bans.reload",
            predicate=lambda ev: ev["result"] == "success" and "reason" not in ev["detail"],
            timeout=4.0, what="bans.reload success after fixing the file",
        )
        self.assertLessEqual(time.monotonic() - t1, 3.5)
        self.assertEqual(success["result"], "success")
        self.assertGreaterEqual(success["detail"].get("recordCount"), 1)
        self.assertIs(success["detail"].get("changed"), True)
        rec = self.api_ban_record(admin)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["bannedUntil"], locked_until)
        self.assertEqual(self.ban_record(server)["failedCount"], 5)
        self.assertEqual(fixed["version"], 1)

    def test_runtime_delete_clears_memory_and_recreates_valid_empty_file(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        self._ban_five(server)
        path = server.path("bans.json")
        self.assertTrue(path.is_file())
        path.unlink()
        self.assertFalse(path.exists(), "precondition: bans.json deleted")
        data = self.wait_bans_api(admin, lambda d: d["records"] == [], timeout=4.0, what="records cleared after runtime delete")
        ev = self.wait_audit(
            admin, since_id=baseline, action="bans.reload",
            predicate=lambda item: item["result"] == "success" and item["detail"].get("deleted") is True,
            timeout=4.0, what="bans.reload success {deleted:true}",
        )
        self.assertEqual(ev["actor"], "system")
        self.assertEqual(ev["detail"].get("recordCount"), 0)
        self.assertIs(ev["detail"].get("deleted"), True)

        ok, _ = harness.poll_until(lambda: path.is_file() and path.stat().st_size > 0, timeout=3.5, interval=0.1)
        self.assertTrue(ok, "deleted bans.json must be recreated as a valid empty file")
        doc = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(doc["version"], 1)
        self.assertEqual(doc["records"], [])
        self.assert_rfc3339(doc["updatedAt"], "recreated bans.json updatedAt")
        self.assertTrue(qa.is_rfc3339_z(data["lastLoadedAt"]))

        ok_login = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok_login, 200, "previously banned IP can log in after deletion cleared the state")
        body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1, "after delete-clear the next failure starts at 1, not 429")

    def test_startup_with_invalid_bans_starts_empty_and_fix_loads_without_restart(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        server.stop_self(timeout=10.0)
        bad = ('{"version":1,"updatedAt":"' + qa.rfc3339() + '","records":"oops"}').encode("utf-8")
        harness.write_raw(server.path("bans.json"), bad)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-badbans")
        self.assertTrue(restarted.is_running(), "server must start normally with an invalid bans.json")
        # Check preservation BEFORE any successful login: a successful login legitimately rewrites bans.json
        # (clear-record write) and would replace the preserved bad bytes with canonical empty JSON.
        self.assertEqual(restarted.path("bans.json").read_bytes(), bad, "the bad file must be preserved at startup, not overwritten")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        self.assertEqual(self.bans_api(admin2)["records"], [], "invalid bans.json at startup must yield an empty in-memory state")
        # After the admin login the file is canonical empty JSON (login success write), never the corrupt content.
        rewritten = json.loads(restarted.path("bans.json").read_text(encoding="utf-8"))
        self.assertEqual(rewritten.get("version"), 1)
        self.assertEqual(rewritten.get("records"), [])
        logs = self.wait_logs(
            admin2, lambda items: any(it["level"] == "warn" and ("bans" in it["message"].lower() or "json" in it["message"].lower()) for it in items),
            timeout=3.5, what="startup warn log for invalid bans.json",
        )
        self.assertTrue(logs)
        ok = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok, 200, "login works after starting with invalid bans.json (empty state)")

        # External fix is hot-loaded without restarting the process.
        self.external_bans(restarted, [_rec(VICTIM, 15, permanent=True, banned_until=None)])
        self.wait_bans_api(
            admin2, lambda d: any(r["ip"] == VICTIM and r["active"] is True and r["stage"] == "permanent" for r in d["records"]),
            timeout=4.0, what="fixed bans.json loaded without restart",
        )
        banned = qa.login_raw(restarted, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assert_error(banned, 429, "IP_BANNED")
        self.assertIs(banned.json()["ban"]["permanent"], True)

    def test_mixed_invalid_entries_reject_whole_file_and_keep_previous_state(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        future = qa.rfc3339(qa.utcnow() + timedelta(seconds=120))
        self.external_bans(server, [_rec(VICTIM, 5, banned_until=future)])
        self.wait_bans_api(
            admin, lambda d: len(d["records"]) == 1 and d["records"][0]["ip"] == VICTIM and d["records"][0]["active"] is True,
            timeout=4.0, what="initial valid external record loaded",
        )
        other_ok = _rec("203.0.113.77", 15, permanent=True, banned_until=None)
        now = qa.rfc3339()

        def doc_with(records: list[dict], **top) -> dict:
            base = {"version": 1, "updatedAt": now, "records": records}
            base.update(top)
            return base

        def rec_without(key: str) -> dict:
            r = _rec("198.51.100.9", 3)
            del r[key]
            return r

        variants: list[tuple[str, dict | bytes]] = [
            ("failedCount=0", doc_with([other_ok, _rec("198.51.100.1", 0)])),
            ("failedCount=-1", doc_with([other_ok, _rec("198.51.100.1", -1)])),
            ("failedCount=1.5", doc_with([other_ok, _rec("198.51.100.1", 1.5)])),
            ("failedCount string", doc_with([other_ok, {**_rec("198.51.100.1", 3), "failedCount": "5"}])),
            ("failedCount>1000000", doc_with([other_ok, _rec("198.51.100.1", 1000001)])),
            ("invalid ip", doc_with([other_ok, _rec("999.1.1.1", 3)])),
            ("duplicate ip", doc_with([_rec(VICTIM, 5, banned_until=future), _rec(VICTIM, 5, banned_until=future)])),
            ("invalid bannedUntil", doc_with([other_ok, _rec("198.51.100.1", 5, banned_until="not-a-timestamp")])),
            ("version 2", doc_with([other_ok], version=2)),
            ("records not array", {"version": 1, "updatedAt": now, "records": "oops"}),
            ("missing records", {"version": 1, "updatedAt": now}),
            ("permanent missing", doc_with([other_ok, rec_without("permanent")])),
            ("permanent non-bool", doc_with([other_ok, {**_rec("198.51.100.1", 3), "permanent": "yes"}])),
            ("bannedUntil wrong type", doc_with([other_ok, {**_rec("198.51.100.1", 5), "bannedUntil": 123}])),
            ("missing ip field", doc_with([other_ok, rec_without("ip")])),
        ]
        expected_failures = 0
        for label, payload in variants:
            if isinstance(payload, bytes):
                harness.write_raw(server.path("bans.json"), payload)
            else:
                harness.atomic_write_text(server.path("bans.json"), json.dumps(payload, ensure_ascii=False, indent=2) + "\n")
            expected_failures += 1
            failures = self.wait_audit_count(
                admin, expected_failures, since_id=baseline, action="bans.reload",
                predicate=lambda ev: ev["result"] == "failure", timeout=4.5, what=f"bans.reload failures ({label})",
            )
            newest = failures[0]
            self.assertEqual(newest["result"], "failure", f"{label}: newest reload audit must be the failure")
            self.assertTrue(isinstance(newest["detail"].get("reason"), str) and newest["detail"]["reason"],
                            f"{label}: failure audit must carry a non-empty reason")
            # Whole document rejected: previous state preserved, the valid extra record is NOT applied.
            records = self.bans_api(admin)["records"]
            self.assertEqual([r["ip"] for r in records], [VICTIM], f"{label}: invalid file must be rejected as a whole; got {records!r}")
            self.assertEqual(records[0]["failedCount"], 5)
            self.assertIs(records[0]["active"], True)
            self.assertEqual(records[0]["bannedUntil"], future)
            still = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
            self.assert_error(still, 429, "IP_BANNED")
            self.assertEqual(still.json()["ban"]["lockedUntil"], future)
            self.assertTrue(server.is_running(), f"{label}: process must survive invalid reload")
        self.assertEqual(self.api_ban_record(admin, "203.0.113.77"), None, "valid entries from rejected documents must never be applied")

    def test_unknown_fields_ignored_and_normalization_on_hot_load(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        # Unknown top-level and record fields are ignored (not treated as invalid).
        harness.atomic_write_json(server.path("bans.json"), {
            "version": 1, "updatedAt": qa.rfc3339(), "futureTopField": {"x": 1},
            "records": [{**_rec("203.0.113.5", 15, permanent=True, banned_until=None), "note": "tolerated", "extraNumber": 7}],
        })
        data = self.wait_bans_api(
            admin, lambda d: any(r["ip"] == "203.0.113.5" for r in d["records"]), timeout=4.0,
            what="record with unknown extra fields loaded",
        )
        rec = next(r for r in data["records"] if r["ip"] == "203.0.113.5")
        self.assertIs(rec["permanent"], True)
        self.assertIs(rec["active"], True)
        self.assertEqual(rec["stage"], "permanent")
        ev = self.wait_audit(admin, since_id=baseline, action="bans.reload", timeout=4.0, what="success reload with unknown fields")
        self.assertEqual(ev["result"], "success")

        self.external_bans(server, [])
        self.wait_bans_api(admin, lambda d: d["records"] == [], timeout=4.0, what="records cleared")
        # failedCount>=15 with permanent=false normalizes to permanent.
        self.external_bans(server, [_rec(VICTIM, 15, permanent=False, banned_until=None)])
        data = self.wait_bans_api(
            admin, lambda d: any(r["ip"] == VICTIM and r["permanent"] is True for r in d["records"]), timeout=4.0,
            what="failedCount=15 permanent=false normalized to permanent",
        )
        rec = next(r for r in data["records"] if r["ip"] == VICTIM)
        self.assertIsNone(rec["bannedUntil"])
        self.assertEqual(rec["stage"], "permanent")
        resp = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        ban = self.assert_error(resp, 429, "IP_BANNED")["ban"]
        self.assertIs(ban["permanent"], True)
        self.assertIsNone(ban["lockedUntil"])
        self.assertEqual(ban["failedCount"], 15)

        # failedCount 5–9 with bannedUntil=null is an expired accumulation state, not an active lock.
        self.external_bans(server, [_rec(VICTIM, 7, banned_until=None)])
        data = self.wait_bans_api(
            admin, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 7 for r in d["records"]), timeout=4.0,
            what="failedCount=7 loaded",
        )
        rec = next(r for r in data["records"] if r["ip"] == VICTIM)
        self.assertIs(rec["active"], False)
        self.assertEqual(rec["stage"], "ban_1m")
        for expected, remaining in ((8, 2), (9, 1)):
            body = self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
            self.assertEqual(body["failedCount"], expected)
            self.assertEqual(body["remainingAttempts"], remaining)
        tenth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
        ban = self.assert_error(tenth, 429, "IP_BANNED")["ban"]
        self.assertEqual(ban["failedCount"], 10)
        self.assertIs(ban["permanent"], False)
        self.assertEqual(self.api_ban_record(admin)["stage"], "ban_10m")


@runner.tag("ban", "bans_api", "p1")
class TCB15BansApiTest(qa.QaCase):
    """TC-B15：/api/bans 派生 active/stage/保留 bannedUntil、排序、lastLoadedAt 与只读（R-30）。"""

    TC_ID = "TC-B15"
    REQUIREMENTS = ("R-30",)

    def test_stage_active_derivation_sorting_and_last_loaded(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        future = qa.rfc3339(qa.utcnow() + timedelta(seconds=300))
        past = qa.rfc3339(qa.utcnow() - timedelta(seconds=120))
        self.external_bans(server, [
            _rec("127.0.0.1", 1),
            _rec("::1", 8),
            _rec("203.0.113.7", 10, banned_until=future),
            _rec("198.51.100.2", 15, permanent=True, banned_until=None),
            _rec("203.0.113.8", 5, banned_until=past),
        ])

        def all_five(d: dict) -> bool:
            return len(d["records"]) == 5

        data = self.wait_bans_api(admin, all_five, timeout=4.0, what="five external records loaded")
        self.assert_rfc3339(data["lastLoadedAt"], "lastLoadedAt")
        records = data["records"]
        order = [r["ip"] for r in records]
        self.assertEqual(order, ["198.51.100.2", "203.0.113.7", "::1", "203.0.113.8", "127.0.0.1"],
                         f"records must sort by failedCount desc then ip asc, got {order}")
        by_ip = {r["ip"]: r for r in records}

        r = by_ip["127.0.0.1"]
        self.assertEqual((r["failedCount"], r["permanent"], r["bannedUntil"], r["active"], r["stage"]),
                         (1, False, None, False, "counting"))
        r = by_ip["::1"]
        self.assertEqual((r["failedCount"], r["permanent"], r["bannedUntil"], r["active"], r["stage"]),
                         (8, False, None, False, "ban_1m"))
        r = by_ip["203.0.113.7"]
        self.assertEqual((r["failedCount"], r["permanent"], r["bannedUntil"], r["active"], r["stage"]),
                         (10, False, future, True, "ban_10m"))
        r = by_ip["198.51.100.2"]
        self.assertEqual((r["failedCount"], r["permanent"], r["bannedUntil"], r["active"], r["stage"]),
                         (15, True, None, True, "permanent"))
        r = by_ip["203.0.113.8"]
        self.assertEqual((r["failedCount"], r["permanent"], r["bannedUntil"], r["active"], r["stage"]),
                         (5, False, past, False, "ban_1m"), "expired ban_1m keeps stage and original bannedUntil")

        # Behavioural cross-check: victim count 1 -> next failure makes it 2.
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 2)
        self.assertEqual(body["remainingAttempts"], 3)
        self.assertEqual(self.api_ban_record(admin, VICTIM)["failedCount"], 2)
        # Sorting is re-applied after the count change: 198.51.100.2(15), 203.0.113.7(10), ::1(8), 203.0.113.8(5), 127.0.0.1(2).
        self.assertEqual([r["ip"] for r in self.bans_api(admin)["records"]],
                         ["198.51.100.2", "203.0.113.7", "::1", "203.0.113.8", "127.0.0.1"])

    def test_last_loaded_updates_and_bans_api_is_read_only(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        initial = self.bans_api(admin)
        self.assertEqual(initial["records"], [], "fresh server has no ban records")
        first_loaded = self.assert_near_now(initial["lastLoadedAt"], tolerance=6.0, what="initial lastLoadedAt")

        self.assert_error(_fail(server, 1)[0], 401, "INVALID_CREDENTIALS")
        data = self.bans_api(admin)
        rec = data["records"][0]
        self.assertEqual((rec["ip"], rec["failedCount"], rec["active"], rec["stage"]), (VICTIM, 1, False, "counting"))
        self.assertGreaterEqual(qa.parse_ts(data["lastLoadedAt"]), first_loaded - timedelta(seconds=1))
        self.assertEqual(self.ban_record(server)["updatedAt"], rec["updatedAt"])

        for _ in range(4):
            _fail(server, 1)
        data = self.bans_api(admin)
        rec = data["records"][0]
        self.assertEqual((rec["failedCount"], rec["active"], rec["stage"]), (5, True, "ban_1m"))
        self.assertIsNotNone(rec["bannedUntil"])
        loaded_before_external = data["lastLoadedAt"]
        time.sleep(0.05)
        self.external_bans(server, [])
        cleared = self.wait_bans_api(admin, lambda d: d["records"] == [], timeout=4.0, what="external clear loaded")
        self.assertGreaterEqual(cleared["lastLoadedAt"], loaded_before_external)
        self.assertNotEqual(cleared["lastLoadedAt"], loaded_before_external, "lastLoadedAt must advance on hot reload")

        # No mutation API for bans: all write verbs are rejected without changing records.
        before = self.bans_api(admin)
        attempts = [
            ("POST", "/api/bans", {"records": []}),
            ("PUT", "/api/bans", {"records": []}),
            ("PATCH", "/api/bans", {"records": []}),
            ("DELETE", "/api/bans", None),
            ("POST", "/api/bans/127.0.0.1", {}),
            ("DELETE", "/api/bans/127.0.0.1", None),
            ("PUT", "/api/bans/127.0.0.1", {}),
        ]
        for method, path, payload in attempts:
            resp = admin.request(method, path, json_body=payload, csrf=True)
            self.assertIn(resp.status, (404, 405), f"{method} {path} must not be allowed, got {resp.status}: {resp.text()[:200]}")
            self.assertIn(resp.error_code(), ("NOT_FOUND", "METHOD_NOT_ALLOWED"))
        after = self.bans_api(admin)
        self.assertEqual(after["records"], before["records"], "rejected write verbs must not change ban records")

        anon = server.new_api(login=False)
        self.assert_error(anon.get("/api/bans"), 401, "UNAUTHENTICATED")