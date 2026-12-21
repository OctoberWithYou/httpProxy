/**
 * TC-J11（R-135、R-159）前端健壮性：同源网络（无跨域/外网请求）、存储/URL 无秘密、无效会话跳登录、
 * 故障注入（route.fulfill 500 / route.abort 网络失败）下可见中文错误+重试/刷新且不白屏、恢复后可重试成功、全中文文案。
 */
import { test, expect, uiLogin, gotoNav, waitFor, sleep, DEFAULT_PASSWORD, AdminClient } from '../helpers';

test.describe('TC-J11 前端健壮性与同源约束 (R-135, R-159)', () => {
  test('逐页访问：所有 http(s) 请求均为当前 origin 的 /api/... 或 /_next/... 或页面文档，无跨域/外网请求、无硬编码主机端口', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    const navs: Array<[string, RegExp]> = [
      ['总览', /\/$/], ['实例', /\/instances$/], ['配置', /\/config$/], ['指标', /\/metrics$/],
      ['日志', /\/logs$/], ['审计', /\/audit$/], ['封禁', /\/bans$/],
    ];
    for (const [label, re] of navs) {
      await gotoNav(app, label, re);
      await sleep(900); // let polling/API fetches fire on each page
    }
    const origin = new URL(app.server.baseURL).origin;
    const bad: string[] = [];
    for (const url of app.requests) {
      let parsed: URL;
      try { parsed = new URL(url); } catch { continue; }
      if (!['http:', 'https:'].includes(parsed.protocol)) continue;
      if (parsed.origin !== origin) { bad.push(`external origin: ${url}`); continue; }
      // Next.js static-export client router prefetches RSC payloads as same-origin *.txt files
      // (e.g. /index.txt?_rsc=..., /__next._tree.txt); they are part of the exported static site.
      const okPrefix = parsed.pathname.startsWith('/api/') || parsed.pathname.startsWith('/_next/') || parsed.pathname === '/favicon.ico'
        || parsed.pathname.endsWith('.txt') || parsed.pathname.startsWith('/__next.')
        || parsed.pathname === '/' || parsed.pathname === '/login' || parsed.pathname.startsWith('/instances')
        || parsed.pathname.startsWith('/config') || parsed.pathname.startsWith('/metrics') || parsed.pathname.startsWith('/logs')
        || parsed.pathname.startsWith('/audit') || parsed.pathname.startsWith('/bans');
      if (!okPrefix) bad.push(`unexpected same-origin path: ${url}`);
      for (const pattern of ['localhost:3000', ':9443', '127.0.0.1:3000']) {
        if (url.includes(pattern) && !url.includes(`:${app.server.port}`)) bad.push(`hardcoded host/port ${pattern}: ${url}`);
      }
    }
    expect(app.externalRequests, 'no request may leave the current origin').toEqual([]);
    expect(bad, `non-same-origin / hardcoded-host requests detected: ${bad.slice(0, 8).join('; ')}`).toEqual([]);
    expect(app.requests.length).toBeGreaterThan(10);
    // All visible copy is Chinese (no i18n requirement beyond zh-CN desktop).
    const body = await page.locator('body').innerText();
    expect(body).toMatch(/[\u4e00-\u9fff]{2,}/);
    expect(body).not.toContain('Application error');
    expect(app.pageErrors).toEqual([]);
  });

  test('登录后 localStorage/sessionStorage/IndexedDB 与 URL 不含口令、会话 ID、CSRF token；页面文本/console 无秘密', async ({ app }) => {
    const { page, context } = app;
    const consoleText: string[] = [];
    page.on('console', (msg) => consoleText.push(msg.text()));
    let pageCsrf = '';
    page.on('response', async (res) => {
      try {
        if (res.url().endsWith('/api/auth/session') && res.status() === 200) {
          const j = await res.json();
          if (typeof j.csrfToken === 'string') pageCsrf = j.csrfToken;
        }
      } catch { /* ignore */ }
    });
    await uiLogin(app);
    for (const [label, re] of [['实例', /\/instances$/], ['配置', /\/config$/], ['审计', /\/audit$/]] as Array<[string, RegExp]>) {
      await gotoNav(app, label, re);
      await sleep(600);
    }
    await waitFor(() => pageCsrf.length === 64, 6000, 150, 'csrf token observed in /api/auth/session response');
    const cookies = await context.cookies();
    const sid = cookies.find((c) => c.name === 'httpx_admin_session')?.value ?? '';
    expect(sid).toMatch(/^[0-9a-f]{64}$/);
    const snap = await page.evaluate(async () => {
      const local: Record<string, string> = {};
      for (let i = 0; i < localStorage.length; i += 1) { const k = localStorage.key(i)!; local[k] = localStorage.getItem(k) ?? ''; }
      const sess: Record<string, string> = {};
      for (let i = 0; i < sessionStorage.length; i += 1) { const k = sessionStorage.key(i)!; sess[k] = sessionStorage.getItem(k) ?? ''; }
      let dbs: Array<{ name?: string; version?: number }> = [];
      try { dbs = await indexedDB.databases(); } catch { dbs = []; }
      return {
        local, sess, dbs: dbs.map((d) => d.name ?? ''), href: location.href,
        cookie: document.cookie, text: document.body.innerText,
      };
    });
    const storage = JSON.stringify({ local: snap.local, sess: snap.sess, dbs: snap.dbs });
    for (const secret of [DEFAULT_PASSWORD, sid, pageCsrf]) {
      expect(storage).not.toContain(secret);
      expect(snap.href).not.toContain(secret);
      expect(snap.cookie).not.toContain(secret);
      expect(snap.text).not.toContain(secret);
      expect(consoleText.join('\n')).not.toContain(secret);
    }
    expect(snap.cookie).not.toContain('httpx_admin_session');
  });

  test('清除会话 Cookie 后操作 → 自动跳登录页并提示、不显示受保护数据、不显示原始 JSON/白屏', async ({ app }) => {
    const { page, context } = app;
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    await expect(page.getByText('新建实例').first()).toBeVisible({ timeout: 8000 });
    await context.clearCookies();
    // Trigger an API call via the page refresh button (or navigation).
    const refresh = page.getByRole('button', { name: /刷新/ }).first();
    if (await refresh.count()) await refresh.click(); else await page.reload();
    await page.waitForURL(/\/login/, { timeout: 12000 });
    await expect(page.getByLabel(/用户名/)).toBeVisible({ timeout: 8000 });
    const text = await page.locator('body').innerText();
    expect(text).not.toContain('UNAUTHENTICATED');
    expect(text).not.toContain('新建实例');
    expect(text).not.toContain('"error"');
    expect(text).toMatch(/登录已过期|会话已过期|过期|请重新登录|请先登录|重新登录|登录已失效/);
    // Fresh login recovers.
    await uiLogin(app);
    await expect(page.getByRole('link', { name: '实例', exact: true }).first()).toBeVisible();
  });

  test('故障注入（route.fulfill 500）→ 页面显示可见中文错误与重试/刷新入口、不白屏；解除注入后重试/刷新成功', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    await expect(page.locator('body')).toContainText(/实例|新建实例/);
    await page.route('**/api/instances', async (route) => {
      if (route.request().method() === 'GET') {
        await route.fulfill({ status: 500, contentType: 'application/json; charset=utf-8', body: JSON.stringify({ error: { code: 'INTERNAL_ERROR', message: '服务器内部错误' } }) });
      } else {
        await route.continue();
      }
    });
    const refresh = page.getByRole('button', { name: /刷新|重试/ }).first();
    await refresh.click();
    await expect(page.getByText(/错误|失败|重试|加载失败|请求失败|无法加载/).first()).toBeVisible({ timeout: 10000 });
    const body = await page.locator('body').innerText();
    expect(body.trim().length).toBeGreaterThan(20); // not a white screen
    expect(body).not.toContain('Application error');
    expect(body).not.toContain('TypeError');
    expect(body).not.toMatch(/UNAUTHENTICATED/);
    // Recover: remove the injected failure and retry via the refresh/retry button.
    await page.unroute('**/api/instances');
    const retry = page.getByRole('button', { name: /重试|刷新/ }).first();
    await retry.click();
    await waitFor(async () => {
      const t = await page.locator('body').innerText();
      return !/加载失败|请求失败|无法加载/.test(t) && /实例|新建实例/.test(t);
    }, 10000, 400, 'page recovers after removing the injected 500');
    expect(app.pageErrors).toEqual([]);
  });

  test('故障注入（route.abort 网络中断，不含已注入失败）→ 可见中文错误提示不白屏；解除后重试/刷新成功', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    await gotoNav(app, '审计', /\/audit$/);
    await expect(page.locator('body')).toContainText(/审计|动作|时间/);
    await page.route('**/api/audit**', async (route) => { await route.abort('failed'); });
    const refresh = page.getByRole('button', { name: /刷新|重试/ }).first();
    await refresh.click();
    // Use the visible error banner (role=alert / .error-banner); plain getByText would first match hidden <option> labels.
    await expect(page.locator('[role="alert"], .error-banner').filter({ hasText: /错误|失败|重试|加载失败|请求失败|网络|无法加载/ }).first()).toBeVisible({ timeout: 10000 });
    const body = await page.locator('body').innerText();
    expect(body.trim().length).toBeGreaterThan(20);
    expect(body).not.toContain('Application error');
    await page.unroute('**/api/audit**');
    const retry = page.getByRole('button', { name: /重试|刷新/ }).first();
    await retry.click();
    await waitFor(async () => {
      const t = await page.locator('body').innerText();
      return !/加载失败|请求失败|无法加载/.test(t) && /审计|动作|时间/.test(t) && /admin|success|成功/.test(t);
    }, 10000, 450, 'audit page recovers after network abort is removed');
  });
});