# TSE 验证记录 — WP-07 `httpx-client` 二进制（SE t89 round 1 pass 快照；签 2）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-07 `httpx-client` 无界面隧道客户端二进制**：CLI（仅服务端/token/TLS/日志等参数，无目标参数）、脱敏日志、TLS 校验/CA/insecure、连接-认证-运行、退避重连、信号退出（Ctrl+C / Windows CTRL_BREAK / Unix SIGTERM）、退出码映射（owner：backend-core） |
| 轨迹 | `t72` 实现（attempt 2）→ **`t89` SE round 1 `verdict=pass`**（无 findings；可进入 TSE；[`wp07-httpx-client-r1.md`](wp07-httpx-client-r1.md)）→ **`t91` TSE 独立验证（本记录；attempt 1，attempt_id `2d6b6706-a73a-4855-a204-d7864d992832`）** → **PM 最终签署（签 3，`approved`；2026-12-21 11:16 +08:00）** |
| SE 评审（签 1） | [`wp07-httpx-client-r1.md`](wp07-httpx-client-r1.md)（mtime 11:03:22）：**`verdict=pass`**，无 blocker/high/medium/low findings；SE 独立复跑 15 passed、build exe 9,789,952B、check/fmt -p/clippy/doc exit 0、tree 260 行无 reqwest/aws-lc/openssl/native-tls；PowerShell 5.1 包络对预期 exit4 的最后命令返回 1 的解释经 SE 复核属包装器语义、非二进制缺陷；提示 TSE 补真实 server+client E2E |
| 被验证快照（5 文件；相对 t72 未变） | `Cargo.toml` **957 B** `d860af9def1985d0…`（mtime 10:45:00）；`src/cli.rs` **22,280 B** `35693c386d627a88…`（508 行，10:49:47）；`src/logging.rs` **7,336 B** `a0778641008cbfc8…`（186 行，10:46:27）；`src/lib.rs` **29,505 B** `ba0a3816aafa0359…`（652 行，10:50:50）；`src/main.rs` **3,432 B** `b88d5765b5b389d9…`（87 行，10:50:13）。完整 64 位 SHA-256/大小/mtime 见 `evidence/t91-wp07/snapshot-sha256.txt` |
| 快照冻结 | **5/5 哈希/大小与 t89 记录一致**；全部 mtime ≤10:50:50 **早于 t89 记录 mtime 11:03:22（无 t89 后未复审改动）**；`crates/httpx-client` 递归仅 5 文件；初始 11:06:21、最终 11:10:32 复核 5/5 未变（changed=[] missing=[]；`post-snapshot.txt`）；TSE 未改实现/测试/配置/Cargo.lock/root Cargo.toml/scripts/origin |
| 依赖/清单/锁上下文 | 根 `Cargo.toml` 4,757 B/`1918f5735c845693…`（mtime 22:40:03）未变；`crates/httpx-client/Cargo.toml` 957 B/`d860af9def1985d0…`（10:45:00）未变：**直接依赖仅** chrono/clap/tokio/tokio-rustls/tokio-util/tracing/tracing-subscriber（workspace 继承）+ 内部 httpx-tls、httpx-tunnel；**直接不依赖** proxy/server/metrics（`tree -p httpx-client -e normal --prefix none` 的传递闭包因 httpx-tunnel 含 httpx-metrics/proto/types 等，属正常传递依赖，无 httpx-proxy/httpx-server 节点）；无 reqwest/aws-lc/openssl/native-tls。根 `Cargo.lock` **56,635 B/239 包/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`**（mtime 10:45:18；与 SE t89/t86 记录一致；含 httpx-client→httpx-tls/httpx-tunnel 依赖边与并行 WP-09 server 依赖，cargo 自动解析、非手改）；TSE 未改 lock/manifest（`lock-context.txt`） |
| `origin` | 前后 status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`） |
| 证据目录 | [`evidence/t91-wp07/`](evidence/t91-wp07/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`lock-context.txt`、`context-at-start.txt`、`context-at-end.txt`、`results.txt`、`01-test.*`、`02-build.*`、`03-check-all-targets.*`、`04-fmt-crate.*`、`04b-fmt-all.*`、`05-clippy.*`、`06-doc.*`、`07-tree-normal.stdout.log`、`analysis-cli.txt`、`cli-checks.json`、`cli-checks.txt`、`source-read-01-client-runtime.txt`、`source-read-02-scan-runtime.txt`、`e2e/run_e2e.py`、`e2e/certs/{ca.pem,server.crt,server.key}`、`e2e/run-A-systemroot/**`、`e2e/run-B-tlsca/**`、`e2e/run-C-insecure/**`、`e2e/run-C2-log-error/**`、`e2e/run-D-short15/**`、`e2e/run-D-long129/**`、`e2e/run-E-authwait/**`、`e2e-run.txt`、`e2e-results.json`、`send_ctrl_c.py`（备用真实 Ctrl+C helper，CTRL_BREAK 路径已足够）、`final-check.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态

| 签位 | 结论 | 说明 |
|---|---|---|
| SE（t89，签 1） | **pass** | [`wp07-httpx-client-r1.md`](wp07-httpx-client-r1.md)：round 1，无 findings；可进入 TSE |
| TSE（t91，签 2） | **passed** | 快照 5/5 匹配 t89、无 t89 后改动；独立复跑 **15 passed**（CLI 6 + logging 4 + lib 5），build/check/fmt -p/fmt --all/clippy/doc/tree exit 0；直接 CLI **11/11** 真实退出码；真实进程 E2E **17/17 checks PASS**（真实 httpx-client.exe + 本地真实 TLS 端点 + 真实 CTRL_BREAK_EVENT）；范围限制见 §5 |
| PM（签 3） | **approved（签 3）** | 2026-12-21 11:16 +08:00；PM 独立只读复核 5/5 哈希与大小一致、origin CLEAN、exe 与锁上下文一致（见 §7）；无 blocker/high/medium/low findings，**Gate PASSED（WP-07 三签齐全）**。完整真实 WP-11 server+client 联调留待 WP-11/QA（本签 3 为二进制级验证 + 纯函数单测 + 代码/依赖复核） |

## 1. 独立复跑（`D:\proxy\new`；证据 `results.txt`、各日志）

| 序 | 命令 | 退出码 | 实测结果 |
|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-client` | **0** | 30.2s（含等待 build lock/重编译；Finished test 27.51s）；unittests src\lib.rs **15 passed**（CLI 6 + logging 4 + lib 5：`cli::tests::{clap_definition_is_valid_and_parses_defaults, token_resolution_prefers_cli_and_falls_back_to_env, help_lists_all_options_and_has_no_target_parameters, missing_required_unknown_target_and_invalid_values_exit_4, short_or_overlong_token_is_classified_as_auth_rejected_not_usage, client_id_and_host_validation}`、`logging::tests::{redact_token_replaces_every_full_occurrence_and_handles_empty_token, redacting_writer_buffers_lines_and_removes_token_split_across_writes, redacting_writer_flushes_unterminated_tail_on_drop, utc_millis_timer_formats_rfc3339_like_utc_with_millis}`、`tests::{backoff_sequence_matches_contract_and_resets, reject_and_run_error_mapping_matches_exit_codes_and_retry_policy, tls_handshake_classification_maps_certificate_errors_to_exit_3_and_network_to_retry, prepare_connector_maps_bad_ca_and_bad_host_to_usage_errors, run_client_loop_exits_zero_immediately_when_shutdown_already_cancelled}`）+ src\main.rs 0 + Doc-tests 0 = **15 passed, 0 failed, 0 ignored**；无 warning/error |
| 02 | `scripts\cargo.ps1 build -p httpx-client` | **0** | 1.0s（Finished dev 0.37s，缓存命中）；`target\debug\httpx-client.exe` **9,789,952 B**、mtime 10:51:22、sha256 `8b17fb6d8826e0959bd1325d7e65f2761a8780f3288d99db79eb325ae208dc33`（与 SE t89 的 size/构建一致；E2E 使用的即此 exe） |
| 03 | `scripts\cargo.ps1 check -p httpx-client --all-targets` | **0** | 1.0s（Finished dev 0.46s）；无 warning/error |
| 04 | `scripts\cargo.ps1 fmt -p httpx-client -- --check` | **0** | 1.1s；stdout/stderr 空（无 diff） |
| 04b | `scripts\cargo.ps1 fmt --all -- --check` | **0** | 1.5s；全工作区无 diff（当前整合窗口干净） |
| 05 | `scripts\cargo.ps1 clippy -p httpx-client --all-targets -- -D warnings` | **0** | 1.6s；Finished dev 0.70s；0 warning/0 error |
| 06 | `RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps -p httpx-client` | **0** | 1.3s；Generated `target\doc\httpx_client\index.html`；无 warning/error |
| 07 | `scripts\cargo.ps1 tree -p httpx-client -e normal --prefix none` | **0** | 0.8s；**260 行**（与 SE t89 一致）；reqwest 0、aws-lc 0、openssl 0、native-tls 0；schannel 1（仅经 rustls-native-certs→httpx-tls 加载系统根）、ring/rustls-webpki 为 rustls 依赖；**无 httpx-proxy/httpx-server**（传递闭包含 httpx-tunnel/httpx-tls/httpx-metrics/httpx-proto/types，其中 httpx-metrics 系 httpx-tunnel 依赖，非 client 直接依赖） |

## 2. 直接 CLI 复跑（真实退出码；`cli-checks.json`/`cli-checks.txt`）

- 方法：Python `subprocess.run([httpx-client.exe, ...], capture_output=True)` 直接取进程 returncode（不经过 PowerShell 5.1 包络，不复现其最后命令 exit4→1 的 quirk）。
- 结果 **11/11 通过**（exit 与预期一致，且输出不含配置令牌；无子进程残留）：

| 用例 | 预期 | 实测 exit | 关键输出/说明 |
|---|---|---|---|
| `--help` | 0 | **0** | stdout 帮助（含“目标由服务端下发”说明），无 stderr |
| `--version` | 0 | **0** | `httpx-client 0.1.0` |
| 无参数 | 4 | **4** | stderr clap 缺必填参数 |
| 未知 `--target http://evil.example`（带有效 token） | 4 | **4** | stderr `unexpected argument '--target' found`；token 不在 out/err |
| `--server-port 0`（带有效 token） | 4 | **4** | stderr `端口必须在 1-65535 之间` |
| `--log-level verbose`（带有效 token） | 4 | **4** | stderr invalid value 'verbose'；token 不在输出 |
| 短令牌 15 字节（env，<16） | 2 | **2** | stdout ERROR 行 `令牌被拒绝：令牌格式无效（长度须为 16-128 字节） exit_code=2`；无网络连接（见 §3-D） |
| 超长令牌 129 字节（env，>128） | 2 | **2** | 同上；错误不泄漏令牌值 |
| 缺 CA 文件（`--tls-ca` 指向不存在路径，带有效 token） | 4 | **4** | stdout ERROR `初始化失败，客户端退出 exit_code=4 reason=...无法读取自定义 CA 文件...`；stderr 仅 Usage 行；无 token |
| 非法 host `bad host!`（带有效 token） | 4 | **4** | stderr `参数错误：非法 --server-host: 主机名 "bad host!" 不能用作 TLS 服务器名...`；无 token |
| `--client-id` 65 字节（带有效 token） | 4 | **4** | stderr `参数错误：--client-id 超过 64 字节上限（实际 65 字节）`；无 token |

- 说明：短令牌首次试验用 18 字节字符串（在合法 16–128 范围内）导致客户端进入真实连接/重试并被 10s timeout 终止——属 TSE 用例数据错误，非产品缺陷；改为 15 字节后 exit 2 通过；超时子进程已终止，最终无 `httpx-client.exe` 残留（见 §3-G）。

## 3. 真实进程 E2E（真实 `httpx-client.exe`；`e2e/run_e2e.py`，最终 exit 0、15.0s、**17/17 checks PASS**；`e2e-results.json`、`e2e-run.txt`）

- 环境：本地真实 TLS 服务端（Python `ssl` + TSE 用 `cryptography 51.0.1` 生成的测试 CA + 服务器证书：CA `TSE t91 Test CA`（CA:TRUE）、leaf SAN `DNS localhost / IP 127.0.0.1 / ::1`）；真实客户端 `target\debug\httpx-client.exe`（9,789,952 B、sha256 `8b17fb6d…`、mtime 10:51:22）；每个场景独立临时工作目录 `e2e/run-*`（仅 stdout.log/stderr.log，结束后额外文件清单均为空）；有效令牌经环境变量 `HTTPPROXY_TUNNEL_TOKEN=TULPATOKEN0123456789ABCDEF` 传入（不暴露于命令行）；信号统一用 `os.kill(pid, signal.CTRL_BREAK_EVENT)` 对 `CREATE_NEW_PROCESS_GROUP` 子进程投递**真实 Windows CTRL_BREAK_EVENT**（非 Force）。
- **A. 系统根不信任测试 CA → exit 3，无令牌**（`run-A-systemroot`）：`--server-host localhost --server-port <TLS端口>`，默认系统根 → 进程 10s 内 **exit 3**；stdout 末行 `ERROR 不可重试错误，客户端退出 exit_code=3 reason=TLS 证书或主机名校验失败: invalid peer certificate: UnknownIssuer`；服务端 tls_ok=0、tls_errors=1（握手被客户端校验拒绝）；无 token、stderr 空、无文件；全部日志符合 UTC 毫秒格式。
- **B. `--tls-ca` + `--server-host localhost` → 真实 TLS 握手完成**（`run-B-tlsca`）：`--tls-ca e2e/certs/ca.pem --client-id tse-tlsca-01 --log-level info`；客户端日志出现 `INFO TLS 握手完成 server_host=localhost server_port=7540`；服务端记录 **tls_ok=1、TLSv1.3** 且收到 **59 字节**（客户端已发送 CLIENT_HELLO）；服务端随后关闭连接 → 客户端 `WARN 第 1 次退避重试（1 秒后重连） reason=认证握手 I/O 错误: peer closed connection without sending TLS close_notify ... retry_attempt=1 delay_secs=1`；在退避等待中投递真实 `CTRL_BREAK_EVENT` → **exit 0、0.015s 退出**，日志 `INFO 退避等待期间收到退出信号，正常退出 exit_code=0`；无 token/无文件/格式正确。
- **C. `--insecure` 对未监听端口 127.0.0.1:1 存活/首行 WARN/退避 1s→2s**（`run-C-insecure`，额外设 `RUST_LOG=trace` 验证不被读取——输出仍仅 info/warn）：确认 127.0.0.1:1 拒绝连接；客户端持续存活（第 1、2 次退避后均 `poll() is None`）；**首行** `2026-12-21T03:09:42.864Z  WARN 已跳过服务端证书校验（不安全，仅用于测试）`；`WARN 第 1 次退避重试（1 秒后重连） reason=TCP 连接失败: 由于目标计算机积极拒绝，无法连接。 (os error 10061) retry_attempt=1 delay_secs=1`；约 3s 后 `WARN 第 2 次退避重试（2 秒后重连） ... retry_attempt=2 delay_secs=2`；7 行日志全部匹配 `^YYYY-MM-DDTHH:MM:SS.mmmZ\s+(TRACE|DEBUG|INFO|WARN|ERROR)\s+`；运行中 `netstat -ano -p tcp` 按 pid 过滤 **无 LISTENING 行**（不监听端口）；无文件、无 token；退避等待中真实 CTRL_BREAK_EVENT → **exit 0、0.023s**，`INFO 退避等待期间收到退出信号，正常退出 exit_code=0`。
- **C2. `--log-level error` 抑制 WARN/INFO**（`run-C2-log-error`）：`--insecure --log-level error` 对 127.0.0.1:1；运行 0.9s 后仍存活，stdout **为空**（WARN insecure 与 INFO 均被抑制）；真实 CTRL_BREAK_EVENT → exit 0；无 token。
- **D. 短令牌（15B）/超长令牌（129B）→ exit 2、不建立 TCP/不发认证帧、不泄令牌**（`run-D-short15`、`run-D-long129`）：各在随机空闲端口起监听 socket；客户端 env token=<short/long>；两者均 **exit 2**（约 0.034s），监听端 **accept 成功 0 次**（无 TCP 连接，更无 CLIENT_HELLO/认证帧）；stdout 仅 `ERROR 令牌被拒绝：令牌格式无效（长度须为 16-128 字节） exit_code=2`，令牌值不出现在 stdout/stderr；无文件；格式正确。
- **E. 认证等待中真实 CTRL_BREAK_EVENT → exit 0 及时**（`run-E-authwait`）：本地 TLS 服务端接受 TLS 后读取但**不回复**（hold）；客户端 `--tls-ca ca.pem --server-host localhost` 日志 `INFO TLS 握手完成`，服务端收到 **62 字节**（CLIENT_HELLO）并置位 auth_waiting；0.3s 后客户端仍存活且日志无“认证成功”（处于认证等待）；投递真实 `CTRL_BREAK_EVENT` → **exit 0、0.014s**，日志 `INFO 收到退出信号，正常退出 exit_code=0`；无 token/无文件/格式正确；服务端连接在 stop 后退出。
- **F. 全场景日志安全**：所有场景 stdout 中不出现有效令牌、短/长测试令牌（长令牌 129 个 `L` 未出现）、`Authorization:`、`Cookie:`、`HTTPPROXY_TUNNEL_TOKEN=`；日志仅启动/连接/TLS/认证/退避/退出事件，无请求体/响应体/凭据输出。每个场景运行目录额外文件清单均为 `[]`（不写配置/状态文件）。
- **G. 无残留**：全部场景结束后 `tasklist /FI "IMAGENAME eq httpx-client.exe"` 无匹配进程；信号路径均在毫秒级退出 0（B 0.015s、C 0.023s、E 0.014s；C2 rc0）。

## 4. 代码/风险复核（摘要）

- **CLI（cli.rs，生产 275 行）**：仅契约 7 选项（`--server-host` 必填、`--server-port` u16 且拒 0、`--token`、`--tls-ca`、`--insecure`、`--client-id`、`--log-level` trace..error 默认 info）+ `--help/--version`，**无 target 参数**；`parse_cli` 使用 `try_parse_from`：DisplayHelp/Version→exit 0，其余错误→exit 4（不走 clap 自动 exit）；`resolve_token` CLI 优先/空拒/回退 env/缺失→usage 4，错误不回显令牌；host 校验（含 IPv6 方括号规范化）、client-id ≤64 字节可打印 ASCII；token 非空长度 16–128 校验（短/长 → main exit 2 不连接）；`Debug` token="***"。直接 CLI 11 项与单元测试 6 项一致。
- **日志（logging.rs，生产 130 行）**：`UtcMillisTimer` 输出 `%Y-%m-%dT%H:%M:%S%.3fZ`；`with_target(false)/with_ansi(false)`、固定 `--log-level` 不读 env；`RedactingWriter` 按完整行缓冲、跨多次 write 拼接、`redact_token` 每次完整出现替换为 `***`、空 token 不替换，flush/Drop 刷出残余（4 个单测通过）。真实 E2E 全场景确认 UTC 毫秒+Z/级别/事件格式与 `--log-level error` 生效、无令牌泄漏、无文件写入。
- **主流程（main.rs 93 行）**：parse→from_cli（错误 eprintln 无令牌）→init_logging（错误 eprintln）→`--insecure` 时 WARN `INSECURE_WARNING`→token 长度校验（非法直接 `error!(exit_code=2,...)` 并 exit 2，不 prepare_connector/不连接）→`prepare_connector`（错误按 Usage4/Fatal1）→spawn 信号任务（Ctrl+C/SIGTERM/CTRL_BREAK→shutdown.cancel）→info 启动字段（version/host/port/client_id/log_level/insecure）→run_client_loop→ExitCode。E2E 验证顺序与退出码。
- **重连/分类（lib.rs，生产 487 行）**：`BACKOFF_SECONDS=[1,2,4,8,16,30]`（末项持续 30s；`reset` 回首项）；`classify_tls_handshake_error`：证书/主机名校验失败→Fatal 3（rustls 错误文本关键词，本机实测 `UnknownIssuer` 命中），其他 InvalidData→Fatal 1，网络类→Retryable；`classify_reject_code`：AUTH_FAILED→2、INSTANCE_UNAVAILABLE→Retryable、其他→Fatal 1；`classify_handshake_error`：Rejected 走 reject、Timeout/Io→Retryable、Protocol→Fatal 1、Cancelled→Shutdown；`classify_run_error`：Shutdown→Shutdown、Disconnected→Retryable(authenticated=true)、Protocol→Fatal 1；`run_client_loop` 遇可重试：若 authenticated 先 `backoff.reset()`；认证成功处 `backoff.reset()`；退避等待 `select!` 响应 shutdown 并记录“退避等待期间收到退出信号，正常退出 exit_code=0”；连接/TLS/认证阶段所有 `select!` 均可被 shutdown 打断并 drop 流。真实 E2E 验证了 TCP 失败退避 1s→2s、TLS 后 EOF 退避 1s、退避/认证等待中 CTRL_BREAK 毫秒级 exit 0。
- **静态扫描（生产源码，排除 cfg(test)/注释）**：cli.rs 生产 275 行（cfg(test) L276+）、logging.rs 130 行（cfg(test) L131+）、lib.rs 487 行（cfg(test) L488+）、main.rs 93 行：TODO/FIXME/todo!/unimplemented!/dbg!/println! 0；`.unwrap()/.expect(/panic!(` 0；`#[allow]` 0；非注释 unsafe 0（仅 `lib.rs:26 #![forbid(unsafe_code)]`；`#![warn(missing_docs)]`）；`eprintln!` 仅 main.rs 3 处（参数错误/用法提示/日志初始化失败，均不含令牌）属既有错误输出，非占位。

## 5. 观察项与范围限制（非阻断）

- **O-1（范围限制，重要）**：完整 **WP-11 整机 `httpx-server` + 实例管理 + 隧道路由未就绪**（WP-08 t83 failed 漂移待重验；WP-09 t87 修复 completed、t88 SE 评审 in progress；WP-10/11 未完成）。本次签 2 依据为：真实 `httpx-client.exe` 对**本地真实 TLS 端点**（TSE 生成 CA/证书）的真实进程 E2E（17 项）+ 15 项单元测试 + 直接 CLI 真实退出码 11 项 + 代码/静态/依赖复核。**未执行/未宣称通过**的真实 server+client 场景：`AUTH_FAILED→2`、`BAD_VERSION/PROTOCOL_ERROR/INTERNAL→1`、`INSTANCE_UNAVAILABLE→退避` 的 service 端下发拒绝帧路径、**认证成功后**断连退避重置/服务端 stop/restart、真实隧道会话内转发与连接 `accept_tunnel` 认证成功路径——留待 WP-11/QA 在完整真实 server 上验证；本次本地 TLS 端点在 TLS 后会关闭/挂起，不回复 HPX3 帧，客户端认证后运行路径由单测与代码核对覆盖而非真实端到端。不得把本记录解读为完整真实 server+client 联调已通过。
- **O-2（SE 观察项核对）**：① clap 对非法值会回显输入（如 `verbose`、`0`）；正常 `--token`/help/version/参数错误输出不含 token（本次 11 CLI 用例验证）；但 `--token` 在命令行仍对本机进程列表可见，E2E 使用环境变量 `HTTPPROXY_TUNNEL_TOKEN`（推荐方式）。② `--insecure` 为 WARN（默认 info 可见；`--log-level error` 隐藏）——实测首行 WARN 与 C2 抑制均符合。③ TLS 证书失败识别依赖 rustls 错误文本关键词（`UnknownIssuer` 实测命中 exit 3）——rustls 升级时需回归。④ 单元测试仅纯函数 15 项，真实进程行为由本次 E2E 补充；但完整认证/隧道运行路径仍待 WP-11。⑤ 本次测试令牌为环境变量注入，未在 stdout/日志/文件中出现；测试用短/长令牌也未出现。
- **O-3（E2E 用例迭代）**：TSE 直接 CLI 首次短令牌误用 18 字节（合法范围）导致真实连接超时，已改 15 字节并验证 exit 2；超时子进程被终止，最终无残留（G 通过）；非产品缺陷。E2E 首次运行即 17/17 PASS，无产品改动。
- **O-4（锁/清单）**：根 `Cargo.toml` 与 `crates/httpx-client/Cargo.toml` 未变；根 `Cargo.lock` 56,635B/239/`5bf48052…`（10:45:18）与 SE t89 一致，含 client 新依赖边与 WP-09 server 依赖（cargo 自动解析），非手改、不属 5 文件快照；TSE 未编辑。
- **O-5（review-log）**：他人既有行原生 `|` 列数异常非 t91 引入未改；t91 行（9 列）与 t91 变更记录条目（3 列）校验正确。

## 6. 结论与交付

- **TSE 独立验证结论：`passed`（签 2）**。WP-07 `httpx-client` t89 快照 5/5 匹配、无 t89 后未复审改动；独立复跑 **15 passed**（CLI 6 + logging 4 + lib 5，与 t72/t89 预期一致），build/check/fmt -p/fmt --all/clippy（-D warnings）/doc（-D warnings）均 exit 0，tree 260 行无 reqwest/aws-lc/openssl/native-tls、无 httpx-proxy/httpx-server 直接/树依赖；直接 CLI **11/11** 真实退出码正确且不泄令牌；真实进程 E2E **17/17 PASS**（真实 `httpx-client.exe`：默认系统根自签→exit 3 无令牌；`--tls-ca`+localhost 真实 TLSv1.3 握手完成并发送 CLIENT_HELLO；EOF/拒连退避 1s→2s、首行 WARN insecure、`--log-level error` 抑制；短 15B/长 129B 令牌→exit 2 且 0 TCP 连接、无认证帧、无令牌；真实 CTRL_BREAK_EVENT 在退避与认证等待中均毫秒级 exit 0；UTC 毫秒+Z/级别格式、无文件写入、无监听端口、无 token/Authorization/Cookie/body、无残留进程）；生产源码静态扫描通过；无阻断/新 findings。
- **范围**：签 2 为 WP-07 二进制级验证（真实客户端进程 + 本地真实 TLS 端点）；**完整真实 WP-11 server+client（拒绝码 AUTH_FAILED/BAD_VERSION/PROTOCOL_ERROR/INTERNAL/INSTANCE_UNAVAILABLE、认证后断连重置、stop/restart、真实隧道转发）留待 WP-11/QA**（O-1），不声称这些场景已通过；不代表 WP-08/09/10/11 或最终验收通过。
- TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t91-wp07/**`，含 evidence-only E2E 脚本/测试证书/运行日志）；未改 `crates/httpx-client/**`（5/5 最终未变）、配置/Cargo.lock/root Cargo.toml/scripts/origin；未代签 SE/PM；PM 最终签署（签 3）pending。
- 交付：`new/docs/reviews/wp07-httpx-client-tse-verification.md`、`new/docs/reviews/review-log.md`（新增 t91 行与变更记录）、`new/docs/reviews/evidence/t91-wp07/**`。

## 7. PM 最终签署（签 3）

- **PM 独立只读复核（2026-12-21T11:14:48+08:00）**：按 `evidence/t91-wp07/snapshot-sha256.txt` 对 5 个 WP-07 文件逐一 `Get-FileHash -Algorithm SHA256` 并核对字节数 → **ok=5 / bad=0 / missing=0**：`crates/httpx-client/Cargo.toml` 957B/`d860af9d…`、`src/cli.rs` 22,280B/`35693c38…`、`src/logging.rs` 7,336B/`a0778641…`、`src/lib.rs` 29,505B/`ba0a3816…`、`src/main.rs` 3,432B/`b88d5765…`。额外只读核对：`origin` HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、`status --porcelain` 0 行；根 `Cargo.lock` 56,635B/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`；`target\debug\httpx-client.exe` 9,789,952B、mtime 10:51:22、SHA-256 `8b17fb6d8826e0959bd1325d7e65f2761a8780f3288d99db79eb325ae208dc33`，与 SE t89 / TSE t91 记录一致。
- **三签汇总**：SE t89 `pass`（签 1）+ TSE t91 `passed`（签 2）+ PM `approved`（签 3，2026-12-21 11:16 +08:00）；无 blocker/high/medium/low findings；**WP-07 Gate PASSED（三签齐全）**。
- **范围确认**：本签署仅认证 `httpx-client` 5 文件冻结快照的二进制级实现（真实客户端进程 + 本地真实 TLS 端点 17/17、直接 CLI 11/11、15 单测与工具链）；不表示完整真实 WP-11 server+client 已联调通过；§5 O-1 所列拒绝码下发/认证后断连重置/stop-restart/真实隧道转发继续由 WP-11 与 QA 在完整真实服务端上验证。
- PM 仅更新本验证记录与 `review-log.md` 索引；未改实现、测试、配置、根 Cargo.toml/Cargo.lock、scripts 或 origin。

*TSE 验证记录 · WP-07 `httpx-client` 二进制 · TSE 签 2：passed · 2026-12-21 · t91 attempt 1（attempt_id 2d6b6706-a73a-4855-a204-d7864d992832）· PM 签 3：approved（2026-12-21 11:16 +08:00，Gate PASSED）· 仅二进制级真实进程 + 本地 TLS 端点；完整真实 WP-11 server+client 联调留待 WP-11/QA*