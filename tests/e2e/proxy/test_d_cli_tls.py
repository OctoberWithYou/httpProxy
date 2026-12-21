"""TC-D01/D02/D13: headless client CLI, tunnel TLS verification, runtime constraints.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-52, R-53, R-65,
R-151, R-158 (docs/test-plan.md section 7.D).
"""
from __future__ import annotations

import re
import ssl
import sys
import threading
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
import pki  # noqa: E402
import runner  # noqa: E402


@runner.tag("tunnel", "p0")
class TestD01HeadlessCli(S.ProxyCase):
    """TC-D01 (R-52/R-151): CLI options, usage errors, env token, foreground process, no GUI."""

    TC_ID = "TC-D01"
    REQUIREMENTS = ("R-52", "R-151")

    def test_help_version_lists_required_options_without_target_or_gui_options(self):
        rc, out, err = self.run_client_cli(["--help"], timeout=10.0)
        combined = out + "\n" + err
        self.assertEqual(rc, 0, f"--help must exit 0; out={combined[:1000]!r}")
        for option in ("--server-host", "--server-port", "--token", "--tls-ca", "--insecure",
                       "--client-id", "--log-level", "--help", "--version"):
            self.assertIn(option, combined, f"--help must document {option}: {combined[:1500]!r}")
        # No target/routing/plugin options on the client (target is server-side only).
        for forbidden in (r"(?<![\w-])--target(?:-host|-port)?\b", r"(?<![\w-])--schema\b", r"(?<![\w-])--host\b",
                          r"(?<![\w-])--upstream\b", r"(?<![\w-])--route\b", r"(?<![\w-])--plugin\b"):
            self.assertIsNone(re.search(forbidden, combined), f"client help must not offer {forbidden}: {combined[:1500]!r}")
        for mTLS in ("--client-cert", "--client-key", "--mtls"):
            self.assertNotIn(mTLS, combined, "R-158: client certificates/mTLS are not part of v1")
        self.assertNotRegex(combined.lower(), r"(?<![\w-])--(gui|tray|window|installer)\b",
                            "R-151: client is a headless CLI without GUI/tray options")

        rc_v, out_v, err_v = self.run_client_cli(["--version"], timeout=10.0)
        vtext = (out_v + err_v).strip()
        self.assertEqual(rc_v, 0, f"--version must exit 0: {vtext!r}")
        self.assertRegex(vtext, r"\d+\.\d+", f"--version should print a version: {vtext!r}")

        # Both product executables are console-subsystem binaries (PE Subsystem == 3), i.e. no GUI subsystem.
        client_sub = S.pe_subsystem(self.cfg.client_bin)
        server_sub = S.pe_subsystem(self.cfg.server_bin)
        if client_sub is not None:
            self.assertEqual(client_sub, 3, "httpx-client must be a console (CUI) PE binary, not GUI subsystem")
        if server_sub is not None:
            self.assertEqual(server_sub, 3, "httpx-server must be a console (CUI) PE binary, not GUI subsystem")

    def test_usage_errors_exit_4_quickly_without_connecting(self):
        no_token_env = {"HTTPPROXY_TUNNEL_TOKEN": None}
        cases = [
            ("no arguments", []),
            ("missing --server-port", ["--server-host", "127.0.0.1"]),
            ("missing --server-host", ["--server-port", "9"]),
            ("missing token", ["--server-host", "127.0.0.1", "--server-port", "9", "--insecure"]),
            ("unknown --target", ["--server-host", "127.0.0.1", "--server-port", "9", "--token", "A" * 43, "--insecure", "--target", "1.2.3.4:80"]),
            ("unknown --schema", ["--server-host", "127.0.0.1", "--server-port", "9", "--token", "A" * 43, "--schema", "https"]),
            ("unknown --host", ["--server-host", "127.0.0.1", "--server-port", "9", "--token", "A" * 43, "--host", "evil.example"]),
            ("unknown option", ["--server-host", "127.0.0.1", "--server-port", "9", "--token", "A" * 43, "--bogus-flag"]),
            ("invalid port", ["--server-host", "127.0.0.1", "--server-port", "0", "--token", "A" * 43, "--insecure"]),
            ("invalid log level", ["--server-host", "127.0.0.1", "--server-port", "9", "--token", "A" * 43, "--log-level", "verbose"]),
        ]
        for name, args in cases:
            started = time.monotonic()
            rc, out, err = self.run_client_cli(args, timeout=8.0, extra_env=no_token_env)
            elapsed = time.monotonic() - started
            combined = out + "\n" + err
            self.assertEqual(rc, 4, f"{name}: expected exit code 4, got {rc}; output={combined[:800]!r}")
            self.assertTrue(combined.strip(), f"{name}: usage/error output should not be empty")
            self.assertLess(elapsed, 5.0, f"{name}: usage error must exit without network waits (took {elapsed:.2f}s)")
            self.assertNotIn("A" * 43, combined, f"{name}: token value must never be echoed in errors")

    def test_env_token_authenticates_and_cli_token_takes_precedence(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        # Explicit non-leading-dash token so this test exercises CLI --token precedence (argv parsing
        # of base64url tokens that begin with '-' is a harness concern covered elsewhere via env/equals).
        inst = self.make_instance(api, target, start=True, tunnelToken="QA_CliToken_EnvAndArgv_0123456789")
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]

        # Only HTTPPROXY_TUNNEL_TOKEN (no --token) authenticates; process stays in the foreground.
        env_client = self.start_client(server_port=tp, token=token, env_token=True, insecure=True,
                                       client_id="env-only", label="client-env-only")
        self.wait_connected(api, iid, 1, timeout=5.0)
        self.assertTrue(env_client.is_running(), "client must run in the foreground until signalled")
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200, "request via env-token client")
        logs = env_client.logs_text(100000)
        self.assertTrue(logs.strip(), "client logs must be redirectable/captured")
        self.assertNotIn(token, logs, "client logs must not contain the complete tunnel token")
        env_client.kill_tree()
        self.wait_connected(api, iid, 0, timeout=5.0)

        # CLI --token wins when the environment carries a different (wrong) token.
        wrong_env_token = "E" * 43
        cli_client = self.start_client(
            server_port=tp, token=token, insecure=True, client_id="cli-wins", label="client-cli-wins",
            env={"HTTPPROXY_TUNNEL_TOKEN": wrong_env_token},
        )
        self.wait_connected(api, iid, 1, timeout=5.0)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200, "request via --token precedence")
        self.assertTrue(cli_client.is_running())
        logs2 = cli_client.logs_text(100000)
        self.assertNotIn(token, logs2)
        self.assertNotIn(wrong_env_token, logs2)
        cli_client.kill_tree()


@runner.tag("tunnel", "p1")
class TestD02TunnelTls(S.ProxyCase):
    """TC-D02 (R-53/R-158): default verification, --tls-ca hostname check, --insecure, TLS 1.2/1.3."""

    TC_ID = "TC-D02"
    REQUIREMENTS = ("R-53", "R-158")

    def test_untrusted_exits_3_ca_trust_succeeds_and_hostname_mismatch_exits_3(self):
        bundle = pki.write_bundle(self.run_dir / "pki-d02")
        server, api = self.tls_server_with_bundle(bundle, label="tls-d02", which="localhost_only")
        target = self.start_target()
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]

        # 1) Default self-signed/unknown CA, no --tls-ca/--insecure -> exit 3.
        rc, out, err = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp, "--token", token, "--client-id", "d02-untrusted"],
            timeout=12.0,
        )
        combined = out + "\n" + err
        self.assertEqual(rc, 3, f"untrusted cert must exit 3, got {rc}; output={combined[:1200]!r}")
        self.assertRegex(combined, r"(?i)(certificate|cert|证书|tls|unknown.?issuer|self.?signed|verify|校验|验证)",
                         f"logs should state certificate verification failure: {combined[:1200]!r}")
        self.assertNotIn(token, combined, "certificate failure logs must not leak the token")
        time.sleep(0.2)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0)

        # 2) --tls-ca with matching SAN hostname (localhost) authenticates.
        good = self.start_client(server_port=tp, server_host="localhost", token=token, insecure=False,
                                 tls_ca=bundle.ca_crt, client_id="d02-ca-ok", label="client-ca-ok", env_token=True)
        self.wait_connected(api, iid, 1, timeout=6.0)
        self.assertTrue(good.is_running(), "--tls-ca verified client should stay connected")
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        good.kill_tree()
        self.wait_connected(api, iid, 0, timeout=5.0)

        # 3) Same CA but --server-host 127.0.0.1 does not match a localhost-only certificate -> exit 3.
        rc2, out2, err2 = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp, "--token", token,
             "--tls-ca", bundle.ca_crt, "--client-id", "d02-mismatch"],
            timeout=12.0,
        )
        combined2 = out2 + "\n" + err2
        self.assertEqual(rc2, 3, f"hostname mismatch must exit 3, got {rc2}; output={combined2[:1200]!r}")
        self.assertNotIn(token, combined2)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0)

    def test_insecure_warns_tls12_tls13_work_and_no_client_certificate_is_required(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]

        # TLS 1.2 and TLS 1.3 are accepted by the tunnel listener.
        v12 = http_raw.tls_version_handshake("127.0.0.1", tp, "1.2", timeout=3.0)
        # SSLSocket.version() returns the protocol string ("TLSv1.2") on Python 3.13; accept the enum too.
        self.assertIn(v12, ("TLSv1.2", ssl.TLSVersion.TLSv1_2), f"expected TLS1.2, negotiated {v12!r}")
        v13 = http_raw.tls_version_handshake("127.0.0.1", tp, "1.3", timeout=3.0)
        self.assertIn(v13, ("TLSv1.3", ssl.TLSVersion.TLSv1_3), f"expected TLS1.3, negotiated {v13!r}")

        # --insecure connects without any client certificate and prints an explicit warning.
        insecure_client = self.start_client(server_port=tp, server_host="127.0.0.1", token=token,
                                            insecure=True, log_level="info", client_id="d02-insecure",
                                            label="client-d02-insecure", env_token=True)
        self.wait_connected(api, iid, 1, timeout=6.0)
        logs = insecure_client.logs_text(100000)
        head = logs[:4000]
        # Match the warning message semantics, not the structured startup field "insecure=true".
        warning_rx = r"(?i)(已跳过.{0,12}证书|不安全|跳过.{0,8}证书|skip.{0,20}(verif|cert)|WARN.{0,80}(insecure|跳过|skip))"
        self.assertRegex(head, warning_rx,
                         f"--insecure must warn on the first screen: {head[:1500]!r}")
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        insecure_client.kill_tree()

        # R-158: help/CLI have no client-certificate/mTLS option; --tls-ca flow required none.
        rc, out, err = self.run_client_cli(["--help"], timeout=10.0)
        combined = out + "\n" + err
        self.assertEqual(rc, 0)
        for option in ("--client-cert", "--client-key", "--cert", "--mtls"):
            self.assertNotIn(option, combined, f"mTLS option {option} must not exist in v1")


@runner.tag("tunnel", "proxy", "p1")
class TestD13ClientRuntimeConstraints(S.ProxyCase):
    """TC-D13 (R-65): insecure warning contrast, no secret in trace logs, no listening ports, non-blocking slow request."""

    TC_ID = "TC-D13"
    REQUIREMENTS = ("R-65",)

    def test_insecure_warning_present_by_default_absent_without_flag(self):
        bundle = pki.write_bundle(self.run_dir / "pki-d13-warn")
        server, api = self.tls_server_with_bundle(bundle, label="tls-d13-warn", which="good")
        target = self.start_target()
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]

        verified = self.start_client(server_port=tp, server_host="localhost", token=token, insecure=False,
                                     tls_ca=bundle.ca_crt, client_id="d13-verified", label="client-d13-verified",
                                     env_token=True)
        self.wait_connected(api, iid, 1, timeout=6.0)
        verified_logs = verified.logs_text(100000)
        self.assertTrue(verified_logs.strip())
        warning_rx = r"(?i)(已跳过.{0,12}证书|不安全|跳过.{0,8}证书|skip.{0,20}(verif|cert)|WARN.{0,80}(insecure|跳过|skip))"
        self.assertNotRegex(verified_logs, warning_rx,
                            f"default verified mode must not print the insecure warning: {verified_logs[:2000]!r}")
        verified.kill_tree()
        self.wait_connected(api, iid, 0, timeout=5.0)

        insecure = self.start_client(server_port=tp, server_host="127.0.0.1", token=token, insecure=True,
                                     log_level="info", client_id="d13-insecure", label="client-d13-insecure",
                                     env_token=True)
        self.wait_connected(api, iid, 1, timeout=6.0)
        first_screen = insecure.logs_text(100000)[:4000]
        self.assertRegex(first_screen, warning_rx,
                         f"--insecure must print an explicit warning: {first_screen[:1500]!r}")
        insecure.kill_tree()

    def test_trace_logs_never_contain_token_or_request_secrets_and_client_listens_nowhere(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]
        client = self.connect_client(api, inst, client_id="d13-trace", log_level="trace", insecure=True)

        run_tag = S.secrets.token_hex(5)
        auth_marker = f"SECRET-AUTH-{run_tag}"
        cookie_marker = f"SECRET-COOKIE-{run_tag}"
        body_marker = f"SECRET-BODY-{run_tag}"
        headers = [("Authorization", f"Bearer {auth_marker}"), ("Cookie", f"sid={cookie_marker}"),
                   ("Content-Type", "application/json")]
        reply = self.proxy(inst, "POST", "/echo", headers=headers,
                           body=('{"marker":"' + body_marker + '"}').encode("utf-8"), timeout=8.0)
        self.assertStatus(reply, 200, "echo with secret markers")
        echoed = reply.json()
        self.assertEqual(echoed["method"], "POST")

        # Give the client logger a moment to flush its trace lines for the completed request.
        time.sleep(0.4)
        logs = client.logs(1000000)
        self.assertTrue(logs.strip(), "trace log output should not be empty")
        for secret_name, secret in (("token", token), ("Authorization marker", auth_marker),
                                    ("Cookie marker", cookie_marker), ("body marker", body_marker)):
            self.assertNotIn(secret, logs, f"{secret_name} must not appear in client trace logs")
        self.assertNotIn(f"Bearer {auth_marker}", logs)
        self.assertNotIn(f"sid={cookie_marker}", logs)

        # The client is a pure outbound process: no TCP LISTEN socket owned by its PID.
        listeners = S.listening_pids_from_netstat().get(client.pid, [])
        self.assertEqual(listeners, [], f"client must not open listening ports: {listeners!r}")
        self.assertTrue(client.is_running())

    def test_slow_request_in_flight_does_not_block_fast_request_or_heartbeats(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, heartbeatIntervalSeconds=1)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="d13-slow", insecure=True)

        baseline = self.snapshot(api, iid)
        base_out = baseline["totals"]["tunnel.heartbeatsOut"]
        base_in = baseline["totals"]["tunnel.heartbeatsIn"]
        slow_result: dict = {}

        def slow_call():
            started = time.monotonic()
            try:
                slow_result["resp"] = self.proxy(inst, "GET", "/slow?ms=3000&id=slow-d13", timeout=10.0)
                slow_result["error"] = None
            except Exception as exc:  # noqa: BLE001
                slow_result["error"] = exc
            slow_result["elapsed"] = time.monotonic() - started

        worker = threading.Thread(target=slow_call, daemon=True)
        worker.start()
        self.wait_target_requests(target, "/slow", 1, timeout=5.0)

        t0 = time.monotonic()
        fast = self.proxy(inst, "GET", "/ok", timeout=5.0)
        fast_elapsed = time.monotonic() - t0
        self.assertStatus(fast, 200, "fast request while a slow request is in flight")
        self.assertLessEqual(fast_elapsed, 1.0,
                             f"fast request must not wait behind the 3s slow request (took {fast_elapsed:.2f}s)")
        self.assertEqual(fast.body, b"0123456789")

        # Heartbeats keep flowing while the long request is still being served.
        snap = self.wait_snapshot(
            api,
            lambda s: s["totals"]["tunnel.heartbeatsOut"] >= base_out + 1
            and s["totals"]["tunnel.heartbeatsIn"] >= base_in + 1,
            instance_id=iid, timeout=4.5, what="heartbeats during in-flight slow request",
        )
        self.assertGreaterEqual(snap["totals"]["tunnel.heartbeatsOut"], base_out + 1)
        self.assertGreaterEqual(snap["totals"]["tunnel.heartbeatsIn"], base_in + 1)

        worker.join(timeout=8.0)
        self.assertFalse(worker.is_alive(), "slow request did not complete")
        self.assertIsNone(slow_result.get("error"), f"slow request failed: {slow_result.get('error')!r}")
        self.assertEqual(slow_result["resp"].status, 200)
        self.assertEqual(slow_result["resp"].body, b"slow:slow-d13")
        self.assertTrue(client.is_running())


if __name__ == "__main__":
    unittest.main(verbosity=2)
