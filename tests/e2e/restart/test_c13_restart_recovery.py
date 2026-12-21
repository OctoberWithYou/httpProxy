"""TC-C13 (R-46): server restart auto-recovers desiredState=running instances, leaves stopped ones
stopped, keeps clients reconnecting automatically, and keeps the admin entry usable when one
instance fails to recover (port occupied).

Test-plan v1.1 matrix owner: qa-proxy (section 7.C, section 8.4 "重启恢复" and section 8.10).
"""
from __future__ import annotations

import sys
import time
import unittest
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[1]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE.parent / "proxy"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import _proxy_support as S  # noqa: E402
import harness  # noqa: E402
import runner  # noqa: E402


@runner.tag("resilience", "p1")
class TestC13RestartRecovery(S.ProxyCase):
    """TC-C13 (R-46): restart restores desired states and clients reconnect without manual action."""

    TC_ID = "TC-C13"
    REQUIREMENTS = ("R-46",)

    def test_scenario1_running_instance_recovers_client_reconnects_stopped_stays_stopped(self):
        target_a = self.start_target(name="c13-s1-a")
        target_b = self.start_target(name="c13-s1-b")
        server1 = self.start_server(label="c13-s1-first")
        api1 = self.new_api(server1)
        inst_a = self.make_instance(api1, target_a, start=True)
        inst_b = self.make_instance(api1, target_b)  # never started -> desiredState stopped
        iid_a, iid_b = inst_a["id"], inst_b["id"]
        pp_a, tp_a = inst_a["proxyPort"], inst_a["tunnelPort"]
        pp_b, tp_b = inst_b["proxyPort"], inst_b["tunnelPort"]
        client_a = self.connect_client(api1, inst_a, client_id="c13-s1-a", insecure=True, expect_count=1)
        pid_a = client_a.pid
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=6.0), 200)
        cfg_before = api1.get("/api/config").json()["values"]
        desired_before = {i["id"]: i["desiredState"] for i in api1.instances()}
        self.assertEqual(desired_before[iid_a], "running")
        self.assertEqual(desired_before[iid_b], "stopped")
        data_dir, admin_port = server1.data_dir, server1.admin_port

        # Restart recovery is exercised with an abrupt process termination: the TSE harness launches
        # children with CREATE_NEW_PROCESS_GROUP, and Windows cannot deliver CTRL_C_EVENT to a new
        # process group (the final RC server handles tokio ctrl_c but not CTRL_BREAK).  Real Ctrl+C
        # graceful shutdown (R-08) is independently verified by TSE (t111); here every API write is
        # already persisted, so a killed server must recover identically from desiredState/config.
        server1.kill_tree()
        self.assertFalse(server1.is_running())
        self.assertTrue(client_a.is_running(), "client must stay alive while the server restarts")

        restart_started = time.monotonic()
        server2 = self.start_server(data_dir=data_dir, admin_port=admin_port, label="c13-s1-second", health_timeout=12.0)
        api2 = self.new_api(server2)
        admin_elapsed = time.monotonic() - restart_started
        self.assertLessEqual(admin_elapsed, 10.5, f"admin entry not available within 10s of restart ({admin_elapsed:.2f}s)")

        # A becomes running and both ports are bound within 10s of the restart, without waiting for a client.
        recovered = self.wait_instance(
            api2, iid_a, lambda i: (i.get("status") or {}).get("state") == "running"
            and i.get("desiredState") == "running", timeout=10.0, what="instance A auto-recovered to running")
        self.assertLessEqual(time.monotonic() - restart_started, 11.5)
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp_a, timeout=2.0), "A proxyPort not listening after recovery")
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tp_a, timeout=1.0), "A tunnelPort not listening after recovery")
        self.assertEqual(recovered["tunnelToken"], inst_a["tunnelToken"])
        self.assertIsNone(recovered["status"]["lastError"])

        # B was never started and must remain stopped with neither port listening.
        b_after = self.get_instance(api2, iid_b)
        self.assertEqual(b_after["status"]["state"], "stopped", "a stopped instance must not be auto-started")
        self.assertEqual(b_after["desiredState"], "stopped")
        self.assertFalse(harness.tcp_connectable("127.0.0.1", pp_b, timeout=0.4), "B proxyPort unexpectedly listening")
        self.assertFalse(harness.tcp_connectable("127.0.0.1", tp_b, timeout=0.4), "B tunnelPort unexpectedly listening")

        # The SAME client process (untouched) reconnects automatically within 35s and data plane works.
        self.wait_connected(api2, iid_a, 1, timeout=35.0)
        self.assertTrue(client_a.is_running())
        self.assertEqual(client_a.pid, pid_a, "client process must not be restarted to reconnect")
        reply = self.proxy(recovered, "GET", "/ok", timeout=8.0)
        self.assertStatus(reply, 200, "request after server restart + client auto-reconnect")
        self.assertEqual(reply.body, b"0123456789")

        # desiredState / persisted config are identical before and after the restart.
        cfg_after = api2.get("/api/config").json()["values"]
        self.assertEqual(cfg_after, cfg_before, "persisted server config changed across restart")
        desired_after = {i["id"]: i["desiredState"] for i in api2.instances()}
        self.assertEqual(desired_after, desired_before)
        self.assertEqual({i["id"]: i["status"]["state"] for i in api2.instances()}[iid_b], "stopped")

    def test_scenario2_port_occupied_recovery_fails_but_admin_and_other_instance_stay_usable(self):
        target_a = self.start_target(name="c13-s2-a")
        target_b = self.start_target(name="c13-s2-b")
        server1 = self.start_server(label="c13-s2-first")
        api1 = self.new_api(server1)
        inst_a = self.make_instance(api1, target_a, start=True)
        inst_b = self.make_instance(api1, target_b, start=True)
        iid_a, iid_b = inst_a["id"], inst_b["id"]
        pp_a, tp_a = inst_a["proxyPort"], inst_a["tunnelPort"]
        data_dir, admin_port = server1.data_dir, server1.admin_port
        server1.kill_tree()  # abrupt stop: desiredState=running was already persisted on start

        with S.PortBlocker(tp_a):
            restart_started = time.monotonic()
            server2 = self.start_server(data_dir=data_dir, admin_port=admin_port, label="c13-s2-second",
                                        health_timeout=12.0)
            api2 = self.new_api(server2)
            self.assertLessEqual(time.monotonic() - restart_started, 10.5, "admin entry must be available within 10s")
            self.assertStatus(api2.get("/api/instances"), 200)
            self.assertStatus(server2.health(timeout=3.0), 200)

            # B recovers to running while A ends stopped + lastError with desiredState still running.
            def settled():
                r = api2.get("/api/instances")
                if r.status != 200:
                    return False
                by_id = {i["id"]: i for i in r.json()["items"]}
                a, b = by_id.get(iid_a), by_id.get(iid_b)
                if not a or not b:
                    return False
                if (b["status"]["state"] == "running" and a["status"]["state"] == "stopped"
                        and bool((a["status"].get("lastError") or "").strip())
                        and a["desiredState"] == "running" and b["desiredState"] == "running"):
                    return r.json()["items"]
                return False

            ok, value = harness.poll_until(settled, timeout=10.0, interval=0.1)
            if not ok:
                self.fail(f"post-restart states not reached within 10s: {api2.get('/api/instances').json()!r}")
            by_id = {i["id"]: i for i in value}
            a = by_id[iid_a]
            b = by_id[iid_b]
            self.assertEqual(a["desiredState"], "running", "failed auto-recovery must keep desiredState=running for manual retry")
            self.assertTrue(a["status"]["lastError"], "failed auto-recovery must record lastError")
            self.assertFalse(harness.tcp_connectable("127.0.0.1", pp_a, timeout=0.5),
                             "failed recovery must not leave a half-open proxyPort listener")
            self.assertTrue(harness.tcp_connectable("127.0.0.1", b["tunnelPort"], timeout=1.0), "B tunnelPort not restored")
            self.assertTrue(harness.tls_handshake_ok("127.0.0.1", b["proxyPort"], timeout=2.0), "B proxyPort not restored")

            # B actually serves traffic after restart (start a client for it).
            client_b = self.connect_client(api2, b, client_id="c13-s2-b", insecure=True, expect_count=1)
            self.assertStatus(self.proxy(b, "GET", "/ok", timeout=6.0), 200, "instance B serves after restart while A failed")

        # Releasing the port allows a manual start of A; its client then connects and serves.
        started = self.start_instance(api2, iid_a)
        self.assertEqual(started["status"]["state"], "running")
        self.assertEqual(started["desiredState"], "running")
        self.assertIsNone(started["status"]["lastError"])
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp_a, timeout=2.0))
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tp_a, timeout=1.0))
        client_a = self.connect_client(api2, started, client_id="c13-s2-a", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(started, "GET", "/ok", timeout=6.0), 200)
        self.assertTrue(client_b.is_running() and client_a.is_running())

    def test_scenario3_manually_stopped_instance_stays_stopped_after_restart_and_running_one_recovers(self):
        target_a = self.start_target(name="c13-s3-a")
        target_b = self.start_target(name="c13-s3-b")
        server1 = self.start_server(label="c13-s3-first")
        api1 = self.new_api(server1)
        inst_a = self.make_instance(api1, target_a, start=True)
        inst_b = self.make_instance(api1, target_b, start=True)
        iid_a, iid_b = inst_a["id"], inst_b["id"]
        pp_a, tp_a = inst_a["proxyPort"], inst_a["tunnelPort"]
        client_b = self.connect_client(api1, inst_b, client_id="c13-s3-b", insecure=True, expect_count=1)
        pid_b = client_b.pid
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=6.0), 200)
        # Manually stop A -> desiredState=stopped persisted; B keeps running.
        self.stop_instance(api1, iid_a)
        cfg_before = api1.get("/api/config").json()["values"]
        data_dir, admin_port = server1.data_dir, server1.admin_port
        server1.kill_tree()  # abrupt restart; see scenario 1 note (real Ctrl+C graceful exit is TSE R-08 scope)
        self.assertTrue(client_b.is_running())

        server2 = self.start_server(data_dir=data_dir, admin_port=admin_port, label="c13-s3-second", health_timeout=12.0)
        api2 = self.new_api(server2)
        # B (desired running) recovers and the old client reconnects automatically.
        self.wait_instance(api2, iid_b, lambda i: (i.get("status") or {}).get("state") == "running", timeout=10.0,
                           what="B auto-recovered")
        self.wait_connected(api2, iid_b, 1, timeout=35.0)
        self.assertTrue(client_b.is_running())
        self.assertEqual(client_b.pid, pid_b)
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=8.0), 200)

        # A stays stopped: no auto-start, no listeners, desiredState and config preserved.
        a_after = self.get_instance(api2, iid_a)
        self.assertEqual(a_after["status"]["state"], "stopped", "manually stopped instance must not auto-start")
        self.assertEqual(a_after["desiredState"], "stopped")
        self.assertFalse(harness.tcp_connectable("127.0.0.1", pp_a, timeout=0.4))
        self.assertFalse(harness.tcp_connectable("127.0.0.1", tp_a, timeout=0.4))
        self.assertEqual(api2.get("/api/config").json()["values"], cfg_before, "config values changed across restart")
        self.assertEqual({i["id"]: i["desiredState"] for i in api2.instances()},
                         {iid_a: "stopped", iid_b: "running"})
        # A can still be started manually after the restart.
        self.assertEqual(self.start_instance(api2, iid_a)["status"]["state"], "running")


if __name__ == "__main__":
    unittest.main(verbosity=2)
