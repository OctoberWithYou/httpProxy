# Review Record — t50 · WP-04 `httpx-metrics` F-01 low 修复 SE 复审（round 3）

| 项 | 内容 |
|---|---|
| 被评审任务 | `t49` 修复 WP-04 `httpx-metrics` t42 F-01 low（全零占位行抑制 R-105 上一非空周期沿用；owner：backend-control，status=completed） |
| 评审任务 | `t50` review（round 3，延续 SE 签 1；reviewer：SE，attempt `32ee8c31-eb73-4e1d-b967-db97fc854c78`） |
| 评审日期 | 2026-12-21（Asia/Shanghai） |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0；合同：[`requirements.md`](../requirements.md) R-101/R-105/R-110、[`architecture.md`](../architecture.md) §10.1–§10.3（t42 同步版）、[`api-contract.md`](../api-contract.md) §4.8、[`wbs-wave2.md`](../wbs-wave2.md) WP-04 |
| 被评快照（10 文件，SHA-256 前 12 位 / 大小 / mtime） | 相对 t42 仅 2 文件变更：`src/registry.rs` **121,734B `53397b8a7c66…`**（01:10:30）、`tests/registry_attribution.rs` **39,191B `1db35f2df65d…`**（01:12:11）；未变 8 文件：`Cargo.toml` 998B `dcf4bfd8c0d1…`、`src/lib.rs` 1,545B `a3f0203a85f5…`、`src/service.rs` 17,950B `6917a9de2c3a…`、`src/snapshot.rs` 13,139B `d6bbc425d80f…`、`src/store.rs` 40,817B `55cc5891615c…`、`tests/registry_contract.rs` 46,411B `678a3f2136da…`、`tests/service_contract.rs` 17,067B `320d938b859c…`、`tests/store_contract.rs` 40,080B `f7a0069d2e46…`；`Cargo.lock` 36,039B/157 包/`02ca1b59cf89…` 与 t42 一致未变；origin status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/` |

## 1. 结论

- **SE 复审（round 3）：`verdict = pass`（SE 签 1 延续；t49 修复有效、无新 findings、无回归）。**
- **t42 F-01 low closed**：
  - `RawIps::is_empty`（registry.rs:993-1001）改为 `self.overflow.is_zero() && self.map.values().all(IpUsage::is_zero)`；`RawPaths::is_empty`（1017-1021）改为 `self.overflow.is_zero() && self.map.values().all(PathUsage::is_zero)`，并带 why 文档：跨周期零字节终态/禁用期结构回收可能留下零值条目，若只看 `map.is_empty()` 会误判本周期有数据，导致 `ips/paths` 空、`*FromPreviousPeriod=false` 并覆盖 `previous_*`，违反 R-105。
  - 同时消除零占位行产生（双重防线）：`UsageDelta` 文档（1068-1075）+ `apply_ip_delta`/`apply_path_delta`（1102-1134）计算 `has_measurements = request_bytes != 0 || response_bytes != 0 || errors != 0`；当前周期缺失的 Address/Path 键仅在存在实际测量增量时 `entry().or_default()` 插行；仅 `complete_in_flight` 且无测量增量时，缺失键**不插入零占位行**；若键已存在仍对既有行做 `in_flight` saturating 递减；Overflow 仍就地更新（不影响 `is_empty` 因为 overflow.is_zero 判定）；非零增量跨周期重插行语义保持（t41 F-01 修复不受影响）。
  - 测试更新/新增：① 更新 `disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements` 与 `legacy_disabled_completions...`：禁用期纯结构回收无测量增量 → 重启用后沿用基线 Top 行且 `ipsFromPreviousPeriod/pathsFromPreviousPeriod=true`、`previous_*` 不被全零表覆盖；沿用行保留基线历史冻结值（inFlight=1）而实时 gauges=0（SE t42 认可 R-105 沿用语义；测试注释注明）；② 新增 `zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows`（771-930）：对五类跨周期零字节终态逐一独立验证——204 completed、HEAD/200 completed、非故障 `request_failed(405,"method")`、SSE completed 零 bytes/events、SSE aborted 零 bytes/events；基线非空（IP 10.0.0.7 requests=1/in_flight=1、path /zero requests=1、`!fromPrevious`），换表后仅一次零字节终态 → 第二周期 `ips_from_previous_period=true`/`paths_from_previous_period=true`、global/per-instance `ips/paths == baseline`、基线行历史冻结 inFlight=1 且实时 gauges requests.inFlight=0、终态计数/deltas 正确（completed/failed/sse 相应计数、responseBytes=0、errors=0、http.requests/responseBytes/errors delta=0）、状态类正确；第三周期再无事件仍等于基线且 fromPrevious=true → 证明 `previous_*` 未被零表覆盖。
- 独立复测：`test -p httpx-metrics` **51 passed + 0 doctest**（原 50 全过 + 新增 1 项；src lib 7、registry_attribution 10、registry_contract 20、service_contract 3、store_contract 11）；`fmt --all -- --check`、`check -p httpx-metrics --all-targets`、`clippy -p httpx-metrics --all-targets -- -D warnings`、`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-metrics` 全部 exit 0；生产源码仅原一处带 why 的 `#[allow(clippy::too_many_arguments)]`（registry.rs:2847，随行号移动），无 TODO/FIXME/todo!/unimplemented!/dbg!/println!/unwrap/expect/panic!/unsafe/新 allow。
- 范围/边界：t49 仅改 `crates/httpx-metrics/src/registry.rs` 与 `tests/registry_attribution.rs` 2 文件；其余 8 文件、Cargo.toml、Cargo.lock（`02ca1b59cf89…`）、其他 crate/docs/origin 均未改；无新依赖/无敏感数据。
- 三签：**SE 签（pass，round 3）已具备**；TSE 独立验证（签 2）与 PM 最终签署（签 3）待进行，本评审不代签。此前 t42 的 SE pass 结论继续有效，本轮仅关闭其 F-01 low；WP-04 三签未齐全。

## 2. SE 独立复测证据（`D:\proxy\new`，Windows PowerShell 5.1，官方 `scripts\cargo.ps1` 子进程形式）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 测试 | `... scripts\cargo.ps1 test -p httpx-metrics` | **exit 0**；src lib 7 passed；`tests/registry_attribution.rs` running 10 → **10 passed**（含 `zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows ... ok`、更新后的 `disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements ... ok`）；registry_contract 20 passed；service_contract 3 passed（4.90s）；store_contract 11 passed（5.63s）；Doc-tests 0；**合计 51 passed, 0 failed, 0 ignored**，无 warning/error |
| 格式化 | `... scripts\cargo.ps1 fmt --all -- --check` | exit 0（全工作区无 diff） |
| 全目标检查 | `... scripts\cargo.ps1 check -p httpx-metrics --all-targets` | exit 0，无 warning/error |
| Clippy 严格 | `... scripts\cargo.ps1 clippy -p httpx-metrics --all-targets -- -D warnings` | exit 0，零 warning/零 error |
| Rustdoc 严格 | `RUSTDOCFLAGS='-D warnings'` + `... scripts\cargo.ps1 doc --no-deps -p httpx-metrics` | exit 0，无 warning |
| 代码/测试阅读 | registry.rs:978-1137；tests/registry_attribution.rs:432-611、640-680、771-930 | 双重防线实现与 why 注释正确；`is_empty` 按值判断；缺失键零测量增量不插行、既有键仍递减 in_flight、非零增量重插行与 Overflow 就地更新保持；禁用测试期望更新为沿用基线且保留历史冻结 inFlight（实时 gauges=0）；新测试对五类终态逐一验证三周期行为（第二周期沿用基线、第三周期 previous 未被零表覆盖）、计数/deltas/status/gauges 正确；测试断言具体数值非自证 |
| 生产源码扫描 | `Select-String crates\httpx-metrics\src\*.rs -Pattern 'TODO|FIXME|todo!...|unwrap|expect|panic|unsafe|#[allow]'` | 仅 `registry.rs:2847 #[allow(clippy::too_many_arguments)]`（原合理豁免，why 注释保持）；无其他命中 |
| 快照/范围 | `Get-FileHash` 10 文件 + `Cargo.lock` + origin | 仅 registry.rs `53397b8a7c66…`/121,734B、tests/registry_attribution.rs `1db35f2df65d…`/39,191B 变更；其余 8 文件与 t42 一致；Cargo.lock `02ca1b59cf89…` 未变；origin status/diff 空、HEAD=`d64ae14…` 未变 |

## 3. Findings

| id | severity | 状态 | 说明 |
|---|---|---|---|
| （t42 F-01 low） | low | **closed** | `RawIps/RawPaths::is_empty` 改按值（全零占位不算数据）+ `apply_*_delta` 缺失键零测量增量不插行（既有键仍做结构 in_flight 递减）双重修复；禁用期/零字节跨周期终态均正确沿用上一非空 Top 行并置 `*FromPreviousPeriod=true`、previous 未被零表覆盖；更新/新增测试验证五类终态与 legacy/ctx 禁用回收；SE 实跑 51 项全过。 |

**本轮无新 findings（0 条）。** 原 t42 主评审的 F-01/F-02/F-03 关闭结论保持；t42 其余观察项（跨周期同键 inFlight saturating 近似、false→true 旧快照语义、collect_aux 同步查询、分块部分成功、close 窄竞态等）不属本轮小修范围、仍为观察，不阻断。

## 4. 观察项（非阻断）

- **沿用行的历史冻结 inFlight**：R-105 沿用上一非空快照时，Top 行保留基线快照时刻的值（如 inFlight=1），而实时 `gauges.requests.inFlight` 已为 0；测试已明确注释区分“Top 行沿用语义”与“gauge 语义”（t42 已认可此 R-105 语义）；若产品希望沿用行展示最新 inFlight 需另行修订 R-105，当前不阻断。
- **跨周期同键并发 inFlight 近似**：t42 观察（旧请求 A 完成时可能 saturating 递减新周期同 IP/path 新请求 B 的 per-IP inFlight；全局 requests.inFlight 仍准确）未在本轮改动，属 t38 建议 saturating 的边界近似；后续如需要可在快照时结转 active inFlight 或 token 记录准入周期。
- **文档/契约同步**：t42 已在 architecture §10.1–§10.3、api-contract §4.8、WBS WP-04/05/06/11 同步 RequestCtx/*_ctx、禁用语义、written/lastWriteMs、RSC 约定；本轮修复与该契约一致（R-105 沿用已在 requirements 原语义，不需改 R 文案）。
- **Cargo.lock 共享快照**含其他 WP 依赖（`02ca1b59cf89…`/157 包），t49 未手改；TSE 以届时快照核对。

## 5. Gate 记录（WP-04 / t50）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-control，t49） | 已提供 | t49 报告：仅 registry.rs + registry_attribution.rs；RawIps/RawPaths::is_empty 全零判定 + apply delta 不插零行双防线；更新 disabled_mid_flight/legacy_disabled 期望；新增 zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows（五类终态）；51 tests+检查；SE 独立复跑核对一致（51 passed+0 doctest、fmt --all/check --all-targets/clippy -D warnings/doc -D warnings、生产扫描仅原 allow、快照 2 文件、Cargo.lock/origin 未改） |
| SE 复审（t50，签 1 延续） | **pass** | t42 F-01 low closed；实现/文档/测试/禁用场景/R-105 沿用/previous 保留/无回归核对通过；无新 findings；无 blocker/high/medium/low |
| TSE 验证（签 2） | **待进行** | 建议复核：10 文件哈希（registry.rs `53397b8a7c66…`/121,734B、tests/registry_attribution.rs `1db35f2df65d…`/39,191B；其余 8 文件与 t42 一致）、Cargo.lock `02ca1b59cf89…`/36039B/157 包、`test -p httpx-metrics` 51 passed +0 doctest、fmt --all/check --all-targets/clippy -D warnings/doc -D warnings、新 `zero_measurement...` 五类终态与 disabled_mid_flight 更新断言、生产扫描仅 registry.rs:2847 原合理 allow、origin 未改；并可按需复核 t42 已核对的 RequestCtx/禁用/written 断言与契约同步 |
| PM 最终签署（签 3） | **pending** | 待 TSE passed 后核对三签（SE t42/t50 签、TSE、PM）签署 `approved` |
| Gate 结论 | **SE 复审 PASS；WP-04 三签未齐全（待 TSE passed + PM approved）** | 本轮 SE 签延续，不代签 TSE/PM；TSE 通过 + PM 签署后 WP-04 方为通过 |

*Review Record t50 · SE · 2026-12-21（WP-04 F-01 low 修复 round 3，verdict=pass）；本评审仅写入 `new/docs/reviews/`（本记录与 `review-log.md`），未修改 `crates/httpx-metrics/**`、`Cargo.lock`、其他实现/测试或 `origin/`。*