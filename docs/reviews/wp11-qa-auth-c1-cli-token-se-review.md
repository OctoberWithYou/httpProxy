# WP-11 QA-AUTH-C1 `httpx-client --token` 连字符令牌修复（t144）— SE 独立评审（t145）

> 对 t144（backend-control2）修复 QA-AUTH-C1（`httpx-client --token <TOKEN>` 空格形式拒绝以 `-`/`--` 开头的合法 base64url 令牌）的 SE 独立评审（签 1）：核对范围/哈希、逐步审阅 argv 预扫描逻辑与边界、独立复跑 debug client 测试与检查、独立二进制探针；给出 pass/findings，供 PM 重建新最终 RC。

| 项目 | 内容 |
|---|---|
| 评审任务 | `t145`（SE 独立评审；attempt 1，评审人 `se2`） |
| 评审对象 | t144（backend-control2，attempt 1；QA-AUTH-C1 修复）：仅 3 文件——`crates/httpx-client/src/cli.rs` **39,294B / `85bec280154961e038c9874e32329d1d45401a8fcda4b1ea39fc71bfd05f7394`**（mtime 02:12:39）；新增 `crates/httpx-client/tests/cli_hyphen_token.rs` **5,872B / `d6f9ab54c78f43af5e1514bb1ec2240caeca0afe610bda89824764f935ff6bb2`**（02:11:28）；`README.md` **43,350B / `a29eb2ca34623e05157d33a10bb83ca09753689f21afc38477b9bf516bd568a0`**（02:11:16） |
| 基线 | git HEAD `ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56`（branch `rust-rewrite-admin`；"fix: close QA defects, rebuild final RC and record final verification"）；t144 改动为 HEAD 之上的未提交工作区改动；旧/新 RC release 仍 server `6578fa3a…`/client `1dd2ce4a…`（t144 只构建 debug） |
| 评审日期 | 2026-12-22（02:15–02:30 +08:00）；仅写 `docs/reviews/**`；未运行 build --release/smoke/verify/test --workspace；未启动真实 server（仅 debug client 对本机不可达端口 127.0.0.1:1 的短时启动探针与非法 host 解析探针，随即停止/退出，无监听端口、无残留进程） |
| **结论** | **`pass`（SE 签 1 通过；无 blocker/high/medium findings）**：根因修复正确、有界、文档化；仅替换 `parse_cli` 的 1 行并新增私有辅助函数/注释/测试（+429/−1，无其它生产代码改动）；真实复现令牌 `-Cfn9…`（43，单 `-` 开头）、`--` 开头 43 字符、单 `-` 21 字符均经空格形式逐字节保真接受；普通 token/`--token=<值>`/env/CLI 优先/空值/缺参/未知参数/退出码/usage/`resolve_token`/Debug 脱敏均未改变；AC-52.4（`--target`/`--schema`/`--host` → 未知参数退出码 4）未被绕过；不吞选项/不留 token 泄露。SE 独立复跑：`test -p httpx-client` **20 passed / 0 failed / 0 ignored**（lib 18 含 3 新单测 + main 0 + integration `cli_hyphen_token` 2 新 + doc 0）；check/fmt/clippy `-D warnings`/doc `-D warnings` 全 exit0、0 warning；21 项二进制探针与 1 项启动探针全部符合预期。残余观察 R-01/R-02/R-03（low/info，非阻断）。**同意 PM 据此重建新最终 RC**（server 不变、client 新哈希）并重做 TSE 冻结/最终验证与 QA 复测；SE 不代签 PM/最终验收。 |

---

## 1. 结论摘要

| 复核项 | 结论 |
|---|---|
| 范围：仅 `cli.rs`、新增 `tests/cli_hyphen_token.rs`、README（允许）；未改其它源码/测试/契约/Cargo/scripts/web/QA tests/release/origin | **通过**：`git status --short`（HEAD `ec28a24`）仅 `M README.md`、`M crates/httpx-client/src/cli.rs`、`?? crates/httpx-client/tests/`（唯一文件 `cli_hyphen_token.rs`），另有 `M tests/e2e/auth/test_logs.py`（QA 校准，非 t144，不属本评审）；`git diff --stat HEAD`：README +1、cli.rs **+429/−1**；三文件哈希与 t144 报告一致；契约/Cargo/lock/scripts/web/out/origin 未改；release 仍 `6578fa3a…`/`1dd2ce4a…`（未被 t144 重建；仅 debug client 变为 9,812,480B/02:12:48/`8bbb1618…`）。 |
| 根因与修法正确性（`normalize_token_arguments` / `space_form_token_value`） | **通过**：clap 默认把 `--token` 后以 `-` 开头的下一 argv 当选项；修复在 `parse_cli` 调用 clap 前仅把“选项位置 `--token` + 下一参数为令牌形状”折叠为 `--token=<值>`（逐字节保留）；单 `-` 开头要求 base64url 字符且长度 16..=128（= `MIN_TOKEN_BYTES..=MAX_TOKEN_BYTES`，与 `token_format_valid` 同区间；`-h`/`-V` 长度 2 不会被吞）；`--` 开头仅精确 43 字符 base64url（= 服务端 32 字节无填充令牌形状）；其它一律不改写，交 clap 按原语义退出 4。已覆盖的带值选项 5 个（与 `Cli` 字段逐项对应）使值槽中的 `--token` 不被重解释；`--` 之后、非 UTF-8 参数、`--token=<值>` 已带等号、多 `--token`、空值/缺参均保持原行为。无生产行为旁路；仅 `parse_cli` 一处生产改动（见 §3）。 |
| 测试独立复验 | **通过**：debug `test -p httpx-client --offline` exit0 3.5s → 结果行 18 passed（lib，含 3 新单测）+ 0（main）+ **2 passed**（tests/cli_hyphen_token.rs，2 新集成）+ 0（doc）→ **20 passed / 0 failed / 0 ignored**；check exit0 1.2s（0 warning/error）、fmt exit0 0.9s（无输出）、clippy `-p httpx-client --all-targets -- -D warnings` exit0 1.6s（0 warning/error）、`RUSTDOCFLAGS=-D warnings doc -p httpx-client --no-deps` exit0 1.1s（0 warning/error）。日志 `%TEMP%\se2-t145\logs\`。 |
| 独立二进制探针（debug client `8bbb1618…`/9,812,480B） | **通过**：P1–P4 空格形式真实复现令牌（43 单 `-` 开头）、`--` 开头 43、单 `-` 21、普通 token 配非法 host → 均 exit4 且为 host 校验错误（非 clap `unexpected argument`/`error:`），stdout 空、stderr 167B 不含 token；P5–P10 未知/已知选项（`--target`/`--schema`/`--host`/`--insecure`）不被吞并 exit4（AC-52.4 保持）；P11–P12 重复 `--token` 消息一致（"cannot be used multiple times"，exit4）；P13 env-only 连字符令牌正常过 clap 到 host 校验；P14–P16、P19–P20 空值/缺值/`--` 语义保持；P17 `--` 之后不折叠；P18 `--token=--Ab0…` equals 形式正常；`--help`/`--version` exit0；启动探针（127.0.0.1:1 不可达+真实复现令牌）3.2s 仍在退避重试、stdout 634B（启动/连接/退避日志，无 token）、stderr 0B、无残留进程。 |
| 安全/脱敏 | **通过**：`ClientSettings` 手写 `Debug` 仍以 `"***"` 输出 token（cli.rs L305–318，未改）；`from_cli`/`resolve_token` 错误文案不含 token（未改）；新增 clap 错误路径（未知参数、重复、缺值、`--` 后）经探针与集成测试均不回显 token；探针 stdout/stderr 均无 token。 |
| 新 findings | **无 blocker/high/medium**；low/info 残余观察 R-01（`--` 开头 43 字符 / 单 `-` 16..=128 base64url 的“看似选项”值会被当作令牌——接受合法连字符令牌所固有的文法歧义，已注释+README 文档化，不绕过 AC-52.4 所列短选项）、R-02（`VALUE_TAKING_OPTIONS` 为手工维护清单，当前与 `Cli` 字段完全一致；未来新增带值选项需同步）、R-03（`--token -h` 仍为 clap “a value is required” exit4，未变）。 |

---

## 2. 材料哈希与范围核对（SE 实测）

### 2.1 文件哈希（与 t144 报告一致）

| 文件 | 大小 | mtime | SHA-256 |
|---|---|---|---|
| `crates/httpx-client/src/cli.rs` | 39,294 B | 02:12:39 | `85bec280154961e038c9874e32329d1d45401a8fcda4b1ea39fc71bfd05f7394` |
| `crates/httpx-client/tests/cli_hyphen_token.rs`（新增） | 5,872 B | 02:11:28 | `d6f9ab54c78f43af5e1514bb1ec2240caeca0afe610bda89824764f935ff6bb2` |
| `README.md` | 43,350 B | 02:11:16 | `a29eb2ca34623e05157d33a10bb83ca09753689f21afc38477b9bf516bd568a0` |
| `target/release/httpx-server.exe`（未变） | 10,036,736 B | 01:05:31 | `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881` |
| `target/release/httpx-client.exe`（未变，待重建） | 5,802,496 B | 01:05:19 | `1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed` |
| `target/debug/httpx-client.exe`（t144 仅 debug 重建） | 9,812,480 B | 02:12:48 | `8bbb161863fe35b387d2ac35ac891e066312557292edc2df2c2f7f7279e657a3` |
| `docs/reviews/review-log.md`（评审前状态；非 t144 改动） | 744,164 B | 01:52:40 | `3c8a220d77c34e45f2187d68cdcbc5169a25559bce4ca901c5524bf0bc274271` |

### 2.2 Git/范围（在 `D:\proxy\new`，HEAD `ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56`）

`git status --short`（评审开始时）：
```
 M README.md
 M crates/httpx-client/src/cli.rs
 M tests/e2e/auth/test_logs.py
?? crates/httpx-client/tests/
```
- `?? crates/httpx-client/tests/` 下唯一文件为 `cli_hyphen_token.rs`（5,872B）。
- `git diff --stat HEAD`：`README.md | 1 +`、`crates/httpx-client/src/cli.rs | 430 +…`（**+429/−1**）、`tests/e2e/auth/test_logs.py | 50 ++++…`（**QA 校准、非 t144**，任务说明明确不属本评审；SE 未触碰/未评审其内容）。
- `origin`：`git status --short` 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（clean）。
- 未改：其它 crates（server/tunnel/proxy/proto/types/tls/metrics）、`Cargo.toml`/`Cargo.lock`、`scripts/**`、`web/**`、`tests/**` 其余（仅 QA 的 `test_logs.py`）、六件契约文档、release 二进制。t144 报告“docs 无改动”与 SE 核对一致（docs/reviews 的评审/勘误属 TSE/PM/SE 流程，不在 t144 diff 中）。

### 2.3 生产代码差异（cli.rs，+429/−1 的构成）

- **唯一生产逻辑替换**（L245–247）：原 `match Cli::try_parse_from(args) {` → 现 `let raw: Vec<OsString> = args.into_iter().map(Into::into).collect(); let normalized = normalize_token_arguments(raw); match Cli::try_parse_from(normalized) {`（1 行删除）。
- 新增（非测试）：模块文档说明（L6–11）；`SERVER_ISSUED_TOKEN_LEN = 43`（L44）；`VALUE_TAKING_OPTIONS = ["--server-host","--server-port","--tls-ca","--client-id","--log-level"]`（L47–53）；`is_base64url_char`（L55–57）；`space_form_token_value`（L59–83）；`normalize_token_arguments`（L85–134）。其余 `+` 行全部为 `#[cfg(test)] mod tests` 内新增 3 个单测（L672–999）。
- 未改：`Cli` 定义（L200–222）、`CliParseOutcome`、`parse_cli` 的错误/帮助映射分支（L249–261）、`usage_hint`、`resolve_token`（L272–…）、`ClientSettings` 及其手写 `Debug`（L305–318）、`from_cli`（L326–366）、`token_format_valid`（L372–374）、所有既有测试。

---

## 3. 根因与修法逐项复核

### 3.1 根因（与 t144 一致）

服务端签发 tunnelToken 为 32 随机字节的 base64url（无填充，43 字符），首字符可为 `-`（约 1/64；首两字符 `--` 约 1/4096）。clap 4 默认在 `--token`（空格形式）后把以 `-` 开头的下一参数视为选项：`-Cfn9…` 触发 `unexpected argument '-C'` 退出 4；`--token=<TOKEN>`（附加形式）与 env 不受影响。QA-AUTH 真实复现令牌 `-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA`（43 字符，base64url，单 `-` 开头）。

### 3.2 `space_form_token_value(value: &str) -> bool`（cli.rs L59–83）

```rust
let bytes = value.as_bytes();
if bytes.is_empty() || !bytes.iter().all(|&byte| is_base64url_char(byte)) { return false; }
if value.starts_with("--") { bytes.len() == SERVER_ISSUED_TOKEN_LEN }       // 43
else if value.starts_with('-') { (MIN_TOKEN_BYTES..=MAX_TOKEN_BYTES).contains(&bytes.len()) } // 16..=128
else { false }
```
- `is_base64url_char`（L55–57）：`byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'` —— 与 base64url 无填充字母表一致（不含 `+`/`/`/`=`）。
- 空串/非 base64url（含空格、`!`、`.`、`=` 等）→ false（不改写 → clap 原语义）。
- 单 `-` 开头：要求 16..=128 —— 与 `MIN_TOKEN_BYTES`/`MAX_TOKEN_BYTES`（L39/L41）及 `token_format_valid`（L372–374，`(MIN..=MAX).contains(&self.token.len())`）一致；`-h`/`-V`（2）及短标志不会被吞。
- `--` 开头：仅精确 43 字符 base64url —— 与服务端签发长度一致；`--target`(8)、`--schema`(8)、`--host`(6)、`--insecure`(10)、`--server-host`(13)、`--server-port`(13)、`--tls-ca`(8)、`--client-id`(11)、`--log-level`(11)、`--token`(7)、`--unknown-option`(16)、`--unknown-long-option-name`(26) 均不满足 → 保持为选项交 clap；`--Ab0_-…Z`(43) 满足 → 令牌。
- 普通值（不以 `-` 开头）返回 false → **不改写**，仍由 clap 常规空格形式解析（保持原行为/原错误路径）。

### 3.3 `normalize_token_arguments(raw: Vec<OsString>) -> Vec<OsString>`（cli.rs L85–134）

- `argv[0]` 为程序名，原样复制；`rest=raw[1..]`。
- 顺序扫描 `rest`：
  - `options_ended`（已见字面 `--`）后全部原样复制，不再识别 `--token`；
  - 字面 `--token`：取下一参数 `to_str()` 且满足 `space_form_token_value` → 合并为单个 `OsString::from("--token=")+value` 并 `index += 2`；否则原样保留 `--token`，`index += 1`（交 clap 报缺值/未知参数，exit4）；
  - 其它参数原样复制；若为 `VALUE_TAKING_OPTIONS` 中之一且后面还有参数 → 其后一参数作为值槽整体复制并 `index += 2`（避免把值槽里的 `--token` 误当选项）；否则 `index += 1`。
- 值保真：`value` 来自 `to_str()` 的 UTF-8 `&str`，`OsString::push(value)` 逐字节附加在 `--token=` 之后；不裁剪、不改写、不重编码。clap 对附加形式的 `=` 后内容按字面取值（即使以 `-`/`--` 开头）——探针 P1/P2/P18 证实。
- 非 UTF-8 参数：`to_str()` 为 `None` → 不匹配 `--`/`--token`/带值选项 → 原样复制（不 panic、不改语义）。
- `VALUE_TAKING_OPTIONS` 与 `Cli` 字段对照（cli.rs L200–222）：`--server-host`(HOST)、`--server-port`(PORT)、`--tls-ca`(PEM)、`--client-id`(ID)、`--log-level`(LEVEL) 为全部带值选项（`--token` 单独处理；`--insecure` 为布尔标志不在清单；`--help`/`--version` 由 clap 生成）。**清单完整**。
- 入口唯一性：`crates/httpx-client/src` 中 `try_parse_from` 仅 cli.rs L247（同一表达式内先经 `normalize_token_arguments`）；`main.rs` L18 调 `parse_cli(std::env::args_os())`；无其它 CLI 解析入口/旁路。

### 3.4 边界/语义矩阵（代码审阅 + SE 独立探针，探针见 §5）

| 场景 | 预期/合同 | 实测（代码/探针） |
|---|---|---|
| `--token -Cfn9…`（43，单 `-`）空格形式（不在首位/在首位/其它选项后） | 接受且值逐字节保真；token_format_valid | 接受；P1 host 校验 exit4（已过 clap）；单测/集成断言 `cli.token`==原值、`from_cli.token`==原值；`token_format_valid()` true |
| `--token --Ab0_-…Z`（43，`--` 开头 base64url） | 接受（服务端令牌形状） | 接受；P2 host 校验 exit4；单测/集成覆盖 |
| `--token -aB0_-…`（21，单 `-` 开头，16..=128 内） | 接受（CLIENT_HELLO 合法区间） | 接受；P3 host 校验 exit4；单测/集成覆盖 |
| 普通 token（如 `0123456789abcdef`） | 不改写、原行为 | P4 同 host 校验 exit4；单测 space/equals/env 均相等 |
| `--token=<值>`（含 `-Cfn…`、`--Ab0…`） | 预扫描不触碰（非精确 `--token`） | 单测断言 equals 形式相等；P18 `--token=--Ab0…` host 校验 exit4（clap 已接受值） |
| 仅环境变量 `HTTPPROXY_TUNNEL_TOKEN`（含连字符令牌） | 不受预扫描影响；`resolve_token` 回退 | P13 env-only 连字符令牌过 clap → host 校验 exit4；单测 `from_cli(cli, Some(token))` 相等 |
| CLI 优先于 env | 未改 | `resolve_token` 未改（L272+）；单测 `from_cli(cli_space, Some("envtoken0123456789"))` 断言 `settings.token == token`（"CLI token must win over env verbatim"） |
| Debug 脱敏 | `token: "***"` | 手写 `Debug` L305–318 未改；单测断言 Debug 含 `***`、不含 token；探针 stdout/stderr 无 token |
| `--token --target` / `--schema` / `--host`（AC-52.4） | 未知参数退出码 4，不吞成 token | P5/P6 `--target`、`--schema x`、`--host x` → exit4 `error: unexpected argument '--target'/'--schema'/'--host' found`；单测/集成覆盖（含 with value x） |
| `--target x --token=normal` / `--schema x` / `--host x`（AC-52.4 独立于 `--token`） | 未知参数 exit4 | P8–P10 exit4 `unexpected argument`，stdout 空；未被预扫描影响（预扫描只认 `--token`） |
| `--token --insecure`（已知标志）、`--token --server-host` 等 | 不吞，exit4 | P7 "a value is required for '--token <TOKEN>'" exit4；单测 12 个选项形值全 exit4 |
| `--token --token` | 不吞 | 单测覆盖（exit4）；逻辑：`--token` 非 43 字符 → 不折叠 |
| 非 43 字符 `--xxx`（如 `--abc123`、`--abc1234567890123456`、`--Cfn9_token-with-dash`） | 按长选项 exit4 | 单测覆盖；P5–P10 同类 |
| 重复 `--token` | exit4（保持 clap 语义） | P11 normal+hyphen 与 P12 normal+normal 同为 exit4 `the argument '--token <TOKEN>' cannot be used multiple times`（消息一致，仅 hyphens 被折叠后仍触发同一 duplicate 规则） |
| `--token` 末尾缺值 / `--token=` / `--token ""` | exit4、不回显 env/CLI token | P19/P20/P14 均 exit4；P14 为 `参数错误：--token 不能为空字符串`（from_cli 路径），P19/P20 为 clap 缺值；单测 `missing_or_empty_token_stays_usage_error_after_scan` 覆盖且断言 env 令牌不出现在文本 |
| `--token -h`、`-V` | 不吞为 token | P15 exit4 `a value is required for '--token <TOKEN>'`（`-h` 长 2 < 16 → 不折叠，clap 仍按缺值报错）；`--help`/`--version` exit0（SE 实测） |
| `--token --` | 不吞作值 | P16 exit4 `a value is required…`（`--` 长度 2 ≠ 43） |
| `-- --token -Cfn…`（`--` 之后） | 不折叠；交 clap 按位置参数报错 | P17 exit4 `unexpected argument '--token' found` |
| `--token` 作为已知带值选项的值槽（如 `--client-id --token …`） | 不被重解释为选项 | 代码 L125–131：带值选项后一参数整体作为值槽复制并跳过；与 t144 前 clap 语义一致（无新折叠） |
| `--token` 后的非 UTF-8 值 / 其它位置非 UTF-8 参数 | 不崩溃、不改写 | `to_str()` None → 不匹配 → 原样复制（代码）；与旧行为一致 |
| `--token=...` 已带等号 / 无 `--token` 的普通命令行 / `--help`/`--version` | 完全不变 | 预扫描不触碰；`--help`/`--version` exit0；既有 15 个 lib 测试全过 |
| 令牌逐字节保真（含 `_`/`-`/内嵌 `/`? 不存在） | 原样 | 单测对每种令牌比较 `cli.token` 与输入 `&str` 相等、`from_cli.token` 相等；折叠为 `"--token=" + value` 不改字节 |

### 3.5 安全性/脱敏

- `ClientSettings` 手写 `Debug`（L305–318）仍输出 `token: "***"`，本次未改；`from_cli` 错误消息不含 token；`resolve_token` 错误消息（`--token 不能为空字符串` 等）不含 token；clap 错误按参数名/未知参数名渲染，不渲染已解析的 token 值（P5/P6/P11 实测均无 token；集成测试断言 stderr 不含真实令牌）。
- 探针 P1–P20：`leaksTok/leaksTok2/leaksTok3` 全 False（stdout+stderr）。启动探针 stdout 634B、stderr 0B、无 token。
- 预扫描不读环境变量、不做 I/O、不改变日志；不引入新依赖（仅 `std::ffi::OsString`，既有 import）。

---

## 4. 新增测试复核

- **单测 3 个**（`cli.rs` `#[cfg(test)] mod tests`）：
  1. `leading_hyphen_tokens_are_accepted_verbatim_in_space_equals_and_env_forms`：对真实复现 `-Cfn9…`(43)、`--Ab0_-…Z`(43，`--` 开头)、`-aB0_-…`(21 单 `-`)、内嵌 `-`/`_` 的 33 字符、普通 `0123456789abcdef`，分别验证：空格形式（在其它选项之后、以及作为首个选项）、`--token=<值>`、仅 env → `cli.token`/`from_cli.token` 与输入逐字节相等、`token_format_valid()`、CLI 压过 env、`Debug` 含 `***` 不含 token、`--insecure`/`--client-id` 正常解析。**真实覆盖 C1 与等价形式/优先级/脱敏。**
  2. `hyphen_token_scan_never_swallows_option_like_values`：对 12 个选项形值（`--target`/`--schema`/`--host`/`--insecure`/`--server-host`/`--server-port`/`--tls-ca`/`--client-id`/`--log-level`/`--token`/`--unknown-option`/`--unknown-long-option-name`）→ exit4 且 stderr；`--target`/`--schema`/`--host` 带/不带 `x` → exit4；在普通/真实连字符/`--` 开头 43 令牌之后附加未知参数（`--target`/`--schema`/`--host`/`--target-host`）→ exit4、错误文本点名未知参数、**不含 token**；非 43 字符 `--xxx` 三种 → exit4。**覆盖不吞选项/AC-52.4/不回显。**
  3. `missing_or_empty_token_stays_usage_error_after_scan`：`--token=`、`--token ""`、末尾 `--token` → exit4（或 from_cli 报错含 `--token`/`令牌`），且文本不含 env 令牌。**覆盖缺值/空值不回退 env。**
- **集成测试 2 个**（新增 `tests/cli_hyphen_token.rs`，183 行；`env!("CARGO_BIN_EXE_httpx-client")` 真实 debug exe、仅本地解析不联网、`env_remove("HTTPPROXY_TUNNEL_TOKEN")`）：
  1. `binary_accepts_leading_hyphen_tokens_in_space_form_past_clap`：对真实复现 43、`--` 开头 43、单 `-` 21、普通 token，空格形式配非法 `--server-host "bad host!!"` → exit4、stderr 无 `unexpected argument`、无 `error:`、含 `--server-host`（证明已过 clap 进入 host 校验）、stdout/stderr 不含 token。
  2. `binary_keeps_usage_errors_for_option_like_token_values_and_unknown_arguments`：7 组 `--token`+选项形（`--target`、`--target x`、`--schema x`、`--host x`、`--insecure`、`--server-host`、缺值）→ exit4、stderr 含 `error:`、stdout 空；4 个未知参数在真实连字符令牌之后 → exit4、点名未知参数、不含 token。
- 测试与 t144 报告一致；SE 独立运行全部通过（§5）。

---

## 5. SE 独立复验（debug；未运行 release/smoke/verify/test --workspace；未启真实 server）

### 5.1 工具链（`%TEMP%\se2-t145\logs\`）

| 步骤 | 命令（workdir=`D:\proxy\new`） | exit | 耗时 | 结果 |
|---|---|---|---|---|
| client 测试 | `cargo test -p httpx-client --offline` | 0 | 3.5s | **20 passed / 0 failed / 0 ignored**：lib **18 passed**（含 3 个新单测 `leading_hyphen_tokens_are_accepted_verbatim_in_space_equals_and_env_forms`、`hyphen_token_scan_never_swallows_option_like_values`、`missing_or_empty_token_stays_usage_error_after_scan` 均 ok）；main 0；`tests/cli_hyphen_token.rs` **2 passed**（`binary_accepts_leading_hyphen_tokens_in_space_form_past_clap`、`binary_keeps_usage_errors_for_option_like_token_values_and_unknown_arguments`）；doc 0 |
| check | `cargo check -p httpx-client --all-targets --offline` | 0 | 1.2s | 0 warning / 0 error |
| fmt | `cargo fmt -p httpx-client -- --check` | 0 | 0.9s | 无输出 |
| clippy | `cargo clippy -p httpx-client --all-targets --offline -- -D warnings` | 0 | 1.6s | 0 warning / 0 error |
| doc | `RUSTDOCFLAGS='-D warnings' cargo doc -p httpx-client --no-deps --offline` | 0 | 1.1s | 0 warning / 0 error |

日志哈希（`%TEMP%\se2-t145\logs\`）：`test-client.log` 5,936B/`3dfac15e426d28c4aa979677…`；`check-client-all-targets.log` 856B/`1a141073ecc2e92f506ae1e8…`；`fmt-client.log` 0B/`e3b0c442…`；`clippy-client-all-targets.log` 856B/`67cb179842044e7b3a0f8b60…`；`doc-client-no-deps.log` 980B/`aaf58e06e3d53c112d095e78…`；`probe-client.log` 14,322B/`13ed210ebde4c50eb8c718fe…`；`summary.txt` 212B/`0da48ba2b27d8a1256ae1bc1…`；另存输入副本 `t144-cli.rs`、`t144-cli_hyphen_token.rs`、`t144-README.md`、启动探针输出 `start-probe.out`（634B）/`start-probe.err`（0B）。

### 5.2 二进制探针（debug `target/debug/httpx-client.exe`，9,812,480B / `8bbb1618…`；`probe-client.log`）

- **P1–P4 正向解析**：`--server-host "bad host!!" --server-port 443 --token <T> --insecure`，T=真实复现 `-Cfn9…` / `--Ab0_-…Z`(43) / `-aB0_-…`(21) / 普通 `0123456789abcdef` → 全部 **exit=4**、stdout 空、stderr 167B 为 `参数错误：非法 --server-host: … invalid dns name` + usage（**非** `unexpected argument`/`error:`；已过 clap 到 host 校验）、stderr 不含任何令牌。
- **P5/P6 `--token --target`（及带 `x`）** → exit4、`error: unexpected argument '--target' found`（AC-52.4 保持；不吞）；**P7 `--token --insecure`** → exit4、`error: a value is required for '--token <TOKEN>' but none was supplied`（不吞已知标志）。
- **P8–P10 AC-52.4（独立于 `--token` 连字符）**：`--target x … --token 0123456789abcdef`、`--schema x …`、`--host x …` → 各 exit4、`unexpected argument '--target'/'--schema'/'--host' found`、stdout 空。
- **P11/P12 重复 `--token`**：normal+hyphen 与 normal+normal 同 → exit4、`the argument '--token <TOKEN>' cannot be used multiple times`（消息一致；不因折叠改变语义）。
- **P13 仅 env**：`HTTPPROXY_TUNNEL_TOKEN=-Cfn9…`（无 `--token`）+ 非法 host → exit4、host 校验错误（env 分支未受预扫描影响）。
- **P14 `--token=`** → exit4 `参数错误：--token 不能为空字符串`（from_cli 路径，无 token/env 泄漏）；**P19 末尾缺值 / P20 `--token ""`** → exit4 clap `a value is required…`；**P15 `--token -h`** → exit4（`-h` 长度 2 不折叠；clap 缺值；未吞成 help）；**P16 `--token --`** → exit4 缺值；**P17 `-- --token -Cfn…`** → exit4 `unexpected argument '--token' found`（`--` 后不折叠）；**P18 `--token=--Ab0…`** → host 校验 exit4（equals 形式连字符令牌可用）。
- **启动探针**：`--server-host 127.0.0.1 --server-port 1 --token -Cfn9… --insecure --client-id se-probe`（仅本机 127.0.0.1:1，无服务监听）→ 3.2s 时进程仍存活（退避重试中，符合不可达端口预期），stdout 634B 含启动/连接/退避日志、**stderr 0B**、无 token；随后 `Stop-Process` 终止；`Get-Process httpx-client` 0 残留；未绑定任何端口/未启动 server。
- **`--help`/`--version`** → exit0；版本 `httpx-client 0.1.0`。

**独立复验结论：全部通过；t144 声称的 20 passed、check/fmt/clippy/doc 全过均复现。**

---

## 6. 残余观察与新 findings

**新 findings：无 blocker / high / medium。**

- **R-01（low/info，固有文法歧义，已文档化，非阻断）**：预扫描把 `--token` 后的“令牌形状”值视为令牌：单 `-` 开头且 base64url 长度 16..=128（如 21 字符）或 `--` 开头恰 43 字符 base64url。若用户在 `--token` 后紧跟一个**恰好满足该形状**的未知选项/标志（例如一个 43 字符全 base64url 的 `--xxx…` 长选项，或长度 ≥16 的单横线“伪短选项”），它会被当作令牌值而不是 `exit4` 未知参数——这是“允许以 `-`/`--` 开头的真实令牌”不可避免的取舍；README 新增行与 `space_form_token_value` 注释已明确说明（`--` 开头仅 43 字符服务端令牌形状识别为值；其它 `--xxx` 仍按选项 exit4；单横线 `-h`/`-V` 过短不被吞）。AC-52.4 所列 `--target`/`--schema`/`--host`（及常见未知参数）长度均不满足 → 实测仍 exit4（P5–P10、单测/集成）。无安全边界影响（CLI 参数由本机用户控制；被接受时仍走 `from_cli`/`token_format_valid`，不产生日志明文）。可接受。
- **R-02（info，维护性）**：`VALUE_TAKING_OPTIONS`（L47–53）是手工清单；当前与 `Cli` 的 5 个带值字段（`--server-host`/`--server-port`/`--tls-ca`/`--client-id`/`--log-level`）**完全一致**（`--insecure` 为布尔、`--token` 单独处理），无缺漏。未来若新增带值选项而未同步该清单，`--newopt --token -X…` 之类组合的预扫描可能与 clap 值槽语义不一致（不会影响常规用法）。建议后续可在测试中用 `Cli::command().get_arguments()` 做一次“带值选项清单完整性”断言，防漂移。非阻断。
- **R-03（info，既有 clap 语义）**：`--token -h` 仍报 `a value is required for '--token <TOKEN>'` exit4（非显示 help）——t144 未改此路径（`-h` 长度 2 不折叠）；与 t144 前 clap 行为一致，可接受。`--token ""` 由 clap 报缺值 exit4（而非 from_cli 的“不能为空字符串”），同为 exit4 且不回显 env 令牌（单测兼容两种路径）。
- **R-04（scope 说明）**：工作区 `tests/e2e/auth/test_logs.py` 的修改（+50 行左右）为 QA 校准，非 t144 改动，不属本评审；SE 未评审/未触碰。`docs/reviews/review-log.md` 在 t140 之后有 TSE 的追加/勘误（评审前 744,164B/`3c8a220d…`），同样非 t144。
- **R-05（info，后续流程）**：t144 仅重建 debug（`target/debug/httpx-client.exe` = `8bbb1618…`/9,812,480B/02:12:48）；release 仍为旧最终 RC（server `6578fa3a…`/client `1dd2ce4a…`）。**需 PM 据此重建新最终 RC（server 应为同一哈希、client 新哈希），由 TSE 重新冻结/最终验证、QA 复测**；新 RC 形成前不得以当前 release 作为已含 C1 修复的冻结对象。

---

## 7. 结论

**SE 独立评审结论（t145）：`pass`（SE 签 1 通过；无 blocker/high/medium findings；R-01–R-03 low/info 非阻断）。**

- t144 范围合规：仅 `crates/httpx-client/src/cli.rs`（39,294B/`85bec280…`；+429/−1，唯一生产逻辑改动为 `parse_cli` 增加 `normalize_token_arguments` 预扫描并传给 clap）、新增 `crates/httpx-client/tests/cli_hyphen_token.rs`（5,872B/`d6f9ab54…`）、`README.md`（43,350B/`a29eb2ca…`，客户端用法 +1 行）；HEAD `ec28a24` 之上未提交；未改其它源码/测试/契约/Cargo/scripts/web/out/release/origin（仅 QA `test_logs.py` 的非 t144 校准改动在工作区）。
- 修法正确且有界：`space_form_token_value`（base64url 字符集；单 `-` 16..=128 与 `MIN/MAX_TOKEN_BYTES`/`token_format_valid` 一致；`--` 仅精确 43 字符服务端令牌形状；其它不改写）＋ `normalize_token_arguments`（选项位置精确 `--token` 且下一参数为令牌形状 → `--token=<值>` 逐字节保真；`--` 之后/非 UTF-8/`--token=<值>` 不触碰；已知带值选项的值槽不重解释；`VALUE_TAKING_OPTIONS` 与 `Cli` 字段一致）。不吞未知/已知选项、不绕过 AC-52.4、不改变退出码 4/usage/空值/缺参/env 回退/CLI 优先/`resolve_token`/Debug 脱敏；无 token 泄漏（代码+探针+测试三方印证）。
- SE 独立复验（debug）：`test -p httpx-client` **20 passed**（lib 18 + integration 2 + main/doc 0；含 3 新单测 + 2 新集成）、check/fmt/clippy/doc 全 exit0、0 warning；21 项二进制探针 + 1 项启动探针（不可达端口短时重试，无残留）全部符合预期；未运行 build --release/smoke/verify/test --workspace，未启动真实 server。
- **同意 PM 重建新最终 RC**（server `6578fa3a…` 不变、client 新哈希），随后由 TSE 重新冻结/最终验证（签 2）并恢复 QA 全量复测（含 QA-AUTH-C1 真机复测）；SE 不代签 PM/最终验收。本记录仅新增于 `docs/reviews/`，`review-log.md` 仅追加。