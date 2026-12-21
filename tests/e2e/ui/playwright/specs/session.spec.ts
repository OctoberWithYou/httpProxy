/** TC-J03（R-126）登录态、导航与退出；含 TC-J11 的 401 自动跳登录与无原始 JSON 错误页。 */
import { test, expect, uiLogin, gotoNav, AdminClient, DEFAULT_PASSWORD } from '../helpers';

async function expectActiveNav(link: any, other: any): Promise<void> {
  const aria = await link.getAttribute('aria-current');
  if (aria === 'page') return;
  const styleOf = async (el: any) => el.evaluate((node: Element) => {
    const s = getComputedStyle(node);
    return [s.fontWeight, s.color, s.backgroundColor, s.borderColor, s.borderLeftColor].join('|');
  });
  const active = await styleOf(link);
  const inactive = await styleOf(other);
  expect(active, 'active nav item must be marked by aria-current="page" or a distinct visible style').not.toBe(inactive);
}

test.describe('TC-J03 登录态、导航与退出 (R-126)', () => {
  test('登录后七个管理页面导航一致、当前项高亮、显示 admin 与退出登录', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    const navs: Array<[string, RegExp]> = [
      ['总览', /\/$/], ['实例', /\/instances$/], ['配置', /\/config$/], ['指标', /\/metrics$/],
      ['日志', /\/logs$/], ['审计', /\/audit$/], ['封禁', /\/bans$/],
    ];
    for (const [label, pathRe] of navs) {
      const link = page.getByRole('link', { name: label, exact: true }).first();
      await link.click();
      await expect(page).toHaveURL(pathRe, { timeout: 10000 });
      const other = page.getByRole('link', { name: label === '总览' ? '实例' : '总览', exact: true }).first();
      await expectActiveNav(link, other);
      await expect(page.getByText('admin').first()).toBeVisible();
      await expect(page.getByRole('button', { name: /退出登录/ }).first()).toBeVisible();
      // Each page renders a heading / meaningful content and is not a white screen.
      const text = await page.locator('body').innerText();
      expect(text.trim().length, `page ${label} must render content`).toBeGreaterThan(30);
      expect(text).not.toContain('Application error');
      expect(text).not.toContain('This page could not be found');
      expect(text).not.toContain('404 Not Found');
    }
    expect(app.pageErrors).toEqual([]);
  });

  test('退出登录调用 POST /api/auth/logout（带 CSRF 头）→ 回登录页；旧 Cookie 401；后退/直达受保护页不显示数据', async ({ app }) => {
    const { page, context, server, admin } = app;
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    let logoutSeen = false;
    let logoutMethod = '';
    let logoutHeaders: Record<string, string> = {};
    page.on('request', (req) => {
      if (req.url().endsWith('/api/auth/logout')) {
        logoutSeen = true;
        logoutMethod = req.method();
        logoutHeaders = req.headers();
      }
    });
    const cookies = await context.cookies();
    const session = cookies.find((c) => c.name === 'httpx_admin_session');
    expect(session).toBeTruthy();
    const oldCookie = `httpx_admin_session=${session!.value}`;

    await page.getByRole('button', { name: /退出登录/ }).first().click();
    await page.waitForURL(/\/login/, { timeout: 10000 });
    await expect(page.getByLabel(/用户名/)).toBeVisible();
    expect(logoutSeen, 'logout must call POST /api/auth/logout').toBe(true);
    expect(logoutMethod).toBe('POST');
    expect(logoutHeaders['x-csrf-token'], 'logout must carry X-CSRF-Token').toMatch(/^[0-9a-f]{64}$/);

    // Old cookie is dead on the server.
    const stale = new AdminClient(server.port, admin.host);
    stale.cookie = oldCookie;
    expect((await stale.get('/api/instances')).status).toBe(401);
    expect((await stale.get('/api/auth/session')).status).toBe(401);

    // Browser back must not reveal authenticated data.
    await page.goBack();
    await page.waitForTimeout(800);
    const afterBack = await page.locator('body').innerText();
    expect(afterBack).not.toContain('新建实例');
    await expect(page.getByLabel(/用户名/)).toBeVisible({ timeout: 8000 }).catch(async () => {
      // If the browser restored a protected URL, the app must immediately redirect/show login again.
      await page.waitForURL(/\/login/, { timeout: 8000 });
      await expect(page.getByLabel(/用户名/)).toBeVisible();
    });
    // Direct navigation to a protected route -> login page, no data.
    await page.goto('/instances');
    await expect(page.getByLabel(/用户名/)).toBeVisible({ timeout: 10000 });
    const afterDirect = await page.locator('body').innerText();
    expect(afterDirect).not.toContain('新建实例');
    expect(afterDirect).not.toContain('代理端口');
  });

  test('会话过期（sessionTtlSeconds=10）后前端自动清空登录态跳登录页、不白屏/不显示原始 JSON；重新登录恢复', async ({ app }) => {
    const { page, admin } = app;
    const patched = await admin.patch('/api/config', { sessionTtlSeconds: 10 });
    expect(patched.status).toBe(200);
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    await expect(page.getByText('admin').first()).toBeVisible();
    // Session lives 10s; the 5s polling (or a manual operation) gets 401 and redirects to /login with a prompt.
    await page.waitForURL(/\/login/, { timeout: 24000 });
    await expect(page.getByLabel(/用户名/)).toBeVisible({ timeout: 8000 });
    const text = await page.locator('body').innerText();
    expect(text).not.toContain('UNAUTHENTICATED');
    expect(text).not.toContain('"error"');
    expect(text).not.toContain('新建实例');
    // A friendly hint is shown (session expired / please login again / 登录已过期 etc.).
    const hint = text.match(/过期|重新登录|请先登录|登录已失效|会话/);
    expect(hint, `login page should indicate an expired/invalid session; body=${text.slice(0, 300)}`).not.toBeNull();
    expect(page.url()).toContain('/login');
    // Fresh login recovers the console.
    await uiLogin(app);
    await expect(page.getByRole('link', { name: '实例', exact: true }).first()).toBeVisible();
    expect(DEFAULT_PASSWORD.length).toBeGreaterThan(0);
  });
});