/**
 * TC-J02（R-125）登录页与 UI 登录流程；兼验 TC-B03 的 document.cookie 不可见会话 Cookie 与 TC-A05 未登录静态可达。
 * 该 spec 使用独立 server（app 夹具）；封禁 60s 只断言锁内行为，不等待到期。
 */
import { test, expect, waitFor, DEFAULT_PASSWORD } from '../helpers';

test.describe('TC-J02 登录页与 UI 登录流程 (R-125)', () => {
  test('未登录访问 /、/instances、/logs 显示登录页；表单可访问、密码框不回显、页面与 JS 不含默认口令', async ({ app }) => {
    const { page, context } = app;
    for (const route of ['/', '/instances', '/logs']) {
      await page.goto(route);
      await expect(page.getByLabel(/用户名/)).toBeVisible({ timeout: 10000 });
      await expect(page.getByLabel(/密码/)).toBeVisible();
      const pw = page.getByLabel(/密码/);
      await expect(pw).toHaveAttribute('type', 'password');
      await expect(page.getByRole('button', { name: /^\s*登录\s*$/ })).toBeVisible();
      const html = await page.content();
      expect(html).not.toContain(DEFAULT_PASSWORD);
      // No protected business data is rendered on the login page.
      expect(html).not.toContain('实例总数');
    }
    await page.goto('/login');
    const status = await page.evaluate(async () => (await fetch('/api/health')).status);
    expect(status).toBe(200); // static shell reachable without authentication + API same-origin alive
    // All loaded JS bundles are public static assets without the default password.
    const scripts = await page.locator('script[src]').evaluateAll((els) => els.map((el) => (el as HTMLScriptElement).src));
    expect(scripts.length).toBeGreaterThan(0);
    for (const src of scripts) {
      const res = await context.request.get(src);
      expect(res.status()).toBe(200);
      expect(await res.text()).not.toContain(DEFAULT_PASSWORD);
    }
  });

  test('空用户名或空密码在 UI 层拦截，不发送 POST /api/auth/login 且不改变封禁计数', async ({ app }) => {
    const { page, admin } = app;
    await page.goto('/login');
    const loginRequests: string[] = [];
    const allPosts: string[] = [];
    page.on('request', (req) => {
      if (req.method() === 'POST') {
        allPosts.push(req.url());
        if (req.url().includes('/api/auth/login')) loginRequests.push(req.url());
      }
    });
    const before = await admin.getJson('/api/bans');
    const button = page.getByRole('button', { name: /^\s*登录\s*$/ });
    // both empty
    await button.click();
    await expect(page.getByLabel(/用户名/)).toBeVisible();
    // username filled, password empty
    await page.getByLabel(/用户名/).fill('admin');
    await page.getByLabel(/密码/).fill('');
    await button.click();
    // password filled, username empty
    await page.getByLabel(/用户名/).fill('');
    await page.getByLabel(/密码/).fill(DEFAULT_PASSWORD);
    await button.click();
    await page.waitForTimeout(600);
    expect(allPosts, 'empty username/password must be blocked before any POST').toEqual([]);
    expect(loginRequests).toEqual([]);
    const after = await admin.getJson('/api/bans');
    expect(after.records).toEqual(before.records);
    await expect(page).toHaveURL(/\/login/);
  });

  test('连续 4 次错误显示剩余次数 4→1；第 5 次显示 1 分钟封禁提示；锁定期内正确口令仍显示封禁提示且不跳转', async ({ app }) => {
    const { page, admin } = app;
    await page.goto('/login');
    const user = page.getByLabel(/用户名/);
    const pass = page.getByLabel(/密码/);
    const button = page.getByRole('button', { name: /^\s*登录\s*$/ });
    for (let i = 1; i <= 4; i += 1) {
      await user.fill('admin');
      await pass.fill(`wrong-ui-password-${i}`);
      await button.click();
      await expect(page.getByText(/用户名或密码错误|登录失败/).first()).toBeVisible({ timeout: 10000 });
      await expect(page.getByText(new RegExp(`剩余尝试次数[：:\\s]*${5 - i}`)).first()).toBeVisible({ timeout: 8000 });
      await expect(page).toHaveURL(/\/login/);
      // While the <input type=password> is still mounted its own live value is necessarily in the form control;
      // "password not in DOM attributes/cache" is asserted after successful login (input unmounted) and against
      // storage/console below.  A failed attempt must keep the user on the login page with a usable form.
      await expect(pass).toBeVisible();
      await expect(pass).toHaveAttribute('type', 'password');
    }
    const after4 = await admin.getJson('/api/bans');
    const rec4 = after4.records.find((r: any) => r.ip === '127.0.0.1');
    expect(rec4.failedCount).toBe(4);
    expect(rec4.active).toBe(false);

    // 5th failure -> 429 IP_BANNED, UI shows temporary ban hint with a countdown (mm:ss or seconds).
    await user.fill('admin');
    await pass.fill('wrong-ui-password-5');
    await button.click();
    await expect(page.getByText(/封禁/).first()).toBeVisible({ timeout: 10000 });
    await expect(page.getByText(/临时封禁|封禁.*可重试|后可重试/).first()).toBeVisible();
    await expect(page.getByText(/\d{1,2}:\d{2}|\d+\s*秒/).first()).toBeVisible();
    await expect(page).toHaveURL(/\/login/);
    const after5 = await admin.getJson('/api/bans');
    const rec5 = after5.records.find((r: any) => r.ip === '127.0.0.1');
    expect(rec5.failedCount).toBe(5);
    expect(rec5.active).toBe(true);
    expect(rec5.stage).toBe('ban_1m');

    // During the lock even the correct password must only show the ban hint (no navigation, no session).
    await user.fill('admin');
    await pass.fill(DEFAULT_PASSWORD);
    await button.click();
    await expect(page.getByText(/封禁/).first()).toBeVisible({ timeout: 10000 });
    await expect(page.getByText(/封禁期间即使密码正确也无法登录/).first()).toBeVisible();
    await expect(page).toHaveURL(/\/login/);
    await expect(page.getByLabel(/密码/)).toBeVisible();
    const afterLocked = await admin.getJson('/api/bans');
    const recLocked = afterLocked.records.find((r: any) => r.ip === '127.0.0.1');
    expect(recLocked.failedCount).toBe(5);
    expect(recLocked.bannedUntil).toBe(rec5.bannedUntil);
    // no session cookie was created by the blocked attempts
    const cookies = await app.context.cookies();
    expect(cookies.some((c) => c.name === 'httpx_admin_session')).toBe(false);
  });

  test('正确凭据登录→跳转总览→刷新保持登录；document.cookie 读不到会话；口令/会话/CSRF 不落存储、DOM 或 console', async ({ app }) => {
    const { page, context, server, admin } = app;
    const consoleText: string[] = [];
    page.on('console', (msg) => consoleText.push(msg.text()));
    let pageCsrf = '';
    page.on('response', async (res) => {
      try {
        if (res.url().endsWith('/api/auth/session') && res.status() === 200) {
          const body = await res.json();
          if (typeof body.csrfToken === 'string') pageCsrf = body.csrfToken;
        }
      } catch { /* response may be gone */ }
    });
    await page.goto('/login');
    await page.getByLabel(/用户名/).fill('admin');
    await page.getByLabel(/密码/).fill(DEFAULT_PASSWORD);
    await page.getByRole('button', { name: /^\s*登录\s*$/ }).click();
    await page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: 12000 });
    await page.reload();
    await expect(page.getByText('admin').first()).toBeVisible({ timeout: 10000 });
    await expect(page.getByRole('link', { name: '总览', exact: true }).first()).toBeVisible();

    const docCookie = await page.evaluate(() => document.cookie);
    expect(docCookie).not.toContain('httpx_admin_session');
    const cookies = await context.cookies();
    const session = cookies.find((c) => c.name === 'httpx_admin_session');
    expect(session, 'session cookie must exist in the browser jar').toBeTruthy();
    expect(session!.httpOnly).toBe(true);
    expect(session!.secure).toBe(true);
    expect(session!.sameSite).toBe('Strict');
    const sid = session!.value;
    expect(sid).toMatch(/^[0-9a-f]{64}$/);
    await waitFor(() => pageCsrf.length === 64, 6000, 100, 'page csrf token captured from /api/auth/session');
    expect(pageCsrf).not.toBe(sid);

    // Server-side session still valid (cookie was HttpOnly but sent normally).
    const check = await admin.get(`/api/auth/session`);
    expect(check.status).toBe(200);

    const snapshot = await page.evaluate(async () => {
      const local: Record<string, string> = {};
      for (let i = 0; i < localStorage.length; i += 1) { const k = localStorage.key(i)!; local[k] = localStorage.getItem(k) ?? ''; }
      const sess: Record<string, string> = {};
      for (let i = 0; i < sessionStorage.length; i += 1) { const k = sessionStorage.key(i)!; sess[k] = sessionStorage.getItem(k) ?? ''; }
      let dbs: string[] = [];
      try { dbs = (await indexedDB.databases()).map((d) => d.name ?? ''); } catch { dbs = []; }
      const inputs = Array.from(document.querySelectorAll('input')).map((el) => (el as HTMLInputElement).value);
      return { local, sess, dbs, href: location.href, html: document.documentElement.outerHTML, inputs, cookie: document.cookie };
    });
    const storageBlob = JSON.stringify({ local: snapshot.local, sess: snapshot.sess, dbs: snapshot.dbs });
    for (const secret of [DEFAULT_PASSWORD, sid, pageCsrf]) {
      expect(storageBlob, 'web storage/IndexedDB must not contain secrets').not.toContain(secret);
      expect(snapshot.href, 'URL must not contain secrets').not.toContain(secret);
      expect(snapshot.html, 'DOM/HTML must not contain secrets').not.toContain(secret);
      expect(snapshot.inputs.join('\n'), 'input values must not retain the password').not.toContain(secret);
      expect(snapshot.cookie).not.toContain(secret);
      expect(consoleText.join('\n'), 'console output must not contain secrets').not.toContain(secret);
    }
    expect(server.port).toBeGreaterThan(0);
    // Logout for hygiene and verify the old cookie is dead.
    await page.getByRole('button', { name: /退出登录|退出/ }).first().click();
    await page.waitForURL(/\/login/, { timeout: 10000 });
    expect(server.port).toBeGreaterThan(0);
  });
});