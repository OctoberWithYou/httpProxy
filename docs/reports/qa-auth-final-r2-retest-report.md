# WP-QA-AUTH（t148）新最终 RC（R2，QA-AUTH-C1 修复后）全量复测报告 — 鉴权/封禁/配置/实例/安全/Playwright UI

- 报告日期：2026-12-22（Asia/Shanghai）
- 执行：`qa-auth3`（t148 attempt 1，`63973511-2e10-4c26-88e7-af01f6da63aa`）
- 任务：`t148` — QA-AUTH 新最终 RC 全量复测（work）；inScope：`tests/e2e/{auth,config,instances,ui,security}/**`、`tests/artifacts/**`、`docs/reports/qa-auth-final-r2-retest-report.md`、`tests/e2e/auth/QA_AUTH_COVERAGE.md`。依赖 t147（C1 修复后 R2 重新冻结/最终验证，passed）。
- 被测新最终 RC（下称 **R2**）：release `httpx-server.exe` `6578fa3a…`（10,036,736 B）、`httpx-client.exe` `bfea9af0…`（5,807,104 B）、`web/out` 65 files / 1,087,962 B（aggregate `d6ca7513…`）。
- 历史材料（未改写）：t113 旧冻结 RC 报告 `docs/reports/qa-auth-report.md` 与 `tests/artifacts/qa-auth-final-20261221-r2|r3/`；R1 旧最终 RC（client `1dd2ce4a…`）t138 停点归档 `tests/artifacts/qa-auth-final-rc-20261222/analysis/t138-stopped-status.md` 与证据；PM 对 QA-AUTH-C2 的裁定 `docs/reviews/qa-auth-c2-logs-dedupe-pm-ruling.md`。

## 0. 最终结论（置顶）

> **新最终 RC（R2，QA-AUTH-C1 修复后）上 WP-QA-AUTH 全量复测全部通过，无未解决产品缺陷。**
> - 非 UI 四套件 **144/144 PASS、0 FAIL、0 ERROR、0 SKIP**（auth 89 含 2 个真实 60s 封禁到期用例；config 29；instances 18；security 8），p0 标签用例 88/88 PASS。
> - UI 静态 Python **6/6 PASS**；元测试 **2/2 PASS**；Playwright 真实系统 Edge 全量 **41/41 PASS**（12 specs，expected 41 / unexpected 0 / skipped 0 / flaky 0 / errors []，exit 0）。
> - 合并：**62 个主责 TC 全部 PASS；78 个出现需求（R）全部 PASS**；额外非主责执行项 QA-COVERAGE、UI-INVENTORY、SEC-ADMIN、TC-C15、TC-K07 全部 PASS。
> - 旧 RC（t113）D01–D05 的 9 个非 UI 失败 + 1 个 UI 失败、R1 旧最终 RC 发现的真实产品缺陷 **QA-AUTH-C1**（client `--token` 拒绝连字符开头的合法令牌）均在本 R2 上实测消除；无新产品缺陷。
> - R1 的 3 个 `logs.spec.ts` 失败是 QA 自有旧 DOM/旧关键字/期望计数口径，已在 QA 自有范围按最终契约与 DOM 校准（不弱化、不跳过，详见 §6/§9）；其中翻页 77 vs 78 经查为日志页按“可见内容键”去重导致（两条同毫秒 IPv4/IPv6 监听启动日志仅 `local_addr` 不同、可见列完全相同），**PM 裁定 QA-AUTH-C2 为 accepted/deferred low observation（非阻塞、不改产品/不重建 R2）**，授权并按明示公式校准期望计数。
> - 本结论仅覆盖 WP-QA-AUTH 范围（非 UI 鉴权/配置/实例/安全 + UI），不替代 TSE 全量需求汇总、Qa-PROXY 数据面/性能验证与 PM 最终验收。

| 层面 | run-id / 证据目录（`tests/artifacts/` 下） | 执行数 | PASS | FAIL | SKIP | exit |
|---|---|---:|---:|---:|---:|---:|
| 非 UI · auth（含 `--run-ban-long`） | `qa-auth-final-r2-20261222-auth` | 89 | 89 | 0 | 0 | 0 |
| 非 UI · config | `qa-auth-final-r2-20261222-config` | 29 | 29 | 0 | 0 | 0 |
| 非 UI · instances | `qa-auth-final-r2-20261222-instances` | 18 | 18 | 0 | 0 | 0 |
| 非 UI · security | `qa-auth-final-r2-20261222-security` | 8 | 8 | 0 | 0 | 0 |
| **非 UI 合计** | `qa-auth-final-r2-20261222/` | **144** | **144** | **0** | **0** | 0 |
| UI 静态 Python | `qa-auth-final-r2-20261222-ui` | 6 | 6 | 0 | 0 | 0 |
| 元测试（覆盖映射/规格清单） | `qa-auth-final-r2-20261222-meta` | 2 | 2 | 0 | 0 | 0 |
| Playwright UI 全量（12 specs，系统 Edge） | `qa-auth-final-r2-20261222`（`playwright-results.json`） | 41 | 41 | 0 | 0 | 0 |
| **合并主责 TC** | `analysis/tc-matrix.md` | 62 TC | **62** | 0 | — | — |
| **合并需求 R（出现于结果）** | `analysis/r-matrix.md` | 78 R | **78** | 0 | — | — |

## 1. 最终 RC 身份、环境与 run-id

### 1.1 RC 核验（运行前 `env-rc-before` 02:45:22 与运行后 `env-rc-after` 03:15:52 / 03:23:39 三次一致；证据 `analysis/env-rc-before.{txt,json}`、`analysis/env-rc-after.{txt,json}`）

| 产物 | 大小 | mtime (+08:00) | SHA-256 | 判定 |
|---|---:|---|---|---|
| `target/release/httpx-server.exe` | 10,036,736 B | 2026-12-22 01:05:31.305 | `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881` | = t146/t147 冻结（与 R1 相同，未重编） |
| `target/release/httpx-client.exe` | 5,807,104 B | 2026-12-22 02:23:51.343 | `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32` | = t146/t147 冻结（新；R1 旧 `1dd2ce4a…`/5,802,496 B 已替换；含 C1 修复） |
| `web/out` | 65 files / 1,087,962 B | — | aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`（java-diff runner 配方；逐文件 `analysis/web-out-files.sha256`） | 未变（= t111/t147 pinned） |
| `origin/` | — | — | HEAD `d64ae14ab4fcba4422797012d37c149a50881614`，`git status --porcelain` 0 行，`git diff --stat` 空 | CLEAN（前/后一致） |
| `new/` 仓 HEAD | — | — | 前 `ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56` → 后 `91db0351fccabc7d9850abd203488201b1e8e89c` | 运行期间他人提交（见下） |
| `Cargo.lock` | 56,651 B | 12-21 11:44:34 | `533503b79db490697f12211d914b6068dc70e810a00a911782817bda65595322` | 未变 |
| 根 `Cargo.toml` | 4,214 B | 12-21 13:03:35 | `e9e5cf776733c48e9185246a0629d73974eb11fe99b38fa52f7bbe57ef0305a1` | 未变 |
| `tests/e2e/ui/playwright/package-lock.json` | 2,907 B | 12-20 23:21:15 | `e2c2a8fe4bc75066328b04282303294effd50565125c75dcb78753fdaef94687` | `npm ci` 前后一致（未改依赖版本） |
| `tests/e2e/ui/playwright/playwright.config.ts` | 787 B | 12-20 23:11:52 | `c11409d9f0a9d92075ca51cca101accf994c70be2bf94842868de86f210b6594` | 未变 |

- 与依赖结果（t146/t147）一致：server `6578fa3a…`、client `bfea9af0…`、web/out `d6ca7513…`、origin `d64ae14…`。
- **透明说明（工作区/HEAD 变化，不影响被测二进制）**：运行前 02:45:22 `new/` HEAD `ec28a242`，工作区另有他人已就绪未提交的 R2 修复内容（`M README.md`、`M crates/httpx-client/src/cli.rs`、`?? crates/httpx-client/tests/`、t147 评审/证据、`M tests/e2e/auth/test_logs.py`（t138 QA 校准）等 8 项）。运行期间 **02:50:54 提交 `1a69d19`（fix(client): accept hyphen-leading tunnel tokens and re-freeze R2 final RC；含 C1 修复 + t147 证据 + 将 t138 的 test_logs.py 校准一并入库）**、02:54:30 提交 `91db035`（docs: SE R2 completeness addendum）；此后 HEAD=`91db0351…`。这两次提交只把已存在的工作区内容入库（非本任务提交，本任务未执行任何 git 写操作）；`target/release` 两个二进制三次快照哈希+mtime 完全一致，本报告全部结果对应 §1.1 的 R2 冻结二进制。运行结束时 `git status --porcelain` 仅：`M tests/e2e/ui/playwright/specs/logs.spec.ts`（本任务校准，未提交）与 `?? docs/reviews/qa-auth-c2-logs-dedupe-pm-ruling.md`（PM 裁定文档）。

### 1.2 环境（`analysis/env-rc-before.txt`）

| 项 | 值 |
|---|---|
| OS | Microsoft Windows 11 家庭版中文版，10.0.26200 x64；`Windows-11-10.0.26200-SP0` |
| Python | 3.13.15 |
| Node / npm | v24.13.0 / 11.6.2 |
| 浏览器 | 系统 Microsoft Edge 159.0.4402.72（Playwright `channel=msedge`；未下载/使用 Chromium） |
| Playwright / TS | `@playwright/test` 1.66.1、`typescript` 5.9.3、`@types/node` 24.19.5（`npm ci`：added 6 packages, 0 vulnerabilities） |
| git | 2.55.0.windows.3 |
| Playwright 配置 | `workers: 1`、`retries: 0`、`forbidOnly: true`、用例超时 120 s、`expect` 8 s、`actionTimeout` 10 s、`navigationTimeout` 20 s、viewport 1366×768（a11y 另测 1440×900）、`locale zh-CN`、`ignoreHTTPSErrors`、失败保留 trace+screenshot、video off |
| 前端/依赖前置 | `npm ci` exit 0（23.06 s）；`npm run typecheck`（`tsc --noEmit`）exit 0（3.5 s；每次 spec 校准后均复跑 exit 0） |
| 非 UI 夹具 | 真实 R2 release `httpx-server`/`httpx-client` + 真实目标（Python HTTPS 目标 / MockTarget）；每用例独立 dataDir + 动态端口；来源 IP 固定 127.0.0.1、管理核对会话走 ::1 |

### 1.3 run-id 与证据目录

- 新 run-id：**`qa-auth-final-r2-20261222`**（不覆盖旧 `qa-auth-final-20261221-r2/r3`、`qa-auth-final-rc-20261222`）；证据根 `tests/artifacts/qa-auth-final-r2-20261222/`。
- 各套件 runner `--run-id`：`qa-auth-final-r2-20261222-auth|config|instances|security|ui|meta`（同时设 `HTTPX_RUN_ID` 与 `--run-id` 一致，逐用例证据落在 `qa-auth-final-r2-20261222/<run-id>/test_*/`）。Playwright 用 `HTTPX_RUN_ID=qa-auth-final-r2-20261222`、`HTTPX_ARTIFACTS_DIR=D:\proxy\new\tests\artifacts`、`PLAYWRIGHT_JSON_OUTPUT=.../qa-auth-final-r2-20261222/playwright-results.json`（`ui-data/`、`ui-logs/`、`ui/` 落在本 run 目录）。
- 辅助（历史保留，不替代最终结果）：定向 Playwright `logs.spec.ts` 校准检查用独立 `HTTPX_RUN_ID`：`qa-auth-final-r2-20261222-logs-calibcheck{,2,3,4}`（其 `ui-data/ui-logs/ui` 位于 `tests/artifacts/` 下同名兄弟目录）；全量 Playwright 首跑（C2 计数校准前）结果另存 `playwright-r0-pre-c2-*`；评论措辞澄清前的 41/41 全量另存 `playwright-r1-pre-comment-clarification-*`。

## 2. 命令与退出码（在 `D:\proxy\new`，PowerShell；2026-12-22）

```powershell
$run = 'D:\proxy\new\tests\artifacts\qa-auth-final-r2-20261222'
$env:HTTPX_ARTIFACTS_DIR = $run
# 非 UI（auth 必须带 --run-ban-long 才执行 2 个真实 60s 用例；config/instances/security 同名式样）
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222-auth'
python tests\common\runner.py --start-dir tests\e2e\auth --run-id qa-auth-final-r2-20261222-auth --run-ban-long --results-json "$run\auth-runner-results.json"
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222-config'
python tests\common\runner.py --start-dir tests\e2e\config --run-id qa-auth-final-r2-20261222-config --results-json "$run\config-runner-results.json"
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222-instances'
python tests\common\runner.py --start-dir tests\e2e\instances --run-id qa-auth-final-r2-20261222-instances --results-json "$run\instances-runner-results.json"
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222-security'
python tests\common\runner.py --start-dir tests\e2e\security --run-id qa-auth-final-r2-20261222-security --results-json "$run\security-runner-results.json"
# UI 静态 Python（6）+ 元测试（2）
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222-ui'
python tests\common\runner.py --start-dir tests\e2e\ui --run-id qa-auth-final-r2-20261222-ui --results-json "$run\ui-runner-results.json"
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222-meta'
python tests\common\runner.py --start-dir tests\e2e\auth --start-dir tests\e2e\ui --tags meta --run-id qa-auth-final-r2-20261222-meta --results-json "$run\meta-runner-results.json"
# Playwright（系统 Edge）
cd tests\e2e\ui\playwright
npm ci ; npm run typecheck
$env:HTTPX_RUN_ID = 'qa-auth-final-r2-20261222'; $env:HTTPX_ARTIFACTS_DIR = 'D:\proxy\new\tests\artifacts'
$env:PLAYWRIGHT_JSON_OUTPUT = "$run\playwright-results.json"
npx playwright test --output "$run\playwright-test-results"
# 取证/分析（仅读产品；脚本在 $run\analysis）
python "$run\analysis\c1-leading-hyphen-token-verify.py"   # C1 专项真机验证（§5）
python "$run\analysis\merged-matrix.py"                     # tc-matrix.md / r-matrix.md / merged-summary.json
python "$run\analysis\capture-env.py" "$run\analysis\env-rc-after"
```

日志/退出码：每套件 `*-runner.log`、`*-runner-exitcode.txt`（`nonui-exitcodes.txt` 汇总）。实际执行顺序（串行，机器独占；qa-proxy2/t149 全程让行未运行任何测试/性能负载）：

| 步骤 | run-id | 起–止 (+08:00) | 墙钟 | runner `durationSeconds` | 计数 | exit |
|---|---|---|---:|---:|---|---:|
| npm ci | — | ~02:45:46–02:46:09 | 23.06 s | — | added 6 packages, 0 vulnerabilities | 0 |
| typecheck（校准前） | — | →02:46:13 | 3.5 s | — | tsc --noEmit 无输出 | 0 |
| auth（`--run-ban-long`） | `…-auth` | 02:46:21–02:55:13 | 531.65 s | 530.77 s | 89/89 PASS | 0 |
| config | `…-config` | 02:55:13–02:57:27 | 134.12 s | 133.67 s | 29/29 PASS | 0 |
| instances | `…-instances` | 02:57:27–02:58:32 | 64.94 s | 64.64 s | 18/18 PASS | 0 |
| security | `…-security` | 02:58:32–02:59:03 | 31.28 s | 30.96 s | 8/8 PASS | 0 |
| UI 静态 Python | `…-ui` | 02:59:30–02:59:38 | 7.97 s | 7.59 s | 6/6 PASS | 0 |
| 元测试 | `…-meta` | 02:59:38–02:59:40 | 1.65 s | 1.30 s | 2/2 PASS | 0 |
| （定向 logs.spec 校准检查，见 §6.3） | `…-logs-calibcheck{,2,3,4}` | 02:59:46–03:18:25 间 4 次 | 39.3 / 33.09 / 29.85 / 31.34 s | — | 2P2F → 3P1F → 4P0F → 4P0F | 1 / 1 / 0 / 0 |
| （全量首跑，C2 计数校准前，历史） | `playwright-r0-pre-c2-*` | 03:02:59–03:08:18 | 318.7 s | JSON duration 316,331.542 ms（expected 39 / unexpected 2） | 39P/2F | 1 |
| （全量中间 41/41，评论澄清前，历史） | `playwright-r1-pre-comment-clarification-*` | 03:10:33–03:15:24 | 290.75 s | 288,770.438 ms | 41P/0F | 0 |
| **Playwright 全量最终** | `…-20261222` | **03:18:32–03:23:30** | **297.63 s** | **295,747.199 ms** | **41/41 PASS** | **0** |

- 全部套件 runner `notices: []`、`excluded: []`、`selectedTags: []`、`excludedTags: []`（全量、无标签裁剪）；**0 SKIP / 0 ERROR**。runner 退出码约定 `0 if result.wasSuccessful() else 1`。
- 注：小表内“墙钟”取自 `nonui-exitcodes.txt`/`*-exitcode.txt`（含进程启动/收尾）；runner/JSON 的 duration 为测试本体耗时。

## 3. 非 UI 套件结果（最终：`tests/artifacts/qa-auth-final-r2-20261222/`）

### 3.1 计数与关键用例

| 套件 | 总数 | PASS | FAIL | SKIP | p0（PASS/总） | p1（PASS/总） | 最慢用例 |
|---|---:|---:|---:|---:|---|---|---|
| auth | 89 | 89 | 0 | 0 | 63/63 | 26/26 | `test_ban_survives_restart_and_unlocks_at_locked_until` 64.99 s PASS；`test_real_60s_lock_expires_and_allows_login` 64.52 s PASS；`test_pagination_filters_validation_and_default_limit` 31.54 s；`test_session_ttl_10_seconds_expires_and_relogin_recovers` 14.15 s |
| config | 29 | 29 | 0 | 0 | 7/7 | 22/22 | 13.95 s（`test_metrics_interval_hot_and_enabled_disable_resume` 6.76 s PASS） |
| instances | 18 | 18 | 0 | 0 | 12/12 | 6/6 | 6.64 s |
| security | 8 | 8 | 0 | 0 | 6/6 | 2/2 | 10.79 s（`TCK07SecretScanTest.test_secret_markers_never_appear_on_any_surface` PASS） |
| **合计** | **144** | **144** | **0** | **0** | **88/88** | **56/56** | — |

- 两个真实 60s 等待用例在 `--run-ban-long` 下**实际执行并 PASS**：`test_real_60s_lock_expires_and_allows_login` **64.52 s**、`test_ban_survives_restart_and_unlocks_at_locked_until` **64.99 s**。其余封顶/600 s/永久边界、外部热加载、并发原子性等全部通过。
- 覆盖面向量：非 UI 出现 52 个 TC 标签（50 个 `TC-*` + `QA-COVERAGE` + `SEC-ADMIN`）、60 个 R；全部通过。
- 真实进程/客户端覆盖：登录/会话/CSRF/退出/封禁持久化/重启/并发/审计/日志热级别与三通道字段/数据目录；配置 15 可写 + 4 只读/校验/热生效/pendingRestart/重启/持久化/白名单/压缩级别；实例 CRUD/端口冲突/启停/令牌轮换/运行中热字段/自动恢复；管理面 TLS-only、安全头、无 CORS、1 MiB 413、秘密扫描、审计写失败 500 无 Cookie 等。

### 3.2 旧 RC 失败回归核对（`analysis/merged-summary.json` → `oldFailureRegression`）

| 缺陷 | 原失败用例（t113 旧 RC） | R2 结果 | R2 耗时 |
|---|---|---|---:|
| D01 | `test_logs.TCH01LogPersistenceTest.test_startup_logs_fields_file_and_order_after_fresh_start` | **PASS** | 2.25 s |
| D01 | `test_logs.TCH01LogPersistenceTest.test_failed_login_produces_auth_log_with_source_ip` | **PASS** | 2.44 s |
| D01 | `test_logs.TCH03LogLevelHotTest.test_debug_log_level_emits_debug_entries` | **PASS** | 2.93 s |
| D01 | `test_logs.TCH04KeyEventsTest.test_key_events_and_access_log_are_recorded` | **PASS** | 5.14 s |
| D02 | `test_audit.TCI03ConfigInstanceAuditTest.test_patch_token_emits_update_and_rotate_audits_without_plaintext` | **PASS** | 2.74 s |
| D03 | `test_audit.TCI03ConfigInstanceAuditTest.test_failed_start_is_audited_with_error_code_and_success_after_release` | **PASS** | 2.96 s |
| D04 | `test_audit.TCI05AuditQueryTest.test_pagination_filters_validation_and_default_limit` | **PASS** | 31.54 s |
| D04 | `test_logs.TCH02LogQueryTest.test_pagination_and_filters` | **PASS** | 4.39 s |
| D05 | `test_config_hot.TCF05HotFieldsTest.test_metrics_interval_hot_and_enabled_disable_resume` | **PASS** | 6.76 s |
| D01（UI） | Playwright `logs.spec.ts` 4 例（旧 RC 3P/1F，TC-J08 登录失败 warn 行） | **4/4 PASS**（最终全量） | 见 §6 |
| **QA-AUTH-C1** | `test_secret_scan.TCK07SecretScanTest.test_secret_markers_never_appear_on_any_surface`（R1 7/8 唯一 FAIL） | **PASS** | 10.79 s |

> 注：security 套件本次随机生成的 tunnelToken 以 `ca` 开头（非连字符），因此该用例的 PASS 本身不单独证明 C1 修复；C1 的确定性真机验证见 §5。

## 4. UI 结果

### 4.1 UI 静态 Python（`qa-auth-final-r2-20261222-ui`，exit 0，6/6 PASS，7.59 s）

- `TCJ12FrontendBuildDocsTest`：2/2 PASS（文档/构建流程、相对 API base、导出无硬编码主机/回退秘密）；`UISpecsInventoryTest`：1/1 PASS（spec 清单与无 skip/only/空测试）；`TCJ01StaticExportTest`：3/3 PASS（Rust 托管 SPA 静态资源/同源/无 Node 运行时；缺失 static dir 时 API 仍可用并 404）。详情 `ui-runner-results.json`、`ui-runner.log`。

### 4.2 元测试（`qa-auth-final-r2-20261222-meta`，exit 0，2/2 PASS，1.30 s）

- `test_every_assigned_tc_maps_to_a_non_empty_test_class` PASS；`test_playwright_project_assets_exist_and_specs_have_no_skip_only_or_empty_tests` PASS。
- 重生成 `qa-auth-final-r2-20261222-meta/test_every_assigned_tc_maps_to_a_non_empty_test_class/qa-auth-coverage.json`：**与旧 r3 覆盖 JSON 逐项相同**（62 主责 TC、4 协作用例、57 测试类、19 条 Playwright spec↔TC 映射）；`primaryTcCount 62`。

### 4.3 Playwright 全量最终结果（`qa-auth-final-r2-20261222/playwright-results.json`，exit 0）

- 命令：`npx playwright test --output $run\playwright-test-results`（系统 Edge 159.0.4402.72，`workers: 1`，`retries: 0`，`forbidOnly: true`；`HTTPX_RUN_ID=qa-auth-final-r2-20261222`）。
- 起–止 03:18:32 → 03:23:30（墙钟 297.63 s）；JSON `stats.startTime=2026-12-21T19:18:34.425Z`、`duration=295,747.199 ms`。
- **stats：`expected: 41`、`unexpected: 0`、`skipped: 0`、`flaky: 0`、`errors: []`**；12 specs / 41 tests / 1 worker；`playwright-runner.log` 结尾 `41 passed (4.9m)`。
- 失败产物：**无**（`playwright-test-results/` 仅 Playwright 的 `.last-run.json` 45 B，无 error-context/截图/trace）；`ui-data/`、`ui-logs/`、`ui/` 为全量运行的每用例数据目录/日志/前端证据保留。
- 最终 `logs.spec.ts` 文件身份：`007B13BE92594E5BB9E08B42F7D2ECC35E476D61BC82BB0A4E0A775D34D22785` / 22,648 B（`git diff` +65/−18；见 §6/§9）。

**12 specs × 结果（最终全量）**

| spec 文件 | 用例数 | 覆盖 TC（文件头/describe 标注） | R2 最终全量 | 备注 |
|---|---:|---|---|---|
| `a11y.spec.ts` | 3 | TC-J11 | 3P/0F | 登录页可访问名称/Tab/回车；配置控件可访问名称/空格切换/下拉；1366×768、1440×900 无横向溢出 |
| `audit.spec.ts` | 3 | TC-J09 | 3P/0F | 5 类事件与 API 一致、筛选/脱敏/加载更多不重复 |
| `bans.spec.ts` | 3 | TC-J10 | 3P/0F | 空态、失败 1 次/1 分钟封禁两行、外部永久/到期/删除热加载 |
| `config.spec.ts` | 3 | TC-F04, TC-F05, TC-F06 | 3P/0F | 15 可编辑+4 只读、热字段、越界错误、重启生效（adminPort/tls/adminBind） |
| `instances.spec.ts` | 6 | TC-F03, TC-F08, TC-J05, TC-J06 | 6P/0F | 列表/15 字段表单/白名单规范化、字段级错误、运行中结构字段、改隧道端口、在线客户端数、令牌面板（复制/降级/轮换→旧客户端 exit 2、新令牌 connectedClients=1、审计不泄露） |
| `login.spec.ts` | 4 | TC-A05, TC-B03, TC-J02 | 4P/0F | 未登录显示登录页/无默认口令、空输入拦截、4 次剩余 4→1 + 第 5 次 1 分钟封禁提示 + 锁内正确口令仍拒绝、成功登录刷新保持/document.cookie 不可读/无敏感存储 |
| `logs.spec.ts` | 4 | TC-J08 | **4P/0F** | 启动日志行/列/顺序/刷新；登录失败 warn 行含来源 IP+失败语义不含口令、level=error 只含 error 或空态、自动刷新 ≤5s；关键字搜索（`startup`）/清空恢复/空态/实例筛选；加载更多追加更早且不重复（详见 §6） |
| `metrics.spec.ts` | 3 | TC-J07 | 3P/0F | 11 分区/空态；真实流量与 API 一致、实例筛选、关闭/恢复；自动刷新周期内反映 API 侧新实例 |
| `overview.spec.ts` | 3 | TC-C14, TC-J04 | 3P/0F | 空态 0/0/0、真实流量与 API 一致、行内启停、强杀客户端在线数回落、端口占用启动错误、≤5s 自动刷新 |
| `robustness.spec.ts` | 5 | TC-J11 | 5P/0F | 逐页同源无外链/无硬编码主机端口；localStorage/sessionStorage/IndexedDB/URL/console 无秘密；清 Cookie 自动跳登录；`route.fulfill(500)`、`route.abort` 故障注入显示中文错误并可恢复 |
| `session.spec.ts` | 3 | TC-J03, TC-J11 | 3P/0F | 7 个管理页导航/当前项高亮/显示 admin/退出；logout 带 CSRF→旧 Cookie 401/后退不显示数据；sessionTtlSeconds=10 过期自动跳登录并重登恢复 |
| `static.spec.ts` | 1 | TC-A05, TC-J01 | 1P/0F | 未登录可达登录页并登录；七页面资源全部同源、无外网/失败请求、样式脚本生效 |
| **合计** | **41** | — | **41P/0F/0S/0 flaky** | 12/12 spec 100% 通过；exit 0 |

### 4.4 R2 的校准过程与历史运行（全部保留证据，最终以 §4.3 为准）

| 运行 | 证据 | 结果 | 说明 |
|---|---|---|---|
| 全量首跑（r0，C2 计数校准前） | `playwright-r0-pre-c2-results.json`、`playwright-r0-pre-c2-runner.log`、`playwright-r0-pre-c2-test-results/` | 39P / **2F**（exit 1，318.7 s） | 仅 `logs.spec.ts` 关键字与翻页 2 例失败；其余 11 specs 37 例全过。关键字失败在**我新增**的结构化字段断言：`/启动|就绪/` 误把 `TLS 材料已就绪`（仅 configured_cert/key，无 version）当启动/就绪条目；该次 launch 两条监听日志相差 1 ms（19:06:06.138/.139）故未折叠（UI=API=5）。翻页失败为原断言 `Expected 78 Received 77`（同毫秒监听对被折叠）。 |
| 定向检查 #1 | `logs-calibcheck.json`（02:59:46–03:00:26，36.7 s，exit 1） | 2P / **2F** | 第 1、2 例（含 level=error 筛选校准）通过；关键字：仅我新增的 `apiStartup.length === matched.length` 失败（API 5 vs UI 4 折叠）；翻页：`Expected 78 Received 77`（该次监听对同毫秒）。**此时暴露 C2 去重**，上报 PM 裁定。 |
| 定向检查 #2 | `logs-calibcheck2.json`（03:08:54–03:09:27，31.2 s，exit 1） | 3P / **1F** | 按裁定改为可见键去重计数后：翻页通过；关键字仅我新增断言 `/启动|就绪/` 误伤 `TLS 材料已就绪`（version undefined）。 |
| 定向检查 #3 | `logs-calibcheck3.json`（03:09:56–03:10:25，27.9 s，exit 0） | **4P/0F** | 精确区分启动/就绪/TLS/监听条目的结构化字段后 4/4。该次数据（`tests/artifacts/qa-auth-final-r2-20261222-logs-calibcheck3/ui-data/`）：keyword 目录 `…-2ba87e`（14 行/13 distinct，监听对同毫秒 → UI 4 / API 5 / distinct 4，断言按 distinct 通过）；pagination 目录 `…-e6aa4f`（80 行/80 distinct，两条监听日志 1 ms 差未折叠 → UI=API=78，断言按 distinct 78 通过）。 |
| 全量（中间） | `playwright-r1-pre-comment-clarification-results.json`（03:10:33–03:15:24，290.75 s，exit 0） | **41P/0F** | 行为与最终一致；其后仅澄清注释（说明 1 ms 差时同键不折叠的两种计数），再跑确定最终。 |
| 定向检查 #4 | `logs-calibcheck4.json`（03:17:53–03:18:25，29.3 s，exit 0） | **4P/0F** | 最终 spec `007B13BE…` 的定向复验（随后立即全量）。 |
| **全量最终** | `playwright-results.json`、`playwright-runner.log`、`playwright-exitcode.txt` | **41P/0F/0S/0 flaky**（exit 0，297.63 s） | §4.3 |

## 5. 产品缺陷消除核对（D01–D05、QA-AUTH-C1）与 QA-AUTH-C2 观察

### 5.1 D01–D05（t113 旧冻结 RC 的 5 个真实缺陷；本 R2 全过）

| 缺陷（旧 RC） | 旧症状 | R2 验证结果 |
|---|---|---|
| **D01 高** 日志子系统（P0 R-113/R-117、P1 R-116、UI R-132） | 模块名非固定集合（`httpx_server::bootstrap`/`proxy`）、访问日志丢结构化字段、认证事件日志缺失、debug 无条目；4 非 UI + `logs.spec` TC-J08 失败 | auth `TC-H01/H02/H03/H04` 6/6、9/9 例全 PASS；启动/就绪/TLS/监听条目在 `/api/logs` 携带结构化字段（version=0.1.0、data_dir、static_dir、admin_bind、admin_port、local_addr、configured_cert/key），stdout/JSONL 同值（QA 校准的 test_logs.py 逐字段 pin）；登录失败 warn 行、level=error 筛选、关键字 `startup`、`/ok` `/echo` `/blocked 403` 访问日志、分页、自动刷新均 PASS；Playwright `logs.spec.ts` 4/4 PASS |
| **D02 中高** PATCH tunnelToken 审计（P0 R-120/R-97） | 仅 `instance.update` 且 `tunnelToken:"***"`，缺 `instance.token.rotate` | `test_patch_token_emits_update_and_rotate_audits_without_plaintext` PASS（update→changed + rotate {rotated:true}，无明文） |
| **D03 中** start 失败审计缺可读 reason（P0 R-120/R-97） | detail 仅 errorCode/field/name | `test_failed_start_is_audited_with_error_code_and_success_after_release` PASS |
| **D04 中** `/api/audit`、`/api/logs` from/to 非闭区间（P1 R-122/R-114） | `[ts,ts]` 返回空 | `test_pagination_filters_validation_and_default_limit`、`test_pagination_and_filters` PASS（闭区间 [ts,ts] 命中） |
| **D05 中** `metricsIntervalSeconds` 热变更 >2 s（P1 R-90） | 1→3 在 3.0 s 轮询窗口未反映 | `test_metrics_interval_hot_and_enabled_disable_resume` PASS（6.76 s） |

### 5.2 QA-AUTH-C1（R1 旧最终 RC 上发现并确认的真实产品 CLI 缺陷；已由 R2 修复）— 真机专项验证

- **缺陷回顾**：R1（client `1dd2ce4a…`）上 `httpx-client --token <TOKEN>` 空格形式对以 `-` 开头的合法服务端令牌（`-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA`，43 字符 base64url）报 `error: unexpected argument '-C' found`，客户端不连接；R1 security 7/8。PM 已确认、t144（cli.rs 预扫描 `normalize_token_arguments` + 单元 3 + 集成 2 测试 + README）修复，SE t145 pass，t146 重建 client `bfea9af0…`，t147 签 2 冻结 R2。
- **QA 独立真机专项验证（R2，`analysis/c1-leading-hyphen-token-verify.py` → `analysis/c1-leading-hyphen-token-verify/`；结果 `result.json`、`summary.txt`、`api-logs.json`、`server.*.log`、`client.*.log`）**：

| 步骤 | 结果 |
|---|---|
| 真实 R2 release server 启动（临时 dataDir，admin 127.0.0.1:7612；health `{"status":"ok","version":"0.1.0"}`）+ admin 登录 | ok |
| 创建实例 `qa-c1-r2`（proxy 7613 / tunnel 7614 / target MockTarget 7615，201）→ `PATCH /api/instances/{id}` `tunnelToken = "-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA"` → 200，GET 回读逐字节相等 → start 200 | ok |
| 启动 **R2 release client**，文档化空格形式：`--server-host 127.0.0.1 --server-port 7614 --token -Cfn9umm… --insecure --client-id qa-c1-r2 --log-level trace`（argv 中 `--token` 与值是两个独立 argv 元素） | `connectedClients=1` after **0.157 s**；客户端未提前退出；无 clap usage 错误；`/api/logs` 有该 clientId 的 tunnel 认证记录 |
| 经该实例代理 `GET /ok` → **200** body `0123456789`；`GET /echo?x=1` → 200 | ok |
| 负向控制：`--token --target x`（选项状未知参数不得被吞）→ exit **4**，stderr `error: unexpected argument '--target' found` | ok |
| 收尾：终止 client、stop/delete 实例、终止 server、stop MockTarget；复核无 `httpx-server/client` 残留 | ok（`VERDICT=PASS`） |

- security 套件 8/8 PASS（含 `test_secret_markers_never_appear_on_any_surface` 10.79 s）；两者共同覆盖“`--token -Cfn…` 经真实 release client 连接成功 + 秘密扫描通过”。**C1 在 R2 已消除。**

### 5.3 QA-AUTH-C2（logs 页可见内容键去重）— PM 裁定 accepted/deferred low observation，非阻塞、不改产品

- **现象与根因（确定性，非竞态）**：R2/R1 每次 logs 用例服务器启动时写出两条 `module=startup`、`message="管理入口 HTTPS 监听已绑定"` 的日志（管理入口 IPv4 `0.0.0.0:<port>` 与 IPv6 `[::]:<port>` 两个 listener）。两条除结构化字段 `local_addr` 外完全相同；当它们落在**同一毫秒**时，`web/src/components/logs/logsModel.ts` 的 `logItemKey`（`ts|level|module|instanceId|requestId|clientId|message`，不含 `local_addr`）相同，`LogsFeed` 的 `buildLogViewItems → mergeLogItems` 去重后只渲染 1 行：
  - 关键字 `q=startup`：API 原始 **5** 条（启动、TLS 材料已就绪、管理入口 HTTPS 监听已绑定×2、就绪）→ UI **4** 行；
  - 翻页：API 原始 **78** 条 → UI **77** 行（`已加载 77 条（已到末尾）`，总 raw=78 时 `nextCursor=null` 正常到达末尾）。
  - 若两条监听日志落在不同毫秒（R2 全量首跑的 keyword 实例 19:06:06.138/.139，相差 1 ms），键不同 → 不折叠（UI=API=5 / 78）。
  - 证据目录示例：R2 全量 `ui-data/logs_spec_ts-TC-J08_R-132_-_-850293/`（14 行/13 distinct，监听对同 ms 19:13:22.792，local_addr `0.0.0.0:2703`/`[::]:2703`）、`…-35d46b/`（80 行/79 distinct，19:13:27.833，`0.0.0.0:2763`/`[::]:2763`）；`…-3f1ecc/`（14 行/14 distinct，19:06:06.138/.139 未折叠）；R1 旧数据 `tests/artifacts/qa-auth-final-rc-20261222/ui-data/logs_spec_…-2f45f8/` 同为 80/79。用 R2 `logs-calibcheck` 数据同样核对。
- **PM 裁定**（`docs/reviews/qa-auth-c2-logs-dedupe-pm-ruling.md`，03:03）：按 **B — 可接受的预期行为/低影响 UX 观察，不要求本轮改产品/重做 RC**，记作 **QA-AUTH-C2 low observation，accepted/deferred**：日志表仅显示 时间/级别/模块/实例/内容，不显示 `local_addr`；两条同毫秒同文案监听行的折叠正是 AC-132.4“追加更早日志且不重复”的可接受实现；不丢失任何可见日志内容。可选后续改进（展示 `local_addr` 或同页保留两条）记为 follow-up。授权仅校准 QA 自有 `logs.spec` 期望计数为可见去重后的数量（`UI rows == distinct content-key count`，同时记录 API 原数 5/78 与 distinct 4/77 或 5/78），不得默默弱化。
- **校准前后计数推导（最终断言）**：`visibleLogKey(item)` 与产品 `logItemKey` 同构；`apiStartupDistinct = |{visibleLogKey(l) : l∈API(q=startup)}|`；`distinctTotal = |{visibleLogKey(l) : l∈API(limit=500)}|`。
  - 关键字：`matched.length === apiStartupDistinct`（同 ms 时 API raw 5 / distinct 4 / UI 4；1 ms 差时 raw 5 / distinct 5 / UI 5），并断言 `apiStartup.length >= apiStartupDistinct` 记录 raw。
  - 翻页：`after.length === min(firstPage.length + 50, distinctTotal)`（同 ms：raw 78 / distinct 77 / UI 77；1 ms 差：raw 78 / distinct 78 / UI 78），并断言 `rawTotal === allAfter === stableTotalBeforeUi`、`distinctTotal <= rawTotal`、UI 表头 `已加载 {after.length} 条`、`after[i] === firstPage[i]`（i<50，首屏不变）、`after.length > firstPage.length`、`firstPage.length === 50`、`加载更多` 可见。
- **影响**：仅两处 QA 期望计数（以及在关键字用例新增的 API 交叉校验）；无产品代码/`web/out` 改动、不重建 R2；R2 最终结论不受阻（accepted low observation）。

## 6. QA 自有校准清单（不弱化/不跳过；全部记录）

| # | 文件 | 校准前 → 后（SHA-256 / 大小） | 改动与理由（最终契约/DOM 依据） | 验证 |
|---|---|---|---|---|
| 1 | `tests/e2e/auth/test_logs.py`（t138 期间完成，本轮保留未改） | `F68059EA0113…` / 37,233 B（t113 时代）→ **`7441A2CA03F72834EBF27AB1113831D71EE0CD725D205C9565A870C72419FC4C`** / 40,584 B（+47/−3；已随 `1a69d19` 入库） | 旧断言只用 `"\n".join(it["message"])` 找版本号；最终 RC（F-122-01，SE t131）把启动/TLS/就绪/监听等安全结构化字段（version/data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/configured_key 等）放在 `/api/logs` 条目与 JSONL 的**顶层字段**，`message` 仅可读文本（`httpx-server 启动`/`就绪`）。新增 `_log_text(it)` = message + 全部非核心标量结构化字段；并**新增字段级 pin**：模块 `startup` 且 `version==health.version` 的条目存在；`就绪` 条目 `admin_bind` 非空 str、`admin_port==server.admin_port`、`local_addr=="<admin_bind>:<port>"`、`data_dir`/`static_dir`（realpath）等于实际值；TC-H04 同理断言 startup 条目带 `version==health_version`。原断言（version 在日志文本、admin 信息、固定模块、warn 行、访问日志 method/path/status、无口令、分页闭区间等）**一条未删/未放宽/无 skip**。证据：`tests/artifacts/qa-auth-final-rc-20261222/analysis/repro-startup-log-api.py` 实测 `/api/logs` module=startup 条目带 version=0.1.0 等、`logs/server.log` 合法 UTF-8 同值（“乱码”仅为 PowerShell cp936 控制台显示）。 | R2 auth `TC-H01` `test_startup_logs_fields_file_and_order_after_fresh_start` PASS（2.25 s）、`TC-H04` `test_key_events_and_access_log_are_recorded` PASS（5.14 s）、auth 89/89 |
| 2 | `tests/e2e/ui/playwright/specs/logs.spec.ts` ① level 筛选 | 旧 `75B4B6AE213F…` / 13,672 B（HEAD 原始）→ 最终 **`007B13BE92594E5BB9E08B42F7D2ECC35E476D61BC82BB0A4E0A775D34D22785`** / 22,648 B（`git diff` +65/−18；未提交，见 §11） | 选用最终 UI 真实 DOM：`<select id="logs-level">`，选项文案来自 `LOG_LEVEL_FILTER_OPTIONS`：`全部级别`、`trace（跟踪）及以上`、…、`error（错误）及以上`。原 `chooseOption(page, /^(error|错误)$/i, /全部|info|warn/)` 精确锚定不匹配（旧 R1 失败点）；改为 `/^error[（(]错误[）)]及以上$/i` + `selectMustContain /全部级别|info|warn/`，并**新增断言** `#logs-level` 的值 == `error`；保留原按钮回退分支；其后“level=error 只含 error 或空态”与“重置回全部级别”原断言不变（重置正则 `/^(全部|all|全部级别)$/i` 原本就能匹配 `全部级别`）。 | R2 定向 logs.spec 4/4 PASS（`logs-calibcheck3/4`）；全量 `logs.spec` 4/4 PASS |
| 3 | `logs.spec.ts` ② 关键字旧 `bootstrap` → `startup` | 同上 | 最终 RC 启动日志 `module=startup`（旧 buggy 模块 `httpx_server::bootstrap` 已不存在于任何通道）。关键字改 `startup`；**保留**：只显示匹配行（每行含 `startup`）、`matched.length>0`、`<= initialCount`、无匹配空态、清空恢复、实例筛选只显示该实例日志。**新增**：匹配行须含 `启动` 与 `就绪`（启动/就绪信息仍验证）；API `q=startup` 条目校验（全部 module=startup 或 message 含关键字）；启动/就绪条目结构化 pin：`version=="0.1.0"`、`data_dir`/`static_dir` 真值、`admin_bind` str、`admin_port` 数值 >0、`就绪` 与 `管理入口 HTTPS 监听已绑定` 的 `local_addr` 匹配 `/:\d+$/`、`TLS 材料已就绪` 的 `configured_cert/configured_key` 为 bool（精确按消息匹配，避免误伤 TLS 条目——首版我的 `/启动|就绪/` 过宽，已在 calibcheck2 暴露并修正）；计数断言按 §5.3 的 visible-key 去重口径。 | 同上 4/4 PASS（keywords 5.9 s）；全量 PASS |
| 4 | `logs.spec.ts` ③ 翻页稳定快照 + C2 计数口径 | 同上 | 新增 `stableLogTotal(admin, stableMs=1500, timeoutMs=12000)`：在读取 UI 前等待服务端**原始**日志总数静默（连续 1.5 s 不变），并在加载更多后再次等待且断言与 UI 前快照相等（`rawTotal === allAfter === stableTotalBeforeUi`）——消除实时计数噪声（属快照纪律，非产品问题）；`visibleLogKey` 同构产品 `logItemKey`；原核心断言全部保留：`firstPage.length===50`、`加载更多` 可见、点击后行数 > 首屏、前 50 行与首屏逐行相同、`after.length>firstPage.length`、表头 `已加载 N 条`；原计数断言 `after.length === min(firstPage.length+50, allAfter)` **按 PM 裁定校准为** `min(firstPage.length+50, distinctTotal)`（+ raw/distinct 记录与上述附加断言）。 | 同上 4/4 PASS；全量 PASS |

- `logs.spec.ts` 校准中间态哈希（留档）：`6B6C2C1C…`/18,377 B（①②③首版，无 C2 计数）→ `DB6323D4…`/21,320 B（C2 visible-key 计数 + 过宽字段谓词）→ `38FFC643…`/22,232 B（精确字段谓词）→ 最终 `007B13BE…`/22,648 B（仅澄清注释：监听对 1 ms 差时不折叠）。逐次 `npm run typecheck` exit 0（`typecheck*.log`、`typecheck*-summary.txt`）；最终 `analysis/logs.spec.ts.diff`（完整 diff，22,198 B）。test_logs.py 的 diff 已在 `1a69d19` 入库（`git diff HEAD -- tests/e2e/auth/test_logs.py` 为空，哈希仍 7441A2CA…）。
- **未修改**：`crates/**`、`web/**`（含 `web/out`）、`scripts/**`、`tests/common/**`、`tests/fixtures/**`、`tests/acceptance/**`、`tests/perf/**`、`docs/requirements.md`/`api-contract.md`/`config.md`/`architecture.md`/`protocol.md`/`test-plan.md`、`origin/**`、`playwright.config.ts`/`package.json`/`package-lock.json`/`tsconfig.json`、`test_logs.py` 本轮未改、旧报告/旧 artifacts 未改。除 `logs.spec.ts` 外其它 UI spec / helper 未改。

## 7. 合并 TC 与 R 结果矩阵（R2 最终；来源 `analysis/tc-matrix.md`、`analysis/r-matrix.md`、`analysis/merged-summary.json`）

**合并口径**：主责 TC 清单来自本轮 meta 重生成的 `qa-auth-coverage.json`（与旧 r3 相同：62 主责 TC、4 协作用例、57 类、19 条 Playwright spec 映射）；执行结果合并：非 UI 四套件 144 + UI 静态 Python 6 + 元测试 2 + Playwright 最终全量 41。Playwright 按 spec 文件声明的 TC 做 spec 级归并（与覆盖映射同口径，非逐断言 AC oracle）。历史运行（r0 全量 39/41、calibcheck 1–3、r1 中间 = 同行为）不并入。

### 7.1 主责 TC（62；**62 PASS / 0 FAIL**）

| TC | 需求（R） | 结果 | 执行数 | 失败数 | 分来源明细 |
|---|---|---|---:|---:|---|
| TC-A02 | R-02 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-A09 | R-09 | PASS | 5 | 0 | Python 非 UI 5 例：5P/0F |
| TC-A11 | R-11 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B01 | R-13,R-149 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-B02 | R-15 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B03 | R-16 | PASS | 7 | 0 | Python 非 UI 3 例：3P/0F；Playwright 4 例（login.spec.ts(4P/0F)）：4P/0F |
| TC-B04 | R-17 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B05 | R-18 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B06 | R-19 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B07 | R-20,R-21 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-B08 | R-22,R-23 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-B09 | R-24 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-B10 | R-25 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B11 | R-26 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-B12 | R-27 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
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
| TC-C14 | R-47 | PASS | 4 | 0 | Python 非 UI 1 例：1P/0F；Playwright 3 例（overview.spec.ts(3P/0F)）：3P/0F |
| TC-F01 | R-86,R-157 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-F02 | R-87 | PASS | 4 | 0 | Python 非 UI 4 例：4P/0F |
| TC-F03 | R-88 | PASS | 6 | 0 | Playwright 6 例（instances.spec.ts(6P/0F)）：6P/0F |
| TC-F04 | R-89,R-130 | PASS | 3 | 0 | Playwright 3 例（config.spec.ts(3P/0F)）：3P/0F |
| TC-F05 | R-90 | PASS | 7 | 0 | Python 非 UI 4 例：4P/0F；Playwright 3 例（config.spec.ts(3P/0F)）：3P/0F |
| TC-F06 | R-91 | PASS | 7 | 0 | Python 非 UI 4 例：4P/0F；Playwright 3 例（config.spec.ts(3P/0F)）：3P/0F |
| TC-F07 | R-92 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-F08 | R-93 | PASS | 8 | 0 | Python 非 UI 2 例：2P/0F；Playwright 6 例（instances.spec.ts(6P/0F)）：6P/0F |
| TC-F09 | R-94 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-F10 | R-96 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-F11 | R-98 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-H01 | R-113 | PASS | 6 | 0 | Python 非 UI 6 例：6P/0F |
| TC-H02 | R-114 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-H03 | R-116 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-H04 | R-117 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-I01 | R-118 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-I02 | R-119 | PASS | 2 | 0 | Python 非 UI 2 例：2P/0F |
| TC-I03 | R-97,R-120 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-I04 | R-121 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-I05 | R-122 | PASS | 1 | 0 | Python 非 UI 1 例：1P/0F |
| TC-I06 | R-123 | PASS | 3 | 0 | Python 非 UI 3 例：3P/0F |
| TC-J01 | R-124 | PASS | 4 | 0 | Python UI 静态 3 例：3P/0F；Playwright 1 例（static.spec.ts(1P/0F)）：1P/0F |
| TC-J02 | R-125 | PASS | 4 | 0 | Playwright 4 例（login.spec.ts(4P/0F)）：4P/0F |
| TC-J03 | R-126 | PASS | 3 | 0 | Playwright 3 例（session.spec.ts(3P/0F)）：3P/0F |
| TC-J04 | R-127 | PASS | 3 | 0 | Playwright 3 例（overview.spec.ts(3P/0F)）：3P/0F |
| TC-J05 | R-128 | PASS | 6 | 0 | Playwright 6 例（instances.spec.ts(6P/0F)）：6P/0F |
| TC-J06 | R-129 | PASS | 6 | 0 | Playwright 6 例（instances.spec.ts(6P/0F)）：6P/0F |
| TC-J07 | R-131 | PASS | 3 | 0 | Playwright 3 例（metrics.spec.ts(3P/0F)）：3P/0F |
| TC-J08 | R-132 | PASS | 4 | 0 | Playwright 4 例（logs.spec.ts(4P/0F)）：4P/0F |
| TC-J09 | R-133 | PASS | 3 | 0 | Playwright 3 例（audit.spec.ts(3P/0F)）：3P/0F |
| TC-J10 | R-134 | PASS | 3 | 0 | Playwright 3 例（bans.spec.ts(3P/0F)）：3P/0F |
| TC-J11 | R-135,R-159 | PASS | 11 | 0 | Playwright 11 例（a11y.spec.ts(3P/0F), robustness.spec.ts(5P/0F), session.spec.ts(3P/0F)）：11P/0F |
| TC-J12 | R-136 | PASS | 2 | 0 | Python UI 静态 2 例：2P/0F |

**非主责但实际执行（均 PASS）**：`QA-COVERAGE`（2 例：meta 1P + auth 1P）、`UI-INVENTORY`（2 例：meta 1P + ui 静态 1P）、`SEC-ADMIN`（R-19,R-138,R-139；6 例 6P）、`TC-C15`（R-48；1 例 1P）、`TC-K07`（R-14,R-115；2 例 2P）。

### 7.2 需求 R（结果中出现的并集，78；**78 PASS / 0 FAIL**）

| 需求 | 结果 | 通过数 | 失败数 | 需求 | 结果 | 通过数 | 失败数 |
|---|---|---:|---:|---|---|---:|---:|
| R-02 | PASS | 2 | 0 | R-94 | PASS | 1 | 0 |
| R-05 | PASS | 4 | 0 | R-96 | PASS | 3 | 0 |
| R-09 | PASS | 5 | 0 | R-97 | PASS | 3 | 0 |
| R-11 | PASS | 3 | 0 | R-98 | PASS | 3 | 0 |
| R-12 | PASS | 3 | 0 | R-105 | PASS | 3 | 0 |
| R-13 | PASS | 3 | 0 | R-113 | PASS | 6 | 0 |
| R-14 | PASS | 2 | 0 | R-114 | PASS | 1 | 0 |
| R-15 | PASS | 4 | 0 | R-115 | PASS | 2 | 0 |
| R-16 | PASS | 3 | 0 | R-116 | PASS | 2 | 0 |
| R-17 | PASS | 4 | 0 | R-117 | PASS | 1 | 0 |
| R-18 | PASS | 4 | 0 | R-118 | PASS | 3 | 0 |
| R-19 | PASS | 10 | 0 | R-119 | PASS | 2 | 0 |
| R-20 | PASS | 3 | 0 | R-120 | PASS | 3 | 0 |
| R-21 | PASS | 3 | 0 | R-121 | PASS | 1 | 0 |
| R-22 | PASS | 4 | 0 | R-122 | PASS | 1 | 0 |
| R-23 | PASS | 3 | 0 | R-123 | PASS | 3 | 0 |
| R-24 | PASS | 3 | 0 | R-124 | PASS | 4 | 0 |
| R-25 | PASS | 2 | 0 | R-125 | PASS | 4 | 0 |
| R-26 | PASS | 2 | 0 | R-126 | PASS | 3 | 0 |
| R-27 | PASS | 4 | 0 | R-127 | PASS | 3 | 0 |
| R-28 | PASS | 5 | 0 | R-128 | PASS | 6 | 0 |
| R-29 | PASS | 5 | 0 | R-129 | PASS | 6 | 0 |
| R-30 | PASS | 2 | 0 | R-130 | PASS | 3 | 0 |
| R-31 | PASS | 1 | 0 | R-131 | PASS | 3 | 0 |
| R-32 | PASS | 5 | 0 | R-132 | PASS | 4 | 0 |
| R-33 | PASS | 3 | 0 | R-133 | PASS | 3 | 0 |
| R-34 | PASS | 3 | 0 | R-134 | PASS | 3 | 0 |
| R-35 | PASS | 3 | 0 | R-135 | PASS | 8 | 0 |
| R-36 | PASS | 3 | 0 | R-136 | PASS | 2 | 0 |
| R-37 | PASS | 3 | 0 | R-138 | PASS | 6 | 0 |
| R-38 | PASS | 2 | 0 | R-139 | PASS | 6 | 0 |
| R-42 | PASS | 1 | 0 | R-149 | PASS | 6 | 0 |
| R-43 | PASS | 1 | 0 | R-157 | PASS | 3 | 0 |
| R-47 | PASS | 4 | 0 | R-159 | PASS | 8 | 0 |
| R-48 | PASS | 1 | 0 | — | — | — | — |
| R-51 | PASS | 3 | 0 | — | — | — | — |
| R-86 | PASS | 3 | 0 | — | — | — | — |
| R-87 | PASS | 4 | 0 | — | — | — | — |
| R-88 | PASS | 6 | 0 | — | — | — | — |
| R-89 | PASS | 3 | 0 | — | — | — | — |
| R-90 | PASS | 4 | 0 | — | — | — | — |
| R-91 | PASS | 4 | 0 | — | — | — | — |
| R-92 | PASS | 3 | 0 | — | — | — | — |
| R-93 | PASS | 8 | 0 | — | — | — | — |

（完整 78 行按 r-matrix.md 顺序：R-02…R-159 全部 PASS；上表为双列排版，数值与 `analysis/r-matrix.md` 逐项一致。旧 RC FAIL 的 9 个 R：R-90 现 4P/0F、R-97 3P/0F、R-113 6P/0F、R-114 1P/0F、R-116 2P/0F、R-117 1P/0F、R-120 3P/0F、R-122 1P/0F、R-132 4P/0F；R1 C1 涉及的 R-115 现 2P/0F、R-14 2P/0F。）

## 8. 与旧 RC / R1 的对照（旧→R2）

| 套件 / 指标 | t113 旧冻结 RC（server `c280…` / client `7a05…`） | R1 旧最终 RC（server `6578fa3a…` / client `1dd2ce4a…`；t138 停止，作废） | **R2 新最终 RC（server `6578fa3a…` / client `bfea9af0…`）** |
|---|---|---|---|
| auth | 81/89（D01×4、D02、D03、D04×2 共 8 FAIL） | 87/89（校准前；2 FAIL 为 QA 断言口径）→ 89/89（test_logs.py 校准后 r1） | **89/89 PASS** |
| config | 28/29（D05 1 FAIL） | 29/29 | **29/29 PASS** |
| instances | 18/18 | 18/18 | **18/18 PASS** |
| security | 8/8 | **7/8**（C1：TC-K07 连字符令牌） | **8/8 PASS**（+ §5.2 专项真机验证） |
| 非 UI 合计 | 135/144（9 FAIL） | 143/144（1 FAIL：C1） | **144/144 PASS / 0 FAIL / 0 SKIP** |
| UI 静态 Python | 6/6（首跑 4/6、重跑 5/6 历史保留） | 6/6 | **6/6 PASS** |
| 元测试 | 2/2 | 2/2 | **2/2 PASS** |
| Playwright 全量 | 40/41（D01：`logs.spec` TC-J08 登录失败 warn 行） | **38/41**（3 个 `logs.spec` FAIL：level 选项旧正则、旧关键字 `bootstrap`、77 vs 78 去重计数） | **41/41 PASS**（0 FAIL/0 SKIP/0 flaky，exit 0） |
| 主责 TC 62 / R 78 | 54 PASS/8 FAIL；69 PASS/9 FAIL | 61/1 FAIL（TC-J08）；75/3 FAIL（R-14、R-115、R-132） | **62/62 PASS；78/78 PASS** |
| 真实产品缺陷 | D01–D05（5 个） | D01–D05 均消除；新发现 **QA-AUTH-C1**（真实 CLI 缺陷；R1 未含修复） | **无未解决产品缺陷**；C1 已修并复验；**QA-AUTH-C2 low observation accepted/deferred（非阻塞）** |
| 结论 | 未通过（产品缺陷） | 未通过/作废（C1 被取代，t138 failed） | **全通过（QA-AUTH 范围）** |

- 旧 t113 的 9 个非 UI 失败 + 1 个 UI 失败在 R1 上已全部消除（除 R1 新发现 C1 外）；R2 在 C1 修复后 144/144 + 41/41。
- 时间线：旧冻结 RC（c280…）→ t113 QA（D01–D05）→ 修复/重建（server 6578fa3a… + client 1dd2ce4a…，R1）→ t138 QA（143/144、38/41；发现 C1）→ t144/t145 修复/评审 → t146 重建（client bfea9af0…）/t147 冻结（R2）→ **t148（本报告）144/144 + 6/6 + 2/2 + 41/41**。

## 9. 环境限制、未覆盖与偏差（透明披露）

1. **Windows 排除端口段（环境限制，同旧报告）**：`netsh interface ipv4/ipv6 show excludedportrange protocol=tcp`（`analysis/port-exclusions.txt`）仍含 `9368–9467`（含默认 `adminPort=9443`），绑定 9443 会 `WSAEACCES 10013`。TC-F02 “零配置字面默认 9443 绑定”无法本机直接执行；沿用 QA 等价夹具：`server.json` 预置 15 个契约默认值、仅 `adminPort=<leased free port>` 且不带 CLI 端口覆盖启动，验证零配置默认值/生效模式/`pendingRestart` 空；另有断言：全新 dataDir 仅 `--admin-port` 覆盖时 `values.adminPort` 仍持久化默认 9443（CLI 不回写）。**字面 9443 的真实绑定未由本套件在本机执行**；其余启动/热生效/重启字段真实执行。
2. **存储写失败注入（等价方式）**：常驻写入句柄所在文件 `icacls /deny` 无效，审计/日志写失败用例用 `qa_support.py` 的 `LockFileEx` 强制字节区间锁使写入真实失败；实测 login/config/instance 返回 500 `INTERNAL_ERROR` 且无 Cookie、恢复后成功、日志写失败不破坏服务。不可写 dataDir 启动失败用例仍用 ACL 并在 `finally` 恢复。不是 skip、不放宽断言。
3. **实例端口占位夹具**：按最终服务端“单 `[::]:port` 双栈 / IPv4 回退”语义，用双栈通配 + IPv4 通配占位以稳定触发端口冲突；非产品改动。
4. **浏览器范围**：仅系统 Edge 159（msedge 通道）、1366×768（a11y 另测 1440×900）、zh-CN；未测 Chrome/Firefox/Safari/移动端/真实公网 CA（自签 + `ignoreHTTPSErrors`）。串行 1 worker、`retries: 0`；trace/截图仅失败保留、video off。本轮全量 0 失败 → 无失败截图/trace 生成（`playwright-test-results/` 仅 `.last-run.json`）。
5. **security 随机令牌 vs C1 确定性验证**：本轮 security 的随机 tunnelToken 以 `ca` 开头，`test_secret_markers_never_appear_on_any_surface` 的 PASS 不单独覆盖连字符场景；C1 由 §5.2 的专项真机验证（真实 R2 server/client、`--token -Cfn9umm…` 空格形式、PATCH 令牌、连接 0.157 s、代理 200、负向控制 exit 4）确定性覆盖；t147 TSE 真机 Run D（38/38）亦独立覆盖。
6. **QA-AUTH-C2（accepted low observation）**：见 §5.3。非阻塞、不改产品、不重建 R2；已按 PM 授权在 `logs.spec.ts` 中显式校准期望计数并记录 raw/distinct 推导；可选 follow-up（日志表展示 `local_addr` 或同页保留两条）由 PM 决定。
7. **并发/环境**：qa-proxy2（t149）全程让行（02:45 起至本任务结束未运行其 QA-PROXY 套件/性能负载；其预检仅零负载读快照）；除 `npm ci`/`typecheck` 及定向/全量 Playwright、非 UI 套件外无其它测试/构建运行；运行期间他人仅做 git 提交（§1.1）与写 PM 裁定文档，无构建/测试并发。两次全量 Playwright（41/41）与定向 4/4 均在独占机器上完成。
8. **未覆盖/不属本任务**：qa-proxy 负责的数据面（协议/代理语义/目标错误/流控/SSE 等）、TSE 的 Java 差分/性能/验收/Docker；修复后的 R2 由 TSE t147 全量验证（本报告仅 QA-AUTH 范围）。`tests/e2e/proxy`、`tests/e2e/restart`、`tests/perf` 不在本任务范围。
9. **证据保留策略**：`tests/artifacts/qa-auth-final-r2-20261222/**` 及兄弟 `qa-auth-final-r2-20261222-logs-calibcheck{,2,3,4}/` 下 dataDir/ui-data/ui-logs/失败产物为证据保留；OS 临时目录中 Playwright 浏览器 profile 随运行结束自动清理；用户原有 Edge（root PID 2832）非本任务所有，未触碰。

## 10. 清理与交付卫生

- **运行前后核验**：`analysis/env-rc-before.txt`（02:45:22）与 `analysis/env-rc-after.txt`（03:15:52 初版、03:23:39 终版）关键行逐项一致：release server/client 大小+mtime+SHA-256、`web/out` 65/1,087,962 B/aggregate `d6ca7513…`、`origin` CLEAN `d64ae14…`、`Cargo.lock`/`Cargo.toml`/README/Playwright 配置与锁文件哈希。`git -C D:\proxy\origin status --porcelain` 0 行。
- **进程清理**：本任务 4 个后台 job（`pwsh-417c0b2aa4864de9` 非 UI 串行；`pwsh-96db5226d27f4360` 全量 r0；`pwsh-cfd7ad67e84c4bbf` 全量 r1；`pwsh-6376e5d1302f427e` 最终全量）均已 completed；结束复核 `httpx-server.exe` 0、`httpx-client.exe` 0、`python.exe` 0、`cargo.exe`/`rustc.exe` 0、自启 `msedge`（playwright profile）0；仅用户原有 Edge root PID 2832 等与其它成员应用进程（Codex 宿主、phone-bridge）未触碰。C1 专项验证的自起 server/client/target 均在 `finally` 正常终止（`result.json`：clientExit 1、serverExit 1 为 terminate 后退出码，进程已退出）。
- **写范围（仅 inScope）**：`tests/artifacts/qa-auth-final-r2-20261222/**`（新 run-id 证据 + `analysis/` 脚本与记录）、兄弟 `tests/artifacts/qa-auth-final-r2-20261222-logs-calibcheck{,2,3,4}/`（定向 Playwright 运行的 ui-data/ui-logs/ui）、`tests/e2e/ui/playwright/specs/logs.spec.ts`（校准，未提交）、`docs/reports/qa-auth-final-r2-retest-report.md`（本文件）、`tests/e2e/auth/QA_AUTH_COVERAGE.md`（仅追加 §9 新最终 RC 节）。`tests/e2e/auth/test_logs.py` 的校准为 t138 已保存改动（本轮未改、已随 `1a69d19` 入库）。未改生产 `crates/**`、`web/**`、`scripts/**`、根 `Cargo.*`、`tests/common/**`、`tests/fixtures/**`、`tests/acceptance/**`、契约文档、`origin/**`、`target/release/**`、旧报告/旧 artifacts。未执行任何 git 写操作（提交均为他人）。
- **失败/中间证据保留**：`playwright-r0-pre-c2-test-results/`（2 个失败目录：error-context/截图/trace）、`logs-calibcheck-test-results/`（2 失败）、`logs-calibcheck2-test-results/`（1 失败）、`playwright-r0-pre-c2-*`、`logs-calibcheck{,2,3,4}.{json,log}` 与 `*-exitcode.txt` 均原样保留，未删除/改写。
- **证据清单**：`analysis/evidence-sha256.txt`（本 run 目录所有文件的 SHA-256/大小/相对路径，最终生成于报告/覆盖更新之后；见清单头部与末尾）；`analysis/qa-test-assets.sha256`（40 个 QA 源文件）；`analysis/web-out-files.sha256`（65 行）；`analysis/logs.spec.ts.diff`（最终 diff）；`analysis/{tc-matrix.md,r-matrix.md,merged-summary.json}`。

## 11. 证据索引（相对 `D:\proxy\new\tests\artifacts\qa-auth-final-r2-20261222\`）

| 证据 | 路径 |
|---|---|
| RC/环境 before/after | `analysis/env-rc-before.{txt,json}`、`analysis/env-rc-after.{txt,json}`、`analysis/web-out-files.sha256`、`analysis/port-exclusions.txt`、`analysis/qa-test-assets.sha256`、`analysis/evidence-sha256.txt` |
| 非 UI 最终结果/日志/退出码 | `auth-runner-results.json`、`auth-runner.log`、`auth-runner-exitcode.txt`；`config-*`、`instances-*`、`security-*`；`nonui-exitcodes.txt`；逐用例 `qa-auth-final-r2-20261222-{auth,config,instances,security,ui,meta}/test_*/`（含 server stdout/stderr、dataDir、server.log 等） |
| UI 静态/元 | `ui-runner-results.json`、`ui-runner.log`、`ui-runner-exitcode.txt`；`meta-runner-results.json`、`meta-runner.log`、`meta-runner-exitcode.txt`；覆盖 JSON `qa-auth-final-r2-20261222-meta/test_every_assigned_tc_maps_to_a_non_empty_test_class/qa-auth-coverage.json` |
| 前置/类型检查 | `npm-ci.log`、`npm-ci-summary.txt`、`typecheck.log`、`typecheck-summary.txt`、`typecheck-after-logs-spec-calibration*`、`typecheck-after-c2-calibration*`、`typecheck-after-c2-v2-calibration*`、`typecheck-final*` |
| Playwright 最终全量 | `playwright-results.json`（58,719 B）、`playwright-runner.log`、`playwright-exitcode.txt`、`playwright-test-results/`（仅 `.last-run.json`）、`ui-data/`、`ui-logs/`、`ui/` |
| Playwright 历史运行 | `playwright-r0-pre-c2-{results.json,runner.log,exitcode.txt,test-results/}`；`playwright-r1-pre-comment-clarification-{results.json,runner.log,exitcode.txt,test-results/}`；`logs-calibcheck{,2,3,4}.json/.log`、`*-exitcode.txt`、`logs-calibcheck{,2,3,4}-test-results/`（及兄弟 `..\qa-auth-final-r2-20261222-logs-calibcheck{,2,3,4}\` 的 ui-data/ui-logs/ui） |
| C1 专项真机验证 | `analysis/c1-leading-hyphen-token-verify.py`、`analysis/c1-leading-hyphen-token-verify/{result.json,summary.txt,api-logs.json,server.stdout.log,server.stderr.log,client.stdout.log,client.stderr.log,server-data/**}` |
| 合并矩阵/分析脚本 | `analysis/merged-matrix.py`、`analysis/{tc-matrix.md,r-matrix.md,merged-summary.json}`、`analysis/capture-env.py`、`analysis/logs.spec.ts.diff` |
| 被校准的 QA 源文件 | `tests/e2e/auth/test_logs.py`（`7441A2CA…`，t138，入库 `1a69d19`）、`tests/e2e/ui/playwright/specs/logs.spec.ts`（`007B13BE…`，本任务，未提交）；git HEAD 版本为校准前原件（`logs.spec.ts` `75B4B6AE…`） |
| 相关历史（只读引用） | `..\qa-auth-final-rc-20261222\analysis\t138-stopped-status.md`（R1 停点）、`..\qa-auth-final-20261221-r2/`、`..\qa-auth-final-20261221-r3/`、`docs\reports\qa-auth-report.md`、`docs\reviews\qa-auth-c2-logs-dedupe-pm-ruling.md` |

## 12. 复现要点（重放请换新 run-id/新 artifacts 目录，避免覆盖本证据）

- 见 §2 命令块。非 UI `auth` 必须带 `--run-ban-long` 才执行 2 个真实 60s 用例；`config/instances/security/ui` 同名式样。Playwright 需先 `npm ci`（锁文件不变）、`npm run typecheck`，并设 `HTTPX_RUN_ID=qa-auth-final-r2-20261222`、`HTTPX_ARTIFACTS_DIR=D:\proxy\new\tests\artifacts`、`PLAYWRIGHT_JSON_OUTPUT=<run>\playwright-results.json`；最终结果要求 `unexpected=0, skipped=0, flaky=0`。
- 判断 R2 身份：server `6578fa3a…`（非旧 `c280…`）、client `bfea9af0…`（非旧 `7a05…`/R1 `1dd2ce4a…`）、web/out aggregate `d6ca7513…`。
- C1 复验：`python tests\artifacts\qa-auth-final-r2-20261222\analysis\c1-leading-hyphen-token-verify.py` → `VERDICT= PASS`（真实 release server/client）。
- 合并矩阵：`python tests\artifacts\qa-auth-final-r2-20261222\analysis\merged-matrix.py`。

---

**报告结论**：在 C1 修复后重建并冻结的新最终 RC（R2：server `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881` / 10,036,736 B / 01:05:31.305；client `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32` / 5,807,104 B / 02:23:51.343；web/out 65 files/1,087,962 B；origin clean `d64ae14…`）上，WP-QA-AUTH 全量真实复测完成：**非 UI 144/144 PASS（0 FAIL / 0 SKIP / 0 ERROR，p0 88/88）；UI 静态 Python 6/6、元测试 2/2；Playwright 全量 41/41 PASS（12 specs，0 FAIL / 0 SKIP / 0 flaky，exit 0）；62/62 主责 TC、78/78 R PASS。** 旧 RC 的 D01–D05（9+1 失败）与 R1 的 QA-AUTH-C1 全部消除并实测验证；仅 QA-AUTH-C2 记为 **PM accepted/deferred low observation（非阻塞，不改产品）**。**结论：全通过（QA-AUTH 范围，无未解决产品缺陷、无 findings 阻塞项）**；供 TSE 汇总与 PM 最终验收。本报告不修改任何生产代码/前端/契约/origin/release；证据链见 §11。

*（qa-auth3 汇总；2026-12-22 03:2x +08:00）*