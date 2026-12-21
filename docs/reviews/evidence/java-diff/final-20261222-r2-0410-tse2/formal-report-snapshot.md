# Java 差分 E2E 正式报告（R-161 / JD-01…JD-05 / AC-161.1–AC-161.3）— R2 最终 RC 正式重跑

> **状态：R2 最终 RC（C1 修复后）正式 E2E 已执行完成 — `CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0、exit=0`；TSE 签 2 `passed`（2026-12-22）；SE 独立复核（t152 待派）与 PM JD-05 最终门禁签署待完成（pending）。** 本报告不宣布项目最终验收/最终三签已通过，最终验收 = 三签齐全（SE/TSE/PM；`docs/reviews/final-signoff.md`）+ 本报告无 REGRESSION、无 NOT_RUN/BLOCKED。
>
> **R2 取代说明（2026-12-22，t151）**：本报告为 **R2 新最终 RC**（PM 三签冻结；C1 修复后）上的正式重跑，**取代** t112/t117 版报告（对应旧 RC `c280bff6…`/`7a05a699…`）。旧 RC 在 t137 冻结后因 QA-AUTH-C1（`httpx-client --token` 连字符令牌被 clap 拒收，R-52/AC-52.2）被 t144 修复并被 t147 重新冻结的 **R2**（server `6578fa3a…` 未变、client **`bfea9af0…`** 含 C1 修复）取代；旧 t112 结果/报告/证据 **历史保留不改写但已过期**（旧报告快照保存于本次证据 `formal-report-snapshot-pre-r2.md`，43,523B / `6ad287c8a2b2fdd692c2b059d42786ed083d1a94895a120029f4c1c8a1e4a8f0`）。旧 t141 未执行（挂旧 QA 依赖已停用）；本次为 R2 域新任务 t151。
>
> 权威口径：[`requirements.md`](../requirements.md) v1.1 §9.1 R-161/JD-01…JD-05/AC-161.1–AC-161.3；[`wbs-wave2.md`](../wbs-wave2.md) v1.2 `WP-TSE-JAVADIFF`；[`test-plan.md`](../test-plan.md) §8.12；SE 裁定 [`java-diff-echo-oracle-se-ruling.md`](../reviews/java-diff-echo-oracle-se-ruling.md)（t106，2026-12-21，SHA-256 `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`）；矩阵/分类器 [`tests/acceptance/java_diff_e2e.py`](../../tests/acceptance/java_diff_e2e.py)（45 例，修订 `r161-echo-oracle-plan-a-20261221`）。不要求旧 Java v2 与新 HPX3 v3 跨版本互通（R-145 非目标）；两栈各自完整 Server+Client 对同一类本地目标黑盒对照。
>
> **修订记录**：t112（2026-12-21）旧 RC 首次正式执行 → t117（2026-12-21，SE t115 3 low 修订；旧报告 43,523B/`6ad287c8…`，旧证据 `final-20261221-1648-t112/` 保留不改写）→ **t151（2026-12-22，R2 新最终 RC 正式重跑；本版）**：使用未改的矩阵 `r161-echo-oracle-plan-a-20261221`（`java_diff_e2e.py` 72,024B/`8ff3f075…`）、runner `java_diff_runner.py` 73,053B/`26914db8…`、SE t106 裁定 `8818419d…` 与旧 Java baseline 临时副本，在 R2 release（server `6578fa3a…`/client `bfea9af0…`/web-out `d6ca7513…`）上**真实重跑 45 例**；**未改**矩阵脚本/runner/允许差异/判定规则/阈值/旧证据/旧报告快照；结果 `34/11/0/0/0, exit 0`；新证据 `docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`；新报告快照 `formal-report-snapshot.md` 与本报告逐字节一致。SE 复核与 PM JD-05 最终门禁签署 pending，TSE 不自行签 review pass/最终门禁。

## 0. 结论摘要

| 项 | 结果 |
|---|---|
| Run ID / 日期 | **`final-20261222-r2-0410-tse2`** / 2026-12-22（`2026-12-22T04:07:07+08:00` – `2026-12-22T04:13:34+08:00`，**387.0s**） |
| 运行属性 | **R2 最终 RC 正式 E2E 执行**：`preliminary=false, notFinal=false, isFinal=true, formalE2EExecuted=true`；`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF` |
| 用例总数 / 已执行 | 45 / **45**（9 类全覆盖；每例真实双侧执行） |
| CONSISTENT | **34** |
| INTENTIONAL_DIFFERENCE | **11**（全部既有批准差异码；均满足 rust_expect） |
| REGRESSION | **0** |
| NOT_RUN / BLOCKED(ENV) | **0 / 0** |
| 退出码 | **0**（0=无 REGRESSION 且无 NOT_RUN/BLOCKED；不是最终门禁签署） |
| 最终门禁结论（JD-05） | **未签/待签**：TSE 执行/验证签 2 `passed`（2026-12-22）；SE 独立复核 R2（t152 待派）待完成；PM 最终门禁签署待完成；三签齐全前不得写“最终验收通过”。 |

**最终门禁统一措辞**：最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；除用户书面豁免并记录风险外不得跳过）。本次 R2 正式执行已满足 0 REGRESSION/0 NOT_RUN/BLOCKED 并提交 TSE 签 2；SE 复核和 PM 最终门禁签署由后续流程完成。

## 1. 运行元数据与哈希（JD-01 / JD-04 / AC-161.3）

| 项 | 值 |
|---|---|
| OS / Python | Windows 11（runner metadata `win32 Windows_NT`）/ Python 3.13.15 |
| Java / javac | `java version "21.0.8" 2025-07-15 LTS`（Oracle GraalVM JDK 21.0.8；`javac 21.0.8`） |
| Gradle | 9.0.0（阶段 A 系统 Gradle 构建 Java baseline jar；本次 R2 正式 E2E 复用已归档 baseline jar，不调用 Gradle） |
| Node | v24.13.0 |
| Rust 二进制版本 / 构建工具链 | `httpx-server 0.1.0` / `httpx-client 0.1.0`；构建工具链经 TSE t147 独立验证为 cargo/rustc 1.100.1（本 E2E 只运行固定 release 二进制、不调用 cargo；metadata `environment.rustc/cargo=null` 因 runner PATH 未含 rustc/cargo，不表示缺失工具链） |
| `origin` 路径 / HEAD | `D:\proxy\origin` / `d64ae14ab4fcba4422797012d37c149a50881614`（初始=最终） |
| `origin` 执行前 status/diff | 空 / 空（statusClean=True，diffClean=True） |
| `origin` 执行后 status/diff | 空 / 空（statusClean=True，diffClean=True） |
| origin_guard.py | before exit **0** CLEAN；after exit **0** CLEAN；收尾 final exit0 CLEAN（`origin-guard-before.json`、`origin-guard-after.json`、`origin-guard-final.json` + 唯一日志 `origin-guard-final.log`（before/after 仅有 JSON，无 .log 文件）） |
| Java baseline（只读阶段 A 产物复用，不重建） | `docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline`；源 commit `d64ae14ab4fcba4422797012d37c149a50881614`（阶段 A 只读副本核验） |
| Java jar | `http-proxy.jar` 21,157,627B / SHA-256 `9fc33d83a141a72844c8e9bc7b7ff15180679c401a6f5808dc4c5ffb859c085a`（运行前后一致） |
| Java keystore / config | `keystore.jks` 2,248B / `d9431cefc9ec799510079389560ba35598652c4dc84ba6e7510a1493f321d16c`（测试 JKS）；`ip-whitelist.txt` 0B（空白名单=disabled，测试专用覆盖，避免旧版默认仅 121.15.186.83 导致 403）；`compression-level.txt` 8B / `d6ee1c2b7dfad4f349d358418e69b3e226581354f911d8292deb7662673266bd`（level=3） |
| Java 运行隔离 | 每次 Java 运行在临时 `java-work/` cwd 复制上述 4 份 baseline 材料并启动真实 `java -jar http-proxy.jar server <https> <tcp>` + `client 127.0.0.1:<tcp> http 127.0.0.1:<targetPort>`；不写 origin；不运行 gradle/keytool；日志/metrics 留在临时目录；每 case 结束 taskkill 自有进程 |
| **R2 Rust 最终 RC server（固定副本）** | `target/release/httpx-server.exe` **10,036,736B**，mtime `2026-12-22T01:05:31.305+08:00`，SHA-256 **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`**；复制到 `<out>/rust-bin/httpx-server.exe` 校验 source=pinned=`6578fa3a…`；运行前后源文件/副本未变 |
| **R2 Rust 最终 RC client（固定副本）** | `target/release/httpx-client.exe` **5,807,104B**，mtime `2026-12-22T02:23:51.343+08:00`，SHA-256 **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（C1 修复后新 client；旧 `1dd2ce4a…` 已替换）；pinned 校验一致；运行前后未变 |
| Rust web/out（固定副本） | **65 files / 1,087,962B / aggregate SHA-256 `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`**（sha256 of sorted `sha256␠␠size␠␠relpath` lines + 尾换行；源/固定副本一致，运行前后未变） |
| R2 最终 RC 冻结核对 | 与 TSE t147 冻结的 R2 身份一致（server `6578fa3a…` / client `bfea9af0…` / web-out `d6ca7513…`；803 文件快照 aggregate `92a9bf9d…`）；`rc-freeze-verification.json` 记录运行前后 target/release 两二进制 size/mtime/SHA-256、web-out 65 文件/1,087,962B/aggregate、origin HEAD/clean 与预期全部一致（`allMatch=true`）；运行前后源文件/副本未变 |
| 矩阵 revision | **`r161-echo-oracle-plan-a-20261221`**（未改） |
| 矩阵脚本 | `tests/acceptance/java_diff_e2e.py` 72,024B / SHA-256 `8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`（与 t107/t112 同一矩阵，未修改；`--self-test` 303 checks 通过；`check_matrix.py` COVERAGE OK） |
| 运行器脚本 | `tests/acceptance/java_diff_runner.py` 73,053B / SHA-256 `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`（与 t112 定稿同一 runner，未修改；最终模式经 `HTTPX_JAVA_DIFF_FINAL=1` 启用；未改 compare/rust_expect/facts/evaluate_case/允许差异/判定逻辑） |
| SE 裁定 | `docs/reviews/java-diff-echo-oracle-se-ruling.md` 33,522B / `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`（t106，2026-12-21；方案 A；未改） |
| 证据归档目录 | `D:\proxy\new\docs\reviews\evidence\java-diff\final-20261222-r2-0410-tse2`；完整 artifacts（含 pinned rust-bin/web-out、cases、transcript、work 清理后残余空目录）：`D:\proxy\new\tests\artifacts\final-20261222-r2-0410-tse2\java-diff`（348 文件 / 17,879,073B） |
| 运行环境序 | R2 两套 QA 全量复测（t148 qa-auth、t149 qa-proxy）完成并空闲后，TSE 串行独占执行本 45 例（运行期间无其它重负载并行；运行中无其它 owner 写入 release/矩阵/旧证据） |

## 2. JD-01…JD-05 / R-161 / AC-161 映射与覆盖声明

| JD | 含义 | 本次覆盖与证据 |
|---|---|---|
| JD-01 | 隔离/元数据/哈希（只读 origin 副本隔离、完整记录版本与哈希、清理） | R2 身份与固定副本见 §1；Java 仅用阶段 A 只读 baseline 的临时 cwd、不写 origin；Rust 固定 release 副本 + 独立 dataDir/动态端口；origin 前后 git status/diff 空、origin_guard before/after/final CLEAN；**186 条 cleanupRecords 全 rc=0**、own_pids_terminated=true 且 `tasklist_related_images_at_end=[]`（无残留）；`rc-freeze-verification.json`、`origin-*`、`run-times.json`。 |
| JD-02 | 9 类黑盒对比维度 | 45/45 真实执行，覆盖 methods/path/status/headers/bodies/sse/concurrency/target-errors/multi-client 全部 9 类；每例双侧原始观察 `cases/<id>/<id>-{java,rust}.json` + 4 份基础日志（`java-server.log`/`java-client.log`/`rust-server.log`/`rust-client.log`）；multi-client 3 例另有 6 份额外 client 日志（见 §7，cases 共 276 文件）。 |
| JD-03 | 分级与允许差异 | 34 CONSISTENT、11 INTENTIONAL_DIFFERENCE（全部既有 8 项批准集内码且 Rust 满足 rust_expect）、0 REGRESSION；未新增/放宽允许差异，未改 evaluate_case；11 项逐条依据见 §4。 |
| JD-04 | 报告与证据 | 本正式报告 + `java-diff-results.json`（final 标志、metadata、45 cases、checks、cleanupRecords）+ 45 例双侧 JSON/日志 + transcript + origin guards + `provenance.txt` + 全量 `evidence-sha256.txt`；归档见 §7。 |
| JD-05 | 最终门禁 | 本次 R2 正式执行 REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0；TSE 签 2 passed（2026-12-22）；**SE 独立复核（t152 待派）与 PM JD-05 最终门禁签署 pending**，本报告不宣称最终验收/三签齐全。 |

**AC 映射**：AC-161.1（两栈真实全链路执行与逐例观察）→ §3 45 行 + `cases/**`；AC-161.2（按批准集分级/证据/无回归）→ §4 + `java-diff-results.json`；AC-161.3（origin 只读/clean/哈希可追溯）→ §1 + `origin-*`/`rc-freeze-verification.json`。R-161/JD-01…05/AC-161.1–3 语义与 requirements/wbs 未修改。

## 3. 逐项对比表（45 例；每例真实执行、双侧观察与分级）

| 用例 ID | 类别 | 分级 | 差异/原因（含允许码） | 证据（归档内相对路径） |
|---|---|---|---|---|
| JD-M-01 | methods | **CONSISTENT** | 全部比较维度一致 | `cases/JD-M-01/JD-M-01-java.json`、`cases/JD-M-01/JD-M-01-rust.json` + `cases/JD-M-01/JD-M-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-M-02 | methods | **CONSISTENT** | 全部比较维度一致；echo 稳定语义字段/请求体哈希全等，raw echo body_sha256 仅诊断（SE t106 方案 A） | `cases/JD-M-02/JD-M-02-java.json`、`cases/JD-M-02/JD-M-02-rust.json` + `cases/JD-M-02/JD-M-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-M-03 | methods | **CONSISTENT** | 全部比较维度一致 | `cases/JD-M-03/JD-M-03-java.json`、`cases/JD-M-03/JD-M-03-rust.json` + `cases/JD-M-03/JD-M-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-M-04 | methods | **CONSISTENT** | 全部比较维度一致 | `cases/JD-M-04/JD-M-04-java.json`、`cases/JD-M-04/JD-M-04-rust.json` + `cases/JD-M-04/JD-M-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-M-05 | methods | **CONSISTENT** | 全部比较维度一致 | `cases/JD-M-05/JD-M-05-java.json`、`cases/JD-M-05/JD-M-05-rust.json` + `cases/JD-M-05/JD-M-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-M-06 | methods | **INTENTIONAL_DIFFERENCE** | [OLD_METHOD_REJECTION] 有意差异 [OLD_METHOD_REJECTION]: 旧 Java 对未知/非白名单方法抛错或无 HTTP 响应；Rust 按 R-68 返回 405，属有意改进 | `cases/JD-M-06/JD-M-06-java.json`、`cases/JD-M-06/JD-M-06-rust.json` + `cases/JD-M-06/JD-M-06-{java-server,java-client,rust-server,rust-client}.log` |
| JD-P-01 | path | **CONSISTENT** | 全部比较维度一致 | `cases/JD-P-01/JD-P-01-java.json`、`cases/JD-P-01/JD-P-01-rust.json` + `cases/JD-P-01/JD-P-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-P-02 | path | **CONSISTENT** | 全部比较维度一致 | `cases/JD-P-02/JD-P-02-java.json`、`cases/JD-P-02/JD-P-02-rust.json` + `cases/JD-P-02/JD-P-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-P-03 | path | **CONSISTENT** | 全部比较维度一致 | `cases/JD-P-03/JD-P-03-java.json`、`cases/JD-P-03/JD-P-03-rust.json` + `cases/JD-P-03/JD-P-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-P-04 | path | **CONSISTENT** | 全部比较维度一致 | `cases/JD-P-04/JD-P-04-java.json`、`cases/JD-P-04/JD-P-04-rust.json` + `cases/JD-P-04/JD-P-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-P-05 | path | **CONSISTENT** | 全部比较维度一致 | `cases/JD-P-05/JD-P-05-java.json`、`cases/JD-P-05/JD-P-05-rust.json` + `cases/JD-P-05/JD-P-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-S-01 | status | **CONSISTENT** | 全部比较维度一致 | `cases/JD-S-01/JD-S-01-java.json`、`cases/JD-S-01/JD-S-01-rust.json` + `cases/JD-S-01/JD-S-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-S-02 | status | **CONSISTENT** | 全部比较维度一致 | `cases/JD-S-02/JD-S-02-java.json`、`cases/JD-S-02/JD-S-02-rust.json` + `cases/JD-S-02/JD-S-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-S-03 | status | **CONSISTENT** | 全部比较维度一致 | `cases/JD-S-03/JD-S-03-java.json`、`cases/JD-S-03/JD-S-03-rust.json` + `cases/JD-S-03/JD-S-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-S-04 | status | **CONSISTENT** | 全部比较维度一致 | `cases/JD-S-04/JD-S-04-java.json`、`cases/JD-S-04/JD-S-04-rust.json` + `cases/JD-S-04/JD-S-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-S-05 | status | **CONSISTENT** | 全部比较维度一致 | `cases/JD-S-05/JD-S-05-java.json`、`cases/JD-S-05/JD-S-05-rust.json` + `cases/JD-S-05/JD-S-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-01 | headers | **CONSISTENT** | 全部比较维度一致 | `cases/JD-H-01/JD-H-01-java.json`、`cases/JD-H-01/JD-H-01-rust.json` + `cases/JD-H-01/JD-H-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-02 | headers | **CONSISTENT** | 全部比较维度一致 | `cases/JD-H-02/JD-H-02-java.json`、`cases/JD-H-02/JD-H-02-rust.json` + `cases/JD-H-02/JD-H-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-03 | headers | **CONSISTENT** | 全部比较维度一致 | `cases/JD-H-03/JD-H-03-java.json`、`cases/JD-H-03/JD-H-03-rust.json` + `cases/JD-H-03/JD-H-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-04 | headers | **INTENTIONAL_DIFFERENCE** | [OLD_HEADER_POLICY] 有意差异 [OLD_HEADER_POLICY]: 旧 Java 固定头过滤列表；Rust 按 R-70/R-71 过滤 Connection 逐项 hop-by-hop 头（X-Remove/Keep-Alive/Upgrade/Proxy-Authenticate 等）并保留端到端头，属有意改进 | `cases/JD-H-04/JD-H-04-java.json`、`cases/JD-H-04/JD-H-04-rust.json` + `cases/JD-H-04/JD-H-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-05 | headers | **CONSISTENT** | 全部比较维度一致 | `cases/JD-H-05/JD-H-05-java.json`、`cases/JD-H-05/JD-H-05-rust.json` + `cases/JD-H-05/JD-H-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-06 | headers | **CONSISTENT** | 全部比较维度一致 | `cases/JD-H-06/JD-H-06-java.json`、`cases/JD-H-06/JD-H-06-rust.json` + `cases/JD-H-06/JD-H-06-{java-server,java-client,rust-server,rust-client}.log` |
| JD-H-07 | headers | **CONSISTENT** | 全部比较维度一致 | `cases/JD-H-07/JD-H-07-java.json`、`cases/JD-H-07/JD-H-07-rust.json` + `cases/JD-H-07/JD-H-07-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-01 | bodies | **CONSISTENT** | 全部比较维度一致 | `cases/JD-B-01/JD-B-01-java.json`、`cases/JD-B-01/JD-B-01-rust.json` + `cases/JD-B-01/JD-B-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-02 | bodies | **CONSISTENT** | 全部比较维度一致；echo 稳定语义字段/请求体哈希全等，raw echo body_sha256 仅诊断（SE t106 方案 A） | `cases/JD-B-02/JD-B-02-java.json`、`cases/JD-B-02/JD-B-02-rust.json` + `cases/JD-B-02/JD-B-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-03 | bodies | **CONSISTENT** | 全部比较维度一致 | `cases/JD-B-03/JD-B-03-java.json`、`cases/JD-B-03/JD-B-03-rust.json` + `cases/JD-B-03/JD-B-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-04 | bodies | **CONSISTENT** | 全部比较维度一致 | `cases/JD-B-04/JD-B-04-java.json`、`cases/JD-B-04/JD-B-04-rust.json` + `cases/JD-B-04/JD-B-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-05 | bodies | **CONSISTENT** | 全部比较维度一致；echo 稳定语义字段/请求体哈希全等，raw echo body_sha256 仅诊断（SE t106 方案 A） | `cases/JD-B-05/JD-B-05-java.json`、`cases/JD-B-05/JD-B-05-rust.json` + `cases/JD-B-05/JD-B-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-06 | bodies | **CONSISTENT** | 全部比较维度一致 | `cases/JD-B-06/JD-B-06-java.json`、`cases/JD-B-06/JD-B-06-rust.json` + `cases/JD-B-06/JD-B-06-{java-server,java-client,rust-server,rust-client}.log` |
| JD-B-07 | bodies | **CONSISTENT** | 全部比较维度一致 | `cases/JD-B-07/JD-B-07-java.json`、`cases/JD-B-07/JD-B-07-rust.json` + `cases/JD-B-07/JD-B-07-{java-server,java-client,rust-server,rust-client}.log` |
| JD-SSE-01 | sse | **CONSISTENT** | 全部比较维度一致 | `cases/JD-SSE-01/JD-SSE-01-java.json`、`cases/JD-SSE-01/JD-SSE-01-rust.json` + `cases/JD-SSE-01/JD-SSE-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-SSE-02 | sse | **CONSISTENT** | 全部比较维度一致 | `cases/JD-SSE-02/JD-SSE-02-java.json`、`cases/JD-SSE-02/JD-SSE-02-rust.json` + `cases/JD-SSE-02/JD-SSE-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-SSE-03 | sse | **INTENTIONAL_DIFFERENCE** | [OLD_SSE_ABORT_SEMANTICS] 有意差异 [OLD_SSE_ABORT_SEMANTICS]: 旧 Java 对 SSE 中断/取消的传播与收尾语义与 Rust 新契约（R-77/R-78）不同；以 Rust 合约与合理性测试为准，记录为有意差异 | `cases/JD-SSE-03/JD-SSE-03-java.json`、`cases/JD-SSE-03/JD-SSE-03-rust.json` + `cases/JD-SSE-03/JD-SSE-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-SSE-04 | sse | **CONSISTENT** | 全部比较维度一致 | `cases/JD-SSE-04/JD-SSE-04-java.json`、`cases/JD-SSE-04/JD-SSE-04-rust.json` + `cases/JD-SSE-04/JD-SSE-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-SSE-05 | sse | **CONSISTENT** | 全部比较维度一致 | `cases/JD-SSE-05/JD-SSE-05-java.json`、`cases/JD-SSE-05/JD-SSE-05-rust.json` + `cases/JD-SSE-05/JD-SSE-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-CONC-01 | concurrency | **CONSISTENT** | 全部比较维度一致 | `cases/JD-CONC-01/JD-CONC-01-java.json`、`cases/JD-CONC-01/JD-CONC-01-rust.json` + `cases/JD-CONC-01/JD-CONC-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-CONC-02 | concurrency | **CONSISTENT** | 全部比较维度一致 | `cases/JD-CONC-02/JD-CONC-02-java.json`、`cases/JD-CONC-02/JD-CONC-02-rust.json` + `cases/JD-CONC-02/JD-CONC-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-ERR-01 | target-errors | **INTENTIONAL_DIFFERENCE** | [OLD_ERROR_MAPPING_500] 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | `cases/JD-ERR-01/JD-ERR-01-java.json`、`cases/JD-ERR-01/JD-ERR-01-rust.json` + `cases/JD-ERR-01/JD-ERR-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-ERR-02 | target-errors | **INTENTIONAL_DIFFERENCE** | [OLD_ERROR_MAPPING_500] 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | `cases/JD-ERR-02/JD-ERR-02-java.json`、`cases/JD-ERR-02/JD-ERR-02-rust.json` + `cases/JD-ERR-02/JD-ERR-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-ERR-03 | target-errors | **INTENTIONAL_DIFFERENCE** | [OLD_ERROR_MAPPING_500] 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | `cases/JD-ERR-03/JD-ERR-03-java.json`、`cases/JD-ERR-03/JD-ERR-03-rust.json` + `cases/JD-ERR-03/JD-ERR-03-{java-server,java-client,rust-server,rust-client}.log` |
| JD-ERR-04 | target-errors | **INTENTIONAL_DIFFERENCE** | [OLD_ERROR_MAPPING_500] 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | `cases/JD-ERR-04/JD-ERR-04-java.json`、`cases/JD-ERR-04/JD-ERR-04-rust.json` + `cases/JD-ERR-04/JD-ERR-04-{java-server,java-client,rust-server,rust-client}.log` |
| JD-ERR-05 | target-errors | **INTENTIONAL_DIFFERENCE** | [OLD_ERROR_MAPPING_500] 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | `cases/JD-ERR-05/JD-ERR-05-java.json`、`cases/JD-ERR-05/JD-ERR-05-rust.json` + `cases/JD-ERR-05/JD-ERR-05-{java-server,java-client,rust-server,rust-client}.log` |
| JD-MULTI-01 | multi-client | **INTENTIONAL_DIFFERENCE** | [NEW_MULTI_CLIENT] 有意差异 [NEW_MULTI_CLIENT]: 旧 Java 为单隧道单客户端；Rust 支持多客户端连接与分发（R-57/R-62），属有意改进 | `cases/JD-MULTI-01/JD-MULTI-01-java.json`、`cases/JD-MULTI-01/JD-MULTI-01-rust.json` + `cases/JD-MULTI-01/JD-MULTI-01-{java-server,java-client,rust-server,rust-client}.log` |
| JD-MULTI-02 | multi-client | **INTENTIONAL_DIFFERENCE** | [NEW_DISCONNECT_WAIT] 有意差异 [NEW_DISCONNECT_WAIT]: 旧 Java 客户端断连后服务不可用/不自动恢复；Rust 实例不退出、请求 503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64），属有意改进 | `cases/JD-MULTI-02/JD-MULTI-02-java.json`、`cases/JD-MULTI-02/JD-MULTI-02-rust.json` + `cases/JD-MULTI-02/JD-MULTI-02-{java-server,java-client,rust-server,rust-client}.log` |
| JD-MULTI-03 | multi-client | **INTENTIONAL_DIFFERENCE** | [NEW_DISCONNECT_WAIT] 有意差异 [NEW_DISCONNECT_WAIT]: 旧 Java 客户端断连后服务不可用/不自动恢复；Rust 实例不退出、请求 503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64），属有意改进 | `cases/JD-MULTI-03/JD-MULTI-03-java.json`、`cases/JD-MULTI-03/JD-MULTI-03-rust.json` + `cases/JD-MULTI-03/JD-MULTI-03-{java-server,java-client,rust-server,rust-client}.log` |

说明：表中所有 45 例均 `preliminary=false`、`notFinal=false`（R2 结果顶层 `isFinal=true/formalE2EExecuted=true`；每例 `preliminary=false/notFinal=false`）；每例进入 `observed.{java,rust}` 的具体状态/头/体哈希/echo 字段/SSE 事件时间线/并发/多客户端序列见对应 JSON 与 `java-diff-results.json`。证据文件 SHA-256 见 `evidence-sha256.txt`。**45 例分类与 t112（旧 RC）逐例一致（无状态变化：34 CONSISTENT / 11 INTENTIONAL_DIFFERENCE）**。

## 4. 差异清单与分级依据（JD-03）

### 4.1 批准的有意差异候选集（未改：8 个既有码；本报告不新增/删除）

`OLD_METHOD_REJECTION`、`OLD_PATH_DECODING`、`OLD_ERROR_MAPPING_500`、`OLD_SSE_CONTENT_TYPE_CASE`、`OLD_SSE_ABORT_SEMANTICS`、`OLD_HEADER_POLICY`、`NEW_MULTI_CLIENT`、`NEW_DISCONNECT_WAIT`（另 new-only 增强码 4 项仅说明，不作为回归）。本次 R2 的 11 项实际引用其中 **6 个码**（见 4.2）；`OLD_PATH_DECODING`、`OLD_SSE_CONTENT_TYPE_CASE` 在本次实测中未触发（路径 5 例与 SSE-02 均 CONSISTENT）。允许差异集与 JD-03 判定逻辑未改（`ALLOWED_DIFFERENCES=8`、`evaluate_case()` 未改；历史裁定见 t106）。

### 4.2 11 项 INTENTIONAL_DIFFERENCE 逐项映射（既有码 + R2 实测 + rust_expect 满足证据）

| 用例 | 既有码 | Java 实测 vs Rust 实测（差异字段） | rust_expect 及满足证据 | 设计依据/说明 |
|---|---|---|---|---|
| JD-M-06 | `OLD_METHOD_REJECTION` | status: `200` → `405` | status=405 → Rust `405`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 对未知/非白名单方法转发 200，Rust 按 R-68 返回 405 JSON |
| JD-H-04 | `OLD_HEADER_POLICY` | x_remove_present: `true` → `false` | status=200 → Rust `200`；x_keep=keep → Rust `keep`；x_remove_present=false → Rust `false`；connection_present=false → Rust `false`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 固定头过滤保留 X-Remove，Rust 按 R-70/R-71 按 Connection 逐项过滤 |
| JD-SSE-03 | `OLD_SSE_ABORT_SEMANTICS` | interrupted: `false` → `true` | interrupted=true → Rust `true`；events_prefix_len=2 → Rust `2`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java SSE abort 结束语义 clean_end/不传播中断，Rust 200 流提前 EOF interrupted=true 传播中断（R-77/R-78） |
| JD-ERR-01 | `OLD_ERROR_MAPPING_500` | status: `500` → `502` | status=502 → Rust `502`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 目标失败统一 500 空体/无响应头超时返回 200，Rust 按 R-82/api-contract 映射 502/504 JSON 错误信封 |
| JD-ERR-02 | `OLD_ERROR_MAPPING_500` | status: `500` → `502` | status=502 → Rust `502`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 目标失败统一 500 空体/无响应头超时返回 200，Rust 按 R-82/api-contract 映射 502/504 JSON 错误信封 |
| JD-ERR-03 | `OLD_ERROR_MAPPING_500` | status: `500` → `502` | status=502 → Rust `502`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 目标失败统一 500 空体/无响应头超时返回 200，Rust 按 R-82/api-contract 映射 502/504 JSON 错误信封 |
| JD-ERR-04 | `OLD_ERROR_MAPPING_500` | status: `200` → `504` | status=504 → Rust `504`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 目标失败统一 500 空体/无响应头超时返回 200，Rust 按 R-82/api-contract 映射 502/504 JSON 错误信封 |
| JD-ERR-05 | `OLD_ERROR_MAPPING_500` | status: `500` → `502` | status=502 → Rust `502`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 目标失败统一 500 空体/无响应头超时返回 200，Rust 按 R-82/api-contract 映射 502/504 JSON 错误信封 |
| JD-MULTI-01 | `NEW_MULTI_CLIENT` | concurrent_two_clients: `false` → `true` | concurrent_two_clients=true → Rust `true`；requests_ok=true → Rust `true`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 单活动隧道仅一个客户端，Rust 支持多客户端连接/分发（R-57/R-62） |
| JD-MULTI-02 | `NEW_DISCONNECT_WAIT` | after_disconnect_status: `null` → `503`；reconnect_recovers: `false` → `true` | after_disconnect_status=503 → Rust `503`；reconnect_recovers=true → Rust `true`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 客户端断连后实例不可用/不自动恢复，Rust 实例保持 running、503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64） |
| JD-MULTI-03 | `NEW_DISCONNECT_WAIT` | reconnect_recovers: `false` → `true`；proxy_recovers: `false` → `true` | reconnect_recovers=true → Rust `true`；proxy_recovers=true → Rust `true`（全部满足；rust_violations=[]） | 既有 JD-03 批准码；旧 Java 客户端断连后实例不可用/不自动恢复，Rust 实例保持 running、503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64） |

- 以上 11 项均 **`rust_violations=[]`、`missing_facts=[]`**，且 `allowed_difference_codes` 均属批准集；未出现未允许差异。全部 45 例 `rust_expect` 逐字段核对满足（mismatches=0）。
- `JD-MULTI-02`/`JD-MULTI-03` R2 Rust 实测：断连后 `503 NO_CLIENT_CONNECTED`、`connectedClients=0` 等待，新客户端接入后代理恢复 200；`JD-MULTI-01` R2 Rust 双客户端 `connectedClients=2` 且请求 200（Java 第二 client 3s 内未完成握手/单活动隧道）。
- 旧 Java 实测行为（非理论推测，R2 同样复现）：TRACE `/ok` 仍转发 200；hop-by-hop 响应保留 `X-Remove:1`；SSE abort 无终止 chunk 前按 clean_end 处理/不置 interrupted；目标失败统一 500 空体；无响应头超时（`/slow?ms=8000`）约 8.2s 后返回 200；单活动隧道；断连不自动恢复。仅作对照记录，不以其为 Rust oracle。

### 4.3 echo 类三例（SE t106 裁定，方案 A；CONSISTENT，不是 INTENTIONAL、不进允许差异）

| 用例 | 规范 compare（修订矩阵） | 双侧一致的稳定语义事实（R2 实测） | raw echo 诊断（不参与分级） |
|---|---|---|---|
| JD-M-02 | status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value | status=200；echo_method=POST；echo_body_len=15；echo_body_sha256=`779d2f8e2ea4509fb0a0b0be9bb7068d500f41216c8563658a8495c6803a5bbc`；target_raw_target=`/echo?case=jd-m-02`；echo_host_matches_target=true；resp_content_type_value=`application/json`（diffs=[]、rust_violations=[]、missing=[]） | Java raw body_sha256 `130a4bdae4371caa…` vs Rust `f37f550a586d14a4…`（raw body_len 463 vs 293；均保留在 `cases/JD-M-02/` raw 证据；差异仅 tsMono/客户端默认头回显） |
| JD-B-02 | status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value | status=200；echo_method=POST；echo_body_len=0；echo_body_sha256=`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`；target_raw_target=`/echo?case=jd-b-03`；echo_host_matches_target=true；resp_content_type_value=`application/json`（diffs=[]、rust_violations=[]、missing=[]） | Java raw body_sha256 `256158ca75fec74b…` vs Rust `4b0faf69a6322049…`（raw body_len 461 vs 268；均保留在 `cases/JD-B-02/` raw 证据；差异仅 tsMono/客户端默认头回显） |
| JD-B-05 | status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value | status=200；echo_method=POST；echo_body_len=8388608；echo_body_sha256=`b1fd002ae7e8cc46eb2fd4253f102e93f711e0b22b94ee4f4f80fd3e27a94acb`；target_raw_target=`/echo?case=jd-b-05`；echo_host_matches_target=true；resp_content_type_value=`application/json`（diffs=[]、rust_violations=[]、missing=[]） | Java raw body_sha256 `d5ea1fac12ca0421…` vs Rust `00d3c688420de75a…`（raw body_len 473 vs 303；均保留在 `cases/JD-B-05/` raw 证据；差异仅 tsMono/客户端默认头回显） |

- 根因（SE t106 独立裁定，`8818419d…`）：mock `/echo` 回显 JSON 含每请求必变的 `tsMono=time.monotonic_ns()` 及按原顺序/大小写的 headers（Java HttpClient 附 `Connection/HTTP2-Settings/User-Agent` 等，Rust 仅转发入站实际头），整包 raw JSON 哈希不可比、不是产品语义；三例按方案 A 只比较稳定语义字段并补强 `echo_body_sha256` 绝对值/host/rawTarget/content-type/method 断言，三例均 CONSISTENT。R2 中另两例 `JD-M-03`（PUT）/`JD-M-05`（DELETE）compare 为 `status, echo_method, echo_body_len, echo_body_sha256`（`echo_body_sha256` 为回显请求体哈希，非 raw 响应体），均 CONSISTENT；**严格 raw `body_sha256` compare 的 10 例**（JD-M-01、JD-S-01/03/04/05、JD-B-01/03/04/06/07）双侧哈希逐一相等、全部 CONSISTENT。旧 t105 在旧矩阵下 31/11/3 历史保留不改写；旧 t107 预跑为 PRELIMINARY 34/11/0/0/0（非最终 RC）；旧 t112 为旧 RC 正式结果（历史保留）；**本报告为 R2 最终 RC 正式结果**。

### 4.4 回归 / 阻塞 / 书面豁免

**无 REGRESSION、无 NOT_RUN、无 BLOCKED(ENV)、无书面豁免项。** 稳定语义字段不符/缺少事实/未允许差异会按既有 `evaluate_case()` 判 REGRESSION；本次 0 例。

## 5. 隔离、清理与 origin 未修改验证

- **Java 只读隔离**：阶段 A baseline 为只读归档产物；每个 case 复制四件套到临时 `work/java-work` cwd；JAR/keystore/config 哈希见 §1（运行前后一致）；不修改 origin 的 `.git/.gradle/build` 或任何源文件；不运行 gradle/keytool（build 于阶段 A 在只读副本完成并已归档）；所有 Java server/client 进程由驱动 `taskkill /PID … /T /F` 自清。
- **Rust 隔离**：R2 最终 RC `release/httpx-server.exe`/`httpx-client.exe` 与 `web/out` 复制到 `<out>/rust-bin/`、`<out>/web-out/` 固定副本并校验 source=pinned；每例独立 dataDir（临时 `work/rust-data`）、动态 admin/proxy/tunnel 端口、真实 HTTPS 管理登录/创建/启动实例 + 真实 `httpx-client`；不写 `target/release` 与 `web/out`。
- **清理**：`cleanupRecords` 共 **186** 条（各 case 自有 Java server/client、Rust server/client、multi-client 额外 client 等）**全部 rc=0**；`own_pids_terminated=true`；运行结束 `checks[own_pids_terminated].detail.tasklist_related_images_at_end=[]`（无任何相关残留进程）；`work/` 仅余空目录（java-work/rust-data 已删）；transcript/console 无 cleanup warning；TSE 运行后复核系统进程 `httpx-server|httpx-client|java|javaw|cargo|rustc` 均为空。
- **origin**：before/after `HEAD=d64ae14ab4fcba4422797012d37c149a50881614`、status/diff 空、`origin_guard.py` exit0 CLEAN；收尾 final guard CLEAN；`origin-before.txt`、`origin-after.txt`、`origin-guard-before.json`、`origin-guard-after.json`、`origin-guard-final.json` + 唯一日志 `origin-guard-final.log`（before/after 仅有 JSON，无 .log 文件）。
- **R2 最终 RC 未漂移**：`rc-freeze-verification.json`（`allMatch=true`）记录 target/release 两哈希/大小/mtime、web/out 65 文件/1,087,962B/aggregate `d6ca7513…`、origin HEAD/clean 与 R2 预期一致；运行后复核 release 两二进制、web/out aggregate、矩阵脚本/runner/裁定、baseline jar/keystore 哈希均与运行前一致；旧证据 t104–t112 manifest 校验 `bad=0`（before/after：`old-evidence-manifests-before.txt`、`old-evidence-manifests-after.txt`）。

## 6. 范围、限制与更正说明

- **R2 正式重跑为唯一当前正式结果**：本报告（run-id `final-20261222-r2-0410-tse2`）在 R2（server `6578fa3a…` / client `bfea9af0…` / web-out `d6ca7513…`）上真实执行 45 例，结果 34/11/0/0/0、exit 0。旧 t112（run-id `final-20261221-1648-t112`，34/11/0/0/0）对应旧 RC（server `c280bff6…` / client `7a05a699…`），已被 R2 取代，仅作历史保留不改写（旧证据 `docs/reviews/evidence/java-diff/final-20261221-1648-t112/**`、旧失败尝试目录 `final-20261221-1634-t112-harness-attempt/` 及其 README 均保持原样；旧 t117 报告快照保存在旧证据中）。旧 t141 未执行（已停用）。
- **协议不互通为有意非目标**：不要求旧 Java v2 与新 HPX3 v3 跨版本互通（R-145）；每个栈各自完整 Server+Client 对同一 MockTarget 类目标；不要求 Rust 接旧 Java Client 或反之。
- **旧 Java 行为边界**：旧代理仅接受 origin-form 请求目标（absolute-form 会 500，阶段 A 已记录；本驱动按旧版真实用法 origin-form）；其旧行为（TRACE 200、保留 X-Remove、SSE abort 语义、错误 500、无响应头超时、单活动隧道/断连不恢复、无多客户端等）仅作对照；允许差异集仅 8 项既有码，未新增/放宽。
- **echo raw 哈希为诊断量**：JD-M-02/JD-B-02/JD-B-05 raw `body_sha256/body_len` 不参与规范 compare（仅存 raw 证据）；稳定语义字段和固定输入 echo_body_sha256 严格断言（SE t106 方案 A）。
- **单机环境**：同一台 Windows 11 机器、独立临时 dataDir/动态端口、单次正式 R2 45 例运行；非跨机/容器/跨版本；不包含 SSE 混合大小写旧缓冲/新流式的额外断言（按矩阵只比较事件/结束/状态，JD-SSE-02 为 CONSISTENT；incremental_delivery 观察保留在 raw）。
- **性能不在 R-161 判定内**：本报告只按功能/语义与允许差异分级，不将任何耗时阈值作为门禁；t110 JIT 预热校准为独立探索性证据，不参与本次分级，也不改本报告 R2 最终 RC 身份/证据。
- **执行过程透明记录**：R2 正式运行**一次完成、无失败尝试、无重跑**（04:07:07–04:13:34，387.0s，exit 0）；运行前后 release/矩阵/runner/裁定/旧证据/origin 均未变；cleanupRecords 186 全 rc=0 且 `tasklist_related_images_at_end=[]`；运行期间无其它重负载并行（R2 QA 全量复测 t148/t149 已完成并空闲）。R2 使用与 t112 相同的矩阵/runner/允许差异/阈值；C1 修复仅影响 `httpx-client` CLI 解析，R2 的 45 例运行与 t112 逐例分类一致（0 状态变化、0 回归）。**旧 t112 的 harness 失败尝试/遗留进程历史**（`final-20261221-1634-t112-harness-attempt/`）仅为旧 RC 历史记录，已在旧证据 README 标注 INVALID/NOT_FINAL，不属于 R2 结果，本报告不引用为通过。
- **不越权**：本报告及 TSE 签名仅代表 WP-TSE-JAVADIFF R2 最终 RC 正式执行与 TSE 独立验证（签 2）；SE 独立复核（t152 待派）、PM JD-05 最终门禁签署仍待后续流程；不宣称项目整体最终验收/最终三签已通过。

## 7. 证据归档与可追溯性

- **R2 run 轻量归档（本目录）**：`D:\proxy\new\docs\reviews\evidence\java-diff\final-20261222-r2-0410-tse2`。实际文件组成：**顶层 23 个文件 + `cases/` 45 个用例目录共 276 个文件 = 299 个文件**（`.git` 不计；不含独立报告正文/其它证据目录）。顶层 23 个文件：`java-diff-results.json`（340,710B）、`java-diff-report.md`（runner 摘要）、`transcript.log`、`console.log`（含 `EXIT_CODE=0 ELAPSED_SECONDS=387.0 RUN_ID=…`）、`origin-before.txt`、`origin-after.txt`、`origin-guard-before.json`、`origin-guard-after.json`、`origin-guard-final.json`、`origin-guard-final.log`、`rc-freeze-verification.json`、`provenance.txt`、`report-data.json`、`run-times.json`、`old-evidence-manifests-before.txt`、`old-evidence-manifests-after.txt`、`t151-check-matrix.log`、`t151-java-selftest.log`、`t151-preflight.log`、`formal-report-snapshot-pre-r2.md`（旧 t117 报告快照，43,523B/`6ad287c8…`）、`formal-report-snapshot.md`（当前 R2 正式报告逐字节快照）、`evidence-sha256.txt`、`artifacts-written-sha256.txt`（实际 written/changed 清单）。`cases/<id>/`：每例 2 份双侧观察 JSON（`<id>-java.json`、`<id>-rust.json`）+ 4 份基础日志（`java-server.log`、`java-client.log`、`rust-server.log`、`rust-client.log`）→ 45 例共 270 个基础文件；另加 multi-client 3 例的 6 份额外日志：`cases/JD-MULTI-01/java-client-second.log`、`cases/JD-MULTI-01/rust-client-second.log`、`cases/JD-MULTI-02/java-client-reconnect.log`、`cases/JD-MULTI-02/rust-client-reconnect.log`、`cases/JD-MULTI-03/java-client-takeover.log`、`cases/JD-MULTI-03/rust-client-takeover.log` → `cases/` 共 **276** 个文件。**注意**：起源守卫实际只有 before/after/final 三份 JSON + `origin-guard-final.log`（before/after 没有 `.log` 文件，未伪造补齐）。
- **完整 artifacts（含 pinned 副本）**：`D:\proxy\new\tests\artifacts\final-20261222-r2-0410-tse2\java-diff`（`rust-bin/`、`web-out/`、`cases/`、结果 JSON、transcript、origin-guard-*.json、`work/` 空目录残余；348 文件/17,879,073B）。`tests/artifacts/final-20261222-r2-0410-tse2/java-diff/java-diff-results.json` 与证据内 `java-diff-results.json` 逐字节相同（`807c3d1c…`）。
- **旧证据保留不改写**：t104 baseline（35 文件 evidence manifest 校验 bad=0）、t105（293 文件 bad=0）、t107（303 文件 bad=0）、t110（21 文件 bad=0）、t112（294 文件 bad=0）均保留原哈希（before/after 记录见 `old-evidence-manifests-*.txt`）；旧 t105 31/11/3、旧 t107 PRELIMINARY 34/11/0/0/0、旧 t112 旧 RC 正式结果 34/11/0/0/0 历史不改写；`final-20261221-1634-t112-harness-attempt/`（INVALID/NOT_FINAL）保持原样。
- **脚本/裁定哈希（R2 运行前后核对未变）**：矩阵脚本 `java_diff_e2e.py` 72,024B/`8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`；runner `java_diff_runner.py` 73,053B/`26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`；SE 裁定 33,522B/`8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`；矩阵 revision `r161-echo-oracle-plan-a-20261221`。
- **机器可读关键字段**：`java-diff-results.json` 顶层 `preliminary=false, notFinal=false, isFinal=true, formalE2EExecuted=true`；`summary.runId=final-20261222-r2-0410-tse2`、`summary.startedAt=2026-12-22T04:07:07+08:00`、`summary.finishedAt=2026-12-22T04:13:34+08:00`、`summary.exitCode=0`、`summary.counts={CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、`summary.matrixRevision=r161-echo-oracle-plan-a-20261221`、`summary.finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`；每例 `preliminary=false/notFinal=false`；`metadata.finalMode=true`；`metadata.rustBinaries` source=pinned；`metadata.webOutPinned` 65/1,087,962/`d6ca7513…`；`metadata.javaBaseline` jar `9fc33d83…`/keystore `d9431cef…`；`checks=[origin_unchanged_clean_before_and_after PASS, own_pids_terminated PASS]`（tasklist=[]）；`cleanupRecords=186` 全 rc0。
- **报告与文档同步**：`docs/reports/java-diff-e2e-report.md`（本报告 R2 版）；`tests/acceptance/README.md` R2 状态段；`docs/test-plan.md` §8.12-6 R2 状态行；`docs/reviews/review-log.md` 追加 1 行（t151）；均不改 R-161/JD/允许差异/主矩阵/requirements/wbs。

## 8. 签署

| 角色 | 结论 | 日期/说明 |
|---|---|---|
| TSE（测试执行/独立验证，签 2） | **passed** | 2026-12-22；R2 最终 RC 正式 E2E 45/45 全量执行：34 CONSISTENT、11 INTENTIONAL_DIFFERENCE（全部既有批准码、rust_expect 满足）、0 REGRESSION、0 NOT_RUN、0 BLOCKED(ENV)、exit0；R2 release server `6578fa3a…`/client `bfea9af0…`/web-out `d6ca7513…` 固定副本与源一致、运行前后哈希不变；矩阵/runner/裁定未改；origin CLEAN；自有进程清理完成（186 cleanupRecords rc0、tasklist=[]）。TSE 仅写 `docs/reports/java-diff-e2e-report.md`、`docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`、`tests/artifacts/final-20261222-r2-0410-tse2/**`、`docs/reviews/review-log.md`（追加 1 行）、`tests/acceptance/README.md`、`docs/test-plan.md` §8.12；未改实现/矩阵/runner/契约/requirements/wbs/旧证据/release/origin。 |
| SE（独立复核报告/差异口径/证据） | **R2 独立复核 pending（t152 待 PM 另派）** | 旧 t115 findings→t117 修订→t118 复审仅针对旧 RC 历史；R2 报告/差异/证据待 SE 独立复核通过后再进入 PM JD-05 最终门禁签署。 |
| PM（JD-05 最终门禁签署，签 3） | **pending** | 待 SE 复核 R2 通过后由 PM 核对三签齐全 + 本报告 0 REGRESSION/0 NOT_RUN/BLOCKED；在此之前 Gate 仍 pending、最终验收未完成。 |

*Java 差分 E2E 正式报告（R2 最终 RC 正式执行；t151）· R-161/JD-01…JD-05/AC-161.1–AC-161.3 · TSE 签 2 passed · 2026-12-22 · SE 独立复核（t152）与 PM JD-05 待签；不代签最终验收。*