/**
 * TC-F04（R-89 / R-130）配置页覆盖全部 15 可写 + 4 只读项、徽标/待重启提示、逐项修改保存/刷新回读/越界错误/只读无控件；
 * 兼验 TC-F05（热生效无待重启标记）与 TC-F06（重启后新端口值生效、徽标恢复）。
 */
import { execFileSync } from 'node:child_process';
import * as fs from 'node:fs';
import * as path from 'node:path';
import type { Locator, Page } from '@playwright/test';
import {
  test, expect, AdminClient, uiLogin, gotoNav, waitFor, freePort, restartServer, sleep, NEW_ROOT, DEFAULT_PASSWORD,
} from '../helpers';

const CONFIG_FIELDS = [
  'adminBind', 'adminPort', 'tlsCertFile', 'tlsKeyFile', 'sessionTtlSeconds', 'logLevel', 'logRetentionDays',
  'auditRetentionDays', 'metricsEnabled', 'metricsIntervalSeconds', 'metricsRetentionDays', 'metricsMaxIps',
  'metricsMaxPaths', 'metricsStoreTopIps', 'metricsStoreTopPaths',
];
const HOT_FIELDS = ['sessionTtlSeconds', 'logLevel', 'logRetentionDays', 'auditRetentionDays', 'metricsEnabled',
  'metricsIntervalSeconds', 'metricsRetentionDays', 'metricsMaxIps', 'metricsMaxPaths', 'metricsStoreTopIps', 'metricsStoreTopPaths'];
const RESTART_FIELDS = ['adminBind', 'adminPort', 'tlsCertFile', 'tlsKeyFile'];
const READONLY_FIELDS = ['dataDir', 'staticDir', 'metricsDbPath', 'version'];
const CONFIG_LABELS: Record<string, RegExp> = {
  adminBind: /监听地址|管理.*绑定|绑定地址|adminBind/i,
  adminPort: /管理端口|adminPort/i,
  tlsCertFile: /证书文件|证书路径|tlsCertFile/i,
  tlsKeyFile: /私钥文件|私钥路径|tlsKeyFile/i,
  sessionTtlSeconds: /会话.*(有效期|时长|TTL)|sessionTtlSeconds/i,
  logLevel: /日志级别|日志等级|logLevel/i,
  logRetentionDays: /日志保留|logRetentionDays/i,
  auditRetentionDays: /审计保留|auditRetentionDays/i,
  metricsEnabled: /指标.*(启用|开关)|metricsEnabled/i,
  metricsIntervalSeconds: /指标.*(间隔|周期)|采集.*间隔|metricsIntervalSeconds/i,
  metricsRetentionDays: /指标保留|metricsRetentionDays/i,
  metricsMaxIps: /IP.*上限|最大\s*IP|metricsMaxIps/i,
  metricsMaxPaths: /路径.*上限|最大.*路径|metricsMaxPaths/i,
  metricsStoreTopIps: /存储.*IP|TOP\s*IP|metricsStoreTopIps/i,
  metricsStoreTopPaths: /存储.*路径|TOP.*路径|metricsStoreTopPaths/i,
};
const READONLY_LABELS: Record<string, RegExp> = {
  dataDir: /数据目录|dataDir/i, staticDir: /静态(资源)?目录|静态文件目录|staticDir/i,
  metricsDbPath: /指标.*(数据库|库).*路径|数据库路径|metricsDbPath/i, version: /版本|version/i,
};

async function configControl(container: Locator, field: string): Promise<Locator> {
  const candidates = [
    container.locator(`[name="${field}"]`),
    container.locator(`#config-${field}`),
    container.locator(`#${field}`),
    container.getByLabel(CONFIG_LABELS[field]!),
    container.getByPlaceholder(CONFIG_LABELS[field]!),
  ];
  // The config editor is a client component: after page.reload() the controls mount asynchronously.
  // Auto-wait (bounded) for one candidate to appear instead of sampling count() once (t113 r2 race).
  await waitFor(async () => {
    for (const candidate of candidates) {
      if (await candidate.count()) return true;
    }
    return false;
  }, 10000, 150, `editable control for config field ${field}`);
  for (const candidate of candidates) {
    if (await candidate.count()) return candidate.first();
  }
  throw new Error(`no editable control found for config field ${field}`);
}

async function setControl(control: Locator, value: string | boolean): Promise<void> {
  const tag = (await control.evaluate((el) => el.tagName.toLowerCase())) ?? '';
  const type = (await control.getAttribute('type')) ?? '';
  if (type === 'checkbox') { if (value) await control.check(); else await control.uncheck(); return; }
  if (tag === 'select') { await control.selectOption(String(value)); return; }
  await control.fill(String(value));
}

function rowOf(control: Locator): Locator {
  return control.locator('xpath=ancestor::*[contains(., "热生效") or contains(., "重启生效") or contains(., "待重启") or contains(., "需重启")][1]');
}

async function readControl(control: Locator): Promise<string> {
  const type = (await control.getAttribute('type')) ?? '';
  if (type === 'checkbox') return String(await control.isChecked());
  return control.inputValue();
}

async function alignAdminPort(admin: AdminClient, port: number): Promise<void> {
  const resp = await admin.patch('/api/config', { adminPort: port });
  expect(resp.status, 'aligning values.adminPort with the CLI port clears pendingRestart').toBe(200);
  const cfg = await admin.getJson('/api/config');
  expect(cfg.pendingRestart).toEqual([]);
}

test.describe('TC-F04 配置页交互 (R-89, R-130)', () => {
  test('配置页列出 15 个可编辑控件 + 4 个只读展示，带中文标签/说明/当前值/生效方式徽标，无封禁开关，只读项无编辑控件', async ({ app }) => {
    const { page, admin } = app;
    await alignAdminPort(admin, app.server.port);
    const cfg = await admin.getJson('/api/config');
    await uiLogin(app);
    await gotoNav(app, '配置', /\/config$/);
    await expect(await configControl(page.locator('body'), 'logLevel')).toBeVisible({ timeout: 10000 });
    const bodyText = await page.locator('body').innerText();
    for (const field of CONFIG_FIELDS) {
      const control = await configControl(page.locator('body'), field);
      await expect(control, `config control ${field} must be visible`).toBeVisible();
      const expected = cfg.values[field] === null ? '' : String(cfg.values[field]);
      const actual = await readControl(control);
      if ((await control.getAttribute('type')) === 'checkbox') {
        expect(actual, `metricsEnabled checkbox must reflect API value`).toBe(String(cfg.values[field]));
      } else {
        expect(actual, `config control ${field} must show the API value`).toBe(expected);
      }
      const rowText = await rowOf(control).innerText();
      const mode = RESTART_FIELDS.includes(field) ? /重启生效/ : /热生效/;
      expect(rowText, `${field} row must show its apply-mode badge`).toMatch(mode);
    }
    expect((await page.getByText('热生效').count()), 'at least 11 hot badges expected').toBeGreaterThanOrEqual(11);
    expect((await page.getByText('重启生效').count()), 'at least 4 restart badges expected').toBeGreaterThanOrEqual(4);
    expect(bodyText, 'config page must explain ranges/descriptions').toMatch(/范围|取值|说明|合法/);
    // Read-only items are visible with values but have no editable controls.
    for (const field of READONLY_FIELDS) {
      const value = String(cfg.readOnly[field]);
      expect(bodyText, `readOnly ${field} value must be shown`).toContain(value);
      expect(bodyText, `readOnly ${field} label must be present`).toMatch(READONLY_LABELS[field]!);
      const editable = page.locator(`[name="${field}"], #${field}, [name="config-${field}"], #config-${field}`);
      expect(await editable.count(), `readOnly ${field} must not have an editable control`).toBe(0);
    }
    // No ban/lockout switches anywhere on the config page (R-32 / R-149 boundary).
    expect(bodyText).not.toMatch(/封禁开关|启用封禁|封禁阈值|最大失败次数|登录失败.*(次数|阈值).*配置|锁定阈值/);
    for (const forbidden of ['banEnabled', 'loginMaxFailures', 'banThresholds', 'lockoutSeconds']) {
      expect(await page.locator(`[name="${forbidden}"]`).count()).toBe(0);
    }
    expect(app.pageErrors).toEqual([]);
  });

  test('逐项修改 11 个热字段保存→刷新回读与 GET /api/config 一致、无待重启标记；越界值显示字段错误且不清空其他字段', async ({ app }) => {
    const { page, admin } = app;
    await alignAdminPort(admin, app.server.port);
    await uiLogin(app);
    await gotoNav(app, '配置', /\/config$/);
    await expect(await configControl(page.locator('body'), 'metricsIntervalSeconds')).toBeVisible({ timeout: 10000 });
    const desired: Record<string, string | boolean> = {
      sessionTtlSeconds: '600', logLevel: 'debug', logRetentionDays: '3', auditRetentionDays: '30',
      metricsEnabled: false, metricsIntervalSeconds: '1', metricsRetentionDays: '4', metricsMaxIps: '500',
      metricsMaxPaths: '50', metricsStoreTopIps: '20', metricsStoreTopPaths: '30',
    };
    for (const field of HOT_FIELDS) {
      await setControl(await configControl(page.locator('body'), field), desired[field]!);
    }
    await page.getByRole('button', { name: /保存|保存配置|应用/ }).first().click();
    await waitFor(async () => {
      const values = (await admin.getJson('/api/config')).values;
      return String(values.logLevel) === 'debug' && Number(values.metricsIntervalSeconds) === 1 && values.metricsEnabled === false;
    }, 10000, 200, 'hot fields saved');
    let cfg = await admin.getJson('/api/config');
    expect(cfg.values.sessionTtlSeconds).toBe(600);
    expect(cfg.values.logLevel).toBe('debug');
    expect(cfg.values.logRetentionDays).toBe(3);
    expect(cfg.values.auditRetentionDays).toBe(30);
    expect(cfg.values.metricsEnabled).toBe(false);
    expect(cfg.values.metricsIntervalSeconds).toBe(1);
    expect(cfg.values.metricsRetentionDays).toBe(4);
    expect(cfg.values.metricsMaxIps).toBe(500);
    expect(cfg.values.metricsMaxPaths).toBe(50);
    expect(cfg.values.metricsStoreTopIps).toBe(20);
    expect(cfg.values.metricsStoreTopPaths).toBe(30);
    expect(cfg.pendingRestart, 'hot-only changes leave no pendingRestart').toEqual([]);
    await page.reload();
    await expect(await configControl(page.locator('body'), 'logLevel')).toBeVisible({ timeout: 10000 });
    for (const field of HOT_FIELDS) {
      const actual = await readControl(await configControl(page.locator('body'), field));
      expect(actual, `after reload, ${field} must show the saved value`).toBe(String(desired[field]));
    }
    // The save-success notice itself contains the phrase "无待重启生效的变更", so do not scan the whole page for
    // the phrase; instead assert that no pending-restart warning alert / field badge is shown and API agrees.
    expect(await page.getByText('存在待重启生效的配置').count(), 'no pending-restart alert after hot-only save').toBe(0);
    const pendingBadges = await page.locator('[class*="pending" i]').filter({ hasText: '待重启生效' }).count();
    expect(pendingBadges, 'no per-field 待重启生效 badge after hot-only save').toBe(0);

    // Out-of-range value -> field-level error, backend unchanged, other edited fields not cleared.
    await setControl(await configControl(page.locator('body'), 'sessionTtlSeconds'), '1200');
    await setControl(await configControl(page.locator('body'), 'metricsIntervalSeconds'), '0');
    await page.getByRole('button', { name: /保存|保存配置|应用/ }).first().click();
    await sleep(900);
    const intervalControl = await configControl(page.locator('body'), 'metricsIntervalSeconds');
    const errorRowText = await rowOf(intervalControl).innerText();
    expect(errorRowText, 'metricsIntervalSeconds=0 must show a range error on that field').toMatch(/1.{0,6}3600|范围|必须在|无效|大于|小于/);
    cfg = await admin.getJson('/api/config');
    expect(cfg.values.metricsIntervalSeconds, 'invalid value must not reach the backend').toBe(1);
    expect(cfg.values.sessionTtlSeconds, 'atomic save: sibling valid edit must not be applied either when validation fails').toBe(600);
    expect(await (await configControl(page.locator('body'), 'sessionTtlSeconds')).inputValue(), 'other input must not be cleared').toBe('1200');
  });

  test('重启生效字段：adminPort/tlsCertFile/tlsKeyFile/adminBind 保存后显示待重启提示；重启服务端后新端口打开页面值生效且徽标恢复', async ({ app }) => {
    const { page, admin, server } = app;
    await alignAdminPort(admin, server.port);
    // Generate a valid matched PEM pair under server.dataDir/certs using the TSE pki helper (test fixture only).
    const pkiDir = path.join(app.dir, 'pki');
    fs.mkdirSync(pkiDir, { recursive: true });
    execFileSync('python', [path.join(NEW_ROOT, 'tests', 'common', 'pki.py'), '--out', pkiDir], { stdio: 'ignore' });
    fs.mkdirSync(path.join(server.dataDir, 'certs'), { recursive: true });
    fs.copyFileSync(path.join(pkiDir, 'server-good.crt'), path.join(server.dataDir, 'certs', 'server.crt'));
    fs.copyFileSync(path.join(pkiDir, 'server-good.key'), path.join(server.dataDir, 'certs', 'server.key'));

    const newPort = await freePort();
    await uiLogin(app);
    await gotoNav(app, '配置', /\/config$/);
    await expect(await configControl(page.locator('body'), 'adminPort')).toBeVisible({ timeout: 10000 });
    const adminPortControl = await configControl(page.locator('body'), 'adminPort');
    await setControl(adminPortControl, String(newPort));
    await setControl(await configControl(page.locator('body'), 'adminBind'), '127.0.0.1');
    await setControl(await configControl(page.locator('body'), 'tlsCertFile'), 'certs/server.crt');
    await setControl(await configControl(page.locator('body'), 'tlsKeyFile'), 'certs/server.key');
    await page.getByRole('button', { name: /保存|保存配置|应用/ }).first().click();
    await waitFor(async () => {
      const c = await admin.getJson('/api/config');
      return c.values.adminPort === newPort && c.values.tlsCertFile === 'certs/server.crt' && c.values.tlsKeyFile === 'certs/server.key';
    }, 10000, 200, 'restart fields saved via UI');
    const cfg = await admin.getJson('/api/config');
    expect(cfg.effective.adminPort, 'effective stays on the running port until restart').toBe(server.port);
    expect(cfg.pendingRestart).toEqual(['adminBind', 'adminPort', 'tlsCertFile', 'tlsKeyFile']);
    // UI shows pending-restart hint on the adminPort row and old port still serves.
    await page.reload();
    await expect(await configControl(page.locator('body'), 'adminPort')).toBeVisible({ timeout: 10000 });
    const adminRow = await rowOf(await configControl(page.locator('body'), 'adminPort')).innerText();
    // The static field description already says "...修改后需重启服务端生效"; the pending state is the distinct
    // danger badge "待重启生效" (ConfigEditor renders it only while values[f] != effective[f]).
    expect(adminRow).toMatch(/待重启生效/);
    expect(await page.getByText('存在待重启生效的配置').count(), 'pending-restart warning alert visible before restart').toBeGreaterThan(0);
    expect((await server.http('GET', '/api/health')).status).toBe(200);

    // Restart on the persisted admin port (CLI value equals persisted value -> effective == values, no pending restarts).
    const restarted = await restartServer(server, { port: newPort });
    try {
      // Persisted adminBind was changed to 127.0.0.1, so the restarted server listens on IPv4 loopback only.
      const admin2 = new AdminClient(newPort, '127.0.0.1');
      await admin2.login();
      const cfg2 = await admin2.getJson('/api/config');
      expect(cfg2.values.adminPort).toBe(newPort);
      expect(cfg2.effective.adminPort).toBe(newPort);
      expect(cfg2.effective.tlsCertFile).toBe('certs/server.crt');
      expect(cfg2.effective.adminBind).toBe('127.0.0.1');
      expect(cfg2.pendingRestart).toEqual([]);
      // Old port closed; new port serves the page. Session from the previous process is dead -> login again on new port.
      const newBase = `https://127.0.0.1:${newPort}`;
      await page.goto(`${newBase}/login`);
      await expect(page).toHaveURL(/\/login/, { timeout: 10000 });
      await page.getByLabel(/用户名/).fill('admin');
      await page.getByLabel(/密码/).fill(DEFAULT_PASSWORD);
      await page.getByRole('button', { name: /^\s*登录\s*$/ }).click();
      await page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: 12000 });
      await page.goto(`${newBase}/config`);
      await expect(await configControl(page.locator('body'), 'adminPort')).toBeVisible({ timeout: 10000 });
      expect(await (await configControl(page.locator('body'), 'adminPort')).inputValue()).toBe(String(newPort));
      expect(await (await configControl(page.locator('body'), 'tlsCertFile')).inputValue()).toBe('certs/server.crt');
      expect(await (await configControl(page.locator('body'), 'adminBind')).inputValue()).toBe('127.0.0.1');
      const adminRow2 = await rowOf(await configControl(page.locator('body'), 'adminPort')).innerText();
      expect(adminRow2, 'after restart the pending-restart badge must be gone').not.toMatch(/待重启生效/);
      expect(adminRow2).toMatch(/当前生效值：\s*\n?\s*/.test(adminRow2) ? new RegExp(`当前生效值[\\s\\S]{0,20}${newPort}`) : new RegExp(String(newPort)));
      expect(await page.getByText('存在待重启生效的配置').count(), 'pending-restart warning alert gone after restart').toBe(0);
    } finally {
      await restarted.stop();
    }
  });
});