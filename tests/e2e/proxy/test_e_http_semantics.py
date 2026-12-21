"""TC-E01..E07: proxy entry HTTPS-only, single-target routing, methods, request/response
fidelity, opaque encodings and large-body basics.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-66, R-67, R-68, R-69,
R-70, R-71, R-72, R-146, R-147 (docs/test-plan.md section 7.E and section 8.6).
"""
from __future__ import annotations

import gzip
import json
import random
import ssl
import sys
import time
import unittest
import zlib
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

GZIP_PLAIN = b"httpx-gzip-payload-" * 64
SSE_EVENT_BYTES = lambda i: f"data: {i:02d}\n\n".encode("ascii")  # noqa: E731


@runner.tag("proxy", "p0")
class TestE01HttpsOnlyEntry(S.ProxyCase):
    """TC-E01 (R-66): proxyPort is HTTPS-only, independent from the admin entry/cookies."""

    TC_ID = "TC-E01"
    REQUIREMENTS = ("R-66",)

    def test_https_forwarding_without_cookie_plaintext_silent_and_tls_versions(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        pp = inst["proxyPort"]
        client = self.connect_client(api, inst, client_id="e01-main", insecure=True, expect_count=1)

        # No management cookie is sent; forwarding still works over verified-less TLS to proxyPort.
        reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(reply, 200, "HTTPS proxy request without any admin cookie")
        self.assertEqual(reply.body, b"0123456789")
        self.assertEqual(reply.header("x-target"), "ok")

        # Plaintext HTTP to proxyPort yields no HTTP bytes at all.
        raw = http_raw.plaintext_probe("127.0.0.1", pp, recv_timeout=1.0)
        self.assertNotIn(b"HTTP/", raw, f"proxyPort answered plaintext HTTP: {raw[:200]!r}")
        # A TLS alert record (content type 0x15) is the expected non-HTTP reaction to plaintext bytes;
        # contract R-66 only forbids any HTTP response ("无任何 HTTP 响应").
        if raw:
            self.assertEqual(raw[:1], b"\x15", f"plaintext to proxyPort produced non-TLS-alert bytes: {raw[:200]!r}")

        # TLS 1.2 and 1.3 work; TLS 1.0/1.1 are refused.
        for version, expected in (("1.2", ("TLSv1.2", ssl.TLSVersion.TLSv1_2)),
                                  ("1.3", ("TLSv1.3", ssl.TLSVersion.TLSv1_3))):
            got = http_raw.tls_version_handshake("127.0.0.1", pp, version, timeout=3.0)
            self.assertIn(got, expected, f"proxyPort negotiated {got!r} for TLS {version}")
        for version in ("1.0", "1.1"):
            with self.assertRaises((ssl.SSLError, OSError, http_raw.HttpError),
                                   msg=f"TLS {version} must not be accepted on proxyPort"):
                http_raw.tls_version_handshake("127.0.0.1", pp, version, timeout=2.5)

        # Proxy and admin entries remain independent and alive.
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        self.assertStatus(api.get("/api/instances"), 200)
        self.assertTrue(client.is_running())

    def test_proxy_keeps_working_when_source_ip_is_banned_on_admin_entry(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="e01-banned", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)

        # Ban 127.0.0.1 on the admin login guard (4x401 then 429 at the 5th failure).
        bad = S.AdminApi(server.admin_port)
        codes = []
        for _ in range(5):
            r = bad.login(username="admin", password="definitely-wrong-password")
            codes.append(r.status)
        self.assertEqual(codes, [401, 401, 401, 401, 429], f"expected ban sequence, got {codes!r}")
        self.assertStatus(api.get("/api/instances"), 401, "ban must invalidate admin sessions")

        # Data plane from the same source IP is not affected by the admin-entry ban.
        reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(reply, 200, "proxy traffic from an IP banned on admin entry must still work")
        self.assertEqual(reply.body, b"0123456789")
        self.assertEqual(target.stats()["hits"].get("/ok"), 2)
        self.assertTrue(client.is_running())
        # Instance state via a fresh session is impossible from the banned IP; tunnel still delivers traffic.
        self.assertStatus(self.proxy(inst, "GET", "/echo", timeout=5.0), 200)
        self.assertEqual(target.stats()["hits"].get("/echo"), 1)


@runner.tag("proxy", "p0")
class TestE02SingleTargetAndPathFidelity(S.ProxyCase):
    """TC-E02 (R-67/R-147): fixed server-side target, verbatim raw target, no open proxy, no multi-target fields."""

    TC_ID = "TC-E02"
    REQUIREMENTS = ("R-67", "R-147")

    def test_raw_request_target_with_encoded_slashes_dot_segments_and_queries_is_preserved(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        pp = inst["proxyPort"]
        self.connect_client(api, inst, client_id="e02-paths", insecure=True, expect_count=1)
        authority = f"127.0.0.1:{target.port}"
        paths = [
            "/echo%2F1//a/../b?x=%20&x=2&y=",
            "/echo%2f1/./c/../d?x=1&x=2&y=",
            "/echo/a/b/?",
            "/echo?x=",
            "/echo?x=1&x=2&y=",
            "/echo/end?q=%2F%2f&empty=&flag",
        ]
        for path in paths:
            reply = http_raw.https_request(pp, "GET", path, timeout=6.0)
            self.assertStatus(reply, 200, f"echo for raw target {path!r}")
            data = reply.json()
            self.assertEqual(data["rawTarget"], path, f"raw target was normalized/altered: sent={path!r} got={data['rawTarget']!r}")
            self.assertEqual(data["method"], "GET")
            self.assertEqual(data["host"], authority, f"Host must be rewritten to configured target authority for {path!r}")
        records = target.stats()["requests"]
        self.assertEqual([r["rawTarget"] for r in records], paths, "target did not receive raw targets verbatim/in order")

        # A verbatim raw TLS request (not going through an HTTP client library) behaves identically.
        raw_target = "/echo%2Fraw//x/../y?A=%2f&a=1&e="
        payload = http_raw.build_request_bytes("GET", raw_target, [("Host", f"evil.example:{pp}")], None, close=True)
        raw = http_raw.raw_tls_exchange("127.0.0.1", pp, payload, recv_timeout=3.0)
        self.assertTrue(raw.startswith(b"HTTP/1.1 200"), f"raw request failed: {raw[:300]!r}")
        self.assertIn(f'"rawTarget":"{raw_target}"'.encode("utf-8"), raw.replace(b" ", b""),
                      f"raw target not preserved in raw echo response: {raw[:600]!r}")
        self.assertEqual(target.stats()["requests"][-1]["rawTarget"], raw_target)
        self.assertEqual(target.stats()["requests"][-1]["host"], authority)

    def test_absolute_form_host_and_forwarded_headers_do_not_change_target_or_add_headers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        pp = inst["proxyPort"]
        iid = inst["id"]
        self.connect_client(api, inst, client_id="e02-open", insecure=True, expect_count=1)
        authority = f"127.0.0.1:{target.port}"

        # (1) absolute-form URI with a foreign authority: only path+query is forwarded to the configured target.
        r1 = self.proxy(inst, "GET", "https://evil.example:444/echo/abs/path?q=1",
                        headers=[("Host", "evil.example:444")], timeout=6.0)
        self.assertStatus(r1, 200, "absolute-form request routed to configured target")
        d1 = r1.json()
        self.assertEqual(d1["rawTarget"], "/echo/abs/path?q=1", "absolute-form must forward path+query only")
        self.assertEqual(d1["host"], authority, "Host must be rewritten to configured target authority")
        names1 = [k.lower() for k, _ in d1["headers"]]
        for added in ("x-forwarded-for", "x-forwarded-proto", "x-forwarded-host", "forwarded", "x-real-ip"):
            self.assertNotIn(added, names1, f"proxy must not add {added}: {d1['headers']!r}")

        # (2) Host + X-Forwarded-Host injection does not route elsewhere; caller headers pass through unchanged.
        r2 = self.proxy(inst, "GET", "/echo?host=inj",
                        headers=[("Host", "evil.example"), ("X-Forwarded-Host", "evil.example"),
                                 ("X-Forwarded-For", "9.9.9.9")], timeout=6.0)
        self.assertStatus(r2, 200)
        d2 = r2.json()
        self.assertEqual(d2["rawTarget"], "/echo?host=inj")
        self.assertEqual(d2["host"], authority)
        self.assertEqual(S.same_headers(d2["headers"], "x-forwarded-host"), ["evil.example"])
        self.assertEqual(S.same_headers(d2["headers"], "x-forwarded-for"), ["9.9.9.9"])
        names2 = [k.lower() for k, _ in d2["headers"]]
        self.assertNotIn("x-forwarded-proto", names2, "proxy must not add X-Forwarded-Proto")
        self.assertEqual(names2.count("x-forwarded-for"), 1, "caller XFF must be forwarded once, not duplicated")
        self.assertEqual(names2.count("x-forwarded-host"), 1)

        # (3) A foreign absolute-form path that does not exist on the configured target is a target 404
        #     (proves the request went to our target, not to evil.example:444).
        r3 = self.proxy(inst, "GET", "https://evil.example:444/abs/path?q=1",
                        headers=[("Host", "evil.example")], timeout=6.0)
        self.assertStatus(r3, 404, "unknown path on configured target")
        self.assertEqual(r3.json().get("rawTarget"), "/abs/path?q=1")
        stats = target.stats()
        self.assertEqual(stats["totalRequests"], 3, f"all three requests must reach the configured target: {stats['hits']!r}")
        self.assertEqual(stats["requests"][2]["host"], authority)
        self.assertEqual(stats["connections"], 3, "only the configured target host was contacted")

        # (4) Boundary R-147: instance/config model has a single fixed target, no multi-target routing fields.
        inst_view = self.get_instance(api, iid)
        for forbidden in ("upstreams", "targets", "routes", "hostRouting", "pathPrefix", "loadBalancing", "targetPool"):
            self.assertNotIn(forbidden, inst_view, f"instance must not expose multi-target field {forbidden}")
        cfg = api.get("/api/config").json()
        self.assertEqual(len(cfg["values"]), 15, f"server config must stay at the fixed 15 writable fields: {sorted(cfg['values'])!r}")
        for forbidden in ("upstreams", "routes", "hostRouting", "pathPrefix", "targets", "loadBalancing"):
            self.assertNotIn(forbidden, cfg["values"])
        reject = api.post("/api/instances", json_body={
            "name": self.next_name("multi-target"), "proxyPort": self.ports.lease(dual=True),
            "tunnelPort": self.ports.lease(dual=True), "targetHost": "127.0.0.1", "targetPort": target.port,
            "upstreams": [{"host": "127.0.0.1", "port": target.port}],
        })
        self.assertStatus(reject, 422, "unknown multi-target field must be rejected")
        self.assertEqual(reject.json()["error"]["code"], "VALIDATION_FAILED")
        fields = {d.get("field") for d in reject.json()["error"].get("details", []) if isinstance(d, dict)}
        self.assertIn("upstreams", fields)


@runner.tag("proxy", "p0")
class TestE03Methods(S.ProxyCase):
    """TC-E03 (R-68/R-146): seven supported methods; CONNECT/TRACE/BREW -> 405 with Allow; never an open proxy."""

    TC_ID = "TC-E03"
    REQUIREMENTS = ("R-68", "R-146")

    def test_supported_method_matrix_forwarded_with_expected_semantics(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e03-methods", insecure=True, expect_count=1)
        methods = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE", "OPTIONS"]
        for method in methods:
            body = b"method-body" if method in ("POST", "PUT", "PATCH") else None
            reply = self.proxy(inst, method, "/echo", body=body, timeout=6.0)
            self.assertStatus(reply, 200, f"method {method}")
            if method == "HEAD":
                self.assertEqual(reply.body, b"", "HEAD response must not carry a body")
                self.assertIn("application/json", (reply.header("content-type") or "").lower())
                cl = reply.header("content-length")
                self.assertIsNotNone(cl, "HEAD should preserve target Content-Length")
                self.assertGreater(int(cl), 0)
            else:
                data = reply.json()
                self.assertEqual(data["method"], method, f"target saw wrong method for {method}")
                self.assertEqual(data["rawTarget"], "/echo")
                if body is not None:
                    self.assertEqual(data["bodyLen"], len(body))
                    self.assertEqual(data["bodySha256"], S.sha256_hex(body))
        stats = target.stats()
        self.assertEqual(stats["hits"].get("/echo"), 7, f"all seven methods must reach target exactly once: {stats['hits']!r}")
        self.assertEqual([r["method"] for r in stats["requests"]], methods)

    def test_connect_trace_and_unknown_methods_are_405_without_target_contact(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e03-reject", insecure=True, expect_count=1)

        allow_expected = "GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS"
        attempts = [
            ("CONNECT", "evil.example:443", [("Host", "evil.example:443")]),
            ("TRACE", "/echo", []),
            ("BREW", "/echo", []),
            ("CONNECT", "127.0.0.1:9", [("Host", "127.0.0.1:9")]),
        ]
        for method, request_target, headers in attempts:
            reply = self.proxy(inst, method, request_target, headers=headers or None, timeout=6.0)
            self.assert_proxy_error(reply, 405, "METHOD_NOT_ALLOWED")
            allow = reply.header("allow")
            self.assertIsNotNone(allow, f"{method}: 405 must carry Allow header")
            self.assertEqual(", ".join(p.strip() for p in allow.split(",")), allow_expected,
                             f"{method}: Allow header mismatch: {allow!r}")
        stats = target.stats()
        self.assertEqual(stats["totalRequests"], 0, "rejected methods must never be forwarded")
        self.assertEqual(stats["connections"], 0, "CONNECT/TRACE/BREW must not open any target connection")
        self.assertEqual(self.get_instance(api, inst["id"])["status"]["state"], "running")
        # Proxy is still healthy: a supported method reaches the no-client/dispatch path (client is online -> target gets /ok).
        reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
        self.assertStatus(reply, 200, "normal request after rejected methods")
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)


@runner.tag("proxy", "p0")
class TestE04RequestBodies(S.ProxyCase):
    """TC-E04 (R-69): binary body/hash fidelity, chunked decoding, empty bodies, buffering, requestBytes."""

    TC_ID = "TC-E04"
    REQUIREMENTS = ("R-69",)

    def test_binary_1mib_post_preserved_with_correct_content_length(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e04-big", insecure=True, expect_count=1)
        body = S.rand_bytes(1 << 20, 41)
        reply = self.proxy(inst, "POST", "/echo", headers=[("Content-Type", "application/octet-stream")],
                           body=body, timeout=25.0)
        self.assertStatus(reply, 200, "1 MiB binary POST /echo")
        data = reply.json()
        self.assertEqual(data["method"], "POST")
        self.assertEqual(data["rawTarget"], "/echo")
        self.assertEqual(data["bodyLen"], len(body))
        self.assertEqual(data["bodySha256"], S.sha256_hex(body), "1 MiB binary body corrupted")
        self.assertEqual(S.same_headers(data["headers"], "content-length"), [str(len(body))],
                         f"target must see Content-Length={len(body)}: {data['headers']!r}")
        record = target.stats()["requests"][-1]
        self.assertEqual(record["bodyLen"], len(body))
        self.assertEqual(record["bodySha256"], S.sha256_hex(body))

    def test_chunked_binary_request_decoded_and_forwarded_faithfully(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e04-chunked", insecure=True, expect_count=1)
        chunks = [b"\x00\xff" * 128, bytes(range(256)), S.rand_bytes(5000, 7), b"\x00", b"tail"]
        expected = b"".join(chunks)
        encoded = http_raw.chunked_body(chunks)
        reply = self.proxy(inst, "POST", "/hash", headers=[("Transfer-Encoding", "chunked"),
                                                           ("Content-Type", "application/octet-stream")],
                           body=encoded, timeout=10.0)
        self.assertStatus(reply, 200, "chunked POST /hash")
        data = reply.json()
        self.assertEqual(data["len"], len(expected), "chunked request body length mismatch")
        self.assertEqual(data["sha256"], S.sha256_hex(expected), "chunked request body bytes corrupted")
        record = target.stats()["requests"][-1]
        self.assertEqual(record["bodyLen"], len(expected))
        self.assertEqual(record["bodySha256"], S.sha256_hex(expected))

    def test_empty_bodies_zero_bytes_and_request_not_forwarded_before_body_complete(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp = inst["id"], inst["proxyPort"]
        self.enable_fast_metrics(api, 1)
        self.connect_client(api, inst, client_id="e04-empty", insecure=True, expect_count=1)
        baseline = harness.quiesce(api, timeout=20.0, interval=0.15)
        base_totals = dict(baseline["totals"])

        r_post = self.proxy(inst, "POST", "/echo", body=b"", timeout=5.0)
        self.assertStatus(r_post, 200, "POST with Content-Length: 0")
        self.assertEqual(r_post.json()["bodyLen"], 0)
        # The proxy strips Content-Length and the HTTP stack rebuilds it; an empty POST body may arrive
        # with either Content-Length: 0 or no Content-Length header, but the received body length is 0.
        r_get = self.proxy(inst, "GET", "/echo", timeout=5.0)
        self.assertStatus(r_get, 200, "GET without body")
        self.assertEqual(r_get.json()["bodyLen"], 0)
        self.assertEqual(target.stats()["totalRequests"], 2)
        snap = self.wait_totals(api, base_totals, {"http.requests": 2, "requests.completed": 2, "http.requestBytes": 0},
                                instance_id=iid, timeout=12.0, what="empty-body request metrics")
        self.assertEqual(snap["totals"]["http.requestBytes"] - base_totals["http.requestBytes"], 0,
                         "empty request bodies must add zero to http.requestBytes")

        # First version buffers the whole request body before forwarding: target sees nothing while half the body is missing.
        body = S.rand_bytes(1000, 99)
        sock = http_raw.open_tls_socket("127.0.0.1", pp, timeout=8.0)
        try:
            head = (f"POST /echo HTTP/1.1\r\nHost: 127.0.0.1:{pp}\r\nContent-Type: application/octet-stream\r\n"
                    f"Content-Length: {len(body)}\r\nConnection: close\r\n\r\n").encode("latin-1")
            sock.sendall(head + body[:500])
            time.sleep(0.45)
            self.assertEqual(target.stats()["totalRequests"], 2,
                             "target received the request before the proxy had read the complete body")
            sock.sendall(body[500:])
            sock.settimeout(8.0)
            received = bytearray()
            while True:
                try:
                    chunk = sock.recv(65536)
                except socket_timeout_types():
                    break
                if not chunk:
                    break
                received.extend(chunk)
        finally:
            sock.close()
        raw = bytes(received)
        self.assertTrue(raw.startswith(b"HTTP/1.1 200"), f"incomplete-then-completed POST failed: {raw[:300]!r}")
        compact = raw.replace(b" ", b"")
        self.assertIn(b'"bodyLen":1000', compact, f"proxied body length wrong: {raw[:600]!r}")
        self.assertIn(S.sha256_hex(body).encode("ascii"), raw, "proxied body hash mismatch after buffered upload")
        self.assertEqual(target.stats()["totalRequests"], 3)
        self.assertEqual(target.stats()["requests"][-1]["bodySha256"], S.sha256_hex(body))


def socket_timeout_types():
    import socket as _socket
    return (_socket.timeout, TimeoutError)


@runner.tag("proxy", "p1")
class TestE05RequestHeaders(S.ProxyCase):
    """TC-E05 (R-70): hop-by-hop/restricted request headers stripped, custom/multi/auth headers verbatim, Host rewritten."""

    TC_ID = "TC-E05"
    REQUIREMENTS = ("R-70",)

    def test_request_header_filter_and_preservation(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e05-hdrs", insecure=True, expect_count=1)
        sent_headers = [
            ("X-Custom", "a"),
            ("X-Multi", "1"),
            ("X-Multi", "2"),
            ("X-Dup", "d1"),
            ("X-Dup", "d2"),
            ("Authorization", "Bearer t"),
            ("Connection", "X-Hop, X-Hop2"),
            ("X-Hop", "drop"),
            ("X-Hop2", "drop2"),
            ("Proxy-Connection", "keep-alive"),
            ("Keep-Alive", "timeout=5"),
            ("Upgrade", "websocket"),
            ("TE", "trailers"),
            ("Trailer", "X-Trailer"),
            ("Proxy-Authorization", "Basic x"),
            ("X-Forwarded-For", "9.9.9.9"),
            ("X-Forwarded-Host", "caller.example"),
            ("Cookie", "a=b"),
            ("Accept-Encoding", "gzip"),
            ("Content-Type", "application/json"),
        ]
        reply = self.proxy(inst, "GET", "/echo", headers=sent_headers, timeout=6.0)
        self.assertStatus(reply, 200, "echo with rich request headers")
        data = reply.json()
        self.assertEqual(data["host"], f"127.0.0.1:{target.port}", "Host must be target authority")
        echoed = data["headers"]
        names = [k.lower() for k, _ in echoed]
        self.assertEqual(S.same_headers(echoed, "x-custom"), ["a"])
        self.assertEqual(S.same_headers(echoed, "x-multi"), ["1", "2"], "duplicate X-Multi values/order lost")
        self.assertEqual(S.same_headers(echoed, "x-dup"), ["d1", "d2"])
        self.assertEqual(S.same_headers(echoed, "authorization"), ["Bearer t"])
        self.assertEqual(S.same_headers(echoed, "cookie"), ["a=b"])
        self.assertEqual(S.same_headers(echoed, "accept-encoding"), ["gzip"])
        self.assertEqual(S.same_headers(echoed, "content-type"), ["application/json"])
        self.assertEqual(S.same_headers(echoed, "x-forwarded-for"), ["9.9.9.9"])
        self.assertEqual(S.same_headers(echoed, "x-forwarded-host"), ["caller.example"])
        self.assertEqual(names.count("host"), 1)
        for forbidden in ("connection", "expect", "upgrade", "transfer-encoding", "proxy-authorization",
                          "proxy-connection", "keep-alive", "te", "trailer", "x-hop", "x-hop2", "x-trailer"):
            self.assertNotIn(forbidden, names, f"request header {forbidden} must be stripped: {echoed!r}")
        self.assertFalse(any(n.startswith(":") for n in names), f"pseudo headers must be stripped: {echoed!r}")
        allowed = {"host", "x-custom", "x-multi", "x-dup", "authorization", "cookie", "accept-encoding",
                   "content-type", "x-forwarded-for", "x-forwarded-host", "content-length"}
        self.assertEqual(set(names) - allowed, set(), f"unexpected/invented request headers reached target: {echoed!r}")
        if "content-length" in names:
            self.assertEqual(S.same_headers(echoed, "content-length"), ["0"])
        for added in ("x-forwarded-proto", "forwarded", "x-real-ip", "user-agent"):
            self.assertNotIn(added, names, f"proxy must not add {added}")

    def test_no_forwarding_or_accept_encoding_headers_are_invented_by_proxy(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e05-none", insecure=True, expect_count=1)
        reply = self.proxy(inst, "GET", "/echo", timeout=6.0)  # http_raw adds only Host + Connection: close
        self.assertStatus(reply, 200)
        data = reply.json()
        names = [k.lower() for k, _ in data["headers"]]
        self.assertEqual(data["host"], f"127.0.0.1:{target.port}")
        self.assertNotIn("connection", names)
        self.assertEqual(set(names) - {"host", "content-length"}, set(),
                         f"proxy invented headers not present in the caller request: {data['headers']!r}")
        self.assertIsNone(data["acceptEncoding"], "proxy must not add Accept-Encoding")
        self.assertIsNone(S.same_headers(data["headers"], "x-forwarded-for") or None)
        for header in ("x-forwarded-proto", "x-forwarded-host", "forwarded", "user-agent", "te", "upgrade"):
            self.assertNotIn(header, names, f"proxy invented {header}")


@runner.tag("proxy", "p0")
class TestE06ResponseStatusAndHeaders(S.ProxyCase):
    """TC-E06 (R-71): status/Location/Set-Cookie/X-Resp preserved, no redirect follow, hop-by-hop stripped, HEAD ok."""

    TC_ID = "TC-E06"
    REQUIREMENTS = ("R-71",)

    def test_status_location_duplicate_cookies_and_hop_by_hop_response_headers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e06-status", insecure=True, expect_count=1)

        r201 = self.proxy(inst, "GET", "/status/201?body=created&ct=application/x-test", timeout=5.0)
        self.assertStatus(r201, 201, "201 passthrough")
        self.assertEqual(r201.body, b"created")
        self.assertEqual(r201.content_type, "application/x-test")

        r302 = self.proxy(inst, "GET", "/redirect", timeout=5.0)
        self.assertStatus(r302, 302, "302 passthrough (must not follow redirect)")
        self.assertEqual(r302.header("location"), "/redirected")
        self.assertEqual(r302.body, b"redirect")
        self.assertEqual(target.stats()["hits"].get("/redirected", 0), 0, "proxy must not follow redirects")

        r404 = self.proxy(inst, "GET", "/status/404?body=missing", timeout=5.0)
        self.assertStatus(r404, 404, "target 404 passthrough")
        self.assertEqual(r404.body, b"missing")

        r503 = self.proxy(inst, "GET", "/status/503?body=custom", timeout=5.0)
        self.assertStatus(r503, 503, "target 503 passthrough")
        self.assertEqual(r503.body, b"custom")
        self.assertEqual(r503.content_type, "text/plain")

        rcookies = self.proxy(inst, "GET", "/cookies", timeout=5.0)
        self.assertStatus(rcookies, 200)
        self.assertEqual(rcookies.header("x-resp"), "v")
        self.assertEqual(rcookies.set_cookie, ["a=1; Path=/", "b=2; Path=/"], "duplicate Set-Cookie headers/order not preserved")
        self.assertEqual(rcookies.body, b"cookies")

        rhop = self.proxy(inst, "GET", "/hop", timeout=5.0)
        self.assertStatus(rhop, 200)
        self.assertEqual(rhop.body, b"hop")
        self.assertEqual(rhop.header("x-keep"), "keep", "end-to-end X-Keep must be preserved")
        rhop_names = [k.lower() for k, _ in rhop.headers]
        for removed in ("x-remove", "keep-alive", "upgrade", "proxy-authenticate", "proxy-authorization", "te", "trailer"):
            self.assertNotIn(removed, rhop_names, f"response hop-by-hop header {removed} leaked downstream: {rhop.headers!r}")

        rhead = self.proxy(inst, "HEAD", "/ok", timeout=5.0)
        self.assertStatus(rhead, 200, "HEAD /ok")
        self.assertEqual(rhead.body, b"", "HEAD response must not include a body")
        self.assertEqual(rhead.header("content-length"), "10", "HEAD must preserve target Content-Length")
        self.assertEqual(rhead.content_type, "text/plain")
        self.assertEqual(rhead.header("x-target"), "ok")

    def test_gzip_is_opaque_with_content_encoding_and_proxy_adds_no_accept_encoding(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e06-gzip", insecure=True, expect_count=1)
        reply = self.proxy(inst, "GET", "/gzip", timeout=5.0)
        self.assertStatus(reply, 200, "gzip response")
        self.assertEqual(reply.header("content-encoding"), "gzip", "Content-Encoding must be preserved")
        expected = S.mock_target_module._GZIP_BYTES
        self.assertEqual(S.sha256_hex(reply.body), S.sha256_hex(expected),
                         "gzip bytes must be forwarded opaquely (no auto decompression/recompression)")
        self.assertEqual(gzip.decompress(reply.body), GZIP_PLAIN)
        record = target.stats()["requests"][-1]
        self.assertIsNone(record["acceptEncoding"], "proxy must not add Accept-Encoding when the caller did not send one")

        # Caller-provided Accept-Encoding is forwarded unchanged (not replaced/duplicated).
        echo = self.proxy(inst, "GET", "/echo", headers=[("Accept-Encoding", "gzip, br")], timeout=5.0)
        self.assertStatus(echo, 200)
        self.assertEqual(echo.json()["acceptEncoding"], "gzip, br")
        self.assertEqual(S.same_headers(echo.json()["headers"], "accept-encoding"), ["gzip, br"])
        plain_echo = self.proxy(inst, "GET", "/echo", timeout=5.0)
        self.assertEqual(plain_echo.json()["acceptEncoding"], None, "proxy must not invent Accept-Encoding")


@runner.tag("proxy", "p0")
class TestE07ResponseBodies(S.ProxyCase):
    """TC-E07 (R-72): 256 KiB binary identity, empty-body statuses, opaque gzip/br/deflate."""

    TC_ID = "TC-E07"
    REQUIREMENTS = ("R-72",)

    def test_binary_256k_bytes_identical_and_no_line_ending_or_charset_conversion(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e07-binary", insecure=True, expect_count=1)
        expected = S.rand_bytes(262144, 7)
        reply = self.proxy(inst, "GET", "/bytes?n=262144&seed=7", timeout=10.0)
        self.assertStatus(reply, 200, "256 KiB binary response")
        self.assertEqual(len(reply.body), 262144)
        self.assertEqual(S.sha256_hex(reply.body), S.sha256_hex(expected), "256 KiB response body corrupted")
        self.assertEqual(reply.body, expected, "response body must be byte-for-byte identical")
        self.assertTrue(0 in reply.body and 255 in reply.body, "binary payload should contain 0x00 and 0xFF bytes")

        # CR/LF/NUL/high bytes in the request body are not transformed either.
        body = b"line1\r\nline2\nline3\r\x00\xff\xfe"
        hashed = self.proxy(inst, "POST", "/hash", body=body, timeout=5.0)
        self.assertStatus(hashed, 200)
        self.assertEqual(hashed.json()["len"], len(body))
        self.assertEqual(hashed.json()["sha256"], S.sha256_hex(body))

    def test_empty_body_statuses_and_opaque_br_deflate_gzip_encodings(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        self.connect_client(api, inst, client_id="e07-enc", insecure=True, expect_count=1)

        r204 = self.proxy(inst, "GET", "/204", timeout=5.0)
        self.assertStatus(r204, 204, "204 No Content")
        self.assertEqual(r204.body, b"", "204 must not produce a body")
        r304 = self.proxy(inst, "GET", "/304", timeout=5.0)
        self.assertStatus(r304, 304, "304 Not Modified")
        self.assertEqual(r304.body, b"", "304 must not produce a body")
        self.assertEqual(r304.header("etag"), '"v1"')
        r_empty = self.proxy(inst, "GET", "/empty200", timeout=5.0)
        self.assertStatus(r_empty, 200, "empty 200")
        self.assertEqual(r_empty.body, b"", "empty 200 must stay empty")

        exp_gzip = S.mock_target_module._GZIP_BYTES
        exp_br = S.mock_target_module._BR_BYTES
        exp_deflate = S.mock_target_module._DEFLATE_BYTES
        r_gzip = self.proxy(inst, "GET", "/gzip", timeout=5.0)
        self.assertStatus(r_gzip, 200)
        self.assertEqual(r_gzip.header("content-encoding"), "gzip")
        self.assertEqual(r_gzip.body, exp_gzip, "gzip bytes altered")
        self.assertEqual(gzip.decompress(r_gzip.body), GZIP_PLAIN)
        r_br = self.proxy(inst, "GET", "/br", timeout=5.0)
        self.assertStatus(r_br, 200)
        self.assertEqual(r_br.header("content-encoding"), "br")
        self.assertEqual(r_br.body, exp_br, "br bytes altered (must be opaque)")
        r_deflate = self.proxy(inst, "GET", "/deflate", timeout=5.0)
        self.assertStatus(r_deflate, 200)
        self.assertEqual(r_deflate.header("content-encoding"), "deflate")
        self.assertEqual(r_deflate.body, exp_deflate, "deflate bytes altered")
        self.assertEqual(zlib.decompress(r_deflate.body), GZIP_PLAIN)
        self.assertNotEqual(r_gzip.body, GZIP_PLAIN, "gzip response was decompressed by the proxy")


if __name__ == "__main__":
    unittest.main(verbosity=2)
