# HPX3 隧道协议规范（version 3）

| 项目 | 内容 |
|---|---|
| 文档 ID | `PROTO-HTTPPROXY-HPX3` |
| 版本 | v1.0（2026-12-20） |
| 修订（CR 澄清） | **t125（2026-12-21，依据 SE t123 技术裁定）**：§5.2/§9/§10 澄清 AUTH_OK 仍为连接级快照；运行中 PATCH 实际改变 4 个请求级 AUTH_OK 字段（`targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`）时服务端应主动关闭（本实现必须；否则既有连接无法取得新 AUTH_OK）既有隧道、客户端按既有流程重连取新 AUTH_OK；`compressionLevel`/`heartbeatIntervalSeconds` 仍仅连接级且单独变化不断连；目标错误按阶段分类：TCP 建连超时→`TARGET_CONNECT_TIMEOUT`(2)→504、TCP 已建立后 TLS 握手超时/失败/证书失败→`TARGET_TLS_ERROR`(4)→502、TCP 拒连/DNS/不可达→`TARGET_UNREACHABLE`(1)→502、响应头超时→504、HTTP/1 客户端握手超时/错误→Protocol/Internal→502。**不改任何帧布局/字段/版本（HPX3 wire/version=3 不变）；不改用户需求/AC。** |
| 作者 / 归属 | SE（t2）；实现 owner：backend-core（`crates/httpx-proto`、`crates/httpx-tunnel`） |
| 状态 | 冻结；与 `architecture.md` §9、`requirements.md` R-50…R-84 配套 |
| 兼容性 | **仅 HPX3（version=3）**。与 origin Java v2（`HPX2` + 旧 zstd 帧/JSON+Base64）**不兼容**（R-145）；两端必须同为 Rust 新版 |

> 本文中的"必须/不得/应"按 RFC 2119 语义理解；所有多字节整数为**网络字节序（大端）**。实现以 `crates/httpx-proto` 为唯一编解码来源，服务端/客户端不得各自手写不同解析。

---

## 1. 概述

HPX3 是在 **TLS 1.2/1.3 之上**、以**无界面客户端主动连接服务端实例 `tunnelPort`** 为模型的隧道协议，承载"HTTPS 入口 → 固定单目标"的 HTTP/1.1 请求转发。核心能力：

- 预认证阶段（未压缩）：客户端提交实例 `tunnelToken`，服务端返回实例目标与连接级参数；不匹配即拒绝。
- 认证后：双向各一条持续 **zstd 流**（每帧 flush），其上复用二进制帧：请求 `REQUEST`、普通响应 `RESPONSE`（可分多帧）、`SSE_HEAD`/`SSE_CHUNK`/`SSE_END`、`HEARTBEAT`、`ABORT`、`TARGET_RESULT`、`WINDOW_UPDATE`。
- 单隧道多路复用（多个请求流以 `streamId` 区分、可乱序完成）；仅客户端→服务端流方向有**每流信用窗口**流控（保护慢 SSE 消费者不阻塞其他流）。
- 请求只由服务端发起；客户端不主动发起请求流。
- 明确不提供：CONNECT/多目标/WebSocket/Upgrade/旧 v2 握手/连接内压缩级别切换（v1）。

设计原则：帧头定长 10 字节、所有长度先校验后分配、无隐式压缩前的业务帧、控制面与数据面帧类型号稳定、错误显式化（`ABORT` + `TARGET_RESULT`）、所有 `streamId` 语义单向分配。

---

## 2. 连接生命周期

```
客户端                                                     服务端（实例 tunnelPort）
  │──── TCP connect ───────────────────────────────────────▶│
  │◀═══ TLS 1.2/1.3 握手（服务端出示实例共享证书）═══════════▶│  （TLS 握手超时：服务端 10s；客户端连接超时 10s）
  │──── 明文帧 CLIENT_HELLO (0x20) ────────────────────────▶│  （10s 内必须收到首帧；长度 ≤ 512 字节）
  │                                                         │  校验 magic/version/authMethod/token（常量时间）
  │◀─── 明文帧 SERVER_REJECT (0x22) ─────────────────────────│  失败：发送后立即关闭 TLS；客户端按 code 退出
  │◀─── 明文帧 SERVER_AUTH_OK (0x21) ────────────────────────│  成功：发送并 flush
  │═══════ 双方立即在 TLS 之上启用 zstd（level=AUTH_OK.compressionLevel）═══════╗
  │◀═══ zstd 流 + 帧（服务端→客户端）：REQUEST / ABORT / HEARTBEAT / WINDOW_UPDATE ║
  │═══ zstd 流 + 帧（客户端→服务端）：RESPONSE / SSE_* / ABORT / HEARTBEAT / TARGET_RESULT ║
  │                              … 多流并发 …                                     ║
  │◀═══ 任一方关闭 TLS / 心跳超时 / 协议错误 / 实例 stop ═══════════════════════╝
```

- **预认证阶段**（`CLIENT_HELLO` 之前到 `SERVER_AUTH_OK`/`SERVER_REJECT`）：帧**不压缩**，直接写在 TLS 记录上；预认证帧的类型仅允许 `0x20/0x21/0x22`。
- **认证后阶段**：从服务端 flush `SERVER_AUTH_OK` 之后、客户端读完 `SERVER_AUTH_OK` 之后开始，双方的 TLS 应用数据全部属于各自的 zstd 流，**不得**再发送任何明文/未压缩帧。顺序固定：
  1. 服务端发送 `SERVER_AUTH_OK`（明文、未压缩）并 flush；
  2. 服务端立即用该 level 初始化"服务端→客户端"的 zstd 编码器（其输入是后续要发送的帧字节流）与"客户端→服务端"的 zstd 解码器；
  3. 客户端读到完整 `SERVER_AUTH_OK` 后，同样用该 level 初始化自己的编码器/解码器；
  4. 之后任一方发送的每个字节都在 zstd 流内。
- **认证拒绝**时服务器不进入 zstd 阶段，发送 `SERVER_REJECT` 明文帧后直接关闭 TLS 连接。
- 连接是**长连接**；无重连协议内语义（由客户端进程按 R-60 重新建连、重新认证）。无 `GOAWAY` 帧：服务端停止实例时直接关闭连接。
- 一个实例可有多个并发隧道连接（多个客户端/同客户端多个进程）；各连接独立认证、独立 streamId 空间、独立心跳/窗口。

---

## 3. 记法、基本类型与通用编码

| 记法 | 含义 |
|---|---|
| `u8` / `u16` / `u32` / `u64` | 无符号整数，分别 1/2/4/8 字节，**大端** |
| `bytes(n)` | 恰好 n 字节原始数据 |
| `bstr` | 变长字节串：`u16 len` + `len` 字节；`len` 为**字节数**；`len=0` 表示空串。最大 65535 字节 |
| `str` | UTF-8 语义的 `bstr`；接收方校验合法 UTF-8，非法 → 协议错误（关闭隧道） |
| `headers` | 头部块，见下 |
| `[T; n]` | 固定 n 个 T 顺序排列 |

**头部块 `headers` 编码**：
```
u16 count                          // 头字段条数（0..=512）
repeat count:
  bstr name                        // 1..=256 字节；非空；不含 NUL/CR/LF/冒号
  u16 valueCount                   // 1..=64
  repeat valueCount:
    bstr value                     // 0..=65535 字节；不得含 CR/LF/NUL（校验由入口/客户端 HTTP 栈保证）
```
- 头部名称按 HTTP 语义大小写不敏感；HPX3 原样透传名称与值的原始字节（实现中 hyper 通常给出小写名称，发送方不得再规范化值或合并多值）。
- 单帧中 `headers` 编码总长上限：65535 字节（`REQUEST` 头部块 + 其他字段合计受帧上限约束；超限 → 编码错误/协议错误）。
- 不编码 HTTP reason phrase（状态码 + 头部 + 体即可；下游 reason 由 HTTP 栈生成）。不编码 HTTP/2 伪头（在入口已过滤）。

**通用帧头（10 字节）**：
```
u8  type        // 帧类型
u8  flags       // 位标志；仅 bit0 (0x01) = END_STREAM（仅 RESPONSE 使用）；其余位必须为 0
u32 streamId    // 流 ID；0 表示连接级控制帧
u32 length      // 紧随其后的 payload 字节数
payload[length]
```
- **先校验再分配**：接收方必须先读取 10 字节头，校验 `type/flags/streamId/length` 是否合法（见 §4/§5/§6 的长度上限与 streamId 规则），再进行任何与 `length` 成比例的分配；超限或非法 → 协议错误（记录指标/日志后关闭连接），不得尝试读取/分配该帧。
- 未知 `type`（不在当前阶段允许集合）→ 协议错误。保留 `flags` 位非 0 → 协议错误。`END_STREAM` 出现在非 `RESPONSE` 帧 → 协议错误。
- `streamId` 规则：连接级控制帧（`CLIENT_HELLO/SERVER_AUTH_OK/SERVER_REJECT/HEARTBEAT`）= 0；请求流帧（`REQUEST/RESPONSE/SSE_HEAD/SSE_CHUNK/SSE_END/ABORT/TARGET_RESULT/WINDOW_UPDATE`）为服务端分配的 `requestId`（1..=2^31-1；见 §7.1）。

---

## 4. 帧类型与长度上限总表

### 4.1 预认证阶段（未压缩）

| type | 名称 | 方向 | streamId | payload 上限 | 说明 |
|---|---|---|---|---|---|
| `0x20` | `CLIENT_HELLO` | C→S | 0 | 512 字节（编码后） | 必须为 TLS 后首帧；10s 超时 |
| `0x21` | `SERVER_AUTH_OK` | S→C | 0 | 1024 字节（编码后） | 认证成功；随后切换 zstd |
| `0x22` | `SERVER_REJECT` | S→C | 0 | 512 字节（编码后） | 认证/协议失败；发送后关闭 |

预认证阶段收到其他 type、flags≠0、streamId≠0 或 length 超限 → 协议错误；服务端直接关闭（可尽力发送 `SERVER_REJECT`，但不保证）。

### 4.2 认证后阶段（zstd 内）

| type | 名称 | 方向 | flags | streamId | payload 上限 | 流控计费 | 说明 |
|---|---|---|---|---|---|---|---|
| `0x01` | `REQUEST` | S→C | 0 | requestId | `maxRequestBodyBytes + 256 KiB`（来自 AUTH_OK；硬上限 `1 GiB + 256 KiB`） | 否 | 每流恰一帧，携带完整请求（含体） |
| `0x02` | `RESPONSE` | C→S | 末帧 `END_STREAM` | requestId | 首帧 ≤ `196608`（192 KiB = 64 KiB 体 + headers 上限 + 余量）；后续帧 ≤ `maxChunkBytes`（65536） | **是**（整帧 payload 长度） | 普通响应；首帧含 status+headers+体前缀，后续帧纯体；末帧 flag=1 |
| `0x03` | `SSE_HEAD` | C→S | 0 | requestId | ≤ `131072`（128 KiB；status 2 + headers ≤65535） | 否 | SSE 响应头/状态 |
| `0x04` | `SSE_CHUNK` | C→S | 0 | requestId | 1..=`maxChunkBytes`（65536）；**不得为 0 长度** | **是**（payload 长度） | SSE 数据块（原始字节） |
| `0x05` | `SSE_END` | C→S | 0 | requestId | 0 | 否 | SSE 正常结束 |
| `0x06` | `HEARTBEAT` | 双向 | 0 | 0 | 0 | 否 | 心跳；空闲时按 `[0.5,1.5]×heartbeatIntervalSeconds` 随机周期发送（§6.4） |
| `0x07` | `ABORT` | 双向 | 0 | requestId | ≤ 259 字节（`u8 code + bstr msg ≤256`） | 否 | 流中止/取消（§6.5） |
| `0x08` | `TARGET_RESULT` | C→S | 0 | requestId | 精确 40 字节 | 否 | 每请求恰一次的目标侧结果/统计（§6.6） |
| `0x09` | `WINDOW_UPDATE` | S→C（v1；协议保留双向） | 0 | requestId | 精确 4 字节 | 否 | 归还该流发送信用（§8） |
| 其他 | — | — | — | — | — | — | 协议错误 → 关闭连接 |

- `maxRequestBodyBytes`、`maxChunkBytes`（固定 65536）、`initialStreamWindowBytes`（固定 1,048,576）来自 `SERVER_AUTH_OK`；`maxRequestBodyBytes` 取值 1024..=1,073,741,824。`MAX_REQUEST_OVERHEAD = 262144`（256 KiB）、`MAX_RESPONSE_FIRST_PAYLOAD = 196608`、`MAX_SSE_HEAD_PAYLOAD = 131072` 为本规范常量。REQUEST 的 256 KiB 余量覆盖 method（≤7 字节）、rawTarget（≤65535 字节）、headers 块（≤65535 字节编码）、bodyLen 字段与编码开销；RESPONSE 首帧/SSE_HEAD 上限覆盖最大 headers 块（≤65535 字节编码）+ 首段体（≤65536 字节）+ status。
- 任何帧的 `length` 若超过该 type 的规定上限 → 协议错误（在读取 payload 前关闭）。

---

## 5. 预认证消息（明文）

### 5.1 `CLIENT_HELLO`（type `0x20`，C→S）

```
bytes(4)  magic          = 0x48 0x50 0x58 0x33  ("HPX3")
u16       version        = 3
u8        authMethod     = 1                      // 1 = instance token；其他值 → REJECT BAD_VERSION/PROTOCOL
bstr      token          // UTF-8；长度 16..=128；实例 tunnelToken 当前值
bstr      clientId       // UTF-8；0..=64 字节；可空；仅用于日志/排障，不要求唯一
```
- 总编码长度 ≤ 512。`token` 为空或越界 → 认证失败（`AUTH_FAILED`）。`clientId` 越界/非 UTF-8 → 协议错误（`BAD_VERSION`/关闭）。
- 服务端必须在 TLS 握手完成后 10 秒内读取到完整 `CLIENT_HELLO`，否则关闭连接（不发送 REJECT）。
- 服务端用**常量时间比较** `token` 与实例当前 `tunnelToken`；同时校验实例仍在运行（实例已 stop 时监听已关闭，不存在此情况；若竞争关闭 → `INSTANCE_UNAVAILABLE`/直接关闭）。
- `token` 绝不写入日志/指标/审计（客户端日志仅允许脱敏指纹）；仅在 TLS 加密通道内传输。

### 5.2 `SERVER_AUTH_OK`（type `0x21`，S→C）

```
bytes(4)  magic                       = "HPX3"
u16       version                     = 3
u64       connId                      // 服务端为该隧道连接分配的诊断 ID（非安全边界）
u8        targetScheme                // 0 = http, 1 = https
bstr      targetHost                  // UTF-8；1..=253 字节
u16       targetPort                  // 1..=65535
u8        compressionLevel            // 1..=22（本次连接双向 zstd 编码级别；来自实例当前配置）
u32       heartbeatIntervalSeconds    // 1..=3600
u32       maxRequestBodyBytes         // 1024..=1073741824（本次连接允许的最大 REQUEST 体）
u32       targetConnectTimeoutMs      // 100..=600000
u32       targetResponseHeaderTimeoutMs // 100..=3600000
u8        targetTlsInsecure           // 0 / 1
u32       initialStreamWindowBytes    // v1 固定 1048576
u32       maxChunkBytes               // v1 固定 65536
```
- 总编码长度 ≤ 1024。客户端解析后缓存目标与参数用于本连接生命周期；若实例配置在连接建立后发生结构/目标变更，该连接继续使用 `AUTH_OK` 快照（实例 stop/start 会终止旧连接；重连后拿到新值）。
- **AUTH_OK 仍是连接级快照（t123/t125 CR 澄清）**：既有连接**不中途改写** `AUTH_OK` 或帧字段；**wire 格式/版本 `version=3` 不变**。为同时满足 R-84/AC-84.1、R-82/AC-82.3、R-42 与 config/test-plan 的“请求级热字段对新请求 ≤2s 生效”，服务端在运行中 PATCH **实际改变**以下 4 个请求级 AUTH_OK 缓存字段之一时，**应主动关闭（本实现必须；否则既有连接无法取得新 AUTH_OK）**该实例既有隧道连接（先 `update_hot` 写入新值，再 `close_all_clients()`）：**`targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`**。既有客户端进程不退出（token 未变），按既有重连/退避（已认证断开后首等 **1s**）用同一 `tunnelToken` 重连；认证成功后取得含新值的 `SERVER_AUTH_OK`，据此重建 `TargetForwarder`（TLS insecure/超时）与 `FrameCodec`/请求体上限。不是连接内热改 AUTH_OK，也无需新增帧/协议版本。
- **触发集合恰为 4 个字段的实际值变化（+既有令牌机制）**：仅 `targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes` 中任一字段实际变化时**必须**触发断连重连（本实现必须；否则既有连接无法取得新 AUTH_OK）；no-op PATCH 不触发；仅 `compressionLevel` 或 `heartbeatIntervalSeconds` 单独变化**不得**强制关闭既有连接（连接级语义、K-07/R-95，仅新建/重连后的连接采用新值）；仅 `ipWhitelist`/`maxConcurrentRequests`/`name` 变化不强制断连；`tunnelToken` 修改/轮换仍按既有“旧令牌立即失效并断开旧隧道”语义（不属本 CR 新增）。若同一 PATCH 同时改变重连字段和/或 token，则正常关闭并由重连取得全部新值。
- **重连窗口/在途请求语义**：上述主动关闭会中断旧连接上的在途请求（未发响应头→502 ClientGone；已发头/SSE→异常终止/丢弃），**不自动重试、不重发到其它客户端**（R-81）；重连窗口内新代理请求可能得到 `503 NO_CLIENT_CONNECTED`（服务端在实例 running 但无在线客户端时先等待约 3s 重连窗口，窗口内客户端接入/重连则请求正常成功，超时仍无客户端才返回 503；实例停止立即失败）。客户端重连恢复（`connectedClients` 回升；本地预期 PATCH 后约 1.0–1.3s，需求 ≤2s、测试容差 2.2s）后，**同一客户端进程的新请求**应成功；窗口内 503 不应被误判为最终失败，也不要求窗口内每次请求都 200。实例本身**不重启**（`state=running`、`since`、`desiredState`、`tunnelToken` 不变；不产生 `instance.token.rotate` 审计；审计 `instance.update` 按实际 changedFields）；结构字段 running 时不可改（409），不存在热改目标 scheme/host/port 的路径；实例 stop/未运行不涉及。
- `compressionLevel` 仅用于初始化双方 zstd 编码器；接收端解码不依赖级别，无需协商。
- 客户端若读到无法解析/越界字段 → 协议错误退出（退出码 1）。

### 5.3 `SERVER_REJECT`（type `0x22`，S→C）

```
u8    code          // 见下表
bstr  message       // UTF-8；0..=256 字节；人类可读；不得含 secret/token
```
| code | 名称 | 触发 | 客户端处理 |
|---|---|---|---|
| 1 | `BAD_VERSION` | magic/version/authMethod/字段非法/首帧非 `CLIENT_HELLO` | 记录错误，退出码 1（不重试） |
| 2 | `AUTH_FAILED` | 令牌缺失/不匹配/长度非法/已轮换 | 记录"令牌被拒绝"，退出码 2（不重试） |
| 3 | `INSTANCE_UNAVAILABLE` | 实例正在停止/不可服务（竞态） | 视作可重试连接失败（退避重连）或退出 1；实现固定：按可重试处理 |
| 4 | `PROTOCOL_ERROR` | 预认证帧畸形/超上限 | 退出码 1 |
| 5 | `INTERNAL` | 服务端内部错误 | 退出码 1 |
- 发送 `SERVER_REJECT` 后服务端必须关闭 TLS 连接；客户端读到 REJECT 后无需再读。
- `AUTH_FAILED` 后客户端**不得**重试（避免对错误 token 的无限尝试）；只有人工重启/修正参数后才重新连接（R-61）。

---

## 6. 认证后消息（zstd 流内的帧）

> 以下"首帧/后续帧"中所有整数为大端；`headers` 见 §3；payload 长度必须与帧头 `length` 一致（多余/不足 → 协议错误）。

### 6.1 `REQUEST`（`0x01`，S→C，一帧一请求）

```
bstr      method          // UTF-8；GET/HEAD/POST/PUT/PATCH/DELETE/OPTIONS 之一（大写，由入口校验）
bstr      rawTarget       // 原始 path+query 字节（通常 ASCII；保留 %xx、点段、//、空 query；长度 ≤ 65535）
headers   headers         // 已由入口过滤的请求头（已去掉 hop-by-hop/受限/Host/Connection 指定/pseudo）
u32       bodyLen         // 请求体字节数（0..=maxRequestBodyBytes）
bytes     body[bodyLen]   // 请求体原始字节
```
- 帧 `length` 必须等于上述编码总长；校验 `bodyLen == length - (前面字段编码长度)`；不匹配 → 协议错误。`length ≤ maxRequestBodyBytes + 262144`（AUTH_OK 值）。
- 服务端只在白名单通过、方法合法、并发名额获得、请求体读完且 ≤ 限额后才发送 `REQUEST`；每个 `requestId` 恰发送一次；`flags=0`。
- 客户端读到 `REQUEST` 后完整缓冲（含 body）直到帧尾，随后以 `TargetForwarder` 向 `target` 发起一次 HTTP/HTTPS 请求（见 architecture §9.6）。客户端不缓存 `REQUEST` 跨连接。
- 客户端若在收到 `REQUEST` 后、发起目标请求前因内部错误失败 → 发 `ABORT(INTERNAL)` + `TARGET_RESULT(outcome=failed, errorKind=internal)`。

### 6.2 `RESPONSE`（`0x02`，C→S，普通响应，一帧或多帧）

- **首帧**（该 `streamId` 的第一个 `RESPONSE`）：
  ```
  u16       status          // 目标 HTTP 状态码（100..=599；实际为最终响应 2xx–5xx；1xx 不单独发送）
  headers   headers         // 目标响应头（未过滤的原始头；服务端写下游前过滤；名称/值/多值原样）
  bytes     bodyChunk[]     // 响应体前缀（0..=余量；可为空）
  ```
  首帧 `payload.length ≤ 196608`（192 KiB）；`bodyChunk` 长度 = `length - 2 - headersLen`（须 ≤ `maxChunkBytes`）。首帧即可是末帧（`flags & END_STREAM != 0`，用于空体/单帧响应）。
- **后续帧**（同一 streamId 的第 2..n 个 `RESPONSE`）：
  ```
  bytes     bodyChunk[]     // 1..=maxChunkBytes（65536）；不得为空帧
  ```
  除最后一帧外 `flags=0`；最后一帧 `flags = 0x01 (END_STREAM)`。
- 组装规则：响应体 = 首帧 `bodyChunk` + 后续帧 `bodyChunk` 顺序拼接；`END_STREAM` 标记完整结束；未收到 `END_STREAM` 前连接关闭/ABORT → 响应不完整（服务端按错误/流终止处理）。
- 大小约束：每个 `RESPONSE` 帧的 `payload.length` 都计入发送流的信用窗口（§8），发送前需有足够信用；首帧若 headers+body 超过当前信用 → 客户端应拆分为："首帧仅 headers（body 空）"，后续再发 body 帧。首帧仅 headers 且响应体为空时必须带 `END_STREAM`。
- 服务端对 `Buffered` 响应：收齐 `END_STREAM` 前不向 hyper 写响应头；收齐后一次性写出（`Content-Length` 由体长重算）。对每个 `RESPONSE` 帧（含首帧）在接收/交付时发 `WINDOW_UPDATE(payload.length)`（§8.3）。
- 目标返回 4xx/5xx 仍走 `RESPONSE`（原样状态/头/体）；不是 `ABORT`。

### 6.3 `SSE_HEAD` / `SSE_CHUNK` / `SSE_END`（`0x03/0x04/0x05`，C→S，SSE 流式响应）

- 触发：目标响应头任一 `Content-Type` 值大小写不敏感包含 `text/event-stream`（`contains`）→ 客户端进入 SSE 模式，不发送 `RESPONSE`。
- `SSE_HEAD`（`0x03`）：
  ```
  u16       status
  headers   headers
  ```
  `flags=0`；`payload.length ≤ 131072`（128 KiB）。发出后服务端立即下发状态+（过滤后的）响应头并建流；`sse.streams.started +1`、状态类按 `status` 计。
- `SSE_CHUNK`（`0x04`）：payload 为原始响应体字节块，`1..=65536` 字节；`flags=0`；**计入该流信用窗口**，发送前需等待信用 ≥ payload 长度。每帧对应下游一个数据块（服务端 `sse.events+1`、`sse.bytes += len`）。零长度 `SSE_CHUNK` 为协议错误。客户端可将目标读到的较大块拆成 ≤65536 的多个 `SSE_CHUNK`（拆分后每块各计 1 个 event）。
- `SSE_END`（`0x05`）：payload 为空；`flags=0`；表示流正常结束；服务端正常终止下游 chunked 响应并 `sse.streams.completed+1`、`requests.completed+1`。
- 失败/取消：见 §6.5（`ABORT`），不使用 `SSE_END` 表示异常结束。`SSE_END` 后该流结束，不再发送该流任何帧（迟到的 `WINDOW_UPDATE` 可忽略）。

### 6.4 `HEARTBEAT`（`0x06`，双向）

- `streamId=0`、`flags=0`、`length=0`；双方在认证后各自启动随机化心跳任务（`base = heartbeatIntervalSeconds`，AUTH_OK 值；默认 30）：
  - **随机间隔**：每次调度（含连接建立后的首个相位）的发送间隔取 `base × uniform(0.5, 1.5)`，两端各自独立随机，避免固定周期/固定相位形成信标特征；
  - **空闲才发**：到达计划时刻时，若本端在最近一个随机间隔内已成功写出任意帧（数据/控制/心跳/WINDOW_UPDATE），则跳过本次心跳并重新随机下一间隔；只在真正空闲时发送零载荷 `HEARTBEAT`（较旧实现“繁忙也发”的协议语义放宽为允许跳过空闲判定前的心跳；帧格式与字段不变）；
  - 实际相邻心跳最大间隔（含跳过一次的最坏情况）约 `2 × base`，仍小于死亡判定阈值 `3 × base`。
- 任意已接收的合法帧（包括任意方向的数据/控制/心跳）都刷新"最后收到帧时间"；若 `now - last_rx > 3 × heartbeatIntervalSeconds`（+ 调度宽限）→ 判定对端死亡，关闭连接（服务端移除客户端/所有流失败；客户端断开并重连）。实现允许加 ≤1s 调度容差。旧实现固定按 `base` 发送，天然小于该阈值，保持兼容。
- 心跳不影响流控、不产生业务请求/响应；计入隧道指标 `tunnel.heartbeatsOut/In` 与 `packetsByType.HEARTBEAT`；`payloadLength=0` 计入 `tunnel.payloadOut/In` 贡献 0。
- 不要求对心跳逐帧 ACK；收到 HEARTBEAT 只需刷新活动时间并计数。

### 6.5 `ABORT`（`0x07`，双向）

```
u8    code
bstr  message     // UTF-8；0..=256 字节；仅供日志/诊断，不直接展示给下游；不得含 secret
```
| code | 名称 | 方向 | 语义 | 服务端下游映射（若尚未发头） |
|---|---|---|---|---|
| 1 | `TARGET_UNREACHABLE` | C→S | 目标 **TCP 建连阶段**失败（非超时：端口无监听/TCP RST/拒绝、DNS 解析失败、网络不可达） | `502 BAD_GATEWAY` |
| 2 | `TARGET_CONNECT_TIMEOUT` | C→S | **TCP 建立连接阶段**超时（TCP 尚未 established；`targetConnectTimeoutMs` 预算内未完成） | `504 GATEWAY_TIMEOUT` |
| 3 | `TARGET_RESPONSE_TIMEOUT` | C→S | 等待目标响应头超时（`targetResponseHeaderTimeoutMs`，请求发出后等响应头） | `504 GATEWAY_TIMEOUT` |
| 4 | `TARGET_TLS_ERROR` | C→S | 目标 **TLS 握手阶段**超时或失败/证书校验失败（TCP 已 established 后；含 https→明文/挂起 TCP 不发 ServerHello、TLS alert、握手 EOF/IO 错误；与 TCP 阶段共享 `targetConnectTimeoutMs` 总预算） | `502 BAD_GATEWAY` |
| 5 | `TARGET_PROTOCOL_ERROR` | C→S | 目标返回畸形 HTTP/连接在头前异常重置；或 TCP/TLS 之后的 `hyper::client::conn::http1::handshake` 超时/错误（Protocol/Internal 类，→502，不归 TCP connect timeout） | `502 BAD_GATEWAY` |
| 6 | `TARGET_FAILED_AFTER_HEADERS` | C→S | 已发送 `SSE_HEAD` 或 `RESPONSE` 首帧后目标失败/中断 | 已发头：终止下游（SSE 流异常结束 / 普通响应读取错误/不完整） |
| 7 | `DOWNSTREAM_CLOSED` | S→C | 下游 HTTP 客户端断开/取消该请求 | 客户端取消目标请求（关闭连接/丢弃响应流），不向该流再发数据；随后客户端发 `TARGET_RESULT(outcome=cancelled)` |
| 8 | `INTERNAL` | 双向 | 内部错误/无法分类 | `502 BAD_GATEWAY`（若已发头则终止下游） |
| 9 | `CLIENT_SHUTDOWN` | C→S | 客户端进程即将退出/连接被主动关闭 | `502 BAD_GATEWAY`（若已发头则终止下游） |
| 10 | `REQUEST_INVALID` | C→S | 客户端无法解析/处理该 REQUEST（非预期） | `502 BAD_GATEWAY` |

规则：
- 每个流最多发送一次 `ABORT`（按方向）；发送后该方向不再为改流发送 `RESPONSE/SSE_*`（`TARGET_RESULT` 仍必须发送一次，见 §6.6）。
- 客户端在"已发响应头前"失败：必须发送 `ABORT(code)`（1–5、8、10），不得发送 `RESPONSE/SSE_HEAD`；随后发送 `TARGET_RESULT`。
- 客户端在"已发响应头后"失败：必须发送 `ABORT(6)`，随后 `TARGET_RESULT(outcome=aborted_after_headers)`；服务端终止下游流，不再发送 `WINDOW_UPDATE`。
- 服务端下游断开：服务端发送 `ABORT(DOWNSTREAM_CLOSED)`（仅一次）并清理本地流；客户端收到后取消目标请求（drop 响应体/连接），发送 `TARGET_RESULT(outcome=cancelled)`，随后移除该流。之后来自客户端的迟到帧（`RESPONSE/SSE_CHUNK/ABORT/TARGET_RESULT`）按未知/已关闭流忽略（`WINDOW_UPDATE` 迟到忽略）。
- 客户端收到服务端 `ABORT(8)`/`ABORT(9)`：同取消处理并结束本地流。
- 服务端收到未知 `streamId` 的 `ABORT`：忽略（可能流刚刚关闭）。

### 6.6 `TARGET_RESULT`（`0x08`，C→S，每请求恰一次）

```
u16   status          // 目标最终状态码；未获得目标响应头时为 0
u8    outcome         // 0=completed(normal 完整响应) 1=sse_completed 2=failed_before_headers 3=aborted_after_headers 4=cancelled_by_downstream
u8    errorKind       // 0=none 1=unreachable 2=connect_timeout 3=response_timeout 4=tls 5=protocol 6=internal 7=client_shutdown
u64   requestBytes    // 发往目标的请求体字节数
u64   responseBytes   // 目标响应体已发送字节数（SSE 为事件字节总和；失败时为已发送部分）
u32   sseEvents       // 客户端发出的 SSE_CHUNK 帧数（非 SSE 为 0）
u64   sseBytes        // SSE_CHUNK 字节总和（非 SSE 为 0）
u64   durationMs      // 目标侧耗时（毫秒）：普通=连接到完整读完响应体；SSE=流结束/中止；失败=到失败
```
固定编码 40 字节（2+1+1+8+8+4+8+8）。`flags=0`；`streamId=requestId`。
- 客户端在流结束（正常/失败/取消/被取消）后必须发送一次；随后可释放该流状态。
- 服务端用它更新 `target.*` 指标（`target.responseBytes`、`target.sseEvents`、`target.sseBytes`、`target.failures`、`target.<status class>`、`latency.target`/`duration.targetSse` 等），并在 `target.inFlight` 中 -1（与 `REQUEST` 发送时 +1 对应）。未知/迟到 `TARGET_RESULT`（流已清理）忽略并计调试日志，不视为协议错误。
- `status=0` 表示没有目标响应头到达；`outcome=4`（取消）不计 `target.failures`；`outcome=2/3` 计 `target.failures` 与 `errors[target]`。字段一致性：`outcome=1` 时 `sseEvents` ≥1（若目标 0 字节则 SSE_CHUNK 可为 0、`SSE_END` 仍可正常结束，此时 `sseEvents=0` 允许）；`errorKind` 与失败的 `ABORT` code 对应（1→1，2→2，3→3，4→4，5→5，8→6，9→7，取消→0）。

### 6.7 `WINDOW_UPDATE`（`0x09`，v1 仅 S→C）

```
u32 increment     // 必须 > 0；归还该流客户端→服务端方向的发送信用字节数
```
- `streamId=requestId`；`flags=0`；`length=4`。v1 客户端只接收（若收到 `streamId` 已关闭/未知：忽略）；协议保留 C→S 方向（服务端应忽略，v1 客户端不得发送）。
- `increment` 不得超过对应流已消耗信用；客户端维护 `credit`：`credit += increment`；`credit` 不得超过 u32 范围（实现用 u64 保存并在超过 2^32-1 时协议错误——正常不会发生，因服务端只在收到数据后归还）。
- 服务端在成功接收/交付一个流控计费帧后归还对应 `payload.length`（可合并多个帧的归还量，但必须及时；见 §8.3）。流终止后无需再归还/发送。

---

## 7. 流与请求生命周期

### 7.1 `requestId` 分配

- 仅服务端分配与发起：每隧道连接独立 `AtomicU32` 从 `1` 开始，每次 `REQUEST` 取下一个值并 `+1`；值 `0` 保留给连接级；超过 `2^31-1` 后回绕到 `1`（仅可复用当前不在活跃集合中的 ID；若回绕后仍冲突 → 关闭该隧道连接并记录 `dispatch` 错误；实际不可达）。
- 客户端不得主动发起请求流；收到 `REQUEST` 时该 `requestId` 必须不在活跃集合（重复 → 协议错误/`ABORT(INTERNAL)`）；客户端按 `requestId` 维护活跃流表，直到发送 `TARGET_RESULT` 或连接关闭。
- 服务端为每个活跃请求维护状态：`AwaitingHead | BufferingNormal | Streaming | Done`；流结束（正常/错误/取消）后移除并释放并发名额。

### 7.2 普通请求（成功）

```
服务端                                        客户端
  │ REQUEST(id=7, method,rawTarget,headers,body) ─────▶│  完整缓冲；调用目标（一次）
  │                                                    │◀── 目标 200 + headers + body（普通响应）
  │◀── RESPONSE(id=7, first: status,headers,chunk) ────│  首帧（无 END_STREAM 表示还有体）
  │─── WINDOW_UPDATE(id=7, len(first)) ───────────────▶│  信用归还
  │◀── RESPONSE(id=7, chunk) ───────────────────────────│  后续帧（若有）
  │─── WINDOW_UPDATE(id=7, len(chunk)) ───────────────▶│
  │◀── RESPONSE(id=7, chunk, END_STREAM) ──────────────│  末帧
  │─── WINDOW_UPDATE(id=7, len(last)) ────────────────▶│
  │◀── TARGET_RESULT(id=7, status=200, outcome=0, …) ──│  恰一次
  │  服务端收齐后：写下游响应（过滤头/重算 CL）、completed+1 │
```
（单帧响应即首帧带 `END_STREAM`；无后续帧。）

### 7.3 SSE 请求（成功）

```
  │ REQUEST(id=9, …) ─────────────────────────────────▶│  调目标；目标返回 200 Content-Type: text/event-stream
  │◀── SSE_HEAD(id=9, status=200, headers) ────────────│  服务端立刻写下游头并 flush；started+1
  │◀── SSE_CHUNK(id=9, bytes) ─────────────────────────│  信用足够才发；服务端收到后写下游并 flush，event+1
  │─── WINDOW_UPDATE(id=9, len(chunk)) ───────────────▶│  服务端每次交付 chunk 后归还
  │◀── SSE_CHUNK(id=9, bytes) … ───────────────────────│
  │◀── SSE_END(id=9) ──────────────────────────────────│  正常结束；服务端 completed+1、requests.completed+1
  │◀── TARGET_RESULT(id=9, status=200, outcome=1, sseEvents, sseBytes, responseBytes, durationMs) ──│
```
- 若某时刻发送信用为 0：客户端该流发送任务等待 `WINDOW_UPDATE`（`Notify`）；其他流/心跳/读循环不受影响。服务端下游不读取导致不发 `WINDOW_UPDATE`，从而背压到客户端该流任务（内存有界）。
- `WINDOW_UPDATE` 的发出时机：服务端在"把该数据块交给下游 HTTP 写出路径"后（SSE：`Body` stream 的 chunk 被 hyper 取走/写出；普通：完整收下 `RESPONSE` 帧并交给缓冲后）。不得在仅收到但尚未处理时无限预支；因每流有界队列+总信用 1 MiB，内存上限受控。

### 7.4 失败/取消序列

| 场景 | 序列 |
|---|---|
| 目标连接被拒（响应头前） | C 发 `ABORT(id, 1, "...")` → C 发 `TARGET_RESULT(id, status=0, outcome=2, errorKind=1)`；S 映射下游 502 JSON；S 清理流；C 清理流 |
| 目标连接超时/响应头超时 | C 发 `ABORT(id, 2或3)` → `TARGET_RESULT(outcome=2, errorKind=2或3)`；S 映射 504 |
| 目标 TLS 校验失败 | C 发 `ABORT(id, 4)` → TARGET_RESULT(failed, errorKind=4)；S 映射 502 |
| 普通响应中途目标断开 | C 已发 `RESPONSE` 首帧（可能未 END）→ C 发 `ABORT(id, 6)` → `TARGET_RESULT(outcome=3, errorKind=5/3,…, status 保留)`；S 终止下游（未写完的响应体读取错误/连接关闭） |
| SSE 中途目标断开 | C 已发 `SSE_HEAD`/若干 `SSE_CHUNK` → C 发 `ABORT(id, 6)` → `TARGET_RESULT(outcome=3, status, responseBytes=已发字节, sseBytes=已发字节)`；S 终止下游流；`sse.streams.aborted+1`、`requests.failed+1` |
| 下游断开（SSE/普通未完成） | S 发 `ABORT(id, 7, "downstream closed")` → S 清理本地流、计 failed/aborted；C 收到后取消目标（关闭连接）、发 `TARGET_RESULT(outcome=4, status=0, errorKind=0, responseBytes=已发, sseBytes=已发)`，清理流；S 收到忽略（流已清理） |
| 客户端进程退出/被杀 | 连接断开；S 所有未完成流失败（未发头→502；已发头→终止下游）；会话移除、connectedClients-1、实例继续 running |
| 服务端 stop/连接关闭 | 隧道关闭；C 按可重试断开处理（重连退避）；S 实例停止流程见 architecture §8.4 |
| 协议错误（超长/未知类型/非法字段） | 检测方记录日志/指标、关闭连接；可尽力先发 `ABORT(INTERNAL)`（若帧头仍可解析且流已知），不保证；不得继续解析后续字节 |

### 7.5 未知/迟到帧

- 未知 `type`、保留 flags 非 0、`length` 超限、`streamId=0` 的非控制帧、控制帧带非 0 streamId → 协议错误，关闭连接。
- 已关闭/未知流的迟到 `RESPONSE/SSE_*/ABORT/TARGET_RESULT/WINDOW_UPDATE`：服务端忽略（不关闭连接；记录 debug 计数可选）；客户端收到未知流 `WINDOW_UPDATE/ABORT` 忽略。唯一例外：对活跃流出现"第二个 `REQUEST` 同 ID" → 协议错误。

---

## 8. 流控（每流信用窗口）

### 8.1 计费范围与参数

- **仅客户端→服务端方向的 `RESPONSE`（`0x02`）与 `SSE_CHUNK`（`0x04`）** 的 `payload.length` 计费。其他帧（`SSE_HEAD/SSE_END/ABORT/TARGET_RESULT/HEARTBEAT/WINDOW_UPDATE`）与 `REQUEST` 不计费。
- 每条流（每个 `requestId`）建立时初始发送信用 `credit = initialStreamWindowBytes = 1,048,576`（1 MiB，AUTH_OK 下发）。
- 客户端**在发送任何计费帧之前**必须保证 `credit >= payload.length`；否则等待（对该流 `Notify`），不得先发后补。发送后 `credit -= payload.length`。
- 客户端发送的计费帧载荷分块：`SSE_CHUNK` 1..=65,536 字节；`RESPONSE` 首帧 ≤196,608 字节（headers 编码 ≤65,535 + 首段体 ≤65,536 + status 2），后续 ≤65,536 字节；首帧 headers+body 超过剩余信用时，拆成"首帧仅 headers（body 0，不带 END）"+ 后续 body 帧（需等待信用）；空响应体则首帧带 `END_STREAM`。
- 服务端收到计费帧时保证该流已消耗信用（`outstanding = sent - credited`）不会超过窗口；若客户端违反（收到超出窗口的帧）→ 视为协议错误，关闭连接（防御性；正常客户端不会）。

### 8.2 归还规则（服务端 → `WINDOW_UPDATE`）

服务端在以下时机为对应流发送 `WINDOW_UPDATE(increment = 该帧 payload.length)`（可把同一流多个连续帧合并为一次 `increment` 总和；但**必须在相应数据被交付/消费后**）：

| 方向/模式 | 归还时机 |
|---|---|
| `SSE_CHUNK` | chunk 被交给下游 HTTP 响应流并写出（`Body::poll_frame` 返回 `Ready(Some(chunk))` 前后——固定：在产出下一 chunk 的 poll 前归还上一 chunk；实现可在每个 chunk 产出时就发送，hyper 的背压保证不会无限预取；最迟在下一 `poll_next` 返回 `Ready(None)` 前归还该流全部剩余已收 chunk 的信用） |
| `RESPONSE` 首帧/后续帧 | 服务端收到该帧并成功放入该流缓冲后即归还（普通响应为整包收集，不存在下游慢消费背压传播到流；窗口只需保证单流未归还字节不超过 1 MiB 以便及时归还）；或收齐 `END_STREAM` 后一次性归还累计。实现固定为：每收到一个 `RESPONSE` 帧校验后立即发送对应 `WINDOW_UPDATE`（因此大响应的 `RESPONSE` 帧流水线式持续流动） |
| 流结束（SSE_END/ABORT/失败） | 不再归还；客户端释放该流信用状态 |

- 归还 `increment` 必须 >0；`u32` 累加不溢出（单流未归还量 ≤ 1 MiB，远离 2^32）。
- 客户端收到 `WINDOW_UPDATE(streamId, inc)`：若流活跃则 `credit += inc`（断言 `credit ≤ 初始窗口 + 未归还上限`；超过 2^32-1 或明显异常 → 协议错误）；唤醒该流发送任务；若流已关闭则忽略。

### 8.3 背压与内存上界（规范）

- 客户端：每流发送任务只在有信用时取下一块（目标响应体）并发送；信用耗尽即停等，不读取/不缓冲更多目标数据（目标连接侧的背压由 hyper/内核窗口传导，或允许少量预读常量）。连接读循环（处理 REQUEST/WINDOW_UPDATE/HEARTBEAT/ABORT）与写任务独立，不被该流等待阻塞。**SSE 合并（v1 实现定稿，SE t64）**：客户端可把**已立即就绪**的后续目标 Data 帧合并为 ≤`maxChunkBytes` 的 `SSE_CHUNK`（不等待定时器、不增加事件时延；孤立/慢速事件立即发送）；`sse.events` 与 `TARGET_RESULT.sseEvents` 均按实际发送的 `SSE_CHUNK` 帧数计；客户端 SHOULD 合并已就绪小帧以避免产生大量交替长度的微小帧。
- 服务端（**v1 实现定稿，SE t64**）：每流接收分两类，均有硬上界，**读循环绝不等待下游 socket 写、不 await writer 有界队列**。① `SSE_CHUNK` 进入每流 `SseQueue`：连续 `BytesMut` 载荷缓冲字节数 = `outstanding_bytes`，严格 ≤ `initialStreamWindowBytes`（1 MiB；超窗即协议错误关闭连接）；原始帧长度用 RLE 段 `SseRun{len:u32,count:u32}`（8B/段）记录在 `VecDeque`，**段数硬上限 65,536（元数据 ≤512 KiB）**，超过即按协议错误关闭连接；每流 SSE 待消费内存上界约 **1 MiB 载荷 + 512 KiB 元数据（与事件个数无关）**（1B×1,048,576 帧仅 1 段）。消费时按原始帧边界 `split_to(len).freeze()` 零拷贝逐帧交付（一帧 = 一 chunk = 一个 sse event），每交付一帧归还等长信用。② 普通 `RESPONSE` 帧（及 `SSE_HEAD`/终态）经每流内存 mpsc 交付 `request_inner`/`TunnelChunkStream`；普通响应为 Buffered 整包收集，响应体无 1 MiB 承诺、内存与响应体大小同阶（由代理并发/请求体上限等约束），`RESPONSE` 校验后同步入队并立即累计信用；reader 不做任何 await。③ `WINDOW_UPDATE` 不占 writer 的 256 帧有界写队列：reader/流消费者只把增量累计到每流 `pending_credits`（纯内存 + Notify）；writer 在可写时（每轮写帧前后及被 Notify 唤醒时）按流合并为一条 `WINDOW_UPDATE` 直接写出。writer 写/编码失败只记 `tunnel.send` 一次并关闭连接；reader 观察到取消/关闭后静默退出，不误记 `tunnel.receive`。慢下游 → 少发/不发 `WINDOW_UPDATE` → 客户端停等该流 → 其他流继续。
- 由此同时满足：`maxConcurrentRequests` 个在途流、每流未归还 SSE 载荷 ≤1 MiB、RLE 元数据 ≤512 KiB → 服务端每流隧道侧 SSE 缓冲上界约 1.5 MiB（按默认 1024 理论 ~1.5 GiB 上界，但实际只有活跃发送的流占用；实现可按需把初始窗口调小到 256 KiB——`initialStreamWindowBytes` 在 AUTH_OK 中固定下发值，v1 规范值 1 MiB，可通过版本升级调整）；普通 Buffered `RESPONSE` 的响应体内存与响应体大小同阶（不经 1 MiB 窗口计费，应由代理并发/请求体上限与目标侧实际响应规模约束）。请求方向：每请求 `REQUEST` 单帧 ≤ `maxRequestBodyBytes+64KiB`，由入口并发上限与单请求上限共同约束。

### 8.4 伪代码（客户端发送循环，单流）

```
async fn send_sse_chunk(stream, bytes):            # bytes.len() in 1..=65536
    loop:
        wait_for(stream.credit >= bytes.len())     # Notify, 可被取消/连接关闭打断
        if stream.cancelled: return Cancelled
        stream.credit -= bytes.len()
        send_frame(SSE_CHUNK, stream.id, bytes)    # 经连接写通道（有界）
        break
# 收到 WINDOW_UPDATE(id, inc):  # 读循环处理
#     if let Some(s) = streams.get(id): s.credit += inc; s.notify.notify_waiters()
```

---

## 9. 压缩

- 认证成功后，服务端→客户端与客户端→服务端**各自**一条连续的 zstd 流（RFC 8878）。每条方向的编码器使用 AUTH_OK 中的 `compressionLevel`（1–22）；解码端不依赖/不校验 level。
- 帧边界：每写完一个完整 HPX3 帧（10 字节头+payload）到 zstd 编码器后，必须执行 **flush（同步刷新，不结束 zstd 帧）**并把已产出的压缩字节写入 TLS 并 flush socket；保证接收端可立即解码出该帧，不因压缩批处理延迟 SSE。
- 接收端必须使用**流式增量解码**：zstd 解码器在收到足够字节后立即产出未压缩字节，不得等待流/帧结束；然后按 HPX3 帧头+payload 组帧。TLS 读取分块大小与 zstd 输出块大小无关，不得假设"一次 TLS read = 一个 HPX3 帧"。
- 每条连接的两条 zstd 流生命周期 = 连接生命周期（认证后到连接关闭）；v1 **不做**连接内改变压缩级别/重开 zstd 帧（K-07）。改变实例 `compressionLevel` 后，新建立的隧道连接使用新值（AUTH_OK），既有连接保持建连时级别直至断开；实例 stop/客户端重连后自然升级。**t123/t125 CR 澄清：单独修改 `compressionLevel` 不触发服务端断连，既有连接/在途 SSE/大响应不受影响；只有新建连接或由于其它允许原因（stop/start、令牌、4 个请求级 AUTH_OK 字段变化等）断开后重连的连接才采用新压缩级别。**
- 连接关闭时可直接关闭 TLS（无需优雅结束 zstd 帧）；接收端遇到 EOF 时丢弃未完整帧并结束。
- 实现要求：每帧 flush 的延迟/吞吐必须通过 SSE 时序测试（目标事件 1 发出后 ≤1s 下游可读）与大响应完整性测试（8 MiB 随机体 SHA-256 一致）。若 `async-compression` 的 flush 语义不满足，改用 `zstd` crate 专用编解码线程（见 architecture §15 风险）。
- 原始字节/压缩后字节统计：`tunnel.payloadOut/In` 为各HPX3帧 payload 长度之和（心跳 0）；`tunnel.bytesOut/In` 为 zstd 编码器写入/读取 TLS 的实际（压缩后）字节数（由字节计数包装器统计）；`tunnel.packetsOut/In` 为帧数（含控制/心跳）。压缩率 = `bytes / payload`（payload=0 时实现定义，可省略/显示 `-`）。

---

## 10. 超时与心跳

| 计时 | 位置 | 默认/来源 | 触发动作 |
|---|---|---|---|
| TCP 连接超时（客户端→服务端） | 客户端 | 10s（可固定常量） | 连接失败 → 退避重试 |
| TLS 握手超时（服务端接受） | 服务端监听层 | 10s（固定） | 关闭该 TCP；不计入 connectedClients；日志 warn |
| 预认证首帧超时 | 服务端 `accept_tunnel` | 10s | 关闭连接（不发送 REJECT） |
| 预认证帧长度/格式 | 服务端 | 见 §4.1 | `SERVER_REJECT(PROTOCOL_ERROR)` 或直接关闭 |
| 心跳发送周期 | 双方 | 空闲时按 `[0.5,1.5] × heartbeatIntervalSeconds`（AUTH_OK；实例默认 30；随机相位；连接级，仅新建/重连后连接采用，热改单独变化不断连）随机调度发送 | 仅空闲（最近一个间隔内本端未发送任何帧）时发送 `HEARTBEAT` |
| 对端死亡判定 | 双方 | `3 × heartbeatIntervalSeconds` 无任何入站帧（+ 调度宽限） | 关闭连接；服务端移除客户端/流失败；客户端进入重连 |
| TLS 握手超时（客户端→服务端） | 客户端 | 10s（固定） | 连接失败 → 重试 |
| 目标 TCP 建连超时 | 客户端转发器 | `targetConnectTimeoutMs`（AUTH_OK；默认 10000；与后续 TLS 握手共享同一总预算/deadline，从开始连接计） | **TCP 尚未 established** 即耗尽预算 → `ABORT(TARGET_CONNECT_TIMEOUT)`(2) → **`504 GATEWAY_TIMEOUT`** |
| 目标 TCP 建连失败（非超时） | 客户端转发器 | 同上预算；端口无监听/TCP RST/拒绝、DNS 解析失败、网络不可达（`connect` 返回错误） | `ABORT(TARGET_UNREACHABLE)`(1) → **`502 BAD_GATEWAY`** |
| 目标 TLS 握手超时/失败/证书失败 | 客户端转发器 | **TCP 已 established 后**，TLS 握手共享 `targetConnectTimeoutMs` 的剩余预算（同一 deadline，不新增预算）；含 https→明文/挂起 TCP 无 ServerHello、证书链/主机名校验失败、TLS alert、握手 EOF/IO 错误 | `ABORT(TARGET_TLS_ERROR)`(4) → **`502 BAD_GATEWAY`**（不得归为 `TARGET_CONNECT_TIMEOUT`/504；默认 10000ms 的 https→明文约 10s 返回 502，配置 1000ms 约 1.0–1.2s 返回 502；不挂起） |
| 目标 HTTP/1 客户端握手超时/错误 | 客户端转发器 | TCP/TLS 之后的 `hyper::client::conn::http1::handshake` 阶段 | 归 `Protocol`/内部错误 → `ABORT(TARGET_PROTOCOL_ERROR)`(5) 或 `ABORT(INTERNAL)`(8) → **`502 BAD_GATEWAY`**（不归 TCP connect timeout） |
| 目标响应头超时 | 客户端转发器 | `targetResponseHeaderTimeoutMs`（AUTH_OK；默认 60000；从请求发送起等响应头，独立于 connect 预算） | 超时 → `ABORT(TARGET_RESPONSE_TIMEOUT)`(3) → **`504 GATEWAY_TIMEOUT`** |
| 目标总期限（预算） | — | TCP connect + TLS handshake 共享 `targetConnectTimeoutMs`（同一 deadline，从开始连接计，合计不超该值）；TLS 只用剩余预算；响应头超时另按 `targetResponseHeaderTimeoutMs` | 按失败阶段分类（见上）：TCP 超时→504；TCP 失败（非超时）→502；TLS 握手超时/失败→502；HTTP/1 client handshake→502；响应头超时→504 |
| 下游 SSE 总时长 | 无限制 | 响应头到达后不设总超时（仅心跳/下游断开/连接关闭终止） | — |
| 服务端在途宽限（stop） | 服务端 `finish_stop` | 3s | 强制终止剩余流并关闭隧道 |

- 心跳/超时任务使用 `tokio::time::interval`/`sleep_until`；系统时间跳变不影响（单调时钟）。
- `heartbeatIntervalSeconds` 在连接生命周期内固定为 AUTH_OK 值（v1 不中途改）；新连接取实例最新值。**t123/t125 CR 澄清：单独修改 `heartbeatIntervalSeconds` 不触发断连，仅新连接采用新值。**
- **请求级 AUTH_OK 字段热变更（t123/t125 CR 澄清）**：`targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes` 仍为请求级热字段；运行中 PATCH **实际改变**其一时，服务端**应主动关闭（本实现必须；否则既有连接无法取得新 AUTH_OK）**该实例既有隧道，客户端按既有自动重连（首等 1s）取得新 `SERVER_AUTH_OK` 后以新值处理新请求（≤2s；wire/version=3 不变；触发集合恰为这 4 个字段实际值变化 + 既有令牌机制；no-op 不触发；重连窗口新请求可能 503、旧在途请求按断连/不重试终止；错误分类见 §6.5 与上表）。`compressionLevel`/`heartbeatIntervalSeconds` 不在该断连触发集合内。

---

## 11. 安全与健壮性要求

1. **机密性**：所有帧（含令牌）仅在 TLS 1.2/1.3 内传输；客户端默认校验服务端证书+主机名；`--insecure` 仅显式启用并告警。
2. **认证**：令牌常量时间比较；长度约束（16..=128）；拒绝后立即关闭；一个令牌只属于一个实例；令牌轮换后旧连接被服务端主动关闭（架构 §8.5）。
3. **长度炸弹**：任何 `length` 在分配前按本规范上限校验；`bstr` 长度 ≤65535；`headers` 条数/名称/值数量有上限；zstd 解压后流仍需逐帧校验；zstd 解压比炸弹：按帧上限+业务限额约束，接收缓冲有界（窗口）；若解压输出异常庞大而没有合法帧 → 帧校验失败关闭。
4. **未知/非法输入**：未知 type、保留 flags、非法 streamId、重复活跃 REQUEST、长度不匹配、非法 UTF-8（`str` 字段）、非 `CLIENT_HELLO` 首帧 → 协议错误并关闭连接；不得 panic/越界/无限循环。所有解析函数对截断输入返回错误（`httpx-proto` 单测覆盖）。
5. **不泄露**：`SERVER_REJECT.message`/`ABORT.message`/日志不含令牌、请求体、Authorization/Cookie。客户端日志的 token 只允许脱敏指纹。
6. **不重放/不重试**：服务端不自动重发 REQUEST；客户端每个 REQUEST 最多一次目标请求。
7. **资源隔离**：每连接 reader/writer/heartbeat/每流任务；连接关闭时取消全部子任务；服务端每实例最多连接数不设独立上限（由 `maxConcurrentRequests` + 内存窗口约束；可另行运维限流，不在首版配置）。

---

## 12. 版本演进与兼容

- 版本由 `magic "HPX3"` + `version=3` 标识；`protocol version` 与文档大版本对应。任何不兼容的帧布局/语义变更必须递增 version 与 magic（例如未来 `HPX4`）。
- 新增可选帧类型/字段属于破坏性变更（旧端遇未知 type 会关闭连接），因此 v1 不预留未知类型忽略规则；扩展须通过版本升级或在本版本内提前定义的 flags（v1 保留 flags 位不得使用）。
- v1 明确不实现：连接内压缩级别切换、server push/双向请求、WebSocket/Upgrade、多目标路由、mTLS、QUIC、明文 TCP 隧道。
- 与旧 Java v2：新服务端对旧 `HPX2` 握手（明文 `HPX2` 8 字节）在 TLS 之上按帧头解析会失败（type/length 非 `0x20` 或 magic 不匹配）→ 关闭连接；不影响实例与其他客户端。客户端不尝试 v2 握手。

---

## 13. 帧指标与类型名映射（供实现/测试）

| HPX3 type | 指标 by-type 键（`packetsOutByType/packetsInByType`） | 说明 |
|---|---|---|
| 0x01 | `REQUEST` | 服务端出、客户端入 |
| 0x02 | `RESPONSE` | 客户端出、服务端入（按帧计数；大响应多帧计多次） |
| 0x03 / 0x04 / 0x05 | `SSE_HEAD` / `SSE_CHUNK` / `SSE_END` | 客户端出、服务端入 |
| 0x06 | `HEARTBEAT` | 双向 |
| 0x07 | `ABORT` | 双向 |
| 0x08 | `TARGET_RESULT` | 客户端出、服务端入 |
| 0x09 | `WINDOW_UPDATE` | 服务端出、客户端入 |
| 0x20/0x21/0x22 | `AUTH`（预认证不计入隧道 by-type；仅诊断日志） | 不进入 `tunnel.packets*` 计数（未认证成功前的连接不计 opens） |

> 快照 `tunnel.packetsOutByType/packetsInByType` 至少包含 `REQUEST, RESPONSE, SSE_HEAD, SSE_CHUNK, SSE_END, HEARTBEAT` 六个键（requirements §6.6/R-104），实现追加 `ABORT, TARGET_RESULT, WINDOW_UPDATE` 键。

---

## 14. 测试向量与验收提示（摘要）

- **帧头/消息编解码**（`httpx-proto` 单测）：为 §5.1/§5.2/§5.3/§6.1/§6.2/§6.3/§6.5/§6.6/§6.7 各构造至少 1 个 encode→decode golden 向量（十六进制），并验证截断、超长、非法 type、未知 flags、多余字节全部报错。
- **认证**：错误/空/其他实例令牌 → `SERVER_REJECT(AUTH_FAILED)` 且未进入 zstd；客户端退出码 2；正确令牌 → `AUTH_OK` 后 `[0.5,1.5] × heartbeatIntervalSeconds` 内可发/收 HEARTBEAT（首个相位随机）。
- **复用/保真**：单连接并发 30 个 REQUEST 乱序 RESPONSE；8 MiB 响应分多帧 `RESPONSE` + WINDOW_UPDATE 流水线；请求 `rawTarget` 原样送达目标。
- **SSE 时序**：`SSE_HEAD` 后首个 `SSE_CHUNK` 在目标写出后 ≤1s 到下游；事件字节顺序一致；`SSE_END` 正常结束。
- **流控**：服务端下游暂停读取某 SSE 流（不消费 chunk）→ 客户端该流信用在约 1 MiB 后耗尽停止发送；同连接另一流普通请求仍完成；恢复读取后信用归还、流继续；总发送未归还 ≤1 MiB。
- **取消/断连**：下游断开 → 服务端发 `ABORT(7)`、客户端目标连接被关闭并回报 `TARGET_RESULT(4)`；强杀客户端 → 服务端未完成流 502/终止、实例保持监听；新客户端认证后新请求成功。
- **心跳**：`heartbeatIntervalSeconds=1`，半开静默 → 双方约 3×1+容差秒判定断开（发送间隔随机 `[0.5,1.5]s`、空闲才发、最大相邻心跳间隔约 2×base < 3×base）；服务端 `connectedClients` 归零、实例仍 running。
- **健壮性**：预认证发送 `0x01`/超长 length（如 0xFFFFFFFF，服务端不得分配）→ 服务端发送 REJECT/关闭且进程存活；认证后发送未知 type/超长 length → 关闭该隧道、其他连接/实例正常。

---

*HPX3 v1.0 冻结。任何帧布局/语义变更须按 `requirements.md` §8 变更并递增协议版本。t125 文档 CR（2026-12-21，依 SE t123 裁定）仅澄清连接级 AUTH_OK 快照下的服务端主动断连重连与目标错误阶段分类，不改变帧布局/字段/版本；HPX3 wire/version=3 保持不变。*