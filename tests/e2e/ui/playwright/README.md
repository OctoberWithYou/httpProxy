# Playwright UI E2E（qa-auth，`tests/e2e/ui/playwright`）

对应 `docs/test-plan.md` §8.8 / §7.J：TC-J01…TC-J11、TC-F03/F04（及 F05/F06 的 UI 面）、TC-B03（document.cookie）、TC-C14（前端部分）、TC-A05（未登录静态可达）。

## 安装与运行

```powershell
# 在 D:\proxy\new 下（先构建 release 二进制与前端静态导出 web/out）
Push-Location tests\e2e\ui\playwright
npm ci                      # 安装 @playwright/test 1.66.1 + typescript（package-lock.json 已锁定）
npm run typecheck           # tsc --noEmit（严格模式，已通过）
npx playwright test         # 默认使用系统 Edge（channel=msedge）；无需下载 Chromium
# 可选：UI_CHANNEL=chromium 时先 npx playwright install chromium
Pop-Location
```

- 运行前置：`httpx-server.exe`、`httpx-client.exe`（`scripts\cargo.ps1 build --release --locked`）与 `web/out`（`npm ci && npm run build`）存在。缺失时夹具会**明确报错失败**（不是 skip）。
- 环境变量：`HTTPX_SERVER_BIN` / `HTTPX_CLIENT_BIN` / `HTTPX_WEB_OUT` / `HTTPX_ARTIFACTS_DIR` / `HTTPX_RUN_ID`、`UI_CHANNEL`（默认 `msedge`）、`PLAYWRIGHT_JSON_OUTPUT`（默认 `test-results/results.json`）。
- 每个用例独立 `dataDir` + 动态 `adminPort`（`--admin-bind` 省略 → 0.0.0.0 + [::] 双栈）：浏览器访问 `https://127.0.0.1:<port>`；管理核对 API 夹具使用 `::1` 的管理员会话，因此 `127.0.0.1` 的登录封禁/注销不会影响断言用的 API 会话。
- 证据：`tests/artifacts/<run-id>/ui/<用例>/`（目录）、`tests/artifacts/<run-id>/ui-logs/`（server stdout/stderr）、`ui-data/`（dataDir）；失败时 `test-results/` 保留 trace/screenshot。
- 运行 `tests/acceptance/run_profile.py --profile full|acceptance` 时，其 `playwright` 步骤会在本目录执行 `npx playwright test`（前提：本目录已 `npm ci`）。

## 结构与定位约定

- `helpers.ts`：真实 `httpx-server`/`httpx-client` 进程夹具、`AdminClient`（Cookie+CSRF）、同源 HTTPS 请求、内存 mock target（含 `/sse` 三事件 60ms 流）、`startServer/restartServer`、登录/导航/刷新辅助。
- `specs/*.spec.ts`：12 个 spec，文件头注释与 `test.describe` 标注映射的 TC（`test_coverage_map.py` 会解析并生成 `tests/e2e/auth/QA_AUTH_COVERAGE.md`）。
- **无 `test.skip`/`test.only`/`fixme`/TODO**（`playwright.config.ts` 设 `forbidOnly: true`）；故障注入用例（robustness.spec.ts 的 `route.fulfill(500)` / `route.abort`）在用例名注明"故障注入"，只注入错误响应，不改业务数据。
- 定位策略：优先可访问名称/中文文案正则（如 `getByLabel(/用户名/)`、`getByRole('button', {name: /保存/})`、`getByText(/封禁/)`），表单字段回退到 `[name="<camelCaseField>"]`/`#<field>`；不依赖未冻结的 `data-testid`。编写时前端仅登录页/AppShell/总览占位已落地，其余页面为 WIP；执行验证任务（WP-QA-AUTH）时按实际 DOM 校准定位/错误态，断言口径以 R/AC 与 `docs/api-contract.md` 为准。
- 断言等待：自动刷新（5000ms 轮询）统一用 `waitFor(..., 8000~10000)` / `expect.poll` 留 +2~5s 容差；会话过期用例等待真实 10s TTL + 5s 轮询（≤24s）。