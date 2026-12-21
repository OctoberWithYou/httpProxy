# SE t123 技术裁定内部文档 CR 执行记录（t125，TSE）— 热字段断连重连语义 + TCP/TLS 阶段 502/504 边界

| 项目 | 内容 |
|---|---|
| CR 任务 | `t125`（TSE 执行 SE t123 技术裁定的非破坏性内部文档 CR；纯文档，不改代码/测试/需求/origin） |
| 依据 | `docs/reviews/qa-proxy-defect-se-ruling.md`（SE t123，39,994B / SHA-256 `5539ba8d92d9dcb0c1c767c0b339f60522dbd2c7a31c4b122bf3b960e1ce8488`）；用户需求 `docs/requirements.md` v1.1（R-42/R-82/R-84 原文不改） |
| 日期 / 作者 | 2026-12-21 / TSE（t125） |
| 状态 | **文档 CR 已执行（docs-only）；待 PM/SE 复核；不代签修复验证/最终门禁**。TSE 未修改代码/测试脚本/配置/requirements/wbs/origin，未运行 build/tests，未触碰 `target/release` 或旧 RC。 |
| 修改文件 | `docs/protocol.md`、`docs/architecture.md`、`docs/config.md`、`docs/test-plan.md`；新增本 CR 记录；`docs/reviews/review-log.md` 仅追加 t125 记录。 |

## 1. 结论摘要

- 依 SE t123 裁定，将 **HPX3 v3 `SERVER_AUTH_OK` 保持连接级快照** 与 **4 个请求级 AUTH_OK 热字段变更由服务端主动断连、客户端既有自动重连取得新 AUTH_OK** 的语义写入 protocol/architecture/config/test-plan；wire 格式、字段、版本 v3 **不变**。
- 澄清目标错误**按发生阶段分类**：TCP 建连超时→`TARGET_CONNECT_TIMEOUT`(2)/ConnectTimeout→**504**；TCP 已建立后 TLS 握手超时/失败/证书失败→`TARGET_TLS_ERROR`(4)/Tls→**502**；TCP 拒连/DNS/不可达（非超时）→`TARGET_UNREACHABLE`(1)→**502**；响应头等待超时→`TARGET_RESPONSE_TIMEOUT`(3)→**504**；`hyper` HTTP/1 客户端握手超时/错误→Protocol/Internal（5/8）→**502**；总预算仍为 TCP+TLS 共享 `targetConnectTimeoutMs` 同一 deadline（不新增配置项/不改默认值）。**不将 AC-84.3 的 502 改为 504、不降低 AC-84.1/AC-84.3。**
- **无需用户 CR**：属内部规范澄清，requirements R-42/R-82/R-84/AC-84.1–84.3 原文与语义不变；无协议帧/版本变更；无新增/放宽允许差异；不触碰 R-161/Java 差分矩阵。
- requirements 哈希保持 `71f94d6bc6e03e0dff10deb4a3c698a6fd04869fb99f842de1ac3cdd4f14c8cf`（270,788B）；SE 裁定文件哈希保持 `5539ba8d…`；origin HEAD `d64ae14ab4fcba4422797012d37c149a50881614` clean。

## 2. QA-PROXY-01 热字段断连重连语义（4 字段精确集合）

| 字段 | 分类 | 单独 PATCH 实际变化时语义 |
|---|---|---|
| `targetTlsInsecure` | 请求级 AUTH_OK 缓存字段 | 服务端写入新运行时配置后关闭该实例既有隧道；既有客户端进程不退出，用原 token 重连取新 AUTH_OK；新请求按新 TLS 校验行为处理（≤2s，容差 2.2s） |
| `targetConnectTimeoutMs` | 请求级 AUTH_OK 缓存字段 | 同上；重连后新 AUTH_OK 携带新预算（TCP+TLS 共享 deadline） |
| `targetResponseHeaderTimeoutMs` | 请求级 AUTH_OK 缓存字段 | 同上；重连后新请求响应头等待使用新超时（E20 须等重连+耗时窗口，见 §4） |
| `maxRequestBodyBytes` | 请求级 AUTH_OK 缓存字段 | 同上；重连后客户端 codec/服务端会话的请求体上限均取新值（调大/调小均生效） |
| `compressionLevel` | **连接级**（不在触发集合） | **单独变化不得强制断连**；仅新建/重连后的连接采用新值；K-07 对在途 SSE/大响应保护不变 |
| `heartbeatIntervalSeconds` | **连接级**（不在触发集合） | **单独变化不得强制断连**；既有连接保持建连值，仅新连接采用新值 |
| `ipWhitelist` / `maxConcurrentRequests` / `name` | 请求级但非 AUTH_OK 缓存（proxy 侧每请求读取） | 不触发断连，现有热生效保持 |
| `tunnelToken` | 既有机制 | 修改/轮换仍按既有“旧令牌立即失效并断开旧隧道”语义，不属本 CR 新增；重连需新 token |
| 结构性字段 `proxyPort/tunnelPort/targetScheme/targetHost/targetPort` | 仅 stopped 可改 | running PATCH 409 `INSTANCE_RUNNING`；无热变更路径 |

统一语义（写入四处文档）：仅当实例 running 且 **实际值发生变化**（no-op PATCH 不触发）时，服务端先 `update_hot(&new_config, true)` 写入新快照，再对 `changed_fields ∩ {targetTlsInsecure, targetConnectTimeoutMs, targetResponseHeaderTimeoutMs, maxRequestBodyBytes}` 非空（或既有 `tunnelToken` 变化）调用 `runtime.close_all_clients()`。实例不重启（`state=running`、`since`、`desiredState`、`tunnelToken` 不变；不产生 `instance.token.rotate` 审计；`instance.update` changedFields=实际变化字段）；重连窗口 `connectedClients` 可短暂为 0、新代理请求可能 `503 NO_CLIENT_CONNECTED`、旧连接在途请求随断连终止（未发头→502 ClientGone；已发头/SSE→异常终止/丢弃），**不自动重试/不重发到其它客户端（R-81）**；客户端进程不退出，按既有退避（已认证断开后首等 1s）用原 token 重连，约 1.0–1.3s 恢复（需求 ≤2s、测试容差 2.2s），同客户端进程后的新请求成功。若同一 PATCH 同时改多个字段/含 token，正常关闭后由新连接取得全部新值。

## 3. QA-PROXY-02 目标错误阶段边界（与 t123 裁定逐条一致）

| 情形 | 阶段/判据 | 隧道 ABORT / errorKind | 下游 HTTP / code | 时限/备注 |
|---|---|---|---|---|
| 端口无监听、TCP RST/拒绝、DNS 解析失败、网络不可达（connect 非超时错误） | TCP 建立阶段失败（非超时） | `TARGET_UNREACHABLE`(1) / Unreachable | **502 BAD_GATEWAY** | 立即/系统错误 |
| 目标 TCP 建连未在 `targetConnectTimeoutMs` 内完成（TCP 尚未 established；黑洞/SYN 无响应/DNS 超时） | TCP 建立阶段超时 | `TARGET_CONNECT_TIMEOUT`(2) / ConnectTimeout | **504 GATEWAY_TIMEOUT** | 约 `targetConnectTimeoutMs` 终止；条件项依赖环境；不要求明文端口返回此码 |
| `targetScheme=https`，TCP 已 established（accept 成功）后 TLS 握手超时（含目标为明文 HTTP 端口/仅 accept 不回 ServerHello/挂起 TCP） | TLS 握手阶段超时 | `TARGET_TLS_ERROR`(4) / Tls | **502 BAD_GATEWAY** | 共享 `targetConnectTimeoutMs` deadline：默认 10000ms 约 10s 返回 502；配置 1000ms 约 1.0–1.2s（测试上限 4s）；`targetPlainRequestsSeen=0`、实例 running/客户端仍运行；不得归 504 |
| 证书链/主机名校验失败（`targetTlsInsecure=false` 自签等）、TLS alert/握手 EOF/IO/协议错误（`connector.connect` 返回 Err） | TLS 握手/校验阶段错误 | `TARGET_TLS_ERROR`(4) / Tls | **502 BAD_GATEWAY** | 既有行为保留；IO/alert 不得降为 504 |
| 请求已发出、等待响应头超过 `targetResponseHeaderTimeoutMs` | 响应头阶段 | `TARGET_RESPONSE_TIMEOUT`(3) / ResponseTimeout | **504 GATEWAY_TIMEOUT** | 独立超时，从请求发送起算；约 0.3–2s（300ms 配置）；SSE 头后不设总超时 |
| TCP/TLS 之后的 `hyper::client::conn::http1::handshake` 超时/错误 | HTTP/1 客户端连接驱动阶段 | Protocol/Internal（`TARGET_PROTOCOL_ERROR`(5) 或 `INTERNAL`(8)） | **502 BAD_GATEWAY** | 不归 TCP connect timeout；仅 `/hang-headers` 等响应头阶段用 `targetResponseHeaderTimeoutMs`→504 |
| HTTPS 目标握手成功并正常响应 | — | — | 透传目标状态/头/体（200 等） | 正常路径 |

- 总预算：`connect_deadline = now + targetConnectTimeoutMs` 同时用于 TCP connect 与 TLS handshake（TCP 用预算，TLS 用同一 deadline 剩余），**不新增配置项、默认值/范围不变**；`targetConnectTimeoutMs` 仍为请求级热字段并按 §2 断连重连刷新。
- 错误消息：下游 502 JSON 可沿用安全文案“目标服务 TLS 握手失败”（或安全通用描述），不泄露内部堆栈/细节；`TARGET_RESULT.errorKind=4/Tls`、`ABORT(4)`、metrics 目标失败按 TLS 分类（不是 connect_timeout）。

## 4. 逐文件修改映射（行号为本 CR 完成后实测）

### 4.1 `docs/protocol.md`（47,087B → 首版 CR **53,938B / `988f7a60…`** → SE 预复核必做语气修订后 **54,305B**；SHA-256 `232fabd1…` → **`c8901646038ab199aacd0c537303386326c2d252a820263f1007f68d9867f4e8`**（当前））

- 头部修订行 **L7**：注明 t125 CR 范围与“不改帧/字段/版本”。
- **§5.2 L164–168**（新增 L164–166 说明；原 compressionLevel 行 L167 保留）：新增“AUTH_OK 仍是连接级快照（wire/version=3 不变）”、4 字段主动关闭旧隧道→客户端既有重连取新 AUTH_OK、“触发集合恰为 4 个字段实际值变化 + 既有令牌机制”、`compressionLevel`/`heartbeatIntervalSeconds` 仅连接级且单独变化不得断连、`ipWhitelist/maxConcurrentRequests/name` 不触发、no-op 不触发、重连窗口/旧在途终止不重试/实例不重启/无 rotate 审计等语义。
- **§6.5 L253–257**：`ABORT` 表 1–5 行按阶段改写（1 TCP 非超时失败→502；2 TCP 建连超时→504；3 响应头超时→504；4 TCP 已建立后 TLS 握手超时/失败/证书→502；5 含 `hyper http1::handshake` 超时/错误→502）。
- **§9 L410**：K-07 下补充“单独修改 `compressionLevel` 不触发断连；仅新建/因其它允许原因重连的连接采用新值”。
- **§10 L428–433**：超时表重写为：TCP 建连超时→`TARGET_CONNECT_TIMEOUT`(2)→504；TCP 建连失败非超时→`TARGET_UNREACHABLE`(1)→502；TCP 已建立后 TLS 握手超时/失败/证书→`TARGET_TLS_ERROR`(4)→502（含 https→明文、默认/1000ms 耗时）；`hyper` HTTP/1 client handshake→Protocol/Internal(5/8)→502；响应头超时→`TARGET_RESPONSE_TIMEOUT`(3)→504；总预算 TCP+TLS 共享 `targetConnectTimeoutMs`。L438–439 补充 heartbeat/4 字段热变更说明；L494 页脚注明 CR 不改变帧布局/版本。

### 4.2 `docs/architecture.md`（186,449B → **191,772B**；SHA-256 `38c72679…` → `1cc6d52f48b368d6a2bcfc9b404ac5475424b6586856e421a7f6e0205d14bf44`）

- 头部修订行 **L7**；**§8.5 PATCH L673**：把重连条件由仅 `tunnelToken` 扩为 `token_changed || changed_fields ∩ {4 字段}`（先 `update_hot` 后 `close_all_clients`），并写明实例不重启/since/token 不变/无 token.rotate 审计/重连窗口 503/旧在途按断连不重试/仅 compressionLevel 或 heartbeatIntervalSeconds 单独变化不强制断连/ipWhitelist·maxConcurrentRequests·name 不触发/no-op 不触发。
- **§9.5 目标转发 L781（步骤 2 TCP/TLS）**：按阶段分类（TCP 未 established 超时→ConnectTimeout/Abort2→504；TCP 拒绝/DNS/不可达→Unreachable/Abort1→502；TCP 已建立后 TLS 握手超时/alert/EOF/cert→Tls/Abort4→502，不得归 ConnectTimeout/504；TCP+TLS 共享 deadline，TLS 只用剩余预算）；**L782（步骤 3）** `hyper http1 handshake` 超时/错误→Protocol/Internal(5/8)→502；**L784（步骤 5）** 响应头超时独立按 `targetResponseHeaderTimeoutMs`→Abort3/504，不改变阶段分类。
- **L797** 新增“AUTH_OK 连接级快照与 4 字段热重连”说明（TargetForwarder/FrameCodec 一次构造、服务端 `update_hot`→`close_all_clients()`、客户端既有重连重建、compression/heartbeat 例外）。
- **§12 热字段表 L1001**：4 字段“实际值变化→服务端关闭旧连接/客户端重连取新 AUTH_OK（wire v3 不变；窗口 503/旧在途终止）”、compression/heartbeat 仅连接级且单独变化不得断连、ipWhitelist/maxConcurrentRequests/name 不触发、tunnelToken 既有语义；**L1008** 增加 CR 说明；页脚 L1160 增加 t125 CR 说明。

### 4.3 `docs/config.md`（40,896B → **45,315B**；SHA-256 `4aefa282…` → `7facb26c925ded0aca49817fda3b0b2d854c28c56b06a88974fdab4bebb57bd8`）

- 头部修订行 **L7**（字段名/默认值/范围不变）。
- §4.2 字段表：`compressionLevel` **L187**（仅新建/重连后连接采用；单独变化不断开既有隧道）、`maxRequestBodyBytes` **L189**、`heartbeatIntervalSeconds` **L191**（连接级、单独变化不断开）、`targetConnectTimeoutMs` **L192**（变更断连重连 + TCP/TLS 阶段分类）、`targetResponseHeaderTimeoutMs` **L193**、`targetTlsInsecure` **L194**（均注明变更后服务端断连、客户端重连取新 AUTH_OK ≤2s）；默认值与范围逐项未变。
- 新增 **L203–204** 两段注：热字段断连重连语义 + 目标错误阶段分类（TCP 超时 504、TCP 非超时 502、TCP 已建立后 TLS 握手超时/失败/证书 502、响应头超时 504、hyper handshake Protocol/Internal 502；总预算 targetConnectTimeoutMs 共享 deadline；不新增/不改默认值）。
- §8 目标侧 TLS **L371** 补充“变更后服务端断连重连取新 AUTH_OK”；§11 速查 **L425** 注明 `maxRequestBodyBytes=1024` / `targetResponseHeaderTimeoutMs=300` 变更后等待重连生效并断言耗时；页脚 L435 CR 说明。

### 4.4 `docs/test-plan.md`（392,263B → **403,598B**；SHA-256 `21769091…` → `e4c7b1d777f63e7395fc866d8f641374189f1e39ddb0def5208f90b6e16c84ed`）

- 版本 **v1.5 → v1.6 L6**，历史版本行 L7 保留 v1.5；§12.3 追加 **v1.6 变更记录 L1470**。
- **§4.7 时间加速/热字段表**：
  - L351 心跳行：注明仅连接级、单独修改不得强制断连。
  - L353 目标超时行：改为 TCP/TLS 阶段边界（TCP 未 established 超时 504 / OS 立即报错 502 条件项；TCP 已建立后 TLS 握手超时/失败/证书→502；总预算 targetConnectTimeoutMs 共享 deadline）。
  - L357 热字段行：区分 4 个 AUTH_OK 缓存字段（实际变化→服务端断连、既有客户端进程自动重连取新 AUTH_OK，≤2s、容差 2.2s；同客户端进程新请求验证并记录耗时；窗口 503/旧在途终止允许；实例 since/token 不变、无 rotate 审计）与连接级 `compressionLevel`/`heartbeatIntervalSeconds`（单独 PATCH 不触发断连、在途 SSE 不中断）；`ipWhitelist`/`maxConcurrentRequests`/`name`/no-op 不触发；`tunnelToken` 既有语义。
- **§7 R 矩阵 L698 R-82、L700 R-84、L701 R-85**：
  - R-82/E17：加入 TCP 非超时失败 502、TCP 未 established 超时 504、https→明文/挂起 TLS 目标 502（1000ms 约 1.0–1.2s、≤4s；默认约 10s；目标明文收到 0 请求；不得用 504 替代）、TLS 握手/alert/EOF/证书 502、hyper handshake 502、响应头超时 504、总预算共享。
  - R-84/E19：明确 PATCH `targetTlsInsecure=true` 后等待重连（connectedClients 恢复/重试），≤2.2s 内同客户端进程 200/SSE；旧在途/503 窗口允许但不要求窗口每次成功；https→明文必须 502 不挂起（保留 AC-84.3，不降级为 504）；列明各阶段错误分类；新增 3 字段回归说明引用 §8.6。
  - R-85/E20：追加 E20 热字段子项——PATCH `targetResponseHeaderTimeoutMs`（如 5000→300）后必须等待重连再请求 `/hang-headers?maxWaitMs=10000`，断言 504 且耗时约 0.3–2s（≤~2s），旧 5000ms 快照拖到 5s 不得只判 504 假通过。
- **§8.6 详细设计 L1012 E17、L1014 E20**：更新场景/期望（等待重连、阶段耗时窗口、https→明文 502、TCP 超时 504、TLS 错误 502、hyper handshake 502、总预算共享）；新增 **L1015“热字段重连与负向回归（新增/扩展；R-42/R-82/R-84/E19/E20）”** 行：
  - `targetTlsInsecure`：自签默认 502→PATCH true 等重连→同 client PID ≤2.2s 200/SSE，记录 elapsed；
  - `targetResponseHeaderTimeoutMs`：5000→300 等重连→`/hang-headers?maxWaitMs=10000` 504 且约 0.3–2s（区分旧 5000ms）；
  - `maxRequestBodyBytes`：1024→4096 等重连→POST ~3000B 成功；再降 1024 等重连→1025B→413 `PAYLOAD_TOO_LARGE`；核对客户端 codec/服务端会话上限；
  - `targetConnectTimeoutMs`：单测/重连后新 AUTH_OK 证明触发 close 且新值生效（真实慢/黑洞 TCP 为条件项；TCP 超时仍 504）；
  - 负向：仅 `compressionLevel` 或仅 `heartbeatIntervalSeconds` 不 close（connectedClients 不跌、在途 SSE/大响应不中断，新连接采用新值）；仅 `ipWhitelist`/`maxConcurrentRequests`/`name`、no-op 不触发；`tunnelToken` 修改/rotate 仍既有行为；审计 `instance.update` changedFields 正确、无多余 `token.rotate`、state=running、since/token 不变、多客户端全部重连恢复、无死循环/高 CPU。
- **§8.12-6 L1270** 增加交叉引用：R-82/R-84/E17/E19/E20 的 CR 语义见 §4.7/§8.6，**不属 §8.12 R-161 Java 差分 45 例/JD/允许差异定义，§8.12 矩阵/允许差异 8 项/R-161 判定不变**（该节无 R-82/R-84/E19/E20 行，未改写任何 R-161/Java 差分内容）。

## 5. 一致性检查与未改项

- **文档全文扫描**（本次 TSE 实跑 Python/Select-String 只读检查，未运行 build/tests）：
  - 4 字段集合在 protocol（L164–165、L439）、architecture（L673、L797、L1001、L1008）、config（L189/192–194、L203）、test-plan（L357、L700、L1015）均一致为 `targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`；
  - `compressionLevel`/`heartbeatIntervalSeconds` 例外：protocol L165/L410/L438、architecture L673/L797/L1001、config L187/L191/L203、test-plan L351/L357/L1015 均明确“连接级、单独变化不得强制断连”；`ipWhitelist`/`maxConcurrentRequests`/`name` 不触发断连；`tunnelToken` 既有语义；
  - 旧歧义措辞 0 命中：`实现可将连接+握手+TLS 纳入连接超时`、`TLS→Tls/Abort 4，超时→ConnectTimeout/Abort 2，其他→Unreachable/Abort 1`（原 architecture L780 歧义）、`目标连接/握手/响应头总期限`（原 protocol L426）、`实现可把 timeout 包在 connect+handshake+send` 等均已替换；
  - `TARGET_CONNECT_TIMEOUT`→504、`TARGET_TLS_ERROR`→502、`TARGET_UNREACHABLE`→502、`TARGET_RESPONSE_TIMEOUT`→504、HTTP/1 handshake→Protocol/Internal→502 在 protocol §6.5/§10、architecture §9.5/L1008、config L192/L204、test-plan L353/L698/L700/L1012/L1015 一致；无“TLS 握手超时→504”或“将 AC-84.3 改为 504”的表述。
- **未改**：`docs/requirements.md` 270,788B / `71f94d6bc6e03e0dff10deb4a3c698a6fd04869fb99f842de1ac3cdd4f14c8cf`（与 t123 记录一致，原文零改动）；`docs/wbs-wave2.md`、`docs/reviews/qa-proxy-defect-se-ruling.md`（39,994B/`5539ba8d…`）未改；所有 crates/tests/web/scripts/Cargo.toml/Cargo.lock、`target/release`、旧 RC 均未触碰；未运行 build/tests；origin HEAD `d64ae14ab4fcba4422797012d37c149a50881614`、status/diff 空 clean。
- **修改摘要**：4 个文档均为非破坏性增补/改写相关句段（protocol 首版 CR +6,851B，必做语气修订后 **+7,218B**；architecture +5,323B、config +4,419B、test-plan +11,335B）；requirements 哈希/大小不变；SE 裁定原文不变。

## 6. 未覆盖/留给后续的边界（不扩大 CR）

1. **代码修复不在本任务**：QA-PROXY-01/02 的实现修复、单测/新 RC 由 backend-control/PM 流程负责；本记录不宣称缺陷已修复或 QA 已通过；E19/E20 测试脚本更新与定向复测由 QA/TSE 在修复新 RC 上另派（本 CR 仅更新 `test-plan.md` 契约语义；`tests/` 未改）。
2. **`hyper` http1 handshake 具体错误码**：SE t123 写明“Protocol/Internal（对应 502）”；本 CR 统一写为 `TARGET_PROTOCOL_ERROR`(5) 或 `INTERNAL`(8)→502，具体归 5 还是 8 由实现修复时按既有 `TargetFailure::Protocol`/内部错误路径选定，不构成需求歧义、不改变 502 结果。
3. **错误文案**：502 文案可沿用现有“目标服务 TLS 握手失败”或补充“TLS 握手超时”通用安全描述；不得泄露内部细节，具体文案由实现/QA 按既有错误信封约束确定；本 CR 未新增错误码/字段。
4. **重连耗时**：目标 ≤2s（AC-84.1）、测试容差 2.2s；依赖客户端已认证断开后退避首等 1s + 握手的本地实测，需新 RC 真机确认；若实测超 2s 按 SE t123 不得放宽需求，应先查重连/握手。
5. **默认 10000ms https→明文**：按 AC-84.3 为有界 502（约 10s 返回），不挂起；测试使用 1000ms 验证快速失败，默认值仅作条件/不缩短需求语义。t123 未要求修改默认值，本 CR 未改。
6. **未发现 t123 未覆盖且需扩大 CR 的歧义**；若 PM/SE 复核发现需进一步澄清，交回 SE 裁定，不自行扩展协议/需求。旧 RC 的 QA 失败日志/旧 Java 差分证据保留不改写。

## 7. 交付/复核

- 交付：修订后 `docs/protocol.md`/`docs/architecture.md`/`docs/config.md`/`docs/test-plan.md` + 本 CR 记录；`review-log.md` 追加 t125 行/变更记录。
- **SE t123 attempt 2 预复核修正（2026-12-21，TSE 即时修订；语义不变）**：① 本记录 §4.1 的 protocol 修订后大小笔误 `53,994B` 已删除并更正（SE 预复核时快照为 **53,938B / `988f7a60…`**；本次必做语气修订后实际为 **54,305B / `c8901646…`**，+7,218B）；② `protocol.md` 头部 L7 与 §5.2 L164/L165、§10 L439 将“可主动关闭”的许可语气统一改为必做：**应主动关闭（本实现必须；否则既有连接无法取得新 AUTH_OK）**，并明确触发集合恰为 4 个字段的实际值变化 + 既有令牌机制、no-op 不触发；与 SE t123 裁定、architecture §8.5/config §4.2/test-plan 的必做语义对齐；其余映射/结论/未改项不变。
- 待办：PM 确认本 CR 落档 → 后端修复（t119/t121 等）同步 → SE 复审 → 新 RC → QA E19/E20 复测与新增回归 → TSE 验证/最终门禁；**TSE 不代签修复/最终门禁，不代替 QA 修改 `tests/e2e/proxy`**。