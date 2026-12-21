# WP-11 F-122-01 日志结构化字段三通道补齐与断开原因 — SE 独立复审（t131）

> t130（backend-control2 修复 SE t122 finding F-122-01：非 access 日志字段在 stdout/API/JSONL 三通道丢失 + tunnel 断开 reason 未追踪）的 SE 独立复审；供 PM 统一重建新 release/最终候选版本、QA 复测与最终收尾。

| 项目 | 内容 |
|---|---|
| 评审任务 | `t131`（SE 独立复审；attempt 1，评审人 `se2`） |
| 评审对象 | t130（完成 23:01:52；11 文件；含 PM 批准的最小范围扩展：`httpx-tunnel/src/server.rs` + `httpx-tunnel/tests/tunnel_e2e.rs` + `httpx-proxy/src/listener.rs`） |
| 依据 | SE t122 复审记录 `docs/reviews/wp11-qa-defect-repair-se-rereview.md`（F-122-01 medium；F-120-01/02 closed、D02 closed、D01 主体保持）；`docs/requirements.md` R-117 / AC-113.1（startup/ready/shutdown 版本/目录/管理地址可观察）、R-113/R-116 等；既有 F-120-01 规范 stdout 格式（`<UTC ms> LEVEL module: message`，access 行格式保持）；t125 文档 CR 口径（不涉本单） |
| 评审日期 | 2026-12-21（23:01–23:35 +08:00） |
| **结论** | **`pass`（SE 签 1 通过）**：**F-122-01 closed（SE 侧）**；startup/ready/shutdown、tunnel 认证/拒绝/断开（含 reason 追踪）、bans reload、instance success 的安全结构化字段在 **stdout / `/api/logs` / `logs/server.log` 三通道同名同值可观察**，无秘密泄漏；D01/F-120-01/F-120-02/D02 回归保持；范围合规（11 文件：server crate 8 + PM 批准的最小 tunnel/proxy 诊断扩展 3 + README）；独立 debug 工具链除 1 次**既有 t124 测试并发端口复用瞬时失败**（隔离重跑 2× 全过 + 单测 5/5 过；非 t130 改动）外全部 exit0。**无 blocker/high/medium findings**；4 项 low/info 残余观察（§6）非阻断。 |
| 写入范围 | SE 仅写 `docs/reviews/**`：新增本记录、`review-log.md` 仅追加。未改代码/测试/契约/配置/脚本/release/origin；未运行 `build --release`/`smoke`/`verify`。 |
| 不代签 | 不代签 QA 复测、TSE 验证、PM 最终签署/最终验收。通过后 PM 统一重建新 release、冻结新最终候选版本、QA 复测与收尾。 |

---

## 1. 结论摘要（F-122-01 逐项）

| F-122-01 子项 | 实现与三通道证据（摘要） | 结论 |
|---|---|---|
| 机制：非 access 安全结构化字段三通道同源；access/敏感字段边界 | `LogRecord` 新增 13 个可选字段（`version/data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/configured_key/remote_ip/connected_clients/port/record_count/reason`；`None` 不序列化；数字/布尔为 JSON 原始类型）；`LogFieldVisitor` **allowlist** 精确按字段名捕获（password/token/cookie/authorization/body/headers 等不在 allowlist → 丢弃）；字符串经 `redact_sensitive`+控制字符过滤+限长（`sanitize_structured_text`）；`CapturedLogEvent::stdout_field_suffix()` 对非 access 行尾追加 ` key=value`（**access 行返回空串，D01 格式不变**）；stdout 仍由 `RedactingMakeWriter` 整行脱敏。JSONL 层同一 `captured` visitor 构造 `LogRecord`（内存/API 与文件同源）。 | **closed** |
| startup / ready / shutdown | `bootstrap.rs`：启动日志（version=SERVER_VERSION、data_dir/static_dir 实际路径、admin_bind/admin_port 生效值）；TLS 日志 `configured_cert/configured_key` 仅**布尔**；监听日志 `local_addr`（首个实际 local_addr）；`httpx-server 就绪` 与 `httpx-server 已关闭` 均带 version/data_dir/static_dir/admin_bind/admin_port/local_addr（`ShutdownLogContext` 同一来源）。独立实测 e2e：`F122_STARTUP_READY_FIELDS_OK … stdout+api+file=true`；shutdown：`F122_SHUTDOWN_FIELDS_OK stdout+memory+jsonl=true version=0.1.0`。 | **closed** |
| tunnel 认证成功/拒绝/断开（含 reason 追踪）/监听端口/入池 | `tunnel/src/server.rs` `SessionInner.close_reason: Mutex<Option<&'static str>>`；`mark_closed` 首次成功才写入（二次早退不覆盖）；`TunnelSession::close_reason()`；原因均为安全静态文本（`client disconnected`/`heartbeat timeout`/`closed by server`/`instance cancelled`/`protocol error`/`read error`/`write error`/`outbound encode error`/`stream id exhaustion`）。`proxy/listener.rs`：认证前 clone 会话句柄；authenticated（instanceId/clientId/remote_ip/connected_clients）；disconnected 增加 `reason = close_reason_text(probe.close_reason())`（None→`unknown`）；rejected 含 `reason=%reject`；`tunnel listener started` 有 `port`。实测：EOF→`reason=read error`（允许 `client disconnected`/`read error`）；rotate→`closed by server`；错误 token→`tunnel authentication failed`（无 clientId/connected_clients）；心跳超时→tunnel_e2e 断言 `close_reason()==Some("heartbeat timeout")`。 | **closed** |
| bans reload 成功/失败/删除 | 生产端（`auth/login_guard.rs`，本单未改）已有 `record_count`（Loaded/Deleted）与 `reason`（Invalid/读取失败）字段；t130 通过 allowlist/LogRecord 捕获并三通道输出。实测：合法外部改写→`record_count=1`（无 reason）；非法→`reason` 非空（50 字符，无 record_count）；删除→`record_count=0`；`F122_BANS_RELOAD_OK`/`F122_BANS_INVALID_REASON_OK`/`F122_BANS_DELETED_RECORD_COUNT_OK` 均 `stdout+api+file=true`。 | **closed** |
| instance success 保留 instanceId | `instances/mod.rs` `audit()` 成功路径 `tracing::info!(target:"instance", instance_id = %id, "instance event action={} result={}")`（失败路径同加 `instance_id` 字段，消息格式与原 F-120-02 一致）；visitor 捕获 `instance_id` → API/JSONL `instanceId`、stdout 行尾 `instanceId=<uuid>`。实测 create/start/update/stop/delete 五动作：`F122_INSTANCE_SUCCESS_INSTANCE_ID_OK actions=create,start,update,stop,delete stdout+api+file=true`。 | **closed** |
| 无秘密 / 既有语义不回归 | 单测：敏感字段（password/token/cookie/authorization/body/headers）不进 allowlist；`reason="password=SECRET-IN-REASON"` 经脱敏 → `***`；stdout/API/JSONL 均无 `SECRET*`。真实 e2e 扫描默认口令、旧/新/错误 tunnel token、`SECRET` 三通道均无。`logging/store.rs` 仅**追加**可选字段+文档+测试；既有字段/查询/排序/cursor/分页/脱敏/`from/to` 闭区间（t128 D04）未改；`RedactingMakeWriter` 整行脱敏与 access 消息格式（D01/F-120-01）未改；`audit.rs`/`instances::audit` 失败摘要（D02/F-120-02）未改。workspace 实测回归标记全通过（§4.6）。 | **closed** |

**唯一异常**：SE 工具链中 `test -p httpx-tunnel` 单独一次运行（170s，并行高负载下）失败 1 个**既有 t124 测试** `forward::tests::refused_tcp_is_unreachable_and_tls_peer_eof_is_tls_error`（`forward.rs:591`：`Protocol("invalid HTTP version parsed")` 而非 `Unreachable`）——该文件及其测试 t130 未改（`forward.rs` 仍 `5cda0768…`）；隔离重跑 `test -p httpx-tunnel` **2× 全过（38 passed）**、该测试单独 **5/5 过**、workspace 轮该测试已过。判定为并发负载下「临时监听端口释放后被其它进程复用」的测试健壮性瞬时问题（R-03，low，非 t130 回归、不阻断）。

---

## 2. 材料、哈希与变更清单

### 2.1 t130（backend-control2，完成 23:01:52，attempt 1；changedPaths 恰 11 文件）

| 文件 | 大小 | SHA-256（t130 定稿） | t128→t130 变化 | 说明 |
|---|---|---|---|---|
| `crates/httpx-server/src/bootstrap.rs` | 44,004 B | `a49ff1b2512167b50b8120a15be78da3371bdd35ad4391bae8dfcd140433f3a2` | 40,624→44,004（+3,380B） | `ShutdownLogContext` + 启动/TLS/监听/就绪/关闭日志字段；`shutdown_ordered*` 增 `log_context` 参数；run() 构造并传入；测试同步 |
| `crates/httpx-server/src/logging/layer.rs` | 22,001 B | `8132aa1b71476ce354981520f05346b123b181a77af7e8999632345c92b6e0e7` | 15,275→22,001；**+143/−0** | `sanitize_structured_text`、visitor 13 字段 allowlist、`stdout_structured_fields`、`stdout_field_suffix`、`JsonlFileLayer` 填充新字段、parse helpers |
| `crates/httpx-server/src/logging/store.rs` | 42,847 B | `bf1f601a697ef9b62831d94e4ed564d86291966a8e6d73e3d0169a0fb455fde3` | 38,841→42,847；**+103/−1** | `LogRecord` +13 可选字段（serde rename/skip None）、`LogRecord::now` 初始化为 None、文档、+13 行测试辅助（无查询语义改动） |
| `crates/httpx-server/src/logging/subscriber.rs` | 39,957 B | `3b17d49916a0bad3f58b922e566a22b95c49b7b24230ad6d97b4bb48090f5ece` | 23,339→39,957；**+345/−2** | `CanonicalStdoutFormat` 追加 `stdout_field_suffix()`（access 返回空）；新增 341 行三通道字段级单测；`RedactingMakeWriter` 未改 |
| `crates/httpx-server/tests/qa_f122_structured_fields.rs`（新增） | 21,404 B | `528d4123778d4625d9a923d9842153b56c40595955852655c4ba2cfa45409fe8` | 新增 403 行 | 真实 debug e2e（server + 真实 debug client）：三通道字段级对照全部场景 |
| `crates/httpx-server/tests/qa_f122_shutdown_fields.rs`（新增） | 6,333 B | `fca9f3391d92416a2e4a2a85848a598174c514e0a29088c47f389558448ef2d0` | 新增 165 行 | 独立进程集成测试：生产同源全局 subscriber + 真实 `shutdown_ordered(ShutdownLogContext)` → stdout/内存/JSONL 三处「httpx-server 已关闭」字段 |
| `crates/httpx-server/tests/wp11_e2e.rs` | 64,373 B | `123ac923220f1b451710112f052701d29af6e9c0ab7a17fd61502b42e4df2201` | 63,994→64,373（+379B） | 仅 `shutdown_ordered_with_instances` 调用补 `ShutdownLogContext`（L928–950）与 import；既有 F-120/D01 断言未放宽 |
| `crates/httpx-tunnel/src/server.rs` | 92,373 B | `d7e549cd45ce451040397e652823f7e5a0619d1dc86b069a1ab63047bffd5c37` | 89,284→92,373；**+61/−0** | PM 批准最小诊断扩展：`close_reason` 字段/读取/首次写入 + `TunnelSession::close_reason()` + 2 单测；≤9 处既有 `mark_closed("…")` 原因（已在原代码有静态字符串）；不改 wire/行为/指标 |
| `crates/httpx-tunnel/tests/tunnel_e2e.rs` | 105,309 B | `dd20c90b8c2b582dab6d456c87a0c1e99376a50b572a20659f6b3b5b59607f5b` | 105,137→105,309（+172B） | 心跳超时测试新增 `close_reason()==Some("heartbeat timeout")` 断言（+2 行 context） |
| `crates/httpx-proxy/src/listener.rs` | 31,379 B | `ec8131826d71b2beb8675bf8baf553fa6ddc9fab573443693df72d9d5e3ed40d` | 30,022→31,379；**+34/−0** | PM 批准最小诊断扩展：`close_reason_probe=session.clone()`、disconnected 增 `reason=close_reason_text(probe.close_reason())`、`close_reason_text` helper + 1 单测；其余日志/逻辑未改 |
| `README.md` | 42,956 B | `16b6ac66def87fcaaceeb3ee764190e1614b461127c3157480140fc9cf5327ea` | 41,658→42,956（+1,298B） | t130 说明（t128 定稿 `fad573b1…` → t130，docs only） |

> **哈希笔误说明**：t130 完成报告文本与 backend-control2 消息中对 `subscriber.rs` 写的哈希为 67 个十六进制字符（多写了一个字符的笔误）；SE 实算文件 SHA-256 为 64 位 **`3b17d49916a0bad3f58b922e566a22b95c49b7b24230ad6d97b4bb48090f5ece`**（39,957B），backend-control2 已确认「以 `…80f5ece` 为准」。其余 10 文件哈希与报告逐一相符（SE 实算）。

**diff 复核（t128→t130）**：
- **crate 清单对照**：SE 保存的 t128 定稿 manifest（94 文件）与 t130 定稿 manifest（96 文件）按 `(size,SHA-256)` 逐项比较：**新增 2** = `tests/qa_f122_shutdown_fields.rs`、`tests/qa_f122_structured_fields.rs`；**变更 8** = `httpx-proxy/src/listener.rs`、`httpx-server/src/bootstrap.rs`、`logging/layer.rs`、`logging/store.rs`、`logging/subscriber.rs`、`tests/wp11_e2e.rs`、`httpx-tunnel/src/server.rs`、`httpx-tunnel/tests/tunnel_e2e.rs`；**删除 0**；其余 86 个 crate 文件逐字节不变。加根 `README.md` → 恰 11 文件。
- **t128 基线复原对照**（用 t129 时保存的 t128 期 rustdoc 源页还原 5 个源码文件后 `git diff --no-index`）：
  - `listener.rs`：**+34/−0**（3 hunk：clone probe L656–658；disconnected 的 reason L684；helper+单测 L724–753）。无其它改动。
  - `tunnel/server.rs`：**+61/−0**（7 hunk：`close_reason()` 读取 L148–156；`SessionInner` 字段 L416–417；访问器 L445–449；`mark_closed` 首次写入 L476–478；初始化 L1800/L1864；2 个单测 L2179–2218）。**不改 wire/帧/指标/流控/错误分类**；既有 `mark_closed(reason)` 调用点的静态原因文本为原代码已有（`client disconnected` L1566、`read error` L1578、`heartbeat timeout` L1613、`protocol error` L1536/1549、`write error`/`outbound encode error` L1427–1484、`stream id exhaustion` L239、`closed by server` L161、`instance cancelled` L1819）。
  - `logging/store.rs`：**+103/−1**（4 hunk：顶部文档；`LogRecord` +71 行新字段；`LogRecord::now` 新字段 `None`；测试模块 +13 行）。既有字段/查询/游标/`trunc_subsecs(3)` 等未动。
  - `logging/layer.rs`：**+143/−0**（7 hunk：`use redact_sensitive`；`sanitize_structured_text` 等 helper；visitor 新字段；`record_named` 新分支；`stdout_structured_fields`；`stdout_field_suffix`；`JsonlFileLayer` 新字段填充）。原有 access 分支/`sanitize_access_path` 未改。
  - `logging/subscriber.rs`：**+345/−2**（3 hunk：formatter 增加 `structured` 后缀，仅改 `writeln!` 格式串与参数；测试模块追加 341 行新测试）。`RedactingLineWriter/RedactingMakeWriter/build_subscriber` 未改。
- `bootstrap.rs`、`wp11_e2e.rs`、`tunnel_e2e.rs`、`README.md` 无 t128 期逐字节基线（t129 快照已删；bootstrap 的 t128 rustdoc 页被 t130 doc 覆盖），以**清单差异（仅这 4 文件大小变化）+ 报告说明 + 代码阅读（关键日志点/参数串联）+ 测试通过**佐证；未发现越界或非本单语义改动。

### 2.2 未改/对照（评审时核对）

- **其它 crate**：`httpx-client/**`、`httpx-proto/**`、`httpx-metrics/**`（注意 t132 于 23:03:14 起改 `httpx-metrics/tests/service_contract.rs`——**t131 快照 23:03:05 早于 t132**，该文件在快照内仍是 t128 的 `ff2ae42b…`；t132 属 t133 复审）、`httpx-types`、`httpx-tls`、`httpx-testkit` 未由 t130 改动（manifest 对照）。
- **QA 测试/基础设施**：`tests/e2e/auth`（最新 20:10:07 QA_AUTH_COVERAGE.md）、`config`（17:31）、`proxy`（19:11）、`instances`（17:40）、`tests/common`（12-20 22:59）、`tests/fixtures`（12-20 23:46）、`tests/acceptance`（17:24）——未改。
- **契约/文档**：`requirements.md` 270,788B/`71f94d6b…`；`api-contract.md` 52,911B/`4f575a2c…`；`protocol.md` 54,305B/`c8901646…`；`architecture.md` 191,772B/`1cc6d52f…`；`config.md` 45,315B/`7facb26c…`；`test-plan.md` 403,598B/`e4c7b1d7…`——均未改。`docs/` 非 reviews 唯一晚近改动为 QA 的 `docs/reports/qa-auth-report.md`（20:10，非 t130）。
- **根 Cargo / 脚本 / web**：`Cargo.toml` 4,214B/`e9e5cf77…`、`Cargo.lock` 56,651B/`533503b7…`、`scripts/**`（最新 13:02:59）、`web/out` 65 文件（最新 09:25:51）未改。
- **旧 RC**：`target/release/httpx-server.exe` 9,878,528B/15:09:25/`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；`httpx-client.exe` 5,801,984B/13:10:34/`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`——**未覆盖**。
- **origin**：`git status --short` 空，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（clean）。
- **PM 批准的范围扩展**：t130 修改了 server crate 之外的 `httpx-tunnel/src/server.rs`（close_reason 首次原因，纯诊断）、`httpx-tunnel/tests/tunnel_e2e.rs`、`httpx-proxy/src/listener.rs`（disconnected reason + helper + 单测）；captain 事先转达 PM「合同已最小扩展——为记录 tunnel 断开原因，额外允许改这两处源码及对应测试；不改 wire/协议/指标/行为/脱敏/秘密」。SE 对照 diff 确认仅诊断字段/日志/单测，无 wire/指标/行为变更。**合规（按 PM 修订后范围）。**

---

## 3. 范围边界与并行改动隔离

- t130 于 **23:01:52** 完成；SE 于 **23:03:05** 把工作树整体复制到隔离目录 `D:\proxy\_se2_t131_verify\src`，逐一核对 11 个 t130 文件哈希全部匹配后才启动构建；96 个 crate 文件 manifest 存 `%TEMP%\se2-t131\verify-logs\snapshot-manifest.txt`（`ba5acf7f…`）。副本跑完已删，日志在 `%TEMP%\se2-t131\verify-logs\`。
- **t132** 于 23:03:14 修改 `crates/httpx-metrics/tests/service_contract.rs`（→ 24,498B/`bdec7d75…`，仅测试确定性修复，SE t129 的 F-129-01）——快照早于该改动，仍含 t128 的 `ff2ae42b…` 版本；t130 未触碰该文件，t132 属 t133。SE 的 t130 工具链中 workspace/test-metrics 单次运行该 metrics 测试均通过（已知偶发见 t129 报告；t132/t133 另行关闭）。
- t130 之后工作树中上述 11 文件仍为 t130 定稿（SE 结束时核对：除 `service_contract.rs` 被 t132 改、`README.md` 是否被后续任务改动外，其余一致）。

---

## 4. 逐项复核与证据

### 4.1 机制复核（`logging/store.rs` / `logging/layer.rs` / `logging/subscriber.rs`）

- **LogRecord（store.rs L40–190 区间）**：在既有 `ts/level/module/message/instanceId/requestId/clientId` 与 access 字段（`method/path/status/duration_ms/bytes/client_ip/blocked/aborted`）之后追加 13 个 `Option` 字段：`version: Option<String>`（camel 同名）、`data_dir/static_dir/admin_bind/local_addr`（显式 rename 下划线名）、`admin_port: Option<u16>`、`configured_cert/configured_key: Option<bool>`、`remote_ip`、`connected_clients: Option<u64>`、`port: Option<u16>`、`record_count: Option<u64>`、`reason: Option<String>`；全部 `#[serde(default, skip_serializing_if = "Option::is_none")]` → **旧记录/缺省记录不序列化新字段（向后兼容）**、数字/布尔为 JSON 原生类型。`LogRecord::now(...)` 新字段初始化为 `None`。既有字段、序列化名、`trunc_subsecs(3)`（t128 D04）、`redact_sensitive` 兜底、`seq/sort_key/cursor/record_identity` 未改。
- **allowlist（layer.rs L149–276）**：`LogFieldVisitor` 仍为白名单式 `record_named`：仅识别 `message, instance_id|instanceId, request_id|requestId, client_id|clientId, method, path, status, duration_ms|durationMs, bytes, client_ip|clientIp, blocked, aborted` 与新增 `version, data_dir, static_dir, admin_bind, admin_port, local_addr, configured_cert, configured_key, remote_ip|remoteIp, connected_clients|connectedClients, port, record_count|recordCount, reason`；**其余字段名一律 `_ => {}` 丢弃**（password/token/cookie/authorization/body/headers 等不在表内）。字符串处理：
  - `version/data_dir/static_dir/admin_bind/local_addr/remote_ip/reason` → `sanitize_structured_text(raw, limit)` = **`redact_sensitive(raw)` → 过滤控制字符 → 截断**（limits：32/1024/1024/128/128/64/256）；`reason` 含 `password=SECRET-IN-REASON` 被脱敏为 `***`（单测实跑验证）。
  - `admin_port/configured_cert/configured_key/connected_clients/port/record_count` → 仅 `sanitize_short_text`（不脱敏），但只接受可由 `parse_trace_u16/u64/bool` 解析为数字/布尔的文本，非数值被丢弃（不会把任意字符串带入数值字段）。
  - 既有 access 字段处理未改（`sanitize_access_path` 去 query/fragment）。
- **stdout 后缀（layer.rs L243–303；subscriber.rs L36–63）**：`CapturedLogEvent::stdout_field_suffix()` 仅当 `module != "access"` 时按固定顺序（`instanceId, requestId, clientId, version, data_dir, static_dir, admin_bind, admin_port, local_addr, configured_cert, configured_key, remote_ip, connected_clients, port, record_count, reason`）拼接非空字段 ` key=value`；access 返回空串 → **D01 access 行格式逐字不变**（`access: proxy access method=… blocked=…`）；非 access 输出 `"{} {:<5} {}: {}{}"`（timestamp/level/module/message/suffix），仍走 `RedactingMakeWriter::new(stdout)` 整行缓冲脱敏（`RedactingLineWriter` L96–142 未改）。
- **同源三通道**：`JsonlFileLayer::on_event` 与 `CanonicalStdoutFormat` 共用 `capture_log_event(event)`（L306–325）→ 同一 visitor 捕获的字段既追加 stdout 后缀，也写入 `LogRecord`（`LogStore::append` → 内存环形缓冲供 `/api/logs` 查询 + JSONL writer 落盘 `logs/server.log`）。字段名：API/JSONL 为 `instanceId/clientId/requestId`（camel）与 `data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/configured_key/remote_ip/connected_clients/port/record_count/reason`（显式 rename）；stdout 后缀用同名 `key=value`（camel 键同 API）。E2E `assert_three` 由 API 记录构造期望 stdout 行并断言与 JSONL 投影一致。
- **无注入/无换行破坏**：字符串字段过滤控制字符（含 `\r\n`）；`reason` 限 256 字符；`RedactingMakeWriter` 整行脱敏仍在最外层。
- **查询/脱敏/分页不回归**：store.rs 改动仅为字段/文档/测试（diff 见 §2.1）；既有 `/api/logs` 过滤（level/q/instanceId/from/to 闭区间）、排序、limit/cursor 未改；`/api/logs` 响应多出可选字段（保持 `skip_serializing_if=None`）。

### 4.2 startup / ready / shutdown（bootstrap.rs）

- **生产写入点**（bootstrap.rs t130 行号）：
  - L497–503 `tracing::info!(version = SERVER_VERSION, data_dir = %options.data_dir.display(), static_dir = %options.static_dir.display(), admin_bind = %config.effective_admin_bind(), admin_port = config.effective_admin_port(), "httpx-server 启动")`。
  - L508–511 `configured_cert = loaded_tls.cert_file.is_some(), configured_key = loaded_tls.key_file.is_some(), "TLS 材料已就绪"`（**仅布尔**；TLS 加载/自签生成日志不输出 PEM/私钥）。
  - L604 `tracing::info!(%local_addr, "管理入口 HTTPS 监听已绑定")`（`first_local_addr` 为首个 listener 的实际 `local_addr`）。
  - L651–666 构造 `ShutdownLogContext { version: SERVER_VERSION, data_dir: options.data_dir.display().to_string(), static_dir: options.static_dir.display().to_string(), admin_bind: config.effective_admin_bind(), admin_port: config.effective_admin_port(), local_addr: first_local_addr.map_or_else(|| format!("{}:{}", bind, port), |a| a.to_string()) }`。
  - L668–675 `httpx-server 就绪` 直接带 version/data_dir/static_dir/admin_bind/admin_port/local_addr（与 log_context 同值）。
  - L678–695 收到退出信号 → `shutdown_ordered_with_instances(..., log_context)`；其末尾 `log_context.log_closed()`（L315–328）写 `httpx-server 已关闭`（target `httpx_server::bootstrap` → 规范化 module `startup`；同一 6 字段）→ 随后 flush/shutdown 日志 writer（确保关闭行落 stdout 与 server.log）。
  - `ShutdownLogContext` 为 `pub struct`（bootstrap 公共 API 新增参数：`shutdown_ordered` / `_with_background` / `_with_instances` 增加 `log_context`；调用方 run()/bootstrap 测试/wp11_e2e 同步；clippy `too_many_arguments` allow 加 reason 注释）。
- **安全**：仅版本字符串、实际目录路径（配置值，既已在错误/配置日志出现）、生效管理绑定/端口、实际监听地址、TLS 是否配置的布尔值——**无 PEM/私钥/口令/token**。
- **独立证据**：真实 debug e2e（`qa_f122_structured_fields.rs`）启动真实 server 后对 API 记录断言：`start_api.version=="0.1.0"`、`data_dir` 归一化后等于实际 `--data-dir`、`static_dir` 以 `web/out` 结尾、`admin_bind=="127.0.0.1"`、`admin_port==admin_port`、启动行无 `local_addr/configured_cert`；TLS `configured_cert is False and configured_key is False`；监听 `local_addr=="127.0.0.1:<admin_port>"`；就绪含 version/data_dir/admin_bind/admin_port/local_addr；每条 `assert_three` 验 stdout 后缀行与 JSONL 投影。SE 实跑打印 `F122_STARTUP_READY_FIELDS_OK version=0.1.0 data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/key stdout+api+file=true`。
- **关闭**：`qa_f122_shutdown_fields.rs`（独立测试进程，安装生产同源全局 subscriber `init_logging_with_writer`，捕获 stdout；调用真实 `shutdown_ordered` 并传入 `ShutdownLogContext{version,data_dir,static_dir,admin_bind,admin_port,local_addr}`）→ 查询内存投影、stdout 捕获、`logs/server.log` JSONL 三处断言同一「httpx-server 已关闭」含 6 字段（`level=="info"`），且 stdout 无 `httpx_server::bootstrap`/`PRIVATE KEY`。SE 实跑（`--nocapture`）：`F122_SHUTDOWN_FIELDS_OK stdout+memory+jsonl=true version=0.1.0`，`test result: ok. 1 passed; finished in 0.10s`。`run()` 内 `log_context` 的生产构造/传递由代码阅读确认（L651–695），并在 wp11_e2e 的真实关闭路径中 `shutdown_ordered_with_instances` 带该参数通过编译与测试。
- 小瑕疵（R-01，low）：`qa_f122_structured_fields.rs` 头注释称覆盖「优雅关闭（真实 CTRL_BREAK 信号）」，但脚本并未发送 CTRL_BREAK/未断言「已关闭」——关闭覆盖实际来自 `qa_f122_shutdown_fields`（直接调用 `shutdown_ordered`）。不影响产品正确性/验收证据，仅注释措辞。

### 4.3 tunnel 认证/拒绝/断开 reason（tunnel server.rs + proxy listener.rs）

- **原因追踪（tunnel/server.rs）**：`SessionInner.close_reason: Mutex<Option<&'static str>>`（初始 `None`，accept_tunnel L1800 与测试构造 L1864）；`mark_closed(reason)` 先 `closed.swap(true, AcqRel)`，已关闭直接返回（**首次原因保持、不被二次覆盖**），首次才写入 `Some(reason)`（L472–479），随后原逻辑不变（closed watch、cancel、drain 流、metrics `tunnel_closed` 等）。`TunnelSession::close_reason()`（L153–154）返回 `Option<&'static str>`。原因均为**静态枚举文本**（无动态拼接/无令牌/无请求内容）。调用点（均为既有代码路径补写静态原因）：显式 `close()`→`closed by server`；`stream id exhaustion`；writer/encode → `outbound encode error`/`write error`；reader 协议错误→`protocol error`；客户端 EOF→`client disconnected`；读取 IO 错误→`read error`；心跳超时→`heartbeat timeout`；外部取消 watcher→`instance cancelled`。
- **日志（proxy/listener.rs L650–730）**：认证成功后、`add_client` 前 `let close_reason_probe = session.clone()`；`tunnel client authenticated`（instance_id, client_id, remote_ip, connected_clients=runtime.connected_clients()）；等待 `closed` 后 `drop(lease)`，`tunnel client disconnected` 增加 `reason = close_reason_text(close_reason_probe.close_reason())`（`None→"unknown"`，helper L728–730）。`Err(reject)` 分支 `tunnel client rejected` 带 `instance_id, remote_ip, reason = %reject`（warn）。`tunnel listener started`（L530–534）带 instance_id 与 port。`Cancelled` 分支 debug 仅 instance_id/remote_ip（无 reason，保持原语义不 warn 不计错）。
- **`reason=%reject` 安全性**：`TunnelReject` Display 为固定/结构化文本（`tunnel authentication failed`、`pre-authentication timed out…`、`I/O error during pre-authentication: {io}`、`pre-authentication protocol error: {proto}`、`CLIENT_HELLO rejected: {…}`、`tunnel instance unavailable or misconfigured: {…}`）；`ProtoError` Display 只含字段名/长度/version/魔数十六进制/IO 描述，不包含载荷内容或令牌（`httpx-proto/src/error.rs` 核对）；且经 visitor `redact_sensitive`+控制字符过滤+256 截断。无秘密泄漏。
- **独立证据**：
  - tunnel lib 2 新单测（SE 实跑 ok）：`close_reason_keeps_first_mark_closed_reason_and_is_visible_on_session`（None→heartbeat timeout→再次 closed by server 不覆盖，session 可见）；`close_reason_reports_explicit_server_close_and_client_disconnect_reasons`（`close()`→closed by server；`client disconnected` 后 `heartbeat timeout` 不覆盖）。
  - tunnel_e2e 心跳超时测试新增 `assert_eq!(session.close_reason(), Some("heartbeat timeout"), …)`（SE 实跑 22 passed 含）。
  - proxy lib 新单测 `close_reason_text_preserves_known_safe_reasons_and_defaults_to_unknown`（9 种已知静态原因原样、None→unknown）ok。
  - 真实 debug e2e（`qa_f122_structured_fields.rs`，真实 debug client `target/debug/httpx-client.exe`）：`tunnel listener started`（instanceId+port）三通道；`tunnel client authenticated`（instanceId=iid、clientId=f122-ok、remote_ip 回环、connected_clients=1）三通道；`tunnel client added to pool`（instanceId+connected_clients=1）三通道；终止真实客户端 → `tunnel client disconnected` reason∈{client disconnected, read error}（实跑 **read error**）、connected_clients=0、instanceId/clientId/remote_ip 三通道；PATCH 轮换 token（`close_all_clients`）→ 旧客户端 disconnected reason=**closed by server**、connected_clients=0；错误 token 客户端 → `tunnel client rejected` reason=**tunnel authentication failed**、instanceId/remote_ip、**无 clientId/connected_clients**，三通道。SE 实跑打印：`F122_TUNNEL_AUTH_EOF_REASON_OK reason=read error fields=instanceId/clientId/remote_ip/connected_clients stdout+api+file=true`、`F122_TUNNEL_ROTATE_REASON_OK reason=closed by server stdout+api+file=true`、`F122_TUNNEL_REJECT_REASON_OK reason=tunnel authentication failed stdout+api+file=true`；`F122_REALTIME_FIELDS_OK`。
- **无行为回归**：tunnel server 改动仅新增 `close_reason` 存储/读取与每处既有 `mark_closed` 的静态原因（`mark_closed` 签名不变，原调用点未改语义）；listener 仅加日志字段/克隆句柄/helper/单测；wire 帧/协议/指标/错误映射/心跳/流控均未动；既有 tunnel_e2e 22、proxy_e2e 22 全过。

### 4.4 bans reload 与 instance success

- **bans**（`auth/login_guard.rs` 未改；捕获端新增）：生产日志原已带 `record_count`（`tracing::info!(record_count, "bans.json 外部修改已热加载生效")` L511、Deleted L507）与 `%reason`（非法 L519 / 读取失败 L523）；t130 捕获后 API/JSONL 得 `record_count:u64`/`reason:String`，stdout 后缀 `record_count=N`/`reason=…`。实测 e2e：合法外部写入合法 bans.json → `F122_BANS_RELOAD_OK record_count=1 stdout+api+file=true`（无 reason）；写非法 `{not-json` → `F122_BANS_INVALID_REASON_OK reason_length=50 stdout+api+file=true`（reason 非空、无 record_count；为 serde 位置文本，经脱敏+限长）；删除 → `F122_BANS_DELETED_RECORD_COUNT_OK record_count=0 stdout+api+file=true`。审计（`instance`/`config` 等）未改。
- **instance success**：`audit()` 成功分支（instances/mod.rs L744–750）`tracing::info!(target:"instance", instance_id = %id, "instance event action={} result={}", …)`；失败分支仍原消息+原静态 reason（L732–742），只多传 `instance_id` 字段（→ stdout 后缀 `instanceId=<uuid>`、API/JSONL `instanceId`）。独立 e2e：create/start/update/stop/delete 五动作 `instance event action=instance.<a> result=success` 记录均 `instanceId==iid`，三通道，stdout 期望行 `' instance: instance event action=instance.<a> result=success instanceId=<iid>'` 实含；`F122_INSTANCE_SUCCESS_INSTANCE_ID_OK actions=create,start,update,stop,delete stdout+api+file=true`。既有失败日志三通道断言仍通过（`F120_INSTANCE_FAIL_LOGS_OK create=VALIDATION_FAILED update=VALIDATION_FAILED delete=INSTANCE_RUNNING start=PORT_IN_USE stdout_file_api=True`，见 §4.6）。
- **日志行尾追加不改旧消息**：module/message 与 t121 定稿一致（单测断言 stdout 含每条 API 的 `" {module}: {message}"`）；既有文本匹配不受影响。

### 4.5 新增测试复核（是否字段级、非自证、非放宽）

- `logging/subscriber.rs` 新单测 `stdout_api_jsonl_share_safe_structured_fields_for_startup_tunnel_bans_and_instance`（L615–955，341 行）：用 `build_subscriber(Info, store, CaptureBuffer)` 对真实 tracing 事件（startup 启动/TLS/监听/就绪/已关闭、tunnel listener started/authenticated/disconnected(reason)/rejected、bans 成功/失败、instance success、敏感探针、`reason="password=SECRET-IN-REASON"`）分别断言：① 内存投影（`LogRecord` 各字段类型/值，如 `admin_port==Some(19443)`、`configured_cert==Some(false)`、`record_count==Some(3)`、`reason` 期望值/`***`）；② stdout 精确行（含字段后缀完整串，如 `" startup: httpx-server 已关闭 version=0.1.0 data_dir=C:\\data\\f122 static_dir=C:\\static\\f122 admin_bind=127.0.0.1 admin_port=19443 local_addr=127.0.0.1:19443"`、`" tunnel: tunnel client disconnected instanceId=… clientId=client-a remote_ip=127.0.0.1 connected_clients=0 reason=heartbeat timeout"` 等 12 条）；③ JSONL `server.log` 每行 JSON 字段名/类型（`instanceId`、`remote_ip`、`connected_clients`、`record_count`、`reason`、数字/布尔原生类型）；④ 负向：stdout 无 legacy target、无 7 个 SECRET* 值、API/JSONL 无 `SECRET`、敏感字段未捕获。**字段级、三通道、非仅 message 子串**。
- `httpx-server/tests/qa_f122_shutdown_fields.rs`（165 行）：真实 `shutdown_ordered`（生产同源全局 subscriber）→ 三通道「已关闭」6 字段 + 无 legacy target/PRIVATE KEY；SE 实跑 `F122_SHUTDOWN_FIELDS_OK`（见 §4.2）。
- `httpx-server/tests/qa_f122_structured_fields.rs`（403 行）：真实 debug server（stdout 重定向到 `server.stdout.log`）+ 真实 debug client。`assert_three(rec,file_pred,label)` 由 API 记录按 `STDOUT_KEYS` 顺序构造期望 stdout 后缀行并 `assert line in text`，再用 `file_find` 取 JSONL 行并断言 `projection(frow)==projection(rec)`（18 个键：module/message/level/instanceId/clientId/remote_ip/connected_clients/port/record_count/reason/version/data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/configured_key）。场景覆盖见 §4.2–4.4；末尾三通道秘密扫描（`Liang12123`、旧/新/错误 token、`SECRET`）。SE 实跑全过（3.97s）。
- `httpx-tunnel/tests/tunnel_e2e.rs`：仅心跳测试新增 `close_reason()==Some("heartbeat timeout")`；`tunnel/server.rs` 2 新单测；`proxy/listener.rs` helper 单测较薄（只验证映射函数），但真实断开 reason 由 e2e 端到端覆盖（read error / closed by server）。`wp11_e2e.rs` 仅调用适配（+379B），既有 F-120/D01 断言未放宽（实跑通过）。
- **无删除/skip/ignore/弱化**：diff 中无删除既有断言（store.rs 仅 1 行文档替换；subscriber.rs 仅 formatter 两行调整；其余 +）；测试计数 349→355（+6：server lib +1、qa_f122_shutdown +1、qa_f122_structured +1、tunnel lib +2、proxy lib +1）；workspace 38 result 行全 0 failed/0 ignored。

### 4.6 独立验证（SE 在 23:03:05 冻结的 t130 定稿快照上复跑；仅 debug、offline）

**方法**：`D:\proxy\_se2_t131_verify\src`（工作树冻结副本，11 个 t130 文件哈希逐一匹配；96 文件 manifest `ba5acf7f…`）；`D:\proxy\new\scripts\cargo.ps1`（固定工具链）+ `--offline`；副本自有 `target` 冷构建（与 `new/target` 隔离；期间 t132 等并发构建会争用 CPU）；先 `build -p httpx-client`（debug，供 e2e 的 `target/debug/httpx-client.exe`）再按序复跑。跑完删副本，日志 `%TEMP%\se2-t131\verify-logs\`。

| 步骤 | 命令（workdir=快照根） | exit | 耗时 | 结果 |
|---|---|---|---|---|
| 构建 debug 客户端 | `cargo build -p httpx-client --offline` | 0 | 220.2s | 生成 debug client |
| 工作区全测 | `cargo test --workspace --offline` | 0 | 402.8s | **38 result 行，355 passed / 0 failed / 0 ignored**（t128 基线 349 + 6）；含 t130 全部新测试与 F122 标记、既有回归标记 |
| server | `cargo test -p httpx-server --offline` | 0 | 287.2s | **99 passed**：lib **90** + main 0 + cli_contract 2 + qa_auth_d03_d04_d05 1（9.88s）+ **qa_f122_shutdown_fields 1**（0.09s）+ **qa_f122_structured_fields 1**（3.97s）+ qa_proxy_hot_reconnect 1（26.69s）+ wp11_e2e 3（23.49s）+ doc 0 |
| tunnel（首次） | `cargo test -p httpx-tunnel --offline` | **101** | 170.0s | lib **14 passed / 1 failed**：既有 t124 测试 `forward::tests::refused_tcp_is_unreachable_and_tls_peer_eof_is_tls_error` 在 `forward.rs:591` 报 `got Protocol("invalid HTTP version parsed")`（见 §4.7；该文件/测试 t130 未改；同为 workspace 轮已通过）；e2e 22 未及运行（lib 失败即停） |
| tunnel（隔离重跑 1） | 同上 | 0 | 26.3s | **38 passed**（15 lib + 22 tunnel_e2e + 1 doc） |
| tunnel（隔离重跑 2） | 同上 | 0 | 7.5s | **38 passed**（15 + 22 + 1） |
| 失败测试单跑 ×5 | `cargo test -p httpx-tunnel --offline --lib refused_tcp_is_unreachable` | 5×0 | 每次 ~1.5s | **5/5 passed**（`tunnel-single-1..5.log`） |
| proxy | `cargo test -p httpx-proxy --offline` | 0 | 91.2s | **33 passed**：lib 11（+1 close_reason_text）+ proxy_e2e 22 + doc 0 |
| metrics | `cargo test -p httpx-metrics --offline` | 0 | 63.1s | **52 passed**（7+10+20+service_contract 4+store_contract 11+0；快照内为 t132 前的 service_contract，单次通过） |
| check | `cargo check --workspace --all-targets --offline` | 0 | 128.0s | 0 warning / 0 error |
| fmt | `cargo fmt --all -- --check` | 0 | 3.6s | 无输出 |
| clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 0 | 21.3s | 0 warning / 0 error |
| doc | `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --offline` | 0 | 67.8s | 0 warning / 0 error |
| 关闭字段定向 | `cargo test -p httpx-server --offline --test qa_f122_shutdown_fields -- --nocapture` | 0 | ~1s | `F122_SHUTDOWN_FIELDS_OK stdout+memory+jsonl=true version=0.1.0`，`1 passed; finished in 0.10s` |

- **关键新测试实跑结果**（workspace 轮，SE 快照）：`listener::tests::close_reason_text_preserves_known_safe_reasons_and_defaults_to_unknown ... ok`；`logging::subscriber::tests::stdout_api_jsonl_share_safe_structured_fields_for_startup_tunnel_bans_and_instance ... ok`；`shutdown_closed_log_carries_version_data_dir_admin_address_in_stdout_memory_and_jsonl ... ok`；`real_debug_f122_structured_fields_stdout_api_file_and_disconnect_reason ... ok`；`server::tests::close_reason_keeps_first_mark_closed_reason_and_is_visible_on_session ... ok`；`server::tests::close_reason_reports_explicit_server_close_and_client_disconnect_reasons ... ok`；tunnel lib 15（+2）与 tunnel_e2e 22（含心跳 close_reason）在 workspace 轮与两次隔离重跑均通过。
- **真实 e2e 打印（SE 实跑，workspace 轮）**：`F122_STARTUP_READY_FIELDS_OK version=0.1.0 data_dir/static_dir/admin_bind/admin_port/local_addr/configured_cert/key stdout+api+file=true`；`F122_TUNNEL_AUTH_EOF_REASON_OK reason=read error fields=instanceId/clientId/remote_ip/connected_clients stdout+api+file=true`；`F122_TUNNEL_ROTATE_REASON_OK reason=closed by server stdout+api+file=true`；`F122_TUNNEL_REJECT_REASON_OK reason=tunnel authentication failed stdout+api+file=true`；`F122_BANS_RELOAD_OK record_count=1 stdout+api+file=true`；`F122_BANS_INVALID_REASON_OK reason_length=50 stdout+api+file=true`；`F122_BANS_DELETED_RECORD_COUNT_OK record_count=0 stdout+api+file=true`；`F122_INSTANCE_SUCCESS_INSTANCE_ID_OK actions=create,start,update,stop,delete stdout+api+file=true`；`F122_REALTIME_FIELDS_OK`；`test real_debug_f122_structured_fields_stdout_api_file_and_disconnect_reason ... ok`。
- **既有回归标记（SE 实跑 workspace 轮全见）**：`F120_ACCESS_OK stdout_modules=[access,proxy,startup,auth,instance] access_api=2 access_file=2 blocked_stdout=true query_stripped=true`（D01 + F-120-01 access/白名单/query 剥离）；`D01_STDOUT_OK modules_fixed=True auth_success_failure_debug=True config_instance=True`（D01 认证/模块）；`F120_INSTANCE_FAIL_LOGS_OK create=VALIDATION_FAILED update=VALIDATION_FAILED delete=INSTANCE_RUNNING start=PORT_IN_USE stdout_file_api=True`（F-120-02 失败日志三通道仍过）；`QA_AUTH_D03_D04_D05_OK`（t128 三项仍过）；`QA_PROXY_HOT_REALTIME_OK …`（t124 热重连仍过）；D02（PATCH token 产生 changed+rotate 审计且不泄露）在 wp11_e2e/D14 测试中通过，`audit.rs` 未改。
- **生产段扫描（SE 独立，`#[cfg(test)]` 之前）**：bootstrap.rs 1..721、logging/layer.rs 1..423、logging/store.rs 1..604、logging/subscriber.rs 1..222、tunnel/server.rs 1..1841、proxy/listener.rs 1..731——`.unwrap(` / `.expect(` / `panic!` / `todo!` / `unimplemented!` / `unsafe` / `TODO` / `FIXME` 命中均 **0**。
- **证据日志哈希**（`%TEMP%\se2-t131\verify-logs\`）：`summary.txt` 1,003B `ac10a9f4…`；`test-workspace.log` 90,046B `b61f964e…`；`test-server.log` 32,928B `df6a09f9…`；`test-tunnel.log`（失败那次）6,220B `7d36adbd…`；`tunnel-rerun-1.log` 8,450B `372adc1e…`；`tunnel-rerun-2.log` 8,450B `374ce719…`；`tunnel-single-1..5.log`（各 1,516B；`21f06e86…`/`b868cf60…`/`39ea8c1b…`/`767e2bf0…`/`8b64574f…`）；`f122-shutdown-nocapture.log` 1,714B `d7959b2b…`；`test-proxy.log` 8,532B `dca00b58…`；`test-metrics.log` 12,740B `7d4ba88e…`；`check-workspace-all-targets.log` 12,736B `0102d49c…`；`fmt-check.log` 0B `e3b0c442…`；`clippy-workspace-all-targets.log` 2,800B `79dfa8c5…`；`doc-workspace-no-deps.log` 4,230B `64120f28…`；`build-client-debug.log` 10,612B `fb94cdd8…`；`snapshot-manifest.txt` 10,838B `ba5acf7f…`。
- **未触碰核对**：`new/target/release` 仍 `c280…`/`7a05…`；`origin` clean `d64ae14…`；QA tests/common/fixtures/acceptance、契约、Cargo、scripts、web/out 未改；SE 写盘仅 `docs/reviews/`；`httpx-metrics/tests/service_contract.rs` 的 `bdec7d75…`（t132，23:03:14）在 SE 快照之后，不属 t130。

### 4.7 工具链中的一次瞬时失败（R-03，low；非 t130 回归）

- **现象**：`test -p httpx-tunnel --offline` 单独一轮（开始于 workspace 之后，进程运行 170.0s，期间其它 agent 的 cargo 构建/测试并发争用）中，lib 测试 `forward::tests::refused_tcp_is_unreachable_and_tls_peer_eof_is_tls_error` 失败：`panicked at crates\httpx-tunnel\src\forward.rs:591:9: refused TCP must stay Unreachable, got Protocol("invalid HTTP version parsed")`；该 lib target `14 passed; 1 failed`，因此未进入 tunnel_e2e/doc。
- **定位**：该测试（t124 引入、t127 已评）先 `TcpListener::bind("127.0.0.1:0")` 取端口后 `drop(listener)`，再对"已关闭端口"发起连接并期望 OS 拒绝（`Unreachable`）。失败时连接**成功建立**并收到非 HTTP 字节（hyper 报 `invalid HTTP version parsed`）→ 即端口被**其它进程/测试**在 drop 与 connect 之间复用（Windows 临时端口随机分配；大量并行 cargo test/构建时可能撞上）。t130 未改 `forward.rs` 及其测试（manifest：`forward.rs` 与 t128 定稿 `5cda0768…` 逐字节一致），亦未改该行为；同一二进制在 workspace 轮 lib 15 passed（含此测试），隔离重跑 `test -p httpx-tunnel` **2 次均 38 passed**、单测 `refused_tcp_is_unreachable` **5/5 passed**（且后两次重跑耗时 26.3s/7.5s，无并发争用）。**非 t130 回归/非产品缺陷**。
- **建议（非阻断）**：PM/QA/TSE 运行 Rust 套件时避免与其它 agent 的 cargo test/build 并发；该 t124 测试的「drop 后重连期望拒绝」在并发下固有端口复用窗口，可另立小单改为临时绑定后立即连接并接受 Unreachable 之外的明确断言或使用保留端口策略（本轮不要求、不影响 t130 结论）。

---

## 5. 回归状态（D01 / F-120-01 / F-120-02 / D02 / t124 / t128）

- **D01（access 模块/字段/认证/debug）**：`RedactingMakeWriter`、`capture_log_event`、`canonical_log_module`、access 分支均未改；`stdout_field_suffix()` 对 access 返回空 → stdout 访问行格式不变；layer/subscriber 既有测试 + wp11_e2e `F120_ACCESS_OK`/`D01_STDOUT_OK` 实跑通过；无新增敏感字段进入 access 捕获。**保持 closed**。
- **F-120-01（stdout canonical module/格式）**：`CanonicalStdoutFormat` 仍 `timestamp LEVEL module: message`，新增仅非 access 的 ` key=value` 后缀（§4.1；与 API/JSONL 同名同值，单测/e2e 断言）；无 `httpx_server::bootstrap`/legacy target 泄漏。**保持 closed**。
- **F-120-02（实例失败日志 errorCode/reason/三通道）**：`instance_failure_reason`/`log_instance_failure`/`audit()` 失败摘要逻辑未改（instances/mod.rs 本单未改，仍 `1112f325…`）；失败事件 stdout 消息逐字不变、现多 `instanceId=<uuid>` 后缀与 API/JSONL `instanceId`；`F120_INSTANCE_FAIL_LOGS_OK create=VALIDATION_FAILED update=VALIDATION_FAILED delete=INSTANCE_RUNNING start=PORT_IN_USE stdout_file_api=True` 实跑通过；D03 审计 reason 仍过（`QA_AUTH_D03_D04_D05_OK`）。**保持 closed**。
- **D02（token 变更 changed+rotate 审计，t124/127 已 closed）**：`audit.rs` 未改（manifest 未列）；token PATCH 的 `instance.update`（changedFields 含 tunnelToken、值仅 "changed"）+ `instance.token.rotate {rotated:true}` 路径未动；相关测试（wp11_e2e/D14）通过；`F122_TUNNEL_ROTATE_REASON_OK` 走同一 close_all_clients 且审计不受影响。**保持 closed**。
- **t124（QA-PROXY-01/02，t127 closed）**：`forward.rs` 未改（`5cda0768…`）；QA_PROXY_HOT_REALTIME_OK 实跑通过；tunnel_e2e 22 通过；仅见 §4.7 的测试并发端口瞬时问题（非回归）。
- **t128（D03/D04/D05，t129 产品侧 closed；F-129-01 测试确定性由 t132/t133 处理）**：store.rs 的 D04 `trunc_subsecs(3)` 与闭区间查询保留；e2e `QA_AUTH_D03_D04_D05_OK` 通过；metrics 测试见 §4.7 说明（t132 改后另行复核）。

---

## 6. 残余观察 / findings

**Findings：无 blocker / high / medium。** 以下 low/info 非阻断，不要求 t130 本轮返工：

- **R-01（low，注释准确性）**：`crates/httpx-server/tests/qa_f122_structured_fields.rs` 头注释（L4）称覆盖「优雅关闭（真实 CTRL_BREAK 信号）」，但脚本未发送 CTRL_BREAK/未断言 `httpx-server 已关闭`（`signal` 仅 import；`CREATE_NEW_PROCESS_GROUP` 仅设置）。真实关闭三通道覆盖来自 `qa_f122_shutdown_fields.rs`（调用真实 `shutdown_ordered` 并显式传 `ShutdownLogContext`）；`run()` 中 `log_context` 的生产构造/传出由代码审阅确认（bootstrap.rs L651–695）且 wp11_e2e 的真实关闭调用带该参数。建议后续二选一：修正该注释，或在 e2e 末尾用 `CTRL_BREAK_EVENT` 触发优雅关闭并断言关闭行（非本单门禁）。
- **R-02（info）**：stdout 后缀 ` key=value` 对含空格的值（多词 `reason`、含空格的目录路径）未加引号，仅人类可读、非机器解析格式；结构化消费请使用 `/api/logs` 或 JSONL（类型精确）。控制字符已过滤（不会拆行/注入），`RedactingMakeWriter` 仍兜底整行脱敏。
- **R-03（low，环境/既有测试）**：§4.7 的 t124 `refused_tcp_is_unreachable…` 在并发高负载下瞬时失败（端口复用窗口）；隔离重跑全过。非 t130 回归；建议 PM/QA/TSE 避免并发跑 Rust 套件，并可另立小单加固该测试。
- **R-04（info，记录准确性）**：t130 完成输出与消息里 `subscriber.rs` 哈希为 67 位笔误，实际为 `3b17d499…80f5ece`（39,957B）；其余哈希一致。另 `t130` 的 `changedPaths` 为 11 文件（超出最初「仅 server crate」的字面范围），其中 tunnel/proxy 3 文件为 PM 事先批准的最小诊断扩展（close_reason + listener reason + 对应测试），diff 核对仅诊断用途、无行为/协议/指标变更。SE 按 PM 修订后的合同判定合规。
- **R-05（info）**：t132（`httpx-metrics/tests/service_contract.rs` → `bdec7d75…`，23:03:14）发生在 SE 快照（23:03:05）之后；SE 的 t130 验证中该 metrics 测试为 t128 旧版并单次通过（已知偶发 F-129-01，属 t133 复审范围），不影响 t130 结论。

---

## 7. 后续门禁（不代签）

1. **PM**：将 t130/t131（pass）与其它门禁结果（t122 F-122-01 复闭、t127、t129 产品侧 closed；t132/t133 待审）合并安排新 release 重建、冻结新最终候选版本（不复用旧 `c280…/7a05…`）。
2. **QA（qa-auth / qa-proxy）**：在新 RC 上复测 QA-AUTH 非 UI/UI 套件（D01–D05 及日志/审计断言）与 QA-PROXY 套件；若 QA 断言依赖 stdout 旧行文本，注意非 access 行尾新增安全 ` key=value`（子串匹配不受影响；整行精确匹配需更新）。
3. **TSE**：独立验证/Java 差分 45 例重跑（新候选版本）。
4. **PM 最终签署**：三签齐全且无未关闭 blocker/high/medium 后完成最终验收；本记录仅 SE 签 1。

---

## 8. 结论

**SE 独立复审结论（t131）：`pass`（SE 签 1 通过）——F-122-01 closed（SE 侧）。** 非 access 安全结构化字段在 stdout/API/JSONL 三通道同源可见（startup/TLS/监听/就绪/关闭；tunnel listener/authenticated/disconnected(reason)/rejected；bans reload 成功/失败/删除；instance success instanceId），断开原因经 `close_reason` 首次原因真实追踪（read error / closed by server / heartbeat timeout / client disconnected / instance cancelled 等静态枚举），allowlist 未扩抓敏感字段、整行脱敏保留；D01/F-120-01/F-120-02/D02 及 t124/t128 回归通过；范围合规（11 文件，含 PM 批准的最小诊断扩展）。独立 debug 工具链 workspace 355、server 99、proxy 33、metrics 52、tunnel 38（隔离重跑 2×；首次一次既有 t124 测试并发端口瞬时失败已定位并复测 5/5 过）、check/fmt/clippy/doc 全 exit0。无 blocker/high/medium findings。SE 不代签 QA 复测、TSE 验证与 PM 最终验收。