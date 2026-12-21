# TSE 验证记录 — WP-FE-2 配置页与指标页（t55 修复后，SE t56 round 2 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-FE-2 配置页与指标页**：`/config` 15 字段全量配置（TLS 成对保存、待重启提示、仅变更 PATCH）与 `/metrics` 指标页（快照/历史/11 分区/自研 SVG 图表/实例筛选/自动刷新）；11 个前端文件（owner：frontend） |
| 评审轨迹 | `t32` WP-FE-2 实现 → `t54` SE round 1 `needs_revision`（F-01 medium：TLS 成对 PATCH 可发单字段；F-02 low：ConfigForm 首屏 loading 恒 false；F-03 low：切换实例/指标/范围时旧缓存/旧错误误展示；见 [`wp-fe2-r1.md`](wp-fe2-r1.md)）→ `t55` repair-round-2 → **`t56` SE round 2 `verdict=pass`**（F-01/F-02/F-03 全部 closed；无新 findings；无回归；[`wp-fe2-r2.md`](wp-fe2-r2.md)）→ **`t66` TSE 独立验证（本记录；attempt 1，attempt_id `cfa8627e-2e25-4894-ac40-9fe21a10170f`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 09:11 +08:00） |
| SE 评审（签 1） | [`wp-fe2-r2.md`](wp-fe2-r2.md)（t56 round 2，2026-12-21 09:00:25）：**`verdict=pass`**；t54 F-01 medium（TLS 成对 PATCH）/F-02 low（首屏 loading）/F-03 low（请求键缓存）全部 **closed**；无新 findings；无回归；WP-FE-2 可进入 TSE 独立验证。SE 独立复跑：typecheck exit 0、lint exit 0（零输出）、build exit 0（9 路由全 Static）、out 65 文件/1,087,720 B（含并行 t60 整合产物）、自检 harness `run-selfcheck.mjs` 39/39、`browser-selfcheck.mjs` 24/24 全过 |
| 被验证快照（11 个 FE-2 文件，SHA-256 前 16 位/大小/mtime） | 相对 t54 仅 4 文件变更：`components/config/configModel.ts` **21,045 B** `a6b764464044ed78…`（mtime 08:37:26）；`components/config/ConfigForm.tsx` **7,234 B** `c5f872531042a82d…`（08:37:38）；`app/(app)/metrics/page.tsx` **10,962 B** `7d5185de822cc317…`（08:39:20）；`components/metrics/metricsModel.ts` **14,749 B** `f47b31228351c779…`（08:38:38）。其余 7 文件与 t54 一致：`app/(app)/config/page.tsx` 1,043 B `dcc9f8272c548c90…`（00:43:58）；`ConfigEditor.tsx` 16,077 B `4ddea5c2ebb53f0b…`（00:43:44）；`config.module.css` 3,631 B `39709c460fcb4e9f…`（00:42:42）；`MetricsPanels.tsx` 35,940 B `dfad0e29da6ef798…`（01:19:51）；`Sparkline.tsx` 2,617 B `c04bf1be70d4a9eb…`（00:46:23）；`TrendChart.tsx` 6,430 B `c743d571afc62896…`（00:46:24）；`metrics.module.css` 8,851 B `ae1019036a74dc57…`（00:47:59）。完整 64 位哈希见 `snapshot-sha256.txt` |
| 快照冻结核对 | **11/11 哈希/大小与 t56 记录一致**；仅上述 4 文件相对 t54 变更；全部 mtime ≤08:39:20 **早于 t56 记录 mtime 09:00:25（无 t56 后未复审改动）**；验证前采集 09:03:10、build 后 09:04:11、最终 09:06:29 三次复核 **11/11 未变**（changed=[] missing=[]）；`crates/` 未涉及，TSE 未改任何 web 源文件 |
| 依赖/配置上下文（未变） | package.json 673 B `02b8f1561ab9…`；package-lock.json 219,808 B `1f29a880caa4…`；next.config.ts `bd6e55bd0e9b…`；tsconfig.json `b7e5696e8048…`；eslint.config.mjs `10f4af02df10…`；lib types.ts `594a95b7e7c2…`/api.ts `b743cd22bf03…`/polling.ts `cd99b98ba84d…`/format.ts `71b2b69953df…`；globals.css `9dc2872b3db4…`——均与 t56 记录一致；**无新依赖、未改 lib/globals/FE-0/FE-1**；并行修复仅 t55 的 4 个 FE-2 文件 |
| 整合 `out` 状态（非 FE-2 改动注明） | TSE 自己 build 后（09:03:56）：**65 文件 / 1,087,962 B**，聚合 SHA-256 **`b45b2818f3bc73858b95c725b72f026b3aaec50a5438dbb0d3dad452ee564f9b`**（manifest `out-sha256.txt`）；`config.html` 9,848 B、`metrics.html` 10,098 B 存在；`index/login/logs/audit/bans/instances/404.html` 均在；**无 server.js / standalone / server 目录**。与 t56 记录的 65 文件/1,087,720 B 差 +242 B（同一日志/审计/bans 等整合页随并行工作区变化；非 FE-2 改动，见 O-2）；TSE build 前 out 已是 65 文件/1,087,962 B（09:02:21） |
| 并行工作区（任务状态，读自 team.json） | 开始时（09:03:10）：t60（WP-FE-3 修复）completed；t65（frontend，关闭 WP-FE-1 F-01 low：PORT_CONFLICT 指引文案）**in_progress**；t61（SE review-round-2）in_progress；t63（backend-core repair-round-2）in_progress。结束时（09:06:29）：t65 **completed**；t61 in_progress；t63 in_progress。t65 只涉及 WP-FE-1，非 WP-FE-2 范围；TSE 未改 web 源文件，只重跑 build 生成 `web/.next`/`web/out` |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t66-fe2/`） |
| 证据目录 | [`evidence/t66-fe2/`](evidence/t66-fe2/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`out-sha256.txt`、`results.txt`、`context-at-start.txt`、`context-at-end.txt`、`00-node-version.*`、`00-npm-version.*`、`00-npm-ls.*`、`01-typecheck.*`、`02-lint.*`、`03-build.*`、`run-selfcheck-output.json`/`run-selfcheck-stderr.txt`、`browser-output.json`/`browser-stderr.log`、`post-build-check.txt`、`static-and-archive-scan.txt`、`source-read-01.txt`、`source-read-01b-configModel-tail.txt`、`source-read-02-ConfigForm.txt`、`source-read-03-metricsModel.txt`、`source-read-03b-metricsModel-selectors.txt`、`source-read-04-page-editor.txt`、`final-check.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-21 | [`wp-fe2-r2.md`](wp-fe2-r2.md)（t56 round 2）：t54 F-01 medium / F-02 low / F-03 low 全部 closed；无新 findings；无回归；可进入 TSE 独立验证 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §2：11/11 快照与 t56 一致、无 t56 后未复审改动；独立复跑 typecheck/lint/build exit 0（9 路由 Static、config.html/metrics.html 存在、无 server.js/standalone、Liang12123 0、无外链/敏感持久化）；独立重跑 `run-selfcheck.mjs` **39/39**、`browser-selfcheck.mjs` **24/24**（Edge headless + 同源严格成对 TLS mock 后端，0 pageerror/0 外部请求）；F-01/F-02/F-03 逐项复核 closed；无阻断 findings |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 09:11（+08:00） | PM 核对 owner 自检（t55）、SE t56 pass、TSE t66 passed 与最终 11 个 FE-2 文件快照；独立只读复核 11/11 哈希与字节数一致（`ok=11 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding；O-1…O-5 为观察/范围限制；TSE 未代签 |
| WP-FE-2 门禁结论 | — | **PASSED（三签齐全，WP-FE-2 正式通过）** | 2026-12-21 09:11（+08:00） | SE pass + TSE passed + PM approved；仅覆盖 /config、/metrics 与相关组件/模型的 11 文件前端门禁（受控同源 mock + 真实浏览器 E2E）；真实 Rust 后端联调留待 WP-11/QA，不代表最终验收 |

## 1. Owner 自检 t55 与 SE t56 评审（签 1）

- **t55 repair-round-2（owner：frontend，completed）** 仅改 4 个 FE-2 文件，针对 t54 三项 findings：
  - **F-01 medium → closed（TLS 成对 PATCH）**：`configModel.ts` `validateAndBuildConfigPatch`（L422-466）先 trim/空串→null/≤1024 校验；`tlsChanged = certValue !== initial.tlsCertFile || keyValue !== initial.tlsKeyFile`；仅当 `!errors.tlsCertFile && !errors.tlsKeyFile && tlsChanged` 时同时写 `patch.tlsCertFile = certValue`、`patch.tlsKeyFile = keyValue`（未变方显式带当前值，清空显式 `null`），`changedCount` 仅按实际变化侧计数；成对/长度错误时两键都不写，`ConfigEditor.tsx` L128-131 遇 errors 非空直接 return 不发请求。
  - **F-02 low → closed（首屏 loading）**：`ConfigForm.tsx` L46-54 删除恒 false 的 `pollLoading && !pollRefreshing`，改为 `loading = view === null && (pollLoading || pollError === null || (reloading && latestView === null && polledView === null))`；首帧（pollError=null）即 loading，首载失败显示错误条+重试，重试期间 loading，成功 view 非空后 loading=false。
  - **F-03 low → closed（请求键缓存）**：`metricsModel.ts` L64-160 新增 `snapshotRequestKey/historyRequestKey/wrapMetricsRequestError/isKeyedMetricsError/extractCurrentMetricsError/selectSnapshotView/selectHistoryView`；`metrics/page.tsx` L55-127 快照/历史成功与失败均带发起时请求键，渲染用 select 视图：键一致→ready（同键刷新失败保留同筛选旧数据+当前错误条），键不一致/尚无数据且有当前键错误→error（不暴露旧缓存/旧错误），否则 loading；历史另复核回包 metric/range。
  - t55 自检证据归档 `docs/reviews/evidence/t55-fe2-selfcheck/`：`run-selfcheck.mjs` 25,082 B `1190f442576c…`、`browser-selfcheck.mjs` 45,682 B `0c24d83c1a9b…`、输出/日志/README/verification.txt。
- **t56 SE round 2 pass（签 1）**：[`wp-fe2-r2.md`](wp-fe2-r2.md) 确认三项修复正确、t54 F-01/F-02/F-03 全部 closed、无新 findings、无回归；SE 独立复跑 typecheck/lint/build exit 0、9 路由 Static、out 65 文件/1,087,720 B、`run-selfcheck.mjs` 39/39、`browser-selfcheck.mjs` 24/24 全过。TSE 未直接采信文字，独立复跑并阅读实现/测试/证据核对。

## 2. TSE 独立验证（签 2）

### 2.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t56 pass 覆盖的 WP-FE-2 11 文件快照上，TSE 独立完成：
- 快照 11/11 与 t56 一致、全部 mtime 早于 t56 记录、验证前后（含 build 后）11/11 未变；package*/lib/globals 哈希与 t56 一致、无新依赖；来源范围仅 FE-2 11 文件及既有自检证据目录（并行 t60/t65 非 FE-2 改动已注明）；
- 独立复跑 `npm run typecheck`、`npm run lint`（`--max-warnings=0`）、`npm run build` **全部 exit 0**；build 输出 9 路由全 `○ Static`；`out` 65 文件/1,087,962 B（聚合 SHA-256 `b45b2818…`），`config.html`/`metrics.html` 等存在、无 `server.js`/standalone；`Liang12123` 在 out 文本文件 0 命中；HTML 无外部 URL/外链资源；JS 无 `fetch("http…")` 字面量、无外部 script/link/img；11 个源码文件静态扫描 0 命中 TODO/FIXME/console/debugger/eslint-disable/@ts-ignore/dangerouslySetInnerHTML/localStorage/sessionStorage/indexedDB/document.cookie 等；
- 独立重跑归档自检 harness：`run-selfcheck.mjs` **exit 0，total=39 / passed=39 / failed=0**（真实 TS 转译 `configModel.ts`/`metricsModel.ts` 源码）；`browser-selfcheck.mjs` **exit 0，total=24 / passed=24 / failed=0**（真实 Edge headless + 进程内同源严格 TLS 成对 mock 后端/静态服务器，对刚构建的 `web/out`）；**GLOBAL-01 无未捕获 pageerror、GLOBAL-02 无外部请求均 PASS**；F-01/F-02/F-03 逐项复核 closed；
- 核对 t55/t56 代码、文档、证据可复跑性与 SE 结论一致；无阻断 findings；无回归。

**范围限制（如实声明）**：本轮**未做真实 Rust `httpx-server`/`httpx-client` 后端联调**，未启动真实服务端；`target/release/httpx-server.exe`/`httpx-client.exe`（各 123,904 B）虽存在，但本轮未使用，也不作为本 WP 通过依据。WP-FE-2 签 2 的依据是 **受控同源 mock 后端 + 真实浏览器（Edge headless）E2E + 真实 TS 纯函数回归 + 真实 Next 静态构建**；真实后端集成（真实 API/CSRF/TLS/RSC 路由与全页面联调）留待 WP-11/QA 阶段验证。本结论为签 2，不代签 SE/PM；WP-FE-2 须 PM 最终签署（签 3）后方为通过，也不代表 R-xx 或最终验收通过。

### 2.2 验证环境与快照冻结

- 环境：`D:\proxy\new\web`，Windows；Node **v24.13.0**、npm **11.6.2**、Next.js 16.5.3（Turbopack）、TypeScript 5.9.3、ESLint 9.39.5；Edge `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`（存在）；缓存 `playwright-core` 默认路径 `D:\CDriveCache\npm-cache\_npx\b48a3ddefa030334\node_modules\playwright-core\index.mjs`（存在）；不新增项目依赖。
- 快照 11 项：大小/SHA-256/mtime 见首表与 `snapshot-sha256.txt`；与 t56 记录逐项一致；全部 mtime ≤08:39:20 < t56 记录 09:00:25；验证前（09:03:10）、build 后（09:04:11）、最终（09:06:29）三次复核 11/11 未变（`post-snapshot.txt`）。
- 依赖/配置未变：package.json 673 B/`02b8f1561ab9…`、package-lock.json 219,808 B/`1f29a880caa4…`、next.config/tsconfig/eslint、lib 4 文件、globals.css 哈希均与 t56 一致；无新依赖。
- `origin`：前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614`。

### 2.3 独立复跑命令与结果（`D:\proxy\new\web`；日志 `evidence/t66-fe2/`，`results.txt`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 00 | `node --version` / `npm.cmd --version` | **0 / 0** | `v24.13.0` / `11.6.2` | `00-node-version.stdout.log`、`00-npm-version.stdout.log` |
| 00b | 锁定依赖核对（未破坏性重跑 `npm ci`，见 O-1）：`package-lock.json` SHA-256 + `node_modules/.package-lock.json` 对比 + `npm.cmd ls --depth=0` | **0** | package-lock 219,808 B `1f29a880…` 与 t56 一致；`node_modules/.package-lock.json`（lockfileVersion 3）含 351 包，与 lock 共同包版本不一致 **0**、无额外安装键、缺失 61 个键均为可选平台包（如 `@img/sharp-darwin-*`/`freebsd` 等）；`npm ls --depth=0` exit 0（next/react/react-dom 19.3.1/typescript 5.9.3/eslint 9.39.5/eslint-config-next 16.5.3 等；3 个顶层 extraneous 为已有 node_modules 生成物噪声，见 O-1） | `00-npm-ls.stdout.log`、`post-build-check.txt` |
| 01 | `npm.cmd run typecheck`（`tsc --noEmit`） | **0** | 2.4s；仅 npm 脚本头（`> httpx-admin-web@0.1.0 typecheck` / `> tsc --noEmit`），**无诊断** | `01-typecheck.stdout.log/.stderr.log` |
| 02 | `npm.cmd run lint`（`eslint . --max-warnings=0`） | **0** | 9.4s；仅 npm 脚本头（`> eslint . --max-warnings=0`），**0 error / 0 warning**（无 eslint 输出） | `02-lint.stdout.log/.stderr.log` |
| 03 | `npm.cmd run build`（`next build`） | **0** | 7.3s；Next.js 16.5.3 (Turbopack)：`✓ Compiled successfully in 735ms`、`Finished TypeScript in 2.1s`、`✓ Generating static pages using 7 workers (10/10) in 750ms`；**9 条路由全 `○ (Static)`**：`/`、`/_not-found`、`/audit`、`/bans`、`/config`、`/instances`、`/login`、`/logs`、`/metrics` | `03-build.stdout.log`（33 行）/.stderr.log（空） |
| 03b | `out` 核对（脚本/`post-build-check.txt`） | 0 | **65 文件 / 1,087,962 B**、最新 mtime 09:03:56、聚合 SHA-256 `b45b2818f3bc73858b95c725b72f026b3aaec50a5438dbb0d3dad452ee564f9b`；`index.html` 9,342 B、`login.html` 9,122 B、**`config.html` 9,848 B**、**`metrics.html` 10,098 B**、`logs.html` 9,844 B、`audit.html` 9,846 B、`bans.html` 9,844 B、`instances.html` 10,102 B、`404.html` 8,607 B；**无 `server.js`、无 `standalone/`、无 `server/`**；`Liang12123` 在 out 文本文件 0 命中；HTML 外部 URL 0、外部 `src/href` 0、外部 script/link/img 资源 0；JS 中 `fetch("http…")` 字面量 0（仅框架字符串：react.dev/errors、nextjs.org/docs、github.com core-js LICENSE、w3.org 命名空间等） | `out-sha256.txt`、`post-build-check.txt`、`static-and-archive-scan.txt` |
| 04 | `node docs\reviews\evidence\t55-fe2-selfcheck\run-selfcheck.mjs`（纯函数，真实 TS 转译） | **0** | 0.7s；JSON `suite=t55-fe2-selfcheck-pure`、`total=39, passed=39, failed=0`；results 39 项全 `ok=true`；用例 ID 与归档输出完全一致（F01-01…F01-05e 等 20 项 + F03 19 项） | `run-selfcheck-output.json`、`run-selfcheck-stderr.txt` |
| 05 | `node docs\reviews\evidence\t55-fe2-selfcheck\browser-selfcheck.mjs`（Edge headless + 同源 mock） | **0** | 16.6s；JSON `suite=t55-fe2-selfcheck-browser`、`total=24, passed=24, failed=0`；checks 24 项全 `ok=true`（F02-01…04、F01-I1/I1b/I2/I3/I4/I5、F03-M0…M6b、GLOBAL-01/02）；用例 ID 与归档输出完全一致；**GLOBAL-01 pageerror=0、GLOBAL-02 externalRequests=0**；4 条 console error 均为负例故意返回 500 的预期提示；`info` 字段语义见 O-3 | `browser-output.json`、`browser-stderr.log` |
| — | 11 文件静态扫描、归档 harness 哈希/输出对比、快照前后/最终对照 | 0 | 源码非注释行扫描 0 命中（TODO/FIXME/console/debugger/eslint-disable/@ts-ignore/@ts-expect-error/dangerouslySetInnerHTML/innerHTML/eval(/new Function/localStorage/sessionStorage/indexedDB/document.cookie/Storage./fetch("http/mockServer/演示数据）；归档 harness `run-selfcheck.mjs` 25,082 B `1190f442576c…`、`browser-selfcheck.mjs` 45,682 B `0c24d83c1a9b…` 与 t55/t56 记录一致；新输出与归档计数/ID 完全一致；11 文件最终未变 | `static-and-archive-scan.txt`、`final-check.txt`、`post-snapshot.txt` |

### 2.4 F-01 复核（medium，closed）：TLS 成对 PATCH（严格成对 mock 服务端 200/422）

- **实现**（`source-read-01.txt`、`source-read-01b-configModel-tail.txt`、`source-read-04-page-editor.txt`）：
  - `configModel.ts` L422-429 注释明确服务端契约：同一 PATCH 中 TLS 两字段必须成对；只要最终 TLS 成对、校验无错且任一 TLS 值相对初值变化，就把两字段一起写入（未变方显式携带当前规范化值，清空显式 `null`）；两者均未变不写 TLS 字段。
  - L447-466：`certRaw/keyRaw` trim；空串→`null`；`>1024` 分别报错；`(certValue === null) !== (keyValue === null)` 时在缺失侧报「证书文件与私钥文件必须同时填写或同时留空（自动自签）」；`tlsChanged` 基于规范化后的最终值；仅当 `!errors.tlsCertFile && !errors.tlsKeyFile && tlsChanged` 时同时赋值 `patch.tlsCertFile = certValue`、`patch.tlsKeyFile = keyValue`；`changedCount` 按实际变化侧各 +1（TLS 至少 1）。
  - 非 TLS 字段仍最小 PATCH：`adminBind` trim 后不同才写；整数项（adminPort/sessionTtlSeconds/logRetentionDays/auditRetentionDays/metricsIntervalSeconds/metricsRetentionDays/metricsMaxIps/metricsMaxPaths/metricsStoreTopIps/metricsStoreTopPaths）解析后与初值不同才写；`logLevel`/`metricsEnabled` 不同才写；未修改返回 `{}`、changedCount=0、errors 空（L469-513）。
  - `ConfigEditor.tsx` L128-147：`validateAndBuildConfigPatch` → `setFieldErrors(errors)`；`errors` 非空直接 return（**不发请求**）；`changedCount===0 || Object.keys(patch).length===0` 不请求；否则 `await configApi.update(patch, csrfToken)` → `onSaved(updated)`。
- **纯函数实测（39/39）**：F-01 20 项全部通过——只改 cert→`{tlsCertFile:'a2',tlsKeyFile:'b'}`；只改 key→`{tlsCertFile:'a',tlsKeyFile:'b2'}`；同时改→两新值；同时清空→显式两键 `null`；初始 null,null 同填→两字符串；初始 null,null 只填 cert 或只填 key→缺失侧成对错误、无 TLS 字段、changedCount=0；初始 a/b 只清 cert、只清 key、改 cert 清 key、长度 1025→错误且无 TLS 字段；只改 logLevel→`{logLevel:'debug'}`；改 metrics 两字段→仅两字段；未修改→`{}`；初始 a/b 只改 logLevel→仅 logLevel（不写 TLS）；TLS 仅空白差异（trim 后等值）→不写、changedCount=0；混合变更仅写实际变化字段等。
- **浏览器保存集成实测（F01-I1…I5 全 PASS；严格成对 mock：只带一个 TLS 字段即 422 + `strictTlsViolations` 计数）**：
  - **F01-I1**：初始 `a.crt/a.key` 只改 cert→`a2.crt`；实际 PATCH body 精确 `{tlsCertFile:'certs/a2.crt', tlsKeyFile:'certs/a.key'}`，keys=`['tlsCertFile','tlsKeyFile']`、带 CSRF、**status=200 accepted=true**；随后 **F01-I1b** 表单刷新为 `a2.crt/a.key`、出现「待重启生效」+ Toast「配置已保存」、后端值更新。
  - **F01-I2**：只改 key→`b2.key`；PATCH 精确 `{tlsCertFile:'certs/a2.crt'（未变也携带）, tlsKeyFile:'certs/b2.key'}`，keys 两键、**status=200 accepted=true**。
  - **F01-I3**：只改 logLevel→`debug`；PATCH 精确 `{logLevel:'debug'}`（仅 1 键、无 TLS 字段、无 cert/key），**status=200 accepted=true**。
  - **F01-I4**：同时清空 TLS；PATCH 显式 `{tlsCertFile:null, tlsKeyFile:null}`（两键均存在且值为 null），**status=200 accepted=true**，后端清为 null。
  - **F01-I5**：初始 null,null 只填 `certs/only.crt` 点保存→成对错误「证书文件与私钥文件必须同时填写或同时留空（自动自签）」落在 `#config-field-tlsKeyFile-error`，**PATCH 请求数仍为 4（未发送第 5 次）**、后端仍 null、输入保留。
  - 说明：config 阶段共 4 次真实 PATCH（I1/I2/I3/I4）全部 200 accepted；若出现单字段 TLS，mock 服务端会 422 并计入 `strictTlsViolations`，实际无此情况（详见 O-3 关于 `info` 汇总字段）。
- **结论**：F-01 实现、纯函数与真实浏览器保存集成均符合成对 PATCH 要求；非 TLS 最小 PATCH 保持；**关闭（closed）**，无回归。

### 2.5 F-02 复核（low，closed）：首屏 loading / 失败重试 / 成功表单

- **实现**（`source-read-02-ConfigForm.txt`）：`ConfigForm.tsx` L46-54 `loadError = latestView !== null ? reloadError : (reloadError ?? pollError)`；`loading = view === null && (pollLoading || pollError === null || (reloading && latestView === null && polledView === null))`；why 注释说明 usePolling 的 `loading = refreshing && data===null` 在首次 effect 前为 false，故「尚无视图且尚无错误」必须视为加载中，避免首帧闪现误导的「配置暂不可用」；首载失败时 pollError 非空且非重试 → loading=false，显示错误条+「重试加载」；手动重试期间 loading=true；成功后 view 非空 loading=false；已有视图后刷新失败保留旧视图+错误条。GET 仍通过 usePolling `intervalMs=0` 加载一次，不轮询。
- **浏览器实测**：
  - **F02-01**：挂起 `GET /api/config`（heldConfigCalls=1），首帧即显示「正在加载服务端配置…」Spinner（`loadingSeen=232` 采样），**不显示**「配置暂不可用」误导文案。
  - **F02-02**：释放后加载态消失、表单显示、15 个控件值正确（TLS `certs/a.crt`/`certs/a.key`、adminPort 9443、adminBind 0.0.0.0、logLevel info 等）。
  - **F02-03**：首载失败→显示「配置加载失败」错误条（含可读错误「模拟的配置读取失败」）+「重试加载」+「配置暂不可用，请点击上方「重试加载」。」引导，不显示表单/加载态。
  - **F02-04**：点击「重试加载」成功→错误条消失、表单出现、adminPort=9443、tlsCertFile=certs/a.crt 等值正确。
- **结论**：F-02 修复通过；**关闭（closed）**，无回归。

### 2.6 F-03 复核（low，closed）：请求键缓存（挂起/失败隐藏旧筛选数据、同筛选失败保留旧数据+错误条、迟到响应丢弃）

- **实现**（`source-read-03-metricsModel.txt`、`source-read-03b-metricsModel-selectors.txt`、`source-read-04-page-editor.txt`）：
  - `metricsModel.ts` L63-93：`snapshotRequestKey(instanceId) = "snapshot|instance=…"`；`historyRequestKey(instanceId,metric,range) = "history|instance=…|metric=…|range=…"`；`wrapMetricsRequestError(key,error)` 生成 `__keyedMetricsError`；`extractCurrentMetricsError(error,currentKey)`：带键错误仅键完全相等才返回内部错误（旧键错误→null），无键错误保守视为当前错误；`isKeyedMetricsError` 类型守卫。
  - L105-125 `selectSnapshotView`：`matched = data!==null && data.key===currentKey ? data : null`；matched → `{status:'ready', snapshot:matched.snapshot, error:currentError}`（同键刷新失败保留同筛选旧数据 + 当前错误条）；无 matched 且 currentError 非空 → `{status:'error', snapshot:null, error:currentError, hasStaleData:data!==null}`（不暴露旧缓存）；否则 loading（旧筛选数据/旧错误均不显示）。
  - L136-160 `selectHistoryView`：同样按 currentKey 匹配；matched 时还复核 `matched.response.metric===matched.metric && matched.response.range===matched.range`，不一致→loading/history=null/hasStaleData=true；否则 ready/error/loading 规则同上。
  - `metrics/page.tsx` L55-127：`snapshotKey=snapshotRequestKey(instanceId)`、`historyKey=historyRequestKey(instanceId,trendMetric,trendRange)`；快照 usePolling 成功返回带 `key:snapshotRequestKey(instanceId)` 与 instanceId，失败 `throw wrapMetricsRequestError(snapshotRequestKey(instanceId), error)`；历史同理带 key/instanceId/metric/range 或包装错误；`snapshotView=selectSnapshotView(snapshotKey,snapshotData,snapshotPollError)`、`historyView=selectHistoryView(historyKey,historyData,historyPollError)`；历史 usePolling `{enabled: enabledSnapshot !== null}`（仅当前匹配且启用的快照才拉历史）；`updatedText/periodText` 只取匹配后的 `snapshot`；`selectedKnown` 处理未知实例选择。
- **纯函数实测（F-03 19 项全过）**：F03-H05 切换范围 1h→24h 挂起→loading、不展示旧范围数据；F03-H06 切换实例后新历史失败→error、history=null、显示 inst-B 错误（非旧 inst-A）；F03-H07 旧筛选错误仍在 poll error + 新筛选挂起→旧错误被忽略：loading/history=null/error=null；F03-H08 新筛选成功→ready；同键刷新失败→ready+同筛选旧 history+当前错误；F03-H09 键一致但回包 metric/range 不一致→不展示（loading/history=null/hasStaleData=true）；F03-H10 无键历史异常保守视为当前错误→error；空键错误不混入其他键；以及快照键/错误匹配等（共 19 项）。
- **浏览器实测（F03-M0…M6b 全 PASS，F03-M5 覆盖迟到响应丢弃）**：
  - **F03-M0**：初始全部实例快照请求总数=128；历史 `http.requests/1h` 12 点最新 120；请求均不带 instanceId。
  - **F03-M1a/M1b**：切换到 api-a 且快照请求挂起→loading、不显示旧全局数据；释放后显示 api-a 数据。
  - **F03-M2a/M2b**：切换历史指标挂起→不显示旧指标图；失败→错误、不显示旧图；重试/成功→新图。
  - **F03-M3a/M3b**：切换趋势范围 24h 挂起→loading；释放后显示 errors 历史图 12 点最新 62=12×5+2。
  - **F03-M4a/M4b**：切换范围 24h 且历史失败→显示「历史趋势加载失败」+ INTERNAL_ERROR + 重试，旧 errors/1h 图不显示；重试成功→错误条消失、显示 errors/24h 图 24 点最新 122=24×5+2。
  - **F03-M5**：切回全部实例后快照 128、历史 sse.events/24h 最新 480 正常；稍后迟到释放的 api-b 旧历史响应被丢弃，当前图/错误条不受影响。
  - **F03-M6a**：同一筛选（全部实例）刷新失败→保留同筛选旧数据（请求总数=128、11 分区、SSE 图）+ 当前错误条（含「模拟的指标快照读取失败」）；**F03-M6b** 重试成功→错误条消失、当前数据保持。
- **结论**：F-03 修复通过；**关闭（closed）**，无回归。

### 2.7 代码质量、安全静态扫描、文档/证据可复跑性与范围

- **源码静态扫描**（11 个 FE-2 文件非注释行，`static-and-archive-scan.txt`）：TODO/FIXME/console./debugger/eslint-disable/@ts-ignore/@ts-expect-error/dangerouslySetInnerHTML/innerHTML/eval(/new Function/localStorage/sessionStorage/indexedDB/document.cookie/Storage./fetch("http/mockServer/演示数据 **0 命中**；无敏感持久化/外链请求/隐藏调试残留。`npm run lint`（max-warnings=0）exit 0 零告警；`tsc --noEmit` 无诊断；`RUSTDOC` 不适用；关键纯函数带 why 注释（configModel TLS 成对规则、ConfigForm 首屏 loading、metricsModel 键选择器、metrics/page 键协议）。
- **out 安全扫描**：`Liang12123` 在 out 文本文件（HTML/JS/CSS/TXT/JSON/SVG）**0 命中**；HTML 外部 URL 0、外部 `src/href` 0、外部 script/link/img 0；JS 无 `fetch("http…")` 字面量；JS 外部 URL 字符串均为框架常量/命名空间/文档错误链接（w3.org、react.dev、nextjs.org、core-js LICENSE 等），非运行时资源/API 请求；页面 API 均同源 `/api/*`（browser GLOBAL-02 验证 0 外部请求）。
- **归档 harness 可复跑性**：`t55-fe2-selfcheck/README.md` 的复跑命令与实际一致；归档 `run-selfcheck.mjs` 25,082 B/`1190f442576c…`、`browser-selfcheck.mjs` 45,682 B/`0c24d83c1a9b…` 与 t55/t56 记录一致；TSE 将输出重定向到 `evidence/t66-fe2/`，未覆盖归档输出；新输出与归档输出的用例 ID 列表完全相同、计数同为 39/39 与 24/24、全部 ok；harness 用真实 `web/node_modules/typescript` 转译真实源码、真实 Edge + 缓存 playwright-core，不新增依赖、不写 `web/out`/源码。
- **文档一致性**：t55 自检 README 的修复说明/复跑方式与 t56 记录、当前代码行为一致；t56 记录结论（F-01/F-02/F-03 closed、无新 findings、无回归）与 TSE 独立复跑及代码阅读一致。`web/README.md` 仍是 WP-FE-0 基线脚手架说明（提到 `/config`、`/metrics` 页面由 FE-2 等在此基础上新增），未同步 FE-2 页面细节；FE-2 文档载体为 t55 自检 README、t56 记录与本验证记录——不构成行为不一致（观察 O-5）。
- **范围/秘密**：TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t66-fe2/`）；11 个 web 源文件、package*/lib/globals、`crates/`、`tests/`、`origin` 未改；`npm run build` 仅重新生成 `web/.next`/`web/out` 构建产物（并写入本次证据日志）；`web/out` 为整合态（含并行 t60/t65 等非 FE-2 页面产物）；无新增依赖；无真实凭证/敏感数据写入源码或 out。

### 2.8 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。WP-FE-2 配置页与指标页 TSE 验证通过（签 2）；t54 F-01 medium、F-02 low、F-03 low 全部验证 **closed**；无新 findings；无回归。
- **O-1（观察项，非阻断；依赖核对方式）**：TSE **未破坏性重跑 `npm ci`**（避免在并行 frontend t65/t61 活动期间删除/重装 `node_modules`）；改为核对锁定依赖：`package-lock.json` 219,808 B/`1f29a880caa4…` 与 t56 一致；`node_modules/.package-lock.json`（lockfileVersion 3、351 包）与 lock 共同包版本不一致 0、无额外安装键、缺失 61 个键均为可选平台包（`@img/sharp-darwin-*`/`freebsd` 等）；`npm ls --depth=0` exit 0；现有 `node_modules` 顶层有 3 个 extraneous 条目（`@emnapi/runtime`、`@img/sharp-wasm32`、`tslib`，生成物噪声，不在 package.json/lock 新增范围），不影响 typecheck/lint/build/harness；同一 lock 在 t26/t45 曾 `npm ci` exit 0（351 packages/0 vulnerabilities）。若 PM 要求最终干净安装，可在无并行前端任务时重跑 `npm ci` 后复核 11 文件不变即可。
- **O-2（观察项，非阻断；整合 out 与并行工作区）**：TSE build 时（09:03:56）out 为 **65 文件/1,087,962 B**、聚合 `b45b2818…`；t56 记录为 65 文件/1,087,720 B（+242 B，来自并行工作区非 FE-2 页面/构建整合差异；config.html 9,848 B、metrics.html 10,098 B 与 t56 一致，均存在）。并行状态：开始时 t60 completed、t65 in_progress、t61 in_progress、t63 in_progress；结束时 t65 completed、t61/t63 in_progress。t65/t60 属 WP-FE-1/FE-3 非 FE-2 范围；FE-2 11 文件全程未变（最终 09:06:29 再次复核）。out 为工作区整合态，不作为 FE-2 单 WP 的哈希冻结对象；FE-2 结论绑定 11 文件源码与本轮构建/自检结果。
- **O-3（观察项，非阻断；harness `info` 汇总字段语义）**：`browser-output.json` 的 `info.patchCount=0`、`info.strictTlsViolations=0` 是 harness 在 metrics 阶段调用 `resetState()` 后的最终状态值；config 阶段真实保存证据应看 `F01-I1/I2/I4` detail 的 `status:200, accepted:true` 与 `F01-I5` `count:4`（4 次 PATCH 均被严格成对 mock 接受，单字段会 422 并被计数）；不得把 `info.patchCount=0` 误读为无保存请求。`info.consoleErrors` 4 条均为负例故意 500 的浏览器资源日志；GLOBAL-01/02 证明 0 未捕获 pageerror、0 外部请求。
- **O-4（范围限制，非阻断）**：真实 Rust `httpx-server`/`httpx-client` 未启动/未联调；`target/release/httpx-server.exe`/`httpx-client.exe` 各 123,904 B 存在但不用于本 WP 通过依据；真实后端 API/CSRF/TLS/RSC 静态托管集成与全页面联调留待 WP-11/QA；本验证不得被引用为“真实后端联调通过”或 R-xx/最终验收通过。
- **O-5（文档观察，非阻断）**：`web/README.md` 仍为 WP-FE-0 基线说明（未更新 FE-2 页面细节），FE-2 自检 README/`wp-fe2-r2.md`/本记录为有效文档；不影响行为与可复跑性。可选后续同步（由 frontend/PM 决定，不在 TSE 修改范围）。

### 2.9 证据索引（`new/docs/reviews/evidence/t66-fe2/`）

- 快照/范围：`snapshot-sha256.txt`（11 FE-2 文件 + package/lib/globals + out-before + 64 位哈希）、`post-snapshot.txt`（最终 09:06:29 11/11 未变）、`out-sha256.txt`（out 65 文件清单 + 聚合 SHA-256）、`context-at-start.txt`、`context-at-end.txt`、`origin-before.txt`、`origin-after.txt`、`final-check.txt`。
- 命令/构建：`results.txt`；`00-node-version.*`、`00-npm-version.*`、`00-npm-ls.*`、`01-typecheck.*`、`02-lint.*`、`03-build.*`；`post-build-check.txt`。
- 自检 harness：`run-selfcheck-output.json`、`run-selfcheck-stderr.txt`（39 行 PASS）、`browser-output.json`、`browser-stderr.log`（24 行 PASS）。
- 代码/静态/归档核对：`source-read-01.txt`（configModel L420-500）、`source-read-01b-configModel-tail.txt`（L500-514）、`source-read-02-ConfigForm.txt`（L1-120）、`source-read-03-metricsModel.txt`（L1-175 摘要/文件）、`source-read-03b-metricsModel-selectors.txt`（L60-161 全文）、`source-read-04-page-editor.txt`（metrics/page 关键行 + ConfigEditor 校验/保存行）、`static-and-archive-scan.txt`（归档 harness 哈希/输出对比、11 文件静态扫描、out 外链/敏感扫描）。

## 3. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t55）+ SE review pass（t56 round 2，[`wp-fe2-r2.md`](wp-fe2-r2.md)）+ TSE 验证 passed（本记录 §2，t66）；11 个 FE-2 文件与 t56 记录一致、无 t56 后未复审改动；typecheck/lint/build exit 0；out 9 路由 Static、config.html/metrics.html 存在、无 server.js/standalone、Liang12123 0、无外链/敏感持久化；自检 harness 39/39 + 24/24；F-01/F-02/F-03 closed；origin 未改；限制与观察 O-1…O-5（含未做真实 Rust 后端联调、npm ci 未破坏性重跑、整合 out 状态） |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 09:11 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：11 项 FE-2 文件当前 SHA-256 与字节数 `11/11` 与 `evidence/t66-fe2/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-FE-2 状态已同步。O-1（未破坏性重跑 npm ci，改锁定依赖核对；如需最终干净安装可在无并行前端任务时补做）、O-2 整合 out 65 文件 1,087,962B（含并行非 FE-2 页面）、O-3 harness 指标阶段值、O-4 未做真实 Rust 后端联调（签 2 依据为受控同源 mock + Edge E2E + TS 纯函数 + Next 静态构建；真实集成留待 WP-11/QA）、O-5 README 基线说明均记录为非阻断观察/范围限制。本次签署仅对上述 11 项 FE-2 文件快照有效，不代表真实后端集成或最终验收。 |

## 4. Gate 结论

- **overall：PASSED（三签齐全，WP-FE-2 正式通过，2026-12-21 09:11 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t56 round 2）+ TSE `passed`（t66）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改；t54 F-01/F-02/F-03 全部 closed；O-1…O-5 为非阻断观察/范围限制。WP-FE-2 仅覆盖 /config、/metrics 与相关组件/模型的 11 文件前端门禁；**未做真实 Rust 后端联调**（真实 API/CSRF/TLS/RSC 静态托管/全页面集成留待 WP-11/QA 阶段），不代表 WP-FE-0/FE-1/FE-3、任何 R-xx 或最终验收通过。
- 验证结论：**TSE 独立验证 passed**（无阻断/新 findings；t54 F-01/F-02/F-03 均 closed；O-1…O-5 非阻断观察/范围限制）；后续：PM 最终签署（签 3）→ WP-FE-2 达成。
- 本记录仅覆盖 WP-FE-2 配置页与指标页（/config、/metrics 及相关组件/模型）的 WP 门禁；不代表 WP-FE-0/FE-1/FE-3、真实 Rust 后端集成（WP-11/QA）、任何 R-xx 或最终验收通过。验证基于受控同源 mock 后端 + 真实 Edge headless 浏览器 E2E + 真实 Next 静态构建，未做真实后端联调。

*WP-FE-2 配置页与指标页三签记录 · SE（签 1：pass，t56 round 2）· TSE（签 2：passed，t66）· PM（签 3：approved，2026-12-21 09:11 +08:00；真实后端联调留待 WP-11/QA）*
