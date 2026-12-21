"""TC-D06/D07: single-tunnel multiplexing and zstd compression semantics.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-57 (multiplexing),
R-58 (connection-level zstd level/window, in-flight SSE safety, flush latency).
"""
from __future__ import annotations

import hashlib
import json
import re
import socket
import sys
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
import probes  # noqa: E402
import runner  # noqa: E402


def make_compress_origin(payload: bytes):
    """Scripted origin: POST /hash -> {len,sha256}; GET /big -> compressible payload bytes."""

    def handler(conn: socket.socket, req: dict) -> None:
        target = req.get("target", "/")
        if target.startswith("/big"):
            head = (
                f"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {len(payload)}\r\n"
                "Connection: close\r\n\r\n"
            ).encode("latin-1")
            conn.sendall(head)
            if req.get("method") != "HEAD":
                conn.sendall(payload)
            return
        if target.startswith("/hash"):
            body = req.get("body", b"")
            data = json.dumps({"len": len(body), "sha256": S.sha256_hex(body), "headHex": body[:16].hex(),
                               "tailHex": body[-16:].hex() if body else ""}, separators=(",", ":")).encode("utf-8")
            conn.sendall(
                b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
                + str(len(data)).encode("ascii") + b"\r\nConnection: close\r\n\r\n" + data
            )
            return
        body = b'{"error":"not_found"}'
        conn.sendall(b"HTTP/1.1 404 Not Found\r\nContent-Type: application/json\r\nContent-Length: "
                     + str(len(body)).encode("ascii") + b"\r\nConnection: close\r\n\r\n" + body)

    return handler


def start_compress_origin(case: S.ProxyCase, payload: bytes) -> S.RawScriptServer:
    origin = S.RawScriptServer(make_compress_origin(payload), name="compress-origin").start()
    case.add_cleanup_obj(origin)
    return origin


@runner.tag("proxy", "p0")
class TestD06Multiplex(S.ProxyCase):
    """TC-D06 (R-57): 30 concurrent responses over ONE tunnel (out-of-order allowed) and mixed SSE."""

    TC_ID = "TC-D06"
    REQUIREMENTS = ("R-57",)

    def test_thirty_concurrent_slow_requests_share_one_tunnel_without_mixups(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.connect_client(api, inst, client_id="d06-one", insecure=True, expect_count=1)

        def call(i: int):
            delay_ms = (30 - i) * 20  # i=0 -> 600ms, i=29 -> 20ms: responses should overtake each other.
            reply = self.proxy(inst, "GET", f"/slow?ms={delay_ms}&id={i}", timeout=20.0)
            return i, reply

        started = time.monotonic()
        with ThreadPoolExecutor(max_workers=30) as pool:
            results = list(pool.map(call, range(30)))
        elapsed = time.monotonic() - started
        for i, reply in results:
            self.assertStatus(reply, 200, f"slow request id={i}")
            self.assertEqual(reply.body, f"slow:{i}".encode("utf-8"),
                             f"response body mixed up for id={i}: {reply.body!r}")
        # Sum of delays is 9.3s if served serially; true multiplexing finishes far sooner.
        self.assertLess(elapsed, 6.0, f"30 requests were not multiplexed over the single tunnel (took {elapsed:.2f}s)")
        stats = target.stats()
        self.assertEqual(stats["hits"].get("/slow"), 30, f"target should see each request once: {stats['hits']!r}")
        self.assertEqual(stats["totalRequests"], 30)
        raw_targets = [r["rawTarget"] for r in stats["requests"]]
        self.assertEqual(len(raw_targets), 30)
        self.assertEqual(len(set(raw_targets)), 30, "duplicate dispatch detected")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)

    def test_ten_normal_requests_and_two_sse_streams_interleaved_on_one_tunnel(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.connect_client(api, inst, client_id="d06-mixed", insecure=True, expect_count=1)

        expected_sse = b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(5))

        def normal(j: int):
            reply = self.proxy(inst, "GET", f"/slow?ms=40&id=n{j}", timeout=15.0)
            return ("normal", j, reply)

        def sse(name: str):
            reply = self.proxy(inst, "GET", f"/sse?events=5&gapMs=40&id=sse{name}", timeout=15.0)
            return ("sse", name, reply)

        with ThreadPoolExecutor(max_workers=12) as pool:
            futures = [pool.submit(normal, j) for j in range(10)]
            futures += [pool.submit(sse, name) for name in ("A", "B")]
            results = [f.result(timeout=20.0) for f in futures]

        for kind, ident, reply in results:
            self.assertStatus(reply, 200, f"{kind} {ident}")
            if kind == "normal":
                self.assertEqual(reply.body, f"slow:n{ident}".encode("ascii"), f"normal request {ident} mixed up")
            else:
                self.assertEqual(reply.body, expected_sse,
                                 f"SSE stream {ident} bytes/order mismatch: {reply.body!r}")
        stats = target.stats()
        self.assertEqual(stats["hits"].get("/slow"), 10)
        self.assertEqual(stats["hits"].get("/sse"), 2)
        self.assertEqual(stats["totalRequests"], 12, "each request must reach the target exactly once")
        for name in ("A", "B"):
            emits = [e for e in stats["emits"] if e["id"] == f"sse{name}" and e["route"] == "/sse"]
            self.assertEqual([e["event"] for e in emits], [0, 1, 2, 3, 4],
                             f"SSE {name} target emits were not its own ordered events: {emits!r}")
            self.assertEqual(sum(e["bytes"] for e in emits), len(expected_sse))
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")


@runner.tag("proxy", "p1")
class TestD07Compression(S.ProxyCase):
    """TC-D07 (R-58): zstd level 1/12/22, connection-level negotiation, SSE safety and flush latency."""

    TC_ID = "TC-D07"
    REQUIREMENTS = ("R-58",)

    SMALL_TEXT = S.compressible_bytes(1 << 20)  # 1 MiB highly compressible, deterministic

    def test_default_level_12_upload_and_download_compress_with_metrics(self):
        origin = start_compress_origin(self, self.SMALL_TEXT)
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, origin, start=True)  # default compressionLevel=12
        iid = inst["id"]
        self.assertEqual(inst["compressionLevel"], 12)
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="d07-l12", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])
        self.assertEqual(baseline["tunnel"]["compressionLevel"], 12)
        self.assertEqual(baseline["tunnel"]["window"], "512KB")
        for key in ("packetsOutByType", "packetsInByType"):
            self.assertGreaterEqual(len(baseline["tunnel"][key]), 9, f"tunnel.{key} must expose all 9 frame types")

        # Upload 1 MiB of compressible text through the client-forwarded REQUEST frame.
        upload = self.proxy(inst, "POST", "/hash", body=self.SMALL_TEXT, timeout=30.0)
        self.assertStatus(upload, 200, "1 MiB compressible upload")
        data = upload.json()
        self.assertEqual(data["len"], len(self.SMALL_TEXT))
        self.assertEqual(data["sha256"], S.sha256_hex(self.SMALL_TEXT), "upload corrupted by compression round-trip")

        snap = self.wait_snapshot(
            api,
            lambda s: (metrics_oracle.numeric_delta(base_totals, s["totals"]).get("http.requests", 0) >= 1
                       and s["totals"]["tunnel.payloadOut"] > base_totals["tunnel.payloadOut"]),
            instance_id=iid, timeout=12.0, what="upload metrics aggregation",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap["totals"])
        self.assertEqual(delta.get("http.requests"), 1)
        self.assertEqual(delta.get("requests.completed"), 1)
        self.assertEqual(delta.get("target.requests"), 1)
        self.assertEqual(delta.get("target.requestBytes"), len(self.SMALL_TEXT))
        self.assertEqual(delta.get("http.requestBytes"), len(self.SMALL_TEXT))
        self.assertGreaterEqual(delta.get("tunnel.payloadOut", 0), len(self.SMALL_TEXT), "REQUEST payload must include body")
        self.assertGreater(delta.get("tunnel.bytesOut", 0), 0)
        self.assertLess(delta.get("tunnel.bytesOut"), delta.get("tunnel.payloadOut"),
                        f"1 MiB compressible REQUEST should shrink on the wire: {delta!r}")
        self.assertEqual(snap["tunnel"]["compressionLevel"], 12)
        self.assertEqual(snap["tunnel"]["window"], "512KB")
        self.assertGreaterEqual(snap["tunnel"]["packetsOutByType"]["REQUEST"],
                                baseline["tunnel"]["packetsOutByType"]["REQUEST"] + 1,
                                "one REQUEST frame per proxied request")
        self.assertGreaterEqual(snap["tunnel"]["packetsInByType"]["RESPONSE"],
                                baseline["tunnel"]["packetsInByType"]["RESPONSE"] + 1,
                                "at least one RESPONSE frame for the buffered upload reply")

        # Download 1 MiB compressible response and compare bytes + inbound compression metrics.
        base2 = harness.quiesce(api, timeout=20.0, interval=0.15)
        base2_totals = dict(base2["totals"])
        download = self.proxy(inst, "GET", "/big", timeout=30.0)
        self.assertStatus(download, 200, "1 MiB compressible download")
        self.assertEqual(download.body, self.SMALL_TEXT, "download bytes corrupted by compression round-trip")
        snap2 = self.wait_snapshot(
            api,
            lambda s: (metrics_oracle.numeric_delta(base2_totals, s["totals"]).get("http.requests", 0) >= 1
                       and s["totals"]["tunnel.payloadIn"] > base2_totals["tunnel.payloadIn"]),
            instance_id=iid, timeout=12.0, what="download metrics aggregation",
        )
        delta2 = metrics_oracle.numeric_delta(base2_totals, snap2["totals"])
        self.assertEqual(delta2.get("http.requests"), 1)
        self.assertEqual(delta2.get("requests.completed"), 1)
        self.assertEqual(delta2.get("http.responseBytes"), len(self.SMALL_TEXT))
        self.assertEqual(delta2.get("target.requests"), 1)
        self.assertEqual(delta2.get("target.responseBytes"), len(self.SMALL_TEXT))
        self.assertGreaterEqual(delta2.get("tunnel.payloadIn", 0), len(self.SMALL_TEXT))
        self.assertGreater(delta2.get("tunnel.bytesIn", 0), 0)
        self.assertLess(delta2.get("tunnel.bytesIn"), delta2.get("tunnel.payloadIn"),
                        f"1 MiB compressible RESPONSE should shrink on the wire: {delta2!r}")
        self.assertGreaterEqual(snap2["tunnel"]["packetsOutByType"]["REQUEST"],
                                base2["tunnel"]["packetsOutByType"]["REQUEST"] + 1)
        self.assertGreaterEqual(snap2["tunnel"]["packetsOutByType"]["WINDOW_UPDATE"],
                                base2["tunnel"]["packetsOutByType"]["WINDOW_UPDATE"] + 1,
                                "WINDOW_UPDATE frames must flow back for the large response")
        self.assertGreaterEqual(snap2["tunnel"]["packetsInByType"]["RESPONSE"],
                                base2["tunnel"]["packetsInByType"]["RESPONSE"] + 2,
                                "1 MiB response must be split into multiple RESPONSE frames")

    def test_levels_1_and_22_roundtrip_identically_and_connection_level_renegotiation(self):
        origin = start_compress_origin(self, self.SMALL_TEXT)
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, origin, start=True, compressionLevel=1)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        self.enable_fast_metrics(api, 1)

        # Level 1 is negotiated on the wire via SERVER_AUTH_OK.
        probe1 = probes.probe_tunnel_auth(tp, token, client_id="d07-l1-probe", timeout=5.0)
        self.assertTrue(probe1.get("ok"), f"auth probe failed: {probe1!r}")
        self.assertEqual(probe1["auth"]["compressionLevel"], 1, "new tunnel must negotiate configured level 1")
        self.wait_connected(api, iid, 0, timeout=2.0)
        client1 = self.connect_client(api, inst, client_id="d07-l1", insecure=True, expect_count=1)
        up1 = self.proxy(inst, "POST", "/hash", body=S.compressible_bytes(1 << 18, b"abcdefghij\n"), timeout=30.0)
        self.assertStatus(up1, 200)
        text_256k = S.compressible_bytes(1 << 18, b"abcdefghij\n")
        self.assertEqual(up1.json()["sha256"], S.sha256_hex(text_256k), "level 1 upload content changed")
        down1 = self.proxy(inst, "GET", "/big", timeout=30.0)
        self.assertStatus(down1, 200)
        self.assertEqual(down1.body, self.SMALL_TEXT, "level 1 download content changed")

        # Patch to 22 while client1 is connected: existing tunnel stays, new connections negotiate 22.
        patched = self.patch_instance(api, iid, {"compressionLevel": 22})
        self.assertEqual(patched["compressionLevel"], 22)
        self.assertTrue(client1.is_running(), "existing client must survive compressionLevel PATCH")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1,
                         "existing tunnel stays online at its connection-level compression level")
        probe22 = probes.probe_tunnel_auth(tp, token, client_id="d07-l22-probe", timeout=5.0)
        self.assertTrue(probe22.get("ok"))
        self.assertEqual(probe22["auth"]["compressionLevel"], 22, "new connection must negotiate level 22")
        # The raw probe closed itself; the original client1 must still be the only online client.
        self.wait_connected(api, iid, 1, timeout=5.0)

        snap = self.wait_snapshot(
            api, lambda s: s["tunnel"]["compressionLevel"] == 22 and s["tunnel"]["window"] == "4MB",
            timeout=5.0, what="snapshot reflects PATCHed compressionLevel 22 / window 4MB",
        )
        self.assertEqual(snap["tunnel"]["compressionLevel"], 22)
        self.assertEqual(snap["tunnel"]["window"], "4MB")

        client2 = self.connect_client(api, inst, client_id="d07-l22", insecure=True, expect_count=2)
        base = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(base["totals"])
        down22 = self.proxy(inst, "GET", "/big", timeout=30.0)
        self.assertStatus(down22, 200, "level 22 download")
        self.assertEqual(down22.body, self.SMALL_TEXT, "level 22 download content changed")
        snap_in = self.wait_snapshot(
            api,
            lambda s: s["totals"]["http.requests"] > base_totals["http.requests"]
            and s["totals"]["tunnel.payloadIn"] > base_totals["tunnel.payloadIn"],
            instance_id=iid, timeout=12.0, what="level 22 download metrics",
        )
        delta = metrics_oracle.numeric_delta(base_totals, snap_in["totals"])
        self.assertEqual(delta.get("http.responseBytes"), len(self.SMALL_TEXT))
        self.assertGreater(delta.get("tunnel.bytesIn", 0), 0)
        self.assertLess(delta.get("tunnel.bytesIn"), delta.get("tunnel.payloadIn"),
                        f"level 22 compressible response must shrink on the wire: {delta!r}")
        self.assertTrue(client1.is_running() and client2.is_running())

        # High-compression upload still arrives byte-identical.
        up22 = self.proxy(inst, "POST", "/hash", body=S.compressible_bytes(1 << 19, b"0123456789abcdef\n"), timeout=30.0)
        self.assertStatus(up22, 200)
        expected_512k = S.compressible_bytes(1 << 19, b"0123456789abcdef\n")
        self.assertEqual(up22.json()["sha256"], S.sha256_hex(expected_512k))

    def test_inflight_sse_survives_compression_patch_and_new_connection_uses_new_level(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, compressionLevel=12)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        self.enable_fast_metrics(api, 1)
        client1 = self.connect_client(api, inst, client_id="d07-sse-old", insecure=True, expect_count=1)
        expected = b"".join(f"data: {i:02d}\n\n".encode("ascii") for i in range(8))

        stream = self.open_stream(inst, "GET", "/sse?events=8&gapMs=120&id=comp-patch", timeout=15.0)
        try:
            stream.read_head(timeout=5.0)
            self.assertEqual(stream.status, 200)
            self.assertIn("text/event-stream", (stream.header("content-type") or "").lower())
            first_at = stream.read_until(lambda b: b"data: 00\n\n" in b, timeout=3.0)
            self.assertGreater(first_at, 0)

            patched = self.patch_instance(api, iid, {"compressionLevel": 3})
            self.assertEqual(patched["compressionLevel"], 3)
            body = stream.read_to_end(timeout=15.0)
        finally:
            stream.close()
        self.assertEqual(body, expected, "in-flight SSE bytes/order changed across compressionLevel PATCH")
        self.assertTrue(client1.is_running(), "existing tunnel must not be closed by hot compressionLevel PATCH")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)

        probe_new = probes.probe_tunnel_auth(tp, token, client_id="d07-level3-probe", timeout=5.0)
        self.assertTrue(probe_new.get("ok"))
        self.assertEqual(probe_new["auth"]["compressionLevel"], 3, "new tunnel must negotiate PATCHed level 3")
        self.wait_connected(api, iid, 1, timeout=3.0)
        client2 = self.connect_client(api, inst, client_id="d07-sse-new", insecure=True, expect_count=2)
        snap = self.wait_snapshot(api, lambda s: s["tunnel"]["compressionLevel"] == 3, timeout=5.0,
                                  what="snapshot tunnel.compressionLevel == 3")
        self.assertEqual(snap["tunnel"]["window"], "512KB")
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200, "request after level change")
        self.assertTrue(client1.is_running() and client2.is_running())

    def test_sse_first_event_latency_not_batched_by_compression(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)  # default level 12
        self.connect_client(api, inst, client_id="d07-lat", insecure=True, expect_count=1)
        stream = self.open_stream(inst, "GET", "/sse?events=2&gapMs=2000&id=lat-d07", timeout=10.0)
        try:
            stream.read_head(timeout=5.0)
            arrival_ns = stream.read_until(lambda b: b"data: 00\n\n" in b, timeout=3.0)
            emits = [e for e in target.emits() if e["id"] == "lat-d07" and e["event"] == 0]
            self.assertTrue(emits, f"target did not record emit for event 0: {target.emits()[:5]!r}")
            delay_ms = (arrival_ns - int(emits[0]["tsNs"])) / 1_000_000.0
            self.assertLessEqual(delay_ms, 1000.0,
                                 f"zstd/Sse chunk was batched: downstream received event 1 {delay_ms:.1f}ms after target emit")
            self.assertGreater(delay_ms, -50.0, f"arrival timestamp before target emit? {delay_ms:.1f}ms")
            body = stream.read_to_end(timeout=8.0)
        finally:
            stream.close()
        self.assertEqual(body, b"data: 00\n\ndata: 01\n\n")


if __name__ == "__main__":
    unittest.main(verbosity=2)
