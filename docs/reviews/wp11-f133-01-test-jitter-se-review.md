# WP-11 F-133-01 metrics 回归测试 3→1 段抖动容差修复（t134）SE 独立复审（t135）

> t134（backend-control2，仅改 `crates/httpx-metrics/tests/service_contract.rs`）对 SE t133 finding F-133-01（metrics 热更新回归测试 3→1 段负载偶发失败）的修复复审；关闭 F-133-01 → F-129-01 → t129 产品修复 closed 的最终 SE 门禁。

| 项目 | 内容 |
|---|---|
| 评审任务 | `t135`（SE 独立复审；attempt 2，评审人 `se2`；attempt 1 已重派，以 attempt 2 记录为准） |
| 评审对象 | t134（completed 00:30:15；attempt 2；changedPaths 仅 `new/crates/httpx-metrics/tests/service_contract.rs`：**25,610B / SHA-256 `0c8a845f8a889ffc042e4af5946bc8f518c06328dfa8a49fc291671ede1f598c`**，mtime 00:04:12） |
| 依据 | SE t133 报告 `docs/reviews/wp11-f129-01-flaky-test-se-review.md`（28,105B / `1AC5F0139908CA8D21D32A2B3E1526506EFB37D48C0FFEEA3DAF74E0D2790B2F`；F-133-01 medium；D03/D04/D05 产品修复 closed）；t132 基线 `service_contract.rs` 24,498B/`bdec7d75…`；产品 `httpx-metrics/src/service.rs` 20,374B/`fa261b26…`；captain 修订后的验收口径（不运行 `test --workspace` 运行时以避防火墙弹窗；改以 `test --workspace --no-run` 全量编译 + `test -p httpx-metrics` 实跑 + SE t133 在 t132 快照上的独立全仓运行时基线 355 passed 引用） |
| 评审日期 | 2026-12-22（00:30–01:05 +08:00） |
| **结论** | **`pass`（SE 签 1 通过）**：**F-133-01 closed → F-129-01 closed → t129 的 D03/D04/D05 产品修复可合并 closed**，无未解决 blocker/high/medium（仅 2 项 low/info 残余观察，非阻断）。t134 仅改测试文件；3→1 段 cadence 采用**有界容差 `1..=4` + 注释理由**（方案 A），两处等待上限 2500→4000ms 仅为容忍调度抖动；**全部 D05 行为断言保留**；无 ignore/retry/sleep 掩盖。SE 在冻结的 t134 定稿快照上独立复验：**串行 50 次 + 并行负载 2 burners 20 次 + 重负载 6 burners 15 次 = 85/85 全部 exit0，0 失败**；`test -p httpx-metrics` 52 passed；`test --workspace --no-run` exit0（仅编译 29 Executable/0 运行）；check/fmt/clippy/doc 全 exit0、0 warning。可进入 PM 统一重建 release/新最终候选版本、恢复 QA 全量复测与 TSE/Java/Docker 收尾。 |
| 写入范围 | SE 仅写 `docs/reviews/**`：新增本记录、`review-log.md` 仅追加。未改代码/测试/契约/配置/脚本/release/origin；未运行 `build --release`/`smoke`/`verify`，**未运行 `test --workspace` 运行时**（防火墙安全口径）。 |
| 不代签 | 不代签 QA 复测、TSE 验证、PM 最终签署/最终验收。 |

---

## 1. 结论摘要

| 复核项 | 结论 |
|---|---|
| 范围：t134 仅改 `crates/httpx-metrics/tests/service_contract.rs`；产品 `httpx-metrics/src/service.rs` 未变（仍 `fa261b26…`）；其它源码/测试/README/QA tests/common/fixtures/acceptance/契约/scripts/根 Cargo.toml·lock/web/release/origin 未改；旧 release `c280…`/`7a05…` 未被覆盖 | **通过**：t132→t134 crate manifest（96→96）**仅此 1 文件变化**（24,498B/`bdec7d75…` → 25,610B/`0c8a845f…`）；diff vs t132 **+14/−5**，全部在测试 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 的 3→1 段（L538–585）；产品与其余 95 个 crate 文件逐字节不变；README 42,956B/`16b6ac66…`、根 Cargo `e9e5cf77…`/`533503b7…`、scripts、`web/out`、QA tests（最新 mtime ≤20:10:07）、契约六件套哈希不变；旧 RC `c280…`/`7a05…` 未覆盖；origin clean `d64ae14…`。 |
| F-133-01 关闭：3→1 段 cadence 判定新写法（方案 A 有界容差 + 注释或方案 B 多 tick/单调时钟）；保留全部 D05 断言；未删除/放宽产品语义断言（仅 cadence 抖动容差并说明）；无 ignore/retry/sleep 掩盖 | **通过（closed）**：`step1` 断言 `(1..=2)` → **`(1..=4)`** 并附 5 行注释（≥1 无同秒重复/倒退；≤4 秒级有界未停滞；3→1 的 D05 行为由 `reported_one`≤1.5s、`react_elapsed<1500ms`、`interval_seconds()==1` 与“刷新后 tick 必到来”严格保证）；3→1 段两处 `wait_until_async(2500ms)` → **4000ms**（仅等待上限）+ 3 行注释；1→3 段（t132 修正）与全部 D05 断言原样保留；无新增 sleep（唯一 `sleep(300ms)` 为既有 disable/re-enable 段）、无 ignore/retry、无断言删除。残余敏感度取舍见 §6 R-01（low/info，非阻断）。 |
| 独立稳定性复验：冻结 t134 快照上重复该测试 ≥50 次（建议含并行负载）全部通过 | **通过**：**串行 50/50**（exit0；iter1 冷编译 115.39s；iters 2–50 墙钟 10.31–10.88s avg 10.46s；测试本体 9.65–9.77s avg 9.71s）＋**负载组 A（2 个 CPU burners）20/20**（墙钟 10.54–11.14s avg 10.80s；测试本体 9.71–9.87s avg 9.77s）＋**重负载组 B（6 个 CPU burners，逻辑 CPU=8）15/15**（墙钟 12.02–13.48s avg 12.69s；测试本体 10.07–10.53s avg 10.34s，较串行 +0.63s，证实存在真实调度争用）→ **合计 85/85 全部 exit0，0 失败、0 忽略**。 |
| 完整 debug 门禁 | **通过（按修订后的安全口径）**：`test -p httpx-metrics` exit0 24.6s → **52 passed**（含该测试 `ok` 9.74s）；`test --workspace --no-run` exit0 237.4s → 149 Compiling / 29 Executable / **0 个 `running N tests`、0 个 `test result:`**（仅编译，未执行任何测试、未启动 server、未绑端口）；`check --workspace --all-targets` exit0 113.9s（0 warning/error）；`fmt --all -- --check` exit0 5.4s；`clippy --workspace --all-targets -- -D warnings` exit0 19.6s（0 warning/error）；`RUSTDOCFLAGS=-D warnings doc --workspace --no-deps` exit0 60.1s（0 warning/error）。**`test --workspace` 运行时本轮未执行**（captain 转达用户防火墙要求），以 `--no-run` 全量编译 + SE t133 在 t132 快照上的独立全仓运行时基线 355 passed 引用（依据见 §5）。 |
| 关闭链 | **F-133-01 closed（SE 侧）→ F-129-01 closed → t129 的 D03/D04/D05 产品修复可合并 closed**（t128/t130/t132/t134 均未改产品代码；D05 `service.rs` 仍 `fa261b26…`；本轮 `test -p httpx-metrics` 52 passed）。下一步由 PM 统一重建 release、冻结新最终候选版本，恢复 QA 全量复测与 TSE/Java/Docker 收尾；SE 不代签。 |

---

## 2. 材料、哈希与变更范围

### 2.1 t134 变更（唯一文件）

| 文件 | t134 定稿 | 相对 t132 基线 | 变化 |
|---|---|---|---|
| `crates/httpx-metrics/tests/service_contract.rs` | **25,610 B / `0c8a845f8a889ffc042e4af5946bc8f518c06328dfa8a49fc291671ede1f598c`** / mtime 00:04:12 | t132：24,498B / `bdec7d7553ed73ecfbc5b60e0acfe7c18f7ccc0c630ced66b976412651e0f4cd`；t128 基线：23,878B / `ff2ae42b…` | **+14/−5**（`git diff --no-index` t132→t134，全部位于测试 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 的 3→1 段 L538–585） |

**逐行 diff 复核（t132 → t134，全部 hunk）**：
1. L538–539：3→1 段注释更新为「notify 后立即报告 intervalSeconds=1（`reported_one` / `react_elapsed<1500ms` / `interval_seconds()==1` 严格验证 ≤2s 生效）；后续 tick 仍须到来且保持秒级有界 cadence」。
2. L557–559：新增 3 行注释——两处等待上限取 4000ms 仅宽容等待、不改变任何断言；旧 3s 节奏若未替换仍会被 `reported_one`（≤1.5s 内报告 intervalSeconds==1）及「刷新后 tick 到来」捕获。
3. L561–567：`wait_until_async(Duration::from_millis(2500), || latest.ts > ts_after_change)` → **4000ms**（第一个等待）。
4. L569–575：`wait_until_async(Duration::from_millis(2500), || latest.ts > ts1_first)` → **4000ms**（第二个等待）。
5. L577–581：新增 5 行注释——epoch 秒差在负载下会被放大（reporter `sleep_until` 迟触发或测试任务被 CPU 争用延迟，可跨 2–3 个 1s tick；SE t133 在并行负载下观测到 step1=3；产品实际按 1s 正常推进）；故用有界容差：**≥1 保证无同秒重复/倒退 tick，≤4 保证仍按秒级推进、未停滞**；D05 的 3→1 行为覆盖由 `reported_one`（≤1.5s 内 intervalSeconds==1）、`react_elapsed<1500ms`、`interval_seconds()==1` 与「刷新后下一 tick 必到来」严格保证。
6. L582–585：`assert!((1..=2).contains(&step1), "ts step at interval=1 must be ~1s, got {step1}")` → **`assert!((1..=4).contains(&step1), "ts step at interval=1 must be ≈1s (bounded under CI/parallel-build jitter), got {step1}")`**。

**无其它改动**：diff 中无新增/删除其它行（+14：5 行注释扩写/新增与断言 3 行；−5：旧注释 2 行、2500ms 2 行、断言 3 行中相应替换）；1→3 段（t132 修正 L469–536）、disable/re-enable 段（L589–619）、shutdown 断言（L621–624）均逐字未改；无 `#[ignore]`、无重试循环、无新增 `sleep`、无断言删除（唯一 `tokio::time::sleep(Duration::from_millis(300))` 在 L601，为 t128 起既有 disable→re-enable 间隔）。

### 2.2 未改/对照（评审开始与结束时均核对）

- **crate 清单对照**（SE 保存的 t132 快照 manifest 96 文件 `d91c2f97…` vs t134 快照 manifest 96 文件 `72583d51…`，按 size+SHA-256）：**新增 0、删除 0、变更 1** = `crates\httpx-metrics\tests\service_contract.rs`（24,498→25,610）；其余 95 个 crate 文件逐字节不变——含产品 `httpx-metrics/src/service.rs` 20,374B/`fa261b26cf71b2bac7f97b4abd1f58a7c5c22764baed223aead458349ebc4f67`，以及 t124/t128/t130 相关全部源码与测试。
- **README**：42,956B/`16b6ac66def87fcaaceeb3ee764190e1614b461127c3157480140fc9cf5327ea`（t130 定稿）未改。
- **根 Cargo**：`Cargo.toml` 4,214B/`e9e5cf77…`；`Cargo.lock` 56,651B/`533503b7…`；`scripts/cargo.ps1` 4,287B（12-20）——未改。`web/out` 65 文件（最新 09:25:51）未改。
- **QA tests/基础设施**：`tests/e2e/auth` 最新 20:10:07、`config` 17:31、`proxy` 19:11、`tests/common` 12-20 22:59、`tests/fixtures` 12-20 23:46、`tests/acceptance` 17:24——未改。`crates` 下 00:05 之后无新改动（t134 最后一次编辑 00:04:12）。
- **契约**：`requirements.md` 270,788B/`71f94d6b…`；`api-contract.md` 52,911B/`4f575a2c…`；`protocol.md` 54,305B/`c8901646…`；`architecture.md` 191,772B/`1cc6d52f…`；`config.md` 45,315B/`7facb26c…`；`test-plan.md` 403,598B/`e4c7b1d7…`——均未改。
- **旧 RC**：`target/release/httpx-server.exe` 9,878,528B/15:09:25/`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；`httpx-client.exe` 5,801,984B/13:10:34/`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`——**未覆盖**。
- **origin**：`git status --short` 空，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（clean）。
- t134 的 `changedPaths`（team 任务记录）仅 `new/crates/httpx-metrics/tests/service_contract.rs`；t134 报告称未改他处，与 SE 的 manifest/diff 独立核对一致。t134 attempt 1 被重派后以 attempt 2 完成（completed 00:30:15），最终文件哈希与 attempt-1 后的通知一致（`0c8a845f…`，00:04:12 后未再编辑）。

---

## 3. F-133-01 修复复核

### 3.1 原缺陷回顾（SE t133 实测）

t132 修复后，测试 3→1 段（t132 代码 L538–578）保留 `step1 = latest.ts − ts1_first` 并断言 `(1..=2).contains(&step1)`。SE t133 在 t132 快照上独立串行重复 50 次：**49 次 exit0、1 次 exit101**——iter 9（23:40:59，墙钟 12.45s）`panicked at crates\httpx-metrics\tests\service_contract.rs:573:5: ts step at interval=1 must be ~1s, got 3`（test finished in 11.06s vs 正常 9.64–9.83s）。原因是 `ts` 为整秒截断的 epoch-second，负载下 reporter `sleep_until(next_tick)` 迟触发或测试任务被争用延迟 ≥1s，可使相邻两次观察的 epoch-second 差变为 3；同轮 `reported_one`（`interval_seconds==1` 且 `api_value()["intervalSeconds"]==1` 于 ≤1500ms）已通过，产品行为正确。t133 的 requiredFix 给出方案 A（有界放宽 `step1` 至 `1..=4` 并注释；必要时两处 2500ms 等待略增至 3500–4000ms）或方案 B（多 tick 统计/单调时钟）。

### 3.2 t134 修正（方案 A）复核

- **有界且注释充分**：`(1..=4)`：`≥1` 保证不发生同秒重复/倒退 tick；`≤4` 保证仍为秒级有界推进、未停滞。注释（L577–581）明确记录动机（SE t133 step1=3 的负载观测、产品实际 1s 正常推进）与 D05 行为覆盖的严格来源，非无条件放宽。
- **等待上限 2500→4000ms**：仅增大 `wait_until_async` 的等待超时，使容忍的 tick 延迟与 `step1≤4` 的容差自洽；断言文本/区间（`interval_seconds()==1`、`totals==1` 等）未变；注释 L557–559 说明仅宽容等待、旧 3s 节奏仍由 `reported_one`（≤1.5s）及「刷新后 tick 到来」捕获。
- **全部 D05 行为断言原样保留**（SE 逐项核对 t134 定稿）：
  - 1→3 段：`reported_three`（`latest.interval_seconds==3` 且 `api_value(None)["enabled"]==true && ["intervalSeconds"]==3`，1500ms 等待，L479–490）；`react_elapsed < 1500ms`（L491–494）；`service.interval_seconds()==3`（L495）；`totals[http.requests]==1`（L496）；`tick_wait_started`/`ts_after_refresh`（L502–503）；`wait_until_async(5400ms, ts>ts_after_refresh)`（L505–508）；`first_tick_elapsed>=2400ms`（L511–514）与 `<=5200ms`（L515–518）；`after_slow_tick.interval_seconds==3`（L520）；`ts3 > ts_after_refresh`（L522）；第二 tick 到来（L524–530）；`step3 ∈ 2..=4s`（L531–535）；`totals==1`（L536）。
  - 3→1 段：`reported_one`（`latest.interval_seconds==1` 且 `api_value(None)["intervalSeconds"]==1`，1500ms 等待，L543–554）；`to_one_at.elapsed() < 1500ms`（L555）；`service.interval_seconds()==1`（L556）；`ts_after_change`（L560）；第一次 tick 到来（L561–567，4000ms 等待，仅上限调整）；`ts1_first`（L568）；第二次 tick 到来（L569–575，4000ms）；`step1` 断言 `(1..=4)`（L576–585，仅容差调整）；`interval_seconds==1`（L586）；`totals==1`（L587）。
  - disable/re-enable 段（未改）：`enabled==false` 且无 `totals` ≤1.5s（L590–600）；既有 `sleep(300ms)`（L601）；re-enable 后 `enabled==true && totals存在 && totals[http.requests]==1 && intervalSeconds==1` ≤1.5s（L602–616）；`interval_seconds==1`（L617）；`totals==1`（L618）；`http.responseBytes==6`（L619）。
  - shutdown：`write_failures==0`、`dropped==0`（L621–624）。
- **非掩盖**：无 `#[ignore]`/`#[should_panic]`/重试封装/新增 sleep；断言未被删除或整体跳过；仅 cadence 的抖动容差与相应等待上限调整（正是 t133 §4.3 方案 A 的建议）。
- **回归敏感度取舍（R-01，low/info，非阻断）**：`step1≤4` + 4000ms 等待意味着 3→1 段对「旧 3s 节奏未被替换」这一假想回归不再能单独判失败（旧节奏的下一 tick 约 3s 会落入 4000ms 等待，且 `step1=3` 被接受）。但：① 同一 `next_tick = now + interval` 重排行为在 1→3 段被严格覆盖——若 notify 不重排，旧 1s 节奏的下一 tick 约 1s 即到，`first_tick_elapsed>=2400ms` 会失败；② D05 ≤2s 热更新由 `reported_one`（≤1.5s 内 `intervalSeconds==1` 于 latest 与 api_value）+ `to_one_at.elapsed()<1500ms` + `interval_seconds()==1` 严格保证；③ 3→1 后 tick 仍须在 4s 内到来且 `step1` 有界（不得停滞/倒退）；④ 该取舍为 SE t133 requiredFix 方案 A 明确许可。故判定**可接受、不阻断**；若未来需要更严的 1s cadence 回归覆盖，建议改为方案 B（连续多 tick 统计/单调时钟间隔阈值）。

**F-133-01 结论：closed（根因已按方案 A 处理、断言有界且注释充分、全部 D05 行为断言保留、无掩盖）。**

---

## 4. 独立稳定性复验（SE 在冻结 t134 定稿快照；85/85 全过）

**方法**：t134 完成（00:30:15）后，SE 于 00:32 冻结隔离快照 `D:\proxy\_se2_t135_verify\src`（crates 96 文件含 `service_contract.rs`=`0c8a845f…`/25,610B、`service.rs`=`fa261b26…`；Cargo/rust-toolchain/web/out/README；manifest `72583d51…`，与 t132 快照 manifest 仅差本测试文件）。仅 debug/offline；副本自有 `target`；先以 `cargo build`? 否——无需启动任何服务：仅编译 metrics 测试并执行。每轮独立进程、`--exact` 只运行该测试（日志确认 `running 1 test … 3 filtered out`）。跑完删除副本；全部日志在 `%TEMP%\se2-t135\verify-logs\`（96 文件）。

### 4.1 结果统计

| 组 | 命令/条件 | 轮次 | 通过 | 失败 | 墙钟耗时（每轮 cargo 命令） | 测试本体 `finished in` |
|---|---|---|---|---|---|---|
| 串行组 | `cargo test -p httpx-metrics --test service_contract --offline interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks -- --exact`，逐轮串行（无其它负载） | **50** | **50** | **0** | iter 1 = 115.39s（冷编译）；iters 2–50：**10.31–10.88s，avg 10.46s** | 9.65–9.77s，avg 9.71s |
| 负载组 A | 同上，并行 2 个 PowerShell CPU 忙循环（00:43:01–00:46:37） | **20** | **20** | **0** | 10.54–11.14s，avg 10.80s | 9.71–9.87s，avg 9.77s |
| 重负载组 B | 同上，并行 6 个 CPU 忙循环（逻辑 CPU=8；00:54:45–00:57:55，自限 420s 并显式停止） | **15** | **15** | **0** | 12.02–13.48s，avg 12.69s | **10.07–10.53s，avg 10.34s**（较串行 +0.63s，证实真实调度争用） |
| **合计** | | **85** | **85** | **0** | | |

- **0 次失败、0 次忽略**；所有日志无 `FAILED`/`panicked`/`test result: FAILED`。日志样例：`repeat-1.log`（5,924B，冷编译）、`repeat-50.log`（1,622B）、`load-1.log`、`heavy-1.log`（1,514B）。
- 对比 t133 在 t132 快照上的失败（iter 9，测试本体 11.06s，`step1=3`）：t134 修复后在重负载组 B（测试本体最高 10.53s，墙钟最高 13.48s）与所有组别中 **0 次失败**。
- 摘要文件（`%TEMP%\se2-t135\verify-logs\`）：`repeat-summary.txt` 2,125B/`497f6db1…`（start + 50 iter 全 exit=0 + end）；`load-summary.txt` 864B/`6df74aba…`（20/20 exit=0）；`heavy-summary.txt` 664B/`6d934f3c…`（15/15 exit=0）；`summary.txt` 735B/`f7f91efb…`。
- 说明：负载组的 CPU burners 为 SE 自建、自限时（420s）并在组末 `Stop-Process` 显式停止；未运行任何会启动 httpx-server/绑定端口的程序（无 t134 提及的 `cargo check` 并行；以纯 CPU 争用模拟负载，符合安全口径）。

---

## 5. 完整 debug 门禁（SE 独立，t134 定稿快照）

| 步骤 | 命令（workdir=快照根） | exit | 耗时 | 结果 |
|---|---|---|---|---|
| metrics 全量 | `cargo test -p httpx-metrics --offline` | 0 | 24.6s | **52 passed / 0 failed / 0 ignored**：7 + 10 + 20 + **service_contract 4**（含 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks ... ok`，9.74s）+ store_contract 11 + doc 0 |
| 工作区全量编译 | `cargo test --workspace --no-run --offline` | 0 | 237.4s | 仅编译：149 行 `Compiling`、**29 行 `Executable`**、`Finished test profile`；**`running N tests` 行数=0、`test result:` 行数=0** → 未执行任何测试、未启动 httpx-server、未绑定端口（日志 `test-workspace-no-run.log` 19,176B/`d5317b56…`） |
| check | `cargo check --workspace --all-targets --offline` | 0 | 113.9s | 0 warning / 0 error |
| fmt | `cargo fmt --all -- --check` | 0 | 5.4s | 无输出 |
| clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 0 | 19.6s | 0 warning / 0 error |
| doc | `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --offline` | 0 | 60.1s | 0 warning / 0 error |

**关于 `test --workspace` 运行时（安全口径说明）**：按 captain 转达的用户防火墙要求与修订后验收口径，本轮**未运行** `test --workspace` 运行时（该运行会执行 `qa_*`/`wp11_e2e` 等真实 e2e 并启动 `httpx-server`，可能触发防火墙弹窗）；本轮以 ① `test --workspace --no-run` 全量编译通过（29 个测试可执行目标，0 运行）；② 实跑 `test -p httpx-metrics` 52 passed（包含唯一变更的测试二进制全部 4 个 service_contract 及其他 metrics 测试）；③ 引用 SE t133 在 t132 快照上的独立全仓运行时基线（`test --workspace`：38 result 行、**355 passed / 0 failed / 0 ignored**，含 `QA_AUTH_D03_D04_D05_OK`、`F122_STARTUP_READY_FIELDS_OK`、`F120_ACCESS_OK`、`QA_PROXY_HOT_REALTIME_OK`）替代。其有效性依据：**t132→t134 的 96 文件 manifest 仅 `service_contract.rs` 1 文件变化**——产品代码（`httpx-metrics/src/service.rs` 等）与其它 95 个 crate 文件（含其余测试源码/测试断言）逐字节不变；唯一变更是 metrics 测试文件，其完整测试二进制本轮已以 `test -p httpx-metrics` 实跑 52 passed。故未重跑 workspace 运行时不引入未验证的产品/测试变更。未运行 `build --release`/`smoke`/`verify`。

**证据哈希（`%TEMP%\se2-t135\verify-logs\`）**：`summary.txt` 735B/`f7f91efbae03c2e357774a475f82da3f9543cc6e07e21f20a64ee042d862a99a`；`repeat-summary.txt` /`497f6db1635c5ed86c2a8284ca4fd921393357aa8c6395f85fdefdb62a6c6015`；`load-summary.txt` /`6df74aba7fb5159faa5aaf65f0828891f153101cbbf76f520c92237d4a965c19`；`heavy-summary.txt` /`6d934f3c8b5020a7ee7f8bd6227973723e545c6e0e7fa8596ddc6e3a65f4dd98`；`test-metrics.log` 12,510B/`c93b392c…`；`test-workspace-no-run.log` 19,176B/`d5317b56…`；`check-workspace-all-targets.log` 12,736B/`248228f7…`；`fmt-check.log` 0B/`e3b0c442…`；`clippy-workspace-all-targets.log` 2,482B/`72ae86ff…`；`doc-workspace-no-deps.log` 4,230B/`53188da1…`；`snapshot-manifest.txt` 10,838B/`72583d51…`。

---

## 6. 残余观察 / findings

**Findings：无 blocker / high / medium。** 以下 low/info 非阻断：

- **R-01（low/info，cadence 回归敏感度取舍）**：`step1` 容差 `1..=4` 与两处 4000ms 等待使 3→1 段无法单独区分「旧 3s 节奏未被替换」的假想回归（约 3s 的下一 tick 会落入 4000ms 等待，且 step1=3 被接受）。缓解：同一重排行为在 1→3 段由 `first_tick_elapsed>=2400ms` 严格检出（旧 1s 节奏约 1s 到达即失败）；D05 ≤2s 热更新由 `reported_one`/`react_elapsed<1500ms`/`interval_seconds()==1` 严格保证；3→1 后 tick 仍须在 4s 内到来且 `step1` 有界（不重复/倒退/停滞）；此取舍正是 SE t133 requiredFix 方案 A 所许可。非阻断。若需更严 cadence 回归，后续可改方案 B（连续多 tick 统计或单调时钟测量）。
- **R-02（info，负载强度）**：负载组 A（2 burners）增幅较小（测试本体 avg 9.71→9.77s）；重负载组 B（6 burners/8 逻辑 CPU）使测试本体 avg 9.71→10.34s（+0.63s）、墙钟 12.02–13.48s，仍 **15/15 通过**；t133 曾观测到 step1=3 的失败发生于墙钟 12.45s / 测试本体 11.06s 的负载水平，本轮重负载组已进入相近延迟区间（测试本体最高 10.53s、墙钟最高 13.48s）且全部通过。不能完全排除更极端负载下其它时序断言的极端偶发，但已显著超过 t133 的失败条件且留有余量（1..=4 可容纳至跨 3 个额外秒级 tick）。
- **R-03（info，firewall 安全口径）**：`test --workspace` 运行时本轮未执行（用户防火墙约束），以 `--no-run` 全量编译 + `test -p httpx-metrics` 实跑 + t133 在 t132 快照的独立 355 passed 运行时基线替代（产品与其它测试未变，仅 metrics 测试文件变）；若 PM 后续在授权窗口补跑全量运行时并通过，可作为额外确认，但非 SE 本轮通过的前置（已由 manifest 与 t133 基线覆盖）。
- **R-04（info）**：t134 报告“attempt 1 被重派后 attempt 2 完成”，最终文件 mtime 00:04:12 与两轮通知哈希一致（`0c8a845f…`），无二次改动；无 TODO。

---

## 7. 关闭链与后续门禁（不代签）

1. **F-133-01 closed（SE 侧）**：t134 按方案 A 修复 3→1 段 cadence 抖动容差（有界 `1..=4` + 注释；等待上限 2500→4000ms）；全部 D05 断言保留；无 ignore/retry/sleep；SE 独立 85/85 通过（50 串行 + 20 轻负载 + 15 重负载）；全门禁 exit0。
2. **F-129-01 closed → t129 产品修复 closed**：t129（D03/D04/D05）的产品修复自 t129 起已判定正确；t132 修复了 F-129-01 的直接失败模式（1→3 段基线）；t134 清除了同一测试 3→1 段的残余偶发（F-133-01）。t128/t130/t132/t134 均未改产品代码（`httpx-metrics/src/service.rs` 仍 `fa261b26…`；`instances/mod.rs`、`audit.rs`、`logging/store.rs`、服务端 e2e 等仍为 t130 定稿）；本轮 `test -p httpx-metrics` 52 passed；t133 workspace 轮 `QA_AUTH_D03_D04_D05_OK`、t131 轮 F-122-01 等回归保持。**t129 的 D03/D04/D05 可合并 closed**；t129 报告原文不改写，其 needs_revision 结论经 t133/t135 复审链关闭。
3. **PM**：统一重建 release、冻结新最终候选版本（不复用旧 `c280…/7a05…`）；恢复 QA 全量复测（qa-auth/qa-proxy 等）与 TSE 验证/Java/Docker 收尾；如后续在授权窗口补跑全量运行时，可按需补记。
4. **QA / TSE / PM**：QA 复测、TSE 独立验证与 Java 差分/Docker 收尾、PM 最终签署由相应角色完成；本记录仅 SE 签 1（通过），不代签。

---

## 8. 结论

**SE 独立复审结论（t135）：`pass`（SE 签 1 通过）。** t134 仅修改 `crates/httpx-metrics/tests/service_contract.rs`（25,610B/`0c8a845f…`；相对 t132 +14/−5，全部在 3→1 段：有界容差 `1..=4` + 注释、两处等待上限 2500→4000ms、注释补充；无 ignore/retry/sleep、无断言删除/弱化；全部 D05 行为断言保留）；产品代码与其它文件、旧 release、origin 均未动。SE 在冻结的 t134 定稿快照上独立复验：**串行 50/50、轻负载 20/20、重负载 15/15 = 85/85 全部通过（0 失败）**；`test -p httpx-metrics` 52 passed；`test --workspace --no-run` exit0（仅编译 29 目标、0 运行）；check/fmt/clippy `-D warnings`/doc `-D warnings` 全 exit0、0 warning。**F-133-01 closed → F-129-01 closed → t129 的 D03/D04/D05 产品修复可合并 closed**；无未解决 blocker/high/medium（R-01/R-02/R-03 low/info 残余观察非阻断）。可进入 PM 统一重建 release/新最终候选版本、恢复 QA 全量复测与 TSE/Java/Docker 收尾。SE 不代签 QA 复测、TSE 验证与 PM 最终验收。