# WP-11 `httpx-server` 最终整机装配与完整管理 REST API — TSE 独立验证（签 2）

- 任务：`t111`（TSE / 验证，attempt 1）；被验对象：SE `t109` round 3 `verdict=pass` 覆盖的 WP-11 冻结候选快照（签 1 通过；t101 F-01…F-05 全部 closed、F-103-01 medium closed）。
- 结论：**TSE 独立验证 `passed`（签 2 通过）；无新 findings、无回归；可交 PM 最终签署（签 3）与最终 RC 冻结。** 本记录不代签 SE/PM；**PM 最终签署见 §9（2026-12-21 16:26 +08:00，WP-11 Gate PASSED）**；本记录不宣称最终验收/项目完成已通过。
- 验证窗口：2026-12-21 15:42–16:08（Asia/Shanghai）；同一台 Windows 11 机器；所有实跑使用冻结候选二进制/真实进程/真实 HTTPS；TSE 仅写 `docs/reviews/**`（本记录、`review-log.md` 追加、`evidence/t111-wp11/**`），未改 crates/tests/scripts/配置/root/docs 契约/web/origin。

## 1. 冻结快照与产物（初始/最终/写文档后三重复核）

- 证据：`docs/reviews/evidence/t111-wp11/snapshot-initial.json/.txt`、`snapshot-final.json/.txt`、`snapshot-compare.txt`、`snapshot-after-docs.txt`；`server` 全量 **34 文件** + 根 `Cargo.toml`/`Cargo.lock` + `scripts/smoke.ps1`/`verify.ps1` + 根 `README.md` 共 39 项（含大小/mtime/SHA-256）；`web/out` 全量 65 文件 1,087,962B + 清单/aggregate。
- 关键哈希（与 PM/SE 冻结候选一致）：
  - `crates/httpx-server/src/admin/router.rs` 29,389B / `7bd56c6c351664d81660e8d119fb34a80a9d2e37e41049a015c93be5287321b9`（15:01:45）
  - `crates/httpx-server/tests/wp11_e2e.rs` 32,693B / `0f73d6e097b311d9b6648333eab2bf7b8460a90821ad1c76489fb9931a33defd`（15:11:22）
  - `README.md` 38,328B / `5971dd3c1fecbdd6…`（14:51:48）
  - `Cargo.toml` 4,214B / `e9e5cf776733c48e9185246a0629d73974eb11fe99b38fa52f7bbe57ef0305a1`；`Cargo.lock` 56,651B / 239 包 / `533503b79db490697f12211d914b6068dc70e810a00a911782817bda65595322`
  - `scripts/smoke.ps1` 9,207B / `ac9ffefa66d63d090113deda22d8fd87c836a030be55ffa1569142a330d00c26`；`scripts/verify.ps1` 7,387B / `2088a43f7e8e84795d32ea82d230265506455514f5e6a5de1224c19c0ec7fa35`
  - 未变关键 server 文件：`api.rs` 17,150B/`722afd62…`、`bootstrap.rs` 40,624B/`8af4314c…`、`instances/mod.rs` 88,186B/`7ecae142…`、`config_store.rs` 52,021B/`8c0d128c…`、`auth.rs` 53,365B/`4460a7ba…`、`handlers/mod.rs` 212B/`1415abc3…`、`middleware.rs` 11,583B/`3e82e23d…`、`state.rs` 2,850B/`87c97478…`、`lib.rs` 540B/`e9b54947…`、server `Cargo.toml` 1,792B/`bc2d0a4f…`。
  - `web/out`：65 files / 1,087,962B / aggregate **`d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`**（TSE 口径：按相对路径排序的 `sha256␠␠size␠␠relpath` 行 + 尾换行再做 SHA-256，无 size padding；与 t110 pinned 一致）。
- **初始 vs 最终（构建/测试/全部 E2E 后）：`changed=[]`、`missing=[]`；39/39 项逐字节及 mtime 一致；web/out 65/65 文件清单/aggregate 一致**（写本记录/review-log 后再次复核见 §8，未改快照）。
- 构建产物（`build --release --locked` 后复核，与初始完全一致；E2E 使用 TSE 复制到 evidence 的冻结副本，复制后 hash 相同，验证后已删除副本仅留哈希）：
  - `target/release/httpx-server.exe` **9,878,528B**，mtime 2026-12-21 15:09:25，sha256 **`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`**
  - `target/release/httpx-client.exe` **5,801,984B**，mtime 13:10:34，sha256 **`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`**
  - `target/debug/httpx-server.exe` 16,626,688B，mtime 15:10:42，sha256 `742d90b5c6a3d13c2cc053a75f290d9ade48b635884b558ce44ade3365d09c98`；`target/debug/httpx-client.exe` 9,820,160B，mtime 13:02:28，sha256 `d5fbcebd83cc710c3c32b2e7a50fffce3efeaa75e3281c2b8c63bff7ecb00672`。
- origin：初始/最终/收尾 `HEAD=d64ae14ab4fcba4422797012d37c149a50881614`、`git status --porcelain`/`git diff --stat` 空、`origin_guard.py` before/after/final exit0 `ORIGIN_GUARD: CLEAN`（日志 `origin-guard-final.json/.log` 等）。无残留 `java`/`httpx-server`/`httpx-client` 进程（收尾 Get-Process count=0）；`evidence/t111-wp11/tmp` 与冻结二进制副本已清理；`TIME_WAIT` 收尾 72（低）。

## 2. 工具链/质量门禁独立复跑（全部 exit0）

证据：`evidence/t111-wp11/toolchain-*.log`、`toolchain-results.json`、`parsed-tests.json`、`official-wp11-e2e-nocapture.log`、`tree-parsed.txt`。

| 步骤 | 精确命令 | 结果 |
|---|---|---|
| workspace tests | `scripts\\cargo.ps1 test --workspace` | **exit 0，60.75s，331 passed / 0 failed / 0 ignored**（34 个 result 块；server lib **80** + `cli_contract` **2** + `wp11_e2e` **2** = 84 server；其它 crate 既有全过；`toolchain-test-workspace.log`） |
| release build | `scripts\\cargo.ps1 build --release --locked` | exit 0，1.55s；release exe 哈希/大小/mtime 见 §1，与初始一致；`toolchain-build-release-locked.log` |
| smoke | `scripts\\smoke.ps1` | **exit 0，3.04s**；`HEALTH OK {"status":"ok","version":"0.1.0"}`、`SMOKE STAGE init OK`、`SMOKE STAGE check OK connectedClients=1 proxyStatus=200`、**`SMOKE OK`**（真实 debug server+Python 目标+真实 client+管理 API+经 proxyPort 200+stop 清理；`toolchain-smoke-ps1.log`） |
| verify | `scripts\\verify.ps1` | exit 0，117.55s；4 项 baseline（fmt/clippy/check/test）通过 + **3 项 merged-stderr 回归通过**（`[verify] OK: all 4 baseline checks + 3 in-process merged-stderr regressions passed.`）；日志 `toolchain-verify-ps1.log`（含其中 parent `test --workspace` 331 结果；子进程 verify tail 额外打印的 3 个 doctest 行不重复计为独立全量） |
| fmt | `scripts\\cargo.ps1 fmt --all -- --check` | exit 0，1.11s，日志 0 告警 |
| check locked | `scripts\\cargo.ps1 check --workspace --locked` | exit 0，0.47s；**零 warning、`unused_workspace_dependencies` 0 命中**（`toolchain-check-workspace-locked.log`） |
| clippy | `scripts\\cargo.ps1 @('clippy','--workspace','--all-targets','--','-D','warnings')` | exit 0，1.06s；**零 warning**（verify.ps1 内同参数已通过；TSE 单独复跑须用数组 splat 以保留 `--`，日志 `toolchain-clippy-workspace.log`） |
| doc | `RUSTDOCFLAGS=-D warnings scripts\\cargo.ps1 doc --workspace --no-deps` | exit 0，0.46s，零 warning（`toolchain-doc-workspace.log`） |
| tree | `scripts\\cargo.ps1 tree --workspace -e normal --prefix none` | exit 0；**399 行**；`reqwest`/`aws-lc`/`openssl`/`native-tls` **0 命中**；`schannel` 1（经 rustls-native-certs 系统根，非 TLS 后端；`toolchain-tree-normal.txt`、`tree-parsed.txt`） |
| 官方 wp11_e2e | `scripts\\cargo.ps1 test -p httpx-server --test wp11_e2e -- --nocapture` | exit 0（9.82s）：`graceful_shutdown_gates_auto_resume_stops_instances_in_parallel_and_releases_ports ... ok`、`real_process_shared_topology_concurrency_restart_and_api_surface ... ok`；输出 `F103_STREAM_OK login_CL=[(17825792, 0.068), (20971520, 0.103)] chunked_17s=0.097 auth_17s={'/api/config': 0.102, '/api/instances': 0.077} unknown_17s=0.079 slow_incomplete_s=5.0 response=413 application/json PAYLOAD_TOO_LARGE`（真实 debug 二进制；含 O-1 shared TopologyLock 并发/重启/API surface；`official-wp11-e2e-nocapture.log`） |

- 偏差说明：TSE 单独运行 clippy 第一次因 PowerShell 直接传参丢失 `--` 导致 `cargo check` 报 unexpected `-D`（非产品问题），改用数组 splat 后 exit 0/1.06s；verify.ps1 自身 clippy 已通过。其余步骤一次通过。

## 3. F-103-01 流式 body guard 真机验证（TSE 独立 E2E，重点）

证据：`evidence/t111-wp11/t111_e2e.py`（evidence-only 独立脚本，真实 raw TLS 流式客户端）、`t111-e2e-results.json`（checks + observations）、`t111-e2e-run.log`、`official-wp11-e2e-nocapture.log`。服务端：冻结 release `c280bff6…`；真实 `--api` 路径；标准客户端逐帧发送/读回，全部断言 `413 application/json; charset=utf-8` + `{"error":{"code":"PAYLOAD_TOO_LARGE",...}}`、`error=None`（无 ConnectionAborted/重置/纯文本）。

| 用例 | 结果（status / content-type / elapsed） |
|---|---|
| 未认证 `POST /api/auth/login` Content-Length 17MiB | **413** application/json; charset=utf-8，**0.072s**，PAYLOAD_TOO_LARGE，无连接错误 |
| 未认证登录 CL 20MiB | **413** JSON，**0.083s** |
| 未认证登录 **chunked 17MiB**（64KiB chunks） | **413** JSON，**0.081s** |
| 已认证（Cookie+CSRF）`PATCH /api/config` 17MiB | **413** JSON，**0.064s** |
| 已认证 `POST /api/instances` 17MiB | **413** JSON，**0.070s** |
| 未认证未知 `/api/unknown-huge-body` 17MiB | **413** JSON，**0.078s**（先于路由解析） |
| 恰好 1MiB 合法 JSON 登录 | **200**（0.186s，合法会话响应） |
| 恰好 1MiB 合法 JSON 配置 PATCH（含未知 pad 字段） | **422** 业务校验（`VALIDATION_FAILED`，非 413；0.030s） |
| 登录 CL 1MiB+1 / 1.1MiB / 2.2MiB | 413 / 0.031s、0.011s、0.043s，均 JSON PAYLOAD_TOO_LARGE |
| 登录 chunked 2.2MiB | 413 JSON，0.016s |
| 慢速/不完整：声明 20MiB，仅发头+64KiB 后停滞 | **5.039s** 收到 **413 JSON**（5s 预算 + 0.039s 容忍，3–9s 区间）；连接正常读完/释放、无挂起/重置错误 |
| 声明 66MiB（>64MiB）只发头不发 body | **0.011s** 提前 **413 JSON PAYLOAD_TOO_LARGE**，有界（未等待 body） |
| 流式测试后 `/api/health` | 200，服务进程健康 |

- **代码/结构复核**（`router.rs` sha256 `7bd56c6c…`；脚本运行时读取）：`poll_frame` 存在；`.to_bytes(` 不存在（无整包缓冲）；`const MAX_API_BODY: usize = 1024 * 1024;`；`const MAX_DISCARD_BODY_BYTES: u64 = 64 * 1024 * 1024;`；超限 `buffer = None` 释放已缓冲 ≤1MiB 帧数据，后续仅丢弃不累计；逐帧 `poll_frame` 读取、5s 读预算、64MiB discard 上限、读失败/超限/超时 JSON 413/有界关闭。**O(1) 内存证据为代码/结构级 + 5s/0.08s 实测预算行为；未做 allocator/RSS 精确计量**（如实边界，不宣称分配器数值）。>64MiB 路径按设计提前 413/关闭，不保证任意超大均完整读完并 JSON413；本次 66MiB 声明路径实测 0.011s 413。
- 官方 `wp11_e2e` 的 F103 回归输出另见 §2（17MiB 0.068s/20MiB 0.103s/chunked 0.097s/slow 5.0s JSON413）。

## 4. 真实 OS 信号优雅关闭（真实 Windows `CTRL_C_EVENT`，重点）

证据：`t111-e2e-results.json` observations `shutdown_A/shutdown_B/shutdown_C_race`、`e2e-logs/A-server.out.log`、`B-server.out.log`、`C-server.out.log`、`send_ctrl_c.py`（从 t83 复制的真实 console attach helper：`AttachConsole`+`GenerateConsoleCtrlEvent(CTRL_C_EVENT)`，非 Force/Stop-Process）。每个场景使用冻结 release `httpx-server.exe` 新进程 `CREATE_NEW_CONSOLE`；两个实例 `t111-a`（whitelist 127.0.0.1）/`t111-b`（allow all），真实 client 连接并在途/重连；信号由独立 helper 发向服务器 PID。

| 场景 | 信号/退出 | 关键断言与实测 |
|---|---|---|
| **A：常规运行中 + 在途请求** | helper rc0、`GENERATE_CTRL_C ok=True`；server **exit 0**，**1.431s**；stderr 0B | 在途经 inst1（whitelist 127）代理 `GET /slow?ms=1500`：CTRL_C 后**完成 200**，body `T111-TARGET-OK:GET:/slow`；stdout：`收到退出信号，开始优雅关闭` → 两实例 stop requested → 在途 200 → `closed all tunnel clients` → `instance proxy servers stopped` → `实例并行关闭阶段完成 elapsed_ms=989 stopped=2` → `httpx-server 已关闭`；`instances.json` 两实例 `desiredState=stopped`；audit `instance.stop` success ≥2（实测 3 条，含此前停 inst3）；admin/proxy/tunnel 5 端口全部 IPv4+IPv6 重新绑定成功（`bind_any=true`）；metrics.db 4,096B/`1826b4fb…` → **118,784B/`e71e1594…`**（flush/增长/哈希改变）；日志文件含收到信号/实例停止/已关闭标记；tasklist PID 无残留，进程已退出不再 Running。 |
| **B：auto_resume 真实进程重启后运行中** | exit **0**，**0.629s**，helper rc0，stderr 0B | 将 A 的 dataDir 复制为 dataB（修改 server.json adminPort，恢复 instances.json 两实例 `desiredState=running`，保留轮换后的新 token）后启动 release server：0.524s health；后台 auto_resume 使两实例 `running`（login 后轮询 0.008s 内见两实例 running）；启动真实 clients 重连成功 `connectedClients=1`，经 inst1 IPv4 `/ok` **200**、inst2 IPv6 `/ok` **200**；旧 token 启动 client 被拒 **exit 2**，新 token 成功（持久化生效）；再发 CTRL_C → exit0/0.629s、instances.json desired stopped、audit stop success（累计 5，含 A 的 2 次历史停止 + B 的 2 + inst3）、5 端口重绑全部成功。 |
| **C：auto_resume 启动竞态中立即发信号** | exit **0**，**0.432s**，helper rc0 | 复制 dataB→dataC，改 adminPort，两实例 `desiredState=running`；启动 release server 后 health 一就绪立即发 CTRL_C（auto_resume 正在启动监听）；stdout 可见 `收到退出信号，开始优雅关闭` 紧邻实例 `proxy stop requested`/`stopped`；两实例 desired stopped；5 端口全部重绑；无挂起/迟到 Running/残留。 |

- 预算：admin drain≤6s、实例并行停止≤10s 共享 deadline、metrics≤5s；A/B/C 总耗时 0.432–1.431s，stdout 实例并行关闭阶段 A=989ms（2 实例），均在预算内。另官方 `wp11_e2e` 的 `graceful_shutdown_gates_auto_resume_stops_instances_in_parallel_and_releases_ports` 真实进程测试通过（§2）。

## 5. 真实管理 API、实例生命周期、静态页面与回归

证据：`t111-e2e-results.json`（84/84 checks pass）、`t111-e2e-run.log`、`t111-metrics-inst1.json`/`t111-metrics-global.json`、`official-wp11-e2e-nocapture.log`。

- **静态/页面（真实 web/out）**：无认证 GET `/`、`/login`、`/instances`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans` 全部 **200 且响应体与 `web/out/*.html` 逐字节相等**（9342/9122/10102/9848/10098/9844/9846/9844B）；`Content-Type: text/html; charset=utf-8`；安全头 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer` 全存在；无任何 `Access-Control-*`；`OPTIONS /api/health` 非 200 且无 CORS。
- **RSC/静态资产**：`/instances/__next.!KGFwcCk.instances.__PAGE__.txt` 200 且与 `web/out/instances/__next.!KGFwcCk/instances/__PAGE__.txt` 逐字节相等（`text/plain; charset=utf-8`）；缺失 `/instances/__next.!KGFwcCk.missing.__PAGE__.txt` → **404**（22B，不回退 index.html）；`/instances/__next._tree.txt` 200 精确文件；`_next/static/chunks/*.js` 200 `text/javascript` + `Cache-Control: public, max-age=31536000, immutable`；`HEAD /` 200 空体。
- **401→403→405 与查询边界**：未认证 GET `/api/config`→401；未认证 DELETE `/api/config`→401 且无 `Allow`；未认证未知 API→401；已认证无 CSRF PATCH→403；Cookie+CSRF DELETE `/api/config`→**405 JSON** `Allow: GET,HEAD,PATCH`；已认证未知 API→404 JSON；公共 POST `/api/health`→405 `Allow: GET,HEAD`；空全局快照 `/api/metrics/snapshot`→200（buckets）；`/api/logs?limit=0`、`?limit=abc`→422。
- **实例 start/stop/connectedClients/持久化**：真实 API 创建 3 实例（201，返回 token）→ start 全部 `status.state=running`；真实 client 连接后轮询 `connectedClients=1`；停止 inst3 → `stopped/connectedClients=0`。
- **rotate token（运行中）**：POST `/api/instances/{idb}/token/rotate` 200，新 token != 旧；**旧 client 1.046s 内退出（exit 2）**、`connectedClients` 回到 0（≤2s 目标满足）；**用旧 token 新起 client 被拒 exit 2**；新 token 新 client 连接成功 `connectedClients=1`、经 inst2 IPv6 `/ok` 200；audit/log/server.log 文件搜索新旧 token 字符串 **0 命中**（不泄令牌）；`instances.json` 持久化新 token；重启 B 后新 token 自动恢复生效、旧 token 仍拒 exit 2。
- **DELETE 语义**：运行中 DELETE inst3 → **409** `INSTANCE_RUNNING`（details 实例运行中不能删除）；stop 后 DELETE → **204**；列表与 `instances.json` 均不再含 inst3；inst1/inst2 desiredState=running 持久化。
- **auto_resume**：见 §4-B（真实 release 进程 B 从 dataB 恢复，两实例 running、客户端重连、IPv4/IPv6 200、new token 生效）。
- **O-1 并发回归**：官方 `wp11_e2e` 的 `real_process_shared_topology_concurrency_restart_and_api_surface` 真实 debug 进程测试通过（`official-wp11-e2e-nocapture.log`；覆盖 `adminPort=P` vs create proxyPort=P 以及 adminPort=P2 vs patch instance proxyPort=P2 恰一成功另一 409 `PORT_CONFLICT`、两文件/重启一致）。本项由官方真实进程 E2E + verify 331 回归覆盖；TSE 独立自定义 E2E 未另重复该并发竞争，但共享实跑/重启/端口证据与官方测试一致（如实范围标注）。

## 6. 热生效/持久化与 IPv4/IPv6/mapped 边界

- **配置热生效（真实 PATCH）**：`PATCH /api/config {"logLevel":"debug","sessionTtlSeconds":120,"logRetentionDays":3,"metricsIntervalSeconds":2}` → 200；`values` 与 `effective` 均更新为 `logLevel=debug`、`sessionTtlSeconds=120`、`logRetentionDays=3`、`metricsIntervalSeconds=2`；`pendingRestart` 仍仅 `["adminBind","adminPort"]`（重启字段未混入热字段；applyMode 对应 hot/restart）；新登录 `Set-Cookie` 捕获 `Max-Age=120`（只影响后续新登录；既有会话继续可用）。
- **logLevel 实际生效/抑制**：切 debug 后 `/api/logs?level=debug&limit=100` 返回 **33 条**（可见 `level=debug`，如 `tunnel accept loop stopped`；API 层观测；文件 JSONL 该时刻 debug 0 条——不虚报文件 debug）；再切 `error` 后记录各日志文件大小、连续发 5 组 `/api/health` + `/` 请求并等待 0.8s，文件新增日志中 info/debug/warn **0 条**；恢复 `info` 200。说明日志级别由 tracing reload 真实生效。
- **metrics 通知/可观察**：`metricsIntervalSeconds=2` 经 PATCH 后 `effective=2`；实际等待后实例级 `/api/metrics/snapshot?instanceId=ida` 从启动初期未出周期数据的 404 变为 **200**（全局快照 200），包含新周期聚合；与 `ConfigStore` 热更新通知/metrics 周期刷新的真实可观察一致。**小时级 logRetentionDays/auditRetentionDays/metricsRetentionDays 清理未等待真机小时验证**（仅验证配置 values/effective 热更新，清理定时逻辑由已签 WP-04/WP-10 单测与代码覆盖；不宣称真机完成小时级清理）。
- **IPv4 / IPv6 / IPv4-mapped**：真实启动双栈实例：
  - inst1 `ipWhitelist=["127.0.0.1"]`：经 `https://127.0.0.1:P1/ok` → **200** `T111-TARGET-OK:GET:/ok`；经 `https://[::1]:P1/ok` → **403**（`Forbidden: IP not allowed`）→ 映射 IPv4 对端命中 IPv4 白名单而不误放行 ::1。
  - inst2 `ipWhitelist=[]`：`127.0.0.1` 与 `::1` 均 **200**。
  - 实例级 metrics snapshot `ips`：`{"ip":"127.0.0.1","requests":1,"blocked":0,"responseBytes":22,...}`、`{"ip":"::1","requests":0,"blocked":1,...}`；全局 metrics 同样分 IP；stdout 日志 `proxy access ... status=200 ... client_ip=127.0.0.1 blocked=false`、`::1 status=403 client_ip=::1 blocked=true`、inst2 `::1 status=200 client_ip=::1 blocked=false`；tunnel remote_ip 可见 `::ffff:127.0.0.1`（映射对端来源）。IPv4-mapped 对端命中 IPv4 白名单/来源统计/日志三方面实测成立（metrics 归一到 IPv4 127.0.0.1，日志 client_ip 127.0.0.1 / remote_ip ::ffff:127.0.0.1）。证据：`t111-metrics-inst1.json`、`t111-metrics-global.json`、`t111-e2e-results.json` observations、`e2e-logs/A-server.out.log`。

## 7. 回归/范围/未覆盖与结论

- **回归**：官方 `test --workspace` 331 passed（0 failed/ignored）覆盖全部既有 crate 测试；`verify.ps1` 4 baseline + 3 merged-stderr 回归通过；`smoke.ps1` 真实后端/前端/客户端链路 `SMOKE OK`；官方 `wp11_e2e` 2 个真实进程测试通过；TSE 独立 E2E 84/84 检查通过（静态页面/RSC/安全头/无 CORS、401/403/405、查询边界、配置热、sessionTtl、debug/error、token rotate/泄露检查、DELETE 409/204、IPv4/IPv6/whitelist/metrics/log、真实 CTRL_C_EVENT 关闭/在途/auto_resume/端口/审计/metrics 落盘）。**无新 findings；无 blocker/high/medium/low 回归。**
- **未覆盖/如实边界**：① O(1) 内存为代码结构复核 + 预算行为，未做 allocator/RSS 数值计量；② 声明 >64MiB 提前 413/有界关闭，不保证任意超大读完 JSON413；③ 小时级日志/审计/指标保留清理未真机等待（已签单测/代码 + 配置 effective 热更新佐证）；④ O-1 并发竞争由官方真实进程 wp11_e2e 覆盖，TSE 独立 E2E 未另写并发竞争（verification 结果引用官方测试日志）；⑤ 单机单次验证（Windows 11），未做跨机/长时稳定性/性能 SLA（与 WP-11 验收范围一致；t110 性能校准为独立探索性证据，不影响本功能结论）；⑥ 本记录不代签 PM，最终 Gate 待 PM 签 3。
- **TSE 签 2**：`passed`（WP-11 最终整机装配与完整管理 REST API，冻结快照 `c280bff6…` / server 34 文件 / web/out d6ca7513…）；可交 PM 最终签署并冻结最终 RC。

## 8. 证据索引与写文档后复核

- 证据目录：`new/docs/reviews/evidence/t111-wp11/`（31+ 文件，~0.42MB）：`snapshot-initial/final.{json,txt}`、`snapshot-compare.txt`、`snapshot-after-docs.*`、`toolchain-*.log`/`toolchain-results.json`/`parsed-tests.json`、`toolchain-tree-normal.txt`/`tree-parsed.txt`、`official-wp11-e2e-nocapture.log`、`t111_e2e.py`、`send_ctrl_c.py`、`t111-e2e-results.json`、`t111-e2e-run.log`、`t111-metrics-inst1.json`/`t111-metrics-global.json`、`e2e-logs/{A,B,C}-server.{out,err}.log`、`origin-guard-final.{json,log}`、`evidence-sha256.txt`。
- 本记录：`new/docs/reviews/wp11-server-assembly-tse-verification.md`；`review-log.md` 仅追加 t111 任务评审行与变更记录。
- 写本记录与 review-log 后对 frozen 39 项 + web/out 再复核（2026-12-21T16:08:52+08:00，`snapshot-after-docs.json/.txt`）：**39 项 changedVsInitial=[]、changedVsFinal=[]、missing=[]；web/out 65 文件/1,087,962B 清单与初始逐项一致，aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` 相同；origin HEAD `d64ae14…`、status/diff 空；java/httpx 进程 count=0**。未改动任何被验文件；本记录/review-log 哈希见 `evidence/t111-wp11/tse-result-provenance.json`、`artifacts-written-sha256.txt`。

## 9. PM 最终签署（签 3）与最终 RC 冻结

- **PM 独立只读复核（2026-12-21T16:24:42+08:00）**：按 `evidence/t111-wp11/snapshot-final.txt` 对 39 项冻结对象（`crates/httpx-server/**` 34 文件 + 根 `Cargo.toml`/`Cargo.lock` + `scripts/smoke.ps1`/`scripts/verify.ps1` + 根 `README.md`）逐一 `Get-FileHash -Algorithm SHA256` 并核对字节数 → **39/39 一致（ok=39 / bad=0 / missing=0）**。关键核对：根 `Cargo.toml` 4,214B/`e9e5cf776733c48e9185246a0629d73974eb11fe99b38fa52f7bbe57ef0305a1`；根 `Cargo.lock` 56,651B/`533503b79db490697f12211d914b6068dc70e810a00a911782817bda65595322`；README 38,328B/`5971dd3c1fecbdd660a178d00cdbe82afcfc2669cb6eb74df5b1e681933beae1`；`scripts/smoke.ps1` 9,207B/`ac9ffefa66d63d090113deda22d8fd87c836a030be55ffa1569142a330d00c26`；`scripts/verify.ps1` 7,387B/`2088a43f7e8e84795d32ea82d230265506455514f5e6a5de1224c19c0ec7fa35`；`crates/httpx-server/src/admin/router.rs` 29,389B/`7bd56c6c351664d81660e8d119fb34a80a9d2e37e41049a015c93be5287321b9`；`crates/httpx-server/tests/wp11_e2e.rs` 32,693B/`0f73d6e097b311d9b6648333eab2bf7b8460a90821ad1c76489fb9931a33defd`。
- **Web 静态产物独立复核**：PM 按相对路径排序、逐文件 `sha256 + 两个空格 + size + 两个空格 + relpath + \n` 重新计算 `web/out` → **65 files / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`**，与 TSE 记录一致。
- **构建产物/origin**：`target/release/httpx-server.exe` 9,878,528B、mtime 15:09:25、SHA-256 `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；`target/release/httpx-client.exe` 5,801,984B、mtime 13:10:34、SHA-256 `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`；`origin` HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、`status --porcelain` 0 行，前后一致。
- **三签汇总**：SE t109 `pass`（签 1，round 3；F-103-01 medium closed；t101 F-01/F-02/F-03/F-04/F-05 全部 closed；无新 findings/回归）+ TSE t111 `passed`（签 2；attempt 2 复核产物一致后完成；无新 findings/回归；331 tests、release build、smoke、verify、fmt/check/clippy/doc/tree 全过；独立真机 E2E 84/84）→ **PM `approved`（签 3，2026-12-21 16:26 +08:00）；WP-11 Gate PASSED（三签齐全）**。t111 attempt 1 的失败仅为最后一次 update_task 参数过大触发工具错误，不是产品/证据失败；attempt 2 已复核报告 22,996B/`0419a1c6…`、review-log、39 文件证据及快照未变，证据沿用有效。
- **最终 RC 冻结**：WP-11 最终整机装配冻结对象为上述 server 34 文件 + 根清单 + scripts + README + `web/out` 65 文件，release 二进制以 `c280bff6…`/`7a05a699…` 为准。接受 TSE §7 边界：O(1) 内存为结构/预算行为证据（未做 allocator/RSS 数值计量）；声明 >64MiB 按设计提前 413/有界关闭、不保证任意超大读完 JSON；小时级保留清理未真机等待（单测/代码+配置 effective 热更新佐证）；O-1 并发竞争由官方真实进程 wp11_e2e 覆盖；单机单次功能验证，非性能 SLA；性能探索性数据以 t110 为参考、不作最终性能承诺。
- **与最终项目验收的边界**：本签署确认 WP-11 整机装配+完整管理 REST API 的三签完成并冻结最终 RC，**不等于整个项目最终验收通过**。后续仍必须完成：真实浏览器/管理 UI E2E 与 QA-AUTH/QA-PROXY 全套、真实旧 Java 对比最终执行（WP-TSE-JAVADIFF 阶段 C，在本次冻结 RC 上重跑 45 例、无 REGRESSION/NOT_RUN/BLOCKED 并出正式报告）、Docker 隔离网段真实运行、TSE 汇总与最终三签终验；任何后续变化须重新受控记录。
- PM 仅更新本验证记录与 `review-log.md` 索引；未改任何实现、测试、脚本、配置、根清单、web、文档契约或 origin。历史 t101/t103/t108/t109/t111-1 与旧性能/预跑记录均保留不改写。

*TSE 独立验证（签 2）— WP-11 最终整机装配；候选冻结快照无漂移、工具链/真实进程/E2E 全过；无新 findings/回归。PM 最终签署（签 3）：approved（2026-12-21 16:26 +08:00，WP-11 Gate PASSED，最终 RC 冻结；项目最终验收仍待 Java 最终对比、QA、Docker 与终验）。*
