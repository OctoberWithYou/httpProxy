# httpProxy 管理台（`web/`）

Next.js 16 App Router + React 19 + TypeScript 5 编写的管理前端。`next.config.ts` 使用 `output: "export"` 纯静态导出到 `web/out/`，由 Rust `httpx-server` 同源托管并做 SPA 回退；运行时不需要 Node.js，也不引用任何外网字体、CDN、脚本或图片。

> 本目录当前为 **WP-FE-0** 交付：静态导出脚手架、全量 DTO 类型、同源 API 客户端、AuthContext、登录页、AppShell 与公共组件。总览 / 实例 / 配置 / 指标 / 日志 / 审计 / 封禁页面由 WP-FE-1 / FE-2 / FE-3 在此基础上实现。

## 1. 环境要求

| 组件 | 版本 |
|---|---|
| Node.js | ≥ 20.9（实测 v24.13.0） |
| npm | 11.6.2（实测） |
| Next.js | 16.5.3（App Router、Turbopack 构建） |
| React / React DOM | 19.3.1 |
| TypeScript | 5.9.3 |
| 类型包 | `@types/node` 24.19.5、`@types/react` 19.3.4、`@types/react-dom` 19.3.0 |
| ESLint | 9.39.5（flat config）+ `eslint-config-next` 16.5.3 |

运行时依赖仅 `next` / `react` / `react-dom`；开发依赖仅 `typescript`、`@types/*` 与 ESLint 相关包（`eslint`、`eslint-config-next`，用于 `npm run lint`）。无 UI 组件库、图表库或字体包；图标全部为内联 SVG，图表由后续页面手写 SVG 实现。版本由 `package-lock.json` 锁定。

## 2. 安装、校验与构建

所有命令在 `web/` 目录下执行（PowerShell）：

```powershell
cd D:\proxy\new\web
npm ci             # 按 package-lock.json 可复现安装（调整依赖时用 npm install 重新生成锁文件）
npm run typecheck  # tsc --noEmit（strict + noUncheckedIndexedAccess + noUnusedLocals/Parameters 等）
npm run lint       # eslint . --max-warnings=0（零 error 零 warning）
npm run build      # next build → 静态导出到 web/out/
```

`npm run lint` 使用 `eslint.config.mjs`（ESLint 9 flat config）：`eslint-config-next/core-web-vitals` + `eslint-config-next/typescript`，并忽略 `.next/`、`out/`、`node_modules/` 与 Next 维护的 `next-env.d.ts`。任意 warning 都会使命令失败。全项目仅 `src/lib/polling.ts` 有一处局部 `eslint-disable-next-line react-hooks/exhaustive-deps`（通用 Hook 的 `deps` 由调用方传入并在内部展开，无法被静态规则展开；已附原因注释）。

构建产物（`trailingSlash: false`）：

```text
web/out/
├─ index.html          受保护分组 (app) 的根路由页（AppShell + 管理台入口页）
├─ login.html          /login 登录页
├─ 404.html            Next 默认 404
├─ _next/static/...    本地 JS / CSS / 字体等静态资源（chunk、media）
└─ ...                 RSC 预取所需的数据文件
```

- 无 `server.js` / `standalone` 等 Node 服务端产物。
- `npm run dev` 仅用于本地调试界面（Next 开发服务器不托管 `/api`，数据页需配合真实 `httpx-server` 的同源托管访问）。
- 每次修改前端代码后需重新 `npm run build`，产出最新的 `web/out/`。

## 3. 部署方式（Rust 同源托管）

1. 在 `new/` 根目录构建前端：`cd web; npm ci; npm run build`。
2. 从 `new/` 根目录启动 `httpx-server`（默认 `staticDir=./web/out`），或显式传 `--static-dir web/out`。**不需要**启动 `next start` / `next dev` 或任何 Node 进程。
3. 所有 API 调用均为同源相对路径 `/api/...`（`credentials: "same-origin"`），构建期没有硬编码主机/端口，无 CORS 需求。
4. 客户端路由（App Router）依赖服务端回退：非 `/api` 的未命中路径返回 `out/index.html`，由浏览器端 Next 路由解析路径并渲染对应页面（`/`、`/instances`、`/config` 等深链刷新可用）。
   - 本构建 `trailingSlash: false` 时静态导出产物为 `login.html`（而非 `login/index.html`）。直接访问 `/login` 时，Rust 静态处理器应先尝试 `<path>.html`（`/login` → `login.html`）再回退 `index.html`；否则回退 `index.html` 后由客户端路由按 `/login` 解析亦可工作。WP-11 联调时确认其一。
5. 运行时页面、样式、脚本、图标全部来自 `web/out/` 本地文件；浏览器 Network 不应出现任何外部域请求。

## 4. 目录结构

```text
web/
├─ package.json          scripts: dev / build / typecheck / lint；依赖 next/react/react-dom + TS/@types + ESLint 相关 devDependencies（eslint、eslint-config-next）
├─ package-lock.json     锁文件（npm ci 依据）
├─ next.config.ts        output: "export"、images.unoptimized、trailingSlash: false、reactStrictMode: true
├─ eslint.config.mjs     ESLint 9 flat config（core-web-vitals + typescript）
├─ tsconfig.json         strict、noUncheckedIndexedAccess、noUnusedLocals/Parameters、@/* → src/*
├─ next-env.d.ts         Next 类型声明（由 Next 维护）
└─ src/
   ├─ app/
   │  ├─ layout.tsx      根布局：<html lang="zh-CN">、metadata、AuthProvider、ToastProvider、globals.css
   │  ├─ globals.css     设计变量 + 按钮/表单/卡片/表格/徽标/提示条/弹窗/Toast/外壳/登录页样式
   │  ├─ login/
   │  │  ├─ layout.tsx   登录页 metadata（title: 登录）
   │  │  └─ page.tsx     登录页（表单、字段校验、401 剩余次数、429 封禁倒计时/永久封禁）
   │  └─ (app)/
   │     ├─ layout.tsx   受保护分组布局：AppShell 会话守卫 + 外壳
   │     └─ page.tsx     根入口页（FE-0 minimal authenticated landing：真实会话用户名 + 各管理路由入口卡片；WP-FE-1 在此路由上扩展为正式总览仪表盘）
   ├─ lib/
   │  ├─ types.ts        api-contract.md 全量 DTO、错误信封、枚举常量
   │  ├─ api.ts          apiFetch、ApiClientError、全局 401 回调、查询串、各资源端点封装
   │  ├─ auth.tsx        AuthProvider / useAuth（user、csrfToken、expiresAt 仅内存；认证代际 epoch 丢弃过期会话探测）
   │  ├─ polling.ts      usePolling（立即执行、防重入、隐藏暂停、清理、reload）
   │  └─ format.ts       字节/速率/耗时/时长/本地时间/倒计时/方法/状态/封禁/审计中文映射
   └─ components/
      ├─ AppShell.tsx    侧边导航（7 项 + 当前项高亮）+ 顶栏（当前用户 + 退出登录）+ 会话守卫
      ├─ ErrorBanner.tsx 错误提示条（中文消息 + 字段明细 + 重试/关闭）
      ├─ StatusBadge.tsx 状态徽标（tone + dot）
      ├─ Toast.tsx       ToastProvider / useToast（success / error / info）
      ├─ ConfirmDialog.tsx 二次确认对话框（Portal、焦点循环、Esc、遮罩、loading）
      ├─ CopyButton.tsx  剪贴板复制（clipboard 失败降级 execCommand，仍失败显示手动复制提示）
      └─ Spinner.tsx     加载指示器
```

## 5. 路由现状与后续工作包

| 路径 | 现状 |
|---|---|
| `/login` | WP-FE-0 已交付：登录表单（不套 AppShell，不展示任何业务数据、不提示默认口令） |
| `/` | FE-0 minimal authenticated landing（已获 SE 范围裁决）：AppShell + 来自 AuthContext 的真实会话用户名 + 总览/实例/配置/指标/日志/审计/封禁的导航入口卡片；无 mock/演示数据。产出 `out/index.html`。WP-FE-1 extends this route into the full overview dashboard（正式总览页） |
| `/instances`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans` | 侧边导航已指向；页面由 WP-FE-1 / FE-2 / FE-3 在 `src/app/(app)/` 下新增。在对应页面落地前访问会进入 Next 404 |

新增页面只需在 `src/app/(app)/<route>/page.tsx` 写客户端组件（`"use client"`），会自动套用 `(app)/layout.tsx` 的 AppShell 会话守卫与外壳。

## 6. 在后续页面中复用

### 6.1 API 客户端（`src/lib/api.ts`）

```ts
import { ApiClientError, getErrorMessage, getErrorDetails, instancesApi } from "@/lib/api";
import { useAuth } from "@/lib/auth";

const { csrfToken } = useAuth();
const list = await instancesApi.list();                       // GET /api/instances（Cookie 自动携带）
const created = await instancesApi.create(values, csrfToken); // POST，自动带 X-CSRF-Token
```

- `apiFetch<T>(path, { method, body, csrfToken, signal, skipAuthHandler, headers })`
  - 只接受 `/api/` 开头的同源相对路径；`credentials: "same-origin"`、`cache: "no-store"`。
  - `body !== undefined` 时自动 `JSON.stringify` 并设置 `Content-Type: application/json`；`csrfToken` 非空时写入 `X-CSRF-Token`。
  - `204` / 空体返回 `undefined`；成功响应必须是合法 JSON，否则抛 `INVALID_RESPONSE`。
  - 非 2xx 解析 `{"error":{code,message,details?}}` 抛 `ApiClientError`；登录 401/429 额外解析顶层 `failedCount/remainingAttempts/ban`。
  - 网络不可达 → `status=0, code="NETWORK_ERROR"`；`AbortSignal` 取消 → `code="ABORTED"`；5xx 无 JSON 信封时回退为可读中文提示。
- `ApiClientError` 字段：`status`、`code`、`message`、`details?: ErrorDetail[]`、`raw`、`failedCount?`、`remainingAttempts?`、`ban?: BanInfo`；辅助函数 `isApiClientError`、`isAbortError`、`getErrorMessage(error, fallback?)`、`getErrorDetails(error)`。
- **401 全局处理**：除 `authApi.login` / `authApi.session` / `authApi.logout` / `healthApi.get` 外，任何 API 返回 401 都会调用 AuthProvider 注册的全局回调 → 清空内存登录态 → AppShell 重定向 `/login` 并提示「登录状态已失效，请重新登录」。因此页面无需各自处理 401 跳转；轮询中的 401 同样生效。
- 端点分组（均返回对应 DTO 的 Promise）：
  - `authApi.login(body)` / `authApi.session()` / `authApi.logout(csrfToken)`
  - `healthApi.get()`
  - `instancesApi.list()` / `get(id)` / `create(body, csrf)` / `update(id, patch, csrf)` / `remove(id, csrf)` / `start(id, csrf)` / `stop(id, csrf)` / `rotateToken(id, csrf)`
  - `configApi.get()` / `update(patch, csrf)`
  - `bansApi.list()`
  - `metricsApi.snapshot(instanceId?)` / `history({ metric, range?, instanceId? })`
  - `logsApi.list(query?)`、`auditApi.list(query?)`
  - `buildQueryString(params)` 会跳过 `undefined`/`null`/空字符串并编码键值。

### 6.2 认证上下文（`src/lib/auth.tsx`）

```ts
const {
  user, csrfToken, expiresAt, loading,
  sessionError, sessionNotice,
  login, logout, refreshSession, clearSessionNotice,
} = useAuth();
```

- `user`、`csrfToken`、`expiresAt` 只存在于 React 内存状态中；**绝不**写入 `localStorage` / `sessionStorage` / IndexedDB / Cookie / URL（会话 Cookie 是服务端下发的 HttpOnly Cookie，JS 不可读）。
- `AuthProvider` 挂在根布局，挂载时调用一次 `refreshSession()`；`AppShell` 在首次挂载与每次路径变化时再次调用（并发调用复用同一在途请求）。
- **认证代际（epoch）**：`AuthProvider` 内部维护 `authEpochRef`。`applySession()`、`clearSession()` 每次实际改写认证状态时递增；`login()` 成功（成功返回后立即递增一次，并在 `applySession` 中再次递增）与 `logout()`（入口与 `finally` 清态各递增一次）也会递增并使旧的探测失效。
- `refreshSession()`：在发请求前捕获当前 epoch。
  - 200 → 仅当 epoch 未变时写入内存态并返回 `true`；
  - 401 → 仅当 epoch 未变时清空内存态并返回 `false`（若此前已登录则设置 `sessionNotice`）；
  - 网络/5xx → 仅当 epoch 未变时保留已有 `user`、设置 `sessionError` 并返回是否仍有用户；
  - **过期会话探测结果被丢弃**：探测在途期间若发生 `login` 成功、`logout`（入口或清态）或全局 401 清态，epoch 已递增，旧探测迟到的 200 / 401 / 网络错误不调用 `applySession` / `clearSession` / `setSessionError` / `setSessionNotice` / `setLoading`，不写任何状态或提示，只返回当前真实登录态（`userRef.current !== null`）。
  - `finally` 仅当 `refreshPromiseRef.current === promise`（本次探测仍是当前在途探测）时才清空引用并 `setLoading(false)`；被 `login` / `logout` / 全局 401 解除复用的旧 Promise 收尾时不会清掉新探测的引用，也不会提前结束新探测的 `loading`。`loading` 仅在首次探测结束前为 `true`。
- `login(username, password)`：成功后立即递增 epoch 并解除旧的探测复用（`refreshPromiseRef = null`），再经 `applySession` 再次递增 epoch 并写入内存态；因此此前挂起的会话探测即使随后返回 401（或 200/网络错误）也被忽略，刚登录的会话不会被清掉。成功返回 `LoginResponse`；失败抛出 `ApiClientError`（由登录页处理 401/429），不改变认证代际。
- `logout()`：入口即递增 epoch 并解除探测复用，调用 `POST /api/auth/logout`（带内存中的 CSRF）；`finally` 中 `clearSession()` 再次递增 epoch 并清空内存态（无论请求结果如何），随后即使旧会话探测返回 200 也不会恢复登录态。AppShell 随后 `router.replace("/login")`。
- `AppShell` 守卫：`loading` → 全屏「正在验证登录状态…」；未登录 → 不渲染 `children` 并跳转 `/login`；会话探测网络/5xx 失败 → 显示错误面板与「重试 / 前往登录页」按钮；仅当 `user` 存在时渲染受保护内容。

### 6.3 轮询（`src/lib/polling.ts`）

```ts
const { data, error, loading, refreshing, lastUpdatedAt, reload } = usePolling(
  () => instancesApi.list(),
  [],            // 依赖（如筛选条件 instanceId）
  5000,          // 默认 5000ms
  { enabled: autoRefresh },
);
```

- 挂载/依赖变化立即请求（`immediate` 默认 true）；`setInterval` 轮询；页面隐藏时暂停（`pauseWhenHidden` 默认 true），恢复可见时立即刷新一次。
- 在途去重：定时器与手动 `reload()` 不会产生并发重复请求；`reload()` 返回的 Promise 请求落定后 resolve（不 reject）。
- 卸载 / 依赖变化时清理定时器与监听，并丢弃旧请求的迟到结果。
- 失败保留旧 `data`，新错误写入 `error`（成功后清空）；401 由 API 层全局跳转处理。
- `enabled: false` 只暂停自动轮询，手动 `reload()` 仍可发起请求。
- `loading` 仅在「尚无数据且请求在途」时为 true；`refreshing` 表示任意请求在途；`lastUpdatedAt` 为最近成功更新的本地毫秒时间戳。
- 依赖变化时保留上一次数据直到新数据返回；新请求失败时旧 `data` 保留、`error` 更新。

### 6.4 Toast 与公共组件

```tsx
import { useToast } from "@/components/Toast";
const toast = useToast();
toast.success("实例已启动");
toast.error(`保存失败：${getErrorMessage(error)}`);
// 也可 toast.show(message, { kind, durationMs })、toast.info(...)、toast.dismiss(id)
```

```tsx
<ErrorBanner
  title="加载失败"
  message={getErrorMessage(error)}
  details={getErrorDetails(error)}
  onRetry={() => void reload()}
  retrying={refreshing}
/>
<StatusBadge tone={instanceStateTone(state)} dot>{instanceStateLabel(state)}</StatusBadge>
<CopyButton text={instance.tunnelToken} label="复制令牌" />
<Spinner size={18} label="加载中…" />  {/* 按钮内用 <Spinner size={14} decorative /> */}
<ConfirmDialog
  open={confirmOpen}
  title="删除实例"
  message="删除后不可恢复，确定继续吗？"
  tone="danger"
  confirmLabel="确认删除"
  loading={deleting}
  onConfirm={() => void handleDelete()}
  onCancel={() => setConfirmOpen(false)}
/>
```

- `ToastProvider` 已挂在根布局，页面直接 `useToast()`。默认 4.5s 消失，错误 8s，最多同时 4 条；`bottom-right` 展示。
- `ConfirmDialog`：Portal 渲染到 `body`；打开聚焦对话框，Tab 焦点循环，Esc / 点击遮罩取消（`loading` 时忽略），关闭恢复原焦点；背景滚动锁定。
- `CopyButton`：`navigator.clipboard.writeText` 失败时回退到隐藏 textarea + `execCommand("copy")`，仍失败时在按钮旁显示可见降级提示（请手动选择文本复制）。

### 6.5 格式化与标签映射（`src/lib/format.ts`）

- 数值：`formatInt` / `formatNumber(v, digits?)` / `formatDecimal` / `formatPercent` / `formatRate`（`/s`）。
- 字节/耗时/时长：`formatBytes`（B/KB/MB/GB/TB，1024 进制）、`formatBytesRate`、`formatMs`（ms/s 自动）、`formatDuration`（uptime，中文单位）。
- 时间/倒计时：`formatDateTime`（本地 `YYYY-MM-DD HH:mm:ss`）、`formatTime`、`formatUnixSeconds`、`formatCountdown`（`mm:ss`，满 1 小时 `hh:mm:ss`）、`remainingSecondsUntil`。
- 映射：`methodLabel` / `formatMethod`、`instanceStateLabel` / `instanceStateTone`、`logLevelLabel` / `logLevelTone`、`banStatusLabel` / `banStatusTone`（计数中 / 1 分钟封禁中 / 10 分钟封禁中 / 永久封禁 / 已到期）、`auditActionLabel` / `auditResultLabel` / `auditResultTone`、`shortenId`。
- 常量：`INSTANCE_STATE_LABELS`、`LOG_LEVEL_LABELS`、`BAN_STAGE_LABELS`、`AUDIT_ACTION_LABELS`、`AUDIT_RESULT_LABELS`、`HTTP_METHOD_LABELS`。

### 6.6 样式复用（`src/app/globals.css`）

- 页面：`.page-header`、`.page-heading`、`.page-title`、`.page-subtitle`、`.page-actions`、`.toolbar`、`.toolbar-spacer`。
- 卡片/统计：`.card`、`.card-header`、`.card-title`、`.card-subtitle`、`.card-body`、`.card-footer`、`.stat-grid`。
- 按钮：`.btn` + `.btn-primary` / `.btn-secondary` / `.btn-danger` / `.btn-ghost`、`.btn-sm` / `.btn-lg` / `.btn-block`。
- 表单：`.field`、`.field-label`、`.field-hint`、`.field-error`、`.field-required`、`.input`、`.select`、`.textarea`、`.checkbox`、`.form-grid`（`.field-span-2`）、`.form-actions`。
- 数据展示：`.table-wrap`、`.table`、`.cell-actions`、`.badge` / `.badge-{neutral,success,warning,danger,info,muted}`、`.empty-state`（`-icon/-title/-text`）。
- 提示：`.alert` + `.alert-info/success/warning/error`、`.error-banner`、`.spinner`、`.toast-*`、`.modal-*`。
- 工具：`.stack`、`.row`、`.spacer`、`.divider`、`.mono`、`.muted`、`.nowrap`、`.text-right`、`.sr-only`。

> 后续页面的专属样式可放在各自页面的 CSS Module 或 `globals.css` 追加；WP-FE-0 的 `globals.css` 已覆盖通用骨架。

## 7. 安全约束

- **无默认凭据**：源码、`web/out/` 构建产物与静态 JS 中不包含默认管理员口令；登录页不展示账号提示或默认口令。管理员凭据只存在于服务端。
- **仅内存敏感状态**：`user` / `csrfToken` / `expiresAt` 保存在 React 状态；不使用 `localStorage`、`sessionStorage`、IndexedDB、`document.cookie` 或 URL 参数存储任何口令、会话 ID、CSRF token、实例令牌。
- **同源相对请求**：`apiFetch` 拒绝非 `/api/` 开头的路径；不硬编码主机/端口/外部 API 域名；不启用 CORS、不做 JSONP。
- **无外链资源**：系统字体栈；无 Google Fonts / CDN / 远程脚本 / 远程图片；图标全部为组件内联 SVG；CSS 中仅有一处内联 `data:image/svg+xml` 的 select 箭头。
- **登录保护**：提交期间禁用按钮并防重入；空用户名/空密码在前端拦截（不发请求、不计失败次数）；401 显示剩余尝试次数；429 按 `retryAfterSeconds`（缺省回退 `lockedUntil`）本地倒计时，到期后仅恢复可提交、不自动重试；永久封禁显示「已永久封禁」并说明封禁期间正确密码也无法登录。
- **受保护内容不泄露**：AppShell 在会话未确认前不渲染子页面；401 清空内存态并跳转登录页。

## 8. 与 `api-contract.md` 的对应关系

`src/lib/types.ts` 按 `docs/api-contract.md` v1.0 定义：通用错误信封、登录/会话/健康检查、Instance 及创建/更新请求、ConfigView、BansResponse、全部指标快照（启用/关闭可辨识联合）与历史响应、日志与审计查询/响应 DTO。字段名、可空性与枚举与契约一致；契约后续只允许追加可选字段（`MetricsTotals` 等映射类型带索引签名以兼容追加键）。
