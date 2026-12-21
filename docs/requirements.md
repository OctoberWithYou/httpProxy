# httpProxy Rust 重写 + Next.js 管理台 —— 产品需求与验收口径基线

| 项目 | 内容 |
|---|---|
| 文档 ID | `REQ-HTTPPROXY-RUST-ADMIN` |
| 版本 | v1.1（2026-12-21 增补 R-161 / JD-01…JD-05 Java 差分 E2E 最终验收强制门禁；R-01…R-160 语义未变） |
| 归属 / 作者 | SE（架构负责人） |
| 任务 | `t1` — 冻结产品需求与验收口径（attempt 1） |
| 适用工程 | `D:\proxy\new`（下称 `new/`）；`D:\proxy\origin`（下称 `origin/`）仅作只读行为参照 |
| 读者 | TSE、qa-auth、qa-proxy、backend-core、backend-control、frontend、项目经理 |
| 规范性 | 本文件是需求与验收口径的**唯一基线**。`architecture.md`、`protocol.md`、`api-contract.md`、`config.md`、`test-plan.md` 只能细化本文件，不得静默改变语义；如冲突，以本文件为准，并按 §8 走变更记录。 |

> **基线冻结声明**：本文件中的每条规则都带唯一编号 `R-01 … R-160`，并标注阶段（首版 / 后续 / 非目标）、优先级（P0 / P1 / P2）、来源（已确认 / SE 推导 / SE 建议）。所有"首版"条目都是可测试的验收契约；测试人员可直接据编号建立"需求—用例"追踪矩阵。`origin/` 在本任务中未被修改（验证见 §10.3）。

---

## 1. 依据与现状基线

### 1.1 本轮用户需求的原始要点（已确认）

来自团队目标原文（逐项拆解，后文对应编号）：

1. 在 `D:\proxy\new` 用 Rust 重写 httpProxy（**服务端 + 无界面客户端**），并新增 **Next.js 管理前端**；
2. **公网 HTTPS 登录**（默认 `admin/Liang12123`）；
3. **按 IP 递增封禁**并**持久化、热加载**；
4. **服务端配置全量可管**；
5. **代理 / 隧道实例启停**；
6. **客户端断连后实例不退出并等待新客户端**；
7. **metrics / 日志 / 审计展示**；
8. `origin/` 只读；SE 负责架构与模块边界，后端数据面 / 控制面与前端分离；TSE 与两名测试负责详尽测试；PM 只做全局把控、进度管理和每 15 分钟简报。

### 1.2 origin 现有 Java 行为摘要（只读通读结论）

| 主题 | origin 现状（证据文件位于 `origin/src/main/java/com/httpproxy/`） | 新基线如何处理 |
|---|---|---|
| 进程入口 | `HttpProxyApplication`：`server [httpsPort tcpPort]`（默认 443/8443），`client proxyIp[:port] [schema host port]`；端口非法回退默认 | 重写为服务端/客户端两个 Rust 二进制；CLI 见 R-07、R-52 |
| 代理入口 | `HttpServerProxy`：JDK `HttpsServer` 监听 HTTPS 端口；等待首个隧道连接（`Single.waitTcpConnect()`）后才开始 accept | 每个实例独立 `proxyPort`；**启动不等待客户端**（R-39） |
| 隧道 | `Server`：TLS TCP 8443，仅保存**单个**全局 `SocketProtocol`；首个客户端登记后主线程挂起；心跳 30s；握手超时 10s | 每实例独立 `tunnelPort`；多客户端、断连不退实例（R-62…R-64） |
| 线缆协议 | v2：8 字节明文握手 `HPX2`（version=1, compression=1 zstd）+ 双向持续 zstd 流 + 二进制帧（REQUEST/RESPONSE/SSE_HEAD/SSE_CHUNK/SSE_END/HEARTBEAT）；LEB128 varint；帧 payload 无上限校验 | 新协议由 `protocol.md` 固定；**不兼容旧 v2**（R-145） |
| 请求转发 | `ForwardRequestHandler`：白名单 → 自增 sessionId → 读完整请求体 → 隧道 → 回调按 sessionId 回写；SSE 头/块/结束多包；普通响应整包 | 语义保留并补齐错误映射、并发、断连（R-66…R-85） |
| 客户端 | `Client`：TLS 连接无条件信任服务端证书（自签场景）；读写循环 + 缓存线程池；CLI 携带 `schema host port` 目标 | 客户端无界面；目标改为**实例级服务端配置**（R-56）；TLS 校验可配（R-53） |
| 目标转发 | `HttpClientProxy`：`schema://targetHost:targetPort + path`；过滤请求/响应 hop-by-hop 头；`Content-Type` 含 `text/event-stream` 走 SSE 流；普通响应整包缓冲；失败回调 500 空响应；HEAD/CONNECT/TRACE 无体，未知方法抛错 | 单目标语义保留；失败映射为 502/504；CONNECT 不支持（R-68/R-82） |
| IP 白名单 | `IpWhitelist`：`ip-whitelist.txt` 每 10s 轮询；单 IP/CIDR、逗号/换行、`#` 注释；为空/不存在放行全部；非法配置保留旧规则；启动缺文件建模板；运行中删除保留当前规则；拒绝返回 403 `Forbidden: IP not allowed` | 变为实例级配置、前端可管、≤2s 热生效（R-83、R-93） |
| 压缩级别 | `CompressionConfig` + `SocketProtocol`：`compression-level.txt`，1–22，代码默认 12、模板 `level=22`；窗口 ≤12→512KB、13–15→1MB、16–18→2MB、19–22→4MB；10s 轮询；活动隧道在 zstd 帧边界热切换 | 变为实例级配置（默认 12）、前端可管、热生效（R-58、R-94） |
| 证书 | 固定 `keystore.jks` / 口令 `changeit`，同时用于 HTTPS 入口与隧道 | PEM 证书/私钥可配，缺省自动生成自签（R-04） |
| 监控 | `monitor/`：1s 采样 + 10s 汇总；`metrics.log` 中文面板（概览/请求/趋势/延迟/SSE/隧道/IP TOP/路径 TOP/错误/JVM/存储）；SQLite `metrics/metrics.db` 表 `metric_samples`、`ip_usage`、`path_usage`、`error_stats`，视图 `v_requests_1m`、`v_metric_1m`，保留 7 天；JVM 系统属性 11 项 | 新服务端内置等价指标并经 API/前端展示；历史仍落 SQLite（同名表/视图，允许新增列）；配置见 §4.1（R-99…R-112） |
| 日志 | log4j2 仅控制台 INFO | 持久化 + 查询 API + 前端日志页（R-113…R-117） |
| 管理面 | **不存在**管理登录、会话、审计、实例管理、配置页 | 全部为本轮新增（R-03、R-13 组、R-34 组、R-86 组、R-118 组、R-124 组） |
| 已知缺陷（本轮必须消除） | 启动阻塞等待首个客户端；单隧道单客户端；客户端断连后收包线程异常、无法自动服务新客户端；无客户端认证；无管理面；无请求限额/超时；客户端 trust-all | 分别由 R-39、R-62、R-63/R-64、R-54、R-79/R-82、R-53 及管理面各组覆盖 |

> **关键纠正**：origin 的"HTTPS 代理"并非标准 HTTP 正向代理（不处理 `CONNECT`，不按请求 Host 路由）。它是"**HTTPS 入口 + 固定单目标转发**"：调用方把 `https://<代理地址>:<proxyPort>/<path>?<query>` 的请求经 TLS 发到入口，入口把 `path+query` 拼到实例固定目标上。本轮沿用该语义，通用 `CONNECT`/多目标路由列为非目标（R-146、R-147）。README 中 `HTTPS_PROXY` 的写法仅是背景说明，验收以本条及 R-67/R-68 为准。

### 1.3 来源标签与优先级图例

| 标签 | 含义 |
|---|---|
| **已确认** | 直接来自用户本轮需求原文或其明确必然推论（如"登录后创建/启动/停止实例"） |
| **SE 推导** | 为使已确认需求可验收、安全、可运行而必须补齐的行为（如错误码、超时、CSRF、路径布局） |
| **SE 建议** | 用户原文未提及、由 SE 裁定首版采用的取舍（如不兼容 v2、目标配置在服务端、多客户端）；见 §7 待确认项，用户/项目经理在对应工作包开工前可否决 |
| **P0** | 首版核心验收；缺失即验收失败 |
| **P1** | 首版必须具备的健壮性 / 安全 / 一致性；缺失即验收失败，但通常不阻塞主链路先行联调 |
| **P2** | 首版加分项或参考目标；不阻断首版发布，可转入后续迭代（文档中仍给出验收口径） |
| **首版 / 后续 / 非目标** | 交付阶段。"后续"与"非目标"条目仍保留 R 编号与边界验收口径，避免实现者误解范围 |

判定用语：**必须** = 强制验收；**不得** = 禁止；**允许** = 实现可自选但不违反其他条目。时间类阈值（如"≤2s"）均为从触发事件到可观察结果的端到端上限，测试按"轮询等待至上限 + 合理调度余量"判定。

---

## 2. 范围、角色与部署拓扑

### 2.1 首版范围（一句话）

一个 Rust 服务端进程在公网主机上同时提供：**HTTPS 管理入口**（登录、配置、实例管理、指标/日志/审计页面与 API，静态托管 Next.js 导出产物）以及**零到多个代理/隧道实例**；每个实例由 `proxyPort`（HTTPS 代理入口）与 `tunnelPort`（客户端 TLS 隧道监听）两端口表征，转发到服务端配置的单一目标；目标附近部署**无界面 Rust 客户端**连接指定实例的隧道端口；客户端断连不影响实例运行，实例等待并服务新客户端。

### 2.2 拓扑

```
                         公网 / 管理网
  ┌──────────────┐   HTTPS(管理入口, 默认 :9443)   ┌─────────────────────────────────────────────┐
  │ 管理员浏览器  │ ───────────────────────────────▶ │ Rust 服务端进程 (httpx-server)               │
  │ Next.js 静态页│ ◀─── /api/* JSON + 静态导出页 ─── │  ├─ 管理入口: TLS + 静态资源 + REST API       │
  └──────────────┘                                   │  ├─ 配置存储(<dataDir>/server.json, instances)│
                                                     │  ├─ 登录防护(<dataDir>/bans.json, 热加载)     │
  ┌──────────────┐  HTTPS(实例A proxyPort)           │  ├─ 指标/日志/审计存储                        │
  │ 代理调用方    │ ───────────────────────────────▶ │  └─ 实例A(proxyPort,tunnelPort,target,token)  │
  │ curl/SDK/…   │ ◀─── 状态/头/体/SSE 原样返回 ──── │      实例B(…) …                               │
  └──────────────┘                                   └───────────────┬─────────────────────────────┘
                                                                     │ TLS 隧道 (实例A tunnelPort,
                                                                     │ 令牌认证 + 多路复用 + zstd)
                                                                     ▼
                                                     ┌──────────────────────────────┐
                                                     │ 无界面客户端 (httpx-client)    │  TLS（默认校验；--tls-ca/--insecure）
                                                     │  ── 仅按服务端实例配置转发 ──▶ │──────────▶ 实例A target 服务
                                                     └──────────────────────────────┘   (HTTP/HTTPS, 单目标)
```

- 管理入口**不**套用代理实例的 IP 白名单（否则运维会被自己锁在门外）；管理入口只受登录防护（按 IP 封禁）约束（R-33）。
- 实例 A 的客户端只能服务实例 A；令牌与端口双重绑定（R-50、R-54）。

### 2.3 角色与职责边界（团队协作口径）

| 角色 | 负责 | 不负责 |
|---|---|---|
| SE | 本需求基线、`architecture.md`/`protocol.md`/`api-contract.md`/`config.md`、模块边界、关键取舍 | 代替后端/前端编码；代替 TSE/测试出验收结论 |
| backend-core | 代理数据面、隧道协议、客户端、SSE/压缩/并发/限额 | 管理 API、前端页面 |
| backend-control | 管理入口、会话与登录防护/封禁文件热加载、实例生命周期、配置、指标/日志/审计存储与 API、静态托管 | 代理数据面核心、前端页面 |
| frontend | Next.js 管理台全部页面、静态导出 | Rust 后端与隧道 |
| TSE | 测试策略、验收矩阵、自动化与最终验收结论 | 代替实现人员做设计 |
| qa-auth | 登录/封禁/配置/实例/前端功能与安全测试 | 数据面专项 |
| qa-proxy | 代理数据面/多客户端/断连重连/回归/性能 | 管理台功能专项 |
| PM | 全局把控、进度管理、每 15 分钟简报、需求变更的确认与记录 | 技术设计与实现 |

### 2.4 默认部署参数（规范性）

| 项 | 默认值 | 覆盖方式 | 说明 |
|---|---|---|---|
| 管理入口绑定地址 `adminBind` | `0.0.0.0`（公网监听） | 前端配置（重启生效）/ `--admin-bind` | 仅接受 IP 字面量或 `0.0.0.0`/`::` |
| 管理入口端口 `adminPort` | `9443` | 前端配置（重启生效）/ `--admin-port` | 仅 HTTPS；不得与任何实例端口冲突 |
| 数据目录 `dataDir` | `./data`（相对服务进程工作目录） | `--data-dir` / 环境变量 `HTTPPROXY_DATA_DIR` | 部署级，不在前端页面编辑（页面只读展示） |
| 静态导出目录 `staticDir` | `./web/out`（相对服务进程工作目录） | `--static-dir` | Next.js `output: 'export'` 产物 |
| 封禁记录文件 | `<dataDir>/bans.json` | 随 `dataDir` | 格式见 §6.5；**固定契约** |
| 指标历史库 | `<dataDir>/metrics/metrics.db` | 随 `dataDir` | SQLite；表/视图见 R-108 |
| 实例 `proxyPort` / `tunnelPort` | 无全局默认，**创建时必填** | 实例 API/前端 | 前端表单可预填 443/8443 作为输入建议，但 API 不代填 |
| 实例 `compressionLevel` | `12` | 实例配置 | 1–22 |
| 实例 `heartbeatIntervalSeconds` | `30` | 实例配置 | 1–3600 |
| 实例 `tunnelToken` | 创建时服务端生成（32 随机字节的 base64url 无填充，43 字符） | 实例配置 / rotate | 见 R-54、R-95 |
| 管理员账号 | `admin` / 初始口令 `Liang12123` | 无（首版固定） | 见 R-13、R-149 |

> CLI 覆盖规则（R-07）：同一启动参数，`--data-dir`、`--static-dir`、`--admin-bind`、`--admin-port` 仅影响**本次进程运行**，不改写已持久化的 `server.json`；`GET /api/config` 同时返回持久化的 `values` 与本次实际生效的 `effective`。未带 CLI 覆盖时，重启后以 `server.json` 为准。

---

## 3. 术语与全局约定

| 术语 | 定义 |
|---|---|
| 服务端 | 单个 Rust 进程：管理入口 + 配置/审计/日志/指标 + 所有实例（下称"服务端"） |
| 管理入口 | 服务端在 `adminBind:adminPort` 上的 HTTPS 监听，提供静态管理台与 `/api/*`（下称"管理入口"） |
| 实例 | 一组由 `id` 标识的配置及其运行态：一个 `proxyPort`、一个 `tunnelPort`、单一 `target`、令牌、限额等（下称"实例"） |
| 代理端口 `proxyPort` | 实例的 HTTPS 代理入口端口：调用方经 TLS 把请求发到这里，实例按固定目标经隧道转发 |
| 隧道端口 `tunnelPort` | 实例的 TLS 监听端口：无界面客户端连接并完成令牌认证后加入该实例的在线客户端集合 |
| 客户端 | `httpx-client`：无界面 CLI 进程，连接某个实例的隧道端口并转发该实例的请求到目标 |
| 目标 | 实例配置的 `targetScheme://targetHost:targetPort`，客户端把请求转发到这里（单目标） |
| 在线客户端 `connectedClients` | 已通过 TLS 与令牌认证、当前附着在该实例上的客户端隧道连接数 |
| 封禁记录 | 按来源 IP 维护的 `failedCount / permanent / bannedUntil / updatedAt`，持久化于 `<dataDir>/bans.json` |
| 会话 | 管理员登录后由服务端签发的服务端会话；浏览器持 HttpOnly Cookie；另发 CSRF token |
| 审计事件 | 追加写的安全/管理操作记录（登录、封禁、实例、配置等），见 R-118 组 |
| 热生效 | API 返回成功后 ≤2s 内对**新请求/新连接/新事件**生效，无需重启实例或服务端（各条另有更严时限的从其规定） |
| 重启生效 | 保存成功并落盘，响应/查询标记 `pendingRestart`，服务端重启后生效 |
| 首版 / 后续 / 非目标 | 见 §1.3 |
| 状态码约定（管理 API） | 成功 200/201/204；JSON 语法错误 400 `BAD_REQUEST`；未认证 401 `UNAUTHENTICATED`；CSRF 失败 403 `CSRF_INVALID`；不存在 404 `NOT_FOUND`；冲突 409（`PORT_CONFLICT`/`PORT_IN_USE`/`NAME_CONFLICT`/`INSTANCE_RUNNING`）；字段校验失败 422 `VALIDATION_FAILED`；限流/封禁 429；内部错误 500 `INTERNAL_ERROR`（不泄露堆栈） |
| 错误信封（管理 API） | `{"error":{"code":"<稳定机器码>","message":"<中文可读信息>","details":[{"field":"...","message":"..."}]?}}`；登录 401/429 额外字段见 R-15/R-22 |
| 时间 | 服务端存储与 API 一律 UTC RFC3339（如 `2026-12-20T12:00:00Z`）；前端按浏览器本地时区显示；所有"到期"以服务端绝对时刻判定（R-11） |
| 来源 IP | TCP 对端地址规范化后的文本：IPv4 点分十进制；IPv6 小写压缩形式；IPv4-mapped IPv6（`::ffff:a.b.c.d`）归一为 `a.b.c.d`；**不采信** `X-Forwarded-For`/`Forwarded`。本机验收常用 `127.0.0.1` 与 `::1`（互不相同） |
| 验收等待 | "≤Ns 内生效/可观察"= 在事件发生后轮询，至多 N 秒必须观察到；测试可加 ≤1s 调度余量（封禁精确时长除外，见 R-22/R-24） |
| 二进制名称 | 服务端/客户端二进制与前端包名由 `architecture.md` 固定；本文件暂称 `httpx-server` / `httpx-client`；README 必须给出实际路径与命令 |

### 3.1 需求编号总览（追踪索引）

| 组 | 主题 | 编号范围 | 首版数量 |
|---|---|---|---|
| A | 交付物、部署入口、同源静态托管 | R-01 … R-12 | 12 |
| B | 管理员认证、会话、递增封禁与热加载 | R-13 … R-33 | 21 |
| C | 实例模型、配置校验与生命周期 | R-34 … R-51 | 18 |
| D | 无界面客户端与隧道连接 | R-52 … R-65 | 14 |
| E | 代理数据面语义 | R-66 … R-85 | 20 |
| F | 配置全量可管与生效语义 | R-86 … R-98 | 13 |
| G | 指标 Metrics | R-99 … R-112 | 14 |
| H | 日志 | R-113 … R-117 | 5 |
| I | 审计 | R-118 … R-123 | 6 |
| J | Next.js 管理前端 | R-124 … R-136 | 13 |
| K | 非功能、安全、测试性与交付 | R-137 … R-144 | 8 |
| L | 后续与非目标（保留编号与边界口径） | R-145 … R-160 | 0（首版不交付） |

> 说明：首版 = R-01 … R-144（共 144 条，其中 P2 为加分/参考项，见各条标注）；R-145 … R-160 为后续/非目标，测试仅需验证其边界（例如 CONNECT 返回 405、旧协议不干扰新服务）。

---

## 4. 规范性配置清单

> 本表是"服务端配置全量可由前端管理"的**唯一清单**。`config.md` 与 `api-contract.md` 必须使用相同字段名；新增配置项必须先更新本表并走 §8 变更。所有项都必须在管理台"配置"页或"实例"表单中可见、可编辑（只读项只读展示），保存校验与生效方式见 R-86…R-98。

### 4.1 服务端配置（对象：`server.json`；API：`GET/PATCH /api/config`）

| 字段 | 类型 | 默认值 | 合法范围 / 规则 | 生效方式 | 优先级 |
|---|---|---|---|---|---|
| `adminBind` | string | `"0.0.0.0"` | IPv4/IPv6 字面量或 `0.0.0.0`/`::` | 重启生效 | P1 |
| `adminPort` | int | `9443` | 1–65535；不得与任何已配置实例的 `proxyPort`/`tunnelPort` 冲突（409 `PORT_CONFLICT`） | 重启生效 | P0 |
| `tlsCertFile` | string \| null | `null` | 与 `tlsKeyFile` 同时为 null（自动自签）或同时为 PEM 文件路径（相对 `dataDir` 或绝对）；保存时校验存在、可读、证书与私钥匹配 | 重启生效 | P1 |
| `tlsKeyFile` | string \| null | `null` | 同上 | 重启生效 | P1 |
| `sessionTtlSeconds` | int | `43200` | 10–604800 | 热生效（仅新签发会话；既有会话保持原到期时刻） | P1 |
| `logLevel` | enum | `"info"` | `trace`\|`debug`\|`info`\|`warn`\|`error` | 热生效 | P1 |
| `logRetentionDays` | int | `7` | 1–365 | 热生效（后续清理按新值） | P1 |
| `auditRetentionDays` | int | `90` | 1–3650 | 热生效（后续清理按新值） | P1 |
| `metricsEnabled` | bool | `true` | true/false | 热生效 | P1 |
| `metricsIntervalSeconds` | int | `10` | 1–3600 | 热生效（下一个周期起按新周期调度） | P1 |
| `metricsRetentionDays` | int | `7` | 1–365 | 热生效 | P1 |
| `metricsMaxIps` | int | `10000` | 1–1000000 | 热生效（下个周期起） | P1 |
| `metricsMaxPaths` | int | `1000` | 1–1000000 | 热生效（下个周期起） | P1 |
| `metricsStoreTopIps` | int | `100` | 1–10000 | 热生效（下个周期起） | P1 |
| `metricsStoreTopPaths` | int | `100` | 1–10000 | 热生效（下个周期起） | P1 |
| `dataDir` | 只读 string | `./data` | 部署级（`--data-dir`/环境变量） | 重启/进程级 | P1 |
| `staticDir` | 只读 string | `./web/out` | 部署级（`--static-dir`） | 重启/进程级 | P1 |
| `metricsDbPath` | 只读 string | `<dataDir>/metrics/metrics.db` | 固定派生 | — | P1 |
| `version` | 只读 string | 构建版本 | 服务端提供 | — | P2 |

**不做成配置的项（固定策略）**：管理员用户名/初始口令（R-13、R-149）；封禁阈值与时长 5/10/15 次、1 分钟/10 分钟/永久（R-32）；CSRF 头名与 Cookie 名（R-16、R-19）；`bans.json` 路径与格式（R-27）。`metrics.file`、`metrics.fileTopIps`、`metrics.fileTopPaths`、`metrics.db` 四个 origin JVM 参数在新基线中：前三个不再存在（面板文本文件移至后续 R-154），`metrics.db` 路径固定为 `<dataDir>/metrics/metrics.db`；其余项全部映射到上表（详见附录 A.2）。

### 4.2 实例配置（对象：`instances.json`；API：`/api/instances`）

| 字段 | 类型 | 默认 | 合法范围 / 规则 | 生效方式（运行中修改） | 优先级 |
|---|---|---|---|---|---|
| `id` | 只读 string | 创建时生成 UUID | 不可变，不出现在创建请求中（出现则 422） | — | P0 |
| `name` | string | 必填 | trim 后 1–64 字符；不区分大小写唯一（重复 409 `NAME_CONFLICT`） | 热生效 | P0 |
| `proxyPort` | int | 必填 | 1–65535；结构字段 | 运行中修改 → 409 `INSTANCE_RUNNING` | P0 |
| `tunnelPort` | int | 必填 | 1–65535；≠`proxyPort`；≠`adminPort`；不与其他实例任一端口重复；结构字段 | 同上 | P0 |
| `targetScheme` | enum | `"http"` | `http` \| `https`；结构字段 | 同上 | P0 |
| `targetHost` | string | 必填 | 1–253 字符；主机名 / IPv4 / IPv6，不含 scheme、路径、端口、空白、`@`；结构字段 | 同上 | P0 |
| `targetPort` | int | 必填 | 1–65535；结构字段 | 同上 | P0 |
| `ipWhitelist` | string[] | `[]` | 每项为单 IP 或 CIDR（IPv4/IPv6，前缀 0–32/128）；`#` 开头项与空白项忽略；空有效列表=放行全部；非法 422 | 热生效 | P1 |
| `compressionLevel` | int | `12` | 1–22 | 热生效 | P1 |
| `tunnelToken` | string | 服务端生成（43 字符 base64url） | 若显式设置：16–128 字符，仅 `[A-Za-z0-9_-]`；修改/轮换后旧令牌立即失效并断开旧隧道（R-95） | 热生效 | P1 |
| `maxRequestBodyBytes` | int | `67108864`（64 MiB） | 1024–1073741824 | 热生效（新请求） | P1 |
| `maxConcurrentRequests` | int | `1024` | 1–65536 | 热生效（新请求） | P1 |
| `heartbeatIntervalSeconds` | int | `30` | 1–3600 | 热生效（新心跳周期/新连接） | P1 |
| `targetConnectTimeoutMs` | int | `10000` | 100–600000 | 热生效（新请求） | P1 |
| `targetResponseHeaderTimeoutMs` | int | `60000` | 100–3600000 | 热生效（新请求） | P1 |
| `targetTlsInsecure` | bool | `false` | true/false | 热生效（新请求） | P1 |
| `desiredState` | 只读（持久化） | `"stopped"` | `stopped` \| `running`（由 start/stop 驱动，PATCH 不可直接写） | — | P1 |
| `status` | 只读对象 | — | `{state:"stopped"\|"running", since, lastError, connectedClients}`；操作进行中可短暂出现 `starting`/`stopping` | — | P0 |

---

## 5. 需求详述与验收口径（首版 R-01 … R-144）

> 每条格式：标题行给出 `编号 · 名称（优先级 · 阶段 · 来源）`；随后是**需求**与编号化的**验收口径**（`AC-xx.n`）。测试用例应引用 `R-xx / AC-xx.n`。同一编号内"必须"项全部通过才算该条通过。

### 5.A 交付物、部署入口与同源静态托管

#### R-01 · 交付物与 origin 只读（P0 · 首版 · 已确认）
**需求**：在 `new/` 交付可构建、可运行的 Rust 服务端、无界面 Rust 客户端、Next.js 管理前端及其文档；`origin/` 全程只读，不得新增、修改、删除其中任何文件（含构建产物）。
**验收口径**：
- AC-01.1 `new/` 内存在服务端、客户端、前端三个可构建子工程与统一构建说明；按 README 命令可从干净检出构建成功。
- AC-01.2 运行服务端与客户端不依赖 JVM/Java；生产运行管理台不依赖 Node 进程（仅构建期需要 Node）。
- AC-01.3 `git -C origin status --porcelain` 输出为空，且 `git -C origin rev-parse HEAD` 仍为 `d64ae14ab4fcba4422797012d37c149a50881614`；`origin/` 下文件哈希与本任务开始时一致。

#### R-02 · 单进程服务端与零配置首次启动（P0 · 首版 · SE 推导）
**需求**：一个服务端进程同时承载管理入口与全部实例。使用全新空 `dataDir` 启动（不预置任何文件、实例、客户端）时，进程必须完成默认初始化并就绪：生成 `server.json` 默认值、空实例列表、空 `bans.json`、必要 TLS 证书（R-04）与存储目录。
**验收口径**：
- AC-02.1 全新目录启动后 ≤10s，`https://127.0.0.1:<adminPort>/api/health` 返回 200。
- AC-02.2 无任何实例/客户端时，管理入口可完成登录、查看实例（空列表）、查看配置（默认值）、查看指标/日志/审计页面（不报错）。
- AC-02.3 首次启动后 `dataDir` 中自动出现 `server.json`、`bans.json`（`records: []`）与 TLS 证书材料；不读取 `origin` 下的 `ip-whitelist.txt`、`compression-level.txt`、`keystore.jks`。

#### R-03 · 公网 HTTPS 管理入口（P0 · 首版 · 已确认）
**需求**：管理入口默认监听 `0.0.0.0:9443`，**仅**通过 TLS（TLS 1.2/1.3）提供管理台与 API；公网可达（非仅回环）。同一端口不接受明文 HTTP。
**验收口径**：
- AC-03.1 从非回环地址（或 `0.0.0.0` 绑定下的本机非回环 IP）可建立 TLS 并访问登录页与 `/api/health`。
- AC-03.2 向管理端口发送明文 HTTP 请求不得收到任何 HTTP 响应或页面内容（TLS 握手失败/连接关闭/无法解析）。
- AC-03.3 TLS 协议协商仅 TLS 1.2 或 1.3；SSLv3/TLS1.0/TLS1.1 不可用。
- AC-03.4 修改 `adminPort` 保存并重启后，新端口提供 HTTPS 管理入口，旧端口不再监听（若 CLI 未覆盖）。

#### R-04 · TLS 证书配置与默认自签（P1 · 首版 · SE 建议）
**需求**：TLS 证书/私钥以 PEM 文件配置（`tlsCertFile`/`tlsKeyFile`，相对 `dataDir` 或绝对路径）；两者均未配置时，首次启动自动生成自签名证书（至少含 `DNS:localhost`、`IP:127.0.0.1`、`IP:::1` SAN）持久化于 `<dataDir>/tls/`，供管理入口、所有实例 `proxyPort` 与 `tunnelPort` 共用。管理 API 不得返回私钥内容；保存时校验文件可读、解析成功、证书与私钥匹配，不合法 → 422。
**验收口径**：
- AC-04.1 空 `dataDir` 首启后，以该自签证书的 SAN 主机名访问管理入口与实例代理端口，TLS 握手成功且证书与落盘 PEM 一致。
- AC-04.2 配置一对合法 PEM（如自建 CA 签发）→ 保存成功；重启后三个监听面均出示新证书；配置只填其一时保存返回 422。
- AC-04.3 `GET /api/config` 仅返回证书/私钥**路径**，任何 API/日志/审计/页面均不含私钥 PEM 内容或 `PRIVATE KEY` 字样。
- AC-04.4 证书文件损坏或缺失时服务端启动失败并输出明确错误（非静默以错误证书运行）。

#### R-05 · Next.js 静态导出与同源托管（P0 · 首版 · 已确认）
**需求**：管理前端必须是 Next.js 应用并配置为静态导出（`output: 'export'`），构建产物为纯静态文件；由 Rust 服务端在管理入口的**同一 scheme/host/port** 下托管（不是另起 Node/其他端口）；前端所有 API 调用使用同源相对路径 `/api/...`；不引用外网 CDN/字体/脚本资源。
**验收口径**：
- AC-05.1 执行前端构建命令后生成静态导出目录（默认 `web/out` 或架构固定路径）且其中包含 `index.html` 与 `_next/static/*` 资源；不存在需要 Node 运行的服务端产物。
- AC-05.2 关闭/不启动任何 Node 进程，仅运行 Rust 服务端：浏览器访问 `https://<admin>/` 能加载完整登录页与全部 JS/CSS（无 404、无控制台 network 失败）。
- AC-05.3 页面加载期间所有请求（文档、JS、CSS、字体、图片、API）均指向管理入口同一 origin；不存在 `localhost:3000` 等其他端口或外网域名的资源请求。
- AC-05.4 将 `staticDir` 指向错误/空目录时，管理 API 与登录仍可用，静态页面返回明确的 404/占位错误，不崩溃。

#### R-06 · SPA 路由回退、静态资源与 API 隔离（P1 · 首版 · SE 推导）
**需求**：管理台任意前端路由（如 `/instances`、`/instances/<id>`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans`）刷新或直达时，非 `/api/` 的 GET 未命中静态文件必须回退到静态导出的 `index.html`（200 `text/html`），由前端路由渲染；`/api/*` 未定义路由返回 JSON 404，绝不回退 HTML；静态资源 MIME 正确、带内容哈希的 `_next/static` 资源可长缓存。
**验收口径**：
- AC-06.1 对每个前端路由直接 HTTPS GET（不带 Cookie）返回 200 且为 `index.html` 内容；带 Cookie 用浏览器刷新不出现 404/白屏。
- AC-06.2 `GET /api/does-not-exist`（带有效会话）返回 404 且 `Content-Type: application/json`、错误信封 `NOT_FOUND`；未带会话时为 401 JSON。
- AC-06.3 `.js` → `text/javascript`（或 `application/javascript`）、`.css` → `text/css`、`.html` → `text/html; charset=utf-8`、`.svg/.png/.ico` 对应类型正确。
- AC-06.4 公共端点 `GET /api/health` 无需会话返回 200 `{"status":"ok",...}`，不包含敏感信息。

#### R-07 · 进程级启动参数与配置优先级（P1 · 首版 · SE 推导）
**需求**：服务端支持 `--data-dir <dir>`、`--admin-bind <ip>`、`--admin-port <port>`、`--static-dir <dir>`、`--help`；`dataDir` 另可用环境变量 `HTTPPROXY_DATA_DIR`。优先级：CLI > 环境变量 > `server.json` > 内置默认。CLI 的 `admin-bind/admin-port/static-dir/data-dir` 只作用于本次进程，不改写 `server.json`；`GET /api/config` 的 `effective` 反映本次实际值。非法参数（未知选项、非法端口、不可用目录）以非零退出码退出并输出说明。
**验收口径**：
- AC-07.1 `--help` 退出码 0，列出全部选项；未知选项退出码非 0 且 stderr 有说明。
- AC-07.2 以 `--data-dir <临时目录> --admin-port <空闲端口> --static-dir <导出目录>` 启动后，管理入口监听该端口，`GET /api/config` 的 `effective` 与之一致。
- AC-07.3 删除 `server.json` 或用不含 `adminPort` 的旧文件启动时，按默认补全；CLI 覆盖不污染 `server.json`（再次不带 CLI 启动回到持久化值）。
- AC-07.4 环境变量 `HTTPPROXY_DATA_DIR` 在无 `--data-dir` 时生效；同时存在时 CLI 优先。

#### R-08 · 优雅退出与端口释放（P1 · 首版 · SE 推导）
**需求**：服务端收到 SIGINT/SIGTERM（Windows 控制台 Ctrl+C/Ctrl+Break 等价）时：停止接受新连接 → 停止所有实例（同 R-42 的端口释放语义）→ 关闭管理入口 → 落盘配置、审计、日志并关闭指标存储 → 以退出码 0 在 ≤10s 内退出。已返回成功的配置写入不得丢失。
**验收口径**：
- AC-08.1 运行中（含运行实例与在线客户端）发送退出信号：进程 ≤10s 退出，退出码 0；管理端口与所有实例端口在退出后不可连接且可被立即重新绑定。
- AC-08.2 退出前最后一次成功的配置/实例变更，重启后仍存在；审计与日志中保留退出前最后事件。
- AC-08.3 强制杀进程（不可优雅退出）后重启：配置文件不损坏（原子写生效），服务端正常启动；最多丢失尚未落盘的异步指标/日志尾部，不丢已确认写入。

#### R-09 · 数据目录、持久化与原子写（P0 · 首版 · SE 推导）
**需求**：全部后端状态（服务端配置、实例配置与期望状态、封禁记录、审计、日志、指标历史、TLS 材料）存放于 `dataDir`；任何对外宣称成功的写操作（配置/实例/封禁计数/审计）必须在响应前完成持久化落盘；文件更新采用"临时文件 + 原子重命名"，避免半写文件被读到；重启后状态完整恢复。
**验收口径**：
- AC-09.1 每次成功 PATCH 配置/实例、start/stop、登录失败计数后立即重启服务端（同一 `dataDir`），该变更仍然生效/可见。
- AC-09.2 并发读取 `bans.json` 与外部轮询永不观察到半截 JSON（只能读到完整旧版或完整新版）。
- AC-09.3 `dataDir` 不存在时自动创建；`dataDir` 不可写时启动失败并明确报错（不静默丢失持久化能力）。
- AC-09.4 黑盒固定布局：`<dataDir>/bans.json`、`<dataDir>/metrics/metrics.db`；其余内部文件名由 `config.md` 固定，测试不依赖未文档化文件名。

#### R-10 · 平台与运行环境（P1 · 首版 · SE 建议）
**需求**：首版必须在 Windows 10/11 x64（本机验收环境）构建与运行；代码与依赖应保持 Linux x86_64 可构建运行（生产部署目标），不得依赖仅 Windows 或仅 Linux 的专有系统调用作为核心逻辑。
**验收口径**：
- AC-10.1 Windows 上从干净检出完成服务端、客户端、前端构建并跑通 §9 主链路。
- AC-10.2 代码中文件路径、重命名、端口释放、信号处理使用跨平台抽象；README 给出 Linux 构建运行命令（Linux 实机验证为 P2，可在最终验收记录中标注）。

#### R-11 · 时间与封禁时钟（P1 · 首版 · SE 推导）
**需求**：API 中所有时间戳为 UTC RFC3339（秒或毫秒精度，字段内一致）；封禁到期以持久化的绝对 UTC 时刻 `bannedUntil` 判定（`now < bannedUntil` 为锁定期内，`now >= bannedUntil` 自动解除）；封禁时长从触发失败的处理时刻起算；服务端重启不重置已持续的锁定；前端时间显示为浏览器本地时区，倒计时以服务端返回的 `retryAfterSeconds`/`lockedUntil` 为准。
**验收口径**：
- AC-11.1 任意 API 时间字段可被 RFC3339 解析且带 `Z`；审计/日志/记录时间与实际操作偏差在合理时钟误差内。
- AC-11.2 触发 1 分钟封禁后立即重启服务端，未到 `lockedUntil` 的登录仍返回 429；到达 `lockedUntil` 后无需任何操作即可登录成功。
- AC-11.3 前端展示的剩余时间与 `Retry-After`/`retryAfterSeconds` 一致（±1s）。

#### R-12 · 版本与健康信息（P2 · 首版 · SE 推导）
**需求**：`/api/health` 与启动日志包含服务端版本；`GET /api/config` 的只读区包含版本；管理台可见版本号。
**验收口径**：
- AC-12.1 `/api/health` 返回 `{"status":"ok","version":"<非空>"}`，无需认证且不含主机名之外的敏感信息；启动日志含同一版本。
- AC-12.2 指标/审计/日志页面页脚或配置页可见版本号。

### 5.B 管理员认证、会话与递增封禁

> 本节规则对应接口 `POST /api/auth/login`、`GET /api/auth/session`、`POST /api/auth/logout`、`GET /api/bans`。登录防护状态机是**固定策略**，任何配置项、环境变量、命令行开关、前端控件都不得改变它（R-32）。

#### R-13 · 固定管理员账号（P0 · 首版 · 已确认）
**需求**：系统只有唯一内置管理员：用户名 `admin`（区分大小写，必须完全匹配），初始口令 `Liang12123`（区分大小写，必须完全匹配）。全新 `dataDir` 首次启动后该凭据立即生效，无需任何初始化页面。不提供注册、多用户、找回口令入口；首版不提供改密 API/页面（后续 R-149）。
**验收口径**：
- AC-13.1 全新数据目录启动后，`POST /api/auth/login {"username":"admin","password":"Liang12123"}` 返回 200 并建立会话。
- AC-13.2 用户名大小写变体（`Admin`/`ADMIN`）、首尾带空格、口令大小写变体、空用户名/空口令均按凭据错误处理（计失败，见 R-20/R-21）。
- AC-13.3 管理 API 中不存在用户创建、删除、改密、改用户名的端点（请求返回 404/405）；配置项与前端页面也没有这些入口。

#### R-14 · 凭据存储与不泄露（P1 · 首版 · SE 推导）
**需求**：管理员口令只以带盐的强哈希形式参与存储与比对（不得在 `server.json`、审计、日志、HTML、JS 中存放明文口令）；API、错误响应、日志、审计、指标、前端静态产物均不得回显口令原文或哈希；首次初始化的默认口令仅作为内置初始凭据。
**验收口径**：
- AC-14.1 全量搜索 `dataDir` 下文本文件、审计/日志 API 输出、前端导出产物（`staticDir`）与浏览器页面源代码，不出现字符串 `Liang12123`（测试脚本自身与说明文档除外）。
- AC-14.2 登录失败/成功响应、审计、日志均不含请求体中的 `password` 值。
- AC-14.3 管理 API 无任何字段返回口令哈希或明文。

#### R-15 · 登录接口与状态码（P0 · 首版 · 已确认）
**需求**：`POST /api/auth/login`，`Content-Type: application/json`，请求体 `{"username": string, "password": string}`；该端点不需要会话与 CSRF。响应规则：成功 `200` + `Set-Cookie`，响应体 `{"user":{"username":"admin","role":"admin"},"csrfToken":"<随机串>","expiresAt":"<UTC RFC3339>"}`；凭据错误且未触发封禁 `401`（`error.code="INVALID_CREDENTIALS"`，并带 `failedCount`、`remainingAttempts`，见 R-21）；触发封禁或锁定期内 `429`（`error.code="IP_BANNED"`，见 R-22）；请求体不是合法 JSON 或缺少 `username`/`password` 字符串字段 → `400`（`error.code="BAD_REQUEST"`），**不计数、不改变封禁状态、不延长锁定**；`username`/`password` 类型非法（非字符串）同样 400 不计数。
**验收口径**：
- AC-15.1 正确凭据返回 200，响应体含 `user.username="admin"`、`csrfToken`（≥128bit 随机性、每次登录不同）、`expiresAt`（RFC3339，约等于当前时间 + `sessionTtlSeconds`），响应头含 `Set-Cookie`。
- AC-15.2 错误凭据返回 401，`Content-Type: application/json`，错误信封 `INVALID_CREDENTIALS`，`failedCount` 为该次失败后的计数，`remainingAttempts` 见 R-21；不签发 Cookie。
- AC-15.3 非法 JSON、空体、缺字段、字段类型错误返回 400 `BAD_REQUEST`；其后 `GET /api/bans` 显示的该 IP `failedCount` 与请求前一致。
- AC-15.4 `GET` 访问 `/api/auth/login` 返回 405（带 `Allow: POST`）。

#### R-16 · 会话 Cookie 安全属性（P1 · 首版 · SE 推导）
**需求**：登录成功签发服务端会话（内存会话存储即可，重启失效）；Cookie 名 `httpx_admin_session`，属性 `Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=<sessionTtlSeconds>`；会话 ID 为 ≥128 bit 密码学随机数（十六进制/base64url 编码）；每次登录生成全新会话 ID（防会话固定）；会话 ID 不得出现在 URL、响应体、日志或审计中。
**验收口径**：
- AC-16.1 抓取登录响应 `Set-Cookie`，逐项包含 `httpx_admin_session=`、`HttpOnly`、`Secure`、`SameSite=Strict`、`Path=/`、`Max-Age`。
- AC-16.2 同一账号连续登录两次得到不同会话 ID 与不同 `csrfToken`；两个会话可同时使用。
- AC-16.3 日志/审计/指标 API 与文件中不出现当前会话 ID 字符串；浏览器 `document.cookie` 读不到会话 Cookie。

#### R-17 · 会话校验与过期（P0 · 首版 · 已确认）
**需求**：除 `POST /api/auth/login`、`GET /api/auth/session`、`GET /api/health` 与静态资源外，所有 `/api/*` 请求必须携带有效、未过期、未注销的会话 Cookie，否则返回 `401` JSON 错误信封 `UNAUTHENTICATED`（不回退 HTML、不泄露数据）。`GET /api/auth/session`：有效会话返回 200 `{"authenticated":true,"user":{"username":"admin","role":"admin"},"csrfToken":"...","expiresAt":"..."}`；无效/无会话返回 401 `UNAUTHENTICATED`。会话有效期由 `sessionTtlSeconds`（默认 43200 秒）决定，到期自动失效；服务端重启后全部会话失效。
**验收口径**：
- AC-17.1 未带 Cookie 访问 `GET /api/instances`、`GET /api/config`、`GET /api/metrics/snapshot`、`GET /api/logs`、`GET /api/audit`、`GET /api/bans` 均返回 401 JSON `UNAUTHENTICATED`，响应体不含业务数据。
- AC-17.2 带有效 Cookie 的 `GET /api/auth/session` 返回 200 且 `csrfToken` 与登录响应一致；伪造/篡改的 Cookie 返回 401。
- AC-17.3 将 `sessionTtlSeconds` 热更新为 10（或等待配置值到期）后登录，`expiresAt` 约为当前时间 + 10s；到期后原 Cookie 的受保护请求返回 401，重新登录可恢复。
- AC-17.4 重启服务端后，旧 Cookie 访问受保护 API 返回 401；重新登录后正常。

#### R-18 · 登出（P1 · 首版 · 已确认）
**需求**：`POST /api/auth/logout` 需要有效会话与 CSRF 头。成功返回 `204`（无响应体），服务端立即失效当前会话并清除 Cookie（`Set-Cookie` 置空且 `Max-Age=0`）；旧 Cookie 再次使用返回 401；其他并发会话不受影响；记录审计事件 `auth.logout`。
**验收口径**：
- AC-18.1 登录 → 带 `X-CSRF-Token` 调用 logout → 204；随后用同一 Cookie 访问 `GET /api/auth/session` 与 `GET /api/instances` 均 401。
- AC-18.2 两个会话 A、B：注销 A 后 B 仍可正常访问会话接口。
- AC-18.3 缺少/错误 CSRF 头的 logout 返回 403 `CSRF_INVALID`，会话仍然有效（R-19）。
- AC-18.4 未登录调用 logout 返回 401。

#### R-19 · CSRF 防护（P1 · 首版 · SE 推导）
**需求**：登录响应与 `GET /api/auth/session` 下发 `csrfToken`（与会话绑定）；所有会改变服务端状态的管理 API 请求（`POST`/`PUT`/`PATCH`/`DELETE`，`POST /api/auth/login` 除外）必须同时满足：有效会话 Cookie + 请求头 `X-CSRF-Token` 与该会话的 `csrfToken` 完全一致；缺失或不匹配返回 `403` JSON `CSRF_INVALID`，且**不产生任何副作用、不写审计成功事件**。`GET`/`HEAD`/`OPTIONS` 不要求 CSRF 头。
**验收口径**：
- AC-19.1 登录后：不带 `X-CSRF-Token` 调用 `POST /api/instances/{id}/start`、`PATCH /api/config`、`DELETE /api/instances/{id}` 均返回 403 `CSRF_INVALID`，资源与配置保持不变；带上正确头后相同请求成功。
- AC-19.2 使用另一会话的 `csrfToken` 或任意伪造值 → 403。
- AC-19.3 仅带 CSRF 头而无有效会话 → 401（认证优先于 CSRF 判定）。
- AC-19.4 浏览器中从其他站点发起的跨站表单请求（SameSite=Strict 不下发 Cookie）无法改变状态。

#### R-20 · 按来源 IP 归属的登录失败计数（P0 · 首版 · 已确认）
**需求**：登录失败按**请求的 TCP 来源 IP**（规范化规则见 §3）独立计数，每个 IP 一条记录。任何"格式合法但凭据不匹配"的登录请求（用户名错误、口令错误或两者都错，不区分提示）在未处于锁定期时：计数 +1、持久化（R-27）、写审计 `auth.login.failure`；错误提示统一为"用户名或密码错误"，不得泄露是用户名还是口令错误。不采信 `X-Forwarded-For`/`Forwarded`/`X-Real-IP` 等客户端头。不同 IP 的计数、封禁互相独立。
**验收口径**：
- AC-20.1 从 IP A 连续 1 次错误登录后：A 的 `failedCount=1`；从 IP B 错误登录 1 次后 B 的 `failedCount=1`，A 仍为 1（可用 `127.0.0.1` 与 `::1` 区分，或通过热加载文件核对）。
- AC-20.2 同一请求分别尝试"错误用户名/正确口令"与"正确用户名/错误口令"：401 响应体除计数外完全同构（同 code、同 message 语义），均计数 +1。
- AC-20.3 请求附带 `X-Forwarded-For: 198.51.100.9` 不会使计数归到 `198.51.100.9`，仍归实际来源 IP。
- AC-20.4 `bans.json` 中 IP 键为规范化文本：经 IPv4 映射地址连接 `127.0.0.1` 时记录为 `127.0.0.1`；`::1` 记录为 `::1`（小写压缩形式）。

#### R-21 · 失败 1–4 次：401 并提示剩余机会（P0 · 首版 · 已确认）
**需求**：某 IP 在未封禁状态下第 1、2、3、4 次失败均返回 `401` `INVALID_CREDENTIALS`，响应体顶层包含 `failedCount`（= n）与 `remainingAttempts`（达到下一次封禁阈值还差的次数：`nextThreshold - n`，`nextThreshold` 为 5、10 或 15）。此阶段不封禁，同一 IP 使用正确凭据仍可立即登录成功（并清零，R-26）。
**验收口径**：
- AC-21.1 连续 4 次错误登录的状态码序列为 `401,401,401,401`；响应体 `failedCount` 依次为 1,2,3,4；`remainingAttempts` 依次为 4,3,2,1。
- AC-21.2 第 4 次失败后立即用正确凭据登录 → 200；随后再错误一次 → `failedCount=1`、`remainingAttempts=4`。

#### R-22 · 第 5 次失败 → 封禁 1 分钟（P0 · 首版 · 已确认）
**需求**：未封禁 IP 的第 5 次失败：计数变为 5，**该次请求的响应本身即为 `429`**（`error.code="IP_BANNED"`），同时自该次失败处理时刻起封禁 60 秒（`bannedUntil = 触发时刻 + 60s`）。429 响应体顶层 `ban` 对象：`{"ip","failedCount":5,"permanent":false,"lockedUntil":"<UTC RFC3339>","retryAfterSeconds":<正整数>}`；临时封禁的 429 响应必须带 `Retry-After: <整数秒>` 响应头（= 剩余秒数向上取整，至少为 1）。这 60 秒内该 IP 的**任何**登录请求一律 429，即使凭据正确。
**验收口径**：
- AC-22.1 连续 5 次错误登录的状态码序列严格为 `401,401,401,401,429`；第 5 次响应 `ban.failedCount=5`、`permanent=false`、`lockedUntil` 与第 5 次请求完成时刻相差 60s±2s，`retryAfterSeconds` 在 1–60 且与 `Retry-After` 头一致（允许向上取整差 1）。
- AC-22.2 第 5 次失败后立刻用正确凭据登录 → 429 `IP_BANNED`，不签发 Cookie/会话，不返回 `user` 或 `csrfToken`。
- AC-22.3 锁定期内用错误凭据登录 → 429，`ban.lockedUntil` 与第 5 次响应中的值**完全相同**（不延长）。
- AC-22.4 时钟到达 `lockedUntil` 之后（允许测试在 `lockedUntil+1s` 发起）正确凭据登录 → 200。

#### R-23 · 锁定期内不计数、不延长，正确口令也拒绝（P0 · 首版 · 已确认）
**需求**：处于封禁期（`permanent=false` 且 `now < bannedUntil`，或 `permanent=true`）的 IP，对 `POST /api/auth/login` 的每一次合法 JSON 登录尝试都直接返回 `429` `IP_BANNED`：不解析/比对凭据、不增加 `failedCount`、不改变 `bannedUntil`（不延长、不升级到下一档），正确用户名+口令同样被拒绝且不产生会话；响应继续携带当前 `ban` 对象与（临时封禁时）`Retry-After`；写审计 `auth.login.blocked`（result=`denied`）。锁定期内格式非法 JSON 仍返回 400 且不计数、不影响封禁（R-15）。
**验收口径**：
- AC-23.1 触发 1 分钟封禁后，在锁定期内连续发起 10 次尝试（混合正确凭据、错误用户名、错误口令）：全部返回 429；`bans.json`/`GET /api/bans` 中该 IP `failedCount` 仍为 5，`bannedUntil` 不变；`Retry-After` 单调不增。
- AC-23.2 锁定期内的正确凭据尝试不产生会话 Cookie，活动会话数不增加。
- AC-23.3 锁定期内每次 429 尝试产生一条 `auth.login.blocked` 审计（R-31/R-119），不含口令。

#### R-24 · 累计递增：1 分钟封禁到期后继续累计，第 10 次 → 封禁 10 分钟（P0 · 首版 · 已确认）
**需求**：临时封禁到期后**计数不归零**，继续累计（成功登录才会清零，R-26）。1 分钟封禁到期后：第 6、7、8、9 次失败各返回 `401`（`failedCount`=6,7,8,9；`remainingAttempts`=4,3,2,1）；第 10 次失败使计数变为 10，**该次请求返回 `429` `IP_BANNED`**，封禁 600 秒（`bannedUntil = 触发时刻 + 600s`，`permanent=false`，`retryAfterSeconds` ≤ 600，带 `Retry-After` 头）。10 分钟锁定期内行为同 R-23（不计数、不延长、正确口令也拒绝）。到期后再次自动恢复可尝试状态。
**验收口径**：
- AC-24.1 完整序列（期间只在锁定到期后继续）：5×错误 → `401,401,401,401,429`；等待 1 分钟到期 → 4×错误 → `401,401,401,401` 且 `failedCount` 依次 6,7,8,9；第 10 次错误 → `429`，`ban.failedCount=10`、`permanent=false`、`lockedUntil`≈触发时刻+600s。
- AC-24.2 第 10 次触发的 10 分钟锁定期内用正确凭据 → 429（不登录）。
- AC-24.3 10 分钟到期后（测试可把文件中该记录的 `bannedUntil` 改到过去并经热加载，但不得修改服务端时钟依赖）正确凭据登录 → 200 并清零；或再错一次 → 401、`failedCount=11`、`remainingAttempts=4`。
- AC-24.4 在第 6–9 次失败之间的任意时刻（未封禁）成功登录 → 清零，之后从 1 开始（R-26）。

#### R-25 · 第 15 次失败 → 永久封禁（P0 · 首版 · 已确认）
**需求**：10 分钟封禁到期后计数仍累计。第 11–14 次失败返回 `401`（`failedCount`=11–14，`remainingAttempts`=4,3,2,1）；第 15 次失败使计数变为 15，**该次请求返回 `429` `IP_BANNED`**，进入永久封禁：`ban={"ip","failedCount":15,"permanent":true,"lockedUntil":null,"retryAfterSeconds":null}`，不要求 `Retry-After` 头。此后该 IP 的任何登录尝试永远返回 `429`（即使凭据正确），`failedCount` 保持 15、不因尝试增加，直至运维通过外部编辑 `bans.json` 移除/改写该记录并热加载（R-28）。永久封禁跨服务端重启保持。
**验收口径**：
- AC-25.1 完整三段序列：第 11–14 次错误均 401 且 `failedCount` 正确；第 15 次错误 → 429，`ban.failedCount=15`、`ban.permanent=true`、`ban.lockedUntil=null`、`ban.retryAfterSeconds=null`。
- AC-25.2 第 15 次之后立即及连续 5 次正确/错误混合尝试均 → 429，无会话签发；`failedCount` 仍为 15。
- AC-25.3 重启服务端后该 IP 正确凭据登录仍 429 且 `permanent=true`。
- AC-25.4 运维从 `bans.json` 删除该 IP 记录（或改为 `permanent:false` 且 `failedCount` 较小、无有效 `bannedUntil`）并被热加载后，该 IP 正确凭据登录 → 200，随后失败从 1 重新计数。

#### R-26 · 成功登录清零（P0 · 首版 · 已确认）
**需求**：某 IP 在**非锁定期**内以正确凭据登录成功（200）时：立即把该 IP 的失败计数清零并删除其封禁记录（内存与 `bans.json` 同步更新，在登录响应前完成），后续失败从第 1 次重新计数；只影响该 IP；写审计 `auth.login.success`。若该 IP 已有到期但保留的累计记录（failedCount=5/10 或 6–9/11–14），同样清零删除。
**验收口径**：
- AC-26.1 失败 4 次 → 正确登录 200 → `GET /api/bans` 不再含该 IP 记录，`bans.json` 持久化同样反映；再失败 1 次 → `failedCount=1`。
- AC-26.2 失败 9 次（含 1 分钟封禁到期后累计）→ 正确登录 200 → 记录清除；再失败 1 次 → `failedCount=1`（而非 10）。
- AC-26.3 IP A 成功清零不影响 IP B 的计数/封禁。
- AC-26.4 成功登录前后审计按序出现 `auth.login.success`（含来源 IP）；`bans.json` 在 200 响应返回时已更新。

#### R-27 · 封禁记录持久化到后端配置文件 `bans.json`（P0 · 首版 · 已确认）
**需求**：所有按 IP 的失败计数与封禁记录持久化在 `<dataDir>/bans.json`，UTF-8 JSON，规范结构：
```json
{
  "version": 1,
  "updatedAt": "2026-12-20T12:00:00Z",
  "records": [
    {
      "ip": "203.0.113.5",
      "failedCount": 5,
      "permanent": false,
      "bannedUntil": "2026-12-20T12:01:00Z",
      "updatedAt": "2026-12-20T12:00:00Z"
    }
  ]
}
```
字段含义：`ip` 规范化来源 IP；`failedCount` 累计失败次数（≥1）；`permanent` 是否永久；`bannedUntil` 临时封禁到期的 UTC RFC3339 时刻（未封禁或永久时为 `null`）；`updatedAt` 记录最后变更时刻。派生规则：`failedCount≥15` 必为 `permanent=true`；锁定期 = `permanent==true` 或（`bannedUntil!=null` 且 `now<bannedUntil`）；`failedCount=5..9` 的临时封禁时长为 60s、`10..14` 为 600s。每次计数变化（失败 +1、触发封禁、成功清零删除）都必须在登录响应发出前原子写入该文件（R-09）。服务端重启后计数、剩余锁定时间、永久状态必须保持。
**验收口径**：
- AC-27.1 第 1 次失败后立即读取 `bans.json`：`version=1`、`updatedAt` 为合法 RFC3339、`records` 中存在 `{"ip":"127.0.0.1","failedCount":1,"permanent":false,"bannedUntil":null}`。
- AC-27.2 第 5 次失败响应返回时文件已含 `failedCount=5, permanent=false, bannedUntil≈触发时刻+60s`；第 10 次后 `bannedUntil≈触发时刻+600s`；第 15 次后 `failedCount=15, permanent=true, bannedUntil=null`。
- AC-27.3 失败 2 次后重启服务端：重启后 `GET /api/bans` 仍为 2；再失败 3 次触发 1 分钟封禁（累计不因重启丢失）。
- AC-27.4 触发 1 分钟封禁后重启：在 `bannedUntil` 前登录仍 429；到达 `bannedUntil` 后自动可登录。
- AC-27.5 文件可被标准 JSON 解析器解析；成功登录清零后对应记录从 `records` 移除。
- AC-27.6 手动在文件中写入一条 `permanent:true` 的合法记录并启动服务端，该 IP 登录立即 429 `permanent=true`（启动加载文件）。

#### R-28 · `bans.json` 监控热加载（P0 · 首版 · 已确认）
**需求**：服务端运行期间持续监控 `bans.json`（文件事件或 ≤500ms 轮询均可）。当文件被**外部**修改为另一份合法内容时，在 ≤2s 内把内存中的封禁/计数状态整体替换为文件内容（文件为权威），无需重启服务端或实例；效果立即体现在登录响应、`GET /api/bans` 与审计（`bans.reload`）。服务端自身写入产生的变化不得被误判为外部修改而重置/回退内存状态（用内容摘要/版本避免自我回环）。热加载后的记录同样遵循 R-22…R-27 的派生阈值规则。
**验收口径**：
- AC-28.1 服务端运行中，外部向 `bans.json` 添加一条 `{"ip":"127.0.0.1","failedCount":15,"permanent":true,"bannedUntil":null,"updatedAt":"<now>"}`：≤2s 后 `GET /api/bans` 出现该记录且 `active=true, stage=permanent`；从 `127.0.0.1` 用正确凭据登录返回 429 `IP_BANNED, permanent=true`。
- AC-28.2 外部把某已封禁 IP 的记录删除或把 `bannedUntil` 改为过去且 `permanent=false`：≤2s 后该 IP 可正常登录（若其计数仍多，失败继续按累计规则）；`GET /api/bans` 中该记录 `active=false`（或已消失）。
- AC-28.3 外部把某 IP 的 `failedCount` 改为 4（无锁定）：≤2s 后该 IP 再失败一次即触发 1 分钟封禁（说明外部计数生效）。
- AC-28.4 外部把某 IP 的 `failedCount` 改为 7（无 `bannedUntil`）：≤2s 后下一次失败变为 8（401），再一次变为 9（401），再下一次（10）触发 10 分钟封禁。
- AC-28.5 服务端自身连续制造失败/封禁/清零时，`GET /api/bans` 与文件一致，无计数翻倍、无状态回退、无重复 `bans.reload` 生效事件。
- AC-28.6 外部修改后审计出现 `bans.reload`（actor=`system`，result=`success`，detail 含变更摘要如记录数），日志有对应信息。

#### R-29 · 热加载异常、文件删除与启动缺失（P1 · 首版 · SE 推导）
**需求**：外部写入非法 JSON、结构/类型不符、`records` 中 `ip` 非法或 `failedCount` 非正整数等导致整份文件无法解析时：**保留最近一次有效的内存状态**，不崩溃、不清空封禁、不覆盖坏文件；记录告警日志与审计 `bans.reload`（result=`failure`）；当文件之后被修复为合法内容时自动加载。运行中 `bans.json` 被删除：视为运维清空全部封禁与计数，内存记录清空并在 ≤2s 内重建一份合法空文件（`records: []`），写日志/审计。启动时文件不存在：创建空文件后正常启动。启动时文件存在但非法：以空状态启动（不崩溃），保留坏文件不动并记录告警，等待修复后热加载。
**验收口径**：
- AC-29.1 已有封禁记录时外部写入 `{not json`：≤2s 内 `GET /api/bans` 仍为修改前状态，原封禁 IP 仍 429；服务端进程存活；日志与审计含失败记录；坏文件内容未被服务端改写。
- AC-29.2 随后把文件改回合法内容（例如空 records）：≤2s 内生效，状态更新。
- AC-29.3 运行中删除 `bans.json`：≤2s 内原封禁 IP 可登录成功/不再 429，`GET /api/bans` 为空，`bans.json` 被重建为合法空 JSON。
- AC-29.4 用含非法内容（如 `records` 非数组）的 `bans.json` 启动：进程正常启动、管理入口可用、`GET /api/bans` 为空；修复文件后无需重启即加载。
- AC-29.5 `records` 中混有 `failedCount=0` 或 `ip` 无法解析的条目时整份文件判为非法（走保留旧状态路径），不部分应用。

#### R-30 · 封禁记录查询 API（P1 · 首版 · 已确认）
**需求**：`GET /api/bans`（需会话）返回 `{"records":[{"ip","failedCount","permanent","bannedUntil","active","stage","updatedAt"}],"lastLoadedAt":"<UTC RFC3339>"}`，按 `failedCount` 降序、再按 `ip` 升序排列。`active` = 当前是否处于锁定期；`stage` 取值：`counting`（1–4 且无锁定）、`ban_1m`（5–9）、`ban_10m`（10–14）、`permanent`（`permanent=true` 或 `failedCount≥15`）；stage 描述累计档位，即使临时锁定已过期 `active=false`，stage 仍保留累计档位。只读，不提供通过 API 修改/删除封禁记录的端点（运维通过编辑文件热加载）。
**验收口径**：
- AC-30.1 各阶段（1 次、5 次、10 次到期后、15 次）调用 `GET /api/bans`：`failedCount`/`permanent`/`bannedUntil`/`active`/`stage` 与 R-27 派生规则一致；`lastLoadedAt` 为最近一次成功加载/写入时刻。
- AC-30.2 外部修改文件热加载后，`GET /api/bans` ≤2s 内反映新记录且 `lastLoadedAt` 更新。
- AC-30.3 无任何记录时返回 `records: []` 且 200；未登录访问返回 401。

#### R-31 · 认证与封禁事件的审计联动（P0 · 首版 · 已确认）
**需求**：每一次成功的登录、凭据失败的登录（含触发封禁的那一次）、锁定期内被拒的登录、登出，都必须在响应前写入对应审计事件：`auth.login.success`、`auth.login.failure`（含触发封禁的那次，detail 标注封禁档位/到期）、`auth.login.blocked`（锁定期内的拒绝，result=`denied`）、`auth.logout`；包含来源 IP、结果与失败后计数等；审计中不得出现口令或会话 ID。审计写入规则见 R-123。
**验收口径**：
- AC-31.1 依次产生：1 次成功登录、1 次错误登录、触发封禁、锁定期内被拒、登出 → `GET /api/audit` 可查到对应的 `auth.login.success`、`auth.login.failure`（两次：普通失败与触发封禁）、`auth.login.blocked`、`auth.logout` 各一条，字段与 R-119 一致，且均不含口令/会话 ID。
- AC-31.2 触发封禁的失败只记一条 `auth.login.failure`（result=`failure`），不重复记 `auth.login.blocked`。

#### R-32 · 封禁阈值是不可配置的固定策略（P1 · 首版 · 已确认）
**需求**：5 次→1 分钟、10 次→10 分钟、15 次→永久为写死在业务规则中的固定值；不得出现在 `server.json`、实例配置、前端配置项、环境变量、CLI 参数或隐藏调试开关中；任何已登录管理员都无法通过 API 或页面放宽/关闭登录防护。
**验收口径**：
- AC-32.1 `GET /api/config` 的字段集合与 §4.1 完全一致（`values` 恰为 15 个可写字段，`readOnly` 恰为 4 个只读项），不含封禁阈值/时长/开关字段；管理 API 不接受通过 PATCH 配置未知字段（422）。
- AC-32.2 以错误凭据验证第 5、10、15 次触发点与 60s/600s/永久，与配置修改无关；不存在可通过配置"关闭封禁"的路径。

#### R-33 · 并发计数原子性与封禁影响范围（P1 · 首版 · SE 推导）
**需求**：(a) 同一 IP 并发发起多次错误登录：触发封禁阈值前的每一次失败都必须被原子计数（不丢失、不重复、不越级）；恰有一次请求把计数推到阈值并触发对应封禁（返回 429），凡在该封禁生效之后才被处理的并发请求一律按锁定期规则返回 429 `auth.login.blocked` 且不计数；最终 `failedCount` 等于阈值（若并发数未达阈值则等于并发失败数）。(b) 某 IP 被封禁生效时，立即失效该 IP 已签发的全部管理会话（之后其受保护请求返回 401）；其他 IP 的会话不受影响。(c) 封禁只作用于管理入口的登录与会话，不影响任何实例 `proxyPort`/`tunnelPort` 的数据面流量与客户端连接。
**验收口径**：
- AC-33.1 未封禁 IP 并发 4 次错误登录：4 个响应均为 401，最终 `failedCount=4`，无丢失/重复；清零后另一次并发 8 次错误登录：恰有 4 个 401、4 个 429，最终 `failedCount=5`、`bannedUntil` 只按第 5 次设置一次（≈触发时刻+60s），不多次延长；审计中 `auth.login.failure` 5 条、`auth.login.blocked` 3 条。
- AC-33.2 管理员用 IP A 会话登录后，在 IP A 制造第 5 次失败：登录响应 429 后，原会话访问 `GET /api/instances` 返回 401；来自 IP B 的另一会话仍 200。
- AC-33.3 IP A 被封禁期间，经实例代理端口与隧道端口的请求/客户端连接不受影响（数据面请求仍按 R-66…R-85 正常工作）。

### 5.C 实例模型、配置校验与生命周期

> 实例 API 基线（完整 JSON 字段见 §4.2 与 §6.3）：`GET /api/instances`、`POST /api/instances`、`GET /api/instances/{id}`、`PATCH /api/instances/{id}`、`DELETE /api/instances/{id}`、`POST /api/instances/{id}/start`、`POST /api/instances/{id}/stop`、`POST /api/instances/{id}/token/rotate`。除 `GET` 外均需会话与 CSRF 头（R-19）。`{id}` 不存在一律 404 `NOT_FOUND`。

#### R-34 · 实例模型与双端口表征（P0 · 首版 · 已确认）
**需求**：一个实例由唯一不可变 `id`（服务端生成 UUID）、`name`、`proxyPort`（HTTPS 代理入口端口）、`tunnelPort`（客户端 TLS 隧道端口）、单一 `target`（`targetScheme`/`targetHost`/`targetPort`）、安全与限额配置及运行状态组成。**每个实例必须同时表征且仅表征这两个端口**：`proxyPort` 用于代理调用方，`tunnelPort` 用于客户端隧道；二者数值必须不同（R-37）。创建后的实例初始 `status.state="stopped"`、`desiredState="stopped"`、`connectedClients=0`，在 `start` 前不监听任何端口。实例列表按创建时间升序返回。
**验收口径**：
- AC-34.1 创建一个实例后 `GET /api/instances/{id}` 返回的 `proxyPort`、`tunnelPort` 与请求一致且互不相等；`status.state="stopped"`；此时两个端口均不可连接；`GET /api/instances` 含该实例。
- AC-34.2 启动后（R-39）`proxyPort` 提供 HTTPS 代理入口、`tunnelPort` 接受 TLS 隧道客户端；停止后两者同时关闭（R-41）。
- AC-34.3 实例 `id` 在创建后不可通过任何 API 更改；列表按创建顺序稳定排列。

#### R-35 · 实例配置字段、默认值与校验（P0 · 首版 · 已确认）
**需求**：实例可配置字段、类型、默认值、合法范围以 §4.2 为唯一清单。创建（POST）时必填：`name`、`proxyPort`、`tunnelPort`、`targetHost`、`targetPort`；未提供的可选字段取 §4.2 默认值；`tunnelToken` 未提供时由服务端生成。`id`、`status`、`desiredState` 为只读字段，出现在创建或更新请求体中 → 422。任何未知字段 → 422。字段类型错误、越界、枚举非法、名称重复、端口冲突分别按 R-92/R-37 返回；创建校验失败不得产生任何实例（原子）。
**验收口径**：
- AC-35.1 仅提交必需 5 字段创建成功，返回 201，其余字段等于 §4.2 默认值（`compressionLevel=12`、`maxRequestBodyBytes=67108864`、`maxConcurrentRequests=1024`、`heartbeatIntervalSeconds=30`、`targetConnectTimeoutMs=10000`、`targetResponseHeaderTimeoutMs=60000`、`targetTlsInsecure=false`、`ipWhitelist=[]`、`targetScheme="http"`、`tunnelToken` 为 43 字符 base64url）。
- AC-35.2 `name=""`/`"   "`/超过 64 字符、`proxyPort=0`/`65536`/`"abc"`/`1.5`、`targetHost="http://x"`/`"a b"`/`""`、`targetPort` 越界、`targetScheme="ftp"`、`compressionLevel=0/23`、`maxConcurrentRequests=0`、`ipWhitelist=["10.0.0.0/99"]`、`tunnelToken="short"` 均返回 422，`details` 指明字段，实例总数不变。
- AC-35.3 创建时附带 `"id":"x"`、`"status":{}`、`"desiredState":"running"` 或 `"unknownField":1` → 422。
- AC-35.4 `name` 仅首尾空白不同或大小写不同视为重复 → 409 `NAME_CONFLICT`；更新自身名称不受影响。

#### R-36 · 实例 CRUD API 与持久化（P0 · 首版 · 已确认）
**需求**：提供 §5.C 开头列出的 REST 端点：`POST /api/instances` 成功 `201` 返回完整实例；`PATCH /api/instances/{id}` 部分更新成功 `200` 返回完整实例；`GET` 列表/详情 `200`；`DELETE` 成功 `204`；`start`/`stop` 成功 `200` 返回完整实例（含最新 `status`）。实例配置与 `desiredState` 持久化于 `dataDir`，服务端重启后保留（配置与恢复行为见 R-46）。所有成功变更写审计（R-121）。
**验收口径**：
- AC-36.1 创建 → 详情 → PATCH 改 `name`/`ipWhitelist` → 列表反映 → 重启服务端 → 配置仍为新值。
- AC-36.2 POST 成功返回 201 与完整资源（含 `id`、`status`、`desiredState`）；PATCH/start/stop 成功返回 200 与完整资源；DELETE 返回 204 且随后 GET 404。
- AC-36.3 对不存在 id 的 GET/PATCH/DELETE/start/stop/rotate 返回 404 `NOT_FOUND` JSON。
- AC-36.4 创建/更新/删除/启动/停止/令牌轮换均可在 `GET /api/audit` 中查到相应事件（R-121）。

#### R-37 · 端口冲突与唯一性规则（P0 · 首版 · 已确认）
**需求**：端口必须为 1–65535 的整数。一个实例的 `proxyPort` 与 `tunnelPort` 必须不同（否则 `422 VALIDATION_FAILED`，`details` 指向 `tunnelPort`）。任一时刻，`adminPort`（当前生效值：若本次进程有 `--admin-port` 覆盖则以覆盖值为准，否则为持久化值）与所有已持久化实例（无论 stopped 还是 running）的 `proxyPort`/`tunnelPort` 之间不得重复。创建/更新实例、修改 `adminPort` 时若违反：返回 `409` `PORT_CONFLICT`（`details` 指明冲突字段与对象），不产生任何修改。停止不释放端口"占用权"（端口仍属该实例配置）；删除实例后其端口可被其他实例使用。
**验收口径**：
- AC-37.1 创建实例 `proxyPort=20001,tunnelPort=20002` 后：再创建使用 20001 或 20002 的实例 → 409 `PORT_CONFLICT`；同时把 `adminPort` 改为 20001 → 409 `PORT_CONFLICT`。
- AC-37.2 单个实例 `proxyPort==tunnelPort` → 422 `VALIDATION_FAILED`，且不得创建成功。
- AC-37.3 已停止实例的端口仍不可被其他实例配置占用；删除该 stopped 实例后，相同端口可成功创建新实例。
- AC-37.4 以 `--admin-port 20001` 启动时，创建 `proxyPort=20001` 的实例被拒（409）；不带覆盖且持久化 `adminPort≠20001` 时可成功。

#### R-38 · 目标地址校验与"不探测"原则（P1 · 首版 · SE 推导）
**需求**：`targetScheme∈{http,https}`；`targetHost` 为非空合法主机名/IPv4/IPv6（≤253 字符，不含 scheme、路径、查询、端口、空白、`@`）；`targetPort` 为 1–65535。创建/启动实例时**不探测**目标可达性：目标暂时离线也允许创建并成功启动（端口绑定成功即 running）；目标不可达的失败只体现在实际代理请求的 502/504（R-82）。
**验收口径**：
- AC-38.1 以 `targetHost="127.0.0.1"`、`targetPort=<无监听端口>` 创建并启动 → 启动成功 `running`；发起一次代理请求 → 502 `BAD_GATEWAY`（不是启动失败）。
- AC-38.2 `targetHost="https://example.com"`、`"example.com/path"`、`"a b"`、`""` → 422；`targetScheme="ftp"` → 422；`targetHost="localhost"`、`"::1"`、`"127.0.0.1"` 合法。

#### R-39 · 启动实例：绑定双端口且不等待客户端（P0 · 首版 · 已确认）
**需求**：`POST /api/instances/{id}/start` 必须在该实例的 `proxyPort` 与 `tunnelPort` **都已成功绑定并开始接受连接**后才返回 `200`：`status.state="running"`、`status.since` 更新为本次启动时刻、`connectedClients=0`（在没有客户端时）。启动**不得等待任何客户端连接**：零客户端时也立即就绪；`proxyPort` 上 TLS 握手可立即完成，隧道端口监听立即可连接。对已 `running` 的实例再次 start 为幂等 `200`（不重复绑定、不改变 `since`/连接）。启动成功更新 `desiredState="running"` 并写审计 `instance.start`（result=`success`）。
**验收口径**：
- AC-39.1 无任何客户端运行：start 返回 200 且 `status.state="running"`、`connectedClients=0`；此时对 `proxyPort` 发起 HTTPS 请求可达入口并得到 503 `NO_CLIENT_CONNECTED`（R-80），而非连接被拒/挂起；对 `tunnelPort` 可完成 TLS 握手。
- AC-39.2 start 请求返回时，两个端口均已可连接（立即探测连接成功，无额外等待）。
- AC-39.3 对 running 实例重复 start → 200，`connectedClients` 与已建立隧道不受影响，不出现"地址已被占用"。
- AC-39.4 重启后的自动恢复同样不等待客户端（R-46）。

#### R-40 · 启动失败原子性（P1 · 首版 · SE 推导）
**需求**：start 过程中任一端口绑定失败（被其他进程占用或系统拒绝）→ 返回 `409` `PORT_IN_USE`（`details` 指明端口）；实例保持 `status.state="stopped"`、`desiredState="stopped"`、`status.lastError` 写入非空原因；若另一端口已绑定成功必须立即关闭释放，不得残留半开监听或占用；其他实例与管理入口不受影响；写审计 `instance.start`（result=`failure`）。
**验收口径**：
- AC-40.1 外部进程先占用实例的 `tunnelPort`，再 start：返回 409 `PORT_IN_USE`，`status.state="stopped"`、`lastError` 非空；`proxyPort` 未被占用（随后可被其他进程绑定）；释放外部占用后再次 start → 200 running。
- AC-40.2 外部进程占用 `proxyPort` 的对称场景同上；两端口都被占用时同样 409 且无残留监听。
- AC-40.3 该失败不影响同进程其他 running 实例与管理 API；审计有一条 `instance.start` result=`failure`。

#### R-41 · 停止实例、在途处理与端口释放（P0 · 首版 · 已确认）
**需求**：`POST /api/instances/{id}/stop`：立即停止两个端口的 accept（新连接被拒绝/复位）；拒绝/不再接纳新请求；对已经在途的请求给予至多 3 秒宽限完成（宽限期内不主动关闭仍在承载这些请求的隧道），宽限期结束后关闭该实例全部客户端隧道并强制中止剩余请求与连接；**在返回 `200` 之前**两个监听端口必须已完全关闭并可被重新绑定；返回 `status.state="stopped"`、`connectedClients=0`、`since` 更新、`desiredState="stopped"`、`lastError` 清空；写审计 `instance.stop`（result=`success`）。对已 stopped 实例 stop 为幂等 `200`（不改 `since`）。停止后 `proxyPort` 与 `tunnelPort` 的 TCP 连接均被拒绝（连接失败，不是 503）。停止期间已连接的客户端会观察到断开（并按 R-60 重连重试）。
**验收口径**：
- AC-41.1 running 且有在线客户端与空闲隧道时 stop：返回 200 `state="stopped"`、`connectedClients=0`；返回后立即连接两端口均被拒绝；立即重新 start 同端口成功（无"地址已被占用"）。
- AC-41.2 发起一个挂起的长请求（如目标阻塞 30s）期间 stop：在 ≤3s+1s 内返回 200；该请求以错误/连接中断结束；两个端口在返回后已释放。
- AC-41.3 对 stopped 实例再次 stop → 200，`since` 不变。
- AC-41.4 停止一个实例不影响其他 running 实例与管理入口；客户端进程不因服务端 stop 崩溃，并在实例重新 start 后自动恢复连接（R-60）。
- AC-41.5 审计记录 `instance.stop`；`desiredState="stopped"` 持久化，重启后不会自动启动该实例。

#### R-42 · 运行中更新规则：热字段与结构字段（P1 · 首版 · 已确认）
**需求**：对实例的 `PATCH` 先整体校验再应用（原子）。**运行中可修改（热生效，≤2s 对新请求/新连接生效）的字段**：`name`、`ipWhitelist`、`compressionLevel`、`tunnelToken`、`maxRequestBodyBytes`、`maxConcurrentRequests`、`heartbeatIntervalSeconds`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure`。**结构字段**：`proxyPort`、`tunnelPort`、`targetScheme`、`targetHost`、`targetPort`——仅在 `stopped` 时可修改；`running` 时请求体只要包含任一结构字段的不同值，整个 PATCH 返回 `409` `INSTANCE_RUNNING` 且**同请求中的热字段也不得部分生效**（若显式提交与当前值相同的结构字段，视为未修改，允许通过）。`stopped` 时可修改全部可配置字段，校验通过后持久化，端口类修改在下次 start 生效。
**验收口径**：
- AC-42.1 running 实例 PATCH `{"name":"n2","ipWhitelist":["127.0.0.1"]}` → 200，响应为新值；≤2s 后新请求按新白名单执行。
- AC-42.2 running 实例 PATCH `{"name":"n3","targetPort":<新端口>}` → 409 `INSTANCE_RUNNING`；`name` 仍为原值，`targetPort` 仍为原值，后续代理仍转发到旧目标。
- AC-42.3 stop 后 PATCH `{"targetHost":"127.0.0.1","targetPort":<新端口>}` → 200；start 后代理请求转发到新目标。
- AC-42.4 running 实例 PATCH 包含只读字段 `id`/`status`/`desiredState` 或未知字段 → 422 且无任何变更。

#### R-43 · 删除实例（P1 · 首版 · 已确认）
**需求**：`DELETE /api/instances/{id}` 仅允许删除 `status.state="stopped"` 的实例：成功返回 `204`，其配置与 `desiredState` 从持久化存储移除，端口占用权释放（R-37），不影响其他实例；不自动删除该实例关联的历史指标/日志/审计（历史保留）。对 running 实例返回 `409` `INSTANCE_RUNNING`，不停止、不修改、不删除任何内容；对不存在 id 返回 404。成功删除写审计 `instance.delete`。
**验收口径**：
- AC-43.1 running 实例 DELETE → 409 `INSTANCE_RUNNING`；实例仍 running 且继续服务；重启后仍存在。
- AC-43.2 stop 后 DELETE → 204；`GET` 404；列表不含；重启后不复活；其端口可被新实例使用。
- AC-43.3 删除实例后，该实例 ID 的审计/历史指标仍可查询；审计新增 `instance.delete`。

#### R-44 · 运行时端口互斥与释放（P1 · 首版 · SE 推导）
**需求**：运行时任一 TCP 端口同一时刻只能有一个监听者：管理入口（`adminBind:adminPort`）或某个实例的 `proxyPort`/`tunnelPort`。即使配置静态检查通过，绑定阶段遇到外部进程或其他监听者占用也必须失败（R-40 `PORT_IN_USE`），不得出现两个监听者共享、抢占或静默退化。stop/delete/服务端退出释放的端口可立即被重新绑定（含同一实例 restart 与新实例）。
**验收口径**：
- AC-44.1 外部占用实例端口时 start 失败（R-40）；外部释放后 start 成功。
- AC-44.2 stop 后把该端口交给外部监听者可以成功绑定；删除后创建相同端口的新实例并 start 成功。
- AC-44.3 管理入口运行期间，任何实例配置都无法占用生效的 `adminPort`（R-37）。

#### R-45 · 实例独立性与故障隔离（P0 · 首版 · 已确认）
**需求**：同一服务端进程内可同时运行多个实例（至少验证 3 个）。每个实例的监听端口、目标、白名单、压缩级别、令牌、限额、在线客户端集合、运行状态完全独立。任一实例的 stop/start/绑定失败/目标异常/客户端全部断连/触发限额，不得使其他实例停止服务或使管理入口不可用；一个实例的客户端不能处理另一个实例的请求。
**验收口径**：
- AC-45.1 同时运行 3 个实例（各自目标回显不同标识、各自客户端）：分别经三个 `proxyPort` 请求，各自由对应目标响应，无错配；三个实例 `connectedClients` 各自准确。
- AC-45.2 停止/删除/令其启动失败实例 A，同时实例 B、C 的连续请求全部成功，管理入口 API 正常；A 的客户端断开不影响 B、C 的客户端计数。
- AC-45.3 实例 A 的 `tunnelToken` 无法连接实例 B 的 `tunnelPort`（R-50）。

#### R-46 · 重启恢复期望状态（P1 · 首版 · SE 推导）
**需求**：实例 `desiredState` 持久化：`start` 成功后为 `"running"`，`stop` 成功后为 `"stopped"`；启动失败保持 `"stopped"`。服务端启动时，在管理入口可用之后，自动启动所有 `desiredState="running"` 的实例（按创建顺序），重新绑定其 `proxyPort`/`tunnelPort` 并进入 `running`；`desiredState="stopped"` 的保持停止。自动恢复失败的实例：`status.state="stopped"`、`lastError` 非空、`desiredState` 保持 `"running"`（便于下次重启重试或人工 start），不得阻塞管理入口或其他实例恢复。客户端进程在服务端重启期间按 R-60 重连，服务端恢复后自动重新认证并恢复数据面。
**验收口径**：
- AC-46.1 实例 A start、实例 B 创建但不 start；重启服务端：≤10s 内 A 自动 `running` 且两端口可连接，B 仍 `stopped` 且端口未监听。
- AC-46.2 A 的客户端（保持运行）在服务端重启后自动重连；A 自动恢复后经 A 代理请求成功，无需人工 start 或重启客户端。
- AC-46.3 重启前用外部进程占用 A 的 `tunnelPort`：重启后管理入口正常可用、B 正常，A 为 `stopped` 且 `lastError` 非空；释放占用后手动 start A 成功。
- AC-46.4 优雅重启前后 `desiredState` 与配置一致；对 A 执行 stop 后重启，A 不再自动启动。

#### R-47 · 实例运行状态可观察（P1 · 首版 · SE 推导）
**需求**：实例详情/列表/各操作响应中的 `status` 至少包含：`state`（`stopped` | `running`；操作进行中可短暂为 `starting`/`stopping`）、`since`（最近一次进入当前稳定状态的 UTC 时间）、`lastError`（最近一次启动失败原因，成功 start/stop 后清空，否则 `null`）、`connectedClients`（当前已认证在线客户端数）。`connectedClients` 在客户端认证成功/断开后 ≤2s 内反映（正常 FIN 断开 ≤2s；半开连接按心跳 R-59 判定后 ≤2s）。前端每次操作后与轮询刷新时展示最新状态。
**验收口径**：
- AC-47.1 客户端 A、B 先后连接同一实例：`connectedClients` 依次变为 1、2（≤2s）；kill 客户端 A 后 ≤2s 变为 1；停止实例后为 0。
- AC-47.2 start 成功后 `lastError=null`、`state="running"`；随后 stop `state="stopped"`、`connectedClients=0`；启动失败（R-40）后 `state="stopped"`、`lastError≠null`。
- AC-47.3 前端实例列表/详情展示的状态、连接数、`lastError` 与 `GET /api/instances/{id}` 一致（刷新后一致）。

#### R-48 · 管理入口优先，实例恢复不阻塞管理面（P1 · 首版 · SE 推导）
**需求**：服务端启动顺序必须保证管理入口先就绪或与实例恢复并行且互不阻塞：即使某实例端口绑定缓慢/失败或没有任何客户端，管理员也能在 ≤10s 内完成 HTTPS 访问、登录、查看实例与配置。实例自动恢复在后台进行，不等待客户端连接；单个实例恢复失败不拖慢界面与 API。
**验收口径**：
- AC-48.1 预置多个 `desiredState="running"` 实例（其中至少一个端口被外部占用）启动服务端：≤10s 管理入口可登录；API 在 2s 内返回实例列表（失败实例为 stopped+lastError，其余为 running 或恢复中）；不出现管理入口迟迟无法连接。
- AC-48.2 无任何客户端时，管理入口、登录、配置、指标、日志、审计、实例启停全部可用（不依赖数据面流量）。

#### R-49 · 生命周期操作的并发串行化（P1 · 首版 · SE 推导）
**需求**：对同一实例并发发起 start/stop/PATCH/DELETE/token rotate 时，服务端必须按实例串行化或以等价方式保证线性一致：不得出现两个监听者绑定同一端口、状态撕裂（返回 running 但端口未监听，或停止后仍监听）、孤立监听套接字或未定义错误。每个请求的结果必须等价于某个合法的串行执行顺序（成功返回的状态与当时资源一致，冲突者得到 409/404 等明确错误）。不同实例之间可并行。
**验收口径**：
- AC-49.1 同时并发 10 个 start 请求：全部返回 200（幂等）或部分 409，但最终仅有一个实例监听者；`GET` 为 running；两个端口可服务；无端口冲突错误泄漏到后续请求。
- AC-49.2 并发交替 start/stop（各若干）：所有响应为 200/409/404 等已定义状态码；结束后 `GET` 的 `state` 与实际端口是否监听一致（running ⇔ 两端口可连接；stopped ⇔ 两端口拒绝连接）；随后执行一次确定性的 stop 或 start 成功。
- AC-49.3 running 时并发 DELETE + stop：要么 DELETE 409 且实例仍在，要么 stop 成功后 DELETE 204；不出现 500、半删除或端口泄漏。

#### R-50 · 实例与隧道令牌的绑定（P1 · 首版 · SE 推导）
**需求**：`tunnelToken` 属于具体实例：客户端必须连接该实例的 `tunnelPort` 并提交该实例当前的 `tunnelToken`，两者同时匹配才被接纳。实例 A 的令牌在实例 B 的隧道端口无效；无效/缺失令牌的连接在认证阶段被服务端主动拒绝并关闭（不进入 `connectedClients`、不接收任何请求）；错误令牌不能用于探测/转发。修改或轮换 A 的令牌不影响 B 的令牌与在线客户端（R-95）。
**验收口径**：
- AC-50.1 客户端用 B 的令牌连接 A 的 `tunnelPort`：连接被拒/断开，A 的 `connectedClients` 不增加，客户端进程以非零码退出（R-61）；用 A 的令牌则成功。
- AC-50.2 用随机错误令牌或空令牌连接任一实例：均被拒绝，实例保持 running，`connectedClients` 不变，日志/审计记录认证失败（不含令牌明文）。
- AC-50.3 轮换 A 的令牌后：A 的旧在线隧道被断开、旧令牌新连接被拒；B 的在线客户端与令牌继续可用。

#### R-51 · 实例资源外形与响应一致性（P1 · 首版 · SE 推导）
**需求**：所有返回实例对象的端点（列表项、详情、创建、更新、start、stop、rotate）使用同一 JSON 外形：§4.2 全部可配置字段（含 `tunnelToken`）+ 只读 `id`、`desiredState`、`status{state,since,lastError,connectedClients}`；时间字段为 UTC RFC3339；数值为 JSON number、布尔为 JSON boolean。`POST` 返回 `201`，PATCH/start/stop/rotate 返回 `200`，DELETE 返回 `204`；响应体为 `application/json`（204 除外）。`GET /api/instances` 返回 `{"items":[Instance,...]}`。实例对象不得包含管理员口令、会话、CSRF、其他实例的令牌或私钥内容。
**验收口径**：
- AC-51.1 对同一实例分别在创建响应、详情、列表中取对象：可配置字段值与类型一致，均含 `id/desiredState/status` 与 `tunnelToken`。
- AC-51.2 各端点 HTTP 状态码、`Content-Type` 与本节一致；204 无响应体。
- AC-51.3 实例对象中不存在 `password`、`csrfToken`、`session` 等字段；`tunnelToken` 仅出现在需认证的实例 API 响应中。

### 5.D 无界面客户端与隧道连接

#### R-52 · 无界面 CLI 客户端与参数（P0 · 首版 · 已确认）
**需求**：`httpx-client` 是独立 Rust 可执行程序，**没有任何 GUI/窗口/托盘/交互式提问**；给定参数即可在终端或服务管理器前台运行，日志输出到 stdout/stderr。必备参数：`--server-host <host>`（客户端要连接的代理服务器主机名/IP）、`--server-port <port>`（目标实例的 `tunnelPort`）、`--token <token>`（或环境变量 `HTTPPROXY_TUNNEL_TOKEN`，环境变量在 `--token` 缺省时使用）；可选：`--tls-ca <pem 路径>`、`--insecure`（默认关闭）、`--client-id <字符串>`（仅用于日志/排障，不要求唯一）、`--log-level <trace|debug|info|warn|error>`（默认 `info`）、`--help`、`--version`。客户端**不接受**目标地址/映射规则参数（R-56）。未知参数或缺少必填参数：退出码 `4` 并输出用法说明。
**验收口径**：
- AC-52.1 `httpx-client --help` 退出码 0 并列出上述参数；缺 `--server-host` 或 `--server-port` 时退出码 4、不发起连接。
- AC-52.2 以 `--server-host 127.0.0.1 --server-port <tunnelPort> --token <token> --insecure` 启动：无任何窗口/交互提示即开始连接，日志可重定向到文件；进程持续前台运行直到被信号终止。
- AC-52.3 仅通过环境变量 `HTTPPROXY_TUNNEL_TOKEN` 提供令牌也能正常认证；同时提供 CLI 与环境变量时 CLI 优先。
- AC-52.4 `--token` 改为试图指定目标（如 `--target`、`--schema`、`--host`）→ 未知参数退出码 4。

#### R-53 · 隧道 TLS 与客户端证书校验（P1 · 首版 · SE 建议）
**需求**：客户端与实例 `tunnelPort` 之间必须使用 TLS（1.2/1.3）。默认（未指定 `--insecure`）必须验证服务端证书链与主机名：信任系统根证书，或当提供 `--tls-ca <pem>` 时以该 PEM 中的 CA 作为信任锚（同时仍校验主机名与 `--server-host` 匹配）。`--insecure` 仅在显式提供时跳过证书与主机名校验，并在启动日志输出醒目警告。证书/主机名校验失败属于不可重试的配置错误：客户端以退出码 `3` 退出并输出原因（不进入无限重连）。
**验收口径**：
- AC-53.1 使用默认自签证书的实例隧道端口：客户端不带 `--tls-ca`/`--insecure` 启动 → 在 ≤10s 内以退出码 3 退出，日志包含证书校验失败原因；`connectedClients` 不增加。
- AC-53.2 带 `--tls-ca <签发该服务端证书的 CA PEM>` 启动（`--server-host` 与证书 SAN 匹配，如 `localhost`）→ 认证成功，`connectedClients` 变为 1。
- AC-53.3 带 `--insecure` 启动 → 连接成功，日志含"不安全/跳过证书校验"警告；不带 `--insecure` 但指定不匹配的 `--server-host`（如证书仅含 `localhost` 却连接 `127.0.0.1`）→ 退出码 3。
- AC-53.4 服务端仅启用 TLS 1.2/1.3；客户端能完成 TLS 1.3 或 1.2 握手。

#### R-54 · 隧道令牌认证（P1 · 首版 · 已确认）
**需求**：TLS 握手完成后、客户端被计入在线并接收任何请求之前，客户端必须提交 `tunnelToken`；服务端将其与该 `tunnelPort` 所属实例当前的 `tunnelToken` 做恒定时间比较。缺失、不匹配或属于其他实例的令牌：服务端在 ≤2s 内拒绝并关闭连接（不进入 `connectedClients`、不向该连接投递请求、不影响实例状态与其他客户端），记录认证失败日志（不含令牌明文）；客户端按 R-61 以退出码 `2` 退出。令牌只在 TLS 加密通道内传输。
**验收口径**：
- AC-54.1 错误令牌/空令牌/其他实例令牌连接：被拒断开；`connectedClients` 保持原值（或仍为 0）；目标未收到任何请求；实例仍 running。
- AC-54.2 客户端使用错误令牌：≤10s 内退出码 2，日志明确"令牌被拒绝"且不打印完整令牌。
- AC-54.3 正确令牌：认证成功日志出现，`connectedClients` ≤2s 内 +1；此后代理请求才可能被该客户端处理。
- AC-54.4 未完成认证的连接发来的任何业务帧都被忽略/导致断开（由协议测试验证）。

#### R-55 · 在线客户端注册与计数（P1 · 首版 · SE 推导）
**需求**：认证成功的客户端立即注册为该实例的在线客户端，可开始接收请求；`connectedClients`（实例 API `status.connectedClients` 与指标）在认证成功/连接关闭后 ≤2s 内更新。日志记录客户端连接/断开事件（可含 `client-id`、来源 IP、实例 ID，不含令牌）；审计可选记录客户端接入事件（不要求）。`client-id` 仅用于日志，不要求唯一、不影响分发。
**验收口径**：
- AC-55.1 两个客户端使用不同 `--client-id` 连接同一实例：`connectedClients` 依次为 1、2；日志含对应 client-id 与"已认证/已连接"语义；断开后计数回落。
- AC-55.2 客户端认证成功到被计入在线之间的时间 ≤2s。

#### R-56 · 目标由服务端实例配置，客户端不携带目标（P0 · 首版 · SE 建议）
**需求**：请求转发到哪个目标只由**服务端实例配置**（`targetScheme/targetHost/targetPort`）决定；客户端是通用转发执行者，不持有、不接受、不覆盖目标配置。服务端在隧道协议消息中告知客户端某请求要发往的实例目标（或等价机制），客户端只向该目标发起请求。所有实例可共用同一个客户端二进制与同一套参数格式，仅 `--server-port` 与 `--token` 不同。
**验收口径**：
- AC-56.1 同一客户端命令格式分别连接实例 A（目标端口 T1）与实例 B（目标端口 T2）：经 A 的代理请求只到达 T1，经 B 的只到达 T2。
- AC-56.2 修改实例 A 的目标（stop → PATCH `targetPort` 为新端口 → start）：客户端不重启、不改参数，重连后新请求到达新目标、旧目标不再收到新请求。
- AC-56.3 客户端帮助与日志中不存在 target/schema/目标地址类参数；修改客户端本地无法改变目标（无本地目标配置）。

#### R-57 · 隧道多路复用与并发（P0 · 首版 · 已确认）
**需求**：一条已认证隧道连接必须能同时承载多个在途请求并按请求 ID 关联响应：允许乱序完成、普通响应与 SSE 流交错、响应大小不同；不得出现响应错配、串流、丢失或单个慢请求阻塞整条隧道。协议层提供每请求唯一 ID（在连接生命周期内不复用未完成 ID）与流控/背压（`protocol.md` 固定帧格式）。
**验收口径**：
- AC-57.1 单客户端单隧道，对同一实例并发 30 个请求（目标对第 i 个请求延迟 `(30-i)*20ms` 后回显 i）：全部返回各自正确的 i 与状态 200，完成顺序与请求顺序不同也可，无错配。
- AC-57.2 并发 10 个普通请求 + 2 个 SSE 流：普通请求全部快速成功且 SSE 各自收到完整有序的专属事件。
- AC-57.3 并发请求总数与目标实际收到请求数一致（每个请求恰转发一次，不重发）。

#### R-58 · 隧道 zstd 压缩与压缩级别（P1 · 首版 · 已确认）
**需求**：隧道数据（请求/响应/SSE 块）双向使用 zstd 流式压缩（`protocol.md` 固定 Handshake 与压缩帧边界）；级别取所属实例 `compressionLevel`（1–22，默认 12），压缩窗口沿用 origin 映射：1–12→512KB，13–15→1MB，16–18→2MB，19–22→4MB。每帧/每块写后立即 flush，保证 SSE 事件不因压缩批处理产生额外延迟（下游在目标产出后 ≤1s 收到）；接收端可连续解码多帧。运行中修改 `compressionLevel`：≤2s 内对新建隧道连接/新请求生效（允许在 zstd 帧边界切换进行中的隧道），**不得导致正在传输的请求/SSE 内容损坏或错序**。指标按隧道实际线上字节与原始 payload 字节分别计数并可计算压缩率。
**验收口径**：
- AC-58.1 默认级别 12 下发送 1 MiB 可压缩文本请求/响应：内容 SHA-256 一致；`tunnel.bytesOut < tunnel.payloadOut`（输出方向压缩率 `<1`，入方向同理）；指标可读到当前 level=12 与 window=512KB。
- AC-58.2 将实例 `compressionLevel` 分别设为 1 与 22 并请求：均正常转发、内容一致；新连接/请求使用新级别（指标显示 level 变化；级别 22 时窗口 4MB）。
- AC-58.3 进行中的 SSE 流期间修改级别（如 12→3）：该 SSE 继续逐事件完整到达、字节与顺序不变，无断流/校验错误。
- AC-58.4 目标先发事件 1 后阻塞 2s 再发事件 2：下游在事件 1 产出后 ≤1s 内收到它（压缩不引入批处理延迟）。

#### R-59 · 心跳与死连接检测（P1 · 首版 · SE 推导）
**需求**：服务端与客户端在已认证隧道上双向发送心跳，间隔为实例 `heartbeatIntervalSeconds`（默认 30s，范围 1–3600，热生效于新心跳周期/新连接）；心跳为协议层帧，不产生业务请求/响应，不计入目标流量，但计入隧道指标心跳计数。若任一方在 `2 × heartbeatIntervalSeconds` 内未收到对端任何数据（包括心跳与业务帧），即判定该隧道死亡：服务端关闭该连接、将其从 `connectedClients` 移除（≤2s 内反映），实例保持 `running`；客户端判定服务端死亡后关闭连接并按 R-60 重连。心跳发送/接收失败计入错误指标（如 `tunnel.heartbeat`）并写日志。
**验收口径**：
- AC-59.1 `heartbeatIntervalSeconds=1`、连接空闲：间隔约 1s 的多个心跳帧被双方记录/计数，`connectedClients` 保持稳定；空闲 5s 不会掉线。
- AC-59.2 `heartbeatIntervalSeconds=1`，用可控 TCP 中继在认证后切断/静默转发（半开）：服务端在 ≤2×1+2s 内将客户端移出 `connectedClients`，实例仍 running，代理请求转为 503；日志/指标含心跳/连接错误记录。
- AC-59.3 新客户端随后连接仍可成功；心跳帧不导致目标多收请求。

#### R-60 · 客户端自动重连（P1 · 首版 · SE 建议）
**需求**：客户端对**可重试故障**无限自动重连：初始连接被拒/DNS 暂时失败/网络中断/服务端重启/实例停止后重启/心跳超时；退避序列 1s、2s、4s、8s、16s、30s、30s…（认证成功后重置为初始值；可在退避上加少量抖动）。每次重连重新建立 TLS、重新提交令牌认证。对**不可重试错误**（令牌被拒 → 退出码 2；证书校验失败 → 退出码 3；参数错误 → 退出码 4）不重连。收到 SIGINT/SIGTERM 时立即停止重连/关闭连接并以退出码 `0` 退出（≤2s）。
**验收口径**：
- AC-60.1 先启动客户端（实例尚未 start 或服务端未启动）：日志显示连接失败并按退避重试；随后 start 实例/启动服务端，客户端在退避窗口内自动认证成功，`connectedClients` 变 1，无需重启客户端。
- AC-60.2 服务端重启（实例 `desiredState="running"` 自动恢复，R-46）：客户端在 ≤35s 内自动重连并恢复数据面请求成功。
- AC-60.3 实例 stop 再 start：期间客户端日志显示断开/重试且进程不退出；start 后自动恢复。
- AC-60.4 向客户端发送 Ctrl+C/SIGTERM：≤2s 内退出码 0，日志记录正常退出；服务端在 ≤2s 内（正常 FIN）减少 `connectedClients`。

#### R-61 · 客户端退出码与日志（P1 · 首版 · SE 推导）
**需求**：客户端退出码固定：`0` 正常退出（信号）；`2` 令牌被拒绝（含被轮换后的旧令牌）；`3` TLS 证书/主机名校验失败；`4` 参数/用法错误；`1` 其他致命本地错误。连接被拒、超时、DNS 失败、断线均**不退出**（按 R-60 重试）。日志为按行可读文本（stdout/stderr 均可，至少一致输出），每行含 UTC 时间、级别与事件语义（连接中/已连接/认证成功/被拒绝/断开/重试中/退出），`--log-level` 生效；不得打印完整令牌、口令或请求体敏感头（`Authorization`/`Cookie` 不打印）。
**验收口径**：
- AC-61.1 触发各退出条件并核对退出码：错误令牌 → 2；自签证书且未信任 → 3；缺参数/未知参数 → 4；SIGINT → 0。
- AC-61.2 连接被拒场景下客户端持续运行 ≥5s 不退出（除非随后遇到不可重试错误），日志出现多次不同时间的重试记录与退避间隔。
- AC-61.3 客户端日志（含 trace/debug）中不出现令牌完整明文（允许脱敏形式）、不出现任何 `Authorization`/`Cookie` 头值。

#### R-62 · 多客户端与请求分发（P1 · 首版 · SE 建议）
**需求**：同一实例允许 ≥2 个已认证客户端同时在线。每个代理请求只分发给**恰好一个**在线客户端，不得广播或重复执行（非幂等请求副作用只发生一次）；分发采用轮询或等价均衡策略，避免在所有客户端健康时把请求全部压给其中一个。请求一旦交给某个客户端，若该客户端随后失败**不得自动改派重试**（改为 R-81 的 502/流终止）。新请求优先使用仍在线的客户端；所有客户端都断开后回到 503（R-80）。
**验收口径**：
- AC-62.1 两个已认证客户端在线（不同 client-id），顺序发送 20 个普通请求：全部 200；目标总共收到恰好 20 次；两个客户端各自处理的请求数之和为 20 且均 >0（均衡策略下每个 ≥1）。
- AC-62.2 一个客户端断开后，新请求仍由另一个在线客户端成功处理，`connectedClients` 从 2 变 1；无请求丢失或重复。
- AC-62.3 目标为计数型非幂等 POST（每次返回新序号）：20 个并发请求得到 20 个互不相同的序号，序号总数 = 20。

#### R-63 · 客户端断连：实例不退出、保持监听、等待新客户端（P0 · 首版 · 已确认）
**需求**：客户端进程退出、被强杀、TCP FIN/RST、或半开失效时：服务端在正常断开 ≤2s、半开 ≤2×心跳间隔+2s 内感知并移除该客户端；实例状态保持 `running`，**两个监听端口保持监听**，`proxyPort` 对新的请求立即返回 503（R-80，不挂起、不关闭监听、不自动 stop/restart 实例），`tunnelPort` 继续接受新客户端 TLS 连接；无需管理员干预。若还有其他在线客户端，流量继续由它们服务。客户端离线期间实例不进入 `error`/`stopped`，`lastError` 不变。
**验收口径**：
- AC-63.1 单客户端在线并成功请求一次；强杀客户端进程：≤2s 内 `connectedClients` 变 0，实例仍 `running`，端口仍监听；紧随其后的代理请求在 ≤2s 内得到 503 `NO_CLIENT_CONNECTED`（而非连接拒绝或一直挂起）。
- AC-63.2 客户端离线保持 10s 以上：实例状态仍 `running`、`lastError=null`；`tunnelPort` 仍可完成新的 TLS 握手；管理 API 可正常查询。
- AC-63.3 两个客户端时强杀其中一个：另一个继续服务，请求全部成功，`connectedClients` 减 1。
- AC-63.4 客户端断连不触发实例异步重启/端口重绑；日志记录客户端断开事件与原因。

#### R-64 · 新客户端接入即恢复（P0 · 首版 · 已确认）
**需求**：在实例 `running` 且无在线客户端（或仍有其他客户端）时，启动新客户端（或旧客户端自动重连）连接该实例 `tunnelPort`：认证成功后即成为可用客户端，后续代理请求自动恢复经新客户端转发并成功；**无需重启/重新 start 实例，无需修改任何配置**。该"断连 → 等待 → 新客户端接入 → 恢复"循环必须可重复 ≥3 轮。
**验收口径**：
- AC-64.1 强杀客户端 1 → 503 → 启动全新客户端 2（同端口同令牌）→ `connectedClients` 变 1 → 下一次代理请求 200 且目标收到请求；实例 `since` 未变（未重启）。
- AC-64.2 重复 AC-64.1 三轮：每轮恢复成功，无端口/状态异常，最终 `connectedClients` 与存活客户端数一致。
- AC-64.3 旧客户端（自动重连模式）在实例保持 running、自身进程未重启的情况下，服务端侧被移出后能自动重新认证并恢复服务（与 R-60 联动）。

#### R-65 · 客户端安全与运行约束（P1 · 首版 · SE 推导）
**需求**：`--insecure` 默认关闭且启用时输出警告；令牌仅从 `--token` 或环境变量读取，不写入任何客户端本地文件、日志或进程输出（脱敏允许）；客户端不监听任何本地端口、不充当代理服务器；客户端不使用 GUI 库；请求并发处理不得阻塞隧道读循环（慢目标请求不阻止读取其他请求的响应/心跳）。
**验收口径**：
- AC-65.1 使用 `--insecure` 时日志首屏有明确不安全警告；默认模式无此警告。
- AC-65.2 客户端全程日志（含 debug/trace）与临时文件中无完整令牌明文；进程不打开监听端口（可由系统工具/日志验证）。
- AC-65.3 一个请求在目标处阻塞 3s，同时另一请求快速返回：快速请求在 ≤1s 内完成；心跳不中断。

### 5.E 代理数据面语义

> 以下"代理请求"均指调用方以 HTTPS 访问运行中实例的 `https://<server>:<proxyPort><path>?<query>`；除非特别说明，"目标"指该实例 `target` 对应的本地服务，请求经在线客户端转发。代理自身生成的错误响应（除白名单 403）统一为 `application/json; charset=utf-8`，体为 `{"error":{"code":"<机器码>","message":"<可读说明>"}}`（R-85）。

#### R-66 · 代理入口仅 HTTPS（P0 · 首版 · 已确认）
**需求**：实例 running 时 `proxyPort` 仅接受 TLS（TLS 1.2/1.3，证书为 R-04 的服务端证书）；调用方以 HTTPS 发送 HTTP/1.1 请求。明文 HTTP 请求到 `proxyPort` 不得得到任何 HTTP 响应。入口独立于管理入口：不要求管理员会话/Cookie，不套用管理登录封禁。
**验收口径**：
- AC-66.1 以信任服务端证书的 HTTPS 客户端访问 `https://127.0.0.1:<proxyPort>/...` 成功得到代理响应；向该端口发送明文 HTTP 请求无 HTTP 响应。
- AC-66.2 不带任何管理 Cookie 的代理请求正常转发；管理入口被某 IP 登录封禁时，该 IP 的代理请求照常工作（R-33）。
- AC-66.3 TLS 1.2 与 1.3 客户端均可连接；TLS 1.0/1.1 不可用。

#### R-67 · 单目标转发、路径保真与防开放代理（P0 · 首版 · 已确认）
**需求**：实例把每个请求转发到 `targetScheme://targetHost:targetPort` + 入站请求的**原始 path 与 query**（直接使用请求行中的 raw request-target，若为 absolute-form 则仅取其 path+query）。必须保留：percent-encoding 原样（大小写与 `%2F` 等不重编码）、重复斜杠、点段、空 query/`?`、查询参数顺序与重复键。**任何情况下都不得**根据 `Host` 头、absolute-form URI 中的 authority、`X-Forwarded-*` 等改变转发目标（防开放代理/SSRF）；目标基址不含路径前缀，`targetHost/targetPort` 是唯一路由依据。
**验收口径**：
- AC-67.1 目标回显请求行 URI：请求 `/echo%2F1//a/../b?x=%20&x=2&y=` 时目标收到的 request-target（path+query）与原始值逐字符一致（含 `%2F`、`%20` 大小写与重复 `x`）。
- AC-67.2 向代理发送 `GET https://evil.example:444/abs/path?q=1 HTTP/1.1`（absolute-form，Host 为代理自身或 `evil.example`）：请求被转发到实例配置目标（路径 `/abs/path?q=1`），绝不连接 `evil.example:444`；目标回显的 Host 为实例配置目标。
- AC-67.3 请求带 `Host: evil.example` 与 `X-Forwarded-Host: evil.example`：仍转发到配置目标；代理不自造 `X-Forwarded-*` 头。
- AC-67.4 实例目标为 `targetHost=127.0.0.1,targetPort=T` 时，抓包/目标日志确认仅连接 `127.0.0.1:T`。

#### R-68 · 方法支持与 CONNECT 拒绝（P0 · 首版 · 已确认）
**需求**：支持方法集合固定为 `GET`、`HEAD`、`POST`、`PUT`、`PATCH`、`DELETE`、`OPTIONS`（大小写按 HTTP 规范；HTTP 方法区分大小写，其他/未知方法一律拒绝）。`CONNECT` 及任何其他方法（如 `TRACE`、`BREW`）返回 `405` JSON `METHOD_NOT_ALLOWED` 并带 `Allow: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`，**绝不转发到目标**。对受支持方法，方法原样送达目标；`HEAD` 的响应不携带响应体但保留目标给的 `Content-Length`/`Content-Type` 等头语义。
**验收口径**：
- AC-68.1 对 7 个受支持方法逐一请求目标回显：目标收到的方法与请求一致、状态 200、响应体语义正确（HEAD 无体）。
- AC-68.2 `CONNECT evil.example:443 HTTP/1.1` 到 `proxyPort` → 405 `METHOD_NOT_ALLOWED`，目标未收到任何请求/连接；`TRACE`、`BREW` 同样 405。
- AC-68.3 405 响应带 `Allow` 头列出上述 7 个方法；响应为 JSON 错误信封。

#### R-69 · 请求体完整接收、保真与缓冲（P0 · 首版 · 已确认）
**需求**：请求体（无论 `Content-Length` 还是 `Transfer-Encoding: chunked`）在入口完整接收并通过 `maxRequestBodyBytes` 校验后，再经隧道转发给客户端发往目标；字节原样（含二进制/空体/8 MiB 级大 Body），不截断、不改写、不自动解压请求体。首版不做请求体流式上传（换取超限时目标绝不收到请求，R-74）。
**验收口径**：
- AC-69.1 发送 1 MiB 随机二进制 POST 体：目标收到的字节 SHA-256 与发送一致，`Content-Length` 正确，方法/路径保留。
- AC-69.2 以 chunked 方式（无 `Content-Length`）发送任意分块二进制体：目标收到的解码后字节完全一致。
- AC-69.3 空请求体（POST `Content-Length: 0` 与无体 GET）目标收到长度为 0 的体；请求体大小正确计入 `http.requestBytes`（R-101）。

#### R-70 · 请求头转发策略（P1 · 首版 · 已确认）
**需求**：转发给目标前，从入站请求头中移除（名称大小写不敏感）：`connection`、`content-length`、`expect`、`host`、`upgrade`、`transfer-encoding`、`proxy-authorization`、`proxy-connection`、`keep-alive`、`te`、`trailer`，以及 `Connection` 头中逐项列出的头名、HTTP/2 伪头（以 `:` 开头）。代理重写 `Host` 为目标的 authority：`targetHost`（若目标端口为 scheme 默认端口 80/443）或 `targetHost:targetPort`（非默认端口）。其余头原样透传（含自定义 `X-*`、多值头、`Authorization`/`Cookie`/`Accept-Encoding`/`Content-Type`），不新增、不删除、不改值（除 `Host`/`Content-Length`/`Transfer-Encoding` 由 HTTP 栈重建外）。**不得**自行添加 `X-Forwarded-For`/`X-Forwarded-Proto` 等头。
**验收口径**：
- AC-70.1 发送自定义头 `X-Custom: a`、多值 `X-Multi: 1` 与 `X-Multi: 2`、`Authorization: Bearer t`：目标收到的自定义头与多值完整，`Authorization` 值一致。
- AC-70.2 发送 `Connection: X-Hop` + `X-Hop: drop`、`Proxy-Connection: keep-alive`、`Keep-Alive: timeout=5`、`Upgrade: websocket`、`TE: trailers`、`Proxy-Authorization: x`：目标均未收到这些头；`Host` 等于目标 authority（默认端口名或 `host:port`）。
- AC-70.3 目标未收到任何 `X-Forwarded-*` 头（除非调用方自己发送，则原样透传，代理不添加）。

#### R-71 · 响应状态码与响应头保真（P0 · 首版 · 已确认）
**需求**：目标返回的状态码原样作为下游状态码（包括 2xx/3xx/4xx/5xx；目标重定向不自动跟随）。响应头复制给下游时移除（大小写不敏感）：`connection`、`keep-alive`、`proxy-authenticate`、`proxy-authorization`、`te`、`trailer`、`transfer-encoding`、`upgrade`、`Connection` 中列出的头与 HTTP/2 伪头；其余头（`Content-Type`、`Content-Encoding`、`Content-Length` 语义、`Cache-Control`、`ETag`、`Set-Cookie` 多值、`X-*` 等）名称/值/多值原样保留。代理不得自动解压响应体、不得自动增删 `Content-Encoding`，也不得替调用方请求压缩（不自行添加 `Accept-Encoding`）。`Content-Length` 与分块边界由入口 HTTP 栈按实际下发方式重建，但消息体语义（长度/结束）必须与目标一致。
**验收口径**：
- AC-71.1 目标返回 `201`、`302`（带 `Location`）、`404`、`503` + 自定义头 `X-Resp: v` + 多值 `Set-Cookie: a=1`、`Set-Cookie: b=2`：下游收到的状态码、`Location`、`X-Resp`、两条 `Set-Cookie` 均原样（302 不被跟随内化为 200）。
- AC-71.2 目标返回 `Content-Encoding: gzip` 的压缩字节：下游收到相同 `Content-Encoding` 头与逐字节相同的 gzip 字节（不透明传输）；目标回显收到的 `Accept-Encoding` 证明代理未擅自添加（除非调用方发送）。
- AC-71.3 目标响应含 `Connection: X-Remove` + `X-Remove: 1`、`Keep-Alive`、`Upgrade`、`Proxy-Authenticate`：下游均未收到这些 hop-by-hop 头，其余自定义头完整。
- AC-71.4 `HEAD` 响应：下游无响应体，状态与头正确。

#### R-72 · 响应体字节保真（P0 · 首版 · 已确认）
**需求**：普通（非 SSE）响应体经代理后与目标发送的字节完全一致：二进制随机数据、NUL/高位字节、空体（204/304/空 200）、大文本、已压缩内容（gzip/br/deflate）一律不透明传输，不做字符集转换或换行转换。
**验收口径**：
- AC-72.1 目标返回 256 KiB 随机二进制（含 `0x00/0xFF`）：下游逐字节一致（SHA-256 相等）。
- AC-72.2 目标返回 `204 No Content`、`304 Not Modified`（无体）与空体 200：下游状态/无体语义正确，不凭空产生响应体。
- AC-72.3 目标返回 gzip 字节：下游收到的 gzip 字节 SHA-256 与目标输出一致，可被标准 gzip 解码还原。

#### R-73 · 大 Body 往返（P1 · 首版 · 已确认）
**需求**：在默认 `maxRequestBodyBytes=64 MiB` 下，支持至少 8 MiB 请求体 + 8 MiB 响应体的二进制数据经代理往返（客户端侧可完整缓冲普通响应后回传），字节完全一致；不得因默认缓冲区过小截断或 OOM。更大上限（至 1 GiB 配置上限）不要求功能性测试全覆盖，但不得超过配置上限接收。
**验收口径**：
- AC-73.1 发送 8 MiB 随机体到回显 SHA-256 的目标：目标报告收到长度 8 MiB 且哈希等于发送值；响应返回的 8 MiB 摘要/回显体（或目标返回 8 MiB 随机体）SHA-256 与期望一致。
- AC-73.2 同一实例紧接着处理一个小请求正常成功；服务端与客户端内存无明显异常（进程存活）。

#### R-74 · 请求体超限返回 413（P1 · 首版 · 已确认）
**需求**：请求体（按 `Content-Length` 声明或实际读取字节计）超过实例 `maxRequestBodyBytes`：代理返回 `413` JSON `PAYLOAD_TOO_LARGE`，**不得**把该请求经隧道转发给客户端/目标（目标收不到任何该请求的数据）；入口停止读取或关闭连接以避免无限读取；不崩溃、不泄漏并发名额；指标按 R-101 记录。边界值：体长 == 上限允许，体长 == 上限+1 拒绝。
**验收口径**：
- AC-74.1 设 `maxRequestBodyBytes=1024`：发送 1024 字节 POST → 正常转发；发送 1025 字节（带 Content-Length）→ 413 `PAYLOAD_TOO_LARGE`，目标计数不变；chunked 发送 2048 字节 → 413，目标计数不变。
- AC-74.2 413 后同一实例后续正常请求成功；实例状态仍 running；指标 `http.requests` +1、`requests.failed` +1、状态类 4xx +1（R-101）。

#### R-75 · SSE 流式首包、逐事件与正常结束（P0 · 首版 · 已确认）
**需求**：目标响应头 `Content-Type` 的任一值包含 `text/event-stream`（大小写不敏感，如 `text/event-stream; charset=utf-8`）时进入 SSE 流式模式：目标响应头到达后立即把状态码与（过滤后的）响应头下发给下游，不等待响应体结束；目标每产出一段数据，客户端/代理立即经隧道转发并在下游写出+flush，**不得整包缓冲到流结束**；事件顺序与字节与目标输出完全一致（含 `event:`、`data:`、`id:`、`retry:`、注释行、空行与多字节 UTF-8 跨块）；流正常结束时下游以合法的 HTTP 消息结束（chunked 终止块或等价）并保持连接语义正确；SSE 流的长度不设总超时（R-82 只约束到响应头）。
**验收口径**：
- AC-75.1 目标先发送响应头与事件 1，然后阻塞 2s 再发送事件 2、事件 3 并结束：下游在目标发送事件 1 后 ≤1s 内已可读到事件 1（流未结束时响应头已到）；全部事件拼接字节与目标输出逐字节一致、顺序一致。
- AC-75.2 `Content-Type: text/event-stream; charset=UTF-8` 与大小写变体 `Text/Event-Stream` 均触发流式模式；普通 `application/json` 不触发（整包）。
- AC-75.3 目标流正常结束后，下游读取到流结束（无悬挂）；持续 5s 的 SSE 在 `targetResponseHeaderTimeoutMs=200` 时也不会被 504 中断（超时只作用于响应头之前）。

#### R-76 · SSE 中断、取消传播与指标（P1 · 首版 · 已确认）
**需求**：SSE 期间下游客户端断开 → 代理/客户端必须取消对目标的该请求（关闭连接，目标侧可观察到写失败/对端关闭，≤2s 内停止为其工作）并释放并发名额；目标中途断开/异常结束 → 下游流被终止（连接关闭/读取异常），不得无限挂起；隧道客户端在流中途断开 → 下游流被终止；以上情形指标分别按 started/completed/aborted 正确累计（R-103）。
**验收口径**：
- AC-76.1 目标无限发送 SSE；下游读完 2 个事件后主动断开：≤2s 内目标侧检测到连接关闭/写失败并停止；该流计入 `sse.streams.aborted` +1、`requests.failed` +1、并发在途数回落。
- AC-76.2 目标发送 2 个事件后直接强制关闭底层连接（异常结束）：下游在 ≤2s 内观察到流终止（非一直等待）；不误计为 completed。
- AC-76.3 SSE 流中途杀掉客户端进程：下游在 ≤5s 内观察到流终止；实例保持 running；其他请求/新客户端恢复（R-63/R-64）。
- AC-76.4 正常结束的 SSE：`sse.streams.started` 与 `completed` 各 +1、`aborted` 不变；事件数与字节数与目标输出一致。

#### R-77 · 慢消费者不阻塞其他请求与内存有界（P1 · 首版 · SE 推导）
**需求**：某条 SSE 流的下游停止读取（慢/卡住消费者）而目标持续产出时：不得无限阻塞同一实例其他请求（其他正常请求在正常负载下 ≤5s 完成）；服务端/客户端对该流的缓冲必须有界（采用背压，达到高水位后暂停读取目标/客户端，内存不随事件总量无限增长；极端情况下允许断开最慢的流）；隧道读循环不得被单个慢流阻塞。
**验收口径**：
- AC-77.1 下游对一个持续 SSE 流暂停读取 5s（期间目标持续产出 ≥10 MiB 数据），同时发送 3 个普通请求：普通请求均在 ≤5s 内成功；服务端/客户端进程存活、内存不持续线性增长（记录前后 RSS 变化在合理范围）。
- AC-77.2 恢复读取或下游断开后系统恢复正常：断开情形流被取消（R-76），并发名额释放；新 SSE 流正常。

#### R-78 · 并发请求正确性（P1 · 首版 · 已确认）
**需求**：单实例（可单客户端）能正确并发处理 ≥50 个在途请求，包含不同大小请求/响应与 SSE；每个请求的结果只与其自身数据对应；响应可乱序完成；不得因并发出现错配、串流、截断、连接重置或 5xx。并发规模在 `maxConcurrentRequests` 以内。
**验收口径**：
- AC-78.1 并发 50 个请求（混合：30 个 1 KiB–256 KiB 随机会话 body、10 个延迟乱序、10 个 SSE 各 5 个事件）：全部成功；每个响应的 ID/哈希/事件与该请求期望一致；无串流。
- AC-78.2 混合并发结束后再来一个普通请求成功；`connectedClients` 与实例状态正常；`requests.inFlight` 回落为 0（指标）。

#### R-79 · 并发上限：超限快速 503（P1 · 首版 · SE 推导）
**需求**：每个实例独立限制在途请求数 `maxConcurrentRequests`（默认 1024）。在途数（已接纳、尚未完成响应写出/流结束的请求）达到上限时，新到请求不得转发给客户端/目标，立即（≤1s）返回 `503` JSON `CONCURRENCY_LIMIT`；在途请求完成（成功/失败/取消）后名额释放，新请求自动恢复可接纳；一个实例触顶不影响其他实例。该拒绝计入 `http.requests`、`requests.failed` 与状态类 5xx，不计入 `target.requests`（R-101）。
**验收口径**：
- AC-79.1 设 `maxConcurrentRequests=2`，目标对 `/slow` 阻塞 1.5s：同时发 2 个 `/slow`（均最终 200）并立即发第 3 个请求 → 第 3 个在 ≤1s 内返回 503 `CONCURRENCY_LIMIT`，目标只收到 2 次 `/slow`；2 个完成后新请求 200。
- AC-79.2 实例 A 触顶时实例 B 的请求正常；A 的实际并发名额/目标并发峰值=2（`runtime.inflight()`≤2、`target.inFlight` 峰值=2、目标同时收到的在途 `/slow` 数≤2）。注（SE t78 R-02 裁定、PM 同意，2026-12-21）：`gaugePeaks.requests.inFlight` 是 metrics 层“已 `request_admitted` 且未终态”的观测口径；被 `CONCURRENCY_LIMIT` 拒绝的请求在 `request_admitted`→`try_acquire` 失败→`request_failed_ctx` 窗口内短暂计入在途，故 `gaugePeaks.requests.inFlight` 允许 `> maxConcurrentRequests`（例如 maxConcurrentRequests=2 时实测可为 3，多线程并发拒绝的瞬时峰值还可更高），不得以 `gaugePeaks.requests.inFlight == maxConcurrentRequests` 作为通过条件；该拒绝仍按 R-79 计入 `http.requests`、`requests.failed` 与状态类 5xx。
- AC-79.3 SSE 长流占用名额：流结束后名额释放（`requests.inFlight` 回落）。

#### R-80 · 无在线客户端：快速 503（P0 · 首版 · 已确认）
**需求**：实例 `running` 但 `connectedClients==0` 时，对 `proxyPort` 的任何合法代理请求必须在 ≤2s 内返回 `503` JSON `NO_CLIENT_CONNECTED`（不挂起直到客户端出现，不关闭监听，不使实例退出）；请求体不转发（目标未收到任何内容）。一旦有客户端认证成功，后续新请求自动成功（R-64）。503 计入 `http.requests`、`requests.failed`、5xx，不计 `target.requests`。
**验收口径**：
- AC-80.1 start 实例但无客户端：GET/POST 请求均在 ≤2s 内得到 503 `NO_CLIENT_CONNECTED`；目标未收到请求；实例仍 running、两端口仍监听。
- AC-80.2 在请求等待期间（不存在等待；返回后）启动客户端认证成功：下一次请求 200；503 响应不会被"补发"到新客户端。
- AC-80.3 该 503 为 JSON 错误信封且带 `Content-Type: application/json; charset=utf-8`；状态类 5xx 与 `requests.failed` 增加（R-101）。

#### R-81 · 请求已派发给客户端后客户端断连：502 / 流终止（P0 · 首版 · 已确认）
**需求**：请求已交给某在线客户端，随后该客户端进程退出/断开/心跳死亡，而下游尚未收到任何响应头：代理必须在 ≤5s 内向该下游请求返回 `502` JSON `BAD_GATEWAY`（不得一直挂起）；若已开始向该下游发送响应（SSE 已发头/部分事件），则终止该下游连接（读取方观察到连接中断/提前结束），不得伪装正常完成。**不得自动把该请求重发给其他客户端**（避免非幂等副作用重复）。其他在线客户端上的在途请求与新请求不受影响；该请求计 `requests.failed`（或 SSE `aborted`）并释放并发名额。
**验收口径**：
- AC-81.1 目标收到请求后阻塞不响应；确认请求已被客户端接收后强杀该客户端：下游在 ≤5s 内收到 502 `BAD_GATEWAY`；目标计数为 1（无重发）；`requests.inFlight` 回落。
- AC-81.2 SSE 流已向下游发送响应头与事件 1 后强杀客户端：下游流在 ≤5s 内异常终止（读取到错误/截断），不是正常结束；`sse.streams.aborted` +1。
- AC-81.3 两个客户端时仅一个被杀：由另一客户端处理的在途请求与新请求全部成功；被中断的那个请求 502；无重复执行。

#### R-82 · 目标错误分类映射与超时（P1 · 首版 · 已确认）
**需求**：客户端访问目标的失败按下述规则映射为下游可观察结果（由服务端生成 JSON 错误响应，R-85）：
| 目标侧情形 | 下游结果 | 机器码 |
|---|---|---|
| 连接被拒、DNS 解析失败、目标 TLS 证书校验失败（`targetTlsInsecure=false`）、目标在响应头前重置/返回畸形响应 | `502` | `BAD_GATEWAY` |
| 建立目标连接超过 `targetConnectTimeoutMs`（默认 10000） | `504` | `GATEWAY_TIMEOUT` |
| 请求已发出，等待目标响应头超过 `targetResponseHeaderTimeoutMs`（默认 60000） | `504` | `GATEWAY_TIMEOUT` |
| 目标正常返回任意状态码（含 4xx/5xx） | 原样透传该状态码/头/体 | 不生成代理错误 |
| 已收到响应头后（普通响应体传输中/SSE 流中）目标断开 | 普通响应：下游中止/截断（不可伪装完整成功）；SSE：流终止（R-76） | — |
超时只计算到目标响应头到达为止；SSE 响应头到达后不设总时长超时。目标返回 4xx/5xx 属于中继完成：`requests.completed` +1、`target.*` 记录对应状态类，不计入 `target.failures`/`requests.failed`。上述 502/504 计入 `requests.failed`、`target.failures`/相应错误类、状态类 5xx。
**验收口径**：
- AC-82.1 目标端口无监听 → 502 `BAD_GATEWAY`；目标接受连接后阻塞：设 `targetResponseHeaderTimeoutMs=300` → 下游约 0.3–2s 内收到 504 `GATEWAY_TIMEOUT`；设 `targetConnectTimeoutMs=200` 且目标是不可达黑洞地址（如 `10.255.255.1`，测试视环境）→ 504（或按 OS 立即报错则 502，记录实际）。
- AC-82.2 目标返回 503 + 自定义体：下游收到原样 503 与体；指标 `requests.completed` 与 `target.5xx` 增加、`target.failures` 不增加。
- AC-82.3 目标对 `https` 且自签证书：`targetTlsInsecure=false` → 502；热改 `targetTlsInsecure=true` → ≤2s 后新请求成功（200）。
- AC-82.4 目标先返回 200 + SSE 头后挂起 3s（配置 `targetResponseHeaderTimeoutMs=300`）：流不被 504 中断，后续事件正常到达。

#### R-83 · IP 白名单执行与热生效（P1 · 首版 · 已确认）
**需求**：每个代理请求在进入转发处理前按 `proxyPort` 的 TCP 来源 IP 与所属实例的 `ipWhitelist` 匹配：单 IP 精确匹配或 CIDR 前缀匹配（IPv4/IPv6 各自族内匹配，IPv4-mapped IPv6 按规范化 IPv4 处理）；忽略空白项与 `#` 注释项；有效列表为空时白名单关闭、全部放行。未命中 → 立即返回 `403`、`Content-Type: text/plain`、响应体严格为 `Forbidden: IP not allowed`（沿用 origin），不读取/不转发请求体，不联系目标，计 `http.blocked` 与 per-IP `blocked`，写日志；不记 `http.requests`。通过实例 PATCH 修改 `ipWhitelist` 后 ≤2s 内对新请求生效，无需重启实例或服务端。白名单仅作用于实例 `proxyPort`，不作用于管理入口与 `tunnelPort`。
**验收口径**：
- AC-83.1 设 `ipWhitelist=["10.0.0.0/8"]`：本机 `127.0.0.1` 经 `proxyPort` 请求 → 403，体为 `Forbidden: IP not allowed`，目标未收到请求；从 `::1` 或加入 `127.0.0.1` 后命中放行。
- AC-83.2 白名单 `["127.0.0.0/8","::1"]`、`["127.0.0.1","# c",""]` 均可命中 `127.0.0.1`；`["127.0.0.2"]` 不放行 `127.0.0.1`。
- AC-83.3 running 中 PATCH `ipWhitelist=["10.0.0.0/8"]`：≤2s 后新请求 403；再 PATCH 为 `[]`：≤2s 后恢复 200；全程无需重启实例。
- AC-83.4 同一时刻管理入口登录从 `127.0.0.1` 不受该实例白名单影响；该实例的 `tunnelPort` 接受客户端连接不受白名单影响。

#### R-84 · 目标 HTTPS 与 `targetTlsInsecure`（P1 · 首版 · SE 推导）
**需求**：`targetScheme="https"` 时客户端以 TLS 连接目标并转发（SNI 使用 `targetHost`，证书主机名校验按 `targetHost`）；默认 `targetTlsInsecure=false` 时使用系统信任根校验证书链与主机名，校验失败映射 502；`targetTlsInsecure=true` 时跳过证书链/主机名校验（用于自签目标/验收环境），并对新请求 ≤2s 热生效。HTTPS 目标的普通响应、SSE、错误映射与 HTTP 目标一致。
**验收口径**：
- AC-84.1 自签 HTTPS 目标：默认配置下请求 → 502 `BAD_GATEWAY`；PATCH `targetTlsInsecure=true` → ≤2s 后同请求 200 且内容正确；SSE 正常。
- AC-84.2 目标为受信任证书（或测试 CA 被系统信任时）→ 默认配置即可成功。
- AC-84.3 `targetScheme="https"` 且目标实际为明文 HTTP 端口 → 502 `BAD_GATEWAY`（不挂起）。

#### R-85 · 代理错误响应格式与不泄露内部信息（P2 · 首版 · SE 推导）
**需求**：代理自身生成的错误（除白名单 403 为 `text/plain` 固定体）统一为 `Content-Type: application/json; charset=utf-8`，体 `{"error":{"code":"<CODE>","message":"<可读中文/英文说明>"}}`，机器码固定集合：`NO_CLIENT_CONNECTED`(503)、`CONCURRENCY_LIMIT`(503)、`METHOD_NOT_ALLOWED`(405，附 `Allow` 头)、`PAYLOAD_TOO_LARGE`(413)、`BAD_GATEWAY`(502)、`GATEWAY_TIMEOUT`(504)。错误体不得包含堆栈、源文件路径、令牌、会话、内部目标配置以外的敏感信息；目标自己返回的错误体原样透传、不改写。
**验收口径**：
- AC-85.1 触发 6 类代理错误：状态码、`Content-Type`、`error.code` 与本节映射一致；体为合法 JSON 且无 `stack`/`panicked at`/文件路径。
- AC-85.2 目标返回的自定义 500 JSON/文本体原样到达下游（不被替换为代理错误信封）。
- AC-85.3 任何代理错误响应体/头中不出现实例 `tunnelToken`、管理员会话、CSRF token 或目标主机配置之外的内部信息。

### 5.F 配置全量可管与生效语义

#### R-86 · 配置规范清单与唯一来源（P0 · 首版 · 已确认）
**需求**：§4.1 与 §4.2 是本项目配置项的**唯一规范清单**；所有服务端配置项均可经管理 API 读取，所有可写项均可经管理 API 与前端页面修改；所有实例可配置字段均可经实例 API 与前端实例表单查看/编辑。后端 `server.json`/`instances.json` 是持久化来源，管理 API/前端是唯一受支持的写入路径（`bans.json` 例外，见 R-28）。不存在"只存在于环境变量/命令行/代码常量、前端看不到也改不了"的服务端业务配置（部署级的 `dataDir`/`staticDir` 以只读方式在配置页展示）。未知字段一律 422。
**验收口径**：
- AC-86.1 对照 §4.1：15 个可写服务端字段全部出现在 `GET /api/config`、可被 `PATCH /api/config` 修改并出现在前端配置页；4 个只读展示项出现且不可改。
- AC-86.2 对照 §4.2：除只读 `id`/`status`/`desiredState` 外，全部字段可在创建/编辑实例时通过 API 与前端表单设置并回读一致。
- AC-86.3 向 `PATCH /api/config` 或实例 API 提交清单外字段 → 422，且不产生任何修改。

#### R-87 · 服务端配置 API：GET / PATCH 与待重启标记（P0 · 首版 · 已确认）
**需求**：`GET /api/config`（需会话）返回：`values`（§4.1 的 15 个持久化可写字段当前值）、`effective`（本次进程实际生效的 `adminBind/adminPort/staticDir/dataDir/metricsDbPath/version` 及热生效字段当前值）、`pendingRestart`（已保存但尚未在当前进程生效的"重启生效"字段名数组）、`applyMode`（每个可写字段 `"hot"` 或 `"restart"`）、`readOnly`（`dataDir/staticDir/metricsDbPath/version`）。`PATCH /api/config` 接受上述 15 个可写字段的任意子集（部分更新），整体校验通过后原子应用并落盘，成功返回 `200` 且返回体与 `GET` 同构；任一字段非法则 `422` 且全部不生效、不落盘。
**验收口径**：
- AC-87.1 全新启动的 `GET /api/config`：`values` 等于 §4.1 默认值；`applyMode` 中 `adminBind/adminPort/tlsCertFile/tlsKeyFile` 为 `"restart"`，其余 11 项为 `"hot"`；`pendingRestart=[]`；`readOnly` 含四个只读项。
- AC-87.2 `PATCH {"logLevel":"debug","metricsIntervalSeconds":1}` → 200；响应与随后 GET 的 `values` 为新值、`pendingRestart` 仍为空；`logLevel`/指标周期已热生效（R-90）。
- AC-87.3 `PATCH {"adminPort":<新空闲端口>}` → 200；`values.adminPort` 为新值、`effective.adminPort` 仍为旧值、`pendingRestart` 含 `"adminPort"`；不带 CLI 覆盖重启后 `effective.adminPort` 为新值、`pendingRestart` 不含该项。
- AC-87.4 `PATCH {"logLevel":"debug","adminPort":0}` → 422；`logLevel` 仍为原值、`adminPort` 未变、响应体 `details` 含 `adminPort`。
- AC-87.5 未登录 GET/PATCH → 401；PATCH 缺 CSRF → 403（R-19）。

#### R-88 · 实例配置经前端全量可管（P0 · 首版 · 已确认）
**需求**：前端实例创建/编辑表单必须提供 §4.2 全部可配置字段的输入控件与当前值：`name`、`proxyPort`、`tunnelPort`、`targetScheme`、`targetHost`、`targetPort`、`ipWhitelist`、`compressionLevel`、`tunnelToken`、`maxRequestBodyBytes`、`maxConcurrentRequests`、`heartbeatIntervalSeconds`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure`；只读展示 `id`、`status`、`desiredState`。表单提交调用对应实例 API；API 返回的 422 字段错误逐字段显示在表单中且不丢失用户已输入内容；409 冲突显示中文可读提示；运行中结构字段禁用并提示"需先停止实例"（或允许提交并由服务端 409 提示，两者皆可，但不得静默丢弃）。
**验收口径**：
- AC-88.1 打开创建表单：上述 15 个可配置字段均有可见中文标签输入控件（有默认值的预填默认值）；填写全部字段提交 → 列表/详情显示的值与提交一致。
- AC-88.2 提交非法端口/非法 CIDR/非法 compressionLevel：页面显示对应字段错误，表单不关闭、其他输入保留。
- AC-88.3 运行中编辑实例：结构字段（如 `targetPort`）被禁用或提交后显示"运行中不可修改结构字段"错误；热字段（如 `ipWhitelist`、`compressionLevel`）可保存成功并刷新显示。
- AC-88.4 页面上的每个可配置字段都能在 `GET /api/instances/{id}` 响应中找到同名字段对应。

#### R-89 · 配置页覆盖全部服务端配置项（P0 · 首版 · 已确认）
**需求**：管理台"配置"页分区（管理入口与 TLS / 会话 / 日志与审计 / 指标）列出 §4.1 所有项：可写 15 项为可编辑控件（字符串/数字/布尔/枚举对应合适控件），只读 4 项只读展示；每项显示当前生效值（与 `values`/`effective` 一致）与生效方式徽标（"热生效"或"重启生效"）；`pendingRestart` 中的项显示"待重启生效"；保存调用 `PATCH /api/config`（全量或变更字段），成功提示并刷新显示；失败显示校验错误且不改变后端值。刷新页面后显示持久化值。
**验收口径**：
- AC-89.1 通过页面逐项修改并在刷新后回读：`adminBind`、`adminPort`、`tlsCertFile`、`tlsKeyFile`（合法路径）、`sessionTtlSeconds`、`logLevel`、`logRetentionDays`、`auditRetentionDays`、`metricsEnabled`、`metricsIntervalSeconds`、`metricsRetentionDays`、`metricsMaxIps`、`metricsMaxPaths`、`metricsStoreTopIps`、`metricsStoreTopPaths` 均可保存并与 `GET /api/config` 一致。
- AC-89.2 每项标注了生效方式；保存 `adminPort` 后该项出现"待重启"提示；重启服务端并刷新配置页，新端口生效且提示消失。
- AC-89.3 在页面输入越界值（如 `metricsIntervalSeconds=0`、`logLevel="verbose"`）保存：显示对应字段错误，后端值不变。
- AC-89.4 只读项 `dataDir/staticDir/metricsDbPath/version` 可见且无编辑控件。

#### R-90 · 热生效字段及生效时限（P1 · 首版 · SE 推导）
**需求**：以下服务端字段保存成功（200）后 ≤2s 内生效，无需重启：`sessionTtlSeconds`（新签发会话按新 TTL；既有会话保持原 `expiresAt`）、`logLevel`（新日志按新级别过滤）、`logRetentionDays`、`auditRetentionDays`、`metricsEnabled`、`metricsIntervalSeconds`（下一周期起按新周期；新 `ts` 间隔≈新值）、`metricsRetentionDays`、`metricsMaxIps`、`metricsMaxPaths`、`metricsStoreTopIps`、`metricsStoreTopPaths`（下个汇总周期起按新值）。实例热字段时限同为 ≤2s（R-42、R-83、R-94、R-95）。
**验收口径**：
- AC-90.1 PATCH `sessionTtlSeconds=10` 后新登录：`expiresAt`≈当前+10s（R-17）。
- AC-90.2 PATCH `logLevel="debug"` 后 2s 内产生一条 debug 日志可在 `GET /api/logs?level=debug` 查到；再改回 `info` 后新的 debug 日志不再出现。
- AC-90.3 PATCH `metricsIntervalSeconds=1` 后 ≤3s 内快照 `ts` 以约 1s 步进、`intervalSeconds=1`；再改回较大值后步进随之变化。
- AC-90.4 PATCH `metricsEnabled=false` 后 ≤2s 内 `GET /api/metrics/snapshot` 返回 `enabled:false` 且不再产生新采样/落库；改回 `true` 后 ≤2s 恢复 `enabled:true` 并继续采集（计数器不复位）。

#### R-91 · 重启生效字段语义（P1 · 首版 · SE 推导）
**需求**：`adminBind`、`adminPort`、`tlsCertFile`、`tlsKeyFile` 为重启生效字段：保存时完整校验（IP/端口合法性、端口不冲突、PEM 可读且匹配）→ 200 落盘 → 当前进程继续使用旧值并在 `pendingRestart` 中标出；不带 CLI 覆盖重启后按新值启动（绑定新地址/端口、加载新证书），旧监听不再存在；`pendingRestart` 相应清空（若 CLI 仍覆盖 `admin-bind/admin-port`，则 `effective` 为 CLI 值，`pendingRestart` 继续标出差异）。重启时新配置无法生效（如新端口被外部占用、证书文件被删/损坏）→ 进程以非零退出码失败并输出明确错误，不回退到旧值静默运行。
**验收口径**：
- AC-91.1 PATCH `adminPort` 为另一空闲端口 → 旧端口仍服务直至重启；重启后仅新端口提供管理入口、`pendingRestart=[]`。
- AC-91.2 配置合法新证书/私钥 PEM → 保存 200、`pendingRestart` 含 `tlsCertFile`/`tlsKeyFile`；重启后管理入口/实例代理/隧道出示新证书。
- AC-91.3 保存后重启前删除证书文件或让新管理端口被占用：重启进程非零退出，日志/标准错误说明失败字段；修复后重启成功。

#### R-92 · 配置校验规则与错误模型（P1 · 首版 · SE 推导）
**需求**：管理 API 对所有配置写入做严格类型与范围校验：整数必须是 JSON number 且为整数（字符串 `"10"`、小数、`null` 均 422，除非字段类型允许 null 如 `tlsCertFile`）；布尔必须是 JSON boolean；枚举必须精确小写匹配；字符串遵守长度/字符规则；数值遵守 §4.1/§4.2 范围；多个字段可同时报错（`details` 列出每个非法字段，`field` 用规范字段名）；JSON 语法错误 → 400 `BAD_REQUEST`；语义校验失败 → 422 `VALIDATION_FAILED`；名称或端口冲突 → 409（`NAME_CONFLICT`/`PORT_CONFLICT`）；CSRF/认证分别 403/401。任何失败响应不得造成部分写入。
**验收口径**：
- AC-92.1 对 §4.1 每个数值字段测试下界-1、上界+1、非数字字符串、小数/布尔误用 → 422 且 `details[].field` 正确。
- AC-92.2 同时提交 `{"logLevel":"verbose","metricsIntervalSeconds":0,"metricsEnabled":"yes"}` → 422，`details` 至少含 3 个字段错误，全部不生效。
- AC-92.3 非法 JSON 体（`{`）→ 400 `BAD_REQUEST`；合法 JSON 但字段类型错误 → 422；两者体均为 JSON 错误信封。
- AC-92.4 实例 PATCH 同时含合法热字段与非法字段 → 422，热字段也不生效（原子）。

#### R-93 · 白名单配置管理与热生效（P1 · 首版 · SE 推导）
**需求**：`ipWhitelist` 通过实例 API 与前端实例表单管理：数组元素为单个 IP 或 CIDR（不接受逗号拼接的多条；前端文本域按换行/逗号拆分后提交数组）；服务端保存时规范化：去除首尾空白，丢弃空白项与 `#` 开头注释项，其余有效条目按提交顺序保留原文本（不做 CIDR 合并或去重以外的改写）；含任何非法条目的 PATCH 整体 422 并保持原白名单不变；合法 PATCH 成功 200 后 ≤2s 对新请求生效（R-83），无需重启实例；规范化后为空数组表示关闭白名单放行全部。`GET` 返回规范化后的数组。
**验收口径**：
- AC-93.1 PATCH `ipWhitelist=["10.0.0.0/8","127.0.0.1","# 本地"]` → 200；回读为 `["10.0.0.0/8","127.0.0.1"]`；本机请求放行。
- AC-93.2 PATCH `ipWhitelist=["127.0.0.1","10.0.0.0/99"]` → 422，原白名单继续生效（之前的放行/拒绝行为不变）。
- AC-93.3 前端以多行文本 `127.0.0.1\n# c\n10.0.0.0/8` 保存 → API 存储并回读 `["127.0.0.1","10.0.0.0/8"]`，生效正确。

#### R-94 · 压缩级别配置与热生效（P1 · 首版 · SE 推导）
**需求**：`compressionLevel` 为 1–22 的整数，默认 12，经实例 API/前端管理；保存成功 ≤2s 后对新建隧道连接与新请求生效（允许活动隧道在 zstd 帧边界切换，不得损坏数据），进行中的 SSE 字节/顺序不受影响；超范围/非整数 → 422 且保持原值；指标快照显示当前实例生效的 `compressionLevel` 与 `window`（1–12→`512KB`，13–15→`1MB`，16–18→`2MB`，19–22→`4MB`）。前端显示数字输入与合法范围提示。
**验收口径**：
- AC-94.1 running 实例 PATCH `compressionLevel=22` → 200；≤2s 后指标/实例视图显示 level 22、window `4MB`；随后新建客户端连接并请求成功且压缩指标按 22 级别计算（可解压还原一致）。
- AC-94.2 PATCH `compressionLevel=0`/`23`/`"fast"`/`12.5` → 422，原级别不变。
- AC-94.3 进行中的 SSE 在该 PATCH 后继续完整到达（同 R-58 AC-58.3）。

#### R-95 · 隧道令牌的读取、修改与轮换（P1 · 首版 · SE 推导）
**需求**：`tunnelToken` 仅通过需认证的实例 API 返回（列表/详情/创建/更新/rotate 响应）；不得出现在日志、审计、指标、错误体、静态前端构建产物或 URL 中。创建时服务端生成 43 字符 base64url 令牌；PATCH 可把它设为 16–128 字符的 `[A-Za-z0-9_-]` 字符串（非法 422）；`POST /api/instances/{id}/token/rotate`（需会话+CSRF，running/stopped 均可）生成新的随机令牌并返回 200 完整实例。令牌被修改或轮换后：旧令牌的新连接立即被拒（≤2s），以旧令牌建立的现有隧道被服务端主动断开（≤2s，`connectedClients` 相应减少），旧客户端进程按 R-61 以退出码 2 退出；新令牌可立即连接。只影响该实例；写审计 `instance.token.rotate`（detail 仅记"rotated"或掩码指纹，不含完整新旧令牌）。
**验收口径**：
- AC-95.1 对 running 实例（1 个旧令牌客户端在线）调用 rotate → 200 且 `tunnelToken` 变化（43 字符）；≤2s 内 `connectedClients=0`，旧客户端 ≤10s 内退出码 2；旧令牌新客户端连接被拒（退出码 2）；新令牌客户端连接成功并恢复请求。
- AC-95.2 PATCH `tunnelToken="abc"` 或含非法字符/过长 → 422，原令牌与在线客户端不受影响；PATCH 合法自定义令牌（如 24 字符）→ 200，新令牌生效（旧令牌断开）。
- AC-95.3 在服务端日志、审计、指标 API 与前端静态 JS 中搜索当前令牌明文：均不存在（实例 API 响应除外）；审计 `instance.token.rotate` 存在且无令牌明文。

#### R-96 · 非 `bans.json` 配置文件的外部修改边界（P1 · 首版 · SE 推导）
**需求**：只有 `bans.json` 承诺外部修改热加载（R-28）。`server.json` 与实例配置文件以管理 API/前端写入为准：运行中手工修改它们不保证热生效（实现可忽略或提示冲突），且不得导致进程崩溃或内存状态被未校验内容污染；服务端重启时读取它们，若语法/字段校验失败，启动失败并输出明确错误（不静默用默认值覆盖用户文件）；旧版本文件中缺失的新字段按默认值补全（R-98）。前端/API 永远以内存中的有效配置为准，不因外部非法内容改变行为。
**验收口径**：
- AC-96.1 运行中手工把 `instances.json` 改为非法 JSON：进程不崩溃，`GET /api/instances` 仍返回原有效配置；后续通过 API 的修改成功并写出合法文件。
- AC-96.2 停止服务端后把 `server.json` 改为非法 JSON 再启动：进程非零退出并输出明确错误；修复后启动成功且数据仍在。
- AC-96.3 旧版 `server.json` 删除 `logLevel` 与 `metricsStoreTopIps` 字段后启动：按默认值 `info`/`100` 补全并在 `GET /api/config` 可见。

#### R-97 · 配置与实例变更审计（P0 · 首版 · 已确认）
**需求**：每一次成功的 `config.update`、`instance.create`、`instance.update`、`instance.delete`、`instance.start`、`instance.stop`、`instance.token.rotate` 都在响应前写入审计（R-120），包含操作者 `admin`、来源 IP、目标对象、结果与变更摘要（变更字段名；`config.update` 对非敏感字段可记录新旧值，对 `tlsKeyFile` 只记路径、对 `tunnelToken` 只记"已变更/已轮换"）；失败的 `instance.start`/`instance.stop` 记 result=`failure` 与错误码；校验失败（422/409）不要求写成功审计（可选 failure）。
**验收口径**：
- AC-97.1 执行上述每类成功操作一次 → `GET /api/audit` 各有一条对应 action、result=`success`、actor=`admin`、sourceIp=`127.0.0.1`（或实际）、target 指向正确对象/字段。
- AC-97.2 `PATCH /api/config {"logLevel":"debug"}` 的审计 detail 含 `logLevel` 及新值 `debug`，不含任何令牌/口令/私钥。
- AC-97.3 端口被占用导致 start 失败：审计存在 `instance.start` result=`failure`，detail 含错误码 `PORT_IN_USE`。

#### R-98 · 配置持久化与重启保持（P1 · 首版 · 已确认）
**需求**：服务端配置与实例配置（含 `desiredState`、`tunnelToken`）在 API 成功响应前已原子落盘；重启后全部保留。热生效项在重启后仍为新值；重启生效项在重启后成为 `effective` 且 `pendingRestart` 清空（CLI 覆盖情形见 R-91）；旧配置缺失字段补默认值；配置版本升级时不得丢失未知的合法扩展字段之外的数据（首版只需保证本基线字段）。任何默认值变化不得静默覆盖已持久化的非默认值。
**验收口径**：
- AC-98.1 修改若干服务端字段（热+重启项）与实例字段后重启：`GET /api/config` 的 `values`、`GET /api/instances` 全部与重启前一致；热字段行为按新值。
- AC-98.2 仅含部分字段的旧 `server.json` 启动后，缺失字段取默认值、已有字段不被覆盖。
- AC-98.3 从 API 保存成功到立即强制杀进程再重启，已保存值仍在（原子落盘）。

### 5.G 指标 Metrics

> 指标语义以本节为准；快照 JSON 字段名基线见 §6.6（`api-contract.md` 必须与之一致，可增字段不可改名/删字段）。`role` 在新实现中固定为 `"server"`（单进程同时产生入口侧与 `target.*` 目标侧指标）；历史库 `role` 列保留并写 `"server"`。旧服务端 JVM 专属指标（堆/GC/类加载）不再要求，以 Rust 进程指标替代。

#### R-99 · 指标采集范围与维度（P0 · 首版 · 已确认）
**需求**：服务端内置指标子系统，覆盖：入口 HTTP 请求/拦截/在途、速率（1s/10s/1m）、请求与响应字节、方法、状态类、延迟与大小分桶、SSE 流/事件/字节、隧道连接/帧/线上字节/原始字节/压缩率/心跳、目标侧请求/失败/状态/字节/SSE、Top IP、Top 路径、错误分类、进程健康（运行时长/CPU/RSS/线程数）、存储健康、1m/10m/1h/24h 趋势；统计维度为**全局 + 每实例**（指标带 `instanceId`；快照可按实例过滤）。指标采集不得阻塞或破坏代理主链路（R-110）。
**验收口径**：
- AC-99.1 快照（§6.6）包含上述全部信息域；每个运行实例在 `instances[]` 中有独立条目（id、name、state、connectedClients、totals）。
- AC-99.2 两个实例产生不同流量后：不带 `instanceId` 的全局快照中 `http.requests` 为两者之和；带 `instanceId=A` 的快照只统计 A 的流量（B 的请求不计入）。
- AC-99.3 指标子系统关闭（`metricsEnabled=false`）时代理请求照常成功（R-110）。

#### R-100 · 实时快照 API 与快照结构（P0 · 首版 · 已确认）
**需求**：`GET /api/metrics/snapshot[?instanceId=<id>]`（需会话）。指标启用时返回 200 JSON：`enabled:true`、`ts`（最近一次汇总的 epoch 秒）、`role:"server"`、`intervalSeconds`、`uptimeSeconds`、`totals`、`deltas`、`rates`、`trends`、`requestSeries`、`sseSeries`、`gauges`、`gaugePeaks`、`methods`、`statusClasses`、`errorsByCategory`、`buckets`、`tunnel{packetsOutByType,packetsInByType,compressionLevel,window}`、`ips[]`、`ipsFromPreviousPeriod`、`paths[]`、`pathsFromPreviousPeriod`、`instances[]`、`process{uptimeSeconds,cpuPercent,rssBytes,threads}`、`storage{queueSize,written,dropped,lastWriteMs,writeFailures,dbPath}`。字段含义见 §6.6；快照值以最近一次汇总周期为准（默认每 10s 刷新，可配）；`instanceId` 不存在 → 404 `NOT_FOUND`；未登录 401。指标禁用时返回 200 `{"enabled":false,"ts":<now>}`（其余字段可省略）。
**验收口径**：
- AC-100.1 默认启动后 `GET /api/metrics/snapshot` 200 且 `enabled:true`、`role:"server"`，包含 §6.6 列出的全部顶层字段且类型正确（空数据时数组为空/计数为 0，不缺失字段）。
- AC-100.2 带 `instanceId=<存在的实例>` 只返回该实例维度（`instances` 仅含该实例，`totals` 只统计该实例）；不存在的 id → 404；未登录 → 401。
- AC-100.3 `metricsEnabled=false` 后快照为 `{"enabled":false,"ts":...}`；恢复后再次包含全部字段。

#### R-101 · 请求计数口径（P0 · 首版 · 已确认）
**需求**：计数口径固定如下，避免测试歧义：
- `http.requests`：通过白名单、进入代理入口处理的请求数（包括之后因超限 413/并发上限 503/无客户端 503/方法 405/目标错误 502/504 而失败的请求）；**不包含**白名单拦截（`http.blocked`）的请求。
- `http.blocked`：白名单拒绝的请求数（不计入 `http.requests`、`methods`、`statusClasses`、`target.*`）。
- `requests.completed`：代理把目标响应完整、正常地交付给下游的请求数（普通响应完整写出，或 SSE 流正常结束）；目标返回 4xx/5xx 但被完整中继的也算 completed。
- `requests.failed`：已计入 `http.requests` 但未成为 `requests.completed` 的请求数（代理生成的 405/413/502/503/504、目标错误、下游或客户端中断）；`requests.completed + requests.failed` 最终等于已结算的 `http.requests`（在途请求两者都不计）。
- `statusClasses`：下游最终收到的状态码分类累计（`1xx…5xx`，含代理生成的错误状态码）；`target.1xx…target.5xx` 仅统计目标返回并中继的状态码。
- `methods`：已接纳请求按方法累计；非标准方法归 `OTHER`（被 405 拒绝的未知方法也按 `OTHER` 计一次 `http.requests`，其 `methods` 归 `OTHER`）。
- `http.requestBytes`：已接纳请求实际读取的请求体字节数；`http.responseBytes`：下游实际写出的响应体字节数（SSE 为事件字节总和）。
- `target.requests`：客户端实际向目标发起的请求数；`target.failures`：目标侧失败（连接/超时/证书/客户端中途失败）；`target.requestBytes`/`target.responseBytes` 为目标侧收发体字节；`target.sseEvents`/`target.sseBytes` 为目标侧 SSE 事件数与字节。
- per-IP（`ips[]`）与 per-path（`paths[]`）按周期重置：`requests` 随 `http.requests`、`blocked` 随 `http.blocked`、`requestBytes/responseBytes/errors` 按对应请求累计、`inFlight` 为当前在途；被拦截请求只计 `blocked`。
**验收口径**：
- AC-101.1 一次成功 GET `/ok`（响应体 10 字节）：`http.requests`+1、`requests.completed`+1、`requests.failed`+0、`http.blocked`+0、`statusClasses["2xx"]`+1、`target.requests`+1、`methods["GET"]`+1、`http.responseBytes`+10；`ips` 中来源 IP 行 `requests`+1、`responseBytes`+10；`paths` 中 `/ok` 行 `requests`+1。
- AC-101.2 白名单拦截一次：`http.blocked`+1、`http.requests` 不变、`methods/statusClasses/target.requests` 不变、per-IP `blocked`+1。
- AC-101.3 无客户端时请求一次：`http.requests`+1、`requests.failed`+1、`requests.completed` 不变、`statusClasses["5xx"]`+1、`target.requests` 不变。
- AC-101.4 一次 413：`http.requests`+1、`requests.failed`+1、`statusClasses["4xx"]`+1、`target.requests` 不变。
- AC-101.5 目标返回 503 并被中继：`http.requests`+1、`requests.completed`+1、`requests.failed` 不变、`statusClasses["5xx"]`+1、`target.requests`+1、`target.5xx`+1、`target.failures` 不变。
- AC-101.6 一次正常 SSE（3 个事件共 30 字节）：流结束后 `http.requests`+1、`requests.completed`+1、`sse.streams.started`+1、`sse.streams.completed`+1、`sse.events`+3、`sse.bytes`+30、`http.responseBytes`+30、`target.sseEvents`+3、`target.sseBytes`+30。

#### R-102 · 延迟与大小分桶（P1 · 首版 · SE 推导）
**需求**：延迟分桶阈值固定为 `[10, 50, 100, 500, 1000, 5000]` 毫秒，标签依次 `10ms, 50ms, 100ms, 500ms, 1s, 5s, >5s`，语义为 `≤阈值` 落入该桶（如 10ms 落入 `10ms`，5001ms 落入 `>5s`）；大小分桶阈值 `[1024, 10240, 102400, 1048576]` 字节，标签 `1KB, 10KB, 100KB, 1MB, >1MB`。统计：`latency.server`（入口接纳到响应完成/失败/中止的总耗时；SSE 的耗时单列 `duration.sse`，不计入 `latency.server`）、`latency.target`（客户端侧到目标非 SSE 请求耗时）、`duration.targetSse`（目标侧 SSE 全程）、`size.request`、`size.response`、`size.targetResponse` 的 `count`、`sum` 与各桶累计；并提供平均值与最大值（`gauges`/`totals`）。桶键名形如 `latency.server.10ms`、`latency.server.total`。分桶为进程生命周期累计值（重启归零）。
**验收口径**：
- AC-102.1 一次成功普通请求后：`latency.server.total` +1、恰有一个 `latency.server.*` 桶 +1、`buckets["latency.server.total"]` 与各桶之和一致；`size.request.total`/`size.response.total` +1 且对应桶按请求/响应体大小落桶；`latency.target.total` +1。
- AC-102.2 目标响应 5 字节、请求体 2048 字节：`size.response` 落 `1KB` 桶、`size.request` 落 `10KB` 桶；`latency.server.maxMs`、`latency.target.maxMs` 可读且 ≥0。
- AC-102.3 SSE 正常结束：`duration.sse.total` +1、`duration.targetSse.total` +1，`latency.server.total` 不因该 SSE 增加。

#### R-103 · SSE 指标（P1 · 首版 · SE 推导）
**需求**：`sse.streams.started`（下游 SSE 响应头成功下发时 +1，含状态码记录）、`sse.streams.completed`（流正常结束 +1）、`sse.streams.aborted`（流已开始但因下游断开/客户端断连/目标异常/代理错误而中断 +1；每个流最多记一次）；恒有 `started ≥ completed + aborted`，差值 = 进行中的 SSE 流数（任意时刻）。`sse.events` 为下游写出的 SSE 数据块次数（每次读取到的目标数据块记 1，大小不定），`sse.bytes` 为事件字节总和；`requestSeries`/`sseSeries` 为最近 60 秒每秒请求数/SSE 事件数序列（按时间正序，长度 ≤60）；提供“平均每流事件数”= `sse.events / sse.streams.started`（started=0 时为 0）。`target.sseEvents`/`target.sseBytes` 由客户端侧统计并在流结束时回报（或逐事件回报）。
**验收口径**：
- AC-103.1 正常 SSE（3 个事件）：见 AC-101.6；结束后 `aborted` 不变；`sse.events=3`、`sse.bytes=30`、`target.sseEvents=3`、`target.sseBytes=30`。
- AC-103.2 下游中途断开的 SSE：`started`+1、`aborted`+1、`completed` 不变；`requests.failed`+1、`requests.completed` 不变。
- AC-103.3 同时保持 1 条长 SSE 未结束时：`started - completed - aborted = 1`；结束后差值归 0；`sseSeries` 最后若干秒出现对应事件计数（最长 60 个元素，旧→新）。

#### R-104 · 隧道指标（P1 · 首版 · SE 推导）
**需求**：统计 `tunnel.opens`（认证成功的隧道连接 +1）、`tunnel.closes`（已打开隧道关闭 +1）、`tunnel.active = opens - closes`（≥0）、按帧类型 `REQUEST/RESPONSE/SSE_HEAD/SSE_CHUNK/SSE_END/HEARTBEAT` 的收发次数 `tunnel.packetsOut/packetsIn`（`tunnel.packetsOutByType`/`packetsInByType`）、心跳收发计数 `tunnel.heartbeatsOut/In`、线上字节 `tunnel.bytesOut/In`（zstd 压缩后实际写入/读取的字节）、原始载荷字节 `tunnel.payloadOut/In`（各业务帧 payload 字节之和，心跳仅计帧头或不计并在实现中明确）、以及压缩率派生 `wire/payload`。按实例维度统计；`connectedClients` 出现在实例状态与快照 `instances[]`/`gauges`。连接被拒（令牌错误、TLS 失败）不计 `tunnel.opens`。
**验收口径**：
- AC-104.1 无客户端时 `tunnel.opens=0, tunnel.active=0`；一个客户端认证成功：`tunnel.opens`+1、`tunnel.active=1`、`instances[].connectedClients=1`；该客户端断开后 `tunnel.closes`+1、`tunnel.active=0`。
- AC-104.2 经该客户端完成一次普通请求：`tunnel.packetsOutByType.REQUEST`+1、`tunnel.packetsInByType.RESPONSE`+1；`tunnel.bytesOut>0`、`tunnel.bytesIn>0`、`tunnel.payloadOut>0`、`tunnel.payloadIn>0`。
- AC-104.3 一次 SSE：至少各出现一次 `SSE_HEAD`、`SSE_CHUNK`、`SSE_END` 的收发计数；等待心跳间隔后 `tunnel.heartbeatsOut`/`In` 增加；令牌错误连接不增加 `tunnel.opens`。
- AC-104.4 快照 `tunnel.compressionLevel`/`tunnel.window` 等于该实例当前生效级别/窗口（全局快照可给默认或最高级别实例值并在 `instances[]` 中分别给出——实现须在 api-contract 固定一种并在快照中可查每个实例的值）。

#### R-105 · Top IP / Top 路径、路径规范化与基数保护（P1 · 首版 · 已确认）
**需求**：每个汇总周期结束时对 per-IP / per-path 计数做快照并重置为下一周期的新表；`ips[]` 按 `requests` 降序（同值按 IP 升序），`paths[]` 按 `requests` 降序（同值按路径升序）；每周期最多返回 `metricsStoreTopIps`/`metricsStoreTopPaths` 个普通行（默认 100），另加一个 `__overflow__` 行（若存在）；内存中每周期最多保留 `metricsMaxIps`/`metricsMaxPaths` 个不同键（默认 10000/1000），超出的新键计入 `__overflow__`。若某周期无任何数据，则沿用最近一次非空快照并置 `ipsFromPreviousPeriod=true`/`pathsFromPreviousPeriod=true`，且该沿用快照**不重复写入** SQLite。路径规范化：空路径→`/`；路径段全为数字（且不含控制字符）→ 替换为 `#`（如 `/users/123`→`/users/#`）；其他段中控制字符（<0x20 或 0x7F）→ `?`；总长截断至 128 字符；百分号编码原样保留。方法规范化：`GET/POST/PUT/DELETE/PATCH/HEAD/OPTIONS/TRACE/CONNECT` 原样，其余→`OTHER`。
**验收口径**：
- AC-105.1 请求 `/users/123`、`/users/456`、`/users/abc`、`/items/42?x=1`：`paths[]` 出现 `/users/#`（requests=2）、`/users/abc`（1）、`/items/#`（1，查询串不参与路径统计）。
- AC-105.2 设 `metricsMaxPaths=1` 并请求 3 个不同路径：快照 `paths[]` 最多含 1 个普通行 + `__overflow__` 行，`__overflow__.requests` ≥2；`__overflow__` 排在最后；设 `metricsStoreTopPaths=1` 且 `metricsMaxPaths=10` 请求 3 个路径：最多 1 个 Top 行（+无溢出内存行，取决于 maxPaths）。
- AC-105.3 一个汇总周期内无任何新请求：下一周期 `ipsFromPreviousPeriod=true`（若此前非空）且沿用行不变；该周期 `ip_usage` 不新增行。
- AC-105.4 发送一个未知方法 `BREW` 请求（返回 405）与一个 `GET` 请求：`http.requests` +2，`methods["OTHER"]` +1，`methods["GET"]` +1（标准方法大写原样，其余归 `OTHER`）。

#### R-106 · 错误分类指标（P1 · 首版 · SE 推导）
**需求**：`errors` 总数为各类错误之和；`errorsByCategory` 至少支持并正确累计：`server.fatal`、`handle.error`、`dispatch`、`tunnel.client`（客户端连接/认证异常）、`tunnel.receive`、`tunnel.send`、`tunnel.heartbeat`、`tunnel.connection`（客户端检测到连接错误）、`target`（目标侧失败，含连接/证书/超时/中断）、`timeout`（若与 `target` 分开须在 api-contract 明确；可合并入 `target`）；代理主动拒绝类（白名单、413、并发上限、无客户端）不要求计入 `errorsByCategory`，但计入 `requests.failed`/`http.blocked`。每类累计值可在快照 `errorsByCategory` 与 SQLite `error_stats` 中看到。
**验收口径**：
- AC-106.1 目标不可达一次：`errors` 与 `errorsByCategory["target"]` 均 +1；`target.failures` +1、`requests.failed` +1。
- AC-106.2 请求处理中强杀客户端：`errors` 增加且至少一个 `errorsByCategory` 类别（`target` 或 `tunnel.*`）增加；无未捕获 panic 导致进程退出。
- AC-106.3 `errorsByCategory` 仅在对应失败发生时增加；一次成功请求不增加 `errors`。

#### R-107 · 进程与存储健康指标（P1 · 首版 · SE 推导）
**需求**：快照 `process` 至少含 `uptimeSeconds`（>0）、`cpuPercent`（进程 CPU 使用百分比，可为 0；采集方式由实现定）、`rssBytes`（>0，当前常驻内存）、`threads`（运行时线程/任务数，≥1）；不再要求 JVM 的堆/GC/类加载字段。`storage` 含 `queueSize`、`written`（成功落库快照批次数或记录数，在 api-contract 明确单位）、`dropped`（队列满丢弃数）、`lastWriteMs`（最近一批写入耗时毫秒）、`writeFailures`（写库/建库失败次数）、`dbPath`（= `<dataDir>/metrics/metrics.db` 的绝对或规范化路径）。存储异常（如 DB 文件不可写）时 `writeFailures` 增加且代理业务不失败；日志记录错误。
**验收口径**：
- AC-107.1 快照 `process` 四个字段存在且取值合理（uptime>0、rssBytes>0、threads≥1）；`storage.dbPath` 等于配置数据目录下 `metrics/metrics.db`。
- AC-107.2 正常运行若干周期后 `storage.written` 增加、`dropped` 为 0、`lastWriteMs`≥0、`writeFailures` 为 0；`storage.queueSize` 非负。
- AC-107.3 将数据库路径置为不可写情形（如仅测试用：把 `metrics` 目录替换为同名文件后再触发写库）时：`writeFailures` 或日志错误出现，代理请求仍成功，管理入口仍可用。

#### R-108 · 指标历史落库 SQLite（表、视图、保留期）（P1 · 首版 · 已确认）
**需求**：每个汇总周期把快照**异步**写入 `<dataDir>/metrics/metrics.db`（SQLite，WAL 模式，`busy_timeout`，可被标准 SQLite 工具并发读取）。表结构（列名与类型为最小要求，可追加列如 `instance_id`，不得删改下列列名）：
- `metric_samples(ts INTEGER NOT NULL, role TEXT NOT NULL, kind TEXT NOT NULL, name TEXT NOT NULL, dim TEXT, value REAL NOT NULL)`，索引至少 `(name, ts)`、`(ts)`、`(kind, ts)`；
- `ip_usage(ts INTEGER, role TEXT, ip TEXT, requests INTEGER, blocked INTEGER, request_bytes INTEGER, response_bytes INTEGER, errors INTEGER, in_flight INTEGER, PRIMARY KEY(ts, role, ip))`；
- `path_usage(ts INTEGER, role TEXT, path TEXT, requests INTEGER, request_bytes INTEGER, response_bytes INTEGER, errors INTEGER, PRIMARY KEY(ts, role, path))`；
- `error_stats(ts INTEGER, role TEXT, category TEXT, count INTEGER, PRIMARY KEY(ts, role, category))`；
- 视图 `v_requests_1m(bucket, role, requests)` 与 `v_metric_1m(bucket, role, name, value)`（定义同 origin：按 `ts/60*60` 聚合 `kind='delta'`，前者 `name='http.requests'`，后者按 name 求和）。
写入内容：`kind='delta'` 的周期增量（至少 `http.requests, http.blocked, http.requestBytes, http.responseBytes, sse.events, sse.bytes, requests.completed, requests.failed, tunnel.packetsOut, tunnel.packetsIn, tunnel.bytesOut, tunnel.bytesIn, target.requests, target.failures, target.responseBytes, errors`）、`kind='gauge'`、`kind='gaugePeak'`、`kind='rate'`（name 去 `@`，dim 为 `1s/10s/1m`）、`kind='bucket'`（name 为前缀，dim 为桶标签）、`kind='count'`（`http.method`/`http.statusClass`/`tunnel.packetsOut`/`tunnel.packetsIn` 及 dim）。**不写** `kind='total'`；值为 0 的样本跳过；`ip_usage/path_usage` 沿用上一周期快照时不重复写。保留期：每小时至少清理一次早于 `now - metricsRetentionDays*86400` 的行（四表同样清理）。`role` 固定 `"server"`（单进程）。历史库跨服务端重启保留可查。
**验收口径**：
- AC-108.1 `metricsIntervalSeconds=1` 下完成 AC-101.1 的请求并等待 ≤1s+3s：用标准 SQLite 客户端打开 `<dataDir>/metrics/metrics.db`：四张表存在；`metric_samples` 中 `kind='delta' AND name='http.requests'` 的 SUM(value) 等于请求数；存在 `kind='bucket'`、`kind='rate'`（若该周期有非零速率）；不存在 `kind='total'` 的行；不存在 `value=0` 的行；`ip_usage`/`path_usage` 含对应行。
- AC-108.2 `SELECT bucket, role, requests FROM v_requests_1m` 可执行且能查到对应分钟桶；`v_metric_1m` 同样可查。
- AC-108.3 重启服务端后再次查询旧数据仍在；新周期的数据追加写入。
- AC-108.4 将 `metricsRetentionDays` 设为 1 并人工向四表插入 `ts=now-2天` 的旧行（测试直连 SQLite 写入）；服务端运行至清理触发（或重启触发）后旧行被删除，新行保留。

#### R-109 · 趋势聚合与历史查询 API（P1 · 首版 · SE 推导）
**需求**：快照 `trends` 至少为 `http.requests`、`http.requestBytes`、`http.responseBytes`、`sse.events`、`errors` 提供 `@1m`、`@10m`、`@1h`、`@24h` 四个窗口的增量总和（窗口 = 最近 60s/600s/3600s/86400s 内历史库 `kind='delta'` 同 name 之和；可按实例维度提供 `<metric>@<window>` 或 `instanceId` 过滤）。提供 `GET /api/metrics/history?metric=<name>&range=<1m|10m|1h|24h>&instanceId=<可选>`（需会话）：`metric` 至少支持 `http.requests, http.requestBytes, http.responseBytes, sse.events, errors, tunnel.bytesOut, tunnel.bytesIn, target.requests`；`range` 默认 `1h`；返回 `{"metric","range","stepSeconds","points":[{"ts":<epoch秒>,"value":<number>}]}`，`points` 按 `ts` 升序；`1m` 返回原始周期样本（stepSeconds=汇总周期），`10m/1h/24h` 返回 60s 桶（`ts/60*60` 聚合，stepSeconds=60）；无数据返回 `points:[]`；非法 `metric`/`range`/`instanceId` → 422/404；未登录 401。
**验收口径**：
- AC-109.1 产生若干请求后（interval=1）等待 ≥2 个周期：快照 `trends["http.requests@1m"]` ≥ 实际请求数；`history?metric=http.requests&range=1m` 的 `points` 非空、升序、`sum(value)` ≥ 实际请求数且 stepSeconds=1。
- AC-109.2 `range=10m` 返回 `stepSeconds=60` 且桶 `ts` 为 60 的倍数；`history?metric=nope` 或 `range=2h` → 422；`instanceId` 过滤后数值只含该实例。
- AC-109.3 重启后 `history` 仍能查到重启前的桶数据；历史查询不阻塞写入（同时持续请求时历史 API 在合理时间返回）。

#### R-110 · 指标异步、有界队列、禁用与故障隔离（P1 · 首版 · SE 推导）
**需求**：业务路径只做内存原子计数/映射查找（不得在请求线程做磁盘 I/O 或等待锁竞争的长操作）。汇总线程生成快照后**非阻塞**入队；SQLite 写入由独立线程完成，队列有界（容量在 `api-contract.md`/`config.md` 固定，建议 64）；队列满时丢弃新快照并 `storage.dropped`+1，绝不阻塞业务或汇总；写库失败记录错误并 `writeFailures`+1，下批可重连恢复。`metricsEnabled=false`：≤2s 内停止采样/汇总/落库，快照 API 返回 `enabled:false`，历史库保留但不再新增；期间进入的请求/连接不计入指标（不采集任何计数），代理与管理业务不受影响；重新启用后恢复采集，累计计数器保持停用前的值不归零（停用期间流量不补记），历史继续追加。每周期保留期清理不阻塞业务。
**验收口径**：
- AC-110.1 将 SQLite 文件置为不可写（目录变文件/只读）：请求仍 200，`storage.writeFailures` 或日志错误增加，队列不无限阻塞业务；恢复可写后新周期可落库。
- AC-110.2 `metricsEnabled=false` 持续 3 个原周期：`metric_samples` 最大 `ts` 不再增长；代理请求与管理 API 正常；`GET /api/metrics/snapshot` 为 `enabled:false`；改回 `true` 后 ≤2s 恢复且新样本出现。
- AC-110.3 指标关闭前记录 `http.requests` 为 N；关闭期间完成 1 次代理请求；重新启用后首个周期 `http.requests` 仍为 N（停用期间不采集、计数器未被重置）；随后再完成 1 次请求，在下一个周期变为 N+1。

#### R-111 · 指标端到端正确性验收（P0 · 首版 · 已确认）
**需求**：在全新 `dataDir`、`metricsIntervalSeconds=1`、一个 running 实例 + 一个在线客户端的标准环境下，按下表产生流量并核对快照与历史库；所有数值除明确说明的延迟/速率外必须精确：
| 操作 | 期望（相对基线增量） |
|---|---|
| 1 次成功 `GET /a`（响应 100 字节） | http.requests+1；requests.completed+1；http.responseBytes+100；methods.GET+1；statusClasses.2xx+1；target.requests+1；ips/paths 对应行 +1 |
| 1 次成功 `POST /b`（请求体 50 字节、响应体 20 字节） | http.requests+1；requests.completed+1；http.requestBytes+50；http.responseBytes+20；methods.POST+1；target.requestBytes+50；target.responseBytes+20 |
| 1 次 SSE `/sse`（3 个事件共 30 字节，正常结束） | http.requests+1；requests.completed+1；sse.streams.started+1；sse.streams.completed+1；sse.events+3；sse.bytes+30；http.responseBytes+30；target.sseEvents+3；target.sseBytes+30 |
| 1 次白名单拦截的 `GET /blocked` | http.blocked+1；http.requests 不变；target.requests 不变 |
| 1 次无客户端时请求（先停客户端再请求，然后客户端恢复） | http.requests+1；requests.failed+1；statusClasses.5xx+1；target.requests 不变 |
**验收口径**：
- AC-111.1 按表操作并等待 ≥2 个汇总周期后，快照各字段增量与表完全一致；`tunnel` 帧计数相应增加。
- AC-111.2 SQLite 中 `SUM(value)`（按 kind/name）与快照增量一致（`kind='delta'` 的 http.requests、http.requestBytes、http.responseBytes、sse.events、errors 等）。
- AC-111.3 前端"指标"页显示的对应数值与快照一致（±一个刷新周期）。

#### R-112 · 速率、迷你序列与重启归零语义（P2 · 首版 · SE 推导）
**需求**：1 秒采样器把各速率源累计值之差写入 60 槽环形窗口；`rates` 提供 `http.requests`、`http.requestBytes`、`http.responseBytes`、`sse.events`、`sse.bytes`、`tunnel.bytesOut`、`tunnel.bytesIn`、`target.requests`、`errors` 的 `@1s`、`@10s`、`@1m` 平均每秒速率（按已填充槽数取平均，无样本时为 0）；`requestSeries`/`sseSeries` 为最近 ≤60 个 1 秒增量（旧→新）。服务端重启后累计计数器、速率窗口与桶计数归零，历史库与趋势保留；`deltas` 为相对上一汇总周期的增量（重启后首个周期相对 0）。
**验收口径**：
- AC-112.1 以恒定速率约 5 次/秒发送请求 5 秒：快照 `rates["http.requests@10s"]` 在 2–8 之间（采样精度内），`requestSeries` 长度 ≤60 且末尾若干项非零；静默 3 个周期后速率下降。
- AC-112.2 重启后首次快照 `totals.http.requests` 从 0 开始计数（仅含重启后流量），`trends["http.requests@1m"]` 仍包含重启前的历史增量；`rates` 从 0 平滑上升。

### 5.H 日志

#### R-113 · 日志持久化与格式（P0 · 首版 · SE 推导）
**需求**：服务端运行日志（含各实例事件）除输出到 stdout 外，必须持久化到 `<dataDir>/logs/`（UTF-8，按大小滚动，滚动文件与保留期限受 `logRetentionDays` 管理，单文件大小上限在 `config.md` 固定）；每条日志至少结构化包含：`ts`（UTC RFC3339）、`level`（`trace|debug|info|warn|error`）、`module`（模块/目标名，如 `auth`、`instance`、`tunnel`、`proxy`、`metrics`、`config`）、`message`（可读文本），可选 `instanceId`、`requestId`、`clientId`。日志写出后 ≤2s 内可被查询 API 读到；服务启动即产生启动日志。持久化失败（磁盘满/只读）时不得导致服务崩溃，向 stderr 报错。
**验收口径**：
- AC-113.1 全新启动后 `GET /api/logs` 能查到至少一条 `info` 级别的启动日志（含版本/数据目录/管理入口信息，不含秘密）。
- AC-113.2 触发实例启动、登录失败、客户端断开三件事：≤2s 后日志 API 分别出现对应 `module` 与关键词的条目，字段完整、时间倒序。
- AC-113.3 重启服务端后，重启前的日志仍可经 API 查到；`<dataDir>/logs/` 下存在日志文件。
- AC-113.4 `logLevel=warn` 时 info 日志不再新增但已有历史仍可查（R-116）。

#### R-114 · 日志查询 API（P1 · 首版 · 已确认）
**需求**：`GET /api/logs`（需会话）支持查询参数：`limit`（默认 100，最大 500；越界/非整数 → 422）、`cursor`（不透明分页游标，来自上一响应 `nextCursor`；无效游标 → 422/400）、`level`（最低级别：`trace<debug<info<warn<error`，如 `level=warn` 只返回 warn 与 error）、`q`（对 `message` 与 `module` 的大小写不敏感子串匹配）、`instanceId`（精确匹配）、`from`/`to`（UTC RFC3339 闭区间或 `from≤ts≤to`）。结果按时间倒序（同毫秒按写入顺序倒序）返回 `{"items":[{"ts","level","module","message","instanceId"?,"requestId"?,"clientId"?}],"nextCursor":<string|null>}`。分页不重复、不遗漏（在无并发写入的稳定数据上验证）。未登录 401。
**验收口径**：
- AC-114.1 产生 ≥5 条日志后 `GET /api/logs?limit=2` 返回 2 条且 `nextCursor` 非空；带该 cursor 请求得到下一页且与第一页无交集；持续翻页直至 `nextCursor=null` 覆盖全部条目。
- AC-114.2 `level=warn` 只含 warn/error；`q=<关键词>` 大小写不敏感命中；`instanceId=<id>` 只返回该实例条目。
- AC-114.3 `limit=0`/`limit=501`/`limit=abc`/`from=notatime` → 422；未登录 401。

#### R-115 · 日志、审计、指标中的敏感信息脱敏（P1 · 首版 · SE 推导）
**需求**：以下内容在任何级别日志（含 trace/debug）、审计、指标标签、错误响应与它们的持久化文件中都不得以明文出现：管理员口令（含请求体 `password`）、会话 ID/Cookie 值、`csrfToken`、任意实例 `tunnelToken`、`Authorization`/`Proxy-Authorization`/`Cookie`/`Set-Cookie` 头的值、请求/响应体原文（默认不记录）。日志可记录路径（不含 query 值中的敏感信息：默认记录不带 query 的 path，或在记录 query 前对值做掩码）、方法、状态、耗时、来源 IP、实例 ID、令牌的掩码指纹（如前 4 位 + `***`）。上送审计的 `detail` 同样脱敏。
**验收口径**：
- AC-115.1 完成：成功登录、失败登录、打开实例详情获取令牌、用该令牌连接客户端、经代理发送带 `Authorization: Bearer SECRET-AUTH-MARKER` 与 `Cookie: sid=SECRET-COOKIE-MARKER` 的请求、发送 JSON 请求体含 `SECRET-BODY-MARKER`、在 query 中带 `token=SECRET-QUERY-MARKER`；等待日志落盘后，全量搜索日志/审计/指标 API 输出与 `dataDir` 下文本文件：`Liang12123`、当前会话 ID、`csrfToken`、完整 `tunnelToken`、`SECRET-AUTH-MARKER`、`SECRET-COOKIE-MARKER`、`SECRET-BODY-MARKER`、`SECRET-QUERY-MARKER` 均不出现（实例 API 返回令牌、测试自身文件除外）。
- AC-115.2 认证失败日志/审计中用户名为提交值但口令不出现；可使用掩码指纹但不可逆推出完整令牌。
- AC-115.3 开启 `logLevel=trace`/`--log-level trace` 后重复上述检查仍全部通过。

#### R-116 · 日志级别配置与热生效（P1 · 首版 · SE 推导）
**需求**：`logLevel`（服务端配置，默认 `info`）与客户端 `--log-level`（默认 `info`）控制输出阈值；服务端 `logLevel` 经 `PATCH /api/config` 修改后 ≤2s 对新日志生效、无需重启；提高级别（如 `warn`）会抑制低级别新日志但历史保留；降低级别（`debug`/`trace`）会产生更详细日志且仍满足 R-115；启动时的级别取自持久化配置。
**验收口径**：
- AC-116.1 PATCH `logLevel=warn` → ≤2s 后触发一次成功普通请求：不新增 info 级"访问日志/请求"条目；再 PATCH `logLevel=info` → ≤2s 后新请求重新产生 info 日志。
- AC-116.2 PATCH `logLevel=debug` → 2s 内产生至少一条 debug 日志（如隧道帧/连接细节）可在 API `level=debug` 查到；不泄露 R-115 所列秘密。
- AC-116.3 非法级别 `verbose` → 422 且原级别有效。

#### R-117 · 关键事件必记日志（P1 · 首版 · SE 推导）
**需求**：至少下列事件必须产生日志（级别按常规：正常 info、异常 warn/error，均可在默认 `info` 级别看到除 debug 外的条目）：服务启动/就绪/优雅关闭（含版本、数据目录、管理地址）；管理员登录成功（来源 IP、用户名）、失败（来源 IP、失败次数、剩余次数）、被封禁拒绝（来源 IP、`lockedUntil`/永久）、登出；`bans.json` 热加载成功/失败（记录数或错误原因）；实例 create/update/delete/start/stop 成功与失败（含原因/错误码）；服务端配置更新（变更字段名）；客户端接入认证成功（实例、clientId、来源 IP）、认证失败（实例、来源 IP、原因，不含令牌）、断开（原因：EOF/心跳超时/被替换/服务停止）；实例运行时对每个代理请求输出一条访问日志（`info`/等价，含实例 ID、方法、无 query 的路径、下游状态码、耗时 ms、响应体字节、来源 IP；被白名单拦截的请求也应有日志）；指标写库失败/热加载异常等 warn/error。日志文本不得包含 R-115 所列秘密。
**验收口径**：
- AC-117.1 依次执行：启动 → 登录成功 → 错误登录 → 触发封禁 → 热加载外部 `bans.json` → 创建/启动实例 → 客户端认证失败与成功 → 1 次成功代理请求 → 1 次白名单拦截请求 → stop/delete 实例 → 登出。`GET /api/logs?limit=500` 中可逐类找到对应事件条目（至少包含关键字：登录/封禁、`bans.json`、实例 ID、clientId/客户端、实例启动/停止、方法名与路径、状态码）。
- AC-117.2 访问日志的路径不含查询串（或查询值已掩码），不含请求/响应体与认证头；响应字节与状态码与真实请求一致。
- AC-117.3 默认 `info` 级别即可见上述全部事件（无需开启 debug）。

### 5.I 审计

#### R-118 · 审计范围、字段与持久化（P0 · 首版 · 已确认）
**需求**：审计事件追加写入持久化存储（位于 `dataDir`，格式由 `config.md` 固定；重启后保留、可查询），保留期 `auditRetentionDays`（默认 90 天，到期清理旧事件不影响新事件）。每条事件至少含：`id`（唯一、按写入递增或时间有序）、`ts`（UTC RFC3339）、`actor`（`admin`；认证失败时为提交的用户名——截断 64 字符并去控制字符，缺失时 `anonymous`；系统事件为 `system`）、`sourceIp`（规范化来源 IP；系统事件为 `system` 或 `null`）、`action`（见 R-119…R-121 的固定机器码）、`target`（资源标识：`auth`、`config`、`instance:<id>`、`bans` 等）、`result`（`success`|`failure`|`denied`）、`detail`（JSON 对象，脱敏摘要）。审计只增不改；不提供任何修改/删除审计的 API 或 UI。
**验收口径**：
- AC-118.1 执行登录成功、实例创建、配置更新各一次后 `GET /api/audit`：每条事件均含上述 8 个字段，`id` 唯一、`ts` 可解析、`actor="admin"`（登录成功）、`sourceIp` 为来源 IP、`detail` 为对象。
- AC-118.2 重启服务端后原有审计仍可查到且顺序稳定；新建事件追加在后（id/ts 更大）。
- AC-118.3 对 `/api/audit` 的 `PUT`/`PATCH`/`DELETE` 请求返回 405（或 404），不改变任何审计记录；前端无编辑/删除审计控件。

#### R-119 · 认证类审计事件（P0 · 首版 · 已确认）
**需求**：固定 action 与语义：
| action | 触发 | result | detail 至少含 |
|---|---|---|---|
| `auth.login.success` | 非锁定状态正确凭据登录成功 | `success` | `{}` 或 `username`（不得含口令/会话） |
| `auth.login.failure` | 非锁定状态凭据错误（含触发封禁的那次） | `failure` | `failedCount`、`triggeredBan`（bool）、若触发则 `banStage`（`1m`/`10m`/`permanent`）与 `lockedUntil` |
| `auth.login.blocked` | 锁定期内被拒的登录尝试（含正确凭据） | `denied` | `failedCount`、`permanent`、`lockedUntil`（永久为 null） |
| `auth.logout` | 登出成功 | `success` | `{}` |
`actor`：提交的用户名（去控制字符/截断 64；缺失为 `anonymous`）；`sourceIp` 为实际来源 IP；`target="auth"`。不得记录口令、Cookie、会话 ID、CSRF token。
**验收口径**：
- AC-119.1 序列：成功登录 → 错误登录 → 第 5 次触发封禁 → 锁定期正确凭据被拒 → 到期后登录成功 → 登出。`GET /api/audit?action=auth.login.failure` 按时间倒序含两条（普通失败 `triggeredBan=false`、触发失败 `triggeredBan=true, banStage="1m", failedCount=5`）；`auth.login.blocked` 一条（`result="denied"`、`permanent=false`、`lockedUntil` 非空）；`auth.login.success` 两条；`auth.logout` 一条。
- AC-119.2 失败事件的 `detail.failedCount` 与该次响应体 `failedCount` 一致；永久封禁后的 blocked 事件 `permanent=true, lockedUntil=null`。
- AC-119.3 全部认证审计不含口令、Cookie、会话 ID、CSRF token。

#### R-120 · 实例与配置类审计事件（P0 · 首版 · 已确认）
**需求**：固定 action：`config.update`、`instance.create`、`instance.update`、`instance.delete`、`instance.start`、`instance.stop`、`instance.token.rotate`。成功操作 `result="success"`；`instance.start`/`instance.stop` 失败（如端口占用）记录 `result="failure"` 且 detail 含 `errorCode`（如 `PORT_IN_USE`）；`instance.delete` 被 running 拒绝可记 `result="failure"`（可选）；校验类 422 不强制审计。`actor="admin"`、`sourceIp` 实际、`target` 为 `config` 或 `instance:<id>`；detail 含变更字段：`config.update` 记录变更字段名与新值（`logLevel` 等非敏感项可含值；`tlsKeyFile` 仅路径；`tunnelToken` 若经实例 PATCH 变更只记"已变更"）；`instance.update` 记录发生变化的字段名（令牌字段只记"已变更"）；`instance.start/stop` 记录 `instanceId`、`name`、结果/错误码。不得记录完整令牌、私钥内容、口令。
**验收口径**：
- AC-120.1 依次成功执行 config PATCH、实例 create、update、start、stop、token rotate、delete → `GET /api/audit` 每一类各有一条 `success`，`target` 与对象一致。
- AC-120.2 审计 detail 的变更字段集合与请求体实际修改字段一致（例如 PATCH `{"compressionLevel":22,"name":"x"}` 的 `instance.update` detail 含这两个字段名）。
- AC-120.3 端口被外部占用时 start：出现 `instance.start` `result="failure"`，detail 含 `errorCode="PORT_IN_USE"`。
- AC-120.4 任何审计不含 `tunnelToken` 完整值、私钥 `PRIVATE KEY` 内容或口令。

#### R-121 · 封禁文件热加载审计（P1 · 首版 · SE 推导）
**需求**：当运行时检测到 `bans.json` 被外部合法修改并应用，或检测到非法内容被拒，写 `bans.reload` 审计：`actor="system"`、`sourceIp="system"`、`target="bans"`、`result="success"`（成功应用）或 `"failure"`（非法内容被拒/读取错误）；detail 含记录数等摘要（如 `recordCount`、`changed` 或失败原因），不得包含其他敏感信息。服务端自身写入引发的重载不产生 `bans.reload`。启动时首次加载文件不要求产生该事件。
**验收口径**：
- AC-121.1 外部将合法文件由 0 条改为 1 条（永久封禁记录）：≤2s 后 `GET /api/audit?action=bans.reload` 出现一条 `actor="system"`、`result="success"`、detail 记录数≥1 的事件。
- AC-121.2 外部写入非法 JSON：出现 `result="failure"` 的 `bans.reload` 事件（≤2s）。
- AC-121.3 由登录失败/成功引起的服务端自身写文件不产生 `bans.reload` 事件。

#### R-122 · 审计查询 API（P1 · 首版 · 已确认）
**需求**：`GET /api/audit`（需会话）参数：`limit`（默认 100，最大 500；非法 422）、`cursor`（不透明游标）、`action`（精确匹配固定 action 码；未知 action → 422）、`result`（`success|failure|denied`；其他值 → 422）、`q`（对 `action`/`target`/`actor`/`detail` 序列化文本的大小写不敏感子串匹配）、`from`/`to`（UTC RFC3339）。按时间倒序（同时间按 id 倒序）返回 `{"items":[AuditEvent...],"nextCursor":<string|null>}`；分页不重不漏。未登录 401。
**验收口径**：
- AC-122.1 产生 ≥5 条审计后 `limit=2` 翻页：各页无重复、并集为全部、`nextCursor` 终止为 null；所有条目按时间/id 倒序。
- AC-122.2 `action=auth.login.failure`、`result=denied`、`q=<实例id>` 过滤各自只返回匹配条目；`from/to` 区间过滤正确。
- AC-122.3 非法 `limit`/`result`/`from` → 422；未登录 401。

#### R-123 · 审计不可篡改、写入时机与失败语义（P1 · 首版 · SE 推导）
**需求**：审计存储仅追加：不提供更新/删除 API 或界面；任何已成功返回的认证结果、实例变更、配置变更，其审计事件必须在响应发出前已持久化并可立即经 `GET /api/audit` 查到。若审计持久化失败（磁盘错误等），该操作必须返回 `500` `INTERNAL_ERROR` 且不得对外宣称成功（登录不签发会话；配置/实例变更不返回成功；已产生的副作用需回滚或至少不返回 2xx，并在日志记录审计失败）；保留期清理只删除过期事件，不影响新事件与查询一致性。重启不丢已确认审计。
**验收口径**：
- AC-123.1 每次成功 API 调用返回后立即（无等待）用 `GET /api/audit?limit=500` 查询，必能找到对应事件（详情字段与响应一致）。
- AC-123.2 连续执行 20 个混合操作并重启：审计事件数 ≥ 操作对应事件数且无缺失/乱序（按 id/ts 单调）。
- AC-123.3 审计查询接口对 `DELETE`/`PUT`/`PATCH` 返回 405/404，记录保持不变；日志/审计文件中已写入事件不被服务端自身重写清除（保留期清理除外）。

### 5.J Next.js 管理前端

> 前端交互验收使用桌面版最新 Chrome/Edge（开启 JavaScript）。除非特别说明，元素通过可见中文标签/按钮文字/表格列头定位（测试可用可访问名称或稳定的 `data-testid`；若使用 `data-testid`，`api-contract.md` 或前端 README 应列出）。登录页与静态资源必须未登录可访问；其余页面数据均须登录后经 API 获取。

#### R-124 · 前端技术形态、静态导出与离线资源（P0 · 首版 · 已确认）
**需求**：管理台是 Next.js（App Router 或 Pages Router 由 `architecture.md` 固定版本与选型）应用，`next.config` 配置静态导出 `output: 'export'`，构建产物为纯静态文件（HTML/JS/CSS/图片/字体），不含需要 Node 运行的服务端路由/API routes/ISR/SSR 运行时；前端不依赖任何外网 CDN、在线字体或远程脚本（构建产物中的资源全部本地打包并由 Rust 同源托管，R-05）。技术栈不得引入与后端同进程耦合的运行时。
**验收口径**：
- AC-124.1 前端源码存在 Next.js 配置且 `output` 为 `'export'`；执行文档化构建命令后产出静态目录，目录内无 `server.js`/`standalone` 等 Node 服务端运行产物。
- AC-124.2 断开外网后由 Rust 托管访问：页面、样式、脚本、字体全部加载成功，浏览器 Network 中无外部域请求。
- AC-124.3 生产构建产物由 Rust 服务端直接服务；不启动 `next start`/`next dev`/Node 进程时功能完整。

#### R-125 · 登录页与登录流程（P0 · 首版 · 已确认）
**需求**：未登录访问管理台任何路由（`/`、`/instances`、`/config` 等）显示登录页（或重定向到 `/login`）；登录页含可见的中文/可访问标签"用户名"与"密码"输入框（密码框 `type="password"`，不得回显明文）、"登录"按钮；提交调用 `POST /api/auth/login`（相对路径），提交中禁用重复提交；成功（200）后跳转到总览页并保持登录态（刷新仍登录）；凭据错误（401）显示清晰错误提示（如"用户名或密码错误"）并展示剩余尝试次数（若响应提供）；429 时显示封禁提示，包含剩余时间（倒计时格式 mm:ss 或秒）或"已永久封禁"以及"封禁期间即使密码正确也无法登录"的说明，不崩溃、不跳转；输入框为空提交给出前端校验提示或不发起导致计数的错误请求（不得把空输入计为一次失败——见下方 AC）。
**验收口径**：
- AC-125.1 未登录直接访问 `/` 与深链 `/logs`：看到登录表单；页面源代码/静态 JS 中不含管理员默认口令。
- AC-125.2 正确 `admin/Liang12123` 登录：跳转总览页，刷新后仍为已登录（顶部显示 `admin`）；浏览器 `document.cookie` 读不到会话 Cookie。
- AC-125.3 连续 4 次错误登录（通过 UI）：每次显示错误提示与剩余次数（4→1），过程中不出现白屏；第 5 次提交后显示封禁 1 分钟提示与剩余时间；封禁期间输入正确口令提交仍显示封禁提示（不进入系统）。
- AC-125.4 密码框内容不以明文显示；页面不记录/回显口令到 console、DOM 属性或 localStorage。
- AC-125.5 空用户名或空密码在 UI 层被拦截、不发送登录请求，`GET /api/bans` 显示 `failedCount` 未增加（直接向 API 发送含空字符串的合法 JSON 属于凭据错误，按 R-13/R-20 计失败；缺少字段的 JSON 才是不计数的 400）。

#### R-126 · 登录态、导航与退出（P1 · 首版 · 已确认）
**需求**：登录后所有管理页面显示一致的导航：至少"总览""实例""配置""指标""日志""审计""封禁"入口及当前用户 `admin` 与"退出登录"按钮；当前页导航高亮；点击"退出登录"调用 `POST /api/auth/logout`（带 CSRF 头）→ 清除登录态并回到登录页；退出后浏览器前进/后退或直接访问受保护路由不显示已登录数据；任意 API 返回 401 时前端清空登录态并跳转登录页（含会话过期/被登出/被其它机制失效）。
**验收口径**：
- AC-126.1 登录后逐个点击导航项均可打开对应页面且无整页 404/白屏；当前项有可见高亮；右上角显示 `admin` 与"退出登录"。
- AC-126.2 点击"退出登录"回到登录页；随后访问 `/instances` 被重定向/显示登录页，不展示实例数据；直接调用旧 Cookie 的 API 得 401。
- AC-126.3 在另一会话/通过文件让当前会话失效（或等待 TTL 过期）后，在本页点击任意刷新/操作：前端跳转登录页，不弹出原始 JSON 错误页。

#### R-127 · 总览页（P0 · 首版 · 已确认）
**需求**：登录后的默认页展示系统总览：实例总数、运行中实例数、在线客户端总数、服务运行时长（uptime）、请求速率（如当前 QPS）与累计请求数、当前错误/异常摘要（如 `errors` 总数或最近错误）；实例列表（名称、ID/端口、state 中文状态、`connectedClients`、`lastError`）并提供每个实例的快捷"启动"/"停止"操作；数据来自实例与指标 API；页面提供刷新按钮并支持自动刷新（周期 ≤5s）；执行快捷启停后立即刷新并在失败时显示错误信息（如端口占用）。无实例/无数据时显示友好的空态而非报错。
**验收口径**：
- AC-127.1 全新无实例时总览页正常渲染：实例总数 0、运行中 0、在线客户端 0，实例列表显示空态提示，无 JS 异常/错误弹窗。
- AC-127.2 创建并启动实例 A、连接一个客户端后刷新总览：实例总数 1、运行中 1、在线客户端 1；列表显示 A 的名称、`proxyPort`/`tunnelPort`、状态"运行中"、连接数 1；uptime 与请求统计可见（数值与 API 一致）。
- AC-127.3 在总览点击 A 的"停止"：A 状态变为已停止、运行中计数减 1、连接数 0；列表与 API 一致；再次点击"启动"恢复运行。
- AC-127.4 强杀客户端后 ≤5s（自动刷新）或点击刷新后：在线客户端总数/实例行连接数变为 0，实例仍显示运行中。
- AC-127.5 端口被外部占用时在总览启动实例：显示可见的中文错误提示（含端口占用含义/`PORT_IN_USE`），实例仍为已停止。

#### R-128 · 实例管理页（P0 · 首版 · 已确认）
**需求**：`/instances` 页面提供实例表格与完整管理操作：列至少含名称、ID（可截断/复制）、代理端口、隧道端口、目标（scheme://host:port）、状态（已停止/运行中/启动中/停止中）、在线客户端数、操作（启动/停止/编辑/删除/查看令牌）；"新建实例"打开表单（含 R-88 全部字段及合理默认值/提示，`proxyPort`/`tunnelPort`/`targetHost`/`targetPort`/`name` 必填标识）；编辑复用表单；删除需二次确认且仅对已停止实例可用（运行中删除按钮禁用或点击后显示"请先停止"错误）；端口冲突/名称冲突/校验失败均显示可读中文错误且表单数据不丢；操作成功后有成功提示并刷新列表与状态；轮询/自动刷新使客户端连接数、状态变化及时可见（≤5s 或操作后立即）。
**验收口径**：
- AC-128.1 通过 UI 新建实例（填写 §4.2 全部字段）：提交成功提示；表格新增一行，各列与填写一致；刷新页面后仍存在；`GET /api/instances` 存在同配置实例。
- AC-128.2 表格中点击"启动"：≤5s 内状态显示"运行中"（可含短暂"启动中"），在线客户端列 0；点击"停止"后显示"已停止"；状态与 API 一致。
- AC-128.3 UI 提交与已有实例冲突的端口 → 显示"端口冲突/PORT_CONFLICT"类错误，实例列表未新增；提交非法字段 → 字段级错误可见且已填内容保留。
- AC-128.4 运行中实例的"删除"不可直接成功（按钮禁用并提示先停止，或请求返回 409 并显示提示）；停止后删除出现确认框，确认后行消失且刷新后不再出现。
- AC-128.5 编辑已停止实例的隧道端口并保存 → 表格显示新端口；启动后实际监听新端口（旧端口拒绝连接）。
- AC-128.6 运行中实例的在线客户端数在客户端连接/断开后 ≤5s（自动刷新）或操作后刷新时与 API 一致。

#### R-129 · 实例令牌展示、复制与再生成（P1 · 首版 · SE 推导）
**需求**：登录后的实例详情/编辑区或独立"客户端接入"面板显示当前 `tunnelToken` 完整值（等宽字体）、"复制"按钮、以及可复制的客户端启动命令示例（包含当前服务器的可达主机提示/占位符、`--server-port <tunnelPort>`、`--token <tunnelToken>`，以及自签场景提示 `--insecure` 或 `--tls-ca`）；提供"重新生成令牌"按钮，点击有二次确认（说明旧客户端会断开），成功后显示新令牌并提示旧令牌失效；令牌仅登录后从实例 API 获取，绝不出现在登录页、未认证 HTML、总览/列表的公开可复制区域以外的地方（日志/审计/指标无明文）。
**验收口径**：
- AC-129.1 登录后打开实例 A 的令牌/接入面板：显示的令牌与 `GET /api/instances/A` 的 `tunnelToken` 完全一致；复制按钮可用（剪贴板或降级提示）；命令示例含正确的隧道端口与令牌。
- AC-129.2 点击"重新生成令牌"并确认：页面显示新令牌（与旧值不同、43 字符）；用旧令牌启动的客户端 ≤10s 内以退出码 2 退出；用页面上的新令牌可成功连接（`connectedClients` 变 1）；刷新页面仍显示新令牌。
- AC-129.3 未登录请求静态页面/JS 不包含任何实例令牌；`GET /api/audit` 的 `instance.token.rotate` 不含新旧令牌明文。

#### R-130 · 配置页（P0 · 首版 · 已确认）
**需求**：`/config` 页面完整呈现 R-89 要求：§4.1 全部服务端配置项分区展示与编辑（合适控件：文本/数字/开关/下拉），每项含中文标签、说明/范围提示、当前生效值、生效方式徽标（"热生效"/"重启生效"）；`pendingRestart` 项显示"待重启生效"徽标；只读项只读展示；"保存"按钮调用 `PATCH /api/config` 提交变更（只提交变更字段或全量均可），成功显示成功提示并更新显示/清除或更新待重启徽标，失败显示字段级错误且不改变页面已加载的后端有效值；刷新页面后显示 `GET /api/config` 的值；若存在需重启项，页面提示"需重启服务端后生效"。
**验收口径**：
- AC-130.1 配置页可定位到 §4.1 全部 15 个可写字段控件与 4 个只读项；每项有可见生效方式徽标；默认值与 `GET /api/config` 一致。
- AC-130.2 将 `logLevel` 改为 `debug`、`metricsIntervalSeconds` 改为 `1` 并保存：出现成功提示，API `values` 变为新值；刷新页面控件显示新值；无"待重启"标记出现在这两项上。
- AC-130.3 将 `adminPort` 改为另一空闲端口保存：成功提示且该项显示"待重启生效"；`GET /api/config` 的 `pendingRestart` 含 `adminPort`；重启服务端并打开新端口配置页，该项徽标恢复正常且值为新端口。
- AC-130.4 将 `metricsIntervalSeconds` 填为 `0` 保存：该项显示校验错误，`GET /api/config` 仍为原值；页面其他字段不被清空。
- AC-130.5 只读项（`dataDir`/`staticDir`/`metricsDbPath`/`version`）可见且不可编辑。

#### R-131 · 指标页（P0 · 首版 · 已确认）
**需求**：`/metrics` 页面可视化展示指标：至少分区"概览/请求/趋势/延迟/SSE/隧道/IP TOP/路径 TOP/错误/运行时/存储"；显示数值与人类可读单位（bytes→B/KB/MB/GB，速率 /s，耗时 ms/s）；支持实例筛选下拉（"全部实例" + 各实例，调用 `instanceId` 参数）与"刷新"按钮（可加自动刷新 ≤5s）；展示历史趋势（至少 `http.requests` 与响应/请求字节的 1m/10m/1h/24h 汇总或时间序列图/表，来自快照 `trends` 与/或 `history` API）；`metricsEnabled=false` 时显示"指标已关闭"提示而非空白/报错；无数据时显示 0/空态。页面显示的值必须来自 API，不得写死演示数据。
**验收口径**：
- AC-131.1 首页打开 `/metrics`：上述分区/标题可见；数值与 `GET /api/metrics/snapshot` 一致（在刷新后同一周期内比较）；`process`（运行时长/内存/CPU/线程）与 `storage`（已写/丢弃/写入耗时/路径）可见。
- AC-131.2 产生 3 次请求（不同路径）并刷新：请求总数 ≥3；IP TOP 出现 `127.0.0.1`；路径 TOP 出现对应规范化路径；隧道区显示在线连接/帧计数/压缩级别/压缩率；SSE 区在发起 SSE 后显示事件数与字节。
- AC-131.3 两个实例分别有流量时切换实例筛选：选择实例 A 后请求总数只反映 A（少于"全部实例"）；切回"全部实例"为合计。
- AC-131.4 将 `metricsEnabled` 设为 `false` 并刷新/等待自动刷新：页面显示指标关闭提示；恢复 `true` 后重新显示数据。
- AC-131.5 历史趋势区域在产生数据并等待 ≥2 个周期后显示非空的趋势（列表/图表/数值任一可视化形式），切换范围（如 1m/10m/1h/24h 或请求/字节指标）后仍显示相应数据。

#### R-132 · 日志页（P0 · 首版 · 已确认）
**需求**：`/logs` 页面以表格/列表展示日志，列至少：时间（本地时区可读格式）、级别、模块、实例（可选）、内容；默认按时间倒序显示最新日志；提供级别筛选（全部/trace/debug/info/warn/error 最低级别）、关键字搜索框、实例筛选、"刷新"按钮（可加自动刷新 ≤5s）；支持分页或"加载更多"；加载中/空数据/错误状态可见；日志内容中的敏感信息已由后端脱敏；新产生的日志在刷新或自动刷新后可见。
**验收口径**：
- AC-132.1 打开 `/logs`：可见最近日志行（启动日志），列齐全、时间可读、级别标签清晰；默认最新在上。
- AC-132.2 触发一次登录失败后刷新：出现包含来源 IP 与失败/封禁语义的 warn 级日志行，且不含口令文本；`level=error` 筛选后结果只含 error 或显示空态。
- AC-132.3 在关键字框输入唯一关键词并搜索：只显示匹配行；清空后恢复；实例筛选只显示该实例日志。
- AC-132.4 当日志量超过一页时"加载更多"/翻页可追加更早日志且不重复；空结果时显示"暂无日志"类空态。

#### R-133 · 审计页（P0 · 首版 · 已确认）
**需求**：`/audit` 页面以表格/列表展示审计事件，列至少：时间、操作者、来源 IP、动作（中文标签或机器码+中文说明）、对象、结果（成功/失败/拒绝）、详情；默认时间倒序；提供动作筛选、结果筛选、关键字搜索与"刷新"按钮（可加自动刷新 ≤5s）；支持分页或"加载更多"；详情可展开/悬浮查看脱敏后的 detail；新事件（登录、封禁、实例启停、配置修改）在刷新或自动刷新后可见；不提供修改/删除审计的控件。
**验收口径**：
- AC-133.1 依次执行：登录成功、错误登录、创建实例、启动实例、修改配置，然后打开/刷新 `/audit`：可看到对应 5 类事件行，各列与 `GET /api/audit` 一致，倒序排列。
- AC-133.2 按结果筛选"拒绝/denied"只显示 `auth.login.blocked` 行；按动作筛选 `instance.start` 只显示启动事件；关键字搜索实例 ID 只显示相关行。
- AC-133.3 详情中不出现口令、完整令牌、私钥、会话/CSRF；页面上没有编辑/删除审计按钮。
- AC-133.4 新事件发生后刷新出现；超过一页时可加载更早事件且不重复。

#### R-134 · 封禁记录页（P1 · 首版 · 已确认）
**需求**：`/bans` 页面展示当前内存生效的封禁/计数记录（来自 `GET /api/bans`）：列至少 IP、累计失败次数、状态（计数中 / 1 分钟封禁中 / 10 分钟封禁中 / 永久封禁 / 已到期或"可尝试"等清晰中文语义，依据 `active`/`permanent`/`stage`）、封禁到期时间（本地时间）或剩余时间、更新时间；说明文案指出"外部修改 `bans.json` 会被自动热加载"；提供"刷新"按钮并支持自动刷新（≤5s）；无记录时显示空态；记录变化（外部热加载/新失败）刷新后可见。
**验收口径**：
- AC-134.1 无记录时 `/bans` 显示空态与说明文案。
- AC-134.2 制造 1 次失败与触发 1 分钟封禁后刷新：出现两行（或对应 IP 行），状态分别为计数中/封禁中，失败次数与到期时间与 API 一致；永久封禁记录显示"永久封禁"且无倒计时。
- AC-134.3 外部向 `bans.json` 添加一条合法记录后 ≤2s+5s 内（自动或手动刷新）页面出现该行且状态正确；删除后刷新行消失。

#### R-135 · 前端健壮性、可访问性与同源约束（P1 · 首版 · SE 推导）
**需求**：所有前端数据请求使用同源相对路径 `/api/...`，不硬编码主机/端口、不请求其他源；不把口令、会话 ID、CSRF token 持久化到 `localStorage`/`sessionStorage`/IndexedDB/URL（内存变量可持有）；任何 API 401 统一处理为跳转登录页；网络错误/5xx 显示可见中文错误提示与重试入口，不白屏；所有页面全中文文案；核心表单控件有 `<label>`/可访问名称、可键盘操作；桌面 1366×768 及以上布局不遮挡关键操作；无未捕获异常导致页面崩溃；不引用外网资源（R-124）。
**验收口径**：
- AC-135.1 浏览器 Network 中所有请求（页面导航除外）URL 均为当前 origin 的相对 `/api/...` 或 `_next/...`；无跨域请求、无外网请求。
- AC-135.2 登录后检查 `localStorage`/`sessionStorage`/IndexedDB：无口令、无会话 ID、无 CSRF token（允许非敏感 UI 偏好）；页面 URL 不含这些值。
- AC-135.3 用无效/过期会话状态打开页面：自动跳转登录页并显示提示，不显示受保护数据；停掉后端或让 API 返回 500 时页面显示可见错误提示（包含重试/刷新操作），无白屏。
- AC-135.4 登录页与主要操作控件可通过键盘 Tab 聚焦、Enter/空格触发；输入框有可访问名称；页面无未捕获 console error（网络失败场景除外）。

#### R-136 · 前端构建、部署与运行文档（P0 · 首版 · SE 推导）
**需求**：前端目录含锁文件（`package-lock.json`/`pnpm-lock.yaml`）与脚本：`build` 执行 Next.js 静态导出；README（或 `docs/` 指定章节）说明 Node/pnpm/npm 版本要求、安装依赖、构建命令、产物目录（默认须与 Rust 默认 `staticDir=./web/out` 对齐或由 `--static-dir` 指定）、以及"构建后由 Rust 服务端同源托管、无需 Node 运行时"的部署方式；API 基址为相对路径、无构建期硬编码主机端口；按文档命令可从干净检出复现构建并由 Rust 托管访问。
**验收口径**：
- AC-136.1 文档中的安装+构建命令在干净环境（仅 Node/包管理器，无外网资源运行时依赖）执行成功并产出静态目录；产物含 `index.html` 与 `_next/static`。
- AC-136.2 以默认参数（`staticDir=./web/out`）或文档给出的参数启动 Rust 服务端：管理台完整可用（登录、各页面），且浏览器无 404 资源。
- AC-136.3 构建产物中检索 API 基址：不存在写死的 `localhost:3000`/固定管理端口/外网 API 域名；前端代码不含默认管理员口令。

### 5.K 非功能、安全、测试性与交付

#### R-137 · 性能与容量参考目标（P2 · 首版 · SE 建议）
**说明**：本条为参考目标，不阻断首版发布（见 AC-137.2）。
**需求**：以下为 loopback 参考机（Windows 验收机、release 构建、单实例单客户端、目标为本地回显服务）上的**参考目标**，用于发现明显退化而非硬性门槛：50 个并发持续 15s、每请求 1 KiB 往返：成功率 100%、无 5xx/连接错误；顺序 200 次 1 KiB GET：全部成功；8 MiB 上传+回显与 8 MiB 下载各一次：总耗时参考 <20s；记录 p50/p95 延迟与吞吐（req/s）入测试报告。SSE 首事件相对目标产出的附加延迟参考 <200ms。
**验收口径**：
- AC-137.1 测试报告记录上述场景的成功率、p50/p95、吞吐与 SSE 附加延迟；成功率 100% 且无内存溢出/进程崩溃为必须，数值目标仅作参考标注。
- AC-137.2 若未达标，记录瓶颈与是否影响功能验收；不因此单独判定首版失败（除非出现错误率>0、数据损坏或进程崩溃）。

#### R-138 · 基础安全响应头与默认错误处理（P1 · 首版 · SE 推导）
**需求**：管理入口的所有 HTTP 响应（静态页、API、错误）带 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`（或 CSP `frame-ancestors 'none'`）、`Referrer-Policy: no-referrer`；未捕获异常返回 `500` JSON `INTERNAL_ERROR`（通用中文/英文说明），不泄露堆栈、源文件路径、内部配置；错误响应不返回 HTML 给 API 客户端。完整 CSP 可后续细化（不得阻断首版）。
**验收口径**：
- AC-138.1 请求 `/`、`/api/health`、任一 API 错误响应：均含 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`。
- AC-138.2 触发一个内部错误路径（如不可写存储导致的 500）：响应体为 JSON 错误信封且不含 `panicked at`、`.rs:` 行号、堆栈或密钥；日志中有详情供排障。

#### R-139 · 畸形输入、帧边界与长度炸弹健壮性（P1 · 首版 · SE 推导）
**需求**：代理入口与管理入口面对畸形 HTTP、非法 TLS 握手、超大头部、半包/慢速连接时不得崩溃、不无限占用内存；返回 4xx 或关闭连接，不影响其他连接与实例状态。隧道协议必须校验握手魔数/版本、帧类型、长度与 varint：单帧载荷有明确上限（`protocol.md` 固定，且不得小于允许的最大请求体加帧头开销）；读取长度后先校验上限再分配内存，畸形/超限帧立即以错误关闭该隧道连接（客户端被移出在线集合），不得 OOM 或 panic。日志记录错误分类。
**验收口径**：
- AC-139.1 原始 TCP 连接向 `tunnelPort` 发送随机字节/非法握手/声明超大长度帧/非法帧类型：连接被拒或关闭，服务端进程存活，`connectedClients` 不增加，实例仍 running；随后正常客户端可连接。
- AC-139.2 向 `proxyPort`/管理入口发送畸形请求行、超大头部（超过实现上限）、错误 TLS ClientHello：得到 4xx/握手失败/连接关闭，服务进程与其他请求不受影响。
- AC-139.3 正常 8 MiB 请求不受帧上限误伤（R-73）；上限边界附近的帧行为在 `protocol.md` 有定义且测试通过。

#### R-140 · 依赖锁定与可复现构建（P2 · 首版 · SE 推导）
**需求**：Rust 工程提交 `Cargo.lock`，支持 `cargo build --release --locked`；前端提交锁文件并可用 `npm ci`/`pnpm install --frozen-lockfile` 复现；构建不依赖本机预装的非声明工具；依赖版本在 `architecture.md`/`README` 说明。
**验收口径**：
- AC-140.1 仓库存在 `Cargo.lock` 与前端锁文件；按锁文件命令在全新缓存环境构建成功（允许联网拉取已锁定依赖）。
- AC-140.2 两次构建的版本号一致，产物可运行。

#### R-141 · Windows 文件、端口与信号行为验收（P1 · 首版 · SE 推导）
**需求**：所有依赖平台差异的行为必须在 Windows 验收通过：原子重命名覆盖已有文件（`bans.json`/配置）、文件变更监控、端口释放后立即复用、Ctrl+C 优雅退出、路径含空格/中文的 `dataDir` 与 `--static-dir`、日志与配置 UTF-8 编码；同时代码保持 Linux 可移植（R-10）。
**验收口径**：
- AC-141.1 在 Windows 上：`bans.json` 外部修改热加载 ≤2s；`dataDir` 路径含中文与空格时一切功能正常；stop 后立即 start 同端口成功；Ctrl+C 退出码 0 且日志落盘。
- AC-141.2 `dataDir/logs/`、`bans.json`、配置 JSON 均为合法 UTF-8；无因换行符/路径分隔符导致的功能异常。

#### R-142 · 可测试性与测试缝（P1 · 首版 · SE 推导）
**需求**：为 TSE/QA 提供可执行的自动化入口：Rust 单元测试（至少覆盖封禁状态机——注入可控时钟验证 1min/10min/永久与清零、白名单 IP/CIDR、帧编解码与边界、配置校验、指标聚合与路径规范化、路径/头过滤）；集成/E2E 通过启动真实二进制 + 临时 `dataDir` + 动态空闲端口 + 自签证书/`--tls-ca`/`--insecure` 完成；`README`/`docs` 列出 `cargo test`、`cargo build --release`、前端构建、启动 server/client 的示例命令。不得要求测试等待 10 分钟才能验证 10 分钟档：允许测试通过热加载把 `bannedUntil` 调整到过去（R-24/R-28）或使用注入时钟的单元测试；生产策略值本身不得有测试后门开关。
**验收口径**：
- AC-142.1 按文档命令可运行全部 Rust 测试并通过；测试覆盖上述核心规则（可由测试报告/覆盖率说明佐证）。
- AC-142.2 QA 可按文档在 3 条命令内启动服务端+客户端并用独立 `dataDir` 隔离多个用例；无需人工点击。
- AC-142.3 单元测试证明注入时钟下封禁状态机全部分支；E2E 不依赖修改系统时钟。

#### R-143 · 文档交付与一致性（P1 · 首版 · SE 推导）
**需求**：`new/docs/` 至少包含：`requirements.md`（本文件）、`architecture.md`、`protocol.md`、`api-contract.md`、`config.md`、`test-plan.md`；根 `README.md` 说明：项目结构、构建命令（服务端/客户端/前端）、首次启动与默认登录、TLS 证书配置（含正式证书部署建议）、数据目录/备份/恢复、客户端用法与退出码、常见故障排查、测试命令。所有文档的字段名、端点、默认值与本基线一致（允许细化）。
**验收口径**：
- AC-143.1 上述文件均存在且可读；`architecture.md`/`api-contract.md`/`config.md` 中的端点、字段、默认值与 §4、§6 无矛盾（评审抽查）。
- AC-143.2 按 README 从干净检出完成构建、启动、登录、创建实例、启动客户端、发出首个代理请求的完整流程；命令与实际产物一致。

#### R-144 · 验收证据、追踪矩阵与 origin 只读确认（P0 · 首版 · 已确认）
**需求**：最终验收必须提交覆盖 R-01…R-144 的需求—用例—结果追踪矩阵（TSE 维护）与可复现命令证据；所有新增/修改文件位于 `new/`（`.agent-teams/` 团队状态由团队工具管理除外）；`origin/` 未修改（git 状态与文件哈希）。P2 项未通过须在矩阵中标注"未达标/未验证"及理由，不得隐去。
**验收口径**：
- AC-144.1 追踪矩阵中每个 R-01…R-144 均有映射用例与执行结果（通过/失败/未执行+说明）；P0 项全部通过。
- AC-144.2 `git -C origin status --porcelain` 为空且 HEAD 仍为 `d64ae14ab4fcba4422797012d37c149a50881614`；`new/` 之外无本项目改动。
- AC-144.3 验收报告列出关键命令、版本、环境（Windows 版本、Rust/Node 版本）与日志证据位置。

### 5.L 后续与非目标（保留编号与边界口径；首版不交付）

> 以下条目不作为首版验收通过条件，但测试应验证其**边界行为**（例如 CONNECT 返回 405、旧协议连接不破坏服务），防止实现越界或误解范围。阶段均为"后续"或"非目标"。

#### R-145 · 兼容旧 Java v2 隧道协议与旧配置文件迁移（非目标 · 已确认边界）
**边界**：Rust 服务端**不接受** Java v2 客户端（`HPX2` 握手/旧 zstd 帧/JSON+Base64 旧版），Rust 客户端**不连接** Java 服务端；两端必须同为 Rust 新版。不读取/不迁移 `origin` 的 `keystore.jks`、`ip-whitelist.txt`、`compression-level.txt`、旧 `metrics.db`。新协议版本号/魔数由 `protocol.md` 固定。
**验收口径**：旧 v2 握手连接新 `tunnelPort` 被拒绝/关闭且不影响实例（并入 R-139）；文档明确"新旧不兼容"；不将 Java 互通列为任何首版测试的通过条件。

#### R-146 · 通用 HTTP 正向代理：CONNECT 与任意目标隧道（非目标，后续评估）
**边界**：首版不实现标准 `HTTPS_PROXY` 语义（CONNECT 任意 host:port、绝对 URI 任意路由）；`CONNECT` 一律 405（R-68），绝不建立到任意目标的 TCP 隧道；不是开放代理。
**验收口径**：CONNECT 返回 405 且目标/任意主机无连接建立（R-68 AC-68.2）；任何请求都只到达实例配置目标（R-67）。

#### R-147 · 多目标路由、按 Host/路径前缀动态上游（非目标）
**边界**：每实例只有唯一固定 `targetScheme/targetHost/targetPort`，无路径前缀改写、无 Host 路由表、无多上游负载均衡。
**验收口径**：见 R-67 AC-67.2/67.3；文档与配置清单不含此类字段。

#### R-148 · WebSocket 与 HTTP Upgrade 透传（非目标，后续）
**边界**：首版不支持 WebSocket/`101 Switching Protocols` 双向透传；`Upgrade`/`Connection` 相关头按 R-70 剥离，带 Upgrade 的请求可被当作普通 HTTP/1.1 请求转发（目标通常返回普通响应或 400/426）；不保证任何升级成功，也不因此崩溃。
**验收口径**：带 `Upgrade: websocket` 的请求不会进入双向隧道模式；客户端不会观察到 WebSocket 会话建立；服务端稳定；其余普通 HTTP 功能正常。

#### R-149 · 修改管理员口令、多管理员、角色权限、SSO/OIDC、MFA、登录验证码、找回口令（后续）
**边界**：首版固定唯一 `admin/Liang12123`（R-13），无注册/改密/多用户/RBAC/第三方登录/验证码；这些能力排入后续版本，并须重新评估默认口令公开带来的安全风险（见 §7 Q-05）。
**验收口径**：首版 API/配置/前端不存在上述入口（R-13 AC-13.3）；默认凭据按 R-13 验收。

#### R-150 · 每实例独立 TLS 证书、ACME 自动签发、HTTP→HTTPS 重定向监听（后续）
**边界**：首版所有监听共用服务端 PEM 证书或自动自签证书（R-04）；不实现 ACME 客户端；不另开明文 HTTP 自动跳转端口（向管理/代理端口发明文 HTTP 无 HTTP 响应，R-03/R-66）。
**验收口径**：首版证书行为按 R-04；不存在 ACME/重定向端点的必需验收项。

#### R-151 · 客户端 GUI、托盘、移动端 App、系统服务安装包、自动更新（非目标）
**边界**：客户端仅有 R-52 的无界面 CLI；不交付任何图形界面、移动端或安装器/自动升级器。
**验收口径**：交付物中客户端仅为 CLI 二进制；R-52 通过。

#### R-152 · 客户端本地目标映射、路由规则、插件（非目标）
**边界**：目标完全由服务端实例配置决定（R-56）；客户端不提供本地目标/路由/插件参数或配置文件语义。
**验收口径**：R-56 AC-56.3；客户端无此类参数。

#### R-153 · 集群、高可用、多节点配置同步、分布式限流/会话共享（非目标）
**边界**：单机单进程；服务端重启期间管理入口与代理会短暂不可用（不计 SLA 违约）；不承诺跨节点共享封禁/会话/配置/指标。
**验收口径**：文档明确单机部署；所有验收在单进程上完成。

#### R-154 · `metrics.log` 文本面板、旧 `metrics.db` 导入、JVM 系统属性兼容（后续）
**边界**：首版实时面板由前端指标页承担，不再生成 `metrics.log`；不导入旧库；不读取 `-Dhttpproxy.metrics.*` 等 JVM 属性（改用 §4.1 配置项）。历史仍写 SQLite 新库（R-108）。
**验收口径**：首版测试不要求 `metrics.log` 文件或旧库兼容；`metrics.*` 配置以 §4.1 为准。

#### R-155 · JVM 专属指标（堆、GC、类加载、JVM 线程）（非目标）
**边界**：以 Rust 进程指标 `process.uptimeSeconds/cpuPercent/rssBytes/threads` 替代；不要求 JVM 字段名。
**验收口径**：R-107 通过即可；不测试 `heapUsedMb`/`gcCount` 等旧字段。

#### R-156 · 精细流量治理：按 IP/路径限速、配额、熔断、自动重试、缓存、响应压缩/改写、WAF（后续）
**边界**：首版仅有：实例并发上限（R-79）、请求体上限（R-74）、目标连接/响应头超时（R-82）、白名单（R-83）、登录封禁（R-20…R-33）；不自动重试（R-62/R-81）、不缓存、不改写/不压缩响应体（R-71/R-72）。
**验收口径**：首版不存在限速/重试/缓存相关配置项或行为；R-79/R-81 体现"不重试"边界。

#### R-157 · 日志/指标/审计远程外发（syslog/OTLP）、告警与通知（后续）
**边界**：首版仅本地持久化 + 管理 API/前端展示；无邮件/webhook/短信告警。
**验收口径**：§4.1 无外发/告警配置项；R-113/R-118 本地功能通过。

#### R-158 · 代理入口 mTLS、隧道 mTLS 客户端证书认证（后续）
**边界**：首版代理入口认证 = IP 白名单（可选）+ TLS；隧道认证 = TLS 服务端证书校验 + 实例 `tunnelToken`；不要求/不支持客户端证书。
**验收口径**：R-53/R-54/R-83 通过；文档说明无 mTLS。

#### R-159 · 管理界面多语言、主题定制、移动端适配（后续）
**边界**：首版中文桌面管理台（≥1366×768），不要求 i18n/换肤/手机布局。
**验收口径**：R-124…R-136 中文桌面验收通过即可。

#### R-160 · TLS 中间人解密、抓包、请求/响应体留存与查看（非目标）
**边界**：代理不终止目标 TLS 内容（客户端到目标为端到端 TLS 或按目标 scheme 建立连接）；服务端不存储/不展示请求/响应体原文（日志仅元数据，R-115）；不提供抓包或解密工具。
**验收口径**：R-115 脱敏检索通过；无请求/响应体持久化文件或查看页面。

---

## 6. 接口与数据格式基线（规范性）

> 本章固定 TSE/QA 可直接调用的黑盒接口外形。`architecture.md`/`api-contract.md` 可补充字段与错误码，但不得改名、删字段或改变本章语义；如确需调整，按 §8 变更。除非注明"公共"，所有 `/api/*` 均需有效会话 Cookie；标注"CSRF"的还需 `X-CSRF-Token`。

### 6.1 通用约定与错误信封

- 请求/响应字符集 UTF-8；JSON 请求体必须带 `Content-Type: application/json`（缺失时可宽容解析，但非法 JSON 一律 400）。
- 成功响应 `Content-Type: application/json; charset=utf-8`（204 与静态资源除外）。
- 错误统一信封：`{"error":{"code":"<机器码>","message":"<可读说明>","details":[{"field":"<字段>","message":"<说明>"}]?}}`；`details` 仅在字段校验/冲突类错误出现。
- 认证错误：无/无效/过期会话 → `401 UNAUTHENTICATED`（优先判定）；有效会话但缺/错 CSRF → `403 CSRF_INVALID`；两者皆无时返回 401。
- 时间：UTC RFC3339 字符串（`Z` 结尾）；封禁相关时刻建议毫秒精度；`ts` 类 epoch 秒为整数。
- 管理 API 状态码：200/201/204 成功；400 `BAD_REQUEST`（JSON 语法/方法级格式错误）；401 `UNAUTHENTICATED`；403 `CSRF_INVALID`（及白名单 403 属数据面）；404 `NOT_FOUND`；405 方法不允许（附 `Allow`）；409 冲突（`PORT_CONFLICT`/`PORT_IN_USE`/`NAME_CONFLICT`/`INSTANCE_RUNNING`）；413（数据面）；422 `VALIDATION_FAILED`；429 `IP_BANNED`；500 `INTERNAL_ERROR`。
- 登录接口为唯一免会话、免 CSRF 的状态变更端点；`GET /api/auth/session` 与 `GET /api/health` 公共。

### 6.2 端点总表

| 方法与路径 | 认证 | CSRF | 成功响应 | 主要错误 | 需求 |
|---|---|---|---|---|---|
| `POST /api/auth/login` | 公共 | 不需要 | 200 登录体 + `Set-Cookie` | 400/401/429 | R-13…R-26 |
| `GET /api/auth/session` | 公共（有则校验） | — | 200 会话体 / 401 `UNAUTHENTICATED` | — | R-17 |
| `POST /api/auth/logout` | 会话 | 需要 | 204 + 清除 Cookie | 401/403 | R-18 |
| `GET /api/health` | 公共 | — | 200 `{"status":"ok","version":"..."}` | — | R-06/R-12 |
| `GET /api/instances` | 会话 | — | 200 `{"items":[Instance,...]}` | 401 | R-36/R-51 |
| `POST /api/instances` | 会话 | 需要 | 201 Instance | 401/403/409/422 | R-35…R-38 |
| `GET /api/instances/{id}` | 会话 | — | 200 Instance | 401/404 | R-36/R-51 |
| `PATCH /api/instances/{id}` | 会话 | 需要 | 200 Instance | 401/403/404/409/422 | R-42/R-35 |
| `DELETE /api/instances/{id}` | 会话 | 需要 | 204 | 401/403/404/409 | R-43 |
| `POST /api/instances/{id}/start` | 会话 | 需要 | 200 Instance（`state="running"`） | 401/403/404/409 `PORT_IN_USE` | R-39…R-41 |
| `POST /api/instances/{id}/stop` | 会话 | 需要 | 200 Instance（`state="stopped"`） | 401/403/404 | R-41 |
| `POST /api/instances/{id}/token/rotate` | 会话 | 需要 | 200 Instance（新 `tunnelToken`） | 401/403/404 | R-95 |
| `GET /api/config` | 会话 | — | 200 配置体 | 401 | R-87 |
| `PATCH /api/config` | 会话 | 需要 | 200 配置体 | 401/403/409/422 | R-87/R-91/R-92 |
| `GET /api/metrics/snapshot` | 会话 | — | 200 快照（或 `enabled:false`） | 401/404 | R-100 |
| `GET /api/metrics/history` | 会话 | — | 200 历史体 | 401/404/422 | R-109 |
| `GET /api/logs` | 会话 | — | 200 日志页 | 401/422 | R-114 |
| `GET /api/audit` | 会话 | — | 200 审计页 | 401/422 | R-122 |
| `GET /api/bans` | 会话 | — | 200 封禁列表 | 401 | R-30 |
| 非 `/api` 的 `GET` | 公共（静态） | — | 静态文件或 `index.html` 回退 | 404（无 staticDir 时明确错误） | R-05/R-06 |

> `GET /api/auth/session`、`POST /api/auth/login`、`GET /api/health` 之外的 `/api/*` 若路径不存在：已认证 → 404 JSON `NOT_FOUND`；未认证 → 401。`/api/auth/login` 的非 POST 方法 → 405 + `Allow: POST`。

### 6.3 实例对象 `Instance` 与列表

```json
{
  "id": "0b0e7a52-6f6e-4b0a-9d5e-2f0c1a2b3c4d",
  "name": "api-a",
  "proxyPort": 20001,
  "tunnelPort": 20002,
  "targetScheme": "http",
  "targetHost": "127.0.0.1",
  "targetPort": 18080,
  "ipWhitelist": [],
  "compressionLevel": 12,
  "tunnelToken": "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
  "maxRequestBodyBytes": 67108864,
  "maxConcurrentRequests": 1024,
  "heartbeatIntervalSeconds": 30,
  "targetConnectTimeoutMs": 10000,
  "targetResponseHeaderTimeoutMs": 60000,
  "targetTlsInsecure": false,
  "desiredState": "stopped",
  "status": {
    "state": "stopped",
    "since": "2026-12-20T12:00:00.000Z",
    "lastError": null,
    "connectedClients": 0
  }
}
```
- `POST /api/instances` 请求体：可配置字段子集，必填 `name/proxyPort/tunnelPort/targetHost/targetPort`；可选字段缺省取 §4.2 默认值（`targetScheme` 缺省 `"http"`；`tunnelToken` 缺省自动生成）。
- 列表响应：`{"items":[Instance,...]}`，按创建时间升序。
- `state` 稳定值为 `"stopped"`/`"running"`；进行中可短暂为 `"starting"`/`"stopping"`；`since` 为进入当前状态时刻。

### 6.4 认证、配置、封禁、日志、审计响应形状

**登录成功 200**
```json
{
  "user": {"username": "admin", "role": "admin"},
  "csrfToken": "<随机串 ≥128bit>",
  "expiresAt": "2026-12-21T00:00:00.000Z"
}
```
响应头：`Set-Cookie: httpx_admin_session=<id>; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=<sessionTtlSeconds>`。

**登录失败 401**
```json
{
  "error": {"code": "INVALID_CREDENTIALS", "message": "用户名或密码错误"},
  "failedCount": 1,
  "remainingAttempts": 4
}
```

**封禁 429（临时）**
```json
{
  "error": {"code": "IP_BANNED", "message": "登录失败次数过多，当前 IP 已被临时封禁"},
  "ban": {
    "ip": "127.0.0.1",
    "failedCount": 5,
    "permanent": false,
    "lockedUntil": "2026-12-20T12:01:00.000Z",
    "retryAfterSeconds": 60
  }
}
```
响应头：`Retry-After: <整数秒>`。永久封禁时 `permanent=true`、`lockedUntil=null`、`retryAfterSeconds=null`，无 `Retry-After` 要求。

**`GET /api/auth/session` 200**：`{"authenticated":true,"user":{"username":"admin","role":"admin"},"csrfToken":"...","expiresAt":"..."}`。

**`GET /api/config` 200 / `PATCH /api/config` 200**
```json
{
  "values": {
    "adminBind": "0.0.0.0", "adminPort": 9443,
    "tlsCertFile": null, "tlsKeyFile": null,
    "sessionTtlSeconds": 43200, "logLevel": "info",
    "logRetentionDays": 7, "auditRetentionDays": 90,
    "metricsEnabled": true, "metricsIntervalSeconds": 10,
    "metricsRetentionDays": 7, "metricsMaxIps": 10000,
    "metricsMaxPaths": 1000, "metricsStoreTopIps": 100,
    "metricsStoreTopPaths": 100
  },
  "effective": {
    "adminBind": "0.0.0.0", "adminPort": 9443,
    "tlsCertFile": null, "tlsKeyFile": null,
    "sessionTtlSeconds": 43200, "logLevel": "info",
    "logRetentionDays": 7, "auditRetentionDays": 90,
    "metricsEnabled": true, "metricsIntervalSeconds": 10,
    "metricsRetentionDays": 7, "metricsMaxIps": 10000,
    "metricsMaxPaths": 1000, "metricsStoreTopIps": 100,
    "metricsStoreTopPaths": 100,
    "dataDir": "D:\\proxy\\new\\data",
    "staticDir": "D:\\proxy\\new\\web\\out",
    "metricsDbPath": "D:\\proxy\\new\\data\\metrics\\metrics.db",
    "version": "0.1.0"
  },
  "pendingRestart": [],
  "applyMode": {
    "adminBind": "restart", "adminPort": "restart",
    "tlsCertFile": "restart", "tlsKeyFile": "restart",
    "sessionTtlSeconds": "hot", "logLevel": "hot",
    "logRetentionDays": "hot", "auditRetentionDays": "hot",
    "metricsEnabled": "hot", "metricsIntervalSeconds": "hot",
    "metricsRetentionDays": "hot", "metricsMaxIps": "hot",
    "metricsMaxPaths": "hot", "metricsStoreTopIps": "hot",
    "metricsStoreTopPaths": "hot"
  },
  "readOnly": {
    "dataDir": "D:\\proxy\\new\\data",
    "staticDir": "D:\\proxy\\new\\web\\out",
    "metricsDbPath": "D:\\proxy\\new\\data\\metrics\\metrics.db",
    "version": "0.1.0"
  }
}
```
- `PATCH /api/config` 请求体：上述 15 个可写字段的任意子集（禁止 `effective/pendingRestart/applyMode/readOnly/dataDir/staticDir/metricsDbPath/version` 等未知/只读键 → 422）。
- `pendingRestart`：仅含"重启生效"字段中 `values[f] != effective[f]` 的字段名（CLI 覆盖使 effective 保持 CLI 值时仍列出差异）；`effective` 中热字段始终等于 `values`。

**`GET /api/bans` 200**
```json
{
  "records": [
    {"ip": "127.0.0.1", "failedCount": 5, "permanent": false,
     "bannedUntil": "2026-12-20T12:01:00.000Z", "active": true,
     "stage": "ban_1m", "updatedAt": "2026-12-20T12:00:00.000Z"}
  ],
  "lastLoadedAt": "2026-12-20T12:00:00.000Z"
}
```
永久封禁时 `bannedUntil=null`、`permanent=true`、`stage="permanent"`；未封禁时 `bannedUntil=null`（到期的临时封禁记录可保留原 `bannedUntil` 或置 null，但 `active=false` 且 `stage` 保留累计档位；`api-contract.md` 固定一种）。

**`GET /api/logs` 200**：`{"items":[{"ts":"...Z","level":"info","module":"auth","message":"...","instanceId":null,"requestId":null,"clientId":null}],"nextCursor":null}`（可选字段缺省可为 null 或省略）。
**`GET /api/audit` 200**：`{"items":[{"id":"...","ts":"...Z","actor":"admin","sourceIp":"127.0.0.1","action":"instance.start","target":"instance:<id>","result":"success","detail":{}}],"nextCursor":null}`。

### 6.5 `bans.json` 规范

同 R-27 的 JSON。补充：`records` 为数组（可空）；记录不得重复 `ip`；`failedCount` 为 ≥1 的整数；`permanent` 为布尔；`bannedUntil` 为 RFC3339 UTC 字符串或 `null`；`updatedAt` 为 RFC3339 UTC 字符串。加载时若 `permanent=false` 且 `failedCount≥15` 规范化为 `permanent=true, bannedUntil=null`；若 `failedCount` 处于 5–9/10–14 且 `permanent=false` 且 `bannedUntil` 有效，按临时封禁处理；外部可将临时记录的 `bannedUntil` 设为过去以模拟到期（保持 `failedCount` 以继续累计）。`records` 中任一条目非法（含 `failedCount≤0`、非法 IP、重复 IP、非法时间）即整份文件非法（R-29）。文件顶层或记录对象中未知的额外字段应被忽略而不判非法（向前兼容）。

### 6.6 指标快照、历史与 SQLite 规范

**`GET /api/metrics/snapshot[?instanceId=<id>]` 200（`enabled=true`）** 顶层字段（可增不可改名/删）：
| 字段 | 类型 | 含义 |
|---|---|---|
| `enabled` | bool | `true` |
| `ts` | int | 最近一次汇总的 epoch 秒 |
| `role` | string | `"server"` |
| `intervalSeconds` | int | 当前汇总周期 |
| `uptimeSeconds` | int | 进程运行秒数 |
| `totals` | object<string,int> | 至少含：`http.requests, http.blocked, http.requestBytes, http.responseBytes, sse.events, sse.bytes, sse.streams.started, sse.streams.completed, sse.streams.aborted, requests.completed, requests.failed, requests.durationMs, tunnel.opens, tunnel.closes, tunnel.packetsOut, tunnel.packetsIn, tunnel.bytesOut, tunnel.bytesIn, tunnel.payloadOut, tunnel.payloadIn, tunnel.heartbeatsOut, tunnel.heartbeatsIn, target.requests, target.requestBytes, target.responseBytes, target.sseEvents, target.sseBytes, target.failures, errors, latency.server.count, latency.server.sumMs, latency.target.count, latency.target.sumMs, duration.targetSse.count, duration.targetSse.sumMs, duration.sse.count, duration.sse.sumMs` |
| `deltas` | object<string,int> | 至少含：`http.requests, http.blocked, http.requestBytes, http.responseBytes, sse.events, sse.bytes, requests.completed, requests.failed, tunnel.packetsOut, tunnel.packetsIn, tunnel.bytesOut, tunnel.bytesIn, target.requests, target.failures, target.responseBytes, errors` |
| `rates` | object<string,number> | 对 `http.requests, http.requestBytes, http.responseBytes, sse.events, sse.bytes, tunnel.bytesOut, tunnel.bytesIn, target.requests, errors` 各给出 `<name>@1s`、`<name>@10s`、`<name>@1m` |
| `trends` | object<string,int> | 对 `http.requests, http.requestBytes, http.responseBytes, sse.events, errors` 各给出 `@1m/@10m/@1h/@24h` |
| `requestSeries` / `sseSeries` | int[] | 最近 ≤60 个 1 秒增量，旧→新 |
| `gauges` | object<string,int> | 至少含 `requests.inFlight, target.inFlight, tunnel.active, connectedClients, latency.server.maxMs, latency.target.maxMs, duration.targetSse.maxMs, duration.sse.maxMs` |
| `gaugePeaks` | object<string,int> | 至少含 `requests.inFlight, target.inFlight`（报告周期峰值，读后清零） |
| `methods` | object<string,int> | 方法计数（标准方法或 `OTHER`） |
| `statusClasses` | object<string,int> | `1xx…5xx` 与 `target.1xx…target.5xx` |
| `errorsByCategory` | object<string,int> | 错误分类计数（R-106） |
| `buckets` | object<string,int> | 前缀 `latency.server.`, `latency.target.`, `duration.targetSse.`, `duration.sse.` 各含 `10ms,50ms,100ms,500ms,1s,5s,>5s,total`；`size.request.`, `size.response.`, `size.targetResponse.` 各含 `1KB,10KB,100KB,1MB,>1MB,total`（键形如 `latency.server.total`、`size.request.10KB`） |
| `tunnel` | object | `{"packetsOutByType":{"REQUEST":0,"RESPONSE":0,"SSE_HEAD":0,"SSE_CHUNK":0,"SSE_END":0,"HEARTBEAT":0},"packetsInByType":{...},"compressionLevel":12,"window":"512KB"}` |
| `ips` | array | 每项 `{ip,requests,blocked,requestBytes,responseBytes,errors,inFlight}`，按 requests 降序；含 `__overflow__`（如有） |
| `ipsFromPreviousPeriod` | bool | `ips` 是否沿用最近一次非空周期 |
| `paths` | array | 每项 `{path,requests,requestBytes,responseBytes,errors}`，同上规则 |
| `pathsFromPreviousPeriod` | bool | 同上 |
| `instances` | array | 每项 `{id,name,state,connectedClients,totals:{...}}`，`totals` 至少含该实例的 `http.requests, requests.completed, requests.failed, http.responseBytes, target.requests, tunnel.active, errors`；全局查询含全部实例，带 `instanceId` 时仅含该实例 |
| `process` | object | `{uptimeSeconds,cpuPercent,rssBytes,threads}` |
| `storage` | object | `{queueSize,written,dropped,lastWriteMs,writeFailures,dbPath}` |

- `instanceId` 过滤语义：`totals/deltas/rates/trends/gauges/methods/statusClasses/errorsByCategory/buckets/tunnel/ips/paths` 中除进程/存储外的指标仅统计该实例；`process`/`storage`/`uptimeSeconds` 仍为进程级；`instances` 仅含该实例。`instances[].totals` 的键至少见上表。
- `enabled=false`：`{"enabled":false,"ts":<epoch秒>}`。

**`GET /api/metrics/history`**：请求参数 `metric`（必填，至少支持 `http.requests, http.requestBytes, http.responseBytes, sse.events, errors, tunnel.bytesOut, tunnel.bytesIn, target.requests`）、`range`（`1m|10m|1h|24h`，默认 `1h`）、`instanceId`（可选）；响应 `{"metric":"http.requests","range":"1h","stepSeconds":60,"points":[{"ts":1797772800,"value":12}]}`；`1m` 用原始汇总周期样本（`stepSeconds` = 当前汇总周期），`10m/1h/24h` 用 60 秒桶（`ts/60*60`，`stepSeconds=60`）；`points` 升序；未知 metric/range/instanceId → 422（instanceId 不存在 → 404）；未登录 401。

**SQLite（R-108）**：表名、列名、主键与视图名如 R-108；允许追加列（如 `instance_id TEXT`、`name TEXT`）。`metric_samples.kind` 取值集合：`delta, gauge, gaugePeak, rate, bucket, count`（不得出现 `total`）。`metric_samples.role="server"`。`ip_usage`/`path_usage`/`error_stats` 的 `role="server"`。`path_usage.path` 为规范化路径；`ip_usage.ip` 为规范化 IP 或 `__overflow__`。

### 6.7 管理 API 错误码表

| HTTP | `error.code` | 触发场景 |
|---|---|---|
| 400 | `BAD_REQUEST` | JSON 语法错误/请求体结构不可解析 |
| 401 | `UNAUTHENTICATED` | 缺会话、会话无效/过期/被注销/因封禁失效 |
| 401 | `INVALID_CREDENTIALS` | 登录凭据错误且未触发封禁（体含 `failedCount`/`remainingAttempts`） |
| 403 | `CSRF_INVALID` | 状态变更请求缺/错 `X-CSRF-Token` |
| 404 | `NOT_FOUND` | 资源/路由不存在（`/api/*` 不回退 HTML） |
| 405 | `METHOD_NOT_ALLOWED` | 端点存在但方法不符（附 `Allow` 头） |
| 409 | `PORT_CONFLICT` | 配置端口与管理端口/其他实例端口冲突 |
| 409 | `PORT_IN_USE` | start 时操作系统端口绑定失败 |
| 409 | `NAME_CONFLICT` | 实例名称（trim、忽略大小写）重复 |
| 409 | `INSTANCE_RUNNING` | 运行中实例被 PATCH 结构字段/被 DELETE |
| 422 | `VALIDATION_FAILED` | 字段类型/范围/枚举/格式非法（`details` 列字段） |
| 429 | `IP_BANNED` | 触发封禁或锁定期内登录（体含 `ban`） |
| 500 | `INTERNAL_ERROR` | 未预期内部错误/持久化失败（不泄露堆栈） |

### 6.8 代理数据面错误码（响应体 `{"error":{"code":"...","message":"..."}}`）

| HTTP | code | 场景 | 需求 |
|---|---|---|---|
| 403 | （无 JSON；`text/plain` 体 `Forbidden: IP not allowed`） | 实例白名单拒绝 | R-83 |
| 405 | `METHOD_NOT_ALLOWED` | CONNECT/TRACE/未知方法（附 `Allow`） | R-68/R-85 |
| 413 | `PAYLOAD_TOO_LARGE` | 请求体超过 `maxRequestBodyBytes` | R-74/R-85 |
| 502 | `BAD_GATEWAY` | 目标不可达/连接被拒/DNS/TLS 校验失败/目标或客户端在响应头前失败/目标畸形响应 | R-81/R-82/R-85 |
| 503 | `NO_CLIENT_CONNECTED` | 实例 running 但无在线客户端 | R-80 |
| 503 | `CONCURRENCY_LIMIT` | 超过 `maxConcurrentRequests` | R-79 |
| 504 | `GATEWAY_TIMEOUT` | 目标连接超时或响应头超时 | R-82/R-85 |

---

## 7. 待确认项与 SE 建议（Q 表）

> 以下为需求原文未明确、由 SE 裁定基线默认值的取舍。**执行规则**：自本基线冻结起按"SE 建议"列执行；用户或项目经理若在对应工作包开工前提出不同决定，由项目经理记录并走 §8 变更（更新本文件版本与 R 条目）；未提出异议则视为采纳，不再阻塞实现与测试。

| 编号 | 待确认问题 | 基线采用的 SE 建议 | 关联 R | 若否决的影响 |
|---|---|---|---|---|
| Q-01 | 是否兼容旧 Java v2 隧道协议/旧配置文件？ | **不兼容**：新协议，双端必须同为 Rust 新版；不迁移旧文件 | R-145、R-01 | 若需兼容，需新增协议适配层与迁移需求，工期与测试范围显著扩大，应在编码前决定 |
| Q-02 | 是否支持通用 `CONNECT`、绝对 URI 任意主机、多目标路由？ | **首版不支持**：仅 HTTPS 入口 + 单实例单固定目标；CONNECT/未知方法 405；绝对 URI 只取 path+query | R-146、R-147、R-67、R-68 | 若需标准正向代理/多目标，需新增路由配置、CONNECT 隧道与相应安全策略 |
| Q-03 | 转发目标由谁配置？ | **服务端实例级配置**；客户端通用、不带目标参数 | R-56、R-38 | 若保留 origin 的客户端指定目标，将破坏"服务端配置全量可管"与多实例一致性 |
| Q-04 | 一个实例允许多少客户端？ | **允许多个已认证客户端同时在线**，均衡分发、每请求只发一次、不自动重试 | R-62、R-81 | 若只允许 1 个，需定义替换/抢占规则与对应测试 |
| Q-05 | 管理口令是否可改、是否多管理员？安全风险如何处置？ | 首版**固定唯一管理员 `admin/Liang12123`**，无改密/多用户；改密与多用户列后续 R-149。正式公网部署建议在首版验收后优先排期改密，并由部署方在网络层/前置代理限制管理入口来源；口令不以明文落盘 | R-13、R-14、R-149 | 若要求首版即可改密，需新增凭据存储/改密 API/UI/审计与测试；需在 backend-control 开工前确认 |
| Q-06 | 管理入口默认端口与实例端口默认值？ | 管理入口默认 `0.0.0.0:9443`；实例 `proxyPort/tunnelPort` **创建时必填**、无全局默认（表单可提示建议值） | R-03、R-34、R-37 | 若要求 admin 默认 443 或实例提供默认端口，需同步调整冲突规则与部署文档 |
| Q-07 | TLS 证书来源与共享方式？ | 服务端统一 PEM 证书/私钥（或缺省自动自签），管理/实例代理/隧道共用；每实例独立证书与 ACME 后续 | R-04、R-150 | 若需每实例独立证书，需扩展实例配置与热加载语义 |
| Q-08 | 代理实例的 IP 白名单是否约束管理入口/隧道端口？ | **不约束**：白名单只作用于实例 `proxyPort` 的代理请求；管理入口只受登录封禁，隧道端口只受令牌 | R-33、R-83 | 若管理入口受实例白名单影响会造成运维锁死，不建议 |
| Q-09 | 运行中实例能否改配置/删除？ | 仅热字段可 PATCH；结构字段（端口/scheme/host/port）须先 stop；DELETE 仅限 stopped | R-42、R-43 | 若要求运行中改结构字段热切换监听，需要更复杂的重绑与中断语义 |
| Q-10 | `bans.json` 的外部编辑/删除语义与格式？ | JSON 数组 `records`，字段固定（R-27）；外部合法修改整文件热加载；非法保留旧状态；删除=清空并重建空文件；阈值档位固定 | R-27…R-30 | 若希望删除文件保留旧规则，需调整 R-29 与测试；若用其他格式（如 TOML/行文本）需在开工前定稿 |
| Q-11 | 指标历史存储是否保留 SQLite 表/视图命名？默认压缩级别与指标参数？ | 保留 origin 表名/视图名（允许加列）；`role="server"`；默认 `compressionLevel=12`；指标默认 enabled=true/interval=10/retention=7/maxIps=10000/maxPaths=1000/storeTop=100（与 origin 代码默认一致） | R-108、R-58、R-94、§4.1 | 若不保留旧命名，历史验收查询与迁移说明需重写；默认值调整影响基线测试 |
| Q-12 | 代理失败/拒绝的状态码与响应体是否沿用 origin（500、纯文本 403）？ | 白名单 403 沿用 origin 纯文本；其余代理错误统一 JSON：405/413/502/503/504（R-85），目标返回的原样透传 | R-68、R-74、R-80…R-85 | 若要求全部纯文本或沿用 500，需统一调整错误契约与用例 |

---

## 8. 基线执行规则与变更控制

1. **效力**：本文件 v1.0 经 t1 交付后即为需求与验收口径唯一基线。`architecture.md`、`protocol.md`、`api-contract.md`、`config.md`、`test-plan.md`、`README` 与本文件不一致时以本文件为准；发现不一致应提变更或修订下游文档。
2. **可细化不可改义**：SE 在 t2 及后续对端点附加字段、内部文件布局、协议帧格式、错误码补充、日志/审计存储格式的细化不视为需求变更，但不得改变 R 条目中可观察的行为、状态码、字段名、默认值、阈值与时限。新增字段/端点须在 `api-contract.md` 记录并保持向后兼容。
3. **三类来源的处理**：
   - "已确认"条目：不得由 SE/实现者单方面弱化；弱化必须经用户/项目经理同意并记录变更。
   - "SE 推导"条目：为保证已确认需求可验收所必需；如实现证明某推导不可行，SE 可提出等价替代，但须保持可观察验收目标不降低并更新文档与测试。
   - "SE 建议"条目：按 §7 规则默认执行，开工前可被用户/项目经理否决。
4. **变更流程（CR）**：任何对编号条目的语义修改（阈值、状态码、字段默认值、范围、范围边界、把后续/非目标提前等）须由提出者写明：涉及的 R 编号与 AC、现状、期望变更、影响的下游文档/测试；经项目经理确认后由 SE 更新本文件并递增版本号，在文末"变更记录"追加一行。**已发布 R 编号永不复用/重排**；新增需求追加 `R-161` 起。删除需求须标注"废弃（被 CR-xx 取代）"而非抹去。
5. **歧义的裁决**：测试若遇文档未覆盖的歧义，以"用户已确认需求 > 本文件已写明的数值/状态码/字段 > origin 行为（仅当本文件明确沿用）> SE 在 `api-contract.md` 的补充"为序；裁决结果须回写 `api-contract.md` 并在每日简报/测试计划中同步 TSE，不得只存在于实现代码或口头约定。
6. **首版完成定义（DoD）**：P0 与 P1 条目全部通过（或经项目经理书面豁免并记录风险）；P2 条目有结论（通过/未达标/未验证及理由）；无阻断级缺陷；`origin/` 未修改；追踪矩阵完整；R-143 文档齐备。
7. **测试不得依赖的内容**：未在 §4/§6/`api-contract.md` 固定的内部文件名、日志精确文案（除 R-83 白名单体与关键机器码）、CSS 类名、实现语言内部结构。

---

## 9. 验收主链路（S1–S10；TSE 据此展开用例并映射 R 编号）

> 每条主链路在 Windows 验收机、全新 `dataDir`、动态空闲端口下执行；TLS 校验使用自签证书信任或测试用 `--insecure`（客户端）/信任所有证书（HTTPS 测试客户端）。

- **S1 零配置启动与公网 HTTPS 管理入口**（R-01…R-07、R-12、R-13…R-17、R-124…R-126）：空目录启动 → `/api/health` → 明文访问管理端口无响应 → 浏览器打开登录页（静态导出由 Rust 同源托管）→ 默认凭据登录 → 刷新保持 → 会话/CSRF/Cookie 属性检查 → 深链刷新 `/instances` 200。
- **S2 递增封禁全流程**（R-13、R-15…R-16、R-20…R-33）：错误 4 次（401，remaining 4→1）→ 正确登录清零 → 再错误 4 次 → 第 5 次 429 + `bans.json` 1 分钟 → 锁定期正确口令 429 且计数/到期不变（读文件验证）→ 等待 ≥60s 到期 → 正确登录成功清零或继续错误 6–9 次（401）→ 第 10 次 429 10 分钟 → 通过外部把 `bannedUntil` 调到过去并热加载 → 错误 11–14 次（401）→ 第 15 次 429 永久 → 正确口令仍 429 → 重启仍 429 → 外部从 `bans.json` 删除该记录并热加载 → 登录 200。全程审计与 `GET /api/bans` 核对。
- **S3 `bans.json` 热加载异常**（R-27…R-30、R-121）：非法 JSON 保留旧状态不覆盖坏文件 → 修复后生效 → 运行中删除文件清空并重建空文件 → 启动时非法文件以空状态启动后修复生效 → 外部合法新增/修改计数生效。核对 `bans.reload` 审计与日志。
- **S4 实例生命周期 + 无界面客户端 + 数据面**（R-34…R-51、R-52…R-65、R-66…R-85）：创建实例（仅配置）→ start 无客户端 → 代理 503 → 启动 `httpx-client` → GET/POST/大 Body/响应头场景 → SSE 事件按时到达 → 并发请求 → 强杀客户端 → 实例仍 running + 503 → 新客户端接入（或自动重连）→ 恢复 200（重复 3 轮）→ 第二客户端在线分发 → stop（端口拒绝、在途中断、立即重启用同端口）→ 重启服务端自动恢复实例并等待客户端重连。含 CONNECT/未知方法 405、白名单 403、超限 413、并发上限 503、目标超时 504、目标 5xx 透传。
- **S5 配置全量可管**（R-86…R-98）：依次通过 API 与 UI 修改 §4.1 每个可写项、§4.2 每个实例字段 → 校验失败/冲突原子无副作用 → 热字段 ≤2s 生效观测（TTL、logLevel、metricsInterval、metricsEnabled、白名单、压缩级别、令牌轮换）→ 重启字段保存后 `pendingRestart`、重启生效 → 持久化与旧文件缺省补全 → 非 bans 文件手工修改不破坏运行/启动校验报错。
- **S6 指标、日志、审计**（R-99…R-123）：按 AC-111.1 场景产生流量 → 快照各计数精确 → SQLite 表/视图/零值/无 total 校验 → 历史查询与趋势 → 日志 API 与 UI 显示 → 审计 API 与 UI 显示（认证/实例/配置/热加载事件）→ 敏感信息全量检索（R-115）→ 指标禁用/恢复/存储异常隔离。
- **S7 管理台完整前端流程**（R-124…R-136、R-05/R-06）：登录页错误提示与封禁倒计时 → 总览统计与快捷启停 → 实例创建/编辑/启动/停止/删除/令牌复制与轮换 → 配置页保存/校验/待重启徽标 → 指标页各分区/实例筛选/历史趋势/关闭提示 → 日志页筛选/分页 → 审计页筛选/详情 → 封禁页状态 → 退出登录与 401 跳转 → 深链刷新/浏览器 Network 同源检查/无外链资源/无敏感值入 storage。
- **S8 重启与持久化**（R-08、R-09、R-17、R-46、R-98、R-108、R-118、R-123、R-141）：优雅退出与强制退出后重启 → 配置/实例/期望状态/封禁/审计/日志/历史库保留 → 会话失效需重登 → 运行实例自动恢复（失败实例隔离）→ 客户端自动重连。
- **S9 安全边界**（R-03、R-14、R-16、R-19、R-33、R-50、R-53、R-54、R-67、R-68、R-115、R-138、R-139）：明文 HTTP 到管理/代理端口无响应；未认证/CSRF/跨会话令牌被拒；错误隧道令牌退出码 2；自签校验退出码 3；absolute-form/Host 注入不改变目标；CONNECT 405；日志/审计/静态产物秘密扫描；安全响应头；畸形输入不崩溃。
- **S10 异常与健壮性**（R-40、R-41、R-59、R-63、R-76、R-77、R-79、R-81、R-82、R-106、R-110、R-139、R-141）：端口占用启动失败无残留；目标阻塞/超时 504；目标 5xx 透传；客户端中途杀进程 502/流终止；心跳半开检测；慢 SSE 不阻塞；并发上限；413；超大帧/畸形握手；数据库只读故障隔离；Windows 中文/空格路径与 Ctrl+C。

---

## 9.1 验收补充 R-161（JD）· Java 基线差分 E2E（v1.1 新增，2026-12-21）

> **来源**：用户新增验收要求（2026-12-21，PM 转达）——“Rust 版本完成后，要再做 E2E，并与原 Java 版本做对比”。按 §8 追加 **R-161**；**R-01…R-160 的编号、语义与既有追踪矩阵不变**。TSE 在 `test-plan.md` 以 JD-* 用例细化和执行本项（拟用矩阵组 `JD-M` 方法、`JD-P` 路径/查询/编码、`JD-S` 状态码、`JD-H` 头策略、`JD-B` 请求/响应体、`JD-SSE`、`JD-CONC` 并发、`JD-ERR` 目标错误/超时、`JD-MULTI` 多客户端断连重连；不占用 R 编号）。本项为最终验收前**强制检查**，除非用户书面豁免并记录风险；**没有可运行 Rust 产品（Rust Server+Client 二进制与静态前端产物）并实际跑完本项前，不得宣称项目完成或最终验收通过**。

#### R-161 · Java 基线差分 E2E（P0 · 首版/最终验收强制 · 用户已确认 2026-12-21）

**需求**：Rust 版本完成后、最终验收前，必须对**原 Java 版本**与 **Rust 版本**各自 Server+Client 端到端运行结果做同一套黑盒对照，并提交逐项对比报告；所有差异有解释与证据，不得存在未解释回归。对比按**黑盒行为等价**理解：新旧各自 Server+Client 对同一个本地目标端到端运行、使用同一组输入/请求序列，**不要求 v2/v3 协议互通**（已定不兼容；R-145 边界保持不变）。

- **JD-01 基线与只读隔离**：
  - `origin/`（原 Java 代码）**必须保持只读**；不得在 origin 内构建、运行、写缓存/日志/数据/证书。
  - 构建/运行 Java 基线前将 origin 复制到**临时目录**（例如系统临时目录或 `new/tests/artifacts/<run-id>/java-baseline/`），Gradle 用户目录/缓存、keystore、日志、dataDir、测试输出均位于临时目录或 `new/tests/artifacts/`；Rust 使用独立新 `dataDir` 与动态空闲端口；finally 清理临时进程/端口/目录（保留证据副本）；执行前后 `git -C origin status/diff/rev-parse HEAD` 核对无改动、HEAD 不变（origin_guard）。
  - Rust 产品基线：可运行的 `httpx-server`/`httpx-client` 二进制（release）与 `web/out`（如涉及登录/前端观察）；构建/启动命令、版本、哈希、环境（OS/Node/Java/Gradle/Rust 版本）写入报告。
- **JD-02 对比维度（至少覆盖）**：普通请求方法与状态码、大小写头名/值、重复头、请求/响应体保真、空响应、HEAD、204、404、大请求/大响应（含压缩行为，观察解压后的语义等价与大小/压缩差异）、SSE 事件顺序/时延/结束、并发请求/连接、目标错误映射（目标拒绝/连接失败/响应头超时/中途断开）、多客户端连接/断开/重连（新版应改进且如实记录差异）。每维度固定请求/输入、可重复、断言具体可观察量（状态码、头集合/值、body 字节或语义、SSE 事件序列与时间戳、并发错误、客户端/实例行为）。TSE 的 `JD-*` 矩阵须逐项映射到本 JD-02、R-161 与证据文件。
- **JD-03 结果分级与判定**：
  - `CONSISTENT`：新旧黑盒观察一致（按各用例定义的容差，如时延只作记录/阈值）。
  - `INTENTIONAL_DIFFERENCE`：**仅限**（a）本基线已批准的有意差异集（见下）或（b）用户/本需求新增的 new-only 增强（新增管理前端、登录/封禁、配置热加载、指标/日志/审计、多客户端、断连等待、v3 协议等）；必须有设计依据（R/K/§）与实测证据，**不得把有意增强误报为回归**。
  - `REGRESSION`：偏离既有 R/K/新基线契约、旧版已支持行为退化、崩溃/数据损坏/安全退化、或未列入允许差异集且未获用户/SE+PM 书面认可的行为偏差。**未列入允许差异的偏差一律按 REGRESSION 处理并交评审**。
  - `NOT_RUN` / `BLOCKED(ENV)`：未执行或环境阻塞**不计通过**；最终门禁不接受任何 `NOT_RUN`/`BLOCKED`（除非用户书面豁免并记录风险）。阻塞原因/复现命令必须记录。
  - **批准的有意差异初始集（SE 裁定，2026-12-21）**：`OLD_ERROR_MAPPING_500`（旧目标失败→500 空体；新按 R-82/错误映射→502/504 等）、`OLD_METHOD_REJECTION`（旧未知方法行为→新按 R-68/K-03→405）、`OLD_PATH_DECODING`（旧 `getRequestURI().getPath()` 解码/归一 vs 新 raw path 保真）、`OLD_HEADER_POLICY`（hop-by-hop/Connection 等过滤策略差异）、`OLD_SSE_CONTENT_TYPE_CASE`（旧 `Text/Event-Stream` 等大小写处理 vs 新大小写不敏感契约）、`OLD_SSE_ABORT_SEMANTICS`（旧 SSE 中止/断开语义 vs 新契约）、`NEW_MULTI_CLIENT`（旧单客户端限制→新支持多客户端）、`NEW_DISCONNECT_WAIT`（旧断连即退出/不等待→新实例保持运行等待新客户端）；以及 new-only 增强（`NEW_ADMIN_UI`、`NEW_LOGIN_BAN`、`NEW_CONFIG_HOT_RELOAD`、`NEW_METRICS_AUDIT` 等）。以上为**允许**为 `INTENTIONAL_DIFFERENCE` 的候选集，须实测确认差异真实存在并附证据；若实测一致记 `CONSISTENT`；若新行为违反既定 R（非上述允许项）仍是 `REGRESSION`。新增其他有意差异须经 SE 评估 + PM 书面记录后加入本表，不得执行时临时放宽。
- **JD-04 产物与逐项对比表**：报告至少含：运行元数据与哈希（origin HEAD、Java 副本源 commit、Rust 二进制与前端产物哈希、环境）、用例清单与 JD/R 映射、**逐项对比表**（用例 ID、维度、旧 Java 观察、Rust 观察、分级 `CONSISTENT/INTENTIONAL_DIFFERENCE/REGRESSION/NOT_RUN/BLOCKED`、差异说明/设计依据、证据路径/哈希）、所有差异解释、回归/阻塞项与决定、origin 未修改验证、残余风险与豁免（如有，须用户书面）。证据副本存 `docs/reviews/evidence/java-diff/<run-id>/` 或 `tests/artifacts/<run-id>/java-diff/`（原始日志可在大产物目录，报告引用哈希/路径）；报告置 `docs/reports/java-diff-e2e-report.md`（或 `docs/acceptance-report.md` 的独立章节 + 独立附件，TSE 定稿；文件路径以 TSE test-plan/README 为准，须在最终验收材料可追溯）。任何差异均须有解释与证据，不得只给结论。
- **JD-05 最终验收强制门禁**：最终验收必须同时满足 **① 三签齐全**（SE/TSE/PM；`final-signoff.md`）+ **② Java 差分 E2E 报告结论无 `REGRESSION`、无 `NOT_RUN`/`BLOCKED`**（本项为强制检查；实跑待 Rust 可运行产品二进制就绪后由 PM 另派任务执行；除用户书面豁免并记录风险外不得跳过）。未实跑、未出报告或含未关闭 REGRESSION/未运行项 → 最终验收不得通过、不得宣布完成；豁免仅可由用户作出并记录风险，SE/TSE/PM 不得自行豁免。本项与 R-01…R-160 的既有测试/三签并行，不替代任何既有验收项。
- **AC-161.1**：Rust 可运行产品二进制就绪后，按 JD-01 完成 Java 基线（临时目录副本）与 Rust 新版本的同一目标黑盒 E2E 实跑，产出 JD-04 报告；报告矩阵覆盖 JD-02 全部维度且每项有分级/证据。
- **AC-161.2**：报告无 `REGRESSION`、无 `NOT_RUN`/`BLOCKED`；所有 `INTENTIONAL_DIFFERENCE` 属于 JD-03 允许集或经用户/SE+PM 书面记录，且每条差异有设计依据+实测证据；new-only 增强未被误报为回归。
- **AC-161.3**：`origin/` 前后 git status/diff 空、HEAD 不变；Java 构建/运行缓存/日志/data 均在临时目录或 `new/tests/artifacts/`；最终验收材料（三签 + JD 报告/门禁结论）齐全；未满足时不得宣布完成或通过最终验收。

---

## 10. 交付与验证证据（t1）

### 10.1 交付物

| 路径 | 说明 |
|---|---|
| `new/docs/requirements.md` | 本文件：唯一需求与验收口径基线（v1.0） |
| `new/docs/architecture.md`、`protocol.md`、`api-contract.md`、`config.md` | 由 t2（SE）基于本基线产出；不在 t1 范围 |
| `new/docs/test-plan.md` | 由 TSE 基于本基线独立产出；不在 t1 范围 |

### 10.2 自检（对应 t1 验收）

- [x] 文档位于 `new/` 内且可读（`new/docs/requirements.md`）。
- [x] 覆盖用户已确认的全部功能、策略与部署约束：公网 HTTPS 管理入口、固定管理员 `admin/Liang12123`、按 IP 递增封禁（5→1 分钟、10→10 分钟、15→永久）、累计递增、成功登录清零、锁定期不计数且正确口令也拒、封禁写后端配置文件并监控热加载、登录后创建/启动/停止实例（代理端口+隧道端口）、客户端无界面、实例在客户端断连后不退出并等待新客户端、服务端配置全量前端可管、metrics/日志/审计展示、Next.js 静态导出由 Rust 同源 HTTPS 托管、origin 只读。
- [x] 每条需求有唯一编号 `R-01…R-160`、可观察验收口径（`AC-xx.n`）、阶段（首版 / 后续 / 非目标）与优先级（P0/P1/P2）。
- [x] 封禁规则全部写成可测试序列与精确状态码/响应字段（R-20…R-33），`bans.json` 结构、写入时机、热加载时限、异常与删除语义明确。
- [x] 默认边界与非目标明确：不兼容旧 Java v2（R-145）、不支持通用 CONNECT（R-146/R-68）、单目标（R-147）、目标配置在服务端（R-56）、多客户端（R-62）、固定口令风险（Q-05）等均列为 SE 建议/待确认并有基线默认值。
- [x] `origin/` 未被修改（见 §10.3）。

> 统计：共 **160** 条需求编号（`R-01…R-160`）。首版 **R-01…R-144** 共 144 条（**P0 = 62 条、P1 = 77 条、P2 = 5 条**：R-12、R-85、R-112、R-137、R-140）；后续/非目标 **R-145…R-160** 共 16 条（后续 8 条、非目标 8 条）。验收口径编号 `AC-xx.n` 与 R 编号对应。

### 10.3 origin 只读验证

- 初始状态（t1 开始时）：`git -C D:\proxy\origin status --porcelain` 输出为空；`HEAD = d64ae14ab4fcba4422797012d37c149a50881614`（提交 `fix(monitor): 拆分普通请求延迟与 SSE 流时长`）。
- t1 过程中只使用只读读取工具查看 `origin/`（`README.md`、`src/main/**`、`src/test/**`、`build.gradle`、`compression-level.txt`、`ip-whitelist.txt`、`.gitignore`），未在 `origin/` 执行任何写入、构建、格式化或测试命令。
- 交付前复核命令与期望结果：
  - `git -C D:\proxy\origin status --porcelain` → 无输出；
  - `git -C D:\proxy\origin rev-parse HEAD` → `d64ae14ab4fcba4422797012d37c149a50881614`；
  - `git -C D:\proxy\origin diff --stat` → 无输出。
- 本轮唯一新增/修改文件：`new/docs/requirements.md`（t1 过程中的临时校验文件已清理，不在 `origin/` 下）。

---

## 附录 A · origin 行为与配置映射

### A.1 origin 行为 → 新基线处置

| origin 行为 | 证据（`origin/…`） | 新基线 | 处置 |
|---|---|---|---|
| 服务端默认 HTTPS 443 + TCP 8443，单隧道单客户端，HTTPS 入口等待首个隧道连接后才 accept | `HttpServerProxy.java`、`Server.java`、`Single.java`、`HttpProxyApplication.java` | 每实例独立 `proxyPort`/`tunnelPort`；启动不等待客户端（R-39）；多客户端（R-62）；断连不退实例（R-63/R-64） | 改变（修复） |
| 隧道 v2：`HPX2`+zstd+二进制帧/心跳 | `protocol/*`、`SocketProtocol.java`、`HttpSerializer.java` | 新协议由 `protocol.md` 固定，语义覆盖请求/响应/SSE/心跳/压缩；不兼容 v2（R-145） | 替换 |
| 客户端 trust-all、CLI 携带目标 | `Client.java`、`HttpClientProxy.java` | 默认校验/`--tls-ca`/`--insecure`（R-53）；目标由实例配置（R-56） | 改变 |
| 请求体整包读入后经隧道；普通响应整包；SSE 头/块/结束流式 | `ForwardRequestHandler.java`、`HttpSerializer.java`、`HttpClientProxy.java` | 请求体整包+上限（R-69/R-74）；普通响应保真（R-71/R-72）；SSE 流式（R-75/R-76） | 保留并增强 |
| 请求/响应头过滤固定列表 + HTTP/2 伪头；Host 由目标重建 | `HeaderPolicy.java`、`HttpClientProxy.java`、`ForwardRequestHandler.java` | R-70/R-71（新增 Connection 逐项头过滤） | 保留并增强 |
| 路径 = `getRequestURI().toString()` 拼到固定目标；目标失败回 500 空体；未知方法抛错 | `ForwardRequestHandler.java`、`HttpClientProxy.java` | 路径保真+防开放代理（R-67）；失败映射 502/504（R-82）；405（R-68） | 保留语义，改变错误映射 |
| SSE 判定 `Content-Type` 含 `text/event-stream`；16KB 读缓冲逐块透传 | `HttpClientProxy.java` | R-75（大小写不敏感、首包及时、逐事件 flush） | 保留 |
| IP 白名单文件 10s 轮询、CIDR/逗号/注释、空=全放行、非法保留旧规则、运行中删除保留 | `IpWhitelist.java`、`IpWhitelistTest.java` | 实例 `ipWhitelist`、API 热生效 ≤2s、非法 PATCH 422 保留原值（R-83/R-93）；文件方式不再使用 | 改变配置载体 |
| 压缩级别文件 10s 轮询、1–22、默认代码 12/模板 22、窗口映射、活动隧道帧边界热切换 | `CompressionConfig.java`、`SocketProtocol.java` | 实例 `compressionLevel` 默认 12、热生效、窗口映射与压缩率指标保留（R-58/R-94） | 保留语义，改变配置载体 |
| `keystore.jks` 固定路径/口令，服务端共用 | `HttpServerProxy.java`、`Server.java` | 服务端 PEM 配置/自动自签（R-04） | 替换 |
| 指标：1s 采样、10s 汇总、中文面板文件、SQLite 四表两视图、Top/溢出/最近非空沿用、路径数字段归一、60 槽序列、JVM 指标 | `monitor/*` | R-99…R-112：保留计数/分桶/桶名/表视图/Top 规则；面板改前端；JVM 指标改 Rust 进程指标；`role="server"` | 保留+适配 |
| 日志仅控制台 INFO | `log4j2.xml` | 持久化日志 + API + 页面 + 脱敏（R-113…R-117） | 增强 |
| 无管理面/会话/审计/实例管理/配置页 | — | R-03、R-13 组、R-34 组、R-86 组、R-118 组、R-124 组 | 新增 |

### A.2 origin 配置项 → 新基线映射（"全量可管"对照）

| origin 配置（位置/默认） | 新基线归属 | 生效方式 | 说明 |
|---|---|---|---|
| CLI `server [httpsPort tcpPort]`（443/8443） | 实例 `proxyPort`/`tunnelPort`（创建必填）；管理入口 `adminPort`（默认 9443） | 结构字段停止后可改；adminPort 重启生效 | origin 的 CLI 端口不再存在；改为 API/前端管理（R-34/R-37/R-39） |
| `keystore.jks` / `changeit` | `tlsCertFile` / `tlsKeyFile`（默认 null→自签） | 重启生效 | R-04/R-91 |
| `ip-whitelist.txt`（10s 轮询） | 实例 `ipWhitelist` | 热生效 ≤2s | R-83/R-93；不再读工作目录文件 |
| `compression-level.txt`（10s 轮询；代码默认 12、模板 22） | 实例 `compressionLevel`（默认 12） | 热生效 ≤2s | R-58/R-94 |
| `-Dhttpproxy.compression.reload.seconds`（10） | 无（固定热生效 ≤2s） | — | 不再提供调参 |
| `-Dhttpproxy.metrics.enabled`（true） | `metricsEnabled` | 热生效 | R-90/R-110 |
| `-Dhttpproxy.metrics.interval.seconds`（10） | `metricsIntervalSeconds`（1–3600） | 热生效 | R-90/R-100 |
| `-Dhttpproxy.metrics.file`（metrics.log） | 不再存在（前端指标页实时展示）；文本面板列后续 R-154 | — | R-154 |
| `-Dhttpproxy.metrics.db`（metrics/metrics.db） | 固定 `<dataDir>/metrics/metrics.db`（只读展示 `metricsDbPath`） | 随 `--data-dir` | R-108 |
| `-Dhttpproxy.metrics.retention.days`（7） | `metricsRetentionDays` | 热生效 | R-108 |
| `-Dhttpproxy.metrics.maxIps`（10000） | `metricsMaxIps` | 热生效（下周期） | R-105 |
| `-Dhttpproxy.metrics.maxPaths`（1000） | `metricsMaxPaths` | 热生效（下周期） | R-105 |
| `-Dhttpproxy.metrics.storeTopIps`（100） | `metricsStoreTopIps` | 热生效（下周期） | R-105 |
| `-Dhttpproxy.metrics.storeTopPaths`（100） | `metricsStoreTopPaths` | 热生效（下周期） | R-105 |
| `-Dhttpproxy.metrics.fileTopIps`（10） | 不再存在（前端可展示 `storeTopIps` 返回的全部行）；列后续 R-154 | — | — |
| `-Dhttpproxy.metrics.fileTopPaths`（10） | 同上 | — | — |
| log4j2 级别 INFO（`src/main/resources/log4j2.xml`） | `logLevel`（默认 info）+ `logRetentionDays`（默认 7）+ `auditRetentionDays`（默认 90） | 热生效 | R-113/R-116/R-118 |
| 心跳间隔 30000ms 常量（Server/Client） | 实例 `heartbeatIntervalSeconds`（默认 30） | 热生效 | R-59 |
| 握手读超时 10000ms 常量 | 协议层固定（不开放配置；`protocol.md` 固定） | — | R-139 |
| 客户端 CLI `proxyIp[:port] [schema host port]`、trust-all | 客户端 `--server-host/--server-port/--token/--tls-ca/--insecure/--client-id/--log-level`；无目标参数 | 进程启动参数 | R-52/R-53/R-56 |
| 未具名（新增） | `adminBind/adminPort/sessionTtlSeconds` 等新配置；实例目标、令牌、限额、超时、`targetTlsInsecure` | 见 §4 | 新增 |

### A.3 与 origin 的有意差异（实现/测试不得按旧行为误判）

| 编号 | 差异 | 依据 |
|---|---|---|
| D-01 | 新隧道协议；不兼容 Java v2 双端 | R-145 |
| D-02 | 启动不等待客户端；零客户端可启动并就绪，代理请求 503 | R-39、R-80 |
| D-03 | 多实例、多客户端；断连不退实例；新客户端可续接 | R-45、R-62…R-64 |
| D-04 | 目标由实例配置，客户端不携带目标 | R-56 |
| D-05 | 管理面、会话、CSRF、封禁、审计、实例、配置、日志页全新 | 全篇 |
| D-06 | 代理错误状态码由 origin 的 500/异常改为 405/413/502/503/504 JSON；白名单 403 纯文本沿用 | R-68、R-74、R-80…R-85 |
| D-07 | 请求/响应头额外过滤 `Connection` 头逐项列出的头；代理不自动加压缩头、不解压 | R-70、R-71 |
| D-08 | 白名单/压缩级别从文件轮询改为实例配置 API 热生效（≤2s）；不再读 `ip-whitelist.txt`/`compression-level.txt` | R-83、R-93、R-94 |
| D-09 | 默认压缩级别 12（origin 模板为 22，代码默认 12） | Q-11 |
| D-10 | `metrics.log` 不再生成；实时面板由 Web 指标页承担；SQLite 保留表/视图名并可加列；`role="server"`；JVM 指标由 Rust 进程指标替换 | R-107、R-108、R-154、R-155 |
| D-11 | 客户端默认校验证书（origin trust-all）；`--insecure` 显式选择 | R-53 |
| D-12 | TLS 证书由 JKS 改为 PEM/自签；三面共用 | R-04 |
| D-13 | 新增请求体/并发/超时限制与令牌认证（origin 无） | R-54、R-74、R-79、R-82 |
| D-14 | 日志持久化+脱敏；新增审计持久化与页面 | R-113…R-123 |

---

## 附录 B · 测试设计要点提示（不替代 test-plan.md）

1. **时间相关**：1 分钟档必须真实等待（≥61s）以验证到期自动解除与累计；10 分钟档不要真实等待，利用 R-28 热加载把 `bans.json` 中该记录 `bannedUntil` 改到过去（保持 `failedCount`）验证；状态机边界另由注入时钟的单元测试覆盖（R-142）。所有时间断言以响应/文件中的 `lockedUntil` 为准，容忍 ±2s 请求耗时。
2. **IP 维度**：本机测试可用 `127.0.0.1` 与 `::1` 两条独立记录（确保服务端监听双栈或相应地址）；IPv4-mapped 归一由单元测试或直连测试覆盖；`X-Forwarded-For` 必须被忽略。每换一个计数场景可用成功登录清零、删除 `bans.json` 或换 IP/新 `dataDir` 隔离。
3. **不干扰登录计数**：用同一 IP 做管理 API 操作不会计数；只有 `POST /api/auth/login` 的合法 JSON 凭据失败才计数。做封禁测试前避免其他自动登录尝试（前端轮询不会调用 login）。
4. **SSE 时序断言**：用可编程目标（先写事件并 flush，再 sleep，再写）在客户端记录首个事件到达时间；不要把"响应头到达"与"首事件到达"混淆（AC-75.1 同时要求两者及时）。
5. **静态导出与同源**：测试前先构建前端产物并让 `--static-dir` 指向它；关闭 Node 进程后验证；用浏览器或 HTTP 抓包确认无外网/跨域请求。登录页源代码不得含默认口令（R-125）。
6. **秘密扫描**：R-115 的标记串要覆盖日志、审计、指标 API、`dataDir` 下文本文件、静态产物；实例 API 返回的 `tunnelToken` 是唯一允许出现完整令牌的接口响应（需登录）。
7. **并发/竞态**：登录失败并发用同一 IP 同时发请求（R-33）；实例 start/stop 并发（R-49）；指标与 SQLite 用独立连接读取（WAL）；客户端强杀用强制终止进程模拟（Windows `taskkill /F`/Kill），半开用可控 TCP 中继或暂停转发模拟（R-59）。
8. **端口管理**：为每个用例动态申请空闲端口并保证释放；`adminPort` 冲突包含 CLI 覆盖值；stop 后立即复用同端口是最易回归的点（Windows 端口释放需实现妥善处理）。
9. **401/403 顺序**：未带会话的写请求应为 401（不是 403）；带会话缺 CSRF 才是 403（R-19 AC-19.3）。
10. **P2 项**：R-137、R-140、R-112 等为参考/加分项；测试报告须给出结论但不阻断 P0/P1 通过。

---

## 附录 C · 变更记录

| 版本 | 日期 | 作者 | 说明 |
|---|---|---|---|
| v1.0 | 2026-12-20 | SE（t1, attempt 1） | 初版冻结：R-01…R-160、Q-01…Q-12、接口与数据格式基线、origin 映射与验收主链路 |
| v1.1 | 2026-12-21 | SE（CR-JD-01，按用户新增验收要求，PM 转达） | 新增 R-161（P0/最终验收强制）与 JD-01…JD-05：Rust 完成后须以原 Java 为基线做黑盒差分 E2E；Java 基线复制到临时目录只读隔离；逐项对比表/分级（CONSISTENT/INTENTIONAL_DIFFERENCE/REGRESSION/NOT_RUN/BLOCKED）；批准的有意差异初始集；最终验收=三签+无 REGRESSION/无 NOT_RUN/BLOCKED；R-01…R-160 语义/编号不变；TSE test-plan/矩阵以 JD-* 细化（详见 §9.1） |

> 后续变更请按 §8 追加行（CR 编号、涉及 R、批准人、摘要），并递增版本号；不得修改已发布 R 编号的含义。