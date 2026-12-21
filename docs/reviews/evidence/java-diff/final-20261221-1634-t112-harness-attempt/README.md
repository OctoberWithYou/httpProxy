# INVALID / NOT_FINAL — 失败最终模式 harness 尝试（不得引用为通过）

> **本目录是失败尝试 `final-20261221-1634-t112` 的历史证据，状态为 INVALID / NOT_FINAL / 非正式结果，不得作为通过、不得作为 R-161 正式结果、不得引用其 JSON 的 `isFinal=true/formalE2EExecuted=true/finalGateStatus=PENDING` 标签宣称完成。正式结果仅为 `final-20261221-1648-t112`（见下文）。**

## 1. 该尝试实际结果（不是通过）

- 实际执行计数：**CONSISTENT=33、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=1、exit=2**（不是 45/45）。唯一 BLOCKED 为 **JD-B-07**（Rust stack 未启动：`connectedClients=0 < 1 after 15.0s`）。
- 根因（harness 调用缺陷，不是产品功能回归）：该次为 Rust 实例生成的 tunnelToken 是 URL-safe base64，恰好以 `-0PlT2Vh…` 开头；旧版 harness 通过独立 `--token` argv 传给 `httpx-client.exe`，clap 把 `-0…` 当作选项并报 `error: unexpected argument '-0' found`（见本目录 `rust-client.log`、`JD-B-07-rust.json`）。同一 harness 的 start 失败路径还遗留了一个自有 `httpx-server.exe` 进程。
- 证据保留：本目录的 `java-diff-results.json`（339,998B / sha256 `7a3c5a8fea87fd8f3b33b46e2736ba07d7d9ca0fb4b8d1166412bd89ae470af6`）、`console.log`、`JD-B-07-{java,rust}.json` 与 `java-{server,client}.log`、`rust-{server,client}.log` 为失败尝试原始文件，**本次 t117 修订未修改其中任何 JSON/日志**。

## 2. 历史 JSON 中看似“最终/通过”的字段为何无效

失败尝试的 `java-diff-results.json` 保留了运行器当时写入的以下字段：

- `preliminary=false`、`notFinal=false`、`isFinal=true`、`formalE2EExecuted=true`、`finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF`；
- `summary.exitCode` 实为 **2**，`summary.counts` 实为 `CONSISTENT=33 / INTENTIONAL_DIFFERENCE=11 / REGRESSION=0 / NOT_RUN=0 / BLOCKED(ENV)=1`；其中 `finalGateWording` 的“0 REGRESSION/NOT_RUN/BLOCKED”说法与该失败尝试实际 BLOCKED=1 不符；
- `checks[own_pids_terminated].ok=true`：该检查仅表示 **tracked_cleanup**（`cleanupRecords` 中已登记的 184 条自有进程清理记录全部 rc=0），**并不表示运行结束时没有相关进程残留**。

因此：**上述 `isFinal/formalE2EExecuted/finalGateStatus` 标签对该失败尝试无效；`own_pids_terminated.ok=true` 仅能解读为“已跟踪清理成功”，不能解读为“无残留进程”。** 历史 JSON 未改写（以保持失败证据原貌）；本 README 是该尝试的权威状态说明。

## 3. PID 22460 / 184 cleanupRecords 的清理事实

- `cleanupRecords` 共 **184** 条，全部 rc=0 —— 仅覆盖运行器已跟踪的 Java/Rust server/client（含 multi-client 额外 client）进程。
- RustStack 在 client 握手等待失败时，`start()` 抛出异常前已启动的 server 进程未被纳入该次 cleanupRecords，因此 **自有遗留进程 PID 22460（`httpx-server.exe`，`--data-dir .../work/rust-data/JD-B-07-rust`）不在 184 条之中**；它明确出现在失败结果 `checks[own_pids_terminated].detail.tasklist_related_images_at_end` 中（`"httpx-server.exe","22460"`）。**因此该失败尝试结束时存在未跟踪的自有残留进程，`own_pids_terminated.ok=true` 是检查口径不足导致的误读。**
- 失败尝试结束后 TSE 已核实该 PID 命令行属于本次失败 run 的冻结 `rust-bin/httpx-server.exe`（`JD-B-07-rust` dataDir），并执行 `taskkill /PID 22460 /T /F` 终止；随后 `Get-Process java,httpx-server,httpx-client` 计数为 0，无残留。**PID 22460 已终止，不会影响后续正式 run 或系统状态。**
- 本目录不伪造/不补齐任何未生成日志、不补写 `own_pids_terminated` 或 final 标签；以本 README 澄清历史状态。

## 4. 后续修复与正式结果（唯一有效）

- 修复仅在 `tests/acceptance/java_diff_runner.py`：① 按 README 推荐，将 tunnelToken 改用环境变量 `HTTPPROXY_TUNNEL_TOKEN` 传给 `httpx-client.exe`（不再放 argv，避免 URL-safe base64 token 以 `-` 开头被 clap 当选项）；② `RustStack.start()`/`_run_side` 在 start 失败时停止已半启动的栈，避免 server 泄漏；③ 支持 `HTTPX_JAVA_DIFF_FINAL=1` 最终模式标记。修复后的 runner 为 **73,053B / sha256 `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`**；矩阵脚本 `java_diff_e2e.py` 保持 **72,024B / `8ff3f075…`**，compare/rust_expect/allowed_differences/evaluate_case/45 例矩阵均未改；产品代码/RC/web 未改。
- **正式结果为 `final-20261221-1648-t112`**：修好的 harness 在最终 RC 上干净重跑全部 45 例，`CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0、exit=0`，`tasklist_related_images_at_end=[]`、cleanupRecords 186 全 rc=0、own_pids_terminated=true；正式报告 `docs/reports/java-diff-e2e-report.md`；证据目录 `docs/reviews/evidence/java-diff/final-20261221-1648-t112/`。**不得引用本失败目录的任何计数/标签作为通过或正式结果。**

## 5. 后续版本加固项（本轮不改正式 run 所用 runner）

- 条件性低风险后续加固（记录于 t117 修订说明与报告 §6，不在 t117 静默修改 runner 以保持正式 run 证据与 73,053B/`26914db8…` 一致）：`own_pids_terminated` 应同时要求 `tasklist_related_images_at_end == []`，或拆分为 `tracked_cleanup_ok` 与 `no_related_processes_left`；`RustStack.start()` 失败路径应确保半启动栈在异常离开前登记并清理（t112 修复已在 `_run_side` 增加 try/except stop，但检查口径仍建议加固）。
- 正式 run `final-20261221-1648-t112` 的 `checks[own_pids_terminated].detail.tasklist_related_images_at_end=[]`，且 cleanupRecords 186 全 rc=0，故正式结论不受该检查口径问题影响；SE t115 也确认正式结果/证据可信，仅本失败目录标注与报告引用为 low findings。

## 6. t117 修订记录

- 2026-12-21 t117（TSE，响应 SE t115 F-115-03 low）：新增本 README.md 作为失败尝试无效标注；未修改本目录任何历史 JSON/日志；本 README 的 SHA-256/大小记录在正式证据 `final-20261221-1648-t112/artifacts-written-sha256.txt` 与 `provenance.txt`。SE t118 复审 pending；本记录不自行签 review pass/最终门禁。