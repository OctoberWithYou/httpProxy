# t60 · WP-FE-3 repair-round-2 自检证据（frontend）

本目录持久化 t60（修复 t58 review 的 F-01 medium 阻断项）的**可复跑自检脚本与输出**，并覆盖同批顺手修复的三个观察项。脚本不参与 `web` 构建、不新增项目依赖：
- 纯函数脚本使用 `web/node_modules/typescript` 的 `transpileModule` 加载真实模型源码；
- 浏览器脚本使用本机 Edge（`channel: "msedge"` headless）与缓存的 `playwright-core`（可用 `PLAYWRIGHT_CORE_PATH` 指定其它 `index.mjs`），脚本内置同源临时 mock 服务（随机端口，托管 `web/out` 静态导出）。

## 一、修复摘要

| 项 | 文件 | 修复 |
|---|---|---|
| F-01 medium（阻断） | `logs/logsModel.ts`、`logs/LogsFeed.tsx`、`audit/auditModel.ts`、`audit/AuditFeed.tsx` | 用「已加载尾部集合 tail」替代仅保存 cursor 页的 `older`：① 首次 loadMore 时捕获**当时的第一页快照**，与 cursor 返回页合并存入 `tail.items`（去重）；后续 loadMore 只向 `tail.items` 追加 cursor 页（不再加入第一页快照）；② `tail.nextCursor` 单独保存最近 cursor 页的 `nextCursor`，不随自动刷新重置；③ 渲染用 `buildLogViewItems(liveFirstPage, tail)` / `buildAuditViewItems(liveFirstPage, tail)` 去重合并（第一页优先；日志按内容键、审计按 id 去重）；自动刷新只更新 live first，不丢 tail，新第一页滑出的旧条目（L46..L50 等）仍由 tail 补齐；④ 下一次 loadMore 的 cursor 由 `resolveLogNextCursor(tail, first.nextCursor)` / `resolveAuditNextCursor(...)` 决定：tail 已存在时只用 `tail.nextCursor`（tail 耗尽为 null 时不再回退到新的 `first.nextCursor`）；⑤ 手动刷新：`handleRefresh` 记录第一页成功响应计数，`await reload()` 后仅当成功计数增加（第一页真正刷新成功）才用 `resolveLogTailAfterManualRefresh(tail, succeeded)` / `resolveAuditTailAfterManualRefresh` 清空 tail；失败时 tail 原样保留、已加载历史不丢并显示可重试错误条。 |
| 观察项（日志/审计关键字空串） | `logs/LogsExplorer.tsx`、`audit/AuditExplorer.tsx` | 非空关键字仍 400ms 防抖；输入框 `onChange` 检测到清空（空串/纯空白）立即 `setKeyword("")`，无需等待防抖（与注释/提示一致），空串立即恢复全部。 |
| 观察项（审计 aria-controls） | `audit/AuditFeed.tsx` | 折叠时不输出 `aria-controls`（不再指向未渲染节点）；展开时输出 `aria-controls="audit-detail-<id>"` 且面板 `id` 对应；收起后移除。主行新增 `data-audit-id` 便于稳定定位（不影响展示）。 |

未改动：封禁页（`bans/`）、日志/审计的其它逻辑与样式、`web/src/lib/`、`globals.css`、`package*`、FE-1/FE-2 文件、docs 其它评审记录、origin、crates。

## 二、如何复跑

前置：Node 24（`v24.13.0` 已验证）；已按最终源码在 `new/web` 执行 `npm run build` 生成 `web/out`；浏览器脚本需要本机 Edge 与 `playwright-core`（默认读取本机缓存路径 `D:/CDriveCache/npm-cache/_npx/b48a3ddefa030334/node_modules/playwright-core/index.mjs`，可用环境变量 `PLAYWRIGHT_CORE_PATH` 覆盖）。

```powershell
# 在 new/ 目录下执行
# 1) 纯函数回归（日志 + 审计各自的 tail 分页状态机，回归 ①–④）
node docs/reviews/evidence/t60-fe3-selfcheck/run-selfcheck.mjs `
  1> docs/reviews/evidence/t60-fe3-selfcheck/selfcheck-output.json `
  2> docs/reviews/evidence/t60-fe3-selfcheck/selfcheck-stderr.txt

# 2) 浏览器集成回归（真实页面 + 可编程 mock 后端；日志/审计各跑 ①–④ 及观察项）
node docs/reviews/evidence/t60-fe3-selfcheck/browser-selfcheck.mjs `
  1> docs/reviews/evidence/t60-fe3-selfcheck/browser-output.json `
  2> docs/reviews/evidence/t60-fe3-selfcheck/browser-stderr.log
```

- 纯函数脚本 stdout 仅 JSON 汇总，stderr 为逐项 PASS/FAIL 行；未通过则退出码 1。
- 浏览器脚本内置 mock 后端：`GET /api/logs`、`GET /api/audit` 的第一页与 cursor 页可编程（`log-C1/log-C2/log-C3`、`aud-C1/aud-C2/aud-C3` 映射为 L51..L100 / L101..L150 / L151..L200），自动刷新后的「新第一页」携带**未注册的诱饵 nextCursor**（`log-live-1/2/3`、`aud-live-1/2/3`），mock 对未注册 cursor 返回 422 `INVALID_CURSOR` 并记录请求；因此若实现回退使用新的 `first.nextCursor`，加载更多会直接失败且断言失败。mock 还记录所有请求 cursor 并支持把第一页/日志/审计请求置为 500 以验证失败保留 tail。
- 浏览器脚本只读 `web/out`，不修改源码/产物；结束关闭浏览器与 HTTP 服务。

## 三、输出摘要（最终源码 + 最终构建）

- `selfcheck-output.json` / `selfcheck-stderr.txt`：**16/16 PASS**（日志 8 + 审计 8；Node v24.13.0，TypeScript 5.9.3），exit 0。
- `browser-output.json` / `browser-stderr.log`：**25/25 PASS**（日志 10 + 审计 13 + 全局 2；Edge headless 1366×900），exit 0。
  - `info.logsKeywordClearMs` / `info.auditKeywordClearMs`：清空关键字到恢复列表的实测耗时（约 50–90ms，远小于 400ms 防抖；测试阈值 <380ms）。
  - `info.logsAutoRefresh1Ms` / `info.auditAutoRefresh1Ms`：第一轮自动刷新实测约 4.7–4.8s（5s 轮询）。
  - 两条预期 console error 来自故意让手动刷新返回 500 的用例（网络错误日志），`pageErrors=0`、`externalRequests=0`。
- `typecheck.stdout.log` / `lint.stdout.log` / `build.stdout.log` / `contract-verify.log`：最终源码快照的验证输出（见下）。
- `verification.txt`：环境、退出码、范围与产物检查记录。
- `changed-files.sha256`：6 个改动源码文件的 SHA-256 / 行数 / 字节数。

## 四、确定性回归矩阵（日志日志/审计各覆盖 ①–④）

> 记号：L1..L200 为初始历史条目（最新在前），N1..N5 / M1..M3 / P1..P2 为后续自动刷新时新增的更新条目；C1/C2/C3 为历史 cursor 页的 nextCursor；C1'/C2'/C3' 为自动刷新后新第一页给出的 nextCursor（诱饵，不得用于已加载 tail 的后续分页）。

| 场景 | 日志（LogsFeed + logsModel） | 审计（AuditFeed + auditModel，按 id） |
|---|---|---|
| 初始 L1..L50 | LOG-01：视图 L1..L50；nextCursor=C1 | AUD-01：视图 L1..L50；nextCursor=C1 |
| 首次 loadMore(L51..L100, C2) | LOG-02：tail=L1..L100（含第一页快照），tail.nextCursor=C2；视图 100 条唯一 | AUD-02：tail=L1..L100（按 id 去重），nextCursor=C2；视图 100 唯一 id |
| 夹具有效性（旧实现会丢 L46..L50） | LOG-03：用「liveFirst1 + 仅 cursor 页」模拟旧 older 合并，缺失恰为 L46..L50 | AUD-03：同构确认缺失 L46..L50 |
| ① 自动刷新第一页 N1..N5,L1..L45 | LOG-04：视图精确为 N1..N5 + L1..L100（105 条唯一）；L46..L50 全部存在；边界位置 L45→索引 49、L46→50、L100→104 | AUD-04：同构 105 条（105 唯一 id + 105 唯一 label），L46..L50 存在，同样边界位置 |
| ② 随后 loadMore 必须用 C2（不是 C1'） | LOG-05：`resolveLogNextCursor(tail1, C1')===C2`；用 C2 拉 L101..L150 追加后 tail=L1..L150（不含 N），视图 N1..N5+L1..L150=155 条唯一、保持此前集合 | AUD-05：`resolveAuditNextCursor(tail1, C1')===C2`；追加 L101..L150 后 155 条唯一 id/label，不含 N |
| ③ 多轮自动刷新 + 多次 loadMore 单调不丢 | LOG-06：第二轮自动刷新（M1..M3,N1..N5,L1..L42）→ 视图 M1..M3+N1..N5+L1..L150=158 条唯一；tail 游标取 C3（不是 C2'）→ 追加 L151..L200（nextCursor=null）→ 视图 208 条唯一；tail 耗尽后 `resolveLogNextCursor(tail3, C2')===null`；第三轮自动刷新（P1..P2,M1..M3,N1..N5,L1..L40）→ 视图 P1..P2+M1..M3+N1..N5+L1..L200=210 条唯一，包含此前所有视图集合；tail 长度 100→150→200 单调、旧 tail 为前缀、自动刷新不修改 tail | AUD-06：完全同构：158 → 208 → 210 条唯一 id/label，tail 前缀单调，耗尽后不回退 first.nextCursor |
| 去重（重叠页） | LOG-07：cursor 页含 L90..L110 追加到 tail=L1..L100 → tail L1..L110（110）；视图与 liveFirst 重叠 L1..L45 只出现一次（115 条唯一） | AUD-07：按 id 去重同构（L1..L110、视图 115 唯一 id） |
| ④ 手动刷新成功/失败 | LOG-08：`resolveLogTailAfterManualRefresh(tail3, true)===null` → 视图=最新第一页 50 条（P1..L40），nextCursor 回到新 first.nextCursor；失败（false）→ tail 对象不变，视图仍 210 条唯一，含 L1..L200，nextCursor 仍为 null | AUD-08：完全同构（成功清空 50 条；失败保留 210 条唯一 id/label） |

浏览器（真实 DOM）对应断言（每条均 PASS）：

日志（10 项）：
- `LOG-SMOKE`：5 列、首行 L1、时间本地格式=datetime、级别徽标 `INFO 信息`、模块 `app`、50 行、加载更多可用、自动刷新默认勾选。
- `LOG-KW`：输入 `needle-xyz` 防抖后仅 L7（module=needle-xyz）；清空输入到恢复 50 行 + 发起 `q=null` 请求实测 **<380ms**（实测约 50–90ms；旧实现需等 400ms 防抖）。
- `LOG-LM1`：首次加载更多请求 cursor `log-C1`，得到 L1..L100（100 行唯一）。
- `LOG-A1`（回归①）：mock 第一页替换为 N1..N5,L1..L45（nextCursor 诱饵 `log-live-1`）；等待 5s 自动轮询后页面为 N1..N5 + L1..L100 = 105 行唯一，L46..L50 全部仍在，无错误条。
- `LOG-LM2`（回归②）：再次加载更多请求 cursor 为 `log-C2`（请求记录精确 `["log-C1","log-C2"]`，绝无 `log-live-1`）→ 页面 N1..N5 + L1..L150 = 155 行唯一。
- `LOG-A2`（回归③-1）：第二轮自动轮询（M1..M3,N1..N5,L1..L42，诱饵 `log-live-2`）→ 页面 M1..M3 + N1..N5 + L1..L150 = 158 行唯一。
- `LOG-LM3`（回归③-2）：第三次加载更多请求 `log-C3` → 追加 L151..L200（nextCursor=null）→ 页面 208 行唯一，加载更多按钮消失、显示「已显示全部日志」。
- `LOG-A3`（回归③-3）：第三轮自动轮询（P1..P2,M1..M3,N1..N5,L1..L40，诱饵 `log-live-3`）→ 页面 P1..P2 + M1..M3 + N1..N5 + L1..L200 = 210 行唯一；tail 耗尽后仍无加载更多按钮（不回退 `log-live-3`）、无错误条、无诱饵 cursor 请求、请求记录仍仅 `[log-C1,log-C2,log-C3]`。
- `LOG-RF1`（回归④失败）：mock 第一页返回 500，点击「刷新」→ 错误条「日志加载失败」+`INTERNAL_ERROR`+「重试」；已加载历史完整保留（仍 210 行唯一 M/N/L1..L200），无加载更多按钮。
- `LOG-RF2`（回归④成功）：清除 500 后点击错误条「重试」→ 错误条消失，tail 清空回到最新第一页 50 行（P1..P2,M1..M3,N1..N5,L1..L40），加载更多按钮重新出现，页脚「已加载 50 条」「还有更早日志」。

审计（13 项）：
- `AUD-SMOKE`：7 列、首行 L1（id=1001）、时间本地格式=datetime、动作中文 `退出登录`+原始码 `auth.logout`、结果 `成功`、操作者 admin、50 行、加载更多可见。
- `AUD-ARIA1/2/3`：折叠态按钮 `aria-expanded=false` 且**无 `aria-controls`**、无面板；展开后按钮「收起详情」、`aria-expanded=true`、`aria-controls=audit-detail-1001` 且面板含格式化 JSON（`"note": "L1"`）；收起后 `aria-controls` 移除、面板移除。
- `AUD-KW`：关键字 `needle-xyz` 仅 L7（detail JSON 匹配）；清空立即（<380ms，实测约 50–90ms）恢复 50 行并发起 `q=null` 请求。
- `AUD-LM1`：首次加载更多请求 `aud-C1` → L1..L100（100 行、100 个唯一 id）。
- `AUD-A1`（回归①）：自动刷新为 N1..N5,L1..L45（诱饵 `aud-live-1`）→ 页面 N1..N5 + L1..L100 = 105 行唯一 id，L46..L50 仍在，无错误条。
- `AUD-LM2`（回归②）：再次加载更多请求 `aud-C2`（请求记录 `["aud-C1","aud-C2"]`，无 `aud-live-1`）→ 页面 N1..N5 + L1..L150 = 155 行唯一 id。
- `AUD-A2`（回归③-1）：第二轮自动轮询（M1..M3,N1..N5,L1..L42，诱饵 `aud-live-2`）→ M1..M3 + N1..N5 + L1..L150 = 158 行，单调不丢。
- `AUD-LM3`（回归③-2）：第三次加载更多请求 `aud-C3` → 追加 L151..L200（nextCursor=null）→ 208 行唯一 id，按钮消失、显示「已显示全部审计事件」。
- `AUD-A3`（回归③-3）：第三轮自动轮询（P1..P2,M1..M3,N1..N5,L1..L40，诱饵 `aud-live-3`）→ 210 行唯一 id；无加载更多按钮（不回退 `aud-live-3`）、无错误条、请求记录仍仅 `[aud-C1,aud-C2,aud-C3]`。
- `AUD-RF1`（回归④失败）：mock 第一页 500 → 错误条「审计记录加载失败」+`INTERNAL_ERROR`+「重试」；历史完整保留（210 行、210 唯一 id），无加载更多按钮。
- `AUD-RF2`（回归④成功）：清除 500 后点「重试」→ 错误条消失，tail 清空回到最新第一页 50 行（P1..L40，50 唯一 id），加载更多按钮重新出现、页脚「已加载 50 条」「还有更早事件」。

全局（2 项）：`GLOBAL-01` 无 pageerror；`GLOBAL-02` 无外部请求。

## 五、关键断言清单 / 旧 83/83 证据说明

- 原 t33 的 83/83 断言来自临时（`%TEMP%`）harness，按当时流程未入库且已清理，无法原样恢复；本次 t60 已按契约要求将**可复跑**的纯函数 + 浏览器回归脚本与输出持久化在本目录（16 + 25 项），覆盖 F-01 全部确定性回归 ①–④（日志与审计各自）与观察项，并对日志/审计的基础展示（列、时间格式、级别、动作中文+原始码、结果徽标、详情 JSON 展开）做了 smoke 断言。t33 原有的完整 83 项功能清单（筛选/实例/错误路径等）在 t33 报告中仍可查；TSE 可基于本目录脚本扩展重建全量证据。

## 六、最终验证（最终快照）

- `npm run typecheck` exit 0（`tsc --noEmit` 无诊断）
- `npm run lint` exit 0（`eslint . --max-warnings=0`，0 error / 0 warning）
- `npm run build` exit 0（Next.js 16.5.3 Turbopack；9 条路由全部 Static；Generating static pages 10/10）
- 合同 verify 串联命令 exit 0（`CONTRACT_VERIFY_EXIT=0`；见 `contract-verify.log`）
- verify2 exit 0：`out/index.html`、`out/logs.html`、`out/audit.html` 存在；`out` 65 文件 / 1,087,720 B；`_next/static` 28 文件；out 全量检索 `Liang12123` 命中 0。
- 范围：仅修改 6 个 inScope 源码文件（见 `changed-files.sha256`）+ 新增本证据目录；08:48 后 `web/src` 无其它改动；未改 `web/src/lib/`、`globals.css`、`package*`、FE-1/FE-2 文件、docs 其它评审记录、origin、crates；`package.json`（673 B，mtime 2026-12-20 22:38:48）与 `package-lock.json`（219,808 B，mtime 22:36:45）未变，无新依赖；临时浏览器/Node 进程已全部退出（残留检查 0）。

## 七、备注 / 已知边界

- 手动刷新失败时保留「当前实时第一页 + 已加载 tail」并显示错误条；点击错误条「重试」或「刷新」成功后清空 tail、回到最新第一页（这是验收允许的「失败保留旧 tail」行为）。
- 自动刷新期间若新第一页与 tail 有重叠，合并时以实时第一页优先（日志内容键 / 审计 id 去重），tail 内部保持原有顺序；同一 tail 页内若 cursor 页返回与 tail 重复的条目也会去重。
- 筛选（关键字/级别/动作/结果/实例）变化时 LogsFeed/AuditFeed 以 key 重新挂载，tail、展开状态与加载更多错误随之重置（新查询从头分页）。
- 清空关键字立即恢复全部；非空关键字仍 400ms 防抖；回车/搜索按钮立即应用。
- `aria-controls` 仅在展开时输出（指向当前已渲染的 `audit-detail-<id>`）；折叠时只保留 `aria-expanded="false"`。