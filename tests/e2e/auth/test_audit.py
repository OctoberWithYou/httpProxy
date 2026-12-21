"""TC-B16 / TC-I01…TC-I06：认证审计联动、审计字段/持久化、查询过滤分页、写入时机、故障语义。

断言来源：docs/api-contract.md §4.10、docs/config.md §7.2、docs/requirements.md
R-31、R-97、R-118…R-123、R-119。管理会话来自 ::1，被审计的认证/封禁主体为 127.0.0.1。
"""
from __future__ import annotations

import json
import sys
import time
from datetime import timedelta, timezone
from pathlib import Path
from urllib.parse import quote

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402

VICTIM = "127.0.0.1"
ADMIN_HOST = "::1"


def _rec(ip: str, count: int, *, permanent: bool = False, banned_until: str | None = None) -> dict:
    return {"ip": ip, "failedCount": count, "permanent": permanent,
            "bannedUntil": banned_until, "updatedAt": qa.rfc3339()}


def _by_action(items: list[dict], action: str) -> list[dict]:
    return [it for it in items if it["action"] == action]


@runner.tag("auth", "audit", "p0")
class TCB16AuthAuditTest(qa.QaCase):
    """TC-B16：成功登录→错误登录→触发封禁→锁内被拒→登出 的审计联动（R-31）。"""

    TC_ID = "TC-B16"
    REQUIREMENTS = ("R-31",)

    def test_auth_event_sequence_and_no_duplicate_or_secret(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        wrong_pw_1 = "wrong-pass-normal-1"
        wrong_pw_5 = "wrong-pass-trigger-5"

        api_v = http_raw.AdminApi(server.admin_port, host=VICTIM)
        login_v = api_v.login_ok()  # success #1
        self.assertStatus(login_v, 200)
        failure1 = qa.login_raw(server, "admin", wrong_pw_1, host=VICTIM)
        body1 = self.assert_error(failure1, 401, "INVALID_CREDENTIALS")
        self.assertEqual(body1["failedCount"], 1)

        # Accelerate to the threshold: external count=4, then the next bad login is the 5th failure.
        self.external_bans(server, [_rec(VICTIM, 4)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 4 and r["active"] is False for r in d["records"]),
                           timeout=4.0, what="external count=4 loaded")
        failure5 = qa.login_raw(server, "admin", wrong_pw_5, host=VICTIM)
        body5 = self.assert_error(failure5, 429, "IP_BANNED")
        self.assertEqual(body5["ban"]["failedCount"], 5)
        self.assertIs(body5["ban"]["permanent"], False)
        locked_until = body5["ban"]["lockedUntil"]

        # Locked period: correct credentials rejected -> auth.login.blocked (denied), no extra failure.
        blocked_resp = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assert_error(blocked_resp, 429, "IP_BANNED")
        self.assertFalse(blocked_resp.set_cookie)
        # The banned IP's old session is invalidated.
        self.assert_error(api_v.get("/api/instances"), 401, "UNAUTHENTICATED")

        # External expiry, then a fresh successful login from the same IP (success #2) and logout.
        past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
        self.external_bans(server, [_rec(VICTIM, 5, banned_until=past)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
                           timeout=4.0, what="external expiry")
        api_v2 = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v2.login_ok()  # success #2
        logout = api_v2.request("POST", "/api/auth/logout", csrf=True)
        self.assertStatus(logout, 204, "logout")

        events = self.audit_since(admin, baseline)
        for ev in events:
            self.assert_audit_item_shape(ev)
            if ev["action"].startswith("auth."):
                self.assertEqual(ev["target"], "auth")
        ids = [ev["id"] for ev in events]
        self.assertEqual(len(ids), len(set(ids)), "audit ids must be unique")
        self.assertEqual(ids, sorted(ids, reverse=True), "audit list must be ordered newest first (id desc on stable data)")

        failures = _by_action(events, "auth.login.failure")
        self.assertEqual(len(failures), 2, f"exactly 2 failure events expected (normal + trigger), got {failures!r}")
        normal, trigger = failures[1], failures[0]  # list is newest first
        self.assertIs(normal["detail"].get("triggeredBan"), False)
        self.assertEqual(normal["detail"].get("failedCount"), 1, "normal failure detail.failedCount must equal the 401 body")
        self.assertIs(trigger["detail"].get("triggeredBan"), True)
        self.assertEqual(trigger["detail"].get("banStage"), "1m")
        self.assertEqual(trigger["detail"].get("failedCount"), 5, "trigger detail.failedCount must equal the 429 body")
        self.assertEqual(trigger["detail"].get("lockedUntil"), locked_until)
        self.assertEqual(normal["result"], "failure")
        self.assertEqual(trigger["result"], "failure")
        self.assertEqual(normal["sourceIp"], VICTIM)
        self.assertEqual(trigger["sourceIp"], VICTIM)

        blocked = _by_action(events, "auth.login.blocked")
        self.assertEqual(len(blocked), 1, f"exactly 1 blocked event expected, got {blocked!r}")
        self.assertEqual(blocked[0]["result"], "denied")
        self.assertEqual(blocked[0]["detail"].get("failedCount"), 5)
        self.assertIs(blocked[0]["detail"].get("permanent"), False)
        self.assertEqual(blocked[0]["detail"].get("lockedUntil"), locked_until)
        self.assertIsNotNone(blocked[0]["detail"].get("lockedUntil"))
        self.assertEqual(blocked[0]["actor"], "admin")
        self.assertEqual(blocked[0]["sourceIp"], VICTIM)

        successes = _by_action(events, "auth.login.success")
        self.assertEqual(len(successes), 2, f"exactly 2 success events expected, got {successes!r}")
        for ev in successes:
            self.assertEqual(ev["result"], "success")
            self.assertEqual(ev["actor"], "admin")
            self.assertEqual(ev["sourceIp"], VICTIM)
            self.assertIsInstance(ev["detail"], dict)
        logouts = _by_action(events, "auth.logout")
        self.assertEqual(len(logouts), 1)
        self.assertEqual(logouts[0]["result"], "success")
        self.assertEqual(logouts[0]["actor"], "admin")
        self.assertEqual(logouts[0]["sourceIp"], VICTIM)
        self.assertIsInstance(logouts[0]["detail"], dict)

        # The triggering failure must NOT also be recorded as blocked: ordering is success1 < failure1 < trigger < blocked < success2 < logout.
        ordered = sorted(events, key=lambda ev: ev["id"])
        def only(action: str, result: str | None = None) -> list[int]:
            return [ev["id"] for ev in ordered if ev["action"] == action and (result is None or ev["result"] == result)]
        self.assertEqual(len(only("auth.login.blocked")), 1)
        self.assertLess(only("auth.login.success")[0], only("auth.login.failure")[0])
        self.assertLess(only("auth.login.failure")[0], only("auth.login.failure")[1])
        self.assertLess(only("auth.login.failure")[1], only("auth.login.blocked")[0])
        self.assertLess(only("auth.login.blocked")[0], only("auth.login.success")[1])
        self.assertLess(only("auth.login.success")[1], only("auth.logout")[0])

        # ?action= filter must return the same two failure rows.
        listed = admin.audit(action="auth.login.failure", limit=500)
        self.assertEqual(len(listed), 2)
        self.assertEqual({it["detail"]["failedCount"] for it in listed}, {1, 5})

        blob = json.dumps(events, ensure_ascii=False)
        sid = api_v.cookie.split("=", 1)[1] if api_v.cookie else ""
        for secret in (qa.ADMIN_PASSWORD, wrong_pw_1, wrong_pw_5, sid, api_v2.csrf or "", api_v.csrf or ""):
            if secret:
                self.assertNotIn(secret, blob, "auth audit events must never contain passwords/session/csrf tokens")


@runner.tag("audit", "p0")
class TCI01AuditPersistenceTest(qa.QaCase):
    """TC-I01：审计字段/追加持久化、重启保持与只增不改、失败 actor 与保留期清理（R-118）。"""

    TC_ID = "TC-I01"
    REQUIREMENTS = ("R-118",)

    def test_audit_fields_append_only_persistence_and_restart(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        api_v = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v.login_ok()
        created = qa.create_instance(admin, "audit-persist", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)

        items = admin.audit(limit=500)
        self.assertGreaterEqual(len(items), 4, f"login success x2 + instance.create + config.update expected, got {items!r}")
        for it in items:
            self.assert_audit_item_shape(it)
        ids_desc = [it["id"] for it in items]
        self.assertEqual(len(ids_desc), len(set(ids_desc)), "audit ids must be unique integers")
        self.assertEqual(ids_desc, sorted(ids_desc, reverse=True), "audit list must be ordered by (ts, id) descending")
        by_asc = list(reversed(items))
        for prev, nxt in zip(by_asc, by_asc[1:]):
            self.assertLess(prev["id"], nxt["id"], "audit ids must be strictly increasing with time")
            self.assertLessEqual(prev["ts"], nxt["ts"], "audit ts must be non-decreasing in id order")
        login_events = _by_action(items, "auth.login.success")
        victim_ev = next(ev for ev in login_events if ev["sourceIp"] == VICTIM)
        self.assertEqual(victim_ev["actor"], "admin")
        self.assertEqual(victim_ev["target"], "auth")
        self.assertIsInstance(victim_ev["detail"], dict)
        self.assertTrue(_by_action(items, "instance.create"))
        self.assertTrue(_by_action(items, "config.update"))

        audit_file = server.path("audit", "audit.jsonl")
        self.assertTrue(audit_file.is_file(), f"audit storage must live at <dataDir>/audit/audit.jsonl ({audit_file})")
        lines = [json.loads(line) for line in audit_file.read_text(encoding="utf-8").splitlines() if line.strip()]
        self.assertEqual(len(lines), len(items), "audit.jsonl line count must equal the API event count")
        self.assertEqual([ev["id"] for ev in lines], sorted(ev["id"] for ev in lines), "audit.jsonl must be append-only in id order")
        self.assertEqual({ev["id"] for ev in lines}, {ev["id"] for ev in items})
        max_old = max(ev["id"] for ev in items)

        # Read-only API: write verbs are rejected and never change the record set.
        for method, path, payload in (("PUT", "/api/audit", {}), ("PATCH", "/api/audit", {}),
                                      ("DELETE", "/api/audit", None), ("DELETE", "/api/audit/1", None),
                                      ("POST", "/api/audit", {})):
            resp = admin.request(method, path, json_body=payload, csrf=True)
            self.assertIn(resp.status, (404, 405), f"{method} {path} must not mutate audit, got {resp.status}")
            self.assertIn(resp.error_code(), ("NOT_FOUND", "METHOD_NOT_ALLOWED"))
        after_reject = admin.audit(limit=500)
        self.assertEqual([ev["id"] for ev in after_reject], ids_desc, "rejected write verbs must not alter audit records")
        self.assertEqual(audit_file.read_text(encoding="utf-8").count("\n"), len(lines), "rejected write verbs must not touch audit.jsonl")

        # Restart: old events remain in the same order, new events append with larger id/ts.
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        after_restart = admin2.audit(limit=500)
        old_ids_in_order = [ev["id"] for ev in after_restart if ev["id"] <= max_old]
        # /api/audit is ordered newest-first: pre-restart ids must appear in descending order after restart too.
        self.assertEqual(old_ids_in_order, sorted(old_ids_in_order, reverse=True), "pre-restart audit order must be stable")
        self.assertEqual(set(old_ids_in_order), {ev["id"] for ev in items}, "all pre-restart audit events must still be queryable")
        new_after_restart = [ev for ev in after_restart if ev["id"] > max_old]
        self.assertTrue(new_after_restart, "new auth events after restart must append with larger ids")
        newest_old_ts = max(ev2["ts"] for ev2 in items)
        for ev in new_after_restart:
            self.assertGreaterEqual(ev["ts"], newest_old_ts, "post-restart events must not predate pre-restart events")
        self.assertStatus(admin2.patch("/api/config", json_body={"logLevel": "info"}), 200)
        newest = admin2.audit(action="config.update", limit=500)[0]
        self.assertGreater(newest["id"], max(ev["id"] for ev in after_restart if ev["id"] != newest["id"]),
                           "events after restart continue with larger ids (max(id)+1)")
        lines2 = [json.loads(line) for line in audit_file.read_text(encoding="utf-8").splitlines() if line.strip()]
        self.assertEqual(len(lines2), len(admin2.audit(limit=500)), "audit.jsonl keeps growing on restart")

    def test_failed_login_actor_is_sanitized_and_system_events_identity(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        dirty = "evil\u0007\u001buser"
        r1 = qa.login_raw(server, dirty, "wrong-pass-actor-1", host=VICTIM)
        self.assert_error(r1, 401, "INVALID_CREDENTIALS")
        long_name = "u" * 100
        r2 = qa.login_raw(server, long_name, "wrong-pass-actor-2", host=VICTIM)
        self.assert_error(r2, 401, "INVALID_CREDENTIALS")
        fails = self.audit_since(admin, baseline, action="auth.login.failure")
        self.assertEqual(len(fails), 2)
        actors = {ev["actor"] for ev in fails}
        self.assertIn("u" * 64, actors, f"submitted usernames longer than 64 must be truncated to 64: {actors!r}")
        sanitized = [a for a in actors if a != "u" * 64]
        self.assertEqual(len(sanitized), 1, f"control characters must be removed from actor: {actors!r}")
        self.assertEqual(sanitized[0], "eviluser", "control characters are stripped from the submitted username")
        for actor in actors:
            self.assertLessEqual(len(actor), 64)
            self.assertFalse(any(ord(ch) < 0x20 or ord(ch) == 0x7F for ch in actor), f"actor still has control chars: {actor!r}")
        blob = json.dumps(fails, ensure_ascii=False)
        self.assertNotIn("wrong-pass-actor-1", blob)
        self.assertNotIn("wrong-pass-actor-2", blob)
        self.assertNotIn(qa.ADMIN_PASSWORD, blob)

        # System event identity.
        self.external_bans(server, [_rec("203.0.113.9", 15, permanent=True, banned_until=None)])
        ev = self.wait_audit(admin, since_id=baseline, action="bans.reload", timeout=4.0, what="bans.reload audit")
        self.assertEqual(ev["actor"], "system")
        self.assertEqual(ev["sourceIp"], "system")
        self.assertEqual(ev["target"], "bans")

    def test_audit_retention_cleanup_removes_only_expired_events(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        self.assertStatus(admin.patch("/api/config", json_body={"auditRetentionDays": 1}), 200)
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        before_items = admin.audit(limit=500)
        max_old = max(ev["id"] for ev in before_items)
        server.stop_self(timeout=10.0)

        audit_file = server.path("audit", "audit.jsonl")
        now = qa.utcnow()
        old_event = {
            "id": max_old + 1, "ts": qa.rfc3339(now - timedelta(days=2)), "actor": "admin",
            "sourceIp": "127.0.0.1", "action": "config.update", "target": "config",
            "result": "success", "detail": {"changedFields": ["logLevel"], "logLevel": "trace", "synthetic": "expired"},
        }
        fresh_event = {
            "id": max_old + 2, "ts": qa.rfc3339(now - timedelta(minutes=5)), "actor": "admin",
            "sourceIp": "127.0.0.1", "action": "config.update", "target": "config",
            "result": "success", "detail": {"changedFields": ["logLevel"], "logLevel": "trace", "synthetic": "fresh"},
        }
        with open(audit_file, "a", encoding="utf-8") as fh:
            fh.write(json.dumps(old_event, ensure_ascii=False) + "\n")
            fh.write(json.dumps(fresh_event, ensure_ascii=False) + "\n")

        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-retention")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        # Wait briefly in case cleanup runs asynchronously right after startup.
        ok, _ = harness.poll_until(lambda: max_old + 1 not in {ev["id"] for ev in admin2.audit(limit=500)}, timeout=6.0, interval=0.2)
        self.assertTrue(ok, "expired audit event (ts < now - auditRetentionDays) must be removed at startup cleanup")
        items = admin2.audit(limit=500)
        ids = {ev["id"] for ev in items}
        self.assertNotIn(max_old + 1, ids, "expired synthetic event must be removed")
        self.assertIn(max_old + 2, ids, "fresh synthetic event must be preserved")
        for ev in before_items:
            self.assertIn(ev["id"], ids, f"recent audit event {ev['id']} must not be removed by retention cleanup")
        on_disk = [json.loads(line) for line in audit_file.read_text(encoding="utf-8").splitlines() if line.strip()]
        disk_ids = {ev["id"] for ev in on_disk}
        self.assertNotIn(max_old + 1, disk_ids, "audit.jsonl must be atomically rewritten without the expired event")
        self.assertIn(max_old + 2, disk_ids)
        self.assertEqual(len(on_disk), len(items), "file and API stay consistent after cleanup")
        # New events keep increasing ids (no rollback after cleanup).
        self.assertStatus(admin2.patch("/api/config", json_body={"logLevel": "info"}), 200)
        newest = admin2.audit(limit=500)[0]
        self.assertGreater(newest["id"], max(disk_ids))
        self.assertEqual(restarted.is_running(), True)


@runner.tag("audit", "auth", "p0")
class TCI02AuthAuditEventsTest(qa.QaCase):
    """TC-I02：认证类审计事件（1m/10m/permanent 档位、永久 blocked detail 与过滤查询）（R-119）。"""

    TC_ID = "TC-I02"
    REQUIREMENTS = ("R-119",)

    def test_auth_event_counts_and_action_filters(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        api_v = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v.login_ok()  # success #1
        body = self.assert_error(qa.login_raw(server, "admin", "wrong-pass-i02", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        self.external_bans(server, [_rec(VICTIM, 4)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 4 for r in d["records"]),
                           timeout=4.0, what="count 4 loaded")
        trigger_resp = qa.login_raw(server, "admin", "wrong-pass-i02-trigger", host=VICTIM)
        body5 = self.assert_error(trigger_resp, 429, "IP_BANNED")
        locked_until = body5["ban"]["lockedUntil"]
        self.assert_error(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 429, "IP_BANNED")
        past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
        self.external_bans(server, [_rec(VICTIM, 5, banned_until=past)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
                           timeout=4.0, what="expiry reloaded")
        api_v2 = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v2.login_ok()  # success #2
        self.assertStatus(api_v2.request("POST", "/api/auth/logout", csrf=True), 204)

        events = self.audit_since(admin, baseline)
        failures = _by_action(events, "auth.login.failure")
        blocked = _by_action(events, "auth.login.blocked")
        successes = _by_action(events, "auth.login.success")
        logouts = _by_action(events, "auth.logout")
        self.assertEqual(len(failures), 2)
        self.assertEqual(len(blocked), 1)
        self.assertEqual(len(successes), 2)
        self.assertEqual(len(logouts), 1)
        self.assertEqual(admin.audit(action="auth.login.failure", limit=500)[0]["detail"]["failedCount"], 5,
                         "action=auth.login.failure must be ordered newest first with the triggering failure on top")
        self.assertEqual(len(admin.audit(action="auth.login.failure", limit=500)), 2)
        self.assertEqual(len(admin.audit(action="auth.login.blocked", limit=500)), 1)
        all_success = admin.audit(action="auth.login.success", limit=500)
        self.assertEqual(len([ev for ev in all_success if ev["sourceIp"] == VICTIM]), 2,
                         "exactly two successful logins from the victim IP in this sequence")
        self.assertEqual(len(all_success), 3,
                         "global success count = 2 victim logins + 1 admin verification login from ::1")
        self.assertEqual(len(admin.audit(action="auth.logout", limit=500)), 1)
        self.assertEqual(len(admin.audit(result="denied", limit=500)), 1)
        self.assertIs(failures[0]["detail"].get("triggeredBan"), True)
        self.assertEqual(failures[0]["detail"].get("banStage"), "1m")
        self.assertEqual(failures[0]["detail"].get("lockedUntil"), locked_until)
        self.assertIs(failures[1]["detail"].get("triggeredBan"), False)
        self.assertEqual(blocked[0]["result"], "denied")
        self.assertEqual(blocked[0]["detail"].get("failedCount"), 5)
        self.assertIs(blocked[0]["detail"].get("permanent"), False)
        self.assertEqual(blocked[0]["detail"].get("lockedUntil"), locked_until)
        for ev in events:
            if ev["action"].startswith("auth."):
                self.assertEqual(ev["target"], "auth")
                self.assertEqual(ev["sourceIp"], VICTIM)
        blob = json.dumps(events, ensure_ascii=False)
        sid = api_v.cookie.split("=", 1)[1] if api_v.cookie else ""
        for secret in (qa.ADMIN_PASSWORD, "wrong-pass-i02", "wrong-pass-i02-trigger", sid, api_v.csrf or "", api_v2.csrf or ""):
            if secret:
                self.assertNotIn(secret, blob, "auth audit events must not contain password/cookie/session/csrf")

    def test_permanent_blocked_detail_and_10m_trigger_stage(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        # Permanent: external record -> blocked attempt -> permanent=true, lockedUntil=null.
        baseline = self.max_audit_id(admin)
        self.external_bans(server, [_rec(VICTIM, 15, permanent=True, banned_until=None)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is True for r in d["records"]),
                           timeout=4.0, what="permanent record loaded")
        resp = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        body = self.assert_error(resp, 429, "IP_BANNED")
        self.assertIs(body["ban"]["permanent"], True)
        ev = self.wait_audit(admin, since_id=baseline, action="auth.login.blocked", timeout=4.0, what="permanent blocked audit")
        self.assertEqual(ev["result"], "denied")
        self.assertIs(ev["detail"].get("permanent"), True)
        self.assertIsNone(ev["detail"].get("lockedUntil"), "permanent blocked detail lockedUntil must be null")
        self.assertEqual(ev["detail"].get("failedCount"), 15)
        self.assertEqual(self.audit_since(admin, baseline, action="auth.login.failure"), [])
        # Clear external state and go for the 10m stage: external count=9 -> next failure triggers 10m.
        self.external_bans(server, [_rec(VICTIM, 9)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["failedCount"] == 9 and r["active"] is False for r in d["records"]),
                           timeout=4.0, what="count 9 loaded")
        baseline2 = self.max_audit_id(admin)
        tenth = qa.login_raw(server, "admin", "wrong-pass-10m", host=VICTIM)
        ban = self.assert_error(tenth, 429, "IP_BANNED")["ban"]
        self.assertEqual(ban["failedCount"], 10)
        self.assertIs(ban["permanent"], False)
        self.assertIsNotNone(ban["lockedUntil"])
        fail_ev = self.wait_audit(admin, since_id=baseline2, action="auth.login.failure", timeout=4.0, what="10m trigger failure audit")
        self.assertIs(fail_ev["detail"].get("triggeredBan"), True)
        self.assertEqual(fail_ev["detail"].get("banStage"), "10m")
        self.assertEqual(fail_ev["detail"].get("failedCount"), 10)
        self.assertEqual(fail_ev["detail"].get("lockedUntil"), ban["lockedUntil"])
        self.assertEqual(self.audit_since(admin, baseline2, action="auth.login.blocked"), [],
                         "the triggering failure must not also be logged as blocked")
        locked_try = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assert_error(locked_try, 429, "IP_BANNED")
        blk = self.wait_audit(admin, since_id=baseline2, action="auth.login.blocked", timeout=4.0, what="10m blocked audit")
        self.assertEqual(blk["result"], "denied")
        self.assertIs(blk["detail"].get("permanent"), False)
        self.assertEqual(blk["detail"].get("lockedUntil"), ban["lockedUntil"])
        for ev2 in (fail_ev, blk):
            self.assertEqual(ev2["target"], "auth")
            self.assertEqual(ev2["sourceIp"], VICTIM)
        self.assertNotIn("wrong-pass-10m", json.dumps([fail_ev, blk], ensure_ascii=False))


@runner.tag("audit", "config", "p0")
class TCI03ConfigInstanceAuditTest(qa.QaCase):
    """TC-I03：配置与实例每类操作成功/失败审计、changedFields、错误码与无令牌/私钥（R-120、R-97）。"""

    TC_ID = "TC-I03"
    REQUIREMENTS = ("R-120", "R-97")

    def test_config_and_instance_operations_emit_exactly_one_success_event_each(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "audit-inst", p, t, 9)
        self.assertStatus(created, 201)
        inst = created.json()
        iid = inst["id"]
        old_token = inst["tunnelToken"]
        self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"name": "audit-inst-2", "compressionLevel": 22}), 200)
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        rotated = admin.post(f"/api/instances/{iid}/token/rotate")
        self.assertStatus(rotated, 200)
        new_token = rotated.json()["tunnelToken"]
        self.assertNotEqual(new_token, old_token)
        self.assertStatus(admin.delete(f"/api/instances/{iid}"), 204)

        events = self.audit_since(admin, baseline)
        for ev in events:
            self.assert_audit_item_shape(ev)
            self.assertEqual(ev["result"], "success")
            self.assertEqual(ev["actor"], "admin")
            self.assertEqual(ev["sourceIp"], ADMIN_HOST)
        for action in ("config.update", "instance.create", "instance.update", "instance.start",
                       "instance.stop", "instance.token.rotate", "instance.delete"):
            matching = _by_action(events, action)
            self.assertEqual(len(matching), 1, f"expected exactly one {action} event, got {matching!r}")
        cfg_ev = _by_action(events, "config.update")[0]
        self.assertEqual(cfg_ev["target"], "config")
        self.assertIn("logLevel", cfg_ev["detail"].get("changedFields", []))
        self.assertEqual(cfg_ev["detail"].get("logLevel"), "debug")
        target = f"instance:{iid}"
        for action in ("instance.create", "instance.update", "instance.start", "instance.stop",
                       "instance.token.rotate", "instance.delete"):
            ev = _by_action(events, action)[0]
            self.assertEqual(ev["target"], target, f"{action} target must be instance:<id>")
        create_det = _by_action(events, "instance.create")[0]["detail"]
        self.assertEqual(create_det.get("name"), "audit-inst")
        self.assertEqual(create_det.get("proxyPort"), p)
        self.assertEqual(create_det.get("tunnelPort"), t)
        upd_det = _by_action(events, "instance.update")[0]["detail"]
        self.assertTrue({"name", "compressionLevel"} <= set(upd_det.get("changedFields", [])),
                        f"changedFields must include both actually changed fields: {upd_det!r}")
        self.assertEqual(_by_action(events, "instance.start")[0]["detail"].get("name"), "audit-inst-2")
        self.assertEqual(_by_action(events, "instance.stop")[0]["detail"].get("name"), "audit-inst-2")
        rotate_ev = _by_action(events, "instance.token.rotate")[0]
        self.assertIs(rotate_ev["detail"].get("rotated"), True)
        self.assertEqual(_by_action(events, "instance.delete")[0]["detail"].get("name"), "audit-inst-2")

        blob = json.dumps(events, ensure_ascii=False)
        for secret in (old_token, new_token, qa.ADMIN_PASSWORD, "PRIVATE KEY"):
            self.assertNotIn(secret, blob, "audit detail must never contain full tunnel tokens, passwords or private keys")
        # After delete, the deleted instance's audit history is still queryable by q=<id>.
        history = admin.audit(q=iid, limit=500)
        self.assertGreaterEqual(len(history), 6)
        self.assertTrue(all(iid in json.dumps(ev, ensure_ascii=False) for ev in history))

    def test_failed_start_is_audited_with_error_code_and_success_after_release(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "audit-fail-start", p, t, 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        baseline = self.max_audit_id(admin)
        blocker = qa.occupy_port(t)
        try:
            resp = admin.post(f"/api/instances/{iid}/start")
            self.assert_error(resp, 409, "PORT_IN_USE")
            details = resp.json()["error"].get("details")
            self.assertTrue(isinstance(details, list) and details, f"PORT_IN_USE must carry details[]: {resp.text()[:300]}")
            detail_inst = self.get_instance(admin, iid)
            self.assertEqual(detail_inst["status"]["state"], "stopped")
            self.assertEqual(detail_inst["desiredState"], "stopped")
            self.assertTrue(detail_inst["status"]["lastError"], "failed start must set lastError")
            ev = admin.audit(action="instance.start", limit=500)[0]
            self.assertEqual(ev["target"], f"instance:{iid}")
            self.assertEqual(ev["actor"], "admin")
            self.assertEqual(ev["sourceIp"], ADMIN_HOST)
            self.assertEqual(ev["result"], "failure")
            self.assertEqual(ev["detail"].get("errorCode"), "PORT_IN_USE")
            reason = ev["detail"].get("reason") or ev["detail"].get("message") or ev["detail"].get("error")
            self.assertTrue(isinstance(reason, str) and reason, f"failure detail must include a readable reason: {ev['detail']!r}")
            serialized = json.dumps(ev, ensure_ascii=False)
            for forbidden in ("panicked at", ".rs:", "Traceback", "RUST_BACKTRACE", "PRIVATE KEY", qa.ADMIN_PASSWORD):
                self.assertNotIn(forbidden, serialized)
            self.assertGreater(ev["id"], baseline)
            self.assertEqual(len(admin.audit(action="instance.start", limit=500)), 1)
        finally:
            qa.release_socket(blocker)
        retry = admin.post(f"/api/instances/{iid}/start")
        self.assertStatus(retry, 200, "start must succeed after the occupying socket is released")
        newest = admin.audit(action="instance.start", limit=500)
        self.assertEqual(len(newest), 2)
        self.assertEqual(newest[0]["result"], "success")
        self.assertEqual(newest[0]["detail"].get("name"), "audit-fail-start")

    def test_patch_token_emits_update_and_rotate_audits_without_plaintext(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        created = qa.create_instance(admin, "audit-token-patch", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        inst = created.json()
        iid = inst["id"]
        old_token = inst["tunnelToken"]
        new_token = qa.secrets.token_urlsafe(32)
        self.assertEqual(len(new_token), 43)
        baseline = self.max_audit_id(admin)
        resp = admin.patch(f"/api/instances/{iid}", json_body={"tunnelToken": new_token})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["tunnelToken"], new_token)
        events = self.audit_since(admin, baseline)
        updates = _by_action(events, "instance.update")
        rotates = _by_action(events, "instance.token.rotate")
        self.assertEqual(len(updates), 1, f"PATCH token must emit one instance.update: {events!r}")
        self.assertEqual(len(rotates), 1, f"PATCH token must emit one instance.token.rotate: {events!r}")
        self.assertEqual(updates[0]["target"], f"instance:{iid}")
        self.assertEqual(rotates[0]["target"], f"instance:{iid}")
        self.assertIn("tunnelToken", updates[0]["detail"].get("changedFields", []))
        self.assertIn(updates[0]["detail"].get("tunnelToken"), ("changed",), "tunnelToken value in audit must be redacted to 'changed'")
        self.assertIs(rotates[0]["detail"].get("rotated"), True)
        blob = json.dumps(events, ensure_ascii=False)
        self.assertNotIn(old_token, blob)
        self.assertNotIn(new_token, blob)


@runner.tag("audit", "ban", "p1")
class TCI04BansReloadAuditTest(qa.QaCase):
    """TC-I04：bans.json 外部热加载审计 success/failure，自身写入不产生 bans.reload（R-121）。"""

    TC_ID = "TC-I04"
    REQUIREMENTS = ("R-121",)

    def test_reload_events_only_for_external_edits_and_detail_is_safe(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)

        self.external_bans(server, [_rec("203.0.113.5", 15, permanent=True, banned_until=None)])
        first = self.wait_audit(admin, since_id=baseline, action="bans.reload", timeout=4.0, what="success reload audit")
        self.assert_audit_item_shape(first)
        self.assertEqual(first["actor"], "system")
        self.assertEqual(first["sourceIp"], "system")
        self.assertEqual(first["target"], "bans")
        self.assertEqual(first["result"], "success")
        self.assertGreaterEqual(first["detail"].get("recordCount"), 1)
        self.assertTrue(isinstance(first["detail"], dict))

        harness.write_raw(server.path("bans.json"), b"{ definitely-not-json")
        failures = self.wait_audit_count(
            admin, 1, since_id=baseline, action="bans.reload", predicate=lambda ev: ev["result"] == "failure",
            timeout=4.0, what="failure reload audit for invalid JSON",
        )
        self.assertEqual(failures[0]["result"], "failure")
        self.assertEqual(failures[0]["actor"], "system")
        self.assertEqual(failures[0]["sourceIp"], "system")
        self.assertEqual(failures[0]["target"], "bans")
        self.assertTrue(isinstance(failures[0]["detail"].get("reason"), str) and failures[0]["detail"]["reason"])

        # Restore a valid file: new success reload.
        self.external_bans(server, [])
        success_events = self.wait_audit_count(
            admin, 2, since_id=baseline, action="bans.reload", predicate=lambda ev: ev["result"] == "success",
            timeout=4.0, what="second success reload audit",
        )
        self.assertGreaterEqual(len(success_events), 2)
        for ev in admin.audit(action="bans.reload", limit=500):
            self.assertNotIn(qa.ADMIN_PASSWORD, json.dumps(ev, ensure_ascii=False))
            self.assertNotIn("definitely-not-json", json.dumps(ev, ensure_ascii=False),
                             "failure detail must not echo the raw corrupt file content")

        # Self-driven login flow: failures -> ban trigger -> success clear; no new bans.reload events.
        for _ in range(4):
            self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401)
        self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 429, "5th failure triggers ban")
        # Locked period attempt + operator external expiry (this external edit is the only new reload).
        self.assert_error(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 429, "IP_BANNED")
        reloads_before_self = self.audit_since(admin, baseline, action="bans.reload")
        self.assertEqual(len(reloads_before_self), 3, f"exactly 3 external-edit reload events expected, got {reloads_before_self!r}")
        past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
        self.external_bans(server, [_rec(VICTIM, 5, banned_until=past)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
                           timeout=4.0, what="external expiry")
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 200, "success clears after expiry")
        self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401)
        reloads = self.audit_since(admin, baseline, action="bans.reload")
        self.assertEqual(len(reloads), 4, f"only the 4 external edits may produce bans.reload, got {len(reloads)} events")
        self.assertTrue(all(ev["actor"] == "system" for ev in reloads))
        self.assertEqual(sum(1 for ev in reloads if ev["result"] == "failure"), 1)
        self.assertEqual(sum(1 for ev in reloads if ev["result"] == "success"), 3)
        # The successful login/failure writes themselves never produced reload events.
        self.assertEqual(len(admin.audit(action="auth.login.failure", limit=500)), 6)
        self.assertEqual(len(admin.audit(action="auth.login.success", limit=500)), 2)


@runner.tag("audit", "p1")
class TCI05AuditQueryTest(qa.QaCase):
    """TC-I05：审计查询分页 limit/cursor 不重不漏、action/result/q/from/to 过滤与 422（R-122）。"""

    TC_ID = "TC-I05"
    REQUIREMENTS = ("R-122",)

    def _raw_page(self, admin: http_raw.AdminApi, query: str) -> tuple[http_raw.HttpResponse, dict | None]:
        resp = admin.get("/api/audit" + (("?" + query) if query else ""))
        data = resp.json() if resp.status == 200 else None
        return resp, data

    def test_pagination_filters_validation_and_default_limit(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        # Generate > 100 audit events (default limit is 100, max 500). Starting from the default 100, alternate 101/102
        # so that every PATCH is an actual change and emits a config.update event.
        for idx in range(105):
            value = 101 + (idx % 2)
            self.assertStatus(admin.patch("/api/config", json_body={"metricsStoreTopIps": value}), 200)
        api_v = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v.login_ok()
        self.assert_error(qa.login_raw(server, "admin", "wrong-pass-query", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        created = qa.create_instance(admin, "audit-query-inst", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        self.assertStatus(admin.delete(f"/api/instances/{iid}"), 204)
        # Denied event via an external permanent record.
        self.external_bans(server, [_rec(VICTIM, 15, permanent=True, banned_until=None)])
        self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is True for r in d["records"]),
                           timeout=4.0, what="permanent record loaded")
        self.assert_error(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 429, "IP_BANNED")

        all_items = admin.audit(limit=500)
        self.assertGreaterEqual(len(all_items), 114, f"expected >=114 audit events, got {len(all_items)}")
        all_ids = [ev["id"] for ev in all_items]

        # Default limit = 100; explicit limit=500 returns everything.
        # from/to are closed intervals (api-contract §1.4/§4.10): [ts, ts] must include the event at ts.
        boundary_ts = all_items[0]["ts"]
        resp_boundary, page_boundary = self._raw_page(
            admin, f"from={quote(boundary_ts, safe='')}&to={quote(boundary_ts, safe='')}&limit=500")
        self.assertStatus(resp_boundary, 200)
        self.assertIn(all_ids[0], [ev["id"] for ev in page_boundary["items"]],
                      "from/to are closed intervals: [ts, ts] must include the audit event whose ts equals the bound")

        resp_default, page_default = self._raw_page(admin, "")
        self.assertStatus(resp_default, 200)
        self.assertEqual(len(page_default["items"]), 100, "default limit for /api/audit is 100")
        self.assertIsNotNone(page_default["nextCursor"], "with >100 events the default page must carry nextCursor")
        self.assertEqual([ev["id"] for ev in page_default["items"]], all_ids[:100])
        resp_max, page_max = self._raw_page(admin, "limit=500")
        self.assertStatus(resp_max, 200)
        self.assertEqual(len(page_max["items"]), len(all_items))
        self.assertIsNone(page_max["nextCursor"])

        # limit=2 pagination until nextCursor=null: no duplicates, union == all, strictly ordered.
        collected: list[dict] = []
        cursor: str | None = None
        pages = 0
        while True:
            pages += 1
            self.assertLess(pages, 120, "pagination did not terminate")
            qs = "limit=2" + (f"&cursor={quote(cursor, safe='')}" if cursor else "")
            resp, page = self._raw_page(admin, qs)
            self.assertStatus(resp, 200, f"GET /api/audit?{qs}")
            self.assertLessEqual(len(page["items"]), 2)
            self.assertTrue(page["items"], "non-terminal pages must not be empty")
            collected.extend(page["items"])
            cursor = page.get("nextCursor")
            if cursor is None:
                break
        self.assertEqual(len(collected), len(all_items), "paginated union must cover every event exactly once")
        self.assertEqual(len({ev["id"] for ev in collected}), len(collected), "pages must not repeat events")
        self.assertEqual([ev["id"] for ev in collected], all_ids, "page order must match the full descending order")
        self.assertEqual(collected, all_items)

        # Filters: action / result / q / from / to.
        only_fail, _ = self._raw_page(admin, "action=auth.login.failure&limit=500")
        self.assertStatus(only_fail, 200)
        data = only_fail.json()
        self.assertEqual({ev["action"] for ev in data["items"]}, {"auth.login.failure"})
        self.assertEqual([ev["id"] for ev in data["items"]], [ev["id"] for ev in all_items if ev["action"] == "auth.login.failure"])

        denied_resp, _ = self._raw_page(admin, "result=denied&limit=500")
        self.assertStatus(denied_resp, 200)
        denied = denied_resp.json()["items"]
        self.assertTrue(denied, "at least one denied event expected")
        self.assertTrue(all(ev["result"] == "denied" and ev["action"] == "auth.login.blocked" for ev in denied))

        q_resp, _ = self._raw_page(admin, f"q={quote(iid, safe='')}&limit=500")
        self.assertStatus(q_resp, 200)
        q_items = q_resp.json()["items"]
        # create + start + stop + delete = 4 instance-scoped events carrying the instance id.
        self.assertGreaterEqual(len(q_items), 4)
        expected_q = [ev for ev in all_items if any(
            iid.lower() in str(ev.get(key, "")).lower() for key in ("action", "target", "actor")
        ) or iid.lower() in json.dumps(ev["detail"], ensure_ascii=False).lower()]
        self.assertEqual([ev["id"] for ev in q_items], [ev["id"] for ev in expected_q], "q must match action/target/actor/detail serialization")
        self.assertTrue(all("instance" in ev["action"] for ev in q_items))
        q_upper, _ = self._raw_page(admin, f"q={quote(iid.upper(), safe='')}&limit=500")
        self.assertStatus(q_upper, 200)
        self.assertEqual([ev["id"] for ev in q_upper.json()["items"]], [ev["id"] for ev in q_items], "q must be case-insensitive")
        q_detail, _ = self._raw_page(admin, "q=METRICSSTORETOPIPS&limit=500")
        self.assertStatus(q_detail, 200)
        self.assertGreaterEqual(len(q_detail.json()["items"]), 105, "q must match JSON text of detail (case-insensitive)")

        now = qa.utcnow()
        window_from, window_to = quote(qa.rfc3339(now - timedelta(minutes=10)), safe=""), quote(qa.rfc3339(now + timedelta(minutes=10)), safe="")
        win_resp, _ = self._raw_page(admin, f"from={window_from}&to={window_to}&limit=500")
        self.assertStatus(win_resp, 200)
        self.assertEqual(len(win_resp.json()["items"]), len(all_items), "from/to covering now must include all freshly generated events")
        future_from = quote(qa.rfc3339(now + timedelta(hours=1)), safe="")
        empty_resp, _ = self._raw_page(admin, f"from={future_from}&limit=500")
        self.assertStatus(empty_resp, 200)
        self.assertEqual(empty_resp.json()["items"], [])
        past_to = quote(qa.rfc3339(now - timedelta(hours=1)), safe="")
        empty_to, _ = self._raw_page(admin, f"to={past_to}&limit=500")
        self.assertStatus(empty_to, 200)
        self.assertEqual(empty_to.json()["items"], [])
        offset_from = quote((now - timedelta(minutes=10)).astimezone(timezone_plus8()).isoformat(timespec="milliseconds"), safe="")
        offset_resp, _ = self._raw_page(admin, f"from={offset_from}&limit=500")
        self.assertStatus(offset_resp, 200, "from/to accept RFC3339 with numeric offset")
        self.assertEqual(len(offset_resp.json()["items"]), len(all_items))

        # Invalid queries -> 422 with details[].field.
        invalid = [
            ("limit=0", "limit"), ("limit=501", "limit"), ("limit=abc", "limit"),
            ("result=bogus", "result"), ("from=notatime", "from"), ("to=notatime", "to"),
            ("action=not.a.real.action", "action"), ("cursor=@@@not-a-cursor@@@", "cursor"),
        ]
        for qs, field in invalid:
            resp, _ = self._raw_page(admin, qs)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(field, fields, f"query ?{qs} must report details[].field={field!r}, got {fields!r}")

        # Unknown query parameters are ignored; unauthenticated -> 401.
        unknown, _ = self._raw_page(admin, "foo=bar&limit=5")
        self.assertStatus(unknown, 200)
        self.assertEqual(len(unknown.json()["items"]), 5)
        anon = server.new_api(login=False)
        self.assert_error(anon.get("/api/audit?limit=2"), 401, "UNAUTHENTICATED")


def timezone_plus8():
    return timezone(timedelta(hours=8))


@runner.tag("audit", "resilience", "p0")
class TCI06AuditTimingAndFailureTest(qa.QaCase):
    """TC-I06：响应前即可查到审计、20 个混合操作重启后不丢不乱、审计写失败返回 500（R-123）。"""

    TC_ID = "TC-I06"
    REQUIREMENTS = ("R-123",)

    def test_every_successful_operation_is_auditable_immediately_after_response(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        last_id = self.max_audit_id(admin)

        def newest(action: str, since: int) -> dict:
            items = self.audit_since(admin, since, action=action)
            self.assertTrue(items, f"no {action} audit event immediately after a successful operation")
            return max(items, key=lambda ev: ev["id"])

        r = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(r, 200)
        ev = newest("auth.login.success", last_id)
        self.assertEqual(ev["sourceIp"], VICTIM)
        self.assertGreater(ev["id"], last_id)
        last_id = ev["id"]

        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        ev = newest("config.update", last_id)
        self.assertEqual(ev["detail"].get("logLevel"), "debug")
        self.assertGreater(ev["id"], last_id)
        last_id = ev["id"]

        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "timing-inst", p, t, 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        ev = newest("instance.create", last_id)
        self.assertEqual(ev["target"], f"instance:{iid}")
        self.assertEqual(ev["detail"].get("name"), "timing-inst")
        last_id = ev["id"]

        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        ev = newest("instance.start", last_id)
        self.assertEqual(ev["result"], "success")
        self.assertEqual(ev["detail"].get("name"), "timing-inst")
        last_id = ev["id"]

        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        ev = newest("instance.stop", last_id)
        self.assertEqual(ev["result"], "success")
        last_id = ev["id"]

        self.assertStatus(admin.post(f"/api/instances/{iid}/token/rotate"), 200)
        ev = newest("instance.token.rotate", last_id)
        self.assertIs(ev["detail"].get("rotated"), True)
        last_id = ev["id"]

        self.assertStatus(admin.delete(f"/api/instances/{iid}"), 204)
        ev = newest("instance.delete", last_id)
        self.assertEqual(ev["target"], f"instance:{iid}")
        last_id = ev["id"]

    def test_twenty_mixed_operations_survive_restart_without_loss_or_reorder(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        for i in range(10):
            self.assertStatus(admin.patch("/api/config", json_body={"metricsStoreTopIps": 101 + i}), 200)
        created = qa.create_instance(admin, "twenty-ops", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        for level in (13, 14, 15, 16, 17):
            self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"compressionLevel": level}), 200)
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        self.assertStatus(admin.post(f"/api/instances/{iid}/token/rotate"), 200)
        self.assertStatus(admin.delete(f"/api/instances/{iid}"), 204)

        events = self.audit_since(admin, baseline)
        self.assertEqual(len(events), 20, f"20 operations must yield exactly 20 audit events, got {len(events)}: {[e['action'] for e in events]}")
        ordered = sorted(events, key=lambda ev: ev["id"])
        for prev, nxt in zip(ordered, ordered[1:]):
            self.assertLess(prev["id"], nxt["id"], "audit ids must be strictly increasing in operation order")
            self.assertLessEqual(prev["ts"], nxt["ts"], "audit ts must be non-decreasing in operation order")
        expected_actions = (["config.update"] * 10 + ["instance.create"] + ["instance.update"] * 5
                            + ["instance.start", "instance.stop", "instance.token.rotate", "instance.delete"])
        self.assertEqual([ev["action"] for ev in ordered], expected_actions,
                         "audit events must appear in the exact operation order without loss or reordering")
        old_ids = [ev["id"] for ev in ordered]
        old_max = max(old_ids)

        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted, host=ADMIN_HOST)
        after = admin2.audit(limit=500)
        after_ids = [ev["id"] for ev in after]
        by_id_asc = sorted(after, key=lambda ev: ev["id"])
        descending_prefix = [i for i in after_ids if i <= old_max]
        self.assertEqual(descending_prefix, sorted(descending_prefix, reverse=True),
                         "pre-restart events must retain their (newest-first) order after restart")
        surviving = [ev for ev in sorted(after, key=lambda e: e["id"]) if ev["id"] in set(old_ids)]
        self.assertEqual(len(surviving), 20, "all 20 events must survive the restart")
        self.assertEqual([ev["action"] for ev in surviving], expected_actions, "event order/content must be stable across restart")
        self.assertTrue(any(i > old_max for i in after_ids), "post-restart login must append with a larger id")
        self.assertStatus(admin2.patch("/api/config", json_body={"metricsStoreTopIps": 500}), 200)
        newest = admin2.audit(limit=500)[0]
        self.assertEqual(newest["action"], "config.update")
        self.assertGreater(newest["id"], max(after_ids))

    def test_audit_storage_failure_returns_500_and_never_claims_success(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        audit_file = server.path("audit", "audit.jsonl")
        self.assertTrue(audit_file.is_file(), "audit.jsonl must exist after the admin login")
        # Runtime write-failure injection: the server keeps a persistent append handle, so a post-open ACL
        # deny is ineffective on Windows.  An exclusive byte-range lock over [EOF, EOF+1MiB) makes the next
        # append fail with ERROR_LOCK_VIOLATION (33) through the existing handle (mandatory Windows locks).
        lock = qa.FileRangeLock(audit_file).acquire()
        self.addCleanup(lock.release)
        try:
            # Login must not return 200 and must not issue a session cookie when audit persistence fails.
            login_fail = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
            self.assertStatus(login_fail, 500, "login with failing audit storage must return 500")
            body = self.assert_error(login_fail, 500, "INTERNAL_ERROR")
            self.assertFalse(login_fail.set_cookie, "500 login must never issue a Set-Cookie")
            self.assertNotIn("user", body)
            self.assertNotIn("csrfToken", body)
            login_text = login_fail.text()
            self.assertNotIn(qa.ADMIN_PASSWORD, login_text)

            # Config change must not return 2xx when its audit event cannot be persisted.
            cfg_fail = admin.patch("/api/config", json_body={"logLevel": "debug"})
            self.assertStatus(cfg_fail, 500, "config PATCH with failing audit storage must return 500")
            self.assert_error(cfg_fail, 500, "INTERNAL_ERROR")

            # Instance create must not return 2xx either.
            inst_fail = qa.create_instance(admin, "audit-fail-inst", self.ports.lease(), self.ports.lease(), 9)
            self.assertStatus(inst_fail, 500, "instance create with failing audit storage must return 500")
            self.assert_error(inst_fail, 500, "INTERNAL_ERROR")

            for resp in (login_fail, cfg_fail, inst_fail):
                text = resp.text()
                for forbidden in ("panicked at", ".rs:", "Traceback", "RUST_BACKTRACE", "PRIVATE KEY", str(server.data_dir)):
                    self.assertNotIn(forbidden, text, f"500 body must not leak internals ({forbidden!r})")
            # Process stays alive and read APIs still work.
            self.assertTrue(server.is_running())
            self.assertStatus(server.health(), 200)
            self.assertStatus(admin.get("/api/instances"), 200)
        finally:
            lock.release()

        # After restoring write access, operations succeed again and are audited; a log records the audit failure.
        ok_login = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        self.assertStatus(ok_login, 200, "login works again after restoring audit storage")
        self.assertTrue(ok_login.set_cookie)
        before_restore = self.max_audit_id(admin)
        # The failed PATCH may or may not have been applied in memory (not rolled back per architecture §6.5);
        # pick a level that is guaranteed to be an actual change so the success is audited.
        current_level = admin.get("/api/config").json()["values"]["logLevel"]
        new_level = "info" if current_level == "debug" else "debug"
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": new_level}), 200, "config PATCH works after restore")
        created = qa.create_instance(admin, "audit-restored-inst", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201, "instance create works after restore")
        self.assertTrue(self.audit_since(admin, before_restore, action="config.update"), "config.update must be audited after restore")
        self.assertTrue(self.audit_since(admin, before_restore, action="instance.create"), "instance.create must be audited after restore")
        logs = self.wait_logs(
            admin, lambda items: any(it["level"] in ("warn", "error") and ("audit" in it["message"].lower() or "审计" in it["message"]) for it in items),
            timeout=3.5, what="warn/error log entry for audit persistence failure",
        )
        self.assertTrue(any(it["level"] in ("warn", "error") for it in logs))
        self.assertNotIn(str(server.data_dir), json.dumps([it["message"] for it in logs[:50]], ensure_ascii=False),
                         "audit failure log should not dump internal paths")