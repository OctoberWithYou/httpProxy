"""TC-G03..G08: request accounting ledger, buckets, SSE metrics, tunnel metrics,
top IP/path normalization + cardinality, and error classification metrics.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-101..R-106, R-103, R-104
(docs/test-plan.md section 7.G and section 8.7).
"""
from __future__ import annotations

import secrets
import socket
import sys
import threading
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
import http_raw  # noqa: E402
import metrics_oracle  # noqa: E402
import runner  # noqa: E402


def sse_bytes(events: int) -> bytes:
    return b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(events))


class MetricsCase(S.ProxyCase):
    """Fresh single-instance + one online client with metricsIntervalSeconds=1 and a quiesced baseline."""

    def fresh_stack(self, inst_fields: dict | None = None, *, client_id: str | None = None, quiesce: bool = True):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True, **(inst_fields or {}))
        client = self.connect_client(api, inst, client_id=client_id or f"m-{secrets.token_hex(2)}",
                                     insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=30.0, interval=0.15) if quiesce else None
        return target, server, api, inst, client, baseline

    def tunnel_delta(self, before_snap: dict, after_snap: dict, direction: str, frame_type: str) -> int:
        return (int(((after_snap.get("tunnel") or {}).get(direction) or {}).get(frame_type, 0))
                - int(((before_snap.get("tunnel") or {}).get(direction) or {}).get(frame_type, 0)))


@runner.tag("metrics", "p0")
class TestG03RequestLedgers(MetricsCase):
    """TC-G03 (R-101): six accounting ledgers (success GET, white-list block, no-client, 413, relayed 503, SSE)."""

    TC_ID = "TC-G03"
    REQUIREMENTS = ("R-101",)

    def test_ledger1_success_get_ok(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        base_totals = dict(base["totals"])
        reply = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(reply, 200)
        self.assertEqual(reply.body, b"0123456789")

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            ip = self.row_for(s.get("ips", []), "ip", "127.0.0.1")
            p = self.row_for(s.get("paths", []), "path", "/ok")
            return d.get("http.requests") == 1 and d.get("requests.completed") == 1 and ip and ip.get("requests") == 1 and p and p.get("requests") == 1

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="ledger1 GET /ok snapshot")
        expected = {"http.requests": 1, "requests.completed": 1, "requests.failed": 0, "http.blocked": 0,
                    "http.requestBytes": 0, "http.responseBytes": 10, "target.requests": 1,
                    "target.requestBytes": 0, "target.responseBytes": 10, "target.failures": 0, "errors": 0}
        self.assert_totals_delta(base_totals, snap, expected)
        self.assertEqual(self.group_delta(base, snap, "methods", "GET"), 1)
        for m in ("POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT", "OTHER"):
            self.assertEqual(self.group_delta(base, snap, "methods", m), 0, f"methods[{m}] unexpectedly changed")
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "2xx"), 1)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "target.2xx"), 1)
        ip_row = self.row_for(snap["ips"], "ip", "127.0.0.1")
        self.assertEqual(ip_row.get("requests"), 1)
        self.assertEqual(ip_row.get("blocked", 0), 0)
        self.assertEqual(ip_row.get("requestBytes", 0), 0)
        self.assertEqual(ip_row.get("responseBytes"), 10)
        self.assertEqual(ip_row.get("errors", 0), 0)
        path_row = self.row_for(snap["paths"], "path", "/ok")
        self.assertEqual(path_row.get("requests"), 1)
        self.assertEqual(path_row.get("requestBytes", 0), 0)
        self.assertEqual(path_row.get("responseBytes"), 10)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsOutByType", "REQUEST"), 1)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "RESPONSE"), 1)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "TARGET_RESULT"), 1)
        self.assertEqual(self.group_delta(base, snap, "errorsByCategory", "target"), 0)
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)

    def test_ledger2_success_post_b(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        base_totals = dict(base["totals"])
        body = S.rand_bytes(50, 11)
        reply = self.proxy(inst, "POST", "/b", body=body, timeout=6.0)
        self.assertStatus(reply, 200)
        self.assertEqual(len(reply.body), 20)

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            p = self.row_for(s.get("paths", []), "path", "/b")
            return d.get("http.requests") == 1 and d.get("http.requestBytes") == 50 and p and p.get("requestBytes") == 50

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="ledger2 POST /b snapshot")
        expected = {"http.requests": 1, "requests.completed": 1, "requests.failed": 0, "http.blocked": 0,
                    "http.requestBytes": 50, "http.responseBytes": 20, "target.requests": 1,
                    "target.requestBytes": 50, "target.responseBytes": 20, "target.failures": 0, "errors": 0}
        self.assert_totals_delta(base_totals, snap, expected)
        self.assertEqual(self.group_delta(base, snap, "methods", "POST"), 1)
        self.assertEqual(self.group_delta(base, snap, "methods", "GET"), 0)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "2xx"), 1)
        ip_row = self.row_for(snap["ips"], "ip", "127.0.0.1")
        self.assertEqual(ip_row.get("requests"), 1)
        self.assertEqual(ip_row.get("requestBytes"), 50)
        self.assertEqual(ip_row.get("responseBytes"), 20)
        path_row = self.row_for(snap["paths"], "path", "/b")
        self.assertEqual(path_row.get("requests"), 1)
        self.assertEqual(path_row.get("requestBytes"), 50)
        self.assertEqual(path_row.get("responseBytes"), 20)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsOutByType", "REQUEST"), 1)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "RESPONSE"), 1)
        self.assertEqual(target.stats()["hits"].get("/b"), 1)

    def test_ledger6_normal_sse_counts_events_bytes_and_streams(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        base_totals = dict(base["totals"])
        reply = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=g03-sse", timeout=8.0)
        self.assertStatus(reply, 200)
        self.assertEqual(reply.body, sse_bytes(3))

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            p = self.row_for(s.get("paths", []), "path", "/sse")
            return (d.get("http.requests") == 1 and d.get("sse.events") == 3 and d.get("sse.streams.completed") == 1
                    and p and p.get("responseBytes") == 30)

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="ledger6 normal SSE snapshot")
        expected = {"http.requests": 1, "requests.completed": 1, "requests.failed": 0, "http.blocked": 0,
                    "http.requestBytes": 0, "http.responseBytes": 30,
                    "sse.streams.started": 1, "sse.streams.completed": 1, "sse.streams.aborted": 0,
                    "sse.events": 3, "sse.bytes": 30,
                    "target.requests": 1, "target.sseEvents": 3, "target.sseBytes": 30, "target.failures": 0, "errors": 0}
        self.assert_totals_delta(base_totals, snap, expected)
        self.assertEqual(self.group_delta(base, snap, "methods", "GET"), 1)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "2xx"), 1,
                         "SSE_HEAD status must count in statusClasses (sse_started)")
        ip_row = self.row_for(snap["ips"], "ip", "127.0.0.1")
        self.assertEqual(ip_row.get("requests"), 1)
        self.assertEqual(ip_row.get("responseBytes"), 30)
        path_row = self.row_for(snap["paths"], "path", "/sse")
        self.assertEqual(path_row.get("requests"), 1)
        self.assertEqual(path_row.get("responseBytes"), 30)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsOutByType", "REQUEST"), 1)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "SSE_HEAD"), 1)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "SSE_CHUNK"), 3)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "SSE_END"), 1)
        self.assertGreaterEqual(self.tunnel_delta(base, snap, "packetsOutByType", "WINDOW_UPDATE"), 2)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsInByType", "TARGET_RESULT"), 1)
        self.assertEqual(target.stats()["hits"].get("/sse"), 1)

    def test_ledger4_whitelist_block_counts_only_blocked(self):
        target, server, api, inst, client, base = self.fresh_stack({"ipWhitelist": ["10.0.0.0/8"]})
        iid = inst["id"]
        base_totals = dict(base["totals"])
        reply = self.proxy(inst, "GET", "/blocked", timeout=6.0)
        self.assert_forbidden_403(reply)

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            ip = self.row_for(s.get("ips", []), "ip", "127.0.0.1")
            return d.get("http.blocked") == 1 and ip and ip.get("blocked") == 1

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="ledger4 blocked snapshot")
        self.assert_totals_delta(base_totals, snap, {
            "http.blocked": 1, "http.requests": 0, "requests.completed": 0, "requests.failed": 0,
            "http.requestBytes": 0, "http.responseBytes": 0, "target.requests": 0, "target.failures": 0, "errors": 0,
        })
        for method in ("GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT", "OTHER"):
            self.assertEqual(self.group_delta(base, snap, "methods", method), 0, f"methods[{method}] changed on blocked request")
        for cls in ("1xx", "2xx", "3xx", "4xx", "5xx", "target.1xx", "target.2xx", "target.3xx", "target.4xx", "target.5xx"):
            self.assertEqual(self.group_delta(base, snap, "statusClasses", cls), 0, f"statusClasses[{cls}] changed on blocked request")
        ip_row = self.row_for(snap["ips"], "ip", "127.0.0.1")
        self.assertEqual(ip_row.get("requests", 0), 0)
        self.assertEqual(ip_row.get("blocked"), 1)
        self.assertIsNone(self.row_for(snap["paths"], "path", "/blocked"), "blocked path must not appear in paths[]")
        self.assertEqual(target.stats()["totalRequests"], 0)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsOutByType", "REQUEST"), 0, "blocked request must not be dispatched")

    def test_ledger5_no_client_503_counts_admitted_failed_and_per_ip_path(self):
        target, server, api, inst, client, base = self.fresh_stack(client_id="g03-l5-initial")
        iid = inst["id"]
        base_totals = dict(base["totals"])
        # Stop the client gracefully (Ctrl+Break) so the ledger is not polluted by an abrupt-reset
        # tunnel.client error; the NO_CLIENT_CONNECTED accounting itself is asserted below and in E15.
        rc = client.proc.stop_graceful(timeout=3.0, event="break")
        self.assertEqual(rc, 0, f"client graceful stop exit code {rc}")
        self.wait_connected(api, iid, 0, timeout=2.5)
        reply = self.proxy(inst, "GET", "/ok", timeout=4.0)
        self.assert_proxy_error(reply, 503, "NO_CLIENT_CONNECTED")

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            ip = self.row_for(s.get("ips", []), "ip", "127.0.0.1")
            p = self.row_for(s.get("paths", []), "path", "/ok")
            return d.get("http.requests") == 1 and d.get("requests.failed") == 1 and ip and ip.get("requests") == 1 and p and p.get("requests") == 1

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="ledger5 no-client snapshot")
        self.assert_totals_delta(base_totals, snap, {
            "http.requests": 1, "requests.failed": 1, "requests.completed": 0, "http.blocked": 0,
            "http.requestBytes": 0, "http.responseBytes": 0, "target.requests": 0, "target.failures": 0,
        })
        # AC-111 row 5 does not constrain the fault-error counter; the final RC counts the preceding
        # client disconnect as tunnel.connection error (0 or 1 depending on shutdown timing is acceptable here).
        self.assertIn(metrics_oracle.numeric_delta(base_totals, snap["totals"]).get("errors", 0), (0, 1),
                      "row5 may only carry the client-disconnect tunnel.connection error (0 or 1)")
        self.assertEqual(self.group_delta(base, snap, "methods", "GET"), 1)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "5xx"), 1)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "target.5xx"), 0)
        ip_row = self.row_for(snap["ips"], "ip", "127.0.0.1")
        self.assertEqual(ip_row.get("requests"), 1, "request_admitted counts per-IP requests even when dispatch fails")
        self.assertEqual(ip_row.get("blocked", 0), 0)
        path_row = self.row_for(snap["paths"], "path", "/ok")
        self.assertEqual(path_row.get("requests"), 1, "request_admitted counts per-path requests even when dispatch fails")
        self.assertEqual(self.tunnel_delta(base, snap, "packetsOutByType", "REQUEST"), 0, "no REQUEST may be dispatched without a client")
        self.assertEqual(target.stats()["totalRequests"], 0)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        # Restore a client to prove the instance kept serving and old 503 is not replayed.
        fresh = self.connect_client(api, inst, client_id="g03-l5-new", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=6.0), 200)
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)
        self.assertTrue(fresh.is_running())

    def test_ledger3_413_counts_4xx_failed_and_no_target(self):
        target, server, api, inst, client, base = self.fresh_stack({"maxRequestBodyBytes": 1024})
        iid = inst["id"]
        base_totals = dict(base["totals"])
        reply = self.proxy(inst, "POST", "/echo", body=S.rand_bytes(1025, 13), timeout=6.0)
        self.assert_proxy_error(reply, 413, "PAYLOAD_TOO_LARGE")

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            return d.get("http.requests") == 1 and d.get("requests.failed") == 1 and d.get("http.requestBytes", 0) == 0

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="ledger3 413 snapshot")
        self.assert_totals_delta(base_totals, snap, {
            "http.requests": 1, "requests.failed": 1, "requests.completed": 0, "http.blocked": 0,
            "http.requestBytes": 0, "http.responseBytes": 0, "target.requests": 0, "target.failures": 0, "errors": 0,
        })
        self.assertEqual(self.group_delta(base, snap, "methods", "POST"), 1)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "4xx"), 1)
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "5xx"), 0)
        self.assertEqual(self.tunnel_delta(base, snap, "packetsOutByType", "REQUEST"), 0, "413 must not dispatch a REQUEST")
        self.assertEqual(target.stats()["totalRequests"], 0)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)


@runner.tag("metrics", "p1")
class TestG04Buckets(MetricsCase):
    """TC-G04 (R-102): latency/size buckets and SSE duration buckets recorded consistently."""

    TC_ID = "TC-G04"
    REQUIREMENTS = ("R-102",)

    def _bucket_sum(self, snap: dict, prefix: str, tags: list[str]) -> int:
        return sum(int(snap["buckets"].get(f"{prefix}.{tag}", 0)) for tag in tags if tag != "total")

    def _bucket_delta(self, before: dict, after: dict, prefix: str, tag: str) -> int:
        key = f"{prefix}.{tag}"
        return int(after["buckets"].get(key, 0)) - int(before["buckets"].get(key, 0))

    def test_latency_size_and_sse_duration_bucket_accounting(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        lat_tags = ["10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s"]
        size_tags = ["1KB", "10KB", "100KB", "1MB", ">1MB"]

        body = S.rand_bytes(2048, 21)
        reply = self.proxy(inst, "POST", "/status/200?body=12345&ct=text/plain", body=body, timeout=6.0)
        self.assertStatus(reply, 200)
        self.assertEqual(reply.body, b"12345")

        def ready1(s):
            return (self._bucket_delta(base, s, "latency.server", "total") == 1
                    and self._bucket_delta(base, s, "size.request", "total") == 1
                    and self._bucket_delta(base, s, "size.response", "total") == 1
                    and self._bucket_delta(base, s, "latency.target", "total") == 1)

        snap1 = self.wait_snapshot(api, ready1, instance_id=iid, timeout=12.0, what="buckets after one request")
        # Latency totals equal the sum of the seven non-total buckets, exactly one bucket incremented by 1.
        self.assertEqual(self._bucket_delta(base, snap1, "latency.server", "total"), 1)
        self.assertEqual(self._bucket_delta(base, snap1, "latency.target", "total"), 1)
        for prefix in ("latency.server", "latency.target"):
            total_delta = self._bucket_delta(base, snap1, prefix, "total")
            self.assertEqual(sum(self._bucket_delta(base, snap1, prefix, tag) for tag in lat_tags), total_delta,
                             f"{prefix} bucket sum must equal total")
            non_zero = [(tag, self._bucket_delta(base, snap1, prefix, tag)) for tag in lat_tags
                        if self._bucket_delta(base, snap1, prefix, tag) != 0]
            self.assertEqual(len(non_zero), 1, f"{prefix} exactly one latency bucket must increment: {non_zero!r}")
            self.assertEqual(non_zero[0][1], 1)
            self.assertEqual(snap1["buckets"][f"{prefix}.total"],
                             self._bucket_sum(snap1, prefix, lat_tags + ["total"]), f"{prefix}.total must equal bucket sum")
        # Request 2048 B -> 10KB bucket; response 5 B -> 1KB bucket.
        self.assertEqual(self._bucket_delta(base, snap1, "size.request", "total"), 1)
        self.assertEqual(self._bucket_delta(base, snap1, "size.request", "10KB"), 1,
                         f"2048-byte request should fall in the 10KB bucket: {snap1['buckets']!r}")
        self.assertEqual(self._bucket_delta(base, snap1, "size.response", "total"), 1)
        self.assertEqual(self._bucket_delta(base, snap1, "size.response", "1KB"), 1,
                         f"5-byte response should fall in the 1KB bucket: {snap1['buckets']!r}")
        self.assertEqual(self._bucket_delta(base, snap1, "size.targetResponse", "total"), 1)
        self.assertEqual(self._bucket_delta(base, snap1, "size.targetResponse", "1KB"), 1)
        for prefix, tags in (("size.request", size_tags), ("size.response", size_tags), ("size.targetResponse", size_tags)):
            self.assertEqual(sum(self._bucket_delta(base, snap1, prefix, tag) for tag in tags),
                             self._bucket_delta(base, snap1, prefix, "total"), f"{prefix} bucket sum must equal total")
        self.assertGreaterEqual(snap1["gauges"]["latency.server.maxMs"], 0)
        self.assertGreaterEqual(snap1["gauges"]["latency.target.maxMs"], 0)

        # Normal SSE -> duration buckets only; server latency total is NOT incremented for SSE.
        prev = snap1
        sse_reply = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=g04-sse", timeout=8.0)
        self.assertStatus(sse_reply, 200)
        self.assertEqual(sse_reply.body, sse_bytes(3))

        def ready2(s):
            return (self._bucket_delta(base, s, "duration.sse", "total") == 1
                    and self._bucket_delta(base, s, "duration.targetSse", "total") == 1
                    and s["totals"]["sse.streams.completed"] - base["totals"]["sse.streams.completed"] == 1)

        snap2 = self.wait_snapshot(api, ready2, instance_id=iid, timeout=12.0, what="SSE duration buckets")
        self.assertEqual(self._bucket_delta(base, snap2, "duration.sse", "total"), 1)
        self.assertEqual(self._bucket_delta(base, snap2, "duration.targetSse", "total"), 1)
        for prefix in ("duration.sse", "duration.targetSse"):
            total_delta = self._bucket_delta(base, snap2, prefix, "total")
            self.assertEqual(sum(self._bucket_delta(base, snap2, prefix, tag) for tag in lat_tags), total_delta)
            non_zero = [tag for tag in lat_tags if self._bucket_delta(base, snap2, prefix, tag) != 0]
            self.assertEqual(len(non_zero), 1, f"{prefix} exactly one duration bucket increments: {non_zero!r}")
        self.assertEqual(self._bucket_delta(base, snap2, "latency.server", "total"), 1,
                         "SSE must not increment latency.server.total")
        self.assertEqual(self._bucket_delta(base, snap2, "size.response", "total"), 1,
                         "SSE duration is tracked separately, not via size.response buckets")
        self.assertEqual(snap2["buckets"]["duration.sse.total"],
                         self._bucket_sum(snap2, "duration.sse", lat_tags + ["total"]))


@runner.tag("metrics", "proxy", "p1")
class TestG05SseMetrics(MetricsCase):
    """TC-G05 (R-103): SSE started/completed/aborted gauges, events/bytes, series and at-most-once aborted."""

    TC_ID = "TC-G05"
    REQUIREMENTS = ("R-103",)

    def test_normal_inflight_and_aborted_sse_stream_metrics(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        base_totals = dict(base["totals"])

        # 1) Normal 3-event SSE.
        r = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=g05-normal", timeout=8.0)
        self.assertStatus(r, 200)
        self.assertEqual(r.body, sse_bytes(3))
        s1 = self.wait_totals(api, base_totals, {
            "http.requests": 1, "requests.completed": 1, "sse.streams.started": 1,
            "sse.streams.completed": 1, "sse.streams.aborted": 0, "sse.events": 3, "sse.bytes": 30,
            "target.sseEvents": 3, "target.sseBytes": 30, "http.responseBytes": 30,
        }, instance_id=iid, timeout=12.0, what="normal SSE metrics")
        self.assertEqual(s1["gauges"]["requests.inFlight"], 0)

        # 2) One long SSE stays in flight while a shorter one is counted: started - completed - aborted == 1.
        stream = self.open_stream(inst, "GET", "/sse?events=8&gapMs=200&id=g05-long", timeout=12.0)
        try:
            stream.read_head(timeout=3.0)
            self.assertEqual(stream.status, 200)
            stream.read_until(lambda b: b"data: 00\n\n" in b, timeout=3.0)
            inflight = self.wait_snapshot(
                api,
                lambda s: (s["totals"]["sse.streams.started"] - base_totals["sse.streams.started"] == 2
                           and s["totals"]["sse.streams.completed"] - base_totals["sse.streams.completed"] == 1
                           and s["totals"]["sse.streams.aborted"] - base_totals["sse.streams.aborted"] == 0),
                instance_id=iid, timeout=6.0, what="one SSE in flight (started 2, completed 1, aborted 0)",
            )
            diff = (inflight["totals"]["sse.streams.started"] - inflight["totals"]["sse.streams.completed"]
                    - inflight["totals"]["sse.streams.aborted"])
            self.assertEqual(diff, 1, f"in-flight SSE gauge must be started-completed-aborted == 1, got {diff}")
            body = stream.read_to_end(timeout=8.0)
        finally:
            stream.close()
        self.assertEqual(body, sse_bytes(8))
        s2 = self.wait_totals(api, base_totals, {
            "sse.streams.started": 2, "sse.streams.completed": 2, "sse.streams.aborted": 0,
            "sse.events": 11, "sse.bytes": 110, "requests.completed": 2, "target.sseEvents": 11, "target.sseBytes": 110,
        }, instance_id=iid, timeout=12.0, what="both normal SSE streams completed")
        self.assertEqual((s2["totals"]["sse.streams.started"] - s2["totals"]["sse.streams.completed"]
                          - s2["totals"]["sse.streams.aborted"]), 0, "in-flight gauge must return to 0 after completion")
        self.assertLessEqual(len(s2["sseSeries"]), 60)
        self.assertTrue(any(v > 0 for v in s2["sseSeries"]), f"sseSeries should contain recent nonzero event counts: {s2['sseSeries']!r}")
        self.assertGreater(s2["totals"]["sse.streams.started"], 0)
        avg = s2["totals"]["sse.events"] / s2["totals"]["sse.streams.started"]
        self.assertAlmostEqual(avg, 11 / 2, places=6)

        # 3) Downstream abort of an infinite SSE: started+1, aborted+1, completed unchanged, failed+1.
        inf = self.open_stream(inst, "GET", "/sse/infinite?size=4096&intervalMs=5&id=g05-abort", timeout=10.0)
        inf.read_head(timeout=3.0)
        self.assertEqual(inf.status, 200)
        inf.read_until(lambda b: len(b) >= 4096, timeout=4.0)
        inf.close()
        s3 = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.aborted"] - s2["totals"]["sse.streams.aborted"] >= 1
                       and s["totals"]["requests.failed"] - s2["totals"]["requests.failed"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="aborted SSE metrics",
        )
        self.assertEqual(s3["totals"]["sse.streams.started"] - s2["totals"]["sse.streams.started"], 1)
        self.assertEqual(s3["totals"]["sse.streams.aborted"] - s2["totals"]["sse.streams.aborted"], 1)
        self.assertEqual(s3["totals"]["sse.streams.completed"] - s2["totals"]["sse.streams.completed"], 0,
                         "aborted stream must not increment completed")
        self.assertEqual(s3["totals"]["requests.failed"] - s2["totals"]["requests.failed"], 1)
        self.assertEqual(s3["totals"]["requests.completed"] - s2["totals"]["requests.completed"], 0)
        self.assertEqual((s3["totals"]["sse.streams.started"] - s3["totals"]["sse.streams.completed"]
                          - s3["totals"]["sse.streams.aborted"]), 0)
        # Aborted is counted at most once per stream (wait one more aggregation period, it must not grow again).
        time.sleep(1.3)
        s4 = self.snapshot(api, iid)
        self.assertEqual(s4["totals"]["sse.streams.aborted"], s3["totals"]["sse.streams.aborted"],
                         "sse.streams.aborted incremented more than once for one aborted stream")
        self.assertLessEqual(len(s4["sseSeries"]), 60)
        self.assertLessEqual(len(s4["requestSeries"]), 60)


@runner.tag("metrics", "tunnel", "p1")
class TestG06TunnelMetrics(MetricsCase):
    """TC-G06 (R-104): tunnel opens/closes/active, frame by-type counters, wire vs payload bytes, heartbeats, level/window."""

    TC_ID = "TC-G06"
    REQUIREMENTS = ("R-104",)

    def test_tunnel_metrics_lifecycle_frames_heartbeats_and_negotiation(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True, heartbeatIntervalSeconds=1)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        base = harness.quiesce(api, timeout=30.0, interval=0.15)
        base_totals = dict(base["totals"])
        self.assertEqual(base_totals["tunnel.opens"], 0, "no client connected yet -> tunnel.opens=0")
        self.assertEqual(base["gauges"]["tunnel.active"], 0)
        self.assertEqual(base["gauges"]["connectedClients"], 0)
        self.assertEqual(base["instances"][0]["connectedClients"], 0)
        self.assertEqual(base["tunnel"]["compressionLevel"], 12)
        self.assertEqual(base["tunnel"]["window"], "512KB")
        for key in ("packetsOutByType", "packetsInByType"):
            self.assertGreaterEqual(len(base["tunnel"][key]), 9, f"tunnel.{key} must at least have 9 frame-type keys")

        client = self.connect_client(api, inst, client_id="g06", insecure=True, expect_count=1)
        snap_open = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["tunnel.opens"] - base_totals["tunnel.opens"] == 1
                       and s["gauges"]["tunnel.active"] == 1 and s["gauges"]["connectedClients"] == 1
                       and s["instances"][0]["connectedClients"] == 1),
            timeout=12.0, what="tunnel opened metrics",
        )
        self.assertEqual(snap_open["totals"]["tunnel.closes"] - base_totals["tunnel.closes"], 0)
        self.assertEqual(snap_open["instances"][0]["totals"]["tunnel.active"], 1)

        # Normal request: REQUEST out, RESPONSE in, TARGET_RESULT in; bytes/payload grow.
        before_req = self.snapshot(api, iid)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=6.0), 200)
        snap_req = self.wait_snapshot(
            api,
            lambda s: s["totals"]["tunnel.payloadOut"] > before_req["totals"]["tunnel.payloadOut"]
            and s["totals"]["tunnel.payloadIn"] > before_req["totals"]["tunnel.payloadIn"],
            instance_id=iid, timeout=12.0, what="tunnel frame metrics after /ok",
        )
        self.assertEqual(self.tunnel_delta(before_req, snap_req, "packetsOutByType", "REQUEST"), 1)
        self.assertEqual(self.tunnel_delta(before_req, snap_req, "packetsInByType", "RESPONSE"), 1)
        self.assertEqual(self.tunnel_delta(before_req, snap_req, "packetsInByType", "TARGET_RESULT"), 1)
        td = metrics_oracle.numeric_delta(before_req["totals"], snap_req["totals"])
        self.assertGreater(td.get("tunnel.bytesOut", 0), 0)
        self.assertGreater(td.get("tunnel.bytesIn", 0), 0)
        self.assertGreater(td.get("tunnel.payloadOut", 0), 0)
        self.assertGreater(td.get("tunnel.payloadIn", 0), 0)
        self.assertGreaterEqual(snap_req["totals"]["tunnel.packetsOut"], before_req["totals"]["tunnel.packetsOut"] + 1)
        self.assertEqual(snap_req["totals"]["tunnel.opens"] - snap_req["totals"]["tunnel.closes"], 1,
                         "tunnel.active must equal opens - closes")

        # SSE: SSE_HEAD/SSE_CHUNK/SSE_END arrive from the client; REQUEST/TARGET_RESULT/WINDOW_UPDATE flow out/in.
        before_sse = self.snapshot(api, iid)
        reply = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=g06-sse", timeout=8.0)
        self.assertStatus(reply, 200)
        self.assertEqual(reply.body, sse_bytes(3))
        snap_sse = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.completed"] - before_sse["totals"]["sse.streams.completed"] >= 1
                       and s["totals"]["tunnel.payloadIn"] > before_sse["totals"]["tunnel.payloadIn"]),
            instance_id=iid, timeout=12.0, what="SSE tunnel frame metrics",
        )
        self.assertEqual(self.tunnel_delta(before_sse, snap_sse, "packetsOutByType", "REQUEST"), 1)
        self.assertEqual(self.tunnel_delta(before_sse, snap_sse, "packetsInByType", "SSE_HEAD"), 1)
        self.assertEqual(self.tunnel_delta(before_sse, snap_sse, "packetsInByType", "SSE_CHUNK"), 3)
        self.assertEqual(self.tunnel_delta(before_sse, snap_sse, "packetsInByType", "SSE_END"), 1)
        self.assertEqual(self.tunnel_delta(before_sse, snap_sse, "packetsInByType", "TARGET_RESULT"), 1)
        self.assertGreaterEqual(self.tunnel_delta(before_sse, snap_sse, "packetsOutByType", "WINDOW_UPDATE"), 2)
        td_sse = metrics_oracle.numeric_delta(before_sse["totals"], snap_sse["totals"])
        self.assertGreater(td_sse.get("tunnel.bytesIn", 0), 0)
        self.assertGreater(td_sse.get("tunnel.payloadIn", 0), 0)

        # Heartbeats flow in both directions at ~1s interval while idle.
        hb_base = self.snapshot(api, iid)
        snap_hb = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["tunnel.heartbeatsOut"] >= hb_base["totals"]["tunnel.heartbeatsOut"] + 2
                       and s["totals"]["tunnel.heartbeatsIn"] >= hb_base["totals"]["tunnel.heartbeatsIn"] + 2),
            instance_id=iid, timeout=6.0, what="bidirectional heartbeat tunnel metrics",
        )
        self.assertEqual(self.tunnel_delta(hb_base, snap_hb, "packetsOutByType", "HEARTBEAT"),
                         snap_hb["totals"]["tunnel.heartbeatsOut"] - hb_base["totals"]["tunnel.heartbeatsOut"])
        self.assertEqual(self.tunnel_delta(hb_base, snap_hb, "packetsInByType", "HEARTBEAT"),
                         snap_hb["totals"]["tunnel.heartbeatsIn"] - hb_base["totals"]["tunnel.heartbeatsIn"])
        self.assertGreaterEqual(self.tunnel_delta(hb_base, snap_hb, "packetsOutByType", "HEARTBEAT"), 2)
        self.assertGreaterEqual(self.tunnel_delta(hb_base, snap_hb, "packetsInByType", "HEARTBEAT"), 2)
        self.assertEqual(target.stats()["totalRequests"], 2, "heartbeats must not reach the target")

        # A wrong-token connection attempt does not increase tunnel.opens.
        before_bad = self.snapshot(api, iid)
        try:
            bad = S.probes.probe_tunnel_auth(tp, "W" * 43, client_id="g06-bad", timeout=3.0)
        except Exception as exc:  # noqa: BLE001 - closed connection is also a rejection
            bad = {"ok": False, "error": str(exc)}
        self.assertFalse(bad.get("ok"))
        time.sleep(1.3)
        after_bad = self.snapshot(api, iid)
        self.assertEqual(after_bad["totals"]["tunnel.opens"], before_bad["totals"]["tunnel.opens"],
                         "rejected token attempt must not count as tunnel.opens")
        self.assertEqual(after_bad["gauges"]["connectedClients"], 1)
        self.assertEqual(after_bad["totals"]["tunnel.opens"] - after_bad["totals"]["tunnel.closes"], 1)

        # Current instance config level/window are reflected and follow a hot PATCH.
        self.assertEqual(after_bad["tunnel"]["compressionLevel"], 12)
        self.assertEqual(after_bad["tunnel"]["window"], "512KB")
        self.patch_instance(api, iid, {"compressionLevel": 15})
        snap_level = self.wait_snapshot(
            api, lambda s: s["tunnel"]["compressionLevel"] == 15 and s["tunnel"]["window"] == "1MB",
            instance_id=iid, timeout=5.0, what="tunnel metrics reflect PATCHed compressionLevel 15 -> 1MB",
        )
        self.assertEqual(snap_level["tunnel"]["compressionLevel"], 15)
        self.assertEqual(snap_level["tunnel"]["window"], "1MB")
        # Existing tunnel keeps working at its connection-level value; new connection negotiates 15.
        self.assertEqual(self.proxy(inst, "GET", "/ok", timeout=6.0).status, 200)

        # Disconnect: closes +1, active 0, opens-closes == 0.
        client.kill()
        self.wait_connected(api, iid, 0, timeout=2.5)
        snap_closed = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["tunnel.closes"] - after_bad["totals"]["tunnel.closes"] >= 1
                       and s["gauges"]["tunnel.active"] == 0 and s["gauges"]["connectedClients"] == 0),
            timeout=12.0, what="tunnel closed metrics",
        )
        self.assertEqual(snap_closed["totals"]["tunnel.closes"] - after_bad["totals"]["tunnel.closes"], 1)
        self.assertEqual(snap_closed["totals"]["tunnel.opens"] - snap_closed["totals"]["tunnel.closes"], 0)
        self.assertGreaterEqual(snap_closed["totals"]["tunnel.opens"] - snap_closed["totals"]["tunnel.closes"], 0)
        self.assertEqual(snap_closed["instances"][0]["totals"]["tunnel.active"], 0)


@runner.tag("metrics", "p1")
class TestG07TopAndNormalization(MetricsCase):
    """TC-G07 (R-105): path normalization, methods, sorting, previous-period flags, cardinality limits."""

    TC_ID = "TC-G07"
    REQUIREMENTS = ("R-105",)

    def test_path_normalization_methods_sorting_and_previous_period_carryover(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        base_totals = dict(base["totals"])
        for path in ("/users/123", "/users/456", "/users/abc", "/items/42?x=1"):
            r = self.proxy(inst, "GET", path, timeout=5.0)
            self.assertStatus(r, 404, f"target 404 for {path}")
        brew = self.proxy(inst, "BREW", "/echo", timeout=5.0)
        self.assert_proxy_error(brew, 405, "METHOD_NOT_ALLOWED")
        ok = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(ok, 200)

        def ready(s):
            d = metrics_oracle.numeric_delta(base_totals, s["totals"])
            p = self.row_for(s.get("paths", []), "path", "/users/#")
            return d.get("http.requests") == 6 and p and p.get("requests") == 2 and s["methods"].get("OTHER", 0) >= 1

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="normalized paths snapshot")
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 6, "4 path GETs + BREW + GET /ok")
        self.assertEqual(self.group_delta(base, snap, "methods", "GET"), 5)
        self.assertEqual(self.group_delta(base, snap, "methods", "OTHER"), 1, "unknown method BREW must map to OTHER")
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "4xx"), 5, "4 target 404s + 405")
        self.assertEqual(self.group_delta(base, snap, "statusClasses", "2xx"), 1)
        rows = {r["path"]: r for r in snap["paths"]}
        self.assertIn("/users/#", rows, f"numeric segment not normalized: {list(rows)!r}")
        self.assertIn("/users/abc", rows, f"non-numeric segment must stay: {list(rows)!r}")
        self.assertIn("/items/#", rows, f"numeric segment before query not normalized: {list(rows)!r}")
        self.assertEqual(rows["/users/#"]["requests"], 2, "/users/123 and /users/456 must aggregate under /users/#")
        self.assertEqual(rows["/users/abc"]["requests"], 1)
        self.assertEqual(rows["/items/#"]["requests"], 1, "/items/42?x=1 must normalize to /items/# and drop query")
        self.assertNotIn("/items/42", rows)
        self.assertNotIn("/items/42?x=1", rows)
        # Sorting: requests desc, then path ascending; __overflow__ last.
        normal_rows = [r for r in snap["paths"] if r["path"] != "__overflow__"]
        keys = [(-int(r["requests"]), r["path"]) for r in normal_rows]
        self.assertEqual(keys, sorted(keys), f"paths[] not sorted by requests desc then path asc: {normal_rows!r}")
        if any(r["path"] == "__overflow__" for r in snap["paths"]):
            self.assertEqual(snap["paths"][-1]["path"], "__overflow__")
        normal_ips = [r for r in snap["ips"] if r["ip"] != "__overflow__"]
        ip_keys = [(-int(r["requests"]), r["ip"]) for r in normal_ips]
        self.assertEqual(ip_keys, sorted(ip_keys), f"ips[] not sorted by requests desc then ip asc: {normal_ips!r}")
        self.assertEqual(target.stats()["totalRequests"], 5, "BREW must not reach the target; four 404s + /ok do")

        # A quiet aggregation period reuses the previous non-empty paths/ips and raises the *FromPreviousPeriod flags.
        prev_rows = list(snap["paths"])
        prev_ips = list(snap["ips"])
        carry = self.wait_snapshot(
            api,
            lambda s: s.get("pathsFromPreviousPeriod") is True and s.get("ipsFromPreviousPeriod") is True,
            instance_id=iid, timeout=10.0, what="previous-period carry-over flags",
        )
        self.assertEqual(carry["paths"], prev_rows, "carried-over paths rows must be unchanged")
        self.assertEqual(carry["ips"], prev_ips, "carried-over ips rows must be unchanged")

    def test_max_paths_and_store_top_paths_cardinality_with_overflow_row_last(self):
        target, server, api, inst, client, base = self.fresh_stack()
        iid = inst["id"]
        self.patch_config(api, {"metricsMaxPaths": 1, "metricsStoreTopPaths": 1})
        # Wait for the next period so the new limits are active before the measured requests.
        prev_ts = base["ts"]
        self.wait_snapshot(api, lambda s: s["ts"] > prev_ts, timeout=6.0, what="next aggregation period after maxPaths PATCH")
        start = self.snapshot(api, iid)
        for path in ("/p1", "/p2", "/p3"):
            self.assertStatus(self.proxy(inst, "GET", path, timeout=5.0), 404)

        def ready(s):
            paths = s.get("paths", [])
            total = sum(int(r.get("requests", 0)) for r in paths)
            return total >= 3 and any(r.get("path") == "__overflow__" for r in paths)

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="maxPaths=1 overflow snapshot")
        rows = snap["paths"]
        normal = [r for r in rows if r["path"] != "__overflow__"]
        overflow = self.row_for(rows, "path", "__overflow__")
        self.assertLessEqual(len(normal), 1, f"metricsMaxPaths=1 allows at most one normal row: {rows!r}")
        self.assertIsNotNone(overflow, f"expected __overflow__ row when more than maxPaths distinct paths were seen: {rows!r}")
        self.assertEqual(rows[-1]["path"], "__overflow__", f"__overflow__ must sort last regardless of count: {rows!r}")
        self.assertGreaterEqual(overflow["requests"], 2, f"overflow row must aggregate excess paths: {overflow!r}")
        self.assertEqual(sum(int(r["requests"]) for r in rows), 3, "all three requests must be accounted in paths rows")
        self.assertLessEqual(len(normal), 1, "metricsStoreTopPaths=1 caps stored normal rows")

        # metricsStoreTopPaths=1 with metricsMaxPaths=10 (no overflow expected): at most one Top row stored.
        self.patch_config(api, {"metricsMaxPaths": 10, "metricsStoreTopPaths": 1})
        # Wait one quiet rollover so the previous period rows are flushed, then issue three fresh paths.
        self.wait_snapshot(api, lambda s: s["ts"] >= snap["ts"] + 2, timeout=8.0, what="two rollovers after limits change")
        for path in ("/q1", "/q2", "/q3"):
            self.assertStatus(self.proxy(inst, "GET", path, timeout=5.0), 404)

        def ready2(s):
            paths = s.get("paths", [])
            return s["ts"] >= snap["ts"] + 2 and any(r.get("path", "").startswith("/q") for r in paths)

        snap2 = self.wait_snapshot(api, ready2, instance_id=iid, timeout=12.0, what="storeTopPaths=1 snapshot")
        rows2 = snap2["paths"]
        self.assertLessEqual(len([r for r in rows2 if r["path"] != "__overflow__"]), 1,
                             f"metricsStoreTopPaths=1 allows at most one Top row (maxPaths=10 so no overflow): {rows2!r}")
        self.assertIsNone(self.row_for(rows2, "path", "__overflow__"),
                          f"no overflow row expected when 3 paths < metricsMaxPaths=10: {rows2!r}")

    def test_max_ips_and_store_top_ips_cardinality_across_ipv4_ipv6_sources(self):
        target = self.start_target()
        server = self.start_server(admin_bind=None)  # dual-stack: admin API still reachable on 127.0.0.1
        api = self.new_api(server)
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="g07-ips", insecure=True, expect_count=1)
        self.patch_config(api, {"metricsMaxIps": 1, "metricsStoreTopIps": 1})
        base = harness.quiesce(api, timeout=30.0, interval=0.15)
        r4 = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(r4, 200, "request from 127.0.0.1")
        r6 = self.proxy(inst, "GET", "/ok", timeout=5.0, host="::1", source_address=("::1", 0))
        self.assertStatus(r6, 200, "request from ::1")

        def ready(s):
            rows = s.get("ips", [])
            total = sum(int(r.get("requests", 0)) for r in rows)
            return total >= 2 and s["totals"]["http.requests"] - base["totals"]["http.requests"] >= 2

        snap = self.wait_snapshot(api, ready, instance_id=iid, timeout=12.0, what="maxIps=1 dual-stack snapshot")
        rows = snap["ips"]
        normal = [r for r in rows if r["ip"] != "__overflow__"]
        overflow = self.row_for(rows, "ip", "__overflow__")
        self.assertLessEqual(len(normal), 1, f"metricsMaxIps=1 allows at most one normal IP row: {rows!r}")
        self.assertIsNotNone(overflow, f"expected __overflow__ row for the second source IP: {rows!r}")
        self.assertEqual(rows[-1]["ip"], "__overflow__", f"__overflow__ must be last in ips[]: {rows!r}")
        self.assertGreaterEqual(overflow["requests"], 1)
        self.assertEqual(sum(int(r["requests"]) for r in rows), 2, "both source IP requests must be accounted in ips rows")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)


@runner.tag("metrics", "proxy", "p1")
class TestG08ErrorMetrics(MetricsCase):
    """TC-G08 (R-106): errors/errorsByCategory/target.failures; rejections do not count; sum consistency."""

    TC_ID = "TC-G08"
    REQUIREMENTS = ("R-106",)

    def _sum_categories(self, snap: dict) -> int:
        return sum(int(v) for v in (snap.get("errorsByCategory") or {}).values())

    def test_errors_only_for_faults_sum_matches_and_client_kill_counts_tunnel_or_target(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="g08-a", insecure=True, expect_count=1)
        base = harness.quiesce(api, timeout=30.0, interval=0.15)
        base_totals = dict(base["totals"])

        # Success does not add errors.
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        s1 = self.wait_totals(api, base_totals, {"http.requests": 1, "requests.completed": 1}, instance_id=iid,
                              timeout=12.0, what="success metrics")
        self.assertEqual(s1["totals"]["errors"] - base_totals["errors"], 0)
        self.assertEqual(self._sum_categories(s1) - self._sum_categories(base), 0)

        # Proxy-generated rejection (405) increments requests.failed/4xx but NOT errors/errorsByCategory.
        self.assert_proxy_error(self.proxy(inst, "TRACE", "/echo", timeout=5.0), 405, "METHOD_NOT_ALLOWED")
        s2 = self.wait_totals(api, base_totals, {"http.requests": 2, "requests.failed": 1}, instance_id=iid,
                              timeout=12.0, what="405 metrics")
        self.assertEqual(s2["totals"]["errors"] - base_totals["errors"], 0, "405 must not be counted in errors")
        self.assertEqual(self._sum_categories(s2) - self._sum_categories(base), 0)

        # Target unreachable -> errors +1, errorsByCategory[target] +1, target.failures +1, requests.failed +1.
        dead_port = self.ports.lease()
        inst_b = self.make_instance(api, target_port=dead_port, start=True)
        ib = inst_b["id"]
        client_b = self.connect_client(api, inst_b, client_id="g08-b", insecure=True, expect_count=1)
        base_b = self.snapshot(api, ib)
        r_bad = self.proxy(inst_b, "GET", "/x", timeout=8.0)
        self.assert_proxy_error(r_bad, 502, "BAD_GATEWAY")
        sb = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["errors"] - base_b["totals"]["errors"] >= 1
                       and s["totals"]["target.failures"] - base_b["totals"]["target.failures"] >= 1),
            instance_id=ib, timeout=12.0, what="unreachable target error metrics on instance B",
        )
        self.assertEqual(sb["totals"]["errors"] - base_b["totals"]["errors"], 1)
        self.assertEqual(self.group_delta(base_b, sb, "errorsByCategory", "target"), 1)
        self.assertEqual(sb["totals"]["target.failures"] - base_b["totals"]["target.failures"], 1)
        self.assertEqual(sb["totals"]["requests.failed"] - base_b["totals"]["requests.failed"], 1)
        self.assertEqual(sb["totals"]["errors"], self._sum_categories(sb),
                         "errors total must equal sum(errorsByCategory) (instance B)")
        allowed = {"target", "tunnel.client", "tunnel.receive", "tunnel.send", "tunnel.heartbeat",
                   "tunnel.connection", "handle.error", "dispatch", "server.fatal"}
        self.assertTrue(set(sb["errorsByCategory"]) <= allowed, f"unexpected error category: {sb['errorsByCategory']!r}")

        # Killing the client during an in-flight request: errors increases in target or tunnel.* category; no panic.
        hang_result: dict = {}

        def hang_call():
            try:
                hang_result["resp"] = self.proxy(inst, "GET", "/hang?gate=g08&maxWaitMs=15000", timeout=10.0)
            except Exception as exc:  # noqa: BLE001
                hang_result["error"] = exc

        worker = threading.Thread(target=hang_call, daemon=True)
        worker.start()
        try:
            self.wait_target_requests(target, "/hang", 1, timeout=5.0)
            client.kill()
            worker.join(timeout=8.0)
        finally:
            target.release("g08")
        self.assertFalse(worker.is_alive(), "hung request did not resolve after client kill")
        if hang_result.get("error") is None:
            self.assert_proxy_error(hang_result["resp"], 502, "BAD_GATEWAY")
        else:
            # A reset is not the contracted mapping, but any concrete error still counts the failure path.
            self.fail(f"expected 502 BAD_GATEWAY after client kill during /hang, got {hang_result['error']!r}")
        sa = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["errors"] - base_totals["errors"] >= 1
                       and s["totals"]["requests.failed"] - base_totals["requests.failed"] >= 2
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="errors after client kill mid-request",
        )
        kill_cat_delta = {k: self.group_delta(base, sa, "errorsByCategory", k)
                          for k in set(sa["errorsByCategory"]) | set(base["errorsByCategory"])}
        self.assertGreaterEqual(sum(v for k, v in kill_cat_delta.items() if k == "target" or k.startswith("tunnel.")), 1,
                                f"client kill must raise target or tunnel.* error category: {kill_cat_delta!r}")
        self.assertEqual(sa["totals"]["errors"], self._sum_categories(sa),
                         "errors total must equal sum(errorsByCategory) (instance A)")
        self.assertEqual(sa["totals"]["errors"] - base_totals["errors"],
                         self._sum_categories(sa) - self._sum_categories(base),
                         "global error count delta must equal category delta sum")
        glob = self.snapshot(api)
        self.assertEqual(glob["totals"]["errors"], self._sum_categories(glob),
                         "global errors must equal sum(errorsByCategory)")
        self.assertEqual(server.health(timeout=3.0).status, 200, "server must survive client kill mid-request")
        self.assertStatus(api.get("/api/instances"), 200)
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertTrue(client_b.is_running())


if __name__ == "__main__":
    unittest.main(verbosity=2)
