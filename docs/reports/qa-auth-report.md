# WP-QA-AUTH（t113）最终 RC 真实 E2E 执行报告 — 鉴权 / 封禁 / 配置 / 实例 / 安全 / Playwright UI

- 报告日期：2026-12-21（Asia/Shanghai）
- 执行：`qa-auth`（attempt 1：非 UI 四套件、r2 Playwright 全量首跑、r2 期间多轮校准）；`qa-auth2`（attempt 2：收尾校准、UI r3 全量复跑、UI 静态/元测试补跑、残留进程清理、覆盖与报告）。
- 任务：`t113` — WP-QA-AUTH（work），inScope：`tests/e2e/{auth,config,instances,ui,security}/**`、`tests/artifacts/**`、`docs/reports/qa-auth-report.md`、`tests/e2e/auth/QA_AUTH_COVERAGE.md`。
- 被测冻结 RC：release `httpx-server.exe` `c280bff6…`（9,878,528B）、`httpx-client.exe` `7a05a699…`（5,801,984B）、`web/out` 65 files / 1,087,962B（t111 aggregate `d6ca7513…`）。

## 0. 最终结论（置顶，如实）

> **旧冻结 RC 未全部通过：存在 5 个真实产品缺陷（D01–D05），其中 3 个影响 P0 需求（R-113、R-117、R-120、R-97；D01 另及 P1 R-116，D04 及 R-114，D05 及 R-90，UI 侧 D01 及 R-132）；不得宣称“全通过”或最终验收通过。**
> QA 交付物（真实执行结果、证据、QA 自有测试校准、覆盖刷新、缺陷清单、清理/origin 核验）已完成，供 PM/TSE 汇总并安排新 RC 重建后的复测。缺陷修复由 PM 另建/并行任务承担（t119/t121/t128 等），不在本任务改生产代码。

| 测试层面 | run-id / 证据 | 执行数 | PASS | FAIL | SKIP | 归因 |
|---|---|---:|---:|---:|---:|---|
| 非 UI · auth（含 `--run-ban-long` 2 个真实 60s 用例） | `qa-auth-final-20261221-r2-auth` | 89 | 81 | 8 | 0 | 8 FAIL = D01(4)、D02(1)、D03(1)、D04(2) |
| 非 UI · config | `qa-auth-final-20261221-r2-config-retry` | 29 | 28 | 1 | 0 | 1 FAIL = D05 |
| 非 UI · instances | `qa-auth-final-20261221-r2-instances` | 18 | 18 | 0 | 0 | — |
| 非 UI · security | `qa-auth-final-20261221-r2-security` | 8 | 8 | 0 | 0 | — |
| **非 UI 小计** | `tests/artifacts/qa-auth-final-20261221-r2/` | **144** | **135** | **9** | **0** | 9 FAIL 全部为真实产品缺陷，无测试/环境残留失败 |
| Playwright UI · r3 **最终全量**（校准后） | `qa-auth-final-20261221-r3/playwright-results.json` | 41 | 40 | 1 | 0 | 1 FAIL = D01（`logs.spec.ts` TC-J08） |
| Playwright UI · r2 全量首跑（历史，被 r3 取代） | `qa-auth-final-20261221-r2/playwright-results.json` | 41 | 38 | 3 | 0 | 1 FAIL = D01；另 2 FAIL = QA 自有测试时序/口径（非产品缺陷，已校准，r3 通过） |
| Python UI 静态（TC-J01/J12/清单） | `qa-auth-final-20261221-r3-ui-rerun2` | 6 | 6 | 0 | 0 | 首跑 4/6、重跑 5/6 均为 t13 旧期望与最终契约不符，已校准（见 §6） |
| 元测试（覆盖映射/规格清单） | `qa-auth-final-20261221-r3-meta` | 2 | 2 | 0 | 0 | 62 主责 TC 全部有落点 |
| **合并 TC（62 个主责 TC）** | `r3/analysis/tc-matrix.md` | 62 TC | 54 | 8 | — | FAIL TC：TC-F05、TC-H01、TC-H02、TC-H03、TC-H04、TC-I03、TC-I05、TC-J08 |
| **合并需求（结果中出现的 78 个 R）** | `r3/analysis/r-matrix.md` | 78 R | 69 | 9 | — | FAIL R：R-90、R-97、R-113、R-114、R-116、R-117、R-120、R-122、R-132 |

**非 UI**：50 个 TC 中有 43 个全部通过、7 个含失败；P0 标签用例 88 个中 84 通过、4 个失败（均为 D01/D02/D03）；60 个出现的 R 中 52 个全部通过、8 个含失败。
**UI**：12 个 spec 中 11 个 100% 通过；唯一失败 `logs.spec.ts` TC-J08 是 D01 的登录失败 warn 行缺失；其余登录/封禁提示、会话/退出、总览、实例表单/启停/删除/令牌、配置热字段/重启生效、指标（含 SSE、实例筛选、关闭/恢复）、日志页其余用例、审计、封禁记录、a11y、robustness、深链刷新、同源/无外链/无敏感存储全部通过。**未发现 D01 之外的新 UI/产品缺陷。**

缺陷一览（详情见 §4）：**D01 高**（日志子系统；P0 R-113/R-117、P1 R-116、UI R-132）；**D02 中高**（PATCH tunnelToken 审计；P0 R-120/R-97）；**D03 中**（start 失败审计缺可读 reason；P0 R-120/R-97）；**D04 中**（logs/audit `from/to` 非闭区间；P1 R-122/R-114）；**D05 中**（`metricsIntervalSeconds` 热变更 >2s；P1 R-90）。D01/D02 已由 PM 确认为真实缺陷并建 t119；D03/D04/D05 经 PM 核对后建 t128。截至本报告完成时（2026-12-21 20:05 +08:00，任务板只读核对）：t119 completed（仅 debug 修复）、t120 failed（SE 评审发现 F-120-01/F-120-02）、t121 in_progress（backend-control2）、t128 pending；**冻结 RC 未包含任何修复**（server/client 哈希全程未变）。

---

## 1. 最终 RC、环境与 run-id

### 1.1 RC 核验（运行前 19:52:42、运行后 20:06:35 两次一致；证据 `r2/analysis/env-rc-before.txt` 与 `r3/analysis/final-verification.txt`）

| 产物 | 大小 | mtime (+08:00) | SHA-256 | 判定 |
|---|---:|---|---|---|
| `target/release/httpx-server.exe` | 9,878,528 B | 2026-12-21 15:09:25 | `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa` | 与冻结 RC 一致 |
| `target/release/httpx-client.exe` | 5,801,984 B | 2026-12-21 13:10:34 | `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b` | 与冻结 RC 一致 |
| `web/out` | 65 files / 1,087,962 B | — | 逐文件 SHA-256 清单 `r3/analysis/web-out-files.sha256`；本报告自有聚合（`rel\t size\t sha256` 行排序后 SHA-256）`5558f213b995cb79a2d808e947aee8b7dd55106ec0c22f593e1ddf62e5c2f809` | 文件数/总字节与 t111 冻结一致；各路由 HTML 字节数与 TSE 记录一致（index 9,342 / login 9,122 / instances 10,102 / config 9,848 / metrics 10,098 / logs 9,844 / audit 9,846 / bans 9,844 / 404 8,607）；t111 aggregate `d6ca7513…` 使用不同清单算法，本报告不重算该值，仅以逐文件清单与本方聚合定位（t111/t112/qa-proxy 亦记录“算法不同”） |
| `Cargo.lock` | 56,651 B / 239 包 | 11:44:34 | `533503b79db490697f12211d914b6068dc70e810a00a911782817bda65595322` | 未变（两次一致） |
| 根 `Cargo.toml` | 4,214 B | 13:03:35 | `e9e5cf776733c48e9185246a0629d73974eb11fe99b38fa52f7bbe57ef0305a1` | 未变 |
| `web/package-lock.json` | 219,808 B | 12-20 22:36:45 | `1f29a880caa47c92b3f041e8eefc05b7172300ff50e43f00ac2566240c51911d` | 未变 |
| `tests/e2e/ui/playwright/package-lock.json` | 2,907 B | 12-20 23:21:15 | `e2c2a8fe4bc75066328b04282303294effd50565125c75dcb78753fdaef94687` | `npm ci` 前后一致（未改依赖版本） |
| `origin/` | — | — | HEAD `d64ae14ab4fcba4422797012d37c149a50881614` | 前后 `git status --porcelain` 0 行、`git diff --stat` 空 = CLEAN |

### 1.2 环境

| 项 | 值 |
|---|---|
| OS | Microsoft Windows 11 家庭版 中文版，10.0.26200，x64；主机 LJC-HP |
| Python | 3.13.15 |
| Node / npm | v24.13.0 / 11.6.2 |
| 浏览器 | 系统 Microsoft Edge 159.0.4402.72（Playwright `channel=msedge`；未下载/使用 Chromium） |
| Playwright / TS | `@playwright/test` 1.66.1、`typescript` 5.9.3、`@types/node` 24.19.5（`npm ci` 从锁文件安装 6 包，0 vulnerabilities） |
| git | 2.55.0.windows.3 |
| Playwright 配置 | `workers: 1`、`retries: 0`、`forbidOnly: true`、用例超时 120s、`expect` 8s、`actionTimeout` 10s、`navigationTimeout` 20s、viewport 1366×768、`locale zh-CN`、`ignoreHTTPSErrors`、失败保留 trace + screenshot、video off |
| 非 UI 夹具 | 真实 release `httpx-server`/`httpx-client` + 真实目标（Python HTTPS 目标 / MockTarget）；每用例独立 dataDir + 动态端口；来源 IP 固定 127.0.0.1、管理核对会话走 ::1 |

### 1.3 run-id 与证据目录（均在 `tests/artifacts/` 下）

| 证据目录 / run-id | 内容 | 最终结果文件 |
|---|---|---|
| `qa-auth-final-20261221-r2/`（`HTTPX_ARTIFACTS_DIR` 指向该目录） | 非 UI 4 套件最终运行（auth / config-retry / instances / security）+ r2 Playwright 最终全量首跑 + 独立 `test_*` 用例证据目录、`ui-data/`、`ui-logs/`、`ui/` | `auth-runner-results.json`、`config-runner-results.json`、`instances-runner-results.json`、`security-runner-results.json`、`playwright-results.json`、`*-runner.log`、`ui-failures-r2-final/`（含 SHA256SUMS） |
| `qa-auth-final-20261221-r3/` | attempt 2 校准后的前置（npm ci/typecheck）、定向复跑、r3 Playwright 最终全量、UI 静态 Python（含首跑失败与校准重跑）、元测试、证据清单与分析脚本 | `quick-config-metrics.json`、`playwright-results.json`、`playwright-runner.log`、`playwright-exitcode.txt`、`ui-runner-results.json`、`ui-rerun-runner-results.json`、`ui-rerun2-runner-results.json`、`meta-runner-results.json`、`ui-failures-r3-final/`、`analysis/` |
| run-id：`qa-auth-final-20261221-r2-auth` / `-r2-config-retry` / `-r2-instances` / `-r2-security` | 非 UI 各套件 | 同上 |
| run-id：`qa-auth-final-20261221-r3-quick` / `-r3` / `-r3-ui` / `-r3-ui-rerun` / `-r3-ui-rerun2` / `-r3-meta` | 定向 config+metrics / 全量 UI / UI 静态首跑 / 第一次重跑 / 第二次重跑 / 元测试 | 同上 |
| 历史（非最终，仅过程/调查）：`qa-auth-20261221-1700/`、`qa-auth-final-20261221/` | 首轮失败与校准日志 `ui-full-1.log`、`ui-retry-1..5.log`、`calib-*.log`、`investigation/inv1-out.txt`、`inv2-out.txt`、`inv6-out.txt` 等 | 仅作校准/缺陷调查引用，**不作为最终结果** |

---

## 2. 非 UI 套件结果（最终：`qa-auth-final-20261221-r2`）

### 2.1 命令、退出码与计数

runner 不把 argv 写入日志；以下为按 `runner-results.json` 的 runId/路径还原的等价调用（attempt 1 实际执行；重放请使用新 `--run-id`/新证据目录，避免覆盖本证据）：

```powershell
cd D:\proxy\new
$env:HTTPX_ARTIFACTS_DIR = 'D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2'
python tests\common\runner.py --start-dir tests\e2e\auth      --run-id qa-auth-final-20261221-r2-auth         --run-ban-long --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\auth-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\config    --run-id qa-auth-final-20261221-r2-config-retry  --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\config-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\instances --run-id qa-auth-final-20261221-r2-instances     --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\instances-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\security  --run-id qa-auth-final-20261221-r2-security      --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\security-runner-results.json
```

runner 退出码约定：`0 if result.wasSuccessful() else 1`（`tests/common/runner.py:230`）。

| 套件 | run-id | 开始–结束 (+08:00) | 耗时 | 总数 | PASS | FAIL | SKIP | `runBanLong` | exit code | 结果文件 |
|---|---|---|---:|---:|---:|---:|---:|---|---:|---|
| auth | `qa-auth-final-20261221-r2-auth` | 18:45:59–18:56:13 | 614.6s | 89 | 81 | 8 | 0 | true | 1 | `auth-runner-results.json` |
| instances | `qa-auth-final-20261221-r2-instances` | 19:01:38–19:03:51 | 132.86s | 18 | 18 | 0 | 0 | false | 0 | `instances-runner-results.json` |
| security | `qa-auth-final-20261221-r2-security` | 19:03:52–19:04:41 | 49.23s | 8 | 8 | 0 | 0 | false | 0 | `security-runner-results.json` |
| config | `qa-auth-final-20261221-r2-config-retry` | 19:05:09–19:08:18 | 188.91s | 29 | 28 | 1 | 0 | false | 1 | `config-runner-results.json` |
| **合计** | — | — | — | **144** | **135** | **9** | **0** | — | — | 4 份结果 + 4 份日志（`*-runner.log`） |

- `notices` 均为空、`excluded` 均为空、`selectedTags/excludedTags` 为空（全量、无标签裁剪）；**0 个 SKIP**。
- 两个真实 60s 等待用例在 `--run-ban-long` 下**实际执行并 PASS**：`test_real_60s_lock_expires_and_allows_login` 68.73s、`test_ban_survives_restart_and_unlocks_at_locked_until` 65.03s（auth 最慢两例）。其余封顶/600s/永久边界、外部热加载、并发原子性等状态机用例全部通过。
- 真实进程/客户端覆盖通过：登录/会话/CSRF/退出/封禁持久化/重启/并发/审计/日志热级别/数据目录；配置 15 可写+4 只读/校验/热生效/pendingRestart/重启/持久化/白名单/压缩级别；实例 CRUD/端口冲突/启停/令牌轮换/运行中热字段/自动恢复；管理面 TLS-only、安全头、无 CORS、1MiB 413、秘密扫描、审计写失败 500 无 Cookie 等。

### 2.2 9 个失败（全部归因于真实产品缺陷；无未解释失败）

| # | 套件 | 用例（`id` 末段） | TC | R | 失败断言/现象（摘自 `runner-results.json`） | 缺陷 |
|---:|---|---|---|---|---|---|
| 1 | auth | `test_logs.TCH01LogPersistenceTest.test_startup_logs_fields_file_and_order_after_fresh_start` | TC-H01 | R-113 | `'httpx_server::bootstrap' not found in ('auth','config','instance','tunnel','proxy','access','client','metrics','storage','admin','audit','startup') : unknown log module 'httpx_server::bootstrap'` | **D01** |
| 2 | auth | `test_logs.TCH01LogPersistenceTest.test_failed_login_produces_auth_log_with_source_ip` | TC-H01 | R-113 | `timed out after 3.5s waiting for auth-module log entry with source IP/failure semantics for a failed login; last='None'` | **D01** |
| 3 | auth | `test_logs.TCH03LogLevelHotTest.test_debug_log_level_emits_debug_entries` | TC-H03 | R-116 | `timed out after 3.5s waiting for debug-level entries after logLevel=debug and normal management activity; last='None'` | **D01** |
| 4 | auth | `test_logs.TCH04KeyEventsTest.test_key_events_and_access_log_are_recorded` | TC-H04 | R-117 | `timed out after 4.5s waiting for access logs for /ok and /echo; last='None'`（访问日志结构化字段未落入 `/api/logs`） | **D01** |
| 5 | auth | `test_audit.TCI03ConfigInstanceAuditTest.test_patch_token_emits_update_and_rotate_audits_without_plaintext` | TC-I03 | R-120/R-97 | `0 != 1 : PATCH token must emit one instance.token.rotate`；实际仅 1 条 `instance.update`，detail `{'changedFields':['tunnelToken'],'tunnelToken':'***'}` | **D02** |
| 6 | auth | `test_audit.TCI03ConfigInstanceAuditTest.test_failed_start_is_audited_with_error_code_and_success_after_release` | TC-I03 | R-120/R-97 | `failure detail must include a readable reason: {'errorCode': 'PORT_IN_USE', 'field': 'tunnelPort', 'name': 'audit-fail-start'}`（无 reason） | **D03** |
| 7 | auth | `test_audit.TCI05AuditQueryTest.test_pagination_filters_validation_and_default_limit` | TC-I05 | R-122 | `115 not found in [] : from/to are closed intervals: [ts, ts] must include the audit event whose ts equals the bound` | **D04** |
| 8 | auth | `test_logs.TCH02LogQueryTest.test_pagination_and_filters` | TC-H02 | R-114 | `[] is not true : closed interval [ts, ts] must include entries with that exact timestamp` | **D04** |
| 9 | config | `test_config_hot.TCF05HotFieldsTest.test_metrics_interval_hot_and_enabled_disable_resume` | TC-F05 | R-90 | `False is not true : changing metricsIntervalSeconds again must update intervalSeconds within ≤2s`（测试轮询窗口 3.0s 内 `snapshot.intervalSeconds` 未变为 3；前轮观测约 3.07s 才生效） | **D05** |

非 UI 汇总：distinct TC 52 个标签（50 个 `TC-*` + `QA-COVERAGE` + `SEC-ADMIN`）；含失败的 7 个 TC = TC-H01、TC-H02、TC-H03、TC-H04、TC-I03、TC-I05、TC-F05。P0 标签用例 88 个：84 PASS / 4 FAIL（#1、#2、#5、#6）。60 个出现于结果的 R 中 52 个全部通过；含失败的 8 个 R = R-113、R-114、R-116、R-117、R-120、R-122、R-90、R-97。

---

## 3. Playwright UI 结果（真实 Edge 浏览器 + 真实 release server/client + `web/out`）

### 3.1 前置命令（attempt 2 在 r3 证据目录重跑并留痕）

```powershell
cd D:\proxy\new\tests\e2e\ui\playwright
npm ci            # exit 0；added 6 packages, audited 7 packages, found 0 vulnerabilities；package-lock 前后 e2c2a8fe… 未变
npm run typecheck # tsc --noEmit；exit 0
```

日志：`r3/npm-ci.log`、`r3/typecheck.log`、`r3/npm-ci-typecheck-summary.txt`。`typecheck` 于 19:56:31 在 attempt 2 两处 spec 校准之后执行（exit 0），随后才跑定向与全量。Playwright 项目文件未改：`package.json` `c9fcd381…`、`package-lock.json` `e2c2a8fe…`、`playwright.config.ts` `c11409d9…`（mtime 仍为 12-20）。

### 3.2 r3 最终全量运行（校准后，取代 r2 全量作为 UI 最终结果）

```powershell
cd D:\proxy\new\tests\e2e\ui\playwright
$env:HTTPX_RUN_ID='qa-auth-final-20261221-r3'; $env:HTTPX_ARTIFACTS_DIR='D:\proxy\new\tests\artifacts'
$env:PLAYWRIGHT_JSON_OUTPUT='D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r3\playwright-results.json'
npx playwright test
```

| 项 | 值 |
|---|---|
| run-id / 证据 | `qa-auth-final-20261221-r3`；`r3/playwright-results.json`（62,267B，Playwright JSON）、`r3/playwright-runner.log`、`r3/playwright-exitcode.txt`、`r3/ui-logs/`、`r3/ui-data/`、`r3/ui/` |
| 开始–结束 (+08:00) | 19:57:57.03 → 20:05:47.81（命令墙钟 470.8s）；JSON `stats.startTime = 2026-12-21T11:57:59.768Z`、`duration = 467,961.3 ms` |
| 退出码 | **1**（有 1 个失败） |
| 统计 | `expected: 40`、`unexpected: 1`、`skipped: 0`、`flaky: 0`、`errors: []`；总 41 用例 / 1 worker / 12 specs，无重试 |
| 唯一失败 | `specs/logs.spec.ts:81` TC-J08「触发登录失败后刷新出现含来源 IP 与失败语义的 warn 行且不含口令；level=error 只含 error 或空态；新日志自动刷新 ≤5s 可见」→ `Error: timed out after 10000ms waiting for failed-login warn row visible` = **D01 产品缺陷**（失败登录未写入 `/api/logs`） |
| 失败证据 | `r3/ui-failures-r3-final/logs-TC-J08…/error-context.md`（17,286B `214ff56e…`）、`test-failed-1.png`（116,844B `281480ba…`）、`trace.zip`（4,140,990B `5b93a56c…`）；清单 `r3/ui-failures-r3-final/SHA256SUMS.txt`、`.last-run.json` |

**12 specs × 结果对照（r2 全量首跑 vs r3 全量最终）**

| spec 文件 | 用例数 | 覆盖 TC（文件头/describe 标注） | r2 全量（19:10:08–19:23:42） | r3 全量最终 | 备注 |
|---|---:|---|---|---|---|
| `a11y.spec.ts` | 3 | TC-J11 | 3P/0F | 3P/0F | 登录可访问名称/Tab/回车；配置表单可访问名称/空格切换/下拉；1366×768、1440×900 无横向溢出 |
| `audit.spec.ts` | 3 | TC-J09 | 3P/0F | 3P/0F | 5 类事件与 API 一致、筛选/脱敏/加载更多不重复 |
| `bans.spec.ts` | 3 | TC-J10 | 3P/0F | 3P/0F | 空态、失败 1 次/触发 1 分钟封禁两行、外部永久/到期/删除热加载 |
| `config.spec.ts` | 3 | TC-F04, TC-F05, TC-F06 | 2P/**1F** | **3P/0F** | r2 失败=adminPort 重启字段（QA `configControl` 无等待竞态）；已校准，r3 全量通过 |
| `instances.spec.ts` | 6 | TC-F03, TC-F08, TC-J05, TC-J06 | 6P/0F | 6P/0F | 列表/15 字段表单/白名单规范化、字段级错误、运行中结构字段、改隧道端口、在线客户端数、令牌面板（复制/降级/轮换→旧客户端 exit 2、新令牌 connectedClients=1、审计不泄露） |
| `login.spec.ts` | 4 | TC-A05, TC-B03, TC-J02 | 4P/0F | 4P/0F | 未登录显示登录页/无默认口令、空输入拦截、4 次剩余 4→1 + 第 5 次 1 分钟封禁提示 + 锁内正确口令仍拒绝、成功登录刷新保持/document.cookie 不可读/无敏感存储 |
| `logs.spec.ts` | 4 | TC-J08 | 3P/**1F** | 3P/**1F** | 两轮均为同一例失败：登录失败 warn 行缺失 = **D01**；其余启动日志/列/顺序、搜索/筛选/加载更多、自动刷新 ≤5s 通过 |
| `metrics.spec.ts` | 3 | TC-J07 | 2P/**1F** | **3P/0F** | r2 失败=路径 TOP 断言过严/时序（`ips[]/paths[]` 按周期重置，见 §6）；已校准，r3 全量通过（含实例筛选/关闭/恢复/历史趋势） |
| `overview.spec.ts` | 3 | TC-C14, TC-J04 | 3P/0F | 3P/0F | 空态 0/0/0、真实流量与 API 一致、行内启停、强杀客户端在线数回落、端口占用错误、≤5s 自动刷新 |
| `robustness.spec.ts` | 5 | TC-J11 | 5P/0F | 5P/0F | 逐页同源无外链/无硬编码主机端口；localStorage/sessionStorage/IndexedDB/URL/console 无秘密；清 Cookie 自动跳登录；`route.fulfill(500)`、`route.abort` 故障注入显示中文错误并可恢复 |
| `session.spec.ts` | 3 | TC-J03, TC-J11 | 3P/0F | 3P/0F | 7 个管理页导航/当前项高亮/显示 admin/退出；logout 带 CSRF→旧 Cookie 401/后退不显示数据；sessionTtlSeconds=10 过期自动跳登录并重登恢复 |
| `static.spec.ts` | 1 | TC-A05, TC-J01 | 1P/0F | 1P/0F | 未登录可达登录页并登录；七页面资源全部同源、无外网/失败请求、样式脚本生效 |
| **合计** | **41** | — | **38P/3F**（812.55s） | **40P/1F**（467.96s） | r3：11/12 spec 全过；唯一失败为 D01 |

### 3.3 r2 全量首跑（历史，`qa-auth-final-20261221-r2/playwright-results.json`）及 3 个失败

- 命令同 3.2，仅 `HTTPX_RUN_ID='qa-auth-final-20261221-r2'`、`PLAYWRIGHT_JSON_OUTPUT=...\qa-auth-final-20261221-r2\playwright-results.json`（attempt 1 执行；exit code 未单独落盘，日志明确 `3 failed / 38 passed (13.5m)`）。`stats.startTime=2026-12-21T11:10:08.552Z`（19:10:08 +08:00）、`duration=812,551.7 ms`、`expected 38 / unexpected 3 / skipped 0 / flaky 0`。
- 3 个失败及归因（均保留原始失败证据 `r2/ui-failures-r2-final/`，其 SHA256SUMS 记录了 `.last-run.json`、3×`error-context.md`、3×`test-failed-1.png`、3×`trace.zip`）：
  1. `config.spec.ts:182` TC-F04 重启生效字段 — `Error: no editable control found for config field adminPort`（`config.spec.ts:54/212`）。失败时页面快照显示管理台已渲染、`spinbutton "管理入口端口"` 值为新端口、TLS 两字段已保存并显示「待重启生效」；系 QA 辅助函数 `configControl()` 在 `page.reload()` 后立即采样 `count()`，客户端组件尚未挂载完成 → **QA 自有测试时序竞态，非产品缺陷**。证据：`r2/ui-failures-r2-final/config-TC-F04…/error-context.md`、`test-failed-1.png`、`trace.zip`。
  2. `logs.spec.ts:81` TC-J08 — `Error: timed out after 10000ms waiting for failed-login warn row visible` → **D01 产品缺陷**（登录失败无 auth 日志）。证据：`r2/ui-failures-r2-final/logs-TC-J08…/`。
  3. `metrics.spec.ts:49` TC-J07 — `Error: timed out after 10000ms waiting for metrics page reflects aggregated traffic`（`metrics.spec.ts:95`）。失败快照：页面「请求总数 5」、IP TOP 出现 `127.0.0.1`、路径 TOP 仅 `/json`（1 次）并标注「沿用上一周期数据」；按 `api-contract` §4.11 / R-105，`ips[]/paths[]` **按汇总周期重置**、无新数据时沿用最近非空周期，故上一周期的 `/a /b /ok /sse` 可以合法地不在当前路径 TOP；QA 断言要求 `/a|/b|/ok|/sse` 必在页面 → **QA 自有断言过严/时序依赖，非产品缺陷**。证据：`r2/ui-failures-r2-final/metrics-TC-J07…/`。
- 过程记录（仅参考，不作最终结果）：attempt 1 首轮 `ui-full-1.log` 为 27/41 passed，随后按最终 DOM/契约多轮校准并逐 spec 重跑（`ui-retry-1..5.log`），至 r2 全量前仅 `logs.spec` 1 例（D01）持续失败；r2 最终全量复跑暴露上述 2 个时序问题（38/41），attempt 2 校准后 r3 全量 40/41（仅 D01）。

### 3.4 校准后定向复跑（r3）

```powershell
cd D:\proxy\new\tests\e2e\ui\playwright
$env:HTTPX_RUN_ID='qa-auth-final-20261221-r3-quick'; $env:PLAYWRIGHT_JSON_OUTPUT='...\qa-auth-final-20261221-r3\quick-config-metrics.json'
npx playwright test specs/config.spec.ts specs/metrics.spec.ts --output ...\qa-auth-final-20261221-r3\quick-config-metrics-test-results
```

结果：**6 passed (1.0m)**，exit 0，墙钟 63.9s（`r3/quick-config-metrics.json`、`quick-config-metrics.log`、`quick-config-metrics-exitcode.txt`）。config 3 例（9.1s / 9.2s / 7.8s）与 metrics 3 例（4.1s / 16.8s / 11.2s）全部通过；随后 r3 全量再次通过（config 3/3、metrics 3/3）。

---

## 4. 产品缺陷清单（D01–D05，全部在冻结 RC 上实测复现；QA 未修复生产代码）

> 严重度：D01「高」、D02「中高」为向 PM 中期汇报时的级别（PM 已确认是真实产品缺陷）；D03/D04/D05 为 QA 评估的「中」（PM 已核对契约并确认为真实产品缺陷并建 t128，未另行指定级别）。当前修复状态按 2026-12-21 20:05 +08:00 任务板只读核对，仅作说明，不是本任务的修复/复验结论。

### D01｜产品缺陷｜高｜日志子系统不符契约（P0 R-113、R-117；P1 R-116；UI P0 R-132；api-contract §4.9 / config §7.1）

- **实际 vs 期望**（3 点）：
  1. `/api/logs` 与 `<dataDir>/logs/server.log` 的 `module` 不是契约固定集合：启动日志为 `httpx_server::bootstrap`（无 `startup`）；访问日志为 `proxy`（无 `access`）。
  2. 访问日志条目丢失结构化字段：API/文件只有 `message:"proxy access"` + `instanceId`；同一事件在 stdout 有 `method=GET path=/ok status=200 duration_ms=… bytes=… client_ip=…`，但 log writer/projection 未落入 message/字段 → 无法满足 R-117「方法名与路径、状态码、响应字节」与日志页展示。
  3. 认证类事件日志完全缺失：成功登录、失败登录（401/429/封禁）、锁内被拒、登出在 `/api/logs` 均无任何条目；PATCH `logLevel=debug` 后正常管理/代理活动也无 `level=="debug"` 条目（R-116 的 debug 可查不满足）。logLevel 热生效本身正常（warn 下新 proxy access info 被抑制、回 info 恢复）。
- **失败用例（5）**：TCH01 `test_startup_logs_fields_file_and_order_after_fresh_start`、TCH01 `test_failed_login_produces_auth_log_with_source_ip`、TCH03 `test_debug_log_level_emits_debug_entries`、TCH04 `test_key_events_and_access_log_are_recorded`（4 个非 UI）；Playwright `logs.spec.ts:81` TC-J08（1 个 UI）。
- **证据**：`r2/auth-runner-results.json`（上述 4 条完整 traceback）；对应 `r2/test_startup_logs_fields_file_and_order_after_fresh_start/`、`r2/test_failed_login_produces_auth_log_with_source_ip/`、`r2/test_debug_log_level_emits_debug_entries/`、`r2/test_key_events_and_access_log_are_recorded/`（server stdout/stderr、dataDir 日志）；`artifacts/qa-auth-20261221-1700/investigation/inv2-out.txt`、`inv6-out.txt`（API 与 stdout 对照）；`r3/ui-failures-r3-final/logs-TC-J08…/`（error-context、截图、trace；r2 同类证据保留于 `r2/ui-failures-r2-final/logs-…/`）。
- **影响**：P0 R-113、R-117；P1 R-116；P0 R-132（日志页）。TC-H01、TC-H03、TC-H04、TC-J08 失败。
- **PM 处置/状态**：t119（backend-control）修复 D01/D02（debug 目标）；SE t120 评审确认 D02 closed、D01 主体通过但新增 F-120-01（stdout 未采用规范模块/access 格式）与 F-120-02（实例失败日志缺 errorCode/field/reason）；t121（backend-control2）in_progress；**不在冻结 RC，未复测**。

### D02｜产品缺陷｜中高｜PATCH `/api/instances/{id}` 修改 tunnelToken 的审计不合约（P0 R-120、R-97；api-contract §4.10）

- **实际**：仅产生 1 条 `instance.update`，`detail = {"changedFields":["tunnelToken"],"tunnelToken":"***"}`；**期望**：detail 中 `tunnelToken` 仅记 `"changed"`，且 PATCH 改令牌另记 `instance.token.rotate`，detail `{"rotated":true}`。
- **失败用例（1）**：TCI03 `test_patch_token_emits_update_and_rotate_audits_without_plaintext`（`0 != 1 : PATCH token must emit one instance.token.rotate`，实际事件见 §2.2 #5）。
- **证据**：`r2/auth-runner-results.json`；`r2/test_patch_token_emits_update_and_rotate_audits_without_plaintext/`（审计文件/日志）；`artifacts/qa-auth-20261221-1700/investigation/inv1-out.txt`、`investigate1.log`。
- **影响**：P0 R-120/R-97（TC-I03 失败）。
- **状态**：PM 确认；t119 已修，SE t120 判定 D02 closed；**不在冻结 RC，未复测**。

### D03｜产品缺陷｜中｜实例 start 失败审计 detail 缺可读 reason（P0 R-120、R-97）

- **实际**：失败审计 detail = `{"errorCode":"PORT_IN_USE","field":"tunnelPort","name":"audit-fail-start"}`，无可读 `reason`；**期望**：失败 detail 含可读原因（额外于 errorCode/field）。
- **失败用例（1）**：TCI03 `test_failed_start_is_audited_with_error_code_and_success_after_release`。
- **证据**：`r2/auth-runner-results.json`；`r2/test_failed_start_is_audited_with_error_code_and_success_after_release/`（审计/服务日志）；随后成功释放端口并 start 成功的断言在失败点之后未执行。
- **影响**：P0 R-120/R-97。
- **状态**：PM 确认为真实缺陷并建 t128（排在 t121/t124 后）；t128 pending；**不在冻结 RC**。

### D04｜产品缺陷｜中｜`/api/audit` 与 `/api/logs` 的 `from/to` 不是闭区间（P1 R-122、R-114）

- **实际**：`from=to=<某事件 ts>` 时返回空（该 ts 的事件被排除）；**期望**：闭区间 `[from, to]` 必须包含 ts 恰等于边界的条目。
- **失败用例（2）**：TCI05 `test_pagination_filters_validation_and_default_limit`（audit：`115 not found in []`）；TCH02 `test_pagination_and_filters`（logs：`[] is not true`）。
- **证据**：`r2/auth-runner-results.json`；`r2/test_pagination_filters_validation_and_default_limit/`、`r2/test_pagination_and_filters/`。
- **影响**：P1 R-122/R-114（TC-I05、TC-H02 失败）。
- **状态**：PM 确认；t128 pending；**不在冻结 RC**。

### D05｜产品缺陷｜中｜`metricsIntervalSeconds` 热变更为较大值生效 >2s（P1 R-90）

- **实际**：PATCH `metricsIntervalSeconds` 1→3 后，在测试 3.0s 轮询窗口内 `GET /api/metrics/snapshot.intervalSeconds` 一直未变为 3（前轮观测约 3.07s 才反映）；**期望**：热生效 ≤2s（与 `1` / `metricsEnabled` 切换等已通过的 ≤2s 行为同一契约）。
- **失败用例（1）**：TCF05 `test_metrics_interval_hot_and_enabled_disable_resume`（`changing metricsIntervalSeconds again must update intervalSeconds within ≤2s`；测试 `test_config_hot.py:137-141`：PATCH 3，polls timeout 3.0s）。
- **证据**：`r2/config-runner-results.json`；`r2/test_metrics_interval_hot_and_enabled_disable_resume/`；`r2/config-runner.log`。
- **影响**：P1 R-90（TC-F05 失败；同 TC 其余 3 个 Python 用例与 Playwright config TC-F05 3 例均通过）。
- **状态**：PM 确认；t128 pending；**不在冻结 RC**。

---

## 5. 按 TC 与 R/AC 的结果矩阵（合并 r2 非 UI + r3 UI/静态/元）

**合并口径**：主责 TC 清单来自刷新后的 `qa-auth-coverage.json`（`qa-auth-coverage.json` 由 `test_every_assigned_tc_maps_to_a_non_empty_test_class` 重新生成于 `r3/qa-auth-final-20261221-r3-meta/.../qa-auth-coverage.json`；62 个主责 TC、4 个协作用例 TC-A05/TC-A06/TC-C15/TC-K07、57 个测试类、150 个 Python 方法）。执行结果合并：r2 非 UI 四套件（144）+ r3 UI 静态 Python（6，取校准后 `ui-rerun2`）+ r3 元测试（2）+ r3 Playwright 最终全量（41）。Playwright 结果按 spec 文件声明的 TC 做 **spec 级**归并（与覆盖映射同口径；一个 spec 覆盖多个 TC 时其通过/失败计入各 TC，例如 `instances.spec.ts` 6 例计入 TC-J05/J06/F03/F08；非逐断言 AC oracle）。r2 Playwright 38/41 已被 r3 40/41 取代，不并入。

- **62 个主责 TC：54 PASS / 8 FAIL**（TC-F05、TC-H01、TC-H02、TC-H03、TC-H04、TC-I03、TC-I05、TC-J08）。其余 54 个主责 TC 全部通过。
- **额外执行的非主责/标签**：QA-COVERAGE（元测试）、UI-INVENTORY（规格清单）、SEC-ADMIN（管理面安全，6 例）、TC-C15（协作用例，1 例）、TC-K07（协作秘密扫描，2 例）均 PASS。
- **78 个 R（本批用例声明/Playwright spec 引用的并集）：69 PASS / 9 FAIL** = R-90（3P/1F）、R-97（1P/2F）、R-113（4P/2F）、R-114（0P/1F）、R-116（1P/1F）、R-117（0P/1F）、R-120（1P/2F）、R-122（0P/1F）、R-132（3P/1F）。其余 69 个 R 全部通过：R-02、R-05、R-09、R-11、R-12、R-13、R-14、R-15、R-16、R-17、R-18、R-19、R-20、R-21、R-22、R-23、R-24、R-25、R-26、R-27、R-28、R-29、R-30、R-31、R-32、R-33、R-34、R-35、R-36、R-37、R-38、R-42、R-43、R-47、R-48、R-51、R-86、R-87、R-88、R-89、R-91、R-92、R-93、R-94、R-96、R-98、R-115、R-118、R-119、R-121、R-123、R-124、R-125、R-126、R-127、R-128、R-129、R-130、R-131、R-133、R-134、R-135、R-136、R-138、R-139、R-149、R-157、R-159。完整 78 行见 `r3/analysis/r-matrix.md`（机器汇总 `r3/analysis/merged-summary.json`）。
- **AC 口径**：逐 AC 断言由各测试方法覆盖（断言文本见测试源码与 `runner-results.json` 的失败 traceback）；本表为 TC/R 级汇总。与缺陷直接相关的关键 AC：R-113/R-117/R-116 的日志字段/模块/事件/级别可查（D01）；R-120/R-97 的令牌变更 `changed`+`instance.token.rotate` 与失败审计可读 reason（D02/D03）；R-122/R-114 的 from/to 闭区间（D04）；R-90 热生效 ≤2s（D05）；R-132 日志页登录失败 warn 行（D01 UI）；R-131/AC-131.2 的「路径 TOP 出现规范化路径」用于界定 metrics 校准（§6）。
- 本表仅覆盖 qa-auth 用例/规格声明的 78 个 R；其余 R（数据面协议/代理语义/指标内部口径/TLS 等）由 qa-proxy、TSE 等其他角色负责，不在本报告结论内，本报告不代替 TSE 的全量需求汇总与最终验收。

### 5.1 主责 TC 结果矩阵（62 行，来自 `r3/analysis/tc-matrix.md`，含非主责执行项）

| TC | 需求（R） | 结果 | 执行数 | 失败数 | 分来源明细 |
|---|---|---|---:|---:|---|
| TC-A02 | R-02 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-A09 | R-09 | PASS | 5 | 0 | Python 非 UI 5 例：5P/0F |
| TC-A11 | R-11 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B01 | R-13,R-149 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-B02 | R-15 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B03 | R-16 | PASS | 7 | 0 | Python 非 UI 3 例：3P/0F；Playwright 4 例（login.spec.ts）：4P/0F |
| TC-B04 | R-17 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B05 | R-18 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B06 | R-19 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B07 | R-20,R-21 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-B08 | R-22,R-23 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F（含 1 个真实 60s 到期 68.73s） |
| TC-B09 | R-24 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-B10 | R-25 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B11 | R-26 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B12 | R-27 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F（含 1 个真实 60s 重启到期 65.03s） |
| TC-B13 | R-28 | PASS | 5 | 0 | Python 非 UI 5 例：5P/0F |
| TC-B14 | R-29 | PASS | 5 | 0 | Python 非 UI 5 例：5P/0F |
| TC-B15 | R-30 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B16 | R-31 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-B17 | R-32 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B18 | R-33 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-C01 | R-34 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-C02 | R-35 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-C03 | R-36,R-51 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-C04 | R-37 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-C05 | R-38 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-C09 | R-42 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-C10 | R-43 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-C14 | R-47 | PASS | 4 | 0 | Python 非 UI 1 例：1P/0F；Playwright 3 例（overview.spec.ts）：3P/0F |
| TC-F01 | R-86,R-157 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-F02 | R-87 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F（9443 端口等价夹具，见 §7） |
| TC-F03 | R-88 | PASS | 6 | 0 | Playwright 6 例（instances.spec.ts）：6P/0F |
| TC-F04 | R-89,R-130 | PASS | 3 | 0 | Playwright 3 例（config.spec.ts）：3P/0F（r2 时序失败→校准→r3 通过） |
| TC-F05 | R-90 | **FAIL** | 7 | 1 | Python 非 UI 4 例：3P/**1F（D05）**；Playwright 3 例（config.spec.ts）：3P/0F |
| TC-F06 | R-91 | PASS | 7 | 0 | Python 非 UI 4 例：4P/0F；Playwright 3 例（config.spec.ts）：3P/0F（含重启到新端口） |
| TC-F07 | R-92 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-F08 | R-93 | PASS | 8 | 0 | Python 非 UI 2 例：2P/0F；Playwright 6 例（instances.spec.ts）：6P/0F |
| TC-F09 | R-94 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-F10 | R-96 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-F11 | R-98 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-H01 | R-113 | **FAIL** | 6 | 2 | Python 非 UI 6 例：4P/**2F（D01）** |
| TC-H02 | R-114 | **FAIL** | 1 | 1 | Python 非 UI 1 例：0P/**1F（D04）** |
| TC-H03 | R-116 | **FAIL** | 2 | 1 | Python 非 UI 2 例：1P/**1F（D01）** |
| TC-H04 | R-117 | **FAIL** | 1 | 1 | Python 非 UI 1 例：0P/**1F（D01）** |
| TC-I01 | R-118 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-I02 | R-119 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-I03 | R-97,R-120 | **FAIL** | 3 | 2 | Python 非 UI 3 例：1P/**2F（D02、D03）** |
| TC-I04 | R-121 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-I05 | R-122 | **FAIL** | 1 | 1 | Python 非 UI 1 例：0P/**1F（D04）** |
| TC-I06 | R-123 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-J01 | R-124 | PASS | 4 | 0 | Python UI 静态 3 例：3P/0F；Playwright 1 例（static.spec.ts）：1P/0F |
| TC-J02 | R-125 | PASS | 4 | 0 | Playwright 4 例（login.spec.ts）：4P/0F |
| TC-J03 | R-126 | PASS | 3 | 0 | Playwright 3 例（session.spec.ts）：3P/0F |
| TC-J04 | R-127 | PASS | 3 | 0 | Playwright 3 例（overview.spec.ts）：3P/0F |
| TC-J05 | R-128 | PASS | 6 | 0 | Playwright 6 例（instances.spec.ts）：6P/0F |
| TC-J06 | R-129 | PASS | 6 | 0 | Playwright 6 例（instances.spec.ts）：6P/0F |
| TC-J07 | R-131 | PASS | 3 | 0 | Playwright 3 例（metrics.spec.ts）：3P/0F（r2 口径失败→校准→r3 通过） |
| TC-J08 | R-132 | **FAIL** | 4 | 1 | Playwright 4 例（logs.spec.ts）：3P/**1F（D01）** |
| TC-J09 | R-133 | PASS | 3 | 0 | Playwright 3 例（audit.spec.ts）：3P/0F |
| TC-J10 | R-134 | PASS | 3 | 0 | Playwright 3 例（bans.spec.ts）：3P/0F |
| TC-J11 | R-135,R-159 | PASS | 11 | 0 | Playwright 11 例（a11y 3 + robustness 5 + session 3）：11P/0F |
| TC-J12 | R-136 | PASS | 2 | 0 | Python UI 静态 2 例：2P/0F（t13 旧期望已校准，见 §6） |
| QA-COVERAGE | — | PASS | 2 | 0 | Python meta 1 例 + Python nonui 1 例 |
| UI-INVENTORY | — | PASS | 2 | 0 | Python meta 1 例 + Python uistatic 1 例 |
| SEC-ADMIN | R-138,R-139,R-19 | PASS | 6 | 0 | Python nonui 6 例：6P/0F |
| TC-C15 | R-48 | PASS | 1 | 0 | Python nonui 1 例：1P/0F（协作用例） |
| TC-K07 | R-115,R-14 | PASS | 2 | 0 | Python nonui 2 例：2P/0F（协作用例） |

> 注：`QA-COVERAGE`/`UI-INVENTORY` 在 `meta` 与 `nonui/uistatic` 各出现 1 次（同一方法被两类 run 发现），合并计 2 次执行属正常重复计数；主责 TC 62 行未受影响。

---

## 6. 测试校准/修改说明（仅 QA 自有范围；不改弱需求/AC；未改生产代码/web/契约）

### 6.1 attempt 2（qa-auth2）改动：4 个 QA 测试文件

| 文件（最终 SHA-256 / 大小） | 修改 | 为什么符合最终契约（不弱化） | 验证 |
|---|---|---|---|
| `tests/e2e/ui/playwright/specs/config.spec.ts` `33f8db6d585cf0040502e45f1d5c2ea7d71c4be42c48dd36c1b11fa7c54fb4f5` / 17,055B | `configControl()` 由“立即 `count()` 一次”改为**有界自动等待**（`waitFor` 10s/150ms 轮询候选定位器：`[name]`、`#config-*`、`#*`、`getByLabel`、`getByPlaceholder`），随后照旧返回首个匹配 | 配置编辑器是客户端组件，`page.reload()` 后控件异步挂载；r2 失败瞬间的快照已证明页面/控件存在（`spinbutton "管理入口端口" = 4821`、待重启提示齐全）→ 纯等待竞态。断言（可见、值等于 GET /api/config、徽标/待重启、重启后值生效）一条未减 | 定向复跑 config 3/3；r3 全量 config 3/3 |
| `tests/e2e/ui/playwright/specs/metrics.spec.ts` `44eee0ed592274c9c8ab7735702766a50e53b4f030d9b1029244664d0c501040` / 13,421B | 路径 TOP 的等待条件与断言由 `/\/a\b|\/b\b|\/ok|\/sse/` 改为 `/\/a\b|\/b\b|\/ok\b|\/sse\b|\/json\b/`（接受第二个实例 B 的 `/json`） | `api-contract` §4.11 / R-105 / requirements R-105：`ips[]`/`paths[]` **每汇总周期重置**、无新数据时沿用最近非空周期；totals 才是累计。r2 失败快照：请求总数 5（与 API 一致）、IP TOP `127.0.0.1`、路径 TOP `/json`（1 次，沿用上一周期数据）——完全符合契约；AC-131.2 只要求“路径 TOP 出现规范化路径”。仍强制：totals 等于 API `globalRequests`、IP TOP 含 `127.0.0.1`、路径 TOP 含真实请求的规范化路径（`/a`、`/b`、`/ok`、`/sse`、`/json` 之一），以及后续实例筛选/关闭/恢复/历史趋势全部断言 | 定向复跑 metrics 3/3（16.8s 的 J07 全流程通过）；r3 全量 metrics 3/3 |
| `tests/e2e/ui/test_ui_static.py` `78c6f09a5877edd4213c6e49962d38608e265ea5aae809cfad1c4c81b24c189d` / 14,503B | TC-J01 路由循环：对 `/login /instances /config /metrics /logs /audit /bans` 预期为**对应导出文档** `out/<route>.html`（存在时，逐字节相等 + `no-cache`），不存在才回退 `index.html`；并新增未知路由 `/no-such-exported-route` 必须 **SPA 回退到 `index.html` 逐字节相等 + `no-cache`** | 最终契约 architecture §6.2 / api-contract §4.11：真实文件优先（`path.html`→`index.html`）；静态导出为 8 个管理路由各生成 `<route>.html`（TSE t111/WP-08 验证 `/instances`=instances.html 10,102B 等）。t13 旧测试写成“所有非 /login 路由=index.html”，与最终导出/契约不符；校准后断言更强（逐路由逐字节）且保留 SPA 回退校验 | UI 静态重跑 `ui-rerun2` TC-J01 3/3 |
| `tests/e2e/ui/test_ui_build_docs.py` `83383c35dd2b3c4613bf8b704232e0718cb5d866038831366c3ebe8305373aa6` / 8,621B | ① 文档检查正则接受最终 README 的 Markdown 表格与大小写（`(?i)`；`| Node.js | ≥ 20.9 |`、`| npm | 11.6.2 |`、`Rust … 托管`）；② 删除“文档不得出现默认口令”断言，保留源码/导出扫描（下一测试方法 + `test_ui_static.py`） | ①最终 `web/README.md`/`README.md` 以表格列版本要求，事实仍被逐项要求（Node≥20.9、npm 版本、`npm ci`、`npm run build`、`web/out`、Rust 托管无 Node 运行时）；②R-13 规定默认初始凭据 `admin/Liang12123` 为公开首登默认值，**AC-14.1 明确“测试脚本自身与说明文档除外”**；README“首次登录”据此记载。原断言语义超出契约，源码/导出/静态 JS 的口令零命中扫描仍强制执行（均 PASS） | UI 静态重跑 `ui-rerun2` TC-J12 2/2 |

说明：`tests/e2e/ui/test_ui_specs_inventory.py` 对 spec 的 `test.skip/only/fixme`、空测试等扫描在重跑中通过；本次未新增任何 `skip/only/fixme`，未删除用例，未改 `playwright.config.ts`/`package*.json`。QA 分析脚本与清单写在 `tests/artifacts/qa-auth-final-20261221-r2/analysis/`、`...-r3/analysis/`（inScope artifacts，仅取证/汇总用，不参与产品运行）。

### 6.2 attempt 1（qa-auth）校准摘要（依据文件 mtime、校准日志与进度消息；落盘时间 2026-12-21 17:24–18:45）

- **auth**：`qa_support.py`（实例端口占位夹具改为与最终服务端一致的双栈占用：`[::]` v6only=false + IPv4 通配，实测可触发 409 `PORT_IN_USE`/`lastError`/自动恢复失败；新增 Windows `LockFileEx` 强制字节区间锁做审计/日志写失败注入）、`test_auth_login.py`、`test_ban_persistence.py`、`test_ban_state_machine.py`、`test_audit.py`、`test_logs.py`、`test_data_persistence.py`、`test_coverage_map.py`（按最终 DOM/响应/契约校准预期与夹具；auth 方法数由 t13 文档 87 调为 89，`qa-auth-coverage.json` 刷新计数）。
- **config**：`test_config_api.py`（TC-F02 默认 9443 的等价校准，见 §7）、`test_config_hot.py`、`test_config_persistence.py`、`test_config_whitelist.py`（MockTarget 未定义路径返回 404 导致的误判夹具）。
- **instances / security**：`test_instance_runtime.py`、`test_admin_security.py`、`test_secret_scan.py`（按最终响应/故障注入方式校准；`LockFileEx` 注入实测 login/config/instance 均 500 `INTERNAL_ERROR` 且无 Cookie，恢复后成功）。
- **UI**：`helpers.ts` 与 `specs/{login,bans,audit,logs,robustness,instances,config,metrics,overview}.spec.ts` 按最终页面真实 DOM（可访问名称/中文标签/角色/确认对话框/错误态/加载更多/SSE/实例筛选等）校准定位与等待；`specs/{a11y,session,static}.spec.ts`、`playwright.config.ts`、`package.json`、`package-lock.json` 未改。证据：`artifacts/qa-auth-20261221-1700/ui-full-1.log`（首轮 27/41）、`ui-retry-1..5.log`（多轮逐 spec 重跑）及 r2 全量（38/41）。
- 以上校准后 r2 的 9 个非 UI 失败与 UI D01 仍是真实产品缺陷（未通过放宽断言/跳过规避）；attempt 2 的 4 个文件校准使 r3 UI 全量达到 40/41（仅剩 D01）。

### 6.3 未修改（核验）

`crates/**`、`web/**`（源码与 `web/out`）、`scripts/**`、`tests/common/**`、`tests/fixtures/**`、`tests/acceptance/**`、`tests/perf/**`、`docs/requirements.md`、`docs/wbs-wave2.md`、`docs/architecture.md`、`docs/api-contract.md`、`docs/config.md`、`docs/test-plan.md`、`origin/**` 均未被本任务改动；`Cargo.toml/Cargo.lock`、`web/package*.json`、`tests/e2e/ui/playwright/package*.json`/`playwright.config.ts` 哈希前后一致（§1.1、§8）。

---

## 7. 环境限制、未覆盖与偏差（透明披露）

1. **Windows 排除端口段（环境限制）**：本机 `netsh interface ipv4/ipv6 show excludedportrange protocol=tcp` 显示 `9368–9467`（含默认 `adminPort=9443`）被系统排除（证据 `r3/analysis/port-exclusions.txt`）；绑定 9443 会 `WSAEACCES 10013`。因此 TC-F02 的“零配置字面默认 9443 绑定”无法在本机直接执行；QA 等价校准为：`server.json` 预置 15 个契约默认值、仅 `adminPort=<leased free port>`，且**不带 CLI 端口覆盖**启动，验证零配置默认值/生效模式/`pendingRestart` 空；另有断言：全新 dataDir 仅用 `--admin-port` 覆盖时 `values.adminPort` 仍持久化默认 9443（CLI 不回写 values）。**字面 9443 的真实绑定未由本套件在本机执行**；其余启动/热生效/重启字段验证均真实执行。
2. **存储写失败注入（等价方式）**：Windows 下对常驻写入句柄所在文件 `icacls /deny` 无效（句柄已打开），审计/日志写失败用例改用 `LockFileEx` 强制字节区间锁（`qa_support.py` 的 LockFileEx 夹具）使写入真实失败；实测 login/config/instance 返回 500 `INTERNAL_ERROR` 且无 Cookie、恢复后成功、日志写失败不破坏服务。不可写 dataDir 启动失败用例仍用 ACL 并在 `finally` 恢复。不是 skip，也不因此放宽断言。
3. **实例端口占位夹具**：按最终服务端“单 `[::]:port` 双栈（IPV6_V6ONLY=false）/IPv4 回退”语义，用双栈通配 + IPv4 通配占位以稳定触发端口冲突；非产品改动。
4. **浏览器范围**：仅系统 Edge 159（msedge 通道）、1366×768（a11y 另测 1440×900）、zh-CN；未测 Chrome/Firefox/Safari/移动端/真实公网 CA（自签 + `ignoreHTTPSErrors`）。Playwright 串行 1 worker、无重试（`retries:0`）；trace 仅失败保留、截图仅失败保留、video off。
5. **r2 与 r3 UI 差异**：r2 全量 38/41 → r3 全量 40/41，差异 2 例已定位为 QA 测试时序/口径并校准（§6.1），并通过定向复跑 + r3 全量复验；两轮原始结果/证据均保留，未改写 r2 失败记录。
6. **config 首次尝试中断**：约 18:56 的一次 config 运行未产出结果（其启动的 4 个 `httpx-server` 成为残留进程，dataDir 在 r2 的 `test_config_*` 目录下）；最终 config 结果来自 `qa-auth-final-20261221-r2-config-retry`（29 例，19:05:09–19:08:18）。attempt 2 于 19:53 终止了全部 7 个 QA 残留进程（上述 4 个 + 17:16 早期调查的 2 个 server + 1 个 client），清理记录见 §8。
7. **未覆盖/不属本任务**：qa-proxy 负责的数据面（协议/代理语义/目标错误/流控/SSE 等）、TSE 的 Java 差分/性能/验收/Docker；**修复后的新 RC 未测**（本报告只针对冻结 RC `c280…/7a05…`，且该 RC 未包含修复）。本报告不替代 TSE 全量需求汇总与 PM 最终验收。
8. **额外执行的 QA 静态测试**：Python `tests/e2e/ui`（6 例，TC-J01/J12/清单）不在 r2 四套件内；attempt 2 补跑发现 2 个 t13 旧期望不符最终契约，已校准并重跑至 6/6；首跑/重跑失败结果保留（`r3/ui-runner-results.json` 4P/2F、`r3/ui-rerun-runner-results.json` 5P/1F、`r3/ui-rerun2-runner-results.json` 6P/0F）。未修改生产/前端来迁就旧测试。
9. **证据保留策略**：`tests/artifacts/qa-auth-final-20261221-r2|r3/**` 下的 dataDir/ui-data/ui-logs/失败截图/trace 为证据保留（未删除）；OS 临时目录中 Playwright 自动创建的浏览器 profile 随运行结束由 Playwright 清理；未发现测试自有 Edge/node 进程残留。用户原有 Edge 浏览器（root PID 2832，15:17:44 启动）非本任务所有，未触碰。

---

## 8. 清理与交付卫生（before/after 核验）

- **运行前后 RC/锁文件/origin**：`r2/analysis/env-rc-before.txt`（19:52:42）与 `r3/analysis/final-verification.txt`（20:06:35）逐项一致（§1.1）；`origin` 两次均 CLEAN、HEAD `d64ae14…`；`Cargo.lock` `533503b7…`、根 `Cargo.toml` `e9e5cf77…`、`web/package-lock.json` `1f29a880…`、Playwright `package-lock.json` `e2c2a8fe…` 未变。
- **残留进程清理（attempt 2，19:53）**：清理前发现 7 个 QA 历史残留（均指向本任务 artifacts 的 dataDir）：PID 37816、31188（`qa-auth-20261221-1700\investigation\inv2-data` 的 2 个 server）、21336（同调查的 `httpx-client --client-id inv2-cli --server-port 8194`）、30860/39860/33772/14616（18:56 config 首尝中断遗留的 4 个 server）；全部 `Stop-Process -Force` 并复核 `httpx processes=0`、相关端口（8148/4951/10066/3787/8165/11846/8194）监听为 0；清理前后 server/client 哈希一致。证据 `r2/analysis/cleanup-httpx-leftovers.txt`（含 EXPLICIT-STOP PID 21336 记录）。
- **运行后（20:06:35）**：`httpx` 进程 0；Playwright 自启的 `msedge`/`node` 进程 0（系统原有 Edge 用户实例 10 个进程 root PID 2832 非本任务，未触碰）；无残留监听/持有端口。证据 `r3/analysis/final-verification.txt`。
- **失败证据保全**：r2 的 3 个失败目录与 `.last-run.json` → `r2/ui-failures-r2-final/`（SHA256SUMS：`.last-run.json` `23c99c99…`、config error-context `da7ddb39…`/png `125e9687…`/trace `3950decc…`、logs error-context `ea1d5deb…`/png `c8a7ab4c…`/trace `e6fe64d0…`、metrics error-context `aaa23c7f…`/png `1b98a346…`/trace `50976d70…`）；r3 的 1 个失败目录 → `r3/ui-failures-r3-final/`（SHA256SUMS 见 §3.2）。
- **QA 改动文件（最终 SHA-256）**：`config.spec.ts` `33f8db6d…`（17,055B）、`metrics.spec.ts` `44eee0ed…`（13,421B）、`test_ui_static.py` `78c6f09a…`（14,503B）、`test_ui_build_docs.py` `83383c35…`（8,621B）；`QA_AUTH_COVERAGE.md` 已刷新（见 §10）；本报告 `docs/reports/qa-auth-report.md`。全部在 inScope 内；其余 QA 测试文件为 attempt 1 在 t113 期间修改（§6.2），本报告未再改。
- **测试资产清单**：`r3/analysis/qa-test-assets.sha256`（41 个 QA 源文件：auth/config/instances/security/ui，排除 pyc/node_modules/test-results，69 万字节）；`r3/analysis/key-artifacts.sha256.json`（RC/锁文件/文档/README 哈希与 mtime）；`r3/analysis/web-out-files.sha256`（65 行逐文件）。

---

## 9. 证据索引（路径相对 `D:\proxy\new\`）

| 证据 | 路径 |
|---|---|
| 非 UI 最终结果/日志 | `tests/artifacts/qa-auth-final-20261221-r2/{auth,config,instances,security}-runner-results.json`、`{auth,config,instances,security}-runner.log`；每用例 `tests/artifacts/qa-auth-final-20261221-r2/test_*/`（server stdout/stderr、dataDir） |
| UI r2 全量（历史） | `tests/artifacts/qa-auth-final-20261221-r2/playwright-results.json`、`playwright-runner.log`、`ui-logs/`、`ui-data/`、`ui-failures-r2-final/`（SHA256SUMS.txt、3×error-context.md/test-failed-1.png/trace.zip） |
| UI r3 最终全量 | `tests/artifacts/qa-auth-final-20261221-r3/playwright-results.json`、`playwright-runner.log`、`playwright-exitcode.txt`、`ui-logs/`、`ui-data/`、`ui/`、`ui-failures-r3-final/`（SHA256SUMS.txt、logs error-context/png/trace） |
| 前置（npm ci/typecheck） | `r3/npm-ci.log`、`r3/typecheck.log`、`r3/npm-ci-typecheck-summary.txt` |
| 校准后定向复跑 | `r3/quick-config-metrics.json`、`r3/quick-config-metrics.log`、`r3/quick-config-metrics-exitcode.txt`、`r3/quick-config-metrics-test-results/` |
| UI 静态 Python / 元测试 | `r3/ui-runner-results.json`（首跑 4/6）、`r3/ui-runner.log`；`r3/ui-rerun-runner-results.json`（5/6）、`r3/ui-rerun-runner.log`；`r3/ui-rerun2-runner-results.json`（6/6）、`r3/ui-rerun2-runner.log`；`r3/meta-runner-results.json`、`r3/meta-runner.log`；覆盖 JSON `r3/qa-auth-final-20261221-r3-meta/test_every_assigned_tc_maps_to_a_non_empty_test_class/qa-auth-coverage.json` |
| 合并矩阵与分析 | `r3/analysis/tc-matrix.md`、`r3/analysis/r-matrix.md`、`r3/analysis/merged-summary.json`、`r3/analysis/web-out-files.sha256`、`r3/analysis/qa-test-assets.sha256`、`r3/analysis/key-artifacts.sha256.json`、`r3/analysis/port-exclusions.txt`、`r3/analysis/final-verification.txt`、`r3/analysis/*.py`（汇总/取证脚本）；`r2/analysis/env-rc-before.txt`、`r2/analysis/cleanup-httpx-leftovers.txt`、`r2/analysis/summarize.py` 等 |
| 缺陷调查（attempt 1） | `tests/artifacts/qa-auth-20261221-1700/investigation/inv1-out.txt`、`inv2-out.txt`、`inv6-out.txt`、`investigate1.log`；`ui-full-1.log`、`ui-retry-1..5.log`、`calib-*.log`（仅过程/调查） |
| 覆盖与报告 | `tests/e2e/auth/QA_AUTH_COVERAGE.md`（含 t113 结果 §8、规模计数刷新为 150 方法）、`docs/reports/qa-auth-report.md`（本文件） |

## 10. 复现命令（在 `D:\proxy\new`，PowerShell；重放请换新 run-id/新 artifacts 目录以免覆盖本证据）

```powershell
# 非 UI（最终 r2；auth 必须带 --run-ban-long 才会执行 2 个真实 60s 用例）
$env:HTTPX_ARTIFACTS_DIR = 'D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2'
python tests\common\runner.py --start-dir tests\e2e\auth      --run-id qa-auth-final-20261221-r2-auth        --run-ban-long --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\auth-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\config    --run-id qa-auth-final-20261221-r2-config-retry --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\config-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\instances --run-id qa-auth-final-20261221-r2-instances    --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\instances-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\security  --run-id qa-auth-final-20261221-r2-security     --results-json D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r2\security-runner-results.json

# QA 静态 UI + 元测试（r3 补跑）
$env:HTTPX_ARTIFACTS_DIR = 'D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r3'
python tests\common\runner.py --start-dir tests\e2e\ui   --run-id qa-auth-final-20261221-r3-ui-rerun2 --results-json ...\r3\ui-rerun2-runner-results.json
python tests\common\runner.py --start-dir tests\e2e\auth --start-dir tests\e2e\ui --tags meta --run-id qa-auth-final-20261221-r3-meta --results-json ...\r3\meta-runner-results.json

# Playwright（r3 最终全量；系统 Edge）
cd D:\proxy\new\tests\e2e\ui\playwright
npm ci; npm run typecheck
$env:HTTPX_RUN_ID = 'qa-auth-final-20261221-r3'; $env:HTTPX_ARTIFACTS_DIR = 'D:\proxy\new\tests\artifacts'
$env:PLAYWRIGHT_JSON_OUTPUT = 'D:\proxy\new\tests\artifacts\qa-auth-final-20261221-r3\playwright-results.json'
npx playwright test
```

---

**报告结论**：在冻结 RC（server `c280bff6…` / client `7a05a699…` / `web/out` 65 files 1,087,962B）上，WP-QA-AUTH 全量真实执行完成：非 UI 144 例 135 PASS / 9 FAIL / 0 SKIP；Playwright UI 最终全量 41 例 40 PASS / 1 FAIL / 0 SKIP（r2 首跑 38/41 的两个额外失败为 QA 测试时序/口径，已校准并留证）；UI 静态 Python 6/6、元测试 2/2。**所有失败均归因于 5 个已由 PM 确认为真实产品缺陷的 D01–D05（见 §4；旧 RC 未含修复），故本阶段结论为“未全部通过 / 存在产品缺陷”，不宣称全通过、不宣称最终验收通过。** 修复后需在新 RC 上复测受影响用例并重新出报告。

*（qa-auth2 汇总；原始执行与 r2/r3 证据链见 §9；本报告不修改任何生产代码/前端/契约/origin。）*