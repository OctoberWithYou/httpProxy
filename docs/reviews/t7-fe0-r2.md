# Review Record — t23 · WP-FE-0 架构一致性评审 · round 2（t22 修复轮）

| 项 | 内容 |
|---|---|
| 被评审任务 | `t22` repair-round-2（修复 `t5` WP-FE-0；owner：frontend，status=completed） |
| 评审任务 | `t23` review-round-2（kind=review，round 2；reviewer：SE，attempt `b729b456-6ba0-4f07-aa7c-0b7087e81d8b`） |
| 评审日期 | 2026-12-20 |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（三签：owner 自检 → SE review → TSE 验证 → PM 最终签署；FE-01…FE-10/DQ） |
| 被评快照 | 仅 2 个文件相对 round 1 变更：`new/web/src/lib/auth.tsx`（10,879B，23:46:19，重写 epoch/refreshSession/logout 逻辑与注释）与 `new/web/README.md`（20,092B，23:47:32，L63 目录树修正 + §6.2 认证代际说明）；`package.json`/`package-lock.json`/`tsconfig.json`/`eslint.config.mjs`/`next.config.ts`/其他 `src/**` 未变（SE mtime 扫描确认 23:30 后仅此 2 个 web 源文件变更），依赖未变 |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；评审仅写入 `new/docs/reviews/`，未修改任何 frontend 实现文件、测试资产或 `origin/` |

## 1. 结论

- **SE 代码/架构/质量 review（round 2）：`verdict = pass`。**
- t7 round 1 的 **F-01（medium）已关闭**：`AuthProvider` 新增 `authEpochRef` 认证代际，所有改变认证状态的事件（`applySession`/`clearSession`/login 成功/logout 入口与清态）均递增代际并使旧的在途 `refreshSession()` 失效；`refreshSession` 在成功/401/网络错误各分支写状态前校验 `mounted && epoch === probeEpoch`，过期结果只返回当前 `userRef.current !== null`、不写任何状态或提示；`finally` 仅在 `refreshPromiseRef.current === promise` 时清引用并 `setLoading(false)`。原两个竞态（登录成功后迟到旧 401 清掉新会话；登出后迟到旧 200 恢复登录态）及扩展场景（旧网络错误、logout 在途旧 200、全局 401 后旧探测到达）从代码上均被正确丢弃。
- **F-02（low）已关闭**：`web/README.md:63` 目录树摘要已改为 `scripts: dev / build / typecheck / lint；依赖 next/react/react-dom + TS/@types + ESLint 相关 devDependencies（eslint、eslint-config-next）`，与 §1/§2/§3 及 `package.json` 一致；§6.2 已补充 epoch 语义、各状态分支的 epoch 条件、过期结果丢弃、finally 身份判定与 login/logout 递增说明，内容与实现一致。
- 无新增 blocker/high/medium/low findings；未发现回归。t7 round 1 的 FE-01…FE-10 通过项在本轮变更后仍满足（仅 `auth.tsx` 逻辑增强与 README 文档更新，其余文件未动；typecheck/lint/build exit 0）。
- **三签状态**：SE 签（pass）已具备；TSE 验证（签 2）与 PM 最终签署（签 3）待进行；本评审不代签。FE-0 的架构闸门已通过（WP-FE-1/2/3 可基于 FE-0 基础开发），但 WP-FE-0 的三签完成/后续页面任务的释放由 PM 按依赖与三签门禁执行；TSE 验证应包含 UI/浏览器运行时行为（本评审为静态+构建验证）。

## 2. 本轮独立验证证据

| 检查 | 命令/方法 | 结果 |
|---|---|---|
| 类型检查 | `cd web; npm run typecheck`（`tsc --noEmit`） | exit 0，无诊断（Node v24.13.0 / npm 11.6.2） |
| Lint | `cd web; npm run lint`（`eslint . --max-warnings=0`） | exit 0，无输出（0 error / 0 warning）；本轮新增注释/代码未引入 lint 抑制（仍仅 `polling.ts:173` 原有合规 eslint-disable） |
| 构建/静态导出 | `cd web; npm run build`（Next.js 16.5.3 Turbopack） | exit 0；`/`、`/_not-found`、`/login` 全部 `○ (Static)` |
| `out` 产物扫描 | 文件数/大小、`Liang12123`、HTML/JS 外链、server.js | 28 文件 / 711,082B；`out/index.html`=True、`out/login.html`=True、`out/server.js`=False；`Liang12123` 0 命中；JS `fonts.googleapis/cdn./unpkg.com/jsdelivr` 0 命中 |
| 变更范围核对 | mtime 扫描 `web/**`（排除 node_modules/.next/out）23:30 后；读 `auth.tsx` 全文、README 相关段 | 仅 `web/src/lib/auth.tsx`（10,879B，23:46:19）与 `web/README.md`（20,092B，23:47:32）；依赖/配置/其他源码未变；`origin` 未变 |
| F-01 实现审阅（逐路径） | 阅读 `web/src/lib/auth.tsx` 全文 242 行 | 见 §3 逐路径核对；逻辑正确、注释解释了 why（代际、先登记/丢弃、finally 身份判定），无未解释的死代码/TODO/占位/调试残留 |
| owner 自检回归证据（t22） | 阅读 t22 完整自检输出 | t22 自检：确定性 Node harness（用项目 TypeScript 转译真实 `auth.tsx`，deferred/mocked `authApi.session`、最小 hooks 运行时）23/23 断言 PASS，覆盖 A/A2/B/B2/C/D 及「去掉所有 `authEpochRef.current += 1` 的敏感性对照 → 5 项 stale 场景失败」；真实构建浏览器 E2E（本机 Edge headless + 临时 playwright-core + 可控 hold/release 同源 mock `/api/auth/session`）8/8 PASS（A 登录成功→旧探测 401 后仍停留 `/`、user=admin、无失效提示；B 登出→旧探测 200 后仍 `/login` 无 AppShell/user-chip；B2 旧 401 仍 `/login` 无 alert；C 正常登录/退出不回归；pageErrors=0、externalRequests=0）；t22 最终 `npm ci`/lint/typecheck/build 全 exit 0。临时 harness/E2E 未入库、未新增依赖；SE 未复跑其临时脚本（已清理），但已独立复跑 typecheck/lint/build 并逐行审阅实现，证据与实现逻辑一致 |

## 3. F-01 修复逐路径核对（`web/src/lib/auth.tsx`）

| 场景/路径 | 实现核对 | 结论 |
|---|---|---|
| 代际来源 | `authEpochRef = useRef(0)`（L78）；`applySession` 开头 `+= 1`（L82）；`clearSession` 开头 `+= 1`（L93）；`login` 成功返回后先 `+= 1` + `refreshPromiseRef.current = null`（L176-177），再 `applySession`（再 +1）；`logout` 入口 `+= 1` + `refreshPromiseRef.current = null`（L194-195），`finally` 中 mounted 分支 `clearSession()`（再 +1）/卸载分支显式 `+= 1`（L210-219）；全局 401 回调 `refreshPromiseRef.current = null` + `clearSession()`（L104-110） | 所有认证状态/意图变化均推进代际并解除旧 Promise 复用；login 的双重递增已在注释与 README 说明（无害的纵深保证） |
| `refreshSession` 捕获与成功分支 | 发请求前 `const probeEpoch = authEpochRef.current`（L123）；`await authApi.session()` 成功后检查 `if (!mountedRef.current \|\| authEpochRef.current !== probeEpoch) return userRef.current !== null;`（L129-133）；仅当未变才 `applySession(session)`（L134，内部 +1）并返回 true | 旧 200（如登出后迟到 200）代际不匹配 → 直接返回当前状态，不调用 applySession、不恢复 user/csrf |
| `refreshSession` 401/网络错误分支 | catch 开头同样检查 `!mounted \|\| epoch !== probeEpoch` → 直接 `return userRef.current !== null`（L137-140）；未变才进入 401（`hadSession` → `clearSession` + `setSessionError(null)` + 必要时 `setSessionNotice`，返回 false）或网络/5xx（`setSessionError(...)`，返回 `userRef.current !== null`）（L141-150） | 旧 401 不再清掉新登录会话；旧网络错误不写 `sessionError`；新探测仍正常工作 |
| `refreshSession` finally | `if (promise !== null && refreshPromiseRef.current === promise) { refreshPromiseRef.current = null; if (mountedRef.current) setLoading(false); }`（L151-158） | 被 login/logout/全局 401 解除复用的旧 Promise 收尾时不会清掉新探测引用或把新探测期间 loading 误置 false；当前探测正常收尾清引用并结束 loading |
| 登录场景 A（/login 首探挂起 → login 成功 → 旧 401） | 旧探测 probeEpoch=E；login 成功：epoch→E+1、ref=null、applySession→E+2、user=admin/csrf=新、loading=false、notice=null；AppShell 新 `refreshSession` 新建（ref 已是 null）探测 probeEpoch=E+2；旧探测 401 到达：epoch(E+2)≠probeEpoch(E) → 返回 `userRef.current !== null`（true），不 clearSession/不设 notice；旧 finally：ref 指向新探测 ≠ 旧 promise → 不动 ref/loading | 通过（t22 Node harness A/A2 与浏览器 A 亦证） |
| 登出场景 B（AppShell 探测在途 → logout → 旧 200） | logout 入口 epoch++、ref=null；可能新建探测 Q 捕获入口后的 epoch，但 logout finally `clearSession()` 再 epoch++、清态、notice、loading=false；旧探测/在 Q 探测结果到达时 epoch 不匹配 → 仅返回当前 false；若 Q 在 logout finally 前 200，则 finally 随后 clearSession 清态保证最终未登录 | 通过（t22 Node harness B/B2 与浏览器 B/B2 亦证） |
| 全局 401 清态与旧探测 | handler `refreshPromiseRef.current=null` + `clearSession()`（epoch++）+ 提示；旧探测迟到 200/401/网络错误均代际不匹配被丢弃；新探测不受旧 finally 影响（ref 已指向新 promise） | 通过（t22 Node harness C） |
| 正常 fresh boot 401 / 5xx / 正常 200 | 初始 epoch 0 与 probeEpoch 一致 → 401 清态（无 notice 因 hadSession=false）、网络/5xx 设 `sessionError` 并结束 loading、200 applySession 并清除 sessionError；与 round 1 行为一致 | 通过（t22 Node harness D 与 SE 代码审阅；typecheck/lint/build 通过） |
| 只读/秘密边界 | 未新增任何存储/网络/秘密写入；仍仅 React 内存态 `user/csrfToken/expiresAt`；日志/提示文本不含凭据 | 通过 |

**观察（非 finding、不阻断）**：① t22 的并发回归 harness 与 Edge E2E 脚本为 owner 临时自检、未入库（t22 说明其为遵守 inScope 未新增测试文件/依赖）；建议 TSE/QA 在后续浏览器 E2E 中固化「登录首探挂起→登录成功→旧探测 401」「探测挂起→登出→旧探测 200/401」用例，作为长期回归资产（FE-0 范围/质量门禁未要求 FE-0 自带测试框架，故不作为本轮阻断项）。② `refreshSession` 使用 `let promise = null; promise = (async () => { ... finally { ... promise ... } })()` 的自引用模式依赖 `authApi.session()` 返回 Promise（真实 `apiFetch` 为 async 函数，满足）；已通过 typecheck/lint/build 与审阅确认，无实际问题。

## 4. F-02 修复核对（`web/README.md`）

- L63 现为：`├─ package.json          scripts: dev / build / typecheck / lint；依赖 next/react/react-dom + TS/@types + ESLint 相关 devDependencies（eslint、eslint-config-next）` —— 与 `package.json`（scripts 含 `lint: eslint . --max-warnings=0`；devDependencies 含 eslint@9.39.5、eslint-config-next@16.5.3）及 README §1/§2/§3 一致；t22 亦核对目录树其余条目与实际一致。**F-02 closed**。
- §6.2 认证上下文已更新：L147 并发复用说明；L148 epoch 定义（applySession/clearSession/login/logout）；L149-154 refreshSession 捕获 epoch、200/401/网络 5xx 条件、「过期会话探测结果被丢弃」不调用 applySession/clearSession/setSessionError/setSessionNotice/setLoading、只返回当前真实登录态；L154 finally 身份判定；L155 login 成功后立即递增 epoch + 解除旧复用 + applySession 再递增；L156 logout 入口/ finally；与 `auth.tsx` 实现逐条一致；目录树 auth.tsx 行（L82）同步注明 epoch。文档同步达标。

## 5. 质量门禁复核（quality-gate v1.0，FE-01…FE-10 / DQ）

- **FE-01 类型**：`tsc --noEmit` exit 0；strict/noUncheckedIndexedAccess/noUnusedLocals/Parameters 保持；无 `any`/`@ts-ignore`。
- **FE-02 lint**：`eslint . --max-warnings=0` exit 0 零输出；未新增 eslint-disable。
- **FE-03 构建/静态导出**：Next 16.5.3 build exit 0，三路由 Static；`out` 28 文件、无 server.js、`Liang12123` 0、无 JS 外链。
- **FE-04/FE-05/FE-06/FE-07/FE-08/FE-10**：本轮未改 DTO/api/登录/AppShell/公共组件/轮询/依赖，round 1 通过项保持；`auth.tsx` 修改仅增强并发正确性，不改变对外接口/行为契约（除修复竞态）；a11y 无回退。
- **FE-09 可读性/注释/无死代码/TODO**：`auth.tsx` 模块 docstring 与 `AuthContextValue.refreshSession` 注释更新；epoch 相关代码每处有 why 注释（L11-13、L75-77、L81-82、L92-93、L105-106、L121-123、L129-131、L137-138、L152-153、L173-175、L192-193、L204-205 等）；命名清晰（`authEpochRef`、`probeEpoch`、`promise`）；无 TODO/FIXME/占位/调试/注释代码；控制流虽因身份判定略增复杂度但结构清晰、注释充分；README 说明完整；无未解释的魔法行为。
- **范围/秘密**：仅改 `web/src/lib/auth.tsx` 与 `web/README.md`；未动 `package.json`/lock/依赖、M0 冻结文件、测试资产或 `origin/`；仍无持久化敏感状态/默认口令；无新增外部请求。

## 6. Gate 记录（FE-0 / t23）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（frontend，t22） | 已提供 | 仅 2 文件变更说明；逐条 F-01/F-02 对应；Node harness 23/23（含敏感性对照 5 项失败）、Edge headless E2E 8/8、`npm ci`/lint/typecheck/build 全 exit 0；临时脚本已清理未入库 |
| SE 代码/架构/质量 review（t23，签 1） | **pass** | F-01 medium closed（epoch 机制逐路径核对 + 证据一致）；F-02 low closed；无新 findings；SE 独立复跑 typecheck/lint/build exit 0 与 out 扫描；仅写本记录与 `review-log.md`；未改实现 |
| TSE 验证（签 2） | **待进行** | 建议 TSE 复核：typecheck/lint/build（或 npm ci 重装后整链）、out 产物与无外链/无默认口令、F-01 并发时序（可用 t22 同类 deferred mock 或浏览器 hold/release 场景复验，并考虑固化回归资产到 QA/浏览器 E2E）、auth.tsx/README diff 范围与 origin 未改；签署写入本记录或对应验证记录 |
| PM 最终签署（签 3） | **待进行** | 待 TSE 验证 passed 后核对三签材料并签署 `approved` |
| Gate 结论 | **SE review PASS；FE-0 三签尚未齐全（待 TSE passed + PM approved）** | 本评审不代签 TSE/PM；FE-1/2/3 的架构基础已具备（SE 架构闸门通过），正式任务释放按 PM 的三签/依赖门禁执行 |

*Review Record t23 · SE · 2026-12-20（round 2，verdict=pass）；本评审仅写入 `new/docs/reviews/`，未修改 frontend 实现文件、测试资产或 `origin/`。*