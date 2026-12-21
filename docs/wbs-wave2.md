# Wave 2 工作包（WBS）—— 实现、前端与测试拆分

| 项目 | 内容 |
|---|---|
| 文档 ID | `WBS-HTTPPROXY-RUST-ADMIN-W2` |
| 版本 | v1.3（2026-12-21；v1.3 记录 PM 裁决/受控契约变更：WP-10 实例监听采用每端口单 IPv6 双栈 socket，见 architecture §8.3 末注记；管理入口两 listener 规则不变；v1.1 三签门禁 + 用户新增验收要求：Java 差分 E2E 强制最终门禁与 WP-TSE-JAVADIFF，见 requirements.md §9.1 R-161/JD-01…JD-05） |
| 作者 | SE（t2；v1.1 质量门禁更新：SE） |
| 用途 | 供 PM 直接创建 Wave 2 编码/前端/测试任务；每个 WP 含建议 owner、依赖、`inScope` 路径、交付、可执行 verify 命令与验收口径 |
| 依据 | [`requirements.md`](./requirements.md)（R/AC）、[`architecture.md`](./architecture.md)、[`protocol.md`](./protocol.md)、[`api-contract.md`](./api-contract.md)、[`config.md`](./config.md)、[`quality-gate.md`](./quality-gate.md)（v1.0，立即生效） |

> **执行前提**：所有命令在 `D:\proxy\new` 下用 PowerShell 执行；Rust 命令统一经 `scripts/cargo.ps1`（WP-00 创建；因本机 harness 的 `CARGO_HOME/RUSTUP_HOME` 指向不存在目录，实际工具链在 `D:\user\application\.cargo` / `.rustup`）。依赖图中"接口"指接口骨架已落地即可开工，不要求对方整包完成；接口以 `architecture.md` §5.4 为准，偏离先消息对方并同步 SE。**路径所有权**见 `architecture.md` §4.2：各 owner 只写自己 `inScope` 的路径；发现别人路径需要修改时走消息/缺陷任务。

## 0.0 质量门禁（三签）与统一质量检查（2026-12-20 起立即生效，用户硬性要求）

> 规范全文：[`quality-gate.md`](./quality-gate.md) v1.0（Code Quality Bar + 三签门禁）；记录目录：[`reviews/`](./reviews/README.md)（索引 `review-log.md`）。本节纳入 WBS/DoD，任何 WP、修复任务、review 任务、里程碑 M0–M4、最终验收均按此执行。

- **三签流程（缺一签不算通过）**：`owner 自检（inScope 变更清单 + fmt/clippy/test/typecheck/lint/build 等实际命令与结果 + 质量自检清单）→ SE 代码/架构 review（verdict=pass|needs_revision|reject + 结构化 findings，含质量/可读性/注释/风格）→ TSE 验证（独立执行/复核 test-plan 与验收矩阵，passed|failed）→ PM 最终签署（approved|rejected）`。**三签 = SE review pass + TSE 验证 passed + PM 最终签署**；owner 自检为前置必备；SE 未 pass 前 TSE 不得签通过；不得代签/自签；任务状态 `completed` 不等于通过。
- **质量否决权**：功能正确、测试全绿不能替代质量评审；代码风格、可读性、命名/结构、公共 API/模块文档、解释"为什么"的注释、错误处理、无未解释死代码/占位/调试残留、日志与秘密脱敏、文档同步等不达标（blocker/high/medium）即使测试通过也不得 `pass`。SE 对质量项具有否决权，PM 不得单独推翻。
- **每个 WP 的 verify 现在默认包含（在其最终快照上执行并写入任务证据；按 WP 范围裁剪并注明）**：
```powershell
# Rust（在 D:\proxy\new；clippy 的 -- -D warnings 必须用此子进程形式）
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked
# 前端（进入 web/ 后；lint 为 WP-FE-0 起必须交付并零 warning）
npm ci
npm run typecheck
npm run lint
npm run build
```
- **每个 WP 的交付/验收按三签执行**：owner 完成编码/自测后不得自判通过；PM 为每个需要代码/架构把关的任务配套安排 SE review 任务（kind=review）与 TSE 验证/签署；review 未 pass 前 TSE 仅可准备测试资产、不得签通过；修复后按新 round 复审/复验；记录写入 `docs/reviews/t<task>-<scope>-r<round>.md`、里程碑 `milestone-Mn.md`、最终 `final-signoff.md` 并在 `review-log.md` 登记。**任何里程碑/最终验收声明"通过"前必须核对三签记录齐全。**
- **当前状态（2026-12-20）**：M0（WP-00）t6 round 1 = `needs_revision`（F-01 high/F-02 medium/F-03 low，详见 `reviews/t6-wp00-r1.md`）；t15（backend-control 修复）→ t16（SE 复审）→ TSE 验证 M0 → PM 签署；M0 三签完成前 WP-01…WP-04 不得按 PM 依赖放行。t7（FE-0）及后续全部评审同样按本门禁执行。

## 0. 波次与依赖总览

| WP | 名称 | 建议 owner | 依赖 | 建议批次 |
|---|---|---|---|---|
| WP-00 | 工程脚手架、cargo 包装脚本、公共 crate 桩、README 骨架 | backend-control | — | 1 |
| WP-01 | `httpx-types` 领域类型/配置校验/错误/IP 白名单工具 | backend-control | WP-00 | 1（WP-00 后立即） |
| WP-02 | `httpx-tls` 服务端/目标 TLS 助手 | backend-core | WP-00 | 1 |
| WP-03 | `httpx-proto` HPX3 编解码 | backend-core | WP-00 | 1 |
| WP-04 | `httpx-metrics` 注册表/快照/SQLite/历史 | backend-control | WP-00（+WP-01 可选） | 1 |
| WP-05 | `httpx-tunnel` 隧道会话/客户端连接/zstd/流控/目标转发 | backend-core | WP-02、WP-03、WP-04（接口） | 2 |
| WP-06 | `httpx-proxy` 实例代理入口/客户端池/限额/SSE 桥接 | backend-core | WP-01、WP-03、WP-04、WP-05（接口） | 2–3 |
| WP-07 | `httpx-client` 二进制 | backend-core | WP-02、WP-05 | 3 |
| WP-08 | `httpx-server` 基础：CLI/bootstrap/管理 TLS/静态托管/日志/关闭 | backend-control | WP-00、WP-01、WP-02 | 2 |
| WP-09 | 认证会话/CSRF、登录防护、bans 热加载、审计存储 | backend-control | WP-08、WP-01 | 3 |
| WP-10 | 配置存储热生效 + 实例管理器（生命周期/自动恢复） | backend-control | WP-01、WP-04、WP-06（接口）、WP-08、WP-09 | 3–4 |
| WP-11 | REST API 汇总、路由/静态装配、HTTP 冒烟脚本、README | backend-control | WP-04、WP-06、WP-07、WP-08、WP-09、WP-10 | 4 |
| WP-FE-0 | Next.js 脚手架、静态导出、API 客户端、登录页、AppShell | frontend | —（依 `api-contract.md`） | 1（立即可开始） |
| WP-FE-1 | 总览 + 实例管理（表单/令牌面板/操作） | frontend | WP-FE-0 | 2 |
| WP-FE-2 | 配置页 + 指标页（历史趋势/图表） | frontend | WP-FE-0 | 2 |
| WP-FE-3 | 日志 + 审计 + 封禁页 | frontend | WP-FE-0 | 2–3 |
| WP-QA-AUTH | 鉴权/封禁/配置/实例/前端功能与安全 E2E（qa-auth） | qa-auth | WP-08…WP-11、WP-FE-1/2/3、TSE 测试计划 | 3–5（测试先行编写，联调后执行） |
| WP-QA-PROXY | 数据面/多客户端/断连重连/SSE/压缩/限额/性能 E2E（qa-proxy） | qa-proxy | WP-05…WP-07、WP-11、TSE 测试计划 | 3–5（同上） |
| WP-TSE-ACCEPT | 测试计划/验收矩阵/自动化汇总/最终验收报告 | tse | 全部实现与 QA WP | 1–5（计划先行，验收收尾） |

**里程碑（供 PM 排期/简报）**：
- **M0（WP-00 完成）**：`scripts/cargo.ps1` 可用、workspace 桩 `cargo check --workspace` 通过、所有 owner 可并行开发；frontend 同时启动 WP-FE-0。
- **M1（接口就绪）**：WP-01/02/03/04 完成（或至少 `httpx-types` 配置结构、`httpx-proto` 消息结构、`httpx-metrics::Metrics` 埋点签名可编译 + 最小行为）；backend-core 可全速 WP-05/06/07，backend-control 可 WP-08/09/10。
- **M2（核心库就绪）**：WP-05/06/08 单测通过；FE-0/1/2/3 构建通过；WP-09/10 单测通过。
- **M3（可联调）**：WP-07/11 完成，`scripts/smoke.ps1` 通过；QA 全套 E2E 可运行。
- **M4（验收）**：WP-QA-AUTH、WP-QA-PROXY、WP-TSE-ACCEPT 完成；验收矩阵 R-01…R-144 全部有结论；PM 组织最终验收。

**任务创建模板（PM）**：`subject`=WP 名称；`description`=本文件该 WP 的"目标/交付/说明"+"接口依赖"+**质量门禁（`quality-gate.md` §2/§3 适用清单与 §0.0 命令；三签：owner 自检 → SE review → TSE 验证 → PM 签署）**；`owner`=建议 owner；`dependencies`=依赖 WP（在对应任务创建后指向任务 ID；代码/前端/脚本任务另需依赖其 SE review 任务与 TSE 验证签署）；`inScope`=该 WP 路径列表；`verify`=该 WP 的验证命令 + §0.0 质量命令（fmt/clippy/test 或 typecheck/lint/build，按范围）；`acceptance`=该 WP 的验收口径（R/AC 编号 + 可观察结果 + 质量门禁：SE verdict pass、TSE passed、PM 签署，缺一不算通过）。每个实现 WP 由 PM 配套创建 SE review 任务与 TSE 验证/签署；review 任务本身亦按三签归档（SE verdict → TSE 核验证据 → PM 签署）。测试缺陷由 PM 按缺陷单另建修复任务（owner 按模块归属），不在本 WBS 预列。

---

## WP-00 · 工程脚手架、工具链包装与公共 crate 桩

- **owner**：backend-control（耗时最短，优先落盘，解除全员阻塞）
- **依赖**：无
- **inScope 路径**：`Cargo.toml`（workspace）、`Cargo.lock`、`.gitignore`、`scripts/cargo.ps1`、`scripts/verify.ps1`、`crates/httpx-types/Cargo.toml`+`src/lib.rs`（仅桩，可空）、`crates/httpx-tls/`、`httpx-proto/`、`httpx-tunnel/`、`httpx-proxy/`、`httpx-client/`、`httpx-metrics/`、`httpx-server/`、`httpx-testkit/` 的 `Cargo.toml` 与最小 `src/lib.rs`/`src/main.rs` 桩、`README.md`（骨架）、`rust-toolchain.toml`（可选，不强制）
- **交付/说明**：
  1. workspace 包含：`httpx-types`、`httpx-tls`、`httpx-proto`、`httpx-tunnel`、`httpx-proxy`、`httpx-client`、`httpx-metrics`、`httpx-server`、`httpx-testkit`（成员名与目录见 architecture §4）。`resolver = "2"`；workspace 公共 `[workspace.package] version = "0.1.0"`、`edition = "2021"`；`httpx-client`、`httpx-server` 为 bin crate（同名 lib + `src/main.rs`）；其余为 lib。依赖方向必须符合 architecture §4.1（不得出现反向依赖/环）。**根 `Cargo.toml` 同时提供 `[workspace.dependencies]`**（跨 crate 接口与公共基础依赖主版本目录，按 architecture §3.2；成员一律 `foo.workspace = true` 继承，不得另写外部版本）与 `[workspace.lints.cargo] unused_workspace_dependencies = "allow"`（带 why 注释的**临时脚手架 allow**：WP-00 桩不继承任何依赖，Cargo 1.100 会对未继承项告警；待 WP-11 收口时移除 allow 并确认无 unused 告警、清理未使用条目）；**9 个成员 `Cargo.toml` 末尾含 `[lints] workspace = true`**（纯 lint 继承，t15 范围裁决授权 backend-control 一次性为全部成员追加；backend-core 的 5 个 manifest 仅追加此两行，不改其他内容）。
  2. `scripts/cargo.ps1`：强制 `CARGO_HOME=D:\user\application\.cargo`、`RUSTUP_HOME=D:\user\application\.rustup`、把 `D:\user\application\.cargo\bin` 加入 PATH，转调真实 `cargo.exe` 并传递 `@args`/退出码（代码见 architecture §13.3）。若路径不存在，脚本回退直接调用 PATH 中的 `cargo` 并打印提示（可移植）。
  3. `scripts/verify.ps1`：基础校验（`cargo check --workspace`、`cargo test --workspace`；后续 owner 可扩展，但需保持通过）。
  4. `.gitignore`：`/target`、`web/node_modules`、`web/.next`、`web/out`、`data/`、`*.log`、`metrics*.db*`、`.DS_Store` 等（不得忽略 `Cargo.lock`/`package-lock.json`/`docs`）。
  5. `README.md` 骨架含：项目一句话、目录结构、环境要求（Rust stable ≥1.100、Node ≥20.9/实测 24.13.0、npm 11.6.2、`scripts/cargo.ps1` 用法）、后续章节占位。
  6. 桩代码 `cargo check --workspace` 通过（不引入实际依赖亦可；各 owner 随后在自己 crate 的 Cargo.toml 中加依赖）。
- **verify 命令**（2026-12-20 起同时适用 `quality-gate.md` §0.0；t15 修复须同时关闭 t6 findings F-01/F-02/F-03 并补 in-process `2>&1` 回归）：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 --version            # 期望：cargo 1.100.1 (...)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check --workspace    # 期望：exit 0，无错误
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings   # 期望：exit 0，0 warnings
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1                     # 期望：exit 0
# t15 回归（会话内直接调用并合并 stderr 不得误报；修复后必须均为 exit 0 / $LASTEXITCODE=0）：
#   & .\scripts\cargo.ps1 --version 2>&1 | Select-Object -Last 1
#   & .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2
#   & .\scripts\verify.ps1 2>&1 | Select-Object -Last 3
```
- **验收口径**：R-01、R-10、R-140（锁文件/可复现基础）；AC 对应：workspace 结构/脚本可用/桩可编译；`Cargo.lock` 已生成；不修改 `origin/`；**质量门禁**：`quality-gate.md` RQ/SC 清单无未关闭 blocker/high/medium（含 t6 F-01/F-02/F-03），owner 自检证据齐全，SE review pass → TSE 验证 passed → PM 最终签署（缺一不算通过）。

---

## WP-01 · `httpx-types`：共享领域类型、配置校验、错误与 IP/白名单工具

- **owner**：backend-control
- **依赖**：WP-00
- **inScope 路径**：`crates/httpx-types/**`
- **交付/说明**（按 architecture §5.1/§5.2/§10.1）：
  1. `config.rs`：`ServerConfig`（15 写字段）、`ServerConfigPatch`（Option 字段；`#[serde(deny_unknown_fields)]` 或等价严格解析，未知键可定位到字段名）、默认值常量、范围常量、`LogLevel`、`TargetScheme`、`InstanceCreate`、`InstancePatch`、`InstanceConfig`、`InstanceStatus/InstanceState/DesiredState/InstanceView`、`validate_server_patch`（类型/范围/枚举/`adminBind`/tls 成对性）、`validate_instance_create`、`validate_instance_patch`（名称/端口互异/目标/列表/数值/令牌）、`apply_*` 纯函数。**字段名/默认值/范围与 `config.md` §3/§4 逐项一致**；序列化 camelCase、时间 RFC3339 毫秒。
  2. `error.rs`：`ApiError`、`ErrorCode`（`BAD_REQUEST, UNAUTHENTICATED, INVALID_CREDENTIALS, CSRF_INVALID, NOT_FOUND, METHOD_NOT_ALLOWED, PORT_CONFLICT, PORT_IN_USE, NAME_CONFLICT, INSTANCE_RUNNING, PAYLOAD_TOO_LARGE, VALIDATION_FAILED, IP_BANNED, INTERNAL_ERROR`）、`FieldError { field, message }`，便捷构造器（validation/conflict/not_found 等）。
  3. `net.rs`：`normalize_ip(IpAddr) -> String`（IPv4-mapped→IPv4；IPv6 压缩小写）；`parse_whitelist(&[String]) -> Result<ParsedWhitelist, String>`（trim、丢弃空与 `#` 注释、逐项 `IpAddr`/`IpNet` 解析、保留顺序文本）；`whitelist_allows(&ParsedWhitelist, IpAddr) -> bool`（空=全部放行）；`normalize_path(&str) -> String`（路径规范化，可放此 crate 或 metrics，二者协调；建议此处实现，供 metrics/proxy 共用）；`normalize_method(&str) -> &'static str`。
  4. `target.rs`：`TargetSpec { scheme, host, port, tls_insecure }`、`validate_target_host`、`authority_for_host_header`（默认端口省略、IPv6 方括号）、`normalize_target_host`。
  5. `time.rs`：`format_rfc3339_millis(DateTime<Utc>)`、解析辅助（接受 `Z`/偏移）。
  6. 单测：默认值/JSON 字段名快照、范围边界（每个数值字段 min-1/min/max/max+1）、严格类型（字符串数字/浮点/布尔/null）、未知/只读字段、名称/端口/目标/白名单/令牌校验、`normalize_ip`（`::ffff:127.0.0.1`→`127.0.0.1`、`::1`、大小写 IPv6）、CIDR、路径规范化示例（`/users/123→/users/#` 等）、RFC3339 格式。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-types
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check -p httpx-types --all-targets
```
- **验收口径**：R-20、R-35、R-37、R-38、R-83、R-86、R-92、R-93、R-105（规范化）；AC-35.2/35.3/35.4、AC-37.1–37.4（纯校验部分）、AC-92.1–92.3、AC-105.1/105.4、AC-20.4（规范化部分）；单测全绿。字段/默认值被 api-contract 示例引用一致。

---

## WP-02 · `httpx-tls`：服务端 TLS 材料与客户端/目标 TLS 配置

- **owner**：backend-core
- **依赖**：WP-00
- **inScope 路径**：`crates/httpx-tls/**`
- **交付/说明**：
  1. 启动时 `ring::default_provider().install_default()`（或提供 `init_crypto()` 由两二进制调用一次）；依赖 `rustls 0.23`+`ring`+`tls12`、`tokio-rustls 0.26`+`ring`+`tls12`、`rustls-pemfile`、`rustls-native-certs`、`rcgen`（ring 后端）；不启用 aws-lc-rs。
  2. 服务端：`load_or_generate_server_tls(cert: Option<&str>, key: Option<&str>, data_dir: &Path) -> Result<ServerTlsMaterial>`：配置路径（相对 dataDir/绝对）读取 PEM、校验 cert/key 解析与配对；两者 None 时使用 `<dataDir>/tls/self-signed.crt|key`（缺失生成；存在则校验；损坏/不配对 → 错误，不覆盖）；`validate_server_tls_pair(cert,key,data_dir)`（只校验不落盘）；`TlsAcceptor` 由 `ServerConfig::with_single_cert` 构造，TLS1.2/1.3（rustls 默认版本范围；显式 `with_protocol_versions(&[&TLS13,&TLS12])`），不要求 client auth。自签：SAN DNS localhost / IP 127.0.0.1 / IP ::1；PEM 输出；私钥权限说明。
  3. 客户端：`build_client_tls_connector(server_host: &str, tls_ca: Option<&Path>, insecure: bool) -> Result<TlsConnector, TlsError>`：默认 native roots 校验链+主机名；`tls_ca` 提供时以该 PEM 证书作为信任锚（替换默认 roots），仍校验主机名；`insecure` 自定义 `ServerCertVerifier` 全部放行（仅显式）；返回 `TlsConnector`（客户端用 `server_host` 作 SNI）。
  4. 目标侧：`build_target_tls_config(target_host: &str, insecure: bool) -> Result<rustls::ClientConfig, TlsError>`：默认 native roots 校验证书链+主机名（`target_host`）；`insecure=true` 危险 verifier；ALPN 可选 `http/1.1`；供 `httpx-tunnel::forward` 使用。
  5. 单测：自签生成到临时目录、SAN 检查（用 rustls 解析或 x509 检查）、再次调用不覆盖、坏 PEM/不配对报错、只配置单字段由 ConfigStore 校验（此处测试 helper）；`insecure` connector 可建立自签连接、默认 connector 拒绝自签。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-tls
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 tree -p httpx-tls --prefix none | Select-String -Pattern 'aws-lc'; if ($LASTEXITCODE -ne 0) { exit 1 }   # 期望：无输出
```
- **验收口径**：R-04、R-53、R-84（TLS 构建部分）；AC-04.1–04.4（服务端 TLS 生成/校验/不泄露/失败策略，配合 WP-08 端点最终验收）；AC-53.1–53.4、AC-84.1–84.3（TLS 配置部分）。

---

## WP-03 · `httpx-proto`：HPX3 v3 线缆编解码（纯同步）

- **owner**：backend-core
- **依赖**：WP-00
- **inScope 路径**：`crates/httpx-proto/**`
- **交付/说明**（严格按 `protocol.md`）：
  1. `frame.rs`：10 字节帧头、`FrameType`（预认证 0x20–0x22；认证后 0x01–0x09）、`Flags::END_STREAM=0x01`、`Frame { typ, flags, stream_id, payload: Bytes }`、按阶段/类型长度上限校验（`MAX_PREAUTH_HELLO=512`、`MAX_AUTH_OK=1024`、`MAX_REJECT=512`、`MAX_REQUEST_OVERHEAD=262144`、`MAX_RESPONSE_FIRST_PAYLOAD=196608`、`MAX_SSE_HEAD_PAYLOAD=131072`、`MAX_ABORT=259`、`TARGET_RESULT_LEN=40`、`WINDOW_UPDATE_LEN=4`、`MAX_CHUNK=65536`、`INITIAL_WINDOW=1048576`、`MAX_BODY_HARD_LIMIT=1073741824` 等），`FrameCodec`（读/写，含最大长度参数/上下文）。
  2. `codec.rs`：大端整数读写（`Reader`/`Writer` 或函数）、`bstr`（u16 len）、`headers` 块（count≤512、name 1–256、valueCount 1–64、value≤65535；编码总长上限）、边界检查与 `ProtoError`（Truncated/InvalidUtf8/TooLarge/UnknownType/InvalidFlags/InvalidStreamId/LengthMismatch 等）。
  3. `messages.rs`：`ClientHello`、`ServerAuthOk`、`ServerReject`（+code 枚举）、`RequestMsg`、`ResponseFirst`、`SseHead`、`AbortMsg`（+`AbortCode` 枚举 1–10 与映射元数据）、`TargetResultMsg`（40 字节精确）、`WindowUpdate`、`Heartbeat`（空）；encode/decode 纯函数、严格长度校验（多余/不足报错）。
  4. 单测：每种消息 golden 向量（至少 1 正例+截断/超长/非法字段负例）、帧头上限（length=0xFFFFFFFF 不分配直接报错）、headers 限制、保留 flags 拒绝、streamId 规则辅助、`TARGET_RESULT` 精确 40 字节、`bstr` 长度边界、UTF-8 校验。测试向量写入 `tests/` 或内联注释，供 WP-05 与 QA 协议测试对照。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-proto
```
- **验收口径**：protocol.md §3–§7；R-57、R-139（帧边界/长度炸弹）、R-145 边界（不识别 HPX2）；HPX3 编解码/拒绝非法输入的对应单测全绿。

---

## WP-04 · `httpx-metrics`：指标注册表、快照、调度与 SQLite 历史

- **owner**：backend-control
- **依赖**：WP-00（可并行使用 WP-01 的 `normalize_path`/`normalize_method`；若尚未就绪可先内联同逻辑，后切到 `httpx-types`）
- **inScope 路径**：`crates/httpx-metrics/**`
- **交付/说明**（按 architecture §10.1–§10.3、`api-contract.md` §4.8）：
  1. `Metrics` 句柄 + 埋点方法（**WP-04 的第一个提交**先落接口骨架：architecture §5.4 所列签名可编译，供 WP-05/06 并行接入；再完成全部计数实现）。计数口径严格按 requirements R-101…R-106 与 architecture §10.1（含"代理拒绝类不计 errors"、SSE 计数规则、target_outcome 口径、状态类、分桶、峰值、per-IP/path 上限/overflow、方法/状态类预置键）。
  2. `Snapshot`/`InstanceSnapshot`/`SnapshotSet` 结构和 `GET /api/metrics/snapshot` 输出 JSON（与 `api-contract.md` §4.8 示例字段一致；`enabled=false` 简化形态）；`build_snapshots()` 返回全局+每实例；`instanceId` 过滤逻辑由调用方/服务选择。
  3. `MetricsService`：初始零快照、1s 速率采样、周期汇总任务（enabled/interval/limits 热配置、`notify_config_changed`、≤2s 生效）、`storage`/`process`（用 `sysinfo` 或平台 API；选型写入 README/Cargo.lock）、关闭时最终入队并排空。
  4. SQLite store：DDL/索引/视图（architecture §10.3 精确 DDL）、独立写线程 + `sync_channel(64)` 有界队列（满则 dropped）、批量事务（≤16 快照）、WAL、`writeFailures/lastWriteMs`、保留期清理（按 `metricsRetentionDays`，每小时至少一次，四表）、`history(metric, range, instanceId)`、`trend_totals(since, instance)`（只读连接）。
  5. 单测：按 AC-101.x/AC-102.x/AC-103.x/AC-104.x/AC-105.x/AC-106.x/AC-108.x/AC-109.x/AC-110.x/AC-112.x 设计：计数口径表、桶边界（10ms 落 `10ms`；1024B 落 `1KB`；5001ms 落 `>5s`）、路径规范化、overflow 与沿用快照、零值跳过/无 total、视图查询、保留期清理（手工插入旧行）、禁用/恢复、速率窗口、队列满 dropped、DB 不可写隔离、history 1m/10m/1h/24h、SQLite 文件路径 `<dataDir>/metrics/metrics.db`。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-metrics
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check -p httpx-metrics --all-targets
```
- **验收口径**：R-99…R-112（除需真实代理流量的端到端部分由 WP-11/QA 验收）；AC-100.1/100.3（快照结构/禁用形态）、AC-101.1–101.6（单元级计数口径）、AC-102.1–102.3、AC-103.1–103.3、AC-104.1–104.4（由 WP-05/06 调用埋点 + 单测）、AC-105.1–105.4、AC-106.1–106.3、AC-107.1–107.3、AC-108.1–108.4、AC-109.1–109.3、AC-110.1–110.3、AC-112.1–112.2（尽力/单元）；单测全绿。

---

- **接口/口径同步（2026-12-21 t41/t42，最终）**：`request_admitted(instance, &RequestMeta) -> RequestCtx`，新增 `request_body_read_ctx/request_completed_ctx/request_failed_ctx/sse_event_ctx/sse_completed_ctx/sse_aborted_ctx/target_outcome_ctx`；**WP-05/06/07 的多并发/热禁用生命周期必须用 `*_ctx`**（每令牌终态恰好一次；target_outcome_ctx 在终态前；untracked 请求跳过无令牌埋点；旧无令牌方法仅单请求顺序兼容）。跨周期完成按令牌重插当前周期行（requests=0、bytes/errors 累加、in_flight saturating）；禁用期新请求 untracked no-op，禁用前 tracked 请求仍结构性回收 in-flight/target/active/per-IP inFlight 与 `tunnel.closes` 配对（不采集）；re-enable 后 gauge 真实、累计不清零。`storage.written` 仅真实实例快照（system 行/仅 usage 事务不计）、`lastWriteMs`=最近成功单事务/chunk 耗时（失败不覆盖）；≤16 快照/chunk 多事务、部分成功如实计。详见 architecture §10.1–§10.3、api-contract §4.8/§6.6 与 `docs/reviews/wp04-httpx-metrics-r2.md`；t40 WP-05 任务描述请由 PM 按此修正为 `*_ctx` 接口。
---

## WP-05 · `httpx-tunnel`：隧道传输、复用、流控、压缩、目标转发

- **owner**：backend-core
- **依赖**：WP-02、WP-03、WP-04（Metrics 接口）；本 WP 内先落 `zstd_stream` 与 loopback/duplex 测试（不依赖真实 TLS）
- **inScope 路径**：`crates/httpx-tunnel/**`
- **交付/说明**（按 architecture §9.4/§9.6、`protocol.md`）：
  1. `zstd_stream.rs`：双向 zstd 流（每帧 flush、流式增量解码）；优先 `async-compression`（zstd/tokio），若不满足 flush 语义改用 `zstd` 专用线程；单测验证"写入小帧→对端在无 EOF 情况下立即可读"与大量随机数据。
  2. `server.rs`：`accept_tunnel(stream, cfg, cancel)`：10s 预认证超时、`CLIENT_HELLO` 校验、常量时间令牌比较、`SERVER_REJECT` / `SERVER_AUTH_OK`、切换 zstd、reader/writer/heartbeat 任务、per-stream 有界队列、`TunnelSession::{client_id, is_closed, closed, close, request}`、ABORT/TARGET_RESULT 处理、流控 `WINDOW_UPDATE`（按 architecture §9.4 归还时机）、协议错误关闭连接；`metrics` 埋点（frames/wire/payload/heartbeat/opened/closed/target_outcome/errors）。
  3. `client.rs` + `forward.rs`：`run_client_connection`（或 `TunnelClient`）：`CLIENT_HELLO`、读 `AUTH_OK/REJECT`、zstd、读 `REQUEST`、并发任务调用 `TargetForwarder`（hyper 1 HTTP/1.1 client + tokio-rustls；raw URI 保真；connect/response-header 超时；SSE 判定与逐块；错误分类→ABORT/TARGET_RESULT）；客户端发送信用窗口（`Notify` 等待）、分块、`TARGET_RESULT` 发送。`AUTH_OK` 参数生效（target、level、heartbeat、maxBody、timeouts、tlsInsecure、window/chunk）。
  4. 单测/集成（`tokio::io::duplex` + 本地 Python/Rust echo/SSE 目标可选）：覆盖 AC-50.1/50.2（令牌）、AC-54.x、AC-57.1–57.3（并发乱序）、AC-58.1–58.4（压缩/级别/SSE 在途保真/延迟）、AC-59.1–59.3（心跳/半开/恢复）、AC-62.x（多客户端分发可由 proxy 测试）、AC-64.1 语义（新连接恢复）、AC-67.1/67.2（raw path/absolute-URI 保真——duplex 下模拟服务端已提取 path）、AC-69.1–69.3、AC-70.x（头策略可由 forward 单测）、AC-71.x/72.x（响应保真/压缩体/gzip）、AC-73.1（8 MiB 往返）、AC-74.x（413 入口层在 proxy，但 REQUEST 上限校验在此）、AC-75.1–75.3（SSE 时序/结束/无总超时）、AC-76.1–76.4（中断/取消/指标）、AC-77.1（慢消费者/窗口）、AC-78.1（50 并发混合）、AC-79.x（并发上限在 proxy，隧道层支持多流）、AC-80.x/81.x（语义验证）、AC-82.1–82.4（错误映射/超时/目标 TLS insecure/SSE 不超时）、AC-84.1–84.3、AC-139.1（原始畸形帧/超大长度关闭连接）。
  5. 明确不引入 `reqwest`；`cargo tree -p httpx-tunnel --prefix none | Select-String aws-lc` 必须无输出。所有公共同步类型/方法签名与 architecture §5.4 一致（允许附加参数，如 `peer: SocketAddr`；偏差先消息 backend-control）。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-tunnel
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 tree -p httpx-tunnel --prefix none | Select-String -Pattern 'aws-lc'; if ($LASTEXITCODE -ne 0) { exit 1 }   # 期望：无输出
```
- **验收口径**：R-50、R-53、R-54、R-57、R-58、R-59、R-62、R-63、R-64、R-65、R-66…R-82（隧道/转发核心部分）、R-84、R-104、R-139；上面列出的 AC 单测/集成通过（与 proxy/真实进程相关的部分由 WP-06/07/11 与 QA E2E 复核）。

---

- **接口同步（2026-12-21 t41/t42；WP-05/06 强制）**：Metrics 埋点必须使用 `request_admitted` 返回的 `RequestCtx` 与 `*_ctx` 方法（`request_body_read_ctx/request_completed_ctx/request_failed_ctx/sse_event_ctx/sse_completed_ctx/sse_aborted_ctx/target_outcome_ctx`；终态每令牌一次；untracked 请求跳过 `target_dispatched`/`sse_started`/`tunnel_opened` 等无令牌事件；旧 `request_*`/`sse_*`/`target_outcome` 无令牌方法只作单请求顺序兼容，多并发/热禁用禁用）。另按协议/编码 WP 交接：发送 REQUEST 必须使用 **`RequestMsg::encode_with_max_body(maxRequestBodyBytes)`**（`encode()` 仅 1 GiB 硬上限；`FrameCodec::post_auth` 只限帧总长、不解析 bodyLen）；接收同流第 2+ 个 RESPONSE 帧必须先调用 **`validate_response_body_chunk`**（1..=65536；FrameCodec 帧级 RESPONSE 上限 196608 为首帧上限）；`ClientHello.token` Debug 已脱敏但实际 token 仍不得写日志/持久化。详见 architecture §10.1–§10.3、protocol §6、`wp04-httpx-metrics-r2.md`、`wp03-httpx-proto-r2.md`。
- **实现定稿补充（SE t62/t64，2026-12-21 定稿）**：SE 接受 `TunnelSession::request_with_ctx(req, RequestCtx)` 命名与兼容扩展（保留 `OutboundRequest` 四字段与 `request(req)` 签名）：WP-06 采集路径一律用 `request_with_ctx(req, ctx.clone())`；`request(req)` 不产生 target 指标（仅 metrics disabled/单测/兼容）。顺序：仅 tracked ctx 且 REQUEST 写出并 flush 后 `target_dispatched(instance, body_len)` 一次；收到 TARGET_RESULT 后 `target_outcome_ctx(&ctx, …)` 一次；异常（下游断开/future Drop/连接关闭/无 TARGET_RESULT）补 `TargetOutcome::cancelled(0, elapsed)` 一次；`target_outcome_ctx` 早于 request_with_ctx/TunnelChunkStream 交付终态，使 proxy 的 `request_completed_ctx/request_failed_ctx/sse_*_ctx` 晚于其并正确消费 `TargetErrorCredit`；untracked/legacy 无 target 指标；发送 REQUEST 用 `RequestMsg::encode_with_max_body(maxRequestBodyBytes)`、同流第 2+ RESPONSE 先 `validate_response_body_chunk`。SE 接受目标转发 raw_target 原样 origin-form + 连接固定 TargetSpec/Host=authority（独立连接、无池化/重试/重定向/自动解压；%2F/../ // 等保真、无 SSRF；响应头名 hyper 小写化/值多值保真，JD-H-07 大小写不敏感名约定）。**偏离①最终方案（t63 修复、SE t64 复审通过）**：① `SSE_CHUNK` 每流 `SseQueue`（连续 `BytesMut` 载荷 + RLE 帧长度元数据 `VecDeque<SseRun{len:u32,count:u32}>`，8B/段）双硬上界——载荷 `outstanding_bytes` ≤ `initialWindow` 1 MiB（超窗协议错误）；段数硬上限 `MAX_PENDING_SSE_RUNS=65,536`（元数据 ≤512 KiB，超限协议错误）；每流 SSE 待消费内存约 1 MiB+512 KiB（与事件数无关；1B×1MiB 帧仅 1 段）；按原始帧边界 `split_to` 零拷贝交付（一帧=一 chunk=一 sse event，逐帧归还等长信用）；普通 `RESPONSE` 仍 Buffered 整包收集（响应体内存与大小同阶，无 1MiB 窗口承诺）；客户端仅合并立即可用目标 Data 帧（≤maxChunkBytes，不等待/不增事件延迟，孤立/慢速事件立即发；sse.events/target.sseEvents 按实际发送帧数）。② 读循环不 await writer 队列：`RESPONSE`/SSE 消费只 `queue_window_credit` 累计 `pending_credits`+Notify；writer 每轮/Notify 唤醒时按流合并直接写 `WINDOW_UPDATE`（不占 256 帧写队列）；writer 写/编码失败仅记 `tunnel.send` 一次并关闭，reader 取消静默退出不误记 `tunnel.receive`。③ 响应头编码失败（普通 `ResponseFirst`/`SseHead`，如头块 >65,535B）→ `ABORT(TargetProtocolError, message≤256B)`+`TARGET_RESULT(FailedBeforeHeaders,status=0,error_kind=Protocol,request_bytes,response_bytes=0,duration_ms)`；服务端先 target outcome/credit 后交付 ABORT，`request_with_ctx` 返回 TargetProtocol、代理 502，连接与后续请求可用。④ `StreamEntry.queued` 仅 `writer_tx.send().await` 成功后置位；`!queued && !dispatched` 取消直接回滚 entry（不记 outcome/不发 ABORT），`queued && !dispatched` 走 on_request_written/ABORT。详见 `docs/reviews/wp05-httpx-tunnel-r1.md`、`wp05-httpx-tunnel-r2.md`（t64）及 architecture §9.7/protocol §8.3（已同步最终方案）。

**t79 断连挂起受控修复（SE t82 复审通过，2026-12-21）**：`request_inner` 插入 `StreamEntry` 后立即 `drop(tx)`（仅 entry 保留唯一事件 sender；全 server.rs 发送端审计无其他跨 await 克隆/泄漏）；`mark_closed` drain/drop `entry.tx` → `rx.recv()` None → `guard.disarm()` → `Err(TunnelRequestError::ClientGone)`；已 dispatched tracked 流由 `mark_closed` 恰一次 `Cancelled` outcome（target.inFlight 归还、failures/errors.target 不增、无重复 credit/error）。新增 2 条确定性断连回归（raw 客户端无 RESPONSE/ABORT/TARGET_RESULT 直接断开；真实 `run_client_connection` shutdown 下 delayed target 在途请求），均 ≤2s 返回 ClientGone、指标 opens=1/closes=1/active=0、target.requests=1/inFlight=0/failures=0/errors.target=0、errors 仅 tunnel.connection=1、packets TARGET_RESULT/ABORT=0、随后新客户端 GET /ok 成功；既有 20 条 e2e 与 lib/doctest 全保持（共 31 passed）。WP-06 proxy 的 `select!(request_future / session.closed())` 规避仍保留为防御；本修复为 t64/t73 后的受控后续，不改写其历史；TSE 补验（含红测证据归档/direct tunnel ClientGone/proxy 断连回归）通过后 PM 关闭缺陷项，详见 `docs/reviews/wp05-httpx-tunnel-r3.md`。

---

## WP-06 · `httpx-proxy`：实例代理入口、客户端池、限额与 SSE 桥接

- **owner**：backend-core
- **依赖**：WP-01、WP-03、WP-04、WP-05（`TunnelSession`/`TunnelResponse` 接口）
- **inScope 路径**：`crates/httpx-proxy/**`
- **交付/说明**（按 architecture §5.4/§9.2/§9.3）：
  1. `runtime.rs`：`ProxyRuntime`（`ArcSwap<HotProxyConfig>`、客户端池 round-robin、`ClientLease`、在途计数/并发上限/accepting、`update_hot`、`connected_clients`、`inflight`、`wait_idle`、`close_all_clients`、`request_stop`、`finish_stop(grace)`）；按 §5.4 签名供 `httpx-server` 调用。
  2. `listener.rs` + `service.rs`：TLS listener accept 循环（rustls acceptor、hyper 连接驱动、取消/优雅关闭）；请求管线严格按 §9.2 顺序与错误映射；白名单 403 文本、405+Allow、413（CL/分块）、503 `CONCURRENCY_LIMIT`/`NO_CLIENT_CONNECTED`/`SERVICE_UNAVAILABLE`、502/504、SSE 桥接（`Body::from_stream` + Drop 守卫取消/`ABORT` 语义通过 `TunnelChunkStream::abort`）、头过滤/`Host`、`HEAD/204/304` Content-Length、访问日志字段、Metrics 埋点调用（`request_admitted/request_body_read/request_completed/request_failed/sse_*`、`target_dispatched`、`error`）。
  3. `headers.rs`：请求/响应头过滤固定集合 + `Connection` 逐项 + 伪头；`is_sse_content_type`；Host 权威格式。
  4. `spawn_instance_servers(instance_id, config, listeners, acceptor, metrics, cancel)`：为 proxy+tunnel 两端口起 accept 循环；隧道 accept：TLS 握手超时 10s、`accept_tunnel` 认证、成功 `runtime.add_client(session)` + lease、失败日志/指标 `tunnel.client`；每连接/每地址族共享 runtime；`cancel`/`finish_stop` 行为。
  5. 单测：用 `tokio::io::duplex`/注入 mock session 或本地 TLS（自签）+ 测试 Router：AC-39.1–39.3（不等待客户端/幂等）、AC-41.2（在途宽限/强制）、AC-42.1–42.3、AC-45.x（多实例隔离可由 server 集成）、AC-46.x、AC-47.x、AC-49.x（并发串行化可在 server）、AC-62.1–62.3（round-robin/不重发）、AC-63.1–63.4、AC-64.1–64.3、AC-66.1–66.3、AC-67.1–67.4、AC-68.1–68.3、AC-69.1–69.3、AC-70.1–70.3、AC-71.1–71.4、AC-72.1–72.3、AC-73.1–73.2、AC-74.1–74.2、AC-75.1–75.3、AC-76.1–76.4、AC-77.1–77.2、AC-78.1–78.2、AC-79.1–79.3、AC-80.1–80.3、AC-81.1–81.3、AC-82.1–82.4、AC-83.1–83.4（白名单在 proxy 实现）、AC-85.1–85.3、AC-101.1–101.6（经真实服务管线 + Metrics）、AC-102.1–102.3、AC-103.1–103.3、AC-104.2–104.4（经真实隧道/mock）、AC-139.1–139.2（连接层健壮性）。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-proxy
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check -p httpx-proxy --all-targets
```
- **验收口径**：R-39、R-41–45、R-47、R-49、R-62–R-64、R-66…R-85、R-101…R-104、R-139；上述单测全绿（与真实二进制/多进程相关的最终以 WP-11 + QA E2E 复核）。

- **并发峰值口径（SE t78 R-02 裁定、PM 同意，2026-12-21）**：WP-06 的并发限制验收以实际持有并发名额/被转发目标的并发为准——`runtime.inflight()`≤`maxConcurrentRequests`、`target.inFlight` 峰值=`maxConcurrentRequests`、目标同时收到的在途请求数≤上限（AC-79.2 澄清，见 requirements.md）；`gaugePeaks.requests.inFlight` 为 metrics 层“已 `request_admitted` 且未终态”的观测口径，被 `CONCURRENCY_LIMIT` 拒绝的请求在 `request_admitted`→`try_acquire` 失败→`request_failed_ctx` 窗口内短暂计入，允许 `> maxConcurrentRequests`（maxConc=2 时可为 3，多线程并发拒绝瞬时可能更高），TSE **不得断言 `gaugePeaks.requests.inFlight == maxConcurrentRequests`**；拒绝仍须计入 `http.requests`/`requests.failed`/5xx（R-79 不变），不改 `request_admitted`→`try_acquire` 顺序、不新增 WP-04 API。TSE 应断言 target 实际并发/`target.inFlight` 峰值=2、第 3 个请求 ≤1s 返回 503 `CONCURRENCY_LIMIT` 且不转发、名额释放后恢复，并记录 `gaugePeaks.requests.inFlight` 实测值（≥上限即满足观测，不锁定等于上限）。

- **WP-06 调用方约定（SE t62，2026-12-21）**：proxy 采集路径必须 `request_admitted` 得到 `RequestCtx` 并调用 `TunnelSession::request_with_ctx(req, ctx.clone())`（不得用不产生 target 指标的旧 `request(req)` 做采集）；同一 ctx 用于 tunnel 的 target_dispatched/outcome 与 proxy 的 `request_completed_ctx`/`request_failed_ctx`/`sse_event_ctx`/`sse_completed_ctx`/`sse_aborted_ctx`（每令牌终态恰好一次，晚于 tunnel 的 target_outcome_ctx）；untracked ctx 按 t42 约定跳过无令牌事件；`TunnelResponse::Streaming` 的 chunks 消费/Drop/abort 按 tunnel 约定触发 ABORT(DOWNSTREAM_CLOSED) 与取消 outcome；SSE 流逐块 `sse_event_ctx`（与 target.sseEvents 块计数一致），终止按 `sse_completed_ctx`/`sse_aborted_ctx` 消费 credit。WBS/protocol §8.3 最终方案（SE t64 定稿）：tunnel 每流 SSE `SseQueue` 双硬上界（载荷≤1MiB + RLE 段≤65,536/≤512KiB），一帧一 chunk/event 逐帧归还信用；普通 RESPONSE Buffered 无 1MiB 承诺；tunnel reader 不等待 writer（pending credits 由 writer 合并直发 WINDOW_UPDATE）；proxy 需知悉 `sse.events`/`target.sseEvents` 按实际 `SSE_CHUNK` 发送帧数计（客户端仅合并已就绪 Data 帧，不等待/不增延迟），逐块 `sse_event_ctx` 与帧数一致；`request_with_ctx` 顺序/终态约定同 WP-05 与 architecture §9.7。

---

## WP-07 · `httpx-client` 二进制：无界面 CLI、重连、退出码

- **owner**：backend-core
- **依赖**：WP-02、WP-05
- **inScope 路径**：`crates/httpx-client/**`
- **交付/说明**（按 architecture §9.6、config.md §6）：
  1. `cli.rs`：clap 参数（`--server-host`、`--server-port`、`--token`、`--tls-ca`、`--insecure`、`--client-id`、`--log-level`、`--help`、`--version`）；env `HTTPPROXY_TUNNEL_TOKEN` 回退；未知/缺失/非法值 → 退出码 4；无目标参数。`--token` 不进入日志。
  2. `main.rs`/`lib.rs`：日志初始化（stdout 行格式 UTC 时间/级别/事件；`--insecure` 警告；令牌脱敏）；`build_client_tls_connector`；连接-认证-运行-断开-退避重试主循环（1/2/4/8/16/30s，认证成功重置）；信号处理（`ctrl_c` + Unix SIGTERM → 退出 0 ≤2s）；不可重试错误映射退出码（令牌拒 2、TLS 校验 3、参数 4、其他致命 1）；不退出重试场景（DNS/连接被拒/超时/断线/心跳/服务端 stop/重启/`INSTANCE_UNAVAILABLE`）。
  3. 单测：CLI 解析（缺参/未知/非法值）；退避序列；退出码映射；日志脱敏（不出现完整令牌）。`--help` 文本列出全部选项且无目标参数。
  4. 与 WP-05 协作确认 `run_client_connection` 返回类型区分可重试/令牌拒/协议致命；必要时 WP-05 增加 `ClientConnectError`。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-client
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build -p httpx-client
.\target\debug\httpx-client.exe --help
.\target\debug\httpx-client.exe; if ($LASTEXITCODE -ne 4) { exit 1 }          # 缺参 → 4
.\target\debug\httpx-client.exe --server-host 127.0.0.1 --server-port 1 --token 0123456789abcdef --target x; if ($LASTEXITCODE -ne 4) { exit 1 }  # 未知参数 → 4
```
- **验收口径**：R-52、R-53、R-60、R-61、R-65；AC-52.1–52.4、AC-53.1–53.4、AC-60.1–60.4、AC-61.1–61.3（配合真实服务端的部分由 QA E2E 复核）、AC-65.1–65.3。

---

## WP-08 · `httpx-server` 基础：CLI/bootstrap、管理 TLS/静态托管、日志、优雅关闭

- **owner**：backend-control
- **依赖**：WP-00、WP-01、WP-02
- **inScope 路径**：`crates/httpx-server/Cargo.toml`、`src/main.rs`、`src/lib.rs`、`src/cli.rs`、`src/bootstrap.rs`、`src/state.rs`、`src/config_store.rs`（**仅骨架读取/类型；完整 PATCH 由 WP-10 完成，若同 owner 可一并交付**）、`src/admin/mod.rs`、`src/admin/router.rs`（骨架）、`src/admin/static_files.rs`、`src/admin/security_headers.rs`、`src/logging/**`、`src/util/**`、`src/tls_glue.rs`
- **交付/说明**（architecture §2/§6.1/§6.2/§6.5/§10.4）：
  1. CLI（clap 或手写）与优先级（CLI > env > server.json > 默认）；`--help`/`--version` 退出 0；非法参数退出 2；启动致命错误退出 1。`scripts/cargo.ps1 build -p httpx-server` 可产出 `target/debug/httpx-server.exe`。
  2. `bootstrap`：按 architecture §2.3 初始化 dataDir/server.json（默认值/缺失补全/非法失败）、TLS 材料（httpx-tls）、日志、存储占位、绑定管理入口（dual-stack socket2 规则）、生成 admin Router（至少 `/api/health` + 静态回退）、信号与优雅关闭骨架。
  3. `util/atomic_file.rs`：原子写（tmp+rename）与读取；单测。
  4. `logging/`：tracing subscriber（stdout fmt + JSONL 文件层 + reload Handle），`LogStore` 内存环形缓冲+文件查询、过滤/游标/分页、轮转/保留期清理、脱敏兜底；`level` 语义；单测（JSONL 字段、轮转、查询过滤/分页/limit 校验、logLevel 热切换）。
  5. `admin/static_files.rs`：按 architecture §6.2 的静态托管/SPA 回退/MIME/缓存/防目录穿越；security headers 层；未知 `/api/*` 处理（依赖后续 auth 层，可先返回 404 骨架，最终由 WP-11 装配）。
  6. `scripts` 不属于本 WP（WP-11 出 smoke）；本 WP 需保证 `httpx-server --help` 与用临时 `dataDir` 启动后 `/api/health` 200（HTTPS）可手动验证。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server bootstrap:: logging:: static_files:: atomic
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build -p httpx-server
# 手动/自动化启动（临时数据目录 + 空闲端口；以下命令在 Windows PowerShell 5.1 中执行；HTTPS 自签探测用 curl.exe）
$p = 19443; $d = Join-Path $env:TEMP ("httpx-wp08-" + [guid]::NewGuid()); New-Item -ItemType Directory $d | Out-Null
$proc = Start-Process .\target\debug\httpx-server.exe -ArgumentList "--data-dir",$d,"--admin-port",$p -PassThru -WindowStyle Hidden
Start-Sleep -Seconds 3
curl.exe -sk "https://127.0.0.1:$p/api/health"   # 期望含 "status":"ok"（Windows 自带 curl.exe）
Stop-Process -Id $proc.Id -Force
```
- **验收口径**：R-02、R-03（HTTPS/明文无响应/双栈）、R-04（启动侧）、R-05/R-06/R-07/R-08（静态/路由/CLI/关闭基础）、R-113、R-116（日志级别 reload 基础）、R-138（安全头）、R-141（Windows 行为部分）；AC-02.1–02.3、AC-03.1–03.4、AC-04.1/04.4、AC-05.1–05.4、AC-06.1–06.4、AC-07.1–07.4（与 WP-11 配合完整）、AC-08.1–08.3、AC-113.1–113.4、AC-114.1–114.3、AC-116.1–116.3、AC-138.1–138.2。

---

## WP-09 · 认证/会话/CSRF、登录防护与 `bans.json` 热加载、审计存储

- **owner**：backend-control
- **依赖**：WP-08、WP-01
- **inScope 路径**：`crates/httpx-server/src/auth/**`、`src/audit.rs`（或 `src/audit/**`）、`src/admin/handlers/auth.rs`、`src/admin/middleware.rs`（认证/CSRF 提取器）
- **交付/说明**（architecture §6.3–§6.5、config.md §5、api-contract §4.1–4.3/§4.10）：
  1. `auth/password.rs`：内嵌 `ADMIN_PASSWORD_PHC`（Argon2id，用 `argon2` 生成一次，不存明文）；`verify_admin(username,password)`（常量时间语义：总是执行 verify + 用户名常量时间比较）；单测验证正确/错误/大小写/空串。
  2. `auth/session.rs`：`SessionStore`（创建/查询/过期/移除/按 IP 移除）、Cookie 解析/设置/清除、CSRF 常量时间比较；随机数源 `rand`（32 字节 hex）。
  3. `auth/login_guard.rs` + `bans_file.rs`：`Clock` trait/`SystemClock`/`ManualClock`；`BanRecord`/`GuardState`；`LoginGuard::attempt` 全分支（1–4、5/60s、6–9、10/600s、11–14、15 永久、锁定期不计数不延长、成功清零、并发原子性、触发封禁）；`persist()` 原子写 + 更新已见摘要；`parse_bans`/`serialize_bans` 规范格式；`reload_once` watcher 语义（非法保留旧状态且不覆盖坏文件/去重、外部修复加载、删除清空并重建、自身写入不回环、启动缺失/非法处理）；`snapshot_view()` 生成 `/api/bans` 记录（active/stage 派生、排序）；`ManualClock` 单测覆盖 60s/600s/永久/到期/清零/外部编辑/删除/非法文件。
  4. `audit.rs`：`AuditStore` 追加写 JSONL + fsync + 内存索引 + id 递增、`query`（过滤/cursor/排序/limit 校验）、保留期清理（原子重写）、事件构造器/脱敏；单测（重启加载/序号续接、过滤、分页、保留期、写失败错误传播）。
  5. `admin/middleware.rs`：`AuthSession` 提取器、`csrf_layer`/`CsrfVerified`、401 优先于 403；`handlers/auth.rs`：login/session/logout 按 §4.1/4.2；登录成功/失败/封禁/登出审计写入顺序（先持久化审计再返回成功；失败按 architecture §6.4/§6.5）；触发封禁失效该 IP 会话；`Set-Cookie` 属性；429 `Retry-After` 与 `ban` 对象；400 不计数（缺字段/非法 JSON/未知类型）。
  6. 单测/集成：`LoginGuard` 全分支（注入时钟；含 R-33 并发）与文件热加载/删除/非法/恢复；`AuditStore`；用 `tower::ServiceExt::oneshot` 对路由做登录 401/429/200、Cookie/CSRF、logout、审计查询；会话 TTL 用注入/短 TTL 测试。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server login_guard
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server bans
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server audit
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server auth
```
（测试模块名以实际为准；至少上述过滤器能覆盖对应单测并全绿。）
- **验收口径**：R-13…R-33、R-118…R-123（审计存储/查询/写入顺序/事件构造；API 端点装配在 WP-11）、R-115（认证/审计脱敏）；AC-13.1–13.3、AC-14.1–14.3、AC-15.1–15.4、AC-16.1–16.3、AC-17.1–17.4、AC-18.1–18.4、AC-19.1–19.4、AC-20.1–20.4、AC-21.1–21.2、AC-22.1–22.4、AC-23.1–23.3、AC-24.1–24.4（单测用时钟；E2E 真等待 1 分钟部分由 QA）、AC-25.1–25.4、AC-26.1–26.4、AC-27.1–27.6、AC-28.1–28.6、AC-29.1–29.5、AC-30.1–30.3、AC-31.1–31.2、AC-32.1–32.2、AC-33.1–33.3、AC-118.1–118.3、AC-119.1–119.3、AC-120.1–120.4、AC-121.1–121.3、AC-122.1–122.3、AC-123.1–123.3（HTTP 端点部分 WP-11 联调后复核）。

---

## WP-10 · 配置存储热生效 + 实例管理器（生命周期/自动恢复）

- **owner**：backend-control
- **依赖**：WP-01、WP-04、WP-06（`spawn_instance_servers`/`ProxyRuntime` 接口）、WP-08、WP-09
- **inScope 路径**：`crates/httpx-server/src/config_store.rs`（完整）、`src/instances/**`；REST handlers（`src/admin/handlers/{config,instances,bans,logs,audit,metrics}.rs`）若 PM 拆成独立任务则归 WP-11（同一 owner，按 WP-11 任务描述为准，避免双写）
- **交付/说明**（architecture §7/§8、api-contract §4.4–§4.10）：
  1. `ConfigStore`：启动加载/默认/补全；`get_view`；`patch` 全流程（未知键/严格类型/范围/枚举/tls 成对与文件校验/adminPort 冲突/无变化→200 不写盘/原子写 server.json/提交内存/热钩子调用/审计 config.update/返回视图）；`pendingRestart` 计算；`applyMode/readOnly`；钩子：tracing reload handle、`MetricsService::notify_config_changed`、清理任务读取、会话 TTL；单测 + 临时文件验证（含 CLI 覆盖场景通过 bootstrap 参数注入）。
  2. `InstanceManager`：`list/get/create/patch/delete/start/stop/rotate_token/auto_resume`；每实例 `op_lock`；状态机（Stopped/Running/Starting/Stopping、since、lastError、desiredState）；实例监听绑定 `bind_instance_listeners`（**2026-12-21 PM 裁决方案 B：每端口单个 IPv6 双栈 socket `[::]:port`、`IPV6_V6ONLY=false` 承载 IPv4/IPv6；IPv4 对端按 IPv4-mapped 规范化、白名单沿用 httpx-types 折叠；仅 `AddrNotAvailable`/`Unsupported` 允许 warn 降级 IPv4-only `0.0.0.0:port`，其它任何 bind/listen 错误不得降级（drop 全部→409 PORT_IN_USE）；禁止 IPv4 bind/drop 探针 TOCTOU；已签 httpx-proxy 接口不变**；详见 architecture §8.3 2026-12-21 注记）；调用 `httpx_proxy::spawn_instance_servers`；`start` 不等待客户端；`stop` 调 `request_stop` + `finish_stop(3s)`；热字段 PATCH → `update_hot` + ArcSwap 更新；结构字段运行中 409；令牌轮换/修改 → `close_all_clients` + 更新 ArcSwap；DELETE 仅 stopped；`persist()` 原子写 `instances.json` 与启动校验；自动恢复任务（后台、失败隔离）；`status.connectedClients` 从 runtime 读取；审计事件调用（先持久化审计再响应；失败 500 语义按 architecture）。
  3. 单测：`ConfigStore` 全部校验/原子/待重启/热钩子（用 mock hooks）；`InstanceManager` 用真实 `spawn_instance_servers` + 空闲端口 + 自签 TLS（临时 dataDir）或注入 fake runtime（若设计可注入）；覆盖 AC-34–49 中管理器职责（默认值/CRUD/幂等/冲突/启动失败原子/停止释放+立即重启/热与结构字段/删除/隔离/恢复/状态/并发串行/令牌绑定/自动恢复失败隔离）。
  4. 与 WP-11 对齐 handler 归属：**建议** WP-10 只交付 `ConfigStore`/`InstanceManager`/`LoginGuard` 等域服务与单元测试；REST handler 与路由装配统一由 WP-11 完成（避免两人同写 `admin/handlers`）；若 PM 让同 owner 合并则更简单。本 WBS 的 inScope 以最终任务描述为准，不要双写同一文件。
- **PM 裁决 / 受控契约变更记录（2026-12-21；t96 F-01 → t97 修复 → t98 复审；方案 B）**：
  - **裁决**：保持已签 `httpx-proxy` 接口（`InstanceListeners { proxy, tunnel }` 每端口一个 `StdTcpListener`、`spawn_instance_servers`）不变；实例 `proxyPort`/`tunnelPort` 每端口改用**单个 IPv6 双栈 socket**（bind `[::]:port`，`IPV6_V6ONLY=false` / `set_only_v6(false)`）承载 IPv4 与 IPv6；IPv4 对端按 IPv4-mapped 地址规范化，白名单沿用 `httpx-types::net` 的 `canonical_ip`/`whitelist_allows` 折叠。原 WP-10“IPv4 `0.0.0.0:port` + IPv6 `[::]:port`（`set_only_v6(true)`）两个 listener、按地址族 accept”的要求对本 WP 的实例监听废止，改按 architecture §8.3（2026-12-21 注记）。
  - **理由**：已签 WP-06 的 `InstanceListeners` 每端口只能传一个 listener，原两 listener/按地址族 accept 契约与已签接口不匹配，实施需重开 WP-06；Windows 单 IPv6 双栈 socket 可同时接收两族（IPv4 对端为 IPv4-mapped，规范化后白名单/统计正确），无重复 bind/端口占用、不扩大通配暴露面；管理入口两 listener 有独立实现，无需连带变更。PM 书面豁免原两 listener 规则并批准此受控偏离。
  - **适用范围**：仅 WP-10 `httpx-server::instances` 的实例 `proxyPort`/`tunnelPort` 绑定（`bind_instance_listeners`/`start` 失败回滚、`lastError`/审计/409 语义）。**不变**：管理入口 `adminBind:adminPort` 仍按 architecture §6.1 的两 listener（IPv4 `0.0.0.0` + IPv6 `[::]` `set_only_v6(true)`，IPv6 不可用降级 IPv4 并告警）；WP-08/WP-09 已签范围、WP-05/WP-06/WP-07 已签接口/数据面、实例状态机/持久化/审计字段/API 契约其它条款均不变。
  - **强制约束与验收**：① 仅当 IPv6 `bind` 返回 `AddrNotAvailable`/`Unsupported` 时允许 warn 降级为仅 IPv4 的单 listener `0.0.0.0:port`（IPv4 绑定失败仍必须报错）；**其它任何 bind/listen 错误（`AddrInUse`/`PermissionDenied` 等）不得降级**——必须 drop 本次全部已绑定 listener、置 Stopped/desired=Stopped/lastError=`PORT_IN_USE: ...`、审计 `instance.start` failure(errorCode=`PORT_IN_USE`)、返回 409 `PORT_IN_USE`；② **禁止**先 bind IPv4 探针再 drop 的 TOCTOU；不得再额外绑定 IPv4 `0.0.0.0` listener；`set_reuse_address(false)`、`listen(1024)`、nonblocking；③ Windows 双栈假设必须用**真实 IPv4+IPv6 测试**证明：t97 增补并由 TSE 独立复验——真实实例下 `127.0.0.1` 与 `::1` 均可连接/转发、IPv4-mapped 对端白名单命中、非降级 IPv6 错误走 409 且端口原子释放、降级仅在 `AddrNotAvailable`/`Unsupported` 发生（不能仅 mock/单测推断）；若平台不符须回报 PM/SE，不得静默改回未批准方案。
  - **关联记录**：SE t96 `wp10-config-instances-r1.md` F-01（原两 listener 偏差/降级过宽/探针 TOCTOU）；PM 裁决方案 B 后 F-01 的契约方向以上述注记与 architecture §8.3 为准，SE 将在 t98 round 2 核验实现是否满足本裁决及 F-02/F-03 并发修复；不改写 t96 历史评审记录与已有已签范围。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server config_store
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server instances
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check -p httpx-server --all-targets
```
- **验收口径**：R-34…R-51（除纯 API 外形由 WP-11 复核）、R-86…R-98（ConfigStore 核心）、R-46/R-47/R-48（管理器部分）、R-120（实例/配置审计触发点）；对应 AC-34.x…AC-51.x、AC-86.1–86.3、AC-87.1–87.5、AC-88.x（前端配合）、AC-89.x（前端配合）、AC-90.1–90.4、AC-91.1–91.3、AC-92.1–92.4、AC-93.1–93.3、AC-94.1–94.3、AC-95.1–95.3、AC-96.1–96.3、AC-97.1–97.3、AC-98.1–98.3（管理器/API 单测与集成；UI 由 FE + QA 复核）。

---

## WP-11 · 管理 REST API 汇总、路由装配、集成冒烟与 README

- **owner**：backend-control
- **依赖**：WP-04、WP-06、WP-07、WP-08、WP-09、WP-10
- **inScope 路径**：`crates/httpx-server/src/admin/**`（router/middleware/handlers 全部，包括 config/instances/bans/logs/audit/metrics handler 的 HTTP 映射）、`src/state.rs`（整合）、`src/bootstrap.rs`（整合运行）、`scripts/smoke.ps1`、`README.md`（完整）、`scripts/verify.ps1`（扩展）
- **交付/说明**（api-contract 全文、architecture §6/§7/§8/§10/§13）：
  1. 最终 `Router<AppState>`：public/protected/static 三层；`auth_middleware` + `csrf_layer`（401 先于 403）；所有 handlers：auth/session/logout/health、instances（list/create/get/patch/delete/start/stop/rotate）、config（get/patch）、metrics（snapshot/history）、logs、audit、bans；错误映射 `ApiError -> JSON`；未知 `/api/*` 401/404 规则；`GET` 方法不允许 405 + Allow；管理 JSON 1 MiB 限制；安全头；静态托管 + SPA 回退 + 缓存/MIME；`AppState` 组件装配（ConfigStore、InstanceManager、SessionStore、LoginGuard、AuditStore、LogStore、MetricsService、TLS 路径、版本、启动时间）；启动顺序（admin 先就绪、后台 auto_resume、watcher/metrics/cleanup/signal）；优雅关闭全流程（架构 §2.4）。
  2. `scripts/smoke.ps1`：构建/使用现有二进制，创建临时 `dataDir`、申请空闲端口、启动 server + Python 测试目标 + `httpx-client`，校验：`/api/health`、默认登录（cookie+CSRF 处理）、创建/启动实例、客户端连接、经代理一次 GET 200、停止实例、清理进程与临时目录；输出 `SMOKE OK`，失败非零退出。需能从 `new/` 根执行且依赖已构建的 release/debug 二进制（脚本内部先 `scripts/cargo.ps1 build --release --locked -p httpx-server -p httpx-client` 或使用已构建产物）。
  3. `README.md` 完整：项目结构、环境与 `scripts/cargo.ps1` 说明、构建（Rust release、web `npm ci && npm run lint && npm run build`）、启动（默认/`--data-dir`/`--admin-port`/`--static-dir`）、首次登录（默认 `admin` + 需求指定默认口令——文档允许写明默认口令，**前端/构建产物不得包含**）、TLS（自签/正式 PEM）、客户端用法/退出码、数据目录/备份恢复、测试与质量命令（`fmt --check`、`clippy ... -D warnings`、`cargo test --workspace`、`npm run typecheck/lint/build`、E2E 入口、三签门禁说明）、安全与默认口令风险提示、非目标说明、排障。README 中注明本机 `CARGO_HOME` 修正。`scripts/verify.ps1` 在本 WP 起逐步纳入质量命令（fmt/clippy/test；前端 lint 等由 owner 在对应步骤扩展），保持既有步骤与官方子进程调用形式（见 `quality-gate.md` §7）。
  4. 联调修复：在此阶段对接口/字段/错误码做最终对齐（发现契约缺口先消息 SE）；不静默改变 `api-contract.md`。**依赖目录收口（t15 范围裁决）**：移除根 `Cargo.toml` 的临时 `[workspace.lints.cargo] unused_workspace_dependencies = "allow"` 并删除未被任何成员继承的 `[workspace.dependencies]` 条目，使 `cargo check --workspace` 在**无 allow** 时零 `unused_workspace_dependencies` 告警；结果记入 README 并由 t6 复审/t15 回归核对。
- **verify 命令**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke.ps1          # 期望输出 SMOKE OK，exit 0
```
- **验收口径**：R-02…R-08（最终装配）、R-15…R-19、R-30、R-36、R-39…R-43、R-51、R-86…R-98（API 外形/持久化/重启）、R-100、R-109、R-114、R-117、R-122、R-138、R-143；AC-02.x、AC-03.x、AC-05.x、AC-06.x、AC-07.x、AC-08.x、AC-12.1–12.2、AC-15.x…AC-19.x、AC-30.x、AC-36.x、AC-39.x…AC-43.x、AC-51.x、AC-87.x…AC-98.x、AC-100.x、AC-109.x、AC-114.x、AC-117.1–117.3、AC-122.x、AC-138.x、AC-143.1–143.2；`scripts/smoke.ps1` 通过。

---

- **静态托管约定（2026-12-21 t38/t42 落档；WP-11 强制）**：Next 16.5.3 静态导出 RSC 点分路径需真实文件优先 + 嵌套映射：客户端导航会请求 `/__next.<seg>.<rest>.txt`（如 `/__next.!KGFwcCk.__PAGE__.txt`、`/instances/__next.!KGFwcCk.instances.__PAGE__.txt`），实际文件在 `staticDir/__next.<seg>/...`（目录名构建相关，**不得写死**）；对 `/(.*/)?__next.<seg>.<rest>.txt` 映射 `staticDir/__next.<seg>/<...>` 查找；**缺失的 `*__next.*` 返回 404，不回退 index/HTML**；其他路径再 `path.html`→`index.html`（或目录 `index.html`）；测试须覆盖真实文件命中、缺失 RSC 404、普通路由回退、目录名变更不写死。同时 Metrics 调用方约定（WP-05/06 `*_ctx` 接口、encode_with_max_body、validate_response_body_chunk）见 WP-04/WP-05/WP-06 同步注记与 architecture §6.2/§10。详见 architecture §6.2 第 4 条与 `wp04-httpx-metrics-r2.md`/`wp-fe1-r1.md`。
---

## WP-FE-0 · Next.js 脚手架、静态导出、API 客户端、登录页与 AppShell

- **owner**：frontend
- **依赖**：无代码依赖（按 `api-contract.md` 可立即开始；接口联调在 WP-11/M3）
- **inScope 路径**：`web/package.json`、`web/package-lock.json`、`web/next.config.ts`、`web/tsconfig.json`、`web/next-env.d.ts`、`web/eslint.config.mjs`（ESLint 9 flat config，`lint` 脚本交付项）、`web/src/app/layout.tsx`、`web/src/app/globals.css`、`web/src/app/login/**`、`web/src/app/(app)/layout.tsx`、`web/src/app/(app)/page.tsx`（**范围裁决 2026-12-20：仅限 FE-0 验收必需的最小真实根入口页**，见交付第 9 条；正式总览由 WP-FE-1 扩展/替换）、`web/src/lib/{api.ts,types.ts,auth.tsx,polling.ts,format.ts}`、`web/src/components/{AppShell,ErrorBanner,StatusBadge,Toast,ConfirmDialog,CopyButton,Spinner}.tsx`、`web/README.md`（或供根 README 的章节）
- **交付/说明**（architecture §10.5）：
  1. Next.js 16 App Router + React 19 + TypeScript 5；`output: 'export'`、`images.unoptimized: true`；依赖仅 `next/react/react-dom` + dev `typescript/@types` + ESLint 相关 devDependencies（为 `lint` 脚本所需）；`package.json` 脚本 `build`（next build）、`typecheck`（tsc --noEmit）、`lint`（ESLint 或经 SE 同意的等价静态检查，输出零 error 零 warning / `--max-warnings=0`；配置与规则见 `quality-gate.md` FE-02）；`tsconfig` 启用 `strict` 等严格项（FE-01）。`npm install` 生成 `package-lock.json`，确保 `npm ci` 可复现。
  2. `src/lib/types.ts`：按 `api-contract.md` 定义全部 DTO（Instance、InstanceStatus、ConfigView、BansResponse、LoginResponse、ErrorEnvelope、Snapshot、HistoryResponse、LogItem/LogsResponse、AuditItem/AuditResponse 等）。
  3. `src/lib/api.ts`：同源 `fetch` 封装、JSON/错误信封解析、`X-CSRF-Token` 写入、401 全局回调、网络/5xx 错误归一化；不把敏感值写入持久化存储。
  4. `AuthContext`：`login/logout/refreshSession`、内存 `csrfToken`、`loading`、`user`；登录成功跳 `/`；401 自动失效跳 `/login`。
  5. `login/page.tsx`：表单/可访问 label/`type=password`/提交防重；401 错误 + 剩余次数；429 封禁提示 + 本地倒计时（基于 `retryAfterSeconds`/`lockedUntil`；永久显示永久）；空输入前端拦截（不发请求）；不展示、不硬编码默认口令。
  6. `AppShell`：侧边导航（总览 `/`、实例 `/instances`、配置 `/config`、指标 `/metrics`、日志 `/logs`、审计 `/audit`、封禁 `/bans`）、当前项高亮、顶栏 `admin` + "退出登录"（调用 logout 带 CSRF，清内存状态→`/login`）；挂载时 `refreshSession`；未登录重定向登录页；受保护页面不渲染数据。
  7. 公共组件：`ErrorBanner`、`StatusBadge`、`Toast`、`ConfirmDialog`、`CopyButton`、`Spinner`、`polling.ts`（`usePolling` 5s 默认、防重入、卸载清理、可暂停）、`format.ts`（bytes/ms/本地时间/倒计时/方法/状态/审计 action 中文映射）。
  8. 静态导出验证：`web/out/index.html` 与 `_next/static/*` 存在；无外网请求；构建产物/JS 中不含默认口令 `Liang12123`；根 README 说明构建方式（`cd web; npm ci; npm run lint; npm run build`）。
  9. **最小真实根入口页（范围裁决 2026-12-20，frontend 报备后 SE 批准）**：Next 16 静态导出只有在存在根路由 `/` 时才产出 `web/out/index.html`（仅 `/login` 时实测只有 `login.html`/`404.html`）。因此 FE-0 允许且必须在 `web/src/app/(app)/page.tsx` 落地一个**最小但真实**的根入口页：使用 AppShell + 真实会话用户名（`AuthContext`）+ 指向总览/实例/配置/指标/日志/审计/封禁等路由的导航卡片/入口；**不得**含 mock/假数据/演示数据、`Under construction`/"敬请期待"/占位文案、TODO/FIXME 标记或空实现；它不是最终总览页，WP-FE-1 在同一路径扩展/替换为正式总览（含统计卡、实例简表、快捷启停、轮询等）。不得用 next.config 导出后复制/改名 HTML 等方式绕过根路由。本项已写入 `reviews/review-log.md` 范围裁决；t7 评审按此核对。
- **verify 命令**（含 `quality-gate.md` §0.0 质量命令；owner 自检须贴实际输出/退出码；随后 SE review → TSE 验证 → PM 签署）：
```powershell
cd web
npm ci
npm run typecheck
npm run lint                                                            # FE-02：零 error 零 warning；无 lint 脚本不得自检通过
npm run build
Test-Path .\out\index.html                                              # 期望 True
(Get-ChildItem -Recurse -File .\out | Select-String -Pattern 'Liang12123' | Measure-Object).Count   # 期望 0
cd ..
```
- **验收口径**：R-05（产物/静态性）、R-124、R-125、R-126（壳部分）、R-135（基础）、R-136；AC-124.1–124.3、AC-125.1–125.5（UI 行为，联调后由 QA 在浏览器复核）、AC-126.1–126.3、AC-135.1–135.4、AC-136.1–136.3；**质量门禁**：`quality-gate.md` FE-01…FE-10 无未关闭 blocker/high/medium，SE review pass、TSE 验证 passed、PM 最终签署（缺一不算通过）。

---

## WP-FE-1 · 总览页 + 实例管理页（含全部字段表单与令牌面板）

- **owner**：frontend
- **依赖**：WP-FE-0
- **inScope 路径**：`web/src/app/(app)/page.tsx`（由 FE-0 的最小真实根入口页扩展/替换为正式总览页；FE-0 阶段该文件已获范围裁决允许先行最小落地）、`web/src/app/(app)/instances/page.tsx`、`web/src/components/instance*/`（`InstanceTable`、`InstanceForm`、`TokenPanel`、`SecretField` 等）、`web/src/components/StatCard.tsx`
- **交付/说明**（R-127…R-129、R-88、architecture §10.5）：
  1. 总览：统计卡（实例总数/运行中/在线客户端/uptime/请求速率或总数/错误数）、实例简表（名称、端口、状态、连接数、lastError）、快捷启动/停止（带 loading/错误提示）、`usePolling` 5s + 手动刷新、空态、错误条；数据源 `/api/instances` + `/api/metrics/snapshot`。
  2. 实例页：表格列（名称、ID 短显示+复制、代理端口、隧道端口、目标、状态、在线客户端、操作）；`InstanceForm` 覆盖 §config.md §4.2 全部 15 个可配置字段（类型合适控件：select/number/textarea/checkbox；`tunnelToken` 留空自动生成；`ipWhitelist` 多行/逗号拆分；数值转换后提交）；必填与范围前端提示 + 服务端 422 `details` 映射到字段/全局；409 冲突可读提示（端口冲突/名称冲突/运行中不可改结构字段）；表单数据不丢。
  3. 启停/删除：启动/停止按钮调用 API 并即时刷新；仅 stopped 可删除（按钮禁用+提示或 409 提示），删除二次确认；运行中结构字段禁用并提示"需先停止实例"（或提交后显示 409 错误）。
  4. `TokenPanel`：详情/编辑中显示完整 `tunnelToken`（等宽）、复制按钮、客户端命令示例（含 tunnelPort/token 占位与 `--insecure`/`--tls-ca` 提示）、"重新生成令牌"二次确认 → `POST .../token/rotate` → 显示新令牌并提示旧客户端断开/失效。
  5. 操作成功 Toast/刷新；接口失败（网络/5xx）显示错误条并可重试。
- **verify 命令**：
```powershell
cd web; npm run typecheck; npm run build; cd ..
# 联调后（WP-11 可用）浏览器/QA 自动化覆盖：AC-127.1–127.5、AC-128.1–128.6、AC-129.1–129.3
```
- **验收口径**：R-127、R-128、R-129、R-88；AC-127.1–127.5、AC-128.1–128.6、AC-129.1–129.3、AC-88.1–88.4。

---

## WP-FE-2 · 配置页 + 指标页（含历史趋势/图表）

- **owner**：frontend
- **依赖**：WP-FE-0
- **inScope 路径**：`web/src/app/(app)/config/page.tsx`、`web/src/app/(app)/metrics/page.tsx`、`web/src/components/config*/`（`ConfigForm` 等）、`web/src/components/metrics*/`（`MetricsPanels`、`Sparkline`、`TrendChart`、instance 选择器等）
- **交付/说明**（R-130、R-131、R-89 等、architecture §10.5）：
  1. 配置页：四分区展示 §4.1 全部 15 可写字段控件 + 4 只读项；中文标签/说明/范围/单位；生效方式徽标（热生效/重启生效）；`pendingRestart` 显示"待重启生效"与页面提示；只读项无输入控件；保存只提交变更字段（或全量），成功提示+刷新视图，失败展示 `details[]` 字段错误且不改后端值；刷新后显示持久化值；`effective` 可用于显示"当前生效值"。
  2. 指标页：实例下拉（全部实例+各实例，`instanceId` 查询）+ 刷新/自动刷新（5s）+ 更新时间/周期；`enabled=false` 显示"指标已关闭"；无数据 0/空态。分区：概览（http.requests、QPS 等）、请求（方法、状态类、拦截、请求/响应字节、`requestSeries` 迷你图）、趋势（5 指标 × 1m/10m/1h/24h 数值表 + 指标/范围切换的历史走势图，数据来自快照 `trends` 与 `/api/metrics/history`）、延迟（桶与平均/最大）、SSE（流/事件/字节/速率/迷你图）、隧道（按类型帧出/入、线上/原始字节、压缩率、level/window、心跳、连接、队列）、IP TOP 表、路径 TOP 表、错误分类、运行时（uptime/CPU/RSS/线程）、存储（队列/已写/丢弃/最后写入耗时/失败/路径）；格式化工具；图表为自研轻量 SVG（无外部库）。
  3. 实例筛选切换调用快照 `?instanceId=`，与"全部实例"数值可区分；禁用态提示；历史 trends 正确显示（空数据 0/空态）。
- **verify 命令**：
```powershell
cd web; npm run typecheck; npm run build; cd ..
# 联调后 UI 验证：AC-130.1–130.5、AC-131.1–131.5、AC-89.1–89.4
```
- **验收口径**：R-130、R-131、R-89（页面部分）、R-90（页面反映）；AC-130.1–130.5、AC-131.1–131.5、AC-89.1–89.4。

---

## WP-FE-3 · 日志页 + 审计页 + 封禁页

- **owner**：frontend
- **依赖**：WP-FE-0
- **inScope 路径**：`web/src/app/(app)/logs/page.tsx`、`web/src/app/(app)/audit/page.tsx`、`web/src/app/(app)/bans/page.tsx`、`web/src/components/{logs,audit,bans}*/`（`LogTable`、`AuditTable`、`BansTable`、筛选控件等）
- **交付/说明**（R-132…R-134、R-30、architecture §10.5）：
  1. 日志页：时间（本地）、级别徽标、模块、实例、内容；最低级别筛选（全部/trace/debug/info/warn/error）、关键字（防抖/回车/按钮）、实例下拉、刷新（可 5s 自动刷新）；"加载更多"（cursor）；默认最新在上；空态/错误态；防重入。
  2. 审计页：时间、操作者、来源 IP、动作（中文映射+可看原始码）、对象、结果徽标（成功/失败/拒绝）、详情（展开查看 JSON）；动作下拉（固定 action 列表+全部）、结果筛选、关键字、刷新（可 5s 自动）；"加载更多"；无编辑/删除控件。
  3. 封禁页：说明文案（外部修改 `bans.json` 自动热加载，≤2s）、表列 IP/累计失败次数/状态中文（计数中、1 分钟封禁中、10 分钟封禁中、永久封禁、已到期）、封禁到期（本地时间）或剩余时间、更新时间；刷新（可 5s 自动）；空态。
  4. 所有页面按 `api-contract.md` 分页/过滤参数；401 走全局跳转登录。
- **verify 命令**：
```powershell
cd web; npm run typecheck; npm run build; cd ..
# 联调后 UI 验证：AC-132.1–132.4、AC-133.1–133.4、AC-134.1–134.3
```
- **验收口径**：R-132、R-133、R-134、R-30（页面部分）、R-114/R-117/R-122 的展示侧；AC-132.1–132.4、AC-133.1–133.4、AC-134.1–134.3。

---

## WP-QA-AUTH · 鉴权、封禁、配置、实例与前端功能/安全 E2E（qa-auth）

- **owner**：qa-auth（在 TSE `test-plan.md` 框架下）
- **依赖**：WP-08…WP-11、WP-FE-1/2/3、TSE 测试计划/基础设施（t3）；测试脚本可在早期按契约先写（fixtures 先就绪）
- **inScope 路径**：`tests/e2e/auth/**`、`tests/e2e/config/**`、`tests/e2e/instances/**`、`tests/e2e/ui/**`、`tests/e2e/security/**`（管理面部分）；与 TSE 协调共用 `tests/fixtures/**`、`tests/common/**`
- **交付/说明**：
  1. 用 Python 3.13 stdlib（`unittest`、`http.client`/`urllib`、`ssl`、`subprocess`、`socket`、`tempfile`、`json`、`sqlite3`、`threading`）编写可重复 E2E；启动真实 `httpx-server.exe`（临时 `dataDir`、空闲端口、`--skip-cert` 等价的不校验证书）、必要时启动 `httpx-client.exe` 与 Python 测试目标；测试后清理进程/临时目录。
  2. 覆盖（按 requirements/AC 与 TSE 矩阵）：登录成功/失败/401 序列/第 5 次 429/锁定期正确口令 429 不计数不延长/真实等待 60s 到期/6–9→第 10 次 429 600s/通过热加载改 `bannedUntil` 过去→11–14→第 15 次永久/重启保持/外部删除记录解封/成功清零；并发失败（AC-33.1）；IP 隔离（127.0.0.1 与 ::1）；`bans.json` 格式/热加载/非法/删除/启动非法/修复；Cookie 属性/会话过期（TTL=10）/登出/CSRF/401-403 顺序；默认口令/秘密全量扫描（R-14/R-115）；配置 GET/PATCH 全字段/边界/类型/未知键/原子性/热生效观测（TTL、logLevel、metricsInterval、metricsEnabled、metricsMax*/Top*）/重启项 pendingRestart/重启生效/持久化/旧文件补全；实例 CRUD/默认值/冲突/start/stop 幂等/409 端口占用/运行中结构字段拒绝/热字段/删除/令牌轮换/自动恢复/重启恢复；日志/审计/封禁 API 查询过滤分页/重启保留；前端（Playwright 或人工脚本化浏览器）覆盖登录页错误/封禁提示、导航、总览、实例表单/启停/删除/令牌、配置页、指标页、日志/审计/封禁页、深链刷新、同源/无外链/无敏感存储（R-125…R-136 UI 部分）；管理入口静态托管/回退（AC-05/06）。
  3. 产出测试运行说明与结果记录（缺陷提给 PM/对应 owner，不在本 WP 修改生产代码）。
- **verify 命令**（示例；最终以 TSE test-plan 的入口为准）：
```powershell
# 前提：powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked 且 cd web; npm ci; npm run build
python -m unittest discover -s tests/e2e/auth -p "test_*.py" -v
python -m unittest discover -s tests/e2e/config -p "test_*.py" -v
python -m unittest discover -s tests/e2e/instances -p "test_*.py" -v
python -m unittest discover -s tests/e2e/ui -p "test_*.py" -v
```
- **验收口径**：需求追踪矩阵中分配给 qa-auth 的 R/AC 全部有通过结果或明确缺陷编号；P0 相关（R-13…R-33、R-86…R-98、R-124…R-136 等）零未解释失败；测试可独立重复运行；不修改生产代码/`origin/`。

---

## WP-QA-PROXY · 数据面、多客户端、断连重连、SSE、压缩、限额与性能 E2E（qa-proxy）

- **owner**：qa-proxy
- **依赖**：WP-05…WP-07、WP-11、TSE 测试计划/基础设施；脚本可先按 `protocol.md`/`api-contract.md` 编写
- **inScope 路径**：`tests/e2e/proxy/**`（含数据面安全用例）、`tests/e2e/restart/**`、`tests/perf/**`；与 TSE 协调 `tests/fixtures/**`、`tests/common/**`（管理面安全用例归 qa-auth 的 `tests/e2e/security/**`）
- **交付/说明**：
  1. 测试目标（Python stdlib，`ThreadingHTTPServer` 或原始 socket；可放 `tests/fixtures/targets.py` 与 qa-auth 共享）：`/echo`（回显 method/raw request-target/headers/body hash）、`/gzip`（预压缩字节 + Content-Encoding）、`/binary`（随机二进制/204/304/空体）、`/sse`（逐事件 flush + 间隔；可编程事件数/间隔/无限流/中途断开）、`/slow`（延迟）、`/status/{code}`（含 503 自定义体）、`/counter`（非幂等自增序号）、自签 HTTPS 目标、挂起/可断开目标（用于客户端中途被杀/慢消费者）。
  2. 覆盖（按 requirements/AC）：启动不等待客户端（AC-39.1）；无客户端 503；客户端认证成功前/后；单客户端普通 GET/POST/方法矩阵/路径保真（`%2F` 大小写、`//`、`..`、空 query、absolute-form、Host 注入）；请求/响应头过滤与保真；gzip 不透明；8 MiB 往返；413（CL/分块，边界 1024/1025）；SSE 时序/多事件字节/大小写 Content-Type/正常结束/中途断开/下游断开/客户端被杀；并发 50 混合与乱序；并发上限 503；慢消费者不阻塞（AC-77.1）；多客户端 round-robin 与非幂等不重发；强杀客户端 → 实例仍 running + 503 + `connectedClients` 变化 + 新客户端接入恢复（三轮）；同客户端自动重连（服务重启/实例 stop-start/初始未启动）；心跳 1s 半开（可控 TCP 中继/暂停转发）检测；目标不可达 502、连接/响应头超时 504、目标 503 透传、目标自签 TLS insecure；`CONNECT`/TRACE/未知方法 405；白名单 403 文本（`127.0.0.1`/`::1`）；压缩级别 1/22、SSE 在途改级别不损坏、压缩率/字节指标；令牌错误退出码 2、自签未信任退出码 3、`--tls-ca` 成功、`--insecure` 警告；启动失败原子性/端口占用；stop 在途宽限/立即重启用同端口；多实例隔离（3 实例）；重启自动恢复 + 客户端重连；实例并发 start/stop 串行化（R-49）；健康后畸形握手/超大长度帧不崩溃；性能参考（R-137：50 并发/15s、200 顺序、8 MiB 往返、记录 p50/p95/吞吐，仅参考不阻断）。
  3. 指标端到端（AC-111.1/111.2/111.3）：snapshot 增量精确、SQLite 表/视图汇总、前端显示一致性（与 QA-AUTH/人工协作）；日志/审计中数据面事件（客户端接入/断开/访问日志/错误）核对；敏感信息扫描（含数据面 Authorization/Cookie/body/query 标记，R-115）。
- **verify 命令**（示例；最终以 TSE test-plan 的入口为准）：
```powershell
# 前提：release 二进制已构建 + web/out 已导出
python -m unittest discover -s tests/e2e/proxy -p "test_*.py" -v
python -m unittest discover -s tests/e2e/restart -p "test_*.py" -v
python tests/perf/run_baseline.py --report tests/perf/baseline-report.md   # 可选，P2 参考
```
- **验收口径**：需求追踪矩阵中分配给 qa-proxy 的 R/AC 全部有通过结果或明确缺陷编号；P0 数据面项无未解释失败；性能仅记录结论（R-137 P2）；不修改生产代码/`origin/`。

---

## WP-TSE-ACCEPT · 测试策略、验收矩阵、自动化汇总与最终验收报告（tse）

- **owner**：tse（t3 的 `test-plan.md` 与本 WP 衔接）
- **依赖**：初期独立（测试计划/基础设施可立即开始）；验收收尾依赖全部实现 WP 与 QA WP
- **inScope 路径**：`docs/test-plan.md`、`docs/acceptance-report.md`、`docs/reviews/milestone-M*.md`、`docs/reviews/final-signoff.md`（TSE 验证签署分节）、`tests/acceptance/**`、`tests/common/**`、`tests/fixtures/**`（协调）、`tests/perf/**`（审阅）；`docs/reviews/review-log.md` 与 `t*-r*.md` 的索引/评审由 SE 维护，TSE 在各记录中追加验证结论与签署（不改他人签字内容）
- **交付/说明**：
  1. `test-plan.md`（t3 交付）：策略、环境（Windows/Rust/Node/Python、端口/证书/临时目录隔离）、分工（qa-auth/qa-proxy）、需求—测试—负责人追踪矩阵（覆盖 R-01…R-160，其中 R-145…R-160 为边界验证）、缺陷分级/复测流程、自动化入口命令（与 QA WPs 的目录一致）。
  2. 测试基础设施：公共启动/等待工具（如 `tests/common/harness.py`）、fixtures 协调、验收主链路 S1–S10 的编排与汇总脚本（`tests/acceptance/`）。
  3. 验收执行：审阅/汇总 qa-auth 与 qa-proxy 的结果；对关键 P0 主链路做独立复核（可亲自执行脚本或抽测）；记录 P2 项结论；最终 `docs/acceptance-report.md`：环境/版本、命令与证据位置、R-01…R-144 每项通过/失败/未验证+理由、遗留缺陷与风险（默认口令风险 R-11.6 等）、origin 未修改验证。
  4. 矩阵校验脚本 `tests/acceptance/check_matrix.py`（或等价）：确认每个 R-01…R-144 在矩阵中有条目与结论、无空缺；退出码 0 表示覆盖完整（非表示全通过；通过/失败状态人工/数据驱动）。
  5. **三签门禁执行（`quality-gate.md` 立即生效）**：TSE 的验证签署只在 SE review `pass` 之后进行；对每个 WP 复核 owner 自检/SE 评审结论与最终快照一致性、质量命令（fmt/clippy/typecheck/lint/build）证据、验收矩阵与缺陷关闭证据；在 `reviews/milestone-Mn.md`、`reviews/final-signoff.md` 与对应任务记录 TSE 验证结论（passed/failed + 命令/证据/未执行项）；TSE 不签通过时任务/里程碑不通过；最终验收须 SE、TSE、PM 三签齐全，缺一不得宣称通过。
- **verify 命令**（示例）：
```powershell
python -m unittest discover -s tests -p "test_*.py" -v        # 汇总（可按套件拆分；含真实 60s 等待用例，耗时较长）
python tests/acceptance/check_matrix.py                         # 追踪矩阵覆盖检查，期望 exit 0
```
- **验收口径**：`test-plan.md` 覆盖 requirements 验收要求（t3）；`acceptance-report.md` 对 R-01…R-144 全部有结论、P0 全部通过或有经 PM 确认的阻断报告（不得静默标通过）、P2 有结论；证据命令可复现；`origin/` 未修改；R-144 AC-144.1–144.3 满足。

---

## WP-TSE-JAVADIFF · Java 基线差分 E2E（R-161/JD-01…JD-05；最终验收强制门禁；方案/骨架先行、真实执行待 Rust 可运行产品后 PM 另派）

- **owner**：tse（方案/矩阵/脚本/执行/报告；实跑可协调 qa-auth/qa-proxy 取证，SE 负责预期差异口径与争议裁定，PM 建实跑任务并最终签署）
- **依赖**：方案/矩阵/骨架（TSE t39：`docs/test-plan.md` v1.5 §8.12、`tests/acceptance/java_diff_e2e.py` 骨架 + README）可立即先行、不依赖 Rust 二进制；**真实执行**依赖 Rust 产品可运行（Rust Server+Client 二进制构建完成，涉及前后端时 `web/out` 就绪；WP-07/08/11 + 相关 QA/前端）且必须在最终验收前完成；**没有可运行 Rust 产品前不得宣称完成，实跑任务不得标通过**。
- **inScope 路径（实跑阶段，PM 按任务细化）**：`docs/test-plan.md`（§8.12、JD-* 矩阵、§6.1 G4/§6.2 DoD/§11 P5 引用、§12 变更记录）、`tests/acceptance/java_diff_e2e.py`（驱动/报告/自检/预检/执行）、`tests/acceptance/README.md`、`docs/reports/java-diff-e2e-report.md`（或 `docs/acceptance-report.md` 独立章节+附件，TSE 定稿）、`docs/reviews/evidence/java-diff/<run-id>/**` 与/或 `tests/artifacts/<run-id>/java-diff/**`；测试产物不写 `origin/`；不改生产代码/协议（发现缺陷另建修复任务）。
- **交付/说明**：
  1. **方案与矩阵（先行，TSE t39）**：`test-plan.md` 升 v1.5 §8.12 + `JD-*` 用例（JD-M/P/S/H/B/SSE/CONC/ERR/MULTI）映射 R-161/JD-01…JD-05，不占用 R-01…R-160/既有 TC 统计；`tests/acceptance/java_diff_e2e.py` 提供 `--plan/--list-cases/--preflight/--self-test`（离线自检；`--execute`/栈驱动/run_profile 在实跑阶段落齐并验证）；README 说明隔离/证据/命令。
  2. **只读隔离基线**：Java 基线**必须复制 origin 到临时工作目录**构建/运行（gradle 用户目录/缓存、keystore、日志、dataDir、输出均临时目录或 `new/tests/artifacts/<run-id>/java-diff/`；finally 清理并保留证据副本）；origin 前后 git status/diff 空、HEAD 不变（origin_guard）；Rust 用独立新 dataDir/动态空闲端口/同一本地目标与同一黑盒请求集；记录 OS/Java/Gradle/Node/Rust 版本、origin HEAD/副本 commit、Rust 二进制与前端产物 SHA-256。
  3. **真实差分执行**：新旧各自 Server+Client 端到端对同一本地目标；**不要求 v2/v3 协议互通**（R-145）；至少覆盖 requirements §9.1 JD-02 全部维度（方法/状态码、大小写头/重复头、请求/响应体、空响应/HEAD/204/404、大请求与大响应含压缩、SSE 顺序/时延/结束、并发、目标错误映射、多客户端/断连重连）；每项可重复并记录可观察量（状态/头/body/SSE 序列与时延/行为）。
  4. **结果与逐项对比表**：每用例分级 `CONSISTENT` / `INTENTIONAL_DIFFERENCE` / `REGRESSION` / `NOT_RUN` / `BLOCKED(ENV)`；逐项表列出旧 Java 观察、Rust 观察、分级、解释/设计依据（R/K/§）、证据路径+哈希；**仅 requirements §9.1 JD-03 批准的有意差异初始集**（`OLD_ERROR_MAPPING_500`/`OLD_METHOD_REJECTION`/`OLD_PATH_DECODING`/`OLD_HEADER_POLICY`/`OLD_SSE_CONTENT_TYPE_CASE`/`OLD_SSE_ABORT_SEMANTICS`/`NEW_MULTI_CLIENT`/`NEW_DISCONNECT_WAIT` + new-only 增强 `NEW_ADMIN_UI`/`NEW_LOGIN_BAN`/`NEW_CONFIG_HOT_RELOAD`/`NEW_METRICS_AUDIT`）或经用户/SE+PM 书面追加的差异可记 `INTENTIONAL_DIFFERENCE`（须实测确认+依据+证据；一致则记 CONSISTENT）；**未列入允许集且未获书面认可的偏差一律 `REGRESSION`**；new-only 增强不得误报回归；`NOT_RUN`/`BLOCKED` 不计通过；所有差异有解释与证据，不得只给结论。
  5. **最终门禁**：报告（`docs/reports/java-diff-e2e-report.md` 或 acceptance-report 独立章节）须含运行元数据/哈希、用例-JD/R 映射、逐项对比表、差异解释、回归/阻塞项与决定、origin 未改验证、残余风险/用户书面豁免（如有）。**最终验收 = ① 三签齐全（SE/TSE/PM `final-signoff.md`）+ ② Java 差分 E2E 报告无 `REGRESSION`、无 `NOT_RUN`/`BLOCKED`（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过）**；未实跑/报告含回归或未运行项 → 不得通过最终验收/宣布完成；SE/TSE/PM 不得自行豁免。
- **verify（实跑阶段；具体以 TSE 定稿脚本为准）**：
```powershell
# 离线方案/矩阵/自检（先行可跑）
python tests/acceptance/java_diff_e2e.py --list-cases
python tests/acceptance/java_diff_e2e.py --self-test
python tests/acceptance/java_diff_e2e.py --preflight
# 实跑（Rust 产品二进制可运行后；Java 复制临时目录；证据写入 docs/reviews/evidence/java-diff/<run-id>/ 或 tests/artifacts/<run-id>/java-diff/）
python tests/acceptance/java_diff_e2e.py --execute --plan docs/test-plan.md --artifacts-dir tests/artifacts/<run-id>/java-diff
git -C D:\proxy\origin status --porcelain   # 期望空
git -C D:\proxy\origin diff --stat          # 期望空
```
- **验收口径**：R-161/JD-01…JD-05 + AC-161.1–161.3；矩阵覆盖全部 JD-02 维度且每项有结论/证据；无 REGRESSION、无 NOT_RUN/BLOCKED（或仅有用户书面豁免并记录风险）；origin 零改动；报告/证据可追溯；最终验收三签+本门禁齐全。
- **建议 PM 任务拆分（PM 最终定；避免重复建单）**：现有 t39（TSE）已交付方案/矩阵/骨架；实跑可拆为：**A. Java 基线临时构建与冒烟**（只读复制、Gradle 离线/缓存隔离、最小请求验证，tse/qa）→ **B. Rust 产品就绪后双栈差分执行与证据采集**（同一目标/同一请求集；tse 主导，可 qa-auth/qa-proxy 协助）→ **C. 报告/差异评审与最终门禁**（TSE 出报告；SE 复核 `INTENTIONAL_DIFFERENCE` 是否符合 JD-03/追加认可；PM 在最终签署前核对无回归/无未运行并决定是否要求用户豁免/返工）。若资源允许可合并为一个实跑任务，但任何阶段不得跳过实跑、不得在无可运行 Rust 产品时标通过；建议排在 M4/最终验收前（依赖全部实现/QA E2E 基本就绪）。

---

## 附：跨 WP 接口就绪顺序（防止互相等待）

1. **WP-00 必须第一个完成并通知全员**（cargo 脚本 + 桩 + 锁文件）。frontend 无需等待 Rust。
2. **WP-01 `httpx-types`**：先提交 `config.rs` 的 `ServerConfig`/`InstanceConfig`/`InstanceCreate`/`InstancePatch`/错误类型/默认值常量签名（接口先行阶段可为最小骨架，但**本 WP 交付评审前必须全部替换为真实实现，最终快照不得残留 `todo!()`/`unimplemented!()`/占位/空实现**——`quality-gate.md` §2.2；M1 接口就绪评审只看签名可编译），再补全校验/单测 → 解锁 WP-10/11。
3. **WP-04 `httpx-metrics`**：先提交 `Metrics` 句柄与 architecture §5.4 所列埋点方法签名（空实现/逐步填充）+ `Snapshot` 结构 → 解锁 WP-05/06 埋点。
4. **WP-05 `httpx-tunnel`**：先提交 `TunnelSession`/`TunnelResponse`/`OutboundRequest`/`TunnelAcceptConfig`/`accept_tunnel` 签名与 `run_client_connection` 骨架 → 解锁 WP-06/07。
5. **WP-02/03** 纯库独立，按序交付即可。
6. **WP-08** 独立于 WP-05；`admin/handlers` 与 `InstanceManager`/`ConfigStore` 由 backend-control 内部协调（同 owner），最终由 WP-11 统一装配路由。
7. 任何 owner 需要偏离 `architecture.md` §5.4 签名或 `api-contract.md` 字段，先消息对方与 SE，由 SE 更新文档（CR 如涉需求语义）；不得一边改口径一边让测试按旧契约验收。

## 附：全局完成定义（Wave 2 DoD；三签门禁版，2026-12-20 起立即生效）

> 依据：用户新增硬性验收要求——**SE、TSE、项目经理三签才算通过**；质量、代码风格、可读性、注释等由 SE 牵头严格把关。规范全文 [`quality-gate.md`](./quality-gate.md)；记录见 [`reviews/`](./reviews/README.md)。**下列每一条"通过"均指完成三签：owner 自检 → SE review（verdict=pass）→ TSE 验证（passed）→ PM 最终签署（approved）；缺一签、签的是旧快照或存在未关闭 blocker/high/medium finding 均不算通过。**

- **质量门禁（所有交付物）**：`quality-gate.md` 的 Code Quality Bar 全部满足——Rust：`fmt --all -- --check`、`clippy --workspace --all-targets -- -D warnings`（0 warnings）、`test --workspace`、`build --release --locked` 在最终快照上通过；前端：`npm ci`、`npm run typecheck`、`npm run lint`（零 error 零 warning）、`npm run build` 通过且 `web/out` 同源可托管；脚本：PS 5.1 兼容、退出码/ `2>&1` 回归通过、无秘密/破坏性操作；测试：独立断言、确定性/隔离、可诊断；文档：基线/README/评审记录与实际一致。
- **代码质量与可读性**：无未解释死代码/占位/TODO/FIXME/桩（WP-00 允许的 doc-only 桩除外；交付时不得遗留桩）、无生产路径不当 `unwrap/expect/panic`、公共 API/模块文档注释齐全、复杂逻辑（并发/取消/流控/原子写/错误映射/安全/状态机/脚本兼容性）有"为什么"注释、命名与结构清晰、错误处理与秘密脱敏达标、依赖方向/版本合规（`[workspace.dependencies]`）、文档同步；不达标即使测试全绿也不得 pass。
- **每个 WP/修复任务**：owner 自检证据齐全（变更文件 inScope、全部命令与真实结果、质量自检清单）→ SE review `pass`（findings 全部关闭/低风险处置记录）→ TSE 验证 `passed` → PM 最终签署；记录在 `docs/reviews/` 并在 `review-log.md` 登记。未达到三签的任务不得在简报/验收中称"通过"。
- **每个评审任务（kind=review，含 t6/t7/t16 及后续 round）**：SE 给出 verdict 与结构化 findings 并落记录 → TSE 核验评审证据/验收口径完整性 → PM 最终签署关闭；`needs_revision`/`reject` 必须失败并附 findings；修复按新 round 复审，历史记录不可改写。
- **里程碑 M0–M4**：每个里程碑建立 `reviews/milestone-Mn.md`，三签齐全方可宣布达成并解锁后续依赖；当前 M0 为 `NOT PASSED`（t6 needs_revision；t15 修复 → t16 复审 → TSE 验证 → PM 签署）。
- **功能验收**：WP-00…WP-11、WP-FE-0…3 的 verify 命令 + 质量命令全部通过；`cargo test --workspace` 全绿；`web` typecheck/lint/build 成功且可被 Rust 服务端同源托管；全部 QA E2E 套件在验收环境通过（或 P2 项有记录、无 P0/P1 未解释失败）；TSE 验收矩阵 R-01…R-144 完整、P0 全部通过；`docs/acceptance-report.md` 完成并由 TSE 签署。
- **最终验收三签 + Java 差分 E2E 强制门禁**：`docs/reviews/final-signoff.md` 必须有 SE（代码/架构质量结论与残留质量风险）、TSE（验收矩阵与测试结论）、PM（最终验收决定）三签；缺一签不得宣称项目通过验收；`reviews/review-log.md` 汇总所有任务/里程碑/最终签署状态。**此外，最终验收前必须完成 R-161/JD-01…JD-05（WP-TSE-JAVADIFF）：Rust 版本完成后用原 Java 基线（只读 origin 复制到临时目录运行）与 Rust 各自 Server+Client 对同一目标做黑盒差分 E2E，提交逐项对比表/差异解释/证据；报告结论必须无 `REGRESSION`、无 `NOT_RUN`/`BLOCKED`**（强制检查；实跑于 Rust 可运行产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）。最终验收 = 三签齐全 + Java 差分 E2E 通过（无 REGRESSION、无 NOT_RUN/BLOCKED）；任何一项不满足不得通过/宣布完成。
- **只读与交付卫生**：`origin/` 零改动（git status/diff 空、HEAD 不变）；所有文件仅位于 `new/`；`README.md`、`docs/*` 与实现/测试一致；`api-contract.md`/`config.md`/`protocol.md` 的后期补充已同步版本记录；无未登记的秘密/凭据进入日志、审计、前端产物或仓库。

*WBS v1.3 · SE · 2026-12-21（v1.0 初版；v1.1 按用户新增硬性要求纳入 Code Quality Bar 与三签门禁，见 `quality-gate.md`；v1.2 按用户 2026-12-21 新增验收要求纳入 WP-TSE-JAVADIFF / Java 差分 E2E 最终强制门禁，见 `requirements.md` §9.1 R-161；**v1.3（2026-12-21 PM 裁决、SE 同步）：WP-10 实例监听每端口单 IPv6 双栈 socket 受控契约变更（保持 httpx-proxy 接口不变），记录于 WP-10 与 architecture §8.3**）*