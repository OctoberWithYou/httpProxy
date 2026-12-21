"""TC-C17/D03/D04/D05/D14: tunnel token auth, registration, server-side target, rotation.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-50, R-54, R-55,
R-56, R-95, R-152 (docs/test-plan.md section 7.D and section 8.5).
"""
from __future__ import annotations

import json
import re
import ssl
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
import probes  # noqa: E402
import runner  # noqa: E402
import secret_scan  # noqa: E402

TOKEN_RE = re.compile(r"^[A-Za-z0-9_-]{43}$")


def safe_probe(case: S.ProxyCase, port: int, token: str, client_id: str = "neg") -> dict:
    """Raw pre-auth probe that also treats a bare connection close as rejection."""
    try:
        return probes.probe_tunnel_auth(port, token, client_id=client_id, timeout=3.0)
    except (probes.ProbeError, OSError, ssl.SSLError) as exc:
        return {"ok": False, "kind": "CLOSED", "error": f"{type(exc).__name__}: {exc}"}


def is_tunnel_reject_log(it: dict) -> bool:
    """Calibrated against the final RC log line: level=warn module=tunnel message='tunnel client rejected'.

    Also accepts Chinese/English semantic variants so the assertion checks the event meaning rather
    than one exact sentence (test-plan OPEN-07 log keyword calibration).
    """
    msg = str(it.get("message", ""))
    module = str(it.get("module", "")).lower()
    if re.search(r"(?i)(tunnel client rejected|客户端.*(拒绝|被拒)|令牌.*(拒|失败|无效)|认证.*(拒|失败))", msg):
        return True
    return module == "tunnel" and re.search(r"(?i)(reject|denied|invalid|fail|拒|失败|无效)", msg) is not None


@runner.tag("tunnel", "p1")
class TestD03TokenAuth(S.ProxyCase):
    """TC-D03 (R-54): SERVER_AUTH_OK contract, bad/empty/foreign tokens, client exit code 2, logs redacted."""

    TC_ID = "TC-D03"
    REQUIREMENTS = ("R-54",)

    def test_auth_ok_fields_and_bad_tokens_rejected_without_counting(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        inst_b = self.make_instance(api, target, name=self.next_name("other"))
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]

        info = probes.probe_tunnel_auth(tp, token, client_id="probe-d03", timeout=5.0)
        self.assertTrue(info.get("ok"), f"valid token must authenticate: {info!r}")
        self.assertEqual(info.get("kind"), "SERVER_AUTH_OK")
        auth = info["auth"]
        self.assertEqual(auth["targetScheme"], "http")
        self.assertEqual(auth["targetHost"], "127.0.0.1")
        self.assertEqual(auth["targetPort"], target.port)
        self.assertEqual(auth["compressionLevel"], 12)
        self.assertEqual(auth["heartbeatIntervalSeconds"], 30)
        self.assertEqual(auth["maxRequestBodyBytes"], 67108864)
        self.assertEqual(auth["targetConnectTimeoutMs"], 10000)
        self.assertEqual(auth["targetResponseHeaderTimeoutMs"], 60000)
        self.assertFalse(auth["targetTlsInsecure"])
        self.assertEqual(auth["initialStreamWindowBytes"], 1048576)
        self.assertEqual(auth["maxChunkBytes"], 65536)
        self.assertEqual(auth["trailingBytes"], 0)
        # Closing the raw probe must not leave a phantom online client behind.
        self.wait_connected(api, iid, 0, timeout=3.0)

        bad_tokens = [
            ("wrong", "W" * 43),
            ("empty", ""),
            ("foreign-instance", inst_b["tunnelToken"]),
        ]
        for label, bad in bad_tokens:
            result = safe_probe(self, tp, bad, client_id=f"bad-{label}")
            self.assertFalse(result.get("ok"), f"{label} token must be rejected: {result!r}")
            self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0,
                             f"{label} token must not increase connectedClients")
            self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertEqual(target.stats()["totalRequests"], 0, "rejected auth must never reach the target")

        # Business frame before authentication is ignored/connection closed.
        first_business = probes.raw_tls_send_collect(tp, probes.business_frame_as_first(), timeout=2.5)
        self.assertTrue(first_business.get("closed"),
                        f"pre-auth business frame must cause rejection/close: {first_business!r}")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0)
        self.assertEqual(target.stats()["totalRequests"], 0)

        # Instance remains healthy and accepts a real client with the valid token.
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        client = self.connect_client(api, inst, client_id="d03-real", insecure=True)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        self.assertTrue(client.is_running())

        # Server-side logs mention a rejected authentication and never contain a complete bad token.
        self.wait_log(api, is_tunnel_reject_log, timeout=3.0, what="tunnel auth rejection log entry")
        log_text = "\n".join(str(it.get("message", "")) for it in api.logs(limit=500))
        for _label, bad in bad_tokens:
            if bad:
                self.assertNotIn(bad, log_text, "server logs must not contain the complete rejected token")

    def test_wrong_token_exits_2_redacted_and_correct_token_logs_auth_success(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        wrong = "W" * 43

        started = time.monotonic()
        rc, out, err = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp, "--token", wrong,
             "--insecure", "--client-id", "d03-wrong-token"], timeout=10.0,
        )
        elapsed = time.monotonic() - started
        combined = out + "\n" + err
        self.assertEqual(rc, 2, f"wrong token must exit 2 within 10s, got {rc}; output={combined[:1200]!r}")
        self.assertLessEqual(elapsed, 10.0)
        self.assertRegex(combined, r"(?i)(token|令牌|AUTH_FAILED|auth).{0,60}(reject|denied|invalid|fail|拒|失败|无效)",
                         f"client log should state that the token was rejected: {combined[:1500]!r}")
        self.assertNotIn(wrong, combined, "client logs must not print the complete rejected token")
        self.assertNotIn(token, combined, "client logs must not print the instance token")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0)
        self.assertEqual(target.stats()["totalRequests"], 0)

        client = self.connect_client(api, inst, client_id="d03-ok", insecure=True)
        logs = self.wait_client_log(client, r"(?i)(认证成功|已认证|authenticated|auth(entication)?\s+(ok|success)|已连接|connected)",
                                    timeout=3.0)
        self.assertNotIn(token, logs, "successful auth logs must not echo the token")
        reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(reply, 200)
        self.assertEqual(reply.body, b"0123456789")


@runner.tag("tunnel", "p1")
class TestD04ClientRegistry(S.ProxyCase):
    """TC-D04 (R-55): online client registration, connectedClients 1->2->0, logs carry client-id."""

    TC_ID = "TC-D04"
    REQUIREMENTS = ("R-55",)

    def test_two_clients_register_count_and_logging_then_disconnect_decrements(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]

        first = self.connect_client(api, inst, client_id="alpha-d04", insecure=True, expect_count=1, timeout=2.5)
        second = self.connect_client(api, inst, client_id="beta-d04", insecure=True, expect_count=2, timeout=2.5)
        self.assertTrue(first.is_running() and second.is_running())

        for cid in ("alpha-d04", "beta-d04"):
            self.wait_log(
                api,
                lambda it, cid=cid: (it.get("clientId") == cid or cid in str(it.get("message", "")))
                and re.search(r"(?i)(认证|连接|上线|接入|注册|auth|connect|online|client|已认证)", str(it.get("message", ""))) is not None,
                timeout=3.0, what=f"registration log for client-id {cid}",
            )
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 2)

        first.kill()
        self.wait_connected(api, iid, 1, timeout=2.5)
        self.assertTrue(second.is_running())
        second.kill()
        self.wait_connected(api, iid, 0, timeout=2.5)

    def test_duplicate_client_id_allowed_and_does_not_affect_distribution(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        a = self.connect_client(api, inst, client_id="dup-id", insecure=True, expect_count=1, timeout=2.5)
        b = self.connect_client(api, inst, client_id="dup-id", insecure=True, expect_count=2, timeout=2.5)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        a.kill()
        self.wait_connected(api, iid, 1, timeout=2.5)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200, "remaining duplicate-id client serves")
        self.assertEqual(target.stats()["hits"].get("/ok"), 2)
        self.assertTrue(b.is_running())


@runner.tag("tunnel", "proxy", "p0")
class TestD05TargetServerSide(S.ProxyCase):
    """TC-D05 (R-56/R-152): target comes only from server config; client cannot select it."""

    TC_ID = "TC-D05"
    REQUIREMENTS = ("R-56", "R-152")

    def test_client_cannot_choose_target_and_reconnect_uses_new_server_target(self):
        target1 = self.start_target(name="t1-d05")
        target2 = self.start_target(name="t2-d05")
        server = self.start_server()
        api = self.new_api(server)
        inst_a = self.make_instance(api, target1, start=True)
        inst_b = self.make_instance(api, target2, start=True)
        client_a = self.connect_client(api, inst_a, client_id="d05-a", insecure=True, expect_count=1)
        client_b = self.connect_client(api, inst_b, client_id="d05-b", insecure=True, expect_count=1)
        pid_a = client_a.pid

        # Same client CLI format (no target parameters) -> A only reaches T1, B only T2.
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)
        self.assertEqual(target1.stats()["hits"].get("/ok"), 1)
        self.assertEqual(target2.stats()["hits"].get("/ok", 0), 0)
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=5.0), 200)
        self.assertEqual(target2.stats()["hits"].get("/ok"), 1)
        self.assertEqual(target1.stats()["hits"].get("/ok"), 1)
        self.assertStatus(self.proxy(inst_a, "GET", "/echo?src=a", timeout=5.0), 200)
        self.assertEqual([r["rawTarget"] for r in target1.stats()["requests"]][-1], "/echo?src=a")

        # Stop A, change target on the server, start A again; the SAME client process reconnects
        # and its next request goes to the new target only.
        self.stop_instance(api, inst_a["id"])
        patched = self.patch_instance(api, inst_a["id"], {"targetPort": target2.port})
        self.assertEqual(patched["targetPort"], target2.port)
        self.assertIn(patched["status"]["state"], ("running", "stopped"))
        if patched["status"]["state"] == "running":
            # PATCH of a structural field must be rejected while running; accept either contract-preserving outcome.
            patched = self.patch_instance(api, inst_a["id"], {"targetPort": target2.port})
        self.start_instance(api, inst_a["id"])
        self.wait_connected(api, inst_a["id"], 1, timeout=15.0)
        self.assertTrue(client_a.is_running(), "same client process must stay alive across server-side target change")
        self.assertEqual(client_a.pid, pid_a, "client must not be restarted to pick up the new target")
        before_t1 = target1.stats()["totalRequests"]
        before_t2 = target2.stats()["totalRequests"]
        reply = self.proxy(inst_a, "GET", "/echo?from=new-target", timeout=10.0)
        self.assertStatus(reply, 200, "request after targetPort change and client auto-reconnect")
        self.assertEqual(reply.json()["host"], f"127.0.0.1:{target2.port}")
        self.assertEqual(target1.stats()["totalRequests"], before_t1, "old target T1 must not receive new requests")
        self.assertEqual(target2.stats()["totalRequests"], before_t2 + 1, "new target T2 must receive the request")
        self.assertIn("/echo?from=new-target", [r["rawTarget"] for r in target2.stats()["requests"]])
        self.assertEqual(target1.stats()["hits"].get("/ok"), 1, "old target must not receive any further /ok")
        self.assertTrue(client_b.is_running())

        # Boundary R-152: help has no target/schema/routing/plugin options.
        rc, out, err = self.run_client_cli(["--help"], timeout=10.0)
        text = out + "\n" + err
        self.assertEqual(rc, 0)
        for forbidden in (r"(?<![\w-])--target(?:-host|-port)?\b", r"(?<![\w-])--schema\b",
                          r"(?<![\w-])--host\b", r"(?<![\w-])--route\b", r"(?<![\w-])--plugin\b"):
            self.assertIsNone(re.search(forbidden, text), f"client must not expose {forbidden}")


@runner.tag("tunnel", "instance", "p1")
class TestD14TokenRotation(S.ProxyCase):
    """TC-D14 (R-95): rotate/PATCH token, evict old tunnels, validation, audit & redaction."""

    TC_ID = "TC-D14"
    REQUIREMENTS = ("R-95",)

    def test_rotate_disconnects_old_client_rejects_old_token_and_keeps_other_instance(self):
        target_a = self.start_target(name="ta-d14")
        target_b = self.start_target(name="tb-d14")
        server = self.start_server()
        api = self.new_api(server)
        inst_a = self.make_instance(api, target_a, start=True)
        inst_b = self.make_instance(api, target_b, start=True)
        iid, tp = inst_a["id"], inst_a["tunnelPort"]
        old_token = inst_a["tunnelToken"]
        client_b = self.connect_client(api, inst_b, client_id="d14-b", insecure=True, expect_count=1)

        old_client = self.connect_client(api, inst_a, client_id="d14-old", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)

        rotated = self.rotate_token(api, iid)
        new_token = rotated["tunnelToken"]
        self.assertNotEqual(new_token, old_token)
        self.assertRegex(new_token, TOKEN_RE)
        self.assertEqual(rotated["status"]["state"], "running")
        self.wait_connected(api, iid, 0, timeout=2.5)

        # Old client is evicted and exits with code 2 within 10s.
        rc = old_client.wait(timeout=10.5)
        if rc is None:
            old_client.kill()
            self.fail(f"old client did not exit after rotation; logs=\n{old_client.logs(4000)}")
        self.assertEqual(rc, 2, f"old client must exit 2 after token rotation, got {rc}; logs=\n{old_client.logs(4000)}")
        old_logs = old_client.logs(50000)
        self.assertNotIn(old_token, old_logs)
        self.assertNotIn(new_token, old_logs)

        # Old token rejects new connections; new token works.
        old_probe = safe_probe(self, tp, old_token, client_id="d14-oldprobe")
        self.assertFalse(old_probe.get("ok"), f"old token must be rejected after rotate: {old_probe!r}")
        new_probe = probes.probe_tunnel_auth(tp, new_token, client_id="d14-newprobe", timeout=5.0)
        self.assertTrue(new_probe.get("ok"), f"new token should authenticate: {new_probe!r}")
        self.wait_connected(api, iid, 0, timeout=3.0)

        new_client = self.connect_client(api, inst_a, client_id="d14-new", insecure=True, expect_count=1,
                                         token=new_token)
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200, "request via rotated token")
        self.assertEqual(target_a.stats()["hits"].get("/ok"), 2)

        # Invalid PATCH tokens are rejected atomically and do not disturb the live tunnel.
        for bad in ("abc", "bad token!", "A" * 129):
            resp = api.patch(f"/api/instances/{iid}", json_body={"tunnelToken": bad})
            self.assertStatus(resp, 422, f"invalid tunnelToken {bad[:12]!r}")
            body = resp.json()
            self.assertEqual(body["error"]["code"], "VALIDATION_FAILED")
            fields = {d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)}
            self.assertIn("tunnelToken", fields, f"details should name tunnelToken: {body!r}")
        current = self.get_instance(api, iid)
        self.assertEqual(current["tunnelToken"], new_token, "invalid PATCH must not change the token")
        self.assertEqual(current["status"]["connectedClients"], 1, "invalid PATCH must not drop the live tunnel")
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)

        # Instance B, its token and its client are unaffected.
        self.assertEqual(self.get_instance(api, inst_b["id"])["status"]["connectedClients"], 1)
        self.assertTrue(client_b.is_running())
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=5.0), 200)

        # Audit records instance.token.rotate with rotated=true and no token material.
        events = api.audit(action="instance.token.rotate")
        matched = [e for e in events if e.get("target") == f"instance:{iid}" and e.get("result") == "success"]
        self.assertTrue(matched, f"missing instance.token.rotate success audit: {events!r}")
        self.assertTrue((matched[0].get("detail") or {}).get("rotated") is True, f"detail must say rotated=true: {matched[0]!r}")
        audit_text = json.dumps(events, ensure_ascii=False)
        self.assertNotIn(old_token, audit_text, "audit events must not contain old token")
        self.assertNotIn(new_token, audit_text, "audit events must not contain new token")

        # Logs, audit storage and metrics never contain the token literals.
        secrets_list = [old_token, new_token, inst_b["tunnelToken"]]
        for rel in (("logs", "server.log"), ("audit", "audit.jsonl")):
            path = server.path(*rel)
            if path.exists():
                hits = secret_scan.scan_file(path, secrets_list)
                self.assertEqual(hits, [], f"{rel} contains token plaintext")
        self.assertEqual(secret_scan.scan_bytes(json.dumps(api.snapshot()).encode("utf-8"), secrets_list), [])
        self.assertEqual(secret_scan.scan_bytes(json.dumps(api.get("/api/config").json()).encode("utf-8"), secrets_list), [])
        self.assertTrue(new_client.is_running())

    def test_patch_custom_token_and_combined_update_rotates_and_audits_changed_fields(self):
        target_a = self.start_target(name="ta-d14b")
        target_b = self.start_target(name="tb-d14b")
        server = self.start_server()
        api = self.new_api(server)
        inst_a = self.make_instance(api, target_a, start=True)
        inst_b = self.make_instance(api, target_b, start=True)
        iid, tp = inst_a["id"], inst_a["tunnelPort"]
        old_token = inst_a["tunnelToken"]
        client_b = self.connect_client(api, inst_b, client_id="d14b-b", insecure=True, expect_count=1)
        old_client = self.connect_client(api, inst_a, client_id="d14b-old", insecure=True, expect_count=1)

        custom_1 = "Custom_Token_0123456789ab"
        self.assertTrue(16 <= len(custom_1) <= 128, "custom token within the 16..128 contract range")
        patched = self.patch_instance(api, iid, {"tunnelToken": custom_1})
        self.assertEqual(patched["tunnelToken"], custom_1)
        self.wait_connected(api, iid, 0, timeout=2.5)
        rc = old_client.wait(timeout=10.5)
        if rc is None:
            old_client.kill()
            self.fail("old client did not exit after PATCH token change")
        self.assertEqual(rc, 2)

        rejected = safe_probe(self, tp, old_token, client_id="d14b-oldprobe")
        self.assertFalse(rejected.get("ok"), f"old token must no longer authenticate: {rejected!r}")
        self.wait_connected(api, iid, 0, timeout=2.0)
        client_1 = self.connect_client(api, inst_a, client_id="d14b-c1", insecure=True, expect_count=1,
                                       token=custom_1)
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)

        # Rotate again via PATCH together with another hot field -> token.rotate + instance.update.changedFields.
        custom_2 = "Rotated_Token_ABCDEFGH12345"
        self.assertTrue(16 <= len(custom_2) <= 128, "custom token within the 16..128 contract range")
        patched2 = self.patch_instance(api, iid, {"tunnelToken": custom_2, "compressionLevel": 5})
        self.assertEqual(patched2["tunnelToken"], custom_2)
        self.assertEqual(patched2["compressionLevel"], 5)
        self.wait_connected(api, iid, 0, timeout=2.5)
        rc2 = client_1.wait(timeout=10.5)
        if rc2 is None:
            client_1.kill()
            self.fail("client did not exit after combined PATCH token rotation")
        self.assertEqual(rc2, 2)

        events_rotate = api.audit(action="instance.token.rotate")
        self.assertGreaterEqual(len([e for e in events_rotate if e.get("target") == f"instance:{iid}"]), 2,
                                f"expected one token.rotate audit per token change: {events_rotate!r}")
        all_events = api.audit(limit=500)
        update_events = [e for e in all_events if e.get("action") == "instance.update" and e.get("target") == f"instance:{iid}"]
        self.assertTrue(update_events, f"missing instance.update audit for combined PATCH: {all_events!r}")
        changed = (update_events[0].get("detail") or {}).get("changedFields") or []
        self.assertIn("compressionLevel", changed, f"changedFields should include compressionLevel: {update_events[0]!r}")
        audit_text = json.dumps(all_events, ensure_ascii=False)
        for secret in (old_token, custom_1, custom_2):
            self.assertNotIn(secret, audit_text, "audit must not contain any token literal")
        for event in events_rotate + update_events:
            detail = event.get("detail") or {}
            self.assertNotIn("tunnelToken", {k for k, v in detail.items() if isinstance(v, str) and v not in ("changed",)})

        new_probe = probes.probe_tunnel_auth(tp, custom_2, client_id="d14b-newprobe", timeout=5.0)
        self.assertTrue(new_probe.get("ok"), f"custom token should authenticate: {new_probe!r}")
        self.assertEqual(new_probe["auth"]["compressionLevel"], 5, "new tunnel must negotiate updated compressionLevel")
        self.wait_connected(api, iid, 0, timeout=3.0)
        client_2 = self.connect_client(api, inst_a, client_id="d14b-c2", insecure=True, expect_count=1,
                                       token=custom_2)
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)

        # Only A is affected; B remains untouched.
        self.assertEqual(self.get_instance(api, inst_b["id"])["status"]["connectedClients"], 1)
        self.assertTrue(client_b.is_running())
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=5.0), 200)
        for rel in (("logs", "server.log"), ("audit", "audit.jsonl")):
            path = server.path(*rel)
            if path.exists():
                self.assertEqual(secret_scan.scan_file(path, [old_token, custom_1, custom_2]), [],
                                 f"{rel} must not contain token plaintext")
        self.assertTrue(client_2.is_running())


@runner.tag("tunnel", "p1")
class TestC17InstanceTokenBinding(S.ProxyCase):
    """TC-C17 (R-50): tokens are bound to one instance; rotation evicts only that instance's tunnels."""

    TC_ID = "TC-C17"
    REQUIREMENTS = ("R-50",)

    def test_tokens_bound_to_instance_and_rotation_only_affects_that_instance(self):
        target_a = self.start_target(name="ta-c17")
        target_b = self.start_target(name="tb-c17")
        server = self.start_server()
        api = self.new_api(server)
        inst_a = self.make_instance(api, target_a, start=True)
        inst_b = self.make_instance(api, target_b, start=True)
        iid_a, tp_a, token_a = inst_a["id"], inst_a["tunnelPort"], inst_a["tunnelToken"]
        iid_b, token_b = inst_b["id"], inst_b["tunnelToken"]
        client_b = self.connect_client(api, inst_b, client_id="c17-b", insecure=True, expect_count=1)
        self.assertEqual(self.get_instance(api, iid_a)["status"]["connectedClients"], 0)

        # B's token cannot authenticate to A's tunnelPort (raw probe + real CLI).
        cross = safe_probe(self, tp_a, token_b, client_id="c17-cross")
        self.assertFalse(cross.get("ok"), f"B's token must be rejected on A: {cross!r}")
        rc, out, err = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp_a, "--token", token_b,
             "--insecure", "--client-id", "c17-cross-cli"], timeout=10.0,
        )
        self.assertEqual(rc, 2, f"client with another instance's token must exit 2: {out + err!r}")
        self.assertNotIn(token_b, out + err, "rejected token must not be echoed in logs")
        self.assertEqual(self.get_instance(api, iid_a)["status"]["connectedClients"], 0, "A count must stay 0 after rejected auth")
        self.assertEqual(self.get_instance(api, iid_b)["status"]["connectedClients"], 1)
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=5.0), 200)

        # Random and empty tokens are rejected too; instances stay running/healthy.
        for bad in ("R" * 43, "", "x"):
            result = safe_probe(self, tp_a, bad, client_id="c17-random")
            self.assertFalse(result.get("ok"), f"bad token {bad[:4]!r} must be rejected: {result!r}")
        rc2, out2, err2 = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp_a, "--token", "R" * 43,
             "--insecure", "--client-id", "c17-random-cli"], timeout=10.0,
        )
        self.assertEqual(rc2, 2, f"random token CLI must exit 2: {out2 + err2!r}")
        self.assertEqual(self.get_instance(api, iid_a)["status"]["state"], "running")
        self.assertEqual(self.get_instance(api, iid_a)["status"]["connectedClients"], 0)
        self.assertEqual(self.get_instance(api, iid_b)["status"]["connectedClients"], 1)
        self.assertEqual(target_a.stats()["totalRequests"], 0, "no rejected auth may reach target A")

        # Server logs record failed tunnel authentication without any token plaintext.
        self.wait_log(api, is_tunnel_reject_log, timeout=3.0, what="failed tunnel auth log")
        log_path = server.path("logs", "server.log")
        if log_path.exists():
            self.assertEqual(secret_scan.scan_file(log_path, [token_a, token_b, "R" * 43]), [],
                             "server log must not contain token literals")
        audit_path = server.path("audit", "audit.jsonl")
        if audit_path.exists():
            self.assertEqual(secret_scan.scan_file(audit_path, [token_a, token_b]), [],
                             "audit must not contain tunnel token literals")

        # Valid A token connects and A serves.
        client_a = self.connect_client(api, inst_a, client_id="c17-a", insecure=True, expect_count=1)
        self.assertEqual(self.get_instance(api, iid_a)["status"]["connectedClients"], 1)
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)
        self.assertEqual(self.get_instance(api, iid_b)["status"]["connectedClients"], 1)

        # Rotate A: old A tunnel is evicted, B's tunnel/token are unaffected, new A token works.
        rotated = self.rotate_token(api, iid_a)
        new_a = rotated["tunnelToken"]
        self.assertNotEqual(new_a, token_a)
        self.wait_connected(api, iid_a, 0, timeout=2.5)
        rc_old = client_a.wait(timeout=10.5)
        if rc_old is None:
            client_a.kill()
            self.fail("old A client did not exit after rotation")
        self.assertEqual(rc_old, 2)
        old_probe = safe_probe(self, tp_a, token_a, client_id="c17-old")
        self.assertFalse(old_probe.get("ok"), f"old A token must be rejected: {old_probe!r}")
        self.assertEqual(self.get_instance(api, iid_b)["status"]["connectedClients"], 1,
                         "rotating A must not disturb B's online client")
        self.assertTrue(client_b.is_running())
        self.assertStatus(self.proxy(inst_b, "GET", "/ok", timeout=5.0), 200)

        new_probe = probes.probe_tunnel_auth(tp_a, new_a, client_id="c17-newprobe", timeout=5.0)
        self.assertTrue(new_probe.get("ok"))
        self.wait_connected(api, iid_a, 0, timeout=3.0)
        new_client = self.connect_client(api, inst_a, client_id="c17-new", insecure=True, expect_count=1,
                                         token=new_a)
        self.assertStatus(self.proxy(inst_a, "GET", "/ok", timeout=5.0), 200)
        self.assertTrue(new_client.is_running())
        for path in (server.path("logs", "server.log"), server.path("audit", "audit.jsonl")):
            if path.exists():
                self.assertEqual(secret_scan.scan_file(path, [token_a, new_a, token_b]), [],
                                 f"{path.name} must not contain rotated token plaintext")


if __name__ == "__main__":
    unittest.main(verbosity=2)
