# TSE 补验记录 — WP-06 `httpx-proxy` F-81-01 low 修复（t90；签 2，条件项关闭）

| 项 | 内容 |
|---|---|
| 被验对象 | **WP-06 `httpx-proxy` 的 F-81-01 low 条件项修复（t90）**：待定预认证隧道连接被实例停止/外部取消或入口容量 FIFO 淘汰时，不再误记 `errors.tunnel.client`、不 warn，仅 debug 记录；其余真实拒绝仍计 `tunnel.client`+warn。仅 `crates/httpx-proxy/src/listener.rs` 与 `tests/proxy_e2e.rs` 变更 |
| 轨迹 | WP-06：t70→t78→t80→t81 round2 pass→t85 TSE 签 2 passed（F-81-01 low open、非阻断）→PM 11:00 有条件签署（接受 F-81-01 作为条件项）→**t90 backend-core 修复**→**t92 SE 快速复核 pass（F-81-01 SE 侧 closed；无新 findings/回归）**→ **t94 本补验（TSE 签 2 passed；F-81-01 TSE 侧 closed）**→ **PM 独立复核并正式关闭条件项、完成最终签署（签 3；2026-12-21 11:41 +08:00；WP-06 三签齐全、无剩余条件项）**；不改写 t81/t85/PM 11:00 历史 |
| SE 前置 | [`wp06-httpx-proxy-r3.md`](wp06-httpx-proxy-r3.md)（mtime 11:16:35）：verdict=pass；t90 修复正确、F-81-01 SE 侧 closed、无新 findings/回归；SE 独立实跑 32 passed（lib 10 + e2e 22）、check/fmt -p/clippy/doc/tree（282 行）exit 0；`listener.rs:684-717` 分支核对 |
| **冻结快照（7 文件）** | 初始 11:31:25 自采 `crates/httpx-proxy/**` 全量（递归 7 文件）SHA-256/大小/mtime/行数（`evidence/t94-wp06-f81/snapshot-sha256.txt`、`post-snapshot.txt`）。与 **t85 manifest 逐项对照**（`evidence/t85-wp06/snapshot-sha256.txt`，7 entries）：**仅 2 文件变更且与 t92 记录精确匹配**——`src/listener.rs` **30,022 B / `a561c03217e2f2ab…`**（mtime 11:04:10；t85: 28,602B/`2847c1b15d42ef28…`）、`tests/proxy_e2e.rs` **139,879 B / `b92ac60088359044…`**（mtime 11:09:39；t85: 122,225B/`7f772c27cca0b20a…`）；**其余 5 文件与 t85 逐字节一致**：`Cargo.toml` 1,347 B/`625b47e81fa9a7b5…`、`src/headers.rs` 13,832 B/`00d968791b574caa…`、`src/lib.rs` 4,524 B/`36d84ccb2f522e3d…`、`src/runtime.rs` 35,544 B/`03bc230b72b386a5…`、`src/service.rs` 25,896 B/`def0b516c74324fb…`。全部 mtime ≤11:09:39 **早于 t92 记录 mtime 11:16:35（无 t92 后未复审改动）** |
| 快照冻结复核 | **初始 11:31:25、最终 11:36:48、写文档后复核均为 7/7 未变**（changed=[] missing=[]；`post-snapshot.txt`/`final-check-after-docs.txt`）；验证窗口内无代理文件漂移；TSE 未改 crates/tests/配置/lock/root/scripts/origin |
| 清单/锁/origin | 根 `Cargo.toml` 4,757 B/`1918f5735c845693…`（22:40:03）未变；`crates/httpx-proxy/Cargo.toml` 1,347 B/`625b47e81fa9a7b5…`（09:46:13）未变；根 `Cargo.lock` **56,635 B/239 包/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`**（mtime 10:45:18；与 t85/t92 一致；含 httpx-client/WP-09 server 依赖边，cargo 自动解析、非手改；不属 WP-06 7 文件快照）；origin 前后 status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`） |
| 证据目录 | [`evidence/t94-wp06-f81/`](evidence/t94-wp06-f81/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`results.txt`、`01-test.stdout.log`/`.stderr.log`、`02-check-all-targets.*`、`03-fmt-crate.*`、`04-clippy.*`、`05-doc.*`、`06-tree-normal.stdout.log`、`analysis.txt`、`source-read-01-listener-tests.txt`、`red-copy/**`（隔离副本源码，仅 `listener.rs` 为 red variant 2；tests 与生产逐字节同）、`red-copy-diff.txt`、`red-copy-diff-variant2.txt`、`red-test.txt`、`red-test-warn-metrics.txt`、`final-check.txt`、`final-check-after-docs.txt`、`origin-before.txt`、`origin-after.txt`（`red-target` 为独立 `CARGO_TARGET_DIR` 临时产物 1,474,538,630 B，取证后已删除；从未使用根 `target`） |

## 0. 结论

- **TSE 补验结论：`passed`（签 2）**；**F-81-01 low 在 TSE 侧 `closed`**；无新 findings、无回归。
- **原 WP-06 t81（SE round 2 pass）/ t85（TSE 签 2 passed）/ PM 11:00 有条件签署记录继续有效**；本次补验仅对 t90 修复的 2 文件增量独立复核并关闭 F-81-01 这一 low 条件项，不改写 t81/t85/PM 历史、不代签 SE/PM。
- 范围：仅 `httpx-proxy` **crate 级**验证（真实 TLS 隧道入口 + 真实 `proxy_e2e`）；完整 WP-11 整机 server+client 联调/代理入口完整流量属 WP-11/QA，不在本记录范围，不宣称整机通过。

## 1. 独立工具链（`D:\proxy\new`；`evidence/t94-wp06-f81/`，`results.txt`）

| 序 | 命令 | 退出码 | 实测结果 |
|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-proxy` | **0** | 12.4s（Finished test 0.61s 缓存命中）；unittests src\lib.rs **10 passed**（0.07s）+ tests\proxy_e2e.rs **22 passed**（10.42s；原 20 + 新 2）+ Doc-tests 0 = **32 passed, 0 failed, 0 ignored**；无 warning/error。t90 新增两条实际 `ok`：`pending_preauth_tunnel_connections_evicted_or_cancelled_do_not_count_tunnel_client_errors`、`real_tunnel_rejects_other_than_cancel_still_count_tunnel_client_and_warn`；原 20 条 e2e（含 TLS 头超时/慢头洪泛/431/握手取消/并发上限/SSE/断连恢复/明文拒绝等）与 lib 10 全部继续通过 |
| 02 | `scripts\cargo.ps1 check -p httpx-proxy --all-targets` | **0** | 1.1s（Finished dev 0.31s）；无 warning/error |
| 03 | `scripts\cargo.ps1 fmt -p httpx-proxy -- --check` | **0** | 1.0s；stdout/stderr 空（无 diff） |
| 04 | `scripts\cargo.ps1 clippy -p httpx-proxy --all-targets -- -D warnings` | **0** | 1.2s（Finished dev 0.51s）；0 warning/0 error |
| 05 | `RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps -p httpx-proxy` | **0** | 1.0s；Generated `target\doc\httpx_proxy\index.html`；无 warning/error |
| 06 | `scripts\cargo.ps1 tree -p httpx-proxy -e normal --prefix none` | **0** | 0.7s；**282 行**（与 t81/t85/t92 一致）；reqwest 0、aws-lc 0、openssl 0、native-tls 0；schannel 1 仅经 rustls-native-certs→httpx-tls；ring/rustls-webpki 为 rustls 依赖；无 httpx-server/httpx-client |

## 2. 修复逻辑复核（`crates/httpx-proxy/src/listener.rs`）

- **TLS 层（L608-640）**：`accept_tls(&acceptor, tcp, &conn_token)`；`Err(TlsAcceptError::Cancelled)` 仅 debug 不计数；`Failed(err)` 仍 `runtime.metrics().error(Some(instance_id), "tunnel.client")` + debug；`TimedOut` 仍 `metrics.error(Some(instance_id), "tunnel.client")` + warn（与 t85 复核行为一致）。
- **认证成功路径（L650-683）**：`accept_tunnel(...)` 返回 `Ok(session)` → `pending.mark_established()` → `runtime.add_client(session)` → `info!("tunnel client connected")` → 等待 `session.closed()` → `info!("tunnel client disconnected")`；未改 `tunnel_opened`/opens/closes/active/connected 语义。
- **修复分支（L684-704，优先匹配）**：`Err(TunnelReject::Cancelled) => { ... }` 仅做两次 `debug!`（target: "tunnel"，instance_id/remote_ip）；根据 `runtime.connection_token().is_cancelled()` 选择文案：true → `"tunnel pre-authentication cancelled by instance shutdown"`；false → `"pending tunnel connection evicted by admission control before authentication"`。**该分支内无 `runtime.metrics().error(...)`、无 warn!/error!/info!、无 `tunnel_opened` 递增、无会话/客户端计数变更**，随后 match 结束返回。
- **通用拒绝（L705-717）**：`Err(reject)` 仍先 `runtime.metrics().error(Some(instance_id), "tunnel.client")`，再 `warn!(target: "tunnel", instance_id, remote_ip, reason = %reject, "tunnel client rejected")` —— AUTH_FAILED、非法预认证首帧/协议错误、PreAuthTimeout、IO 等真实拒绝不削弱。
- **改动范围**：相对 t85 manifest 仅 `listener.rs` 与 `tests/proxy_e2e.rs` 变化；`runtime.rs`/`service.rs`/`headers.rs`/`lib.rs`/`Cargo.toml` 逐字节未变；t85 记录原 `listener.rs:684-694` 无条件 `metrics.error("tunnel.client")`+warn 的缺陷分支现被 L684-704 优先分支取代，原通用拒绝分支保留为 L705-717。
- **观察项（非缺陷）**：`runtime.connection_token().is_cancelled()` 仅用于选择 debug 文案；若实例关闭与容量淘汰几乎同时发生（例如读取该标志前外部 cancel 刚触发），同一条已被取消的连接 debug 文案可能标为 shutdown 或 evicted 之一——**仅日志措辞竞争，不改变 metrics、warn 级别、连接计数、数据面或上限语义**；无需修复，记为观察项 O-1。

## 3. 真实 TLS 回归独立确认（`01-test.stdout.log`；两条新测试实际 ok，e2e 总耗时 10.42s）

### 3.1 `pending_preauth_tunnel_connections_evicted_or_cancelled_do_not_count_tunnel_client_errors`（代码 L3410-3574，实际 ok）

- **真实 TLS 半开待定填满**：用 `MAX_TUNNEL_CONNECTIONS`（64）条**已完成真实 TLS 握手但绝不发送 CLIENT_HELLO** 的待定隧道连接；等待 `runtime.active_tunnel_connections() == 64`；断言 `errors.tunnel.client=0`、`tunnel.opens=0`、`tunnel.active=0`、`connected_clients=0`、目标捕获请求数 0（均无 tunnel_opened/误计）。
- **第 65 条真实客户端触发 FIFO 淘汰**：真实连接并认证 `evicts-pending-preauth`；等待 replacement connected=1 且捕获日志含 DEBUG target=tunnel `"evicted by admission control before authentication"`；断言**隧道 WARN/ERROR 日志集合为空**（`tunnel_warn_or_error_logs` empty，消息 `evicted pre-auth tunnel connection must not warn/error`）；metrics 精确：`errors.tunnel.client=0`、`errors=0`、`tunnel.opens=1`、`tunnel.closes=0`、`tunnel.active=1`、`connectedClients=1`、`runtime.active_tunnel_connections()==64`；替代客户端 `https_one(instance.proxy_addr,"GET","/ok",...)` **200** 且 body `0123456789`（目标转发生效）。
- **外部 cancel 剩余待定连接**：`instance.cancel.cancel()` 后等待 `active_tunnel_connections()==0 && connected_clients()==0`，捕获 DEBUG `"cancelled by instance shutdown"`；断言隧道 WARN/ERROR 为空（`shutdown-cancelled pre-auth tunnel connections must not warn/error`）；metrics：`errors.tunnel.client=0`、`errors=0`、`tunnel.opens=1`、`tunnel.closes=1`、`tunnel.active=0`、`connectedClients=0`、`active_tunnel_connections=0`、`active_proxy_connections=0`；已认证客户端任务在 2s 内以 `ClientRunError::Disconnected` 退出；accept loop join 完成。
- **cleanup 后新实例恢复**：`finish_stop(100ms)` 后新建实例，正常客户端连接 `connected_clients()==1`、`/ok` **200** `0123456789`、`tunnel.client=0`；client 任务收尾 `Disconnected`、join 完成。
- **证据**：`01-test.stdout.log` 中该测试 `... ok`；测试通过即代表上述真实 TLS/日志捕获/metrics/HTTPS `/ok` 断言全部成立；对应生产 e2e 总耗时 10.42s 与测试内含真实 TLS 建连/10s 静默超时等一致。

### 3.2 `real_tunnel_rejects_other_than_cancel_still_count_tunnel_client_and_warn`（代码 L3576-3725，实际 ok）

- **四类真实拒绝**（均走真实隧道监听端口，非 mock 自证）：
  1. 明文 HTTP 发到隧道 TLS 端口 → TLS 握手失败（`accept_tls Failed`），`tunnel.client` 计数 +1；
  2. 合法 TLS 后用 16 字符错误令牌 → `accept_tunnel` 返回 `Rejected(AUTH_FAILED)`（测试断言 `RejectCode::AuthFailed`），计数 +1；
  3. 合法 TLS 后发送 **10 字节全零非法预认证首帧**（magic/version 非法）→ 非取消拒绝，计数 +1；
  4. 静默 TCP 连接隧道端口（不发 ClientHello）→ 约 `TLS_HANDSHAKE_TIMEOUT=10s` 后 `TimedOut`，计数 +1；测试断言超时耗时在 `[10s−1s, 10s+4s]` 内。
- 期间 `runtime.active_tunnel_connections()` 归零；断言 `AUTH_FAILED`/非法首帧仍产生 `"tunnel client rejected"` WARN 日志；最终 `error_count("tunnel.client")==4`、`tunnel.opens=0`、`tunnel.active=0`、`connectedClients=0`、`runtime.connected_clients()==0`。
- 随后正常隧道客户端连接（`after-rejects`）→ `connected_clients()==1`；代理入口 `GET /ok` **200** `0123456789`；最终快照 `errors.tunnel.client=4`（不增不减）、`tunnel.opens=1`、`tunnel.active=1`、`connectedClients=1`、`target.captured().len()==1`；`finish_stop` 后客户端任务 `Disconnected`、join 完成。
- 该测试与 3.1 互补：取消/淘汰分支静默（仅 debug），而四类真实非取消拒绝仍各计一次并 warn，证明修复未削弱错误可观测性。

## 4. 红/绿与抗假绿（隔离副本；生产工作区未改）

- **隔离方法**：在 `evidence/t94-wp06-f81/red-copy/` 复制 `crates/**`、根 `Cargo.toml`、`Cargo.lock`；`tests/proxy_e2e.rs` 与生产逐字节相同（sha256 `b92ac60088…`）；使用**独立 `CARGO_TARGET_DIR=evidence/t94-wp06-f81/red-target`**（绝不复用根 `target`；取证后已删除 1,474,538,630 B 临时产物）；编译使用官方 `scripts/cargo.ps1`，仅在副本 `listener.rs` 做红变体。生产 `crates/httpx-proxy/**` 7/7 全程未变（见 `post-snapshot.txt`/`final-check-after-docs.txt`）。
- **红变体 1 —— 移除 Cancelled 优先分支（让其落入通用 `Err(reject)`）**：删除副本 `listener.rs` 第 684-704 行（`red-copy-diff.txt` 记录被删块）；`cargo test -p httpx-proxy --test proxy_e2e pending_preauth_tunnel_connections_evicted_or_cancelled_do_not_count_tunnel_client_errors -- --exact` → **exit 101、0 passed / 1 failed**（21 filtered out，9.78s）：`panicked at crates\httpx-proxy\tests\proxy_e2e.rs:3406:5: timed out waiting for: replacement client authenticated and eviction logged at debug`（因通用分支走 warn 而非 debug evicted，新回归在等待 debug 证据阶段即失败）。日志：`red-test.txt`。
- **红变体 2 —— 保留 debug 文案但恢复旧行为（在 Cancelled 分支追加 `runtime.metrics().error(Some(instance_id), "tunnel.client")` + `warn!(target:"tunnel", ..., "tunnel client rejected")`）**：同一独立 target 增量编译（14.84s）→测试 **exit 101、0 passed / 1 failed**、0.47s：`panicked at crates\httpx-proxy\tests\proxy_e2e.rs:3455:5: evicted pre-auth tunnel connection must not warn/error: [CapturedLog { level: Level(Warn), target: "tunnel", message: "tunnel client rejected" }]`。**直接证明新回归在 debug 文案存在时仍会因 warn/旧误计行为失败**，非假绿。日志/差异：`red-test-warn-metrics.txt`、`red-copy-diff-variant2.txt`。
- **绿**：生产树官方 `test -p httpx-proxy` → **32 passed**（lib 10 + e2e 22 + doc 0），两条新回归实际 ok；全部工具链 exit 0。
- 结论：新增两条真实 TLS 回归对 F-81-01 修复有效（红失败、绿通过），断言覆盖具体 debug 文案、tunnel WARN/ERROR 为空、精确 metrics 计数与真实 `/ok` 转发，而非仅凭 mock 或宽松条件。

## 5. 观察项、范围与结论

- **O-1（并发 debug 文案）**：`connection_token().is_cancelled()` 若与外部 cancel 竞态，可能使取消/淘汰的 debug 文案选 shutdown 或 evicted 之一；仅日志措辞，不影响 metrics/warn/active/connected/opens/closes/数据面，属观察项非缺陷。
- **O-2（范围）**：仅 `httpx-proxy` crate 级验证（真实 TLS 隧道入口 + 真实 `proxy_e2e` + 官方工具链）；未启动真实 `httpx-server`/`httpx-client` 整机联调或代理入口完整流量，留待 WP-11/QA；不宣称整机或完整端到端产品验收通过。
- **O-3（历史与状态项）**：t81/t85/PM 11:00 有条件通过历史不改写；本补验只关闭 F-81-01 low 条件项（TSE 侧 closed；SE 侧 t92 已 closed）；WP-06 其他 findings（t78 F-01 closed 等）状态不变；t92 记录不改写。`review-log.md` 仅追加 t94 行（9 列）与变更记录条目（3 列）；他人既有行原生 `|` 列数异常非 t94 引入未改。
- **O-4（边界/清洁）**：根 Cargo.lock 56,635B/239/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`（10:45:18）与 t85/t92 一致，未变；根/proxy Cargo.toml 未变；origin clean HEAD `d64ae14…`；红副本差异仅副本；临时 red-target 已删；无残留测试进程。
- **最终**：**TSE 补验 `passed`（签 2）；F-81-01 low 在 TSE 侧 `closed`；无新 findings/回归**。请 PM 据此关闭该条件项并完成 WP-06 最终签署（签 3）；TSE 未代签 SE/PM。

## 6. 交付物

- `new/docs/reviews/wp06-f81-01-tse-verification.md`（本记录）
- `new/docs/reviews/review-log.md`（追加 t94 行 9 列 + 变更记录条目 3 列；不改写 t81/t85/t92/PM 历史）
- `new/docs/reviews/evidence/t94-wp06-f81/**`：`snapshot-sha256.txt`、`post-snapshot.txt`、`results.txt`、`01-test.*`、`02-check-all-targets.*`、`03-fmt-crate.*`、`04-clippy.*`、`05-doc.*`、`06-tree-normal.stdout.log`、`analysis.txt`、`source-read-01-listener-tests.txt`、`red-copy/**`、`red-copy-diff.txt`、`red-copy-diff-variant2.txt`、`red-test.txt`、`red-test-warn-metrics.txt`、`final-check.txt`、`final-check-after-docs.txt`、`origin-before.txt`、`origin-after.txt`（`red-target` 临时构建产物已删除）

## 7. PM 独立复核、条件项关闭与 WP-06 最终状态（签 3）

- **PM 独立只读复核（2026-12-21T11:39:57+08:00）**：按 `evidence/t94-wp06-f81/snapshot-sha256.txt` 对 `crates/httpx-proxy/**` 全量 7 文件逐一 `Get-FileHash -Algorithm SHA256` 并核对字节数 → **ok=7 / bad=0 / missing=0**；实际递归 7 文件与清单一致（extra=0 / absent=0）。仅 `src/listener.rs` 30,022B/`a561c03217e2f2ab…` 与 `tests/proxy_e2e.rs` 139,879B/`b92ac60088359044…` 相对 t85 变更，其余 5 文件逐字节一致；全部 mtime ≤11:09:39，早于 t92 记录 11:16:35。
- **额外只读核对**：根 `Cargo.toml` 4,757B/`1918f573…`；根 `Cargo.lock` 56,635B/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`（mtime 10:45:18）；`crates/httpx-proxy/Cargo.toml` 1,347B/`625b47e81fa9…`；`origin` HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、`status --porcelain` 0 行；无残留 `httpx-server`/`httpx-client` 进程。上述与 t92/t94 记录一致。
- **三签与条件关闭**：SE t92 快速复核 `pass`（签 1；F-81-01 SE 侧 closed，无新 findings/回归）+ TSE t94 `passed`（签 2；F-81-01 TSE 侧 closed，32 tests、真实 TLS 淘汰/取消零误计且四类真实拒绝仍计 4+warn、隔离副本红变体两次失败/生产绿测通过）+ PM `approved`（签 3，2026-12-21 11:41 +08:00）。PM 接受 TSE 红/绿与抗假绿证据及 O-1（并发仅影响 debug 文案）/O-2（仅代理 crate 级范围）；**正式关闭 F-81-01 low 条件项；WP-06 三签齐全、无剩余条件项，维持 PASSED（crate 级）**。原 t81 round 2 pass、t85 passed、PM 11:00 有条件接受及 t92/t94 历史均保留不改写。
- **范围**：本次关闭仅针对 t90 修复的 2 个文件（相对 t85 另 5 文件未变）；真实 `httpx-server` 整机、实例管理与代理入口完整流量仍留待 WP-11/QA，不宣称整机通过。
- PM 仅更新本补验记录、`wp06-httpx-proxy-tse-verification.md`（§0/§8 条件关闭）与 `review-log.md` 索引；未改实现、测试、配置、锁、脚本或 origin。

*TSE 补验记录 · WP-06 `httpx-proxy` F-81-01 low（t90 修复）· TSE 签 2：passed，F-81-01 TSE 侧 closed · 2026-12-21 · t94 attempt 1（attempt_id fa3f0b18-46a3-40e0-ac29-ac1f434d8b74）· PM 签 3：approved（2026-12-21 11:41 +08:00，F-81-01 low 条件项正式关闭；WP-06 三签齐全、无剩余条件项，维持 PASSED，crate 级）· 仅写 docs/reviews/；WP-11 整机不在范围*
