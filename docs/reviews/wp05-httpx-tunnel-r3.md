# Review Record — t82 · WP-05 `httpx-tunnel` 断连挂起缺陷修复 SE 复审（t79）

| 项 | 内容 |
|---|---|
| 被评任务 | `t79` WP-05 httpx-tunnel 受控缺陷修复（reviewedTaskId=t79；owner：backend-core，status=completed；仅改 `src/server.rs` 与 `tests/tunnel_e2e.rs`） |
| 评审任务 | `t82` review round 1（kind=review；reviewer：SE；attempt `efe5ab0f-b4c1-4075-b3fb-4b7c2f5dac06`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，10:30–10:42） |
| 背景/授权 | WP-06 集成（t70）发现、SE t78 R-01 确认：`request_inner` 局部 `tx` 使客户端断连时 `request_with_ctx` 挂起（t64/t73 遗漏此边界）；PM 另建 t79 修复（不混入 t80）；本复审为受控后续，不改写 t62/t64/t73 历史；文档在授权下补记 architecture §9.7 / WBS WP-05 |
| 被评快照（10 文件；相对 t64/t73 仅 2 文件变更，评审期间哈希未变） | **变更（2）**：`src/server.rs` **89,284B `5cef7b1cb4fba4b1…`**（mtime 10:16:53）、`tests/tunnel_e2e.rs` **105,137B `cb9519490b757796…`**（mtime 10:20:00）。**未变（8）**：`Cargo.toml` 1,209B `50ef2d48088f1162…`、`src/client.rs` 47,252B `e272b1c0510e1969…`、`src/error.rs` 6,865B `abe216eea095d85e…`、`src/forward.rs` 17,708B `46a78e2f4d73da28…`、`src/handshake.rs` 2,716B `8a847f21c7b6d08a…`、`src/lib.rs` 3,824B `9cfffd5975c1ad9f…`、`src/types.rs` 2,716B `db5df58f17cb5d47…`、`src/zstd_stream.rs` 12,407B `b028439b3a3e0b1f…`（与 t64/t73 快照逐字节一致）。**共享 Cargo.lock**：t82 快照核对（SE cargo 运行前）为 50,958B/215 name/`37f773e4ddccb766…`，与 t79 报告一致；评审期间 10:27:55 并行工作流修改 `crates/httpx-server/Cargo.toml`（1,637→1,750B/`06ab85a44a5237f2…`，新增 argon2/rand/sha2/hex 依赖，属 WP-09 等并行任务），随后 Cargo.lock 于 10:28:13 解析更新为 56,488B/239 name/`4cc3f2ee4c55856f…`（新增 argon2/blake2/password-hash/rand/rand_chacha/sha2… 等，均为 httpx-server 新增依赖的传递闭包；`crates/httpx-tunnel/Cargo.toml` 1,209B/`50ef2d48088f1162…` 与 root Cargo.toml 4,757B/`1918f5735c845693…` 未变）。该 lock 增量不是 t79 改动（t79 仅 server.rs/tests；快照开始时 lock 仍为 t79 的 50,958B/37f773e4…），属并行工作区共享副作用；SE 测试运行期间 cargo 触发/伴随该解析更新，SE 未手改 lock。root `Cargo.toml`/`origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 docs（本记录、review-log、architecture §9.7/WBS WP-05 补记）；未改实现/测试/Cargo.lock/origin |

## 1. 结论

- **SE 复审：`verdict = pass`（t79 修复正确；2 条新断连回归与既有回归全部通过；无新 findings；无回归；可交 TSE 签 2 补验后由 PM 关闭缺陷项）。** 本复审为 t64/t73 后的受控缺陷修复，不改变原 t64 pass/t73 passed 记录，仅补充该边界；WP-05 最终门禁仍需 TSE 补验 + PM 关闭。
- **修复核对（唯一生产逻辑改动）**：`server.rs:215` `let (tx, mut rx) = mpsc::unbounded_channel::<StreamEvent>();`；`:235-248` 插入 `StreamEntry { tx: tx.clone(), … }`；`:254-259` 新增 why 注释 + **`drop(tx);`**（在插入循环结束、RequestGuard 创建之前）。修复后 `tx` 仅余 `StreamEntry.tx` 一个事件 sender：`mark_closed`（456-483）drain streams 丢弃 `entry.tx`，或 entry 正常移除时 drop `entry.tx`，`rx` 关闭 → `rx.recv().await` 返回 `None`。在 request_inner 等待首事件的 `None` 分支调用 `guard.disarm()` 并返回 `Err(TunnelRequestError::ClientGone)`；`mark_closed` 对已 `dispatched` 且 `!target_done` 的 tracked 流先恰一次调用 `target_outcome_ctx(Cancelled)`（归还 target.inFlight；不计 target.failures/errors.target），guard.disarm 后不走 abort_downstream，避免重复 outcome/credit/error。队列阻塞/ack 等待/queued-not-dispatched 路径保持不变（ack channel 由 writer 任务 drop → ack_rx Err → ClientGone；guard 对已 drain entry 的 abort_downstream 无操作）。
- **sender 审计（全 server.rs）**：生产代码中事件 sender 仅 line 215 创建与 line 236 clone；`:501`、`:647`、`:669`、`:771`、`:806`、`:838` 的 `entry.tx.clone()` 与 `:688`、`:722` 的 `entry.tx.send(...)` 均在**同步函数**（`on_request_written`/`handle_inbound`/`handle_response`/`handle_sse_*`/`handle_target_result`/`mark_closed`，无 `.await`）内把事件立即交给局部 `terminal`/`deliver_terminal`/`tx.send`，返回前释放，不跨 await、不驻留 future；`deliver_terminal`（1162）同步 send；`writer_tx` 克隆（442 等）为无关有界写队列；line 1861 的 `(tx, rx)` 位于 `#[cfg(test)] mod tests`（L1822+），非生产。未发现其他跨 await sender 克隆/泄漏。
- **两条新回归（SE 独立实跑通过，tests/tunnel_e2e.rs 现 22 项）**：
  1. `inflight_request_returns_client_gone_when_raw_client_disconnects_before_any_response`（L2087）：真实 `perform_client_handshake`/`accept_tunnel` + raw 客户端，读到 REQUEST 且轮询确认 `target.requests=1/target.inFlight=1`（确保已 dispatched 而非未入队早退）→ drop RawPeer reader+writer 两半（不发送 RESPONSE/ABORT/TARGET_RESULT，服务端 reader EOF）→ **`timeout(2s, request_task)` 内返回 `Err(TunnelRequestError::ClientGone)`、elapsed≤2s**；`session.is_closed()` true、`session.closed()` watch true；settled 指标断言 `tunnel.opens=1/closes=1/active=0`、`target.requests=1`、`target.inFlight=0`、`target.failures=0`、`errors.target=0`、errors 总数=1 且仅 `tunnel.connection=1`（target/tunnel.receive/tunnel.heartbeat/tunnel.client 均 0），packets_out REQUEST=1、packets_in TARGET_RESULT=0 且 ABORT=0；已关闭会话再次 request 立即 Err(ClientGone)；随后新客户端 + mock 目标 `GET /ok` 成功；最终 target.requests=1（后续请求为 untracked 不计 target 指标）、failures=0、errors=1、inFlight=0，证明无遗留 entry/任务且服务端可继续。
  2. `inflight_request_returns_client_gone_when_real_client_shuts_down_during_delayed_target`（L2300）：真实 `run_client_connection` 隧道，目标 `/delay/15000` 挂起 15s（target_response_header_timeout_ms=30000 排除目标超时干扰），轮询确认 target.inFlight=1 且 session 未关；仅取消 `tunnel.shutdown`（不调用 server session.close()）→ client_task 以 `ClientRunError::Shutdown` 退出/drop 整条 duplex；`timeout(2s, request_task)` 内 `Err(ClientGone)`、elapsed≤2s、session.is_closed true；settled 指标同上（opens1/closes1/active0、target.requests1/inFlight0/failures0/errors.target0、errors 仅 tunnel.connection）；重建真实隧道 `GET /ok` 成功。测试注释与断言明确覆盖“仅凭 EOF 收敛、不发送该流 TARGET_RESULT/RESPONSE”。
- **指标/信用无回归**：上述两测试均断言 target.inFlight 归零、failures/errors.target 不增、仅 tunnel.connection 错误、无 TARGET_RESULT/ABORT 发送、无重复 outcome/credit；既有 20 项 e2e（含 t63 的 raw-peer 1B×1MiB、writer 阻塞 reader 响应、写失败分类、超大响应头、取消回滚等）与 lib 8 项全部继续通过；SSE 路径行为不变（mark_closed drain entry.tx→rx 关闭→TunnelChunkStream ClientGone；本次未改）。
- **红测证据核对**：t79 报告称修复前两条测试均以 `Elapsed`（约 2.03s timeout）失败、修复后 0.02s 通过。SE 在 `docs/reviews/evidence/` 未发现 t79 归档目录/红测日志（仅 t73-wp05 既有证据），本轮不能独立复现红测（不改实现/测试为评审边界）；但根因与 `drop(tx)` 唯一逻辑改动完全对应（局部 tx 是唯一额外 sender），修复后两条测试与全部既有回归独立实跑通过。**建议 TSE 补验时要求归档红测证据（或在隔离副本应用/移除 `drop(tx)` 复跑两条测试）并记录；不阻断本复审。**
- **独立复测**：`test -p httpx-tunnel` exit 0 → **lib 8 passed（1.85s）+ tests/tunnel_e2e.rs 22 passed（4.15s，原 20+新 2）+ Doc-tests 1 passed（0.20s）= 31 passed, 0 failed, 0 ignored**；`check -p httpx-tunnel --all-targets` exit 0；`fmt -p httpx-tunnel -- --check` exit 0；`clippy -p httpx-tunnel --all-targets -- -D warnings` exit 0；`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-tunnel` exit 0（均无 warning/error 行）；`tree -p httpx-tunnel -e normal --prefix none` 211 行、reqwest/aws-lc/openssl/native-tls 0 命中；10 文件快照（tunnel crate）评审期间未变；root Cargo.toml/`crates/httpx-tunnel/Cargo.toml`/origin 未改。**Cargo.lock 说明**：t82 开始核对时 lock=50,958B/215/`37f773e4…`（与 t79 一致）；SE 运行 cargo 期间并行任务于 10:27:55 改 `crates/httpx-server/Cargo.toml`（新增 argon2/rand/sha2/hex）并由 cargo 于 10:28:13 更新 lock 为 56,488B/239/`4cc3f2ee4c55856f…`（仅新增 httpx-server 认证相关依赖的传递包）；tunnel crate 的 10 文件哈希不变，t79 未改任何 Cargo.toml/lock；TSE 补验请在无并行改动窗口核对 lock 归属并记录当前实际值（不得把并行依赖增量归因于 t79）。

## 2. Findings

**无新 findings（0 条）。** t79 为 SE t78 R-01 确认的 WP-05 真实缺陷之受控修复；修复正确、回归充分、指标/信用一致。

## 3. 文档补记（授权范围内，已执行）

- `docs/architecture.md` §9.7：新增「t79 受控修复（SE t82 复审通过，2026-12-21）——request_with_ctx 客户端断连不再挂起」条目：局部 tx 根因、插入后立即 drop(tx)（server.rs:254-259）、sender 审计结论、mark_closed drain→rx None→ClientGone、Cancelled outcome 恰一次/无重复 credit/error、WP-06 `select!(request_future / session.closed())` 保留为防御、受控后续不改写 t64/t73 历史、TSE 补验后 PM 关闭缺陷项。
- `docs/wbs-wave2.md` WP-05 增「t79 断连挂起受控修复（SE t82 复审通过，2026-12-21）」段：修复/审计/指标、两条新回归与 31 passed、Proxy 规避保留、TSE 补验（红测证据归档/direct tunnel ClientGone/proxy 断连回归）后 PM 关闭。
- `protocol.md` 未改：本次修复为服务端实现兑现既有“客户端断连→在途请求返回 ClientGone/取消”语义，不改变线协议/§8.3 规范；architecture §9.7 已补记。`review-log.md` 新增本复审与文档补记记录。
- 未改 t62/t64/t73 原记录（历史结论保留）；t64 未发现该边界的遗漏由本受控修复闭合，不追溯改写 t64 pass。

## 4. 观察/交接（非阻断）

- **红测证据归档缺口**：t79 红测（修复前 2.03s Elapsed）未随 evidence 目录归档；SE 已独立验证 green（31 passed）与根因对应，TSE 补验时建议：① 核对 10 文件哈希（server.rs `5cef7b1cb4fba4b1…`/89,284B、tests `cb9519490b757796…`/105,137B；其余 8 文件与 t64/t73 一致）；② 复跑 31 tests/check/fmt -p/clippy/doc/tree；③ 归档红测证据或在隔离副本验证（生产仅 `drop(tx)` 一行逻辑变化）；④ 真实代理链路（t80 修复后 WP-06）client loss 在途 502、mid-SSE 断连、direct tunnel 两回归、tunnel.opens/closes/target.inFlight/errors 指标与 credit 抵扣；⑤ 随后由 PM 关闭缺陷项并补签/终签。
- **Proxy 防御保留**：WP-06 service 的 `select!(biased request_future / session.closed())` 仍应保留（即使 WP-05 已修，用于尽快收敛/取消在途 future；biased 保证成功结果优先）；t81 的 WP-06 复审将复核其与修复后的行为一致。
- **WP-05 三签状态**：t64 SE pass（历史快照）+ t73 TSE passed（历史快照）已具备；t79 为受控后续，新增此 t82 SE pass 补充，需 PM 另建 TSE 补验（签 2 补充）后由 PM 关闭缺陷项/最终签署；在补验前 WP-05 不宣称最终三签齐全。
- 其它：本次未修改 `client.rs`/`forward.rs`/`error.rs` 等；t63/t64 关于 SseQueue 双硬上界、writer 直发/pending credits、编码失败映射、queued 回滚等结论不受影响；`crates/httpx-tunnel/Cargo.toml`（1,209B/`50ef2d48088f…`）与 root Cargo.toml（4,757B/`1918f5735c84…`）/origin 未变；Cargo.lock 在 t82 开始时为 50,958B/215/`37f773e4ddcc…`，评审期间因并行 `crates/httpx-server/Cargo.toml` 新增 argon2/rand/sha2/hex 于 10:27:55 变更、cargo 解析于 10:28:13 更新为 56,488B/239/`4cc3f2ee4c55…`（非 t79 引入；TSE 记录实际值并归属）。

## 5. Gate 记录（WP-05 / t79 / t82）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 修复（backend-core，t79） | 已提供 | 仅改 server.rs（89,284B/`5cef7b1c…`）+ tests/tunnel_e2e.rs（105,137B/`cb951949…`）；报告 drop(tx)+why、sender 审计、2 新断连回归、红测（修复前 2.03s Elapsed/修复后 0.02s）、31 passed/check/fmt/clippy/doc/tree 过；SE 独立复跑 31 passed 与工具链全过、哈希核对一致 |
| SE 复审（t82） | **pass（复审通过；缺陷项 SE 侧关闭）** | 根因/唯一改动/drop(tx) 位置正确；sender 全审计无其它跨 await 泄漏；mark_closed→rx None→disarm→ClientGone；Cancelled outcome 恰一次/无重复；两条新回归独立实跑通过（指标/信用/无 ABORT·TARGET_RESULT/新客户端恢复）；既有 20 e2e + lib8 + doctest1 全通过；无新 findings；红测归档观察已记录；architecture §9.7/WBS 已补记 |
| TSE 签 2 补验 | **待进行** | PM 另建；按 §4 核对/复跑/归档红测/真实链路与 WP-06 对比；通过后 PM 关闭缺陷项 |
| PM 最终签署（签 3） | **pending** | 待 TSE 补验 passed 后关闭缺陷项并完成 WP-05 最终签署；原 t64/t73 历史不改写 |
| Gate 结论 | **SE 复审 PASS（t79 缺陷修复确认；WP-05 补验/终签待完成）** | 不代签 TSE/PM；SE 仅写 `new/docs/reviews/` + 授权 architecture/WBS 补记，未改实现/测试/Cargo.lock/origin |

*Review Record t82 · SE · 2026-12-21（WP-05 t79 断连挂起修复复审，verdict=pass；无新 findings；t79 受控后续，不改写 t64/t73 历史）；仅写 docs/reviews 与授权 docs 补记。*