"""TC-F01 / TC-F02 / TC-F07 / TC-B17：服务端配置清单、GET/PATCH/pendingRestart 原子性、严格校验与固定封禁阈值。

断言来源：docs/api-contract.md §4.5、docs/config.md §3、docs/requirements.md
R-86、R-87、R-92、R-97、R-32、R-157。
"""
from __future__ import annotations

import dataclasses
import json
import sys
import time
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import pki  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402

VICTIM = "127.0.0.1"
ADMIN_HOST = "::1"
SENSITIVE_CONFIG_WORDS = (
    "ban", "lock", "threshold", "attempt", "password", "user", "sso", "mfa", "syslog", "otlp",
    "webhook", "smtp", "notify", "alert", "remote", "email", "rbac", "captcha",
)


def _write_tls_pair(server: harness.ServerHandle, case: qa.QaCase, *, crt_name: str = "server-good.crt",
                    key_name: str = "server-good.key") -> tuple[str, str]:
    bundle = pki.write_bundle(case.run_dir / "pki-bundle")
    cert = qa.copy_file(Path(bundle.directory) / crt_name, server.path("certs", "server.crt"))
    key = qa.copy_file(Path(bundle.directory) / key_name, server.path("certs", "server.key"))
    case.assertTrue(cert.is_file() and key.is_file())
    return "certs/server.crt", "certs/server.key"


@runner.tag("config", "p0")
class TCF01ConfigSurfaceTest(qa.QaCase):
    """TC-F01：15 个可写 + 4 个只读项唯一来源、逐项可 PATCH 回读、清单外 422、无外发配置（R-86、R-157）。"""

    TC_ID = "TC-F01"
    REQUIREMENTS = ("R-86", "R-157", "R-12")
    ALSO_COVERS = ("TC-A06",)

    def test_config_surface_is_exactly_15_writable_and_4_readonly(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server)
        cfg = admin.get("/api/config").json()
        self.assertEqual(set(cfg.keys()), {"values", "effective", "pendingRestart", "applyMode", "readOnly"},
                         f"GET /api/config top-level keys mismatch: {sorted(cfg.keys())}")
        self.assertEqual(set(cfg["values"].keys()), set(qa.WRITABLE_CONFIG_FIELDS), "values must be exactly the 15 writable fields")
        self.assertEqual(len(cfg["values"]), 15)
        self.assertEqual(set(cfg["applyMode"].keys()), set(qa.WRITABLE_CONFIG_FIELDS))
        self.assertEqual(cfg["applyMode"], qa.APPLY_MODE, "applyMode must be 4 restart + 11 hot per config.md §3.2")
        self.assertEqual(sum(1 for v in cfg["applyMode"].values() if v == "restart"), 4)
        self.assertEqual(sum(1 for v in cfg["applyMode"].values() if v == "hot"), 11)
        self.assertEqual(set(cfg["readOnly"].keys()), set(qa.READONLY_FIELDS), "readOnly must expose exactly 4 items")
        self.assertEqual(len(cfg["readOnly"]), 4)
        for key in qa.WRITABLE_CONFIG_FIELDS:
            self.assertIn(key, cfg["effective"], f"effective missing writable field {key}")
        for key in qa.READONLY_FIELDS:
            self.assertIn(key, cfg["effective"], f"effective missing read-only item {key}")
            self.assertEqual(cfg["effective"][key], cfg["readOnly"][key], f"effective.{key} must equal readOnly.{key}")
        self.assertEqual(Path(cfg["readOnly"]["dataDir"]).resolve(), server.data_dir.resolve())
        self.assertEqual(Path(cfg["readOnly"]["staticDir"]).resolve(), self.cfg.web_out.resolve())
        self.assertEqual(Path(cfg["readOnly"]["metricsDbPath"]).resolve(),
                         (server.data_dir / "metrics" / "metrics.db").resolve(), "metricsDbPath is fixed under dataDir")
        health = server.health().json()
        self.assertEqual(cfg["readOnly"]["version"], health["version"])
        self.assertTrue(cfg["readOnly"]["version"])
        # No ban/remote-exfil/alerting configuration knobs exist anywhere in the config surface.
        for surface in ("values", "readOnly", "applyMode", "effective"):
            for key in cfg[surface]:
                self.assertFalse(any(word in key.lower() for word in SENSITIVE_CONFIG_WORDS),
                                 f"{surface}.{key} looks like a forbidden ban/remote/user-management knob")

        before = json.dumps(cfg["values"], sort_keys=True)
        for idx, payload in enumerate((
            {"banEnabled": False}, {"loginMaxFailures": 3}, {"banDurationSeconds": 1},
            {"loginThresholds": [5, 10, 15]}, {"alertWebhook": "https://example.invalid/hook"},
            {"syslogHost": "127.0.0.1"}, {"otlpEndpoint": "http://127.0.0.1:4317"}, {"unknownField": 1},
        )):
            resp = admin.patch("/api/config", json_body=payload)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(next(iter(payload)), fields, f"unknown field #{idx} {payload} must be reported in details[].field")
            self.assertEqual(json.dumps(admin.get("/api/config").json()["values"], sort_keys=True), before,
                             "rejected unknown-field PATCH must not change any value")
        self.assertEqual(set(admin.get("/api/config").json()["values"].keys()), set(qa.WRITABLE_CONFIG_FIELDS))

    def test_every_writable_field_can_be_patched_and_read_back(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server)
        hot_alternatives = {
            "sessionTtlSeconds": 3600,
            "logLevel": "debug",
            "logRetentionDays": 3,
            "auditRetentionDays": 30,
            "metricsIntervalSeconds": 2,
            "metricsRetentionDays": 4,
            "metricsMaxIps": 500,
            "metricsMaxPaths": 50,
            "metricsStoreTopIps": 20,
            "metricsStoreTopPaths": 30,
        }
        for field, value in hot_alternatives.items():
            resp = admin.patch("/api/config", json_body={field: value})
            self.assertStatus(resp, 200, f"PATCH {field}")
            body = resp.json()
            self.assertEqual(body["values"][field], value, f"PATCH {field}: values must reflect the new value")
            self.assertEqual(body["effective"][field], value, f"PATCH {field}: hot field must be effective immediately")
            cfg = admin.get("/api/config").json()
            self.assertEqual(cfg["values"][field], value, f"GET after PATCH {field}")
            self.assertEqual(cfg["effective"][field], value)
            on_disk = json.loads(server.path("server.json").read_text(encoding="utf-8"))
            self.assertEqual(on_disk[field], value, f"server.json must persist {field}")

        # Boolean hot field: false is effective immediately, true restores.
        resp = admin.patch("/api/config", json_body={"metricsEnabled": False})
        self.assertStatus(resp, 200)
        self.assertIs(resp.json()["values"]["metricsEnabled"], False)
        self.assertIs(resp.json()["effective"]["metricsEnabled"], False)
        snap = admin.get("/api/metrics/snapshot")
        self.assertStatus(snap, 200)
        self.assertIs(snap.json().get("enabled"), False, "metricsEnabled=false must disable the snapshot")
        resp = admin.patch("/api/config", json_body={"metricsEnabled": True})
        self.assertStatus(resp, 200)
        self.assertIs(resp.json()["effective"]["metricsEnabled"], True)

        # Restart-mode fields change values immediately, effective only after restart, flagged in pendingRestart.
        new_port = self.ports.lease()
        resp = admin.patch("/api/config", json_body={"adminBind": "127.0.0.1", "adminPort": new_port})
        self.assertStatus(resp, 200)
        body = resp.json()
        self.assertEqual(body["values"]["adminBind"], "127.0.0.1")
        self.assertEqual(body["values"]["adminPort"], new_port)
        self.assertEqual(body["effective"]["adminBind"], "0.0.0.0", "adminBind is restart-only: effective stays the running value")
        self.assertEqual(body["effective"]["adminPort"], server.admin_port, "adminPort is restart-only: effective stays the running port")
        self.assertEqual(body["pendingRestart"], ["adminBind", "adminPort"])

        cert_path, key_path = _write_tls_pair(server, self)
        resp = admin.patch("/api/config", json_body={"tlsCertFile": cert_path, "tlsKeyFile": key_path})
        self.assertStatus(resp, 200, "valid PEM pair must be accepted by PATCH")
        body = resp.json()
        self.assertEqual(body["values"]["tlsCertFile"], cert_path)
        self.assertEqual(body["values"]["tlsKeyFile"], key_path)
        self.assertIsNone(body["effective"]["tlsCertFile"], "configured TLS files only take effect after restart")
        self.assertIsNone(body["effective"]["tlsKeyFile"])
        self.assertEqual(body["pendingRestart"], ["adminBind", "adminPort", "tlsCertFile", "tlsKeyFile"],
                         "pendingRestart must list all four differing restart fields in table order")

        cfg = admin.get("/api/config").json()
        for field, value in {**hot_alternatives, "adminBind": "127.0.0.1", "adminPort": new_port,
                             "tlsCertFile": cert_path, "tlsKeyFile": key_path}.items():
            self.assertEqual(cfg["values"][field], value, f"final GET values mismatch for {field}")
        on_disk = json.loads(server.path("server.json").read_text(encoding="utf-8"))
        self.assertEqual(set(on_disk.keys()), set(qa.WRITABLE_CONFIG_FIELDS))
        self.assertEqual(on_disk["tlsCertFile"], cert_path)
        self.assertEqual(on_disk["tlsKeyFile"], key_path)
        self.assertNotIn("PRIVATE KEY", server.path("server.json").read_text(encoding="utf-8"),
                         "server.json must store only the key path, never private-key content")

    def test_patch_response_is_isomorphic_to_get(self):
        server = self.start_api_server()
        admin = self.admin(server)
        resp = admin.patch("/api/config", json_body={"logLevel": "warn"})
        self.assertStatus(resp, 200)
        body = resp.json()
        self.assertEqual(set(body.keys()), {"values", "effective", "pendingRestart", "applyMode", "readOnly"})
        self.assertEqual(body, admin.get("/api/config").json(), "PATCH response must equal the subsequent GET view")


@runner.tag("config", "p0", "zero_config")
class TCF02ConfigLifecycleTest(qa.QaCase):
    """TC-F02：零配置默认值/applyMode/pendingRestart=[]、热字段生效、重启字段生效与原子校验（R-87）。"""

    TC_ID = "TC-F02"
    REQUIREMENTS = ("R-87",)

    @staticmethod
    def _start_configured_without_cli_port(case, data_dir, port, *, seed=None, label="server-configured"):
        """Start the real server with NO --admin-port/--admin-bind CLI overrides.

        Environment note (final RC acceptance host): TCP port 9443 lies inside the Windows excluded port range
        9368-9467 (bind fails with WSAEACCES 10013), so the literal zero-config default port cannot be bound.
        Equivalence: pre-seed server.json with the 15 canonical defaults except adminPort=<leased free port>,
        then omit both CLI restart-field overrides.  All other zero-config semantics (values==defaults,
        effective==values, pendingRestart==[], applyMode, readOnly) are exercised identically.
        """
        if seed is not None:
            data_dir.mkdir(parents=True, exist_ok=True)
            (data_dir / "server.json").write_text(json.dumps(seed, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        cfg2 = dataclasses.replace(case.cfg, default_admin_port=int(port))
        return case.start_server(data_dir=data_dir, use_default_admin_port=True, use_default_bind=True, cfg=cfg2, label=label)

    def test_zero_config_defaults_apply_mode_and_pending_restart_empty(self):
        lease = self.ports.lease()
        seed = dict(qa.DEFAULT_CONFIG)
        seed["adminPort"] = lease
        data_dir = self.run_dir / "configured-data"
        server = self._start_configured_without_cli_port(self, data_dir, lease, seed=seed, label="server-zero-config")
        admin = self.admin(server)
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"], seed, "values must equal the contract defaults except the pre-seeded free adminPort")
        for key in qa.WRITABLE_CONFIG_FIELDS:
            self.assertEqual(cfg["effective"][key], seed[key], f"effective.{key} must equal values without CLI override")
        self.assertEqual(cfg["pendingRestart"], [], "no differing CLI override => pendingRestart must be []")
        self.assertEqual(cfg["applyMode"], qa.APPLY_MODE)
        self.assertEqual(set(cfg["readOnly"].keys()), set(qa.READONLY_FIELDS))
        self.assertEqual(cfg["effective"]["adminBind"], "0.0.0.0", "default adminBind is 0.0.0.0")
        # Default-value contract: fresh dataDir + only --admin-port overridden still persists the built-in default 9443 in values.
        fresh = self.start_api_server(wildcard=True, label="server-default-value-check")
        fresh_cfg = self.admin(fresh).get("/api/config").json()
        self.assertEqual(fresh_cfg["values"], qa.DEFAULT_CONFIG, "fresh dataDir values must equal the 15 contract defaults (adminPort 9443)")
        self.assertEqual(fresh_cfg["effective"]["adminPort"], fresh.admin_port)
        self.assertEqual(fresh_cfg["pendingRestart"], ["adminPort"], "CLI --admin-port override vs default is flagged as pendingRestart")

    def test_hot_patch_updates_values_effective_without_pending_restart(self):
        lease = self.ports.lease()
        seed = dict(qa.DEFAULT_CONFIG)
        seed["adminPort"] = lease
        data_dir = self.run_dir / "configured-hot-data"
        server = self._start_configured_without_cli_port(self, data_dir, lease, seed=seed, label="server-zero-hot")
        admin = self.admin(server)
        resp = admin.patch("/api/config", json_body={"logLevel": "debug", "metricsIntervalSeconds": 1})
        self.assertStatus(resp, 200)
        body = resp.json()
        self.assertEqual(body["values"]["logLevel"], "debug")
        self.assertEqual(body["values"]["metricsIntervalSeconds"], 1)
        self.assertEqual(body["effective"]["logLevel"], "debug", "logLevel is hot and must apply immediately")
        self.assertEqual(body["effective"]["metricsIntervalSeconds"], 1, "metricsIntervalSeconds is hot")
        self.assertEqual(body["pendingRestart"], [], "hot-only PATCH must leave pendingRestart empty")
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "debug")
        self.assertEqual(cfg["effective"]["logLevel"], "debug")
        on_disk = json.loads(server.path("server.json").read_text(encoding="utf-8"))
        self.assertEqual(on_disk["logLevel"], "debug")
        self.assertEqual(on_disk["metricsIntervalSeconds"], 1)

        def interval_applied() -> bool:
            snap = admin.get("/api/metrics/snapshot")
            return snap.status == 200 and snap.json().get("enabled") is True and snap.json().get("intervalSeconds") == 1

        ok, last = harness.poll_until(interval_applied, timeout=3.0, interval=0.1)
        self.assertTrue(ok, f"metricsIntervalSeconds=1 must be effective within <=2s, last snapshot interval={last}")

    def test_restart_fields_pending_and_effective_after_restart(self):
        old_port = self.ports.lease()
        seed = dict(qa.DEFAULT_CONFIG)
        seed["adminPort"] = old_port
        data_dir = self.run_dir / "configured-restart-data"
        server = self._start_configured_without_cli_port(self, data_dir, old_port, seed=seed, label="server-zero-restart")
        admin = self.admin(server)
        new_port = self.ports.lease()
        self.assertNotEqual(new_port, old_port)
        resp = admin.patch("/api/config", json_body={"adminPort": new_port})
        self.assertStatus(resp, 200)
        body = resp.json()
        self.assertEqual(body["values"]["adminPort"], new_port, "values reflects the persisted new adminPort")
        self.assertEqual(body["effective"]["adminPort"], old_port, "effective stays on the running port until restart")
        self.assertEqual(body["pendingRestart"], ["adminPort"])
        # Old port still serves until restart (the patched port is not bound yet).
        self.assertStatus(http_raw.https_get(old_port, "/api/health", host="127.0.0.1"), 200, "old admin port serves until restart")
        self.assertTrue(harness.tcp_refused("127.0.0.1", new_port), "new adminPort must not be bound before restart")

        server.stop_self(timeout=10.0)
        # Restart with NO CLI overrides: server binds values.adminPort=new_port; values==effective and pendingRestart clears.
        restarted = self._start_configured_without_cli_port(self, data_dir, new_port, seed=None, label="server-zero-restart-newport")
        self.assertEqual(restarted.admin_port, new_port)
        self.assertStatus(http_raw.https_get(new_port, "/api/health", host="127.0.0.1"), 200, "new adminPort serves after restart")
        self.assertTrue(harness.tcp_refused("127.0.0.1", old_port), "old admin port must be closed after restarting on the new port")
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"]["adminPort"], new_port)
        self.assertEqual(cfg["effective"]["adminPort"], new_port)
        self.assertEqual(cfg["pendingRestart"], [], "after restart effective==values, pendingRestart must be []")

        # adminBind change is also restart-mode and flagged until restored.
        resp = admin2.patch("/api/config", json_body={"adminBind": "127.0.0.1"})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["values"]["adminBind"], "127.0.0.1")
        self.assertEqual(resp.json()["effective"]["adminBind"], "0.0.0.0")
        self.assertEqual(resp.json()["pendingRestart"], ["adminBind"])
        resp = admin2.patch("/api/config", json_body={"adminBind": "0.0.0.0"})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["pendingRestart"], [], "restoring the effective value clears pendingRestart")
        self.assertStatus(admin2.get("/api/instances"), 200, "session stays usable after config patches")

    def test_patch_validation_is_atomic_and_enforces_auth_then_csrf(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        baseline = self.max_audit_id(admin)
        file_before = server.path("server.json").read_text(encoding="utf-8")

        atomic = admin.patch("/api/config", json_body={"logLevel": "debug", "adminPort": 0})
        body = self.assert_error(atomic, 422, "VALIDATION_FAILED")
        fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
        self.assertIn("adminPort", fields, f"details[].field must point at adminPort: {body!r}")
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "info", "atomic PATCH: valid sibling logLevel must not be applied")
        self.assertEqual(cfg["effective"]["logLevel"], "info")
        self.assertEqual(cfg["values"]["adminPort"], 9443)
        self.assertEqual(self.audit_since(admin, baseline, action="config.update"), [],
                         "rejected PATCH must not emit config.update audit")
        self.assertEqual(server.path("server.json").read_text(encoding="utf-8"), file_before,
                         "rejected PATCH must not rewrite server.json")

        anon = server.new_api(login=False)
        self.assert_error(anon.get("/api/config"), 401, "UNAUTHENTICATED")
        self.assert_error(anon.patch("/api/config", csrf=False, json_body={"logLevel": "debug"},
                                     headers=[("X-CSRF-Token", "0" * 64)]), 401, "UNAUTHENTICATED")
        missing_csrf = admin.request("PATCH", "/api/config", json_body={"logLevel": "debug"}, csrf=False)
        self.assert_error(missing_csrf, 403, "CSRF_INVALID")
        self.assertEqual(admin.get("/api/config").json()["values"]["logLevel"], "info")

        for key in ("effective", "pendingRestart", "applyMode", "readOnly", "dataDir", "staticDir",
                    "metricsDbPath", "version", "definitelyUnknown"):
            payload = {key: "x"}
            resp = admin.patch("/api/config", json_body=payload)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(key, fields, f"PATCH {{{key!r}: ...}} must report details[].field={key!r}")
        self.assertEqual(admin.get("/api/config").json()["values"], qa.DEFAULT_CONFIG)
        self.assertEqual(self.audit_since(admin, baseline, action="config.update"), [])


@runner.tag("config", "validation", "p1")
class TCF07ConfigValidationTest(qa.QaCase):
    """TC-F07：数值边界/类型严格校验、枚举/布尔/字符串、TLS 成对与配对、多错误汇总与原子性（R-92）。"""

    TC_ID = "TC-F07"
    REQUIREMENTS = ("R-92",)

    def test_numeric_fields_reject_bounds_and_wrong_types_and_accept_boundaries(self):
        server = self.start_api_server()
        admin = self.admin(server)
        all_ranges = dict(qa.CONFIG_RANGES)
        all_ranges["adminPort"] = qa.ADMIN_PORT_RANGE
        for field, (lo, hi) in all_ranges.items():
            bad_values = [lo - 1, hi + 1, "10", 10.5, True, None, -1]
            seen: list[object] = []
            for bad in bad_values:
                if bad in seen and not isinstance(bad, bool):
                    continue
                seen.append(bad)
                resp = admin.patch("/api/config", json_body={field: bad})
                body = self.assert_error(resp, 422, "VALIDATION_FAILED")
                fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
                self.assertIn(field, fields, f"PATCH {{{field!r}: {bad!r}}} must report details[].field={field!r}, got {body!r}")
                self.assertEqual(admin.get("/api/config").json()["values"][field], qa.DEFAULT_CONFIG[field],
                                 f"rejected value {bad!r} for {field} must not change persisted values")
            # Valid boundary values are accepted.
            for good in (lo, hi):
                resp = admin.patch("/api/config", json_body={field: good})
                self.assertStatus(resp, 200, f"PATCH {field}={good} (valid boundary)")
                self.assertEqual(resp.json()["values"][field], good)
            # Restore default so subsequent fields start from a clean baseline.
            resp = admin.patch("/api/config", json_body={field: qa.DEFAULT_CONFIG[field]})
            self.assertStatus(resp, 200, f"restore {field} default")
            self.assertEqual(admin.get("/api/config").json()["values"], qa.DEFAULT_CONFIG)

    def test_enum_boolean_string_and_tls_pair_validation(self):
        server = self.start_api_server()
        admin = self.admin(server)
        baseline = self.max_audit_id(admin)
        checks: list[tuple[str, list[object]]] = [
            ("logLevel", ["verbose", "INFO", "Debug", "", 1, True, None]),
            ("metricsEnabled", ["yes", "true", 1, 0, None, []]),
            ("adminBind", ["localhost", "0.0.0.0:80", "999.1.1.1", " 0.0.0.0", ":::", "127.0.0.1/24", 123, None, ""]),
        ]
        for field, bad_values in checks:
            for bad in bad_values:
                resp = admin.patch("/api/config", json_body={field: bad})
                body = self.assert_error(resp, 422, "VALIDATION_FAILED")
                fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
                self.assertIn(field, fields, f"PATCH {{{field!r}: {bad!r}}} must report details[].field={field!r}")
                self.assertEqual(admin.get("/api/config").json()["values"][field], qa.DEFAULT_CONFIG[field])

        bundle = pki.write_bundle(self.run_dir / "pki-bundle")
        cert_dir = server.path("certs")
        cert_dir.mkdir(parents=True, exist_ok=True)
        # Copy raw material into dataDir-relative paths for validation probes.
        for name in ("server-good.crt", "server-good.key", "mismatch.crt", "mismatch.key", "corrupted.crt", "target-good.key"):
            qa.copy_file(Path(bundle.directory) / name, cert_dir / name)
        tls_bad_pairs: list[tuple[str, str, str]] = [
            ("single cert only", "certs/server-good.crt", None),
            ("single key only", None, "certs/server-good.key"),
            ("nonexistent files", "certs/does-not-exist.crt", "certs/does-not-exist.key"),
            ("empty strings", "", ""),
            ("overlong paths", "a" * 1025, "b" * 1025),
            ("mismatched cert/key", "certs/mismatch.crt", "certs/mismatch.key"),
            ("corrupted cert", "certs/corrupted.crt", "certs/server-good.key"),
            ("cert with wrong key", "certs/server-good.crt", "certs/target-good.key"),
        ]
        for label, cert_path, key_path in tls_bad_pairs:
            payload = {}
            if cert_path is not None:
                payload["tlsCertFile"] = cert_path
            if key_path is not None:
                payload["tlsKeyFile"] = key_path
            resp = admin.patch("/api/config", json_body=payload)
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertTrue(set(fields) & {"tlsCertFile", "tlsKeyFile"},
                            f"{label}: details[].field must point at tlsCertFile/tlsKeyFile, got {fields!r}")
            cfg = admin.get("/api/config").json()
            self.assertIsNone(cfg["values"]["tlsCertFile"], f"{label}: failed TLS PATCH must not persist cert path")
            self.assertIsNone(cfg["values"]["tlsKeyFile"], f"{label}: failed TLS PATCH must not persist key path")
        # Single null (leaving the pair unpaired) is rejected as well.
        resp = admin.patch("/api/config", json_body={"tlsCertFile": None})
        body = self.assert_error(resp, 422, "VALIDATION_FAILED")
        fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
        self.assertTrue(set(fields) & {"tlsCertFile", "tlsKeyFile"})
        self.assertEqual(admin.get("/api/config").json()["values"], qa.DEFAULT_CONFIG)
        self.assertEqual(self.audit_since(admin, baseline, action="config.update"), [],
                         "rejected validations must not write successful config.update audits")

    def test_multiple_errors_reported_together_json_syntax_and_instance_patch_atomicity(self):
        server = self.start_api_server()
        admin = self.admin(server)
        baseline = self.max_audit_id(admin)
        file_before = server.path("server.json").read_text(encoding="utf-8")
        resp = admin.patch("/api/config", json_body={"logLevel": "verbose", "metricsIntervalSeconds": 0, "metricsEnabled": "yes"})
        body = self.assert_error(resp, 422, "VALIDATION_FAILED")
        fields = {d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)}
        self.assertTrue({"logLevel", "metricsIntervalSeconds", "metricsEnabled"} <= fields,
                        f"all three invalid fields must be reported together: {fields!r}")
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"], qa.DEFAULT_CONFIG, "multi-field error: nothing applied")
        self.assertEqual(cfg["effective"]["logLevel"], "info")
        self.assertEqual(cfg["effective"]["metricsIntervalSeconds"], 10)
        self.assertIs(cfg["effective"]["metricsEnabled"], True)
        self.assertEqual(server.path("server.json").read_text(encoding="utf-8"), file_before, "no partial write on 422")

        bad_json = admin.request("PATCH", "/api/config", body=b"{", csrf=True,
                                 headers=[("Content-Type", "application/json")])
        self.assert_error(bad_json, 400, "BAD_REQUEST")
        array_json = admin.request("PATCH", "/api/config", body=b"[]", csrf=True,
                                   headers=[("Content-Type", "application/json")])
        self.assert_error(array_json, 400, "BAD_REQUEST")
        wrong_type = admin.patch("/api/config", json_body={"sessionTtlSeconds": "10"})
        body = self.assert_error(wrong_type, 422, "VALIDATION_FAILED")
        fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
        self.assertIn("sessionTtlSeconds", fields)
        self.assertEqual(self.audit_since(admin, baseline, action="config.update"), [])

        empty = admin.patch("/api/config", json_body={})
        self.assertStatus(empty, 200, "empty PATCH is a no-op returning the current view")
        self.assertEqual(empty.json(), admin.get("/api/config").json())
        self.assertEqual(self.audit_since(admin, baseline, action="config.update"), [],
                         "no-op PATCH must not write config.update audit")
        self.assertEqual(server.path("server.json").read_text(encoding="utf-8"), file_before,
                         "no-op PATCH must not rewrite server.json")

        # Instance PATCH is atomic too: a valid hot field + invalid field must not apply anything.
        created = qa.create_instance(admin, "atomic-patch", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        bad = admin.patch(f"/api/instances/{iid}", json_body={"name": "renamed-ok", "compressionLevel": 99})
        body = self.assert_error(bad, 422, "VALIDATION_FAILED")
        fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
        self.assertIn("compressionLevel", fields)
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["name"], "atomic-patch", "instance PATCH atomicity: valid sibling name must not be applied")
        self.assertEqual(reg["compressionLevel"], 12)
        bad2 = admin.patch(f"/api/instances/{iid}", json_body={"name": "renamed-ok", "unknownField": 1})
        body = self.assert_error(bad2, 422, "VALIDATION_FAILED")
        fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
        self.assertIn("unknownField", fields)
        self.assertEqual(self.get_instance(admin, iid)["name"], "atomic-patch")
        good = admin.patch(f"/api/instances/{iid}", json_body={"name": "renamed-ok", "ipWhitelist": ["127.0.0.1"]})
        self.assertStatus(good, 200)
        reg = self.get_instance(admin, iid)
        self.assertEqual((reg["name"], reg["ipWhitelist"]), ("renamed-ok", ["127.0.0.1"]))


@runner.tag("config", "auth", "p1")
class TCB17FixedThresholdsTest(qa.QaCase):
    """TC-B17：配置中没有封禁阈值/开关，修改配置与环境变量都不能改变 5/10/15 与 60s/600s/永久（R-32）。"""

    TC_ID = "TC-B17"
    REQUIREMENTS = ("R-32",)

    def test_config_modifications_do_not_change_ban_thresholds(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        cfg = admin.get("/api/config").json()
        self.assertEqual(set(cfg["values"].keys()), set(qa.WRITABLE_CONFIG_FIELDS))
        self.assertEqual(set(cfg["readOnly"].keys()), set(qa.READONLY_FIELDS))
        for surface in ("values", "readOnly", "applyMode"):
            for key in cfg[surface]:
                self.assertFalse(any(w in key.lower() for w in ("ban", "lock", "threshold", "attempt", "fail")),
                                 f"no ban-related configuration may exist: {surface}.{key}")
        server_json = json.loads(server.path("server.json").read_text(encoding="utf-8"))
        self.assertEqual(set(server_json.keys()), set(qa.WRITABLE_CONFIG_FIELDS))
        self.assertFalse(any(any(w in key.lower() for w in ("ban", "lock", "threshold", "attempt")) for key in server_json))
        for key in ("banEnabled", "banThresholds", "maxLoginFailures", "lockoutSeconds"):
            resp = admin.patch("/api/config", json_body={key: 1})
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn(key, fields)

        # Change ordinary config values; then the 5th failure must still trigger the fixed 60s ban.
        self.assertStatus(admin.patch("/api/config", json_body={
            "logLevel": "debug", "sessionTtlSeconds": 60, "metricsIntervalSeconds": 1,
        }), 200)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsEnabled": False}), 200)
        self.assertStatus(admin.patch("/api/config", json_body={"metricsEnabled": True}), 200)
        before = qa.utcnow()
        statuses = []
        fifth = None
        for _ in range(5):
            fifth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
            statuses.append(fifth.status)
        self.assertEqual(statuses, [401, 401, 401, 401, 429], "threshold must remain fixed at 5 even after config changes")
        ban = fifth.json()["ban"]
        self.assertEqual(ban["failedCount"], 5)
        self.assertIs(ban["permanent"], False)
        self.assertGreaterEqual(ban["retryAfterSeconds"], 55, "1-minute ban duration must remain fixed at 60s")
        self.assertLessEqual(ban["retryAfterSeconds"], 60)
        locked = qa.parse_ts(ban["lockedUntil"])
        self.assertGreaterEqual((locked - before).total_seconds(), 60.0 - 4.0)
        self.assertLessEqual((locked - before).total_seconds(), 60.0 + 4.0)

    def test_environment_variables_cannot_inject_ban_switches_or_override_config(self):
        env = {"HTTPPROXY_BAN_ENABLED": "false", "HTTPPROXY_LOGIN_MAX_FAILURES": "999",
               "HTTPPROXY_DISABLE_BAN": "1", "HTTPPROXY_ADMIN_PORT": "1", "HTTPPROXY_LOG_LEVEL": "trace"}
        server = self.start_api_server(wildcard=True, extra_env=env)
        admin = self.admin(server, host=ADMIN_HOST)
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"], qa.DEFAULT_CONFIG,
                         "undocumented env vars must not alter persisted config defaults (only HTTPPROXY_DATA_DIR is an env input)")
        self.assertEqual(cfg["effective"]["logLevel"], "info")
        statuses = []
        for _ in range(5):
            statuses.append(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM).status)
        self.assertEqual(statuses, [401, 401, 401, 401, 429], "no environment variable can disable or raise the ban threshold")