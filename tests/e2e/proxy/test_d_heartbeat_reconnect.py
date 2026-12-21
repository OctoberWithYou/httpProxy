"""TC-D08/D09/D10/D11/D12: heartbeat/half-open, auto-reconnect & exit codes, multi-client
distribution, disconnect tolerance and new-client recovery.

Test-plan v1.1 matrix owners: qa-proxy.  Requirements: R-59, R-60, R-61, R-62,
R-63, R-64 (docs/test-plan.md section 7.D and section 8.5).
"""
from __future__ import annotations

import re
import sys
import threading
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
import runner  # noqa: E402


@runner.tag("tunnel", "resilience", "p1")
class TestD08Heartbeat(S.ProxyCase):
    """TC-D08 (R-59): idle heartbeats keep the tunnel alive; silent half-open link is detected."""

    TC_ID = "TC-D08"
    REQUIREMENTS = ("R-59",)

    def test_idle_heartbeats_keep_client_online_for_five_seconds_without_target_requests(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, heartbeatIntervalSeconds=1)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        client = self.connect_client(api, inst, client_id="d08-idle", insecure=True, expect_count=1)
        connected_at = time.monotonic()
        baseline = self.snapshot(api, iid)
        base_out = baseline["totals"]["tunnel.heartbeatsOut"]
        base_in = baseline["totals"]["tunnel.heartbeatsIn"]

        # Poll for heartbeat growth while the tunnel stays idle; keep observing until the 5s idle window ends.
        snap = self.wait_snapshot(
            api,
            lambda s: s["totals"]["tunnel.heartbeatsOut"] >= base_out + 2
            and s["totals"]["tunnel.heartbeatsIn"] >= base_in + 2,
            instance_id=iid, timeout=6.0, what="bidirectional heartbeats",
        )
        remaining = connected_at + 5.0 - time.monotonic()
        if remaining > 0:
            time.sleep(remaining)
        self.assertLessEqual(snap["totals"]["tunnel.heartbeatsOut"] - base_out, 12,
                             "heartbeat rate is far above the configured 1s interval")
        self.assertTrue(client.is_running(), "client must survive idle time")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1,
                         "idle 5s must not drop the client")
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        self.assertEqual(target.stats()["totalRequests"], 0, "heartbeats must not reach the target")
        self.assertEqual(target.stats()["connections"], 0)
        after = self.snapshot(api, iid)
        self.assertGreaterEqual(after["totals"]["tunnel.heartbeatsOut"], base_out + 3,
                                "expected about one outbound heartbeat per second")
        self.assertGreaterEqual(after["totals"]["tunnel.heartbeatsIn"], base_in + 3,
                                "expected about one inbound heartbeat per second")
        # HEARTBEAT frames count as tunnel packets but contribute zero payload bytes.
        self.assertGreaterEqual(after["tunnel"]["packetsOutByType"]["HEARTBEAT"], 3)
        self.assertGreaterEqual(after["tunnel"]["packetsInByType"]["HEARTBEAT"], 3)

    def test_half_open_link_detected_within_4s_three_times_then_new_client_recovers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, heartbeatIntervalSeconds=1)
        iid = inst["id"]
        self.enable_fast_metrics(api, 1)
        before = self.snapshot(api, iid)
        timings = []

        for cycle in range(1, 4):
            client = self.connect_client(api, inst, via_relay=True, client_id=f"d08-half-{cycle}",
                                         insecure=True, expect_count=1)
            self.assertIsNotNone(client.relay)
            client.relay.pause()
            paused_at = time.monotonic()
            try:
                self.wait_connected(api, iid, 0, timeout=4.4)
            except AssertionError as exc:
                client.kill()
                client.relay.stop()
                self.fail(f"cycle {cycle}: half-open client not removed within 4s: {exc}")
            elapsed = time.monotonic() - paused_at
            timings.append(elapsed)
            self.assertLessEqual(elapsed, 4.4,
                                 f"cycle {cycle}: heartbeat detection took {elapsed:.2f}s (limit 2*1s + tolerance)")
            current = self.get_instance(api, iid)
            self.assertEqual(current["status"]["state"], "running", "instance must stay running after half-open removal")
            self.assertIsNone(current["status"]["lastError"])
            t0 = time.monotonic()
            reply = self.proxy(inst, "GET", "/ok", timeout=3.5)
            self.assertLessEqual(time.monotonic() - t0, 2.0, "503 after half-open removal must be fast")
            self.assert_proxy_error(reply, 503, "NO_CLIENT_CONNECTED")
            # Clean up the old (frozen) client and relay before the next cycle.
            client.kill()
            client.relay.stop()

        self.dump("d08-half-open-timings.json", {"detectionSeconds": timings})
        self.assertTrue(all(t <= 4.4 for t in timings))
        # Evidence: heartbeat/connection error metric or log keyword must have been recorded.
        after = self.snapshot(api, iid)
        tunnel_errors = sum(v for k, v in (after.get("errorsByCategory") or {}).items() if str(k).startswith("tunnel."))
        before_tunnel_errors = sum(v for k, v in (before.get("errorsByCategory") or {}).items() if str(k).startswith("tunnel."))
        log_text = "\n".join(str(it.get("message", "")) for it in api.logs(limit=500))
        keyword = re.search(r"(?i)(heartbeat|心跳|timeout|超时|dead|disconnect|断开|半开)", log_text)
        self.assertTrue(tunnel_errors > before_tunnel_errors or keyword is not None,
                        f"no heartbeat/connection error evidence in metrics ({tunnel_errors} vs {before_tunnel_errors}) or logs")

        # A new client can connect and serve immediately afterwards.
        fresh = self.connect_client(api, inst, client_id="d08-after", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        self.assertTrue(fresh.is_running())
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)


@runner.tag("tunnel", "resilience", "p1")
class TestD09ReconnectAndExitCodes(S.ProxyCase):
    """TC-D09 (R-60/R-61): exponential backoff, live reconnect, SIGINT exit 0, exit-code matrix & log format."""

    TC_ID = "TC-D09"
    REQUIREMENTS = ("R-60", "R-61")

    @staticmethod
    def _retry_clusters(log_text: str) -> list[float]:
        stamps = []
        for line in log_text.splitlines():
            if not re.search(r"(?i)(retry|retrying|backoff|重试|退避|连接失败|connection.*(fail|refused)|connect.*fail|refused)",
                             line):
                continue
            ms = S.parse_log_timestamp_ms(line)
            if ms is not None:
                stamps.append(ms)
        stamps.sort()
        clusters: list[float] = []
        for ms in stamps:
            if not clusters or ms - clusters[-1] > 500.0:
                clusters.append(ms)
        return clusters

    @staticmethod
    def _retry_records(log_text: str) -> list[dict]:
        """Parse retry log lines: timestamp + declared delay + optional retry_attempt (final RC log format).

        Actual final-RC line (zh): 'WARN 第 1 次退避重试（1 秒后重连） reason=TCP 连接失败 ... retry_attempt=1 delay_secs=1'
        English wording ('retry in 1s', 'delay_secs=1') is accepted too (test-plan OPEN-07 semantic keywords).
        """
        records: list[dict] = []
        for line in log_text.splitlines():
            if not re.search(r"(?i)(retry|retrying|backoff|重试|退避)", line):
                continue
            ms = S.parse_log_timestamp_ms(line)
            if ms is None:
                continue
            m = (re.search(r"delay_secs=(\d+)", line) or re.search(r"(\d+)\s*秒后重连", line)
                 or re.search(r"(?i)(?:retry|retrying|backoff).{0,20}?(?:in\s+)?(\d+)\s*s", line))
            if not m:
                continue
            delay = int(m.group(1))
            attempt_m = re.search(r"retry_attempt=(\d+)", line) or re.search(r"第\s*(\d+)\s*次", line)
            records.append({"ts": ms, "delay": delay, "attempt": int(attempt_m.group(1)) if attempt_m else None})
        records.sort(key=lambda item: item["ts"])
        return records

    @staticmethod
    def _connecting_stamps(log_text: str) -> list[float]:
        stamps = []
        for line in log_text.splitlines():
            if re.search(r"(?i)(连接中|connecting|connect to server|开始连接)", line):
                ms = S.parse_log_timestamp_ms(line)
                if ms is not None:
                    stamps.append(ms)
        stamps.sort()
        return stamps

    def test_backoff_while_instance_down_then_auto_connects_when_instance_starts(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target)  # deliberately left stopped -> tunnelPort refuses connections
        iid = inst["id"]
        client = self.start_client(server_port=inst["tunnelPort"], token=inst["tunnelToken"], insecure=True,
                                   client_id="d09-backoff", log_level="info", label="client-d09-backoff",
                                   env_token=True)
        # Windows loopback reports ECONNREFUSED after ~2s, so failure-to-failure timestamps include OS
        # refusal latency.  Parse the structured retry lines (declared delay 1,2,4,...) and measure the
        # actual wait between each retry log line and the following '连接中' attempt.
        started = time.monotonic()
        records: list[dict] = []
        while time.monotonic() - started < 11.0:
            self.assertTrue(client.is_running(), f"connection refused must not exit the client:\n{client.logs_text(4000)}")
            records = self._retry_records(client.logs_text(500000))
            if len(records) >= 3:
                break
            time.sleep(0.15)
        log_text = client.logs_text(500000)
        self.assertGreaterEqual(len(records), 3,
                                f"expected >=3 backoff retry log records within 11s; records={records!r}; logs=\n{log_text[:8000]}")
        delay_seq = [r["delay"] for r in records[:3]]
        self.assertEqual(delay_seq, [1, 2, 4], f"backoff delay sequence must start 1,2,4 seconds; got {delay_seq!r}")
        connecting = self._connecting_stamps(log_text)
        for idx, rec in enumerate(records[:2]):
            later = [ts for ts in connecting if ts > rec["ts"] + 50.0]
            self.assertTrue(later, f"no connection attempt after retry #{idx + 1}; connecting={connecting!r}")
            waited = (later[0] - rec["ts"]) / 1000.0
            self.assertGreaterEqual(waited, rec["delay"] * 0.8,
                                    f"retry #{idx + 1} reconnected after {waited:.2f}s, shorter than {rec['delay']}s backoff")
            self.assertLessEqual(waited, rec["delay"] + 0.7,
                                 f"retry #{idx + 1} waited {waited:.2f}s instead of ~{rec['delay']}s")
            if rec["attempt"] is not None:
                self.assertEqual(rec["attempt"], idx + 1, "retry_attempt numbering should be sequential")
        self.assertTrue(client.is_running(), "client must keep retrying while the instance is stopped")

        # Starting the instance lets the retrying client authenticate without restarting the process.
        pid_before = client.pid
        self.start_instance(api, iid)
        self.wait_connected(api, iid, 1, timeout=12.0)
        self.assertEqual(client.pid, pid_before, "client must be the same process")
        self.assertTrue(client.is_running())
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=8.0), 200, "request after automatic reconnect")
        logs = client.logs_text(500000)
        self.assertNotIn(inst["tunnelToken"], logs, "client logs must not contain the full token")
        self.assertRegex(logs, r"(?i)(认证成功|已认证|authenticated|已连接|connected|auth)", "logs should record auth success")

    def test_instance_stop_start_client_stays_alive_and_recovers(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="d09-stopstart", insecure=True, expect_count=1)
        pid = client.pid
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)

        self.stop_instance(api, iid)
        self.wait_connected(api, iid, 0, timeout=3.0)
        self.assertTrue(client.is_running(), "client must not exit when the instance stops")
        time.sleep(0.4)
        self.assertTrue(client.is_running())
        self.start_instance(api, iid)
        self.wait_connected(api, iid, 1, timeout=15.0)
        self.assertEqual(client.pid, pid)
        self.assertTrue(client.is_running())
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=8.0), 200)
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")

    def test_ctrl_break_exits_0_within_2s_and_server_count_drops(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client = self.connect_client(api, inst, client_id="d09-sigint", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)

        started = time.monotonic()
        rc = client.proc.stop_graceful(timeout=3.0, event="break")
        elapsed = time.monotonic() - started
        self.assertEqual(rc, 0, f"Ctrl+C/Break must exit 0, got {rc}; logs=\n{client.logs(8000)}")
        self.assertLessEqual(elapsed, 2.5, f"signal exit must finish within ~2s (took {elapsed:.2f}s)")
        logs = client.logs(50000)
        self.assertRegex(logs, r"(?i)(正常退出|退出|graceful|shutting down|signal|SIGINT|Ctrl|exit)",
                         f"logs should record a normal exit: {logs[-2000:]!r}")
        self.wait_connected(api, iid, 0, timeout=2.5)

    def test_ctrl_break_during_backoff_exits_0_immediately(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target)  # stopped -> client is in connection-refused backoff
        client = self.start_client(server_port=inst["tunnelPort"], token=inst["tunnelToken"], insecure=True,
                                   client_id="d09-signal-backoff", log_level="info", label="client-d09-sig-backoff",
                                   env_token=True)
        self.wait_client_log(client, r"(?i)(retry|retrying|backoff|重试|退避|连接失败|refused)", timeout=3.0)
        started = time.monotonic()
        rc = client.stop_graceful(timeout=3.0, event="break")
        elapsed = time.monotonic() - started
        self.assertEqual(rc, 0, f"signal during backoff must exit 0, got {rc}; logs=\n{client.logs_text(6000)}")
        self.assertLessEqual(elapsed, 2.5, f"signal during backoff should exit promptly (took {elapsed:.2f}s)")

    def test_exit_code_matrix_and_structured_debug_logs_without_secrets(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, tp, token = inst["id"], inst["tunnelPort"], inst["tunnelToken"]

        # wrong token -> 2
        rc2, out2, err2 = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp, "--token", "Z" * 43, "--insecure", "--client-id", "d09-rc2"],
            timeout=10.0,
        )
        self.assertEqual(rc2, 2, f"wrong token rc={rc2}: {(out2 + err2)[:800]!r}")
        # untrusted self-signed certificate (no --tls-ca/--insecure) -> 3
        rc3, out3, err3 = self.run_client_cli(
            ["--server-host", "127.0.0.1", "--server-port", tp, "--token", token, "--client-id", "d09-rc3"],
            timeout=12.0,
        )
        self.assertEqual(rc3, 3, f"untrusted cert rc={rc3}: {(out3 + err3)[:800]!r}")
        # unknown / missing arguments -> 4
        rc4a, out4a, err4a = self.run_client_cli(["--help"], timeout=10.0)
        self.assertEqual(rc4a, 0)
        rc4, out4, err4 = self.run_client_cli(["--server-host", "127.0.0.1", "--bogus"], timeout=8.0)
        self.assertEqual(rc4, 4, f"unknown arg rc={rc4}: {(out4 + err4)[:800]!r}")
        rc4b, out4b, err4b = self.run_client_cli([], timeout=8.0, extra_env={"HTTPPROXY_TUNNEL_TOKEN": None})
        self.assertEqual(rc4b, 4, f"missing required args rc={rc4b}: {(out4b + err4b)[:800]!r}")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 0,
                         "failed CLI invocations must not leave online clients")

        # Valid debug-level client: readable structured lines, every line has UTC time + level + message.
        client = self.connect_client(api, inst, client_id="d09-debug", log_level="debug", insecure=True, expect_count=1)
        run_tag = S.secrets.token_hex(4)
        auth_marker = f"SECRET-AUTH-{run_tag}"
        cookie_marker = f"SECRET-COOKIE-{run_tag}"
        reply = self.proxy(inst, "POST", "/echo", headers=[("Authorization", f"Bearer {auth_marker}"),
                                                           ("Cookie", f"sid={cookie_marker}")],
                           body=b'{"k":"v"}', timeout=8.0)
        self.assertStatus(reply, 200)
        time.sleep(0.4)
        logs = client.logs(500000)
        lines = [ln for ln in logs.splitlines() if ln.strip()]
        self.assertGreaterEqual(len(lines), 2, "debug client log should contain multiple lines")
        bad_lines = []
        for line in lines:
            has_ts = S.parse_log_timestamp_ms(line) is not None
            has_level = re.search(r"\b(TRACE|DEBUG|INFO|WARN|ERROR)\b", line, re.IGNORECASE) is not None
            if not (has_ts and has_level):
                bad_lines.append(line)
        self.assertEqual(bad_lines, [], f"every client log line must carry a UTC timestamp and level: {bad_lines[:5]!r}")
        for secret in (token, auth_marker, cookie_marker):
            self.assertNotIn(secret, logs, "debug logs must not contain token/cookie/Authorization values")
        self.assertTrue(client.is_running())


@runner.tag("proxy", "p1")
class TestD10MultiClientDistribution(S.ProxyCase):
    """TC-D10 (R-62): two clients share sequential traffic, one leaving fails over, concurrent /count is unique."""

    TC_ID = "TC-D10"
    REQUIREMENTS = ("R-62",)

    def test_two_clients_balanced_dispatch_failover_and_no_duplicate_dispatch(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        client_a = self.connect_client(api, inst, client_id="mc-a", via_relay=True, insecure=True, expect_count=1)
        client_b = self.connect_client(api, inst, client_id="mc-b", via_relay=True, insecure=True, expect_count=2)
        self.assertIsNotNone(client_a.relay)
        self.assertIsNotNone(client_b.relay)
        base_a = client_a.relay.stats()
        base_b = client_b.relay.stats()

        # 20 sequential non-idempotent POST /count: seq 1..20, each request reaches the target exactly once.
        seqs = []
        for _ in range(20):
            reply = self.proxy(inst, "POST", "/count", body=b"seq", timeout=10.0)
            self.assertStatus(reply, 200, "sequential /count")
            self.assertEqual(reply.header("cache-control"), "no-store")
            seqs.append(reply.json()["seq"])
        self.assertEqual(seqs, list(range(1, 21)), f"non-idempotent /count sequence has gaps/duplicates: {seqs!r}")
        stats = target.stats()
        self.assertEqual(stats["hits"].get("/count"), 20, f"target /count hits: {stats['hits']!r}")
        self.assertEqual(stats["countSeq"], 20)

        after_a = client_a.relay.stats()
        after_b = client_b.relay.stats()
        inc_a = after_a["s2c_bytes"] - base_a["s2c_bytes"]
        inc_b = after_b["s2c_bytes"] - base_b["s2c_bytes"]
        self.assertGreater(inc_a, 0, f"client A relay saw no responses; stats={after_a!r}")
        self.assertGreater(inc_b, 0, f"client B relay saw no responses (all traffic on one client?); stats={after_b!r}")
        share = min(inc_a, inc_b) / float(inc_a + inc_b)
        self.assertGreaterEqual(share, 0.25,
                                f"dispatch is not balanced: A={inc_a} bytes, B={inc_b} bytes (minor share {share:.2f})")
        self.dump("d10-relay-bytes.json", {"A": inc_a, "B": inc_b, "baselineA": base_a, "afterA": after_a,
                                           "baselineB": base_b, "afterB": after_b})

        # Kill B -> B's requests fail over to A; connectedClients 2 -> 1; no loss or duplicate.
        client_b.kill()
        self.wait_connected(api, iid, 1, timeout=2.5)
        self.assertTrue(client_a.is_running())
        base_b_after_kill = client_b.relay.stats()
        seqs2 = []
        for _ in range(5):
            reply = self.proxy(inst, "POST", "/count", body=b"seq", timeout=10.0)
            self.assertStatus(reply, 200, "/count after B left")
            seqs2.append(reply.json()["seq"])
        self.assertEqual(seqs2, list(range(21, 26)), f"requests after failover lost/duplicated: {seqs2!r}")
        stats = target.stats()
        self.assertEqual(stats["hits"].get("/count"), 25)
        self.assertEqual(stats["countSeq"], 25)
        self.assertEqual(client_b.relay.stats()["s2c_bytes"], base_b_after_kill["s2c_bytes"],
                         "a dead client must not receive replayed requests")

        # New client joins; 20 concurrent /count -> 20 distinct seq values, total hits 45, no duplicate execution.
        client_b2 = self.connect_client(api, inst, client_id="mc-b2", via_relay=True, insecure=True, expect_count=2)
        self.assertIsNotNone(client_b2.relay)

        def one_count(_i):
            r = self.proxy(inst, "POST", "/count", body=b"concurrent", timeout=15.0)
            return r.status, r.json().get("seq") if r.status == 200 else None

        with ThreadPoolExecutor(max_workers=20) as pool:
            results = list(pool.map(one_count, range(20)))
        self.assertTrue(all(status == 200 for status, _ in results), f"non-200 in concurrent /count: {results!r}")
        values = [seq for _, seq in results]
        self.assertEqual(len(set(values)), 20, f"duplicate seq returned (re-dispatch?): {values!r}")
        self.assertEqual(sorted(values), list(range(26, 46)), f"unexpected seq set: {sorted(values)!r}")
        stats = target.stats()
        self.assertEqual(stats["hits"].get("/count"), 45, "target must see exactly 45 /count requests in total")
        self.assertEqual(stats["countSeq"], 45)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 2)
        self.assertTrue(client_a.is_running() and client_b2.is_running())


@runner.tag("proxy", "p0")
class TestD11ClientDisconnect(S.ProxyCase):
    """TC-D11 (R-63): forcibly killed client leaves the instance running and serving 503 for >=10s."""

    TC_ID = "TC-D11"
    REQUIREMENTS = ("R-63",)

    def test_kill_client_instance_stays_running_503_and_recovers_ports_offline_10s(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
        client = self.connect_client(api, inst, client_id="d11-solo", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        self.assertEqual(target.stats()["hits"].get("/ok"), 1)
        since_before = self.get_instance(api, iid)["status"]["since"]

        killed_at = time.monotonic()
        client.kill()
        self.wait_connected(api, iid, 0, timeout=2.5)
        kill_detect = time.monotonic() - killed_at
        self.assertLessEqual(kill_detect, 2.0 + 0.3, f"connectedClients must drop within 2s of kill (took {kill_detect:.2f}s)")
        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running", "instance must NOT stop/restart when its last client dies")
        self.assertIsNone(current["status"]["lastError"])
        self.assertEqual(current["desiredState"], "running")
        self.assertEqual(current["status"]["since"], since_before, "instance must not restart/rebind (since unchanged)")

        # Immediate proxy request returns 503 NO_CLIENT_CONNECTED quickly (not refused/timeout).
        t0 = time.monotonic()
        reply = self.proxy(inst, "GET", "/ok", timeout=3.5)
        reply_elapsed = time.monotonic() - t0
        self.assertLessEqual(reply_elapsed, 2.0, f"no-client 503 took {reply_elapsed:.2f}s")
        self.assert_proxy_error(reply, 503, "NO_CLIENT_CONNECTED")
        self.assertEqual(target.stats()["hits"].get("/ok"), 1, "no-client request must not reach the target")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0), "proxyPort must stay listening")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", tp, timeout=2.0), "tunnelPort must stay listening")

        # Stay offline for at least 10 seconds, polling the management API the whole time.
        while time.monotonic() - killed_at < 10.0:
            health = server.health(timeout=2.0)
            self.assertEqual(health.status, 200, "management API must stay healthy while no client is connected")
            time.sleep(0.25)
        later = self.get_instance(api, iid)
        self.assertEqual(later["status"]["state"], "running", "instance still running after >=10s offline")
        self.assertIsNone(later["status"]["lastError"])
        self.assertEqual(later["status"]["connectedClients"], 0)
        self.assertEqual(later["status"]["since"], since_before, "no asynchronous restart/rebind while offline")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", tp, timeout=2.0), "tunnelPort still accepts new TLS handshakes")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0), "proxyPort still accepts TLS")
        self.assertStatus(api.get("/api/instances"), 200)
        self.assert_proxy_error(self.proxy(inst, "GET", "/ok", timeout=3.5), 503, "NO_CLIENT_CONNECTED")

        # Logs record the disconnect together with a reason.
        self.wait_log(
            api,
            lambda it: re.search(r"(?i)(disconnect|断开|关闭|closed|eof|reset|rst|gone|下线|离开|终止)",
                                 str(it.get("message", ""))) is not None
            and (it.get("instanceId") in (iid, None)),
            timeout=3.0, what="client disconnect log entry with reason",
        )

    def test_two_clients_kill_one_other_continues_without_duplicates(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid = inst["id"]
        first = self.connect_client(api, inst, client_id="d11-a", insecure=True, expect_count=1)
        second = self.connect_client(api, inst, client_id="d11-b", insecure=True, expect_count=2)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        since_before = self.get_instance(api, iid)["status"]["since"]

        first.kill()
        self.wait_connected(api, iid, 1, timeout=2.5)
        self.assertTrue(second.is_running())
        self.assertFalse(first.is_running())
        for _ in range(3):
            reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
            self.assertStatus(reply, 200, "remaining client serves after the other is killed")
            self.assertEqual(reply.body, b"0123456789")
        seqs = []
        for _ in range(2):
            reply = self.proxy(inst, "POST", "/count", body=b"x", timeout=5.0)
            self.assertStatus(reply, 200)
            seqs.append(reply.json()["seq"])
        self.assertEqual(seqs, [1, 2], f"duplicate execution after client kill: {seqs!r}")
        current = self.get_instance(api, iid)
        self.assertEqual(current["status"]["state"], "running")
        self.assertEqual(current["status"]["connectedClients"], 1)
        self.assertEqual(current["status"]["since"], since_before)
        self.assertEqual(target.stats()["hits"].get("/ok"), 4)
        self.assertEqual(target.stats()["countSeq"], 2)


@runner.tag("proxy", "p0")
class TestD12NewClientRecovery(S.ProxyCase):
    """TC-D12 (R-64): kill + fresh client recovery repeated 3 rounds; auto-reconnecting old client recovers too."""

    TC_ID = "TC-D12"
    REQUIREMENTS = ("R-64",)

    def test_three_rounds_kill_client_new_client_recovers_same_instance(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True)
        iid, pp, tp = inst["id"], inst["proxyPort"], inst["tunnelPort"]
        since_before = self.get_instance(api, iid)["status"]["since"]
        hits = 0
        dead_clients = []
        for round_no in range(1, 4):
            client = self.connect_client(api, inst, client_id=f"d12-round-{round_no}", insecure=True, expect_count=1)
            reply = self.proxy(inst, "GET", "/ok", timeout=5.0)
            self.assertStatus(reply, 200, f"round {round_no}: request after fresh client connects")
            self.assertEqual(reply.body, b"0123456789")
            hits += 1
            stats = target.stats()
            self.assertEqual(stats["hits"].get("/ok"), hits, f"round {round_no}: target should receive exactly one new request")
            current = self.get_instance(api, iid)
            self.assertEqual(current["status"]["state"], "running")
            self.assertEqual(current["status"]["since"], since_before, f"round {round_no}: instance restarted? since changed")
            self.assertEqual(current["status"]["connectedClients"], 1)

            client.kill()
            dead_clients.append(client)
            self.wait_connected(api, iid, 0, timeout=2.5)
            self.assert_proxy_error(self.proxy(inst, "GET", "/ok", timeout=3.5), 503, "NO_CLIENT_CONNECTED")
            self.assertEqual(target.stats()["hits"].get("/ok"), hits, f"round {round_no}: 503 must not reach target")
            current = self.get_instance(api, iid)
            self.assertEqual(current["status"]["state"], "running")
            self.assertEqual(current["desiredState"], "running")
            self.assertIsNone(current["status"]["lastError"])
            self.assertEqual(current["status"]["since"], since_before, f"round {round_no}: instance restarted while idle")

        # All killed clients are gone; ports remain healthy; a final client restores service.
        for dead in dead_clients:
            self.assertFalse(dead.is_running())
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", pp, timeout=2.0))
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", tp, timeout=2.0))
        final = self.connect_client(api, inst, client_id="d12-final", insecure=True, expect_count=1)
        self.assertStatus(self.proxy(inst, "GET", "/ok", timeout=5.0), 200)
        self.assertEqual(target.stats()["hits"].get("/ok"), hits + 1)
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)
        self.assertEqual(self.get_instance(api, iid)["status"]["since"], since_before)
        final.kill()
        self.wait_connected(api, iid, 0, timeout=2.5)

    def test_auto_reconnecting_client_recovers_after_server_removal_without_process_restart(self):
        target = self.start_target()
        server = self.start_server()
        api = self.new_api(server)
        inst = self.make_instance(api, target, start=True, heartbeatIntervalSeconds=1)
        iid = inst["id"]
        client = self.connect_client(api, inst, via_relay=True, client_id="d12-auto", insecure=True, expect_count=1)
        pid = client.pid
        self.assertIsNotNone(client.relay)
        client.relay.pause()
        try:
            self.wait_connected(api, iid, 0, timeout=4.5)
        except AssertionError as exc:
            client.kill()
            client.relay.stop()
            self.fail(f"server did not remove the paused tunnel: {exc}")
        self.assertTrue(client.is_running(), "client process must remain alive and retrying")
        self.assertEqual(self.get_instance(api, iid)["status"]["state"], "running")
        client.relay.resume()
        try:
            self.wait_connected(api, iid, 1, timeout=12.0)
        except AssertionError as exc:
            self.fail(f"old client did not re-authenticate after relay resume: {exc}; logs=\n{client.logs(5000)}")
        self.assertTrue(client.is_running())
        self.assertEqual(client.pid, pid, "recovery must happen in the same client process (no restart)")
        reply = self.proxy(inst, "GET", "/ok", timeout=6.0)
        self.assertStatus(reply, 200, "request after auto-reconnecting old client")
        self.assertEqual(reply.body, b"0123456789")
        self.assertEqual(self.get_instance(api, iid)["status"]["connectedClients"], 1)


if __name__ == "__main__":
    unittest.main(verbosity=2)
