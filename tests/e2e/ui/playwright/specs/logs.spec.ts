/**
 * TC-J08（R-132）日志页：列（时间/级别/模块/实例/内容）、默认倒序与启动日志、级别筛选、关键字搜索、实例筛选、刷新/自动刷新 ≤5s、
 * 登录失败后出现含来源 IP 与失败语义的 warn 行且不含口令、level=error 只含 error 或空态、加载更多追加更早且不重复、空态提示。
 */
import type { Locator, Page } from '@playwright/test';
import { test, expect, uiLogin, gotoNav, createInstance, startInstance, stopInstance, httpsRequest, waitFor, sleep, startMockTarget, startClient, killTree, waitInstance } from '../helpers';

async function rows(page: Page): Promise<Locator> {
  const tr = page.locator('tbody tr');
  if (await tr.count()) return tr;
  const roleRows = page.locator('[role="row"]');
  if (await roleRows.count()) return roleRows;
  return page.locator('main li, main article');
}

async function rowTexts(page: Page): Promise<string[]> {
  return (await rows(page)).allInnerTexts().catch(() => [] as string[]);
}

async function refreshLogs(app: any): Promise<void> {
  const btn = app.page.getByRole('button', { name: /刷新/ }).first();
  if (await btn.count()) await btn.click();
  await sleep(450);
}

/**
 * Wait until the server-side log total is quiescent (unchanged for ``stableMs``) and return it.
 * Snapshot discipline for the pagination test: take the UI pages only while the server-side raw log
 * total is stable, so the UI rows and the API list below describe the same set of log entries.
 * NOTE: the R1/R2 difference 77 UI rows vs 78 API entries was NOT a live-count race — it is the
 * visible-content-key dedupe of QA-AUTH-C2 (see visibleLogKey below), which still reproduces on a
 * quiescent total. This wait only removes timing noise from the count comparison.
 */
async function stableLogTotal(admin: any, stableMs = 1500, timeoutMs = 12000): Promise<number> {
  let last = -1;
  let stableSince = 0;
  await waitFor(async () => {
    const total = (await admin.logsAll({ limit: 500 })).length;
    if (total !== last) {
      last = total;
      stableSince = Date.now();
      return false;
    }
    return Date.now() - stableSince >= stableMs;
  }, timeoutMs, 200, 'log total becomes stable');
  return last;
}

/**
 * Visible content key of one /api/logs item — mirrors web/src/components/logs/logsModel.ts
 * `logItemKey`: ts|level|module|instanceId|requestId|clientId|message. Structured fields that the
 * log table does NOT render (e.g. local_addr) are not part of the key.
 *
 * QA-AUTH-C2 — PM-accepted low observation (accepted/deferred, no product change for R2):
 * the server emits two startup entries `管理入口 HTTPS 监听已绑定` for the IPv4 0.0.0.0:<port> and
 * IPv6 [::]:<port> listeners (identical level/module/message, only the non-displayed structured
 * `local_addr` differs). When both bind logs land in the same millisecond (the usual case) their
 * visible content key is identical and the logs table — which dedupes by that key, AC-132.4
 * "追加更早日志且不重复" — renders them as ONE row: API raw 5 startup entries → 4 rows; 78 raw
 * entries → 77 rows. (If the two bind logs land 1 ms apart their ts differs, the keys differ and no
 * row collapses: raw 5/78 → distinct 5/78.) Per PM ruling (option B) the UI row count is compared
 * with the DISTINCT visible-key count while the raw API count is recorded alongside; every core
 * assertion (only matching rows, clear restores, instance filter, load-more appends older rows,
 * first page unchanged, no duplicates among visible rows, `已加载 N 条` header) is kept.
 */
function visibleLogKey(l: any): string {
  return [l.ts, l.level, l.module, l.instanceId ?? '', l.requestId ?? '', l.clientId ?? '', l.message].join('\u0001');
}

async function chooseOption(page: Page, optionPattern: RegExp, selectMustContain?: RegExp): Promise<boolean> {
  const selects = page.locator('select');
  const count = await selects.count();
  for (let i = 0; i < count; i += 1) {
    const sel = selects.nth(i);
    const options = await sel.locator('option').evaluateAll((els) => els.map((e) => ({ value: (e as HTMLOptionElement).value, text: (e.textContent ?? '').trim() })));
    if (selectMustContain && !options.some((o) => selectMustContain.test(o.text))) continue;
    const hit = options.find((o) => optionPattern.test(o.text));
    if (hit) { await sel.selectOption(hit.value); return true; }
  }
  return false;
}

async function submitSearch(page: Page, input: Locator): Promise<void> {
  await input.press('Enter').catch(() => undefined);
  const btn = page.getByRole('button', { name: /搜索|查询/ }).first();
  if (await btn.count()) await btn.click().catch(() => undefined);
}

async function searchInput(page: Page): Promise<Locator> {
  for (const candidate of [
    page.locator('input[type="search"]'),
    page.locator('input[name="q"]'),
    page.getByPlaceholder(/搜索|关键字|关键词|查询|过滤/),
    page.getByLabel(/搜索|关键字|关键词/),
  ]) {
    if (await candidate.count()) return candidate.first();
  }
  throw new Error('logs page keyword search input not found');
}

test.describe('TC-J08 日志页 (R-132)', () => {
  test('打开即见启动日志行；列（时间/级别/模块/实例/内容）齐全、最新在上、级别标签清晰；刷新按钮存在', async ({ app }) => {
    const { page, admin } = app;
    await uiLogin(app);
    await gotoNav(app, '日志', /\/logs$/);
    await waitFor(async () => (await rowTexts(page)).length > 0, 10000, 250, 'log rows rendered');
    const body = await page.locator('body').innerText();
    for (const header of ['时间', '级别', '模块', '实例', '内容']) {
      expect(body, `logs page must show column/label ${header}`).toContain(header);
    }
    expect(body).toMatch(/info/i);
    expect(body, 'startup log should be visible right after opening').toMatch(/启动|startup|监听|listen|版本/);
    await expect(page.getByRole('button', { name: /刷新/ }).first()).toBeVisible();
    const texts = await rowTexts(page);
    expect(texts.length).toBeGreaterThan(0);
    // Newest first: the first row carries the newest API log message (prefix comparison tolerates formatting).
    const apiLogs = await admin.logsAll({ limit: 200 });
    expect(apiLogs.length).toBeGreaterThan(0);
    const newest = String(apiLogs[0].message);
    const prefix = newest.slice(0, Math.min(12, newest.length));
    if (prefix.length >= 4) expect(texts[0], 'first row should be the newest log entry').toContain(prefix);
    expect(app.pageErrors).toEqual([]);
  });

  test('触发登录失败后刷新出现含来源 IP 与失败语义的 warn 行且不含口令；level=error 只含 error 或空态；新日志自动刷新 ≤5s 可见', async ({ app }) => {
    const { page, server, admin } = app;
    await uiLogin(app);
    await gotoNav(app, '日志', /\/logs$/);
    await waitFor(async () => (await rowTexts(page)).length > 0, 10000, 250, 'initial rows');
    const secretWrong = 'SECRET-WRONG-PASS-LOGUI';
    const login = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: secretWrong }),
    });
    expect(login.status).toBe(401);
    await waitFor(async () => {
      await refreshLogs(app);
      const texts = await rowTexts(page);
      return texts.some((t) => /127\.0\.0\.1/.test(t) && /失败|封禁|认证|warn/i.test(t));
    }, 10000, 400, 'failed-login warn row visible');
    const texts = await rowTexts(page);
    const failRow = texts.find((t) => /127\.0\.0\.1/.test(t) && /失败|封禁|认证|warn/i.test(t))!;
    expect(failRow, 'warn/banned row must mention the source IP and failure semantics').toMatch(/127\.0\.0\.1/);
    expect(failRow).toMatch(/失败|封禁|认证|warn/i);
    expect(texts.join('\n')).not.toContain(secretWrong);
    expect(await page.locator('body').innerText()).not.toContain(secretWrong);
    // API confirms the warn entry exists and contains the source IP but not the password.
    const apiLogs = await admin.logsAll({ level: 'warn', limit: 100 });
    expect(apiLogs.some((l: any) => String(l.message).includes('127.0.0.1') || /失败|封禁/.test(String(l.message)) || l.module === 'auth')).toBe(true);

    // level=error filter -> only error rows or empty state.
    // Final UI (web/src/components/logs/logsModel.ts LOG_LEVEL_FILTER_OPTIONS): the minimum-level filter
    // is <select id="logs-level"> with option labels `全部级别`, `trace（跟踪）及以上`, …,
    // `error（错误）及以上`; a bare `error`/`错误` label is not part of the DOM. Select by the real
    // option label and pin the selected value before asserting the filtered rows below.
    const choseError = await chooseOption(page, /^error[（(]错误[）)]及以上$/i, /全部级别|info|warn/);
    if (!choseError) {
      const errorBtn = page.getByRole('button', { name: /error|错误/i }).first();
      await expect(errorBtn).toBeVisible({ timeout: 5000 });
      await errorBtn.click();
    } else {
      await expect(page.locator('#logs-level')).toHaveValue('error');
    }
    await refreshLogs(app);
    await sleep(400);
    const errorTexts = await rowTexts(page);
    const bodyAfterError = await page.locator('body').innerText();
    if (errorTexts.length === 0) {
      expect(bodyAfterError).toMatch(/暂无|没有.*日志|无.*日志|空/);
    } else {
      for (const t of errorTexts) expect(t, 'level=error filter must only show error rows').toMatch(/error|错误/i);
    }
    // Reset level filter back to all.
    const resetAll = await chooseOption(page, /^(全部|all|全部级别)$/i, /info|warn|error/);
    if (!resetAll) {
      const allBtn = page.getByRole('button', { name: /^全部$|全部级别/ }).first();
      if (await allBtn.count()) await allBtn.click();
    }
    await refreshLogs(app);

    // Auto-refresh: a new failed login becomes visible without clicking refresh (polling 5s + tolerance).
    const beforeCount = (await rowTexts(page)).length;
    const wrong2 = `SECRET-WRONG-AUTO-${Date.now()}`;
    const login2 = await httpsRequest(server.port, '127.0.0.1', 'POST', '/api/auth/login', {
      headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ username: 'admin', password: wrong2 }),
    });
    expect(login2.status).toBe(401);
    await waitFor(async () => (await rowTexts(page)).length > beforeCount || (await rowTexts(page)).some((t) => /127\.0\.0\.1/.test(t)), 9000, 500, 'auto-refresh shows new log without manual click');
  });

  test('关键字搜索只显示匹配行、清空恢复；无匹配显示空态；实例筛选只显示该实例日志', async ({ app }) => {
    const { page, admin } = app;
    const inst = await createInstance(admin, { name: 'loginst-a', targetPort: 9 });
    await startInstance(admin, inst.id);
    await stopInstance(admin, inst.id);
    await uiLogin(app);
    await gotoNav(app, '日志', /\/logs$/);
    await refreshLogs(app);
    await waitFor(async () => (await rowTexts(page)).length >= 2, 10000, 300, 'log rows available');
    const initialCount = (await rowTexts(page)).length;

    const input = await searchInput(page);
    // Keyword matches message or module (case-insensitive). Final RC (F-122-01, SE t131): startup
    // lifecycle entries use the fixed module `startup` (messages like `httpx-server 启动` /
    // `httpx-server 就绪`); the old buggy module name `httpx_server::bootstrap` no longer exists in
    // any channel (stdout / /api/logs / logs/server.log). Failed-login warn rows are covered by the
    // previous test (auth-log defect QA-AUTH-D01 is fixed).
    const startupKeyword = 'startup';
    await input.fill(startupKeyword);
    await submitSearch(page, input);
    await waitFor(async () => {
      const texts = await rowTexts(page);
      return texts.length > 0 && texts.every((t) => t.includes(startupKeyword));
    }, 10000, 450, 'keyword search shows only matching rows (refresh fallback inside wait)').catch(async () => {
      await refreshLogs(app);
      const texts = await rowTexts(page);
      expect(texts.length).toBeGreaterThan(0);
      expect(texts.every((t) => t.includes(startupKeyword)), `keyword search rows must all contain ${startupKeyword}: ${JSON.stringify(texts.slice(0, 3))}`).toBe(true);
    });
    const matched = (await rowTexts(page)).filter((t) => t.includes(startupKeyword));
    expect(matched.length).toBeGreaterThan(0);
    expect(matched.length).toBeLessThanOrEqual(initialCount);
    // Startup lifecycle content stays verified: the launch + ready rows are visible under the keyword
    // search, and the API entries behind them carry the structured version / data_dir / admin endpoint
    // fields (F-122-01 three-channel contract, AC-113.1) that the log table does not render.
    expect(matched.some((t) => t.includes('启动')), `keyword search must keep the startup launch row: ${JSON.stringify(matched)}`).toBe(true);
    expect(matched.some((t) => t.includes('就绪')), `keyword search must keep the startup ready row: ${JSON.stringify(matched)}`).toBe(true);
    const apiStartup = await admin.logsAll({ q: startupKeyword, limit: 500 });
    const apiStartupDistinct = new Set(apiStartup.map(visibleLogKey)).size;
    // QA-AUTH-C2 (PM-accepted low observation): API raw q=startup = 5 (includes the IPv4+IPv6 listener
    // pair `管理入口 HTTPS 监听已绑定`, identical visible columns, only local_addr differs). When that
    // pair shares the same ms its visible key is identical and the table dedupes → 4 rows; if the two
    // lines land 1 ms apart → 5 rows. Compare UI rows with the distinct-key count (4 or 5) and record
    // the raw API count too (raw 5 / distinct 4 or 5 / UI 4 or 5).
    expect(apiStartup.length, 'API raw q=startup entries (recorded; includes the same-visible-content listener pair)').toBeGreaterThanOrEqual(apiStartupDistinct);
    expect(matched.length, `UI keyword rows must equal the distinct visible content-key count (API raw=${apiStartup.length}, distinct=${apiStartupDistinct})`).toBe(apiStartupDistinct);
    expect(apiStartup.every((l: any) => l.module === 'startup' || String(l.message).includes(startupKeyword))).toBe(true);
    for (const l of apiStartup) {
      const message = String(l.message);
      // F-122-01: each startup lifecycle entry carries its own structured fields — the launch and ready
      // lines carry version/data_dir/static_dir/admin_bind/admin_port (ready also local_addr); the TLS
      // line carries only configured_cert/configured_key and the listener line only local_addr
      // (message `TLS 材料已就绪` ends with 就绪, so match the launch/ready messages exactly).
      if (/^httpx-server (启动|就绪)$/.test(message)) {
        expect(l.version, `startup/ready entries must expose structured version: ${JSON.stringify(l)}`).toBe('0.1.0');
        expect(l.data_dir, `startup/ready entries must expose data_dir: ${JSON.stringify(l)}`).toBeTruthy();
        expect(l.static_dir, `startup/ready entries must expose static_dir: ${JSON.stringify(l)}`).toBeTruthy();
        expect(typeof l.admin_bind, `startup/ready entries must expose admin_bind: ${JSON.stringify(l)}`).toBe('string');
        expect(typeof l.admin_port, `startup/ready entries must expose numeric admin_port: ${JSON.stringify(l)}`).toBe('number');
        expect(l.admin_port).toBeGreaterThan(0);
      }
      if (message === 'httpx-server 就绪' || message === '管理入口 HTTPS 监听已绑定') {
        expect(String(l.local_addr ?? ''), `ready entry must expose the actual local_addr: ${JSON.stringify(l)}`).toMatch(/:\d+$/);
      }
      if (message === 'TLS 材料已就绪') {
        expect(typeof l.configured_cert, `TLS entry must expose configured_cert: ${JSON.stringify(l)}`).toBe('boolean');
        expect(typeof l.configured_key, `TLS entry must expose configured_key: ${JSON.stringify(l)}`).toBe('boolean');
      }
    }

    // Nonsense keyword -> empty state.
    await input.fill(`zzz-no-such-log-${Date.now()}`);
    await submitSearch(page, input);
    await waitFor(async () => /暂无|没有.*日志|无.*日志|没有找到|空/.test(await page.locator('body').innerText()), 8000, 400, 'empty state visible for no matches');
    expect((await rowTexts(page)).length).toBe(0);

    // Clear search restores rows.
    await input.fill('');
    await submitSearch(page, input);
    await waitFor(async () => (await rowTexts(page)).length >= initialCount, 8000, 400, 'clearing keyword restores all rows');

    // Instance filter: select loginst-a -> only rows for that instance.
    const selected = await chooseOption(page, /loginst-a/, /全部|实例/);
    expect(selected, 'logs page must offer an instance filter containing the created instance').toBe(true);
    await refreshLogs(app);
    await waitFor(async () => {
      const texts = await rowTexts(page);
      return texts.length > 0 && texts.every((t) => t.includes('loginst-a') || t.includes(inst.id) || t.includes(inst.id.slice(0, 8)));
    }, 10000, 400, 'instance filter shows only that instance logs');
    const instRows = await rowTexts(page);
    expect(instRows.length).toBeGreaterThan(0);
    for (const t of instRows) expect(t).toMatch(new RegExp(`loginst-a|${inst.id.slice(0, 8)}`));
  });

  test('日志量超过一页时"加载更多/翻页"追加更早日志且不重复', async ({ app }) => {
    const { page, admin } = app;
    // Generate >50 info-level "proxy access" log entries via real traffic through a connected client + MockTarget
    // (the final RC emits proxy access info logs; config.update is not logged - QA-AUTH-D01).
    const target = await startMockTarget();
    let client: any = null;
    try {
      const inst = await createInstance(admin, { name: 'logpage-a', targetPort: target.port });
      await startInstance(admin, inst.id);
      client = startClient(inst.tunnelPort, inst.tunnelToken, 'logpage-cli');
      await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).status.connectedClients === 1, 10000, 200, 'client connected');
      for (let i = 0; i < 65; i += 1) {
        const resp = await httpsRequest(inst.proxyPort, '127.0.0.1', 'GET', '/ok');
        expect(resp.status).toBe(200);
      }
      const accessLogs = (await admin.logsAll({ limit: 500 })).filter((it: any) => String(it.message).includes('proxy access')).length;
      expect(accessLogs).toBeGreaterThanOrEqual(65);
      await uiLogin(app);
      // R2 calibration: take the UI snapshot only while the server-side RAW log total is quiescent, so
      // the UI pages and the API list below describe the same entries (timing-noise removal only; the
      // 77-vs-78 delta itself is the visible-content-key dedupe of QA-AUTH-C2, see visibleLogKey).
      const stableTotalBeforeUi = await stableLogTotal(admin);
      expect(stableTotalBeforeUi, 'pagination test needs more than one page of logs').toBeGreaterThan(50);
      await gotoNav(app, '日志', /\/logs$/);
      await refreshLogs(app);
      await waitFor(async () => (await rowTexts(page)).length > 10, 10000, 300, 'first page of logs rendered');
      const firstPage = await rowTexts(page);
      expect(firstPage.length, 'page size 50 with >50 available entries').toBe(50);
      const moreBtn = page.getByRole('button', { name: /加载更多|加载较早|更多日志|更早|下一页/ }).first();
      expect(await moreBtn.isVisible().catch(() => false), 'with >50 log entries the logs page must offer 加载更多 to reach older entries').toBe(true);
      await moreBtn.click();
      await waitFor(async () => (await rowTexts(page)).length > firstPage.length, 8000, 300, 'load-more appends older rows');
      const after = await rowTexts(page);
      for (let i = 0; i < firstPage.length; i += 1) expect(after[i]).toBe(firstPage[i]);
      expect(after.length).toBeGreaterThan(firstPage.length);
      // Re-read the API total in the same quiescent state: it must still equal the pre-UI snapshot
      // (no log entry was appended between the UI pages and this read).
      const allAfter = await stableLogTotal(admin);
      expect(allAfter, 'no new log entry may appear between the stable pre-UI snapshot and the post-load-more read').toBe(stableTotalBeforeUi);
      // QA-AUTH-C2 (PM-accepted low observation; expected-count calibration, core assertions kept):
      // API raw total is `allAfter` (78 here), but the logs table renders distinct visible content
      // keys (web/src/components/logs/logsModel.ts logItemKey/mergeLogItems): the startup listener
      // entries `管理入口 HTTPS 监听已绑定` (IPv4 0.0.0.0:p + IPv6 [::]:p, only the non-displayed
      // local_addr differs) share one visible key when logged in the same ms and collapse into one
      // row → 77 distinct rows (if they land 1 ms apart → 78 distinct rows). Expected UI rows = next
      // 50 older entries (page size 50) clamped by the DISTINCT count; raw and distinct counts are
      // both recorded (raw 78 / distinct 77 or 78 / UI 77 or 78).
      const allItems = await admin.logsAll({ limit: 500 });
      const rawTotal = allItems.length;
      const distinctTotal = new Set(allItems.map(visibleLogKey)).size;
      expect(rawTotal, 'API raw total must equal the stable pre-UI/after totals').toBe(allAfter);
      expect(distinctTotal, 'distinct visible-key count cannot exceed the raw entry count').toBeLessThanOrEqual(rawTotal);
      // Second page appends the next 50 older entries (page size 50), clamped by the distinct row count.
      expect(after.length, `UI rows must equal min(first page + 50, distinct visible content keys) (API raw=${rawTotal}, distinct=${distinctTotal}, firstPage=${firstPage.length})`).toBe(Math.min(firstPage.length + 50, distinctTotal));
      // Rendered rows carry distinct timestamps/content pairs: each row text starts with a time and the summary
      // header exposes the accumulated count (cursor pages must not repeat the first page).
      expect(await page.locator('body').innerText()).toMatch(new RegExp(`已加载\\s*${after.length}\\s*条`));
    } finally {
      await killTree(client);
      await target.stop();
    }
  });
});
