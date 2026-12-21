// t55 WP-FE-2 repair self-check — pure model tests (no new dependencies; Node 24 + web/node_modules/typescript).
// Scope: F-01 TLS pairing PATCH regressions (validateAndBuildConfigPatch) + F-03 request-key cache selectors
//        (snapshotRequestKey / historyRequestKey / wrapMetricsRequestError / selectSnapshotView / selectHistoryView).
// Run from anywhere:  node new/docs/reviews/evidence/t55-fe2-selfcheck/run-selfcheck.mjs
// Output: JSON to stdout; exit code 0 iff all checks pass.

import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const newRoot = path.resolve(scriptDir, "../../../..");
const webRoot = path.join(newRoot, "web");
const srcRoot = path.join(webRoot, "src");
const requireFromWeb = createRequire(path.join(webRoot, "package.json"));
const ts = requireFromWeb("typescript");

// ---- minimal TypeScript loader for the pure model modules (compiles with the repo's own typescript) ----
const moduleCache = new Map();
function resolveImport(fromFile, request) {
  let base;
  if (request.startsWith("@/")) base = path.join(srcRoot, request.slice(2));
  else if (request.startsWith(".")) base = path.resolve(path.dirname(fromFile), request);
  else throw new Error(`Unexpected external import "${request}" from ${fromFile}`);
  const candidates = [base, `${base}.ts`, `${base}.tsx`, path.join(base, "index.ts")];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) return candidate;
  }
  throw new Error(`Cannot resolve "${request}" from ${fromFile}`);
}
function loadTs(filePath) {
  const cached = moduleCache.get(filePath);
  if (cached) return cached.exports;
  const source = fs.readFileSync(filePath, "utf8");
  const compiled = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, esModuleInterop: true },
    fileName: filePath,
  });
  const module = { exports: {} };
  moduleCache.set(filePath, module);
  const localRequire = (request) => {
    if (request.startsWith("@/") || request.startsWith(".")) return loadTs(resolveImport(filePath, request));
    return requireFromWeb(request);
  };
  const wrapper = vm.runInThisContext(
    `(function (exports, require, module, __filename, __dirname) {\n${compiled.outputText}\n})`,
    { filename: filePath },
  );
  wrapper(module.exports, localRequire, module, filePath, path.dirname(filePath));
  return module.exports;
}

const configModel = loadTs(path.join(srcRoot, "components/config/configModel.ts"));
const metricsModel = loadTs(path.join(srcRoot, "components/metrics/metricsModel.ts"));

// ---- tiny assertion harness ----
const results = [];
function assert(condition, message) {
  if (!condition) throw new Error(message);
}
function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(Object.keys(value).sort().map((key) => [key, canonical(value[key])]));
  }
  return value;
}
function assertDeep(actual, expected, message) {
  const a = JSON.stringify(canonical(actual));
  const e = JSON.stringify(canonical(expected));
  if (a !== e) throw new Error(`${message}: expected ${e}, got ${a}`);
}
function check(id, name, fn) {
  try {
    fn();
    results.push({ id, name, ok: true });
    console.error(`PASS ${id} ${name}`);
  } catch (error) {
    results.push({ id, name, ok: false, error: String(error && error.message ? error.message : error) });
    console.error(`FAIL ${id} ${name} :: ${results[results.length - 1].error}`);
  }
}

// ===========================================================================
// F-01 — TLS pairing PATCH regressions
// ===========================================================================
const DEFAULT_VALUES = {
  adminBind: "0.0.0.0",
  adminPort: 9443,
  tlsCertFile: null,
  tlsKeyFile: null,
  sessionTtlSeconds: 43200,
  logLevel: "info",
  logRetentionDays: 7,
  auditRetentionDays: 90,
  metricsEnabled: true,
  metricsIntervalSeconds: 10,
  metricsRetentionDays: 7,
  metricsMaxIps: 10000,
  metricsMaxPaths: 1000,
  metricsStoreTopIps: 100,
  metricsStoreTopPaths: 100,
};
function build(initialOverrides = {}, formOverrides = {}) {
  const initial = { ...DEFAULT_VALUES, ...initialOverrides };
  const form = { ...configModel.toFormState(initial), ...formOverrides };
  const result = configModel.validateAndBuildConfigPatch(form, initial);
  return result;
}
const hasKey = (object, key) => Object.prototype.hasOwnProperty.call(object, key);
const TLS_KEYS = ["tlsCertFile", "tlsKeyFile"];

check("F01-01", "初始 {cert:'a',key:'b'} 只改 cert → patch 精确等于 {tlsCertFile:'a2', tlsKeyFile:'b'}（成对携带未变的 key）", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "a2" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { tlsCertFile: "a2", tlsKeyFile: "b" }, "patch");
  assert(hasKey(patch, "tlsCertFile") && hasKey(patch, "tlsKeyFile"), "both TLS keys must be present");
  assert(changedCount === 1, `changedCount=${changedCount}`);
});
check("F01-02", "初始 {cert:'a',key:'b'} 只改 key → patch 精确等于 {tlsCertFile:'a', tlsKeyFile:'b2'}（成对携带未变的 cert）", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsKeyFile: "b2" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { tlsCertFile: "a", tlsKeyFile: "b2" }, "patch");
  assert(changedCount === 1, `changedCount=${changedCount}`);
});
check("F01-03a", "初始 {cert:'a',key:'b'} 两者同时改 → patch {tlsCertFile:'a2',tlsKeyFile:'b2'}，changedCount=2", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "a2", tlsKeyFile: "b2" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { tlsCertFile: "a2", tlsKeyFile: "b2" }, "patch");
  assert(changedCount === 2, `changedCount=${changedCount}`);
});
check("F01-03b", "初始 {cert:'a',key:'b'} 两者同时清空 → patch 显式含 tlsCertFile:null 与 tlsKeyFile:null", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "", tlsKeyFile: "" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { tlsCertFile: null, tlsKeyFile: null }, "patch");
  assert(hasKey(patch, "tlsCertFile") && hasKey(patch, "tlsKeyFile"), "explicit null keys required");
  assert(patch.tlsCertFile === null && patch.tlsKeyFile === null, "values must be null");
  assert(changedCount === 2, `changedCount=${changedCount}`);
});
check("F01-03c", "初始 {null,null} 两者同时填写 → patch 含两个字符串（都变化）", () => {
  const { errors, patch, changedCount } = build({}, { tlsCertFile: "certs/new.crt", tlsKeyFile: "certs/new.key" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { tlsCertFile: "certs/new.crt", tlsKeyFile: "certs/new.key" }, "patch");
  assert(changedCount === 2, `changedCount=${changedCount}`);
});
check("F01-03d", "初始 {cert:'a',key:'b'} 只清空 cert（key 仍非空）→ 成对错误落在缺失侧 tlsCertFile，patch 不含任何 TLS 字段", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "" });
  assert(typeof errors.tlsCertFile === "string" && errors.tlsCertFile.includes("同时填写或同时留空"), `errors=${JSON.stringify(errors)}`);
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch=${JSON.stringify(patch)}`);
  assert(changedCount === 0, `changedCount=${changedCount}`);
});
check("F01-04a", "初始 {null,null} 只填 cert → 前端成对错误落在缺失侧 tlsKeyFile，patch 不含任何 TLS 字段（不请求）", () => {
  const { errors, patch, changedCount } = build({}, { tlsCertFile: "only.crt" });
  assert(typeof errors.tlsKeyFile === "string" && errors.tlsKeyFile.includes("同时填写或同时留空"), `errors=${JSON.stringify(errors)}`);
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch must not contain TLS keys: ${JSON.stringify(patch)}`);
  assert(changedCount === 0, `changedCount=${changedCount}`);
});
check("F01-04b", "初始 {null,null} 只填 key → 前端成对错误落在缺失侧 tlsCertFile，patch 不含任何 TLS 字段（不请求）", () => {
  const { errors, patch, changedCount } = build({}, { tlsKeyFile: "only.key" });
  assert(typeof errors.tlsCertFile === "string" && errors.tlsCertFile.includes("同时填写或同时留空"), `errors=${JSON.stringify(errors)}`);
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch must not contain TLS keys: ${JSON.stringify(patch)}`);
  assert(changedCount === 0, `changedCount=${changedCount}`);
});
check("F01-04c", "初始 {cert:'a',key:'b'} 只改 cert 且清空 key → 成对错误 tlsKeyFile，patch 无任何 TLS 字段（不得只发 cert）", () => {
  const { errors, patch } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "a2", tlsKeyFile: "" });
  assert(typeof errors.tlsKeyFile === "string", `errors=${JSON.stringify(errors)}`);
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch=${JSON.stringify(patch)}`);
});
check("F01-05a", "非 TLS 最小 PATCH：只改 logLevel → patch 精确 {logLevel:'debug'}（不含 TLS 字段）", () => {
  const { errors, patch, changedCount } = build({}, { logLevel: "debug" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { logLevel: "debug" }, "patch");
  assert(changedCount === 1, `changedCount=${changedCount}`);
});
check("F01-05b", "非 TLS 最小 PATCH：改 metricsIntervalSeconds 与 metricsEnabled → 仅这两个字段（类型 number/boolean）", () => {
  const { errors, patch, changedCount } = build({}, { metricsIntervalSeconds: "20", metricsEnabled: false });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { metricsIntervalSeconds: 20, metricsEnabled: false }, "patch");
  assert(typeof patch.metricsIntervalSeconds === "number" && patch.metricsEnabled === false, "types");
  assert(changedCount === 2, `changedCount=${changedCount}`);
});
check("F01-05c", "表单未修改 → patch 为 {}、changedCount=0、无错误", () => {
  const { errors, patch, changedCount } = build();
  assertDeep(errors, {}, "errors");
  assertDeep(patch, {}, "patch");
  assert(changedCount === 0, `changedCount=${changedCount}`);
});
check("F01-05d", "初始 {cert:'a',key:'b'} 未改 TLS 只改 logLevel → patch 精确 {logLevel:'debug'}（未变的 TLS 不写入）", () => {
  const { errors, patch } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { logLevel: "debug" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { logLevel: "debug" }, "patch");
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), "unchanged TLS must not be sent");
});
check("F01-05e", "初始 {cert:'a',key:'b'}，TLS 路径仅首尾空白差异（trim 后等于初值）→ 不写 TLS 字段", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "  a  ", tlsKeyFile: " b " });
  assertDeep(errors, {}, "errors");
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch=${JSON.stringify(patch)}`);
  assert(changedCount === 0, `changedCount=${changedCount}`);
});
check("F01-06a", "初始 {cert:'a',key:'b'} 只改 cert 为 1025 字符 → 长度错误 tlsCertFile，patch 不含 TLS 字段", () => {
  const tooLong = "x".repeat(1025);
  const { errors, patch } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: tooLong });
  assert(typeof errors.tlsCertFile === "string" && errors.tlsCertFile.includes("1024"), `errors=${JSON.stringify(errors)}`);
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch keys=${Object.keys(patch).join(",")}`);
});
check("F01-06b", "初始 {cert:'a',key:'b'} key 超长且 cert 换新 → 错误阻断，patch 不含 TLS 字段", () => {
  const tooLong = "y".repeat(1025);
  const { errors, patch } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "a2", tlsKeyFile: tooLong });
  assert(typeof errors.tlsKeyFile === "string" && errors.tlsKeyFile.includes("1024"), `errors=${JSON.stringify(errors)}`);
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), `patch keys=${Object.keys(patch).join(",")}`);
});
check("F01-07", "同时改非 TLS 与 TLS（只改 cert）→ patch 同时含非 TLS 字段与成对 TLS 字段", () => {
  const { errors, patch, changedCount } = build({ tlsCertFile: "a", tlsKeyFile: "b" }, { tlsCertFile: "a2", sessionTtlSeconds: "60" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { tlsCertFile: "a2", tlsKeyFile: "b", sessionTtlSeconds: 60 }, "patch");
  assert(changedCount === 2, `changedCount=${changedCount}`);
});
check("F01-08", "初始 {null,null} 只改非 TLS 字段 → patch 不含 TLS 字段（空值 null 保持不写）", () => {
  const { errors, patch } = build({}, { metricsRetentionDays: "30" });
  assertDeep(errors, {}, "errors");
  assertDeep(patch, { metricsRetentionDays: 30 }, "patch");
  assert(!hasKey(patch, "tlsCertFile") && !hasKey(patch, "tlsKeyFile"), "TLS keys must be absent");
});

// ===========================================================================
// F-03 — request-key cache matching (snapshot + history)
// ===========================================================================
const { snapshotRequestKey, historyRequestKey, wrapMetricsRequestError, selectSnapshotView, selectHistoryView } = metricsModel;
const K_ALL = snapshotRequestKey("");
const K_A = snapshotRequestKey("inst-A");
const K_B = snapshotRequestKey("inst-B");
const H_BASE = historyRequestKey("inst-A", "http.requests", "1h");
const mkSnapshotData = (instanceId, ts, requests) => ({
  key: snapshotRequestKey(instanceId),
  instanceId,
  receivedAt: 1000 + ts,
  snapshot: { enabled: true, ts, intervalSeconds: 10, role: "server", totals: { "http.requests": requests } },
});
const mkHistoryData = (instanceId, metric, range, values) => ({
  key: historyRequestKey(instanceId, metric, range),
  instanceId,
  metric,
  range,
  receivedAt: 2000,
  response: { metric, range, stepSeconds: 60, points: values.map((value, index) => ({ ts: 100 + index, value })) },
});
const E_OLD = new Error("old-filter-error");
const E_CUR = new Error("current-filter-error");

check("F03-KEYS", "请求键：快照按 instanceId 区分（全部 vs 各实例）；历史同时含 instanceId + metric + range", () => {
  assert(K_ALL !== K_A && K_A !== K_B && K_ALL !== K_B, "snapshot keys must differ per instance/all");
  assert(snapshotRequestKey("") === K_ALL, "stable key for all");
  assert(historyRequestKey("inst-A", "http.requests", "1h") === H_BASE, "stable history key");
  assert(H_BASE !== historyRequestKey("inst-B", "http.requests", "1h"), "history key differs by instance");
  assert(H_BASE !== historyRequestKey("inst-A", "errors", "1h"), "history key differs by metric");
  assert(H_BASE !== historyRequestKey("inst-A", "http.requests", "24h"), "history key differs by range");
});

check("F03-S01", "快照初始（无缓存、无错误）→ loading，snapshot=null，无陈旧数据", () => {
  const view = selectSnapshotView(K_ALL, null, null);
  assert(view.status === "loading" && view.snapshot === null && view.error === null && view.hasStaleData === false, JSON.stringify(view));
});
check("F03-S02", "快照就绪（键一致）→ ready，返回当前快照", () => {
  const data = mkSnapshotData("", 100, 128);
  const view = selectSnapshotView(K_ALL, data, null);
  assert(view.status === "ready" && view.snapshot === data.snapshot && view.error === null && view.hasStaleData === false, "ready view");
});
check("F03-S03", "切换实例（全部→inst-A）且新请求挂起：缓存仍是全部实例 → loading、snapshot=null、hasStaleData=true（不展示旧实例数据）", () => {
  const oldAll = mkSnapshotData("", 100, 128);
  const view = selectSnapshotView(K_A, oldAll, null);
  assert(view.status === "loading" && view.snapshot === null && view.error === null && view.hasStaleData === true, JSON.stringify(view));
});
check("F03-S04", "切换实例后新请求失败：错误带 inst-A 键 + 缓存仍是全部实例 → error、snapshot=null、error=当前错误、不暴露旧快照", () => {
  const oldAll = mkSnapshotData("", 100, 128);
  const view = selectSnapshotView(K_A, oldAll, wrapMetricsRequestError(K_A, E_CUR));
  assert(view.status === "error" && view.snapshot === null && view.error === E_CUR && view.hasStaleData === true, "error view");
});
check("F03-S05", "旧筛选错误（全部实例键）在新筛选 inst-A 挂起期间仍留在 poll error 中 → 被忽略：loading、error=null、snapshot=null", () => {
  const oldAll = mkSnapshotData("", 100, 128);
  for (const staleData of [oldAll, null]) {
    const view = selectSnapshotView(K_A, staleData, wrapMetricsRequestError(K_ALL, E_OLD));
    assert(view.status === "loading" && view.snapshot === null && view.error === null, `view=${JSON.stringify({ ...view, error: String(view.error) })}`);
  }
});
check("F03-S06", "新筛选 inst-A 失败后重试成功 → ready（inst-A 快照），旧错误不再相关", () => {
  const newA = mkSnapshotData("inst-A", 200, 5);
  const view = selectSnapshotView(K_A, newA, wrapMetricsRequestError(K_A, E_CUR));
  // 同键缓存 + 残留同键错误（成功落定前一刻）：仍为 ready 且错误属于同一筛选，允许展示同筛选数据 + 错误条
  assert(view.status === "ready" && view.snapshot === newA.snapshot && view.error === E_CUR, "ready A with same-key error");
  const clean = selectSnapshotView(K_A, newA, null);
  assert(clean.status === "ready" && clean.snapshot === newA.snapshot && clean.error === null, "ready A clean");
});
check("F03-S07", "同筛选刷新失败：缓存与错误均为当前键 → ready（保留同筛选旧数据）+ 当前错误（错误条），不冒充其他筛选", () => {
  const dataA = mkSnapshotData("inst-A", 200, 5);
  const view = selectSnapshotView(K_A, dataA, wrapMetricsRequestError(K_A, E_CUR));
  assert(view.status === "ready" && view.snapshot === dataA.snapshot && view.error === E_CUR && view.hasStaleData === false, "same-key refresh failure");
});
check("F03-S08", "当前键缓存就绪但 poll error 属于旧键 → ready、error=null（旧错误不影响当前筛选）", () => {
  const dataA = mkSnapshotData("inst-A", 200, 5);
  const view = selectSnapshotView(K_A, dataA, wrapMetricsRequestError(K_ALL, E_OLD));
  assert(view.status === "ready" && view.error === null && view.snapshot === dataA.snapshot, "stale error ignored");
});
check("F03-S09", "无键异常保守视为当前错误 → 无当前数据时 error（不隐藏未预期异常）", () => {
  const raw = new Error("raw-unkeyed");
  const view = selectSnapshotView(K_ALL, null, raw);
  assert(view.status === "error" && view.snapshot === null && view.error === raw, "raw error surfaced");
});
check("F03-S10", "全部实例→inst-B 切换并失败（旧全部缓存 + inst-B 错误）→ error，不返回旧全部快照/旧错误", () => {
  const oldAll = mkSnapshotData("", 100, 128);
  const view = selectSnapshotView(K_B, oldAll, wrapMetricsRequestError(K_B, E_CUR));
  assert(view.status === "error" && view.snapshot === null && view.error === E_CUR, "B failure");
});

check("F03-H01", "历史初始（无缓存、无错误）→ loading、history=null", () => {
  const view = selectHistoryView(H_BASE, null, null);
  assert(view.status === "loading" && view.history === null && view.error === null && view.hasStaleData === false, JSON.stringify(view));
});
check("F03-H02", "历史就绪（键一致，回包 metric/range 一致）→ ready 返回 history", () => {
  const data = mkHistoryData("inst-A", "http.requests", "1h", [10, 20, 30]);
  const view = selectHistoryView(H_BASE, data, null);
  assert(view.status === "ready" && view.history === data.response && view.error === null, "history ready");
});
check("F03-H03", "切换实例 inst-A→inst-B（同指标/范围）请求挂起：旧 inst-A 历史被隐藏 → loading、history=null、hasStaleData=true", () => {
  const oldA = mkHistoryData("inst-A", "http.requests", "1h", [10, 20]);
  const view = selectHistoryView(historyRequestKey("inst-B", "http.requests", "1h"), oldA, null);
  assert(view.status === "loading" && view.history === null && view.error === null && view.hasStaleData === true, JSON.stringify(view));
});
check("F03-H04", "切换指标 http.requests→errors（同实例/范围）挂起 → loading、不展示旧指标数据", () => {
  const oldData = mkHistoryData("inst-A", "http.requests", "1h", [10, 20]);
  const view = selectHistoryView(historyRequestKey("inst-A", "errors", "1h"), oldData, null);
  assert(view.status === "loading" && view.history === null, JSON.stringify(view));
});
check("F03-H05", "切换范围 1h→24h（同实例/指标）挂起 → loading、不展示旧范围数据", () => {
  const oldData = mkHistoryData("inst-A", "http.requests", "1h", [10, 20]);
  const view = selectHistoryView(historyRequestKey("inst-A", "http.requests", "24h"), oldData, null);
  assert(view.status === "loading" && view.history === null, JSON.stringify(view));
});
check("F03-H06", "切换实例后新历史请求失败（错误带 inst-B 键）→ error、history=null、error=inst-B 错误（非旧 inst-A 错误）", () => {
  const oldA = mkHistoryData("inst-A", "http.requests", "1h", [10, 20]);
  const view = selectHistoryView(historyRequestKey("inst-B", "http.requests", "1h"), oldA, wrapMetricsRequestError(historyRequestKey("inst-B", "http.requests", "1h"), E_CUR));
  assert(view.status === "error" && view.history === null && view.error === E_CUR && view.hasStaleData === true, "history current error");
});
check("F03-H07", "旧筛选历史错误仍在 poll error 中 + 新筛选挂起 → 旧错误被忽略：loading、history=null、error=null", () => {
  const oldA = mkHistoryData("inst-A", "http.requests", "1h", [10, 20]);
  const view = selectHistoryView(historyRequestKey("inst-B", "http.requests", "1h"), oldA, wrapMetricsRequestError(H_BASE, E_OLD));
  assert(view.status === "loading" && view.history === null && view.error === null, "stale history error ignored");
});
check("F03-H08", "新筛选历史成功 → ready；同键刷新失败 → ready + 同筛选旧 history + 当前错误（错误条）", () => {
  const keyB = historyRequestKey("inst-B", "http.requests", "1h");
  const dataB = mkHistoryData("inst-B", "http.requests", "1h", [50, 60]);
  const ready = selectHistoryView(keyB, dataB, null);
  assert(ready.status === "ready" && ready.history === dataB.response && ready.error === null, "history B ready");
  const refreshFailed = selectHistoryView(keyB, dataB, wrapMetricsRequestError(keyB, E_CUR));
  assert(refreshFailed.status === "ready" && refreshFailed.history === dataB.response && refreshFailed.error === E_CUR, "same-key refresh failure keeps same-filter history + error");
});
check("F03-H09", "键一致但回包 metric 或 range 与请求不一致 → 不展示（loading、history=null、hasStaleData=true）", () => {
  const key = historyRequestKey("inst-A", "errors", "24h");
  const wrongMetric = mkHistoryData("inst-A", "http.requests", "24h", [1, 2]);
  wrongMetric.key = key;
  wrongMetric.metric = "errors";
  const v1 = selectHistoryView(key, wrongMetric, null);
  assert(v1.status === "loading" && v1.history === null && v1.hasStaleData === true, `metric mismatch: ${JSON.stringify(v1)}`);
  const wrongRange = mkHistoryData("inst-A", "errors", "1h", [1, 2]);
  wrongRange.key = key;
  wrongRange.metric = "errors";
  wrongRange.range = "24h";
  const v2 = selectHistoryView(key, wrongRange, null);
  assert(v2.status === "loading" && v2.history === null && v2.hasStaleData === true, `range mismatch: ${JSON.stringify(v2)}`);
});
check("F03-H10", "无键历史异常保守视为当前错误 → error；空键错误不混入其他键", () => {
  const raw = new Error("raw-history");
  const view = selectHistoryView(H_BASE, null, raw);
  assert(view.status === "error" && view.history === null && view.error === raw, "raw history error");
  const wrongKey = selectHistoryView(H_BASE, null, wrapMetricsRequestError(historyRequestKey("inst-A", "errors", "1h"), E_OLD));
  assert(wrongKey.status === "loading" && wrongKey.error === null, "other-key history error ignored");
});

const failed = results.filter((r) => !r.ok);
const output = {
  suite: "t55-fe2-selfcheck-pure",
  node: process.version,
  typescript: ts.version,
  generatedAt: new Date().toISOString(),
  total: results.length,
  passed: results.length - failed.length,
  failed: failed.length,
  results,
};
console.log(JSON.stringify(output, null, 2));
process.exit(failed.length === 0 ? 0 : 1);
