# Milestone Record — M0 · WP-00 工程脚手架与公共 crate 桩（t15 修复后的冻结快照）

| 项 | 内容 |
|---|---|
| 里程碑 | **M0** — WP-00：Cargo workspace 脚手架、工具链包装脚本（`scripts/cargo.ps1`、`scripts/verify.ps1`）、统一依赖目录、9 个公共 crate 的 WP-00 桩、README 骨架 |
| 记录日期 | 2026-12-20 |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（三签：owner 自检 → SE review `pass` → TSE 验证 `passed` → PM 最终签署 `approved`；**缺一签 M0 不算达成**） |
| 关联任务 | `t4` WP-00（owner：backend-control）→ `t6` SE round 1 `needs_revision`（F-01 high / F-02 medium / F-03 low，见 [`t6-wp00-r1.md`](t6-wp00-r1.md)）→ `t15` repair-round-2 → `t16` SE round 2 **`verdict=pass`**（[`t16-wp00-r2.md`](t16-wp00-r2.md)）→ **`t21` TSE 独立验证（本记录；attempt 2，attempt_id `c80f3508-a31b-4c6c-a0ce-38dda5100b6e`）** → PM 最终签署（签 3）**`approved`**（2026-12-20 23:42 +08:00） |
| 被验证快照（SE 裁定方案 1） | `new/` 内 M0 **27 个文件**逐文件 SHA-256 与字节数清单：[`evidence/t21-m0/snapshot-sha256.txt`](evidence/t21-m0/snapshot-sha256.txt)（清单 SHA-256 `d07efdfe7a318927ad12b172ec256fb3b41a92c0ecce715d813dc91a41371501`，27 条）。重点：`Cargo.lock` 576 B / `3013b98a035bfc4d3885de18787e40ac811947f79f729a123d8b6fdc5defc3f2`（9 个 workspace 包）；`crates/httpx-tls/Cargo.toml` 785 B / `f8baab558c8a59aff781b5ca92d8335ca9a4191062f52a74858102caa667408b`；`crates/httpx-tls/src/lib.rs` 349 B / `2289a1afc34bcf34148e30f9acd476f5bbec584b20cf87f7c1bc15d588df67af`；`crates/httpx-tls/src/error.rs` 不存在；`crates/` 共 20 个文件（9 `Cargo.toml` + 9 `lib.rs` + 2 `main.rs`）、`scripts/` 仅 `cargo.ps1`（4287 B）与 `verify.ps1`（7106 B） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 为空、`git diff --stat` 为空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`；TSE 未修改 `origin`、实现、脚本、`crates/`、`Cargo.lock` 或 `web/` |
| 验证证据目录 | [`evidence/t21-m0/attempt2/`](evidence/t21-m0/attempt2/)：`results.txt`、`prehash.txt`、`posthash-final.txt`、各命令 `*.stdout.log`/`*.stderr.log`、`07-metadata-summary.txt`、`parsers-fixed.txt`；attempt 1 中间态留痕（已作废）见 [`evidence/t21-m0/INTERIM-NOTE.md`](evidence/t21-m0/INTERIM-NOTE.md) |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-20 | [`t16-wp00-r2.md`](t16-wp00-r2.md)：t6 F-01/F-02/F-03 全部 closed，无新 findings；RQ/SC/DQ 适用项通过 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-20 | 本记录 §3：冻结快照 27/27 验证前后一致；官方 verify/fmt/clippy/test/build --locked/metadata、失败 101、fallback 0/127、in-process 回归全部通过 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-20 23:42（+08:00） | PM 核对 owner 自检、SE t16 pass、TSE t21 passed 与最终快照；独立只读复核 M0 27/27 哈希一致（`ok=27 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding |
| 里程碑结论 | — | **PASSED（三签齐全，M0 正式达成）** | 2026-12-20 23:42（+08:00） | SE pass + TSE passed + PM approved；观察项 O-1/O-2 按记录承接至后续 WP，不阻断 M0 |

## 1. Owner 自检（t15，前置材料）

- 自检任务：`t15` repair-round-2（owner：backend-control，status=completed）；修复对象为 `t6` 对 `t4`（WP-00）的 F-01/F-02/F-03。
- 修复内容（来自 t15 输出，SE t16 已独立复跑核对一致）：
  - **F-01** `scripts/cargo.ps1`：保留 `Set-StrictMode -Version Latest` 与脚本级 EAP=Stop；固定工具链分支与 fallback 分支的原生 cargo 调用均置于局部 `$ErrorActionPreference='Continue'` 的 try/finally（恢复原值），`$cargoExitCode=$LASTEXITCODE` 在 finally 后原样 `exit`；脚本纯 ASCII。
  - **F-02** `scripts/verify.ps1`：每个 cargo 调用局部 Continue + try/finally，非 0 原码退出；新增步骤 3（in-process 合并 stderr 回归 2 条）与步骤 4（子 PowerShell 会话 in-process `verify.ps1`，`HTTPX_VERIFY_SKIP_REGRESSION=1` 防递归并校验 `[verify] OK`）。
  - **F-03** 根 `Cargo.toml`：新增 `[workspace.dependencies]` 38 项（rustls/tokio-rustls/rcgen 仅 ring，无 aws-lc-rs/reqwest；tracing-subscriber 用 `env-filter`/`fmt`/`registry`）；按 SE 裁定 A + backend-core 同意加带 why 注释的临时 `[workspace.lints.cargo] unused_workspace_dependencies = "allow"`（WP-11 收口）；9 个成员 `Cargo.toml` 仅追加注释 + `[lints] workspace = true`；README 234 行更新（统一依赖表/继承规则/WP-11 收口项/工具链说明/回归结果）。
  - 变更文件 13 个（均在 `new/`）；`Cargo.lock` 未修改；`origin` 未改。
- TSE 交叉核对（静态）：当前 27 文件与基线清单逐字节一致；`Cargo.lock` SHA-256 与 t16 记录一致且为 9 个 `name =` 条目（无外部包/checksum/source 行）；9/9 成员 `Cargo.toml` 含 `[lints] workspace = true` 及 why 注释、`[dependencies]` 为空；根 `[workspace.dependencies]` 38 个有效条目；README 234 行、依赖表 38 行；架构 §3.2 `tracing-subscriber` 已注明 `reload` 模块由 `registry` 特性提供、无独立 `reload` feature；`crates/*/src/**` 仍为 WP-00 最小桩（无 `TODO`/`FIXME`/`todo!(`/`unimplemented!(`/`dbg!(`/`println!(`）。
- 独立只读复核：`backend-control`（t20 消息）在 2026-12-20 23:31:15–23:31:16 以只读方式对照同一 manifest 复核 **27/27 一致、bad=0、extras=0、missing=0**（`Cargo.lock` 576 B / `3013b98a…`；`httpx-tls/Cargo.toml` 785 B / `f8baab55…`；`httpx-tls/src/lib.rs` 349 B / `2289a1af…`；`error.rs` 不存在；lock version=4、`[[package]]`=9、dependencies/source/checksum 行均 0），复核前后 changed=0；`origin` status 空、HEAD 不变。该复核仅事实核对、不代签。

## 2. SE 代码/架构/质量 review（签 1）

- **记录**：[`t16-wp00-r2.md`](t16-wp00-r2.md)（round 2，2026-12-20）—— **`verdict = pass`**；SE 独立复跑 t15 修复后快照的官方命令与手工回归，结果与 t15 自检一致；F-01/F-02/F-03 全部 closed；**无新 findings**；质量门禁 RQ-01…RQ-15、SC-01…SC-05、DQ-01…DQ-03 适用项通过；可进入 WP-01/02/03/04 并行开发（架构闸门：是）。
- **SE 签仅为签 1**：t16 记录明确声明不代替 TSE/PM 签署，M0 仍须 TSE `passed` + PM `approved`；TSE 本记录 §3 为第二签。
- **快照漂移事件与处置（审计留痕）**：TSE 第 1 次尝试（attempt 1，`23a26480…`）在 23:18:23 采集同一 27 文件基线后，验证期间（23:19:13–23:25:30）后置 WP-02 WIP（t9）修改了 `crates/httpx-tls/Cargo.toml`、`Cargo.lock` 并新增 `crates/httpx-tls/src/error.rs`；TSE 立即暂停、未签 passed，记录于 [`INTERIM-NOTE.md`](evidence/t21-m0/INTERIM-NOTE.md)；PM/SE 裁定该中间态无效，backend-core 备份并回退 WIP，backend-control 独立复核 27/27 一致，PM 发出“快照就绪 / GO”并以 attempt 2 重派 t21。**attempt 1 的全部命令结果（含中间态的 5 条/4 条 unused-dependency 警告）一律作废，不计入本结论**；attempt 2 在冻结快照上从零重新执行，验证前后 27/27 与基线一致（见 §3.2）。

## 3. TSE 独立验证（签 2）

### 3.1 结论

**TSE 验证结论：`passed`（签 2）。** 在 SE 裁定方案 1 绑定的冻结快照（27 文件，manifest SHA-256 `d07efdfe…371501`）上，TSE 于 2026-12-20 23:32:20–23:38:50（+08:00）独立执行全部官方验证、回归与静态核对，**全部通过、零阻断 finding**；验证前后 27/27 文件哈希与字节数一致、无新增/缺失 M0 文件、`origin` 未改。M0 仍须 PM 最终签署（签 3）后方算达成；本记录不代签 SE/PM，也不代表任何产品需求（R-xx）通过（WP-00 为脚手架/桩阶段）。

### 3.2 快照绑定与前后哈希核对（强制前置/后置）

| 阶段 | 时间（+08:00） | manifest SHA-256 | 核对结果 | 证据 |
|---|---|---|---|---|
| **验证前 pre** | 23:32:20 | `d07efdfe7a318927ad12b172ec256fb3b41a92c0ecce715d813dc91a41371501`（27 条） | **27/27 一致，bad=0，missing=0**；`crates/` 20 文件、`scripts/` = [`cargo.ps1`, `verify.ps1`]、`httpx-tls/src` 仅 `lib.rs`、`error.rs` 不存在；`Cargo.lock` 576 B / `3013b98a…defc3f2`、9 个 `name =` 条目；`httpx-tls/Cargo.toml` 785 B / `f8baab55…`；`httpx-tls/src/lib.rs` 349 B / `2289a1af…` | `attempt2/prehash.txt` |
| **验证后 post-final** | 23:38:50 | 同上（manifest 本身未变） | **27/27 一致，bad=0，missing=0**；`crates/` 仍 20 文件、`scripts/` 仍 2 文件、`error.rs` 仍不存在、`httpx-tls/src` 仍仅 `lib.rs`；`Cargo.lock` 仍 576 B / `3013b98a…`（9 包） | `attempt2/posthash-final.txt`、`posthash.txt` |

- 哈希清单采集于 2026-12-20 23:18:23（27 文件：根 `Cargo.toml`/`Cargo.lock`/`README.md`/`rust-toolchain.toml`/`.gitignore`、`scripts/cargo.ps1`、`scripts/verify.ps1`、9 个成员 `Cargo.toml`、11 个 `crates/*/src/*.rs`）；回退后 `Cargo.lock` 与 `httpx-tls/Cargo.toml` 的 mtime 为 23:30:02 / 23:29:50，但字节内容与该基线完全一致。
- 验证期间 TSE 未编辑任何 M0 27 文件/实现/脚本；`cargo` 命令只写入构建产物 `target/`（按合同“必要时清理构建产物 target 不算实现变更”，TSE 未清理、未触碰源码）。
- `origin`：验证后 `git -C D:\proxy\origin status --porcelain` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`attempt2/origin-after.txt`）。

### 3.3 验证环境

| 项 | 值 |
|---|---|
| 主机/OS | Microsoft Windows NT 10.0.26200.0 |
| Shell | Windows PowerShell 5.1（`5.1.26100.10248`）；官方命令以 `powershell.exe -NoProfile -ExecutionPolicy Bypass -File ...` 子进程执行 |
| Rust 工具链（经 `scripts/cargo.ps1`，真实工具链根 `D:\user\application\.cargo` / `.rustup`） | `cargo 1.100.1 (3acc79c0c 2026-11-05)`；`rustc 1.100.1 (20ddd0171 2026-11-25)`；`clippy 0.1.100 (20ddd01716 2026-11-25)`；`rustfmt 1.11.0-stable (20ddd01716 2026-11-25)` |
| 工作目录 | `D:\proxy\new`（`new/` 非 git 仓库；快照身份以 manifest + 哈希为准） |
| 证据 | `docs/reviews/evidence/t21-m0/attempt2/00-*.txt`、`results.txt` |

### 3.4 官方与回归命令实际结果（均在冻结快照上独立执行）

| 序 | 命令（`D:\proxy\new` 下） | 退出码 | 实测关键输出 | 证据文件（`attempt2/`） |
|---|---|---|---|---|
| 01 | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 --version` | **0** | `cargo 1.100.1 (3acc79c0c 2026-11-05)` | `01-version.stdout.log` |
| 02 | `... -File scripts\cargo.ps1 check --workspace` | **0** | stderr 仅 `Finished dev profile [unoptimized + debuginfo] target(s) in 1.19s`；`warning:` 开头行 **0**、`error:` 开头行 **0**；unused-dependency / missing-lints 警告 **0** | `02-check-workspace.stderr.log` |
| 03 | `... -File scripts\cargo.ps1 fmt --all -- --check` | **0** | stdout/stderr 均为空（无 diff） | `03-fmt-check.*.log` |
| 04 | `... -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings` | **0** | stderr 仅 `Finished dev profile [unoptimized + debuginfo] target(s) in 2.46s`；`warning:` **0**、`error:` **0**（含 manifest warning 0） | `04-clippy.stderr.log` |
| 05 | `... -File scripts\cargo.ps1 test --workspace` | **0** | **20** 个 `test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out` 块（11 个 unit-test 可执行目标 + 9 个 Doc-tests；桩阶段 0 tests 符合预期）；非零/失败块 **0**；stderr warning 0 / error 0 | `05-test-workspace.stdout.log` / `.stderr.log` |
| 06 | `... -File scripts\cargo.ps1 build --release --locked` | **0** | `Finished release profile [optimized] target(s) in 0.72s`；`--locked` 通过，`Cargo.lock` 验证后未变（576 B / `3013b98a…`） | `06-build-release-locked.stderr.log` |
| 07 | `... -File scripts\cargo.ps1 metadata --no-deps --format-version 1 --locked` | **0** | **9** 个 package、**9** 个 workspace_members；9/9 `dependencies=[]`；target：`httpx-client`、`httpx-server` = `[lib, bin]`，其余 7 个 = `[lib]`；全部 version `0.1.0` | `07-metadata.stdout.log`、`07-metadata-summary.txt` |
| 08 | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1`（官方；含步骤 3/4 in-process 回归） | **0** | 步骤 1 `cargo check --workspace`、步骤 2 `cargo test --workspace` 通过；步骤 3：`cargo.ps1 --version 2>&1 \| Select-Object -Last 1 -> exit 0`、tail `cargo 1.100.1 (3acc79c0c 2026-11-05)`；`cargo.ps1 check --workspace 2>&1 \| Select-Object -Last 2 -> exit 0`、tail `Finished dev profile ... in 0.03s`；步骤 4：`child in-process verify -> exit 0`、tail 含 `[verify] OK: all 2 baseline checks passed.`；末行 **`[verify] OK: all 2 baseline checks + 3 in-process merged-stderr regressions passed.`** | `08-verify.stdout.log` / `.stderr.log` |
| 08b | 递归保护：`HTTPX_VERIFY_SKIP_REGRESSION=1` + `... -File scripts\verify.ps1` | **0** | 仅运行 check + test，末行 **`[verify] OK: all 2 baseline checks passed.`** | `08b-verify-skip-regression.*.log` |
| 13 | **失败退出码（官方 -File）**：`... -File scripts\cargo.ps1 check -p nonexistent-crate-xyz` | **101** | stderr：`error: package ID specification \`nonexistent-crate-xyz\` did not match any packages`；cargo 原始退出码 101 原样透传（未变成 1/0） | `13-official-failure.stderr.log` |
| 14 | **fallback 分支（有 cargo）**：`cargo.ps1` 临时副本把 `$toolchainRoot` 指向不存在目录；PATH 含 `D:\user\application\.cargo\bin` 且 `CARGO_HOME/RUSTUP_HOME` 有效；`powershell -File <tmp>\cargo-fallback.ps1 --version` | **0** | stderr：`[cargo.ps1] NOTICE: fixed toolchain not found ('C:\__httpx_t21_missing_toolchain__\.cargo\bin\cargo.exe' / '...\.rustup'); falling back to 'D:\user\application\.cargo\bin\cargo.exe' from PATH.`；stdout：`cargo 1.100.1 (3acc79c0c 2026-11-05)` | `14-fallback-with-cargo.*.log` |
| 15 | **fallback 分支（无 cargo）**：同一临时副本；PATH 仅 `System32;Windows`（无 cargo） | **127** | stderr 两行：`[cargo.ps1] Fixed toolchain not found (...) and no 'cargo' executable is on PATH.` + `[cargo.ps1] Install the Rust stable toolchain (>= 1.100) or make cargo available on PATH, then retry.`；stdout 空 | `15-fallback-no-cargo.*.log` |

临时 fallback 副本仅位于系统 `%TEMP%\httpx-t21-fallback-*`，测试后已删除（`fallback_temp_removed=True`），不触及 `new/` 或 `origin/`。

**手工 in-process `2>&1` 合并 stderr 回归（在独立 Windows PowerShell 5.1 子会话中执行，对应 t16 §6 建议项）**

| 序 | 命令（子会话内） | 结果 | 证据（`attempt2/`） |
|---|---|---|---|
| 09 | `& .\scripts\cargo.ps1 --version 2>&1 \| Select-Object -Last 1` | stdout：`cargo 1.100.1 (3acc79c0c 2026-11-05)`、`LASTEXITCODE=0`；stderr 空；无 NativeCommandError | `09-inprocess-version.*.log` |
| 10 | `& .\scripts\cargo.ps1 check --workspace 2>&1 \| Select-Object -Last 2` | `$LASTEXITCODE=0`，**不中止、不抛终止错误**；在该“直接把管道结果写到宿主输出、且进程 stdout/stderr 被重定向”的非交互场景中，PS 5.1 仍把原生 stderr 记录以 `NativeCommandError` 文本形式显示在 stderr（未进入 stdout tail）——见观察项 O-1；改用赋值捕获（`$t = @(& .\scripts\cargo.ps1 check --workspace 2>&1 \| Select-Object -Last 2)`，verify.ps1 步骤 3 的写法）时 stdout 得到 `Finished dev profile ... in 0.03s`、stderr 空、无 NativeCommandError（`diag-L_relative_to_array.ps1.*.log`、`diag-H_verify_like.ps1.*.log`、`diag-I_abs_continue.ps1.*.log`） | `10-inprocess-check.*.log`、`diag-*.log` |
| 11 | `& .\scripts\verify.ps1 2>&1 \| Select-Object -Last 3`（子会话内 in-process 运行；自身再启动子会话验证，防递归） | 完整跑完；stdout 含 `[verify] OK: all 2 baseline checks + 3 in-process merged-stderr regressions passed.`、`LASTEXITCODE=0`；stderr 空；无 NativeCommandError | `11-inprocess-verify.*.log` |
| 12 | `& .\scripts\cargo.ps1 check -p nonexistent-crate-xyz 2>&1 \| Select-Object -Last 2`（in-process 失败） | stdout 末尾 `LASTEXITCODE=101`；cargo 错误文本 `error: package ID specification \`nonexistent-crate-xyz\` did not match any packages` 出现在 stderr（非终止，未中止后续语句）；未出现 “CommandNotFoundException” 或退出码丢失 | `12-inprocess-failure.*.log` |

### 3.5 静态/元数据核对（与 t16 记录及 WBS/quality-gate 对照）

- **27 文件清单**与 t16 被评快照类型一致（根 `Cargo.toml`/`Cargo.lock`/`README.md`/`rust-toolchain.toml`/`.gitignore`、`scripts/cargo.ps1`、`scripts/verify.ps1`、9 成员 `Cargo.toml`、11 个 `src/*.rs` 桩）；`crates/` 共 20 文件、`scripts/` 2 文件、`httpx-tls/src` 仅 `lib.rs`（`error.rs` 不存在），无额外/缺失 M0 文件（`prehash.txt`、`posthash-final.txt`）。
- **Cargo.lock**：576 B、SHA-256 `3013b98a035bfc4d3885de18787e40ac811947f79f729a123d8b6fdc5defc3f2`、9 个 `name =` 条目（httpx-client/metrics/proto/proxy/server/testkit/tls/tunnel/types），与 t16 记录值一致；`cargo metadata --no-deps --locked` 显示 9 个 workspace package、全部 `dependencies=[]`、目标类型正确（`attempt2/07-metadata-summary.txt`）。
- **9 成员 lint 继承**：9/9 `crates/*/Cargo.toml` 含 `[lints] workspace = true` 与注释 `# 继承根 [workspace.lints]（WP-00/t15 脚手架；见根 Cargo.toml）`；`[dependencies]` 均为空（无依赖条目）。
- **根 `Cargo.toml`**：`[workspace.dependencies]` 38 个有效条目；`rustls`/`tokio-rustls`/`rcgen` 仅 `ring`（+ tls12）无 `aws-lc-rs`；`reqwest`/`aws-lc-rs` 仅出现在“禁用”说明注释中，不是依赖条目；`tracing-subscriber` = `env-filter`/`fmt`/`registry`；临时 `[workspace.lints.cargo] unused_workspace_dependencies = "allow"` 带 why 注释（WP-11 收口）。
- **README / 架构 §3.2**：README 234 行、依赖表 38 行（`| \`name\` |` 行计数 38）；`docs/architecture.md` §3.2 已注明 `tracing_subscriber::reload` 模块由 `registry` 特性提供、无独立 `reload` feature；两处一致。
- **脚本**：`scripts/cargo.ps1` 4287 B、`scripts/verify.ps1` 7106 B，均为纯 ASCII；头部 Synopsis/Description/Example 与 why 注释在静态阅读中核对存在（t15/t16 已审阅；TSE 独立实测其行为见 §3.4）。
- **静态卫生**：`crates/**/*.rs`、`scripts/*.ps1`、根/成员 `Cargo.toml` 扫描 `TODO`、`FIXME`、`todo!(`、`unimplemented!(`、`dbg!(`、`println!(` → **0 命中**（`crates/*/src/**` 为 doc-comment-only 最小桩）。
- **范围/所有权**：TSE 本轮仅写 `docs/reviews/milestone-M0.md` 与 `docs/reviews/evidence/t21-m0/**`；未修改实现/脚本/crates/`Cargo.lock`/`web`/`origin`；`origin` status/diff 空、HEAD 未变。
- **t15/t16 记录与自检一致性**：t15 自检声明、t16 SE 复测结果与本轮独立实测在两处关键差异上已核对：① attempt 1 中间态的 WP-02 WIP 修改已回退，不在最终快照；② `verify.ps1` 官方执行与 in-process verify 的 `[verify] OK` 输出与本轮一致；③ 手工直接管道 `& .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2` 在本轮非交互重定向会话中 stderr 出现非终止 NativeCommandError 显示（退出码仍 0、LASTEXITCODE=0、不中止），与 t16 文字“无 NativeCommandError”表述存在细节出入——记录为观察项 O-1，不改变 F-01 的“不把成功构建误判为失败/不中止/退出码保留”关闭结论（详见 §3.6）。

### 3.6 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。M0（WP-00 桩）验证通过。
- **O-1（观察项，非阻断，PS 5.1 呈现细节）**：手工直接管道 `& .\scripts\cargo.ps1 check --workspace 2>&1 | Select-Object -Last 2` 在“进程 stdout/stderr 被重定向的非交互宿主”中：退出码 0、`$LASTEXITCODE=0`、脚本不中止，但 PowerShell 5.1 会把 cargo 的 `Finished dev profile ...` stderr 记录以 `NativeCommandError` 文本显示在 stderr（未进入 stdout tail）；把同一管道结果先赋值到变量再输出（`$t = @(& ... 2>&1 | Select-Object -Last 2)`，即 `verify.ps1` 步骤 3 的写法）时，stdout 得到 `Finished dev profile ...`、stderr 为空、无 NativeCommandError。证据：`attempt2/10-inprocess-check.*.log`、`12-inprocess-failure.*.log`、`diag-{D,E,F,J,K,L,H,I}_*.{stdout,stderr}.log`。影响评估：F-01 原始缺陷（EAP=Stop 下成功构建被 NativeCommandError 终止、自动化误判失败）已修复——退出码与 `$LASTEXITCODE` 正确、官方 `verify.ps1` 与 in-process `verify.ps1` 全部通过；残留仅为非交互重定向宿主直接管道输出到宿主时 stderr 诊断文本的外观问题。建议（不阻断 M0，供后续 WP/README 收口）：README/示例优先展示 `verify.ps1` 或“赋值捕获/`Out-String` 捕获”的写法；后续 WP 若触碰 `scripts/cargo.ps1`，可评估在原生调用外层用 `2>&1 | ForEach-Object { "$_" }` 捕获后再输出以避免宿主错误记录呈现（需 SE 评审并重新走门禁）。
- **O-2（承接 t16 的非阻断观察，不属 M0 阻断）**：README“后续章节（占位）”中构建命令仍写 `npm ci → typecheck → build`，WP-11 补全时应按 quality-gate 加入 `npm run lint`；WP-11 必须完成 README 已列的收口项（移除临时 `unused_workspace_dependencies` allow、清理未被继承的依赖条目、记录压缩最终选型）。
- **O-3（流程留痕）**：attempt 1 中间态（WP-02 WIP）结果作废、不计入本记录结论；最终快照 27/27 与基线一致，已由 backend-control 独立只读复核（t20 消息，23:31:15–16）与本次 TSE pre/post 两次哈希核对双重确认。

### 3.7 证据索引（均为相对 `new/docs/reviews/evidence/t21-m0/`）

- `snapshot-sha256.txt`（27 文件基线清单，SHA-256 `d07efdfe…371501`，采集 23:18:23）；`snapshot-metadata.txt`（基线时静态元数据）；`INTERIM-NOTE.md`（attempt 1 漂移事件与作废说明）。
- `attempt2/prehash.txt`（23:32:20，27/27）；`attempt2/posthash-final.txt`（23:38:50，27/27）；`attempt2/posthash.txt`（前一次 23:38:24 结果，一致）；`attempt2/results.txt`（全部官方/回归命令退出码汇总）；`attempt2/origin-after.txt`。
- `attempt2/01-version.*`、`02-check-workspace.*`、`03-fmt-check.*`、`04-clippy.*`、`05-test-workspace.*`、`06-build-release-locked.*`、`07-metadata.*`、`08-verify.*`、`08b-verify-skip-regression.*`、`09-inprocess-version.*`、`10-inprocess-check.*`、`11-inprocess-verify.*`、`12-inprocess-failure.*`、`13-official-failure.*`、`14-fallback-with-cargo.*`、`15-fallback-no-cargo.*`；`attempt2/07-metadata-summary.txt`、`parsers-fixed.txt`、`diag-*`（O-1 诊断）。

## 4. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t15）+ SE review pass（t16，[`t16-wp00-r2.md`](t16-wp00-r2.md)）+ TSE 验证 passed（本记录 §3，t21 attempt 2）；最终快照 manifest `d07efdfe…371501` 验证前后 27/27 一致；无阻断 findings；`origin` 未改 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-20 23:42 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：M0 27 项文件当前 SHA-256 与字节数 `27/27` 与 `snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 M0 状态已同步。本次签署仅对上述 27 文件冻结快照有效，后续变更须重走相应评审与验证。 |

## 5. Gate 结论

- **overall：PASSED（三签齐全，M0 正式达成，2026-12-20 23:42 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t16）+ TSE `passed`（t21 attempt 2）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改。M0 仅覆盖 WP-00 脚手架与公共 crate 桩，不代表任何产品需求（R-xx）通过；观察项 O-1/O-2 仍按记录由后续 WP 承接。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；O-1/O-2 为观察/承接项，不阻断）；后续任务：PM 最终签署（签 3）→ M0 达成 → 按 PM 依赖放行 WP-01…WP-04（SE 架构闸门已由 t16 给出“是”）。
- 本记录仅覆盖 M0/WP-00 脚手架与公共 crate 桩的里程碑门禁，不代表任何产品需求（R-xx）通过；t18/t19/t20/t24 Docker 资产等其它任务不在本记录范围。

*Milestone Record M0 · 三签完成：SE（签 1：pass）· TSE（签 2：passed）· PM（签 3：approved）· 2026-12-20 23:42 +08:00*
