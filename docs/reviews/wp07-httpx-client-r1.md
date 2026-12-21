# Review Record — t89 · WP-07 `httpx-client` 二进制 SE 评审 · round 1

| 项 | 内容 |
|---|---|
| 被评任务 | `t72` WP-07 `httpx-client`（owner：backend-core，status=completed，attempt 2；仅改 `new/crates/httpx-client/**` 5 文件 + Cargo.lock 自动依赖边） |
| 评审任务 | `t89` review round 1（kind=review；reviewer：SE；attempt `cfbbd7f1-0d6a-4406-8984-e5971c1132ac`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，11:00–11:12） |
| 适用门禁 | `quality-gate.md` v1.0；architecture §9.6、config.md §6、WBS WP-07、requirements R-52/R-53/R-60/R-61/R-65 等 |
| 被评快照（5 文件；评审期间哈希未变） | `Cargo.toml` **957B `d860af9def1985d0…`**（依赖仅 chrono/clap/tokio/tokio-rustls/tokio-util/tracing/tracing-subscriber（均 workspace=true）+ 内部 httpx-tls/httpx-tunnel；不依赖 proxy/server/metrics；未改根 Cargo.toml）；`src/cli.rs` **22,280B `35693c386d627a88…`**（508 行）；`src/logging.rs` **7,336B `a0778641008cbfc8…`**（186 行）；`src/lib.rs` **29,505B `ba0a3816aafa0359…`**（652 行）；`src/main.rs` **3,432B `b88d5765b5b389d9…`**（87 行）。共享 `Cargo.lock` **56,635B/239 name/`5bf4805269f3…`**（与 t86/t75 时一致；含 httpx-client 对 httpx-tls/httpx-tunnel 的新增依赖边，cargo 自动解析）；root `Cargo.toml` 4,757B/`1918f5735c845693…` 未变；`origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/`，未改实现/测试/依赖/origin |

## 1. 结论

- **SE review（round 1）：`verdict = pass`（签 1 通过；无 blocker/high/medium/low findings；no new findings；可进入 TSE 独立验证）。** CLI/脱敏日志/TLS 校验/重连退避/退出码/信号主体实现正确；PowerShell 5.1 verify 包络 exit1 的解释经 SE 独立复核成立，非二进制缺陷；TSE 仍需真实 server + 客户端二进制端到端补验（TLS/认证/信号/退出码）。
- **CLI（cli.rs 1-274）**：clap derive 仅契约选项 `--server-host`（必填）、`--server-port`（必填，`parse_server_port` u16 且拒 0）、`--token`（Option，CLI 优先）、`--tls-ca`（Option<PathBuf>）、`--insecure`（bool 默认 false）、`--client-id`（默认空）、`--log-level`（ValueEnum trace/debug/info/warn/error 默认 info）+ 自动 `--help/-h/--version/-V`；**无任何 target/目标参数**。`parse_cli` 使用 `try_parse_from`，不调用 clap 自动 exit：`DisplayHelp/DisplayVersion` → exit 0、`stderr=false`（stdout）；其余 clap 错误 → exit 4、`stderr=err.use_stderr()`；`err.render()` 文本；`usage_hint()` 仅 usage 行。`resolve_token`：CLI `Some("")` → “--token 不能为空字符串”；CLI 非空优先；否则 env `HTTPPROXY_TUNNEL_TOKEN` 非空回退；否则缺令牌错误；错误文本不含令牌值。`ClientSettings::from_cli`：host trim/空拒、`[IPv6]` 去括号（仅当内部可解析为 IpAddr）、`httpx_tls::server_name` 校验（非法 → exit4）；client-id ≤64 字节且全部 0x20..=0x7E；token 非空不在此拒（短/超长由 main 归令牌拒绝 exit2）；`Debug` 手写 token="***"；`Cli` 不 derive Debug 避免泄漏；`token_format_valid` 16..=128 字节。
- **日志（logging.rs 1-129）**：`UtcMillisTimer` 用 `chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ")`（UTC 毫秒 3 位 + Z）；`init_logging`：`tracing_subscriber::fmt().with_writer(RedactingMakeWriter(token)).with_timer(UtcMillisTimer).with_max_level(level).with_target(false).with_ansi(false).try_init()`，不读 RUST_LOG；`RedactingMakeWriter` 为每次输出创建 `RedactingWriter<Stdout>`（共享 Arc<str> 令牌）；`RedactingWriter` 按完整行缓冲（跨多次 write 拼接，遇 `\n` 才处理），`emit_line` 对整行 `String::from_utf8_lossy` → `redact_token`（token 每次完整出现替换 `***`，空 token 不替换）→ write_all；`flush` 输出未终止残余并 flush；`Drop` flush；业务日志仅启动版本/host/port/client_id/log_level/insecure、TCP 已连接、TLS 握手完成、认证成功（conn_id/target 信息/心跳/压缩）、连接失败/退避原因、退出码等，不记录令牌/Authorization/Cookie/请求体/响应体；main 日志前 eprintln 仅参数错误/日志初始化失败（无令牌）。
- **运行时（lib.rs 1-486）**：`Backoff [1,2,4,8,16,30]` 末项持续 30s、reset 回 1s；`prepare_connector` 先校验 server_name，再 `httpx_tls::build_client_tls_connector(host, tls_ca, insecure)`；`InvalidServerName/ReadCaFile/InvalidCaPem/NoCaCertificates` → Usage(4)，其余（系统根/内部）→ Fatal(1)；错误文本仅路径/原因不含令牌。`classify_tls_handshake_error`：证书/主机名失败（文本匹配 certificate/unknownca/unknown issuer/not valid for name）→ Fatal 3；其他 InvalidData → Fatal 1；网络类 → Retryable。`classify_reject_code`：AUTH_FAILED → Fatal 2（固定中文原因，不回显服务端 message）；INSTANCE_UNAVAILABLE → Retryable（附服务端 message）；其他 → Fatal 1。`classify_handshake_error`：Rejected 走 reject 映射；Timeout/Io → Retryable；Protocol → Fatal 1；Cancelled → Shutdown。`classify_run_error`：Shutdown→Shutdown；Disconnected→Retryable authenticated=true；Protocol→Fatal 1。`connect_and_run`：TCP `timeout(10s, TcpStream::connect((host,port)))` 与 `select biased shutdown`（取消立即退出），成功 set_nodelay；每次重新 `httpx_tls::server_name`（失败 Fatal EXIT_USAGE），TLS `timeout(10s, connector.connect(name,tcp))` 与 shutdown select，成功 info；认证 `select biased shutdown / perform_client_handshake(&mut tls, &token, &client_id)`；成功记录 AUTH_OK 元数据（无令牌），`run_client_connection(tls, auth_ok, shutdown.clone())`；`run_client_loop`：每轮检查 shutdown→info；Shutdown→exit 0；Fatal→error 后返回 exit_code；Retryable：若 authenticated 先 backoff.reset()/retry_attempt=0，再 next_delay + retry_attempt+1 + warn（reason/次数/秒数），`select biased shutdown / sleep(delay)`，取消→exit0。`wait_for_shutdown_signal`：Unix `ctrl_c_or_pending` + SIGTERM（注册失败 warn 回退仅 Ctrl+C）；Windows `ctrl_c_or_pending` + `ctrl_break()`；其他仅 ctrl_c；ctrl_c 注册失败 warn + pending 不误判退出；main 启动信号 task（cancel shutdown）→ info 启动 → run_client_loop → ExitCode。
- **main.rs**：parse_cli Printed → stdout/stderr 与退出码；from_cli 错误 → eprintln 参数错误+usage（无令牌）→ exit4；init_logging 失败 eprintln → exit1；`insecure` → `warn!("{}", INSECURE_WARNING)`；短/超长令牌 → error exit_code=2 后 exit2（不连接）；prepare_connector 错误 → tracing error(exit_code, reason)（stdout 经脱敏）+ exit_code（Usage 附 usage stderr）；spawn 信号任务；info 启动字段；run_client_loop 返回码转 ExitCode。

## 2. SE 独立实跑与证据（`D:\proxy\new`，官方 `scripts\cargo.ps1`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 测试 | `... test -p httpx-client` | exit 0；unittests src\lib.rs **15 passed**（0.01s；CLI6/logging4/lib5）+ src\main.rs 0 + Doc-tests 0 = **15 passed, 0 failed, 0 ignored**（与 t72 声明一致） |
| 构建 | `... build -p httpx-client` | exit 0；`target\debug\httpx-client.exe` **9,789,952B**（10:51:22） |
| check | `check -p httpx-client --all-targets` | exit 0，0 warning/error 行 |
| fmt | `fmt -p httpx-client -- --check` | exit 0 |
| clippy | `clippy -p httpx-client --all-targets -- -D warnings` | exit 0，0 warning/error 行 |
| doc | `RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-client` | exit 0 |
| tree | `tree -p httpx-client -e normal --prefix none` | 实测 **260 行**（t72 报 272；记录实际）；reqwest/aws-lc/openssl/native-tls 0 命中；`schannel` 1（经 rustls-native-certs/httpx-tls 加载 Windows 根证书，非 TLS 后端）；内部依赖仅 httpx-tls/httpx-tunnel |
| 生产源码扫描 | src/*.rs TODO/占位/unwrap/expect/panic/allow/unsafe | 仅 lib.rs `#![forbid(unsafe_code)]`；无 TODO/FIXME/todo!/unimplemented!/dbg!/println!/eprintln!(除 main 预日志错误与 usage)/#[allow]/unsafe；expect/panic 均在 cfg(test) 之后（cli.rs 测试 L276+、logging.rs L131+、lib.rs L488+）；main eprintln 仅参数/日志初始化错误（无令牌） |
| CLI 退出码（直接调用 exe，`$LASTEXITCODE`） | `--help` / `--version` / 无参 / 未知 `--target evil.example:80 --http-proxy x` / `--server-port 0` / `--log-level verbose` / 短令牌 `short` | **0 / 0 / 4 / 4 / 4 / 4 / 2**；help/version 输出 stdout、无 target 选项（仅 7 个选项行 + 自动 help/version）；错误信息含 clap 用法、无配置令牌泄漏（`token_leak=False`） |
| CLI 其它错误路径 | `--tls-ca <missing>` / `--server-host "bad host"` / `--client-id` 65 字节 / `--server-port 0123456789abcdef --token 0123456789abcdef` | **4 / 4 / 4 / 4**；missing CA 初始化失败日志（UTC 毫秒）exit_code=4；bad host 参数错误 exit4；client-id 超限 exit4；错把 token 填到 --server-port 时 clap 回显该非法值（见观察） |
| --insecure 运行 | `--server-host 127.0.0.1 --server-port 1 --token 0123456789abcdef --insecure --log-level info`，运行约 1.6s | 进程存活（退避重连中；SE 主动 Kill 收尾，killed=true）；stdout 首行 `2026-12-21T03:01:41.250Z  WARN 已跳过服务端证书校验（不安全，仅用于测试）`（本地 11:01 +08:00，UTC 正确、毫秒 3 位 + Z、级别/事件/字段格式正确）；启动 INFO 字段正确；stdout/stderr 均不含令牌 |
| 真实 server E2E | t72 报告：默认系统根对自签 server → exit3 无令牌；`--tls-ca`+`--server-host localhost` → TLS 握手完成；`--insecure` 对关闭端口 3s 存活 + WARN 退避重连；短令牌 exit2；缺 CA exit4；Windows `CTRL_BREAK_EVENT` 返回码 0 耗时 0.006s 无令牌 | SE 本轮未独立复跑真实 server/TLS/信号 E2E（评审边界）；已独立复跑 CLI/短令牌/缺 CA/坏 host/长 client-id/insecure 关闭端口告警与重试存活、脱敏输出；真实 server 与信号 E2E 由 TSE 必测（见 §4） |
| PowerShell 包络复核 | 直接 exe 各步码 + `powershell.exe -Command "& exe --target x"`（无 exit） vs 追加 `; exit 0` | 各步直接码 **build0/help0/version0/无参4/--target4**；PS 5.1 包装命令无显式退出时，最后原生命令非零会使包装 $LASTEXITCODE=1；追加 `; exit 0` 包装返回 **0**；t72 解释成立（非 binary 缺陷；scripts 本任务不在范围） |
| 快照/共享 | Get-FileHash 5 文件 + root Cargo.toml + Cargo.lock + origin | 5/5 评审期间哈希未变（见头表）；client Cargo.toml 仅 workspace/路径依赖（无 reqwest/aws-lc/openssl/native-tls；未改根 Cargo.toml 4,757B/1918f573…）；Cargo.lock 56,635B/239/5bf48052… 与 t86 一致（含 client 新增依赖边，cargo 自动解析；非手改）；origin status/diff 空、HEAD=d64ae14… 未变；SE 未改实现/测试/依赖/origin |

## 3. Findings

**无新 findings（0 条）。** t72 自检/实测声明与 SE 独立验证一致；无功能、安全、退出码或脱敏缺陷。PowerShell verify 原始包络 exit1 已确认为包装器 quirk，不是 binary 缺陷。

## 4. 观察/交接（非阻断，供 TSE）

- **TSE 必须真实端到端复验**（SE 未独立跑真实 server/TLS/信号）：启动真实 `httpx-server.exe`（自签 TLS 管理端口即 tunnel? 客户端对真实 server 的实例 tunnel 端口/管理端需按 t72 配置）+ 真实 `httpx-client.exe`：① 默认系统根连接自签 TLS → exit 3，不重试，不输出/落盘令牌；② `--tls-ca <PEM> --server-host localhost` → TLS 握手完成并进入认证/运行；主机名不匹配 → exit 3；③ `--insecure --server-port <closed>` → 至少 3s 存活、WARN 精确文案一次、按 1/2/4/8/16/30 退避（日志延迟/次数）、无 token/Authorization/Cookie/body；④ 错误令牌 AUTH_FAILED → exit 2 且日志/错误不含令牌；短/超长（<16/>128 字节）→ exit 2 不发 CLIENT_HELLO；⑤ BAD_VERSION/PROTOCOL_ERROR/INTERNAL → exit 1；INSTANCE_UNAVAILABLE → 退避重试不退出；已认证后服务端停止/断开 → 退避重置为 1s 并重连；⑥ 信号：Windows CTRL_C_EVENT/CTRL_BREAK_EVENT、Unix SIGINT/SIGTERM 在连接中/退避中/认证中 → 退出码 0、及时退出、无残留进程、无令牌输出；⑦ stdout 行格式抽查 UTC 毫秒（与本地时区换算）/级别/事件；`--log-level error` 无 INFO/WARN（`--insecure` 警告也随级别隐藏——config.md §6.3 指定 warn 级别，默认 info 下已实测出现）；⑧ 参数错误/帮助/version 不含配置令牌；`--token` 通过 CLI 会在进程参数中可见（config.md 已建议环境变量；记录为已知），env 回退/CLI 优先用流程验证；⑨ real server 自签证书/主机名/CA 文件权限/UTF-8 中文路径输出；Windows 路径/UTF8 输出与日志编码；⑩ 退出后检查无残留本地文件（客户端不写任何本地文件/不监听端口）。
- **clap 对非法值的回显**：`--server-port <value>` 等 clap 参数解析错误会在 stderr 回显该非法值；若用户误把令牌填到其它参数位置会出现在错误输出中（解析失败时尚无配置令牌概念，属通用 CLI 行为；正常 `--token` 输入/帮助/version/参数错误均不回显配置令牌）。TSE 记录即可；如需可自定义 value_parser 不回显值，非必需。
- **`--insecure` 警告级别**：仅在日志最大级别允许 warn 时输出（默认 info 可见；`--log-level error` 时按日志级别被过滤）；config.md §6.3 明确定义 warn 级别，符合；若产品希望无条件 stderr 提示可后续增强。
- **TLS 证书失败识别基于 rustls/tokio-rustls 错误文本关键词**（certificate/unknownca/unknown issuer/not valid for name）；当前 rustls 版本实测退出码 3 与 t72 E2E 一致；未来升级 rustls 时 TSE/回归需复核关键词覆盖（否则可能落到 Fatal1 或被当网络错误重试）；可后续用 typed error downcast 增强，非本轮。
- **日志脱敏是精确 token 明文替换**：对完整令牌任意出现（含跨 write/行尾残余/外部库错误文本）有效；不做通配/部分掩盖（要求不得泄露前缀/长度）；业务不记 Authorization/Cookie/body；若令牌含非 ASCII/转义经 Debug 打印可能不再逐字节匹配，tunnel token 规范为可打印 ASCII，当前不影响。
- **tree 260 行 vs t72 报 272**；记录实际。**Cargo.lock 56,635B/239/5bf48052…** 与 t86 一致（client 新增依赖边经 cargo 解析）；根 Cargo.toml/origin 未改。
- **单元测试仅纯函数 15 项**（CLI/logging/backoff/分类/错误映射）；真实 TLS/信号依赖 t72 手工 E2E 与 TSE 复验；建议 TSE 归档真实进程输出/退出码/耗时证据。

## 5. Gate 记录（WP-07 / t89）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-core，t72） | 已提供 | 5 文件 + Cargo.lock 自动依赖边；报告 15 单测、真实 server E2E（默认 exit3 无令牌、--tls-ca+localhost TLS 完成、--insecure 关闭端口 3s 存活+WARN 重连、短令牌 exit2、缺 CA exit4、Windows CTRL_BREAK_EVENT exit0 0.006s 无令牌）、PS 包络说明；SE 独立复跑 15 passed/build/check/fmt -p/clippy/doc/tree、CLI 各步退出码/错误脱敏/insecure 告警/PS 包络 quirk 复核一致 |
| SE review（t89，签 1） | **pass（round 1）** | CLI/日志/TLS/退出码/退避/信号代码与验证达标；无新 findings；PS verify 包络 exit1 解释成立（非二进制缺陷）；可进入 TSE 独立验证 |
| TSE 验证（签 2） | **待进行** | PM 另建；按 §4 真实 server+client E2E、信号/退出码/脱敏/退避计时、15 tests/build/check/fmt -p/clippy/doc/tree、快照/root Cargo.toml/Cargo.lock/origin；合并树可一并复核 WP-08/WP-09 回归；通过后 PM 签署 |
| PM 最终签署（签 3） | **pending** | 待 TSE passed |
| Gate 结论 | **SE review PASS（round 1）；WP-07 三签未齐全** | 不代签 TSE/PM；SE 仅写 `new/docs/reviews/`（本记录+review-log）；未改实现/测试/依赖/Cargo.lock/origin |

*Review Record t89 · SE · 2026-12-21（WP-07 round 1，verdict=pass；无新 findings）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*