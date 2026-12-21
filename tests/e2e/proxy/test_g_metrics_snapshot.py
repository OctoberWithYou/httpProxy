"""TC-G01/G02: metrics snapshot structure, global vs per-instance dimensions and filtering.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-99, R-100
(docs/test-plan.md section 7.G and section 8.7).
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
import http_raw  # noqa: E402
import metrics_oracle  # noqa: E402
import runner  # noqa: E402

TOP_LEVEL_FIELDS = [
    "enabled", "ts", "role", "intervalSeconds", "uptimeSeconds", "totals", "deltas", "rates", "trends",
    "requestSeries", "sseSeries", "gauges", "gaugePeaks", "methods", "statusClasses", "errorsByCategory",
    "buckets", "tunnel", "ips", "ipsFromPreviousPeriod", "paths", "pathsFromPreviousPeriod", "instances",
    "process", "storage",
]
TOTAL_KEYS = {
    "http.requests", "http.blocked", "http.requestBytes", "http.responseBytes", "sse.events", "sse.bytes",
    "sse.streams.started", "sse.streams.completed", "sse.streams.aborted", "requests.completed", "requests.failed",
    "requests.durationMs", "tunnel.opens", "tunnel.closes", "tunnel.packetsOut", "tunnel.packetsIn",
    "tunnel.bytesOut", "tunnel.bytesIn", "tunnel.payloadOut", "tunnel.payloadIn", "tunnel.heartbeatsOut",
    "tunnel.heartbeatsIn", "target.requests", "target.requestBytes", "target.responseBytes", "target.sseEvents",
    "target.sseBytes", "target.failures", "errors", "latency.server.count", "latency.server.sumMs",
    "latency.target.count", "latency.target.sumMs", "duration.targetSse.count", "duration.targetSse.sumMs",
    "duration.sse.count", "duration.sse.sumMs",
}
DELTA_KEYS = {
    "http.requests", "http.blocked", "http.requestBytes", "http.responseBytes", "sse.events", "sse.bytes",
    "requests.completed", "requests.failed", "tunnel.packetsOut", "tunnel.packetsIn", "tunnel.bytesOut",
    "tunnel.bytesIn", "target.requests", "target.failures", "target.responseBytes", "errors",
}
RATE_SOURCES = ["http.requests", "http.requestBytes", "http.responseBytes", "sse.events", "sse.bytes",
                "tunnel.bytesOut", "tunnel.bytesIn", "target.requests", "errors"]
TREND_SOURCES = ["http.requests", "http.requestBytes", "http.responseBytes", "sse.events", "errors"]
METHOD_KEYS = {"GET", "POST", "PUT", "DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE", "CONNECT", "OTHER"}
STATUS_CLASS_KEYS = {"1xx", "2xx", "3xx", "4xx", "5xx", "target.1xx", "target.2xx", "target.3xx", "target.4xx", "target.5xx"}
LATENCY_TAGS = ["10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s", "total"]
SIZE_TAGS = ["1KB", "10KB", "100KB", "1MB", ">1MB", "total"]
BUCKET_PREFIXES = {
    "latency.server": LATENCY_TAGS, "latency.target": LATENCY_TAGS, "duration.targetSse": LATENCY_TAGS,
    "duration.sse": LATENCY_TAGS, "size.request": SIZE_TAGS, "size.response": SIZE_TAGS,
    "size.targetResponse": SIZE_TAGS,
}
TUNNEL_TYPES = {"REQUEST", "RESPONSE", "SSE_HEAD", "SSE_CHUNK", "SSE_END", "HEARTBEAT", "ABORT", "TARGET_RESULT", "WINDOW_UPDATE"}


def assert_full_snapshot(test: unittest.TestCase, snap: dict, *, zero_fresh: bool = False) -> None:
    for field in TOP_LEVEL_FIELDS:
        test.assertIn(field, snap, f"snapshot missing top-level field {field}")
    test.assertIs(snap["enabled"], True)
    test.assertEqual(snap["role"], "server")
    test.assertIsInstance(snap["ts"], int)
    test.assertIsInstance(snap["intervalSeconds"], int)
    test.assertIsInstance(snap["uptimeSeconds"], int)
    for field in ("totals", "deltas", "rates", "trends", "gauges", "gaugePeaks", "methods", "statusClasses",
                  "errorsByCategory", "buckets", "tunnel", "process", "storage"):
        test.assertIsInstance(snap[field], dict, f"{field} must be an object")
    for field in ("requestSeries", "sseSeries", "ips", "paths", "instances"):
        test.assertIsInstance(snap[field], list, f"{field} must be an array")
    test.assertIsInstance(snap["ipsFromPreviousPeriod"], bool)
    test.assertIsInstance(snap["pathsFromPreviousPeriod"], bool)
    test.assertTrue(TOTAL_KEYS <= set(snap["totals"]), f"totals missing keys: {sorted(TOTAL_KEYS - set(snap['totals']))!r}")
    for key, value in snap["totals"].items():
        test.assertIsInstance(value, int, f"totals[{key}] must be integer, got {type(value).__name__}")
    test.assertTrue(DELTA_KEYS <= set(snap["deltas"]), f"deltas missing keys: {sorted(DELTA_KEYS - set(snap['deltas']))!r}")
    expected_rates = {f"{src}@{win}" for src in RATE_SOURCES for win in ("1s", "10s", "1m")}
    test.assertEqual(set(snap["rates"]), expected_rates, "rates must contain exactly the 27 source/window keys")
    for key, value in snap["rates"].items():
        test.assertIsInstance(value, (int, float), f"rates[{key}] must be numeric")
    expected_trends = {f"{src}@{win}" for src in TREND_SOURCES for win in ("1m", "10m", "1h", "24h")}
    test.assertEqual(set(snap["trends"]), expected_trends, "trends must contain exactly the 20 source/window keys")
    for key, value in snap["trends"].items():
        test.assertIsInstance(value, int, f"trends[{key}] must be integer")
    test.assertLessEqual(len(snap["requestSeries"]), 60)
    test.assertLessEqual(len(snap["sseSeries"]), 60)
    for seq in (snap["requestSeries"], snap["sseSeries"]):
        for value in seq:
            test.assertIsInstance(value, int, f"series values must be integers: {seq!r}")
    for key in ("requests.inFlight", "target.inFlight", "tunnel.active", "connectedClients",
                "latency.server.maxMs", "latency.target.maxMs", "duration.targetSse.maxMs", "duration.sse.maxMs"):
        test.assertIn(key, snap["gauges"], f"gauges missing {key}")
        test.assertIsInstance(snap["gauges"][key], int, f"gauges[{key}] must be integer")
    for key in ("requests.inFlight", "target.inFlight"):
        test.assertIn(key, snap["gaugePeaks"])
        test.assertIsInstance(snap["gaugePeaks"][key], int)
    test.assertEqual(set(snap["methods"]), METHOD_KEYS, f"methods keys mismatch: {sorted(snap['methods'])!r}")
    for key, value in snap["methods"].items():
        test.assertIsInstance(value, int, f"methods[{key}] must be integer")
    test.assertEqual(set(snap["statusClasses"]), STATUS_CLASS_KEYS,
                     f"statusClasses keys mismatch: {sorted(snap['statusClasses'])!r}")
    for key, value in snap["statusClasses"].items():
        test.assertIsInstance(value, int, f"statusClasses[{key}] must be integer")
    for key, value in snap["errorsByCategory"].items():
        test.assertIsInstance(value, int, f"errorsByCategory[{key}] must be integer")
    allowed_errors = {"target", "tunnel.client", "tunnel.receive", "tunnel.send", "tunnel.heartbeat",
                      "tunnel.connection", "handle.error", "dispatch", "server.fatal"}
    test.assertTrue(set(snap["errorsByCategory"]) <= allowed_errors,
                    f"errorsByCategory contains unknown category outside the fixed fault set: {sorted(snap['errorsByCategory'])!r}")
    for prefix, tags in BUCKET_PREFIXES.items():
        for tag in tags:
            key = f"{prefix}.{tag}"
            test.assertIn(key, snap["buckets"], f"buckets missing {key}")
            test.assertIsInstance(snap["buckets"][key], int, f"buckets[{key}] must be integer")
    tunnel = snap["tunnel"]
    for key in ("packetsOutByType", "packetsInByType"):
        test.assertIsInstance(tunnel.get(key), dict)
        test.assertTrue(TUNNEL_TYPES <= set(tunnel[key]), f"tunnel.{key} missing types: {sorted(TUNNEL_TYPES - set(tunnel[key]))!r}")
        for tname, value in tunnel[key].items():
            test.assertIsInstance(value, int, f"tunnel.{key}[{tname}] must be integer")
    test.assertIsInstance(tunnel.get("compressionLevel"), int)
    test.assertIsInstance(tunnel.get("window"), str)
    for row in snap["ips"]:
        for key in ("ip", "requests", "blocked", "requestBytes", "responseBytes", "errors", "inFlight"):
            test.assertIn(key, row, f"ips row missing {key}: {row!r}")
    for row in snap["paths"]:
        for key in ("path", "requests", "requestBytes", "responseBytes", "errors"):
            test.assertIn(key, row, f"paths row missing {key}: {row!r}")
    process = snap["process"]
    for key in ("uptimeSeconds", "cpuPercent", "rssBytes", "threads"):
        test.assertIn(key, process, f"process missing {key}")
    test.assertGreater(process["rssBytes"], 0)
    test.assertGreaterEqual(process["threads"], 1)
    test.assertGreaterEqual(process["cpuPercent"], 0)
    storage = snap["storage"]
    for key in ("queueSize", "written", "dropped", "lastWriteMs", "writeFailures", "dbPath"):
        test.assertIn(key, storage, f"storage missing {key}")
    test.assertIsInstance(storage["dbPath"], str)
    if zero_fresh:
        for key, value in snap["totals"].items():
            test.assertEqual(value, 0, f"fresh snapshot totals[{key}] should be zero, got {value}")
        for key, value in snap["methods"].items():
            test.assertEqual(value, 0, f"fresh snapshot methods[{key}] should be zero")
        for key, value in snap["statusClasses"].items():
            test.assertEqual(value, 0, f"fresh snapshot statusClasses[{key}] should be zero")
        for key, value in snap["buckets"].items():
            test.assertEqual(value, 0, f"fresh snapshot buckets[{key}] should be zero")
        test.assertEqual(snap["requestSeries"], [])
        test.assertEqual(snap["sseSeries"], [])
        test.assertEqual(snap["ips"], [])
        test.assertEqual(snap["paths"], [])


@runner.tag("metrics", "proxy", "p0")
class TestG01MetricsDimensions(S.ProxyCase):
    """TC-G01 (R-99): global vs per-instance dimensions over two instances producing different traffic."""

    TC_ID = "TC-G01"
    REQUIREMENTS = ("R-99",)

    def test_two_instances_global_is_sum_and_instance_filter_only_counts_that_instance(self):
        target_a = self.start_target(name="metrics-a")
        target_b = self.start_target(name="metrics-b")
        server = self.start_server()
        api = self.new_api(server)
        inst_a = self.make_instance(api, target_a, start=True)
        inst_b = self.make_instance(api, target_b, start=True)
        ia, ib = inst_a["id"], inst_b["id"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst_a, client_id="g01-a", insecure=True, expect_count=1)
        self.connect_client(api, inst_b, client_id="g01-b", insecure=True, expect_count=1)
        base_global = harness.quiesce(api, timeout=25.0, interval=0.2)
        base_a = self.snapshot(api, ia)
        base_b = self.snapshot(api, ib)
        base_totals = dict(base_global["totals"])

        # A: GET /a (100-byte body).  B: POST /b (50-byte request, 20-byte response).
        ra = self.proxy(inst_a, "GET", "/a", timeout=6.0)
        self.assertStatus(ra, 200)
        self.assertEqual(len(ra.body), 100)
        rb = self.proxy(inst_b, "POST", "/b", body=S.rand_bytes(50, 9), timeout=6.0)
        self.assertStatus(rb, 200)
        self.assertEqual(len(rb.body), 20)

        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["http.requests"] - base_totals["http.requests"] >= 2
                       and s["totals"]["requests.completed"] - base_totals["requests.completed"] >= 2
                       and len(s.get("instances", [])) >= 2
                       and all(i.get("state") == "running" for i in s.get("instances", []))),
            timeout=15.0, what="global metrics after traffic on A and B",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 2)
        self.assertEqual(delta.get("requests.completed"), 2)
        self.assertEqual(delta.get("http.requestBytes"), 50)
        self.assertEqual(delta.get("http.responseBytes"), 120)
        self.assertEqual(delta.get("target.requests"), 2)
        self.assertEqual(delta.get("target.requestBytes"), 50)
        self.assertEqual(delta.get("target.responseBytes"), 120)
        self.assertEqual(delta.get("http.blocked", 0), 0)
        self.assertEqual(delta.get("requests.failed", 0), 0)
        # Global totals equal the sum of the instance snapshots (totals are per-instance sums).
        sum_http = (self.snapshot(api, ia)["totals"]["http.requests"] + self.snapshot(api, ib)["totals"]["http.requests"])
        self.assertEqual(snap["totals"]["http.requests"], sum_http,
                         "global http.requests must equal sum of per-instance totals")

        by_id = {i["id"]: i for i in snap["instances"]}
        self.assertEqual(set(by_id), {ia, ib}, f"snapshot.instances should list both running instances: {snap['instances']!r}")
        for iid in (ia, ib):
            row = by_id[iid]
            for key in ("id", "name", "state", "connectedClients", "totals"):
                self.assertIn(key, row, f"instances[] entry missing {key}: {row!r}")
            self.assertEqual(row["state"], "running")
            self.assertEqual(row["connectedClients"], 1)
            self.assertEqual(row["name"], inst_a["name"] if iid == ia else inst_b["name"])
            for key in ("http.requests", "requests.completed", "requests.failed", "http.responseBytes",
                        "target.requests", "tunnel.active", "errors"):
                self.assertIn(key, row["totals"], f"instances[].totals missing {key}: {row['totals']!r}")
        self.assertEqual(by_id[ia]["totals"]["http.requests"] - base_a["totals"]["http.requests"], 1)
        self.assertEqual(by_id[ib]["totals"]["http.requests"] - base_b["totals"]["http.requests"], 1)

        # Per-instance filter for A excludes B's traffic completely.
        snap_a = self.snapshot(api, ia)
        da = metrics_oracle.numeric_delta(base_a["totals"], snap_a["totals"])
        self.assertEqual(da.get("http.requests"), 1, f"instance A snapshot included foreign traffic: {da!r}")
        self.assertEqual(da.get("requests.completed"), 1)
        self.assertEqual(da.get("http.requestBytes", 0), 0, "B's POST body must not be counted for A")
        self.assertEqual(da.get("http.responseBytes"), 100, "only A's /a 100-byte response counts for A")
        self.assertEqual(da.get("target.requests"), 1)
        self.assertEqual(da.get("target.responseBytes"), 100)
        methods_a = {k: self.group_delta(base_a, snap_a, "methods", k) for k in ("GET", "POST")}
        self.assertEqual(methods_a, {"GET": 1, "POST": 0}, f"A methods included B's POST: {methods_a!r}")
        self.assertEqual([i["id"] for i in snap_a["instances"]], [ia], "filtered snapshot instances[] must only contain A")
        for key in ("process", "storage"):
            self.assertIn(key, snap_a)
            self.assertEqual(set(snap_a[key]), set(base_global[key]), f"{key} must remain the same process-level shape")

        # Per-instance filter for B excludes A's traffic.
        snap_b = self.snapshot(api, ib)
        db = metrics_oracle.numeric_delta(base_b["totals"], snap_b["totals"])
        self.assertEqual(db.get("http.requests"), 1)
        self.assertEqual(db.get("http.requestBytes"), 50)
        self.assertEqual(db.get("http.responseBytes"), 20)
        self.assertEqual(db.get("target.requestBytes"), 50)
        self.assertEqual(db.get("target.responseBytes"), 20)
        self.assertEqual(self.group_delta(base_b, snap_b, "methods", "POST"), 1)
        self.assertEqual(self.group_delta(base_b, snap_b, "methods", "GET"), 0)
        self.assertEqual([i["id"] for i in snap_b["instances"]], [ib])
        self.assertEqual(snap_a["tunnel"]["compressionLevel"], inst_a["compressionLevel"])
        self.assertEqual(snap_b["tunnel"]["compressionLevel"], inst_b["compressionLevel"])
        self.assertEqual(snap["tunnel"]["compressionLevel"], inst_b["compressionLevel"],
                         "global tunnel.compressionLevel uses the latest-created instance's current config")


@runner.tag("metrics", "p0")
class TestG02SnapshotApi(S.ProxyCase):
    """TC-G02 (R-100): fresh snapshot shape/zero values, instanceId validation/auth, disabled/restored states."""

    TC_ID = "TC-G02"
    REQUIREMENTS = ("R-100",)

    def test_fresh_snapshot_has_all_fields_types_and_zero_defaults(self):
        server = self.start_server()
        api = self.new_api(server)
        snap = api.snapshot()
        self.assertIn("enabled", snap)
        self.assertIs(snap.get("enabled"), True, f"fresh snapshot must be enabled: {snap!r}")
        assert_full_snapshot(self, snap, zero_fresh=True)
        self.assertEqual(snap["intervalSeconds"], 10, "default metricsIntervalSeconds is 10")
        self.assertEqual(snap["role"], "server")
        self.assertEqual(snap["instances"], [], "no instances yet -> empty instances[]")
        self.assertEqual(snap["tunnel"]["compressionLevel"], 12, "global level defaults to 12 with no instances")
        self.assertEqual(snap["tunnel"]["window"], "512KB")
        self.assertGreaterEqual(snap["process"]["uptimeSeconds"], 0)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.assertEqual(snap["gauges"]["connectedClients"], 0)
        self.assertEqual(snap["gauges"]["tunnel.active"], 0)
        self.assertFalse(snap["ipsFromPreviousPeriod"])
        self.assertFalse(snap["pathsFromPreviousPeriod"])
        # Response is JSON with the exact content type.
        resp = api.get("/api/metrics/snapshot")
        self.assertStatus(resp, 200)
        self.assertEqual((resp.header("content-type") or "").lower(), "application/json; charset=utf-8")

    def test_instance_filter_validation_auth_disabled_and_restore(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)  # 1s aggregation so re-enable/next-request counting converges quickly
        client = self.connect_client(api, inst, client_id="g02", insecure=True, expect_count=1)

        # Authentication required.
        anon = S.AdminApi(server.admin_port)
        r_anon = anon.get("/api/metrics/snapshot")
        self.assertStatus(r_anon, 401, "unauthenticated snapshot")
        self.assertEqual(r_anon.json()["error"]["code"], "UNAUTHENTICATED")

        # Invalid UUID -> 422 VALIDATION_FAILED(field=instanceId).
        r_bad = api.get("/api/metrics/snapshot?instanceId=not-a-uuid")
        self.assertStatus(r_bad, 422, "invalid instanceId UUID")
        self.assertEqual(r_bad.json()["error"]["code"], "VALIDATION_FAILED")
        fields = {d.get("field") for d in r_bad.json()["error"].get("details", []) if isinstance(d, dict)}
        self.assertIn("instanceId", fields, f"details should point at instanceId: {r_bad.json()!r}")

        # Valid UUID that does not exist -> 404 NOT_FOUND.
        missing = "00000000-0000-4000-8000-000000000000"
        r_missing = api.get(f"/api/metrics/snapshot?instanceId={missing}")
        self.assertStatus(r_missing, 404, "unknown instanceId")
        self.assertEqual(r_missing.json()["error"]["code"], "NOT_FOUND")

        # Disabled state: 200 with {"enabled":false,"ts":<now>} (other fields may be omitted).
        self.patch_config(api, {"metricsEnabled": False})
        t0 = time.monotonic()
        disabled = self.wait_snapshot(api, lambda s: s.get("enabled") is False, timeout=3.0,
                                      what="metricsEnabled=false reflected in snapshot")
        self.assertLessEqual(time.monotonic() - t0, 2.5, "metricsEnabled=false must apply within ~2s")
        self.assertIs(disabled["enabled"], False)
        self.assertIsInstance(disabled["ts"], int)
        self.assertNotIn("totals", disabled, "disabled snapshot should be the minimal enabled/ts shape")

        # During disable proxy traffic and management APIs still work.
        r_ok = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(r_ok, 200, "proxy request while metrics are disabled")
        self.assertEqual(r_ok.body, b"0123456789")
        self.assertStatus(api.get("/api/instances"), 200)
        self.assertStatus(api.get("/api/config"), 200)
        self.assertStatus(server.health(timeout=3.0), 200)
        self.assertTrue(client.is_running())

        # Re-enable: <=2s full snapshot returns; the disabled-period request was not collected (no backfill).
        self.patch_config(api, {"metricsEnabled": True})
        t0 = time.monotonic()
        restored = self.wait_snapshot(api, lambda s: s.get("enabled") is True and "totals" in s, timeout=4.0,
                                      what="metricsEnabled=true restores full snapshot")
        self.assertLessEqual(time.monotonic() - t0, 3.0)
        assert_full_snapshot(self, restored)
        self.assertEqual(restored["totals"]["http.requests"], 0,
                         "request during metricsEnabled=false must not be backfilled into http.requests")
        # A new request after re-enable is counted.
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=6.0), 200)
        snap = self.wait_snapshot(
            api,
            lambda s: s.get("enabled") is True and (s.get("totals") or {}).get("http.requests", 0) >= 1,
            timeout=8.0, what="post-enable request counted",
        )
        self.assertEqual(snap["totals"]["http.requests"], 1)
        self.assertEqual(snap["totals"]["requests.completed"], 1)
        self.assertEqual(snap["totals"]["http.responseBytes"], 10)
        self.assertEqual([i["id"] for i in snap["instances"]], [iid])
        self.assertEqual(snap["instances"][0]["connectedClients"], 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)
