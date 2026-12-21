# httpProxy（Rust 重写 + Next.js 管理台）

在 `D:\proxy\new` 用 Rust 重写 httpProxy（服务端 + 无界面客户端），并新增由 Rust 服务端同源 HTTPS 托管的 Next.js 管理台：公网 HTTPS 登录、按 IP 递增封禁并持久化热加载、服务端配置全量可管、代理/隧道实例启停、客户端断连后实例不退出并等待新客户端、metrics/日志/审计展示。

> **状态（WP-11 最终交付实现，待三签）**：Rust workspace **9 个成员 crate 全部已实现并最终装配**（`Cargo.lock` **239 包**）。`httpx-server` 提供完整 HTTPS 管理台（登录/Cookie+CSRF、config、instances、metrics、logs、audit、bans、health）、静态/SPA/RSC 托管、配置热生效、实例生命周期与自动恢复、真实数据面隧道与优雅关闭；`httpx-client` 为无界面 TLS 隧道客户端；真实 `web/out` 由服务端同源托管。
> 根 `Cargo.toml` 的 `[workspace.dependencies]` 为 **34 项**（移除了无用的 4 项并移除临时 `unused_workspace_dependencies = "allow"`，保留空 `[workspace.lints.rust]` 供成员继承）；`scripts/verify.ps1` 已纳入 `fmt --check` / `clippy -D warnings` / `check --workspace` / `test --workspace` 并保留 F-01/F-02 回归；`scripts/smoke.ps1` 真机冒烟通过（`SMOKE OK`）。
> 三签门禁：WP-01…WP-10 域层已签；WP-11 经 t109 SE round 3 pass（签 1）与 t111 TSE 独立验证 passed（签 2），`api_body_limit` 为流式缓冲/丢弃（≤1 MiB 缓冲、5s/64 MiB 读取预算、17/20 MiB CL 与 17 MiB chunked 均让标准客户端读到 JSON 413）。QA-AUTH 真机复测发现 D01（日志 module/access 结构化字段/认证事件/debug 日志）与 D02（PATCH tunnelToken 审计 changed/rotate）缺陷；t119 修复（固定模块 startup/access/auth 等、访问字段在 API/JSONL 保留、认证/实例/config 日志与 debug/warn 热级别、PATCH token 双审计且无令牌/掩码值）后，SE t120 复审确认 D02 closed、D01 主体通过，但指出 F-120-01（stdout 未规范化模块/access 格式）与 F-120-02（实例失败日志缺 errorCode/field/原因，create/update/delete 失败无日志）；**t121 修复已完成**：stdout 使用同一 canonical module/可读事件格式（access 字段与 API/JSONL 对齐），真实 debug server+client 的 `/ok` 200 与白名单 `/blocked` 403 在 stdout/API/server.log 一致；实例 create/update/delete/start/stop 失败日志含安全 errorCode/field/reason（覆盖校验/冲突/持久化失败及 400 BAD_REQUEST、404 NOT_FOUND；start 占位端口 409 PORT_IN_USE 真机验证），API/server.log/stdout 三处同投影，成功/审计语义保持。SE t122 复审已确认 F-120-01/02 closed、D02 保持 closed，并提出新 F-122-01（stdout/API/JSONL 非 access 结构化字段补齐，待后续单）。t124 按 SE t123 裁定修复 QA-PROXY-01/02：运行中 PATCH 实际改变 targetTlsInsecure/targetConnectTimeoutMs/targetResponseHeaderTimeoutMs/maxRequestBodyBytes 任一请求级 AUTH_OK 快照字段时，服务端在 update_hot 后 close_all_clients，让既有客户端按既有退避重连取新 AUTH_OK（HPX3 v3 wire 不变；真实 debug e2e：1.04–1.11s 恢复、同 PID、双客户端、state/since/tunnelToken 不变、仅 instance.update 审计且无 rotate；仅 compressionLevel/heartbeatIntervalSeconds/ipWhitelist/maxConcurrentRequests/name/no-op 不触发断连）；TCP 已建立后的目标 TLS 握手超时/失败归 Tls/TARGET_TLS_ERROR→502（https→明文 1000ms 约 1.0s、默认 10000ms 约 10.0s 返回 502，目标 0 HTTP；TCP 建连超时仍 504，响应头超时仍 504、自签 insecure=false 仍 502）。真实 debug e2e（`tests/qa_proxy_hot_reconnect.rs` 与 `wp11_e2e` 的 access 用例）使用既有 `target/debug/httpx-client.exe`：修改 `httpx-tunnel`/`httpx-client` 后需先运行 `scripts\cargo.ps1 build -p httpx-client`（仅 debug）再运行 `test -p httpx-server`；不触碰 `target/release`。当前 t124 已提交待 SE 独立复审；t128 按 QA-AUTH 最终报告修复 D03/D04/D05：`instance.start` 失败审计 detail 增安全可读 `reason`（保留 errorCode/field/name；真实占位 tunnelPort 409 的 `/api/audit` 与 audit.jsonl 均含；成功 start/stop 审计仍仅 `{name}`）；`/api/logs` 与 `/api/audit` 的 `from`/`to` 严格闭区间（存储 ts 统一截断到响应/JSONL 的毫秒精度，`[ts,ts]` 用响应 ts 原文回填命中、相邻毫秒/亚毫秒边界不误含；倒序/limit/cursor/非法时间 422 保持）；`metricsIntervalSeconds` 热变更（1↔3）时 notify 立即刷新 SnapshotSet 顶层及 global/per-instance/system 的 `intervalSeconds`（真实 debug 实测约 0.01s 报告），interval 实际变化时快照 `ts` 记为刷新时刻、后续 tick 按新周期推进（1→3 后下一 tick 约 3.0s、3→1 约 1.0s），`metricsEnabled` false/true 约 0.01–0.03s 切换且 counters 不重置（真实 debug e2e 与 httpx-metrics 单测）。t130 按 SE t122 复审 findings 修复 F-122-01：非 access 事件的安全结构化字段在 stdout、`/api/logs` 与 `logs/server.log` 三通道同源——stdout 非 access 行尾追加与 API/JSONL 同名的 `key=value` 字段；`LogRecord` 新增可选 `version`/`data_dir`/`static_dir`/`admin_bind`/`admin_port`/`local_addr`/`configured_cert`/`configured_key`/`remote_ip`/`connected_clients`/`port`/`record_count`/`reason`（仅安全 allowlist，`reason` 脱敏+截断兜底，敏感字段 password/token/Cookie/Authorization/请求体等不入 allowlist）；bootstrap 启动/TLS/监听已绑定/就绪/优雅关闭均带版本、实际数据目录/静态目录、生效管理绑定与实际 `local_addr`（关闭编排新增 `ShutdownLogContext`）；隧道 `tunnel listener started`/`tunnel client authenticated`/`tunnel client disconnected`/`tunnel client rejected` 带 instanceId/clientId/remote_ip/connected_clients/port/reason，且 `TunnelSession::close_reason()` 记录首次关闭原因（`client disconnected`/`closed by server`/`heartbeat timeout`/`instance cancelled`/`protocol error` 等，proxy listener 在 disconnected 事件携带 `reason`）；bans.json 热加载保留 `record_count`/`reason`；实例成功事件 stdout 保留 `instanceId`。当前 t130 待 SE 独立复审（t128 已提交待 SE t129），之后待 PM 统一重建 release/新 RC、QA 定向/全量复测与最终验收；本 README 不宣称 WP-11 已重新验收或最终 RC 已恢复。

## 目录结构

```text
new/
├─ Cargo.toml                  # workspace 根：9 个成员、resolver = "2"、公共 version/edition/rust-version、[workspace.dependencies] 34 项统一版本、[workspace.lints.rust]（SE/PM 可改）
├─ Cargo.lock                  # 随依赖变更自动更新并提交（当前 239 包；--locked 可复现构建）
├─ rust-toolchain.toml         # 可选：跟随已安装的 stable 渠道（不固定 patch）
├─ .gitignore                  # 忽略 target/、web 构建产物、data/、日志与 metrics 库等
├─ README.md
├─ docs/                       # 需求/架构/协议/API/配置/WBS/测试计划/质量门禁/评审记录基线（SE 维护，只读基线）
├─ scripts/
│  ├─ cargo.ps1                # 工具链包装：强制 CARGO_HOME/RUSTUP_HOME/PATH 后转调 cargo，转发参数与退出码
│  ├─ verify.ps1               # 全量校验：fmt/clippy/check/test --workspace + in-process 2>&1 的 F-01/F-02 回归
│  └─ smoke.ps1                # 真机构建+默认登录+创建/启动实例+真实客户端+代理 GET 200+停止+清理（SMOKE OK）
├─ crates/
│  ├─ httpx-types/             # 共享领域类型、配置模型/校验、API 错误、IP/白名单工具（lib，WP-01）
│  ├─ httpx-tls/               # 服务端 TLS 材料（PEM/自签）与客户端/目标 TLS 助手（lib，WP-02）
│  ├─ httpx-proto/             # HPX3 v3 线缆编解码，纯同步无 I/O（lib，WP-03）
│  ├─ httpx-tunnel/            # 隧道会话、zstd 帧流、流控、心跳、目标转发（lib，WP-05）
│  ├─ httpx-proxy/             # 实例代理入口、客户端池、限额、头策略、SSE 桥接（lib，WP-06）
│  ├─ httpx-client/            # 无界面客户端（lib + bin：src/main.rs，产物 httpx-client，WP-07）
│  ├─ httpx-metrics/           # 指标注册表、快照、周期汇总、SQLite 存储/历史/趋势（lib，WP-04）
│  ├─ httpx-server/            # 服务端（lib + bin：src/main.rs，产物 httpx-server，WP-08…WP-11）
│  └─ httpx-testkit/           # 测试辅助：空闲端口、临时目录、测试证书、进程启动/等待（lib，TSE/QA/backend-control 协调）
├─ web/                        # Next.js 管理台（源码 + 已签收静态导出 web/out，由 Rust 同源托管；运行无需 Node）
├─ tests/                      # QA/TSE 验收自动化资产（由 TSE/QA 维护，WP-11 只读）
└─ data/                       # 运行期默认 dataDir（不入库）
```

### Crate 形态与依赖方向（architecture §4.1）

- 形态：`httpx-client`、`httpx-server` 为 **lib + bin**（`src/lib.rs` + `src/main.rs`，bin 名与包名相同）；其余 7 个为纯 lib。所有包 `version = 0.1.0`、`edition = 2021`、`publish = false`。
- 允许的内部依赖方向（禁止反向/环）：
  - `httpx-types`：不依赖任何内部 crate；`httpx-metrics`：最多依赖 `httpx-types`（基础 crate）。
  - `httpx-tls`、`httpx-proto`：只允许依赖 `httpx-types`。
  - `httpx-tunnel` → `httpx-proto`、`httpx-tls`、`httpx-metrics`、`httpx-types`（不依赖 proxy/server）。
  - `httpx-proxy` → `httpx-tunnel`、`httpx-metrics`、`httpx-types`、`httpx-tls`（不依赖 server）。
  - `httpx-server` → `httpx-proxy`、`httpx-tunnel`、`httpx-metrics`、`httpx-tls`、`httpx-types`（唯一装配层，不被其他业务 crate 依赖）。
  - `httpx-client` → `httpx-tls`、`httpx-tunnel`；`httpx-testkit` → 仅测试辅助，可按需依赖 `httpx-types`/`httpx-tls`，不进入生产二进制。
- 各成员 crate 按上述方向声明依赖；外部依赖**必须**通过 `foo.workspace = true` 继承根 `[workspace.dependencies]`（见下一节），不得另写版本号；cargo 会自动更新 `Cargo.lock`。不要随意修改根 `Cargo.toml` 的 `members` 或他人路径。
- 9 个成员 `Cargo.toml` 末尾均有 `[lints] workspace = true`，继承根 `[workspace.lints]`（WP-11 已移除临时 `unused_workspace_dependencies = "allow"`，保留空的 `[workspace.lints.rust]` 供继承；见「依赖收口结果」）。owner 编辑 manifest 时请保留该表。

## 统一依赖版本（`[workspace.dependencies]`）

根 `Cargo.toml` 的 `[workspace.dependencies]` 是跨 crate 接口与公共基础依赖的**唯一版本来源**（t15 / t6 F-03；主版本依据 [`docs/architecture.md`](docs/architecture.md) §3.2）。规则：

- 各 owner 在自身 crate 的 `Cargo.toml` 中一律用 `tokio.workspace = true`（或 `tokio = { workspace = true }`）继承；需要额外特性时写 `tokio = { workspace = true, features = ["test-util"] }`（只追加 features，不改版本、不关闭已登记的 `ring` 等基线特性）。
- **跨 crate 接口依赖**（tokio、http、bytes、uuid、arc-swap、tokio-rustls、rustls、tokio-util、futures-util、serde、serde_json、chrono、ipnet、thiserror、tracing）的版本/特性变更须经 SE 与 backend-control 评审，由 backend-control 仅修改根 `Cargo.toml` 并同步本表；成员 crate 不得另写不兼容版本（如 `http = "0.2"`、`tokio-rustls = "0.25"`）。
- 未列入下表的 crate 专用新依赖由该 crate owner 在本 crate `Cargo.toml` 直接声明并说明理由；若可能被其他 crate 共用，请先申请加入本表统一版本。
- 禁止引入 `reqwest` 与 `aws-lc-rs`（全项目仅用 `ring` provider：`rustls` / `tokio-rustls` 显式 `default-features = false` + `ring` + `tls12`；`rcgen` 仅 `crypto/pem/ring`；本机无 cmake/nasm 也可构建）。
- 版本变更后运行 `scripts\cargo.ps1 check --workspace`（或对应 WP 的 cargo 命令）由 cargo 更新 `Cargo.lock`，禁止手改锁文件；锁文件随变更提交。

| crate | 版本要求 | 启用特性 / 说明 |
|---|---|---|
| `tokio` | `1` | `rt-multi-thread`、`macros`、`net`、`io-util`、`time`、`sync`、`signal`、`fs` |
| `http` | `1` | 跨 crate `http::Method` / `HeaderMap` / `StatusCode` / `Uri` |
| `bytes` | `1` | 跨 crate `bytes::Bytes` |
| `uuid` | `1` | `v4`、`serde`（实例/请求 ID） |
| `arc-swap` | `1` | 热配置快照 `ArcSwap` |
| `tokio-rustls` | `0.26` | `default-features = false`；`ring`、`tls12`、`logging` |
| `rustls` | `0.23` | `default-features = false`；`ring`、`tls12`、`logging`、`std` |
| `tokio-util` | `0.7` | `rt`（`CancellationToken` 在基础 API 中；`TaskTracker` 等使用 `rt`） |
| `futures-util` | `0.3` | 流组合 |
| `serde` | `1` | `derive` |
| `serde_json` | `1` | 配置 / API / 审计 JSON |
| `chrono` | `0.4` | `serde`（RFC3339 毫秒时间） |
| `ipnet` | `2` | `serde`（CIDR 白名单） |
| `thiserror` | `2` | 类型化错误 |
| `tracing` | `0.1` | 结构化日志 |
| `axum` | `0.8` | 管理 API / 代理 HTTP 服务 |
| `hyper` | `1` | `http1`、`server`、`client` |
| `hyper-util` | `0.1` | `tokio`（`TokioIo` 等；其余特性按需追加） |
| `http-body-util` | `0.1` | 请求/响应体适配 |
| `tower` | `0.5` | 中间件抽象 |
| `rustls-pemfile` | `2` | PEM 证书/私钥解析 |
| `rustls-native-certs` | `0.8` | 系统根证书 |
| `rcgen` | `0.14` | `default-features = false`；`crypto`、`pem`、`ring`（自签生成） |
| `async-compression` | `0.4` | `tokio`、`zstd`（WP-05 采用，隧道压缩） |
| `rusqlite` | `0.44` | `bundled`（指标/历史 SQLite） |
| `argon2` | `0.5` | 管理员口令 PHC 校验 |
| `rand` | `0.9` | CSPRNG（会话/CSRF/令牌） |
| `base64` | `0.22` | base64url 无填充 |
| `clap` | `4` | `derive`（两个二进制 CLI） |
| `tracing-subscriber` | `0.3` | `env-filter`、`fmt`、`registry`（`tracing_subscriber::reload` 模块由 `registry` 特性提供，crates.io 并无独立 `reload` feature） |
| `mime_guess` | `2` | 静态文件 MIME |
| `sha2` | `0.10` | 内容摘要 |
| `hex` | `0.4` | 十六进制编码 |
| `sysinfo` | `0.40` | 进程/存储指标候选（WP-04 选型可改用平台 API） |

> 上表与根 `Cargo.toml` 的 `[workspace.dependencies]` 一致，共 **34 项**（原 38 项中的 `tower-http`、`tokio-stream`、`webpki-roots`、`zstd` 未被任何成员继承，已在 WP-11 清理）；`Cargo.lock` 已由 cargo 解析并锁定为 **239 包**（`--locked` 可复现构建）。

### WP-11 收口结果

- 已移除根临时 allow 与 4 个未继承 workspace 依赖（`tokio-stream`、`tower-http`、`webpki-roots`、`zstd`）；隧道压缩采用 `async-compression`（保留 `zstd` feature），`zstd` 独立 workspace 条目未被使用已清理。`cargo check --workspace --locked` 在无 allow 时为 0 告警；9 个成员 manifest 的 `[lints] workspace = true` 保留（根保留空 `[workspace.lints.rust]`）。

## 环境要求

| 组件 | 要求 | 本机/验收机实测 |
|---|---|---|
| 操作系统 | Windows 11 x64（主验收环境）；Linux 仅规划为可移植目标（P2） | Windows 11 x64 |
| Rust | stable ≥ 1.100，`x86_64-pc-windows-msvc`，edition 2021（经 `scripts/cargo.ps1` 调用） | rustc / cargo **1.100.1**（`cargo 1.100.1 (3acc79c0c 2026-11-05)`，工具链 `stable-x86_64-pc-windows-msvc`） |
| 工具链位置 | `CARGO_HOME=D:\user\application\.cargo`、`RUSTUP_HOME=D:\user\application\.rustup` | harness 进程默认的 `CARGO_HOME/RUSTUP_HOME` 指向**不存在**的 `D:\user\application\rust\...`，且 `cargo` 不在 PATH —— 必须用 `scripts/cargo.ps1` |
| MSVC | VS 2022 生成工具（`cl.exe`/`link.exe`，供后续 `ring`/`rusqlite bundled` 等原生依赖） | 可用；**无 cmake/nasm**，故全项目 rustls 统一 `ring` provider，禁用 `aws-lc-rs` 默认特性、不引入 `reqwest` |
| Node.js | ≥ 20.9（Next.js 16 要求；管理台构建期使用，运行期不需要 Node） | v24.13.0 |
| npm | 与 Node 配套，使用 `web/package-lock.json` + `npm ci` | 11.6.2 |
| PowerShell | Windows PowerShell 5.1 即可（脚本不依赖 pwsh 7 专属语法） | 5.1 |
| Python | 3.13（仅 E2E/验收脚本，可选） | 可用 |

## 工具链包装：`scripts/cargo.ps1`（必须使用）

harness 的 `CARGO_HOME/RUSTUP_HOME` 指向不存在的目录且 `cargo` 不在 PATH。`scripts/cargo.ps1` 会强制设置：

```powershell
$env:CARGO_HOME  = 'D:\user\application\.cargo'
$env:RUSTUP_HOME = 'D:\user\application\.rustup'
# 把 D:\user\application\.cargo\bin 头插到 PATH，然后 & cargo.exe @args，并以 cargo 的退出码退出
```

若固定路径不存在（其他机器/CI），脚本会打印提示并回退到 PATH 中的 `cargo`。**不要**在 harness 中直接运行裸 `cargo`。

**PS 5.1 原生命令 stderr 处理（t6 F-01 修复）**：cargo 把 `Finished ...`、`Compiling ...` 等进度写入 **stderr**。脚本保留 `Set-StrictMode -Version Latest` 与脚本级 `$ErrorActionPreference = 'Stop'`，但把原生 cargo 调用（固定工具链分支，以及 PATH fallback 分支的 `& $fallback.Source @args`）放入局部 `$ErrorActionPreference = 'Continue'` 的 `try { ... } finally { 恢复原值 }` 作用域；成功/失败**只由 `$LASTEXITCODE` 判定**，并把 cargo 的退出码原样 `exit`（成功 0；未知包 / 编译错误 101）。因此会话内 `& .\scripts\cargo.ps1 ... 2>&1 | Select-Object ...` 不再抛 `NativeCommandError`。

```powershell
cd D:\proxy\new

# 方式一：与 WBS verify 命令一致（Windows PowerShell 5.1）
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 --version      # 期望：cargo 1.100.1 (...)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-types

# 方式二：在当前 PowerShell 会话中直接调用（@args 与退出码同样转发；2>&1 合并/捕获 stderr 已回归覆盖）
& .\scripts\cargo.ps1 check --workspace
& .\scripts\cargo.ps1 check -p httpx-types --all-targets
& .\scripts\cargo.ps1 --version 2>&1 | Select-Object -Last 1         # 期望末行：cargo 1.100.1 (...)；$LASTEXITCODE = 0
& .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2 # 期望末行：Finished `dev` profile ...；$LASTEXITCODE = 0
```

> PS 5.1 会话内合并 stderr 后，cargo 的 stderr 行会以 `ErrorRecord` 对象进入管道（显示上可能带 `powershell.exe : ...` 前缀），这是 PowerShell 的表示方式，不代表失败；以 `$LASTEXITCODE` / 进程退出码为准。

## 基础校验：`scripts/verify.ps1`

```powershell
cd D:\proxy\new
# 官方子进程形式（WBS / quality-gate 证据用）
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1
# 会话内直接调用（可合并/捕获 stderr；t6 F-02 回归）
& .\scripts\verify.ps1 2>&1 | Select-Object -Last 3
```

当前依次执行（工作目录固定为仓库根 `new/`，cargo 均经 `scripts/cargo.ps1`；WP-11 扩展后的基线共 **4** 步）：

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo check --workspace`
4. `cargo test --workspace`
5. **F-01 回归**：会话内 `& .\scripts\cargo.ps1 --version 2>&1 | Select-Object -Last 1`（末行须匹配 `cargo x.y.z`）与 `& .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2`（末两行须含 `Finished`）均须 `$LASTEXITCODE = 0` 且不抛 `NativeCommandError`。
6. **F-02 回归**：启动一个子 Windows PowerShell 会话，在其中 in-process 执行 `& .\scripts\verify.ps1 2>&1 | Select-Object -Last 3`，须看到 `[verify] OK` 且 `$LASTEXITCODE = 0`。子会话带内部环境变量 `HTTPX_VERIFY_SKIP_REGRESSION=1`，只跑前 4 个基线步骤以避免递归（该变量仅供脚本自用，正常调用无需设置）。

全部成功时输出 `[verify] OK: all 4 baseline checks + 3 in-process merged-stderr regressions passed.` 并 exit 0；任一步失败立即以该步 cargo 的非 0 退出码退出（如 `cargo check` 编译错误 / 未知包为 101；回归断言失败为 1）。回归阶段只在 `$ErrorActionPreference = 'Continue'` 的局部 `try/finally` 作用域内调用原生命令或子脚本，失败判定仍只看 `$LASTEXITCODE`。

### 回归验证（t15 关闭 t6 F-01 / F-02 / F-03）

| 回归 | 命令（在 `D:\proxy\new`） | 期望 / 实测（2026-12-20，t15 最终快照） |
|---|---|---|
| F-01 in-process 版本 | `& .\scripts\cargo.ps1 --version 2>&1 \| Select-Object -Last 1` | 输出 `cargo 1.100.1 (3acc79c0c 2026-11-05)`；`$LASTEXITCODE = 0` |
| F-01 in-process check（合并 stderr） | `& .\scripts\cargo.ps1 check --workspace 2>&1 \| Select-Object -Last 2` | 末行以 `Finished` 开头（cargo 进度输出）；`$LASTEXITCODE = 0`，无 `NativeCommandError` 中止 |
| F-02 in-process verify（合并 stderr） | `& .\scripts\verify.ps1 2>&1 \| Select-Object -Last 3`；随后检查 `$LASTEXITCODE -eq 0` | `$LASTEXITCODE = 0`；输出含 `[verify] OK: all 4 baseline checks + 3 in-process merged-stderr regressions passed.` |
| 官方 `-File` 成功 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 --version`；`... -File scripts\verify.ps1` | `cargo 1.100.1 (...)` / `[verify] OK ...`；exit 0 |
| 官方 `-File` 失败透传 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check -p nonexistent-crate-xyz` | exit **101**（cargo 原始退出码）；in-process 同命令 `$LASTEXITCODE = 101` |
| fallback（固定路径缺失） | 脚本副本的工具链根指向不存在目录：PATH 有 cargo → 打印 `NOTICE` 并 exit 0；PATH 无 cargo → exit 127 | 均符合（t15 自检临时副本实测） |
| F-03 依赖统一 / 零 manifest 告警 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check --workspace --locked` | exit 0；`unused workspace dependency` 0 条、`missing_lints_inheritance` 0 条、无 rustc/clippy 告警；`Cargo.lock` 239 包（无 allow） |

## 质量门禁与常用质量命令（见 [`docs/quality-gate.md`](docs/quality-gate.md)）

自 2026-12-20 起所有实现/修复按三签门禁：**owner 自检 → SE review pass → TSE 验证 passed → PM 最终签署**，缺一不算通过。WP-11 当前处于「最终装配完成 + t102 修复轮完成，待 SE round 2 复审（签 1）→ TSE 独立验证（签 2）→ PM 签 3」阶段；WP-01…WP-10 域层已签（历史记录见 `docs/reviews/`）。

官方子进程形式（质量证据须来自最终快照的实际输出 / 退出码）：

```powershell
cd D:\proxy\new
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1
```

> **PS 5.1 注意**：`clippy ... -- -D warnings` 必须用 `-File` 子进程形式；会话内 `& .\scripts\cargo.ps1 ... -- -D warnings` 会因 PowerShell 吞掉 `--` 而失败（属调用方式限制，不是脚本缺陷）。`check` / `verify` 等带 `2>&1` 的会话内调用已由 t15 修复并回归覆盖。
> WP-11 实跑基线见下文「测试、质量门禁与冒烟」：`test --workspace`、`build --release --locked`、`scripts\smoke.ps1`、`scripts\verify.ps1`、`fmt --all -- --check`、`clippy --workspace --all-targets -- -D warnings` 均 exit 0（最终数字以本轮实际输出为准，记录在任务 output/评审证据）。

## 构建与运行（WP-11）

### 环境与 `CARGO_HOME` 修正

- Windows 10/11 + PowerShell 5.1（脚本按 ASCII/5.1 兼容编写）+ Rust 工具链（edition 2021）；管理前端构建需要 Node.js，但**生产运行不需要 Node**：`web/out` 静态导出随仓库提供。
- 本机工具的 `CARGO_HOME` 可能在 `D:\user\application\.cargo`，直接调用 `cargo` 可能命中旧工具链。**统一使用 `scripts\cargo.ps1`**（它把正确工具链目录头插 `PATH` 并保持 `cargo` 退出码）；`scripts\verify.ps1` / `scripts\smoke.ps1` 内部同样使用它。
- 常用命令（均在 `new\` 下）：`scripts\cargo.ps1 build --release --locked`、`scripts\cargo.ps1 test --workspace`、`scripts\cargo.ps1 check --workspace --locked`、`scripts\cargo.ps1 fmt --all -- --check`、`scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings`、`RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps --workspace`。
- 构建产物：`target\debug`（开发/测试）与 `target\release\httpx-server.exe`、`target\release\httpx-client.exe`。前端源码在 `web/`，已签收的静态导出在 `web/out`（只读使用）；重新构建前端用 `npm ci`、`npm run typecheck`、`npm run build`（导出到 `web/out`）。

### 启动服务端与首次登录

```powershell
Set-Location D:\proxy\new
.\target\release\httpx-server.exe --data-dir .\data --admin-bind 127.0.0.1 --admin-port 9443 --static-dir .\web\out
```

- 参数：`--data-dir`（默认 `./data`，环境变量 `HTTPPROXY_DATA_DIR`，CLI > env > 默认）；`--admin-bind`（仅本次覆盖管理监听 IP，默认取 `server.json.adminBind` 或 `0.0.0.0`）；`--admin-port`（仅本次覆盖管理端口，默认取 `server.json.adminPort` 或 `9443`）；`--static-dir`（默认 `./web/out`，相对当前工作目录）。
- 管理入口为 HTTPS（默认自签证书），地址 `https://<adminBind>:<adminPort>/`；首次启动自动生成 `server.json`/`instances.json` 与 TLS 材料。`GET /api/health` 无需登录，返回 `{"status":"ok","version":"0.1.0"}`。
- **首次登录**：默认管理员 `admin`，初始口令 `Liang12123`。在浏览器打开管理台输入（或 `POST /api/auth/login` JSON `{"username":"admin","password":"Liang12123"}`）；成功后设置 `HttpOnly; Secure; SameSite=Strict` 会话 Cookie，并在响应/`GET /api/auth/session` 返回会话绑定 `csrfToken`；所有写请求须带 `X-CSRF-Token`。
- **默认口令风险**：这是固定首版凭据，仅用于首版交付与冒烟；不要在不可信网络暴露默认口令的管理入口。改密/多用户/验证码/MFA/账户锁定恢复为后续需求（`docs/requirements.md` Q-05、`docs/architecture.md` §11.6）；公网部署请限制来源 IP、替换为受信任 TLS 证书并保管好默认口令。

### TLS 证书

- 规范见 [`docs/config.md`](docs/config.md) §8。`tlsCertFile` + `tlsKeyFile` 必须成对（同时 `null` 或同时非 `null`）：指向 PEM 证书链（叶→中间）与 PEM 私钥（PKCS#8/PKCS#1/SEC1）；相对路径相对 `dataDir`，或绝对路径。`PATCH /api/config` 会做真实 PEM 解析/配对校验，保存 values 成功但**重启后生效**（`effective` 保持当前值，`pendingRestart` 包含两项）。
- 两者均为 `null` 时使用 `<dataDir>/tls/self-signed.crt` 与 `<dataDir>/tls/self-signed.key`：ECDSA P-256（ring，PKCS#8 PEM），SAN `DNS:localhost`、`IP:127.0.0.1`、`IP:::1`，有效期 3650 天。两个文件都不存在才生成；已有合法配对则复用、不刷新/不覆盖；仅存在一个或损坏/不配对时启动失败（不自动覆盖）；修复方式：确认来源或**同时删除这两个文件**后重启重新生成。
- 管理入口、实例 proxyPort 与 tunnelPort 共用同一服务端 TLS 材料。正式公网部署建议用受信任 CA 签发的 fullchain/私钥；首版无 ACME/证书热加载，`adminBind/adminPort/tlsCertFile/tlsKeyFile` 均重启生效，不替换运行中 listener。

### 配置热生效与实例

- `PATCH /api/config` 可写 15 字段（`adminBind/adminPort/tlsCertFile/tlsKeyFile` 4 个重启字段，其余 11 个热字段）。热字段立即写入同一 `ConfigStore`：`logLevel` 经 tracing reload 立即生效；metrics 六字段经 `MetricsService::notify_config_changed` 重配（enabled/interval/limits/retention）；`sessionTtlSeconds` 只影响后续登录；`logRetentionDays/auditRetentionDays/metricsRetentionDays` 由实际清理任务每轮读取。无变化 PATCH 不写盘不审计；写盘失败内存不变 500；审计失败 500 但配置已生效。`pendingRestart` 展示待重启差异。
- 实例 API：`/api/instances` 列表/创建；`/api/instances/{id}` 查询/修改/删除；`/{id}/start`、`/{id}/stop`、`/{id}/token/rotate`。集合列表返回 `{"items":[...]}`。实例运行中可改热字段（name/ipWhitelist/compression/tunnelToken/限额/超时/TLS insecure），结构字段（proxyPort/tunnelPort/target*）不同值 409 `INSTANCE_RUNNING`；仅 stopped 可删除；stop 幂等并在返回前关闭两端口；轮换令牌立即断开旧隧道并持久化；`desiredState=running` 实例重启时由后台 auto_resume 恢复（失败隔离，不阻塞管理入口）。实例绑定按 2026-12-21 PM/SE 方案 B：每端口主路径单个 `[::]:port` 双栈 socket（`IPV6_V6ONLY=false`），仅 `AddrNotAvailable`/`Unsupported` 降级 IPv4-only，其它 bind/listen 错误原子释放并返回 409 `PORT_IN_USE`。
- 其余管理 API：会话/登出、`/api/bans`、`/api/audit`（过滤/游标分页/脱敏）、`/api/metrics/snapshot` 与 `/api/metrics/history`、`/api/logs`（level/q/instanceId/from/to/limit/cursor）。除健康、登录、会话查询与静态资源外均需有效会话；写操作需 CSRF；**未认证 401 优先于缺 CSRF 403；受保护路径的不支持方法也先经过 auth/CSRF 再返回 405 JSON+Allow**（公共 login/health 错误方法直接 405+Allow JSON）；未知 `/api/*` 未认证 401、已认证 404。**统一管理 JSON 请求体上限 1 MiB（流式读取/丢弃，WP-11 t108）**：对全部 `/api*` 请求按 body frame 流式读取；最多缓冲 1 MiB（恰好 1 MiB 合法 JSON 重建后进入业务处理，登录 200/config 业务校验 422），一旦累计超过 1 MiB 立即释放缓冲并仅流式丢弃后续帧（O(1) 帧级内存，不做整包 16 MiB 缓冲）。超限 body 在明确预算（每请求总读取时间 **5s**、最多读取/丢弃 **64 MiB**）内读完让标准客户端实际收到 `413 application/json; charset=utf-8` 的 `PAYLOAD_TOO_LARGE` 错误信封（快速 17/20 MiB Content-Length 与 17 MiB chunked 均完整排空后 JSON 413，不因提前关连接导致 ConnectionAborted）；慢速/不完整 body 或超过尺寸预算时记录 warn 并提前返回 JSON 413/关闭连接；读体失败同样映射 JSON 413（不泄漏框架纯文本）。1 MiB+1/1.1 MiB/2.2 MiB/chunked 超限均为 JSON 413；无 CORS；响应带 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`。查询边界：`/api/metrics/snapshot` 的 `instanceId` 省略/空/仅空白视为全局，非空非法为 422 `field=instanceId`；`/api/metrics/history` 的 `instanceId` 出现但非法（含空）为 422；`/api/logs` 的 `instanceId` 必须为合法 UUID（trim 后解析并规范化为标准小写串过滤；空/非法 → 422 `field=instanceId`）。
- 管理台真实导出路由 `/`、`/login`、`/instances`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans` 由服务端同源托管；静态资源缓存/MIME/HEAD，未知非 API 路径 SPA 回退；Next.js RSC `.txt` 点分路径真实文件优先，缺失 RSC 返回 404 不回退、目录名不写死；API 不回退 HTML。

### 客户端用法与退出码

```powershell
.\target\release\httpx-client.exe --server-host 127.0.0.1 --server-port 20002 --token <tunnelToken> --insecure --client-id demo
```

- `--server-host/--server-port` 必填（实例 `tunnelPort`）；`--token` 或环境变量 `HTTPPROXY_TUNNEL_TOKEN`（CLI 优先，建议环境变量避免命令行泄露）；`--tls-ca <PEM>` 自定义信任锚；`--insecure` 仅测试/自签便利（启动时警告）；`--client-id` 0–64 可打印 ASCII 诊断 ID；`--log-level trace|debug|info|warn|error`。
- `--token <TOKEN>` 空格形式支持服务端签发的 base64url 令牌（可含 `-`/`_`，即使以 `-` 或 `--` 开头；以 `--` 开头时仅精确 43 字符的服务端令牌形状识别为令牌值，其它 `--xxx` 仍按选项解析并以退出码 4 报用法错误，不会被吞成令牌）；`--token=<TOKEN>` 与 `HTTPPROXY_TUNNEL_TOKEN` 等价可用，CLI 优先于环境变量。
- 客户端无界面、TLS 认证、断线自动重连、脱敏日志；连接成功后实例 `status.connectedClients` 增加（≤2s 可见），客户端断开不会停止实例，实例继续等待新客户端。**退出码（WP-07 已签语义）**：`0` 正常退出（收到 SIGINT/SIGTERM 或 `--help`/`--version`）；`1` 其它致命本地错误（协议/内部/BAD_VERSION/PROTOCOL_ERROR/INTERNAL 等）；`2` 令牌被拒（AUTH_FAILED，含令牌格式非法/轮换后旧令牌）；`3` 服务端 TLS 证书或主机名校验失败；`4` 参数/用法错误（含未知参数、非法 host/主机名语法、缺失令牌、坏 CA 文件/CA 解析失败等）。目标由服务端实例配置下发，客户端不指定目标。
- 访问实例数据面：`https://<host>:<proxyPort><path>`（非标准 HTTP 正向代理，不支持 `CONNECT`；固定转发到实例 `targetScheme://targetHost:targetPort`；仅 HTTPS 入口，自签场景测试客户端需信任证书/`--insecure` 对应工具）。管理 API 无 `CONNECT`/无 CORS。

### 数据目录、备份与恢复

- `<dataDir>/server.json`：服务端 15 字段配置（原子写）；`<dataDir>/instances.json`：版本 1 + 按创建顺序的实例配置 + `desiredState`（含明文 `tunnelToken`，按秘密保护）；`<dataDir>/bans.json`：登录封禁记录（热加载 watcher）；`<dataDir>/audit/audit.jsonl`：审计 JSONL；`<dataDir>/logs/`：轮转 JSONL 日志；`<dataDir>/metrics/metrics.db`：指标 SQLite；`<dataDir>/tls/`：自签证书与私钥（私钥按秘密保护）。
- **备份**：先优雅停止服务（Ctrl+C/SIGTERM：置自动恢复门控并排空管理连接 → await auto_resume → 并行停止全部实例并释放端口（共享 ≤10s，R-41 语义，最终 all Stopped/desired stopped/runtime None）→ 取消/join 保留期清理与 bans watcher → 停止 metrics 并排空最终快照 → flush/关闭日志），整体复制 `dataDir`（保留 `instances.json`/私钥权限）；`instances.json` 含明文隧道令牌，备份/传输需加密并限制 ACL。
- **恢复**：目标机/目录停止服务后放回 `dataDir`；保持 `server.json`/`instances.json`/bans/JSONL/指标库一致；启动时严格校验 `server.json` 与 `instances.json`（非法实例条目/重复名称/端口或 adminPort 冲突 → 退出 1，不静默丢弃）。`desiredState=running` 的实例在管理入口就绪后后台自动恢复；恢复后检查 `pendingRestart`、管理员重新登录、客户端用原/轮换令牌重连。仅备份 `server.json` 不含实例；迁移后核对 CLI 覆盖/端口占用。

### 测试、质量门禁与冒烟

- 全量质量命令（均在 `new\`）：`scripts\cargo.ps1 test --workspace`；`scripts\cargo.ps1 build --release --locked`；`scripts\cargo.ps1 fmt --all -- --check`；`scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings`；`RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps --workspace`；`scripts\verify.ps1`（依次执行 fmt/clippy/check/test 及既有 F-01/F-02 回归，保持原退出码/子进程语义）；`scripts\cargo.ps1 check --workspace --locked`。
- **冒烟** `scripts\smoke.ps1`：可从 `new\` 直接运行；构建真实 `httpx-server`/`httpx-client`，创建临时 dataDir、随机空闲端口，启动 Python HTTP 目标 + 真实服务端 + 真实客户端；验证 health、默认 admin 登录（Cookie+CSRF）、GET config、创建/启动实例、客户端连接（connectedClients≥1）、经实例 proxyPort HTTPS GET 目标 200、停止实例（connectedClients=0），finally 清理进程与临时目录；成功输出 `SMOKE OK` 并 exit 0，失败非零。**失败时保留临时目录并在错误输出中打印 `logs at <tempDir>`（含 server/client/target 日志、server.json/instances.json 与 smoke state）；该临时目录含会话 Cookie/CSRF、隧道令牌等敏感调试信息，仅限本地排障、勿上传公开渠道，排障后请删除；成功时才删除临时目录。** 真实 `web/out` 必须存在；本机默认自签用 `--insecure`（仅冒烟测试）。WP-11 实跑结果：`SMOKE OK`（health 200、init OK、check OK connectedClients=1 proxyStatus=200）。
- **真实进程 E2E 测试** `crates\httpx-server\tests\wp11_e2e.rs`（`cargo test -p httpx-server --test wp11_e2e`）：启动真实二进制，真实 HTTPS 管理入口并发 O-1：`PATCH /api/config adminPort=P` vs `POST /api/instances proxyPort=P`、`adminPort=P2` vs `PATCH /api/instances proxyPort=P2` 各恰好一个成功另一个 409 `PORT_CONFLICT`；断言 `server.json`/`instances.json` 无冲突/无重复端口并真实重启加载；覆盖 401→403→405+Allow（未认证受保护错误方法、缺 CSRF、有效会话+CSRF、公共错误方法、未知 API 401/404、无审计副作用）、统一 1 MiB JSON 体（恰好 1 MiB 登录成功/config 进入 422 业务校验；1 MiB+1、1.1 MiB、2.2 MiB 的 login/config/instances create/patch 与 chunked 超限均为 JSON 413 `PAYLOAD_TOO_LARGE`；无纯文本；**流式 body guard：17 MiB/20 MiB Content-Length 登录、17 MiB chunked 登录、17 MiB 已认证 config PATCH / instances POST 与未认证未知 API 路径均完整读取后实收 JSON 413；慢速/不完整 20 MiB 声明 body 约 5s 读取预算内返回 JSON 413 且客户端总耗时 <12s**）、查询边界（snapshot `instanceId` 省略/空/空白→200 全局、非空非法→422；history 空/非法→422；logs 空/非 UUID→422，provider 单测验证大写/空白 UUID 规范化小写过滤）、config 热字段、新登录 `Max-Age=120`、metrics/logs/audit/bans、真实 `web/out` 页面/SPA/RSC 404。另有集成测试 `graceful_shutdown_gates_auto_resume_stops_instances_in_parallel_and_releases_ports`：3 个 desiredState=running 实例（1 个已运行并有在途 TCP 连接 + 2 个由 auto_resume 启动中）触发 `shutdown_ordered_with_instances`，断言门控后迟到的 auto_resume 为空、总耗时 ≤10s、全部实例 `Stopped/desired=Stopped/runtime=None`、持久化 desiredState=stopped、每个实例有 `instance.stop` success 审计、proxy/tunnel 端口可重新绑定、metrics 已停止。WP-11 实跑 `RACE_OK`/`RESTART_OK` 及 2 个 wp11_e2e 测试通过。
- **质量门禁（三签）**：owner 自检并提交真实证据 → SE review `pass`（签 1）→ TSE 独立验证 `passed`（签 2；真实进程/API、O-1 并发、smoke）→ PM 最终签 3；本 README 不宣称任何未经独立评审的签署。WP-08/09/10 域层历史既签与本轮 WP-11 装配评审记录见 `docs/reviews/`。
- **依赖收口结果**：已移除根 `Cargo.toml` 的临时 `[workspace.lints.cargo] unused_workspace_dependencies = "allow"`（保留空的 `[workspace.lints.rust]` 供成员 `[lints] workspace = true` 继承），并删除未被继承的 `tokio-stream`、`tower-http`、`webpki-roots`、`zstd` 四个 workspace 依赖条目。`scripts\cargo.ps1 check --workspace --locked` exit 0、零 `unused_workspace_dependencies` 告警（WP-11 实跑）。

### 安全说明、非目标与排障

- **非目标/安全边界**：不是通用 HTTP 正向代理（不处理 `CONNECT`、无任意 URL 转发、单实例固定单目标）；无 CORS；管理账号为单一固定 admin（默认口令风险见上）；首版无 ACME/证书热加载/多用户/MFA；`metrics`/日志/审计查询均在认证后；令牌/密码/会话/私钥不写日志或审计（`config.update` 只记 tlsKeyFile 路径等非敏感值，`tunnelToken` 只记 `"changed"`/`"rotated":true`）。
- **排障**：① 端口占用：`PORT_IN_USE`/管理绑定失败退出 1——换端口或停止占用进程；实例启动失败 `lastError` 可见，stop 后端口应可立即重绑；② 自签证书：浏览器需信任 `<dataDir>/tls/self-signed.crt` 或测试用忽略证书校验；`--insecure` 仅客户端测试；③ 登录 429/IP_BANNED：等待 `retryAfterSeconds` 或由管理员按 `bans.json` 管理（热加载）；默认口令错误会累计封禁；④ 工具链/`CARGO_HOME`：使用 `scripts\cargo.ps1`，不要直接调用可能指向旧工具链的 `cargo`；PowerShell 5.1 下 `clippy ... -- -D warnings` 用 `-File scripts\...` 子进程形式；⑤ 静态页 404：确认 `--static-dir` 指向真实 `web/out`（默认相对 cwd `./web/out`），缺失 RSC 404 不回退是契约；⑥ 路径含空格/中文：CLI/环境变量传绝对路径并用引号，`scripts\cargo.ps1` 使用 `-LiteralPath`；⑦ 数据损坏：查看启动错误与 `logs/`/`audit/audit.jsonl`（不含秘密），按上文恢复步骤处理，勿静默删 `instances.json`；⑧ Linux（P2 非本机验收）：用等效 shell/PowerShell Core 调 `cargo` 命令，确保 `web/out` 可读与数据目录 ACL/私钥权限，防火墙开放管理/实例端口。

## 文档

| 文档 | 内容 |
|---|---|
| [`docs/requirements.md`](docs/requirements.md) | 需求与验收基线（R-01…R-160） |
| [`docs/architecture.md`](docs/architecture.md) | 总体架构、模块边界、接口契约（§4 布局与依赖方向、§13.3 验证命令） |
| [`docs/protocol.md`](docs/protocol.md) | HPX3 v3 线缆协议 |
| [`docs/api-contract.md`](docs/api-contract.md) | 管理 REST API 契约 |
| [`docs/config.md`](docs/config.md) | 服务端/实例配置、`bans.json` 与客户端 CLI |
| [`docs/wbs-wave2.md`](docs/wbs-wave2.md) | Wave 2 工作包、路径所有权与各 WP verify 命令 |
| [`docs/test-plan.md`](docs/test-plan.md) | 测试计划与验收矩阵 |
| [`docs/quality-gate.md`](docs/quality-gate.md) | Code Quality Bar（RQ/FE/SC/TQ/DQ 清单）与三签评审门禁 |
| [`docs/reviews/`](docs/reviews/) | SE 评审记录与 `review-log.md`（含 t6 WP-00 round 1 与 t15 范围裁决） |

## 约定

- `origin/` 只读：禁止任何写入、构建、格式化或测试命令；全部新文件位于 `new/`。
- 路径所有权见 `docs/architecture.md` §4.2：各 owner 只写自己 `inScope` 的路径，不直接改他人文件或根 `Cargo.toml`。
- 外部依赖统一在根 `[workspace.dependencies]` 登记，成员 crate 一律 `foo.workspace = true` 继承（可追加 features）；跨 crate 接口依赖的版本/特性变更须经 SE 与 backend-control 更新根 `Cargo.toml`、本 README 依赖表与 `Cargo.lock`。
- `Cargo.lock`、`web/package-lock.json`、`docs/` 必须入库（`.gitignore` 不忽略它们）。
