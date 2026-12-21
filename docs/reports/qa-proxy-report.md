# WP-QA-PROXY 最终 RC 真实 E2E 执行报告（数据面 / 隧道 / 多客户端 / 断连重连 / 指标 / 性能）

| 项目 | 内容 |
|---|---|
| 任务 | t114 · WP-QA-PROXY（先行测试资产 t14 的最终 RC 真实执行/校准/取证） |
| owner | qa-proxy |
| 执行日期 | 2026-12-21（Asia/Shanghai, UTC+8） |
| 最终 run-id | `20261221-1819-t114-qa-proxy` |
| 证据目录 | `new/tests/artifacts/20261221-1819-t114-qa-proxy/`（61 文件 / 4,747,582 B） |
| 被测快照 | WP-11 最终 RC（server `c280bff6…`、client `7a05a699…`，与 t111/t112 冻结副本逐字节一致） |
| 结论 | **不宣称全部通过**：121 方法真实执行 → **118 PASS / 3 FAIL / 0 SKIP / 0 ERROR**；58 TC → **56 PASS / 2 FAIL**（TC-D14/R-95、TC-E19/R-84）；**全部 P0（44/44 方法）通过**。3 个失败对应 2 个产品缺陷（其中 R-95 审计缺失与 QA-AUTH 已确认的 D02 同根因）+ 1 个 R-84 分类/契约待裁定项；其余 56 TC/118 方法通过。 |

> 本报告是 QA 执行结论，不替代 SE/TSE/PM 三签门禁；缺陷由 PM 决定修复任务（t119 已建）及新 RC 复测安排。

---

## 1. 最终 RC 身份、隔离与环境

### 1.1 二进制与静态产物（`rc-verification.json`、`build.json`）

| 对象 | 期望（冻结 RC） | 实测 | 判定 |
|---|---|---|---|
| `target/release/httpx-server.exe` | 9,878,528 B / SHA-256 `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa` | 9,878,528 B / 同左 | ✅ 一致 |
| `target/release/httpx-client.exe` | 5,801,984 B / SHA-256 `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b` | 5,801,984 B / 同左 | ✅ 一致 |
| `web/out` | 65 files / 1,087,962 B；t111 报告 aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` | 65 files / 1,087,962 B；与 t112 固定副本 `tests/artifacts/final-20261221-1648-t112/java-diff/web-out` 逐文件 SHA-256 比较 **diff=0**（65/65 相同） | ✅ 一致（内容级） |

说明：`harness.directory_manifest('web/out')` 采用仓内通用清单算法得到 `a048d7a6…`，与 t111 报告中 TSE 的 `sha256␠␠size␠␠relpath` 归并公式不是同一算法；因此以“与 t112 固定副本逐文件 diff=0 + 文件数/总字节一致”作为 strongest 证据，并引用 t111 报告的 aggregate 值。

### 1.2 环境与隔离

- 主机/OS：Windows 11（10.0.26200，AMD64），逻辑 CPU 8；Python 3.13.15（`C:\Users\44380\AppData\Local\Programs\Python\Python313\python.exe`）；Node v24.13.0。
- 测试栈：真实 release `httpx-server.exe` + `httpx-client.exe`；目标为共享 `tests/fixtures/mock_target.py` 与套件内 `RawScriptServer`；中继为 `tests/fixtures/tcp_relay.py`；HPX3 探针为 `tests/common/probes.py`；测试资产为 `tests/e2e/proxy/**`、`tests/e2e/restart/**`、`tests/perf/**`（t14 交付 + 本任务仅按最终契约校准 QA 自有测试，见 §5）。
- 隔离：每个测试方法独立 `dataDir`、动态租约端口（admin 127.0.0.1/通配与实例端口）、独立 MockTarget/脚本化源与客户端进程；`HarnessCase.tearDown` 强制清理。证据产物路径 `tests/artifacts/20261221-1819-t114-qa-proxy/<test_method>/`（通过用例在清理前保留日志/dataDir 快照，runner 结束后可见）；未写 `tests/common/**`、`tests/fixtures/**`、`tests/acceptance/**`、生产代码或 `origin/`。
- 进程清理：最终 run 目录相关 `httpx-server.exe`/`httpx-client.exe`/python 残留 **0**（按命令行包含最终 run-id 过滤 `Win32_Process`）。环境中另有 qa-auth 的旧进程/artifacts（非本任务启动，未触碰）。
- 大目录：本轮无额外临时大目录；全部证据在 `tests/artifacts/<run-id>/` 内（4.75 MB）。
- 共享机背景：执行期间 QA-AUTH 等其他 agent 也有测试进程运行（非本任务可控），可能对时间敏感参考数值有轻微影响；功能判据使用契约容差/轮询。
- `origin` 只读核验：执行前/后 `origin_guard.py` 均 `ORIGIN_GUARD: CLEAN`（manifest 64 文件）；`git -C origin status --porcelain` 0 行；HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`（前后一致）。证据：`origin-guard-before.json/.log`、`origin-guard-after.json/.log`。
- 构建指纹：`build.json`（capturedAt 2026-12-21T10:22:20Z，server/client 哈希同 RC；cargo 1.100.1；git 2.55.0；注：`rustc --version` 在 harness 采样时返回 rustup toolchain manifest 错误，仅影响环境信息字段，不影响测试二进制身份）。

### 1.3 执行时间与命令（均在 `D:\proxy\new`、PowerShell 下）

| 步骤 | 命令 | 退出码 | 结果/耗时 |
|---|---|---|---|
| 性能基线（独立） | `python tests\perf\run_baseline.py --out tests\artifacts\20261221-1819-t114-qa-proxy\perf --run-id 20261221-1819-t114-qa-proxy --report tests\perf\baseline-report.md` | **0** | functionalOk=True，referenceAllMet=True；18:19:05Z–18:19:45Z（40s）；报告 `perf/report.{json,md}`、`tests/perf/baseline-report.md`、CSV |
| 全量套件 | `python tests\common\runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --start-dir tests/perf --run-id 20261221-1819-t114-qa-proxy` | **1**（因 3 个已知失败） | **Ran 121 tests in 952.048s — FAILED (failures=3)**；118 PASS / 3 FAIL / 0 SKIP / 0 ERROR；excluded=0；notices=[] |
| 结果聚合（取证） | `python tests\acceptance\summarize.py --run-id 20261221-1819-t114-qa-proxy` | 0 | 仅为本 run 证据；`report.json/report.md`（其他组 TC 未在本 run 中执行，显示 NOT RUN，不代表其结论）；本报告数据以 `qa-proxy-summary.json` 的 121 方法 / 58 TC 为准 |
| 覆盖映射自检 | `python tests\e2e\proxy\check_coverage.py` | 0 | owned TCs=55 (61 rows) classes=58 methods=121，missing=0 errors=0 / COVERAGE: OK（映射见 `tests/e2e/proxy/COVERAGE.md`） |
| origin 前后 | `python tests\acceptance\origin_guard.py --json-out …` | 0 / 0 | CLEAN → CLEAN |

runner 结果文件：`runner-results.json`（结构化 121 记录）、`runner-console.log`（PowerShell 重定向为 UTF-16LE，可直接 `Get-Content` 阅读）、`qa-proxy-summary.json`（按 TC/R 聚合）、`runner-exit.txt`=`1`。失败测试的完整 traceback 保留在 `runner-results.json` 与 `runner-console.log`。执行窗口：2026-12-21 18:21:28 → 18:37:20（UTC+8，epoch 1797848487.8→1797849439.9）。

---

## 2. 结果总览

### 2.1 按标签 / 优先级

| 维度 | PASS | FAIL | SKIP/ERROR | 说明 |
|---|---|---|---|---|
| **全部方法** | **118** | **3** | **0 / 0** | 121/121 实际执行，无跳过、无环境性 skip |
| `p0`（P0 方法） | 44 | 0 | 0 | **全部 P0 通过**（含 C06/C08/C12、D01/D05/D06/D11/D12、E01-E04/E06/E07/E10/E15/E16/G01/G02/G03/G09 等） |
| `p1` | 67 | 3 | 0 | 3 个失败均在 P1：TC-D14 / TC-E19 |
| `p2` | 5 | 0 | 0 | E20、G10、K01 等 |
| `heavy`（8MiB/慢消费者/并发50） | 4 | 0 | 0 | E08/E12/E13 真实通过，无超时/死锁/崩溃 |
| `metrics` | 19 | 0 | 0 | 含 G09 AC-111 快照+SQLite 对账 |
| `security` / `boundary` | 5 / 6 | 0 | 0 | K03/K07/K08/L01/E20 等 |

### 2.2 按文件（耗时与通过/失败）

| 文件 | 方法数 | PASS | FAIL | 耗时 (s) | 覆盖 TC |
|---|---|---|---|---|---|
| `tests/e2e/proxy/test_c_runtime_lifecycle.py` | 11 | 11 | 0 | 91.0 | C06/C07/C08/C11/C12/C15/C16 |
| `tests/e2e/proxy/test_d_cli_tls.py` | 8 | 8 | 0 | 26.6 | D01/D02/D13 |
| `tests/e2e/proxy/test_d_tunnel_auth.py` | 8 | 7 | **1** | 52.6 | C17/D03/D04/D05/D14 |
| `tests/e2e/proxy/test_d_multiplex.py` | 6 | 6 | 0 | 48.4 | D06/D07 |
| `tests/e2e/proxy/test_d_heartbeat_reconnect.py` | 12 | 12 | 0 | 81.7 | D08/D09/D10/D11/D12 |
| `tests/e2e/proxy/test_e_http_semantics.py` | 15 | 15 | 0 | 66.9 | E01–E07 |
| `tests/e2e/proxy/test_e_limits_sse.py` | 19 | 19 | 0 | 151.0 | E08–E16 |
| `tests/e2e/proxy/test_e_target_errors.py` | 12 | 10 | **2** | 81.5 | E17–E20（E19 两方法失败） |
| `tests/e2e/proxy/test_g_metrics_snapshot.py` | 3 | 3 | 0 | 15.4 | G01/G02 |
| `tests/e2e/proxy/test_g_metrics_ledger.py` | 13 | 13 | 0 | 127.9 | G03–G08 |
| `tests/e2e/proxy/test_g_metrics_reconcile.py` | 3 | 3 | 0 | 88.2 | G09/G10 |
| `tests/e2e/proxy/test_k03_protocol_probes.py` | 4 | 4 | 0 | 39.5 | K03 协作 |
| `tests/e2e/proxy/test_k07_proxy_secrets.py` | 1 | 1 | 0 | 12.5 | K07 协作 |
| `tests/e2e/proxy/test_k_lo_boundaries.py` | 2 | 2 | 0 | 10.0 | K08/L01 |
| `tests/e2e/restart/test_c13_restart_recovery.py` | 3 | 3 | 0 | 22.9 | C13 |
| `tests/perf/test_k01_perf_baseline.py` | 1 | 1 | 0 | 33.6 | K01 协作（P2 参考） |
| **合计** | **121** | **118** | **3** | **952.1**（含进程启动/清理） | 58 TC（自有 55 + 协作 3） |

### 2.3 覆盖重点落实（真实结果）

- **运行生命周期/端口/并发/重启**：C06 无客户端启动就绪与幂等、C07 tunnelPort/proxyPort/双占用 409 `PORT_IN_USE`+失败审计+无残留监听、C08 在途 `/hang` stop ≤4s+端口立即释放+客户端自动恢复、C11 端口复用与 adminPort 冲突、C12 三实例隔离与跨实例令牌拒绝、C15 端口被占恢复失败时管理入口 ≤10s 可用且无客户端时配置/指标/日志/审计/启停可用、C16 10 并发 start/12 轮交替 start-stop/并发 DELETE+stop 合法终态、C13 三类重启场景（自动恢复+同客户端自动重连、占用失败保留 desiredState=running+lastError、手动 stop 不复活）全部通过。
- **CLI/TLS/退出码/安全运行约束**：D01 `--help/--version`、缺参/未知参数/非法端口/非法 log-level 退出码 4 且快速退出、仅 `HTTPPROXY_TUNNEL_TOKEN` 可认证、`--token` 优先、PE CUI 子系统；D02 未信任退出码 3、`--tls-ca` 匹配 localhost 成功、主机名不匹配退出 3、`--insecure` 首屏告警（结构性 `insecure=false` 不误判）、TLS1.2/1.3、无 mTLS；D13 trace/debug 日志无令牌/Auth/Cookie/body、无监听端口、慢请求不阻塞+心跳持续；均通过。
- **隧道/多客户端/多路复用/压缩**：C17/D03/D04/D05 通过（AUTH_OK 全字段、错/空/他实例令牌拒绝且不计在线、未认证业务帧关闭、退出码 2、client-id 日志、重复 client-id、目标仅服务端、`targetPort` PATCH 后同客户端重连走新目标、无 target/schema 参数）；D06 单隧道 30 并发乱序（总耗时远小于串行 9.3s）+10 普通+2 SSE 无错配无重发；D07 zstd 级别 1/12/22、请求/响应 1MiB 可压缩体 SHA 一致、AUTH_OK 新连接协商、既有连接保持、在途 SSE 在压缩级别热 PATCH 下 80 字节完整、首事件附加延迟 ≤1s、压缩后字节/负载指标与 level/window（12→512KB、22→4MB、15→1MB）全部通过。
- **心跳/重连/断连/多客户端分发**：D08 空闲 5s 心跳不掉线、半开暂停链路 3 轮均 ≤2×1s+容差（实测记录在 artifacts `d08-half-open-timings.json`）；D09 断连退避序列 `1,2,4s`（真实日志 `delay_secs` + 下次连接时间戳）、实例停止时持续重试不退出、启动后自动认证成功；Ctrl+Break 客户端退出码 0 ≤2s（在线/退避期间）与退出码矩阵 2/3/4、debug 日志逐行 UTC+级别；D10 两客户端 20 次顺序非幂等 `/count` seq 1..20、双中继字节均衡、杀 B 后 21..25 无缝、重连后 20 并发 seq 26..45 无重复（总命中 45）；D11 强杀客户端 ≤2s 计数降 0、实例 since 不变/running、立即 503 ≤2s、离线 ≥10s 期间管理 API 健康/端口监听/新客户端接入恢复；D12 三轮“新客户端→200→强杀→503→新客户端恢复”与旧客户端经中继暂停被移除后不重启进程自动恢复；均通过。
- **HTTP 语义/保真/安全**：E01 HTTPS-only/无 Cookie/明文仅 TLS alert 无 HTTP 字节/TLS 版本/管理登录封禁不影响同一 IP 代理流量；E02 `%2F/%2f`、`//`、`..`、空 query、重复 query、绝对 URI、Host/X-Forwarded-Host 注入不改目标且不新增转发头、无多目标字段；E03 七方法矩阵+HEAD 保 Content-Length、CONNECT/TRACE/BREW 405+Allow+目标零连接；E04 1MiB 纯二进制的 bodyLen/SHA/Content-Length、chunked 多块解码、空体 0 字节、半包不提前转发（目标在完整体到达前 0 命中）、`http.requestBytes`；E05 hop-by-hop/Connection 列名/伪头剥离与多值/Auth/Cookie 保真；E06 201/302 不跟随/404/503 自定义体/重复 Set-Cookie/hop-by-hop 响应头/HEAD/gzip 不透明与不注入 Accept-Encoding；E07 256KiB 二进制、204/304/空 200、gzip/br/deflate 原始字节；全部通过。
- **限额/SSE/并发/大请求**：E08 8MiB 上传+回显与下载 SHA 一致、前后小请求 200、RSS 采样记录、无崩溃；E09 maxRequestBodyBytes=1024 边界（1024 通过/1025+chunked 2048 均 413 JSON）、目标零命中、恢复与计数正确；E10 SSE 首事件 ≤1s、3×10B 完整、混合大小写 CT 流式、JSON 非流式带 Content-Length、header timeout=200ms 下 4s 长流不 504、富事件 fields/comments/多行 data/UTF-8 跨 HTTP chunk 逐字节一致；E11 下游断开取消上游 ≤2.5s+aborted 指标、目标 RST 下游异常终止不 completed、客户端被杀 SSE 下游终止+aborted/新客户端恢复、正常 SSE events/bytes/streams 台账；E12 慢消费者 5s 期间 3 个普通 /ok 均成功、OS 工作集峰值增长 44.6MiB（≤64MiB 门限，平台稳定不随 5s 线性增长）、关闭下游后 aborted+槽位释放+新 SSE 正常；E13 50 并发混合（30 hash 1KiB–256KiB +10 slow +10 SSE×5）无错配/无失败、target 命中 50、SSE 各自事件 0..4、吞吐/耗时记录；E14 maxConcurrentRequests=2 第 3 请求 ≤1s 503、目标仅 2 次 /slow、A 触顶不影响 B、SSE 长流占槽至结束释放；E15 无客户端 GET/POST ≤2s 503、目标零接触、计数/状态类/方法/路径/IPS 精确、客户端接入后 200 且旧 503 不补发；E16 派发后强杀被分配客户端：/hang 下游 502、目标仅 1 次、不重派且存活客户端无重试、并发槽释放；`/sse/infinite` 流异常终止+aborted；另一客户端在途 `/slow` 仍 200、被杀方 502；全部通过。
- **目标错误/白名单/HTTPS/错误格式**：E17 不可达 502+target 失败分类、目标 503 自定义体透传计入 completed 不计失败、header timeout 300ms→504 约 0.3–3s、header 超时后 SSE 不断、黑洞连接 502/504（实际记录）、`/close-before-headers`/`/malformed` 502、`/close-mid-body` 不伪装完整成功；E18 CIDR/注释/空项规范化、IPv4/IPv6 来源白名单、热 PATCH ≤2s、作用域（管理/隧道不受影响）、blocked 只计 `http.blocked` 不计 http.requests/methods/statusClasses/target/ips.requests/path；E20 六类代理错误信封 + 无内部/秘密泄漏 + 目标自定义 500 JSON/text 原样 + 403 纯文本例外；全部通过。E19 见 §3 缺陷。
- **指标**：G01 两实例全局=实例和/单实例过滤/字段完整；G02 全新快照全字段/类型/零值、非法 UUID 422、未知实例 404、未认证 401、禁用快照最小形态、禁用期请求不补记、启用后恢复计数；G03 六条台账（成功 GET /a、POST /b 50B、SSE 3×10B、白名单 blocked、无客户端 503、正常 SSE 帧计数）；G04 延迟/大小/SSE 时长分桶（2048B→10KB、5B→1KB、SSE 不增 latency.server/size.response）；G05 正常/在途/中断 SSE started-completed-aborted 关系、aborted 至多一次、sseSeries≤60；G06 tunnel.opens/closes/active、frames by-type（REQUEST/RESPONSE/SSE_HEAD/SSE_CHUNK/SSE_END/TARGET_RESULT/WINDOW_UPDATE/HEARTBEAT）、payload vs wire bytes、错令牌不计 opens、level/window 热更新；G07 路径数字段→`#`、方法 BREW→OTHER、排序、安静周期 previous flags+沿用、maxPaths=1 overflow 行置末、storeTopPaths=1、双栈 127.0.0.1/::1 maxIps=1 overflow；G08 errors 仅故障分类、405 不计、不可达 target 分类、强杀客户端 errors 增加且等于分类之和；G09 AC-111 单周期台账 + SQLite SUM(delta) 逐项对账 + 卫生（无 kind=total/零值样本）；G10 约 5req/s 速率、序列≤60、静默 3 周期衰减、重启后 totals/rates/buckets 归零而 trends/SQLite 历史保留；全部通过。
- **协议/数据面安全与秘密扫描**：K03 预认证 11 类畸形（随机字节/错魔数/错版本/错 authMethod/保留 flags/非零 streamId/超大 length 0xFFFFFFFF ×2/业务帧当首帧/旧 HPX2+填充/空 hello）全部被拒/关闭、`connectedClients` 不增、真实客户端仍在；未完整 hello 与静默连接在约 10s（8–12.2s 窗口）关闭；认证后 10 类非法帧（未知 type、ABORT 保留 flags、HEARTBEAT 非零 stream、零长 SSE_CHUNK、TARGET_RESULT 39B、WINDOW_UPDATE 3B、ABORT 260B、RESPONSE 首帧 length 500000 超限、REQUEST 长度炸弹 0xFFFFFFF0、RESPONSE 保留 flags）各只关闭该隧道、真实客户端保持 1、服务存活；代理口畸形 HTTP（GARBAGE/短行/NUL 目标/40KiB 超长请求行>32KiB 实现上限/70KiB 单头/200 个头）均 4xx（400/431）或发送期直接关闭，无 5xx 堆栈、目标零命中、随后正常请求 200；K07 在 server `logLevel=trace` + client `--log-level trace` 下经代理发送 AUTH/COOKIE/BODY/QUERY 标记与 502 错误，日志 API/日志文件/审计/指标/配置/数据目录（SQLite/WAL/日志/配置）均无标记/口令/会话/CSRF，隧道令牌仅出现在允许的 `instances.json`，客户端 trace 输出/错误响应也无泄漏；均通过。
- **边界**：K08 配置恰为 15 可写字段+4 只读，无速率/配额/熔断/重试/缓存/响应压缩/WAF 字段（未知字段 422），30 次突发全 200、`/count` 不被缓存、失败不自动重试且无熔断、plain 响应不被压缩/加 Content-Encoding、WAF 样式 query 原样；L01 Upgrade/WebSocket 请求得到普通 HTTP 200（非 101、无 Sec-WebSocket-Accept、目标头无 upgrade/connection），随后普通请求正常；均通过。

---

## 3. 失败与缺陷清单

> 本轮 3 个失败全部是**产品行为与冻结契约不一致**，不是测试环境/超时/驱动噪声；已保留测试原断言（未删除用例、未放宽 P0），另有 1 项共享缺陷引用既有 D02。QA 未修改生产代码。

### 3.1 【引用 D02，已有修复任务 t119】PATCH `tunnelToken` 缺 `instance.token.rotate` 审计事件

| 项 | 内容 |
|---|---|
| ID | **D02**（QA-AUTH 先报，pm 已建后端修复 **t119**；qa-proxy 独立复现，同根因，不重复建单） |
| 严重度 | 中高（P1 / R-95） |
| 契约依据 | R-95 需求段“令牌被修改或轮换后…写审计 `instance.token.rotate`（detail 仅记 rotated 或掩码指纹，不含完整新旧令牌）”；AC-95.3 “审计 `instance.token.rotate` 存在且无令牌明文”；api-contract §4.10 `instance.token.rotate` 触发列“令牌轮换（或 PATCH 改令牌）”。 |
| 现象 | `PATCH /api/instances/{id}` 仅改 `tunnelToken`（或同时改其它热字段）后：审计只出现一条 `instance.update`（`detail.changedFields` 含 `tunnelToken`/`compressionLevel`，`tunnelToken:"***"`），**没有任何 `instance.token.rotate` 事件**。`POST /api/instances/{id}/token/rotate` 路径正常写 `instance.token.rotate`（detail `{"rotated":true}`）。令牌轮换本身生效（旧客户端退出码 2、旧令牌被拒、新令牌可用、无令牌明文）均通过；仅审计事件缺失。 |
| 复现 | 单测方法：`python -m unittest tests.e2e.proxy.test_d_tunnel_auth.TestD14TokenRotation.test_patch_custom_token_and_combined_update_rotates_and_audits_changed_fields -v`（从 `tests/e2e/proxy` 运行 `python test_d_tunnel_auth.py TestD14TokenRotation...`）；或证据脚本：`python tests\artifacts\20261221-1819-t114-qa-proxy\evidence\d02-patch-token-audit\probe.py`。 |
| 证据 | `tests/artifacts/20261221-1819-t114-qa-proxy/evidence/d02-patch-token-audit/evidence.log`：PATCH 前后 actions=`[instance.start, instance.create, auth.login.success]` → `[instance.update, instance.start, …]`，`instanceTokenRotateEventsForInstance: []`，`tokenPlaintextInAudit: false`。最终 runner-results 中 `TC-D14` 方法失败 traceback 位于 `tests/artifacts/.../runner-console.log` 与 `runner-results.json`。 |
| 影响 | R-95 AC-95.3 不满足（审计不可观测 PATCH 令牌变更）；令牌轮换安全语义/旧客户端退出/新令牌可用/脱敏不受影响。修复后仅需定向复测 TC-D14（2 方法）并更新审计检查。 |

### 3.2 【新发现，建议缺陷号 QA-PROXY-01】`targetTlsInsecure` 热 PATCH 对既有隧道不生效（仅新客户端连接生效）

| 项 | 内容 |
|---|---|
| ID | **QA-PROXY-01（建议）** — 新产品缺陷，待 PM 编号/建修复任务 |
| 严重度 | 高/中高（P1 / R-84 AC-84.1；请求级热字段失效） |
| 契约依据 | R-84：“`targetTlsInsecure=true` 时跳过证书链/主机名校验…并对新请求 ≤2s 热生效”；AC-84.1：“自签 HTTPS 目标：默认配置下请求 → 502；PATCH `targetTlsInsecure=true` → ≤2s 后同请求 400…200 且内容正确；SSE 正常”；test-plan v1.1 热字段表明确把 `targetTlsInsecure` 归为**请求级（新请求 ≤2s 生效）**，仅 `compressionLevel/heartbeatIntervalSeconds` 为连接级。 |
| 现象 | 实例 `targetScheme=https` 指向自签 HTTPS MockTarget，默认 `targetTlsInsecure=false` 请求 502 `BAD_GATEWAY`（正确）；PATCH `{"targetTlsInsecure": true}` 返回 200 且实例视图为 true、server 日志记录 `instance proxy hot configuration updated`，但**同一在线客户端后续 2.2s 内 13 次请求全部仍为 502**；AUTH_OK 只在连接建立时下发 `targetTlsInsecure`，该既有客户端缓存的 `false` 不更新。断开旧客户端并用新客户端连接后，AUTH_OK `targetTlsInsecure=true`，同一请求立即 200，SSE/503 透传正常。 |
| 复现 | `python -m unittest tests.e2e.proxy.test_e_target_errors.TestE19TargetHttps.test_self_signed_https_target_rejected_by_default_then_allowed_with_insecure_patch -v`；证据脚本 `python tests\artifacts\20261221-1819-t114-qa-proxy\evidence\e19-target-tls-insecure-hot\probe.py`。 |
| 证据 | `evidence/e19-target-tls-insecure-hot/evidence.log`：`patchedTargetTlsInsecure: true`；`sameClientAfterPatchEveryAttempt` 0.04s…2.13s 全 `502 BAD_GATEWAY`；`freshClientAfterPatch: 200 0123456789`；`authOkNegotiatedTargetTlsInsecure: true`；server 日志有 hot updated 与多次 502 access 日志；最终 runner-results 中 `TC-E19` 第一方法失败 traceback。 |
| 影响 | AC-84.1“同请求 ≤2s 200”不满足；运维对自签目标热切换 insecure 后必须断开所有客户端（或重启）才生效，与声明的新请求级热生效语义不符。修复方向（供 SE/后端参考）：将 `targetTlsInsecure` 从 AUTH_OK 连接级快照改为服务端随 REQUEST 下发/客户端每次请求读取或热推送更新，使既有连接的新请求立即采用；或由 SE 出 CR 明确其为连接级（但当前 test-plan/requirements 明确请求级，需先改契约再改测试）。 |

### 3.3 【新发现/待 SE 裁定，建议缺陷号 QA-PROXY-02】`targetScheme=https` 指向明文 HTTP 端口返回 504 `GATEWAY_TIMEOUT` 而非 AC-84.3 的 502 `BAD_GATEWAY`

| 项 | 内容 |
|---|---|
| ID | **QA-PROXY-02（建议，待 SE 裁定是缺陷还是契约澄清）** |
| 严重度 | 中（P1 / R-84 AC-84.3 期望码不一致；不挂起，无数据损坏） |
| 契约依据 | AC-84.3：“`targetScheme="https"` 且目标实际为明文 HTTP 端口 → 502 `BAD_GATEWAY`（不挂起）”；对比 protocol §10 / architecture §9.5：目标连接/握手/响应头超时 → `TARGET_CONNECT_TIMEOUT`/`TARGET_RESPONSE_TIMEOUT` → 504 `GATEWAY_TIMEOUT`。 |
| 现象 | 目标为明文 MockTarget 端口（其原始 handler 等待 `\r\n\r\n`，对 TLS ClientHello 不响应）：默认 `targetConnectTimeoutMs=10000` 时请求 10.03s 后返回 **504 `GATEWAY_TIMEOUT`**（`连接目标服务超时`）；将实例 `targetConnectTimeoutMs=1000` 时 1.05s 后返回同样 504。失败并未无限挂起，目标明文 handler 收到 0 个 HTTP 请求（`targetPlainRequestsSeen: 0`），实例/客户端后续健康；但**状态码与 AC-84.3 要求的 502 `BAD_GATEWAY` 不一致**。若明文服务端主动回写非 TLS 字节/关闭，则会走 TLS 握手失败→502（本场景未触发）。 |
| 复现 | `python -m unittest tests.e2e.proxy.test_e_target_errors.TestE19TargetHttps.test_https_scheme_pointing_to_plaintext_target_port_returns_502_without_hanging -v`；证据脚本 `python tests\artifacts\20261221-1819-t114-qa-proxy\evidence\e19-https-to-plaintext\probe.py`。 |
| 证据 | `evidence/e19-https-to-plaintext/evidence.log`：`default_10000ms`→status 504/code GATEWAY_TIMEOUT/elapsed 10.03s；`configured_1000ms`→504/1.05s；`targetPlainRequestsSeen:0`。 |
| 影响/处理建议 | 若按 AC-84.3 原文，应把“目标明文端口导致 TLS 握手超时/失败”统一映射为 502 `BAD_GATEWAY`（并在 ≤`targetConnectTimeoutMs` 内返回），或至少对握手阶段错误使用 `TARGET_TLS_ERROR` 而非 `TARGET_CONNECT_TIMEOUT`；若 SE 认为“握手无响应超时归 504”更合理，则需出 CR 更新 AC-84.3/test-plan，QA 再按新契约校准本断言。当前保留原断言并记为失败，待裁定。 |

### 3.4 失败方法清单（最终 run）

| 测试方法 | TC | 需求 | 结果 | 归因 |
|---|---|---|---|---|
| `TestD14TokenRotation.test_patch_custom_token_and_combined_update_rotates_and_audits_changed_fields` | TC-D14 | R-95 | FAIL | D02（共享；t119 修复） |
| `TestE19TargetHttps.test_self_signed_https_target_rejected_by_default_then_allowed_with_insecure_patch` | TC-E19 | R-84 | FAIL | QA-PROXY-01（新缺陷） |
| `TestE19TargetHttps.test_https_scheme_pointing_to_plaintext_target_port_returns_502_without_hanging` | TC-E19 | R-84 | FAIL | QA-PROXY-02（新缺陷/待裁定） |

无其他失败；无 skip/error；无 flaky 重跑差异（最终全量一次通过除上述 3 项外全部成功）。

---

## 4. 性能参考结论（P2 / TC-K01 / R-137，不阻断）

报告：`tests/artifacts/20261221-1819-t114-qa-proxy/perf/report.{json,md}`（独立基线，run-id `20261221-1819-t114-qa-proxy`，UTC 10:19:05–10:19:45），副本 `tests/perf/baseline-report.md`；全量套件内 `TC-K01`（`test_k01_perf_baseline.py`）同样 **PASS**（其自动 run-id `20261221-182125-4f0a/perf` 证据已复制到 `tests/artifacts/<run>/perf-k01/`，数值略低：S1 312.31 rps / p50 156.015ms / p95 208.608ms，S2 p50 13.321ms/p95 33.46ms，S3 0.431s，S4 p95 0.491ms；功能与参考项同样全部达标）。CSV 原始样本：`perf/samples-s1.csv`、`samples-s2.csv`、`samples-s4-sse-additional-latency.csv`。

| 场景 | 结果（独立基线） | 参考目标/判定 |
|---|---|---|
| S1 50 并发 × 15s（1KiB GET，每请求新 TLS 连接，Python stdlib 驱动） | total=4966，success=4966，errors=0，5xx=0，成功率 100%，吞吐 **329.36 req/s**；延迟 min 22.717 / p50 150.153 / p95 187.912 / p99 207.970 / max 246.359 ms | 成功率 100% 无 5xx/连接错误 → **达标** |
| S2 顺序 200 × 1KiB | 200/200，errors=0，成功率 100%；p50 13.198 / p95 35.156 / p99 37.102 / max 64.608 ms | 100% → **达标** |
| S3 8MiB 上传回显 `/hash` + 8MiB 下载 | 上传+回显 **0.523s**（len 8,388,608 / SHA-256 校验一致），下载 **0.194s**（8,388,608 字节校验一致），合计 **0.717s** | 校验一致且合计 <20s → **达标** |
| S4 SSE 30 事件 × 100ms | status=200，decodedChunks=30/30，bytesExact=True，300 字节；附加延迟 min 0.188 / p50 0.287 / p95 0.493 / p99 0.662 / max 0.662 ms | 字节一致+30 块；p95 <200ms → **达标** |
| RSS | server 快照 RSS 起点 14,671,872 → 峰值/终点 68,079,616 B；服务端 OS 工作集 15,728,640 → 峰值 71,753,728 → 71,737,344 B；客户端 OS 工作集 8,769,536 → 峰值/终点 70,934,528 B | 无 OOM/崩溃，进程存活，health 200 → 记录（P2 参考，无硬阈值） |

- **结论**：`functionalOk=True`、`referenceAllMet=True`；全部功能/完整性判据通过，参考数值目标全部达标。数值仅为本机环回、Python stdlib 驱动（每请求新建 TLS 连接、约 15s 并发、共享 MockTarget）下的基线参考，不是生产吞吐承诺；执行期间宿主有其他 agent 测试负载，S1 数值只作趋势/回归对照。
- **重负载/并发/8MiB/SSE 观察**：全套件 `heavy` 标签 4 方法（E08 8MiB 上传与下载、E12 慢消费者、E13 并发 50 混合）全部 PASS，无超时/死锁/崩溃/端口泄漏；E12 下游暂停 5s 时服务端/客户端工作集在最初突发后全程平坦（约 +44.6MiB，≤64MiB 门限），无随 5s 线性增长；随后下游断开取消传播/槽位释放/新 SSE 恢复均正常。未发现需要另行报告的性能/资源泄漏缺陷。

---

## 5. QA 自有测试校准与改动说明（t114，仅在 `tests/e2e/proxy/**`、`tests/e2e/restart/**`、`tests/perf/**`）

> 原则：仅按最终冻结契约/真实环境事实校准 QA 自有测试的预期或测试夹具，不删用例、不加 skip、不弱化 P0，不改生产代码/`tests/common`/`tests/fixtures`/`origin`。以下改动均在 t14 先行资产上直接修正，最终快照与 `tests/e2e/proxy/COVERAGE.md` 映射（55 自有 TC + K01/K03/K07，58 类/121 方法）保持一致。

| # | 位置 | 原问题（测试自身/环境） | 校准（契约/环境依据） |
|---|---|---|---|
| 1 | `_proxy_support.PortBlocker` | 仅绑 `0.0.0.0`（或分别绑 v4/v6 v6only=1）在 Windows 上可被产品单 `[::]:port`（IPV6_V6ONLY=false 双栈，PM/SE 批准的方案 B）再次绑定绕过，导致 C07/C11 的“外部占用端口”前置条件失真、出现伪失败/伪通过风险 | 改为 `AF_INET6 ::` + `IPV6_V6ONLY=0` + `SO_EXCLUSIVEADDRUSE` 的单双栈独占监听（IPv6 不可用回退 IPv4 exclusive），与产品 `bind_dual_stack_port` 真正冲突；C07/C11 恢复真实 409 PORT_IN_USE |
| 2 | `_proxy_support.connect_client` / `run_client_cli` / D01/D02/D13/D09 直接启动点 / perf_lib | URL-safe `tunnelToken` 可以 `-` 开头，harness 以空格分隔 `--token <值>` 传给 clap 会被当成选项（TSE t112 已记 harness argv 缺陷）；随机 token 导致间歇失败 | 运行时客户端统一改用 `HTTPPROXY_TUNNEL_TOKEN` 环境变量（`env_token=True`）；`run_client_cli` 将 `--token <v>` 规范为 `--token=<v>`；D01 CLI 优先级用例的实例显式使用非 `-` 开头的固定测试令牌，以继续验证 `--token` 优先级 |
| 3 | 日志/进程句柄辅助（D09/D13/D02/D01 等） | 直接 `start_client` 返回 `ProcessHandle`，误用 `Client.logs()`/`logs_text()`/`.proc.stop_graceful` 导致 AttributeError；`wait_client_log` 匹配到 `ProcessHandle.logs_text` 头部中的文件路径（含 label `backoff`）造成“未产出日志即匹配”，提前发信号使进程启动期异常退出 | 区分 `Client` 与 `ProcessHandle` API；`wait_client_log` 仅匹配真实 stdout/stderr 内容；信号测试确认已出现真实重试日志后再发送 Ctrl+Break；客户端 Ctrl+Break 退出码 0 仍严格断言 |
| 4 | `_proxy_support.snapshot` | 实例启动后首个汇总周期前 `?instanceId=` 按契约返回 404（实例快照尚未生成），测试基线直接取快照会报错 | 测试辅助在取 per-instance 快照时短轮询等待条目出现（≤8s，间隔 0.1s）；不改产品，不改变 G02 的显式 404 校验（G02 使用原始 API） |
| 5 | D02 TLS 版本断言 / `--insecure` 告警判定 | `SSLSocket.version()` 在 Python 3.13 返回字符串 `"TLSv1.2"` 而非 `TLSVersion` 枚举；`--insecure` 判定误把结构化启动字段 `insecure=false` 当告警 | 版本断言同时接受协议字符串/枚举；告警仅匹配真实告警语义（`已跳过…证书`/`不安全`/`WARN…跳过` 等），默认校验证书模式断言不含告警、`--insecure` 断言首屏含告警 |
| 6 | D07 在途 SSE 压缩测试 | 忘记 `enable_fast_metrics(api, 1)`，默认 10s 汇总周期内 5s 等不到 level=3 快照 | 该用例启动时启用 1s 指标周期（仅测试设置，不改断言） |
| 7 | D09 退避判定 | 直接用失败日志时间戳差判 1/2/4s，但 Windows 环回 `ECONNREFUSED` 本身需约 2s 才返回，实测重试日志间隔为 2.04s+退避，导致误判；且 5.4s 内只够产生 2 条重试记录 | 改为解析结构化重试日志的 `delay_secs`/“N 秒后重连”/`retry_attempt`，断言序列 `1,2,4s`，并测量每条重试日志到下一次“连接中”的时间戳等待 ≈ 声明退避（含容差）；等待至 3 条重试记录（约 9–11s），仍验证持续重试不退出、实例启动后自动重连成功 |
| 8 | D14 自定义令牌测试 | 误写长度断言（实际 25/28 字符均在 16–128 合法范围）；PATCH/rotate 后新客户端仍用旧 token 连接 | 长度改为区间校验；新客户端显式使用轮换后的新令牌。**保留** PATCH 令牌后必须存在 `instance.token.rotate` 审计的契约断言（产品缺陷 D02，未放宽） |
| 9 | E01 明文探测 | 代理 TLS 端口对明文 HTTP 返回 7 字节 TLS alert（`15 03 03 00 02 02 32`），原断言要求 0 字节过严 | 契约 R-66/§8.9 只要求“无任何 HTTP 响应”；断言无 `HTTP/` 字节且若有响应只允许 TLS alert 记录（首字节 `0x15`） |
| 10 | E03 405 测试 | 复用调用前捕获的 `target.stats()` 快照断言后续 /ok 命中，数据陈旧 | 在 /ok 之后重新读取 `target.stats()`；其余 405/Allow/目标零连接断言不变 |
| 11 | E04 空体 POST | 目标回显头中 hyper 可省略 `Content-Length: 0`（收到 bodyLen=0 已满足 AC-69.2），原断言强制目标端出现该头过严 | 保留 `bodyLen=0`、零 requestBytes、有效请求缓冲完整性等断言，去掉目标端必须显式带 `Content-Length: 0` 的额外要求 |
| 12 | E10 富 SSE 文本 | 测试期望片段误写为 `data: hello 世界`，实际夹具数据是 `data: hello 世`（UTF-8 “世”跨 HTTP chunk 拆分） | 修正期望片段为 `data: hello 世`；逐字节 body 相等与所有字段/注释断言不变 |
| 13 | E12 慢消费者内存断言 | 目标因有效背压只产出不足 2MiB（记录最大 seq=9），测试却用 `produced_estimate≈640KiB` 套用“≥10MiB 产出时 RSS 增长线性上限”，把初始突发后稳定的 44.6MiB 工作集误判为线性增长；绝对 64MiB 门限通过 | 按 AC-77.2/OPEN-11：始终断言峰值增长 ≤64MiB（实测服务端/客户端约 +44.6MiB，并记录完整 5s 采样显示平台稳定）；仅当估算产出 ≥10MiB 时追加“增长 < 0.8×产出+16MiB”的相对线性守卫；仍验证 3 个普通 /ok ≤5s、取消传播、aborted 与恢复 |
| 14 | E14 并发峰值断言 | 原断言快照 `gaugePeaks.requests.inFlight == 2`；最终契约 R-79 AC-79.2 的 SE t78 R-02/PM 2026-12-21 注明确：被 CONCURRENCY_LIMIT 拒绝的请求在 admitted→try_acquire 失败→request_failed 窗口内短暂计入在途，`gaugePeaks.requests.inFlight` 允许 >max（如 3），不得作为通过条件 | 改为断言真实并发约束：两个 /slow 在途时 live `requests.inFlight`=2、目标侧 in-flight 峰值=2、目标 /slow 仅 2 次、第 3 请求 ≤1s 503 且目标未收到、之后恢复；不再要求 metrics 层 `gaugePeaks.requests.inFlight==2`（与最终契约一致，非弱化 P0） |
| 15 | E15 无客户端计数 | 在计数断言前对 tunnelPort 做裸 TLS 握手/关闭探测（无 CLIENT_HELLO），产品按真实传输错误计入 `tunnel.connection`，污染 `errors` delta；同时避免把 NO_CLIENT_CONNECTED 本身误判为错误 | 先完成无客户端请求/恢复/计数断言（`errors` delta 仍严格=0，验证 NO_CLIENT_CONNECTED 不计故障类），之后再做两端口 TLS 监听活性探测；不改变核心断言 |
| 16 | E19 第二方法 | 默认 `targetConnectTimeoutMs=10000` 而测试 HTTP 超时 8s，来不及收到错误码；改为实例 `targetConnectTimeoutMs=1000` + HTTP 超时 6s，明确“需在不挂起下给出契约错误码”。**保留** AC-84.3 期望 502 BAD_GATEWAY 的断言（产品实际 504，见 §3.3 待裁定） | 仅调整超时参数使测试能在连接超时后观察响应；不把 504 视为通过 |
| 17 | K03 畸形 HTTP | 20KiB 请求行未超过最终 RC 实现上限（`MAX_HTTP_HEADER_SIZE=32KiB`，hyper 配置），被正常转发到目标（404）而非拒绝；40KiB 时监听器在客户端发送期间直接关闭，`raw_tls_exchange` 抛 `ConnectionAbortedError` 未捕获 | 用 40KiB 请求行超过实现上限；捕获发送期关闭并作为契约允许的“直接关闭”结果记录；仍要求 4xx 或关闭、无 5xx 堆栈、目标零命中、随后正常 200 |
| 18 | K08 命中计数 | 断言目标 `/ok` 命中 31，漏算缓存头检查时的一次正常 GET（30 突发 + 1 缓存头检查 + 1 故障后正常 = 32） | 修正为 32；其余无速率限制/无重试/无熔断/无压缩改写/WAF 原样断言不变 |
| 19 | G02 禁用/恢复 | 忘记启用 1s 指标周期，默认 10s 下 8s 等不到下一个汇总；禁用恢复后的首个快照为缓存旧快照属正常语义 | 启用 1s 周期；保留禁用期请求不补记、恢复后新请求计入、禁用/启用时延断言 |
| 20 | G03 ledger5 / G09 AC-111 errors 归因 | 最终 RC 将客户端断开（含 Ctrl+Break 优雅退出）计为 `tunnel.connection` error +1；AC-111.1 表未列 errors 列（TSE `metrics_oracle.AC111_LEDGER` row5 totals 也未列 errors），原测试额外要求 errors=0 导致误判；G09 同时要求 errorsByCategory 全不变 | G03 ledger5 不再把 errors 作为台账精确列（允许 0/1 的 client-disconnect 归因；E15 已在纯无客户端场景严格断言 errors delta=0）；G09 允许 errors delta 0/1、`tunnel.connection` 分类与之相等，其他分类/所有表列字段仍精确断言，并将其纳入 SQLite SUM 对账与 `errorsByCategory` 总和一致性；不改变 AC-111 硬台账数值 |
| 21 | C13 重启场景 1/3 的停止方式 + 场景 2 poll 返回值 | harness 以 `CREATE_NEW_PROCESS_GROUP` 启动子进程；Windows `GenerateConsoleCtrlEvent(CTRL_C_EVENT, pid)` 对进程组不生效，产品 server 只监听 Ctrl+C（不处理 CTRL_BREAK），CTRL_BREAK 导致 0xC000013A 默认终止；原断言 exit code 0 不适用于该 harness；场景 2 `poll_until` 返回 bool 被当作 items | 场景 1/3 改用强制终止后重启（所有 API 写入已持久化，验证同一 desiredState/config/客户端自动重连恢复语义；**真实 Ctrl+C 优雅退出 R-08 由 TSE t111 独立验证**，不在本套件重复断言退出码）；场景 2 的 poll 返回 items 列表；保留 README/报告中的环境限制说明 |
| 22 | `_proxy_support.snapshot` / 等待间隔等辅助 | `wait_snapshot` 不支持 `interval=` 参数被测试误传；G09 原要求对齐周期前与 quiesce 全 totals 完全相等，但 tunnel 心跳/线缆字节可自然增长 | 移除 `interval=` 传参（使用 helper 默认 0.1s 轮询）；G09 对齐基线只要求 HTTP/target 台账相关 totals=0，tunnel 级用对齐后快照做增量；不改变任何台账期望 |

**变更文件（均在 inScope）**：`tests/e2e/proxy/_proxy_support.py`、`test_c_runtime_lifecycle.py`、`test_d_cli_tls.py`、`test_d_heartbeat_reconnect.py`、`test_d_multiplex.py`、`test_d_tunnel_auth.py`、`test_e_http_semantics.py`、`test_e_limits_sse.py`、`test_e_target_errors.py`、`test_g_metrics_ledger.py`、`test_g_metrics_reconcile.py`、`test_g_metrics_snapshot.py`、`test_k03_protocol_probes.py`、`test_k_lo_boundaries.py`、`tests/e2e/restart/test_c13_restart_recovery.py`、`tests/perf/perf_lib.py`；另新增 `tests/perf/baseline-report.md`（性能报告副本）与 `tests/artifacts/20261221-1819-t114-qa-proxy/**` 证据。**未修改**生产代码（`crates/**`、`web/**`）、`tests/common/**`、`tests/fixtures/**`、`tests/acceptance/**`、`scripts/**`、`docs/requirements|wbs|architecture|api-contract|config|test-plan`、`origin/**`。`tests/e2e/proxy/COVERAGE.md` 映射未变（58 类/121 方法/55 自有 TC）。校准前后可对比 `tests/artifacts/t114-dev*/` 调试记录（非最终证据）。

---

## 6. 按 TC / 需求（R/AC）结果汇总

> 判定口径：TC 下所有方法 PASS 才为 PASS；任一 FAIL 为 FAIL；SKIP/PARTIAL/NOT RUN 为缺口（无）。自有 TC 的 R/AC 以 test-plan §7 该 R 的验收要点全范围为口径（矩阵 61 行 / 55 TC；边界 R-146/147/148/151/152/156/158 已并入对应 TC 方法并带 REQUIREMENTS）。`TC-K01/K03/K07` 为协作探针（主责 TSE），本报告仅记录 qa-proxy 提供的数据面/协议/性能协作方法结果；其 R 最终结论以 TSE 汇总为准。

### 6.1 TC 结果（58 TC）

| TC | 需求 | 归属 | 通过/方法 | 结果 |
|---|---|---|---|---|
| TC-C06 | R-39 | 自有 | 1/1 | PASS |
| TC-C07 | R-40 | 自有 | 2/2 | PASS |
| TC-C08 | R-41 | 自有 | 1/1 | PASS |
| TC-C11 | R-44 | 自有 | 2/2 | PASS |
| TC-C12 | R-45 | 自有 | 1/1 | PASS |
| TC-C13 | R-46 | 自有 | 3/3 | PASS |
| TC-C15 | R-48 | 自有 | 1/1 | PASS |
| TC-C16 | R-49 | 自有 | 3/3 | PASS |
| TC-C17 | R-50 | 自有 | 1/1 | PASS |
| TC-D01 | R-52,R-151 | 自有 | 3/3 | PASS |
| TC-D02 | R-53,R-158 | 自有 | 2/2 | PASS |
| TC-D03 | R-54 | 自有 | 2/2 | PASS |
| TC-D04 | R-55 | 自有 | 2/2 | PASS |
| TC-D05 | R-56,R-152 | 自有 | 1/1 | PASS |
| TC-D06 | R-57 | 自有 | 2/2 | PASS |
| TC-D07 | R-58 | 自有 | 4/4 | PASS |
| TC-D08 | R-59 | 自有 | 2/2 | PASS |
| TC-D09 | R-60,R-61 | 自有 | 5/5 | PASS |
| TC-D10 | R-62 | 自有 | 1/1 | PASS |
| TC-D11 | R-63 | 自有 | 2/2 | PASS |
| TC-D12 | R-64 | 自有 | 2/2 | PASS |
| TC-D13 | R-65 | 自有 | 3/3 | PASS |
| **TC-D14** | **R-95** | 自有 | **1/2** | **FAIL**（D02） |
| TC-E01 | R-66 | 自有 | 2/2 | PASS |
| TC-E02 | R-67,R-147 | 自有 | 2/2 | PASS |
| TC-E03 | R-68,R-146 | 自有 | 2/2 | PASS |
| TC-E04 | R-69 | 自有 | 3/3 | PASS |
| TC-E05 | R-70 | 自有 | 2/2 | PASS |
| TC-E06 | R-71 | 自有 | 2/2 | PASS |
| TC-E07 | R-72 | 自有 | 2/2 | PASS |
| TC-E08 | R-73 | 自有 | 2/2 | PASS |
| TC-E09 | R-74 | 自有 | 1/1 | PASS |
| TC-E10 | R-75 | 自有 | 4/4 | PASS |
| TC-E11 | R-76 | 自有 | 4/4 | PASS |
| TC-E12 | R-77 | 自有 | 1/1 | PASS |
| TC-E13 | R-78 | 自有 | 1/1 | PASS |
| TC-E14 | R-79 | 自有 | 2/2 | PASS |
| TC-E15 | R-80 | 自有 | 1/1 | PASS |
| TC-E16 | R-81 | 自有 | 3/3 | PASS |
| TC-E17 | R-82 | 自有 | 6/6 | PASS |
| TC-E18 | R-83 | 自有 | 2/2 | PASS |
| **TC-E19** | **R-84** | 自有 | **0/2** | **FAIL**（QA-PROXY-01/02） |
| TC-E20 | R-85 | 自有 | 2/2 | PASS |
| TC-G01 | R-99 | 自有 | 1/1 | PASS |
| TC-G02 | R-100 | 自有 | 2/2 | PASS |
| TC-G03 | R-101 | 自有 | 6/6 | PASS |
| TC-G04 | R-102 | 自有 | 1/1 | PASS |
| TC-G05 | R-103 | 自有 | 1/1 | PASS |
| TC-G06 | R-104 | 自有 | 1/1 | PASS |
| TC-G07 | R-105 | 自有 | 3/3 | PASS |
| TC-G08 | R-106 | 自有 | 1/1 | PASS |
| TC-G09 | R-111 | 自有 | 1/1 | PASS |
| TC-G10 | R-112 | 自有 | 2/2 | PASS |
| TC-K01 | （协作，R-137/P2） | 协作 | 1/1 | PASS（参考结论 §4） |
| TC-K03 | （协作，R-139） | 协作 | 4/4 | PASS（数据面/协议探针部分） |
| TC-K07 | （协作，R-115） | 协作 | 1/1 | PASS（数据面流量脱敏部分） |
| TC-K08 | R-156 | 自有 | 1/1 | PASS |
| TC-L01 | R-148 | 自有 | 1/1 | PASS |

### 6.2 自有需求 R 结果（61 行，含边界 R；完整 AC 范围见 test-plan §7 对应行）

| 需求 | 级别 | 测试项（要点） | TC | 结果 |
|---|---|---|---|---|
| R-39 | P0 | 启动就绪、不等客户端、幂等 | TC-C06 | PASS |
| R-40 | P1 | 启动失败原子性 | TC-C07 | PASS |
| R-41 | P0 | 停止、在途宽限、端口释放 | TC-C08 | PASS |
| R-44 | P1 | 运行时端口互斥与释放 | TC-C11 | PASS |
| R-45 | P0 | 多实例独立与故障隔离 | TC-C12 | PASS |
| R-46 | P1 | 重启恢复期望状态与客户端重连 | TC-C13 | PASS |
| R-48 | P1 | 管理入口优先，恢复不阻塞 | TC-C15 | PASS |
| R-49 | P1 | 生命周期操作并发串行化 | TC-C16 | PASS |
| R-50 | P1 | 实例与隧道令牌绑定 | TC-C17 | PASS |
| R-52 | P0 | 无界面 CLI 与参数（+R-151 仅 CLI 无 GUI） | TC-D01 | PASS |
| R-53 | P1 | 隧道 TLS 与客户端证书校验（+R-158 无 mTLS） | TC-D02 | PASS |
| R-54 | P1 | 隧道令牌认证与拒绝 | TC-D03 | PASS |
| R-55 | P1 | 在线客户端注册与计数 | TC-D04 | PASS |
| R-56 | P0 | 目标仅由服务端配置（+R-152 客户端无目标参数） | TC-D05 | PASS |
| R-57 | P0 | 单隧道多路复用与乱序 | TC-D06 | PASS |
| R-58 | P1 | zstd 压缩、级别与窗口 | TC-D07 | PASS |
| R-59 | P1 | 心跳与死连接检测 | TC-D08 | PASS |
| R-60 | P1 | 客户端自动重连与退避 | TC-D09 | PASS |
| R-61 | P1 | 客户端退出码与日志 | TC-D09 | PASS |
| R-62 | P1 | 多客户端与请求分发 | TC-D10 | PASS |
| R-63 | P0 | 客户端断连：实例不退出、503 等待 | TC-D11 | PASS |
| R-64 | P0 | 新客户端接入即恢复（≥3 轮） | TC-D12 | PASS |
| R-65 | P1 | 客户端安全与运行约束 | TC-D13 | PASS |
| R-66 | P0 | 代理入口仅 HTTPS 与独立管理 | TC-E01 | PASS |
| R-67 | P0 | 单目标转发、路径保真与防开放代理（+R-147 无多目标字段） | TC-E02 | PASS |
| R-68 | P0 | 方法支持与 CONNECT 拒绝（+R-146 非支持方法 405） | TC-E03 | PASS |
| R-69 | P0 | 请求体完整接收、保真与缓冲 | TC-E04 | PASS |
| R-70 | P1 | 请求头转发策略 | TC-E05 | PASS |
| R-71 | P0 | 响应状态码与响应头保真 | TC-E06 | PASS |
| R-72 | P0 | 响应体字节保真 | TC-E07 | PASS |
| R-73 | P1 | 大 Body 往返（8 MiB） | TC-E08 | PASS |
| R-74 | P1 | 请求体超限 413 | TC-E09 | PASS |
| R-75 | P0 | SSE 首包、逐事件与正常结束 | TC-E10 | PASS |
| R-76 | P1 | SSE 中断、取消传播与指标 | TC-E11 | PASS |
| R-77 | P1 | 慢消费者不阻塞其他请求、内存有界 | TC-E12 | PASS（记录：峰值增长 +44.6MiB ≤64MiB，5s 平台稳定） |
| R-78 | P1 | 并发请求正确性（50 混合） | TC-E13 | PASS |
| R-79 | P1 | 并发上限快速 503 | TC-E14 | PASS（按 AC-79.2 SE/PM 注：requests 层 gaugePeaks 允许 3，实际目标并发峰值 2） |
| R-80 | P0 | 无在线客户端快速 503 | TC-E15 | PASS |
| R-81 | P0 | 派发后客户端断连：502/流终止、不重派 | TC-E16 | PASS |
| R-82 | P1 | 目标错误分类映射与超时 | TC-E17 | PASS |
| R-83 | P1 | IP 白名单执行、热生效与作用域 | TC-E18 | PASS |
| **R-84** | P1 | 目标 HTTPS 与 targetTlsInsecure | TC-E19 | **FAIL**（QA-PROXY-01：hot 不生效；QA-PROXY-02：明文端口 504 vs 502 待裁定） |
| R-85 | P2 | 代理错误格式与不泄露内部信息 | TC-E20 | PASS |
| **R-95** | P1 | 令牌读取、修改、轮换与旧隧道驱逐 | TC-D14 | **FAIL**（审计事件缺失，D02/t119；轮换/驱逐/脱敏本身通过） |
| R-99 | P0 | 指标采集范围与全局/实例维度 | TC-G01 | PASS |
| R-100 | P0 | 快照 API 结构与过滤 | TC-G02 | PASS |
| R-101 | P0 | 请求计数口径（六条台账） | TC-G03 | PASS |
| R-102 | P1 | 延迟与大小分桶 | TC-G04 | PASS |
| R-103 | P1 | SSE 指标 | TC-G05 | PASS |
| R-104 | P1 | 隧道指标 | TC-G06 | PASS |
| R-105 | P1 | Top IP/路径、规范化、基数保护 | TC-G07 | PASS |
| R-106 | P1 | 错误分类指标 | TC-G08 | PASS |
| R-111 | P0 | 指标端到端对账（AC-111 台账 + SQLite） | TC-G09 | PASS |
| R-112 | P2 | 速率、迷你序列、重启归零 | TC-G10 | PASS |
| R-146 | 非目标 | 非支持方法/CONNECT 拒绝边界（并入 E03） | TC-E03 | PASS |
| R-147 | 非目标 | 单目标无多目标字段边界（并入 E02） | TC-E02 | PASS |
| R-148 | 非目标 | Upgrade/WebSocket 不透传 | TC-L01 | PASS |
| R-151 | 非目标 | 无界面 CLI 无 GUI/托盘（PE CUI 子系统+help） | TC-D01 | PASS |
| R-152 | 非目标 | 客户端无 target/schema/host 参数 | TC-D05 | PASS |
| R-156 | 后续 | 无速率限制/配额/熔断/自动重试/缓存/响应压缩改写/WAF | TC-K08 | PASS |
| R-158 | 后续 | 无客户端证书/mTLS 要求，`--tls-ca` 校验可用 | TC-D02 | PASS |

**AC 级说明**：矩阵自有 R 的 484 个 AC 端点均包含在对应 TC 验证要点/方法中（映射沿用 t14 `COVERAGE.md` 与 test-plan §7；断言断言逐项覆盖）。R-84 的 AC-84.1（hot 同请求 200）与 AC-84.3（明文端口 502）不满足；AC-84.2（受信任证书目标条件项）本轮环境未安装测试 CA 到系统信任库，未作为独立通过项（见 §7 环境限制）。R-95 的 AC-95.1/95.2 相关核心行为通过，AC-95.3 因审计事件缺失失败。其余自有 R 的所有 AC 均通过。

---

## 7. 未覆盖 / 环境限制 / 边界项

1. **R-84 AC-84.2 受信任目标证书（系统信任测试 CA，条件项）**：本机 Windows 系统信任库未安装测试根 CA；已验证“自签 HTTPS 目标默认 502，`targetTlsInsecure=true`（新连接）200/SSE/503 透传、HTTPS 对明文端口终止不挂起（实际 504 待裁定）”。系统信任 CA 默认成功路径属条件项，未单独计通过；若需覆盖由 TSE/环境安装测试 CA 后补测。
2. **R-84 的既有客户端 hot 生效（QA-PROXY-01）**：已实测失败并保留断言；无环境替代通过路径。
3. **R-84 明文端口错误码（QA-PROXY-02）**：实际 504，待 SE 裁定；不把 504 当通过。
4. **C13 优雅退出信号**：harness 子进程带 `CREATE_NEW_PROCESS_GROUP`，Windows 无法向新进程组发送 `CTRL_C_EVENT`；最终 RC server 只处理 `tokio::signal::ctrl_c`（不处理 CTRL_BREAK，收到 break 默认终止 0xC000013A）。因此 C13 场景 1/3 以强制终止后重启验证恢复/持久化/重连语义；真实 Ctrl+C 优雅退出与 R-08 由 TSE t111 独立验证（`exit0 1.431s/0.629s/0.432s` 等）。QA 未修改共享 harness。
5. **R-77 慢消费者相对内存守卫**：有效背压使目标在 5s 内只推送 <2MiB（记录 seq≤9），未触发“目标产出 ≥10MiB”分支；绝对 64MiB 门限与 5s 平台稳定/取消/恢复均已验证；完整采样见 `e12-slow-consumer.json`（最终 run 目录下对应测试 artifact）。
6. **Docker 隔离网段场景（DOCKER-01…04）**：属 TSE/验收编排，不在 WP-QA-PROXY 范围；本轮未执行 Docker 用例。所有测试使用 Windows 本机真实二进制 + 环回目标。
7. **管理台 UI/Playwright、认证/封禁、配置、日志/审计 API、日志字段模块名/认证事件/D01 debug 日志等**：由 QA-AUTH/TSE 负责，不在本报告范围；已知 D01（日志 module/access 字段/认证事件/debug 日志）与 D02 已由 QA-AUTH 报 PM，本任务 K07/secret 相关数据面扫描通过，K07 未见令牌/Auth/Cookie/body/query 泄漏；D01 的日志字段问题由对应 owner/qa-auth 的验证结论为准。
8. **`tests/perf/baseline-report.md`**：来自独立性能运行（run-id `20261221-1819-t114-qa-proxy`，18:19Z）；全量 runner 内 TC-K01 复跑也通过（自动 run-id `20261221-182125-4f0a`，副本在 `<run>/perf-k01/`），两次数值差异属背景负载波动。
9. **runner-console.log 编码**：PowerShell `*>` 重定向为 UTF-16LE；`runner-results.json` / `qa-proxy-summary.json` / `perf/report.json` 为 UTF-8。所有 traceback 在两处均可读。

---

## 8. 最终结论与建议

- **执行完整性**：在最终 RC 哈希一致的 release 二进制上，qa-proxy 自有 **58 TC / 121 方法全部真实执行（0 跳过、0 错误）**；`heavy`/并发/8MiB/SSE/慢消费者/指标/协议探针/秘密扫描/重启/性能基线均有真实结果并归档；全部 P0（44/44 方法）通过，56/58 TC 通过。
- **不通过项**：
  1. **TC-D14 / R-95**：PATCH `tunnelToken` 未写 `instance.token.rotate` 审计（**D02**，与 QA-AUTH 同根因；PM 已建 **t119**）；
  2. **TC-E19 / R-84**：`targetTlsInsecure` PATCH 对既有隧道的新请求不生效（仅新连接生效）→ **新缺陷 QA-PROXY-01**，违反 R-84 AC-84.1 与 test-plan 请求级热字段分类；
  3. **TC-E19 / R-84**：`targetScheme=https` 指向不响应的明文 HTTP 端口返回 504 `GATEWAY_TIMEOUT`（10s 默认 / 1s 配置超时后终止，不挂起）而非 AC-84.3 的 502 `BAD_GATEWAY` → **新发现 QA-PROXY-02，待 SE 裁定缺陷或 CR**。
- **建议**：PM 将 QA-PROXY-01（及 QA-PROXY-02 的 SE 裁定）并入/新建后端修复任务（t119 已覆盖 D02 时请一并评估 `targetTlsInsecure` 请求级热更新：将 insecure 标志随每次 REQUEST/热配置应用到客户端转发器，而非仅 AUTH_OK 连接级快照）。修复并重建新 release 后，QA 复测至少定向重跑 `TC-D14`（2 方法）与 `TC-E19`（2 方法），并建议全量重跑 `runner.py --start-dir tests/e2e/proxy --start-dir tests/e2e/restart --start-dir tests/perf` + 性能基线复核（新 RC 需重新记录哈希；旧 RC 证据保持只读不改写）。在缺陷关闭/契约裁定前，本报告**不宣称 WP-QA-PROXY 全部通过**，R-95、R-84 标记 FAIL，移交 PM/SE/TSE 决策；其余 P0/已验证项结论可供最终验收引用。
- **交付卫生**：仅写 inScope（tests/e2e/proxy、tests/e2e/restart、tests/perf、tests/artifacts/<run>、docs/reports/qa-proxy-report.md）；origin 前后 CLEAN（HEAD `d64ae14…`）；本 run 自有进程已清理（0 残留）；未修改生产/common/fixtures/acceptance/origin。

---

### 附：证据索引（`tests/artifacts/20261221-1819-t114-qa-proxy/`）

- `rc-verification.json`、`build.json`：RC 哈希/固定副本逐文件比较/环境与构建指纹
- `runner-results.json`、`runner-console.log`、`runner-exit.txt`、`qa-proxy-summary.json`：121 方法逐条结果/traceback/耗时/TC-R 聚合
- `origin-guard-before.{json,log}`、`origin-guard-after.{json,log}`：origin CLEAN 前后证据
- `perf/report.{json,md}`、`perf/samples-*.csv`、`perf/perf-console.log`、`perf-k01/`、`tests/perf/baseline-report.md`：性能基线报告与原始样本
- `evidence/d02-patch-token-audit/`、`evidence/e19-target-tls-insecure-hot/`、`evidence/e19-https-to-plaintext/`：3 项失败的最小复现脚本与真实输出日志
- `summarize.log`、`report.json`、`report.md`：TSE summarize 对本 run 的原始聚合（仅本 run 方法；其他组未在本 run 执行显示 NOT RUN，不代表结论）
- `<test_method>/`：各方法运行产物（server/client 日志、dataDir 快照、测试辅助证据 JSON 如 `d08-half-open-timings.json`、`d10-relay-bytes.json`、`e12-slow-consumer.json`、`e16-owner.json`、`g09-ledger.json`、`k03-*.json`、`k07-summary.json` 等）
- 复核命令：`python tests\e2e\proxy\check_coverage.py`、`python tests\acceptance\summarize.py --run-id 20261221-1819-t114-qa-proxy`、`python tests\acceptance\origin_guard.py`