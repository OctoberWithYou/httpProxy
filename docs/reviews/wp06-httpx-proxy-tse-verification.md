# TSE 验证记录 — WP-06 `httpx-proxy`（t80 修复后，SE t81 round 2 pass 快照；签 2）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-06 `httpx-proxy`**：实例代理入口（代理 TLS listener + 隧道 TLS listener）、白名单/方法/限额/头策略、在线客户端池（round-robin/租约）、并发上限与指标归属、Buffered/SSE 桥接与下游取消（owner：backend-core） |
| 轨迹 | `t70` 实现 → `t78` SE round 1 `needs_revision`（**F-01 medium**：代理入口无请求头读取时限/头限额、TLS 握手取消不敏感、连接并发无硬上界；R-01/R-02 裁定）→ `t80` repair-round-2 → **`t81` SE round 2 `verdict=pass`**（F-01 medium closed；无回归；新发现仅 **F-81-01 low 非阻断**；可进入 TSE；[`wp06-httpx-proxy-r2.md`](wp06-httpx-proxy-r2.md)）→ **`t85` TSE 独立验证（本记录；attempt 1，attempt_id `33220094-6044-4669-bf36-7b34ce78ad83`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 11:00 +08:00；F-81-01 low 有条件接受）→ `t90` 修复 → `t92` SE 快速复核 pass → **`t94` TSE 补验 passed（F-81-01 low closed）**（[`wp06-f81-01-tse-verification.md`](wp06-f81-01-tse-verification.md)）→ **PM 2026-12-21 11:41 +08:00 正式关闭 F-81-01 条件项；WP-06 三签齐全、无剩余条件项** |
| SE 评审（签 1） | [`wp06-httpx-proxy-r2.md`](wp06-httpx-proxy-r2.md)（mtime 10:41:30）：**`verdict=pass`**；t78 F-01 medium closed；无回归；仅 F-81-01 low 非阻断（open）；SE 独立复跑 30 passed（lib 10 + proxy_e2e 20，10.25s）、check/clippy/doc/fmt -p exit 0（当时 fmt --all 因并行 httpx-server WIP 失败）；tree 282 行无 reqwest/aws-lc/openssl/native-tls |
| 被验证快照（7 文件；相对 t78/t70 仅 4 文件变更） | **变更（4）**：`src/lib.rs` **4,524 B** `36d84ccb2f522e3d…`（40 行，mtime 10:28:13）；`src/listener.rs` **28,602 B** `2847c1b15d42ef28…`（621 行，10:33:17）；`src/runtime.rs` **35,544 B** `03bc230b72b386a5…`（806 行，10:29:21）；`tests/proxy_e2e.rs` **122,225 B** `7f772c27cca0b20a…`（3,207 行，10:34:00）。**未变（3，与 t78 逐字节一致）**：`Cargo.toml` 1,347 B/`625b47e81fa9a7b5…`、`src/headers.rs` 13,832 B/`00d968791b574caa…`、`src/service.rs` 25,896 B/`def0b516c74324fb…`。完整 64 位 SHA-256/大小/mtime 见 `evidence/t85-wp06/snapshot-sha256.txt` |
| 快照冻结 | **7/7 哈希/大小与 t81 记录一致**；全部 mtime ≤10:34:00 **早于 t81 记录 mtime 10:41:30（无 t81 后未复审改动）**；`crates/httpx-proxy` 递归仅 7 文件；初始 10:51:53、最终 10:56:37 复核 7/7 未变（changed=[] missing=[]；`post-snapshot.txt`）；TSE 未改任何实现/测试/配置/Cargo.lock/origin |
| 依赖/清单/锁上下文 | 根 `Cargo.toml` 4,757 B/`1918f5735c845693…`（mtime 22:40:03）未变；`crates/httpx-proxy/Cargo.toml` 1,347 B/`625b47e81fa9a7b5…`（09:46:13）未变；**无新增禁用依赖**：`tree -p httpx-proxy -e normal --prefix none` 282 行，reqwest/aws-lc/openssl/native-tls 均 0 命中（schannel 仅经 rustls-native-certs→httpx-tls；ring/rustls-webpki 为 rustls 依赖）。**根 `Cargo.lock`**：SE t81 报告时 56,488 B/239 包/`4cc3f2ee4c55856f…`（10:28:13，含并行 WP-09 httpx-server 认证依赖 argon2/rand/sha2/hex 等），t78 时 50,958 B/215/`37f773e4…`；**TSE 采集快照（10:51:53）与最终（10:56:37）实际为 56,635 B/239 包/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`（mtime 10:45:18）**——包数仍 239，系并行工作区解析更新（WP-09 等），**不属 WP-06 7 文件快照、不归因 proxy/t80**；TSE 未编辑 manifest/lock。详见 `lock-context.txt` |
| `origin` | 前后 status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`） |
| 证据目录 | [`evidence/t85-wp06/`](evidence/t85-wp06/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`lock-context.txt`、`context-at-start.txt`、`context-at-end.txt`、`results.txt`、`01-test.*`、`02-check-all-targets.*`、`03-fmt-crate.*`、`03b-fmt-all.*`、`04-clippy.*`、`05-doc.*`、`06-tree-normal.stdout.log`、`analysis.txt`、`source-read-01-listener.txt`、`source-read-02-builder-tunnel-runtime-r01.txt`、`source-read-03-runtime-service.txt`、`source-read-04-r01-select.txt`、`source-read-05-tests-key.txt`、`source-read-06-tests-new1.txt`、`source-read-07-tests-new2-concurrency.txt`、`source-read-08-f81-docs-scan.txt`、`docs-sync-r02.txt`、`final-check.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签 / Finding 状态

| 项 | 状态 | 说明 |
|---|---|---|
| SE review（t81，签 1） | **pass（round 2）** | t78 F-01 medium **closed**；无回归；新发现仅 **F-81-01 low 非阻断（open）**；可进入 TSE |
| TSE 验证（t85，签 2） | **passed** | 快照 7/7 匹配 t81、无 t81 后改动；独立复跑 **30 passed**（lib 10 + proxy_e2e 20，含 4 新真实 TLS 回归全过）；check/fmt -p/fmt --all/clippy/doc/tree exit 0；F-01 closed 复核通过；R-01/R-02 语义一致；原 lib10+16 e2e 无回归；F-81-01 low **open（t85 时不阻断签 2；后由 t94 补验 closed，见 §8）** |
| PM 最终签署（签 3） | **approved（2026-12-21 11:00 +08:00 有条件接受；2026-12-21 11:41 +08:00 条件完成、F-81-01 low 正式关闭）** | 2026-12-21 11:00 +08:00：PM 核对 SE t81 pass + TSE t85 passed 与最终 7 个 proxy 文件快照；独立只读复核 7/7 哈希与字节数一致（`ok=7 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无 blocker/high/medium。F-81-01 low 经 SE 判非阻断、TSE 记录 open，PM 记录**有条件接受**：最终验收前必须把 `TunnelReject::Cancelled` 改为仅 debug（不记 `tunnel.client`、不 warn；其余拒绝保持计数）并补 TLS 后预认证取消测试，由 SE/TSE 复核；不阻断本次签署。**后续完成**：backend-core t90 修复（仅 listener.rs 与 tests 2 文件变更）→ SE t92 pass（SE 侧 closed）→ TSE t94 passed（签 2，真实 TLS/红绿证据，无新 findings/回归）→ PM 于 2026-12-21 11:41 +08:00 独立复核 t94 7/7 快照后**正式关闭该条件项；WP-06 三签齐全、无剩余条件项，维持 PASSED（crate 级）**。原 11:00 有条件接受历史保留，详见 §8 与 `wp06-f81-01-tse-verification.md`。TSE 未代签 |
| 范围 | **crate 级真实 TLS/proxy+tunnel Session/目标转发 e2e** | WP-08/09/11 整机装配未就绪（t83 WP-08 failed 漂移、t75 WP-09 completed/t86 SE 评审 in progress、WP-11 未完成）；未启动真实 `httpx-server` 二进制或整机路由；详见 §6，不声称整机联调/R-xx/最终验收通过 |

## 1. t80 修复与 SE t81 结论（前置材料）

- **t78 F-01 medium（→ closed）**：① 请求头读取 10s 总时限 + 头数量/单头大小/缓冲硬上限；② TLS 握手 10s 超时 + cancel 感知（proxy+tunnel）；③ 入口连接并发硬上限 + 待定连接 FIFO 淘汰（已建立连接不被淘汰，正常请求不饿死）。
- **SE t81 round 2 pass**：确认 F-01 ①②③ 已修复、4 条新真实 TLS 回归通过、无回归；发现仅 **F-81-01 low**（tunnel `Err(reject)` 分支对 `TunnelReject::Cancelled` 仍记 `tunnel.client` + warn 的噪声），允许 TSE 或后续小修，不阻断；R-01/R-02 语义保持；SE 独立复跑 30 passed、check/clippy/doc/fmt -p exit 0、tree 282 行；当时 `fmt --all` 因并行 httpx-server WIP 失败（外部）。
- **R-02 文档已按 PM 同意同步**（t77 期间）：requirements AC-79.2 / architecture §9.2 / WBS WP-06 并发峰值口径；R-01 Proxy `select!(session.closed)` 防御保留。

## 2. 独立复跑（`D:\proxy\new`；证据 `results.txt`、各日志）

| 序 | 命令 | 退出码 | 实测结果 |
|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-proxy` | **0** | 86.6s（含重编译/等待；`Compiling httpx-tunnel` + `Compiling httpx-proxy`，Finished test 1m13s）；unittests src\lib.rs **10 passed**（0.06s）+ tests\proxy_e2e.rs **20 passed**（10.22s；原 16 + 新 4）+ Doc-tests **0 passed**（0.00s，crate 无 doctest）= **30 passed, 0 failed, 0 ignored**；无 warning/error；原 lib 10 + 原 16 e2e 全部继续通过 |
| 02 | `scripts\cargo.ps1 check -p httpx-proxy --all-targets` | **0** | 7.7s（Checking httpx-tunnel/httpx-proxy；Finished dev 7.15s）；无 warning/error |
| 03 | `scripts\cargo.ps1 fmt -p httpx-proxy -- --check` | **0** | 0.9s；stdout/stderr 空（无 diff） |
| 03b | `scripts\cargo.ps1 fmt --all -- --check` | **0** | 1.9s；stdout/stderr 空（全工作区无 diff）——TSE 复跑时并行 httpx-server WIP 已稳定，整仓 fmt 通过；SE t81 时曾因并行 WIP 失败，现不复现、不归因 WP-06 |
| 04 | `scripts\cargo.ps1 clippy -p httpx-proxy --all-targets -- -D warnings` | **0** | 6.3s；Finished dev 5.68s；0 warning/0 error |
| 05 | `RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps -p httpx-proxy` | **0** | 3.7s；Documenting httpx-proxy + Generated `target\doc\httpx_proxy\index.html`；无 warning/error |
| 06 | `scripts\cargo.ps1 tree -p httpx-proxy -e normal --prefix none` | **0** | 0.8s；**282 行**；内部 httpx-metrics/httpx-tunnel（→httpx-proto/httpx-tls/httpx-types）等；**reqwest 0、aws-lc 0、openssl 0、native-tls 0**；schannel 仅经 rustls-native-certs→httpx-tls；ring/rustls-webpki 为 rustls 依赖；无 tungstenite/ureq |

- 4 个 t80 新回归均在 e2e 中实际 `ok`：`tls_http_header_read_timeout_closes_silent_and_trickle_header_connections_and_releases_slots`、`flood_of_half_open_and_slow_header_connections_is_bounded_and_ok_still_succeeds`、`oversized_or_too_many_http_headers_are_rejected_with_431_and_do_not_affect_normal_requests`、`stalled_tls_handshakes_are_cancelled_promptly_on_connection_cancel_for_proxy_and_tunnel`（完整名单/计数见 `analysis.txt`、`01-test.stdout.log`）。

## 3. t78 F-01 closed 复核（代码 + 回归断言）

### 3.1 常量、HTTP 头防护与 TLS 取消

- `lib.rs:57-61` 重导出：`TLS_HANDSHAKE_TIMEOUT`、`HTTP_HEADER_READ_TIMEOUT`、`MAX_HTTP_HEADERS`、`MAX_HTTP_HEADER_SIZE`、`MAX_HTTP_BUFFER_SIZE`、`MAX_PROXY_CONNECTIONS`、`MAX_TUNNEL_CONNECTIONS`（`ADMISSION_EVICTION_WAIT` 为 listener 内私有常量）。
- `listener.rs:35-85`：`TLS_HANDSHAKE_TIMEOUT=10s`；`HTTP_HEADER_READ_TIMEOUT=10s`（注释明确为 TLS 后从请求行到完整头块 `\r\n\r\n` 的**总时限**，覆盖不发头/半行/慢滴头，不是按字节 idle）；`MAX_HTTP_HEADERS=100`；`MAX_HTTP_HEADER_SIZE=32*1024`（32 KiB，超限由 hyper 431 并关闭）；`MAX_HTTP_BUFFER_SIZE=64*1024`（≥ hyper 最小 8192 且 >头上限）；`MAX_PROXY_CONNECTIONS=256`；`MAX_TUNNEL_CONNECTIONS=64`；`ADMISSION_EVICTION_WAIT=500ms`（每端口独立 Semaphore+PendingRegistry）。
- `listener.rs:485-495`：`http1::Builder::new()` 显式 `.timer(TokioTimer::new())`（why 注释：hyper 配置 `header_read_timeout` 无 Timer 会 panic）、`.header_read_timeout(HTTP_HEADER_READ_TIMEOUT)`、`.max_headers(100)`、`.max_header_size(32KiB)`、`.max_buf_size(64KiB)`；连接任务 `select! conn_token.cancelled()` 取消时 drop 连接/handler。
- `listener.rs:226-252` `accept_tls(acceptor,tcp,conn_token)`：`handshake = timeout(TLS_HANDSHAKE_TIMEOUT, acceptor.accept(tcp))`；`tokio::select! biased; conn_token.cancelled() => Err(Cancelled); result=handshake => Ok/Failed/TimedOut`。proxy 取消仅 debug（不计量）；tunnel `accept_tls` 的 `Cancelled` 仅 debug **不记 tunnel.client**（L610-619），`Failed`/`TimedOut` 仍记 `tunnel.client`（L620-640）——TLS 握手阶段取消语义正确。

### 3.2 连接并发硬上限 + 待定连接 FIFO 淘汰 + 运行时计数

- `listener.rs:105-182` `PendingRegistry`（`Mutex<VecDeque<PendingEntry{id,cancel}>>`，`register` push_back、`evict_oldest` pop_front 并 `cancel.cancel()`，无待定返回 false）；`PendingConnection`（`pending: AtomicBool`，`mark_established()` swap false 后 `registry.remove(id)`；`Drop` 调 `mark_established` 幂等清理）。
- `listener.rs:184-224` `ConnectionAdmission{semaphore:Arc<Semaphore>,pending:Arc<PendingRegistry>}`；`acquire()`：先 `try_acquire_owned`；满额时 `pending.evict_oldest()`，成功则 `timeout(ADMISSION_EVICTION_WAIT=500ms, acquire_owned)`，超时/无待定返回 `None`（调用方丢弃新 TCP）；permit 随连接任务持有至结束/取消/abort。
- 建立标记：proxy `service_fn` 首次调用（完整首请求头解析后）`service_pending.mark_established()`（L479-483）；tunnel `accept_tunnel` 返回 `Ok(session)` 后 `pending.mark_established()`（L651-653）。TLS/头读取/预认证阶段才处于待定队列；已建立连接永不被淘汰；全为已建立连接时拒绝新 TCP（不牺牲已有连接）。
- `runtime.rs`：`ConnectionTaskGuard`（L77-88 Drop 饱和递减）、`active_proxy_connections`/`active_tunnel_connections` AtomicUsize（L162-164，初始化 242-243）、公开 getter `active_proxy_connections()`（L325-333）、`track_proxy_connection()`/`track_tunnel_connection()`（L496-510）；normal/cancel/finish_stop 均由 guard 释放。
- 结论：F-01 ③ 实现与 t81 描述一致；permit/计数/任务/每连接读缓冲均有硬上界。

### 3.3 4 条新回归实际断言（`source-read-06/07`；全部绿测 `ok`）

1. **`tls_http_header_read_timeout_closes_silent_and_trickle_header_connections_and_releases_slots`（L2741-2913）**：断言 `HTTP_HEADER_READ_TIMEOUT==TLS_HANDSHAKE_TIMEOUT==10s`；建立隧道客户端后，① TLS 完成但不发任何 HTTP 头；② TLS 完成后只发首字节 `G`，之后每 400ms 仅发 1 字节 `X`（永不出现 `\r\n\r\n`，间隔远小于 10s，专门验证总时限而非 idle 超时）；等待两条均占用任务（active=2）；占用期间正常 HTTPS `/ok` 在 timeout 内仍 200 + body `0123456789`；读至关闭：silent 必须关闭（空或 408）、耗时 ∈ [10s−1s, 10s+4s]；trickle 必须关闭（空或 408）、耗时 ≥10s−1s 且 ≤10s+4s（若按字节 idle 重置则不会关闭），`trickle_writes` 断言确实重复写入多次；最终 active_proxy_connections()==0（名额释放）；超时后正常 `/ok` 200，目标仅收到 3 次完整 `/ok`，无半成品污染；停止/join 正常。
2. **`flood_of_half_open_and_slow_header_connections_is_bounded_and_ok_still_succeeds`（L2915-3097）**：监控线程全程采样 `active_proxy_connections`；① 打开 `MAX_PROXY_CONNECTIONS`（256）条不发 ClientHello 的半开 TCP → active 达到上限 256 且 ≤256；② 再接入 16 条完成 TLS、仅发部分头的慢连接 → FIFO 淘汰最旧半开待定连接腾位，active 保持上限且 ≤256；③ 再发起 32 条超限 TCP 半开 → 每条触发一次淘汰，服务端任务不增长，active ≤256；④ 名额全被待定洪泛占满时，新正常 HTTPS `/ok` 仍成功 200 + body `0123456789`（淘汰最旧待定连接），目标只收到该 1 次 `/ok`（无洪泛请求被转发）；监控 observed_max ≤256 且 ≥1；⑤ 停止实例：全部半开/慢头任务与隧道会话迅速终止，active_proxy_connections()==0 且 active_tunnel_connections()==0（不等待 10s 超时），tunnel client 返回 Disconnected、join 完成。
3. **`oversized_or_too_many_http_headers_are_rejected_with_431_and_do_not_affect_normal_requests`（L3099-3194）**：① 1 个 Host + `MAX_HTTP_HEADERS+1` 个极小头字段 → 响应以 `HTTP/1.1 431` 开头并关闭；② `X-Big` 值长 `MAX_HTTP_HEADER_SIZE+512` → `HTTP/1.1 431` 并关闭；两者均**不转发**（`target.captured().is_empty()`）；畸形头连接任务释放名额（最终 active_proxy_connections()==0）；随后正常 `/ok` 200 + body `0123456789`，目标仅收到该 1 次 `/ok`；停止/join 正常。
4. **`stalled_tls_handshakes_are_cancelled_promptly_on_connection_cancel_for_proxy_and_tunnel`（L3196-约 3280）**：proxy 与 tunnel 各建立一条 TCP 但绝不发 ClientHello，轮询等到 active_proxy_connections()==1 且 active_tunnel_connections()==1；记录时间 `instance.cancel.cancel()`（实例外部取消 → watcher 取消 conn_token/子令牌）；轮询至两计数均 0（`cancelled=true`）；断言取消耗时 `< 2s` 且 `< TLS_HANDSHAKE_TIMEOUT(10s)`；`tunnel.client` 错误计数 **0**（握手取消不计失败）、`tunnel.opens=0`、`tunnel.active=0`；join accept loops 完成；proxy 与 tunnel 两端口均可重新 bind（已释放）。
- 结论：**t78 F-01 medium closed**；4 条新回归真实执行（真实 TLS、真实 TCP、真实 hyper 头解析/超时、真实 Semaphore/FIFO 计数）全部通过，且 16 条既有 e2e + lib 10 项无回归。

## 4. R-02 并发语义 / R-01 防御复核

- **R-02 文档同步（`docs-sync-r02.txt`）**：`requirements.md` L848 AC-79.2 注：`gaugePeaks.requests.inFlight` 是 metrics 层“已 request_admitted 且未终态”的观测口径；被 `CONCURRENCY_LIMIT` 拒绝的请求在 admit→try_acquire 失败→request_failed_ctx 窗口内短暂计入在途，允许 `> maxConcurrentRequests`（例如 maxConcurrentRequests=2 时实测可为 3，多并发瞬时峰值可更高），**不得以 `gaugePeaks.requests.inFlight == maxConcurrentRequests` 作为通过条件**；验收以 `runtime.inflight()`≤2、`target.inFlight` 峰值=2、目标同时收到在途 `/slow` 数≤2 为准。`architecture.md` L708 §9.2 步骤 3 注（同口径）、`wbs-wave2.md` L225「并发峰值口径（SE t78 R-02 裁定、PM 同意）」一致；三处均为 t77/t78 期间同步，TSE 核对无漂移。
- **测试语义**（`concurrency_limit_rejects_third_request_and_sse_holds_slot_until_end` L1068-1126）：`maxConcurrentRequests=2`；两个 `/slow/300` 被接纳并占满名额（`runtime.inflight()==2` 且目标已收到 2 个 `/slow`）；第 3 个请求 **<500ms 返回 503 `CONCURRENCY_LIMIT`**，`target.captured().len()==2`（第 3 个未转发）；两个完成后均 200 `slow-ok`、`runtime.inflight()==0`；后续请求 200；`http.requests=4/requests.completed=3/requests.failed=1/target.requests=3/5xx=1`，`gaugePeaks.requests.inFlight` 断言 **≥2（不锁 ==2）**，最终 `requests.inFlight=0`；`sse_stream_holds_concurrency_slot_until_consumed`（L1127-1180）确认 SSE 流未消费完前仍占并发名额（新请求 503 CONCURRENCY_LIMIT），消费完释放并成功；`target.inFlight=0`、`sse.events=target.sseEvents=5`、`sse.bytes=target.sseBytes=50`、`http.responseBytes=60`、`target.requests=2`。与 R-02 澄清口径一致。
- **R-01 防御保留**：`service.rs:585-605` 未改（sha `def0b516…`）：`select! biased` 同时等待 `request_future` 与 `session.closed()` watch，后者就绪映射 `Err(TunnelRequestError::ClientGone)` → 代理 502；注释说明丢弃 future 触发 RequestGuard/ABORT 清理，服务端保证 target_outcome(Cancelled) 恰一次；`client_loss_during_inflight_request_returns_502_and_new_client_recovers`（L2335-2405）绿测：在途请求已 dispatch 到目标后关闭客户端 TLS/duplex → 5s 内返回 502 `BAD_GATEWAY`，不向其他客户端/目标重发，closed session 不计 connected_clients，新客户端接入后实例仍 running、`GET /ok` 200。WP-05 t79 修复已由 TSE t84 补验 passed（可直接 ClientGone），Proxy 防御保留无回归。

## 5. F-81-01 low 处置（如实记录：**open，不阻断签 2**）

| id | 严重度 | 状态 | 事实 |
|---|---|---|---|
| F-81-01 | **low（非阻断）** | **open（t80 快照未修）** | `listener.rs:684-694` tunnel `accept_tunnel` 返回 `Err(reject)` 的分支**无条件**执行 `runtime.metrics().error(Some(instance_id), "tunnel.client")` + `warn!(reason=%reject,"tunnel client rejected")`。`httpx-tunnel` 的 `TunnelReject::Cancelled`（`error.rs:23`；`server.rs:1629` 在预认证等待期收到 cancel 时返回）表示实例停止/连接级取消；当 TLS 已完成但尚未收到/完成 CLIENT_HELLO 的待定隧道连接被容量淘汰或实例停止取消时，会走到该 `Err(reject)` 分支，仍记一次 `tunnel.client` 并 warn——属**噪声误分类**，不打开会话（不调用 tunnel_opened）、不影响数据面/安全/连接上限。t80 未修（t81 已作为新 low 报告、允许后续小修）；TSE 独立复跑确认 7 文件哈希未变、代码仍如此；新测试 `stalled_tls_handshakes_are_cancelled_promptly...` 覆盖的是 `accept_tls` 握手阶段取消（Cancelled 分支 L610-619，不记 tunnel.client），未覆盖 TLS 完成后的预认证取消分支。**TSE 不将其作为阻断；签 2 passed 不受影响；由 PM 决定作为后续条件/单独小修或在最终签署前修复**（建议：`Err(TunnelReject::Cancelled)` 单独 debug-only 返回，其余 reject 保留 tunnel.client+warn，并补预认证取消测试）。 |

- 无其他新 findings；t78 F-01 medium 已 closed；无回归。

## 6. 范围、质量与观察项

- **静态扫描（生产源码，排除 cfg(test)/注释）**：`headers.rs` 生产 139 行、`lib.rs` 63、`listener.rs` 696、`runtime.rs` 639（cfg(test) L640+）、`service.rs` 654：TODO/FIXME/todo!/unimplemented!/dbg!/println!/eprintln! **0**；`.unwrap()/.expect(/panic!(` **0**；`#[allow]` **0**；非注释 `unsafe` 0（仅 `lib.rs:45 #![forbid(unsafe_code)]`；`#![warn(missing_docs)]` 存在）；无占位/调试残留。t81 所述 runtime 测试模块 expect 属 cfg(test)，生产无。
- **R-01/R-02/WP-05 关系**：R-01 select 保留；R-02 文档与测试口径一致；WP-05 t79 修复已 t84 TSE passed（不再挂起），Proxy 防御保留仅作双保险；WP-05 旧 t64/t73/t82 历史不改写。t84 TSE 已结束（WP-05 缺陷项 PM 记录 CLOSED，见 review-log 10:52 条目）。
- **O-1（范围限制，重要）**：本签 2 依据为 **crate 级真实 TLS/proxy+tunnel Session/client/目标转发 e2e**（`proxy_e2e.rs` 20 项：真实 tokio-rustls 监听器、真实 `accept_tunnel`/`perform_client_handshake`/`run_client_connection` 隧道客户端、mock HTTP/SSE 目标；含上述 4 新回归）。**WP-08 `httpx-server` 整机未通过（t83 failed 漂移，t75 WP-09 后 SE t86 评审 in progress），WP-11 整机路由/装配未完成**；本验证未启动真实 `httpx-server` 二进制、未通过真实 server 管理口/实例管理器/CLI 联调，不声称整机或真实代理入口从 server 进程发起的端到端验证通过；真实服务器联调留待后续 WP-08 重验 / WP-11 / QA。
- **O-2（锁文件并行变化）**：根 Cargo.lock t78 50,958B/215/`37f773e4…` → SE t81 时 56,488B/239/`4cc3f2ee…`（并行 WP-09 认证依赖）→ TSE 快照/最终 56,635B/239/`5bf48052…`（10:45:18，包数仍 239；并行工作区解析；非 WP-06 7 文件、非 t80；TSE 未改 manifest/lock）；根/proxy Cargo.toml 未变。
- **O-3（全仓 fmt）**：TSE 10:52–10:53 复跑 `fmt --all -- --check` **exit 0**（全工作区无 diff）；SE t81 报告时因并行 httpx-server 新文件 WIP 失败属外部、现已通过；`fmt -p httpx-proxy` exit 0。
- **O-4（F-81-01 low）**：见 §5，open 非阻断；PM 决策。
- **O-5（review-log 既有行）**：他人既有行原生 `|` 列数异常非 t85 引入未改；t85 行（9 列）与 t85 变更记录条目（3 列）校验正确。

## 7. 结论与交付

- **TSE 独立验证结论：`passed`（签 2）**。WP-06 `httpx-proxy` t80 修复后、SE t81 round 2 pass 覆盖的 7 文件快照：7/7 哈希/大小匹配 t81、全部 mtime 早于 t81 记录、无 t81 后改动；独立复跑 **30 passed**（lib 10 + proxy_e2e 20，含 4 新真实 TLS 回归全过；原 lib 10 + 16 e2e 无回归）；check/fmt -p/fmt --all/clippy/doc/tree 全 exit 0（tree 282 行无 reqwest/aws-lc/openssl/native-tls）；F-01 medium closed ①②③ 与 4 新回归断言复核通过；R-02 并发语义与文档同步一致（gaugePeaks 不锁 ==2、第 3 个 <500ms 503 CONCURRENCY_LIMIT 且不转发、目标实际并发 ≤2、恢复成功）；R-01 Proxy select(session.closed) 防御保留且 502/恢复测试通过；生产源码质量扫描通过；无阻断/新 findings。**F-81-01 low 仍 open（不阻断签 2）**。TSE 未代签 SE/PM；**PM 于 2026-12-21 11:00 +08:00 最终签署 approved，WP-06 PASSED（crate 级）**；F-81-01 low 按 quality-gate 由 SE 判非阻断、TSE 记 open，PM 记录有条件接受：最终验收前必须修正取消分支的 `tunnel.client`/warn 噪声并补预认证取消测试、由 SE/TSE 复核；不改变本次 7 文件签署快照范围。
- 范围：仅 WP-06 `httpx-proxy` crate 级验证（真实 TLS/proxy+tunnel/目标转发 e2e）；不代表 WP-07/08/09/10/11 整机集成、真实 server 联调、R-xx 或最终验收通过。
- TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t85-wp06/**`）；未改 `crates/**`（7/7 最终未变）、根/proxy Cargo.toml、Cargo.lock、origin（前后 clean、HEAD `d64ae14…`）；未代签 SE/PM。
- 交付：`new/docs/reviews/wp06-httpx-proxy-tse-verification.md`、`new/docs/reviews/review-log.md`（新增 t85 行与变更记录）、`new/docs/reviews/evidence/t85-wp06/**`。

## 8. 条件项完成与最终状态（2026-12-21 11:41 +08:00）

- **条件项原由**：PM 11:00 有条件接受 F-81-01 low：`TunnelReject::Cancelled`（实例停止/容量淘汰取消待定预认证隧道连接）被通用 `Err(reject)` 误计 `errors.tunnel.client` 并 warn；要求改为仅 debug、其余拒绝保持计数，并补 TLS 后预认证取消的真实回归。
- **修复与复核**：backend-core t90 在 `src/listener.rs` 增加 `Err(TunnelReject::Cancelled)` 优先分支仅 debug（用 `runtime.connection_token().is_cancelled()` 区分 shutdown/evicted 文案），其余拒绝保留 `metrics.error + warn`，仅 `listener.rs` 与 `tests/proxy_e2e.rs` 变更（相对 t85，其余 5 文件逐字节未变）；新增两条真实 TLS 回归。SE t92 快速复核 `pass`（F-81-01 SE 侧 closed；无新 findings/回归；独立实跑 32 passed + 工具链）。TSE t94 独立补验 `passed`（签 2；F-81-01 TSE 侧 closed；32 passed；真实 TLS 64 条待定→第 65 条淘汰/外部 cancel 仅 debug、无 warn/error、`errors.tunnel.client=0` 且替代/后续 `/ok` 200；四类真实拒绝仍计 `tunnel.client=4`+warn；隔离副本两个红变体分别失败、生产绿测通过；工具链 exit 0、tree 282 行）。
- **PM 独立复核（2026-12-21T11:39:57+08:00）**：按 `evidence/t94-wp06-f81/snapshot-sha256.txt` 对 `crates/httpx-proxy/**` 7 文件逐一 `Get-FileHash -Algorithm SHA256` 并核对字节数 → **ok=7 / bad=0 / missing=0**；实际递归 7 文件与清单一致（extra=0 / absent=0）；仅 listener.rs 30,022B/`a561c03217e2f2ab…` 与 tests/proxy_e2e.rs 139,879B/`b92ac60088359044…` 相对 t85 变更，其余 5 文件逐字节一致；全部 mtime ≤11:09:39 早于 t92 记录 11:16:35。根 `Cargo.toml` 4,757B/`1918f573…`、根 `Cargo.lock` 56,635B/239/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`；proxy `Cargo.toml` 1,347B/`625b47e81fa9…`；origin clean HEAD=`d64ae14…`；无残留进程。
- **最终状态**：F-81-01 low `closed`（SE t92 / TSE t94 / PM）；WP-06 三签齐全（SE t81 pass + TSE t85 passed 及 t94 补验 passed + PM 11:00 approved / 11:41 条件完成），**无剩余条件项，维持 PASSED（crate 级）**。接受 TSE O-1（并发仅影响 debug 文案）与 O-2（仅代理 crate 级范围）说明；原 t81/t85/PM 11:00 有条件接受历史保留不改写。范围不变：未启动真实 `httpx-server` 整机/实例管理与完整代理入口联调，留待 WP-11/QA，不宣称整机通过。
- PM 仅更新本验证记录与 `review-log.md` 索引、`wp06-f81-01-tse-verification.md`（§7）；未改实现、测试、配置、锁、脚本或 origin。

*WP-06 `httpx-proxy` 三签记录 · SE（签 1：pass，t81 round 2）· TSE（签 2：passed，t85；补验 t94 passed）· PM（签 3：approved，2026-12-21 11:00 +08:00 有条件接受；2026-12-21 11:41 +08:00 F-81-01 low 条件项正式关闭，无剩余条件项）· crate 级真实 TLS 验证，未做 WP-11 整机 server 联调*
