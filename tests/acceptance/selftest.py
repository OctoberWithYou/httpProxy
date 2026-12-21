"""Offline self-test for the TSE/QA test infrastructure (no product binaries required).

Run from the repository root::

    python tests/acceptance/selftest.py

It exercises the stdlib harness, mock target, TCP relay, PKI generator, HPX3
probe encoders, secret scan, metrics oracle, runner tag filter, matrix checker,
summarizer, origin guard, Docker degradation path and orchestration dry-run.
It never starts httpx-server/httpx-client and never marks product requirements
as passed.
"""
from __future__ import annotations

import contextlib
import io
import json
import os
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

_COMMON = Path(__file__).resolve().parent.parent / "common"
_FIXTURES = Path(__file__).resolve().parent.parent / "fixtures"
_ACCEPTANCE = Path(__file__).resolve().parent
for _p in (str(_COMMON), str(_FIXTURES), str(_ACCEPTANCE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import check_matrix  # noqa: E402
import config as config_mod  # noqa: E402
import docker_env  # noqa: E402
import docker_e2e  # noqa: E402
import harness  # noqa: E402
import http_raw  # noqa: E402
import metrics_oracle  # noqa: E402
import origin_guard  # noqa: E402
import pki  # noqa: E402
import probes  # noqa: E402
import quality_scan  # noqa: E402
import runner  # noqa: E402
import run_profile  # noqa: E402
import secret_scan  # noqa: E402
import summarize  # noqa: E402
from mock_target import MockTarget  # noqa: E402
from tcp_relay import TcpRelay  # noqa: E402


def _quiet_call(func, argv) -> int:
    with contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
        return int(func(argv))


class ConfigAndPortsTest(unittest.TestCase):
    def test_paths(self) -> None:
        cfg = config_mod.load_config(run_id="selftest-paths")
        self.assertEqual(cfg.new_root.name, "new")
        self.assertTrue(cfg.common_dir.is_dir())
        self.assertTrue(cfg.fixtures_dir.is_dir())
        self.assertTrue(cfg.acceptance_dir.is_dir())
        self.assertTrue(cfg.requirements_md.is_file())
        self.assertTrue(cfg.test_plan_md.is_file())
        self.assertTrue(str(cfg.server_bin).endswith("httpx-server.exe"))
        self.assertEqual(cfg.run_id, "selftest-paths")

    def test_ports_and_polling(self) -> None:
        p1, p2 = harness.lease_port(), harness.lease_port()
        self.assertNotEqual(p1, p2)
        alloc = harness.PortAllocator()
        q1, q2 = alloc.lease(), alloc.lease()
        self.assertNotEqual(q1, q2)
        # dual-stack lease must be bindable on both families
        d = alloc.lease(dual=True)
        self.assertGreater(d, 1024)
        start = time.monotonic()
        ok, last = harness.poll_until(lambda: None, timeout=0.15, interval=0.02)
        self.assertFalse(ok)
        self.assertGreaterEqual(time.monotonic() - start, 0.1)
        with self.assertRaises(harness.WaitTimeout):
            harness.wait_until(lambda: False, timeout=0.1, what="never")
        # Windows loopback refuses only after the SYN retransmission (~2s): allow 4s.
        self.assertTrue(harness.tcp_refused("127.0.0.1", q1, timeout=4.0))

    def test_atomic_files_and_bans(self) -> None:
        with tempfile.TemporaryDirectory(prefix="httpx-selftest-") as tmp:
            path = Path(tmp) / "bans.json"
            harness.write_bans_atomic(path, [
                {"ip": "::1", "failedCount": 3, "permanent": False, "bannedUntil": None},
                {"ip": "127.0.0.1", "failedCount": 1, "permanent": False, "bannedUntil": None},
            ])
            data = harness.read_json(path)
            self.assertEqual(data["version"], 1)
            self.assertEqual([r["ip"] for r in data["records"]], ["127.0.0.1", "::1"])
            self.assertRegex(data["updatedAt"], r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$")


class MockTargetHttpTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.target = MockTarget(tls=True, name="selftest-target").start()

    @classmethod
    def tearDownClass(cls) -> None:
        cls.target.stop()

    def setUp(self) -> None:
        self.target.reset()

    def test_basic_endpoints(self) -> None:
        t = self.target
        r = http_raw.http_get(t.port, "/ok")
        self.assertEqual((r.status, r.body, r.header("X-Target")), (200, b"0123456789", "ok"))
        self.assertEqual(len(http_raw.http_get(t.port, "/a").body), 100)
        self.assertEqual(len(http_raw.http_request(t.port, "POST", "/b", body=b"x" * 50).body), 20)
        self.assertEqual(http_raw.http_get(t.port, "/json").json(), {"ok": True, "json": True})
        self.assertEqual(http_raw.http_get(t.port, "/204").status, 204)
        self.assertEqual(http_raw.http_get(t.port, "/204").body, b"")
        self.assertEqual(http_raw.http_get(t.port, "/304").status, 304)
        self.assertEqual(http_raw.http_get(t.port, "/empty200").body, b"")
        self.assertEqual(http_raw.http_get(t.port, "/missing").status, 404)
        self.assertEqual(http_raw.http_get(t.port, "/bytes?n=128&seed=9").body,
                         __import__("random").Random(9).randbytes(128))

    def test_echo_raw_target_headers_chunked(self) -> None:
        raw = (b"POST /echo%2F1//a/../b?x=%20&x=2&y= HTTP/1.1\r\nHost: evil.example\r\nX-Multi: 1\r\n"
               b"X-Multi: 2\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n3\r\n123\r\n0\r\n\r\n")
        reply = http_raw.raw_tcp_exchange("127.0.0.1", self.target.port, raw, recv_timeout=1.5)
        head, _, body = reply.partition(b"\r\n\r\n")
        self.assertTrue(head.startswith(b"HTTP/1.1 200"))
        data = json.loads(body.decode("utf-8"))
        self.assertEqual(data["method"], "POST")
        self.assertEqual(data["rawTarget"], "/echo%2F1//a/../b?x=%20&x=2&y=")
        self.assertEqual(data["host"], "evil.example")
        self.assertEqual(data["bodySha256"], __import__("hashlib").sha256(b"hello123").hexdigest())
        self.assertEqual([v for k, v in data["headers"] if k.lower() == "x-multi"], ["1", "2"])
        self.assertEqual(self.target.hits().get("/echo"), 1)

    def test_body_hash_gzip_and_misc(self) -> None:
        t = self.target
        body = bytes(range(256)) * 16
        r = http_raw.http_request(t.port, "POST", "/hash", body=body)
        self.assertEqual(r.json()["sha256"], __import__("hashlib").sha256(body).hexdigest())
        gz = http_raw.http_get(t.port, "/gzip")
        self.assertEqual(gz.header("Content-Encoding"), "gzip")
        self.assertEqual(__import__("gzip").decompress(gz.body), b"httpx-gzip-payload-" * 64)
        self.assertEqual(http_raw.http_get(t.port, "/br").header("Content-Encoding"), "br")
        self.assertEqual(http_raw.http_get(t.port, "/deflate").header("Content-Encoding"), "deflate")
        r = http_raw.http_get(t.port, "/redirect")
        self.assertEqual((r.status, r.header("Location")), (302, "/redirected"))
        cookies = http_raw.http_get(t.port, "/cookies")
        self.assertEqual(cookies.set_cookie, ["a=1; Path=/", "b=2; Path=/"])
        hop = http_raw.http_get(t.port, "/hop")
        self.assertEqual(hop.header("X-Keep"), "keep")
        self.assertEqual(hop.header("X-Remove"), "1")
        s = http_raw.http_get(t.port, "/status/503?body=custom")
        self.assertEqual((s.status, s.body), (503, b"custom"))
        r = http_raw.http_get(t.port, "/slow?ms=40&id=abc")
        self.assertEqual(r.body, b"slow:abc")
        self.assertGreaterEqual(r.elapsed_ms, 30)
        c1 = http_raw.http_request(t.port, "POST", "/count", body=b"a").json()["seq"]
        c2 = http_raw.http_request(t.port, "POST", "/count", body=b"b").json()["seq"]
        self.assertEqual((c1, c2), (1, 2))
        self.assertEqual(http_raw.http_get(t.port, "/echo").json()["method"], "GET")

    def test_sse_and_control_api(self) -> None:
        t = self.target
        r = http_raw.http_get(t.port, "/sse?events=3&gapMs=20&id=s1")
        self.assertEqual(r.status, 200)
        self.assertIn("text/event-stream", r.header("Content-Type"))
        self.assertEqual(r.body, b"data: 00\n\ndata: 01\n\ndata: 02\n\n")
        self.assertEqual(len(r.body), 30)
        emits = t.emits()
        self.assertEqual([e["event"] for e in emits], [0, 1, 2])
        self.assertEqual([e["bytes"] for e in emits], [10, 10, 10])
        self.assertEqual(emits[0]["id"], "s1")
        r2 = http_raw.http_get(t.port, "/sse/mixedcase?events=1&gapMs=0")
        self.assertEqual(r2.header("Content-Type"), "Text/Event-Stream")
        stats = http_raw.http_get(t.control_port, "/stats").json()
        self.assertEqual(stats["hits"].get("/sse"), 1)
        self.assertGreaterEqual(stats["totalRequests"], 2)
        self.assertEqual(http_raw.http_request(t.control_port, "POST", "/reset").json(), {"ok": True})
        self.assertEqual(self.target.stats()["totalRequests"], 0)

    def test_hang_release_and_abrupt_close(self) -> None:
        t = self.target
        holder: dict = {}
        thread = threading.Thread(target=lambda: holder.update(r=http_raw.http_request(t.port, "GET", "/hang", timeout=5)))
        thread.start()
        time.sleep(0.25)
        self.assertGreaterEqual(t.stats()["active"], 1)
        http_raw.http_request(t.control_port, "POST", "/release?gate=hang")
        thread.join(timeout=3)
        self.assertEqual(holder["r"].status, 200)
        self.assertEqual(holder["r"].body, b"released")
        t.state.reset_gate("hang")
        raw = http_raw.raw_tcp_exchange("127.0.0.1", t.port, b"GET /malformed HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n", recv_timeout=1.0)
        self.assertFalse(raw.startswith(b"HTTP/1.1 200"))
        raw = http_raw.raw_tcp_exchange("127.0.0.1", t.port, b"GET /close-before-headers HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n", recv_timeout=1.0)
        self.assertEqual(raw, b"")

    def test_tls_listener_and_versions(self) -> None:
        t = self.target
        r = http_raw.https_request(t.tls_port, "GET", "/ok", verify=False)
        self.assertEqual((r.status, r.body), (200, b"0123456789"))
        self.assertTrue(http_raw.tls_version_handshake("127.0.0.1", t.tls_port, "1.2"))
        self.assertTrue(http_raw.tls_version_handshake("127.0.0.1", t.tls_port, "1.3"))
        with self.assertRaises((OSError, Exception)):
            http_raw.open_tls_socket("127.0.0.1", t.tls_port, min_tls="1.0", max_tls="1.1", timeout=2.0)
        self.assertEqual(http_raw.plaintext_probe("127.0.0.1", t.tls_port, recv_timeout=0.5), b"")


class PkiTest(unittest.TestCase):
    def test_bundle_and_trust(self) -> None:
        if not pki.pki_available():
            print("SELFTEST_NOTE: cryptography unavailable - PKI-specific checks not exercised")
            return
        with tempfile.TemporaryDirectory(prefix="httpx-pki-selftest-") as tmp:
            b = pki.write_bundle(Path(tmp) / "pki")
            for path in (b.ca_crt, b.ca_key, b.server_crt, b.server_chain, b.server_key, b.target_crt, b.expired_crt, b.corrupted_crt):
                self.assertTrue(Path(path).is_file(), path)
            self.assertFalse(Path(b.missing_key).exists())
            self.assertEqual(len(b.fingerprints["server_good"]), 64)
            chain = Path(b.server_chain).read_text(encoding="ascii")
            self.assertGreaterEqual(chain.count("BEGIN CERTIFICATE"), 2)
            # CA-signed leaf: verify with --tls-ca equivalent (cafile=ca.crt, hostname localhost)
            target = MockTarget(tls=True, tls_certfile=b.server_crt, tls_keyfile=b.server_key).start()
            try:
                ok = http_raw.https_request(target.tls_port, "GET", "/ok", verify=True, cafile=b.ca_crt, server_hostname="localhost")
                self.assertEqual(ok.status, 200)
                der = http_raw.tls_peer_cert_der("127.0.0.1", target.tls_port)
                self.assertEqual(pki.fingerprint_der(der), b.fingerprints["server_good"])
            finally:
                target.stop()
            # hostname-only mismatch: cert SAN only localhost, connect as 127.0.0.1 without SNI override
            local_only = MockTarget(tls=True, tls_certfile=b.server_localhost_only_crt, tls_keyfile=b.server_localhost_only_key).start()
            try:
                with self.assertRaises(Exception):
                    http_raw.https_request(local_only.tls_port, "GET", "/ok", verify=True, cafile=b.ca_crt, server_hostname="127.0.0.1")
            finally:
                local_only.stop()
            # expired leaf must fail chain validation against the same CA
            expired = MockTarget(tls=True, tls_certfile=b.expired_crt, tls_keyfile=b.expired_key).start()
            try:
                with self.assertRaises(Exception):
                    http_raw.https_request(expired.tls_port, "GET", "/ok", verify=True, cafile=b.ca_crt, server_hostname="localhost")
            finally:
                expired.stop()
            # mismatched cert/key must be rejected when loading the TLS listener
            with self.assertRaises(Exception):
                MockTarget(tls=True, tls_certfile=b.mismatch_crt, tls_keyfile=b.mismatch_key).start()


class RelayTest(unittest.TestCase):
    def test_pause_resume_and_stats(self) -> None:
        target = MockTarget(control=False).start()
        relay = TcpRelay("127.0.0.1", target.port).start()
        try:
            reply = http_raw.raw_tcp_exchange("127.0.0.1", relay.port, b"GET /ok HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n", recv_timeout=1.5)
            self.assertIn(b"0123456789", reply)
            st = relay.stats()
            self.assertGreater(st["c2s_bytes"], 0)
            self.assertGreater(st["s2c_bytes"], 0)
            self.assertEqual(st["total_connections"], 1)
            relay.pause()
            holder: dict = {}
            thread = threading.Thread(target=lambda: holder.update(data=http_raw.raw_tcp_exchange(
                "127.0.0.1", relay.port, b"GET /ok HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n", recv_timeout=0.6)))
            thread.start()
            time.sleep(0.1)
            relay.resume()
            thread.join(timeout=3)
            self.assertIn(b"0123456789", holder.get("data", b""))
            self.assertEqual(relay.stats()["total_connections"], 2)
            relay.rst_to_server()
            harness.wait_until(lambda: relay.stats()["active"] == 0, timeout=3.0, what="relay pairs to close")
            self.assertEqual(relay.stats()["active"], 0)
        finally:
            relay.stop()
            target.stop()


class ProbesAndScanTest(unittest.TestCase):
    def test_probe_encoding(self) -> None:
        f = probes.client_hello_frame("a" * 43, "probe-1")
        self.assertEqual(len(f) - 10, len(probes.client_hello_payload("a" * 43, "probe-1")))
        ftype, flags, stream_id, length = probes.parse_frame_header(f[:10])
        self.assertEqual((ftype, flags, stream_id, length), (0x20, 0, 0, len(f) - 10))
        self.assertEqual(probes.frame(0x01, b"", stream_id=1)[:10], bytes([1, 0, 0, 0, 0, 1, 0, 0, 0, 0]))
        self.assertEqual(len(probes.oversized_preauth_header()), 10)
        # synthetic SERVER_AUTH_OK payload round trip
        payload = (b"HPX3" + (3).to_bytes(2, "big") + (77).to_bytes(8, "big") + bytes([0])
                   + probes.bstr("127.0.0.1") + (18080).to_bytes(2, "big") + bytes([22])
                   + (5).to_bytes(4, "big") + (67108864).to_bytes(4, "big") + (10000).to_bytes(4, "big")
                   + (60000).to_bytes(4, "big") + bytes([1]) + (1048576).to_bytes(4, "big") + (65536).to_bytes(4, "big"))
        parsed = probes.parse_auth_ok(payload)
        self.assertEqual(parsed["targetHost"], "127.0.0.1")
        self.assertEqual(parsed["compressionLevel"], 22)
        self.assertEqual(parsed["heartbeatIntervalSeconds"], 5)
        self.assertEqual(parsed["targetTlsInsecure"], True)
        self.assertEqual(parsed["maxChunkBytes"], 65536)
        self.assertIn("HPX2", probes.legacy_hpx2_handshake().decode("latin-1"))
        # optional Node zstd helper
        node = __import__("shutil").which("node")
        if node:
            try:
                blob = probes.encode_post_auth_frames([{"type": 0x02, "flags": 1, "streamId": 1, "payloadHex": "6869"}])
                self.assertTrue(blob.startswith(b"\x28\xb5\x2f\xfd"))
            except probes.ProbeError as exc:
                print(f"SELFTEST_NOTE: hpx3_fixture.mjs not exercised: {exc}")
        else:
            print("SELFTEST_NOTE: node not found - post-auth zstd fixture not exercised")

    def test_secret_scan(self) -> None:
        markers = ["SECRET-AUTH-zz9", "Liang12123"]
        with tempfile.TemporaryDirectory(prefix="httpx-scan-") as tmp:
            root = Path(tmp)
            (root / "clean.txt").write_text("nothing secret here", encoding="utf-8")
            (root / "leak.txt").write_text("Bearer SECRET-AUTH-zz9", encoding="utf-8")
            (root / "utf16.txt").write_bytes("xLiang12123y".encode("utf-16-le"))
            hits = secret_scan.scan_tree(root, markers)
            by_path = {h["path"]: h["markers"] for h in hits}
            self.assertIn("leak.txt", by_path)
            self.assertIn("SECRET-AUTH-zz9", by_path["leak.txt"])
            self.assertIn("utf16.txt", by_path)
            self.assertNotIn("clean.txt", by_path)
            self.assertEqual(secret_scan.scan_tree(root, markers, exclude={"leak.txt"})[0]["path"], "utf16.txt")
            self.assertEqual(_quiet_call(secret_scan.main, ["--marker", "SECRET-AUTH-zz9", "--path", str(root)]), 1)
            self.assertEqual(_quiet_call(secret_scan.main, ["--marker", "ABSENT-MARKER", "--path", str(root)]), 0)

    def test_metrics_oracle(self) -> None:
        before = {"http.requests": 10, "requests.completed": 9, "unchanged": 4}
        after = {"http.requests": 11, "requests.completed": 10, "unchanged": 4, "new.key": 2}
        self.assertEqual(metrics_oracle.numeric_delta(before, after), {"http.requests": 1, "requests.completed": 1, "new.key": 2})
        self.assertEqual(metrics_oracle.demand_delta(before, after, {"http.requests": 1, "requests.completed": 1, "new.key": 2}), [])
        self.assertTrue(metrics_oracle.demand_delta(before, after, {"http.requests": 2}))
        with tempfile.TemporaryDirectory(prefix="httpx-metrics-") as tmp:
            db = Path(tmp) / "metrics.db"
            con = sqlite3.connect(db)
            con.execute("CREATE TABLE metric_samples(ts INTEGER NOT NULL, role TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, dim TEXT, value REAL NOT NULL, instance_id TEXT)")
            con.execute("INSERT INTO metric_samples VALUES(100,'server','delta','http.requests',NULL,3,'i1')")
            con.execute("INSERT INTO metric_samples VALUES(101,'server','delta','http.requests',NULL,2,'i2')")
            con.execute("INSERT INTO metric_samples VALUES(101,'server','bucket','latency.server','10ms',1,NULL)")
            con.commit()
            con.close()
            self.assertEqual(metrics_oracle.sqlite_sum_delta(db, "http.requests"), 5.0)
            facts = metrics_oracle.sqlite_audit(db)
            self.assertEqual(facts["forbidden_total_rows"], 0)
            self.assertEqual(facts["zero_value_rows"], 0)
            self.assertIn("metric_samples", facts["tables"])


class RunnerAndAcceptanceTest(unittest.TestCase):
    def test_runner_tag_selection(self) -> None:
        class Dummy(unittest.TestCase):
            @runner.tag("auth", "p0")
            def test_a(self):
                pass

            @runner.tag("ban", "ban_long")
            def test_b(self):
                pass

            def test_c(self):
                pass

        suite = unittest.defaultTestLoader.loadTestsFromTestCase(Dummy)
        selected, excluded = runner.select_tests(suite, {"auth"}, set())
        self.assertEqual([t._testMethodName for t in runner.iter_tests(selected)], ["test_a"])
        self.assertEqual(len(excluded), 2)
        selected, _ = runner.select_tests(suite, set(), set())
        names = sorted(t._testMethodName for t in runner.iter_tests(selected))
        self.assertEqual(names, ["test_a", "test_c"])  # ban_long excluded by default
        selected, _ = runner.select_tests(suite, set(), set(), run_ban_long=True)
        self.assertEqual(len(list(runner.iter_tests(selected))), 3)

    def test_check_matrix(self) -> None:
        cfg = config_mod.load_config()
        report = check_matrix.validate(cfg.test_plan_md, cfg.requirements_md)
        self.assertTrue(report["ok"], report["errors"][:5])
        stats = report["stats"]
        # Main matrix (R-01..R-160) stays unchanged: 160 rows / 144 first-release rows / 144 AC endpoints / 137 TCs.
        self.assertEqual(stats["matrixRows"], 160)
        self.assertEqual(stats["firstReleaseRows"], 144)
        self.assertEqual(stats["boundaryRows"], 16)
        self.assertEqual(stats["acEndpointsOk"], 144)
        # requirements v1.1 (t1: acceptance supplement R-161 with AC-161.1..AC-161.3) raises the
        # requirements-side counts only; these expectations were 160/144/{P0:62,...}/484 before R-161.
        self.assertEqual(stats["requirementsTotal"], 161)
        self.assertEqual(stats["firstRelease"], 145)
        self.assertEqual(stats["priorities"], {"P0": 63, "P1": 77, "P2": 5, "L": 16})
        self.assertEqual(stats["acTotal"], 487)
        self.assertEqual(stats["owners"], {"TSE": 29, "qa-auth": 70, "qa-proxy": 61})
        self.assertEqual(stats["tcsDefined"], 137)
        self.assertEqual(stats["tcsReferenced"], 136)
        self.assertEqual(_quiet_call(check_matrix.main, []), 0)

    def test_check_matrix_r161_supplementary(self) -> None:
        """R-161/JD-01..JD-05/AC-161.1..3 supplementary coverage (not mixed into R-01..R-160 main matrix/stats)."""
        cfg = config_mod.load_config()
        report = check_matrix.validate(cfg.test_plan_md, cfg.requirements_md)
        self.assertTrue(report["ok"], report["errors"][:5])
        sup = report["supplementary"]
        self.assertTrue(sup["ok"], sup["errors"])
        self.assertEqual(sup["requirement"], "R-161")
        self.assertEqual(sup["priority"], "P0")
        self.assertEqual(sup["requirementsAcCount"], 3)
        self.assertEqual(sup["acItems"], ["AC-161.1", "AC-161.2", "AC-161.3"])
        self.assertEqual(sup["jdItems"], ["JD-01", "JD-02", "JD-03", "JD-04", "JD-05"])
        self.assertTrue(sup["r161RowFound"])
        self.assertEqual(sup["jdRowsFound"], ["JD-01", "JD-02", "JD-03", "JD-04", "JD-05"])
        self.assertEqual(sup["acCoverage"], {
            "JD-01": ["AC-161.3"],
            "JD-02": ["AC-161.1", "AC-161.2"],
            "JD-03": ["AC-161.2"],
            "JD-04": ["AC-161.1", "AC-161.3"],
            "JD-05": ["AC-161.2"],
        })
        self.assertFalse(sup["inMainMatrix"])
        self.assertFalse(sup["countedInMainStats"])
        self.assertNotIn("R-161", [m["requirement"] for m in report["matrix"]])
        self.assertEqual(len(report["matrix"]), 160)
        stats = report["stats"]
        self.assertEqual(
            (stats["matrixRows"], stats["firstReleaseRows"], stats["acEndpointsOk"], stats["acTotal"],
             stats["requirementsTotal"], stats["firstRelease"]),
            (160, 144, 144, 487, 161, 145),
        )
        plan_text = cfg.test_plan_md.read_text(encoding="utf-8")
        req_text = cfg.requirements_md.read_text(encoding="utf-8")
        self.assertIn("| JD-05 | R-161 子项 |", plan_text)
        with tempfile.TemporaryDirectory(prefix="httpx-matrix-supp-") as tmp:
            tmp_path = Path(tmp)
            # Negative 1: missing/renamed JD-05 row -> supplement fails, main matrix rows/stats stay unchanged.
            bad_plan = tmp_path / "test-plan-missing-jd.md"
            bad_plan.write_text(plan_text.replace("| JD-05 | R-161 子项 |", "| JD-99 | R-161 子项 |"), encoding="utf-8")
            bad = check_matrix.validate(bad_plan, cfg.requirements_md)
            self.assertFalse(bad["ok"])
            self.assertFalse(bad["supplementary"]["ok"])
            self.assertTrue(any("missing row for JD-05" in e for e in bad["supplementary"]["errors"]), bad["supplementary"]["errors"])
            self.assertEqual(bad["stats"]["matrixRows"], 160)
            self.assertEqual(bad["stats"]["firstReleaseRows"], 144)
            self.assertEqual(bad["stats"]["acTotal"], 487)
            self.assertNotIn("R-161", [m["requirement"] for m in bad["matrix"]])
            # Negative 2: AC-161.3 no longer referenced in test-plan -> AC coverage fails, main stats unchanged.
            bad_ac = tmp_path / "test-plan-missing-ac.md"
            bad_ac.write_text(plan_text.replace("AC-161.3", "AC-161.9"), encoding="utf-8")
            bad2 = check_matrix.validate(bad_ac, cfg.requirements_md)
            self.assertFalse(bad2["ok"])
            self.assertFalse(bad2["supplementary"]["ok"])
            self.assertTrue(any("AC-161.3" in e for e in bad2["supplementary"]["errors"]), bad2["supplementary"]["errors"])
            self.assertEqual(bad2["stats"]["matrixRows"], 160)
            self.assertEqual(bad2["stats"]["acTotal"], 487)
            # Negative 3: AC-161.3 missing from requirements copy -> requirements supplement fails; main matrix rows stay 160/144.
            self.assertIn("AC-161.3", req_text)
            bad_req = tmp_path / "requirements-missing-ac.md"
            bad_req.write_text(req_text.replace("AC-161.3", "AC-161.9"), encoding="utf-8")
            bad3 = check_matrix.validate(cfg.test_plan_md, bad_req)
            self.assertFalse(bad3["ok"])
            self.assertFalse(bad3["supplementary"]["ok"])
            self.assertEqual(bad3["stats"]["matrixRows"], 160)
            self.assertEqual(bad3["stats"]["firstReleaseRows"], 144)

    def test_summarize_with_synthetic_results(self) -> None:
        with tempfile.TemporaryDirectory(prefix="httpx-summary-") as tmp:
            run_dir = Path(tmp)
            results = {
                "runId": "selftest-summary", "tests": [
                    {"id": "t_a", "tc": "TC-A01", "requirements": ["R-01"], "tags": ["p0"], "status": "PASS", "durationMs": 5, "message": ""},
                    {"id": "t_b1", "tc": "TC-B07", "requirements": ["R-20", "R-21"], "tags": ["ban"], "status": "FAIL", "durationMs": 7, "message": "boom"},
                    {"id": "t_b2", "tc": "TC-B07", "requirements": ["R-20", "R-21"], "tags": ["ban"], "status": "PASS", "durationMs": 7, "message": ""},
                ],
            }
            (run_dir / "runner-results.json").write_text(json.dumps(results), encoding="utf-8")
            rc = _quiet_call(summarize.main, ["--run-dir", str(run_dir), "--run-id", "selftest-summary"])
            self.assertEqual(rc, 0)
            report = json.loads((run_dir / "report.json").read_text(encoding="utf-8"))
            by_r = {m["requirement"]: m for m in report["matrix"]}
            self.assertEqual(by_r["R-01"]["status"], "PASS")
            self.assertEqual(by_r["R-20"]["status"], "FAIL")   # one FAIL among TC-B07 records dominates
            self.assertEqual(by_r["R-02"]["status"], "NOT RUN")
            self.assertEqual(report["summary"]["signoff"]["status"], "NOT_SIGNED")
            self.assertIn("三签栏位", (run_dir / "report.md").read_text(encoding="utf-8"))
            self.assertEqual(_quiet_call(check_matrix.main, ["--results", str(run_dir / "report.json"), "--strict-results"]), 1)
            self.assertEqual(_quiet_call(check_matrix.main, ["--results", str(run_dir / "report.json")]), 0)
            self.assertEqual(_quiet_call(summarize.main, ["--run-dir", str(run_dir), "--run-id", "selftest-summary", "--require-covered"]), 1)

    def test_quality_scan(self) -> None:
        with tempfile.TemporaryDirectory(prefix="httpx-qscan-") as tmp:
            root = Path(tmp)
            (root / "test_clean.py").write_text("import unittest\nclass T(unittest.TestCase):\n    def test_ok(self):\n        self.assertEqual(1, 1)\n", encoding="utf-8")
            scanned, findings = quality_scan.scan_paths([root])
            self.assertEqual(scanned, 1)
            self.assertEqual(findings, [])
            (root / "test_bad.py").write_text(
                "import unittest\nclass T(unittest.TestCase):\n    @unittest.skip('later')\n    def test_a(self):\n        pass\n",
                encoding="utf-8",
            )
            _, findings = quality_scan.scan_paths([root])
            rules = {f["rule"] for f in findings}
            self.assertIn("PY_SKIP_DECORATOR", rules)
            self.assertIn("PY_EMPTY_TEST", rules)
            results = root / "res.json"
            results.write_text(json.dumps({"tests": [{"id": "x", "status": "SKIP", "message": "env"}]}), encoding="utf-8")
            self.assertEqual(len(quality_scan.scan_results(results)), 1)

    def test_origin_guard(self) -> None:
        origin = origin_guard.origin_dir()
        if not origin.is_dir():
            print("SELFTEST_NOTE: origin directory not present on this machine - origin guard skipped")
            return
        report = origin_guard.verify(origin, origin_guard.MANIFEST_PATH)
        self.assertTrue(report["ok"], report["errors"])
        self.assertEqual(report["head"], origin_guard.EXPECTED_HEAD)

    def test_docker_probe_and_degradation(self) -> None:
        status = docker_env.probe_docker()
        self.assertIn(status.level, {"READY", "CLI_MISSING", "DAEMON_UNREACHABLE", "PERMISSION_DENIED", "COMPOSE_MISSING", "DAEMON_ERROR"})
        self.assertIsInstance(status.available, bool)
        if not status.available:
            self.assertTrue(status.degradation_hint)
            cfg = config_mod.load_config()
            run_dir = cfg.artifacts_root / "selftest-docker-degrade"
            rc = _quiet_call(docker_e2e.main, ["--scenario", "cross", "--run-id", "selftest-docker-degrade"])
            self.assertEqual(rc, 3)
            data = json.loads((run_dir / "docker-results.json").read_text(encoding="utf-8"))
            self.assertEqual(len(data["tests"]), 1)
            self.assertEqual(data["tests"][0]["status"], "SKIP")
            self.assertIn("Docker unavailable", data["tests"][0]["message"])
            self.assertTrue(data["degradedReason"])
            print(f"SELFTEST_NOTE: Docker not available on this machine ({status.level}); degraded SKIP path verified")
        else:
            print("SELFTEST_NOTE: Docker reports READY; degraded-path assertion skipped (no containers started by selftest)")
        with contextlib.redirect_stdout(io.StringIO()):
            plan_rc = docker_e2e.main(["--plan", "--run-id", "selftest-plan"])
        self.assertEqual(plan_rc, 0)

    def test_run_id_validation_and_confinement(self) -> None:
        """F-04/F-04-R/F-06 regression: run-id whitelist, dotted project normalisation, confinement."""
        self.assertEqual(docker_e2e.validate_run_id("ok-1_A.b"), "ok-1_A.b")
        for bad in ("", "../escape", "a/b", "a b", ".hidden", "-dash", "a..b", "x" * 42, "name;rm"):
            with self.assertRaises(ValueError, msg=bad):
                docker_e2e.validate_run_id(bad)
        cfg = config_mod.load_config()
        runner = docker_e2e.DockerE2E(cfg, docker_env.DockerStatus(available=True, level="READY", docker_bin="docker"),
                                      cfg.artifacts_root / "selftest-docker-valid", keep=False)
        self.assertLessEqual(len(runner.project), 63)
        self.assertRegex(runner.project, r"^[a-z0-9][a-z0-9-]*$")
        # F-04-R: dots/underscores in a valid run-id must not leak into the Compose project name
        self.assertEqual(docker_e2e.compose_project_name("2026.12.20-01"), "httpx-e2e-2026-12-20-01")
        for rid in ("2026.12.20-01", "abc.def", "A.B_C-9", "x" * 41):
            project = docker_e2e.compose_project_name(rid)
            self.assertRegex(project, r"^[a-z0-9][a-z0-9-]*$", rid)
            self.assertLessEqual(len(project), 63, rid)
            self.assertNotIn(".", project)
            self.assertNotIn("_", project)
        self.assertEqual(run_profile._safe_run_id("2026.12.20-01"), "2026.12.20-01")
        # Real Compose parser check (static `config -q`, no build/up/daemon dependency); uses the
        # same temp env-file pattern as the orchestrator.  Falls back to the regex checks above if
        # the docker CLI is not installed on the host.
        docker_bin = docker_env.find_docker(cfg.docker_bin or None)
        if docker_bin:
            compose_file = cfg.fixtures_dir / "docker" / "docker-compose.yml"
            with tempfile.TemporaryDirectory(prefix="httpx-compose-project-") as tmp:
                env_file = Path(tmp) / ".env"
                env_file.write_text("HTTPX_E2E_TOKEN=selftest_compose_project_token_123\n", encoding="utf-8")
                for rid in ("2026.12.20-01", "abc.def"):
                    project = docker_e2e.compose_project_name(rid)
                    proc = subprocess.run(
                        [docker_bin, "compose", "-p", project, "-f", str(compose_file), "--env-file", str(env_file),
                         "config", "-q"],
                        capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30,
                        **docker_env.background_subprocess_kwargs())
                    self.assertEqual(proc.returncode, 0, f"{rid} -> {project}: {(proc.stderr or proc.stdout)[-300:]}")
                # Negative control: the pre-fix dotted project name is rejected by Compose itself.
                bad_proc = subprocess.run(
                    [docker_bin, "compose", "-p", "httpx-e2e-2026.12.20-01", "-f", str(compose_file),
                     "--env-file", str(env_file), "config", "-q"],
                    capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=30,
                    **docker_env.background_subprocess_kwargs())
                self.assertNotEqual(bad_proc.returncode, 0, "expected Compose to reject a dotted project name")
        else:
            print("SELFTEST_NOTE: docker CLI not found; dotted run-id project check covered by regex assertions only")
        self.assertEqual(docker_e2e.resolve_run_dir(cfg.artifacts_root, "valid-1"), (cfg.artifacts_root / "valid-1").resolve())
        # F-06: --results-json must resolve inside the run dir or the artifacts root
        valid_dir = cfg.artifacts_root / "selftest-docker-valid"
        self.assertEqual(docker_e2e.resolve_results_path(cfg.artifacts_root, valid_dir, ""), valid_dir / "docker-results.json")
        self.assertEqual(docker_e2e.resolve_results_path(cfg.artifacts_root, valid_dir, str(valid_dir / "custom.json")),
                         (valid_dir / "custom.json").resolve())
        self.assertEqual(docker_e2e.resolve_results_path(cfg.artifacts_root, valid_dir,
                                                         str(cfg.artifacts_root / "selftest-other" / "r.json")),
                         (cfg.artifacts_root / "selftest-other" / "r.json").resolve())
        with tempfile.TemporaryDirectory(prefix="httpx-outside-") as outside:
            with self.assertRaises(ValueError):
                docker_e2e.resolve_run_dir(cfg.artifacts_root, "valid-1", outside)
            outside_results = Path(outside) / "should-not-exist.json"
            with self.assertRaises(ValueError):
                docker_e2e.resolve_results_path(cfg.artifacts_root, valid_dir, str(outside_results))
            self.assertEqual(_quiet_call(docker_e2e.main, ["--scenario", "cross", "--run-id", "valid-1", "--run-dir", outside]), 2)
            self.assertEqual(_quiet_call(docker_e2e.main, ["--plan", "--run-id", "valid-1", "--results-json", str(outside_results)]), 2)
            self.assertEqual(_quiet_call(docker_e2e.main, ["--scenario", "cross", "--run-id", "valid-1", "--results-json", str(outside_results)]), 2)
            self.assertFalse(outside_results.exists(), "out-of-root --results-json must not write anything")
        self.assertEqual(_quiet_call(docker_e2e.main, ["--plan", "--run-id", "../escape"]), 2)
        self.assertEqual(_quiet_call(docker_e2e.main, ["--plan", "--run-id", "bad/name"]), 2)
        self.assertEqual(_quiet_call(docker_e2e.main, ["--plan", "--run-id", "x" * 42]), 2)
        self.assertEqual(_quiet_call(run_profile.main, ["--profile", "smoke", "--dry-run", "--run-id", "../bad"]), 2)
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(docker_e2e.main(["--plan", "--run-id", "selftest-plan-valid1"]), 0)

    def test_docker_transcript_redaction_and_temp_cleanup(self) -> None:
        """F-01/F-01-R regression: raw exec-probe stdout (incl. escaped JSON text) never reaches transcript."""
        cfg = config_mod.load_config()
        status = docker_env.DockerStatus(available=True, level="READY", docker_bin="docker")
        base = cfg.artifacts_root / "selftest-docker-redact"
        shutil.rmtree(base, ignore_errors=True)  # fresh evidence dir for this self-test; best-effort only
        runner = docker_e2e.DockerE2E(cfg, status, base)
        cookie_value = "SESSIONCOOKIEVALUE1234567890"
        csrf_value = "CSRFTOKENVALUE0987654321"
        login_body = json.dumps({"user": {"username": "admin", "role": "admin"}, "csrfToken": csrf_value,
                                 "expiresAt": "2026-12-20T00:00:00.000Z"}, separators=(",", ":"))
        raw_login = {
            "status": 200,
            "headers": [["Set-Cookie", f"httpx_admin_session={cookie_value}; Path=/; HttpOnly; SameSite=Strict"],
                        ["Content-Type", "application/json"]],
            "json": json.loads(login_body),
            # probe_tool.py emits the raw HTTP body in `text`; after json.dumps the inner JSON quotes are escaped.
            "text": login_body,
            "setCookie": [f"httpx_admin_session={cookie_value}; Path=/; HttpOnly; SameSite=Strict"],
            "elapsedMs": 12.34,
        }
        login_stdout = json.dumps(raw_login, ensure_ascii=True, separators=(",", ":")) + "\n"
        self.assertIn('\\"csrfToken\\":\\"' + csrf_value, login_stdout)  # realistic probe_tool shape
        # 1) sanitized probe view masks sensitive keys before anything is logged
        safe_view = runner._sanitize(raw_login)
        safe_text = json.dumps(safe_view)
        for secret in (cookie_value, csrf_value):
            self.assertNotIn(secret, safe_text)
        self.assertIn("***", safe_text)
        self.assertIn("***", safe_view["text"])  # nested JSON string in the text field is redacted too
        # 2) defence-in-depth: even raw escaped JSON passed straight to _log() is masked by patterns
        self.assertNotIn(csrf_value, runner._redact(login_stdout))
        runner._log("probe admin-a", "request --json -> " + json.dumps(raw_login))
        # 3) full exec_probe() + login() path driven through mocked subprocess.run:
        #    compose() runs with log_output=False (raw probe stdout suppressed), login() registers the
        #    cookie/CSRF first and only then logs the sanitized summary via _log_probe().
        with mock.patch.object(docker_e2e.subprocess, "run",
                               return_value=subprocess.CompletedProcess(["docker"], 0, stdout=login_stdout, stderr="")) as mocked:
            result = runner.login("admin-a", config_mod.DEFAULT_ADMIN_USER, config_mod.DEFAULT_ADMIN_PASSWORD)
        self.assertEqual(mocked.call_count, 1)
        self.assertEqual(result["status"], 200)
        self.assertTrue(result["_cookie"].startswith("httpx_admin_session="))
        self.assertEqual(result["_csrf"], csrf_value)
        self.assertIn(cookie_value, runner._secrets)
        self.assertIn(csrf_value, runner._secrets)
        transcript = runner.transcript_path.read_text(encoding="utf-8")
        self.assertIn("probe admin-a", transcript)
        self.assertIn("compose rc=0", transcript)
        self.assertIn("exec probe output suppressed", transcript)
        # raw compact probe stdout must never be present (sanitized summary uses spaced JSON)
        self.assertNotIn('"elapsedMs":12.34', transcript)
        self.assertNotIn('"setCookie":[', transcript)
        self.assertNotIn('"text":"', transcript)
        # 4) non-login probe: exec_probe() logs only the sanitized summary and never raw stdout
        other_cookie = "OTHERSESSIONCOOKIE1234567890"
        other_csrf = "OTHERCSRFTOKEN0987654321"
        other_body = json.dumps({"csrfToken": other_csrf, "note": "ok"}, separators=(",", ":"))
        other_result = {
            "status": 200,
            "headers": [["Set-Cookie", f"httpx_admin_session={other_cookie}; Path=/"]],
            "json": {"csrfToken": other_csrf, "note": "ok"},
            "text": other_body,
            "setCookie": [f"httpx_admin_session={other_cookie}; Path=/"],
            "elapsedMs": 5.6,
        }
        other_stdout = json.dumps(other_result, ensure_ascii=True, separators=(",", ":")) + "\n"
        with mock.patch.object(docker_e2e.subprocess, "run",
                               return_value=subprocess.CompletedProcess(["docker"], 0, stdout=other_stdout, stderr="")) as mocked2:
            result2 = runner.exec_probe("admin-b", ["request", "--url", "https://server:9443/api/auth/refresh", "--method", "POST"])
        self.assertEqual(mocked2.call_count, 1)
        self.assertEqual(result2["status"], 200)
        transcript = runner.transcript_path.read_text(encoding="utf-8")
        self.assertIn("probe admin-b", transcript)
        self.assertNotIn(other_cookie, transcript)
        self.assertNotIn(other_csrf, transcript)
        self.assertNotIn('"elapsedMs":5.6', transcript)
        # 5) command lines carrying password / cookie / CSRF / token are redacted in the transcript
        command_line = (
            'exec -T admin-a python probe_tool.py request --json {"username":"admin","password":"'
            + config_mod.DEFAULT_ADMIN_PASSWORD + '"} --header Cookie: httpx_admin_session='
            + cookie_value + " --header X-CSRF-Token: " + csrf_value + " token=" + runner.token
        )
        runner._log("compose", command_line)
        transcript = runner.transcript_path.read_text(encoding="utf-8")
        self.assertIn("***", transcript)
        for secret in (cookie_value, csrf_value, config_mod.DEFAULT_ADMIN_PASSWORD, runner.token):
            self.assertNotIn(secret, transcript)
        markers = [cookie_value, csrf_value, other_cookie, other_csrf, config_mod.DEFAULT_ADMIN_PASSWORD, runner.token]
        self.assertEqual(secret_scan.scan_bytes(transcript.encode("utf-8"), markers), [])
        session_cookie_leaked = cookie_value in transcript
        csrf_leaked = csrf_value in transcript
        password_leaked = config_mod.DEFAULT_ADMIN_PASSWORD in transcript
        token_leaked = runner.token in transcript
        token_masked = (runner.token not in transcript) and ("***" in transcript)
        csrf_escaped_leaked = ('\\"csrfToken\\":\\"' + csrf_value) in transcript
        csrf_plain_leaked = (('"csrfToken": "' + csrf_value) in transcript) or (('"csrfToken":"' + csrf_value) in transcript)
        self.assertFalse(session_cookie_leaked)
        self.assertFalse(csrf_leaked)
        self.assertFalse(csrf_escaped_leaked)
        self.assertFalse(csrf_plain_leaked)
        self.assertFalse(password_leaked)
        self.assertFalse(token_leaked)
        self.assertTrue(token_masked)
        print(
            "SELFTEST_F01: "
            f"SESSION_COOKIE_LEAKED={session_cookie_leaked} CSRF_LEAKED={csrf_leaked} "
            f"TOKEN_MASKED={token_masked} PASSWORD_LEAKED={password_leaked}"
        )
        print(
            "SELFTEST_F01_TRANSCRIPT: "
            f"TRANSCRIPT_LEAK_CSRF_ESCAPED={csrf_escaped_leaked} TRANSCRIPT_LEAK_CSRF_PLAIN={csrf_plain_leaked} "
            f"TRANSCRIPT_LEAK_COOKIE={session_cookie_leaked} TRANSCRIPT_LEAK_PASSWORD={password_leaked} "
            f"TRANSCRIPT_LEAK_TOKEN={token_leaked}"
        )
        # 6) pattern masks work for values that were never registered (fresh instance), plain and escaped JSON
        fresh = docker_e2e.DockerE2E(cfg, status, base / "fresh")
        masked = fresh._redact('{"password":"AnotherSecret!","csrfToken":"UNREGISTEREDCSRF"} cookie=httpx_admin_session=UNREG123;')
        for secret in ("AnotherSecret!", "UNREGISTEREDCSRF", "UNREG123"):
            self.assertNotIn(secret, masked)
        escaped_sample = json.dumps({"text": json.dumps(
            {"csrfToken": "ESC_CSRF_123", "password": "ESC_PASS_456", "tunnelToken": "ESC_TUNNEL_789", "token": "ESC_TOKEN_000"},
            separators=(",", ":"))})
        self.assertIn('\\"csrfToken\\":\\"ESC_CSRF_123', escaped_sample)
        masked_escaped = fresh._redact(escaped_sample)
        for secret in ("ESC_CSRF_123", "ESC_PASS_456", "ESC_TUNNEL_789", "ESC_TOKEN_000"):
            self.assertNotIn(secret, masked_escaped)
        # 7) temporary .env token file: removed by default, kept only with --keep, force-removable
        self.assertFalse(runner.env_file.exists())
        runner.write_env_file()
        self.assertTrue(runner.env_file.is_file())
        self.assertTrue(runner.cleanup_env_file())
        self.assertFalse(runner.env_file.exists())
        self.assertTrue(runner.cleanup_report["envFileRemoved"])
        keeper = docker_e2e.DockerE2E(cfg, status, base / "keep", keep=True)
        keeper.write_env_file()
        self.assertFalse(keeper.cleanup_env_file())  # --keep keeps the project/env for debugging
        self.assertTrue(keeper.env_file.is_file())
        self.assertTrue(keeper.cleanup_env_file(force=True))
        self.assertFalse(keeper.env_file.exists())
        # 8) whole evidence directory must be free of default password / plaintext session credentials / token
        artifact_hits = secret_scan.scan_tree(base, markers)
        self.assertEqual(artifact_hits, [])
        print(f"SELFTEST_F01_ARTIFACTS: hits={len(artifact_hits)} markers={len(markers)} dir=selftest-docker-redact "
              f"transcript={runner.transcript_path.name}")

    def test_docker_background_cli_conventions(self) -> None:
        """User requirement 22:55: detached non-interactive CLI only, no GUI/foreground, auto cleanup documented."""
        cfg = config_mod.load_config()
        with contextlib.redirect_stdout(io.StringIO()) as buffer:
            rc = docker_e2e.main(["--plan", "--run-id", "selftest-plan-bg"])
        self.assertEqual(rc, 0)
        plan = json.loads(buffer.getvalue())
        notes = " ".join(plan["notes"])
        for needle in ("non-interactive", "up -d", "no Docker Desktop GUI", "auto-cleaned"):
            self.assertIn(needle, notes)
        compose_text = (cfg.fixtures_dir / "docker" / "docker-compose.yml").read_text(encoding="utf-8")
        self.assertGreaterEqual(compose_text.count("internal: true"), 5)
        self.assertNotIn("privileged: true", compose_text)
        self.assertNotIn("docker.sock", compose_text)
        # Only comment lines may mention "ports"; there must be no published-ports mapping in the services.
        active_lines = [ln for ln in compose_text.splitlines() if not ln.lstrip().startswith("#")]
        self.assertFalse(any(ln.strip() == "ports:" or ln.strip().startswith("ports:") for ln in active_lines))
        source = (cfg.acceptance_dir / "docker_e2e.py").read_text(encoding="utf-8")
        for needle in ('["up", "-d", "--build"]', '["down", "-v", "--remove-orphans"]', '["exec", "-T", service',
                       "background_subprocess_kwargs", "cleanup_env_file", "_sanitize"):
            self.assertIn(needle, source)
    def test_orchestrator_dry_run(self) -> None:
        for profile in ("smoke", "p0", "full", "acceptance", "docker"):
            with contextlib.redirect_stdout(io.StringIO()):
                rc = run_profile.main(["--profile", profile, "--dry-run", "--run-id", "selftest-dry-" + profile])
            self.assertEqual(rc, 0, profile)
        cfg = config_mod.load_config()
        plan_file = cfg.artifacts_root / "selftest-dry-acceptance" / "orchestration-plan.json"
        self.assertTrue(plan_file.is_file())
        data = json.loads(plan_file.read_text(encoding="utf-8"))
        names = [s["name"] for s in data["steps"]]
        self.assertIn("runner", names)
        self.assertIn("summarize", names)
        self.assertIn("check_matrix_strict", names)
        self.assertEqual(data["note"], "dry-run only; no tests executed and nothing is marked PASS")


class _HarnessCaseSmoke(harness.HarnessCase):
    RUN_ID = "selftest-harnesscase"

    def test_target_roundtrip(self) -> None:
        target = self.start_target()
        self.assertStatus(http_raw.http_get(target.port, "/ok"), 200)
        self.assertTrue(target.port and target.port > 0)


class HarnessCaseTest(unittest.TestCase):
    def test_harness_case_lifecycle(self) -> None:
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(_HarnessCaseSmoke)
        stream = io.StringIO()
        result = unittest.TextTestRunner(stream=stream, verbosity=0).run(suite)
        self.assertTrue(result.wasSuccessful(), stream.getvalue())


def main() -> int:
    loader = unittest.TestLoader()
    suite = unittest.TestSuite()
    for cls in (ConfigAndPortsTest, MockTargetHttpTest, PkiTest, RelayTest, ProbesAndScanTest,
                RunnerAndAcceptanceTest, HarnessCaseTest):
        suite.addTests(loader.loadTestsFromTestCase(cls))
    result = unittest.TextTestRunner(verbosity=2).run(suite)
    print(f"SELFTEST_SUMMARY: run={result.testsRun} failures={len(result.failures)} errors={len(result.errors)} skipped={len(result.skipped)}")
    print("SELFTEST: " + ("OK" if result.wasSuccessful() else "FAILED"))
    return 0 if result.wasSuccessful() else 1


if __name__ == "__main__":
    sys.exit(main())
