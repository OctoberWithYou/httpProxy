"""TC-C06/C07/C08/C11/C12/C15/C16: instance runtime lifecycle, ports, concurrency.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-39, R-40, R-41, R-44,
R-45, R-48, R-49 (see docs/test-plan.md section 7.C and section 8.4).
"""
from __future__ import annotations

import socket
import sys
import threading
import time
import unittest
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[1]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import _proxy_support as S  # noqa: E402
import harness  # noqa: E402
import http_raw  # noqa: E402
import probes  # noqa: E402
import runner  # noqa: E402


@runner.tag("instance", "proxy", "p0")
class TestC06StartReady(S.ProxyCase):
    """TC-C06 (R-39): start becomes ready without waiting for clients and is idempotent."""

    TC_ID = "TC-C06"
    REQUIREMENTS = ("R-39",)

    def test_start_ready_without_client_and_idempotent(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target)
        iid, proxy_port, tunnel_port = inst["id"], inst["proxyPort"], inst["tunnelPort"]

        resp = api.post(f"/api/instances/{iid}/start")
        self.assertStatus(resp, 200, "start without client")
        started = resp.json()
        status = started["status"]
        self.assertEqual(status["state"], "running", f"start must not wait for clients: {status!r}")
        self.assertEqual(status["connectedClients"], 0, f"fresh instance has no clients: {status!r}")
        self.assertEqual(started["desiredState"], "running")
        since = status["since"]
        self.assertIsInstance(since, str)

        # By the time start returns both listeners must already be bound.
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", proxy_port, timeout=2.0),
                        "proxyPort must accept TLS immediately after start returns")
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tunnel_port, timeout=1.0),
                        "tunnelPort must be connectable immediately after start returns")

        started_at = time.monotonic()
        reply = self.proxy(started, "GET", "/ok", timeout=3.0)
        elapsed = time.monotonic() - started_at
        self.assert_proxy_error(reply, 503, "NO_CLIENT_CONNECTED")
        self.assertLessEqual(elapsed, 2.0, f"no-client 503 must not hang (took {elapsed:.2f}s)")
        self.assertEqual(target.stats()["totalRequests"], 0, "no-client request must not reach the target")

        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running")
        self.assertEqual(current["status"]["connectedClients"], 0)
        self.assertEqual(target.stats()["totalRequests"], 0)

        # Running -> start again is idempotent: 200, same since, no port rebind, tunnel untouched.
        again = api.post(f"/api/instances/{iid}/start")
        self.assertStatus(again, 200, "idempotent start")
        again_body = again.json()
        self.assertEqual(again_body["status"]["state"], "running")
        self.assertEqual(again_body["status"]["since"], since, "idempotent start must not change since")
        self.assertEqual(again_body["tunnelToken"], started["tunnelToken"])
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", proxy_port, timeout=2.0))
        self.assert_proxy_error(self.proxy(started, "GET", "/ok", timeout=3.0), 503, "NO_CLIENT_CONNECTED")


@runner.tag("instance", "p1")
class TestC07StartFailureAtomicity(S.ProxyCase):
    """TC-C07 (R-40): failed start is atomic and reports PORT_IN_USE with details."""

    TC_ID = "TC-C07"
    REQUIREMENTS = ("R-40",)

    def test_start_fails_atomically_on_tunnel_port_conflict_and_other_instance_unaffected(self):
        target_c = self.start_target()
        server = self.start_server()
        api = self.new_api(server)

        # A healthy, running instance C with a client acts as the isolation control.
        inst_c = self.make_instance(api, target_c, start=True)
        client_c = self.connect_client(api, inst_c)
        self.assertStatus(self.proxy(inst_c, "GET", "/ok"), 200)

        target_a = self.start_target()
        inst_a = self.make_instance(api, target_a)
        iid, proxy_port, tunnel_port = inst_a["id"], inst_a["proxyPort"], inst_a["tunnelPort"]

        with S.PortBlocker(tunnel_port):
            failed = api.post(f"/api/instances/{iid}/start")
            self.assertStatus(failed, 409, "start with occupied tunnelPort")
            body = failed.json()
            self.assertEqual(body.get("error", {}).get("code"), "PORT_IN_USE")
            details = body["error"].get("details") or []
            fields = {d.get("field") for d in details if isinstance(d, dict)}
            self.assertIn("tunnelPort", fields, f"details must name tunnelPort: {details!r}")
            inst = self.get_instance(api, iid)
            self.assertEqual(inst["status"]["state"], "stopped")
            self.assertEqual(inst["desiredState"], "stopped")
            self.assertIsInstance(inst["status"]["lastError"], str)
            self.assertTrue(inst["status"]["lastError"].strip(), "lastError must explain the failed start")
            self.assertEqual(inst["status"]["connectedClients"], 0)

            # No half-open listener may remain on the port that was free.
            self.assertTrue(harness.tcp_refused("127.0.0.1", proxy_port, timeout=5.0),
                            "proxyPort must not remain bound after failed start")
            # Other running instance and the admin plane are unaffected.
            self.assertStatus(self.proxy(inst_c, "GET", "/ok"), 200, "running instance C during A failure")
            self.assertEqual(self.get_instance(api, inst_c["id"])["status"]["connectedClients"], 1)
            self.assertStatus(api.get("/api/instances"), 200)
            self.assertStatus(server.health(), 200)

        # Audit records the failed start with errorCode=PORT_IN_USE.
        events = api.audit(action="instance.start", result="failure")
        matched = [e for e in events if e.get("target") == f"instance:{iid}"
                   and (e.get("detail") or {}).get("errorCode") == "PORT_IN_USE"]
        self.assertTrue(matched, f"missing instance.start failure audit with PORT_IN_USE: {events!r}")

        # After the external listener goes away start succeeds on the very same ports.
        restarted = self.start_instance(api, iid)
        self.assertEqual(restarted["status"]["state"], "running")
        self.assertEqual(restarted["desiredState"], "running")
        self.assertIsNone(restarted["status"]["lastError"], "successful start must clear lastError")
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tunnel_port, timeout=1.0))
        self.assertTrue(client_c.is_running())

    def test_start_fails_when_proxy_port_or_both_ports_occupied(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)

        # Symmetric case: proxyPort occupied.
        inst_p = self.make_instance(api, target)
        iid_p, pp, tp = inst_p["id"], inst_p["proxyPort"], inst_p["tunnelPort"]
        with S.PortBlocker(pp):
            resp = api.post(f"/api/instances/{iid_p}/start")
            self.assertStatus(resp, 409)
            self.assertEqual(resp.json()["error"]["code"], "PORT_IN_USE")
            fields = {d.get("field") for d in resp.json()["error"].get("details", []) if isinstance(d, dict)}
            self.assertIn("proxyPort", fields, f"details must name proxyPort: {resp.json()!r}")
            inst = self.get_instance(api, iid_p)
            self.assertEqual(inst["status"]["state"], "stopped")
            self.assertEqual(inst["desiredState"], "stopped")
            self.assertTrue(inst["status"]["lastError"])
            self.assertTrue(harness.tcp_refused("127.0.0.1", tp, timeout=5.0),
                            "tunnelPort must not remain bound after proxyPort bind failure")
        self.assertEqual(self.start_instance(api, iid_p)["status"]["state"], "running")
        self.stop_instance(api, iid_p)

        # Both ports occupied -> one 409 naming both, still nothing left listening.
        inst_b = self.make_instance(api, target)
        iid_b, pp_b, tp_b = inst_b["id"], inst_b["proxyPort"], inst_b["tunnelPort"]
        with S.PortBlocker(pp_b), S.PortBlocker(tp_b):
            resp = api.post(f"/api/instances/{iid_b}/start")
            self.assertStatus(resp, 409)
            self.assertEqual(resp.json()["error"]["code"], "PORT_IN_USE")
            fields = {d.get("field") for d in resp.json()["error"].get("details", []) if isinstance(d, dict)}
            # Contract R-40 requires details to name an occupied port; implementations may stop at the
            # first failed bind (proxyPort is attempted before tunnelPort), so require a non-empty
            # intersection with the two genuinely occupied fields rather than both at once.
            self.assertTrue(fields & {"proxyPort", "tunnelPort"},
                            f"details must point at an occupied port: {resp.json()!r}")
            inst = self.get_instance(api, iid_b)
            self.assertEqual(inst["status"]["state"], "stopped")
            self.assertEqual(inst["desiredState"], "stopped")
            self.assertTrue(inst["status"]["lastError"])
        self.assertEqual(self.start_instance(api, iid_b)["status"]["state"], "running")


@runner.tag("instance", "p0")
class TestC08StopAndGrace(S.ProxyCase):
    """TC-C08 (R-41): stop with in-flight request, grace period, port release, idempotency."""

    TC_ID = "TC-C08"
    REQUIREMENTS = ("R-41",)

    def test_stop_aborts_inflight_within_grace_releases_ports_and_client_recovers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
        client = self.connect_client(api, inst)
        self.assertStatus(self.proxy(inst, "GET", "/ok"), 200)

        result: dict = {}

        def in_flight():
            started = time.monotonic()
            try:
                result["resp"] = self.proxy(inst, "GET", "/hang?gate=stopg&maxWaitMs=15000", timeout=12.0)
                result["error"] = None
            except Exception as exc:  # noqa: BLE001 - interrupted request may surface as connection error
                result["error"] = exc
            result["elapsed"] = time.monotonic() - started

        worker = threading.Thread(target=in_flight, daemon=True)
        worker.start()
        try:
            self.wait_target_requests(target, "/hang", 1, timeout=5.0)
            before_since = self.get_instance(api, iid)["status"]["since"]

            started_stop = time.monotonic()
            stop_resp = api.post(f"/api/instances/{iid}/stop")
            stop_elapsed = time.monotonic() - started_stop
            self.assertStatus(stop_resp, 200, "stop with in-flight request")
            self.assertLessEqual(stop_elapsed, 4.0,
                                 f"stop must finish within 3s grace + 1s (took {stop_elapsed:.2f}s)")
            stopped = stop_resp.json()
            status = stopped["status"]
            self.assertEqual(status["state"], "stopped")
            self.assertEqual(status["connectedClients"], 0)
            self.assertEqual(stopped["desiredState"], "stopped")
            self.assertIsNone(status["lastError"], "successful stop must clear lastError")
            self.assertNotEqual(status["since"], before_since, "stop must update since")
            since_stopped = status["since"]
        finally:
            target.release("stopg")

        worker.join(timeout=5.0)
        self.assertFalse(worker.is_alive(), "in-flight downstream request was not terminated by stop")
        if result.get("error") is None:
            resp = result["resp"]
            self.assertNotEqual(resp.status, 200, f"in-flight /hang must not complete with 200: {resp!r}")
            self.assertGreaterEqual(resp.status, 500, f"in-flight request should end with an error/interruption: {resp!r}")

        # Returned from stop => both ports are closed and refused (not a 503).
        self.assertTrue(harness.tcp_refused("127.0.0.1", pp, timeout=5.0), "proxyPort still accepting after stop")
        self.assertTrue(harness.tcp_refused("127.0.0.1", tp, timeout=5.0), "tunnelPort still accepting after stop")

        # stopped -> stop is idempotent and keeps since.
        second = api.post(f"/api/instances/{iid}/stop")
        self.assertStatus(second, 200, "idempotent stop")
        self.assertEqual(second.json()["status"]["state"], "stopped")
        self.assertEqual(second.json()["status"]["since"], since_stopped, "idempotent stop must keep since")

        # desiredState=stopped is persisted (restart must not auto-start it).
        persisted = harness.read_json(server.path("instances.json"))
        entry = [i for i in persisted["instances"] if i["id"] == iid][0]
        self.assertEqual(entry["desiredState"], "stopped")

        # Audit instance.stop success.
        events = api.audit(action="instance.stop", result="success")
        self.assertTrue(any(e.get("target") == f"instance:{iid}" for e in events),
                        f"missing instance.stop audit: {events!r}")

        # The client process must survive the stop and automatically recover after start.
        self.assertTrue(client.is_running(), "client process must not exit when its instance stops")
        restarted = self.start_instance(api, iid)
        self.assertEqual(restarted["status"]["state"], "running")
        self.assertEqual(restarted["desiredState"], "running")
        self.assertEqual(restarted["status"]["connectedClients"], 0)
        self.wait_connected(api, iid, 1, timeout=15.0)
        self.assertTrue(client.is_running(), "client must be the same live process after reconnect")
        reply = self.proxy(restarted, "GET", "/ok", timeout=10.0)
        self.assertStatus(reply, 200, "request after stop/start + auto reconnect")
        self.assertEqual(reply.body, b"0123456789")


@runner.tag("instance", "p1")
class TestC11PortExclusionAndReuse(S.ProxyCase):
    """TC-C11 (R-44): runtime port exclusion, release after stop and reuse after delete."""

    TC_ID = "TC-C11"
    REQUIREMENTS = ("R-44",)

    def test_external_listener_blocks_start_then_stop_frees_ports_for_external_bind(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]

        with S.PortBlocker(pp):
            resp = api.post(f"/api/instances/{iid}/start")
            self.assertStatus(resp, 409, "proxyPort occupied")
            self.assertEqual(resp.json()["error"]["code"], "PORT_IN_USE")
        # Released -> start succeeds.
        running = self.start_instance(api, iid)
        self.assertEqual(running["status"]["state"], "running")
        # Stop returns only after both listeners are gone -> an external process can bind immediately.
        stopped = self.stop_instance(api, iid)
        self.assertEqual(stopped["status"]["state"], "stopped")
        for port in (pp, tp):
            with S.PortBlocker(port):
                pass  # binding succeeds => port was released
        # And the instance can be started again on the same ports.
        self.assertEqual(self.start_instance(api, iid)["status"]["state"], "running")

    def test_delete_then_recreate_same_ports_and_admin_port_conflict(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        first = self.make_instance(api, target, start=True)
        iid, pp, tp = first["id"], first["proxyPort"], first["tunnelPort"]
        self.stop_instance(api, iid)
        self.delete_instance(api, iid)
        self.assertStatus(api.get(f"/api/instances/{iid}"), 404)

        # Same proxyPort/tunnelPort can be reused by a new instance and started.
        second = self.make_instance(api, target, proxyPort=pp, tunnelPort=tp, start=True)
        self.assertEqual(second["status"]["state"], "running")
        self.assertStatus(self.proxy(second, "GET", "/ok", timeout=5.0), 503, "no client yet")
        self.stop_instance(api, second["id"])

        # While the admin listener is running no instance may claim its effective adminPort.
        admin_port = server.admin_port
        other = self.ports.lease(dual=True)
        resp = api.post("/api/instances", json_body={
            "name": self.next_name("clash"), "proxyPort": admin_port, "tunnelPort": other,
            "targetHost": "127.0.0.1", "targetPort": target.port,
        })
        self.assertStatus(resp, 409, "instance proxyPort == effective adminPort")
        self.assertEqual(resp.json()["error"]["code"], "PORT_CONFLICT")
        fields = {d.get("field") for d in resp.json()["error"].get("details", []) if isinstance(d, dict)}
        self.assertIn("proxyPort", fields, f"409 details should name proxyPort: {resp.json()!r}")

        resp2 = api.post("/api/instances", json_body={
            "name": self.next_name("clash"), "proxyPort": self.ports.lease(dual=True), "tunnelPort": admin_port,
            "targetHost": "127.0.0.1", "targetPort": target.port,
        })
        self.assertStatus(resp2, 409, "instance tunnelPort == effective adminPort")
        self.assertEqual(resp2.json()["error"]["code"], "PORT_CONFLICT")
        fields2 = {d.get("field") for d in resp2.json()["error"].get("details", []) if isinstance(d, dict)}
        self.assertIn("tunnelPort", fields2, f"409 details should name tunnelPort: {resp2.json()!r}")

        # PATCH adminPort must also conflict with any persisted instance port.
        clash_ports = {second["proxyPort"], second["tunnelPort"]}
        target_port = second["proxyPort"] if second["proxyPort"] != server.admin_port else second["tunnelPort"]
        if target_port != server.admin_port:
            conflict = api.patch("/api/config", json_body={"adminPort": target_port})
            self.assertStatus(conflict, 409, "PATCH adminPort to an instance port")
            self.assertEqual(conflict.json()["error"]["code"], "PORT_CONFLICT")
            fields3 = {d.get("field") for d in conflict.json()["error"].get("details", []) if isinstance(d, dict)}
            self.assertIn("adminPort", fields3, f"409 details should name adminPort: {conflict.json()!r}")
        self.assertIn(second["proxyPort"], clash_ports)


@runner.tag("proxy", "p0")
class TestC12MultiInstanceIsolation(S.ProxyCase):
    """TC-C12 (R-45): three independent instances, fault isolation, cross-instance token rejected."""

    TC_ID = "TC-C12"
    REQUIREMENTS = ("R-45",)

    def test_three_instances_isolated_under_stop_delete_failure_and_client_kill(self):
        targets = {name: self.start_target(name=f"target-{name}") for name in ("A", "B", "C")}
        server = self.start_server()
        api = self.new_api(server)
        insts = {}
        clients = {}
        for name in ("A", "B", "C"):
            inst = self.make_instance(api, targets[name], name=f"multi-{name}-{S.secrets.token_hex(2)}", start=True)
            insts[name] = inst
            clients[name] = self.connect_client(api, inst, client_id=f"multi-{name}")

        # Each proxyPort reaches only its own configured target.
        for name in ("A", "B", "C"):
            reply = self.proxy(insts[name], "GET", f"/echo?inst={name}", timeout=5.0)
            self.assertStatus(reply, 200, f"instance {name} echo")
            data = reply.json()
            self.assertEqual(data["rawTarget"], f"/echo?inst={name}")
            self.assertEqual(data["host"], f"127.0.0.1:{targets[name].port}",
                             f"instance {name} must rewrite Host to its own target authority")
            self.assertEqual(targets[name].stats()["totalRequests"], 1, f"target {name} should see exactly one request")
            # MockTarget keys hits by parsed path (query excluded); the raw target with query is asserted below.
            self.assertEqual(targets[name].stats()["hits"].get("/echo"), 1)
        # Cross-check no target received another instance's request.
        for name in ("A", "B", "C"):
            raw_targets = [r["rawTarget"] for r in targets[name].stats().get("requests", [])]
            self.assertEqual(raw_targets, [f"/echo?inst={name}"])
            self.assertEqual(self.get_instance(api, insts[name]["id"])["status"]["connectedClients"], 1)

        # Fault A: stop A, occupy its tunnelPort, start fails, delete A, kill A's client.
        self.stop_instance(api, insts["A"]["id"])
        with S.PortBlocker(insts["A"]["tunnelPort"]):
            fail = api.post(f"/api/instances/{insts['A']['id']}/start")
            self.assertStatus(fail, 409, "A start failure")
            self.assertEqual(fail.json()["error"]["code"], "PORT_IN_USE")
            for round_no in range(2):
                for name in ("B", "C"):
                    r = self.proxy(insts[name], "GET", "/ok", timeout=5.0)
                    self.assertStatus(r, 200, f"instance {name} round {round_no} during A failure")
                    self.assertEqual(r.body, b"0123456789")
            self.assertEqual(self.get_instance(api, insts["B"]["id"])["status"]["connectedClients"], 1)
            self.assertEqual(self.get_instance(api, insts["C"]["id"])["status"]["connectedClients"], 1)
            self.assertStatus(api.get("/api/instances"), 200)
        # A is stopped after the failed start; delete it and kill its client.
        clients["A"].kill()
        self.delete_instance(api, insts["A"]["id"])
        self.assertStatus(api.get(f"/api/instances/{insts['A']['id']}"), 404)
        for name in ("B", "C"):
            self.assertEqual(self.get_instance(api, insts[name]["id"])["status"]["connectedClients"], 1,
                             f"killing A's client/removing A must not change {name}'s client count")
            self.assertStatus(self.proxy(insts[name], "GET", "/ok", timeout=5.0), 200)
            self.assertTrue(clients[name].is_running())
        self.assertStatus(server.health(), 200)

        # A's (now deleted) token cannot connect to B's tunnelPort; B's count is unaffected.
        probe = probes.probe_tunnel_auth(insts["B"]["tunnelPort"], insts["A"]["tunnelToken"], client_id="cross")
        self.assertFalse(probe.get("ok"), f"A token must not authenticate to B: {probe!r}")
        self.assertEqual(self.get_instance(api, insts["B"]["id"])["status"]["connectedClients"], 1)
        self.assertStatus(self.proxy(insts["B"], "GET", "/ok", timeout=5.0), 200)


@runner.tag("resilience", "p1")
class TestC15ManagementPriority(S.ProxyCase):
    """TC-C15 (R-48): admin entry comes up first; recovery (incl. one failure) does not block it."""

    TC_ID = "TC-C15"
    REQUIREMENTS = ("R-48",)

    def test_admin_available_within_10s_while_one_desired_running_instance_fails_recovery(self):
        target = self.start_target()
        server1 = self.start_server(label="server-first")
        api1 = self.new_api(server1)
        inst_a = self.make_instance(api1, target, name=f"prio-a-{S.secrets.token_hex(2)}", start=True)
        inst_b = self.make_instance(api1, target, name=f"prio-b-{S.secrets.token_hex(2)}", start=True)
        data_dir = server1.data_dir
        admin_port = server1.admin_port
        # desiredState=running is persisted before any response; abrupt stop models a crash/restart.
        persisted = harness.read_json(server1.path("instances.json"))
        desired = {i["id"]: i["desiredState"] for i in persisted["instances"]}
        self.assertEqual(desired[inst_a["id"]], "running")
        self.assertEqual(desired[inst_b["id"]], "running")
        server1.kill_tree()

        with S.PortBlocker(inst_a["tunnelPort"]):
            started = time.monotonic()
            server2 = self.start_server(data_dir=data_dir, admin_port=admin_port, label="server-priority", health_timeout=12.0)
            elapsed = time.monotonic() - started
            self.assertLessEqual(elapsed, 10.5, f"admin entry must be reachable within 10s (took {elapsed:.2f}s)")
            api2 = self.new_api(server2)

            list_started = time.monotonic()
            resp = api2.get("/api/instances")
            list_elapsed = time.monotonic() - list_started
            self.assertStatus(resp, 200, "instance list after restart")
            self.assertLessEqual(list_elapsed, 2.0, f"instance list must answer within 2s (took {list_elapsed:.2f}s)")

            # B recovers to running; A ends stopped with lastError while desiredState stays running.
            def settled(instances):
                by_id = {i["id"]: i for i in instances}
                a, b = by_id.get(inst_a["id"]), by_id.get(inst_b["id"])
                if not a or not b:
                    return False
                return (b["status"]["state"] == "running"
                        and a["status"]["state"] == "stopped"
                        and bool((a["status"].get("lastError") or "").strip())
                        and a["desiredState"] == "running")

            def poll_list():
                r = api2.get("/api/instances")
                if r.status != 200:
                    return False
                items = r.json()["items"]
                return items if settled(items) else False

            ok, value = harness.poll_until(poll_list, timeout=10.0, interval=0.1)
            if not ok:
                self.fail(f"recovery state not reached within 10s: {api2.get('/api/instances').json()!r}")
            by_id = {i["id"]: i for i in value}
            self.assertEqual(by_id[inst_a["id"]]["desiredState"], "running")
            self.assertTrue(by_id[inst_a["id"]]["status"]["lastError"])
            self.assertTrue(harness.tcp_connectable("127.0.0.1", inst_b["tunnelPort"], timeout=1.0))
            self.assertTrue(harness.tls_handshake_ok("127.0.0.1", inst_b["proxyPort"], timeout=2.0))

            # Without any clients all management surfaces work.
            for path in ("/api/config", "/api/metrics/snapshot", "/api/logs?limit=10", "/api/audit?limit=10", "/api/instances"):
                self.assertStatus(api2.get(path), 200, f"management endpoint {path} with zero clients")
            stopped_b = self.stop_instance(api2, inst_b["id"])
            self.assertEqual(stopped_b["status"]["state"], "stopped")
            started_b = self.start_instance(api2, inst_b["id"])
            self.assertEqual(started_b["status"]["state"], "running")
            self.assert_proxy_error(self.proxy(started_b, "GET", "/ok", timeout=3.0), 503, "NO_CLIENT_CONNECTED")
            self.assertStatus(server2.health(), 200)

        # Releasing the blocker allows a manual start of A (failed recovery keeps desiredState=running).
        after = self.start_instance(api2, inst_a["id"])
        self.assertEqual(after["status"]["state"], "running")
        self.assertIsNone(after["status"]["lastError"])
        self.assert_proxy_error(self.proxy(after, "GET", "/ok", timeout=3.0), 503, "NO_CLIENT_CONNECTED")


@runner.tag("instance", "p1")
class TestC16ConcurrentLifecycle(S.ProxyCase):
    """TC-C16 (R-49): concurrent start/stop/delete operations are serialized/idempotent."""

    TC_ID = "TC-C16"
    REQUIREMENTS = ("R-49",)

    def test_ten_concurrent_starts_produce_one_listener_and_all_defined_codes(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
        barrier = threading.Barrier(10)

        def do_start(_i):
            barrier.wait(timeout=10.0)
            return api.post(f"/api/instances/{iid}/start").status

        with ThreadPoolExecutor(max_workers=10) as pool:
            codes = list(pool.map(do_start, range(10)))
        self.assertTrue(all(c in (200, 409) for c in codes), f"undefined status codes: {codes!r}")
        self.assertIn(200, codes)
        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0), "proxyPort TLS listener")
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tp, timeout=1.0), "tunnelPort listener")
        self.assert_proxy_error(self.proxy(inst, "GET", "/ok", timeout=3.0), 503, "NO_CLIENT_CONNECTED")
        # No later port conflict.
        self.stop_instance(api, iid)
        self.assertEqual(self.start_instance(api, iid)["status"]["state"], "running")

    def test_alternating_concurrent_start_stop_ends_consistent_and_recovers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
        defined_codes: list[int] = []
        for round_no in range(12):
            methods = ("start", "stop", "start", "stop", "start", "stop")
            with ThreadPoolExecutor(max_workers=6) as pool:
                futures = [pool.submit(api.post, f"/api/instances/{iid}/{method}") for method in methods]
                responses = [f.result(timeout=15.0) for f in futures]
            codes = [r.status for r in responses]
            defined_codes.extend(codes)
            self.assertTrue(all(c in (200, 409) for c in codes),
                            f"round {round_no}: undefined codes {codes!r}: {[r.text()[:200] for r in responses if r.status >= 500]!r}")

            def stable():
                r = api.get(f"/api/instances/{iid}")
                if r.status != 200:
                    return False
                state = r.json()["status"]["state"]
                return state if state in ("running", "stopped") else False

            ok, state = harness.poll_until(stable, timeout=3.0, interval=0.03)
            if not ok:
                self.fail(f"round {round_no}: instance state did not settle: {self.get_instance(api, iid)!r}")
            if state == "running":
                self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0),
                                f"round {round_no}: state=running but proxyPort is not accepting TLS")
                self.assertTrue(harness.tcp_connectable("127.0.0.1", tp, timeout=1.0),
                                f"round {round_no}: state=running but tunnelPort is not connectable")
            else:
                self.assertFalse(harness.tcp_connectable("127.0.0.1", pp, timeout=0.4),
                                 f"round {round_no}: state=stopped but proxyPort still accepts connections")
                self.assertFalse(harness.tcp_connectable("127.0.0.1", tp, timeout=0.4),
                                 f"round {round_no}: state=stopped but tunnelPort still accepts connections")
        self.assertFalse(any(c >= 500 for c in defined_codes), f"5xx under concurrency: {defined_codes!r}")
        # Deterministic stop/start afterwards must work without port conflicts.
        final_stop = self.stop_instance(api, iid)
        self.assertEqual(final_stop["status"]["state"], "stopped")
        self.assertFalse(harness.tcp_connectable("127.0.0.1", pp, timeout=0.4))
        self.assertFalse(harness.tcp_connectable("127.0.0.1", tp, timeout=0.4))
        final_start = self.start_instance(api, iid)
        self.assertEqual(final_start["status"]["state"], "running")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0))
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tp, timeout=1.0))

    def test_concurrent_delete_and_stop_has_only_two_legal_outcomes(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        for rep in range(3):
            inst = self.make_instance(api, target, start=True)
            iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
            with ThreadPoolExecutor(max_workers=2) as pool:
                f_delete = pool.submit(api.delete, f"/api/instances/{iid}")
                f_stop = pool.submit(api.post, f"/api/instances/{iid}/stop")
                delete_resp = f_delete.result(timeout=15.0)
                stop_resp = f_stop.result(timeout=15.0)
            self.assertIn(stop_resp.status, (200, 404), f"rep {rep}: unexpected stop status {stop_resp!r} {stop_resp.text()[:200]}")
            get_resp = api.get(f"/api/instances/{iid}")
            if delete_resp.status == 204:
                self.assertEqual(stop_resp.status, 200, f"rep {rep}: delete succeeded without stop completing")
                self.assertStatus(get_resp, 404, f"rep {rep}: deleted instance still visible")
            else:
                self.assertEqual(delete_resp.status, 409, f"rep {rep}: unexpected delete status {delete_resp!r} {delete_resp.text()[:200]}")
                self.assertEqual(delete_resp.json()["error"]["code"], "INSTANCE_RUNNING")
                self.assertStatus(get_resp, 200, f"rep {rep}: instance must still exist after rejected delete")
                self.assertEqual(stop_resp.status, 200)
                self.assertEqual(get_resp.json()["status"]["state"], "stopped")
                self.delete_instance(api, iid)
            # No half-deleted record and no leaked listener on either port.
            self.assertNotIn(iid, [i["id"] for i in api.instances()])
            for port in (pp, tp):
                self.assertFalse(harness.tcp_connectable("127.0.0.1", port, timeout=0.4),
                                 f"rep {rep}: port {port} leaked after delete+stop")


if __name__ == "__main__":
    unittest.main(verbosity=2)
