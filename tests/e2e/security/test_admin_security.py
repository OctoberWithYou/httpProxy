"""管理面安全加固 E2E（qa-auth 安全组，管理面部分）：安全响应头/无 CORS、仅 TLS（1.2/1.3）、明文与畸形 HTTP 不崩溃、
管理 JSON 体 >1 MiB → 413、错误响应不泄露内部信息/秘密、未知路由 JSON 404 与 405 Allow。

断言来源：docs/api-contract.md §1.1–§1.3/§4.9、docs/requirements.md R-19/R-138/R-139 与 test-plan §8.9。
"""
from __future__ import annotations

import json
import re
import ssl
import sys
import time
import uuid
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402

VICTIM = "127.0.0.1"
ADMIN_HOST = "::1"
INTERNAL_MARKERS = ("panicked at", ".rs:", "RUST_BACKTRACE", "Traceback (most recent call last)", "PRIVATE KEY")


def _assert_clean_body(case: qa.QaCase, text: str, what: str, extra_forbidden: tuple[str, ...] = ()) -> None:
    for marker in INTERNAL_MARKERS + extra_forbidden:
        case.assertNotIn(marker, text, f"{what}: response must not contain {marker!r}: {text[:300]!r}")


@runner.tag("security", "admin", "p0")
class AdminSurfaceSecurityTest(qa.QaCase):
    """管理面：安全头/无 CORS、TLS-only、畸形输入健壮性、1 MiB 限制、错误不泄露内部信息与 JSON 404/405。"""

    TC_ID = "SEC-ADMIN"
    REQUIREMENTS = ("R-138", "R-139", "R-19")

    def test_security_headers_and_no_cors_on_success_error_static_and_preflight(self):
        server = self.start_api_server()
        admin = self.admin(server)
        anon = server.new_api(login=False)
        responses: list[tuple[str, http_raw.HttpResponse]] = []
        responses.append(("health", anon.get("/api/health")))
        responses.append(("unauth 401", anon.get("/api/instances")))
        responses.append(("unauth unknown 401", anon.get("/api/does-not-exist")))
        responses.append(("auth 200", admin.get("/api/instances")))
        responses.append(("auth unknown 404", admin.get("/api/does-not-exist")))
        responses.append(("405", admin.get("/api/auth/login")))
        responses.append(("422", admin.patch("/api/config", json_body={"logLevel": "verbose"})))
        responses.append(("403", admin.request("PATCH", "/api/config", json_body={"logLevel": "debug"}, csrf=False)))
        responses.append(("409", qa.create_instance(admin, "dup", self.ports.lease(), self.ports.lease(), 9)))
        responses.append(("409b", qa.create_instance(admin, "dup", self.ports.lease(), self.ports.lease(), 9)))
        responses.append(("instance 404", admin.get(f"/api/instances/{uuid.uuid4()}")))
        if self.cfg.web_out.is_dir():
            responses.append(("static root", http_raw.https_get(server.admin_port, "/", host=server.admin_host)))
            responses.append(("static spa route", http_raw.https_get(server.admin_port, "/instances", host=server.admin_host)))
            responses.append(("static missing asset", http_raw.https_get(server.admin_port, "/_next/static/nope-404.js", host=server.admin_host)))
        preflight = admin.request("OPTIONS", "/api/instances", csrf=False, headers=[
            ("Origin", "https://evil.example"), ("Access-Control-Request-Method", "POST"),
            ("Access-Control-Request-Headers", "content-type,x-csrf-token"),
        ])
        responses.append(("preflight", preflight))
        for label, resp in responses:
            qa.assert_security_headers(self, resp, label)
            qa.assert_no_cors_headers(self, resp, label)
            if label == "preflight":
                self.assertNotIn(resp.status, (500,))
        # /api error responses are JSON, never HTML.
        by_label = dict(responses)
        for label in ("unauth 401", "unauth unknown 401", "auth unknown 404", "405", "422", "403", "instance 404"):
            resp = by_label[label]
            self.assertIn("application/json", resp.content_type.lower(), f"{label} must be JSON, got {resp.content_type!r}")
            self.assertNotIn("<html", resp.text()[:200].lower(), f"{label} must not fall back to HTML")
        self.assertEqual(by_label["health"].status, 200)
        self.assertEqual(by_label["auth 200"].status, 200)
        self.assertEqual(by_label["auth unknown 404"].error_code(), "NOT_FOUND")
        self.assertEqual(by_label["unauth unknown 401"].error_code(), "UNAUTHENTICATED")

    def test_admin_port_is_tls_only_and_accepts_only_tls12_tls13(self):
        server = self.start_api_server()
        port = server.admin_port
        # Plaintext HTTP to the TLS port must yield no HTTP response at all.
        reply = http_raw.plaintext_probe("127.0.0.1", port)
        self.assertNotIn(b"HTTP/", reply, f"plaintext HTTP on admin port must not receive an HTTP response, got {reply[:120]!r}")
        raw_reply = http_raw.raw_tcp_exchange("127.0.0.1", port, b"GET /api/health HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n", recv_timeout=1.0)
        self.assertNotIn(b"HTTP/", raw_reply, "plaintext GET must not produce an HTTP response")

        # TLS 1.2 and TLS 1.3 both negotiate (SSLSocket.version() returns strings such as "TLSv1.2").
        v12 = http_raw.tls_version_handshake("127.0.0.1", port, "1.2")
        self.assertEqual(str(v12), "TLSv1.2", f"TLS 1.2 must be supported, negotiated {v12}")
        v13 = http_raw.tls_version_handshake("127.0.0.1", port, "1.3")
        self.assertEqual(str(v13), "TLSv1.3", f"TLS 1.3 must be supported, negotiated {v13}")
        # Legacy protocol versions must fail the handshake.
        for legacy in ("1.0", "1.1"):
            with self.assertRaises((ssl.SSLError, OSError, http_raw.HttpError), msg=f"TLS {legacy} must not negotiate"):
                sock = http_raw.open_tls_socket("127.0.0.1", port, max_tls=legacy, timeout=3.0)
                sock.close()
        # Garbage / truncated / oversized ClientHello never crash the server.
        import os
        for label, payload in (("random", os.urandom(200)), ("truncated hello", b"\x16\x03\x01\x00\x30\x01\x00\x00"),
                               ("oversized hello", b"\x16\x03\x01\xff\xff" + os.urandom(70000))):
            try:
                raw = http_raw.raw_tcp_exchange("127.0.0.1", port, payload, recv_timeout=0.5, max_bytes=4096)
            except OSError:
                raw = b""
            self.assertNotIn(b"panicked at", raw, f"{label}: no panic output")
        self.assertTrue(server.is_running(), "server must survive malformed TLS input")
        self.assertStatus(server.health(), 200, "health over TLS still works after malformed handshakes")
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD), 200, "normal TLS login still works")
        # The certificate is served as TLS peer certificate (non-empty DER).
        der = http_raw.tls_peer_cert_der("127.0.0.1", port)
        self.assertGreater(len(der), 200)

    def test_malformed_http_never_crashes_and_never_returns_5xx_stack(self):
        server = self.start_api_server()
        self.admin(server)
        port = server.admin_port
        payloads: list[tuple[str, bytes]] = [
            ("garbage line", b"GARBAGE\r\n\r\n"),
            ("missing target", b"GET\r\n\r\n"),
            ("incomplete headers", b"GET /api/health HTTP/1.1\r\nHost: x\r\n"),
            ("long request line", b"GET /" + b"a" * 20000 + b" HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
            ("nul in target", b"GET /api/health\x00x HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
            ("huge header", b"GET /api/health HTTP/1.1\r\nHost: x\r\nX-Big: " + b"b" * 70000 + b"\r\nConnection: close\r\n\r\n"),
            ("many headers", b"GET /api/health HTTP/1.1\r\nHost: x\r\n" + b"".join(b"X-H%d: v\r\n" % i for i in range(300)) + b"\r\n"),
        ]
        for label, payload in payloads:
            try:
                raw = http_raw.raw_tls_exchange("127.0.0.1", port, payload, recv_timeout=1.0, max_bytes=65536, shutdown_write=True)
            except (OSError, ssl.SSLError, http_raw.HttpError):
                raw = b""
            text = raw.decode("latin-1", "replace")
            for forbidden in ("panicked at", ".rs:", "RUST_BACKTRACE", "PRIVATE KEY", qa.ADMIN_PASSWORD):
                self.assertNotIn(forbidden, text, f"{label}: malformed request leaked {forbidden!r}")
            if text.startswith("HTTP/"):
                try:
                    status = int(text.split(" ", 2)[1])
                except (IndexError, ValueError) as exc:
                    self.fail(f"{label}: unparsable status line {text[:80]!r}: {exc}")
                self.assertLess(status, 500, f"{label}: malformed HTTP must be 4xx or connection close, got {status}: {text[:200]!r}")
            self.assertTrue(server.is_running(), f"{label}: server process must stay alive")
            self.assertStatus(server.health(), 200, f"{label}: health must still work afterwards")
        self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD), 200, "normal login must still work after malformed inputs")

    def test_management_json_body_over_1mib_returns_413_without_side_effects(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        huge_create = json.dumps({
            "name": "too-big", "proxyPort": p, "tunnelPort": t, "targetHost": "127.0.0.1", "targetPort": 9,
            "padding": "x" * (1024 * 1024 + 64),
        }).encode("utf-8")
        self.assertGreater(len(huge_create), 1024 * 1024)
        resp = admin.request("POST", "/api/instances", body=huge_create, csrf=True,
                             headers=[("Content-Type", "application/json")])
        self.assert_error(resp, 413, "PAYLOAD_TOO_LARGE")
        self.assertEqual(admin.instances(), [], "oversized create must not create an instance")

        huge_patch = (b'{"logLevel":"debug","padding":"' + b"y" * (1024 * 1024 + 64) + b'"}')
        resp2 = admin.request("PATCH", "/api/config", body=huge_patch, csrf=True,
                              headers=[("Content-Type", "application/json")])
        self.assert_error(resp2, 413, "PAYLOAD_TOO_LARGE")
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "info", "oversized config PATCH must not change values")
        self.assertEqual(cfg["values"], qa.DEFAULT_CONFIG)
        # An at-or-below-limit but otherwise valid config PATCH still works (limit is not misapplied).
        small = admin.patch("/api/config", json_body={"logLevel": "debug"})
        self.assertStatus(small, 200, "normal-size PATCH still accepted")
        for resp3 in (resp, resp2):
            _assert_clean_body(self, resp3.text(), "413 body")

    def test_error_responses_never_leak_internals_paths_or_secrets(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        password_marker = "SECRET-PASS-SEC-9f3c"
        responses: list[tuple[str, http_raw.HttpResponse]] = []
        responses.append(("bad credentials", qa.login_raw(server, "admin", password_marker, host=VICTIM)))
        responses.append(("missing csrf", admin.request("PATCH", "/api/config", json_body={"logLevel": "debug"}, csrf=False)))
        responses.append(("unknown instance", admin.get(f"/api/instances/{uuid.uuid4()}")))
        responses.append(("method not allowed", admin.get("/api/auth/login")))
        unique_name = qa.unique("leak-dup")
        self.assertStatus(qa.create_instance(admin, unique_name, self.ports.lease(), self.ports.lease(), 9), 201)
        responses.append(("name conflict", qa.create_instance(admin, unique_name, self.ports.lease(), self.ports.lease(), 9)))
        responses.append(("validation", admin.patch("/api/config", json_body={"logLevel": "verbose", "metricsIntervalSeconds": 0})))
        # 429 IP_BANNED from victim IP, while admin session from ::1 stays valid.
        for _ in range(4):
            qa.login_raw(server, "admin", password_marker, host=VICTIM)
        responses.append(("ip banned", qa.login_raw(server, "admin", password_marker, host=VICTIM)))
        # 500 INTERNAL_ERROR via runtime audit-storage write failure.  The server keeps a persistent append
# handle, so a post-open ACL deny is ineffective on Windows; an exclusive byte-range lock over
# [EOF, EOF+1MiB) makes the next append fail with ERROR_LOCK_VIOLATION (33), then is released.
        audit_file = server.path("audit", "audit.jsonl")
        lock = qa.FileRangeLock(audit_file).acquire()
        self.addCleanup(lock.release)
        try:
            responses.append(("internal error", admin.patch("/api/config", json_body={"logLevel": "debug"})))
        finally:
            lock.release()
        expected = {"bad credentials": 401, "missing csrf": 403, "unknown instance": 404, "method not allowed": 405,
                    "name conflict": 409, "validation": 422, "ip banned": 429, "internal error": 500}
        for label, resp in responses:
            self.assertEqual(resp.status, expected[label], f"{label}: unexpected status {resp.status}: {resp.text()[:200]}")
            self.assertIn("application/json", resp.content_type.lower(), f"{label} must be a JSON error")
            text = resp.text()
            _assert_clean_body(self, text, label, extra_forbidden=(password_marker, qa.ADMIN_PASSWORD, str(server.data_dir)))
            body = resp.json()
            self.assertIsInstance(body.get("error"), dict)
            self.assertIsInstance(body["error"].get("code"), str)
            self.assertIsInstance(body["error"].get("message"), str)
            self.assertFalse(any(k in body for k in ("stack", "trace", "backtrace")), f"{label}: body must not include stack fields")
        self.assertTrue(server.is_running(), "server must remain alive after 500 injection")

    def test_unknown_api_and_method_not_allowed_use_json_envelopes_with_allow(self):
        server = self.start_api_server()
        admin = self.admin(server)
        anon = server.new_api(login=False)
        self.assert_error(anon.get("/api/does-not-exist"), 401, "UNAUTHENTICATED")
        self.assert_error(anon.post("/api/does-not-exist", csrf=False, json_body={}), 401, "UNAUTHENTICATED")
        not_found = admin.get("/api/does-not-exist")
        self.assert_error(not_found, 404, "NOT_FOUND")
        self.assertEqual(set(not_found.json().keys()), {"error"})
        self.assertNotIn("<html", not_found.text()[:200].lower())
        self.assert_error(admin.post("/api/does-not-exist", json_body={}), 404, "NOT_FOUND")

        put_cfg = admin.put("/api/config", json_body={})
        self.assert_error(put_cfg, 405, "METHOD_NOT_ALLOWED")
        allow_cfg = [p.strip().upper() for p in (put_cfg.header("allow") or "").split(",") if p.strip()]
        self.assertTrue({"GET", "PATCH"} <= set(allow_cfg), f"Allow for /api/config must include GET and PATCH, got {allow_cfg}")
        delete_inst = admin.delete("/api/instances")
        self.assert_error(delete_inst, 405, "METHOD_NOT_ALLOWED")
        allow_inst = [p.strip().upper() for p in (delete_inst.header("allow") or "").split(",") if p.strip()]
        self.assertTrue({"GET", "POST"} <= set(allow_inst), f"Allow for /api/instances must include GET and POST, got {allow_inst}")
        get_login = admin.get("/api/auth/login")
        self.assert_error(get_login, 405, "METHOD_NOT_ALLOWED")
        self.assertIn("POST", [p.strip().upper() for p in (get_login.header("allow") or "").split(",")])
        bans_write = admin.patch("/api/bans", json_body={"records": []})
        self.assertIn(bans_write.status, (404, 405))
        self.assertIn(bans_write.error_code(), ("NOT_FOUND", "METHOD_NOT_ALLOWED"))
        audit_delete = admin.delete("/api/audit")
        self.assertIn(audit_delete.status, (404, 405))
        for label, resp in (("404", not_found), ("405 config", put_cfg), ("405 instances", delete_inst), ("405 login", get_login)):
            qa.assert_security_headers(self, resp, label)
            qa.assert_no_cors_headers(self, resp, label)
            self.assertIn("application/json", resp.content_type.lower())