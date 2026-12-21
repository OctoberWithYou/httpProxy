#!/usr/bin/env node
// TC-K01 (R-137, P2) performance baseline entry used by tests/acceptance/run_profile.py.
// Thin Node 24 wrapper: the measurement harness is implemented in Python stdlib
// (tests/perf/perf_lib.py + run_baseline.py) so unittest and the orchestrator share
// one implementation and one report format.
//
// Usage: node tests/perf/baseline.mjs --out <dir> --run-id <id> [--report <md>]
// Exit codes: 0 functional pass, 1 functional failure, 2 environment missing.
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const script = path.join(here, "run_baseline.py");
const python = process.env.PYTHON || process.env.PYTHON_EXE || "python";
const result = spawnSync(python, [script, ...process.argv.slice(2)], {
  cwd: path.resolve(here, "..", ".."),
  stdio: "inherit",
  env: process.env,
});
if (result.error) {
  console.error(`PERF_FAIL: could not launch ${python}: ${result.error.message}`);
  process.exit(1);
}
if (result.status === null) {
  console.error(`PERF_FAIL: python baseline terminated by signal ${result.signal}`);
  process.exit(1);
}
process.exit(result.status);