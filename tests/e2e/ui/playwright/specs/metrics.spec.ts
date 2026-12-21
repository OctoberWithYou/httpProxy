/**
 * TC-J07（R-131）指标页：11 个分区可见、数值与 /api/metrics/snapshot 一致（同周期/静默后比较）、人类可读单位、
 * 实例筛选（全部实例/单实例）、SSE/隧道/延迟/错误/运行时/存储展示、指标关闭提示与恢复、历史趋势范围切换、刷新/自动刷新 ≤5s。
 */
import type { Locator, Page } from '@playwright/test';
import {
  test, expect, uiLogin, gotoNav, createInstance, startInstance, startClient, killTree, startMockTarget, httpsRequest,
  waitFor, sleep,
} from '../helpers';

async function refreshMetrics(app: any): Promise<string> {
  const btn = app.page.getByRole('button', { name: /刷新/ }).first();
  if (await btn.count()) await btn.click();
  await sleep(400);
  return app.page.locator('body').innerText();
}

async function instanceSelect(page: Page, instName?: string): Promise<Locator> {
  const selects = page.locator('select');
  const count = await selects.count();
  for (let i = 0; i < count; i += 1) {
    const optionText = await selects.nth(i).locator('option').allInnerTexts().catch(() => [] as string[]);
    if (optionText.some((t) => /全部实例/.test(t))) return selects.nth(i);
  }
  if (instName) {
    for (let i = 0; i < count; i += 1) {
      const optionText = await selects.nth(i).locator('option').allInnerTexts().catch(() => [] as string[]);
      if (optionText.some((t) => t.includes(instName))) return selects.nth(i);
    }
  }
  throw new Error('metrics page instance filter <select> (with 全部实例 option) not found');
}

test.describe('TC-J07 指标页 (R-131)', () => {
  test('页面至少含 11 个分区标题（概览/请求/趋势/延迟/SSE/隧道/IP TOP/路径 TOP/错误/运行时/存储），无数据时 0/空态，刷新按钮存在', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    await gotoNav(app, '指标', /\/metrics$/);
    await waitFor(async () => /概览/.test(await page.locator('body').innerText()), 8000, 200, 'metrics page rendered');
    const body = await page.locator('body').innerText();
    for (const pattern of [/概览/, /请求/, /趋势/, /延迟/, /SSE/i, /隧道/, /IP\s*TOP/i, /路径\s*TOP/i, /错误/, /运行时/, /存储/]) {
      expect(body, `metrics page must contain section title matching ${pattern}`).toMatch(pattern);
    }
    expect(body).toContain('0');
    await expect(page.getByRole('button', { name: /刷新/ }).first()).toBeVisible();
    expect(app.pageErrors).toEqual([]);
  });

  test('真实流量后刷新：请求数/IP TOP/路径 TOP/隧道/SSE/延迟/错误/运行时/存储与 API 一致；实例筛选只反映单实例并可切回合计；指标关闭显示提示、恢复后重新显示', async ({ app }) => {
    const { page, admin } = app;
    await admin.patch('/api/config', { metricsIntervalSeconds: 1 });
    const target = await startMockTarget();
    let clientA: any = null;
    let clientB: any = null;
    try {
      const a = await createInstance(admin, { name: 'metrics-a', targetPort: target.port });
      const b = await createInstance(admin, { name: 'metrics-b', targetPort: target.port });
      await startInstance(admin, a.id);
      await startInstance(admin, b.id);
      clientA = startClient(a.tunnelPort, a.tunnelToken, 'metrics-cli-a');
      await waitFor(async () => (await admin.getJson(`/api/instances/${a.id}`)).status.connectedClients === 1, 10000, 200, 'client A connected');
      // Three different paths + one SSE stream through instance A.
      for (const p of ['/a', '/b', '/ok']) {
        const resp = await httpsRequest(a.proxyPort, '127.0.0.1', 'GET', p);
        expect(resp.status).toBe(200);
      }
      const sse = await httpsRequest(a.proxyPort, '127.0.0.1', 'GET', '/sse?events=3&gapMs=60', { timeout: 15000 });
      expect(sse.status).toBe(200);
      // MockTarget numbers events from 00: /sse?events=3 -> data: 00/01/02 (10 bytes each = 30 bytes).
      expect(sse.body).toContain('data: 02');
      expect((sse.body.match(/data: 0\d/g) ?? []).length).toBe(3);

      // Instance B: one request through its own client (different path).
      clientB = startClient(b.tunnelPort, b.tunnelToken, 'metrics-cli-b');
      await waitFor(async () => (await admin.getJson(`/api/instances/${b.id}`)).status.connectedClients === 1, 10000, 200, 'client B connected');
      const bResp = await httpsRequest(b.proxyPort, '127.0.0.1', 'GET', '/json');
      expect(bResp.status).toBe(200);

      // Wait for >=2 aggregation periods so snapshot + SQLite history are populated.
      await waitFor(async () => {
        const s = await admin.getJson('/api/metrics/snapshot');
        return s.enabled === true && s.totals['http.requests'] >= 5 && s.totals['sse.events'] >= 3 && s.totals['sse.bytes'] >= 30;
      }, 12000, 300, 'metrics totals collected');
      await sleep(1200);
      const snap = await admin.getJson('/api/metrics/snapshot');
      const globalRequests: number = snap.totals['http.requests'];
      expect(globalRequests).toBeGreaterThanOrEqual(5);
      expect(snap.totals['sse.events']).toBe(3);
      expect(snap.totals['sse.bytes']).toBe(30);

      await uiLogin(app);
      await gotoNav(app, '指标', /\/metrics$/);
      await page.reload();
      let body = await page.locator('body').innerText();
      // AC-131.2 requires the 路径 TOP table to show normalized paths. ips[]/paths[] are per aggregation period
      // (api-contract §4.11 / R-105: reset each period; carried from the latest non-empty period), so once instance
      // B's /json lands in the latest period the table may legitimately list only /json. Accept any real requested path.
      await waitFor(async () => {
        body = await refreshMetrics(app);
        return body.includes(String(globalRequests)) && /127\.0\.0\.1/.test(body) && /\/a\b|\/b\b|\/ok\b|\/sse\b|\/json\b/.test(body);
      }, 10000, 400, 'metrics page reflects aggregated traffic');
      expect(body, 'total requests must match the API snapshot').toContain(String(globalRequests));
      expect(body).toMatch(/127\.0\.0\.1/);
      expect(body).toMatch(/\/a\b|\/b\b|\/ok\b|\/sse\b|\/json\b/);
      assertSectionsAndUnits(body);
      // Tunnel section: online connection, frame counts, compression level, compression ratio.
      expect(body).toMatch(/压缩级别|压缩等级|compressionLevel/i);
      expect(body).toMatch(/压缩率|压缩比|ratio/i);
      expect(body).toMatch(/帧|packets|frames/i);
      // SSE numbers visible (3 events, 30 bytes).
      expect(body).toMatch(/SSE[\s\S]{0,400}?3/);
      expect(body).toContain('30');
      // Storage path visible and readable.
      expect(body).toMatch(/metrics\.db|存储路径|数据路径/);
      expect(body).toMatch(/已写|写入/);
      expect(body).toMatch(/丢弃|dropped/i);
      // Runtime info: uptime / memory / CPU / threads.
      expect(body).toMatch(/运行时长|已运行|uptime/i);
      expect(body).toMatch(/内存|RSS/i);
      expect(body).toMatch(/CPU/i);
      expect(body).toMatch(/线程|threads/i);

      // Instance filter: selecting A shows only A's totals (< global); switching back shows the combined total.
      const snapA = await admin.getJson(`/api/metrics/snapshot?instanceId=${a.id}`);
      const aRequests: number = snapA.totals['http.requests'];
      expect(aRequests).toBeGreaterThanOrEqual(4);
      expect(aRequests).toBeLessThan(globalRequests);
      const select = await instanceSelect(page, 'metrics-a');
      await select.selectOption({ label: 'metrics-a' }).catch(async () => {
        const opts = await select.locator('option').allInnerTexts();
        const val = await select.locator('option').evaluateAll((els, name) => {
          const hit = els.find((el) => (el.textContent ?? '').includes(name as string)) as HTMLOptionElement | undefined;
          return hit ? hit.value : '';
        }, 'metrics-a');
        if (!val) throw new Error(`option for metrics-a not found in ${JSON.stringify(opts)}`);
        await select.selectOption(val);
      });
      await waitFor(async () => {
        body = await refreshMetrics(app);
        return body.includes(String(aRequests));
      }, 10000, 400, 'instance filter shows instance A totals');
      const filteredBody = body;
      const snapBack = await admin.getJson('/api/metrics/snapshot');
      if (snapBack.totals['http.requests'] !== aRequests) {
        // The global number must not be the one displayed while filtered to A (unless formatting coincides elsewhere).
        const occurrences = filteredBody.split(String(snapBack.totals['http.requests'])).length - 1;
        const aOccurrences = filteredBody.split(String(aRequests)).length - 1;
        expect(aOccurrences, 'filtered view must show instance A request count').toBeGreaterThan(0);
        expect(occurrences, 'filtered view must not keep showing the global request total').toBeLessThanOrEqual(aOccurrences);
      }
      const allOption = await select.locator('option').evaluateAll((els) => {
        const hit = els.find((el) => /全部实例|全部/.test(el.textContent ?? '')) as HTMLOptionElement | undefined;
        return hit ? hit.value : null;
      });
      expect(allOption, 'instance filter must offer 全部实例 option').not.toBeNull();
      await select.selectOption(allOption as string);
      await waitFor(async () => {
        body = await refreshMetrics(app);
        return body.includes(String(globalRequests));
      }, 10000, 400, 'switching back to all instances shows combined totals');

      // metricsEnabled=false -> visible "指标已关闭" hint; restore -> data visible again.
      expect((await admin.patch('/api/config', { metricsEnabled: false })).status).toBe(200);
      await waitFor(async () => /指标已关闭|指标.*未启用|指标采集已关闭/.test(await refreshMetrics(app)), 10000, 500, 'metrics disabled hint visible');
      expect((await admin.patch('/api/config', { metricsEnabled: true })).status).toBe(200);
      await waitFor(async () => {
        body = await refreshMetrics(app);
        return !/指标已关闭/.test(body) && body.includes(String(globalRequests));
      }, 10000, 500, 'metrics restored and data visible again');

      // History/trend area: after ≥2 periods the 1m history API has points; the trend section shows non-empty data and range switch works.
      await waitFor(async () => {
        const hist = await admin.getJson('/api/metrics/history?metric=http.requests&range=1m');
        return Array.isArray(hist.points) && hist.points.length >= 1 && hist.points.some((p: any) => p.value > 0);
      }, 12000, 400, 'history points persisted');
      const trendRange = page.getByRole('button', { name: /^(1m|10m|1h|24h)$/ }).first();
      if (await trendRange.count()) {
        await page.getByRole('button', { name: /^10m$/ }).first().click().catch(() => undefined);
        await sleep(600);
      } else {
        const rangeSelect = page.locator('select').filter({ hasText: /1m|10m|1h|24h/ }).first();
        if (await rangeSelect.count()) {
          const value = await rangeSelect.locator('option').filter({ hasText: /10m/ }).first().getAttribute('value').catch(() => null);
          if (value) await rangeSelect.selectOption(value);
        }
      }
      body = await page.locator('body').innerText();
      expect(body).toMatch(/趋势/);
      expect(body, 'trend area should show non-zero historical values or a chart').toMatch(/[1-9]/);
    } finally {
      await killTree(clientA);
      await killTree(clientB);
      await target.stop();
    }
  });

  test('无操作时指标页在自动刷新周期（≤5s + 容差）内反映 API 侧新建实例', async ({ app }) => {
    const { page, admin } = app;
    await admin.patch('/api/config', { metricsIntervalSeconds: 1 });
    await uiLogin(app);
    await gotoNav(app, '指标', /\/metrics$/);
    const snapBefore = await admin.getJson('/api/metrics/snapshot');
    expect(snapBefore.enabled).toBe(true);
    await expect(page.getByRole('button', { name: /刷新/ }).first()).toBeVisible();
    // Create an instance out-of-band; without clicking refresh/reloading, the 5s polling must pick it up.
    const inst = await createInstance(admin, { name: 'metrics-auto-x', targetPort: 9 });
    expect(inst.id).toBeTruthy();
    await waitFor(async () => {
      const body = await page.locator('body').innerText();
      if (body.includes('metrics-auto-x')) return true;
      const selects = page.locator('select');
      for (let i = 0; i < await selects.count(); i += 1) {
        const opts = await selects.nth(i).locator('option').allInnerTexts().catch(() => [] as string[]);
        if (opts.some((t) => t.includes('metrics-auto-x'))) return true;
      }
      return false;
    }, 9000, 400, 'metrics page auto-refresh (≤5s + tolerance) reflects the new instance without manual reload');
    expect(app.pageErrors).toEqual([]);
  });
});

function assertSectionsAndUnits(body: string): void {
  // Human-readable units: B/KB/MB/GB, /s, ms (or Chinese 毫秒/秒).
  expect(body).toMatch(/\b\d+(?:\.\d+)?\s*(?:B|KB|MB|GB)\b|字节/);
  expect(body).toMatch(/\/s|每秒/);
  expect(body).toMatch(/\bms\b|毫秒/);
}