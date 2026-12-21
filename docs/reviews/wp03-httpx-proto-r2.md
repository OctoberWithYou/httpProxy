# Review Record — t36 · WP-03 `httpx-proto` SE 评审 · round 2（t35 修复轮）

| 项 | 内容 |
|---|---|
| 被评审任务 | `t35` repair-round-2（修复 `t10` WP-03；owner：backend-core，status=completed） |
| 评审任务 | `t36` review-round-2（kind=review，round 2；reviewer：SE，attempt `28814e1d-94c1-483f-9c84-c5d834ca3a61`） |
| 评审日期 | 2026-12-21（Asia/Shanghai） |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（RQ-01…RQ-15/TQ/DQ；三签：owner 自检 → SE review → TSE 验证 → PM 最终签署）；WP-03 合同见 [`wbs-wave2.md`](../wbs-wave2.md) WP-03、[`protocol.md`](../protocol.md) §3–§7/§11/§13/§14、[`architecture.md`](../architecture.md) §4/§5.4 |
| 被评快照 | 相对 t34 round 1 仅 2 个文件变更：`src/messages.rs` 60,585B `540daa49d867e272…`、`tests/messages.rs` 81,477B `ff2a38b81a13296a…`；其余 7 文件与 t10 快照一致：`Cargo.toml` 668B `73786bfa96da…`、`src/lib.rs` 4,283B `42d2c4de294b…`、`src/error.rs` 4,866B `06b07506fe98…`、`src/frame.rs` 26,338B `8b2aa27b0f58…`、`src/codec.rs` 15,460B `5bf072c7cde0…`、`tests/golden_vectors.rs` 17,803B `5e29662b6b38…`、`tests/frame_codec.rs` 35,110B `de5349f05d3c…`。`Cargo.lock` 36,039B/157 包/`02ca1b59cf89…` 为共享快照（含其他并行 WP；t35 未手改） |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；评审仅写入 `new/docs/reviews/`，未修改 crate、`Cargo.lock` 或 `origin/` |

## 1. 结论

- **SE review（round 2）：`verdict = pass`。**
- t34 round 1 的 **F-01（medium）与 F-02（low）全部关闭**；无新增 blocker/high/medium/low finding；无回归；t34 已核对通过的全部协议契约、依赖纯净性与测试继续成立；WP-03 `httpx-proto` 达到可进入 TSE 独立验证的质量标准。
- 修复核对要点：
  - **F-01 closed**：`ClientHello` 移除 `derive(Debug)`（保留 `Clone, PartialEq, Eq`），手写 `impl std::fmt::Debug for ClientHello` 用 `debug_struct("ClientHello").field("token", &"***").field("client_id", &self.client_id).finish()`；token 明文/前缀/长度均不输出，client_id 正常输出；结构/字段/模块文档注明 Debug 已脱敏且 token 仍参与 Eq。新增 `client_hello_debug_redacts_token` 测试覆盖 `{:?}`、`{:#?}`、精确格式、不含 token/前缀、不同 token 内容/长度 Debug 输出完全相同、Clone/Eq 语义不变、不 panic。
  - **F-02 closed**：新增 `RequestMsg::encode_with_max_body(&self, max_request_body_bytes: u32) -> Result<Bytes, ProtoError>`：先 `validate_max_request_body_bytes(max)`（非法→`InvalidField{field:"maxRequestBodyBytes"}`），紧接 `body.len() ≤ max`（超限→`TooLarge{field:"body",length,max}`），再经共享私有 `encode_with_limits(max_body, max_body + MAX_REQUEST_OVERHEAD)` 校验 method/rawTarget/头部块/总 payload 并编码；保留 `encode()` 仅 1 GiB 硬上限（与前者共用 `encode_with_limits`，合法输入字节一致）。模块文档、`encode`/`encode_with_max_body`/`decode` 文档均已修正职责边界（`encode` 仅硬上限；`FrameCodec::post_auth` 仅限帧总长 ≤ max+256KiB、不解析 bodyLen；发送侧必须用 `encode_with_max_body` 或自检 body≤max；接收端 `decode` 强制 `bodyLen≤max`）。新增 `request_encode_with_max_body_enforces_negotiated_limit` 测试覆盖 max=1024/body=1024 成功并与 decode 往返、与 encode 字节一致；body=1025 与 SE 反例 body=2000 被拒 `TooLarge(body,…,max=1024)`；硬上限 encode/FrameCodec::post_auth 仍接受 body=1025 帧而 decode(1024) 拒 `TooLarge(bodyLen,1025,1024)`（明确职责边界）；max=1025 同请求通过；非法 max 0/1/1023/1GiB+1 → InvalidField(maxRequestBodyBytes) 且优先；合法 max 下 body 超限先于 method/header 校验；max=1024 与 1 GiB 合法边界小 body 通过；非法 method/头名错误照常传播。
- 三签状态：**SE 签（pass）已具备**；TSE 独立验证（签 2）与 PM 最终签署（签 3）待进行，本评审不代签。

## 2. SE 独立复测证据（`D:\proxy\new`，Windows PowerShell 5.1，官方 `scripts\cargo.ps1` 子进程形式）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 合同 verify：测试 | `... scripts\cargo.ps1 test -p httpx-proto` | **exit 0**；`tests/frame_codec.rs` **11 passed**；`tests/golden_vectors.rs` **11 passed**；`tests/messages.rs` **22 passed**（原 20 + 新增 2：`client_hello_debug_redacts_token`、`request_encode_with_max_body_enforces_negotiated_limit`）→ 合计 **44 passed, 0 failed, 0 ignored**；Doc-tests `httpx_proto` **1 passed**；无 warning/error |
| 格式化（crate 范围） | `... scripts\cargo.ps1 fmt -p httpx-proto -- --check` | exit 0（无 diff） |
| Clippy 严格 | `... scripts\cargo.ps1 clippy -p httpx-proto --all-targets -- -D warnings` | exit 0，零 warning/零 error |
| Rustdoc 严格 | `RUSTDOCFLAGS='-D warnings'` + `... scripts\cargo.ps1 doc --no-deps -p httpx-proto` | exit 0，无 warning（新增 `encode_with_max_body` 等文档链接/`# Errors` 通过 rustdoc 检查） |
| 依赖树/纯净性 | `... scripts\cargo.ps1 tree -p httpx-proto -e normal --prefix none` | 13 行：仅 `httpx-proto` + `bytes v1.12.2` + `thiserror v2.0.21`（及其 proc-macro 构建依赖）；tokio=0、TLS/ring=0、reqwest=0、aws-lc=0；`Cargo.toml` 未变（658B/`73786bfa…`），无新依赖 |
| 生产源码扫描 | `src/messages.rs`（变更文件）及全 src 模式扫描 | 无 TODO/FIXME/todo!/unimplemented!/dbg!/println!/eprintln!/.unwrap()/.expect()/panic!/unsafe/#[allow]（整个 crate 仍 0 命中）；`#![forbid(unsafe_code)]`+`#![warn(missing_docs)]` 保持；新增代码为纯安全 Rust |
| 测试代码扫描 | `tests/messages.rs`（2,270 行） | expect/unwrap 142、ignore=0、should_panic=0、TODO=0（`expect` 为断言辅助；新增 2 测试均无 ignore/skip）；其余测试文件未变 |
| 快照一致性 | `Get-FileHash` 9 文件 | `messages.rs` 60,585B/`540daa49d867e272…`、`tests/messages.rs` 81,477B/`ff2a38b81a13296a…` 与 t35 报告一致；其余 7 文件哈希与 t10/t34 快照一致（未改） |
| origin/边界 | `git -C D:\proxy\origin status/diff/rev-parse` | status 空、diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 未改 crate/Cargo.lock |

## 3. Findings 关闭核对（t34 → t36）

| id | 原级别 | 本轮核对 | 状态 |
|---|---|---|---|
| F-01 | medium | `src/messages.rs:507-531`：`ClientHello` 仅 `#[derive(Clone, PartialEq, Eq)]`；手写 `impl std::fmt::Debug` 使用 `formatter.debug_struct("ClientHello").field("token", &"***").field("client_id", &self.client_id).finish()`；token 值/前缀/长度不输出（对 `&"***"` 做 Debug 输出固定 `"***"`）；`client_id` 正常输出；结构/字段/模块文档（messages.rs:14-15、507-519、522-523）注明 Debug 已脱敏、可安全用于 `{:?}`/`{:#?}`、Clone/Eq 不变且 token 仍参与比较。`tests/messages.rs:2021-2088` 新增 `client_hello_debug_redacts_token`：断言 `{:?}` 精确等于 `ClientHello { token: "***", client_id: "qa-client" }`、不含 token 或前缀、`{:#?}` 同样脱敏、Clone/Eq 保留（不同 token 不相等）、不同 token 内容/长度 Debug 输出完全相同（不泄露长度）、不同 client_id 正常显示且不含 token、不 panic。SE 复跑：`messages.rs 22 passed`（含该测试）。 | **closed** |
| F-02 | low | `src/messages.rs:871-990`：`encode()`（901-906）→ `encode_with_limits(MAX_BODY_HARD_LIMIT, MAX_BODY_HARD_LIMIT + MAX_REQUEST_OVERHEAD)`；`encode_with_max_body(max)`（927-940）先 `validate_max_request_body_bytes(max)`（1024..=1 GiB，否则 `InvalidField{maxRequestBodyBytes}`），紧接 `body.len() > max` 检查（`TooLarge{field:"body", length:body.len(), max}`），再 `encode_with_limits(max_body, max_body + MAX_REQUEST_OVERHEAD)`；私有 `encode_with_limits`（947-990）依次校验 method、rawTarget≤65535、body≤body_limit、headers（validate_headers）、payload_len≤payload_limit、body_len u32，校验全过后才写缓冲，编码字节与旧实现一致；文档（messages.rs:16-19、885-897、908-926、992-1005）已准确区分硬上限/协商上限/帧层总长/接收端 decode 强制职责，明确发送侧（WP-05/06）必须用 `encode_with_max_body` 或自检。`tests/messages.rs:2090-2269` 新增 `request_encode_with_max_body_enforces_negotiated_limit` 覆盖全部边界（见 §1）。SE 复跑通过；`fmt/clippy/doc` 通过；`encode()` 仅硬上限行为与文档一致；`decode` 未改且仍强制 `bodyLen≤max`。 | **closed** |

**新发现 findings：无（0 条）。**

## 4. 质量门禁复核（quality-gate v1.0）

- **RQ-01 fmt**：`fmt -p httpx-proto -- --check` exit 0。
- **RQ-02 clippy**：`clippy -p httpx-proto --all-targets -- -D warnings` exit 0、零 warning/零 error。
- **RQ-03 测试**：44 集成测试（frame_codec 11 + golden_vectors 11 + messages 22）+ 1 doctest 全过；原 42 项全部保持通过，无回归；新增 Debug 脱敏测试与 max-body 编码边界测试覆盖 F-01/F-02 全部要求且含反例/边界/优先级/字节一致断言；无 ignore/skip/TODO；测试确定性（无 I/O/网络/时间依赖）。
- **RQ-04 unsafe/unwrap/expect/panic**：生产源码零 unwrap/expect/panic!/todo!/unimplemented!/dbg!/println!/unsafe/#[allow]；`#![forbid(unsafe_code)]`；测试中 expect 为断言辅助（允许）。
- **RQ-05 错误处理**：新入口类型化错误 `InvalidField(maxRequestBodyBytes)`/`TooLarge(body,…,max)`/`TooLarge(REQUEST payload)`/method/header 错误；校验先于写缓冲；`encode()` 与 `encode_with_max_body` 共用实现避免行为漂移；无吞错。
- **RQ-06 模块/公共 API 文档**：`encode_with_max_body` 有完整文档（语义、三步校验、与 decode 对称关系、错误类型）；`encode`/`decode`/模块文档更新；`ClientHello` 结构/字段/手写 Debug 文档完整；`#![warn(missing_docs)]` + `rustdoc -D warnings` 通过；doctest 通过。
- **RQ-07 解释性注释**：Debug 脱敏原因（避免 `{:?}`/`{:#?}` 把 tunnelToken 带入日志或错误上下文）、`encode_with_max_body` 为何在 body 超限时先返回、为何保留第 3 条总长校验（开销上限 131085 < 262144）、`encode()` 仅硬上限的职责说明、why 与边界注释充分。
- **RQ-08 命名/结构**：`encode_with_max_body`、`encode_with_limits`、`validate_max_request_body_bytes` 命名清晰；共享私有实现避免重复；测试名/断言分组清晰（成功边界/超限/反例/职责边界/非法参数优先级/max 边界/其他字段传播）。
- **RQ-09 无死代码/占位/未使用/调试**：新增代码均被使用；无 TODO/FIXME/占位/调试输出/未解释 allow；clippy -D warnings 通过。
- **RQ-10/11 类型不变量/并发**：max 参数先校验再参与算术（`max_body + MAX_REQUEST_OVERHEAD` 在 max≤1GiB 时安全不溢出）；`body.len() ≤ max_body` 保证 `u32::try_from(body.len())` 恒成功；纯函数无并发/异步状态；`Debug` 实现无格式化 panic。
- **RQ-12 日志/秘密**：`ClientHello` Debug 手写脱敏（token 固定 `"***"`，不泄露内容/前缀/长度），模块与字段文档明确可安全用于日志/错误上下文；`ClientHello` 的 `Clone/PartialEq/Eq` 保持（token 仍参与 Eq）；其他错误/类型语义未变，无新增秘密输出路径。
- **RQ-13 依赖边界/版本**：`Cargo.toml` 未变（bytes + thiserror + lints），生产树 13 行无 tokio/TLS/网络/reqwest/aws-lc；`Cargo.lock` 共享快照含其他 WP 变化，t35 未手改依赖。
- **RQ-14 文档同步**：模块/结构/方法/测试文档与实现一致；`encode` 旧误导说明已修正为准确职责边界；`encode_with_max_body` 作为发送侧入口已明确指向 WP-05/06；与 protocol §6.1 对称。
- **RQ-15 范围卫生**：t35 仅改 `src/messages.rs` 与 `tests/messages.rs`（2 文件）；未改 Cargo.toml/frame/codec/golden/frame_codec/其他产品代码/脚本/README/origin；SE 未改实现。
- **观察（非 finding、交接 WP-05/TSE，沿用 t34）**：`FrameLimits`/`FrameCodec` 对 RESPONSE 统一上限 196608（首帧），后续 RESPONSE 帧 1..=65536 由流层调用 `validate_response_body_chunk` 校验（文档已说明，helper 与测试已覆盖）；WP-05 收到同流第 2+ 个 RESPONSE 时须先调用该函数，TSE 验证时确认集成覆盖。另：共享 Cargo.lock 含其他并行 WP 变化，TSE 验证以届时快照核对。

## 5. Gate 记录（WP-03 / t36）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-core，t35） | 已提供 | t35 报告列出 F-01/F-02 修复点（手写 Debug、`encode_with_max_body`、文档修正、2 个新测试）、文件哈希与验证输出；SE 独立复跑核对一致（2 文件哈希/大小、44+1 测试、fmt/clippy/doc/tree） |
| SE 代码/架构/质量 review（t36，签 1） | **pass** | F-01 medium closed（ClientHello Debug 手写脱敏 `"***"` + 测试）；F-02 low closed（`encode_with_max_body` 协商上限强制 + 共享 `encode_with_limits` + 文档职责边界修正 + 全面测试）；无新 findings；无回归（原 42 项测试全过，新 2 项通过） |
| TSE 验证（签 2） | **待进行** | 建议 TSE 复核：9 文件哈希/大小（messages.rs `540daa49d867…`、tests/messages.rs `ff2a38b81a13…`，其余 7 文件与 t10 一致）、`test -p httpx-proto` 44+1 通过、fmt/clippy/doc、tree（仅 bytes/thiserror，无 tokio/TLS/网络）、`client_hello_debug_redacts_token` 与 `request_encode_with_max_body_enforces_negotiated_limit` 断言、origin 未改；签署结论写入 t36/TSE 验证记录 |
| PM 最终签署（签 3） | **pending** | 待 TSE 验证 passed 后核对三签材料并签署 `approved` |
| Gate 结论 | **SE review PASS；WP-03 三签未齐全（待 TSE passed + PM approved）** | 本评审不代签 TSE/PM；TSE 通过 + PM 签署后 WP-03 方为通过 |

*Review Record t36 · SE · 2026-12-21（WP-03 round 2，verdict=pass）；本评审仅写入 `new/docs/reviews/`（本记录与 `review-log.md`），未修改 `crates/httpx-proto/**`、`Cargo.lock`、其他实现/测试或 `origin/`。*