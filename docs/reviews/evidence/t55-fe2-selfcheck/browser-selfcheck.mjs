// t55 WP-FE-2 repair self-check — real browser integration (Edge headless + cached playwright-core, no new project deps).
// Starts an in-process mock backend + static server for web/out, then verifies:
//   F-01  Config save integration: TLS-only cert/key edits send BOTH tlsCertFile & tlsKeyFile (server strictly rejects partial TLS PATCH);
//         both cleared -> explicit nulls; single filled -> client blocks (no PATCH); non-TLS minimal PATCH unchanged.
//   F-02  Config first-paint loading while GET /api/config is held; first-load failure banner + 重试加载; retry success shows form.
//   F-03  Metrics switch instance with snapshot request held -> loading, old-filter data hidden; failure -> current error + no old data;
//         retry -> new filter data; history metric/range held/failed -> old chart hidden + loading/error; late old-filter history ignored;
//         same-filter refresh failure keeps same-filter data with error banner.
// Run (after building web/out):  node new/docs/reviews/evidence/t55-fe2-selfcheck/browser-selfcheck.mjs
// Env: PLAYWRIGHT_CORE_PATH (optional path to playwright-core index.mjs); PORT (optional, default 0 = random).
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
const INSTANCE_A = "11111111-1111-4111-8111-111111111111";
const INSTANCE_B = "22222222-2222-4222-8222-222222222222";
const PLAYWRIGHT_CORE =
  process.env.PLAYWRIGHT_CORE_PATH ||
  "D:/CDriveCache/npm-cache/_npx/b48a3ddefa030334/node_modules/playwright-core/index.mjs";
if (!fs.existsSync(path.join(OUT_ROOT, "config.html")) || !fs.existsSync(path.join(OUT_ROOT, "metrics.html"))) {
  console.error("web/out missing config.html/metrics.html — run `npm run build` in new/web first.");
  process.exit(2);
}
const { chromium } = await import(pathToFileURL(PLAYWRIGHT_CORE).href);

const iso = (ms) => new Date(ms).toISOString();
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const pad2 = (n) => String(n).padStart(2, "0");
const fmtTimeLocal = (ms) => {
  const d = new Date(ms);
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}:${pad2(d.getSeconds())}`;
};

// ===========================================================================
// mock backend state
// ===========================================================================
const READONLY = { dataDir: "D:\\proxy\\new\\data", staticDir: "D:\\proxy\\new\\web\\out", metricsDbPath: "D:\\proxy\\new\\data\\metrics\\metrics.db", version: "0.1.0" };
const APPLY_MODE = { adminBind: "restart", adminPort: "restart", tlsCertFile: "restart", tlsKeyFile: "restart", sessionTtlSeconds: "hot", logLevel: "hot", logRetentionDays: "hot", auditRetentionDays: "hot", metricsEnabled: "hot", metricsIntervalSeconds: "hot", metricsRetentionDays: "hot", metricsMaxIps: "hot", metricsMaxPaths: "hot", metricsStoreTopIps: "hot", metricsStoreTopPaths: "hot" };
const DEFAULT_VALUES = { adminBind: "0.0.0.0", adminPort: 9443, tlsCertFile: "certs/a.crt", tlsKeyFile: "certs/a.key", sessionTtlSeconds: 43200, logLevel: "info", logRetentionDays: 7, auditRetentionDays: 90, metricsEnabled: true, metricsIntervalSeconds: 10, metricsRetentionDays: 7, metricsMaxIps: 10000, metricsMaxPaths: 1000, metricsStoreTopIps: 100, metricsStoreTopPaths: 100 };

function makeGate(extra = {}) {
  let release;
  const promise = new Promise((resolve) => { release = resolve; });
  return { ...extra, promise, release: () => release() };
}
const state = {};
function resetState() {
  state.configValues = { ...DEFAULT_VALUES };
  state.effectiveRestart = { adminBind: "0.0.0.0", adminPort: 9443, tlsCertFile: "certs/a.crt", tlsKeyFile: "certs/a.key" };
  state.configGetCalls = 0;
  state.configGetFail = false;
  state.configGetGate = null;
  state.configPatchRequests = [];
  state.strictTlsViolations = 0;
  state.snapshotCalls = [];
  state.historyCalls = [];
  state.snapshotGate = null;
  state.historyGate = null;
  state.failSnapshot = new Set();
  state.failHistory = new Set();
}
resetState();

function pendingRestart() {
  return ["adminBind", "adminPort", "tlsCertFile", "tlsKeyFile"].filter((field) => state.configValues[field] !== state.effectiveRestart[field]);
}
function configView() {
  return {
    values: { ...state.configValues },
    effective: { ...state.configValues, ...state.effectiveRestart, ...READONLY },
    pendingRestart: pendingRestart(),
    applyMode: { ...APPLY_MODE },
    readOnly: { ...READONLY },
  };
}

function buildBuckets() {
  const buckets = {};
  const latPrefixes = ["latency.server", "latency.target", "duration.targetSse", "duration.sse"];
  const latSuffixes = ["10ms", "50ms", "100ms", "500ms", "1s", "5s", ">5s", "total"];
  latPrefixes.forEach((prefix, pi) => latSuffixes.forEach((suffix, si) => { buckets[`${prefix}.${suffix}`] = (pi + 1) * (si + 1); }));
  const sizePrefixes = ["size.request", "size.response", "size.targetResponse"];
  const sizeSuffixes = ["1KB", "10KB", "100KB", "1MB", ">1MB", "total"];
  sizePrefixes.forEach((prefix, pi) => sizeSuffixes.forEach((suffix, si) => { buckets[`${prefix}.${suffix}`] = (pi + 1) * (si + 2); }));
  return buckets;
}
function baseSnapshot() {
  return {
    enabled: true,
    ts: Math.floor(Date.now() / 1000),
    role: "server",
    intervalSeconds: 10,
    uptimeSeconds: 3725,
    totals: {
      "http.requests": 128, "http.blocked": 3, "http.requestBytes": 2500000, "http.responseBytes": 10485760,
      "sse.events": 42, "sse.bytes": 8192, "sse.streams.started": 5, "sse.streams.completed": 3, "sse.streams.aborted": 1,
      "requests.completed": 125, "requests.failed": 3, "requests.durationMs": 6400,
      "tunnel.opens": 7, "tunnel.closes": 2, "tunnel.packetsOut": 40, "tunnel.packetsIn": 55, "tunnel.bytesOut": 120000,
      "tunnel.bytesIn": 180000, "tunnel.payloadOut": 400000, "tunnel.payloadIn": 600000, "tunnel.heartbeatsOut": 9, "tunnel.heartbeatsIn": 9,
      "target.requests": 120, "target.requestBytes": 2000000, "target.responseBytes": 9000000, "target.sseEvents": 40, "target.sseBytes": 8000,
      "target.failures": 2, errors: 4,
      "latency.server.count": 125, "latency.server.sumMs": 6400, "latency.target.count": 120, "latency.target.sumMs": 7200,
      "duration.targetSse.count": 4, "duration.targetSse.sumMs": 1200, "duration.sse.count": 4, "duration.sse.sumMs": 1300,
    },
    deltas: {
      "http.requests": 7, "http.blocked": 1, "http.requestBytes": 50000, "http.responseBytes": 100000, "sse.events": 2, "sse.bytes": 512,
      "requests.completed": 7, "requests.failed": 0, "tunnel.packetsOut": 3, "tunnel.packetsIn": 4, "tunnel.bytesOut": 1000, "tunnel.bytesIn": 1500,
      "target.requests": 7, "target.failures": 0, "target.responseBytes": 90000, errors: 0,
    },
    rates: {
      "http.requests@1s": 0.4, "http.requests@10s": 0.7, "http.requests@1m": 0.5,
      "http.requestBytes@1s": 512, "http.requestBytes@10s": 1024.5, "http.requestBytes@1m": 800,
      "http.responseBytes@1s": 2048, "http.responseBytes@10s": 4096.25, "http.responseBytes@1m": 3000,
      "sse.events@1s": 0, "sse.events@10s": 0.2, "sse.events@1m": 0.1, "sse.bytes@1s": 0, "sse.bytes@10s": 51.2, "sse.bytes@1m": 34,
      "tunnel.bytesOut@1s": 0, "tunnel.bytesOut@10s": 12, "tunnel.bytesOut@1m": 8, "tunnel.bytesIn@1s": 0, "tunnel.bytesIn@10s": 16, "tunnel.bytesIn@1m": 10,
      "target.requests@1s": 0.4, "target.requests@10s": 0.7, "target.requests@1m": 0.5, "errors@1s": 0, "errors@10s": 0, "errors@1m": 0,
    },
    trends: {
      "http.requests@1m": 30, "http.requests@10m": 300, "http.requests@1h": 1800, "http.requests@24h": 43200,
      "http.requestBytes@1m": 1000, "http.requestBytes@10m": 10000, "http.requestBytes@1h": 60000, "http.requestBytes@24h": 1440000,
      "http.responseBytes@1m": 2000, "http.responseBytes@10m": 20000, "http.responseBytes@1h": 300000, "http.responseBytes@24h": 10000000,
      "sse.events@1m": 5, "sse.events@10m": 50, "sse.events@1h": 300, "sse.events@24h": 7200,
      "errors@1m": 1, "errors@10m": 2, "errors@1h": 3, "errors@24h": 5,
    },
    requestSeries: [0, 1, 0, 2, 3, 1, 0, 4, 2, 1, 0, 0],
    sseSeries: [0, 0, 1, 0, 2, 0],
    gauges: { "requests.inFlight": 2, "target.inFlight": 1, "tunnel.active": 2, connectedClients: 2, "latency.server.maxMs": 420, "latency.target.maxMs": 380, "duration.targetSse.maxMs": 700, "duration.sse.maxMs": 720 },
    gaugePeaks: { "requests.inFlight": 5, "target.inFlight": 3 },
    methods: { GET: 80, POST: 30, PUT: 2, DELETE: 3, PATCH: 1, HEAD: 4, OPTIONS: 2, TRACE: 0, CONNECT: 0, OTHER: 6 },
    statusClasses: { "1xx": 0, "2xx": 120, "3xx": 2, "4xx": 4, "5xx": 2, "target.1xx": 0, "target.2xx": 115, "target.3xx": 1, "target.4xx": 3, "target.5xx": 1 },
    errorsByCategory: { target: 2, "tunnel.receive": 1, "handle.error": 1 },
    buckets: buildBuckets(),
    tunnel: {
      packetsOutByType: { REQUEST: 25, RESPONSE: 0, SSE_HEAD: 2, SSE_CHUNK: 5, SSE_END: 2, HEARTBEAT: 6, ABORT: 0, TARGET_RESULT: 0, WINDOW_UPDATE: 0 },
      packetsInByType: { REQUEST: 0, RESPONSE: 20, SSE_HEAD: 2, SSE_CHUNK: 10, SSE_END: 2, HEARTBEAT: 6, ABORT: 0, TARGET_RESULT: 5, WINDOW_UPDATE: 3 },
      compressionLevel: 12, window: "512KB",
    },
    ips: [
      { ip: "127.0.0.1", requests: 80, blocked: 1, requestBytes: 100000, responseBytes: 500000, errors: 1, inFlight: 1 },
      { ip: "10.0.0.8", requests: 20, blocked: 0, requestBytes: 20000, responseBytes: 50000, errors: 0, inFlight: 0 },
    ],
    ipsFromPreviousPeriod: false,
    paths: [
      { path: "/api/users/#", requests: 50, requestBytes: 80000, responseBytes: 400000, errors: 0 },
      { path: "/health", requests: 30, requestBytes: 1000, responseBytes: 3000, errors: 0 },
    ],
    pathsFromPreviousPeriod: false,
    instances: [],
    process: { uptimeSeconds: 3725, cpuPercent: 3.456, rssBytes: 157286400, threads: 12 },
    storage: { queueSize: 1, written: 256, dropped: 2, lastWriteMs: 12.5, writeFailures: 1, dbPath: "D:\\proxy\\new\\data\\metrics\\metrics.db" },
  };
}
function snapshotFor(instanceId) {
  const snap = baseSnapshot();
  if (instanceId === INSTANCE_A) {
    snap.totals["http.requests"] = 5;
    snap.totals.errors = 0;
    snap.rates["http.requests@10s"] = 0.1;
    snap.gauges.connectedClients = 1;
    snap.gauges["tunnel.active"] = 1;
    snap.methods.GET = 5;
    snap.statusClasses["2xx"] = 5;
    snap.errorsByCategory = { target: 0 };
    snap.ips = [{ ip: "127.0.0.1", requests: 5, blocked: 0, requestBytes: 1000, responseBytes: 3000, errors: 0, inFlight: 0 }];
    snap.paths = [{ path: "/api/users/#", requests: 5, requestBytes: 1000, responseBytes: 3000, errors: 0 }];
  } else if (instanceId === INSTANCE_B) {
    snap.totals["http.requests"] = 9;
    snap.rates["http.requests@10s"] = 0.2;
    snap.gauges.connectedClients = 0;
    snap.ips = [{ ip: "10.0.0.8", requests: 9, blocked: 0, requestBytes: 2000, responseBytes: 4000, errors: 0, inFlight: 0 }];
    snap.paths = [{ path: "/health", requests: 9, requestBytes: 200, responseBytes: 900, errors: 0 }];
  }
  return snap;
}
const HISTORY_BASE = { "http.requests": 1, "http.requestBytes": 100, "http.responseBytes": 200, "sse.events": 2, errors: 1, "tunnel.bytesOut": 50, "tunnel.bytesIn": 70, "target.requests": 9 };
function historyFor(instanceId, metric, range) {
  const stepSeconds = range === "1m" ? 10 : 60;
  const counts = { "1m": 6, "10m": 10, "1h": 12, "24h": 24 };
  const mult = instanceId === INSTANCE_A ? 3 : instanceId === INSTANCE_B ? 5 : 10;
  const extra = instanceId === INSTANCE_A ? 1 : instanceId === INSTANCE_B ? 2 : 0;
  const n = counts[range] ?? 12;
  const nowSec = Math.floor(Date.now() / 1000);
  const points = Array.from({ length: n }, (_, i) => ({ ts: nowSec - (n - 1 - i) * stepSeconds, value: (i + 1) * (HISTORY_BASE[metric] ?? 1) * mult + extra }));
  return { metric, range, stepSeconds, points };
}

// ===========================================================================
// HTTP server: static web/out (with Next dotted RSC payload mapping) + mock APIs
// ===========================================================================
const MIME = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8", ".txt": "text/plain; charset=utf-8", ".json": "application/json; charset=utf-8", ".ico": "image/x-icon", ".svg": "image/svg+xml", ".woff2": "font/woff2" };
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
function readBody(req) {
  return new Promise((resolve) => {
    let data = "";
    req.on("data", (chunk) => (data += chunk));
    req.on("end", () => resolve(data));
  });
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, "http://127.0.0.1");
  const pathname = decodeURIComponent(url.pathname);
  const method = req.method || "GET";
  if (pathname.startsWith("/api/")) {
    if (pathname === "/api/auth/session") return sendJson(res, 200, { authenticated: true, user: { username: "admin", role: "admin" }, csrfToken: CSRF, expiresAt: iso(Date.now() + 43200000) });
    if (pathname === "/api/auth/logout") { res.writeHead(204); res.end(); return; }
    if (pathname === "/api/instances" && method === "GET") return sendJson(res, 200, { items: [{ id: INSTANCE_A, name: "api-a" }, { id: INSTANCE_B, name: "api-b" }] });
    if (pathname === "/api/config" && method === "GET") {
      state.configGetCalls += 1;
      const gate = state.configGetGate;
      if (gate) await gate.promise;
      if (state.configGetFail) return sendError(res, 500, "INTERNAL_ERROR", "模拟的配置读取失败");
      return sendJson(res, 200, configView());
    }
    if (pathname === "/api/config" && method === "PATCH") {
      const raw = await readBody(req);
      let body = null;
      try { body = JSON.parse(raw); } catch { body = null; }
      const csrf = req.headers["x-csrf-token"] ?? null;
      const keys = body && typeof body === "object" && !Array.isArray(body) ? Object.keys(body) : [];
      const hasCert = keys.includes("tlsCertFile");
      const hasKey = keys.includes("tlsKeyFile");
      const record = (status, accepted) => state.configPatchRequests.push({ body, keys, hasCert, hasKey, csrf, status, accepted });
      if (!body || typeof body !== "object" || Array.isArray(body)) { record(400, false); return sendError(res, 400, "BAD_REQUEST", "请求体必须是对象"); }
      // 与真实服务端一致：同一 PATCH 中禁止只出现一个 TLS 字段（t55 F-01 的根因）。
      if (hasCert !== hasKey) {
        state.strictTlsViolations += 1;
        record(422, false);
        return sendError(res, 422, "VALIDATION_FAILED", "请求参数校验失败", [{ field: hasCert ? "tlsKeyFile" : "tlsCertFile", message: "tlsCertFile 与 tlsKeyFile 必须在同一 PATCH 中成对出现" }]);
      }
      const next = { ...state.configValues, ...body };
      if ((next.tlsCertFile === null) !== (next.tlsKeyFile === null)) {
        record(422, false);
        const missing = next.tlsCertFile === null ? "tlsCertFile" : "tlsKeyFile";
        return sendError(res, 422, "VALIDATION_FAILED", "请求参数校验失败", [{ field: missing, message: "证书文件与私钥文件必须同时为 null 或同时非 null" }]);
      }
      const lengthError = (typeof next.tlsCertFile === "string" && next.tlsCertFile.length > 1024) || (typeof next.tlsKeyFile === "string" && next.tlsKeyFile.length > 1024);
      if (lengthError) { record(422, false); return sendError(res, 422, "VALIDATION_FAILED", "请求参数校验失败", [{ field: "tlsCertFile", message: "TLS 路径不能超过 1024 个字符" }]); }
      state.configValues = { ...next };
      record(200, true);
      return sendJson(res, 200, configView());
    }
    if (pathname === "/api/metrics/snapshot" && method === "GET") {
      const instanceId = url.searchParams.get("instanceId") ?? "";
      state.snapshotCalls.push({ instanceId });
      const gate = state.snapshotGate;
      if (gate && gate.instanceId === instanceId) await gate.promise;
      if (state.failSnapshot.has(instanceId) || state.failSnapshot.has("*")) return sendError(res, 500, "INTERNAL_ERROR", "模拟的指标快照读取失败");
      return sendJson(res, 200, snapshotFor(instanceId));
    }
    if (pathname === "/api/metrics/history" && method === "GET") {
      const metric = url.searchParams.get("metric") ?? "";
      const range = url.searchParams.get("range") ?? "1h";
      const instanceId = url.searchParams.get("instanceId") ?? "";
      const key = `${instanceId}|${metric}|${range}`;
      state.historyCalls.push({ metric, range, instanceId, key });
      const gate = state.historyGate;
      if (gate && (gate.key === "*" || gate.key === key)) await gate.promise;
      if (state.failHistory.has("*") || state.failHistory.has(key)) return sendError(res, 500, "INTERNAL_ERROR", "模拟的历史趋势读取失败");
      if (!Object.prototype.hasOwnProperty.call(HISTORY_BASE, metric)) return sendError(res, 422, "VALIDATION_FAILED", "metric 非法");
      return sendJson(res, 200, historyFor(instanceId, metric, range));
    }
    return sendError(res, 404, "NOT_FOUND", "接口不存在");
  }

  // ---- static export + dotted RSC payload mapping ----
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
function releaseGate(name) {
  const gate = state[name];
  if (!gate) return;
  state[name] = null;
  gate.release();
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
  // CONFIG (F-02 first-paint loading + first-load failure/retry; F-01 save integration)
  // =====================================================================
  resetState();
  state.configGetGate = makeGate();
  await page.goto(`${APP}/config`, { waitUntil: "domcontentloaded" });
  const loadingSeen = await waitFor(async () => (await page.getByText("正在加载服务端配置…", { exact: true }).count()) === 1 && (await page.getByText("正在加载服务端配置…", { exact: true }).isVisible()), 4000, 40);
  const heldBody = await page.locator("body").innerText();
  const heldConfigCalls = state.configGetCalls;
  check("F02-01", "配置首屏 loading：GET /api/config 挂起时首帧即显示「正在加载服务端配置…」Spinner，不显示误导的「配置暂不可用」", loadingSeen !== null && heldConfigCalls >= 1 && heldBody.includes("正在加载服务端配置…") && !heldBody.includes("配置暂不可用") && (await page.locator("#config-field-adminPort").count()) === 0, { loadingSeen, heldConfigCalls });
  releaseGate("configGetGate");
  await page.locator("#config-field-adminPort").waitFor();
  await page.waitForTimeout(250);
  const formBody = await page.locator("body").innerText();
  const formValues = { adminBind: await page.locator("#config-field-adminBind").inputValue(), adminPort: await page.locator("#config-field-adminPort").inputValue(), tlsCertFile: await page.locator("#config-field-tlsCertFile").inputValue(), tlsKeyFile: await page.locator("#config-field-tlsKeyFile").inputValue(), logLevel: await page.locator("#config-field-logLevel").inputValue() };
  check("F02-02", "配置加载成功后：加载态消失、表单显示且 15 个控件与 GET 值正确（TLS a.crt/a.key、adminPort 9443）", !formBody.includes("正在加载服务端配置…") && !formBody.includes("配置暂不可用") && (await page.locator('input[id^="config-field-"], select[id^="config-field-"], textarea[id^="config-field-"]').count()) === 15 && formValues.adminBind === "0.0.0.0" && formValues.adminPort === "9443" && formValues.tlsCertFile === "certs/a.crt" && formValues.tlsKeyFile === "certs/a.key" && formValues.logLevel === "info", formValues);

  // first-load failure keeps loadError + retry; retry success shows form
  state.configGetFail = true;
  await page.reload({ waitUntil: "domcontentloaded" });
  await page.locator(".error-banner").waitFor();
  await page.waitForTimeout(200);
  const failBody = await page.locator("body").innerText();
  const failBanner = await page.locator(".error-banner").innerText();
  check("F02-03", "配置首载失败：显示「配置加载失败」错误条（含可读服务端错误）+「重试加载」+ 暂不可用引导，不显示表单/加载态", failBanner.includes("配置加载失败") && failBanner.includes("模拟的配置读取失败") && (await page.locator(".error-banner").getByRole("button", { name: "重试加载", exact: true }).count()) === 1 && failBody.includes("配置暂不可用，请点击上方「重试加载」。") && (await page.locator("#config-field-adminPort").count()) === 0 && !failBody.includes("正在加载服务端配置…"), failBanner.replace(/\s+/g, " ").slice(0, 140));
  state.configGetFail = false;
  await page.locator(".error-banner").getByRole("button", { name: "重试加载", exact: true }).click();
  await page.locator("#config-field-adminPort").waitFor();
  await page.waitForTimeout(250);
  check("F02-04", "配置首载失败后点击「重试加载」成功：错误条消失、表单出现且值正确", (await page.locator(".error-banner").count()) === 0 && (await page.locator("#config-field-adminPort").inputValue()) === "9443" && (await page.locator("#config-field-tlsCertFile").inputValue()) === "certs/a.crt" && !(await page.locator("body").innerText()).includes("正在加载服务端配置…"));

  // F-01 save integration against strict server (rejects single-field TLS PATCH)
  const saveAndWait = async (previousCount) => {
    await page.getByRole("button", { name: "保存修改", exact: true }).click();
    await waitFor(() => state.configPatchRequests.length > previousCount, 6000, 80);
    await page.waitForTimeout(200);
  };
  await page.locator("#config-field-tlsCertFile").fill("certs/a2.crt");
  await saveAndWait(0);
  let patch = state.configPatchRequests[0];
  let lastBody = patch?.body ?? {};
  let sortedKeys = patch ? [...patch.keys].sort() : [];
  check("F01-I1", "保存集成①：初始 cert=a.crt/key=a.key 只改 cert→a2.crt → PATCH 成对 {tlsCertFile:'certs/a2.crt', tlsKeyFile:'certs/a.key'}，服务端 200 接受（零单字段 TLS 违规）", state.configPatchRequests.length === 1 && patch.status === 200 && patch.accepted && patch.csrf === CSRF && sortedKeys.join(",") === "tlsCertFile,tlsKeyFile" && lastBody.tlsCertFile === "certs/a2.crt" && lastBody.tlsKeyFile === "certs/a.key" && Object.keys(lastBody).length === 2 && state.strictTlsViolations === 0, patch);
  await page.waitForFunction(() => document.querySelector("#config-field-tlsCertFile")?.value === "certs/a2.crt" && document.querySelector("#config-field-tlsKeyFile")?.value === "certs/a.key", null, { timeout: 5000 });
  const afterI1Body = await page.locator("body").innerText();
  check("F01-I1b", "保存集成①：成功后表单刷新为 cert=a2.crt/key=a.key，出现「待重启生效」+ Toast「配置已保存」，后端值已更新", afterI1Body.includes("待重启生效") && (await page.locator(".toast").filter({ hasText: "配置已保存" }).count()) >= 1 && state.configValues.tlsCertFile === "certs/a2.crt" && state.configValues.tlsKeyFile === "certs/a.key" && (await page.locator("#config-field-tlsCertFile").inputValue()) === "certs/a2.crt" && (await page.locator("#config-field-tlsKeyFile").inputValue()) === "certs/a.key");

  await page.locator("#config-field-tlsKeyFile").fill("certs/b2.key");
  await saveAndWait(1);
  patch = state.configPatchRequests[1];
  lastBody = patch?.body ?? {};
  sortedKeys = patch ? [...patch.keys].sort() : [];
  check("F01-I2", "保存集成②：只改 key→b2.key → PATCH 成对 {tlsCertFile:'certs/a2.crt'(未变也携带), tlsKeyFile:'certs/b2.key'}，服务端接受", state.configPatchRequests.length === 2 && patch.status === 200 && patch.accepted && sortedKeys.join(",") === "tlsCertFile,tlsKeyFile" && lastBody.tlsCertFile === "certs/a2.crt" && lastBody.tlsKeyFile === "certs/b2.key" && Object.keys(lastBody).length === 2 && state.strictTlsViolations === 0, patch);
  await page.waitForFunction(() => document.querySelector("#config-field-tlsKeyFile")?.value === "certs/b2.key", null, { timeout: 5000 });

  await page.locator("#config-field-logLevel").selectOption("debug");
  await saveAndWait(2);
  patch = state.configPatchRequests[2];
  lastBody = patch?.body ?? {};
  sortedKeys = patch ? [...patch.keys].sort() : [];
  check("F01-I3", "保存集成⑤：只改 logLevel→debug → PATCH 精确 {logLevel:'debug'}（不含 TLS 字段；非 TLS 最小 PATCH 保持）", state.configPatchRequests.length === 3 && patch.status === 200 && patch.accepted && sortedKeys.join(",") === "logLevel" && lastBody.logLevel === "debug" && Object.keys(lastBody).length === 1 && !patch.hasCert && !patch.hasKey, patch);
  await page.waitForFunction(() => document.querySelector("#config-field-logLevel")?.value === "debug", null, { timeout: 5000 });

  await page.locator("#config-field-tlsCertFile").fill("");
  await page.locator("#config-field-tlsKeyFile").fill("");
  await saveAndWait(3);
  patch = state.configPatchRequests[3];
  lastBody = patch?.body ?? {};
  sortedKeys = patch ? [...patch.keys].sort() : [];
  check("F01-I4", "保存集成③：同时清空 TLS → PATCH 显式 {tlsCertFile:null, tlsKeyFile:null}（两键均存在、值为 null），服务端接受且后端清为 null", state.configPatchRequests.length === 4 && patch.status === 200 && patch.accepted && sortedKeys.join(",") === "tlsCertFile,tlsKeyFile" && patch.hasCert && patch.hasKey && lastBody.tlsCertFile === null && lastBody.tlsKeyFile === null && state.configValues.tlsCertFile === null && state.configValues.tlsKeyFile === null && state.strictTlsViolations === 0, patch);
  await page.waitForFunction(() => document.querySelector("#config-field-tlsCertFile")?.value === "" && document.querySelector("#config-field-tlsKeyFile")?.value === "", null, { timeout: 5000 });

  await page.locator("#config-field-tlsCertFile").fill("certs/only.crt");
  await page.getByRole("button", { name: "保存修改", exact: true }).click();
  await page.waitForTimeout(450);
  const pairError = (await page.locator("#config-field-tlsKeyFile-error").count()) > 0 ? await page.locator("#config-field-tlsKeyFile-error").innerText() : "";
  check("F01-I5", "保存集成④：初始 null,null 只填 cert → 前端成对错误阻断，不发送 PATCH（请求数仍 4、后端仍 null），输入保留", state.configPatchRequests.length === 4 && pairError.includes("同时填写或同时留空") && (await page.locator("#config-field-tlsCertFile").inputValue()) === "certs/only.crt" && state.configValues.tlsCertFile === null && state.configValues.tlsKeyFile === null && state.strictTlsViolations === 0, { count: state.configPatchRequests.length, pairError });
  await page.getByRole("button", { name: "重置修改", exact: true }).click();
  await page.waitForTimeout(200);

  // =====================================================================
  // METRICS (F-03 request-key cache matching: pending / failure / late response / same-filter refresh failure)
  // =====================================================================
  resetState();
  state.historyGate = null;
  // initial TLS values in config state do not affect metrics page
  await page.goto(`${APP}/metrics`, { waitUntil: "load" });
  await page.getByRole("heading", { name: "指标", level: 1 }).waitFor();
  const statValue = (label) =>
    page.evaluate((target) => {
      const spans = Array.from(document.querySelectorAll("span"));
      const found = spans.find((el) => el.textContent && el.textContent.trim() === target);
      if (!found) return null;
      const card = found.parentElement && found.parentElement.parentElement;
      if (!card) return null;
      const valueEl = card.children[1];
      return valueEl ? valueEl.textContent.trim() : null;
    }, label);
  const chartLabel = async () => {
    const chart = page.locator('svg[data-testid="metrics-trend-chart"]');
    if ((await chart.count()) === 0) return null;
    return chart.first().getAttribute("aria-label");
  };
  const panel = (id) => page.locator(`[data-metrics-panel="${id}"]`);
  const initialOk = await waitFor(async () => (await statValue("请求总数")) === "128" && ((await chartLabel()) ?? "").includes("请求总数历史趋势图"), 8000, 150);
  let initialLabel = await chartLabel();
  check("F03-M0", "指标初始：全部实例快照 请求总数=128；历史 http.requests/1h 图 12 点最新 120；请求均不带 instanceId", initialOk !== null && initialLabel.includes("最新 120") && initialLabel.includes("12 个数据点") && state.snapshotCalls.every((c) => c.instanceId === "") && state.historyCalls.some((c) => c.instanceId === "" && c.metric === "http.requests" && c.range === "1h"), { initialLabel, snapshots: state.snapshotCalls, histories: state.historyCalls.slice(-3) });

  // M1: switch to api-a while snapshot request is held -> loading, no old global data; release -> api-a data
  state.snapshotGate = makeGate({ instanceId: INSTANCE_A });
  await page.locator("#metrics-instance-select").selectOption({ label: "api-a" });
  const reqStarted = await waitFor(() => state.snapshotCalls.some((c) => c.instanceId === INSTANCE_A), 4000, 80);
  const loadingShown = await waitFor(async () => (await page.getByText("正在加载指标快照…", { exact: true }).count()) === 1 && (await page.getByText("正在加载指标快照…", { exact: true }).isVisible()), 4000, 60);
  await page.waitForTimeout(300);
  const heldMeta = await page.locator(".page-actions").innerText();
  const heldMetricsBody = await page.locator("body").innerText();
  check("F03-M1a", "切换实例 api-a 且新快照挂起：显示「正在加载指标快照…」，旧「全部实例」分区/128/历史图全部隐藏，头部更新时间/周期为 —", reqStarted !== null && loadingShown !== null && (await page.locator("[data-metrics-panel]").count()) === 0 && !heldMetricsBody.includes("请求总数") && (await chartLabel()) === null && heldMeta.includes("更新时间：—") && heldMeta.includes("汇总周期：—") && !heldMetricsBody.includes("指标已关闭"), { reqStarted, loadingShown, meta: heldMeta.slice(0, 90) });
  releaseGate("snapshotGate");
  const aReady = await waitFor(async () => (await statValue("请求总数")) === "5" && ((await chartLabel()) ?? "").includes("请求总数历史趋势图"), 8000, 150);
  await page.waitForTimeout(300);
  const aLabel = await chartLabel();
  const aMeta = await page.locator(".page-actions").innerText();
  check("F03-M1b", "释放 api-a 快照后：显示 api-a 数据（请求总数=5、历史最新 37=12×3+1/12 点），快照+历史请求均带 instanceId=api-a；周期恢复 10 秒", aReady !== null && (await statValue("请求总数")) === "5" && aLabel.includes("最新 37") && aLabel.includes("12 个数据点") && state.snapshotCalls.some((c) => c.instanceId === INSTANCE_A) && state.historyCalls.some((c) => c.instanceId === INSTANCE_A && c.metric === "http.requests" && c.range === "1h") && aMeta.includes("汇总周期：10 秒") && (await page.locator("[data-metrics-panel]").count()) === 11, { aLabel, meta: aMeta.slice(0, 90) });

  // M2: switch to api-b with failing snapshot -> current error, no api-a data; history not requested for api-b until snapshot succeeds
  state.failSnapshot.add(INSTANCE_B);
  const historyCountBeforeB = state.historyCalls.length;
  await page.locator("#metrics-instance-select").selectOption({ label: "api-b" });
  const bFailed = await waitFor(async () => {
    const banner = page.locator(".error-banner").filter({ hasText: "指标快照加载失败" });
    return (await banner.count()) === 1 && state.snapshotCalls.some((c) => c.instanceId === INSTANCE_B);
  }, 6000, 120);
  await page.waitForTimeout(350);
  const bErrBanner = (await page.locator(".error-banner").count()) > 0 ? await page.locator(".error-banner").first().innerText() : "";
  const bFailBody = await page.locator("body").innerText();
  const bFailMeta = await page.locator(".page-actions").innerText();
  const bHistoryCalls = state.historyCalls.slice(historyCountBeforeB).filter((c) => c.instanceId === INSTANCE_B);
  check("F03-M2a", "切换 api-b 且快照失败：显示当前错误条（含 INTERNAL_ERROR+重试），不展示 api-a 旧数据/历史图，显示暂不可用占位，头部 —，不为 api-b 发历史请求", bFailed !== null && bErrBanner.includes("指标快照加载失败") && bErrBanner.includes("模拟的指标快照读取失败") && bErrBanner.includes("INTERNAL_ERROR") && (await page.locator("[data-metrics-panel]").count()) === 0 && !bFailBody.includes("请求总数") && (await chartLabel()) === null && bFailBody.includes("指标快照暂不可用，请点击上方「刷新」或错误条中的「重试」。") && bFailMeta.includes("更新时间：—") && bFailMeta.includes("汇总周期：—") && bHistoryCalls.length === 0, { banner: bErrBanner.replace(/\s+/g, " ").slice(0, 120), bHistoryCalls });
  state.failSnapshot.delete(INSTANCE_B);
  await page.locator(".error-banner").getByRole("button", { name: "重试", exact: true }).click();
  const bRetryOk = await waitFor(async () => (await statValue("请求总数")) === "9" && ((await chartLabel()) ?? "").includes("请求总数历史趋势图"), 8000, 150);
  await page.waitForTimeout(250);
  const bLabel = await chartLabel();
  check("F03-M2b", "api-b 失败后重试成功：错误条消失、显示 api-b 数据（请求总数=9、历史最新 62=12×5+2）、11 分区恢复", bRetryOk !== null && (await page.locator(".error-banner").count()) === 0 && (await statValue("请求总数")) === "9" && bLabel.includes("最新 62") && (await page.locator("[data-metrics-panel]").count()) === 11 && (await page.locator(".page-actions").innerText()).includes("汇总周期：10 秒"), { bLabel });

  // M3: trend metric switch while history request is held -> old requests chart hidden, loading placeholder; release -> errors chart
  state.historyGate = makeGate({ key: "*" });
  await page.locator("#metrics-trend-metric").selectOption("errors");
  const histReqStarted = await waitFor(() => state.historyCalls.some((c) => c.instanceId === INSTANCE_B && c.metric === "errors" && c.range === "1h"), 4000, 80);
  const histLoading = await waitFor(async () => (await panel("trends").getByText("正在加载历史趋势…", { exact: true }).count()) === 1, 4000, 60);
  await page.waitForTimeout(250);
  const histHeldBody = await page.locator("body").innerText();
  check("F03-M3a", "切换趋势指标 errors 且历史请求挂起：旧「请求总数」历史图被隐藏，趋势区显示「正在加载历史趋势…」；快照分区保持", histReqStarted !== null && histLoading !== null && (await chartLabel()) === null && !histHeldBody.includes("请求总数历史趋势图") && (await page.locator("[data-metrics-panel]").count()) === 11 && (await statValue("请求总数")) === "9", { histReqStarted, histLoading });
  releaseGate("historyGate");
  const errorsReady = await waitFor(async () => ((await chartLabel()) ?? "").includes("错误数历史趋势图"), 8000, 120);
  await page.waitForTimeout(250);
  const errorsLabel = await chartLabel();
  check("F03-M3b", "释放后显示 errors 历史图（12 点、最新 62=12×5+2），加载占位消失", errorsReady !== null && errorsLabel.includes("错误数历史趋势图") && errorsLabel.includes("12 个数据点") && errorsLabel.includes("最新 62") && (await panel("trends").getByText("正在加载历史趋势…", { exact: true }).count()) === 0, errorsLabel);

  // M4: history range switch to 24h with failing request -> current error + placeholder, old errors/1h chart hidden; retry -> 24h chart
  state.failHistory.add("*");
  await page.locator("#metrics-trend-range").selectOption("24h");
  const histFail = await waitFor(async () => {
    const banner = panel("trends").locator(".error-banner");
    return (await banner.count()) === 1 && (await banner.innerText()).includes("历史趋势加载失败");
  }, 6000, 120);
  await page.waitForTimeout(300);
  const histFailBanner = await panel("trends").locator(".error-banner").innerText();
  const histFailBody = await page.locator("body").innerText();
  check("F03-M4a", "切换趋势范围 24h 且历史请求失败：显示「历史趋势加载失败」+ INTERNAL_ERROR + 重试；旧 errors/1h 图不显示，显示历史数据暂不可用占位", histFail !== null && histFailBanner.includes("模拟的历史趋势读取失败") && histFailBanner.includes("INTERNAL_ERROR") && (await chartLabel()) === null && !histFailBody.includes("错误数历史趋势图") && histFailBody.includes("历史数据暂不可用，请点击上方「重试」。") && state.historyCalls.some((c) => c.instanceId === INSTANCE_B && c.metric === "errors" && c.range === "24h"), histFailBanner.replace(/\s+/g, " ").slice(0, 120));
  state.failHistory.delete("*");
  await panel("trends").locator(".error-banner").getByRole("button", { name: "重试", exact: true }).click();
  const errors24Ready = await waitFor(async () => ((await chartLabel()) ?? "").includes("错误数历史趋势图") && ((await chartLabel()) ?? "").includes("24 个数据点"), 8000, 120);
  await page.waitForTimeout(250);
  const errors24Label = await chartLabel();
  check("F03-M4b", "历史重试成功：错误条消失，显示 errors/24h 图（24 点、最新 122=24×5+2）", errors24Ready !== null && errors24Label.includes("最新 122") && (await panel("trends").locator(".error-banner").count()) === 0, errors24Label);

  // M5: hold api-b sse.events/24h, then switch instance to all -> all chart shown; late old-filter response must not replace it
  state.historyGate = makeGate({ key: `${INSTANCE_B}|sse.events|24h` });
  await page.locator("#metrics-trend-metric").selectOption("sse.events");
  const heldOldStarted = await waitFor(() => state.historyCalls.some((c) => c.instanceId === INSTANCE_B && c.metric === "sse.events" && c.range === "24h"), 4000, 80);
  await page.locator("#metrics-instance-select").selectOption("");
  const allReady = await waitFor(async () => (await statValue("请求总数")) === "128" && ((await chartLabel()) ?? "").includes("SSE 事件数历史趋势图"), 8000, 120);
  await page.waitForTimeout(300);
  const allLabelBeforeRelease = await chartLabel();
  releaseGate("historyGate"); // release the held api-b|sse.events|24h response (old generation)
  await page.waitForTimeout(600);
  const allLabelAfterRelease = await chartLabel();
  check("F03-M5", "切换回全部实例后：快照 128、历史 sse.events/24h（最新 480）正常显示；稍后迟到释放的 api-b 旧历史响应被丢弃，当前图与错误条不受影响", heldOldStarted !== null && allReady !== null && allLabelBeforeRelease.includes("SSE 事件数历史趋势图") && allLabelBeforeRelease.includes("24 个数据点") && allLabelBeforeRelease.includes("最新 480") && allLabelAfterRelease === allLabelBeforeRelease && (await page.locator(".error-banner").count()) === 0 && state.historyCalls.some((c) => c.instanceId === "" && c.metric === "sse.events" && c.range === "24h") && state.snapshotCalls.some((c) => c.instanceId === ""), { before: allLabelBeforeRelease, after: allLabelAfterRelease });

  // M6: same-filter snapshot refresh failure keeps same-filter data + error banner (existing behavior retained); retry clears
  state.failSnapshot.add("");
  await page.getByRole("button", { name: "刷新", exact: true }).click();
  const sameKeyFail = await waitFor(async () => (await page.locator(".error-banner").filter({ hasText: "指标快照加载失败" }).count()) === 1, 6000, 120);
  await page.waitForTimeout(300);
  const sameKeyBanner = await page.locator(".error-banner").filter({ hasText: "指标快照加载失败" }).innerText();
  const sameKeyChart = await chartLabel();
  check("F03-M6a", "同一筛选（全部实例）刷新失败：保留同筛选旧数据（请求总数=128、11 分区、SSE 图）+ 当前错误条（允许同筛选旧数据配错误提示）", sameKeyFail !== null && sameKeyBanner.includes("模拟的指标快照读取失败") && (await statValue("请求总数")) === "128" && (await page.locator("[data-metrics-panel]").count()) === 11 && sameKeyChart.includes("SSE 事件数历史趋势图"), { banner: sameKeyBanner.replace(/\s+/g, " ").slice(0, 120) });
  state.failSnapshot.delete("");
  await page.locator(".error-banner").getByRole("button", { name: "重试", exact: true }).click();
  const sameKeyRecovered = await waitFor(async () => (await page.locator(".error-banner").count()) === 0, 6000, 120);
  check("F03-M6b", "同筛选失败后重试成功：错误条消失，当前数据保持", sameKeyRecovered !== null && (await statValue("请求总数")) === "128" && (await page.locator("[data-metrics-panel]").count()) === 11);

  check("GLOBAL-01", "浏览器全程无未捕获 pageerror", pageErrors.length === 0, pageErrors);
  check("GLOBAL-02", "浏览器全程无外部请求（仅同源页面与 /api）", externalRequests.length === 0, externalRequests);
  info.strictTlsViolations = state.strictTlsViolations;
  info.patchCount = state.configPatchRequests.length;
  info.consoleErrors = consoleErrors;
} catch (error) {
  info.fatal = String(error && error.stack ? error.stack : error);
  console.error(`FATAL ${info.fatal.split("\n")[0]}`);
} finally {
  try { await Promise.race([browser ? browser.close() : Promise.resolve(), sleep(4000)]); } catch { /* ignore */ }
  try { await new Promise((resolve) => server.close(resolve)); } catch { /* ignore */ }
}

const failed = checks.filter((c) => !c.ok);
const output = { suite: "t55-fe2-selfcheck-browser", node: process.version, generatedAt: new Date().toISOString(), total: checks.length, passed: checks.length - failed.length, failed: failed.length, checks, info };
console.log(JSON.stringify(output, null, 2));
process.exit(failed.length === 0 && !info.fatal ? 0 : 1);
