# Review Record — t54 · WP-FE-2 配置页与指标页 SE 评审（round 1）

| 项 | 内容 |
|---|---|
| 被评任务 | `t32` WP-FE-2 配置页 + 指标页（owner：frontend，status=completed；11 文件） |
| 评审任务 | `t54` review（round 1；reviewer：SE；attempt `3a4bc10e-f9e5-4ddc-8602-7a80ab3f0963`；上一 attempt 因 STREAM_CLOSED 中断非评审结论） |
| 评审日期 | 2026-12-21（Asia/Shanghai，01:28 首次核对 + 08:18–08:26 收尾复核） |
| 适用门禁 | `quality-gate.md` v1.0（三签：owner 自检 → SE review → TSE 验证 → PM 最终签署）；合同：`wbs-wave2.md` WP-FE-2、`api-contract.md` §4.5/§4.7/§4.8、`config.md` §3.2、`architecture.md` §10.5、`requirements.md` R-130/R-131/R-89/R-90 |
| 被评快照（11 文件，SHA-256 前 16 位 / 大小） | `app/(app)/config/page.tsx` 1,043B `dcc9f8272c548c90…`；`app/(app)/metrics/page.tsx` 9,040B `d29bbba7a5f8452a…`；`components/config/ConfigForm.tsx` 6,780B `ee4f37a8c6aec681…`；`components/config/ConfigEditor.tsx` 16,077B `4ddea5c2ebb53f0b…`；`components/config/configModel.ts` 20,351B `bee04984239ccc43…`；`components/config/config.module.css` 3,631B `39709c460fcb4e9f…`；`components/metrics/MetricsPanels.tsx` 35,940B `dfad0e29da6ef798…`；`components/metrics/Sparkline.tsx` 2,617B `c04bf1be70d4a9eb…`；`components/metrics/TrendChart.tsx` 6,430B `c743d571afc62896…`；`components/metrics/metricsModel.ts` 8,687B `07cdeaaacee23510…`；`components/metrics/metrics.module.css` 8,851B `ae1019036a74dc57…`。评审期间 11/11 哈希未变（收尾复核 mismatches=0） |
| 范围/环境 | `origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变。`web` 顶层 package.json/package-lock/next.config/tsconfig/eslint 与 lib/types.ts/api.ts/polling.ts 哈希均与 FE-0/FE-1 基线一致（无新增依赖/无 lib/globals.css 改动）。01:28 后并行 WP-FE-3 新增/改动了 audit/bans/logs 页面与组件（非 t32 11 文件；其路由已进入当前 out）；t32 的 11 文件在评审期间未变。SE 仅写 `new/docs/reviews/` |

## 1. 结论

- **SE review（round 1）：`verdict = needs_revision`（签 1 不通过；存在 1 项 medium + 2 项 low findings，需 owner 小修后 round 2 复审，暂不进入 TSE 独立验证）。**
- 主体实现质量较好：配置页四分区 15 可写字段/4 只读、元数据/范围/默认值/生效方式、pendingRestart 告警与行内徽标、重置/重新加载确认、422 details 映射、脏计数；指标页实例筛选/自动刷新 5s/手动刷新/禁用态/11 分区/趋势表与 history 联动/自研 SVG（无障碍）、无 mock/演示数据/新依赖。但配置保存存在一个真实功能缺陷（TLS 单字段修改被后端同 PATCH 成对规则 422 拒绝），另有两处低危 UX/缓存一致性问题；修复并补回归后再复审。
- 阻断性 finding：
  - **F-01（medium）配置页 TLS「仅变更字段」PATCH 与后端同 PATCH 成对提交规则冲突**：`configModel.ts:446-464` 仅在「值变化」时把 `tlsCertFile`/`tlsKeyFile` 分别放进 PATCH（`if (!errors.tlsCertFile && certValue !== initial.tlsCertFile) patch.tlsCertFile = certValue;` 与对应 key 分支）。当初始已配置证书+私钥（两者非 null），用户只更换其中一个（例如只更新证书路径而私钥路径不变）时，最终状态成对校验通过，但生成的 PATCH **只含一个 TLS 字段**；后端 `httpx-types`（config.md §3.2 / api-contract §4.5，t8 修复时已按 QA TC-F07 固化）要求同一 PATCH 必须**同时提交** `tlsCertFile` 与 `tlsKeyFile`（同时出现或同时不出现），否则 422（details 指两字段）。结果：UI 合法的单证/单钥轮换在保存时被 422 拒绝，页面无法完成该配置修改（当前 422 字段错误会映射回两个 TLS 字段，但用户无论改几次都仍只发送单字段，形成死路）。`ConfigEditor.tsx:128,146` 直接发送 `validateAndBuildConfigPatch` 的 patch，无补充成对字段。初始两者均为 null 或同时改两者/同时清空时不受影响，因此现有自检很可能未覆盖「两者已配置→只改其中一个」路径。
    - **requiredFix**：在 `validateAndBuildConfigPatch` 中，只要最终 TLS 两字段配对且校验无错、且**任一** TLS 值相对 initial 发生变化（`certValue !== initial.tlsCertFile || keyValue !== initial.tlsKeyFile`），PATCH 必须**同时写入** `tlsCertFile: certValue` 与 `tlsKeyFile: keyValue`（即使其中一个等于 initial 也要显式携带）；仅当两者均未变时不写任何 TLS 字段；成对/长度错误时不发请求。`changedCount` 可按实际变化字段计数（至少 ≥1 才能提交）但 patch 必须成对。新增回归（建议纯函数测试 + 至少一条保存集成/自检）：① 初始 `{cert:"a",key:"b"}` 只改 cert → patch 精确等于 `{tlsCertFile:"a2",tlsKeyFile:"b"}`；② 初始 `{cert:"a",key:"b"}` 只改 key → patch 含两者且 cert="a"；③ 初始成对→同时改两字段/同时清空→均含两字段（null 也要显式写出）；④ 初始 null,null→只填一个仍前端拦截、不成对不请求；⑤ 其他字段最小 PATCH 行为保持不变。
  - **F-02（low）ConfigForm 初始加载态恒为 false**：`ConfigForm.tsx:48` `const loading = view === null && pollLoading && !pollRefreshing;`，而 `usePolling` 的 `pollLoading` 语义为 `refreshing && data === null`（见 polling.ts / FE-0），故 `pollLoading && !pollRefreshing` 恒为 false，`loading` 永远 false。首次 GET 尚未返回时（view===null、pollLoading=true）页面不显示 Spinner/“正在加载服务端配置…”，而是直接显示“配置暂不可用，请点击上方「重试加载」”，直到请求成功才切换为表单——成功加载前出现误导性错误/不可用文案；慢网络下持久可见。`loading` 分支（131-134）实际不可达。**requiredFix**：改为 `const loading = view === null && pollLoading;`（或 `view===null && (pollLoading || (reloading && latestView===null && polledView===null))`），保留失败时 `loadError` + 重试；补一条首屏 loading 断言/自检。
  - **F-03（low）切换实例筛选后旧筛选的 history/快照数据被当作当前筛选展示（失败时滞留）**：`metrics/page.tsx:69,89` 直接令 `snapshot = snapshotData ?? null`、`history = historyData ?? null`，usePolling 在 deps/query 变化时保留旧 data（stale-while-revalidate）；`MetricsPanels.tsx:177` `historyMatches` 只比较 `history.metric === trendMetric && history.range === trendRange`，**不含 instanceId**（`MetricsHistoryResponse` 本身也无 instanceId 字段，`api.ts` 只是透传 query）。因此用户在“全部实例→实例 A”或“A→B”后：新请求未返回时仍绘制上一筛选的曲线；若新请求失败，`historyError` 仅显示“历史趋势刷新失败”错误条，下方仍展示上一筛选的旧曲线（`historyMatches` 为 true），快照分区也继续展示上一筛选的旧数值（snapshotError 仅错误条），在“实例 A”筛选下可能被误读为 A 的数据。同筛选正常刷新时保留旧数据是期望行为；问题只在查询键（instanceId）变化后缺少匹配/标注。**requiredFix**：给快照/历史缓存附带请求键（至少 `instanceId`；history 已有 metric/range）并在渲染时校验当前键一致，键不匹配时显示加载态/空态而不绘制旧筛选曲线，或在旧数据上显式标注“上次成功数据（全部实例）”；错误时不要用旧筛选数据冒充当前筛选；补“切换实例 + 新请求失败/挂起”用例（可纯函数匹配或 mock fetch 自检）。

## 2. 主体核对通过项（供 round 2 对照）

| 检查 | 结果 |
|---|---|
| 配置页字段覆盖 | `CONFIG_FIELD_META` 含全部 15 可写字段（adminBind/adminPort/tlsCertFile/tlsKeyFile/sessionTtlSeconds/logLevel/logRetentionDays/auditRetentionDays/metricsEnabled/metricsIntervalSeconds/metricsRetentionDays/metricsMaxIps/metricsMaxPaths/metricsStoreTopIps/metricsStoreTopPaths）；四分区（管理入口与 TLS / 会话 / 日志与审计 / 指标）覆盖无遗漏无重复；只读 4 项（dataDir/staticDir/metricsDbPath/version）无输入控件；默认文本/整数范围与 config.md §3.2 一致（adminPort 1–65535、sessionTtl 10–604800、logRetention 1–365、auditRetention 1–3650、metricsInterval 1–3600、metricsRetention 1–365、maxIps/Paths 1–1,000,000、storeTop* 1–10000；默认 0.0.0.0/9443/null/null/86400/info/30/90/true/10/30/10000/5000/10/10）；中文标签/说明/规则/单位/当前生效值/默认值/机器键名齐全；控件 number(min/max/step=1)、select logLevel 5 档、checkbox metricsEnabled、text/tlsPath 占满行；`aria-describedby` / `aria-invalid` / label htmlFor；热/重启徽标来自 `view.applyMode`；pendingRestart 行内“待重启生效”+顶部告警、保存后 Toast/提示与刷新视图；重置修改、重新加载（脏时 ConfirmDialog 确认、失败保留表单并错误条）、保存防重入（savingRef）、409/422/5xx 映射与字段 details 保留；未保存脏计数（按原始表单字符串；纯格式差异如 "09443" 会被计脏但保存判无修改，仅观察）。除 F-01 外最小 PATCH 仅含变化字段（整数 number、枚举/布尔、adminBind trim）。 |
| 指标页 | 实例下拉“全部实例”+各实例（保留已选未知实例选项）；快照与历史查询均带 `instanceId`（全部时不传）；自动刷新勾选→三个 usePolling 5000ms，取消→0（仅停定时器；筛选/指标/范围变化仍即时请求一次，手动刷新仍可用）；手动刷新 reloadSnapshot/Instances/History；刷新按钮 disabled=pageRefreshing；更新时间用 snapshot.ts/抓取时间，汇总周期显示；enabled=false→显示“指标已关闭”说明并暂停 history（enabled=false），恢复后累计不清零提示；快照/历史/实例错误均有 ErrorBanner+重试并保留旧数据（F-03 为跨筛选匹配边界）；空数据 0/空态；11 分区全部存在：overview/requests/trends/latency/sse/tunnel/ips/paths/errors/runtime/storage；趋势表 5 指标 × 4 窗口来自 snapshot.trends，走势图用 `/api/metrics/history?metric&range&instanceId`，metric/range 选择联动并忽略不匹配旧响应（F-03：instance 未纳入匹配）；概览卡/速率/字节/平均耗时/压缩率/错误分类（已知 9 类+动态未知类追加）/methods/statusClasses/buckets/ip/path TOP/overflow 标签/运行时/存储；格式化统一用 lib/format（bytes/速率/ms/秒/本地时间/百分比/整数），无 mock/演示数据。 |
| 自研 SVG/无障碍 | Sparkline：过滤非有限/负值，空态可见文案；面积+折线、单点圆点；`role="img"` + `aria-label` + `<title>`（最新/峰值/样本数）；TrendChart：按 ts 排序、过滤非有限、去负、单点/空态、≤48 点圆点 title、>48 仅末点，5 水平网格 + Y 刻度（bytes→B/KB/MB/GB，count 整数）+ 最多 5 个 X 本地时间刻度（24h 日期时间、其余时间），`role="img"` + aria-label + title，viewBox 自适应；无第三方图表库/新依赖。 |
| 代码结构/TypeScript/CSS | `"use client"` 页面仅薄壳（config 22 行、metrics 210 行）；配置拆分为数据编排 ConfigForm / 表单 ConfigEditor / 纯函数 configModel / CSS module；指标拆分为页面编排 / MetricsPanels（Tile/Panel/EmptyHint 小组件） / Sparkline / TrendChart / 纯函数 metricsModel / CSS module；类型严格（无 any、无 @ts-ignore、无 eslint-disable）；命名清晰、注释含 why（异步代际/防重入/错误映射/SVG 刻度/空态/为何不轮询配置等）；CSS 变量/响应式/模块化；无 TODO/FIXME/console/debugger/mock/假数据/占位（扫描命中仅注释中“占位文案/演示数据”字样）。 |
| 实际 API/无新依赖 | 仅调用 `configApi.get/update`、`instancesApi.list`、`metricsApi.snapshot/history`（真实同源 `/api/...`，apiFetch credentials same-origin + CSRF 由 lib/api 处理）；无新依赖：package.json 673B/`02b8f1561ab9…`、package-lock.json 219,808B/`1f29a880caa4…`、next.config 388B/`bd6e55bd0e9b…`、tsconfig 957B/`b7e5696e8048…`、eslint 747B/`10f4af02df10…` 均与 FE-0/FE-1 基线一致；types.ts 22,570B/`594a95b7e7c2…`、api.ts 16,333B/`b743cd22bf03…`、polling.ts 7,911B/`cd99b98ba84d…` 未改。 |

## 3. SE 独立命令/证据（`D:\proxy\new\web`；Node v24.13.0 / npm；01:28 与 08:18–08:26 两轮，11 文件哈希全程未变）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| typecheck | `npm.cmd run typecheck`（tsc --noEmit） | **exit 0**，无诊断（两轮一致） |
| lint | `npm.cmd run lint`（eslint . --max-warnings=0） | **exit 0**，无输出（0 error/0 warning；两轮一致） |
| build | `npm.cmd run build`（Next.js 16.5.3 Turbopack） | 01:28 首轮 **exit 0**（Compiled successfully in 795ms，/、/_not-found、/config、/metrics 等全 Static）；08:18 复跑首次 exit 1 原因为 **“Another next build process is already running”**（并行构建锁，不是代码错误）；待释放后重试 **exit 0**（Compiled successfully；/、/_not-found、/audit、/bans、/config、/instances、/login、/logs、/metrics 全 Stat）。TSE 验证时请在无并行构建时复跑。 |
| out 产物 | `Get-ChildItem web\out -Recurse -File` | build 后 **65 文件 / 1,086,027 B**（含并行 WP-FE-3 新增的 audit/bans/logs/instances 页面；t32 11 文件之外的变化，不归 t32）；`config.html` 9,848B、`metrics.html` 10,098B 存在；`server.js` 不存在；无 standalone；早先 01:28 时 out 为 47 文件/947,229B（当时仅有 FE-0/FE-1/FE-2 路由）；不把并行 FE-3 产物计入本 WP 范围。 |
| 67/67 自检证据 | 检查 `docs/reviews`、`web`、`tests` 下 t32/fe2/selfcheck/67 相关文件 + t32 owner 报告 | **未在仓库中找到 t32 67 项自检的持久化脚本/日志/证据文件**（t32 报告声称 67/67，应为临时 Node/DOM harness）；SE 无法独立复跑该 67 项，只能复核可复现的 typecheck/lint/build/out 与代码/断言。属证据可追溯性缺口（非阻断，记为观察）：建议 frontend 在 round 2 报告附 67 项自检的命令/输出摘要/临时脚本位置或关键断言清单，TSE 需对 F-01/F-02/F-03 修复独立复跑并重建证据；不得仅引用 67/67 宣称作为通过依据。 |
| 范围/快照 | `Get-FileHash` 11 文件 + 关键 lib/package + origin | 11/11 哈希与 01:28 一致；package/lib 未变；01:28 后仅并行 WP-FE-3 audit/bans/logs/instances 文件被其他工作改动（非 t32 范围）；origin status/diff 空、HEAD=`d64ae14…` 未变；SE 未修改 web/实现/测试/Cargo.lock/origin。 |

## 4. Findings（结构化）

| id | severity | file:line | problem | requiredFix | resolved |
|---|---|---|---|---|---|
| F-01 | **medium** | `web/src/components/config/configModel.ts:446-464`（`validateAndBuildConfigPatch`；`ConfigEditor.tsx:128,146` 直接发送） | TLS「仅变更字段」与后端同 PATCH 成对规则冲突：初始已配置 cert+key 时只改其中一个，patch 仅含该字段 → 后端 422（同一 PATCH 必须同时提交两字段），合法轮换/更新无法保存。 | 任一 TLS 字段变化且最终成对/校验无错时，patch 同时写入 `tlsCertFile` 与 `tlsKeyFile`（含未变的那个/含显式 null）；两者均未变不写；错误不发请求；`changedCount` 至少按实际变化计数但 patch 成对。补 ①只改 cert、②只改 key、③同时改、④同时清空、⑤不成对拦截、⑥非 TLS 最小 PATCH 保持 的回归；修复后重跑 typecheck/lint/build。 | false |
| F-02 | low | `web/src/components/config/ConfigForm.tsx:48`（相关 `:30-48,131-134`） | `loading = view===null && pollLoading && !pollRefreshing`，而 `pollLoading = refreshing && data===null`，恒为 false；首次 GET 期间不显示加载态，反而显示“配置暂不可用，请点击上方「重试加载」”，加载分支不可达。 | 改为 `view === null && pollLoading`（或合并 reloading 且无旧视图时），失败仍显示 loadError+重试；补首屏 loading/成功后表单断言。 | false |
| F-03 | low | `web/src/app/(app)/metrics/page.tsx:69-89,162-200`；`web/src/components/metrics/MetricsPanels.tsx:177` | 切换实例筛选后旧筛选 history/快照被保留且无 instance 键校验：新请求挂起/失败时，上一筛选（全部或其它实例）的曲线/数值仍展示在当前实例筛选下（historyMatches 仅 metric+range；history response 无 instanceId）；同筛选刷新保留旧数据无问题，跨筛选会误读。 | 给 history/快照缓存附请求键（至少 instanceId）并在渲染前校验；键不匹配显示加载/空态或显式标注“上次成功数据（原筛选）”；失败时不以旧筛选数据冒充当前筛选；补切换实例+失败/挂起的匹配逻辑自检。 | false |

**阻断判定**：F-01 medium 使 verdict=needs_revision；F-02/F-03 low 建议同轮修复，不单独阻断但应在 round 2 一并核对。

## 5. 观察项（非阻断）

- **67 项自检证据未入库**（见 §3）：round 2 请提供可复跑命令/脚本或断言清单；TSE 独立验证需覆盖 F-01/F-02/F-03 新断言与真实同源后端联调（尤其 TLS 单字段修改、切换实例失败场景）。
- **ConfigForm 脏计数按原始字符串**：整数前导零/空白（如 "09443"）计脏但保存判无修改（“未检测到任何修改，无需保存”），状态文案不一致；可考虑按规范化值计脏或保存时同步 onDirtyChange(false)。低优先，不影响保存正确性。
- **快照/指标初始 loading 一帧**：metrics page 的 `snapshotLoading` 依赖 usePolling 的 refreshing（首帧 false），首帧显示“暂不可用…重试”，effect 后才进入加载；与 F-02 类似但更短（一帧），可顺手统一 loading 判定。
- **压缩节省百分比可为负**：wire/payload>1（不可压缩数据+开销）时 `(1-ratio)*100` 显示负百分比；可提示“膨胀 x%”或不显示负节省；仅展示语义。
- **Next RSC 点分路径静态托管约定**：已由 SE 在 t42 写入 architecture §6.2 / WBS WP-11（真实文件优先、`/(.*/)?__next.<seg>.<rest>.txt` 嵌套映射、缺失 `*__next.*` 404 不回退、其他 `path.html`→`index.html`、目录名不写死）；本轮 out 同时含 FE-3 路由与 RSC 产物，由 WP-11 静态处理器承接，不属 t32 范围；TSE 联调需从 new 根启动 server 覆盖 `/config`、`/metrics` 与 RSC 导航。
- **并行工作区**：01:28 后 WP-FE-3 audit/bans/logs/instances 正在并行落盘（其函数曾导致 08:18 首轮输出 47→65 文件与构建锁）；t54 评审/命令均以 11 文件哈希锁定范围，不评价 FE-3 内容。

## 6. Gate 记录（WP-FE-2 / t54）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（frontend，t32） | 已提供（证据可追溯性待补） | t32 报告 11 文件、15+4 字段、最小 PATCH、错误映射、11 分区、SVG、typecheck/lint/build/out、67/67 自检；SE 复跑 typecheck/lint/build 通过；67/67 无持久化证据（观察） |
| SE review（t54，签 1） | **needs_revision（不通过）** | F-01 medium（TLS 单字段 patch→后端 422，真实功能缺陷）；F-02 low（初始 loading 恒 false）；F-03 low（跨实例筛选旧数据未匹配）；其余主体（字段覆盖/元数据/11 分区/筛选/轮询/禁用态/SVG/a11y/错误映射/无新依赖/范围）通过；修复+回归后 round 2 再复审，再交 TSE |
| TSE 验证（签 2） | **未开始（待修复后）** | round 2 SE pass 后再建；需独立复跑 typecheck/lint/build（无并行锁）、out、F-01/F-02/F-03 新回归、真实 server+client 联调配置保存/TLS 双字段/实例筛选失败等；67 项自检请 frontend 提供可复跑证据 |
| PM 最终签署（签 3） | **pending** | 待 SE round 2 pass + TSE passed |
| Gate 结论 | **SE review NEEDS_REVISION；WP-FE-2 三签未启动完成** | 本评审不代签 TSE/PM；未修改 web 实现/测试/依赖/origin |

*Review Record t54 · SE · 2026-12-21（WP-FE-2 round 1，verdict=needs_revision；F-01 medium + F-02 low + F-03 low）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*