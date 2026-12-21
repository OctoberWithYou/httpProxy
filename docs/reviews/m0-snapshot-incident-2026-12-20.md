# M0 快照失效事件与处置建议（2026-12-20，SE 裁决记录）

| 项 | 内容 |
|---|---|
| 触发 | PM 紧急协调：自动门禁报告 t16 pass 覆盖的 revision 已过期——`new/Cargo.lock` 与 `new/crates/httpx-tls/Cargo.toml` 在 t16 后因 WP-02（t9）开工被修改（Cargo.lock `3013b98a…`→`0e30e553…`，httpx-tls/Cargo.toml `f8baab55…`→`9d8776f4…`）；PM 已要求 backend-core 暂停 t9 并停在安全点、要求 TSE 暂缓 t21 passed |
| 裁决人 | SE（本记录由 SE 依据实际工作树哈希与 t21 快照清单核对后写入；未修改任何实现/测试文件） |
| 参考基线 | `docs/reviews/t16-wp00-r2.md`（SE t16 pass 所审 t15 快照）；`docs/reviews/evidence/t21-m0/snapshot-sha256.txt`（TSE t21 记录的 27 个 M0 文件 SHA-256/大小，捕获时间 2026-12-20T23:18:23+08:00）；`snapshot-metadata.txt`（`cargo_lock_sha256 3013b98a…`、`cargo_lock_name_entries 9`、27 files） |
| 评审日期 | 2026-12-20 |

## 1. SE 对当前工作树的实测核对

对 `new/` 当前文件逐个计算 SHA-256/大小，与 `docs/reviews/evidence/t21-m0/snapshot-sha256.txt` 的 27 项逐一比较（不含 `target/`、`web/node_modules`、`web/.next`、`web/out`、`tests/artifacts`、`docs/` 等非快照文件）：

| 项目 | t21/t15 快照（t16 所审） | 当前工作树（2026-12-20 23:25 左右） | 判定 |
|---|---|---|---|
| 27 个 M0 文件中一致 | — | **24/27 逐字节一致**（SHA-256 与字节数均一致） | M0 基线主体未变 |
| `Cargo.lock` | 576 B，SHA-256 `3013b98a035bfc4d3885de18787e40ac811947f79f729a123d8b6fdc5defc3f2`，9 个 package | **20,497 B，SHA-256 `0e30e55349fe0f9c8cd0a55c78df88f5d8e71996a1fdb20665c472503c86f79d`**（backend-core 暂停回报：由 cargo fetch 自动重写为 **94 个 package**；含 asn1-rs/base64/bytes/cc/x509-parser/rustls/rcgen 等外部依赖图）；mtime 23:19:22 | **变更（WP-02 在途导致）** |
| `crates/httpx-tls/Cargo.toml` | 785 B，SHA-256 `f8baab558c8a59aff781b5ca92d8335ca9a4191062f52a74858102caa667408b` | **1,195 B，SHA-256 `9d8776f421bc…`**（新增 `[dependencies]` rcgen/rustls/rustls-native-certs/rustls-pemfile/thiserror/tokio-rustls；`[dev-dependencies]` tokio + `x509-parser = "0.18"`）；mtime 23:19:13 | **变更（WP-02 在途导致）** |
| `crates/httpx-tls/src/error.rs` | 不存在（不在 27 项快照清单） | **新增 7,615 B，mtime 23:25:30**（WP-02 在途代码） | **新增（WP-02 在途，非 M0）** |
| `crates/httpx-tls/src/lib.rs` | 349 B，`2289a1af…` | 349 B，`2289a1af…`（未变；尚未 `mod error;` 接入新文件） | 一致（进一步说明当前是 WP-02 中间态，不是可交付的 WP-02 快照，也不是 M0 快照） |
| 其余 M0 文件（根 `Cargo.toml`、`README.md`、`rust-toolchain.toml`、`.gitignore`、`scripts/cargo.ps1`、`scripts/verify.ps1`、其余 8 个成员 `Cargo.toml`、9 个 stub `lib.rs`/`main.rs`） | 见 t21 清单 | 全部逐字节一致（如根 `Cargo.toml` `1918f573…` 4,757 B、`README.md` `f02d26db…` 23,559 B、`scripts/cargo.ps1` `6ebbb420…` 4,287 B、`scripts/verify.ps1` `bc85a2ce…` 7,106 B） | 一致 |

补充：`new/.dockerignore`（23:18:20 新增，t20）与 `tests/e2e/**`（QA 在 23:16–23:24 期间持续落盘）不在 27 项 M0 快照内，不影响 M0 快照判定；`origin` 仍为 `status/diff` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`。

## 2. SE 判定

1. **当前工作树不能作为 M0 的新快照直接验证/签署。** 它是 WP-02（t9）进行中的中间态：`httpx-tls/Cargo.toml` 已加外部依赖与 dev-dependency（含 `x509-parser = "0.18"` 直接版本），`Cargo.lock` 已扩为外部依赖图，`src/error.rs` 新增但 `src/lib.rs` 尚未接入（模块未编译、未完成）。在这个工作树上跑 TSE 验证，签的将是一个未完成、不可复现的混合状态，不符合「签字仅对快照有效」与三签门禁。
2. **t16 所审的精确 M0 快照仍可恢复且可验证。** 相对 t21 记录基线，差异恰为 3 个文件：`Cargo.lock`、`crates/httpx-tls/Cargo.toml`、新增 `crates/httpx-tls/src/error.rs`；其余 24/27 M0 文件及全部 WP-00 代码（根 `Cargo.toml`、脚本、README、其余 8 成员 manifest、9 个 stub 源码）逐字节未变。因此**无需重新 SE 评审 WP-00 代码**；`t16-wp00-r2.md` 的 SE pass 仍只对 t15 快照有效，M0 尚未达成（缺 TSE 验证 + PM 签署）。
3. **不采用「对当前工作树做 delta 复审后当 M0 验收」方案**：会把 WP-02 在途代码/依赖图混入 M0 验收，且当前 `error.rs` 未接入 `lib.rs`、没有稳定编译/复现边界；若走该路需 backend-core 先到完整可编译检查点、冻结、SE 再评审 WP-02 增量并重定 M0 基线，成本更高、口径混乱。**推荐方案 1（回退到精确 t15 快照完成 M0 三签，再恢复 WP-02 WIP）**。

## 3. 推荐处置（方案 1，供 PM 修订 t21 契约/分派）

> 目标：在不丢失 backend-core WP-02 在途工作的前提下，让 TSE 在一个**精确、冻结、可复现**的 t15/t16 快照上完成 M0 验证并由 PM 签署；之后恢复 WP-02 工作继续 t9。

1. **保存 WP-02 WIP（backend-core，立即）**：把当前 3 个文件备份到 `new/` 之外的临时/备份目录并记录哈希：`crates/httpx-tls/Cargo.toml`（1,195 B，`9d8776f421bc…`）、`crates/httpx-tls/src/error.rs`（7,615 B）、`Cargo.lock`（20,497 B，`0e30e55349fe…`）；或生成可回放补丁。PM 确认备份完成后再继续。
2. **回退到 t15 快照（backend-core，仅此 3 个文件）**：
   - `crates/httpx-tls/Cargo.toml` 恢复为 785 B / SHA-256 `f8baab558c8a59aff781b5ca92d8335ca9a4191062f52a74858102caa667408b`（t15 版本：`[dependencies]` 为空、`[dev-dependencies]` 不存在、保留根 `[lints] workspace = true` 与注释）；
   - 将 `crates/httpx-tls/src/error.rs` 移出 `new/`（进入备份目录；`new/crates/httpx-tls/src/` 仅留 t15 的 `lib.rs`，349 B / `2289a1af…`）；
   - `Cargo.lock` 恢复为 576 B / SHA-256 `3013b98a035bfc4d3885de18787e40ac811947f79f729a123d8b6fdc5defc3f2`（9 个 package）：在 manifest 恢复后运行 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 check --workspace` 让 cargo 重新解析生成并核对哈希；若哈希不完全一致，用备份/WIP 前的原 576 B 锁文件恢复并核对哈希；
   - 不改根 `Cargo.toml`、scripts、README、其余 8 个成员 manifest 与所有桩源码。可选：TSE 验证前在无其他写入时执行 `cargo clean` 清 `target/`（仅构建产物，重建 9 个桩很快；非必须）。
3. **冻结窗口（PM 协调全员）**：从回退完成到 TSE 验证结束 + PM 签署 M0 前，所有成员**不得**修改 `new/` 下任何 M0 文件（根 `Cargo.toml`、`Cargo.lock`、9 成员 `Cargo.toml`/桩源码、scripts、README、`.gitignore`、`rust-toolchain.toml`）；WP-01/02/03/04 的其他任务（t8/t9/t10/t11）及可能触及 `Cargo.lock`/manifest 的工作暂停；QA/TSE 测试资产与 `tests/**` 除非不触及上述文件，可不动以免干扰快照核对。
4. **TSE 重新验证（t21，冻结快照上）**：
   - 先核对 `docs/reviews/evidence/t21-m0/snapshot-sha256.txt` 的 **27/27 项 SHA-256 与大小完全一致**，特别确认 `Cargo.lock` 576 B/`3013b98a…`（9 个 `name =`）、`httpx-tls/Cargo.toml` 785 B/`f8baab55…`、`httpx-tls/src/lib.rs` 349 B/`2289a1af…`、且 `crates/httpx-tls/src/error.rs` 不存在、无其他新增/缺失 M0 文件；
   - 运行官方 `scripts\verify.ps1`（含 in-process 回归）、`fmt --all -- --check`、`clippy --workspace --all-targets -- -D warnings`、`test --workspace`、`build --release --locked`、`cargo metadata --no-deps --locked`（9 包 deps=[]）、失败退出码 101 等 t16 记录 §3 所列命令；
   - 验证结束后再次核对 27 项哈希未变（证明验证期间快照未被改动）；实际命令/退出码/前后哈希写入 t21 证据；
   - 若任何哈希不匹配或文件在验证期间变化 → **不签 passed**，停止并报 PM/SE。
5. **PM 签署 M0**：TSE passed + SE t16 pass（仅对 t15 快照有效）+ PM approved 后 M0 才达成；`review-log.md` 更新 M0 行与签署记录（可建 `milestone-M0.md`）。
6. **恢复 WP-02 WIP 并继续（M0 签署后）**：backend-core 把备份的 3 个文件放回（`httpx-tls/Cargo.toml` 1,195 B/`9d8776f4…`、`src/error.rs` 7,615 B、`Cargo.lock` 20,497 B/`0e30e553…` 或重新 `cargo check` 解析）再继续 t9；此时 `Cargo.lock`/manifest 的变化属于 WP-02 范围，由 WP-02 的三签评审覆盖，不影响已签署的 M0 快照结论。

## 4. 对 t21 契约的修订建议（供 PM）

- 将 t21 验收口径明确为：**「验证对象 = `evidence/t21-m0/snapshot-sha256.txt` 所定义的 t15/t16 快照（27 个文件，逐字节一致）且验证期间冻结」**；在 `passed` 证据前加入「验证前 27/27 哈希匹配 + 验证后 27/27 哈希不变」的检查记录（含 `Cargo.lock`/`httpx-tls/Cargo.toml` 大小与 SHA-256）；若发现任何差异，t21 必须以失败/阻塞结束并报告，不得以当前工作树内容签 passed。
- t21 不应把 `new/.dockerignore`、`tests/e2e/**`、`docs/**` 等非 M0 快照文件计入 M0 验收；M0 基线仅 27 项。
- M0 签署完成后，如需释放 WP-02 继续，由 PM 在简报/任务中记录「M0 已签快照 = 27 项哈希；后续 WP-02 改动属新任务范围，不回溯影响 M0」。
- 无需新建 WP-00 SE 复审任务（若 PM 选择方案 1）：WP-00 代码/脚本/README 未变且已有 t16 pass；本事件记录 + t21 修订 + PM 签署即可闭环。若 PM 改为其它方案（如等 WP-02 完整检查点重定基线），则需新建 SE delta review 任务并重新定义 M0 快照，届时另行评审。

## 5. 状态

- **M0：仍未达成**（SE t16 pass 仅对 t15 快照有效；t21 暂缓；等待 backend-core 回退 → TSE 在冻结快照重新验证 → PM 签署）。
- **WP-02/t9：暂停在安全点**，WIP 需备份后回退，M0 签署后恢复继续。
- **t16 结论不变**：对 t15 快照的 SE pass 有效、不撤回；本事件不改变 t16 评审结论，仅说明其后的工作树不再是该快照，故 M0 三签须在恢复后的同一快照上完成。
- **t7/t22/t23**：另行处理，不受本事件影响（本记录不重复建单）。

*SE 裁决记录 · 2026-12-20 · 仅写入 `new/docs/reviews/` 与索引，未修改实现、测试资产或 `origin/`。*