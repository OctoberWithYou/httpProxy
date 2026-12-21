# Milestone Record — FE-0 · WP-FE-0 Next.js 脚手架、静态导出、API 客户端、登录页与 AppShell（t22 修复后的冻结快照）

| 项 | 内容 |
|---|---|
| 里程碑 | **FE-0 / WP-FE-0** — Next.js 16 App Router 静态导出脚手架、全量 DTO 类型、同源 API 客户端、AuthContext（含认证代际 epoch 竞态修复）、登录页、AppShell 与公共组件 |
| 记录日期 | 2026-12-21（验证窗口 2026-12-20 23:54–2026-12-21 00:00 +08:00） |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（三签：owner 自检 → SE review `pass` → TSE 验证 `passed` → PM 最终签署 `approved`；**缺一签 FE-0 不算达成**；FE-01…FE-10/DQ） |
| 关联任务 | `t5` WP-FE-0（owner：frontend）→ `t7` SE round 1 `needs_revision`（F-01 medium：认证探测竞态；F-02 low：README 目录树/§6.2 漂移；见 [`t7-fe0-r1.md`](t7-fe0-r1.md)）→ `t22` repair-round-2（仅改 `web/src/lib/auth.tsx` 与 `web/README.md`）→ `t23` SE round 2 **`verdict=pass`**（[`t7-fe0-r2.md`](t7-fe0-r2.md)）→ **`t26` TSE 独立验证（本记录；attempt 1，attempt_id `2ea05612-0e31-482e-b6e1-cbae700977c6`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 00:03 +08:00） |
| 被验证快照 | `web/` 内 **25 个 FE-0 文件**（7 个顶层配置/锁/README + `src/` 18 个源码文件）逐文件 SHA-256/字节数/mtime 清单：[`evidence/t26-fe0/snapshot-sha256.txt`](evidence/t26-fe0/snapshot-sha256.txt)。关键：`web/src/lib/auth.tsx` 10,879 B / `0b169c89132a4660d296a3bbd954923448b24c3765d3ec6059f53af3f1addab3`（mtime 23:46:19）；`web/README.md` 20,092 B / `aeae77a359b927082fd555a2cc6c9e1c3e34cc8645f0af9eafbd5e1a042a1f84`（23:47:32）；`web/package.json` 673 B / `02b8f1561ab9225cad841f11d79158ee13909e1e819c13133e416b4c0f741b2a`（22:38:48）；`web/package-lock.json` 219,808 B / `1f29a880caa47c92b3f041e8eefc05b7172300ff50e43f00ac2566240c51911d`（22:36:45）；`next.config.ts` 388 B / `bd6e55bd…`；`tsconfig.json` 957 B / `b7e5696e…`；`eslint.config.mjs` 747 B / `10f4af02…` |
| 快照冻结核对 | 验证前（23:54:12）25 文件哈希已记录；**无任何 web 源/配置文件 mtime 晚于 t23 评审记录（23:51:25）**，相对 round 1 仅 `auth.tsx` 与 `README.md` 变更（与 t23 记录一致）；`npm ci` → typecheck → lint → build 之后以及最终复核（2026-12-21 00:00:26）**25/25 哈希与字节数均未变**（`changed=[] missing=[]`）；`package-lock.json` 哈希保持 `1f29a880…` 未变；无新依赖 |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（[`origin-before.txt`](evidence/t26-fe0/origin-before.txt) / [`origin-after.txt`](evidence/t26-fe0/origin-after.txt)）；TSE 未修改 `web/`、`crates/`、`scripts/`、`tests/` 或 `origin`，仅写 `docs/reviews/`（含 `evidence/t26-fe0/` 证据与临时 harness）与 `web/node_modules`/`.next`/`out` 构建产物 |
| 验证证据目录 | [`evidence/t26-fe0/`](evidence/t26-fe0/)：`snapshot-sha256.txt`、`pre-snapshot.txt`、`results.txt`、`01-npm-ci.*`、`02-typecheck.*`、`03-lint.*`、`04-build.*`、`out-and-static-scan.txt`、`auth-race-harness.cjs`、`auth-race-harness.log`、`readme-and-anchors.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-20 | [`t7-fe0-r2.md`](t7-fe0-r2.md)（t23 round 2）：t7 F-01/F-02 全部 closed，无新 findings；FE-01…FE-10/DQ 通过；SE 独立复跑 typecheck/lint/build 与 out 扫描 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §3：独立复跑 `npm ci`/typecheck/lint/build 全 exit 0；out 28 文件/711,082 B 与 t23 记录一致；源码/产物无默认口令、无外链资源、无敏感持久化；独立 Node 并发 harness 51/51 检查通过（A/A2/B/B2/C/D + 敏感性对照）；25/25 快照前后一致；origin 未改 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 00:03（+08:00） | PM 核对 owner 自检（t22）、SE t23 pass、TSE t26 passed 与最终 FE-0 快照；独立只读复核 25/25 哈希/字节数一致（`ok=25 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding |
| 里程碑结论 | — | **PASSED（三签齐全，FE-0 正式达成）** | 2026-12-21 00:03（+08:00） | SE pass + TSE passed + PM approved；观察项 O-1/O-2/O-3 按记录承接至后续 QA/实现，不阻断 FE-0 |

## 1. Owner 自检（t22，前置材料）

- 自检任务：`t22` repair-round-2（owner：frontend，status=completed）；修复对象为 t7 round 1 的 F-01（medium）/F-02（low），仅改 2 个文件：`new/web/src/lib/auth.tsx`、`new/web/README.md`；未触碰 `origin`、`new/docs`、M0 冻结 27 文件、`package.json` 或依赖。
- **F-01（认证竞态）修复**：`AuthProvider` 新增 `authEpochRef` 认证代际（`applySession`/`clearSession` 开头递增；`login` 成功先递增 + `refreshPromiseRef=null` 再 `applySession` 再递增；`logout` 入口递增 + 清 ref，`finally` mounted 分支 `clearSession` 再递增/卸载分支显式递增；全局 401 回调清 ref + `clearSession` + 提示）；`refreshSession` 发请求前捕获 `probeEpoch`，成功/401/网络错误分支写状态前均校验 `mounted && authEpochRef.current === probeEpoch`，过期结果只返回 `userRef.current !== null`、不写任何状态/提示；`finally` 仅当 `refreshPromiseRef.current === promise` 才清引用并 `setLoading(false)`。
- **F-02（README）修复**：L63 目录树更新为 `scripts: dev / build / typecheck / lint；依赖 next/react/react-dom + TS/@types + ESLint 相关 devDependencies（eslint、eslint-config-next）`；§6.2 补充认证代际（epoch）、refreshSession 200/401/网络 5xx 的 epoch 条件、过期探测结果丢弃、`finally` 身份判定与 login/logout 递增语义。
- t22 自检证据（来自 t22 输出与 t23 记录）：Node 确定性 harness（真实 `auth.tsx` 转译 + deferred session + 最小 hooks 运行时）**23/23 PASS**；敏感性对照（去掉所有 epoch 递增）5 项 stale 场景失败；Edge headless 浏览器 E2E **8/8 PASS**（pageErrors=0、externalRequests=0）；`npm ci`/lint/typecheck/build 全 exit 0；临时脚本未入库、未新增依赖。TSE 在本记录 §3 用独立 harness 与全新构建复验了实现行为（未复用 t22 临时脚本）。

## 2. SE 代码/架构/质量 review（签 1）

- **记录**：[`t7-fe0-r2.md`](t7-fe0-r2.md)（t23 round 2，2026-12-20）—— **`verdict = pass`**；t7 F-01（medium）/F-02（low）全部 closed；无新 findings；FE-01…FE-10/DQ 适用项通过；SE 独立复测 typecheck/lint/build exit 0、out 28 文件/711,082 B、`Liang12123` 0 命中、无 server.js/无 JS 外链；逐路径核对 epoch 逻辑（A/A2/B/B2/C/D）。
- SE 记录明确：本结论仅为签 1，TSE 验证（签 2）与 PM 最终签署（签 3）待进行；建议 TSE 复核 typecheck/lint/build（或 `npm ci` 重装后整链）、out 产物与无外链/无默认口令、F-01 并发时序（t22 同类 deferred mock 或浏览器 hold/release）以及 auth.tsx/README 范围与 origin 未改。本记录 §3 已逐项执行。
- 范围核对：SE 记录被评快照为仅 `auth.tsx`（10,879 B，23:46:19）与 `README.md`（20,092 B，23:47:32）相对 round 1 变更；TSE 独立 mtime/哈希扫描确认当前 25 个 FE-0 文件与 t23 被评快照一致，无 SE pass 后未复审改动。

## 3. TSE 独立验证（签 2）

### 3.1 结论

**TSE 验证结论：`passed`（签 2）。** 在 SE t23 pass 覆盖的 FE-0 快照上，TSE 于 2026-12-20 23:54–2026-12-21 00:00（+08:00）独立完成：快照前后哈希核对、`npm ci` 重装后整链（typecheck → lint → build）实跑、out 产物/秘密/外链/持久化扫描、独立认证代际并发 harness（51 检查，含敏感性对照）、README/实现一致性核对、origin 核查。**全部通过，无阻断 finding**；FE-0 仍须 PM 最终签署（签 3）后方算达成；本记录不代签 SE/PM。

### 3.2 验证环境

| 项 | 值 |
|---|---|
| 工作目录 | `D:\proxy\new\web`（构建产物写入 `web/.next`、`web/out`；`npm ci` 重装 `web/node_modules`）；`new/` 非 git 仓库，快照身份以 25 文件 SHA-256 + mtime 为准 |
| 运行时/工具 | Node **v24.13.0**；npm **11.6.2**；Next.js **16.5.3**（Turbopack）；TypeScript **5.9.3**；ESLint **9.39.5**（flat config） |
| 时间窗口（+08:00） | 快照采集 23:54:12；npm ci 23:54–23:58（185.8s）；typecheck/lint/build 23:58；最终快照复核 2026-12-21 00:00:26 |

### 3.3 快照绑定（验证前后哈希核对）

| 阶段 | 时间（+08:00） | 核对结果 | 证据 |
|---|---|---|---|
| 验证前 | 2026-12-20 23:54:12 | 25/25 文件采集 SHA-256/大小/mtime；**无 web 源/配置 mtime > t23 记录 23:51:25**；相对 round 1 仅 `auth.tsx`（10,879 B / 23:46:19 / `0b169c89…`）与 `README.md`（20,092 B / 23:47:32 / `aeae77a3…`）变更；`package.json`/`package-lock.json`/`tsconfig.json`/`eslint.config.mjs`/`next.config.ts`/其余 17 个 `src/**` 未动 | `pre-snapshot.txt`、`snapshot-sha256.txt` |
| 构建后 & 最终 | 2026-12-20 23:58:29、2026-12-21 00:00:26 | `npm ci`→typecheck→lint→build 后 **25/25 哈希与字节数未变**（changed=[] missing=[]）；`package-lock.json` 保持 `1f29a880…`（219,808 B）；无 web 文件 mtime > 23:51:25 | `out-and-static-scan.txt`、`readme-and-anchors.txt` |
| `origin` | 验证前后 | `git status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` | `origin-before.txt`、`origin-after.txt` |

### 3.4 独立实跑命令与结果（`D:\proxy\new\web`；日志在 `evidence/t26-fe0/`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `npm ci` | **0** | `added 351 packages, and audited 352 packages in 3m`；`found 0 vulnerabilities`；仅 npm 生命周期提示 `npm warn deprecated eslint@9.39.5`（非 lint 告警）；耗时 185.8s | `01-npm-ci.stdout.log` / `.stderr.log` |
| 02 | `npm run typecheck`（`tsc --noEmit`） | **0** | 无诊断（stdout 仅 npm 脚本横幅）；耗时 3.7s | `02-typecheck.stdout.log` / `.stderr.log` |
| 03 | `npm run lint`（`eslint . --max-warnings=0`） | **0** | 无 ESLint 输出（**0 error / 0 warning**）；耗时 8.3s；无新增 eslint-disable | `03-lint.stdout.log` / `.stderr.log` |
| 04 | `npm run build`（`next build`） | **0** | `▲ Next.js 16.5.3 (Turbopack)`；`✓ Compiled successfully in 843ms`；`Finished TypeScript`；路由 `┌ ○ /`、`├ ○ /_not-found`、`└ ○ /login` 全部 `○ (Static)`；耗时 10.8s | `04-build.stdout.log` / `.stderr.log` |

`results.txt` 记录以上四条 `NPM … exit=0` 与耗时。

### 3.5 out 静态产物、秘密与安全扫描（`out-and-static-scan.txt`）

- **产物**：`web/out/` **28 文件 / 711,082 B**（与 t22 自检、t23 SE 复测记录完全一致）；`_next/static` 15 文件 / 646,984 B；`out/index.html`=存在、`out/login.html`=存在、`out/404.html`=存在；`out/server.js`=**不存在**、`out/standalone` 与 `web/.next/standalone` 均不存在；顶层条目：`404.html`、`_not-found(.html/.txt)`、`index.html/.txt`、`login(.html/.txt)`、`_next`、`_next._tree.txt`、`__next.!KGFwcCk`（Next 16 静态导出内部条目）等。纯静态 HTML/JS/CSS，无 Node 运行时产物。
- **默认口令 `Liang12123`**：`out/` 全部文本类产物（html/js/css/json/txt/map/svg 等）**0 命中**；`web/src/**`、`web/README.md`、`web/next.config.ts`、`web/tsconfig.json`、`web/eslint.config.mjs`、`web/package.json` **0 命中**。
- **外链资源**：4 个 HTML 文件外部 URL 0 个、`src/href` 外部属性 0 个；CSS 中唯一 `www.w3.org` 为 `data:image/svg+xml` 内 SVG 命名空间（非网络请求），无外部 `url()`/`@import`；JS 中 `fetch("http…")` 字面量 0、外部 `src=` 字面量 0。JS 内出现的 `react.dev`（错误文档 URL 字符串 `https://react.dev/errors/…`）、`nextjs.org/docs/messages/…`（错误提示文本）、`github.com/zloirock/core-js/…/LICENSE`（core-js 许可注释）、`www.w3.org/2000/svg`（DOM 命名空间常量）均为框架字符串，不是资源加载。
- **敏感持久化**：`web/src/**` 非注释代码行对 `localStorage`/`sessionStorage`/`indexedDB`/`document.cookie`/`Storage.getItem|setItem` 扫描 **0 命中**（仅 `api.ts:10`、`auth.tsx:7` 的文档注释声明“绝不写入”）；`api.ts` 使用 `credentials: "same-origin"`（HttpOnly 会话 Cookie 由浏览器携带）；`auth.tsx` 的 user/csrfToken/expiresAt 仅 React 内存状态。
- **依赖未变**：`package.json` 依赖仅 next 16.5.3 / react 19.3.1 / react-dom 19.3.1 + `@types/*`、eslint 9.39.5、eslint-config-next 16.5.3、typescript 5.9.3；`package-lock.json` 哈希验证前后一致（`1f29a880…`）；t22/t26 未引入新依赖。

### 3.6 F-01 认证代际竞态修复复核（独立复现）与 F-02 README 核对

**A. 实现与 t23/t22 证据一致性**（`readme-and-anchors.txt`）：

- `web/src/lib/auth.tsx` **242 行**、10,879 B，与 t23 记录一致；t23 引用的行锚点逐项核对一致：L78 `authEpochRef = useRef(0)`；L82 `applySession` 递增；L93 `clearSession` 递增；L123 `const probeEpoch = authEpochRef.current`；L129–133 成功分支 `!mountedRef.current || authEpochRef.current !== probeEpoch` 丢弃并返回 `userRef.current !== null`；L137–140 catch 分支同样先判 epoch；L154–156 `finally` 仅当 `refreshPromiseRef.current === promise` 才清引用并 `setLoading(false)`；L176–177 login 成功递增 + `refreshPromiseRef.current = null`；L194–195 logout 入口递增 + 清 ref；L210–219 finally mounted 清态/卸载分支显式递增；L104–110 全局 401 回调清 ref + `clearSession` + 提示。
- **F-02 README**：L63 与 `package.json` scripts（dev/build/typecheck/lint）及依赖一致；§6.2 八项检查全部为真：认证代际（epoch）定义、`authEpochRef`、发请求前捕获 epoch、过期结果不调用 `applySession`/`clearSession`/`setSessionError`/`setSessionNotice`/`setLoading`、`finally` 身份判定、login 成功双重递增 + 解除旧复用、logout 入口/finally、200/401/网络 5xx 的 epoch 条件；与当前 `auth.tsx` 逐条一致。

**B. TSE 独立并发 harness**（`auth-race-harness.cjs` → `auth-race-harness.log`）：

- 方法：用项目自身 TypeScript 5.9.3 在内存中转译**真实 `web/src/lib/auth.tsx`**（不修改产品文件），在最小确定性 React hooks 运行时（useState/useRef/useCallback/useMemo/useEffect/createContext，按 hook 顺序插槽、deps 比较、effect 清理）中运行；`authApi.session/login/logout` 与全局 401 回调为可控 deferred mock；每个场景按“挂载 → 挂起探测 → 触发登录/登出/全局 401 → 释放旧探测 → 观察状态”推进，并在状态变化后重新渲染读取 context。
- 结果：**`AUTH_RACE_HARNESS_SUMMARY: checks=51 failed=0`**（全部 PASS）。覆盖：
  | 场景 | 驱动时序 | 关键断言（全部 PASS） |
  |---|---|---|
  | **A** 登录首探挂起 → 登录成功 → 旧 401 | 挂载探测 P1 挂起；`login()` 成功（csrf-login）；发起新探测 P2；P1 reject 401 | 旧 401 后 user 仍 admin、csrf 仍 `csrf-login`、无 sessionNotice/sessionError；旧 finally 不清 P2 引用（再次 `refreshSession()` 返回同一 Promise、session 调用仍为 2）；P2 返回 200 后 `csrf-after-p2` 生效、loading=false |
  | **A2** 旧网络错误 | P1 挂起；login 成功；P1 reject `network down` | user/csrf 保持；sessionError=null、sessionNotice=null |
  | **B** 探测挂起 → 登出完成 → 旧 200 | 初始 200 登录；AppShell 式探测 P2 挂起；`logout()`（带内存 csrf-b）完成；P2 返回 200（csrf-stale） | 登出后 user/csrf=null、无 notice/error；旧 200 到达后 user 仍 null、csrf 仍 null、无 notice |
  | **B2** 登出在途 → 旧 200 | logout 请求挂起期间 P2 返回 200 | csrf 仍 `csrf-b2`（旧 200 不覆盖）；logout 完成后 user/csrf=null、无 notice |
  | **C** 全局 401 清态 → 旧探测 200 | 已登录；探测 P3 挂起；触发全局 401 handler（清态 + 失效提示）；新建探测 Q（并验证重复调用复用同一 Promise，session 调用数为 3）；P3 返回 200；Q 返回 200 | handler 后 user/csrf=null、notice=“登录状态已失效，请重新登录”；旧 200 不恢复用户、不改 notice；Q 200 后 user=admin、csrf=`csrf-c-new` |
  | **D1** fresh 401 | 首次探测 reject 401 | user/csrf=null、loading=false、sessionError=null、sessionNotice=null |
  | **D2** fresh 网络错误 | 首次探测 reject `network unreachable` | user=null、loading=false、sessionError 含消息、sessionNotice=null |
  | **D3** fresh 200 | 首次探测返回会话 | user=admin、csrf=`csrf-d`、loading=false、无 error/notice |
- **敏感性对照（证明 harness 能检出原缺陷）**：在内存副本中移除全部 `authEpochRef.current += 1;`（检测到 ≥4 处被移除）后重跑：A 场景旧 401 **清掉**了新登录会话（user=null）、B 场景登出后旧 200 **恢复**了 user——即无 epoch 修复时 stale 写入确实发生（`SENS.A_without_epoch_stale_401_clears_new_session`、`SENS.B_without_epoch_stale_200_restores_user` 均 PASS 即缺陷复现）。
- 与 t22/t23 证据关系：t22 自检 Node harness 23/23（含 5 项敏感性失败）+ Edge headless E2E 8/8（pageErrors=0、externalRequests=0）；t23 SE 逐路径审阅与独立 typecheck/lint/build。TSE 的 51 项独立检查与 t23 列出的 A/A2/B/B2/C/D 一致通过，未见实现与证据冲突。

### 3.7 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。FE-0（WP-FE-0）TSE 验证通过。
- **O-1（观察项，非阻断）**：t22 的 Edge headless 浏览器 E2E 与 Node harness 为 owner 临时自检、未入库（已在 t22 清理）；TSE 未独立重跑浏览器 E2E，而是以“真实 `auth.tsx` 转译 + 确定性 hooks/deferred 运行时（51 检查，含敏感性对照）”独立复验认证竞态逻辑，并复跑完整构建与静态扫描。SE t23 与 t7 r1 已说明 FE-0 范围未要求自带测试框架（不阻断）；建议 QA 在后续 Playwright UI 测试（`tests/e2e/ui/playwright`）中固化「登录首探挂起→登录成功→旧探测 401」「探测挂起→登出→旧探测 200/401」等竞态用例作为长期回归资产（与 SE t23 观察一致）。
- **O-2（观察项，非阻断）**：`out/_next/static/chunks/*.js` 内含框架文档/错误/许可 URL 字符串（react.dev/errors、nextjs.org/docs/messages、github.com core-js LICENSE、w3.org SVG 命名空间）；经核对均为运行时错误提示/许可注释/命名空间常量，HTML/CSS 无外链资源加载，JS 无 `fetch("http…")`/外部 `src=` 字面量，不构成外链依赖。
- **O-3（观察项，非阻断）**：`npm ci` stderr 有 1 条 npm 生命周期提示 `npm warn deprecated eslint@9.39.5`（来自 npm registry 的包弃用提示，非 ESLint 诊断）；`npm run lint` 本身零输出（0 error/0 warning）。依赖版本由 `package-lock.json` 固定（哈希验证前后一致），t22/t26 未新增/变更依赖。

### 3.8 证据索引（`new/docs/reviews/evidence/t26-fe0/`）

- `snapshot-sha256.txt`（25 文件 SHA-256/大小/mtime，采集 23:54:12）、`pre-snapshot.txt`（关键文件哈希、t23 mtime 对比、无更晚改动）、`readme-and-anchors.txt`（README/package.json/auth.tsx 行锚点、外链上下文、持久化扫描、最终快照复核）。
- `results.txt`；`01-npm-ci.stdout.log`/`.stderr.log`；`02-typecheck.*`；`03-lint.*`；`04-build.*`。
- `out-and-static-scan.txt`（out 文件数/大小/关键文件、`Liang12123` 扫描、HTML/CSS/JS 外链扫描、持久化词扫描、构建后 25/25 快照对比）。
- `auth-race-harness.cjs`（独立 harness 源码，临时证据脚本，非产品代码），`auth-race-harness.log`（51/51 PASS + 敏感性对照输出）。
- `origin-before.txt`、`origin-after.txt`（HEAD `d64ae14ab4fcba4422797012d37c149a50881614`；status/diff 空）。

## 4. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t22）+ SE review pass（t23，[`t7-fe0-r2.md`](t7-fe0-r2.md)）+ TSE 验证 passed（本记录 §3，t26）；最终快照 25 文件哈希前后一致、无 t23 后未复审改动；`origin` 未改；无阻断 findings；O-1/O-2/O-3 为观察项 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 00:03 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：25 个 FE-0 web 文件当前 SHA-256 与字节数 `25/25` 与 `evidence/t26-fe0/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 FE-0 状态已同步。本次签署仅对上述 25 文件快照有效，后续页面/功能变更须重走相应评审与验证；FE-1/2/3 自本记录签署后可进入排期。 |

## 5. Gate 结论

- **overall：PASSED（三签齐全，FE-0 正式达成，2026-12-21 00:03 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t23）+ TSE `passed`（t26）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改。FE-0 仅覆盖 Next.js 脚手架/静态导出/API 客户端/登录页/AppShell/认证基础，不代表产品需求（R-xx）或后续管理页面通过；观察项 O-1/O-2/O-3 仍按记录由后续 QA/实现承接。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；O-1/O-2/O-3 非阻断）；后续：PM 最终签署（签 3）→ FE-0 达成 → 按 PM 三签/依赖门禁放行 WP-FE-1/2/3。
- 本记录仅覆盖 FE-0 里程碑门禁（脚手架/静态导出/API 客户端/登录页/AppShell/认证基础），不代表产品需求（R-xx）或后续管理页面通过；WP-FE-1/2/3 页面与浏览器 E2E 属后续任务/验收范围。

*Milestone Record FE-0 · 三签完成：SE（签 1：pass）· TSE（签 2：passed）· PM（签 3：approved）· 2026-12-21 00:03 +08:00*
