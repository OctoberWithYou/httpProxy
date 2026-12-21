# fe1-f01-copy · WP-FE-1 F-01 low 文案修正证据（t65）

本目录持久化「修正 `PORT_CONFLICT` 指引文案，使其不再误导修改 `targetPort`」的可复跑断言脚本与验证输出；不参与 web 构建、不新增依赖。

## 一、问题与修正

- 原 `ERROR_GUIDANCE.PORT_CONFLICT`（`web/src/components/instance/instancePresentation.ts`）：
  > 端口冲突：代理端口、隧道端口与目标端口需互不相同，且不能与管理端口或其他实例的端口冲突。
  该文案把目标服务的 `targetPort` 与本地监听端口混在一起，暗示要修改目标端口才能解决冲突。契约（config.md §3.2 / api-contract §4.4）只要求 `proxyPort`/`tunnelPort` 互不相同且不与 `adminPort` 或其他实例的 `proxyPort`/`tunnelPort` 冲突；`targetPort` 是目标服务端口，不探测、不参与本地端口冲突校验。
- 修正后的文案（仅改这一条；其他错误码处置建议、格式化逻辑、`formatInstanceTarget` 均未动）：
  > 端口冲突：本地监听端口 proxyPort 与 tunnelPort 必须互不相同，且不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突；targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验。

`describeInstanceError(new ApiClientError({ code: "PORT_CONFLICT", message: "端口冲突", status: 409 }), "保存实例")` 的完整输出因而是：

> 保存实例失败：端口冲突（错误码：PORT_CONFLICT）。端口冲突：本地监听端口 proxyPort 与 tunnelPort 必须互不相同，且不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突；targetPort 属于目标服务实际监听的端口，不参与本地端口冲突校验。

## 二、如何复跑

前置：Node 24（已验证 `v24.13.0`）；已按最终源码在 `new/web` 构建（`npm run build`），因为 C14 同时检查构建产物。

```powershell
# 在 new/ 目录下执行
node docs/reviews/evidence/fe1-f01-copy/run-copy-check.mjs `
  1> docs/reviews/evidence/fe1-f01-copy/copy-check-output.json `
  2> docs/reviews/evidence/fe1-f01-copy/copy-check-stderr.txt
```

- 脚本用 `web/node_modules/typescript` 的 `transpileModule` 加载**真实** `instancePresentation.ts` 与 `lib/api.ts`（含 `@/…` 解析），实例化真实 `ApiClientError` 调用 `describeInstanceError`，不是复制文案做字符串测试。
- stdout 为 JSON 汇总（`total/passed/failed/results` 及旧/新指引原文）；stderr 为逐项 PASS/FAIL 行；全部通过退出码 0。
- 当前输出：`copy-check-output.json` / `copy-check-stderr.txt` → **20/20 PASS**，exit 0。

## 三、断言清单（20 项）

| 编号 | 断言 |
|---|---|
| C01 | 源码包含修正后的完整 `PORT_CONFLICT` 指引；不再含旧误导文案（「代理端口、隧道端口与目标端口需互不相同」「代理端口、隧道端口与目标端口」）；含 targetPort 说明句 |
| C02 | `describeInstanceError(PORT_CONFLICT, "保存实例")` 输出 = `保存实例失败：端口冲突（错误码：PORT_CONFLICT）。` + 新指引；错误码/消息前缀格式不变 |
| C03 | 正向：`本地监听端口 proxyPort 与 tunnelPort 必须互不相同` |
| C04 | 正向：`不能与管理端口 adminPort 或其他实例的 proxyPort/tunnelPort 冲突` |
| C05 | 正向：`targetPort 属于目标服务实际监听的端口` |
| C06 | 正向：`不参与本地端口冲突校验` |
| C07 | 负向：不含「目标端口」字样；不含旧整句/旧片段；无 `targetPort … 需互不相同/必须互不相同/不能与/不得与` 之类约束；没有把 proxyPort、tunnelPort 与 targetPort 并列为本地监听端口 |
| C08 | 指引以句号结束；不含旧称「代理端口」「隧道端口」；不出现 `targetPort 与` 的并列约束 |
| C09-PORT_IN_USE / NAME_CONFLICT / INSTANCE_RUNNING / VALIDATION_FAILED / NOT_FOUND / CSRF_INVALID / PAYLOAD_TOO_LARGE | 7 个其他错误码的 `describeInstanceError` 完整输出逐字不变（处置建议文案与基线一致） |
| C10 | 未知错误码（INTERNAL_ERROR）不追加处置建议（格式不变） |
| C11 | 非 ApiClientError 回退 `getErrorMessage`（`启动失败：network down`，行为不变） |
| C12 | `formatInstanceTarget` 行为不变：IPv4 `http://127.0.0.1:8080`、IPv6 `https://[::1]:8443`、已带方括号 `http://[::1]:80` |
| C13 | 真实输出绑定：包含错误码与 targetPort 归属/不参与校验句；不含引导修改/更换 targetPort 或要求 targetPort 与本地端口互异的表述 |
| C14 | 构建产物 `web/out/_next/static` 的 `.js/.txt` 含新句（`不参与本地端口冲突校验`，命中 2 个文件）且不含旧句（0 命中） |

## 四、最终验证（最终源码快照）

- `npm run typecheck` exit 0（`tsc --noEmit` 无诊断）→ `typecheck.stdout.log`
- `npm run lint` exit 0（`eslint . --max-warnings=0`，0 error / 0 warning）→ `lint.stdout.log`
- `npm run build` exit 0（Next.js 16.5.3 Turbopack；9 条路由全部 Static；Generating static pages 10/10）→ `build.stdout.log`
- 合同 verify 串联命令 exit 0（`CONTRACT_VERIFY_EXIT=0`）→ `contract-verify.log`
- verify2 exit 0：`out/index.html`、`out/instances.html` 存在；out 全量检索 `Liang12123` 命中 0；`out/_next/static` 检索旧文案命中 0。`out` 65 文件 / 1,087,962 B；`_next/static` 28 文件。
- `run-copy-check.mjs` 20/20 PASS（exit 0），在最终构建后重新运行。

## 五、范围检查（仅改该文件）

- 仅修改 1 个源码文件：`web/src/components/instance/instancePresentation.ts`（2086 B → 2212 B；SHA-256 `d69dd683…` → `264d3b36…`；新内容见上；43 行）。
- 已签 WP-FE-1 其余 9 个文件 SHA-256/大小与 SE t43 / TSE t45 记录**逐字一致**（见 `fe1-snapshot-check.txt`）：`(app)/page.tsx`(20f75d5d…, 20769 B)、`(app)/instances/page.tsx`(a16c403b…, 13185 B)、`StatCard.tsx`(6e6bf81c…, 1623 B)、`InstanceForm.tsx`(f1f50245…, 24044 B)、`InstanceTable.tsx`(69f1a48e…, 7688 B)、`TokenPanel.tsx`(c64a32c5…, 10232 B)、`instanceFormModel.ts`(ac186718…, 17372 B)、`instance.module.css`(6efec905…, 10169 B)、`statCard.module.css`(584fc5cf…, 1606 B)。
- 09:00 之后 `web/src` 仅 `instancePresentation.ts` 一个文件变更（`web/.next/package.json` 为 `next build` 生成的 `.next` 缓存产物，已被忽略、不属于源码/已签快照）；FE-2/FE-3/config/metrics/logs/audit/bans、`web/src/lib/`、`globals.css`、`package.json`、`package-lock.json` 均未改（manifest mtime 仍为 2026-12-20 22:38:48 / 22:36:45，大小 673 B / 219,808 B）；未触碰 origin、crates、docs 其它评审记录或 `new/package.json`。
- 未新增依赖；脚本仅使用 Node 内建 + `web/node_modules/typescript`。

## 六、备注

- 本次仅关闭 WP-FE-1 三签时附条件的 F-01 low（文案观察）；不改变原 10 文件三签快照的有效范围（其余 9 文件字节级未变，本文件仅修正该常量字符串），不涉及 FE-2/FE-3 任何行为。
- 其他错误码文案与 `describeInstanceError` 的前缀/回退逻辑由 C02、C09*、C10、C11 逐一锁定；`formatInstanceTarget` 由 C12 锁定。
- 交 SE 快速复核 + TSE 签 2 补验；本报告不自行判定评审通过。