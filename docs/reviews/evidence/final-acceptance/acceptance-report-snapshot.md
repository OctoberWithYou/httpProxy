# httpProxy Rust 重写 + Next.js 管理前端 — 项目最终验收报告（TSE 签署，签 2）

| 项目 | 内容 |
|---|---|
| 报告性质 | **项目最终验收报告**（`docs/acceptance-report.md`；TSE 汇总/签署；供 SE 终审 t155 与 PM 最终验收签署，配 `docs/reviews/final-signoff.md` 三签页） |
| 编写/签署 | **TSE（`tse2`）**，任务 `t154`（attempt 1），2026-12-22（Asia/Shanghai +08:00） |
| 最终验收对象 | **R2 最终 RC**（C1 修复后；PM 三签冻结）：release server `6578fa3a…`（10,036,736B）/ client `bfea9af0…`（5,807,104B）/ `web/out` 65 文件 1,087,962B/aggregate `d6ca7513…`；发布版本 **`httpx 0.1.0`**；803 文件源码/资源快照 aggregate `92a9bf9d…`；`origin` clean `d64ae14ab4fcba4422797012d37c149a50881614` |
| 结论（TSE 签 2） | **TSE 验证 `passed`**：验收矩阵 **R-01…R-144 共 144 条全部有结论 — 144 PASS / 0 FAIL / 0 未验证**（P0 62/62、P1 77/77、P2 5/5 均 PASS，其中带边界说明者见 §3/§6）；**无未关闭 blocker / high / medium findings**；R-161 Java 差分强制门禁 **PASSED**（t151 TSE passed + t152 SE pass + PM JD-05 approved）；QA-AUTH / QA-PROXY R2 全量复测全绿；Docker 隔离网段首次真实 E2E **真实 PASS**；质量门禁全 exit0。**SE 最终审查（t155）与 PM 最终验收签署仍 pending — 三签齐全前不得称"项目最终验收通过"**（本报告仅完成 TSE 签 2）。 |
| 引用 | `docs/requirements.md`（R-01…R-160 基线，未改）、`docs/test-plan.md` §7 验收矩阵（144 首版行 + 16 边界行）与 §8.12/§4.10、`docs/quality-gate.md` v1.0、`docs/reports/*`、`docs/reviews/*`、`docs/reviews/review-log.md`、`docs/reviews/evidence/final-acceptance/**` |
| 报告生成时点状态 | `new/` HEAD `0b83e63827a04bf0dd2dd257eca5e8e4a5c19809`（TSE 只读核对时）；`origin` HEAD `d64ae14…` clean；release 两二进制与 `web/out`、`crates/**`（aggregate `1b4b4eaa…`）、`scripts/**`（`b9a741c4…`）与 R2 冻结一致（R2 之后仅 `tests/**` QA 校准/文档/证据变化，见 §1.4） |

## 0. 最终结论摘要（置顶）

- **最终版本**：R2 最终 RC — `target/release/httpx-server.exe` **10,036,736B** / mtime `2026-12-22T01:05:31.305+08:00` / SHA-256 **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`**；`target/release/httpx-client.exe` **5,807,104B** / mtime `2026-12-22T02:23:51.343+08:00` / SHA-256 **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（含 QA-AUTH-C1 修复；旧 R1 `1dd2ce4a…` 已被取代/作废）；`web/out` **65 文件 / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`**；发布版本 **0.1.0**；全量源码/资源快照 **803 文件 / 56,223,145B / aggregate `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`**（TSE t147 冻结，四重快照无漂移）。
- **验收矩阵**：**R-01…R-144 = 144/144 有结论且 PASS**（P0 62/62、P1 77/77、P2 5/5；0 FAIL、0 未验证）；覆盖来源：QA-AUTH R2 78 R（其中 ≤144 为 75，全部 PASS）/ QA-PROXY R2（≤144 为 54，全部 PASS，含与 QA-AUTH 重叠 2 项 R-48、R-105）/ TSE 自有 17 项（R-01/03/04/06/07/08/10/107/108/109/110/137/140/141/142/143/144；由 TSE 各 WP 验证记录、R2 门禁/真实 E2E、WP-04 指标记录、性能基线等支撑）。逐条见 §3。
- **质量门禁（R2 冻结快照上，TSE 串行独占复跑，全 exit0）**：`test --workspace` **39 套件 360 passed / 0 failed / 0 ignored**（206.09s；含 t144 新增 3 单测 + `tests/cli_hyphen_token.rs` 2 集成）；`build --release --locked` no-op（2.06s，哈希不变）；官方 `smoke.ps1` exit0（4.15s，SMOKE OK）；release 副本 smoke exit0（3.07s，SMOKE OK，真实 R2 release server/client）；`verify.ps1` exit0（246.46s；40 result 行 363 passed=360+3；含 fmt/clippy `-D warnings`/check/test + F-01/F-02 回归）；`doc --workspace --no-deps` exit0（20.23s）；全日志 0 warning/0 error；运行后无 httpx/cargo/rustc 残留。
- **真实 release 端到端（TSE t147，C1 真机 + 全量回归）**：**381/381 checks PASS**（A/B/C 旧 343 项逐字未改重跑 PASS + Run D C1 真机 38 项 PASS；4 个全新 data-dir；57.1s）：`httpx-client --token -Cfn9…`（43 字符、以 `-` 开头）空格形式真实连接 `connectedClients=1`、HTTPS 代理 200 正确体；`--token=`/env 均可用；`--` 开头 43 字符令牌可用；`--token --target` 等非法用法 exit 4；D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02、IPv4+IPv6、令牌轮换、真实 CTRL_C_EVENT 优雅关闭 1.539s/在途 200/端口释放/审计落盘 全部 PASS。
- **QA-AUTH R2 全量复测（t148）**：非 UI **144/144**（auth 89 + config 29 + instances 18 + security 8；0 FAIL/0 ERROR/0 SKIP；p0 88/88）；UI 静态 Python **6/6**、元测试 **2/2**、Playwright 系统 Edge **41/41**（12 specs，0 unexpected/skipped/flaky/errors）；合并 **主责 TC 62/62、R 78/78**；旧 RC 的 D01–D05 失败全部消除；QA-AUTH-C1 真机专项 PASS；报告 59,866B/`f6c89b66…`。
- **QA-PROXY R2 全量复测（t149）**：**129/129 PASS**（0 FAIL/0 SKIP/0 ERROR；58/58 TC；62/62 类；17 文件；unittest 830.097s / wall 831.74s，exit0；p0 44/44、p1 78/78、p2 5/5）；旧 t114 3 FAIL 方法全部 PASS；新增/修正热字段、阶段边界、负向全 PASS；性能参考独立基线 exit0 31.44s，`functionalOk=True`、`referenceAllMet=True`（全量内 TC-K01 亦 PASS）；报告 47,813B/`14030430…`。
- **Java 差分 E2E 强制门禁（R-161 / JD-05，R2 正式重跑 t151）**：run **`final-20261222-r2-0410-tse2`**（04:07:07–04:13:34，387.0s，exit0；最终模式 `isFinal=true/formalE2EExecuted=true/preliminary=false/notFinal=false`）：**45/45、9 类，CONSISTENT=34 / INTENTIONAL_DIFFERENCE=11 / REGRESSION=0 / NOT_RUN=0 / BLOCKED(ENV)=0**；11 项均既有批准码（引用 6 个；rust_expect 45/45 满足、rust_violations=[]、missing_facts=[]）；echo 三例按 SE t106 方案 A 7 字段 CONSISTENT；10 个严格 raw `body_sha256` 例双侧相等；**TSE 签 2 passed（t151）+ SE 独立复核 pass（t152，29,024B/`75706f7d…`）+ PM JD-05 最终门禁 approved（`java-diff-r2-pm-jd05-gate.md` 7,388B/`6036d1dc…`）→ 门禁 PASSED**；报告 45,629B/`634aafd6…`；证据 299 文件/1,134,542B（manifest 298/298 通过）。
- **Docker 隔离网段 E2E 首次真实执行（OPEN-19，t153）**：run **`final-20261222-r2-docker-tse2`**（04:22:27–04:28:50，383.4s，exit0）；Docker Engine 29.10.2 / Docker Desktop 4.103.0 / Compose v5.8.1；真实 `compose up -d --build` rc=0（343s；容器内 cargo release 3m35s），实际镜像 `httpx-e2e-rust:local` `sha256:ac9c53c2…`（153,467,098B）、`httpx-e2e-tools:local` `sha256:e6ed4774…`（177,621,139B）；**DOCKER-01 cross / DOCKER-02 disconnect / DOCKER-03 multi / DOCKER-04 ban 全部真实 PASS（4/4 场景、18/18 子检查；0 FAIL/0 SKIP/0 BLOCKED）**；7 服务/5 internal 网络/无宿主端口/无 privileged/docker.sock；`cleanup.clean=true`（无遗留容器/网络/卷/临时 `.env`、无自有进程）；报告 24,621B/`adc3a421…`；证据 40 文件/272,924B。
- **缺陷/风险**：D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02、F-129-01、F-133-01、**QA-AUTH-C1** 等全部产品/测试缺陷 **closed**；**无未关闭 blocker / high / medium**；QA-AUTH-C2 为 **PM 裁定 accepted/deferred 的 low observation**（日志页可见内容键去重；不改产品、不重建 R2；理由/证据/可选后续见 §5.3）；另有 low/info 级观察项非阻断。QA 自有测试校准（`test_logs.py`、`logs.spec.ts`、K07 `enable_fast_metrics` 等）均在 QA 测试侧、原失败证据保留、不弱化不跳过，**不改变 R2 release/产品源码**（见 §5.4）。
- **三签状态**：**TSE 签 2：`passed`**（本报告 + `docs/reviews/final-signoff.md` §3）；**SE 最终审查（t155）：pending**；**PM 最终验收签署（签 3）：pending**。最终验收 = 三签齐全 + Java 门禁无 REGRESSION/NOT_RUN/BLOCKED；**目前仅完成 TSE 签 2，不得宣称项目最终验收通过**。
- **历史边界**：旧旧 RC（`c280bff6…`/`7a05a699…`，t112 Java 旧结果）、旧 R1 RC（`6578fa3a…`/`1dd2ce4a…`，因 QA-AUTH-C1 被取代）及其 QA/Java/Docker 旧结果/旧报告/旧 artifacts **历史保留不改写，但不再用于最终判定**；最终验收以 R2 冻结身份为准。

## 1. 最终版本、环境与冻结身份

### 1.1 环境 / 版本

| 项 | 值 | 证据 |
|---|---|---|
| OS | Windows 11 x64（runner metadata `win32 Windows_NT`）；本机 Docker Desktop 4.103.0 (249122) / Linux 容器 x86_64 | t151 `java-diff-results.json.metadata.environment`；`docs/reports/docker-e2e-report.md` §1 |
| Rust 工具链 | cargo/rustc **1.100.1**（`cargo 1.100.1 (3acc79c0c 2026-11-05)`）；`scripts\cargo.ps1` 固定工具链 | `evidence/t147-final-rc-r2/logs/verify-ps1.out.log`（F-01 tail） |
| Python / Node / Java | Python **3.13.15**；Node **v24.13.0**；Java **21.0.8**（Oracle GraalVM JDK 21.0.8；javac 21.0.8；旧 Java 对照用） | t151 metadata；t147 gates logs |
| Docker | Docker Engine **29.10.2** / Docker Compose **v5.8.1**（Linux 容器，8 CPU，8,300,138,496B 内存，overlayfs） | `docs/reports/docker-e2e-report.md` §1；`evidence/docker-e2e/final-20261222-r2-docker-tse2/docker-env.json` |
| 发布版本 | `httpx-server 0.1.0` / `httpx-client 0.1.0` / `/api/health` → `{"status":"ok","version":"0.1.0"}`；crate/包版本 0.1.0 | t147 §2.1/§5；t151/t153 报告 |

### 1.2 R2 最终 RC 冻结身份（PM 三签冻结；TSE t147 冻结验证）

| 对象 | 大小 / mtime | SHA-256 / aggregate |
|---|---|---|
| `target/release/httpx-server.exe` | 10,036,736B / 2026-12-22T01:05:31.305+08:00 | **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`** |
| `target/release/httpx-client.exe` | 5,807,104B / 2026-12-22T02:23:51.343+08:00 | **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`** |
| `web/out/**`（静态导出） | 65 文件 / 1,087,962B | **`d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`** |
| 全量快照（803 文件 / 56,223,145B） | crates 97/2,406,108B；root 6/107,574B；scripts 3/20,881B；web/src+配置/锁 59/706,609B；tests 源码 573/51,894,011B；web/out 65/1,087,962B | **all `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`**；crates `1b4b4eaa…`、root `f4540215…`、scripts `b9a741c4…`、web_src_config `9d9d37b0…`、tests_src `5fe4eb71…`、web_out `d6ca7513…` |
| 关键根/资产文件 | `Cargo.toml` 4,214B、`Cargo.lock` 56,651B、`README.md` 43,350B、`rust-toolchain.toml` 285B、`.dockerignore` 2,538B；`web/package.json` 673B、`web/package-lock.json` 219,808B、`web/next.config.ts` 388B | `Cargo.toml e9e5cf77…`、`Cargo.lock 533503b7…`、`README a29eb2ca…`、`rust-toolchain 708f6f8b…`、`.dockerignore 396673fa…`、`web/package.json 02b8f156…`、`web/package-lock.json 1f29a880…`、`web/next.config.ts bd6e55bd…` |
| `origin` | HEAD `d64ae14ab4fcba4422797012d37c149a50881614`，status/diff 空 | TSE t147/t151/t153 before/after/final origin guards CLEAN；`origin_guard.py` exit0 |

- R2 取代关系：R2（client **`bfea9af0…`**，C1 修复后）取代 t137 冻结的 R1（client `1dd2ce4a…`）与更早旧旧 RC（server `c280bff6…`/client `7a05a699…`，t112 Java 旧结果）；旧记录/旧报告/旧证据保留不改写。**R2 为 PM 三签冻结的最终 RC，本报告全部最终结论以 R2 为准**。
- 关键验证/评审记录：TSE R2 最终验证 `wp11-server-final-rc-r2-tse-verification.md` **45,583B / `3bd08d589795753c53ca754e8bfbf57a7d929fde21652370ea0abbe813e57716`**（t147；磁盘实值，含后续签署追加）；SE R2 复核 `wp11-server-final-rc-r2-se-review.md` **34,542B / `6524d72cc11ddc787c5bfc5bbe6b20b2020b1066f38436980cb7c9acd7b1cfff`**（pass）；C1 修复 SE 复核 `wp11-qa-auth-c1-cli-token-se-review.md` 30,861B；PM HOLD/C1 记录见 `review-log.md`。

### 1.3 质量门禁（R2 冻结快照；TSE 串行独占实测）

| 步骤 | 命令 | exit | 耗时 | 结果 |
|---|---|---|---|---|
| 全量运行时 | `scripts\cargo.ps1 test --workspace` | 0 | 206.09s | **39 套件 360 passed / 0 failed / 0 ignored**（t137 355 + t144 新 5：cli::tests 3 单测 + `tests/cli_hyphen_token.rs` 2）；0 warning/error |
| release 复现 | `scripts\cargo.ps1 build --release --locked` | 0 | 2.06s | no-op（`Finished release profile ... 0.62s`）；两 release 哈希+mtime 不变 |
| 官方 smoke | `scripts\smoke.ps1` | 0 | 4.15s | `HEALTH OK {"status":"ok","version":"0.1.0"}` / init id=05485b10… / check connectedClients=1 proxyStatus=200 / **SMOKE OK**（debug 口径，脚本未改） |
| release 副本 smoke | `t147-smoke-release.ps1`（t136/t146 同法副本） | 0 | 3.07s | **SMOKE OK**（真实 R2 release server/client 链路；init id=77d9aee1…） |
| verify 全量 | `scripts\verify.ps1` | 0 | 246.46s | fmt --check、clippy --workspace --all-targets -- -D warnings、check、test 全过；F-01/F-02 回归通过；40 result 行 **363 passed=360+3**；`[verify] OK: all 4 baseline checks + 3 in-process merged-stderr regressions passed.` |
| 文档构建 | `scripts\cargo.ps1 doc --workspace --no-deps` | 0 | 20.23s | 9 crate 文档；0 warning |
| 自检 | `python tests/acceptance/selftest.py`（t153 运行） | 0 | — | `SELFTEST_SUMMARY: run=26 failures=0 errors=0 skipped=0`；`SELFTEST: OK`（含 F-01 脱敏回归） |

证据：`docs/reviews/evidence/t147-final-rc-r2/gates-results.txt`、`logs/test-workspace.*`、`logs/verify-ps1.*`、`logs/build-release-locked.*`、`logs/smoke-ps1.*`、`logs/smoke-release.*`、`logs/doc-workspace.*`；`evidence/docker-e2e/final-20261222-r2-docker-tse2/selftest.log`。运行后无 httpx/cargo/rustc 残留；`check_matrix.py` COVERAGE OK（160 矩阵行、144/144 AC endpoints、R-161 supplementary ok；`evidence/docker-e2e/.../t151-check-matrix.log` 同输出）。

### 1.4 相对 R2 冻结的后续变更审计（仅测试/文档；不改变 RC）

- **R2 相对 t137**：changed 3（`crates/httpx-client/src/cli.rs` 39,294B/`85bec280…`=C1 修复；`README.md` 43,350B/`a29eb2ca…`；`tests/e2e/auth/test_logs.py` 40,584B/`7441a2ca…` QA 校准）+ added 1（`crates/httpx-client/tests/cli_hyphen_token.rs` 5,872B/`d6f9ab54…`）；无其它生产/脚本/配置变化（t147 §2）。
- **R2 之后截至本报告（TSE 只读重算，`evidence/final-acceptance/r2-vs-now-audit.txt`）**：相对 R2 803 文件快照 changed **6**（全部在 `tests/**`：`tests/acceptance/README.md`（文档状态）、`tests/e2e/auth/QA_AUTH_COVERAGE.md`、`tests/e2e/proxy/COVERAGE.md`、`tests/e2e/proxy/README.md`、`tests/e2e/proxy/test_k07_proxy_secrets.py`（K07 setup 校准）、`tests/e2e/ui/playwright/specs/logs.spec.ts`（logs spec 校准）），**added 0、missing 0**；`crates/**` 仍 97 文件/2,406,108B/aggregate **`1b4b4eaa…`**（=R2 冻结）；`scripts/**` `b9a741c4…` 未变；`web/out` `d6ca7513…` 未变；`Cargo.toml`/`Cargo.lock`/`README.md`/`rust-toolchain.toml` 未变；`target/release` 两哈希/mtime 未变。**即 R2 之后无任何生产源码/脚本/配置/release 改动，仅 QA 自有测试校准 + 文档/证据提交；最终验收仍以 R2 release 身份为准。**
- `new/` 报告时点 git：HEAD `0b83e638…`，工作区仅有 t153 文档/证据尚未提交（`docs/reports/docker-e2e-report.md`、`docs/reviews/evidence/docker-e2e/`、`docs/test-plan.md`、`tests/acceptance/README.md`、`docs/reviews/review-log.md`）及本报告/证据/三签页写入；`origin` 未改。

## 2. 验收口径与统计

- 验收矩阵：`docs/test-plan.md` §7 的 **R-01…R-144**（首版验收要求；P0 62、P1 77、P2 5）为最终验收范围；R-145…R-160 为「后续/非目标」边界验证行（不在首版交付承诺内，其中部分被 QA 套件附带覆盖，如 R-146/147/148/149/151/152/156/157/158/159 实测 PASS，仅作边界观察）；**R-161/JD-01…JD-05/AC-161.1–3 为最终验收强制补充门禁**（WD §8.12；须无 REGRESSION、无 NOT_RUN/BLOCKED），已在 R2 上正式通过并获 SE t152 pass + PM JD-05 approved。
- 结论分级：**PASS**（有映射实跑/验证证据，含边界说明）/ FAIL / 未验证（须理由）。本报告 **144/144 PASS、0 FAIL、0 未验证**；其中 7 项行内带边界说明（R-03、R-04、R-10、R-77、R-84、R-137、R-141 — 均为子项/环境边界说明，非失败，详见 §3 行内注与 §6）。所有 P0 全部 PASS；无任何 P0/P1 未解释失败。
- 覆盖来源统计（R-01…R-144）：**QA-AUTH R2** 覆盖 75 项（全部 PASS；QA-AUTH R2 报告 §7.2 共 78 个出现需求，其中 R-149/157/159 属边界 R>144）；**QA-PROXY R2** 覆盖 54 项（全部 PASS；其 requirements 共 61 个，含 7 个边界 R>144）；两者重叠 2 项（R-48、R-105）；**TSE 自有 17 项**（R-01、R-03、R-04、R-06、R-07、R-08、R-10、R-107、R-108、R-109、R-110、R-137、R-140、R-141、R-142、R-143、R-144；由 TSE WP 验证记录（三签）、R2 门禁/真实 E2E、WP-04 指标记录、R2 性能基线等支撑）。并集 = 75+54−2+17 = **144**。
- 统计文件：`docs/reviews/evidence/final-acceptance/r-matrix-final.md`（逐条机器可读：R、优先级、TC/主题、结论、证据）。

## 3. 需求验收逐条结论（R-01…R-144；按 test-plan §7 分组）

> 列说明：**结论**=TSE 验收结论（PASS/FAIL/未验证；本表全部 PASS）；**理由/证据**=结论依据与落盘证据指针。QA 覆盖行指向 QA R2 报告与 artifacts 的 R 矩阵；TSE 自有行指向 TSE 验证记录/证据文件。AC 全文见 `docs/test-plan.md` §7 对应行（未改）。"QA-AUTH PASS(N)"=QA-AUTH R2 `analysis/r-matrix.md` 记该 R 通过数 N/失败 0；"QA-PROXY PASS(TC…)"=`qa-proxy-summary.json.requirements` 记 PASS 及其 TC。

### 7.A 交付物、部署入口与同源静态托管（R-01…R-12）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-01 | P0 | TC-A01 交付物与干净构建 | PASS | 三子工程交付（Rust workspace 9 crate + Next.js 静态导出 + 脚本/文档）；R2 门禁 `build --release --locked` exit0、`test --workspace` 360 passed、`verify.ps1` 363、`doc` exit0；真实 release E2E 在无 JVM/无 Node 进程下以 Rust 同源托管管理台静态页/API 并完成代理/隧道全链路（381 checks）；`origin` clean `d64ae14…`；证据：`wp11-server-final-rc-r2-tse-verification.md` §4/§5；`evidence/t147-final-rc-r2/gates-results.txt`、`t147-e2e-results.json`；`wp-fe1/2/3-tse-verification.md`、`wp-fe1-copy-tse-verification.md`（`evidence/t69-fe1-copy/`）；`milestone-M0.md` |
| R-02 | P0 | TC-A02 零配置首次启动 | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-03 | P0 | TC-A03 管理入口仅 HTTPS 与可达 | PASS | 管理入口仅 HTTPS 可达：真实进程明文 HTTP 到管理 TLS 端口仅返回 7 字节 TLS alert `15 03 03 00 02 02 32` 后关闭、无任何 `HTTP/` 响应；`--admin-bind 0.0.0.0` 双栈绑定、IPv4/IPv6 HTTPS health 200；TLS 版本/证书策略由 WP-02 三签验证；`adminPort` 保存重启后新端口生效/旧端口释放由 WP-10/WP-11 真实进程并发重启测试与 R2 端口释放复核覆盖（边界：Linux 实机为 P2 条件项，仅 Docker Linux 容器实测，见 §6）；证据：`wp08-httpx-server-tse-verification.md` §4（明文拒绝/双栈）；`wp08-wp09-httpx-server-tse-verification.md`（53/53 回归）；`wp02-httpx-tls-tse-verification.md`；`wp10-config-instances-tse-verification.md`；`wp11-server-assembly-tse-verification.md` §3/§4（`real_process_shared_topology_concurrency_restart_and_api_surface`）；`docs/reports/docker-e2e-report.md`（边界：Linux 实机为 P2 条件项，见 §6） |
| R-04 | P1 | TC-A04 TLS 证书与默认自签 | PASS | 默认自签 TLS 材料在 `<dataDir>/tls/self-signed.crt\|.key` 生成并与落盘 `.crt` 指纹一致（t147 R2：client 以 `--tls-ca <dataDir>/tls/self-signed.crt` 校验隧道、管理面 HTTPS 实连成功；WP-02 验证 SAN localhost/127.0.0.1/::1 与 ECDSA P-256 PKCS#8）；自建 CA / 只填其一 422 / 损坏缺失报错 / 无私钥内容泄漏由 WP-02 三签与 WP-08/WP-10 记录覆盖（TLS 边界说明见 §6）；证据：`wp02-httpx-tls-tse-verification.md`（SAN/自签/自建 CA/失败策略）；`evidence/t37-wp02/`；`wp08-httpx-server-tse-verification.md` §4（dataDir 产物 `tls/self-signed.crt` 560B PEM）；`t147-e2e-results.json`（A_* TLS/`--tls-ca`）；`evidence/t147-final-rc-r2/e2e-logs/`（TLS 边界见 §6） |
| R-05 | P0 | TC-A05 静态导出与同源托管 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-06 | P1 | TC-A06 SPA 回退/静态 MIME/API 隔离/health | PASS | SPA 回退 / 静态 MIME / 缓存 / API 隔离 / health 在 R2 真实 release 实测：8 个前端路由逐字节等于 `web/out` 对应文件、`text/html; charset=utf-8`、安全头齐、无 CORS；RSC 200/404 非 SPA；`_next/static/*.js` `text/javascript` + `immutable`；HEAD 空体；未认证 API 401 JSON、已认证未知 API 404 JSON `NOT_FOUND`、`POST /api/health` 405、`GET /api/health` 200 `{status:ok,version}`；证据：`t147-e2e-results.json`（A_page* / A_rsc* / A_static_js* / A_api_* 检查）；`evidence/t147-final-rc-r2/e2e-logs/`；`wp08-httpx-server-tse-verification.md` §4；`wp11-server-assembly-tse-verification.md` §4 |
| R-07 | P1 | TC-A07 启动参数与配置优先级 | PASS | 启动参数与配置优先级：`httpx-server` clap CLI 契约（`tests/cli_contract.rs` 2 项，R2 `test --workspace` 通过；`--help/--version`、非法参数/退出码）；TSE R2 真实进程以 `--data-dir/--admin-bind/--admin-port/--static-dir` 启动生效（ready 日志 `0.0.0.0:<port>` / `[::]:<port>` / static-dir 实际值）；`--data-dir` > `HTTPPROXY_DATA_DIR` > `./data` 优先级与 CLI 不写回 `server.json` 由 WP-08 SE/TSE 记录（`wp08-httpx-server-r1.md` CLI 节）与 WP-10/WP-11 配置测试覆盖；证据：`crates/httpx-server/tests/cli_contract.rs`；`evidence/t147-final-rc-r2/logs/test-workspace.out.log`；`t147-e2e-results.json`（A_startup_ready）；`wp08-httpx-server-r1.md`；`wp10-config-instances-tse-verification.md` |
| R-08 | P1 | TC-A08 优雅退出与端口释放 | PASS | 真实 `CTRL_C_EVENT` 优雅退出：t147 R2 Run A 在 2 实例运行且 `/slow` 在途时退出码 0（1.539s）、在途请求 200 完成、`instances.json` 两实例均 stopped、两实例 `instance.stop` 审计落盘、admin/proxy×2/tunnel×2 端口全部释放、最终 shutdown 日志落盘；强杀后重启不丢已确认写入由 WP-10/WP-11 测试与 t111 覆盖；证据：`t147-e2e-results.json`（A_graceful* / A_shutdown* / A_ports_*）；`evidence/t147-final-rc-r2/e2e-logs/`；`wp11-server-assembly-tse-verification.md` §4（`evidence/t111-wp11/`）；`wp10-config-instances-tse-verification.md` |
| R-09 | P0 | TC-A09 数据目录、持久化与原子写 | PASS | QA-AUTH R2 实跑 PASS（5 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-10 | P1 | TC-A10 平台与 Windows 路径/编码 | PASS | Windows 11 x64 实测全链路：R2 QA/Java/Docker 与 TSE E2E 均在 Windows 11 本机运行；`dataDir`/`--static-dir` 为 Windows 绝对路径（盘符/反斜杠）实际生效（t147 startup/shutdown 日志）；JSONL 日志/审计/`bans.json`/配置 UTF-8 合法（三通道核对）；IPv4+IPv6 回环代理/隧道；跨平台抽象由代码评审；Linux 实机为 P2 条件项（仅 Docker Linux 容器 4/4 场景实测佐证，见 §6）；证据：`t147-e2e-results.json`（A_startup* / A_logs* / A_graceful*）；`wp08-wp09-httpx-server-tse-verification.md` §2（双栈/明文/dataDir）；`docs/reports/docker-e2e-report.md`；`wp08-httpx-server-tse-verification.md`（边界：Linux 实机为 P2 条件项，见 §6） |
| R-11 | P1 | TC-A11 时间与封禁时钟 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-12 | P2 | TC-A06（版本与健康） | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.B 管理员认证、会话与递增封禁（R-13…R-33）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-13 | P0 | TC-B01 固定管理员与无用户管理入口 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-14 | P1 | TC-K07 秘密扫描（凭据存储与不泄露） | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-15 | P0 | TC-B02 登录接口与状态码 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-16 | P1 | TC-B03 会话 Cookie 属性与随机性 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-17 | P0 | TC-B04 会话校验、过期与重启失效 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-18 | P1 | TC-B05 登出 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-19 | P1 | TC-B06 CSRF 防护 | PASS | QA-AUTH R2 实跑 PASS（10 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-20 | P0 | TC-B07 失败计数与 IP 归属 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-21 | P0 | TC-B07（续）失败 1–4 次提示 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-22 | P0 | TC-B08 第 5 次→60s 封禁与锁定期 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-23 | P0 | TC-B08（续）锁定期不计数不延长 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-24 | P0 | TC-B09 累计与 10 分钟档 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-25 | P0 | TC-B10 第 15 次→永久封禁 | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-26 | P0 | TC-B11 成功登录清零 | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-27 | P0 | TC-B12 `bans.json` 持久化/规范/重启保持 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-28 | P0 | TC-B13 `bans.json` 外部热加载 | PASS | QA-AUTH R2 实跑 PASS（5 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-29 | P1 | TC-B14 热加载异常/删除/启动缺失 | PASS | QA-AUTH R2 实跑 PASS（5 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-30 | P1 | TC-B15 封禁查询 API | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-31 | P0 | TC-B16 认证与封禁审计联动 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-32 | P1 | TC-B17 固定阈值不可配置 | PASS | QA-AUTH R2 实跑 PASS（5 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-33 | P1 | TC-B18 并发计数原子性与封禁影响范围 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.C 实例模型、配置校验与生命周期（R-34…R-51）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-34 | P0 | TC-C01 实例模型与双端口表征 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-35 | P0 | TC-C02 实例字段默认值与校验 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-36 | P0 | TC-C03 CRUD/持久化/资源外形 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-37 | P0 | TC-C04 端口冲突与唯一性 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-38 | P1 | TC-C05 目标校验与"不探测" | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-39 | P0 | TC-C06 启动就绪、不等客户端、幂等 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C06）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-40 | P1 | TC-C07 启动失败原子性 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C07）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-41 | P0 | TC-C08 停止、在途宽限、端口释放 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C08）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-42 | P1 | TC-C09 运行中更新：热字段与结构字段 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-43 | P1 | TC-C10 删除实例 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-44 | P1 | TC-C11 运行时端口互斥与释放 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C11）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-45 | P0 | TC-C12 多实例独立与故障隔离 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C12）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-46 | P1 | TC-C13 重启恢复期望状态与客户端重连 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C13）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-47 | P1 | TC-C14 运行状态可观察 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-48 | P1 | TC-C15 管理入口优先，恢复不阻塞 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）+ QA-PROXY R2 实跑 PASS（TC TC-C15）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md`；`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-49 | P1 | TC-C16 生命周期操作并发串行化 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C16）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-50 | P1 | TC-C17 实例与隧道令牌绑定 | PASS | QA-PROXY R2 实跑 PASS（TC TC-C17）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-51 | P1 | TC-C03（资源外形与响应一致） | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.D 无界面客户端与隧道连接（R-52…R-65，含 R-95 轮换生效）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-52 | P0 | TC-D01 无界面 CLI 与参数 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D01）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-53 | P1 | TC-D02 隧道 TLS 与客户端证书校验 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D02）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-54 | P1 | TC-D03 隧道令牌认证与拒绝 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D03）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-55 | P1 | TC-D04 在线客户端注册与计数 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D04）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-56 | P0 | TC-D05 目标仅由服务端配置 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D05）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-57 | P0 | TC-D06 单隧道多路复用与乱序 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D06）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-58 | P1 | TC-D07 zstd 压缩、级别与窗口 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D07）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-59 | P1 | TC-D08 心跳与死连接检测 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D08）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-60 | P1 | TC-D09 客户端自动重连与退避 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D09）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-61 | P1 | TC-D09（续）客户端退出码与日志 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D09）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-62 | P1 | TC-D10 多客户端与请求分发 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D10）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-63 | P0 | TC-D11 客户端断连：实例不退出、503 等待 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D11）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-64 | P0 | TC-D12 新客户端接入即恢复（≥3 轮） | PASS | QA-PROXY R2 实跑 PASS（TC TC-D12）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-65 | P1 | TC-D13 客户端安全与运行约束 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D13）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-95 | P1 | TC-D14 令牌读取、修改、轮换与旧隧道驱逐 | PASS | QA-PROXY R2 实跑 PASS（TC TC-D14）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |

### 7.E 代理数据面语义（R-66…R-85）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-66 | P0 | TC-E01 代理入口仅 HTTPS 与独立管理 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E01）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-67 | P0 | TC-E02 单目标转发、路径保真与防开放代理 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E02）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-68 | P0 | TC-E03 方法支持与 CONNECT 拒绝 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E03）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-69 | P0 | TC-E04 请求体完整接收、保真与缓冲 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E04）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-70 | P1 | TC-E05 请求头转发策略 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E05）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-71 | P0 | TC-E06 响应状态码与响应头保真 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E06）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-72 | P0 | TC-E07 响应体字节保真 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E07）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-73 | P1 | TC-E08 大 Body 往返（8 MiB） | PASS | QA-PROXY R2 实跑 PASS（TC TC-E08）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-74 | P1 | TC-E09 请求体超限 413 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E09）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-75 | P0 | TC-E10 SSE 首包、逐事件与正常结束 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E10）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-76 | P1 | TC-E11 SSE 中断、取消传播与指标 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E11）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-77 | P1 | TC-E12 慢消费者不阻塞其他请求、内存有界 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E12）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements（边界：慢消费者相对内存守卫分支未触发，见 §6） |
| R-78 | P1 | TC-E13 并发请求正确性（50 混合） | PASS | QA-PROXY R2 实跑 PASS（TC TC-E13）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-79 | P1 | TC-E14 并发上限快速 503 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E14）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-80 | P0 | TC-E15 无在线客户端快速 503 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E15）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-81 | P0 | TC-E16 派发后客户端断连：502/流终止、不重派 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E16）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-82 | P1 | TC-E17 目标错误分类映射与超时（含 TCP/TLS 阶段边界，t123/t125 CR） | PASS | QA-PROXY R2 实跑 PASS（TC TC-E17）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-83 | P1 | TC-E18 IP 白名单执行、热生效与作用域 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E18）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-84 | P1 | TC-E19 目标 HTTPS 与 targetTlsInsecure（含 4 字段热重连/阶段边界，t123/t125 CR） | PASS | QA-PROXY R2 实跑 PASS（TC TC-E19）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements（边界：系统信任 CA 默认成功路径未单独计通过，见 §6） |
| R-85 | P2 | TC-E20 代理错误格式与不泄露内部信息 | PASS | QA-PROXY R2 实跑 PASS（TC TC-E20）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |

### 7.F 配置全量可管与生效语义（R-86…R-98）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-86 | P0 | TC-F01 配置清单唯一来源、全量可管 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-87 | P0 | TC-F02 配置 GET/PATCH、pendingRestart、原子性 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-88 | P0 | TC-F03 实例配置经前端全量可管 | PASS | QA-AUTH R2 实跑 PASS（6 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-89 | P0 | TC-F04 配置页覆盖全部项（含 R-130） | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-90 | P1 | TC-F05 热生效字段及 ≤2s 时限 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-91 | P1 | TC-F06 重启生效字段语义与失败行为 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-92 | P1 | TC-F07 配置校验规则与错误模型 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-93 | P1 | TC-F08 白名单配置规范化、原子性与前端 | PASS | QA-AUTH R2 实跑 PASS（8 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-94 | P1 | TC-F09 压缩级别配置校验与热生效 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-96 | P1 | TC-F10 非 bans 配置文件的外部修改边界 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-97 | P0 | TC-I03 配置与实例变更审计（见 7.I） | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-98 | P1 | TC-F11 配置持久化与重启保持 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.G 指标 Metrics（R-99…R-112）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-99 | P0 | TC-G01 指标采集范围与全局/实例维度 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G01）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-100 | P0 | TC-G02 快照 API 结构与过滤 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G02）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-101 | P0 | TC-G03 请求计数口径（六条台账） | PASS | QA-PROXY R2 实跑 PASS（TC TC-G03）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-102 | P1 | TC-G04 延迟与大小分桶 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G04）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-103 | P1 | TC-G05 SSE 指标 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G05）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-104 | P1 | TC-G06 隧道指标 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G06）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-105 | P1 | TC-G07 Top IP/路径、规范化、基数保护 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）+ QA-PROXY R2 实跑 PASS（TC TC-G07）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md`；`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-106 | P1 | TC-G08 错误分类指标 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G08）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-107 | P1 | TC-G11 进程与存储健康指标（+边界 R-154/R-155） | PASS | 进程/存储健康指标：`/api/metrics/snapshot` 的 `process{uptimeSeconds,cpuPercent,rssBytes,threads}` 与 `storage{queueSize,written,dropped,lastWriteMs,writeFailures,dbPath}` 由 WP-04 三签（TSE t52：`test -p httpx-metrics` 51 passed，含 service/store 合同测试）+ QA-PROXY R2 指标套件实跑覆盖（`test_g_metrics_snapshot.py` 断言 process/storage 字段集与 trends 20 键；129/129 PASS）；R2 TSE 实测 `metricsEnabled` 禁用/恢复后 counters 保留（D05）；证据：`wp04-httpx-metrics-tse-verification.md`（t52；`evidence/t52-wp04/`）；`tests/e2e/proxy/test_g_metrics_snapshot.py`；`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`t147-e2e-results.json`（B_D05*） |
| R-108 | P1 | TC-G12 SQLite 四表两视图、写入内容、保留期 | PASS | SQLite 四表两视图 / 写入 / 保留期：WP-04 三签（store_contract 等 51 passed；TSE t52 复核 F-01/F-02/F-03 关闭与无回归）+ R2 全量 `test --workspace`（`httpx-metrics` 52 项含 store_contract）实跑 PASS；R2 QA-PROXY 指标对账（TC-G09/G10，`test_g_metrics_reconcile.py`）真实查 SQLite 校验 SUM/趋势，129/129 PASS；证据：`wp04-httpx-metrics-tse-verification.md`；`crates/httpx-metrics/tests/store_contract.rs`；`evidence/t147-final-rc-r2/logs/test-workspace.out.log`；`tests/e2e/proxy/test_g_metrics_reconcile.py`；`qa-proxy-final-r2-retest-report.md` §2 |
| R-109 | P1 | TC-G13 趋势聚合与历史查询 API | PASS | 趋势聚合与历史查询 API：WP-04 合同/单元测试（registry_contract `trends_*`、`trends_aux_is_formatted_with_all_keys_and_defaults_zero` 等）+ R2 `test --workspace` 通过；R2 QA-PROXY 指标套件（`test_g_metrics_snapshot.py` 断言 trends 20 键 @1m/@10m/@1h/@24h；`test_g_metrics_reconcile.py` 对账）129/129 PASS；证据：`crates/httpx-metrics/tests/registry_contract.rs`；`tests/e2e/proxy/test_g_metrics_snapshot.py`、`test_g_metrics_reconcile.py`；`qa-proxy-final-r2-retest-report.md` §2；`wp04-httpx-metrics-tse-verification.md` |
| R-110 | P1 | TC-G14 指标异步、有界队列、禁用与故障隔离 | PASS | 指标异步 / 有界队列 / 禁用与故障隔离：WP-04 三签（TSE t52 复核 t38 F-01/F-02/F-03：禁用期 tracked 请求回收、`storage.written` 仅真实实例快照、队列/重连/恢复；51 passed）+ R2 QA-PROXY 指标用例（enabled/disabled、storage 字段）129/129 PASS + R2 TSE D05 实测 `metricsEnabled=false` 期间 proxy/管理正常、counters 保留、恢复 ≤2s；证据：`wp04-httpx-metrics-tse-verification.md` §2.4–§2.5（`evidence/t52-wp04/`）；`tests/e2e/proxy/test_g_metrics_snapshot.py`；`t147-e2e-results.json`（B_D05*）；`qa-proxy-final-r2-retest-report.md` |
| R-111 | P0 | TC-G09 指标端到端对账（AC-111 台账） | PASS | QA-PROXY R2 实跑 PASS（TC TC-G09）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |
| R-112 | P2 | TC-G10 速率、迷你序列、重启归零 | PASS | QA-PROXY R2 实跑 PASS（TC TC-G10）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §2；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/qa-proxy-summary.json`.requirements |

### 7.H 日志（R-113…R-117）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-113 | P0 | TC-H01 日志持久化、格式与保留 | PASS | QA-AUTH R2 实跑 PASS（6 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-114 | P1 | TC-H02 日志查询 API | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-115 | P1 | TC-K07 秘密扫描（日志/审计/指标脱敏） | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-116 | P1 | TC-H03 日志级别配置与热生效 | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-117 | P1 | TC-H04 关键事件必记日志与访问日志 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.I 审计（R-118…R-123）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-118 | P0 | TC-I01 审计范围、字段、追加持久化 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-119 | P0 | TC-I02 认证类审计事件 | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-120 | P0 | TC-I03 实例/配置类审计事件（含 R-97 映射） | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-121 | P1 | TC-I04 `bans.json` 热加载审计 | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-122 | P1 | TC-I05 审计查询 API | PASS | QA-AUTH R2 实跑 PASS（1 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-123 | P1 | TC-I06 审计写入时机、失败语义与不可篡改 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.J Next.js 管理前端（R-124…R-136）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-124 | P0 | TC-J01 前端技术形态、静态导出与离线资源 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-125 | P0 | TC-J02 登录页与 UI 登录流程 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-126 | P1 | TC-J03 登录态、导航与退出 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-127 | P0 | TC-J04 总览页 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-128 | P0 | TC-J05 实例管理页 | PASS | QA-AUTH R2 实跑 PASS（6 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-129 | P1 | TC-J06 令牌面板展示、复制与再生成 | PASS | QA-AUTH R2 实跑 PASS（6 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-130 | P0 | TC-F04 配置页交互（见 7.F） | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-131 | P0 | TC-J07 指标页 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-132 | P0 | TC-J08 日志页 | PASS | QA-AUTH R2 实跑 PASS（4 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-133 | P0 | TC-J09 审计页 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-134 | P1 | TC-J10 封禁记录页 | PASS | QA-AUTH R2 实跑 PASS（3 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-135 | P1 | TC-J11 前端健壮性、可访问性与同源约束（+R-159） | PASS | QA-AUTH R2 实跑 PASS（8 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-136 | P0 | TC-J12 前端构建、部署与运行文档 | PASS | QA-AUTH R2 实跑 PASS（2 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |

### 7.K 非功能、安全、测试性与交付（R-137…R-144，含横切 TC-K07/K08/K09）

| 需求 | 优先级 | TC / 主题 | 结论 | 理由 / 证据指针 |
|---|---|---|---|---|
| R-137 | P2 | TC-K01 性能与容量参考基线 | PASS | P2 性能参考（不阻断）：R2 独立基线 exit0 31.44s，`functionalOk=True`、`referenceAllMet=True`：S1 50 并发×15s 5198/5198 成功 100%、345.1 req/s、p50 144.353ms/p95 174.257ms；S2 200/200；S3 8MiB 上传+回显 0.208s + 8MiB 下载 0.179s（SHA/字节校验一致，合计 0.387s）；S4 SSE 30/30 chunks、p95 1.408ms；无 OOM/崩溃；全量内 TC-K01 亦 PASS（独立基线 344.28 req/s、p95 172.758ms、S3 0.386s、S4 p95 0.442ms）；证据：`docs/reports/qa-proxy-final-r2-retest-report.md` §5；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/perf-independent/report.{json,md}`、`perf/report.json`（`test_k01_perf_baseline.py` PASS 32.0s）（P2 参考项，不阻断） |
| R-138 | P1 | TC-K02 基础安全响应头与默认错误处理 | PASS | QA-AUTH R2 实跑 PASS（6 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-139 | P1 | TC-K03 畸形输入、帧边界与长度炸弹（+R-145 边界） | PASS | QA-AUTH R2 实跑 PASS（6 通过/0 失败）；证据：`docs/reports/qa-auth-final-r2-retest-report.md` §7.2；`tests/artifacts/qa-auth-final-r2-20261222/analysis/r-matrix.md` |
| R-140 | P2 | TC-A01（锁文件与可复现构建） | PASS | P2 锁文件与可复现构建（记录）：`Cargo.lock` 56,651B/`533503b7…` 与 `web/package-lock.json` 219,808B/`1f29a880…` 存在且 R2 冻结后未变；`build --release --locked` 多次 exit0（t146 重建 83.3s；t147 no-op 2.06s 产物哈希不变）；版本 0.1.0 一致、产物可运行（全量 QA/Java/Docker/TSE E2E）；前端按 `npm ci` 构建验证（QA）；工具链由 `scripts/cargo.ps1` 固定 1.100.1；证据：`evidence/t147-final-rc-r2/gates-results.txt`、`logs/build-release-locked.*`；§1.2/§1.4；`docs/reviews/wp11-server-final-rc-r2-tse-verification.md` §3/§4；`tests/artifacts/qa-auth-final-r2-20261222/analysis/env-rc-*.json` |
| R-141 | P1 | TC-A10（Windows 文件/端口/信号验收） | PASS | Windows 文件/端口/信号：R2 实测 `bans.json` 外部修改热加载（record_count=1）/非法 JSON/删除 三通道（日志/审计/API）行为正确（≤2s 生效）；真实 CTRL_C_EVENT exit0 1.539s、5 个端口释放并可再绑定；`dataDir`/`staticDir` 为 Windows 绝对路径（盘符/反斜杠）实际生效；JSONL 日志/审计/`bans.json`/配置 UTF-8 合法（三通道一致）；stop→立即 start 同端口由 WP-10/WP-11 与 QA 实例用例覆盖；边界：dataDir 含中文/空格字符的夹具未在 R2 最终轮单独复跑（记入 §6）；证据：`t147-e2e-results.json`（A_bans_* / A_graceful* / A_startup* / A_logs*）；`wp10-config-instances-tse-verification.md`；`wp08-wp09-httpx-server-tse-verification.md`（边界：中文/空格路径未在 R2 最终轮单独复跑，见 §6） |
| R-142 | P1 | TC-K04 可测试性与测试缝 | PASS | 可测试性/测试缝：R2 `test --workspace` 39 套件 **360 passed / 0 failed / 0 ignored**（含各 crate 合同/归因/服务/存储测试、`httpx-server` cli_contract/集成、`wp11_e2e` 真实进程测试等）；`verify.ps1` 363 passed 口径；测试缝与覆盖映射见 `crates/*/tests`、architecture §13.1 及各 WP TSE 记录；README 测试命令走查（t147）；证据：`evidence/t147-final-rc-r2/logs/test-workspace.out.log`、`gates-results.txt`；`docs/reviews/wp0*-tse-verification.md`；`docs/architecture.md` §13.1；`README.md` 测试命令节 |
| R-143 | P1 | TC-K05 文档交付与一致性（+R-153 边界） | PASS | 文档交付与一致性：`docs/` 基线文档齐（requirements/architecture/protocol/api-contract/config/test-plan + wbs + quality-gate）且与代码同版（requirements `71f94d6b…`、wbs `e071840d…` 未改）；根 `README.md` 43,350B（R2；构建/启动/默认登录/TLS/数据目录/客户端用法/退出码/测试命令；C1 修复加 `--token` 连字符说明）；`docs/acceptance-report.md`（本报告）提交；字段/端点/默认值经各 WP TSE 与 R2 实测对照；R-153 边界（单机单进程）见 README/architecture；证据：`README.md`（43,350B/`a29eb2ca…`）；`docs/requirements.md`、`docs/wbs-wave2.md`、`docs/quality-gate.md`；`docs/test-plan.md` §7；`wp11-server-final-rc-r2-tse-verification.md`；`docs/reports/*` |
| R-144 | P0 | TC-K06 验收证据、追踪矩阵与 origin 只读 | PASS | 验收证据 / 追踪矩阵 / origin 只读：本报告 §3 对 R-01…R-144 逐条结论+证据（144/144 PASS，0 未验证）；`check_matrix.py` COVERAGE OK（160 矩阵行、144/144 AC endpoints、R-161 supplementary ok）；`origin_guard.py` before/after/final CLEAN、origin HEAD `d64ae14…` status/diff 空；本轮仅写允许的 `docs/acceptance-report.md`、`docs/reviews/final-signoff.md`、`docs/reviews/review-log.md`（追加）、`docs/reviews/evidence/final-acceptance/**`；关键命令/版本/环境/证据位置见 §1/§4/§7；证据：本报告 §1–§7；`evidence/final-acceptance/r-matrix-final.md`；`evidence/t147-final-rc-r2/origin-*.txt`、`evidence/java-diff/final-20261222-r2-0410-tse2/origin-guard-final.json`、`evidence/docker-e2e/.../origin-before/after.txt`；`docs/reviews/review-log.md` |


## 4. WP / 前端 / QA / Java / Docker / 门禁结果摘要

| 范围 | 结论（三签/验证） | 关键证据 |
|---|---|---|
| WP-00 脚手架/工具链（M0） | TSE passed（t21）+ SE pass（t16）+ PM approved（2026-12-20 23:42）→ M0 PASSED | `docs/reviews/milestone-M0.md`；`evidence/t21-m0/` |
| WP-01 httpx-types | TSE passed（t51）；PM 签 3 | `wp01-httpx-types-tse-verification.md` |
| WP-02 httpx-tls | TSE passed（t37）；PM 签 3 | `wp02-httpx-tls-tse-verification.md`、`evidence/t37-wp02/` |
| WP-03 httpx-proto | TSE passed（t39）；PM 签 3 | `wp03-httpx-proto-tse-verification.md`、`evidence/t39-wp03/` |
| WP-04 httpx-metrics | TSE passed（t52：51 passed 等）；PM 签 3 | `wp04-httpx-metrics-tse-verification.md`、`evidence/t52-wp04/` |
| WP-05 httpx-tunnel | TSE passed（t73 等；缺陷关闭 t84；PM 签 3） | `wp05-httpx-tunnel-tse-verification.md`、`wp05-httpx-tunnel-defect-tse-verification.md`、`evidence/t73-wp05/`、`t84-wp05-defect/` |
| WP-06 httpx-proxy | TSE passed（t85；F-81-01 关闭 t94；PM 签 3） | `wp06-httpx-proxy-tse-verification.md`、`wp06-f81-01-tse-verification.md`、`evidence/t85-wp06/`、`t94-wp06-f81/` |
| WP-07 httpx-client | TSE passed（t91）；PM 签 3（其后 C1 修复见 R2） | `wp07-httpx-client-tse-verification.md`、`evidence/t91-wp07/` |
| WP-08 httpx-server 基础 | TSE passed（t93 合并树重验 53/53；PM 签 3；t83 历史 failed 保留） | `wp08-wp09-httpx-server-tse-verification.md`、`evidence/t83-wp08/`、`t93-wp08-wp09/` |
| WP-09 认证/会话/CSRF/封禁/审计 | TSE passed（t93：36/36 E2E + 69 tests）；PM 签 3 | `wp08-wp09-httpx-server-tse-verification.md`、`evidence/t93-wp08-wp09/` |
| WP-10 配置存储热生效 + 实例管理域 | TSE passed（t99：81 passed；真实 IPv4/IPv6 转发等）；PM 签 3 | `wp10-config-instances-tse-verification.md`、`evidence/t99-wp10/` |
| WP-11 httpx-server 整机装配 + 完整管理 REST API | TSE passed（t111）、t137（R1 冻结）、**t147（R2 最终验证 passed）**；PM 三签（R2 终验后以 final-signoff 为准） | `wp11-server-assembly-tse-verification.md`、`evidence/t111-wp11/`、`wp11-server-final-rc-tse-verification.md`（R1）、**`wp11-server-final-rc-r2-tse-verification.md`**（R2；45,583B/`3bd08d58…`）、`evidence/t147-final-rc-r2/` |
| WP-FE-0 / FE-1 / FE-2 / FE-3 管理前端 | TSE passed（milestone-FE0、wp-fe1（含干净副本 t69）、wp-fe2、wp-fe3） | `milestone-FE0.md`、`wp-fe1/2/3-tse-verification.md`、`wp-fe1-copy-tse-verification.md`、`evidence/t69-fe1-copy/`、`t66-fe2/`、`t68-fe3/` |
| WP-QA-AUTH R2 全量复测（t148） | **全绿**：非 UI 144/144；UI 静态 6/6；元 2/2；Playwright 41/41；62/62 主责 TC、78/78 R；0 FAIL/0 ERROR/0 SKIP | `docs/reports/qa-auth-final-r2-retest-report.md`（59,866B/`f6c89b668976642c5e562cea6d288ff2c7158a74d54facd4e12a7aab7c78db9e`）；`tests/artifacts/qa-auth-final-r2-20261222/**`（含 `analysis/r-matrix.md`、`merged-summary.json`、Playwright JSON） |
| WP-QA-PROXY R2 全量复测（t149） | **全绿**：129/129；58/58 TC；62/62 类；p0 44/44、p1 78/78、p2 5/5；性能参考 `functionalOk=True`/`referenceAllMet=True` | `docs/reports/qa-proxy-final-r2-retest-report.md`（47,813B/`1403043090126beef2e89216f8f08d3c20a47f27a87eaf2c91ea882b2fa556fa`）；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/**`（`runner-results.json`、`qa-proxy-summary.json`、`report.json`、`perf*/`） |
| WP-TSE-JAVADIFF R2（t151；R-161/JD-05 强制门禁） | **45/45：34 CONSISTENT / 11 INTENTIONAL_DIFFERENCE / 0 REGRESSION / 0 NOT_RUN / 0 BLOCKED(ENV)，exit0**；TSE 签 2 passed + SE t152 pass + PM JD-05 approved → **门禁 PASSED** | `docs/reports/java-diff-e2e-report.md`（45,629B/`634aafd63af6daa4f41ff171776bc4a5e8e596dde9a1dc3ec1dec88d828f7707`）；`docs/reviews/java-diff-r2-se-review.md`（29,024B/`75706f7d…`）；`docs/reviews/java-diff-r2-pm-jd05-gate.md`（7,388B/`6036d1dcb35bf2063c5c15075b954a22628ef045e77e976655b8b1e8c04bafab`）；`evidence/java-diff/final-20261222-r2-0410-tse2/**`（299 文件/1,134,542B；manifest `73dd8d02…`） |
| OPEN-19 Docker 隔离网段 E2E 首次真实执行（t153） | **真实 PASS**：4/4 场景、18/18 子检查；exit0 383.4s；`cleanup.clean=true`；真实镜像构建 | `docs/reports/docker-e2e-report.md`（24,621B/`adc3a421840d15150937065e69ce35fa61a513725382b29a5b081afb8f2d47f4`）；`evidence/docker-e2e/final-20261222-r2-docker-tse2/**`（40 文件/272,924B；`evidence-sha256.txt` 3,835B/`5a95c5d9…`）；`tests/artifacts/final-20261222-r2-docker-tse2/**` |
| OPEN-02 信号/优雅关闭边界、OPEN-19 等 | 见 `review-log.md` OPEN 项；OPEN-19 已以真实 Docker 执行关闭（本报告 §4） | `review-log.md`、`docs/reports/docker-e2e-report.md` |

**测试侧校准（不计产品缺陷、不改 R2 release/产品源码；原失败证据保留）**：
- QA-AUTH `tests/e2e/ui/playwright/specs/logs.spec.ts`：R1/旧 DOM/旧关键字/期望计数口径按最终契约与 DOM 校准（不弱化、不跳过）；其中翻页 77 vs 78 源于日志页可见内容键去重 → PM 裁定 QA-AUTH-C2 accepted/deferred low（§5.3）。
- QA-AUTH `tests/e2e/auth/test_logs.py`：QA 侧校准（已含入 R2 冻结快照；R2 全量 144/144）。
- QA-PROXY `tests/e2e/proxy/test_k07_proxy_secrets.py`（及 `_proxy_support.py` 的 `enable_fast_metrics` setup）：第一轮全量 1 FAIL（TC-K07）triage 为 QA 自有 setup 时序竞态（非产品）；校准仅 QA 自有测试（+9/−0 行、无断言变更）；校准后全量 129/129；原失败目录保留（`20261222-0415-t149-k07-diag-unmodified*`、`20261222-0435-t149-k07-calib-*`）。R2 之后 `tests/e2e/{auth,proxy}` 覆盖率/README/K07/logs.spec 的更新见 §1.4，均为 QA 测试侧或文档。
- 以上测试侧改动**不改变** R2 release 二进制、`crates/**`、`scripts/**`、`web/out`、`Cargo.toml/lock`（§1.4 实测）。

## 5. 缺陷关闭与残留风险

### 5.1 产品缺陷（全部 closed）

| 缺陷 | 级别/性质 | 关闭与 R2 复核 |
|---|---|---|
| D01（日志 subsystem canonical module/字段/脱敏/三通道）、D02（实例令牌审计 update/rotate）、D03（start 失败审计 detail）、D04（logs/audit from/to 闭区间）、D05（metricsIntervalSeconds 热更新/计数器保留） | QA-AUTH 真机缺陷（旧 RC 发现） | 修复经 SE 复核（t120/t129 等）；**R2 QA-AUTH 144/144，`oldFailureRegression` 全 PASS**（旧 9 个非 UI 失败 + 1 UI 失败全部消除）；TSE t147 E2E 回归 PASS（D01–D05 各检查） |
| F-120-01（stdout 模块 canonical）/ F-120-02（实例失败日志 errorCode/reason 安全字段） | SE t120 findings | 修复（t130 等）+ SE t131 pass；R2 t147 Run A 实测三通道一致 PASS |
| F-122-01（startup/ready/shutdown、tunnel 断开 reason、bans reload 等结构化字段三通道） | SE t122 finding | 修复（t130）+ SE t131 pass；R2 t147 Run A 实测 PASS（version/实际路径/admin_bind/admin_port/local_addr；EOF `read error`、轮换 `closed by server`、rejected；bans record_count/reason） |
| QA-PROXY-01（请求级 AUTH_OK 热字段变更后既有客户端重连 ≤2s 取新值）/ QA-PROXY-02（https→明文 1000ms 502 BAD_GATEWAY、TCP 黑洞 504、自签 insecure=false 502 → true 后同客户端 200） | QA-PROXY 真机缺陷 | 修复经 SE 复核；R2 QA-PROXY 129/129（E19 hot / E19 plaintext / E17 / E20 / E09 等全 PASS）；TSE t147 Run C 独立 PASS（重连 1.138/1.092/1.154/1.105/1.143s；502 1.057s 目标 0 HTTP；504 0.553s） |
| **QA-AUTH-C1**：`httpx-client --token <TOKEN>` 空格形式对以 `-` 开头的合法签发令牌被 clap 拒收（约 1/64 随机令牌；R-52/AC-52.2） | **真实产品 CLI 缺陷（R1 旧最终 RC 发现）** | 修复 t144（仅 `crates/httpx-client/src/cli.rs` 预扫描 `normalize_token_arguments` + 新增 `tests/cli_hyphen_token.rs` + README +1 行；＋429/−1）；SE t145 pass；R2 重建（client `bfea9af0…`）；**R2 消除证据**：TSE t147 Run D（空格形式 `--token -Cfn9…` 真连 `connectedClients=1`、HTTPS 代理 200；`--token=`/env 可用；`--` 开头 43 字符令牌可用；`--token --target`/`--target`/`--schema`/`--host`/`--token --insecure` 均 exit4；无 token 泄露）；QA-AUTH t148 专项真机验证 PASS（`connectedClients=1 after 0.157s`、代理 200 `0123456789`、`/echo` 200；负向 `--token --target x` exit4）；R2 QA/Java/Docker 全量在含该修复的 client 上通过 |
| F-129-01 / F-133-01（`httpx-metrics` 计时测试偶发失败/抖动） | 测试稳定性（非产品） | t134 修复测试容差+注释（仅 `crates/httpx-metrics/tests/service_contract.rs`，产品 `service.rs` 未改）；SE t135 pass（85/85 稳定性复验）；R2 全量 `test --workspace` 含 `httpx-metrics` 52 项（service_contract 4 项）全 PASS；属测试侧校准（不弱化断言、保留全部 D05 行为断言） |

- 其他历史 SE findings（t38/t42/t78/t86/t96 等各轮）均在其 WP 复审中 closed（见各 WP review/TSE 记录）；**无未关闭 blocker/high/medium**。

### 5.2 未关闭项 / 观察项

- **无未关闭 blocker / high / medium finding**。
- **QA-AUTH-C2（low observation，accepted/deferred）**：QA-AUTH R2 复测中 `logs.spec.ts` 翻页期望 77 vs 78，经查为日志页按"可见内容键"去重——两条同毫秒 IPv4/IPv6 监听启动日志仅 `local_addr` 不同、页面可见列完全相同；**PM 裁定（`docs/reviews/qa-auth-c2-logs-dedupe-pm-ruling.md` 3,390B / `d23ebbed1eee5904e2e9808512c148ab6d708243bcdcc18a130ff674b2f71b46`）**：QA-AUTH-C2 为 accepted/deferred low observation，非阻塞、**不改产品、不重建 R2**；授权 QA 按其明示公式校准期望计数，原失败证据保留；可选后续（如管理员需要逐条唯一行/增加 local_addr 可见列或去重显式标记）另行立项评估，不在最终验收范围。QA 校准后 logs.spec 4/4、Playwright 41/41。
- 其他 low/info（非阻断，记录于各记录）：SE R2 复核对 Java 差分 `R-01…R-06` info（`java-diff-r2-se-review.md` §8）；t152 SE 复核旧失败尝试目录无 manifest 等（历史，不属 R2 结果）；各 WP SE 观察项（如 O-1…O-4）均非阻断；默认管理员口令、自签默认证书、旧版默认 `adminBind=0.0.0.0` 等安全注意见 §6。

### 5.3 已知安全风险 / 部署注意（非缺陷，文档已明示）

- **默认管理员凭据**：初始 `admin` / `Liang12123`（R-11.6 等风险条目；README/交付文档明示为首次登录默认凭据；生产部署应尽快按部署运维要求保护/限制管理入口与凭据）。登录失败按来源 IP 递增封禁（5 次 1m → 10 次 10m → 15 次永久）并 `bans.json` 持久化热加载；管理 API 会话 Cookie `HttpOnly; Secure; SameSite=Strict` + CSRF；登录/审计/日志脱敏（无口令/token/会话泄漏；R2 QA security 8/8 + TSE 三通道扫描 0 命中）。
- **默认自签 TLS 证书**（`<dataDir>/tls/self-signed.{crt,key}`）与默认 `0.0.0.0:9443` 管理入口：适用于本地/受控环境；对公网请配置受信证书（`tlsCertFile`/`tlsKeyFile`）并限制管理入口访问（部署文档/README 已列）。
- 旧版/新版的已知设计边界（不互通、`adminBind` 默认等）均按契约文档；不在本报告重述全部。

### 5.4 测试侧校准（QA 自有；非产品缺陷；均保留原证据）

见 §4 末段：`logs.spec.ts`、`tests/e2e/auth/test_logs.py`、K07 `enable_fast_metrics`、QA 覆盖率/README 文档同步；不计产品缺陷、不弱化不跳过、未改 R2 release/产品源码（§1.4 实测 crates/scripts/web-out/Cargo/release 不变）。

## 6. 限制、环境边界与未验证项（明确范围）

- **单机 Windows 11 x64 验收环境**：功能验收在单台 Windows 11 本机以真实 release 二进制 + 环回/本地目标 + Docker Desktop（Linux 容器）完成；未做多机/多节点/HA/集群/分布式/跨 OS 实机（Linux 仅经 Docker 容器内实测 DOCKER-01…04；R-10 的 Linux 实机为 P2 条件项、未单独实机运行）。
- **旧 Java 仅作对照**：R-161 以旧 Java v2 与 Rust v3 各自完整 Server+Client 对同一 MockTarget 黑盒对照；不要求跨版本互通（R-145 非目标）；旧 Java 的异常/老行为仅记录，不作 Rust oracle；允许差异 8 项既有码、未新增/放宽。
- **Docker**：Linux 容器内从同一 R2 源码重新编译的 `httpx-server`/`httpx-client` 二进制哈希与 host release 不同（`6ad3afa6…`/`7790b20a…` vs `6578fa3a…`/`bfea9af0…`），版本同为 0.1.0；Docker 结果作为**可选增强/补充证据**（不替代 Windows 本机主验收、不改变三签流程）；保留构建镜像（构建证据/缓存）。
- **R-04/R-84 等 TLS 边界**：自签/自建 CA/证书校验与错误分类由 WP-02 三签 + WP-08/WP-10/R2 E2E 覆盖；"系统信任 CA 的默认成功路径"未单独计入通过（QA-PROXY 报告 §6 第 1 条：本机未安装测试根 CA 到 Windows 系统信任库；以自签 HTTPS 默认 502 → `targetTlsInsecure=true` 热 PATCH 同客户端 ≤2.2s 200/SSE/503 透传 + https→明文 1000ms/10s 502 BAD_GATEWAY 覆盖）；R-77 慢消费者"相对内存守卫（≥10MiB 产出）"分支未触发（绝对 64MiB 门限、平台稳定/取消/恢复已验证 E12 PASS）。
- **信号/进程边界**：真实 `CTRL_C_EVENT`（helper `AttachConsole`+`GenerateConsoleCtrlEvent`）已实测优雅关闭（exit0、在途完成、端口释放、审计落盘）；Ctrl+Break 其它控制台事件/强制终止电源故障不在本报告逐项验证（WP 级已按 R-08/WP-11 记录；强杀重启不丢已确认写入由 WP-10/WP-11 测试覆盖）。
- **性能**：R-137 仅参考基线（P2 不阻断；单机环回、Python stdlib 驱动、默认 JVM 对 Rust）；不是生产 SLA/容量承诺；未做长时间稳定性/soak/跨机网络测试。
- **测试侧改动**：R2 之后 `tests/e2e/**` QA 校准与文档/证据提交不改变 R2 release/产品源码/脚本/配置（§1.4）；最终验收以 R2 release 身份为准。
- **未执行/已作废**：旧 t141 Java 重跑（挂旧 QA 依赖，已停用）未执行；旧 R1 QA（t138/t139）与旧 RC 的 Java/Docker 结果作废；旧 RC 的 `final-20261221-1648-t112` Java 旧结果/旧 artifacts 仅历史保留。旧 t116/t143 Docker 未实际执行（旧 READY 不当结果）；本次 t153 为首次真实 Docker 执行。
- **R-141 中文/空格路径夹具**：R2 最终轮 TSE E2E 的 `dataDir`/`staticDir` 为 ASCII 的 Windows 绝对路径（含盘符/反斜杠，实际生效）；`bans.json` 热加载三通道、真实 CTRL_C_EVENT、端口释放/重绑、UTF-8 三通道均已实测 PASS；**`dataDir` 含中文/空格字符的夹具未在 R2 最终轮由 TSE 单独复跑**（记为边界说明；非 P0 子项；不影响 R-141 其余实测结论）。
- **未验证项**：R-01…R-144 无「未验证」条目（0 未验证）；仅在上述边界子项（Linux 实机 P2、系统信任 CA 默认成功路径、慢消费者相对分支、中文/空格 dataDir 夹具）以明示边界声明处理，均不影响 P0/P1 结论。

## 7. 证据索引、可追溯性与 origin 只读

- **本报告引用/核对的关键材料及哈希**：`docs/reviews/evidence/final-acceptance/cited-materials-sha256.txt`（逐文件大小+SHA-256，含 R2 release/web-out/快照、QA/Java/Docker 报告、SE/PM/TSE 记录、requirements/wbs/quality-gate/test-plan/README 等）。
- **最终验收证据目录**：`docs/reviews/evidence/final-acceptance/`（`r-matrix-final.md` 逐条矩阵、`r2-vs-now-audit.txt` R2 后变更审计、`cited-materials-sha256.txt`、`acceptance-report-snapshot.md`、`final-signoff-snapshot.md`、`evidence-sha256.txt`）。
- **R2 冻结证据**：`docs/reviews/evidence/t147-final-rc-r2/**`（73 文件 17,890,542B；`evidence-sha256.txt` 7,107B/`2a65891346fcb85a1c1743fab7c1af203a7700092309cb22fd7e0d73ceaca2c4` 覆盖 72 文件、TSE 复核 72/72 匹配：snapshot-initial/after-gates/after-e2e/after-docs、`gates-results.txt`、`logs/` 12 文件、`t147-e2e-results.json`（total=381 passed=381 failed=0）、`t147-e2e-run.log`、`e2e-logs/` 36 文件、`frozen-bin/` 2 文件）。
- **QA**：`tests/artifacts/qa-auth-final-r2-20261222/**`（含 analysis/r-matrix.md、tc-matrix.md、merged-summary.json、playwright-results.json、env-rc-*.json）、`tests/artifacts/20261222-0245-t149-qa-proxy-r2/**`（runner-results.json、qa-proxy-summary.json、report.json、perf*/、snapshot-*）。
- **Java**：`docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`（299 文件/1,134,542B；`evidence-sha256.txt` 31,084B/`73dd8d02…`；`java-diff-results.json` 340,710B/`807c3d1c…`）；旧 t104–t112 evidence 保留未改（manifest bad=0）。
- **Docker**：`docs/reviews/evidence/docker-e2e/final-20261222-r2-docker-tse2/**`（40 文件/272,924B；`evidence-sha256.txt` 3,835B/`5a95c5d9…`）；`tests/artifacts/final-20261222-r2-docker-tse2/**`。
- **origin 只读**：`origin` HEAD `d64ae14ab4fcba4422797012d37c149a50881614`，status/diff 空；`origin_guard.py` before/after/final CLEAN（t147/t151/t153 记录）；`origin/` 未修改且 `new/` 之外无本项目改动（TSE 本轮只写 `docs/acceptance-report.md`、`docs/reviews/final-signoff.md`、`docs/reviews/review-log.md` 追加、`docs/reviews/evidence/final-acceptance/**`）。
- **旧 RC/旧报告/旧 artifacts 历史保留不改写**：`docs/reports/qa-auth-report.md`（t114 旧旧 RC）、`docs/reports/qa-proxy-report.md`（t114）、`docs/reports/java-diff-e2e-report.md` 旧 RC 快照在 `evidence/java-diff/final-20261221-1648-t112/formal-report-snapshot*.md`、`docs/reviews/evidence/t137-final-rc/**`（R1）等原样保留；旧 R1 QA/Java/Docker 结果不用于最终判定。

## 8. TSE 签署与三签状态

- **TSE 验证（签 2）：`passed`** — 2026-12-22（Asia/Shanghai），TSE `tse2`（t154）。依据：§0–§7；R-01…R-144 = 144/144 PASS（P0 62/62、P1 77/77、P2 5/5；0 FAIL/0 未验证）；R-161/JD-05 门禁 PASSED（t151 TSE passed + t152 SE pass + PM JD-05 approved）；QA-AUTH R2 144/144+6/6+2/2+41/41；QA-PROXY R2 129/129（58/58 TC，性能参考达标）；Docker R2 4/4 场景/18/18 子检查真实 PASS；质量门禁 `test --workspace` 360 passed / `verify.ps1` 363 / release build / smokes / doc 全 exit0；无未关闭 blocker/high/medium；origin clean `d64ae14…`。
- **SE 最终审查（代码/架构质量结论与残留质量风险）**：**pending**（待 t155 终审；SE 独立填写 `docs/reviews/final-signoff.md` 的 SE 分节；本 TSE 起草稿不代签）。
- **PM 最终验收签署（最终决定，签 3）**：**pending**（待 SE 终审通过后由 PM 填写 `final-signoff.md` PM 分节并给出 approved/rejected）。
- **Gate 结论**：**目前仅 TSE 签 2 完成 — 最终验收尚未通过**（缺 SE 终审与 PM 最终签署两签）；三签齐全且 Java 门禁无 REGRESSION/NOT_RUN/BLOCKED 后，方可在简报/验收报告中称"项目最终验收通过"（`docs/reviews/final-signoff.md` 为唯一三签页；`docs/reviews/review-log.md` 记录）。

---

*项目最终验收报告（TSE 签 2）· httpProxy Rust 重写 + Next.js 管理前端 · R2 最终 RC（server `6578fa3a…` / client `bfea9af0…` / web-out `d6ca7513…` / 803 快照 `92a9bf9d…`）· R-01…R-144 144/144 PASS · 2026-12-22 · SE 终审与 PM 最终签署 pending · 不宣称最终验收已通过。*
