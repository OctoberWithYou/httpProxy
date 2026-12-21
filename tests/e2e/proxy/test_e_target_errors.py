"""TC-E17..E20: target error classification/timeouts, IP whitelist, HTTPS targets and
proxy error envelopes without internal leakage.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-82..R-85
(docs/test-plan.md section 7.E and section 8.6).
"""
from __future__ import annotations

import json
import sys
import threading
import time
import unittest
from pathlib import Path
from urllib.parse import quote

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[1]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import _proxy_support as S  # noqa: E402
import harness  # noqa: E402
import http_raw  # noqa: E402
import metrics_oracle  # noqa: E402
import runner  # noqa: E402


@runner.tag("proxy", "p1")
class TestE17TargetErrors(S.ProxyCase):
    """TC-E17 (R-82): 502/504 mapping, header timeout, target 503 passthrough, close/malformed mapping."""

    TC_ID = "TC-E17"
    REQUIREMENTS = ("R-82",)

    def test_unreachable_target_returns_502_and_counts_target_failure(self):
        server = self.start_server()
        api = self.new_api(server)
        dead_port = self.ports.lease()  # never bound/listening
        inst = self.make_instance(api, target_port=dead_port, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e17-unreach", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        t0 = time.monotonic()
        reply = self.proxy(inst, "GET", "/x", timeout=10.0)
        elapsed = time.monotonic() - t0
        self.assert_proxy_error(reply, 502, "BAD_GATEWAY")
        self.assertLessEqual(elapsed, 6.0, f"unreachable target 502 took {elapsed:.2f}s")
        expected = {"http.requests": 1, "requests.completed": 0, "requests.failed": 1,
                    "target.failures": 1, "errors": 1}
        snap = self.wait_totals(api, base_totals, expected, instance_id=iid, timeout=12.0, what="unreachable target metrics")
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("requests.completed", 0), 0)
        self.assertEqual(delta.get("target.failures"), 1)
        self.assertEqual(delta.get("errors"), 1)
        self.assertGreaterEqual(self.group_delta(baseline, snap, "errorsByCategory", "target"), 1,
                                f"errorsByCategory must attribute the failure to target: {snap.get('errorsByCategory')!r}")
        self.assertEqual(self.group_delta(baseline, snap, "statusClasses", "5xx"), 1)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertTrue(client.is_running())

    def test_target_503_with_custom_body_passes_through_and_counts_completed(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="e17-503", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        reply = self.proxy(inst, "GET", "/status/503?body=upstream-down&ct=text/plain", timeout=6.0)
        self.assertStatus(reply, 503, "target 503 must be relayed as-is")
        self.assertEqual(reply.body, b"upstream-down", "target custom 503 body must not be replaced")
        self.assertEqual(reply.content_type, "text/plain")
        expected = {"http.requests": 1, "requests.completed": 1, "requests.failed": 0,
                    "target.requests": 1, "target.failures": 0, "errors": 0, "target.responseBytes": 13}
        snap = self.wait_totals(api, base_totals, expected, instance_id=iid, timeout=12.0, what="target 503 passthrough metrics")
        self.assert_totals_delta(base_totals, snap, expected)
        self.assertEqual(self.group_delta(baseline, snap, "statusClasses", "5xx"), 1,
                         "downstream status class must count the relayed 503")
        self.assertEqual(self.group_delta(baseline, snap, "statusClasses", "target.5xx"), 1,
                         "target status class must count the relayed 503")
        self.assertEqual(self.group_delta(baseline, snap, "errorsByCategory", "target"), 0,
                         "target 5xx passthrough is not a proxy target-failure error")
        self.assertEqual(target.stats()["hits"].get("/status/503"), 1)

    def test_response_header_timeout_returns_504_and_metrics(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        # Start with the old 5000ms AUTH_OK snapshot, then PATCH to 300ms while the client is online.
        # Per SE t123 the request-level timeout field is applied by closing the existing tunnel: the
        # client automatically reconnects (~1s) and receives a new AUTH_OK carrying 300ms.  The timed
        # /hang-headers request must therefore finish in the 300ms window, not the old ~5s snapshot
        # (the previous version of this test bypassed the reconnect and accepted only "HTTP 504").
        inst = self.make_instance(api, target, start=True, targetResponseHeaderTimeoutMs=5000)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e17-504", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        reconnect = self.patch_hot_and_wait_reconnect(
            api, iid, {"targetResponseHeaderTimeoutMs": 300},
            what="targetResponseHeaderTimeoutMs 5000->300 reconnect")
        self.assertTrue(client.is_running(), "same client process must reconnect after timeout-field PATCH")
        t0 = time.monotonic()
        try:
            reply = self.proxy(inst, "GET", "/hang-headers?gate=e17-timeout&maxWaitMs=10000", timeout=6.0)
        finally:
            target.release("e17-timeout")
        elapsed = time.monotonic() - t0
        self.assert_proxy_error(reply, 504, "GATEWAY_TIMEOUT")
        self.assertGreaterEqual(elapsed, 0.25, f"504 arrived in {elapsed:.2f}s, before the 300ms timeout could fire")
        self.assertLessEqual(elapsed, 2.0,
                             f"504 after header timeout took {elapsed:.2f}s; old 5000ms AUTH_OK snapshot was not refreshed")
        expected = {"http.requests": 1, "requests.completed": 0, "requests.failed": 1,
                    "target.failures": 1, "errors": 1}
        snap = self.wait_totals(api, base_totals, expected, instance_id=iid, timeout=12.0, what="header timeout metrics")
        self.assert_totals_delta(base_totals, snap, expected)
        self.assertGreaterEqual(self.group_delta(baseline, snap, "errorsByCategory", "target"), 1)
        self.assertEqual(self.group_delta(baseline, snap, "statusClasses", "5xx"), 1)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.assertGreaterEqual(target.stats()["hits"].get("/hang-headers", 0), 1)
        self.dump("e17-header-timeout-hot.json", {
            "reconnectSeconds": reconnect["reconnectSeconds"], "dropSeconds": reconnect["dropSeconds"],
            "request504Seconds": round(elapsed, 3), "newValueMs": 300, "oldSnapshotMs": 5000,
            "note": "504 within 0.25-2.0s proves new AUTH_OK targetResponseHeaderTimeoutMs=300 is active",
        })

    def test_sse_after_headers_is_not_cut_by_response_header_timeout(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetResponseHeaderTimeoutMs=300)
        self.connect_client(api, inst, client_id="e17-sse", insecure=True, expect_count=1)
        reply = self.proxy(inst, "GET", "/sse?events=2&gapMs=3000&id=e17-sse", timeout=9.0)
        self.assertStatus(reply, 200, "SSE headers arrive immediately; the 3s gap until event 2 must not trigger 504")
        self.assertEqual(reply.body, b"data: 00\n\ndata: 01\n\n", "SSE after a header-timeout-exceeding gap is incomplete")
        self.assertEqual(self.get_instance(api, inst["id"])["status"]["state"], "running")

    def test_connect_timeout_against_blackhole_is_504_or_immediate_os_502(self):
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target_port=81, target_host="10.255.255.1", start=True,
                                  targetConnectTimeoutMs=1000)
        client = self.connect_client(api, inst, client_id="e17-blackhole", insecure=True, expect_count=1)
        t0 = time.monotonic()
        reply = self.proxy(inst, "GET", "/x", timeout=8.0)
        elapsed = time.monotonic() - t0
        self.assertIn(reply.status, (502, 504), f"blackhole connect must map to 502 (immediate OS error) or 504: {reply!r}")
        body = reply.json()
        if reply.status == 504:
            # SE t123 stage table: a TCP connect that never completes within targetConnectTimeoutMs is a
            # TCP-stage timeout => TARGET_CONNECT_TIMEOUT / 504 GATEWAY_TIMEOUT.
            self.assertEqual(body.get("error", {}).get("code"), "GATEWAY_TIMEOUT")
            self.assertGreaterEqual(elapsed, 0.8,
                                    f"504 arrived in {elapsed:.2f}s, before the configured 1000ms TCP timeout")
            self.assertLessEqual(elapsed, 4.0, f"TCP connect timeout 1000ms took {elapsed:.2f}s")
            expected_code = "GATEWAY_TIMEOUT"
        else:
            # Only an immediate OS-level connect failure (unreachable/RST before the timeout budget)
            # may be TARGET_UNREACHABLE => 502; a timeout misclassified as 502 fails this timing check.
            self.assertEqual(body.get("error", {}).get("code"), "BAD_GATEWAY")
            self.assertLess(elapsed, 0.95,
                            f"502 arrived after {elapsed:.2f}s at/after the 1000ms timeout budget; TCP timeout must be 504")
            expected_code = "BAD_GATEWAY"
        self.dump("e17-blackhole.json", {"status": reply.status, "code": expected_code, "elapsedSeconds": round(elapsed, 3),
                                          "targetConnectTimeoutMs": 1000,
                                          "note": "SE t123 stage rule: TCP connect timeout => 504; only immediate OS unreachable/RST => 502"})
        self.assertEqual(self.get_instance(api, inst["id"])["status"]["state"], "running")
        self.assertTrue(client.is_running())

    def test_close_before_headers_malformed_and_close_mid_body_are_not_faked_as_success(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e17-close", insecure=True, expect_count=1)
        r1 = self.proxy(inst, "GET", "/close-before-headers", timeout=8.0)
        self.assert_proxy_error(r1, 502, "BAD_GATEWAY")
        r2 = self.proxy(inst, "GET", "/malformed", timeout=8.0)
        self.assert_proxy_error(r2, 502, "BAD_GATEWAY")

        # Target sends 200 + Content-Length: 1000 but RSTs after 100 bytes.  The proxy must not fabricate a
        # complete 1000-byte success: either 502 BAD_GATEWAY, or a truncated/aborted downstream response.
        outcome = None
        try:
            r3 = self.proxy(inst, "GET", "/close-mid-body", timeout=8.0)
            if r3.status == 502:
                self.assert_proxy_error(r3, 502, "BAD_GATEWAY")
                outcome = "502 BAD_GATEWAY"
            elif r3.status == 200:
                self.assertLess(len(r3.body), 1000,
                                "incomplete target body must not be presented as a complete 1000-byte success")
                outcome = f"200 with truncated body ({len(r3.body)} bytes) - downstream aborted/truncated"
            else:
                self.fail(f"unexpected mapping for target RST mid-body: status={r3.status} body={r3.body[:120]!r}")
        except (http_raw.HttpConnectionError, http_raw.HttpError) as exc:
            outcome = f"downstream read error: {type(exc).__name__}: {exc}"
        self.assertIsNotNone(outcome)
        self.dump("e17-close-mid-body.json", {"outcome": outcome})

        stats = target.stats()
        self.assertEqual(stats["hits"].get("/close-before-headers"), 1)
        self.assertEqual(stats["hits"].get("/malformed"), 1)
        self.assertEqual(stats["hits"].get("/close-mid-body"), 1)
        self.assertEqual(stats["totalRequests"], 3, "each failing target endpoint receives exactly one request (no retry)")
        ok = self.proxy(inst, "GET", "/ok", timeout=8.0)
        self.assertStatus(ok, 200, "proxy remains healthy after target resets/malformed responses")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(self.get_instance(api, inst["id"])["status"]["state"], "running")


@runner.tag("proxy", "p1")
class TestE18IpWhitelist(S.ProxyCase):
    """TC-E18 (R-83): CIDR/list matching, IPv6 source, hot PATCH <=2s, scope and blocked metrics."""

    TC_ID = "TC-E18"
    REQUIREMENTS = ("R-83",)

    def test_rules_cidr_comments_ipv6_hot_patch_and_scope(self):
        target = self.start_target()
        server = self.start_server(admin_bind=None)  # wildcard dual-stack for ::1
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, ipWhitelist=["10.0.0.0/8"])
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="e18-rules", insecure=True, expect_count=1)

        # Denied from 127.0.0.1, body not forwarded, target untouched.
        denied = self.proxy(inst, "POST", "/echo", body=b"secret-body", timeout=5.0)
        self.assert_forbidden_403(denied)
        self.assertEqual(target.stats()["totalRequests"], 0, "whitelist-rejected request must not reach target")
        self.assertEqual(target.stats()["connections"], 0)

        # PATCH allowed list; effective within 2s; no restart (instance since/connected client kept).
        before_patch = self.get_instance(api, iid)
        patched = self.patch_instance(api, iid, {"ipWhitelist": ["127.0.0.0/8", "::1"]})
        self.assertEqual(patched["ipWhitelist"], ["127.0.0.0/8", "::1"])
        self.assertEqual(patched["status"]["since"], before_patch["status"]["since"], "whitelist PATCH must not restart")
        t0 = time.monotonic()
        ok = self.wait_for(lambda: self.proxy(inst, "GET", "/ok", timeout=3.0).status == 200, timeout=2.2, interval=0.05,
                           what="whitelist PATCH 127.0.0.0/8 to allow 127.0.0.1 within 2s")
        self.assertLessEqual(time.monotonic() - t0, 2.2)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)

        # Normalization: trim, drop empty and '#' comments, keep order.
        patched2 = self.patch_instance(api, iid, {"ipWhitelist": ["127.0.0.1", "# c", "", "  "]} )
        self.assertEqual(patched2["ipWhitelist"], ["127.0.0.1"], f"normalization mismatch: {patched2['ipWhitelist']!r}")
        self.wait_for(lambda: self.proxy(inst, "GET", "/ok", timeout=3.0).status == 200, timeout=2.2, interval=0.05,
                      what="normalized whitelist ['127.0.0.1'] takes effect within 2s")

        # 127.0.0.2 only: neither 127.0.0.1 nor ::1 is allowed.
        self.patch_instance(api, iid, {"ipWhitelist": ["127.0.0.2"]})
        self.wait_for(lambda: self.proxy(inst, "GET", "/ok", timeout=3.0).status == 403, timeout=2.2, interval=0.05,
                      what="deny 127.0.0.1 for whitelist ['127.0.0.2']")
        r6 = self.proxy(inst, "GET", "/ok", timeout=4.0, host="::1", source_address=("::1", 0))
        self.assert_forbidden_403(r6)

        # ::1 only: 127.0.0.1 denied, ::1 allowed.
        self.patch_instance(api, iid, {"ipWhitelist": ["::1"]})
        self.wait_for(lambda: self.proxy(inst, "GET", "/ok", timeout=3.0).status == 403, timeout=2.2, interval=0.05,
                      what="deny 127.0.0.1 for whitelist ['::1']")
        r6ok = self.proxy(inst, "GET", "/ok", timeout=5.0, host="::1", source_address=("::1", 0))
        self.assertStatus(r6ok, 200, "request sourced from ::1 should match whitelist ['::1']")
        self.assertEqual(r6ok.body, b"0123456789")

        # Empty list disables the whitelist (hot, <=2s).
        patched3 = self.patch_instance(api, iid, {"ipWhitelist": []})
        self.assertEqual(patched3["ipWhitelist"], [])
        t0 = time.monotonic()
        self.wait_for(lambda: self.proxy(inst, "GET", "/ok", timeout=3.0).status == 200, timeout=2.2, interval=0.05,
                      what="whitelist disabled within 2s")
        self.assertLessEqual(time.monotonic() - t0, 2.2)
        # Admin entry and tunnelPort are never governed by the instance whitelist.
        self.assertStatus(api.get("/api/instances"), 200)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        self.assertTrue(client.is_running())

    def test_blocked_request_metrics_and_target_isolation_then_hot_reenable(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, ipWhitelist=["10.0.0.0/8"])
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="e18-metrics", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        blocked = self.proxy(inst, "POST", "/echo?blocked=1", body=S.rand_bytes(2048, 3), timeout=5.0)
        self.assert_forbidden_403(blocked)
        self.assertEqual(target.stats()["totalRequests"], 0)
        self.assertEqual(target.stats()["connections"], 0)

        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["http.blocked"] - base_totals["http.blocked"] >= 1
                       and any(r.get("ip") == "127.0.0.1" and r.get("blocked", 0) >= 1 for r in s.get("ips", []))),
            instance_id=iid, timeout=12.0, what="whitelist block metrics",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.blocked"), 1)
        self.assertEqual(delta.get("http.requests", 0), 0, "blocked request must not increment http.requests")
        self.assertEqual(delta.get("requests.completed", 0), 0)
        self.assertEqual(delta.get("requests.failed", 0), 0)
        self.assertEqual(delta.get("target.requests", 0), 0)
        self.assertEqual(delta.get("http.requestBytes", 0), 0)
        self.assertEqual(delta.get("errors", 0), 0)
        for method in ("GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT", "OTHER"):
            self.assertEqual(self.group_delta(baseline, snap, "methods", method), 0, f"methods[{method}] changed on blocked request")
        for status_class in ("1xx", "2xx", "3xx", "4xx", "5xx", "target.1xx", "target.2xx", "target.3xx", "target.4xx", "target.5xx"):
            self.assertEqual(self.group_delta(baseline, snap, "statusClasses", status_class), 0,
                             f"statusClasses[{status_class}] changed on blocked request")
        ip_row = self.row_for(snap.get("ips", []), "ip", "127.0.0.1")
        self.assertIsNotNone(ip_row, f"missing per-IP row for 127.0.0.1: {snap.get('ips')!r}")
        self.assertEqual(ip_row.get("blocked"), 1)
        self.assertEqual(ip_row.get("requests", 0), 0, "blocked request must not count as a request for the IP")
        self.assertIsNone(self.row_for(snap.get("paths", []), "path", "/echo"), f"blocked path must not appear in paths: {snap.get('paths')!r}")

        # Re-enable: next allowed request reaches target and counts normally; blocked count stays 1.
        self.patch_instance(api, iid, {"ipWhitelist": []})
        ok = None
        deadline = time.monotonic() + 2.2
        while time.monotonic() < deadline:
            r = self.proxy(inst, "GET", "/ok", timeout=3.0)
            if r.status == 200:
                ok = r
                break
            time.sleep(0.05)
        self.assertIsNotNone(ok, "whitelist [] did not restore access within 2s")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)
        snap2 = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["http.requests"] - base_totals["http.requests"] >= 1
                       and s["totals"]["http.blocked"] - base_totals["http.blocked"] >= 1),
            instance_id=iid, timeout=12.0, what="allowed request after whitelist disabled",
        )
        self.assertEqual(snap2["totals"]["http.requests"] - base_totals["http.requests"], 1)
        self.assertEqual(snap2["totals"]["requests.completed"] - base_totals["requests.completed"], 1)
        self.assertEqual(snap2["totals"]["target.requests"] - base_totals["target.requests"], 1)
        self.assertGreaterEqual(snap2["totals"]["http.blocked"] - base_totals["http.blocked"], 1)


@runner.tag("proxy", "p1")
class TestE19TargetHttps(S.ProxyCase):
    """TC-E19 (R-84): HTTPS targets, self-signed default 502, targetTlsInsecure hot switch, wrong scheme 502."""

    TC_ID = "TC-E19"
    REQUIREMENTS = ("R-84",)

    def test_self_signed_https_target_rejected_by_default_then_allowed_with_insecure_patch(self):
        target = self.start_target(tls=True, name="https-target")
        self.assertIsNotNone(target.tls_port)
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetScheme="https", targetHost="127.0.0.1",
                                  targetPort=target.tls_port, targetTlsInsecure=False)
        iid = inst["id"]
        self.assertEqual(inst["targetScheme"], "https")
        self.assertFalse(inst["targetTlsInsecure"])
        client = self.connect_client(api, inst, client_id="e19-https", insecure=True, expect_count=1)
        client_pid = client.pid
        before_rotate_audit = [e for e in api.audit(action="instance.token.rotate", limit=500)
                               if e.get("target") == f"instance:{iid}"]

        # Default: self-signed target certificate fails verification -> 502 BAD_GATEWAY, target never sees HTTP.
        r_bad = self.proxy(inst, "GET", "/ok", timeout=8.0)
        self.assert_proxy_error(r_bad, 502, "BAD_GATEWAY")
        self.assertEqual(target.stats()["totalRequests"], 0, "failed target TLS handshake must not reach the HTTP handler")

        # Hot PATCH targetTlsInsecure=true is a request-level field (SE t123): the server closes the old
        # tunnel, the SAME client process automatically reconnects (~1s) and receives targetTlsInsecure=true
        # in its new SERVER_AUTH_OK.  A 503 during the reconnect window is acceptable; the first 200 must
        # arrive within 2.2s of the PATCH without restarting the instance or rotating the token.
        before_patch = self.get_instance(api, iid)
        t0 = time.monotonic()
        patched = self.patch_instance(api, iid, {"targetTlsInsecure": True})
        self.assertTrue(patched["targetTlsInsecure"])
        self.assertEqual(patched["status"]["since"], before_patch["status"]["since"], "hot TLS flag PATCH must not restart")
        reconn = self.wait_client_reconnected(api, iid, expected_clients=1, timeout=2.2,
                                              what="targetTlsInsecure=true reconnect")
        self.assertTrue(reconn.get("dropped"),
                        "targetTlsInsecure PATCH must close the existing tunnel so the client refreshes AUTH_OK")
        self.assertTrue(client.is_running(), "same client process must stay alive across the forced reconnect")
        self.assertEqual(client.pid, client_pid)
        ok = None
        deadline = t0 + 2.2
        attempts = []
        while time.monotonic() < deadline:
            try:
                r = self.proxy(inst, "GET", "/ok", timeout=3.0)
                attempts.append({"elapsed": round(time.monotonic() - t0, 3), "status": r.status})
                if r.status == 200:
                    ok = r
                    break
                # During the reconnect window only NO_CLIENT_CONNECTED (503) is an acceptable transient;
                # any other status (e.g. 502 because the old insecure=false snapshot is still active) is a failure.
                self.assertEqual(r.status, 503,
                                 f"unexpected status during targetTlsInsecure reconnect window: {r!r} {r.text()[:200]!r}")
                self.assert_proxy_error(r, 503, "NO_CLIENT_CONNECTED")
            except (http_raw.HttpConnectionError, http_raw.HttpError) as exc:
                attempts.append({"elapsed": round(time.monotonic() - t0, 3), "error": type(exc).__name__})
            time.sleep(0.03)
        self.assertIsNotNone(ok, f"targetTlsInsecure=true did not yield 200 within 2.2s after PATCH; attempts={attempts!r}")
        total_elapsed = time.monotonic() - t0
        self.assertLessEqual(total_elapsed, 2.2, f"PATCH->first 200 took {total_elapsed:.2f}s (limit 2.2s)")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(ok.header("x-target"), "ok")
        after_ok = self.get_instance(api, iid)
        self.assertEqual(after_ok["status"]["state"], "running")
        self.assertEqual(after_ok["status"]["since"], before_patch["status"]["since"],
                         "instance must not restart for request-level TLS hot PATCH")
        self.assertEqual(after_ok["desiredState"], before_patch["desiredState"])
        self.assertEqual(after_ok["tunnelToken"], before_patch["tunnelToken"], "token must not rotate")
        self.assertEqual(after_ok["status"]["connectedClients"], 1)

        # Audit: exactly the request-level update is recorded; no instance.token.rotate event.
        update_events = [e for e in api.audit(action="instance.update", limit=500)
                         if e.get("target") == f"instance:{iid}"]
        self.assertTrue(any("targetTlsInsecure" in ((e.get("detail") or {}).get("changedFields") or [])
                            for e in update_events),
                        f"missing instance.update changedFields targetTlsInsecure: {update_events!r}")
        rotate_events = [e for e in api.audit(action="instance.token.rotate", limit=500)
                         if e.get("target") == f"instance:{iid}"]
        self.assertEqual(len(rotate_events), len(before_rotate_audit),
                         "request-level targetTlsInsecure PATCH must not emit instance.token.rotate")
        self.dump("e19-hot-result.json", {
            "patchToFirst200Seconds": round(total_elapsed, 3),
            "dropSeconds": reconn.get("dropSeconds"), "reconnectSeconds": reconn.get("reconnectSeconds"),
            "attempts": attempts, "clientPid": client.pid, "clientStillRunning": client.is_running(),
            "state": after_ok["status"]["state"], "sinceUnchanged": after_ok["status"]["since"] == before_patch["status"]["since"],
            "updateChangedFields": [((e.get("detail") or {}).get("changedFields")) for e in update_events],
            "rotateAuditDelta": len(rotate_events) - len(before_rotate_audit),
        })

        # HTTPS target behaves like HTTP for SSE and target status passthrough.
        sse = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=e19-sse", timeout=8.0)
        self.assertStatus(sse, 200, "SSE over HTTPS target")
        self.assertEqual(sse.body, b"data: 00\n\ndata: 01\n\ndata: 02\n\n")
        st = self.proxy(inst, "GET", "/status/503?body=down", timeout=6.0)
        self.assertStatus(st, 503, "target 503 passthrough over HTTPS")
        self.assertEqual(st.body, b"down")
        self.assertTrue(client.is_running())
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)

    def test_https_scheme_pointing_to_plaintext_target_port_returns_502_without_hanging(self):
        target = self.start_target(name="plain-origin")  # plaintext HTTP only
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetScheme="https", targetHost="127.0.0.1",
                                  targetPort=target.port, targetTlsInsecure=True, targetConnectTimeoutMs=1000)
        client = self.connect_client(api, inst, client_id="e19-wrong-scheme", insecure=True, expect_count=1)
        t0 = time.monotonic()
        reply = self.proxy(inst, "GET", "/ok", timeout=6.0)
        elapsed = time.monotonic() - t0
        self.assert_proxy_error(reply, 502, "BAD_GATEWAY")
        # SE t123: TLS-handshake timeout after TCP established is TARGET_TLS_ERROR -> 502 BAD_GATEWAY
        # within the shared targetConnectTimeoutMs deadline (1000ms -> ~1.0-1.2s, test upper bound 4s).
        self.assertGreaterEqual(elapsed, 0.8,
                                f"502 arrived in {elapsed:.2f}s, before the 1000ms TLS handshake deadline could expire")
        self.assertLessEqual(elapsed, 4.0,
                             f"https-to-plaintext TLS handshake timeout must return 502 within 4s (took {elapsed:.2f}s)")
        self.assertEqual(target.stats()["totalRequests"], 0, "plaintext HTTP handler must not see a parsed request")
        self.assertEqual(self.get_instance(api, inst["id"])["status"]["state"], "running")
        self.assertTrue(client.is_running())
        self.dump("e19-plaintext-1000ms.json", {
            "status": reply.status, "code": "BAD_GATEWAY", "elapsedSeconds": round(elapsed, 3),
            "targetConnectTimeoutMs": 1000, "targetPlainRequestsSeen": target.stats()["totalRequests"],
            "note": "SE t123: TCP established + TLS ClientHello unanswered => TlsTimeout/Abort4 => 502",
        })
        # The proxy is still healthy afterwards: fix target to plain HTTP on a fresh instance and verify.
        inst2 = self.make_instance(api, target, start=True, targetScheme="http", targetHost="127.0.0.1", targetPort=target.port)
        # No second client available for inst2 (round-robin pools are per instance); verify start + no-client 503 fast.
        self.assert_proxy_error(self.proxy(inst2, "GET", "/ok", timeout=3.0), 503, "NO_CLIENT_CONNECTED")

    def test_https_to_plaintext_default_10s_timeout_returns_502(self):
        """SE t123 default budget: targetConnectTimeoutMs=10000 => https->plaintext returns 502 at ~10s (not 504/hang)."""
        target = self.start_target(name="plain-origin-default")
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetScheme="https", targetHost="127.0.0.1",
                                  targetPort=target.port, targetTlsInsecure=True, targetConnectTimeoutMs=10000)
        client = self.connect_client(api, inst, client_id="e19-wrong-scheme-10s", insecure=True, expect_count=1)
        t0 = time.monotonic()
        reply = self.proxy(inst, "GET", "/ok", timeout=15.0)
        elapsed = time.monotonic() - t0
        self.assert_proxy_error(reply, 502, "BAD_GATEWAY")
        self.assertGreaterEqual(elapsed, 8.0,
                                f"default 10s TLS handshake deadline fired too early at {elapsed:.2f}s")
        self.assertLessEqual(elapsed, 13.0,
                             f"default 10s TLS handshake timeout took {elapsed:.2f}s (must return ~10s, not hang)")
        self.assertEqual(target.stats()["totalRequests"], 0, "plaintext HTTP handler must see zero HTTP requests")
        self.assertEqual(self.get_instance(api, inst["id"])["status"]["state"], "running")
        self.assertTrue(client.is_running())
        self.dump("e19-plaintext-default-10s.json", {
            "status": reply.status, "code": "BAD_GATEWAY", "elapsedSeconds": round(elapsed, 3),
            "targetConnectTimeoutMs": 10000, "targetPlainRequestsSeen": target.stats()["totalRequests"],
        })


@runner.tag("proxy", "p2")
class TestE20ErrorFormat(S.ProxyCase):
    """TC-E20 (R-85, P2): six proxy error envelopes are well-formed JSON without internal/secret leakage."""

    TC_ID = "TC-E20"
    REQUIREMENTS = ("R-85",)

    def test_six_proxy_error_envelopes_are_json_without_stack_paths_or_secrets(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, maxConcurrentRequests=1,
                                  maxRequestBodyBytes=1024, targetResponseHeaderTimeoutMs=5000)
        iid, tp = inst["id"], inst["tunnelPort"]
        token = inst["tunnelToken"]
        session_value = (api.cookie or "").split("=", 1)[-1]
        forbidden = [token, session_value, api.csrf or "", S.DEFAULT_ADMIN_PASSWORD]
        observed = []

        def check(resp, status, code):
            body = self.assert_proxy_error(resp, status, code)
            S.proxy_error_leak_check(self, resp, forbidden)
            self.assertNotIn("details", body["error"], f"proxy error envelope should only carry code/message: {body!r}")
            self.assertRegex(body["error"]["message"], r"\S", "error.message must be readable")
            observed.append({"status": resp.status, "code": body["error"]["code"], "bytes": len(resp.body)})
            return resp

        # 503 NO_CLIENT_CONNECTED
        r503a = self.proxy(inst, "GET", "/ok", timeout=4.0)
        check(r503a, 503, "NO_CLIENT_CONNECTED")

        client = self.connect_client(api, inst, client_id="e20", insecure=True, expect_count=1)

        # 503 CONCURRENCY_LIMIT (limit=1; /slow?ms=900 occupies the only slot)
        slow_result = {}

        def slow_call():
            try:
                slow_result["resp"] = self.proxy(inst, "GET", "/slow?ms=900&id=e20", timeout=8.0)
            except Exception as exc:  # noqa: BLE001
                slow_result["error"] = exc

        worker = threading.Thread(target=slow_call, daemon=True)
        worker.start()
        self.wait_target_requests(target, "/slow", 1, timeout=4.0)
        t0 = time.monotonic()
        r503b = self.proxy(inst, "GET", "/ok", timeout=4.0)
        limit_elapsed = time.monotonic() - t0
        check(r503b, 503, "CONCURRENCY_LIMIT")
        self.assertLessEqual(limit_elapsed, 1.0)
        worker.join(timeout=6.0)
        self.assertFalse(worker.is_alive())
        self.assertIsNone(slow_result.get("error"), f"slow request failed: {slow_result.get('error')!r}")
        self.assertStatus(slow_result["resp"], 200)

        # 405 METHOD_NOT_ALLOWED with Allow
        r405 = self.proxy(inst, "CONNECT", "evil.example:443", headers=[("Host", "evil.example:443")], timeout=5.0)
        check(r405, 405, "METHOD_NOT_ALLOWED")
        self.assertEqual(", ".join(p.strip() for p in (r405.header("allow") or "").split(",")),
                         "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS")

        # 413 PAYLOAD_TOO_LARGE
        r413 = self.proxy(inst, "POST", "/echo", body=S.rand_bytes(1025, 2), timeout=6.0)
        check(r413, 413, "PAYLOAD_TOO_LARGE")

        # 502 BAD_GATEWAY
        r502 = self.proxy(inst, "GET", "/close-before-headers", timeout=8.0)
        check(r502, 502, "BAD_GATEWAY")

        # 504 GATEWAY_TIMEOUT: PATCH the request-level header timeout from the initial 5000ms down to
        # 300ms.  Per SE t123 the server closes the existing tunnel and the client reconnects (~1s) to get
        # targetResponseHeaderTimeoutMs=300 in its new AUTH_OK.  Wait for that reconnect (503 during the
        # window is acceptable) and then assert the timed request finishes in ~0.3-2s.  Merely checking
        # "HTTP 504" would false-pass on the old 5000ms snapshot (which returns 504 at ~5s), so the
        # elapsed-time window is mandatory here.
        before_timeout_patch = self.get_instance(api, iid)
        reconnect = self.patch_hot_and_wait_reconnect(
            api, iid, {"targetResponseHeaderTimeoutMs": 300},
            expected_clients=1, timeout=2.2, what="E20 targetResponseHeaderTimeoutMs 5000->300 reconnect")
        self.assertEqual(reconnect["patched"]["targetResponseHeaderTimeoutMs"], 300)
        self.assertEqual(self.get_instance(api, iid)["status"]["since"], before_timeout_patch["status"]["since"])
        self.assertTrue(client.is_running(), "client must stay alive and auto-reconnect for the timeout hot PATCH")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        t_504 = time.monotonic()
        try:
            r504 = self.proxy(inst, "GET", "/hang-headers?gate=e20&maxWaitMs=10000", timeout=6.0)
        finally:
            target.release("e20")
        elapsed_504 = time.monotonic() - t_504
        check(r504, 504, "GATEWAY_TIMEOUT")
        self.assertGreaterEqual(elapsed_504, 0.25,
                                f"E20 504 arrived in {elapsed_504:.2f}s, before the new 300ms timeout could fire")
        self.assertLessEqual(elapsed_504, 2.0,
                             f"E20 504 took {elapsed_504:.2f}s — old 5000ms AUTH_OK snapshot is still in effect")

        self.dump("e20-envelopes.json", {
            "observed": observed, "tokenSha256Prefix": S.sha256_hex(token.encode())[:8],
            "headerTimeoutHot": {"reconnectSeconds": reconnect["reconnectSeconds"],
                                 "dropSeconds": reconnect["dropSeconds"],
                                 "request504Seconds": round(elapsed_504, 3),
                                 "oldSnapshotMs": 5000, "newValueMs": 300},
        })
        self.assertEqual(len({item["code"] for item in observed}), 6, f"expected six distinct proxy error codes: {observed!r}")
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertTrue(client.is_running())
        # Normal request still succeeds after all error paths.
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)

    def test_target_custom_500_bodies_pass_through_and_whitelist_403_is_plain_text_exception(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.connect_client(api, inst, client_id="e20-custom", insecure=True, expect_count=1)

        json_body = '{"custom":true,"reason":"upstream"}'
        r_json = self.proxy(inst, "GET", f"/status/500?body={quote(json_body, safe='')}&ct={quote('application/json', safe='')}",
                            timeout=5.0)
        self.assertStatus(r_json, 500, "target custom JSON 500 passthrough")
        self.assertEqual(r_json.body, json_body.encode("utf-8"), "target 500 JSON body was replaced")
        self.assertEqual(r_json.content_type, "application/json")
        self.assertEqual(r_json.json(), {"custom": True, "reason": "upstream"})
        self.assertNotIn("error", r_json.json(), "proxy must not wrap target 500 into its own error envelope")

        r_text = self.proxy(inst, "GET", "/status/500?body=plain-boom&ct=text/plain", timeout=5.0)
        self.assertStatus(r_text, 500, "target custom text 500 passthrough")
        self.assertEqual(r_text.body, b"plain-boom")
        self.assertEqual(r_text.content_type, "text/plain")

        # Whitelist rejection is the documented plain-text exception, not a JSON envelope.
        self.patch_instance(api, iid, {"ipWhitelist": ["10.0.0.0/8"]})
        denied = None
        deadline = time.monotonic() + 2.2
        while time.monotonic() < deadline:
            r = self.proxy(inst, "GET", "/ok", timeout=3.0)
            if r.status == 403:
                denied = r
                break
            time.sleep(0.05)
        self.assertIsNotNone(denied, "whitelist did not take effect within 2s")
        self.assert_forbidden_403(denied)
        self.assertNotIn(b'"error"', denied.body)
        self.patch_instance(api, iid, {"ipWhitelist": []})
        ok = None
        deadline = time.monotonic() + 2.2
        while time.monotonic() < deadline:
            r = self.proxy(inst, "GET", "/ok", timeout=3.0)
            if r.status == 200:
                ok = r
                break
            time.sleep(0.05)
        self.assertIsNotNone(ok)
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(target.stats()["hits"].get("/status/500"), 2)
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)
