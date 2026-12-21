"""Request-level hot-field reconnect semantics and negative no-reconnect guards (SE t123 / t124 fix).

SE ruling `docs/reviews/qa-proxy-defect-se-ruling.md` section 2:
  * Request-level fields whose values are cached in SERVER_AUTH_OK / TargetForwarder / FrameCodec:
      targetTlsInsecure, targetConnectTimeoutMs, targetResponseHeaderTimeoutMs, maxRequestBodyBytes
    Changing one of them on a running instance closes existing tunnels; each client process stays
    alive, reconnects with its existing token (first backoff ~1s) and receives a fresh SERVER_AUTH_OK.
    PATCH->reconnect must finish within <=2s (test tolerance 2.2s); 503 NO_CLIENT_CONNECTED during
    the reconnect window is acceptable; instance state/since/desiredState/tunnelToken stay unchanged
    and only instance.update (changedFields) is audited (no instance.token.rotate).
  * Connection-level fields compressionLevel / heartbeatIntervalSeconds only apply to new tunnels;
    existing tunnels (and in-flight SSE) must NOT be closed.
  * In-memory request-level fields ipWhitelist / maxConcurrentRequests / name must NOT trigger close.
  * tunnelToken changes still close old tunnels and audit instance.token.rotate (covered by TC-D14).

These tests are written against the post-t124 fixed RC semantics; on the old frozen release c280…/7a05…
the reconnect-required assertions are expected to fail (no tunnel close is triggered) and must not be
reported as passing there.
"""
from __future__ import annotations

import sys
import time
import unittest
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[1]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import _proxy_support as S  # noqa: E402
import harness  # noqa: E402
import runner  # noqa: E402

RECONNECT_FIELDS = {"targetTlsInsecure", "targetConnectTimeoutMs", "targetResponseHeaderTimeoutMs", "maxRequestBodyBytes"}


def update_events_for(api, iid: str) -> list[dict]:
    return [e for e in api.audit(action="instance.update", limit=500)
            if e.get("target") == f"instance:{iid}"]


def rotate_events_for(api, iid: str) -> list[dict]:
    return [e for e in api.audit(action="instance.token.rotate", limit=500)
            if e.get("target") == f"instance:{iid}"]


def changed_fields_union(events: list[dict]) -> set[str]:
    out: set[str] = set()
    for event in events:
        fields = (event.get("detail") or {}).get("changedFields") or []
        if isinstance(fields, list):
            out.update(str(f) for f in fields)
    return out


@runner.tag("proxy", "tunnel", "p1")
class TestD07ConnectionLevelNegative(S.ProxyCase):
    """TC-D07 (R-58 + R-42 negative): compressionLevel / heartbeatIntervalSeconds are connection-level only."""

    TC_ID = "TC-D07"
    REQUIREMENTS = ("R-58", "R-42")

    def test_compression_level_only_patch_keeps_tunnel_and_inflight_sse(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, compressionLevel=12)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="hot-neg-comp", insecure=True, expect_count=1)
        pid = client.pid
        expected = b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(8))
        before = self.get_instance(api, iid)
        rotate_before = len(rotate_events_for(api, iid))

        stream = self.open_stream(inst, "GET", "/sse?events=8&gapMs=120&id=hot-neg-comp", timeout=12.0)
        try:
            stream.read_head(timeout=3.0)
            self.assertEqual(stream.status, 200)
            stream.read_until(lambda b: b"data: 00\n\n" in b, timeout=3.0)
            patched = self.patch_instance(api, iid, {"compressionLevel": 3})
            self.assertEqual(patched["compressionLevel"], 3)
            self.assertEqual(patched["status"]["state"], "running")
            self.assertEqual(patched["status"]["since"], before["status"]["since"],
                             "compressionLevel-only PATCH must not restart the instance")
            self.assertEqual(patched["tunnelToken"], before["tunnelToken"])
            self.assertEqual(patched["desiredState"], before["desiredState"])
            # Longer than the ~1s first reconnect backoff: an (illegal) forced close would be observable.
            monitor = self.monitor_connected_stays(
                api, iid, expected=1, duration=1.35,
                what="compressionLevel-only PATCH must not close existing tunnel")
            body = stream.read_to_end(timeout=8.0)
        finally:
            stream.close()
        self.assertEqual(body, expected,
                         "in-flight SSE over the existing tunnel must survive compressionLevel-only PATCH (K-07)")
        self.assertTrue(client.is_running(), "client process must not exit/restart for compressionLevel-only PATCH")
        self.assertEqual(client.pid, pid)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        ok = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(ok, 200, "request on the original tunnel after compressionLevel-only PATCH")
        self.assertEqual(ok.body, b"0123456789")
        updates = update_events_for(api, iid)
        self.assertIn("compressionLevel", changed_fields_union(updates),
                      f"missing instance.update changedFields compressionLevel: {updates!r}")
        self.assertEqual(len(rotate_events_for(api, iid)), rotate_before,
                         "compressionLevel PATCH must not emit instance.token.rotate")
        self.assertEqual(target.stats()["hits"].get("/sse"), 1)
        self.dump("hot-neg-compression.json", {
            "monitor": monitor, "clientPid": pid, "clientStillRunning": client.is_running(),
            "sseBytes": len(body), "updateChangedFields": [((e.get("detail") or {}).get("changedFields")) for e in updates],
            "note": "compressionLevel is connection-level (K-07): no forced reconnect, in-flight SSE completes",
        })

    def test_heartbeat_interval_only_patch_keeps_existing_tunnel(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, heartbeatIntervalSeconds=30)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        client = self.connect_client(api, inst, client_id="hot-neg-heartbeat", insecure=True, expect_count=1)
        pid = client.pid
        before = self.get_instance(api, iid)
        rotate_before = len(rotate_events_for(api, iid))

        patched = self.patch_instance(api, iid, {"heartbeatIntervalSeconds": 2})
        self.assertEqual(patched["heartbeatIntervalSeconds"], 2)
        self.assertEqual(patched["status"]["state"], "running")
        self.assertEqual(patched["status"]["since"], before["status"]["since"],
                         "heartbeatIntervalSeconds-only PATCH must not restart the instance")
        self.assertEqual(patched["tunnelToken"], before["tunnelToken"])
        self.assertEqual(patched["desiredState"], before["desiredState"])
        monitor = self.monitor_connected_stays(
            api, iid, expected=1, duration=1.35,
            what="heartbeatIntervalSeconds-only PATCH must not close existing tunnel")
        self.assertTrue(client.is_running())
        self.assertEqual(client.pid, pid)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        ok = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(ok, 200, "request on the original tunnel after heartbeatIntervalSeconds-only PATCH")
        self.assertEqual(ok.body, b"0123456789")

        # Existing tunnel keeps its connection-level heartbeat value; a NEW connection negotiates 2s.
        probe = S.probes.probe_tunnel_auth(tp, token, client_id="hot-heartbeat-probe", timeout=5.0)
        self.assertTrue(probe.get("ok"), f"raw auth probe after heartbeat PATCH failed: {probe!r}")
        self.assertEqual(probe["auth"]["heartbeatIntervalSeconds"], 2,
                         "new tunnel must negotiate PATCHed heartbeatIntervalSeconds=2")
        self.wait_connected(api, iid, 1, timeout=3.0)
        updates = update_events_for(api, iid)
        self.assertIn("heartbeatIntervalSeconds", changed_fields_union(updates),
                      f"missing instance.update changedFields heartbeatIntervalSeconds: {updates!r}")
        self.assertEqual(len(rotate_events_for(api, iid)), rotate_before,
                         "heartbeatIntervalSeconds PATCH must not emit instance.token.rotate")
        self.dump("hot-neg-heartbeat.json", {
            "monitor": monitor, "clientPid": pid, "probeAuthHeartbeatSeconds": probe["auth"]["heartbeatIntervalSeconds"],
            "updateChangedFields": [((e.get("detail") or {}).get("changedFields")) for e in updates],
            "note": "heartbeatIntervalSeconds is connection-level: existing tunnel stays, new connection gets 2s",
        })

    def test_noop_patch_does_not_reconnect_or_write_audit(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, compressionLevel=12)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="hot-noop", insecure=True, expect_count=1)
        pid = client.pid
        before = self.get_instance(api, iid)
        audit_before = api.audit(limit=500)
        update_before = len(update_events_for(api, iid))

        patched = self.patch_instance(api, iid, {"compressionLevel": 12})  # identical value -> no-op
        self.assertEqual(patched["compressionLevel"], 12)
        self.assertEqual(patched["status"]["since"], before["status"]["since"])
        self.assertEqual(patched["tunnelToken"], before["tunnelToken"])
        monitor = self.monitor_connected_stays(api, iid, expected=1, duration=1.3, what="no-op PATCH must not close tunnel")
        self.assertTrue(client.is_running())
        self.assertEqual(client.pid, pid)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        audit_after = api.audit(limit=500)
        self.assertEqual(len(update_events_for(api, iid)), update_before,
                         "no-op PATCH must not add an instance.update audit event")
        self.assertEqual(len(audit_after), len(audit_before),
                         "no-op PATCH must not write any audit event")
        self.dump("hot-noop.json", {"monitor": monitor, "auditCountBefore": len(audit_before),
                                    "auditCountAfter": len(audit_after), "clientPid": pid})


@runner.tag("proxy", "p1")
class TestE18NonReconnectHotFields(S.ProxyCase):
    """TC-E18 (R-83 + R-42 negative): ipWhitelist / maxConcurrentRequests / name are in-memory request-level fields."""

    TC_ID = "TC-E18"
    REQUIREMENTS = ("R-83", "R-42")

    def test_name_whitelist_and_max_concurrency_patches_do_not_disconnect(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="hot-neg-memory", insecure=True, expect_count=1)
        pid = client.pid
        before = self.get_instance(api, iid)
        rotate_before = len(rotate_events_for(api, iid))

        renamed = self.next_name("hot-renamed")
        p_name = self.patch_instance(api, iid, {"name": renamed})
        self.assertEqual(p_name["name"], renamed)
        self.assertEqual(p_name["status"]["since"], before["status"]["since"], "name PATCH must not restart")
        self.assertEqual(p_name["tunnelToken"], before["tunnelToken"])
        p_conc = self.patch_instance(api, iid, {"maxConcurrentRequests": 4})
        self.assertEqual(p_conc["maxConcurrentRequests"], 4)
        self.assertEqual(p_conc["status"]["since"], before["status"]["since"])
        p_wl = self.patch_instance(api, iid, {"ipWhitelist": ["127.0.0.1"]})
        self.assertEqual(p_wl["ipWhitelist"], ["127.0.0.1"])
        self.assertEqual(p_wl["status"]["since"], before["status"]["since"])
        self.assertEqual(p_wl["tunnelToken"], before["tunnelToken"])
        self.assertEqual(p_wl["desiredState"], before["desiredState"])

        # Immediate request and a >1s continuous monitor: any illegal forced close would show as 503/drop.
        now = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(now, 200, "immediate request after in-memory hot PATCHes")
        self.assertEqual(now.body, b"0123456789")
        monitor = self.monitor_connected_stays(
            api, iid, expected=1, duration=1.35,
            what="name/ipWhitelist/maxConcurrentRequests PATCHes must not close existing tunnel")
        self.assertTrue(client.is_running())
        self.assertEqual(client.pid, pid)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        later = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(later, 200, "request after monitor window on the same tunnel")
        updates = update_events_for(api, iid)
        fields = changed_fields_union(updates)
        for field in ("name", "maxConcurrentRequests", "ipWhitelist"):
            self.assertIn(field, fields, f"missing instance.update changedFields {field}: {updates!r}")
        self.assertEqual(len(rotate_events_for(api, iid)), rotate_before,
                         "in-memory hot PATCHes must not emit instance.token.rotate")
        self.assertGreaterEqual(target.stats()["hits"].get("/ok"), 2)
        self.dump("hot-neg-inmemory.json", {
            "monitor": monitor, "clientPid": pid, "changedFields": sorted(fields),
            "note": "name/ipWhitelist/maxConcurrentRequests are read per request from HotProxyConfig/memory; no reconnect",
        })


@runner.tag("proxy", "p1")
class TestE09RequestLevelMaxBody(S.ProxyCase):
    """TC-E09 (R-74 + R-69 + R-42): maxRequestBodyBytes hot PATCH closes tunnels and refreshes the codec limit."""

    TC_ID = "TC-E09"
    REQUIREMENTS = ("R-74", "R-69", "R-42")

    def test_max_request_body_bytes_hot_patch_reconnects_and_refreshes_tunnel_codec(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, maxRequestBodyBytes=1024)
        iid = inst["id"]
        c1 = self.connect_client(api, inst, client_id="hot-maxbody-1", insecure=True, expect_count=1)
        c2 = self.connect_client(api, inst, client_id="hot-maxbody-2", insecure=True, expect_count=2)
        pids = (c1.pid, c2.pid)
        rotate_before = len(rotate_events_for(api, iid))

        # Old limit in effect on both existing tunnels before the PATCH.
        body_1024 = S.rand_bytes(1024, 31)
        r_ok = self.proxy(inst, "POST", "/hash", body=body_1024, timeout=8.0)
        self.assertStatus(r_ok, 200, "1024-byte POST at the old limit")
        self.assertEqual(r_ok.json()["len"], 1024)
        self.assertEqual(r_ok.json()["sha256"], S.sha256_hex(body_1024))
        r_big_old = self.proxy(inst, "POST", "/hash", body=S.rand_bytes(1025, 32), timeout=8.0)
        self.assert_proxy_error(r_big_old, 413, "PAYLOAD_TOO_LARGE")
        self.assertEqual(target.stats()["totalRequests"], 1, "old-limit 413 must not reach the target")
        updates_before = len(update_events_for(api, iid))

        # Raise 1024 -> 4096: both clients must be closed and reconnect with a new AUTH_OK/codec limit.
        up = self.patch_hot_and_wait_reconnect(
            api, iid, {"maxRequestBodyBytes": 4096}, expected_clients=2, timeout=2.2,
            what="maxRequestBodyBytes 1024->4096 reconnect (2 clients)")
        self.assertEqual(up["patched"]["maxRequestBodyBytes"], 4096)
        self.assertTrue(c1.is_running() and c2.is_running(), "both client processes must survive the reconnect")
        self.assertEqual((c1.pid, c2.pid), pids, "clients must be the same processes")
        self.assertEqual(up["after"]["status"]["connectedClients"], 2)

        # Body between old (1024) and new (4096) limit: old tunnel codec would fail -> 502; new one must succeed.
        # Four sequential requests round-robin across both clients so both refreshed codecs are exercised.
        for idx in range(4):
            body_3000 = S.rand_bytes(3000, 50 + idx)
            reply = self.proxy(inst, "POST", "/hash", body=body_3000, timeout=8.0)
            self.assertStatus(reply, 200, f"3000-byte POST after maxRequestBodyBytes=4096 (request {idx})")
            data = reply.json()
            self.assertEqual(data["len"], 3000)
            self.assertEqual(data["sha256"], S.sha256_hex(body_3000))
        self.assertEqual(target.stats()["totalRequests"], 5, "initial 1024 + four 3000-byte requests reach target")

        # Lower 4096 -> 1024: forced reconnect again; the proxy hot limit rejects 1025/3000 with 413 (not 502).
        down = self.patch_hot_and_wait_reconnect(
            api, iid, {"maxRequestBodyBytes": 1024}, expected_clients=2, timeout=2.2,
            what="maxRequestBodyBytes 4096->1024 reconnect (2 clients)")
        self.assertEqual(down["patched"]["maxRequestBodyBytes"], 1024)
        self.assertTrue(c1.is_running() and c2.is_running())
        self.assertEqual((c1.pid, c2.pid), pids)
        before_reject = target.stats()["totalRequests"]
        for size, seed in ((1025, 70), (3000, 71)):
            rejected = self.proxy(inst, "POST", "/hash", body=S.rand_bytes(size, seed), timeout=8.0)
            self.assert_proxy_error(rejected, 413, "PAYLOAD_TOO_LARGE")
        self.assertEqual(target.stats()["totalRequests"], before_reject,
                         "413 over the refreshed smaller limit must never reach the target")
        self.assertEqual(target.stats()["hits"].get("/hash"), 5)
        at_limit = self.proxy(inst, "POST", "/hash", body=S.rand_bytes(1024, 72), timeout=8.0)
        self.assertStatus(at_limit, 200, "1024-byte POST at the refreshed smaller limit")
        self.assertEqual(target.stats()["totalRequests"], 6)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 2)

        updates = update_events_for(api, iid)[updates_before:]
        fields = changed_fields_union(updates)
        self.assertIn("maxRequestBodyBytes", fields, f"missing instance.update maxRequestBodyBytes: {updates!r}")
        self.assertEqual(len(rotate_events_for(api, iid)), rotate_before,
                         "maxRequestBodyBytes PATCH must not emit instance.token.rotate")
        self.dump("e09-hot-maxbody.json", {
            "raiseReconnectSeconds": up["reconnectSeconds"], "raiseDropSeconds": up["dropSeconds"],
            "lowerReconnectSeconds": down["reconnectSeconds"], "lowerDropSeconds": down["dropSeconds"],
            "clientPids": list(pids), "targetTotalRequests": target.stats()["totalRequests"],
            "updateChangedFields": [((e.get("detail") or {}).get("changedFields")) for e in updates],
            "note": "maxRequestBodyBytes is cached in AUTH_OK/FrameCodec; both 1024->4096 and 4096->1024 force reconnect",
        })


@runner.tag("proxy", "p1")
class TestE17RequestLevelHotTimeouts(S.ProxyCase):
    """TC-E17 (R-82 + R-42): targetResponseHeaderTimeoutMs / targetConnectTimeoutMs hot PATCH -> reconnect + new AUTH_OK."""

    TC_ID = "TC-E17"
    REQUIREMENTS = ("R-82", "R-42")

    def test_response_header_timeout_hot_patch_reconnects_and_uses_300ms(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetResponseHeaderTimeoutMs=5000)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="hot-header-timeout", insecure=True, expect_count=1)
        pid = client.pid
        rotate_before = len(rotate_events_for(api, iid))
        reconnect = self.patch_hot_and_wait_reconnect(
            api, iid, {"targetResponseHeaderTimeoutMs": 300}, expected_clients=1, timeout=2.2,
            what="targetResponseHeaderTimeoutMs 5000->300 reconnect")
        self.assertTrue(client.is_running())
        self.assertEqual(client.pid, pid)
        t0 = time.monotonic()
        try:
            reply = self.proxy(inst, "GET", "/hang-headers?gate=hot-ht&maxWaitMs=10000", timeout=6.0)
        finally:
            target.release("hot-ht")
        elapsed = time.monotonic() - t0
        self.assert_proxy_error(reply, 504, "GATEWAY_TIMEOUT")
        self.assertGreaterEqual(elapsed, 0.25, f"504 arrived in {elapsed:.2f}s, before the new 300ms timeout")
        self.assertLessEqual(elapsed, 2.0,
                             f"504 took {elapsed:.2f}s — old 5000ms snapshot still active instead of reconnected 300ms value")
        updates = update_events_for(api, iid)
        self.assertIn("targetResponseHeaderTimeoutMs", changed_fields_union(updates))
        self.assertEqual(len(rotate_events_for(api, iid)), rotate_before)
        self.dump("e17-hot-headertimeout.json", {
            "reconnectSeconds": reconnect["reconnectSeconds"], "dropSeconds": reconnect["dropSeconds"],
            "request504Seconds": round(elapsed, 3), "clientPid": pid,
            "updateChangedFields": [((e.get("detail") or {}).get("changedFields")) for e in updates],
        })

    def test_connect_timeout_hot_patch_reconnects_and_new_auth_ok_advertises_value(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetConnectTimeoutMs=10000)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        client = self.connect_client(api, inst, client_id="hot-connect-timeout", insecure=True, expect_count=1)
        pid = client.pid
        rotate_before = len(rotate_events_for(api, iid))

        probe_before = S.probes.probe_tunnel_auth(tp, token, client_id="hot-ct-probe-before", timeout=5.0)
        self.assertTrue(probe_before.get("ok"), f"pre-PATCH auth probe failed: {probe_before!r}")
        self.assertEqual(probe_before["auth"]["targetConnectTimeoutMs"], 10000,
                         "initial AUTH_OK must advertise targetConnectTimeoutMs=10000")
        self.wait_connected(api, iid, 1, timeout=3.0)

        reconnect = self.patch_hot_and_wait_reconnect(
            api, iid, {"targetConnectTimeoutMs": 300}, expected_clients=1, timeout=2.2,
            what="targetConnectTimeoutMs 10000->300 reconnect")
        self.assertTrue(client.is_running(), "client must stay alive across targetConnectTimeoutMs reconnect")
        self.assertEqual(client.pid, pid)

        probe_after = S.probes.probe_tunnel_auth(tp, token, client_id="hot-ct-probe-after", timeout=5.0)
        self.assertTrue(probe_after.get("ok"), f"post-PATCH auth probe failed: {probe_after!r}")
        self.assertEqual(probe_after["auth"]["targetConnectTimeoutMs"], 300,
                         "new tunnel after reconnect must advertise targetConnectTimeoutMs=300 in SERVER_AUTH_OK")
        self.wait_connected(api, iid, 1, timeout=3.0)
        ok = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(ok, 200, "normal request after targetConnectTimeoutMs hot reconnect")
        self.assertEqual(ok.body, b"0123456789")

        updates = update_events_for(api, iid)
        self.assertIn("targetConnectTimeoutMs", changed_fields_union(updates))
        self.assertEqual(len(rotate_events_for(api, iid)), rotate_before)
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)
        self.dump("e17-hot-connecttimeout.json", {
            "reconnectSeconds": reconnect["reconnectSeconds"], "dropSeconds": reconnect["dropSeconds"],
            "authBefore": probe_before["auth"]["targetConnectTimeoutMs"],
            "authAfter": probe_after["auth"]["targetConnectTimeoutMs"],
            "clientPid": pid,
            "updateChangedFields": [((e.get("detail") or {}).get("changedFields")) for e in updates],
            "note": "reconnect proves close_all_clients; AUTH_OK probe before/after shows 10000 -> 300 propagation",
        })


if __name__ == "__main__":
    unittest.main(verbosity=2)