# Java 差分 E2E 正式报告（R-161 / JD-01…JD-05 / AC-161.1–AC-161.3）

> **状态：最终 RC 正式 E2E 已执行完成 — `CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0、exit=0`；TSE 签 2 `passed`（2026-12-21）；SE 独立复核与 PM JD-05 最终门禁签署待完成（pending）。** 本报告不宣布项目最终验收/最终三签已通过，最终验收 = 三签齐全（SE/TSE/PM；`docs/reviews/final-signoff.md`）+ 本报告无 REGRESSION、无 NOT_RUN/BLOCKED。
>
> 权威口径：[`requirements.md`](../requirements.md) v1.1 §9.1 R-161/JD-01…JD-05/AC-161.1–AC-161.3；[`wbs-wave2.md`](../wbs-wave2.md) v1.2 `WP-TSE-JAVADIFF`；[`test-plan.md`](../test-plan.md) §8.12；SE 裁定 [`java-diff-echo-oracle-se-ruling.md`](../reviews/java-diff-echo-oracle-se-ruling.md)（t106，2026-12-21，SHA-256 `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`）；矩阵/分类器 [`tests/acceptance/java_diff_e2e.py`](../../tests/acceptance/java_diff_e2e.py)（45 例，修订 `r161-echo-oracle-plan-a-20261221`）。不要求旧 Java v2 与新 HPX3 v3 跨版本互通（R-145 非目标）；两栈各自完整 Server+Client 对同一类本地目标黑盒对照。
>
> **修订记录（t117，2026-12-21）**：响应 SE t115 复核 F-115-01/F-115-02/F-115-03（3 项 low），仅修订报告文件引用/数量/失败尝试说明与证据 manifests；**未重跑 45 例、未改正式结果/RC/runner/矩阵脚本/evaluate_case/允许差异**；正式结果/结论不变（34/11/0/0/0，exit0）。修订前旧报告保留于证据目录 `formal-report-snapshot-pre-t117.md`（38,215B / SHA-256 `49f67ac3fcd5a655dea66bf4645e24de965aefea2067fb076444d93a20736964`）；修订后报告快照 `formal-report-snapshot.md` 与本报告逐字节一致。SE t118 复审 pending，TSE 不自行签 review pass/最终门禁。

## 0. 结论摘要

| 项 | 结果 |
|---|---|
| Run ID / 日期 | `final-20261221-1648-t112` / 2026-12-21（2026-12-21T16:44:17+08:00 – 2026-12-21T16:50:13+08:00，356.3s） |
| 运行属性 | **最终 RC 正式 E2E 执行**：`preliminary=false, notFinal=false, isFinal=true, formalE2EExecuted=true`；`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF` |
| 用例总数 / 已执行 | 45 / **45**（9 类全覆盖） |
| CONSISTENT | **34** |
| INTENTIONAL_DIFFERENCE | **11**（全部既有允许差异码；均满足 rust_expect） |
| REGRESSION | **0** |
| NOT_RUN / BLOCKED(ENV) | **0 / 0** |
| 退出码 | **0**（0=无 REGRESSION 且无 NOT_RUN/BLOCKED；不是最终门禁签署） |
| 最终门禁结论（JD-05） | **未签/待签**：TSE 执行/验证签 2 `passed`；SE 独立复核待完成；PM 最终门禁签署待完成；三签齐全前不得写“最终验收通过”。 |

**最终门禁统一措辞**：最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；除用户书面豁免并记录风险外不得跳过）。本次正式执行已满足 0 REGRESSION/0 NOT_RUN/BLOCKED 并提交 TSE 签 2；SE 复核和 PM 最终门禁签署由后续流程完成。

## 1. 运行元数据与哈希（JD-01 / JD-04 / AC-161.3）

| 项 | 值 |
|---|---|
| OS / Python | Windows 11（runner metadata `win32 Windows_NT`）/ Python 3.13.15 |
| Java / javac | `java version "21.0.8" 2025-07-15 LTS`（Oracle GraalVM JDK 21.0.8）/ `javac 21.0.8` |
| Gradle | 9.0.0（阶段 A 系统 Gradle 构建 Java baseline jar；本次正式 E2E 复用已归档 baseline jar，不调用 Gradle，`environment.gradle` 仅版本首行分隔符） |
| Node | v24.13.0 |
| Rust 二进制版本 / 构建工具链 | `httpx-server 0.1.0` / `httpx-client 0.1.0`；构建工具链经 t111 独立验证为 cargo/rustc 1.100.1（本 E2E 只运行固定 release 二进制、不调用 cargo；metadata `environment.rustc/cargo=null` 因 runner PATH 未含 rustc/cargo，不表示缺失工具链） |
| `origin` 路径 / HEAD | `D:\proxy\origin` / `d64ae14ab4fcba4422797012d37c149a50881614`（初始=最终，d64ae14ab4fcba4422797012d37c149a50881614） |
| `origin` 执行前 status/diff | 空 / 空（statusClean=True，diffClean=True） |
| `origin` 执行后 status/diff | 空 / 空（statusClean=True，diffClean=True） |
| origin_guard.py | before exit **0** CLEAN；after exit **0** CLEAN；收尾 final exit0 CLEAN（`origin-guard-before.json`、`origin-guard-after.json`、`origin-guard-final.json` + 唯一日志 `origin-guard-final.log`（before/after 仅有 JSON，无 .log 文件）） |
| Java baseline（只读阶段 A 产物复用，不重建） | `docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline`；源 commit `d64ae14ab4fcba4422797012d37c149a50881614`（阶段 A 只读副本核验） |
| Java jar | `http-proxy.jar` 21,157,627B / SHA-256 `9fc33d83a141a72844c8e9bc7b7ff15180679c401a6f5808dc4c5ffb859c085a` |
| Java keystore / config | `keystore.jks` 2,248B / `d9431cefc9ec799510079389560ba35598652c4dc84ba6e7510a1493f321d16c`（测试 JKS）；`ip-whitelist.txt` 0B（空白名单=disabled，测试专用覆盖，避免旧版默认仅 121.15.186.83 导致 403）；`compression-level.txt` 8B / `d6ee1c2b7dfad4f349d358418e69b3e226581354f911d8292deb7662673266bd`（level=3） |
| Java 运行隔离 | 每次 Java 运行在临时 `java-work/` cwd 复制上述 4 份 baseline 材料并启动真实 `java -jar http-proxy.jar server <https> <tcp>` + `client 127.0.0.1:<tcp> http 127.0.0.1:<targetPort>`；不写 origin；不运行 gradle/keytool；日志/metrics 留在临时目录；每 case 结束 taskkill 自有进程 |
| Rust 最终 RC server（固定副本） | `target/release/httpx-server.exe` **9,878,528B**，mtime `2026-12-21T15:09:25+08:00`，SHA-256 `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；复制到 `<out>/rust-bin/httpx-server.exe` 校验 source=pinned=`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；运行前后源文件/副本未变 |
| Rust 最终 RC client（固定副本） | `target/release/httpx-client.exe` **5,801,984B**，mtime `2026-12-21T13:10:34+08:00`，SHA-256 `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`；pinned 校验一致 `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`；运行前后未变 |
| Rust web/out（固定副本） | 65 files / 1,087,962B / aggregate SHA-256 `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`（sha256 of sorted `sha256␠␠size␠␠relpath` lines + 尾换行；源/固定副本一致，运行前后未变） |
| 最终 RC 冻结核对 | 与 t111 `snapshot-after-docs.json` 的 39 项（server 34 文件+根 Cargo.toml/Cargo.lock+scripts smoke/verify+README）逐项一致 `diffVsT111=[]`；release 两二进制及 web/out 哈希在运行前后不变（`rc-freeze-verification.json`） |
| 矩阵 revision | **`r161-echo-oracle-plan-a-20261221`** |
| 矩阵脚本 | `tests/acceptance/java_diff_e2e.py` 72,024B / SHA-256 `8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`（与 t107 预跑同一矩阵，未修改；self-test 303 checks 通过） |
| 运行器脚本 | `tests/acceptance/java_diff_runner.py` 73,053B / SHA-256 `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`（仅 tests/acceptance 执行器变更：最终模式标记 `HTTPX_JAVA_DIFF_FINAL=1`、按 README 改用 `HTTPPROXY_TUNNEL_TOKEN` 环境变量传令牌、start 失败时停止半启动栈；未改 compare/rust_expect/facts/evaluate_case/允许差异/判定逻辑） |
| SE 裁定 | `docs/reviews/java-diff-echo-oracle-se-ruling.md` 33,522B / `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`（t106，2026-12-21；方案 A） |
| 证据归档目录 | `D:\proxy\new\docs\reviews\evidence\java-diff\final-20261221-1648-t112`；完整 artifacts（含 pinned rust-bin/web-out、cases、transcript）：`D:\proxy\new\tests\artifacts\final-20261221-1648-t112\java-diff` |

## 2. JD-01…JD-05 / R-161 / AC-161 映射与覆盖声明

| JD | 含义 | 本次覆盖与证据 |
|---|---|---|
| JD-01 | 隔离/元数据/哈希（只读 origin 副本隔离、完整记录版本与哈希、清理） | 最终 RC 身份与固定副本见 §1；Java 仅用阶段 A 只读 baseline 的临时 cwd、不写 origin；Rust 固定 release 副本 + 独立 dataDir/动态端口；origin 前后 git status/diff 空、origin_guard before/after/final CLEAN；186 条 cleanupRecords 全 rc=0、own_pids_terminated=true、无残留；`rc-freeze-verification.json`、`origin-*`。 |
| JD-02 | 9 类黑盒对比维度 | 45/45 真实执行，覆盖 methods/path/status/headers/bodies/sse/concurrency/target-errors/multi-client 全部 9 类；每例双侧原始观察 `cases/<id>/<id>-{java,rust}.json` + 4 份基础日志（`java-server.log`/`java-client.log`/`rust-server.log`/`rust-client.log`）；multi-client 3 例另有 6 份额外 client 日志（见 §7，cases 共 276 文件）。 |
| JD-03 | 分级与允许差异 | 34 CONSISTENT、11 INTENTIONAL_DIFFERENCE（全部既有 8 项批准集内码且 Rust 满足 rust_expect）、0 REGRESSION；未新增/放宽允许差异，未改 evaluate_case；11 项逐条依据见 §4。 |
| JD-04 | 报告与证据 | 本正式报告 + `java-diff-results.json`（final 标志、metadata、45 cases、checks、cleanupRecords）+ 45 例双侧 JSON/日志 + transcript + origin guards + `provenance.txt` + 全量 `evidence-sha256.txt`；归档见 §7。 |
| JD-05 | 最终门禁 | 本次正式执行 REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0；TSE 签 2 passed；**SE 独立复核与 PM JD-05 最终门禁签署 pending**，本报告不宣称最终验收/三签齐全。 |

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

说明：表中所有 45 例均 `rubric/preliminary=false`、`notFinal=false`、`isFinal=true`；每例进入 `observed.{java,rust}` 的具体状态/头/体哈希/echo 字段/SSE 事件时间线/并发/多客户端序列见对应 JSON 与 `java-diff-results.json`。证据文件 SHA-256 见 `evidence-sha256.txt`。

## 4. 差异清单与分级依据（JD-03）

### 4.1 批准的有意差异候选集（未改：8 个既有码；本报告不新增/删除）

`OLD_METHOD_REJECTION`、`OLD_PATH_DECODING`、`OLD_ERROR_MAPPING_500`、`OLD_SSE_CONTENT_TYPE_CASE`、`OLD_SSE_ABORT_SEMANTICS`、`OLD_HEADER_POLICY`、`NEW_MULTI_CLIENT`、`NEW_DISCONNECT_WAIT`（另 new-only 增强码 4 项仅说明，不作为回归）。本次 11 项实际引用其中 6 个码（见 4.2）；`OLD_PATH_DECODING`、`OLD_SSE_CONTENT_TYPE_CASE` 在本次实测中未触发（路径 5 例与 SSE-02 均 CONSISTENT）。允许差异集与 JD-03 判定逻辑未改（`ALLOWED_DIFFERENCES=8`、`evaluate_case()` 未改；历史裁定见 t106）。

### 4.2 11 项 INTENTIONAL_DIFFERENCE 逐项映射（既有码 + 实测 + rust_expect 满足证据）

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

- 以上 11 项均 **`rust_violations=[]`、`missing_facts=[]`**，且 `allowed_difference_codes` 均属批准集；未出现未允许差异。
- `JD-MULTI-02`/`JD-MULTI-03` Rust 实测：断连后 `503 NO_CLIENT_CONNECTED`、`connectedClients=0` 等待，新客户端接入后代理恢复 200；`JD-MULTI-01` Rust 双客户端 `connectedClients=2` 且请求 200（Java 第二 client 3s 内未完成握手/单活动隧道）。
- 旧 Java 实测行为（非理论推测）：TRACE `/ok` 仍转发 200；hop-by-hop 响应保留 `X-Remove:1`；SSE abort 无终止 chunk 前按 clean_end 处理/不置 interrupted；目标失败统一 500 空体；无响应头超时（`/slow?ms=8000`）约 8.2s 后返回 200；单活动隧道；断连不自动恢复。仅作对照记录，不以其为 Rust oracle。

### 4.3 echo 类三例（SE t106 裁定，方案 A；CONSISTENT，不是 INTENTIONAL、不进允许差异）

| 用例 | 规范 compare（修订矩阵） | 双侧一致的稳定语义事实 | raw echo 诊断（不参与分级） |
|---|---|---|---|
| JD-M-02 | status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value | status=200；echo_method=POST；echo_body_len=15；echo_body_sha256=`779d2f8e2ea4509fb0a0b0be9bb7068d500f41216c8563658a8495c6803a5bbc`；target_raw_target=`/echo?case=jd-m-02`；echo_host_matches_target=true；resp_content_type_value=`application/json`（diffs=[]、rust_violations=[]、missing=[]） | Java raw body_sha256 `2e43011f8cddfce9…` vs Rust `6e1809355b99e09d…`（均保留在 `cases/JD-M-02/` raw 证据；差异仅 tsMono/客户端默认头回显） |
| JD-B-02 | status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value | status=200；echo_method=POST；echo_body_len=0；echo_body_sha256=`e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855`；target_raw_target=`/echo?case=jd-b-03`；echo_host_matches_target=true；resp_content_type_value=`application/json`（diffs=[]、rust_violations=[]、missing=[]） | Java raw body_sha256 `2da6a227333962b7…` vs Rust `5da49367cd966f8a…`（均保留在 `cases/JD-B-02/` raw 证据；差异仅 tsMono/客户端默认头回显） |
| JD-B-05 | status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value | status=200；echo_method=POST；echo_body_len=8388608；echo_body_sha256=`b1fd002ae7e8cc46eb2fd4253f102e93f711e0b22b94ee4f4f80fd3e27a94acb`；target_raw_target=`/echo?case=jd-b-05`；echo_host_matches_target=true；resp_content_type_value=`application/json`（diffs=[]、rust_violations=[]、missing=[]） | Java raw body_sha256 `f6e83134d1a06987…` vs Rust `91ade8dfaac28341…`（均保留在 `cases/JD-B-05/` raw 证据；差异仅 tsMono/客户端默认头回显） |

- 根因（SE t106 独立裁定，`8818419d…`）：mock `/echo` 回显 JSON 含每请求必变的 `tsMono=time.monotonic_ns()` 及按原顺序/大小写的 headers（Java HttpClient 附 `Connection/HTTP2-Settings/User-Agent` 等，Rust 仅转发入站实际头），整包 raw JSON 哈希不可比、不是产品语义；三例按方案 A 只比较稳定语义字段并补强 `echo_body_sha256` 绝对值/host/rawTarget/content-type/method 断言，三例均 CONSISTENT。旧 t105 在旧矩阵下 31/11/3 历史保留不改写；旧 t107 预跑为 PRELIMINARY 34/11/0/0/0（非最终 RC），本报告为最终 RC 正式执行。

### 4.4 回归 / 阻塞 / 书面豁免

**无 REGRESSION、无 NOT_RUN、无 BLOCKED(ENV)、无书面豁免项。** 稳定语义字段不符/缺少事实/未允许差异会按既有 `evaluate_case()` 判 REGRESSION；本次 0 例。

## 5. 隔离、清理与 origin 未修改验证

- **Java 只读隔离**：阶段 A baseline 为只读归档产物；最终 E2E 每例复制四件套到临时 `work/java-work` cwd；JAR/keystore/config 哈希见 §1；不修改 origin 的 `.git/.gradle/build` 或任何源文件；不运行 gradle/keytool（build 于阶段 A 在只读副本完成并已归档）；所有 Java server/client 进程由驱动 `taskkill /PID … /T /F` 自清。
- **Rust 隔离**：最终 RC `release/httpx-server.exe`/`httpx-client.exe` 与 `web/out` 复制到 `<out>/rust-bin/`、`<out>/web-out/` 固定副本并校验 source=pinned；每例独立 dataDir（临时 `work/rust-data`）、动态 admin/proxy/tunnel 端口、真实 HTTPS 管理登录/创建/启动实例 + 真实 `httpx-client`；不写 `target/release` 与 `web/out`。
- **清理**：`cleanupRecords` 共 186 条（各 case 自有 Java server/client、Rust server/client、multi-client 额外 client 等）**全部 rc=0**；`own_pids_terminated=true`；运行结束 `checks[own_pids_terminated].detail.tasklist_related_images_at_end=[]`（无任何相关残留进程）；`work/java-work`、`work/rust-data` 已删。transcript/console 无 cleanup warning（final 干净 run）；正式 run 的 tracked 清理与 tasklist 空均成立。失败尝试的清理口径差异见 §6/§7。
- **origin**：before/after `HEAD=d64ae14ab4fcba4422797012d37c149a50881614`、status/diff 空、`origin_guard.py` exit0 CLEAN；收尾 final guard CLEAN；`origin-before.txt`、`origin-after.txt`、`origin-guard-before.json`、`origin-guard-after.json`、`origin-guard-final.json` + 唯一日志 `origin-guard-final.log`（before/after 仅有 JSON，无 .log 文件）。
- **最终 RC 未漂移**：`rc-freeze-verification.json` 记录运行后 target/release 两哈希/大小/mtime 与运行前一致；39 项 vs t111 snapshot `diff=[]`；web/out 65 文件/aggregate 一致。

## 6. 范围、限制与更正说明

- **协议不互通为有意非目标**：不要求旧 Java v2 与新 HPX3 v3 跨版本互通（R-145）；每个栈各自完整 Server+Client 对同一 MockTarget 类目标；不要求 Rust 接旧 Java Client 或反之。
- **旧 Java 行为边界**：旧代理仅接受 origin-form 请求目标（absolute-form 会 500，阶段 A 已记录；本驱动按旧版真实用法 origin-form）；其旧行为（TRACE 200、保留 X-Remove、SSE abort 语义、错误 500、无响应头超时、单活动隧道/断连不恢复、无多客户端等）仅作对照；允许差异集仅 8 项既有码，未新增/放宽。
- **echo raw 哈希为诊断量**：JD-M-02/JD-B-02/JD-B-05 raw `body_sha256/body_len` 不参与规范 compare（仅存 raw 证据）；稳定语义字段和固定输入 echo_body_sha256 严格断言（SE t106 方案 A）。
- **单机环境**：同一台 Windows 11 机器、独立临时 dataDir/动态端口、单次正式 45 例运行；非跨机/容器/跨版本；不包含 SSE 混合大小写旧缓冲/新流式的额外断言（按矩阵只比较事件/结束/状态，JD-SSE-02 为 CONSISTENT；incremental_delivery 观察保留在 raw）。
- **性能不在 R-161 判定内**：本报告只按功能/语义与允许差异分级，不将任何耗时阈值作为门禁；t110 JIT 预热校准为独立探索性证据，旧 t105/t107 冷启动耗时已更正为不能作性能结论，不参与本次分级，也不改本报告最终 RC 身份/证据。
- **执行过程透明记录（非产品回归）**：在最终干净 run 之前，首次最终模式尝试 `final-20261221-1634-t112` 因 URL-safe base64 tunnelToken 随机以 `-0PlT2Vh…` 开头、harness 通过独立 `--token` argv 传给 clap 而被拒绝（`rust-client.log`：`error: unexpected argument '-0' found`），并在 start 失败路径遗留一个自有 Rust server 进程。该次实际计数 **CONSISTENT=33、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=1、exit=2**（JD-B-07 BLOCKED：rust connectedClients=0，client log 为上述 clap 参数错误），证据保留于 `docs/reviews/evidence/java-diff/final-20261221-1634-t112-harness-attempt/` 并新增 `README.md` 明确标注 **INVALID / NOT_FINAL / 非正式结果**；**该目录历史 JSON 未改写，仍保留 `preliminary=false/notFinal=false/isFinal=true/formalE2EExecuted=true/finalGateStatus=PENDING…` 与 `own_pids_terminated.ok=true`，但这些 final 标签对该失败尝试无效（实际 BLOCKED=1、exit2），不得引用该失败结果作为通过或正式结果**。清理事实：失败尝试 `cleanupRecords` 共 **184** 条 rc=0 仅代表 tracked_cleanup 成功，不包含未被跟踪的自有遗留 server **PID 22460**（`httpx-server.exe`，dataDir `…/JD-B-07-rust`；该 PID 明列在失败 JSON `checks[own_pids_terminated].detail.tasklist_related_images_at_end` 中）；TSE 已核实并 `taskkill /PID 22460 /T /F` 终止，随后进程计数为 0。修复仅在 tests/acceptance 执行器 `java_diff_runner.py`（当时 73,053B/`26914db8…`）：按 README 推荐改用环境变量 `HTTPPROXY_TUNNEL_TOKEN` 传令牌（不放 argv）、start 失败停止半启动栈、支持 `HTTPX_JAVA_DIFF_FINAL=1`；矩阵脚本 `java_diff_e2e.py` 始终 72,024B/`8ff3f075…` 未变、判定逻辑/允许差异/RC 未变。干净重跑正式结果仅 `final-20261221-1648-t112`（45/45，34/11/0/0/0，exit0，tasklist=[]，见 §0/§3）。**后续加固项（低风险条件，本轮不改正式 run 的 runner，保持 73,053B/`26914db8…` 与官方 run 证据一致）**：`own_pids_terminated` 应同时要求 `tasklist_related_images_at_end == []`，或拆分为 `tracked_cleanup_ok`/`no_related_processes_left`；RustStack start 失败路径应确保半启动栈登记并停止（t112 已在 `_run_side` 增加 try/except stop；本次失败尝试为该修复前的 harness 版本）。正式 run 的 `tasklist_related_images_at_end=[]` 且 cleanupRecords 186 全 rc0，结论不受该口径问题影响（SE t115 亦确认）。
- **不越权**：本报告及 TSE 签名仅代表 WP-TSE-JAVADIFF 最终 RC 正式执行与 TSE 独立验证（签 2）；SE 独立复核报告/差异/证据、PM JD-05 最终门禁签署仍待后续流程；不宣称项目整体最终验收/最终三签已通过。

## 7. 证据归档与可追溯性

- **最终 run 轻量归档（本目录）**：`D:\proxy\new\docs\reviews\evidence\java-diff\final-20261221-1648-t112`。t117 修订后实际文件组成：**顶层 19 个文件 + `cases/` 45 个用例目录共 276 个文件 = 295 个文件**（`.git` 不计；不含独立报告正文/旧证据目录）。顶层 19 个文件：`java-diff-results.json`、`java-diff-report.md`、`transcript.log`、`console.log`、`origin-before.txt`、`origin-after.txt`、`origin-guard-before.json`、`origin-guard-after.json`、`origin-guard-final.json`、`origin-guard-final.log`、`rc-freeze-verification.json`、`provenance.txt`、`report-data.json`、`formal-report-snapshot.md`（当前修订后正式报告逐字节快照）、`formal-report-snapshot-pre-t117.md`（修订前旧报告审计快照，38,215B/`49f67ac3…`）、`evidence-sha256.txt`、`artifacts-written-sha256.txt`（实际 written/changed 清单：t112 初版 10 条；t117 修订后 **13 条**，逐行记录 report/runner/矩阵脚本/README/test-plan/review-log/正式结果/provenance/rc-freeze/两个报告快照/失败尝试 README/report-data 的真实 hash+size）、`t112-java-selftest.log`、`t112-check-matrix.log`。`cases/<id>/`：每例 2 份双侧观察 JSON（`<id>-java.json`、`<id>-rust.json`）+ 4 份基础日志（`java-server.log`、`java-client.log`、`rust-server.log`、`rust-client.log`）→ 45 例共 **270** 个基础文件；另加 multi-client 3 例的 **6** 份额外日志：`cases/JD-MULTI-01/java-client-second.log`、`cases/JD-MULTI-01/rust-client-second.log`、`cases/JD-MULTI-02/java-client-reconnect.log`、`cases/JD-MULTI-02/rust-client-reconnect.log`、`cases/JD-MULTI-03/java-client-takeover.log`、`cases/JD-MULTI-03/rust-client-takeover.log` → `cases/` 共 **276** 个文件。**注意**：起源守卫实际只有 before/after/final 三份 JSON + `origin-guard-final.log`（before/after 没有 `.log` 文件，未伪造补齐）；归档真实清单文件名为 `artifacts-written-sha256.txt`（旧稿误称的清单文件名已删除，不再引用；见上）。
- **完整 artifacts（含 pinned 副本）**：`D:\proxy\new\tests\artifacts\final-20261221-1648-t112\java-diff`（`rust-bin/`、`web-out/`、`cases/`、结果/json/报告/transcript/work 清理后残余状态；约 17.7MB）。
- **旧证据保留不改写**：t104 baseline（35 文件 evidence manifest 校验 bad=0）、t105（293 文件 bad=0）、t107（303 文件 bad=0）、t110（21 文件 bad=0）均保留原哈希；旧 t105 31/11/3、旧 t107 PRELIMINARY 34/11/0/0/0 历史不改写。
- **失败尝试目录（INVALID/NOT_FINAL，不作通过）**：`docs/reviews/evidence/java-diff/final-20261221-1634-t112-harness-attempt/` 新增 `README.md` 明确标注 INVALID/NOT_FINAL/非正式结果、33/11/0/0/1 exit2、JD-B-07 clap `-0` 参数错误、历史 JSON 保留的 final 标签无效、184 cleanupRecords 仅 tracked_cleanup 且未跟踪自有 PID 22460（已 taskkill 终止）、正式结果为 `final-20261221-1648-t112`、不得引用为通过；该目录原有 8 份历史 JSON/日志未改写，只新增 README（其 hash/size 纳入 `artifacts-written-sha256.txt` 与 `provenance.txt`）。
- **脚本/裁定哈希**：矩阵脚本 `java_diff_e2e.py` 72,024B/`8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`；runner `java_diff_runner.py` 73,053B/`26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`（相对 t107 的变更与原因见 §1/§6）；SE 裁定 33,522B/`8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`；矩阵 revision `r161-echo-oracle-plan-a-20261221`。
- **机器可读关键字段**：`java-diff-results.json` 顶层/summary `preliminary=false, notFinal=false, isFinal=true, formalE2EExecuted=true, finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`；`summary.counts={CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、`exitCode=0`；每例 `preliminary=false/notFinal=false`。

## 8. 签署

| 角色 | 结论 | 日期/说明 |
|---|---|---|
| TSE（测试执行/独立验证，签 2） | **passed** | 2026-12-21；最终 RC 正式 E2E 45/45 全量执行：34 CONSISTENT、11 INTENTIONAL_DIFFERENCE（全部既有批准码、rust_expect 满足）、0 REGRESSION、0 NOT_RUN、0 BLOCKED(ENV)、exit0；快照/RC/基线哈希固定、origin CLEAN、自有进程清理完成。TSE 仅写 `docs/reports/java-diff-e2e-report.md`、`tests/acceptance/**`（执行器最终模式/令牌传递与清理修复；矩阵脚本未改）、`tests/artifacts/**`、`docs/reviews/evidence/java-diff/**`、`docs/test-plan.md`/`docs/reviews/review-log.md` 最终状态/记录追加。 |
| SE（独立复核报告/差异口径/证据） | **t115 findings（3 low：F-115-01/02/03）→ t117 已修订；t118 复审 pending** | SE t115 确认实质结果/证据/口径/RC 可信、34/11/0/0/0 结论成立；3 项 low 为报告引用/数量与失败目录标注问题，t117 已按 requiredFix 修订并同步 manifests；待 PM 调度 SE t118 独立复审通过后再进入 PM JD-05 最终门禁签署。 |
| PM（JD-05 最终门禁签署，签 3） | **pending** | 待 SE 复核通过后由 PM 核对三签齐全 + 本报告 0 REGRESSION/0 NOT_RUN/BLOCKED；在此之前 Gate 仍 pending、最终验收未完成。 |

*Java 差分 E2E 正式报告（最终 RC 正式执行；t117 修订版）· R-161/JD-01…JD-05/AC-161.1–AC-161.3 · TSE 签 2 passed · 2026-12-21 · SE t115 findings（3 low）已修订、t118 复审 pending / PM JD-05 待签；不代签最终验收。*
