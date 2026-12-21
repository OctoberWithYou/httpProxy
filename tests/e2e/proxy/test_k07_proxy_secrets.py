"""TC-K07 (qa-proxy collaboration): secrets sent through proxy traffic at trace level
must not leak into server logs/audit/metrics/dataDir, proxy errors or client output.

Test-plan v1.1 section 8.9 / TC-K07 (R-115; also covers the data-plane part of R-14).
Main owner: TSE; qa-proxy supplies the proxy-traffic scenario.
"""
from __future__ import annotations

import json
import re
import sys
import time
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
import secret_scan  # noqa: E402


@runner.tag("security", "p1")
class TestK07ProxySecretHygiene(S.ProxyCase):
    """TC-K07 (R-115): proxy traffic with secret markers at trace level leaves no plaintext on any surface."""

    TC_ID = "TC-K07"
    REQUIREMENTS = ("R-115",)

    def test_proxy_markers_do_not_leak_into_logs_audit_metrics_files_errors_or_client_output(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        # QA t149 calibration (R2 final RC; no product/test-assertion change): this probe takes a
        # per-instance metrics snapshot immediately after the trace-level traffic.  The per-instance
        # entry is created by the first aggregation period (helper snapshot() waits only 8s), while the
        # default metricsIntervalSeconds=10 makes the first tick land ~10s after server start -> the
        # existence wait is a timing race (unmodified reruns: FAIL/FAIL/PASS/FAIL).  Use the documented
        # 1s cadence (config.md: metricsIntervalSeconds 1..3600, hot <=2s; same setup as the other
        # per-instance-snapshot tests D09/D13/G02/G03/G05/G07/G09/E17) so the snapshot exists in time.
        # All secret-scan / leak assertions below are unchanged.
        self.enable_fast_metrics(api, 1)
        inst = self.make_instance(api, target, start=True)
        iid, token = inst["id"], inst["tunnelToken"]
        # Trace level on both sides is the worst case for accidental header/body logging.
        self.patch_config(api, {"logLevel": "trace"})
        client = self.connect_client(api, inst, client_id="k07-trace", log_level="trace", insecure=True, expect_count=1)

        run_tag = S.secrets.token_hex(5)
        auth_marker = f"SECRET-AUTH-{run_tag}"
        cookie_marker = f"SECRET-COOKIE-{run_tag}"
        body_marker = f"SECRET-BODY-{run_tag}"
        query_marker = f"SECRET-QUERY-{run_tag}"
        session_value = (api.cookie or "").split("=", 1)[-1]
        csrf_value = api.csrf or ""
        password = S.DEFAULT_ADMIN_PASSWORD
        baseline_log_count = len(api.logs(limit=500))

        headers = [("Authorization", f"Bearer {auth_marker}"), ("Cookie", f"sid={cookie_marker}")]
        r1 = self.proxy(inst, "GET", f"/echo?token={query_marker}", headers=headers, timeout=6.0)
        self.assertStatus(r1, 200, "echo GET with secret markers")
        r2 = self.proxy(inst, "POST", f"/echo?token={query_marker}",
                        headers=[("Content-Type", "application/json")] + headers,
                        body=json.dumps({"marker": body_marker}).encode("utf-8"), timeout=6.0)
        self.assertStatus(r2, 200, "echo POST with secret markers")
        # Trigger a proxy-generated error response too; it must not echo request secrets or token.
        r_err = self.proxy(inst, "GET", f"/close-before-headers?token={query_marker}", headers=headers, timeout=8.0)
        self.assert_proxy_error(r_err, 502, "BAD_GATEWAY")
        S.proxy_error_leak_check(self, r_err, [token, auth_marker, cookie_marker, body_marker, query_marker,
                                               session_value, csrf_value, password])

        # Wait until new log entries for the proxy traffic are queryable (<=2s per R-113).
        deadline = time.monotonic() + 4.0
        while time.monotonic() < deadline:
            logs_now = api.logs(limit=500)
            if len(logs_now) > baseline_log_count:
                break
            time.sleep(0.1)
        else:
            self.fail("no new log entries appeared after trace-level proxy traffic")
        time.sleep(0.3)  # allow the final access-log lines of all three requests to flush

        logs = api.logs(limit=500)
        audit = api.audit(limit=500)
        snapshot_global = self.snapshot(api)
        snapshot_instance = self.snapshot(api, iid)
        cfg_resp = api.get("/api/config")
        self.assertStatus(cfg_resp, 200)

        logs_text = json.dumps(logs, ensure_ascii=False)
        audit_text = json.dumps(audit, ensure_ascii=False)
        metrics_text = json.dumps(snapshot_global, ensure_ascii=False) + json.dumps(snapshot_instance, ensure_ascii=False)
        config_text = cfg_resp.text()

        required_secrets = [token, auth_marker, cookie_marker, body_marker, query_marker, password, session_value, csrf_value]
        surfaces = {
            "logs API": logs_text.encode("utf-8"),
            "audit API": audit_text.encode("utf-8"),
            "metrics snapshot": metrics_text.encode("utf-8"),
            "config API": config_text.encode("utf-8"),
        }
        for surface, data in surfaces.items():
            hits = secret_scan.scan_bytes(data, [s for s in required_secrets if s])
            self.assertEqual(hits, [], f"{surface} leaked secret marker(s): {hits!r}")
        # Full tunnel token is additionally forbidden from every API surface (it is only allowed in instance API responses).
        for surface, data in surfaces.items():
            self.assertNotIn(token, data.decode("utf-8", "replace"), f"{surface} must not contain tunnelToken")
        # Path labels never carry query strings, so the QUERY marker must not appear in metrics.
        self.assertNotIn(query_marker, metrics_text)
        # Access logs must not log header/body/query markers.
        for marker in (auth_marker, cookie_marker, body_marker, query_marker):
            self.assertNotIn(marker, logs_text)

        # Persistent files under dataDir: markers/password/session/csrf never appear anywhere.
        data_markers = [auth_marker, cookie_marker, body_marker, query_marker, password]
        if session_value:
            data_markers.append(session_value)
        if csrf_value:
            data_markers.append(csrf_value)
        tree_hits = secret_scan.scan_tree(server.data_dir, data_markers)
        self.assertEqual(tree_hits, [], f"dataDir files leaked marker/password/session: {tree_hits!r}")
        # The tunnel token is only allowed in instances.json (and TLS key material is excluded from private-key checks);
        # it must never appear in logs/, audit/, metrics/, server.json or bans.json.
        token_hits = secret_scan.scan_tree(server.data_dir, [token], exclude={"instances.json"}, exclude_globs=["*.key"])
        self.assertEqual(token_hits, [], f"tunnel token appeared in unexpected dataDir files: {token_hits!r}")
        allowed_instances = server.path("instances.json")
        if allowed_instances.exists():
            self.assertIn(token, allowed_instances.read_text(encoding="utf-8"),
                          "sanity: instances.json is the documented location for the persisted tunnelToken")

        # Client trace output: no token, no Authorization/Cookie/body/query marker.
        client_logs = client.logs(500000)
        self.assertTrue(client_logs.strip())
        client_hits = secret_scan.scan_bytes(client_logs.encode("utf-8"),
                                             [token, auth_marker, cookie_marker, body_marker, query_marker])
        self.assertEqual(client_hits, [], f"client trace logs leaked secret(s): {client_hits!r}")
        self.assertNotIn(f"Bearer {auth_marker}", client_logs)
        self.assertNotIn(f"sid={cookie_marker}", client_logs)

        self.dump("k07-summary.json", {
            "runTag": run_tag, "logEntries": len(logs), "auditEntries": len(audit),
            "surfacesChecked": list(surfaces) + ["dataDir tree", "client trace logs", "proxy error response"],
            "hits": 0,
        })
        self.assertTrue(client.is_running())
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)