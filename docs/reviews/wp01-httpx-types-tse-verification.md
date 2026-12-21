# TSE 验证记录 — WP-01 `httpx-types`（t47 修复后，SE t48 round 2 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-01 `httpx-types`**：共享领域类型、配置模型/校验、API 错误与 IP/白名单工具（`ServerConfig`/`ServerConfigPatch`/实例配置/PATCH/视图/热投影/`ErrorCode`/`ApiError`/`TargetSpec`/RFC3339 等；owner：backend-control） |
| 评审轨迹 | `t8` WP-01（attempt 2）→ `t44` SE round 1 `needs_revision`（F-01 medium：五个公开类型 Debug 泄露 tunnelToken；F-02 low：名称唯一性用 Unicode 小写而非 ASCII；见 [`wp01-httpx-types-r1.md`](wp01-httpx-types-r1.md)）→ `t47` repair-round-2 → **`t48` SE round 2 `verdict=pass`**（[`wp01-httpx-types-r2.md`](wp01-httpx-types-r2.md)）→ **`t51` TSE 独立验证（本记录；attempt 1，attempt_id `b2a55a8f-0c94-4805-bbba-e4369121a086`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 01:29 +08:00） |
| SE 评审（签 1） | [`wp01-httpx-types-r2.md`](wp01-httpx-types-r2.md)（t48 round 2，2026-12-21）：**`verdict=pass`**；t44 F-01（medium）/F-02（low）全部 **closed**；无新 findings；无回归；WP-01 达到可进入 TSE 独立验证标准。SE 独立复跑：`test -p httpx-types` exit 0（src lib 20 + instance_config_contract 17 + server_config_contract 13 = **50 passed, 0 failed, 0 ignored** + **3 doctests**）；fmt --all exit 0、check/clippy/doc exit 0；生产源码零 TODO/unwrap/expect/panic/unsafe/#[allow]（仅 cfg(test)/doctest expect 断言辅助）；tree 仅 workspace 依赖；`origin` 未改 |
| 被验证快照（9 个 WP-01 文件，SHA-256/大小/mtime） | `crates/httpx-types/src/config.rs` **109,536 B** / `53832eb8e08433077a8c048197501ee0c2e32bed4d0e2cfbd41319067a78d3ed`（mtime 01:04:55）；`crates/httpx-types/tests/instance_config_contract.rs` **75,284 B** / `0cd85a1b47a7e4b2cea18fb713a7bf4f0868d2bb73c238af7630ff614569b000`（01:04:55）；其余 7 文件与 t8/t44 一致：`Cargo.toml` 817 B / `a98dc75d5b47df0e1338faf7e554836af9f675f826472de83a063d7046c81ffd`（23:48:30）；`src/lib.rs` 1,438 B / `78f0d880527cb3906e1e04c774e292a46043835ba4dce18780e1ffc858576375`（00:29:59）；`src/error.rs` 18,279 B / `2859c9d7e8e332ddd043d1ae3ce7f18757665551acc2e54674b0a145330a1fed`（00:29:59）；`src/net.rs` 19,201 B / `6c245ed5a4d23cd5845964dc1a53d209898de496e6b94ac139b1ce738d50711a`（00:29:59）；`src/target.rs` 11,188 B / `213867fea247c086d0c62091066f02198f502df0bff408c4ef58b58583aab3fc`（00:29:59）；`src/time.rs` 5,684 B / `025931e8844054205d17bf41a0e730b05dda933c416b0762ef3361f2ae72c2ae`（00:29:59）；`tests/server_config_contract.rs` 32,205 B / `00d39ad7ba42c177055c5b391ff4951f74cc0304d78a2a6bd7ba82d0a1eaee17`（00:40:35） |
| 快照冻结核对 | **9/9 哈希/大小与 t48 记录一致**；仅 `src/config.rs`、`tests/instance_config_contract.rs` 相对 t8/t44 变更（其余 7 文件未变）；全部 mtime ≤ 01:04:55 **早于 t48 记录 mtime 01:12:18（无 t48 后未复审改动）**；验证前采集（01:23）与验证后复核（01:24:44）**9/9 未变**（changed=[] missing=[]）；`crates/httpx-types/` 递归仅 9 文件无新增/残留 |
| 共享 `Cargo.lock`（上下文，不属 9 文件快照） | 当前 40,435 B / `b1bca537a9a74640bf74e97441d015aa5c0d1a0235157774869a4b6d9d388868`（mtime 01:22:08；含其他并行 WP 依赖变化）；WP-01 `Cargo.toml` 未变（817 B `a98dc75d…`，仅 7 个 workspace 依赖）；TSE 未手改 `Cargo.lock` |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt` / `origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t51-wp01/`），未改 `crates/httpx-types/**`、`Cargo.lock`、根 `Cargo.toml` 或 `origin` |
| 证据目录 | [`evidence/t51-wp01/`](evidence/t51-wp01/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`results.txt`、`01-test.stdout.log/.stderr.log`、`02-check-all-targets.*`、`03-fmt-all.*`、`03b-fmt-crate.*`、`03c-fmt-all-retry.*`、`04-clippy.*`、`05-doc.*`、`06-tree-normal.stdout.log`、`06b-tree-default.stdout.log`、`analysis.txt`、`source-read-01.txt`、`source-read-02.txt`、`source-read-tests.txt`、`static-and-code-analysis.txt`、`final-check.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-21 | [`wp01-httpx-types-r2.md`](wp01-httpx-types-r2.md)（t48 round 2）：F-01 medium / F-02 low 全部 closed；无新 findings；无回归 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §2：9/9 快照与 t48 一致、无 t48 后改动；`test -p httpx-types` 50 passed + 3 doctests；check/clippy/doc exit 0；`fmt --all -- --check`（最终 01:27:02 复跑）exit 0、`fmt -p httpx-types -- --check` exit 0；tree 仅 workspace 依赖；F-01/F-02 独立复核通过；生产源码无 TODO/unwrap/expect/panic/unsafe；origin 未改。工作区级 `fmt --all -- --check` 在 01:23/01:24 因并行 WIP 的 `crates/httpx-tunnel/**`（8 文件，非 WP-01）暂时 exit 1；该 WIP 于 01:25:30 格式化后，TSE 01:27:02 复跑 `fmt --all -- --check` **exit 0（无 diff）**；WP-01 自身 `fmt -p httpx-types` exit 0 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 01:29（+08:00） | PM 核对 owner 自检（t47）、SE t48 pass、TSE t51 passed 与最终 9 项快照；独立只读复核 9/9 哈希与字节数一致（`ok=9 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding；O-1 已收口（全仓 fmt 于 01:27:02 复跑 exit 0）、O-2/O-3 非阻断观察；TSE 未代签 |
| WP-01 门禁结论 | — | **PASSED（三签齐全，WP-01 正式通过）** | 2026-12-21 01:29（+08:00） | SE pass + TSE passed + PM approved；O-1 已收口，O-2/O-3 为观察项；最终验收前建议复跑全仓 fmt |

## 1. Owner 自检（t47，前置材料）与 SE 评审（签 1）

- `t47` repair-round-2（owner：backend-control，status=completed）：针对 t44 的 F-01（medium）/F-02（low）修复，仅改 `src/config.rs` 与 `tests/instance_config_contract.rs`：
  - **F-01**：新增私有 `RedactedToken` / `RedactedOptionalToken(bool)`；`InstanceCreate`/`InstancePatch`/`InstanceConfig`/`InstanceView`/`TunnelRuntimeConfig` 五个公开类型移除 `derive(Debug)` 并手写脱敏 `impl fmt::Debug`；`tunnel_token` 固定 `"***"`/`Some("***")`/`None`（不读取明文/前缀/长度）；Clone/PartialEq/Eq/Serialize/Deserialize 语义保持；类型/字段文档注明；新增 `debug_output_redacts_tunnel_token_for_all_public_config_types`。
  - **F-02**：`normalize_name_key` 改为 `name.trim().to_ascii_lowercase()`（仅 ASCII A–Z 折叠，非 ASCII 如 `Ä`/`ä` 原样比较）；名称字段文档同步；新增 `name_uniqueness_is_ascii_case_insensitive_only`。
- [`wp01-httpx-types-r2.md`](wp01-httpx-types-r2.md)（t48 round 2）：**`verdict=pass`**；F-01/F-02 closed；无新 findings；无回归；SE 独立复跑 50 passed + 3 doctests、fmt --all/check/clippy/doc exit 0、tree 仅 workspace 依赖、生产源码扫描通过；SE 逐项审阅 t47/t48 证据与本记录 §3 一致。TSE 未直接采信 t47/t48 文字，独立复跑并阅读实现/测试核对。

## 2. TSE 独立验证（签 2）

### 2.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t48 pass 覆盖的 WP-01 快照（9 文件，含 `src/config.rs` 109,536 B/`53832eb8…`、`tests/instance_config_contract.rs` 75,284 B/`0cd85a1b…`）上，TSE 于 2026-12-21 01:22–01:25（+08:00）独立复跑 `test -p httpx-types`、`check -p httpx-types --all-targets`、`fmt --all -- --check`（含 `fmt -p httpx-types -- --check` 与全仓重试）、`clippy -p httpx-types --all-targets -- -D warnings`、`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-types`、`tree -p httpx-types`（normal/default），并逐项复核 F-01 五类型 Debug 脱敏、F-02 ASCII 名称唯一性实现/测试/文档、生产源码质量与依赖边界。**WP-01 范围内全部通过，无阻断 finding；9/9 快照前后一致、origin 未改。** 本结论为签 2，不代签 SE/PM；WP-01 须 PM 最终签署（签 3）后方为通过，也不代表任何 R-xx/集成/最终验收通过。

> **关于 `fmt --all -- --check` 的如实记录（初测受并行 WIP 影响，随后复跑通过）**：TSE 于 01:23 与 01:24 两次执行 `scripts\cargo.ps1 fmt --all -- --check` 均为 **exit 1**；输出 633 行（30,602 B）diff **全部且仅位于并行 WIP 的 `crates/httpx-tunnel/src/*.rs` 8 个文件**（`client.rs` 11 处、`error.rs` 1、`forward.rs` 8、`handshake.rs` 2、`lib.rs` 1、`server.rs` 30、`types.rs` 1、`zstd_stream.rs` 4；当时 mtime 01:15–01:21，属 WP-05 进行中代码，**不在 WP-01 9 文件快照内**）；同一快照 `fmt -p httpx-types -- --check` 始终 **exit 0（无 diff）**，SE t48（01:15–01:20）复核时 `fmt --all` 亦 exit 0。**并行 WIP 于 01:25:30 完成格式化后，TSE 于 01:27:02 复跑 `fmt --all -- --check` → exit 0（stdout/stderr 无 diff；`03d-fmt-all-retry2.*`）**——全仓 fmt 最终通过，WP-01 自身格式全程合规；初测两次 exit 1 为并行工作区瞬态（httpx-tunnel WIP），不构成 WP-01 finding/回归。TSE 未修改任何 httpx-tunnel/其他实现文件。

### 2.2 验证环境与快照冻结

- 环境：`D:\proxy\new`，Windows PowerShell 5.1；Rust 命令经官方 `scripts\cargo.ps1` 子进程形式（工具链 cargo 1.100.1，同 M0/t21/t37/t39 环境）。TSE 未执行 `cargo build --release`、`cargo update` 或修改 `Cargo.lock`。
- 快照 9 项：大小/SHA-256/mtime 见首表与 `snapshot-sha256.txt`；与 t48 记录逐项一致；全部 mtime ≤ 01:04:55 < t48 记录 01:12:18；验证后 01:24:44 复核 9/9 未变（`post-snapshot.txt`）；`crates/httpx-types/` 递归 9 文件无新增。
- `Cargo.lock`：共享文件当前 40,435 B/`b1bca537…`（mtime 01:22:08，其他并行 WP 引入变化，非 t51 所致）；不在 WP-01 9 文件快照内，TSE 未手改；`crates/httpx-types/Cargo.toml` 保持 817 B/`a98dc75d…` 未变。
- `origin`：验证前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` 未变。

### 2.3 独立复跑命令与结果（`D:\proxy\new`；日志 `evidence/t51-wp01/`，`results.txt`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-types` | **0** | `unittests src\lib.rs` **20 passed**；`tests\instance_config_contract.rs` **17 passed**；`tests\server_config_contract.rs` **13 passed** → 合计 **50 passed, 0 failed, 0 ignored**（各套件 0 failed/0 ignored）；Doc-tests `httpx_types` **3 passed**（time::format_rfc3339_millis line 12、net::normalize_path line 190、error::ApiError line 142）；新测试 `debug_output_redacts_tunnel_token_for_all_public_config_types ... ok`、`name_uniqueness_is_ascii_case_insensitive_only ... ok`；无 FAILED/ignored | `01-test.stdout.log` / `.stderr.log`、`analysis.txt` |
| 02 | `scripts\cargo.ps1 check -p httpx-types --all-targets` | **0** | `Finished dev profile [unoptimized + debuginfo] target(s) in 0.14s`；无 warning/error（`clippy -D warnings` 另行复跑通过） | `02-check-all-targets.stderr.log` |
| 03 | `scripts\cargo.ps1 fmt --all -- --check` | **0（最终 01:27:02 复跑）**；初测 01:23/01:24 为 exit 1（并行 WIP） | 初测 633 行 diff **全部且仅位于 `crates/httpx-tunnel/src/*.rs` 8 文件**（无 httpx-types 文件）；并行 WIP 01:25:30 格式化后 01:27:02 复跑 **exit 0、无 diff**（后续全仓 fmt 通过） | `03-fmt-all.stdout.log`（633 行）、`03c-fmt-all-retry.stdout.log`、`03d-fmt-all-retry2.stdout.log`（空）、`analysis.txt`、`final-check.txt` |
| 03b | `scripts\cargo.ps1 fmt -p httpx-types -- --check` | **0** | 无输出/diff（**WP-01 自身格式完全合规**，全程 exit 0） | `03b-fmt-crate.stdout.log` / `.stderr.log` |
| 04 | `scripts\cargo.ps1 clippy -p httpx-types --all-targets -- -D warnings` | **0** | 仅 `Finished dev profile ... in 0.27s`；**0 warning / 0 error** | `04-clippy.stderr.log` |
| 05 | `set "RUSTDOCFLAGS=-D warnings" && scripts\cargo.ps1 doc --no-deps -p httpx-types` | **0** | `Finished dev profile ... in 0.33s`、`Generated D:\proxy\new\target\doc\httpx_types\index.html`；无 warning | `05-doc.stderr.log` |
| 06 | `scripts\cargo.ps1 tree -p httpx-types -e normal --prefix none` / 默认树 | **0 / 0** | normal 35 行 / default 36 行；唯一 workspace crate 为 `httpx-types v0.1.0`；依赖均为 workspace 外部依赖：`serde 1.0.230`（serde_core/serde_derive）、`serde_json 1.0.157`（itoa/memchr/zmij）、`chrono 0.4.46`（num-traits）、`uuid 1.29.3`（getrandom/cfg-if）、`ipnet 2.12.3`、`thiserror 2.0.21`（thiserror-impl/proc-macro2/quote/syn/unicode-ident）、`http 1.6.0`（bytes），以及 windows-link/autocfg 等传递依赖；**无内部其他 crate（httpx-* 仅自身）、无 tokio/rustls/ring/reqwest/aws-lc/openssl/native-tls/hyper 等 TLS/网络/异步依赖** | `06-tree-normal.stdout.log`、`06b-tree-default.stdout.log`、`analysis.txt`、`Cargo.toml` |
| — | 源码/测试静态分析、README/derive/错误类型/测试断言阅读、快照前后对照 | 0 | `static-and-code-analysis.txt`、`source-read-01.txt`、`source-read-02.txt`、`source-read-tests.txt`、`final-check.txt`：见 §2.4–§2.6 | 同左 |

### 2.4 F-01 复核：五个公开类型手写 Debug 脱敏（medium，closed）

- **实现**（`src/config.rs`）：
  - L924-931 `struct RedactedToken;`：`Debug::fmt` 固定 `formatter.write_str("\"***\"")`，不持有/不读取任何令牌值；L933-945 `struct RedactedOptionalToken(bool);`：仅保存是否存在令牌的布尔值，`Some` 输出 `Some("***")`、`None` 输出 `None`，不持有/不读取令牌内容或长度。
  - 五个公开类型均**不再 `derive(Debug)`**，保留 `Clone/PartialEq/Eq/Serialize/Deserialize` 语义（`TunnelRuntimeConfig` 为 `Clone, PartialEq, Eq`）：
    - `InstanceCreate`（derive L960；手写 Debug L1011-1041）：15 字段全量 `debug_struct`，`tunnel_token` 输出 `RedactedOptionalToken(self.tunnel_token.is_some())`；文档 L947-959/L983-984 注明脱敏、不泄密/长度、真实值仍用于相等/序列化/校验。
    - `InstancePatch`（derive L1053；手写 Debug L1164-1194）：15 个 Option 字段，`tunnel_token` 同样 `RedactedOptionalToken(is_some())`，`None` 保持 `None`。
    - `InstanceConfig`（derive L1225；手写 Debug L1272-1300）：id+15 字段，`tunnel_token` 固定 `RedactedToken`；文档注明固定 `"***"`、序列化/相等用真实值。
    - `InstanceView`（derive L1332；手写 Debug L1344-1353）：输出 `config`（经 `InstanceConfig` 脱敏 Debug）、`desired_state`、`status`；不输出令牌明文/前缀/长度。
    - `TunnelRuntimeConfig`（derive L2032；手写 Debug L2054-2075）：`instance_id/tunnel_token/target/compression_level/max_request_body_bytes/heartbeat_interval_seconds/target_connect_timeout_ms/target_response_header_timeout_ms/target_tls_insecure` 9 字段，`tunnel_token` 固定 `RedactedToken`、其余正常。
  - 静态核对：五个类型 derive 中均无 `Debug`；生产 `src` 中 `DEBUG_SECRET_TOKEN` 测试令牌出现 0 次；`RedactedToken`/`RedactedOptionalToken` 的 Debug 实现仅写固定字符串/布尔分支，无 token 内容参与。
- **测试实际运行通过**：`debug_output_redacts_tunnel_token_for_all_public_config_types`（`tests/instance_config_contract.rs` L1704-1852，helper `assert_debug_redacted` L1676-1701）为 `tests/instance_config_contract.rs` 17 passed 之一（`01-test.stdout.log` 核对 `ok`）：
  - 已知 45 字符令牌 `DEBUG_SECRET_TOKEN="ZzQqVvWwXxYy_0123456789_AbCdEfGhIjKlMnOpQrStUv"`（前缀 8 字符 `ZzQqVvWw`）、另一令牌 `DEBUG_OTHER_TOKEN`（不同内容/长度）；对每个值同时断言 `format!("{value:?}")` 与 `format!("{value:#?}")`：不含完整 token、不含 8 字符前缀、含 `***`、非秘密字段仍显示。
  - `InstanceCreate`：带 token → `tunnel_token: Some("***")`、`name: "api-a"`、`proxy_port: 20001`；无 token → `tunnel_token: None`、不含 `Some`/`***`；解析后真实 `tunnel_token == Some(DEBUG_SECRET_TOKEN)` 仍保留。
  - `InstancePatch`：显式 token → `tunnel_token: Some("***")`、`patched-debug` 可见；`InstancePatch::default()` → `tunnel_token: None`、不含 `***`；真实 token 解析保留。
  - `InstanceConfig`：`tunnel_token: "***"`、`name/target_host` 可见；`clone == config`（Clone/Eq 保留真实值）；替换为 `DEBUG_OTHER_TOKEN` 后 `!=`（不同 token 不等）；`serde_json::to_value(&config)["tunnelToken"] == json!(token)`（**序列化仍输出真实 token**）；另一 token 的 Debug 同样全脱敏。
  - `InstanceView`：`config: InstanceConfig`、`desired_state: Running`、`status: InstanceStatus`、`tunnel_token: "***"`、`connected_clients: 2`、`name: "api-a"` 可见；Clone/Eq 保持且不同 token 的 view `!=`；`serde_json::to_value(&view)["tunnelToken"] == json!(token)`（**视图序列化保留真实 token**）。
  - `TunnelRuntimeConfig`：`instance_id:`、`compression_level: 12`、`tunnel_token: "***"` 等可见；Clone/Eq 保持且不同 token `!=`；另一 token 的 Debug 同样脱敏。
  - 断言覆盖普通/美化格式、完整 token/前缀/长度（不同 token 输出均固定 `***`）、`Some`/`None`、非秘密字段、Clone/Eq 真实语义、`Serialize` 真实令牌保留；确定性强、无遗漏。
- **结论**：F-01 实现、文档与测试符合要求；**关闭（closed）**。

### 2.5 F-02 复核：ASCII 名称唯一性（low，closed）

- **实现**（`src/config.rs` L2314-2318）：`fn normalize_name_key(name: &str) -> String { name.trim().to_ascii_lowercase() }`，why 注释明确仅 ASCII `A`–`Z` 小写折叠、非 ASCII 字符（如 `Ä`/`ä`）保持原字符比较、不使用 Unicode lowercase；`InstanceCreate` 名称字段文档 L963-964 明确“唯一性按 trim + ASCII 小写比较（仅 ASCII A–Z 折叠，非 ASCII 原字符比较）”。（`InstancePatch`/apply 复用同一 `normalize_name_key`；经检查名称冲突路径调用它。）
- **测试实际运行通过**：`name_uniqueness_is_ascii_case_insensitive_only`（`tests/instance_config_contract.rs` L1855-1968）为 instance 契约 17 passed 之一（`ok` 已核对）：
  - 非 ASCII：现有 `Ä` / `ä` 两个实例；创建 `ä` 对照现有 `Ä` → 不冲突（`Ok`）；创建 `Ä` 对照现有 `ä` → 不冲突；PATCH 将当前 `api-patch` 改名为 `ä` 对照含 `Ä` 的集合 → `validate_instance_patch_conflicts` Ok + `apply_instance_patch` 得名 `ä`；改名为 `Ä` 对照含 `ä` → Ok + 得名 `Ä`；`renamed_lower.name != renamed_upper.name`（两者可并存）。
  - ASCII：现有 `api-a`；创建 `API-A`、`  api-a  `、`Api-A` 均被前端校验 `validate_instance_create` 视为合法输入，但与现有冲突检查均返回 `NAME_CONFLICT` 且错误字段含 `name`；PATCH 改名为 `API-A`/`  api-a  ` 对照现有 `api-a` → `NAME_CONFLICT` + 字段 `name`；仅更新自身大小写（自身 `api-a` 改名 `API-A`，排除自身）→ 允许（Ok）。
  - 原 ASCII 名称冲突/端口/目标等既有测试全部保持通过（总 50 passed，无回归）。
- **结论**：F-02 实现、文档与测试符合要求；**关闭（closed）**。

### 2.6 代码质量、错误类型化、依赖与范围抽查

- **生产代码静态扫描**（`static-and-code-analysis.txt`；排除 `#[cfg(test)]` 之后测试模块与注释行）：`src/config.rs` 2,709 行（无 cfg(test)）、`error.rs` 340 生产行、`lib.rs` 29、`net.rs` 246、`target.rs` 151、`time.rs` 58：`TODO|FIXME|todo!|unimplemented!|unreachable!|dbg!|println!|eprintln!` **0 命中**；非注释 `.unwrap()/.expect(/panic!(` **0 命中**；`#[allow…]` 0；非注释 `unsafe` 0；`#![forbid(unsafe_code)]` 与 `#![warn(missing_docs)]` 均在 `lib.rs`；rustdoc `-D warnings` exit 0。测试/doctest 中 `expect` 仅断言辅助（SE t48 亦核对；本 TSE 生产扫描为 0 命中）。
- **错误类型化**：`error.rs` 使用 `thiserror::Error`（`#[derive(Debug, Error)]`）；`ErrorCode` 枚举 **14 个变体**、`ApiError` 经 `#[error(...)]` 统一信封显示（`#[error(` 1 处）；本轮未改错误模型（error.rs 哈希与 t44 一致）；`ApiError` 为公开错误类型且文档齐全（doctest `error::ApiError` 通过）。本轮新增 `RedactedToken`/`RedactedOptionalToken` 仅 `Debug` 格式化，不 panic、不读 token。
- **可读性/注释/文档**：`RedactedToken`/`RedactedOptionalToken` 有私有文档与 why 注释（“不读取/不显示任何字符、前缀或长度”“仅持 bool”）；五类型与 `tunnel_token` 字段文档同步；`normalize_name_key` why 注释解释 ASCII 规则与 Unicode 反例；`InstanceCreate`/`InstanceConfig`/`InstanceView` 等文档完整；命名清晰；无占位/调试残留。`config.rs` 为单文件大模块（2,709 行）但分区注释清晰、纯函数/校验/合并结构可读（t44/t48 已审，本轮仅局部修复）。
- **API 语义保留**：五类型 derive 仍为 `Clone, PartialEq, Eq, Serialize, Deserialize`（`TunnelRuntimeConfig` 为 `Clone, PartialEq, Eq`）；仅移除 `derive(Debug)` 并手写 `Debug`，不改变字段/序列化/验证/合并/冲突逻辑（本轮仅 `Redacted*` + 五个 `impl Debug` + `normalize_name_key` 一行 + 文档 + 测试变化；其余 7 文件哈希与 t8/t44 一致）。
- **依赖边界**：`crates/httpx-types/Cargo.toml` 未变（817 B `a98dc75d…`），仅继承 workspace 依赖 `serde/serde_json/chrono/uuid/ipnet/thiserror/http`；`tree -p httpx-types -e normal`（35 行）与默认树（36 行，仅多 autocfg 等构建依赖）均无内部其他 crate、无 tokio/rustls/ring/reqwest/aws-lc/openssl/native-tls/hyper/h2（`httpx-types` 为唯一 workspace 包；`http 1.6.0` 是 `http` 类型库非网络客户端；无 `reqwest`/TLS）；`Cargo.lock` 当前 40,435 B/`b1bca537…`（01:22:08 其他 WP 变化；不在 9 文件快照内；TSE 未手改）；根 `Cargo.toml` 未变（`1918f573…`）。
- **范围/秘密**：TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t51-wp01/`）；`crates/httpx-types/**` 9 文件、`Cargo.lock`、根 `Cargo.toml`、`origin` 均未改（post-snapshot 9/9 一致）；验证仅产生 `target/` 构建/文档产物；`src` 中无测试令牌字面量；测试令牌均为假值（`ZzQqVvWw…`）；01:27:02 复跑 `fmt --all` exit 0 后 9/9 快照仍一致（01:26:05 复核 changed=[]）。

### 2.7 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。WP-01 `httpx-types` TSE 验证通过（签 2）；F-01/F-02 均验证 closed。
- **O-1（已收口的并行工作区瞬态观察，非 WP-01）**：`scripts\cargo.ps1 fmt --all -- --check` 于 01:23/01:24 初测 exit 1，633 行 diff **全部且仅位于 `crates/httpx-tunnel/src/{client,error,forward,handshake,lib,server,types,zstd_stream}.rs` 8 文件**（当时属并行 WP-05 WIP，不在 WP-01 快照）；WP-01 自身 `fmt -p httpx-types -- --check` 全程 exit 0、9 文件未变；SE t48 时全仓 fmt exit 0。**httpx-tunnel WIP 于 01:25:30 格式化后，TSE 01:27:02 复跑 `fmt --all -- --check` exit 0（无 diff）**；全仓 fmt 已通过，观察关闭。TSE 未修改任何 httpx-tunnel 文件。
- **O-2（观察项，非阻断）**：共享 `Cargo.lock` 在验证期间为 40,435 B/`b1bca537…`（mtime 01:22:08；其他 WP 引入依赖变化）；不在 WP-01 9 文件快照内；WP-01 `Cargo.toml` 未变、依赖树仅 workspace 依赖；TSE 未改锁文件。
- **O-3（观察项，非阻断）**：WP-01 `config.rs` 2,709 行较大（历史 t8 交付，本轮仅修复 F-01/F-02 局部）；模块内分区、命名与文档清楚，无质量门禁违规；后续如需拆分可另行优化（不阻断）。

### 2.8 证据索引（`new/docs/reviews/evidence/t51-wp01/`）

- 快照/范围：`snapshot-sha256.txt`（9 文件 SHA-256/大小/mtime + shared Cargo.lock context）、`post-snapshot.txt`（01:24:44 9/9 未变）、`origin-before.txt`、`origin-after.txt`、`final-check.txt`。
- 命令：`results.txt`；`01-test.stdout.log/.stderr.log`；`02-check-all-targets.stdout.log/.stderr.log`；`03-fmt-all.stdout.log/.stderr.log`；`03b-fmt-crate.stdout.log/.stderr.log`；`03c-fmt-all-retry.stdout.log/.stderr.log`；`04-clippy.stdout.log/.stderr.log`；`05-doc.stdout.log/.stderr.log`；`06-tree-normal.stdout.log`；`06b-tree-default.stdout.log`；`analysis.txt`。
- 源码/测试阅读与静态分析：`source-read-01.txt`（config.rs L910-1045 + 1150-1198）、`source-read-02.txt`（L1298-1356、2040-2086、2295-2330）、`source-read-tests.txt`（tests L1663-1853 新 Debug 测试 + L1855-1968 名称唯一性测试）、`static-and-code-analysis.txt`（derive/生产扫描/错误类型/Cargo.toml/tree/名称测试尾部）。

## 3. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t47）+ SE review pass（t48，[`wp01-httpx-types-r2.md`](wp01-httpx-types-r2.md)）+ TSE 验证 passed（本记录 §2，t51）；9/9 快照与 t48 一致、无 t48 后改动；test 50+3、check/clippy/doc exit 0；`fmt --all -- --check` 初测受并行 httpx-tunnel WIP 影响 exit 1、该 WIP 01:25:30 格式化后 01:27:02 复跑 exit 0，`fmt -p httpx-types` exit 0；tree 仅 workspace 依赖；F-01/F-02 closed；origin 未改；O-2 共享锁文件、O-3 文件规模观察 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 01:29 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：9 项文件当前 SHA-256 与字节数 `9/9` 与 `evidence/t51-wp01/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-01 状态已同步。O-1 已收口（全仓 fmt 01:27:02 复跑 exit 0）；O-2 共享 Cargo.lock 属其他并行 WP、不在 9 文件签署快照；O-3 文件规模观察留待后续按需拆分。本次签署仅对上述 9 项快照有效。 |

## 4. Gate 结论

- **overall：PASSED（三签齐全，WP-01 正式通过，2026-12-21 01:29 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t48）+ TSE `passed`（t51）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改；O-1 已收口（全仓 fmt 复跑通过），O-2/O-3 为非阻断观察。WP-01 仅覆盖 `httpx-types` 共享类型库的 WP 门禁，不代表其余 crate、真实后端集成、任何 R-xx、R-161 差分或最终验收通过。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；F-01/F-02 closed；O-1/O-2/O-3 非阻断观察，其中 O-1 为并行工作区待收口项）；后续：PM 最终签署（签 3）→ WP-01 达成。
- 本记录仅覆盖 WP-01 `httpx-types`（领域类型/配置校验/错误/白名单工具库）的 WP 门禁；不代表其余 crate、真实后端集成、任何 R-xx 或最终验收通过。

*WP-01 `httpx-types` 三签记录 · SE（签 1：pass，t48）· TSE（签 2：passed，t51）· PM（签 3：approved，2026-12-21 01:29 +08:00）*
