/**
 * TC-J01（R-124）浏览器 Network 记录 + TC-A05（R-05）：仅 Rust 进程托管静态导出，离线/同源加载全部页面与资源，
 * 无外部域请求、无失败资源/404、样式与脚本生效、未登录静态页可达。
 */
import { test, expect, uiLogin, gotoNav, httpsRequest, sleep } from '../helpers';

test.describe('TC-J01 静态导出浏览器 Network 验证 (R-124, R-05)', () => {
  test('未登录可达登录页并登录；七个页面全部资源同源加载成功、无外网/无失败请求、样式脚本生效、未登录静态页仍可达', async ({ app }) => {
    const { page } = app;
    const failed: Array<{ url: string; reason: string }> = [];
    page.on('requestfailed', (req) => failed.push({ url: req.url(), reason: req.failure()?.errorText ?? 'failed' }));
    await page.goto('/login');
    await expect(page.getByLabel(/用户名/)).toBeVisible({ timeout: 10000 });
    // Public login page is served as static HTML without authentication.
    const anon = await httpsRequest(app.server.port, '127.0.0.1', 'GET', '/login');
    expect(anon.status).toBe(200);
    expect(anon.body.toLowerCase()).toContain('<!doctype html');

    await uiLogin(app);
    const navs: Array<[string, RegExp]> = [
      ['总览', /\/$/], ['实例', /\/instances$/], ['配置', /\/config$/], ['指标', /\/metrics$/],
      ['日志', /\/logs$/], ['审计', /\/audit$/], ['封禁', /\/bans$/],
    ];
    for (const [label, re] of navs) {
      await gotoNav(app, label, re);
      await sleep(650);
    }
    const origin = new URL(app.server.baseURL).origin;
    expect(app.externalRequests, 'no external-domain request is allowed').toEqual([]);
    for (const url of app.requests) {
      try {
        const parsed = new URL(url);
        if (parsed.protocol === 'http:' || parsed.protocol === 'https:') expect(parsed.origin, `cross-origin request ${url}`).toBe(origin);
      } catch { /* data:/blob: URLs are not network requests */ }
    }
    const hardFailed = failed.filter((f) => !f.url.startsWith('data:') && !f.url.startsWith('blob:') && !f.url.endsWith('/favicon.ico'));
    expect(hardFailed, `no failed request (resource/network) expected during navigation: ${JSON.stringify(hardFailed.slice(0, 5))}`).toEqual([]);
    const serious = app.failedResponses.filter((r) => r.status >= 400 && !r.url.endsWith('/favicon.ico') && !(r.status === 401 && r.url.includes('/api/auth/session')));
    expect(serious, `no 4xx/5xx responses expected during normal navigation: ${JSON.stringify(serious.slice(0, 5))}`).toEqual([]);

    // Styles and scripts are loaded from the Rust origin and applied.
    const styleInfo = await page.evaluate(() => ({
      sheets: document.styleSheets.length, font: getComputedStyle(document.body).fontFamily,
      bg: getComputedStyle(document.body).backgroundColor,
    }));
    expect(styleInfo.sheets, 'at least one stylesheet must be applied').toBeGreaterThan(0);
    expect(styleInfo.font.length).toBeGreaterThan(0);
    const scripts = await page.locator('script[src]').evaluateAll((els) => els.map((e) => (e as HTMLScriptElement).src));
    expect(scripts.length).toBeGreaterThan(0);
    for (const src of scripts) expect(new URL(src).origin, `script ${src} must be same-origin`).toBe(origin);
    // Successful static assets were fetched from /_next/static with 200 (hashed JS/CSS bundles).
    const staticRequests = app.requests.filter((u) => u.includes('/_next/static/'));
    expect(staticRequests.length, 'hashed _next/static bundles must be loaded').toBeGreaterThan(0);
    expect(app.pageErrors).toEqual([]);
  });
});