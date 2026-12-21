# SE 独立复核 — Java 差分 E2E 最终正式报告与 45 例证据（WP-TSE-JAVADIFF-C / t115）

| 项 | 内容 |
|---|---|
| 复核任务 | `t115`（SE 独立复核最终正式报告、45 例结果/证据、差异口径与 harness 变更；供 PM JD-05 最终门禁签署） |
| 被复核对象 | TSE `t112` 阶段 C 最终 RC 正式运行 `final-20261221-1648-t112`；正式报告 `docs/reports/java-diff-e2e-report.md` 38,215B / SHA-256 `49f67ac3fcd5a655dea66bf4645e24de965aefea2067fb076444d93a20736964`（TSE 签 2 passed）；证据 `docs/reviews/evidence/java-diff/final-20261221-1648-t112/**`；完整 artifacts `tests/artifacts/final-20261221-1648-t112/java-diff/**` |
| 复核人 / 日期 | SE / 2026-12-21（Asia/Shanghai，17:00–17:22） |
| 复核结论 | **结果/证据/口径/RC 独立核验均通过；但正式报告与失败尝试归档有 3 项 low findings 需 TSE 修订，SE 本次不签 `pass`，结论 = `findings`（3 low；无 medium/high；无产品回归/无结果口径争议/无证据缺口影响 34-11-0 计数）。** 修订后由 PM 调度 SE 复核；PM JD-05 最终门禁签署与最终三签仍 pending，SE 不代签 TSE/PM。 |
| 输出范围 | 仅新增本文件并追加 `docs/reviews/review-log.md`；未改正式报告、证据归档、结果 JSON、实现、测试/矩阵、脚本/配置、docs 契约或 origin |

## 0. 复核摘要

- **独立复算结果与正式结果一致**：正式 `java-diff-results.json` 为 `final-20261221-1648-t112`、`preliminary=false/notFinal=false/isFinal=true/formalE2EExecuted=true`、`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`、45/45 已选、`CONSISTENT=34, INTENTIONAL_DIFFERENCE=11, REGRESSION=0, NOT_RUN=0, BLOCKED(ENV)=0`、`exitCode=0`、`metadata.finalMode=true`。SE 用当前未改的 `java_diff_e2e.evaluate_case()` 对结果中保存的 45 例双侧 facts 独立重评：**34/11/0/0/0，逐例状态与正式结果 mismatches=[]**；逐例 `java_facts/rust_facts` 与 90 份归档 case JSON 的 `observation.facts` 全等；180 份日志全部存在非空；9 类覆盖（methods 6/path 5/status 5/headers 7/bodies 7/sse 5/concurrency 2/target-errors 5/multi-client 3 =45）；报告 45 行逐例状态与结果 JSON 全等；无隐藏 REGRESSION/NOT_RUN/BLOCKED，无带非空 differences 的 CONSISTENT。
- **11 项 INTENTIONAL_DIFFERENCE 全部为既有 8 允许码子集且 rust_expect 全满足**（`rust_violations=[]、missing_facts=[]`）：JD-M-06 `OLD_METHOD_REJECTION`（status 200→405）、JD-H-04 `OLD_HEADER_POLICY`（x_remove_present true→false）、JD-SSE-03 `OLD_SSE_ABORT_SEMANTICS`（interrupted false→true）、JD-ERR-01/02/03/05 `OLD_ERROR_MAPPING_500`（500→502）、JD-ERR-04 `OLD_ERROR_MAPPING_500`（200→504）、JD-MULTI-01 `NEW_MULTI_CLIENT`（concurrent_two_clients false→true）、JD-MULTI-02 `NEW_DISCONNECT_WAIT`（after_disconnect_status null→503，reconnect_recovers false→true）、JD-MULTI-03 `NEW_DISCONNECT_WAIT`（reconnect_recovers/proxy_recovers false→true）。无新增允许码，无放宽。
- **echo 三例 JD-M-02/JD-B-02/JD-B-05 按 SE t106 方案 A 为 CONSISTENT**：当前矩阵 compare 为 `status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value`；两侧稳定语义字段全等（含 8 MiB 请求体哈希），raw response `body_sha256/body_len` 仍互异但仅为诊断、不参与 compare；三例 `differences=[]`、`allowed_difference_codes=[]`、非 INTENTIONAL。
- **RC/冻结/清理独立核验通过**：target/release server `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`（9,878,528B、15:09:25）、client `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`（5,801,984B、13:10:34）与 artifacts 固定副本一致；web/out 与固定 artifacts/web-out 均 65 文件/1,087,962B，按 runner 的 `sorted(Path.rglob)` manifest（`sha256  size  relpath` 行 + 尾换行）独立重算 aggregate = `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`；t111 snapshot 39 文件 vs 当前 changed=[]/missing=[]；`origin` 当前 status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`，before/after/final guard JSON（均为 `ok=true` / expectedHead 一致）及 final guard log 存在；正式 run 186 条 cleanupRecords 全 rc=0，`own_pids_terminated=true` 明细 `tasklist_related_images_at_end=[]`。
- **完整性/旧记录**：`evidence-sha256.txt` 293 条（hash+size）全部通过、`artifacts-written-sha256.txt` 10 条全部通过；证据与 artifacts 的 results/transcript 哈希一致；`formal-report-snapshot.md` 与正式报告一致；旧证据 manifest 独立校验：t104 35/35、t105 293/293、t107 303/303、t110 21/21，bad=0、missing=0，旧记录未改写。requirements.md（270,788B/`71f94d6bc6e03e0d…`，mtime 10:24:15）与 wbs-wave2.md（96,638B/`e071840dfde9802c…`，mtime 12:10:23）未被 t112 修改。
- **Harness**：`java_diff_e2e.py` 72,024B/`8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9` 与 t107 changed-files manifest 同一哈希（t112 未改矩阵）；SE 独立跑 `--self-test` exit0：`JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=303 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=True`。runner 73,053B/`26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`，t107 旧版 68,829B/`7a26330f…`；当前代码确认新增仅 opt-in `HTTPX_JAVA_DIFF_FINAL=1` 最终模式标记、`HTTPPROXY_TUNNEL_TOKEN` 环境传令牌（主客户端与 extra client 均不把 token 放 argv）、start 失败调用 partial `stack.stop()`；状态仍由导入的未改 `evaluate_case` 得出。首次失败尝试 `final-20261221-1634-t112` 如实保留在 `final-...-harness-attempt/`：33/11/0/0/1、exit2、JD-B-07 BLOCKED(ENV)（rust-client log `error: unexpected argument '-0'`）；未计入正式结果、无产品代码修改。**但失败尝试 JSON 自身的 isFinal/正式标记/own_pids_terminated 与报告归档清单存在 3 项低严重度问题（见 §5），故本次不能签 pass。**
- **范围诚实**：报告 §6 明确不要求 v2/v3 互通、旧 Java origin-form/旧行为仅对照、echo raw 哈希仅诊断、单机一次性运行、性能不在 R-161 判定、失败尝试透明披露且不作最终结果；报告与 TSE 签名均声明 SE/PM 待签、不宣称项目最终验收。SE 确认无越权。

## 1. 独立核验材料与哈希

| 材料 | 实测大小/SHA-256（完整或前缀） | 核验结果 |
|---|---|---|
| `docs/reports/java-diff-e2e-report.md` | 38,215B / `49f67ac3fcd5a655dea66bf4645e24de965aefea2067fb076444d93a20736964`（mtime 16:54:25） | 与任务给定哈希一致；与证据 `formal-report-snapshot.md` 哈希一致 |
| `target/release/httpx-server.exe` | 9,878,528B / `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`（15:09:25） | 与 artifacts `rust-bin/httpx-server.exe` 及 results metadata.source/pinned 一致；t111 snapshot 一致 |
| `target/release/httpx-client.exe` | 5,801,984B / `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`（13:10:34） | 与 pin 副本及 metadata 一致；t111 snapshot 一致 |
| `web/out`（源与 artifacts/web-out） | 65 files / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` | SE 按 runner 的 WindowsPath 排序 manifest 独立重算，两者一致并与 metadata.webOutPinned 一致 |
| `tests/acceptance/java_diff_e2e.py` | 72,024B / `8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`（14:37:57） | 与 t107 changed-files 哈希一致；自检 303 checks exit0 |
| `tests/acceptance/java_diff_runner.py` | 73,053B / `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`（16:44:04） | 与 results metadata.runnerScriptSha256 / provenance / 报告一致；旧版 t107 68,829B/`7a26330f8640de688701c6d877ffc5ac04bc8fea7b7a9f992e6ed976d7c883ec`（旧源码未另存，变更见 §4） |
| `docs/reviews/java-diff-echo-oracle-se-ruling.md` | 33,522B / `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc` | 未变，与 results metadata.oracleRuling 一致 |
| `docs/test-plan.md` / `tests/acceptance/README.md` | 392,263B / `217690910b2ab7b94687b038ad81c0c93fb12a41b0df2263d3797983d3b3a611`；42,806B / `02b00626c972f6599eb627ab362b7eed4e59c262c45c808d92dc190962687314`（均 16:55:52） | 仅 TSE 文档同步；artifacts-written manifest 已记录 |
| `docs/requirements.md` / `docs/wbs-wave2.md` | 270,788B / `71f94d6bc6e03e0d…`（10:24:15）；96,638B / `e071840dfde9802c…`（12:10:23） | mtime 均早于 t112；R-161/JD 定义、批准集未改 |
| 证据目录 | 294 文件（276 case 文件 + 18 顶层文件），约 1.07MB | 见 §2/§3 |
| 完整 artifacts | 348 文件，约 17.7MB（含 pinned rust-bin/web-out、270+6 case 文件、结果/transcript；`work/` 为空目录） | 见 §2 |
| `origin` | 当前 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` | 与 before/after/final guard JSON head 一致；final guard `ok=true, errors=[], warnings=[], manifestFiles=64` |

## 2. 证据完整性独立校验（SE 自写只读脚本，全部逐文件哈希+大小）

| 清单/交叉项 | 条目/结果 |
|---|---|
| `evidence-sha256.txt`（相对证据目录） | **293 条全部匹配，bad=0，missing=0**（清单自身不在内；294=293+清单自身） |
| `artifacts-written-sha256.txt`（相对 `D:\proxy\new`） | **10 条全部匹配，bad=0，missing=0**：report、runner、矩阵脚本、README、test-plan、review-log、evidence results/provenance/rc-freeze/formal-report-snapshot |
| evidence results vs artifacts results | SHA-256 相同（`5cab820f426731548418aeb3b3fb430c19f8905f295e62393a81c939375b8195`，340,338B） |
| evidence transcript vs artifacts transcript | SHA-256 相同（`15783ffa94e5e9e7b9d9f1445ef81921a63f2046cd8622aa7581da646cf44f7a`，20,768B） |
| formal-report-snapshot vs 正式报告 | SHA-256 相同（`49f67ac3…`） |
| `work/` | 存在但为空（`java-work`/`rust-data` 已删除；无残留数据） |
| 每例证据 | 45 例 ×（`JD-*-{java,rust}.json` + `java-server.log`、`java-client.log`、`rust-server.log`、`rust-client.log`）全部存在；另 JD-MULTI-01/02/03 各多 2 份 extra client/second/reconnect/takeover 日志（+6），合计 276 文件；180 份基础日志最小 496B、最大 5,360B，全非空 |
| 每例 JSON vs 结果 JSON | 90 份 side JSON 的 `observation.facts` 与 results `cases[].java_facts/rust_facts` **全部逐项相等（mismatches=0）**；case JSON `preliminary=false` 全部（无 `preliminary=true` 残留） |
| `cleanupRecords` | 186 条，全部 rc=0（`nonzero=[]`）；transcript 末尾 `own_pids_terminated` 明细 `tasklist_related_images_at_end=[]`；origin cleanup warning 无 |
| 旧证据 manifest 独立校验 | t104 baseline `evidence-sha256` 35/35；t105 293/293；t107 303/303；t110 21/21；**四者 bad=0/missing=0**（未改写） |
| 阶段 A baseline | `http-proxy.jar` 21,157,627B/`9fc33d83…`、`keystore.jks` 2,248B/`d9431cef…`、`ip-whitelist.txt` 0B/`e3b0c442…`、`compression-level.txt` 8B/`d6ee1c2b…` 与报告一致 |

## 3. 正式结果独立复算与抽查

### 3.1 结果 JSON 字段/复算
- 顶层：`schema=httpx.java-diff-results.v1`、`requirement=R-161`、`preliminary=false`、`notFinal=false`、`isFinal=true`、`formalE2EExecuted=true`；`summary.runId=final-20261221-1648-t112`、stage=`WP-TSE-JAVADIFF stage C (FINAL RC formal E2E run; SE independent review and PM JD-05 final gate sign-off pending)`、`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`、`matrix={totalCases:45, selectedCases:45, notSelected:[]}`、`counts={CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、`exitCode=0`；`startedAt=2026-12-21T16:44:17+08:00`、`finishedAt=16:50:13+08:00`（356.3s，与 report/provenance 一致）；`metadata.finalMode=true`、matrix revision=`r161-echo-oracle-plan-a-20261221`、矩阵/runner/ruling 哈希与 §1 一致；每例 `preliminary=false/notFinal=false`（45/45）；checks=`origin_unchanged_clean_before_and_after:true`、`own_pids_terminated:true`。
- **独立重评**：用当前 `java_diff_e2e.CASES`（45）与结果 JSON 保存的 facts 调用未改的 `evaluate_case` → **reeval counts = CONSISTENT 34 / INTENTIONAL_DIFFERENCE 11 / REGRESSION 0**，逐例与正式 status 比对 **mismatches=[]**；`INTENTIONAL` 的 `differences` 与独立重评 diffs 全等，`rust_violations=[]`、`missing_facts=[]`；`CONSISTENT` 中 `differences` 非空者=[]。
- **9 类覆盖**：methods 6、path 5、status 5、headers 7、bodies 7、sse 5、concurrency 2、target-errors 5、multi-client 3（合计 45）。报告 §3 逐例表 45 行全部解析，状态与结果 JSON 逐例一致（rows=45、missing=[]、statuses match=True）。
- transcript/console 末尾有真实 `JAVA_DIFF_FINAL_RESULT status=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW exit=0 counts={"CONSISTENT": 34, "INTENTIONAL_DIFFERENCE": 11, "REGRESSION": 0, "NOT_RUN": 0, "BLOCKED(ENV)": 0}` 与 `CHECK PASS origin_unchanged_clean_before_and_after`、`CHECK PASS own_pids_terminated`（tasklist_related_images_at_end=[]）。

### 3.2 11 项有意差异（全部既有允许码 + rust_expect 满足；逐项由结果 facts 与重评独立确认）

| case | 允许码（既有） | Java→Rust 差异字段/值 | rust_expect |
|---|---|---|---|
| JD-M-06 | `OLD_METHOD_REJECTION` | status 200→405 | status=405 满足 |
| JD-H-04 | `OLD_HEADER_POLICY` | x_remove_present true→false | status=200、x_keep=keep、x_remove_present=false、connection_present=false 满足 |
| JD-SSE-03 | `OLD_SSE_ABORT_SEMANTICS` | interrupted false→true | interrupted=true、events_prefix_len=2 满足 |
| JD-ERR-01/02/03/05 | `OLD_ERROR_MAPPING_500` | status 500→502 | status=502 满足 |
| JD-ERR-04 | `OLD_ERROR_MAPPING_500` | status 200→504 | status=504 满足 |
| JD-MULTI-01 | `NEW_MULTI_CLIENT` | concurrent_two_clients false→true | concurrent_two_clients=true、requests_ok=true 满足 |
| JD-MULTI-02 | `NEW_DISCONNECT_WAIT` | after_disconnect_status null→503；reconnect_recovers false→true | after_disconnect_status=503、reconnect_recovers=true 满足 |
| JD-MULTI-03 | `NEW_DISCONNECT_WAIT` | reconnect_recovers false→true；proxy_recovers false→true | reconnect_recovers=true、proxy_recovers=true 满足 |

8 个允许码仍为 `NEW_DISCONNECT_WAIT/NEW_MULTI_CLIENT/OLD_ERROR_MAPPING_500/OLD_HEADER_POLICY/OLD_PATH_DECODING/OLD_METHOD_REJECTION/OLD_SSE_ABORT_SEMANTICS/OLD_SSE_CONTENT_TYPE_CASE`；本次只触发其中 6 个，`OLD_PATH_DECODING`/`OLD_SSE_CONTENT_TYPE_CASE` 未触发（与报告 §4.1 一致）；`INFO_ONLY` 9 个、new-only 4 个。无 `REGRESSION/NOT_RUN/BLOCKED(ENV)` 任何 case，无未允许差异。

### 3.3 echo 三例（SE t106 方案 A）
- 当前矩阵三例 compare 均为 `status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value`；rust_expect 含状态/方法/长度/期望请求体哈希/rawTarget/host/content-type，允许差异=()。
- JD-M-02：status 200/200、echo_method POST/POST、echo_body_len 15/15、echo_body_sha256 两侧 `779d2f8e…803a5bbc`、target_raw_target 两侧 `/echo?case=jd-m-02`、host_matches true/true、content-type application/json；raw body_len 461/291、raw body_sha256 `2e43011f…`/`6e180935…`（不同，仅诊断）→ **CONSISTENT**。
- JD-B-02：空体 echo_body_len 0/0、echo_body_sha256 两侧 `e3b0c442…`、target `/echo?case=jd-b-03`、host_matches true、content-type json；raw body_len 459/266、raw sha `2da6a227…`/`5da49367…` → **CONSISTENT**（rawTarget 标签沿用现输入，未改）。
- JD-B-05：8,388,608B 两侧、echo_body_sha256 两侧 `b1fd002a…a94acb`、POST、target `/echo?case=jd-b-05`、host_matches true、content-type json；raw body_len 471/301、raw sha `f6e83134…`/`91ade8df…` → **CONSISTENT**。
- 10 个确定性非 echo 端点仍比较 raw `body_sha256`：JD-B-01、B-03、B-04、B-06、B-07、M-01、S-01、S-03、S-04、S-05（自检矩阵独立枚举确认），未扩展到 42 例以外。

### 3.4 原始证据抽查
- 全部 45 例的 case JSON facts 已与结果 facts 全量对账（非仅抽查）；另核对 11 项 intentional 的原始字段值（§3.2 与 case JSON → 结果），echo 三例原始 raw/semantic（§3.3），并核对每例 4 日志非空、JD-MULTI-01/02/03 额外客户端日志存在（second/reconnect/takeover）。各类代表例（SSE-03 中断语义、ERR 映射、MULTI 断连/多客户端、B-05 8MiB、H-04 头策略、M-06 方法）原始 facts 与报告/结果一致；`JD-B-07` 正式结果可正常执行（套件 45/45），其首次 harness 失败仅存在于隔离的 harness-attempt 目录（§4.3）。

## 4. Harness 变更审查与失败尝试透明性

### 4.1 矩阵脚本未改、规则未放宽
- `java_diff_e2e.py` 72,024B/`8ff3f075…` 与 t107 证据 `changed-files-sha256` 中哈希一致；独立 `--self-test` exit0 303 checks（cases=45、categories=9、jd_items=5、ac_items=3、info_only=9、allowed_diffs=8、new_only=4、preflight_ready=True）。
- 当前矩阵 echo 三例 compare/rust_expect 与 SE t106 裁定方案 A 一致；`evaluate_case` 未被 runner 复制/替换（runner 以 `self.evaluate_case` 调用由 e2e 传入的函数），`ALLOWED_DIFFERENCES` 8 项、INFO_ONLY 9 项、其它 42 例的 compare/rust_expect 未改（§3.1 全量重评一致）；`ORACLE_RULING_SHA256=8818419d…` 与 `MATRIX_REVISION=r161-echo-oracle-plan-a-20261221` 均记录在结果/报告。
- 独立核对 42 例 unaffected：除 echo 三例移除 raw `body_sha256` 外，其余 10 个 raw 哈希用例保持、11 个其它 echo 用例保持、其余 compare 均与 t106 审定矩阵一致；本次结果中 31→34 的 +3 CONSISTENT 仅为 echo 三例。

### 4.2 runner 变更（t107 `7a26330f…` 68,829B → t112 `26914db8…` 73,053B）
- 旧 runner 源码未在工作区/旧证据中另存（旧证据 manifest 只记录大小+哈希），无法逐行字节 diff；以下以当前源码审阅、provenance 的 `runnerChangeNote`、t107 旧哈希/大小与首次失败日志交叉确认：
  1. **final 模式**：`Runner.__init__` `self.final_mode = os.environ.get("HTTPX_JAVA_DIFF_FINAL","") == "1"`；仅影响 summary/case 标注（`preliminary=not fm`、`notFinal=not fm`、`isFinal=bool(fm)`、`formalE2EExecuted=bool(fm)`、stage/finalGateStatus）、exit 文案与输出 markdown 标题；**exit code 仍由真实 counts 计算**（REGRESSION→1；NOT_RUN/BLOCKED→2；否则 0），未改 `evaluate_case` 或 counts 汇总；结果 metadata 记录 finalMode、矩阵/runner 真实哈希。正式 provenance 记录命令 `HTTPX_JAVA_DIFF_FINAL=1 python tests/acceptance/java_diff_e2e.py --execute --run-id final-20261221-1648-t112 ...`，对应当前 env 触发逻辑；`isFinal` 是执行模式标记而非由手写通过结论；官方通过仍需真实 34/11/0/0/0 exit0 + SE/PM 签署。
  2. **令牌传递**：`RustStack.start` 与 `start_extra_client` 将 `HTTPPROXY_TUNNEL_TOKEN` 放入 `extra_env`（`self._spawn(..., extra_env={"HTTPPROXY_TUNNEL_TOKEN": token})`），不再用独立 `--token` argv；避免 URL-safe token `-0…` 被 clap 当选项，也避免 argv 暴露密钥。首次失败日志证明确为 `--token` argv 导致 `unexpected argument '-0'`。
  3. **start 失败清理**：驱动外层 `stack.start()` 失败时调用 `stack.stop()` 后再抛出，记录原始错误；该修复仅 tests/acceptance，未动产品代码。
- 未发现 runner 修改 facts 提取/比较字段/允许差异/判定阈值/把失败改判通过的逻辑；官方 45 例独立重评与结果一致，支持这一结论。

### 4.3 首次失败尝试（如实隔离，但归档标注有低级别问题，见 §5）
- 目录 `docs/reviews/evidence/java-diff/final-20261221-1634-t112-harness-attempt/` 8 文件、391,387B（results/console/6 日志与 case JSON），未纳入正式 evidence manifest/artifacts 统计之外的正式结果；正式 run-id 为 `final-20261221-1648-t112`，两者时间不同。
- 该次 JSON：`summary.counts={CONSISTENT:33, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):1}`、exit2；`JD-B-07` BLOCKED reason `rust connectedClients=0 < 1 after 15.0s; client log: error: unexpected argument '-0' found`；`rust-server.log` 显示服务器已启动、代理/隧道监听已 bind；清理记录 184 条 rc=0，但 `checks[own_pids_terminated].detail.tasklist_related_images_at_end` 列出 `"httpx-server.exe","22460"`（未被 cleanupRecords 跟踪/终止的自有残留进程，报告/任务说明由 TSE 后 taskkill）。
- 报告 §6/§7 与 provenance `harnessAttemptBeforeFinal` 如实披露 argv 缺陷、遗留 PID 及已终止、并明确不作最终结果；产品二进制/源码未因此修改（RC 哈希、t111 39 项与 web/out 一致）；随后改用 env token 并加 start cleanup 后干净重跑正式 run。**透明性成立**；但失败 JSON 自身标了 `isFinal=true/formalE2EExecuted=true/finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF` 且 `own_pids_terminated.ok=true`，与 1 BLOCKED/exit2/残留 PID 明细矛盾（仅靠目录名与报告/provenance 澄清）。列为 F-115-03 low（不改变正式结果）。

## 5. Findings（全部 low；报告/归档需修订，SE 不签 pass）

| id | severity | 位置 | 问题 | requiredFix |
|---|---|---|---|---|
| F-115-01 | **low** | `docs/reports/java-diff-e2e-report.md` §7 L174（证据归档清单）；TSE 证据目录 | 报告声明轻量归档含 `changed-files-sha256.txt`，但该文件在最终证据目录及 artifacts 均不存在；实际存在的是 `artifacts-written-sha256.txt`（10 条、SE 校验全部通过，列出 report/runner/矩阵/README/test-plan/review-log/evidence results/provenance/rc-freeze/formal-report-snapshot），且 `evidence-sha256.txt` 293 条也已校验通过。正式结果/证据本身无缺口，但报告文件清单与事实不符，影响可追溯性文字准确性。 | TSE 修订正式报告 §7：将 `changed-files-sha256.txt` 改为实际 `artifacts-written-sha256.txt`（说明其 10 条变更产物覆盖），并统一其它引用；更新报告大小/哈希，并同步 `formal-report-snapshot.md`、`artifacts-written-sha256.txt`、`evidence-sha256.txt`、provenance/report-data 中相应报告哈希（或按 PM 认可的勘误附录方式并重新归档），保持结果 JSON/矩阵/RC 不变；修订后复核。 |
| F-115-02 | **low** | 同报告 §1 L35、§5 L159、§7 L174；证据归档 | 报告以 `origin-guard-before/after/final.json/.log` / `origin-guard-{before,after,final}.json/.log` 描述归档，但 evidence 目录实际只有 before/after/final 三份 JSON 与 `origin-guard-final.log`；before/after 的 `.log` 在 evidence/artifacts 均不存在（before/after JSON 与 provenance `originGuardBeforeRc=0/AfterRc=0` 仍可证明结果）。另 L174 称 cases 为“四份日志（45 例×6 文件）”，实际证据 cases 为 **276 文件 = 45×6（2 JSON + 4 基础日志）+ 6 份额外 multi-client 日志**（JD-MULTI-01 的 second、JD-MULTI-02 的 reconnect、JD-MULTI-03 的 takeover，各 Java/Rust 一份）。实际文件完整无缺口，但清单需准确。 | TSE 修订报告 §1/§5/§7：明确仅 `origin-guard-final.log` 归档，before/after 仅 JSON（若原始 before/after log 仍可得可补归档并更新 evidence manifest；否则把措辞改为实际文件）；将 cases 描述改为 276 文件（45×6 + 6 份额外 multi-client 日志并列出），或同步实际归档；更新报告哈希与相关 manifest/snapshot，保持结果与 RC 不变；修订后复核。 |
| F-115-03 | **low** | `docs/reviews/evidence/java-diff/final-20261221-1634-t112-harness-attempt/`（尤其 `java-diff-results.json`）；`tests/acceptance/java_diff_runner.py` L1223 附近 `own_pids_terminated` 检查；报告 §6 | 失败尝试 JSON 保留 `preliminary=false/notFinal=false/isFinal=true/formalE2EExecuted=true/finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`，且 `checks.own_pids_terminated.ok=true`，但其真实计数为 33/11/0/0/1、exit2、JD-B-07 BLOCKED；`checks.own_pids_terminated.detail.tasklist_related_images_at_end` 明确列出 `"httpx-server.exe","22460"`，184 条 cleanupRecords 不含 PID 22460（该进程由报告/task 说明事后 taskkill）。`own_pids_terminated` 当前仅检查 cleanupRecords 的 rc，不检查 tasklist 残留，名称/语义易误读；失败目录内没有自己的 HANDOFF/README 标注“非最终结果/该 JSON 的 final 标记无效”。正式干净 run 的 186 条 rc=0 且 tasklist_related_images_at_end=[]，正式结果不受影响；报告/provenance 已如实披露，但归档自标识不足且 runner 检查存在潜在误报。 | ① 在失败尝试目录增加只读 `HANDOFF.md`/`README.txt`（不改历史 JSON 本体亦可），明确：该目录仅为 harness 故障尝试、非正式结果/not valid final；isFinal/formalE2EExecuted/finalGateStatus 无法代表执行完成；own_pids_terminated.ok=true 仅代表 184 条已跟踪清理 rc=0，且明细含未跟踪 PID 22460，已事后终止；正式结果为 `final-20261221-1648-t112`。② 报告 §6 补充一句说明该归档 JSON 保留 final 模式标签但已判定无效、不得作为最终证据。③ 后续 harness 修订将 `own_pids_terminated` 改为同时要求 `tasklist_related_images_at_end==[]`（或拆为 `tracked_cleanup_ok` 与 `no_related_processes_left` 两检查并在 detail 报告），不改变判定公式；若在最终 RC 正式结果冻结后修改 runner，须重新记录 runner 哈希/证据或明确推迟到后续版本，不得静默替换；正式 run 无需因本低级别问题重跑（其明细已为空）。完成后 SE 复核。 |

**严重度说明**：三项均为 **low**（文档清单/归档自标识/检查命名语义，均不改变 RC、45 例真实执行、逐例分类、计数、0 REGRESSION/NOT_RUN/BLOCKED、允许差异或产品行为）；无 medium/high、无产品回归、无证据缺失、无口径/放水问题。但报告与归档属于 JD-04/JD-05 证据链的一部分，按 t115 任务要求“若报告需修订……不签 pass”，故本次结论为 **findings（不签 pass）**，待 TSE 修订并由 PM 调度复核后再签 SE 复核通过意见；本文件不代签 TSE/PM，不宣称项目最终验收。

## 6. 正式报告文本/结构与门禁核对（除 §5 low 项外均一致）

- 报告结构齐全：§0 结论摘要、§1 元数据与哈希（OS/Java/Gradle/Node、RC/基线、矩阵/runner/ruling、origin、双副本）、§2 JD-01…JD-05/AC-161.1–3 映射、§3 45 行逐例表、§4 允许集/11 项差异/echo 三例口径/回归缺失、§5 隔离清理/origin/RC 未漂移、§6 范围限制与失败尝试说明、§7 归档可追溯、§8 签署（TSE passed、SE pending、PM pending）。
- 结论/计数/45 行与结果 JSON 及独立重评一致；11 项差异逐项既有码+rust_expect 满足；echo 三例按 t106 裁定方案 A 为 CONSISTENT（非允许差异）；零 REGRESSION/NOT_RUN/BLOCKED；报告明确不要求 v2/v3 互通、旧 Java origin-form/旧行为仅对照、单机 Windows 一次性运行、性能不在 R-161 判定、不越权宣称最终验收/三签；TSE 签 2 passed 与报告自述一致；SE/PM pending，无越权宣称。
- 门禁状态：**SE 独立复核结论 = findings（3 low；不签 pass）→ 待 TSE 修订报告/归档并复核 → PM JD-05 最终门禁签署（pending）→ 最终三签终验（pending）**。本次独立核验未发现需回退 RC/重跑正式 45 例的产品或测试口径问题；修订应仅限报告/归档标注/manifest 与必要的失败目录 HANDOFF，不得改正式结果 JSON、45 例分类、矩阵/ruling/RC 或历史失败 JSON 的既成事实（可另加说明）。

## 7. 签署

| 项 | 内容 |
|---|---|
| SE 独立复核（结果/证据/口径/RC） | **实质核验通过**：45/45、34 CONSISTENT/11 INTENTIONAL_DIFFERENCE/0 REGRESSION/0 NOT_RUN/0 BLOCKED、exit0；11 项全部既有允许码且 rust_expect 满足；echo 三例方案 A CONSISTENT；RC/frozen/pinned/web-out/origin/旧证据/清理 186 rc0 全部独立核验通过；harness 变更未放宽规则、首次失败已隔离且披露。 |
| SE 复核结论（正式签署） | **findings（3 low：F-115-01/F-115-02/F-115-03）；不签 pass；** 待 TSE 修订正式报告证据清单/日志与文件数描述、失败尝试目录自标识（及 runner 残留检查后续加固）并更新相关哈希/manifest 后，由 PM 调度 SE 复核；复核通过前 JD-05 最终门禁仍 pending。 |
| TSE（签 2） | passed（t112，报告所述；本次不改） |
| PM JD-05 最终门禁/最终验收 | **pending**；SE 不代签 PM/TSE，不宣称最终三签/项目最终验收通过。 |

*SE 独立复核 t115 · 2026-12-21 · 结果/证据/口径/RC 独立核验通过；因 3 项 low 报告/归档修订项，结论 = findings（不签 pass）；仅写 `docs/reviews/java-diff-final-se-review.md` 与 `review-log.md`。*