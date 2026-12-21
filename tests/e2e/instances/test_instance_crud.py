"""TC-C01 / TC-C02 / TC-C03 / TC-C10：实例模型、默认值与校验、CRUD/持久化/响应外形、删除与历史保留。

断言来源：docs/api-contract.md §4.4、docs/config.md §4、docs/requirements.md R-34/R-35/R-36/R-51/R-43。
"""
from __future__ import annotations

import json
import sys
import time
import uuid
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402


@runner.tag("instance", "p0")
class TCC01InstanceModelTest(qa.QaCase):
    """TC-C01：实例模型与双端口表征、初始 stopped、启动开/停止关、id 只读、列表创建顺序（R-34）。"""

    TC_ID = "TC-C01"
    REQUIREMENTS = ("R-34",)

    def test_create_returns_both_ports_stopped_and_ports_closed(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        resp = qa.create_instance(admin, "model-a", p, t, 9)
        self.assertStatus(resp, 201, "POST /api/instances")
        self.assertIn("application/json", resp.content_type.lower())
        self.assertIn("charset=utf-8", resp.content_type.lower())
        inst = resp.json()
        self.assert_instance_shape(inst)
        self.assertEqual(inst["proxyPort"], p)
        self.assertEqual(inst["tunnelPort"], t)
        self.assertNotEqual(inst["proxyPort"], inst["tunnelPort"], "proxyPort and tunnelPort must differ")
        self.assertEqual(inst["status"]["state"], "stopped")
        self.assertEqual(inst["desiredState"], "stopped")
        self.assertEqual(inst["status"]["connectedClients"], 0)
        self.assertIsNone(inst["status"]["lastError"])
        self.assert_near_now(inst["status"]["since"], tolerance=6.0, what="status.since")
        self.assertTrue(harness.tcp_refused("127.0.0.1", p), "stopped instance proxyPort must refuse connections")
        self.assertTrue(harness.tcp_refused("127.0.0.1", t), "stopped instance tunnelPort must refuse connections")

        detail = admin.get(f"/api/instances/{inst['id']}")
        self.assertStatus(detail, 200)
        self.assertEqual(detail.json(), inst, "GET detail right after create must match the created object")
        listing = admin.get("/api/instances")
        self.assertStatus(listing, 200)
        self.assertEqual(set(listing.json().keys()), {"items"})
        self.assertEqual([i["id"] for i in listing.json()["items"]], [inst["id"]])

    def test_start_opens_https_proxy_and_tls_tunnel_and_stop_closes_both(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        inst = qa.create_instance(admin, "model-start", p, t, 9).json()
        iid = inst["id"]
        created_since = inst["status"]["since"]
        time.sleep(0.05)
        started = admin.post(f"/api/instances/{iid}/start")
        self.assertStatus(started, 200, "POST start")
        self.assert_instance_shape(started.json())
        running = started.json()
        self.assertEqual(running["status"]["state"], "running")
        self.assertEqual(running["desiredState"], "running")
        self.assertIsNone(running["status"]["lastError"])
        self.assertGreater(running["status"]["since"], created_since, "since must advance when entering running")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", p), "running proxyPort must accept a TLS handshake")
        self.assertTrue(harness.tcp_connectable("127.0.0.1", t), "running tunnelPort must accept TCP clients")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", t), "running tunnelPort must accept TLS clients")
        self.assertEqual(self.get_instance(admin, iid)["status"]["state"], "running")
        # No client connected yet: proxy entry must answer 503 NO_CLIENT_CONNECTED (not refuse, not hang).
        probe = http_raw.https_get(p, "/ok")
        self.assert_error(probe, 503, "NO_CLIENT_CONNECTED")

        # Idempotent start: 200 and no state change.
        again = admin.post(f"/api/instances/{iid}/start")
        self.assertStatus(again, 200, "repeated start is idempotent")
        self.assertEqual(again.json()["status"]["since"], running["status"]["since"], "repeated start must not change since")
        self.assertEqual(again.json()["status"]["state"], "running")

        stopped = admin.post(f"/api/instances/{iid}/stop")
        self.assertStatus(stopped, 200, "POST stop")
        self.assert_instance_shape(stopped.json())
        body = stopped.json()
        self.assertEqual(body["status"]["state"], "stopped")
        self.assertEqual(body["desiredState"], "stopped")
        self.assertEqual(body["status"]["connectedClients"], 0)
        self.assertIsNone(body["status"]["lastError"])
        ok, _ = harness.poll_until(
            lambda: harness.tcp_refused("127.0.0.1", p) and harness.tcp_refused("127.0.0.1", t),
            timeout=6.0, interval=0.15,
        )
        self.assertTrue(ok, "stop must close both proxyPort and tunnelPort")
        # Idempotent stop keeps since unchanged.
        stop_again = admin.post(f"/api/instances/{iid}/stop")
        self.assertStatus(stop_again, 200)
        self.assertEqual(stop_again.json()["status"]["since"], body["status"]["since"], "repeated stop must not change since")

    def test_id_and_runtime_fields_are_read_only_and_list_order_is_stable(self):
        server = self.start_api_server()
        admin = self.admin(server)
        first = qa.create_instance(admin, "order-a", self.ports.lease(), self.ports.lease(), 9).json()
        second = qa.create_instance(admin, "order-b", self.ports.lease(), self.ports.lease(), 9).json()
        third = qa.create_instance(admin, "order-c", self.ports.lease(), self.ports.lease(), 9).json()

        for payload in ({"id": str(uuid.uuid4())}, {"status": {"state": "running"}},
                        {"desiredState": "running"}, {"connectedClients": 1}):
            resp = admin.patch(f"/api/instances/{first['id']}", json_body=payload)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(next(iter(payload)), fields, f"read-only field {payload} must be reported")
        self.assertEqual(self.get_instance(admin, first["id"])["id"], first["id"], "id must be immutable")
        self.assertEqual(self.get_instance(admin, first["id"])["status"]["state"], "stopped")
        ids = [i["id"] for i in admin.get("/api/instances").json()["items"]]
        self.assertEqual(ids, [first["id"], second["id"], third["id"]], "list must be in creation order")
        self.assertEqual([i["id"] for i in admin.get("/api/instances").json()["items"]], ids, "list order stable across calls")
        names = [i["name"] for i in admin.get("/api/instances").json()["items"]]
        self.assertEqual(names, ["order-a", "order-b", "order-c"])


@runner.tag("instance", "validation", "p0")
class TCC02InstanceValidationTest(qa.QaCase):
    """TC-C02：仅 5 必填创建 201 与默认值逐项、非法字段 422 details[].field、只读/未知 422、名称冲突 409（R-35）。"""

    TC_ID = "TC-C02"
    REQUIREMENTS = ("R-35",)

    def test_minimal_create_defaults_exact_and_token_shape(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        resp = qa.create_instance(admin, "defaults-check", p, t, 9)
        self.assertStatus(resp, 201, "minimal create with only the 5 required fields must return 201")
        inst = resp.json()
        self.assert_instance_shape(inst)
        self.assertEqual(inst["name"], "defaults-check")
        self.assertEqual((inst["proxyPort"], inst["tunnelPort"], inst["targetHost"], inst["targetPort"]), (p, t, "127.0.0.1", 9))
        for field, default in qa.INSTANCE_OPTIONAL_DEFAULTS.items():
            self.assertEqual(inst[field], default, f"default value mismatch for {field}")
            self.assertIs(type(inst[field]), type(default), f"default type mismatch for {field}")
        self.assertEqual(len(inst["tunnelToken"]), 43, "generated tunnelToken must be 43 characters")
        self.assertRegex(inst["tunnelToken"], r"^[A-Za-z0-9_-]{43}$", "tunnelToken must be base64url without padding")
        other = qa.create_instance(admin, "defaults-check-2", self.ports.lease(), self.ports.lease(), 9).json()
        self.assertNotEqual(other["tunnelToken"], inst["tunnelToken"], "each instance gets its own random token")
        self.assertEqual(other["tunnelToken"][-1] not in ("=",), True)

    def test_invalid_fields_rejected_with_field_details_and_no_creation(self):
        server = self.start_api_server()
        admin = self.admin(server)
        base = {"name": "validation-base", "proxyPort": self.ports.lease(), "tunnelPort": self.ports.lease(),
                "targetHost": "127.0.0.1", "targetPort": 9}
        self.assertStatus(admin.post("/api/instances", json_body=base), 201, "sanity: base body without overrides is valid")
        base["name"] = "validation-case"
        base["proxyPort"] = self.ports.lease()
        base["tunnelPort"] = self.ports.lease()
        before_ids = [i["id"] for i in admin.instances()]
        long_name = "n" * 65
        too_long_token = "A" * 129
        cases: list[tuple[str, object]] = []
        for bad in ("", "   ", long_name, "bad\u0001name", 123, None, True):
            cases.append(("name", bad))
        for field in ("proxyPort", "tunnelPort", "targetPort"):
            for bad in (0, 65536, "abc", 1.5, True, None, -1):
                cases.append((field, bad))
        for bad in ("", "https://example.com", "example.com/path", "a b", "[::1]", "example.com:80", "host?x", 123, None):
            cases.append(("targetHost", bad))
        for bad in ("ftp", "HTTP", 1, None):
            cases.append(("targetScheme", bad))
        for bad in (0, 23, "12", 12.5, True, None):
            cases.append(("compressionLevel", bad))
        for bad in (1023, 1073741825, "x", 10.5, True, None):
            cases.append(("maxRequestBodyBytes", bad))
        for bad in (0, 65537, "x", 1.5, True, None):
            cases.append(("maxConcurrentRequests", bad))
        for bad in (0, 3601, "x", 1.5, True, None):
            cases.append(("heartbeatIntervalSeconds", bad))
        for bad in (99, 600001, "x", 1.5, True, None):
            cases.append(("targetConnectTimeoutMs", bad))
        for bad in (99, 3600001, "x", 1.5, True, None):
            cases.append(("targetResponseHeaderTimeoutMs", bad))
        for bad in ("false", 1, 0, None):
            cases.append(("targetTlsInsecure", bad))
        for bad in (["not-cidr"], ["10.0.0.0/99"], "127.0.0.1", [123], ["127.0.0.1", "bad"]):
            cases.append(("ipWhitelist", bad))
        for bad in ("short", "x" * 15, too_long_token, "abc!", "A" * 43 + "=", "", 123, None):
            cases.append(("tunnelToken", bad))

        checked = 0
        for field, bad in cases:
            body = dict(base)
            body[field] = bad
            resp = admin.post("/api/instances", json_body=body)
            err = self.assert_error(resp, 422, "VALIDATION_FAILED")
            details = err["error"].get("details")
            self.assertTrue(isinstance(details, list) and details, f"{field}={bad!r}: 422 must include details[]")
            fields = [d.get("field") for d in details if isinstance(d, dict)]
            self.assertIn(field, fields, f"{field}={bad!r}: details[].field must name {field!r}, got {fields!r}")
            checked += 1
        self.assertGreaterEqual(checked, 70, "sanity: broad validation matrix executed")
        self.assertEqual([i["id"] for i in admin.instances()], before_ids, "no invalid request may create or remove instances")

        # Read-only and unknown fields on create and patch -> 422 naming the key.
        existing = before_ids[0]
        for key, value in (("id", str(uuid.uuid4())), ("status", {"state": "running"}),
                           ("desiredState", "running"), ("connectedClients", 0), ("totallyUnknown", 1)):
            body = dict(base)
            body[key] = value
            resp = admin.post("/api/instances", json_body=body)
            err = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in err["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(key, fields, f"create with {key!r} must be rejected naming the field")
            resp2 = admin.patch(f"/api/instances/{existing}", json_body={key: value})
            err2 = self.assert_error(resp2, 422, "VALIDATION_FAILED")
            fields2 = [d.get("field") for d in err2["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(key, fields2, f"patch with {key!r} must be rejected naming the field")

        # Legal target hosts are accepted.
        for host in ("localhost", "::1", "127.0.0.1", "2001:db8::1"):
            ok = qa.create_instance(admin, qa.unique("host-ok"), self.ports.lease(), self.ports.lease(), 9, target_host=host)
            self.assertStatus(ok, 201, f"targetHost={host!r} must be accepted")

    def test_name_conflict_is_trimmed_case_insensitive_and_self_update_allowed(self):
        server = self.start_api_server()
        admin = self.admin(server)
        first = qa.create_instance(admin, "Api-A", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(first, 201)
        fid = first.json()["id"]
        for dup in (" api-a ", "API-A", "Api-A"):
            resp = qa.create_instance(admin, dup, self.ports.lease(), self.ports.lease(), 9)
            err = self.assert_error(resp, 409, "NAME_CONFLICT")
            self.assertIn("message", err["error"])
        self.assertEqual(len(admin.instances()), 1, "conflicting creates must not add instances")
        second = qa.create_instance(admin, "api-b", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(second, 201)
        sid = second.json()["id"]
        conflict = admin.patch(f"/api/instances/{sid}", json_body={"name": "API-A"})
        self.assert_error(conflict, 409, "NAME_CONFLICT")
        self.assertEqual(self.get_instance(admin, sid)["name"], "api-b", "failed rename must leave the old name")
        # Updating an instance's own name (case variant) is not a conflict with itself.
        own = admin.patch(f"/api/instances/{fid}", json_body={"name": "API-A"})
        self.assertStatus(own, 200, "updating own name to a case variant must not conflict with itself")
        self.assertEqual(own.json()["name"], "API-A")
        renamed = admin.patch(f"/api/instances/{sid}", json_body={"name": "Api-B-Renamed"})
        self.assertStatus(renamed, 200)
        self.assertEqual(self.get_instance(admin, sid)["name"], "Api-B-Renamed")


@runner.tag("instance", "crud", "p0")
class TCC03InstanceCrudTest(qa.QaCase):
    """TC-C03：CRUD 状态码/Content-Type/对象外形一致、重启持久化、rotate、404 与审计（R-36、R-51）。"""

    TC_ID = "TC-C03"
    REQUIREMENTS = ("R-36", "R-51")

    def test_crud_roundtrip_shapes_status_codes_and_restart_persistence(self):
        server = self.start_api_server()
        admin = self.admin(server)
        baseline = self.max_audit_id(admin)
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "crud-inst", p, t, 9)
        self.assertStatus(created, 201)
        self.assertTrue(created.content_type.lower().startswith("application/json"))
        inst = created.json()
        self.assert_instance_shape(inst)
        iid = inst["id"]
        token1 = inst["tunnelToken"]

        listing = admin.get("/api/instances")
        self.assertStatus(listing, 200)
        self.assertTrue(listing.content_type.lower().startswith("application/json"))
        self.assertEqual(set(listing.json().keys()), {"items"})
        self.assertEqual(listing.json()["items"], [inst], "list object must equal the created instance object")

        detail = admin.get(f"/api/instances/{iid}")
        self.assertStatus(detail, 200)
        self.assertEqual(detail.json(), inst)
        self.assertEqual(set(detail.json().keys()), qa.INSTANCE_OBJECT_KEYS)

        updated = admin.patch(f"/api/instances/{iid}", json_body={"name": "crud-renamed", "ipWhitelist": ["127.0.0.1"]})
        self.assertStatus(updated, 200)
        self.assertTrue(updated.content_type.lower().startswith("application/json"))
        self.assert_instance_shape(updated.json())
        self.assertEqual(updated.json()["name"], "crud-renamed")
        self.assertEqual(updated.json()["ipWhitelist"], ["127.0.0.1"])
        self.assertEqual(updated.json()["tunnelToken"], token1, "unrelated PATCH must not change the token")
        self.assertEqual(admin.get("/api/instances").json()["items"][0]["name"], "crud-renamed")

        # Persisted across restart.
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted)
        detail2 = admin2.get(f"/api/instances/{iid}")
        self.assertStatus(detail2, 200, "instance must survive restart")
        self.assert_instance_shape(detail2.json())
        self.assertEqual(detail2.json()["name"], "crud-renamed")
        self.assertEqual(detail2.json()["ipWhitelist"], ["127.0.0.1"])

        started = admin2.post(f"/api/instances/{iid}/start")
        self.assertStatus(started, 200)
        self.assertTrue(started.content_type.lower().startswith("application/json"))
        self.assert_instance_shape(started.json())
        self.assertEqual(started.json()["status"]["state"], "running")
        stopped = admin2.post(f"/api/instances/{iid}/stop")
        self.assertStatus(stopped, 200)
        self.assertTrue(stopped.content_type.lower().startswith("application/json"))
        self.assert_instance_shape(stopped.json())
        self.assertEqual(stopped.json()["status"]["state"], "stopped")
        rotated = admin2.post(f"/api/instances/{iid}/token/rotate")
        self.assertStatus(rotated, 200)
        self.assertTrue(rotated.content_type.lower().startswith("application/json"))
        self.assert_instance_shape(rotated.json())
        token2 = rotated.json()["tunnelToken"]
        self.assertRegex(token2, r"^[A-Za-z0-9_-]{43}$")
        self.assertNotEqual(token2, token1, "rotate must issue a new token")
        self.assertEqual(self.get_instance(admin2, iid)["tunnelToken"], token2, "GET must return the rotated token")

        deleted = admin2.delete(f"/api/instances/{iid}")
        self.assertStatus(deleted, 204)
        self.assertEqual(deleted.body, b"", "204 DELETE must have no body")
        self.assert_error(admin2.get(f"/api/instances/{iid}"), 404, "NOT_FOUND")
        self.assertEqual(admin2.instances(), [])
        self.assert_error(admin2.delete(f"/api/instances/{iid}"), 404, "NOT_FOUND")

        # Every successful mutation was audited with actor/target sanity.
        events = self.audit_since(admin2, baseline, action=None)
        actions = {ev["action"] for ev in events}
        for action in ("instance.create", "instance.update", "instance.start", "instance.stop",
                       "instance.token.rotate", "instance.delete"):
            self.assertIn(action, actions, f"audit missing {action}: {sorted(actions)}")
        for ev in events:
            if ev["action"].startswith("instance."):
                self.assertEqual(ev["target"], f"instance:{iid}")
                self.assertEqual(ev["actor"], "admin")
                self.assertNotIn(token1, json.dumps(ev, ensure_ascii=False), "audit must not contain old token plaintext")
                self.assertNotIn(token2, json.dumps(ev, ensure_ascii=False), "audit must not contain new token plaintext")
        for forbidden in ("password", "csrfToken", "session"):
            self.assertNotIn(forbidden, json.dumps(admin2.instances()), "instance API must never expose auth secrets")

    def test_nonexistent_instance_operations_return_404_not_found_json(self):
        server = self.start_api_server()
        admin = self.admin(server)
        missing = str(uuid.uuid4())
        ops = [
            ("GET", f"/api/instances/{missing}", None),
            ("PATCH", f"/api/instances/{missing}", {"name": "x"}),
            ("DELETE", f"/api/instances/{missing}", None),
            ("POST", f"/api/instances/{missing}/start", None),
            ("POST", f"/api/instances/{missing}/stop", None),
            ("POST", f"/api/instances/{missing}/token/rotate", None),
        ]
        for method, path, payload in ops:
            resp = admin.request(method, path, json_body=payload, csrf=True)
            body = self.assert_error(resp, 404, "NOT_FOUND")
            self.assertEqual(set(body.keys()), {"error"})
        # Authentication precedes resource existence: unauthenticated requests are 401 regardless of id.
        anon = server.new_api(login=False)
        self.assert_error(anon.get(f"/api/instances/{missing}"), 401, "UNAUTHENTICATED")
        self.assert_error(anon.post(f"/api/instances/{missing}/start", csrf=False), 401, "UNAUTHENTICATED")
        # CSRF precedes resource existence for authenticated writes.
        no_csrf = admin.request("POST", f"/api/instances/{missing}/start", csrf=False)
        self.assert_error(no_csrf, 403, "CSRF_INVALID")

    def test_rotate_twice_yields_distinct_tokens_and_keeps_shape(self):
        server = self.start_api_server()
        admin = self.admin(server)
        inst = qa.create_instance(admin, "rotate-twice", self.ports.lease(), self.ports.lease(), 9).json()
        iid = inst["id"]
        tokens = {inst["tunnelToken"]}
        for _ in range(2):
            resp = admin.post(f"/api/instances/{iid}/token/rotate")
            self.assertStatus(resp, 200)
            self.assert_instance_shape(resp.json())
            self.assertRegex(resp.json()["tunnelToken"], r"^[A-Za-z0-9_-]{43}$")
            self.assertNotIn(resp.json()["tunnelToken"], tokens, "every rotation must produce a fresh token")
            tokens.add(resp.json()["tunnelToken"])
        self.assertEqual(len(tokens), 3)


@runner.tag("instance", "delete", "p1")
class TCC10DeleteInstanceTest(qa.QaCase):
    """TC-C10：running 删除 409 且继续服务/重启仍在；stop 后 204、端口复用、历史审计/指标保留（R-43）。"""

    TC_ID = "TC-C10"
    REQUIREMENTS = ("R-43",)

    def test_delete_running_rejected_then_stopped_deletes_and_retains_history(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        stack = self.start_stack(admin, name="delete-me", connect=True)
        inst = stack["instance"]
        iid = inst["id"]
        p, t = stack["proxy_port"], stack["tunnel_port"]
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200, "sanity: stack serves before delete attempt")

        running_delete = admin.delete(f"/api/instances/{iid}")
        self.assert_error(running_delete, 409, "INSTANCE_RUNNING")
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["status"]["state"], "running")
        self.assertEqual(reg["desiredState"], "running")
        self.assertEqual(len(admin.instances()), 1, "rejected DELETE must keep the instance")
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200, "running instance keeps serving after rejected DELETE")
        self.assertEqual(admin.audit(action="instance.delete", limit=500), [], "no instance.delete audit for the rejected request")

        # Restart: the instance still exists (desiredState=running -> auto recovery).
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted)
        self.assertStatus(admin2.get(f"/api/instances/{iid}"), 200, "instance must still exist after restart")
        self.assertEqual(self.get_instance(admin2, iid)["name"], "delete-me")
        self.wait_instance_state(admin2, iid, "running", timeout=12.0)

        # Stop then delete succeeds.
        self.assertStatus(admin2.post(f"/api/instances/{iid}/stop"), 200)
        deleted = admin2.delete(f"/api/instances/{iid}")
        self.assertStatus(deleted, 204)
        self.assertEqual(deleted.body, b"")
        self.assert_error(admin2.get(f"/api/instances/{iid}"), 404, "NOT_FOUND")
        self.assertNotIn(iid, [i["id"] for i in admin2.instances()])

        # Ports become reusable by a brand-new instance.
        new_inst = qa.create_instance(admin2, "reuse-ports", p, t, 9)
        self.assertStatus(new_inst, 201, "ports of a deleted instance must be reusable")
        new_id = new_inst.json()["id"]
        self.assertNotEqual(new_id, iid)

        # Restart again: deleted instance does not resurrect, new instance remains.
        restarted2 = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted-2")
        admin3 = self.admin(restarted2)
        self.assert_error(admin3.get(f"/api/instances/{iid}"), 404, "NOT_FOUND")
        self.assertEqual(admin3.get(f"/api/instances/{new_id}").json()["name"], "reuse-ports")

        # Historical audit for the deleted id is still queryable and contains instance.delete.
        history = admin3.audit(q=iid, limit=500)
        self.assertTrue(history, "audit history of a deleted instance must remain queryable")
        self.assertIn("instance.delete", {ev["action"] for ev in history})
        self.assertTrue(any(ev["action"] == "instance.delete" and ev["target"] == f"instance:{iid}" and ev["result"] == "success"
                            for ev in history))
        # Historical metrics endpoint remains well-formed for a deleted instance id (no 5xx).
        hist = admin3.get(f"/api/metrics/history?metric=http.requests&range=1m&instanceId={iid}")
        self.assertIn(hist.status, (200, 404), f"metrics history for a deleted instance must be 200 or documented 404, got {hist.status}")
        if hist.status == 200:
            payload = hist.json()
            self.assertEqual(payload.get("metric"), "http.requests")
            self.assertIsInstance(payload.get("points"), list)
        self.assertEqual(admin3.instances()[0]["id"], new_id)