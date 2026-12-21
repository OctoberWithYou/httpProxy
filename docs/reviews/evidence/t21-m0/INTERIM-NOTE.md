# t21 / M0 TSE 验证 — 中间态记录（已作废，仅审计留痕）

- 任务/尝试：`t21` · attempt `23a26480-f9bb-4c66-8614-3276bf4d0f88` · TSE（签 2 验证）。
- 合同基线：`docs/reviews/evidence/t21-m0/snapshot-sha256.txt`（2026-12-20 23:18:23 采集，27 个 M0 文件 = 根 `Cargo.toml`/`Cargo.lock`/`README.md`/`rust-toolchain.toml`/`.gitignore` + `scripts/cargo.ps1`/`verify.ps1` + 9 个成员 `Cargo.toml` + 11 个 `crates/*/src/*.rs` 桩）。
- 23:18:23 采集时 Cargo.lock SHA-256 = `3013b98a035bfc4d3885de18787e40ac811947f79f729a123d8b6fdc5defc3f2`（9 个 workspace 包），与 t16 评审记录一致；全部 27 文件 mtime ≤ 22:49:36，早于 t16 记录 23:15:13。

## 1. 观察到的后置改动（WP-02/t9 WIP，非 TSE 修改）
- `crates/httpx-tls/Cargo.toml`：23:19:13 被修改（基线 SHA-256 `f8baab558c8a…` → `9d8776f421bc…`，785 bytes → 1195 bytes），新增 `[dependencies]`（rcgen/rustls-native-certs/rustls-pemfile/thiserror/tokio-rustls 等）。
- `Cargo.lock`：23:19:22 被更新（`3013b98a035b…` → `0e30e55349fe…`），包条目由 9 → 94（其中 workspace 成员仍为 9 个：httpx-client/metrics/proto/proxy/server/testkit/tls/tunnel/types）。
- 新增 `crates/httpx-tls/src/error.rs`（23:25:30，7615 bytes）。
- 结论：t16 SE pass 覆盖的快照在 t21 验证进行中被后置 WP-02 WIP 改动，**不满足“无 SE pass 后未复审改动”**，TSE 不得在该中间态签 passed。

## 2. 中间态期间已执行的命令（按 PM 通知**作废**，仅审计留痕）
| 序 | 命令（官方 `-File` 形式） | 完成时间 | 退出码 | 中间态观察 |
|---|---|---|---|---|
| 01 | `scripts\cargo.ps1 --version` | 23:19:23 | 0 | `cargo 1.100.1 (3acc79c0c 2026-11-05)`；版本命令不触库 |
| 02 | `scripts\cargo.ps1 check --workspace` | 23:27:46 | 0 | 耗时 502.1s（首次拉取/编译依赖）；stderr 含 5 条 `unused dependency`（rcgen、rustls-native-certs、rustls-pemfile、thiserror、tokio-rustls）+ `warning: httpx-tls (manifest) generated 5 warnings`，0 error → 不满足“零 manifest 警告” |
| 03 | `scripts\cargo.ps1 fmt --all -- --check` | 23:27:46 | 0 | stdout/stderr 空（通过） |
| 04 | `scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings` | 23:28:14 | 0 | stderr 含 4 条 `unused dependency`（不含 rcgen）+ `warning: httpx-tls (manifest) generated 4 warnings`，0 error；退出码 0 但并非零 warning |
| — | `test --workspace`、`build --release --locked`、`verify.ps1`、in-process 回归、失败 101、fallback 0/127、metadata | 未执行 | — | 发现快照漂移后暂停，等待 PM/SE 处理 |

原始日志（已作废）：`01-version.*.log`、`02-check-workspace.*.log`、`03-fmt-check.*.log`、`04-clippy.*.log`、`snapshot-metadata.txt`、`snapshot-drift-at-2328.txt`。

## 3. 回退观察（23:30:12，仅观察、非正式验证）
- `docs/reviews/evidence/t21-m0/snapshot-drift-final-observation.txt`：27/27 文件哈希与 23:18:23 基线一致（`drift_vs_start: []`）；`crates/httpx-tls/Cargo.toml` mtime 23:29:50、785 bytes（恢复原内容）；`crates/httpx-tls/src/` 仅 `lib.rs`（无 error.rs）；`Cargo.lock` SHA-256 = `3013b98a…defc3f2`、包条目 9、workspace 成员 9；`crates/` 共 20 文件；`origin` status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614`。

## 4. 当前状态
- PM 修订后的 t21 合同：验收对象绑定 `snapshot-sha256.txt` 的 27 个 M0 文件，要求验证前后哈希一致且冻结窗口内无改动；回退完成后由 PM 通知“快照就绪”，TSE 再重新执行全套验证（此前中间态结果一律作废）。
- TSE 保持待命：未签 passed、未创建 `milestone-M0.md`、未修改任何 M0 27 文件/实现/脚本。待 PM 通知后重新验证并记录最终 passed/failed。