"""TC-G09/G10: end-to-end AC-111 ledger reconciliation (snapshot + SQLite) and
rate/series/restart-reset semantics.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-111, R-112
(docs/test-plan.md section 7.G and section 8.7).
"""
from __future__ import annotations

import json
import secrets
import sqlite3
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


def sse_bytes(events: int) -> bytes:
    return b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(events))


@runner.tag("metrics", "p0")
class TestG09Ac111Ledger(S.ProxyCase):
    """TC-G09 (R-111): AC-111.1 snapshot ledger and AC-111.2 SQLite SUM reconciliation in one aggregation period."""

    TC_ID = "TC-G09"
    REQUIREMENTS = ("R-111",)

    def test_ac111_ledger_snapshot_and_sqlite_sum(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        interval = 10
        patched = self.patch_config(api, {"metricsIntervalSeconds": interval})
        self.assertEqual(patched["values"]["metricsIntervalSeconds"], interval)
        # The whitelist allows 127.0.0.1 for rows 1-3/5; row 4 flips it to block 127.0.0.1 (hot PATCH).
        inst = self.make_instance(api, target, start=True, ipWhitelist=[])
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="g09-ledger", insecure=True, expect_count=1)

        # Baseline: fresh dataDir, no proxy traffic yet; wait for two stable aggregation periods.
        baseline = harness.quiesce(api, timeout=70.0, interval=0.2)
        base_totals = dict(baseline["totals"])
        self.assertEqual(base_totals["http.requests"], 0, "fresh dataDir must start with zero http.requests")
        self.assertEqual(base_totals["http.blocked"], 0)
        self.assertEqual(baseline["intervalSeconds"], interval)

        # Align to the beginning of a brand-new aggregation period before producing the ledger traffic.
        align_started = time.monotonic()
        fresh = self.wait_snapshot(api, lambda s: s.get("ts", 0) > baseline["ts"], timeout=15.0,
                                   what="start of a new 10s aggregation period")
        period_ts = int(fresh["ts"])
        t_observed = time.monotonic()
        before = fresh
        before_totals = dict(before["totals"])
        # Tunnel-level counters (heartbeats / tunnel wire bytes) may legitimately advance between the
        # baseline quiesce and the aligned period; the AC-111 ledger baseline is this aligned snapshot's
        # HTTP/target accounting, which must still be zero before any proxy traffic.
        for key in ("http.requests", "http.blocked", "http.requestBytes", "http.responseBytes",
                    "requests.completed", "requests.failed", "target.requests", "errors"):
            self.assertEqual(before_totals[key], 0, f"aligned ledger baseline {key} must be zero, got {before_totals[key]}")

        # ---- AC-111.1 ledger rows 1-5, all inside the same aggregation period -------------------------
        # 1) GET /a: 200, 100-byte body.
        r1 = self.proxy(inst, "GET", "/a", timeout=5.0)
        self.assertStatus(r1, 200, "ledger row1 GET /a")
        self.assertEqual(len(r1.body), 100)
        # 2) POST /b: 50-byte request, 20-byte response.
        r2 = self.proxy(inst, "POST", "/b", body=S.rand_bytes(50, 111), timeout=5.0)
        self.assertStatus(r2, 200, "ledger row2 POST /b")
        self.assertEqual(len(r2.body), 20)
        # 3) GET /sse: 3 events x 10 bytes, 60ms gap, normal end.
        r3 = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=g09-sse", timeout=8.0)
        self.assertStatus(r3, 200, "ledger row3 GET /sse")
        self.assertEqual(r3.body, sse_bytes(3))
        # 4) Blocked GET /blocked: PATCH whitelist to 10/8, allow hot-apply window, one blocked request,
        #    then restore [] and allow hot-apply window before row 5.
        self.patch_instance(api, iid, {"ipWhitelist": ["10.0.0.0/8"]})
        time.sleep(1.6)  # contract allows <=2s for hot whitelist propagation; still well inside the 10s period
        r4 = self.proxy(inst, "GET", "/blocked", timeout=5.0)
        self.assert_forbidden_403(r4)
        self.patch_instance(api, iid, {"ipWhitelist": []})
        time.sleep(1.6)
        # 5) No-client request: stop the client, GET /ok -> 503, restore a client.
        # Graceful stop (Ctrl+Break) so an abrupt reset does not add a tunnel.client error outside the ledger.
        stop_rc = client.proc.stop_graceful(timeout=3.0, event="break")
        self.assertEqual(stop_rc, 0, f"ledger client graceful stop exit code {stop_rc}")
        self.wait_connected(api, iid, 0, timeout=2.0)
        r5 = self.proxy(inst, "GET", "/ok", timeout=4.0)
        self.assert_proxy_error(r5, 503, "NO_CLIENT_CONNECTED")
        fresh_client = self.connect_client(api, inst, client_id="g09-ledger-restored", insecure=True, expect_count=1)
        op_elapsed = time.monotonic() - t_observed
        self.assertLess(op_elapsed, 9.0,
                        f"ledger operations took {op_elapsed:.2f}s and crossed the 10s aggregation boundary; "
                        "cannot attribute increments to a single period")
        self.dump("g09-timing.json", {"periodTs": period_ts, "operationsSeconds": round(op_elapsed, 3),
                                      "alignWaitSeconds": round(t_observed - align_started, 3)})

        # Wait >=2 full aggregation periods after the ledger period, then read snapshot.
        min_ts = period_ts + 2 * interval
        snap = self.wait_snapshot(
            api,
            lambda s: s.get("ts", 0) >= min_ts and (s.get("totals") or {}).get("http.requests", 0) - before_totals["http.requests"] >= 4,
            timeout=40.0, what="snapshot after >=2 aggregation periods",
        )
        self.assertGreaterEqual(snap["ts"], min_ts)
        delta = metrics_oracle.numeric_delta(before_totals, snap["totals"])
        expected_totals = {
            "http.requests": 4, "http.blocked": 1, "http.requestBytes": 50, "http.responseBytes": 150,
            "sse.events": 3, "sse.bytes": 30, "sse.streams.started": 1, "sse.streams.completed": 1,
            "sse.streams.aborted": 0, "requests.completed": 3, "requests.failed": 1,
            "target.requests": 3, "target.requestBytes": 50, "target.sseEvents": 3, "target.sseBytes": 30,
            "target.failures": 0,
        }
        self.assert_totals_delta(before_totals, snap, expected_totals)
        # AC-111.1 does not list an errors column for the ledger; the final RC attributes the row-5 client
        # disconnect to tunnel.connection (1).  Any value must still be reconciled 1:1 with SQLite below.
        errors_delta = int(delta.get("errors", 0))
        self.assertIn(errors_delta, (0, 1), f"ledger errors delta outside client-disconnect attribution: {delta!r}")
        # target.responseBytes: rows 1-2 are explicit (100+20); whether SSE target bytes are also included
        # in target.responseBytes is not listed in AC-111.1 row 3 -> allow both 120 and 150 but require consistency.
        target_resp_delta = delta.get("target.responseBytes", 0)
        self.assertIn(target_resp_delta, (120, 150),
                      f"target.responseBytes unexpected delta {target_resp_delta}: {delta!r}")

        # methods / statusClasses / errorsByCategory.
        for method, want in (("GET", 3), ("POST", 1), ("PUT", 0), ("DELETE", 0), ("PATCH", 0), ("HEAD", 0),
                             ("OPTIONS", 0), ("TRACE", 0), ("CONNECT", 0), ("OTHER", 0)):
            self.assertEqual(self.group_delta(before, snap, "methods", method), want,
                             f"methods[{method}] delta mismatch; methods delta map={snap['methods']!r}")
        self.assertEqual(self.group_delta(before, snap, "statusClasses", "2xx"), 3,
                         "rows 1,2,3 count 2xx (SSE_HEAD counts via sse_started)")
        self.assertEqual(self.group_delta(before, snap, "statusClasses", "5xx"), 1, "row 5 no-client 503 counts 5xx")
        self.assertEqual(self.group_delta(before, snap, "statusClasses", "4xx"), 0, "blocked 403 does not enter statusClasses")
        self.assertEqual(self.group_delta(before, snap, "statusClasses", "3xx"), 0)
        self.assertEqual(self.group_delta(before, snap, "statusClasses", "target.2xx"), 3)
        self.assertEqual(self.group_delta(before, snap, "statusClasses", "target.5xx"), 0)
        for cat, value in (snap.get("errorsByCategory") or {}).items():
            if cat == "tunnel.connection":
                # Only the row-5 graceful client disconnect may be attributed here (same value as errors delta).
                self.assertEqual(self.group_delta(before, snap, "errorsByCategory", cat), errors_delta,
                                 f"errorsByCategory[{cat}] should match the client-disconnect errors delta")
            else:
                self.assertEqual(self.group_delta(before, snap, "errorsByCategory", cat), 0,
                                 f"errorsByCategory[{cat}] must not change for the ledger (no fault injection)")

        # ips rows: 127.0.0.1 requests=4 (rows 1,2,3,5), blocked=1 (row4), requestBytes=50, responseBytes=150.
        ip_row = self.row_for(snap["ips"], "ip", "127.0.0.1")
        self.assertIsNotNone(ip_row, f"missing 127.0.0.1 ips row: {snap['ips']!r}")
        self.assertEqual(ip_row.get("requests"), 4, f"ips.127.0.0.1.requests: {ip_row!r}")
        self.assertEqual(ip_row.get("blocked"), 1, f"ips.127.0.0.1.blocked: {ip_row!r}")
        self.assertEqual(ip_row.get("requestBytes"), 50, f"ips.127.0.0.1.requestBytes: {ip_row!r}")
        self.assertEqual(ip_row.get("responseBytes"), 150, f"ips.127.0.0.1.responseBytes: {ip_row!r}")
        self.assertEqual(ip_row.get("errors", 0), 0)
        # paths rows: /a 1/0B/100B, /b 1/50B/20B, /sse 1/0/30B, /ok 1/0/0; /blocked must be absent.
        rows = {r["path"]: r for r in snap["paths"]}
        self.assertIsNone(self.row_for(snap["paths"], "path", "/blocked"), f"blocked path must not be recorded: {rows!r}")
        for path, want in {
            "/a": {"requests": 1, "requestBytes": 0, "responseBytes": 100},
            "/b": {"requests": 1, "requestBytes": 50, "responseBytes": 20},
            "/sse": {"requests": 1, "responseBytes": 30},
            "/ok": {"requests": 1, "responseBytes": 0},
        }.items():
            row = rows.get(path)
            self.assertIsNotNone(row, f"missing paths row {path}: {list(rows)!r}")
            for key, value in want.items():
                self.assertEqual(row.get(key), value, f"paths[{path}].{key}: {row!r}")
        self.assertEqual(sorted(rows), sorted(set(rows)), "duplicate paths rows")

        # Tunnel frame counters grow with every tunnel-dispatched request (rows 1,2,3; row5 has no client).
        self.assertEqual(self._tunnel_field_delta(before, snap, "packetsOutByType", "REQUEST"), 3,
                         "one REQUEST frame for each of rows 1,2,3; row 5 (no client) must not dispatch")
        self.assertGreaterEqual(self._tunnel_field_delta(before, snap, "packetsInByType", "RESPONSE"), 2)
        self.assertEqual(self._tunnel_field_delta(before, snap, "packetsInByType", "SSE_HEAD"), 1)
        self.assertEqual(self._tunnel_field_delta(before, snap, "packetsInByType", "SSE_CHUNK"), 3)
        self.assertEqual(self._tunnel_field_delta(before, snap, "packetsInByType", "SSE_END"), 1)
        self.assertGreaterEqual(self._tunnel_field_delta(before, snap, "packetsInByType", "TARGET_RESULT"), 3)
        self.assertGreaterEqual(self._tunnel_field_delta(before, snap, "packetsOutByType", "WINDOW_UPDATE"), 2)
        for key in ("tunnel.bytesOut", "tunnel.bytesIn", "tunnel.payloadOut", "tunnel.payloadIn"):
            self.assertGreater(delta.get(key, 0), 0, f"{key} should grow with tunnel traffic: {delta!r}")

        # ---- AC-111.2 SQLite SUM(value) (kind='delta') matches snapshot increments ---------------------
        db_path = server.path("metrics", "metrics.db")
        self.assertTrue(db_path.exists(), f"SQLite metrics DB missing at {db_path}")
        db_expected = {
            "http.requests": 4, "http.blocked": 1, "http.requestBytes": 50, "http.responseBytes": 150,
            "sse.events": 3, "sse.bytes": 30, "requests.completed": 3, "requests.failed": 1,
            "target.requests": 3,
        }
        db = self._wait_sqlite_delta(db_path, db_expected, errors_delta, timeout=15.0)
        self.assertEqual(db.get("http.requests"), 4)
        self.assertEqual(db.get("http.blocked"), 1)
        self.assertEqual(db.get("http.requestBytes"), 50)
        self.assertEqual(db.get("http.responseBytes"), 150)
        self.assertEqual(db.get("sse.events"), 3)
        self.assertEqual(db.get("sse.bytes"), 30)
        self.assertEqual(db.get("requests.completed"), 3)
        self.assertEqual(db.get("requests.failed"), 1)
        self.assertEqual(db.get("target.requests"), 3)
        self.assertEqual(int(db.get("errors", 0)), errors_delta,
                         "SQLite delta errors sum must equal the snapshot errors delta")
        self.assertIn(int(db.get("target.responseBytes", 0)), (120, 150),
                      f"SQLite target.responseBytes sum inconsistent with snapshot: {db!r}")
        hygiene = metrics_oracle.sqlite_audit(db_path)
        self.assertEqual(hygiene.get("forbidden_total_rows"), 0, f"kind='total' rows forbidden: {hygiene!r}")
        self.assertEqual(hygiene.get("zero_value_rows"), 0, f"zero-value samples must be skipped: {hygiene!r}")
        self.assertIn("metric_samples", hygiene.get("tables", {}))

        self.dump("g09-ledger.json", {
            "periodTs": period_ts, "snapshotTs": snap["ts"], "operationsSeconds": round(op_elapsed, 3),
            "totalsDelta": delta, "sqliteDelta": db, "ipRow": ip_row, "paths": rows,
            "targetResponseBytesAllowed": [120, 150],
        })
        self.assertTrue(fresh_client.is_running())

    @staticmethod
    def _tunnel_field_delta(before: dict, after: dict, direction: str, frame_type: str) -> int:
        return (int(((after.get("tunnel") or {}).get(direction) or {}).get(frame_type, 0))
                - int(((before.get("tunnel") or {}).get(direction) or {}).get(frame_type, 0)))

    def _wait_sqlite_delta(self, db_path: Path, expected: dict, errors_delta: int, timeout: float = 15.0) -> dict:
        names = ["http.requests", "http.blocked", "http.requestBytes", "http.responseBytes", "sse.events",
                 "sse.bytes", "requests.completed", "requests.failed", "target.requests", "target.responseBytes", "errors"]
        last: dict = {}
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            try:
                last = {name: metrics_oracle.sqlite_sum_delta(db_path, name) for name in names}
            except sqlite3.Error as exc:
                last = {"error": str(exc)}
            ok = True
            for name, want in expected.items():
                got = int(last.get(name, -1))
                if name == "target.responseBytes":
                    if got not in (120, 150) and want == 0:
                        continue
                if name == "errors" and got == errors_delta:
                    continue
                if name not in ("target.responseBytes", "errors") and got != want:
                    ok = False
                    break
            if (ok and int(last.get("http.requests", 0)) == 4
                    and int(last.get("target.responseBytes", 0)) in (120, 150)
                    and int(last.get("errors", -1)) == errors_delta):
                return last
            time.sleep(0.2)
        self.fail(f"SQLite metric_samples deltas did not converge within {timeout}s: {last!r} expected={expected!r}")


@runner.tag("metrics", "p2")
class TestG10RatesSeriesRestart(S.ProxyCase):
    """TC-G10 (R-112, P2): rates around 5 req/s, bounded series, decay after quiet, restart resets totals but keeps trends."""

    TC_ID = "TC-G10"
    REQUIREMENTS = ("R-112",)

    def test_rates_track_five_per_second_and_decay_after_quiet_with_bounded_series(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="g10-rate", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=30.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        self.assertEqual(baseline["rates"].get("http.requests@10s", 0.0), 0.0)

        # ~5 requests/second for 5 seconds (25 requests, 0.2s spacing).
        sent = 0
        for i in range(25):
            reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
            self.assertStatus(reply, 200, f"rate probe request {i}")
            sent += 1
            time.sleep(0.2)
        elapsed = 5.0
        self.assertEqual(sent, 25)

        def rate_ready(s):
            r = float(s["rates"].get("http.requests@10s", 0.0))
            return (s["totals"]["http.requests"] - base_totals["http.requests"] >= 25 and 2.0 <= r <= 8.0)

        snap = self.wait_snapshot(api, rate_ready, timeout=8.0, what="rates['http.requests@10s'] between 2 and 8")
        rate_10s_busy = float(snap["rates"]["http.requests@10s"])
        self.assertGreaterEqual(rate_10s_busy, 2.0)
        self.assertLessEqual(rate_10s_busy, 8.0)
        self.assertLessEqual(len(snap["requestSeries"]), 60, "requestSeries must be bounded to <=60 entries")
        self.assertLessEqual(len(snap["sseSeries"]), 60, "sseSeries must be bounded to <=60 entries")
        self.assertTrue(any(v > 0 for v in snap["requestSeries"][-3:]),
                        f"requestSeries tail should contain nonzero counts: {snap['requestSeries']!r}")
        self.dump("g10-rates.json", {"busyRate10s": rate_10s_busy, "sentRequests": sent,
                                      "requestSeries": snap["requestSeries"]})

        # Quiet for >=3 aggregation periods: rates decay, @1s falls to zero, deltas approach zero.
        quiet_started = time.monotonic()
        while time.monotonic() - quiet_started < 3.4:
            time.sleep(0.2)
        quiet = self.wait_snapshot(
            api,
            lambda s: (float(s["rates"].get("http.requests@1s", 0.0)) == 0.0
                       and float(s["rates"].get("http.requests@10s", 1.0)) < rate_10s_busy
                       and s["totals"]["http.requests"] - base_totals["http.requests"] == 25),
            timeout=8.0, what="rates decayed after 3 quiet periods",
        )
        self.assertEqual(float(quiet["rates"]["http.requests@1s"]), 0.0)
        self.assertLess(float(quiet["rates"]["http.requests@10s"]), rate_10s_busy,
                        f"rate @10s did not decay: busy={rate_10s_busy}, quiet={quiet['rates']['http.requests@10s']}")
        self.assertLessEqual(len(quiet["requestSeries"]), 60)
        self.assertLessEqual(len(quiet["sseSeries"]), 60)
        # deltas are increments relative to the previous aggregation period; after quiet periods this is zero.
        self.assertEqual(quiet["deltas"].get("http.requests", 0), 0,
                         f"quiet-period deltas.http.requests should be 0: {quiet['deltas']!r}")
        self.assertEqual(quiet["totals"]["http.requests"] - base_totals["http.requests"], 25,
                         "totals keep cumulative lifetime counts")
        self.assertTrue(client.is_running())

    def test_restart_resets_totals_rates_and_buckets_but_keeps_trends_and_history(self):
        target = self.start_target()
        server = self.start_server(label="server-g10-first")
        api = self.new_api(server)
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="g10-restart", insecure=True, expect_count=1)
        pre_requests = 12
        for i in range(pre_requests):
            self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200, f"pre-restart request {i}")
        pre = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["http.requests"] >= pre_requests
                       and s["totals"]["latency.server.count"] >= pre_requests),
            instance_id=iid, timeout=10.0, what="pre-restart totals",
        )
        # Wait for a rollover so the delta rows are persisted, then wait for SQLite to contain them.
        pre_ts = pre["ts"]
        self.wait_snapshot(api, lambda s: s["ts"] > pre_ts, timeout=5.0, what="pre-restart rollover")
        db_path = server.path("metrics", "metrics.db")
        deadline = time.monotonic() + 8.0
        while time.monotonic() < deadline:
            try:
                if metrics_oracle.sqlite_sum_delta(db_path, "http.requests") >= pre_requests:
                    break
            except sqlite3.Error:
                pass
            time.sleep(0.15)
        else:
            self.fail("pre-restart metric deltas were not persisted to SQLite in time")
        pre_trend = self.wait_snapshot(api, lambda s: s["trends"].get("http.requests@1m", 0) >= pre_requests,
                                       timeout=6.0, what="pre-restart trend history")
        self.assertGreaterEqual(pre_trend["trends"]["http.requests@1m"], pre_requests)

        data_dir = server.data_dir
        admin_port = server.admin_port
        server.stop_self(timeout=10.0)
        self.assertFalse(server.is_running(), "server did not stop for restart")
        self.assertTrue(client.is_running(), "client must stay alive across server restart (auto-reconnect)")

        server2 = self.start_server(data_dir=data_dir, admin_port=admin_port, label="server-g10-restarted",
                                    health_timeout=15.0)
        api2 = self.new_api(server2)
        # The client reconnects to the auto-recovered instance without manual intervention.
        self.wait_connected(api2, iid, 1, timeout=25.0)
        self.assertTrue(client.is_running(), "same client process must reconnect after server restart")

        # First snapshot after restart: cumulative counters/rates/buckets reset to zero (no proxy traffic yet).
        first = api2.snapshot()
        self.assertIs(first.get("enabled"), True)
        self.assertEqual(first["totals"]["http.requests"], 0, "process counters must reset after server restart")
        self.assertEqual(first["totals"]["latency.server.count"], 0)
        self.assertEqual(first["buckets"]["latency.server.total"], 0, "bucket counters reset after restart")
        self.assertEqual(first["rates"].get("http.requests@10s", 0.0), 0.0, "rate window resets after restart")
        self.assertLessEqual(len(first["requestSeries"]), 60)
        self.assertLessEqual(len(first["sseSeries"]), 60)

        # Trends are rebuilt from persisted history and still include pre-restart traffic (no new proxy requests yet).
        hist = self.wait_snapshot(
            api2,
            lambda s: float((s.get("trends") or {}).get("http.requests@1m", 0)) >= pre_requests,
            timeout=10.0, what="trends['http.requests@1m'] retains pre-restart history",
        )
        self.assertGreaterEqual(hist["trends"]["http.requests@1m"], pre_requests)
        self.assertEqual(hist["totals"]["http.requests"], 0,
                         "trends history must not repopulate lifetime totals after restart")

        # Post-restart traffic starts from zero and rates rise smoothly.
        for i in range(2):
            self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=8.0), 200, f"post-restart request {i}")
        post = self.wait_snapshot(
            api2,
            lambda s: (s["totals"]["http.requests"] >= 2
                       and float(s["rates"].get("http.requests@10s", 0.0)) > 0.0
                       and float((s.get("trends") or {}).get("http.requests@1m", 0)) >= pre_requests + 2),
            timeout=14.0, what="post-restart totals/rates/trends",
        )
        self.assertEqual(post["totals"]["http.requests"], 2, "totals count only post-restart traffic")
        self.assertEqual(post["totals"]["requests.completed"], 2)
        self.assertEqual(post["totals"]["http.responseBytes"], 20)
        self.assertGreater(post["totals"]["latency.server.count"], 0)
        self.assertGreater(float(post["rates"]["http.requests@10s"]), 0.0)
        self.assertLessEqual(float(post["rates"]["http.requests@10s"]), 8.0)
        self.assertGreaterEqual(post["trends"]["http.requests@1m"], pre_requests + 2,
                                "trends should accumulate pre-restart history plus new traffic")
        # SQLite history is preserved and appended (old rows remain, new deltas add).
        deadline = time.monotonic() + 8.0
        total_sum = 0.0
        while time.monotonic() < deadline:
            try:
                total_sum = metrics_oracle.sqlite_sum_delta(db_path, "http.requests")
                if total_sum >= pre_requests + 2:
                    break
            except sqlite3.Error:
                pass
            time.sleep(0.15)
        self.assertGreaterEqual(total_sum, pre_requests + 2,
                                "SQLite history must be preserved across restart and appended with new deltas")
        self.dump("g10-restart.json", {"preRequests": pre_requests, "firstAfterRestartTotals": first["totals"]["http.requests"],
                                        "trendAfterRestart": hist["trends"].get("http.requests@1m"),
                                        "postTotals": post["totals"]["http.requests"],
                                        "sqliteSum": total_sum})


if __name__ == "__main__":
    unittest.main(verbosity=2)
