/**
 * TC-J11（R-135、R-159）可访问性与键盘/视口：核心表单控件有 label/可访问名称、Tab 可达、Enter 提交、空格切换布尔、
 * 1366×768 与 1440×900 关键按钮可见可点、无横向溢出遮挡。
 */
import type { Locator, Page } from '@playwright/test';
import { test, expect, uiLogin, gotoNav, DEFAULT_PASSWORD, sleep } from '../helpers';

async function activeInfo(page: Page): Promise<{ tag: string; type: string; name: string; id: string; text: string }> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    return {
      tag: el?.tagName?.toLowerCase() ?? '', type: el?.getAttribute('type') ?? '', name: el?.getAttribute('name') ?? '',
      id: el?.id ?? '', text: (el?.textContent ?? '').trim().slice(0, 30),
    };
  });
}

async function accessibleName(control: Locator): Promise<string> {
  return control.evaluate((el) => {
    const aria = el.getAttribute('aria-label');
    if (aria) return aria;
    const labelledby = el.getAttribute('aria-labelledby');
    if (labelledby) return labelledby.split(/\s+/).map((id) => document.getElementById(id)?.textContent ?? '').join(' ');
    if (el.id) {
      const label = document.querySelector(`label[for="${(window as any).CSS.escape(el.id)}"]`);
      if (label?.textContent) return label.textContent;
    }
    const wrap = el.closest('label');
    if (wrap?.textContent) return wrap.textContent;
    return el.getAttribute('placeholder') ?? el.getAttribute('title') ?? '';
  });
}

test.describe('TC-J11 可访问性、键盘与视口 (R-135, R-159)', () => {
  test('登录页：用户名/密码/登录按钮有可访问名称；Tab 可聚焦、密码框回车提交成功', async ({ app }) => {
    const { page } = app;
    await page.goto('/login');
    const user = page.getByLabel(/用户名/).first();
    const pass = page.getByLabel(/密码/).first();
    await expect(user).toBeVisible({ timeout: 10000 });
    await expect(pass).toBeVisible();
    expect(await accessibleName(user)).toMatch(/用户名/);
    expect(await accessibleName(pass)).toMatch(/密码/);
    const submit = page.locator('button[type="submit"], input[type="submit"]').first();
    await expect(submit).toBeVisible();
    expect((await accessibleName(submit)) || (await submit.innerText())).toMatch(/登录/);

    // Keyboard: focus username, Tab until password gains focus (bounded tabs, tolerates a visibility toggle button).
    await user.focus();
    let reachedPassword = false;
    for (let i = 0; i < 4; i += 1) {
      await page.keyboard.press('Tab');
      const info = await activeInfo(page);
      if (info.type === 'password' || info.name === 'password') { reachedPassword = true; break; }
    }
    expect(reachedPassword, 'Tab from the username field must reach the password field').toBe(true);
    // Tab onwards must eventually reach the submit button.
    let reachedSubmit = false;
    for (let i = 0; i < 5; i += 1) {
      await page.keyboard.press('Tab');
      const info = await activeInfo(page);
      if (info.tag === 'button' && /登录/.test(info.text)) { reachedSubmit = true; break; }
    }
    expect(reachedSubmit, 'Tab must reach the submit button').toBe(true);

    // Enter in the password field submits the form and logs in.
    await user.fill('admin');
    await pass.fill(DEFAULT_PASSWORD);
    await pass.focus();
    await page.keyboard.press('Enter');
    await page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: 12000 });
    await expect(page.getByRole('link', { name: '总览', exact: true }).first()).toBeVisible();
  });

  test('核心表单控件可访问名称（配置 logLevel/metricsEnabled/adminPort）；空格切换布尔；下拉可用', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    await gotoNav(app, '配置', /\/config$/);
    const byName = async (field: string): Promise<Locator> => {
      const c = page.locator(`[name="${field}"], #config-${field}, #${field}`);
      if (await c.count()) return c.first();
      return page.getByLabel(new RegExp(field, 'i')).first();
    };
    for (const field of ['logLevel', 'metricsEnabled', 'adminPort']) {
      const control = await byName(field);
      await expect(control, `config control ${field} must exist`).toBeVisible({ timeout: 10000 });
      const name = await accessibleName(control);
      expect(name.trim().length, `config control ${field} must have an accessible name (label/aria-label/placeholder)`).toBeGreaterThan(0);
    }
    const level = await byName('logLevel');
    const tag = await level.evaluate((el) => el.tagName.toLowerCase());
    if (tag === 'select') {
      const options = await level.locator('option').allInnerTexts();
      expect(options.join('|')).toMatch(/debug/i);
      expect(options.join('|')).toMatch(/info/i);
      expect(options.join('|')).toMatch(/warn/i);
    }
    const toggle = await byName('metricsEnabled');
    const toggleType = await toggle.getAttribute('type');
    if (toggleType === 'checkbox') {
      const before = await toggle.isChecked();
      await toggle.focus();
      await page.keyboard.press('Space');
      await sleep(200);
      expect(await toggle.isChecked(), 'Space must toggle the boolean checkbox').toBe(!before);
      await page.keyboard.press('Space');
      await sleep(200);
      expect(await toggle.isChecked()).toBe(before);
    } else {
      // switch role / custom toggle: Space must still flip aria-checked or checkbox state.
      const before = await toggle.getAttribute('aria-checked');
      await toggle.focus();
      await page.keyboard.press('Space');
      await sleep(200);
      expect(await toggle.getAttribute('aria-checked')).not.toBe(before);
      await page.keyboard.press('Space');
      await sleep(200);
    }
  });

  test('1366×768 与 1440×900 下关键页面无横向溢出，关键按钮可见且在视口内可点击', async ({ app }) => {
    const { page } = app;
    await uiLogin(app);
    for (const [width, height] of [[1366, 768], [1440, 900]] as Array<[number, number]>) {
      await page.setViewportSize({ width, height });
      const pages: Array<{ label: string; re: RegExp; button: RegExp }> = [
        { label: '总览', re: /\/$/, button: /刷新/ },
        { label: '实例', re: /\/instances$/, button: /新建实例|创建实例|新建/ },
        { label: '配置', re: /\/config$/, button: /保存/ },
      ];
      for (const item of pages) {
        await gotoNav(app, item.label, item.re);
        await sleep(500);
        const overflow = await page.evaluate(() => ({ sw: document.documentElement.scrollWidth, iw: window.innerWidth }));
        expect(overflow.sw, `${item.label} @${width}x${height}: page must not overflow horizontally`).toBeLessThanOrEqual(overflow.iw + 2);
        const btn = page.getByRole('button', { name: item.button }).first();
        await expect(btn, `${item.label}: key button ${item.button} must be visible at ${width}x${height}`).toBeVisible({ timeout: 10000 });
        await btn.scrollIntoViewIfNeeded();
        const box = await btn.boundingBox();
        expect(box, `${item.label}: key button must have a layout box`).not.toBeNull();
        expect(box!.x).toBeGreaterThanOrEqual(0);
        expect(box!.y).toBeGreaterThanOrEqual(0);
        expect(box!.x + box!.width).toBeLessThanOrEqual(width + 1);
        expect(box!.y + box!.height).toBeLessThanOrEqual(height + 1);
        await expect(btn).toBeEnabled();
      }
    }
  });
});