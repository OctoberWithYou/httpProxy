# t55 · WP-FE-2 repair-round-2 自检证据（frontend）

本目录是 t55（修复 t54 review 的 F-01 medium / F-02 low / F-03 low）的**可复跑自检脚本与输出**。
仅用于证据留存，不参与 `web` 构建；未新增任何项目依赖（纯函数脚本使用 `web/node_modules/typescript`，浏览器脚本使用本机 Edge + 缓存的 `playwright-core`）。

## 一、修复摘要（对应代码位置）

| 编号 | 文件 | 修复 |
|---|---|---|
| F-01 | `web/src/components/config/configModel.ts` `validateAndBuildConfigPatch` | TLS 成对规则：只要最终 TLS 两字段成对且无校验错误，且任一 TLS 值（规范化后的 `certValue`/`keyValue`）相对 `initial` 变化，则 PATCH **同时写入** `tlsCertFile: certValue` 与 `tlsKeyFile: keyValue`（未变化的一方显式携带初值；清空时显式写 `null`）；两者均未变不写任何 TLS 字段；成对/长度错误时两项都不写，`ConfigEditor` 因 errors 非空不发送请求。`changedCount` 按实际变化字段计数（TLS 至少 1）。非 TLS 字段仍保持最小 PATCH。 |
| F-02 | `web/src/components/config/ConfigForm.tsx` | 原 `loading = view === null && pollLoading && !pollRefreshing` 恒为 false（`pollLoading = refreshing && data===null` 与 `!pollRefreshing` 互斥）。改为 `loading = view === null && (pollLoading || pollError === null || (reloading && latestView === null && polledView === null))`：首次 effect 前 `pollLoading=false` 且 `pollError=null` 也显示「正在加载服务端配置…」；失败后 `pollError!==null` → 显示错误条 + 「重试加载」；手动重试期间显示加载态；成功后显示表单。`loadError`/重试逻辑保留。 |
| F-03 | `web/src/components/metrics/metricsModel.ts` + `web/src/app/(app)/metrics/page.tsx` | 新增请求键与缓存匹配纯函数：`snapshotRequestKey(instanceId)`、`historyRequestKey(instanceId, metric, range)`、`wrapMetricsRequestError(key, error)`、`extractCurrentMetricsError`、`selectSnapshotView`、`selectHistoryView`。页面把快照/历史的**成功结果与失败错误都附带发起请求时的键**（快照：instanceId，""=全部实例；历史：instanceId+metric+range）；渲染前校验键与当前选择一致：键不一致时旧数据不展示（loading 加载态；若当前键有错误则 error 态显示错误条+占位），旧键错误被忽略；同键刷新失败保留同筛选旧数据并配错误条；历史响应再以自带的 `metric`/`range` 复核；头部「更新时间/汇总周期」仅取当前键快照。 |

## 二、如何复跑

前置：Node 24（`v24.13.0` 已验证）、已在 `new/web` 执行 `npm run build` 生成 `web/out`；浏览器脚本需要本机 Edge（`channel: "msedge"`）与可用的 `playwright-core`（默认使用本机缓存路径，可用环境变量 `PLAYWRIGHT_CORE_PATH` 指向任意 `playwright-core/index.mjs`）。

```powershell
# 1) 纯函数回归（F-01 TLS 成对 PATCH 全矩阵 + F-03 请求键缓存选择器）
node new/docs/reviews/evidence/t55-fe2-selfcheck/run-selfcheck.mjs `
  > new/docs/reviews/evidence/t55-fe2-selfcheck/selfcheck-output.json `
  2> new/docs/reviews/evidence/t55-fe2-selfcheck/selfcheck-stderr.txt

# 2) 浏览器集成自检（F-01 保存集成 + F-02 首屏 loading/失败重试 + F-03 切换实例/历史 挂起/失败/迟到响应）
node new/docs/reviews/evidence/t55-fe2-selfcheck/browser-selfcheck.mjs `
  > new/docs/reviews/evidence/t55-fe2-selfcheck/browser-output.json `
  2> new/docs/reviews/evidence/t55-fe2-selfcheck/browser-stderr.log
```

- 纯函数脚本：stdout 仅输出 JSON 汇总（`total/passed/failed/results`）；PASS/FAIL 行写 stderr。脚本用 `web/node_modules/typescript` 的 `transpileModule` 加载真实源码 `configModel.ts` / `metricsModel.ts`（含 `@/lib/*` 解析），**不是**复制实现。
- 浏览器脚本：脚本内启动临时 HTTP 服务（同进程、随机端口，托管 `web/out` 并实现与契约一致的 mock `/api/auth/session`、`/api/instances`、`/api/config`、`/api/metrics/snapshot`、`/api/metrics/history`；对 `PATCH /api/config` 采用严格 TLS 成对校验：只带一个 TLS 字段即 422，用于验证 F-01 根因已消除）；通过 Edge headless 打开真实页面并断言 DOM 文本/属性/请求记录；结束后关闭浏览器与服务器。脚本不修改 `web/out` 或任何源码。
- 结果均为退出码 0 时才视为通过；当前输出文件见第三节。

## 三、输出摘要（最终快照）

- `selfcheck-output.json`：**39/39 PASS**（F-01 20 项 + F-03 19 项；Node v24.13.0 / TypeScript 5.9.3）。
- `browser-output.json`：**24/24 PASS**（Node v24.13.0；Edge headless 1366×900；`info.strictTlsViolations = 0`；`pageErrors = 0`；`externalRequests = 0`；期望的 500 错误条测试产生 4 条 console error，无其他异常）。
- 运行日志：
  - `selfcheck-stderr.txt`：纯函数逐项 PASS/FAIL 行（39 行）。
  - `browser-stderr.log`：浏览器逐项 PASS/FAIL 行（24 项 PASS）。
  - `typecheck.stdout.log` / `lint.stdout.log` / `build.stdout.log`：最终快照 `npm run typecheck` / `npm run lint` / `npm run build` 输出。
  - `contract-verify.log`：合同 verify 命令（typecheck→lint→build 串联）完整输出，exit 0。
  - `changed-files.sha256`：本次改动的源码文件 SHA-256 与行数。

### 纯函数用例（`run-selfcheck.mjs`，39 项）
F-01（20 项）：
- F01-01 初始 `{cert:'a',key:'b'}` 只改 cert → patch 精确 `{tlsCertFile:'a2', tlsKeyFile:'b'}`、changedCount=1。
- F01-02 初始 `{cert:'a',key:'b'}` 只改 key → patch 精确 `{tlsCertFile:'a', tlsKeyFile:'b2'}`、changedCount=1。
- F01-03a 两者同时改 → `{tlsCertFile:'a2', tlsKeyFile:'b2'}`、changedCount=2。
- F01-03b 两者同时清空 → 显式 `{tlsCertFile:null, tlsKeyFile:null}`（两键存在、值为 null）、changedCount=2。
- F01-03c 初始 `{null,null}` 两者同时填写 → 两字段均写入字符串。
- F01-03d 初始 a/b 只清空 cert（key 仍非空）→ 成对错误落在缺失侧 `tlsCertFile`，patch 无任何 TLS 字段。
- F01-04a 初始 `{null,null}` 只填 cert → 成对错误落在缺失侧 `tlsKeyFile`，patch 无 TLS 字段、不请求。
- F01-04b 初始 `{null,null}` 只填 key → 成对错误落在缺失侧 `tlsCertFile`，patch 无 TLS 字段、不请求。
- F01-04c 初始 a/b 改 cert 且清空 key → 成对错误 `tlsKeyFile`，patch 无 TLS 字段（不得只发 cert）。
- F01-05a 只改 logLevel → patch 精确 `{logLevel:'debug'}`（非 TLS 最小 PATCH）。
- F01-05b 改 metricsIntervalSeconds 与 metricsEnabled → 仅这两个字段、类型 number/boolean。
- F01-05c 表单未修改 → patch `{}`、changedCount=0、无错误。
- F01-05d 初始 a/b 只改 logLevel → patch 精确 `{logLevel:'debug'}`（未变 TLS 不写入）。
- F01-05e TLS 仅首尾空白差异（trim 后等于初值）→ 不写 TLS 字段、changedCount=0。
- F01-06a/b 只改 cert 或 key 为 1025 字符 → 长度错误阻断、patch 无 TLS 字段。
- F01-07 同时改非 TLS 与只改 cert → patch 同时含非 TLS 字段与成对 TLS 字段。
- F01-08 初始 `{null,null}` 只改非 TLS 字段 → patch 不含 TLS 字段。
（覆盖验收 ①–⑤ 及成对/长度/trim/混合变更边界。）

F-03（19 项）：
- F03-KEYS 请求键按 instanceId（全部 vs A/B）区分；历史键同时区分 instanceId、metric、range。
- F03-S01..S10 快照：初始 loading；就绪 ready；切换实例挂起 → loading 且不暴露旧全部实例快照；切换后失败 → error 仅含当前键错误、不暴露旧快照；旧筛选错误在挂起期间被忽略；新筛选成功 → ready（同键错误仍归同筛选）；同键刷新失败 → ready 保留同筛选旧数据+错误；旧键错误不影响已就绪当前键；无键异常保守视为当前错误；全部→B 失败不返回旧全部数据/错误。
- F03-H01..H10 历史：初始 loading；就绪 ready；仅切换实例/仅切换指标/仅切换范围挂起 → loading、不暴露旧筛选历史；切换后失败 → error（当前键错误）；旧筛选错误+新筛选挂起 → loading 且 error=null；新筛选成功 ready；同键刷新失败 ready 保留同筛选旧历史+错误；响应自带 metric/range 与请求不一致 → 不展示；无键异常保守视为当前错误、其他键错误被忽略。

### 浏览器集成用例（`browser-selfcheck.mjs`，24 项）
- F02-01 配置首屏：`GET /api/config` 被挂起时首帧即显示「正在加载服务端配置…」Spinner，页面不出现「配置暂不可用」，表单未渲染。
- F02-02 释放后成功：loading 消失、表单 15 个控件显示、GET 值正确（TLS `certs/a.crt`/`certs/a.key`、adminPort 9443、logLevel info）。
- F02-03 首载失败（mock GET 500）：显示「配置加载失败」错误条（含可读服务端错误）+「重试加载」+「配置暂不可用，请点击上方「重试加载」。」引导，无表单、无加载态。
- F02-04 点击「重试加载」成功：错误条消失、表单出现且值正确。
- F01-I1 初始 `{cert:'certs/a.crt', key:'certs/a.key'}` 只改 cert→`certs/a2.crt`：真实点击保存 → PATCH 精确 `{tlsCertFile:'certs/a2.crt', tlsKeyFile:'certs/a.key'}`（严格成对 mock 服务端 200 接受，单字段 TLS 违规计数 0）。
- F01-I1b 成功后表单刷新为 a2.crt/a.key、出现「待重启生效」、Toast「配置已保存」、后端值更新。
- F01-I2 只改 key→`certs/b2.key`：PATCH 精确 `{tlsCertFile:'certs/a2.crt'(未变也携带), tlsKeyFile:'certs/b2.key'}`、服务端接受。
- F01-I3 只改 logLevel→debug：PATCH 精确 `{logLevel:'debug'}`（无 TLS 字段，非 TLS 最小 PATCH 保持）。
- F01-I4 同时清空 TLS：PATCH 显式 `{tlsCertFile:null, tlsKeyFile:null}`（两键存在、值为 null）、服务端接受且后端清为 null。
- F01-I5 初始 null,null 只填 cert：前端成对错误「同时填写或同时留空」阻断、无新 PATCH（仍 4 次）、输入保留、后端仍 null。
- F03-M0 初始全部实例：请求总数 128、历史请求总数/1h 图 12 点最新 120、快照/历史请求均无 instanceId。
- F03-M1a 切换实例 api-a 且快照请求被挂起：显示「正在加载指标快照…」；旧「全部实例」分区、128、历史图全部隐藏；头部「更新时间：— · 汇总周期：—」；无「指标已关闭」。
- F03-M1b 释放快照：显示 api-a 数据（请求总数 5、历史最新 37=12×3+1、12 点）；快照/历史请求带 instanceId=api-a；周期恢复 10 秒。
- F03-M2a 切换 api-b 且快照 500：错误条「指标快照加载失败」+当前错误+INTERNAL_ERROR+重试；不显示 api-a 旧数据/旧图；显示「指标快照暂不可用…」占位；头部 —；未为 api-b 发历史请求。
- F03-M2b 清除失败并重试成功：错误条消失、显示 api-b 数据（请求总数 9、历史最新 62=12×5+2）、11 分区恢复、周期 10 秒。
- F03-M3a 切换趋势指标 errors 且历史请求被挂起：旧请求总数历史图隐藏（aria-label 不再存在），趋势区显示「正在加载历史趋势…」；快照分区保持（请求总数 9）。
- F03-M3b 释放后显示 errors 历史图（12 点、最新 62），加载占位消失。
- F03-M4a 切换范围 24h 且历史 500：显示「历史趋势加载失败」+INTERNAL_ERROR+重试；旧 errors/1h 图不显示；显示「历史数据暂不可用，请点击上方「重试」。」；已按 B/errors/24h 发起请求。
- F03-M4b 重试成功：错误条消失、显示 errors/24h 图（24 点、最新 122=24×5+2）。
- F03-M5 挂起 api-b 的 sse.events/24h 请求后切换回全部实例：显示全部实例快照 128 与历史 sse.events/24h（最新 480）；稍后释放迟到的 api-b 旧历史响应被丢弃，当前图不变、无错误条。
- F03-M6a 同一筛选（全部实例）刷新失败：保留同筛选旧数据（请求总数 128、11 分区、SSE 图）+ 当前错误条（同筛选旧数据配错误提示）。
- F03-M6b 重试成功：错误条消失、同筛选数据保持。
- GLOBAL-01/02 无未捕获 pageerror、无外部请求。

## 四、最终验证（最终快照）

- `npm run typecheck` exit 0（`tsc --noEmit` 无诊断）
- `npm run lint` exit 0（`eslint . --max-warnings=0` 0 error / 0 warning）
- `npm run build` exit 0（Next.js 16.5.3 Turbopack；9 条路由全部 Static；Generating static pages 10/10）
- 合同 verify 串联命令 exit 0（`CONTRACT_VERIFY_EXIT=0`，见 `contract-verify.log`）
- 二次 verify exit 0：`out/index.html`、`out/config.html`、`out/metrics.html` 存在；out 65 文件 / 1,087,270 B；`_next/static` 28 文件；out 全量检索 `Liang12123` 命中 0。
- 范围：仅修改 4 个源码文件（`configModel.ts`、`ConfigForm.tsx`、`metricsModel.ts`、`metrics/page.tsx`）+ 新增本证据目录；未改 lib / globals.css / package* / FE-1 / FE-3 / docs 其他评审记录 / origin；`package.json`（673 B，mtime 2026-12-20 22:38:48）与 `package-lock.json`（219,808 B，mtime 22:36:45）未变，无新依赖。
- 浏览器运行后未发现残留进程；本目录脚本与输出为持久化证据，未加入生产构建。

## 五、备注

- 采用「键不匹配时隐藏旧数据并显示加载/错误态」策略（验收允许的三种策略之一），未采用「显式标注上次成功数据（原筛选）」策略；同键刷新失败仍显示同一筛选的旧数据+错误条（不冒充其他筛选）。
- 配置首载失败的 ErrorBanner 文案保持既有 `getErrorMessage`（可读服务端消息，未附错误码）；保存失败仍附错误码；F-02 仅修复 loading 恒 false，不改变失败重试语义。
- 纯函数 F-01 校验中，成对错误的字段落点是「缺失的一侧」（只填 cert 时错误在 `tlsKeyFile`，只填 key 时错误在 `tlsCertFile`），与 t32 已实现的 ConfigEditor 行为一致。