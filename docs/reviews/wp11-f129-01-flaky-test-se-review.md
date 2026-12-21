# WP-11 F-129-01 测试确定性修复（t132）SE 独立复审（t133）

> t132（backend-control2，仅改 `crates/httpx-metrics/tests/service_contract.rs`）对 SE t129 finding F-129-01（metrics 热更新回归测试偶发失败）的修复复审；作为新 RC 重建前最终门禁之一。

| 项目 | 内容 |
|---|---|
| 评审任务 | `t133`（SE 独立复审；attempt 1，评审人 `se2`） |
| 评审对象 | t132（completed 23:28:50；attempt 1；changedPaths 仅 `new/crates/httpx-metrics/tests/service_contract.rs`：24,498B / SHA-256 `bdec7d7553ed73ecfbc5b60e0acfe7c18f7ccc0c630ced66b976412651e0f4cd`，mtime 23:03:14） |
| 依据 | SE t129 评审 `docs/reviews/wp11-qa-auth-defects-se-review.md`（44,119B / `70412738490D0EF32AC476BA774872B8D232DD1AFF6A2D68A5BDDB6137DE8D1D`；verdict needs_revision；F-129-01 medium；D03/D04/D05 产品修复正确、SE 侧 closed）；t128 的 D05 实现（`httpx-metrics/src/service.rs` 20,374B/`fa261b26…`） |
| 评审日期 | 2026-12-21–22（23:35–00:10 +08:00） |
| **结论** | **`needs_revision` / findings 退回（不签 pass）**：t132 对 **1→3 段**的根因修复**正确**（旧 `tick_before` 基线错误已消除；SE 50 次复跑**未再出现**原 `service_contract.rs`（旧 L507）失败；非弱化/非重试/非 sleep/非 ignore；范围仅该测试文件）。**但同一测试在 3→1 段仍有未消除的时序偶发失败**：SE 在冻结的 t132 定稿快照上**独立串行重复 50 次：49 次 exit0、1 次 exit101**——iter 9（23:40:59）失败于 **`service_contract.rs:573:5`：`ts step at interval=1 must be ~1s, got 3`**（test finished in 11.06s vs 正常 9.64–9.83s）。该断言位于 t132 **未改动**的 3→1 段（L538–578），在机器有并行构建/负载时对「连续 1s tick 的 epoch-second 差 ≤2」的容差过紧；产品行为正确（同一次运行中 `reported_one`/`intervalSeconds==1` ≤1.5s 已通过，失败仅发生在 cadence 断言），非产品回归。**F-133-01（medium，阻断）**：同一测试仍有偶发失败 → F-129-01 未完全关闭；验收要求的「重复 ≥30 次全部通过」未满足。全部单次门禁（metrics 52、workspace 355、check/fmt/clippy/doc）均 exit0 通过，但不能覆盖上述失败。 |

---

## 1. 结论摘要

| 复核项 | 结论 |
|---|---|
| 范围：仅改 `crates/httpx-metrics/tests/service_contract.rs`，未改产品/其它文件/QA tests/契约/scripts/root Cargo/web/release/origin | **通过**：t130→t132 crate manifest（96→96）**仅此 1 文件变化**（23,878B/`ff2ae42b…` → 24,498B/`bdec7d75…`）；`httpx-metrics/src/service.rs` 仍 `fa261b26…`（t128 定稿，产品代码未动）；README 42,956B/`16b6ac66…`（t130）、根 Cargo `e9e5cf77…`/`533503b7…`、`web/out`（65 文件）、`scripts`、`tests/**`（QA）、契约六件套哈希均未变；旧 RC `c280…/7a05…` 未覆盖；origin clean `d64ae14…`。 |
| 根因修复（1→3 段，原 F-129-01 失败点） | **通过**：删除旧 `tick_before`；在 `reported_three`（刷新快照已发布）后取 `ts_after_refresh = service.latest().ts` 与 `tick_wait_started`；等待 `latest.ts > ts_after_refresh`（timeout 5400ms）；`first_tick_elapsed = tick_wait_started.elapsed()`；断言 `≥2400ms`、`≤5200ms`、`interval_seconds==3`、`ts3 > ts_after_refresh` 均保留。diff 仅 **+11/−7**、限于 L469–523；无 ignore/retry/sleep 新增/断言删除。SE 50 次复跑该段 **0 失败**。 |
| 独立稳定性复验（≥30 次，建议 50 次，全部通过） | **未通过**：**50 次中 1 次失败（iter 9，exit101）**，`service_contract.rs:573:5` `ts step at interval=1 must be ~1s, got 3`（3→1 段，t132 未改动的断言）。49/50 通过。 |
| 全仓门禁（单次） | **通过**：`test -p httpx-metrics` 52 passed；`test --workspace` 355 passed（38 result 行）；check/fmt/clippy `-D warnings`/doc `-D warnings` 全 exit0、0 warning。 |
| F-129-01 / t129 状态 | **F-129-01 仍未完全关闭（needs_revision）**：原 L507 失败模式已修复且未复现；但同一测试仍有残余偶发（F-133-01 medium）。**t129 的 D03/D04/D05 产品修复保持 closed**（产品源码未变；本次 workspace 实跑 `QA_AUTH_D03_D04_D05_OK` 仍过）；待 F-133-01 修复并复验后，F-129-01 方可关闭，再合并进入新 RC 重建。 |

---

## 2. 材料、哈希与变更范围

### 2.1 t132 变更（唯一文件）

| 文件 | t132 定稿 | 相对 t130/t128 基线 | 说明 |
|---|---|---|---|
| `crates/httpx-metrics/tests/service_contract.rs` | 24,498 B / `bdec7d7553ed73ecfbc5b60e0acfe7c18f7ccc0c630ced66b976412651e0f4cd` / mtime 23:03:14 | t128 基线（t130 未改）23,878B / `ff2ae42ba4a97cfe1791967b3d8d7c8540f02e33172afeb47da272e165e6a9f6`；**+11/−7** | 仅测试 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 的 1→3 计时基线（见 §3） |

- **crate 清单对照**（SE 保存的 t130 定稿 manifest 96 文件 vs t132 定稿 manifest 96 文件，按 size+SHA-256）：**新增 0、删除 0、变更 1** = `crates\httpx-metrics\tests\service_contract.rs`（23,878→24,498）；其余 95 个 crate 文件逐字节不变（含 `httpx-metrics/src/service.rs` 20,374B/`fa261b26cf71b2bac7f97b4abd1f58a7c5c22764baed223aead458349ebc4f67`、`httpx-server/**` t130 定稿、`httpx-tunnel/**`、`httpx-proxy/**`、`httpx-client/**` 等）。
- **非 crate**：`README.md` 42,956B/`16b6ac66…`（t130 定稿，未再改）；根 `Cargo.toml` 4,214B/`e9e5cf77…`、`Cargo.lock` 56,651B/`533503b7…`；`scripts/cargo.ps1` 4,287B（12-20，未改）；`web/out` 65 文件（最新 09:25:51）；QA `tests/e2e/{auth,config,proxy}` 最新 mtime ≤20:10:07、`tests/common` 12-20 22:59、`tests/fixtures` 12-20 23:46、`tests/acceptance` 17:24——未改。
- **契约**：`requirements.md` 270,788B/`71f94d6b…`；`api-contract.md` 52,911B/`4f575a2c…`；`protocol.md` 54,305B/`c8901646…`；`architecture.md` 191,772B/`1cc6d52f…`；`config.md` 45,315B/`7facb26c…`；`test-plan.md` 403,598B/`e4c7b1d7…`——均未改（mtime 01:06/19:04–19:12）。
- **旧 RC**：`target/release/httpx-server.exe` 9,878,528B/15:09:25/`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；`httpx-client.exe` 5,801,984B/13:10:34/`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`——**未覆盖**（评审开始与结束时均核对）。
- **origin**：`git status --short` 空，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（clean）。
- t132 的 `changedPaths`（team 任务记录）仅 `new/crates/httpx-metrics/tests/service_contract.rs`；文件 mtime 23:03:14（t130 完成 23:01:52 之后、t132 完成 23:28:50 之前）；SE 在 **23:36:41** 冻结快照并核对快照内该文件哈希=`bdec7d75…`（与当前仓库一致）。
- t132 自有复跑证据仍存 `%TEMP%\t132-repeat-summary.log`（`TOTAL passes=50 fails=0`；第 1 轮 23.35s 含重编译）与 `%TEMP%\t132-repeat-runs.log`（76,514B）；与 SE 独立结果（49/50）不同，见 §4。

---

## 3. 根因与修正复核（读取 diff 与修改后代码）

### 3.1 原缺陷（SE t129 已定位，t128 定稿）

`service_contract.rs::interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 原在首个 1s tick 后取 `let tick_before = service.latest().ts;`，1→3 notify 后等待 `latest.ts > tick_before` 并把它当作“下一 tick”。而按 D05 设计，reporter 在 interval 实际变化时**立即**发布新周期快照并把 `ts` 设为当前 epoch 秒；若该刷新恰在整秒边界前约 25–70ms，刷新快照自身的 `ts` 即 `tick_before+1` → 等待立即返回，`first_tick_elapsed=changed_at.elapsed()`≈36.7–69.0ms → 旧 L507 `≥2400ms` 失败（SE t129 15 次复跑 4 次失败，均为该点；产品真实下一 tick 仍约 3s，行为正确）。属**测试计时基线错误**，不是产品缺陷。

### 3.2 t132 的改动（`git diff --no-index` t128 基线 → t132：仅 +11/−7，单文件）

1. **删除**旧基线 `let tick_before = service.latest().ts;`（原位于首个 1s tick 断言之后、1→3 PATCH 之前）。
2. **1→3 刷新之后取新基线**（L498–509）：
   ```rust
   // 若沿用旧 tick 的 ts，会把刷新快照本身误当成“下一 tick”…
   let ts_after_refresh = service.latest().ts;          // reported_three 成立（刷新快照已发布）之后
   let tick_wait_started = tokio::time::Instant::now();
   let ticked = wait_until_async(Duration::from_millis(5400), || {
       service.latest().ts > ts_after_refresh           // 只等待刷新之后真正的新 tick
   }).await;
   let first_tick_elapsed = tick_wait_started.elapsed(); // 从刷新快照被观察到之后开始计时
   ```
3. 断言**保留且区间不变**：`ticked`（L510）；`first_tick_elapsed >= 2400ms`（L511–514，提示文案仍为 `old 1s cadence must be replaced by the new 3s interval`）；`first_tick_elapsed <= 5200ms`（L515–518）；`after_slow_tick.interval_seconds == 3`（L520）；`ts3 > ts_after_refresh`（L522，仅把旧 `ts3 > tick_before` 换成新基线）。等待 timeout 由 4800ms 提到 5400ms 以覆盖 `≤5200ms` 的断言窗口（只影响等待上限，不放宽断言）。
4. **未改**：`reported_three` 判定与 `react_elapsed < 1500ms`（L479–496）；第二 tick 步长 `step3 ∈ 2..=4s`（L524–535）；`totals[http.requests]==1`（L536）；**3→1 段整段原样**（L538–578：`reported_one`、`to_one_at.elapsed()<1500ms`、`interval_seconds()==1`、`ts_after_change`、两次 `wait_until_async(2500ms, ts > …)`、`let step1 = …; assert!((1..=2).contains(&step1), "ts step at interval=1 must be ~1s, got {step1}")`）；disable/re-enable 段原样（L580–610，含既有 `sleep(300ms)`、`reported`≤1.5s、counters==1、`http.responseBytes==6`、interval==1）；shutdown 后 `write_failures==0`/`dropped==0`（L612–615）。
5. **无**：`#[ignore]`、重试循环、新增 `sleep`、删除/放宽任何既有断言（diff 中除上述 11 行新增/7 行替换外无其它改动；无 `retry`/`ignore` 字样）。

### 3.3 修正正确性分析（1→3 段）

- 新基线 `ts_after_refresh` 在 `reported_three` 为真之后读取（该谓词要求 `latest.interval_seconds==3 && api_value(None)["intervalSeconds"]==3`，即 1→3 的刷新快照已发布）；读取到下一 tick 之间约 3s，无其它写者，因此基线必为刷新快照的 `ts`（即使刷新跨整秒边界、比旧 tick 大 1 也不再被误当 tick）。
- 下一 tick 在 notify 处理时即被排到 `now+3s`（reporter L305），其 `ts=epoch_seconds_now()` 必严格大于刷新快照 `ts`；`tick_wait_started` 从刷新被观察到之后起算，测得 `first_tick_elapsed≈2.9–3.0s`，满足 `[2400,5200]ms`。若旧 1s 节奏未被替换（回归），该等待会在约 1s 后触发并被 `≥2400ms` 检出（严格性保留）。
- SE 50 次复跑中该段（`ticked`/`first_tick_elapsed`/`ts3 > ts_after_refresh`/`after_slow_tick`）**0 次失败**——原 F-129-01 失败模式已消除。

**结论（仅就 t132 改动本身）：修正正确、根因解决、非弱化、非自嗨；仅测试文件变更。**

---

## 4. 独立稳定性复验（关键：50 次中 1 次失败）

**方法**：23:36:41 冻结 t132 定稿快照（`D:\proxy\_se2_t133_verify\src`：crates 96 文件 + Cargo/rust-toolchain/web/out/README；manifest `d91c2f97…`；快照内 `service_contract.rs`=`bdec7d75…`、`service.rs`=`fa261b26…`）。仅 debug/offline；副本自有 `target` 先 `cargo build -p httpx-client --offline`（exit0 120.0s，供 workspace e2e 的 debug client），随后**串行**执行 50 轮（每轮独立进程）：
`cargo test -p httpx-metrics --test service_contract --offline interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks -- --exact`
（每轮日志 `repeat-1..50.log`；摘要 `repeat-summary.txt`；逐轮确认 `running 1 test … 3 filtered out`，即仅运行该测试。）跑完删除副本；证据在 `%TEMP%\se2-t133\verify-logs\`。

### 4.1 结果统计（N=50，SE 独立）

| 指标 | 值 |
|---|---|
| 总轮次 | **50**（iter 1 为编译后首跑，墙钟 30.41s，含 test 编译；测试本体正常） |
| exit0（通过） | **49** |
| exit101（失败） | **1** — **iter 9**，23:40:59，墙钟 12.45s，`test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 3 filtered out; finished in 11.06s` |
| 通过轮次的测试本体耗时（`finished in`） | **9.64–9.83s**，avg 9.69s |
| 通过轮次墙钟 | 含 iter 1（30.41s）时 min 10.29 / max 30.41 / avg 11.12s；不含 iter 1 时 min 10.29 / max 23.47（iter 11）/ avg 10.71s（iter 11 测试本体仍 9.7s 级，说明当时机器存在其它负载） |
| 失败轮次测试本体耗时 | **11.06s**（比正常多 ~1.37s，与「tick 延迟跨秒」一致） |
| 失败位置 | `crates\httpx-metrics\tests\service_contract.rs:573:5`（**不是** t132 修改的 1→3 段） |

**失败日志原文**（`repeat-9.log`，2,736B / SHA-256 `2768eb433de5b486ae9739c94059b9c4fa18fb063ae8654fff3b0d147ee65faf`）：
```
running 1 test
test interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks ... FAILED
---- interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks stdout ----
thread 'interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks' (37944) panicked at crates\httpx-metrics\tests\service_contract.rs:573:5:
ts step at interval=1 must be ~1s, got 3
test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 3 filtered out; finished in 11.06s
```
**摘要**（`repeat-summary.txt` 2,126B / `7059763f…`）唯一非零行：`iter 9 exit=101 seconds=12.45 at 23:40:59`；其余 49 行均 `exit=0`（`iter 1 exit=0 seconds=30.41` 为首跑含编译；`iter 11 exit=0 seconds=23.47` 测试本体正常但墙钟偏长，显示运行期间存在并行负载）。

### 4.2 失败点分析（F-133-01）

- 失败断言在 **3→1 段**（t132 未改动，自 t128 起即如此）：
  - L556 `ts_after_change = service.latest().ts`（3→1 刷新快照的 ts）；
  - L557–563 等 `latest.ts > ts_after_change`（第一次 1s tick）→ L564 `ts1_first = latest.ts`；
  - L565–571 等 `latest.ts > ts1_first`（第二次 tick，timeout 2500ms）；
  - L572 `step1 = latest.ts − ts1_first`；**L573–576 `assert!((1..=2).contains(&step1), "ts step at interval=1 must be ~1s, got {step1}")`**。
- `step1 == 3` 表示第二次观察到的 tick 的 epoch-second `ts` 比第一次大 **3 秒**：在 `interval=1` 下，若 reporter 任务/定时器因 CPU 争用被延迟（`sleep_until(next_tick)` 迟触发，且 tick 结束时才以 `Instant::now()+1s` 排下一轮），或测试任务自身被延迟读取基线，两 tick 的 epoch-second 差可由 1 变为 2 甚至 3；本轮失败运行测试总时长 9.7s→11.06s（+1.37s），与一次 tick 延迟相符。`ts` 是整秒截断，`step1 ∈ {1,2}` 的容差只在无调度抖动时成立。
- **产品侧无问题**：同一次失败运行中，3→1 的即时生效断言（`reported_one`：`latest.interval_seconds==1` 且 `api_value(None)["intervalSeconds"]==1` 于 1500ms 内，L542–554；`to_one_at.elapsed()<1500ms` L554；`service.interval_seconds()==1` L555）**已通过**，失败仅发生在随后对「两次 1s tick 的 epoch-second 差 ≤2」的测试自行加严断言。D05 要求是「interval 热更新 ≤2s 生效、下一 tick 按新周期重排」——3→1 的 ≤2s 生效与后续 tick 在 2500ms 内触发均已满足；秒级 epoch 差的 1..=2 容差是测试对其 cadence 的额外紧约束，在负载下不成立。t128 产品代码（`httpx-metrics/src/service.rs`）未被 t132 改动（仍 `fa261b26…`），50 次中其余所有 D05 断言均通过。
- **为何属 F-129-01 残余**：F-129-01 是「该回归测试存在确定性缺陷、偶发失败，阻断门禁」。t132 修复了其中 1→3 段的失败路径（正确），但**同一测试**在 3→1 段仍以约 2%（本次 1/50）概率失败——在并发构建/测试的验证机器上（本次运行期间 iter 11 墙钟 23.47s vs 测试 9.7s，说明有并行负载；失败 iter 9 的墙钟也偏长）会随机令 `test -p httpx-metrics` / `test --workspace` 失败，门禁风险仍在。SE 验收要求「重复运行 ≥30 次全部通过」未满足（49/50）。t132 自有 50/50 与 SE 49/50 的差异符合「负载相关的低概率偶发」特征（不是确定性必现，也不是 t132 改坏的——3→1 段未改）。
- **严重级别**：**medium（阻断）**——测试确定性/门禁稳定性缺陷，非产品行为错误；修复仅需调整**同一测试文件**的 3→1 cadence 容差（或改用抗抖动度量），无需产品代码改动。

### 4.3 RequiredFix 建议（仅 `crates/httpx-metrics/tests/service_contract.rs`，产品代码不改）

针对 L538–578 的 3→1 段，使 cadence 断言对调度抖动鲁棒、同时不丢失 D05 行为覆盖（`reported_one`/`react_elapsed<1500ms`、`intervalSeconds==1`、`api_value`、后续 tick 仍会到来、最终 counters/interval 必须原样保留）：

- 方案 A（最小改动）：将 L573–576 的 `(1..=2).contains(&step1)` 改为容许负载抖动的上界并写明理由，例如 `assert!((1..=4).contains(&step1), "ts step at interval=1 must be ≈1s (bounded under CI jitter), got {step1}")`；`step1≥1` 仍保证不发生同秒重复/倒退 tick；旧 3s 节奏若未被替换，会先被 L557–563 的 `wait_until_async(2500ms, ts>ts_after_change)`（未在 2.5s 内出现下一 tick）捕获为失败，并在 L542–554 的「≤1.5s 内报告 intervalSeconds=1」独立校验，因此放宽 `step1` 上界不削弱 D05 行为覆盖。（若选此方案，需同步把两处 `wait_until_async(2500ms, …)` 的等待与超时提示审慎评估是否足以覆盖 1..=4 的容差；例如保留 2500ms 时偶发延迟的 tick 可能先触发「second tick … must fire」超时——可将其 timeout 提到 3500–4000ms 仅影响等待上限、断言区间不变。）
- 方案 B（更稳健）：不再用整秒截断的 `ts` 差判断 1s cadence；改为在 3→1 后连续观察 3–4 个 tick，断言其中**至少有一次相邻 epoch-second 差 == 1**（正常无延迟）且所有差 ≥1、最大差 ≤4（有界、未停滞），或改用 `tokio::time::Instant` 实测 tick 墙钟间隔的容差（例如 3 个间隔的中位数 ≤ 2.5s 且最大 ≤ 4s）。保留 L542–555 的严格「≤1.5s 内报告」与末尾 counters/interval 断言。
- 两方案均**不得**删除/放宽 `reported_one`/`react_elapsed<1500ms`/`interval_seconds()==3|1`/`totals==1`/`responseBytes==6`/`write_failures==0`/`dropped==0` 等；“放宽”仅限对调度抖动敏感的 epoch-second cadence 差容差，并须在注释中说明原因。
- 修复后要求：重复运行该测试 **≥50 次（并建议在其中一段与其它构建/测试并行，模拟验证机负载）全部通过**；再跑 `test -p httpx-metrics`、`test --workspace`、check/fmt/clippy/doc；回报新哈希、重复统计与任一失败日志（若有）；交 SE 复核关闭 F-133-01，进而关闭 F-129-01。

---

## 5. 完整 debug 门禁（SE 独立，t132 定稿快照；单次运行全过）

| 步骤 | 命令（workdir=快照根） | exit | 耗时 | 结果 |
|---|---|---|---|---|
| 构建 debug 客户端 | `cargo build -p httpx-client --offline` | 0 | 120.0s | 生成 debug client（供 workspace e2e） |
| metrics 全量 | `cargo test -p httpx-metrics --offline` | 0 | 28.6s | **52 passed / 0 failed / 0 ignored**：7 + 10 + 20 + **service_contract 4**（含 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks ... ok`，9.71s）+ store_contract 11 + doc 0 |
| 工作区全测 | `cargo test --workspace --offline` | 0 | 360.5s | **38 result 行，355 passed / 0 failed / 0 ignored**（t130 基线 355）；含 `QA_AUTH_D03_D04_D05_OK`、`F122_STARTUP_READY_FIELDS_OK …`、`F120_ACCESS_OK …`、`QA_PROXY_HOT_REALTIME_OK …` |
| check | `cargo check --workspace --all-targets --offline` | 0 | 106.7s | 0 warning / 0 error |
| fmt | `cargo fmt --all -- --check` | 0 | 3.2s | 无输出 |
| clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 0 | 18.3s | 0 warning / 0 error |
| doc | `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --offline` | 0 | 58.9s | 0 warning / 0 error |
| 重复稳定性 | 上述单测试 ×50（串行） | **49×0，1×101** | 每轮 10.29–30.41s（iter1 含编译） | **iter 9 失败 → F-133-01（见 §4）** |

- 单次全部门禁通过；workspace 355 passed 中包含 t132 的 metrics 测试（该轮通过）以及 D03/D04/D05 的 `QA_AUTH_D03_D04_D05_OK`（表明 t129 产品修复在 t130+t132 合成树上仍有效）。
- **证据日志（`%TEMP%\se2-t133\verify-logs\`，60 文件）**：`summary.txt` 749B/`914fd723…`；`repeat-summary.txt` 2,126B/`7059763f…`；`repeat-9.log` 2,736B/`2768eb43…`；`repeat-1..50.log`（各轮）；`test-metrics.log` 12,512B/`cfcbadaa…`；`test-workspace.log` 89,932B/`bac1e545…`；`check-workspace-all-targets.log` 12,736B/`824e45e5…`；`fmt-check.log` 0B/`e3b0c442…`；`clippy-workspace-all-targets.log` 2,482B/`bd1374cd…`；`doc-workspace-no-deps.log` 4,230B/`e34cb184…`；`build-client-debug.log` 10,612B/`41667319…`；`snapshot-manifest.txt` 10,838B/`d91c2f97…`。快照副本（`D:\proxy\_se2_t133_verify`）已删除。
- **未触碰核对**：release `c280…`/`7a05…` 未变；origin clean `d64ae14…`；契约/Cargo/scripts/web/QA tests 未改；SE 仅写 `docs/reviews/`；当前仓库 `service_contract.rs` 仍 `bdec7d75…`（与快照一致，t133 期间无新改动）。

---

## 6. Findings 与残余观察

### 6.1 Finding（阻断）

| ID | 级别 | 位置 | 问题 | 要求修复 |
|---|---|---|---|---|
| **F-133-01** | **medium（阻断）** | `crates/httpx-metrics/tests/service_contract.rs` L573–576（断言 `(1..=2).contains(&step1)`），关联 L538–578 的 3→1 段 | t132 修复了 1→3 段旧基线错误（原 L507 失败模式 50 次复跑 0 复现），但**同一测试**在未改动的 3→1 段仍偶发失败：SE 在 t132 定稿快照上独立串行重复 50 次 **49 次 exit0、1 次 exit101**——iter 9（23:40:59）`panicked at crates\httpx-metrics\tests\service_contract.rs:573:5: ts step at interval=1 must be ~1s, got 3`（`test result: FAILED … finished in 11.06s`；正常测试本体 9.64–9.83s）。原因：`step1` 用整秒截断的 epoch-second `ts` 差并假设两次间隔 1s 的 tick 差值必在 1..=2；在并行构建/测试的 CPU 争用下，reporter 的 `sleep_until(next_tick)`（下一 tick 以处理结束时 `Instant::now()+1s` 排程）或测试任务读取可延迟 ≥1s，使 epoch-second 差变为 3；同轮 `reported_one`/`intervalSeconds==1` ≤1.5s 已通过，产品行为正确（`httpx-metrics/src/service.rs` 未改、非产品回归）。该测试是 `test -p httpx-metrics`/`test --workspace` 门禁一部分，残余偶发（本次 1/50；t132 自测 50/50）仍会随机阻断 PM/QA/TSE 验证。F-129-01 要求该测试确定性，故未完全关闭。 | 仅改同一测试文件（产品代码不改）：按 §4.3 方案 A 或 B 调整 3→1 段 cadence 断言对调度抖动的容差（例如 `step1` 上界放宽为 4 并在注释说明；或改用多 tick 统计/单调时钟阈值），同时保留 `reported_one`/`react_elapsed<1500ms`/`interval_seconds()==3|1`/`totals==1`/`responseBytes==6`/`write_failures==0`/`dropped==0` 等全部 D05 断言；不得用 ignore/retry/sleep 掩盖。修复后重复运行该测试 ≥50 次（建议含并行负载时段）**全部通过**，并重跑 metrics/workspace/check/fmt/clippy/doc；回报新哈希、复跑统计；交 SE 复核关闭 F-133-01 → F-129-01 → t129。 |

### 6.2 残余观察（info/low，非独立阻断；修复 F-133-01 时可一并考虑）

- **R-01（info）**：t132 对 1→3 段的修正是正确且严格的；原 F-129-01 的直接失败点（旧 L507）在 SE 50 次运行中**0 次复现**。本 finding 不否定该修正，只指出同一测试 3→1 段仍有独立残余偶发。
- **R-02（info）**：该测试的其它时间容差（`step3 ∈ 2..=4s`、两处 `wait_until_async(2500ms)`、`reported_one/react_elapsed<1500ms`）在正常负载下 50 次均通过；本次仅观察到 `step1` 越界。但若 CI 持续高负载，理论上 `step3` 上限/`2500ms` 等待也可被延迟触发（本次未发生）；修 F-133-01 时建议同时审视并保留足够但明确的抖动余量。
- **R-03（info）**：SE 运行期间机器存在并行负载（iter 11 墙钟 23.47s 而测试本体仍 9.7s 级；iter 9 墙钟 12.45s）。t132 自测（`%TEMP%\t132-repeat-summary.log`：50/50）与 SE 独立复跑（49/50）的差异与负载相关；不能以「单环境 50/50」断定测试确定性——建议修复后在负载下复验。
- **R-04（info）**：范围与门禁其余一切合规：仅 1 测试文件、产品源码 `fa261b26…` 未变、release/origin/契约/Cargo/web/QA tests 未改；单次 `test -p httpx-metrics` 52、`test --workspace` 355、check/fmt/clippy/doc 全 exit0（但单次通过不覆盖 F-133-01）。

---

## 7. t129 / 新 RC 状态与后续门禁（不代签）

- **t129 的 D03/D04/D05 产品修复：保持 closed（SE 侧）**。t128 产品文件未因 t132 改变（`httpx-metrics/src/service.rs` 仍 `fa261b26…`；`instances/mod.rs`、`audit.rs`、`logging/store.rs`（t130 扩展记录字段但保留 `trunc_subsecs(3)`/闭区间查询）、`qa_auth_d03_d04_d05.rs` 仍为 t130 定稿）；本次 `test --workspace` 实跑 `QA_AUTH_D03_D04_D05_OK`、t131 已独立验证 F-122-01 等，均无回归。
- **F-129-01 / t129 整体：仍未关闭（needs_revision）**，唯一剩余项为 F-133-01（同一测试的 3→1 段偶发）；t129 报告结论不改写，本次作为其复审延续记录。
- **后续**：
  1. backend-control2（t132 owner）仅修改 `crates/httpx-metrics/tests/service_contract.rs` 的 3→1 段 cadence 容差（§4.3），重复 ≥50 次（建议含负载）0 失败 + 全门禁 exit0，回报哈希/统计。
  2. SE 复核 F-133-01 关闭 → F-129-01 closed → t129 可改判（D03/D04/D05 closed、F-129-01 closed）。
  3. PM 统一安排新 release 重建/新候选冻结（不复用旧 `c280…/7a05…`）；QA 复测、TSE 验证/Java 重跑、PM 最终验收由相应角色签署；本记录仅 SE 签 1 否决/退回，不代签。
- 实现建议：该测试的 3→1 cadence 断言是本轮唯一阻断；若 PM 决定以「单独小单」处理，仍属同一文件 `crates/httpx-metrics/tests/service_contract.rs`，不需产品改动、不需契约 CR、不影响 D05 规范/验收标准。

---

## 8. 结论

**SE 独立复审结论（t133）：`needs_revision` / findings 退回（不签 pass）。** t132 的修改范围合规（仅 `crates/httpx-metrics/tests/service_contract.rs`，24,498B/`bdec7d75…`；产品代码 `fa261b26…`、README、Cargo、web、QA tests、契约、release、origin 均未动），其对 1→3 段计时基线的根因修复**正确、严格、非弱化**——SE 50 次复跑中原失败点 0 复现。但同一测试的 3→1 段（t132 未改动）仍有偶发失败：SE 独立串行重复 50 次 **49 通过 / 1 失败（exit101）**，失败于 `service_contract.rs:573:5` `ts step at interval=1 must be ~1s, got 3`，属调度抖动敏感的 epoch-second 容差问题（产品行为正确）。**F-133-01（medium）阻断**：F-129-01 尚未完全关闭，t129 的 D03/D04/D05 产品修复 closed 但整体仍需在本测试确定性修复并复验通过后方可合并进入新 RC 重建。单次全仓门禁（metrics 52、workspace 355、check/fmt/clippy/doc exit0）通过但不足以覆盖该偶发。SE 不代签 QA 复测、TSE 验证与 PM 最终验收。