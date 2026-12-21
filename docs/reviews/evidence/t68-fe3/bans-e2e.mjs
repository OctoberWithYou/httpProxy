// t68 WP-FE-3 TSE independent browser E2E for /bans (evidence-only script; no project deps).
// Uses cached playwright-core + local Edge headless, static web/out + in-process same-origin mock API.
// Verifies: initial loading, five ban display states, temporary countdown ticking, permanent no countdown,
// hot-reload visibility via 5s auto-refresh, pause/resume polling, manual refresh failure/retry keeps rows,
// zero pageerrors and zero external requests.
// Output: JSON to stdout, PASS/FAIL lines to stderr, exit 0 iff all checks pass.
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const newRoot = path.resolve(scriptDir, "../../../..");
const webRoot = path.join(newRoot, "web");
const OUT_ROOT = path.join(webRoot, "out");
const PLAYWRIGHT_CORE =
  process.env.PLAYWRIGHT_CORE_PATH ||
  "D:/CDriveCache/npm-cache/_npx/b48a3ddefa030334/node_modules/playwright-core/index.mjs";
if (!fs.existsSync(path.join(OUT_ROOT, "bans.html"))) {
  console.error("web/out missing bans.html — run `npm run build` in new/web first.");
  process.exit(2);
}
if (!fs.existsSync(PLAYWRIGHT_CORE)) {
  console.error(`playwright-core not found at ${PLAYWRIGHT_CORE}`);
  process.exit(2);
}
const { chromium } = await import(pathToFileURL(PLAYWRIGHT_CORE).href);

const CSRF = "csrf-bans-e2e";
const SERVER_T0 = Date.now();
const ISO = (ms) => new Date(ms).toISOString();
const BASE_AT = ISO(SERVER_T0 - 60_000);
const ONE_M_DUE = ISO(SERVER_T0 + 125_000);
const TEN_M_DUE = ISO(SERVER_T0 + 700_000);
const EXPIRED_DUE = ISO(SERVER_T0 - 60_000);
const HOT_ADDED_AT = ISO(SERVER_T0 + 500);

function initialRecords() {
  return [
    // 1) counting (not banned yet)
    { ip: "10.0.0.1", failedCount: 2, permanent: false, bannedUntil: null, active: false, stage: "counting", updatedAt: BASE_AT },
    // 2) 1-minute ban (active, temporary → countdown)
    { ip: "10.0.0.2", failedCount: 5, permanent: false, bannedUntil: ONE_M_DUE, active: true, stage: "ban_1m", updatedAt: BASE_AT },
    // 3) 10-minute ban (active, temporary → countdown)
    { ip: "10.0.0.3", failedCount: 10, permanent: false, bannedUntil: TEN_M_DUE, active: true, stage: "ban_10m", updatedAt: BASE_AT },
    // 4) permanent ban (no expiry, no countdown)
    { ip: "10.0.0.4", failedCount: 15, permanent: true, bannedUntil: null, active: true, stage: "permanent", updatedAt: BASE_AT },
    // 5) expired temporary ban (keeps stage, active=false)
    { ip: "10.0.0.5", failedCount: 6, permanent: false, bannedUntil: EXPIRED_DUE, active: false, stage: "ban_1m", updatedAt: BASE_AT },
  ];
}

function makeDeferred() {
  let release;
  const promise = new Promise((resolve) => {
    release = resolve;
  });
  return { promise, release: () => release() };
}

const state = {
  records: initialRecords(),
  lastLoadedAt: ISO(SERVER_T0),
  calls: [],
  gate: makeDeferred(),
  heldGate: null,
  gateHeld: 0,
  failNext: false,
  failCount: 0,
};

function sendJson(res, status, body) {
  const text = JSON.stringify(body);
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8", "Content-Length": Buffer.byteLength(text) });
  res.end(text);
}
function sendError(res, status, code, message) {
  return sendJson(res, status, { error: { code, message } });
}
const MIME = {
  ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8",
  ".txt": "text/plain; charset=utf-8", ".json": "application/json; charset=utf-8", ".ico": "image/x-icon",
  ".svg": "image/svg+xml", ".woff2": "font/woff2",
};

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  const pathname = decodeURIComponent(url.pathname);
  const method = req.method || "GET";
  if (pathname.startsWith("/api/")) {
    if (pathname === "/api/auth/session") {
      return sendJson(res, 200, {
        authenticated: true,
        user: { username: "admin", role: "admin" },
        csrfToken: CSRF,
        expiresAt: ISO(Date.now() + 43_200_000),
      });
    }
    if (pathname === "/api/auth/logout") {
      res.writeHead(204);
      res.end();
      return;
    }
    if (pathname === "/api/instances" && method === "GET") return sendJson(res, 200, { items: [] });
    if (pathname === "/api/bans" && method === "GET") {
      const call = { at: Date.now() };
      state.calls.push(call);
      if (state.gate) {
        const gate = state.gate;
        state.gate = null;
        state.heldGate = gate;
        state.gateHeld += 1;
        await gate.promise;
      }
      if (state.failNext) {
        state.failNext = false;
        state.failCount += 1;
        return sendError(res, 500, "INTERNAL_ERROR", "模拟的封禁记录读取失败");
      }
      return sendJson(res, 200, { records: state.records, lastLoadedAt: state.lastLoadedAt });
    }
    return sendError(res, 404, "NOT_FOUND", "接口不存在");
  }

  // Static export + dotted RSC payload mapping (same-origin, read-only from web/out).
  const rel = pathname === "/" ? "/index.html" : pathname;
  const candidates = [];
  if (rel.endsWith("/")) candidates.push(rel + "index.html");
  candidates.push(rel, rel + ".html");
  let file = null;
  const rootNorm = path.resolve(OUT_ROOT);
  for (const c of candidates) {
    const p = path.resolve(OUT_ROOT, "." + c);
    if (!p.startsWith(rootNorm)) continue;
    if (fs.existsSync(p) && fs.statSync(p).isFile()) {
      file = p;
      break;
    }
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
  if (!file && pathname.includes("__next.")) {
    res.writeHead(404, { "Content-Type": "text/plain" });
    res.end("not found");
    return;
  }
  if (!file) {
    const fallback = path.join(OUT_ROOT, "index.html");
    if (fs.existsSync(fallback)) file = fallback;
  }
  if (!file) {
    res.writeHead(404, { "Content-Type": "text/plain" });
    res.end("not found");
    return;
  }
  const ext = path.extname(file).toLowerCase();
  res.writeHead(200, { "Content-Type": MIME[ext] ?? "application/octet-stream", "Cache-Control": "no-store" });
  fs.createReadStream(file).pipe(res);
});
await new Promise((resolve) => server.listen(Number(process.env.PORT || 0), "127.0.0.1", resolve));
const APP = `http://127.0.0.1:${server.address().port}`;

const checks = [];
const info = {};
const pageErrors = [];
const externalRequests = [];
const consoleErrors = [];
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
function check(id, name, ok, detail) {
  checks.push({ id, name, ok: Boolean(ok), detail });
  console.error(`${ok ? "PASS" : "FAIL"} ${id} ${name}${ok ? "" : ` :: ${JSON.stringify(detail)}`}`);
}
async function waitFor(predicate, timeout = 8000, interval = 100) {
  const start = Date.now();
  while (Date.now() - start < timeout) {
    try {
      if (await predicate()) return Date.now() - start;
    } catch {
      /* retry */
    }
    await sleep(interval);
  }
  return null;
}
function parseCountdown(text) {
  const m = String(text).match(/剩余\s+(?:(\d+):)?(\d{2}):(\d{2})/);
  if (!m) return null;
  return Number(m[1] ?? 0) * 3600 + Number(m[2]) * 60 + Number(m[3]);
}

let browser;
try {
  browser = await chromium.launch({ channel: "msedge", headless: true });
  const context = await browser.newContext({ viewport: { width: 1366, height: 900 }, ignoreHTTPSErrors: true });
  const page = await context.newPage();
  page.setDefaultTimeout(9000);
  page.on("pageerror", (error) => pageErrors.push(String(error)));
  page.on("console", (msg) => {
    if (msg.type() === "error") consoleErrors.push(msg.text());
  });
  page.on("request", (request) => {
    const u = request.url();
    if (!u.startsWith(APP + "/") && !u.startsWith("data:") && u !== APP) externalRequests.push(u);
  });

  // --- BANS-01: initial loading spinner while GET /api/bans is held + hot-reload note visible ---
  await page.goto(`${APP}/bans`, { waitUntil: "domcontentloaded" });
  await page.getByRole("heading", { name: "封禁", level: 1 }).waitFor();
  const loadingSeen = await waitFor(async () => (await page.getByText("正在加载封禁记录…", { exact: true }).count()) === 1, 5000, 60);
  const noteText = await page.locator('[role="note"]').innerText();
  const noteOk = noteText.includes("bans.json") && noteText.includes("自动热加载（≤2s）") && noteText.includes("每 5 秒自动刷新");
  state.heldGate?.release();
  const rowsReady = await waitFor(async () => (await page.locator("table tbody tr").count()) === 5, 8000, 100);
  check("BANS-01", "首屏加载：GET /api/bans 挂起时显示「正在加载封禁记录…」；热加载说明 role=note 含 bans.json/自动热加载（≤2s）/每 5 秒自动刷新；释放后显示 5 行", loadingSeen !== null && noteOk && rowsReady !== null && state.gateHeld === 1, { loadingSeen, noteOk, rowsReady, gateHeld: state.gateHeld });

  // --- BANS-02: five display states & expiry/label rules ---
  const row = (ip) => page.locator("table tbody tr").filter({ hasText: ip });
  const rowInfo = async (ip) => {
    const r = row(ip);
    const cells = await r.locator("td").allInnerTexts();
    return { text: (await r.innerText()).replace(/\s+/g, " ").trim(), failed: (cells[1] ?? "").trim(), status: (cells[2] ?? "").trim(), expiry: (cells[3] ?? "").replace(/\s+/g, " ").trim() };
  };
  const r1 = await rowInfo("10.0.0.1");
  const r2 = await rowInfo("10.0.0.2");
  const r3 = await rowInfo("10.0.0.3");
  const r4 = await rowInfo("10.0.0.4");
  const r5 = await rowInfo("10.0.0.5");
  check("BANS-02", "五状态①计数中：10.0.0.1 failedCount=2、状态「计数中」、到期列「尚未封禁」无倒计时", r1.failed === "2" && r1.status === "计数中" && r1.expiry.includes("尚未封禁") && !r1.expiry.includes("剩余") && !r1.expiry.includes("到期："), r1);
  check("BANS-03", "五状态②1 分钟封禁中：10.0.0.2 failedCount=5、状态「1 分钟封禁中」、显示到期时间+「剩余 mm:ss」", r2.failed === "5" && r2.status === "1 分钟封禁中" && r2.expiry.includes("到期：") && /剩余\s+\d{2}:\d{2}/.test(r2.expiry), r2);
  check("BANS-04", "五状态③10 分钟封禁中：10.0.0.3 failedCount=10、状态「10 分钟封禁中」、显示到期时间+剩余倒计时", r3.failed === "10" && r3.status === "10 分钟封禁中" && r3.expiry.includes("到期：") && /剩余\s+\d{2}:\d{2}/.test(r3.expiry), r3);
  check("BANS-05", "五状态④永久封禁：10.0.0.4 failedCount=15、状态「永久封禁」、到期列「无到期时间」、无「到期：」/无「剩余」倒计时", r4.failed === "15" && r4.status === "永久封禁" && r4.expiry.includes("无到期时间") && !r4.expiry.includes("到期：") && !r4.expiry.includes("剩余"), r4);
  check("BANS-06", "五状态⑤已到期：10.0.0.5 failedCount=6、状态「已到期」、显示原到期时间+「已到期」、无倒计时", r5.failed === "6" && r5.status === "已到期" && r5.expiry.includes("到期：") && r5.expiry.includes("已到期") && !r5.expiry.includes("剩余"), r5);

  // --- BANS-07: local 1s countdown ticks down without server polling ---
  const before = parseCountdown(r2.expiry);
  const callsBeforeTick = state.calls.length;
  await sleep(2300);
  const afterInfo = await rowInfo("10.0.0.2");
  const after = parseCountdown(afterInfo.expiry);
  const callsDuringTick = state.calls.length;
  check("BANS-07", "临时封禁倒计时每秒本地递减（不发请求）：1 分钟封禁剩余秒数 2.3s 后减少 1..3 秒，期间 /api/bans 调用数不变", before !== null && after !== null && before - after >= 1 && before - after <= 3 && callsDuringTick === callsBeforeTick, { before, after, callsBeforeTick, callsDuringTick, beforeText: r2.expiry, afterText: afterInfo.expiry });

  // --- BANS-08: hot-reload visibility via 5s auto refresh (new record appears without manual action) ---
  await sleep(400); // settle any in-flight poll from countdown window
  const callsBeforeHot = state.calls.length;
  state.records = [...state.records, { ip: "10.0.0.6", failedCount: 3, permanent: false, bannedUntil: null, active: false, stage: "counting", updatedAt: HOT_ADDED_AT }];
  state.lastLoadedAt = HOT_ADDED_AT;
  const hotWait = await waitFor(async () => (await page.locator("table tbody tr").count()) === 6 && (await row("10.0.0.6").count()) === 1, 9000, 120);
  const callsAfterHot = state.calls.length;
  const r6 = await rowInfo("10.0.0.6");
  const subtitle = (await page.locator("#bans-list-title").locator("xpath=following-sibling::p[1]").innerText()).replace(/\s+/g, " ");
  const hotCallGap = callsBeforeHot > 0 ? state.calls[Math.min(callsBeforeHot, state.calls.length - 1)].at - state.calls[callsBeforeHot - 1].at : null;
  info.hotReloadWaitMs = hotWait;
  check("BANS-08", "外部修改 bans.json 热加载后经 5 秒自动刷新可见：新增 10.0.0.6（计数中/3/尚未封禁）自动出现在第 6 行、共 6 条、最近加载时间更新、无需手动刷新", hotWait !== null && callsAfterHot > callsBeforeHot && r6.status === "计数中" && r6.failed === "3" && r6.expiry.includes("尚未封禁") && subtitle.includes("共 6 条") && subtitle.includes(HOT_ADDED_AT.slice(0, 10)), { hotWait, callsBeforeHot, callsAfterHot, r6, subtitle });

  // --- BANS-09: pause auto-refresh stops 5s polling; re-enable resumes ---
  await sleep(500);
  const checkbox = page.locator("#bans-auto-refresh");
  await checkbox.uncheck();
  await sleep(500);
  const pausedBase = state.calls.length;
  await sleep(5600);
  const pausedAfter = state.calls.length;
  await checkbox.check();
  const resumedWait = await waitFor(() => state.calls.length > pausedAfter, 7500, 120);
  const resumedAfter = state.calls.length;
  info.callsPausedBase = pausedBase;
  info.callsPausedAfter = pausedAfter;
  info.callsResumedAfter = resumedAfter;
  info.resumedWaitMs = resumedWait;
  check("BANS-09", "自动刷新（5 秒）可暂停/恢复：取消勾选后 5.6s 内 /api/bans 调用数不增（暂停生效）；重新勾选后重新轮询（调用数增加）", pausedAfter === pausedBase && resumedWait !== null && resumedAfter > pausedAfter, { pausedBase, pausedAfter, resumedAfter, resumedWait });

  // --- BANS-10: manual refresh failure shows error+retry, keeps existing rows; retry recovers ---
  await sleep(400);
  state.failNext = true;
  const failBefore = state.calls.length;
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  const errSeen = await waitFor(async () => (await page.locator(".error-banner").count()) >= 1 && (await page.locator(".error-banner").innerText()).includes("封禁记录加载失败"), 6000, 100);
  const errText = errSeen !== null ? (await page.locator(".error-banner").innerText()).replace(/\s+/g, " ").trim() : "";
  const rowsDuringError = await page.locator("table tbody tr").count();
  state.failNext = false;
  await page.locator(".error-banner").getByRole("button", { name: "重试", exact: true }).click();
  const recovered = await waitFor(async () => (await page.locator(".error-banner").count()) === 0 && (await page.locator("table tbody tr").count()) === 6, 6000, 100);
  check("BANS-10", "手动刷新失败显示「封禁记录加载失败」+错误码 INTERNAL_ERROR+模拟错误信息+重试，且保留已有 6 行；点击重试成功后错误条消失、6 行仍在", errSeen !== null && errText.includes("INTERNAL_ERROR") && errText.includes("模拟的封禁记录读取失败") && rowsDuringError === 6 && recovered !== null && state.calls.length >= failBefore + 2, { errSeen, errText: errText.slice(0, 220), rowsDuringError, recovered, failCount: state.failCount });

  // --- GLOBAL checks ---
  check("GLOBAL-01", "浏览器全程无未捕获 pageerror", pageErrors.length === 0, pageErrors);
  check("GLOBAL-02", "浏览器全程无外部请求（仅同源页面与 /api）", externalRequests.length === 0, externalRequests);
  info.bansCalls = state.calls.length;
  info.hotReloadAt = HOT_ADDED_AT;
  info.consoleErrors = consoleErrors;
  info.pageErrors = pageErrors;
  info.externalRequests = externalRequests;
  info.finalRowCount = await page.locator("table tbody tr").count();
} catch (error) {
  info.fatal = String(error && error.stack ? error.stack : error);
  console.error(`FATAL ${info.fatal.split("\n")[0]}`);
} finally {
  if (browser) await browser.close().catch(() => {});
  await new Promise((resolve) => server.close(resolve));
}

const output = {
  suite: "t68-fe3-bans-e2e",
  focus: "WP-FE-3 bans page: loading, five display states, countdown tick, hot-reload via 5s polling, pause/resume, manual refresh error/retry, zero pageerrors/external requests",
  node: process.version,
  generatedAt: new Date().toISOString(),
  total: checks.length,
  passed: checks.filter((c) => c.ok).length,
  failed: checks.filter((c) => !c.ok).length,
  checks,
  info,
};
console.log(JSON.stringify(output, null, 2));
process.exitCode = output.failed === 0 && checks.length === 12 && !info.fatal ? 0 : 1;
