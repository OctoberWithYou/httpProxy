# Review Record — t30 · WP-02 `httpx-tls` SE 评审 · round 2（t29 修复轮）

| 项 | 内容 |
|---|---|
| 被评审任务 | `t29` repair-round-2（修复 `t9` WP-02；owner：backend-core，status=completed） |
| 评审任务 | `t30` review-round-2（kind=review，round 2；reviewer：SE，attempt `601af7b6-8bc6-4fb0-b541-922507e4a028`） |
| 评审日期 | 2026-12-21（Asia/Shanghai） |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（三签：owner 自检 → SE review → TSE 验证 → PM 最终签署；RQ/TQ/DQ）；WP-02 合同见 [`wbs-wave2.md`](../wbs-wave2.md) WP-02、[`config.md`](../config.md) §8、[`architecture.md`](../architecture.md) §4/§5.4/§5.5 |
| 被评快照 | `crates/httpx-tls/Cargo.toml` 1,447B `4fde267abe8eff2c…`；`src/lib.rs` 6,051B `e8379fb1b6c08dc9…`；`src/error.rs` 9,087B `2260ac41d7271236…`；`src/server.rs` 19,226B `3299a47e88eac470…`；`src/client.rs` 12,230B `1d64321a350817b5…`（未变）；`tests/tls_helpers.rs` 61,073B `6e5f4edd13426f1c…`（19 tests）；`README.md` 24,852B `d23e80a6943a9167…`（仅 TLS 证书小节更新）；`Cargo.lock` 36,039B / 157 包 / SHA-256 `02ca1b59cf892ca8…`（cargo 自动更新，time 0.3.55；含其他并行 WP 的依赖变化） |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；评审只写入 `new/docs/reviews/`，未修改 `crates/httpx-tls/**`、`Cargo.lock`、根 `Cargo.toml` 或 `origin/` |

## 1. 结论

- **SE review（round 2）：`verdict = pass`。**
- t27 round 1 的 **F-01（medium）、F-02（low）、F-03（low）全部关闭**，无新增 blocker/high/medium/low finding，无回归；WP-02 `httpx-tls` 达到可进入 TSE 独立验证的质量标准。
- 修复核对要点：
  - **F-01 closed**：`generate_and_store_self_signed` 显式设置 `params.not_before = now - 5min`、`params.not_after = now + 3650 days`（`time::OffsetDateTime::now_utc()`；常量 `SELF_SIGNED_VALIDITY_DAYS=3650`、`SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES=5`；仅新生成时计算，复用不重算）；新增 `self_signed_certificate_validity_is_3650_days`（测试总数 18→19）+ `assert_self_signed_validity` 用 x509-parser 独立解析 `notBefore/notAfter`，断言时间窗口、3650 天跨度、5 分钟回拨、复用字节/有效期不变，不写死日期、无 rcgen 默认值可通过；SE 独立复跑 19 tests + 1 doctest 全过。
  - **F-02 closed**：`README.md` TLS 证书小节（3 个子条目）已记录固定 **ECDSA P-256**（rcgen ring；私钥 PKCS#8 PEM；Unix 0600 / Windows dataDir ACL）、SAN `DNS:localhost`/`IP:127.0.0.1`/`IP:::1`、有效期 **3650 天**（notBefore=生成时 UTC 回拨 5 分钟；notAfter=生成时 UTC+3650 天）、生成/复用/残缺/损坏或不配对的恢复提示与共用材料范围；与 config.md §8 及实现一致；README 哈希/大小与 t29 报告一致。
  - **F-03 closed**：新增 `TlsError::InvalidSelfSigned { cert_path, key_path, reason }`（Display 含“自签 TLS 材料无效或不匹配…请确认这两个文件的来源，或同时删除这两个文件后重试以重新生成自签材料（不会自动覆盖已有文件）”；文档齐全）；`load_or_generate_self_signed` 的 `(Some,Some)` 已存在分支用 `map_err` 包装原始错误（配置 PEM 的 `validate_server_tls_pair` 映射不变）；`damaged_self_signed_material_is_never_overwritten` 四种损坏/不配对情形均断言 `InvalidSelfSigned` 指引（含两路径、原始原因、“同时删除”“重新生成”）、`assert_secret_free` 与文件未改写。
- 三签状态：**SE 签（pass）已具备**；TSE 独立验证（签 2）与 PM 最终签署（签 3）待进行，本评审不代签。

## 2. SE 独立复测证据（`D:\proxy\new`，Windows PowerShell 5.1，官方 `scripts\cargo.ps1` 子进程形式）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 测试（WP-02 合同 verify） | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-tls` | **exit 0**；`Running tests\tls_helpers.rs`：**running 19 tests … 19 passed; 0 failed; 0 ignored**（0.21s）——含新增 `self_signed_certificate_validity_is_3650_days ... ok`，其余 18 项原测试全部保持通过；Doc-tests `httpx_tls`：**1 passed**（lib.rs 示例 compile） |
| 格式化（crate 范围） | `... scripts\cargo.ps1 fmt -p httpx-tls -- --check` | exit 0（无 diff） |
| Clippy 严格 | `... scripts\cargo.ps1 clippy -p httpx-tls --all-targets -- -D warnings` | exit 0，零 warning/零 error |
| Rustdoc 严格 | `RUSTDOCFLAGS='-D warnings'` + `... scripts\cargo.ps1 doc --no-deps -p httpx-tls` | exit 0，无 warning（新增 InvalidSelfSigned 变体/字段与 server 文档齐全） |
| 依赖树（禁用项/新依赖） | `... scripts\cargo.ps1 tree -p httpx-tls --prefix none` | 116 行；`aws-lc` **0**、`reqwest` **0**；含 `rcgen v0.14.12`、`ring v0.17.14`、`rustls v0.23.49`、`tokio-rustls v0.26.6`、`rustls-native-certs v0.8.5`、`rustls-pemfile v2.2.0`、`thiserror v2.0.21`、**`time v0.3.55`**；`x509-parser v0.18.1` 仅 dev。`time` 为 SE t27 预批准、README 允许的 crate 专用依赖，仅用于证书有效期；根 Cargo.toml 未改 |
| 工作区锁文件 | `Cargo.lock` 大小/name 计数/SHA-256 | 36,039B / 157 个 `name =` / `02ca1b59cf892ca8…`（与 t29 报告一致）；`time = 0.3.55` 注册表 checksum 存在；cargo 自动更新，未手改 |
| 快照一致性 | `Get-FileHash` 7 个相关文件 + Cargo.lock | `Cargo.toml` `4fde267abe8e…`、`lib.rs` `e8379fb1b6c0…`、`error.rs` `2260ac41d727…`、`server.rs` `3299a47e88ea…`、`client.rs` `1d64321a3508…`（未变）、`tests/tls_helpers.rs` `6e5f4edd1342…`、`README.md` `d23e80a6943a…` 均与 t29 报告一致 |
| F-01 代码核对 | 阅读 `src/server.rs:1-185, 262-331`、`src/lib.rs`、`tests/tls_helpers.rs:326-432, 495-533, 605-690` | 常量/`now_utc`/`not_before`/`not_after` 按上述实现；仅在 `generate_and_store_self_signed`（None,None 新生成分支）设置；复用路径不改写；`assert_self_signed_validity` 断言见 §3；测试不写死日期、容许 120s 调度/采集余量与 2s 回拨容差，合理 |
| F-02 文档核对 | `README.md` TLS 小节 + 哈希 | 三子条目覆盖算法/格式/权限/SAN/3650 天/回拨/生成复用恢复/共用材料；其余 README 未改（哈希与 t29 报告一致） |
| F-03 代码/测试核对 | `src/error.rs:103-119`、`src/server.rs:140-151`、`tests/tls_helpers.rs:395-432, 605-690` | 新变体文档/Display 完整；只在自签 `(Some,Some)` 已存在分支包装（配置 PEM 不包装）；测试四情形断言引导文本 + 原始原因 + 两路径 + secret-free + 文件字节不变 |
| `origin`/边界 | `git -C D:\proxy\origin status/diff/rev-parse` | status 空、diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 未改 crate/Cargo.lock/README |

## 3. Findings 关闭核对（t27 → t30）

| id | 原级别 | 本轮核对 | 状态 |
|---|---|---|---|
| F-01 | medium | `server.rs:296-301`：`let now = time::OffsetDateTime::now_utc(); params.not_before = now - time::Duration::minutes(SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES); params.not_after = now + time::Duration::days(SELF_SIGNED_VALIDITY_DAYS);`（常量 51-53：3650 天 / 5 分钟；why 注释说明 rcgen 默认 1975..4096 必须覆盖、仅新生成计算、复用不重算）。`tests/tls_helpers.rs:495-533` 新增 `self_signed_certificate_validity_is_3650_days`：采集生成前后 UTC 时间，`assert_self_signed_validity`（332-393）用 x509-parser 解析 `validity().not_before/not_after`，断言：① notBefore ≤ 采集后+5min；② notBefore 约等于生成时刻−5min（容差 120s+2s；1975 默认值必失败）；③ notAfter > 采集后 且 ≈ 生成时刻+3650 天（±120s；4096 默认值必失败）；④ 跨度≈3650 天（±1 天）；⑤ 回拨 5min±2s、生成时刻位于采集窗口±120s；第二次调用断言 `generated_self_signed=false`、cert/key 字节与 PEM 不变（有效期不变）。SE 复跑 `19 passed; 0 failed`（原 18 项 + 新增 1 项）+ doctest 1 passed；fmt/clippy/doc exit 0。README 与 lib/server 文档同步说明算法/有效期/回拨。 | **closed** |
| F-02 | low | `README.md`（24,852B / `d23e80a6943a…`）TLS 小节现含 3 个子条目：配置来源与只读校验；自签**固定 ECDSA P-256**（rcgen ring 后端、私钥 PKCS#8 PEM、Unix 0600/Windows dataDir ACL）、SAN `DNS:localhost`/`IP:127.0.0.1`/`IP:::1`、有效期 **3650 天**（notBefore=生成时 UTC 回拨 5 分钟、notAfter=生成时 UTC+3650 天）；仅两文件都不存在才生成/已存在复用不重写不刷新有效期/仅其一报错不补写/损坏或不配对报错并提示同时删除两文件后重试重新生成、不覆盖不重建；三面共用材料 ring/TLS1.3/1.2/无客户端证书。与 config.md §8 与实现一致；其余 README 未改动（哈希与 t29 报告一致）。 | **closed** |
| F-03 | low | `error.rs:103-119` 新增 `InvalidSelfSigned { cert_path, key_path, reason }`，Display 为“自签 TLS 材料无效或不匹配（证书 {cert_path}，私钥 {key_path}）: {reason}；请确认这两个文件的来源，或同时删除这两个文件后重试以重新生成自签材料（不会自动覆盖已有文件）”；文档注明仅“未配置 PEM、两自签文件都存在但校验失败”返回，配置 PEM 错误不包装以保持 `validate_server_tls_pair` 字段映射。`server.rs:140-151` 用 `map_err` 包装原始错误（原始 reason 来自已脱敏错误）；`load_or_generate_self_signed` 其余路径（残缺 `PartialSelfSigned`、生成、配置 PEM、validate_server_tls_pair）行为未变。`tests/tls_helpers.rs:395-432` `assert_self_signed_recovery_guidance` 断言变体、两路径、非空原始原因、Display 含“自签 TLS 材料无效或不匹配”“同时删除”“重新生成”、`assert_secret_free`；`damaged_self_signed_material_is_never_overwritten`（605-690）四种损坏/不配对情形均调用该断言并验证原始原因关键词（不包含任何 PEM 证书 / 不匹配 / 不是有效的 PEM）与文件字节未改写。SE 复跑通过。 | **closed** |

**新发现 findings：无（0 条）。**

## 4. 质量门禁复核（quality-gate v1.0）

- **RQ-01 fmt**：`fmt -p httpx-tls -- --check` exit 0。
- **RQ-02 clippy**：`clippy -p httpx-tls --all-targets -- -D warnings` exit 0、零 warning/零 error。
- **RQ-03 测试**：19 集成测试 + 1 doctest 全过；原 18 项无回归；新增有效期测试独立解析 X.509、断言时间窗口/跨度/回拨/复用不重写，容忍调度/时钟偏差、不写死日期（稳健非 flaky）；F-03 测试四情形覆盖；测试无 ignore/skip/TODO。
- **RQ-04 unsafe/unwrap/expect/panic**：`#![forbid(unsafe_code)]` 保持；新增代码无 unwrap/expect/panic!/todo!/dbg!/println!；测试中 expect 为断言辅助（允许）。
- **RQ-05 错误处理**：`TlsError::InvalidSelfSigned` 类型化并完整文档；reason 仅保留已脱敏原始错误文本，不泄露 PEM/私钥；配置 PEM 路径、残缺/生成/写入/回滚/读取等既有错误处理未变；无吞错。
- **RQ-06 模块/公共 API 文档**：server.rs 模块/函数文档、lib.rs crate 文档、error.rs 模块/变体/字段文档均更新说明 3650 天、5 分钟回拨、ECDSA P-256、InvalidSelfSigned 语义；`#![warn(missing_docs)]` + `rustdoc -D warnings` exit 0；doctest 通过（行号引用更新后仍通过）。
- **RQ-07 解释性注释**：有效期显式覆盖原因（rcgen 默认 1975..4096、config.md §8 要求 3650 天、回拨容忍时钟偏差、仅新生成计算复用不重算）、InvalidSelfSigned 包装原因（保留原始原因、仅自签、配置 PEM 不包装）均有 why 注释；命名清晰（`SELF_SIGNED_VALIDITY_DAYS`、`SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES`、`InvalidSelfSigned`、`assert_self_signed_validity`、`assert_self_signed_recovery_guidance`）。
- **RQ-08 命名/结构**：常量替代魔法数、`assert_self_signed_validity`/`assert_self_signed_recovery_guidance` 抽取合理、测试分组清晰；无重复/难读逻辑。
- **RQ-09 无死代码/占位/未使用/调试**：新增代码均被使用；无 TODO/FIXME/占位/调试输出/未解释 allow。
- **RQ-10/11**：时间仅在生成时取系统 UTC；复用不重算；错误包装只增上下文不改不变量；无并发/异步回归（测试仍 duplex 内存握手）。
- **RQ-12 日志/秘密**：`InvalidSelfSigned.reason` 来自已有脱敏错误（仅路径/原因），测试 `assert_secret_free` 通过；私钥 PEM 不出现在错误或公开结构；自签测试目录仍 TempDir RAII 清理。
- **RQ-13 依赖边界/版本**：新增 `time = "0.3"`（crate 专用、直接声明；Cargo.toml 注释说明 rcgen 0.14 不 re-export time、SE t27/t29 预批准、仅用于有效期、WP-11 可按需迁入 workspace）；`Cargo.lock` 由 cargo 更新（36,039B/157 包/`02ca1b59…`，time 0.3.55），未手改；`aws-lc`/`reqwest` 仍 0；生产树无 tokio/TLS 新增（tokio 仅 dev 且原有）；`x509-parser` 仅 dev；`[lints] workspace=true`；根 `Cargo.toml` 未改。**符合 README 允许 crate 专用依赖直接声明并说明理由的规则与 SE 预批准。**
- **RQ-14 文档同步**：README TLS 小节、server/lib/error 文档、测试注释、t29 报告与实现一致；均说明 `notBefore=生成时−5min`、`notAfter=生成时+3650 天`。
- **RQ-15 范围卫生**：t29 变更 `crates/httpx-tls/{Cargo.toml,src/{lib,error,server}.rs,tests/tls_helpers.rs}`、根 `README.md` TLS 小节与 cargo 自动更新 `Cargo.lock`；`client.rs` 未变；无其他产品/测试/脚本/origin 改动。
- **观察（非 finding、不阻断）**：① `server.rs` 模块文档 L12-15 仍有一句“PEM 损坏 → 解析错误，证书与私钥不配对 → InvalidMaterial…两个自签文件都已存在但校验失败时统一包装为 InvalidSelfSigned”，前句列举原始错误类、后句说明包装，严格说略有措辞重复/先后歧义；语义由后句与 `load_or_generate_self_signed` 明确，可选顺手润色，不影响通过。② 共享 `Cargo.lock` 含其他并行 WP 的依赖变化；t29 报告声明 36,039B/157 包/`02ca1b59…` 与 SE 本轮实测一致，TSE 验证请以届时快照核对。③ `time` 作为 crate 专用依赖已由 SE 预批准；WP-11 收口时可选择迁入根 `[workspace.dependencies]`（不强制，README 已注明）。

## 5. Gate 记录（WP-02 / t30）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-core，t29） | 已提供 | t29 报告列出 F-01/F-02/F-03 修复点、文件哈希、4 条命令结果；SE 独立复跑核对一致：19 tests+1 doctest、fmt -p、clippy -D warnings、rustdoc -D warnings、tree（aws-lc/reqwest 0、time 0.3.55 在树）、Cargo.lock 36,039B/157 包/`02ca1b59…` |
| SE 代码/架构/质量 review（t30，签 1） | **pass** | F-01 medium closed（3650 天有效期 + x509-paser validity 测试 + 文档）；F-02 low closed（README 记录 ECDSA P-256/3650 天/恢复策略）；F-03 low closed（InvalidSelfSigned 恢复指引 + 测试）；无新 findings；无回归 |
| TSE 验证（签 2） | **待进行** | 建议 TSE 复核：7 文件+Cargo.lock 哈希与 t29 报告一致、`test -p httpx-tls` 19+1 通过、fmt/clippy/doc、tree（aws-lc/reqwest 0、time 仅有效期用途）、`self_signed_certificate_validity_is_3650_days` 断言与 `damaged_self_signed_material_is_never_overwritten` 指引断言、README TLS 小节、origin 未改；签署结论写入 t30/TSE 验证记录 |
| PM 最终签署（签 3） | **pending** | 待 TSE 验证 passed 后核对三签材料并签署 `approved` |
| Gate 结论 | **SE review PASS；WP-02 三签未齐全（待 TSE passed + PM approved）** | 本评审不代签 TSE/PM；TSE 通过 + PM 签署后 WP-02 方为通过 |

*Review Record t30 · SE · 2026-12-21（WP-02 round 2，verdict=pass）；本评审仅写入 `new/docs/reviews/`（本记录与 `review-log.md`），未修改 `crates/httpx-tls/**`、`Cargo.lock`、根 `README.md`/`Cargo.toml` 或 `origin/`。*