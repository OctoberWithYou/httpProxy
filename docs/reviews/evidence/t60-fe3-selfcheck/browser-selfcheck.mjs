// t60 WP-FE-3 repair self-check — real browser integration (Edge headless + cached playwright-core, no new project deps).
// Verifies with an in-process programmable mock backend + static web/out:
//   F-01 tail pagination regression ①–④ on BOTH /logs and /audit:
//     ① L1..L50 -> loadMore(L51..L100, C2) -> auto refresh first page N1..N5,L1..L45 -> merged N1..N5+L1..L100 (105, no dup/gap incl. L46..L50)
//     ② next loadMore uses C2 (NOT the shifted first page's C1') -> L101..L150 appended (155)
//     ③ more auto refresh (M, P) + more loadMore (C3, nextCursor=null) -> 208 then 210 items, loaded set monotonic, no load-more fallback after tail cursor exhausted
//     ④ manual refresh failure keeps tail (210 rows preserved + error banner); manual refresh success clears tail (latest first page 50 rows, load-more available again)
//   Observational fixes: keyword cleared to empty applies immediately (< 400ms debounce; measured); audit collapsed detail buttons have no aria-controls (expanded has it + panel).
// Run after building web/out:  node docs/reviews/evidence/t60-fe3-selfcheck/browser-selfcheck.mjs
// Env: PLAYWRIGHT_CORE_PATH optional; default cached playwright-core path. PORT optional (default 0 = random).
// Output: JSON to stdout; PASS/FAIL lines to stderr; exit 0 iff all checks pass.

import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const newRoot = path.resolve(scriptDir, "../../../..");
const webRoot = path.join(newRoot, "web");
const OUT_ROOT = path.join(webRoot, "out");
const CSRF = "csrf-test";
const PLAYWRIGHT_CORE =
  process.env.PLAYWRIGHT_CORE_PATH ||
  "D:/CDriveCache/npm-cache/_npx/b48a3ddefa030334/node_modules/playwright-core/index.mjs";
if (!fs.existsSync(path.join(OUT_ROOT, "logs.html")) || !fs.existsSync(path.join(OUT_ROOT, "audit.html"))) {
  console.error("web/out missing logs.html/audit.html — run `npm run build` in new/web first.");
  process.exit(2);
}
const { chromium } = await import(pathToFileURL(PLAYWRIGHT_CORE).href);

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const BASE_MS = Date.UTC(2026, 0, 1, 0, 0, 0);
const isoAt = (n) => new Date(BASE_MS - n * 1000).toISOString();
const pad2 = (n) => String(n).padStart(2, "0");
function fmtLocal(iso) {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return "—";
  return `${d.getFullYear()}-${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
}

// ---- deterministic fixtures ----
const range = (from, to, make) => Array.from({ length: to - from + 1 }, (_, index) => make(from + index));
const mkLog = (label, n) => ({
  ts: isoAt(n),
  level: "info",
  module: label === "L7" ? "needle-xyz" : "app",
  message: label,
  instanceId: null,
  requestId: null,
  clientId: null,
});
const LLogs = (a, b) => range(a, b, (n) => mkLog(`L${n}`, n));
const NLogs = (a, b) => range(a, b, (n) => mkLog(`N${n}`, 10000 + n));
const MLogs = (a, b) => range(a, b, (n) => mkLog(`M${n}`, 20000 + n));
const PLogs = (a, b) => range(a, b, (n) => mkLog(`P${n}`, 30000 + n));
const mkAudit = (label, id) => ({
  id,
  ts: isoAt(id),
  actor: "admin",
  sourceIp: "127.0.0.1",
  action: "auth.logout",
  target: `obj-${label}`,
  result: "success",
  detail: { note: label === "L7" ? "needle-xyz L7" : label },
});
const LAudit = (a, b) => range(a, b, (n) => mkAudit(`L${n}`, 1000 + n));
const NAudit = (a, b) => range(a, b, (n) => mkAudit(`N${n}`, 10000 + n));
const MAudit = (a, b) => range(a, b, (n) => mkAudit(`M${n}`, 20000 + n));
const PAudit = (a, b) => range(a, b, (n) => mkAudit(`P${n}`, 30000 + n));
const expectedLabels = (...groups) => groups.flatMap(([prefix, from, to]) => range(from, to, (n) => `${prefix}${n}`));

let state;
function state_reset() {
  state = {
    failLogs: false,
    failAudit: false,
    logCalls: [],
    auditCalls: [],
    logFirst: { items: LLogs(1, 50), nextCursor: "log-C1" },
    logCursorPages: new Map([
      ["log-C1", { items: LLogs(51, 100), nextCursor: "log-C2" }],
      ["log-C2", { items: LLogs(101, 150), nextCursor: "log-C3" }],
      ["log-C3", { items: LLogs(151, 200), nextCursor: null }],
    ]),
    auditFirst: { items: LAudit(1, 50), nextCursor: "aud-C1" },
    auditCursorPages: new Map([
      ["aud-C1", { items: LAudit(51, 100), nextCursor: "aud-C2" }],
      ["aud-C2", { items: LAudit(101, 150), nextCursor: "aud-C3" }],
      ["aud-C3", { items: LAudit(151, 200), nextCursor: null }],
    ]),
  };
}
state_reset();

function sendJson(res, status, body) {
  const text = JSON.stringify(body);
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8", "Content-Length": Buffer.byteLength(text) });
  res.end(text);
}
function sendError(res, status, code, message, details = undefined) {
  const error = { code, message };
  if (details !== undefined) error.details = details;
  return sendJson(res, status, { error });
}
const MIME = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".txt": "text/plain; charset=utf-8", ".json": "application/json; charset=utf-8", ".ico": "image/x-icon", ".svg": "image/svg+xml", ".woff2": "font/woff2" };

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  const pathname = decodeURIComponent(url.pathname);
  const method = req.method || "GET";
  if (pathname.startsWith("/api/")) {
    if (pathname === "/api/auth/session") return sendJson(res, 200, { authenticated: true, user: { username: "admin", role: "admin" }, csrfToken: CSRF, expiresAt: new Date(Date.now() + 43200000).toISOString() });
    if (pathname === "/api/auth/logout") { res.writeHead(204); res.end(); return; }
    if (pathname === "/api/instances" && method === "GET") return sendJson(res, 200, { items: [{ id: "11111111-1111-4111-8111-111111111111", name: "api-a" }, { id: "22222222-2222-4222-8222-222222222222", name: "api-b" }] });

    if (pathname === "/api/logs" && method === "GET") {
      const limit = url.searchParams.get("limit");
      const cursor = url.searchParams.get("cursor");
      const q = url.searchParams.get("q");
      state.logCalls.push({ limit, cursor, q });
      if (state.failLogs) return sendError(res, 500, "INTERNAL_ERROR", "模拟的日志读取失败");
      if (cursor !== null) {
        const page = state.logCursorPages.get(cursor);
        if (!page) return sendError(res, 422, "INVALID_CURSOR", "cursor 非法或已失效", [{ field: "cursor", message: "cursor 非法或已失效" }]);
        return sendJson(res, 200, page);
      }
      if (q) {
        const needle = q.toLowerCase();
        const items = state.logFirst.items.filter((item) => item.message.toLowerCase().includes(needle) || item.module.toLowerCase().includes(needle));
        return sendJson(res, 200, { items, nextCursor: null });
      }
      return sendJson(res, 200, state.logFirst);
    }
    if (pathname === "/api/audit" && method === "GET") {
      const limit = url.searchParams.get("limit");
      const cursor = url.searchParams.get("cursor");
      const q = url.searchParams.get("q");
      state.auditCalls.push({ limit, cursor, q });
      if (state.failAudit) return sendError(res, 500, "INTERNAL_ERROR", "模拟的审计记录读取失败");
      if (cursor !== null) {
        const page = state.auditCursorPages.get(cursor);
        if (!page) return sendError(res, 422, "INVALID_CURSOR", "cursor 非法或已失效", [{ field: "cursor", message: "cursor 非法或已失效" }]);
        return sendJson(res, 200, page);
      }
      if (q) {
        const needle = q.toLowerCase();
        const items = state.auditFirst.items.filter((item) => `${item.action}\n${item.target}\n${item.actor}\n${JSON.stringify(item.detail)}`.toLowerCase().includes(needle));
        return sendJson(res, 200, { items, nextCursor: null });
      }
      return sendJson(res, 200, state.auditFirst);
    }
    return sendError(res, 404, "NOT_FOUND", "接口不存在");
  }

  // static export + dotted RSC payload mapping
  const rel = pathname === "/" ? "/index.html" : pathname;
  const candidates = [];
  if (rel.endsWith("/")) candidates.push(rel + "index.html");
  candidates.push(rel, rel + ".html");
  let file = null;
  const rootNorm = path.resolve(OUT_ROOT);
  for (const c of candidates) {
    const p = path.resolve(OUT_ROOT, "." + c);
    if (!p.startsWith(rootNorm)) continue;
    if (fs.existsSync(p) && fs.statSync(p).isFile()) { file = p; break; }
  }
  if (!file) {
    const dotted = pathname.match(/^(.*\/)(__next\.[^.]+)\.(.+)$/);
    if (dotted) {
      const hasTxt = dotted[3].endsWith(".txt");
      const base = hasTxt ? dotted[3].slice(0, -4) : dotted[3];
      const candidate = path.resolve(OUT_ROOT, "." + dotted[1] + dotted[2] + "/" + base.replace(/\./g, "/") + (hasTxt ? ".txt" : ""));
      const rootSafe = path.resolve(OUT_ROOT) + path.sep;
      if (candidate.startsWith(rootSafe) && fs.existsSync(candidate) && fs.statSync(candidate).isFile()) file = candidate;
    }
  }
  if (!file && pathname.includes("__next.")) { res.writeHead(404, { "Content-Type": "text/plain" }); res.end("not found"); return; }
  if (!file) { const fallback = path.join(OUT_ROOT, "index.html"); if (fs.existsSync(fallback)) file = fallback; }
  if (!file) { res.writeHead(404, { "Content-Type": "text/plain" }); res.end("not found"); return; }
  const ext = path.extname(file).toLowerCase();
  res.writeHead(200, { "Content-Type": MIME[ext] ?? "application/octet-stream", "Cache-Control": "no-store" });
  fs.createReadStream(file).pipe(res);
});
await new Promise((resolve) => server.listen(Number(process.env.PORT || 0), "127.0.0.1", resolve));
const APP = `http://127.0.0.1:${server.address().port}`;

// ===========================================================================
// browser harness
// ===========================================================================
const checks = [];
const info = {};
const pageErrors = [];
const externalRequests = [];
const consoleErrors = [];
function check(id, name, ok, detail) {
  checks.push({ id, name, ok: Boolean(ok), detail });
  console.error(`${ok ? "PASS" : "FAIL"} ${id} ${name}${ok ? "" : ` :: ${JSON.stringify(detail)}`}`);
}
async function waitFor(predicate, timeout = 8000, interval = 120) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    try { if (await predicate()) return Date.now() - start; } catch { /* retry */ }
    await sleep(interval);
  }
  return null;
}

let browser;
try {
  browser = await chromium.launch({ channel: "msedge", headless: true });
  const context = await browser.newContext({ viewport: { width: 1366, height: 900 }, ignoreHTTPSErrors: true });
  const page = await context.newPage();
  page.setDefaultTimeout(8000);
  page.on("pageerror", (error) => pageErrors.push(String(error)));
  page.on("console", (msg) => { if (msg.type() === "error") consoleErrors.push(msg.text()); });
  page.on("request", (request) => {
    const url = request.url();
    if (!url.startsWith(APP + "/") && !url.startsWith("data:") && url !== APP) externalRequests.push(url);
  });

  // =====================================================================
  // LOGS
  // =====================================================================
  const logLabelsDom = () =>
    page.evaluate(() =>
      Array.from(document.querySelectorAll("table tbody tr")).map((tr) => tr.querySelector("td:nth-child(5) > div")?.innerText.trim() ?? ""),
    );
  const logCursorCalls = () => state.logCalls.filter((c) => c.cursor !== null).map((c) => c.cursor);
  const errorBannerText = async () => ((await page.locator(".error-banner").count()) > 0 ? page.locator(".error-banner").first().innerText() : "");

  await page.goto(`${APP}/logs`, { waitUntil: "load" });
  await page.getByRole("heading", { name: "运行日志", level: 1 }).waitFor();
  await page.locator("table tbody tr").first().waitFor();
  await page.waitForTimeout(250);

  const firstRow = await page.evaluate(() => {
    const tr = document.querySelector("table tbody tr");
    if (!tr) return null;
    const tds = Array.from(tr.querySelectorAll("td"));
    return { time: tds[0]?.innerText.trim(), iso: tr.querySelector("time")?.getAttribute("datetime"), level: tds[1]?.innerText.trim(), module: tds[2]?.innerText.trim(), message: tds[3]?.innerText.trim() + "|" + (tds[4]?.querySelector("div")?.innerText.trim() ?? ""), cells: tds.length };
  });
  let labels = await logLabelsDom();
  check("LOG-SMOKE", "日志页基线：5 列、首行 L1、时间本地=datetime、INFO 信息徽标、50 行、加载更多可用、自动刷新勾选", firstRow?.cells === 5 && labels.length === 50 && labels[0] === "L1" && labels[49] === "L50" && firstRow?.time === fmtLocal(firstRow.iso) && firstRow?.level === "INFO 信息" && firstRow?.module === "app" && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 1 && (await page.locator("#logs-auto-refresh").isChecked()), firstRow);

  // keyword clear-to-empty applies immediately (no 400ms debounce)
  await page.locator("#logs-keyword").fill("needle-xyz");
  const kwApplied = await waitFor(async () => (await logLabelsDom()).length === 1 && (await logLabelsDom())[0] === "L7" && state.logCalls.some((c) => c.q === "needle-xyz"), 3000, 40);
  const kwLabel = await logLabelsDom();
  const clearBefore = state.logCalls.length;
  const clearStart = Date.now();
  await page.locator("#logs-keyword").fill("");
  const clearSeen = await waitFor(async () => (await logLabelsDom()).length === 50 && state.logCalls.slice(clearBefore).some((c) => c.q === null), 3000, 15);
  const clearMs = Date.now() - clearStart;
  info.logsKeywordClearMs = clearMs;
  check("LOG-KW", "日志关键字：输入 needle-xyz 防抖后仅 L7（module=needle-xyz）；清空输入立即（<380ms，无需等待 400ms 防抖）恢复全部 50 行并发起 q=null 请求", kwApplied !== null && kwLabel.length === 1 && kwLabel[0] === "L7" && clearSeen !== null && clearMs < 380 && (await page.locator("#logs-keyword").inputValue()) === "", { kwApplied, clearMs });
  await page.waitForTimeout(120);

  // ① first loadMore (C1) then auto refresh N
  await page.getByRole("button", { name: "加载更多", exact: true }).click();
  const lm1 = await waitFor(async () => (await logLabelsDom()).length === 100 && logCursorCalls().length === 1, 5000, 80);
  labels = await logLabelsDom();
  check("LOG-LM1", "日志首次加载更多：使用 C1（log-C1）→ 追加 L51..L100，共 100 行唯一（L1..L100）", lm1 !== null && JSON.stringify(logCursorCalls()) === JSON.stringify(["log-C1"]) && labels.join("|") === expectedLabels(["L", 1, 100]).join("|") && new Set(labels).size === 100, { cursors: logCursorCalls(), count: labels.length });

  state.logFirst = { items: [...NLogs(1, 5), ...LLogs(1, 45)], nextCursor: "log-live-1" };
  const auto1 = await waitFor(async () => { const l = await logLabelsDom(); return l.length === 105 && l[0] === "N1"; }, 8000, 100);
  labels = await logLabelsDom();
  info.logsAutoRefresh1Ms = auto1;
  check("LOG-A1", "日志回归①：自动刷新第一页变为 N1..N5,L1..L45 后，页面为 N1..N5 + L1..L100 共 105 行，无重复/缺口，L46..L50 全部仍在", auto1 !== null && labels.join("|") === expectedLabels(["N", 1, 5], ["L", 1, 100]).join("|") && new Set(labels).size === 105 && ["L46", "L47", "L48", "L49", "L50"].every((x) => labels.includes(x)) && (await page.locator(".error-banner").count()) === 0, { auto1, count: labels.length, head: labels.slice(0, 8), around: labels.slice(48, 57) });

  // ② second loadMore must use C2 (not log-live-1) -> L101..L150
  await page.getByRole("button", { name: "加载更多", exact: true }).click();
  const lm2 = await waitFor(async () => (await logLabelsDom()).length === 155 && logCursorCalls().length === 2, 5000, 80);
  labels = await logLabelsDom();
  check("LOG-LM2", "日志回归②：自动刷新后再次加载更多仍使用 tail 的 C2（log-C2，不是新的 first.nextCursor log-live-1）→ 追加 L101..L150，共 155 行唯一", lm2 !== null && JSON.stringify(logCursorCalls()) === JSON.stringify(["log-C1", "log-C2"]) && !logCursorCalls().includes("log-live-1") && labels.join("|") === expectedLabels(["N", 1, 5], ["L", 1, 150]).join("|") && new Set(labels).size === 155 && (await page.locator(".error-banner").count()) === 0, { cursors: logCursorCalls(), count: labels.length });

  // ③ second auto refresh (M), third loadMore (C3 -> null), third auto refresh (P)
  state.logFirst = { items: [...MLogs(1, 3), ...NLogs(1, 5), ...LLogs(1, 42)], nextCursor: "log-live-2" };
  const auto2 = await waitFor(async () => { const l = await logLabelsDom(); return l.length === 158 && l[0] === "M1"; }, 8000, 100);
  labels = await logLabelsDom();
  check("LOG-A2", "日志回归③-1：第二轮自动刷新（M1..M3,N1..N5,L1..L42）后为 M1..M3 + N1..N5 + L1..L150 共 158 行，已加载集合单调不丢", auto2 !== null && labels.join("|") === expectedLabels(["M", 1, 3], ["N", 1, 5], ["L", 1, 150]).join("|") && new Set(labels).size === 158, { auto2, count: labels.length });

  await page.getByRole("button", { name: "加载更多", exact: true }).click();
  const lm3 = await waitFor(async () => (await logLabelsDom()).length === 208 && logCursorCalls().length === 3, 5000, 80);
  labels = await logLabelsDom();
  check("LOG-LM3", "日志回归③-2：第三次加载更多使用 C3（log-C3）→ 追加 L151..L200（nextCursor=null），共 208 行唯一，加载更多按钮消失、显示已显示全部日志", lm3 !== null && JSON.stringify(logCursorCalls()) === JSON.stringify(["log-C1", "log-C2", "log-C3"]) && labels.join("|") === expectedLabels(["M", 1, 3], ["N", 1, 5], ["L", 1, 200]).join("|") && new Set(labels).size === 208 && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 0 && (await page.locator("section.card").innerText()).includes("已显示全部日志"), { cursors: logCursorCalls(), count: labels.length });

  state.logFirst = { items: [...PLogs(1, 2), ...MLogs(1, 3), ...NLogs(1, 5), ...LLogs(1, 40)], nextCursor: "log-live-3" };
  const auto3 = await waitFor(async () => { const l = await logLabelsDom(); return l.length === 210 && l[0] === "P1"; }, 8000, 100);
  labels = await logLabelsDom();
  check("LOG-A3", "日志回归③-3：第三轮自动刷新后为 P1..P2 + M1..M3 + N1..N5 + L1..L200 共 210 行唯一；tail 游标已耗尽时仍不加载更多（不误用 first.nextCursor log-live-3）、无错误条、无陷阱 cursor 请求", auto3 !== null && labels.join("|") === expectedLabels(["P", 1, 2], ["M", 1, 3], ["N", 1, 5], ["L", 1, 200]).join("|") && new Set(labels).size === 210 && (await page.locator(".error-banner").count()) === 0 && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 0 && JSON.stringify(logCursorCalls()) === JSON.stringify(["log-C1", "log-C2", "log-C3"]), { auto3, count: labels.length, cursors: logCursorCalls() });

  // ④ manual refresh failure keeps tail; success clears tail
  state.failLogs = true;
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  const failShown = await waitFor(async () => (await errorBannerText()).includes("日志加载失败") && (await errorBannerText()).includes("INTERNAL_ERROR"), 6000, 100);
  await page.waitForTimeout(300);
  labels = await logLabelsDom();
  const failBanner = await errorBannerText();
  check("LOG-RF1", "日志回归④-失败：手动刷新 500 → 错误条（日志加载失败 + INTERNAL_ERROR + 重试）；已加载历史完整保留（仍 210 行唯一，含 L1..L200），无加载更多按钮", failShown !== null && failBanner.includes("重试") && labels.length === 210 && new Set(labels).size === 210 && expectedLabels(["P", 1, 2], ["M", 1, 3], ["N", 1, 5], ["L", 1, 200]).join("|") === labels.join("|") && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 0, { banner: failBanner.replace(/\s+/g, " ").slice(0, 140), count: labels.length });

  state.failLogs = false;
  await page.locator(".error-banner").getByRole("button", { name: "重试", exact: true }).click();
  const refOk = await waitFor(async () => (await page.locator(".error-banner").count()) === 0 && (await logLabelsDom()).length === 50, 6000, 100);
  await page.waitForTimeout(200);
  labels = await logLabelsDom();
  const latestFirstLogs = expectedLabels(["P", 1, 2], ["M", 1, 3], ["N", 1, 5], ["L", 1, 40]);
  check("LOG-RF2", "日志回归④-成功：清除失败后点击重试 → 错误条消失，tail 清空、回到最新第一页 50 行（P1..L40）；加载更多按钮重新出现、页脚提示还有更早日志", refOk !== null && labels.join("|") === latestFirstLogs.join("|") && new Set(labels).size === 50 && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 1 && (await page.locator("section.card").innerText()).includes("已加载 50 条") && (await page.locator("section.card").innerText()).includes("还有更早日志"), { count: labels.length });

  // =====================================================================
  // AUDIT
  // =====================================================================
  const auditDom = () =>
    page.evaluate(() =>
      Array.from(document.querySelectorAll("table tbody tr[data-audit-id]")).map((tr) => ({
        id: tr.getAttribute("data-audit-id") ?? "",
        label: (tr.querySelector("td:nth-child(5) code")?.innerText.trim() ?? "").replace(/^obj-/, ""),
      })),
    );
  const auditLabelsDom = async () => (await auditDom()).map((row) => row.label);
  const auditCursorCalls = () => state.auditCalls.filter((c) => c.cursor !== null).map((c) => c.cursor);

  await page.goto(`${APP}/audit`, { waitUntil: "load" });
  await page.getByRole("heading", { name: "审计记录", level: 1 }).waitFor();
  await page.locator("table tbody tr[data-audit-id]").first().waitFor();
  await page.waitForTimeout(250);

  const auditBase = await page.evaluate(() => {
    const tr = document.querySelector("table tbody tr[data-audit-id]");
    if (!tr) return null;
    const tds = Array.from(tr.querySelectorAll("td"));
    const btn = tr.querySelector("button[aria-expanded]");
    return {
      cells: tds.length,
      time: tds[0]?.innerText.trim(),
      iso: tr.querySelector("time")?.getAttribute("datetime"),
      actor: tds[1]?.innerText.trim(),
      actionLabel: tds[3]?.querySelector("div")?.innerText.trim(),
      actionRaw: tds[3]?.querySelector("code")?.innerText.trim(),
      target: tds[4]?.innerText.trim(),
      result: tds[5]?.querySelector(".badge")?.innerText.trim(),
      btnText: btn?.textContent?.trim(),
      ariaExpanded: btn?.getAttribute("aria-expanded"),
      ariaControls: btn?.getAttribute("aria-controls"),
      rowAttr: tr.getAttribute("data-audit-id"),
    };
  });
  let arows = await auditDom();
  let alabels = arows.map((r) => r.label);
  check("AUD-SMOKE", "审计页基线：7 列、首行 L1（id=1001）、时间本地=datetime、动作 退出登录/auth.logout、结果 成功、50 行、加载更多可见", auditBase?.cells === 7 && auditBase?.rowAttr === "1001" && alabels.length === 50 && alabels[0] === "L1" && auditBase?.time === fmtLocal(auditBase.iso) && auditBase?.actionLabel === "退出登录" && auditBase?.actionRaw === "auth.logout" && auditBase?.result === "成功" && auditBase?.actor === "admin" && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 1, auditBase);
  check("AUD-ARIA1", "审计折叠态无障碍：展开详情按钮 aria-expanded=false 且不输出 aria-controls（不指向未渲染节点），无详情面板", auditBase?.btnText === "展开详情" && auditBase?.ariaExpanded === "false" && auditBase?.ariaControls === null && (await page.locator("#audit-detail-1001").count()) === 0, auditBase);

  const firstAuditRow = page.locator('table tbody tr[data-audit-id="1001"]');
  await firstAuditRow.getByRole("button", { name: "展开详情", exact: true }).click();
  await page.locator("#audit-detail-1001").waitFor();
  const expandedInfo = await firstAuditRow.evaluate((tr) => {
    const btn = tr.querySelector("button[aria-expanded]");
    return { btnText: btn?.textContent?.trim(), ariaExpanded: btn?.getAttribute("aria-expanded"), ariaControls: btn?.getAttribute("aria-controls") };
  });
  const expandedJson = await page.locator("#audit-detail-1001 pre").innerText();
  check("AUD-ARIA2", "审计展开态：按钮变为收起详情、aria-expanded=true、aria-controls=audit-detail-1001 且面板存在（含格式化 JSON note L1）", expandedInfo.btnText === "收起详情" && expandedInfo.ariaExpanded === "true" && expandedInfo.ariaControls === "audit-detail-1001" && expandedJson.includes('"note": "L1"'), expandedInfo);
  await firstAuditRow.getByRole("button", { name: "收起详情", exact: true }).click();
  await page.waitForTimeout(150);
  const collapsedInfo = await firstAuditRow.evaluate((tr) => {
    const btn = tr.querySelector("button[aria-expanded]");
    return { btnText: btn?.textContent?.trim(), ariaExpanded: btn?.getAttribute("aria-expanded"), ariaControls: btn?.getAttribute("aria-controls") };
  });
  check("AUD-ARIA3", "审计收起后：面板移除，按钮恢复展开详情、aria-expanded=false、aria-controls 移除", collapsedInfo.btnText === "展开详情" && collapsedInfo.ariaExpanded === "false" && collapsedInfo.ariaControls === null && (await page.locator("#audit-detail-1001").count()) === 0, collapsedInfo);

  // keyword clear-to-empty immediate (audit)
  await page.locator("#audit-keyword").fill("needle-xyz");
  const aKw = await waitFor(async () => (await auditLabelsDom()).length === 1 && (await auditLabelsDom())[0] === "L7" && state.auditCalls.some((c) => c.q === "needle-xyz"), 3000, 40);
  const aClearBefore = state.auditCalls.length;
  const aClearStart = Date.now();
  await page.locator("#audit-keyword").fill("");
  const aClearSeen = await waitFor(async () => (await auditLabelsDom()).length === 50 && state.auditCalls.slice(aClearBefore).some((c) => c.q === null), 3000, 15);
  const aClearMs = Date.now() - aClearStart;
  info.auditKeywordClearMs = aClearMs;
  check("AUD-KW", "审计关键字：needle-xyz 防抖后仅 L7（detail JSON 匹配）；清空输入立即（<380ms）恢复 50 行并发起 q=null 请求", aKw !== null && aClearSeen !== null && aClearMs < 380 && (await page.locator("#audit-keyword").inputValue()) === "", { aKw, aClearMs });
  await page.waitForTimeout(120);

  // ① first loadMore (aud-C1) then auto refresh N
  await page.getByRole("button", { name: "加载更多", exact: true }).click();
  const aLm1 = await waitFor(async () => (await auditLabelsDom()).length === 100 && auditCursorCalls().length === 1, 5000, 80);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  check("AUD-LM1", "审计首次加载更多：使用 aud-C1 → 追加 L51..L100（id 1051..1100），共 100 行 100 个唯一 id", aLm1 !== null && JSON.stringify(auditCursorCalls()) === JSON.stringify(["aud-C1"]) && alabels.join("|") === expectedLabels(["L", 1, 100]).join("|") && new Set(arows.map((r) => r.id)).size === 100, { cursors: auditCursorCalls(), count: alabels.length });

  state.auditFirst = { items: [...NAudit(1, 5), ...LAudit(1, 45)], nextCursor: "aud-live-1" };
  const aAuto1 = await waitFor(async () => { const l = await auditLabelsDom(); return l.length === 105 && l[0] === "N1"; }, 8000, 100);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  info.auditAutoRefresh1Ms = aAuto1;
  check("AUD-A1", "审计回归①：自动刷新第一页变为 N1..N5,L1..L45 后，页面为 N1..N5 + L1..L100 共 105 行（105 个唯一 id），无重复/缺口，L46..L50 仍在", aAuto1 !== null && alabels.join("|") === expectedLabels(["N", 1, 5], ["L", 1, 100]).join("|") && new Set(arows.map((r) => r.id)).size === 105 && ["L46", "L47", "L48", "L49", "L50"].every((x) => alabels.includes(x)) && (await page.locator(".error-banner").count()) === 0, { auto1: aAuto1, count: alabels.length, head: alabels.slice(0, 8), around: alabels.slice(48, 57) });

  await page.getByRole("button", { name: "加载更多", exact: true }).click();
  const aLm2 = await waitFor(async () => (await auditLabelsDom()).length === 155 && auditCursorCalls().length === 2, 5000, 80);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  check("AUD-LM2", "审计回归②：自动刷新后再次加载更多仍使用 tail 的 aud-C2（不是 aud-live-1）→ 追加 L101..L150，共 155 行唯一 id", aLm2 !== null && JSON.stringify(auditCursorCalls()) === JSON.stringify(["aud-C1", "aud-C2"]) && !auditCursorCalls().includes("aud-live-1") && alabels.join("|") === expectedLabels(["N", 1, 5], ["L", 1, 150]).join("|") && new Set(arows.map((r) => r.id)).size === 155 && (await page.locator(".error-banner").count()) === 0, { cursors: auditCursorCalls(), count: alabels.length });

  state.auditFirst = { items: [...MAudit(1, 3), ...NAudit(1, 5), ...LAudit(1, 42)], nextCursor: "aud-live-2" };
  const aAuto2 = await waitFor(async () => { const l = await auditLabelsDom(); return l.length === 158 && l[0] === "M1"; }, 8000, 100);
  alabels = await auditLabelsDom();
  check("AUD-A2", "审计回归③-1：第二轮自动刷新（M1..M3,N1..N5,L1..L42）后为 M1..M3 + N1..N5 + L1..L150 共 158 行，已加载集合单调不丢", aAuto2 !== null && alabels.join("|") === expectedLabels(["M", 1, 3], ["N", 1, 5], ["L", 1, 150]).join("|") && (await auditDom()).length === 158, { auto2: aAuto2, count: alabels.length });

  await page.getByRole("button", { name: "加载更多", exact: true }).click();
  const aLm3 = await waitFor(async () => (await auditLabelsDom()).length === 208 && auditCursorCalls().length === 3, 5000, 80);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  check("AUD-LM3", "审计回归③-2：第三次加载更多使用 aud-C3 → 追加 L151..L200（nextCursor=null），共 208 行唯一 id，加载更多按钮消失、已显示全部审计事件", aLm3 !== null && JSON.stringify(auditCursorCalls()) === JSON.stringify(["aud-C1", "aud-C2", "aud-C3"]) && alabels.join("|") === expectedLabels(["M", 1, 3], ["N", 1, 5], ["L", 1, 200]).join("|") && new Set(arows.map((r) => r.id)).size === 208 && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 0 && (await page.locator("section.card").innerText()).includes("已显示全部审计事件"), { cursors: auditCursorCalls(), count: alabels.length });

  state.auditFirst = { items: [...PAudit(1, 2), ...MAudit(1, 3), ...NAudit(1, 5), ...LAudit(1, 40)], nextCursor: "aud-live-3" };
  const aAuto3 = await waitFor(async () => { const l = await auditLabelsDom(); return l.length === 210 && l[0] === "P1"; }, 8000, 100);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  check("AUD-A3", "审计回归③-3：第三轮自动刷新后为 P1..P2 + M1..M3 + N1..N5 + L1..L200 共 210 行唯一 id；tail 游标耗尽后不加载更多（不误用 aud-live-3）、无错误条、无陷阱 cursor 请求", aAuto3 !== null && alabels.join("|") === expectedLabels(["P", 1, 2], ["M", 1, 3], ["N", 1, 5], ["L", 1, 200]).join("|") && new Set(arows.map((r) => r.id)).size === 210 && (await page.locator(".error-banner").count()) === 0 && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 0 && JSON.stringify(auditCursorCalls()) === JSON.stringify(["aud-C1", "aud-C2", "aud-C3"]), { auto3: aAuto3, count: alabels.length, cursors: auditCursorCalls() });

  // ④ audit manual refresh failure keeps tail; success clears tail
  state.failAudit = true;
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  const aFailShown = await waitFor(async () => { const t = await errorBannerText(); return t.includes("审计记录加载失败") && t.includes("INTERNAL_ERROR"); }, 6000, 100);
  await page.waitForTimeout(300);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  const aFailBanner = await errorBannerText();
  check("AUD-RF1", "审计回归④-失败：手动刷新 500 → 错误条（审计记录加载失败 + INTERNAL_ERROR + 重试）；已加载历史完整保留（仍 210 行 210 唯一 id，含 L1..L200），无加载更多按钮", aFailShown !== null && aFailBanner.includes("重试") && alabels.length === 210 && new Set(arows.map((r) => r.id)).size === 210 && expectedLabels(["P", 1, 2], ["M", 1, 3], ["N", 1, 5], ["L", 1, 200]).join("|") === alabels.join("|") && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 0, { banner: aFailBanner.replace(/\s+/g, " ").slice(0, 140), count: alabels.length });

  state.failAudit = false;
  await page.locator(".error-banner").getByRole("button", { name: "重试", exact: true }).click();
  const aRefOk = await waitFor(async () => (await page.locator(".error-banner").count()) === 0 && (await auditLabelsDom()).length === 50, 6000, 100);
  await page.waitForTimeout(200);
  arows = await auditDom();
  alabels = arows.map((r) => r.label);
  const latestFirstAudit = expectedLabels(["P", 1, 2], ["M", 1, 3], ["N", 1, 5], ["L", 1, 40]);
  check("AUD-RF2", "审计回归④-成功：清除失败后点击重试 → 错误条消失，tail 清空、回到最新第一页 50 行（P1..L40，50 唯一 id）；加载更多按钮重新出现、提示还有更早事件", aRefOk !== null && alabels.join("|") === latestFirstAudit.join("|") && new Set(arows.map((r) => r.id)).size === 50 && (await page.getByRole("button", { name: "加载更多", exact: true }).count()) === 1 && (await page.locator("section.card").innerText()).includes("已加载 50 条") && (await page.locator("section.card").innerText()).includes("还有更早事件"), { count: alabels.length });

  check("GLOBAL-01", "浏览器全程无未捕获 pageerror", pageErrors.length === 0, pageErrors);
  check("GLOBAL-02", "浏览器全程无外部请求（仅同源页面与 /api）", externalRequests.length === 0, externalRequests);
  info.finalLogCursorCalls = logCursorCalls();
  info.finalAuditCursorCalls = auditCursorCalls();
  info.consoleErrors = consoleErrors;
} catch (error) {
  info.fatal = String(error && error.stack ? error.stack : error);
  console.error(`FATAL ${info.fatal.split("\n")[0]}`);
} finally {
  try { await Promise.race([browser ? browser.close() : Promise.resolve(), sleep(4000)]); } catch { /* ignore */ }
  try { await new Promise((resolve) => server.close(resolve)); } catch { /* ignore */ }
}

const failed = checks.filter((c) => !c.ok);
const output = { suite: "t60-fe3-selfcheck-browser", focus: "F-01 tail pagination regressions ①–④ (logs + audit) + keyword-clear & aria-controls observations", node: process.version, generatedAt: new Date().toISOString(), total: checks.length, passed: checks.length - failed.length, failed: failed.length, checks, info };
console.log(JSON.stringify(output, null, 2));
process.exit(failed.length === 0 && !info.fatal ? 0 : 1);
