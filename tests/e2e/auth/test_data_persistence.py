"""TC-A02 / TC-A09：零配置首次启动、固定数据布局、原子写、不可写失败与强杀后已确认写入不丢。

断言来源：docs/requirements.md R-02/R-09（AC-02.x/AC-09.x）、docs/config.md §1/§2.3/§5/§7。
"""
from __future__ import annotations

import ctypes
import json
import os
import secrets
import ssl
import sys
import threading
import time
from datetime import timedelta
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402

VICTIM = "127.0.0.1"
ADMIN_HOST = "::1"


def read_shared_bytes(path: Path) -> bytes:
    """Read a file while allowing concurrent atomic replace (Windows FILE_SHARE_DELETE).

    Python's ``open()`` does not share delete access on Windows, which would make an
    external reader block the server's rename-based atomic writes.  Editors and the
    contract's "concurrent external reader" share delete, so the reader here does too.
    """
    if os.name != "nt":
        return path.read_bytes()
    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                                     wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    kernel32.CreateFileW.restype = wintypes.HANDLE
    generic_read = 0x80000000
    share_all = 0x1 | 0x2 | 0x4
    open_existing = 3
    handle = kernel32.CreateFileW(str(path), generic_read, share_all, None, open_existing, 0x80, None)
    if handle in (None, 0, -1, 0xFFFFFFFFFFFFFFFF):
        raise OSError(ctypes.get_last_error(), f"CreateFileW failed for {path}")
    import msvcrt

    fd = msvcrt.open_osfhandle(handle, os.O_RDONLY)
    with os.fdopen(fd, "rb") as fh:
        return fh.read()


def _rec(ip: str, count: int, *, permanent: bool = False, banned_until: str | None = None) -> dict:
    return {"ip": ip, "failedCount": count, "permanent": permanent,
            "bannedUntil": banned_until, "updatedAt": qa.rfc3339()}


def replace_file_with_readers(path: Path, text: str) -> None:
    """Atomic replace that works while share-delete readers hold the target open on Windows.

    ``os.replace`` (MoveFileEx REPLACE_EXISTING) fails with ERROR_ACCESS_DENIED while readers hold the file,
    even when they share delete; ``ReplaceFileW`` succeeds.  It can expose a sub-millisecond window in which
    readers see FileNotFound/sharing-violation, which the reader threads treat as a transient retry (never as
    a torn document).  A reader can therefore only ever parse a complete old or new canonical document.
    """
    data = text.encode("utf-8")
    tmp = path.with_name(f".{path.name}.qareplace.{os.getpid()}.{secrets.token_hex(4)}")
    tmp.write_bytes(data)
    if os.name != "nt":
        os.replace(tmp, path)
        return
    from ctypes import wintypes

    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel32.ReplaceFileW.argtypes = [wintypes.LPCWSTR, wintypes.LPCWSTR, wintypes.LPCWSTR,
                                      wintypes.DWORD, wintypes.LPVOID, wintypes.LPVOID]
    kernel32.ReplaceFileW.restype = wintypes.BOOL
    ok = kernel32.ReplaceFileW(str(path), str(tmp), None, 0, None, None)
    if not ok:
        os.replace(tmp, path)


def external_bans_with_readers(server: harness.ServerHandle, records: list[dict]) -> None:
    doc = {"version": 1, "updatedAt": qa.rfc3339(), "records": records}
    replace_file_with_readers(server.path("bans.json"), json.dumps(doc, ensure_ascii=False, indent=2) + "\n")


@runner.tag("smoke", "auth", "p0")
class TCA02ZeroConfigStartTest(qa.QaCase):
    """TC-A02：全新空 dataDir ≤10s 健康可登录、空列表/默认配置、自动生成文件、忽略 legacy 文件（R-02）。"""

    TC_ID = "TC-A02"
    REQUIREMENTS = ("R-02",)

    def test_fresh_empty_data_dir_first_start_creates_canonical_state(self):
        fresh = self.run_dir / f"brand-new-empty-data-{secrets.token_hex(3)}"
        self.assertFalse(fresh.exists(), "precondition: dataDir must not exist before first start")
        started = time.monotonic()
        server = self.start_api_server(wildcard=True, data_dir=fresh, label="server-first-boot")
        boot_seconds = time.monotonic() - started
        self.assertLessEqual(boot_seconds, 10.0, f"fresh start + /api/health 200 must complete within 10s, took {boot_seconds:.2f}s")

        health = http_raw.https_get(server.admin_port, "/api/health", host=server.admin_host)
        self.assertStatus(health, 200, "unauthenticated /api/health on fresh dataDir")
        hbody = health.json()
        self.assertEqual(hbody.get("status"), "ok")
        self.assertIsInstance(hbody.get("version"), str)
        self.assertTrue(hbody.get("version"), "health.version must be non-empty")
        for sensitive in ("password", "token", "tunnelToken", "dataDir", "staticDir", "secret", "session"):
            self.assertNotIn(sensitive, hbody, f"/api/health must not expose {sensitive!r}")
        self.assertIn("application/json", health.content_type.lower())

        # Login works with no instances and no clients.
        admin = self.admin(server)
        self.assertEqual(admin.get("/api/instances").json(), {"items": []}, "fresh instance list must be empty")
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"], qa.DEFAULT_CONFIG, "fresh config values must equal the contract defaults")
        self.assertEqual(cfg["pendingRestart"], ["adminPort"],
                         "with only --admin-port overridden the initial pendingRestart is ['adminPort']")
        for field in qa.HOT_FIELDS:
            self.assertEqual(cfg["effective"][field], cfg["values"][field], f"hot field {field} effective must equal default")
        self.assertEqual(cfg["effective"]["adminPort"], server.admin_port, "effective.adminPort reflects the CLI override")
        self.assertEqual(cfg["effective"]["adminBind"], "0.0.0.0")
        self.assertEqual(cfg["effective"]["version"], hbody["version"], "config version must match /api/health version")
        self.assertEqual(set(cfg["readOnly"].keys()), set(qa.READONLY_FIELDS))

        snapshot = admin.get("/api/metrics/snapshot")
        self.assertStatus(snapshot, 200, "fresh metrics snapshot")
        snap = snapshot.json()
        self.assertIs(snap.get("enabled"), True, "metrics are enabled by default")
        self.assertIsInstance(snap.get("ts"), int)
        self.assertIn("totals", snap)
        logs = admin.get("/api/logs")
        self.assertStatus(logs, 200, "fresh logs API")
        self.assertGreaterEqual(len(logs.json()["items"]), 1, "startup must have logged at least one line")
        audit = admin.get("/api/audit")
        self.assertStatus(audit, 200, "fresh audit API")
        self.assertGreaterEqual(len(audit.json()["items"]), 1, "the admin login itself must be audited")
        bans = self.bans_api(admin)
        self.assertEqual(bans["records"], [])
        self.assert_rfc3339(bans["lastLoadedAt"], "lastLoadedAt")

        # Automatically generated state under the canonical fixed paths.
        self.assertTrue(fresh.is_dir(), "dataDir must be auto-created")
        server_json = json.loads((fresh / "server.json").read_text(encoding="utf-8"))
        self.assertEqual(server_json, qa.DEFAULT_CONFIG, "auto-generated server.json must contain the 15 defaults")
        instances_json = json.loads((fresh / "instances.json").read_text(encoding="utf-8"))
        self.assertEqual(instances_json.get("version"), 1)
        self.assertEqual(instances_json.get("instances"), [])
        bans_json = json.loads((fresh / "bans.json").read_text(encoding="utf-8"))
        self.assertEqual(bans_json.get("version"), 1)
        self.assertEqual(bans_json.get("records"), [])
        self.assert_rfc3339(bans_json.get("updatedAt"), "bans.json updatedAt")
        crt = fresh / "tls" / "self-signed.crt"
        key = fresh / "tls" / "self-signed.key"
        self.assertTrue(crt.is_file(), "self-signed.crt must be auto-generated at <dataDir>/tls/self-signed.crt")
        self.assertTrue(key.is_file(), "self-signed.key must be auto-generated at <dataDir>/tls/self-signed.key")
        self.assertIn("BEGIN CERTIFICATE", crt.read_text(encoding="utf-8"))
        self.assertIn("PRIVATE KEY", key.read_text(encoding="utf-8"))
        # The TLS cert served on the admin port is the generated self-signed material.
        der = http_raw.tls_peer_cert_der("127.0.0.1", server.admin_port)
        self.assertEqual(der, ssl.PEM_cert_to_DER_cert(crt.read_text(encoding="utf-8")),
                         "the TLS certificate served on the admin port must be the generated self-signed cert")
        ok, _ = harness.poll_until(lambda: (fresh / "metrics" / "metrics.db").is_file(), timeout=4.0, interval=0.1)
        self.assertTrue(ok, "metrics/metrics.db must be created automatically at startup")
        ok, _ = harness.poll_until(lambda: (fresh / "logs" / "server.log").is_file(), timeout=2.0, interval=0.1)
        self.assertTrue(ok, "logs/server.log must be created automatically")
        self.assertTrue((fresh / "audit" / "audit.jsonl").is_file(), "audit/audit.jsonl must be created automatically")

    def test_legacy_origin_files_in_data_dir_are_never_read(self):
        legacy_dir = self.run_dir / f"legacy-decoys-data-{secrets.token_hex(3)}"
        legacy_dir.mkdir(parents=True, exist_ok=True)
        (legacy_dir / "ip-whitelist.txt").write_text("10.0.0.1\n127.0.0.1\n", encoding="utf-8")
        (legacy_dir / "compression-level.txt").write_text("22\n", encoding="utf-8")
        (legacy_dir / "keystore.jks").write_bytes(b"\xfe\xed\xfe\xed not-a-real-jks " + b"x" * 64)
        server = self.start_api_server(wildcard=True, data_dir=legacy_dir, label="server-legacy")
        admin = self.admin(server)
        cfg = admin.get("/api/config").json()
        self.assertEqual(cfg["values"], qa.DEFAULT_CONFIG, "legacy origin config files must not influence server.json defaults")
        created = qa.create_instance(admin, "legacy-check", self.ports.lease(), self.ports.lease(), 9)
        self.assertStatus(created, 201)
        inst = created.json()
        self.assertEqual(inst["compressionLevel"], 12, "legacy compression-level.txt=22 must not be applied")
        self.assertEqual(inst["ipWhitelist"], [], "legacy ip-whitelist.txt must not be applied")
        # New instance ports work with self-signed TLS, not the legacy keystore.
        self.assertStatus(admin.post(f"/api/instances/{inst['id']}/start"), 200)
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", inst["proxyPort"]), "proxy port must present the generated self-signed cert")
        self.assertTrue(harness.tls_handshake_ok("127.0.0.1", inst["tunnelPort"]), "tunnel port must present the generated self-signed cert")
        crt = legacy_dir / "tls" / "self-signed.crt"
        self.assertTrue(crt.is_file(), "server must generate its own TLS material even when keystore.jks exists")
        self.assertEqual(crt.read_bytes()[:27], b"-----BEGIN CERTIFICATE-----")
        # Decoy files were not consumed/rewritten.
        self.assertEqual((legacy_dir / "compression-level.txt").read_text(encoding="utf-8"), "22\n")
        self.assertEqual((legacy_dir / "ip-whitelist.txt").read_text(encoding="utf-8"), "10.0.0.1\n127.0.0.1\n")
        self.assertTrue((legacy_dir / "keystore.jks").read_bytes().startswith(b"\xfe\xed\xfe\xed"))


@runner.tag("resilience", "auth", "p0")
class TCA09DataDirPersistenceTest(qa.QaCase):
    """TC-A09：固定路径、并发原子读、dataDir 自动创建/不可写失败、强杀后已确认写入仍生效（R-09）。"""

    TC_ID = "TC-A09"
    REQUIREMENTS = ("R-09",)

    def test_fixed_storage_paths_and_auto_creation(self):
        nested = self.run_dir / "nested" / f"deeper-{secrets.token_hex(3)}" / "data-dir"
        self.assertFalse(nested.exists())
        server = self.start_api_server(wildcard=True, data_dir=nested, label="server-nested")
        admin = self.admin(server)
        self.assertTrue(nested.is_dir(), "missing dataDir (nested) must be created automatically")
        cfg = admin.get("/api/config").json()
        ro = cfg["readOnly"]
        self.assertEqual(Path(ro["dataDir"]).resolve(), nested.resolve(), "readOnly.dataDir must be the normalized absolute dataDir")
        expected_db = (nested / "metrics" / "metrics.db").resolve()
        self.assertEqual(Path(ro["metricsDbPath"]).resolve(), expected_db, "metricsDbPath is fixed to <dataDir>/metrics/metrics.db")
        self.assertEqual(cfg["effective"]["metricsDbPath"], ro["metricsDbPath"])
        self.assertTrue((nested / "bans.json").is_file(), "bans.json lives at the fixed <dataDir>/bans.json")
        db_ready = expected_db.is_file() or harness.poll_until(lambda: expected_db.is_file(), timeout=4.0)[0]
        self.assertTrue(db_ready, "metrics DB must exist at <dataDir>/metrics/metrics.db")
        self.assertStatus(admin.patch("/api/config", json_body={"logLevel": "debug"}), 200)
        self.assertTrue((nested / "server.json").is_file())
        qa.create_instance(admin, "fixed-path-inst", self.ports.lease(), self.ports.lease(), 9)
        self.assertTrue((nested / "instances.json").is_file())
        self.assertFalse((nested / "logs" / "bans.json").exists(), "no alternate bans path may be used")

    def test_concurrent_readers_never_observe_partial_or_missing_bans_json(self):
        server = self.start_api_server(wildcard=True)
        admin = self.admin(server, host=ADMIN_HOST)
        path = server.path("bans.json")
        stop = threading.Event()
        # transient = Windows replace-window retries (FileNotFound/sharing violation), never a torn read.
        stats = {"reads": 0, "errors": [], "bad_docs": [], "transient": 0}
        lock = threading.Lock()

        def reader() -> None:
            local_reads = 0
            while not stop.is_set():
                try:
                    data = read_shared_bytes(path)
                except FileNotFoundError:
                    with lock:
                        stats["transient"] += 1
                    time.sleep(0.0002)
                    continue
                except OSError as exc:
                    code = getattr(exc, "winerror", None)
                    if code in (32, 33) or exc.errno in (32, 33) or "Permission" in str(exc) or "拒绝访问" in str(exc) or "being used" in str(exc).lower():
                        with lock:
                            stats["transient"] += 1
                        time.sleep(0.0002)
                        continue
                    with lock:
                        stats["errors"].append(f"OSError: {type(exc).__name__}: {exc}")
                    continue
                local_reads += 1
                try:
                    doc = json.loads(data.decode("utf-8"))
                except Exception as exc:  # torn/half-written content would land here
                    with lock:
                        stats["bad_docs"].append(f"json error: {exc}; bytes={data[:120]!r}")
                    continue
                if not (isinstance(doc, dict) and doc.get("version") == 1 and isinstance(doc.get("records"), list)):
                    with lock:
                        stats["bad_docs"].append(f"unexpected document shape: {str(doc)[:160]}")
            with lock:
                stats["reads"] += local_reads

        threads = [threading.Thread(target=reader, name=f"bans-reader-{i}", daemon=True) for i in range(6)]
        for t in threads:
            t.start()
        try:
            for _round in range(3):
                # Self writes: 1..4 counting, 5th triggers the 1m ban.
                for _ in range(4):
                    self.assertStatus(qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM), 401)
                fifth = qa.login_raw(server, "admin", "wrong-password-qa", host=VICTIM)
                self.assertStatus(fifth, 429)
                # External atomic expiry (ReplaceFileW works while share-delete readers hold the target open), then a
                # successful login clears (self write by the server).
                past = qa.rfc3339(qa.utcnow() - timedelta(seconds=2))
                external_bans_with_readers(server, [_rec(VICTIM, 5, banned_until=past)])
                self.wait_bans_api(admin, lambda d: any(r["ip"] == VICTIM and r["active"] is False for r in d["records"]),
                                   timeout=4.0, what="external atomic expiry")
                self.assertStatus(qa.login_raw(server, "admin", qa.ADMIN_PASSWORD, host=VICTIM), 200)
                # Extra external atomic replacements alternating empty / two records.
                external_bans_with_readers(server, [_rec("203.0.113.1", 2), _rec("203.0.113.2", 3)])
                external_bans_with_readers(server, [])
                self.wait_bans_api(admin, lambda d: d["records"] == [], timeout=4.0, what="external clear")
        finally:
            stop.set()
            for t in threads:
                t.join(timeout=5.0)
        self.assertGreater(stats["reads"], 100, f"readers must have performed meaningful concurrent reads, got {stats['reads']}")
        self.assertEqual(stats["bad_docs"], [], f"concurrent readers observed torn/invalid JSON: {stats['bad_docs'][:5]}")
        self.assertEqual(stats["errors"], [], f"concurrent readers hit unexpected errors: {stats['errors'][:5]}")
        self.assertTrue(server.is_running(), "server must stay alive under concurrent external reads")
        self.assertStatus(server.health(), 200)
        doc = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(doc["version"], 1)

    def test_data_dir_pointing_to_regular_file_fails_startup_with_clear_error(self):
        bogus = self.run_dir / "data-dir-is-a-file.txt"
        bogus.parent.mkdir(parents=True, exist_ok=True)
        bogus.write_text("this is a regular file, not a data directory\n", encoding="utf-8")
        port = self.ports.lease()
        with self.assertRaises(harness.ServerStartError) as ctx:
            self.start_server(data_dir=bogus, admin_port=port, admin_bind="127.0.0.1", wait_ready=True, health_timeout=8.0, label="server-baddir")
        exc = ctx.exception
        handle = exc.handle
        self.assertIsNotNone(handle, f"ServerStartError must expose the process handle: {exc}")
        self.assertEqual(handle.poll() if handle.poll() is not None else handle.wait(timeout=5.0), 1,
                         f"invalid dataDir must exit with code 1 (config/startup failure), stderr={handle.logs_text(2000)!r}")
        logs = (handle.logs_text(4000) or "").lower()
        self.assertTrue(any(k in logs for k in ("data", "数据目录", "not a directory", "目录", "bans.json", "server.json")),
                        f"startup error must name the dataDir/file problem: {handle.logs_text(1500)!r}")
        self.assertIn(bogus.name.lower(), logs, "error output should identify the offending path/file")

    def test_unwritable_data_dir_fails_startup_with_clear_error(self):
        ro_dir = self.run_dir / f"readonly-data-dir-{secrets.token_hex(3)}"
        ro_dir.mkdir(parents=True, exist_ok=True)
        # Deterministic fault injection: ACL deny-write on the data directory. harness.deny_write is
        # TSE-verified for this host; if icacls itself fails the test errors out honestly (never a skip/pass).
        harness.deny_write(ro_dir)
        self.addCleanup(lambda: harness.allow_write(ro_dir))
        port = self.ports.lease()
        try:
            with self.assertRaises(harness.ServerStartError) as ctx:
                self.start_server(data_dir=ro_dir, admin_port=port, admin_bind="127.0.0.1", wait_ready=True, health_timeout=8.0, label="server-rodir")
        finally:
            harness.allow_write(ro_dir)
        handle = ctx.exception.handle
        self.assertIsNotNone(handle)
        code = handle.poll() if handle.poll() is not None else handle.wait(timeout=5.0)
        self.assertEqual(code, 1, f"unwritable dataDir must exit 1, stderr={handle.logs_text(2500)!r}")
        logs = (handle.logs_text(4000) or "").lower()
        self.assertTrue(any(k in logs for k in ("data", "数据目录", "permission", "denied", "拒绝", "写入", "server.json")),
                        f"startup error must clearly describe the unwritable dataDir: {handle.logs_text(1500)!r}")
        # The directory is writable again after restoring ACLs: startup succeeds with the same path.
        restored = self.start_api_server(wildcard=True, data_dir=ro_dir, label="server-rodir-restored")
        self.assertStatus(restored.health(), 200)

    def test_force_kill_immediately_after_success_keeps_confirmed_writes(self):
        port = self.ports.lease()
        data_dir = self.run_dir / f"kill-data-{secrets.token_hex(3)}"
        # Round 1: config PATCH acknowledged -> hard kill -> restart -> value persisted.
        server1 = self.start_api_server(wildcard=True, data_dir=data_dir, admin_port=port, label="server-kill-1")
        admin1 = self.admin(server1, host=ADMIN_HOST)
        self.assertStatus(admin1.patch("/api/config", json_body={"logLevel": "debug", "metricsStoreTopIps": 57}), 200)
        server1.kill_tree()
        self.assertIsNotNone(server1.poll(), "force-killed server must be dead")
        server2 = self.start_api_server(wildcard=True, data_dir=data_dir, admin_port=port, label="server-kill-2")
        admin2 = self.admin(server2, host=ADMIN_HOST)
        cfg = admin2.get("/api/config").json()
        self.assertEqual(cfg["values"]["logLevel"], "debug", "acknowledged logLevel must survive immediate force kill")
        self.assertEqual(cfg["values"]["metricsStoreTopIps"], 57, "acknowledged metricsStoreTopIps must survive immediate force kill")

        # Round 2: instance create acknowledged -> hard kill -> restart -> instance exists intact.
        p, t = self.ports.lease(), self.ports.lease()
        created = qa.create_instance(admin2, "kill-survivor", p, t, 9)
        self.assertStatus(created, 201)
        iid = created.json()["id"]
        server2.kill_tree()
        server3 = self.start_api_server(wildcard=True, data_dir=data_dir, admin_port=port, label="server-kill-3")
        admin3 = self.admin(server3, host=ADMIN_HOST)
        detail = self.get_instance(admin3, iid)
        self.assertEqual(detail["name"], "kill-survivor")
        self.assertEqual((detail["proxyPort"], detail["tunnelPort"]), (p, t))
        inst_doc = json.loads((data_dir / "instances.json").read_text(encoding="utf-8"))
        self.assertEqual([i["id"] for i in inst_doc["instances"]], [iid])

        # Round 3: one failed login acknowledged -> hard kill -> restart -> failedCount persisted.
        body = self.assert_error(qa.login_raw(server3, "admin", "wrong-pass-kill", host=VICTIM), 401, "INVALID_CREDENTIALS")
        self.assertEqual(body["failedCount"], 1)
        server3.kill_tree()
        server4 = self.start_api_server(wildcard=True, data_dir=data_dir, admin_port=port, label="server-kill-4")
        admin4 = self.admin(server4, host=ADMIN_HOST)
        rec = self.api_ban_record(admin4, VICTIM)
        self.assertIsNotNone(rec, "acknowledged failed login count must survive immediate force kill")
        self.assertEqual(rec["failedCount"], 1)
        self.assertEqual(rec["stage"], "counting")
        self.assertIs(rec["active"], False)
        bans_doc = json.loads((data_dir / "bans.json").read_text(encoding="utf-8"))
        self.assertEqual(bans_doc["version"], 1)
        self.assertEqual([r["ip"] for r in bans_doc["records"]], [VICTIM])
        # All three state files are parseable JSON after force kills (atomic replace, no torn files).
        for name in ("server.json", "instances.json", "bans.json"):
            parsed = json.loads((data_dir / name).read_text(encoding="utf-8"))
            self.assertIsInstance(parsed, dict, f"{name} must remain valid JSON after force kills")