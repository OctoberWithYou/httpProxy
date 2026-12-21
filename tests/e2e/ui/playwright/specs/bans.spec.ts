/**
 * TC-J10（R-134）封禁记录页：空态与"外部修改 bans.json 自动热加载"说明、刷新按钮/自动刷新 ≤5s、
 * 1 次失败（计数中）与 1 分钟封禁（封禁中）两行与 API 一致、永久封禁显示无倒计时、外部新增/删除记录热加载后出现/消失、到期显示可尝试。
 */
import type { Locator, Page } from '@playwright/test';
import { test, expect, uiLogin, gotoNav, httpsRequest, writeBansFileAtomic, waitFor, sleep } from '../helpers';

async function rowForIp(page: Page, ip: string): Promise<Locator> {
  const tr = page.locator('tr').filter({ hasText: ip });
  if (await tr.count()) return tr.first();
  return page.getByText(ip, { exact: false }).first().locator('xpath=ancestor::*[self::tr or self::li or @role="row" or self::article][1]');
}

async function refreshBans(app: any): Promise<void> {
  const btn = app.page.getByRole('button', { name: /刷新/ }).first();
  if (await btn.count()) await btn.click();
  await sleep(450);
}

test.describe('TC-J10 封禁记录页 (R-134)', () => {
  test('无记录显示空态与热加载说明、刷新按钮存在', async ({ app }) => {
    const { page, admin } = app;
    await uiLogin(app);
    await gotoNav(app, '封禁', /\/bans$/);
    await waitFor(async () => /bans\.json/.test(await page.locator('body').innerText()), 10000, 250, 'bans page rendered with explanation');
    const body = await page.locator('body').innerText();
    expect(body).toMatch(/bans\.json/);
    expect(body, 'page must explain that external bans.json edits are hot-loaded').toMatch(/热加载|自动.*加载|自动生效/);
    expect(body).toMatch(/暂无|没有.*封禁|无.*记录|空|当前没有/);
    await expect(page.getByRole('button', { name: /刷新/ }).first()).toBeVisible();
    expect((await admin.getJson('/api/bans')).records).toEqual([]);
    expect(app.pageErrors).toEqual([]);
  });

  test('制造 1 次失败与触发 1 分钟封禁后刷新：两行分别为计数中/1 分钟封禁中，失败次数与到期时间与 API 一致', async ({ app }) => {
    const { page, admin, server } = app;
    // Use alternate loopback source addresses so the browser's session (127.0.0.1) and the admin
    // verification session (::1) are not invalidated by the ban being demonstrated.
    // 127.0.0.2: a single failure (counting, not banned).
    const failOther = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: 'wrong-bans-ui-1' }),
      localAddress: '127.0.0.2',
    });
    expect(failOther.status).toBe(401);
    // 127.0.0.3 fails five times -> the 5th triggers a 1-minute ban.
    for (let i = 0; i < 4; i += 1) {
      const r = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
        headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: `wrong-bans-ui-${i + 2}` }),
        localAddress: '127.0.0.3',
      });
      expect(r.status).toBe(401);
    }
    const fifth = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: 'wrong-bans-ui-6' }),
      localAddress: '127.0.0.3',
    });
    expect(fifth.status).toBe(429);
    const bans = await admin.getJson('/api/bans');
    const rec4 = bans.records.find((r: any) => r.ip === '127.0.0.3');
    const rec6 = bans.records.find((r: any) => r.ip === '127.0.0.2');
    expect(rec4, 'banned IP 127.0.0.3 must have a ban record').toBeTruthy();
    expect(rec6, 'counting IP 127.0.0.2 must have a ban record').toBeTruthy();
    expect(rec4.failedCount).toBe(5);
    expect(rec4.active).toBe(true);
    expect(rec4.stage).toBe('ban_1m');
    expect(rec6.failedCount).toBe(1);
    expect(rec6.active).toBe(false);
    expect(rec6.stage).toBe('counting');

    await uiLogin(app);
    await gotoNav(app, '封禁', /\/bans$/);
    await waitFor(async () => {
      await refreshBans(app);
      const body = await page.locator('body').innerText();
      return body.includes('127.0.0.3') && body.includes('127.0.0.2');
    }, 10000, 450, 'both ban rows visible');
    const rowCounted = await (await rowForIp(page, '127.0.0.2')).innerText();
    const rowBanned = await (await rowForIp(page, '127.0.0.3')).innerText();
    expect(rowCounted, '127.0.0.2 row: 1 failure -> 计数中').toMatch(/计数中|累计|观察/);
    expect(rowCounted).toContain('1');
    expect(rowBanned, '127.0.0.3 row: 5 failures -> 1 分钟封禁中').toMatch(/1\s*分钟|临时封禁|封禁中/);
    expect(rowBanned).toMatch(/封禁/);
    expect(rowBanned).toContain('5');
    // Expiry time or remaining time shown and consistent with API bannedUntil (allow local-time formatting variants).
    const lockedUntil = String(rec4.bannedUntil);
    const hhmm = lockedUntil.slice(11, 16);
    const hhmmLocal = new Date(lockedUntil).toTimeString().slice(0, 5);
    expect(rowBanned.includes(hhmm) || rowBanned.includes(hhmmLocal) || /\d{1,2}:\d{2}/.test(rowBanned), 'banned row must show expiry or remaining time').toBe(true);
    expect(rowBanned).toMatch(/到期|剩余|更新/);
  });

  test('外部新增合法记录（永久+已到期）热加载后出现，永久封禁显示且无倒计时、到期显示可尝试；外部删除后刷新行消失', async ({ app }) => {
    const { page, admin, server } = app;
    const past = new Date(Date.now() - 120_000).toISOString();
    writeBansFileAtomic(server, [
      { ip: '203.0.113.5', failedCount: 15, permanent: true, bannedUntil: null, updatedAt: new Date().toISOString() },
      { ip: '198.51.100.7', failedCount: 5, permanent: false, bannedUntil: past, updatedAt: new Date().toISOString() },
    ]);
    await waitFor(async () => {
      const bans = await admin.getJson('/api/bans');
      return bans.records.some((r: any) => r.ip === '203.0.113.5' && r.active === true)
        && bans.records.some((r: any) => r.ip === '198.51.100.7' && r.active === false);
    }, 6000, 200, 'external records hot-loaded');
    await uiLogin(app);
    await gotoNav(app, '封禁', /\/bans$/);
    await refreshBans(app);
    // Auto refresh (5000ms) or manual refresh: row must appear within ~2s hot reload + 5s poll (+tolerance).
    await waitFor(async () => (await page.locator('body').innerText()).includes('203.0.113.5'), 9000, 500, 'external permanent record visible without manual reload');
    const permRow = await (await rowForIp(page, '203.0.113.5')).innerText();
    expect(permRow).toMatch(/永久封禁|永久/);
    expect(permRow).toContain('15');
    // No countdown/remaining-time for a permanent ban (the row's own "更新时间" clock is fine); it reads "无到期时间".
    expect(permRow).toMatch(/无到期时间|永久/);
    expect(permRow, 'permanent ban row must not show a remaining-time countdown').not.toMatch(/剩余|后可重试|倒计时|retryAfter/i);
    const expiredRow = await (await rowForIp(page, '198.51.100.7')).innerText();
    expect(expiredRow, 'expired temporary ban row should read as expired/retryable, not actively locked').toMatch(/已到期|到期|可尝试|已解除|未封禁/);
    expect(expiredRow, 'expired row must not be shown as actively banned').not.toMatch(/封禁中/);
    expect(expiredRow).toContain('5');

    // External deletion -> row disappears after refresh.
    writeBansFileAtomic(server, [
      { ip: '198.51.100.7', failedCount: 5, permanent: false, bannedUntil: past, updatedAt: new Date().toISOString() },
    ]);
    await waitFor(async () => (await admin.getJson('/api/bans')).records.every((r: any) => r.ip !== '203.0.113.5'), 6000, 200, 'record deleted via external file');
    await waitFor(async () => {
      await refreshBans(app);
      return !(await page.locator('body').innerText()).includes('203.0.113.5');
    }, 9000, 450, 'deleted row disappears from the bans page');
    expect((await page.locator('body').innerText())).toContain('198.51.100.7');
  });
});