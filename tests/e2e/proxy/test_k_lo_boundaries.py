"""TC-K08 / TC-L01 boundary probes: no rate-limit/quota/circuit-breaker/retry/cache/response-
compression/WAF features in v1, and Upgrade/WebSocket requests are never turned into tunnels.

Test-plan v1.1 matrix rows R-156 (TC-K08) and R-148 (TC-L01); owners qa-proxy for these
boundary probes (docs/test-plan.md section 7.L).
"""
from __future__ import annotations

import json
import re
import sys
import unittest
from pathlib import Path
from urllib.parse import quote

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[1]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import _proxy_support as S  # noqa: E402
import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402

CONFIG_WRITABLE_FIELDS = {
    "adminBind", "adminPort", "tlsCertFile", "tlsKeyFile", "sessionTtlSeconds", "logLevel",
    "logRetentionDays", "auditRetentionDays", "metricsEnabled", "metricsIntervalSeconds", "metricsRetentionDays",
    "metricsMaxIps", "metricsMaxPaths", "metricsStoreTopIps", "metricsStoreTopPaths",
}
INSTANCE_FIELDS = {
    "id", "name", "proxyPort", "tunnelPort", "targetScheme", "targetHost", "targetPort", "ipWhitelist",
    "compressionLevel", "tunnelToken", "maxRequestBodyBytes", "maxConcurrentRequests", "heartbeatIntervalSeconds",
    "targetConnectTimeoutMs", "targetResponseHeaderTimeoutMs", "targetTlsInsecure", "desiredState", "status",
}
FORBIDDEN_FEATURE_KEY = re.compile(r"(?i)(ratelimit|rate_limit|quota|circuit|retry|autoretry|cache|responsecompress|waf|throttle|plugin)")


@runner.tag("boundary")
class TestK08NoExtraFeatures(S.ProxyCase):
    """TC-K08 (R-156): v1 has only concurrency/body limits, target timeouts, whitelist and login bans."""

    TC_ID = "TC-K08"
    REQUIREMENTS = ("R-156",)

    def test_no_rate_limit_quota_retry_cache_compression_rewrite_or_waf_config_or_behaviour(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        self.connect_client(api, inst, client_id="k08-boundary", insecure=True, expect_count=1)

        # Configuration surface: exactly the frozen 15 writable fields; no extra feature knobs.
        cfg = api.get("/api/config").json()
        self.assertEqual(set(cfg["values"]), CONFIG_WRITABLE_FIELDS,
                         f"server config keys drifted from the frozen 15: {sorted(cfg['values'])!r}")
        self.assertEqual(set(cfg["readOnly"]), {"dataDir", "staticDir", "metricsDbPath", "version"})
        for key in list(cfg["values"]) + list(cfg["readOnly"]) + list(cfg.get("applyMode", {})):
            self.assertIsNone(FORBIDDEN_FEATURE_KEY.search(key), f"unexpected feature config field {key}")
        inst_view = self.get_instance(api, iid)
        self.assertTrue(INSTANCE_FIELDS <= set(inst_view), f"instance view lost contract fields: {sorted(set(inst_view))!r}")
        for key in inst_view:
            self.assertIsNone(FORBIDDEN_FEATURE_KEY.search(key), f"unexpected instance feature field {key}")
        for forbidden_field in ("rateLimit", "quota", "circuitBreaker", "autoRetry", "cache", "responseCompression", "waf"):
            reject = api.post("/api/instances", json_body={
                "name": self.next_name("extra"), "proxyPort": self.ports.lease(dual=True),
                "tunnelPort": self.ports.lease(dual=True), "targetHost": "127.0.0.1", "targetPort": target.port,
                forbidden_field: {"enabled": True},
            })
            self.assertStatus(reject, 422, f"unknown feature field {forbidden_field} must be rejected")
            self.assertEqual(reject.json()["error"]["code"], "VALIDATION_FAILED")

        # No implicit rate limiting: a quick burst of 30 requests all succeed and reach the target.
        statuses = []
        for _ in range(30):
            r = self.proxy(inst, "GET", "/ok", timeout=6.0)
            statuses.append(r.status)
            if r.status == 200:
                self.assertEqual(r.body, b"0123456789")
        self.assertEqual(statuses, [200] * 30, f"burst was unexpectedly limited: {statuses!r}")
        self.assertEqual(target.stats()["hits"].get("/ok"), 30, "every burst request should reach the target")

        # No response cache: repeated non-idempotent /count requests each execute once with increasing seq.
        seqs = []
        for _ in range(5):
            r = self.proxy(inst, "POST", "/count", body=b"nocache", timeout=6.0)
            self.assertStatus(r, 200)
            seqs.append(r.json()["seq"])
        self.assertEqual(seqs, [1, 2, 3, 4, 5], f"/count responses were cached or replayed: {seqs!r}")
        self.assertEqual(target.stats()["countSeq"], 5)
        plain = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(plain, 200)
        for header in ("cache-control", "age", "x-cache", "expires", "pragma"):
            self.assertIsNone(plain.header(header), f"proxy must not add caching header {header}: {plain.headers!r}")

        # No automatic retry: each failing request hits the target exactly once.
        for i in range(3):
            r = self.proxy(inst, "GET", "/close-before-headers", timeout=8.0)
            self.assert_proxy_error(r, 502, "BAD_GATEWAY")
        self.assertEqual(target.stats()["hits"].get("/close-before-headers"), 3,
                         "target failures must not be retried automatically")
        # No circuit breaker: immediately after failures a normal request succeeds.
        after_fail = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(after_fail, 200, "no circuit breaker may open after target failures")
        self.assertEqual(after_fail.body, b"0123456789")
        # 30 burst + 1 cache-header check + 1 after-failure request = 32 target /ok hits.
        self.assertEqual(target.stats()["hits"].get("/ok"), 32)

        # No response compression/rewrite: caller sends Accept-Encoding: gzip, target sends plain bytes,
        # proxy returns the exact plain bytes with no Content-Encoding added.
        expected = S.rand_bytes(1024, 7)
        raw_reply = self.proxy(inst, "GET", "/bytes?n=1024&seed=7", headers=[("Accept-Encoding", "gzip")], timeout=6.0)
        self.assertStatus(raw_reply, 200)
        self.assertEqual(raw_reply.body, expected, "plain target bytes were compressed/rewritten by the proxy")
        self.assertIsNone(raw_reply.header("content-encoding"), "proxy must not add Content-Encoding")
        self.assertEqual(target.stats()["requests"][-1]["acceptEncoding"], "gzip",
                         "caller Accept-Encoding should be passed through, not consumed by the proxy")
        self.assertNotEqual(raw_reply.body[:2], b"\x1f\x8b", "response body must not be gzip-compressed by the proxy")

        # No WAF/rewriting: script-like/union query payloads are forwarded verbatim.
        waf_path = "/echo?waf=%3Cscript%3Ealert(1)%3C%2Fscript%3E&union=select"
        waf_reply = self.proxy(inst, "GET", waf_path, timeout=6.0)
        self.assertStatus(waf_reply, 200, "no WAF should block or rewrite a benign echo query")
        self.assertEqual(waf_reply.json()["rawTarget"], waf_path, "path/query was rewritten by a WAF-like filter")
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")


@runner.tag("boundary")
class TestL01UpgradeNotTunneled(S.ProxyCase):
    """TC-L01 (R-148): Upgrade/WebSocket requests are not upgraded to a bidirectional tunnel."""

    TC_ID = "TC-L01"
    REQUIREMENTS = ("R-148",)

    def test_upgrade_websocket_request_is_plain_http_not_101_bidirectional_tunnel(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp = inst["id"], inst["proxyPort"]
        client = self.connect_client(api, inst, client_id="l01-upgrade", insecure=True, expect_count=1)

        payload = (
            "GET /echo HTTP/1.1\r\n"
            f"Host: 127.0.0.1:{pp}\r\n"
            "Connection: Upgrade\r\n"
            "Upgrade: websocket\r\n"
            "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
            "Sec-WebSocket-Version: 13\r\n"
            "\r\n"
        ).encode("latin-1")
        raw = http_raw.raw_tls_exchange("127.0.0.1", pp, payload, recv_timeout=2.0)
        self.assertTrue(raw, "proxy returned nothing for an Upgrade request")
        self.assertTrue(raw.startswith(b"HTTP/1.1 200"), f"expected ordinary HTTP 200, got: {raw[:160]!r}")
        self.assertFalse(raw.startswith(b"HTTP/1.1 101"), "proxy must never answer 101 Switching Protocols")
        lowered = raw.lower()
        self.assertNotIn(b"sec-websocket-accept", lowered, "no WebSocket handshake was performed by the proxy")
        self.assertNotIn(b'"upgrade"', lowered, "Upgrade header must be stripped, not echoed in the target headers")
        self.assertNotIn(b'"connection"', lowered, "Connection header must be stripped before reaching the target")
        compact = raw.replace(b" ", b"")
        self.assertIn(b'"rawTarget":"/echo"', compact, f"Upgrade request was not forwarded as a plain HTTP request: {raw[:600]!r}")
        self.assertIn(b'"method":"GET"', compact)
        self.assertEqual(target.stats()["hits"].get("/echo"), 1)

        # Server/proxy remain healthy for ordinary HTTP requests; no tunnel mode lingers.
        ok = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(ok, 200, "ordinary HTTP after Upgrade attempt")
        self.assertEqual(ok.body, b"0123456789")
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        self.assertTrue(client.is_running())
        self.assertStatus(server.health(timeout=3.0), 200)


if __name__ == "__main__":
    unittest.main(verbosity=2)
