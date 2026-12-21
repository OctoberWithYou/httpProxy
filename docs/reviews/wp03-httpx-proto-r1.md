# Review Record — t34 · WP-03 `httpx-proto` SE 评审（round 1）

| 项 | 内容 |
|---|---|
| 被评审任务 | `t10` WP-03 `httpx-proto`：HPX3 v3 线缆编解码（owner：backend-core，attempt 1 completed） |
| 评审任务 | `t34`（WP-03 SE 架构/代码质量评审，kind=review，round 1；reviewer：SE，attempt `63a783e4-65f1-49c0-899a-16943b1f6721`） |
| 评审日期 | 2026-12-21（Asia/Shanghai；会话日期 2026-12-20 晚延续） |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（RQ-01…RQ-15/TQ/DQ；三签：owner 自检 → SE review → TSE 验证 → PM 最终签署）；WP-03 合同见 [`wbs-wave2.md`](../wbs-wave2.md) WP-03、[`protocol.md`](../protocol.md) §3–§7/§11/§13/§14、[`architecture.md`](../architecture.md) §4/§5.4 |
| 被评快照 | `crates/httpx-proto/Cargo.toml` 668B `73786bfa96da…`；`src/lib.rs` 4,283B `42d2c4de294b…`；`src/error.rs` 4,866B `06b07506fe98…`；`src/frame.rs` 26,338B `8b2aa27b0f58…`；`src/codec.rs` 15,460B `5bf072c7cde0…`；`src/messages.rs` 55,293B `716eefa2ed05…`；`tests/golden_vectors.rs` 17,803B `5e29662b6b38…`；`tests/frame_codec.rs` 35,110B `de5349f05d3c…`；`tests/messages.rs` 71,814B `75b1262f9ce2…`（9 文件 SHA-256/大小与 t10 自检报告一致）。共享 `Cargo.lock` 由其他并行 WP 持续更新，不在本评审快照范围（t10 仅声明未手改） |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；评审仅写入 `new/docs/reviews/`，未修改 crate、`Cargo.lock` 或 `origin/` |

## 1. 结论

- **SE review（round 1）：`verdict = needs_revision`（不通过，退回修复后 round 2 复审）。**
- `httpx-proto` 主体实现质量很高：42 个集成测试 + 1 个 doctest 全部通过（golden 字面量独立手工推导、frame_codec 11 测试、messages 20 测试）、`fmt -p`/`clippy -D warnings`/`rustdoc -D warnings` 全绿；依赖仅 `bytes` + `thiserror`（生产树 13 行，无 tokio/TLS/网络/reqwest/aws-lc）；`#![forbid(unsafe_code)]` + `#![warn(missing_docs)]`；生产源码零 `unwrap/expect/panic!/todo!/unimplemented!/dbg!/println!`；10 字节大端帧头、阶段/类型/flags/streamId/长度上限、先校验后分配、长度炸弹拒绝、BytesMut 增量切帧/Read/Write、Reader/Writer、bstr/str/headers 块限制、全部消息严格编解码、AbortCode/ErrorKind/RejectCode/TargetOutcome 元数据映射等逐一核对与 protocol.md 一致；代码风格、命名、模块/公共 API 文档注释、why 注释优秀。
- **阻断/需修 findings（2 项）**：
  - **F-01（medium）** `ClientHello` 派生 `Debug` 会直接打印 `token`（实例 `tunnelToken`，协议明确“绝不写入日志/指标/审计”）；类型本身是公开 API，任何 `{:?}` 日志/错误上下文都会把秘密泄露；需手写 `Debug` 对 `token` 脱敏并补测试。
  - **F-02（low）** `RequestMsg::encode` 不校验协商的 `maxRequestBodyBytes`，但文档声称“连接协商的较小 maxRequestBodyBytes 由 FrameCodec::post_auth 的编码校验…约束”不成立：`FrameCodec::post_auth(max)` 只校验帧总长 ≤ max+256KiB，不解析 payload 内的 bodyLen；body 略大于 max 但总长仍 ≤ max+256KiB 时编码会成功，直到接收端 `RequestMsg::decode` 才拒绝。需提供带 max 的编码入口或在文档/调用约定中明确发送方必须自检，并补边界测试。
- 无 blocker/high finding。三签：SE round 1 = needs_revision；TSE 未启动；PM 未签；Gate = **NOT PASSED**。修复后新建 `wp03-httpx-proto-r2.md`（round 2）复审，不覆盖本记录。

## 2. SE 独立复测证据（`D:\proxy\new`，Windows PowerShell 5.1，官方 `scripts\cargo.ps1` 子进程形式）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 合同 verify：测试 | `... scripts\cargo.ps1 test -p httpx-proto` | **exit 0**；`tests/frame_codec.rs` **11 passed**；`tests/golden_vectors.rs` **11 passed**；`tests/messages.rs` **20 passed**（合计 **42 passed, 0 failed, 0 ignored**）；Doc-tests `httpx_proto` **1 passed**（lib.rs 示例）；无 warning/error |
| 格式化（crate 范围） | `... scripts\cargo.ps1 fmt -p httpx-proto -- --check` | exit 0（无 diff） |
| Clippy 严格 | `... scripts\cargo.ps1 clippy -p httpx-proto --all-targets -- -D warnings` | exit 0，零 warning/零 error |
| Rustdoc 严格 | `RUSTDOCFLAGS='-D warnings'` + `... scripts\cargo.ps1 doc --no-deps -p httpx-proto` | exit 0，无 warning（公共 API/模块文档齐全） |
| 依赖树 | `... scripts\cargo.ps1 tree -p httpx-proto -e normal --prefix none` | 13 行：仅 `httpx-proto` + `bytes v1.12.2` + `thiserror v2.0.21`（及其 proc-macro 构建依赖 proc-macro2/quote/syn/unicode-ident）；`tokio=0`、TLS/ring=0、`reqwest=0`、`aws-lc=0`；无网络/TLS/运行时依赖，符合纯同步无 I/O 定位 |
| 生产源码扫描 | `Select-String crates/httpx-proto/src/*.rs -Pattern 'TODO|FIXME|todo!|unimplemented!|unreachable!|dbg!|println!|eprintln!|unwrap|expect|panic!|unsafe|allow'` | 仅命中 `lib.rs:34/36/38` doctest 内的 `.expect(...)`（可运行 doctest 示例）；生产实现代码零 `unwrap/expect/panic!/todo!/unimplemented!/unreachable!/dbg!/println!/unsafe/TODO/FIXME/#[allow]`（无任何 lint 豁免）；`#![forbid(unsafe_code)]`、`#![warn(missing_docs)]`（lib.rs:42-43） |
| 测试代码扫描 | 三测试文件 `expect/unwrap`、`panic!`、`#[ignore]/#[should_panic]`、TODO 统计 | `frame_codec.rs` 973 行（expect/unwrap 60、panic! 15、ignore 0、TODO 0）；`golden_vectors.rs` 533 行（23/0/0/0）；`messages.rs` 2018 行（131/15/0/0）。`expect` 为测试断言辅助、`panic!` 在错误分类断言辅助/match 分支中带诊断消息；无跳过/忽略/占位 |
| 快照一致性 | `Get-FileHash` 9 文件 | 9 文件 SHA-256 与大小全部与 t10 自检报告前缀一致（见上表）；`Cargo.toml` 仅 `bytes.workspace = true`、`thiserror.workspace = true`、`[lints] workspace = true`，无 tokio/TLS/网络依赖 |
| 金标向量独立性 | 阅读 `tests/golden_vectors.rs` | 11 个 golden 测试：帧头大端/边界（`02 01 7fffffff 00030000`、`06 00 00000000 00000000` 等）、类型码/名称表、CLIENT_HELLO/SERVER_AUTH_OK/SERVER_REJECT/REQUEST/RESPONSE 首帧+后续/SSE_HEAD+CHUNK+END/HEARTBEAT+WINDOW_UPDATE/ABORT/TARGET_RESULT 的十六进制字面量均为按 protocol.md §3–§6 手工独立推导（文件头说明并有逐字段分组注释）；断言 `encode → 与字面量逐字节相等 → decode → 与原结构相等 → re-encode 字节相等`，非“实现自证”；含 `message`/`text` 等示例值 |
| origin/边界 | `git -C D:\proxy\origin status/diff/rev-parse` | status 空、diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变 |

## 3. 逐项评审结论（protocol.md / WBS WP-03 / architecture）

| 检查项 | 结论 | 依据 |
|---|---|---|
| 依赖方向与纯度 | **通过** | 仅 `bytes`/`thiserror`，无内部 crate 依赖（架构允许依赖 httpx-types，本 WP 不需要）；纯同步无 I/O、无线程/任务；生产树无 tokio/TLS/网络/reqwest/aws-lc；`[lints] workspace = true` 保留 |
| 帧类型/Flags/Phase | **通过** | `FrameType` 完整覆盖预认证 0x20–0x22、认证后 0x01–0x09（`from_u8`/`as_u8`/`phase`/`name`）；`Flags::END_STREAM=0x01`、`RESERVED_MASK=0xFE`；`Phase::{PreAuth,PostAuth}`；`is_connection_level` 覆盖 ClientHello/ServerAuthOk/ServerReject/Heartbeat，其余为请求流帧；`is_flow_controlled` 仅 RESPONSE/SSE_CHUNK。与 protocol §3/§4/§13 一致（预认证不计入隧道 by-type，`name()` 注释说明仅日志诊断） |
| 10 字节大端帧头/先校验后分配 | **通过** | `HEADER_LEN=10`；`FrameHeader::decode` 依次校验 type→阶段允许→flags（保留位非 0 或 END_STREAM 用于非 RESPONSE 均拒绝）→streamId（连接级必须 0；流帧 1..=2^31-1）→length（按类型上限；SSE_CHUNK 0 拒绝；SSE_END/HEARTBEAT 必须 0；TARGET_RESULT 精确 40；WINDOW_UPDATE 精确 4）；`FrameHeader::validate` 不分配内存；`FrameCodec::read_frame` 先读满 10 字节头、校验后才 `vec![0u8; length]`；`decode_from` 对不足 10 字节/不完整 payload 返回 `Ok(None)` 且缓冲区不变，帧头非法立即 Err 不等待 payload；`read_frame` 干净 EOF→`Ok(None)`、半帧→`Truncated`、处理 `Interrupted`；测试覆盖 0xFFFFFFFF 长度炸弹在帧头阶段 `TooLarge`、未知类型/阶段错配/flags/streamId/固定长度/逐类型上限边界（512/1024/512、REQUEST max+256KiB、1GiB 硬上限+余量、RESPONSE 196608、SSE_HEAD 131072、SSE_CHUNK 65536、ABORT 259、TARGET_RESULT 40、WINDOW_UPDATE 4） |
| `FrameLimits`/`FrameCodec` | **通过（附观察）** | `FrameLimits::pre_auth()`/`post_auth(maxRequestBodyBytes)`（校验 1024..=1,073,741,824）、`max_payload_len` 逐类型；`Frame::encode/decode` 严格单帧（多余→TrailingBytes、不足→Truncated）；`encode_frame/decode_frame/read_frame/write_frame/decode_from` 齐全，写入前校验、出错不写入/不返回字节；增量 `BytesMut` 零拷贝切帧，支持一次多帧/逐字节喂入。**观察（职责交接，非 finding）**：`FrameLimits::max_payload_len(PostAuth, Response)` 统一为 196608（首帧上限），后续 RESPONSE 帧的 1..=65536 限制由 `validate_response_body_chunk` 在流层校验（frame.rs/messages.rs 文档明确说明）；WP-05 必须在收到同流第二个及之后 RESPONSE 帧时调用该函数（测试 `raw_chunk_validators_enforce_1_to_65536` 已覆盖 helper 本身）。 |
| Reader/Writer/bstr/str | **通过** | 大端 u8/u16/u32/u64；`read_bytes/read_array` 边界检查（不足 `Truncated{context,needed}`，不推进游标）；`bstr` u16 长度（读借用零分配、写 `u16::try_from` 超 65535→TooLarge 且不写入）；`str` UTF-8 校验→`InvalidUtf8{field}`；`finish` 多余字节→TrailingBytes；`Writer` 写入 API 无隐藏 panic；测试边界 0/65535/65536 与截断、非法 UTF-8、尾随字节 |
| headers 块 | **通过** | `HeaderField` 保留原始名称字节/多值顺序、不规范化不合并；名称 1..=256、非空、禁 NUL/CR/LF/冒号；valueCount 1..=64；值 0..=65535、禁 CR/LF/NUL；条数 0..=512；整块编码总长 ≤65535；`validate_headers` 先校验后写（失败缓冲不变）；`read_headers` 逐项读取时在复制/分配前检查块上限（每步 `pos-block_start`），`Vec::with_capacity` 仅 count≤512 / valueCount≤64，`Bytes` 复制仅在校验后；测试覆盖 512/513、name 256/257、valueCount 0/64/65、单值 65535/65536、整块 65535/65536、坏字符、截断、尾随字节、多值与原始字节保真 |
| 预认证消息 | **通过** | `ClientHello`: magic HPX3/version 3/authMethod 1、token UTF-8 字节 16..=128、clientId 0..=64 字节、总 payload ≤512（encode 最大 203）；`ServerAuthOk`: 字段/顺序/取值与 protocol §5.2 完全一致（connId、scheme 0/1、targetHost 1..=253、port 1..=65535、compression 1..=22、heartbeat 1..=3600、maxRequestBody 1024..=1GiB、targetConnectTimeout 100..=600000、targetResponseHeaderTimeout 100..=3,600,000、targetTlsInsecure 0/1、initialStreamWindow 固定 1048576、maxChunk 固定 65536、payload≤1024）；`ServerReject`: code 1..=5、message UTF-8 ≤256、payload≤512；编码侧/解码侧均校验并覆盖边界/截断/非法枚举/多余字节 |
| 认证后消息 | **通过（F-02 为发送侧编码约束缺口）** | `RequestMsg`: method 7 大写白名单、rawTarget 原始字节 bstr ≤65535、headers 块、bodyLen u32 与剩余字节精确一致、bodyLen≤maxRequestBodyBytes、payload≤max+262144；`ResponseFirst`: status 100..=599、headers、bodyChunk≤65536、总长≤196608；`SseHead`: status+headers、≤131072；`AbortMsg`: code 1..=10、UTF-8 message ≤256、≤259；`TargetResultMsg`: 精确 40 字节（2+1+1+8+8+4+8+8）且顺序/类型与 §6.6 一致、status 0 或 100..=599、outcome 0..=4、errorKind 0..=7；`WindowUpdate`: 精确 4 字节且 increment>0；`Heartbeat`: 空 payload；`validate_response_body_chunk`/`validate_sse_chunk`: 1..=65536；全部 encode/decode 严格拒绝截断/超长/非法枚举/尾随字节且文档注明跨字段一致性由发送方保证。**F-02**：`RequestMsg::encode` 仅有 1GiB 硬上限，不校验协商 maxRequestBodyBytes，且文档声称 FrameCodec::post_auth 的编码校验会约束它（实际只约束帧总长），发送侧缺少带 max 的编码入口（见 §4） |
| 枚举/映射元数据 | **通过** | `TargetScheme` 0/1；`RejectCode` 1–5 + 名称 + 客户端退出码（BadVersion/ProtocolError/Internal→1、AuthFailed→2、InstanceUnavailable→None 可重试）；`AbortCode` 1–10 + 名称 + `downstream_status`（1/4/5/8/9/10→502；2/3→504；6/7→None）+ 方向（C→S:1–6,8,9,10；S→C:7,8）+ `terminates_stream_only`(6,7) + `error_kind`（1→Unreachable…5→Protocol、8→Internal、9→ClientShutdown、6/7/10→None）；`TargetOutcome` 0–4；`ErrorKind` 0–7 + `abort_code` 反向映射；测试 `abort_code_metadata_matches_protocol_table`/`target_outcome_and_error_kind_codes_and_names` 逐项断言与 protocol 表一致 |
| 错误类型化/不 panic/不泄露秘密 | **基本通过（F-01）** | `ProtoError` 14 变体（Truncated/InvalidUtf8/InvalidMagic/UnsupportedVersion/UnsupportedAuthMethod/UnknownType/TypeNotAllowed/InvalidFlags/InvalidStreamId/TooLarge/LengthMismatch/TrailingBytes/InvalidField/Io），全部有字段文档；错误只含字段名/长度/数值/静态原因，不包含 token/请求体/响应体/头部内容；生产代码无 panic/unwrap/expect；解码错误不按声明长度做无界分配。**F-01**：`ClientHello` 公开结构派生 `Debug`，`{:?}` 会输出 `token` 明文（与 §5.1 token 绝不入日志冲突/易误用） |
| 测试质量与覆盖 | **通过（附 F-01/F-02 补充测试）** | 42 集成测试 + 1 doctest 全过；三测试文件共 3,524 行；金标向量独立手工十六进制（见 §2），非自证；frame_codec 11 测试覆盖阶段/类型/flags/streamId/逐类型上限/长度炸弹/同步 Read/Write/BytesMut 增量/逐字节喂入/EOF/IO 错误；messages 20 测试覆盖 HeaderField/Reader/Writer 边界、各消息黄金往返与非法输入（截断/超长/错误枚举/非法 UTF-8/尾随字节/边界值 100/599、0/1/65535/65536 等）、原始多值保真、chunk validators、枚举表；测试使用 `expect`/`panic!` 作为断言辅助且带上下文，无 `#[ignore]`/跳过；建议随 F-01 增加 Debug 脱敏测试、随 F-02 增加带 max 的编码边界测试 |
| 可读性/命名/文档注释/why 注释/无 TODO 占位死代码 | **通过** | lib/frame/codec/messages/error 模块文档完整（含示例与不变量、严格性、错误语义）；公共结构/字段/枚举/函数均有 `///` 文档（`#![warn(missing_docs)]` + `rustdoc -D warnings` 通过）；错误变体的 `# Errors` 段完整；why 注释解释“先校验再分配”、flags/streamId 规则、headers 上限、bstr u16、golden 向量独立推导、max body 硬上限等；命名清晰（`RequestMsg`/`ResponseFirst`/`SseHead`/`AbortMsg`/`TargetResultMsg`/`WindowUpdate`/`TargetOutcome`/`ErrorKind`/`AbortCode`/`RejectCode`）；函数分区清楚、无重复逻辑、无死代码/占位/注释代码/调试输出/未解释 allow |
| README/文档同步 | **通过（按本 WP 范围）** | t10 自检说明与代码一致；WP-03 为库 crate，README 完整用法由 WP-11 汇总（WP-03 职责范围内文档已写入各模块/类型）；`docs/protocol.md` 未见与实现不符处；`Cargo.toml` 注释准确 |

## 4. 结构化 Findings

| id | severity | file:line | problem（问题/影响/责任模块） | requiredFix（可执行修复要求） | 状态 |
|---|---|---|---|---|---|
| F-01 | **medium** | `crates/httpx-proto/src/messages.rs:502-508`（`#[derive(Debug, Clone, PartialEq, Eq)] pub struct ClientHello { pub token: String, ... }`）；协议 `docs/protocol.md` §5.1（token 绝不写入日志/指标/审计） | **`ClientHello` 的派生 `Debug` 会把实例 `tunnelToken` 明文写入调试输出（秘密泄露风险）。** 责任模块：backend-core `httpx-proto`。`ClientHello` 是公开 API 且 `token` 字段自身文档写明“属于秘密，调用方不得写入日志/指标”，但 `#[derive(Debug)]` 使 `tracing::debug!(?hello)`、`format!("{:?}", hello)`、`assert`/错误上下文等任何 Debug 格式化都把 token 原文展开；`client_id` 同时输出（非秘密可保留）。这违反 protocol §5.1 对 token 的日志禁入要求，也会让后续 WP-05/WP-07 的调试日志/错误上下文轻易泄露令牌；虽然当前 crate 自身不打日志、测试未触发，但作为协议安全边界类型应在类型层防止误用（medium）。 | 手写 `impl std::fmt::Debug for ClientHello`（移除 derive Debug，其他 Clone/PartialEq/Eq 保留）：输出结构名与 `client_id`，将 `token` 固定替换为 `"***"`（或 `<redacted>`，不输出长度以外的任何内容；建议不要输出 token 长度/前缀）；同步类型/字段文档注明 Debug 已脱敏。新增单元测试：`format!("{:?}", ClientHello{token:"0123456789abcdef", client_id:"qa"})` 不含 token 子串、包含 `***`/client_id、不 panic；同时可加回归确认其他错误消息不含 token（现有错误测试可保留）。重跑 `test -p httpx-proto`、`fmt -p httpx-proto -- --check`、`clippy -p httpx-proto --all-targets -- -D warnings`、`RUSTDOCFLAGS=-D warnings cargo doc --no-deps -p httpx-proto` 并贴输出。 |
| F-02 | low | `crates/httpx-proto/src/messages.rs:861-911`（`RequestMsg::encode`）、`:913-927`（decode 文档/实现）、`src/frame.rs:225-238,251-258,436-449,532-534`；协议 `docs/protocol.md` §4.2/§6.1 | **`RequestMsg::encode` 不受协商 `maxRequestBodyBytes` 约束，且文档声称 FrameCodec::post_auth 编码校验会约束它——实际不成立。** 责任模块：backend-core `httpx-proto`。`RequestMsg::encode` 只校验 `body ≤ 1 GiB` 硬上限与 payload ≤ 1 GiB+256 KiB（messages.rs:880-898），不接收/不校验连接协商的 `maxRequestBodyBytes`；`FrameLimits::post_auth(max)` 的帧上限只是 `max + 262144`（frame.rs:256-258），`Frame::header/encode`/`FrameCodec::encode_frame` 只查帧总长，不解析 payload 里的 `bodyLen`。因此 max=1024 时构造 `RequestMsg{method:"GET",raw_target:"/",headers:[],body:2000B}`：payload 总长约 2014B ≤ 263168 帧上限 → `RequestMsg::encode()` 与 `FrameCodec::post_auth(1024).encode_frame()` 都成功；但对端 `RequestMsg::decode(payload,1024)` 会以 `TooLarge(bodyLen, max=1024)` 拒绝。protocol §6.1 要求 REQUEST `bodyLen 0..=maxRequestBodyBytes` 且 length ≤ max+262144（AUTH_OK 值）；发送侧若信任 messages.rs:865-867 的说明（“连接协商的较小 maxRequestBodyBytes 由 FrameCodec::post_auth 的编码校验…再次约束”）会发出对端必拒的帧。属发送侧严格性/文档缺口（low；解码侧 `RequestMsg::decode` 已正确强制）。 | 二选一或并用：① 增加带协商上限的编码入口，例如 `RequestMsg::encode_with_max_body(&self, max_request_body_bytes: u32) -> Result<Bytes, ProtoError>`（先校验 max 范围 1024..=1GiB，再校验 `body.len() <= max`，超限返回 `TooLarge{field:"body", length, max}` 或 `InvalidField`；并校验总 payload ≤ max+MAX_REQUEST_OVERHEAD），让 WP-05/06 发送侧调用它（保留 `encode()` 为硬上限/测试用或标注不校验协商值）；② 至少修正 messages.rs:865-867 文档为“encode 仅施加 1 GiB 硬上限；FrameCodec::post_auth 仅约束帧总长 ≤ max+256 KiB；发送方必须保证 body.len() ≤ maxRequestBodyBytes（或在发送前另行检查），接收端 RequestMsg::decode 强制 bodyLen ≤ max”。补测试：max=1024 时 body=1024 正常 roundtrip；body=1025 且总长仍 ≤ max+256KiB 时带 max 的 encode 必须拒绝/按文档明确的行为断言；`RequestMsg::decode` 已覆盖拒绝。重跑 test/fmt/clippy/doc。 |
| 观察（非 finding，交接提醒） | — | `src/frame.rs`（RESPONSE 帧上限）、`src/messages.rs:1338-1361`（`validate_response_body_chunk`） | `FrameLimits`/`FrameCodec` 对 RESPONSE 统一上限为 196608（首帧上限）；**后续 RESPONSE 帧的 1..=65536 限制不在 FrameCodec 帧头层**（帧层无法知道是否首帧），而由 `validate_response_body_chunk` 供流层调用（文档已明确）。请 WP-05 在收到同流第二个及之后 RESPONSE 时先调用 `validate_response_body_chunk`（空/超 65536 拒绝）再交付；TSE 验证时应确认 WP-05 集成测试覆盖“后续 RESPONSE 空帧/65537 字节被拒”。 | — |

## 5. 质量门禁核对（quality-gate v1.0；RQ/TQ/DQ）

- **RQ-01 fmt**：`fmt -p httpx-proto -- --check` exit 0。
- **RQ-02 clippy**：`clippy -p httpx-proto --all-targets -- -D warnings` exit 0、零 warning/零 error。
- **RQ-03 测试**：42 集成 + 1 doctest 全过；独立 golden 十六进制、边界/负例/截断/长度炸弹/枚举映射/多值保真/chunk validators 覆盖充分；测试代码有清晰分组与诊断消息、无 ignore/skip/TODO；F-01/F-02 修复需各补 1 个针对性测试。
- **RQ-04 unsafe/unwrap/expect/panic**：`#![forbid(unsafe_code)]`；生产源码零 unwrap/expect/panic!/todo!/unreachable!/dbg!/println!；仅 doctest 示例用 expect；测试中 expect/panic 为断言辅助（允许）。
- **RQ-05 错误处理**：`ProtoError` 14 变体类型化并带字段文档；所有 read/parse 边界检查错误；编码先校验后写；解码不按声明长度无界分配；`Io` 保留 source；无吞错；错误文本不含秘密（F-01 仅 Debug 路径）。
- **RQ-06 模块/公共 API 文档**：lib/frame/codec/messages/error 模块文档与公共类型/字段/函数 `///` 齐全，`missing_docs` + rustdoc -D warnings 通过；doctest 通过。
- **RQ-07 解释性注释**：先校验再分配、阶段/类型/flags/streamId、headers 上限、u16 bstr、golden 向量独立推导、REQUEST 硬上限、ErrorKind/AbortCode 映射等 why 注释充分。
- **RQ-08 命名/结构**：模块职责清晰（frame/codec/messages/error/lib），私有辅助 `validate_headers`/`validate_header_name`/`validate_header_value`/`validate_method`/`validate_status` 等抽取合理；无重复/过长函数或难读逻辑。
- **RQ-09 死代码/占位/未使用/调试**：无 TODO/FIXME/占位/调试输出/解释性 allow；无未使用项（clippy -D warnings 通过）。
- **RQ-10/11 类型不变量/并发**：FrameLimits 构造函数保证合法范围；`FrameHeader` 解析后字段已校验；无内部可变状态/线程/异步任务，纯函数；编码/解码确定性。
- **RQ-12 日志/秘密**：库无日志输出；错误不含秘密；F-01 要求对携带 token 的 `ClientHello` 手写 Debug 脱敏。
- **RQ-13 依赖边界/版本**：仅 bytes 1.12.2 + thiserror 2.0.21（含构建依赖），无 tokio/TLS/网络/reqwest/aws-lc；`[lints] workspace=true`；Cargo.lock 未手改。
- **RQ-14 文档同步**：模块/消息/错误文档与实现一致；F-02 要求修正 RequestMsg encode 的 max 说明（或新增带 max 的编码入口）。
- **RQ-15 范围卫生**：t10 交付仅 `crates/httpx-proto/**` 9 文件，无其他产品代码/脚本/docs/origin 改动；SE 未改实现。
- **TQ/DQ**：TQ-01…04 主体通过（独立断言/确定性/隔离/可诊断）；DQ 文档完整；F-01/F-02 修复后需重跑并附测试。

## 6. Gate 记录（WP-03 / t34）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-core，t10） | 已提供 | t10 报告列出 9 文件哈希、42 集成测试 + 1 doctest、fmt/clippy/doc/tree 结果；SE 独立复跑核对一致（9 文件哈希/大小、42+1 测试、fmt -p、clippy -D warnings、rustdoc -D warnings、tree 13 行无 tokio/TLS/网络） |
| SE 代码/架构/质量 review（t34，签 1） | **needs_revision（不通过）** | F-01 medium（ClientHello Debug 泄露 token，需手写 Debug 脱敏 + 测试）；F-02 low（RequestMsg::encode 不约束协商 maxRequestBodyBytes、文档声称的 FrameCodec 编码约束不成立，需带 max 的编码入口或修正文档 + 边界测试）；主体质量优秀（42+1 测试、黄金向量独立、frame/codec/messages/错误/枚举/依赖/文档/注释全部核对通过） |
| TSE 验证（签 2） | 未启动 | SE 未 pass；修复后 round 2 SE pass 再流转 TSE |
| PM 最终签署（签 3） | pending | 待 SE round 2 pass + TSE 验证 passed |
| Gate 结论 | **NOT PASSED（needs_revision）** | 修复后新建 `wp03-httpx-proto-r2.md`（round 2）复审（不覆盖本记录）；F-01/F-02 修复后重跑 test/fmt/clippy/doc 并附输出 |

*Review Record t34 · SE · 2026-12-21（WP-03 round 1，verdict=needs_revision）；本评审仅写入 `new/docs/reviews/`（本记录与 `review-log.md`），未修改 `crates/httpx-proto/**`、`Cargo.lock`、其他实现/测试或 `origin/`。*