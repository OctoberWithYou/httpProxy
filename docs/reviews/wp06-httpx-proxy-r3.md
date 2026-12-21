# Review Record — t92 · WP-06 `F-81-01 low` 修复 SE 快速复核（t90）

| 项 | 内容 |
|---|---|
| 被评任务 | `t90` WP-06 `F-81-01 low` 修复（关闭 t81 发现、t85 复现的 low 条件项；owner：backend-core，status=completed；仅改 `crates/httpx-proxy/src/listener.rs` 与 `tests/proxy_e2e.rs` 2 文件） |
| 评审任务 | `t92` 快速复核（kind=review；reviewer：SE；attempt `3212658a-3faf-40c9-bca7-253857f7cfc2`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，11:22–11:34） |
| 背景 | SE t81 发现、TSE t85 复核的 WP-06 low F-81-01：`TunnelReject::Cancelled`（容量淘汰待定隧道连接/实例停止于 TLS 后预认证阶段）被通用 `Err(reject)` 误记 `tunnel.client` + warn；PM 11:00 WP-06 签署按 low 有条件接受，t90 为关闭条件项的受控后续；**不改写 t81 round 2 pass、t85 TSE passed、PM 11:00 历史** |
| 被评快照（7 文件；相对 t81/t85 仅 2 文件变更，评审期间哈希未变） | **变更（2）**：`src/listener.rs` **30,022B `a561c03217e2f2ab…`**（mtime 11:04:10）、`tests/proxy_e2e.rs` **139,879B `b92ac60088359044…`**（mtime 11:09:39）。**未变（5）**：`Cargo.toml` 1,347B `625b47e81fa9a7b5…`、`src/headers.rs` 13,832B `00d968791b574caa…`、`src/lib.rs` 4,524B `36d84ccb2f522e3d…`、`src/runtime.rs` 35,544B `03bc230b72b386a5…`、`src/service.rs` 25,896B `def0b516c74324fb…`（与 t81/t85 逐字节一致）。root `Cargo.toml` 4,757B/`1918f5735c845693…` 未变；共享 `Cargo.lock` **56,635B/239/**`5bf4805269f343a1…`（mtime 10:45:18）未变；`origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/`，未改实现/测试/Cargo.lock/origin |

## 1. 结论

- **SE 快速复核：`verdict = pass`（t90 修复正确；t81/t85 的 F-81-01 low 条件项 SE 侧 closed；无新 findings；无回归；可交 TSE 签 2 补验后由 PM 关闭条件项）。** 本次为受控后续变更（仅 1 处非功能指标/日志分类分支 + 2 条回归），不改变原 t81 pass/t85 passed 结论，不改写 PM 11:00 历史；不代签 TSE/PM。
- **修复分支核对（listener.rs:684-717）**：新增 `Err(TunnelReject::Cancelled)` 优先分支（位于通用 `Err(reject)` 之前）：仅 `debug!(target: "tunnel", instance_id, remote_ip, ...)`；**不调用 `runtime.metrics().error(...)`、不 warn、不 info**；用 `runtime.connection_token().is_cancelled()` 区分文案——true → `"tunnel pre-authentication cancelled by instance shutdown"`，false → `"pending tunnel connection evicted by admission control before authentication"`；随后返回，不产生 tunnel_opened/opens/active/connected 变化。通用 `Err(reject)`（705-717）保持原逻辑：`metrics.error(Some(instance_id), "tunnel.client")` + `warn!(target="tunnel", reason=%reject, "tunnel client rejected")`，未削弱 AUTH_FAILED/非法首帧/PreAuthTimeout/Io/Protocol 等拒绝计数。`accept_tls` 的 Failed/TimedOut 分支（TLS 阶段）未改；`Ok(session)` 认证成功路径（pending.mark_established/add_client/lease/closed 等待/opens/closes/active/connected）未改；Semaphore/FIFO 淘汰、HTTP 头超时/限额、runtime/service/headers/lib/Cargo.toml 均未改（5 文件哈希逐字节一致）。
- **`connection_token().is_cancelled()` 分类竞态评估**：`runtime.connection_token()` 返回运行时连接级父令牌 `conn_cancel`；`serve_tunnel_connection` 的 `session_cancel = conn_token.child_token()`。取消来源：实例 `finish_stop`/外部 cancel → 取消父令牌（`is_cancelled()==true`）；容量 FIFO 淘汰 → 仅取消 per-connection child（父未取消，`==false`）。`accept_tunnel` 返回 `Cancelled` 必然源于该 child 已取消；检查时若并发发生实例 shutdown，父令牌可能同时为 true，则一次淘汰的 debug 文案可能写成 shutdown（或反之），但**两种情况都走同一仅 debug、不计 metrics、不 warn 的分支**，仅 debug 文案在同时竞态下可能不精确，无功能/指标/日志级别风险；非取消拒绝不会落入该分支（仅 `Cancelled` 变体匹配）。非阻断观察。
- **新回归核对（tests/proxy_e2e.rs；真实 TLS + 自定义 CaptureSubscriber；无新依赖）**：
  - **捕获机制**：`CaptureSubscriber` 实现 `tracing::Subscriber`（`enabled→true`、`event` 用 MessageVisitor 提取 `message` 字段，记录 level/target/message 到 `Arc<Mutex<Vec<CapturedLog>>>`；其余 span 方法空实现），测试用 `#[tokio::test]` current_thread runtime + `tracing::dispatcher::set_default(&dispatch)` 线程本地 dispatch 捕获同线程 listener 任务日志；辅助 `tunnel_warn_or_error_logs`、`tunnel_debug_contains`、`tunnel_rejected_warn_count`。断言既检查捕获到具体 DEBUG 文案，也检查 WARN/ERROR 集合与 metrics，故不是“捕获为空即通过”的假绿；未新增依赖（Cargo.toml 未变），过滤只限 target=="tunnel"+level/消息匹配，未屏蔽其他失败。
  - **① `pending_preauth_tunnel_connections_evicted_or_cancelled_do_not_count_tunnel_client_errors`**（真实 TLS）：用 `MAX_TUNNEL_CONNECTIONS=64` 条 TLS 已完成但绝不发 CLIENT_HELLO 的待定隧道连接填满名额（断言 active_tunnel=64、errors.tunnel.client=0、opens=0、active=0、connected=0、target 未收请求）；第 65 条真实客户端完成 TLS+认证触发 FIFO 淘汰最旧待定连接 → 捕获 DEBUG target=tunnel `"evicted by admission control before authentication"`、捕获 tunnel WARN/ERROR 为空、`errors.tunnel.client=0`、errors=0、tunnel.opens=1、closes=0、active=1、connectedClients=1、active_tunnel=64；替代客户端 HTTPS `/ok` 200/body 正确。随后外部 `cancel` → 剩余待定连接取消，捕获 `"cancelled by instance shutdown"` DEBUG、客户端 Disconnected、active_tunnel→0、connected→0、active_proxy→0、仍无 tunnel WARN/ERROR、errors.tunnel.client=0、errors=0、opens=1/closes=1/active=0；join/finish_stop 后新实例正常客户端认证 connected=1、HTTPS `/ok` 200、errors.tunnel.client=0。**SE 独立实跑通过（e2e 22 项整体 10.53s）**。
  - **② `real_tunnel_rejects_other_than_cancel_still_count_tunnel_client_and_warn`**（真实 TLS，~10.18s 含 10s TLS 握手超时）：①明文 HTTP 到隧道 TLS 端口 → `accept_tls` Failed 计 tunnel.client=1；②真实 TLS+16 字符错误令牌 → accept_tunnel Rejected(AUTH_FAILED) 计 1 + `"tunnel client rejected"` WARN；③真实 TLS+10B 全零非法预认证首帧 → 计 1 + WARN；④隧道端口静默 TCP → 10s 握手 HandshakeTimeout/TimedOut 仍计 1（elapsed∈[10s−1s,10s+4s]）。合计 `errors.tunnel.client=4`、tunnel.opens=0、active=0、connected=0、active_tunnel=0、`rejected_warns>=2`（AUTH_FAILED+非法首帧；TLS Failed 仅 debug、TLS timeout 为另一 warn 文案）；随后正常客户端认证+/ok 200 成功、tunnel.client 保持 4、opens=1/active=1/connected=1。**SE 独立实跑通过**。
  - **修复前失败逻辑判断（无假绿）**：修复前 `TunnelReject::Cancelled` 落入通用 Err(reject) → 会产生 `tunnel.client` error + `"tunnel client rejected"` WARN；回归①明确断言 `errors.tunnel.client=0` 且捕获的 tunnel WARN/ERROR 为空，并断言捕获到 evicted/cancelled 的 DEBUG（证明捕获器有效），故修复前必然失败；回归②验证其他拒绝仍计数+warn，防止为消除误记而整体静默取消/拒绝。两测试真实 TLS/FIFO/外部 cancel，非 mock 自证。
- **独立复测**：`test -p httpx-proxy` exit 0 → lib **10 passed**（0.07s）+ proxy_e2e **22 passed**（10.53s；原 20 保持 + 新 2）+ doctest 0 = **32 passed, 0 failed, 0 ignored**；`check -p httpx-proxy --all-targets` exit 0；`fmt -p httpx-proxy -- --check` exit 0；`clippy -p httpx-proxy --all-targets -- -D warnings` exit 0；`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-proxy` exit 0；`tree -p httpx-proxy -e normal --prefix none` 282 行、reqwest/aws-lc/openssl/native-tls 0 命中；2 个变更文件哈希与 t90 声明一致，其余 5 文件与 t81/t85 逐字节一致；root Cargo.toml/Cargo.lock/origin 未改。

## 2. Findings

**无新 findings（0 条）。** t81/t85 的 F-81-01 low 在 SE 侧确认 closed。

## 3. 观察/交接（非阻断）

- **debug 文案并发竞态**：`connection_token().is_cancelled()` 在实例 shutdown 与容量淘汰恰好同时发生时可把文案归到另一类（仍仅 debug、无 metrics/warn）；仅诊断文字不精确，不影响条件项关闭。如需绝对归因可在淘汰/关闭处携带取消原因枚举，非必需。
- **TSE 签 2 补验建议**：① 核对 7 文件哈希（listener `a561c03217e2f2ab…`/30,022B、tests `b92ac60088359044…`/139,879B；Cargo.toml `625b47e8…`、headers `00d96879…`、lib `36d84ccb…`、runtime `03bc230b…`、service `def0b516…` 与 t81/t85 一致）、root Cargo.toml/Cargo.lock/origin；② 独立复跑 `test -p httpx-proxy` 32 passed（10+22）、check --all-targets、fmt -p --check、clippy -D warnings、doc、tree 282 行；③ 复跑/确认两条新回归（真实 TLS 64 条待定→第 65 条淘汰 DEBUG evicted/无 tunnel WARN·ERROR/tunnel.client=0/替代客户端 /ok；外部 cancel DEBUG cancelled/active归零/无错误；明文/错误令牌/非法首帧/10s 静默→tunnel.client=4+WARN、正常客户端 /ok）；④ 可独立验证修复前会失败（隔离副本临时移除 Cancelled 分支或逻辑判断）并归档证据；⑤ 与 t85 的 WP-06 证据合并记录 TSE 补验；通过后由 PM 关闭 F-81-01 条件项并更新 WP-06 签署记录（不改写 t81/t85/11:00 历史）。
- 其它 WP-06 事项（F-81-01 之外的旧观察：256/64 硬上限、evict 边界竞态、`acquire()` 500ms 等）已在 t81/t85 记录，本轮不变；t92 不改动这些语义。
- **范围/历史**：t90 仅改 listener.rs（+tunnel Cancelled 分支、import TunnelReject）+ tests；其余 5 文件逐字节一致；t81 round 2 pass、t85 TSE passed（F-81-01 open 非阻断）、PM 11:00 有条件签署均保留；本次为关闭该 low 条件项的受控后续，SE/TSE/PM 不互代签。

## 4. Gate 记录（WP-06 / t92）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 修复（backend-core，t90） | 已提供 | 仅 listener.rs（+TunnelReject 分支仅 debug、connection_token 区分文案）+ tests（CaptureSubscriber + 2 真实 TLS 回归）；报告 32 tests/check/fmt -p/clippy/doc/tree 过；SE 独立复跑 32 passed（lib10+e2e22，e2e 10.53s）、check/fmt -p/clippy/doc exit0、tree 282、哈希/root/lock/origin 核对一致 |
| SE 快速复核（t92） | **pass（F-81-01 low 条件项 SE 侧 closed）** | 修复分支仅 debug、不 metrics.error/warn/info；其他拒绝计数+warn 保持；connection_token 分类竞态仅 debug 文案、无功能/指标风险；两回归真实 TLS/捕获有效/无假绿；无新 findings；可交 TSE 补验后 PM 关闭条件项 |
| TSE 签 2 补验 | **待进行** | PM 另建；按 §3 核对/复跑/修复前失败验证/归档；通过后 PM 关闭 F-81-01 条件项并完成/更新 WP-06 签署记录 |
| PM 签署/条件项关闭 | **pending（原 11:00 有条件签署保留）** | 待 TSE 补验 passed 后关闭 F-81-01；不改写历史；WP-06 三签最终状态由 PM 记录 |
| Gate 结论 | **SE 快速复核 PASS；WP-06 F-81-01 low 条件项 SE 侧已关闭，待 TSE 补验 + PM 关闭/终签** | 不代签 TSE/PM；SE 仅写 `new/docs/reviews/`（本记录+review-log），未改实现/测试/Cargo.lock/origin |

*Review Record t92 · SE · 2026-12-21（WP-06 F-81-01 low 修复快速复核，verdict=pass；无新 findings；t81/t85/PM 11:00 历史不改写）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*