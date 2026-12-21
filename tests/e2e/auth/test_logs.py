"""TC-H01…TC-H04：日志持久化/格式、查询 API、级别热生效、关键事件与访问日志（R-113…R-117）。

断言来源：docs/api-contract.md §4.9、docs/config.md §7.1、docs/requirements.md R-113/R-114/R-116/R-117。
"""
from __future__ import annotations

import json
import os
import re
import sys
import time
from datetime import timedelta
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
LEVEL_ORDER = {"trace": 0, "debug": 1, "info": 2, "warn": 3, "error": 4}


def _log_page(admin: http_raw.AdminApi, query: str = ""):
    return admin.get("/api/logs" + (("?" + query) if query else ""))


def _item_key(item: dict) -> str:
    return json.dumps(item, ensure_ascii=False, sort_keys=True)


def _log_text(it: dict) -> str:
    """Text view of one /api/logs item: readable ``message`` + structured top-level fields.

    Final RC (F-122-01, SE t131): non-access structured fields (``version``/``data_dir``/
    ``static_dir``/``admin_bind``/``admin_port``/``local_addr``/``configured_cert``/
    ``configured_key``/``remote_ip``/``connected_clients``/``port``/``record_count``/``reason``)
    are carried as top-level fields of the /api/logs item and the JSONL line, with the same names
    and values as the stdout ``message key=value ...`` suffix; ``message`` stays the human-readable
    text only (e.g. ``httpx-server 启动``).  AC-113.1 (startup log "含版本/数据目录/管理入口信息")
    is therefore evaluated on the whole entry, exactly like the stdout line the three channels
    mirror.  Tests that need a stricter field-level pin assert on the structured keys directly.
    """
    parts = [str(it.get("message", ""))]
    for key, value in it.items():
        if key in ("ts", "level", "module", "message") or value is None or isinstance(value, (dict, list)):
            continue
        parts.append(f"{key}={value}")
    return " ".join(parts)


@runner.tag("logs", "p0")
class TCH01LogPersistenceTest(qa.QaCase):
    """TC-H01：启动日志、字段/倒序、事件 ≤2s 可见、重启保留、级别、轮转与持久化失败（R-113）。"""

    TC_ID = "TC-H01"
    REQUIREMENTS = ("R-113",)

    def test_startup_logs_fields_file_and_order_after_fresh_start(self):
        server = self.start_api_server()
        admin = self.admin(server)
        health = server.health()
        self.assertStatus(health, 200)
        version = health.json().get("version")
        self.assertTrue(isinstance(version, str) and version, "health must expose a non-empty version")

        items = self.logs_all(admin)
        self.assertGreaterEqual(len(items), 1, "fresh startup must expose at least one log entry")
        for item in items:
            self.assert_log_item_shape(item)
            self.assertNotIn(qa.ADMIN_PASSWORD, item["message"], "logs must never contain the admin password")
        info_items = [it for it in items if it["level"] == "info"]
        self.assertTrue(info_items, "at least one info-level log entry must exist after startup")
        startup = [it for it in info_items if it["module"] == "startup" or any(k in it["message"].lower() for k in ("start", "listen", "启动", "监听"))]
        self.assertTrue(startup, f"startup log entry expected (module=startup or start/listen semantics), got {[(i['module'], i['message'][:60]) for i in items[:8]]!r}")
        joined = "\n".join(_log_text(it) for it in items)
        self.assertIn(version, joined, "startup log must mention the server version")
        self.assertTrue(str(server.admin_port) in joined or "admin" in joined.lower() or "管理" in joined,
                        "startup log should mention the admin endpoint/port information")
        # AC-113.1 field-level pin (final RC): module=startup entries expose version/data dir/admin
        # endpoint info as structured fields; the ready entry carries all of them at once.
        versioned = [it for it in startup if it["module"] == "startup" and it.get("version") == version]
        self.assertTrue(versioned, f"startup entries must carry version={version!r} as a structured field: {startup[:6]!r}")
        ready = [it for it in versioned if "就绪" in it["message"]]
        self.assertTrue(ready, f"ready startup entry must carry version={version!r}: {versioned[:6]!r}")
        ready_item = ready[0]
        self.assertIsInstance(ready_item.get("admin_bind"), str, f"ready log must carry admin_bind: {ready_item!r}")
        self.assertTrue(ready_item["admin_bind"], f"ready log admin_bind must be non-empty: {ready_item!r}")
        self.assertEqual(ready_item.get("admin_port"), server.admin_port, f"ready log must carry the effective admin_port: {ready_item!r}")
        self.assertEqual(ready_item.get("local_addr"), f"{ready_item['admin_bind']}:{server.admin_port}",
                         f"ready log must carry the actual local_addr: {ready_item!r}")
        self.assertEqual(os.path.normcase(os.path.realpath(str(ready_item.get("data_dir")))),
                         os.path.normcase(os.path.realpath(str(server.data_dir))),
                         f"ready log must carry the actual data_dir: {ready_item!r}")
        if server.static_dir is not None:
            self.assertEqual(os.path.normcase(os.path.realpath(str(ready_item.get("static_dir")))),
                             os.path.normcase(os.path.realpath(str(server.static_dir))),
                             f"ready log must carry the actual static_dir: {ready_item!r}")
        else:
            self.assertTrue(ready_item.get("static_dir"), f"ready log must carry static_dir: {ready_item!r}")

        # Ordering: newest first (ts non-increasing; same-ms entries keep reverse write order by construction of the API).
        for prev, nxt in zip(items, items[1:]):
            self.assertGreaterEqual(prev["ts"], nxt["ts"], "logs must be ordered newest first (ts descending)")

        log_file = server.path("logs", "server.log")
        self.assertTrue(log_file.is_file(), f"log file must exist at <dataDir>/logs/server.log ({log_file})")
        raw_lines = [ln for ln in log_file.read_text(encoding="utf-8").splitlines() if ln.strip()]
        self.assertGreaterEqual(len(raw_lines), 1)
        parsed = [json.loads(ln) for ln in raw_lines]
        for entry in parsed:
            for key in ("ts", "level", "module", "message"):
                self.assertIn(key, entry, f"server.log line must be JSONL with {key!r}: {entry!r}")
            self.assert_rfc3339(entry["ts"], "server.log ts")
        self.assertNotIn(qa.ADMIN_PASSWORD, log_file.read_text(encoding="utf-8"))

    def test_events_appear_within_2s_and_survive_restart(self):
        server = self.start_api_server()
        admin = self.admin(server)
        before_count = len(self.logs_all(admin))

        # Instance lifecycle logs carry the instance id/name and appear within the 2s contract window.
        name = qa.unique("log-inst")
        created = qa.create_instance(admin, name, self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        self.wait_logs(
            admin, lambda items: any(
                it.get("instanceId") == iid or iid in it["message"] or name in it["message"] for it in items
            ), timeout=3.5, what="instance start log entry",
        )

        def inst_log_count(items):
            return sum(1 for it in items if it.get("instanceId") == iid or iid in it["message"] or name in it["message"])

        before_stop = inst_log_count(self.logs_all(admin))
        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        self.wait_logs(admin, lambda items: inst_log_count(items) > before_stop, timeout=3.5, what="instance stop log entry")

        old_items = self.logs_all(admin)
        self.assertGreater(len(old_items), before_count)
        for item in old_items:
            # timestamps/fields are checked here; the fixed module-name set is asserted in the startup-log test.
            self.assert_log_item_shape(item, check_module=False)
        old_keys = {_item_key(it) for it in old_items}

        # Explicit dataDir path check and graceful restart: previous logs remain queryable.
        self.assertEqual(Path(admin.get("/api/config").json()["readOnly"]["dataDir"]).resolve(), server.data_dir.resolve())
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted)
        new_items = self.logs_all(admin2)
        new_keys = {_item_key(it) for it in new_items}
        missing = old_keys - new_keys
        self.assertFalse(missing, f"pre-restart log entries must remain queryable after restart; missing={len(missing)}")
        self.assertGreater(len(new_items), len(old_items), "restart must append new startup/auth log entries")
        log_file = restarted.path("logs", "server.log")
        self.assertTrue(log_file.is_file())
        for line in log_file.read_text(encoding="utf-8").splitlines():
            if line.strip():
                entry = json.loads(line)
                self.assertIn("message", entry)
        for prev, nxt in zip(new_items, new_items[1:]):
            self.assertGreaterEqual(prev["ts"], nxt["ts"], "logs stay newest-first after restart")

    def test_failed_login_produces_auth_log_with_source_ip(self):
        """R-113 / R-117: a failed login must appear in /api/logs within <=2s as a fixed-module auth entry
        naming the source IP / failure semantics, without the submitted password."""
        server = self.start_api_server()
        admin = self.admin(server)
        resp = qa.login_raw(server, "admin", "wrong-pass-log-auth", host=VICTIM)
        self.assert_error(resp, 401, "INVALID_CREDENTIALS")

        def auth_failure_log(items):
            for it in items:
                if it["module"] != "auth":
                    continue
                msg = it["message"]
                if VICTIM in msg or "失败" in msg or "封禁" in msg or "fail" in msg.lower() or "ban" in msg.lower():
                    return True
            return False

        logs = self.wait_logs(admin, auth_failure_log, timeout=3.5,
                              what="auth-module log entry with source IP/failure semantics for a failed login")
        self.assertFalse(any("wrong-pass-log-auth" in it["message"] for it in logs), "failed login log must not contain the password")
        self.assertFalse(any("wrong-pass-log-auth" in it["message"] for it in self.logs_all(admin)))

    def test_log_level_warn_suppresses_new_info_but_keeps_history(self):
        # R-116.1/R-116.3 use ordinary proxy requests as the info-level access-log trigger.
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        stack = self.start_stack(admin, name=qa.unique("loglevel"), connect=True)
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200)
        self.wait_logs(admin, lambda items: any("proxy access" in it["message"] for it in items),
                       timeout=3.5, what="initial proxy access log entry")
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "warn"}), 200)
        harness.wait_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "warn", timeout=2.5, what="logLevel hot-applied to warn")
        time.sleep(0.4)
        warn_items = self.logs_all(admin)
        info_count_warn = sum(1 for it in warn_items if it["level"] == "info")
        self.assertGreaterEqual(info_count_warn, 1, "history info logs must remain queryable under logLevel=warn")
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200, "proxy request under warn")
        time.sleep(1.2)
        self.assertEqual(sum(1 for it in self.logs_all(admin) if it["level"] == "info"), info_count_warn,
                         "logLevel=warn must suppress new info-level entries while keeping history")
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "info"}), 200)
        harness.wait_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "info", timeout=2.5, what="logLevel hot-applied to info")
        time.sleep(0.2)
        baseline_info = sum(1 for it in self.logs_all(admin) if it["level"] == "info")
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200, "proxy request after restoring info")
        self.wait_logs(admin, lambda items: sum(1 for it in items if it["level"] == "info") > baseline_info,
                       timeout=3.5, what="new info log after switching back to info")

    def test_log_rotation_keeps_ten_archives_and_deletes_oldest(self):
        server = self.start_api_server()
        admin = self.admin(server)
        server.stop_self(timeout=10.0)
        logs_dir = server.path("logs")
        logs_dir.mkdir(parents=True, exist_ok=True)
        current = logs_dir / "server.log"
        # Build a current log > 16 MiB (valid JSONL) so the next write triggers rotation.
        filler_line = ('{"ts":"2026-01-01T00:00:00.000Z","level":"info","module":"startup",'
                       '"message":"rotation filler rotation-big-marker 0000000000"}\n').encode("utf-8")
        target_bytes = 16 * 1024 * 1024 + 1024 * 1024
        chunks: list[bytes] = []
        size = 0
        while size < target_bytes:
            chunks.append(filler_line)
            size += len(filler_line)
        current.write_bytes(b"".join(chunks))
        self.assertGreater(current.stat().st_size, 16 * 1024 * 1024)
        for idx in range(1, 11):
            (logs_dir / f"server.log.{idx}").write_text(
                json.dumps({"ts": "2026-01-01T00:00:00.000Z", "level": "info", "module": "startup",
                            "message": f"archive-marker-{idx}"}) + "\n", encoding="utf-8",
            )

        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-rotation")
        admin2 = self.admin(restarted)

        def rotated() -> bool:
            arch1 = logs_dir / "server.log.1"
            return arch1.is_file() and "rotation-big-marker" in arch1.read_text(encoding="utf-8", errors="replace")

        harness.wait_until(rotated, timeout=6.0, interval=0.15, what="server.log rotation after exceeding 16 MiB")
        self.assertLess(current.stat().st_size, 16 * 1024 * 1024, "active server.log must restart fresh after rotation")
        self.assertIn("archive-marker-9", (logs_dir / "server.log.10").read_text(encoding="utf-8", errors="replace"),
                      "previous server.log.9 shifts to server.log.10")
        text_all = "\n".join(p.read_text(encoding="utf-8", errors="replace") for p in logs_dir.glob("server.log*"))
        self.assertNotIn("archive-marker-10", text_all, "oldest archive (server.log.10) must be dropped on rotation")
        self.assertIn("archive-marker-1", (logs_dir / "server.log.2").read_text(encoding="utf-8", errors="replace"),
                      "previous server.log.1 shifts to server.log.2")
        self.assertFalse((logs_dir / "server.log.11").exists(), "rotation keeps at most 10 archives")
        self.assertTrue(any(p.name.startswith("server.log") for p in logs_dir.iterdir()))
        self.assertStatus(admin2.get("/api/logs?limit=10"), 200, "log API remains usable after rotation")

    def test_log_storage_write_failure_does_not_break_service(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        stack = self.start_stack(admin, name=qa.unique("logfault"), connect=True)
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200)
        self.wait_logs(admin, lambda items: any("proxy access" in it["message"] for it in items),
                       timeout=3.5, what="pre-fault proxy access log")
        log_file = server.path("logs", "server.log")
        self.assertTrue(log_file.is_file(), "server.log must exist before fault injection")
        # Runtime write-failure injection: the server keeps a persistent append handle, so a post-open ACL deny
        # is ineffective on Windows.  An exclusive byte-range lock over [EOF, EOF+1MiB) makes the writer's next
        # append fail with ERROR_LOCK_VIOLATION (33); release restores normal persistence.
        lock = qa.FileRangeLock(log_file).acquire()
        self.addCleanup(lock.release)
        try:
            self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200,
                             "proxy traffic must keep working when log persistence fails")
            self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 200,
                              "login must still work when log persistence fails")
            self.assertStatus(admin.get("/api/instances"), 200, "management API must stay usable when log persistence fails")
            logs_resp = admin.get("/api/logs?limit=50")
            self.assertEqual(logs_resp.status, 200, "GET /api/logs must stay 200 when log storage is unavailable")
            self.assertTrue(server.is_running(), "server must not crash on log write failure")
            time.sleep(0.6)
            self.assertStatus(server.health(), 200)
        finally:
            lock.release()
        stderr_text = server.stderr_text() or ""
        self.assertTrue(any(k in stderr_text.lower() for k in ("error", "warn", "log", "失败", "日志")),
                        f"log persistence failure must be reported on stderr; stderr={stderr_text[-500:]!r}")
        # Recovery: new entries are persisted/queryable again after releasing the lock.
        baseline_count = len(self.logs_all(admin))
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200)
        self.wait_logs(
            admin, lambda items: len(items) > baseline_count and any("proxy access" in it["message"] for it in items),
            timeout=4.5, what="new log entries persisted after restoring log storage",
        )


@runner.tag("logs", "logs_query", "p1")
class TCH02LogQueryTest(qa.QaCase):
    """TC-H02：日志查询分页不重不漏、level/q/instanceId/from/to 过滤、422 与 401（R-114）。"""

    TC_ID = "TC-H02"
    REQUIREMENTS = ("R-114",)

    def _page(self, admin: http_raw.AdminApi, query: str):
        resp = admin.get("/api/logs" + (("?" + query) if query else ""))
        return resp, (resp.json() if resp.status == 200 else None)

    def test_pagination_and_filters(self):
        server = self.start_api_server()
        admin = self.admin(server)
        for _ in range(3):
            self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 200)
        for _ in range(2):
            self.assert_error(qa.login_raw(server, "admin", "wrong-pass-query", host=VICTIM), 401, "INVALID_CREDENTIALS")
        inst_a = qa.create_instance(admin, qa.unique("logq-a"), self.ports.lease(), self.ports.lease(), 9).json()
        inst_b = qa.create_instance(admin, qa.unique("logq-b"), self.ports.lease(), self.ports.lease(), 9).json()
        for inst in (inst_a, inst_b):
            self.assertStatus(admin.post(f"/api/instances/{inst['id']}/start"), 200)
            self.assertStatus(admin.post(f"/api/instances/{inst['id']}/stop"), 200)

        all_items = self.logs_all(admin)
        self.assertGreaterEqual(len(all_items), 8, f"expected >=8 log entries for query tests, got {len(all_items)}")
        for it in all_items:
            # Module-name enum is asserted in the startup/event log tests; this test covers pagination/filter semantics.
            self.assert_log_item_shape(it, check_module=False)
        for prev, nxt in zip(all_items, all_items[1:]):
            self.assertGreaterEqual(prev["ts"], nxt["ts"], "logs are newest first")

        # limit=2 pagination until nextCursor=null: no duplicates, full coverage.
        collected: list[dict] = []
        cursor: str | None = None
        pages = 0
        while True:
            pages += 1
            self.assertLess(pages, 100, "pagination must terminate")
            qs = "limit=2" + (f"&cursor={quote(cursor, safe='')}" if cursor else "")
            resp, page = self._page(admin, qs)
            self.assertStatus(resp, 200, f"GET /api/logs?{qs}")
            self.assertLessEqual(len(page["items"]), 2)
            self.assertTrue(page["items"], "non-terminal pages must not be empty")
            collected.extend(page["items"])
            cursor = page.get("nextCursor")
            if cursor is None:
                break
        self.assertEqual([_item_key(i) for i in collected], [_item_key(i) for i in all_items],
                         "paginated union must equal the full newest-first list without gaps or duplicates")

        # level filter (minimum level semantics).
        for level in ("trace", "debug", "info", "warn", "error"):
            resp, page = self._page(admin, f"level={level}&limit=500")
            self.assertStatus(resp, 200, f"level={level}")
            items = page["items"]
            for it in items:
                self.assertGreaterEqual(LEVEL_ORDER[it["level"]], LEVEL_ORDER[level],
                                        f"level={level} must only return entries >= {level}, got {it['level']}")
            expected = [it for it in all_items if LEVEL_ORDER[it["level"]] >= LEVEL_ORDER[level]]
            self.assertEqual([_item_key(i) for i in items], [_item_key(i) for i in expected], f"level={level} result mismatch")
        _, err_page = self._page(admin, "level=error&limit=500")
        self.assertTrue(all(it["level"] == "error" for it in err_page["items"]), "level=error returns only error entries")

        # q: case-insensitive substring over message/module (use the `proxy` module/word, which the final RC emits for
        # access/listener logs; auth-module log presence is asserted separately in TCH01/TCH04).
        for qvalue in ("PROXY", "proxy", "PrOxY"):
            resp, page = self._page(admin, f"q={qvalue}&limit=500")
            self.assertStatus(resp, 200, f"q={qvalue}")
            expected = [it for it in all_items if qvalue.lower() in it["message"].lower() or qvalue.lower() in it["module"].lower()]
            self.assertEqual([_item_key(i) for i in page["items"]], [_item_key(i) for i in expected],
                             f"q={qvalue} must match message/module case-insensitively")
            self.assertTrue(page["items"], "proxy module logs must exist for the q filter test")
        resp, page = self._page(admin, "q=LOGQ&limit=500")
        self.assertStatus(resp, 200)

        # instanceId exact match: only entries of that instance.
        resp, page = self._page(admin, f"instanceId={inst_a['id']}&limit=500")
        self.assertStatus(resp, 200, "instanceId filter")
        items_a = page["items"]
        self.assertTrue(items_a, "instance lifecycle logs must carry instanceId for the exact-match filter")
        self.assertTrue(all(it.get("instanceId") == inst_a["id"] for it in items_a), "instanceId filter must only return that instance")
        expected_a = [it for it in all_items if it.get("instanceId") == inst_a["id"]]
        self.assertEqual([_item_key(i) for i in items_a], [_item_key(i) for i in expected_a])
        resp, page_b = self._page(admin, f"instanceId={inst_b['id']}&limit=500")
        self.assertStatus(resp, 200)
        self.assertTrue(all(it.get("instanceId") == inst_b["id"] for it in page_b["items"]))
        self.assertFalse({_item_key(i) for i in items_a} & {_item_key(i) for i in page_b["items"]},
                         "instance filters must be disjoint")

        # from/to closed interval (UTC RFC3339 with offset accepted on input).
        now = qa.utcnow()
        frm = quote(qa.rfc3339(now - timedelta(minutes=10)), safe="")
        to = quote(qa.rfc3339(now + timedelta(minutes=10)), safe="")
        resp, page = self._page(admin, f"from={frm}&to={to}&limit=500")
        self.assertStatus(resp, 200, "from/to window covering now")
        self.assertEqual([_item_key(i) for i in page["items"]], [_item_key(i) for i in all_items])
        chosen_ts = all_items[0]["ts"]
        resp, page = self._page(admin, f"from={quote(chosen_ts, safe='')}&to={quote(chosen_ts, safe='')}&limit=500")
        self.assertStatus(resp, 200, "closed interval from == to == ts")
        self.assertTrue(page["items"], "closed interval [ts, ts] must include entries with that exact timestamp")
        self.assertTrue(all(it["ts"] == chosen_ts for it in page["items"]))
        future = quote(qa.rfc3339(now + timedelta(hours=1)), safe="")
        resp, page = self._page(admin, f"from={future}&limit=500")
        self.assertStatus(resp, 200)
        self.assertEqual(page["items"], [])
        past = quote(qa.rfc3339(now - timedelta(hours=1)), safe="")
        resp, page = self._page(admin, f"to={past}&limit=500")
        self.assertStatus(resp, 200)
        self.assertEqual(page["items"], [])

        # Invalid parameters -> 422 with details[].field.
        invalid = [
            ("limit=0", "limit"), ("limit=501", "limit"), ("limit=abc", "limit"),
            ("from=notatime", "from"), ("to=notatime", "to"), ("level=verbose", "level"),
            ("instanceId=not-a-uuid", "instanceId"), ("cursor=@@@bad-cursor@@@", "cursor"),
        ]
        for qs, field in invalid:
            resp, _ = self._page(admin, qs)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(field, fields, f"?{qs} must report details[].field={field!r}, got {fields!r}")
        resp, page = self._page(admin, "unknownParam=xyz&limit=5")
        self.assertStatus(resp, 200, "unknown query parameters are ignored")
        self.assertEqual(len(page["items"]), min(5, len(all_items)))
        anon = server.new_api(login=False)
        self.assert_error(anon.get("/api/logs"), 401, "UNAUTHENTICATED")


@runner.tag("logs", "config", "p1")
class TCH03LogLevelHotTest(qa.QaCase):
    """TC-H03：logLevel 热生效 warn/info（真实代理访问日志）、非法值 422、重启后取自持久化配置（R-116）。"""

    TC_ID = "TC-H03"
    REQUIREMENTS = ("R-116",)

    def test_log_level_hot_updates_and_persists(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        stack = self.start_stack(admin, name=qa.unique("loghot"), connect=True)
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200)
        self.wait_logs(admin, lambda items: any("proxy access" in it["message"] for it in items),
                       timeout=3.5, what="initial info-level access log")
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "warn"}), 200)
        harness.wait_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "warn", timeout=2.5, what="logLevel hot-applied to warn")
        time.sleep(0.4)
        before_info = sum(1 for it in self.logs_all(admin) if it["level"] == "info")
        self.assertGreaterEqual(before_info, 1, "history info logs must remain visible under warn")
        # A successful ordinary proxy request under warn produces no new info access log.
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200)
        time.sleep(1.2)
        self.assertEqual(sum(1 for it in self.logs_all(admin) if it["level"] == "info"), before_info,
                         "logLevel=warn must suppress new info entries")

        # Back to info -> a new proxy request produces an info log within <=2s.
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "info"}), 200)
        harness.wait_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "info", timeout=2.5, what="logLevel hot-applied to info")
        time.sleep(0.2)
        base_info = sum(1 for it in self.logs_all(admin) if it["level"] == "info")
        self.assertEqual(self.stack_request(stack, "GET", "/ok").status, 200)
        self.wait_logs(admin, lambda items: sum(1 for it in items if it["level"] == "info") > base_info,
                       timeout=3.5, what="new info-level log after restoring info")

        # Switch to debug (valid) and verify invalid enum is rejected without changing the current level.
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        harness.wait_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "debug", timeout=2.5, what="logLevel hot-applied to debug")
        resp = admin.patch("/api/config", json_body={"logLevel": "verbose"})
        body = self.assert_error(resp, 422, "VALIDATION_FAILED")
        fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
        self.assertIn("logLevel", fields)
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "debug")
        self.assertEqual(cfg["effective"]["logLevel"], "debug")

        # Restart: level comes from persisted configuration; logging stays active at that level.
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted)
        cfg2 = admin2.get("/api/config").json()
        self.assertEqual(cfg2["values"]["logLevel"], "debug", "logLevel must persist across restart")
        self.assertEqual(cfg2["effective"]["logLevel"], "debug", "startup must apply the persisted log level")
        stack2 = self.start_stack(admin2, name=qa.unique("loghot2"), connect=True)
        self.assertEqual(self.stack_request(stack2, "GET", "/ok").status, 200)
        self.wait_logs(admin2, lambda items: any("proxy access" in it["message"] for it in items),
                       timeout=3.5, what="access log emitted after restart with persisted level")

    def test_debug_log_level_emits_debug_entries(self):
        """R-116 AC-116.2: after PATCH logLevel=debug, at least one debug-level entry becomes visible via
        GET /api/logs?level=debug within 2s of normal activity, without leaking secrets."""
        server = self.start_api_server()
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        harness.wait_until(lambda: admin.get("/api/config").json()["effective"]["logLevel"] == "debug", timeout=2.5, what="logLevel hot-applied to debug")
        # Normal management activity that the contract expects to produce debug diagnostics.
        qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        admin.get("/api/instances")
        admin.patch("/api/config", json_body={"logRetentionDays": 3})
        debug_items = self.wait_logs(admin, lambda items: any(it["level"] == "debug" for it in items),
                                     timeout=3.5, what="debug-level entries after logLevel=debug and normal management activity")
        for it in debug_items:
            if it["level"] == "debug":
                self.assertNotIn(qa.ADMIN_PASSWORD, it["message"])
                self.assertNotIn("PRIVATE KEY", it["message"])


@runner.tag("logs", "p1")
class TCH04KeyEventsTest(qa.QaCase):
    """TC-H04：启动/登录/封禁/热加载/实例/客户端/代理访问/白名单/登出 的必记日志（R-117）。"""

    TC_ID = "TC-H04"
    REQUIREMENTS = ("R-117",)

    def test_key_events_and_access_log_are_recorded(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        target = self.start_target()
        name = qa.unique("logflow")
        created = qa.create_instance(admin, name, self.ports.lease(), self.ports.lease(), target.port)
        self.assertStatus(created, 201)
        inst = created.json()
        iid = inst["id"]
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)

        # 1) successful login from 127.0.0.1 then a failed login and ban trigger.
        api_v = http_raw.AdminApi(server.admin_port, host=VICTIM)
        api_v.login_ok()
        self.assert_error(qa.login_raw(server, "admin", "wrong-pass-logflow", host=VICTIM), 401, "INVALID_CREDENTIALS")
        for _ in range(3):
            self.assertStatus(qa.login_raw(server, "admin", "wrong-pass-logflow", host=VICTIM), 401)
        fifth = qa.login_raw(server, "admin", "wrong-pass-logflow", host=VICTIM)
        self.assertStatus(fifth, 429, "5th failure triggers ban")

        # 2) external bans.json hot reload (records=[] is a valid external edit).
        self.external_bans(server, [])
        self.wait_bans_api(admin, lambda d: d["records"] == [], timeout=4.0, what="external clear loaded")

        # 3) client auth failure then success.
        bad = self.start_client(server_port=inst["tunnelPort"], token="x" * 43, insecure=True, client_id="bad-auth-cli")
        harness.wait_until(lambda: bad.poll() is not None, timeout=10.0, interval=0.1, what="bad-token client exit")
        self.assertEqual(bad.returncode, 2, f"client with a wrong token must exit 2, got {bad.returncode}; {bad.logs_text(1500)}")
        client = self.connect_client(admin, inst, client_id="logflow-cli")
        self.wait_connected(admin, iid, 1)

        # 4) one successful proxy request /ok and one /echo with a secret query marker.
        ok_resp = http_raw.https_get(inst["proxyPort"], "/ok")
        self.assertStatus(ok_resp, 200, "proxy /ok through the connected client")
        self.assertEqual(ok_resp.body, b"0123456789")
        secret_query = "SECRET-QUERY-LOGFLOW-7f3a"
        echo_resp = http_raw.https_get(inst["proxyPort"], f"/echo?token={secret_query}")
        self.assertStatus(echo_resp, 200, "proxy /echo")

        # 5) one whitelist-blocked request.
        self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["10.0.0.0/8"]}), 200)
        time.sleep(0.4)
        blocked = http_raw.https_get(inst["proxyPort"], "/blocked-path")
        self.assertStatus(blocked, 403, "whitelist-blocked request")
        self.assertIn("text/plain", blocked.content_type)
        self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": []}), 200)

        # 6) stop/delete instance; logout a separate admin session.
        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        self.assertStatus(admin.delete(f"/api/instances/{iid}"), 204)
        api_l = self.admin(server, host=ADMIN_HOST)
        self.assertStatus(api_l.request("POST", "/api/auth/logout", csrf=True), 204)

        logs = self.wait_logs(
            admin, lambda items: any("/echo" in it["message"] for it in items) and any("/ok" in it["message"] for it in items),
            timeout=4.5, what="access logs for /ok and /echo",
        )
        for it in logs:
            self.assert_log_item_shape(it)
        text_all = "\n".join(_log_text(it) for it in logs)
        blob = json.dumps(logs, ensure_ascii=False)
        self.assertNotIn(secret_query, blob, "access logs must not contain query string values")
        self.assertNotIn("0123456789", blob, "response bodies must not be written to logs")
        self.assertNotIn(qa.ADMIN_PASSWORD, blob)
        self.assertNotIn("wrong-pass-logflow", blob)

        def has(predicate) -> bool:
            return any(predicate(it) for it in logs)

        # startup log (version / data dir / admin endpoint semantics).
        health_version = server.health().json()["version"]
        self.assertTrue(has(lambda it: it["level"] == "info" and (it["module"] == "startup" or "启动" in it["message"] or "start" in it["message"].lower())),
                        "startup log entry missing")
        self.assertIn(health_version, text_all, "logs must mention the server version")
        self.assertTrue(any(it["module"] == "startup" and it.get("version") == health_version for it in logs),
                        f"startup log entries must carry version={health_version!r} as a structured field")

        auth_logs = [it for it in logs if it["module"] == "auth"]
        self.assertTrue(auth_logs, "auth module logs must exist")
        self.assertTrue(any(("失败" in it["message"] or "fail" in it["message"].lower() or VICTIM in it["message"]) for it in auth_logs),
                        f"login failure log with source IP/semantics expected: {auth_logs[:5]!r}")
        self.assertTrue(any(("封禁" in it["message"] or "ban" in it["message"].lower() or "锁定" in it["message"] or it["level"] in ("warn", "error")) for it in auth_logs),
                        f"ban/lock log expected among auth logs: {auth_logs[:5]!r}")
        self.assertTrue(any(it["level"] == "info" for it in auth_logs), "successful login should produce an info-level auth log")
        self.assertTrue(has(lambda it: "bans" in it["message"].lower()), "bans.json hot-reload log entry missing")
        self.assertTrue(has(lambda it: it.get("instanceId") == iid or iid in it["message"] or name in it["message"]),
                        "instance logs must carry the instance id/name")
        self.assertTrue(has(lambda it: it.get("clientId") == "logflow-cli" or "logflow-cli" in it["message"]),
                        "client connection log must carry the client id")
        self.assertTrue(has(lambda it: "bad-auth-cli" in it["message"] or (
            "bad-auth-cli" in json.dumps(it)) or (
            it["level"] in ("warn", "error") and any(k in it["message"].lower() for k in ("auth", "token", "令牌", "reject", "拒绝")))),
            "client authentication failure must be logged")
        self.assertTrue(any(it["module"] == "access" or "/ok" in it["message"] for it in logs),
                        "access log entries missing")
        ok_lines = [it for it in logs if "/ok" in it["message"]]
        self.assertTrue(any("GET" in it["message"].upper() and "200" in it["message"] for it in ok_lines),
                        f"access log must contain method, path and status code: {ok_lines[:3]!r}")
        echo_lines = [it for it in logs if "/echo" in it["message"]]
        self.assertTrue(any("GET" in it["message"].upper() and "200" in it["message"] for it in echo_lines),
                        f"access log for /echo must contain method/path/status: {echo_lines[:3]!r}")
        self.assertFalse(any("/echo?token" in it["message"] for it in logs), "access log path must be logged without the query string")
        blocked_lines = [it for it in logs if "/blocked-path" in it["message"] or "403" in it["message"]]
        self.assertTrue(any("/blocked-path" in it["message"] and "403" in it["message"] for it in blocked_lines),
                        f"whitelist-blocked request must be access logged with 403: {blocked_lines[:3]!r}")
        self.assertTrue(has(lambda it: it["module"] == "auth" and any(k in it["message"].lower() for k in ("logout", "登出", "退出"))),
                        "logout log entry missing")
        self.assertTrue(any(it["level"] in ("warn", "error") for it in logs),
                        "abnormal events should be visible at default info level as warn/error entries")
        # Cleanup the real client process started for this test.
        self.assertIsNotNone(client)
        self.assertIsNotNone(api_v)
