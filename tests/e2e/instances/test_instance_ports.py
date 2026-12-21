"""TC-C04 / TC-C05：端口唯一性与冲突（实例间/实例内/adminPort/CLI 覆盖/删除后复用）、目标校验与"不探测"（R-37、R-38）。"""
from __future__ import annotations

import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402


def _fields(body: dict) -> list[str]:
    return [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]


@runner.tag("instance", "ports", "p0")
class TCC04PortConflictTest(qa.QaCase):
    """TC-C04：创建/PATCH/adminPort 冲突 409 PORT_CONFLICT、实例内同端口 422、停止仍占位、删除可复用、CLI 覆盖参与冲突（R-37）。"""

    TC_ID = "TC-C04"
    REQUIREMENTS = ("R-37",)

    def test_conflicts_between_instances_admin_port_and_atomic_patch(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p_a, t_a = self.ports.lease(), self.ports.lease()
        a = qa.create_instance(admin, "ports-a", p_a, t_a, 9)
        self.assertStatus(a, 201)
        aid = a.json()["id"]
        fresh_p, fresh_t = self.ports.lease(), self.ports.lease()

        conflicts = [
            ("proxyPort", p_a, "proxyPort"), ("tunnelPort", t_a, "tunnelPort"),
            ("proxyPort", t_a, "proxyPort"), ("tunnelPort", p_a, "tunnelPort"),
            ("proxyPort", server.admin_port, "proxyPort"), ("tunnelPort", server.admin_port, "tunnelPort"),
        ]
        for field, value, expected_field in conflicts:
            payload = {"name": qa.unique("conflict"), "proxyPort": fresh_p, "tunnelPort": fresh_t,
                       "targetHost": "127.0.0.1", "targetPort": 9}
            payload[field] = value
            resp = admin.post("/api/instances", json_body=payload)
            body = self.assert_error(resp, 409, "PORT_CONFLICT")
            self.assertIn(expected_field, _fields(body), f"{field}={value} conflict must point at {expected_field}: {body!r}")
        self.assertEqual(len(admin.instances()), 1, "conflicting creates must not add instances")

        # Same-instance proxyPort == tunnelPort is a validation error (422) pointing at tunnelPort.
        same = admin.post("/api/instances", json_body={
            "name": qa.unique("sameport"), "proxyPort": fresh_p, "tunnelPort": fresh_p,
            "targetHost": "127.0.0.1", "targetPort": 9,
        })
        body = self.assert_error(same, 422, "VALIDATION_FAILED")
        self.assertIn("tunnelPort", _fields(body), f"proxyPort==tunnelPort must be reported on tunnelPort: {body!r}")
        self.assertEqual(len(admin.instances()), 1)

        # Explicitly submitting unchanged structural values is allowed.
        unchanged = admin.patch(f"/api/instances/{aid}", json_body={
            "proxyPort": p_a, "tunnelPort": t_a, "targetScheme": "http", "targetHost": "127.0.0.1", "targetPort": 9, "name": "ports-a2",
        })
        self.assertStatus(unchanged, 200, "explicitly submitting same structural values is not a modification")
        self.assertEqual(unchanged.json()["name"], "ports-a2")

        # PATCH port conflict is rejected as a whole (name must not change either).
        b_p, b_t = self.ports.lease(), self.ports.lease()
        b = qa.create_instance(admin, "ports-b", b_p, b_t, 9)
        self.assertStatus(b, 201)
        bid = b.json()["id"]
        bad_patch = admin.patch(f"/api/instances/{bid}", json_body={"proxyPort": p_a, "name": "b-renamed"})
        body = self.assert_error(bad_patch, 409, "PORT_CONFLICT")
        self.assertIn("proxyPort", _fields(body))
        reg_b = self.get_instance(admin, bid)
        self.assertEqual(reg_b["name"], "ports-b", "atomic PATCH: name must not change when a port conflicts")
        self.assertEqual(reg_b["proxyPort"], b_p)
        bad_patch2 = admin.patch(f"/api/instances/{bid}", json_body={"tunnelPort": t_a, "compressionLevel": 18})
        body = self.assert_error(bad_patch2, 409, "PORT_CONFLICT")
        self.assertIn("tunnelPort", _fields(body))
        reg_b = self.get_instance(admin, bid)
        self.assertEqual(reg_b["compressionLevel"], 12, "atomic PATCH: compressionLevel must not change when tunnelPort conflicts")
        self.assertEqual(reg_b["tunnelPort"], b_t)

        # PATCH /api/config adminPort equal to an instance port -> 409 PORT_CONFLICT, no partial change.
        cfg_before = admin.get("/api/config").json()["values"]
        cfg_bad = admin.patch("/api/config", json_body={"adminPort": p_a, "logLevel": "debug"})
        body = self.assert_error(cfg_bad, 409, "PORT_CONFLICT")
        self.assertIn("adminPort", _fields(body))
        cfg_after = admin.get("/api/config").json()["values"]
        self.assertEqual(cfg_after["adminPort"], cfg_before["adminPort"], "conflicting adminPort must not be persisted")
        self.assertEqual(cfg_after["logLevel"], "info", "atomic config PATCH: sibling logLevel must not be applied")
        # Conflict with an instance's tunnelPort via adminPort too.
        cfg_bad2 = admin.patch("/api/config", json_body={"adminPort": t_a})
        self.assert_error(cfg_bad2, 409, "PORT_CONFLICT")

    def test_stopped_instance_ports_stay_reserved_and_are_reusable_after_delete(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        a = qa.create_instance(admin, "reserved-a", p, t, 9)
        self.assertStatus(a, 201)
        aid = a.json()["id"]
        self.assertEqual(a.json()["status"]["state"], "stopped")
        # Stopped instances still own their configured ports.
        for field, value in (("proxyPort", p), ("tunnelPort", t), ("tunnelPort", p), ("proxyPort", t)):
            payload = {"name": qa.unique("blocked"), "proxyPort": self.ports.lease(), "tunnelPort": self.ports.lease(),
                       "targetHost": "127.0.0.1", "targetPort": 9}
            payload[field] = value
            resp = admin.post("/api/instances", json_body=payload)
            body = self.assert_error(resp, 409, "PORT_CONFLICT")
            self.assertIn(field, _fields(body))
        self.assertEqual(len(admin.instances()), 1)

        self.assertStatus(admin.delete(f"/api/instances/{aid}"), 204)
        c = qa.create_instance(admin, "reused-ports", p, t, 9)
        self.assertStatus(c, 201, "ports must be reusable after the owning instance is deleted")
        self.assertEqual((c.json()["proxyPort"], c.json()["tunnelPort"]), (p, t))

    def test_cli_admin_port_and_persisted_admin_port_participate_in_conflicts(self):
        server = self.start_api_server()  # --admin-port <lease>; persisted values.adminPort stays 9443
        admin = self.admin(server)
        admin_p = server.admin_port
        self.assertNotEqual(admin_p, 9443)
        for field, value in (("proxyPort", admin_p), ("tunnelPort", admin_p)):
            payload = {"name": qa.unique("cli-conflict"), "proxyPort": self.ports.lease(), "tunnelPort": self.ports.lease(),
                       "targetHost": "127.0.0.1", "targetPort": 9}
            payload[field] = value
            body = self.assert_error(admin.post("/api/instances", json_body=payload), 409, "PORT_CONFLICT")
            self.assertIn(field, _fields(body), f"CLI-overridden adminPort {admin_p} must participate in {field} conflict")
        # Persisted values.adminPort (9443, pending restart) also conflicts.
        pending_conflict = qa.create_instance(admin, qa.unique("pending-conflict"), 9443, self.ports.lease(), 9)
        body = self.assert_error(pending_conflict, 409, "PORT_CONFLICT")
        self.assertIn("proxyPort", _fields(body), "values.adminPort (pending restart) must participate in port conflicts")

        # Change persisted adminPort to another free port Q: 9443 becomes free for instances, Q becomes reserved.
        q = self.ports.lease()
        self.assertNotEqual(q, 9443)
        resp = admin.patch("/api/config", json_body={"adminPort": q})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["values"]["adminPort"], q)
        self.assertEqual(resp.json()["effective"]["adminPort"], admin_p)
        self.assertIn("adminPort", resp.json()["pendingRestart"])
        q_conflict = qa.create_instance(admin, qa.unique("q-conflict"), q, self.ports.lease(), 9)
        body = self.assert_error(q_conflict, 409, "PORT_CONFLICT")
        self.assertIn("proxyPort", _fields(body))
        freed = qa.create_instance(admin, "uses-9443", 9443, self.ports.lease(), 9)
        self.assertStatus(freed, 201, "with persisted adminPort != 9443 and no CLI override at 9443 the port is available")
        self.assertEqual(freed.json()["proxyPort"], 9443)


@runner.tag("instance", "validation", "p1")
class TCC05TargetValidationTest(qa.QaCase):
    """TC-C05：目标不探测（无监听也创建/启动 running，代理 502 BAD_GATEWAY）与 targetHost/targetScheme 校验（R-38）。"""

    TC_ID = "TC-C05"
    REQUIREMENTS = ("R-38",)

    def test_unreachable_target_creates_and_starts_and_proxy_returns_502(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        closed_port = self.ports.lease()  # leased, deliberately never listened on
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "unreachable-target", p, t, closed_port)
        self.assertStatus(created, 201, "target reachability must not be checked at create time")
        inst = created.json()
        iid = inst["id"]
        started = admin.post(f"/api/instances/{iid}/start")
        self.assertStatus(started, 200, "start must succeed without probing the target")
        self.assertEqual(started.json()["status"]["state"], "running")
        self.assertIsNone(started.json()["status"]["lastError"])
        self.connect_client(admin, started.json(), client_id="qa-unreachable")
        self.wait_connected(admin, iid, 1)
        resp = http_raw.https_get(p, "/ok", timeout=15.0)
        body = self.assert_error(resp, 502, "BAD_GATEWAY")
        self.assertTrue(body["error"]["message"])
        for forbidden in ("panicked", ".rs:", "127.0.0.1:" + str(closed_port), "stack"):
            self.assertNotIn(forbidden, resp.text(), f"proxy error must not leak internals ({forbidden!r})")
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["status"]["state"], "running", "a 502 from an unreachable target must not stop the instance")
        self.assertEqual(reg["status"]["connectedClients"], 1)
        self.assertEqual(reg["targetPort"], closed_port)

    def test_target_host_and_scheme_validation_matrix(self):
        server = self.start_api_server()
        admin = self.admin(server)
        for host in ("localhost", "::1", "127.0.0.1"):
            resp = qa.create_instance(admin, qa.unique("valid-host"), self.ports.lease(), self.ports.lease(), 9, target_host=host)
            self.assertStatus(resp, 201, f"legal targetHost {host!r} must be accepted")
        https_ok = qa.create_instance(admin, qa.unique("valid-https"), self.ports.lease(), self.ports.lease(), 443,
                                      target_host="localhost", targetScheme="https")
        self.assertStatus(https_ok, 201, "targetScheme=https is legal even if nothing listens yet")
        count = len(admin.instances())
        for bad in ("", "https://example.com", "example.com/path", "a b", "[::1]", "example.com:80", "host?q=1", "user@host"):
            resp = qa.create_instance(admin, qa.unique("bad-host"), self.ports.lease(), self.ports.lease(), 9, target_host=bad)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            self.assertIn("targetHost", _fields(body), f"invalid targetHost {bad!r} must be reported by field")
        for bad in ("ftp", "HTTP", "HTTPS", "ws", 1, None):
            resp = qa.create_instance(admin, qa.unique("bad-scheme"), self.ports.lease(), self.ports.lease(), 9, targetScheme=bad)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            self.assertIn("targetScheme", _fields(body), f"invalid targetScheme {bad!r} must be reported by field")
        self.assertEqual(len(admin.instances()), count, "invalid target configurations must not create instances")