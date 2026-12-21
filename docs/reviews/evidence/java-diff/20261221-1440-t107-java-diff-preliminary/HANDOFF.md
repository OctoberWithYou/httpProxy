# WP-TSE-JAVADIFF 阶段 B2（t107）交接 —— SE t106 方案 A 修订 + 全新 45 例预跑（PRELIMINARY / NOT_FINAL）

- Run ID：`20261221-1440-t107-java-diff-preliminary`（新 run-id；**未覆盖旧 t105**）
- 任务：`t107`（TSE，attempt 1）；日期：2026-12-21 14:39:47–14:46:44（Asia/Shanghai）；耗时 417.3s
- 属性：**PRELIMINARY / NOT_FINAL**；结果 JSON `preliminary=true, notFinal=true, isFinal=false, finalGateStatus=PRELIMINARY_NOT_FINAL`。**不是 R-161 最终通过/最终门禁/最终验收**；`docs/reports/java-diff-e2e-report.md` 仍为 NOT_RUN 模板（仅加 echo oracle 注记/元数据占位），未填最终通过；未签 R-161/最终门禁。
- 退出码：**0**（按修订矩阵：REGRESSION=0 且 NOT_RUN=0/BLOCKED=0）；exit 0 仅是**预跑**按规则无 REGRESSION/NOT_RUN/BLOCKED，不等于最终门禁通过。

## 1. 新预跑结果（45/45 全新真实执行）

| 状态 | 数量 |
|---|---:|
| CONSISTENT | **34** |
| INTENTIONAL_DIFFERENCE | **11** |
| REGRESSION | **0** |
| NOT_RUN | **0** |
| BLOCKED(ENV) | **0** |

按类别：

| category | CONSISTENT | INTENTIONAL_DIFFERENCE | REGRESSION |
|---|---:|---:|---:|
| methods | 5 | 1 | 0 |
| path | 5 | 0 | 0 |
| status | 5 | 0 | 0 |
| headers | 6 | 1 | 0 |
| bodies | 7 | 0 | 0 |
| sse | 4 | 1 | 0 |
| concurrency | 2 | 0 | 0 |
| target-errors | 0 | 5 | 0 |
| multi-client | 0 | 3 | 0 |
| **合计** | **34** | **11** | **0** |

- **echo 三例（按 SE t106 方案 A 修订后的新预跑）全部 CONSISTENT（非 INTENTIONAL、无允许差异码）**，`differences=[]、rust_violations=[]、missing_facts=[]`：
  - `JD-M-02` POST `/echo?case=jd-m-02` 15B：java/rust 均 status=200、echo_method=POST、echo_body_len=15、echo_body_sha256=`779d2f8e2ea4509fb0a0b0be9bb7068d500f41216c8563658a8495c6803a5bbc`、target_raw_target=`/echo?case=jd-m-02`、echo_host_matches_target=true、resp_content_type_value=`application/json`；raw response `body_sha256` 仍观测到差异并保留于 raw 证据（java `b690b954…` vs rust `ba2e684e…`），**仅作诊断、不参与规范比较**。
  - `JD-B-02` POST `/echo?case=jd-b-03` 空体（历史输入保持不改名）：两侧 status=200、echo_method=POST、echo_body_len=0、echo_body_sha256=`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`、target_raw_target=`/echo?case=jd-b-03`、host 匹配 true、content-type `application/json`；raw `body_sha256` 差异仍保留（java `d864c7d5…` vs rust `10df21c8…`）。
  - `JD-B-05` POST `/echo?case=jd-b-05` 8MiB：两侧 status=200、echo_method=POST、echo_body_len=8388608、echo_body_sha256=`b1fd002ae7e8cc46eb2fd4253f102e93f711e0b22b94ee4f4f80fd3e27a94acb`、target_raw_target=`/echo?case=jd-b-05`、host 匹配 true、content-type `application/json`；raw `body_sha256` 差异仍保留（java `e6ecefc3…` vs rust `d90540c8…`）。
- 11 个 INTENTIONAL_DIFFERENCE（全部既有码、Rust 满足 rust_expect，与 t105 分布/事实一致）：
  - `JD-M-06` TRACE：旧 Java 实测 200 转发 vs Rust 405 → `OLD_METHOD_REJECTION`
  - `JD-H-04` hop-by-hop：旧保留 `X-Remove`（x_remove_present=true）vs Rust 过滤（false，保留 X-Keep=keep）→ `OLD_HEADER_POLICY`
  - `JD-SSE-03` /sse/abort：旧 interrupted=false/clean_end=true vs Rust 200 流 2 事件后无终止 chunk 提前 EOF → interrupted=true、events_prefix_len=2 → `OLD_SSE_ABORT_SEMANTICS`
  - `JD-ERR-01/02/03/05`：旧 Java 500 vs Rust 502 → `OLD_ERROR_MAPPING_500`（JD-ERR-05 Rust=502）
  - `JD-ERR-04` timeout：旧 Java 无超时约 8.24s 返回 200 vs Rust（1500ms）约 1.52s 返回 504 → `OLD_ERROR_MAPPING_500`
  - `JD-MULTI-01`：旧单隧道/第二 Java client 3s 未握手（concurrent_two_clients=false，单请求 200）vs Rust connectedClients=2、两请求 200 → `NEW_MULTI_CLIENT`
  - `JD-MULTI-02`：旧断连后无 HTTP 响应、新 client 未恢复（None/false）vs Rust 503 `NO_CLIENT_CONNECTED` 等待、新 client 接入恢复 200 → `NEW_DISCONNECT_WAIT`
  - `JD-MULTI-03`：旧杀活动 client 后未恢复（false/false）vs Rust 新 client 接管恢复 true/true → `NEW_DISCONNECT_WAIT`
- 其余 31 例 CONSISTENT（methods 不含 M-02 的 4 + path 5 + status 5 + headers 6 + bodies 不含 B-02/B-05 的 5 + sse 4 + concurrency 2 = 31；加 echo 3 = 34）：path 含 `%2F`/dot/`..`/`//`/`%20`/`+`；headers 含重复 X-Dup `["one","two"]`、重复 Set-Cookie `["a=1","b=2"]`、Host 重建、大小写；bodies 含 8MiB 响应、gzip 原始+解压语义；SSE-01/02/04/05；并发 12 `/ok`、8 个不同 `/slow` distinct=8；**10 个确定性非 echo 端点 raw `body_sha256` 仍严格比较并全部一致**（JD-M-01、JD-S-01/S-03/S-04/S-05、JD-B-01/B-03/B-04/B-06/B-07）。
- 未发现任何其它差异/产品回归；未放宽规则、未改写旧 t105。

## 2. SE t106 裁定执行 / 矩阵修订（方案 A）

- 裁定文档：`docs/reviews/java-diff-echo-oracle-se-ruling.md`（SE t106，2026-12-21，33,522B，SHA-256 `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`，未改动）；矩阵 revision：**`r161-echo-oracle-plan-a-20261221`**。
- `tests/acceptance/java_diff_e2e.py`（新 72,024B / SHA-256 `8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`；旧 t105 矩阵 63,777B/`460a7553…` 保留为历史记录）：
  - 仅三例 `compare` 改为 `("status","echo_method","echo_body_len","echo_body_sha256","target_raw_target","echo_host_matches_target","resp_content_type_value")`；**raw `body_sha256` 已移除**；B-05 补 `echo_method`；未加入 raw `body_len`/`req_user_agent`/客户端生成头。
  - 三例既有 `rust_expect` 条目（status=200、echo_method=POST、echo_body_len=15/0/8388608）原样保留；补强稳定期望：`target_raw_target` 分别 `/echo?case=jd-m-02`、`/echo?case=jd-b-03`（历史输入保持不改名）、`/echo?case=jd-b-05`；`echo_host_matches_target=true`；`resp_content_type_value="application/json"`；并加固定输入 `echo_body_sha256` 绝对值 `779d2f8e…` / `e3b0c442…` / `b1fd002a…`（SE 推荐可选项，已加入）。B-05 新期望 `echo_method="POST"`。
  - 其余 42 例 compare/rust_expect/allowed **未动**；raw `body_sha256` 严格比较恰为 10 个确定性非 echo 端点（JD-M-01、S-01/S-03/S-04/S-05、B-01/B-03/B-04/B-06/B-07；旧 13→新 10）；`ALLOWED_DIFFERENCES` 仍 **8**、`INFO_ONLY` 不变、**`evaluate_case()` 未改**；raw `body_len/body_sha256/body_preview` 仍由 runner 记录在 raw 观察/诊断中（三例对新跑 raw 哈希差异可见，如 §1 所列）。
  - 新增强制自检（207 → **303 checks**）：三例精确语义 compare 集（无 raw body_sha256/body_len）、全部稳定 rust_expect、无 allowed；10 个确定性 raw 哈希 case 仍含 `body_sha256`；`ALLOWED_DIFFERENCES==8`；矩阵 revision/裁定文件 SHA-256 校验；用旧 t105 保存 facts 调未改 `evaluate_case()` 重评三例 CONSISTENT；对每例篡改 Rust `echo_body_sha256`/`echo_body_len`/`echo_method`/`status`/`echo_host_matches_target` → REGRESSION；缺失 Java `echo_body_sha256` → REGRESSION/missing_facts；缺失 Rust `echo_host_matches_target` → REGRESSION/rust_violations；非 echo `JD-M-01`/`JD-B-04` raw `body_sha256` 篡改仍 REGRESSION；plan 记录 matrixRevision/oracleRuling。
  - `build_plan` 增加 `matrixRevision`、`oracleRuling`；`--execute` 将 revision/裁定元数据写入结果 `summary` 与 `metadata.matrix`（含新矩阵脚本/runner 脚本 SHA-256）。
- `tests/acceptance/java_diff_runner.py`（新 68,829B / SHA-256 `7a26330f8640de688701c6d877ffc5ac04bc8fea7b7a9f992e6ed976d7c883ec`；旧 `09f7b1a3…`）：**仅**在 summary/metadata 增加 matrixRevision/oracleRuling/脚本哈希记录；facts 提取/驱动逻辑/规则未改。
- `tests/acceptance/README.md`（新 34,519B / SHA-256 `389b1c1b253e5072395700ef99f949f0e5fbc7cc37a428aef5cdf656fb6b2ec8`）：保留旧 t105 历史（31/11/3、exit 1、旧矩阵假阳性、旧脚本/结果哈希）；记录 SE t106 裁定、矩阵修订、新预跑 34/11/0/0/0 exit 0、阶段 C 预期/交接；更新 self-test 303 checks。
- `docs/test-plan.md`（391,322B / SHA-256 `b399617cb04adb5d232a9aa9b88a7a895b279c5c234af54c57b2ce60c21bcc85`）：仅 §8.12-2 methods/bodies 两行 + 表后 echo oracle 注记 + §8.12-4 一条 bullet；§8.12-3 允许差异表未改。注记说明三例稳定语义比较/raw 仅证据、原因、10 个确定性端点仍严格、允许集仍 8、B-02 历史路径保持、旧 t105 保留。
- `docs/reports/java-diff-e2e-report.md`（19,573B / SHA-256 `a06f9833b1a49bed0d6b08b08bef04b2064986d915d3cd0c8e717d5170a3eba2`）：仅加 echo oracle 注记、§1 元数据占位（`{{matrix_revision}}`/`{{matrix_script_sha256}}`/`{{oracle_ruling}}`）、§3 注记；**仍为 NOT_RUN 模板/非通过**，未填最终通过，未改模板为最终报告。
- 未改：`requirements.md`、`wbs-wave2.md`、R-161/JD 定义、`ALLOWED_DIFFERENCES`、`INFO_ONLY`、`evaluate_case()`、旧 t105 artifacts/evidence、`docs/reviews/java-diff-echo-oracle-se-ruling.md`、`review-log.md`、生产代码/web/scripts/root README、origin。`code` 旧矩阵/新矩阵/裁定哈希见 `provenance.txt`、`changed-files-sha256.txt`。

## 3. 自检与离线补充重评（不替代新运行）

- `python tests\\acceptance\\java_diff_e2e.py --self-test` → exit 0：`JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=303 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=True`（日志 `t107-java-selftest.log`）。
- `--list-cases` → exit 0，45 行（`t107-list-cases.log`）；`--plan --run-id t107-plan-audit --json-out ...` → exit 0，plan JSON 含 `matrixRevision=r161-echo-oracle-plan-a-20261221`、`oracleRuling`（t106/path/sha256）、45 cases（`t107-plan.log`、`t107-plan.json`）。
- `python tests\\acceptance\\selftest.py` → exit 0 `SELFTEST_SUMMARY: run=26 failures=0 errors=0 skipped=0 / SELFTEST: OK`；`check_matrix.py` → exit 0 `COVERAGE: OK`、`supplementary=R-161 ok=True counted_in_main_stats=False`（`t107-acceptance-selftest-pre.log`、`t107-check-matrix-pre.log`；最终复跑日志亦归档）。
- **旧 t105 保存 facts 离线重评**（补充审计，**不是新运行、不替代新预跑/阶段 C、不改旧 t105 产物**；`t107-offline-reeval-t105.json/.log`）：`JD-M-02 => CONSISTENT diffs=[] rust_violations=[] missing=[]`；`JD-B-02 => CONSISTENT …`；`JD-B-05 => CONSISTENT …`；raw `body_sha256` 差异仍记录（`raw_body_sha256 still recorded=True`）；脚本读旧 `docs/reviews/evidence/java-diff/20261221-1418-t105-java-diff-preliminary/java-diff-results.json`（sha256 `054403aa…`），调用未改 `evaluate_case()`；旧 t105 结果文件与旧证据未改（`oldT105ResultsSha256=054403aa…`，`oldT105Overwritten=False`）。

## 4. 新预跑固定副本/元数据/隔离/清理

- **实际使用的 pinned 副本（run 开始从 `target\\release` 复制并校验）**：
  - `httpx-server.exe`：**9,860,096 B**，source mtime `2026-12-21T14:26:25+08:00`，sha256 `ae44defbd016a1bea6be8c5778e8701cded990b2a4e7058381244472d11b1ff7`（source/pinned 相等）
  - `httpx-client.exe`：**5,801,984 B**，source mtime `2026-12-21T13:10:34+08:00`，sha256 `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`
  - `web/out` pinned：65 files / 1,087,962 B / aggregateSha256 `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`
  - Java baseline 复用阶段 A `docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline`：`http-proxy.jar` 21,157,627 B/`9fc33d83…`；keystore 2,248B/`d9431cef…`；空 whitelist；level=3；源 commit `d64ae14…`。
- 环境版本由 runner metadata 记录（Windows 11 / Python 3.13.15 / Oracle GraalVM Java/javac 21.0.8 / Gradle 9.0.0 / Node v24.13.0 / rustc/cargo 1.100.1）。**该 pinned 构建仍是当前可用 release，不是 WP-11 最终签收 RC；正式阶段 C 必须换成最终 RC 重跑。**
- origin：before/after HEAD `d64ae14ab4fcba4422797012d37c149a50881614`、status/diff 空、origin_guard before/after exit 0 CLEAN（`origin-before.txt`/`origin-after.txt`/`origin-guard-*.json`）；未写 origin。
- 清理：自有 Java/Rust 进程（含 multi-client 额外 client）逐个由 `taskkill /T /F` 清理，`cleanupRecords=186` 条全 rc=0；`own_pids_terminated=True`；`tasklist` 相关镜像为空；`work/java-work`、`work/rust-data` 已删除（`work` 空）；无残留 Java 进程；artifacts 保留固定副本（rust-bin/web-out）与 cases/结果/日志（~18MB）；证据轻量归档见 §5。
- `java_diff-results.json` 元数据含 `matrix.revision=r161-echo-oracle-plan-a-20261221`、`matrix.scriptSha256=8ff3f075…`、`matrix.runnerScriptSha256=7a26330f…`、`matrix.oracleRuling.sha256=8818419d…`；summary `preliminary=true, notFinal=true, isFinal=false, finalGateStatus=PRELIMINARY_NOT_FINAL, exitCode=0`；checks `origin_unchanged_clean_before_and_after=True`、`own_pids_terminated=True`。

## 5. 证据索引

- **轻量归档（本目录）**：`java-diff-results.json`、`java-diff-report.md`、`transcript.log`、`cases/<id>/<id>-{java,rust}.json` + `java-server.log`/`java-client.log`/`rust-server.log`/`rust-client.log`（45 例齐全）、`origin-guard-before/after.json`、`origin-before.txt`、`origin-after.txt`、`provenance.txt`、`changed-files-sha256.txt`、`t107-java-selftest.log`、`t107-list-cases.log`、`t107-plan.log`、`t107-plan.json`、`t107-offline-reeval-t105.{log,json}`、`t107-acceptance-selftest-pre.log`、`t107-check-matrix-pre.log`、`t107-preliminary-run.log`、`evidence-sha256.txt`（全量，含 HANDOFF）。
- **完整 artifacts**：`D:\\proxy\\new\\tests\\artifacts\\20261221-1440-t107-java-diff-preliminary\\java-diff\\`（pinned `rust-bin/`、`web-out/`、`cases/`、结果/报告/transcript）。
- 旧 t105 历史证据（未改）：`docs/reviews/evidence/java-diff/20261221-1418-t105-java-diff-preliminary/`；旧矩阵脚本 SHA-256 `460a7553…`、旧结果 SHA-256 `054403aa…` 记录于 `provenance.txt`。
- 裁定：`docs/reviews/java-diff-echo-oracle-se-ruling.md`（`8818419d…`，33,522B）；阶段 A baseline：`docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline/`。

## 6. 残余风险与阶段 C 交接

- 残余风险：本预跑使用 t102 返修期间的当前 release（`ae44defb…`，14:26:25），**不是最终 RC**；正式结论必须阶段 C 在 WP-11 最终签收构建/最终 RC 上重跑；旧 Java 旧行为（origin-form、单活动隧道/断连不恢复）与 SSE/infinite chunk 观察口径按 t105 README 限制；driver 不做 normalization、raw echo 哈希差异仍保留证据仅不作三例规范比较；矩阵修订仅修三例 oracle，不改变 JD-02/JD-03/JD-05 语义/允许集。
- **阶段 C 待 PM 另建**（WP-11 最终签收 RC 后）：固定最终 release server/client + web/out 哈希；用本修订矩阵（`r161-echo-oracle-plan-a-20261221`，脚本 `8ff3f075…`、自检 303 checks）执行 `python tests\\acceptance\\java_diff_e2e.py --execute --run-id final-<date> --rust-server-bin <最终 server> --rust-client-bin <最终 client> --web-out <最终 web/out> --java-baseline-dir <A baseline>`；要求按修订矩阵 **0 REGRESSION、0 NOT_RUN/BLOCKED**；归档 `docs/reviews/evidence/java-diff/<final-run-id>/`（含结果 JSON/逐例观察/日志/矩阵 revision/脚本 SHA/裁定哈希/origin CLEAN/清理证明）；由 TSE 填正式 `docs/reports/java-diff-e2e-report.md`（保持模板注记：echo 三例 raw `body_len/body_sha256` 仅观察证据不参与分级，报告元数据记录本裁定/矩阵 revision），SE 复核差异口径、PM 最终门禁签署。**不得以 t105 历史或本 t107 预跑替代阶段 C/最终 R-161 通过。**

*t107 阶段 B2 预跑完成（PRELIMINARY / NOT_FINAL）：按 SE t106 方案 A 最小 oracle 修正，全新 45/45 预跑 CONSISTENT=34 / INTENTIONAL_DIFFERENCE=11 / REGRESSION=0 / NOT_RUN=0 / BLOCKED(ENV)=0 / exit 0；旧 t105 保留不改写；未改最终报告为通过/未签最终验收。*