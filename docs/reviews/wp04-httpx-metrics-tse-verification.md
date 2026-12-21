# TSE 验证记录 — WP-04 `httpx-metrics`（t49 修复后，SE t50 round 3 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-04 `httpx-metrics`**：指标注册表/快照/调度服务/SQLite 历史（`Metrics`、`RequestCtx`/*_ctx、`Snapshot`/`SnapshotSet`、`MetricsService`、`MetricsStore`、历史趋势；owner：backend-control） |
| 评审轨迹 | `t11` WP-04 实现 → `t38` SE round 1 `needs_revision`（F-01 medium：请求归属 LIFO/跨周期/target·SSE per-IP errors；F-02 medium：禁用再启用 in-flight/上下文残留；F-03 low：`storage.written`/`lastWriteMs` 口径；见 [`wp04-httpx-metrics-r1.md`](wp04-httpx-metrics-r1.md)）→ `t41` repair-round-2 → `t42` SE round 2 `pass`（F-01/F-02/F-03 closed；新发现 F-01 low：全零占位行抑制 R-105 上一非空周期沿用；见 [`wp04-httpx-metrics-r2.md`](wp04-httpx-metrics-r2.md)）→ `t49` 修复 F-01 low → **`t50` SE round 3 `verdict=pass`**（F-01 low closed；无新 findings；无回归；[`wp04-httpx-metrics-r3.md`](wp04-httpx-metrics-r3.md)）→ **`t52` TSE 独立验证（本记录；attempt 2，attempt_id `4fd97f48-0ffd-4f74-88ec-f7fe6ba209c7`；attempt 1 初次复跑后由系统重派，本记录以 attempt 2 于 08:18–08:22 的新鲜复跑为准）** → PM 最终签署（签 3）**`approved`**（2026-12-21 08:25 +08:00） |
| SE 评审（签 1） | [`wp04-httpx-metrics-r3.md`](wp04-httpx-metrics-r3.md)（t50 round 3，2026-12-21 01:16:25）：**`verdict=pass`**（SE 签 1 延续）；t42 F-01 low **closed**；t38 F-01/F-02/F-03 关闭结论保持；无新 findings；无回归。SE 独立复跑：`test -p httpx-metrics` exit 0（lib 7 + registry_attribution 10 + registry_contract 20 + service_contract 3 + store_contract 11 = **51 passed, 0 failed, 0 ignored**，0 doctest）；fmt --all/check/clippy/doc exit 0；生产源码仅 registry.rs:2847 原合理 `#[allow(clippy::too_many_arguments)]`（带 why） |
| 被验证快照（10 个 WP-04 文件，SHA-256/大小/mtime） | 相对 t42 仅 2 文件变更：`src/registry.rs` **121,734 B** / `53397b8a7c665cac214e4809f8ff768950107cbb9895d3ec02dfe9a0859f2a19`（mtime 01:10:30）；`tests/registry_attribution.rs` **39,191 B** / `1db35f2df65d44a45988abd487728be7ab11fff0bedf6f28ac9beda634d9e757`（01:12:11）。其余 8 文件与 t42 一致：`Cargo.toml` 998 B / `dcf4bfd8c0d1bed940be782cec2ee5eb0bd39998fec501587003b841f02d9512`（00:04:27）；`src/lib.rs` 1,545 B / `a3f0203a85f5d70755b59f5fac0c9c43a8ab323635ba5de8795a7ebcf4e52fb5`（00:20:41）；`src/service.rs` 17,950 B / `6917a9de2c3aaacc714c36403f88463f71f509251912a41c2fe9eec3139238ea`（00:21:46）；`src/snapshot.rs` 13,139 B / `d6bbc425d80ffe67106cd9a75868f6dad3e3b698eca244a0015ba4d9fb4d933f`（00:53:23）；`src/store.rs` 40,817 B / `55cc5891615ce03037f602d2b91df8d0df6abdc24d801b5ca06b47c47ca9dfe1`（00:58:29）；`tests/registry_contract.rs` 46,411 B / `678a3f2136daa29dd3fcfcd82da1d3209a2f3c5b9f71c96d4fd16198c54232d0`（00:21:22）；`tests/service_contract.rs` 17,067 B / `320d938b859ce594ee5a4b9663983a040d39de39b85bd993c692d383adefe2cf`（00:21:22）；`tests/store_contract.rs` 40,080 B / `f7a0069d2e46294cfe2be71eaf6b84eb6802f01bee629b5e61c665b27d2dc539`（00:55:35） |
| 快照冻结核对 | **10/10 哈希/大小与 t50 记录一致**；仅 `src/registry.rs`、`tests/registry_attribution.rs` 相对 t42 变更，其余 8 文件未变；全部 mtime ≤01:12:11 **早于 t50 记录 mtime 01:16:25（无 t50 后未复审改动）**；attempt 2 验证前采集（08:18）与验证后复核（08:22:14）**10/10 未变**（changed=[] missing=[]）；`crates/httpx-metrics/` 递归仅 10 文件无新增/残留 |
| 共享 `Cargo.lock`（上下文，不属 10 文件快照） | t50 记录时为 36,039 B/157 包/`02ca1b59cf89…`；当前为 **40,435 B / 174 包 / `b1bca537a9a74640bf74e97441d015aa5c0d1a0235157774869a4b6d9d388868`**（mtime 01:22:08，其他并行 WP 在 t50 之后引入依赖变化）；不在 10 文件 WP-04 快照内；WP-04 `Cargo.toml` 未变（998 B `dcf4bfd8…`）；TSE 未手改 `Cargo.lock`（观察 O-1） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt` / `origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t52-wp04/`），未改 `crates/httpx-metrics/**`、`Cargo.lock`、根 `Cargo.toml` 或 `origin` |
| 证据目录 | [`evidence/t52-wp04/`](evidence/t52-wp04/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`results.txt`、`01-test.stdout.log/.stderr.log`、`02-check-all-targets.*`、`03-fmt-all.*`、`04-clippy.*`、`05-doc.*`、`analysis.txt`、`attempt2-analysis.txt`、`static-scan.txt`、`static-scan-console.txt`、`source-read-01.txt`、`source-read-02.txt`、`source-read-03.txt`、`source-read-zero-test.txt`、`test-review.txt`、`docs-sync-check.txt`、`docs-sync-snippets.txt`、`final-check.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-21 | [`wp04-httpx-metrics-r3.md`](wp04-httpx-metrics-r3.md)（t50 round 3；t42 pass 延续）：F-01 low closed；t38 F-01/F-02/F-03 保持 closed；无新 findings；无回归 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §2：10/10 快照与 t50 一致、无 t50 后改动；attempt 2 新鲜复跑 `test -p httpx-metrics` 51 passed（0 failed/ignored，0 doctest）、check/clippy/doc/fmt --all exit 0；F-01 low（R-105 沿用）实现/测试/文档复核通过；t38 F-01/F-02/F-03 与 t42 F-01 关闭证据复核通过；生产源码无 TODO/占位/unwrap/expect/panic/unsafe（仅既有合理 allow）；origin 未改 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 08:25（+08:00） | PM 核对 owner 自检（t49）+ 历史修复（t41/t42）、SE t50 pass、TSE t52 passed 与最终 10 项快照；独立只读复核 10/10 哈希与字节数一致（`ok=10 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding；O-1 共享 Cargo.lock 变化、O-2 既有观察、O-3 锁等待非阻断；TSE 未代签 |
| WP-04 门禁结论 | — | **PASSED（三签齐全，WP-04 正式通过）** | 2026-12-21 08:25（+08:00） | SE pass（t50 round 3）+ TSE passed（t52）+ PM approved；t38 F-01/F-02/F-03 与 t42 F-01 low 全 closed；O-1/O-2/O-3/O-4 非阻断观察 |

## 1. Owner 自检与历轮修复（前置材料）

- **t11 / t38 → t41 → t42**：t41 关闭 t38 的 F-01（medium：请求令牌化/跨周期重插/target·SSE per-IP errors 防重）、F-02（medium：禁用期 tracked 请求结构性回收 + untracked no-op + `tunnel.closes` 配对 + re-enable gauges 归零）、F-03（low：`storage.written` 仅真实实例快照、`lastWriteMs` 仅成功提交 chunk、失败不覆盖）；t42 SE pass 同时新发现 **F-01 low**（全零占位行抑制 R-105 上一非空周期沿用）；全部证据见 [`wp04-httpx-metrics-r1.md`](wp04-httpx-metrics-r1.md)、[`wp04-httpx-metrics-r2.md`](wp04-httpx-metrics-r2.md)。
- **t49 修复 F-01 low**（仅 `src/registry.rs` 与 `tests/registry_attribution.rs`）：
  - `RawIps::is_empty`/`RawPaths::is_empty` 改为按实际值判断（`overflow.is_zero() && map.values().all(*Usage::is_zero)`），why 注释说明跨周期零字节终态/禁用期结构回收可能留下零值条目，仅看 `map.is_empty()` 会误判有数据而抑制 R-105 沿用。
  - 双重防线：`UsageDelta` + `apply_ip_delta`/`apply_path_delta` 的 `has_measurements = request_bytes != 0 || response_bytes != 0 || errors != 0`；缺失键仅在存在实际测量增量时插入新行；仅 `complete_in_flight` 的零测量终态不为缺失键插入全零占位行，已有键仍做 in_flight saturating 递减；Overflow 仍就地更新。
  - 测试：新增 `zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows`（五类零字节终态 × 三周期）；更新 `disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements` 与 `legacy_disabled_completions...` 期望（沿用基线 Top 行且 `*FromPreviousPeriod=true`，历史冻结 inFlight 与实时 gauge 区分）。
- **t50 SE round 3 pass**：F-01 low closed；无新 findings；无回归；SE 独立复跑 51 passed 全过（详见 §0/首表）。TSE 未直接采信 t49/t50 文字，独立复跑并阅读实现/测试/文档核对。

## 2. TSE 独立验证（签 2）

### 2.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t50 pass 覆盖的 WP-04 快照（10 文件；`src/registry.rs` 121,734 B/`53397b8a7c66…`、`tests/registry_attribution.rs` 39,191 B/`1db35f2df65d…` 相对 t42 变更，其余 8 文件一致）上，TSE 独立复核：
- 快照 10/10 与 t50 一致、全部 mtime 早于 t50 记录、无 t50 后未复审改动；attempt 2 于 08:18–08:22 复核 10/10 仍一致；
- 独立复跑 `test -p httpx-metrics`（**51 passed, 0 failed, 0 ignored**，0 doctest）、`check -p httpx-metrics --all-targets`、`fmt --all -- --check`、`clippy -p httpx-metrics --all-targets -- -D warnings`、`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-metrics` **全部 exit 0**；
- 复核 t49 F-01 low（R-105 沿用）实现/测试/文档，及 t38 F-01/F-02/F-03、t42 F-01 关闭证据与无回归；
- 核对 architecture/api-contract/WBS 同步文档与代码行为一致；
- 生产源码无 TODO/占位/unwrap/expect/panic/unsafe（唯一 `#[allow(clippy::too_many_arguments)]` 为 registry.rs:2847 原有合理豁免，带 why 注释）；`origin` 未改。

**无阻断 finding；F-01 low（t42）验证 closed。** 本结论为签 2，不代签 SE/PM；WP-04 须 PM 最终签署（签 3）后方为通过，也不代表任何 R-xx/集成/最终验收通过。

> **关于 attempt 1 / attempt 2**：TSE 在 01:30 左右（attempt 1）已完成一次完整复跑（全部 exit 0：test 13.7s、51 passed），但该次执行在写报告前被系统重派；本记录与证据目录以 **attempt 2（08:18–08:22）的新鲜复跑** 为准（`results.txt` 中命令标注 `(attempt 2 fresh run)`，输出日志为 attempt 2 覆盖后的最新日志；attempt 2 的 test 因并行 cargo 活动出现 3 次 `Blocking waiting for file lock on package cache`，Finished 10.50s、总 71.9s，exit 0、无 warning/error；详见观察 O-3）。两次运行的 10 个快照文件哈希完全一致。

### 2.2 验证环境与快照冻结

- 环境：`D:\proxy\new`，Windows；Rust 命令经官方 `scripts\cargo.ps1` 子进程形式（工具链 cargo 1.100.1，同 M0/t21/t37/t39/t51 环境）；TSE 未执行 `cargo build --release`/`cargo update` 或修改 `Cargo.lock`。
- 快照 10 项：大小/SHA-256/mtime 见首表与 `snapshot-sha256.txt`；与 t50 记录逐项一致；全部 mtime ≤01:12:11 < t50 记录 01:16:25；attempt 2 验证前（08:18）与验证后（08:22:14）复核 10/10 未变（`post-snapshot.txt`）；`crates/httpx-metrics/` 递归 10 文件无新增。
- 共享 `Cargo.lock`：当前 40,435 B/174 包/`b1bca537…`（mtime 01:22:08，t50 之后其他并行 WP 引入变化；t50 记录共享快照为 36,039 B/157 包/`02ca1b59…`）；不在 10 文件快照内，TSE 未手改；WP-04 `Cargo.toml` 保持 998 B/`dcf4bfd8…` 未变（观察 O-1）。
- `origin`：验证前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` 未变。

### 2.3 独立复跑命令与结果（`D:\proxy\new`；attempt 2 日志 `evidence/t52-wp04/`，`results.txt`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-metrics` | **0** | attempt 2（71.9s，含 3 次等待并行 cargo 包缓存锁；`Finished test profile ... in 10.50s`）：`unittests src\lib.rs` **7 passed**；`tests\registry_attribution.rs` **10 passed**；`tests\registry_contract.rs` **20 passed**；`tests\service_contract.rs` **3 passed**（4.86s）；`tests\store_contract.rs` **11 passed**（5.68s）；Doc-tests `httpx_metrics` **0 tests**；**合计 51 passed, 0 failed, 0 ignored**；无 warning/error。含 `zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows ... ok`、更新后的 `disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements ... ok`、`legacy_disabled_completions_reconcile_state_and_next_legacy_request_is_attributed_correctly ... ok`、`untracked_ctx_from_disabled_admission_is_noop_even_after_re_enable ... ok`。三个 store 关键口径测试 `written_counts_only_real_instance_snapshots_and_ignores_system_pseudo_instance_rows`、`partial_chunk_failure_counts_only_committed_real_snapshots_and_reports_failure`、`last_write_ms_and_written_follow_last_successful_chunk_semantics`、`failed_batch_does_not_overwrite_last_write_ms_or_written` 均 ok（另 `batches_larger_than_sixteen_snapshots_are_chunked_and_counted`、`unwritable_database_is_isolated_and_recovers_on_next_batch` 等 11 项全过） | `01-test.stdout.log`（81 行）/ `.stderr.log`（10 行）、`attempt2-analysis.txt`、`test-review.txt` |
| 02 | `scripts\cargo.ps1 check -p httpx-metrics --all-targets` | **0** | `Finished dev profile [unoptimized + debuginfo] target(s) in 0.83s`；无 warning/error | `02-check-all-targets.stderr.log` |
| 03 | `scripts\cargo.ps1 fmt --all -- --check` | **0** | stdout/stderr 空（全工作区无 diff；2.9s） | `03-fmt-all.stdout.log/.stderr.log`（均空） |
| 04 | `scripts\cargo.ps1 clippy -p httpx-metrics --all-targets -- -D warnings` | **0** | 仅 `Finished dev profile ... in 1.00s`；**0 warning / 0 error** | `04-clippy.stderr.log` |
| 05 | `set "RUSTDOCFLAGS=-D warnings" && scripts\cargo.ps1 doc --no-deps -p httpx-metrics` | **0** | `Finished dev profile ... in 2.23s`、`Generated D:\proxy\new\target\doc\httpx_metrics\index.html`；无 warning | `05-doc.stderr.log` |
| — | 源码/测试/文档静态核对与快照前后对照 | 0 | `analysis.txt`、`attempt2-analysis.txt`、`static-scan.txt`、`source-read-01/02/03.txt`、`source-read-zero-test.txt`、`test-review.txt`、`docs-sync-check.txt`、`docs-sync-snippets.txt`、`final-check.txt`：见 §2.4–§2.7 | 同左 |

### 2.4 t38 F-01 复核（medium，closed）：RequestCtx/*_ctx 归属、跨周期重插、target/SSE per-IP errors 防重

- **RequestCtx 与准入**（`src/registry.rs` L258-287、L1770-1840）：`RequestCtx { instance, id, ip_key, path_key, tracked }` 字段私有、`#[derive(Clone)]`，手写 `Debug` 仅输出 instance/request_id/tracked（`finish_non_exhaustive`，不含 IP/path 文本）；公开 `instance_id()`、`is_tracked()`。`request_admitted(instance, &RequestMeta) -> RequestCtx`：禁用时返回 `tracked=false, id=0`（不计数/不建状态/不入栈）；启用时分配单调 `next_request_id`（`fetch_add(1)+1`），计数 `http.requests`/methods/每实例与全局 in-flight 峰值，per-IP/per-path `requests+1, in_flight+1`（受 max_ips/max_paths，超限进 Overflow），构造 tracked ctx 并入 active 栈。
- ***_ctx 令牌入口**：`request_body_read_ctx`、`request_completed_ctx`（L1927-1940：先 `take_active_by_id(ctx.id)` 再 `finish_request_completed`）、`request_failed_ctx`（L2005-2018）、`sse_completed_ctx`（L2156-2163）、`sse_aborted_ctx`（L2209-2216）、`target_outcome_ctx`（L2367-2373）均首行 `if !ctx.is_tracked() { return; }`，终态按 `ctx.id` 移除 active（不依赖 LIFO）；旧无令牌签名保留且文档注明仅单请求顺序/单并发兼容，多并发必须 `*_ctx`。
- **跨周期重插**：`UsageDelta`（L1068-1082）+ `apply_ip_delta`/`apply_path_delta`（L1102-1134）对当前周期缺失键在 `has_measurements`（request_bytes/response_bytes/errors 任一非零）时 `entry().or_default()` 插入并累加（新周期 `requests=0`、`in_flight` saturating）；已有键即便零测量终态也做 `in_flight` saturating 递减；`finish_request_completed`/`finish_request_failed` 构造 `UsageDelta{response_bytes/errors, complete_in_flight:true}` 并 `apply_*_delta`；`finish_sse_completed`/`finish_sse_aborted` 仅 `complete_in_flight:true` + 错误已在 target_outcome 归属。测试 `ctx_completion_after_snapshot_reinserts_rows_in_new_period_without_mutating_old_snapshot`、`ctx_tokens_attribute_interleaved_completions_to_their_own_ip_and_path_rows` 运行 ok。
- **target/SSE per-IP errors 防重**：`TargetErrorCredit { request_id: Option<u64>, per_ip_path_counted: bool }`（L1059-1066）；`finish_target_outcome`（L2389-2448）对 Failed/Aborted 记 `errors["target"]`+`target.failures` 并调用 `credit_target_failure`（L2451-2468）：tracked ctx 时按 ctx.ip_key/path_key `apply_*_delta(errors:1)` 并置 `per_ip_path_counted=true`，登记 credit；`finish_request_failed`（L2035-2085）`category=="target"` 时按 `ctx.id` 消费 credit：`already_counted` 则跳过全局错误、`already_per_ip` 则跳过 per-IP/path，否则补计；`sse_aborted` 本身不增加 errors；非故障类 `"method"`/`"body.too_large"`/`"limit.concurrent"`/`"no_client"`/`"downstream_closed"` 不计 errors（`ERROR_CATEGORIES` 判定）。测试 `ctx_target_error_credits_match_request_id_when_outcomes_and_terminals_interleave`、`sse_aborted_with_target_outcome_aborted_counts_target_error_once_per_ip_and_path`、`sse_aborted_without_target_failure_does_not_invent_errors`、`legacy_target_outcome_aborted_then_sse_aborted_matches_ctx_error_attribution`、`target_failures_count_exactly_one_error_even_with_target_outcome_and_request_failed`、`proxy_rejections_fail_requests_without_counting_errors_or_target` 均 ok。
- **结论**：t38 F-01 修复在 t49 快照保持有效，无回归；测试覆盖交错完成、跨周期旧快照不变、target credit 按 request_id 匹配、SSE per-IP 防重；**closed**。

### 2.5 t38 F-02/F-03 复核（medium/low，closed）

- **F-02（禁用/恢复结构状态）**：`finish_request_completed`（L1966-1990）、`finish_request_failed`（L2043-2090）、`finish_sse_completed`（L2179-2201）、`finish_sse_aborted`（L2232+）在 `enabled=false` 时跳过采集项（completed/failed/status/bucket/latency/errors 等），但仍 `decrement_in_flight`/`decrement_global_in_flight`、清理 target credit、按 ctx 调用 `apply_*_delta(complete_in_flight:true)` 做 per-IP/path in_flight saturating 递减；untracked ctx 首行直接 return（即使 re-enable 后仍 no-op——ctx 自带 tracked=false）；`take_active_by_id` 移除 active；`tunnel_closed` 禁用期按 `closes < opens` 配对（沿用 t41/t42 实现，本轮未改）。测试 `untracked_ctx_from_disabled_admission_is_noop_even_after_re_enable`、`legacy_disabled_completions_reconcile_state_and_next_legacy_request_is_attributed_correctly`、`disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements`、`disabled_metrics_ignore_all_events_until_enabled_again`、`service_hot_disable_and_reenable_keeps_counters_and_skips_disabled_traffic`、`service_starts_disabled_and_interval_change_via_notify_reschedules_next_tick` 均 ok；文档 architecture.md L821 与代码一致。**closed**。
- **F-03（written/lastWriteMs 口径）**：`src/store.rs` 模块文档 L18-21 明确 `storage.written` 只统计成功提交的真实实例快照（`instance_id IS NOT NULL`，每实例每周期计 1）；`system` 伪实例行（`instance_id=NULL`，仍写库）与仅全局 usage 行事务不计；`lastWriteMs` 为最近成功提交的单个事务/chunk 耗时毫秒数（>16 快照分批取最后成功 chunk；失败事务不覆盖保持旧值）。实现 `record_chunk_success`（L692-702）：仅当 `written_instances>0` 才 `written.fetch_add`；`last_write_ms.store(elapsed_ms)` 仅在成功提交后调用（失败路径不调用）；`write_chunk` 返回仅 `instance_id.is_some()` 的真实实例数（t42 已核，本轮 store.rs 哈希未变 `55cc5891…`）。store 契约 11 项全过：`written_counts_only_real_instance_snapshots_and_ignores_system_pseudo_instance_rows`、`partial_chunk_failure_counts_only_committed_real_snapshots_and_reports_failure`、`last_write_ms_and_written_follow_last_successful_chunk_semantics`、`failed_batch_does_not_overwrite_last_write_ms_or_written`、`batches_larger_than_sixteen_snapshots_are_chunked_and_counted`、`unwritable_database_is_isolated_and_recovers_on_next_batch`、`queue_full_drops_batches_without_blocking_and_counts_dropped`、`schema_tables_views_and_written_rows_match_contract`、`retention_cleanup_removes_old_rows_in_all_four_tables_direct_and_via_writer`、`history_and_trend_queries_cover_ranges_buckets_and_instance_filter`、`history_and_trends_degrade_to_empty_when_database_file_is_missing_or_corrupt`。`api-contract.md` L507 与 `architecture.md` L881 同步口径一致。**closed**。

### 2.6 t42 F-01 low 复核（closed）：RawIps/RawPaths::is_empty 全零判断、无零占位、R-105 沿用

- **实现**（`src/registry.rs`，`source-read-01.txt`）：
  - `IpUsage::is_zero`（L941-948）检查 requests/blocked/request_bytes/response_bytes/errors/in_flight 全部为 0；`PathUsage::is_zero`（L970-976）检查 requests/request_bytes/response_bytes/errors/in_flight 全为 0。
  - `RawIps::is_empty`（L993-1001）= `self.overflow.is_zero() && self.map.values().all(IpUsage::is_zero)`；`RawPaths::is_empty`（L1017-1021）= `self.overflow.is_zero() && self.map.values().all(PathUsage::is_zero)`；why 文档明确跨周期零字节终态/禁用期结构回收可能留下零值条目，仅 `map.is_empty()` 会误判有数据而抑制 R-105 沿用。
  - `UsageDelta` 文档 L1068-1075 + `apply_ip_delta`/`apply_path_delta` L1102-1134：`has_measurements = delta.request_bytes != 0 || delta.response_bytes != 0 || delta.errors != 0`；`IpKey::Address`/`PathKey::Path` 缺失键仅当 `has_measurements` 时 `entry().or_default()` 插入并应用；否则仅 `get_mut` 已存在键做 in_flight 递减（缺失键不插全零占位行）；Overflow 仍就地更新；`apply_ip_usage_delta`/`apply_path_usage_delta` L1084-1100 用 saturating_add / saturating_sub(1).max(0)。`finalize_ips` L1136+ 过滤 `!usage.is_zero()` 行。
- **新测试实际运行通过**：`zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows`（`tests/registry_attribution.rs` L770-933）为 registry_attribution 10 passed 之一（ok 已核对）。断言审阅：
  - 五类零字节终态逐一独立验证（`ZeroDeltaTerminal` L781-786/789-793）：`Completed204`、`Head200ZeroBytes`（HEAD/200 零字节）、`NonFaultFailed405`（非故障 failed(405) 零字节）、`SseCompletedZeroBytes`（SSE completed 零 bytes/events）、`SseAbortedZeroBytes`（SSE aborted 零 bytes/events）。
  - 每类独立 `Metrics`：首周期基线 `http.requests=1`、`requests.inFlight=1`、IP `10.0.0.7` 行（requests=1, request_bytes/response_bytes/errors/in_flight 均为基线值）、path `/zero` requests=1、`ips_from_previous_period=false`/`paths_from_previous_period=false`（L799-816）。
  - 快照换表后仅触发一次对应零字节终态 → 第二周期：`global.ips_from_previous_period=true`、`paths_from_previous_period=true`、`global.ips == baseline.global.ips`、`global.paths == baseline.global.paths`、per-instance 同样等于基线且 `*_from_previous_period=true`；沿用行保留基线历史冻结值 `requests=1, in_flight=1`（明确注释为 frozen historical snapshot），同时实时 `gauges["requests.inFlight"] == 0`；totals/deltas 正确：`http.requests=1`、`http.responseBytes=0`、`errors=0`，deltas `http.requests/http.responseBytes/errors=0`；按终态类型断言 completed/failed、SSE started/completed/aborted/events、status class 2xx/4xx 等（L842-911）。
  - 第三周期再无事件（L915-931）：仍等于基线 Top 行且 fromPrevious=true，且所有 `DELTA_KEYS` 为 0 → 证明 `previous_*` 未被零表覆盖。
- **禁用/legacy 测试更新**：`disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements`（L432-611）与 `legacy_disabled_completions_reconcile_state_and_next_legacy_request_is_attributed_correctly` 更新为：禁用期纯结构回收无测量增量 → re-enable 后沿用基线 Top 行且 `ips/pathsFromPreviousPeriod=true`、`previous_*` 不被零表覆盖；沿用行保留基线 inFlight=1 而实时 gauges=0；全部实际运行 ok。原 `empty_period_reuses_previous_non_empty_rows_and_new_period_replaces_them` 等沿用语义测试保持通过；无回归（51 passed）。
- **文档同步**：`architecture.md` L821（禁用/恢复与结构状态）与 `api-contract.md` L505（`ipsFromPreviousPeriod/pathsFromPreviousPeriod`：本周期无新数据且存在最近非空快照时为 true 并沿用该快照）、`api-contract.md` L507（storage 口径）、`architecture.md` L881（storage 口径）、`wbs-wave2.md` L177/L200（RequestCtx/*_ctx 强制约定、禁用/跨周期/storage 语义）——与本轮实现/测试一致；R-105 沿用已在 requirements 原语义，TSE 未改任何文档/实现。
- **结论**：t42 F-01 low **关闭（closed）**；t38 F-01/F-02/F-03 关闭结论保持；**无回归**。

### 2.7 代码质量、错误类型化与范围抽查

- **生产源码静态扫描**（排除 `#[cfg(test)]` 之后测试模块与注释；`static-scan.txt`）：`lib.rs` 28 生产行（`#![forbid(unsafe_code)]` 命中为属性本身，非 unsafe 块）、`registry.rs` 3,092 生产行（cfg(test) L3093 起，总 3,197）、`service.rs` 401（cfg(test) L402/417）、`snapshot.rs` 285（无 cfg(test)）、`store.rs` 984（cfg(test) L985/1024）：
  - `TODO|FIXME|todo!(|unimplemented!(|dbg!(|println!(|eprintln!(` 生产命中 **0**；
  - `.unwrap()/.expect(/panic!(` 生产命中 **0**；
  - `#[allow…]` 仅 `registry.rs:2847` 一处 `#[allow(clippy::too_many_arguments)]`，前两行明确 why（“内部函数一次接收构建上下文；拆成参数结构体反而会让调用点更冗长，故仅在此处局部放行”），属 t41/t42 已审的原有合理豁免；无新增 `#[allow]`；
  - 非注释 `unsafe` 生产 0；`#![forbid(unsafe_code)]` + `#![warn(missing_docs)]` 在 `lib.rs` 均存在。
  - 测试文件：`registry_attribution.rs` 933 行 10 个 `#[test]`、`registry_contract.rs` 1,115 行 20 个、`service_contract.rs` 459 行 3 个（tokio 异步测试）、`store_contract.rs` 1,068 行 11 个；各文件 `#[ignore]` 0、TODO/FIXME 0。
- **可读性/错误类型化/注释**：`RequestCtx` 字段/方法文档、`TargetErrorCredit`/`UsageDelta`/`apply_*_delta`/`RawIps::is_empty`/`RawPaths::is_empty`/`record_chunk_success` 均有明确 why 注释；模块头（registry/store/architecture）说明不变量与口径；错误类型（R-105 等）与测试断言具体数值（非自证）；本轮仅 t49 两文件局部修复，其余 8 文件哈希与 t42 一致；公共 API 文档经 `RUSTDOCFLAGS=-D warnings` 通过。
- **范围/秘密**：TSE 仅写 `docs/reviews/`；`crates/httpx-metrics/**` 10 文件、`Cargo.lock`、根 `Cargo.toml`、`origin` 均未改（attempt 2 post-snapshot 10/10 一致）；验证仅产生 `target/` 构建/文档产物；无测试/生产敏感字面量新增；未改 requirements/WBS/architecture/api-contract。

### 2.8 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。WP-04 `httpx-metrics` TSE 验证通过（签 2）；t38 F-01/F-02/F-03、t42 F-01 low 全部验证 **closed**；无回归。
- **O-1（观察项，非阻断）**：共享 `Cargo.lock` 当前 40,435 B/174 包/`b1bca537…`（mtime 01:22:08），与 t50 记录时 36,039 B/157 包/`02ca1b59…` 不同——因 t50 之后其他并行 WP 引入依赖变化；不在 WP-04 10 文件快照内；WP-04 `Cargo.toml` 未变（998 B `dcf4bfd8…`）、10 文件哈希全部保持 t50 值；TSE 未手改锁文件。建议 PM 在签署时以“10 文件快照 + t50 记录锁上下文”为准；锁文件后续由最终集成统一核对。
- **O-2（观察项，非阻断；SE t42/t50 已记录）**：① R-105 沿用行保留基线快照时刻的历史冻结 inFlight（如 1），而实时 `gauges.requests.inFlight` 已为 0（测试注释明确区分“沿用行语义”与“gauge 语义”，SE 已认可）；② 跨周期同键并发 inFlight 的 saturating 近似（旧请求完成可能递减新周期同 IP/path 新请求的 per-IP inFlight；全局 inFlight 仍准确）；③ `false→true` 旧快照语义/latest 立即 enabled=true 而新快照待下一 tick、`collect_aux` 同步查询、分块部分成功、close 窄竞态等 t42/t50 观察项保持非阻断、不属 t49 修复范围。本轮未发现新问题。
- **O-3（观察项，非阻断）**：attempt 2 的 `test -p httpx-metrics` 运行期间出现 3 次 `Blocking waiting for file lock on package cache`（并行 cargo 活动），Finished 10.50s、总 71.9s，最终 exit 0、51 passed、无 warning/error；attempt 1（01:30）同快照运行 13.7s、51 passed 全过。仅运行时长/锁等待差异，不影响结果。
- **O-4（观察项，非阻断）**：review-log 中他人 t50 变更记录行存在既有 7 列格式问题（非 t52 引入、未改）；t52 行/条目格式正确。

### 2.9 证据索引（`new/docs/reviews/evidence/t52-wp04/`）

- 快照/范围：`snapshot-sha256.txt`（10 文件 SHA-256/大小/mtime + shared Cargo.lock 上下文，attempt 2 刷新于 08:18）、`post-snapshot.txt`（08:22:14 10/10 未变）、`final-check.txt`、`origin-before.txt`、`origin-after.txt`。
- 命令（attempt 2 新鲜运行）：`results.txt`；`01-test.stdout.log`（81 行）/ `.stderr.log`（10 行）；`02-check-all-targets.*`；`03-fmt-all.*`；`04-clippy.*`；`05-doc.*`；`attempt2-analysis.txt`。
- 代码/测试/文档阅读与静态分析：`analysis.txt`、`static-scan.txt`、`static-scan-console.txt`、`source-read-01.txt`（registry L925-1140 + store 文档/record_chunk_success）、`source-read-02.txt`（RequestCtx/request_admitted/request_completed_ctx/target_outcome_ctx/credit_target_failure）、`source-read-03.txt`（request_failed_ctx/sse_completed_ctx/sse_aborted_ctx）、`source-read-zero-test.txt`（新零字节终态测试全文）、`test-review.txt`（关键断言 + 全部 51 个通过测试名）、`docs-sync-check.txt`、`docs-sync-snippets.txt`（architecture/api-contract/WBS 同步段）。

## 3. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t49）+ 历史修复（t41/t42）+ SE review pass（t50 round 3，[`wp04-httpx-metrics-r3.md`](wp04-httpx-metrics-r3.md)）+ TSE 验证 passed（本记录 §2，t52 attempt 2）；10 个 WP-04 文件与 t50 记录哈希一致、无 t50 后未复审改动；attempt 2 新鲜复跑 test 51 passed + 0 doctest、check/fmt --all/clippy/doc exit 0；F-01 low（R-105 沿用）及 t38 F-01/F-02/F-03 关闭复核通过；生产源码无 TODO/占位/unwrap/expect/panic/unsafe（仅原有合理 allow）；origin 未改；O-1 共享 Cargo.lock 变化、O-2 既有观察、O-3 锁等待非阻断 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 08:25 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：10 项文件当前 SHA-256 与字节数 `10/10` 与 `evidence/t52-wp04/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-04 状态已同步。O-1 共享 Cargo.lock 变化属其他并行 WP（t50 时 36,039B/02ca1b59 → 当前 40,435B/b1bca537），不在 10 文件签署快照内，最终集成时统一核对；O-2/O-3/O-4 为非阻断观察。本次签署仅对上述 10 项快照有效。 |

## 4. Gate 结论

- **overall：PASSED（三签齐全，WP-04 正式通过，2026-12-21 08:25 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t50 round 3）+ TSE `passed`（t52）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改；t38 F-01/F-02/F-03 与 t42 F-01 low 全部 closed；O-1 共享锁变化、O-2/O-3/O-4 为非阻断观察。WP-04 仅覆盖指标库 WP 门禁，不代表 `httpx-server`/`httpx-proxy`/`httpx-tunnel` 调用方集成正确性、任何 R-xx、R-161 或最终验收通过。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；t38 F-01/F-02/F-03、t42 F-01 low 均 closed；O-1/O-2/O-3/O-4 非阻断观察）；后续：PM 最终签署（签 3）→ WP-04 达成。
- 本记录仅覆盖 WP-04 `httpx-metrics`（指标注册表/快照/调度/SQLite 历史库）的 WP 门禁；不代表 `httpx-server`/`httpx-proxy`/`httpx-tunnel` 集成埋点调用正确性、任何 R-xx 或最终验收通过（WP-05/06/07 调用方须按 architecture/WBS 使用 `*_ctx`，属各 WP 验证范围）。

*WP-04 `httpx-metrics` 三签记录 · SE（签 1：pass，t50 round 3）· TSE（签 2：passed，t52 attempt 2）· PM（签 3：approved，2026-12-21 08:25 +08:00）*
