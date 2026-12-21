# WP-TSE-JAVADIFF R2 最终 RC 正式 Java 差分 E2E（45 例）— SE 独立复核（t152 / JD-05 前置）

> 对 t151（TSE）在 **R2 最终 RC**（C1 修复后；server `6578fa3a…` / client `bfea9af0…` / web-out `d6ca7513…`）上正式重跑 Java 差分 45 例的**结果、证据与更新后的正式报告**做 SE 独立复核：核对 R2 身份/基线/矩阵/裁定一致、45 例分类 `34/11/0/0/0` 与允许差异/echo 口径可信、无放宽/隐藏失败，供 PM 做 **JD-05 最终门禁签署**（本记录不代签 PM/最终验收）。

| 项目 | 内容 |
|---|---|
| 复核任务 | `t152`（SE 独立复核；attempt 1，评审人 `se2`；JD-05 前置） |
| 复核对象 | R2 最终 RC 的正式 Java 差分结果：run-id **`final-20261222-r2-0410-tse2`**（2026-12-22 04:07:07–04:13:34 +08:00，387.0s，exit 0）；正式报告 `docs/reports/java-diff-e2e-report.md` **45,629B / `634aafd63af6daa4f41ff171776bc4a5e8e596dde9a1dc3ec1dec88d828f7707`**（195 行；= 证据 `formal-report-snapshot.md`）；证据 `docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`（**299 文件 / 1,134,542B**）；完整 artifacts `tests/artifacts/final-20261222-r2-0410-tse2/java-diff`（348 文件/17,879,073B） |
| 被测 R2 最终 RC | release server `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`（10,036,736B，mtime 2026-12-22 01:05:31.305 +08:00）；release client `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`（5,807,104B，02:23:51.343）；web/out 65 文件 / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`；与 TSE t147 冻结、PM 签 3 的 R2 身份一致 |
| 依据 | 任务 t152 合同；`requirements.md`（R-161 / JD-01…JD-05 / AC-161.1–3；270,788B/`71f94d6b…` 未改）；`wbs-wave2.md`（96,638B/`e071840d…`，12-21 12:10 未改）；`test-plan.md` §8.12；SE t106 裁定 `docs/reviews/java-diff-echo-oracle-se-ruling.md`（33,522B/`8818419d…`，未改）；矩阵 `tests/acceptance/java_diff_e2e.py`（72,024B/`8ff3f075…`，未改）；runner `tests/acceptance/java_diff_runner.py`（73,053B/`26914db8…`，未改）；t151 输出（team 任务记录 + TSE 签名/证据） |
| 复核日期 | 2026-12-22（04:20–04:35 +08:00）；**只读**核对 + 允许的轻量 `--self-test`/`check_matrix.py`/只读 `evaluate_case` 重评；未运行 build/smoke/verify/45 例重跑、未启动任何 server/Java 进程；仅写 `docs/reviews/**` |
| **结论** | **`pass`（SE 独立复核通过；无 blocker/high/medium findings；R-01…R-06 info 非阻断）**：R2 正式结果 **45/45 真实执行，CONSISTENT=34 / INTENTIONAL_DIFFERENCE=11 / REGRESSION=0 / NOT_RUN=0 / BLOCKED(ENV)=0，exit 0**；final 标记齐备（`preliminary=false/notFinal=false/isFinal=true/formalE2EExecuted=true`；`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`）；SE 用**未改**的 `evaluate_case` 由 facts 重评 45 例 **0 不一致**；11 项均既有批准码（实际 6 码）、`rust_expect` 全满足、`rust_violations=[]`、`missing_facts=[]`；echo 三例按 SE t106 方案 A 7 字段 CONSISTENT、raw 仅诊断；10 个严格 raw `body_sha256` 例双侧逐一相等；矩阵/runner/裁定/允许差异（8 码）/**判定逻辑未改**；报告 45 行/§4.2 11 行与结果逐项一致；证据 manifest 298/298、artifacts-written 24/24；旧证据 t104–t112 全量校验通过且未改写；报告/README/test-plan 仅状态同步、不越权。**建议 PM 依据本复核 + TSE 签 2 做 JD-05 最终门禁签署**（JD-05 仍待 PM 签；SE 不代签最终验收）。 |

---

## 1. 复核结论摘要

| 复核项 | 结论 | 依据 |
|---|---|---|
| R2 冻结/范围：release server/client、web-out、origin 与 TSE t147/PM 签 3 一致；矩阵/runner/裁定/允许差异/判定逻辑未改；旧证据/旧报告快照未改写 | **通过** | §2 |
| R2 新报告/证据完整性：报告 45,629B/`634aafd6…` = snapshot；pre-r2 快照 43,523B/`6ad287c8…` = 旧 t117 报告；evidence manifest 298/298、artifacts-written 24/24；旧证据 t104–t112 manifest 全通过 | **通过** | §2、§3 |
| 结果独立解析：45 例唯一；34/11/0/0/0；exit 0；final 标志；9 类覆盖；无 REGRESSION/NOT_RUN/BLOCKED | **通过** | §4 |
| `evaluate_case` 重评：未改脚本对 45 例 facts 重评 0 不一致；`ALLOWED_DIFFERENCES=8` 未改；11 项用 6 个既有码且 `rust_expect` 满足；无未允许差异 | **通过** | §4、§5 |
| echo 三例（t106 方案 A）与 10 个严格 raw hash 例、JD-M-03/05 | **通过**（echo 7 稳定字段双侧相等、raw 仅诊断；10 例 raw hash 逐一相等） | §5、§6 |
| 报告与结果一致性/文档同步/不越权 | **通过**（§3 45 行 0 不一致；§4.2 11 行码 0 不一致；test-plan +1 行、README +2 行仅状态；requirements/wbs 未改；§8 TSE 签 2、SE/PM pending） | §7 |
| 新 findings | **无 blocker/high/medium**；R-01…R-06 info 非阻断 | §8 |

**SE 独立复核结论：`pass`。建议 PM 进行 JD-05 最终门禁签署；本记录不代签 PM/最终验收。**

---

## 2. 材料哈希、冻结身份与范围（SE 只读实测）

### 2.1 R2 最终 RC 与脚本/契约身份

| 对象 | 实测（评审时） | 判定 |
|---|---|---|
| `target/release/httpx-server.exe` | 10,036,736B / 2026-12-22 01:05:31 / `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881` | = R2 冻结 |
| `target/release/httpx-client.exe` | 5,807,104B / 02:23:51 / `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`（C1 修复后新 client） | = R2 冻结 |
| `web/out` | 65 文件 / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`（`rc-freeze-verification.json` + 快照） | = R2 冻结 |
| `tests/acceptance/java_diff_e2e.py` | 72,024B / `8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`（mtime 12-21 14:37，未改） | 未改 ✓ |
| `tests/acceptance/java_diff_runner.py` | 73,053B / `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`（12-21 16:44，未改） | 未改 ✓ |
| `docs/reviews/java-diff-echo-oracle-se-ruling.md`（SE t106 裁定） | 33,522B / `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`（12-21 14:33，未改） | 未改 ✓ |
| `docs/requirements.md` | 270,788B / `71f94d6bc6e03e0dff10deb4a3c698a6fd04869fb99f842de1ac3cdd4f14c8cf`（12-21 10:24，未改） | 未改 ✓ |
| `docs/wbs-wave2.md` | 96,638B / `e071840dfde9802cae1f315d25410502e065a142a52504089670641eff9bffab`（12-21 12:10，未改） | 未改 ✓ |
| `origin` | `git status --short` 空，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`；`origin-guard-{before,after,final}.json` 均 `ok=true, errors=[], head=d64ae14…, manifestFiles=64` | clean ✓ |

- TSE `rc-freeze-verification.json`：`allMatch=true`；releaseServer/Client 的 size/mtime/sha 与 expected 及 pinned 一致；originHead `d64ae14…`、originStatusClean true。
- 运行时仅读取 baseline 的临时副本（`docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline`；jar `http-proxy.jar` 21,157,627B/`9fc33d83…`，keystore `d9431cef…`）；不写 origin、不重建 Gradle。

### 2.2 评审时 Git 状态

- 评审开始：HEAD `fe19e7f105dcb02b6e93d7de26dbc60276d563f0`；工作区 `M docs/reports/java-diff-e2e-report.md`、`M docs/reviews/review-log.md`、`M docs/test-plan.md`、`M tests/acceptance/README.md`、`?? docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/`（即 t151 输出）。
- 评审过程中 PM 将 t151 产物提交为 **`0f6fc103f86bcf272c15afc3ddc4fbf1539e3664`**（"docs(java-diff): R2 final 45/45 pass - 34 consistent, 11 intentional, 0 regressions"）；提交后 `git status --short` 仅 `?? docs/reviews/evidence/docker-e2e/`（t153 Docker 并行）——**SE 核对报告/证据/脚本哈希提交前后未变**（634aafd6…/8ff3f075…/26914db8…/8818419d…）。
- 除 t151 允许写入的 `docs/reports/java-diff-e2e-report.md`、`docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`、`docs/reviews/review-log.md`（追加 1 行）、`tests/acceptance/README.md`、`docs/test-plan.md`、`tests/artifacts/final-20261222-r2-0410-tse2/**` 外，无其它改动；release 两二进制与 `web/out` 未被 t151 写入（哈希不变）。

---

## 3. 证据清单核对（SE 独立计算）

| 材料 | 实测 | 判定 |
|---|---|---|
| `docs/reports/java-diff-e2e-report.md` | 45,629B / `634aafd63af6daa4f41ff171776bc4a5e8e596dde9a1dc3ec1dec88d828f7707` / 195 行（SE 通读） | = 证据 `formal-report-snapshot.md`（同哈希/大小）✓ |
| `formal-report-snapshot-pre-r2.md`（旧报告快照） | 43,523B / `6ad287c8a2b2fdd692c2b059d42786ed083d1a94895a120029f4c1c8a1e4a8f0` | = 旧 t117 正式报告哈希（历史保留，旧 RC `c280…`/`7a05…`）✓ |
| `evidence-sha256.txt` | 31,084B / `73dd8d02…`（SE 实算）；**298 条清单（hash+size+relpath），逐项 SHA-256+size 校验 298/298 通过、0 失败**；证据目录实际 299 文件 = 298 清单 + manifest 自身（manifest 不自列） | ✓ |
| `artifacts-written-sha256.txt` | 24 条（hash+size+repo-relpath）；**24/24 通过**（含 report、snapshot×2、results、report-data、provenance、run-times、rc-freeze、origin guards、t151 logs、review-log、README、test-plan、`tests/artifacts/.../java-diff-results.json` 等） | ✓ |
| `java-diff-results.json` | 340,710B / `807c3d1cbc7b703189a9f9c394b61454686849cb2bf0b9f1dc2e3096532090b3`（= `tests/artifacts/.../java-diff/java-diff-results.json` 副本，同哈希） | ✓ |
| `report-data.json` | 29,427B / `2ed081b7…`；`runId=final-20261222-r2-0410-tse2`、`counts={CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、`exitCode=0`；`echoTrio.ids=[JD-M-02,JD-B-02,JD-B-05]`（7 compare 字段、allConsistent=true）；`strictRawBodySha256=[JD-M-01,JD-S-01,JD-S-03,JD-S-04,JD-S-05,JD-B-01,JD-B-03,JD-B-04,JD-B-06,JD-B-07]` | ✓（与 SE 独立识别一致） |
| `java-diff-report.md`（runner 摘要） | 8,651B / `ca144a16…`；表尾 45 例；含 "JD-05 最终门禁仍须 SE 独立复核 + PM 最终签署，TSE 不代签最终验收" | ✓ |
| `console.log` 尾 | `JAVA_DIFF_FINAL_RESULT status=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW exit=0 counts={"CONSISTENT": 34, "INTENTIONAL_DIFFERENCE": 11, "REGRESSION": 0, "NOT_RUN": 0, "BLOCKED(ENV)": 0}`；末行 `EXIT_CODE=0 ELAPSED_SECONDS=387.0 RUN_ID=final-20261222-r2-0410-tse2` | ✓ |
| `transcript.log` 尾 | 末尾 `CHECK PASS origin_unchanged_clean_before_and_after`、`CHECK PASS own_pids_terminated`；JD-MULTI-03 等逐例日志齐全 | ✓ |
| `origin-before.txt` / `origin-after.txt` | 各 92B；head `d64ae14…`、status ""、diff ""（相同） | ✓ |
| `origin-guard-{before,after,final}.json` | 均 ok=true、errors=[]、warnings=[]、expectedHead=实际 head=`d64ae14…`、manifestFiles=64 | ✓ |
| `run-times.json` | runId `final-20261222-r2-0410-tse2`；startedAt 04:07:07、finishedAt 04:13:34、387.0s、exitCode 0、counts 34/11/0/0/0、matrixRevision `r161-echo-oracle-plan-a-20261221`、isFinal true/formalE2EExecuted true/preliminary false/notFinal false、finalGateStatus `FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF` | ✓ |
| `provenance.txt` | 4,564B；记录命令（`HTTPX_JAVA_DIFF_FINAL=1 python tests/acceptance/java_diff_e2e.py --execute --run-id final-20261222-r2-0410-tse2 --rust-server-bin target/release/httpx-server.exe --rust-client-bin target/release/httpx-client.exe --web-out web/out --java-baseline-dir …`）、脚本/裁定/RC/web-out/jar/keystore 哈希、origin、旧证据核验、写入范围；`formalReportSnapshot equalsNewReport=True` | ✓ |
| `cases/` | **276 文件**：42 例 × 6（`-java.json`、`-rust.json` + 4 日志）+ 3 个 multi-client 例（JD-MULTI-01/02/03）× 8（另 2 份额外 client 日志）；SE 核对每例目录文件数分布 `{6:42, 8:3}` | ✓ |
| `t151-java-selftest.log` / `t151-check-matrix.log` / `t151-preflight.log` | 存在且被 manifest 覆盖；selftest 行 `JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=303 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=True` | ✓（SE 复跑一致，§7） |
| 证据合计 | **299 文件 / 1,134,542B**（顶层 23 文件 + cases 276） | ✓ |

**旧证据保留核对**（SE 独立重算各旧 `evidence-sha256.txt` 的 hash+size，比对现盘）：t104 baseline **35/35**、t105 **293/293**、t107 **303/303**、t110 **21/21**、t112 **294/294** 全通过、bad=0；`final-20261221-1634-t112-harness-attempt` 无 evidence manifest（历史 INVALID/NOT_FINAL 失败尝试目录，保持原样，不属任何结果）；`old-evidence-manifests-before.txt` 与 `old-evidence-manifests-after.txt`（各 369B）逐行相同。旧证据目录未被 t151 修改（git 已跟踪、评审时无相关改动）。

---

## 4. `java-diff-results.json` 独立解析与 `evaluate_case` 重评

### 4.1 顶层/元数据/汇总（SE 解析，Python）

- 顶层：`schema=httpx.java-diff-results.v1`、`requirement=R-161`、**`preliminary=false`、`notFinal=false`、`isFinal=true`、`formalE2EExecuted=true`**。
- `summary`：`runId=final-20261222-r2-0410-tse2`、`startedAt=2026-12-22T04:07:07+08:00`、`finishedAt=2026-12-22T04:13:34+08:00`、`exitCode=0`、`counts={CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、`matrixRevision=r161-echo-oracle-plan-a-20261221`、`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`。
- `metadata.finalMode=true`；`rustBinaries.httpx-server.exe`：source_sha256=pinned_sha256=`6578fa3a…`、size 10,036,736、source_mtime 01:05:31；`httpx-client.exe`：`bfea9af0…`、5,807,104、02:23:51；`webOutPinned`：fileCount 65、totalBytes 1,087,962、aggregateSha256 `d6ca7513…`。
- `checks`：`origin_unchanged_clean_before_and_after` ok=true（before/after head=`d64ae14…`、status/diff 空、guard rc 0/0）；`own_pids_terminated` ok=true（`detail.tasklist_related_images_at_end=[]`）。
- `cleanupRecords`：**186 条，SE 校验全部 `rc==0`**。

### 4.2 45 例逐项统计（SE 独立计算）

- `cases` 为长度 **45** 的列表，**45 个唯一 id**；无重复、无缺失。
- 状态：**CONSISTENT 34 / INTENTIONAL_DIFFERENCE 11 / REGRESSION 0 / NOT_RUN 0 / BLOCKED(ENV) 0**；非此二类者为空。
- 9 类分布：methods 6、path 5、status 5、headers 7、bodies 7、sse 5、concurrency 2、target-errors 5、multi-client 3（合计 45）。
- 每例 `preliminary=false`、`notFinal=false`；**`rust_violations=[]`、`missing_facts=[]` 全 45 例为空**；`observed` 45 例均存在；`duration_ms` 合计 38,594.3ms（min 190.8 / max 9,739.3，仅记录，不作为门禁）。
- 与旧 t112 逐例分类对照（报告 §3 声明一致）：SE 在本结果中复核 11 项均为既有批准码、其余 34 项 CONSISTENT，无 REGRESSION——与报告"0 状态变化"一致。

### 4.3 用**未改** `evaluate_case` 重评（独立）

SE 在 `tests/acceptance` 目录 `import java_diff_e2e`（文件哈希 `8ff3f075…` 未改），取矩阵 `CASES`（45 个 `DiffCase`）与结果中每例的 `java_facts`/`rust_facts`，调用 `evaluate_case(case, java_facts, rust_facts)` 重算并逐字段比对结果：

- **45/45 重评成功；status、differences、rust_violations、missing_facts 与结果逐字段 0 不一致**；INTENTIONAL 例的 `allowed_difference_codes` 与结果一致；category 一致。
- 矩阵常量：`ALLOWED_DIFFERENCES` **8 码**未改：`OLD_ERROR_MAPPING_500`、`OLD_METHOD_REJECTION`、`OLD_PATH_DECODING`、`OLD_HEADER_POLICY`、`OLD_SSE_CONTENT_TYPE_CASE`、`OLD_SSE_ABORT_SEMANTICS`、`NEW_MULTI_CLIENT`、`NEW_DISCONNECT_WAIT`；`NEW_ONLY_ENHANCEMENTS` 4 项、`INFO_ONLY` 9 项（`matrix_summary`：totalCases 45、categories 同上、allowedDifferenceCodes 8、newOnly 4、infoOnly 9）。
- 判定逻辑（`evaluate_case`，L395–426 阅读）：rust_expect 任一不满足 → REGRESSION；缺 compare 事实 → REGRESSION；compare 全等 → CONSISTENT；有差异且 `case.allowed_differences` 非空 → INTENTIONAL_DIFFERENCE（differences 为不等键列表）；否则 REGRESSION。代码未改（h=8ff3f075…）。
- 结果中每例 `allowed_difference_codes` 为 case 的候选批准码集合（含未触发的候选）；45 例中出现的候选码均属 8 码批准集（SE 校验 subset=True：OLD_METHOD_REJECTION×2、OLD_PATH_DECODING×4、OLD_HEADER_POLICY×1、OLD_SSE_CONTENT_TYPE_CASE×1、OLD_SSE_ABORT_SEMANTICS×1、OLD_ERROR_MAPPING_500×5、NEW_MULTI_CLIENT×1、NEW_DISCONNECT_WAIT×2）。实际触发（11 项）的 6 个码见 §5。

---

## 5. 11 项 INTENTIONAL_DIFFERENCE 逐项复核（既有码 + 实际差异 + rust_expect）

| # | 用例 | 类别 | 结果码（既有允许） | Java→Rust 实际差异（facts） | rust_expect（矩阵） | 满足 |
|---|---|---|---|---|---|---|
| 1 | JD-M-06 | methods | `OLD_METHOD_REJECTION` | status 200 → 405 | status=405 | ✓（Rust 405；violations=[]） |
| 2 | JD-H-04 | headers | `OLD_HEADER_POLICY` | x_remove_present true → false | status=200, x_keep=keep, x_remove_present=false, connection_present=false | ✓ |
| 3 | JD-SSE-03 | sse | `OLD_SSE_ABORT_SEMANTICS` | interrupted false → true | interrupted=true, events_prefix_len=2 | ✓ |
| 4 | JD-ERR-01 | target-errors | `OLD_ERROR_MAPPING_500` | status 500 → 502 | status=502 | ✓ |
| 5 | JD-ERR-02 | target-errors | `OLD_ERROR_MAPPING_500` | status 500 → 502 | status=502 | ✓ |
| 6 | JD-ERR-03 | target-errors | `OLD_ERROR_MAPPING_500` | status 500 → 502 | status=502 | ✓ |
| 7 | JD-ERR-04 | target-errors | `OLD_ERROR_MAPPING_500` | status 200 → 504 | status=504 | ✓ |
| 8 | JD-ERR-05 | target-errors | `OLD_ERROR_MAPPING_500` | status 500 → 502 | status=502 | ✓ |
| 9 | JD-MULTI-01 | multi-client | `NEW_MULTI_CLIENT` | concurrent_two_clients false → true | concurrent_two_clients=true, requests_ok=true | ✓ |
| 10 | JD-MULTI-02 | multi-client | `NEW_DISCONNECT_WAIT` | after_disconnect_status null → 503；reconnect_recovers false → true | after_disconnect_status=503, reconnect_recovers=true | ✓ |
| 11 | JD-MULTI-03 | multi-client | `NEW_DISCONNECT_WAIT` | reconnect_recovers false → true；proxy_recovers false → true | reconnect_recovers=true, proxy_recovers=true | ✓ |

- **码用量**：`OLD_METHOD_REJECTION`×1、`OLD_HEADER_POLICY`×1、`OLD_SSE_ABORT_SEMANTICS`×1、`OLD_ERROR_MAPPING_500`×5、`NEW_MULTI_CLIENT`×1、`NEW_DISCONNECT_WAIT`×2 = **11**；`OLD_PATH_DECODING`、`OLD_SSE_CONTENT_TYPE_CASE` 为候选但本次未触发（对应 path 5 例与 JD-SSE-02 均 CONSISTENT）；**无新增/未允许差异码**。
- 11 项 `differences` 键与上表完全对应（SE 从 results 读取），`rust_violations=[]`、`missing_facts=[]`；每项 `status=INTENTIONAL_DIFFERENCE`。
- 与报告 §4.2 表 11 行逐项对照：**0 不一致**（含码、java→rust 实测值、rust_expect 说明）。

---

## 6. echo 三例（SE t106 方案 A）与严格 raw hash 例

### 6.1 echo 三例：稳定语义 7 字段双侧相等、raw 仅诊断

SE 从 results 的 `java_facts`/`rust_facts` 逐字段比较：

| 用例 | status | echo_method | echo_body_len | echo_body_sha256 | target_raw_target | echo_host_matches_target | resp_content_type_value | 分级 |
|---|---|---|---|---|---|---|---|---|
| JD-M-02 | 200 = 200 | POST = POST | 15 = 15 | `779d2f8e2ea4509fb0a0b0be9bb7068d500f41216c8563658a8495c6803a5bbc` 双侧相等 | `/echo?case=jd-m-02` 双侧相等 | true = true | `application/json` 双侧相等 | CONSISTENT（differences=[]） |
| JD-B-02 | 200 = 200 | POST = POST | 0 = 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` 双侧相等 | `/echo?case=jd-b-03` 双侧相等 | true = true | `application/json` 双侧相等 | CONSISTENT |
| JD-B-05 | 200 = 200 | POST = POST | 8388608 = 8388608 | `b1fd002ae7e8cc46eb2fd4253f102e93f711e0b22b94ee4f4f80fd3e27a94acb` 双侧相等 | `/echo?case=jd-b-05` 双侧相等 | true = true | `application/json` 双侧相等 | CONSISTENT |

- 三例的 raw `body_sha256`/`body_len` 双侧不同（诊断量，不参与 compare）：JD-M-02 Java `130a4bdae4371caa…`(463) vs Rust `f37f550a586d14a4…`(293)；JD-B-02 Java `256158ca75fec74b…`(461) vs Rust `4b0faf69a6322049…`(268)；JD-B-05 Java `d5ea1fac12ca0421…`(473) vs Rust `00d3c688420de75a…`(303)；另 `req_user_agent` Java `Java-http-client/21.0.8` vs Rust `null`（诊断字段，不在 compare 内）——**与 t106 裁定（tsMono/默认头回显导致 raw 不可比）一致**。
- 另两例 `JD-M-03`（PUT）/`JD-M-05`（DELETE）compare 含 `echo_body_sha256`（回显请求体哈希，非 raw 响应体）：双侧相等（SE 核对 `echo_body_sha256 equal=True`），均 CONSISTENT。
- 报告 §4.3 所列 7 字段、数值、raw 诊断哈希与 facts 逐一一致。

### 6.2 严格 raw `body_sha256` 的 10 例（报告 §4.3/§4.4）

SE 逐一读取 `body_sha256`：`JD-M-01`（`84d89877f0d4041e…`）、`JD-S-01`（`406effb1e9c59672…`）、`JD-S-03`（`e3cc363678000d54…`）、`JD-S-04`（`07e4962dfe20cd3e…`）、`JD-S-05`（`093452239d0e2e43…`）、`JD-B-01`（`e3b0c44298fc1c14…` 空体）、`JD-B-03`（`f507a5088d932fb0…`）、`JD-B-04`（`b1fd002ae7e8cc46…`）、`JD-B-06`（`bd8b06c0a63cb671…`）、`JD-B-07`（`84d89877f0d4041e…`）——**10/10 双侧 `body_sha256` present 且相等、differences=0、均 CONSISTENT**；与 `report-data.strictRawBodySha256` 列表完全一致。

---

## 7. 报告、文档同步与 SE 独立工具复跑

### 7.1 报告复核（`docs/reports/java-diff-e2e-report.md`，195 行）

- 0 结论摘要：run-id `final-20261222-r2-0410-tse2`、387.0s、final 属性、45/45、34/11/0/0/0、exit 0；JD-05 明确写"未签/待签：TSE 签 2 passed；SE 独立复核 t152 待派；PM 最终门禁待完成"，并声明不宣布最终验收/最终三签通过 → **不越权**。
- 1 运行元数据与哈希：OS/Python/Java 21.0.8/Gradle 9.0.0/Node v24.13.0；origin `d64ae14…` 前后 clean；Java baseline/keystore/config 哈希；R2 server/client/web-out；矩阵/runner/裁定哈希；均与 SE 实测一致。
- 2 JD-01…JD-05 / AC-161 映射；3 逐项对比表 45 行（SE 解析 45 行：id/类别/分级与 results **0 不一致**，45 唯一 id）；4.1 允许 8 码未改；4.2 11 项逐项（与 results 0 不一致）；4.3 echo 三例；4.4 无 REGRESSION/NOT_RUN/BLOCKED/豁免；5 隔离/清理/origin（cleanupRecords 186 全 rc0、tasklist=[]、origin clean）；6 范围/限制（协议不互通、旧 Java 行为边界、echo raw 诊断、单机、性能不在 R-161、执行一次完成无重跑）；7 证据归档（顶层 23 + cases 276 = 299；旧证据保留）；8 签署（TSE 签 2 passed；SE pending；PM pending）。
- 与结果/证据逐项一致；无夸大/无越权/无"最终验收通过"表述。

### 7.2 文档同步（对照 HEAD 的 diff，SE 复核）

- `docs/test-plan.md`：**仅 +1 行**（§8.12 增补 "R2 最终 RC（C1 修复后）正式重跑结果（2026-12-22，t151；取代 t112 旧 RC 结果）" 状态行；405,855B / `5da972386718f8bbbc936e39277591f358a348a569ba07b7982ba765afc2993d`（原 403,598B/`e4c7b1d7…`）；diff 确认仅新增该行，未改 §8.12-3 定义、R-161/JD/允许差异/主矩阵）。
- `tests/acceptance/README.md`：**仅 +2 行**（新增 R2 状态段 + 一个空行；46,405B / `08f0d28a4656a0d691480e964d89c927880edd520d549ef39dc5c5133d58fe19`）；未改验收流程/矩阵/判定。
- `docs/reviews/review-log.md`：t151 追加 1 行（04:18；评审前 784,388B / `8F0FB040…`）；SE 随后仅追加 t152 行。
- `docs/requirements.md`（`71f94d6b…`）、`docs/wbs-wave2.md`（`e071840d…`）未改；`java_diff_e2e.py`/`java_diff_runner.py`/SE 裁定未改。

### 7.3 SE 独立工具复跑（轻量、只读/无副作用）

| 命令（cwd=`D:\proxy\new\tests\acceptance`） | exit | 输出/结果 |
|---|---|---|
| `python java_diff_e2e.py --self-test` | **0** | `JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=303 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=True`（= 证据 `t151-java-selftest.log` 同内容） |
| `python check_matrix.py` | **0** | `supplementary=R-161 ok=True priority=P0 ac_items=AC-161.1,AC-161.2,AC-161.3 jd_rows_found=5/5 … COVERAGE: OK` |
| 只读：`import java_diff_e2e` → `evaluate_case` ×45 | 0（脚本退出0） | 45/45 重评，**0 不一致**（§4.3） |
| 哈希复核（运行前后） | — | `java_diff_e2e.py` 72,024B/`8ff3f075…`、`java_diff_runner.py` 73,053B/`26914db8…`、`check_matrix.py` 22,906B/`caea96ff…` 不变；SE 未修改任何被复核文件 |

SE 未运行 45 例重跑/未启动 server 或 Java 进程（只读 + 轻量 self-test/check_matrix/evaluate_case 重评）；未干扰 t153 Docker。

---

## 8. 新 findings 与残余观察

**新 findings：无 blocker / high / medium。**

- **R-01（info，文档时点）**：报告 §0/§8 写"SE 独立复核（t152 待派）pending"——是 t151 定稿时的真实状态；本 SE 复核（t152）结论为 pass，PM 可在签署后由 PM 更新记录/签署行（SE 不修改正式报告）。
- **R-02（info，范围边界）**：单机 Windows 11、单次正式运行（04:07:07–04:13:34，387.0s）、两栈各自完整 Server+Client 对同一类 MockTarget；不跨主机/容器/跨版本互通（R-145 非目标）；性能/耗时（含 t110 JIT 预热）不在 R-161 判定内、仅探索性。报告 §6 已如实说明；SE 同意该边界。
- **R-03（info，历史失败尝试目录）**：`docs/reviews/evidence/java-diff/final-20261221-1634-t112-harness-attempt/`（9 文件，397,834B）无 evidence manifest，为旧 RC 的 INVALID/NOT_FINAL 历史尝试，README 已标注；不属本次结果、SE 校验范围排除；当前内容未被 t151 改写（git 已跟踪无改动）。其余旧证据 t104(35)/t105(293)/t107(303)/t110(21)/t112(294) 均 SE 独立校验 bad=0。
- **R-04（info，表示差异）**：结果 JSON 的每例 `allowed_difference_codes` 为"候选批准码"（CONSISTENT 例也携带，如 path 例带 `OLD_PATH_DECODING`、SSE-02 带 `OLD_SSE_CONTENT_TYPE_CASE`），而 `evaluate_case` 对 CONSISTENT 不输出该键；仅表示层差异，SE 重评已确认无影响、无未允许码。
- **R-05（info，提交时点）**：评审期间 PM 将 t151 输出提交为 `0f6fc103f86bcf272c15afc3ddc4fbf1539e3664`（docs(java-diff)…）；SE 核对提交前后报告/证据/脚本哈希不变，提交内容与工作树一致。
- **R-06（info，方法）**：SE 未重跑 45 例（合同：只读+轻量 self-test）；结果可信度依据 = t151 的真实运行证据（cases 276 文件、transcript/console、cleanupRecords 186 rc0、origin guards、frozen-bin/pinned 校验）+ SE 独立解析/重评（evaluate_case 45/45 0 不一致、manifest 298/298、报告表 0 不一致、self-test 303 checks、旧证据校验）。

---

## 9. SE 复核结论（t152）

**SE 独立复核结论：`pass`。建议 PM 进行 JD-05 最终门禁签署。**

- **对象**：R2 最终 RC（release server `6578fa3a…` / client `bfea9af0…` / web-out `d6ca7513…` / 803 快照 `92a9bf9d…`）上的正式 Java 差分 run `final-20261222-r2-0410-tse2` 与正式报告 `docs/reports/java-diff-e2e-report.md`（45,629B/`634aafd6…`）、证据 `docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`（299 文件/1,134,542B）。
- **结果**：45/45 真实执行；**CONSISTENT 34 / INTENTIONAL_DIFFERENCE 11 / REGRESSION 0 / NOT_RUN 0 / BLOCKED(ENV) 0**，exit 0；`isFinal=true/formalE2EExecuted=true/preliminary=false/notFinal=false`。
- **口径未放宽**：矩阵 `java_diff_e2e.py`（`8ff3f075…`）、runner（`26914db8…`）、SE t106 裁定（`8818419d…`）、`ALLOWED_DIFFERENCES`（8 码）、`evaluate_case` 未改；SE 用未改 `evaluate_case` 由 facts 重评 45/45 一致；11 项均既有批准码（6 个实际码）且 `rust_expect` 满足；无未允许/隐藏差异；echo 三例按 t106 方案 A、10 个严格 raw hash 例双侧相等。
- **证据/报告**：manifest 298/298、artifacts-written 24/24、旧证据 t104–t112 全通过且未改写、旧报告快照 43,523B/`6ad287c8…` 保留；报告 45 行/§4.2 11 行/§5–§8 与结果和证据一致；仅状态同步 test-plan（+1 行）与 README（+2 行）；requirements/wbs 未改；TSE 签 2 passed、SE/PM 待签，不越权。
- **后续（不代签）**：PM 依据本 SE 复核 pass + TSE 签 2 passed 做 **JD-05 最终门禁签署**，并推进最终验收/收尾（t153 Docker 等由相应角色完成）；SE 不代签 PM/JD-05 最终门禁或项目最终验收。本记录仅新增于 `docs/reviews/`，`review-log.md` 仅追加。