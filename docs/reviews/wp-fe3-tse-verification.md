# TSE 验证记录 — WP-FE-3 日志页 / 审计页 / 封禁页（t60 修复后，SE t61 round 2 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-FE-3 日志页、审计页与封禁页**：`/logs`（级别/实例/关键字筛选、cursor 分页、5s 自动刷新、加载更多）、`/audit`（动作/结果/关键字筛选、7 列事件表、详情 JSON 展开、cursor 分页、5s 自动刷新）、`/bans`（热加载说明、封禁 5 状态/倒计时、5s 自动刷新、刷新/错误重试）；14 个前端文件（owner：frontend） |
| 评审轨迹 | `t33` WP-FE-3 实现 → `t58` SE round 1 `needs_revision`（F-01 medium：日志/审计分页在自动刷新后永久缺口 L46..L50；观察项：手动刷新失败先清 older、关键字空串防抖、折叠态 aria-controls、harness 未归档；见 [`wp-fe3-r1.md`](wp-fe3-r1.md)）→ `t60` repair-round-2 → **`t61` SE round 2 `verdict=pass`**（F-01 medium closed；顺带修复观察项验证通过；无新 findings；无回归；可进入 TSE 独立验证；[`wp-fe3-r2.md`](wp-fe3-r2.md)）→ **`t68` TSE 独立验证（本记录；attempt 1，attempt_id `18777e7b-bdf1-4842-8b75-6b8ca3ed2764`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 09:23 +08:00） |
| SE 评审（签 1） | [`wp-fe3-r2.md`](wp-fe3-r2.md)（t61 round 2，文件 mtime 2026-12-21 09:07:10）：**`verdict=pass`**；t58 F-01 medium closed；手动刷新失败保留 tail、关键字空串立即应用、AuditFeed 折叠不设 aria-controls、t60 harness 已归档并独立重跑 16/16 + 25/25；无新 findings；无回归。SE 独立复跑：typecheck exit 0、lint exit 0 零输出、build exit 0（9 路由全 Static）、out 65 文件/1,087,962 B（含并行 t65 `instancePresentation.ts` 非 FE-3 变更）、logs.html 9,844 B / audit.html 9,846 B / bans.html 9,844 B 等存在、无 server.js/standalone |
| 被验证快照（14 个 FE-3 文件，SHA-256 前 16 位/大小/mtime） | 相对 t58/t33 仅 **6 文件变更**：`components/logs/logsModel.ts` **5,376 B** `1e08e06556283066…`（08:50:59）；`components/logs/LogsFeed.tsx` **11,960 B** `003aed31c2a9ad61…`（08:51:10）；`components/logs/LogsExplorer.tsx` **6,790 B** `4f35f265d165db13…`（08:51:36）；`components/audit/auditModel.ts` **5,504 B** `3cde55c851475bad…`（08:50:59）；`components/audit/AuditFeed.tsx` **14,308 B** `3e1320220c4238d6…`（08:51:28）；`components/audit/AuditExplorer.tsx` **5,814 B** `c4965bcf7a18d51f…`（08:51:36）。其余 8 文件与 t58 一致：`app/(app)/logs/page.tsx` 991 B `c36d01f932b3fc30…`（08:20:37）；`app/(app)/audit/page.tsx` 1,013 B `b4c7746743f8ac29…`（08:21:28）；`app/(app)/bans/page.tsx` 1,131 B `b8aa91156474cef3…`（08:22:11）；`logs.module.css` 3,605 B `2d725f31873bb160…`（08:20:12）；`audit.module.css` 4,462 B `9b7166984f7ad771…`（08:21:01）；`bans/BansPanel.tsx` 8,387 B `b6072a1d1d8088f0…`（08:29:14）；`bans/bansModel.ts` 3,276 B `abe5320d5e683166…`（08:21:59）；`bans/bans.module.css` 1,981 B `6cbe626607830207…`（08:21:59）。完整 64 位哈希见 `snapshot-sha256.txt` |
| 快照冻结核对 | **14/14 哈希/大小与 t61 记录一致**；6 文件哈希与 t60 `changed-files.sha256` 一致；全部 mtime ≤08:51:36 **早于 t61 记录 mtime 09:07:10（无 t61 后未复审改动）**；验证前 09:11:58、`npm ci` 后、build 后 09:15:33、最终 09:19:44 复核 **14/14 未变**（changed=[] missing=[]） |
| 依赖/配置上下文（未变） | package.json 673 B `02b8f1561ab9…`；package-lock.json 219,808 B `1f29a880caa4…`；next.config.ts `bd6e55bd0e9b…`；tsconfig.json `b7e5696e8048…`；eslint.config.mjs `10f4af02df10…`；lib types.ts `594a95b7e7c2…`/api.ts `b743cd22bf03…`/polling.ts `cd99b98ba84d…`/format.ts `71b2b69953df…`；globals.css `9dc2872b3db4…`——均与 t61 记录一致；**无新依赖、未改 lib/globals/FE-0/FE-1/FE-2** |
| 并行 t65（非 FE-3）与整合 `out` | t65 修改 `components/instance/instancePresentation.ts` **2,212 B `264d3b3622109ad4…`**（mtime 09:00:25，非 FE-3 14 文件范围）；t65 已完成（t67 快速复核亦 completed）。TSE 自己 build 后（09:15:15）out 为 **65 文件 / 1,087,962 B**、本轮聚合 SHA-256 **`26ca3855a22ad050a5f07e9ec7a510af813171dd43a75aba9336f8a00d7e4029`**（清单 `out-sha256.txt`，65 文件逐文件哈希）；`logs.html` 9,844 B、`audit.html` 9,846 B、`bans.html` 9,844 B、`config.html` 9,848 B、`metrics.html` 10,098 B、`instances.html` 10,102 B、`index.html` 9,342 B、`login.html` 9,122 B、`404.html` 8,607 B 均在；**无 server.js / standalone / server 目录**。总文件数/字节数及 logs/audit/bans 大小与 t61 记录一致；不同次 Next 构建的 chunk 哈希/构建标识会变化，聚合以本轮 `out-sha256.txt` 为准（见 O-3） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t68-fe3/`） |
| 证据目录 | [`evidence/t68-fe3/`](evidence/t68-fe3/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`out-sha256.txt`、`results.txt`、`context-at-start.txt`、`context-at-end.txt`、`00-node-version.*`、`00-npm-version.*`、`00b-npm-ci.*`、`00-npm-ls.*`、`01-typecheck.*`、`02-lint.*`、`03-build.*`、`run-selfcheck-output.json`/`run-selfcheck-stderr.txt`、`browser-output.json`/`browser-stderr.log`、`bans-e2e.mjs`/`bans-e2e-output.json`/`bans-e2e-stderr.log`、`harness-hashes.txt`、`post-build-check.txt`、`static-and-harness-analysis.txt`、`source-read-logsModel.txt`、`source-read-LogsFeed.txt`、`source-read-AuditFeed.txt`、`source-read-bans-types.txt`、`t60-browser-server-excerpt.txt`、`final-check.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-21 | [`wp-fe3-r2.md`](wp-fe3-r2.md)（t61 round 2）：t58 F-01 medium closed；观察项修复验证通过；无新 findings；无回归 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §2：14/14 快照与 t61 一致、无 t61 后未复审改动；独立 `npm ci`/typecheck/lint/build exit 0（9 路由 Static、logs/audit/bans html 存在、无 server.js/standalone、Liang12123 0、无外链/敏感持久化）；独立重跑 t60 归档 harness **16/16**（纯函数）+ **25/25**（Edge headless）全过；独立自写 `bans-e2e.mjs` **12/12** 覆盖封禁 5 状态/倒计时/热加载/5s 轮询/暂停恢复/错误重试，0 pageerror/0 外部请求；F-01 及观察项逐项复核 closed；无阻断 findings |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 09:23（+08:00） | PM 核对 owner 自检（t60）、SE t61 pass、TSE t68 passed 与最终 14 个 FE-3 文件快照；独立只读复核 14/14 哈希与字节数一致（`ok=14 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding；O-1…O-6 非阻断观察/范围限制；TSE 未代签 |
| WP-FE-3 门禁结论 | — | **PASSED（三签齐全，WP-FE-3 正式通过）** | 2026-12-21 09:23（+08:00） | SE pass + TSE passed + PM approved；仅覆盖 /logs、/audit、/bans 及相关组件/模型的前端 14 文件门禁（受控同源 mock + Edge E2E + Next 静态构建）；真实 Rust 后端联调留待 WP-11/QA，不代表最终验收 |

## 1. Owner 自检 t60 与 SE t61 评审（签 1）

- **t60 repair-round-2（owner：frontend，completed）**：针对 t58 F-01 medium 修复日志/审计分页在自动刷新后出现永久缺口（旧实现 `older` 只保存 cursor 页，自动刷新第一页右移后旧第一页尾部 L46..L50 丢失，且后续 cursor 继续沿 older）：
  - `logsModel.ts` L65-106：新增 `LogTail{items,nextCursor}`、`appendLoadedLogTail(previous, firstPageSnapshot, cursorPage)`（首次以发起请求时的第一页快照 + cursor 页合并去重；后续只追加 cursor 页；nextCursor 取本次 cursor 页）、`buildLogViewItems(firstPage, tail)`（第一页优先合并去重）、`resolveLogNextCursor(tail, firstNextCursor)`（tail 存在时用 tail 自己的 nextCursor，耗尽为 null 时不回退 first.nextCursor）、`resolveLogTailAfterManualRefresh(tail, succeeded)`（成功清空、失败保留）。
  - `auditModel.ts` L62-107：按 id 同构 `AuditTail`、`appendLoadedAuditTail`、`buildAuditViewItems`、`resolveAuditNextCursor`、`resolveAuditTailAfterManualRefresh`。
  - `LogsFeed.tsx` L55-116 / `AuditFeed.tsx` L64-125：`firstPageSuccessCountRef` 在第一页 fetcher 成功时递增；`items=useMemo(build*ViewItems(firstItems,tail))`、`nextCursor=resolve*NextCursor(tail,first?.nextCursor??null)`；`handleLoadMore` 首次捕获 `firstPageSnapshot=tail===null?firstItems:EMPTY_ITEMS`、使用 `cursorToUse=resolve*NextCursor(...)`，后续只追加 cursor 页；`handleRefresh` 记录 `successBefore`→`await reload()`→仅当成功计数增加才清 tail（失败保留旧 tail+当前第一页）；筛选变化由 Explorer `key` 重挂载整体重置。
  - 观察项：`LogsExplorer.tsx` L27-38 / `AuditExplorer.tsx` 的 `handleKeywordChange` 在空串/纯空白时立即 `setKeyword("")`（不等待 400ms 防抖）；`AuditFeed.tsx` L256-257 `aria-controls={isExpanded ? audit-detail-${id} : undefined}`（折叠不指向未渲染节点，展开才挂 `audit-detail-${id}`）；t60 harness 归档 `docs/reviews/evidence/t60-fe3-selfcheck/`（`run-selfcheck.mjs` 25,700 B `dc813fd1bc95…`、`browser-selfcheck.mjs` 35,285 B `ab3458a30629…`、README/verification/changed-files/输出）。
- **t61 SE round 2 pass（签 1）**：[`wp-fe3-r2.md`](wp-fe3-r2.md) 确认 F-01 修复正确、观察项修复通过、无新 findings、无回归；SE 独立复跑 typecheck/lint/build exit 0、out 65 文件/1,087,962 B、归档 harness 16/16 + 25/25 全过。TSE 未直接采信文字，独立复跑并阅读实现/测试/证据核对。

## 2. TSE 独立验证（签 2）

### 2.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t61 pass 覆盖的 WP-FE-3 14 文件快照上，TSE 独立完成：
- 快照 14/14 与 t61 一致、全部 mtime 早于 t61 记录、验证前后（含 `npm ci`/build 后）14/14 未变；package*/lib/globals 哈希与 t61 一致、无新依赖；来源范围仅 FE-3 14 文件及既有自检证据目录；
- 独立执行 `npm ci --no-audit --no-fund`（exit 0，added 351 packages）、`npm run typecheck`（exit 0，无诊断）、`npm run lint`（exit 0，0 error/0 warning）、`npm run build`（exit 0，Next.js 16.5.3 Turbopack，9 路由全 Static）；核对 out 65 文件/1,087,962 B、logs/audit/bans html 存在、无 server.js/standalone、`Liang12123` 0 命中、HTML 无外链资源、JS 无 `fetch("http…")`、14 个源码文件静态扫描 0 命中；
- 独立重跑 t60 归档 harness：`run-selfcheck.mjs` **16/16**（LOG-01..08 + AUD-01..08，真实 TS 转译）、`browser-selfcheck.mjs` **25/25**（LOG 10 + AUD 13 + GLOBAL 2，真实 Edge headless + 缓存 playwright-core + 同源 mock；0 pageerror/0 外部请求）；用例 ID 与归档输出完全一致；
- 因 t60 归档 browser harness 聚焦 F-01/关键字/aria（不含 /bans），TSE **独立编写并运行证据脚本 `evidence/t68-fe3/bans-e2e.mjs`**（真实 Edge headless + 同源 mock；不改产品/项目测试）验证 `/bans`：**12/12**（首屏 loading、五状态、临时倒计时本地递减且不请求、热加载经 5s 自动刷新可见、暂停/恢复轮询、手动刷新失败保留 6 行并重试恢复、0 pageerror/0 外部请求）；
- 逐项复核 F-01 分页完整性/游标不回退/多轮单调/手动刷新成功清 tail、失败保留；关键字清空即时；审计 aria-controls 折叠/展开/收起；封禁 5 状态/倒计时/热加载/5s 轮询；代码/文档/证据可复跑性与 SE t61 结论一致；无阻断 findings；无回归。

**范围限制（如实声明）**：本轮**未做真实 Rust `httpx-server`/`httpx-client` 后端联调**，未启动真实服务端；`target/release/httpx-server.exe`/`httpx-client.exe` 虽存在（各 123,904 B）但本轮未使用、不作为通过依据。WP-FE-3 签 2 依据为**受控同源 mock 后端 + 真实 Edge headless 浏览器 E2E + 真实 TS 纯函数回归 + 真实 Next 静态构建**；真实后端集成（真实 API/CSRF/TLS/RSC 静态托管/全页面联调）留待 WP-11/QA 阶段；不声称真实后端联调通过，不代表 R-xx/最终验收通过。

### 2.2 验证环境与快照冻结

- 环境：`D:\proxy\new\web`，Windows；Node **v24.13.0**、npm **11.6.2**、Next.js 16.5.3（Turbopack）、TypeScript 5.9.3、ESLint 9.39.5；Edge `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe` 存在；缓存 `playwright-core` 默认路径 `D:\CDriveCache\npm-cache\_npx\b48a3ddefa030334\node_modules\playwright-core\index.mjs` 存在；不新增项目依赖。
- 快照 14 项：大小/SHA-256/mtime 见首表与 `snapshot-sha256.txt`；与 t61 记录逐项一致；全部 mtime ≤08:51:36 < t61 记录 09:07:10；验证前 09:11:58、`npm ci` 后、build 后 09:15:33、最终 09:19:44 复核 14/14 未变（`post-snapshot.txt`）。
- 依赖/配置未变：package.json 673 B/`02b8f1561ab9…`、package-lock.json 219,808 B/`1f29a880caa4…`、next.config/tsconfig/eslint、lib 4 文件、globals.css 哈希均与 t61 一致；无新依赖。并行 t65 的 `instancePresentation.ts`（2,212 B/`264d3b3622109ad4…`，mtime 09:00:25）非 FE-3 文件，未影响 14 文件快照。
- `origin`：前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614`。

### 2.3 独立复跑命令与结果（`D:\proxy\new\web` / `D:\proxy\new`；日志 `evidence/t68-fe3/`，`results.txt`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 00 | `node --version` / `npm.cmd --version` | **0 / 0** | `v24.13.0` / `11.6.2` | `00-node-version.stdout.log`、`00-npm-version.stdout.log` |
| 00b | `npm.cmd ci --no-audit --no-fund`（全新干净安装；当前无并行前端构建活动） | **0** | 156.8s；`added 351 packages in 3m`；仅 stderr `npm warn deprecated eslint@9.39.5`；package-lock.json 哈希未变 `1f29a880…`；node_modules/.package-lock.json（lockfileVersion 3）351 包；随后 `npm.cmd ls --depth=0` exit 0：next 16.5.3、react/react-dom 19.3.1、typescript 5.9.3、eslint 9.39.5、eslint-config-next 16.5.3 等；**干净 `npm ci` 后仍有 3 个顶层 extraneous（`@emnapi/runtime@1.11.3`、`@img/sharp-wasm32@0.35.6`、`tslib@2.9.1`）**——为 npm 安装可选/平台依赖后的顶层展示，非残留/非新依赖，不影响构建（O-1） | `00b-npm-ci.stdout.log/.stderr.log`、`00-npm-ls.stdout.log`、`post-build-check.txt` |
| 01 | `npm.cmd run typecheck`（`tsc --noEmit`） | **0** | 3.0s；仅 npm 脚本头，无诊断 | `01-typecheck.stdout.log/.stderr.log` |
| 02 | `npm.cmd run lint`（`eslint . --max-warnings=0`） | **0** | 12.0s；仅 npm 脚本头，0 error / 0 warning（无 eslint 输出） | `02-lint.stdout.log/.stderr.log` |
| 03 | `npm.cmd run build`（`next build`） | **0** | 10.2s；Next.js 16.5.3 (Turbopack)：`✓ Compiled successfully in 1340ms`、`Finished TypeScript in 3.5s`、`✓ Generating static pages using 7 workers (10/10) in 1043ms`；**9 条路由全 `○ (Static)`**：`/`、`/_not-found`、`/audit`、`/bans`、`/config`、`/instances`、`/login`、`/logs`、`/metrics` | `03-build.stdout.log`（33 行）/.stderr.log（空） |
| 03b | out 核对（`post-build-check.txt`、`out-sha256.txt`） | 0 | **65 文件 / 1,087,962 B**（最新 mtime 09:15:15）；聚合 SHA-256 **`26ca3855a22ad050a5f07e9ec7a510af813171dd43a75aba9336f8a00d7e4029`**；`logs.html` 9,844 B、`audit.html` 9,846 B、`bans.html` 9,844 B、`config.html` 9,848 B、`metrics.html` 10,098 B、`instances.html` 10,102 B、`index.html` 9,342 B、`login.html` 9,122 B、`404.html` 8,607 B；**无 server.js / standalone / server 目录**；`Liang12123` 在 out 文本文件 0 命中；HTML 外部 URL 0、外部 `src/href` 0、外部 script/link/img 资源 0；JS `fetch("http…")` 字面量 0（外部 URL 字符串仅框架常量：w3.org 命名空间、react.dev/errors、nextjs.org/docs、github core-js LICENSE 等）；14 个 FE-3 源码非注释行静态扫描 0 命中（TODO/FIXME/console/debugger/eslint-disable/@ts-ignore/dangerouslySetInnerHTML/innerHTML/eval/new Function/localStorage/sessionStorage/indexedDB/document.cookie/Storage./fetch("http/mockServer/演示数据） | `out-sha256.txt`、`post-build-check.txt`、`static-and-harness-analysis.txt` |
| 04 | `node docs\reviews\evidence\t60-fe3-selfcheck\run-selfcheck.mjs`（纯函数，真实 TS 转译） | **0** | 0.7s；JSON `suite=t60-fe3-selfcheck-pure`、`total=16, passed=16, failed=0`；results 16 项全 ok（LOG-01..LOG-08 + AUD-01..AUD-08）；用例 ID 与归档输出完全一致；TypeScript 5.9.3 | `run-selfcheck-output.json`、`run-selfcheck-stderr.txt`、`harness-hashes.txt` |
| 05 | `node docs\reviews\evidence\t60-fe3-selfcheck\browser-selfcheck.mjs`（Edge headless + 同源 mock + 当前 out） | **0** | 36.9s；JSON `suite=t60-fe3-selfcheck-browser`、`total=25, passed=25, failed=0`；checks 25 项全 ok：日志 10（LOG-SMOKE/KW/LM1/A1/LM2/A2/LM3/A3/RF1/RF2）+ 审计 13（AUD-SMOKE/ARIA1/ARIA2/ARIA3/KW/LM1/A1/LM2/A2/LM3/A3/RF1/RF2）+ GLOBAL-01/02；ID 与归档完全一致；**GLOBAL-01 pageerror=[]、GLOBAL-02 externalRequests=[]**；`logsKeywordClearMs=111`、`auditKeywordClearMs=51`（均 <380ms 阈值）；`logsAutoRefresh1Ms=4797`、`auditAutoRefresh1Ms=4814`；最终 cursor 调用 `log-C1,C2,C3` / `aud-C1,C2,C3`；`consoleErrors` 2 条均为回归④故意 500 的预期浏览器资源日志 | `browser-output.json`、`browser-stderr.log`、`static-and-harness-analysis.txt` |
| 06 | `node docs\reviews\evidence\t68-fe3\bans-e2e.mjs`（TSE 自写独立封禁页 E2E：Edge headless + 缓存 playwright-core + 同源 mock；仅存于 reviews 证据目录） | **0** | 15s；JSON `suite=t68-fe3-bans-e2e`、`total=12, passed=12, failed=0`；checks：BANS-01..BANS-10 + GLOBAL-01/02；`info.hotReloadWaitMs=1816`、`bansCalls=6`、`finalRowCount=6`、`pageErrors=[]`、`externalRequests=[]`；`consoleErrors` 1 条为负例故意 500 的预期日志。首轮自写脚本因门闸引用清空顺序错误在 BANS-01 失败（非产品缺陷），修正证据脚本后重跑 12/12 exit 0（`results.txt` 保留两次记录） | `bans-e2e.mjs`、`bans-e2e-output.json`、`bans-e2e-stderr.log` |
| — | 归档 harness 哈希/输出对比、源码阅读、快照前后/最终对照 | 0 | `harness-hashes.txt`：run-selfcheck.mjs 25,700 B `dc813fd1bc954ab6…`、browser-selfcheck.mjs 35,285 B `ab3458a306291b19…`、README 15,778 B `da51b2af…`、verification 3,540 B `f085cd3d…`、changed-files 759 B `64ea8158…` 与 t61 记录一致；新输出与归档计数/ID 完全一致；14 文件最终未变 | `harness-hashes.txt`、`static-and-harness-analysis.txt`、`final-check.txt`、`post-snapshot.txt` |

### 2.4 F-01 复核（medium，closed）：日志/审计分页 + 自动刷新无缺口、游标不回退、手动刷新语义

- **实现**（`source-read-logsModel.txt`、`source-read-LogsFeed.txt`、`source-read-AuditFeed.txt`）：
  - `logsModel.ts` L72-106：`LogTail{items,nextCursor}`；`appendLoadedLogTail(previous, firstPageSnapshot, cursorPage)`：`base = previous!==null ? previous.items : firstPageSnapshot`，`mergeLogItems(base, cursorPage.items)`（按内容键去重），`nextCursor = cursorPage.nextCursor`；`buildLogViewItems(firstPage, tail) = mergeLogItems(firstPage, tail.items)`；`resolveLogNextCursor(tail, firstNextCursor) = tail!==null ? tail.nextCursor : firstNextCursor`；`resolveLogTailAfterManualRefresh(tail, succeeded) = succeeded ? null : tail`。why 注释说明自动刷新移动第一页窗口时旧第一页滑出的 L46..L50 会永久缺失，故累计「首次 loadMore 时第一页快照 + 各 cursor 页」为 tail 且 cursor 不随自动刷新重置。
  - `auditModel.ts` L62-107：按审计 id 同构 `AuditTail`、`appendLoadedAuditTail`、`buildAuditViewItems`、`resolveAuditNextCursor`、`resolveAuditTailAfterManualRefresh`、`mergeAuditItems` 按 id 去重。
  - `LogsFeed.tsx` L55-116 / `AuditFeed.tsx` L64-125：`firstPageSuccessCountRef` 在首屏 fetcher `.then` 成功时 +1；`const items = useMemo(() => build*ViewItems(firstItems, tail), [firstItems, tail])`；`nextCursor = resolve*NextCursor(tail, first?.nextCursor ?? null)`；`handleLoadMore`：`cursorToUse = resolve*NextCursor(tail, first?.nextCursor ?? null)`、首次 `firstPageSnapshot = tail === null ? firstItems : EMPTY_ITEMS`、`setTail(prev => append*Tail(prev, firstPageSnapshot, page))`；`handleRefresh`：`successBefore = ref.current` → `await reload()` → `succeeded = ref.current > successBefore` → `setTail(prev => resolve*TailAfterManualRefresh(prev, succeeded))`（失败保留）；Explorer 以筛选值作为 Feed 的 `key`，筛选变化重挂载整体重置。
- **纯函数实测（16/16）**：
  - LOG-01/LOG-02：初始 L1..L50、无 tail → 渲染 L1..L50、nextCursor=C1；首次 loadMore（L51..L100, C2）→ tail=第一页快照 L1..L50 + cursor 页 L51..L100（去重）、nextCursor=C2。
  - LOG-03/AUD-03 夹具确认旧实现（older 仅 cursor 页 L51..L100）在自动刷新后缺少 L46..L50，证明回归场景有效。
  - LOG-04/AUD-04 回归①：自动刷新第一页 N1..N5,L1..L45 → merge(liveFirst, tail) 含 N1..N5 + L1..L100 共 **105 条**、按内容键/id 无重复/无缺口、L46..L50 全部保留。
  - LOG-05/AUD-05 回归②：tail 已存在时 `resolve*NextCursor` 用 tail 的 **C2**（不是新 first.nextCursor C1'）→ loadMore 用 C2 拉 L101..L150 正确追加，tail 不混入 N 条目。
  - LOG-06/AUD-06 回归③：多轮自动刷新/多次 loadMore 后已加载集合单调不丢——第二轮自动刷新仍含全部旧集合；C3 拉 L151..L200（nextCursor=null）；第三轮后为 P1..P2 + M1..M3 + N1..N5 + L1..L200 共 **210 条**。
  - LOG-07/AUD-07 去重：cursor 页与 tail 重叠条目只保留一次；自动刷新与 tail 重叠的 L1..L45 只保留一次。
  - LOG-08/AUD-08 回归④：手动刷新成功 → tail 清空（仅最新第一页 50 条，cursor 回归第一页 C1'''）；手动刷新失败 → tail 原样保留（210 条全部历史不丢，nextCursor 仍为 null）。
- **真实浏览器实测（t60 归档 browser harness，25/25；用例 ID 与归档一致）**：
  - 日志：**LOG-SMOKE** 初始 5 列、首行 L1、时间本地=datetime（`2026-01-01 07:59:59` / ISO `2025-12-31T23:59:59.000Z`）、INFO 信息徽标、50 行、加载更多可用、自动刷新勾选；**LOG-LM1** 首次 loadMore 用 `log-C1` → 追加 L51..L100，共 100 行唯一；**LOG-A1** 自动刷新第一页 N1..N5,L1..L45 后页面为 N1..N5+L1..L100 共 **105 行**唯一、L46..L50 全在（around 连续 L44..L52）、auto1=4797ms；**LOG-LM2** 自动刷新后再次加载更多仍用 tail 的 `log-C2`（不是新 first.nextCursor `log-live-1`）→ 追加 L101..L150，共 **155 行**唯一；**LOG-A2** 第二轮自动刷新（M1..M3,N1..N5,L1..L42）后 M1..M3+N1..N5+L1..L150 共 **158 行**唯一；**LOG-LM3** 第三次加载更多用 `log-C3` → 追加 L151..L200（nextCursor=null），共 **208 行**唯一、加载更多按钮消失、显示已显示全部日志；**LOG-A3** 第三轮自动刷新后 P1..P2+M1..M3+N1..N5+L1..L200 共 **210 行**唯一、tail 游标耗尽后不加载更多（不误用 `log-live-3`）、无错误条、无陷阱 cursor 请求；**LOG-RF1** 手动刷新 500 → 错误条「日志加载失败 模拟的日志读取失败（错误码：INTERNAL_ERROR） 重试」、已加载历史完整保留（仍 210 行唯一含 L1..L200）、无加载更多按钮；**LOG-RF2** 清除失败后点重试成功 → 错误条消失、tail 清空、回到最新第一页 50 行（P1..L40）、加载更多按钮重新出现、页脚提示还有更早日志。
  - 审计：**AUD-SMOKE** 7 列、首行 L1（id=1001）、时间本地=datetime、动作「退出登录 / auth.logout」、结果「成功」、50 行、加载更多可见；**AUD-LM1** `aud-C1` 追加 L51..L100（id 1051..1100）共 100 行 100 唯一 id；**AUD-A1** 自动刷新第一页 N1..N5,L1..L45 后 N1..N5+L1..L100 共 **105 行**唯一、L46..L50 仍在（auto1=4814ms）；**AUD-LM2** 自动刷新后仍用 `aud-C2`（不是 `aud-live-1`）→ L101..L150 共 **155 行**唯一；**AUD-A2** 第二轮自动刷新后 **158 行**唯一；**AUD-LM3** `aud-C3` → L151..L200（nextCursor=null）共 **208 行**唯一、加载更多按钮消失、已显示全部审计事件；**AUD-A3** 第三轮自动刷新后 **210 行**唯一、tail 耗尽后不加载更多（不误用 `aud-live-3`）、无错误条、无陷阱 cursor 请求；**AUD-RF1** 手动刷新 500 → 错误条「审计记录加载失败 模拟的审计记录读取失败（错误码：INTERNAL_ERROR） 重试」、已加载历史完整保留（仍 210 行 210 唯一 id 含 L1..L200）、无加载更多按钮；**AUD-RF2** 清除失败后重试成功 → 错误条消失、tail 清空、回到最新第一页 50 行（P1..L40，50 唯一 id）、加载更多按钮重新出现。
  - **结论**：F-01 修复正确；日志与审计同构；`L1..L100 → 自动刷新 N1..N5,L1..L45 → 仍用 tail C2（不回退新 first cursor/诱饵）→ 多轮单调不丢 → 手动刷新成功清 tail/失败保留` 全链路通过；**关闭（closed）**，无回归。

### 2.5 观察项复核：关键字清空即时、审计 aria-controls、封禁 5 状态/倒计时/热加载/5 秒轮询

- **关键字清空即时**（`LogsExplorer.tsx` L27-38、`AuditExplorer.tsx` 对应 `handleKeywordChange`）：输入变化仍 400ms 防抖；空串/纯空白由 onChange 立即 `setKeyword("")`（不等待防抖）；点击清空筛选同时重置 level/instance/keyword。浏览器实测 **LOG-KW**：输入 needle-xyz 防抖后仅 L7（module=needle-xyz，kwApplied=704ms）；清空输入 **111ms** 立即恢复 50 行并发起 `q=null` 请求；**AUD-KW**：needle-xyz 防抖后仅 L7（detail JSON 匹配，aKw=448ms）；清空 **51ms** 立即恢复 50 行并发起 `q=null` 请求（均 <380ms 阈值）。
- **审计 `aria-controls`**（`AuditFeed.tsx` L256-257、L267）：`aria-expanded={isExpanded}`；`aria-controls={isExpanded ? \`audit-detail-${item.id}\` : undefined}`；详情面板 id=`audit-detail-${item.id}`。浏览器实测 **AUD-ARIA1** 折叠态：按钮「展开详情」、`aria-expanded=false`、**不输出 aria-controls**、无详情面板；**AUD-ARIA2**：点击后按钮「收起详情」、`aria-expanded=true`、`aria-controls=audit-detail-1001`、面板存在且含格式化 JSON note L1；**AUD-ARIA3**：再点收起后面板移除、按钮恢复「展开详情」、`aria-expanded=false`、`aria-controls` 移除。
- **封禁页**（`BansPanel.tsx`、`bansModel.ts`、`source-read-bans-types.txt`；因 t60 归档 harness 未覆盖 /bans，TSE 自写 `bans-e2e.mjs` 独立 E2E，**12/12 PASS，exit 0**）：
  - **BANS-01 首屏 loading/热加载说明**：挂起 GET /api/bans 时可见「正在加载封禁记录…」Spinner（loadingSeen=6ms 采样），`role="note"` 显著说明含「bans.json」「自动热加载（≤2s）」「每 5 秒自动刷新」；释放后 114ms 内显示 5 行（gateHeld=1）。
  - **五显示状态**（`banStatusLabel`/`describeBanExpiry`）：**BANS-02** 10.0.0.1 failedCount=2 → 「计数中」、到期列「尚未封禁」、无倒计时；**BANS-03** 10.0.0.2 failedCount=5 → 「1 分钟封禁中」、`到期：2026-12-21 09:20:55 剩余 02:04`；**BANS-04** 10.0.0.3 failedCount=10 → 「10 分钟封禁中」、`到期：2026-12-21 09:30:30 剩余 11:39`；**BANS-05** 10.0.0.4 failedCount=15 → 「永久封禁」、到期列「无到期时间」、无 `到期：`/无 `剩余` 倒计时；**BANS-06** 10.0.0.5 failedCount=6 → 「已到期」、`到期：2026-12-21 09:17:50 已到期`、无倒计时。
  - **BANS-07 倒计时本地每秒递减不发请求**：等待 2.3s 后 10.0.0.2 剩余 `02:04 → 02:02`（减少 2 秒）；期间 `/api/bans` 调用数保持 1 不变（`before=124, after=122, callsBeforeTick=1, callsDuringTick=1`），验证本地 `nowMs` 每秒推进仅用于展示、不触发轮询。
  - **BANS-08 热加载经 5 秒自动刷新可见**：模拟外部修改 bans.json 新增 10.0.0.6（计数中/3/尚未封禁）并更新 lastLoadedAt；无手动点击，页面在 **1816ms** 后经下一次 5s 自动轮询自动出现第 6 行（`calls 1→2`），副标题变为「共 6 条 · bans.json 最近加载：2026-12-21 09:18:50」；新行状态/次数/到期列正确。
  - **BANS-09 暂停/恢复自动刷新**：取消勾选 `#bans-auto-refresh` 后 5.6s 内 `/api/bans` 调用数保持 3（不增）；重新勾选后调用数增为 4（恢复轮询；resumedWaitMs=0）。
  - **BANS-10 手动刷新失败保留数据并重试恢复**：令下一次 `/api/bans` 返回 500 INTERNAL_ERROR 后点击「刷新」→ 125ms 内显示错误条「封禁记录加载失败 模拟的封禁记录读取失败（错误码：INTERNAL_ERROR） 重试」，**已有 6 行仍保留**；点击重试（清除失败）→ 114ms 内错误条消失、6 行仍在（最终 6 行）。
  - GLOBAL-01 pageErrors=[]、GLOBAL-02 externalRequests=[]；`bansCalls=6`、`finalRowCount=6`；1 条 consoleError 为故意 500 的预期日志。
- **结论**：观察项修复均验证通过；`/bans` 五状态/倒计时/热加载/5s 轮询/暂停恢复/错误重试全部通过；无回归。

### 2.6 代码质量、安全静态扫描、文档/证据可复跑性与范围

- **源码静态扫描**（14 个 FE-3 文件非注释行，`static-and-harness-analysis.txt`）：TODO/FIXME/console./debugger/eslint-disable/@ts-ignore/@ts-expect-error/dangerouslySetInnerHTML/innerHTML/eval(/new Function/localStorage/sessionStorage/indexedDB/document.cookie/Storage./fetch("http/mockServer/演示数据 **0 命中**；`npm run lint`（max-warnings=0）exit 0 零告警；`tsc --noEmit` 无诊断；关键模型/组件带 why 注释（logsModel tail 缺口说明、LogsFeed/AuditFeed 首次快照/手动刷新成功计数、AuditFeed aria-controls 条件、bansModel 五状态规则、BansPanel 本地 nowMs 仅倒计时说明）。
- **out 安全扫描**：`Liang12123` 在 out 文本文件（HTML/JS/CSS/TXT/JSON/SVG）**0 命中**；HTML 外部 URL 0、外部 `src/href` 0、外部 script/link/img 0；JS 无 `fetch("http…")` 字面量；JS 外部 URL 字符串均为框架常量/命名空间/文档错误链接（w3.org、react.dev、nextjs.org、core-js LICENSE 等），非运行时资源/API 请求；页面 API 均同源 `/api/*`（browser GLOBAL-02 与 bans GLOBAL-02 均 0 外部请求）。
- **归档 harness 可复跑性**：`t60-fe3-selfcheck/README.md` 描述与脚本实际一致；归档 `run-selfcheck.mjs` 25,700 B/`dc813fd1bc95…`、`browser-selfcheck.mjs` 35,285 B/`ab3458a30629…` 与 t61 记录一致；TSE 输出重定向到 `evidence/t68-fe3/`，未覆盖归档输出；新输出的用例 ID 列表与归档完全相同、计数同为 16/16 与 25/25、全部 ok；harness 用 `web/node_modules/typescript` 真实转译源码、真实 Edge + 缓存 playwright-core，不新增依赖、不写 `web/out`/源码。TSE 自写 `bans-e2e.mjs` 仅存于 `docs/reviews/evidence/t68-fe3/`（证据脚本，不参与产品/项目测试构建），可复跑。
- **文档/结论一致性**：t61 记录（F-01 closed、观察项修复、无新 findings/无回归）与 TSE 独立复跑及代码阅读一致；t60 自检 README/verification.txt 可复跑；`web/README.md` 仍为 WP-FE-0 基线说明（未更新 FE-3 页面细节），FE-3 文档载体为 t60 自检 README、t61 记录与本记录——不构成行为不一致（观察 O-5）。
- **范围/秘密**：TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t68-fe3/`）；14 个 web 源文件、package*/lib/globals、`crates/`、`tests/`、`origin` 未改；`npm ci` 与 `npm run build` 仅重装 `web/node_modules`、重新生成 `web/.next`/`web/out` 构建产物并写本次证据日志；`web/out` 为整合态（含并行 t65 `instancePresentation.ts` 等非 FE-3 页面）；无新增依赖；无真实凭证/敏感数据写入源码或 out。

### 2.7 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。WP-FE-3 日志页/审计页/封禁页 TSE 验证通过（签 2）；t58 F-01 medium 及 t60 观察项全部验证 **closed**；无新 findings；无回归。
- **O-1（观察项，非阻断；npm 顶层 extraneous）**：本轮执行了全新 `npm ci --no-audit --no-fund`（exit 0，added 351 packages，仅 eslint@9.39.5 deprecated warning）；随后 `npm ls --depth=0` exit 0，但仍显示 3 个顶层 extraneous：`@emnapi/runtime@1.11.3`、`@img/sharp-wasm32@0.35.6`、`tslib@2.9.1`——为 npm 对可选/平台依赖安装后的顶层展示，非残留、非 package.json/package-lock 新依赖；不影响 typecheck/lint/build/harness（全部通过）。package-lock 哈希未变 `1f29a880…`，node_modules/.package-lock 351 包。
- **O-2（观察项，非阻断；并行 t65 整合状态）**：并行 t65（WP-FE-1 F-01 low 文案）修改 `components/instance/instancePresentation.ts`（2,212 B/`264d3b3622109ad4…`，mtime 09:00:25），**非 FE-3 14 文件范围**；t65 与 t67 已完成，t63 backend repair、t64 待办。整合 out 含该实例展示改动；FE-3 14 文件全程未变（09:19:44 最终复核）。
- **O-3（观察项，非阻断；out 聚合哈希的构建非确定性）**：本轮 build 后 out 65 文件/1,087,962 B，logs.html 9,844 B、audit.html 9,846 B、bans.html 9,844 B 与 t61 记录一致；逐文件/聚合以本轮 `out-sha256.txt`（聚合 `26ca3855…`）为准。同一源码再次 Next 构建可能因 chunk 哈希/构建标识产生不同字节（总文件数/大小稳定），故 out 聚合仅标识本次捕获，不应当作跨次构建恒等值；FE-3 结论绑定 14 文件源码与本轮构建/自检结果。
- **O-4（范围限制，非阻断）**：**未做真实 Rust `httpx-server`/`httpx-client` 后端联调**，未启动真实服务端；`target/release/httpx-server.exe`/`httpx-client.exe` 虽存在但本轮未使用、不作为通过依据。WP-FE-3 签 2 依据为**受控同源 mock 后端 + 真实 Edge headless 浏览器 E2E + 真实 TS 纯函数回归 + 真实 Next 静态构建**；真实后端集成（真实 API/CSRF/TLS/RSC 静态托管/全页面联调）留待 WP-11/QA 阶段；不声称真实后端联调通过，不代表 R-xx/最终验收通过。
- **O-5（文档观察，非阻断）**：`web/README.md` 仍为 WP-FE-0 基线脚手架说明，未同步 FE-3 页面细节；FE-3 文档载体为 t60 自检 README、t61 记录与本记录；不构成行为不一致。
- **O-6（证据脚本说明，非产品缺陷）**：TSE 自写 `bans-e2e.mjs` 首轮运行时因脚本自身门闸引用被提前清空（`state.gate?.release()` 在 handler 置空后无效）导致 BANS-01 等待超时失败（exit 1）；修正证据脚本（保留 heldGate 引用）后重跑 **12/12 exit 0**。该失败仅属证据脚本缺陷，未涉及产品代码/测试；`evidence/t68-fe3/results.txt` 保留两轮记录，`bans-e2e-output.json` 为修正后成功输出。
- 另：review-log 中他人既有行（t56/t61 等）存在原生 `|`/`||` 导致列数异常；非 t68 引入、未改他人行；t68 行（9 列）与 t68 变更记录条目（3 列）已校验正确。

### 2.8 证据索引（`new/docs/reviews/evidence/t68-fe3/`）

- 快照/范围：`snapshot-sha256.txt`（14 FE-3 文件 + package/lib/globals + t65 instancePresentation + out-before；64 位哈希）、`post-snapshot.txt`（09:19:44 14/14 未变）、`out-sha256.txt`（65 文件逐项 + 聚合）、`context-at-start.txt`、`context-at-end.txt`、`origin-before.txt`、`origin-after.txt`、`final-check.txt`。
- 命令/构建：`results.txt`；`00-node-version.*`、`00-npm-version.*`、`00b-npm-ci.*`、`00-npm-ls.*`、`01-typecheck.*`、`02-lint.*`、`03-build.*`、`post-build-check.txt`。
- 归档 harness：`run-selfcheck-output.json`（16/16）、`run-selfcheck-stderr.txt`；`browser-output.json`（25/25）、`browser-stderr.log`；`harness-hashes.txt`。
- 独立封禁 E2E：`bans-e2e.mjs`（TSE 证据脚本）、`bans-e2e-output.json`（12/12）、`bans-e2e-stderr.log`。
- 代码/静态分析：`static-and-harness-analysis.txt`、`source-read-logsModel.txt`（logsModel L50-150）、`source-read-LogsFeed.txt`（LogsFeed L48-122）、`source-read-AuditFeed.txt`（AuditFeed L52-132）、`source-read-bans-types.txt`（BanRecord/BansResponse/banStatusLabel/Tone/describeBanExpiry 等）、`t60-browser-server-excerpt.txt`（t60 harness mock/static/browser 结构参考）。

## 3. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t60）+ SE review pass（t61 round 2，[`wp-fe3-r2.md`](wp-fe3-r2.md)）+ TSE 验证 passed（本记录 §2，t68）；14 个 FE-3 文件与 t61 记录一致、无 t61 后未复审改动；`npm ci`/typecheck/lint/build exit 0；out 9 路由 Static、logs/audit/bans html 存在、无 server.js/standalone、Liang12123 0、无外链/敏感持久化；归档 harness 16/16 + 25/25；独立 bans E2E 12/12；F-01/观察项全部 closed；origin 未改；观察 O-1…O-6（含 t65 并行状态、未做真实 Rust 后端联调、out 聚合非确定性） |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 09:23 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：14 项 FE-3 文件当前 SHA-256 与字节数 `14/14` 与 `evidence/t68-fe3/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-FE-3 状态已同步。O-1 全新 npm ci 后可选平台依赖展示、O-2 并行 t65（instancePresentation.ts）为整合 out 提供 242B 差异（非 FE-3）、O-3 out 聚合哈希标识本轮构建、O-4 未做真实 Rust 后端联调（签 2 依据为受控同源 mock + Edge E2E + TS 纯函数 + Next 构建，真实集成留待 WP-11/QA）、O-5 README 为 FE-0 基线说明、O-6 TSE 自写 bans 证据脚本首轮门闸 bug 已修正后 12/12 均记录为非阻断观察/范围限制。本次签署仅对上述 14 项 FE-3 文件快照有效，不代表真实后端集成或最终验收。 |

## 4. Gate 结论

- **overall：PASSED（三签齐全，WP-FE-3 正式通过，2026-12-21 09:23 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t61 round 2）+ TSE `passed`（t68）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改；t58 F-01 与 t60 观察项全部 closed；O-1…O-6 为非阻断观察/范围限制。WP-FE-3 仅覆盖 /logs、/audit、/bans 及相关组件/模型的 14 文件前端门禁；**未做真实 Rust 后端联调**（真实 API/CSRF/TLS/RSC 静态托管/全页面集成留待 WP-11/QA 阶段），不代表 WP-FE-0/FE-1/FE-2、任何 R-xx 或最终验收通过。
- 验证结论：**TSE 独立验证 passed**（无阻断/新 findings；t58 F-01 medium 与 t60 观察项均 closed；O-1…O-6 非阻断观察/范围限制）；后续：PM 最终签署（签 3）→ WP-FE-3 达成。
- 本记录仅覆盖 WP-FE-3 日志页/审计页/封禁页（/logs、/audit、/bans 及相关组件/模型）的 WP 门禁；不代表 WP-FE-0/FE-1/FE-2、真实 Rust 后端集成（WP-11/QA）、任何 R-xx 或最终验收通过。验证基于受控同源 mock 后端 + 真实 Edge headless 浏览器 E2E + 真实 Next 静态构建，未做真实后端联调。

*WP-FE-3 日志页 / 审计页 / 封禁页三签记录 · SE（签 1：pass，t61 round 2）· TSE（签 2：passed，t68）· PM（签 3：approved，2026-12-21 09:23 +08:00；真实后端联调留待 WP-11/QA）*
