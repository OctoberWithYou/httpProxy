# TSE 验证记录 — WP-03 `httpx-proto`（t35 修复后，SE t36 round 2 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-03 `httpx-proto`**：HPX3 v3 线缆编解码（帧头/帧类型/flags/阶段与上限、Reader/Writer 与请求头块、全部握手/业务/控制消息的严格编解码；纯同步、无 I/O；owner：backend-core） |
| 评审轨迹 | `t10` WP-03 实现 → `t34` SE round 1 `needs_revision`（F-01 medium：`ClientHello` 派生 Debug 泄露 token；F-02 low：`RequestMsg` 编码未约束协商 `maxRequestBodyBytes`；见 [`wp03-httpx-proto-r1.md`](wp03-httpx-proto-r1.md)）→ `t35` repair-round-2 → **`t36` SE round 2 `verdict=pass`**（[`wp03-httpx-proto-r2.md`](wp03-httpx-proto-r2.md)）→ **`t39` TSE 独立验证（本记录；attempt 1，attempt_id `30eca77f-f325-437b-ba7f-632ac8db0389`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 00:33 +08:00） |
| SE 评审（签 1） | [`wp03-httpx-proto-r2.md`](wp03-httpx-proto-r2.md)（t36 round 2，2026-12-21 00:26:40）：**`verdict=pass`**；t34 F-01/F-02 全部 **closed**；无新 findings；无回归；WP-03 达到可进入 TSE 独立验证标准。SE 独立复跑：`test -p httpx-proto` exit 0（frame_codec 11 + golden_vectors 11 + messages 22 = **44 passed, 0 failed, 0 ignored** + **1 doctest passed**）；fmt/clippy/doc exit 0；tree 仅 bytes/thiserror；源码无 TODO/unwrap/unsafe 等 |
| 被验证快照（9 个 WP-03 文件） | `crates/httpx-proto/src/messages.rs` 60,585 B / `540daa49d867e272abafecae7b0221fb7edcae0ab8605eb8fc48e6b76035aa7a`（mtime 00:23:48）；`crates/httpx-proto/tests/messages.rs` 81,477 B / `ff2a38b81a13296a32d5916501e7233605bee0d8c933f39cdf9a6aa53b508164`（00:23:48，2,269 行）；其余 7 文件与 t10 快照一致：`Cargo.toml` 668 B / `73786bfa96da9def07503806716eafaeb12096a1d99dbdd380519ec01ae14e58`（00:02:25）；`src/lib.rs` 4,283 B / `42d2c4de294b155ab6d2410997790e3e738f09372c427a1794294d71d153a244`（00:06:46）；`src/error.rs` 4,866 B / `06b07506fe986bf9d5d5184c2d38ad557a777e974867d238f4c28d9a51f2c68e`（00:06:46）；`src/frame.rs` 26,338 B / `8b2aa27b0f58dc7f1f6cec8e10f79ed087319d8ed93ea5a0c219f0b48b95cd67`（00:09:53）；`src/codec.rs` 15,460 B / `5bf072c7cde0cef8f4afc1cfebc3f6e48da995a498e25f925934bc06267240a4`（00:11:11）；`tests/golden_vectors.rs` 17,803 B / `5e29662b6b3820bca0801797027ba66c29523ba9c9f5199aa821410d0229502b`（00:06:46）；`tests/frame_codec.rs` 35,110 B / `de5349f05d3c8658e55d43808607750fa154d86fa95fa1d89eda2f2a8fb91ee7`（00:10:32）。共享 `Cargo.lock` 36,039 B / 157 个 `name =` / `02ca1b59cf892ca863d541baa314a4f33b2e36d7a2f60fe753b3f705560d7f20`（00:14:15）；根 `Cargo.toml` 4,757 B / `1918f5735c84569399377948486dd2aebb565ccf4a8b08a731f8661dad6a2ce7`（22:40:03） |
| 快照冻结核对 | **9/9 哈希/大小与 t35 报告/t36 记录一致**；全部 mtime 早于 t36 评审记录 mtime（00:26:40），**无 t36 后未复审改动**；验证前采集（00:29:17）与验证后复核（00:30:20）**11/11 项（9 WP-03 文件 + Cargo.lock + 根 Cargo.toml）哈希与字节数一致**（changed=[] missing=[]）；`crates/httpx-proto/` 递归仅 9 文件（无新增/残留） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt` / `origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t39-wp03/`），未修改 `crates/httpx-proto/**`、`Cargo.lock`、根 `Cargo.toml` 或 `origin` |
| 证据目录 | [`evidence/t39-wp03/`](evidence/t39-wp03/)：`snapshot-sha256.txt`、`pre-snapshot.txt`、`post-snapshot.txt`、`results.txt`、`01-test.stdout.log/.stderr.log`、`02-fmt.*`、`03-clippy.*`、`04-doc.*`、`05-tree-normal.stdout.log`、`05b-tree-default.stdout.log`、`analysis.txt`、`source-read-01.txt`、`source-read-02.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-21 | [`wp03-httpx-proto-r2.md`](wp03-httpx-proto-r2.md)（t36 round 2）：F-01/F-02 全部 closed，无新 findings，无回归 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §3：11/11 项快照前后一致、9 个 WP-03 文件无 t36 后改动；`test -p httpx-proto` 44 passed + 1 doctest；fmt/clippy/doc exit 0；tree 仅 bytes/thiserror（tokio/TLS/reqwest/aws-lc 0）；F-01/F-02 独立复核通过；origin 未改 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 00:33（+08:00） | PM 核对 owner 自检（t35）、SE t36 pass、TSE t39 passed 与最终 11 项快照；独立只读复核 11/11 哈希与字节数一致（`ok=11 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding；TSE 未代签 |
| WP-03 门禁结论 | — | **PASSED（三签齐全，WP-03 正式通过）** | 2026-12-21 00:33（+08:00） | SE pass + TSE passed + PM approved；观察项 O-1/O-2/O-3 为非阻断，按记录承接后续 WP-05/06 与 WP-11 |

## 1. Owner 自检（t35，前置材料）

- 自检任务 `t35` repair-round-2（owner：backend-core，status=completed）：关闭 t34 round 1 的 F-01（medium）/F-02（low）：
  - **F-01**：`ClientHello` 改为 `#[derive(Clone, PartialEq, Eq)]` 并手写 `Debug`（`token` 固定 `"***"`、`client_id` 正常显示）；模块/结构/字段文档注明脱敏与 Clone/Eq 不变；新增 `client_hello_debug_redacts_token`。
  - **F-02**：新增 `RequestMsg::encode_with_max_body(max)`（先校验 max 范围 → `body.len()≤max` → 共享 `encode_with_limits(max, max+MAX_REQUEST_OVERHEAD)`）；保留 `encode()` 仅 1 GiB 硬上限（共用实现，合法输入字节一致）；修正模块/`encode`/`encode_with_max_body`/`decode` 文档职责边界（`FrameCodec::post_auth` 仅限帧总长、不解析 bodyLen；发送侧必须用 `encode_with_max_body` 或自检；接收端 `decode` 强制 `bodyLen≤max`）；新增 `request_encode_with_max_body_enforces_negotiated_limit`。
  - 仅 2 文件变更（`src/messages.rs` 60,585 B / `tests/messages.rs` 81,477 B）；其余 7 文件与 t10 一致；`Cargo.lock` 由 cargo 自动更新（与 t29 共享快照 36,039 B/157 包/`02ca1b59…` 一致）；`Cargo.toml` 未变（仍仅 `bytes`/`thiserror`）。
- TSE 在本记录 §3 独立复跑命令并逐段阅读实现/测试/文档核对，未直接采信 t35 或 t36 文字。

## 2. SE 代码/架构/质量 review（签 1）

- [`wp03-httpx-proto-r2.md`](wp03-httpx-proto-r2.md)（t36 round 2，2026-12-21）：**`verdict=pass`**；t34 F-01（medium）/F-02（low）全部 closed；无新 findings；无回归；RQ-01…RQ-15 适用项通过。
- SE 独立复测：`test -p httpx-proto` exit 0（frame_codec 11 + golden_vectors 11 + messages 22 = 44 passed, 0 failed, 0 ignored；messages 原 20 + 新增 2；+ 1 doctest passed）；`fmt -p httpx-proto -- --check` exit 0；`clippy -p httpx-proto --all-targets -- -D warnings` exit 0 零告警；`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-proto` exit 0；`tree -p httpx-proto -e normal --prefix none` 13 行仅 httpx-proto + bytes v1.12.2 + thiserror v2.0.21（及 proc-macro 构建依赖），tokio/TLS/ring/reqwest/aws-lc=0；生产源码无 TODO/unwrap/expect/panic/unsafe/#[allow]；快照 9 文件与 t35 一致；`origin` 未改。
- SE 建议 TSE 复核项：9 文件哈希与 t35 一致、无 t36 后未复审改动；`test -p httpx-proto`（44+1）、fmt/clippy/doc、tree；新增两测试断言与文档职责边界；无 TODO/占位；origin 未改；结论写入 TSE 验证记录。本记录 §3 已逐项执行。

## 3. TSE 独立验证（签 2）

### 3.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t36 pass 覆盖的 WP-03 快照（9 个 WP-03 文件 + 共享 `Cargo.lock` + 根 `Cargo.toml` 共 11 项记录）上，TSE 于 2026-12-21 00:29–00:30（+08:00）独立复跑 `test -p httpx-proto`、fmt、clippy、doc、tree，并逐项复核 F-01（ClientHello Debug 脱敏）、F-02（`RequestMsg::encode_with_max_body` 与职责边界）实现、测试断言/文档、代码质量与依赖纯净性。**全部通过，无阻断 finding；11/11 快照前后哈希一致、origin 未改。** 本结论为签 2，不代签 SE/PM；WP-03 须 PM 最终签署（签 3）后方为通过，也不代表任何 R-xx/集成/最终验收通过。

### 3.2 验证环境与快照绑定

- 环境：`D:\proxy\new`，Windows PowerShell 5.1；Rust 命令经官方 `scripts\cargo.ps1` 子进程形式（真实工具链 `D:\user\application\.cargo`/`.rustup`，cargo 1.100.1 工具链，同 M0/t21 环境）。
- 快照（9 个 WP-03 文件 + `Cargo.lock` + 根 `Cargo.toml`）：大小/SHA-256/mtime 见首表与 `snapshot-sha256.txt`；与 t35/t36 记录逐项一致；全部 mtime ≤ 00:23:48 < t36 记录 00:26:40；验证后 00:30:20 复核 11/11 未变（`post-snapshot.txt`）；`crates/httpx-proto/` 递归 9 文件无新增；`Cargo.lock` 36,039 B/157 包/`02ca1b59…` 未变。
- `origin`：验证前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` 未变。

### 3.3 独立复跑命令与结果（日志 `docs/reviews/evidence/t39-wp03/`，`results.txt` 汇总）

| 序 | 命令（`D:\proxy\new`） | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-proto` | **0** | 套件：lib unittests `running 0 tests`；`Running tests\frame_codec.rs` → **11 passed**；`Running tests\golden_vectors.rs` → **11 passed**；`Running tests\messages.rs` → **22 passed**；合计 **44 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out**（各套件 0 failed/0 ignored）；Doc-tests `httpx_proto` → `running 1 test` → **1 passed; 0 failed**（`lib.rs - (line 31) ... ok`）；新增 `client_hello_debug_redacts_token ... ok`、`request_encode_with_max_body_enforces_negotiated_limit ... ok`；无 FAILED/ignored | `01-test.stdout.log` / `.stderr.log` |
| 02 | `... scripts\cargo.ps1 fmt -p httpx-proto -- --check` | **0** | stdout/stderr 均空（无 diff） | `02-fmt.*.log` |
| 03 | `... scripts\cargo.ps1 clippy -p httpx-proto --all-targets -- -D warnings` | **0** | stderr 仅 `Finished dev profile [unoptimized + debuginfo] target(s) in 0.19s`；**0 warning / 0 error** | `03-clippy.stderr.log` |
| 04 | `set "RUSTDOCFLAGS=-D warnings" && ... scripts\cargo.ps1 doc --no-deps -p httpx-proto` | **0** | stderr：`Finished dev profile ... in 0.19s`、`Generated D:\proxy\new\target\doc\httpx_proto\index.html`；**无 warning**（新增 `encode_with_max_body` 的 `# Errors`/链接文档通过） | `04-doc.stderr.log` |
| 05 | `... scripts\cargo.ps1 tree -p httpx-proto -e normal --prefix none` | **0** | **12 行**：`httpx-proto v0.1.0 (D:\proxy\new\crates\httpx-proto)`、`bytes v1.12.2`、`thiserror v2.0.21`、`thiserror-impl v2.0.21 (proc-macro)`、`proc-macro2 v1.0.107`、`unicode-ident v1.0.27`、`quote v1.0.47`、`syn v3.0.10`（含重复 *)；**tokio/TLS/ring/reqwest/aws-lc/openssl/native-tls/hyper 均 0 匹配** | `05-tree-normal.stdout.log` |
| 05b | `... scripts\cargo.ps1 tree -p httpx-proto --prefix none` | **0** | 12 行，内容与 normal 树相同（无 dev 依赖；仅上述 crate）；禁用/传输类依赖 0 匹配 | `05b-tree-default.stdout.log` |
| — | 日志/源码静态分析（测试块计数、tree 依赖、src 扫描、error 类型计数、测试计数、快照复核） | 0 | `analysis.txt`：blocks `[(0,ok,0,0,0),(11,ok,11,0,0),(11,ok,11,0,0),(22,ok,22,0,0),(1,ok,1,0,0)]` → total passed 45（44 集成 + 1 doctest）、failed 0、ignored 0；新增两测试 ok=True；post 11/11 未变 | `analysis.txt` |

### 3.4 F-01 复核：`ClientHello` 脱敏 `Debug`

- **实现**（`src/messages.rs`）：模块文档 L14-15 说明 `ClientHello` 的 Debug 为手写、`token` 固定 `***`（不输出明文/前缀/长度）、可安全用于 `{:?}`/`{:#?}`；结构 L507-519：`#[derive(Clone, PartialEq, Eq)]`（**不再派生 Debug**），字段文档注明 `token` 属秘密、Debug 固定脱敏；手写 `impl std::fmt::Debug for ClientHello` L521-531：
  `formatter.debug_struct("ClientHello").field("token", &"***").field("client_id", &self.client_id).finish()`
  —— `token` 字段始终格式化为常量 `"***"`（不读取 `self.token`），`client_id` 正常显示；`Clone/PartialEq/Eq` 仍派生，`token` 继续参与相等比较（脱敏只影响 Debug 输出，不改变语义）；结构/字段文档与注释解释了 why（避免 `{:?}`/`{:#?}` 把实例 tunnelToken 带入日志/错误上下文）。
- **测试实际运行通过**：`client_hello_debug_redacts_token`（`tests/messages.rs` L2021-2088）为 `tests/messages.rs` 22 passed 之一（`analysis.txt` 核对 `ok`）。断言审阅：
  - 已知 token `0123456789abcdef-super-secret-token-value`、client_id `qa-client`；`{:?}` 不含完整 token、也不含前缀 `0123456789abcdef`；含 `ClientHello`、`***`、`qa-client`；**精确等于** `ClientHello { token: "***", client_id: "qa-client" }`。
  - `{:#?}`（alternate/pretty）同样不含 token 或前缀，含 `***`/`qa-client`/`ClientHello`。
  - `Clone` 后 `cloned == hello`；不同 token 的 `different_token != hello`；更长 token 的 `longer_token != hello`（token 仍参与 Eq）；`format!("{:?}", longer_token) == debug`（不同 token 内容/长度 Debug 输出完全相同 → 不泄露长度）；不同 client_id 正常显示（含 `another-client` 与 `***`）且不含 token。
  - 断言精确且覆盖明文/前缀/长度/alternate/Eq 语义；无遗漏，不依赖时间/IO，确定性。
- **结论**：F-01 实现、文档与测试均符合要求；**关闭（closed）**。

### 3.5 F-02 复核：`RequestMsg::encode_with_max_body` 与职责边界

- **实现**（`src/messages.rs`）：
  - `encode()` L885-906：文档明确**仅施加协议硬上限**（method 合法；`raw_target ≤65535`；头部块合法且 ≤65535；`body ≤ MAX_BODY_HARD_LIMIT`（1 GiB）；总 payload ≤ `MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD`），**不校验**协商 `maxRequestBodyBytes`（签名不含该参数）；明确 `FrameCodec::post_auth` 只约束帧总长 ≤ `max+256 KiB`、不解析 payload 内 `bodyLen`；**WP-05/06 发送侧必须使用 `encode_with_max_body`**（或自检 `body.len()<=max` 且总长 ≤ `max+256 KiB`），否则可能被对端 `decode`（强制 `bodyLen≤max`）拒绝；保留给已知满足协商上限场景与测试/黄金向量。实现调用 `encode_with_limits(MAX_BODY_HARD_LIMIT, MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD)`（L901-906）。
  - `encode_with_max_body(max)` L908-940：文档（L908-926）说明这是发送侧入口、校验顺序（max 范围 `1024..=1,073,741,824` → `InvalidField{field:"maxRequestBodyBytes"}`；`body.len() ≤ max` → `TooLarge{field:"body", length, max}`；总 payload ≤ `max + MAX_REQUEST_OVERHEAD` → `TooLarge{field:"REQUEST payload"}`）、与 decode 对称；实现 L927-940：`validate_max_request_body_bytes(max)?` → `if self.body.len() > max as usize { TooLarge{field:"body", length, max} }` → `encode_with_limits(max_body, max_body + MAX_REQUEST_OVERHEAD)`。
  - 共享 `encode_with_limits` L947-990：依次 `validate_method`、`raw_target ≤ u16::MAX`、`body.len() ≤ body_limit`、`validate_headers`（得到 headers 编码长度）、`payload_len = 2 + method + 2 + raw_target + headers_len + 4 + body` ≤ `payload_limit`、`body_len = u32::try_from`，全部通过后才写缓冲（`Writer::with_capacity(payload_len)`，写 str/bstr/headers/u32/bytes）→ 失败不产生半成品字节；合法输入与 `encode()` 字节一致（同一私有实现）。
  - `decode` 文档 L992-1010 仍说明：参数范围 → payload ≤ `max+262144` → method → rawTarget → 头部块 → `bodyLen ≤ maxRequestBodyBytes` → 剩余字节必须恰等 `bodyLen`；并明确与发送侧对称关系（WP-05/06 应调用 `encode_with_max_body` 并传入同一 `maxRequestBodyBytes`；仅 `encode()`/`FrameCodec::post_auth` 不足以保证对端接受）。模块文档 L16-19 同步职责边界。
- **测试实际运行通过**：`request_encode_with_max_body_enforces_negotiated_limit`（`tests/messages.rs` L2090-2269）为 messages 22 passed 之一（`analysis.txt` 核对 `ok`）。断言审阅：
  - `max=1024`、`body=1024`：`encode_with_max_body(1024)` 成功，payload 长 1039（15 字节开销 + body），≤ max+MAX_REQUEST_OVERHEAD；`decode(payload,1024)` 往返等于原消息；与 `encode()` 输出逐字节相同。
  - `body=1025`：`encode_with_max_body(1024)` 返回 `TooLarge{field:"body", length:1025, max:1024}`；SE t34 反例 `body=2000` 同样返回 `TooLarge{"body",2000,1024}`。
  - 职责边界：`over.encode()`（仅 1 GiB 硬上限）成功且长度 ≤ max+256 KiB；`FrameCodec::post_auth(1024).encode_frame(frame)` 成功且 `decode_frame` 还原；而 `RequestMsg::decode(&raw,1024)` 返回 `TooLarge{field:"bodyLen", length:1025, max:1024}`——与文档一致；同一 `over` 在 `max=1025` 下 `encode_with_max_body(1025)` 与 `decode(...,1025)` 均接受（边界两侧）。
  - 顺序/优先级：合法 max 下 `body=1025` 的非法 method 请求先报 `TooLarge(body,1025,1024)`（body 上限先于 method/header 校验）；非法 max `0/1/1023/1_073_741_825` → `InvalidField{field:"maxRequestBodyBytes"}`，即使 method/body 亦非法仍先报 max 错误。
  - 合法边界：`max=1024`（下界）与 `MAX_BODY_HARD_LIMIT`（1 GiB）小 body 均成功，与 `encode()` 字节相同并 `decode` 往返；非法 method → `InvalidField{field:"method"}`、空 header 名 → `InvalidField{field:"header name"}` 照常传播（与 `encode()` 一致）。
  - 断言覆盖正例/反例/边界/错误字段与优先级/字节一致/职责边界，确定性强；`encode()` 仅硬上限行为与文档一致。
- **结论**：F-02 实现、文档职责边界与测试一致；**关闭（closed）**。下游 WP-05/06 使用 `encode_with_max_body` 的契约已由模块/`encode`/`encode_with_max_body`/`decode` 文档明确（非本 WP 阻断项；建议后续集成评审/测试核对发送侧确实使用该入口）。

### 3.6 代码质量、错误类型化、依赖与范围

- **代码质量**（`analysis.txt` + `source-read-01/02.txt`）：`src/lib.rs` `#![forbid(unsafe_code)]`、`#![warn(missing_docs)]` 存在；5 个生产源文件（codec 434 行、error 142 行、frame 651 行、lib 70 行、messages 1,468 行）扫描 `TODO|FIXME|todo!|unimplemented!|dbg!|println!|eprintln!` **0 命中**；非注释代码 `.unwrap()/.expect(/panic!(` **0 命中**；`#[allow…]` 0；非注释 `unsafe` 0；模块/公共 API/错误变体文档齐全，why 注释充分（Debug 脱敏原因、硬上限 vs 协商上限职责边界、`encode_with_max_body` 校验顺序与对称性、FrameCodec 仅帧总长等）；命名清晰（`encode_with_max_body`、`MAX_REQUEST_OVERHEAD`、`validate_max_request_body_bytes` 等）。
- **错误类型化**：`src/error.rs` `#[derive(Error)]`（thiserror）共 **14 个 `#[error(...)]` 变体**（Truncated/InvalidUtf8/InvalidMagic/UnsupportedVersion/UnsupportedAuthMethod/UnknownType/TypeNotAllowed/InvalidFlags/InvalidStreamId/TooLarge/LengthMismatch/TrailingBytes/InvalidField/Io，t10 已核对；t35 未改 error.rs，哈希与 t10 一致）；本 WP 新增路径使用既有类型化变体 `InvalidField{field:"maxRequestBodyBytes"}`、`TooLarge{field:"body", length, max}`、`TooLarge{field:"bodyLen",…}`，无字符串错误/吞错。
- **测试质量**：`tests/messages.rs` 2,269 行、新增 2 测试实际运行通过；全文件 `#[ignore]` 0、`should_panic` 0、TODO/FIXME 0；`expect/unwrap` 142 处均为测试断言辅助（生产源码 0）；既有 frame_codec(11)/golden_vectors(11)/messages(22) 全部通过，无回归；测试纯内存、确定性、无 I/O/网络/时间依赖。
- **依赖纯净性**：`Cargo.toml` 未变（668 B / `73786bfa…`），仅 `bytes.workspace = true`、`thiserror.workspace = true`、`[lints] workspace = true`；`tree -p httpx-proto -e normal --prefix none` 与默认树均 12 行，只有 `httpx-proto` + `bytes v1.12.2` + `thiserror v2.0.21`（及 `thiserror-impl/proc-macro2/unicode-ident/quote/syn` 构建依赖）；**tokio/TLS/ring/reqwest/aws-lc/openssl/native-tls/hyper 0 匹配**（协议层无传输/运行时依赖泄漏）；`Cargo.lock` 36,039 B/157 包/`02ca1b59…` 与 t35/t36 一致（未手改）；根 `Cargo.toml` 未变。
- **范围/秘密**：TSE 仅写 `docs/reviews/`；`crates/httpx-proto/**`、`Cargo.lock`、根 `Cargo.toml`、`origin` 均未改（post-snapshot 11/11 一致）；验证仅产生 `target/` 构建/文档产物；无新增/残留 crate 文件。

### 3.7 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。WP-03 `httpx-proto` TSE 验证通过。
- **O-1（观察项，非阻断）**：TSE 独立 `tree -p httpx-proto`（默认/normal）输出 **12 行**（SE t36 记录写 13 行，可能为行尾/计数口径差异）；依赖内容逐项一致（仅 bytes/thiserror 及 proc-macro 构建依赖，禁用/传输类依赖 0 匹配），不影响结论。
- **O-2（观察项，非阻断）**：共享 `Cargo.lock` 含其他并行 WP 的依赖变化；本验证绑定 36,039 B/157 包/`02ca1b59cf892ca863d541baa314a4f33b2e36d7a2f60fe753b3f705560d7f20` 与 t35/t36 一致；后续他 WP 更新锁文件不属于 WP-03 快照。
- **O-3（观察项，交接下游）**：`RequestMsg::encode()` 按设计只施加 1 GiB 硬上限；发送侧 WP-05/06 **必须**使用 `RequestMsg::encode_with_max_body(maxRequestBodyBytes)`（或自行确认 body≤max 且总长≤max+256 KiB），接收端 `decode` 已强制 `bodyLen≤max`；该职责边界已在模块/`encode`/`encode_with_max_body`/`decode` 文档明确，建议 WP-05/06 评审/测试核对实际调用。

### 3.8 证据索引（`new/docs/reviews/evidence/t39-wp03/`）

- `snapshot-sha256.txt`（11 项 SHA-256/大小/mtime，采集 00:29:17）、`pre-snapshot.txt`（与 t36 记录对比/无更晚改动）、`post-snapshot.txt`（00:30:20 11/11 未变）、`origin-before.txt`、`origin-after.txt`。
- `results.txt`；`01-test.stdout.log/.stderr.log`；`02-fmt.stdout.log/.stderr.log`；`03-clippy.stdout.log/.stderr.log`；`04-doc.stdout.log/.stderr.log`；`05-tree-normal.stdout.log`；`05b-tree-default.stdout.log`。
- `analysis.txt`（测试块/新增测试/tree/静态扫描/error 计数/测试计数 + 快照复核）；`source-read-01.txt`（messages.rs 1-32/498-552/855-1010）；`source-read-02.txt`（tests/messages.rs 2019-2269 新增两测试全文）。

## 4. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t35）+ SE review pass（t36，[`wp03-httpx-proto-r2.md`](wp03-httpx-proto-r2.md)）+ TSE 验证 passed（本记录 §3，t39）；快照 11/11 前后一致、无 t36 后改动；无阻断 findings；`origin` 未改；O-1/O-2/O-3 为观察项 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 00:33 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：11 项文件当前 SHA-256 与字节数 `11/11` 与 `evidence/t39-wp03/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-03 状态已同步。本次签署仅对上述 11 项快照有效，后续集成/变更须重走相应评审与验证。 |

## 5. Gate 结论

- **overall：PASSED（三签齐全，WP-03 正式通过，2026-12-21 00:33 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t36）+ TSE `passed`（t39）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改。WP-03 仅覆盖 HPX3 v3 编解码纯函数库的 WP 门禁，不代表 `httpx-server`/`httpx-client`/隧道/代理集成、任何产品需求（R-xx）、Docker 场景或最终验收通过；观察项 O-1/O-2/O-3 按记录承接后续 WP-05/06 与 WP-11。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；O-1/O-2/O-3 非阻断）；后续：PM 最终签署（签 3）→ WP-03 达成。
- 本记录仅覆盖 WP-03 `httpx-proto` 的 WP 门禁（HPX3 v3 编解码纯函数库），不代表 `httpx-server`/`httpx-client`/隧道/代理集成、任何产品需求（R-xx）、Docker 场景或最终验收通过。

*WP-03 `httpx-proto` 三签记录 · SE（签 1：pass，t36）· TSE（签 2：passed，t39）· PM（签 3：approved，2026-12-21 00:33 +08:00）*
