/**
 * TC-J09（R-133）审计页：列（时间/操作者/来源 IP/动作/对象/结果/详情）、默认倒序、5 类操作事件行与 API 一致、
 * 结果筛选（拒绝/denied 只显示 auth.login.blocked）、动作筛选（instance.start）、关键字=实例 ID、详情脱敏、
 * 页面无编辑/删除控件、新事件刷新可见、超过一页加载更早且不重复。
 */
import type { Locator, Page } from '@playwright/test';
import {
  test, expect, uiLogin, gotoNav, createInstance, startInstance, stopInstance, httpsRequest, writeBansFileAtomic,
  waitFor, sleep,
} from '../helpers';

async function rows(page: Page): Promise<Locator> {
  // Event rows carry data-audit-id; the expandable detail row (<tr class="detailRow">) does not.
  const auditRows = page.locator('tbody tr[data-audit-id]');
  if (await auditRows.count()) return auditRows;
  const tr = page.locator('tbody tr');
  if (await tr.count()) return tr;
  const roleRows = page.locator('[role="row"]');
  if (await roleRows.count()) return roleRows;
  return page.locator('main li, main article');
}

async function rowIds(page: Page): Promise<string[]> {
  const locator = await rows(page);
  return locator.evaluateAll((els) => els.map((el) => el.getAttribute('data-audit-id')).filter((v): v is string => !!v));
}

async function rowTexts(page: Page): Promise<string[]> {
  return (await rows(page)).allInnerTexts().catch(() => [] as string[]);
}

async function refreshAudit(app: any): Promise<void> {
  const btn = app.page.getByRole('button', { name: /刷新/ }).first();
  if (await btn.count()) await btn.click();
  await sleep(450);
}

async function chooseOption(page: Page, optionPattern: RegExp): Promise<boolean> {
  const selects = page.locator('select');
  const count = await selects.count();
  for (let i = 0; i < count; i += 1) {
    const sel = selects.nth(i);
    const options = await sel.locator('option').evaluateAll((els) => els.map((e) => ({ value: (e as HTMLOptionElement).value, text: (e.textContent ?? '').trim() })));
    const hit = options.find((o) => optionPattern.test(o.text));
    if (hit) { await sel.selectOption(hit.value); return true; }
  }
  return false;
}

async function searchInput(page: Page): Promise<Locator> {
  for (const candidate of [
    page.locator('input[type="search"]'), page.locator('input[name="q"]'),
    page.getByPlaceholder(/搜索|关键字|关键词|查询|过滤/), page.getByLabel(/搜索|关键字|关键词/),
  ]) {
    if (await candidate.count()) return candidate.first();
  }
  throw new Error('audit page keyword search input not found');
}

test.describe('TC-J09 审计页 (R-133)', () => {
  test('列齐全、默认时间倒序、登录成功/错误登录/创建实例/启动实例/修改配置五类事件行可见且与 API 一致、无编辑/删除控件', async ({ app }) => {
    const { page, admin, server } = app;
    // Produce events: login success from 127.0.0.1, wrong login, create, start, config PATCH.
    const apiV = new (admin.constructor as any)(server.port, '127.0.0.1');
    await apiV.login('admin', 'Liang12123');
    const wrong = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: 'wrong-audit-ui' }),
    });
    expect(wrong.status).toBe(401);
    const inst = await createInstance(admin, { name: 'audit-ui-a', targetPort: 9 });
    await startInstance(admin, inst.id);
    expect((await admin.patch('/api/config', { logLevel: 'debug' })).status).toBe(200);

    await uiLogin(app);
    await gotoNav(app, '审计', /\/audit$/);
    await refreshAudit(app);
    await waitFor(async () => (await rowTexts(page)).length >= 5, 10000, 300, 'audit rows rendered');
    const body = await page.locator('body').innerText();
    for (const header of [/时间/, /操作者/, /来源\s*IP/, /动作/, /对象/, /结果/, /详情/]) {
      expect(body, `audit page must show column ${header}`).toMatch(header);
    }
    // The five event classes are visible (machine code or Chinese label + explanation).
    expect(body).toMatch(/auth\.login\.success|登录成功/);
    expect(body).toMatch(/auth\.login\.failure|登录失败/);
    expect(body).toMatch(/instance\.create|创建实例/);
    expect(body).toMatch(/instance\.start|启动实例/);
    expect(body).toMatch(/config\.update|修改配置|配置更新/);
    expect(body).toMatch(/admin/);
    expect(body).toMatch(/127\.0\.0\.1|::1/);
    expect(body).toMatch(/success|成功/);
    // API is ordered newest first. The newest event is the UI login performed above (uiLogin), so the first
    // UI row must correspond to apiItems[0] (whatever its action) and the config.update event must exist.
    const apiItems = await admin.auditAll({ limit: 500 });
    expect(apiItems.length).toBeGreaterThanOrEqual(5);
    expect(apiItems.some((ev: any) => ev.action === 'config.update')).toBe(true);
    const texts = await rowTexts(page);
    const newest = apiItems[0];
    const actionPatterns: Record<string, RegExp> = {
      'config.update': /config\.update|修改配置|配置更新/,
      'auth.login.success': /auth\.login\.success|登录成功/,
      'auth.login.failure': /auth\.login\.failure|登录失败/,
      'instance.create': /instance\.create|创建实例/,
      'instance.start': /instance\.start|启动实例/,
    };
    const newestPattern = actionPatterns[newest.action] ?? new RegExp(newest.action.replace(/\./g, '\\.'));
    expect(texts[0], `first row must be the newest API audit event (${newest.action})`).toMatch(newestPattern);
    expect(texts[0]).toContain(newest.actor);
    // Times descending: parse the leading time-like tokens of the first rows if possible.
    const timeLike = texts.map((t) => (t.match(/\d{4}[-/]\d{1,2}[-/]\d{1,2}[ T]\d{2}:\d{2}:\d{2}|\d{1,2}:\d{2}:\d{2}/) ?? [''])[0]).filter(Boolean);
    if (timeLike.length >= 2) {
      for (let i = 1; i < timeLike.length; i += 1) {
        expect(timeLike[i - 1].replace(/\//g, '-').localeCompare(timeLike[i].replace(/\//g, '-')), 'audit rows must be newest first').toBeGreaterThanOrEqual(0);
      }
    }
    // No edit/delete controls for audit records.
    for (const name of [/编辑/, /删除/, /修改记录/, /清除/]) {
      expect(await page.getByRole('button', { name }).count(), `audit page must not offer ${name}`).toBe(0);
    }
    expect(app.pageErrors).toEqual([]);
  });

  test('结果筛选 denied 只显示 auth.login.blocked；动作筛选 instance.start 只显示启动事件；关键字=实例ID只显示相关行；详情脱敏；新事件刷新可见', async ({ app }) => {
    const { page, admin, server } = app;
    // Produce events: create/start/stop instance, config PATCH, login success/failure, and a denied blocked event.
    const apiV = new (admin.constructor as any)(server.port, '127.0.0.1');
    await apiV.login('admin', 'Liang12123');
    const inst = await createInstance(admin, { name: 'audit-ui-b', targetPort: 9 });
    await startInstance(admin, inst.id);
    await stopInstance(admin, inst.id);
    expect((await admin.patch('/api/config', { logLevel: 'warn' })).status).toBe(200);
    await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: 'wrong-audit-ui-2' }),
    });
    // Use an alternate loopback source (127.0.0.3) for the blocked attempt so neither the UI
    // session (127.0.0.1) nor the admin verification session (::1) is affected by the external ban.
    writeBansFileAtomic(server, [{ ip: '127.0.0.3', failedCount: 15, permanent: true, bannedUntil: null, updatedAt: new Date().toISOString() }]);
    await waitFor(async () => (await admin.getJson('/api/bans')).records.some((r: any) => r.ip === '127.0.0.3' && r.active === true), 6000, 200, 'external permanent record loaded');
    const blockedResp = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: 'Liang12123' }),
      localAddress: '127.0.0.3',
    });
    expect(blockedResp.status).toBe(429);
    const deniedApi = await admin.auditAll({ result: 'denied' });
    expect(deniedApi.length).toBeGreaterThanOrEqual(1);
    expect(deniedApi.every((e: any) => e.action === 'auth.login.blocked')).toBe(true);

    await uiLogin(app);
    await gotoNav(app, '审计', /\/audit$/);
    await refreshAudit(app);
    await waitFor(async () => (await rowTexts(page)).length >= 5, 10000, 300, 'audit rows rendered');
    const allBefore = await rowTexts(page);

    // Result filter: denied/拒绝 -> only auth.login.blocked rows.
    let filtered = await chooseOption(page, /denied|拒绝/);
    if (!filtered) {
      const btn = page.getByRole('button', { name: /拒绝|denied/i }).first();
      if (await btn.count()) { await btn.click(); filtered = true; }
    }
    expect(filtered, 'audit page must expose a result filter with a denied/拒绝 option').toBe(true);
    await refreshAudit(app);
    await waitFor(async () => {
      const texts = await rowTexts(page);
      return texts.length > 0 && texts.length < allBefore.length && texts.every((t) => /denied|拒绝/.test(t));
    }, 10000, 400, 'result=denied filter shows only denied rows');
    const deniedRows = await rowTexts(page);
    for (const t of deniedRows) {
      expect(t).toMatch(/denied|拒绝/);
      expect(t).toMatch(/auth\.login\.blocked|登录.*(封禁|阻止|拒绝)/);
    }

    // Reset result filter to all; then action filter instance.start.
    const resetResult = await chooseOption(page, /^(全部|all|全部结果)$/i);
    if (!resetResult) {
      const allBtn = page.getByRole('button', { name: /^全部$|全部结果/ }).first();
      if (await allBtn.count()) await allBtn.click();
    }
    await refreshAudit(app);
    await waitFor(async () => (await rowTexts(page)).length >= allBefore.length, 8000, 300, 'result filter reset');
    const actionChosen = await chooseOption(page, /instance\.start|启动实例/);
    expect(actionChosen, 'audit page must expose an action filter with instance.start').toBe(true);
    await refreshAudit(app);
    await waitFor(async () => {
      const texts = await rowTexts(page);
      return texts.length > 0 && texts.every((t) => /instance\.start|启动实例|启动/.test(t));
    }, 10000, 400, 'action filter shows only instance.start');
    for (const t of await rowTexts(page)) expect(t).toMatch(/instance\.start|启动/);
    // Reset action filter.
    const resetAction = await chooseOption(page, /^(全部|all|全部动作)$/i);
    if (!resetAction) {
      const allBtn = page.getByRole('button', { name: /^全部$|全部动作/ }).first();
      if (await allBtn.count()) await allBtn.click();
    }
    await refreshAudit(app);

    // Keyword = instance ID -> only related rows.
    const input = await searchInput(page);
    await input.fill(inst.id);
    await input.press('Enter').catch(() => undefined);
    const searchBtn = page.getByRole('button', { name: /搜索|查询/ }).first();
    if (await searchBtn.count()) await searchBtn.click().catch(() => undefined);
    await refreshAudit(app);
    await waitFor(async () => {
      const texts = await rowTexts(page);
      return texts.length > 0 && texts.length < allBefore.length && texts.every((t) => t.includes(inst.id) || t.includes(inst.id.slice(0, 8)));
    }, 10000, 450, 'keyword=instance id shows only related rows');
    const related = await rowTexts(page);
    expect(related.some((t) => /instance\.(create|start|stop|update)|创建实例|启动实例|停止实例/.test(t))).toBe(true);
    // Clear keyword.
    await input.fill('');
    await input.press('Enter').catch(() => undefined);
    await refreshAudit(app);

    // Details are expandable / visible and contain redacted detail without secrets.
    const detailBtn = page.getByRole('button', { name: /详情|展开|查看/ }).first();
    if (await detailBtn.count()) await detailBtn.click().catch(() => undefined);
    else {
      const firstRow = (await rows(page)).first();
      await firstRow.hover().catch(() => undefined);
    }
    await sleep(400);
    const bodyWithDetail = await page.locator('body').innerText();
    expect(bodyWithDetail).toMatch(/changedFields|name|logLevel|target|instance:/);
    for (const secret of [inst.tunnelToken, 'Liang12123', 'PRIVATE KEY', 'wrong-audit-ui-2', 'httpx_admin_session']) {
      expect(bodyWithDetail, `audit page must never show secret ${secret.slice(0, 8)}…`).not.toContain(secret);
    }
    const auditBlob = JSON.stringify(await admin.auditAll({ limit: 500 }));
    for (const secret of [inst.tunnelToken, 'Liang12123', 'wrong-audit-ui-2', 'PRIVATE KEY']) {
      expect(auditBlob).not.toContain(secret);
    }

    // New event becomes visible after refresh (or auto refresh ≤5s).
    const countBefore = (await rowTexts(page)).length;
    expect((await admin.patch('/api/config', { logLevel: 'info' })).status).toBe(200);
    await waitFor(async () => {
      await refreshAudit(app);
      const texts = await rowTexts(page);
      return texts.length > countBefore || texts.some((t) => /config\.update|修改配置|配置更新/.test(t) && /info/.test(t));
    }, 10000, 450, 'new audit event visible after refresh');
  });

  test('超过一页可"加载更多"追加更早事件且不重复', async ({ app }) => {
    const { page, admin } = app;
    for (let i = 0; i < 210; i += 1) {
      const resp = await admin.patch('/api/config', { logLevel: i % 2 === 0 ? 'debug' : 'info' });
      expect(resp.status).toBe(200);
    }
    await uiLogin(app);
    await gotoNav(app, '审计', /\/audit$/);
    await refreshAudit(app);
    await waitFor(async () => (await rowTexts(page)).length > 10, 10000, 300, 'first page of audit rows rendered');
    const firstPage = await rowTexts(page);
    const firstIds = await rowIds(page);
    expect(firstIds.length).toBeGreaterThan(0);
    expect(new Set(firstIds).size, 'first page audit ids must be unique').toBe(firstIds.length);
    const moreBtn = page.getByRole('button', { name: /加载更多|加载较早|更多|更早|下一页/ }).first();
    const hasMore = (await moreBtn.count()) > 0 && (await moreBtn.isVisible().catch(() => false));
    expect(hasMore, 'with >100 audit events the page must offer 加载更多/分页').toBe(true);
    await moreBtn.click();
    await waitFor(async () => (await rowTexts(page)).length > firstPage.length, 8000, 300, 'more audit rows appended');
    const after = await rowTexts(page);
    const afterIds = await rowIds(page);
    for (let i = 0; i < firstPage.length; i += 1) expect(after[i]).toBe(firstPage[i]);
    // Uniqueness is checked by the stable audit event id (data-audit-id), not by rendered text: many
    // consecutive config.update rows are intentionally identical except for their id.
    expect(afterIds.length, 'every rendered audit row must carry its data-audit-id').toBe(after.length);
    expect(new Set(afterIds).size, 'loaded audit pages must not repeat events').toBe(afterIds.length);
    for (let i = 0; i < firstIds.length; i += 1) expect(afterIds[i]).toBe(firstIds[i]);
    expect(after.length).toBeGreaterThan(firstPage.length);
    expect((await admin.auditAll({ limit: 500 })).length).toBeGreaterThan(210);
  });
});