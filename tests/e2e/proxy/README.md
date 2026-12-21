# qa-proxy E2E 套件（数据面 / 隧道 / 多客户端 / 断连重连 / 指标 / 生命周期）

所有者：qa-proxy（WP-QA-PROXY，任务 t14 先行编写；联调后由 PM 另建验证任务执行）。
范围：`tests/e2e/proxy/**`、`tests/e2e/restart/**`、`tests/perf/**`。本套件**只读复用** TSE 的
`tests/common/**` 与 `tests/fixtures/**`，不修改它们，也不修改生产代码 / `origin/`。

## 1. 覆盖与文件布局

覆盖映射（TC → 需求 → 类/方法）见 [`COVERAGE.md`](COVERAGE.md)，由 `check_coverage.py` 从
`docs/test-plan.md` §7 自动核对并生成：

```powershell
Set-Location D:\proxy\new
python tests\e2e\proxy\check_coverage.py --write-coverage tests/e2e/proxy/COVERAGE.md
# 期望：owned TCs=55 (matrix rows=61) ... missing TCs=0 errors=0 / COVERAGE: OK
```

| 文件 | 内容 |
|---|---|
| `_proxy_support.py` | qa-proxy 测试辅助（非测试目标）：`ProxyCase`（继承 `HarnessCase`，独立 dataDir/端口/进程清理、实例/客户端/代理/指标/日志/断言快捷方式）、`LiveHttpResponse`（TLS 增量响应解析：SSE 时序、截断判定）、`RawScriptServer`（脚本化原始源：大块可压缩响应、富 SSE 事件/跨块 UTF-8）、`PortBlocker`、RSS/PE 辅助 |
| `test_c_runtime_lifecycle.py` | TC-C06/C07/C08/C11/C12/C15/C16 |
| `test_d_cli_tls.py` | TC-D01/D02/D13 |
| `test_d_tunnel_auth.py` | TC-C17/D03/D04/D05/D14 |
| `test_d_multiplex.py` | TC-D06/D07 |
| `test_d_heartbeat_reconnect.py` | TC-D08/D09/D10/D11/D12 |
| `test_e_http_semantics.py` | TC-E01…E07 |
| `test_e_limits_sse.py` | TC-E08…E16 |
| `test_e_target_errors.py` | TC-E17…E20 |
| `test_e_hot_field_reconnect.py` | SE t123 请求级热字段断连重连回归（TC-E09 maxRequestBodyBytes、TC-E17 targetResponseHeaderTimeoutMs/targetConnectTimeoutMs、负向 TC-D07 compressionLevel/heartbeatIntervalSeconds/no-op 不强制断连、TC-E18 name/ipWhitelist/maxConcurrentRequests 不强制断连） |
| `test_g_metrics_snapshot.py` | TC-G01/G02 |
| `test_g_metrics_ledger.py` | TC-G03…G08 |
| `test_g_metrics_reconcile.py` | TC-G09/G10 |
| `test_k03_protocol_probes.py` | TC-K03（协作协议/数据面安全探针：畸形握手、超大帧、认证后非法帧、畸形 HTTP、10s hello 超时） |
| `test_k07_proxy_secrets.py` | TC-K07（协作秘密扫描：trace 级别代理流量标记不落日志/审计/指标/文件/客户端输出） |
| `test_k_lo_boundaries.py` | TC-K08（无额外限流/配额/熔断/重试/缓存/响应压缩/WAF）与 TC-L01（Upgrade/WebSocket 不透传） |
| `../restart/test_c13_restart_recovery.py` | TC-C13（三类重启场景：自动恢复+客户端重连、端口占用恢复失败、手动 stop 保持） |
| `../../perf/` | TC-K01 性能参考基线（`perf_lib.py`、`run_baseline.py`、`baseline.mjs`、`test_k01_perf_baseline.py`）；详见 `tests/perf/README.md` |

共 58 个 TC（自有 55 + 协作 K01/K03/K07）、**129 个测试方法 / 62 个测试类**（t126 按 SE t123 裁定新增 4 类/8 方法）；所有用例均带 `@runner.tag(...)`、`TC_ID`、`REQUIREMENTS`，没有空壳/占位/跳过装饰器。

## 2. 运行方式（联调后）

前提：release 二进制已构建（`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked`），需真实 `target/release/httpx-server.exe` 与 `httpx-client.exe`；被测前端与 `web/out` 非本套件依赖。测试目标为 `tests/fixtures/mock_target.py` 与套件内 `RawScriptServer`，中继为 `tests/fixtures/tcp_relay.py`，HPX3 探针为 `tests/common/probes.py`。

```powershell
Set-Location D:\proxy\new

# 1) 分目录原生发现（WBS 命令，逐个模块调试）
python -m unittest discover -s tests/e2e/proxy -p "test_*.py" -v
python -m unittest discover -s tests/e2e/restart -p "test_*.py" -v
python tests\perf\run_baseline.py --report tests\perf\baseline-report.md   # 可选 P2 参考，约 25s

# 2) TSE runner（标签过滤 / 写 runner-results.json / 生成验收证据）
python tests\common\runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --start-dir tests/perf --run-id qa-proxy-rc1
python tests\common\runner.py --start-dir tests/e2e/proxy --tags proxy,tunnel,instance --exclude-tags heavy --run-id qa-proxy-fast
python tests\common\runner.py --start-dir tests/e2e/proxy --tags metrics --run-id qa-proxy-metrics
python tests\common\runner.py --start-dir tests/e2e/proxy --tags security,boundary --run-id qa-proxy-sec
python tests\common\runner.py --start-dir tests/e2e/proxy --tags heavy --run-id qa-proxy-heavy   # 8MiB/慢消费者/并发 50，串行
python tests\common\runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --tags resilience --run-id qa-proxy-resilience
```

- 标签：`proxy`、`tunnel`、`instance`、`metrics`、`resilience`、`heavy`、`security`、`boundary`、`perf` 及优先级 `p0/p1/p2`。`heavy`（E08/E12/E13）与 `metrics`（尤其 G09 需 50–70s）建议串行/单独运行。
- 单个用例：`python -m unittest tests.e2e.proxy.test_e_limits_sse.TestE14ConcurrencyLimit -v`（从 `new/` 目录；或 `python tests\common\runner.py --start-dir tests/e2e/proxy --tags ...`）。
- 失败/通过证据：`<HTTPX_ARTIFACTS_DIR 默认 tests/artifacts>/<run-id>/<测试方法名>/` 下按用例写入 `*.json`（如 `g09-ledger.json`、`e12-slow-consumer.json`、`k03-postauth-cases.json`）以及 `HarnessCase` 的进程 stdout/stderr 日志；默认通过用例也保留，失败现场始终保留。
- 环境变量同 `tests/common/README.md`：`HTTPX_SERVER_BIN`、`HTTPX_CLIENT_BIN`、`HTTPX_ARTIFACTS_DIR`、`HTTPX_RUN_ID`、`HTTPX_KEEP_ARTIFACTS`。

### 2.1 执行状态与验证记录

t14 先行编写阶段验证：`python -m compileall -q tests/e2e/proxy tests/e2e/restart tests/perf` exit 0；`runner.py --list-tags` 发现 121 tests；`check_coverage.py` 输出 `COVERAGE: OK`（55 自有 TC / 61 矩阵行 / 58 类 / 121 方法）。

**t114 旧最终 RC 真实执行（2026-12-21，run-id `20261221-1819-t114-qa-proxy`）**：当时 121 方法在冻结 release `httpx-server.exe`（sha256 `c280bff6…`）/`httpx-client.exe`（`7a05a699…`）上真实运行，结果 **118 PASS / 3 FAIL / 0 SKIP / 0 ERROR**（58 TC：56 PASS，TC-D14/R-95 与 TC-E19/R-84 FAIL；全部 P0 通过）。失败为 2 个产品缺陷（D02 共享 + QA-PROXY-01）与 1 个待 SE 裁定项（QA-PROXY-02）；性能基线 functionalOk=True/referenceAllMet=True。完整报告、缺陷证据、校准说明与证据索引见 [`docs/reports/qa-proxy-report.md`](../../../docs/reports/qa-proxy-report.md) 与 `tests/artifacts/20261221-1819-t114-qa-proxy/`。SE t123 已裁定 QA-PROXY-01/02 均为真实 P1 产品缺陷（TLS 握手超时→502 `TARGET_TLS_ERROR`；4 个请求级热字段变更→服务端关闭旧隧道、客户端自动重连取新 AUTH_OK）。

**t126 测试更新（新 release 尚未重建，仅静态验证，不在旧 RC 上宣称通过）**：按 SE t123 更新 `test_e_target_errors.py`（E17 `test_response_header_timeout_returns_504_and_metrics` 改为 5000ms 初始→PATCH 300ms→等自动重连→`/hang-headers` 504 耗时 0.25–2.0s；E20 六错误含假通过同样等待重连并断言 504 耗时；E17 黑洞 TCP 超时改 1000ms 预算，仅 504 `GATEWAY_TIMEOUT` 或超时预算前的即时 OS 502；E19 hot 保持同进程客户端 ≤2.2s 收到 200、校验 state/since/desiredState/token 不变、无 rotate 审计、仅 instance.update changedFields 含 targetTlsInsecure；E19 明文端口 1000ms 断言 502 且 0.8–4.0s，另增默认 10000ms 慢测约 8–13s 返回 502；保留 TCP 超时 504/无监听 502/自签 502/响应头 504）；新增 `test_e_hot_field_reconnect.py` 覆盖 `maxRequestBodyBytes` 1024→4096→1024 重连与 3000B 成功/1025B+3000B 413、`targetResponseHeaderTimeoutMs` 5000→300 重连后 0.25–2.0s 504、`targetConnectTimeoutMs` 10000→300 重连 + AUTH_OK 探针前后值、`targetTlsInsecure` 既有严格方法，以及负向 `compressionLevel`（在途 SSE 保持）/`heartbeatIntervalSeconds`/no-op、`name`/`ipWhitelist`/`maxConcurrentRequests` 不强制断连；`token` 变更仍断连并记 rotate 审计由既有 TC-D14 方法覆盖。静态验证：compileall exit0、discover **129** 方法（proxy 125 / restart 3 / perf 1）、check_coverage `COVERAGE: OK`（55 自有 TC / 61 行 / 62 类 / 129 方法）。预期在旧 RC（c280…/7a05…）上：E19 hot 仍因未重连而失败、E20/E17 新重连断言与新增热字段重连断言失败、E19 plaintext 仍 504 失败；D14 PATCH rotate 审计失败（D02）。新 RC 冻结后由 PM 另派复测，以新 release 实跑为准。

真实执行的复跑命令：

```powershell
Set-Location D:\proxy\new
python tests\common\runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --start-dir tests/perf --run-id <new-run-id>
python tests\perf\run_baseline.py --report tests\perf\baseline-report.md
```

真实结果（PASS/FAIL、缺陷单、复测）以 `docs/reports/qa-proxy-report.md` 与 artifacts 为准；**本套件不自行声明验收通过**。二进制缺失时 `HarnessCase` 通过 `skip_if_missing_server/client` 显式 `SKIP(env)`（SKIP 永不计 PASS）。

**t149 R2 新最终 RC 真实执行（2026-12-22，run-id `20261222-0245-t149-qa-proxy-r2`）**：在 C1 修复后重建的新最终 RC（release `httpx-server.exe` sha256 `6578fa3a…`/10,036,736B、`httpx-client.exe` sha256 `bfea9af0…`/5,807,104B；`web/out` 65 文件/1,087,962B/aggregate `d6ca7513…`；origin clean `d64ae14…`；快照内容与 t147 冻结一致）上全量真实运行 **129 方法 / 58 TC / 62 类 → 129 PASS / 0 FAIL / 0 SKIP / 0 ERROR**（runner exit 0，unittest 830.1s，2026-12-22 03:44:11→03:58:02 +08；p0 44/44、p1 78/78、p2 5/5）。旧旧 RC（t114 `c280…/7a05…`）的 3 个 FAIL 方法（TC-D14 PATCH token 双审计、TC-E19 `targetTlsInsecure` 热生效、TC-E19 https→明文 502）全部 PASS；新增热字段/负向/阶段边界用例（E09/E17/E18/E19/E20/D07/D14 等）全部 PASS。性能：独立基线 exit 0、31.44s、functionalOk=True/referenceAllMet=True（S1 345.1 rps/p50 144.353ms/p95 174.257ms；S2 200/200；S3 8MiB 0.387s 校验一致；S4 30/30 p95 1.408ms）；全量内 TC-K01 亦 PASS（344.28 rps、S4 p95 0.442ms）。**校准说明（QA 自有测试，唯一测试改动）**：第一轮全量曾 128 PASS/1 FAIL（TC-K07 `snapshot(api,iid)` 8s 等不到 per-instance 快照）；经未改测试 4 次隔离实测（FAIL/PASS/FAIL/FAIL）、server 日志与 metrics.db 首个 tick 时间（启动后约 10.05–10.65s，默认 `metricsIntervalSeconds=10`）证实是 K07 未启用快测 metrics 的 QA setup 时序竞态（非产品缺陷，R2 server 与 t147 同一二进制）。按既有惯例（D07/G02 等同法）在 K07 `make_instance` 前加 `self.enable_fast_metrics(api, 1)`（仅 +9 行注释/调用，不删改/弱化任何断言），校准后 K07 单独 3/3 PASS，再干净全量重跑得 **129/129 PASS**（原失败证据保留在 run 目录 `logs/run-01-pre-k07-calibration/`）。完整报告：[`docs/reports/qa-proxy-final-r2-retest-report.md`](../../../docs/reports/qa-proxy-final-r2-retest-report.md)；证据 `tests/artifacts/20261222-0245-t149-qa-proxy-r2/`。

## 3. 测试设计要点（对应 test-plan §8.4–§8.7 / §8.9–§8.11）

- **隔离**：每个测试方法独立 server（新 dataDir、动态 admin/实例端口）、独立 MockTarget/RawScriptServer、独立客户端进程；`tearDown` 强制清理客户端、中继、目标、服务端。重启用例显式复用同一 dataDir 与 adminPort 模拟真实重启。
- **轮询优先**：状态/计数/日志用 `wait_instance/wait_connected/wait_snapshot/wait_totals/wait_for/wait_log` 轮询至上限；固定 `sleep` 仅用于 AC 明确要求的静默窗口（离线 ≥10s、慢消费者 5s）、热生效留出窗口（≤2s 的 1.6s 裕量）或 R-111 对齐到 10s 汇总周期。
- **安全探针**：TC-K03 覆盖预认证畸形/超大长度（不分配）/旧 HPX2/业务帧当首帧、10s 未完整 hello 超时、认证后未知 type/保留 flags/零长 SSE_CHUNK/长度不符/长度炸弹/超长 ABORT、代理口畸形 HTTP 行/超大头部/200 个头；TC-K07 在 server `logLevel=trace` + client `--log-level trace` 下注入 AUTH/COOKIE/BODY/QUERY 标记并扫描日志 API/日志文件/审计/指标/配置/数据目录/客户端输出/代理错误响应；E20 逐项校验 6 类代理错误信封无堆栈/路径/令牌/会话/CSRF。
- **计数口径（AC-111）**：TC-G09 在 `metricsIntervalSeconds=10` 的全新 dataDir 中，`quiesce` 后对齐到新周期起始，依次产生 5 行台账（GET /a、POST /b 50B、SSE 3×10B、白名单 blocked、无客户端 503），等待 ≥2 个周期后断言快照 `totals`/`methods`/`statusClasses`/`ips`/`paths`/`tunnel` 精确增量，并轮询 SQLite `SUM(value)`（`kind='delta'`）与快照一致、无 `kind='total'`、无零值样本。热生效白名单切换留 1.6s 裕量并在操作总耗时超 9s 时明确失败（不断言虚假通过）。
- **不重发/乱序/流控**：D06 单隧道 30 并发慢请求（响应允许乱序，总耗时显著小于串行 9.3s）；D10/D16 用每客户端独立 `TcpRelay` 的 `s2c_bytes` 增量归属请求与重试检测；E14 用 `/slow` 占满 `maxConcurrentRequests=2` 验证第 3 个请求 ≤1s 503 且目标只收到 2 次；E12 下游暂停读取 5s 期间普通请求 ≤5s 成功、OS 工作集/快照 RSS 增长 ≤64MiB 且远小于目标尝试产出，随后断开触发取消并恢复。
- **时间断言容差**：心跳半开 ≤4.4s（契约 2×1s + 容差）、SSE 首事件 ≤1s、504 在 0.3s 超时下 0.2–3s 到达、Ctrl+Break 退出 ≤2.5s、客户端退出码 2/3/4 在 10–12s 内。

## 4. 已知条件项与契约边界（详见 `COVERAGE.md` §4）

1. **R-84 受信任证书目标（系统信任测试 CA）**：不在 Windows 系统信任库安装测试 CA；默认验证路径以“自签 HTTPS 目标 → 502，热改 `targetTlsInsecure=true` → 200/SSE/503 透传”覆盖，Host/SNI 由 `targetHost` 决定。若后续 TSE 提供系统信任根环境，可在 TC-E19 追加该条件子项。
2. **R-82 黑洞地址连接超时**：`targetConnectTimeoutMs=200` + `10.255.255.1` 按契约接受 504，或 OS 立即报错时的 502，并记录实际结果（`e17-blackhole.json`）。
3. **R-111 `target.responseBytes` 的 SSE 归属**：AC-111.1 表第 3 行未列出该字段；TC-G09 对其增量接受 120（仅普通响应）或 150（含 SSE 3×10 字节），其余表格列出的字段全部精确断言；若 SE/TSE 固化口径只需收紧该断言。
4. **R-103/G05 与 E11 的 `sse.streams.aborted`**：下游断开、目标 RST、服务端检测到客户端断连均按架构 §9.2/§9.5 计 `aborted+1` 且 `completed` 不变；每个流至多一次（G05 额外等待一个周期复核不重复累加）。
5. **管理面 TLS/静态/会话/封禁/配置/审计/UI 等**属 qa-auth/ TSE 的用例，不在本套件内；协作点（如管理入口封禁不影响代理 E01、令牌轮换审计 D14、访问日志脱敏 K07）已包含。

## 5. 维护约定

- 不改 `tests/common/**`、`tests/fixtures/**`；需要公共能力扩展时先与 TSE 协调。本套件私有辅助只放在 `tests/e2e/proxy/_proxy_support.py` 与 `tests/perf/perf_lib.py`。
- 用例断言来自 `docs/requirements.md`、`docs/test-plan.md`、`docs/api-contract.md`、`docs/config.md`、`docs/protocol.md` 原文；发现契约缺口按 test-plan §2.6 走 CLAR/OPEN，不擅自放宽硬口径。
- 新增/调整 TC 映射后重新运行 `check_coverage.py --write-coverage tests/e2e/proxy/COVERAGE.md`。
