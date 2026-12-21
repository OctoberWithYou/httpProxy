"""TC-F05 / TC-F06 / TC-F09：热生效字段（TTL、日志级别、指标开关/周期、保留期）、重启字段（adminBind/adminPort/TLS）
与 compressionLevel 热生效。断言来源：docs/api-contract.md §4.4/§4.5/§4.8、docs/config.md §3.2/§8、R-90/R-91/R-94。
"""
from __future__ import annotations

import json
import ssl
import sys
import threading
import time
from datetime import timedelta
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import pki  # noqa: E402
import probes  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402

VICTIM = "127.0.0.1"


def _tls_pair(server: harness.ServerHandle, case: qa.QaCase, subdir: str = "pki-rotate") -> tuple[str, str, bytes]:
    bundle = pki.write_bundle(case.run_dir / subdir)
    crt_src = Path(bundle.directory) / "server-good.crt"
    key_src = Path(bundle.directory) / "server-good.key"
    qa.copy_file(crt_src, server.path("certs", "server.crt"))
    qa.copy_file(key_src, server.path("certs", "server.key"))
    der = ssl.PEM_cert_to_DER_cert(crt_src.read_text(encoding="utf-8"))
    return "certs/server.crt", "certs/server.key", der


def _effective(admin: http_raw.AdminApi, field: str):
    return admin.get("/api/config").json()["effective"][field]


def _instance_snapshot(admin: http_raw.AdminApi, iid: str) -> dict:
    resp = admin.get(f"/api/metrics/snapshot?instanceId={iid}")
    return resp.json() if resp.status == 200 else {}


@runner.tag("config", "hot", "p1")
class TCF05HotFieldsTest(qa.QaCase):
    """TC-F05：热生效字段及 ≤2s 时限、指标禁用/恢复计数不复位、保留期字段按新值生效（R-90）。"""

    TC_ID = "TC-F05"
    REQUIREMENTS = ("R-90",)

    def test_session_ttl_hot_applies_only_to_new_logins(self):
        server = self.start_api_server()
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={"sessionTtlSeconds": 10}), 200)
        harness.wait_until(lambda: _effective(admin, "sessionTtlSeconds") == 10, timeout=2.5, what="sessionTtlSeconds hot-applied")
        before = qa.utcnow()
        fresh = qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM)
        after = qa.utcnow()
        self.assertStatus(fresh, 200)
        expires = self.assert_rfc3339(fresh.json()["expiresAt"], "expiresAt")
        self.assertGreaterEqual((expires - before).total_seconds(), 10.0 - 2.0, "new login must use the new 10s TTL")
        self.assertLessEqual((expires - after).total_seconds(), 10.0 + 2.0)
        # Existing session issued before the PATCH keeps its original expiry.
        time.sleep(max(0.0, (expires - qa.utcnow()).total_seconds()) + 1.0)
        self.assertStatus(admin.get("/api/instances"), 200, "existing session must keep its original (long) expiry")
        api = http_raw.AdminApi(server.admin_port, host=server.admin_host)
        api.cookie = http_raw.AdminApi._extract_cookie(fresh)
        api.csrf = fresh.json()["csrfToken"]
        self.assert_error(api.get("/api/instances"), 401, "UNAUTHENTICATED")
        self.assertStatus(admin.patch("/api/config", json_body={"sessionTtlSeconds": 43200}), 200)

    def test_retention_and_metrics_settings_hot_apply(self):
        server = self.start_api_server()
        admin = self.admin(server)
        changes = {
            "logRetentionDays": 3, "auditRetentionDays": 30, "metricsRetentionDays": 4,
            "metricsMaxIps": 500, "metricsMaxPaths": 50, "metricsStoreTopIps": 20, "metricsStoreTopPaths": 30,
        }
        resp = admin.patch("/api/config", json_body=changes)
        self.assertStatus(resp, 200, "PATCH retention/sampling fields")
        body = resp.json()
        for field, value in changes.items():
            self.assertEqual(body["values"][field], value)
            self.assertEqual(body["effective"][field], value, f"{field} is hot and must equal the new value immediately")
        ok, _ = harness.poll_until(
            lambda: all(_effective(admin, f) == v for f, v in changes.items()), timeout=2.5, interval=0.1,
        )
        self.assertTrue(ok, "all retention/sampling fields must be effective within ≤2s")
        self.assertEqual(admin.get("/api/config").json()["pendingRestart"], ["adminBind", "adminPort"],
                         "initial server uses --admin-bind 127.0.0.1 + --admin-port <lease>; both restart fields differ from values")

    def test_metrics_interval_hot_and_enabled_disable_resume(self):
        server = self.start_api_server()
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsIntervalSeconds": 1}), 200)
        harness.wait_until(lambda: _effective(admin, "metricsIntervalSeconds") == 1, timeout=2.5, what="metricsIntervalSeconds hot-applied")
        ok, _ = harness.poll_until(
            lambda: admin.get("/api/metrics/snapshot").json().get("intervalSeconds") == 1, timeout=3.0, interval=0.1,
        )
        self.assertTrue(ok, "snapshot must report intervalSeconds=1 within ≤2s of the PATCH")

        seen_ts: list[int] = []

        def two_periods() -> bool:
            snap = admin.get("/api/metrics/snapshot").json()
            ts = snap.get("ts")
            if isinstance(ts, int) and (not seen_ts or seen_ts[-1] != ts):
                seen_ts.append(ts)
            return len(seen_ts) >= 3

        self.assertTrue(harness.poll_until(two_periods, timeout=6.0, interval=0.1)[0], "metrics ts must advance with a ~1s step")
        steps = [b - a for a, b in zip(seen_ts, seen_ts[1:])]
        self.assertTrue(all(1 <= step <= 2 for step in steps), f"ts steps with interval=1s must be ~1s, got {steps} from ts={seen_ts}")

        before = admin.get("/api/metrics/snapshot").json()
        self.assertIs(before.get("enabled"), True)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsEnabled": False}), 200)
        ok, last = harness.poll_until(
            lambda: admin.get("/api/metrics/snapshot").json().get("enabled") is False, timeout=2.5, interval=0.1,
        )
        self.assertTrue(ok, f"metricsEnabled=false must be effective within ≤2s, last={str(last)[:160]}")
        disabled = admin.get("/api/metrics/snapshot").json()
        self.assertIs(disabled.get("enabled"), False)
        time.sleep(1.2)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsEnabled": True}), 200)
        ok, _ = harness.poll_until(
            lambda: admin.get("/api/metrics/snapshot").json().get("enabled") is True, timeout=2.5, interval=0.1,
        )
        self.assertTrue(ok, "metricsEnabled=true must be effective within ≤2s")
        resumed = admin.get("/api/metrics/snapshot").json()
        self.assertIn("totals", resumed)
        self.assertGreaterEqual(resumed["totals"].get("http.requests", 0), before["totals"].get("http.requests", 0),
                                "re-enabling metrics must not reset accumulated counters")
        # Hot change to a larger interval is reflected in the snapshot.
        self.assertStatus(admin.patch("/api/config", json_body={"metricsIntervalSeconds": 3}), 200)
        ok, _ = harness.poll_until(
            lambda: admin.get("/api/metrics/snapshot").json().get("intervalSeconds") == 3, timeout=3.0, interval=0.1,
        )
        self.assertTrue(ok, "changing metricsIntervalSeconds again must update intervalSeconds within ≤2s")

    def test_metrics_disabled_resume_keeps_counters_with_traffic(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsIntervalSeconds": 1}), 200)
        stack = self.start_stack(admin, name=qa.unique("metrics-off"), connect=True)
        iid = stack["instance"]["id"]
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200)
        ok, _ = harness.poll_until(
            lambda: admin.get("/api/metrics/snapshot").json().get("totals", {}).get("http.requests", 0) >= 1,
            timeout=8.0, interval=0.15,
        )
        self.assertTrue(ok, "one proxy request must be counted in totals.http.requests")
        before = admin.get("/api/metrics/snapshot").json()
        n_before = before["totals"]["http.requests"]
        self.assertStatus(admin.patch("/api/config", json_body={"metricsEnabled": False}), 200)
        harness.poll_until(lambda: admin.get("/api/metrics/snapshot").json().get("enabled") is False, timeout=2.5, interval=0.1)
        # Traffic and management API keep working while metrics collection is disabled.
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200, "proxy traffic must keep working while metrics disabled")
        self.assertStatus(admin.get("/api/instances"), 200)
        time.sleep(1.6)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsEnabled": True}), 200)
        harness.poll_until(lambda: admin.get("/api/metrics/snapshot").json().get("enabled") is True, timeout=2.5, interval=0.1)
        resumed = admin.get("/api/metrics/snapshot").json()
        self.assertEqual(resumed["totals"]["http.requests"], n_before,
                         "counters must not reset and the request sent while disabled must not be counted")
        self.assertStatus(self.stack_request(stack, "GET", "/b"), 200)
        ok, _ = harness.poll_until(
            lambda: admin.get("/api/metrics/snapshot").json().get("totals", {}).get("http.requests", 0) >= n_before + 1,
            timeout=8.0, interval=0.15,
        )
        self.assertTrue(ok, "after re-enabling, new requests must increment the preserved counter")
        self.assertEqual(admin.get("/api/metrics/snapshot?instanceId=" + iid).status, 200)


@runner.tag("config", "restart", "p1")
class TCF06RestartFieldsTest(qa.QaCase):
    """TC-F06：tlsCertFile/tlsKeyFile 保存→待重启→重启后三面出示新证书；缺失证书/端口占用重启失败；CLI 覆盖语义（R-91）。"""

    TC_ID = "TC-F06"
    REQUIREMENTS = ("R-91",)

    def test_new_certificate_pair_takes_effect_after_restart_on_admin_proxy_tunnel(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server)
        # Align values.adminPort with the CLI port so pendingRestart isolates the TLS fields.
        self.assertStatus(admin.patch("/api/config", json_body={"adminPort": server.admin_port}), 200)
        self.assertEqual(admin.get("/api/config").json()["pendingRestart"], [])
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "tls-restart-inst", p, t, 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        self.assertStatus(admin.post(f"/api/instances/{iid}/start"), 200)
        old_admin_der = http_raw.tls_peer_cert_der("127.0.0.1", server.admin_port)
        self.assertEqual(http_raw.tls_peer_cert_der("127.0.0.1", p), old_admin_der, "shared TLS material before restart")
        self.assertEqual(http_raw.tls_peer_cert_der("127.0.0.1", t), old_admin_der, "shared TLS material before restart")

        cert_path, key_path, new_der = _tls_pair(server, self)
        self.assertNotEqual(new_der, old_admin_der)
        resp = admin.patch("/api/config", json_body={"tlsCertFile": cert_path, "tlsKeyFile": key_path})
        self.assertStatus(resp, 200, "valid PEM pair accepted")
        body = resp.json()
        self.assertEqual((body["values"]["tlsCertFile"], body["values"]["tlsKeyFile"]), (cert_path, key_path))
        self.assertIsNone(body["effective"]["tlsCertFile"], "effective TLS config remains null (self-signed) until restart")
        self.assertIsNone(body["effective"]["tlsKeyFile"])
        self.assertEqual(body["pendingRestart"], ["tlsCertFile", "tlsKeyFile"])
        # Before restart the serving certificate does not change.
        self.assertEqual(http_raw.tls_peer_cert_der("127.0.0.1", server.admin_port), old_admin_der,
                         "saved cert must not replace the running TLS material before restart")

        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-newcert")
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"]["tlsCertFile"], cert_path)
        self.assertEqual(cfg["effective"]["tlsCertFile"], cert_path, "after restart effective reflects the configured cert")
        self.assertEqual(cfg["effective"]["tlsKeyFile"], key_path)
        self.assertEqual(cfg["pendingRestart"], [], "pendingRestart clears after restart with no differing CLI override")

        # Instance auto-recovers (desiredState running); wait until its ports present the new certificate.
        self.wait_instance_state(admin2, iid, "running", timeout=12.0)
        ok, _ = harness.poll_until(
            lambda: http_raw.tls_peer_cert_der("127.0.0.1", p) == new_der and http_raw.tls_peer_cert_der("127.0.0.1", t) == new_der,
            timeout=12.0, interval=0.2,
        )
        self.assertTrue(ok, "proxyPort and tunnelPort must both present the new certificate after restart")
        self.assertEqual(http_raw.tls_peer_cert_der("127.0.0.1", restarted.admin_port), new_der,
                         "adminPort must present the new certificate after restart")
        self.assertNotEqual(http_raw.tls_peer_cert_der("127.0.0.1", restarted.admin_port), old_admin_der)

    def test_missing_certificate_after_save_fails_restart_with_field_error(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={"adminPort": server.admin_port}), 200)
        cert_path, key_path, new_der = _tls_pair(server, self, "pki-missing")
        resp = admin.patch("/api/config", json_body={"tlsCertFile": cert_path, "tlsKeyFile": key_path})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["pendingRestart"], ["tlsCertFile", "tlsKeyFile"])
        server.stop_self(timeout=10.0)
        # Delete the saved certificate before restart.
        server.path("certs", "server.crt").unlink()
        with self.assertRaises(harness.ServerStartError) as ctx:
            self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port,
                                  health_timeout=8.0, label="server-missing-cert")
        handle = ctx.exception.handle
        self.assertIsNotNone(handle)
        code = handle.poll() if handle.poll() is not None else handle.wait(timeout=5.0)
        self.assertEqual(code, 1, f"missing configured certificate must make startup exit 1, stderr={handle.logs_text(2000)!r}")
        logs = (handle.logs_text(5000) or "").lower()
        self.assertTrue(any(k in logs for k in ("tls", "cert", "证书", "pem", "server.crt")),
                        f"startup error must name the certificate/TLS problem: {handle.logs_text(1500)!r}")
        self.assertFalse(harness.tcp_connectable("127.0.0.1", server.admin_port, timeout=0.5),
                         "failed restart must not silently fall back to serving")
        # Restore the certificate file -> restart succeeds and the new certificate is presented.
        _cert, _key, _der = _tls_pair(server, self, "pki-missing-restore")
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=server.admin_port, label="server-cert-fixed")
        self.assertStatus(restarted.health(), 200)
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["pendingRestart"], [])
        self.assertIsNotNone(http_raw.tls_peer_cert_der("127.0.0.1", restarted.admin_port))

    def test_occupied_new_admin_port_fails_restart_without_falling_back(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server)
        old_port = server.admin_port
        new_port = self.ports.lease()
        resp = admin.patch("/api/config", json_body={"adminPort": new_port})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["pendingRestart"], ["adminPort"])
        server.stop_self(timeout=10.0)
        blocker = qa.occupy_port(new_port)
        try:
            with self.assertRaises(harness.ServerStartError) as ctx:
                self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=new_port,
                                      health_timeout=8.0, label="server-port-busy")
            handle = ctx.exception.handle
            self.assertIsNotNone(handle)
            code = handle.poll() if handle.poll() is not None else handle.wait(timeout=5.0)
            self.assertEqual(code, 1, f"occupied adminPort must make startup exit 1, stderr={handle.logs_text(2000)!r}")
            logs = (handle.logs_text(5000) or "").lower()
            self.assertTrue(any(k in logs for k in ("port", "端口", "adminport", "admin_port", "bind", "地址", "占用")),
                            f"startup error must clearly name the admin port bind failure: {handle.logs_text(1500)!r}")
            self.assertFalse(harness.tcp_connectable("127.0.0.1", old_port, timeout=0.5),
                             "failed restart must not silently keep serving on the old port")
        finally:
            qa.release_socket(blocker)
        restarted = self.start_api_server(wildcard=True, data_dir=server.data_dir, admin_port=new_port, label="server-port-freed")
        self.assertStatus(http_raw.https_get(new_port, "/api/health", host="127.0.0.1"), 200)
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"]["adminPort"], new_port)
        self.assertEqual(cfg["effective"]["adminPort"], new_port)
        self.assertEqual(cfg["pendingRestart"], [])

    def test_cli_overrides_reflected_in_effective_and_pending_restart(self):
        server = self.start_api_server()  # --admin-bind 127.0.0.1 --admin-port <lease>
        admin = self.admin(server)
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["effective"]["adminPort"], server.admin_port, "effective.adminPort must be the CLI override")
        self.assertEqual(cfg["effective"]["adminBind"], "127.0.0.1", "effective.adminBind must be the CLI override")
        self.assertEqual(cfg["values"]["adminPort"], 9443, "CLI --admin-port must not be written back to values")
        self.assertEqual(cfg["values"]["adminBind"], "0.0.0.0", "CLI --admin-bind must not be written back to values")
        self.assertEqual(cfg["pendingRestart"], ["adminBind", "adminPort"],
                         "pendingRestart lists restart fields where values differ from CLI-effective values, in table order")
        resp = admin.patch("/api/config", json_body={"adminBind": "127.0.0.1", "adminPort": server.admin_port})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["pendingRestart"], [], "aligning values with the running effective values clears pendingRestart")


@runner.tag("config", "compression", "p1")
class TCF09CompressionLevelTest(qa.QaCase):
    """TC-F09：running compressionLevel=22 热生效（指标 level/window、新连接 SERVER_AUTH_OK）、非法值 422、SSE 不断流（R-94）。"""

    TC_ID = "TC-F09"
    REQUIREMENTS = ("R-94",)

    def test_compression_level_hot_update_validation_snapshot_new_connection_and_sse(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsIntervalSeconds": 1}), 200)
        stack = self.start_stack(admin, name=qa.unique("compression"), connect=True)
        inst = stack["instance"]
        iid = inst["id"]

        ok, _ = harness.poll_until(
            lambda: _instance_snapshot(admin, iid).get("tunnel", {}).get("compressionLevel") == 12, timeout=6.0, interval=0.15,
        )
        self.assertTrue(ok, f"instance snapshot must report compressionLevel=12 initially: {_instance_snapshot(admin, iid).get('tunnel')!r}")
        snap = _instance_snapshot(admin, iid)
        self.assertEqual(snap["tunnel"].get("window"), "512KB", "level 12 maps to a 512KB window")

        resp = admin.patch(f"/api/instances/{iid}", json_body={"compressionLevel": 22})
        self.assertStatus(resp, 200, "running PATCH compressionLevel=22")
        self.assertEqual(resp.json()["compressionLevel"], 22)
        self.assertEqual(resp.json()["status"]["state"], "running", "hot field change must not stop the instance")

        def updated_snapshot() -> bool:
            s = _instance_snapshot(admin, iid)
            return s.get("tunnel", {}).get("compressionLevel") == 22 and s.get("tunnel", {}).get("window") == "4MB"

        ok, last = harness.poll_until(updated_snapshot, timeout=3.0, interval=0.1)
        self.assertTrue(ok, f"snapshot must reflect compressionLevel=22 / window=4MB within ≤2s: {_instance_snapshot(admin, iid).get('tunnel')!r}")

        # A new tunnel handshake (fresh connection) negotiates level 22 in SERVER_AUTH_OK.
        info = probes.probe_tunnel_auth(inst["tunnelPort"], inst["tunnelToken"], client_id="probe-level-22")
        self.assertTrue(info.get("ok"), f"probe handshake must succeed: {info!r}")
        self.assertEqual(info["auth"].get("compressionLevel"), 22,
                         f"SERVER_AUTH_OK.compressionLevel must reflect the new instance level for new connections: {info['auth']!r}")

        # The existing client/tunnel remains connected and functional.
        self.wait_connected(admin, iid, 1, timeout=5.0)
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200, "existing tunnel keeps serving after the PATCH")

        # In-flight SSE continues to completion across another running PATCH (old connection keeps its level).
        sse_result: dict = {}

        def sse_worker() -> None:
            try:
                sse_result["resp"] = http_raw.https_request(inst["proxyPort"], "GET", "/sse?events=4&gapMs=700&id=compress", timeout=20.0)
            except Exception as exc:  # pragma: no cover - diagnostic path
                sse_result["error"] = repr(exc)

        thread = threading.Thread(target=sse_worker, name="sse-across-patch", daemon=True)
        thread.start()
        time.sleep(0.6)
        resp15 = admin.patch(f"/api/instances/{iid}", json_body={"compressionLevel": 15})
        self.assertStatus(resp15, 200, "PATCH compressionLevel=15 while SSE in flight")
        thread.join(timeout=20.0)
        self.assertFalse(thread.is_alive(), "SSE request must finish while a compressionLevel PATCH happens")
        self.assertNotIn("error", sse_result, f"SSE failed across the PATCH: {sse_result.get('error')}")
        sse_resp = sse_result["resp"]
        self.assertStatus(sse_resp, 200, "in-flight SSE must complete with 200 after compressionLevel PATCH")
        expected = b"".join(f"data: {i:02d}\n\n".encode() for i in range(4))
        self.assertEqual(sse_resp.body, expected, "SSE event bytes must be complete and in order despite the hot PATCH")
        self.assertIn("text/event-stream", sse_resp.content_type.lower())

        # Snapshot for level 15 maps to the 1MB window; invalid levels are rejected without changing current level.
        def window_1mb() -> bool:
            s = _instance_snapshot(admin, iid)
            return s.get("tunnel", {}).get("compressionLevel") == 15 and s.get("tunnel", {}).get("window") == "1MB"

        ok, last = harness.poll_until(window_1mb, timeout=3.0, interval=0.1)
        self.assertTrue(ok, f"level 15 maps to window 1MB: {_instance_snapshot(admin, iid).get('tunnel')!r}")
        for bad in (0, 23, "fast", 12.5, True, None):
            resp = admin.patch(f"/api/instances/{iid}", json_body={"compressionLevel": bad})
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn("compressionLevel", fields, f"invalid compressionLevel {bad!r} must name the field")
            self.assertEqual(self.get_instance(admin, iid)["compressionLevel"], 15, "invalid value must not change the level")
        self.assertEqual(self.get_instance(admin, iid)["status"]["state"], "running")