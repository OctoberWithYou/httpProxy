/** TC-J04（R-127）总览页：空态、计数与 API 一致、运行时长/请求统计、行内停止/启动、客户端强杀、端口占用错误、刷新与自动刷新 ≤5s。
 * 兼验 TC-C14（R-47 前端部分）：列表/详情的状态、在线客户端数、lastError 与 GET /api/instances 一致（刷新后一致）。 */
import {
  test, expect, uiLogin, gotoNav, createInstance, startInstance, stopInstance, startClient, killTree, startTarget,
  occupyPort, closeServer, waitFor, waitInstance, httpsRequest, sleep,
} from '../helpers';
import type { Locator, Page } from '@playwright/test';

function rowFor(page: Page, name: string): Locator {
  return page.getByText(name, { exact: false }).first().locator(
    'xpath=ancestor::*[.//button[contains(normalize-space(.), "停止")] or .//button[contains(normalize-space(.), "启动")]][1]',
  );
}

async function refreshAndText(app: any): Promise<string> {
  const refresh = app.page.getByRole('button', { name: /刷新/ }).first();
  if (await refresh.count()) await refresh.click();
  await sleep(400);
  return app.page.locator('body').innerText();
}

test.describe('TC-J04 总览页 (R-127)', () => {
  test('全新无实例：实例总数/运行中/在线客户端为 0，显示友好空态且无 JS 异常', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    await gotoNav(app, '总览', /\//);
    const body = await page.locator('body').innerText();
    expect(body).toMatch(/实例总数/);
    expect(body).toMatch(/运行中/);
    expect(body).toMatch(/在线客户端/);
    expect(body, '实例总数 must read 0 in empty state').toMatch(/实例总数[\s\S]{0,40}?0/);
    expect(body, '运行中 must read 0 in empty state').toMatch(/运行中[\s\S]{0,40}?0/);
    expect(body, '在线客户端 must read 0 in empty state').toMatch(/在线客户端[\s\S]{0,40}?0/);
    const emptyHint = await page.getByText(/暂无|还没有|尚无|未创建|空态|创建.*实例/).first().isVisible().catch(() => false);
    expect(emptyHint, 'overview must show a friendly empty state').toBe(true);
    expect(app.pageErrors).toEqual([]);
    const refresh = page.getByRole('button', { name: /刷新/ }).first();
    expect(await refresh.isVisible().catch(() => false), 'overview must expose a manual refresh button').toBe(true);
  });

  test('实例+客户端真实流量后刷新：计数/行信息/运行时长/请求统计与 API 一致；行内停止/启动恢复；强杀客户端在线数回落；端口占用启动错误', async ({ app }) => {
    const { page, admin } = app;
    // 1s aggregation so request totals refresh quickly (default interval is 10s).
    expect((await admin.patch('/api/config', { metricsIntervalSeconds: 1 })).status).toBe(200);
    const target = await startTarget();
    let client: any = null;
    let blocker: any = null;
    try {
      const inst = await createInstance(admin, { name: 'overview-a', targetPort: target.port });
      await startInstance(admin, inst.id);
      client = startClient(inst.tunnelPort, inst.tunnelToken, 'ov-client');
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 1, 10000, 'client connected');
      // One real proxied request so request counters become non-zero.
      const proxied = await httpsRequest(inst.proxyPort, '127.0.0.1', 'GET', '/hello');
      expect(proxied.status).toBe(200);
      expect(proxied.body).toBe('ok');
      // Wait until the metrics aggregator has counted the request in totals.http.requests.
      await waitFor(async () => (await admin.getJson('/api/metrics/snapshot')).totals['http.requests'] >= 1, 10000, 250, 'http.requests total counted');
      await sleep(600);

      await uiLogin(app);
      await gotoNav(app, '总览', /\//);
      await page.reload();
      await expect(page.getByText('overview-a').first()).toBeVisible({ timeout: 10000 });
      let body = await page.locator('body').innerText();
      expect(body).toMatch(/实例总数[\s\S]{0,40}?1/);
      expect(body).toMatch(/运行中[\s\S]{0,40}?1/);
      expect(body).toMatch(/在线客户端[\s\S]{0,40}?1/);
      expect(body).toContain(String(inst.proxyPort));
      expect(body).toContain(String(inst.tunnelPort));
      const rowText = await rowFor(page, 'overview-a').innerText();
      expect(rowText).toContain('overview-a');
      expect(rowText).toMatch(/运行中/);
      expect(rowText).toMatch(/1/);
      expect(body).toMatch(/运行时长|已运行|uptime/i);
      expect(body).toMatch(/请求/);
      const snapshot = await admin.getJson('/api/metrics/snapshot');
      const apiRequests = snapshot.totals['http.requests'];
      expect(apiRequests).toBeGreaterThanOrEqual(1);
      expect(body, `overview request total must match API http.requests=${apiRequests}`).toContain(String(apiRequests));

      // Stop from the row -> 已停止, running count 0, connected 0; API agrees.
      await rowFor(page, 'overview-a').getByRole('button', { name: /停止/ }).first().click();
      await expect.poll(async () => (await admin.getJson(`/api/instances/${inst.id}`)).status.state, { timeout: 8000 }).toBe('stopped');
      await waitFor(async () => {
        body = await refreshAndText(app);
        const rowNow = await rowFor(page, 'overview-a').innerText();
        // NB: the summary sub-label always reads "运行中 X · 已停止 Y", so check the instance row itself for 已停止.
        return /实例总数[\s\S]{0,40}?1/.test(body) && /运行中[\s\S]{0,40}?0/.test(body) && /在线客户端[\s\S]{0,40}?0/.test(body) && /已停止/.test(rowNow);
      }, 8000, 300, 'overview reflects stopped state and zero counters');
      const apiStopped = await admin.getJson(`/api/instances/${inst.id}`);
      expect(apiStopped.status.connectedClients).toBe(0);

      // Start again from the UI -> 运行中; client reconnects.
      await rowFor(page, 'overview-a').getByRole('button', { name: /启动/ }).first().click();
      await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).status.state === 'running', 10000, 200, 'instance running again');
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 1, 15000, 'client reconnected after restart');
      await waitFor(async () => /运行中/.test(await refreshAndText(app)), 8000, 300, 'overview shows running again');

      // Force-kill the client -> online count drops to 0 while the instance stays running.
      await killTree(client);
      client = null;
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 0 && i.status.state === 'running', 6000, 'connectedClients back to 0');
      await waitFor(async () => {
        body = await refreshAndText(app);
        const rowNow = await rowFor(page, 'overview-a').innerText();
        // The summary sub-label always contains "已停止 0"; assert the instance row itself is still 运行中.
        return /在线客户端[\s\S]{0,40}?0/.test(body) && /运行中实例[\s\S]{0,30}?1/.test(body) && /运行中/.test(rowNow) && !/已停止/.test(rowNow);
      }, 8000, 300, 'overview shows zero clients with instance still running');

      // Stop via UI, occupy the tunnel port externally, click 启动 -> visible Chinese port-conflict error, instance stays stopped.
      await rowFor(page, 'overview-a').getByRole('button', { name: /停止/ }).first().click();
      await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).status.state === 'stopped', 8000, 200, 'instance stopped before conflict test');
      blocker = await occupyPort(inst.tunnelPort);
      await refreshAndText(app);
      await rowFor(page, 'overview-a').getByRole('button', { name: /启动/ }).first().click();
      await expect(page.getByText(/端口占用|PORT_IN_USE|已被占用|无法绑定/).first()).toBeVisible({ timeout: 10000 });
      const afterFail = await admin.getJson(`/api/instances/${inst.id}`);
      expect(afterFail.status.state).toBe('stopped');
      expect(afterFail.status.lastError).toBeTruthy();
    } finally {
      await closeServer(blocker);
      await killTree(client);
      await target.close();
    }
  });

  test('刷新按钮可用；无任何操作时页面在 ≤5s 自动刷新周期内反映 API 侧新建实例', async ({ app }) => {
    const { page, admin } = app;
    await uiLogin(app);
    await gotoNav(app, '总览', /\//);
    await expect(page.getByRole('button', { name: /刷新/ }).first()).toBeVisible();
    const created = await createInstance(admin, { name: 'auto-refresh-a', targetPort: 9 });
    expect(created.id).toBeTruthy();
    // No reload/click: the 5000ms polling must pick the new instance up (allow +2.5s tolerance).
    await expect(page.getByText('auto-refresh-a').first()).toBeVisible({ timeout: 8000 });
    const body = await page.locator('body').innerText();
    expect(body).toMatch(/实例总数[\s\S]{0,40}?1/);
    expect(app.pageErrors).toEqual([]);
  });
});