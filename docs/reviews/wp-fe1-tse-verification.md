# TSE 验证记录 — WP-FE-1 总览页与实例管理页（SE t43 round 1 pass 快照，t45）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-FE-1 总览页与实例管理页**（owner：frontend；t31；含全字段表单与令牌面板）——10 个前端文件：`web/src/app/(app)/page.tsx`、`web/src/app/(app)/instances/page.tsx`、`web/src/components/StatCard.tsx`、`web/src/components/instance/InstanceForm.tsx`、`web/src/components/instance/InstanceTable.tsx`、`web/src/components/instance/TokenPanel.tsx`、`web/src/components/instance/instanceFormModel.ts`、`web/src/components/instance/instancePresentation.ts`、`web/src/components/instance/instance.module.css`、`web/src/components/instance/statCard.module.css` |
| 评审轨迹 | `t31` WP-FE-1 实现 → **`t43` SE round 1 `verdict=pass`**（[`wp-fe1-r1.md`](wp-fe1-r1.md)；仅 1 项 low 非阻断文案 F-01；54 项 owner E2E 宣称在仓库无运行证据，转 TSE 独立复跑）→ **`t45` TSE 独立验证（本记录；attempt 1，attempt_id `c3d88474-400a-4422-8d6e-17c94722e9f4`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 01:14 +08:00，F-01 low 按已登记后续项有条件接受） |
| SE 评审（签 1） | [`wp-fe1-r1.md`](wp-fe1-r1.md)（t43，2026-12-21 00:46:30）：**`verdict=pass`**；无 blocker/high/medium finding；仅 **F-01 low（非阻断，open）**：`instancePresentation.ts:20-23` 的 `PORT_CONFLICT` 处置建议误写“代理端口、隧道端口与目标端口需互不相同”，而契约只规定 `proxyPort`/`tunnelPort` 互异且不与管理端口/其他实例端口冲突；`targetPort` 不参与本地端口冲突校验。SE 独立 typecheck/lint/build exit 0、out 35 文件/814,218 B、静态扫描/源码审查通过 |
| 被验证快照（10 个 FE-1 文件，SHA-256/大小/mtime） | `web/src/app/(app)/page.tsx` 20,769 B / `20f75d5d87ab651e…`（mtime 00:13:37）；`web/src/app/(app)/instances/page.tsx` 13,185 B / `a16c403b44de739f…`（00:13:46）；`web/src/components/StatCard.tsx` 1,623 B / `6e6bf81c151cbbf6…`（00:10:29）；`web/src/components/instance/InstanceForm.tsx` 24,044 B / `f1f5024594c1e14b…`（00:33:04）；`web/src/components/instance/InstanceTable.tsx` 7,688 B / `69f1a48ecac60cfe…`（00:11:05）；`web/src/components/instance/TokenPanel.tsx` 10,232 B / `c64a32c5465db139…`（00:13:54）；`web/src/components/instance/instanceFormModel.ts` 17,372 B / `ac186718164e7ceb…`（00:12:01）；`web/src/components/instance/instancePresentation.ts` 2,086 B / `d69dd68328e9d2a0…`（00:10:20）；`web/src/components/instance/instance.module.css` 10,169 B / `6efec90528fcd1bf…`（00:29:20）；`web/src/components/instance/statCard.module.css` 1,606 B / `584fc5cf373886ea…`（00:10:29）。**10/10 与 SE t43 记录一致，全部早于 t43 记录 mtime 00:46:30，无 t43 后未复审改动** |
| 其他快照核对 | `web/package.json` 673 B / `02b8f156…`、`web/package-lock.json` 219,808 B / `1f29a880…` 未变（无新依赖）；FE-0 25 个冻结文件中 24 个保留且哈希不变（根 `page.tsx` 为 t31 按 WP-FE-1 正式替换，已计入 10 个 FE-1 文件）；**并行 WP-FE-2 WIP：11 个 `web/src` 文件**（`config/*` 5 个、`metrics/*` 6 个/页面；非 FE-1 范围），其中 4 个 mtime 晚于 t43 记录（`metrics` 组件/模型 00:46:23–00:49:16，均在 PM 通知 frontend 暂停 t32 之前）；PM 通知（frontend 已暂停 t32、typecheck/lint/build 通过）后本验证期间**未再变化**。全部 45 个 web 源/配置文件（10 FE-1 + 24 FE-0 保留 + 11 FE-2 WIP）验证前后哈希/大小一致（pre-snapshot 与 post-build-e2e-snapshot：checked=45 changed=[] missing=[]） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt` / `origin-after.txt`）；TSE 未修改 `origin`、`web/` 源码、测试或配置；仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t45-fe1/`）与构建必须的 `web/out`/`web/.next` 产物 |
| 证据目录 | [`evidence/t45-fe1/`](evidence/t45-fe1/)：`pre-snapshot.txt`、`post-snapshot.txt`、`post-build-e2e-snapshot.txt`、`npm-ci.*.log`、`typecheck.*.log`、`lint.*.log`、`build.*.log`、`results.txt`、`out-sha256.txt`、`out-analysis.txt`、`static-quality-and-final.txt`、`origin-before.txt`、`origin-after.txt`、`run/e2e-results.json`、`run/e2e-requests.json`、`run/e2e-console.json`、`run/e2e-console-out.txt`、`run/screenshots/*.png`（15 张）、`tools/fe1_e2e.mjs` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（架构/代码质量 review） | **pass** | 2026-12-21 | [`wp-fe1-r1.md`](wp-fe1-r1.md)（t43 round 1）：10 文件/契约/a11y/秘密/范围逐项通过；仅 F-01 low 非阻断（open）；无 blocker/high/medium |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §3：10/10 快照与 t43 一致、无 t43 后改动；稳定快照独立 typecheck/lint/build exit 0；out 安全扫描通过；**独立 Edge headless + 受控同源 Mock API 运行时 E2E 20/20 通过**（15 张截图、0 未捕获异常、0 应用 console.error、0 外部请求）；F-01 low 已实测复现并如实记录（非阻断、未关闭）；origin 未改 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 01:14（+08:00） | PM 核对 owner 自检（t31）、SE t43 pass、TSE t45 passed 与最终 10 个 FE-1 文件快照；独立只读复核 10/10 哈希与字节数一致（`ok=10 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无 blocker/high/medium。F-01 low 按 quality-gate 由 SE 判非阻断、TSE 如实记录 open，PM 记录**有条件接受**：作为已登记后续小修，必须在最终验收前修正并由 SE/TSE 复核；不阻断本次 WP-FE-1 签署 |
| WP-FE-1 门禁结论 | — | **PASSED（三签齐全，WP-FE-1 正式通过；F-01 low 附后续修正条件）** | 2026-12-21 01:14（+08:00） | SE pass + TSE passed + PM approved；仅覆盖 10 个 FE-1 文件快照与两页面门禁，不代表后续页面/真实后端集成/最终验收 |

## 1. Owner 自检（t31，前置材料）与证据可得性

- t31 自检报告列出 10 个交付文件、总览/实例管理功能要点、全字段表单/令牌面板/可访问性设计与 `typecheck`/`lint`/`build`/out 结果；并宣称 **54 项 Playwright E2E** 通过。
- **SE t43 与本 TSE 在仓库中均未找到 t31 宣称的 54 项 E2E 运行证据**（`docs/reviews/evidence/`、`tests/artifacts/` 无对应运行产物；`tests/e2e/ui/playwright/specs/{overview,instances}.spec.ts` 是依赖真实 Rust 产品的既有 QA E2E 规格）。因此 **TSE 不采信/不引用“54 项通过”作为验证依据**，改为独立执行可信运行时 E2E（见 §3.6）：本记录以 TSE 独立复跑的 **20 项 E2E（15 张截图、完整请求/控制台日志）** 为准。
- 其余 owner 自检所述的 10 文件实现、默认值、校验规则、最小 PATCH、可访问性等由 SE t43 与本 TSE 独立核对（§2、§3）。

## 2. SE 代码/架构/质量 review（签 1）

- [`wp-fe1-r1.md`](wp-fe1-r1.md)（t43，2026-12-21）：**`verdict=pass`**；无 blocker/high/medium；唯一 **F-01 low（非阻断、open）**（`PORT_CONFLICT` 引导误提目标端口）。SE 独立复测：`npm run typecheck` exit 0；`npm run lint`（`eslint . --max-warnings=0`）exit 0 零输出；`npm run build` exit 0（Next.js 16.5.3 Turbopack，`/`、`/instances`、`/login`、`/_not-found` 全 Static；后 `frontend` 暂停后 PM 确认当前构建稳定为 `/`、`/_not-found`、`/config`、`/instances`、`/login`、`/metrics` 全 Static）；SE 当时 out **35 文件 / 814,218 B**、index 9,342 B、instances 10,102 B、login 9,122 B、404 8,607 B、无 `server.js`；`Liang12123` 0 命中、HTML 外链 0；10 文件源码无 TODO/FIXME/console/mock/占位/敏感持久化，真实 API 封装与 CSRF、422/409 映射、15 字段/默认值/最小 PATCH、运行中结构字段禁用、焦点陷阱/Esc/滚动锁、TokenPanel 轮换/复制等逐项通过。
- SE 观察（非 finding）转 TSE 关注：① 54 项 E2E 无证据 → TSE 独立复跑（本记录 §3.6 已完成）；② 并行 WP-FE-2 曾致瞬态 build 失败 → 须在稳定快照重跑 build 并冻结 out 哈希（本记录 §3.2–§3.3：已等 PM 通知 frontend 暂停 t32 后执行）；③ FE-0 `usePolling` 初帧 loading 文案短暂闪烁（非 FE-1 缺陷）；④ a11y 小项（`targetScheme` select 缺 `aria-required`、`targetTlsInsecure` checkbox 缺 `aria-invalid`、令牌按钮缺 `aria-controls`、dialog 背景未设 inert、行内复制按钮可加 aria-label）——均非阻断，TSE 记录未改变签 2 结论；⑤ RSC 点分路径静态托管约定已由 SE 留档，待 WP-11 实现核对；⑥ TokenPanel 完整令牌仅登录后 DOM 展示、不写静态产物/持久化；本记录 §3.4/§3.6 复核一致。
- TSE 复核 F-01：SE 描述准确；本 TSE 运行时实测复现同一条错误文案（§3.6，`E2E-IN-06`），非阻断 low 记录。

## 3. TSE 独立验证（签 2）

### 3.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 2026-12-21 00:51–01:11（+08:00），在 PM 确认 frontend 暂停 t32 并保证 Web 稳定可构建后，TSE 在稳定快照上独立复跑 `npm ci`/`typecheck`/`lint`/`build`、核对 out 产物与安全扫描，并以**真实系统 Edge（headless）+ CDP 驱动已构建静态页面 + 同源受控 Mock API** 独立执行 **20 项运行时 E2E（20/20 通过，15 张截图）**，覆盖总览 7 卡/轮询/刷新/暂停恢复/快捷启停/空错/指标关闭态，实例表 8 列、新建 15 字段/默认值/前端校验/完整 POST、运行中编辑结构字段禁用/最小 PATCH、422 字段映射、409 冲突提示、启停/删除二次确认、TokenPanel 显示/复制/轮换失败重试/成功/旧令牌提示/收起，以及全局无未捕获异常、无应用 console.error、无外部请求。**无 blocker/high/medium finding；F-01 low 已复现并作为非阻断观察保留（open，不阻断 TSE passed，但 TSE 未将其关闭）；10/10 FE-1 文件与 t43 快照一致、无 t43 后未复审改动、origin 未改。** 本结论为签 2，不代签 SE/PM；PM 签署前 WP-FE-1 仍不是三签通过。

### 3.2 验证环境与稳定快照

- 环境：`D:\proxy\new\web`，Windows，Node **v24.13.0** / npm **11.6.2**；构建 Next.js 16.5.3（Turbopack）；浏览器 `C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe` headless（CDP，1440×1000）；TSE 独立 E2E 工具 `docs/reviews/evidence/t45-fe1/tools/fe1_e2e.mjs`（仅证据目录，不改 `web/` 或 `tests/`）。
- 稳定窗口：PM 通知（00:51）“frontend 已暂停 t32 并确认 typecheck exit 0、lint 0 error/0 warning、build exit 0（/、/_not-found、/config、/instances、/login、/metrics 全 Static）；验证期间 frontend 不会写 web/ 或 out/”。TSE 的 npm ci/typecheck/lint/build 与 E2E 全部在该通知后执行；验证期间 web 源/配置文件 **45/45 哈希/大小一致**（pre-snapshot 采集后至 01:10:47 最终复核 changed=[] missing=[]）。
- FE-1 10 文件：SHA-256/大小/mtime 见首表，**10/10 与 t43 记录一致**且全部早于 t43 记录 mtime 00:46:30。FE-0 25 项中 24 项保留且未变（根 `page.tsx` 由 t31 替换为 FE-1 总览页）；`package.json`/`package-lock.json` 未变。**FE-2 WIP 11 文件**（config 5 + metrics 6，非 FE-1 scope）：mtime 00:42:42–00:49:16，其中 4 个晚于 t43 记录（`metrics` 文件），但均在 PM 协调暂停前完成，PM 通知后至验证结束未变；TSE 不将 FE-2 WIP 质量计入 FE-1 结论。
- `origin`：前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` 未变。

### 3.3 独立构建复跑（`D:\proxy\new\web`，日志 `evidence/t45-fe1/`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `npm ci` | **0** | `added 351 packages, and audited 352 packages in 3m`；`found 0 vulnerabilities`；仅 1 条 `npm warn deprecated eslint@9.39.5` 提示（既有 devDependency，非错误、不影响依赖锁）；未改 `package.json`/`package-lock.json`（哈希保持 `02b8f156…`/`1f29a880…`） | `npm-ci.stdout.log` / `.stderr.log` |
| 02 | `npm run typecheck`（`tsc --noEmit`） | **0** | 7.9s；无诊断输出 | `typecheck.stdout.log`（空）/ `.stderr.log` |
| 03 | `npm run lint`（`eslint . --max-warnings=0`） | **0** | 29.9s；无输出（**0 error / 0 warning**，`--max-warnings=0` 强制） | `lint.stdout.log` / `.stderr.log` |
| 04 | `npm run build` | **0** | 15.9s；`✓ Compiled successfully in 7.7s`、`Finished TypeScript in 2.4s`、`Generating static pages (7/7) in 702ms`；Route：`/`、`/_not-found`、`/config`、`/instances`、`/login`、`/metrics` 全部 `○ (Static)` | `build.stdout.log`（750 B）/ `.stderr.log` |

- **out 产物（稳定构建）**：**47 文件 / 947,129 B**；`index.html` 9,342 B、`instances.html` 10,102 B、`login.html` 9,122 B、`404.html` 8,607 B、`_not-found.html` 8,607 B；`_next` 22 文件/815,483 B；`server.js` **不存在**、无 standalone；文件清单/哈希见 `out-sha256.txt`（验证结束时 47/47 未变）。相比 SE t43 的 35 文件/814,218 B，**多出 12 文件/132,911 B 来自并行 WP-FE-2 WIP 的 `config.html`（9,848 B）、`metrics.html`（10,098 B）及 chunk/RSC 文件**；FE-1 核心页面大小与 SE 记录逐字节一致（index 9,342 / instances 10,102 / login 9,122 / 404 8,607），**FE-1 产物本身未变化**；FE-2 WIP 页面不属于本验证评分范围。

### 3.4 out 安全/秘密/外链扫描（`out-analysis.txt`，扫描全部 47 个文本资产）

| 检查 | 结果 |
|---|---|
| 默认口令/秘密标记 | `Liang12123` **0**；`admin_password` 0；`defaultPassword` 0；`test-token` 0；`REPROCOOKIE` 0 |
| HTML 外链 | 所有 html 的 `src`/`href` 属性 78 个，`http(s)://`/`//` 外部地址 **0** |
| `http(s)://` 字面量 | 24 个去重，均为 React/Next 错误文档 URL、core-js 许可（github.com/zloirock/core-js）、W3C 命名空间/MathML/SVG schema、框架测试串（`http://n`、`https://a`、`https://x`、`https://a@b` 等）；**无应用外部请求/绝对 API 地址**；`fetch("http…")` 字面量 0 |
| 敏感持久化 | `localStorage.setItem` 0、`sessionStorage.setItem` 0、`document.cookie=` 0、`indexedDB.open` 0 |
| FE-1 文案/chunk 进入产物 | `/api/instances` 3 处、`实例管理` 3、`重新生成令牌` 4、`总览` 2；`/api/auth/session` 1、`/api/metrics/snapshot` 2、`token/rotate` 1、`X-CSRF-Token` 1、`instance-form-` 3 |
| `server.js`/standalone | 均不存在；out 全部为静态文件 |

### 3.5 代码/可访问性/范围静态抽查（`static-quality-and-final.txt`）

- 10 个 FE-1 文件共 2,890 行（page 490、instances page 333、StatCard 51、InstanceForm 547、InstanceTable 193、TokenPanel 219、instanceFormModel 385、instancePresentation 42、instance.module.css 543、statCard.module.css 87）。正则扫描 `TODO|FIXME|XXX|HACK|console.|debugger|localStorage|sessionStorage|indexedDB|document.cookie|dangerouslySetInnerHTML|eval(|@ts-ignore|@ts-expect-error|eslint-disable|\bany\b|Liang12123` → **0 命中**；未发现应用绝对 URL（唯一 `http://` 命中为中文注释“（如 http://）”的说明文字，非代码）。
- 实际调用的 API 封装：`instancesApi.list/create/update/remove/start/stop/rotateToken`、`metricsApi.snapshot`（均经 `apiFetch` 同源 `/api/...` + `credentials: same-origin`；写操作传内存 `csrfToken`）。E2E 捕获的 10 个变更请求（POST create、3×PATCH、2×start、1×stop、1×DELETE、2×rotate）**全部携带 `X-CSRF-Token` 且值正确，无 CSRF 缺失**（`run/e2e-results.json`、`run/e2e-requests.json`）。
- 可访问性由 SE t43 逐项审阅 + TSE 运行时断言：新建/编辑抽屉 `role=dialog aria-modal=true`、15 个字段均有 `label[for=instance-form-<field>]` 关联；字段错误/错误条 `role=alert`；实例表 `caption`（sr-only）+ 8 个 `th scope="col"`；总览表 `caption` + 6 个 `th`；确认对话框 `role=dialog aria-modal=true aria-describedby`；令牌按钮 `aria-expanded` 随面板开合 true/false；Toast `role=status/alert`。SE 已记录非阻断 a11y 小项仍为后续润色建议（不影响签 2）。

### 3.6 独立界面运行时 E2E（可信证据，替代 t31 无证据的 54 项宣称）

**方法（`evidence/t45-fe1/tools/fe1_e2e.mjs`）**：Node 本地 HTTP 服务静态托管 `web/out`（路由 `/`→index.html、`/instances`→instances.html 等，含 `_next` 资源 + Next RSC `.txt` 尝试），并在同源 `/api/*` 提供**受控 Mock API**（按 api-contract 语义实现：`GET /api/auth/session` 返回 admin + CSRF；`GET/POST/PATCH/DELETE /api/instances...`、`start`/`stop`/`token/rotate`、`GET /api/metrics/snapshot`；服务端状态机真正增删改并校验 CSRF；支持故障注入：列表 500、指标 503、PATCH 422 details、start 409 PORT_CONFLICT、rotate 500、指标关闭）。用系统 **Edge headless + CDP**（Runtime/Page/Network/Log）加载真实构建页面、执行 DOM 点击/输入/选择/确认、读取 DOM 与请求日志、`Page.captureScreenshot` 截图；用页面启动脚本替换 `navigator.clipboard.writeText` 捕获复制内容。测试不依赖真实 Rust 后端（受控 mock 属任务允许的验证方式；真实后端集成留待产品就绪的 QA/TSE E2E）。

**最终运行**：`FE1_E2E_SUMMARY total=20 passed=20 failed=0 exceptions=0 consoleErrors=0 external=0`（exit **0**）；15 张截图 `run/screenshots/01-overview.png … 15-instances-token-rotated.png`；`CLEANUP_OK profile removed`（headless Edge 进程与临时 profile 全部清理，结束后匹配进程 0、临时目录 0）；控制台/网络原始记录见 `run/e2e-console.json`。

| 用例 | 验证内容与实测结果 | 结果 |
|---|---|---|
| E2E-OV-01 | 总览 7 张统计卡：实例总数 **3**（运行中 1 · 已停止 1）、运行中实例 **1**（启动中/停止中 1 个）、在线客户端 **2**、服务运行时长 **1 小时 1 分 1 秒**、累计请求数 **1,234**、当前请求速率 **1.23 次/秒**、错误数 **5**（失败请求 2 次）；标签/数值/hint 全部匹配 | PASS |
| E2E-OV-02 | 总览实例概览表：6 列（名称/端口/状态/在线客户端/最近错误/操作）、caption sr-only；alpha 运行中/18081/18443/`http://127.0.0.1:19090`；beta 已停止；gamma 启动中+最近错误“等待连接”且“启动中…”按钮 disabled | PASS |
| E2E-OV-03 | 自动轮询：约 5s 后 `GET /api/instances` 与 `/api/metrics/snapshot` 各再次请求；累计请求数卡片 **1,234→1,240** | PASS |
| E2E-OV-04 | 手动“刷新”按钮：立即重拉两接口，卡片更新到新累计值 | PASS |
| E2E-OV-05 | 取消勾选“自动刷新（5 秒）”后等 5.6s：两接口调用数不变；重新勾选后立即补拉并恢复轮询 | PASS |
| E2E-OV-06 | 总览快捷“启动”beta：POST start + CSRF，运行中实例 1→2、行变“运行中”且按钮变“停止”、Toast“实例「beta」已启动” | PASS |
| E2E-OV-07 | 总览快捷“停止”beta：POST stop + CSRF，运行中回到 1、行变“已停止”、Toast“实例「beta」已停止” | PASS |
| E2E-OV-08 | 总览空态（实例=[]）：实例类卡片 0/0/0、指标卡仍显示真实快照、`暂无实例`、`前往实例管理创建` 链接 href=/instances | PASS |
| E2E-OV-09 | 总览加载失败态（列表 500 + 指标 503）：两条 `ErrorBanner`（`role=alert`：“实例列表加载失败/模拟实例列表故障”、“指标加载失败/模拟指标故障”），实例/指标卡显示“—”；分别点击“重试”后恢复显示数据与 1,240，错误条消失 | PASS |
| E2E-OV-10 | 指标关闭态（`{enabled:false}`）：`role=status` 提示“指标已关闭”（含 metricsEnabled=false、配置页链接 `/config`）；4 张指标卡值“—”、hint 含“指标已关闭”；实例卡/表格正常 | PASS |
| E2E-IN-00 | 实例管理空态：`暂无实例` + 两处“新建实例”按钮；空态“新建实例”可直接打开抽屉 | PASS |
| E2E-IN-01 | 实例表：8 列标题/caption；3 行；alpha 短 ID `11111111…1111` + title 完整 UUID、端口/目标/状态/期望状态；运行中 alpha 删除按钮 disabled 且 title=“需先停止实例”；已停止 beta 删除可用 | PASS |
| E2E-IN-02 | 新建抽屉：`role=dialog aria-modal=true`、标题“新建实例”、15 字段全部存在且 label 关联；默认值 targetScheme=http、compressionLevel=12、tunnelToken 空、maxRequestBodyBytes=67108864、maxConcurrentRequests=1024、heartbeatIntervalSeconds=30、targetConnectTimeoutMs=10000、targetResponseHeaderTimeoutMs=60000、targetTlsInsecure=false；空表单点“创建实例”→≥5 个字段错误、无 API 请求（前端校验拦截） | PASS |
| E2E-IN-03 | 填写全部 15 字段（含 https/自定义 token/IP 白名单多行+逗号+注释/改大上限/勾选 insecure）→“创建实例”：POST `/api/instances` 带 CSRF；payload 15 字段全部规范化正确（name trim、数字为 number、ipWhitelist=["127.0.0.1","10.0.0.0/8","192.168.1.0/24"]、token 保留）；201 后抽屉关闭、Toast“实例「delta-新建」已创建”、新行出现 `https://api.internal.test:19443` | PASS |
| E2E-IN-04 | 编辑运行中 alpha：结构 5 字段（proxyPort/tunnelPort/targetScheme/targetHost/targetPort）全部 disabled + 提示“需先停止实例”/只读 ID/当前状态/期望状态；热字段（name/ipWhitelist/compressionLevel/tunnelToken/max*/heartbeat/timeouts/targetTlsInsecure）均可用；仅改 name/compressionLevel/ipWhitelist 保存 → PATCH 带 CSRF，body 键**仅** `["compressionLevel","ipWhitelist","name"]`（未提交 token/结构/未改字段），抽屉关闭、Toast“实例「alpha-renamed」已保存修改”，行保持运行中/端口不变 | PASS |
| E2E-IN-05 | 编辑 beta → 服务端返回 422（details: name、compressionLevel、unknownField）：字段级错误 `#instance-form-name-error`=“实例名称已存在（不区分大小写）”、`#instance-form-compressionLevel-error`=“压缩级别必须在 1–22 之间”，name `aria-invalid=true`/`aria-describedby` 含错误 id；顶部 ErrorBanner 标题“保存实例失败”+ `VALIDATION_FAILED` + “请检查标红的字段后重试” + unknownField 明细；输入值保留（ALPHA-RENAMED/13）、抽屉不关闭；再次“保存修改”成功（第二次 PATCH 仅 name/compressionLevel + CSRF）→ 行更新 ALPHA-RENAMED、抽屉关闭 | PASS |
| E2E-IN-06 | 启动 beta 时 Mock 返回 409 `PORT_CONFLICT`：ErrorBanner（`role=alert`）“操作未完成 / 启动实例失败：端口冲突（错误码：PORT_CONFLICT）。端口冲突：代理端口、隧道端口与目标端口需互不相同，且不能与管理端口或其他实例的端口冲突。”+ 错误 Toast；行保持“已停止”且可重试；再次“启动”成功（2 次 POST start 均带 CSRF）、行变运行中、Toast“实例「ALPHA-RENAMED」已启动”。**F-01 low 实测复现**（见 §3.7） | PASS |
| E2E-IN-07 | 停止运行中 ALPHA-RENAMED（POST stop + CSRF）→行已停止；点击“删除”→确认框 `role=dialog aria-modal=true` 标题“删除实例”、含实例名/“无法恢复”/旧令牌断开提示；点“取消”→关闭且 DELETE 请求 0；再次删除→“确认删除”→DELETE 带 CSRF、确认框关闭、行移除（剩 alpha-renamed/gamma/delta-新建 3 行）、Toast“实例「ALPHA-RENAMED」已删除” | PASS |
| E2E-IN-08 | alpha-renamed 令牌面板：完整令牌 `tok_alpha_0123456789abcdef`、隧道端口 18443、实例 ID、`aria-expanded=true`；客户端命令精确含 `httpx-client.exe --server-host <服务器地址> --server-port 18443 --token tok_alpha_0123456789abcdef --tls-ca <CA证书路径>`；提示含 `--insecure`、`HTTPPROXY_TUNNEL_TOKEN`、断连后实例保持运行等待新客户端；“复制令牌”/“复制命令”后剪贴板捕获的两段文本与令牌/命令**逐字符一致**、按钮短暂“已复制”；“重新生成令牌”→确认框（含旧令牌失效/断开说明）→取消不发请求；再次确认（注入 500）→“令牌轮换失败/模拟令牌轮换故障”错误条+旧令牌保持；点重试→确认→成功：面板即时显示 `rot_new_fe1_token_1_ABCDEFGHIJKLMNOPQRST`、旧令牌不再出现于面板/命令、命令更新、提示“令牌已更新：旧令牌已立即失效…旧客户端已被服务端断开”、Toast 含“令牌已重新生成”；2 次 rotate 请求均带 CSRF；“关闭面板”后令牌面板消失 | PASS |
| E2E-ENV-01 | 全局：`Runtime.exceptionThrown` **0**、应用 `console.error` **0**、外部网络请求 **0**、FE-1 页面与静态资源（/、/instances、/login、*.js/css/html/woff2/png/svg/ico）无 404；见 §3.7 对 WIP 预取/RSC 404 与框架 CSS 预加载 warning 的记录 | PASS |

**补充物理证据**：`run/e2e-results.json`（20 条结果、每次 API 请求/CSRF/请求体、最终调用计数、console/network 记录）、`run/e2e-requests.json`、`run/e2e-console.json`、`run/e2e-console-out.txt`、15 张截图（01-overview、02-overview-empty、03-instances-empty、04-overview-errors、05-overview-metrics-disabled、06-instances、07-instances-create-empty-validation、08-instances-create-filled、09-instances-after-create、10-instances-edit-running-locked、11-instances-edit-422、12-instances-start-409-f01、13-instances-delete-confirm、14-instances-token-panel、15-instances-token-rotated）。

### 3.7 Findings 与观察项

- **阻断/需修复 findings（blocker/high/medium）：无（0 条）**。TSE 签 2 `passed`。
- **F-01（low，非阻断；SE t43 已记录，TSE 实测复现；状态：open，未关闭）**：`web/src/components/instance/instancePresentation.ts:20-23` 的 `ERROR_GUIDANCE.PORT_CONFLICT` 仍为“端口冲突：代理端口、隧道端口与目标端口需互不相同，且不能与管理端口或其他实例的端口冲突。”——契约只要求 `proxyPort`/`tunnelPort` 互异且不与管理端口/其他实例端口冲突，`targetPort` 是目标服务端口、不参与本地端口冲突校验。TSE 运行时在 E2E-IN-06 的 409 场景实际读到该完整文案（`run/e2e-results.json` 的 E2E-IN-06 detail）。影响仅限引导文案（可能误导演练修改目标端口），无功能/数据/安全风险；按 SE t43 裁定为 low 非阻断，不影响签 2，但**TSE 不将其记为 closed**；建议后续前端收口/修复任务修正为只描述本地监听端口（如“代理端口与隧道端口需互不相同，且不能与管理端口或其他实例的代理/隧道端口冲突；目标端口按目标服务实际端口填写，不参与本地端口冲突校验”），并补错误码文案断言。
- **O-1（观察，非 FE-1 缺陷）**：E2E 网络日志中出现的静态 404 仅为：① 侧栏 Link 预取 `/logs`、`/audit`、`/bans`（这些页面尚未在当前 WIP 构建中实现，非 FE-1 范围）；② 4 个 Next 16.5.3 RSC 点分路径预取（`/instances/__next.!KGFwcCk.instances.__PAGE__.txt`、`/__next.!KGFwcCk.__PAGE__.txt`、`/config/__next.!KGFwcCk.config.__PAGE__.txt`、`/metrics/__next.!KGFwcCk.metrics.__PAGE__.txt`，简单静态 Mock 服务器未实现 RSC 点分路径映射；实际 Rust 静态托管须按 SE t38/t43 留档约定实现）；FE-1 页面/静态资源请求无 404，所有硬导航测试均正常。
- **O-2（观察，非 FE-1 缺陷）**：Edge `Log.entryAdded` 有 6 条 `javascript` warning（Next.js 框架 CSS chunk `04k22py6ijevx.css` preload 未被使用的提示，来自当前 WIP 页面/共享 chunk），无应用 `console.error`、无未捕获异常；记录见 `run/e2e-console.json`。不影响 FE-1 功能/签 2。
- **O-3（观察，范围）**：并行 WP-FE-2 WIP 的 `/config`、`/metrics` 页面/11 个源文件在共享工作区存在，使本次 out 为 47 文件/947,129 B（SE t43 快照为 35 文件/814,218 B）；FE-1 核心四页字节数与 SE 记录一致、10 个 FE-1 文件无改动。TSE 未对 FE-2 WIP 做验收/质量判定，其后续评审独立进行；PM 通知暂停后至验证结束未发生写入。
- **O-4（观察，证据）**：t31 宣称的 54 项 Playwright E2E 运行证据仍不存在于仓库；TSE 未将其计入，改以本记录 20 项独立运行时 E2E（真实 Edge + 受控 Mock API + 15 张截图）作为签 2 证据；若需真实 Rust 后端下的浏览器 E2E，将在产品二进制就绪后的 QA/TSE 集成阶段另行执行（本任务允许受控 Mock，已覆盖 FE-1 与 API 契约的交互）。
- **O-5（观察，安全）**：TokenPanel 在已登录页面 DOM 显示完整隧道令牌属功能设计（仅内存/页面展示，不落静态产物或持久化）；静态 out 扫描默认口令/敏感标记 0 命中；E2E 使用的令牌均为 Mock 假值（`tok_alpha_…`/`rot_new_fe1_…`），非真实凭据。

### 3.8 证据索引（`new/docs/reviews/evidence/t45-fe1/`）

- 快照/范围：`pre-snapshot.txt`（45 文件分类 FE1/FE0/FE2-WIP + 大小/哈希/mtime）、`post-snapshot.txt`（构建后）、`post-build-e2e-snapshot.txt`（最终 01:10:47，checked=45 changed=[] missing=[]）、`origin-before.txt`、`origin-after.txt`。
- 构建/质量：`npm-ci.stdout.log/.stderr.log`、`typecheck.*.log`、`lint.*.log`、`build.*.log`、`results.txt`、`out-sha256.txt`、`out-analysis.txt`、`static-quality-and-final.txt`。
- 独立 E2E：`tools/fe1_e2e.mjs`（可重复运行；本地 Mock API 状态机 + Edge headless CDP 驱动）、`run/e2e-results.json`、`run/e2e-requests.json`、`run/e2e-console.json`、`run/e2e-console-out.txt`、`run/screenshots/01…15-*.png`、`run/edge-stderr.log`。
- 清理：最终运行输出 `CLEANUP_OK profile removed: httpx-fe1-edge-lSnThU`；TSE 另核查 `httpx-fe1-edge` 匹配的 msedge 进程 0、`%TEMP%/httpx-fe1-edge-*` 目录 0（此前调试迭代残留已清理）；TSE 临时工具/日志仅在 `docs/reviews/evidence/t45-fe1/`（证据归档，不属 `web/`/`tests/` 生产或测试源）。

## 4. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过；F-01 low 附后续修正条件）** |
| 核对材料 | owner 自检（t31）+ SE review pass（t43，[`wp-fe1-r1.md`](wp-fe1-r1.md)）+ TSE 验证 passed（本记录 §3，t45）；10 个 FE-1 文件验证前后哈希一致、无 t43 后未复审改动；独立 build/typecheck/lint exit 0；out 扫描通过；独立 Edge E2E 20/20 通过（15 截图）；F-01 low 非阻断 open；origin 未改 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 01:14 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：10 个 FE-1 文件当前 SHA-256 与字节数 `10/10` 与 `evidence/t45-fe1/post-build-e2e-snapshot.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-FE-1 状态已同步。**F-01 low 处置**：SE t43 判非阻断、TSE t45 记录 open（仅 PORT_CONFLICT 指引误提 targetPort，不影响功能/安全/数据）；PM 按 quality-gate 低风险项“经 SE+PM 记录接受”条款有条件接受，责令在最终验收前修正该指引文案并由 SE 复审/TSE 复核（届时对修改文件另行验证，不改变本快照已签范围）；若未按期修正不得最终验收。本次签署仅对上述 10 文件快照有效。 |

## 5. Gate 结论

- **overall：PASSED（三签齐全，WP-FE-1 正式通过，2026-12-21 01:14 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t43）+ TSE `passed`（t45）+ PM `approved`（签 3）三签齐全，无 blocker/high/medium findings，`origin` 未改。F-01 low 经 SE 判非阻断、TSE 记录 open，由 PM 记录**有条件接受**：必须在最终验收前修正 `ERROR_GUIDANCE.PORT_CONFLICT` 误导文案并补断言，由 SE 复审/TSE 复核；该低风险接受不等于关闭，不改变本快照已签范围。WP-FE-1 仅覆盖总览页与实例管理页 10 文件快照，不代表并行 WP-FE-2 WIP、其余前端页面、真实 Rust 后端集成、任何 R-xx、R-161 Java 差分门禁或最终验收通过。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；F-01 low open 非阻断；O-1…O-5 观察项）；后续：PM 最终签署（签 3）→ WP-FE-1 达成；F-01 low 建议随后续前端收口修正。
- 本记录仅覆盖 WP-FE-1 总览页与实例管理页（两页面 + 组件/模型/样式 10 文件）的 WP 门禁；不代表并行 WP-FE-2（config/metrics WIP）、其余前端页面、真实 Rust 后端集成、任何 R-xx 或最终验收通过；不替代最终验收三签/R-161 Java 差分门禁。

**条件项关闭记录（2026-12-21 09:30 +08:00）**：F-01 low 已由 t65 文案修正 → SE t67 pass → TSE t69 passed → PM 确认最终 **CLOSED**，WP-FE-1 现无遗留条件项；详见 [wp-fe1-copy-tse-verification.md](wp-fe1-copy-tse-verification.md)。本记录原三签有效范围与历史记录不变。

*WP-FE-1 总览页与实例管理页三签记录 · SE（签 1：pass，t43）· TSE（签 2：passed，t45）· PM（签 3：approved，2026-12-21 01:14 +08:00；原 F-01 low 条件项已于 2026-12-21 09:30 +08:00 closed）*
