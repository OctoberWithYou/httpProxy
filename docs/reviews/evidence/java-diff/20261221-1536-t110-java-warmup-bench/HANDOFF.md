# t110 — Java 差分延迟校准：JIT 预热后的公平性能对比（探索性 / 非最终门禁）

- Run ID：`20261221-1536-t110-java-warmup-bench`；任务：`t110`（TSE，attempt 1）；日期：2026-12-21 15:33:50–15:36:56（Asia/Shanghai）；耗时 185.9s；脚本 exit=0。
- 属性：**EXPLORATORY / CALIBRATION ONLY**；`finalGate=false`、`r161Final=false`、`exploratory=true`。**不是 R-161 最终门禁/最终验收，不是正式性能 SLA**；不改变 45 例功能矩阵/compare/允许差异/判定/evaluate_case；旧 t105/t107 数据不改写。
- 结论先行：**此前给用户看的 t107 “Java ~181–265ms vs Rust ~11–35ms / 中位 15.8x” 属于每例新起栈、无 JVM 预热、仅一次请求的冷启动/首轮观察，不能作为性能结论，应更正/撤回该倍数说法。** JIT 预热后差距远小于 15.8x：小 GET 每请求新连接口径基本持平（中位 12.495 vs 11.525ms，TLS 握手主导）；长连接复用口径 Java 约 3.96ms vs Rust 约 2.20ms（Rust 快约 1.80x，绝对差约 1.8ms）；8MiB 下载/上传回显 Java 与 Rust 相差约 0–17%（下载 persistent 基本持平 0.98x；上传 Rust 快约 1.13–1.17x），远非数量级差距。

## 1. 现状确认（为什么此前数字不是公平性能结论）

- `tests/acceptance/java_diff_runner.py` 顶部说明（L13）：`One fresh Java stack and one fresh Rust stack are started per case`；实际 `_run_side()` 每个 case 都新建 `JavaStack(...).start()` / `RustStack(...).start()`。全仓 `java_diff_runner.py`/`java_diff_e2e.py` 无 JVM/Rust warmup 逻辑（只有每次冷启后一次/少量功能请求）。t107 结果中 `observed.{java,rust}.elapsed_ms` 是**该例第一次（或第一次于该功能路径）的单次端到端请求耗时**，包含：JVM 类加载/JIT 未预热、旧 Java Server 首次 HTTPS 监听建立后首请求、首次 TLS/HttpClient 初始化、以及例间新进程冷启动；不可与 Rust 预热稳态吞吐等同。
- t107 摘要：JD-M-01 `java_ms=265.1 / rust_ms=18.3`（raw 264.8/18.0）；JD-B-04 `995.1/227.3`；JD-B-05 `980.4/205.4`。这些值保留于 t107 evidence（结果 sha256 `804c57b3…`，manifest 校验未变），不改写；仅在 README/本报告/报告模板注明其口径为冷启动单次观察，**不能用于性能倍数结论**。

## 2. 方法（独立基准，不改产品/功能矩阵）

脚本：`tests/acceptance/java_diff_warmup_bench.py`（可作为 evidence-only/独立复用脚本；新增文件；当前 sha256 `9badc8686d42f1c0849f35a3faca0e18f41dc536c1fddde472209fd3e7760e50`，54,177B；原始数据由 run 时脚本 `9ccc3814…` 50,799B 产生，见 §7 说明）。
用法：
```powershell
cd D:\proxy\new
python tests\acceptance\java_diff_warmup_bench.py --run-id <run-id>
# 可选：--quick（仅调试，不用于报告）；--out-dir；--rust-server-bin/--rust-client-bin/--web-out；--java-baseline-dir
```
- **真实双栈**：旧 Java 复用阶段 A baseline（`http-proxy.jar` 21,157,627B/`9fc33d83…`、临时 `keystore.jks`、空 `ip-whitelist.txt`、`compression-level.txt=level=3`）真实启动 `java -jar http-proxy.jar server …` + `client …`；Rust 固定当前 release 副本 `httpx-server.exe`/`httpx-client.exe`（见 §4）+ `web/out` 固定副本，真实启动 server + 经 admin API 登录/创建实例/启动 + 真实 `httpx-client --tls-ca`。两栈均与**同一外部 MockTarget 进程**（`tests/fixtures/mock_target.py`，`127.0.0.1:18080`，control `19080`，独立 OS 进程避免 Python GIL 混入客户端线程）通信；同一 workload/请求路径/确定性 8MiB payload（`seed=20261221`）；同一 Python TLS 客户端（忽略旧自签证书）。
- **每侧每场景 fresh 栈**：`get_small`、`download_8mib`、`upload_8mib` 各自启动全新 Java 或 Rust Server+Client 栈（共 6 次栈启动；启动耗时单独记录，不计入稳态）。每次 fresh 栈先发 **cold_first**：该场景在本栈上的**第一个请求**（冷 JVM/Rust + 冷 TLS，独立记录、绝不混入稳态）。
- **JIT 预热**：
  - `get_small` 栈：cold_first 后连续 **600 次** fresh-connection 小 GET（每段 50 次，自适应最多 1600；实测 600 次收敛，最后 4 段中位 11.824/13.867/12.351/12.681ms，range/median=0.163≤0.35、drift=0.027≤0.30）。
  - `download_8mib` / `upload_8mib` 栈：cold_first 后先 **300 次** fresh-connection 小 GET（每段 50，自适应最多 600；实测 300 次 stable=True）预热 Server/Client/HttpClient/TLS 核心路径；再做该场景**大路径专项预热**：≥20 次 fresh-connection 8MiB 请求（每段 5，自适应最多 60；download 实测 35 次收敛，upload 20 次收敛），均记录分段中位曲线与收敛判据。
  - 预热与稳态共享该场景进程；不同场景不复用进程（避免跨场景冷/热混算与单栈累积数百次 fresh 连接产生的 harness 抖动）。
- **稳态测量（每场景 5 轮）**：
  - `fresh_conn`（**主口径，apples-to-apples**）：每个请求新建 TLS 连接（经 Python `HTTPSConnection.connect()`）；`total_ms = connect_ms(TCP+TLS) + wire_ms(request/response 完成)`；`connect_ms` 单列；主指标中位数/均值/p95 包含每次 TLS 握手，但已排除冷启动/首次栈/JIT 未预热。小 GET 5×100=500 样本；8MiB 下载/上传 5×10=50 样本。
  - `persistent`（**长连接尝试，参考口径**）：独立 session，先做未计入计时的预热连接（小 GET 20 次 / 大场景 5 次）建立并确认复用；随后每场景再测 5×100 或 5×10。记录实际 `new_connections`、`reused_requests`、`reuse_ratio`、`retry_reconnects`；若服务端关闭连接，重连/握手包含在 total_ms 中。**本次实测 Java 与 Rust 的 persistent 稳态均 reuse_ratio=1.0、new_connections=0**（旧 Java `ForwardRequestHandler.exchange.close()` 并未阻止其 HttpsServer 在本客户端下复用 TCP/TLS；与“旧 Java 一定每响应断连”的直觉不同，以观测为准）。
- 统计：median（统计学中位）、mean（算术均值）、p95（nearest-rank）、min/max；每轮中位数与全部原始样本（ms）保存在结果 JSON；`total_ms` 用 `time.perf_counter`。无 JVM 调优参数（默认 GraalVM 21.0.8），未改 Java 源码/配置（除阶段 A 临时测试材料），未改 Rust 代码。
- 目标进程端口：MockTarget listen `18080–19079`、control `19080–20079`（**刻意放在 Windows 动态端口段 1024–15000 之外**；运行时 `request_queue_size=1024` 仅作为 harness 抗突发措施，不改 fixture 文件）；见 §6 备注。

## 3. 结果（最终干净运行；全部数值来自 `java-warmup-bench-results.json`）

### 3.1 稳态统计（ms）

| 场景 | 模式 | Java n | Java 中位 / 均值 / p95 | Rust n | Rust 中位 / 均值 / p95 | Java/Rust 中位比 | 连接复用 |
|---|---|---:|---|---:|---|---:|---|
| GET `/ok` 小响应 | **fresh_conn（主）** | 500 | **12.495 / 14.254 / 29.690** | 500 | **11.525 / 18.223 / 33.138** | **1.08x**（中位相差 8%，基本持平；均值/p95 Java 略低） | 0%（各请求新 TLS；connect 中位 Java 7.152 / Rust 8.807ms 已含在 total） |
| GET `/ok` 小响应 | persistent（参考） | 500 | **3.960 / 4.293 / 6.622** | 500 | **2.196 / 2.579 / 3.835** | **1.80x**（Rust 快 1.8x；绝对差约 1.8ms） | 100% / 100%（新连接 0/0；排除初始/TLS） |
| GET 8MiB `/bytes` | **fresh_conn（主）** | 50 | **196.245 / 205.120 / 293.292** | 50 | **171.604 / 170.068 / 210.062** | **1.14x**（Rust 快约 14%） | 0%（新 TLS 已含） |
| GET 8MiB `/bytes` | persistent（参考） | 50 | **149.489 / 152.833 / 179.742** | 50 | **152.819 / 151.894 / 173.590** | **0.98x**（基本持平，<5%） | 100% / 100%（新连接 0/0） |
| POST 8MiB `/echo` 回显 | **fresh_conn（主）** | 50 | **181.052 / 179.776 / 210.537** | 50 | **154.734 / 157.187 / 183.621** | **1.17x**（Rust 快约 17%） | 0%（新 TLS 已含） |
| POST 8MiB `/echo` 回显 | persistent（参考） | 50 | **153.282 / 153.198 / 186.373** | 50 | **136.185 / 144.065 / 162.079** | **1.13x**（Rust 快约 13%） | 100% / 100%（新连接 0/0） |

- 每轮中位（fresh_conn）：Java get [13.159, 13.621, 13.038, 11.226, 11.059]；Rust get [11.778, 10.841, 13.645, 10.960, 11.864]；Java download [168.632, 184.943, 199.489, 204.883, 200.702]；Rust download [183.252, 181.203, 160.005, 163.389, 157.825]；Java upload [176.244, 183.415, 185.240, 183.193, 158.705]；Rust upload [150.648, 159.114, 148.410, 153.768, 169.779]。persistent 每轮中位见结果 JSON `per_round_stats`。
- 方差：get_small fresh_conn 有偶发离群（Java max 52.875ms，Rust max 54.514ms；p95 高于中位约 2.5–2.9x），所以均值方向与中位并不完全一致（Java 均值 14.254 低于 Rust 18.223；p95 Java 29.690 低于 Rust 33.138）；fresh HTTP 每请求都做 TLS 握手，受调度抖动影响大。**中位口径两者小 GET 基本持平，不能据此宣称 Rust 在吞吐/尾延迟上大幅领先。**

### 3.2 冷启动首请求 vs 预热后（同场景同栈；冷值不计入稳态）

| 场景 | Java cold_first | Java warm fresh 中位 | 改善 | Rust cold_first | Rust warm fresh 中位 | 改善 |
|---|---:|---:|---:|---:|---:|---:|
| GET `/ok` 小响应 | **186.790ms**（connect 55.391 + wire 131.399） | 12.495ms（persistent 3.960ms） | 14.9x（vs persistent 47.2x） | 13.413ms（connect 10.020 + wire 3.393） | 11.525ms（persistent 2.196ms） | 1.2x |
| GET 8MiB `/bytes` | **934.376ms**（connect 46.273） | 196.245ms | 4.8x | 185.683ms（connect 20.646） | 171.604ms | 1.1x |
| POST 8MiB `/echo` | **1201.538ms**（connect 58.017） | 181.052ms | 6.6x | 470.009ms（connect 10.546） | 154.734ms | 3.0x |

- 冷首 GET 的冷态 Java/Rust ≈ 186.79/13.41 ≈ **13.9x**，与 t107 的 ~15.8x 同量级，说明此前倍数就是冷启动/首轮效应；预热后小 GET fresh 中位比降到 1.08x（基本持平），persistent 降到 1.80x。Java 小 GET 冷首 186.79ms → 预热后 fresh 12.495ms（14.9x 改善），persistent 3.960ms（47.2x）；这是本次校准最重要的更正。
- `download_8mib`/`upload_8mib` 的 cold_first 是各自 fresh 栈首个请求（JVM 全冷；大 body 路径首次），随后 300 GET + 大路径预热；Rust upload cold 470ms→154.7ms（3.0x），Java upload 1201.5ms→181.1ms（6.6x）。

### 3.3 预热曲线（分段中位，ms；完整每请求样本见 JSON）

- Java get_small（600 次，段 50）：`[20.444, 15.805, 16.527, 15.640, 16.008, 15.994, 14.129, 13.520, 11.824, 13.867, 12.351, 12.681]`（stable=True，window seg 9–12 range/median=0.1632）。
- Rust get_small（600 次，段 50）：`[11.157, 12.484, 11.952, 11.186, 11.133, 11.269, 10.969, 11.405, 11.403, 10.819, 10.571, 11.468]`（stable=True）。
- Java download（35 次，段 5）：`[253.626, 252.735, 317.351, 235.668, 193.759, 183.947, 180.224]`；core GET 300 次 stable=True；Rust download（20 次，段 5）：`[185.473, 196.593, 169.968, 184.775]`。
- Java upload（30 次，段 5）：`[301.261, 257.213, 221.096, 194.516, 163.157, 198.201]`；Rust upload（20 次，段 5）：`[158.064, 166.204, 161.781, 160.621]`。6 个场景 warmup `stable_achieved=true`；判据：最后 4 段中位 range/median ≤0.35 且最后一段相对前几段漂移 ≤0.30。

## 4. 固定副本/元数据（结果 JSON metadata 为准）

- **Rust 固定副本（本次 run 开始从 `target\release` 复制并校验 source/pinned 相等）**：
  - `httpx-server.exe`：**9,878,528 B**，source mtime `2026-12-21T15:09:25+08:00`，sha256 **`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`**
  - `httpx-client.exe`：**5,801,984 B**，source mtime `2026-12-21T13:10:34+08:00`，sha256 **`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`**
  - **注意：这是 t110 运行时的当前可用 release（t102 返修期间构建），不是 WP-11 最终签收 RC，也不是 t107 预跑所用的 `ae44defb…`；性能结论仅代表该固定快照，阶段 C/最终 RC 需要重新测量确认。**
- `web/out` 固定副本：65 files / 1,087,962 B / aggregateSha256 `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`（sha256 of sorted `sha256  size  relpath` lines）。
- Java baseline：`docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline`；`http-proxy.jar` 21,157,627 B/`9fc33d83…`；`keystore.jks` 2,248 B/`d9431cef…`；`ip-whitelist.txt` 空；`compression-level.txt` level=3；源 commit `d64ae14…`。
- 环境：Windows 11；Python 3.13.15；Java `21.0.8 2025-07-15 LTS` / javac 21.0.8（Oracle GraalVM，默认 JVM 参数，无 `-XX` 调优）；Node v24.13.0；Rust release 构建（工具链版本由项目 `scripts/cargo.ps1` 管理，本基准只运行固定二进制，不改代码）。（结果 JSON `environment.rustc/cargo` 为 null 是因直接调用 PATH 中无 rustc/cargo；不表示缺失构建工具链。）
- 目标：外部 MockTarget 进程 PID 27100，`127.0.0.1:18080`（control 19080），日志 `target.log`；port 18080/control 19080 见 §2/§6。
- origin：before/after `head=d64ae14ab4fcba4422797012d37c149a50881614`、`status/doc diff` 空、`origin_guard.py` before/after exit0 CLEAN；未写 origin。
- 清理：6 个 side/scenario 栈的 Java/Rust server/client 及 MockTarget 共 13 个自有 PID 均由 `taskkill /T /F` 结束，`cleanupRecords` 13 条全 rc=0，`ownPidsTerminated=true`；`java-work`、`rust-data` 与 `work` 已删除；无残留 Java/Rust/httpx/MockTarget 进程（收尾 Get-Process 验证）；final artifacts 77 files/~17.26MB 保留 pinned 副本、logs、结果/报告/transcript/target.log；证据轻量归档见 §7。

## 5. 结论与更正（供 PM 向用户说明）

1. **此前是否预热？没有。** t105/t107 功能差分每例新建 Java/Rust 栈且没有 JIT 预热；其 `elapsed_ms` 只是单次/冷启动首轮诊断，**不能作为 Java vs Rust 性能对比**；此前呈现的 ~181–265ms vs ~11–35ms / 中位 15.8x 应更正/撤回为“冷启动单次观察”，不是公平性能结论。
2. **预热后结论（探索性、当前快照、单机单次）**：
   - 小 GET（主口径 fresh_conn，每请求新 TLS）：Java 中位 **12.495ms** vs Rust **11.525ms**（Java/Rust=1.08x；基本持平；TLS 握手占约 7–9ms）；长连接复用（persistent，两边 reuse=100%）：Java **3.960ms** vs Rust **2.196ms**（Java/Rust=1.80x，Rust 快约 1.8x，绝对差约 1.8ms）。**不是 15.8x，也不是数量级差距**；此前 15.8x 主要来自 JVM 未预热/冷首请求（本基准冷首 GET 比 13.9x；Java 冷首 186.79ms → 预热后 fresh 12.495ms / persistent 3.960ms）。
   - 8MiB 下载：fresh_conn Java **196.245ms** vs Rust **171.604ms**（Rust 快约 14%）；persistent Java **149.489ms** vs Rust **152.819ms**（0.98x，基本持平）。不同轮次/方差较大，应视为接近。
   - 8MiB 上传回显：fresh_conn Java **181.052ms** vs Rust **154.734ms**（Rust 快约 17%）；persistent Java **153.282ms** vs Rust **136.185ms**（Rust 快约 13%）。
   - 概括：**预热后 Java 旧栈在普通小 GET 上已接近 Rust（新连接口径持平）或仅慢约 1.8x（复用口径，毫秒级差距）；8MiB 大传输两者相差约 0–17%，Rust 在上传/下载多数口径小幅领先，下载 persistent 基本持平。Rust 并非在所有场景都大幅领先，旧 Java 也并非 15.8x 那么慢。**
3. **限制**：单机单次（无 CPU pinning、无重复日/多机、无长时 GC/热稳定性、无并发/错误路径/SSE/跨机网络）；8MiB 含目标 Python `/bytes` 随机字节生成、`/echo` JSON 回显与 Python 客户端读/拷贝 CPU，目标与客户端开销可能压缩两者差距；默认 JVM 参数（未做 JVM 调优/不同 GC/虚拟线程对比）；旧 Java 是原基线未改源码；Rust 是当前 release 固定快照 `c280bff6…` 非最终 RC；persistent 结果依赖本客户端/负载下双方实际复用（本次均 1.0），其他客户端可能不同。**本基准仅探索/校准，不是 R-161 最终门禁或正式性能 SLA，不改变 45 例功能差分结论/允许差异/旧 t105/t107 记录。**

## 6. 透明备注：设置过程与 harness 鲁棒性

- 本基准在最终干净 run 之前有多次**探索性设置尝试**（quick smoke ×2 及若干全量尝试）因 harness/环境侧的间歇性 target-connect 超时中止（Rust 侧偶发 504 duration≈10s：一次在约 156 个 fresh 请求、一次在约 337 个、一次在约 675 个；旧 Java 一次 500 伴随 Java HttpClient ConnectException）。这些中止尝试**没有计入任何报告统计**，结果数据只来自最终干净 run（6 个栈全部完成，0 个 invalid response）。未把它们当作产品性能结论或已确认产品回归；根因未最终定论（可能涉及大量 fresh 短连接/TIME_WAIT、Windows 动态端口范围 1024–15000、目标/客户端连接突发），已把 harness 调整为：每 side/scenario 新栈（限制单栈累积 churn）、MockTarget 独立进程使用动态段外固定端口 18080–19079、运行时 listen backlog 1024、大场景核心预热 300 GET（而非 600/更多）；调整后最终 run 全通过。若后续要排查高 fresh-connection churn 下的间歇 target-connect timeout，可作为独立健壮性/产品问题跟进（非本性能校准结论）。
- 早期单栈跑法（一个 side 栈跑全部三场景）的中间数据（包括一次完整成功 run：Java 12.07/173.37/178.14ms vs Rust 11.61/189.37/159.66ms 等）**没有被采用**；因为其日志/结果在后续重跑中被覆盖，且其口径（每 side 单栈）与本报告最终口径（每 side/scenario fresh 栈、每栈都先 cold_first 再预热）不同。本报告只引用最终 run `20261221-1536-t110-java-warmup-bench` 的结果 JSON。
- **日志覆盖说明**：run 时脚本 `SideStack` 的日志目录按 side 共用 `logs-java`/`logs-rust`，因此每侧只保留了最后一个场景（`upload_8mib`）的 server/client 日志；所有 6 个场景的逐请求原始样本、每轮统计、预热分段/原始曲线均完整保存在结果 JSON；`transcript.log` 记录全部 6 栈过程。已在限制中说明；未来复跑如需保留每场景 server/client 日志，可把 `SideStack` 的 `case_dir` 加场景名（本任务未改脚本，保持与已运行哈希一致）。

## 7. 证据与脚本哈希

- **轻量证据归档**：`docs/reviews/evidence/java-diff/20261221-1536-t110-java-warmup-bench/`：`java-warmup-bench-results.json`、`java-warmup-bench-report.md`、`transcript.log`、`full-run-console.log`、`target.log`、`logs-java/{java-server.log,java-client.log}`、`logs-rust/{rust-server.log,rust-client.log}`、`origin-guard-{before,after}.json`、`origin-before.txt`、`origin-after.txt`、`provenance.txt`、`changed-files-sha256.txt`、`HANDOFF.md`、`evidence-sha256.txt`（全量文件哈希）。
- **完整 artifacts（含 pinned rust-bin/web-out）**：`D:\proxy\new\tests\artifacts\20261221-1536-t110-java-warmup-bench\java-warmup-bench\`（77 files/~17.26MB；`rust-bin/`、`web-out/`、logs、结果/报告/transcript/target.log）。
- **脚本哈希**：原始数据由 run 时脚本 `9ccc38149a24050bd8d966fcd96da2ea9723aa890c356462a5ac2dca5d79ccc2`（50,799B）产生；干净 run 后仅把结论/限制措辞改为完全动态并重生成 markdown 报告（未改任何原始样本/统计/元数据），报告生成脚本/当前脚本 sha256 `9badc8686d42f1c0849f35a3faca0e18f41dc536c1fddde472209fd3e7760e50`（54,177B）。`provenance.txt` 明确记录两者；`java-warmup-bench-results.json` 的 `reporting` 字段记录 `rawRunScriptSha256`/`reportingScriptSha256`/note。
- 旧 t105/t107：证据与 artifacts 的 `java-diff-results.json` 哈希与各自 `evidence-sha256.txt` 校验仍一致（t105 `054403aa…`、t107 `804c57b3…`）；旧 t105/t107 未改写。t107 的 `31/11/3` 与 `34/11/0/0/0` 功能分级亦不受本基准影响。
- 相关文件：`tests/acceptance/java_diff_warmup_bench.py`（新增）；`tests/acceptance/README.md`（新增 t110 说明）；`docs/reports/java-diff-e2e-report.md`（仅加“预跑 elapsed 仅冷启动观察、不作性能结论”注记；仍 NOT_RUN 模板）。未改：`crates/**`、`web/**`、`scripts/**`、`tests/common/**`、`tests/fixtures/**`、`docs/requirements.md`、`docs/wbs-wave2.md`、`docs/test-plan.md`、`docs/reviews/review-log.md`、`docs/reviews/java-diff-echo-oracle-se-ruling.md`、`java_diff_e2e.py`、`java_diff_runner.py`、旧 t105/t107 证据、origin、根 README。

*探索性/校准报告，非 R-161 最终门禁或正式性能 SLA；此前 15.8x 倍数说法应更正为冷启动/首轮观察，预热后真实差距见 §3/§5。*