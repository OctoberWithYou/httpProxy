"""TC-F10 / TC-F11：非 bans 配置文件的外部修改边界、旧文件补默认、配置与实例持久化/重启保持/强杀。

断言来源：docs/config.md §2.3/§3/§4/§9.3、docs/api-contract.md §4.5、R-96/R-98。
"""
from __future__ import annotations

import json
import sys
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402


@runner.tag("config", "resilience", "p1")
class TCF10ExternalConfigEditBoundaryTest(qa.QaCase):
    """TC-F10：运行中手改 instances.json/server.json 不热生效、不崩溃；API 修改修复文件；启动非法 server.json 失败（R-96）。"""

    TC_ID = "TC-F10"
    REQUIREMENTS = ("R-96",)

    def test_runtime_corrupt_instances_json_keeps_memory_and_next_api_write_repairs_file(self):
        server = self.start_api_server()
        admin = self.admin(server)
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin, "runtime-corrupt", p, t, 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        instances_file = server.path("instances.json")
        valid = json.loads(instances_file.read_text(encoding="utf-8"))
        self.assertEqual([i["name"] for i in valid["instances"]], ["runtime-corrupt"])

        # Corrupt the file on disk while the server runs (plain non-atomic write).
        harness.write_raw(instances_file, b"{ this is not valid json ")
        self.assertTrue(server.is_running(), "manual corruption of instances.json must not crash the server")
        self.assertStatus(server.health(), 200)
        resp = admin.get("/api/instances")
        self.assertStatus(resp, 200, "GET /api/instances still serves the in-memory valid configuration")
        names = [i["name"] for i in resp.json()["items"]]
        self.assertEqual(names, ["runtime-corrupt"], "in-memory instances survive the on-disk corruption")
        self.assertStatus(admin.get(f"/api/instances/{iid}"), 200)

        # A subsequent API modification succeeds and writes a valid instances.json again.
        patched = admin.patch(f"/api/instances/{iid}", json_body={"name": "repaired-name", "compressionLevel": 18})
        self.assertStatus(patched, 200)
        repaired = json.loads(instances_file.read_text(encoding="utf-8"))
        self.assertEqual(repaired.get("version"), 1)
        self.assertEqual([i["name"] for i in repaired["instances"]], ["repaired-name"])
        self.assertEqual(repaired["instances"][0]["compressionLevel"], 18)

        # Restart loads the repaired valid configuration.
        server.stop_self(timeout=10.0)
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-restarted")
        admin2 = self.admin(restarted)
        detail = self.get_instance(admin2, iid)
        self.assertEqual(detail["name"], "repaired-name")
        self.assertEqual(detail["compressionLevel"], 18)

    def test_manual_server_json_edit_does_not_hot_apply(self):
        server = self.start_api_server()
        admin = self.admin(server)
        file = server.path("server.json")
        before = admin.get("/api/config").json()
        # Manual edit while running changes fields to values that must NOT become effective in memory.
        doc = json.loads(file.read_text(encoding="utf-8"))
        doc["logLevel"] = "error"
        doc["sessionTtlSeconds"] = 999
        harness.atomic_write_json(file, doc)
        harness.poll_until(lambda: False, timeout=1.2, interval=0.1)  # bounded observation window, not a sync primitive
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], before["values"]["logLevel"],
                         "manual server.json edits must not hot-apply to running values")
        self.assertEqual(cfg["values"]["sessionTtlSeconds"], before["values"]["sessionTtlSeconds"])
        self.assertEqual(cfg["effective"]["logLevel"], "info")
        # An API PATCH rewrites the whole file from memory, discarding the manual edit.
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        on_disk = json.loads(file.read_text(encoding="utf-8"))
        self.assertEqual(on_disk["logLevel"], "debug")
        self.assertEqual(on_disk["sessionTtlSeconds"], before["values"]["sessionTtlSeconds"],
                         "API PATCH must rewrite the full canonical 15-field file, not keep the manual edit")

    def test_invalid_server_json_fails_startup_and_partial_old_file_gets_defaults(self):
        server = self.start_api_server()
        admin = self.admin(server)
        created = qa.create_instance(admin, "kept-across-fix", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        server.stop_self(timeout=10.0)

        harness.write_raw(server.path("server.json"), b"{ definitely broken json")
        with self.assertRaises(harness.ServerStartError) as ctx:
            self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, health_timeout=8.0, label="server-badjson")
        handle = ctx.exception.handle
        self.assertIsNotNone(handle)
        code = handle.poll() if handle.poll() is not None else handle.wait(timeout=5.0)
        self.assertEqual(code, 1, f"invalid server.json must fail startup with exit code 1, stderr={handle.logs_text(2000)!r}")
        logs = (handle.logs_text(6000) or "").lower()
        self.assertTrue(any(k in logs for k in ("server.json", "config", "配置", "json")),
                        f"startup error must clearly mention the invalid server.json: {handle.logs_text(1500)!r}")
        self.assertFalse(harness.tcp_connectable("127.0.0.1", server.admin_port, timeout=0.5),
                         "invalid config must not fall back to defaults silently")

        # Repair with a partial "old version" file: existing fields kept, missing fields filled with defaults.
        harness.atomic_write_json(server.path("server.json"), {"sessionTtlSeconds": 120})
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-partial")
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"]["sessionTtlSeconds"], 120, "existing field in the partial file must be preserved")
        for field in qa.WRITABLE_CONFIG_FIELDS:
            if field == "sessionTtlSeconds":
                continue
            self.assertEqual(cfg["values"][field], qa.DEFAULT_CONFIG[field],
                             f"missing field {field} in the partial old server.json must be filled with its default")
        self.assertEqual(cfg["effective"]["sessionTtlSeconds"], 120, "filled hot field effective value follows values")
        self.assertEqual(cfg["effective"]["logLevel"], "info")
        self.assertEqual(cfg["effective"]["metricsStoreTopIps"], 100)
        self.assertIn("adminPort", cfg["pendingRestart"])
        # Data survived the repair.
        self.assertEqual(self.get_instance(admin2, iid)["name"], "kept-across-fix", "instance data must survive the config repair")
        # API remains fully functional afterwards.
        self.assertStatus(admin2.patch("/api/config", json_body={"logLevel": "debug"}), 200)


@runner.tag("config", "persistence", "p1")
class TCF11ConfigPersistenceTest(qa.QaCase):
    """TC-F11：配置（热+重启项）与实例字段重启保持、旧部分字段文件补默认、保存后立即强杀仍保留（R-98）。"""

    TC_ID = "TC-F11"
    REQUIREMENTS = ("R-98",)

    def test_config_and_instance_values_survive_restart_and_are_effective(self):
        server = self.start_api_server()
        admin = self.admin(server)
        new_port = self.ports.lease()
        patched = admin.patch("/api/config", json_body={
            "adminBind": "127.0.0.1", "adminPort": new_port, "logLevel": "debug",
            "sessionTtlSeconds": 120, "metricsIntervalSeconds": 2, "metricsMaxIps": 321,
        })
        self.assertStatus(patched, 200)
        self.assertEqual(patched.json()["pendingRestart"], ["adminPort"],
                         "adminBind 127.0.0.1 equals the CLI-effective bind; only adminPort differs until restart")

        custom_token = qa.secrets.token_urlsafe(32)
        self.assertEqual(len(custom_token), 43)
        created = qa.create_instance(
            admin, "persist-inst", self.ports.lease(), self.ports.lease(), 9,
            targetScheme="https", ipWhitelist=["127.0.0.1", "10.0.0.0/8"], compressionLevel=20,
            tunnelToken=custom_token, maxRequestBodyBytes=1048576, maxConcurrentRequests=77,
            heartbeatIntervalSeconds=9, targetConnectTimeoutMs=1500, targetResponseHeaderTimeoutMs=2500,
            targetTlsInsecure=True,
        )
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        self.assertStatus(admin.patch(f"/api/instances/{iid}", json_body={"name": "persist-inst-2", "compressionLevel": 21}), 200)
        before_cfg = admin.get("/api/config").json()
        before_inst = self.get_instance(admin, iid)
        config_fields = [f for f in qa.INSTANCE_CONFIG_FIELDS]

        server.stop_self(timeout=10.0)
        # Restart on the persisted adminPort/adminBind (CLI values equal persisted values -> pendingRestart clears).
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=new_port, admin_bind="127.0.0.1", label="server-restarted")
        admin2 = self.admin(restarted)
        after_cfg = admin2.get("/api/config").json()
        self.assertEqual(after_cfg["values"], before_cfg["values"], "all 15 config values must equal pre-restart values")
        for field in qa.WRITABLE_CONFIG_FIELDS:
            self.assertEqual(after_cfg["effective"][field], after_cfg["values"][field],
                             f"after restart with no differing CLI override effective.{field} must equal values")
        self.assertEqual(after_cfg["pendingRestart"], [], "restart with same CLI values clears pendingRestart")
        self.assertEqual(after_cfg["effective"]["sessionTtlSeconds"], 120, "hot field sessionTtlSeconds effective after restart")
        self.assertEqual(after_cfg["effective"]["logLevel"], "debug", "hot field logLevel effective after restart")
        self.assertEqual(after_cfg["effective"]["metricsIntervalSeconds"], 2)
        self.assertEqual(after_cfg["effective"]["metricsMaxIps"], 321)
        on_disk = json.loads(restarted.path("server.json").read_text(encoding="utf-8"))
        self.assertEqual(on_disk, after_cfg["values"])
        ok, _ = harness.poll_until(
            lambda: admin2.get("/api/metrics/snapshot").json().get("intervalSeconds") == 2, timeout=3.5, interval=0.1,
        )
        self.assertTrue(ok, "metricsIntervalSeconds=2 must be effective after restart")

        after_inst = self.get_instance(admin2, iid)
        for field in config_fields:
            self.assertEqual(after_inst[field], before_inst[field], f"instance field {field} must survive restart unchanged")
        self.assertEqual(after_inst["desiredState"], "stopped")
        self.assertEqual(after_inst["status"]["state"], "stopped")
        self.assertEqual(after_inst["ipWhitelist"], ["127.0.0.1", "10.0.0.0/8"])
        self.assertEqual(after_inst["tunnelToken"], custom_token)
        self.assertIs(after_inst["targetTlsInsecure"], True)
        self.assertEqual(len(admin2.instances()), 1)

    def test_partial_old_server_json_fills_defaults_without_overwriting_existing(self):
        server = self.start_api_server()
        admin = self.admin(server)
        self.assertStatus(admin.patch("/api/config", json_body={
            "logLevel": "warn", "metricsMaxIps": 123, "sessionTtlSeconds": 120,
        }), 200)
        server.stop_self(timeout=10.0)
        # Simulate an old-format file that only carries two of the 15 fields.
        harness.atomic_write_json(server.path("server.json"), {"logLevel": "warn", "metricsMaxIps": 123})
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=server.admin_port, label="server-partial")
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "warn", "existing logLevel must not be overwritten by defaults")
        self.assertEqual(cfg["values"]["metricsMaxIps"], 123, "existing metricsMaxIps must not be overwritten")
        self.assertEqual(cfg["values"]["sessionTtlSeconds"], qa.DEFAULT_CONFIG["sessionTtlSeconds"],
                         "missing field falls back to its default (not to the previous runtime value)")
        self.assertEqual(cfg["values"]["metricsIntervalSeconds"], 10)
        self.assertEqual(cfg["values"]["adminPort"], 9443)
        self.assertEqual(cfg["values"]["adminBind"], "0.0.0.0")
        self.assertIsNone(cfg["values"]["tlsCertFile"])
        self.assertIsNone(cfg["values"]["tlsKeyFile"])
        self.assertEqual(cfg["effective"]["logLevel"], "warn", "startup applies the preserved logLevel")
        self.assertIn("adminPort", cfg["pendingRestart"])

    def test_immediate_force_kill_after_config_and_instance_save_keeps_values(self):
        server = self.start_api_server()
        admin = self.admin(server)
        new_port = self.ports.lease()
        resp = admin.patch("/api/config", json_body={
            "adminPort": new_port, "metricsStoreTopIps": 55, "logLevel": "warn",
        })
        self.assertStatus(resp, 200)
        before_values = resp.json()["values"]
        created = qa.create_instance(admin, "kill-config-inst", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        # Force kill immediately after the API success responses (no graceful shutdown).
        server.kill_tree()
        self.assertIsNotNone(server.poll())
        restarted = self.start_api_server(data_dir=server.data_dir, admin_port=new_port, label="server-after-kill")
        admin2 = self.admin(restarted)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"], before_values, "all acknowledged config values must survive an immediate force kill")
        self.assertEqual(cfg["values"]["adminPort"], new_port)
        self.assertEqual(cfg["values"]["metricsStoreTopIps"], 55)
        self.assertEqual(cfg["values"]["logLevel"], "warn")
        self.assertEqual(cfg["effective"]["adminPort"], new_port, "restart on persisted adminPort makes it effective")
        self.assertEqual(cfg["effective"]["logLevel"], "warn")
        inst = self.get_instance(admin2, iid)
        self.assertEqual(inst["name"], "kill-config-inst")
        self.assertEqual(inst["status"]["state"], "stopped")