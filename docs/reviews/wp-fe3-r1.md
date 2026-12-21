# Review Record — t58 · WP-FE-3 日志页 / 审计页 / 封禁页 SE 评审（round 1）

| 项 | 内容 |
|---|---|
| 被评任务 | `t33` WP-FE-3 日志页、审计页与封禁页（owner：frontend，status=completed；14 个新文件） |
| 评审任务 | `t58` review（round 1；reviewer：SE；attempt `a8dd5483-6409-4619-b2be-9a4f9fa4e856`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，08:40–08:55） |
| 适用门禁 | `quality-gate.md` v1.0；合同：`wbs-wave2.md` WP-FE-3、`api-contract.md` §4.9–§4.12、`architecture.md` §10.5、`requirements.md` R-132/R-133/R-134/R-30 |
| 被评快照（14 文件，SHA-256 前 16 位 / 大小） | `app/(app)/logs/page.tsx` 991B `c36d01f932b3fc30…`；`app/(app)/audit/page.tsx` 1,013B `b4c7746743f8ac29…`；`app/(app)/bans/page.tsx` 1,131B `b8aa91156474cef3…`；`components/logs/LogsExplorer.tsx` 6,468B `84027d2177f32380…`；`components/logs/LogsFeed.tsx` 10,584B `0a7076023fe1d775…`；`components/logs/logsModel.ts` 2,992B `d8923ab8057c307f…`；`components/logs/logs.module.css` 3,605B `2d725f31873bb160…`；`components/audit/AuditExplorer.tsx` 5,486B `f41a49f18f25914c…`；`components/audit/AuditFeed.tsx` 12,855B `6a739f126b55c101…`；`components/audit/auditModel.ts` 3,087B `a67a08c16808bee1…`；`components/audit/audit.module.css` 4,462B `9b7166984f7ad771…`；`components/bans/BansPanel.tsx` 8,387B `b6072a1d1d8088f0…`；`components/bans/bansModel.ts` 3,276B `abe5320d5e683166…`；`components/bans/bans.module.css` 1,981B `6cbe626607830207…`。评审期间 14/14 哈希未变 |
| 范围/环境 | `origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变。package.json 673B/`02b8f1561ab9…`、package-lock 219,808B/`1f29a880caa4…`、next.config 388B/`bd6e55bd0e9b…`、tsconfig 957B/`b7e5696e8048…`、eslint 747B/`10f4af02df10…`、lib/types.ts 22,570B/`594a95b7e7c2…`、api.ts 16,333B/`b743cd22bf03…`、polling.ts 7,911B/`cd99b98ba84d…`、format.ts 12,919B/`71b2b69953df…`、globals.css 33,258B/`9dc2872b3db4…` 均与 FE-0/FE-1/FE-2 基线一致未改。**并行说明**：08:37:26/08:37:38 并行 t55（WP-FE-2 修复）修改了 `components/config/configModel.ts`/`ConfigForm.tsx`（非 t33 的 14 文件，不属本轮范围）；t33 的 14 个 FE-3 文件在 08:20–08:29 落盘后未再变，评审以 14 文件哈希锁范围。SE 仅写 `new/docs/reviews/` |

## 1. 结论

- **SE review（round 1）：`verdict = needs_revision`（签 1 不通过；1 项 medium finding；需修复后 round 2 复审，暂不进入 TSE 独立验证）。**
- **F-01（medium，日志页 + 审计页共用缺陷）**：分页「加载更多」后，自动刷新用最新第一页替换 `firstItems`，但 `older` 只保存 cursor 返回的更早页、**不保留旧第一页的尾部条目**；`nextCursor` 又优先取 `older.nextCursor`。当自动刷新期间有新日志/审计事件进入使第一页滑动时，旧第一页与 `older` 之间出现**不可见的条目缺口**：已加载的条目从列表消失，「加载更多」还会用旧的更晚 cursor 跳过这些条目，除非手动刷新重置。默认 5s 自动刷新开启，多页（>50 条）浏览时必然可触发。详见 §3 F-01 与 §4。
- 除此之外主体质量较好：三页字段/筛选/防抖/回车/按钮、cursor 第一页加载更多、去重合并（静态数据下正确）、5s 自动刷新/暂停/手动刷新、加载/空/错误（保留旧数据）态、审计只读 + 详情 JSON 2 空格展开/复制、封禁 5 种状态/永久无倒计时/临时倒计时/热加载说明、a11y/响应式、无 mock/占位/TODO/console/新依赖；typecheck/lint/build 通过（9 路由全 Static；out 65 文件/1,085,988B）。修复 F-01 并补回归后可复审。
- **观察（非阻断）**：83/83 自检证据未在仓库找到持久化脚本/日志/断言清单（t33 为临时 harness 宣称）；SE 无法独立复跑 83 项，仅复核可复现的 typecheck/lint/build/out 与源码；round 2 请 frontend 附可复跑命令/关键断言，TSE 验证须独立重建证据，不得仅引用 83/83 宣称。其他观察见 §5。

## 2. SE 独立实跑证据（`D:\proxy\new\web`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| typecheck | `npm.cmd run typecheck`（tsc --noEmit） | **exit 0**，无诊断 |
| lint | `npm.cmd run lint`（eslint . --max-warnings=0） | **exit 0**，无输出（0 error/0 warning） |
| build | `npm.cmd run build`（Next.js 16.5.3 Turbopack） | **exit 0**；Compiled successfully in 747ms；Route `/`、`/_not-found`、`/audit`、`/bans`、`/config`、`/instances`、`/login`、`/logs`、`/metrics` 全部 `○ (Static)` |
| out | `Get-ChildItem web\out -Recurse -File` | **65 文件 / 1,085,988 B**（与 t33 声称一致）；`logs.html` 9,844B、`audit.html` 9,846B、`bans.html` 9,844B 存在；`server.js` 不存在、无 standalone |
| 源码扫描 | 14 文件匹配 `TODO|FIXME|console.|debugger|mock|演示|占位|localStorage|sessionStorage|document.cookie|fetch(|eslint-disable|@ts-ignore|\bany\b|window.location` | **0 命中**；真实 API 仅经 lib/api（logsApi/auditApi/bansApi/instancesApi），无 mock/假数据/占位/调试/外链；无 `dangerouslySetInnerHTML` |
| 范围/快照 | `Get-FileHash` 14 文件 + package/lib/globals/FE-2 + origin | 14/14 哈希与 t33 快照一致且评审期间未变；package/lib/globals 未改（无新增依赖）；t33 仅新增 14 个 FE-3 文件（未改 FE-1/FE-2 文件；08:37 改动为并行 t55 的 configModel/ConfigForm，不归 t33）；origin 未改 |
| 83/83 自检证据 | 搜索 docs/web/tests 下 fe3/t33/selfcheck/83 文件 + t33 报告 | **未找到持久化脚本/日志/断言清单**（t33 临时 harness 宣称）；仅可复核可复现的 typecheck/lint/build/out 与源码；记为观察（同 t32/t54，TSE 须重建证据） |

## 3. 核对通过项（round 2 对照）

| 模块 | 核对结果 |
|---|---|
| 日志页 `logs/page.tsx` + `LogsExplorer` + `LogsFeed` + `logsModel` | 5 列：时间（本地 `formatDateTime` + `<time dateTime={ts}>`）、级别（`StatusBadge` + `logLevelBadgeText`：TRACE/DEBUG/INFO/WARN/ERROR + 中文）、模块（code）、实例（有则 `shortenId` + title 完整 UUID，无则 —）、内容（message + requestId/clientId 截断 title）；`LOG_LEVEL_FILTER_OPTIONS` 全部级别 + trace/debug/info/warn/error（语义 ≥，文案“及以上”）；级别/实例/关键字三筛选，实例下拉来自 `GET /api/instances`（全部 + 各实例 + 已选未知实例保留 + 实例列表错误提示/重试）；关键字 `type=search`、约 400ms 防抖自动应用、回车/搜索按钮立即应用、清空按钮立即恢复（按钮 `disabled={!canClear}`）；已应用 keyword trim；筛选变化以 `key=level|keyword|instanceId` 重挂 LogsFeed 重置分页；`logsApi.list(query)` 带 `limit=50` 与 level/q/instanceId；`usePolling` 5s 自动（可取消→0）、手动刷新、按钮刷新中禁用、`initialLoading = first===null && error===null` 避免首帧闪现误导文案（正确）；错误条含错误码/详情/重试、保留旧数据；空态分“无数据/筛选无匹配”；「加载更多」用不可变 cursor 原样回传且 query 保持一致，`loadingMoreRef` + 按钮 disabled 防重入，追加 items + nextCursor，按 `logItemKey`（ts/level/module/instanceId/requestId/clientId/message）去重合并；静态无滑动时顺序正确（最新在前）；loadMore 失败显示独立错误条/重试；表 caption/headers scope/语义化；**F-01 分页+自动刷新缺口见 §4**。 |
| 审计页 `audit/page.tsx` + `AuditExplorer` + `AuditFeed` + `auditModel` | 只读说明；筛选区：动作下拉 = 全部动作 + `AUDIT_ACTIONS` 固定 12 项（中文 + 原始码），结果 = 全部 + success/failure/denied（中文 + 原始码），关键字防抖/回车/搜索/清空与日志一致、trim；`auditApi.list({limit:50, action?, result?, q?})`；筛选变化 key 重挂 Feed 重置分页/展开状态；7 列表头：时间、操作者、来源 IP、动作（中文 + 原始码；未知 action 仅显示原始码）、对象、结果（中文徽标 + 原始码）、详情；`aria-expanded`/`aria-controls` 展开/收起；展开行 `<td colSpan=7>` 显示 2 空格缩进 JSON（`formatAuditDetail` 序列化异常回退不抛出）、CopyButton 复制 JSON、标注“已由后端脱敏”；无任何编辑/删除控件；5s 自动/暂停/手动刷新、防重入、加载/空（含筛选空态）/错误保留旧数据；cursor 加载更多按 `item.id` 去重合并；14 文件扫描无 mock/console/外链；**F-01 同日志页见 §4**。 |
| 封禁页 `bans/page.tsx` + `BansPanel` + `bansModel` | 顶部 `role="note"` alert 显著说明外部修改 bans.json 自动热加载（≤2s）无需重启、页面每 5s 自动/手动刷新可见（`BANS_HOT_RELOAD_NOTE` 与 requirements R-28/R-30 一致）；5 列：IP（code + CopyButton 复制回退）、累计失败次数 `formatInt`、状态 `StatusBadge`（`banStatusLabel`：永久封禁 / 计数中 / 1 分钟封禁中 / 10 分钟封禁中 / 已到期 5 种；permanent 优先；未知 stage 回退原始码）、封禁到期/剩余时间、更新时间（`<time dateTime=updatedAt>` 本地展示）；`describeBanExpiry`：永久→无到期时间无倒计时（“无到期时间” muted）；bannedUntil null→“尚未封禁”；active 且未到期→本地到期时间 + `剩余 mm:ss / hh:mm:ss`（`remainingSecondsUntil` 向上取整 + `formatCountdown`）；active=false 有 bannedUntil→到期时间 + 已到期 muted；active 但本地到期→到期时间 + “已到期（等待刷新）” muted；每 1s 本地 `nowMs` 仅驱动倒计时、真实 active 仍以轮询结果为准；`GET /api/bans` 5s 自动/暂停/手动刷新、initialLoading 正确、错误条重试保留旧数据、空态、最近更新与 `lastLoadedAt` 展示；无编辑/删除控件；a11y/响应式；无 mock/TODO/console/外链。 |
| 三页通用 | 全局 401 由 `lib/api` apiFetch 回调清会话/跳转（三页未绕过，均用 API 模块）；无外部请求/外链；组件拆分：page 薄壳（22/23/22 行）+ Explorer（筛选/防抖）+ Feed/Panel（列表/轮询/cursor/详情/倒计时）+ 纯模型 + CSS module；命名清晰、why 注释充分（cursor 原样回传、去重、initialLoading 理由、为何每秒本地推进 nowMs、永久无倒计时等）；严格 TypeScript（无 any/@ts-ignore/eslint-disable）；CSS 有 `@media` 980/640 响应式、word-break/overflow-wrap、无 `outline:none`；CopyButton/ErrorBanner/Spinner/StatusBadge 复用；无新增依赖。 |

## 4. Findings（结构化）

| id | severity | file:line | problem | requiredFix | resolved |
|---|---|---|---|---|---|
| F-01 | **medium（阻断）** | `web/src/components/logs/LogsFeed.tsx:61-65,77-88,149-153`；`web/src/components/audit/AuditFeed.tsx:75-79,90-101`（同一缺陷） | **日志/审计分页「加载更多」后自动刷新会使已加载条目出现缺口并永久跳过部分条目。** 现状：`items = merge(firstItems, olderItems)`；`older` 只存 cursor 请求返回的更早页，不保存旧第一页；`nextCursor = older!==null ? older.nextCursor : first?.nextCursor`。场景（日志，审计按 id 同理）：初始第一页 L1..L50（nextCursor=C1）；点「加载更多」→ C1 返回 L51..L100（older.nextCursor=C2），列表 L1..L100、下次用 C2。默认 5s 自动刷新后新日志 N1..N5 到达，第一页滑为 N1..N5,L1..L45（first.nextCursor 变为指向 L46 的 C1'），`older` 仍为 L51..L100 → `merge(firstItems, olderItems)` = N1..N5,L1..L45,L51..L100：**L46..L50 从已加载列表消失**；再点「加载更多」仍用 `older.nextCursor=C2` 拉 L101..L150 → L46..L50 被永久跳过（直到手动刷新/重载）。这是默认自动刷新开启、>50 条日志/审计的常规多页浏览路径，违反 cursor 加载更多“追加更早条目且不重复/不丢已加载条目”的目标（R-132/R-133 页面数据完整性）。 |
|  |  |  | **requiredFix（两组件同修）**：保留“已加载的尾部集合”而不是仅存 cursor 页——例如把 `older` 改为累计 `tailItems`（首次加载更早页时把**当时的第一页快照**与 cursor 页合并存入 tail，后续 loadMore 追加到 tail；`nextCursor` 单独存最近 cursor 页的 nextCursor）；渲染用 `merge(liveFirstPage, tailItems)` 且**自动刷新只替换 liveFirst**，不丢弃 tail 中任何已显示条目（新第一页滑出的条目仍保留在 tail 中补齐缺口，重复由 dedupe 去除；tail 已在时 `nextCursor` 用 tail 的 cursor 而非 first.nextCursor）；手动刷新成功后再清空 tail（失败保留旧 tail 或恢复）。审计按 id 同构。补确定性回归：①第一页 L1..L50 → loadMore(L51..L100,C2) → 自动刷新第一页变 N1..N5,L1..L45 → 合并结果必须含 L1..L100 全量且无重复/缺口；②随后 loadMore 必须仍用 C2 拉取 L101.. 并正确追加（不得用 C1' 或跳过）；③多轮自动刷新/多次 loadMore 后集合单调不丢已加载条目；④手动刷新成功清空 tail、失败不丢已加载历史（或明确可接受行为）；日志与审计各覆盖；修复后重跑 typecheck/lint/build 并附可复跑自检/断言证据。 | false |

**无其他 medium/high/blocker findings。** F-01 修复前 verdict=needs_revision。

## 5. 观察项（非阻断）

- **83/83 自检证据未入库**（见 §2）：round 2 请 frontend 附可复跑命令/输出摘要/关键断言清单（尤其 F-01 新回归）；TSE 独立验证须重建证据，不得仅引用 83/83 宣称。
- **手动刷新失败会清空已加载更早页**：LogsFeed.tsx:71-75 / AuditFeed.tsx:84-88 在 `reload()` 前即 `setOlder(null)`；若首屏刷新失败（错误条显示、旧第一页仍在），此前加载的 older 页已丢失，需重新加载更多。可在 reload 成功后再清，或失败恢复旧 tail（与 F-01 requiredFix 一起处理更自然）。
- **关键字清空防抖与注释不一致（低）**：LogsExplorer.tsx:26 / AuditExplorer.tsx:27 注释“空串立即恢复全部/清空立即恢复”，但 useEffect 对任何 `next !== keyword`（含 `next === ""`）都走 400ms `setTimeout`；仅「清空筛选」按钮立即恢复；输入框退格清空会延迟约 400ms 才应用。建议空串立即 `setKeyword("")` 或修正注释；不影响主要功能。
- **去重键碰撞（低概率）**：`logItemKey` 用 ts/level/module/instanceId/requestId/clientId/message 内容键；同一毫秒、同级别/模块/实例/内容完全相同的两条独立日志会被合并为一条（日志无 id）。属边界近似；可接受，建议留意或加同键出现次数/服务端序号（若契约允许）。
- **`aria-controls` 指向折叠时未渲染的详情元素**（AuditFeed.tsx:241/251）：折叠时 `audit-detail-<id>` 不存在，展开后才出现；多数屏幕阅读器可容忍，可在展开时再挂 aria-controls 或始终渲染隐藏容器（注意 `hidden` 与 visibility）。
- **并行 t55 修改**：08:37 的 configModel.ts/ConfigForm.tsx 变更属 WP-FE-2 修复（非 t33），当前 out/build 包含并行工作区状态；t58 以 14 个 FE-3 文件哈希锁定范围，未评价/未改 FE-2 文件。TSE 复验时请确认 FE-2 修复已合入后的整合构建与 9 路由产物。
- **Next RSC 静态托管**：约定已由 SE t42 写入 architecture §6.2 / WBS WP-11（真实文件优先、`/(.*/)?__next.<seg>.<rest>.txt` 嵌套映射、缺失 `*__next.*` 404 不回退、其他 `path.html`→`index.html`、目录名不写死）；由 WP-11 承接，不属 t33；TSE 联调需从 new 根启动 server 覆盖 `/logs`、`/audit`、`/bans` 与 RSC 导航。

## 6. Gate 记录（WP-FE-3 / t58）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（frontend，t33） | 已提供（证据可追溯性待补） | t33 报告 14 文件、日志/审计/封禁功能、83/83 自检、typecheck/lint/build/out；SE 独立复跑 typecheck/lint/build/out 通过；83/83 无持久化证据（观察） |
| SE review（t58，签 1） | **needs_revision（不通过）** | F-01 medium：日志/审计「加载更多」后默认自动刷新导致已加载条目缺口并永久跳过；修复+回归后 round 2 再复审，再交 TSE；其余主体（字段/筛选/防抖/cursor 静态语义/去重/轮询/错误空态/审计只读与详情/封禁 5 状态/倒计时/热加载说明/a11y/无新依赖/范围）通过 |
| TSE 验证（签 2） | **未开始（待修复后）** | round 2 SE pass 后再建；需独立复跑 typecheck/lint/build/out、F-01 新增分页+自动刷新回归、真实 server 联调日志/审计多页与封禁热加载、83 项自检证据重建/复核 |
| PM 最终签署（签 3） | **pending** | 待 SE round 2 pass + TSE passed |
| Gate 结论 | **SE review NEEDS_REVISION；WP-FE-3 三签未启动完成** | 本评审不代签 TSE/PM；未修改 web/实现/测试/依赖/origin |

*Review Record t58 · SE · 2026-12-21（WP-FE-3 round 1，verdict=needs_revision；F-01 medium，日志+审计同源；无其他 medium/high/blocker）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*