# Review Record — t81 · WP-06 `httpx-proxy` SE 评审 · round 2（t80 修复轮）

| 项 | 内容 |
|---|---|
| 被评任务 | `t80` repair-round-2（修复 `t70` WP-06，针对 t78 F-01 medium；owner：backend-core，status=completed；仅改 `new/crates/httpx-proxy/**` 4 文件：lib.rs、listener.rs、runtime.rs、tests/proxy_e2e.rs） |
| 评审任务 | `t81` review round 2（kind=review；reviewer：SE；attempt `1fb1a745-00ec-46db-b5f6-683cbe82635e`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，10:37–10:52） |
| 适用门禁 | `quality-gate.md` v1.0；`architecture.md` §5.4/§9.2/§9.3/§9.5、`wbs-wave2.md` WP-06、`protocol.md`、`requirements.md` R-79/R-139 等；t78 R-01/R-02 裁定与 PM 同意的 R-02 契约澄清（已同步 requirements AC-79.2/architecture §9.2/WBS WP-06） |
| 被评快照（7 文件；相对 t78/t70 仅 4 文件变更，评审期间哈希未变） | **变更（4）**：`src/lib.rs` **4,524B `36d84ccb2f522e3d…`**（40 行，10:28:13）、`src/listener.rs` **28,602B `2847c1b15d42ef28…`**（621 行，10:33:17）、`src/runtime.rs` **35,544B `03bc230b72b386a5…`**（806 行，10:29:21）、`tests/proxy_e2e.rs` **122,225B `7f772c27cca0b20a…`**（3,207 行，10:34:00）。**未变（3）**：`Cargo.toml` 1,347B `625b47e81fa9a7b5…`、`src/headers.rs` 13,832B `00d968791b574caa…`、`src/service.rs` 25,896B `def0b516c74324fb…`（service 管线/SSE/SseBridge 逐字节未改）。root `Cargo.toml` 4,757B/`1918f5735c845693…` 未变；`crates/httpx-proxy/Cargo.toml` 未变；`origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变。**Cargo.lock 说明**：当前 56,488B/239 name/`4cc3f2ee4c55856f…`（mtime 10:28:13），系并行工作流于 10:27:55 修改 `crates/httpx-server/Cargo.toml`（新增 argon2/rand/sha2/hex，WP-09 认证等）后 cargo 解析出的 httpx-server 新依赖传递闭包；非 t78/t80 的 proxy 改动（proxy Cargo.toml/root Cargo.toml 未改；t78 时 lock=50,958B/215/`37f773e4…`）；TSE 在无并行窗口记录实际值并归属，不归因 WP-06。**工作区 fmt --all**：因并行 `httpx-server` 新文件（auth/middleware/audit 等）尚未 rustfmt，`fmt --all -- --check` 当前 exit=1（输出均为 httpx-server 文件 diff，非 WP-06）；SE 已单独运行 `fmt -p httpx-proxy -- --check` exit 0，WP-06 变更文件本身格式合格；TSE 需在整合窗口复核全工作区 fmt（由对应并行任务修复其文件格式）。SE 仅写 `new/docs/reviews/`；未改实现/测试/依赖/Cargo.lock/origin |

## 1. 结论

- **SE review（round 2）：`verdict = pass`（签 1 通过；t78 F-01 medium 已 closed；无回归；新发现仅 1 项 low 非阻断 F-81-01；可进入 TSE 独立验证）。** t80 修复覆盖 t78 F-01 的 ①②③，新增 4 条真实 TLS/慢头/洪泛回归；service/runtime 原语义与 R-01/R-02 裁定保持。
- **F-01（t78 medium）closed —— 代理/隧道入口超时、头限额与连接并发上限**：
  - **常量与导出**（`lib.rs` 重导出，带 why 文档）：`TLS_HANDSHAKE_TIMEOUT=10s`、`HTTP_HEADER_READ_TIMEOUT=10s`（头读取总时限，覆盖静默/半行/慢滴头，非按字节 idle）、`MAX_HTTP_HEADERS=100`、`MAX_HTTP_HEADER_SIZE=32KiB`（超限 431）、`MAX_HTTP_BUFFER_SIZE=64KiB`（≥hyper 最小 8192 且 >头上限）、`MAX_PROXY_CONNECTIONS=256`、`MAX_TUNNEL_CONNECTIONS=64`、`ADMISSION_EVICTION_WAIT=500ms`。
  - **HTTP 头防护**（`listener.rs:485-496`）：`http1::Builder::new()` 显式 `.timer(TokioTimer::new())`（why 注释：hyper 配置 header_read_timeout 而缺 Timer 会 panic）、`.header_read_timeout(HTTP_HEADER_READ_TIMEOUT)`、`.max_headers(100)`、`.max_header_size(32KiB)`、`.max_buf_size(64KiB)`；超限由 hyper 431 并关闭，测试验证 431、任务/名额释放、随后正常 /ok 成功。连接任务仍 select `conn_token.cancelled()`，取消立即 drop 连接及 handler future（RequestLifecycle/SseBridge Drop 清理）。
  - **TLS 握手取消感知**（`listener.rs:226-252`）：新 `accept_tls(acceptor, tcp, &conn_token)`：`tokio::select! biased cancel => Cancelled; timeout(10s, acceptor.accept(tcp)) => Ok/Failed/TimedOut`；proxy 与 tunnel 两端口均改用；取消立即 drop acceptor future/TCP，不再等 10s。proxy Cancelled 仅 debug；tunnel Cancelled 仅 debug 不记 tunnel.client，Failed/TimedOut 仍记 tunnel.client（与既有语义一致）。
  - **连接上限 + 待定连接 FIFO 淘汰**（`listener.rs:105-224,287-352,354-433,521-596`）：每端口独立 `ConnectionAdmission = Arc<Semaphore> + PendingRegistry`；`acquire()` 先 `try_acquire_owned`，满时 `evict_oldest()` 取消最旧待定连接的 per-connection child token，再 `timeout(500ms, acquire_owned)`；无待定可淘汰（全为已建立连接）或等待超时返回 None → 丢弃新 TCP（debug 日志）。permit 随连接任务持有至结束/取消/abort，硬上界严格（测试监视线程实测 `active_proxy_connections ≤ MAX_PROXY_CONNECTIONS`）。`PendingConnection.mark_established()` 在 proxy `service_fn` 首次调用（完整首个请求头解析后）或 tunnel `accept_tunnel Ok` 时调用，从候选队列移除；任务提前结束/取消由 `Drop` 幂等移除。`register` 在 permit 取得并再次检查 accepting 之后。Tunnel 端口 TLS/预认证待定连接同样可被淘汰，已认证会话不移出（established）。
  - **运行时计数**（`runtime.rs`）：新增 `active_proxy_connections/active_tunnel_connections` AtomicUsize + RAII `ConnectionTaskGuard`（`track_proxy_connection()/track_tunnel_connection()`，Drop 饱和递减）与公开 getter；正常结束、取消、finish_stop abort 均释放；仅计数辅助，不改变既有 inflight/concurrency/ClientLease/round-robin/停止逻辑。
  - **新回归（4 条真实 TLS e2e，SE 独立实跑通过）**：`tls_http_header_read_timeout_closes_silent_and_trickle_header_connections_and_releases_slots`（TLS 后不发头/首字节+每 400ms 1 字节慢滴头 → header_read_timeout 总时限关闭，任务/名额释放，正常 /ok 仍成功）；`flood_of_half_open_and_slow_header_connections_is_bounded_and_ok_still_succeeds`（MAX_PROXY_CONNECTIONS 条不发 ClientHello 的 TCP 半开填满 → 16 条慢 TLS 替换淘汰旧待定、32 条超限 TCP 触发淘汰但 active 始终≤上限；监控线程采样 max≤MAX；随后正常客户端淘汰待定并成功 /ok）；`oversized_or_too_many_http_headers_are_rejected_with_431_and_do_not_affect_normal_requests`（头数超限/单头>32KiB → HTTP/1.1 431 关闭、不转发、任务释放、正常 /ok 仍成功）；`stalled_tls_handshakes_are_cancelled_promptly_on_connection_cancel_for_proxy_and_tunnel`（proxy+tunnel 各一条不发 ClientHello 的 TLS 连接，外部 cancel → 两端口 active 快速归零且远小于 10s、tunnel.client 不因握手取消增加、tunnel.opens=0、join 完成）。全部通过（e2e 20 项 10.25s）。
- **R-01/R-02 复核**：service.rs 未改（`def0b516c743…` 与 t78 一致），`select!(biased request_future / session.closed())` 防御保留；WP-05 t79 修复已由 t82 SE 复审 pass（可直接 tunnel 返回 ClientGone），proxy 行为不变。R-02 契约澄清已按 PM 同意写入 requirements AC-79.2/architecture §9.2/WBS WP-06（t77 期间完成）；并发计数顺序/指标语义未改，TSE 按澄清口径验证。
- **独立复测**：`test -p httpx-proxy` exit 0 → lib **10 passed**（0.07s）+ proxy_e2e **20 passed**（10.25s；t78 时 16，+4 新）+ doctest 0 = **30 passed, 0 failed, 0 ignored**；`check -p httpx-proxy --all-targets` exit 0；`clippy -p httpx-proxy --all-targets -- -D warnings` exit 0 零告警；`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-proxy` exit 0；`fmt -p httpx-proxy -- --check` exit 0（`fmt --all` 失败源于并行 httpx-server 文件，见头表）；`tree -p httpx-proxy -e normal --prefix none` 282 行、无 reqwest/aws-lc/openssl/native-tls；生产源码扫描仅 runtime 测试模块（L640+）有 expect，生产无 TODO/占位/unwrap/expect/panic/allow/unsafe（lib.rs:40 `#![forbid(unsafe_code)]`）；7 文件哈希评审期间未变（4 变更与 t80 声明一致、3 未变），origin 未改。

## 2. Findings

| id | severity | 状态 | 位置/问题/requiredFix |
|---|---|---|---|
| F-81-01 | **low（新，非阻断）** | open（允许随 TSE 或后续小修） | `new/crates/httpx-proxy/src/listener.rs:684-694`（tunnel `serve_tunnel_connection` 的 `Err(reject)` 分支）：`accept_tunnel` 因取消返回 `TunnelReject::Cancelled` 时（例如容量满时本端淘汰最旧待定隧道连接、或实例停止/外部 cancel 发生在 TLS 已完成但预认证 CLIENT_HELLO 尚未完成期间），仍执行 `runtime.metrics().error(Some(instance_id), "tunnel.client")` 并 `warn!("tunnel client rejected")`。这属服务端主动取消，不是客户端失败，且与同文件 TLS 取消分支“取消不计 tunnel.client”的原则不一致；半开隧道洪泛下会用服务端淘汰噪声抬高 errors.tunnel.client/日志 warn。**requiredFix**：在 `Err(reject)` 中先匹配 `TunnelReject::Cancelled` → 仅 debug（可选区分 shutdown/容量淘汰文案），不记 `tunnel.client`、不 warn；其余拒绝（PreAuthTimeout/AuthFailed/Protocol/Io 等）保持 warn+metrics。补测试：TLS 已建立但未发 CLIENT_HELLO 的待定隧道连接被容量淘汰/实例 cancel → `errors.tunnel.client` 不增、无 tunnel_opened；TLS Failed/TimedOut/认证失败仍计数。低严重度，不影响本轮 F-01 关闭与 pass。 |

**无 medium/high/blocker 新 findings。** t78 F-01 medium closed；F-81-01 low 可在 TSE 前/后由 backend-core 小修。

## 3. 观察项（非阻断，供 TSE/后续）

- **淘汰边界竞态**：evict 与 mark_established 并发时，若 evict 先 pop 并取消 token，即使该连接恰在同一时刻完成首个完整头/认证，也可能被视为“待定”取消（service_fn 已进入时其取消分支也可能中断刚到的请求；连接结果与取消在 select 中非 biased，二者同时就绪随机）。这是容量淘汰的固有边界（eviction 发生时它仍属待定）；洪泛回归证明正常新请求总能淘汰最旧待定并成功。TSE 可做高并发边界压力，观察个别连接被重置不影响整体可用性；若需要更严格可把 established 标记前移到解析层（hyper 不提供回调前不可行）或取消前二次检查 pending 标志，当前不阻断。
- **硬上限的产品语义**：每实例 `MAX_PROXY_CONNECTIONS=256`、`MAX_TUNNEL_CONNECTIONS=64` 为常量，不可配置；已建立连接（含 keep-alive 空闲/已认证空闲隧道客户端）永不被淘汰，若被 256/64 个已建立连接占满，新连接会被直接关闭（debug 日志），不会返回 HTTP 503。需确认符合产品容量预期，TSE 实测上限满/建立连接占满/大量在线客户端（第 65 个隧道客户端被拒）并在架构/WBS/运维文档补记这些默认值（t81 inScope 仅 reviews，未改 architecture）。建议后续如需更高容量/可配置，走 WP-09/10 配置演进。
- **`acquire()` 等待 500ms 在 accept 循环内、不监听取消令牌**：满名额淘汰待定连接后最多等 500ms permit 释放；期间 accept 循环不处理新连接/取消，但被淘汰连接正常毫秒级退出，且 finish_stop/监听关闭最多延迟 500ms（在 5s/6s 预算内）。非阻断。
- **取消 debug 文案**：proxy/tunnel 的 `TlsAcceptError::Cancelled` 记录为“cancelled by shutdown”，容量淘汰也走此分支（debug 级），语义略不精确；可与 F-81-01 一并改文案“shutdown/eviction”。
- **fmt --all 与 Cargo.lock 并行变化**：见头表；SE 仅验证 proxy fmt -p exit0、测试/工具链以当前共享 lock 跑通；TSE 在整合窗口复核全工作区 fmt/clippy/test 与 lock 归属，勿把并行 httpx-server 格式/依赖变化记到 WP-06。
- **TSE 必测扩展**：① 4 条新回归独立复跑并记录实际时间/active 上限；② 正常浏览器式请求头（含较大 Cookie/多值 Authorization）在 32KiB/100 头内不被误伤；超限 431 且不影响其他连接；③ 慢 TLS/慢头/半开洪泛期间健康检查/正常请求持续可用、active 计数与真实任务数一致、permit 无泄漏（含多次淘汰/取消后）；④ 淘汰最旧待定隧道连接时只断其未认证连接、已认证客户端与 round-robin/绑定不受影响；⑤ R-02 并发口径（target 实际并发/`target.inFlight` 峰值=2、gaugePeaks 记录实测不锁==2）；⑥ R-01：proxy 断连 502/恢复、mid-SSE 断连、WP-05 t79 修复后 direct tunnel ClientGone；⑦ 16 项原 e2e 语义回归 + 8MiB/20 并发/真实 TLS 双端口/外部 cancel/端口释放；⑧ 30 tests/check/fmt -p/clippy/doc/tree 与快照；⑨ 新 low F-81-01 若修复则复核。
- **架构/WBS 文档补记建议**：可后续授权后在 architecture §9.2/WP-06 注记新增常量（10s 头超时、32KiB 头上限、64KiB 缓冲、100 头、256/64 连接上限、500ms 淘汰等待）与“已建立连接不淘汰/超限关新连接”语义；本轮仅写 reviews。

## 4. Gate 记录（WP-06 / t81）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 修复（backend-core，t80） | 已提供 | 4 文件变更（lib/listener/runtime/tests；service/headers/Cargo.toml 未变）；报告 F-01 ①②③ 实现与 4 新 TLS 回归、30 passed；SE 独立复跑 30 passed（10+20，e2e 10.25s）、check/clippy/doc/fmt -p/tree 过；快照哈希一致；lock/fmt --all 并行变化已记录归属 |
| SE review（t81，签 1） | **pass（round 2）** | t78 F-01 medium closed（头超时/头上限/缓冲上限/连接 Semaphore+FIFO 淘汰/TLS cancel-aware/active 计数 + 4 真实回归）；无回归；新 low F-81-01（预认证取消计入 tunnel.client）非阻断；R-01 select 保留、R-02 契约澄清已落 docs；可进入 TSE 独立验证 |
| TSE 验证（签 2） | **待进行** | PM 另建；建议核对 7 文件哈希（listener `2847c1b15d42…`/28,602B、runtime `03bc230b72b3…`/35,544B、lib `36d84ccb2f52…`/4,524B、tests `7f772c27cca0…`/122,225B；Cargo.toml/headers/service 与 t78 一致）、root Cargo.toml/origin、lock 当前实际归属；独立复跑 30 tests/check/fmt -p/clippy/doc/tree；§3 扩展项；F-81-01 修复/记账；随后 PM 签署 |
| PM 最终签署（签 3） | **pending** | 待 TSE passed |
| Gate 结论 | **SE review PASS（round 2）；WP-06 三签未齐全** | 不代签 TSE/PM；SE 仅写 `new/docs/reviews/`（本记录+review-log）；未改实现/测试/依赖/Cargo.lock/origin |

*Review Record t81 · SE · 2026-12-21（WP-06 round 2，verdict=pass；t78 F-01 medium closed；无新 medium/high/blocker；新 low F-81-01 非阻断）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*