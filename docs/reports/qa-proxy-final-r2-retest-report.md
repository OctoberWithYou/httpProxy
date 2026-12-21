# WP-QA-PROXY R2 新最终 RC（C1 修复后）全量复测报告（数据面 / 隧道 / 多客户端 / 断连重连 / 指标 / 性能）

| 项目 | 内容 |
|---|---|
| 任务 | t149 · WP-QA-PROXY R2 新最终 RC 全量复测（129 方法 + 性能基线） |
| owner | qa-proxy2 |
| 执行日期 | 2026-12-22（Asia/Shanghai, UTC+8） |
| 最终 run-id | `20261222-0245-t149-qa-proxy-r2` |
| 证据目录 | `new/tests/artifacts/20261222-0245-t149-qa-proxy-r2/`（主证据；另有 6 个 sibling 诊断 run 目录，见 §8） |
| 被测快照 | **R2 新最终 RC**（QA-AUTH-C1 修复后；t146 重建、t147 冻结）：server `6578fa3a…`、client `bfea9af0…` |
| 结论 | **通过（QA 执行结论）**：最终干净全量 **129 PASS / 0 FAIL / 0 SKIP / 0 ERROR**（58 TC / 62 类 / 17 文件，exit 0，unittest 830.1s，wall 831.74s）；旧旧 RC（t114）的 3 个 FAIL 方法全部 PASS；新增热字段/负向/阶段边界用例全部 PASS。独立性能基线 exit 0、31.44s、`functionalOk=True`/`referenceAllMet=True`；全量内 TC-K01 亦 PASS。**第一轮全量的 1 FAIL（TC-K07）经 triage 确认为 QA 自有测试 setup 时序竞态（非产品缺陷）**，已按契约做最小 QA 校准（仅 `test_k07_proxy_secrets.py` +9/−0 行，无断言删改/弱化）并保留原失败证据；校准后 K07 单独 3/3 PASS、干净全量 129/129 PASS。**无产品 findings。** |

> 本报告是 QA 执行结论，不替代 SE/TSE/PM 三签门禁。旧报告 `docs/reports/qa-proxy-report.md`（t114，旧旧 RC `c280…/7a05…`，121 方法 118 PASS/3 FAIL）保持历史记录未改；旧 R1 复测 t139（旧 RC，因 QA-AUTH-C1 被取代中止，仅 perf-independent 历史数据）不计入本结论。

---

## 1. R2 新最终 RC 身份、隔离与环境

### 1.1 二进制 / web 导出 / 快照（`rc-verification.json`、`build.json`、`snapshot-before.*`）

| 对象 | 期望（R2 冻结） | 实测（运行前 02:46 +08） | 判定 |
|---|---|---|---|
| `target/release/httpx-server.exe` | 10,036,736 B / mtime 2026-12-22T01:05:31.305+08:00 / SHA-256 `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`（与 R1/t136 相同，server 未重编） | 同左 | ✅ 一致 |
| `target/release/httpx-client.exe` | 5,807,104 B / mtime 2026-12-22T02:23:51.343+08:00 / SHA-256 `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`（C1 修复后新；非旧 `1dd2ce4a…`/5,802,496B、非旧旧 `7a05a699…`） | 同左 | ✅ 一致 |
| `web/out` | 65 文件 / 1,087,962 B / TSE 配方 aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` | 65 / 1,087,962 B / 同 aggregate（`rc-verification.json` `matchesPinned=true`） | ✅ 一致 |
| 全量快照（t147 冻结） | 803 文件 / 56,223,145 B / aggregate `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d` | `snapshot-before` 完全相同 | ✅ 一致 |

快照分组（`snapshot-before` == TSE t147 `snapshot-initial`，逐文件/字节/mtime 对比）：

| group | count | bytes | aggregate |
|---|---|---|---|
| crates | 97 | 2,406,108 | `1b4b4eaabec2091baa0826b532e11def3887dadf8339b5d4ab42e336c0457fac` |
| root（Cargo.toml/lock、toolchain、README、.gitignore、.dockerignore） | 6 | 107,574 | `f45402158bedf32fcb6bdba1e22e6b26607fd873a6cf40ab0095115ca95696b2` |
| scripts | 3 | 20,881 | `b9a741c42f0a61631c5ebcf17751cc77cad37b1eaafe5da32679b80a7010232d` |
| web_src_config（web/src + 配置） | 59 | 706,609 | `9d9d37b083f37b5c8afe2665ddd272312a97d5b7f2e8fdb6dfd1619522ef7073` |
| tests_src（tests 源码，不含 artifacts/缓存） | 573 | 51,894,011 | `5fe4eb7110edc20b17e20a7ead8c211e7180567042fe3cf61ae8ba8e035d130f` |
| web_out | 65 | 1,087,962 | `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` |
| all_snapshot_files | 803 | 56,223,145 | `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d` |

- `snapshot-compare-vs-t147-initial.txt`：`changed=[] missing=[] added=[]`；全部 7 组 aggregate 相等；release server/client 哈希/大小/mtime 相等；origin_clean 均为 True。`mtimeChanged` 仅为 `tests/e2e/ui/playwright/node_modules/**`（qa-auth3 当时 `npm ci` 重建 node_modules；**SHA/大小全部相同**，仅 mtime）。
- `rc-verification.json` `allMatch=true`：server/client `matchesRc=true`、`isNotOldRc=true`；origin `d64ae14ab4fcba4422797012d37c149a50881614` clean（0 porcelain 行）；`ORIGIN_GUARD: CLEAN`（`origin-guard-before.{log,json}`）；HEAD（运行前）`ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56`，branch `rust-rewrite-admin`。
- 运行期间/之后其他 owner 提交了既有工作（t144/t145/t147 文档与 QA-AUTH R2 报告）：HEAD 现为 `4935a5751fea9fcebbda628d7e48f490c97f533e`（commit `1a69d19`/`91db035`/`4935a57`）。`snapshot-after-tests` 对比显示 **crates/root/scripts/web_src_config/web_out 全部相等**（产品/脚本/前端未变，release 哈希不变）；tests_src 变化仅 3 个测试/文档文件：`tests/e2e/proxy/test_k07_proxy_secrets.py`（本任务 QA 校准，见 §4）、`tests/e2e/auth/QA_AUTH_COVERAGE.md` 与 `tests/e2e/ui/playwright/specs/logs.spec.ts`（qa-auth3 的 R2 报告/校准，非本任务写入）。`missing=[] added=[]`。

### 1.2 环境与隔离

- 主机/OS：Windows 11（10.0.26200，AMD64），Intel Core i7-7700HQ 4 核 8 逻辑 CPU，16 GB RAM；Python 3.13.15（`C:\Users\44380\AppData\Local\Programs\Python\Python313\python.exe`）；Node v24.13.0；cargo 1.100.1；git 2.55.0；curl 8.23.0。`build.json`/`build-fingerprint.log` 已归档（`rustc --version` 采样仍返回 rustup manifest 错误，仅影响环境信息字段，不影响二进制身份/测试）。
- 测试栈：真实 release `httpx-server.exe` + `httpx-client.exe`；目标为 `tests/fixtures/mock_target.py` 与套件内 `RawScriptServer`；中继 `tests/fixtures/tcp_relay.py`；HPX3 探针 `tests/common/probes.py`；套件 `tests/e2e/proxy/**`、`tests/e2e/restart/**`、`tests/perf/**`。
- 隔离：每个测试方法独立 dataDir、动态租约端口、独立 MockTarget/脚本源/客户端进程；`HarnessCase.tearDown` 强制清理。`HTTPX_RUN_ID=20261222-0245-t149-qa-proxy-r2` 导出后，per-test 产物位于 `<run>/<test_method>/`，全量内 TC-K01 位于 `<run>/perf/`；独立基线位于 `<run>/perf-independent/`。
- **与 QA-AUTH 串行**：qa-auth3（t148，R2 QA-AUTH）先独占运行并在 03:23:30–03:23:39 确认最后 Playwright/Edge 退出、通知“MY LAST SUITE EXITED”后保持空闲；QA-PROXY 在此之前只做零负载 precheck（02:45–02:47：快照/哈希/git 读取）。本任务重负载时间窗：独立性能基线 03:24:24.75→03:24:56.20；K07 triage 单跑 03:40:51→03:44:0x；K07 校准单跑 ~03:43:5x→03:44:0x；最终全量 03:44:11.19→03:58:02.94。未与 QA-AUTH 任何重负载重叠（其窗口 ~02:47→03:23:30）。
- 共享机背景：宿主有用户自用应用（Edge/DeepSeek Harness 等）常驻；性能数值仅环回参比（见 §5）。
- 进程清理：最终 03:59:23 检查 `httpx-server/httpx-client/python` 计数 0/0/0；本任务所启进程全部退出（含各诊断/校准子运行）。`origin-guard-after` CLEAN；`d64ae14…` 不变。

### 1.3 执行命令与退出码（均在 `D:\proxy\new`，Windows PowerShell 5.1）

| 步骤 | 命令（要点） | exit | 结果/耗时 |
|---|---|---|---|
| 覆盖映射自检 | `python tests\e2e\proxy\check_coverage.py` | 0 | owned TCs=55（matrix 61 行）classes=62 methods=129 collaboration=K01/K03/K07；missing=0 errors=0；`COVERAGE: OK` |
| 运行前快照 | `python tests\artifacts\<run>\qa_snapshot.py tests\artifacts\<run>\snapshot-before` | 0 | 803 文件；server `6578fa3a…` client `bfea9af0…`；web_out `d6ca7513…` 65/1,087,962B；origin clean |
| 对比 t147 冻结 | `python ...\qa_snapshot_compare.py docs\reviews\evidence\t147-final-rc-r2\snapshot-initial.json ...\snapshot-before.json ...\snapshot-compare-vs-t147-initial.txt` | 0 | 803/803；changed/missing/added 空；组 aggregate 全等 |
| RC 身份核验 | `python ...\qa_rc_verify.py ...\snapshot-before.json` | 0 | `allMatch=true`（`rc-verification.json`） |
| 构建指纹 | `python ...\qa_build_fingerprint.py` | 0 | `build.json`（02:46:30 +08） |
| origin 前 | `python tests\acceptance\origin_guard.py --json-out ...\origin-guard-before.json` | 0 | `ORIGIN_GUARD: CLEAN`，head `d64ae14…`，64 文件 |
| **独立性能基线** | `python tests\perf\run_baseline.py --out tests\artifacts\<run>\perf-independent --run-id 20261222-0245-t149-qa-proxy-r2 --report tests\artifacts\<run>\perf-independent\baseline-report-copy.md` | **0** | 31.44s（03:24:24.75→03:24:56.20）；functionalOk=True、referenceAllMet=True（详见 §5） |
| **第一轮全量**（校准前） | `...\run-full-suite.ps1` → `python tests\common\runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --start-dir tests/perf --run-id 20261222-0245-t149-qa-proxy-r2`（HTTPX_RUN_ID 导出） | **1** | `Ran 129 tests in 807.613s — FAILED (failures=1)`；128 PASS / 1 FAIL（TC-K07）/ 0 SKIP / 0 ERROR；wall 809.53s（03:25:02.20→03:38:31.74）→ 见 §4 |
| K07 未改测试隔离单跑 ×3 | `python -m unittest tests.e2e.proxy.test_k07_proxy_secrets.TestK07ProxySecretHygiene.test_proxy_markers_... -v`（HTTPX_RUN_ID=各诊断 run-id） | 1 / 0 / 1 | wall 13.19 / 14.18 / 12.15s；unittest 11.611 / 12.420 / 11.491s → **FAIL/PASS/FAIL**（时序竞态证据） |
| QA 自有测试校准 | 编辑 `tests/e2e/proxy/test_k07_proxy_secrets.py`（+9/−0 行）；`python -m py_compile ...` | 0 | 见 §4.3；sha256 `ed4ef9b1…` → `1f6987b6…` |
| K07 校准后隔离单跑 ×3 | 同上（HTTPX_RUN_ID=`20261222-0435-t149-k07-calib-1/2/3`） | 0 / 0 / 0 | wall 6.08 / 6.09 / 6.11s；unittest 4.149 / 4.766 / 4.243s；**3/3 PASS** |
| **最终干净全量**（校准后） | `...\run-full-suite.ps1` → `python tests\common\runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --start-dir tests/perf --run-id 20261222-0245-t149-qa-proxy-r2`（HTTPX_RUN_ID 导出） | **0** | `Ran 129 tests in 830.097s — OK`；**129 PASS / 0 FAIL / 0 SKIP / 0 ERROR**；wall 831.74s（03:44:11.19→03:58:02.94）；stderr 0 字节 |
| 结果聚合 | `python ...\qa_summarize.py` | 0 | `qa-proxy-summary.json/.txt`（129/129；58/58 TC；62/62 类） |
| 运行后快照/完整性 | `qa_snapshot.py ...\snapshot-after-tests`；`qa_manifest.py compare pre-post...`；`origin_guard.py --json-out ...\origin-guard-after.json` | 0/0/0 | 仅 3 个测试/文档文件变化（见 §1.1）；受保护 374 文件 `VERDICT=IDENTICAL`；`ORIGIN_GUARD: CLEAN` |

> 日志编码：本轮 runner stdout/stderr 为 Python 直写 UTF-8（`runner-stdout.log` / `runner-stderr.log`，后者 0 字节），不再有旧 PS 重定向的 UTF-16LE 问题。单测（诊断/校准）的 traceback 在各自 stderr 日志（`logs/k07-*.stderr.log`）。

---

## 2. 最终全量结果（校准后 run-02，`runner-results.json`）

### 2.1 总数与标签

- **Ran 129 tests in 830.097s — OK；129 PASS / 0 FAIL / 0 SKIP / 0 ERROR**；runner exit **0**；`excluded=0`、`notices=[]`。
- **58/58 TC PASS**（自有 55 + 协作 K01/K03/K07）；**62/62 测试类 PASS**；17 个测试文件；需求矩阵 61 行全部 PASS（`qa-proxy-summary.json` `tcSummary`/`requirements`）。
- 优先级：**p0 44/44**、**p1 78/78**、**p2 5/5**。
- 标签：proxy 74/74、tunnel 27/27、instance 11/11、metrics 19/19、heavy 4/4、security 5/5、boundary 6/6、resilience 11/11、perf 1/1（方法与标签可重叠）。
- TC 分组（全部 PASS，括号内为方法数）：C 9 个 TC（C06(1) C07(2) C08(1) C11(2) C12(1) C13(3) C15(1) C16(3) C17(1)）；D 14 个（D01(3) D02(2) D03(2) D04(2) D05(1) D06(2) D07(7) D08(2) D09(5) D10(1) D11(2) D12(2) D13(3) D14(2)）；E 20 个（E01(2) E02(2) E03(2) E04(3) E05(2) E06(2) E07(2) E08(2) E09(2) E10(4) E11(4) E12(1) E13(1) E14(2) E15(1) E16(3) E17(8) E18(3) E19(3) E20(2)）；G 10 个（G01(1) G02(2) G03(6) G04(1) G05(1) G06(1) G07(3) G08(1) G09(1) G10(2)）；K 4 个（K01(1) K03(4) K07(1) K08(1)）；L01(1)。

### 2.2 按文件（方法数 / PASS / FAIL / 耗时 / 覆盖 TC；来自 `qa-proxy-summary.json` files）

| 文件 | 方法 | PASS | FAIL | 耗时 (s) | 覆盖 TC |
|---|---|---|---|---|---|
| `tests/e2e/proxy/test_c_runtime_lifecycle.py` | 11 | 11 | 0 | 63.4 | C06/C07/C08/C11/C12/C15/C16 |
| `tests/e2e/proxy/test_d_cli_tls.py` | 8 | 8 | 0 | 21.7 | D01/D02/D13 |
| `tests/e2e/proxy/test_d_tunnel_auth.py` | 8 | 8 | 0 | 32.9 | C17/D03/D04/D05/D14 |
| `tests/e2e/proxy/test_d_multiplex.py` | 6 | 6 | 0 | 36.8 | D06/D07 |
| `tests/e2e/proxy/test_d_heartbeat_reconnect.py` | 12 | 12 | 0 | 79.4 | D08/D09/D10/D11/D12 |
| `tests/e2e/proxy/test_e_http_semantics.py` | 15 | 15 | 0 | 49.6 | E01–E07 |
| `tests/e2e/proxy/test_e_limits_sse.py` | 19 | 19 | 0 | 124.4 | E08–E16 |
| `tests/e2e/proxy/test_e_target_errors.py` | 13 | 13 | 0 | 79.5 | E17–E20 |
| `tests/e2e/proxy/test_e_hot_field_reconnect.py` | 7 | 7 | 0 | 32.4 | D07/E09/E17/E18（t126 新增 4 类 7 方法） |
| `tests/e2e/proxy/test_g_metrics_snapshot.py` | 3 | 3 | 0 | 15.3 | G01/G02 |
| `tests/e2e/proxy/test_g_metrics_ledger.py` | 13 | 13 | 0 | 115.3 | G03–G08 |
| `tests/e2e/proxy/test_g_metrics_reconcile.py` | 3 | 3 | 0 | 87.6 | G09/G10 |
| `tests/e2e/proxy/test_k03_protocol_probes.py` | 4 | 4 | 0 | 25.8 | K03 协作 |
| `tests/e2e/proxy/test_k07_proxy_secrets.py` | 1 | 1 | 0 | 5.2 | K07 协作（校准后，见 §4） |
| `tests/e2e/proxy/test_k_lo_boundaries.py` | 2 | 2 | 0 | 9.5 | K08/L01 |
| `tests/e2e/restart/test_c13_restart_recovery.py` | 3 | 3 | 0 | 19.2 | C13 |
| `tests/perf/test_k01_perf_baseline.py` | 1 | 1 | 0 | 32.0 | K01 协作（P2 参考） |
| **合计** | **129** | **129** | **0** | **830.0**（unittest 830.097s；wall 831.74s） | **58 TC（自有 55 + 协作 3）** |

### 2.3 覆盖重点落实（真实结果）

- **运行生命周期/端口/并发/重启**：C06 无客户端启动就绪与幂等、C07 端口冲突 409 PORT_IN_USE 原子失败、C08 在途 /hang stop 宽限内中止并释放端口且客户端恢复、C11 端口复用与 adminPort 冲突、C12 三实例隔离与跨实例令牌拒绝、C15 管理入口优先可用、C16 并发 start/stop/delete 合法终态、C17 令牌绑定、C13 三类重启（自动恢复+客户端重连 / 占用失败保留 desiredState=running+lastError / 手动 stop 不复活）全部 PASS。
- **CLI/TLS/退出码/安全运行约束**：D01 `--help/--version`/非法参数退出码/`--token` 优先级/PE CUI、D02 未信任退出码 3/`--tls-ca`/主机名不匹配/`--insecure` 告警/TLS1.2/1.3/无 mTLS、D13 trace 日志无令牌/Auth/Cookie/body 全部 PASS。
- **隧道/多客户端/多路复用/压缩**：D03 AUTH_OK 全字段/错令牌拒绝/未认证业务帧关闭、D04 客户端退出码 2/client-id 日志/重复 client-id、D05 targetPort 热 PATCH 后重连走新目标、D06 单隧道 30 并发乱序 + 普通/SSE 无错配、D07 zstd 级别 1/12/22/请求响应压缩/首事件延迟/压缩指标与 level/window（7 方法，含新增连接级负向）全部 PASS。
- **心跳/重连/断连/多客户端分发**：D08 空闲心跳/半开检测、D09 退避 1/2/4s 与 Ctrl+Break 退出码 0/退出码矩阵、D10 两客户端顺序非幂等 /count seq 连续无重复、D11 强杀客户端 ≤2s 计数归零/503/新客户端恢复、D12 三轮强杀/中继暂停恢复；全部 PASS。
- **HTTP 语义/保真/安全**：E01 HTTPS-only/明文无 HTTP 响应字节/管理封禁不影响同 IP 代理、E02 路径/查询/Host 注入不改目标、E03 方法矩阵/CONNECT/TRACE/BREW 405+Allow+目标零连接、E04 1MiB 二进制/chunked/空体/半包/requestBytes、E05 hop-by-hop 剥离与保真、E06 201/302/404/503/重复 Set-Cookie/HEAD/gzip 不透明、E07 256KiB/204/304/空 200/gzip/br/deflate 原样；全部 PASS。
- **限额/SSE/并发/大请求**：E08 8MiB 上传回显/下载 SHA 一致、E09 maxRequestBodyBytes 1024 边界（1024→OK、1025/chunked 2048→413、目标零命中）与新增热 PATCH 重连（§3）、E10 SSE 首事件/字节保真/混合大小写/长流不 504/富事件跨块 UTF-8、E11 下游断开取消/目标 RST/杀客户端/指标、E12 慢消费者 5s 有界内存+恢复、E13 50 并发混合无错配、E14 并发上限 503/SSE 占槽/隔离、E15 无客户端 503/计数、E16 派发后断连不重派/502/SSE aborted；全部 PASS。
- **目标错误/白名单/HTTPS/错误格式**：E17 不可达 502/503 透传/响应头超时（5000→300 重连后 0.25–2.0s 504）/黑洞 504 或即时 OS 502/头后 SSE 不断/头前 RST/畸形/中途断不伪装成功；E18 白名单 CIDR/注释/IPv6/热生效 ≤2s/作用域/blocked 指标=0 请求 + 新增不断连负向；E19 自签 HTTPS 默认 502→insecure 热 PATCH 同客户端重连 ≤2.2s 200/SSE/503 透传 + https→明文 1000ms 与默认 10000ms 均 502 BAD_GATEWAY；E20 六类代理错误信封（503 NO_CLIENT_CONNECTED/CONCURRENCY_LIMIT、405、413、502、504）JSON 无泄漏 + 目标自定义 500 原样 + 403 纯文本例外 + header timeout 热 PATCH 重连后 0.25–2.0s 504；全部 PASS（实测值见 §3）。
- **指标**：G01 两实例全局=实例和/单实例过滤、G02 全新快照全字段/零值/非法 UUID 422/未知 404/未认证 401/禁用最小形态/禁用期不补记/恢复、G03 六条台账、G04 分桶、G05 SSE started-completed-aborted、G06 tunnel opens/closes/frames/payload-wire/错令牌不计/level-window 热更新、G07 路径规范化/OTHER/排序/前周期沿用/overflow/storeTop/双栈 IP、G08 errors 仅故障分类/总和一致/杀客户端分类、G09 AC-111 台账 + SQLite SUM(delta) 对账 + 卫生、G10 速率/衰减/重启归零/历史保留；全部 PASS（19 方法）。
- **协议/数据面安全与秘密扫描**：K03 预认证 11 类畸形 + 认证后 10 类非法帧 + 代理口畸形 HTTP 全部 4xx/关闭且服务不崩溃；K07 校准后 trace 级别 AUTH/COOKIE/BODY/QUERY 标记经日志 API/日志文件/审计/指标/配置/数据目录/客户端输出/代理错误响应全扫 `hits=0`；K08 无速率限制/配额/熔断/重试/缓存/响应压缩/WAF 字段，30 突发全 200；L01 Upgrade/WebSocket 不升级 101；全部 PASS。

---

## 3. 与旧 RC（t114 118/121 + 3 FAIL）对照及重点回归项（真实产物值）

### 3.1 旧 RC 3 个 FAIL 方法 → R2 结果

| 旧 t114 FAIL 方法 | TC / 需求 | 旧归因 | R2 状态 / 耗时 | R2 证据 |
|---|---|---|---|---|
| `TestD14TokenRotation.test_patch_custom_token_and_combined_update_rotates_and_audits_changed_fields` | TC-D14 / R-95 | D02：PATCH `tunnelToken` 缺 `instance.token.rotate` 审计 | **PASS** / 5946.31 ms | 该次 dataDir `audit.jsonl`：`instance.token.rotate` ×2（detail `{"rotated":true}`）、`instance.update` ×2（detail `{"changedFields":["tunnelToken"],"tunnelToken":"changed"}` 与 `{"changedFields":["compressionLevel","tunnelToken"],"tunnelToken":"changed"}`）；无明文令牌（测试同时扫 logs/audit 明文+审计文本）；旧客户端退出码 2、旧令牌拒绝、新令牌 200、仅 A 受影响、B 不变。**D02 消除。** |
| `TestE19TargetHttps.test_self_signed_https_target_rejected_by_default_then_allowed_with_insecure_patch` | TC-E19 / R-84 | QA-PROXY-01：`targetTlsInsecure` 热 PATCH 对既有隧道不生效 | **PASS** / 4251.46 ms | `e19-hot-result.json`：`patchToFirst200Seconds=1.138`（≤2.2）、`dropSeconds=0.009`、`reconnectSeconds=1.029`、同一 `clientPid=30280` `clientStillRunning=true`、`state=running`、`sinceUnchanged=true`、`updateChangedFields=[["targetTlsInsecure"]]`、`rotateAuditDelta=0`；随后 HTTPS 目标 SSE 3 事件/503 透传 200/503 正常。**QA-PROXY-01 消除。** |
| `TestE19TargetHttps.test_https_scheme_pointing_to_plaintext_target_port_returns_502_without_hanging` | TC-E19 / R-84 | QA-PROXY-02：https→明文端口返回 504 而非 502 | **PASS** / 4051.26 ms | `e19-plaintext-1000ms.json`：`status=502 code=BAD_GATEWAY elapsedSeconds=1.04`（要求 0.8–4.0）、`targetPlainRequestsSeen=0`、实例 running、客户端存活。`e19-plaintext-default-10s.json`：`502 BAD_GATEWAY elapsedSeconds=10.056`（8.0–13.0）、目标 0 HTTP。**QA-PROXY-02 消除。** |

### 3.2 新增/修正的热字段、阶段边界与负向覆盖（t126；8 个新方法 + E17/E20 修正方法，全部 PASS）

| 项 | 方法（文件） | R2 结果与实测值（来自该次 run 的 artifact JSON） |
|---|---|---|
| **E19 hot**（同客户端重连 ≤2.2s 200） | `test_e_target_errors.TestE19TargetHttps`（3 方法） | PASS；`patchToFirst200Seconds=1.138`，drop 0.009s + reconnect 1.029s；同 PID、since/desiredState/token 不变、仅 `instance.update[targetTlsInsecure]`、无 rotate 审计（详见 §3.1） |
| **E19 plaintext 1000ms / 默认 10s** | 同上（`test_https_to_plaintext_default_10s_timeout_returns_502` 为 t126 新增第 8 方法） | PASS；1.04s→502 BAD_GATEWAY、10.056s→502、两次目标 0 HTTP |
| **E17 header timeout 热 PATCH 5000→300 重连后 504 0.25–2.0s（严格方法 #1）** | `test_e_target_errors.TestE17TargetErrors.test_response_header_timeout_returns_504_and_metrics` | PASS；`e17-header-timeout-hot.json`：reconnect 1.145s、drop 0.009s、`request504Seconds=0.338`；指标 delta 精确（http.requests=1、requests.failed=1、target.failures=1、errors=1、status 5xx=1、inFlight=0） |
| **E17 header timeout 热 PATCH（新增请求级方法 #2）** | `test_e_hot_field_reconnect.TestE17RequestLevelHotTimeouts.test_response_header_timeout_hot_patch_reconnects_and_uses_300ms` | PASS；`e17-hot-headertimeout.json`：reconnect 1.156s、drop 0.009s、`request504Seconds=0.361`、changedFields `targetResponseHeaderTimeoutMs`、client 同 PID |
| **E17 connect timeout 热 PATCH（新增）** | `test_e_hot_field_reconnect.TestE17RequestLevelHotTimeouts.test_connect_timeout_hot_patch_reconnects_and_new_auth_ok_advertises_value` | PASS；`e17-hot-connecttimeout.json`：reconnect 1.14s、drop 0.033s、AUTH_OK 探针 `targetConnectTimeoutMs 10000 → 300`、changedFields `targetConnectTimeoutMs` |
| **E20 六类错误信封（修正假通过）** | `test_e_target_errors.TestE20ErrorFormat.test_six_proxy_error_envelopes_are_json_without_stack_paths_or_secrets` | PASS；`e20-envelopes.json`：observed 6 codes（503 NO_CLIENT_CONNECTED 86B、503 CONCURRENCY_LIMIT 78B、405 METHOD_NOT_ALLOWED 73B、413 PAYLOAD_TOO_LARGE 78B、502 BAD_GATEWAY 78B、504 GATEWAY_TIMEOUT 73B），无 stack/路径/令牌/会话/CSRF/口令；headerTimeoutHot：reconnect 1.254s、drop 0.011s、`request504Seconds=0.329`（非旧 5s 快照） |
| **E09 maxRequestBodyBytes 热 PATCH 重连（新增）** | `test_e_hot_field_reconnect.TestE09RequestLevelMaxBody.test_max_request_body_bytes_hot_patch_reconnects_and_refreshes_tunnel_codec` | PASS；`e09-hot-maxbody.json`：raise(1024→4096) reconnect 1.054s/drop 0.011s、lower(4096→1024) reconnect 1.103s/drop 0.011s、两客户端 PID [31740,33820] 不变、target total 6；行为：1024/1025@旧限→200/413；提升后 4×3000B→200 且 SHA 正确；调小后 1025/3000→413（目标 0 接触）、1024→200；changedFields `maxRequestBodyBytes` ×2、无 rotate 审计 |
| **D07 连接级负向（新增 3 方法：仅 compressionLevel / 仅 heartbeatIntervalSeconds / no-op）** | `test_e_hot_field_reconnect.TestD07ConnectionLevelNegative` | PASS；`hot-neg-compression.json`：在途 SSE 8 事件 80 字节完整、client 同 PID 存活、changedFields `compressionLevel`、无 rotate；`hot-neg-heartbeat.json`：新连接 AUTH_OK `heartbeatIntervalSeconds=2`、旧隧道不断（monitor 1.35s、33 样本 min=1）；`hot-noop.json`：auditCount 3→3（无审计）、无重连（monitor 1.3s、35 样本 min=1） |
| **E18 内存字段负向（新增）** | `test_e_hot_field_reconnect.TestE18NonReconnectHotFields.test_name_whitelist_and_max_concurrency_patches_do_not_disconnect` | PASS；`hot-neg-inmemory.json`：changedFields `ipWhitelist`/`maxConcurrentRequests`/`name`，同 PID、立即请求 200、monitor 1.35s（33 样本 min=1），无 rotate 审计 |
| **TC-D14 双审计 + 显式 rotate（既有）** | `test_d_tunnel_auth.TestD14TokenRotation`（2 方法） | PASS；见 §3.1；显式 rotate 方法（另一方法）与 PATCH 路径均通过（`instance.token.rotate` 有 `{"rotated":true}`、无明文） |

> t126 新增 8 方法 = `test_e_hot_field_reconnect.py` 4 类 7 方法 + `test_e_target_errors.TestE19TargetHttps.test_https_to_plaintext_default_10s_timeout_returns_502`。全部 PASS。旧 RC（t114 的 121 方法）没有这些方法；旧 R1 复测 t139 未完成不做对照结论。C1 修复（`--token -Cfn9…` 空格形式）相关：qa-proxy 运行时客户端统一用 `HTTPPROXY_TUNNEL_TOKEN` env/`--token=<v>`（t114 校准 #2），D01/D02/D13/D14/C17/D09 等全部 client/令牌路径在 R2 release 上 PASS（C1 专项证据见 t147/TSE 与 QA-AUTH t148 报告）。

---

## 4. 第一轮全量 1 FAIL（TC-K07）的 triage 与 QA 自有测试校准

### 4.1 第一轮全量（run-01，校准前；原始结果已保留）

- 时间 03:25:02.20→03:38:31.74（wall 809.53s；unittest `Ran 129 tests in 807.613s — FAILED (failures=1)`），exit 1；**128 PASS / 1 FAIL / 0 SKIP / 0 ERROR**；唯一失败：
  `test_k07_proxy_secrets.TestK07ProxySecretHygiene.test_proxy_markers_do_not_leak_into_logs_audit_metrics_files_errors_or_client_output`（TC-K07/R-115，协作探针，10,261.7 ms）：
  `test_k07_proxy_secrets.py:84 snapshot_instance = self.snapshot(api, iid)` → `_proxy_support.py:1109` `per-instance metrics snapshot ... did not become available within 8s: HttpError(snapshot failed: 404 Not Found {"error":{"code":"NOT_FOUND","message":"实例指标快照不存在"}})`。
  失败发生在**读取指标快照做秘密扫描之前**，并非泄漏/断言失败。原 `runner-results.json`、`runner-stdout.log`、exit/timing、`qa-proxy-summary.*` 与失败 K07 全量产物（含 `server-data/` 原失败数据目录）已归档到 `<run>/logs/run-01-pre-k07-calibration/`（`runner-results.json` sha256 `5622c179…`，与当时 live 文件一致）。

### 4.2 根因与证据：QA setup 时序竞态（非产品回归）

- **测试侧**：`test_k07_proxy_secrets.py` 只 `patch_config({"logLevel":"trace"})`，**从未调用 `enable_fast_metrics`**，在 3 个代理请求后约 2s 即 `self.snapshot(api, iid)`；`_proxy_support.snapshot` 对 per-instance 快照的等待是 `harness.poll_until(..., timeout=8.0, interval=0.1)`。server.json 确认 `metricsIntervalSeconds=10`（默认）。全量中其它所有取 per-instance 快照的测试都先 `enable_fast_metrics(api,1)` 或先 `wait_snapshot` 等到下一周期（G05/G07）；K07 是唯一遗漏者。
- **契约/实现**：requirements L1014“快照值以最近一次汇总周期为准（默认每 10s 刷新，可配）”；api-contract L508“启动后尚未到首个周期时返回零值快照（ts=启动时刻）…；`metricsIntervalSeconds` 变更后 ≤2s 反映到 intervalSeconds 及后续 ts 步进”；config.md L119/L422（默认 10、范围 1–3600、热生效 ≤2s，并明示 PATCH `metricsIntervalSeconds:1` 可快速看到指标）；`httpx-metrics/src/service.rs` L216-217“启动时立即生成零值初始快照…首个周期 tick 在 intervalSeconds 之后”、L279-280 `next_tick = Instant::now() + interval`。**per-instance 条目由实例创建后的首个聚合 tick 创建；默认 10s 下该 tick 在服务启动后约 10.0–10.7s 才发生。** K07 的 8s 等待从启动后约 1.3–1.5s 才开始 → 截止在启动后约 9.3–9.5s，早于首 tick → 时序竞态。
- **未改测试的 4 次真实运行（首个 tick 取自该次 dataDir `metrics/metrics.db` 的 `metric_samples` min(ts)，整秒向下取整；poll 窗口为 502 access 完成后的 admin-auth 时间戳）**：

| 运行（均未改测试） | 结果 | server 启动(UTC) | 502 access | 快照 poll admin-auth 窗口 | 首个 tick（min ts / 相对启动） | metric_samples 行数 |
|---|---|---|---|---|---|---|
| run-01 全量 K07 | **FAIL** 10.262s | 19:37:27.281 | 28.943 | 28.952 → 37.374（8.422s） | 测试被杀前**无 tick**（tearDown 37.617；0 行） | 0 |
| diag-1 单跑 | **FAIL** 11.611s（wall 13.19s） | 19:40:52.354 | 54.677 | 54.690 → 03.083（8.393s） | ts 19:41:03（+10.646s，tick 在 poll 最后请求之后） | 54 |
| diag-2 单跑 | **PASS** 12.420s（wall 14.18s） | 19:42:15.599 | 17.946 | 17.966 → 27.160（9.194s） | ts 19:42:26（+10.401s，被 poll 抓到） | 54 |
| diag-3 单跑 | **FAIL** 11.491s（wall 12.15s） | 19:42:29.948 | 32.233 | 32.242 → 40.655（8.413s） | ts 19:42:40（+10.052s，poll 结束仍 404） | 54 |

  同一未改测试 **FAIL / PASS / FAIL**（加 run-01 共 1 PASS/3 FAIL）→ 时序竞态，非确定性产品故障。失败/通过只取决于测试 setup 的零点几秒差异（diag-2 的 flow 更慢、poll 延后到 9.19s 窗口内抓到 tick）。
- **排除产品异常/回归**：K07 server stdout **无 WARN/ERROR 级日志**（仅 teardown 时正常 DEBUG/INFO `reason=read error`）；同 run-01 其余 128 方法（含 G01–G10 全部 metrics、E17/E20/E19/E09/E18/D07、D14）全 PASS；R2 **server 二进制与 t147 完全同一**（`6578fa3a…`，C1 修复只重编 client）；TSE t147 全量 360 passed/381 release E2E 全过（依赖结果）。该 404 是契约规定的“首个聚合周期前 per-instance 快照不存在”，不是晚于契约。
- **结论**：第一轮全量的 1 FAIL 为 **QA 自有测试 setup 遗漏（未启用快测 metrics）导致的时序竞态**；不列产品 finding，不归为产品 flaky 缺陷。原失败证据完整保留。

### 4.3 校准（仅 QA 自有测试；+9/−0 行；无断言变更）

- 文件：`tests/e2e/proxy/test_k07_proxy_secrets.py`（唯一被本任务修改的测试）。diff：`9 insertions(+), 0 deletions(-)`，位于 `api = self.new_api(server)` 之后、`inst = self.make_instance(...)` 之前：8 行注释 + `self.enable_fast_metrics(api, 1)`。与既有校准惯例（D07/G02/G03/G05/G07/G09/E17 等所有 per-instance snapshot 测试）一致；依据 config.md：`metricsIntervalSeconds` 1–3600 合法、PATCH 热生效 ≤2s、明示 `{"metricsIntervalSeconds":1}` 可快速看到指标。
- 所有秘密扫描/泄漏断言、3 个请求、502 错误信封、dataDir 扫描、client trace 扫描、最终断言均**逐字未改**；未删用例、未 skip、未放宽任何 P0/P1。
- sha256：改前 `ed4ef9b15c2fc8e002f3c60895cbf0bb4c2cb93092cb10f3542d90b372b09416`（7,675 B）→ 改后 `1f6987b65fb6e11e201f5db32e4ae50a3544d5ac21ace420d49229f1cedd76ff`；`python -m py_compile` exit 0。
- 校准后 K07 单独 3 连跑（新 run-id）：`20261222-0435-t149-k07-calib-1/2/3` 均 **exit 0**（wall 6.08/6.09/6.11s；unittest 4.149/4.766/4.243s）；calib-1：server.json `metricsIntervalSeconds=1`、`k07-summary.json` `hits=0`（7 个 surface：logs API/audit API/metrics snapshot/config API/dataDir tree/client trace logs/proxy error response；logEntries 22、auditEntries 5）、3 条 access 正常。
- 最终全量 run-02 中 K07：PASS、5.2s；其新一轮 data dir 为 `server-data-06f87a`（harness 对已存在 dataDir 自动加后缀；同目录的 `server-data` 是 run-01 失败数据目录，保留作证据）：`server.json` `metricsIntervalSeconds=1`、`logLevel=trace`；`metric_samples` **102 行、2 个 1 秒 tick**（ts 1797883019–1797883020）；audit 5 条（auth.login.success 1、config.update 2、instance.create 1、instance.start 1）；`k07-summary.json` `hits=0`、runTag `5bfbc71104`；server stdout：`config updated changed_fields=metricsIntervalSeconds`（19:56:58.071Z）→ instance.create/start → `changed_fields=logLevel` → 3 条 access（GET /echo 200、POST /echo 200、GET /close-before-headers 502）。
- 原失败证据保留：`<run>/logs/run-01-pre-k07-calibration/`（原 runner-results/stdout/exit/timing/summary、原失败 K07 目录副本含 `server-data/`）；未改测试 3 次诊断：sibling `20261222-0410-t149-k07-diag-unmodified/`、`20261222-0415-…-2/`、`…-3/`；校准 3 次：`20261222-0435-t149-k07-calib-{1,2,3}/`；时序/DB 检查副本：`<run>/logs/k07-metrics-inspect/`、`k07-diag-db-inspect/`、`timing-inspect/`、`k07-final-db-inspect*/`。

---

## 5. 性能参考（P2 / TC-K01 / R-137，不阻断）

### 5.1 独立基线（R2，空闲机，`perf-independent/report.{json,md}` + `baseline-report-copy.md`）

命令：`python tests\perf\run_baseline.py --out tests\artifacts\20261222-0245-t149-qa-proxy-r2\perf-independent --run-id 20261222-0245-t149-qa-proxy-r2 --report tests\artifacts\20261222-0245-t149-qa-proxy-r2\perf-independent\baseline-report-copy.md`
exit **0**，wall **31.44s**（03:24:24.75→03:24:56.20 +08；report startedAt 19:24:25Z/finishedAt 19:24:52Z）；`functionalOk=True`、`referenceAllMet=True`；`processAlive={server:true, clientAlive:true, healthOk:true}`；build 指纹 = R2 二进制（server `6578fa3a…`/client `bfea9af0…`）。`tests/perf/baseline-report.md`（t114 旧旧 RC）**未被改写**。

| 场景 | 结果（独立基线，R2） | 参考目标/判定 |
|---|---|---|
| S1 50 并发 × 15s（1KiB GET；每请求新建 TLS；Python stdlib 驱动） | total=5198，success=5198，errors=0，5xx=0，成功率 100%，吞吐 **345.1 req/s**；延迟 min 22.453 / p50 **144.353** / p95 **174.257** / p99 198.636 / max 256.825 / mean 143.749 ms（durationSeconds 15.062） | 成功率 100%、无 5xx/连接错误 → **达标** |
| S2 顺序 200 × 1KiB | 200/200，errors=0，成功率 100%；min 8.341 / p50 12.734 / p95 34.505 / p99 36.653 / max 37.143 / mean 18.457 ms | 100% → **达标** |
| S3 8MiB 上传回显 `/hash` + 8MiB 下载 | 上传+回显 **0.208s**（len 8,388,608、SHA-256 `9f96c47c…` 校验一致）；下载 **0.179s**（8,388,608 字节校验一致）；合计 **0.387s** | 校验一致且 <20s → **达标** |
| S4 SSE 30 事件 × 100ms | status=200，decodedChunks 30/30，bytesExact=True，300 字节；附加延迟 min 0.227 / p50 0.317 / p95 **1.408** / p99 1.617 / max 1.617 / mean 0.404 ms | 字节一致+30 块；p95 <200ms → **达标** |
| RSS（快照 RSS） | server 起点 11,649,024 → 峰值/终点 69,341,184 B | 记录（无硬阈值；无 OOM/崩溃） |
| RSS（OS 工作集） | server 起点 15,147,008 → 峰值/终点 75,169,792 B；client 起点 8,429,568 → 峰值/终点 70,881,280 B | 记录 |

### 5.2 全量内 TC-K01（`<run>/perf/report.{json,md}`，`test_k01_perf_baseline.py` PASS 32.0s）

report startedAt 19:57:30Z / finishedAt 19:57:59Z（+08 03:57:30–03:57:59）；runId 同上；`functionalOk=True`、`referenceAllMet=True`；`processAlive` 全 true。

| 场景 | 结果（全量内 TC-K01） | 判定 |
|---|---|---|
| S1 | total=5192，success=5192，errors=0，5xx=0，**344.28 req/s**；min 22.778 / p50 144.5 / p95 172.758 / p99 188.851 / max 218.643 / mean 144.148 ms（15.081s） | 达标 |
| S2 | 200/200，errors=0；min 8.96 / p50 13.01 / p95 34.565 / p99 36.517 / max 36.996 ms | 达标 |
| S3 | 上传+回显 0.172s（SHA 一致）、下载 0.213s（校验一致）、合计 **0.386s**（8MiB×2） | 达标 |
| S4 | status=200，30/30 chunks，bytesExact=True，300 字节；min 0.227 / p50 0.325 / p95 0.442 / p99 0.453 / max 0.453 ms | 达标 |
| RSS | 快照 RSS server 11,661,312 → 峰值/终点 69,468,160 B；OS 工作集 server 15,155,200 → 峰值/终点 74,276,864 B；client 8,429,568 → 峰值/终点 70,828,032 B | 记录 |

### 5.3 历史参比（非最终 RC 结论）与说明

- t114 旧旧 RC（`c280…/7a05…`）独立基线：S1 4966/4966、329.36 rps、p50 150.153/p95 187.912；S2 p50 13.198/p95 35.156；S3 0.717s；S4 p95 0.493ms；server WS 峰值 71,753,728 B。R2 两次基线 S1 吞吐 344–345 rps、p95 172.8–174.3ms、S3 0.386–0.387s、S4 p95 0.442–1.408ms，均不差于旧旧 RC，无性能回退迹象。
- t139 旧 R1（`6578fa3a…/1dd2ce4a…`，被 QA-AUTH-C1 修复取代、未完成全量）的 `perf-independent`：S1 4553/4553、302.11 rps、p50 159.93/p95 218.302ms；S2 p50 13.172/p95 33.118ms；S3 0.393s；S4 p95 0.56ms；**仅旧 RC 历史参考，不作为本 R2 最终结果**（本轮未复用/未重写其目录）。
- 说明：数值仅本机环回、Python stdlib 驱动（每请求新建 TLS 连接、S1 50 并发×15s、共享 MockTarget）下的参考基线，不是生产吞吐承诺；P2 参考项记录不阻断（`functionalOk=True`、`referenceAllMet=True` 均成立）。独立基线在 qa-auth3 退出后、空闲机运行（03:24:24 前 0 httpx/python）；全量内 K01 处于整套件串行末尾，机器无其它测试进程。

---

## 6. 未覆盖 / 环境限制 / 边界项

1. **R-84 AC-84.2 受信任目标证书（系统信任测试 CA，条件项）**：本机未安装测试根 CA 到 Windows 系统信任库；仍以“自签 HTTPS 目标默认 502 → `targetTlsInsecure=true` 热 PATCH 同客户端 ≤2.2s 200/SSE/503 透传 + https→明文 1000ms/10s 502 BAD_GATEWAY”覆盖；系统信任 CA 的默认成功路径未单独计通过（沿用 t114 边界）。
2. **C13 优雅退出信号**：harness 子进程带 `CREATE_NEW_PROCESS_GROUP`，Windows 下无法向新进程组发送 `CTRL_C_EVENT`（产品只处理 Ctrl+C，不处理 CTRL_BREAK）；C13 场景 1/3 以强制终止后重启验证恢复/持久化/重连语义；**真实 Ctrl+C 优雅退出由 TSE t111/t147 独立验证**。
3. **R-77 慢消费者相对内存守卫**：有效背压使目标 5s 内产出 <2MiB，未触发“产出 ≥10MiB”相对分支；绝对 64MiB 门限、平台稳定/取消/恢复已验证（E12 PASS）。
4. **Docker 隔离网段场景（DOCKER-01…04）**：属 TSE/验收编排，不在 WP-QA-PROXY；本轮全部使用 Windows 本机真实 release 二进制 + 环回目标（Docker 探测 READY 仅记录在 build.json）。
5. **管理台 UI/Playwright、认证/封禁、配置/日志/审计 API**：由 QA-AUTH/TSE 负责，不在本报告范围；协作点（D14 令牌轮换审计、K07 trace 泄漏、E01 管理封禁不影响同 IP 代理、K03 数据面畸形）已在本套件通过。QA-AUTH t148 的 R2 结论（144/144 非 UI + UI 全过）见其报告 `docs/reports/qa-auth-final-r2-retest-report.md`（另一 owner 交付）。
6. **`tests/perf/baseline-report.md`**：仍为 t114 旧旧 RC 基线（未覆盖）；R2 独立基线报告在 `tests/artifacts/20261222-0245-t149-qa-proxy-r2/perf-independent/report.{json,md}` 与 `baseline-report-copy.md`。
7. **rustc 版本采样**：`build.json` 的 `rustc` 字段仍为 rustup manifest 错误（环境/工具链包装问题），仅影响环境信息，不影响 release 二进制哈希与任何测试断言。
8. **共享主机**：宿主有用户自用应用常驻；重负载期间无其它测试进程（QA-AUTH 已先完成并空闲，t149 自己串行）。数值只作趋势/回归参考。
9. **第一轮 run-01 的 TC-K07 失败**：见 §4；为 QA setup 时序竞态（非产品缺陷），已校准并保留原证据；最终结果以校准后 run-02 的 `runner-results.json` 为准（同时保留 run-01 归档）。
10. **run-02 复用同一 run-id 的说明**：run-02 覆盖了主 run-id 下 runner-results/stdout/各方法 per-test 产物；run-01 总体结果与失败 K07 产物已先归档至 `logs/run-01-pre-k07-calibration/`。K07 目录同时保留 run-01 的 `server-data/`（失败数据目录）与 run-02 的 `server-data-06f87a/`（校准后的新数据目录）。

---

## 7. 最终结论与交付卫生

- **最终结论（R2 新最终 RC，C1 修复后）**：在身份核验一致的 release 二进制（server `6578fa3a…`/10,036,736B、client `bfea9af0…`/5,807,104B、web/out `d6ca7513…`、origin clean `d64ae14…`）上，qa-proxy 自有 **129 方法 / 58 TC / 62 类全部真实执行并通过：129 PASS / 0 FAIL / 0 SKIP / 0 ERROR**（exit 0；unittest 830.097s；wall 831.74s；p0 44/44、p1 78/78、p2 5/5）。旧旧 RC（t114）3 个失败（TC-D14 D02 审计、TC-E19 QA-PROXY-01 热字段、TC-E19 QA-PROXY-02 502/TLS 阶段分类）全部消除；t126 新增的 8 方法及修正后的 E17/E20 严格窗口断言全部通过；C1 修复后所有 client 连接/令牌路径 PASS。**无产品 findings、无未解决失败、无跳过。**
- **唯一保留的观察（非产品缺陷）**：第一轮全量 128/129，TC-K07 因 QA 自有测试未启用快测 metrics 导致 per-instance 快照 8s 等待与默认 10s 首个聚合 tick 的时序竞态（未改测试 4 次 FAIL/PASS/FAIL/FAIL；有契约/实现/日志/DB 证据）；已做 +9/−0 行 QA 校准（仅 K07 的 `enable_fast_metrics(api,1)` 前置，无断言弱化），K07 单跑 3/3 PASS、干净全量 129/129 PASS；原失败证据完整保留（§4）。**若后续需要，可单独评审该 QA 测试校准。**
- **性能**：独立基线 exit 0、31.44s、functionalOk=True/referenceAllMet=True（S1 345.1 rps/p50 144.353ms/p95 174.257ms；S2 200/200；S3 8MiB 0.387s 校验一致；S4 30/30 p95 1.408ms；RSS 记录见 §5）；全量内 TC-K01 PASS（344.28 rps、S4 p95 0.442ms）。P2 参考不阻断；无异常回退（对比 t114 t139 见 §5.3）。
- **QA 写入范围**（仅 inScope）：`docs/reports/qa-proxy-final-r2-retest-report.md`（本文件，新）；`tests/artifacts/20261222-0245-t149-qa-proxy-r2/**` 与 6 个 `tests/artifacts/20261222-*t149-k07-*/` 诊断/校准目录；`tests/e2e/proxy/test_k07_proxy_secrets.py`（+9/−0 QA 校准）；`tests/e2e/proxy/README.md`、`tests/e2e/proxy/COVERAGE.md`（仅追加 R2 记录，旧记录保留）。**未改** crates/web/scripts/根 Cargo/common/fixtures/acceptance/契约/origin/release 二进制；未改旧报告（`qa-proxy-report.md` 等）与旧 artifacts（t114、t139、t147 证据）。
- **卫生核验**：受保护清单（t114 artifacts、t139 目录、3 份旧报告、`tests/perf/baseline-report.md`、README/COVERAGE/check_coverage、t147 与 t137 证据）pre vs post-tests：374 文件 / 45,362,095 B / aggregate `1164e691…`，**VERDICT=IDENTICAL**（`pre-protected-files.json`/`post-tests-protected-files.json`）。全部写入完成后最终对比（`post-protected-files.json`、`hygiene-final-protected-compare.txt`）：changed=[]、missing=[]、added=[]；仅 `tests/e2e/proxy/README.md` 与 `tests/e2e/proxy/COVERAGE.md` 变化（resized/mtime，+3,562 B，即本轮追加的 R2 记录；旧内容未改，git diff 仅新增行）；其余全部受保护文件（旧 artifacts/旧报告/旧基线与 TSE 冻结证据）不变。`snapshot-final` 对比 `snapshot-before`：changed 仅 5 个测试/文档文件 — QA-PROXY 的 `test_k07_proxy_secrets.py`/`README.md`/`COVERAGE.md` + QA-AUTH 的 `QA_AUTH_COVERAGE.md`/`logs.spec.ts`（后者已由 qa-auth3 提交 `4935a57`，非本任务写入）；missing=[] added=[]；crates/root/scripts/web_src_config/web_out 组全等；release server/client 哈希/大小/mtime 相等。`origin-guard-after`/`origin-guard-final`：`ORIGIN_GUARD: CLEAN`，HEAD `d64ae14…`，64 文件；release 哈希/mtime 未变；结束时（04:03:09）0 个本任务进程。运行期间 HEAD 因其他 owner 提交既有工作变为 `4935a575…`（非 QA-PROXY 写入；产品/脚本/web 分组与 release 哈希均未变，见 §1.1）。`git status` 最终仅：`M tests/e2e/proxy/test_k07_proxy_secrets.py`、`M tests/e2e/proxy/README.md`、`M tests/e2e/proxy/COVERAGE.md`、`?? docs/reports/qa-proxy-final-r2-retest-report.md`（diff stat：3 files changed, 17 insertions(+)，0 deletions）。

---

### 附：证据索引（`tests/artifacts/20261222-0245-t149-qa-proxy-r2/`）

- `rc-verification.json`、`rc-verification.log`、`build.json`、`build-fingerprint.log`、`logs/build-fingerprint-final.json`、`snapshot-before.{json,txt}`、`snapshot-compare-vs-t147-initial.txt`、`snapshot-after-tests.{json,txt}`、`snapshot-compare-after-tests.txt`、`logs/snapshot-compare-after-tests.raw.txt`、`snapshot-final.{json,txt}`：R2 身份/快照/前后差异。`pre-protected-files.json`、`post-tests-protected-files.json`、`post-protected-files.json`、`hygiene-final-protected-compare.txt`：受保护文件完整性。
- `origin-guard-before.{log,json}`、`origin-guard-after.{log,json}`、`origin-guard-final.{log,json}`：origin CLEAN 前后。
- `runner-results.json`（sha256 `4ae2be0fccca4c0f50b0790c4cfde0fb144eb2629ae5a2a0bd0dd464fc9f6eb4`）、`runner-stdout.log`（`31594e1b…`）、`runner-stderr.log`（0 B）、`runner-exit.txt`=`0`、`runner-timing.txt`、`logs/qa-summarize.log`、`qa-proxy-summary.json`（`7aeb7a4a…`）/`qa-proxy-summary.txt`：**最终干净全量 129/129 PASS** 的逐条结果/耗时/TC/需求/文件/标签聚合。
- `logs/run-01-pre-k07-calibration/`：第一轮 128 PASS/1 FAIL 的原始 `runner-results.json`（`5622c179…`）、stdout、exit/timing/summary，`k07-failed-artifacts/`（原失败 K07 的 server stdout、`server-data` 含 server.json/metrics DB/audit/logs、client 日志）；`logs/k07-diag-unmodified*.{stdout,stderr}.log`、`logs/k07-calib-*.{stdout,stderr}.log`：未改/校准后 K07 单跑日志。
- `perf-independent/`：独立 TC-K01 基线（`report.json`/`report.md`/`baseline-report-copy.md`/`samples-s1.csv`/`samples-s2.csv`/`samples-s4-sse-additional-latency.csv`/`logs/`/`server-data/`/`perf-console.stdout.log`/`perf-console.stderr.log`/`perf-exit.txt`/`perf-timing.txt`）。
- `perf/`：全量内 TC-K01（`report.json`/`report.md`/CSV/`logs/`/`server-data/`/`build.json`）；`logs/perf-compare.txt`：两次性能全字段摘录。
- `<test_method>/`（128 个目录）：各方法运行产物（server/client 日志、dataDir 快照、测试辅助证据 JSON：`e19-hot-result.json`、`e19-plaintext-1000ms.json`、`e19-plaintext-default-10s.json`、`e17-header-timeout-hot.json`、`e17-hot-headertimeout.json`、`e17-hot-connecttimeout.json`、`e20-envelopes.json`、`e09-hot-maxbody.json`、`hot-neg-compression.json`、`hot-neg-heartbeat.json`、`hot-neg-inmemory.json`、`hot-noop.json`、`k07-summary.json` 等）；`test_patch_custom_token_and_combined_update_rotates_and_audits_changed_fields/server-data/audit/audit.jsonl`（D14 双审计）。
- 辅助脚本（仅本任务证据用）：`qa_snapshot.py`/`qa_snapshot_compare.py`（复制自 TSE t147 同法）、`qa_rc_verify.py`、`qa_manifest.py`、`qa_summarize.py`、`qa_build_fingerprint.py`、`run-full-suite.ps1`；`pre-protected-files.json`、`post-tests-protected-files.json`、`old-qa-*` 不适用于本轮（旧目录同法保护）。
- sibling 诊断/校准 run 目录（均在 `tests/artifacts/` 下，新）：`20261222-0410-t149-k07-diag-unmodified/`、`20261222-0415-t149-k07-diag-unmodified-2/`、`20261222-0415-t149-k07-diag-unmodified-3/`（未改测试 3 次隔离单跑）；`20261222-0435-t149-k07-calib-1/`、`-2/`、`-3/`（校准后 3 次 K07 单跑）。
- 复核命令：`python tests\e2e\proxy\check_coverage.py`；`python tests\artifacts\20261222-0245-t149-qa-proxy-r2\qa_summarize.py`；`python tests\acceptance\origin_guard.py`；`python tests\acceptance\summarize.py --run-id 20261222-0245-t149-qa-proxy-r2`（已运行 exit 0 → `<run>/report.json` 161,079 B、`<run>/report.md` 32,072 B、`logs/summarize.log`；仅为该工具对本 run 的聚合视图——本 run 只执行 qa-proxy 套件，其它组 R 显示 NOT RUN，不代表其结论；QA-PROXY 的 129 方法/58 TC 口径以 `qa-proxy-summary.json` 与 `runner-results.json` 为准）。