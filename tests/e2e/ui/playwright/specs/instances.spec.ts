/**
 * TC-J05（R-128）实例管理页、TC-J06（R-129）令牌面板、TC-F03（R-88）实例全字段前端可管、TC-F08（R-93）白名单文本域。
 * 所有被验收的交互经 UI 完成；API 仅用于布置数据与核对结果（helpers 中的 ::1 管理会话不受 127.0.0.1 登录行为影响）。
 */
import * as net from 'node:net';
import type { Locator, Page } from '@playwright/test';
import {
  test, expect, uiLogin, gotoNav, createInstance, startInstance, stopInstance, startClient, killTree, waitFor, waitExit,
  waitInstance, httpsRequest, freePort, randomTokenUrlSafe, sleep,
} from '../helpers';

const FIELD_PATTERNS: Record<string, RegExp> = {
  name: /名称|实例名|名字|name/i,
  proxyPort: /代理端口|proxyPort/i,
  tunnelPort: /隧道端口|tunnelPort/i,
  targetScheme: /目标协议|协议|targetScheme|scheme/i,
  targetHost: /目标主机|目标地址|targetHost|目标 Host/i,
  targetPort: /目标端口|targetPort/i,
  ipWhitelist: /白名单|ipWhitelist/i,
  compressionLevel: /压缩级别|压缩等级|compressionLevel/i,
  tunnelToken: /隧道令牌|访问令牌|令牌|tunnelToken/i,
  maxRequestBodyBytes: /最大请求体|请求体上限|maxRequestBodyBytes/i,
  maxConcurrentRequests: /最大并发|并发上限|maxConcurrentRequests/i,
  heartbeatIntervalSeconds: /心跳间隔|心跳|heartbeat/i,
  targetConnectTimeoutMs: /目标连接超时|连接超时|targetConnectTimeoutMs/i,
  targetResponseHeaderTimeoutMs: /目标响应头超时|响应头超时|targetResponseHeaderTimeoutMs/i,
  targetTlsInsecure: /目标\s*TLS\s*不校验|跳过目标.*证书|不校验证书|targetTlsInsecure/i,
};
const ALL_FIELDS = Object.keys(FIELD_PATTERNS);

async function fieldControl(container: Locator, field: string): Promise<Locator> {
  for (const candidate of [
    container.locator(`[name="${field}"]`),
    container.locator(`#${field}`),
    container.getByLabel(FIELD_PATTERNS[field]!),
    container.getByPlaceholder(FIELD_PATTERNS[field]!),
  ]) {
    if (await candidate.count()) return candidate.first();
  }
  throw new Error(`no visible form control found for instance field ${field}`);
}

async function setField(control: Locator, value: string | boolean): Promise<void> {
  const tag = (await control.evaluate((el) => el.tagName.toLowerCase())) ?? '';
  const type = (await control.getAttribute('type')) ?? '';
  if (type === 'checkbox') {
    if (value) await control.check(); else await control.uncheck();
    return;
  }
  if (tag === 'select') {
    try { await control.selectOption(String(value)); } catch { await control.selectOption({ label: new RegExp(String(value), 'i') } as any); }
    return;
  }
  await control.fill(String(value));
}

async function openCreateForm(page: Page): Promise<Locator> {
  await page.getByRole('button', { name: /新建实例|创建实例|新建/ }).first().click();
  const dialog = page.locator('[role="dialog"], dialog, form').filter({ hasText: /代理端口|隧道端口/ }).first();
  await expect(dialog).toBeVisible({ timeout: 8000 });
  return dialog;
}

async function openEditForm(page: Page, name: string): Promise<Locator> {
  const row = page.locator('tr').filter({ hasText: name }).first();
  const btn = (await row.count()) ? row.getByRole('button', { name: /编辑/ }).first() : page.getByRole('button', { name: /编辑/ }).first();
  await btn.click();
  const dialog = page.locator('[role="dialog"], dialog, form').filter({ hasText: /代理端口|隧道端口/ }).first();
  await expect(dialog).toBeVisible({ timeout: 8000 });
  return dialog;
}

async function tableCell(page: Page, rowName: string, header: RegExp): Promise<string | null> {
  const headers = await page.locator('thead th').allInnerTexts().catch(() => [] as string[]);
  const idx = headers.findIndex((h) => header.test(h));
  if (idx < 0) return null;
  const row = page.locator('tbody tr').filter({ hasText: rowName }).first();
  const cells = await row.locator('td').allInnerTexts().catch(() => [] as string[]);
  return cells[idx] ?? null;
}

async function waitTcp(port: number, open: boolean, timeoutMs = 8000): Promise<void> {
  await waitFor(async () => {
    const ok = await new Promise<boolean>((resolve) => {
      const sock = net.connect({ host: '127.0.0.1', port }, () => { sock.destroy(); resolve(true); });
      sock.on('error', () => resolve(false));
      setTimeout(() => { sock.destroy(); resolve(false); }, 400);
    });
    return ok === open;
  }, timeoutMs, 200, `port ${port} ${open ? 'open' : 'closed'}`);
}

async function refreshPage(app: any): Promise<void> {
  const btn = app.page.getByRole('button', { name: /刷新/ }).first();
  if (await btn.count()) await btn.click();
  await sleep(350);
}

test.describe('TC-J05 / TC-J06 / TC-F03 / TC-F08 实例管理页与令牌面板 (R-128, R-129, R-88, R-93)', () => {
  test('表格列齐全；新建表单含 15 个中文字段与默认值；填写全部字段提交→表格/刷新/API 一致；白名单文本域规范化', async ({ app }) => {
    const { page, admin } = app;
    // The table (with its column headers) is rendered once at least one instance exists; a fresh server shows
    // the friendly empty state instead. Seed one stopped anchor instance through the API.
    const anchor = await createInstance(admin, { name: 'anchor-a', targetPort: 9 });
    expect(anchor.id).toBeTruthy();
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    // Wait for the page to load its table before reading headers (URL change alone can precede data render).
    await expect(page.getByRole('button', { name: /新建实例|创建实例|新建/ }).first()).toBeVisible({ timeout: 10000 });
    await waitFor(async () => (await page.locator('thead th').count()) > 0 || /名称[\s\S]{0,80}代理端口/.test(await page.locator('body').innerText()),
      10000, 200, 'instances table headers rendered');
    const tableText = (await page.locator('table').count()) ? await page.locator('table').first().innerText() : await page.locator('body').innerText();
    for (const header of ['名称', '代理端口', '隧道端口', '目标', '状态', '在线客户端', '操作']) {
      expect(tableText, `instances table must show column ${header}`).toContain(header);
    }
    expect(tableText).toMatch(/ID|实例\s*ID/);

    const dialog = await openCreateForm(page);
    const dialogText = await dialog.innerText();
    for (const field of ALL_FIELDS) {
      const control = await fieldControl(dialog, field);
      await expect(control, `field ${field} control must be visible`).toBeVisible();
      const byLabel = await (dialog.getByLabel(FIELD_PATTERNS[field]!).count());
      if (!byLabel) {
        expect(dialogText, `field ${field} must have a visible Chinese label`).toMatch(FIELD_PATTERNS[field]!);
      }
    }
    // Defaults prefilled for optional fields.
    const defaultExpectations: Array<[string, string]> = [
      ['compressionLevel', '12'], ['maxRequestBodyBytes', '67108864'], ['maxConcurrentRequests', '1024'],
      ['heartbeatIntervalSeconds', '30'], ['targetConnectTimeoutMs', '10000'], ['targetResponseHeaderTimeoutMs', '60000'],
    ];
    for (const [field, expected] of defaultExpectations) {
      const control = await fieldControl(dialog, field);
      expect(await control.inputValue(), `${field} should be prefilled with its default ${expected}`).toBe(expected);
    }

    const proxyPort = await freePort();
    const tunnelPort = await freePort();
    const customToken = randomTokenUrlSafe();
    const values: Record<string, string | boolean> = {
      name: 'allfields-a', proxyPort: String(proxyPort), tunnelPort: String(tunnelPort), targetScheme: 'https',
      targetHost: '127.0.0.1', targetPort: '9', ipWhitelist: '127.0.0.1\n# 本地注释\n10.0.0.0/8',
      compressionLevel: '18', tunnelToken: customToken, maxRequestBodyBytes: '1048576', maxConcurrentRequests: '128',
      heartbeatIntervalSeconds: '15', targetConnectTimeoutMs: '3000', targetResponseHeaderTimeoutMs: '9000', targetTlsInsecure: true,
    };
    for (const field of ALL_FIELDS) {
      await setField(await fieldControl(dialog, field), values[field]!);
    }
    await dialog.getByRole('button', { name: /创建|保存|确定|提交/ }).first().click();
    await expect(page.getByText('allfields-a').first()).toBeVisible({ timeout: 10000 });
    await expect(dialog).toBeHidden({ timeout: 8000 }).catch(() => undefined);

    await page.reload();
    await expect(page.getByText('allfields-a').first()).toBeVisible({ timeout: 10000 });
    const rowText = await page.locator('tr').filter({ hasText: 'allfields-a' }).first().innerText().catch(async () => page.locator('body').innerText());
    expect(rowText).toContain('allfields-a');
    expect(rowText).toContain(String(proxyPort));
    expect(rowText).toContain(String(tunnelPort));
    expect(rowText).toContain('https://127.0.0.1:9');
    expect(rowText).toMatch(/已停止/);

    const list = await admin.getJson('/api/instances');
    const inst = list.items.find((i: any) => i.name === 'allfields-a');
    expect(inst, 'instance created via UI must be returned by the API').toBeTruthy();
    expect(inst.proxyPort).toBe(proxyPort);
    expect(inst.tunnelPort).toBe(tunnelPort);
    expect(inst.targetScheme).toBe('https');
    expect(inst.targetHost).toBe('127.0.0.1');
    expect(inst.targetPort).toBe(9);
    expect(inst.ipWhitelist).toEqual(['127.0.0.1', '10.0.0.0/8']); // textarea lines: comments/blanks dropped, order kept
    expect(inst.compressionLevel).toBe(18);
    expect(inst.tunnelToken).toBe(customToken);
    expect(inst.maxRequestBodyBytes).toBe(1048576);
    expect(inst.maxConcurrentRequests).toBe(128);
    expect(inst.heartbeatIntervalSeconds).toBe(15);
    expect(inst.targetConnectTimeoutMs).toBe(3000);
    expect(inst.targetResponseHeaderTimeoutMs).toBe(9000);
    expect(inst.targetTlsInsecure).toBe(true);
  });

  test('端口冲突显示中文错误且不新增；非法端口/CIDR/压缩级别显示字段级错误、表单不关闭、其他输入保留', async ({ app }) => {
    const { page, admin } = app;
    const taken = await createInstance(admin, { name: 'taken-a', targetPort: 9 });
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    await expect(page.getByText('taken-a').first()).toBeVisible({ timeout: 10000 });

    // Conflict on proxyPort.
    let dialog = await openCreateForm(page);
    await setField(await fieldControl(dialog, 'name'), 'conflict-a');
    await setField(await fieldControl(dialog, 'proxyPort'), String(taken.proxyPort));
    await setField(await fieldControl(dialog, 'tunnelPort'), String(await freePort()));
    await setField(await fieldControl(dialog, 'targetHost'), '127.0.0.1');
    await setField(await fieldControl(dialog, 'targetPort'), '9');
    await dialog.getByRole('button', { name: /创建|保存|确定|提交/ }).first().click();
    await expect(page.getByText(/端口冲突|PORT_CONFLICT|已被占用|端口.*占用/).first()).toBeVisible({ timeout: 8000 });
    let list = await admin.getJson('/api/instances');
    expect(list.items.length, 'conflicting create must not add an instance').toBe(1);
    expect(await page.getByText('conflict-a').count(), 'no row for the rejected create').toBe(0);

    // Invalid fields: field-level errors visible, dialog stays open, other inputs retained.
    const invalidProxy = '70000';
    await setField(await fieldControl(dialog, 'name'), 'invalid-a');
    await setField(await fieldControl(dialog, 'proxyPort'), invalidProxy);
    await setField(await fieldControl(dialog, 'compressionLevel'), '23');
    await setField(await fieldControl(dialog, 'ipWhitelist'), 'not-a-cidr');
    await setField(await fieldControl(dialog, 'targetHost'), '127.0.0.1');
    await dialog.getByRole('button', { name: /创建|保存|确定|提交/ }).first().click();
    await sleep(600);
    await expect(dialog).toBeVisible();
    const dialogText = await dialog.innerText();
    expect(dialogText, 'port range error must be visible').toMatch(/端口|1.{0,4}65535|范围|无效|合法/);
    expect(dialogText, 'compressionLevel range error must be visible').toMatch(/压缩|1.{0,4}22/);
    expect(dialogText, 'whitelist/CIDR error must be visible').toMatch(/CIDR|白名单|IP|格式/);
    expect(await (await fieldControl(dialog, 'name')).inputValue(), 'other inputs must be preserved').toBe('invalid-a');
    expect(await (await fieldControl(dialog, 'targetHost')).inputValue()).toBe('127.0.0.1');
    list = await admin.getJson('/api/instances');
    expect(list.items.length).toBe(1);

    // Fix all invalid values -> creation succeeds.
    await setField(await fieldControl(dialog, 'proxyPort'), String(await freePort()));
    await setField(await fieldControl(dialog, 'tunnelPort'), String(await freePort()));
    await setField(await fieldControl(dialog, 'compressionLevel'), '10');
    await setField(await fieldControl(dialog, 'ipWhitelist'), '127.0.0.1\n# comment\n10.0.0.0/8');
    await dialog.getByRole('button', { name: /创建|保存|确定|提交/ }).first().click();
    await expect(page.getByText('invalid-a').first()).toBeVisible({ timeout: 10000 });
    list = await admin.getJson('/api/instances');
    const created = list.items.find((i: any) => i.name === 'invalid-a');
    expect(created).toBeTruthy();
    expect(created.ipWhitelist).toEqual(['127.0.0.1', '10.0.0.0/8']);
  });

  test('运行中编辑：结构字段禁用或保存提示"运行中不可修改结构字段"，热字段保存成功并刷新；运行中删除不可直接成功，停止后删除需二次确认并消失', async ({ app }) => {
    const { page, admin } = app;
    const inst = await createInstance(admin, { name: 'edit-run', targetPort: 9 });
    await startInstance(admin, inst.id);
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    await expect(page.getByText('edit-run').first()).toBeVisible({ timeout: 10000 });
    await waitFor(async () => { await refreshPage(app); return /运行中/.test(await page.locator('tr').filter({ hasText: 'edit-run' }).first().innerText()); }, 8000, 250, 'row shows running');

    const dialog = await openEditForm(page, 'edit-run');
    const targetPortControl = await fieldControl(dialog, 'targetPort');
    const proxyPortControl = await fieldControl(dialog, 'proxyPort');
    const structuralDisabled = (await targetPortControl.isDisabled()) || (await proxyPortControl.isDisabled());
    const newTargetPort = String(await freePort());
    if (structuralDisabled) {
      expect(await targetPortControl.isDisabled(), 'structural fields are disabled while running').toBe(true);
      const text = await dialog.innerText();
      expect(text, 'disabled structural fields must explain why / that the instance must be stopped first').toMatch(/运行中|先停止|停止.*(编辑|修改)|结构/);
    } else {
      const originalTargetPort = await targetPortControl.inputValue();
      await targetPortControl.fill(newTargetPort);
      await setField(await fieldControl(dialog, 'compressionLevel'), '15');
      await dialog.getByRole('button', { name: /保存|更新|确定|提交/ }).first().click();
      await expect(page.getByText(/运行中不可修改结构字段|运行中.*结构|需先停止/).first()).toBeVisible({ timeout: 8000 });
      let reg = await admin.getJson(`/api/instances/${inst.id}`);
      expect(reg.compressionLevel, 'atomic: hot field must not be saved when structural change is rejected').toBe(12);
      await targetPortControl.fill(originalTargetPort);
    }
    await setField(await fieldControl(dialog, 'compressionLevel'), '15');
    await dialog.getByRole('button', { name: /保存|更新|确定|提交/ }).first().click();
    await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).compressionLevel === 15, 8000, 200, 'hot compressionLevel saved');
    await expect(dialog).toBeHidden({ timeout: 8000 }).catch(() => undefined);

    // Running delete: disabled or rejected; instance keeps running.
    await refreshPage(app);
    const row = page.locator('tr').filter({ hasText: 'edit-run' }).first();
    const delBtn = row.getByRole('button', { name: /删除/ }).first();
    if (await delBtn.count()) {
      if (await delBtn.isDisabled()) {
        expect(await delBtn.isDisabled()).toBe(true);
      } else {
        await delBtn.click();
        await sleep(500);
        // Either a 409/中文提示 appears or nothing is deleted; instance must still exist.
        const stillThere = await admin.get(`/api/instances/${inst.id}`);
        expect(stillThere.status).toBe(200);
        const cancel = page.getByRole('button', { name: /取消|关闭/ }).first();
        if (await cancel.isVisible().catch(() => false)) await cancel.click();
      }
    }
    const stillRunning = await admin.getJson(`/api/instances/${inst.id}`);
    expect(stillRunning.status.state).toBe('running');
    expect(stillRunning.desiredState).toBe('running');

    // Stop via UI, then delete with confirmation -> row disappears after reload; API 404.
    await refreshPage(app);
    await page.locator('tr').filter({ hasText: 'edit-run' }).first().getByRole('button', { name: /停止/ }).first().click();
    await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).status.state === 'stopped', 8000, 200, 'stopped via UI');
    await refreshPage(app);
    await page.locator('tr').filter({ hasText: 'edit-run' }).first().getByRole('button', { name: /删除/ }).first().click();
    const confirm = page.locator('[role="dialog"], [role="alertdialog"], dialog').filter({ hasText: /删除|确认/ }).last();
    await expect(confirm).toBeVisible({ timeout: 6000 });
    const confirmText = await confirm.innerText();
    expect(confirmText).toMatch(/删除|确认|不可恢复|确定/);
    await confirm.getByRole('button', { name: /确认删除|确认|删除|确定/ }).last().click();
    await waitFor(async () => (await admin.get(`/api/instances/${inst.id}`)).status === 404, 8000, 200, 'instance deleted after confirmation');
    await page.reload();
    await page.waitForTimeout(600);
    expect(await page.getByText('edit-run').count()).toBe(0);
  });

  test('编辑已停止实例 tunnelPort 保存→表格新端口→启动后新端口监听、旧端口拒连', async ({ app }) => {
    const { page, admin } = app;
    const inst = await createInstance(admin, { name: 'edit-port', targetPort: 9 });
    const oldTunnel = inst.tunnelPort;
    const newTunnel = await freePort();
    await uiLogin(app);
    await gotoNav(app, '实例', /\/instances$/);
    await expect(page.getByText('edit-port').first()).toBeVisible({ timeout: 10000 });
    const dialog = await openEditForm(page, 'edit-port');
    await setField(await fieldControl(dialog, 'tunnelPort'), String(newTunnel));
    await dialog.getByRole('button', { name: /保存|更新|确定|提交/ }).first().click();
    await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).tunnelPort === newTunnel, 8000, 200, 'tunnelPort updated via UI');
    await page.reload();
    const rowText = await page.locator('tr').filter({ hasText: 'edit-port' }).first().innerText();
    expect(rowText).toContain(String(newTunnel));
    await page.locator('tr').filter({ hasText: 'edit-port' }).first().getByRole('button', { name: /启动/ }).first().click();
    await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).status.state === 'running', 10000, 200, 'started via UI');
    await waitTcp(newTunnel, true, 8000);
    await waitTcp(oldTunnel, false, 8000);
    await stopInstance(admin, inst.id);
  });

  test('在线客户端数在连接/断开后（自动或手动刷新 ≤5s）与 API 一致', async ({ app }) => {
    const { page, admin } = app;
    const inst = await createInstance(admin, { name: 'clients-a', targetPort: 9 });
    await startInstance(admin, inst.id);
    let client: any = null;
    try {
      await uiLogin(app);
      await gotoNav(app, '实例', /\/instances$/);
      await refreshPage(app);
      expect(await tableCell(page, 'clients-a', /在线客户端/)).toBe('0');
      client = startClient(inst.tunnelPort, inst.tunnelToken, 'ui-clients-a');
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 1, 10000, 'client connected');
      await waitFor(async () => {
        await refreshPage(app);
        const cell = await tableCell(page, 'clients-a', /在线客户端/);
        return cell === '1';
      }, 8000, 300, 'instances table shows 1 online client');
      expect(await tableCell(page, 'clients-a', /状态/)).toMatch(/运行中/);
      await killTree(client);
      client = null;
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 0, 6000, 'client disconnected');
      await waitFor(async () => {
        await refreshPage(app);
        const cell = await tableCell(page, 'clients-a', /在线客户端/);
        return cell === '0';
      }, 8000, 300, 'instances table shows 0 online clients after disconnect');
      expect(await tableCell(page, 'clients-a', /状态/)).toMatch(/运行中/);
    } finally {
      await killTree(client);
    }
  });

  test('令牌面板：完整令牌与 API 一致（等宽字体）、复制/降级提示、命令示例；重新生成需确认→旧客户端退出码 2、新令牌连接 connectedClients=1、刷新仍新、静态/审计不泄露', async ({ app }) => {
    const { page, admin, context, server } = app;
    const inst = await createInstance(admin, { name: 'token-a', targetPort: 9 });
    await startInstance(admin, inst.id);
    const oldToken: string = inst.tunnelToken;
    await context.grantPermissions(['clipboard-read', 'clipboard-write']).catch(() => undefined);
    let oldClient: any = null;
    let newClient: any = null;
    try {
      oldClient = startClient(inst.tunnelPort, oldToken, 'ui-old-token');
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 1, 10000, 'old-token client connected');
      await uiLogin(app);
      await gotoNav(app, '实例', /\/instances$/);
      const row = page.locator('tr').filter({ hasText: 'token-a' }).first();
      await row.getByRole('button', { name: /查看令牌|令牌|接入/ }).first().click();
      // The token panel is an inline <section aria-labelledby> headed "客户端接入令牌 · <name>" (not a modal dialog).
      const panel = page.locator('section').filter({ has: page.getByRole('heading', { name: /客户端接入令牌/ }) }).first();
      await expect(panel).toBeVisible({ timeout: 8000 });
      await expect(panel.getByText(oldToken, { exact: false }).first()).toBeVisible({ timeout: 8000 });
      const panelText = await panel.innerText();
      expect(panelText).toContain(oldToken);
      expect(panelText).toContain('--server-port');
      expect(panelText).toContain(String(inst.tunnelPort));
      expect(panelText).toContain('--token');
      expect(panelText).toMatch(/--insecure|--tls-ca/);
      expect(panelText).toMatch(/127\.0\.0\.1|localhost|--server-host/);
      const fontFamily = await panel.getByText(oldToken, { exact: false }).first().evaluate((el) => getComputedStyle(el).fontFamily);
      expect(fontFamily.toLowerCase(), `token must be displayed in a monospace font, got ${fontFamily}`).toMatch(/mono|consolas|courier|menlo/);

      // Copy button: clipboard content equals the token, or a clear degraded hint is shown.
      let copied = '';
      const copyBtn = panel.getByRole('button', { name: /复制令牌|复制/ }).first();
      if (await copyBtn.count()) {
        await copyBtn.click();
        await sleep(300);
        try { copied = await page.evaluate(() => navigator.clipboard.readText()); } catch { copied = ''; }
      }
      if (copied !== oldToken) {
        const fallbackVisible = await page.getByText(/复制失败|手动复制|请手动|无法访问剪贴板|不支持/).first().isVisible().catch(() => false);
        expect(fallbackVisible || copied === oldToken, 'copy must either write the token to the clipboard or show a degraded hint').toBe(true);
      }

      // Regenerate: requires confirmation mentioning old clients disconnect.
      await panel.getByRole('button', { name: /重新生成令牌|重新生成|重置令牌/ }).first().click();
      const confirm = page.locator('[role="dialog"], [role="alertdialog"], dialog').filter({ hasText: /确认|旧客户端|断开|重新生成/ }).last();
      await expect(confirm).toBeVisible({ timeout: 6000 });
      const confirmText = await confirm.innerText();
      expect(confirmText).toMatch(/旧客户端|断开|失效|不可用/);
      await confirm.getByRole('button', { name: /确认|重新生成|确定|生成/ }).last().click();
      await waitFor(async () => (await admin.getJson(`/api/instances/${inst.id}`)).tunnelToken !== oldToken, 10000, 200, 'token rotated via UI');
      const rotated = await admin.getJson(`/api/instances/${inst.id}`);
      const newToken: string = rotated.tunnelToken;
      expect(newToken).not.toBe(oldToken);
      expect(newToken.length).toBe(43);

      // Old client must exit with code 2 within ≤10s.
      const exitCode = await waitExit(oldClient, 10000);
      expect(exitCode, 'client with the rotated-out token must exit with code 2').toBe(2);
      oldClient = null;

      // New client connects successfully.
      newClient = startClient(inst.tunnelPort, newToken, 'ui-new-token');
      await waitInstance(admin, inst.id, (i) => i.status.connectedClients === 1, 10000, 'new-token client connected');

      // Panel/reload shows the new token and no longer shows the old one; refresh keeps the new token.
      await page.reload();
      const rowAfter = page.locator('tr').filter({ hasText: 'token-a' }).first();
      await expect(rowAfter).toBeVisible({ timeout: 10000 });
      await rowAfter.getByRole('button', { name: /查看令牌|令牌|接入/ }).first().click();
      const panel2 = page.locator('section').filter({ has: page.getByRole('heading', { name: /客户端接入令牌/ }) }).first();
      await expect(panel2.getByText(newToken, { exact: false }).first()).toBeVisible({ timeout: 8000 });
      const htmlAfter = await page.content();
      expect(htmlAfter).not.toContain(oldToken);
      // Close panel if a close button exists.
      const closeBtn = panel2.getByRole('button', { name: /关闭|收起|取消/ }).first();
      if (await closeBtn.count()) await closeBtn.click().catch(() => undefined);

      // Unauthenticated static shell/JS must not contain the instance token.
      const shell = await httpsRequest(server.port, '127.0.0.1', 'GET', '/instances');
      expect(shell.status).toBe(200);
      expect(shell.body).not.toContain(newToken);
      expect(shell.body).not.toContain(oldToken);
      const scriptSrcs = await page.locator('script[src]').evaluateAll((els) => els.map((el) => (el as HTMLScriptElement).src));
      for (const src of scriptSrcs) {
        const bundle = await context.request.get(src);
        const text = await bundle.text();
        expect(text).not.toContain(newToken);
        expect(text).not.toContain(oldToken);
      }
      // Audit rotation event contains no token plaintext.
      const rotates = await admin.auditAll({ action: 'instance.token.rotate' });
      const blob = JSON.stringify(rotates);
      expect(blob).toContain('"rotated":true');
      expect(blob).not.toContain(oldToken);
      expect(blob).not.toContain(newToken);
    } finally {
      await killTree(oldClient);
      await killTree(newClient);
    }
  });
});