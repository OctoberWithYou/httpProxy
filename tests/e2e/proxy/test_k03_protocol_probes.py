"""TC-K03 (qa-proxy collaboration): HPX3 malformed handshakes, oversized frames,
post-auth invalid frames and malformed HTTP on the data plane never crash the server.

Test-plan v1.1 section 8.9 / TC-K03 (R-139).  Main owner: TSE; qa-proxy provides the
tunnel/proxy protocol probes and confirms the data plane stays healthy.
"""
from __future__ import annotations

import re
import socket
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


@runner.tag("security", "boundary", "p1")
class TestK03ProtocolProbes(S.ProxyCase):
    """TC-K03 (R-139): malformed tunnel handshakes/frames and malformed proxy HTTP are rejected safely."""

    TC_ID = "TC-K03"
    REQUIREMENTS = ("R-139",)

    def test_preauth_malformed_handshakes_are_closed_without_counting_or_crashing(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        real = self.connect_client(api, inst, client_id="k03-real", insecure=True, expect_count=1)

        payloads = [
            ("random-bytes", b"\x00\xff\x13\x37" * 50),
            ("invalid-magic", probes.invalid_magic_hello(token)),
            ("wrong-version", probes.wrong_version_hello(token)),
            ("wrong-auth-method", probes.wrong_auth_method_hello(token)),
            ("reserved-flags", probes.reserved_flags_hello(token)),
            ("nonzero-stream", probes.nonzero_stream_hello(token)),
            ("oversized-hello-length", probes.oversized_preauth_header(probes.T_CLIENT_HELLO, 0xFFFFFFFF)),
            ("oversized-business-length", probes.oversized_preauth_header(probes.T_REQUEST, 0xFFFFFFFF)),
            ("business-frame-first", probes.business_frame_as_first()),
            # Pad the 8-byte HPX2 prefix to a full 10-byte (bogus) frame header so the server can reject it
            # immediately instead of waiting for a complete header until the 10s pre-auth timeout.
            ("legacy-hpx2", probes.legacy_hpx2_handshake() + b"\x00\x00"),
            ("empty-hello-payload", probes.frame(probes.T_CLIENT_HELLO, b"")),
        ]
        for label, payload in payloads:
            result = probes.raw_tls_send_collect(tp, payload, timeout=2.5)
            self.assertTrue(result.get("closed"),
                            f"{label}: malformed pre-auth input must be rejected and the connection closed: {result!r}")
            self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running",
                             f"{label}: instance must stay running")
            # Only the real client remains online (the bad connection never registers).
            self.wait_connected(api, iid, 1, timeout=2.5)
            self.assertEqual(target.stats()["totalRequests"], 0, f"{label}: target must not be contacted")

        self.assertTrue(real.is_running())
        self.assertStatus(server.health(timeout=3.0), 200)
        ok = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(ok, 200, "normal proxy request after malformed handshakes")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(target.stats()["totalRequests"], 1)

    def test_incomplete_hello_and_silent_connection_are_closed_at_handshake_timeout(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp = inst["id"], inst["tunnelPort"]
        s_trunc = probes.open_tunnel_socket(tp, timeout=5.0)
        s_silent = probes.open_tunnel_socket(tp, timeout=5.0)
        sockets = {"truncated-hello": s_trunc, "silent": s_silent}
        try:
            s_trunc.sendall(probes.truncated_hello())
            # s_silent deliberately sends nothing at all.
            started = time.monotonic()
            closed: dict[str, float] = {}
            deadline = started + 12.5
            while time.monotonic() < deadline and len(closed) < 2:
                for name, sock in sockets.items():
                    if name in closed:
                        continue
                    try:
                        sock.settimeout(0.25)
                        data = sock.recv(4096)
                        if data == b"":
                            closed[name] = time.monotonic() - started
                        # Non-empty data (e.g. SERVER_REJECT) is allowed; keep waiting for closure.
                    except (socket.timeout, TimeoutError):
                        continue
                    except (ConnectionResetError, ssl.SSLError, OSError):
                        closed[name] = time.monotonic() - started
                if time.monotonic() >= deadline:
                    break
            self.assertEqual(set(closed), {"truncated-hello", "silent"},
                             f"pre-auth 10s timeout must close incomplete/silent connections; closed={closed!r}")
            for name, elapsed in closed.items():
                self.assertGreaterEqual(elapsed, 8.0, f"{name}: closed too early ({elapsed:.2f}s) before the 10s pre-auth timeout")
                self.assertLessEqual(elapsed, 12.2, f"{name}: not closed at the 10s pre-auth timeout (took {elapsed:.2f}s)")
            self.dump("k03-preauth-timeouts.json", closed)
        finally:
            for sock in sockets.values():
                try:
                    sock.close()
                except OSError:
                    pass
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0)
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertTrue(harness.tcp_connectable("127.0.0.1", tp, timeout=1.0))
        fresh = self.connect_client(api, inst, client_id="k03-after-timeout", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)

    def _raw_auth_then_send(self, tp: int, token: str, frames: list[dict] | None = None, raw_hex: str | None = None,
                            client_id: str = "k03-neg") -> tuple[bool, float]:
        """Authenticate a raw tunnel, send zstd-compressed malformed frames, return (closed_within_3s, seconds)."""
        sock = probes.open_tunnel_socket(tp, timeout=5.0)
        try:
            sock.sendall(probes.client_hello_frame(token, client_id))
            reply = probes.read_frame(sock, timeout=5.0)
            self.assertEqual(reply["type"], probes.T_SERVER_AUTH_OK,
                             f"raw probe did not authenticate before negative frame injection: {reply!r}")
            compressed = probes.encode_post_auth_frames(frames=frames, raw_hex=raw_hex)
            sock.sendall(compressed)
            started = time.monotonic()
            deadline = started + 3.0
            while time.monotonic() < deadline:
                try:
                    sock.settimeout(max(0.05, deadline - time.monotonic()))
                    data = sock.recv(4096)
                    if data == b"":
                        return True, time.monotonic() - started
                    # Server frames (e.g. WINDOW_UPDATE/HEARTBEAT) may precede closure; keep reading until EOF.
                except (socket.timeout, TimeoutError):
                    return False, time.monotonic() - started
                except (ConnectionResetError, ssl.SSLError, OSError):
                    return True, time.monotonic() - started
            return False, time.monotonic() - started
        finally:
            try:
                sock.close()
            except OSError:
                pass

    def test_postauth_malformed_frames_close_only_that_tunnel_and_server_survives(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        real = self.connect_client(api, inst, client_id="k03-live", insecure=True, expect_count=1)

        cases: list[tuple[str, dict]] = [
            ("unknown-type", {"frames": [{"type": 0x7F, "flags": 0, "streamId": 0, "payloadHex": ""}]}),
            ("abort-reserved-flags", {"frames": [{"type": 0x07, "flags": 0x01, "streamId": 1, "payloadHex": "01"}]}),
            ("heartbeat-nonzero-stream", {"frames": [{"type": 0x06, "flags": 0, "streamId": 5, "payloadHex": ""}]}),
            ("sse-chunk-zero-length", {"frames": [{"type": 0x04, "flags": 0, "streamId": 1, "payloadHex": ""}]}),
            ("target-result-39-bytes", {"frames": [{"type": 0x08, "flags": 0, "streamId": 1, "payloadHex": "00" * 39}]}),
            ("window-update-3-bytes", {"frames": [{"type": 0x09, "flags": 0, "streamId": 1, "payloadHex": "00" * 3}]}),
            ("abort-over-259-bytes", {"frames": [{"type": 0x07, "flags": 0, "streamId": 1, "payloadHex": "01" + "00" * 259}]}),
            ("response-length-over-first-limit", {"frames": [{"type": 0x02, "flags": 0, "streamId": 1,
                                                                "payloadHex": "00", "lengthOverride": 500000}]}),
            ("request-length-bomb", {"frames": [{"type": 0x01, "flags": 0, "streamId": 1,
                                                 "payloadHex": "00", "lengthOverride": 0xFFFFFFF0}]}),
            ("response-reserved-flags", {"frames": [{"type": 0x02, "flags": 0x02, "streamId": 1, "payloadHex": "00"}]}),
        ]
        observed = {}
        for label, spec in cases:
            closed, elapsed = self._raw_auth_then_send(tp, token, frames=spec.get("frames"), raw_hex=spec.get("raw_hex"),
                                                       client_id=f"k03-{label}")
            observed[label] = {"closed": closed, "seconds": round(elapsed, 3)}
            self.assertTrue(closed, f"{label}: malformed post-auth frame must cause protocol error and close; got {observed[label]!r}")
            # The healthy client remains online; instance and target stay untouched.
            self.wait_connected(api, iid, 1, timeout=3.0)
            self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
            self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1,
                             f"{label}: a protocol-error tunnel must be removed from online clients")
            self.assertTrue(real.is_running())
        self.dump("k03-postauth-cases.json", observed)
        self.assertEqual(target.stats()["totalRequests"], 0, "malformed post-auth frames must not reach the target")
        self.assertStatus(server.health(timeout=3.0), 200)
        ok = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(ok, 200, "normal proxy traffic after post-auth frame attacks")
        self.assertEqual(ok.body, b"0123456789")

    def test_malformed_http_on_proxy_port_yields_4xx_or_close_and_normal_traffic_continues(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp = inst["id"], inst["proxyPort"]
        client = self.connect_client(api, inst, client_id="k03-http", insecure=True, expect_count=1)

        payloads = [
            ("garbage", b"GARBAGE\r\n\r\n"),
            ("short-request-line", b"GET\r\n\r\n"),
            # Final RC proxy listener sets MAX_HTTP_HEADER_SIZE=32 KiB (hyper max_header_size); a 40 KiB
            # request line exceeds the implementation limit and must be rejected (431/400/close), whereas
            # a 20 KiB line is within the configured limit and is legitimately handled as a normal request.
            ("overlong-request-line", b"GET /" + b"a" * 40000 + b" HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
            ("nul-in-request-target", b"GET /a\x00b HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"),
            ("oversized-single-header", b"GET / HTTP/1.1\r\nHost: x\r\nX-Huge: " + b"b" * 70000 + b"\r\nConnection: close\r\n\r\n"),
            ("too-many-headers", b"GET / HTTP/1.1\r\nHost: x\r\n" + b"".join(
                f"X-H{i}: v\r\n".encode("ascii") for i in range(200)) + b"Connection: close\r\n\r\n"),
        ]
        observed = {}
        for label, payload in payloads:
            try:
                raw = http_raw.raw_tls_exchange("127.0.0.1", pp, payload, recv_timeout=1.5, max_bytes=200000)
                early_close = False
            except OSError as exc:
                # The listener may reject an over-limit header block and close while the client is still
                # writing it; that is the contract's "4xx 或直接关闭" alternative.
                raw = b""
                early_close = True
                observed.setdefault("_earlyCloseErrors", {})[label] = f"{type(exc).__name__}: {exc}"
            status = None
            if raw:
                m = re.match(rb"^HTTP/1\.[01] (\d{3})", raw)
                self.assertIsNotNone(m, f"{label}: response is not HTTP: {raw[:160]!r}")
                status = int(m.group(1))
                self.assertTrue(400 <= status < 500,
                                f"{label}: malformed request must yield 4xx or connection close, got HTTP {status}: {raw[:300]!r}")
                lowered = raw.lower()
                for leak in (b"panicked at", b".rs:", b"rust_backtrace", b"stack backtrace"):
                    self.assertNotIn(leak, lowered, f"{label}: internal detail leaked in malformed-request response")
            observed[label] = {"status": status, "responseBytes": len(raw), "closedDuringSend": early_close}
            self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
            self.assertTrue(client.is_running())
        self.dump("k03-malformed-http.json", observed)
        self.assertEqual(target.stats()["totalRequests"], 0, "malformed HTTP requests must never reach the target")
        ok = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(ok, 200, "normal proxy request after malformed HTTP inputs")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(target.stats()["totalRequests"], 1)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        self.assertStatus(server.health(timeout=3.0), 200)


if __name__ == "__main__":
    unittest.main(verbosity=2)
