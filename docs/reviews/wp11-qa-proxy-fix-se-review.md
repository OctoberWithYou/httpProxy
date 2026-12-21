# WP-11 QA-PROXY-01/02 修复 SE 独立评审（t127）

> t124（backend-control2 后端修复）+ t125（TSE 内部文档 CR，含 19:12 后续修订）+ t126（qa-proxy 自有测试更新）统一门禁评审；作为新 RC 重建 / QA 复测 / TSE 验证前的 SE 签 1。

| 项目 | 内容 |
|---|---|
| 评审任务 | `t127`（SE 独立评审；attempt 2，接替原 SE；评审人 `se2`） |
| 评审对象 | t124（完成 20:41:40；4 文件）；t125（完成 19:08:31，另有 19:12:22–19:13:50 必做措辞修订）；t126（完成 19:13:01；6 文件） |
| 权威依据 | SE t123 技术裁定 `docs/reviews/qa-proxy-defect-se-ruling.md`（39,994B / SHA-256 `5539ba8d92d9dcb0c1c767c0b339f60522dbd2c7a31c4b122bf3b960e1ce8488`，未改）；用户需求 `docs/requirements.md` v1.1（R-42/R-82/R-84/R-85/R-69/R-74 等，原文未改，哈希 `71f94d6b…` 不变） |
| 评审日期 | 2026-12-21（20:48–21:30 +08:00 评审与独立复跑） |
| 结论 | **`pass`（SE 签 1 通过）**：QA-PROXY-01 **closed**、QA-PROXY-02 **closed**；t125 文档 CR 与 t123 裁定逐条一致；t126 QA 测试严格化/新增静态复核通过（待新 RC 实跑）；**无 blocker / high / medium findings**；2 项 low 残余观察（§5，非阻断，不要求本轮返工）。 |
| 写入范围 | SE 仅写 `docs/reviews/**`：新增本记录、`review-log.md` 仅追加。未改代码/测试/契约/配置/脚本/Cargo/release/origin；未运行 `build --release` / `smoke` / `verify`；未触碰旧 RC。 |
| 不代签 | 本 SE 评审不代签 QA 复测、TSE 独立验证、Java 差分重跑、PM 最终签署/最终验收。通过后由 PM 统一重建 release、冻结新 RC、派 QA 复测与 TSE 验证。 |

---

## 1. 结论摘要

1. **QA-PROXY-01（请求级 AUTH_OK 快照字段热生效）= closed（SE 侧）**。t124 在 `httpx-server/src/instances/mod.rs` 新增 4 字段集合 `CLIENT_AUTH_SNAPSHOT_FIELDS = [targetTlsInsecure, targetConnectTimeoutMs, targetResponseHeaderTimeoutMs, maxRequestBodyBytes]` 与 `client_reconnect_required()`；`patch_inner` 仅在 **running && runtime Some && 实际 changed_fields 命中** 时，先 `runtime.update_hot(&new_config, true)` 再 `runtime.close_all_clients()`（与 token 变化共用一次 OR 调用，token 审计/rotate 语义不变）；no-op 提前返回；未运行不触发；`compressionLevel`/`heartbeatIntervalSeconds`/`ipWhitelist`/`maxConcurrentRequests`/`name` 不在集合。既有 `close_all_clients()`（runtime.rs 旧代码，未改）drain 槽位→`session.close()`→`sync_metrics()`→日志；`ClientLease::drop` 以 `slot_id` 精确保留、不会误删新注册客户端；在途请求经 `session.closed()` → `ClientGone` → 502（SSE 异常终止），不重试不重派（R-81）；重连窗口新请求 503 `NO_CLIENT_CONNECTED` 符合裁定；实例不重启（state/since/desiredState/tunnelToken 不变；仅 `instance.update`，无 `instance.token.rotate`）。wire/AUTH_OK 字段/版本 v3 与 `httpx-client`/`httpx-proto`/`httpx-proxy` 源码均未改。
2. **QA-PROXY-02（TLS 握手阶段超时/失败 → 502）= closed（SE 侧）**。`httpx-tunnel/src/forward.rs`：TCP `timeout_at` 超时 → `ConnectTimeout`（504）；TCP 已 established 后 `tokio_rustls` 握手 `timeout_at(connect_deadline)` 超时 → `Tls("TLS handshake timed out after TCP connect")`（固定安全文本），`Ok(Err)` → `Tls(err)`（证书/alert/EOF）；TCP 非超时错误 → `Unreachable`（502）；`hyper http1::handshake` 超时/错误 → `Protocol`（502）；响应头超时仍 `ResponseTimeout`（504）。TCP+TLS 共享同一 `connect_deadline`（`targetConnectTimeoutMs` 不变、无新配置项）。链路映射一致：`Tls` → `AbortCode::TargetTlsError(4)` / `ErrorKind::Tls` → 客户端 `ABORT(4)` + `TARGET_RESULT(FailedBeforeHeaders, errorKind=Tls)` → 服务端 `TunnelRequestError::TargetTls` → proxy `502 BAD_GATEWAY`（消息固定通用）。
3. **Rust 回归（t124 自带）= 真实、可区分旧缺陷**：新增单测（instances 1 个、forward 5 个）与真实 debug e2e `qa_proxy_hot_reconnect.rs`（真实 server + 既有 debug client + Python HTTPS/明文目标）；SE 在冻结的 t124 定稿快照上**独立复跑全部通过**（§4.6）：workspace **344 passed / 0 failed / 0 ignored**（35 result 行），server 92、tunnel 36、proxy 32；check/fmt/clippy/doc 全 exit0。
4. **t126 QA 测试更新 = 严格化成立、无弱化**：E20 旧「只判 504 → 5000ms 假通过」已改为「初始 5000 → PATCH 300 → 等重连 → 504 耗时 0.25–2.0s」；E19 hot 要求观察到断连+同 PID 重连、≤2.2s 首个 200、since/token 不变、审计无 rotate；E19 plaintext 坚持 **502**（不以 504 退让）、0.8–4.0s、目标 0 HTTP，并新增默认 10000ms→约 10s 502 用例；新增 4 类 7 方法覆盖 4 字段重连与负向。t114 旧 121 方法与现 129 方法 ID 逐一对齐：**0 删除、+8 新增**；无 skip/xfail；COVERAGE/README 同步。
5. **t125 文档 CR**：protocol/architecture/config/test-plan 与 t123 裁定逐条一致；`requirements.md` 未改；CR 记录与哈希清楚；19:12 后续修订仅把「可主动关闭」许可语气改为必做「应主动关闭」，并修正 CR 记录笔误，语义未变。
6. **范围边界**：评审期间 backend-control2 并行执行 t128（D03/D04/D05），改动了 `instances/mod.rs`、`logging/store.rs`、`audit.rs`、`httpx-metrics/src/service.rs`、`httpx-metrics/tests/service_contract.rs`、新增 `tests/qa_auth_d03_d04_d05.rs`、`README.md`。本评审用 t124 定稿快照隔离（重建哈希与 t124 报告精确一致，见 §3）；t128/t130 不在本单范围，分别由 t129/t131 评审。

---

## 2. 材料、哈希与变更清单

### 2.1 t124（backend-control2；任务 changedPaths 恰 4 文件）

| 文件 | 大小 | SHA-256 | mtime | 说明 |
|---|---|---|---|---|
| `crates/httpx-server/src/instances/mod.rs` | 104,366 B | `01f0a4248957a9afd8a3f00690346388def694108da0d224145f837010d796ab` | （t124 定稿，20:41:40；工作树 mtime 已被 t128 覆盖，见 §3） | 4 字段集合 + `client_reconnect_required` + `patch_inner` OR 触发 + 单测（+ 模块/注释文档） |
| `crates/httpx-server/tests/qa_proxy_hot_reconnect.rs`（新增） | 28,253 B | `66067d2f18ea2d966cc75d0f991b4a499d7bbf23f191ff079b555a370c79789b` | 20:24:04 | 真实 debug e2e（QA-PROXY-01/02） |
| `crates/httpx-tunnel/src/forward.rs` | 31,941 B | `5cda0768eeabe555173b17c2066cf2a73a4b206d975dad46369d9b1067a2f5e7` | 20:26:02 | TLS 握手 timeout → `Tls`；hyper handshake → `Protocol`；文档 + 5 新单测 |
| `README.md` | 40,651 B | `f299621b26940952dc963a0bc677e190ca756911dbbd27fcff655f400bdcad1b` | 20:30:44 | t124 说明（含「改 tunnel/client 后先 `scripts\cargo.ps1 build -p httpx-client`（仅 debug）」）；**20:58:15 起被 t128 改为 41,658B/`fad573b1…`**，不属 t124 |

**t124 未改（对照/边界）**：
- `crates/httpx-client/**`（最新 mtime 10:50）、`crates/httpx-proto/**`（00:23）、`crates/httpx-tunnel/src/{server,client,...}.rs`（10:16/09:19）、`crates/httpx-proxy/**`（runtime.rs 35,544B/`03bc230b72b386a5d5158aa57a254741968fc9b1b0fe25c9b856d5c5d169d4eb` 10:29:21；service.rs 25,896B/`def0b516c74324fb54d2eb80f1e67c4d9455b667d04b8dce92424768592ce918` 10:04:10；listener.rs 30,022B/`a561c03217e2f2ab2ca7757d77bb498109d0c420c8b62a11122a3d6d67820dc2` 11:04:10）——未改（无客户端核心改动、无 wire 改动）。
- 根 `Cargo.toml` 4,214B/`e9e5cf77…`、`Cargo.lock` 56,651B/`533503b7…`；`scripts/**`；`web/out`（65 文件，最新 09:25:51）；`tests/e2e/proxy/**`（最新 19:11:00，t126 后未动）；`docs/*.md`（最新 19:12:22，t125 后未动）。
- mtime 窗口扫描 `(20:10:58, 20:41:41]`：crates/scripts/web 内仅 `forward.rs`（20:26:02）、`qa_proxy_hot_reconnect.rs`（20:24:04）；根 `README.md` 20:30:44；`docs/reviews` 仅 t122 的 2 个文件（20:21）；`instances/mod.rs` mtime 之后被 t128 覆盖，用定稿哈希锁定（§3）。与 t124 报告「相对 t121 仅 4 文件」一致。

### 2.2 t125（TSE 文档 CR，含 19:12 后续修订）

| 文件 | 大小 | SHA-256 | 备注 |
|---|---|---|---|
| `docs/protocol.md` | 54,305 B | `c8901646038ab199aacd0c537303386326c2d252a820263f1007f68d9867f4e8` | 首版 CR 53,938B/`988f7a60…`（19:08 报告）；19:12:22 必做措辞修订 +367B（原 47,087B/`232fabd1…`） |
| `docs/architecture.md` | 191,772 B | `1cc6d52f48b368d6a2bcfc9b404ac5475424b6586856e421a7f6e0205d14bf44` | 原 186,449B/`38c72679…` |
| `docs/config.md` | 45,315 B | `7facb26c925ded0aca49817fda3b0b2d854c28c56b06a88974fdab4bebb57bd8` | 原 40,896B/`4aefa282…` |
| `docs/test-plan.md` | 403,598 B | `e4c7b1d777f63e7395fc866d8f641374189f1e39ddb0def5208f90b6e16c84ed` | v1.5→v1.6；原 392,263B/`21769091…` |
| `docs/reviews/qa-proxy-defect-doc-cr.md`（新增） | 21,896 B | `8e504847cec45eb157177f0c5fd4cb62948d38e5d017a7aa3c7733ea0525fc2c` | CR 执行记录（19:12:52） |
| `docs/requirements.md` | 270,788 B | `71f94d6bc6e03e0dff10deb4a3c698a6fd04869fb99f842de1ac3cdd4f14c8cf` | **未改**（与 t123 时一致；用户需求原文） |
| `docs/reviews/qa-proxy-defect-se-ruling.md` | 39,994 B | `5539ba8d…`（同上） | 未改 |
| `docs/api-contract.md` / `quality-gate.md` / `wbs-wave2.md` | 52,911 / 42,770 / 96,638 B | `4f575a2c…` / `d3d94b08…` / `e071840d…` | 未改（契约/R-161 相关未触碰） |

### 2.3 t126（qa-proxy；全部在 `tests/e2e/proxy/**`，6 文件）

| 文件 | 大小 | SHA-256 | 说明 |
|---|---|---|---|
| `_proxy_support.py` | 53,737 B | `cb402b00fa7e154ec0069919ee2b32e0b16fd459b9992eaca350622e08bb8185` | 新增 `wait_client_reconnected` / `patch_hot_and_wait_reconnect` / `monitor_connected_stays` |
| `test_e_target_errors.py` | 40,808 B | `71447831d5bdcff54eb61ccf5e7195390bd6e931431b40464ffb3617d074b2a7` | E17/E19/E20 严格化 + 新增默认 10s 方法 |
| `test_e_hot_field_reconnect.py`（新增） | 24,466 B | `7c6701dfcf06c21aa4d04025ce8668a56fa56446316ab68515f65728ce6cbb55` | 4 类 7 方法（E09/E17 热重连、D07/E18 负向） |
| `check_coverage.py` | 19,898 B | `19add515fc5e9045490f82f864b3512f714be70d507f82cd372207a02b14526c` | 覆盖校验同步 |
| `COVERAGE.md` | 23,450 B | `9232f800e6a43c264923652af03c631ea189c5df40f0c3f030a39d477bec0218` | 覆盖图同步 |
| `README.md`（proxy 套件） | 13,737 B | `3cfc5ddf98b553018a5d673ab20842895b8f6d35e09fda409c25f0a6f83fb3da` | 语义/旧 RC 预期失败项/待新 RC 复测清单 |

仅此 6 文件 mtime 在 19:06–19:11；其它 `tests/e2e/proxy/test_*.py` 最新 18:14:55 或更早，未改；`tests/common`、`tests/fixtures`、`tests/acceptance` 等未改（mock_target 的 `gate`/`maxWaitMs`/`release` 为既有能力，见 §4.4）。

### 2.4 旧 RC / origin（评审时核对，均未触碰）

- `target/release/httpx-server.exe` 9,878,528 B / 15:09:25 / `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`（旧 RC，含旧缺陷；**未覆盖**）。
- `target/release/httpx-client.exe` 5,801,984 B / 13:10:34 / `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`（旧 RC；未覆盖）。
- `origin`：`git status --short` 空，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（clean）。
- 评审期间未运行 `build --release`、`smoke.ps1`、`verify.ps1`；SE 的独立构建/测试全部在隔离副本（§4.6），与 `new/target` 无关。

---

## 3. 范围边界：t124 定稿 vs t128 并行改动

评审开始时（20:48）工作树 `instances/mod.rs` 已被并行执行的 **t128**（D03/D04/D05，backend-control2）改动。为把 t124 与 t128 严格分开：

1. **重建 t124 定稿快照**：`D:\proxy\new\target\doc\src\httpx_server\instances\mod.rs.html`（mtime 20:38:56，t124 最终 `cargo doc` 验证生成，早于 t124 完成 20:41:40）为 rustdoc 源页（逐行编号）；去除行号锚点/标签/HTML 实体后还原为源码，得 **104,366 B / SHA-256 `01f0a4248957a9afd8a3f00690346388def694108da0d224145f837010d796ab`**，与 t124 完成报告所列最终哈希**逐字节一致**（SHA-256 原像一致），存 `%TEMP%\se2-t127\t124-instances-mod.rs`。
2. **交叉核对**：backend-control2 独立从 WIP 逆向去除其 t128 的 4 处 hunk 得到同一哈希 `01f0a424…`（其副本 `%TEMP%\t124-final-instances-mod.rs` 亦一致）；其列出的 4 处 hunk 与 SE 对 `t124-final(20:51 WIP 拷贝)` 的 `git diff --no-index` **完全一致**：仅 D03 的 a) 新增 `port_in_use_audit_detail(name, field)` helper；b) `start_entry` bind 失败审计 detail 改用它；c) `spawn_instance_servers` 失败审计 detail 改用它；d) tests 末尾新增 `port_in_use_start_failure_audit_detail_has_safe_readable_reason`（合计 +55/−2 行）。**t124 的 `CLIENT_AUTH_SNAPSHOT_FIELDS`/`client_reconnect_required`/`patch_inner`/其单测一字未动**。
3. **同法锁定 t124 时其它文件基线**（供隔离副本）：`logging/store.rs` 33,752B/`554a8b37…`（rustdoc 20:38:56）、`audit.rs` 48,085B/`c99f00d0…`（rustdoc 20:38:56）——与 t122 记录基线一致；`httpx-metrics/src/service.rs` 17,950B/`6917a9de…`（rustdoc 13:11:23；WIP diff 仅 D05 的 `refresh_snapshot_interval` + reporter notify 分支两处；backend-control2 确认 t124 时即此哈希）；`httpx-metrics/tests/service_contract.rs` 17,067B/`320d938b…`（backend-control2 还原：t128 仅追加 1 个 D05 测试块）。
4. t128 随后又修改了 `README.md`（20:58:15，41,658B/`fad573b1…`）、`audit.rs`、`metrics/service.rs` 等并新增 `crates/httpx-server/tests/qa_auth_d03_d04_d05.rs`（20:56:27）。**t128/t130 不属 t127**；其对 t124 文件无逻辑影响（唯一重合 `instances/mod.rs` 已按 hunk 证明仅 D03）。

---

## 4. 逐项复核与证据

### 4.1 QA-PROXY-01 代码复核（`instances/mod.rs` t124 定稿；行号为该定稿）

- **触发集合（L379–398）**：`CLIENT_AUTH_SNAPSHOT_FIELDS = ["targetTlsInsecure","targetConnectTimeoutMs","targetResponseHeaderTimeoutMs","maxRequestBodyBytes"]`（恰 4 个，长度断言=4）；`client_reconnect_required(changed_fields)` 判 `any(field ∈ 集合)`；单测逐一断言 4 个字段名均在 `INSTANCE_CONFIG_FIELDS`（防拼写漂移）。注释明确 `compressionLevel`/`heartbeatIntervalSeconds` 为连接级（K-07），`ipWhitelist`/`maxConcurrentRequests`/`name` 由服务端每请求即时读取，均不得触发断连。
- **PATCH 流程（L897–1014）**：`patch()` → `patch_inner()`；持 `op_lock`、`topology_lock`、`persist_lock`；读取 `(current, is_running = state==Running, desired)`；`validate_instance_patch` + 冲突校验；`apply_instance_patch`；按 `INSTANCE_CONFIG_FIELDS` 逐字段比较序列化前后值得 `changed_fields`（只有**实际值变化**才入列）；**`changed_fields.is_empty()` → 直接返回（no-op 不落盘、不审计、不断连）**；`persist_one_locked` 成功后才提交内存 `config` 并取 `runtime`；`token_changed = "tunnelToken" ∈ changed_fields`；`auth_snapshot_changed = client_reconnect_required(&changed_fields)`；**`if is_running { if let Some(runtime) = &runtime { runtime.update_hot(&new_config, true); if token_changed || auth_snapshot_changed { runtime.close_all_clients(); } } }`**（L956–967）。随后才释放锁并写审计：`instance.update`（`changedFields` 为实际变化字段；token 变化另加 `tunnelToken:"changed"`，绝不写令牌值）；**仅 `if token_changed`** 额外记一条 `instance.token.rotate {rotated:true}`（L972–1006）。→ 4 字段触发时**只关闭一次**（OR）、**恰一条 `instance.update`**、**无 rotate**；token 变化保持原「断开 + 一次 rotate」；token 与快照字段同时变化仍只关一次、审计为 update(+rotate)。
- **未运行**：`is_running=false`（Stopped；start/stop 持 `op_lock`，PATCH 不会与状态迁移交错）不调用 `update_hot`/`close_all_clients`，配置仅持久化（下次 start 生效）。`is_running=true` 但 `runtime=None`（如自动恢复失败保持 running）同样不触发（无在线客户端）。
- **实例不重启**：`patch_inner` 不触碰 `state`/`since`/`desired`；运行时 `close_all_clients` 不改变 `instance_state`（runtime 的 state 仍 Running）；`tunnelToken` 未变。e2e 实测 `state=running`、`since` 不变、`desiredState=running`、token 不变（§4.3 输出）。
- **负向集合**：`compressionLevel`、`heartbeatIntervalSeconds`、`ipWhitelist`、`maxConcurrentRequests`、`name` 不在集合；`tunnelToken` 不在集合（走独立 `token_changed`）；结构字段 running 时 409 不接受 PATCH；未知/只读字段 422。单测另覆盖 `targetScheme/targetHost/targetPort/proxyPort/tunnelPort` 不触发，以及集合字段与负向字段混合时仍触发。
- **无 wire/客户端核心改动**：AUTH_OK 仍为连接级快照（`httpx-tunnel/src/server.rs` `accept_tunnel` 建连时下发；`SessionInner.max_request_body_bytes`、客户端 `TargetForwarder::from_auth_ok`/`FrameCodec::post_auth` 未改）；`httpx-client/**`、`httpx-proto/**`、`httpx-proxy/**` 未改（§2.1）；仅由服务端在配置实际变化后关闭既有隧道、复用客户端**既有**重连（首等 1s 退避）取新 AUTH_OK。

**`close_all_clients` 并发/租约/指标/在途/SSE 风险审查（runtime.rs / service.rs 旧代码，未改；被 t124 复用于 4 字段）**：
- `ProxyRuntime::close_all_clients()`（runtime.rs L358–376）：在 `clients` 写锁内 `drain(..)` 取走全部 `session`（**先换出新槽位再释放锁**），逐个 `session.close()`（幂等）；`closed>0` 时 `sync_metrics()`（重算 `connectedClients` 写入实例元信息 → 立即为 0）并 `info!(target:"proxy", closed_clients, "closed all tunnel clients")`。无 await、无跨锁回调，不持 op_lock 顺序反转；不与 `add_client`/`ClientLease::drop`/`pick_client` 死锁。
- **租约**：`add_client`（L516–538）单调 `slot_id` 入池并返回 `ClientLease`；`ClientLease::drop`（L114–132）`retain(|slot| slot.slot_id != self.slot_id)`；`close_all_clients` 已 drain 后旧租约 Drop 找不到自己 slot → `removed=false`（不重复日志/指标），**不会误删重连后的新客户端**（新 `slot_id` 不同）。重连客户端新租约正常持有至下次关闭/断开。
- **指标**：`sync_metrics` 在 drain 后立即刷新 connectedClients=0；被关闭会话任务结束时 `drop(lease)` 无重复变更。`update_hot` 已先写入新配置并 `sync_metrics`（name/state/compressionLevel）。在途失败按既有口径记 `errors.tunnel.client` 等（旧 token rotate/stop 同路径，行为一致；非新增缺陷）。
- **在途/SSE（R-81 语义）**：`service.rs` 每请求只 `pick_client()` 一次（L570）、不重试/不换第二个客户端（L569 注释、无重试代码）；`select!`（biased）监听 `session.closed()` → `TunnelRequestError::ClientGone` → `map_tunnel_error` 502 `BAD_GATEWAY`（L122–127，category `tunnel.client`，固定文案）；已发响应头的 SSE 由 `TunnelChunkStream` 随会话关闭结束（下游流异常终止，不伪装正常结束）；`InflightGuard`/`RequestLifecycle` RAII 在 future 完成/Drop 时归还名额与 in-flight；被关闭会话的 `RequestGuard` 补 `TargetOutcome::cancelled`（不重复计目标错误、不重发）。→ 与文档「旧在途终止、不重试、SSE 异常终止」一致。
- **重连窗口**：drain 后池为空 → 新请求得到既有 `503 NO_CLIENT_CONNECTED`（JSON 错误信封）；既有客户端进程不退出（token 未变），按既有退避首等 1s 重连取新 AUTH_OK（e2e 实测 1.05–1.12s，≤2.2s 容差）。

**残余观察（low，非阻断）**：见 §5 R-01（握手与 drain 的毫秒级交错窗口）。

**QA-PROXY-01 结论：closed（SE 侧）。**

### 4.2 QA-PROXY-02 代码复核（`crates/httpx-tunnel/src/forward.rs`，t124 定稿，工作树未再改）

- **枚举/映射（L38–108）**：`Unreachable→TargetUnreachable/Unreachable`；`ConnectTimeout→TargetConnectTimeout/ConnectTimeout`；`ResponseTimeout→TargetResponseTimeout/ResponseTimeout`；`Tls→TargetTlsError/Tls`；`Protocol→TargetProtocolError/Protocol`；`AfterHeaders→TargetFailedAfterHeaders/Protocol`；`InvalidRequest→RequestInvalid/None`；`Internal→Internal/Internal`。`abort_message()` 为 `to_string()` 截断 ≤256B（`truncate_utf8`）。
- **转发阶段（L262–416）**：
  - L286–296：`connect_deadline = now + connect_timeout`；`timeout_at(connect_deadline, TcpStream::connect(...))`：`Err(_)` → `ConnectTimeout`（仅此一处 → 504）；`Ok(Err(err))` → `Unreachable`（TCP 拒连/RST/DNS/不可达 → 502）。DNS 解析包含在 connect future 内：预算内失败→Unreachable(502)，耗尽→ConnectTimeout(504)（TCP 未 established）。
  - L298–318：HTTPS 时 `timeout_at(connect_deadline, TlsConnector::connect(...))`（**共享同一 deadline，TLS 仅用 TCP 剩余预算**）：`Err(_)` → `Tls("TLS handshake timed out after TCP connect")`（固定文本、不泄露细节）→ 502；`Ok(Err(err))` → `Tls(err.to_string())`（证书链/主机名/alert/EOF/IO）→ 502；`server_name()` 失败 → `Tls`。TCP 已 established 后任何 TLS 失败不再可能落到 `ConnectTimeout`。
  - L320–336：`handshake_deadline = now + connect_timeout`（独立于 TCP/TLS 预算，符合裁定「TCP+TLS 共享预算只约束建连/TLS；TCP/TLS 之后的 http1 handshake 超时/错误 → Protocol/Internal → 502」）；`Err(_)` → `Protocol("HTTP/1 handshake with target timed out")`；`Ok(Err)` → `Protocol(...)` → 502。
  - L343–376：请求头/Host 构造错误 → `InvalidRequest`/`Internal`；`timeout(response_header_timeout, sender.send_request(...))`：`Err(_)` → `ResponseTimeout`（独立 `targetResponseHeaderTimeoutMs`，504）；`Ok(Err)` → `Protocol`（502）。响应体读取失败 → `AfterHeaders`（不改）。
- **链路映射一致**：客户端 `client.rs` L726–779：`AfterHeaders` → `ABORT(TargetFailedAfterHeaders)` + `TARGET_RESULT(AbortedAfterHeaders, errorKind=Protocol)`；其它 `Err(failure)` → `ABORT(other.abort_code())` + `TARGET_RESULT(FailedBeforeHeaders, error_kind=other.error_kind())`。TLS 超时即 `ABORT(TARGET_TLS_ERROR=4)` + `error_kind=Tls(4)`。服务端 `httpx-tunnel/src/server.rs` `request_inner`（L300–393）等待 `StreamEvent::Abort{code}` → `TunnelRequestError::from_abort_code(code)`（error.rs L75–89：`TargetTlsError→TargetTls`、`TargetConnectTimeout→TargetConnectTimeout`、`TargetUnreachable→TargetUnreachable`、`TargetResponseTimeout→TargetResponseTimeout`、`TargetProtocolError→TargetProtocol`）；`TARGET_RESULT` 只用于指标/信用结算（不复写错误分类）。`httpx-proxy/src/service.rs` `map_tunnel_error`（L120–177）：`TargetTls/TargetUnreachable/TargetProtocol/TargetFailedAfterHeaders/Internal→502 BAD_GATEWAY`、`TargetConnectTimeout/TargetResponseTimeout→504 GATEWAY_TIMEOUT`；下游错误文案为固定通用中文，不含目标/内部细节或秘密；`Target*` 指标口径沿用既有（target outcome 只计一次）。
- **未改语义回归**：正常 HTTP/HTTPS/SSE 透传、自签 strict→502、PATCH insecure→200、响应头超时 504、`https→明文` 1000ms→约 1.0–1.2s 502 与默认 10000ms→约 10s 502（既有 e2e/单测覆盖）。**总预算仍 `targetConnectTimeoutMs`；无新配置项/默认值改动**（config 未改）。
- 生产段（forward.rs 1..452、instances/mod.rs t124 定稿 1..~1614 生产区）无 `unwrap/expect/panic/todo/unimplemented/unsafe/TODO/FIXME`（t124 报告扫描；SE 复读确认新增段无此类）。

**QA-PROXY-02 结论：closed（SE 侧）。**

### 4.3 Rust 回归测试复核（t124 自带；实测输出见 §4.6）

- `instances::tests::client_auth_snapshot_fields_drive_reconnect_only_for_request_scoped_fields`（定稿 L2539–2601）：4 字段单独/与负向混合均触发；`compressionLevel/heartbeatIntervalSeconds/ipWhitelist/maxConcurrentRequests/name/tunnelToken/结构字段` 均不触发；空集/纯负向不触发；token+字段同时变化触发（调用点 OR 只关一次）；字段名与 `INSTANCE_CONFIG_FIELDS` 对齐、长度=4。**SE 实跑：ok**。
- `forward.rs` 5 个新单测（实测 ok）：
  1. `tls_handshake_timeout_after_tcp_connect_is_target_tls_error_not_connect_timeout`：真实明文 listener 读 TLS 记录前缀（断言首字节 0x16）但不回 ServerHello；300ms 预算下 elapsed 250ms–3s，`Tls` 且消息含固定超时文本、`AbortCode::TargetTlsError`、`ErrorKind::Tls`。**能区分旧 bug（旧为 ConnectTimeout/504）**。
  2. `refused_tcp_is_unreachable_and_tls_peer_eof_is_tls_error`：关闭端口→`Unreachable`(Abort1/Unreachable)；accept 后立即关→`Tls`(Abort4/Tls)。
  3. `tcp_connect_timeout_to_blackhole_stays_connect_timeout`：HTTP 192.0.2.1:81、300ms→`ConnectTimeout`(Abort2/ConnectTimeout)、250ms–3s（保留 TCP 超时→504）。
  4. `response_header_timeout_stays_response_timeout_and_normal_http_still_succeeds`：挂起头目标 200ms→`ResponseTimeout`(Abort3，150ms–1.5s，早于目标 2s 回复)；正常 HTTP 200 `HELLO` 透传。
  5. `phase_failure_mapping_keeps_connect_and_response_timeouts_on_gateway_timeout`：映射表（Tls/Protocol→502 类；ConnectTimeout/ResponseTimeout→504 类；Unreachable→Abort1；abort_message ≤256B）。
- 新增真实 debug e2e `real_debug_proxy_hot_fields_reconnect_and_tls_phase_mapping`（`qa_proxy_hot_reconnect.rs`，576 行，单 `#[test]` 驱动内嵌 Python 脚本；使用 `env!("CARGO_BIN_EXE_httpx-server")` 启动真实 debug server，`--static-dir web/out`，spawn 既有 `target/debug/httpx-client.exe`（`HTTPPROXY_TUNNEL_TOKEN` 环境变量，`--insecure`），Python `ThreadingHTTPServer` 自签 HTTPS 目标 + 挂起明文 TLS 目标 + 无监听保留端口 + 192.0.2.1 黑洞）。断言要点：
  - **QA-PROXY-02**：https→明文（`targetTlsInsecure=true, targetConnectTimeoutMs=1000`）→ `502 BAD_GATEWAY`、`0.8–4.0s`、目标 HTTP 0 次、目标确收 ClientHello 字节、实例 running/客户端存活；随后 PATCH 1000→10000 要求 `connectedClients` 立即 0、≤2.2s 重连、同客户端 10s 预算 → `502 BAD_GATEWAY` 9–12s、目标仍 0 HTTP；TCP 拒绝→`502 BAD_GATEWAY` <6s；192.0.2.1:81 500ms→`504 GATEWAY_TIMEOUT` 0.3–3.0s。
  - **QA-PROXY-01**：两客户端；先 strict 自签→502（客户端仍 2）；`trigger_patch` 对 5 个触发 PATCH（`targetTlsInsecure` true；`targetResponseHeaderTimeoutMs` 5000→300；`maxRequestBodyBytes` 1024→4096；4096→1024；`targetConnectTimeoutMs` 1000→1500 且混合 `compressionLevel` 12→16）逐一断言：PATCH 后**立即 connectedClients==0**、≤2.2s 恢复 2、同一批 PID 存活、state/since/desiredState/token 不变、新增审计恰 1 条 `instance.update` 且 `changedFields` 集合等于预期、`closed all tunnel clients` 日志每次恰 +1。效果验证：PATCH insecure 后同客户端 `/ok`→200 `SELF-SIGNED-OK-0123456789`；header timeout 后 `/hang-headers`→504 且 0.2–2.0s（旧快照会约 5s）；body 4096 后 3000B POST→200 len=3000，降回 1024 后 1025B→413 `PAYLOAD_TOO_LARGE`。
  - 负向：`compressionLevel` 15、`heartbeatIntervalSeconds` 20、`ipWhitelist ["127.0.0.1"]`、`maxConcurrentRequests` 512、`name` 改名逐一 `expect_no_reconnect`：connectedClients 恒 2（4×50ms 采样）、无 close 日志、仅 1 条 `instance.update` 对应 changedFields、PID 存活；no-op（同值 `targetTlsInsecure:true`）无审计/无断连。终检：审计 10 条 update（5 触发+5 负向）/0 rotate、close 日志 base+5、state/since/token 不变。
  - 测试质量评述：真 server/真 client/真目标，非自证；断言是「状态+时间窗+日志/审计计数+同一进程 PID+内容」，旧 RC 上必失败（不会假通过）；`trigger_patch` 的 immediately==0 由 `close_all_clients` 在响应前同步完成 + 客户端 ≥1s 退避保证稳定（实测 1.05–1.12s）。**SE 独立实跑通过（§4.6）**。
  - 运行注意（非缺陷）：e2e 依赖 `target/debug/httpx-client.exe`（client 未改，但新副本/新环境需先 `cargo build -p httpx-client`（仅 debug）；`cargo test --workspace` 不保证生成该 debug 可执行文件——t124 README 已注明；SE 在隔离副本先 build client 再跑，全过）。

### 4.4 QA 测试更新复核（t126，静态；未在旧/新 release 上运行——留待新 RC）

- **`_proxy_support.py` 新增**（L902–991）：
  - `wait_client_reconnected(api, iid, expected_clients, timeout=2.2, drop_timeout=1.2)`：每 15ms 轮询 `connectedClients`，**必须先观察到 `< expected_clients`（dropped=True，记录 drop 时刻）再回到 expected** 才返回；1.2s 内无 drop 返回 `dropped=False`（调用方断言失败）；超时 `self.fail`。返回 `dropSeconds/reconnectSeconds`。
  - `patch_hot_and_wait_reconnect(api, iid, fields, expected_clients, timeout=2.2)`：记录 before → PATCH 200 → `wait_client_reconnected` → 断言 `dropped`、总耗时（含 PATCH）≤2.2s、after 的 `state=="running"`、`since` 不变、`desiredState` 不变、`tunnelToken` 不变、`connectedClients==expected`；返回 before/patched/after 与耗时（写 evidence）。
  - `monitor_connected_stays(api, iid, expected, duration=1.35, interval=0.025)`：>1.35s（大于首等 1s 重连退避）持续轮询，任何一次 `connectedClients != expected` 即 fail；用于负向。
  - 复核意见：三 helper 真实等待/观察，不是 sleep 后看结果；断言与 t123 语义一一对应。`wait_client_reconnected` 对「PATCH 后 reconnect 快于首次轮询」不可能（客户端首等 1s）；对 `expected_clients=2` 以「低于 2 即 drop、回到 2 即恢复」判断，合理。
- **`test_e_target_errors.py`**：
  - TC-E17 `test_response_header_timeout_returns_504_and_metrics`（L93–134）：初始 `targetResponseHeaderTimeoutMs=5000`，`patch_hot_and_wait_reconnect(...300)`，断言客户端仍存活；`/hang-headers?gate=e17-timeout&maxWaitMs=10000` → `504 GATEWAY_TIMEOUT`，**0.25–2.0s**（注释明确旧 5000ms 快照拖到 5s 不得假通过）；保留 `http.requests+1/completed 0/failed 1/target.failures 1/errors 1`、errorsByCategory target ≥1、5xx +1、inFlight=0、目标命中≥1 与 evidence dump。
  - TC-E17 `test_connect_timeout_against_blackhole_is_504_or_immediate_os_502`（L147–177）：`target_host=10.255.255.1:81`、`targetConnectTimeoutMs=1000`；504 必须 `GATEWAY_TIMEOUT` 且 0.8–4.0s；502 只在 `<0.95s`（预算前即时 OS 拒绝/不可达）且 `BAD_GATEWAY` 才接受——**超时被误分类为 502 会失败**；目标运行状态/client 存活保留。
  - TC-E19 hot（L358–451）：`wait_client_reconnected(timeout=2.2)` 断言 `dropped=True`、同 PID 存活；PATCH 后 2.2s 内轮询 `/ok`，只接受 200（`0123456789`+`x-target:ok`）或重连窗口 `503 NO_CLIENT_CONNECTED`/连接异常，其它状态（如旧快照下的 502）直接 fail；断言总耗时 ≤2.2s、state/since/desiredState/token 不变、connectedClients=1；审计 `instance.update.changedFields` 含 `targetTlsInsecure`、`instance.token.rotate` 条数不增；evidence 记录 attempts/耗时/PID；保留 HTTPS 目标 SSE 3 事件与 503 透传。
  - TC-E19 plaintext（L453–481）：`https→明文`、insecure=true、1000ms → **`502 BAD_GATEWAY`（不退让为 504）**、0.8–4.0s、目标 `totalRequests==0`、实例 running/客户端存活；evidence `targetPlainRequestsSeen=0`。
  - TC-E19 新增 `test_https_to_plaintext_default_10s_timeout_returns_502`（L483–505）：`targetConnectTimeoutMs=10000` → 502、8.0–13.0s、目标 0 HTTP、实例/客户端健康。
  - TC-E20 `test_six_proxy_error_envelopes_are_json_without_stack_paths_or_secrets`（L515–614）：仍汇总 6 类错误（503 no client、503 concurrency、405、413、502、504），每类 `assert_proxy_error` + `proxy_error_leak_check`（token/session/CSRF/默认口令）+ 无 details + message 可读；**504 子项改为**：初始 5000 → `patch_hot_and_wait_reconnect(...300)`（expected=1、≤2.2s）→ 断言 PATCH 值 300、since 不变、客户端存活、connectedClients=1 → `/hang-headers?gate=e20&maxWaitMs=10000` → `504 GATEWAY_TIMEOUT` 且 **0.25–2.0s**（注释明确旧假通过路径）；保留 6 个不同 code 断言、状态 running、evidence 记录 reconnect/504 耗时；另一方法（自定义 500 透传/白名单 403 纯文本/≤2.2s 热白名单生效/目标命中计数）未见弱化。
- **`test_e_hot_field_reconnect.py`（新增，416 行，4 类 7 方法）**：
  - `TestD07ConnectionLevelNegative`（TC-D07；3 方法）：仅 `compressionLevel 12→3` 时在途 SSE（8 事件/120ms 间隔、80B）完整 + `monitor_connected_stays(1.35s)` 恒 1 + 同 PID + since/token 不变 + changedFields 含 compressionLevel + 无 rotate；仅 `heartbeatIntervalSeconds 30→2` 时 1.35s 监控恒 1 + 新连接 `probe_tunnel_auth` 的 AUTH_OK `heartbeatIntervalSeconds==2` + 既有连接 `/ok` 仍 200 + 无 rotate；no-op（同值 12）监控 1.3s 恒 1 + `api.audit` 条数前后相等 + 无新增 instance.update。
  - `TestE18NonReconnectHotFields`（TC-E18；1 方法）：顺序 PATCH `name`、`maxConcurrentRequests 4`、`ipWhitelist ["127.0.0.1"]` 后立即 `/ok` 200、1.35s 监控恒 1、同 PID、再次 `/ok` 200、changedFields 含三字段、无 rotate、目标命中≥2。
  - `TestE09RequestLevelMaxBody`（TC-E09；1 方法）：1024 旧限（1024B→200 len/sha 校验；1025B→413 且目标仅 1 次请求）→ 双客户端 `patch_hot_and_wait_reconnect(...4096, expected=2)` → 两 PID 存活、connectedClients=2 → **4×3000B POST `/hash` 全 200 且 len/sha256 一致**（round-robin 覆盖两客户端新 codec；旧 codec 下会 502）→ 目标累计 5 → 降回 1024 重连（expected=2）→ 1025B 与 3000B 均 `413 PAYLOAD_TOO_LARGE` 且目标计数不变 → 1024B→200（累计 6）→ changedFields 含 maxRequestBodyBytes、无 rotate。
  - `TestE17RequestLevelHotTimeouts`（TC-E17；2 方法）：header timeout 5000→300 重连后 504 在 0.25–2.0s；connect timeout 10000→300 重连后，重连前/后 `probe_tunnel_auth` 的 AUTH_OK `targetConnectTimeoutMs` 为 10000→300，`/ok` 200，无 rotate、changedFields 含该字段、同 PID。
  - 复核意见：断言真实（服务端/客户端/目标/审计/指标/原始 AUTH_OK 探针），可区分旧 RC（旧 RC 无断连→`patch_hot_and_wait_reconnect` 的 dropped=False 失败；旧 codec/旧 timeout 也会被内容/耗时识别）；未发现自证式断言或对被测行为的弱化。
- **不删用例/不加 skip/不弱化**：SE 用 t114 旧 `runner-results.json`（121 方法）与现 discovery（`--start-dir e2e --start-dir perf` → **129 方法**）按 ID（去 `proxy.`/`restart.` 前缀）比对：**0 删除；恰好 +8** = 新文件 7 方法 + `TestE19TargetHttps.test_https_to_plaintext_default_10s_timeout_returns_502`。全 `tests/e2e/proxy/*.py` 无 `skip/skipTest/skipIf/skipUnless/expectedFailure` 装饰（仅 `check_coverage.py` 自身代码字符串含 `skipTest` 名字）。旧报告中 E17/E19/E20 各方法同名仍在，P0 用例（E15/E16 等）文件未改。
- **静态验证（SE 独立复跑）**：`python -m py_compile _proxy_support.py test_e_target_errors.py test_e_hot_field_reconnect.py check_coverage.py` → **exit 0**；`python check_coverage.py` → `qa-proxy coverage: owned TCs=55 (matrix rows=61) classes=62 test methods=129 collaboration=['TC-K01','TC-K03','TC-K07'] / missing TCs=0 errors=0 / COVERAGE: OK`；`python common/runner.py --list-tags`（默认仅 `tests/e2e`）→ discovered=128（proxy 125 + restart 3）p0=44/p1=78/p2=4；加 `--start-dir e2e --start-dir perf` → **discovered=129、p0=44、p1=78、p2=5、unique TCs=58**，与 t126 报告一致。
- **COVERAGE/README 同步**：COVERAGE 头部「58 TC（自有 55+协作 3）/129 方法/62 类」与实际一致；TC-D07/E09/E17/E18 行新增新类方法；COVERAGE L91 说明新文件；proxy README L28–29 文件表、L39 计数、L71–73 记录 t114 旧 RC 结果与 t126 更新/待新 RC 复测清单、旧 RC 预期失败项（E19 两方法/E20/E17/E09 新断言等）。未见矛盾或虚称旧 RC 通过。
- **harness 能力**：`tests/fixtures/mock_target.py` L419–423 `/hang-headers` 支持 `gate` 与 `maxWaitMs`（`gate.wait(timeout=max_wait)` 后回 200）；`release()` 在 L756 / 状态 gate 在 L78–112 为既有能力；E17/E20 的 `target.release(...)` 调用有效。`probes.probe_tunnel_auth` 返回 `{"kind":"SERVER_AUTH_OK","ok":True,"auth":{...}}`（`parse_auth_ok`），与测试 `probe["auth"]["..."]` 一致。
- **限制**：按 t126 范围本轮未在旧 release（含旧缺陷）上执行这些测试，也不以旧 release 作为验收；新 RC 重建后由 QA 实跑定向（TC-D14/E19/E17/E09/D07/E18 等）+ 全量，TSE 验证/Java 重跑由 TSE 负责。

### 4.5 文档 CR 复核（t125 + 19:12 后续修订；对照 t123 裁定逐条）

| 裁定要点 | protocol.md | architecture.md | config.md | test-plan.md | 结论 |
|---|---|---|---|---|---|
| AUTH_OK 仍连接级快照、wire/version=3 不变、连接内不改写 | L164、L494 | L7、L797、L1008 | L203 | v1.6 头部/L1470 | 一致 |
| running PATCH 实际改变 4 字段之一 → 先 `update_hot` 再 `close_all_clients()`；必做 | L7、L164–166、L439 | L7、L673、L797、L1001、L1008 | L7、L187–194、L203、L371、L425 | L351/353/357、L698/700/701、L1012/1014/1015、L1470 | 一致（含 19:12 必做措辞） |
| 4 字段精确集合：`targetTlsInsecure`/`targetConnectTimeoutMs`/`targetResponseHeaderTimeoutMs`/`maxRequestBodyBytes`；no-op 不触发 | L165、L439 | L673、L1001 | L189/192–194、L203 | L357、L1015 | 一致 |
| 既有客户端进程不退出、原 token、既有退避首等 1s 重连取新 AUTH_OK；≤2s（容差 2.2s，实测约 1.0–1.3s） | L164、L166、L439 | L673、L797、L1008 | L189/192–194、L203 | L357、L700、L1015 | 一致 |
| 重连窗口新请求可 503 NO_CLIENT_CONNECTED；旧在途未发头→502/已发头/SSE→异常终止；不重试不重发（R-81） | L166、L439 | L673、L797、L1008 | L203 | L357、L700、L1015 | 一致 |
| 实例不重启：state=running、since/desiredState/tunnelToken 不变；仅 instance.update changedFields；无 token.rotate 审计 | L166、L439 | L673、L797、L1008 | L203 | L357、L700、L1015 | 一致 |
| 仅 `compressionLevel`/`heartbeatIntervalSeconds` 单独变化不得断连（连接级 K-07/R-95，仅新连接采用）；`ipWhitelist`/`maxConcurrentRequests`/`name` 不断连 | L165、L410、L438–439 | L7、L797、L1001、L1008 | L187/191、L203 | L351/357、L1014/1015 | 一致 |
| `tunnelToken` 既有失效/断开语义不变；同时变化正常关闭一次 | L165、L439 | L673、L675、L1001 | L188、L203 | L357、L1015 | 一致 |
| TCP 未 established 超时 → TARGET_CONNECT_TIMEOUT(2) → 504 | L254、L428 | L781、L1008 | L192、L204 | L353、L698/L1012、L1015 | 一致 |
| TCP 已 established 后 TLS 握手超时/失败/证书/alert/EOF（含 https→明文/挂起）→ TARGET_TLS_ERROR(4) → 502；不得归 504；1000ms 约 1.0–1.2s/≤4s；默认 10000ms 约 10s 返回 502 不挂起 | L256、L430、L433 | L7、L781、L1008 | L192、L204 | L353、L698/700、L1012/L1014 | 一致 |
| TCP 拒连/DNS/不可达（非超时）→ TARGET_UNREACHABLE(1) → 502 | L253、L428–429、L433 | L781、L1008 | L204 | L353、L698/700 | 一致 |
| 响应头等待超时 → TARGET_RESPONSE_TIMEOUT(3) → 504（独立 targetResponseHeaderTimeoutMs，从发送起算） | L255、L432–433 | L784、L1008 | L193、L204 | L353、L698、L1012 | 一致 |
| TCP/TLS 之后 hyper http1 handshake 超时/错误 → Protocol/Internal(5/8) → 502，不归 TCP connect timeout | L257、L431、L433 | L7、L782、L1008 | L204 | L353、L698/700、L1012 | 一致 |
| 总预算仍 TCP+TLS 共享 `targetConnectTimeoutMs` 同一 deadline；不新增配置项/不改默认值 | L428、L430、L433 | L781 | L192、L204 | L353、L698、L700 | 一致 |
| test-plan E19 等待重连后 ≤2.2s 同客户端进程 200/SSE、since/token 不变；E20 必须等重连+耗时窗口（旧 5000ms 假通过不可沿用） | — | — | — | L353、L698/700/701、L1012/L1014、L1015、L1470（v1.6） | 一致 |
| 新增 L1015 回归/负向：maxRequestBodyBytes 1024↔4096 重连大请求成功/调小 413；两超时热重连；仅 compression/heartbeat/ipWhitelist/maxConcurrent/name/no-op 不断连 | — | — | — | L1015 | 一致 |
| 不改 R-161/JD/允许差异/45 例矩阵/§8.12；requirements 原文不改 | — | — | — | §8.12-6 L1270 仅交叉引用；R-161 行未改 | 一致（R-161 行未在本表，SE 核对 L1269/L1270 未改） |

- **19:12 后续修订复核**：`docs/protocol.md` L7/L164/L165/L439 将「可主动关闭」许可语气统一改为必做「应主动关闭（本实现必须；否则既有连接无法取得新 AUTH_OK）」，并明确触发集合恰为 4 字段实际值变化 + 既有令牌机制、no-op 不触发（+367B；最终 54,305B/`c8901646…`）；`qa-proxy-defect-doc-cr.md` 修正 protocol 大小笔误并更新为最终大小/哈希。属对原 SE 预复核 2 项 low 的响应，语义未扩大/未变更；其余 architecture/config/test-plan/requirements/裁定/旧 RC 未动（哈希见 §2.2）。
- **变更记录/哈希清楚**：四个文档头部「修订（CR 澄清）」与文末均标注 t125 非破坏性内部 CR、不改需求/AC/wire/版本；CR 记录含逐字段表、阶段表、test-plan 变更与哈希；`review-log.md` 追加 t125 行与修订记录。无新矛盾或歧义。`requirements.md` 哈希保持 `71f94d6b…`（270,788B）、`api-contract.md` 未改。
- 结论：**文档 CR 通过（SE 侧）**，requirements 用户需求原文未改。

### 4.6 独立验证（SE 在冻结的 t124 定稿快照上复跑；仅 debug、离线）

**方法**：在 `D:\proxy\_se2_t127_verify\src` 建只含 `Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`/`crates/**`/`web/out` 的隔离副本，写入 §3 还原的 t124 定稿 5 文件（并排除 t128 新增 `qa_auth_d03_d04_d05.rs`）；逐项核对快照关键文件哈希（`%TEMP%\se2-t127\verify-logs\snapshot-hashes.txt`：instances `01f0a424…` 104,366B、forward `5cda0768…`、qa_proxy_hot_reconnect `66067d2f…`、runtime `03bc230b…`、proxy service `def0b516…`、listener `a561c032…`、audit `c99f00d0…`、store `554a8b37…`、metrics service `6917a9de…`、service_contract `320d938b…`）。用 `D:\proxy\new\scripts\cargo.ps1`（固定工具链 `D:\user\application\.cargo`/`.rustup`）+ `--offline`，在副本自身 `target` 冷构建（与 `new/target` 隔离、不干扰并行 t128）；先 `build -p httpx-client`（debug，供 e2e 的 `target/debug/httpx-client.exe`），再按序复跑。跑完删除副本，日志保存 `%TEMP%\se2-t127\verify-logs\`。

| 步骤 | 命令（workdir=副本根） | exit | 耗时 | 结果 |
|---|---|---|---|---|
| 构建 debug 客户端 | `cargo build -p httpx-client --offline` | 0 | 176.7s | 生成 `target/debug/httpx-client.exe` 9,790,464B |
| 工作区全测 | `cargo test --workspace --offline` | 0 | 413.4s | **35 result 行，344 passed / 0 failed / 0 ignored**（含 server/tunnel/proxy/client/metrics/types/tls/proto/testkit 全部；`QA_PROXY_*` 与既有日志/审计测试均通过） |
| server | `cargo test -p httpx-server --offline` | 0 | 310.7s | **92 passed**：lib 86 + main 0 + cli_contract 2 + **qa_proxy_hot_reconnect 1**（27.30s）+ wp11_e2e 3（20.88s）+ doc 0 |
| tunnel | `cargo test -p httpx-tunnel --offline` | 0 | 96.7s | **36 passed**：lib **13**（含 5 新 stage 单测）+ tunnel_e2e 22 + doctest 1 |
| proxy | `cargo test -p httpx-proxy --offline` | 0 | 64.4s | **32 passed**：lib 10 + proxy_e2e 22 + doc 0 |
| check | `cargo check --workspace --all-targets --offline` | 0 | 126.3s | 0 warning / 0 error |
| fmt | `cargo fmt --all -- --check` | 0 | 36.7s | 无输出（通过） |
| clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 0 | 35.8s | 0 warning / 0 error |
| doc | `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --offline` | 0 | 214.8s | 0 warning / 0 error |

- 计数与 t124 完成报告逐项一致（server 92、tunnel 36、proxy 32、workspace 344、35 result 行；冷构建所以各项耗时更长）。
- 新测试实测行（SE 日志）：
  - `test instances::tests::client_auth_snapshot_fields_drive_reconnect_only_for_request_scoped_fields ... ok`；`test real_debug_proxy_hot_fields_reconnect_and_tls_phase_mapping ... ok`；forward 5 新单测（`tls_handshake_timeout_after_tcp_connect_is_target_tls_error_not_connect_timeout`、`refused_tcp_is_unreachable_and_tls_peer_eof_is_tls_error`、`tcp_connect_timeout_to_blackhole_stays_connect_timeout`、`response_header_timeout_stays_response_timeout_and_normal_http_still_succeeds`、`phase_failure_mapping_keeps_connect_and_response_timeouts_on_gateway_timeout`）全 `... ok`。
  - e2e 真实打印（SE 独立运行）：
    - `QA_PROXY_02_TLS_PHASE_OK elapsed=1.04 status=502 code=BAD_GATEWAY target_http=0 clienthello_bytes=298`
    - `QA_PROXY_02_TLS_PHASE_DEFAULT_BUDGET_OK elapsed=10.03 status=502 code=BAD_GATEWAY reconnect_s=1.07 target_http=0`
    - `QA_PROXY_02_REFUSED_OK elapsed=2.06 status=502 code=BAD_GATEWAY`
    - `QA_PROXY_02_TCP_CONNECT_TIMEOUT_504_OK elapsed=0.53 status=504 code=GATEWAY_TIMEOUT`
    - `QA_PROXY_01_STRICT_SELF_SIGNED_502_OK elapsed=0.05`
    - `QA_PROXY_01_TLS_INSECURE_OK reconnect_s=1.08 same_client_200=true clients=2 since_unchanged=true`
    - `QA_PROXY_01_NEGATIVES_OK compressionLevel heartbeatIntervalSeconds ipWhitelist maxConcurrentRequests name`
    - `QA_PROXY_01_NOOP_OK unchanged_value_no_disconnect_no_audit`
    - `QA_PROXY_01_HEADER_TIMEOUT_OK reconnect_s=1.12 request_s=0.35 status=504 code=GATEWAY_TIMEOUT`
    - `QA_PROXY_01_MAX_BODY_UP_OK reconnect_s=1.07 status=200 body_len=3000`
    - `QA_PROXY_01_MAX_BODY_DOWN_OK reconnect_s=1.05 status=413 code=PAYLOAD_TOO_LARGE`
    - `QA_PROXY_01_CONNECT_TIMEOUT_RECONNECT_OK reconnect_s=1.05 mixed_with_compressionLevel=true same_client_200=true`
    - `QA_PROXY_HOT_REALTIME_OK tlsInsecure+headerTimeout+maxBodyUp+maxBodyDown+connectTimeout=5 triggers reconnect <=2.2s; negatives=5+noop no reconnect; audits=10 updates/0 rotates; clients=2 same_pids=true since_unchanged=true`
  - → 5 次触发重连实测 1.05–1.12s（≤2.2s）、负向 5+no-op 不断连、审计 10 update/0 rotate、两客户端同 PID 恢复、since 不变；TLS 阶段 502 约 1.04s / 默认预算约 10.03s 返回 502 / TCP 黑洞约 0.53s 返回 504 / 拒绝约 2.06s 返回 502（Windows 回环 SYN 重试所致，符合预期）。
- **证据文件（均在 `%TEMP%\se2-t127\verify-logs\`）**：`summary.txt` `b6d09308…`；`test-workspace.log` 82,950B `f4ad88a5…`；`test-server.log` 26,714B `9bde659c…`；`test-tunnel.log` 9,032B `ecf39653…`；`test-proxy.log` 8,330B `8a02c5d7…`；`check-workspace-all-targets.log` 12,736B `772f125f…`；`fmt-check.log` 0B `e3b0c442…`；`clippy-workspace-all-targets.log` 2,482B `d44f6387…`；`doc-workspace-no-deps.log` 4,230B `6f83ee28…`；`build-client-debug.log` 10,612B `cdc9d70c…`；`snapshot-hashes.txt`（快照清单）。另有 `%TEMP%\se2-t127\t124-*.rs`（还原的 t124 定稿文件）、`docsrc\*`（20:38:56 的 rustdoc 源页副本）。
- **未触碰核对（评审期间/之后）**：`new/target/release` 两 exe 哈希与 mtime 仍 `c280…`（15:09:25）/`7a05…`（13:10:34）；`origin` clean `d64ae14…`；`requirements.md` 仍 `71f94d6b…`；SE 写盘仅为 `docs/reviews/` 下本记录与 `review-log.md` 追加（以及静态 python 检查导致的 `tests/**/__pycache__` 字节码缓存刷新，非源码）。t128 并行改动（instances/audit/store/metrics service/service_contract/README/新 e2e）非 SE 所为，不计入本评审。

---

## 5. 残余观察 / findings

**Findings：无 blocker / high / medium。** 以下为 low/信息性残余观察，非阻断，不要求 t124/t125/t126 本轮返工：

- **R-01（low，非阻断；可选后续加固）——握手快照与 `close_all_clients` 的窄交错窗口**：`accept_tunnel` 在握手开始 `cfg.settings.load_full()` 读取配置快照（`httpx-tunnel/src/server.rs` L1626），而连接只在认证成功返回后由 listener `runtime.add_client(session)`（`httpx-proxy/src/listener.rs` L656）入池；`patch_inner` 是 `update_hot`（写新 `tunnel_cfg`）后 `close_all_clients()`（drain 已入池会话）。因此一个**在 `update_hot` 之前已 load 旧快照、但在 drain 之后才入池**的隧道连接会保留旧 AUTH_OK 快照（旧 TLS insecure/超时/请求体上限），直到它下次断开/重连。对真实 `httpx-client` 窗口仅 CLIENT_HELLO 往返（亚毫秒~毫秒级，正常既有客户端已在池中会被关闭、1s 退避重连取新快照）；对故意延迟发送 CLIENT_HELLO 的原始客户端窗口可达预认证超时（10s）。影响限于该单个新连接、自愈于下次重连；不违反「既有在线客户端被关闭重连」的主语义与已文档化的「新连接握手开始时快照一次」（server.rs L100）。现有单测/QA 用例未覆盖此交错。可选加固（另立单，非本 RC 门禁）：为 `ProxyRuntime` 增加配置代号/generation，在 `add_client` 时若会话快照代号旧则立即 `close()`，或 drain 后复查直至无旧代号会话。**不阻断 pass。**
- **R-02（low/环境信息）——测试环境依赖**：`qa_proxy_hot_reconnect.rs` 的 TCP 黑洞用例（192.0.2.1:81→504）与 QA `test_connect_timeout_against_blackhole...`（10.255.255.1）依赖运行环境对 TEST-NET 地址「静默丢包/超时」而非即时 ICMP 不可达；Windows 对关闭回环端口的拒绝约 2s（Rust e2e 断言 502 且 <6s 已容忍）。本机实测通过（0.53s/2.06s）；换环境执行时若 OS 立即报不可达，Rust e2e 该条按 504 断言可能需按条件项处理。非产品缺陷。
- **R-03（信息）——t124 定稿 `instances/mod.rs` 已不在工作树**：评审期间 t128 已修改该文件（现 106,504B/`1112f325…` 20:48:52，后又变动）与 README（现 41,658B/`fad573b1…` 20:58:15）；本评审对 t124 的结论以 §3 重建的定稿哈希 `01f0a424…` 为准，并经 backend-control2 独立重建 + hunk 对照确认 WIP 仅多出 D03。若后续需要纯 t124 树，按 §3 取回/还原即可。t128（D03/D04/D05）与 t130（F-122-01）交 t129/t131 另评。
- **R-04（信息）——PATCH 触发断连时的在途口径**：4 字段 PATCH 与 token 轮换/stop 共用 `close_all_clients()`，在途普通请求以 `ClientGone→502 BAD_GATEWAY`（category `tunnel.client`，计入 `errors.tunnel.client`）结束、SSE 异常终止并计 aborted；属 t123 裁定与 protocol/architecture/config/test-plan 明文语义（R-81 不重试），非缺陷。QA 在新 RC 复测时应预期此类瞬态（窗口内 503/在途 502/流异常）而非判为回归。

---

## 6. 后续门禁（不代签）

1. **PM**：统一重建 release（含 t124 修复；t128/t130 若并入由 PM 决定并按各自 SE 评审结果为准），冻结新 RC 身份（server/client/web 哈希），不沿用旧 `c280…/7a05…`；更新 QA 复测用 release。
2. **QA（qa-proxy）**：在新 RC 上实跑 t126 更新后的定向用例（TC-E19 三方法、TC-E17 含新类、TC-E20、TC-E09 新类、TC-D07 负向、TC-E18 负向、TC-D14 token 两方法）与全量 129 方法 + 性能基线；关闭 t114 的 3 FAIL；出报告/证据；不修改本轮 SE 复核过的断言以迁就失败。
3. **TSE**：对 t124/t125（含 t126 测试）做独立验证/文档核对与 Java 差分 45 例重跑（新 RC）；评估是否需文档复核签署。
4. **PM 最终签署**：在三签（SE/TSE/PM）齐全且新 RC 的 QA/TSE 证据无未关闭 blocker/high/medium 后完成最终验收；本记录仅 SE 签 1。

---

## 7. 结论

**SE 独立评审结论：`pass`**（t127；QA-PROXY-01 closed、QA-PROXY-02 closed；t125 文档 CR 通过；t126 QA 测试更新静态复核通过；独立 debug 工具链在 t124 定稿冻结快照上全 exit0、344+92+36+32 测试全过；无 blocker/high/medium findings；low 残余观察 R-01/R-02 与信息项 R-03/R-04 已在 §5 记录，不阻断）。SE 不代签 QA 复测、TSE 验证与 PM 最终验收。