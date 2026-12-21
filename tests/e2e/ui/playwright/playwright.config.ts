import { defineConfig } from '@playwright/test';

const channel = process.env.UI_CHANNEL ?? 'msedge';

export default defineConfig({
  testDir: './specs',
  testMatch: '**/*.spec.ts',
  timeout: 120_000,
  expect: { timeout: 8_000 },
  fullyParallel: false,
  workers: 1,
  retries: 0,
  forbidOnly: true,
  reporter: [
    ['list'],
    ['json', { outputFile: process.env.PLAYWRIGHT_JSON_OUTPUT || 'test-results/results.json' }],
  ],
  outputDir: 'test-results',
  use: {
    ignoreHTTPSErrors: true,
    viewport: { width: 1366, height: 768 },
    locale: 'zh-CN',
    channel: channel === 'chromium' ? undefined : (channel as any),
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
    video: 'off',
    actionTimeout: 10_000,
    navigationTimeout: 20_000,
  },
});