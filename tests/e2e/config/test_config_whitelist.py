"""TC-F08：实例 ipWhitelist 规范化（trim/丢弃注释与空项/去重保序/不改写 CIDR 文本）、非法项 422 原子性、
running 热生效（≤2s）与前端文本域（前端在 ui/playwright/specs/instances.spec.ts 验证）。R-93。
"""
from __future__ import annotations

import sys
import time
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures"), str(TESTS / "e2e" / "auth")]

import harness  # noqa: E402
import http_raw  # noqa: E402
import runner  # noqa: E402
import qa_support as qa  # noqa: E402


@runner.tag("config", "whitelist", "p1")
class TCF08WhitelistNormalizationTest(qa.QaCase):
    """TC-F08：白名单规范化/原子校验/热生效（R-93）。"""

    TC_ID = "TC-F08"
    REQUIREMENTS = ("R-93",)

    def test_normalization_rules_on_create_and_patch(self):
        server = self.start_api_server()
        admin = self.admin(server)
        created = qa.create_instance(
            admin, "wl-normalize", self.ports.lease(), self.ports.lease(), 9,
            ipWhitelist=[" 10.0.0.0/8 ", "127.0.0.1", "# 本地注释", "", "   ", "::1", "127.0.0.1"],
        )
        self.assertStatus(created, 201, "create with comments/blank/duplicate/whitespace entries")
        inst = created.json()
        self.assertEqual(inst["ipWhitelist"], ["10.0.0.0/8", "127.0.0.1", "::1"],
                         "trim entries, drop blank and # comments, de-duplicate while preserving first-seen order")
        iid = inst["id"]

        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["127.0.0.1", "10.0.0.0/8", "127.0.0.1", "# c", ""]})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["ipWhitelist"], ["127.0.0.1", "10.0.0.0/8"],
                         "order follows first occurrence; duplicates/comment/blank removed")
        self.assertEqual(self.get_instance(admin, iid)["ipWhitelist"], ["127.0.0.1", "10.0.0.0/8"])

        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["10.0.0.0/8", "127.0.0.1", "# 本地"]})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["ipWhitelist"], ["10.0.0.0/8", "127.0.0.1"])

        # Valid entries keep their original text (no CIDR rewriting) and order.
        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["10.1.2.3/8", "2001:DB8::/32", "::ffff:127.0.0.1"]})
        self.assertStatus(resp, 200, "valid CIDR/IPv6/IPv4-mapped entries must be accepted as-is")
        self.assertEqual(resp.json()["ipWhitelist"], ["10.1.2.3/8", "2001:DB8::/32", "::ffff:127.0.0.1"],
                         "valid entries keep original text and order (only trim/comment/blank/dedupe normalization)")

        # A single element containing commas is NOT split into multiple entries; it is invalid.
        invalid_lists = [
            ["127.0.0.1", "10.0.0.0/99"],
            ["not-an-ip"],
            ["127.0.0.1/33"],
            ["127.0.0.1,10.0.0.0/8"],
            ["2001:db8::/129"],
            ["127.0.0.1/"],
            ["::g"],
            ["10.0.0.0/8", ""],
        ]
        for bad_list in invalid_lists:
            if bad_list == ["10.0.0.0/8", ""]:
                # Trailing blank is dropped by normalization and therefore valid; verify explicitly instead.
                resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": bad_list})
                self.assertStatus(resp, 200, "blank entries are dropped, not rejected")
                self.assertEqual(resp.json()["ipWhitelist"], ["10.0.0.0/8"])
                resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["10.1.2.3/8", "2001:DB8::/32", "::ffff:127.0.0.1"]})
                self.assertStatus(resp, 200)
                continue
            resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": bad_list})
            body = self.assert_error(resp, 422, "VALIDATION_FAILED")
            fields = [d.get("field") for d in body["error"].get("details", []) if isinstance(d, dict)]
            self.assertIn("ipWhitelist", fields, f"invalid whitelist {bad_list!r} must report details[].field=ipWhitelist")
            self.assertEqual(self.get_instance(admin, iid)["ipWhitelist"],
                             ["10.1.2.3/8", "2001:DB8::/32", "::ffff:127.0.0.1"],
                             f"invalid whitelist {bad_list!r} must leave the previous list untouched")

        # Atomic with a valid sibling hot field: rejected list means compressionLevel does not change either.
        resp = admin.patch(f"/api/instances/{iid}", json_body={"compressionLevel": 15, "ipWhitelist": ["10.0.0.0/99"]})
        self.assert_error(resp, 422, "VALIDATION_FAILED")
        reg = self.get_instance(admin, iid)
        self.assertEqual(reg["compressionLevel"], 12, "atomic PATCH: sibling hot field must not be applied when whitelist is invalid")
        self.assertEqual(reg["ipWhitelist"], ["10.1.2.3/8", "2001:DB8::/32", "::ffff:127.0.0.1"])

        # Empty list (or only comments/blanks) means whitelist disabled.
        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["# only comment", "  ", ""]})
        self.assertStatus(resp, 200)
        self.assertEqual(resp.json()["ipWhitelist"], [], "normalized-empty list disables the whitelist")
        self.assertEqual(self.get_instance(admin, iid)["ipWhitelist"], [])

    def test_whitelist_hot_effective_behavior_and_invalid_patch_keeps_old_rules(self):
        harness.skip_if_missing_client(self.cfg)
        server = self.start_api_server()
        admin = self.admin(server)
        stack = self.start_stack(admin, name=qa.unique("wl-live"), connect=True,
                                 extra_instance={"ipWhitelist": ["10.0.0.0/8"]})
        inst = stack["instance"]
        iid = inst["id"]
        target = stack["target"]
        target.reset()

        blocked = self.stack_request(stack, "GET", "/blocked-whitelist")
        self.assertStatus(blocked, 403, "source 127.0.0.1 not in 10.0.0.0/8 must be blocked")
        self.assertIn("text/plain", blocked.content_type.lower())
        self.assertEqual(blocked.body, b"Forbidden: IP not allowed", "403 body must be exactly the legacy plain-text message")
        self.assertEqual(target.stats().get("totalRequests", 0), 0, "blocked request must never reach the target")

        # Running PATCH adds 127.0.0.1 (with comment/blank normalization): allowed within ≤2s.
        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["127.0.0.1", "# c", ""]})
        self.assertStatus(resp, 200, "running whitelist PATCH")
        self.assertEqual(resp.json()["ipWhitelist"], ["127.0.0.1"])
        self.assertEqual(resp.json()["status"]["state"], "running")
        # MockTarget only knows its documented routes; /ok returns 200 so a 200 here proves the request passed the whitelist.
        ok, _ = harness.poll_until(lambda: self.stack_request(stack, "GET", "/ok").status == 200,
                                   timeout=3.0, interval=0.15)
        self.assertTrue(ok, "new whitelist must allow 127.0.0.1 within ≤2s of running PATCH")

        # Invalid PATCH is rejected atomically; previous whitelist (127.0.0.1 allowed) still applies.
        bad = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["127.0.0.1", "10.0.0.0/99"]})
        self.assert_error(bad, 422, "VALIDATION_FAILED")
        self.assertEqual(self.get_instance(admin, iid)["ipWhitelist"], ["127.0.0.1"])
        self.assertStatus(self.stack_request(stack, "GET", "/ok"), 200,
                          "invalid whitelist PATCH must not alter the effective whitelist")

        # Switch to 10/8 only: 127.0.0.1 becomes blocked within ≤2s.
        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": ["10.0.0.0/8"]})
        self.assertStatus(resp, 200)
        ok, _ = harness.poll_until(lambda: self.stack_request(stack, "GET", "/blocked-again").status == 403,
                                   timeout=3.0, interval=0.15)
        self.assertTrue(ok, "narrowed whitelist must block 127.0.0.1 within ≤2s")
        # Disable whitelist with [] -> allowed again.
        resp = admin.patch(f"/api/instances/{iid}", json_body={"ipWhitelist": []})
        self.assertStatus(resp, 200)
        ok, _ = harness.poll_until(lambda: self.stack_request(stack, "GET", "/ok").status == 200,
                                   timeout=3.0, interval=0.15)
        self.assertTrue(ok, "empty whitelist must allow all sources within ≤2s")
        self.assertEqual(self.get_instance(admin, iid)["status"]["state"], "running")
        self.assertEqual(self.get_instance(admin, iid)["status"]["connectedClients"], 1,
                         "whitelist changes must not disturb connected tunnel clients")