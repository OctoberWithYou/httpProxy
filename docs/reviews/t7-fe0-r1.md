# Review Record — t7 · WP-FE-0 架构一致性评审（Next.js 静态导出、鉴权壳与类型契约）· round 1

| 项 | 内容 |
|---|---|
| 被评审任务 | `t5` WP-FE-0 Next.js 脚手架、静态导出、API 客户端、登录页与 AppShell（owner：frontend） |
| 评审任务 | `t7`（FE-0 架构一致性评审，kind=review，round 1；reviewer：SE，attempt `927b9be5-8e35-48f3-b602-c7a9519e037d`） |
| 评审日期 | 2026-12-20 |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（Code Quality Bar FE-01…FE-10/DQ + 三签：owner 自检 → SE review → TSE 验证 → PM 最终签署） |
| 被评快照 | `new/web/**` 源码：`package.json`、`package-lock.json`、`next.config.ts`、`tsconfig.json`、`eslint.config.mjs`、`next-env.d.ts`、`README.md`、`src/app/**`、`src/components/**`、`src/lib/**`（`src` 共 2,852 行 TS/TSX；`web/out` 为本次 SE 复跑构建产物） |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；评审未修改任何 frontend 实现文件（仅新增本记录与更新 `review-log.md`） |

## 1. 结论

- **SE 架构/质量 review（round 1）：`verdict = needs_revision`（不通过，退回修复后 round 2 复审）。**
- FE-0 交付主体质量高：静态导出、typecheck、lint（零 warning）、生产构建全部通过；`web/out` 28 文件纯静态、无 Node 服务端产物、无外链资源、无默认口令；DTO/API 客户端、AuthContext 基本设计、登录页/AppShell/公共组件/轮询 Hook 的文档、可读性、命名、a11y 与秘密保护整体达标；范围裁决项 `(app)/page.tsx` 与 `web/eslint.config.mjs` 已按要求落实。
- **阻断通过的唯一 finding**：
  - **F-01（medium）** `src/lib/auth.tsx` 的 `refreshSession()` 没有任何认证代际/epoch 保护：一个在**登录或登出之前**发出的在途会话探测，若在更新的认证状态变更之后才返回，会按旧结果覆盖新状态——登录成功后迟到的 401 会把刚建立的会话清空并提示「登录状态已失效」；登出完成后迟到的 200 会把用户重新置为已登录。属认证地基的并发时序缺陷，影响 FE-1…FE-3 全部受保护页面与 E2E 稳定性，必须修复并复审。
  - **F-02（low）** `web/README.md:63` 目录树摘要仍写 `scripts: dev / build / typecheck；依赖仅 next/react/react-dom + TS/@types`，遗漏已交付的 `lint` 脚本与 ESLint devDependencies，与同文件 §1/§2 及 `package.json` 不一致（DQ-02 文档同步）。
- 按三签门禁：F-01（medium）未关闭前 SE 不签 `pass`；TSE 验证门未启动、PM 未签署；Gate = **NOT PASSED**。**FE-1/2/3 页面开发与联调在 round 2 SE `pass` 前不放行**（本结论是 FE 后续页面的架构闸门）。修复后新建 `t7-fe0-r2.md` 复审，不覆盖本记录。

## 2. 评审方法与实测证据

- 方式：逐文件阅读 `web/src/lib/**`（types、api、auth、polling、format）、`src/app/**`（根布局、登录布局/页面、受保护布局/根入口页）、`src/components/**`（AppShell、ConfirmDialog、Toast、CopyButton、ErrorBanner、StatusBadge、Spinner）、配置文件（package.json、package-lock 存在、next.config.ts、tsconfig.json、eslint.config.mjs）与 `web/README.md`；模式扫描；独立执行 `typecheck/lint/build` 并检查 `web/out` 产物；`origin` 边界检查。未启动后端/浏览器，UI 运行时行为（倒计时、焦点循环、a11y 树、真实 API 联调）留待 TSE/QA 浏览器 E2E 验证（不属本次静态评审结论）。
- 实测命令与结果（`D:\proxy\new\web`，Node v24.13.0、npm 11.6.2）：

| 检查 | 命令 | 结果 |
|---|---|---|
| 类型检查 | `npm run typecheck`（`tsc --noEmit`） | exit 0，无诊断；`strict`、`noUncheckedIndexedAccess`、`noUnusedLocals`、`noUnusedParameters`、`noFallthroughCasesInSwitch`、`forceConsistentCasingInFileNames` 均开启 |
| Lint | `npm run lint`（`eslint . --max-warnings=0`） | exit 0，无输出（0 error / 0 warning）；`eslint.config.mjs` = ESLint 9 flat config + `eslint-config-next/core-web-vitals` + `eslint-config-next/typescript`，忽略 `.next/out/node_modules/next-env.d.ts` |
| 生产构建/静态导出 | `npm run build`（`next build`，Next.js 16.5.3 Turbopack） | exit 0；`Compiled successfully`；路由 `/`、`/_not-found`、`/login` 全部 `○ (Static)` 预渲染 |
| 静态产物 | 检查 `web/out/**` | 28 文件、710,841 bytes；`out/index.html`（9,025B）、`out/login.html`（9,122B）、`out/404.html`（8,607B）存在；`_next/static` 15 文件 646,743B；无 `server.js`、无 `standalone`；`index.txt`/`login.txt`/`_not-found.*`/`__next._tree.txt` 为 RSC 预取数据 |
| 默认口令扫描 | `Get-ChildItem out -Recurse -File \| Select-String -Pattern 'Liang12123' -SimpleMatch` | **0 命中**；源码 `web/src/**`、`README.md` 亦无该字面量（`Liang12123` 仅存在于 `tests/common/config.py` 测试输入与 selftest 夹具，不在前端） |
| 外链扫描 | HTML `src/href` 绝对 URL、CSS `@import`/`url(http…)`、HTML 中 `http(s)://` 字符串、JS 中 `fonts.googleapis/cdn./unpkg.com/jsdelivr/Liang12123` | HTML 外部引用 0（index/login/404）；CSS 外链 0（仅 `globals.css:437` 一处内联 `data:image/svg+xml` 的 select 箭头）；HTML 中 http(s) URL 0；JS 扫描命中 0；全部资源本地打包 |
| 依赖树 | `npm ls --depth=0` | exit 0；顶层 next@16.5.3、react@19.3.1、react-dom@19.3.1、typescript@5.9.3、@types/node@24.19.5、@types/react@19.3.4、@types/react-dom@19.3.0、eslint@9.39.5、eslint-config-next@16.5.3（另有 npm 报告的 extraneous 可选传递包，仅 node_modules 状态，不影响源码/构建） |
| 模式扫描（`src/**/*.ts(x)`） | localStorage/sessionStorage/indexedDB/document.cookie/dangerouslySetInnerHTML/console./debugger/TODO/FIXME/XXX/HACK/@ts-ignore/@ts-expect-error/`any`/eval/new Function/http(s) URL | 仅命中：`api.ts:10`、`auth.tsx:7` 注释中的「不写入 localStorage…」说明；`polling.ts:173` 一处带原因注释的 `eslint-disable-next-line react-hooks/exhaustive-deps`；无 TODO/FIXME/占位/调试残留/`any`/`@ts-ignore`/`dangerouslySetInnerHTML`/`eval`；无真实秘密 |
| `origin` 边界 | `git -C D:\proxy\origin status/rev-parse/diff` | status 空、diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变 |

## 3. 逐项评审结论（FE-0 合同 + quality-gate FE-01…FE-10）

| 检查项 | 结论 | 依据 |
|---|---|---|
| FE-01 TypeScript 严格/typecheck | **通过** | `tsconfig.json` strict + noUncheckedIndexedAccess + noUnusedLocals/Parameters + noFallthroughCasesInSwitch + forceConsistentCasingInFileNames + isolateModules + noEmit；`tsc --noEmit` exit 0；`allowJs:false`；全源码无 `any`/`@ts-ignore`/`@ts-expect-error`。`skipLibCheck:true` 与 `incremental` 为常规优化，非质量缺口 |
| FE-02 Lint 零 warning | **通过** | `lint` 脚本存在且为 `eslint . --max-warnings=0`，exit 0 零输出；ESLint 9.39.5 + flat config 合理，仅忽略生成物；唯一 `eslint-disable`（`polling.ts:173`）有充分原因注释（调用方 deps 无法静态展开；内部依赖已显式列出），符合 quality-gate「未解释禁用不得有」 |
| FE-03 构建与静态导出/无外链/无秘密 | **通过** | `next.config.ts`: `output:"export"`、`images.unoptimized:true`、`trailingSlash:false`、`reactStrictMode:true`；`next build` exit 0；`out/index.html`/`login.html`/`404.html` + `_next/static` 15 文件；无 Node 服务端产物；无外链引用；`Liang12123` 0 命中（源码/README/`out`/JS）；README 说明 `trailingSlash:false` 下 Rust 静态处理器对 `/login` 先试 `login.html` 再 SPA 回退，WP-11 联调确认，已记录 |
| FE-04 DTO 与 api-contract 单源契约 | **通过（抽查）** | `types.ts` 770 行/全部 DTO 与契约常量：`ErrorCode` 14 项 + 客户端补充码；`User/LoginRequest/LoginResponse/SessionResponse/LoginFailedResponse/BanInfo/LoginBannedResponse/HealthResponse`；`InstanceStatus/Instance/15 可配置字段/InstanceCreate（5 必填+其余可选，tunnelToken 可选）/InstancePatch/ListResponse`；`SERVER_CONFIG_WRITABLE_FIELDS` 15 项（adminBind…metricsStoreTopPaths）、`SERVER_CONFIG_RESTART_FIELDS` 4 项、`SERVER_CONFIG_READONLY_FIELDS` 4 项、`ConfigView.values/effective/pendingRestart/applyMode/readOnly`；`BanRecord/BansResponse`；`MetricsSnapshotEnabled/Disabled` 可辨识联合、`MetricsTotals/Deltas/Rates/Trends/...`、`MetricsHistoryQuery/Response`、`LogsQuery/LogsResponse`、`AuditQuery/AuditResponse`、`AUDIT_ACTIONS` 12 项。字段名/可空性/枚举与 `docs/api-contract.md` v1 抽查一致；无 `any`；说明注释齐全。全量逐字段运行时联调属 WP-11/M3，本评审确认类型层契约齐全可供 FE-1…3 直接使用 |
| FE-05 秘密存储/默认口令边界 | **通过** | `user/csrfToken/expiresAt` 仅 React 内存状态（`auth.tsx`）；源码无 localStorage/sessionStorage/indexedDB/document.cookie；`api.ts` 仅 `credentials:"same-origin"`（HttpOnly 会话 Cookie 由浏览器管理），`cache:"no-store"`；`apiFetch` 仅接受 `/api/` 开头相对路径；源码/README/构建产物无默认口令字面量；登录页不提示默认账号/口令；tunnelToken 注释明确仅内存展示；README §7 安全约束准确描述（唯一需补的是 F-01 并发语义的说明与实现） |
| FE-06 API 客户端单源 | **通过** | `api.ts`：`apiFetch<T>` 统一 JSON 编码、错误信封解析（`error.code/message/details`）、非 JSON 错误回退中文提示、网络错误→`NETWORK_ERROR`、`AbortSignal`→`ABORTED`、204/空体→undefined、401 全局回调（`login`/`session`/`logout`/`health` 显式 `skipAuthHandler`）；`X-CSRF-Token` 仅在调用方传入非空 csrfToken 时附加于写请求；`ApiClientError`（status/code/message/details/raw/failedCount/remainingAttempts/ban）+ `getErrorMessage/getErrorDetails/isApiClientError/isAbortError`；`buildQueryString` 跳过 undefined/null/空串并编码；端点封装覆盖 auth/health/instances(list/get/create/update/remove/start/stop/rotateToken)/config(get/update)/bans/metrics(snapshot/history)/logs/audit；路径参数 `encodeURIComponent`；无硬编码主机/端口/外域 URL；注释完整、命名清晰、无重复请求层 |
| FE-07 登录页/AppShell/AuthContext/轮询/公共组件 | **基本通过（AuthContext 并发时序见 F-01）** | 登录页：可访问 label/htmlFor、`type=password`、`autoComplete`、空用户名/空密码前端拦截不发请求、`submittingRef`+按钮/输入禁用防重、401 显示剩余次数、429 优先 `retryAfterSeconds` 回退 `lockedUntil` 本地倒计时（250ms tick）、永久封禁明确文案与「正确密码也无法登录」说明、到期仅恢复可提交不自动重试、会话提示；AppShell：7 项导航（总览/实例/配置/指标/日志/审计/封禁）+ 路径高亮 + `aria-current`、真实用户名 + 退出登录带 CSRF、首次挂载/路径变化 `refreshSession`、`loading` 时不渲染子页、未登录仅重定向/错误重试面板不渲染受保护内容、`sessionError` 网络/5xx 重试、skip link + `main#main-content`；`usePolling`：默认 5000ms、立即执行、在途复用防重入、代际丢弃旧响应、页面隐藏暂停/可见补刷、卸载清理、手动 `reload()`、失败保留旧数据（原因注释充分；eslint-disable 合规）；`ConfirmDialog`：Portal、`role=dialog/aria-modal`、`aria-labelledby/describedby`、打开聚焦/关闭恢复、Tab 焦点循环、Esc/遮罩取消、loading 锁定、滚动锁；`Toast`：最多 4 条、success/error/info、role/aria-live、手动关闭、卸载清定时器；`CopyButton`：clipboard→execCommand 降级→仍失败 `role=alert` 可见提示、卸载清定时器、空文本禁用；`ErrorBanner/StatusBadge/Spinner` 语义化且文档齐全。**缺陷**：`AuthContext` 无认证代际保护，见 F-01 |
| FE-08 可访问性/加载空错误态 | **通过（静态核对）** | 表单 label/`aria-invalid`/`aria-describedby`/`role=alert`；导航 `nav`/`aria-label`/`aria-current`；对话框焦点管理与 Esc；skip-link + `main tabIndex=-1`；装饰性 SVG 统一 `aria-hidden`+`focusable=false`；Spinner 非装饰有 `role=status`+`aria-label`，装饰时隐藏；按钮加载态有文字；登录/会话探测/错误重试/空状态样式均有；`html lang="zh-CN"`、metadata/viewport；全局 CSS 含 focus-visible 等（静态审阅，不含浏览器实测结论）。运行时键盘/焦点/倒计时行为由 TSE/QA Playwright 在后续验证 |
| FE-09 命名/组件拆分/注释/无 TODO 占位/README/范围裁决 | **基本通过（README 低风险文档不一致见 F-02）** | `lib/`（纯类型/纯函数/状态/Hook）与 `components/`、`app/` 路由边界清晰；文件与导出命名一致（`usePolling`、`ApiClientError`、`AuthProvider/useAuth`、`ToastProvider/useToast`、`ConfirmDialog` 等）；全部模块有模块级 docstring，公共类型/Props/接口字段/函数均有 JSDoc/行内说明，复杂逻辑（401 回调注册、轮询代际与在途、聚焦管理、倒计时相对/绝对时间优先、clipboard 降级、`useSyncExternalStore` SSR/水合）有「为什么」注释；无 TODO/FIXME/占位/死代码/注释代码/调试输出；`(app)/page.tsx` 为 SE 批准的最小真实入口页：经 `(app)/layout.tsx` 套 AppShell、真实 `useAuth().user.username`、7 个路由入口卡片、无 mock/假数据/`Under construction`/占位/TODO，注释为设计说明（WP-FE-1 扩展为正式总览），符合范围裁决；未用复制/改名 HTML 绕过根路由；`web/eslint.config.mjs` 已交付。README 234 行内容详实（环境/安装校验构建/部署/目录/路由现状/复用指南/安全/契约对应），**缺陷**：§4 目录树 `package.json scripts` 行遗漏 `lint` 与 ESLint devDeps（F-02） |
| FE-10 依赖/版本/文档同步 | **通过（除 F-02）** | `package.json` 运行时依赖仅 next@16.5.3/react@19.3.1/react-dom@19.3.1；devDependencies 仅 TS/@types/ESLint 相关；`engines.node >=20.9.0`；README 环境版本与 package.json 一致（Next 16.5.3、React 19.3.1、TS 5.9.3、ESLint 9.39.5、@types 版本）；`package-lock.json` 存在并由 owner `npm ci` 验证；无 UI 库/图表库/字体包；`out` 资源全部本地；`web/eslint.config.mjs` 与 `next-env.d.ts`、`tsconfig` 已按 Next 16 配置；root `README`/WBS 的 WP-11 项由 WP-11 统一更新（不在 FE-0 范围） |

## 4. 结构化 Findings（须修复/回应）

| id | severity | file:line | problem（问题/影响/责任模块） | requiredFix（可执行修复要求） | 状态 |
|---|---|---|---|---|---|
| F-01 | **medium** | `web/src/lib/auth.tsx:99-128`（`refreshSession`）、`135-149`（`login`）、`151-173`（`logout`）；关联 `web/README.md` §6.2 | **AuthContext 在途会话探测缺少认证代际/epoch 校验，迟到响应可覆盖更新的登录/登出状态。** 责任模块：frontend `src/lib/auth.tsx`。`refreshSession()` 用模块级 `refreshPromiseRef` 复用在途探测；`login()`/`logout()` 直接改变认证状态，但没有使此前的在途 `authApi.session()` 失效，`refreshSession` 的 200/401 分支也不检查自己在途期间是否已发生 login/logout。**可发生场景**：① 打开 `/login` 时 AuthProvider 挂载发起的 `GET /api/auth/session` 尚未返回，用户提交 `POST /api/auth/login` 先成功 → `applySession` + 跳转 `/`；随后旧探测返回 401 → `catch` 看到 `hadSession=true` → `clearSession()` + `setSessionNotice("登录状态已失效…")` → 刚登录成功就被踢回登录页（AppShell 在新的路径上调用 `refreshSession` 还会复用同一旧 Promise，扩大命中窗口）。② AppShell 路径变化发起的 `refreshSession` 在途时用户点击退出登录，`POST /api/auth/logout` 完成并清空本地态后，旧探测返回 200 → `applySession` 重新写入用户/CSRF → 登出后又被恢复为已登录（或旧 401 覆盖 logout 的 notice）。影响：登录/登出在慢网络、服务端抖动、自动填充立即提交、E2E 快速操作下出现间歇性失败或「登出后仍显示已登录」的安全观感问题；是 FE-1…FE-3 全部受保护页面的认证地基，属 medium 缺陷，必须修复并复审。 | ① 引入认证代际/epoch（如 `authEpochRef`）：在 `applySession`、`clearSession`、`login` 成功、`logout`（入口与 finally 清态）时递增；`refreshSession` 在发请求前捕获 `epoch`，成功/401/网络错误各分支仅当 `epoch === authEpochRef.current` 时才允许 `applySession`/`clearSession`/`setSessionError`/`setSessionNotice`/`setLoading`；过期探测结果直接忽略（返回当前 `userRef.current !== null`，不写任何状态/提示）。② `finally` 中仅当 `refreshPromiseRef.current === promise`（或 epoch 匹配）才清空引用并 `setLoading(false)`，避免旧探测收尾误清新探测的引用；`login()` 成功后不要误用旧 Promise（可同时 `refreshPromiseRef.current = null`，但必须配合 epoch 防旧响应回写）。③ 更新 `web/README.md` §6.2 说明「过期会话探测结果被丢弃」的语义。④ 在 owner 自检中提供可复现验证：用 deferred/可控 mock 的 `authApi.session()`（或等价最小测试；如需新增测试依赖先与 SE 对齐）覆盖「session 挂起 → login 成功 → session 返回 401 不清态」「session 挂起 → logout → session 返回 200 不恢复」两条时序，断言无状态回写；并附 `npm run typecheck`、`npm run lint`、`npm run build` 复跑 exit 0。 | open |
| F-02 | **low** | `web/README.md:63` | **README 目录树对 `package.json` 的摘要过期**：仍写 `scripts: dev / build / typecheck；依赖仅 next/react/react-dom + TS/@types`，而实际已交付 `lint` 脚本（`eslint . --max-warnings=0`）与 devDependencies `eslint@9.39.5`、`eslint-config-next@16.5.3`，与同文件 §1 表格、§2 命令、§3 说明及 `package.json` 不一致。影响：后续 WP-FE-1/2/3 与 QA 可能误以为无 lint 门禁或遗漏 ESLint 依赖；DQ-02 文档同步项。责任模块：frontend `web/README.md`。 | 将该行改为 `package.json scripts: dev / build / typecheck / lint；依赖 next/react/react-dom + TS/@types + ESLint 相关 devDependencies（eslint、eslint-config-next）`（或与 §1/§2 同口径的表述）；顺带核对目录树中 `src/app/globals.css` 等行与实际一致。 | open |

**其他说明**：无 blocker/high 级别问题；F-01 为唯一阻断 `pass` 的 medium finding，F-02 同批修正。本评审未发现默认口令、外链、`dangerouslySetInnerHTML`、未解释 `any`/`@ts-ignore`/eslint-disable、TODO/占位/死代码或未授权范围变更。

## 5. Gate 记录（FE-0 / t7）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（frontend，t5） | 已提供 | t5 自检报告：Next 16.5.3/React 19.3.1/TS 5.9.3；npm ci/typecheck/lint/build 结果、范围裁决页与 ESLint 配置；SE 已独立复跑 typecheck/lint/build 与产物扫描，结果一致（本评审未执行 npm ci 重装；锁文件存在、node_modules 依赖树可用） |
| SE 代码/架构/质量 review（t7，签 1） | **needs_revision（不通过）** | F-01 medium（AuthContext 在途会话探测竞态）、F-02 low（README 目录树摘要过期）；FE-01…FE-08、FE-10 通过，FE-09 除 F-02 外通过 |
| TSE 验证（签 2） | 未启动 | 按门禁 SE 未 `pass` 前不启动；FE-0 的 UI 运行时行为（登录/封禁倒计时/焦点/跳转/与真实后端联调）由 TSE/QA 在后续阶段用浏览器 E2E 验证，不在本静态评审中代签 |
| PM 最终签署（签 3） | pending | 待 round 2 SE pass → TSE 验证 passed 后签署 |
| Gate 结论 | **NOT PASSED（needs_revision）** | **FE-1/2/3 页面开发在本轮不放行**；F-01/F-02 修复后由 frontend 提交 round 2 自检（含 F-01 并发时序回归证据、typecheck/lint/build 复跑）→ 新建 `t7-fe0-r2.md` 复审（SE pass）→ TSE 验证 → PM 签署 → 再进入 WP-FE-1/2/3 页面开发 |

*Review Record t7 · SE · 2026-12-20（round 1，verdict=needs_revision）；本评审仅新增本记录并更新 `reviews/review-log.md`，未修改 frontend 实现文件、测试资产或 `origin/`。*