// t60 WP-FE-3 repair self-check — pure model tests for the "loaded tail set" pagination fix (logs + audit).
// Uses only Node built-ins + web/node_modules/typescript to transpile the real model source files
// (web/src/components/logs/logsModel.ts, web/src/components/audit/auditModel.ts). No new dependencies.
// Run from repo new/:  node docs/reviews/evidence/t60-fe3-selfcheck/run-selfcheck.mjs
// Output: JSON summary on stdout; PASS/FAIL lines on stderr; exit 0 iff all checks pass.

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

const logsModel = loadTs(path.join(srcRoot, "components/logs/logsModel.ts"));
const auditModel = loadTs(path.join(srcRoot, "components/audit/auditModel.ts"));
const { appendLoadedLogTail, buildLogViewItems, resolveLogNextCursor, resolveLogTailAfterManualRefresh } = logsModel;
const { appendLoadedAuditTail, buildAuditViewItems, resolveAuditNextCursor, resolveAuditTailAfterManualRefresh } = auditModel;

const results = [];
function assert(condition, message) {
  if (!condition) throw new Error(message);
}
function check(id, name, fn) {
  try {
    fn();
    results.push({ id, name, ok: true });
    console.error(`PASS ${id} ${name}`);
  } catch (error) {
    const message = String(error && error.message ? error.message : error);
    results.push({ id, name, ok: false, error: message });
    console.error(`FAIL ${id} ${name} :: ${message}`);
  }
}
function assertSequence(actual, expected, label) {
  const a = actual.join("|");
  const e = expected.join("|");
  if (a !== e) {
    throw new Error(`${label}: sequence mismatch (actual ${actual.length} items [${actual.slice(0, 4).join(",")} … ${actual.slice(-4).join(",")}], expected ${expected.length} items [${expected.slice(0, 4).join(",")} … ${expected.slice(-4).join(",")}])`);
  }
}
function assertUnique(labels, label) {
  const set = new Set(labels);
  assert(set.size === labels.length, `${label}: duplicates present (unique ${set.size}/${labels.length})`);
}
function assertSubset(subset, superset, label) {
  const have = new Set(superset);
  const missing = subset.filter((item) => !have.has(item));
  assert(missing.length === 0, `${label}: ${missing.length} previously loaded items lost, e.g. ${missing.slice(0, 8).join(",")}`);
}

// ===========================================================================
// deterministic fixtures (newest-first order as returned by the API)
// ===========================================================================
const BASE_MS = Date.UTC(2026, 0, 1, 0, 0, 0);
function logItem(label, n) {
  return { ts: new Date(BASE_MS - n * 1000).toISOString(), level: "info", module: "app", message: label, instanceId: null, requestId: null, clientId: null };
}
function auditItem(label, id) {
  return { id, ts: new Date(BASE_MS - id * 1000).toISOString(), actor: "admin", sourceIp: "127.0.0.1", action: "auth.logout", target: `obj-${label}`, result: "success", detail: { note: label } };
}
const range = (from, to, make) => Array.from({ length: to - from + 1 }, (_, index) => make(from + index));
const LLogs = (a, b) => range(a, b, (n) => logItem(`L${n}`, n));
const NLogs = (a, b) => range(a, b, (n) => logItem(`N${n}`, 10000 + n));
const MLogs = (a, b) => range(a, b, (n) => logItem(`M${n}`, 20000 + n));
const PLogs = (a, b) => range(a, b, (n) => logItem(`P${n}`, 30000 + n));
const LAudit = (a, b) => range(a, b, (n) => auditItem(`L${n}`, 1000 + n));
const NAudit = (a, b) => range(a, b, (n) => auditItem(`N${n}`, 10000 + n));
const MAudit = (a, b) => range(a, b, (n) => auditItem(`M${n}`, 20000 + n));
const PAudit = (a, b) => range(a, b, (n) => auditItem(`P${n}`, 30000 + n));
const logLabels = (items) => items.map((item) => item.message);
const auditLabels = (items) => items.map((item) => item.detail.note);
const C = { c1: "C1-cursor-50", c2: "C2-cursor-100", c3: "C3-cursor-150", live1: "C1'-live-cursor", live2: "C2'-live-cursor", live3: "C3'-live-cursor" };

// ===========================================================================
// LOGS — deterministic regression ①–④
// ===========================================================================
const first0 = LLogs(1, 50);
check("LOG-01", "初始第一页 L1..L50、无 tail：渲染 L1..L50，nextCursor 取第一页 C1", () => {
  assertSequence(logLabels(buildLogViewItems(first0, null)), range(1, 50, (n) => `L${n}`), "initial view");
  assert(resolveLogNextCursor(null, C.c1) === C.c1, "initial cursor must be C1");
});
check("LOG-02", "首次 loadMore(L51..L100, C2)：tail = 当时第一页快照 L1..L50 + cursor 页 L51..L100（去重），nextCursor 存 C2", () => {
  assert(resolveLogNextCursor(null, C.c1) === C.c1, "first loadMore must use C1");
  const page1 = { items: LLogs(51, 100), nextCursor: C.c2 };
  const tail1 = appendLoadedLogTail(null, first0, page1);
  assertSequence(logLabels(tail1.items), range(1, 100, (n) => `L${n}`), "tail after first loadMore");
  assert(tail1.nextCursor === C.c2, `tail.nextCursor=${tail1.nextCursor}`);
  const view = buildLogViewItems(first0, tail1);
  assertSequence(logLabels(view), range(1, 100, (n) => `L${n}`), "view after first loadMore");
  assertUnique(logLabels(view), "view after first loadMore");
});

// shared state for the remaining logs checks (computed deterministically at module scope)
const page1Logs = { items: LLogs(51, 100), nextCursor: C.c2 };
const tail1Logs = appendLoadedLogTail(null, first0, page1Logs);
const liveFirst1 = [...NLogs(1, 5), ...LLogs(1, 45)]; // auto refresh shifted first page: N1..N5,L1..L45
check("LOG-03", "夹具确认：旧实现（older 仅 cursor 页 L51..L100）在自动刷新后缺少 L46..L50（证明回归场景有效）", () => {
  assert(liveFirst1.length === 50, "liveFirst1 must have 50 items");
  const legacyView = buildLogViewItems(liveFirst1, { items: page1Logs.items, nextCursor: page1Logs.nextCursor });
  const legacyLabels = new Set(logLabels(legacyView));
  const missing = range(46, 50, (n) => `L${n}`).filter((label) => !legacyLabels.has(label));
  assert(missing.length === 5, `legacy fixture expected to miss L46..L50, missing=${missing.join(",")}`);
  assert(!legacyLabels.has("L46") && legacyLabels.has("L45") && legacyLabels.has("L51"), "legacy gap boundary");
});
check("LOG-04", "回归①：自动刷新第一页变为 N1..N5,L1..L45 后，merge(liveFirst, tail) 含 N1..N5 + L1..L100 全量 105 条，无重复/缺口（L46..L50 保留）", () => {
  const view = buildLogViewItems(liveFirst1, tail1Logs);
  const labels = logLabels(view);
  assertSequence(labels, [...range(1, 5, (n) => `N${n}`), ...range(1, 100, (n) => `L${n}`)], "logs auto-refresh #1 view");
  assertUnique(labels, "logs auto-refresh #1 view");
  assert(labels.length === 105, `length=${labels.length}`);
  for (const gap of range(46, 50, (n) => `L${n}`)) assert(labels.includes(gap), `gap item ${gap} missing`);
  assert(labels.indexOf("L45") === 49 && labels.indexOf("L46") === 50 && labels.indexOf("L100") === 104, "boundary positions");
});
let tail2Logs;
let liveFirst2Logs;
check("LOG-05", "回归②：自动刷新后 tail 已存在，nextCursor 用 tail 的 C2（不是新的 first.nextCursor C1'）；loadMore 用 C2 拉 L101..L150 正确追加，tail 不会重新混入 N 条目", () => {
  const cursor = resolveLogNextCursor(tail1Logs, C.live1);
  assert(cursor === C.c2, `cursor must be C2, got ${cursor}`);
  assert(cursor !== C.live1, "must not use refreshed first.nextCursor");
  const page2 = { items: LLogs(101, 150), nextCursor: C.c3 };
  tail2Logs = appendLoadedLogTail(tail1Logs, liveFirst1, page2);
  assertSequence(logLabels(tail2Logs.items), range(1, 150, (n) => `L${n}`), "tail after C2 page (no N items)");
  assert(tail2Logs.nextCursor === C.c3, `tail2.nextCursor=${tail2Logs.nextCursor}`);
  const view = buildLogViewItems(liveFirst1, tail2Logs);
  assertSequence(logLabels(view), [...range(1, 5, (n) => `N${n}`), ...range(1, 150, (n) => `L${n}`)], "view after C2 page");
  assertUnique(logLabels(view), "view after C2 page");
  assert(logLabels(view).length === 155, `length=${logLabels(view).length}`);
  assertSubset(logLabels(buildLogViewItems(liveFirst1, tail1Logs)), logLabels(view), "C2 append must keep previously loaded items");
});
let tail3Logs;
let liveFirst3Logs;
check("LOG-06", "回归③（多轮自动刷新 + 多次 loadMore）：第二轮自动刷新后仍含全部旧集合；再用 C3 拉 L151..L200（nextCursor=null）；第三轮自动刷新后含 P1..P2 + M1..M3 + N1..N5 + L1..L200 共 210 条且 tail 单调不丢", () => {
  liveFirst2Logs = [...MLogs(1, 3), ...NLogs(1, 5), ...LLogs(1, 42)];
  assert(liveFirst2Logs.length === 50, "liveFirst2 length");
  const view2 = buildLogViewItems(liveFirst2Logs, tail2Logs);
  const labels2 = logLabels(view2);
  assertSequence(labels2, [...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 150, (n) => `L${n}`)], "view after auto refresh #2");
  assertUnique(labels2, "view after auto refresh #2");
  assertSubset(logLabels(buildLogViewItems(liveFirst1, tail2Logs)), labels2, "auto refresh #2 must keep view after C2");

  const cursor3 = resolveLogNextCursor(tail2Logs, C.live2);
  assert(cursor3 === C.c3, `third loadMore cursor must be C3, got ${cursor3}`);
  const page3 = { items: LLogs(151, 200), nextCursor: null };
  tail3Logs = appendLoadedLogTail(tail2Logs, liveFirst2Logs, page3);
  assertSequence(logLabels(tail3Logs.items), range(1, 200, (n) => `L${n}`), "tail after C3 page");
  assert(tail3Logs.nextCursor === null, "tail3.nextCursor must be null");
  assert(tail1Logs.items.length <= tail2Logs.items.length && tail2Logs.items.length <= tail3Logs.items.length, "tail sizes monotonic non-decreasing");
  assertSequence(logLabels(tail3Logs.items).slice(0, 100), logLabels(tail1Logs.items), "tail3 keeps tail1 exactly as prefix");
  assertSequence(logLabels(tail3Logs.items).slice(0, 150), logLabels(tail2Logs.items), "tail3 keeps tail2 exactly as prefix");

  const view3 = buildLogViewItems(liveFirst2Logs, tail3Logs);
  const labels3 = logLabels(view3);
  assertSequence(labels3, [...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 200, (n) => `L${n}`)], "view after C3 page");
  assertUnique(labels3, "view after C3 page");
  assert(labels3.length === 208, `length=${labels3.length}`);
  assert(resolveLogNextCursor(tail3Logs, C.live2) === null, "when tail exists and tail.nextCursor=null, must NOT fall back to first.nextCursor");

  liveFirst3Logs = [...PLogs(1, 2), ...MLogs(1, 3), ...NLogs(1, 5), ...LLogs(1, 40)];
  assert(liveFirst3Logs.length === 50, "liveFirst3 length");
  const view4 = buildLogViewItems(liveFirst3Logs, tail3Logs);
  const labels4 = logLabels(view4);
  assertSequence(labels4, [...range(1, 2, (n) => `P${n}`), ...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 200, (n) => `L${n}`)], "view after auto refresh #3");
  assertUnique(labels4, "view after auto refresh #3");
  assert(labels4.length === 210, `length=${labels4.length}`);
  assertSubset(labels3, labels4, "auto refresh #3 must keep all loaded items");
  assertSubset(logLabels(buildLogViewItems(liveFirst1, tail1Logs)), labels4, "view after auto refresh #3 must still contain regression① set");
  assertSequence(logLabels(tail3Logs.items), range(1, 200, (n) => `L${n}`), "auto refresh must not mutate tail");
});
check("LOG-07", "去重：后续 cursor 页与 tail 有重叠条目时按内容键去重；自动刷新与 tail 重叠（L1..L45）只保留一次", () => {
  const overlapPage = { items: LLogs(90, 110), nextCursor: "C4" };
  const tail = appendLoadedLogTail(tail1Logs, liveFirst1, overlapPage);
  assertSequence(logLabels(tail.items), range(1, 110, (n) => `L${n}`), "overlap tail");
  assertUnique(logLabels(tail.items), "overlap tail");
  const view = buildLogViewItems(liveFirst1, tail);
  assertUnique(logLabels(view), "overlap view");
  assert(logLabels(view).length === 115, `overlap view length=${logLabels(view).length}`);
});
check("LOG-08", "回归④：手动刷新成功 → tail 清空（仅显示最新第一页 50 条，cursor 回归第一页的 C1'''）；手动刷新失败 → tail 原样保留（210 条全部历史不丢，nextCursor 仍为 null）", () => {
  assert(resolveLogTailAfterManualRefresh(tail3Logs, true) === null, "success must clear tail");
  const latestFirst = [...PLogs(1, 2), ...MLogs(1, 3), ...NLogs(1, 5), ...LLogs(1, 40)];
  const viewSuccess = buildLogViewItems(latestFirst, resolveLogTailAfterManualRefresh(tail3Logs, true));
  assertSequence(logLabels(viewSuccess), logLabels(latestFirst), "view after manual refresh success = live first page only");
  assert(logLabels(viewSuccess).length === 50, `view success length=${logLabels(viewSuccess).length}`);
  assert(resolveLogNextCursor(null, "C1'''-fresh") === "C1'''-fresh", "after tail cleared, nextCursor comes from fresh first page");

  const kept = resolveLogTailAfterManualRefresh(tail3Logs, false);
  assert(kept === tail3Logs, "failure must keep tail object");
  const viewFailure = buildLogViewItems(latestFirst, kept);
  const labelsFailure = logLabels(viewFailure);
  assertSequence(labelsFailure, [...range(1, 2, (n) => `P${n}`), ...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 200, (n) => `L${n}`)], "view after manual refresh failure");
  assert(labelsFailure.length === 210 && new Set(labelsFailure).size === 210, "failure view keeps 210 unique items");
  assert(resolveLogNextCursor(kept, "C1'''-fresh") === null, "with kept tail and exhausted cursor, hasMore stays false");
});

// ===========================================================================
// AUDIT — deterministic regression ①–④ (identical shape, dedupe by id)
// ===========================================================================
const auditFirst0 = LAudit(1, 50);
check("AUD-01", "审计初始第一页 L1..L50（按 id）无 tail：渲染 L1..L50，nextCursor 取第一页 C1", () => {
  assertSequence(auditLabels(buildAuditViewItems(auditFirst0, null)), range(1, 50, (n) => `L${n}`), "audit initial view");
  assert(resolveAuditNextCursor(null, C.c1) === C.c1, "audit initial cursor");
});
check("AUD-02", "审计首次 loadMore(L51..L100, C2)：tail = 第一页快照 L1..L50 + cursor 页 L51..L100（按 id 去重），nextCursor=C2", () => {
  const page1 = { items: LAudit(51, 100), nextCursor: C.c2 };
  const tail = appendLoadedAuditTail(null, auditFirst0, page1);
  assertSequence(auditLabels(tail.items), range(1, 100, (n) => `L${n}`), "audit tail after first loadMore");
  assert(tail.nextCursor === C.c2, `audit tail cursor=${tail.nextCursor}`);
  const view = buildAuditViewItems(auditFirst0, tail);
  assertSequence(auditLabels(view), range(1, 100, (n) => `L${n}`), "audit view after first loadMore");
  assertUnique(auditLabels(view), "audit view after first loadMore");
  assertUnique(view.map((item) => item.id), "audit ids unique");
});
const auditPage1 = { items: LAudit(51, 100), nextCursor: C.c2 };
const auditTail1 = appendLoadedAuditTail(null, auditFirst0, auditPage1);
const auditLiveFirst1 = [...NAudit(1, 5), ...LAudit(1, 45)];
check("AUD-03", "审计夹具确认：旧实现（older 仅 cursor 页）在自动刷新后缺少 L46..L50（回归场景有效）", () => {
  assert(auditLiveFirst1.length === 50, "audit liveFirst1 length");
  const legacyLabels = new Set(auditLabels(buildAuditViewItems(auditLiveFirst1, { items: auditPage1.items, nextCursor: auditPage1.nextCursor })));
  const missing = range(46, 50, (n) => `L${n}`).filter((label) => !legacyLabels.has(label));
  assert(missing.length === 5, `audit legacy fixture expected to miss L46..L50, missing=${missing.join(",")}`);
});
check("AUD-04", "审计回归①：自动刷新第一页 N1..N5,L1..L45 后，merge(liveFirst, tail) 含 N1..N5 + L1..L100 共 105 条，按 id 无重复/缺口（L46..L50 保留）", () => {
  const view = buildAuditViewItems(auditLiveFirst1, auditTail1);
  const labels = auditLabels(view);
  assertSequence(labels, [...range(1, 5, (n) => `N${n}`), ...range(1, 100, (n) => `L${n}`)], "audit auto-refresh #1 view");
  assertUnique(labels, "audit auto-refresh #1 labels");
  assertUnique(view.map((item) => item.id), "audit auto-refresh #1 ids");
  assert(labels.length === 105, `audit length=${labels.length}`);
  for (const gap of range(46, 50, (n) => `L${n}`)) assert(labels.includes(gap), `audit gap item ${gap} missing`);
  assert(labels.indexOf("L45") === 49 && labels.indexOf("L46") === 50 && labels.indexOf("L100") === 104, "audit boundary positions");
});
let auditTail2;
let auditLiveFirst2;
check("AUD-05", "审计回归②：tail 已存在时 loadMore 用 tail 的 C2（不是 first.nextCursor C1'）；用 C2 拉 L101..L150 追加，tail 不混入 N 条目", () => {
  const cursor = resolveAuditNextCursor(auditTail1, C.live1);
  assert(cursor === C.c2 && cursor !== C.live1, `audit cursor must be C2, got ${cursor}`);
  const page2 = { items: LAudit(101, 150), nextCursor: C.c3 };
  auditTail2 = appendLoadedAuditTail(auditTail1, auditLiveFirst1, page2);
  assertSequence(auditLabels(auditTail2.items), range(1, 150, (n) => `L${n}`), "audit tail after C2 page");
  assert(auditTail2.nextCursor === C.c3, `audit tail2 cursor=${auditTail2.nextCursor}`);
  const view = buildAuditViewItems(auditLiveFirst1, auditTail2);
  assertSequence(auditLabels(view), [...range(1, 5, (n) => `N${n}`), ...range(1, 150, (n) => `L${n}`)], "audit view after C2 page");
  assertUnique(auditLabels(view), "audit view after C2 page");
  assertUnique(view.map((item) => item.id), "audit ids after C2 page");
  assert(auditLabels(view).length === 155, `audit length=${auditLabels(view).length}`);
});
let auditTail3;
let auditLiveFirst3;
check("AUD-06", "审计回归③：多轮自动刷新/多次 loadMore 后已加载集合单调不丢；C3 拉 L151..L200（nextCursor=null）；第三轮后为 P1..P2 + M1..M3 + N1..N5 + L1..L200 共 210 条", () => {
  auditLiveFirst2 = [...MAudit(1, 3), ...NAudit(1, 5), ...LAudit(1, 42)];
  const view2 = buildAuditViewItems(auditLiveFirst2, auditTail2);
  const labels2 = auditLabels(view2);
  assertSequence(labels2, [...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 150, (n) => `L${n}`)], "audit view after auto refresh #2");
  assertUnique(labels2, "audit view after auto refresh #2");
  assertUnique(view2.map((item) => item.id), "audit ids after auto refresh #2");

  const cursor3 = resolveAuditNextCursor(auditTail2, C.live2);
  assert(cursor3 === C.c3, `audit third cursor must be C3, got ${cursor3}`);
  const page3 = { items: LAudit(151, 200), nextCursor: null };
  auditTail3 = appendLoadedAuditTail(auditTail2, auditLiveFirst2, page3);
  assertSequence(auditLabels(auditTail3.items), range(1, 200, (n) => `L${n}`), "audit tail after C3 page");
  assert(auditTail3.nextCursor === null, "audit tail3.nextCursor must be null");
  assert(auditTail1.items.length <= auditTail2.items.length && auditTail2.items.length <= auditTail3.items.length, "audit tail sizes monotonic");
  assertSequence(auditLabels(auditTail3.items).slice(0, 100), auditLabels(auditTail1.items), "audit tail3 keeps tail1 prefix");
  assertSequence(auditLabels(auditTail3.items).slice(0, 150), auditLabels(auditTail2.items), "audit tail3 keeps tail2 prefix");
  const view3 = buildAuditViewItems(auditLiveFirst2, auditTail3);
  const labels3 = auditLabels(view3);
  assertSequence(labels3, [...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 200, (n) => `L${n}`)], "audit view after C3 page");
  assertUnique(labels3, "audit view after C3 page");
  assertUnique(view3.map((item) => item.id), "audit ids after C3 page");
  assert(labels3.length === 208, `audit length=${labels3.length}`);
  assert(resolveAuditNextCursor(auditTail3, C.live2) === null, "tail exists + tail.nextCursor=null => no fallback to first.nextCursor");

  auditLiveFirst3 = [...PAudit(1, 2), ...MAudit(1, 3), ...NAudit(1, 5), ...LAudit(1, 40)];
  const view4 = buildAuditViewItems(auditLiveFirst3, auditTail3);
  const labels4 = auditLabels(view4);
  assertSequence(labels4, [...range(1, 2, (n) => `P${n}`), ...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 200, (n) => `L${n}`)], "audit view after auto refresh #3");
  assertUnique(labels4, "audit view after auto refresh #3");
  assertUnique(view4.map((item) => item.id), "audit ids after auto refresh #3");
  assert(labels4.length === 210, `audit length=${labels4.length}`);
  assertSubset(labels3, labels4, "audit auto refresh #3 must keep all loaded items");
  assertSubset(auditLabels(buildAuditViewItems(auditLiveFirst1, auditTail1)), labels4, "audit view after #3 keeps regression① set");
  assertSequence(auditLabels(auditTail3.items), range(1, 200, (n) => `L${n}`), "audit tail unchanged by auto refresh");
});
check("AUD-07", "审计去重：cursor 页与 tail 重叠条目按 id 去重；自动刷新与 tail 重叠的 L1..L45 只保留一次", () => {
  const overlapPage = { items: LAudit(90, 110), nextCursor: "A4" };
  const tail = appendLoadedAuditTail(auditTail1, auditLiveFirst1, overlapPage);
  assertSequence(auditLabels(tail.items), range(1, 110, (n) => `L${n}`), "audit overlap tail");
  assertUnique(auditLabels(tail.items), "audit overlap tail labels");
  assertUnique(tail.items.map((item) => item.id), "audit overlap tail ids");
  const view = buildAuditViewItems(auditLiveFirst1, tail);
  assertUnique(view.map((item) => item.id), "audit overlap view ids");
  assert(auditLabels(view).length === 115, `audit overlap view length=${auditLabels(view).length}`);
});
check("AUD-08", "审计回归④：手动刷新成功清空 tail（仅最新第一页 50 条，cursor 取新 first.nextCursor）；失败保留旧 tail（210 条历史不丢，nextCursor 仍为 null）", () => {
  assert(resolveAuditTailAfterManualRefresh(auditTail3, true) === null, "audit success clears tail");
  const latestFirst = [...PAudit(1, 2), ...MAudit(1, 3), ...NAudit(1, 5), ...LAudit(1, 40)];
  const viewSuccess = buildAuditViewItems(latestFirst, resolveAuditTailAfterManualRefresh(auditTail3, true));
  assertSequence(auditLabels(viewSuccess), auditLabels(latestFirst), "audit view after manual refresh success = live first only");
  assert(auditLabels(viewSuccess).length === 50, `audit view success length=${auditLabels(viewSuccess).length}`);
  assert(resolveAuditNextCursor(null, "A1'''-fresh") === "A1'''-fresh", "audit cursor after tail cleared comes from fresh first");

  const kept = resolveAuditTailAfterManualRefresh(auditTail3, false);
  assert(kept === auditTail3, "audit failure keeps tail object");
  const viewFailure = buildAuditViewItems(latestFirst, kept);
  const labelsFailure = auditLabels(viewFailure);
  assertSequence(labelsFailure, [...range(1, 2, (n) => `P${n}`), ...range(1, 3, (n) => `M${n}`), ...range(1, 5, (n) => `N${n}`), ...range(1, 200, (n) => `L${n}`)], "audit view after manual refresh failure");
  assert(labelsFailure.length === 210 && new Set(labelsFailure).size === 210, "audit failure view keeps 210 unique labels");
  assertUnique(viewFailure.map((item) => item.id), "audit failure view ids unique");
  assert(resolveAuditNextCursor(kept, "A1'''-fresh") === null, "with kept exhausted tail, hasMore stays false");
});

const failed = results.filter((item) => !item.ok);
const output = {
  suite: "t60-fe3-selfcheck-pure",
  focus: "F-01 tail pagination (logs + audit) — deterministic regressions ①–④",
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