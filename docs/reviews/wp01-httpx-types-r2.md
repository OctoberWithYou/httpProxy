# Review Record — t48 · WP-01 `httpx-types` SE 评审 · round 2（t47 修复轮）

| 项 | 内容 |
|---|---|
| 被评审任务 | `t47` repair-round-2（修复 `t8` WP-01，针对 t44 findings F-01/F-02；owner：backend-control，status=completed） |
| 评审任务 | `t48` review-round-2（kind=review，round 2；reviewer：SE，attempt `935191c3-fbc0-47af-83a3-26a61e0aeb2f`） |
| 评审日期 | 2026-12-21（Asia/Shanghai） |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（三签：owner 自检 → SE review → TSE 验证 → PM 最终签署）；合同：[`wbs-wave2.md`](../wbs-wave2.md) WP-01、[`config.md`](../config.md) §3/§4.2、[`api-contract.md`](../api-contract.md) §1.3/§2/§4.4/§4.5、[`architecture.md`](../architecture.md) §5.1/§5.2/§10.1、[`requirements.md`](../requirements.md) R-93/R-105/R-115 等 |
| 被评快照（9 文件，SHA-256 前 16 位 / 大小） | 相对 t8/t44 仅 2 文件变更：`src/config.rs` **109,536B `53832eb8e0843307…`**（01:04:55）、`tests/instance_config_contract.rs` **75,284B `0cd85a1b47a7e4b2…`**（01:04:55）；未变 7 文件：`Cargo.toml` 817B `a98dc75d5b47df0e…`、`src/lib.rs` 1,438B `78f0d880527cb390…`、`src/error.rs` 18,279B `2859c9d7e8e332dd…`、`src/net.rs` 19,201B `6c245ed5a4d23cd5…`、`src/target.rs` 11,188B `213867fea247c086…`、`src/time.rs` 5,684B `025931e884405420…`、`tests/server_config_contract.rs` 32,205B `00d39ad7ba42c177…`。SE 评审期间（01:15–01:20）无变化（收尾复核哈希一致） |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/`，未改 `crates/httpx-types/**`、`Cargo.lock` 或 `origin/` |

## 1. 结论

- **SE review（round 2）：`verdict = pass`。**
- t44 round 1 的 **F-01（medium）与 F-02（low）全部关闭**；无新增 blocker/high/medium/low finding；无回归；t44 已核对通过的 ServerConfig/Patch 15 字段默认/范围/TLS 成对/严格解析/400 vs 422/实例创建与 PATCH 冲突/running 结构/别名/ApiError 14 码/信封/IP 白名单/TargetSpec/RFC3339/文档/依赖/范围全部继续成立；WP-01 `httpx-types` 达到可进入 TSE 独立验证的质量标准。
- 修复核对：
  - **F-01 closed（5 个公开类型 Debug 脱敏）**：新增私有 `RedactedToken`（`config.rs:925-932`，Debug 固定输出 `"***"` 含引号，不读取/显示原值/前缀/长度）与 `RedactedOptionalToken(bool)`（`935-944`，仅持 bool：true→`Some("***")`、false→`None`，不持有内容/长度）。五个类型均从 derive 移除 `Debug` 并手写 `impl fmt::Debug`：
    1. `InstanceCreate`（derive `Clone, PartialEq, Eq, Serialize, Deserialize`；impl `1011-1041`）：全部 15 字段按声明顺序输出，`tunnel_token` 经 `RedactedOptionalToken(self.tunnel_token.is_some())`；
    2. `InstancePatch`（derive `Clone, Default, PartialEq, Eq, Serialize, Deserialize`；impl `1164-1198`）：全部 15 Option 字段，`tunnel_token` 同样 `Some("***")`/`None`；
    3. `InstanceConfig`（derive `Clone, PartialEq, Eq, Serialize, Deserialize`；impl `1272-1308`）：id+15 字段，`tunnel_token` 固定 `RedactedToken`；
    4. `InstanceView`（derive 保留序列化/相等；impl `1344-1353`）：输出 `config`（使用已脱敏的 InstanceConfig Debug）、`desired_state`、`status`；
    5. `TunnelRuntimeConfig`（derive `Clone, PartialEq, Eq`；impl `2054-2084`）：`tunnel_token` 固定 `RedactedToken`，其余字段正常。
    类型/字段文档更新（`957-959`、`983-984`、`InstancePatch/InstanceConfig/InstanceView/TunnelRuntimeConfig` 文档）注明 Debug 已脱敏、不含明文/前缀/长度、可安全用于 `{:?}`/`{:#?}`，真实 token 仍用于相等比较/序列化/校验。`serde` 序列化仍输出真实 token（管理 API 需要），仅 Debug 脱敏；`Clone/PartialEq/Eq` 语义不变。
  - **F-02 closed（ASCII 大小写不敏感唯一）**：`normalize_name_key`（`config.rs:2313-2318`）改为 `name.trim().to_ascii_lowercase()`，注释明确仅 ASCII `A–Z` 折叠、非 ASCII（如 `Ä`/`ä`）原字符比较；`InstanceCreate` 等名称字段文档（`963-964`）同步。
- SE 独立复测：`test -p httpx-types` **50 passed + 3 doctests passed**（较 t8 的 48 增加 2：`debug_output_redacts_tunnel_token_for_all_public_config_types`、`name_uniqueness_is_ascii_case_insensitive_only`）；`fmt --all -- --check` exit 0；`check -p httpx-types --all-targets` exit 0；`clippy -p httpx-types --all-targets -- -D warnings` exit 0；`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-types` exit 0；生产源码扫描仅 `#[cfg(test)]`/doctest 的 expect 断言辅助（生产逻辑零 unwrap/expect/panic/todo/unsafe/TODO/#[allow]）；依赖树未变（仅 workspace 依赖，无内部 crate/TLS/网络/reqwest/aws-lc）；origin 未改。
- 三签状态：**SE 签（pass，round 2）已具备**；TSE 独立验证（签 2）与 PM 最终签署（签 3）待进行，本评审不代签。

## 2. SE 独立复测证据（`D:\proxy\new`，Windows PowerShell 5.1，官方 `scripts\cargo.ps1` 子进程形式）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 合同 verify：测试 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-types` | **exit 0**；`unittests src\lib.rs`：20 → **20 passed**；`tests/instance_config_contract.rs`：17 → **17 passed**（原 15 + 新 2：`debug_output_redacts_tunnel_token_for_all_public_config_types ... ok`、`name_uniqueness_is_ascii_case_insensitive_only ... ok`）；`tests/server_config_contract.rs`：13 → **13 passed**；合计 **50 passed, 0 failed, 0 ignored**；Doc-tests `httpx_types`：3 → **3 passed**（error::ApiError/time 示例；本次运行耗时 37.92s，仅编译/环境慢，结果 ok）；无 warning/error |
| 格式化（全工作区） | `... scripts\cargo.ps1 fmt --all -- --check` | exit 0（无 diff） |
| 全目标检查 | `... scripts\cargo.ps1 check -p httpx-types --all-targets` | exit 0；无 warning/error |
| Clippy 严格 | `... scripts\cargo.ps1 clippy -p httpx-types --all-targets -- -D warnings` | exit 0，零 warning/零 error |
| Rustdoc 严格 | `RUSTDOCFLAGS='-D warnings'` + `... scripts\cargo.ps1 doc --no-deps -p httpx-types` | exit 0，无 warning（新增私有 Debug 辅助/手写 impl 文档无缺） |
| 生产源码扫描 | 全 src 模式扫描（排除 `#[cfg(test)]`/doctest 命中） | 仅测试/doctest 的 `.expect(...)` 断言辅助（error.rs 测试、target/time/net 内联测试）；生产逻辑零 TODO/FIXME/todo!/unimplemented!/unreachable!/dbg!/println!/eprintln!/unwrap/expect/panic!/unsafe/#[allow]；`#![forbid(unsafe_code)]` + `#![warn(missing_docs)]` 保持 |
| 手工实现核对 | 阅读 config.rs:915-1054,1160-1200,1268-1356,2050-2084,2308-2322 | 5 个类型的手写 Debug 字段完整（InstanceCreate 15、InstancePatch 15、InstanceConfig id+15、InstanceView 3、TunnelRuntimeConfig 9）；无遗漏 token 字段；`RedactedToken`/`RedactedOptionalToken` 仅固定字符串/布尔，不读取真实 token；serde/相等 derive 保留真实值语义 |
| 测试内容核对 | 阅读 tests/instance_config_contract.rs:1673-1930+ | `DEBUG_SECRET_TOKEN`（45 字符）/`DEBUG_OTHER_TOKEN`；`assert_debug_redacted` 对每个值执行 `{:?}` 与 `{:#?}`，断言不含完整 token、不含 8 字符前缀 `ZzQqVvWw`、含 `***`、非秘密字段仍在；覆盖五类型；InstanceCreate/Patch 的 Some→`Some("***")`、None→`None`（不含 `***`/`Some`）；不同 token Debug 输出相同（不泄露长度）；Clone/Eq 保留（不同 token 不相等）；`InstanceConfig`/`InstanceView` serde 仍含真实 token；不 panic。`name_uniqueness_is_ascii_case_insensitive_only`：`Ä`/`ä` 在 create 与 patch 冲突检查均不冲突、可并存；ASCII `API-A`/`  api-a  `/`Api-A` 仍冲突；改名/apply 正确。 |
| 快照一致性 | `Get-FileHash` 9 文件 | 仅 `src/config.rs`（109,536B/`53832eb8e0843307…`）与 `tests/instance_config_contract.rs`（75,284B/`0cd85a1b47a7e4b2…`）变更；其余 7 文件与 t8/t44 一致；评审期间未变（收尾复核） |
| `origin`/边界 | `git -C D:\proxy\origin status/diff/rev-parse` | status 空、diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 未改 crate/Cargo.lock |

## 3. t44 findings 关闭核对

| id | 原级别 | 本轮核对 | 状态 |
|---|---|---|---|
| F-01 | medium | `config.rs:925-944` 私有 `RedactedToken`/`RedactedOptionalToken`；`InstanceCreate`/`InstancePatch`/`InstanceConfig`/`InstanceView`/`TunnelRuntimeConfig` 均移除 derive Debug 并手写完整 Debug（见 §1/§2）；token 固定 `"***"`/`Some("***")`/`None`，不泄露内容/前缀/长度；Clone/PartialEq/Eq/Serialize/Deserialize 语义保持（真实 token 参与 Eq/序列化/校验）；文档更新。SE 实跑 `debug_output_redacts_tunnel_token_for_all_public_config_types ... ok`（`{:?}`/`{:#?}`/前缀/非秘密字段/None/不同 token 输出相同/Eq/真实序列化保留）；19→17+2=17 tests in instance file、总 50 passed。 | **closed** |
| F-02 | low | `config.rs:2313-2318` `normalize_name_key` = `name.trim().to_ascii_lowercase()`（仅 ASCII A–Z 折叠；Unicode 原样比较）；名称字段文档同步。SE 实跑 `name_uniqueness_is_ascii_case_insensitive_only ... ok`：`Ä`/`ä` 可并存（create/patch/apply），ASCII `API-A`/带空白/混合大小写仍冲突；原 ASCII 名称冲突用例全部保持通过。 | **closed** |

**新发现 findings：无（0 条）。**

## 4. 质量门禁复核（quality-gate v1.0）

- **RQ-01 fmt**：`fmt --all -- --check` exit 0。
- **RQ-02 clippy**：`clippy -p httpx-types --all-targets -- -D warnings` exit 0、零 warning/error。
- **RQ-03 测试**：50 集成/单元测试 + 3 doctests 全过；原 48 项全部保持通过无回归；新增 2 项针对 F-01/F-02 的回归测试（五类型 Debug 脱敏全矩阵 + 非 ASCII 名称唯一性）；无 ignore/skip/TODO；测试具体断言（明文/前缀/长度/None/Eq/序列化）独立可证伪。
- **RQ-04 unsafe/unwrap/expect/panic**：生产逻辑零 unwrap/expect/panic!/todo!/unimplemented!/dbg!/println!/unsafe/#[allow]；`#![forbid(unsafe_code)]`；测试/doctest 的 expect 为断言辅助（允许）。
- **RQ-05 错误处理**：`RedactedToken`/`RedactedOptionalToken` 的 Debug 实现仅固定字符串/布尔，不读 token 内容，不 panic；错误处理/API 错误模型本轮未改（t44 已核对通过）；无新错误路径。
- **RQ-06 模块/公共 API 文档**：五个类型的类型/字段文档均更新注明 Debug 脱敏、不含内容/前缀/长度、可安全用于 `{:?}`/`{:#?}`；`normalize_name_key` why 注释说明仅 ASCII 折叠、非 ASCII 原样比较；rustdoc -D warnings 通过。
- **RQ-07 解释性注释**：辅助结构注释说明“只固定输出/只存 bool 不持有内容/长度”；名称键注释解释 ASCII 规则与 Unicode 反例；why 充分。
- **RQ-08 命名/结构**：`RedactedToken`/`RedactedOptionalToken` 私有辅助小而清晰，五类型手写 Debug 字段顺序与结构体声明一致；无重复逻辑（可选/固定 token 各一辅助）；测试 helper `assert_debug_redacted` 复用合理。
- **RQ-09 无死代码/占位/调试**：新增辅助均被使用；无 TODO/FIXME/占位/调试输出/未解释 allow；未使用 `#[allow]`。
- **RQ-10/11 类型不变量/并发**：Debug 实现无副作用；`RedactedOptionalToken(bool)` 仅 `is_some()` 布尔；序列化/相等语义保持（真实 token 仍用于 Eq/Serialize/校验）；纯类型改动无并发/锁变化。
- **RQ-12 日志/秘密**：F-01 关闭——五类型 `{:?}`/`{:#?}` 不再泄露 tunnelToken 明文/前缀/长度；`RedactedOptionalToken` 不持有/读取 token；`InstanceView` 嵌套 config 经脱敏；真实 token 仅保留在 serde（管理 API 认证后返回）与内存值；测试断言不含 8 字符前缀。无新增日志/秘密输出。
- **RQ-13 依赖边界/版本**：Cargo.toml 未变（817B/`a98dc75d5b47…`）；生产树仍仅 workspace 依赖 serde/serde_json/chrono/uuid/ipnet/thiserror/http，无内部 crate/tokio/TLS/reqwest/aws-lc/网络；`[lints] workspace=true`；Cargo.lock 共享快照（含其他 WP）。
- **RQ-14 文档同步**：`docs/config.md`/API 契约与实现一致（t44 已核）；类型文档/注释与实现同步更新；无行为语义变更（除 Debug/名称唯一性修复）。
- **RQ-15 范围卫生**：t47 仅改 `src/config.rs` 与 `tests/instance_config_contract.rs` 2 文件；其余 7 文件未动；未改 Cargo.toml/Cargo.lock/其他 crate/docs/origin。
- **观察（非 finding、非阻断）**：① `InstanceConfig`/`InstanceView` serde 仍输出真实 token（管理 API 必需，属预期；not a Debug 泄露）；`InstanceCreate`/`InstancePatch` 序列化仅按原语义输出真实 token（客户端/管理请求序列化），Debug 已脱敏；② `RedactedOptionalToken` 显示 `Some("***")`/`None`（Debug 输出与 Rust 标准 Option Debug 形状兼容）；`RedactedToken` 固定 `"***"`；③ `normalize_name_key` 仅 ASCII 折叠；已有持久化名称（大小写不同）在服务端重名检查语义更贴契约；④ `Cargo.lock` 为共享快照（其他 WP 依赖变化）；⑤ 其他 crate（server/tunnel/proxy/client）后续若新增含 tunnelToken 的类型/日志，也应沿用 `RedactedToken` 或手写脱敏（WP-05/06/07/08 集成提示，不属本 WP 缺陷）。

## 5. Gate 记录（WP-01 / t48）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-control，t47） | 已提供 | t47 报告列出手写 Debug/RedactedToken/RedactedOptionalToken、五类型实现行号、文档、测试（2 新）、ASCII 名称键、命令输出；SE 独立复跑核对一致：50 tests + 3 doctests、fmt --all、check --all-targets、clippy -D warnings、rustdoc -D warnings、快照仅 2 文件变更、生产扫描、origin 未改 |
| SE 代码/架构/质量 review（t48，签 1） | **pass** | F-01 medium closed（五类型 Debug 脱敏，不含明文/前缀/长度，Eq/Serde 保持，`{:?}`/`{:#?}` 测试 + 非秘密字段/None/不同 token 输出相同/真实序列化断言）；F-02 low closed（`to_ascii_lowercase`，Ä/ä 可并存，ASCII 冲突保持）；无新 findings；无回归（原 48 + 新 2 = 50 passed + 3 doctests） |
| TSE 验证（签 2） | **待进行** | 建议 TSE 复核：9 文件哈希（config.rs 109,536B/`53832eb8e0843307…`、tests/instance_config_contract.rs 75,284B/`0cd85a1b47a7e4b2…`，其余 7 文件与 t8 一致）、`test -p httpx-types` 50 passed + 3 doctests、fmt --all/check --all-targets/clippy/doc、新 2 测试断言（五类型 Debug/非 ASCII 名称唯一性）、生产扫描仅测试 expect、依赖树未变、origin 未改 |
| PM 最终签署（签 3） | **pending** | 待 TSE 验证 passed 后核对三签材料并签署 `approved` |
| Gate 结论 | **SE review PASS；WP-01 三签未齐全（待 TSE passed + PM approved）** | 本评审不代签 TSE/PM；TSE 通过 + PM 签署后 WP-01 方为通过 |

*Review Record t48 · SE · 2026-12-21（WP-01 round 2，verdict=pass）；本评审仅写入 `new/docs/reviews/`（本记录与 `review-log.md`），未修改 `crates/httpx-types/**`、`Cargo.lock`、其他实现/测试或 `origin/`。*