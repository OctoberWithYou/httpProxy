/**
 * qa-auth Playwright 公共夹具（仅本目录使用；不修改 tests/common、tests/fixtures）。
 *
 * 每个测试：独立 dataDir + 动态 adminPort（通配双栈监听，UI 走 127.0.0.1，管理核对 API 可走 ::1），
 * 真实 httpx-server 进程 + Rust 同源托管的静态导出；浏览器上下文 1366×768 / zh-CN / ignoreHTTPSErrors。
 * 运行：cd new/tests/e2e/ui/playwright ; npm install ; npx playwright test
 */
import { test as base, expect, type BrowserContext, type Page } from '@playwright/test';
import { spawn, type ChildProcess } from 'node:child_process';
import * as crypto from 'node:crypto';
import * as fs from 'node:fs';
import * as http from 'node:http';
import * as https from 'node:https';
import * as net from 'node:net';
import * as path from 'node:path';

/** new/ repository root (playwright dir = new/tests/e2e/ui/playwright). */
export const NEW_ROOT = path.resolve(__dirname, '../../../..');
export const SERVER_BIN = process.env.HTTPX_SERVER_BIN || path.join(NEW_ROOT, 'target', 'release', 'httpx-server.exe');
export const CLIENT_BIN = process.env.HTTPX_CLIENT_BIN || path.join(NEW_ROOT, 'target', 'release', 'httpx-client.exe');
export const WEB_OUT = process.env.HTTPX_WEB_OUT || path.join(NEW_ROOT, 'web', 'out');
export const RUN_ID = process.env.HTTPX_RUN_ID || `ui-${Date.now()}`;
export const ARTIFACTS = path.join(process.env.HTTPX_ARTIFACTS_DIR || path.join(NEW_ROOT, 'tests', 'artifacts'), RUN_ID);
export const DEFAULT_PASSWORD = 'Liang12123';

export const sleep = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

export function randomHex(bytes = 4): string {
  return crypto.randomBytes(bytes).toString('hex');
}

export function randomTokenUrlSafe(): string {
  return crypto.randomBytes(32).toString('base64url');
}

// Chromium refuses to navigate to some well-known ports (ERR_UNSAFE_PORT), e.g. 1723 (PPTP), 6000, 6665-6669.
// The acceptance host leases ports from the full dynamic range, so skip them when allocating browser-facing ports.
const UNSAFE_PORTS = new Set<number>([
  1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101, 102, 103, 104, 109, 110,
  111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427, 465, 512, 513, 514, 515, 526, 530, 531, 532, 540,
  548, 554, 556, 563, 587, 601, 636, 989, 990, 993, 995, 1719, 1720, 1723, 2049, 3659, 4045, 5060, 5061, 6000, 6566,
  6665, 6666, 6667, 6668, 6669, 6697, 10080,
]);

export async function freePort(): Promise<number> {
  for (let attempt = 0; attempt < 60; attempt += 1) {
    const port = await new Promise<number>((resolve, reject) => {
      const srv = net.createServer();
      srv.unref();
      srv.once('error', reject);
      srv.listen(0, '127.0.0.1', () => {
        const allocated = (srv.address() as net.AddressInfo).port;
        srv.close(() => resolve(allocated));
      });
    });
    if (!UNSAFE_PORTS.has(port)) return port;
  }
  throw new Error('could not allocate a browser-safe free TCP port');
}

export async function waitFor(fn: () => Promise<boolean> | boolean, timeoutMs = 8000, intervalMs = 150, what = 'condition'): Promise<void> {
  const deadline = Date.now() + timeoutMs;
  let lastError: unknown = null;
  while (Date.now() < deadline) {
    try {
      if (await fn()) return;
    } catch (error) {
      lastError = error;
    }
    await sleep(intervalMs);
  }
  throw new Error(`timed out after ${timeoutMs}ms waiting for ${what}${lastError ? `: ${String(lastError)}` : ''}`);
}

// ---------------------------------------------------------------------------
// HTTPS client (self-signed admin cert tolerated; never follows redirects)
// ---------------------------------------------------------------------------

export interface ApiResponse {
  status: number;
  headers: http.IncomingHttpHeaders;
  body: string;
  buffer: Buffer;
  json(): any;
}

export function httpsRequest(
  port: number, host: string, method: string, pathname: string,
  opts: { headers?: Record<string, string>; body?: string; timeout?: number; localAddress?: string } = {},
): Promise<ApiResponse> {
  return new Promise((resolve, reject) => {
    const headers: Record<string, string> = { ...(opts.headers ?? {}) };
    const lower = Object.keys(headers).map((k) => k.toLowerCase());
    if (!lower.includes('host')) headers.Host = host.includes(':') ? `[${host}]:${port}` : `${host}:${port}`;
    if (opts.body !== undefined && !lower.includes('content-length')) headers['Content-Length'] = String(Buffer.byteLength(opts.body));
    if (!lower.includes('connection')) headers.Connection = 'close';
    const req = https.request(
      { host, port, method, path: pathname, headers, rejectUnauthorized: false, servername: 'localhost', timeout: opts.timeout ?? 20000, localAddress: opts.localAddress },
      (res) => {
        const chunks: Buffer[] = [];
        res.on('data', (chunk) => chunks.push(Buffer.from(chunk)));
        res.on('end', () => {
          const buffer = Buffer.concat(chunks);
          const body = buffer.toString('utf8');
          resolve({
            status: res.statusCode ?? 0, headers: res.headers, body, buffer,
            json: () => JSON.parse(body),
          });
        });
      },
    );
    req.on('timeout', () => req.destroy(new Error(`request timeout: ${method} ${pathname}`)));
    req.on('error', reject);
    if (opts.body !== undefined) req.write(opts.body);
    req.end();
  });
}

function extractCookie(setCookie: string | string[] | undefined): string {
  const list = Array.isArray(setCookie) ? setCookie : setCookie ? [setCookie] : [];
  for (const raw of list) {
    const match = /httpx_admin_session=([^;,\s]+)/.exec(raw);
    if (match) return `httpx_admin_session=${match[1]}`;
  }
  return '';
}

/** Management API client maintaining Cookie + CSRF. Use host '::1' for a session that survives 127.0.0.1 bans. */
export class AdminClient {
  cookie = '';
  csrf = '';

  constructor(public readonly port: number, public readonly host: string = '127.0.0.1') {}

  async request(method: string, pathname: string, opts: {
    json?: unknown; rawBody?: string; csrf?: boolean; headers?: Record<string, string>;
    csrfToken?: string; cookie?: string; timeout?: number;
  } = {}): Promise<ApiResponse> {
    const headers: Record<string, string> = { ...(opts.headers ?? {}) };
    if (opts.json !== undefined && !Object.keys(headers).some((k) => k.toLowerCase() === 'content-type')) headers['Content-Type'] = 'application/json';
    const cookie = opts.cookie !== undefined ? opts.cookie : this.cookie;
    if (cookie) headers.Cookie = cookie;
    if (opts.csrf !== false) {
      const token = opts.csrfToken !== undefined ? opts.csrfToken : this.csrf;
      if (token) headers['X-CSRF-Token'] = token;
    }
    const body = opts.rawBody !== undefined ? opts.rawBody : opts.json !== undefined ? JSON.stringify(opts.json) : undefined;
    return httpsRequest(this.port, this.host, method, pathname, { headers, body, timeout: opts.timeout });
  }

  async login(username = 'admin', password = DEFAULT_PASSWORD): Promise<ApiResponse> {
    const resp = await httpsRequest(this.port, this.host, 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username, password }),
    });
    if (resp.status !== 200) throw new Error(`login failed: HTTP ${resp.status} ${resp.body.slice(0, 300)}`);
    this.cookie = extractCookie(resp.headers['set-cookie']);
    this.csrf = resp.json().csrfToken;
    return resp;
  }

  async get(pathname: string): Promise<ApiResponse> { return this.request('GET', pathname); }
  async post(pathname: string, json?: unknown): Promise<ApiResponse> { return this.request('POST', pathname, { json }); }
  async patch(pathname: string, json: unknown): Promise<ApiResponse> { return this.request('PATCH', pathname, { json }); }
  async delete(pathname: string): Promise<ApiResponse> { return this.request('DELETE', pathname); }

  async getJson(pathname: string): Promise<any> {
    const resp = await this.get(pathname);
    if (resp.status !== 200) throw new Error(`GET ${pathname} failed: HTTP ${resp.status} ${resp.body.slice(0, 300)}`);
    return resp.json();
  }

  /** Fetch all pages of /api/logs (limit=500 + cursor). */
  async logsAll(params: Record<string, string | number> = {}): Promise<any[]> {
    const items: any[] = [];
    let cursor: string | null = null;
    for (let page = 0; page < 60; page += 1) {
      const query = new URLSearchParams();
      query.set('limit', '500');
      for (const [k, v] of Object.entries(params)) query.set(k, String(v));
      if (cursor) query.set('cursor', cursor);
      const data = (await this.get(`/api/logs?${query.toString()}`)).json();
      items.push(...data.items);
      cursor = data.nextCursor;
      if (!cursor) break;
    }
    return items;
  }

  async auditAll(params: Record<string, string | number> = {}): Promise<any[]> {
    const items: any[] = [];
    let cursor: string | null = null;
    for (let page = 0; page < 60; page += 1) {
      const query = new URLSearchParams();
      query.set('limit', '500');
      for (const [k, v] of Object.entries(params)) query.set(k, String(v));
      if (cursor) query.set('cursor', cursor);
      const data = (await this.get(`/api/audit?${query.toString()}`)).json();
      items.push(...data.items);
      cursor = data.nextCursor;
      if (!cursor) break;
    }
    return items;
  }
}

// ---------------------------------------------------------------------------
// Processes: real httpx-server / httpx-client / in-process mock target / port occupier
// ---------------------------------------------------------------------------

export async function killTree(proc: ChildProcess | null | undefined): Promise<void> {
  if (!proc || !proc.pid || proc.exitCode !== null) return;
  await new Promise<void>((resolve) => {
    let settled = false;
    const done = () => { if (!settled) { settled = true; resolve(); } };
    try {
      const killer = spawn('taskkill', ['/F', '/T', '/PID', String(proc.pid)], { stdio: 'ignore', windowsHide: true });
      killer.once('exit', done);
      killer.once('error', done);
    } catch { done(); }
    setTimeout(done, 5000);
  });
  await sleep(80);
}

export function waitExit(proc: ChildProcess, timeoutMs: number): Promise<number | null> {
  return new Promise((resolve) => {
    if (proc.exitCode !== null) { resolve(proc.exitCode); return; }
    const timer = setTimeout(() => resolve(null), timeoutMs);
    proc.once('exit', (code) => { clearTimeout(timer); resolve(code); });
  });
}

export interface ServerOptions {
  dataDir?: string; port?: number; staticDir?: string; label?: string; env?: Record<string, string>;
}

export class ServerHandle {
  port = 0;
  dataDir = '';
  staticDir = WEB_OUT;
  proc!: ChildProcess;
  stdoutPath = '';
  stderrPath = '';
  label = 'ui-server';

  get baseURL(): string { return `https://127.0.0.1:${this.port}`; }

  async http(method: string, pathname: string, opts: { headers?: Record<string, string>; body?: string } = {}, host = '127.0.0.1'): Promise<ApiResponse> {
    return httpsRequest(this.port, host, method, pathname, opts);
  }

  async stop(): Promise<void> { await killTree(this.proc); }

  stderrTail(): string {
    try { return fs.readFileSync(this.stderrPath, 'utf8').slice(-2000); } catch { return ''; }
  }
}

export async function startServer(opts: ServerOptions = {}): Promise<ServerHandle> {
  if (!fs.existsSync(SERVER_BIN)) throw new Error(`server binary missing at ${SERVER_BIN}; build with scripts\\cargo.ps1 build --release --locked`);
  if (!fs.existsSync(path.join(WEB_OUT, 'index.html'))) throw new Error(`web export missing at ${WEB_OUT}; run npm run build in new/web`);
  const port = opts.port ?? await freePort();
  const label = (opts.label ?? 'ui').replace(/[^A-Za-z0-9_-]+/g, '_').slice(0, 48);
  const dataDir = opts.dataDir ?? path.join(ARTIFACTS, 'ui-data', `${label}-${randomHex(3)}`);
  fs.mkdirSync(dataDir, { recursive: true });
  const logDir = path.join(ARTIFACTS, 'ui-logs', `${label}-${randomHex(3)}`);
  fs.mkdirSync(logDir, { recursive: true });
  const stdoutPath = path.join(logDir, 'server.stdout.log');
  const stderrPath = path.join(logDir, 'server.stderr.log');
  const outFd = fs.openSync(stdoutPath, 'a');
  const errFd = fs.openSync(stderrPath, 'a');
  const env: NodeJS.ProcessEnv = { ...process.env, ...(opts.env ?? {}) };
  for (const key of ['HTTP_PROXY', 'HTTPS_PROXY', 'ALL_PROXY', 'NO_PROXY', 'http_proxy', 'https_proxy', 'all_proxy', 'no_proxy']) delete env[key];
  // NOTE: --admin-bind is intentionally omitted -> default wildcard 0.0.0.0 + [::] dual-stack listeners.
  const args = ['--data-dir', dataDir, '--admin-port', String(port), '--static-dir', opts.staticDir ?? WEB_OUT];
  const proc = spawn(SERVER_BIN, args, { cwd: NEW_ROOT, env, stdio: ['ignore', outFd, errFd], windowsHide: true });
  fs.closeSync(outFd);
  fs.closeSync(errFd);
  const handle = new ServerHandle();
  handle.port = port;
  handle.dataDir = dataDir;
  handle.staticDir = opts.staticDir ?? WEB_OUT;
  handle.proc = proc;
  handle.stdoutPath = stdoutPath;
  handle.stderrPath = stderrPath;
  handle.label = label;
  const deadline = Date.now() + 15000;
  let lastError = '';
  while (Date.now() < deadline) {
    if (proc.exitCode !== null) throw new Error(`server exited early (${proc.exitCode}): ${handle.stderrTail()}`);
    try {
      const resp = await httpsRequest(port, '127.0.0.1', 'GET', '/api/health', { timeout: 1500 });
      if (resp.status === 200) return handle;
      lastError = `health status ${resp.status}`;
    } catch (error) { lastError = String(error); }
    await sleep(100);
  }
  await handle.stop();
  throw new Error(`server did not become healthy on port ${port}: ${lastError}; ${handle.stderrTail()}`);
}

/** Start a fresh server on the same dataDir/port (optionally with a new admin port). */
export async function restartServer(prev: ServerHandle, opts: ServerOptions = {}): Promise<ServerHandle> {
  await prev.stop();
  return startServer({ dataDir: prev.dataDir, port: opts.port ?? prev.port, label: `${prev.label}-r`, ...opts });
}

export function startClient(port: number, token: string, clientId: string, extraArgs: string[] = []): ChildProcess {
  if (!fs.existsSync(CLIENT_BIN)) throw new Error(`client binary missing at ${CLIENT_BIN}; build with scripts\\cargo.ps1 build --release --locked`);
  return spawn(CLIENT_BIN, ['--server-host', '127.0.0.1', '--server-port', String(port), '--token', token, '--insecure', '--client-id', clientId, '--log-level', 'info', ...extraArgs], {
    cwd: NEW_ROOT, stdio: 'ignore', windowsHide: true,
  });
}

export interface TargetHandle { port: number; close(): Promise<void>; }

/** Minimal in-process HTTP target (proxied requests get 200 "ok"; /sse streams 3 tiny events 60ms apart). */
export async function startTarget(): Promise<TargetHandle> {
  const port = await freePort();
  const server = http.createServer((req, res) => {
    req.resume();
    if ((req.url ?? '').startsWith('/sse')) {
      res.writeHead(200, { 'Content-Type': 'text/event-stream; charset=utf-8', 'Cache-Control': 'no-cache' });
      let n = 0;
      const timer = setInterval(() => {
        n += 1;
        res.write(`data: 0${n}\n\n`);
        if (n >= 3) { clearInterval(timer); res.end(); }
      }, 60);
      req.on('close', () => clearInterval(timer));
      return;
    }
    res.writeHead(200, { 'Content-Type': 'text/plain; charset=utf-8', 'X-Ui-Target': '1' });
    res.end('ok');
  });
  await new Promise<void>((resolve, reject) => { server.once('error', reject); server.listen(port, '127.0.0.1', () => resolve()); });
  return { port, close: () => new Promise<void>((resolve) => server.close(() => resolve())) };
}

/** Start the shared TSE Mock Target (tests/fixtures/mock_target.py) as a separate process.
 *  Used where the exact fixture semantics matter (e.g. /sse?events=3&gapMs=60 -> 3 events / 30 bytes, /a, /b, /ok, /json). */
export async function startMockTarget(): Promise<{ port: number; controlPort: number; stop(): Promise<void> }> {
  const port = await freePort();
  const controlPort = await freePort();
  const proc = spawn('python', [path.join(NEW_ROOT, 'tests', 'fixtures', 'mock_target.py'), '--port', String(port), '--control-port', String(controlPort)], {
    cwd: NEW_ROOT, stdio: 'ignore', windowsHide: true,
  });
  const httpGet = (p: number, pathname: string): Promise<number> => new Promise((resolve, reject) => {
    const req = http.get({ host: '127.0.0.1', port: p, path: pathname, timeout: 1500 }, (res) => { res.resume(); resolve(res.statusCode ?? 0); });
    req.on('timeout', () => req.destroy(new Error('mock target health timeout')));
    req.on('error', reject);
  });
  await waitFor(async () => {
    try { return (await httpGet(controlPort, '/health')) === 200; } catch { return false; }
  }, 8000, 150, 'mock target control /health');
  return { port, controlPort, stop: async () => { await killTree(proc); } };
}

export function occupyPort(port: number): Promise<net.Server> {
  // Mirror the product's [::]:port (v6only=false) dual-stack listener so the occupier conflicts on Windows.
  const srv = net.createServer();
  return new Promise((resolve, reject) => {
    srv.once('error', reject);
    srv.listen({ port, host: '::', ipv6Only: false }, () => resolve(srv));
  });
}

export function closeServer(srv: net.Server | null | undefined): Promise<void> {
  return new Promise((resolve) => { if (!srv) { resolve(); return; } try { srv.close(() => resolve()); } catch { resolve(); } });
}

export function readBansFile(server: ServerHandle): any {
  return JSON.parse(fs.readFileSync(path.join(server.dataDir, 'bans.json'), 'utf8'));
}

export function writeBansFileAtomic(server: ServerHandle, records: any[]): void {
  const doc = { version: 1, updatedAt: new Date().toISOString(), records };
  const target = path.join(server.dataDir, 'bans.json');
  const tmp = `${target}.tmp-${randomHex(4)}`;
  fs.writeFileSync(tmp, `${JSON.stringify(doc, null, 2)}\n`, 'utf8');
  fs.renameSync(tmp, target);
}

export async function createInstance(admin: AdminClient, overrides: Record<string, unknown> = {}): Promise<any> {
  const body: Record<string, unknown> = {
    name: `ui-${randomHex(3)}`, proxyPort: await freePort(), tunnelPort: await freePort(),
    targetHost: '127.0.0.1', targetPort: 9, ...overrides,
  };
  const resp = await admin.post('/api/instances', body);
  if (resp.status !== 201) throw new Error(`create instance failed: HTTP ${resp.status} ${resp.body.slice(0, 300)}`);
  return resp.json();
}

export async function startInstance(admin: AdminClient, id: string): Promise<any> {
  const resp = await admin.post(`/api/instances/${id}/start`);
  if (resp.status !== 200) throw new Error(`start instance failed: HTTP ${resp.status} ${resp.body.slice(0, 300)}`);
  return resp.json();
}

export async function stopInstance(admin: AdminClient, id: string): Promise<any> {
  const resp = await admin.post(`/api/instances/${id}/stop`);
  if (resp.status !== 200) throw new Error(`stop instance failed: HTTP ${resp.status} ${resp.body.slice(0, 300)}`);
  return resp.json();
}

export async function waitInstance(admin: AdminClient, id: string, predicate: (inst: any) => boolean, timeoutMs = 8000, what = 'instance state'): Promise<any> {
  let last: any = null;
  await waitFor(async () => {
    const inst = await admin.getJson(`/api/instances/${id}`);
    last = inst;
    return predicate(inst);
  }, timeoutMs, 150, what);
  return last;
}

// ---------------------------------------------------------------------------
// Playwright fixtures
// ---------------------------------------------------------------------------

export interface App {
  server: ServerHandle;
  admin: AdminClient;
  page: Page;
  context: BrowserContext;
  requests: string[];
  externalRequests: string[];
  consoleErrors: string[];
  pageErrors: string[];
  failedResponses: Array<{ url: string; status: number }>;
  dir: string;
}

export const test = base.extend<{ server: ServerHandle; admin: AdminClient; app: App }>({
  server: async ({}, use, testInfo) => {
    const label = testInfo.titlePath.join('-').replace(/[^A-Za-z0-9_-]+/g, '_').slice(0, 60);
    const server = await startServer({ label });
    await use(server);
    await server.stop();
  },
  admin: async ({ server }, use) => {
    // Admin verification session from ::1 so it survives 127.0.0.1 login bans triggered by UI tests.
    const admin = new AdminClient(server.port, '::1');
    await admin.login();
    await use(admin);
  },
  app: async ({ browser, server, admin }, use, testInfo) => {
    const context = await browser.newContext({
      ignoreHTTPSErrors: true, viewport: { width: 1366, height: 768 }, locale: 'zh-CN', baseURL: server.baseURL,
    });
    const page = await context.newPage();
    const requests: string[] = [];
    const externalRequests: string[] = [];
    const consoleErrors: string[] = [];
    const pageErrors: string[] = [];
    const failedResponses: Array<{ url: string; status: number }> = [];
    const origin = new URL(server.baseURL).origin;
    page.on('request', (req) => {
      const url = req.url();
      requests.push(url);
      try {
        const parsed = new URL(url);
        if ((parsed.protocol === 'http:' || parsed.protocol === 'https:') && parsed.origin !== origin) externalRequests.push(url);
      } catch { /* ignore non-URL requests (data:, blob:) */ }
    });
    page.on('console', (msg) => { if (msg.type() === 'error') consoleErrors.push(msg.text()); });
    page.on('pageerror', (err) => pageErrors.push(String(err)));
    page.on('response', (res) => { if (res.status() >= 400) failedResponses.push({ url: res.url(), status: res.status() }); });
    const dir = path.join(ARTIFACTS, 'ui', testInfo.titlePath.join('-').replace(/[^A-Za-z0-9_-]+/g, '_').slice(0, 80));
    fs.mkdirSync(dir, { recursive: true });
    await use({ server, admin, page, context, requests, externalRequests, consoleErrors, pageErrors, failedResponses, dir });
    await context.close();
  },
});

export { expect };

// ---------------------------------------------------------------------------
// UI action helpers (accessible-name based; no data-testid dependency)
// ---------------------------------------------------------------------------

export async function uiLogin(app: App, username = 'admin', password = DEFAULT_PASSWORD): Promise<void> {
  await app.page.goto('/login');
  await app.page.getByLabel(/用户名/).fill(username);
  await app.page.getByLabel(/密码/).fill(password);
  await app.page.getByRole('button', { name: /^\s*登录\s*$/ }).click();
  await app.page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: 12000 });
}

export async function logoutViaUi(app: App): Promise<void> {
  await app.page.getByRole('button', { name: /退出登录|退出/ }).first().click();
  await app.page.waitForURL(/\/login/, { timeout: 10000 });
}

export async function gotoNav(app: App, linkName: string, expectedPath: RegExp): Promise<void> {
  await app.page.getByRole('link', { name: linkName, exact: true }).first().click();
  await expect(app.page).toHaveURL(expectedPath, { timeout: 10000 });
}

export function apiFromBrowser(admin: AdminClient, cookie: string): AdminClient {
  const client = new AdminClient(admin.port, admin.host);
  client.cookie = cookie;
  return client;
}