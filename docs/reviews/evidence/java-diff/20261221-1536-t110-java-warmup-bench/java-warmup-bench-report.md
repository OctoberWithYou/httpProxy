# Java vs Rust 代理延迟校准（JIT 预热后；探索性，不是 R-161 最终门禁/性能 SLA）

- Run ID: `20261221-1536-t110-java-warmup-bench`; 时间: 2026-12-21T15:33:50+08:00 – 2026-12-21T15:36:56+08:00; 模式: full
- 结论属性: **EXPLORATORY / CALIBRATION ONLY**；`finalGate=false`、`r161Final=false`；不修改 45 例功能差分结果/门禁。
- **前置更正**：t105/t107 预跑每个 case 都新起 Java/Rust 栈（`java_diff_runner.py` `One fresh Java stack and one fresh Rust stack are started per case`），没有 JVM warmup。故 t107 的 `elapsed_ms`（Java 约 181–265ms vs Rust 约 11–35ms、中位约 15.8x）是**单次/冷启动首轮观察**，不是公平性能结论；旧 t105/t107 数据原样保留不改写。

## 方法与公平性

- 旧 Java：阶段 A baseline（`http-proxy.jar` + 临时 JKS/空白名单/level=3）真实 Server+Client；新 Rust：当前可用 release server/client 固定副本 + web/out 固定副本真实 Server+Client；同一外部 MockTarget 进程（127.0.0.1 动态端口）、同一请求 workload/确定性 body（8MiB seed=20261221）、同一台机、同一 Python 客户端（TLS 忽略旧自签证书）。
- 预热：每侧先发 `get_small` 至少 600 次（每段 50 次，自适应最多 1600 次直至分段中位收敛）；8MiB 下载/上传各自再预热 20 次起（每段 5，自适应最多 60）。**每侧仅启动一次栈，预热与测量共享该进程**；预热请求覆盖 Python TLS→代理→隧道→Java/Rust Server+Client→目标全路径。
- 稳态测量：`fresh_conn` 主口径（每个请求新建 TLS 连接，JIT 已预热；`connect_ms` 含 TLS 握手并单列；无首次/冷启动样本）；每场景 5 轮 × 100（小 GET）或 5 轮 × 10（8MiB）。`persistent` 参考口径：尝试复用长连接，实际复用/重连次数计数；旧 Java `ForwardRequestHandler` 每次 `exchange.close()`，如服务器每响应关闭连接则其 persistent 实际为每请求重连（含握手），Rust 可复用则单列，二者不混算。
- 统计：median/mean/p95（nearest-rank）/min/max；每轮中位数与原始样本均保存在 JSON。`cold_first` 是全新栈首个请求（TLS+JVM/Rust 首次），不计入稳态。
- 目标 MockTarget 是独立进程；8MiB 的 Python 目标生成/回显 CPU 仍计入两侧（相同 workload），故这是端到端代理对比，不是纯网络/纯代理上限。无并发、无错误注入、无 JVM 调优参数（默认 GraalVM 21.0.8）。

## 结果摘要（ms；中位/均值/p95）

| side | scenario | cold_first(1req) | warm fresh_conn median / mean / p95 (n) | warm persistent median / mean / p95 (n, reuse ratio) | warmup requests (stable) |
|---|---|---:|---|---|---:|
| java | get_small | 186.79 | 12.495 / 14.254 / 29.69 (500) | 3.96 / 4.293 / 6.622 (500, reuse=1.0) | 600 (True) |
| java | download_8mib | 934.376 | 196.245 / 205.12 / 293.292 (50) | 149.489 / 152.833 / 179.742 (50, reuse=1.0) | 35 (True) |
| java | upload_8mib | 1201.538 | 181.052 / 179.776 / 210.537 (50) | 153.282 / 153.198 / 186.373 (50, reuse=1.0) | 30 (True) |
| rust | get_small | 13.413 | 11.525 / 18.223 / 33.138 (500) | 2.196 / 2.579 / 3.835 (500, reuse=1.0) | 600 (True) |
| rust | download_8mib | 185.683 | 171.604 / 170.068 / 210.062 (50) | 152.819 / 151.894 / 173.59 (50, reuse=1.0) | 20 (True) |
| rust | upload_8mib | 470.009 | 154.734 / 157.187 / 183.621 (50) | 136.185 / 144.065 / 162.079 (50, reuse=1.0) | 20 (True) |

## 结论摘要

- get_small fresh_conn（每请求新 TLS；主口径）稳态中位: Java 12.495ms vs Rust 11.525ms；Rust 中位更快（Java/Rust=1.08x，Rust 快 1.08x）；均值 Java 14.254ms / Rust 18.223ms；p95 Java 29.69ms / Rust 33.138ms；各 500/500 样本（含每次 TLS 握手，connect 中位 Java 7.152ms / Rust 8.807ms）。
- get_small persistent（长连接尝试；参考口径）稳态中位: Java 3.96ms（观测复用率 1.0，新连接 0）vs Rust 2.196ms（观测复用率 1.0，新连接 0）；Rust 中位更快（Java/Rust=1.80x，Rust 快 1.80x）；均值 Java 4.293ms / Rust 2.579ms；p95 Java 6.622ms / Rust 3.835ms；样本 500/500。
- get_small 冷首请求 vs 预热后 fresh_conn 稳态中位: Java 186.79ms → 12.495ms（14.9x 改善）；Rust 13.413ms → 11.525ms（1.2x）。
- download_8mib fresh_conn（每请求新 TLS；主口径）稳态中位: Java 196.245ms vs Rust 171.604ms；Rust 中位更快（Java/Rust=1.14x，Rust 快 1.14x）；均值 Java 205.12ms / Rust 170.068ms；p95 Java 293.292ms / Rust 210.062ms；各 50/50 样本（含每次 TLS 握手，connect 中位 Java 7.67ms / Rust 7.709ms）。
- download_8mib persistent（长连接尝试；参考口径）稳态中位: Java 149.489ms（观测复用率 1.0，新连接 0）vs Rust 152.819ms（观测复用率 1.0，新连接 0）；两者中位基本持平（Java/Rust=0.98x，差异 <5%）；均值 Java 152.833ms / Rust 151.894ms；p95 Java 179.742ms / Rust 173.59ms；样本 50/50。
- download_8mib 冷首请求 vs 预热后 fresh_conn 稳态中位: Java 934.376ms → 196.245ms（4.8x 改善）；Rust 185.683ms → 171.604ms（1.1x）。
- upload_8mib fresh_conn（每请求新 TLS；主口径）稳态中位: Java 181.052ms vs Rust 154.734ms；Rust 中位更快（Java/Rust=1.17x，Rust 快 1.17x）；均值 Java 179.776ms / Rust 157.187ms；p95 Java 210.537ms / Rust 183.621ms；各 50/50 样本（含每次 TLS 握手，connect 中位 Java 7.321ms / Rust 8.574ms）。
- upload_8mib persistent（长连接尝试；参考口径）稳态中位: Java 153.282ms（观测复用率 1.0，新连接 0）vs Rust 136.185ms（观测复用率 1.0，新连接 0）；Rust 中位更快（Java/Rust=1.13x，Rust 快 1.13x）；均值 Java 153.198ms / Rust 144.065ms；p95 Java 186.373ms / Rust 162.079ms；样本 50/50。
- upload_8mib 冷首请求 vs 预热后 fresh_conn 稳态中位: Java 1201.538ms → 181.052ms（6.6x 改善）；Rust 470.009ms → 154.734ms（3.0x）。
- 结论：JVM/Rust 预热后，差距远小于此前单次冷启动预跑呈现的 ~15.8x。小 GET：fresh_conn 主口径中位 Java 12.495ms vs Rust 11.525ms（基本持平，TLS 握手主导，均值/p95 互有高低：Java mean 14.254/p95 29.69 vs Rust mean 18.223/p95 33.138）；长连接复用 persistent 中位 Java 3.96ms vs Rust 2.196ms（Java/Rust=1.80x，Rust 快约 1.8x，绝对值差约 1.8ms），远非数量级差距。8MiB 下载：fresh_conn 中位 Java 196.245ms vs Rust 171.604ms（Java/Rust=1.14x），persistent 中位 Java 149.489ms vs Rust 152.819ms（0.98x，基本持平）。8MiB 上传回显：fresh_conn 中位 Java 181.052ms vs Rust 154.734ms（1.17x），persistent 中位 Java 153.282ms vs Rust 136.185ms（1.13x）。8MiB 传输受目标 Python 生成/回显与客户端读/拷贝 CPU 影响显著，应视作端到端接近/小幅差距（约 ±0–20%）而非官方性能 SLA。
- 此前基于 t107 单次 fresh-stack 的 Java ~181–265ms vs Rust ~11–35ms / 中位 ~15.8x 不可作为性能结论：它对应冷启动/首轮观察。本基准同场景冷首 vs 预热后：get_small Java 186.79ms → fresh_conn 12.495ms / persistent 3.96ms（Rust 13.413 → 11.525 / 2.196ms）；download Java 934.376→196.245ms（Rust 185.683→171.604ms）；upload Java 1201.538→181.052ms（Rust 470.009→154.734ms）。

## 限制

- Exploratory benchmark on one Windows 11 machine, one run; no CPU pinning, NUMA, warmup across multiple OS sessions, or JVM tuning; numbers are not a formal SLA.
- Old Java ForwardRequestHandler calls exchange.close() after each response, but in this run its HttpsServer kept TCP/TLS connections reusable in keep-alive mode (steady persistent reuse ratio=1.0 for both Java and Rust; see raw new_connections/reused_requests). Persistent results reflect observed behavior for this client/workload; other clients or modes may differ. fresh_conn (new TLS per request after warm-up) is the primary apples-to-apples mode; persistent is a separate keep-alive reference.
- 8MiB workloads include Python MockTarget's deterministic payload generation (/bytes) and JSON echo (/echo) CPU plus Python client read/copy; both stacks share the same target workload, but target/client overhead can mask pure proxy differences especially for fast Rust.
- No concurrency, error paths, SSE, TLS verification/handshake variations, cross-machine network, or long-duration memory/GC/thermal stability were measured.
- Java baseline is the unchanged old project built in stage A (no source/JVM-flag modifications); Rust release copies are the current available build at run start, not necessarily WP-11 final RC; no production code or functional matrix was changed.
- Each side/scenario runs on its own fresh Server+Client stack: cold_first is the very first request on that cold stack (separate from steady). This bounds connection churn per stack and avoids mixing warm-up/cold samples; total process startup per scenario is reported separately and not part of steady latency. Earlier single-stack runs that reused one stack across all scenarios were exploratory and are not used for the reported numbers.
- Harness robustness / aborted setup attempts: fresh-TLS bursts create many short-lived target connections and OS TIME_WAIT entries. During setup of this calibration, a few earlier full attempts aborted on intermittent target-connect timeouts (Rust proxy 504 after ~150-675 fresh requests in a stack; one old-Java 500 with Java HttpClient ConnectException). These aborted attempts are NOT included in reported latency statistics. Final harness mitigations: fresh Server+Client stack per side/scenario, external MockTarget listen port outside the OS dynamic range (18080-19079), runtime backlog 1024, 300 GET core warm-up on large stacks. Final run completed all stacks with zero invalid responses. The intermittent connect timeout under extreme fresh-connection churn was not conclusively root-caused; treat it as a harness/environment note and possible follow-up robustness question, not a performance regression conclusion.

## 证据

- 机器可读结果: `D:\proxy\new\tests\artifacts\20261221-1536-t110-java-warmup-bench\java-warmup-bench\java-warmup-bench-results.json`
- 每侧日志: `D:\proxy\new\tests\artifacts\20261221-1536-t110-java-warmup-bench\java-warmup-bench/logs-java/`、`D:\proxy\new\tests\artifacts\20261221-1536-t110-java-warmup-bench\java-warmup-bench/logs-rust/`；target: `D:\proxy\new\tests\artifacts\20261221-1536-t110-java-warmup-bench\java-warmup-bench/target.log`
- 脚本: `tests/acceptance/java_diff_warmup_bench.py` SHA-256 `None`

