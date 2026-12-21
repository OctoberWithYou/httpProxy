# Review Record — t67 · WP-FE-1 F-01 low 文案修正 SE 快速复核（t65）

| 项 | 内容 |
|---|---|
| 被评任务 | `t65` WP-FE-1 F-01 low 文案修正（关闭 t43/t45 条件项；owner：frontend，status=completed） |
| 评审任务 | `t67` 快速复核（kind=review round 1；reviewer：SE；attempt `dc87e460-bc5c-43ff-af18-4c3165d11a97`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，09:14–09:20） |
| 适用口径 | `docs/reviews/wp-fe1-r1.md` F-01 low（t43）；`docs/reviews/wp-fe1-tse-verification.md`（t45 passed with F-01 low open）；`docs/config.md` §3.2 端口规则；`docs/api-contract.md` §4.4/409 `PORT_CONFLICT`；`quality-gate.md` v1.0 |
| 被评变更（仅 1 个源码文件） | `web/src/components/instance/instancePresentation.ts`：2,086B / `d69dd68328e9d2a0…` → **2,212B / `264d3b3622109ad4…`**（mtime 09:00:25，43 行；仅 `ERROR_GUIDANCE.PORT_CONFLICT` 常量字符串改为两行折行，其余代码不变） |
| 证据归档 | `docs/reviews/evidence/fe1-f01-copy/`：`run-copy-check.mjs` 13,668B（Node 24 + 仓库 TypeScript 转译真实 `instancePresentation.ts`+`lib/api.ts`）、`copy-check-output.json` 4,274B、`copy-check-stderr.txt` 1,770B、`verification.txt` 4,117B、`README.md` 7,322B、`changed-files.sha256`、`fe1-snapshot-check.txt`、`typecheck.stdout.log`/`lint.stdout.log`/`build.stdout.log`/`contract-verify.log` |
| 环境 | `origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/` |

## 1. 复核结论

- **SE 快速复核：`verdict = pass`（t65 文案修正正确、范围受控、证据可复跑；t43/t45 F-01 low 条件项在 SE 侧确认关闭；可交 TSE 签 2 补验后由 PM 关闭条件项/完成最终签署）。** 本次为关闭 t43/t45 F-01 low 的**受控后续变更**（仅 1 个非功能性文案常量文件变更，其余 9 个已签 FE-1 文件字节一致），不改变原 10 文件三签范围与 t43 pass / t45 passed 的效力，只用于补验关闭条件项；SE 不代签 TSE/PM。
- **新文案核对（准确、无误导）**：
  > 「端口冲突：本地监听端口 proxyPort 与 tunnelPort 必须互不相同，且不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突；targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验。」
  - `proxyPort` 与 `tunnelPort` 必须互不相同：与 config.md §3.2（proxyPort/tunnelPort 1–65535 且互异；实例校验 details 指 tunnelPort）一致。
  - 不得与 `adminPort`（或其他实例 `proxyPort`/`tunnelPort`）冲突：与 config.md §3.2（adminPort 不得等于任何已持久化实例 proxyPort/tunnelPort；实例端口校验对照 effective/values adminPort；PATCH adminPort 对照所有实例端口；409 `PORT_CONFLICT`）一致。
  - `targetPort` 属于目标服务实际监听的端口、不参与本地端口冲突校验：与 config.md §3.2/§4.2 的目标为服务端配置的远端目标（targetHost:targetPort，非本地监听端口）语义一致；不再出现旧整句/旧称“代理端口/隧道端口/目标端口互不相同”或“对 targetPort 的互异/冲突约束、修改 targetPort 引导”，消除 t43 F-01 low 的误导。
  - 完整输出格式保持 `{动作}失败：{服务端 message}（错误码：PORT_CONFLICT）。{新指引}`；其余 7 个错误码指引、`describeInstanceError` 前缀/回退、`formatInstanceTarget` 均未改（源码逐项核对 + harness C09/C10/C11/C12）。
- **范围核对**：仅 `instancePresentation.ts` 变更（`web/src` 在 09:00:25 之后无其他变更；t65 仅该文件）；已签 WP-FE-1 其余 **9/9 文件**大小+SHA-256 与 t43/t45 基线完全一致（mtime 仍 00:10–00:33）：`(app)/page.tsx` 20,769B/`20f75d5d87ab…`、`(app)/instances/page.tsx` 13,185B/`a16c403b44de…`、`StatCard.tsx` 1,623B/`6e6bf81c151c…`、`InstanceForm.tsx` 24,044B/`f1f5024594c1…`、`InstanceTable.tsx` 7,688B/`69f1a48ecac6…`、`TokenPanel.tsx` 10,232B/`c64a32c5465d…`、`instanceFormModel.ts` 17,372B/`ac186718164e…`、`instance.module.css` 10,169B/`6efec90528fc…`、`statCard.module.css` 1,606B/`584fc5cf3738…`；`instancePresentation.ts` 为 2,212B/`264d3b362210…`（t43/t45 基线 2,086B/`d69dd68328e9…`）。package.json 673B/`02b8f1561ab9…`、package-lock 219,808B/`1f29a880caa4…`、globals.css 33,258B/`9dc2872b3db4…` 与基线一致；lib/ 未改；FE-2/FE-3 当前哈希仍为其各自评审/修复快照（08:37–08:51 变更，早于 t65 且非 t65 引入；t65 未改）；未改 origin。

## 2. SE 独立复测（`D:\proxy\new` / `web`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 文案 harness | `node docs\reviews\evidence\fe1-f01-copy\run-copy-check.mjs` | **exit 0；total=20, passed=20, failed=0**（results 20 项全部 ok=True；C01 新句在/旧句不在、C02 完整输出、C03–C06 正向、C07/C08/C13 负向无 targetPort 约束/旧称、C09 其余 7 错误码逐字锁定、C10 未知码、C11 非 ApiClientError 回退、C12 formatInstanceTarget IPv4/IPv6/已加括号、C14 out 新句命中 2 文件/旧句 0） |
| typecheck | `npm.cmd run typecheck` | exit 0，无诊断 |
| lint | `npm.cmd run lint`（eslint . --max-warnings=0） | exit 0，零输出（0 error/0 warning） |
| build | `npm.cmd run build` | **exit 0**；Next.js 16.5.3 Turbopack Compiled successfully in 640ms；`/`、`/_not-found`、`/audit`、`/bans`、`/config`、`/instances`、`/login`、`/logs`、`/metrics` 共 9 路由全 ○ Static |
| out 文案扫描 | 扫描 `out/_next/static`（js/txt）与源码 | out 65 文件/**1,087,962B**（当前整合态，含此前 t55/t60 修复与本次文案）；**旧误导句“代理端口、隧道端口与目标端口需互不相同”命中 0；新句“targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验”命中 2 个文件（2 files）**；源码旧句 0/新句 1；无 server.js/standalone |
| 文件/证据核对 | `Get-FileHash` 10 FE-1 文件 + package/lib/globals + `changed-files.sha256`/`fe1-snapshot-check.txt` + origin | `instancePresentation.ts` 2,212B/`264d3b3622109ad4d09bc8fa9a9fbf87e4e744d222f194051f11af3af10592d1` 与 t65 `changed-files.sha256` 一致；其余 9/9 已签 FE-1 文件与 t43/t45 基线逐字节一致；`web/src` 09:00:25 后无其他变更；package/lib/globals 未变；FE-2/FE-3 未由 t65 改动；origin status/diff 空、HEAD=`d64ae14…` 未变 |

## 3. Findings

| id | severity | 状态 | 说明 |
|---|---|---|---|
| t43/t45 F-01 low | low | **closed（SE 快速复核确认）** | `ERROR_GUIDANCE.PORT_CONFLICT` 改为准确表述：本地监听端口 proxyPort/tunnelPort 互异且不与 adminPort/其他实例 proxyPort/tunnelPort 冲突；targetPort 属目标服务实际监听端口、不参与本地端口冲突校验；不再出现旧整句/误导 targetPort 的约束/修改引导；其余错误码/前缀/回退/格式化不变；纯函数 harness 20/20 PASS；typecheck/lint/build/out 验证通过；9/9 已签其余 FE-1 文件未变。 |

**无新 findings。**

## 4. 观察/交接（非阻断）

- **TSE 签 2 补验**：本 SE pass 仅关闭“文案/范围/证据”的 SE 侧条件项；按三签与 t45 记录，仍需 PM 建 TSE 补验（建议：核对 `instancePresentation.ts` `264d3b362210…`/2,212B 与其余 9 文件哈希；独立重跑 `run-copy-check.mjs` 20/20；无并行锁下复跑 typecheck/lint/build 与 out 新句 2/旧句 0；确认 9 路由 Static；记录 09:00:25 后 `web/src` 仅该文件变更、package/lib/globals 未变、origin 未改），通过后由 PM 关闭条件项并完成 WP-FE-1 最终签署。SE/TSE/PM 三签均不互相代签。
- **整合 out 说明**：当前 out 65 文件/1,087,962B 是 t55（FE-2 修复）+t60（FE-3 修复）+t65 文案等已合入工作区的整合产物，较 t65 证据记录（同为 65/1,087,962B）一致；TSE 以最终整合快照复验即可，FE-1 结论仅绑定上述 10 文件（其中 9 文件字节不变、1 文件仅文案常量变更）。
- **Harness 依赖**：`run-copy-check.mjs` 使用仓库本地 TypeScript + Node 24 转译真实源码（无新依赖，已归档可复跑）；SE 独立重跑与 t65 证据 20/20 一致。原文案失败反例由 harness C01/C07/C08/C13 锁定（旧句不在/无 targetPort 误导），且源码扫描复核。
- **t43/t45 快照有效范围**：原 t43/t45 结论针对 t43 记录的 10 文件（instancePresentation 2,086B）有效；本次仅该文件非功能文案变更为 2,212B，构成关闭 F-01 low 的受控后续快照（其余 9 文件+package/lib/globals 未变），不追溯改写 t43/t45 原记录；以本记录+TSE 补验记录作为该条件项关闭依据。

## 5. Gate 记录（WP-FE-1 / t67）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（frontend，t65） | 已提供 | 仅改 `instancePresentation.ts` PORT_CONFLICT 文案（2,086→2,212B/264d3b36…），证据归档 `evidence/fe1-f01-copy/`；报告 20/20 PASS、typecheck/lint/build/out；SE 独立复核一致 |
| SE 快速复核（t67，签 1 补充） | **pass** | 文案准确无误导、与 config.md §3.2/api-contract §4.4 一致；其余 7 错误码/前缀/回退/格式化未动；9/9 已签其余 FE-1 文件字节一致；harness 20/20、typecheck/lint/build exit 0、9 路由 Static、out 新句 2/旧句 0；t43/t45 F-01 low 条件项 SE 侧 closed；无新 findings |
| TSE 签 2 补验 | **待进行** | PM 另建；按 §4 建议复核并记录；通过后条件项正式关闭 |
| PM 最终签署（签 3） | **pending** | 待 TSE 补验 passed 后关闭条件项并签署 WP-FE-1 最终 approved |
| Gate 结论 | **SE 快速复核 PASS；WP-FE-1 最终签署仍待 TSE 补验 + PM（F-01 low 条件项 SE 侧已关闭）** | 本记录仅补充关闭 t43/t45 的 low 条件项，不改变原 10 文件三签范围；未代签 TSE/PM；SE 仅写 `new/docs/reviews/`，未改实现/测试/依赖/origin |

*Review Record t67 · SE · 2026-12-21（WP-FE-1 F-01 low 文案修正快速复核，verdict=pass；1 low 条件项 SE 侧 closed）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*