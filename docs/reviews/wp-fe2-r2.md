# Review Record — t56 · WP-FE-2 配置页与指标页 SE 评审 · round 2（t55 修复轮）

| 项 | 内容 |
|---|---|
| 被评任务 | `t55` repair-round-2（修复 `t32` WP-FE-2，针对 t54 findings F-01/F-02/F-03；owner：frontend，status=completed） |
| 评审任务 | `t56` review-round-2（kind=review；reviewer：SE；attempt `8d61d467-c191-4781-b290-0f5eaa7b5d1f`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，08:56–09:12） |
| 适用门禁 | `quality-gate.md` v1.0；合同：`wbs-wave2.md` WP-FE-2、`api-contract.md` §4.5/§4.7/§4.8、`config.md` §3.2、`architecture.md` §10.5、`requirements.md` R-130/R-131/R-89/R-90 |
| 被评快照（11 文件；相对 t54 仅 4 文件变更） | 变更：`components/config/configModel.ts` **21,045B `a6b764464044ed78…`**、`components/config/ConfigForm.tsx` **7,234B `c5f872531042a82d…`**、`app/(app)/metrics/page.tsx` **10,962B `7d5185de822cc317…`**、`components/metrics/metricsModel.ts` **14,749B `f47b31228351c779…`**；未变 7 文件：`app/(app)/config/page.tsx` 1,043B `dcc9f8272c548c90…`、`ConfigEditor.tsx` 16,077B `4ddea5c2ebb53f0b…`、`config.module.css` 3,631B `39709c460fcb4e9f…`、`MetricsPanels.tsx` 35,940B `dfad0e29da6ef798…`、`Sparkline.tsx` 2,617B `c04bf1be70d4a9eb…`、`TrendChart.tsx` 6,430B `c743d571afc62896…`、`metrics.module.css` 8,851B `ae1019036a74dc57…`。评审期间 11/11 哈希未变（收尾复核一致） |
| 证据归档 | t55 已将自检 harness 归档 `docs/reviews/evidence/t55-fe2-selfcheck/`（`run-selfcheck.mjs` 25,082B `1190f442576c…`、`browser-selfcheck.mjs` 45,682B `0c24d83c1a9b…`、`selfcheck-output.json`、`browser-output.json`、`browser-stderr.log`、`verification.txt`、`README.md` 等）；SE 独立重跑通过（见 §2） |
| 环境/范围 | `origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；package.json 673B/`02b8f1561ab9…`、package-lock 219,808B/`1f29a880caa4…`、next.config `bd6e55bd0e9b…`、tsconfig `b7e5696e8048…`、eslint `10f4af02df10…`、lib types `594a95b7e7c2…`/api `b743cd22bf03…`/polling `cd99b98ba84d…`/format `71b2b69953df…`、globals.css `9dc2872b3db4…` 均未变（无新依赖/未改 globals/FE-1）；t55 只改 WP-FE-2 的 4 文件（其余 7 文件与 t54 一致）。并行说明：08:50–08:51 并行 t60（WP-FE-3 修复）改动 logs/audit 文件，非 WP-FE-2 范围；当前 build/out 为工作区整合态（65 文件/1,087,720B），不影响 11 文件快照结论。SE 仅写 `new/docs/reviews/` |

## 1. 结论

- **SE review（round 2）：`verdict = pass`（签 1 通过；t54 F-01 medium / F-02 low / F-03 low 全部 closed；无新 findings；无回归；WP-FE-2 可进入 TSE 独立验证）。**
- **F-01 medium closed（TLS 成对 PATCH）**：`configModel.ts:446-468` 新增 `tlsChanged = certValue !== initial.tlsCertFile || keyValue !== initial.tlsKeyFile`；仅当 `!errors.tlsCertFile && !errors.tlsKeyFile && tlsChanged` 时**同时写入** `patch.tlsCertFile = certValue` 与 `patch.tlsKeyFile = keyValue`（未变方也显式携带当前规范化值；清空为显式 `null`）；成对/长度有错时两项都不写；`changedCount` 按实际变化字段计数。核对场景：初始 {cert:"a",key:"b"} 只改 cert → `{tlsCertFile:"a2",tlsKeyFile:"b"}`；只改 key → `{tlsCertFile:"a",tlsKeyFile:"b2"}`；同时改 → 两新值；同时清空 → 两键显式 null；初始 null,null 同填 → 两字符串；初始 null,null 只填一个 → 成对错误落缺失侧、无 TLS 字段、不请求；初始 {a,b} 只清 cert/改 cert 清 key → 成对错误、无任何 TLS 字段；非 TLS 字段最小 PATCH 不变（只改 logLevel → `{logLevel:"debug"}`；改 metrics 两字段 → 仅两字段；未修改 → `{}`/changedCount 0）。SE 独立跑纯函数 20 项 F-01 用例全 PASS；浏览器严格成对 mock 服务端（只带一个 TLS 字段即 422）保存集成 F01-I1..I5 全 PASS（只改 cert/只改 key 均成对携带；只改 logLevel 无 TLS 字段；同时清空显式 null；只填 cert 前端阻断且请求数不增、后端仍 null；strictTlsViolations=0）。
- **F-02 low closed（首屏 loading 恒 false）**：`ConfigForm.tsx:46-54` 删除恒 false 的 `pollLoading && !pollRefreshing`，改为 `loading = view === null && (pollLoading || pollError === null || (reloading && latestView === null && polledView === null))`。核对：首帧/首次 GET 挂起（pollError=null）即 loading=true，显示 Spinner“正在加载服务端配置…”而非“暂不可用”；首次失败（pollError 非空且非重试）loading=false 保留错误条+重试；手动重试（reloading 且无视图）loading=true；成功 view 非空 loading=false；已有视图后刷新失败 loading=false 保留旧视图+错误条。SE 独立浏览器 F02-01（GET 挂起首帧即 loading、不显示“配置暂不可用…”）、F02-02（释放后加载态消失、表单显示、15 控件与 GET 值正确 a.crt/a.key/adminPort 9443）全 PASS。
- **F-03 low closed（跨实例/指标/范围旧缓存误展示）**：`metricsModel.ts:32-160` 新增请求键与选择器：`snapshotRequestKey(instanceId)`、`historyRequestKey(instanceId,metric,range)`、`wrapMetricsRequestError(key,error)`、`isKeyedMetricsError`、`extractCurrentMetricsError(error,currentKey)`、`selectSnapshotView(currentKey,data,pollError)`、`selectHistoryView(currentKey,data,pollError)`；`metrics/page.tsx:49-134,202-243` 快照/历史请求成功与失败都附带请求键（失败经 `wrapMetricsRequestError` 包装），渲染用 `selectSnapshotView/selectHistoryView`：键一致→ready（同键刷新失败保留同筛选旧数据+当前错误条，符合原设计）；键不一致/尚无数据且有当前键错误→error（不暴露旧缓存）；键不一致且无当前键错误→loading（旧筛选数据/旧错误均不显示）；历史另做回包 metric/range 复核（不一致→loading 不展示）；`updatedText/periodText` 仅用当前匹配快照；快照键不匹配时 `enabledSnapshot=null` → 历史轮询暂停、旧图表隐藏、页面 loading；当前键失败只显示当前错误与空态提示。SE 独立跑纯函数 F03 相关 19 项全 PASS；浏览器 F03-M0/M1/M3..M6 等全 PASS：初始全部实例 128、history 12 点最新 120；切换实例 api-a 且快照挂起→loading、旧全部实例分区/历史隐藏、头部更新时间/周期为 —；释放→api-a 数据（快照 5、历史最新 37=12×3+1/12 点、请求均带 instanceId）；切换趋势指标 errors 且 history 挂起→旧“请求总数”图隐藏、趋势区 loading、快照分区保持；释放→errors 12 点最新 62=12×5+2；切换范围 24h 且 history 失败→错误条 INTERNAL_ERROR+重试、旧 errors/1h 图隐藏、历史暂不可用占位；重试成功→24 点最新 122、错误条消失；同筛选刷新失败→保留同筛选旧数据 128 + 当前错误条，重试成功错误条消失；GLOBAL-01 无未捕获 pageerror、GLOBAL-02 无外部请求（仅同源页面与 /api）。
- **独立复测**：typecheck exit 0 无诊断；lint（`eslint . --max-warnings=0`）exit 0 零输出；build exit 0（Next 16.5.3 Turbopack，9 路由全 Static）；out 65 文件/1,087,720B（含并行 t60 FE-3 修复后的整合产物；config.html 9,848B、metrics.html 10,098B 等均存在，无 server.js）；自检 harness 已归档且 SE 重跑 `run-selfcheck.mjs` **39/39 PASS、failed=0、exit 0**（F-01 20 项 + F-03 等），`browser-selfcheck.mjs` **24/24 PASS、failed=0、exit 0**（真实 Edge headless + 缓存的 playwright-core，不新增项目依赖；mock 后端+静态服务）。
- 三签：**SE 签（pass，round 2）已具备**；TSE 独立验证（签 2）与 PM 最终签署（签 3）待进行，本评审不代签。

## 2. SE 独立复测证据（`D:\proxy\new\web` / `D:\proxy\new`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| typecheck | `npm.cmd run typecheck` | exit 0，无诊断 |
| lint | `npm.cmd run lint` | exit 0，零输出（0 error/0 warning） |
| build | `npm.cmd run build` | **exit 0**；Next.js 16.5.3 Turbopack Compiled successfully in 629ms；`/`、`/_not-found`、`/audit`、`/bans`、`/config`、`/instances`、`/login`、`/logs`、`/metrics` 全 ○ Static |
| out | `Get-ChildItem web\out -Recurse -File` | 65 文件 / **1,087,720B**（较 t54 时 1,085,988B 增加，含并行 t60 FE-3 修复后整合产物；config.html 9,848B、metrics.html 10,098B、logs/audit/bans 存在，无 server.js/standalone）；TSE 复验时请以后续最终整合快照为准 |
| 纯函数自检（真实源码转译） | `node docs\reviews\evidence\t55-fe2-selfcheck\run-selfcheck.mjs` | **exit 0；`total=39, passed=39, failed=0`**（results 39 项全部 ok=True；覆盖 F-01 20 项 + F-03 键选择/错误匹配等；使用仓库 TypeScript 转译真实 configModel/metricsModel 源码，无新增依赖） |
| 浏览器集成自检 | `node docs\reviews\evidence\t55-fe2-selfcheck\browser-selfcheck.mjs`（Edge headless + 缓存 playwright-core，对刚构建的 web/out + 进程内 mock 后端/静态服务） | **exit 0；`total=24, passed=24, failed=0`**（checks 24 项全部 ok=True：F01-I1..I5 保存集成、F02-01/02 首屏 loading/失败重试、F03-M0/M1/M3/M4/M6 等实例/指标/范围键切换与失败/重试、GLOBAL-01 pageerror=0、GLOBAL-02 外部请求=0） |
| 源码/扫描 | 阅读 configModel TLS 段、ConfigForm loading、metricsModel 30-160、metrics page 38-249；扫描 11 文件 `TODO/FIXME/console/debugger/mock/占位/fetch(/eslint-disable/@ts-ignore/any` | 无 TODO/FIXME/console/debugger/mock/占位/fetch(/eslint-disable/@ts-ignore/any（仅注释“占位/演示数据”字样）；实现/注释与 t55 报告一致；新纯函数均有 why 注释；无真实外网请求（browser GLOBAL-02 验证） |
| 快照/范围 | `Get-FileHash` 11 文件 + package/lib/globals + origin | 仅 4 文件变更（configModel/ConfigForm/metrics page/metricsModel），其余 7 文件与 t54 一致；package/lib/globals 未变（无新依赖）；origin 未变；SE 仅写 reviews |

## 3. Findings（结构化）

| id | severity | 状态 | 说明 |
|---|---|---|---|
| （t54 F-01 medium） | medium | **closed** | TLS 成对 PATCH 修复正确；纯函数 20 项 + 浏览器严格成对 mock 服务端 5 项集成通过；非 TLS 最小 PATCH 保持。 |
| （t54 F-02 low） | low | **closed** | ConfigForm loading 改为首帧/无错误即 loading；首屏 loading、失败重试、成功表单浏览器用例通过。 |
| （t54 F-03 low） | low | **closed** | 请求键缓存与 selectSnapshotView/selectHistoryView 修复；实例/指标/范围切换挂起/失败不显示旧筛选项；同筛选失败保留旧数据+错误条；纯函数 + 浏览器用例通过。 |

**本轮无新 findings（0 条）。**

## 4. 观察项（非阻断）

- **自检 harness 已归档（t54 观察已改善）**：`docs/reviews/evidence/t55-fe2-selfcheck/` 含 `run-selfcheck.mjs`、`browser-selfcheck.mjs`、JSON 输出/日志/README/verification；SE 独立重跑 39/39 + 24/24 全过。注意 browser-selfcheck 使用进程内 mock 后端（严格成对 TLS 422 模拟）与缓存路径 playwright-core（默认 `D:/CDriveCache/npm-cache/_npx/...`，可 `PLAYWRIGHT_CORE_PATH` 覆盖）；**不等同真实 server + client 联调**——TSE 验证仍须在真实后端（WP-06/07/控制面已可用后）复跑 TLS 成对保存（只改 cert/key、同时清空）、首屏加载/失败重试、切换实例/指标/范围失败与恢复，并核对真实 API 字段/错误码。
- **并行工作区**：08:50–08:51 t60（FE-3）修复改动 logs/audit 文件（非 WP-FE-2 范围）；SE 的 build/out 为整合态（65 文件/1,087,720B），browser-selfcheck 在该 out 上仍 24/24 通过；TSE 最终验证请基于全部修复合入后的最终整合快照复跑（并记录 11 文件与整合 out 哈希）。
- **历史响应 metric/range 不一致**：`selectHistoryView` 在键匹配但回包 metric/range 不一致时返回 loading（不展示不一致历史）；若服务端持续返回不一致会保持加载态而非报错；属防御性分支，正常后端不会触发；可接受。
- **同键刷新失败保留旧数据+错误条**符合原验收“错态保留旧数据并提示”；跨键切换则不再展示旧筛选数据/错误（F-03 目标）。`hasStaleData` 字段供辅助，页面暂未消费（仅内部判定），属预留无影响。
- **Next RSC 静态托管约定**仍由 WP-11 承接（architecture §6.2/WBS WP-11 已落档），不属 WP-FE-2；TSE 联调从 new 根启动 server 覆盖 `/config`、`/metrics` 与 RSC 导航。

## 5. Gate 记录（WP-FE-2 / t56）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（frontend，t55） | 已提供（含归档 harness） | t55 报告 4 文件修复 + 39 纯函数 + 24 浏览器自检；SE 独立复跑 typecheck/lint/build、39/39 pure、24/24 browser 全过；11 文件哈希核对仅 4 变更 |
| SE review（t56，签 1） | **pass** | t54 F-01 medium/F-02 low/F-03 low 全部 closed；无新 findings；无回归；可进入 TSE 独立验证 |
| TSE 验证（签 2） | **待进行** | PM 另建；建议：核对 11 文件哈希（configModel `a6b764464044…`/21,045B、ConfigForm `c5f872531042…`/7,234B、metrics/page `7d5185de822c…`/10,962B、metricsModel `f47b31228351…`/14,749B；其余 7 文件与 t54 一致）、package/lib 未变、typecheck/lint/build/out、独立重跑两份自检或重建等价断言、真实 server+client 联调（TLS 成对保存/首屏加载/错误重试/实例·指标·范围切换挂起与失败恢复/同筛选旧数据+错误条/无外部请求/401）、并行 t60 修复合入后的整合快照/out 记录、origin 未改 |
| PM 最终签署（签 3） | **pending** | 待 TSE passed |
| Gate 结论 | **SE review PASS（round 2）；WP-FE-2 三签未齐全** | 本评审不代签 TSE/PM；未改 web/实现/测试/依赖/origin |

*Review Record t56 · SE · 2026-12-21（WP-FE-2 round 2，verdict=pass；t54 F-01/F-02/F-03 全 closed；无新 findings）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*