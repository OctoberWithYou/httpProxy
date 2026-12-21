"""TC-C09 / TC-C14 / TC-C15：运行中更新（热字段/结构字段/原子性）、运行状态可观察（connectedClients/state/lastError/since）、
管理入口优先与无客户端可用性。断言来源：docs/api-contract.md §4.4、requirements R-42/R-47/R-48。
"""
from __future__ import annotations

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


@runner.tag("instance", "running_patch", "p1")
class TCC09RunningPatchTest(qa.QaCase):
    """TC-C09：running PATCH 热字段 ≤2s 生效、结构字段变化 409 INSTANCE_RUNNING 且旧目标继续服务、显式同值允许、
    只读/未知 422、冷热混合原子、stop 后改目标 start 生效（R-42）。"""

    TC_ID = "TC-C09"
    REQUIREMENTS = ("R-42",)

    def test_running_patch_hot_fields_structural_rejection_atomicity_and_retarget_after_stop(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        target_a = self.start_target()
        target_b = self.start_target()
        stack = self.start_stack(admin, name="rp-inst", target=target_a, connect=True)
        inst = stack["instance"]
        iid = inst["id"]
        p, t = stack["proxy_port"], stack["tunnel_port"]
        target_a.reset()
        target_b.reset()
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200)
        self.assertEqual(target_a.stats()["totalRequests"], 1)
        self.assertEqual(target_b.stats()["totalRequests"], 0)

        # Hot fields: name + ipWhitelist on a running instance apply to new requests within ≤2s.
        hot = admin.patch(f"/api/instances/{iid}", json_body={"name": "rp-n2", "ipWhitelist": ["127.0.0.1"]})
        self.assertStatus(hot, 200, "running PATCH of hot fields")
        self.assertEqual(hot.json()["name"], "rp-n2")
        self.assertEqual(hot.json()["ipWhitelist"], ["127.0.0.1"])
        self.assertEqual(hot.json()["status"]["state"], "running")
        ok, _ = harness.poll_until(lambda: self.stack_request(stack, "GET", "/ok").status == 200, timeout=3.0, interval=0.15)
        self.assertTrue(ok, "hot-field whitelist change must be effective for new requests within ≤2s")

        # Structural change while running -> 409 INSTANCE_RUNNING, atomic (name unchanged), old target still serves.
        hits_a_before = target_a.stats()["totalRequests"]
        bad = admin.patch(f"/api/instances/{iid}", json_body={"name": "rp-n3", "targetPort": target_b.port})
        body = self.assert_error(bad, 409, "INSTANCE_RUNNING")
        self.assertIn("message", body["error"])
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["name"], "rp-n2", "atomicity: name must not change when a structural field conflicts with running")
        self.assertEqual(reg["targetPort"], target_a.port)
        self.assertEqual(reg["status"]["state"], "running")
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200)
        self.assertGreater(target_a.stats()["totalRequests"], hits_a_before, "requests must still be forwarded to the old target")
        self.assertEqual(target_b.stats()["totalRequests"], 0, "new target must not receive traffic while the structural PATCH was rejected")

        # Explicitly submitting identical structural values is allowed, and hot fields in the same request apply.
        same = admin.patch(f"/api/instances/{iid}", json_body={
            "proxyPort": p, "tunnelPort": t, "targetScheme": "http", "targetHost": "127.0.0.1", "targetPort": target_a.port,
            "compressionLevel": 14,
        })
        self.assertStatus(same, 200, "same structural values are treated as unchanged")
        self.assertEqual(same.json()["compressionLevel"], 14)
        self.assertEqual(same.json()["status"]["state"], "running")

        # Read-only / unknown fields -> 422 with nothing changed.
        for payload in ({"id": str(uuid.uuid4())}, {"status": {"state": "stopped"}}, {"desiredState": "stopped"},
                        {"connectedClients": 0}, {"totallyUnknown": 1}):
            resp = admin.patch(f"/api/instances/{iid}", json_body=payload)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(next(iter(payload)), fields)
            reg = self.get_instance(admin, iid)
            self.assertEqual(reg["compressionLevel"], 14, "rejected PATCH must not alter existing hot fields")
            self.assertEqual(reg["name"], "rp-n2")
            self.assertEqual(reg["status"]["state"], "running")

        # Mixed hot+structural request: one structural conflict rejects the whole request (hot fields not applied).
        mixed = admin.patch(f"/api/instances/{iid}", json_body={
            "compressionLevel": 15, "ipWhitelist": ["10.0.0.0/8"], "targetPort": target_b.port,
        })
        self.assert_error(mixed, 409, "INSTANCE_RUNNING")
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["compressionLevel"], 14, "mixed request must be atomic: compressionLevel stays 14")
        self.assertEqual(reg["ipWhitelist"], ["127.0.0.1"], "mixed request must be atomic: whitelist stays unchanged")
        self.assertEqual(reg["targetPort"], target_a.port)
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200,
                          "old whitelist (127.0.0.1) must still allow the request after the rejected mixed PATCH")

        # Mixed hot+invalid request: 422, nothing applied.
        invalid_mixed = admin.patch(f"/api/instances/{iid}", json_body={"compressionLevel": 15, "ipWhitelist": ["not-a-cidr"]})
        self.assert_error(invalid_mixed, 422, "VALIDATION_FAILED")
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["compressionLevel"], 14)
        self.assertEqual(reg["ipWhitelist"], ["127.0.0.1"])

        # Stop -> retarget allowed -> start -> new requests go to target B only.
        self.assertStatus(admin.post(f"/api/instances/{iid}/stop"), 200)
        retarget = admin.patch(f"/api/instances/{iid}", json_body={"targetPort": target_b.port, "ipWhitelist": []})
        self.assertStatus(retarget, 200, "stopped instance accepts structural PATCH")
        self.assertEqual(retarget.json()["targetPort"], target_b.port)
        self.assertEqual(retarget.json()["desiredState"], "stopped")
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        self.wait_connected(admin, iid, 1, timeout=12.0)
        hits_a_final = target_a.stats()["totalRequests"]
        hits_b_final = target_b.stats()["totalRequests"]
        ok, last = harness.poll_until(lambda: self.stack_request(stack, "GET", "/ok").status == 200,
                                      timeout=4.0, interval=0.2)
        self.assertTrue(ok, f"request after retarget+restart must succeed, last={last!r}")
        self.assertGreater(target_b.stats()["totalRequests"], hits_b_final, "requests must be forwarded to the new target after restart")
        self.assertEqual(target_a.stats()["totalRequests"], hits_a_final, "old target must not receive traffic after retarget")


@runner.tag("instance", "status", "p1")
class TCC14RuntimeStatusTest(qa.QaCase):
    """TC-C14：connectedClients 1→2→1→0（≤2s）、state/desiredState/lastError/since 语义、失败启动可观察（R-47）。"""

    TC_ID = "TC-C14"
    REQUIREMENTS = ("R-47",)

    def test_connected_clients_and_state_transitions_are_observable(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        inst = qa.create_instance(admin, "status-inst", p, t, 9).json()
        iid = inst["id"]
        started = admin.post(f"/api/instances/{iid}/start")
        self.assertStatus(started, 200)
        reg = started.json()
        self.assertEqual(reg["status"]["state"], "running")
        self.assertEqual(reg["desiredState"], "running")
        self.assertIsNone(reg["status"]["lastError"])
        self.assertEqual(reg["status"]["connectedClients"], 0)
        since_running = self.assert_rfc3339(reg["status"]["since"], "since(running)")
        self.assert_near_now(reg["status"]["since"], tolerance=5.0)

        client_a = self.connect_client(admin, reg, client_id="qa-status-a", wait_connected=False)
        ok, _ = harness.poll_until(lambda: self.get_instance(admin, iid)["status"]["connectedClients"] == 1,
                                   timeout=3.0, interval=0.1)
        self.assertTrue(ok, "connectedClients must become 1 within ≤2s of client A authenticating")
        self.assertEqual(self.get_instance(admin, iid)["status"]["state"], "running")

        client_b = self.connect_client(admin, reg, client_id="qa-status-b", wait_connected=False)
        ok, _ = harness.poll_until(lambda: self.get_instance(admin, iid)["status"]["connectedClients"] == 2,
                                   timeout=3.0, interval=0.1)
        self.assertTrue(ok, f"connectedClients must become 2 within ≤2s of client B; status={self.get_instance(admin, iid)['status']!r}")
        self.assertEqual(self.get_instance(admin, iid)["status"]["state"], "running")

        # Force-kill A -> connectedClients drops to 1 within ≤2s.
        client_a.kill_tree()
        ok, last = harness.poll_until(lambda: self.get_instance(admin, iid)["status"]["connectedClients"] == 1,
                                      timeout=3.0, interval=0.1)
        self.assertTrue(ok, f"connectedClients must drop to 1 within ≤2s after killing client A; last={last!r}")

        # Kill B as well -> 0 while the instance stays running with lastError null and unchanged since.
        client_b.kill_tree()
        ok, _ = harness.poll_until(lambda: self.get_instance(admin, iid)["status"]["connectedClients"] == 0,
                                   timeout=3.0, interval=0.1)
        self.assertTrue(ok, "connectedClients must drop to 0 after killing the last client")
        after_kill = self.get_instance(admin, iid)
        self.assertEqual(after_kill["status"]["state"], "running")
        self.assertEqual(after_kill["desiredState"], "running")
        self.assertIsNone(after_kill["status"]["lastError"])
        self.assertEqual(after_kill["status"]["since"], reg["status"]["since"], "client churn must not change state since")

        # Stop: state stopped, connectedClients 0, lastError null, since advances.
        time.sleep(0.02)
        stopped = admin.post(f"/api/instances/{iid}/stop")
        self.assertStatus(stopped, 200)
        sbody = stopped.json()
        self.assertEqual(sbody["status"]["state"], "stopped")
        self.assertEqual(sbody["desiredState"], "stopped")
        self.assertEqual(sbody["status"]["connectedClients"], 0)
        self.assertIsNone(sbody["status"]["lastError"])
        since_stopped = self.assert_rfc3339(sbody["status"]["since"], "since(stopped)")
        self.assertGreater(since_stopped, since_running, "since must advance when the stable state changes")
        self.assertEqual(admin.get(f"/api/instances/{iid}").json(), sbody, "GET detail must equal the stop response object")

        # Failed start: state stopped, desiredState stopped, lastError non-null, connectedClients 0.
        blocker = qa.occupy_port(t)
        try:
            failed = admin.post(f"/api/instances/{iid}/start")
            self.assert_error(failed, 409, "PORT_IN_USE")
            reg_failed = self.get_instance(admin, iid)
            self.assertEqual(reg_failed["status"]["state"], "stopped")
            self.assertEqual(reg_failed["desiredState"], "stopped")
            self.assertTrue(reg_failed["status"]["lastError"], "failed start must expose a non-null lastError")
            self.assertEqual(reg_failed["status"]["connectedClients"], 0)
            self.assert_near_now(reg_failed["status"]["since"], tolerance=6.0, what="since after failed start")
        finally:
            qa.release_socket(blocker)
        # Successful start clears lastError and flips state; since advances again.
        time.sleep(0.02)
        restarted = admin.post(f"/api/instances/{iid}/start")
        self.assertStatus(restarted, 200, "start succeeds once the port is free")
        rbody = restarted.json()
        self.assertEqual(rbody["status"]["state"], "running")
        self.assertEqual(rbody["desiredState"], "running")
        self.assertIsNone(rbody["status"]["lastError"], "successful start must clear lastError")
        self.assertEqual(rbody["status"]["connectedClients"], 0)
        self.assertGreater(qa.parse_ts(rbody["status"]["since"]), qa.parse_ts(sbody["status"]["since"]))


@runner.tag("instance", "recovery", "p1")
class TCC15AdminAvailabilityTest(qa.QaCase):
    """TC-C15（协作口径）：预置 desired running 实例（含端口被占）重启后 ≤10s 可登录、列表 ≤2s、无需任何客户端时管理面全可用（R-48）。"""

    TC_ID = "TC-C15"
    REQUIREMENTS = ("R-48",)

    def test_admin_surface_available_without_clients_and_during_partial_recovery(self):
        server = self.start_api_server()
        admin = self.admin(server)
        a = qa.create_instance(admin, "recover-a", self.ports.lease(), self.ports.lease(), 9).json()
        b = qa.create_instance(admin, "recover-b", self.ports.lease(), self.ports.lease(), 9).json()
        for inst in (a, b):
            self.assertStatus(admin.post(f"/api/instances/{inst['id']}/start"), 200)
        self.assertEqual(self.get_instance(admin, b["id"])["status"]["connectedClients"], 0)
        server.stop_self(timeout=10.0)

        # Occupy A's tunnelPort so its automatic recovery must fail; B should recover normally.
        blocker = qa.occupy_port(a["tunnelPort"])
        try:
            t0 = time.monotonic()
            restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port,
                                              health_timeout=10.0, label="server-recovery")
            boot_elapsed = time.monotonic() - t0
            self.assertLessEqual(boot_elapsed, 10.0, f"management entry must be reachable within ≤10s with recovering instances, took {boot_elapsed:.2f}s")

            t1 = time.monotonic()
            admin2 = self.admin(restarted)
            listing = admin2.get("/api/instances")
            list_elapsed = time.monotonic() - t1
            self.assertStatus(listing, 200, "instances list must be served during recovery")
            self.assertLessEqual(list_elapsed, 2.0, f"login + GET /api/instances must return within ≤2s, took {list_elapsed:.2f}s")
            self.assertEqual({i["name"] for i in listing.json()["items"]}, {"recover-a", "recover-b"})

            # B auto-recovers to running without any client connected.
            rb = self.wait_instance_state(admin2, b["id"], "running", timeout=12.0)
            self.assertEqual(rb["desiredState"], "running")
            self.assertEqual(rb["status"]["connectedClients"], 0)
            # A failed to recover: stopped + lastError, desiredState remains running (retry/manual start later).
            ok, last = harness.poll_until(
                lambda: (lambda r: r["status"]["state"] == "stopped" and bool(r["status"]["lastError"]) and r["desiredState"] == "running")(
                    self.get_instance(admin2, a["id"])),
                timeout=12.0, interval=0.15,
            )
            self.assertTrue(ok, f"A (occupied port) must end stopped with lastError and desiredState=running: {last!r}")

            # Every management surface works with zero clients connected.
            for path in ("/api/config", "/api/metrics/snapshot", "/api/logs?limit=20", "/api/audit?limit=20", "/api/bans"):
                resp = admin2.get(path)
                self.assertStatus(resp, 200, f"GET {path} must work without any client connected")
            # Instance start/stop are usable from the management API right now (B stop/start cycle).
            self.assertStatus(admin2.post(f"/api/instances/{b['id']}/stop"), 200)
            self.assertEqual(self.get_instance(admin2, b["id"])["status"]["state"], "stopped")
            self.assertStatus(admin2.post(f"/api/instances/{b['id']}/start"), 200)
        finally:
            qa.release_socket(blocker)
        # After freeing the port, A can be started manually (admin plane remains fully functional).
        started_a = admin2.post(f"/api/instances/{a['id']}/start")
        self.assertStatus(started_a, 200, "after releasing the occupied port, manual start must succeed")
        ra = started_a.json()
        self.assertEqual(ra["status"]["state"], "running")
        self.assertIsNone(ra["status"]["lastError"])
        # A fresh client-less request to /api/config still works after recovery.
        self.assertStatus(admin2.get("/api/config"), 200)