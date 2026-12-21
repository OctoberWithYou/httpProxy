"""TC-K01 (R-137, P2): performance reference baseline executed through unittest discovery.

The heavy lifting lives in tests/perf/perf_lib.py; this case runs the full S1-S4 baseline
against the real release binaries and asserts only functional/data-integrity criteria
(100% success, no 5xx/connection errors, byte-exact 8 MiB and SSE payloads, processes
alive).  Numeric reference targets are recorded in report.json/report.md, not gated.
"""
from __future__ import annotations

import json
import subprocess
import sys
import unittest
from pathlib import Path

_HERE = Path(__file__).resolve().parent
_TESTS = _HERE.parents[0]
for _p in (str(_TESTS / "common"), str(_TESTS / "fixtures"), str(_HERE)):
    if _p not in sys.path:
        sys.path.insert(0, _p)

import harness  # noqa: E402
import runner  # noqa: E402
from config import load_config  # noqa: E402


@runner.tag("perf", "p2")
class TestK01PerfBaseline(unittest.TestCase):
    """TC-K01 (R-137): S1 50x15s, S2 200 sequential, S3 8 MiB, S4 SSE 30x100ms reference baseline."""

    TC_ID = "TC-K01"
    REQUIREMENTS = ("R-137",)

    def test_perf_baseline_functional_correctness_and_reports(self):
        cfg = load_config()
        harness.skip_if_missing_server(cfg)
        harness.skip_if_missing_client(cfg)
        out = cfg.run_dir / "perf"
        out.mkdir(parents=True, exist_ok=True)
        completed = subprocess.run(
            [sys.executable, str(_HERE / "run_baseline.py"), "--out", str(out), "--run-id", cfg.run_id],
            cwd=str(cfg.new_root), capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600,
        )
        stdout = (completed.stdout or "") + "\n" + (completed.stderr or "")
        self.assertEqual(completed.returncode, 0,
                         f"run_baseline.py exited {completed.returncode}\n{stdout[-4000:]}")
        report_path = out / "report.json"
        self.assertTrue(report_path.is_file(), f"missing {report_path}; output:\n{stdout[-2000:]}")
        report = json.loads(report_path.read_text(encoding="utf-8"))
        self.assertEqual(report.get("tc"), "TC-K01")
        self.assertIn("R-137", report.get("requirements", []))
        self.assertTrue(report.get("functionalOk"), f"perf baseline functional criteria failed: {report.get('scenarios')!r}")
        self.assertTrue((out / "report.md").is_file())
        self.assertTrue((out / "samples-s1.csv").is_file())
        self.assertTrue((out / "samples-s2.csv").is_file())

        s1 = report["scenarios"]["S1"]
        self.assertGreater(s1["success"], 0, "S1 must complete at least one request")
        self.assertEqual(s1["errors"], 0, f"S1 had errors: {s1.get('errorBreakdown')!r} first={s1.get('firstErrorSample')!r}")
        self.assertEqual(s1["fiveXx"], 0)
        self.assertEqual(s1["successRate"], 1.0)
        self.assertGreater(s1["latencyMs"]["p50Ms"], 0)
        self.assertGreaterEqual(s1["latencyMs"]["p95Ms"], s1["latencyMs"]["p50Ms"])
        self.assertGreaterEqual(s1["latencyMs"]["p99Ms"], s1["latencyMs"]["p95Ms"])
        self.assertGreater(s1["throughputRps"], 0)
        self.assertEqual(s1["concurrency"], 50)
        self.assertAlmostEqual(s1["durationSeconds"], 15.0, delta=3.0)

        s2 = report["scenarios"]["S2"]
        self.assertEqual(s2["count"], 200)
        self.assertEqual(s2["success"], 200, f"S2 failures: first={s2.get('firstErrorSample')!r}")
        self.assertEqual(s2["errors"], 0)
        self.assertEqual(s2["successRate"], 1.0)
        self.assertGreater(s2["latencyMs"]["p50Ms"], 0)

        s3 = report["scenarios"]["S3"]
        self.assertTrue(s3["upload"]["verified"], f"S3 upload corrupted: {s3['upload']!r}")
        self.assertTrue(s3["download"]["verified"], f"S3 download corrupted: {s3['download']!r}")
        self.assertEqual(s3["upload"]["bytes"], 8 * 1024 * 1024)
        self.assertEqual(s3["download"]["bytes"], 8 * 1024 * 1024)
        self.assertGreater(s3["totalSeconds"], 0)

        s4 = report["scenarios"]["S4"]
        self.assertEqual(s4["status"], 200)
        self.assertEqual(s4["eventsRequested"], 30)
        self.assertEqual(s4["decodedChunks"], 30, f"SSE events were coalesced/changed: {s4!r}")
        self.assertTrue(s4["bytesExact"], "SSE bytes differ from target output")
        self.assertEqual(s4["receivedBytes"], 300)
        self.assertGreater(s4["additionalLatencyMs"]["count"], 0)

        self.assertTrue(report["processAlive"]["server"])
        self.assertTrue(report["processAlive"]["clientAlive"])
        self.assertTrue(report["processAlive"]["healthOk"])
        self.assertIn("reference", report)
        self.assertIn("allMet", report["reference"])
        self.assertIn("serverWorkingSetPeak", report["rss"])


if __name__ == "__main__":
    unittest.main(verbosity=2)