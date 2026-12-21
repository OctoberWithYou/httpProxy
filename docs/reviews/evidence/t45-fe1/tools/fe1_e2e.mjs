#!/usr/bin/env node
/**
 * t45 — WP-FE-1 独立界面运行时 E2E（TSE 临时验证脚本，证据保存在 docs/reviews/evidence/t45-fe1/）。
 *
 * 不修改 web/ 或生产配置：仅静态托管已构建的 web/out + 同源受控 Mock API（模拟真实 api-contract 语义），
 * 用系统 Edge（headless）+ Chrome DevTools Protocol 驱动真实浏览器。URL 均指向本地 mock，
 * 断言覆盖总览/实例管理/WP-FE-1 全流程、错误/空/禁用态、无未捕获异常、无外部请求。
 */
import http from "node:http";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";
import { spawn, spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "../../../../..");
const OUT = path.join(ROOT, "web", "out");
const RUN = path.resolve(__dirname, "..", "run");
const SHOTS = path.join(RUN, "screenshots");
fs.mkdirSync(SHOTS, { recursive: true });
const EDGE = "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe";
const CSRF = "mock-csrf-token-fe1-123";
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// ───────────────────────────── 受控 Mock API 状态 ─────────────────────────────
const alphaId = "11111111-1111-4111-8111-111111111111";
const betaId = "22222222-2222-4222-8222-222222222222";
const gammaId = "33333333-3333-4333-8333-333333333333";
function mkInstance(over = {}) {
  return {
    id: "00000000-0000-4000-8000-000000000000",
    name: "inst",
    proxyPort: 18080,
    tunnelPort: 18443,
    targetScheme: "http",
    targetHost: "127.0.0.1",
    targetPort: 19090,
    ipWhitelist: ["127.0.0.1"],
    compressionLevel: 12,
    tunnelToken: "tok_default_0123456789abcdef",
    maxRequestBodyBytes: 67108864,
    maxConcurrentRequests: 1024,
    heartbeatIntervalSeconds: 30,
    targetConnectTimeoutMs: 10000,
    targetResponseHeaderTimeoutMs: 60000,
    targetTlsInsecure: false,
    desiredState: "stopped",
    status: { state: "stopped", since: "2026-12-20T16:00:00.000Z", lastError: null, connectedClients: 0 },
    ...over,
  };
}
function baseInstances() {
  return [
    mkInstance({
      id: alphaId, name: "alpha", proxyPort: 18081, tunnelPort: 18443, targetPort: 19090,
      tunnelToken: "tok_alpha_0123456789abcdef", desiredState: "running",
      status: { state: "running", since: "2026-12-20T16:00:00.000Z", lastError: null, connectedClients: 2 },
    }),
    mkInstance({
      id: betaId, name: "beta", proxyPort: 18082, tunnelPort: 18444, targetPort: 19091,
      tunnelToken: "tok_beta_0123456789abcdef", desiredState: "stopped",
      status: { state: "stopped", since: "2026-12-20T16:00:00.000Z", lastError: null, connectedClients: 0 },
    }),
    mkInstance({
      id: gammaId, name: "gamma", proxyPort: 18083, tunnelPort: 18445, targetPort: 19092,
      tunnelToken: "tok_gamma_0123456789abcdef", desiredState: "running",
      status: { state: "starting", since: "2026-12-20T16:00:00.000Z", lastError: "等待连接", connectedClients: 0 },
    }),
  ];
}
let modeNormal = true;
let instances = baseInstances();
let flags = {};
let calls = {};
let requestLog = [];
let createdSeq = 0;
let tokenSeq = 0;
let static404s = [];

function resetState(opts = {}) {
  modeNormal = opts.metricsMode !== "disabled";
  instances = opts.instances ? JSON.parse(JSON.stringify(opts.instances)) : baseInstances();
  flags = { failInstances: 0, failMetrics: 0, failNextPatch422: false, failNextStart409: false, failNextRotate: false, ...(opts.flags || {}) };
  calls = { session: 0, list: 0, snapshot: 0, create: 0, update: 0, remove: 0, start: 0, stop: 0, rotate: 0 };
  requestLog = [];
  createdSeq = 0;
  tokenSeq = 0;
}

function sendJson(res, status, obj) {
  const body = obj === undefined ? "" : JSON.stringify(obj);
  res.writeHead(status, { "Content-Type": "application/json; charset=utf-8", "Cache-Control": "no-store" });
  res.end(body);
}
function apiError(res, status, code, message, details = []) {
  sendJson(res, status, { error: { code, message, details } });
}
function csrfOk(req, res) {
  if (req.headers["x-csrf-token"] !== CSRF) {
    apiError(res, 403, "CSRF_INVALID", "CSRF 校验失败");
    return false;
  }
  return true;
}
function findInst(id) {
  return instances.find((i) => i.id === id);
}
function handleApi(req, res, pathname, bodyText) {
  let body = null;
  if (bodyText) { try { body = JSON.parse(bodyText); } catch { body = bodyText; } }
  requestLog.push({ method: req.method, path: pathname, csrf: req.headers["x-csrf-token"] || null, body });
  if (pathname === "/api/auth/session" && req.method === "GET") {
    calls.session += 1;
    return sendJson(res, 200, { authenticated: true, user: { username: "admin", role: "admin" }, csrfToken: CSRF, expiresAt: "2026-12-21T02:00:00.000Z" });
  }
  if (pathname === "/api/instances" && req.method === "GET") {
    calls.list += 1;
    if (flags.failInstances > 0) { flags.failInstances -= 1; return apiError(res, 500, "INTERNAL_ERROR", "模拟实例列表故障"); }
    return sendJson(res, 200, { items: instances });
  }
  if (pathname === "/api/instances" && req.method === "POST") {
    if (!csrfOk(req, res)) return;
    calls.create += 1;
    createdSeq += 1;
    const inst = mkInstance({
      ...body,
      id: `44444444-4444-4444-8444-${String(createdSeq).padStart(12, "0")}`,
      tunnelToken: body.tunnelToken || `mock_generated_token_${String(createdSeq).padStart(4, "0")}_ABCDEFGHIJKLMNOPQRSTUVWX`,
      desiredState: "stopped",
      status: { state: "stopped", since: "2026-12-20T16:00:00.000Z", lastError: null, connectedClients: 0 },
    });
    instances.push(inst);
    return sendJson(res, 201, inst);
  }
  const m = pathname.match(/^\/api\/instances\/([^/]+)(\/start|\/stop|\/token\/rotate)?$/);
  if (m) {
    const inst = findInst(decodeURIComponent(m[1]));
    const action = m[2] || "";
    if (!inst) return apiError(res, 404, "NOT_FOUND", "实例不存在");
    if (req.method === "PATCH" && action === "") {
      if (!csrfOk(req, res)) return;
      calls.update += 1;
      if (flags.failNextPatch422) {
        flags.failNextPatch422 = false;
        return apiError(res, 422, "VALIDATION_FAILED", "参数校验失败", [
          { field: "name", message: "实例名称已存在（不区分大小写）" },
          { field: "compressionLevel", message: "压缩级别必须在 1–22 之间" },
          { field: "unknownField", message: "未知明细进入顶部错误条" },
        ]);
      }
      Object.assign(inst, body);
      return sendJson(res, 200, { ...inst });
    }
    if (req.method === "DELETE" && action === "") {
      if (!csrfOk(req, res)) return;
      calls.remove += 1;
      instances = instances.filter((i) => i.id !== inst.id);
      res.writeHead(204); res.end(); return;
    }
    if (req.method === "POST" && action === "/start") {
      if (!csrfOk(req, res)) return;
      calls.start += 1;
      if (flags.failNextStart409) { flags.failNextStart409 = false; return apiError(res, 409, "PORT_CONFLICT", "端口冲突"); }
      inst.desiredState = "running"; inst.status = { ...inst.status, state: "running", lastError: null, connectedClients: Math.max(1, inst.status.connectedClients || 0) };
      return sendJson(res, 200, { ...inst });
    }
    if (req.method === "POST" && action === "/stop") {
      if (!csrfOk(req, res)) return;
      calls.stop += 1;
      inst.desiredState = "stopped"; inst.status = { ...inst.status, state: "stopped", lastError: null, connectedClients: 0 };
      return sendJson(res, 200, { ...inst });
    }
    if (req.method === "POST" && action === "/token/rotate") {
      if (!csrfOk(req, res)) return;
      calls.rotate += 1;
      if (flags.failNextRotate) { flags.failNextRotate = false; return apiError(res, 500, "INTERNAL_ERROR", "模拟令牌轮换故障"); }
      tokenSeq += 1;
      inst.tunnelToken = `rot_new_fe1_token_${tokenSeq}_ABCDEFGHIJKLMNOPQRST`;
      return sendJson(res, 200, { ...inst });
    }
  }
  if (pathname === "/api/metrics/snapshot" && req.method === "GET") {
    calls.snapshot += 1;
    if (flags.failMetrics > 0) { flags.failMetrics -= 1; return apiError(res, 503, "SERVICE_UNAVAILABLE", "模拟指标故障"); }
    if (!modeNormal) return sendJson(res, 200, { enabled: false, ts: 1766275200 });
    const n = calls.snapshot;
    return sendJson(res, 200, {
      enabled: true, ts: 1766275200 + n, role: "server", intervalSeconds: 10,
      uptimeSeconds: 3661 + (n - 1) * 5,
      totals: { "http.requests": 1234 + (n - 1) * 6, errors: 5, "requests.failed": 2 },
      rates: { "http.requests@10s": 1.23 },
    });
  }
  return apiError(res, 404, "NOT_FOUND", "未知 mock API: " + pathname);
}

const MIME = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".json": "application/json", ".txt": "text/plain; charset=utf-8", ".svg": "image/svg+xml", ".ico": "image/x-icon", ".png": "image/png", ".woff2": "font/woff2" };
function serveStatic(req, res, pathname) {
  if (pathname === "/favicon.ico") { res.writeHead(204); res.end(); return; }
  let p;
  try { p = decodeURIComponent(pathname); } catch { p = pathname; }
  const candidates = [];
  if (p === "/") candidates.push("index.html");
  else {
    const rel = p.replace(/^\/+/, "");
    candidates.push(rel, rel + ".html", path.join(rel, "index.html"));
  }
  for (const c of candidates) {
    const file = path.normalize(path.join(OUT, c));
    if (file.startsWith(OUT) && fs.existsSync(file) && fs.statSync(file).isFile()) {
      const data = fs.readFileSync(file);
      res.writeHead(200, { "Content-Type": MIME[path.extname(file).toLowerCase()] || "application/octet-stream", "Cache-Control": "no-store" });
      res.end(data); return;
    }
  }
  static404s.push(pathname);
  res.writeHead(404, { "Content-Type": "text/plain" }); res.end("not found: " + p);
}

// ───────────────────────────── CDP 客户端 ─────────────────────────────
class CDP {
  constructor(ws) { this.ws = ws; this.id = 0; this.pending = new Map(); this.listeners = new Map(); }
  static async connect(url) {
    const ws = new WebSocket(url);
    await new Promise((resolve, reject) => { ws.onopen = resolve; ws.onerror = (e) => reject(new Error("ws error " + (e.message || ""))); });
    const c = new CDP(ws);
    ws.onmessage = (evt) => {
      const msg = JSON.parse(typeof evt.data === "string" ? evt.data : Buffer.from(evt.data).toString("utf8"));
      if (msg.id && c.pending.has(msg.id)) {
        const { resolve, reject, timer } = c.pending.get(msg.id); c.pending.delete(msg.id); clearTimeout(timer);
        if (msg.error) reject(new Error(msg.error.message + " " + JSON.stringify(msg.error.data || ""))); else resolve(msg.result);
      } else if (msg.method) {
        for (const fn of c.listeners.get(msg.method) || []) fn(msg.params);
      }
    };
    return c;
  }
  on(method, fn) { if (!this.listeners.has(method)) this.listeners.set(method, []); this.listeners.get(method).push(fn); }
  send(method, params = {}) {
    const id = ++this.id;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => { this.pending.delete(id); reject(new Error("CDP timeout: " + method)); }, 30000);
      this.pending.set(id, { resolve, reject, timer });
      this.ws.send(JSON.stringify({ id, method, params }));
    });
  }
  close() { try { this.ws.close(); } catch {} }
}

const results = [];
const exceptions = [];
const consoleErrors = [];
const consoleWarnings = [];
const externalRequests = [];
const networkErrors = [];
const pageErrorsExpected = [];
let cdp;
let baseUrl = "";

function record(id, title, passed, detail) {
  results.push({ id, title, passed: !!passed, detail });
  console.log(`${passed ? "PASS" : "FAIL"} ${id} ${title}${passed ? "" : " :: " + JSON.stringify(detail)}`);
}
async function test(id, title, fn) {
  try { const detail = await fn(); record(id, title, true, detail === undefined ? "ok" : detail); }
  catch (e) { const detail = String(e && e.stack || e); record(id, title, false, detail); try { await shot("FAIL-" + id); } catch {} }
}
function assert(cond, msg, detail) { if (!cond) throw new Error(msg + (detail !== undefined ? " :: " + JSON.stringify(detail) : "")); }
async function ev(expression) {
  const r = await cdp.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.exceptionDetails) throw new Error("evaluate failed: " + (r.exceptionDetails.exception?.description || r.exceptionDetails.text) + " :: " + expression.slice(0, 200));
  return r.result.value;
}
async function waitFor(expression, timeoutMs = 8000, label = "") {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try { const v = await ev(expression); if (v) return v; } catch {}
    await sleep(100);
  }
  throw new Error(`waitFor timeout (${timeoutMs}ms) ${label || expression.slice(0, 160)}`);
}
async function nav(route, readyText) {
  await cdp.send("Page.navigate", { url: baseUrl + route });
  await waitFor("document.readyState === 'complete'", 10000, "readyState " + route);
  await waitFor(`document.body && document.body.innerText.includes(${JSON.stringify(readyText)})`, 10000, `readyText ${readyText}`);
  await sleep(200);
}
async function shot(name) {
  try {
    const r = await cdp.send("Page.captureScreenshot", { format: "png", captureBeyondViewport: false });
    fs.writeFileSync(path.join(SHOTS, name + ".png"), Buffer.from(r.data, "base64"));
  } catch {}
}
const clickButtonExact = (scopeExpr, text) => `(() => { const root = ${scopeExpr} || document; const b = [...root.querySelectorAll('button')].find(e => e.textContent.replace(/\\s+/g,' ').trim() === ${JSON.stringify(text)}); if (!b) throw new Error('button not found: ' + ${JSON.stringify(text)}); if (b.disabled) throw new Error('button disabled: ' + ${JSON.stringify(text)}); b.click(); return true; })()`;
const clickBtn = (text) => ev(clickButtonExact("document", text));
const rowScope = (name) => `([...document.querySelectorAll('tr')].find(tr => tr.innerText.includes(${JSON.stringify(name)})) || null)`;
const clickRowBtn = (name, text) => ev(clickButtonExact(rowScope(name), text));
const setInput = (id, value) => ev(`(() => { const el = document.getElementById(${JSON.stringify(id)}); if (!el) throw new Error('input not found: ' + ${JSON.stringify(id)}); const proto = el.tagName === 'TEXTAREA' ? HTMLTextAreaElement.prototype : el.tagName === 'SELECT' ? HTMLSelectElement.prototype : HTMLInputElement.prototype; const desc = Object.getOwnPropertyDescriptor(proto, 'value'); desc.set.call(el, ${JSON.stringify(String(value))}); el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true })); return el.value; })()`);
const setCheckbox = (id, checked) => ev(`(() => { const el = document.getElementById(${JSON.stringify(id)}); if (!el) throw new Error('checkbox not found'); if (el.checked !== ${checked ? "true" : "false"}) el.click(); return el.checked; })()`);
const bodyText = () => ev("document.body.innerText");
const fieldValue = (field) => ev(`(() => { const el = document.getElementById('instance-form-${field}'); return el ? (el.type === 'checkbox' ? el.checked : el.value) : null; })()`);
const fieldDisabled = (field) => ev(`document.getElementById('instance-form-${field}')?.disabled ?? null`);
const apiReqs = (method, pathPrefix) => requestLog.filter((r) => (!method || r.method === method) && (!pathPrefix || r.path.startsWith(pathPrefix)));

// ───────────────────────────── 测试场景 ─────────────────────────────
async function runOverviewGroup() {
  resetState();
  await nav("/", "总览");
  await waitFor("document.body.innerText.includes('1,234') && document.body.innerText.includes('alpha')", 8000, "overview data");
  await test("E2E-OV-01", "总览 7 张统计卡：标签/数值/提示（实例 3、运行中 1、在线 2、uptime、累计请求、速率、错误）", async () => {
    const cards = await ev(`[...document.querySelectorAll('.stat-grid > div')].map(c => ({ label: c.children[0]?.innerText.trim(), value: c.children[1]?.innerText.trim(), hint: c.children[2]?.innerText.trim() }))`);
    assert(cards.length === 7, "expected 7 StatCards", cards);
    const by = Object.fromEntries(cards.map((c) => [c.label, c]));
    const exp = [
      ["实例总数", "3", "运行中 1 · 已停止 1"],
      ["运行中实例", "1", "启动中 / 停止中 1 个"],
      ["在线客户端", "2", "各实例 connectedClients 之和"],
      ["服务运行时长", "1 小时 1 分 1 秒", "来自指标快照 uptimeSeconds · 汇总周期 10 秒"],
      ["累计请求数", "1,234", "http.requests 累计值 · 汇总周期 10 秒"],
      ["当前请求速率", "1.23 次/秒", "10 秒窗口平均 · 汇总周期 10 秒"],
      ["错误数", "5", "失败请求 2 次 · errors 累计"],
    ];
    for (const [label, value, hint] of exp) {
      assert(by[label], "missing card " + label, cards);
      assert(by[label].value === value, `${label} value expected ${value}, got ${by[label].value}`, by[label]);
      assert(by[label].hint.includes(hint), `${label} hint expected includes ${hint}, got ${by[label].hint}`);
    }
    assert(await ev("document.querySelector('h1.page-title')?.innerText === '总览'"), "h1 总览");
    await shot("01-overview");
    return cards;
  });
  await test("E2E-OV-02", "总览实例概览表：3 行/6 列、状态徽标/客户端数/最近错误/快捷操作按钮", async () => {
    const info = await ev(`(() => { const t = document.querySelector('section[aria-labelledby="overview-instances-title"] table'); return { heads: [...t.querySelectorAll('thead th')].map(th => th.innerText.trim()), rows: [...t.querySelectorAll('tbody tr')].map(tr => tr.innerText.replace(/\\s+/g,' ').trim()), caption: t.querySelector('caption')?.innerText || '', alphaBtns: [...t.querySelectorAll('tbody tr')][0] ? [...t.querySelectorAll('tbody tr')][0].querySelectorAll('button').length : 0 }; })()`);
    assert(JSON.stringify(info.heads) === JSON.stringify(["名称", "端口", "状态", "在线客户端", "最近错误", "操作"]), "overview table headers", info.heads);
    assert(info.rows.length === 3, "overview rows=3", info.rows);
    const join = info.rows.join(" ");
    assert(join.includes("alpha") && join.includes("运行中") && join.includes("18081") && join.includes("18443") && join.includes("http://127.0.0.1:19090"), "alpha row content", join);
    assert(join.includes("beta") && join.includes("已停止"), "beta row", join);
    assert(join.includes("gamma") && join.includes("启动中") && join.includes("等待连接"), "gamma row", join);
    const gammaStart = await ev(`(() => { const tr = [...document.querySelectorAll('tbody tr')].find(r => r.innerText.includes('gamma')); const b = tr && [...tr.querySelectorAll('button')].find(x => x.innerText.includes('启动中')); return b ? b.disabled : null; })()`);
    assert(gammaStart === true, "gamma starting button disabled", gammaStart);
    assert(info.caption.includes("实例概览"), "caption sr-only", info.caption);
    return { rows: info.rows };
  });
  await test("E2E-OV-03", "自动轮询：约 5s 后 GET /api/instances 与 /api/metrics/snapshot 各再次请求，累计请求数 1,234→1,240", async () => {
    const before = { ...calls };
    await waitFor(`true`, 10);
    const start = Date.now();
    while (Date.now() - start < 8500 && !(calls.list >= before.list + 1 && calls.snapshot >= before.snapshot + 1)) await sleep(100);
    assert(calls.list >= before.list + 1 && calls.snapshot >= before.snapshot + 1, "auto poll not fired within 8.5s", { before, after: calls });
    await waitFor("document.body.innerText.includes('1,240')", 3000, "polled metric 1,240");
    return { before, after: calls, elapsedMs: Date.now() - start };
  });
  await test("E2E-OV-04", "手动「刷新」按钮：立即重拉两接口并更新卡片（1,240→新增量）", async () => {
    const before = { ...calls };
    const btnInfo = await ev(`(() => { const b = [...document.querySelectorAll('button')].find(x => x.innerText.trim() === '刷新'); if (!b) return null; b.click(); return true; })()`);
    assert(btnInfo === true, "刷新 button present");
    await waitFor(`true`, 10);
    const start = Date.now();
    while (Date.now() - start < 4000 && !(calls.list >= before.list + 1 && calls.snapshot >= before.snapshot + 1)) await sleep(80);
    assert(calls.list >= before.list + 1 && calls.snapshot >= before.snapshot + 1, "manual refresh did not hit both APIs", { before, after: calls });
    const expected = (1234 + (calls.snapshot - 1) * 6).toLocaleString("en-US");
    await waitFor(`document.body.innerText.includes(${JSON.stringify(expected)})`, 3000, "manual metric " + expected);
    return { before, after: calls, expected };
  });
  await test("E2E-OV-05", "暂停/恢复自动刷新：取消勾选 5.6s 内不再轮询；重新勾选立即补拉并恢复", async () => {
    await setCheckbox("overview-auto-refresh", false);
    await sleep(300);
    const pausedBefore = { ...calls };
    await sleep(5600);
    const pausedAfter = { ...calls };
    assert(pausedAfter.list === pausedBefore.list && pausedAfter.snapshot === pausedBefore.snapshot, "polling continued while paused", { pausedBefore, pausedAfter });
    await setCheckbox("overview-auto-refresh", true);
    const start = Date.now();
    while (Date.now() - start < 3000 && !(calls.list >= pausedAfter.list + 1 && calls.snapshot >= pausedAfter.snapshot + 1)) await sleep(80);
    assert(calls.list >= pausedAfter.list + 1 && calls.snapshot >= pausedAfter.snapshot + 1, "resume did not refresh immediately", { pausedAfter, now: calls });
    return { pausedBefore, pausedAfter, resumed: { ...calls } };
  });
  await test("E2E-OV-06", "总览快捷「启动」beta：POST start + CSRF，行变运行中、Toast、刷新后按钮变停止", async () => {
    await clickRowBtn("beta", "启动");
    await waitFor("document.body.innerText.includes('运行中 2')", 5000, "running count 2");
    const startReqs = apiReqs("POST", `/api/instances/${betaId}/start`);
    assert(startReqs.length === 1 && startReqs[0].csrf === CSRF, "start request/CSRF", startReqs);
    await waitFor("document.querySelector('.toast-viewport')?.innerText.includes('实例「beta」已启动')", 3000, "toast start");
    const betaRow = await ev(rowScope("beta") + "?.innerText || ''");
    assert(betaRow.includes("运行中") && betaRow.includes("停止"), "beta row running/stop", betaRow);
    return { startReqs };
  });
  await test("E2E-OV-07", "总览快捷「停止」beta：POST stop + CSRF，行变已停止、Toast", async () => {
    await clickRowBtn("beta", "停止");
    await waitFor("document.body.innerText.includes('运行中 1')", 5000, "running back to 1");
    const stopReqs = apiReqs("POST", `/api/instances/${betaId}/stop`);
    assert(stopReqs.length === 1 && stopReqs[0].csrf === CSRF, "stop request/CSRF", stopReqs);
    await waitFor("document.querySelector('.toast-viewport')?.innerText.includes('实例「beta」已停止')", 3000, "toast stop");
    const betaRow = await ev(rowScope("beta") + "?.innerText || ''");
    assert(betaRow.includes("已停止") && betaRow.includes("启动"), "beta row stopped/start", betaRow);
    return { stopReqs };
  });
}

async function runStateGroup() {
  resetState({ instances: [] });
  await nav("/", "总览");
  await waitFor("document.body.innerText.includes('暂无实例')", 8000, "overview empty");
  await test("E2E-OV-08", "总览空态：7 卡显示 0/— 合理提示、暂无实例 + 前往实例管理创建链接", async () => {
    const cards = await ev(`[...document.querySelectorAll('.stat-grid > div')].map(c => ({ label: c.children[0]?.innerText.trim(), value: c.children[1]?.innerText.trim(), hint: c.children[2]?.innerText.trim() }))`);
    const get = (l) => cards.find((c) => c.label === l);
    assert(cards.length === 7 && get("实例总数").value === "0" && get("运行中实例").value === "0" && get("在线客户端").value === "0", "empty instance cards", cards);
    assert(get("累计请求数").value === "1,234" && get("错误数").value === "5", "metrics still shown", cards);
    const link = await ev(`(() => { const a = [...document.querySelectorAll('a')].find(x => x.innerText.includes('前往实例管理创建')); return a ? a.getAttribute('href') : null; })()`);
    assert(link === "/instances", "empty state link", link);
    await shot("02-overview-empty");
    return cards;
  });
  await sleep(5200); // 让指标轮询到第二拍，避免后续测试受旧计时器影响（页面即将硬刷新）
  resetState({ instances: [] });
  await nav("/instances", "实例管理");
  await waitFor("document.body.innerText.includes('暂无实例')", 8000, "instances empty");
  await test("E2E-IN-00", "实例管理空态：暂无实例 + 新建实例按钮（可直接打开抽屉）", async () => {
    const info = await ev(`(() => ({ hasEmpty: document.body.innerText.includes('暂无实例'), btns: [...document.querySelectorAll('button')].map(b => b.innerText.trim()).filter(t => t.includes('新建实例')), link: document.querySelector('a[href="/instances"]')?.getAttribute('href') || null }))()`);
    assert(info.hasEmpty && info.btns.length >= 2, "empty instances state", info);
    await clickBtn("新建实例");
    await waitFor("document.querySelector('[role=dialog]')?.innerText.includes('新建实例')", 4000, "create drawer from empty");
    await shot("03-instances-empty");
    await clickBtn("取消");
    await waitFor("!document.querySelector('[role=dialog]')", 3000, "dialog closed");
    return info;
  });
  await sleep(5200);
  resetState({ flags: { failInstances: 1, failMetrics: 1 } });
  await nav("/", "总览");
  await waitFor("document.body.innerText.includes('实例列表加载失败') && document.body.innerText.includes('指标加载失败')", 8000, "error banners");
  await test("E2E-OV-09", "总览加载失败态：实例/指标两条 ErrorBanner（role=alert）+ 指标卡 —；分别重试后恢复并显示数据", async () => {
    let text = await bodyText();
    assert(text.includes("模拟实例列表故障") && text.includes("模拟指标故障"), "error messages", text.slice(0, 500));
    const before = await ev(`(() => { const cards = [...document.querySelectorAll('.stat-grid > div')]; return cards.map(c => [c.children[0]?.innerText.trim(), c.children[1]?.innerText.trim()]); })()`);
    const val = Object.fromEntries(before);
    assert(val["实例总数"] === "—" && val["累计请求数"] === "—" && val["服务运行时长"] === "—", "failed cards show —", before);
    const alerts = await ev(`[...document.querySelectorAll('.error-banner')].map(a => a.getAttribute('role'))`);
    assert(alerts.length >= 2 && alerts.every((r) => r === "alert"), "error banners role=alert", alerts);
    await shot("04-overview-errors");
    // retry instances banner
    await ev(`(() => { const b = [...document.querySelectorAll('.error-banner')].find(x => x.innerText.includes('实例列表加载失败')); const btn = b && [...b.querySelectorAll('button')].find(x => x.innerText.includes('重试')); if (!btn) throw new Error('instances retry missing'); btn.click(); return true; })()`);
    await waitFor("document.body.innerText.includes('alpha') && !document.body.innerText.includes('实例列表加载失败')", 5000, "instances retry recovered");
    // retry metrics banner
    await ev(`(() => { const b = [...document.querySelectorAll('.error-banner')].find(x => x.innerText.includes('指标加载失败')); const btn = b && [...b.querySelectorAll('button')].find(x => x.innerText.includes('重试')); if (!btn) throw new Error('metrics retry missing'); btn.click(); return true; })()`);
    await waitFor("document.body.innerText.includes('1,240') && !document.body.innerText.includes('指标加载失败')", 5000, "metrics retry recovered");
    text = await bodyText();
    assert(text.includes("alpha") && text.includes("1,240") && !text.includes("加载失败"), "recovery unexpected", text.slice(0, 400));
    return { alerts };
  });
  await sleep(5200);
  resetState({ metricsMode: "disabled" });
  await nav("/", "总览");
  await waitFor("document.body.innerText.includes('指标已关闭')", 8000, "metrics disabled banner");
  await test("E2E-OV-10", "指标关闭态：提示「指标已关闭」（role=status）、4 张指标卡 — 并提示，实例卡/表格正常", async () => {
    const info = await ev(`(() => { const cards = [...document.querySelectorAll('.stat-grid > div')].map(c => ({ label: c.children[0]?.innerText.trim(), value: c.children[1]?.innerText.trim(), hint: c.children[2]?.innerText.trim() })); const alert = [...document.querySelectorAll('[role=status]')].find(e => e.innerText.includes('指标已关闭')); return { cards, alertText: alert?.innerText || '', link: alert?.querySelector('a')?.getAttribute('href') || null }; })()`);
    const by = Object.fromEntries(info.cards.map((c) => [c.label, c]));
    assert(info.alertText.includes("metricsEnabled=false") && info.link === "/config", "metrics disabled alert", info.alertText);
    assert(by["实例总数"].value === "3" && by["累计请求数"].value === "—" && by["错误数"].value === "—" && by["服务运行时长"].value === "—" && by["当前请求速率"].value === "—", "metrics disabled cards", info.cards);
    assert(by["错误数"].hint.includes("指标已关闭"), "disabled hint", by["错误数"]);
    await shot("05-overview-metrics-disabled");
    return info;
  });
  await sleep(5200);
}

async function runInstancesGroup() {
  resetState();
  await nav("/instances", "实例管理");
  await waitFor("document.body.innerText.includes('alpha') && document.body.innerText.includes('共 3 个实例')", 8000, "instances loaded");
  await test("E2E-IN-01", "实例表：8 列（caption/th scope）、3 行、ID 短显+title 全量、目标/IPv6 格式、运行中删除禁用 title=需先停止实例", async () => {
    const info = await ev(`(() => { const t = document.querySelector('section[aria-labelledby="instances-table-title"] table'); const rows = [...t.querySelectorAll('tbody tr')]; return { heads: [...t.querySelectorAll('thead th')].map(th => th.innerText.trim()), caption: t.querySelector('caption')?.innerText || '', rows: rows.map(r => r.innerText.replace(/\\s+/g,' ').trim()), alphaIdTitle: rows[0]?.querySelector('[title]')?.getAttribute('title') || '', alphaDelete: (() => { const b = [...rows[0].querySelectorAll('button')].find(x => x.innerText.trim() === '删除'); return b ? { disabled: b.disabled, title: b.title } : null; })(), betaDel: (() => { const r = rows.find(x => x.innerText.includes('beta')); const b = r && [...r.querySelectorAll('button')].find(x => x.innerText.trim() === '删除'); return b ? { disabled: b.disabled, title: b.title } : null; })() }; })()`);
    assert(JSON.stringify(info.heads) === JSON.stringify(["名称", "ID", "代理端口", "隧道端口", "目标", "状态", "在线客户端", "操作"]), "instances 8 headers", info.heads);
    assert(info.caption.includes("实例列表"), "caption", info.caption);
    assert(info.rows.length === 3, "3 rows", info.rows);
    assert(info.rows[0].includes("alpha") && info.rows[0].includes("11111111…1111") && info.rows[0].includes("18081") && info.rows[0].includes("18443") && info.rows[0].includes("http://127.0.0.1:19090") && info.rows[0].includes("运行中") && info.rows[0].includes("期望状态：运行中"), "alpha row", info.rows[0]);
    assert(info.rows[1].includes("beta") && info.rows[1].includes("http://127.0.0.1:19091") && info.rows[1].includes("已停止"), "beta row", info.rows[1]);
    assert(info.alphaIdTitle === alphaId, "full id title", info.alphaIdTitle);
    assert(info.alphaDelete && info.alphaDelete.disabled === true && info.alphaDelete.title === "需先停止实例", "running delete disabled", info.alphaDelete);
    assert(info.betaDel && info.betaDel.disabled === false, "stopped delete enabled", info.betaDel);
    await shot("06-instances");
    return { heads: info.heads, rows: info.rows.length };
  });

  await test("E2E-IN-02", "新建抽屉：15 字段/默认值/标签关联/role=dialog aria-modal/标题；空表单提交被前端校验拦截", async () => {
    await clickBtn("新建实例");
    await waitFor("document.querySelector('[role=dialog]')?.innerText.includes('新建实例')", 4000, "create drawer");
    const fields = ["name", "proxyPort", "tunnelPort", "targetScheme", "targetHost", "targetPort", "ipWhitelist", "compressionLevel", "tunnelToken", "maxRequestBodyBytes", "maxConcurrentRequests", "heartbeatIntervalSeconds", "targetConnectTimeoutMs", "targetResponseHeaderTimeoutMs", "targetTlsInsecure"];
    const info = await ev(`(() => { const d = document.querySelector('[role=dialog]'); return { ariaModal: d.getAttribute('aria-modal'), title: d.querySelector('h2')?.innerText || '', ids: ${JSON.stringify(fields)}.map(f => !!document.getElementById('instance-form-' + f)), labels: ${JSON.stringify(fields)}.map(f => !!document.querySelector('label[for="instance-form-' + f + '"]')), values: Object.fromEntries(${JSON.stringify(fields)}.map(f => { const el = document.getElementById('instance-form-' + f); return [f, el ? (el.type === 'checkbox' ? el.checked : el.value) : null]; })) }; })()`);
    assert(info.ariaModal === "true" && info.title === "新建实例", "dialog semantics/title", info);
    assert(info.ids.every(Boolean) && info.labels.every(Boolean), "15 fields & label associations", info);
    assert(info.values.targetScheme === "http" && info.values.compressionLevel === "12" && info.values.tunnelToken === "" && info.values.maxRequestBodyBytes === "67108864" && info.values.maxConcurrentRequests === "1024" && info.values.heartbeatIntervalSeconds === "30" && info.values.targetConnectTimeoutMs === "10000" && info.values.targetResponseHeaderTimeoutMs === "60000" && info.values.targetTlsInsecure === false, "defaults", info.values);
    const createsBefore = calls.create;
    await clickBtn("创建实例");
    await waitFor("document.querySelectorAll('.field-error').length >= 5", 3000, "client-side validation errors");
    const errs = await ev(`[...document.querySelectorAll('[role=dialog] .field-error')].map(e => e.innerText)`);
    assert(calls.create === createsBefore, "no API call on invalid form", calls);
    assert(errs.length >= 5, "validation errors count", errs);
    await shot("07-instances-create-empty-validation");
    return { defaults: info.values, validationErrors: errs };
  });

  await test("E2E-IN-03", "新建实例填写全部 15 字段 → POST /api/instances（+CSRF）规范化 payload 完整、201 后关闭+Toast+表格出现新行", async () => {
    await setInput("instance-form-name", "delta-新建");
    await setInput("instance-form-proxyPort", "18085");
    await setInput("instance-form-tunnelPort", "18448");
    await setInput("instance-form-targetScheme", "https");
    await setInput("instance-form-targetHost", "api.internal.test");
    await setInput("instance-form-targetPort", "19443");
    await setInput("instance-form-ipWhitelist", "127.0.0.1\n10.0.0.0/8, # 注释行\n192.168.1.0/24");
    await setInput("instance-form-compressionLevel", "15");
    await setInput("instance-form-tunnelToken", "delta_token_0123456789ABCDEF");
    await setInput("instance-form-maxRequestBodyBytes", "134217728");
    await setInput("instance-form-maxConcurrentRequests", "2048");
    await setInput("instance-form-heartbeatIntervalSeconds", "45");
    await setInput("instance-form-targetConnectTimeoutMs", "12000");
    await setInput("instance-form-targetResponseHeaderTimeoutMs", "65000");
    await setCheckbox("instance-form-targetTlsInsecure", true);
    await shot("08-instances-create-filled");
    await clickBtn("创建实例");
    await waitFor("!document.querySelector('[role=dialog]')", 5000, "create dialog closed");
    await waitFor("document.body.innerText.includes('delta-新建') && document.body.innerText.includes('https://api.internal.test:19443')", 5000, "new row appears");
    const req = apiReqs("POST", "/api/instances").filter((r) => r.path === "/api/instances")[0];
    assert(req && req.csrf === CSRF && calls.create === 1, "create request/CSRF", req);
    const exp = { name: "delta-新建", proxyPort: 18085, tunnelPort: 18448, targetScheme: "https", targetHost: "api.internal.test", targetPort: 19443, ipWhitelist: ["127.0.0.1", "10.0.0.0/8", "192.168.1.0/24"], compressionLevel: 15, tunnelToken: "delta_token_0123456789ABCDEF", maxRequestBodyBytes: 134217728, maxConcurrentRequests: 2048, heartbeatIntervalSeconds: 45, targetConnectTimeoutMs: 12000, targetResponseHeaderTimeoutMs: 65000, targetTlsInsecure: true };
    for (const [k, v] of Object.entries(exp)) assert(JSON.stringify(req.body[k]) === JSON.stringify(v), `POST body field ${k}`, { expected: v, actual: req.body[k] });
    assert(Object.keys(req.body).length === 15, "POST body has 15 fields", Object.keys(req.body));
    const toast = await ev("document.querySelector('.toast-viewport')?.innerText || ''");
    assert(toast.includes("实例「delta-新建」已创建"), "create toast", toast);
    await shot("09-instances-after-create");
    return { body: req.body };
  });

  await test("E2E-IN-04", "编辑运行中 alpha：结构 5 字段禁用+提示「需先停止实例」，热字段可改；最小 PATCH 仅 name/ipWhitelist/compressionLevel（不含 token/结构），Toast+行更新", async () => {
    await clickRowBtn("alpha", "编辑");
    await waitFor("document.querySelector('[role=dialog]')?.innerText.includes('编辑实例 · alpha')", 4000, "edit drawer alpha");
    const lock = {};
    for (const f of ["proxyPort", "tunnelPort", "targetScheme", "targetHost", "targetPort"]) lock[f] = await fieldDisabled(f);
    for (const [f, d] of Object.entries(lock)) assert(d === true, `structural ${f} should be disabled`, lock);
    const hot = {};
    for (const f of ["name", "ipWhitelist", "compressionLevel", "tunnelToken", "maxRequestBodyBytes", "maxConcurrentRequests", "heartbeatIntervalSeconds", "targetConnectTimeoutMs", "targetResponseHeaderTimeoutMs", "targetTlsInsecure"]) hot[f] = await fieldDisabled(f);
    assert(Object.values(hot).every((d) => d === false || d === undefined), "hot fields should be enabled", hot);
    const dialogText = await ev("document.querySelector('[role=dialog]').innerText");
    assert(dialogText.includes("需先停止实例") && dialogText.includes("当前状态（只读）") && dialogText.includes("实例 ID（只读）") && dialogText.includes(alphaId), "running lock hints/readonly", dialogText.slice(0, 300));
    assert((await fieldValue("tunnelToken")) === "tok_alpha_0123456789abcdef", "edit prefills token", await fieldValue("tunnelToken"));
    await shot("10-instances-edit-running-locked");
    await setInput("instance-form-name", "alpha-renamed");
    await setInput("instance-form-compressionLevel", "18");
    await setInput("instance-form-ipWhitelist", "127.0.0.1\n192.168.0.0/16");
    await clickBtn("保存修改");
    await waitFor("!document.querySelector('[role=dialog]')", 5000, "edit dialog closed");
    await waitFor("document.body.innerText.includes('alpha-renamed')", 5000, "renamed row");
    const req = apiReqs("PATCH", `/api/instances/${alphaId}`)[0];
    assert(req && req.csrf === CSRF && calls.update === 1, "PATCH request/CSRF", req);
    const keys = Object.keys(req.body).sort();
    assert(JSON.stringify(keys) === JSON.stringify(["compressionLevel", "ipWhitelist", "name"]), "minimal PATCH keys", keys);
    assert(req.body.name === "alpha-renamed" && req.body.compressionLevel === 18 && JSON.stringify(req.body.ipWhitelist) === JSON.stringify(["127.0.0.1", "192.168.0.0/16"]), "PATCH values", req.body);
    const toast = await ev("document.querySelector('.toast-viewport')?.innerText || ''");
    assert(toast.includes("实例「alpha-renamed」已保存修改"), "edit toast", toast);
    const row = await ev(rowScope("alpha-renamed") + "?.innerText || ''");
    assert(row.includes("运行中") && row.includes("18443"), "row still running/structure unchanged", row);
    return { patch: req.body };
  });

  await test("E2E-IN-05", "编辑 beta 触发服务端 422：字段级错误（name/compressionLevel）+ 顶部 ErrorBanner（含未知明细/错误码/处置建议），保留输入不关窗；再次保存成功", async () => {
    await clickRowBtn("beta", "编辑");
    await waitFor("document.querySelector('[role=dialog]')?.innerText.includes('编辑实例 · beta')", 4000, "edit drawer beta");
    await setInput("instance-form-name", "ALPHA-RENAMED");
    await setInput("instance-form-compressionLevel", "13");
    flags.failNextPatch422 = true;
    await clickBtn("保存修改");
    await waitFor("document.getElementById('instance-form-name-error')?.innerText.includes('实例名称已存在')", 5000, "422 name field error");
    const info = await ev(`(() => { const d = document.querySelector('[role=dialog]'); const banner = d?.querySelector('.error-banner'); return { open: !!d, nameErr: document.getElementById('instance-form-name-error')?.innerText || '', compErr: document.getElementById('instance-form-compressionLevel-error')?.innerText || '', banner: banner?.innerText || '', nameVal: document.getElementById('instance-form-name')?.value, compVal: document.getElementById('instance-form-compressionLevel')?.value, ariaInvalidName: document.getElementById('instance-form-name')?.getAttribute('aria-invalid'), describedBy: document.getElementById('instance-form-name')?.getAttribute('aria-describedby') || '' }; })()`);
    assert(info.open && info.nameErr.includes("实例名称已存在（不区分大小写）") && info.compErr.includes("压缩级别必须在 1–22 之间"), "field errors", info);
    assert(info.banner.includes("保存实例失败") && info.banner.includes("VALIDATION_FAILED") && info.banner.includes("请检查标红的字段后重试") && info.banner.includes("unknownField") && info.banner.includes("未知明细进入顶部错误条"), "top banner details/code/guidance", info.banner);
    assert(info.nameVal === "ALPHA-RENAMED" && info.compVal === "13" && info.ariaInvalidName === "true" && info.describedBy.includes("instance-form-name-error"), "input preserved/aria", info);
    await shot("11-instances-edit-422");
    await clickBtn("保存修改");
    await waitFor("!document.querySelector('[role=dialog]')", 5000, "retry edit succeeds");
    await waitFor("document.body.innerText.includes('ALPHA-RENAMED')", 5000, "row renamed ALPHA-RENAMED");
    const patches = apiReqs("PATCH", `/api/instances/${betaId}`);
    assert(patches.length === 2 && patches[1].csrf === CSRF && Object.keys(patches[1].body).sort().join(",") === "compressionLevel,name", "second PATCH payload", patches);
    return { banner: info.banner, patch2: patches[1].body };
  });

  await test("E2E-IN-06", "启动失败 409 PORT_CONFLICT：错误条含错误码+中文处置建议（记录 F-01 low 文案多提 targetPort）、Toast、行仍已停止；再次启动成功（CSRF）", async () => {
    flags.failNextStart409 = true;
    await clickRowBtn("ALPHA-RENAMED", "启动");
    await waitFor("document.querySelector('.error-banner')?.innerText.includes('PORT_CONFLICT')", 5000, "409 error banner");
    const info = await ev(`(() => ({ banner: document.querySelector('.error-banner')?.innerText || '', toast: document.querySelector('.toast-viewport')?.innerText || '', row: ${rowScope("ALPHA-RENAMED")}?.innerText || '' }))()`);
    assert(info.banner.includes("操作未完成") && info.banner.includes("启动实例失败：端口冲突（错误码：PORT_CONFLICT）") && info.banner.includes("端口冲突：代理端口、隧道端口与目标端口需互不相同"), "409 banner", info.banner);
    assert(info.toast.includes("启动实例失败"), "409 toast", info.toast);
    assert(info.row.includes("已停止") && info.row.includes("启动"), "row still stopped", info.row);
    await shot("12-instances-start-409-f01");
    const f01 = info.banner.includes("目标端口需互不相同") ? "F-01 low 复现：PORT_CONFLICT 处置建议仍含「目标端口需互不相同」" : "F-01 文案已修正";
    await clickRowBtn("ALPHA-RENAMED", "启动");
    await waitFor(rowScope("ALPHA-RENAMED") + "?.innerText.includes('运行中')", 5000, "start retry succeeds");
    const starts = apiReqs("POST", `/api/instances/${betaId}/start`);
    assert(starts.length === 2 && starts.every((r) => r.csrf === CSRF), "start requests/CSRF", starts);
    await waitFor("document.querySelector('.toast-viewport')?.innerText.includes('实例「ALPHA-RENAMED」已启动')", 3000, "start toast");
    return { f01, banner: info.banner, starts: starts.length };
  });

  await test("E2E-IN-07", "停止运行中实例 → 已停止；删除停止实例：二次确认（取消不删/确认才删 +CSRF），Toast、行移除", async () => {
    await clickRowBtn("ALPHA-RENAMED", "停止");
    await waitFor(rowScope("ALPHA-RENAMED") + "?.innerText.includes('已停止')", 5000, "stop success");
    assert(apiReqs("POST", `/api/instances/${betaId}/stop`).length === 1 && apiReqs("POST", `/api/instances/${betaId}/stop`)[0].csrf === CSRF, "stop csrf");
    await clickRowBtn("ALPHA-RENAMED", "删除");
    await waitFor("document.querySelector('.modal')?.innerText.includes('删除实例')", 4000, "delete confirm");
    let dlg = await ev("(() => { const m = document.querySelector('.modal'); return { text: m?.innerText || '', role: m?.getAttribute('role'), modal: m?.getAttribute('aria-modal') }; })()");
    assert(dlg.text.includes("确定删除实例「ALPHA-RENAMED」吗") && dlg.text.includes("无法恢复") && dlg.role === "dialog" && dlg.modal === "true", "delete confirm content/semantics", dlg);
    await shot("13-instances-delete-confirm");
    await ev(clickButtonExact("document.querySelector('.modal')", "取消"));
    await waitFor("!document.querySelector('.modal')", 3000, "confirm closed by cancel");
    assert(calls.remove === 0 && apiReqs("DELETE", `/api/instances/${betaId}`).length === 0, "cancel must not delete", calls);
    await clickRowBtn("ALPHA-RENAMED", "删除");
    await waitFor("document.querySelector('.modal')?.innerText.includes('删除实例')", 4000, "delete confirm again");
    await ev(clickButtonExact("document.querySelector('.modal')", "确认删除"));
    await waitFor("!document.querySelector('.modal')", 4000, "delete dialog closed");
    await waitFor("![...document.querySelectorAll('tr')].some(r => r.innerText.includes('ALPHA-RENAMED'))", 5000, "row removed");
    const dels = apiReqs("DELETE", `/api/instances/${betaId}`);
    assert(calls.remove === 1 && dels.length === 1 && dels[0].csrf === CSRF, "delete request/CSRF", dels);
    await waitFor("document.querySelector('.toast-viewport')?.innerText.includes('实例「ALPHA-RENAMED」已删除')", 2500, "delete toast");
    const toast = await ev("document.querySelector('.toast-viewport')?.innerText || ''");
    assert(toast.includes("实例「ALPHA-RENAMED」已删除"), "delete toast", toast);
    const rows = await ev("[...document.querySelectorAll('section[aria-labelledby=\"instances-table-title\"] tbody tr')].length");
    assert(rows === 3, "rows now alpha-renamed+gamma+delta (3)", rows);
    return { deletedRow: "ALPHA-RENAMED", remainingRows: rows };
  });

  await test("E2E-IN-08", "令牌面板：完整令牌/真实端口/客户端命令/TLS 提示；复制令牌与复制命令落入剪贴板；二次确认轮换（先失败重试、再成功）：新令牌即时显示、旧令牌失效提示、旧命令更新；收起面板", async () => {
    await clickRowBtn("alpha-renamed", "令牌");
    await waitFor("document.querySelector('[data-testid=tunnel-token-value]')?.innerText === 'tok_alpha_0123456789abcdef'", 4000, "token panel open");
    const info = await ev(`(() => { const p = [...document.querySelectorAll('section')].find(s => s.innerText.includes('客户端接入令牌 · alpha-renamed')); return { text: p?.innerText || '', token: p?.querySelector('[data-testid=tunnel-token-value]')?.innerText || '', cmd: p?.querySelector('[data-testid=client-command-example]')?.innerText || '', expanded: (() => { const tr = [...document.querySelectorAll('tr')].find(r => r.innerText.includes('alpha-renamed')); const b = tr && [...tr.querySelectorAll('button')].find(x => x.innerText.includes('令牌')); return b ? b.getAttribute('aria-expanded') : null; })() }; })()`);
    assert(info.token === "tok_alpha_0123456789abcdef" && info.expanded === "true", "token value/aria-expanded", info);
    assert(info.cmd.includes("httpx-client.exe --server-host <服务器地址> --server-port 18443 --token tok_alpha_0123456789abcdef --tls-ca <CA证书路径>"), "client command", info.cmd);
    assert(info.text.includes("隧道端口：18443") && info.text.includes(alphaId) && info.text.includes("HTTPPROXY_TUNNEL_TOKEN") && info.text.includes("--insecure") && info.text.includes("实例保持运行并等待新的客户端重新连接"), "panel hints", info.text.slice(0, 500));
    await shot("14-instances-token-panel");
    // copy token & command
    await ev(`(() => { const p = [...document.querySelectorAll('section')].find(s => s.innerText.includes('客户端接入令牌 · alpha-renamed')); const b = [...p.querySelectorAll('button')].find(x => x.innerText.trim() === '复制令牌'); if (!b) throw new Error('copy token button missing'); b.click(); return true; })()`);
    await waitFor("window.__copied && window.__copied.length === 1", 3000, "token copied");
    await ev(`(() => { const p = [...document.querySelectorAll('section')].find(s => s.innerText.includes('客户端接入令牌 · alpha-renamed')); const b = [...p.querySelectorAll('button')].find(x => x.innerText.trim() === '复制命令'); if (!b) throw new Error('copy cmd button missing'); b.click(); return true; })()`);
    await waitFor("window.__copied && window.__copied.length === 2", 3000, "command copied");
    const copied = await ev("window.__copied");
    assert(copied[0] === "tok_alpha_0123456789abcdef" && copied[1] === info.cmd, "clipboard contents", copied);
    await waitFor("(() => { const p = [...document.querySelectorAll('section')].find(s => s.innerText.includes('客户端接入令牌 · alpha-renamed')); return p && [...p.querySelectorAll('button')].some(x => x.innerText.trim() === '已复制'); })()", 2500, "copied label shown");
    // rotate: cancel first
    await clickBtn("重新生成令牌");
    await waitFor("document.querySelector('.modal')?.innerText.includes('重新生成隧道令牌')", 4000, "rotate confirm");
    let modalText = await ev("document.querySelector('.modal')?.innerText || ''");
    assert(modalText.includes("旧令牌会立即失效") && modalText.includes("确认重新生成"), "rotate confirm text", modalText);
    await ev(clickButtonExact("document.querySelector('.modal')", "取消"));
    await waitFor("!document.querySelector('.modal')", 3000, "rotate cancel");
    assert(calls.rotate === 0, "cancel rotate no call");
    // rotate failure then retry success
    flags.failNextRotate = true;
    await clickBtn("重新生成令牌");
    await waitFor("document.querySelector('.modal')?.innerText.includes('重新生成隧道令牌')", 4000, "rotate confirm 2");
    await ev(clickButtonExact("document.querySelector('.modal')", "确认重新生成"));
    await waitFor("document.body.innerText.includes('令牌轮换失败') && document.body.innerText.includes('模拟令牌轮换故障')", 5000, "rotate failure banner");
    assert(calls.rotate === 1 && (await fieldValue("nonexistent")) === null, "rotate call 1");
    let tok = await ev("document.querySelector('[data-testid=tunnel-token-value]')?.innerText || ''");
    assert(tok === "tok_alpha_0123456789abcdef", "token unchanged after failure", tok);
    // retry via ErrorBanner button 重试 -> opens confirm -> confirm success
    await ev(`(() => { const b = [...document.querySelectorAll('.error-banner')].find(x => x.innerText.includes('令牌轮换失败')); const btn = b && [...b.querySelectorAll('button')].find(x => x.innerText.includes('重试')); if (!btn) throw new Error('rotate retry button missing'); btn.click(); return true; })()`);
    await waitFor("document.querySelector('.modal')?.innerText.includes('重新生成隧道令牌')", 4000, "rotate confirm after retry");
    await ev(clickButtonExact("document.querySelector('.modal')", "确认重新生成"));
    await waitFor("document.querySelector('[data-testid=tunnel-token-value]')?.innerText === 'rot_new_fe1_token_1_ABCDEFGHIJKLMNOPQRST'", 6000, "rotated token shown");
    const after = await ev(`(() => { const p = [...document.querySelectorAll('section')].find(s => s.innerText.includes('客户端接入令牌 · alpha-renamed')); return { token: p?.querySelector('[data-testid=tunnel-token-value]')?.innerText || '', cmd: p?.querySelector('[data-testid=client-command-example]')?.innerText || '', text: p?.innerText || '', toast: document.querySelector('.toast-viewport')?.innerText || '', oldPresent: (p?.innerText || '').includes('tok_alpha_0123456789abcdef') }; })()`);
    assert(after.token === "rot_new_fe1_token_1_ABCDEFGHIJKLMNOPQRST" && after.cmd.includes("rot_new_fe1_token_1_ABCDEFGHIJKLMNOPQRST") && !after.oldPresent, "rotated token/cmd/old removed", after);
    assert(after.text.includes("令牌已更新") && after.text.includes("旧令牌已立即失效") && after.text.includes("已连接的旧客户端已被服务端断开") && after.text.includes("令牌轮换失败") === false, "rotation note/error cleared", after.text.slice(0, 700));
    assert(after.toast.includes("令牌已重新生成"), "rotate toast", after.toast);
    const rotates = apiReqs("POST", `/api/instances/${alphaId}/token/rotate`);
    assert(rotates.length === 2 && rotates.every((r) => r.csrf === CSRF), "rotate requests/CSRF", rotates);
    await shot("15-instances-token-rotated");
    await ev(`(() => { const p = [...document.querySelectorAll('section')].find(s => s.innerText.includes('客户端接入令牌 · alpha-renamed')); const b = p && [...p.querySelectorAll('button')].find(x => x.innerText.trim() === '关闭面板'); if (!b) throw new Error('close token panel button missing'); b.click(); return true; })()`);
    await waitFor("![...document.querySelectorAll('section')].some(s => s.innerText.includes('客户端接入令牌 · alpha-renamed'))", 3000, "token panel closed");
    return { copiedCount: copied.length, rotates: rotates.length, f01: "F-01 low 已单独在 E2E-IN-06 记录" };
  });
}

async function main() {
  if (!fs.existsSync(OUT)) throw new Error("web/out missing: " + OUT);
  const server = http.createServer((req, res) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => {
      try {
        const u = new URL(req.url, "http://127.0.0.1");
        if (u.pathname.startsWith("/api/")) handleApi(req, res, u.pathname, Buffer.concat(chunks).toString("utf8"));
        else serveStatic(req, res, u.pathname);
      } catch (e) { try { sendJson(res, 500, { error: { code: "MOCK_ERROR", message: String(e) } }); } catch {} }
    });
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  baseUrl = `http://127.0.0.1:${port}`;
  const profileDir = fs.mkdtempSync(path.join(os.tmpdir(), "httpx-fe1-edge-"));
  const edgeOut = fs.openSync(path.join(RUN, "edge-stderr.log"), "w");
  const edge = spawn(EDGE, ["--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-background-networking", "--disable-sync", "--disable-default-apps", "--window-size=1440,1000", "--remote-debugging-port=0", `--user-data-dir=${profileDir}`, "about:blank"], { stdio: ["ignore", "ignore", edgeOut] });
  const cleanup = async () => {
    const profileName = path.basename(profileDir);
    try { if (edge.pid) spawnSync("taskkill", ["/PID", String(edge.pid), "/T", "/F"], { stdio: "ignore" }); } catch {}
    // Edge 的 crashpad/utility 子进程可能脱离 launcher 进程树；按唯一 profile 名精确清理本次创建的 headless 进程。
    try {
      spawnSync("powershell.exe", ["-NoProfile", "-Command", `Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like '*${profileName}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }`], { stdio: "ignore", timeout: 15000 });
    } catch {}
    await sleep(1200);
    try { server.closeAllConnections?.(); } catch {}
    try { await new Promise((resolve) => server.close(() => resolve())); } catch {}
    try { fs.closeSync(edgeOut); } catch {}
    for (let i = 0; i < 12 && fs.existsSync(profileDir); i++) {
      try { fs.rmSync(profileDir, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }); } catch {}
      if (fs.existsSync(profileDir)) await sleep(300);
    }
    if (fs.existsSync(profileDir)) console.error("WARN cleanup: profileDir still exists: " + profileDir);
    else console.log("CLEANUP_OK profile removed: " + profileName);
  };
  try {
    const devPortFile = path.join(profileDir, "DevToolsActivePort");
    let devPort = null;
    for (let i = 0; i < 200 && !devPort; i++) {
      if (fs.existsSync(devPortFile)) { const first = fs.readFileSync(devPortFile, "utf8").split(/\r?\n/)[0].trim(); if (first) devPort = Number(first); }
      if (!devPort) await sleep(100);
    }
    if (!devPort) throw new Error("Edge DevTools port not available; stderr=" + fs.readFileSync(path.join(RUN, "edge-stderr.log"), "utf8").slice(-800));
    const targets = await (await fetch(`http://127.0.0.1:${devPort}/json/list`)).json();
    const page = targets.find((t) => t.type === "page");
    if (!page) throw new Error("no page target");
    cdp = await CDP.connect(page.webSocketDebuggerUrl);
    cdp.on("Runtime.exceptionThrown", (p) => exceptions.push({ text: p.exceptionDetails?.text, desc: p.exceptionDetails?.exception?.description, url: p.exceptionDetails?.url, line: p.exceptionDetails?.lineNumber }));
    cdp.on("Runtime.consoleAPICalled", (p) => {
      const vals = (p.args || []).map((a) => a.value !== undefined ? String(a.value) : (a.description || a.type));
      if (p.type === "error") consoleErrors.push(vals.join(" "));
      else if (p.type === "warning") consoleWarnings.push(vals.join(" "));
    });
    cdp.on("Log.entryAdded", (p) => { const en = p.entry || {}; if (en.level === "error" || en.level === "warning") networkErrors.push({ level: en.level, source: en.source, text: en.text, url: en.url }); });
    cdp.on("Network.requestWillBeSent", (p) => { const u = p.request?.url || ""; if (!u.startsWith(baseUrl) && !u.startsWith("data:") && !u.startsWith("about:") && !u.startsWith("blob:")) externalRequests.push(u); });
    await cdp.send("Page.enable"); await cdp.send("Runtime.enable"); await cdp.send("Network.enable"); await cdp.send("Log.enable");
    await cdp.send("Emulation.setDeviceMetricsOverride", { width: 1440, height: 1000, deviceScaleFactor: 1, mobile: false });
    await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: "window.__copied = []; try { Object.defineProperty(navigator, 'clipboard', { value: { writeText: async (t) => { window.__copied.push(String(t)); } }, configurable: true }); } catch (e) {}" });

    await runOverviewGroup();
    await runStateGroup();
    await runInstancesGroup();

    await test("E2E-ENV-01", "全局：无未捕获 pageerror、无应用 console.error、无外部网络请求、FE-1 页面/静态资源无 404（WIP 路由预取/RSC .txt 404 见观察）", async () => {
      assert(exceptions.length === 0, "uncaught exceptions: " + JSON.stringify(exceptions));
      assert(consoleErrors.length === 0, "console errors: " + JSON.stringify(consoleErrors));
      assert(externalRequests.length === 0, "external requests: " + JSON.stringify(externalRequests));
      const coreFails = static404s.filter((p) => p === "/" || p === "/instances" || p === "/login" || /\.(js|css|html|woff2|png|svg|ico)$/.test(p));
      assert(coreFails.length === 0, "FE-1 core page/static asset returned 404: " + JSON.stringify(coreFails));
      return { exceptions: exceptions.length, consoleErrors: consoleErrors.length, consoleWarnings: consoleWarnings.length, networkErrorEntries: networkErrors.length, externalRequests: externalRequests.length, static404s: [...new Set(static404s)] };
    });
  } finally {
    try { if (cdp) cdp.close(); } catch {}
    await cleanup();
  }
  const passed = results.filter((r) => r.passed).length;
  const failed = results.length - passed;
  const summary = { schema: "httpx.fe1-e2e.t45.v1", executedAt: new Date().toISOString(), baseUrl, node: process.version, edge: EDGE, total: results.length, passed, failed, results, exceptions, consoleErrors, consoleWarnings, externalRequests, networkErrors, static404s: [...new Set(static404s)], requestLog, finalCalls: calls };
  fs.writeFileSync(path.join(RUN, "e2e-results.json"), JSON.stringify(summary, null, 2));
  fs.writeFileSync(path.join(RUN, "e2e-requests.json"), JSON.stringify(requestLog, null, 2));
  fs.writeFileSync(path.join(RUN, "e2e-console.json"), JSON.stringify({ exceptions, consoleErrors, consoleWarnings, externalRequests, networkErrors }, null, 2));
  console.log(`FE1_E2E_SUMMARY total=${results.length} passed=${passed} failed=${failed} exceptions=${exceptions.length} consoleErrors=${consoleErrors.length} external=${externalRequests.length}`);
  process.exit(failed === 0 && exceptions.length === 0 && consoleErrors.length === 0 && externalRequests.length === 0 ? 0 : 1);
}
main().catch((e) => { console.error("FE1_E2E_FATAL", e && e.stack || e); process.exit(2); });
