"""TC-E08..E16: 8 MiB bodies, 413 boundary, SSE timing/cancel metrics, slow consumer,
50-way concurrency, concurrency limit, no-client 503 and post-dispatch disconnect.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-73..R-81
(docs/test-plan.md section 7.E and section 8.6).
"""
from __future__ import annotations

import json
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
import metrics_oracle  # noqa: E402
import runner  # noqa: E402


def sse_bytes(events: int) -> bytes:
    return b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(events))


@runner.tag("proxy", "heavy", "p1")
class TestE08LargeBody8MiB(S.ProxyCase):
    """TC-E08 (R-73): 8 MiB upload and download are byte-identical, process stays healthy, RSS recorded."""

    TC_ID = "TC-E08"
    REQUIREMENTS = ("R-73",)

    def test_8mib_upload_hash_matches_and_small_request_follows(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)  # default maxRequestBodyBytes = 64 MiB
        self.assertEqual(inst["maxRequestBodyBytes"], 67108864)
        client = self.connect_client(api, inst, client_id="e08-up", insecure=True, expect_count=1)
        body = S.rand_bytes(8 * 1024 * 1024, 1234)
        ws_server0 = S.working_set_bytes(server.pid)
        ws_client0 = S.working_set_bytes(client.pid)
        reply = self.proxy(inst, "POST", "/hash", headers=[("Content-Type", "application/octet-stream")],
                           body=body, timeout=90.0)
        self.assertStatus(reply, 200, "8 MiB upload")
        data = reply.json()
        self.assertEqual(data["len"], 8 * 1024 * 1024)
        self.assertEqual(data["sha256"], S.sha256_hex(body), "8 MiB upload corrupted in transit")
        record = target.stats()["requests"][-1]
        self.assertEqual(record["bodyLen"], 8 * 1024 * 1024)
        self.assertEqual(record["bodySha256"], S.sha256_hex(body))
        small = self.proxy(inst, "GET", "/ok", timeout=10.0)
        self.assertStatus(small, 200, "small request after 8 MiB upload")
        self.assertEqual(small.body, b"0123456789")
        self.assertEqual(server.health(timeout=3.0).status, 200, "server must stay alive after 8 MiB upload")
        self.assertTrue(client.is_running(), "client must stay alive after 8 MiB upload")
        ws_server1 = S.working_set_bytes(server.pid)
        ws_client1 = S.working_set_bytes(client.pid)
        self.dump("e08-upload-rss.json", {"serverBefore": ws_server0, "serverAfter": ws_server1,
                                           "clientBefore": ws_client0, "clientAfter": ws_client1})
        if None not in (ws_server0, ws_server1):
            self.assertLess(ws_server1 - ws_server0, 512 * 1024 * 1024,
                            "server working set grew abnormally after 8 MiB upload")
        if None not in (ws_client0, ws_client1):
            self.assertLess(ws_client1 - ws_client0, 512 * 1024 * 1024,
                            "client working set grew abnormally after 8 MiB upload")

    def test_8mib_download_sha_matches_and_small_request_follows(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        client = self.connect_client(api, inst, client_id="e08-down", insecure=True, expect_count=1)
        expected = S.rand_bytes(8 * 1024 * 1024, 4321)
        ws_server0 = S.working_set_bytes(server.pid)
        ws_client0 = S.working_set_bytes(client.pid)
        reply = self.proxy(inst, "GET", "/bytes?n=8388608&seed=4321", timeout=90.0)
        self.assertStatus(reply, 200, "8 MiB download")
        self.assertEqual(len(reply.body), 8 * 1024 * 1024, f"download length {len(reply.body)}")
        self.assertEqual(S.sha256_hex(reply.body), S.sha256_hex(expected), "8 MiB download corrupted")
        self.assertEqual(reply.body, expected)
        small = self.proxy(inst, "GET", "/ok", timeout=10.0)
        self.assertStatus(small, 200, "small request after 8 MiB download")
        self.assertEqual(small.body, b"0123456789")
        self.assertEqual(server.health(timeout=3.0).status, 200, "server must stay alive after 8 MiB download")
        self.assertTrue(client.is_running(), "client must stay alive after 8 MiB download")
        ws_server1 = S.working_set_bytes(server.pid)
        ws_client1 = S.working_set_bytes(client.pid)
        self.dump("e08-download-rss.json", {"serverBefore": ws_server0, "serverAfter": ws_server1,
                                             "clientBefore": ws_client0, "clientAfter": ws_client1})
        if None not in (ws_server0, ws_server1):
            self.assertLess(ws_server1 - ws_server0, 512 * 1024 * 1024,
                            "server working set grew abnormally after 8 MiB download")
        if None not in (ws_client0, ws_client1):
            self.assertLess(ws_client1 - ws_client0, 512 * 1024 * 1024,
                            "client working set grew abnormally after 8 MiB download")


@runner.tag("proxy", "p1")
class TestE09PayloadTooLarge(S.ProxyCase):
    """TC-E09 (R-74): maxRequestBodyBytes boundary 1024/1025, chunked overflow, metrics and recovery."""

    TC_ID = "TC-E09"
    REQUIREMENTS = ("R-74",)

    def test_1024_ok_1025_and_chunked_2048_rejected_413_without_target_contact(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, maxRequestBodyBytes=1024)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e09-limit", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        # Exactly at the limit: forwarded normally.
        body_1024 = S.rand_bytes(1024, 5)
        ok = self.proxy(inst, "POST", "/echo", body=body_1024, timeout=8.0)
        self.assertStatus(ok, 200, "1024-byte body (at limit) must be accepted")
        data = ok.json()
        self.assertEqual(data["bodyLen"], 1024)
        self.assertEqual(data["bodySha256"], S.sha256_hex(body_1024))
        self.assertEqual(target.stats()["hits"].get("/echo"), 1)

        # One byte over: 413 JSON error, never forwarded.
        body_1025 = S.rand_bytes(1025, 6)
        over = self.proxy(inst, "POST", "/echo", body=body_1025, timeout=8.0)
        self.assert_proxy_error(over, 413, "PAYLOAD_TOO_LARGE")
        self.assertEqual(target.stats()["hits"].get("/echo"), 1, "1025-byte request must not reach target")
        self.assertEqual(target.stats()["totalRequests"], 1)

        # Chunked overflow (no Content-Length, 2048 decoded bytes): also 413, never forwarded.
        chunked = http_raw.chunked_body([S.rand_bytes(1000, 7), S.rand_bytes(1048, 8)])
        over_chunked = self.proxy(inst, "POST", "/echo", headers=[("Transfer-Encoding", "chunked")],
                                  body=chunked, timeout=8.0)
        self.assert_proxy_error(over_chunked, 413, "PAYLOAD_TOO_LARGE")
        self.assertEqual(target.stats()["totalRequests"], 1, "chunked overflow must not reach target")

        # Instance stays healthy and the next normal request succeeds (slots released).
        after = self.proxy(inst, "GET", "/ok", timeout=8.0)
        self.assertStatus(after, 200, "normal request after 413s")
        self.assertEqual(after.body, b"0123456789")
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)
        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running")
        self.assertEqual(current["status"]["connectedClients"], 1)
        self.assertTrue(client.is_running())

        final = self.wait_totals(api, base_totals, {"http.requests": 4, "requests.completed": 2, "requests.failed": 2},
                                 instance_id=iid, timeout=12.0, what="413 ledger")
        delta = metrics_oracle.numeric_delta(base_totals, final["totals"])
        self.assertEqual(self.group_delta(baseline, final, "statusClasses", "4xx"), 2,
                         f"4xx delta mismatch; statusClasses={final.get('statusClasses')!r}")
        self.assertEqual(self.group_delta(baseline, final, "statusClasses", "2xx"), 2,
                         f"2xx delta mismatch; statusClasses={final.get('statusClasses')!r}")
        self.assertEqual(delta.get("target.requests", 0), 2, "only the 1024-byte POST and /ok reach target")
        self.assertEqual(delta.get("target.requestBytes", 0), 1024)
        self.assertEqual(delta.get("http.blocked", 0), 0)
        self.assertEqual(delta.get("errors", 0), 0, "413 is a client rejection, not a failure category error")
        self.assertEqual(final["gauges"]["requests.inFlight"], 0, "concurrency slots leaked after 413")


@runner.tag("proxy", "p0")
class TestE10SseTimingAndFraming(S.ProxyCase):
    """TC-E10 (R-75): first event within 1s, byte-exact ordered events, normal end, mixed-case CT, rich SSE, no 504."""

    TC_ID = "TC-E10"
    REQUIREMENTS = ("R-75",)

    def test_first_event_not_delayed_until_stream_end_and_exact_bytes(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetResponseHeaderTimeoutMs=200)
        self.connect_client(api, inst, client_id="e10-first", insecure=True, expect_count=1)
        expected = sse_bytes(3)
        stream = self.open_stream(inst, "GET", "/sse?events=3&gapMs=2000&id=e10-first", timeout=12.0)
        try:
            stream.read_head(timeout=2.5)
            self.assertEqual(stream.status, 200)
            self.assertIn("text/event-stream", (stream.header("content-type") or "").lower())
            self.assertIn("chunked", (stream.header("transfer-encoding") or "").lower(),
                          "SSE response must be chunked")
            self.assertIsNone(stream.header("content-length"), "SSE response must not carry Content-Length")
            arrival_ns = stream.read_until(lambda b: b"data: 00\n\n" in b, timeout=2.0)
            emits = [e for e in target.emits() if e["id"] == "e10-first" and e["event"] == 0]
            self.assertTrue(emits, "target did not record the write time of event 0")
            delay_ms = (arrival_ns - int(emits[0]["tsNs"])) / 1_000_000.0
            self.assertLessEqual(delay_ms, 1000.0,
                                 f"event 1 was buffered for {delay_ms:.1f}ms after target emitted it (limit 1s)")
            self.assertGreater(delay_ms, -50.0)
            # When event 1 is readable the stream is still open: the remaining events arrive over the next ~4s.
            self.assertFalse(stream._done, "stream ended before event 1 could be read early")
            body = stream.read_to_end(timeout=9.0)
        finally:
            stream.close()
        self.assertEqual(body, expected, "SSE bytes/order differ from target output")
        emits_all = [e for e in target.emits() if e["id"] == "e10-first"]
        self.assertEqual([e["event"] for e in emits_all], [0, 1, 2])
        self.assertEqual(sum(e["bytes"] for e in emits_all), 30)

    def test_byte_exact_normal_end_mixedcase_streams_and_json_is_buffered(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e10-mixed", insecure=True, expect_count=1)

        r_sse = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=e10-normal", timeout=8.0)
        self.assertStatus(r_sse, 200)
        self.assertEqual(r_sse.body, sse_bytes(3), "normal SSE bytes/order mismatch")
        self.assertIn("text/event-stream", r_sse.content_type.lower())

        # Mixed-case Content-Type must still trigger streaming: event 1 arrives well before the 1s gap finishes.
        mixed = self.open_stream(inst, "GET", "/sse/mixedcase?events=2&gapMs=1000&id=e10-mixed", timeout=8.0)
        try:
            mixed.read_head(timeout=2.0)
            self.assertEqual(mixed.status, 200)
            self.assertIn("text/event-stream", (mixed.header("content-type") or "").lower())
            started_wait = time.monotonic()
            mixed.read_until(lambda b: b"data: 00\n\n" in b, timeout=0.8)
            self.assertLessEqual(time.monotonic() - started_wait, 0.85,
                                 "mixed-case text/event-stream was buffered instead of streamed")
            self.assertFalse(mixed._done, "mixed-case SSE ended before the gap elapsed")
            body = mixed.read_to_end(timeout=5.0)
        finally:
            mixed.close()
        self.assertEqual(body, sse_bytes(2), "mixed-case SSE bytes mismatch or missing chunked terminator")

        r_json = self.proxy(inst, "GET", "/json", timeout=5.0)
        self.assertStatus(r_json, 200)
        self.assertEqual(r_json.content_type, "application/json")
        self.assertEqual(r_json.body, b'{"ok":true,"json":true}')
        self.assertIsNone(r_json.header("transfer-encoding"), "application/json must stay buffered with Content-Length")
        self.assertEqual(r_json.header("content-length"), str(len(r_json.body)))

    def test_long_sse_survives_short_response_header_timeout(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, targetResponseHeaderTimeoutMs=200)
        self.connect_client(api, inst, client_id="e10-long", insecure=True, expect_count=1)
        started = time.monotonic()
        reply = self.proxy(inst, "GET", "/sse?events=5&gapMs=1000&id=e10-long", timeout=10.0)
        elapsed = time.monotonic() - started
        self.assertStatus(reply, 200, "SSE lasting ~4s must not be cut by a 200ms response-header timeout")
        self.assertEqual(reply.body, sse_bytes(5), "long SSE events incomplete")
        self.assertGreaterEqual(elapsed, 3.5, "expected the full ~4s SSE stream to be delivered")

    def test_rich_sse_fields_comments_multiline_and_utf8_split_across_chunks(self):
        handler, expected = S.make_rich_sse_handler(0.06)
        origin = S.RawScriptServer(handler, name="rich-sse").start()
        self.add_cleanup_obj(origin)
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, origin, start=True)
        self.connect_client(api, inst, client_id="e10-rich", insecure=True, expect_count=1)
        stream = self.open_stream(inst, "GET", "/rich-sse", timeout=8.0)
        try:
            stream.read_head(timeout=2.0)
            self.assertEqual(stream.status, 200)
            self.assertIn("text/event-stream", (stream.header("content-type") or "").lower())
            body = stream.read_to_end(timeout=8.0)
        finally:
            stream.close()
        self.assertEqual(body, expected, "rich SSE bytes (fields/comments/UTF-8 split across chunks) were altered")
        text = body.decode("utf-8")
        for fragment in ("event: greet", "id: 7", "retry: 1500", ": keep-alive comment", "data: hello 世",
                         "data: second line", ": trailing comment", "data: final"):
            self.assertIn(fragment, text, f"SSE content missing {fragment!r}")
        self.assertEqual(origin.request_count, 1)


@runner.tag("proxy", "p1")
class TestE11SseAbortAndMetrics(S.ProxyCase):
    """TC-E11 (R-76): downstream disconnect cancels target, target RST terminates stream, client kill, normal metrics."""

    TC_ID = "TC-E11"
    REQUIREMENTS = ("R-76",)

    def test_downstream_disconnect_cancels_upstream_and_counts_aborted(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e11-down", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        closed_before = len(target.stats().get("closedEvents", []))

        stream = self.open_stream(inst, "GET", "/sse/infinite?size=65536&intervalMs=5&id=e11-inf", timeout=10.0)
        stream.read_head(timeout=3.0)
        self.assertEqual(stream.status, 200)
        stream.read_until(lambda b: len(b) >= 1024, timeout=4.0)
        closed_at = time.monotonic()
        stream.close()

        # Target must observe the cancellation quickly (write failure / peer close).
        def target_saw_close():
            st = target.stats()
            events = st.get("closedEvents", [])
            return len(events) > closed_before

        ok, _ = harness.poll_until(target_saw_close, timeout=3.0, interval=0.05)
        detect_elapsed = time.monotonic() - closed_at
        self.assertTrue(ok, f"target did not observe downstream cancellation within 3s; closedEvents={target.stats().get('closedEvents')!r}")
        self.assertLessEqual(detect_elapsed, 2.5, f"cancel propagation took {detect_elapsed:.2f}s")

        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.aborted"] - base_totals["sse.streams.aborted"] >= 1
                       and s["totals"]["requests.failed"] - base_totals["requests.failed"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="aborted SSE metrics after downstream close",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 1)
        self.assertEqual(delta.get("sse.streams.started"), 1)
        self.assertEqual(delta.get("sse.streams.aborted"), 1)
        self.assertEqual(delta.get("sse.streams.completed", 0), 0, "aborted stream must not be counted completed")
        self.assertEqual(delta.get("requests.failed"), 1)
        self.assertEqual(delta.get("requests.completed", 0), 0)
        self.assertEqual(delta.get("errors", 0), 0, "downstream cancellation is not a failure-category error")
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0, "concurrency slot leaked after SSE abort")
        self.assertTrue(client.is_running())

    def test_target_rst_after_events_terminates_downstream_abnormally_not_completed(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="e11-abort", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        stream = self.open_stream(inst, "GET", "/sse/abort?id=e11-abort", timeout=8.0)
        truncated = False
        try:
            stream.read_head(timeout=3.0)
            self.assertEqual(stream.status, 200)
            self.assertIn("text/event-stream", (stream.header("content-type") or "").lower())
            started = time.monotonic()
            try:
                stream.read_to_end(timeout=3.0)
            except S.StreamTruncated:
                truncated = True
                cancel_elapsed = time.monotonic() - started
                self.assertLessEqual(cancel_elapsed, 2.5, f"target RST propagation took {cancel_elapsed:.2f}s")
        finally:
            stream.close()
        self.assertTrue(truncated, "downstream read ended normally/complete although the target sent RST mid-stream")
        self.assertFalse(stream._done, "stream must not have a normal chunked terminator after target RST")

        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.started"] - base_totals["sse.streams.started"] >= 1
                       and s["totals"]["requests.failed"] - base_totals["requests.failed"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="SSE target-RST failure metrics",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 1)
        self.assertEqual(delta.get("sse.streams.started"), 1)
        self.assertEqual(delta.get("sse.streams.aborted"), 1, "target abort after headers must count aborted")
        self.assertEqual(delta.get("sse.streams.completed", 0), 0, "aborted stream must not be counted completed")
        self.assertEqual(delta.get("requests.completed", 0), 0)
        self.assertEqual(delta.get("requests.failed"), 1)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.assertEqual(len([e for e in target.emits() if e["id"] == "e11-abort"]), 2,
                         "target should have emitted 2 events before RST")

    def test_killing_client_mid_sse_terminates_downstream_and_new_client_recovers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e11-kill", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        stream = self.open_stream(inst, "GET", "/sse/infinite?size=4096&intervalMs=10&id=e11-kill", timeout=10.0)
        truncated = False
        try:
            stream.read_head(timeout=3.0)
            self.assertEqual(stream.status, 200)
            stream.read_until(lambda b: len(b) >= 4096, timeout=4.0)
            killed_at = time.monotonic()
            client.kill()
            try:
                stream.read_to_end(timeout=5.0)
            except S.StreamTruncated:
                truncated = True
            stream_elapsed = time.monotonic() - killed_at
        finally:
            stream.close()
        self.assertTrue(truncated, "downstream SSE must terminate abnormally when the serving client is killed")
        self.assertLessEqual(stream_elapsed, 5.0, f"stream termination took {stream_elapsed:.2f}s after client kill")

        self.wait_connected(api, iid, 0, timeout=2.5)
        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running", "instance must remain running after client kill during SSE")
        self.assertIsNone(current["status"]["lastError"])
        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.aborted"] - base_totals["sse.streams.aborted"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="SSE abort metrics after client kill",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 1)
        self.assertEqual(delta.get("sse.streams.started"), 1)
        self.assertEqual(delta.get("sse.streams.aborted"), 1)
        self.assertEqual(delta.get("sse.streams.completed", 0), 0)
        self.assertEqual(delta.get("requests.failed"), 1)
        self.assertEqual(delta.get("requests.completed", 0), 0)

        # New client reconnects and a fresh SSE stream completes normally.
        fresh = self.connect_client(api, inst, client_id="e11-recovered", insecure=True, expect_count=1)
        reply = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=e11-fresh", timeout=8.0)
        self.assertStatus(reply, 200, "fresh SSE after client recovery")
        self.assertEqual(reply.body, sse_bytes(3), "fresh SSE after recovery is incomplete")
        self.assertTrue(fresh.is_running())

    def test_normal_sse_counts_started_completed_events_and_bytes(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="e11-normal", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        reply = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=e11-normal", timeout=8.0)
        self.assertStatus(reply, 200)
        self.assertEqual(reply.body, sse_bytes(3))
        expected = {
            "http.requests": 1, "requests.completed": 1, "requests.failed": 0, "http.responseBytes": 30,
            "sse.streams.started": 1, "sse.streams.completed": 1, "sse.streams.aborted": 0,
            "sse.events": 3, "sse.bytes": 30, "target.requests": 1, "target.sseEvents": 3, "target.sseBytes": 30,
        }
        snap = self.wait_totals(api, base_totals, expected, instance_id=iid, timeout=12.0, what="normal SSE metrics")
        self.assert_totals_delta(base_totals, snap, expected)
        emits = [e for e in target.emits() if e["id"] == "e11-normal"]
        self.assertEqual([e["event"] for e in emits], [0, 1, 2])
        self.assertEqual(sum(e["bytes"] for e in emits), 30)


@runner.tag("proxy", "heavy", "p1")
class TestE12SlowConsumer(S.ProxyCase):
    """TC-E12 (R-77): paused downstream does not block other requests; RSS bounded; cancel frees slots."""

    TC_ID = "TC-E12"
    REQUIREMENTS = ("R-77",)

    def test_paused_sse_consumer_does_not_block_normal_requests_and_memory_stays_bounded(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e12-slow", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        base_srv_snap = baseline["process"]["rssBytes"]
        base_cli_snap = None
        srv_ws0 = S.working_set_bytes(server.pid)
        cli_ws0 = S.working_set_bytes(client.pid)
        self.assertIsNotNone(srv_ws0, "OS working-set sampling unavailable for server")

        stream = self.open_stream(inst, "GET", "/sse/infinite?size=65536&intervalMs=0&id=e12-slow",
                                  timeout=15.0, rcvbuf=8192)
        stream.read_head(timeout=4.0)
        self.assertEqual(stream.status, 200)
        stream.read_until(lambda b: len(b) >= 1024, timeout=5.0)
        pause_started = time.monotonic()

        # While the SSE consumer is paused (not reading), 3 ordinary requests must still finish within 5s each.
        def fast(i: int):
            t0 = time.monotonic()
            r = self.proxy(inst, "GET", "/ok", timeout=6.0)
            return i, r, time.monotonic() - t0

        with ThreadPoolExecutor(max_workers=3) as pool:
            fast_futures = [pool.submit(fast, i) for i in range(3)]
            samples = []
            peak_srv_ws = srv_ws0
            peak_cli_ws = cli_ws0 or 0
            peak_srv_snap = base_srv_snap
            while time.monotonic() - pause_started < 5.0:
                ws_s = S.working_set_bytes(server.pid)
                ws_c = S.working_set_bytes(client.pid)
                if ws_s:
                    peak_srv_ws = max(peak_srv_ws, ws_s)
                if ws_c:
                    peak_cli_ws = max(peak_cli_ws, ws_c)
                try:
                    snap_mid = self.snapshot(api, iid)
                    peak_srv_snap = max(peak_srv_snap, snap_mid["process"]["rssBytes"])
                except Exception:
                    pass
                emits = [e for e in target.emits() if e["id"] == "e12-slow"]
                max_seq = max((e["event"] for e in emits), default=-1)
                samples.append({"t": round(time.monotonic() - pause_started, 2), "serverWs": ws_s, "clientWs": ws_c,
                                "maxTargetSeq": max_seq})
                time.sleep(0.4)
            fast_results = [f.result(timeout=7.0) for f in fast_futures]
        pause_elapsed = time.monotonic() - pause_started
        ws_srv_end = S.working_set_bytes(server.pid)
        ws_cli_end = S.working_set_bytes(client.pid)
        emitted_max_seq = max((e["event"] for e in target.emits() if e["id"] == "e12-slow"), default=-1)
        produced_estimate = (emitted_max_seq + 1) * 65536
        self.dump("e12-slow-consumer.json", {
            "samples": samples, "pauseSeconds": round(pause_elapsed, 2),
            "serverWsBaseline": srv_ws0, "serverWsPeak": peak_srv_ws, "serverWsEnd": ws_srv_end,
            "clientWsBaseline": cli_ws0, "clientWsPeak": peak_cli_ws, "clientWsEnd": ws_cli_end,
            "serverSnapshotRssBaseline": base_srv_snap, "serverSnapshotRssPeak": peak_srv_snap,
            "targetMaxEmittedSeq": emitted_max_seq, "targetProducedBytesEstimate": produced_estimate,
        })

        for i, reply, elapsed in fast_results:
            self.assertStatus(reply, 200, f"fast request {i} during paused SSE")
            self.assertEqual(reply.body, b"0123456789", f"fast request {i} body corrupted")
            self.assertLessEqual(elapsed, 5.0, f"fast request {i} was blocked by the slow consumer (took {elapsed:.2f}s)")
        self.assertTrue(server.proc.poll() is None, "server process died during slow consumer")
        self.assertTrue(client.is_running(), "client process died during slow consumer")
        self.assertStatus(server.health(timeout=3.0), 200)
        # Backpressure/bounded queues: working set must not grow like the produced byte volume.
        server_growth = peak_srv_ws - srv_ws0
        self.assertLessEqual(server_growth, 64 * 1024 * 1024,
                             f"server RSS grew {server_growth / 1048576:.1f} MiB while a downstream was paused (limit 64 MiB)")
        if cli_ws0 is not None and peak_cli_ws:
            client_growth = peak_cli_ws - cli_ws0
            self.assertLessEqual(client_growth, 64 * 1024 * 1024,
                                 f"client RSS grew {client_growth / 1048576:.1f} MiB while a downstream was paused (limit 64 MiB)")
        # The linear-growth guard only applies when the target really managed to push >=10 MiB into the
        # pipeline (R-77/AC-77.2).  With effective backpressure the target blocks far earlier (here its
        # last recorded emitted sequence is 9, i.e. <2 MiB pushed); RSS then stays flat for the whole 5s
        # pause, which is itself evidence of bounded buffers.  Absolute bound above still applies.
        if produced_estimate >= 10 * 1024 * 1024:
            self.assertLess(server_growth, produced_estimate * 0.8 + 16 * 1024 * 1024,
                            f"server memory grows linearly with target output ({server_growth} bytes for ~{produced_estimate} produced)")

        # Downstream finally disconnects: stream is cancelled, slot released, new SSE works.
        stream.close()
        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.aborted"] - base_totals["sse.streams.aborted"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=15.0, what="slow consumer abort metrics after close",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("sse.streams.started"), 1)
        self.assertEqual(delta.get("sse.streams.aborted"), 1)
        self.assertEqual(delta.get("http.requests"), 4, "one SSE + three /ok requests")
        self.assertEqual(delta.get("requests.completed"), 3)
        self.assertEqual(delta.get("requests.failed"), 1)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        fresh = self.proxy(inst, "GET", "/sse?events=3&gapMs=60&id=e12-fresh", timeout=8.0)
        self.assertStatus(fresh, 200, "fresh SSE after slow consumer cleanup")
        self.assertEqual(fresh.body, sse_bytes(3))
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)


@runner.tag("proxy", "heavy", "p1")
class TestE13Concurrent50(S.ProxyCase):
    """TC-E13 (R-78): 50 concurrent mixed requests (hash/slow/SSE) complete correctly without cross-talk."""

    TC_ID = "TC-E13"
    REQUIREMENTS = ("R-78",)

    def test_fifty_concurrent_mixed_requests_no_corruption_or_cross_talk(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="e13-50", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        tasks = []
        for i in range(30):
            size = 1024 + ((i * 7919) % (262144 - 1024 + 1))
            body = S.rand_bytes(size, 1000 + i)
            tasks.append(("hash", i, size, body))
        for i in range(10):
            tasks.append(("slow", i, (10 - i) * 30, None))
        for i in range(10):
            tasks.append(("sse", i, 0, None))

        def worker(task):
            kind, ident, param, body = task
            try:
                if kind == "hash":
                    r = self.proxy(inst, "POST", "/hash", headers=[("Content-Type", "application/octet-stream")],
                                   body=body, timeout=45.0)
                    if r.status != 200:
                        return f"hash{i}: status {r.status} body={r.body[:120]!r}"
                    data = r.json()
                    if data.get("len") != len(body) or data.get("sha256") != S.sha256_hex(body):
                        return f"hash{i}: mismatch len={data.get('len')} sha={data.get('sha256')}"
                    return None
                if kind == "slow":
                    r = self.proxy(inst, "GET", f"/slow?ms={param}&id=s{ident}", timeout=30.0)
                    if r.status != 200 or r.body != f"slow:s{ident}".encode():
                        return f"slow{ident}: status {r.status} body={r.body[:120]!r}"
                    return None
                r = self.proxy(inst, "GET", f"/sse?events=5&gapMs=30&id=e{ident}", timeout=30.0)
                if r.status != 200 or r.body != sse_bytes(5):
                    return f"sse{ident}: status {r.status} bytes={len(r.body)} body={r.body[:120]!r}"
                return None
            except Exception as exc:  # noqa: BLE001
                return f"{kind}{ident}: exception {type(exc).__name__}: {exc}"

        started = time.monotonic()
        with ThreadPoolExecutor(max_workers=50) as pool:
            problems = [p for p in pool.map(worker, tasks) if p]
        elapsed = time.monotonic() - started
        self.assertEqual(problems, [], f"concurrent mixed-request failures ({len(problems)}): {problems[:12]!r}")
        self.assertEqual(len(tasks), 50)

        stats = target.stats()
        self.assertEqual(stats["hits"].get("/hash"), 30, f"hash hits: {stats['hits']!r}")
        self.assertEqual(stats["hits"].get("/slow"), 10, f"slow hits: {stats['hits']!r}")
        self.assertEqual(stats["hits"].get("/sse"), 10, f"sse hits: {stats['hits']!r}")
        self.assertEqual(stats["totalRequests"], 50, "each of the 50 requests must reach the target exactly once")
        for i in range(10):
            emits = [e for e in stats["emits"] if e["id"] == f"e{i}" and e["route"] == "/sse"]
            self.assertEqual([e["event"] for e in emits], [0, 1, 2, 3, 4],
                             f"SSE e{i} events were mixed with another stream: {emits!r}")

        after = self.proxy(inst, "GET", "/ok", timeout=8.0)
        self.assertStatus(after, 200, "normal request after 50-way burst")
        self.assertEqual(after.body, b"0123456789")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertTrue(client.is_running())
        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["http.requests"] - base_totals["http.requests"] >= 51
                       and s["gauges"]["requests.inFlight"] == 0
                       and s["totals"]["requests.failed"] == base_totals["requests.failed"]),
            instance_id=iid, timeout=15.0, what="50-way burst metrics settled",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertGreaterEqual(delta.get("http.requests", 0), 51)
        self.assertGreaterEqual(delta.get("requests.completed", 0), 51)
        self.assertEqual(delta.get("requests.failed", 0), 0, "no 5xx/reset/failed requests allowed")
        self.assertEqual(delta.get("sse.events"), 50, "10 streams x 5 events")
        self.assertEqual(delta.get("target.requests"), 51)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.dump("e13-burst.json", {"elapsedSeconds": round(elapsed, 2), "targetHits": stats["hits"]})


@runner.tag("proxy", "p1")
class TestE14ConcurrencyLimit(S.ProxyCase):
    """TC-E14 (R-79): maxConcurrentRequests=2 rejects the 3rd request fast with CONCURRENCY_LIMIT; SSE holds a slot."""

    TC_ID = "TC-E14"
    REQUIREMENTS = ("R-79",)

    def test_third_concurrent_request_rejected_fast_target_untouched_and_instance_isolated(self):
        target_a = self.start_target(name="ta-e14")
        target_b = self.start_target(name="tb-e14")
        server = self.start_server()
        api = self.new_api(server)
        inst_a = self.make_instance(api, target_a, start=True, maxConcurrentRequests=2)
        inst_b = self.make_instance(api, target_b, start=True)
        iid_a = inst_a["id"]
        self.enable_fast_metrics(api, 1)
        client_a = self.connect_client(api, inst_a, client_id="e14-a", insecure=True, expect_count=1)
        client_b = self.connect_client(api, inst_b, client_id="e14-b", insecure=True, expect_count=1)
        base_all = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_a = dict(base_all["totals"])
        # Align to a fresh 1s aggregation period so the in-flight peak of 2 is sampled deterministically.
        self.wait_snapshot(api, lambda s: s["ts"] > base_all["ts"], timeout=4.0, what="fresh aggregation period")
        slow_results = []

        def slow_call(ident: str):
            t0 = time.monotonic()
            r = self.proxy(inst_a, "GET", f"/slow?ms=1500&id={ident}", timeout=10.0)
            return ident, r, time.monotonic() - t0

        with ThreadPoolExecutor(max_workers=3) as pool:
            futs = [pool.submit(slow_call, "limA1"), pool.submit(slow_call, "limA2")]
            self.wait_target_requests(target_a, "/slow", 2, timeout=4.0)
            # Sample snapshots while the two slow requests are in flight (they last 1500ms > one 1s period).
            seen_gauge = 0
            seen_peak = 0
            seen_target_peak = 0
            sample_deadline = time.monotonic() + 1.3
            while time.monotonic() < sample_deadline and not all(f.done() for f in futs):
                try:
                    s_mid = self.snapshot(api, iid_a)
                    seen_gauge = max(seen_gauge, int(s_mid["gauges"].get("requests.inFlight", 0)))
                    seen_peak = max(seen_peak, int(s_mid["gaugePeaks"].get("requests.inFlight", 0)))
                    seen_target_peak = max(seen_target_peak, int(s_mid["gauges"].get("target.inFlight", 0)),
                                           int(s_mid["gaugePeaks"].get("target.inFlight", 0)))
                except Exception:
                    pass
                if seen_gauge >= 2:
                    break
                time.sleep(0.05)

            # Third request to A must be rejected fast without contacting the target or client.
            t0 = time.monotonic()
            third = self.proxy(inst_a, "GET", "/ok", timeout=5.0)
            third_elapsed = time.monotonic() - t0
            self.assert_proxy_error(third, 503, "CONCURRENCY_LIMIT")
            self.assertLessEqual(third_elapsed, 1.0, f"3rd request took {third_elapsed:.2f}s to be rejected (limit 1s)")
            self.assertEqual(target_a.stats()["totalRequests"], 2, "rejected request must not reach target A")
            self.assertEqual(target_a.stats()["hits"].get("/ok", 0), 0)

            # Instance B is completely unaffected while A is at its limit.
            b_started = time.monotonic()
            b_reply = self.proxy(inst_b, "GET", "/ok", timeout=5.0)
            self.assertStatus(b_reply, 200, "instance B while A is at its concurrency limit")
            self.assertEqual(b_reply.body, b"0123456789")
            self.assertLessEqual(time.monotonic() - b_started, 2.0)
            self.assertEqual(target_b.stats()["hits"].get("/ok"), 1)

            for fut in futs:
                slow_results.append(fut.result(timeout=8.0))

        for ident, reply, elapsed in slow_results:
            self.assertStatus(reply, 200, f"slow request {ident}")
            self.assertEqual(reply.body, f"slow:{ident}".encode())
            self.assertGreaterEqual(elapsed, 1.2)

        # Slots released: next request succeeds.
        after = self.proxy(inst_a, "GET", "/ok", timeout=8.0)
        self.assertStatus(after, 200, "request after both slow requests finished")
        self.assertEqual(after.body, b"0123456789")
        self.assertEqual(target_a.stats()["hits"].get("/ok"), 1)

        expected = {"http.requests": 4, "requests.completed": 3, "requests.failed": 1}
        snap = self.wait_totals(api, base_a, expected, instance_id=iid_a, timeout=12.0, what="concurrency limit metrics")
        delta = metrics_oracle.numeric_delta(base_a, snap["totals"])
        self.assertEqual(self.group_delta(base_all, snap, "statusClasses", "5xx"), 1,
                         "rejected 3rd request counts as 5xx")
        self.assertEqual(delta.get("target.requests"), 3, "2 slow + 1 successful /ok reach target; rejected one does not")
        self.assertEqual(delta.get("errors", 0), 0, "CONCURRENCY_LIMIT is not a failure-category error")
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        # Final contract R-79 AC-79.2 (SE t78 R-02 / PM 2026-12-21 note): gaugePeaks.requests.inFlight is the
        # metrics-layer "admitted but not terminal" observation and MAY exceed maxConcurrentRequests because a
        # CONCURRENCY_LIMIT-rejected request is briefly admitted before try_acquire fails.  The real limit is
        # verified by: only 2 target /slow hits, target never received the rejected 3rd request, live gauge
        # before rejection was 2, and the target-side peak was 2.
        self.assertEqual(seen_gauge, 2, f"live requests.inFlight while two slow requests were in flight: {seen_gauge}")
        self.assertEqual(seen_target_peak, 2,
                         f"target-side in-flight peak must be exactly 2; saw {seen_target_peak} (requests peak snapshot={snap['gaugePeaks']!r})")
        self.assertGreaterEqual(int(snap["gaugePeaks"].get("requests.inFlight", 0)), 2,
                                f"requests gauge peak should be at least 2: {snap['gaugePeaks']!r}")
        self.assertGreaterEqual(int(seen_peak), 2)
        self.assertTrue(client_a.is_running() and client_b.is_running())

    def test_long_sse_holds_slot_until_end_then_releases(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, maxConcurrentRequests=1)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="e14-sse", insecure=True, expect_count=1)
        base = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(base["totals"])

        stream = self.open_stream(inst, "GET", "/sse?events=6&gapMs=250&id=e14-sse", timeout=10.0)
        try:
            stream.read_head(timeout=3.0)
            self.assertEqual(stream.status, 200)
            stream.read_until(lambda b: b"data: 00\n\n" in b, timeout=2.0)
            rejected = self.proxy(inst, "GET", "/ok", timeout=3.0)
            self.assert_proxy_error(rejected, 503, "CONCURRENCY_LIMIT")
            self.assertEqual(target.stats()["hits"].get("/ok", 0), 0, "request rejected while SSE holds the only slot")
            body = stream.read_to_end(timeout=8.0)
        finally:
            stream.close()
        self.assertEqual(body, sse_bytes(6), "SSE stream bytes changed while holding the concurrency slot")
        after = self.proxy(inst, "GET", "/ok", timeout=8.0)
        self.assertStatus(after, 200, "slot must be released after SSE ends")
        self.assertEqual(after.body, b"0123456789")
        expected = {"http.requests": 3, "requests.completed": 2, "requests.failed": 1, "sse.streams.completed": 1}
        snap = self.wait_totals(api, base_totals, expected, instance_id=iid, timeout=12.0, what="SSE slot release metrics")
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.assertEqual(snap["gaugePeaks"].get("requests.inFlight"), 1, "SSE must hold exactly one slot")
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("target.requests"), 2, "SSE + /ok reach target; rejected request does not")


@runner.tag("proxy", "p0")
class TestE15NoClient503(S.ProxyCase):
    """TC-E15 (R-80): running with zero clients -> fast 503 NO_CLIENT_CONNECTED; no target contact; counters exact."""

    TC_ID = "TC-E15"
    REQUIREMENTS = ("R-80",)

    def test_no_client_get_and_post_fast_503_with_metrics_and_late_client_recovery(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
        self.enable_fast_metrics(api, 1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        t0 = time.monotonic()
        r_get = self.proxy(inst, "GET", "/ok", timeout=4.0)
        get_elapsed = time.monotonic() - t0
        self.assert_proxy_error(r_get, 503, "NO_CLIENT_CONNECTED")
        self.assertLessEqual(get_elapsed, 2.0, f"no-client GET 503 took {get_elapsed:.2f}s")
        t0 = time.monotonic()
        r_post = self.proxy(inst, "POST", "/echo", body=b"payload-not-forwarded", timeout=4.0)
        post_elapsed = time.monotonic() - t0
        self.assert_proxy_error(r_post, 503, "NO_CLIENT_CONNECTED")
        self.assertLessEqual(post_elapsed, 2.0, f"no-client POST 503 took {post_elapsed:.2f}s")
        self.assertEqual(target.stats()["totalRequests"], 0, "no-client requests must never reach the target")
        self.assertEqual(target.stats()["connections"], 0)
        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running")
        self.assertEqual(current["status"]["connectedClients"], 0)

        client = self.connect_client(api, inst, client_id="e15-late", insecure=True, expect_count=1)
        ok = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(ok, 200, "request after a client finally connects")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(target.stats()["hits"].get("/ok"), 1, "old 503 /ok must not be replayed to the new client")
        self.assertEqual(target.stats()["hits"].get("/echo", 0), 0, "old 503 POST /echo must not be replayed")
        self.assertEqual(target.stats()["totalRequests"], 1)
        self.assertTrue(client.is_running())

        expected = {"http.requests": 3, "requests.completed": 1, "requests.failed": 2, "target.requests": 1}
        snap = self.wait_totals(api, base_totals, expected, instance_id=iid, timeout=12.0, what="no-client ledger")
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(self.group_delta(baseline, snap, "statusClasses", "2xx"), 1)
        self.assertEqual(self.group_delta(baseline, snap, "statusClasses", "5xx"), 2)
        self.assertEqual(delta.get("http.blocked", 0), 0)
        self.assertEqual(delta.get("errors", 0), 0, "NO_CLIENT_CONNECTED is not a failure-category error")
        self.assertEqual(delta.get("target.requestBytes", 0), 0, "rejected POST body must not reach the target")
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        # Listener liveness probes are done after the counter assertions: a raw TLS handshake/close on the
        # tunnel port without CLIENT_HELLO is a transport error of the probe itself and may legitimately be
        # counted in tunnel.* error categories, which must not be confused with NO_CLIENT_CONNECTED accounting.
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0), "proxyPort must stay listening")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", tp, timeout=2.0), "tunnelPort must stay listening")


@runner.tag("proxy", "p0")
class TestE16PostDispatchDisconnect(S.ProxyCase):
    """TC-E16 (R-81): client death after dispatch => 502/stream termination, exactly-once, never re-dispatched."""

    TC_ID = "TC-E16"
    REQUIREMENTS = ("R-81",)

    @staticmethod
    def _relay_delta(stats: dict, base: dict) -> int:
        return int(stats.get("s2c_bytes", 0)) - int(base.get("s2c_bytes", 0))

    def test_kill_assigned_client_after_hang_dispatch_returns_502_once_without_replay(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client_a = self.connect_client(api, inst, client_id="e16-a", via_relay=True, insecure=True, expect_count=1)
        client_b = self.connect_client(api, inst, client_id="e16-b", via_relay=True, insecure=True, expect_count=2)
        base_all = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(base_all["totals"])
        base_a = client_a.relay.stats()
        base_b = client_b.relay.stats()

        result: dict = {}

        def hang_call():
            t0 = time.monotonic()
            try:
                result["resp"] = self.proxy(inst, "GET", "/hang?gate=e16&maxWaitMs=20000", timeout=9.0)
                result["error"] = None
            except Exception as exc:  # noqa: BLE001
                result["error"] = exc
            result["started"] = t0

        worker = threading.Thread(target=hang_call, daemon=True)
        worker.start()
        try:
            self.wait_target_requests(target, "/hang", 1, timeout=5.0)
            # Determine which client's relay actually carried the REQUEST.
            owner = None
            owner_name = None
            deadline = time.monotonic() + 3.0
            while time.monotonic() < deadline:
                da = self._relay_delta(client_a.relay.stats(), base_a)
                db = self._relay_delta(client_b.relay.stats(), base_b)
                if da > 0 or db > 0:
                    if da > 0 and db > 0:
                        # Multiple chunks forwarded before we sampled; pick the larger trail as the dispatched owner.
                        owner, owner_name = (client_a, "A") if da >= db else (client_b, "B")
                    else:
                        owner, owner_name = (client_a, "A") if da > 0 else (client_b, "B")
                    break
                time.sleep(0.02)
            self.assertIsNotNone(owner, "neither relay observed the dispatched REQUEST frame")
            other = client_b if owner is client_a else client_a
            other_base = base_b if owner is client_a else base_a
            other_before_kill = other.relay.stats()
            killed_at = time.monotonic()
            owner.kill()

            worker.join(timeout=8.0)
            self.assertFalse(worker.is_alive(), "downstream request did not resolve after its client was killed")
            self.assertIsNone(result.get("error"), f"expected HTTP 502 BAD_GATEWAY, got connection error: {result.get('error')!r}")
            resp = result["resp"]
            self.assert_proxy_error(resp, 502, "BAD_GATEWAY")
            reply_elapsed = time.monotonic() - killed_at
            self.assertLessEqual(reply_elapsed, 5.0, f"502 after client death took {reply_elapsed:.2f}s")
        finally:
            target.release("e16")

        stats = target.stats()
        self.assertEqual(stats["hits"].get("/hang"), 1, "request must not be re-dispatched to the surviving client")
        self.assertEqual(stats["totalRequests"], 1, "target must see the hung request exactly once")
        self.assertEqual(self._relay_delta(other.relay.stats(), other_before_kill), 0,
                         "the surviving client must not receive a retry of the failed request")
        self.wait_connected(api, iid, 1, timeout=3.0)
        self.assertTrue(other.is_running())
        self.assertFalse(owner.is_running())

        # Concurrency slot/in-flight is released; failure recorded as failed request.
        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["requests.failed"] - base_totals["requests.failed"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="post-dispatch disconnect metrics",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 1)
        self.assertEqual(delta.get("requests.failed"), 1)
        self.assertEqual(delta.get("requests.completed", 0), 0)
        self.assertGreaterEqual(snap["gauges"]["requests.inFlight"], 0)
        self.assertEqual(snap["gauges"]["requests.inFlight"], 0)
        self.dump("e16-owner.json", {"ownerRelay": owner_name, "replyElapsed": reply_elapsed, "totalsDelta": delta})

        # Surviving client executes new non-idempotent requests exactly once each.
        seqs = []
        for _ in range(4):
            r = self.proxy(inst, "POST", "/count", body=b"after", timeout=6.0)
            self.assertStatus(r, 200, "new request served by surviving client")
            seqs.append(r.json()["seq"])
        self.assertEqual(sorted(seqs), [1, 2, 3, 4], f"duplicate/missing /count seq: {seqs!r}")
        self.assertEqual(target.stats()["hits"].get("/count"), 4)
        self.assertEqual(target.stats()["hits"].get("/hang"), 1)

    def test_kill_assigned_client_mid_sse_terminates_downstream_with_aborted_metric(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client_a = self.connect_client(api, inst, client_id="e16-sse-a", via_relay=True, insecure=True, expect_count=1)
        client_b = self.connect_client(api, inst, client_id="e16-sse-b", via_relay=True, insecure=True, expect_count=2)
        base_all = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(base_all["totals"])
        base_a = client_a.relay.stats()
        base_b = client_b.relay.stats()

        stream = self.open_stream(inst, "GET", "/sse/infinite?size=1024&intervalMs=20&id=e16-sse", timeout=10.0)
        truncated = False
        owner_name = None
        try:
            stream.read_head(timeout=3.0)
            self.assertEqual(stream.status, 200)
            stream.read_until(lambda b: len(b) >= 1024, timeout=4.0)
            self.wait_target_requests(target, "/sse/infinite", 1, timeout=3.0)
            owner = None
            deadline = time.monotonic() + 3.0
            while time.monotonic() < deadline:
                da = self._relay_delta(client_a.relay.stats(), base_a)
                db = self._relay_delta(client_b.relay.stats(), base_b)
                if da > 0 or db > 0:
                    if da > 0 and db > 0:
                        owner, owner_name = (client_a, "A") if da >= db else (client_b, "B")
                    else:
                        owner, owner_name = (client_a, "A") if da > 0 else (client_b, "B")
                    break
                time.sleep(0.02)
            self.assertIsNotNone(owner, "neither relay observed SSE chunks")
            other = client_b if owner is client_a else client_a
            other_before = other.relay.stats()
            killed_at = time.monotonic()
            owner.kill()
            try:
                stream.read_to_end(timeout=5.0)
            except S.StreamTruncated:
                truncated = True
            stream_elapsed = time.monotonic() - killed_at
        finally:
            stream.close()
        self.assertTrue(truncated, "SSE downstream ended normally/complete after the serving client was killed")
        self.assertLessEqual(stream_elapsed, 5.0, f"SSE stream termination took {stream_elapsed:.2f}s")
        self.assertEqual(self._relay_delta(other.relay.stats(), other_before), 0,
                         "SSE stream must not be retried on the other client")
        self.assertEqual(target.stats()["hits"].get("/sse/infinite"), 1, "SSE target request must not be duplicated")
        self.wait_connected(api, iid, 1, timeout=3.0)
        self.assertTrue(other.is_running())
        snap = self.wait_snapshot(
            api,
            lambda s: (s["totals"]["sse.streams.aborted"] - base_totals["sse.streams.aborted"] >= 1
                       and s["gauges"]["requests.inFlight"] == 0),
            instance_id=iid, timeout=12.0, what="mid-SSE client kill metrics",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("sse.streams.started"), 1)
        self.assertEqual(delta.get("sse.streams.aborted"), 1)
        self.assertEqual(delta.get("sse.streams.completed", 0), 0)
        self.assertEqual(delta.get("requests.failed"), 1)
        self.assertEqual(delta.get("requests.completed", 0), 0)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=6.0), 200, "surviving client serves after SSE kill")
        self.dump("e16-sse-owner.json", {"ownerRelay": owner_name, "streamElapsed": stream_elapsed, "totalsDelta": delta})

    def test_kill_one_client_other_inflight_slow_request_still_succeeds(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client_a = self.connect_client(api, inst, client_id="e16-slow-a", via_relay=True, insecure=True, expect_count=1)
        client_b = self.connect_client(api, inst, client_id="e16-slow-b", via_relay=True, insecure=True, expect_count=2)
        base_a = client_a.relay.stats()
        base_b = client_b.relay.stats()

        def slow(ident: str):
            try:
                r = self.proxy(inst, "GET", f"/slow?ms=1500&id={ident}", timeout=9.0)
                return ("resp", r)
            except Exception as exc:  # noqa: BLE001
                return ("error", exc)

        with ThreadPoolExecutor(max_workers=2) as pool:
            f0 = pool.submit(slow, "s0")
            f1 = pool.submit(slow, "s1")
            self.wait_target_requests(target, "/slow", 2, timeout=4.0)
            # Round-robin over two clients should have given one slow request to each relay.
            ok, _ = harness.poll_until(
                lambda: self._relay_delta(client_a.relay.stats(), base_a) > 0
                and self._relay_delta(client_b.relay.stats(), base_b) > 0,
                timeout=2.0, interval=0.02,
            )
            self.assertTrue(ok, "two concurrent requests were not spread across both clients")
            client_a.kill()
            results = [f0.result(timeout=8.0), f1.result(timeout=8.0)]
        self.wait_connected(api, iid, 1, timeout=2.5)
        self.assertTrue(client_b.is_running())

        successes = []
        failures = []
        for kind, payload in results:
            if kind == "resp":
                if payload.status == 200:
                    successes.append(payload.body)
                else:
                    failures.append(payload)
            else:
                failures.append(payload)
        self.assertEqual(len(successes), 1, f"exactly one in-flight request (on the survivor) must succeed: {results!r}")
        self.assertIn(successes[0], (b"slow:s0", b"slow:s1"), "successful response body does not match either request")
        self.assertEqual(len(failures), 1, f"the killed client's in-flight request must fail: {results!r}")
        failed = failures[0]
        if isinstance(failed, http_raw.HttpResponse):
            self.assert_proxy_error(failed, 502, "BAD_GATEWAY")
        else:
            self.fail(f"expected 502 BAD_GATEWAY for the killed client's in-flight request, got {failed!r}")
        self.assertEqual(target.stats()["hits"].get("/slow"), 2, "in-flight slow requests must not be replayed")
        # Survivor continues serving new requests.
        after = self.proxy(inst, "GET", "/slow?ms=100&id=after", timeout=6.0)
        self.assertStatus(after, 200)
        self.assertEqual(after.body, b"slow:after")
        self.assertEqual(target.stats()["hits"].get("/slow"), 3)


if __name__ == "__main__":
    unittest.main(verbosity=2)
