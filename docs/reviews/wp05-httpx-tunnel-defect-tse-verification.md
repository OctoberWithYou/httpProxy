# TSE 补验记录 — WP-05 `httpx-tunnel` 断连挂起缺陷修复（t79；SE t82 复审 pass 后的签 2 补验）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-05 `httpx-tunnel` 受控缺陷修复（t79）**：`request_inner` 创建 `(tx, rx)` 并 `tx.clone()` 入 `StreamEntry` 后，局部 `tx` 一直存活到 future 结束；客户端断连时 `mark_closed` drain 丢弃 `entry.tx` 但本地 `tx` 仍持有发送端，`rx.recv().await` 永不返回 → 在途 `request_with_ctx` 挂起（t70 WP-06 集成发现、SE t78 R-01 确认）。owner：backend-core；仅改 `src/server.rs`、`tests/tunnel_e2e.rs` |
| 性质/范围 | **t64/t73 后的受控缺陷修复补验（TSE 签 2 补验）**。不改写原 t62/t64/t73/t82 历史记录；本记录仅确认 t79 修复正确、两条新回归有效、红测可复现、无回归；通过后缺陷项 TSE 侧 closed，由 PM 关闭缺陷项。 |
| 轨迹 | `t64` SE pass（round 2）+ `t73` TSE passed（签 2，快照 10 文件 server 88,698B/`739b244b…`、tests 90,615B/`fcd2bbdc…`）→ `t70` WP-06 集成发现断连挂起 → `t78` SE 确认 R-01 → **`t79` 修复（drop(tx) + 2 新回归）** → **`t82` SE 复审 `verdict=pass`**（缺陷项 SE 侧 closed；无新 findings；无回归；[`wp05-httpx-tunnel-r3.md`](wp05-httpx-tunnel-r3.md)）→ **`t84` TSE 签 2 补验（本记录；attempt 1，attempt_id `7b7fa1c8-92d2-4352-9cb2-db024a1bf71b`）** → PM 关闭缺陷项（2026-12-21 10:52 +08:00，**CLOSED**） |
| 被验证快照（10 文件；相对 t64/t73 仅 2 文件变更） | **变更（2）**：`src/server.rs` **89,284 B** / `5cef7b1cb4fba4b1…`（mtime 10:16:53；共 2,158 行）；`tests/tunnel_e2e.rs` **105,137 B** / `cb9519490b757796…`（mtime 10:20:00；共 3,016 行）。**未变（8，与 t64/t73 逐字节一致）**：`Cargo.toml` 1,209 B/`50ef2d48088f1162…`、`src/client.rs` 47,252 B/`e272b1c0510e1969…`、`src/error.rs` 6,865 B/`abe216eea095d85e…`、`src/forward.rs` 17,708 B/`46a78e2f4d73da28…`、`src/handshake.rs` 2,716 B/`8a847f21c7b6d08a…`、`src/lib.rs` 3,824 B/`9cfffd5975c1ad9f…`、`src/types.rs` 2,716 B/`db5df58f17cb5d47…`、`src/zstd_stream.rs` 12,407 B/`b028439b3a3e0b1f…`。完整 64 位 SHA-256/大小/mtime 见 `evidence/t84-wp05-defect/snapshot-sha256.txt` |
| 快照冻结 | **10/10 哈希/大小与 t82 记录一致**；全部 mtime ≤10:20:00 **早于 t82 记录 mtime 10:29:45（无 t82 后未复审改动）**；`crates/httpx-tunnel` 递归仅 10 文件；初始 10:41:19、red-copy 后 10:44:39、最终 10:46:22 复核 10/10 未变（changed=[] missing=[]；`post-snapshot.txt`）；TSE 未改生产实现/测试/manifest/lock/origin |
| 锁/清单上下文 | 初始快照（10:41:19）与首次 cargo 运行期间：根 `Cargo.lock` **56,488 B/239 包/`4cc3f2ee4c55856fe5cb74bc5b5b59a9829e60c08726de80a907fbe3601585ef`**（mtime 10:28:13），与 SE t82 报告一致；其含并行 WP-09 认证依赖（argon2/rand/sha2 等），**不属 WP-05 快照、不归因 t79**。验证后段根锁变为 **56,635 B/239 包/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`**（mtime 10:45:18；包数不变，系并行工作区解析；TSE 未编辑 manifest/lock）。根 `Cargo.toml` 4,757 B/`1918f573…`（mtime 22:40:03）与 `crates/httpx-tunnel/Cargo.toml` 1,209 B/`50ef2d48…`（mtime 01:21:55）**均未变**。详见 `lock-context.txt`。red-copy 为 evidence 内独立 `[workspace]`（自有 `Cargo.lock` 40,223 B/170 包），未改根锁 |
| `origin` | 前后 status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`；最终复核仍 clean） |
| 证据目录 | [`evidence/t84-wp05-defect/`](evidence/t84-wp05-defect/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`lock-context.txt`、`context-at-start.txt`、`context-at-end.txt`、`results.txt`、`01-test.*`、`02-check-all-targets.*`、`03-fmt-crate.*`、`04-clippy.*`、`05-doc.*`、`06-tree-normal.stdout.log`、`analysis.txt`、`source-read-01-request-drop-tx.txt`、`source-read-02-mark_closed-sender-audit.txt`、`source-read-03-new-tests.txt`、`red-copy-change.txt`、`red-test.stdout.log`、`red-test.stderr.log`、`01b-test-after-red.*`（污染说明）、`clean-httpx-tunnel.*`、`01c-test-green-rebuilt.*`、`final-check.txt`、`red-copy/**`（隔离副本）、`origin-before.txt`、`origin-after.txt` |

## 0. 签位 / 缺陷项状态

| 项 | 状态 | 依据 |
|---|---|---|
| 原 WP-05 t64 SE pass（签 1，t63 快照） | 保持有效，不改写 | [`wp05-httpx-tunnel-r2.md`](wp05-httpx-tunnel-r2.md) |
| 原 WP-05 t73 TSE passed（签 2，t64 快照） | 保持有效，不改写 | [`wp05-httpx-tunnel-tse-verification.md`](wp05-httpx-tunnel-tse-verification.md) |
| t79 断连挂起缺陷修复 — SE 侧（t82） | **closed** | [`wp05-httpx-tunnel-r3.md`](wp05-httpx-tunnel-r3.md)：`verdict=pass`；无新 findings；无回归 |
| t79 断连挂起缺陷修复 — TSE 侧（t84，本记录） | **passed → closed（签 2 补验）** | 快照 10/10 匹配 t82、无 t82 后改动；独立复跑 **31 passed**（lib 8 + tunnel_e2e 22 + doctest 1）；check/fmt/clippy/doc/tree exit 0；`drop(tx)` 唯一生产逻辑改动 + sender 审计；两新回归断言核对；隔离副本移除 `drop(tx)` → 两测试均 2s timeout 失败（红测证据）；绿测重建后 31 passed；无阻断 findings |
| 缺陷项最终关闭 | **CLOSED（已关闭，2026-12-21 10:52 +08:00）** | SE t82 pass + TSE t84 passed；PM 独立只读复核 10/10 哈希/字节数（`ok=10 bad=0 missing=0`）、`origin` 未改，确认 t79 断连挂起缺陷项正式关闭；原 t64/t73 三签历史与记录不改写；WP-05 维持 PASSED，无遗留缺陷项（crate 级验证，真实代理集成留待 WP-06/11/QA） |

## 1. 修复复核（`src/server.rs`；唯一生产逻辑改动为 `drop(tx)`）

- **根因与改动位置**：`server.rs:215` `let (tx, mut rx) = mpsc::unbounded_channel::<StreamEvent>();`；`:219-252` 分配 stream_id 并将 `tx: tx.clone()`（L236）插入 `StreamEntry`；**`:254-259` 新增 why 注释 + `drop(tx);`**（位于插入循环结束、`RequestGuard` 创建之前）。修复后 future 不再持有额外事件发送端；事件 sender 只剩 `StreamEntry.tx`，连接关闭/正常移除 entry 丢弃它后 `rx` 关闭。
- **唯一生产逻辑改动**：相对 t64/t73，`server.rs` 行数 2,152→2,158（+6 行：1 行 `drop(tx);` + 5 行注释），`tests/tunnel_e2e.rs` 由 2,564→3,016 行（新增 2 个回归测试；原有测试未改）。生产代码除 L254-259 外无其他逻辑差异（t82 记录 + 本次 sender 审计/关键路径复核一致）。
- **sender 审计（全 `server.rs` 生产部分，`#[cfg(test)]` L1822+ 之前）**：`mpsc::unbounded_channel::<StreamEvent>` 仅 L215 一处创建；事件 sender 相关仅：L236 `tx: tx.clone()`（入 entry）、**L259 `drop(tx)`**；其余 `entry.tx.clone()`/`entry.tx.send(...)` 出现在以下同步函数内并立即交付后释放，**无跨 await 驻留**：
  - L501/L518 `on_request_written`（492-520 区间无 `.await`）；
  - L688 `handle_response` 内 `entry.tx.send(event)`、L695 `deliver_terminal`（675-700 区间无 `.await`）；
  - L771/L782 `handle_sse_end`（760-785 无 `.await`）；
  - L806/L817 `handle_abort`（800-820 无 `.await`）；
  - L838/L859 `handle_target_result`（832-862 无 `.await`）；
  - L647、L669 等 `entry.tx.clone()` 后经局部 `terminal` 在函数末尾同步 `deliver_terminal`（`deliver_terminal` L1162-1163 同步 `tx.send`）；`handle_inbound` 本身纯同步。
  - L442 `self.writer_tx.clone()`/L445 `tx.send(cmd).await` 属独立的有界 writer 命令队列（非 StreamEvent 事件 sender）；L460 `closed_tx.send(true)` 为 watch 通知；均无关。未发现其他 `StreamEvent` sender 克隆/泄漏。
- **`rx.recv()` 的 None 分支**：L300 首次 `match rx.recv().await`，L346-349 在响应体循环 `None => { guard.disarm(); return Err(TunnelRequestError::ClientGone); }`；L389-392 首事件等待 `None => { guard.disarm(); Err(TunnelRequestError::ClientGone) }`。`guard.disarm()` 后 Drop 不走 `abort_downstream`，避免对已由 `mark_closed` 回收的流重复 outcome/ABORT。
- **`mark_closed`（L456-482）**：幂等（`closed.swap(true, AcqRel)` 已关闭直接 return）；`closed_tx.send(true)`、`cancel.cancel()`；锁内 `streams.drain().map(|(_, entry)| entry).collect()` 取出全部 entry；释放锁后逐 entry 取 `ctx`：若 `entry.dispatched && !entry.target_done`，则取 `pending_target_result`（有则按该结果）或 `MetricsTargetOutcome::cancelled(0, elapsed_ms)`，调用 `metrics.target_outcome_ctx(&ctx, &outcome)` **恰一次**（归还在途 target.inFlight；不增 target.failures / errors.target）；随后 `tunnel_closed` 恰一次；drain 的 entry 在循环末 drop → 丢弃 `entry.tx` → 通道关闭 → `rx.recv()` 返回 None → `ClientGone`。已 `target_done` 或未 dispatched 的流不补 outcome；`guard.disarm` + entry 已 drain，后续 `abort_downstream` 无操作，无重复 outcome/credit/error。
- **结论**：修复与根因一一对应；仅释放本地 sender，不改变协议/流控/SSE/信用路径；`Cancelled` 恰一次、target.inFlight=0、failures=0、errors.target=0，无重复 outcome/credit/error。

## 2. 独立复跑（`D:\proxy\new`；证据 `results.txt` 与各日志）

| 序 | 命令 | 退出码 | 实测结果 |
|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-tunnel`（10:41–10:42，t82 快照） | **0** | 20.5s（编译 4.23s）；unittests src\lib.rs **8 passed**（1.67s）+ tests\tunnel_e2e.rs **22 passed**（4.03s；原 20 + 新 2）+ Doc-tests **1 passed**（5.02s）= **31 passed, 0 failed, 0 ignored**；无 warning/error。新 2 项实际运行 `ok`：`inflight_request_returns_client_gone_when_raw_client_disconnects_before_any_response`、`inflight_request_returns_client_gone_when_real_client_shuts_down_during_delayed_target`；原 29 项全 ok（名单见 `analysis.txt`） |
| 02 | `scripts\cargo.ps1 check -p httpx-tunnel --all-targets` | **0** | 24.0s（含等待 build lock；Finished dev 23.48s）；无 warning/error |
| 03 | `scripts\cargo.ps1 fmt -p httpx-tunnel -- --check` | **0** | 1.1s；stdout/stderr 空（无 diff） |
| 04 | `scripts\cargo.ps1 clippy -p httpx-tunnel --all-targets -- -D warnings` | **0** | 2.0s；仅 Finished dev 1.11s；0 warning/0 error |
| 05 | `RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps -p httpx-tunnel` | **0** | 2.8s；Generated `target\doc\httpx_tunnel\index.html`；无 warning/error |
| 06 | `scripts\cargo.ps1 tree -p httpx-tunnel -e normal --prefix none` | **0** | 1.1s；**211 行**；内部 httpx-metrics/httpx-proto/httpx-tls/httpx-types；**reqwest 0、aws-lc 0、openssl 0、native-tls 0**；schannel 仅经 rustls-native-certs→httpx-tls；ring/rustls-webpki 为 rustls 依赖；与 t73 一致 |
| 07 | 隔离副本红测（见 §3） | **101（预期失败）** | 0 passed / **2 failed** / 20 filtered out；两测试均 `Elapsed(())`（2s timeout）；4.06s（编译 40.37s） |
| 08 | `scripts\cargo.ps1 clean -p httpx-tunnel` → `scripts\cargo.ps1 test -p httpx-tunnel`（清 red-copy 污染的共享 target 后重建绿测） | **0** | 47.9s（Compiling httpx-tunnel 38.09s）；lib **8 passed**（1.84s）+ e2e **22 passed**（3.61s；两新测试 `ok`）+ doctest **1 passed**（1.23s）= **31 passed**；生产源码/测试未变 |

- `test` 首次 20.5s 较 t73 的 7.1s 长，因等待并行 cargo 构建锁/重编译；不影响结果。两新回归在绿测中均在 e2e 内 `ok`（完整运行约 3.6s）。

## 3. 两条新回归与红测证据

### 3.1 实际断言核对（`tests/tunnel_e2e.rs`；`source-read-03-new-tests.txt`）

- **A. `inflight_request_returns_client_gone_when_raw_client_disconnects_before_any_response`（L2087-2299）**：
  - 注释明确“修复前本地 tx 使 rx.recv() 永不返回，request_with_ctx 会挂起到目标超时（30s）；修复后应在 ≤2s 返回 ClientGone，且 mark_closed 补 Cancelled outcome 归还 target.inFlight（不计失败/错误）”。
  - 真实 `perform_client_handshake`/`accept_tunnel` + raw 客户端：读到服务端 `REQUEST` 帧后轮询指标直到 `target.requests=1 && target.inFlight=1`（确保已 dispatched、非未入队早退）；随后 `drop RawPeer` 的 reader+writer 两个 half（不发 RESPONSE/ABORT/TARGET_RESULT，服务端读端 EOF）。
  - `tokio::time::timeout(Duration::from_secs(2), request_task)` → 断言在 2s 内完成、`Err(TunnelRequestError::ClientGone)`、耗时 ≤2s；`session.is_closed()` true、`session.closed()` watch true。
  - 等 `tunnel.closes=1 && target.inFlight=0` 后断言：`target.requests=1`、`target.inFlight=0`、`target.failures=0`、`errors` 总数=1 且仅 `tunnel.connection=1`（`errors.target`、`tunnel.receive`、`tunnel.heartbeat`、`tunnel.client` 等为 0）；`tunnel.opens=1`、`tunnel.closes=1`、`tunnel.active=0`；`packets_out` REQUEST=1、`packets_in` `TARGET_RESULT`=0 且 `ABORT`=0（无 TARGET_RESULT/ABORT 发送、Cancelled 来自 mark_closed）。
  - 已关闭会话再次 `request_with_ctx` 立即 `Err(ClientGone)`；随后新建真实客户端 + mock 目标 `GET /ok` → 200 body `GET /ok`；最终 `target.requests=1`（后续为 untracked 不计 target 指标）、`target.failures=0`、`errors=1`、`target.inFlight=0` → 无遗留 entry/任务，服务端可继续。
- **B. `inflight_request_returns_client_gone_when_real_client_shuts_down_during_delayed_target`（L2300-2478）**：
  - 真实 `run_client_connection` 隧道；目标 `/delay/15000` 挂起 15s，`target_response_header_timeout=30000` 排除目标超时干扰；轮询确认 `target.inFlight=1` 且 `session.is_closed()` false。
  - **仅**取消 `tunnel.shutdown`（不调用 server `session.close()`）：`client_task` 在 3s 内以 `ClientRunError::Shutdown` 退出并 drop 整条 duplex；`timeout(2s, request_task)` 内返回 `Err(ClientGone)`，`session.is_closed()` true。
  - settled 指标同 A：`tunnel.opens=1/closes=1/active=0`、`target.requests=1/inFlight=0/failures=0/errors.target=0`、`errors=1` 仅 `tunnel.connection=1`（target/receive/heartbeat 等 0）；重建真实隧道 `GET /ok` 成功 200 `GET /ok`；最终 target.requests=1、failures=0、errors=1、inFlight=0、active=0 → 无残留状态。
- 两条测试与 t82 复审描述一致；绿测实际 `ok`（31 passed）。

### 3.2 红测证据（TSE 独立隔离复现；回应 SE“未找到 t79 红测归档”）

- **隔离副本**：`evidence/t84-wp05-defect/red-copy/`（仅 evidence 内临时副本，不触碰生产源码/测试）：复制根 `Cargo.toml`、`Cargo.lock` 及 5 个所需 crate（httpx-tunnel/httpx-proto/httpx-metrics/httpx-tls/httpx-types），副本根 `members` 仅保留这 5 个（独立 `[workspace]`）；**唯一改动**：在副本 `crates/httpx-tunnel/src/server.rs` 删除生产行 `        drop(tx);`（生产 2,158 行 → 副本 2,157 行；`red-copy-change.txt`）；副本 `tests/tunnel_e2e.rs` 与生产逐字节一致（sha 比对 True）；其余文件与生产一致。
- **命令**：`CARGO_TARGET_DIR=D:\proxy\new\target scripts\cargo.ps1 test --offline --manifest-path docs\reviews\evidence\t84-wp05-defect\red-copy\Cargo.toml -p httpx-tunnel --test tunnel_e2e inflight_request_returns_client_gone_when_ -- --test-threads=1`（`red-test.stdout.log`/`.stderr.log`）。
- **结果（红）**：**exit 101**，编译 40.37s、测试 4.06s；`running 2 tests` → 两项均 **FAILED**：
  - `inflight_request_returns_client_gone_when_raw_client_disconnects_before_any_response ... FAILED`：panic at `tunnel_e2e.rs:2142:10`：`request_with_ctx must return within 2s after abrupt client disconnect: Elapsed(())`；
  - `inflight_request_returns_client_gone_when_real_client_shuts_down_during_delayed_target ... FAILED`：panic at `tunnel_e2e.rs:2358:10`：`request_with_ctx must return within 2s after real client shutdown: Elapsed(())`；
  - `test result: FAILED. 0 passed; 2 failed; 0 ignored; 0 measured; 20 filtered out; finished in 4.06s`。
- **对应关系**：红测只移除 `drop(tx)`（其余生产代码/测试不变）即令两条新回归双双在 2s 超时失败；加回后绿测 31 passed。证明这两条测试确实捕获了该缺陷、修复确由 `drop(tx)` 生效，而非测试自证/环境噪声。
- **透明说明（O-3，TSE 证据流程污染已修复）**：红测与绿测共用 `CARGO_TARGET_DIR=D:\proxy\new\target`，红副本编译覆盖了共享 target 中同名 `httpx-tunnel` 测试二进制；随后一次生产 `test -p httpx-tunnel`（`01b-test-after-red.*`，exit 101，lib 8 passed、e2e 20 passed/2 failed）cargo 误判为最新而运行了被覆盖的红二进制——**该次不是生产源码结果**。TSE 已执行 `scripts\cargo.ps1 clean -p httpx-tunnel`（仅清理 target 构建产物，源码未动）后重跑生产测试（`01c-test-green-rebuilt.*`）：Compiling httpx-tunnel 38.09s → **lib 8 + e2e 22 + doctest 1 = 31 passed, exit 0**；生产 10 文件最终 10/10 未变。建议后续红测使用独立 `CARGO_TARGET_DIR`（如 evidence/red-target）以免污染共享 target；本次已清理恢复，不影响结论与源码。

## 4. 锁文件 / 并行上下文

- 初始快照 10:41:19 与首次全量 cargo 运行：根 `Cargo.lock` **56,488 B/239 包/`4cc3f2ee4c55856fe5cb74bc5b5b59a9829e60c08726de80a907fbe3601585ef`**（mtime 10:28:13）——与 SE t82 报告一致；新增 argon2/blake2/password-hash/rand/rand_chacha/sha2 等为并行 WP-09（`crates/httpx-server/Cargo.toml` 10:27:55 变更）传递依赖，**不属 WP-05 10 文件快照、不归因 t79**；`crates/httpx-tunnel/Cargo.toml` 与根 `Cargo.toml` 当时均未变。
- 验证后段（约 10:45:18，绿测重建期间）根锁变为 **56,635 B/239 包/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`**（包数仍 239；TSE 未编辑 manifest/lock；系并行工作区解析更新，具体归属留待 PM/SE 最终锁审计）。根 `Cargo.toml` 4,757 B/`1918f573…`、`crates/httpx-tunnel/Cargo.toml` 1,209 B/`50ef2d48…` 始终未变。详见 `lock-context.txt`。
- red-copy 自有锁 `evidence/t84-wp05-defect/red-copy/Cargo.lock` 40,223 B/170 包（独立 workspace，不影响根锁）。上述锁变化不影响 WP-05 10 文件快照/本补验结论；不作 finding。

## 5. 观察项（非阻断）

- **O-1（锁并行更新）**：根 `Cargo.lock` 在验证期间由 56,488 B/239/`4cc3f2ee…` → 56,635 B/239/`5bf48052…`（10:45:18）；非 t79/WP-05 快照，TSE 未改 manifest/lock；记录实际值供最终集成锁审计。
- **O-2（WP-06 集成验证）**：任务开始/结束时 t70（WP-06）、t80（WP-06 修复）已 completed，t81（WP-06 round 2 SE 复审）在结束时也为 completed；但 `crates/httpx-proxy` 属 t84 outOfScope，本补验未实际启动 proxy/复测断连 502 或 mid-SSE 行为，相关集成验证留待 WP-06 TSE/PM 安排；不阻塞 WP-05 缺陷项关闭。
- **O-3（红测共享 target 污染已清理）**：见 §3.2；生产源码/测试/10 文件哈希始终未变，`01b-test-after-red.*` 为被红副本覆盖的共享 target 二进制运行结果（exit 101，20p/2f），不是生产代码失败；`cargo clean -p httpx-tunnel` 后重建绿测 exit 0、31 passed；后续红测建议独立 target 目录。
- **O-4（docs）**：SE t82 已在授权下补记 architecture §9.7/WBS WP-05；本 TSE 未改契约文档；原 t64/t73 记录与三签历史不改写。
- **O-5（review-log 他人既有行）**：review-log 他人既有行存在原生 `|` 列数异常，非 t84 引入未改；t84 行（9 列）与 t84 变更记录条目（3 列）校验正确。

## 6. 结论与交付

- **TSE 签 2 补验结论：`passed`**。在 SE t82 复审 pass 覆盖的 WP-05 缺陷修复快照上：10/10 匹配、无 t82 后改动；仅 `src/server.rs:254-259` `drop(tx)` 一处生产逻辑改动 + 注释；sender 审计确认无其他事件发送端泄漏；`mark_closed` drain→drop entry.tx→`rx.recv()` None→`guard.disarm()`→`Err(ClientGone)`；tracked 在途流 `Cancelled` outcome 恰一次、`target.inFlight=0`、`target.failures=0`、`errors.target=0`、仅 `tunnel.connection=1`，无重复 outcome/credit/error；两条新回归实际断言与 t82 一致并在绿测通过；**隔离副本移除 `drop(tx)` 后两测试均 2s timeout 失败（exit 101，0/2）**，红测证据已归档；清理 target 后生产重建绿测 **31 passed**（lib 8 + e2e 22 + doctest 1）；check/fmt/clippy/doc/tree exit 0；原 29 项全过，tree 无 reqwest/aws-lc/openssl/native-tls；10 文件与 manifest/origin 未变。**缺陷项 TSE 侧 closed**；SE 侧已由 t82 closed；**PM 于 2026-12-21 10:52 +08:00 最终关闭该缺陷项（CLOSED）并记录 WP-05 门禁状态：WP-05 PASSED 且无遗留缺陷项；原 t64/t73 三签历史不改写，crate 级验证范围不变（真实代理集成留待 WP-06/11/QA）**。
- TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t84-wp05-defect/**`，含 evidence-only 隔离副本/红测日志/临时锁上下文）；未改 `crates/**`（10/10 最终未变）、根/Cargo.toml 或 `crates/httpx-tunnel/Cargo.toml`、Cargo.lock、origin；`cargo clean -p httpx-tunnel` 仅清理 target 构建产物并已用生产源码重建。
- 交付：`new/docs/reviews/wp05-httpx-tunnel-defect-tse-verification.md`、`new/docs/reviews/review-log.md`（新增 t84 行与变更记录）、`new/docs/reviews/evidence/t84-wp05-defect/**`。

*WP-05 `httpx-tunnel` 断连挂起缺陷修复关闭记录 · t79 修复 → SE t82 pass → TSE t84 passed（签 2 补验）→ PM 最终 CLOSED（2026-12-21 10:52 +08:00）· WP-05 PASSED 无遗留缺陷项；原 t64/t73 历史不改写*
