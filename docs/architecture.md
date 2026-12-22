# httpProxy Rust 重写 + Next.js 管理台 —— 总体架构、模块边界与接口契约

| 项目 | 内容 |
|---|---|
| 文档 ID | `ARCH-HTTPPROXY-RUST-ADMIN` |
| 版本 | v1.0（2026-12-20） |
| 修订（CR 澄清） | **t125（2026-12-21，依据 SE t123 技术裁定）**：AUTH_OK 保持连接级快照；运行中 PATCH 实际改变 4 个请求级 AUTH_OK 缓存字段（`targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes`）时服务端在 `update_hot` 后 `close_all_clients()`，客户端既有重连取新 AUTH_OK（wire/version=3 不变）；`compressionLevel`/`heartbeatIntervalSeconds` 单独变化不断连；目标错误阶段分类：TCP 建连超时→ConnectTimeout/Abort2→504、TCP 已建立后 TLS 握手超时/失败/证书失败→Tls/Abort4→502、TCP 拒连/DNS/不可达→Unreachable/Abort1→502、响应头超时→Abort3→504、HTTP/1 client handshake→Protocol/Internal→502；总预算仍 `targetConnectTimeoutMs`。**不改用户需求/AC/协议 wire。** |
| 作者 / 归属 | SE（t2, attempt 1） |
| 上游基线 | [`requirements.md`](./requirements.md) v1.0（R-01…R-160、AC-xx.n、Q-01…Q-12） |
| 配套文档 | [`protocol.md`](./protocol.md)（隧道线缆协议 v3）、[`api-contract.md`](./api-contract.md)（管理 REST/数据格式/错误码）、[`config.md`](./config.md)（配置、文件布局、校验、生效、备份）、[`wbs-wave2.md`](./wbs-wave2.md)（Wave 2 工作包） |
| 质量门禁 | [`quality-gate.md`](./quality-gate.md) v1.0（2026-12-20 起立即生效）：Code Quality Bar（Rust/Next.js/TS/脚本/测试/文档）+ **三签门禁**（owner 自检 → SE review → TSE 验证 → PM 最终签署）；记录见 [`reviews/`](./reviews/README.md) |
| 规范性 | 下游实现与测试以 `requirements.md` 为需求基线、以本文及配套契约为技术基线；本文只细化不改语义；语义冲突按 requirements §8 变更；质量与评审流程以 `quality-gate.md` 为准（与功能验收并列的强制门禁）。 |

> 阅读顺序建议：PM 看 §1/§2/§12/§13/§14；backend-core 看 §2/§5/§6/§7/§8/§9/§10/§11；backend-control 看 §2/§5/§6/§7/§8/§10/§11/§12；frontend 看 §2/§10.5/§7.1/§11 与 `api-contract.md`；TSE/QA 看 §2/§6/§7/§8/§9/§12/§13 与 `protocol.md`/`api-contract.md`。**全员必读**：[`quality-gate.md`](./quality-gate.md)（Code Quality Bar 与三签门禁，立即生效）。

---

## 1. 架构目标与不变量

### 1.1 目标

1. **一个 Rust 服务端进程**（`httpx-server`）同时托管公网 HTTPS 管理入口（Next.js 静态导出 + 管理 REST API）与零到多个代理/隧道实例；**一个无界面 Rust 客户端**（`httpx-client`）连接指定实例的 `tunnelPort`，把请求转发到该实例配置的单一目标；**一个 Next.js 静态导出的管理台**由服务端同源托管。
2. 完整实现 `requirements.md` 首版 R-01…R-144：固定管理员登录与按 IP 递增封禁（持久化 + 热加载）、多实例全生命周期、配置全量前端可管、代理数据面（单目标、SSE、压缩、并发、限额、错误映射）、无界面客户端（多客户端、断连不退实例、自动重连）、metrics/日志/审计。

### 1.2 不变量（任何实现/重构不得违反）

| 编号 | 不变量 | 依据 |
|---|---|---|
| INV-01 | 数据面（代理/隧道/客户端）与控制面（管理 API/会话/登录防护/配置/审计/指标/日志/静态托管）在代码与故障域上分离：控制面不依赖任何在线客户端即可完整工作；单个实例/客户端/代理请求的异常不传播到管理入口或其他实例。 | R-45、R-48、R-63 |
| INV-02 | 实例 `start` 绝不等待客户端；`stop` 返回前双端口已释放；客户端断连只影响其承载的流，实例保持 `running` 并继续监听，新客户端认证成功即恢复服务。 | R-39、R-41、R-63、R-64 |
| INV-03 | 任一时刻每个实例配置端口只被一个监听者占用；同一实例生命周期操作串行化；对同一实例的并发 start/stop/PATCH/DELETE 结果线性一致。 | R-37、R-40、R-44、R-49 |
| INV-04 | 不产生开放代理：转发目标只由实例配置决定；`Host`/绝对 URI authority/`X-Forwarded-*` 均不能改变目标；`CONNECT`/未知方法 405 且不转发。 | R-67、R-68、R-146、R-147 |
| INV-05 | 所有对外承诺成功的持久化变更（配置、实例、封禁计数、审计、已确认的日志）在响应前落盘；配置/封禁文件更新用原子替换；`bans.json` 外部合法修改 ≤2s 整体热加载，非法内容保留最近有效状态且不覆盖坏文件。 | R-09、R-27…R-29、R-98 |
| INV-06 | 管理写请求认证优先于 CSRF；任何管理业务 API 未认证返回 401 JSON，不泄露数据；静态产物/日志/审计/指标不含口令、会话、CSRF、完整 tunnelToken（实例 API 除外）。 | R-14、R-17、R-19、R-115 |
| INV-07 | 业务异步任务不在 Tokio worker 上做阻塞 I/O 或长 CPU：文件/DB/密码哈希等走专用阻塞线程或 `spawn_blocking`；慢消费者只阻塞其所在流，不阻塞隧道读循环或同实例其他请求（协议级每流信用窗口）。 | R-77、R-110、R-139 |
| INV-08 | 新旧协议不兼容：只接受 `HPX3`（version 3）隧道；旧 Java v2 客户端/服务端不互通、不迁移旧配置。 | R-145 |
| INV-09 | 所有新增/修改代码只在 `new/` 下；`origin/` 只读。 | R-01、R-144 |

### 1.3 关键取舍（结论 + 理由）

| 编号 | 取舍问题 | 结论（首版） | 理由 | 关联 |
|---|---|---|---|---|
| K-01 | 是否兼容旧 Java v2 隧道协议/旧配置文件？ | **不兼容**：全新 `HPX3` v3 二进制协议；双端必须同为 Rust 新版；不读 `keystore.jks`/`ip-whitelist.txt`/`compression-level.txt`/旧 `metrics.db`。 | v2 是单隧道、无流控、无认证的阻塞式设计，无法承载多客户端/多路复用/背压/令牌；适配成本高且需求未要求。 | R-145、Q-01 |
| K-02 | 隧道认证方式？ | TLS 服务端证书校验（客户端默认验证）+ 每实例 `tunnelToken`（`CLIENT_HELLO` 内明文常量时间比较，仅在 TLS 通道内）；无 mTLS。 | 令牌与端口双绑定已满足"仅授权客户端可服务实例"；mTLS 列后续 R-158，避免证书分发复杂度。 | R-50、R-53、R-54、Q-04 |
| K-03 | 单目标还是多目标/通用 CONNECT？ | **单实例单固定目标**；客户端不携带目标；`CONNECT`/`TRACE`/未知方法一律 405；绝对形式 URI 仅取 path+query；无 WebSocket/Upgrade。 | 沿用 origin 实际语义（非标准正向代理）；聚焦"HTTPS 入口 + 隧道到固定目标"；通用代理列 R-146/R-147/R-148。 | R-56、R-67、R-68、Q-02、Q-03 |
| K-04 | 目标配置在客户端还是服务端？ | **服务端实例级配置**，认证成功时 `SERVER_AUTH_OK` 下发给客户端并缓存于该隧道连接生命周期。 | 满足"服务端配置全量前端可管"；客户端通用无状态；结构字段变更需 stop/start（新连接自然取新目标）。 | R-56、R-38 |
| K-05 | TLS 证书与密钥来源？ | 服务端统一 PEM（`tlsCertFile`/`tlsKeyFile`，相对 `dataDir` 或绝对）或都是 null 时自动生成自签 PEM（`<dataDir>/tls/self-signed.crt|key`，SAN `localhost/127.0.0.1/::1`）；管理入口、实例 `proxyPort`、`tunnelPort` 三面共用；rustls `ring` provider，TLS 1.2/1.3；更换证书重启生效。 | 减少首版配置面；避免 JKS/`changeit` 固定口令；自签保证零配置可启动；正式部署由运维提供 PEM。 | R-04、R-150、Q-07 |
| K-06 | 一个实例几个客户端？ | **多个已认证客户端同时在线**；轮询分发；每个请求只交一个客户端、失败不自动重发；断连不影响实例；零客户端时入口 503。 | 支持灰度/滚动重启与断连续接；不重发保证非幂等语义。 | R-62、R-80、R-81 |
| K-07 | 压缩级别作用域与热生效？ | 压缩级别是**隧道连接级**参数：`SERVER_AUTH_OK.compressionLevel` 由服务端按连接建立时的实例配置下发，双方各自编码方向使用该级别；修改配置后新隧道连接 ≤2s 采用新级别，既有隧道保持建连级别（保护正在进行的 SSE/大响应不被中断）。v1 不做连接内帧边界换级。R-58/R-94 中"新请求"按"新隧道连接上的请求/重连后的请求"实现；指标 `tunnel.compressionLevel` 报告实例当前生效配置级别，`tunnel` 可另加活动连接协商级别。 | 单条连续 zstd 流实现简单、可靠；避免异步 zstd 帧边界切换的复杂度与风险；满足 R-58 AC-58.3（进行中 SSE 不损坏）与 R-94 AC-94.1（新连接按新级别）。 | R-58、R-94、Q-11、§9.5 |
| K-08 | 管理面是否提供 SSE/WebSocket 推送？ | **v1 不新增推送端点**：前端用 REST 轮询（默认 5s；指标/日志可手动刷新），后端数据变更在请求返回时即已生效；`/api/events` 等未定义路径按未知 API 处理。 | 需求只要求展示与及时可见（≤5s 自动刷新或操作后刷新），REST 轮询实现/测试最简；SSE/WS 推送列后续优化，不改变契约。 | R-127…R-134 |
| K-09 | 管理 API 会话与 CSRF 存储？ | 服务端内存会话表（重启失效）；Cookie `httpx_admin_session`（HttpOnly/Secure/SameSite=Strict）；CSRF 头 `X-CSRF-Token` 与会话绑定；无第三方会话存储。 | 单管理员单进程；R-17 明确重启后会话失效；简单可测。 | R-16、R-17、R-19 |
| K-10 | 管理员口令存储？ | 编译期内嵌 **Argon2id PHC 哈希**（默认口令 `Liang12123` 的加盐哈希，源码/二进制/配置文件均无明文）；不提供改密/多用户（后续 R-149）。 | 满足 R-14"只以带盐强哈希参与比对"且默认凭据开箱可用；风险与缓解见 §11.6。 | R-13、R-14、Q-05 |
| K-11 | 指标历史存储？ | SQLite（`rusqlite` bundled）固定 `<dataDir>/metrics/metrics.db`；保留 origin 四表/两视图名称，追加 `instance_id` 列；`metric_samples` 按实例写行（全局查询求和），`ip_usage/path_usage/error_stats` 写全局聚合行（保持 origin 主键）；`role="server"`。 | 兼容 origin 查询与 R-108 验收；单进程内全局/实例两种视图都可从快照直接取。 | R-108、R-109、Q-11 |
| K-12 | `bans.json` 热加载机制？ | 自研轮询监控（250ms 读文件比较内容摘要）而非依赖 OS 文件事件；合法外部变化整体替换内存状态；自写同步更新"已见摘要"避免回环。 | Windows/Linux 行为一致、可测试（≤2s 上限远大于 250ms 轮询）；`notify` 在 Windows 上对原子重命名/编辑器保存模式有差异，轮询更稳。 | R-28、R-29、R-141 |
| K-13 | 实例配置持久化与并发？ | 单文件 `instances.json` 原子整体重写；内存 `ArcSwap` 配置快照供请求/隧道无锁读取；每个实例一把异步操作锁串行化生命周期与写入。 | 配置量小；原子写简单；读路径无锁；R-49 串行化易证明。 | R-09、R-49、R-98 |
| K-14 | 服务端到目标的转发实现？ | 客户端进程内用 **hyper 1.x HTTP/1.1 client + tokio-rustls(ring)** 直接向目标发请求：自行拼装 `scheme://authority + raw_target` 的 `http::Uri`（不经 WHATWG URL 解析，不做点段/编码规范化）；按目标 key（scheme/host/port/tlsInsecure）复用有界 HTTP/1.1 keep-alive 空闲连接池（每 key 4 条、总 8 条、空闲 90s；SSE/中途失败/Connection: close 不复用，隧道会话结束时清空），无可用空闲连接时新建；不自动重试、不自动重定向、不自动解压、不添加 `Accept-Encoding`；普通响应整包缓冲后经 `RESPONSE` 帧回传，SSE 用响应体帧流式转 `SSE_CHUNK`；请求体整包在入口缓冲后经单个 `REQUEST` 帧下发。 | 精确保持原始 path/query（含 `%2F` 大小写、`..` 点段、重复斜杠），避免 `reqwest`/`url` crate 的 WHATWG 规范化破坏 R-67；完全控制头与编码；不引入 aws-lc-rs 构建链。 | R-66…R-84、K-15 |
| K-15 | 流控与背压？ | 协议级**每流信用窗口**（仅客户端→服务端的 `RESPONSE`/`SSE_CHUNK` 载荷计费，初始 1 MiB、`WINDOW_UPDATE` 归还）；入口每请求整体缓冲请求体（≤`maxRequestBodyBytes`）；服务端/客户端每流有界队列，隧道读循环不等待慢流。 | 满足 R-77/R-79/R-110：慢 SSE 消费者不阻塞其他流，内存有界；实现量适中。 | §9.5、`protocol.md` §8 |
| K-16 | 管理 API 版本与路径？ | 单版本 v1，无 `/v1` 前缀（直接 `/api/...`），JSON UTF-8，错误统一信封；字段/错误码以 `api-contract.md` 固化。 | 需求 §6 已固定；前端同源相对路径。 | §6、`api-contract.md` |
| K-17 | 前端框架与部署？ | Next.js 16（App Router、React 19、TypeScript）`output: 'export'`，`npm` + `package-lock.json`；构建产物 `web/out/`；Rust 同源托管并做 SPA 回退；不引外网资源；图表用自研轻量 SVG，不引重型图表库。 | Node 24.13/npm 11.6.2 已验证可用、`next@16.5.3` 可获取；静态导出符合 R-05/R-124。 | R-05、R-124…R-136、§10.5 |
| K-18 | 取消模型？ | Tokio `CancellationToken` 树：进程 → 实例 → 代理 accept/隧道 accept/连接/流；下游断开通过 `Drop` 守卫发 `ABORT(DOWNSTREAM_CLOSED)`；实例 stop 先停 accept、等待在途 ≤3s、再取消隧道与强制中止。 | 统一、可组合、避免任务泄漏；与 R-41/R-76/R-81 对应。 | §5.3、§8、§9.5 |

### 1.4 质量门禁与三签（2026-12-20 用户硬性要求，立即生效）

- **依据**：用户新增硬性验收要求——**SE、TSE、项目经理三签才算通过**；必须严格把控质量、代码风格、可读性、注释等内容，由 SE 牵头把关。规范全文见 [`quality-gate.md`](./quality-gate.md)。
- **门禁流程**：`owner 自检（命令与结果证据、质量自检清单）→ SE 代码/架构 review（verdict=pass | needs_revision | reject，结构化 findings）→ TSE 验证（独立执行/复核 test-plan 与验收矩阵，passed | failed）→ PM 最终签署（approved | rejected）`。**三签 = SE review pass + TSE 验证 passed + PM 最终签署 approved**；owner 自检为前置必备；缺一签、签的是旧快照或存在未关闭 blocker/high/medium finding → 不算通过。任何角色不得代签或自签。
- **适用范围**：每个 WP/修复任务、每个 `kind=review` 评审任务（含 t6/t7/t16 与后续全部 round）、里程碑 M0–M4、最终验收；适用对象为全部 Rust、Next.js/TypeScript、脚本、测试与文档交付物。
- **质量否决权**：功能正确、测试全绿不能替代质量评审；可读性/命名/结构/注释/公共 API 文档/死代码或占位/错误处理/秘密脱敏/文档同步不达标时，SE 必须给出 finding，达到 blocker/high/medium 时不得 `pass`。SE 未 `pass` 前 TSE 验证门不启动。
- **记录**：评审/验证/签署写入 [`reviews/`](./reviews/README.md)（`review-log.md` 索引 + `t<task>-<scope>-r<round>.md`、`milestone-Mn.md`、`final-signoff.md`）；AgentTeams 任务状态 `completed` 不等于门禁通过。
- **最小质量命令（最终快照上执行并留痕）**：Rust `fmt --all -- --check`、`clippy --workspace --all-targets -- -D warnings`、`test --workspace`、`build --release --locked`；前端 `npm ci`、`npm run typecheck`、`npm run lint`（FE-0 起提供）、`npm run build`；脚手架/脚本回归见 `quality-gate.md` §7。
- **当前状态**：M0（WP-00）round 1 评审 t6 = `needs_revision`（F-01 high `scripts/cargo.ps1`、F-02 medium `scripts/verify.ps1`、F-03 low 根 `Cargo.toml` 依赖统一）；待 t15 修复 → t16 复审 pass → TSE 验证 → PM 签署后 M0 才算达成，WP-01…WP-04 再按 PM 依赖放行。记录见 `reviews/t6-wp00-r1.md`。

---

## 2. 部署拓扑与进程模型

### 2.1 运行拓扑

```
                      公网/管理网                                        目标侧内网
 ┌─────────────────┐  HTTPS :adminPort (默认 9443)   ┌─────────────────────────────────────────────┐
 │ 管理员浏览器     │ ──────────────────────────────▶ │ httpx-server (单进程)                        │
 │ Next.js 静态导出 │ ◀── /api/* JSON + 静态文件 ───── │  控制面: admin listener (TLS) + 静态托管      │
 └─────────────────┘                                 │          + REST API + 会话/封禁/配置/审计     │
                                                     │          + 指标/日志存储 + 调度器             │
 ┌─────────────────┐  HTTPS :proxyPort(实例A)        │  数据面: 实例A: proxy listener + tunnel listener│
 │ 代理调用方       │ ──────────────────────────────▶ │          实例B: …（各自独立监听与运行时）      │
 │ curl / SDK / …  │ ◀── 状态码/头/体/SSE 原样 ────── │  共享: 进程级 TLS 材料、指标注册表、日志       │
 └─────────────────┘                                 └──────────────────────┬──────────────────────┘
                                                                            │ TLS + HPX3 v3 隧道
                                                                            │ (令牌认证、多路复用、zstd、流控)
                                                                            ▼
                                                       ┌─────────────────────────────────────┐
                                                       │ httpx-client (无界面 CLI，每实例 N 个) │
                                                       │  连接实例A tunnelPort；收到 REQUEST 后 │
                                                       │  用 hyper+rustls 转发到实例A target ──┼────▶ 目标服务 (http/https)
                                                       └─────────────────────────────────────┘
```

- 进程内**没有**独立的数据面进程/线程池概念上的强隔离，但模块/crate 边界按控制面与数据面分离（§5），并通过 trait/句柄解耦（实例管理器只持有 `ProxyRuntime` 与监听套接字，不触碰隧道帧；`httpx-proxy`/`httpx-tunnel` 不读写配置文件）。
- 管理入口与实例监听是不同端口上的独立 TLS 监听，共享同一 `TlsAcceptor`（同一证书材料）。

### 2.2 监听与默认参数

| 监听 | 地址默认 | 证书 | 协议 | 归属模块 |
|---|---|---|---|---|
| 管理入口 | `adminBind=0.0.0.0`，`adminPort=9443`（CLI 可覆盖本次运行） | 共享服务端 TLS | HTTPS/1.1（可 HTTP/2，不作要求） | `httpx-server::admin` |
| 实例代理入口 | 实例 `proxyPort`（创建必填） | 共享服务端 TLS | HTTPS/1.1 | `httpx-proxy`（由实例管理器启动） |
| 实例隧道端口 | 实例 `tunnelPort`（创建必填） | 共享服务端 TLS | TLS + `HPX3` v3 | `httpx-tunnel` 服务端会话（由实例管理器启动 accept 循环） |
| 客户端目标连接 | 实例 `targetScheme://targetHost:targetPort` | 目标侧证书（默认系统根校验；`targetTlsInsecure` 可关） | HTTP/1.1（hyper client + tokio-rustls） | `httpx-tunnel::forward`（hyper 转发器） |

### 2.3 服务端启动顺序（严格顺序，R-02/R-48）

1. 解析 CLI/环境变量（`--data-dir`、`--admin-bind`、`--admin-port`、`--static-dir`、`--help`、`--version`；env `HTTPPROXY_DATA_DIR`）。解析失败 → stderr 说明 + 退出码 2（参数错误；非零即可）。
2. 创建 `dataDir` 及子目录（`tls/`、`logs/`、`audit/`、`metrics/`）；不可写 → 报错退出非零。
3. 读取 `<dataDir>/server.json`（不存在则用默认值并在落盘前保持内存默认）；校验合并后的 `values`；不合法 → 报错退出非零。
4. 准备日志：先 stderr 兜底，加载日志文件 writer 后输出启动日志（版本、数据目录、生效管理地址；不含秘密）。
5. 准备 TLS 材料：配置 PEM 或自动自签（R-04）；失败 → 报错退出非零。
6. 打开审计存储（加载 `audit/audit.jsonl`，分配下一个 id）；打开登录防护（加载 `bans.json`：缺失→创建空文件；非法→空状态 + 保留坏文件 + 告警）；加载 `instances.json`（缺失→空列表初始化写盘；非法→报错退出非零）。
7. 初始化 `Metrics` 与指标存储（建库/建表/视图；初始化最新零快照）、日志查询存储、会话表、配置存储。
8. **绑定管理入口监听**（`effective.adminBind:adminPort`）；失败 → 报错退出非零（例如端口被占用/与实例端口冲突/CLI 值非法）。启动 admin HTTPS 服务任务（此时 `/api/health` 可用）。
9. 启动守护任务：bans 文件监控（250ms）、指标采样/汇总调度、保留期清理、信号监听。
10. **后台**自动恢复 `desiredState="running"` 的实例（按创建顺序，互不阻塞；失败只置该实例 `stopped + lastError`，写日志/审计）。管理入口不等待此步。
11. 主任务等待退出信号；开始优雅关闭（§2.4）。

### 2.4 优雅关闭（R-08）

1. 收到 SIGINT/SIGTERM（Windows Ctrl+C/Ctrl+Break 经 `tokio::signal::ctrl_c`；Unix 另监听 SIGTERM）→ 置全局取消，停止接受新的管理连接（admin graceful shutdown，等待进行中管理请求完成，上限随总预算）。
2. 并行停止所有运行实例（每个实例采用 R-41 stop 语义：立即停 accept → ≤3s 在途宽限 → 强制关闭隧道与连接 → 释放端口），整体预算 ≤10s。
3. 停止并 join：bans watcher、指标调度器（先做最后一次 report 入队）、保留期清理任务。
4. 关闭指标存储（排空队列写库）、审计存储（sync）、日志 writer（flush）。
5. 进程退出码 0。强制杀进程（非优雅）不得导致配置文件损坏（原子写保证）；最多丢失尚未落盘的异步指标/日志尾部。

---

## 3. 技术栈、版本与工具链

### 3.1 本机/验收环境事实（t2 实测）

| 项 | 事实 | 对架构/构建的影响 |
|---|---|---|
| 工作目录 | `D:\proxy\new`；`origin\` 只读 | 所有产物在 `new/` |
| Rust | `rustc 1.100.1 (20ddd0171 2026-11-25)`、`cargo 1.100.1`，工具链 `stable-x86_64-pc-windows-msvc`（位于 `D:\user\application\.cargo\bin`、`D:\user\application\.rustup`） | 用 Rust 2021 edition（不用 nightly） |
| 工具链环境变量 | 当前进程环境里 `CARGO_HOME=D:\user\application\rust\cargo`、`RUSTUP_HOME=D:\user\application\rust\rustup` 指向**不存在**目录；实际安装在 `D:\user\application\.cargo` / `.rustup`；`cargo` 不在 PATH | 所有 Rust 验证命令必须经 `scripts/cargo.ps1`（WP-00 创建，强制设置 `CARGO_HOME`/`RUSTUP_HOME`/`PATH` 后调用真实 cargo）；README 必须写明；不要在脚本里依赖默认环境变量 |
| MSVC | VS 2022 Community，`cl.exe`/`link.exe` 可用；`cmake`/`nasm` 不在 PATH | `rusqlite bundled`、`ring` 可编译；**避免需要 cmake/nasm 的 aws-lc-rs 默认特性**（见 §3.3 风险） |
| Node/npm | Node `v24.13.0`、npm `11.6.2`、pnpm 可用；`next` 最新 `16.5.3` | Next.js 16 + React 19 + TypeScript；用 npm + `package-lock.json` |
| 网络 | crates.io / registry.npmjs.org 可达 | 首次构建需拉依赖；之后 `--locked`/`npm ci` 可复现 |
| Python | Python 3.13 可用（stdlib ssl/http.client/sqlite3/unittest） | QA E2E 自动化推荐 Python stdlib + unittest（不依赖 pytest） |
| Shell | 系统只有 **Windows PowerShell 5.1**（`powershell.exe`，无 `pwsh` 7）；`curl.exe` 自带；执行策略 RemoteSigned（本地 .ps1 可直接运行） | 所有 verify 命令使用 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\*.ps1` 或直接运行 exe；**不得**使用 PS7 专属参数（如 `Invoke-WebRequest -SkipCertificateCheck`），HTTPS 自签探测用 `curl.exe -sk` 或 Python |
| sqlite3 CLI | 可用（Android platform-tools 自带） | 验收可直接查询 `metrics.db` |

### 3.2 Rust 依赖选型（版本在 WP-00/各 WP 首次编译后锁定于 `Cargo.lock`）

| 领域 | Crate（建议） | 使用位置 | 说明 |
|---|---|---|---|
| 异步运行时 | `tokio` 1.x（rt-multi-thread、macros、net、io-util、time、sync、signal、fs） | 全部后端 | 统一 Tokio；禁止在 async 任务里 `block_on`/长阻塞 |
| HTTP 服务/客户端 | `axum` 0.8 + `hyper` 1.x + `hyper-util` + `http` 1.x + `http-body-util` + `tower`/`tower-http`（仅用需要的模块，如 ServeDir 可不使用） | `httpx-server` 管理 API；`httpx-proxy` 实例入口 | 统一 `http::HeaderMap`/`Bytes` 类型在 crate 间传递 |
| 目标转发客户端 | `hyper` 1.x（`client`、`http1` 特性）+ `hyper-util`（`rt::TokioIo`）+ `http-body-util`；TLS 用 `tokio-rustls`/`rustls`（见下行） | `httpx-tunnel::forward` | 自建 `http::Uri`（`scheme://authority` + 原始 target）保留原始路径；按目标 key 复用有界 HTTP/1.1 keep-alive 空闲连接池（每 key 4 条/总 8 条/空闲 90s，SSE 与异常路径不复用，会话结束清空）；不自动重试、不自动重定向/解压/添加 `Accept-Encoding`；按权威规则手设 `Host`；`targetTlsInsecure` 用自定义危险证书校验器 |
| TLS | `rustls` 0.23（`ring` provider，`tls12`）、`tokio-rustls` 0.26（`ring`、`tls12`）、`rustls-pemfile` 2.x、`rustls-native-certs` 0.8（系统根）、`rcgen`（自签生成，ring 后端）、`webpki-roots` 仅作可选回退 | `httpx-tls`；`httpx-tunnel` 客户端/目标 TLS | 进程启动安装一次 `ring::default_provider()`；最低 TLS1.2、最高 TLS1.3；无 mTLS；目标 HTTPS 默认 native roots |
| 压缩 | 首选 `async-compression` 0.4（zstd、tokio）或 `zstd` 0.13 raw 流；二选一在 WP-05 验证"每帧 flush 立即可读"后锁定 | `httpx-tunnel` | 编码器每帧后必须触发 zstd flush（同步 flush，不结束帧）；解码器流式增量输出，不得等 EOF |
| 配置/序列化 | `serde` 1、`serde_json` 1、`chrono` 0.4（serde）、`uuid` 1（v4/serde）、`ipnet` 2、`thiserror` 2、`bytes` 1 | 全部 | 字段名与 `api-contract.md`/`config.md` 完全一致（camelCase JSON + snake_case Rust + `#[serde(rename_all="camelCase")]`） |
| 并发工具 | `tokio-util`（CancellationToken、sync）、`arc-swap`、`futures-util`、`tokio-stream`（按需） | 全部 | 配置快照 `ArcSwap`；取消树 |
| 数据库 | `rusqlite`（`bundled`，WAL） | `httpx-metrics` | 独立 writer 线程 + 读连接；不跨 `.await` 持锁 |
| 认证/随机 | `argon2` 0.5（Argon2id PHC 校验内嵌哈希）、`rand` 0.8/0.9（CSPRNG：会话/CSRF/令牌） | `httpx-server` auth、`httpx-client` | 32 字节随机数；base64url 无填充需 `base64` crate |
| CLI/日志 | `clap` 4（derive）、`tracing` 0.1、`tracing-subscriber` 0.3（features：`env-filter`、`fmt`、`registry`；`tracing_subscriber::reload` 模块由 `registry` 特性提供，crates.io 无独立 `reload` feature——t15 实测校正） | 两个二进制 | 自定义 JSONL Layer；stdout human 格式 |
| 杂项 | `mime_guess` 2（静态文件 MIME）、`sha2` 0.10（内容摘要可选）、`hex`/`base64` | `httpx-server` | |

> **Provider 统一**：全项目只用 `ring` 作为 rustls 加密提供者（`rustls::crypto::ring::default_provider().install_default()`），并关闭 `rustls`/`tokio-rustls`/`hyper-rustls` 等的 aws-lc-rs 默认特性（不引入 `reqwest`）。原因：本机无 cmake/nasm，aws-lc-sys 构建风险高。目标转发直接使用 hyper 1 + tokio-rustls（ring），不依赖高级 HTTP 客户端；实现细节由 backend-core 在 WP-05 首次 `cargo check` 时锁定 `Cargo.lock` 并记入 README。

### 3.3 已知构建风险与缓解

| 风险 | 缓解 |
|---|---|
| `cargo` 不在 PATH / `CARGO_HOME` 指向错误目录 | `scripts/cargo.ps1` 固定正确环境，所有 verify 命令经它执行；README 首段说明 |
| TLS 传递特性误启用 aws-lc-rs 需要 cmake/nasm | 全部 rustls/tokio-rustls 显式 `default-features=false` + `ring` + `tls12`；不引入 reqwest/hyper-rustls 默认特性；WP-05 首次 `cargo tree | Select-String aws-lc` 必须为空 |
| `rusqlite bundled` 需 C 编译器 | 本机 VS2022 `cl.exe`/`link.exe` 可用；若失败改用系统 sqlite3 动态链接并在 README 记录 |
| zstd 异步 flush 不及时导致 SSE 延迟 | WP-05 必须通过"目标先发事件1后阻塞2s"的时序测试（AC-58.4/AC-75.1）；不达标时改用专用 codec 线程（`zstd::stream::Encoder` + channel）或以更小块逐帧 flush |
| 端口 stop 后立即重绑在 Windows 上失败 | 监听 socket 不使用 `SO_REUSEADDR` 的宽松语义（Windows 默认允许部分复用需谨慎）；stop 必须等待 accept 任务退出并 drop listener 后再返回；测试覆盖立即 start 同端口（AC-41.1） |
| 多 agent 并发改共享文件（`Cargo.lock`、根 `Cargo.toml`、`web/package-lock.json`） | 各 WP 只改自己的 crate/目录；根文件与锁文件由 WP-00 初始化；新依赖只改本 crate `Cargo.toml` 并让 cargo 自动更新锁文件；禁止手改他人路径 |

---

## 4. 代码仓库布局与所有权

```
new/
├─ Cargo.toml                      # workspace（WP-00；仅 WP-00 改 members/公共 profile）
├─ Cargo.lock                      # 自动生成，随依赖变更更新
├─ rust-toolchain.toml?            # 可选（不强制固定 patch；README 记 stable 1.100+）
├─ .gitignore                      # target/、web/.next/、web/out/、data/、*.log、*.db 等
├─ README.md                       # 构建/运行/验收命令/首次登录/部署/排障
├─ docs/                           # requirements.md、architecture.md、protocol.md、api-contract.md、config.md、wbs-wave2.md、test-plan.md、acceptance-report.md
├─ scripts/
│  ├─ cargo.ps1                    # 设置 CARGO_HOME/RUSTUP_HOME/PATH 后转调 cargo（WP-00）
│  ├─ verify.ps1                   # 一键基础校验：cargo fmt --check? / cargo test / web build（WP-00，逐步扩展）
│  └─ smoke.ps1                    # 启服务端+客户端+python 目标的最小冒烟（WP-11/WP-TSE）
├─ crates/
│  ├─ httpx-types/                 # 共享领域类型/配置结构/校验/错误/白名单/IP 归一（backend-control 维护；SE 审定字段）
│  ├─ httpx-tls/                   # 服务端 TLS 材料加载/自签生成、客户端 TLS 配置（backend-core）
│  ├─ httpx-proto/                 # HPX3 v3 线缆编解码（纯同步、无 I/O）（backend-core）
│  ├─ httpx-tunnel/                # 隧道传输：zstd 帧流、mux、流控、心跳、服务端会话、客户端连接与 hyper 目标转发（backend-core）
│  ├─ httpx-proxy/                 # 实例代理入口：HTTPS 服务、白名单、限额、头策略、SSE 桥接、客户端池与并发控制（backend-core）
│  ├─ httpx-client/                # 二进制 httpx-client：CLI、TLS、重连、退出码（backend-core）
│  ├─ httpx-metrics/               # 指标注册表、快照、周期汇总、SQLite 存储/历史、趋势（backend-control）
│  ├─ httpx-server/                # 二进制 httpx-server + lib：CLI/bootstrap/admin TLS、静态托管、REST API、认证会话 CSRF、登录防护+bans watcher、配置存储、实例管理器、日志/审计存储、关闭（backend-control）
│  └─ httpx-testkit/               # 可选：测试辅助（空闲端口、临时目录、测试证书、启动/等待进程）；由 QA/TSE 与 backend-control 共同维护（仅此目录共享）
├─ web/                            # Next.js 管理台（frontend）
│  ├─ package.json / package-lock.json / next.config.ts / tsconfig.json / eslint 配置
│  ├─ src/app/{layout.tsx,globals.css,login/page.tsx,(app)/layout.tsx,(app)/page.tsx,(app)/instances/page.tsx,(app)/config/page.tsx,(app)/metrics/page.tsx,(app)/logs/page.tsx,(app)/audit/page.tsx,(app)/bans/page.tsx}
│  ├─ src/components/…             # AppShell、InstanceForm、TokenPanel、ConfigForm、MetricsSections、LogTable、AuditTable、BansTable、Charts…
│  ├─ src/lib/{api.ts,types.ts,auth.tsx,polling.ts,format.ts}
│  └─ out/                         # 构建产物（不入库；默认 staticDir=./web/out）
├─ tests/                          # QA/TSE 验收自动化（Python stdlib + unittest；不放入 Rust crate）
│  ├─ e2e/auth/  e2e/config/  e2e/instances/  e2e/ui/  e2e/proxy/  e2e/security/  e2e/restart/
│  ├─ perf/        fixtures/（echo、SSE、延迟、gzip、TLS 目标等测试服务）
│  └─ acceptance/  # TSE 汇总/矩阵校验
└─ data/                           # 运行期默认 dataDir（不入库）
```

### 4.1 Crate 依赖方向（禁止反向/环依赖）

```
                    ┌────────────────┐
                    │  httpx-types   │◀──────────────┐
                    └────────────────┘               │
                      ▲      ▲      ▲                │
        ┌─────────────┘      │      └──────────┐     │
┌───────────────┐   ┌────────┴───────┐   ┌──────┴─────┐
│  httpx-tls    │   │  httpx-proto   │   │httpx-metrics│
└───────▲───────┘   └────────▲───────┘   └──────▲─────┘
        │                    │                  │
        │            ┌───────┴───────┐          │
        │            │  httpx-tunnel │──────────┘
        │            └──▲─────────▲──┘
        │               │         │
┌───────┴───────┐  ┌────┴──────┐  │
│ httpx-proxy   │◀─┤httpx-tunnel│  │
└───────▲───────┘  └────▲──────┘  │
        │               │         │
┌───────┴───────────────┴─────────┴───────┐
│              httpx-server (bin+lib)       │◀── httpx-client (bin) 依赖 httpx-tls/httpx-tunnel（+tracing/clap）
└──────────────────────────────────────────┘
```
- `httpx-server` 是唯一同时依赖 `httpx-proxy`、`httpx-tunnel`、`httpx-metrics`、`httpx-tls`、`httpx-types` 的装配层。
- `httpx-proxy` 依赖 `httpx-tunnel`（`TunnelSession` 类型）、`httpx-metrics`（埋点）、`httpx-types`（配置类型）、`httpx-tls`（`TlsAcceptor` 类型，或由 server 注入泛型）；不依赖 `httpx-server`。
- `httpx-tunnel` 依赖 `httpx-proto`、`httpx-tls`、`httpx-metrics`、`httpx-types`、`hyper`（client/http1）、`http-body-util`、`tokio-rustls`/`rustls`（目标 HTTPS）；不依赖 `httpx-proxy`/`httpx-server`。
- `httpx-metrics` 不依赖任何业务 crate；`httpx-types` 不依赖任何内部 crate。
- `httpx-testkit` 可依赖 `httpx-types`/`httpx-tls`；不进入生产二进制。
- 前端（`web/`）与 Rust 仅通过 HTTP API 契约交互，无代码共享。

### 4.2 路径所有权（Wave 2 并行开发约束）

| 路径 | 主责 owner | 允许写入者 | 说明 |
|---|---|---|---|
| `Cargo.toml`（根）、`.gitignore`、`scripts/cargo.ps1`、`scripts/verify.ps1` | backend-control（WP-00） | WP-00 完成后仅 SE/PM 批准的变更；各 owner 不直接改根 members | 新 crate 必须先在 WP-00 注册；新增依赖只改本 crate `Cargo.toml` |
| `crates/httpx-types/**` | backend-control | backend-control；SE 评审字段/校验语义；其他 owner 提变更请求 | 字段/默认值/错误码必须与 `api-contract.md`/`config.md` 一致 |
| `crates/httpx-tls/**`、`httpx-proto/**`、`httpx-tunnel/**`、`httpx-proxy/**`、`httpx-client/**` | backend-core | backend-core | 其他 owner 不直接改；接口缺口通过消息/文档变更 |
| `crates/httpx-metrics/**`、`httpx-server/**` | backend-control | backend-control | 其他 owner 不直接改 |
| `crates/httpx-testkit/**` | TSE 协调；backend-control 初始骨架 | backend-control、TSE、QA（协调修改） | 仅测试辅助代码 |
| `web/**`、`web/package-lock.json` | frontend | frontend | 不修改 Rust 侧 |
| `tests/**`、`docs/test-plan.md`、`docs/acceptance-report.md` | TSE / qa-auth / qa-proxy 各自测试目录 | 各自 owner（`tests/fixtures` 由 TSE 协调） | 不改生产代码；发现缺陷走缺陷任务 |
| `docs/requirements.md`、`docs/architecture.md`、`docs/protocol.md`、`docs/api-contract.md`、`docs/config.md`、`docs/wbs-wave2.md` | SE | SE（语义变更需 PM 确认走 CR） | 其他 owner 发现契约缺口 → 消息 SE，不直接改 |
| `README.md`、`scripts/smoke.ps1` | backend-control（主） | backend-control；SE 审阅 | 其他 owner 可提交 README 片段给 backend-control |
| `origin/**` | 只读 | 无人 | 禁止任何修改 |

> 同一时间只允许一个 owner 写入一个路径；跨 owner 需要改对方文件时，先消息对方（或由 PM 建修复任务），不要抢写。

### 4.3 模块职责一览（crate → module）

| Crate | 模块 | 职责（必须实现） | 关键需求 |
|---|---|---|---|
| `httpx-types` | `config.rs` | `ServerConfig`（15 可写+只读元信息）、`ServerConfigPatch`、`InstanceConfig`、`InstanceCreate`、`InstancePatch`、默认值/范围常量、`validate_*`、`apply_patch`；`HotProxyConfig`/`TunnelRuntimeConfig` 投影 | R-35、R-86…R-98 |
| | `error.rs` | `ApiError { status, code, message, details }`、`ErrorCode` 枚举、构造辅助 | R-85、`api-contract.md` §2 |
| | `net.rs` | `normalize_ip(IpAddr)`（IPv4-mapped→IPv4、IPv6 规范文本）、`parse_whitelist(Vec<String>)`（IP/CIDR/注释/空白，`ipnet`）、`whitelist_allows` | R-20、R-83、R-93 |
| | `target.rs` | `TargetScheme`、`TargetSpec`、`validate_target_host`、authority 格式化（IPv6 方括号） | R-38、R-67、R-84 |
| | `time.rs` | `Utc` RFC3339 序列化辅助（毫秒固定 3 位，`Z`） | R-11 |
| `httpx-tls` | `server.rs` | `ServerTlsMaterial` 加载 PEM/null→自签生成/复用；校验配对；`build_server_acceptor()`（TLS1.2/1.3、ring、无 client auth） | R-04、R-53、R-91 |
| | `client.rs` | `build_client_connector(server_host, tls_ca: Option<&Path>, insecure: bool)`；系统根/自定义 CA；主机名校验；`--insecure` 的危险 verifier | R-53、R-61 |
| `httpx-proto` | `codec.rs` | 帧头编解码、varint 不需要（全部定长大端）、原始类型读写（u8/u16/u32/u64、bytes-string、header block）、长度/边界检查、协议错误 | `protocol.md` §3–§5、R-139 |
| | `messages.rs` | `ClientHello`、`ServerAuthOk`、`ServerReject`、`RequestMsg`、`ResponseFirst`、`SseHead`、`AbortMsg`、`TargetResultMsg`、`WindowUpdate` 结构体与 encode/decode（纯函数、无分配炸弹） | `protocol.md` §5–§7 |
| | `frame.rs` | `FrameType` 枚举（含 pre-auth 0x20–0x22、post-auth 0x01–0x09）、`Frame { typ, flags, stream_id, payload: Bytes }`、`MAX_*` 常量、`flags::END_STREAM` | `protocol.md` |
| | `tests/` | golden vectors、越界/截断/畸形帧、超长字符串、未知类型拒绝 | R-139 |
| `httpx-tls`+`httpx-proto` 见上；`httpx-tunnel` | `server.rs` | `accept_tunnel(stream, cfg, metrics, shutdown) -> Result<TunnelSession, TunnelReject>`：pre-auth 10s 超时、校验 `CLIENT_HELLO`、常量时间比较令牌、发 `SERVER_AUTH_OK`、切 zstd、读循环分发、每流有界队列、写任务、心跳与死连接检测、`TunnelSession::request()` | R-39、R-50、R-54、R-57…R-64、R-104、R-139 |
| | `client.rs` | `run_tunnel(stream, auth_ok, handler, shutdown)`：发 `CLIENT_HELLO`、读 `AUTH_OK/REJECT`、切 zstd、读 REQUEST、调用 `TargetForwarder`、发 RESPONSE/SSE_HEAD/SSE_CHUNK/SSE_END/ABORT/TARGET_RESULT、收发 WINDOW_UPDATE、心跳、流控发送窗口 | R-52…R-65、R-69、R-75…R-82 |
| | `forward.rs` | `TargetForwarder`（hyper 1 HTTP/1.1 client + tokio-rustls）：用 `scheme://authority + raw_target` 构造 `http::Uri`；按目标 key 复用有界 HTTP/1.1 keep-alive 空闲连接池（每 key 4 条/总 8 条/空闲 90s；SSE、Connection: close、响应中途失败/超时/取消不复用）；连接超时/响应头超时；`targetTlsInsecure`；普通响应整包/SSE 流式判定；分块；错误分类→`AbortCode/ErrorKind`；`TargetOutcome` 统计；不自动重定向/解压/加 `Accept-Encoding` | R-66…R-84、R-101、R-103 |
| | `zstd_stream.rs` | 读/写方向 zstd 流包装：每帧写后 flush 且对端立即可读；解码流式增量；错误/EOF 处理 | R-58、R-75、K-07 |
| | `streams.rs` | per-stream 状态机、credit 计数/等待（Notify）、发送分块、接收组帧、取消守卫 | R-57、R-77、R-79 |
| `httpx-proxy` | `runtime.rs` | `ProxyRuntime`：共享热配置 `ArcSwap<HotProxyConfig>`、客户端池（`RwLock<Vec<Arc<TunnelSession>>>`、round-robin 游标）、在途计数/并发上限（`Mutex<usize>`+`Notify` 或信号量重建）、`add_client -> ClientLease`、`close_all_clients`、`wait_idle`、`shutdown(grace)` | R-39…R-45、R-62…R-64、R-79、R-81 |
| | `service.rs` | HTTP 处理管线（§9.2）：白名单→方法→并发→读体（限额）→派发→响应/SSE 桥接→指标/访问日志；错误映射为 JSON/白名单文本/405/413/502/503/504；`Drop` 守卫取消 | R-66…R-85、R-101…R-103 |
| | `headers.rs` | 请求/响应头过滤（hop-by-hop 固定集+`Connection` 逐项+伪头）、Host 规则；SSE `Content-Type` 判定 | R-70、R-71、R-75 |
| | `listener.rs` | `spawn_proxy_listener(listener, acceptor, runtime, cancel)`：TLS 握手超时、hyper 连接服务、连接级取消；优雅 drain | R-41、R-44、R-66 |
| `httpx-client` | `main.rs`、`cli.rs`、`lib.rs` | clap CLI（见 `config.md` §6）；TLS connector；重连循环（退避 1/2/4/8/16/30s、认证成功后重置）；退出码 0/1/2/3/4；日志初始化；令牌不打印 | R-52、R-53、R-60、R-61、R-65 |
| `httpx-metrics` | `registry.rs` | `Metrics` 句柄与埋点方法（§10.1）；原子计数、每实例状态、per-IP/path 表、桶、速率采样、gauge 峰值 | R-99…R-112 |
| | `snapshot.rs` | `Snapshot`/`InstanceSnapshot` 等可序列化结构（与 `api-contract.md` §4.8 一致）、`build_snapshot(filter)`、全局/实例聚合 | R-100、requirements §6.6 |
| | `store.rs` | SQLite 建库/表/索引/视图、writer 线程 + 有界队列（64）、批写、保留期清理、`history()`/`trends()` 只读查询 | R-108、R-109、R-110 |
| | `service.rs` | `MetricsService`：1s 速率采样任务、周期汇总任务（读当前配置：enabled/interval/limits）、最新快照 `RwLock<SnapshotSet>`、通知重配、启动初始零快照、关闭 flush | R-100、R-110、R-112 |
| `httpx-server` | `main.rs`/`cli.rs`/`bootstrap.rs` | 启动顺序 §2.3、CLI/env 优先级、信号与关闭 §2.4 | R-02、R-07、R-08、R-48 |
| | `state.rs` | `AppState { config: Arc<ConfigStore>, instances: Arc<InstanceManager>, sessions, login_guard, logs: Arc<LogStore>, audit: Arc<AuditStore>, metrics: Arc<MetricsService>, tls_paths, started_at, version }` | — |
| | `config_store.rs` | `values`/`effective`/`pendingRestart`/`applyMode`；`patch()`（校验→落盘→应用热项→审计）；`server.json` 读写；`restart-required` 跟踪；启动时默认值/旧文件补全 | R-86…R-98 |
| | `admin/mod.rs`、`admin/router.rs`、`admin/middleware.rs`、`admin/static_files.rs`、`admin/security_headers.rs` | axum Router（公共/受保护/回退）、`AuthSession`/`CsrfVerified` 提取器、401/403 顺序、静态文件 + SPA 回退 + MIME/缓存、安全响应头、JSON 体上限 | R-03、R-05、R-06、R-15…R-19、R-138 |
| | `admin/handlers/{auth,config,instances,metrics,logs,audit,bans,health}.rs` | 各 REST 端点（薄层：解析→调用领域服务→序列化 DTO→错误映射） | `api-contract.md` |
| | `auth/{mod,password,session,login_guard,bans_file}.rs` | Argon2 校验常量 PHC；`SessionStore`；`LoginGuard` 状态机（可注入 `Clock`）；`bans.json` 读写/校验/250ms watcher/外部删除重建；封禁触发失效该 IP 会话 | R-13…R-33、`config.md` §5 |
| | `instances/{manager,entry,lifecycle,token}.rs` | `InstanceManager`：CRUD、`op_lock`、`start/stop`、`update_hot`、`rotate_token`、`auto_resume`、监听绑定/accept 任务持有、`ArcSwap<TunnelRuntimeConfig>`/`ArcSwap<HotProxyConfig>`、`instances.json` 原子持久化 | R-34…R-51、§8 |
| | `audit.rs`（或 `audit/`） | `AuditStore`：append(fsync)→内存索引、query 过滤/分页、保留期清理；事件构造辅助（脱敏） | R-118…R-123 |
| | `logging/{mod,jsonl,query,redact}.rs` | `tracing` 初始化：stdout + JSONL 文件 Layer + reload Handle；`LogStore` 查询/分页/保留期；脱敏辅助 | R-113…R-117 |
| | `util/atomic_file.rs` | 原子写（tmp+rename）、读 JSON、锁文件可选 | R-09 |

---

## 5. 领域模型与共享类型

### 5.1 配置模型（`httpx-types::config`，JSON 字段与 `api-contract.md`/`config.md` 一致）

```rust
// 数值/字符串约束由 config.md §3 固定
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub admin_bind: String,                 // "0.0.0.0"
    pub admin_port: u16,                    // 9443
    pub tls_cert_file: Option<String>,      // None
    pub tls_key_file: Option<String>,       // None
    pub session_ttl_seconds: u32,           // 43200
    pub log_level: LogLevel,                // info
    pub log_retention_days: u16,            // 7
    pub audit_retention_days: u16,          // 90
    pub metrics_enabled: bool,              // true
    pub metrics_interval_seconds: u16,      // 10
    pub metrics_retention_days: u16,        // 7
    pub metrics_max_ips: u32,               // 10000
    pub metrics_max_paths: u32,             // 1000
    pub metrics_store_top_ips: u16,         // 100
    pub metrics_store_top_paths: u16,       // 100
}
// PATCH 用 Option<T> 字段（每个可写字段一个 Option；serde deny_unknown_fields 实现未知字段 422）
pub struct ServerConfigPatch { /* 15 个 Option<...> */ }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstanceConfig {
    pub id: Uuid, pub name: String,
    pub proxy_port: u16, pub tunnel_port: u16,
    pub target_scheme: TargetScheme, pub target_host: String, pub target_port: u16,
    pub ip_whitelist: Vec<String>, pub compression_level: u8, pub tunnel_token: String,
    pub max_request_body_bytes: u64, pub max_concurrent_requests: u32,
    pub heartbeat_interval_seconds: u16,
    pub target_connect_timeout_ms: u32, pub target_response_header_timeout_ms: u32,
    pub target_tls_insecure: bool,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InstanceState { Stopped, Running, Starting, Stopping } // 前两个为稳定态
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InstanceStatus { pub state: InstanceState, pub since: DateTime<Utc>, pub last_error: Option<String>, pub connected_clients: usize }
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceView { #[serde(flatten)] pub config: InstanceConfig, pub desired_state: DesiredState, pub status: InstanceStatus }
```
- 投影类型（热更新用）：`HotProxyConfig { instance_id, ip_whitelist: ParsedWhitelist, max_request_body_bytes, max_concurrent_requests, accepting: bool }`；`TunnelRuntimeConfig { instance_id, tunnel_token, target: TargetSpec, compression_level, max_request_body_bytes, heartbeat_interval_seconds, target_connect_timeout_ms, target_response_header_timeout_ms, target_tls_insecure }`（由 `httpx-types` 提供或 `httpx-tunnel` 定义，字段一致即可）。
- `validate_create(req)`、`validate_patch(current, patch)`、`validate_server_patch(current, patch, instance_ports)` 为纯函数并返回 `Result<_, ApiError>`（422/409 及 `details[].field`）；`apply_patch` 原子合并；不修改输入。

### 5.2 错误模型

- 管理 API：`ApiError { status: http::StatusCode, code: &'static str, message: String, details: Vec<FieldError> }`；`IntoResponse` 输出 `{"error":{"code","message","details"?}}`；登录 401/429 由 handler 追加 `failedCount/remainingAttempts/ban` 顶层字段。`code` 取值见 `api-contract.md` §2。
- 代理数据面：`ProxyError { status, code, message }`（白名单 403 特例：`text/plain` `Forbidden: IP not allowed`）；`code` 见 `api-contract.md` §5.2。
- 隧道内部：`TunnelRequestError::{ ClientGone, TargetUnreachable, TargetConnectTimeout, TargetResponseTimeout, TargetTls, TargetProtocol, TargetFailedAfterHeaders, Cancelled, Internal }`，由 `httpx-tunnel` 映射为下游状态（502/504/流终止）和指标分类。
- 库层错误 `thiserror` 枚举，crate 边界转换为上述三种对外错误；`500` 只输出通用消息，详情进日志。

### 5.3 并发、取消与背压约定

1. **异步运行时**：`#[tokio::main(flavor="multi_thread")]`；每实例 accept 循环、连接、流均为独立 task；关键 task 记录 `JoinHandle` 并在 stop/关闭时 await（带超时）。
2. **取消树**：`process_cancel: CancellationToken` → 每实例 `instance_cancel.child_token()` → 代理监听循环、隧道监听循环、单连接/单请求子 token。下游断开/请求取消用 `Drop` 守卫触发对端 `ABORT`；超时用 `tokio::time::timeout`；禁止 detached task 永久存活（除进程级守护任务，其持有取消 token）。
3. **配置共享**：运行实例内用 `Arc<ArcSwap<HotProxyConfig>>` 与 `Arc<ArcSwap<TunnelRuntimeConfig>>` 做无锁读；写路径由实例 `op_lock` 串行化并保证 ArcSwap 更新与磁盘持久化顺序一致。
4. **有界通道**：所有跨 task 队列有界：隧道写出通道（建议 256 帧，`mpsc::channel`）、每流接收队列（按信用窗口上限，建议 16–32 块）、指标落库队列（64，满则丢弃并 `dropped+1`）、日志写入（非阻塞有界，满则丢弃并计数/告警）、审计/配置无队列同步写。
5. **锁纪律**：不在 `.await` 期间持有 `std::sync::Mutex`；SQLite 只在专用线程/`spawn_blocking` 使用；内存状态锁粒度小、临界区内不做 I/O（配置落盘在锁内用同步 fs 调用但文件小；也可在锁内 `tokio::task::block_in_place`/专用线程，禁止阻塞 runtime 超时）；Argon2 校验耗时数十毫秒，放在 `spawn_blocking`，登录状态机用 `tokio::sync::Mutex` 串行化（单管理员可接受）。
6. **背压**：客户端→服务端流方向用协议信用窗口（`protocol.md` §8）；服务端向客户端发送 REQUEST 受 `maxRequestBodyBytes` 与并发上限约束；慢 SSE 消费者只耗尽自己流的信用，不阻塞隧道读循环；写出通道满时仅对应流发送任务等待（await），不阻塞读循环。
7. **时钟注入**：`LoginGuard` 依赖 `trait Clock: Send + Sync { fn now(&self) -> DateTime<Utc>; }`（生产 `SystemClock`，单测 `ManualClock`），R-142。

### 5.4 跨 crate 内部接口（实现按此命名，可加参数/字段但不得改变语义；偏离需通知上下游 owner）

```rust
// ── httpx-tls ───────────────────────────────────────────────────────────────
pub struct ServerTlsMaterial { pub acceptor: tokio_rustls::TlsAcceptor, pub cert_path: PathBuf, pub key_path: PathBuf, pub generated_self_signed: bool }
pub fn load_or_generate_server_tls(cert: Option<&str>, key: Option<&str>, data_dir: &Path) -> Result<ServerTlsMaterial, TlsError>;
pub fn validate_server_tls_pair(cert: &str, key: &str, data_dir: &Path) -> Result<(), TlsError>;
pub fn build_client_tls_connector(server_host: &str, tls_ca: Option<&Path>, insecure: bool) -> Result<tokio_rustls::TlsConnector, TlsError>;

// ── httpx-tunnel（backend-core 提供给 backend-control 的服务端 API）──────────
pub struct TunnelAcceptConfig { pub settings: Arc<arc_swap::ArcSwap<TunnelRuntimeConfig>>, pub metrics: Arc<httpx_metrics::Metrics>, /* instance scope id carried in settings */ }
pub async fn accept_tunnel<S>(stream: S, cfg: TunnelAcceptConfig, cancel: CancellationToken) -> Result<TunnelSession, TunnelReject>
where S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static;

#[derive(Clone)]
pub struct TunnelSession { /* Arc<Inner> */ }
impl TunnelSession {
    pub fn client_id(&self) -> Option<String>;
    pub fn remote_ip(&self) -> std::net::IpAddr;   // 来自 TLS 对端地址（由 accept_tunnel 参数/stream 提供；见下）
    pub fn is_closed(&self) -> bool;
    pub fn closed(&self) -> tokio::sync::watch::Receiver<bool>;
    pub fn close(&self);                            // 主动关闭连接（token 轮换/stop）
    pub async fn request(&self, req: OutboundRequest) -> Result<TunnelResponse, TunnelRequestError>;
}
pub struct OutboundRequest { pub method: http::Method, pub raw_target: String, pub headers: http::HeaderMap, pub body: bytes::Bytes }
pub enum TunnelResponse {
    Buffered { status: http::StatusCode, headers: http::HeaderMap, body: bytes::Bytes },
    Streaming { status: http::StatusCode, headers: http::HeaderMap, chunks: TunnelChunkStream }, // SSE
}
// TunnelChunkStream: impl Stream<Item = Result<Bytes, TunnelStreamError>> + Send + Unpin + 'static；Drop 时取消上游

// ── httpx-proxy（backend-core 提供，由 backend-control 的实例管理器驱动）────────
pub struct InstanceListeners { pub proxy: std::net::TcpListener, pub tunnel: std::net::TcpListener } // 已 bind + set_nonblocking；每端口一个 listener（实例监听按 §8.3 的 2026-12-21 PM 裁决绑定为单个 IPv6 双栈 socket；接口保持不变）
pub struct InstanceServerHandles { pub runtime: Arc<ProxyRuntime>, pub join: tokio::task::JoinHandle<()> }
pub fn spawn_instance_servers(
    instance_id: uuid::Uuid,
    config: InstanceConfig,
    listeners: InstanceListeners,
    acceptor: tokio_rustls::TlsAcceptor,
    metrics: Arc<httpx_metrics::Metrics>,
    cancel: CancellationToken,
) -> Result<InstanceServerHandles, std::io::Error>;
impl ProxyRuntime {
    pub fn update_hot(&self, cfg: &InstanceConfig, accepting: bool); // 白名单/限额/压缩等快照更新；accepting=false 时新请求被拒（用于 stop）
    pub fn connected_clients(&self) -> usize;
    pub fn inflight(&self) -> usize;
    pub async fn wait_idle(&self, timeout: Duration) -> bool;
    pub fn close_all_clients(&self);       // token 轮换/stop：关闭所有在线隧道
    pub fn request_stop(&self);            // 置 accepting=false + 停止 accept 循环（cancel 由调用方触发/内部子 token）
    pub async fn finish_stop(self: Arc<Self>, grace: Duration); // 停 accept → wait_idle(grace) → close_all_clients → 强制 drop 连接 → 返回
}
```
- `httpx-proxy` 内部完成：绑定端口的 accept 循环（TLS + hyper）、隧道 accept 循环（TLS → `accept_tunnel` → 成功则 `runtime.add_client(session)`，失败记日志/指标 `tunnel.client`）；`TunnelAcceptConfig` 从 `ArcSwap<TunnelRuntimeConfig>` 按新连接读取当前值。`spawn_instance_servers` 返回后，实例管理器只需持有 handles、调用 `update_hot/request_stop/finish_stop/close_all_clients`、查询计数；**不需要**自行管理 accept 任务或会话注册表。
- `accept_tunnel` 内部从 `TunnelAcceptConfig` 取当前 token/target/参数；客户端 IP 由代理/隧道监听层在 TLS 握手前从 TCP peer 记录并传入（`TunnelAcceptConfig` 可带 `remote_addr: SocketAddr` 字段或通过 stream 包装；实现时固定一种并写入 protocol.md 无需变更）。为简化签名，`accept_tunnel` 增加 `peer: SocketAddr` 参数在 WP-05 定型（允许的签名细化）。
- `InstanceServerHandles.runtime` 与 `httpx-server` 共享；`InstanceConfig` 的投影由 `ProxyRuntime::update_hot` 取所需字段。

```rust
// ── httpx-metrics（backend-control 提供，backend-core 埋点调用）──────────────
#[derive(Clone)] pub struct Metrics { /* Arc<Inner> */ }
impl Metrics {
    pub fn disabled() -> Self;
    pub fn is_enabled(&self) -> bool;
    pub fn request_admitted(&self, instance: Uuid, meta: &RequestMeta);   // http.requests+1、方法、请求体字节、在途、per-IP/path、size.request
    pub fn request_blocked(&self, instance: Uuid, ip: IpAddr);            // http.blocked、per-IP blocked
    pub fn request_completed(&self, instance: Uuid, status: u16, response_bytes: u64, elapsed: Duration);
    pub fn request_failed(&self, instance: Uuid, status: Option<u16>, category: &str, elapsed: Duration);
    pub fn sse_started(&self, instance: Uuid, status: u16);
    pub fn sse_event(&self, instance: Uuid, bytes: u64);                  // 服务端写出 SSE_CHUNK 时
    pub fn sse_completed(&self, instance: Uuid, elapsed: Duration);
    pub fn sse_aborted(&self, instance: Uuid, elapsed: Duration);
    pub fn tunnel_opened(&self, instance: Uuid); pub fn tunnel_closed(&self, instance: Uuid);
    pub fn tunnel_frame_out(&self, instance: Uuid, typ: FrameKind, payload_len: u64);
    pub fn tunnel_frame_in(&self, instance: Uuid, typ: FrameKind, payload_len: u64);
    pub fn tunnel_wire_out(&self, instance: Uuid, bytes: u64); pub fn tunnel_wire_in(&self, instance: Uuid, bytes: u64);
    pub fn target_dispatched(&self, instance: Uuid, request_bytes: u64); // target.requests/target.requestBytes（发出 REQUEST 时）
    pub fn target_outcome(&self, instance: Uuid, outcome: &TargetOutcome); // TARGET_RESULT：target.responseBytes/sse*/failures/status/latency
    pub fn error(&self, instance: Option<Uuid>, category: &str);
    pub fn instance_state(&self, instance: Uuid, state: InstanceState, connected_clients: usize, name: &str); // 供快照 instances[] 使用
}
```
> 方法名/参数为 WP-04 与 WP-05/06 的握手基线；WP-04 可先落 `Metrics` 骨架（签名 + 计数空实现/完整实现），backend-core 才能并行接入。埋点方法的**语义口径**以 requirements R-101…R-106 与 `api-contract.md` §4.8 为准；`RequestMeta { ip, path, method, request_bytes }`。

```rust
// ── httpx-server 内部服务边界（backend-control 自用，方便分工/单测）──────────
ConfigStore::get_view() -> ConfigView; ConfigStore::patch(patch_json, actor_ip) -> Result<ConfigView, ApiError>;
InstanceManager::list/get/create/patch/delete/start/stop/rotate_token(&self, ...) -> Result<InstanceView, ApiError>;
LoginGuard::login(&self, ip: IpAddr, username: &str, password: &str) -> LoginOutcome; // + audit 由 handler/服务协调
```
（`ConfigStore`/`InstanceManager` 的锁与持久化顺序见 §7.3、§8.4；handler 层只做 HTTP 映射。）

### 5.5 规范 JSON 与命名

- Rust 结构体 `#[serde(rename_all = "camelCase")]`；枚举按契约小写（`logLevel`、`targetScheme`、`state`、`result`、`applyMode`）。`DateTime<Utc>` 自定义序列化为 RFC3339 UTC 毫秒 3 位 `...Z`（`chrono::SecondsFormat::Millis`）。
- 所有 API 响应经 `api-contract.md` 的 DTO 构造，不直接 `Serialize` 内部结构体，避免泄露字段/顺序不稳定（`serde_json::Map` 保序或 BTree 可选）。
- 所有 `tracing` 事件 `target` 使用固定模块名：`auth`、`config`、`instance`、`tunnel`、`proxy`、`client`、`metrics`、`storage`、`admin`、`audit`、`startup`；字段名 `instance_id`、`client_id`、`request_id`、`status`、`duration_ms`、`bytes` 等。

---

## 6. 管理面架构（`httpx-server`）

### 6.1 监听、路由分层与中间件顺序

- **监听**：`adminBind:adminPort` 上 rustls `TlsAcceptor` + hyper/axum HTTP 服务。`adminBind` 为通配 `0.0.0.0`/`::` 时绑定**双栈**（管理入口自有规则，**不适用 §8.3 实例监听在 2026-12-21 受控变更后的单 IPv6 双栈 socket 方案**：IPv4 `0.0.0.0:port` + IPv6 `[::]:port`（`IPV6_V6ONLY=true`）各一个 listener，共享同一 `TlsAcceptor` 与 Router；任一成功即可服务对应地址族，IPv6 不可用时降级为仅 IPv4 并告警）。显式 IPv4/IPv6 字面量则单栈绑定。这样 `127.0.0.1` 与 `::1` 在默认 `0.0.0.0` 下都可访问管理入口（R-20 区分 IP 的验收需要）。
- **Router 分层**（axum `Router<AppState>`）：
  1. `public`：`POST /api/auth/login`、`GET /api/auth/session`、`GET /api/health`。
  2. `protected`（套 `auth_middleware`）：`/api/auth/logout`、`/api/instances*`、`/api/config`、`/api/metrics/*`、`/api/logs`、`/api/audit`、`/api/bans`；外加 `fallback(api_not_found)`（已认证→404 JSON，未认证→401）。对变更方法（POST/PUT/PATCH/DELETE，登录除外）在进入 handler 前由 `csrf_layer`（或 `CsrfVerified` 提取器）校验 `X-CSRF-Token`；**顺序：先认证（401）后 CSRF（403）**。
  3. `static`：其余所有路径 `fallback(static_handler)`，支持 `GET`/`HEAD`；仅静态、不需会话。
- **中间件/层顺序（外→内）**：`security_headers` → `trace/access log`（可选）→ 路由。安全响应头对管理入口全部响应生效（含 API 错误、静态、404）：`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`。
- **请求体上限**：管理 JSON 请求体 ≤1 MiB（超出 → 413 JSON `PAYLOAD_TOO_LARGE` 或 400；`api-contract.md` 固定为 413）；静态响应无上限。
- **不实现 CORS**：不返回 `Access-Control-Allow-*`；同源策略即边界。
- **管理 SSE/WebSocket**：v1 不提供（K-08）；前端轮询 REST。

### 6.2 静态托管与 SPA 回退（`admin/static_files.rs`）

1. 取 `static_dir`（CLI `--static-dir` 或默认 `<cwd>/web/out`，规范化为绝对路径存于 `AppState`）。
2. 仅处理 `GET`/`HEAD` 且路径不以 `/api/` 开头（`/api` 归 API Router）。路径做 percent-decode 后拒绝包含 `..` 段/NUL 的路径（400/404）；解码后以 `/` 分隔，查 `staticDir` 下对应文件（用 canonicalize 或逐段校验确保不越界）。
3. 命中普通文件：按 `mime_guess` 设置 `Content-Type`（`.js` 统一为 `text/javascript; charset=utf-8`、`.css` 为 `text/css; charset=utf-8`、`.html/.htm` 为 `text/html; charset=utf-8`、`.json` `application/json`、`.svg` `image/svg+xml`、`.ico` `image/x-icon`、`.png/.jpg/.woff2` 对应类型；缺失扩展名 `application/octet-stream`）；`/assets` 或带内容哈希的 `/_next/static/*` 设 `Cache-Control: public, max-age=31536000, immutable`；`index.html` 与 SPA 回退响应 `Cache-Control: no-cache`；支持 `ETag`/`Last-Modified`（可简化，非必需）。
4. 目录路径尝试其下 `index.html`；未命中任何文件 → 若 `staticDir/index.html` 存在，返回其内容（200 `text/html`，SPA 回退，支持前端深链刷新）；若 `index.html` 不存在 → 404 纯文本（例如"管理台静态资源未构建：请将 Next.js 导出产物放到 staticDir"），**不崩溃**，API 仍可用（AC-05.4）。
   - **Next RSC 点分路径约定（Next 16.5.3 静态导出实测；FE-1/t31 发现，2026-12-21 t38/t42 落档）**：客户端 `<Link>` 导航可能请求 `/__next.<seg>.<rest>.txt` 形式（如 `/__next.!KGFwcCk.__PAGE__.txt`、`/instances/__next.!KGFwcCk.instances.__PAGE__.txt`），而实际文件在嵌套目录 `web/out/__next.<seg>/...`（`<seg>` 为构建相关目录名，**不得写死**）。静态处理器必须**真实文件优先**；对路径匹配 `/(.*/)?__next.<seg>.<rest>.txt` 的请求按嵌套映射查找 `staticDir/__next.<seg>/<...>` 对应文件（保持其余路径段）；映射后缺失的 `*__next.*` 请求返回 **404 不回落 SPA/index**；其他非文件路径才按 `path.html`→`index.html` 回退（或既有目录 `index.html` 规则），不得把 RSC `.txt` 当 SPA 路由返回 HTML。WP-11 实现与测试须覆盖真实文件命中、缺失 RSC 404（不返回 index）、普通路由回退、目录名变更不写死；t31/FE-1 与 WP-11 评审核对。
5. 文件读取/IO 错误 → 500 纯文本；不暴露绝对路径细节在响应中（日志记录）。

### 6.3 会话与 CSRF（`auth/session.rs`）

- `SessionStore { sessions: tokio::sync::Mutex<HashMap<String, Session>> }`；`Session { id: String, csrf_token: String, username: &'static str("admin"), source_ip: IpAddr, created_at: DateTime<Utc>, expires_at: DateTime<Utc> }`。
- 生成：`session_id = hex(random 32 bytes)`（64 字符）；`csrf_token = hex(random 32 bytes)`（64 字符）；`rand::rngs::OsRng`/`rand::rng()` CSPRNG。每次登录新 ID，不复用旧会话。
- `auth_middleware`：解析 `Cookie` 头中 `httpx_admin_session`；空/未知/已过期（`now >= expires_at`，过期项顺手移除）→ `401 UNAUTHENTICATED` JSON；否则把 `Session` 克隆注入 request extensions 供 handler 提取。`GET /api/auth/session` 自行执行同样校验（不经过 protected 中间件）：有效→200 会话体；无效→401。
- `csrf_layer`：仅对 protected 路由中的非安全方法（POST/PUT/PATCH/DELETE）要求 `X-CSRF-Token == session.csrf_token`（常量时间比较）；不匹配/缺失 → `403 CSRF_INVALID`，不调用 handler。`POST /api/auth/login` 不走该层。
- 登录：先 `verify_password` + `LoginGuard`（§6.4）→ 成功且审计写入成功 → 新建会话 → `Set-Cookie: httpx_admin_session=<id>; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=<sessionTtlSeconds>`；返回 200。`Max-Age` 为创建时生效的 `sessionTtlSeconds`。并发会话允许（同账号多登录）。
- 登出：移除当前会话；`Set-Cookie` 置空 `Max-Age=0`；返回 204（无体）。
- 封禁触发：`LoginGuard` 返回 `triggered_ban_ip`；handler 调用 `sessions.remove_by_ip(ip)`（`retain(|_, s| s.source_ip != ip)`）。该 IP 的所有现存会话立即失效（R-33）。
- 过期清理：每次鉴权/登录时惰性清理过期会话（无需后台任务；可选周期清理）。
- 服务重启：内存会话表为空（R-17）。

### 6.4 登录流程与 `LoginGuard`（`auth/login_guard.rs`、`auth/bans_file.rs`）

**常量**：`ADMIN_USERNAME = "admin"`；`ADMIN_PASSWORD_PHC` 为 `Liang12123` 的 Argon2id PHC 字符串（由后端在实现时用 `argon2` 生成一次，固定随机 salt，写入源码常量并加注释；源码/仓库**不得**出现默认口令明文用于生产代码——测试可引用需求文档）。密码校验一律对 PHC 执行 `Argon2::default().verify_password(...)`（用户名错误也执行验证，避免时序泄露），再比较用户名（常量时间）。

**状态**（受 `tokio::sync::Mutex<GuardState>` 保护；`LoginGuard` 持有 `clock: Arc<dyn Clock>`、`path: PathBuf`、`audit`/`log` 由调用方处理或通过回调）：

```rust
struct GuardState {
    records: BTreeMap<IpAddr, BanRecord>, // 内存权威状态（最近一次有效文件内容或自身写入结果）
    last_seen_bytes: Option<Vec<u8>>,     // 最近一次观察到的文件原始字节（含非法内容，用于失败只报一次）
    last_applied_bytes_hash: [u8; 32],    // 最近一次成功应用/自身写入内容的 sha256
    last_loaded_at: DateTime<Utc>,
}
pub struct BanRecord { pub ip: IpAddr, pub failed_count: u32, pub permanent: bool, pub banned_until: Option<DateTime<Utc>>, pub updated_at: DateTime<Utc> }
```
- `is_locked(record, now) = record.permanent || record.banned_until.is_some_and(|t| now < t)`。
- **`attempt(ip, username, password) -> LoginAttempt`**（单次持锁，串行化；Argon2 校验用 `spawn_blocking`，锁在 await 期间保持，单管理员场景可接受）：
  1. 若 `records[ip]` 存在且 `is_locked(record, now)` → 返回 `Blocked { ban }`（不改任何计数/到期；不校验口令）。
  2. `verify = spawn_blocking(argon2_verify(PHC, password))`；`ok = username == "admin" && verify`。
  3. `ok`：若存在 `records[ip]` 则移除；`persist()`（写文件 + 更新 `last_seen_bytes/last_applied_bytes_hash/last_loaded_at`）；返回 `Success`。
  4. 失败：`n = existing.failed_count + 1`（无记录从 1 起）；记录 `failed_count=n, updated_at=now`；`triggered=false`；
     - `n >= 15`：`permanent=true, banned_until=None`，`triggered=true, stage="permanent"`；
     - 否则 `n == 10`：`permanent=false, banned_until = Some(now + 600s)`，`triggered=true, stage="10m"`；
     - 否则 `n == 5`：`permanent=false, banned_until = Some(now + 60s)`，`triggered=true, stage="1m"`；
     - 否则：`permanent=false, banned_until = None`（清除已过期的旧时刻），`triggered=false`。
     `persist()`；返回 `Failed { failed_count: n, remaining: next_threshold(n) - n, triggered, stage, locked_until, permanent }`，其中 `next_threshold(n) = if n<5 {5} else if n<10 {10} else {15}`。
  5. 由调用方（`handlers/auth.rs`）：`Success` → 审计 `auth.login.success`（失败则 500 不建会话）→ 建会话 → 200；`Failed` → 审计 `auth.login.failure`（detail 含 failedCount/triggeredBan/banStage/lockedUntil）→ 若 `triggered` 先 `sessions.remove_by_ip(ip)` → 429（triggered）或 401；`Blocked` → 审计 `auth.login.blocked`（detail failedCount/permanent/lockedUntil）→ 429。**返回 429/401 前 bans 文件已由 `persist()` 原子落盘。**
- **`persist()`**：序列化规范 JSON（§6.5 排序、pretty、末尾换行）→ `atomic_write(path, bytes)`（同目录临时文件 `bans.json.tmp.<pid>.<seq>` → `write_all` → `sync_all` → drop → `rename` 覆盖；失败重试少量次数；失败则返回 Err，handler 返回 500 且不宣称成功）→ 更新 `last_seen_bytes = Some(bytes)`、`last_applied_bytes_hash = sha256(bytes)`、`last_loaded_at = now`。`persist` 失败时内存状态如何处理：先构造新状态副本→写盘成功→提交内存（或先内存后写盘失败回滚），保证不出现"内存已计数但文件未写且响应成功"。实现须遵循：**先成功写盘，再对外可见/响应**。
- **文件解析校验**（`parse_bans(bytes)`）：UTF-8 JSON object；`version` 必须为 1（缺失按 1？要求固定：缺失/非 1 → 非法）；`updatedAt` 可缺省/忽略；`records` 必须为数组；每条：`ip` 可解析为 `IpAddr` 且规范文本唯一（重复即非法）；`failedCount` 整数 ≥1 且 ≤1_000_000；`permanent` bool；`bannedUntil` 为 `null` 或可解析 RFC3339 带时区（规范化为 UTC）；`updatedAt` 可缺省或合法时间；未知字段忽略。违规任一条 → 整份非法。规范化：`failedCount>=15` → `permanent=true, banned_until=None`；`permanent=true` → `banned_until` 强制 None；`failedCount` 5–9/10–14 且非永久且 `banned_until` 有效保留为临时锁定；`banned_until` 为过去时间视为已到期（`is_locked=false`），保留 `failed_count` 档位。`ip` 统一为 `IpAddr` 规范显示文本（IPv4-mapped→IPv4）。
- **watcher**：`start_bans_watcher(guard: Arc<LoginGuard>, audit, log, cancel)`：循环 `tokio::select!{ sleep(250ms), cancel.cancelled() }`；每轮在 guard 锁内执行 `reload_once()`：
  - `fs::read(path)`：`NotFound` → 若内存 `records` 非空或 last_seen 非空：`records.clear()`；`persist()` 写空文件（若写失败仅告警，下轮重试）；审计 `bans.reload` success detail `{deleted:true, recordCount:0}`；日志 info。若已为空文件且 last_seen 为 Some → 无变化跳过。
  - 其他读错误 → 日志 warn（每次变化才记，避免刷屏），保持现状。
  - 读到 `bytes`：若 `Some(bytes)==last_seen_bytes` → 无变化返回。否则 `last_seen_bytes=Some(bytes.clone())`（先记录已见，失败不重复刷审计）；`parse_bans(&bytes)`：
    - `Ok(records)` → 若 `sha256(bytes) != last_applied_bytes_hash`：替换 `state.records = records`，`last_applied_bytes_hash=hash`，`last_loaded_at=now`；日志 info；审计 `bans.reload` success（actor=system, sourceIp="system", target="bans", detail={recordCount, changed:true}）。自身写入时 `last_seen_bytes` 已等于写入内容，故不会进入此分支。
    - `Err(reason)` → 保持 `records` 不变；不写文件；日志 warn；审计 `bans.reload` failure detail `{reason}`。
- **启动加载**：文件不存在 → `atomic_write` 写空 `{"version":1,"updatedAt":now,"records":[]}`，`last_seen_bytes=Some(空文件字节)`；非法 → `records` 空、`last_seen_bytes=Some(坏字节)`、保留坏文件、日志 warn（watcher 修复后加载）；合法 → 应用。`lastLoadedAt` = 最近成功加载/写入时刻。
- **规范输出**：`{"version":1,"updatedAt":"<now>","records":[{ip, failedCount, permanent, bannedUntil, updatedAt}...按 ip 升序]}`，pretty 2 空格 + `\n`。
- **`GET /api/bans`** 从 guard 快照生成：`active` 按当前 clock 计算；`stage` 见契约；排序 `failedCount desc, ip asc`。

### 6.5 审计写入顺序（`audit.rs`）

- `AuditStore::append(draft) -> Result<AuditEvent>`：持 `tokio::sync::Mutex<Inner>`：`id=next_id`、`ts=now`、组装（脱敏后）→ 序列化单行 JSON → 打开追加写文件（常驻 `File`）→ `write_all` + `flush` + `sync_data` → 成功后才 push 内存 `Vec<AuditEvent>` 并 `next_id+=1`；失败返回 Err（不推进 id、不 push）。
- 请求处理中，任何"必须审计"的操作必须在构造成功响应前调用 `append` 并 `?`；`Err` → `500 INTERNAL_ERROR`（不回滚已执行的业务变更，但绝不返回 2xx；日志记录审计失败）。登录成功：先 append 审计成功，再创建会话/返回 200（append 失败不签发会话）。封禁尝试：`Guard` 已写入计数文件；审计失败则返回 500（不返回 429/401 的成功语义；计数/封禁仍已生效并记录错误日志）——测试不模拟磁盘故障，但实现必须遵循顺序。
- 查询（`GET /api/audit`）：内存 `Vec` 过滤+排序 `(ts,id) desc`；游标为最后一条 `id` 的 base64url（不透明）；无匹配 `items:[]`。保留期清理任务（启动时 + 每小时）：从内存与文件移除 `ts < now - auditRetentionDays` 事件并原子重写文件；写失败保留旧文件并告警、下轮重试。
- 结构化 detail 的脱敏在构造 draft 时完成（不写口令/完整令牌/私钥/会话/Cookie；`tunnelToken` 只写 `"changed":true`；`tlsKeyFile` 只写路径字符串）。

### 6.6 管理 API handler 约定

- 每个 handler：解析路径/查询/JSON（类型错误→422/400）→ 调用 `ConfigStore`/`InstanceManager`/`LoginGuard`/`MetricsService`/`LogStore`/`AuditStore` → 构造 DTO → 响应；错误统一 `ApiError::into_response`。查询参数非法（limit 越界、时间格式错、未知枚举）→ 422 `VALIDATION_FAILED`（`details[].field` 为参数名）；不存在的资源 → 404。
- 所有成功变更类 handler 在返回前写对应审计（R-120）；认证类由 auth handler 写（§6.4/§6.5）。
- `GET /api/health` 固定返回 `{"status":"ok","version":"<crate version>"}`，无认证、无敏感信息；`version` 来自 `env!("CARGO_PKG_VERSION")`。

---

## 7. 配置存储与热生效（`httpx-server::config_store`）

> 字段、默认值、范围、文件格式详见 [`config.md`](./config.md)；本节固定**存储模型、写入顺序、生效与校验分层**。

### 7.1 `ConfigStore` 状态

```rust
pub struct ConfigStore {
    inner: tokio::sync::Mutex<ConfigState>,
    data_dir: PathBuf,
    hooks: Hooks, // tracing reload handle、MetricsService 配置通知、实例端口查询句柄（Arc<InstanceManager> 或回调）
}
struct ConfigState { values: ServerConfig, effective: EffectiveConfig, pending_restart: Vec<&'static str> }
pub struct EffectiveConfig { // 15 字段当前运行时生效值 + 只读 4 项
    pub admin_bind: String, pub admin_port: u16, pub tls_cert_file: Option<String>, pub tls_key_file: Option<String>,
    /* 其余 11 个热字段 = values */ pub runtime: RuntimeMeta, // data_dir(abs), static_dir(abs), metrics_db_path(abs), version, started_at
}
```
- 启动时：`values = 读取 server.json（缺失→默认；缺失字段补默认；未知字段忽略并 warn）`；`effective.admin_bind/admin_port = CLI override 或 values`；`effective.tls_* = 启动实际加载的 files（null=自签）`；热字段=values；`runtime` 元信息取实际值；`pending_restart = [adminBind, adminPort, tlsCertFile, tlsKeyFile] 中 values[f] != effective[f] 的项`（通常仅 CLI 覆盖 adminBind/adminPort 时非空）。
- 读：`get_view()` 克隆返回（字段顺序固定见 `api-contract.md`）；`values()`/`effective()` 快速访问器（`ArcSwap<ConfigSnapshot>` 可加，或直接锁读——低 QPS 可接受）。

### 7.2 `PATCH /api/config` 流程（单次持 `inner` 锁，原子）

1. handler 已把 JSON 解析为 `serde_json::Value`；非对象 → 400/422（按 `api-contract.md`：非对象 400 `BAD_REQUEST`）。
2. **未知键检查**：键不在 15 个可写字段集合（含只读字段名/其他）→ 收集 `details`，最终 422 `VALIDATION_FAILED`（不应用任何字段）。
3. **逐字段严格校验**（`httpx-types::validate_server_patch`）：整数必须 JSON integer（拒绝浮点/字符串/布尔/null）；范围按 `config.md` 表；`logLevel` 小写枚举；`adminBind` 为 `IpAddr` 或 `"0.0.0.0"`/`"::"`；`tlsCertFile/tlsKeyFile`：`null` 或非空 ≤1024 字符字符串；若二者最终一个 null 一个非 null → 422 `tlsKeyFile`/`tlsCertFile` 字段错误；若二者均非 null → `validate_server_tls_pair(cert,key,dataDir)` 失败 → 422 对应字段（`details[].field` = tlsCertFile/tlsKeyFile，message 原因）。收集全部错误，若任何 → 422。
4. **端口冲突**：若 patch 含 `adminPort` 且新值 != 当前 values.adminPort → 与 `InstanceManager` 当前全部实例（任意状态）的 `proxyPort/tunnelPort` 比较；冲突 → 409 `PORT_CONFLICT`（details field=adminPort）。注：若 `adminPort` 未在 patch 中不检查（避免与只读 effective 冲突）。
5. 若没有任何字段实际变化 → 仍视为成功（200，无落盘/无审计或写一条空变更？固定：无变化也返回 200，不写审计/不落盘）。
6. 构造 `new_values`；`write_server_json(dataDir/server.json, &new_values)` 原子落盘（失败 → 500，内存不变）。
7. 提交内存：`values = new_values`；热字段 `effective = new_values`；restart 字段 `effective` 不变；重算 `pending_restart`。
8. 应用热钩子（同步、不可失败或失败仅告警并保持配置值；各项≤2s 生效）：
   - `sessionTtlSeconds`：仅影响后续登录创建会话（读 `ConfigStore` 当前值）。
   - `logLevel`：`tracing_subscriber::reload::Handle::reload(LevelFilter)`（当前所有日志层生效；若文件层需保留全部级别历史，可由实现选择文件层固定接收 ≥配置级别，但 API `level` 过滤语义不变）。
   - `logRetentionDays`/`auditRetentionDays`/`metricsRetentionDays`：由各自清理任务每轮读取新值（无需即时动作）。
   - `metricsEnabled`/`metricsIntervalSeconds`/`metricsMaxIps`/`metricsMaxPaths`/`metricsStoreTopIps`/`metricsStoreTopPaths`：调用 `MetricsService::notify_config_changed()`（内部读新 values 并重建调度参数；见 §10.2）。
9. 写审计 `config.update`（detail：`changedFields` 数组 + 非敏感字段新值；`tlsKeyFile` 仅路径；`tunnelToken` 不在本 API）。审计失败 → 500（配置已生效/落盘，但响应不为 2xx）。
10. 返回新的配置视图（`values/effective/pendingRestart/applyMode/readOnly`）。

- 重启生效字段：`adminBind/adminPort/tlsCertFile/tlsKeyFile` 在步骤 6/7 后只改变 `values`，`effective` 保持，`pending_restart` 标出；重启后新 `effective` 与 `values` 一致（无 CLI 覆盖时）并清除。`tls*` 保存校验需读/解析 PEM 文件但**不**替换运行中 acceptor。
- 启动失败：若重启后新 admin 端口被占用/证书文件损坏 → §2.3 报错退出非零（R-91 AC-91.3）；实例端口与 `adminPort` 冲突在保存时已拦截；若外部占用新 `adminPort` 则 bind 失败退出。

### 7.3 `server.json` 与 `instances.json` 写入

- `atomic_write`（`util/atomic_file.rs`）：父目录不存在则创建；临时文件名 `<name>.tmp.<pid>.<nanos>`；`File::create` → `write_all` → `sync_all` → `rename(tmp, path)`（Windows Rust `rename` 覆盖已存在文件；若失败且目标存在，重试或 `ReplaceFileW` 语义由 std 保证）；失败清理 tmp；不留下半写主文件。JSON 输出 `serde_json::to_vec_pretty` + `\n`。
- `server.json`：15 个可写字段平铺（固定字段顺序按 `ServerConfig` 声明）；读取时缺失字段取默认、未知键忽略并 warn、类型错误/范围非法 → 启动失败退出（run 中不监听该文件，R-96）。
- `instances.json`：`{"version":1,"instances":[{"id":"...", ...InstanceConfig 字段..., "desiredState":"running|stopped"}]}`，按创建顺序；读取时逐项校验（非法项导致启动失败退出，不静默丢弃），version 缺失按 1、未知键忽略；`name` 重复/端口冲突/与 adminPort 冲突（effective 与 values 均检查）→ 启动失败。写入由 `InstanceManager` 的 `persist()`（在 `persist_lock` 下快照当前全部条目并 `atomic_write`；配置变更/启停/删除/令牌轮换后、响应前调用）。

### 7.4 配置校验分层（单一事实来源）

- 字段类型/范围/枚举/格式：`httpx-types::config::validate_*`（纯函数，前后端/API/启动加载共用）。
- 资源级约束：名称唯一、端口冲突（`InstanceManager` / `ConfigStore` 持锁检查）、TLS 文件配对（`httpx-tls`）。
- 未知字段：API 请求严格拒绝（422）；配置文件加载忽略未知键（前向兼容）。
- `details` 字段名使用规范 camelCase 字段名；多错误全部列出。

---

## 8. 实例管理与生命周期（`httpx-server::instances`）

### 8.1 状态模型

```
                 create                 start (bind + spawn ok)
   (无) ─────────────▶ Stopped ─────────────────────────────▶ Running
                        ▲  │                                    │
          start 失败/    │  │ stop 完成                          │ stop 开始
          stop 完成      │  ▼                                    ▼
                       Stopping ◀─────────────────────────── (stop 请求)
                       Starting ──(start 进行中, 成功→Running, 失败→Stopped)
```
- `status.state`：稳定态 `stopped`/`running`；操作进行中为 `starting`/`stopping`（GET 可短暂看到）。`desired_state`：`stopped`/`running`，仅 `start` 成功→`running`、`stop` 成功→`stopped`、启动失败保持/恢复 `stopped`；自动恢复失败保持 `running`（R-46）。
- `InstanceEntry { op_lock: tokio::sync::Mutex<()>, inner: std::sync::RwLock<EntryInner> }`；
  `EntryInner { order: u64, config: InstanceConfig, desired: DesiredState, state: InstanceState, since: DateTime<Utc>, last_error: Option<String>, runtime: Option<RunningRuntime> }`；
  `RunningRuntime { handles: InstanceServerHandles, cancel: CancellationToken }`；两个配置快照 `ArcSwap<TunnelRuntimeConfig>`/`ArcSwap<HotProxyConfig>` 由 `spawn_instance_servers` 创建并归 `ProxyRuntime`/隧道 accept 循环共享，backend-control 只通过 `runtime.update_hot(&config, accepting)`（重写两快照）与 `close_all_clients()` 驱动，不直接触碰内部快照。
- `InstanceManager { entries: std::sync::RwLock<BTreeMap<Uuid, Arc<InstanceEntry>>>, order: Vec<Uuid>, persist_lock: tokio::sync::Mutex<()>, data_dir, tls: ServerTlsMaterial, metrics: Arc<MetricsService> }`。
- 读操作（list/get）只短暂持 `entries` 读锁并读各 entry 的 `inner`；写操作：取 `Arc<InstanceEntry>` → `entry.op_lock.lock().await`（同实例串行）→ 修改 `inner` → 需要时 `persist()`（持 `persist_lock` 并快照所有 entries 写文件）→ 释放。

### 8.2 创建（POST /api/instances）

1. 解析/校验（`validate_create`，未知/只读字段 422）；生成 `id = Uuid::new_v4()`；`tunnel_token` 未提供时生成 `base64url_no_pad(random 32 bytes)`（43 字符）。
2. 持条目表写锁 + `persist_lock`：检查名称（trim、大小写不敏感）唯一 → 409 `NAME_CONFLICT`；检查 `proxyPort/tunnelPort` 互异（422，在 validate 中）及与 `effective.adminPort`、`values.adminPort`、其他实例全部端口不冲突 → 409 `PORT_CONFLICT`；检查顺序号；**先** `persist()` 写入包含新条目的文件（失败→500，不插入）→ 插入内存 → 返回 201 视图（state=stopped、since=now、connectedClients=0）。

### 8.3 启动（`start_instance`）

1. `op_lock.lock().await`；若 `state==Running` 且 runtime 存在 → 幂等返回当前视图（200，不改 since/连接）。若 `state==Starting/Stopping` 不会出现（op_lock 串行）。
2. 置 `state=Starting`；清空 `last_error` 暂存。
3. **绑定双端口（2026-12-21 PM 裁决的受控契约变更，见本节末注记；t96 F-01 / t97 修复）**：对 `proxyPort`、`tunnelPort` 分别调用 `bind_instance_listeners(port)`：每端口创建**单个 IPv6 双栈 socket**并用 `socket2::Socket` 绑定 `[::]:port`（`IPV6_V6ONLY=false`，即 `set_only_v6(false)`；`set_reuse_address(false)`；Windows 不设 `SO_EXCLUSIVEADDRUSE`，由默认独占语义决定），随后 `listen(1024)` 并 `set_nonblocking(true)`。该单 listener 同时承载 IPv4/IPv6；IPv4 对端地址为 IPv4-mapped IPv6，按契约在入口规范化（白名单沿用 `httpx-types::net` 的 `canonical_ip`/`whitelist_allows` 折叠，不另建 IPv4 0.0.0.0 listener）。每端口只保留一个 listener、一个 accept 循环，与已签 `httpx-proxy` 的 `InstanceListeners { proxy, tunnel }` 每端口一个 `StdTcpListener` 及 `spawn_instance_servers` 接口保持不变。**禁止**“先 bind IPv4 探针再 drop、再 bind IPv6/回退 IPv4”的 bind/drop 探测方案（TOCTOU）。**唯一允许的降级**：仅当 IPv6 `bind` 返回 `AddrNotAvailable`/`Unsupported`（平台无 IPv6 栈）时，记录 warn 并降级为仅 IPv4 的单 listener `0.0.0.0:port`（同样 `set_reuse_address(false)`、`listen(1024)`、`set_nonblocking(true)`）；不得留下半绑定 socket。**其它任何 bind/listen 错误**（含 `AddrInUse`/`PermissionDenied` 等）**一律不得降级**：关闭本次已绑定的所有 listener（drop），置 `state=Stopped`、`desired=Stopped`、`last_error=Some("PORT_IN_USE: ...")`（含失败端口信息，不含堆栈）、`since=now`；写审计 `instance.start` result=`failure`（detail errorCode=`PORT_IN_USE`）→ 返回 `409 PORT_IN_USE`。降级路径中 IPv4 绑定失败同样必须报错；双栈路径与降级路径均须成功后才继续。绑定顺序：先 proxy 后 tunnel（或同时收集错误，确保失败时两个端口都无残留）。**双栈假设仅覆盖 Windows（及等价双栈平台）；真实 IPv4+IPv6 连通性、IPv4-mapped 白名单与失败原子性必须由真实测试（127.0.0.1 与 ::1）证明，不能只靠单测/推断。**
4. 构造 `InstanceServerHandles`：`spawn_instance_servers(instance_id, config.clone(), listeners, tls.acceptor.clone(), metrics.metrics_handle(), instance_cancel.child_token())`（`listeners` 为每端口一个 listener：双栈成功时是一个 IPv6 双栈 socket，仅不支持 IPv6 降级时是一个 IPv4 socket；`spawn_instance_servers` 为 proxy 与 tunnel 各起一个 accept 循环，共享 runtime 与同一 runtime_settings；返回 handles）。已签 `httpx-proxy` 的接口与行为保持不变，不要求按地址族拆分 accept 任务。
5. 成功：置 `runtime=Some(...)`、`state=Running`、`desired=Running`、`last_error=None`、`since=now`；`persist()`（若失败 → 调用 `runtime.handles.runtime.finish_stop` 并置 Stopped/丢弃 runtime，返回 500）；写审计 `instance.start` result=`success`（target `instance:<id>`）→ 返回 200 视图（`connectedClients=0`）。
6. 返回时两端口已 listen；不等待任何 TLS/客户端连接；accept 循环在后台开始。

> **PM 裁决 / 受控契约变更（2026-12-21；t96 F-01 → t97 修复）：实例监听采用每端口单个 IPv6 双栈 socket（方案 B：书面豁免并受控修改契约，不采用原两 listener 方案 A）**
>
> - **裁决与日期**：2026-12-21，PM 对 SE t96 round 1 F-01（medium）作出书面裁决——采用**方案 B**，实例 `proxyPort`/`tunnelPort` 的监听改为每端口**一个 IPv6 双栈 socket**（bind `[::]:port`，`IPV6_V6ONLY=false` / `set_only_v6(false)`），同时承载 IPv4/IPv6；已签 `httpx-proxy`（`InstanceListeners { proxy, tunnel }` 每端口一个 `StdTcpListener`、`spawn_instance_servers`）接口与行为保持不变。原 §8.3 两 listener（IPv4 `0.0.0.0` + IPv6 `[::]` `set_only_v6(true)`）规则对实例监听自本裁决起废止，改按上方步骤 3/4 执行。
> - **理由**：① 已签 WP-06/`httpx-proxy` 接口每端口只接收一个 `StdTcpListener`，原两 listener 契约要求“按地址族起 accept”与已签接口不匹配，实施需重开已签模块与测试；② Windows 下单个 IPv6 双栈 socket 可同时接收 IPv4/IPv6（IPv4 对端为 IPv4-mapped，规范化/白名单沿用 `httpx-types::net` 折叠），无需第二 listener、无重复 bind/端口占用，也不扩大网络暴露面（同为通配监听）；③ 管理入口的两 listener 规则有独立实现（§6.1），无需连带变更。此为 PM 批准的受控偏离，供 t97/t98 及后续 TSE 核验。
> - **适用范围**：仅 `httpx-server::instances` 的实例 `proxyPort`/`tunnelPort` 绑定路径（`bind_instance_listeners`/`start_instance` 及失败回滚、`lastError`/审计/409 语义）。**不改变**：管理入口 `adminBind:adminPort` 的监听规则（仍按 §6.1 管理入口监听条的两 listener：IPv4 `0.0.0.0` + IPv6 `[::]` `set_only_v6(true)`，IPv6 不可用降级 IPv4 并告警）；WP-08/WP-09 已签范围与行为；WP-06/WP-05/WP-07 已签接口/数据面；实例状态机、持久化、审计字段与 HTTP 契约其它条款。
> - **强制约束（t97 修复与 TSE 必须逐项核验）**：① 使用 `set_only_v6(false)` 绑定单 `[::]:port`，`set_reuse_address(false)`、`listen(1024)`、nonblocking；② 仅当 IPv6 `bind` 返回 `AddrNotAvailable`/`Unsupported` 时允许 warn 降级为仅 IPv4 单 listener `0.0.0.0:port`（同一绑定/回滚路径，IPv4 失败必须报错）；其它任何 bind/listen 错误**不得降级**：必须 drop 本次全部已绑定 listener、置 Stopped/desired=Stopped/lastError=`PORT_IN_USE: ...`、审计 `instance.start` failure(errorCode=`PORT_IN_USE`) 并返回 409 `PORT_IN_USE`；③ **禁止**先 bind IPv4 探针再 drop 的 bind/drop TOCTOU 方案；不得同时额外绑定 IPv4 0.0.0.0 listener 与双栈 socket 冲突；④ IPv4 对端呈现 IPv4-mapped 地址时，入口按 `httpx-types::net` 规范化（`whitelist_allows` 折叠）保证白名单与来源统计正确；⑤ **Windows 双栈假设须以真实测试证明**：t97/TSE 必须用真实实例（真实 socket2/`spawn_instance_servers`）验证 IPv4 `127.0.0.1` 与 IPv6 `::1` 均可连接/转发、IPv4-mapped 对端白名单命中、非降级 IPv6 错误（如 `[::]:port` 被占/权限类）走 409 且端口原子释放、降级仅在 `AddrNotAvailable`/`Unsupported` 发生；仅 mock/单测通过不满足。⑥ 若平台行为与假设不符，须回报 PM/SE，不得静默降级或改回未批准方案。

### 8.4 停止（`stop_instance`）

1. `op_lock.lock().await`；若 `state==Stopped` 且无 runtime → 幂等返回 200（不改 since）。
2. 置 `state=Stopping`；取出 runtime handles；调用 `runtime.request_stop()`（置 `accepting=false`、触发 proxy/tunnel accept 取消；新 TCP 连接被拒绝/复位；已有 HTTP keep-alive 连接上的新请求在 handler 入口见 `accepting=false` → 返回 503 `SERVICE_UNAVAILABLE` 或直接关闭；不进入上游）；停止隧道 accept 循环（不再接受新客户端，已有会话保留用于在途宽限）。
3. `runtime.finish_stop(Duration::from_secs(3)).await`：等待在途请求数归零最多 3s（`Notify`）；随后取消 instance_cancel（关闭所有隧道会话/连接、停止心跳、abort 在途任务），强制关闭剩余 HTTP 连接；await accept 任务结束（确保所有 `TcpListener` 已 drop，端口释放）。实现必须保证 `finish_stop` 返回时两个端口的监听 socket 已全部关闭。
4. 置 `runtime=None`、`state=Stopped`、`desired=Stopped`、`last_error=None`、`since=now`；`persist()`（失败→500，但运行时已停；记录警告）；审计 `instance.stop` result=`success`（若内部错误导致无法完全释放 → result=`failure` + 500）；返回 200 视图（connectedClients=0）。
5. 客户端侧：隧道被关闭，`httpx-client` 检测断开并按 R-60 自动重连（实例未重启前一直退避重试，实例重新 start 后认证成功恢复）。

### 8.5 PATCH / 删除 / 令牌轮换

- **PATCH**（`op_lock`）：读取当前 config；`validate_patch` 合并校验（未知/只读字段 422；名称变更查重 409 `NAME_CONFLICT`；端口变更查冲突 409 `PORT_CONFLICT`，以及与 `effective.adminPort`/`values.adminPort` 冲突）；若 `state==Running` 且结构字段（`proxyPort,tunnelPort,targetScheme,targetHost,targetPort`）与当前不同 → 409 `INSTANCE_RUNNING`，整单不生效（热字段也不应用）；否则：构造新 config → `persist()`（失败 500，不提交）→ 提交内存 config → 若 running 调用 `runtime.handles.runtime.update_hot(&new_config, true)`（一次性重写代理/隧道两配置快照：`ipWhitelist` 解析、`compressionLevel`、`maxRequestBodyBytes`、`maxConcurrentRequests`、`heartbeatIntervalSeconds`、超时、`targetTlsInsecure`、`name` 及目标/令牌等隧道连接参数；新请求/新隧道连接读取新快照）；若 `tunnelToken` 值变化 → `runtime.close_all_clients()`（旧令牌隧道断开、connectedClients 归零；新连接用新令牌）；**若实际 `changed_fields ∩ {targetTlsInsecure, targetConnectTimeoutMs, targetResponseHeaderTimeoutMs, maxRequestBodyBytes} ≠ ∅ → 在 `update_hot(&new_config, true)` 写入新值后同样调用 `runtime.close_all_clients()`（服务端主动关闭该实例既有隧道，客户端进程不退出、按既有退避/首等 1s 用原 token 自动重连，认证成功后新的 `SERVER_AUTH_OK` 携带新值；实例不重启、`status.state=running`/`since`/`desiredState`/`tunnelToken` 不变；不产生 `instance.token.rotate` 审计；重连窗口 `connectedClients` 可能短暂为 0、新请求可能 503 `NO_CLIENT_CONNECTED`、旧连接在途请求按断连/不重试终止）**；仅 `compressionLevel` 或 `heartbeatIntervalSeconds` 单独变化**不得**触发断连（仅新连接采用新值；K-07/R-95）；仅 `ipWhitelist`/`maxConcurrentRequests`/`name` 变化不触发断连；no-op PATCH 不触发；审计 `instance.update`（changedFields=实际变化字段名；token 仅记 changed）→ 200 视图。
- **DELETE**（`op_lock`）：`state==Running` → 409 `INSTANCE_RUNNING`；否则从表移除（持写锁）→ `persist()`（先写文件再删内存或写失败回滚）→ 204；审计 `instance.delete`。历史指标/日志/审计保留（不删除）。端口占用权随条目移除释放。
- **token rotate**（`op_lock`，running/stopped 均可）：生成新 43 字符令牌 → 更新 config → `persist()` → 若 running 调用 `runtime.update_hot(&new_config, true)`（新隧道连接按新令牌校验）并 `close_all_clients()`（旧隧道断开）→ 审计 `instance.token.rotate`（detail 不写令牌）→ 200 视图（含新 token）。
- **token 生成**：`base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([u8;32] 随机)`；显式 PATCH 令牌校验 16–128 字符 `[A-Za-z0-9_-]`。

### 8.6 重启自动恢复（启动后台任务）

- 启动完成后 `auto_resume`：按创建顺序遍历 `desired==Running` 的实例，`tokio::spawn` 每个实例的 `start_instance`（或顺序执行但管理入口已就绪；失败仅记录，不 panic）；单个实例绑定失败保持 `Stopped + lastError`、`desired` 仍为 `Running`；其他实例继续。管理入口在步骤 8 已可用（R-48）。
- 恢复成功后客户端（若仍在运行）自动重连（R-60）；实例 `since` 为恢复成功时刻。

### 8.7 并发与故障边界

- 同实例所有写操作经 `op_lock` 串行（R-49）；创建/删除/名称唯一/端口冲突检查持全局 `entries` 写锁或 `persist_lock` 串行。
- `persist()` 内部快照所有条目时短持各 entry 的 `inner` 读锁，不持 `op_lock` 之外的锁顺序固定：`persist_lock → entries 读锁 → entry.inner 读锁`；写操作先 `op_lock` 再 `persist_lock`，不会反向，避免死锁。
- 任何 accept 循环内部错误只记录日志/指标，不使实例自动退出；监听 socket 关闭仅由 stop/进程退出触发。

---

## 9. 数据面、隧道与客户端

### 9.1 分层

```
 下游 HTTPS 请求
   │  TLS (共享服务端证书)
   ▼
[httpx-proxy]  HTTPS listener/axum-style service  ──  白名单 → 方法 → 并发 → 读体(限额) → 过滤头 → dispatch
   │  ProxyRuntime: ClientPool (round-robin) + in-flight 计数
   ▼
[httpx-tunnel::server]  TunnelSession::request()  ──  分配 streamId；REQUEST 帧；收集 RESPONSE/SSE 帧；ABORT；TARGET_RESULT 指标
   │  TLS 连接（已由 proxy listener 建立并完成 CLIENT_HELLO 认证）
   ▼  HPX3 v3：zstd 流 + 帧多路复用 + 每流信用窗口 + 心跳
[httpx-tunnel::client]  httpx-client 读循环  ──  按 REQUEST 调 TargetForwarder；RESPONSE/SSE 回传；WINDOW_UPDATE 记账
   ▼
[httpx-tunnel::forward]  hyper 1 HTTP/1.1 client + tokio-rustls ──▶ 目标服务 (HTTP/HTTPS)
```

### 9.2 代理入口请求管线（`httpx-proxy::service`，严格顺序）

对每个经 `proxyPort` TLS 到达的 HTTP/1.1 请求：

1. **来源 IP**：取 TCP peer IP，`normalize_ip`；构造 `RequestMeta{ip, path_raw, method_raw}`。`path_raw` = raw path（不含 query；用于路径归一化与访问日志）；`raw_target` = 原始 request-target 的 path+query（绝对形式 URI 仅取 `path_and_query()`；保留编码与点段；缺失时 `/`）。
2. **白名单**（`runtime.proxy_settings.ip_whitelist`）：不命中 → `403 text/plain` 体 `Forbidden: IP not allowed`（不读请求体、不转发、不联系目标）；`metrics.request_blocked(instance, ip)`；访问日志（info）；return。不增加 `http.requests`。
3. **接纳**：`metrics.request_admitted(instance, meta)`（`http.requests+1`、`methods[normalize_method] +1`、在途+1、per-IP/path `requests+1`）；并发名额：`try_acquire(limit)` 失败 → `503 CONCURRENCY_LIMIT` JSON；`metrics.request_failed(instance, Some(503), "limit.concurrent", elapsed)`；return（不读体、不派发）。**注（SE t78 R-02 裁定、PM 同意，2026-12-21）**：此顺序使被 `CONCURRENCY_LIMIT` 拒绝的请求在 metrics 层短暂计入 `requests.inFlight` 并可能抬高 `gaugePeaks.requests.inFlight`；该峰值是“已 `request_admitted` 且未终态”的观测口径，**允许超过 `maxConcurrentRequests`**（maxConc=2 时实测可为 3；多线程并发拒绝瞬时还可更高）；并发限制以实际并发名额（`runtime.inflight()`）/`target.inFlight` 峰值/目标实际并发 ≤ `maxConcurrentRequests` 为准，TSE 不得断言 `gaugePeaks.requests.inFlight == maxConcurrentRequests`；不要求交换 `request_admitted`/`try_acquire` 顺序或新增 WP-04 API。
4. **方法**：仅 `GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`；否则（含 `CONNECT`、`TRACE`、`BREW`）→ `405 METHOD_NOT_ALLOWED` JSON + `Allow: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`；`metrics.request_failed(instance, Some(405), "method", elapsed)`；return（不读体、不派发）。
5. **读取请求体**：从 HTTP 入口完整读取 body，受 `maxRequestBodyBytes` 限制：`Content-Length` 已知且超限直接 413（不读/丢弃）；chunked/未知长度逐块读，累计超限立即停止并 413。成功读取的字节 `requestBytes` 计入 `http.requestBytes` 与 per-IP/path `requestBytes`、`size.request` 桶。（`Metrics` 接口可由 `request_body_read(instance, bytes)` 完成这部分；`http.requests` 已在步骤 3 计入。）超限 → `413 PAYLOAD_TOO_LARGE` JSON；`metrics.request_failed(instance, Some(413), "body.too_large", elapsed)`；return（目标未收到任何数据）。
6. **过滤请求头**（`headers::filter_request_headers`）：移除 hop-by-hop/受限列表（`connection, content-length, expect, host, upgrade, transfer-encoding, proxy-authorization, proxy-connection, keep-alive, te, trailer`）、`Connection` 头中逐项列出的头、伪头（`:` 开头）；保留其余多值/自定义头原样。构造 `OutboundRequest { method, raw_target, headers, body: Bytes }`。
7. **派发**：`runtime.dispatch(req)`：在客户端池中按 round-robin 取一个存活 `Arc<TunnelSession>`；池空/全部已关闭时先释放并发名额并等待短窗口（默认 3s，可被客户端接入/实例停止唤醒）等待客户端接入/重连：窗口内接入则重新获取并发名额并正常派发；实例停止立即返回 `503 SERVICE_UNAVAILABLE`；窗口耗尽仍无客户端 → `503 NO_CLIENT_CONNECTED` JSON，`metrics.request_failed(instance, Some(503), "no_client", elapsed)`，return。调用 `session.request(req).await`；同时 `metrics.target_dispatched(instance, body_len)`（`target.requests+1`、`target.requestBytes += body_len`）在 `httpx-tunnel` 成功写出 REQUEST 帧时触发。
8. **响应处理**：
   - `TunnelResponse::Buffered { status, headers, body }`：过滤响应头（`connection, keep-alive, proxy-authenticate, proxy-authorization, te, trailer, transfer-encoding, upgrade`、`Connection` 指定头、伪头），其余原样多值；`HEAD`/`204`/`304` 保留目标 `Content-Length`（如有），其余 buffered 响应去掉 `Content-Length` 交由 hyper 依据 body 长度设置；写回状态+头+体，flush；`metrics.request_completed(instance, status, body_len, elapsed)`（含状态类、响应字节、服务端延迟/大小桶、完成数、per-IP/path 响应字节）；访问日志；return。目标状态码原样（含 4xx/5xx）。
   - `TunnelResponse::Streaming { status, headers, chunks }`（SSE）：过滤响应头同上去掉 `Content-Length/Transfer-Encoding`；先写状态+头并 flush（调用 `metrics.sse_started(instance, status)` 记录状态类与 started）；用 `Body::from_stream` 逐块写出并 flush；每写出一个 `Bytes` 块：`metrics.sse_event(instance, len)`（`sse.events+1`、`sse.bytes`、`http.responseBytes`、per-IP/path responseBytes）；流正常结束：`metrics.sse_completed` + `metrics.request_completed` 口径（completed+1、SSE duration、延迟桶、完成请求，in-flight 归还）；流错误或下游 Drop：`metrics.sse_aborted` + `metrics.request_failed(category "downstream_closed"/"tunnel")`，in-flight 归还；Drop 守卫调用 `chunks.abort()` 向客户端发 `ABORT(DOWNSTREAM_CLOSED)`（幂等）。访问日志在响应完成/中止时记录（状态、字节、耗时）。
   - `Err(TunnelRequestError)`：按 §9.5 映射表生成 JSON 错误（不转发时已完成状态码映射）；`metrics.request_failed(instance, Some(status), category, elapsed)`；访问日志；return。
9. **并发名额/在途守卫**：RAII guard 在函数/流结束时递减 in-flight 与并发计数并 `Notify` 等待者；所有 return 路径必须释放。

**头/体保真注意**：SSE 判定由客户端对目标响应的 `Content-Type` 任一值做大小写不敏感 `contains("text/event-stream")` 得出，命中则走 `SSE_HEAD/SSE_CHUNK/SSE_END`，否则走 `RESPONSE`；服务端不二次判定（但响应头仍按上过滤）。普通响应 `RESPONSE` 的多个分块由隧道层聚合完成后一次性交给 hyper（`TunnelResponse::Buffered`）；这样 `Content-Length` 可由 body 精确重算。`HEAD` 的目标响应体为空。目标响应不解压、不改写 `Content-Encoding`。代理不自动加 `Accept-Encoding`/`X-Forwarded-*`。

### 9.3 客户端池与分发（`httpx-proxy::runtime`）

- `ProxyRuntime { instance_id, proxy_cfg: Arc<ArcSwap<HotProxyConfig>>, clients: RwLock<Vec<ClientSlot>>, rr: AtomicUsize, inflight: Mutex<InflightState { count, limit, accepting }>, notify: Notify, metrics: Arc<Metrics>, client_seq: AtomicU64 }`；`ClientSlot { session: Arc<TunnelSession>, client_id: Option<String> }`。
- `add_client(session) -> ClientLease`：push；`connectedClients = clients.len()`（写入 metrics `instance_state`）；日志/可选审计；`ClientLease::drop` 从 Vec 移除并 `notify_waiters`；会话 `closed()` 也可通过 accept 任务在结束时 drop lease。
- `dispatch`：取 `clients` 读锁/克隆 Vec（或持锁选游标）；若无存活会话（`!is_closed()`）→ `None`；`idx = rr.fetch_add(1) % n`，从 idx 起找第一个未关闭的 session，调用 `request`。每请求只发一个 session；不自动重试。
- 并发：`try_acquire(limit)` 在 `InflightState` 中检查 `count < limit && accepting`；`count+=1`；guard drop `count-=1; notify_one()`。`limit` 由 `update_hot` 更新；`accepting=false` 后新请求直接 503（stop 期间 keep-alive 请求），已接纳的继续受 3s 宽限。
- `connected_clients()`=存活客户端数（含尚未检测断开的；断开由会话 closed 触发移除）。`update_hot(cfg)`：更新 `proxy_cfg`（白名单、limit、max body、accepting）；`close_all_clients()`：对每个 session 调 `close()` 并清空槽位；`finish_stop(grace)`：置 accepting=false → `wait_idle(grace)`（若 count==0 立即；否则 `notify` + timeout）→ `close_all_clients()` → 取消连接任务 → 返回。
- 指标 `connectedClients` 更新：`TunnelSession` closed 事件/lease drop 时更新；`instances[].connectedClients` 与 `gauges.connectedClients` 读取池长度/计数（≤2s 反映；实际即时）。

### 9.4 隧道会话（`httpx-tunnel::server`，协议细节见 `protocol.md`）

- `accept_tunnel`：TLS 流已由监听层建立（10s 握手超时由监听层做）；读首帧 `CLIENT_HELLO`（10s 超时；长度 ≤512；magic/version/authMethod 校验）；令牌常量时间比较；失败发 `SERVER_REJECT(code)` 并关闭；成功发 `SERVER_AUTH_OK`（含目标、compressionLevel、心跳/超时/限额、初始窗口 1 MiB、maxChunk 64 KiB），flush 后两侧切换 zstd（服务端写编码器/读解码器用 AUTH_OK 的 level）。
- **任务结构**：每连接：`reader task`（解码 zstd 帧 → 按 streamId 分发到每流有界 `mpsc`；处理 HEARTBEAT/WINDOW_UPDATE/TARGET_RESULT/RESPONSE/SSE_*/ABORT/未知/协议错误）、`writer task`（从有界 mpsc 取帧 → 写 zstd 编码器 → flush → 写 TLS；统计 wire bytes）、`heartbeat task`（每 interval 发 HEARTBEAT；超 2×interval 无入站帧 → 关闭）、`streams: Mutex<HashMap<u32, StreamHandle>>`。
- `TunnelSession::request(req)`：分配 `streamId`（`AtomicU32` 从 1 递增，跳过 0/已活跃；回绕耗尽则关闭连接并返回错误）；创建每流状态（`sender: mpsc::Sender<Chunk>`、`credit` 由服务端发出 WINDOW_UPDATE 记账——服务端发送增量由流消费者推进）；通过 writer 通道发送单个 `REQUEST` 帧（payload = 方法 bytes-string、raw_target bytes-string、headers block、bodyLen u32、body）；随后等待首个响应帧：
  - 收到 `RESPONSE` 首帧（status+headers+body chunk，可能带 END_STREAM）→ 累积完整体（后续 `RESPONSE` 帧直到 END_STREAM）→ 返回 `Buffered`。
  - 收到 `SSE_HEAD` → 返回 `Streaming`，`chunks` 为每流有界队列的流；每次下游消费一个 chunk 后，服务端向该流发 `WINDOW_UPDATE(payload_len)`（见下）。
  - 收到 `ABORT(code)` → 按 code 映射 `TunnelRequestError`；若已返回 Streaming 后收到 ABORT/连接关闭 → 流产生 `Err(TunnelStreamError)` 终止下游。
  - 客户端断连/写失败/超时 → 清理所有流：未收到首帧的 `request()` 返回 `ClientGone`；已 Streaming 的流 terminally error。
- **信用归还**：`TunnelChunkStream::poll_next`：当某个 `RESPONSE`/`SSE_CHUNK` 数据块被交给 hyper（stream 产出 Ready(Some(chunk))）时，发送 `WINDOW_UPDATE(streamId, payload_len)` 给客户端；流 Drop/完成时无需归还（流终止）。在 `Buffered` 模式下，读循环收到的 RESPONSE 帧同样逐帧回 `WINDOW_UPDATE`（以允许大响应继续流动）。读循环只做内存入队（每流队列有界；窗口保证不会溢出），不等待 socket 写。
- **指标**：每次帧收发调用 `metrics.tunnel_frame_in/out(instance, type, payload_len)`；zstd 编解码器包装的底层 TLS 读/写统计 `tunnel_wire_in/out`；`tunnel_opened/closed` 在认证成功/连接结束；`TARGET_RESULT` → `metrics.target_outcome`；`ABORT`/协议错误 → `metrics.error(instance, "tunnel.receive"/"tunnel.send"/"tunnel.heartbeat"/"tunnel.client")` 等分类。
- **心跳/关闭**：写任务空闲不影响心跳（独立 task 直接经 writer channel 发帧）；关闭时取消 token，reader/writer/heartbeat join，所有流错误返回。

### 9.5 流控、取消、错误与背压规则

- **信用窗口**（`protocol.md` §8 规范）：仅客户端→服务端的 `RESPONSE` 与 `SSE_CHUNK` 的 payload 字节计入发送窗口；初始 `initialStreamWindowBytes = 1,048,576`；客户端发送每帧前等待 `credit ≥ payload.len()`，发送后扣减；服务端每消费一个数据块（交给下游或完整收下 RESPONSE 帧）即发 `WINDOW_UPDATE(increment = payload.len())`（可合并累计但不得让发送端无谓停等；increment 必须 >0 且累计不溢出 u32）。服务端→客户端的 `REQUEST` 不受窗口限制（单帧、≤`maxRequestBodyBytes+64KiB`），客户端读循环即时读取并缓冲整请求后调用转发器。
- **慢消费者隔离**：SSE 下游停止读取 → hyper 不再 poll body stream → 服务端不再产出 chunk → 不发 WINDOW_UPDATE → 客户端该流发送任务在 credit 上等待 → 客户端读循环仍继续读取其他流的帧并分发；其他流/心跳/PING 正常。每流客户端发送任务等待 credit 用 `Notify`，不阻塞连接读写任务。服务端每流队列容量按窗口及最大帧（1 MiB / 64 KiB）有界（建议 32 块）；内存上限约 `窗口 + 队列`/流。
- **取消映射**：
  | 触发 | 服务端行为 | 客户端行为 |
  |---|---|---|
  | 下游客户端断开（普通响应未完成/SSE 中途） | Drop 守卫 → 发送 `ABORT(DOWNSTREAM_CLOSED)`；清理流；计 failed（SSE 另计 aborted）；归还并发名额 | 收到 ABORT(7) → 取消/丢弃目标响应（关闭连接）→ 发送 `TARGET_RESULT(outcome=cancelled)`；停止该流任务 |
  | 目标失败（连接拒绝/DNS/TLS/协议错误），响应头前 | 收到 `ABORT(code)` → 映射 502/504 JSON；计 failed、target.failures、errors[target] | 发 `ABORT(code)` 后发 `TARGET_RESULT(outcome=failed, errorKind)`；结束流 |
  | 目标失败在响应头后（普通响应体中断/SSE 中断） | 流得到错误 → 终止下游（普通响应读取错误/不完整；SSE 流异常结束）；计 failed/aborted、target.failures | 发 `ABORT(TARGET_FAILED_AFTER_HEADERS)` + `TARGET_RESULT(outcome=aborted_after_headers)` |
  | 目标连接超时 / 响应头超时 | 对应 504 `GATEWAY_TIMEOUT` | 发 `ABORT(TARGET_CONNECT_TIMEOUT/TARGET_RESPONSE_TIMEOUT)` + TARGET_RESULT(failed) |
  | 客户端隧道断连/被杀 | 所有未完成流：`request()` 返回 `ClientGone` → 502（已 Streaming 的流终止）；计 failed/errors；会话移除；实例保持 running | 进程已死；新客户端可接入 |
  | 实例 stop | accepting=false → 不再接新请求；≤3s 宽限后在途强制终止；隧道关闭；实例停止 | 连接关闭 → 重连循环（实例恢复后认证成功） |
- **错误映射表（`TunnelRequestError` → 下游）**：`ClientGone`→502 `BAD_GATEWAY`；`TargetUnreachable/TargetTls/TargetProtocol/Internal`→502 `BAD_GATEWAY`；`TargetConnectTimeout/TargetResponseTimeout`→504 `GATEWAY_TIMEOUT`；`TargetFailedAfterHeaders`/`Cancelled`→仅流终止或 502（若尚未写头）。所有代理错误体为 `{"error":{"code","message"}}` JSON（白名单 403 除外）；目标 4xx/5xx 原样透传。
- **不重试**：任何已写入隧道的 REQUEST 都不会被服务端自动重发到其他客户端；客户端也不自动重试目标请求（每个代理请求恰好一次目标调用）。

### 9.6 `httpx-client` 运行时

- **CLI/参数**：见 `config.md` §6（`--server-host`、`--server-port`、`--token`/`HTTPPROXY_TUNNEL_TOKEN`、`--tls-ca`、`--insecure`、`--client-id`、`--log-level`、`--help`、`--version`）。未知参数/缺必填 → 退出码 4。
- **主循环**：解析参数 → 初始化日志/stdout（不打印令牌/Cookie/Authorization）→ 若无 `--server-host/port` 直接退出 4 → `loop`：
  1. TCP 连接 `(server_host, server_port)`（连接超时 10s）；失败 → 退避重试（不退出）。
  2. TLS（`build_client_connector`；自签未信任/主机名不匹配 → 记录错误，**退出码 3**，不重试）。
  3. 发 `CLIENT_HELLO`；读 `SERVER_REJECT` → `AUTH_FAILED` 映射退出码 2；其他拒绝 → 退出码 1；读 `SERVER_AUTH_OK` → 进入运行态（记录已连接/已认证、重置退避）。
  4. 运行：`run_tunnel` 直到连接错误/服务端关闭/信号；期间每 REQUEST 并发 `spawn` 任务（受服务端信用/自身资源约束；无限制本地并发上限 —— 由代理 `maxConcurrentRequests` 控制到达量），调用 `TargetForwarder`。
  5. 连接结束（非致命）：记录断开原因；若有信号 → 退出 0；否则按退避等待（可被信号打断）后回到 1。退避序列（秒）：`[1,2,4,8,16,30,30,…]`；认证成功（收到 AUTH_OK）后下一次断开重新从 1 开始；退避期间收到 SIGINT/SIGTERM → 立即退出 0。
- **退出码**：0 正常退出（信号）；1 其他致命本地错误（协议版本不兼容、内部错误）；2 令牌被拒（含被轮换）；3 TLS 证书/主机名校验失败；4 参数/用法错误。DNS 失败、连接被拒、连接超时、连接中途断开、心跳超时、服务端重启/停止均为可重试，不退出。
- **信号**：`tokio::signal::ctrl_c` + Unix SIGTERM；收到后取消当前连接（drop TLS 流）、结束重连等待、记录退出日志、退出码 0（≤2s）。
- **`--tls-ca`**：以该 PEM 中的所有证书作为信任锚（替代系统根，仍校验证书有效性与主机名）；`--insecure`：自定义 `ServerCertVerifier` 返回成功（跳过链/主机名/有效期校验；启动日志 `warn!` 明确警告）；`--server-host` 作为 SNI 与主机名校验目标（IP 字面量时按 IP SAN 校验）。
- **目标转发器**（`forward.rs`）：对每个 REQUEST：
  1. 由 `AUTH_OK` 缓存的 `TargetSpec` 构造 authority：`targetHost`（IPv6 加 `[]`） + `:targetPort`（总是包含端口，或按标准省略默认端口？请求行到目标时 Host 应为 `targetHost`（默认端口省略）或 `targetHost:targetPort`；构造 URI 用带端口的 authority；发送的 `Host` 头按默认端口省略规则设置）；`uri = scheme://authority + raw_target`（若 raw_target 不以 `/` 开头 → 规范化为 `/` + raw_target，除 `*` 外；实现固定：非 `/` 开头加 `/`）。使用 `http::Uri::try_from` 保留 raw path/query。
  2. 建立 TCP（`tokio::net::TcpStream::connect` + DNS，受 `targetConnectTimeoutMs` 与后续 TLS 握手共享的 `connect_deadline` 约束）；HTTPS 则在 TCP 建立后由 `tokio_rustls` 握手（`ClientConfig` 由 `httpx-tls::build_target_tls_config(target_host, target_tls_insecure)`：native roots 或危险 verifier；SNI=targetHost；ALPN `http/1.1`）。**失败按发生阶段分类（SE t123 裁定）**：① TCP 尚未 established 且预算耗尽 → `TargetFailure::ConnectTimeout`/`AbortCode::TargetConnectTimeout`(2)→**504**；② TCP 端口拒绝/RST/DNS 解析失败/网络不可达（connect 返回非超时错误）→ `Unreachable`/Abort1→**502**；③ **TCP 已 established 后 TLS 握手超时**（共享同一 `connect_deadline`；含 https→明文/挂起 TCP 无 ServerHello）或 TLS alert/握手 EOF/IO 错误/证书链与主机名校验失败 → `TargetFailure::Tls`/`AbortCode::TargetTlsError`(4)→**502**，不得归为 ConnectTimeout/504。总预算仍为 `targetConnectTimeoutMs`（从开始连接计，TCP+TLS 合计不超该值；TLS 只用剩余预算，不新增配置项/不改默认值）。
  3. `hyper::client::conn::http1::handshake(TokioIo::new(stream)).await`；spawn 连接驱动任务（`conn` future；若请求取消/超时则 drop/abort 连接）。**阶段分类（t123 裁定）**：该 TCP/TLS 之后的 HTTP/1 客户端握手超时/错误归 `TargetFailure::Protocol`/内部错误（`AbortCode::TargetProtocolError`(5) 或 `Internal`(8)→**502**），不得归为 TCP connect timeout/504；仅响应头等待阶段使用 `targetResponseHeaderTimeoutMs`。
  4. 构造请求：方法（7 种之一）；URI 如上；头 = 服务端提供的过滤后头 + 设置 `Host`（默认端口省略）；体 = `Full<Bytes>`；`Content-Length` 由 hyper 设置。若目标为 HTTPS 且 `targetTlsInsecure=false` 失败 → 502 路径。
  5. 发送 `sender.send_request(req)`，以 `tokio::time::timeout(targetResponseHeaderTimeoutMs, ...)` 等响应头；响应头超时 → Abort 3（`TARGET_RESPONSE_TIMEOUT`→**504**）。**响应头超时独立使用 `targetResponseHeaderTimeoutMs`，从请求发送起算；connect+TLS 共享 `targetConnectTimeoutMs` 预算只约束建连/TLS 阶段，不改变响应头阶段分类（t123 裁定）。** 连接被拒/DNS 失败 → Abort 1→502；TLS 握手超时/失败或证书失败 → Abort 4→502（按步骤 2 阶段规则）；HTTP 协议错误/`hyper` http1 handshake 超时或错误 → Abort 5/8→502；其他 → Abort 8/1。
  6. 收到响应：检查 `Content-Type` 是否 SSE：命中 → 发 `SSE_HEAD(status, headers)`；循环 `body.frame().await` 得 `Data` 块 → 分块（≤65536）发 `SSE_CHUNK`（受信用窗口流控）；结束 → `SSE_END`；TARGET_RESULT(outcome=1 sse_completed, status, requestBytes, responseBytes=总字节, sseEvents=发送的 SSE_CHUNK 数, sseBytes=总字节, durationMs)。未命中 → 收集全部 body 字节（`BodyExt::collect`；不设额外上限；若目标在响应体中途断开 → 发 `ABORT(6)` + TARGET_RESULT(outcome=3)）；发 `RESPONSE` 帧（首帧含 status+headers+首段 body，后续 body 分块，末帧 END_STREAM；分块≤65536，首帧总长 ≤65536+headers；受信用窗口流控）；TARGET_RESULT(outcome=0, status, requestBytes=请求体字节, responseBytes=响应体字节, sseEvents=0, sseBytes=0, durationMs)。
  7. 若在发响应头前失败 → 发 `ABORT(code)` + TARGET_RESULT(outcome=2 failed, status=0, errorKind, requestBytes, responseBytes=0, durationMs)。被 DOWNSTREAM_CLOSED 取消 → 丢弃目标 future/连接 → TARGET_RESULT(outcome=4 cancelled, errorKind=0)。
  8. 不自动添加 `Accept-Encoding`、`User-Agent`、`X-Forwarded-*`；不自动重定向（hyper 不重定向）；不自动解压。
- **SSE 事件计数说明**：`sse.events` 按服务端写出的 `SSE_CHUNK` 帧计数（每帧一个事件块）；`target.sseEvents` 按客户端实际发出的 `SSE_CHUNK` 帧数。测试目标若把 3 个事件分 3 次写出且间隔足以被独立读出，则均为 3；若被 TCP/读取合并为 1 块，则 `sse.events=1` 但 `sse.bytes` 仍精确等于 30。验收用例（AC-101.6）需让测试目标逐事件 flush 并留 ≥30–50ms 间隔；`api-contract.md` §4.8 同步说明。

### 9.7 `httpx-tunnel` 实现定稿注记（SE t62/t64 复核，2026-12-21）

> 本节记录 SE t62（WP-05 round 1，`docs/reviews/wp05-httpx-tunnel-r1.md`）已接受的实现约定，以及 t63 修复后 SE t64（`docs/reviews/wp05-httpx-tunnel-r2.md`）定稿的偏离①最终方案；实现/协议/WBS 以本节与 t64 记录为准（§9.4/§9.5 中“每流有界 mpsc/固定块数容量”等设计初稿表述由本节最终方案替代）。

- **`TunnelSession::request_with_ctx(req, RequestCtx)`（SE 接受，t62）**：保留 `OutboundRequest` 四字段与 `request(req)` 原签名；新增 `request_with_ctx` 为兼容扩展。**WP-06/07 采集路径一律使用 `request_with_ctx`（传入 `request_admitted` 返回的同一 `RequestCtx`）**；`request(req)` 不产生任何 target 指标，仅适合 metrics disabled、直接单测/兼容调用。调用顺序：仅当 `ctx.is_tracked()` 且 `REQUEST` 经 writer 成功写出并 flush 后调用 `target_dispatched(instance, body_len)` 一次；收到 `TARGET_RESULT` 后调用 `target_outcome_ctx(&ctx, …)` 一次并映射 outcome；每个已 dispatched 的请求恰有一次 outcome——正常/失败/取消以客户端 `TARGET_RESULT` 为准，下游断开/请求 future Drop/连接关闭等无 `TARGET_RESULT` 的异常路径由 tunnel 补 `TargetOutcome::cancelled(0, elapsed)`；`target_outcome_ctx` **先于**交付给 `request_with_ctx`/`TunnelChunkStream` 的终态（保证 proxy 随后调用的 `request_completed_ctx`/`request_failed_ctx`/`sse_*_ctx` 晚于 target_outcome 并正确消费 `TargetErrorCredit`）；untracked ctx/旧 `request(req)` 不产生 target 指标。发送 `REQUEST` 必须 `RequestMsg::encode_with_max_body(maxRequestBodyBytes)`；同流第 2+ `RESPONSE` 交付前必须 `validate_response_body_chunk(1..=65536)`（t36/t42/t48 交接保持）。
- **t79 受控修复（SE t82 复审通过，2026-12-21）——`request_with_ctx` 在客户端断连时不再挂起**：WP-06 集成暴露并 SE t78 R-01 确认：`request_inner` 创建 `(tx, rx)` 并把 `tx.clone()` 放入 `StreamEntry` 后，局部 `tx` 仍存活到 request future 结束，`mark_closed` drain/drop `entry.tx` 后 `rx.recv().await` 永不返回（未兑现客户端断连→`ClientGone`）。t79 在插入 `StreamEntry` 后立即 `drop(tx)`（`server.rs:254-259` why 注释）；全 `server.rs` 发送端审计确认仅 `StreamEntry.tx` 保留（其余 `entry.tx.clone()/send` 均同步函数内即时 deliver、不跨 await，测试模块除外）。修复后连接关闭/entry 正常移除丢弃 `entry.tx` → `rx.recv()` 返回 `None` → `guard.disarm()` → `Err(TunnelRequestError::ClientGone)`；`mark_closed` 对已 dispatched 的 tracked 流恰一次 `TargetOutcome::cancelled`（归还 target.inFlight，不计 target.failures/errors.target），无重复 outcome/credit/error。WP-06 proxy service 的 `select!(request_future / session.closed())` 规避保留为防御；本修复为 t64/t73 后的受控后续（不改写其历史），详见 `docs/reviews/wp05-httpx-tunnel-r3.md`，TSE 补验通过后由 PM 关闭缺陷项。
- **目标转发与 raw_target（SE 接受，t62）**：`TargetForwarder` 按目标 key（scheme/host/port/tlsInsecure）维护有界 HTTP/1.1 keep-alive 空闲连接池（每 key 最多 4 条、总上限 8 条、空闲 90s 过期；取出前检查 `is_closed`/`ready`，过期或已关闭连接关闭丢弃；仅完整读完响应体且响应允许持久连接且连接未关闭时回池；SSE 流式响应、`Connection: close`/HTTP1.0 非 keep-alive、响应体中途错误/超时/取消路径均关闭连接不复用；tunnel 连接结束/周期重连时清空池；仅当复用的空闲连接在请求尚未派发前即不可用时丢弃并新建连接发送一次——未发出任何字节，不构成重试）；HTTPS 为 tokio-rustls/rustls+ring，`build_target_tls_config`，ALPN http/1.1；不自动重试、不自动重定向/解压、不添加 UA/Accept-Encoding/X-Forwarded-*；连接目标固定为 `AUTH_OK` 的 `TargetSpec`（host/port/scheme/tlsInsecure），**不解析请求 URI 中的 authority**；`raw_target` 原样 origin-form 作为请求行（`*` 例外；非 `/` 开头前补 `/`；保留 `%xx` 大小写、点段、`//`、空参数查询），`http::Uri::try_from`/HeaderValue 校验非法输入映射 `InvalidRequest`；`Host` 强制按 `TargetSpec::authority()`（默认端口省略、IPv6 方括号）；连接+TLS 握手受 targetConnectTimeoutMs，响应头等待受 targetResponseHeaderTimeoutMs；响应 Content-Type 任一值大小写不敏感包含 `text/event-stream` 判 SSE；响应头同值多值保序、值原样（hyper 将头名小写化，HTTP 大小写不敏感允许；JD-H-07 按大小写不敏感名+值保真约定）；失败按 TargetFailure→AbortCode/ErrorKind（Unreachable/ConnectTimeout/ResponseTimeout/Tls/Protocol 含 AfterHeaders→TargetFailedAfterHeaders/InvalidRequest→RequestInvalid+ErrorKind::None/Internal）；错误/ABORT 文本 ≤256B 且不含令牌/请求体/响应体。裸空 query（`?`）TSE 补测。
- **AUTH_OK 连接级快照与 4 字段热重连（CR 澄清，SE t123/t125）**：`SERVER_AUTH_OK` 仍为连接级快照，`TargetForwarder`/`FrameCodec` 在认证成功时按该快照一次构造，既有连接不中途重读配置、不改写 AUTH_OK/帧字段（wire/version=3 不变）。运行中 PATCH 实际改变 `targetTlsInsecure`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`maxRequestBodyBytes` 任一字段时，按 §8.5 PATCH 步骤先 `update_hot` 再 `close_all_clients()`，由客户端既有重连取得新 AUTH_OK 并重建转发器/编解码上限（≤2s；旧在途请求按断连/不重试终止，重连窗口新请求可能 503 `NO_CLIENT_CONNECTED`）。`compressionLevel`/`heartbeatIntervalSeconds` 仍为连接级且单独变化不断连（K-07/R-95）；`ipWhitelist`/`maxConcurrentRequests`/`name` 不触发重连；`tunnelToken` 已有失效/断开逻辑不变。
- **偏离①最终方案（t63 修复、SE t64 复审通过定稿）——每流硬上界 + 读路径非阻塞**：
  - **SSE 载荷/元数据双硬上界（`SseQueue`）**：`SSE_CHUNK` 不再逐帧分配 `StreamEvent`/`Bytes` 进无界通道，而写入每流连续 `BytesMut` 载荷缓冲 + RLE 帧长度元数据 `VecDeque<SseRun{len:u32,count:u32}>`（8B/段）。上界一：载荷字节 = `outstanding_bytes` ≤ `initialWindow`（1 MiB），超窗即协议错误关闭连接；上界二：RLE 段数硬上限 `MAX_PENDING_SSE_RUNS = 65_536`（元数据 ≤512 KiB），超限按协议错误关闭连接。每流 SSE 待消费内存上界约 **1 MiB 载荷 + 512 KiB 元数据（与事件个数无关）**；1B×1,048,576 帧仅 1 段。消费时按原始帧边界 `split_to(len).freeze()` 零拷贝逐帧交付，**一帧 = 一 chunk = 一次 sse event**；每交付一帧归还等长信用。正常客户端 `send_sse_response` 仅合并**立即可用**的后续目标 Data 帧（`now_or_never`，满 `maxChunkBytes` 或已无立即可用帧即发，不等待定时器/不增加事件延迟；最多 64 轮防自旋），孤立/慢速事件仍立即发送；`sse.events`/`target.sseEvents` 均以实际发送的 `SSE_CHUNK` 帧数计。
  - **普通 `RESPONSE`（Buffered 语义）**：`RESPONSE` 帧/`SSE_HEAD`/终态仍经每流内存 mpsc 交给 `request_inner`/`TunnelChunkStream`；普通响应整包收集，响应体无 1 MiB 窗口承诺、内存与响应体大小同阶（由代理并发/请求体上限等约束）；`RESPONSE` 帧校验并同步入队后立即累计 `pending_credits`，reader 不做任何 await。此路径事件数与响应体大小同阶而非按 1B 帧放大（SSE_CHUNK 是唯一“1MiB 窗口但可按帧产生百万对象”的路径，已由 `SseQueue` 消除）。
  - **读循环绝不等待 writer 队列**：删除 reader 内 `await send_window_update`；`RESPONSE`/SSE 消费只调用 `queue_window_credit`（按流累计到 `pending_credits: Mutex<HashMap<u32,u32>>` + `credit_notify.notify_one()`，纯内存）。writer 在可写时（循环顶部、处理命令前后/`credit_notify` 唤醒）按流合并 `pending_credits` 为一条 `WINDOW_UPDATE` **直接写出**（不经 256 帧有界写队列；`flush_pending_credits` 每次取快照，避免持续入站 RESPONSE 饿死 REQUEST/Heartbeat）。writer 写/编码失败仅记 `tunnel.send` 一次并 `mark_closed`；reader 发现取消令牌后静默退出，不把 writer 关闭/正常取消误记为 `tunnel.receive`。
  - **响应头编码失败映射（F-03 修复）**：客户端 `ResponseFirst`/`SseHead` 编码失败（如目标响应头块 >65,535B）统一为可恢复单流失败：发送 `ABORT(TargetProtocolError, message≤256B)` + `TARGET_RESULT(FailedBeforeHeaders, status=0, error_kind=Protocol, request_bytes, response_bytes=0, duration_ms)`；服务端先记 `target_outcome`（failed/credit）再交付 ABORT，`request_with_ctx` 返回 `TargetProtocol`、代理映射 502，连接与后续请求继续可用。
  - **入队前取消回滚（F-04 修复）**：`StreamEntry.queued` 仅在 `writer_tx.send().await` 成功（REQUEST 已进 writer 队列）后置位；future 在等待入队期间被 Drop（tokio mpsc send 取消安全、REQUEST 未入队）时 `abort_downstream` 对 `!queued && !dispatched` 直接移除 entry，不记 target outcome、不发 ABORT(7)；`queued && !dispatched` 保持 `on_request_written`/ABORT 路径。
  - 本节最终方案已同步 `protocol.md` §8.3（服务端 SseQueue 双硬上界/pending credits 直发/读循环不等待 writer；客户端合并已就绪帧与 RLE 段上限说明）与 WBS WP-05/WP-06；t62 round 1 的 F-01/F-02/F-03/F-04 全部关闭（详见 `wp05-httpx-tunnel-r2.md`）。TSE 独立验证须覆盖 1B×1MiB 窗口（常量长度 RLE 1 段与大量交替长度触发段上限）、writer 阻塞时 reader/心跳/信用补发、超大目标响应头（普通+SSE）、入队前取消、writer 失败仅 tunnel.send 等回归。

---

## 10. 指标、日志、审计与前端支撑

### 10.1 指标注册表（`httpx-metrics::registry`）

- **状态**：`Metrics { enabled: AtomicBool, inner: Arc<MetricsInner> }`；`MetricsInner { instances: RwLock<HashMap<Uuid, InstanceMetrics>>, global? }`。设计为**按实例**维护全部计数（`InstanceMetrics`），全局 `snapshot()` 对各实例求和/合并；`error` 的 `instance: Option<Uuid>` 为 `None` 时记入 `system` 伪实例并在全局 `errorsByCategory` 合并。`instance_state` 信息由 `InstanceManager`/`ProxyRuntime` 通过 `Metrics::set_instance_info(instance, name, state, connected_clients)` 更新，快照 `instances[]` 使用。
- **每实例 `InstanceMetrics`**：原子计数（`AtomicU64`）：
  - 请求：`http.requests, http.blocked, http.requestBytes, http.responseBytes, sse.events, sse.bytes, sse.streams.started, sse.streams.completed, sse.streams.aborted, requests.completed, requests.failed, requests.durationMs, errors`；
  - 隧道：`tunnel.opens, tunnel.closes, tunnel.packetsOut, tunnel.packetsIn, tunnel.bytesOut, tunnel.bytesIn, tunnel.payloadOut, tunnel.payloadIn, tunnel.heartbeatsOut, tunnel.heartbeatsIn` + `packetsOutByType/packetsInByType: [AtomicU64; N]`（N=帧类型数，键含 REQUEST/RESPONSE/SSE_HEAD/SSE_CHUNK/SSE_END/HEARTBEAT/ABORT/TARGET_RESULT/WINDOW_UPDATE；快照至少含前 6 个键，其余附加）；
  - 目标：`target.requests, target.requestBytes, target.responseBytes, target.sseEvents, target.sseBytes, target.failures`；
  - 在途/峰值：`requests.inFlight (AtomicI64), requests.inFlightPeak, target.inFlight, target.inFlightPeak`、`tunnel.active = opens - closes`（或 AtomicI64 维护）；
  - 方法：`RwLock<HashMap<&'static str, AtomicU64>>`（固定 9 个标准方法键 + `OTHER`，避免 map 竞态；在快照初始化时预置所有键为 0）；状态码：`[AtomicU64; 600]`（下游）与 `target.status [AtomicU64; 600]`；错误分类：`RwLock<HashMap<String, u64>>`（固定内置类别 + 动态"其他"上限如 64 个类别防止基数爆炸）；
  - 桶：`BucketCounter`（延迟阈值 `[10,50,100,500,1000,5000]` ms，标签 `10ms,50ms,100ms,500ms,1s,5s,>5s`；大小阈值 `[1024,10240,102400,1048576]` B，标签 `1KB,10KB,100KB,1MB,>1MB`；每桶 count 数组 + sum + max），实例：`latency.server, latency.target, duration.sse, duration.targetSse, size.request, size.response, size.targetResponse`；
  - 速率：`RateWindow`（60 槽/秒，9 个源：`http.requests, http.requestBytes, http.responseBytes, sse.events, sse.bytes, tunnel.bytesOut, tunnel.bytesIn, target.requests, errors`；另保留最近 60 个 `http.requests`、`sse.events` 每秒增量用于 `requestSeries/sseSeries`）；由 `MetricsService` 每 1s 调用 `sample()`；
  - 每周期（`ips/paths`）：`RwLock<PeriodMaps { ips: HashMap<IpAddr, IpUsage>, paths: HashMap<String, PathUsage> }>`；`request_admitted` 时插入/累加（IP 键：`ip` 或 `__overflow__`，条件 `map.len() >= maxIps && !contains`；路径同理 `maxPaths`）；快照时 `take` 换新表（保留最近非空快照用于 `*FromPreviousPeriod`）；限额从 `MetricsService` 当前配置读入（`AtomicU32` 存 max_ips/max_paths/store_top_*）。
- **方法语义**：`request_admitted` → `http.requests+1`、`methods[normalize_method]+1`、`requests.inFlight+1`、peak 更新、per-IP `requests+1`、per-path `requests+1`、`size.request` 在 `request_body_read` 时记录；`request_body_read` → `http.requestBytes += n`、per-IP/path `requestBytes += n`、`size.request.record(n)`；`request_completed` → `requests.completed+1`、状态码分类（下游）+1、`http.responseBytes += n`、per-IP/path `responseBytes += n`、`size.response.record(n)`、`latency.server.record(elapsed_ms)`、`requests.durationMs += elapsed_ms`、`requests.inFlight-1`；`request_failed(instance, status: Option<u16>, category, elapsed)` → `requests.failed+1`、若 `Some(status)` 状态类 +1、`errorsByCategory[category]+1`? **注意**：R-101 规定 `requests.failed` 覆盖代理生成的 405/413/502/503/504 等；`errors`/`errorsByCategory` 仅记录故障类（`target`、`tunnel.*`、`handle.error`、`server.fatal`、`dispatch` 等），普通 4xx 405/413 与并发/无客户端 503 不计 `errors`。因此 `request_failed` 接受 `count_error: Option<&str>` 或分开 `error(category)` 调用（实现约定：`request_failed(..., category)` 只把 category 计入 `errorsByCategory` 当 category 属于故障类集合 `{"target","tunnel.client","tunnel.receive","tunnel.send","tunnel.heartbeat","tunnel.connection","handle.error","dispatch","server.fatal"}`；`"method"`、`"body.too_large"`、`"limit.concurrent"`、`"no_client"`、`"downstream_closed"` 不计入 errors）；`latency.server.record(elapsed)`、`requests.durationMs += elapsed`、`requests.inFlight-1`；`sse_started(instance, status)` → `sse.streams.started+1`、状态类 +1；`sse_event(bytes)` → `sse.events+1`、`sse.bytes+=bytes`、`http.responseBytes+=bytes`、per-IP/path `responseBytes+=bytes`；`sse_completed(elapsed)` → `sse.streams.completed+1`、`duration.sse.record(elapsed)`、`requests.completed+1`、`requests.durationMs+=elapsed`、`requests.inFlight-1`；`sse_aborted(elapsed)` → `sse.streams.aborted+1`、`requests.failed+1`、`latency.server?`（不记 server latency，SSE 时长单列；`requests.inFlight-1`，`errors` 不因下游断开而增加）；`tunnel_opened/closed` 更新 opens/closes/active；`tunnel_frame_out/in` 更新分类型与总量、payloadOut/In、心跳计数（HEARTBEAT 帧 payload 0）；`tunnel_wire_out/in` 由 `zstd_stream` 包装的底层 TLS 读/写调用；`target_dispatched(instance, req_bytes)` → `target.requests+1`、`target.requestBytes += req_bytes`、`target.inFlight`（+1 于 dispatch，-1 于 outcome）；`target_outcome(&TargetOutcome)` → 依 `TargetResultMsg`：status>0 时 target 状态类 +1；outcome completed/sse_completed：`target.responseBytes += response_bytes`、`size.targetResponse.record`；`latency.target`/`duration.targetSse` 记录 `duration_ms`；`target.sseEvents += sse_events`? **注意与 sse.events 区别**：`target.sseEvents` = 客户端发出的 SSE_CHUNK 数（`TargetResultMsg.sse_events`），`target.sseBytes += sse_bytes`；outcome failed/aborted → `target.failures+1`、`errors` +1（`target` 类）；outcome cancelled（下游主动取消）→ 不计 `target.failures`、不计 errors（`requests.failed` 已在 SSE aborted 统计）；`target.inFlight-1`。`error(category)` 通用错误累加（`errors+1`, `errorsByCategory[category]+1`）。
  - `target.sseEvents` 与 `sse.events` 都按 SSE_CHUNK 帧数；正常 SSE 二者相等（客户端发出帧=服务端写出帧）。
- **路径规范化**（`normalize_path`，放 `httpx-types` 或 `httpx-metrics`，供 proxy 埋点调用）：空→`/`；按 `/` 分段：段全为 ASCII 数字（非空且无控制字符）→ `#`；其他段内含 `<0x20` 或 `0x7F` → 替换为 `?`；总长截断 128 字符（按段边界/字符边界实现，截断即可）；查询串不参与；`%` 编码保留原样。方法规范化：`GET, POST, PUT, DELETE, PATCH, HEAD, OPTIONS, TRACE, CONNECT` 原样（大写）；否则 `OTHER`。验收示例：`/users/123→/users/#`、`/users/abc` 不变、`/items/42→/items/#`。
- **方法/状态码初始化**：快照输出所有标准方法键（未出现为 0）；状态类 `1xx…5xx` 与 `target.1xx…target.5xx` 始终存在（值可为 0）。

- **归属令牌与调用方约定（v1.1，2026-12-21 t41/t42 强制）**：`request_admitted(instance, &RequestMeta) -> RequestCtx` 返回每请求令牌（`Clone`、字段私有、手写 Debug 不含 IP/path 文本；`instance_id()`/`is_tracked()`）；调用方必须保存并在 `request_body_read_ctx`、`request_completed_ctx`、`request_failed_ctx`、`sse_event_ctx`、`sse_completed_ctx`、`sse_aborted_ctx`、`target_outcome_ctx` 传入该令牌，使 per-IP/per-path requestBytes/responseBytes/errors/inFlight 精确归属本请求（并发交错完成不依赖 LIFO）。终态（completed/failed/sse_completed/sse_aborted）对同一令牌只调用一次；`target_outcome_ctx` 在终态前调用，Failed/Aborted 会按 tracked ctx 记全局+per-IP/path errors 并登记 credit，随后的 `request_failed_ctx("target")`/`sse_aborted_ctx` 按 request_id 消费/清理，不重复计错。跨快照周期完成时按令牌键在当前周期重新插入 IP/path 行（requests=0，累加 bytes/errors，in_flight saturating）；同键跨周期并发 inFlight 的近似边界见 review 记录（不阻断）。禁用时 `request_admitted` 返回 `is_tracked()==false`（不计数/不建状态），其 `*_ctx` 永远 no-op，调用方应跳过该请求关联的无令牌事件（`target_dispatched`/`sse_started`/`tunnel_opened` 等）并按 `is_tracked()`/`is_enabled()` 决定。旧无令牌签名（`request_body_read`/`request_completed`/`request_failed`/`sse_event`/`sse_completed`/`sse_aborted`/`target_outcome`）仅保留单请求顺序/单并发 LIFO 兼容，**不得用于多并发或热禁用切换**。WP-05/06/07 须使用 `*_ctx` 接口。

### 10.2 `MetricsService` 调度与快照（`httpx-metrics::service`）

- 启动：`MetricsService::start(config_provider, metrics_db_path, cancel)`：
  1. 打开 SQLite store（建表/视图；失败 → `writeFailures+1`、日志 error，不阻止服务启动；后续周期重试连接）。
  2. 创建初始 `SnapshotSet`（全局+当前实例的零值快照，`ts = now`，`intervalSeconds` 当前值，`enabled=true`），存入 `RwLock<SnapshotSet>`；`GET /api/metrics/snapshot` 立即可返回完整字段。
  3. 启动 `sampler` 任务（每 1s 调 `metrics.sample()`）。
  4. 启动 `reporter` 任务：循环等待 `next_tick = last + interval`（`tokio::select!` 睡到 next_tick / 配置变更 notify / cancel）；读取当前配置（enabled/interval/limits）；若 disabled → 更新 latest 的 `enabled=false`（`{"enabled":false,"ts":now}` 视图）；跳过采样汇总；若 enabled：调用 `metrics.build_snapshots()`（全局 + 每实例：totals、deltas、rates、trends（查询 store 最近 1m/10m/1h/24h delta 和，可缓存降低 DB 压力）、requestSeries/sseSeries、gauges、gaugePeaks（读后清零）、methods、statusClasses、errorsByCategory、buckets、tunnel、ips/paths（take 或沿用）、instances[]、process、storage）→ 写 `latest` → 构造 `Vec<InstanceSnapshotRow>` 非阻塞 `store.try_enqueue(snapshots)`（队列 64；满 → `dropped+=1`）；更新 next_tick。首次 tick 在 `interval` 后；期间 latest 保持零值/上一周期值。
  - 配置变更：`notify_config_changed()` 唤醒 reporter；禁用 → ≤2s 生效（下一 tick 或立即处理 notify：reporter 收到 notify 后刷新 enabled 状态并重算 next_tick：`metricsEnabled=false` 立即置 latest disabled；`interval` 改变从当前时刻按新周期排下一次）。
  - 采样/汇总失败：捕获错误，日志 warn，不使任务退出。
  - 关闭：取消 reporter/sampler → 最后一次快照入队 → `store.close()`（排空队列写库 → drop 连接）→ join。
- **快照过滤**：`latest: SnapshotSet { enabled, ts, interval_seconds, uptime_seconds(process), global: Snapshot, per_instance: HashMap<Uuid, Snapshot>, instances_meta: Vec<InstanceMeta{id,name,state,connected_clients}> }`；`GET /api/metrics/snapshot?instanceId=`：无参数 → 返回 global（其 `instances[]` 列出全部实例摘要，`totals` 等为全局）；有参数 → 返回该实例 per_instance 快照（`instances[]` 仅含该实例；`process/storage/uptimeSeconds` 仍进程级；`ts/intervalSeconds` 相同）。`enabled=false` → `{"enabled":false,"ts":now}`。
- **`storage`**：`{queueSize, written, dropped, lastWriteMs, writeFailures, dbPath}`：`written` 以"成功写入数据库的实例快照批次数（每个实例每周期 1）"计；`lastWriteMs` 最近一批（事务）写入耗时；`dbPath` = 规范化 `<dataDir>/metrics/metrics.db`。
- **`process`**：`uptimeSeconds` 进程启动至今；`rssBytes` 读当前进程常驻内存（Windows 可用 `GetProcessMemoryInfo`/`sysinfo` crate；Linux `/proc/self/statm`；允许用 `sysinfo` crate，选型属 WP-04）；`cpuPercent` 进程 CPU（可为 0.0，按采样间隔计算）；`threads` 进程线程数（`sysinfo`/`/proc/self/status`；≥1）。
- **`rates`**：`rate(name, seconds) = 最近 min(seconds, filled) 个 1s 槽增量之和 / 窗口数`；`@1s/@10s/@1m`。`requestSeries`/`sseSeries`：最多 60 个（旧→新）。
- **`trends`**：`store.trend_totals(since, None|Some(instance))` 返回 `name → sum(value)`（kind='delta'）；组装 `"<name>@1m|@10m|@1h|@24h"`；DB 无数据时缺省 0（键始终存在，值 0）。

- **禁用/恢复与结构状态（v1.1，2026-12-21 t41/t42）**：`metricsEnabled=false` 时新接纳请求不采集（untracked 令牌，`*_ctx` no-op；不调用无令牌埋点）；禁用前已接纳的 tracked 请求在禁用期间终态（completed/failed/sse_completed/sse_aborted/target_outcome）仍执行结构性回收：递减每实例/全局 `requests.inFlight`、`target.inFlight`、从 active 移除令牌、清理 target credit、per-IP/path `inFlight` saturating 递减；不增加 completed/failed/status/bucket/latency/errors/target 结果/bytes 等采集项。`tunnel_closed` 在禁用时仅对已存在且 `closes < opens` 的已打开隧道递增 `tunnel.closes`（`increment_below` CAS；禁用期唯一可增长的 totals 例外，用于让 `tunnel.active` 在 re-enable 后归零）；禁用期从未计入 opens 的连接/重复 close 不增。`gaugePeaks` 仍只在 `build_snapshots` 读取并重置，禁用本身不清空。`set_enabled(true)` 后 gauge 立即反映真实在途，无需清零累计计数；`metricsEnabled=false` 立即切 latest 为简化体（≤2s），`false→true` 当前仅置 latest.enabled=true 并重排 `next_tick=now+interval`（新快照在下一 tick 发布；PM/TSE 待确认此既有语义，见 t38/t42 review 观察）。`notify_config_changed` 的 enabled/interval/limits/retention 应用规则同 §10.2 正文。

### 10.3 SQLite 存储（`httpx-metrics::store`）

**路径**：`<dataDir>/metrics/metrics.db`；父目录自动创建；WAL、`synchronous=NORMAL`、`busy_timeout=5000`。**写线程**：独立 `std::thread`（或 `spawn_blocking` 常驻），有界 `std::sync::mpsc::sync_channel(64)`；reporter 用 `try_send`，满则 `dropped+=1`。每批最多 16 个实例快照，一个事务；失败 rollback、`writeFailures+=1`、日志 error、关闭重连（下批重试）。保留期清理：写线程每小时（`now - last_retention >= 3600`）删除四表 `ts < now - retentionDays*86400`（`metricsRetentionDays` 由 `AtomicU16` 提供，热更新生效）。

**Schema（精确 DDL，实现照此；允许追加列/索引）**：
```sql
CREATE TABLE IF NOT EXISTS metric_samples(
  ts INTEGER NOT NULL, role TEXT NOT NULL, kind TEXT NOT NULL,
  name TEXT NOT NULL, dim TEXT, value REAL NOT NULL, instance_id TEXT);
CREATE INDEX IF NOT EXISTS idx_metric_samples_name_ts ON metric_samples(name, ts);
CREATE INDEX IF NOT EXISTS idx_metric_samples_ts ON metric_samples(ts);
CREATE INDEX IF NOT EXISTS idx_metric_samples_kind_ts ON metric_samples(kind, ts);
CREATE INDEX IF NOT EXISTS idx_metric_samples_instance_kind_ts ON metric_samples(instance_id, kind, ts);

CREATE TABLE IF NOT EXISTS ip_usage(
  ts INTEGER NOT NULL, role TEXT NOT NULL, ip TEXT NOT NULL,
  requests INTEGER NOT NULL, blocked INTEGER NOT NULL,
  request_bytes INTEGER NOT NULL, response_bytes INTEGER NOT NULL,
  errors INTEGER NOT NULL, in_flight INTEGER NOT NULL,
  PRIMARY KEY(ts, role, ip));
CREATE TABLE IF NOT EXISTS path_usage(
  ts INTEGER NOT NULL, role TEXT NOT NULL, path TEXT NOT NULL,
  requests INTEGER NOT NULL, request_bytes INTEGER NOT NULL,
  response_bytes INTEGER NOT NULL, errors INTEGER NOT NULL,
  PRIMARY KEY(ts, role, path));
CREATE TABLE IF NOT EXISTS error_stats(
  ts INTEGER NOT NULL, role TEXT NOT NULL, category TEXT NOT NULL, count INTEGER NOT NULL,
  PRIMARY KEY(ts, role, category));

CREATE VIEW IF NOT EXISTS v_requests_10s AS
  SELECT ts, role, value AS requests FROM metric_samples
  WHERE kind='delta' AND name='http.requests';
CREATE VIEW IF NOT EXISTS v_requests_1m AS
  SELECT ts / 60 * 60 AS bucket, role, SUM(value) AS requests
  FROM metric_samples WHERE kind='delta' AND name='http.requests'
  GROUP BY bucket, role;
CREATE VIEW IF NOT EXISTS v_metric_1m AS
  SELECT ts / 60 * 60 AS bucket, role, name, SUM(value) AS value
  FROM metric_samples WHERE kind='delta'
  GROUP BY bucket, role, name;
```
> 说明：`ip_usage/path_usage/error_stats` 保持 origin 主键（不含 `instance_id`），写**全局聚合行**（把各实例当周期快照合并后写入；`role='server'`）；`metric_samples` 每行由某实例快照写入，`instance_id = 实例 UUID 文本`（系统级可选 `NULL`）；`role='server'`。`ip_usage/path_usage` 沿用上一周期快照（`FromPreviousPeriod=true`）时不重复写；`error_stats` 各周期按 `errorsByCategory` 写入非零项。

**写库内容**（每实例每周期）：
- `kind='delta'`：`deltas` 全部键（至少 requirements 列出的 16 项）非零行；`dim=NULL`；
- `kind='gauge'`：`gauges` 全部键（非零）与 `tunnel.active` 等；`dim=NULL`；
- `kind='gaugePeak'`：`gaugePeaks` 非零行（读后清零，故下周期多为 0 不写）；
- `kind='rate'`：`rates` 中非零项：`name = "<name>"`，`dim = "1s"|"10s"|"1m"`；
- `kind='bucket'`：各桶计数非零项：`name = "<prefix>"`（如 `latency.server`、`size.request`），`dim = "<bucket label>"`（如 `10ms`、`>5s`、`total`）；
- `kind='count'`：`http.method` 各方法计数非零（name=`http.method`, dim=方法）；`http.statusClass`（name=`http.statusClass`, dim=`2xx`/`target.2xx`）；`tunnel.packetsOut`/`tunnel.packetsIn`（dim=帧类型名，值非零）；`errors` 分类另写 `error_stats`（不重复写 count 行亦可；固定：error_stats 写分类计数，metric_samples 不再写 error count）。
- 所有 `value == 0` 的行跳过；**禁止写 `kind='total'`**；`tunnel.packetsOut/In` 的 delta 与 count 按类型/总量区分，避免 key 冲突（固定：`tunnel.packetsOut` delta 为总帧数；分类型只在 `kind='count'` 且 name 为 `tunnel.packetsOut`/`tunnel.packetsIn`，`dim`=类型名）。
- `ip_usage` 行：每 IP `{requests, blocked, requestBytes, responseBytes, errors, inFlight}`，合并所有实例后取 Top `metricsStoreTopIps` + `__overflow__`；`path_usage` 同理 `metricsStoreTopPaths`；`error_stats` 每分类。

**查询**：
- `trend_totals(since, instance: Option<Uuid>) -> HashMap<String,i64>`：`SELECT name, SUM(value) FROM metric_samples WHERE kind='delta' AND ts>=? [AND instance_id=?] GROUP BY name`（role='server' 固定或不过滤）；用只读连接（`Mutex<Connection>` 或每次打开）；失败返回空并日志 debug（不阻塞 reporter）。
- `history(metric, range, instance)`：`1m` → 原始样本 `SELECT ts, SUM(value) value FROM metric_samples WHERE kind='delta' AND name=? AND ts>=? [AND instance_id=?] GROUP BY ts ORDER BY ts`，`stepSeconds = 当前汇总周期`（若周期在窗口内变化，用当前值；可接受）；`10m/1h/24h` → `SELECT ts/60*60 AS bucket, SUM(value) FROM ... GROUP BY bucket ORDER BY bucket`，`stepSeconds=60`；窗口 `since = now - {60,600,3600,86400}`。未知 metric → 422；`instanceId` 不存在 → 404（先查实例管理器）。`points` 升序；无数据 `[]`。
- `trends`（report 内）可用每窗口查询 5 个指标（或一次 `GROUP BY name`）。

- **统计口径（v1.1，2026-12-21 t41/t42 定稿）**：`storage.written` 只统计成功提交的真实实例快照数（`instance_id IS NOT NULL`，每实例每周期计 1）；`system` 伪实例行（`instance_id=NULL`，仍写库）与仅全局 usage 行的事务不计入 `written`。`storage.lastWriteMs` 是最近成功提交的单个写事务/chunk 的耗时毫秒数：>16 快照分批时取最后一个成功提交的 chunk；失败 chunk/整批失败不覆盖（保持上一次成功值）；所有零值行跳过、不写 `kind='total'` 等 §10.3 写库内容规则不变。分批（≤16 快照/chunk）为多个事务，非整批原子；部分 chunk 失败时已提交 chunk 的 `written` 如实累计且 `writeFailures+1`（全局 usage 行随首个 chunk 写入）。`metricsMaxIps`/`metricsMaxPaths`/`metricsStoreTop*` 由 `configure_limits` 热更新（新插入/下次快照起生效）；保留期清理 `cleanup_expired` 直连四表 `ts < now - retention_days*86400`。

### 10.4 日志与审计存储实现

- **日志（`logging/`）**：
  - 初始化：`tracing_subscriber::registry().with(fmt_layer_stdout).with(jsonl_file_layer).with(EnvFilter/LevelFilter 由 reload handle 控制)`；`reload::Handle<LevelFilter>` 存 `AppState`。启动早期用临时 stderr subscriber，随后 `tracing::subscriber::set_global_default`；日志 writer 采用专用阻塞线程 + 有界通道（如 8192 条；满则丢弃并计数/告警，不阻塞业务；但关键路径日志量低，正常不会满）；`JsonlFileLayer` 将事件（`ts`、`level`、`module=target`、`message`、可选 `instanceId/requestId/clientId`）序列化单行写 `<dataDir>/logs/server.log`；flush 每条后立即可见（同一 File 缓冲 flush）。
  - 轮转：写前检查当前文件大小 ≥16 MiB → rename `server.log` → `server.log.1`（已有则依次后移，最多保留 10 个轮转文件；超过删除最旧）；`logRetentionDays` 清理任务（启动+每小时）删除修改时间早于 `now - days` 的轮转/历史日志（当前文件不删）。`<dataDir>/logs/` 下文件 UTF-8 JSONL。
  - 查询：`LogStore::query(LogQuery{limit,cursor,level,q,instance_id,from,to})`：以模块内内存环形缓冲（启动时从日志文件尾部加载最近 N=20,000 条）为主；若请求翻页超出缓冲，回退读文件（从最新轮转向旧扫描）；结果按 `(ts, seq)` 倒序（seq 为进程内单调写入序号或文件行号）；`level` 过滤为最低级别（trace<debug<info<warn<error）；`q` 大小写不敏感匹配 `message` 或 `module`；`instanceId` 精确（缺失字段视为不匹配）；`from/to` 闭区间 UTC；`limit` 默认 100 最大 500（非法 422）；cursor 为最后一条的（文件代次 + 行号/或 ts+seq）base64url；`nextCursor=null` 表示结束。为满足"≤2s 可查"（R-113），关键日志在写入后入内存缓冲同步完成（写文件可异步但需在同周期内 flush；推荐同步写文件+入缓冲，日志量小）。
  - 日志级别：`logLevel` 热更新 reload `LevelFilter`：全局（含文件层）只接收 ≥级别事件；历史已写保留；`level` API 过滤是在已记录事件上取最低级别。默认 `info`。
  - **脱敏**：`redact` 辅助；业务代码约定永不把秘密放入 `tracing` 字段：登录只记录 ip/username/failedCount；不记录口令/请求体/`Authorization`/`Cookie`/query 值；隧道日志只记录 token 指纹（`sha256(token)` 前 8 hex）或 `client_id`；配置更新只记录字段名；错误信息不含秘密。访问日志字段：`instance_id, method, path(无 query), status, duration_ms, bytes, client_ip`（target `"proxy"`/`"access"`），被白名单拦截的请求也记录（status=403, blocked=true）。`GET /api/logs` 返回前可再过一遍 redact 防御性兜底。
- **审计（§6.5）**：`AuditStore` 文件 `<dataDir>/audit/audit.jsonl`（JSONL，每行一个事件；`ts` UTC RFC3339 毫秒；`detail` 为对象）。启动读取全部行到内存 `Vec<AuditEvent>`，`next_id = max(id)+1`（空则 1）。保留期与查询见 §6.5。查询 `q`：对 `action/target/actor/detail` 的 JSON 文本做大小写不敏感子串匹配（`detail` 序列化后）；`action` 未知 → 422；`result` 非枚举 → 422；`from/to` 解析失败 → 422；`limit` 非法 → 422。分页 cursor 为最后一条 `id` 的 base64url。

### 10.5 前端架构（`web/`，Next.js 16 App Router）

- **技术**：Next.js 16.x（App Router）、React 19、TypeScript 5；`next.config.ts`：`output: 'export'`、`images: { unoptimized: true }`、`trailingSlash: false`、`reactStrictMode: true`；`package.json` 脚本：`dev`、`build`（`next build`）、`start` 不用于生产、`typecheck`（`tsc --noEmit`）、`lint`（可选）。无外网字体/CDN/脚本；全局 CSS（`globals.css`）+ CSS 变量；系统字体栈；无 UI 组件库/图表库依赖（手写组件与 SVG 图表），仅 `next`/`react`/`react-dom`/`typescript`/`@types/*` 为必需依赖。
- **路由（静态导出）**：
  - `src/app/layout.tsx`（根布局、`<html lang="zh-CN">`、元数据、AuthProvider）。
  - `src/app/login/page.tsx`（登录页；不带 AppShell）。
  - `src/app/(app)/layout.tsx`（客户端 `AppShell`：首次挂载与路径变化时 `GET /api/auth/session`；401 → `router.replace('/login')`；已登录渲染侧边导航 + 顶栏 + 子页；导航项：总览 `/`、实例 `/instances`、配置 `/config`、指标 `/metrics`、日志 `/logs`、审计 `/audit`、封禁 `/bans`；顶栏 `admin` 与"退出登录"）。
  - `(app)/page.tsx` 总览；`(app)/instances/page.tsx`（列表 + 新建/编辑抽屉或模态 + 令牌面板；不使用动态路由段，实例详情用本地 state/`?id=` 查询参数可选）；`(app)/config/page.tsx`；`(app)/metrics/page.tsx`；`(app)/logs/page.tsx`；`(app)/audit/page.tsx`；`(app)/bans/page.tsx`。
  - 静态导出产物：`web/out/{index.html,login.html? 或 login/index.html, _next/static/...}`；Rust 静态处理器对任何未命中路径回退 `index.html`，客户端路由接管；`/login` 直接访问：若导出未生成 `login/index.html`，Rust 回退 index.html 后由 App Router 客户端解析路径为 `/login`（需验证；若 Next 导出生成 `login.html`，Rust 静态处理器可加 `path.html` 回退规则——实现二选一并由 frontend 与 backend-control 在联调确认；`api-contract` 无关）。
- **数据层**：`src/lib/api.ts`：`apiFetch<T>(path, { method, body, csrfToken? })`：相对路径 `fetch(path, { credentials: 'same-origin', headers: { 'Content-Type': 'application/json', ...(csrfToken ? {'X-CSRF-Token': csrfToken} : {}) }, body: JSON.stringify(body) })`；非 2xx 解析 `{"error":{...}}` 抛出 `ApiClientError{status, code, message, details, raw}`；401 → 触发全局认证失效回调（清除 AuthContext 状态、跳 `/login`）；网络错误/5xx → 抛可读错误。`AuthContext`：`{ user, csrfToken, expiresAt, loading, login(), logout(), refreshSession() }`；`csrfToken` 只存内存（不写 localStorage/sessionStorage/IndexedDB/URL）；登录页调 `login()` → 成功后 `router.replace('/')`；`AppShell` 挂载时 `refreshSession()`；退出调 `POST /api/auth/logout`（带 CSRF）→ 清状态 → `/login`。
- **轮询与刷新**：`usePolling<T>(fn, deps, intervalMs=5000, {enabled})`：挂载立即执行、`setInterval` 轮询、页面隐藏时暂停（可选）、卸载/依赖变化清理、并发防重入（in-flight 标志）；每次手动"刷新"按钮调用同一 `reload()`。各页：总览/实例/指标/日志/审计/封禁默认 `5000ms` 自动刷新 + 手动刷新按钮；配置页不轮询（保存/重载时刷新）。操作成功后立即调用 `reload()`/更新本地状态。轮询失败显示非阻塞错误条（保持上次数据，若 401 则跳登录）。
- **页面与组件**（验收对应见 `requirements.md` R-125…R-136；视觉/交互点）：
  - 登录页：`<form>`、`label` 用户名/密码、`type=password`、登录按钮 disabled during submit；错误区：401 显示"用户名或密码错误" + 剩余次数；429 显示"登录失败次数过多…已临时封禁"或"已永久封禁"，并用服务端 `ban.retryAfterSeconds`/`lockedUntil` 做本地倒计时（到期后可重试；不自动重试提交）；空字段前端拦截（不发请求）。成功后跳转。页面/JS 不含默认口令。
  - 总览：统计卡片（实例总数/运行中/在线客户端/运行时长/请求速率或总数/错误数）；实例简表（名称、端口、状态徽标、连接数、lastError）与快捷启动/停止（调用 API、按钮 loading、失败显示错误条）；数据来自 `/api/instances` + `/api/metrics/snapshot`。
  - 实例：表格列（名称、ID 短显示+复制、代理端口、隧道端口、目标、状态、在线客户端、操作）；"新建实例"打开 `InstanceForm`（全部 15 可配置字段：name/proxyPort/tunnelPort/targetScheme(select)/targetHost/targetPort/ipWhitelist(textarea 每行或逗号分隔)/compressionLevel(number)/tunnelToken(可留空自动生成)/maxRequestBodyBytes/maxConcurrentRequests/heartbeatIntervalSeconds/targetConnectTimeoutMs/targetResponseHeaderTimeoutMs/targetTlsInsecure(switch/checkbox)；客户端提交规范化后的数组与数字；默认值预填）；编辑（运行中结构字段禁用并提示"需先停止实例"；热字段可保存；服务端 409/422 错误映射到字段/全局提示）；启停/删除（确认对话框；仅停止可删）、令牌面板（完整等宽显示、复制按钮、客户端命令示例、重新生成二次确认）；操作后刷新列表。
  - 配置：按四分区（管理入口与 TLS / 会话 / 日志与审计 / 指标）渲染 15 个可写字段控件 + 4 个只读项；每项：中文标签、说明/范围、生效方式徽标（热生效/重启生效）、`pendingRestart` 时"待重启生效"徽标；底部"保存修改"提交**有变化字段**（或全量）PATCH；成功/失败提示与字段错误；只读项无输入控件。表单初值来自 `GET /api/config`（`values`）；`effective` 可用于显示当前实际生效值（例如重启生效项被修改后显示"当前生效：旧值"）。
  - 指标：顶部实例下拉（全部实例 + 实例列表）+ 刷新/自动刷新 + 最近更新时间/`intervalSeconds` + 禁用提示；分区卡片/表格：概览（请求总数、QPS 等）、请求（方法、状态类、拦截、请求/响应字节、最近 60s 迷你图 `requestSeries`）、趋势（`http.requests/http.requestBytes/http.responseBytes/sse.events/errors` 的 1m/10m/1h/24h 数值 + 可切换指标的历史走势 SVG 折线/柱状，来自 `trends` 与 `/api/metrics/history`）、延迟（服务端/目标/SSE 分桶与平均/最大）、SSE（流/事件/字节/速率/迷你图）、隧道（帧出/入按类型、线上字节/原始字节/压缩率、压缩参数 level/window、心跳、连接、队列）、IP TOP 表、路径 TOP 表、错误分类、运行时（uptime/CPU/RSS/线程）、存储（队列/已写/丢弃/最后写入耗时/失败/路径）；字节格式化工具（B/KB/MB/GB）、速率 /s、耗时 ms/s；无数据 0/空态；`enabled=false` 显示"指标已关闭"。
  - 日志：表列时间（本地化）、级别徽标、模块、实例、内容；筛选：级别下拉（全部=最低 trace + trace/debug/info/warn/error）、关键字输入（防抖/回车或按钮）、实例下拉、刷新；"加载更多"（cursor）；默认最新在上；空态"暂无日志"；错误条。
  - 审计：表列时间、操作者、来源 IP、动作（中文映射 + 原始 action 可显示）、对象、结果徽标（成功/失败/拒绝）、详情（展开/行内摘要，点击查看 JSON）；筛选：动作下拉（固定 action 列表 + 全部）、结果下拉、关键字、刷新；"加载更多"；无编辑/删除控件。
  - 封禁：说明文案（外部修改 bans.json 自动热加载）、表列 IP、累计失败次数、状态（计数中/1 分钟封禁中/10 分钟封禁中/永久封禁/已到期）、封禁到期（本地时间）/剩余、更新时间；刷新；空态。
  - 通用：`StatusBadge`、`ErrorBanner`、`EmptyState`、`Spinner/Loading`、`Toast`（成功/失败提示）、`ConfirmDialog`、`CopyButton`（navigator.clipboard 失败降级提示）、`Sparkline`/`TrendChart`（SVG，无外部库）、`format.ts`（bytes、ms、本地时间、相对剩余时间、方法/状态/动作中文映射）。
- **可访问性**：所有表单控件 `<label htmlFor>` 或包裹 label；按钮有可读文本；模态焦点管理/Esc 关闭；颜色对比足够；键盘可完成登录、创建实例、启停、保存配置、退出。
- **构建与环境**：`web/README.md`（或根 README 章节）说明 Node ≥20.9（实测 v24.13.0）、`npm ci`（可用 `npm install` 生成 lock 后 `npm ci`）、`npm run build`、`npm run typecheck`；产物目录 `out`（工作目录 `web/` 下）。Rust 默认 `staticDir=<cwd>/web/out`：文档要求从 `new/` 根目录启动服务端（或显式 `--static-dir web/out`）。
- **前端不做的**：不直接访问实例代理/隧道端口；不存口令/token 于浏览器持久化存储；不做 WebSocket/SSE 订阅；不引外部资源；登录页不展示任何业务数据。

---

## 11. 安全设计

### 11.1 传输与证书
- 管理入口、实例 `proxyPort`、实例 `tunnelPort` 全部强制 TLS（rustls；min TLS1.2、max TLS1.3；禁用弱协议/套件由 rustls 默认安全策略保证）。管理/代理/隧道端口收到明文 HTTP 时不会返回 HTTP 响应（TLS 握手失败/关闭连接）。
- 证书来源与校验见 K-05；自签私钥文件权限：Unix `0600`（如可设置），Windows 依赖 `dataDir` ACL；私钥不经 API/日志返回；`tlsCertFile/tlsKeyFile` 仅保存路径。启动时校验证书与私钥匹配（rustls `with_single_cert` 失败即报错）。
- 客户端对隧道服务端默认校验证书链（系统根或 `--tls-ca` 指定的锚）+ 主机名（`--server-host`）；`--insecure` 显式危险选项并告警；证书校验失败退出码 3 不重试（避免对错误主机反复尝试）。目标 HTTPS 默认校验系统根 + 主机名（`targetHost`）；`targetTlsInsecure=true` 仅影响该实例目标 TLS。
- 不做 mTLS（R-158 后续）；代理入口无客户端证书要求；IP 白名单是代理入口主访问控制；隧道入口仅令牌 + TLS。

### 11.2 认证、会话、CSRF
见 §6.3/§6.4；要点：单管理员固定账号；Argon2id PHC 常量哈希；登录失败统一提示；按 TCP 源 IP（不信 XFF）计数；锁定期间不校验、不计数、不延长；成功清零；封禁触发失效该 IP 所有会话；会话内存表 + HttpOnly/Secure/SameSite=Strict；CSRF 头绑定会话；认证先于 CSRF；登录接口为本机唯一免 CSRF 的状态变更端点；管理 API 对未知 `/api/*` 未认证返回 401，避免路由枚举泄露。

### 11.3 防开放代理/请求走私/SSRF
- 转发目标唯一来自实例配置；绝对形式 URI 仅取 path+query（`http::Uri` 解析或原始字符串切分：`scheme://authority` 之后的部分），Host 头重写；`X-Forwarded-*` 不采信不添加；`CONNECT`/未知方法 405；`Upgrade` 头被剥离，不做协议升级；不跟随目标重定向（hyper 不自动跟随）。
- 入口依赖 hyper 严格 HTTP/1.1 解析（拒绝歧义 `Content-Length`+`Transfer-Encoding`、重复冲突 CL 等）；请求体完整缓冲后再转发；头部大小上限使用 hyper 默认（可配置为 64 KiB / 100 headers；超出 → 431/400）。
- 白名单按 TCP peer IP（非 XFF）；规范化 IPv4-mapped 地址；CIDR 匹配使用 `ipnet`。

### 11.4 协议与资源健壮性
- 帧长度在读取 payload 前按类型上限校验（`protocol.md` §4 表）：预认证 `CLIENT_HELLO ≤512`、`SERVER_AUTH_OK ≤1024`、`SERVER_REJECT ≤512`；认证后 `REQUEST ≤ maxRequestBodyBytes + 256 KiB`（来自 AUTH_OK，硬上限 1 GiB+256 KiB）、`RESPONSE` 首帧 ≤192 KiB / 后续 ≤64 KiB、`SSE_HEAD ≤128 KiB`、`SSE_CHUNK ≤64 KiB`、`ABORT ≤259 B`、`TARGET_RESULT=40 B`、`WINDOW_UPDATE=4 B`、`HEARTBEAT=0 B`；超限/未知类型/保留 flags 非零/非法 UTF-8/长度不匹配 → 协议错误关闭隧道（计入错误分类，不 panic）。
- 预认证阶段：10s 超时、帧长 ≤1024、连接即关闭；单连接最多一次 `CLIENT_HELLO`；认证失败发 `SERVER_REJECT` 后关闭；错误令牌比较使用常量时间比较（`subtle` 或手写等长比较）。
- 并发上限/请求体上限/超时/白名单/信用窗口/有界队列共同限制内存与资源；`maxConcurrentRequests` 拒绝快速 503；`metrics` 队列满丢弃不阻塞业务；日志 writer 队列满丢弃计数。
- 错误响应不含堆栈/路径/令牌；500 通用错误。

### 11.5 秘密与脱敏清单
| 秘密 | 存储 | 允许出现 | 禁止出现 |
|---|---|---|---|
| 管理口令 | 仅 Argon2id PHC 常量（源码/二进制）；不落盘明文 | 无 | 配置/日志/审计/指标/静态产物/错误体（测试脚本与需求文档除外） |
| 会话 ID | 内存 | Cookie（HttpOnly） | URL/响应体/日志/审计/API 输出 |
| CSRF token | 内存会话；登录/session 响应返回 | 登录/session JSON；请求头 | 持久化存储/日志/审计/URL |
| tunnelToken | `instances.json`（明文，需用于认证/展示）；实例 API 返回 | 需登录的实例 API；客户端 `--token`/env；AUTH 握手 | 日志/审计/指标/静态产物/代理错误/URL（前端仅登录后内存展示） |
| 目标 Authorization/Cookie/请求体 | 仅内存透传 | 发往目标 | 服务端日志/审计/指标/持久化（`docs/config.md` 备份提示 `instances.json` 含令牌） |
| TLS 私钥 | 运维 PEM 或 `<dataDir>/tls/self-signed.key` | 加载至内存 | API/日志/静态/审计 |

- `--token` CLI 会出现在进程列表，文档推荐使用环境变量 `HTTPPROXY_TUNNEL_TOKEN`；客户端日志只输出脱敏指纹（如 sha256 前 8 位 hex）或 `***`。
- 日志/审计脱敏为防御性实现：业务代码不传敏感字段 + 输出前 `redact` 兜底（不记录 `password` 字段、`authorization`/`cookie`/`set-cookie` 头值、URL query 值、`token` 类字段全文）。

### 11.6 默认管理员口令风险与处置（Q-05）
- **风险**：`admin/Liang12123` 为公开的固定默认凭据；管理入口公网可达；首版无改密/多用户/验证码/MFA。攻击者可对登录端点进行口令猜测（受按 IP 递增封禁限制：单 IP 最多 4 次自由尝试，之后进入 1 分钟/10 分钟/永久封禁；但分布式多 IP 仍可能尝试弱口令）。
- **首版强制缓解**：默认口令足够随机（12 字符混合大小写数字）；登录按 IP 递增封禁 + 锁定期拒绝正确口令（R-20…R-33）；管理员会话 Cookie Secure/HttpOnly/SameSite/CSRF；口令不落盘不泄露；HTTPS 强制；登录失败/封禁审计可追踪；管理入口默认仅暴露必要端口由部署方控制。
- **部署建议（写入 README 与验收报告风险项）**：正式公网部署应由部署方在防火墙/安全组/前置反向代理限制管理入口来源 IP 或改用内网/专线访问；首版验收后优先排期 R-149（改密/多用户/验证码/MFA）；如仅内部使用，建议管理入口不对全网开放。
- **用户若在开工前否决固定口令**：按 requirements §8 走 CR，新增改密/凭据存储需求，本架构的 `AdminCredentialProvider` 抽象点（PHC 常量 → 可替换存储）可扩展。

### 11.7 供应链与构建
- `Cargo.lock` 与 `web/package-lock.json` 提交；构建使用 `--locked` / `npm ci`；依赖版本在 README 记录；不引入来源不明的二进制/脚本；`origin/` 只读。
- Rust crypto provider 统一 `ring`（避免 aws-lc 构建链风险，见 §3.2/§3.3）；自签证书生成用 `rcgen`；口令哈希用 `argon2`（纯 Rust）。

---

## 12. 配置与热生效矩阵（摘要；完整字段/校验见 `config.md`）

| 配置域 | 字段 | 生效方式 | 应用点 |
|---|---|---|---|
| 管理入口 | `adminBind`、`adminPort` | 重启生效（保存后 `pendingRestart`；CLI 覆盖本次运行） | §2.3 绑定监听 |
| TLS | `tlsCertFile`、`tlsKeyFile`（null→自签） | 重启生效 | `httpx-tls::load_or_generate_server_tls` |
| 会话 | `sessionTtlSeconds`（10–604800，默认 43200） | 热（仅新会话） | auth handler 读取 ConfigStore |
| 日志/审计 | `logLevel`（trace…error）、`logRetentionDays`（1–365）、`auditRetentionDays`（1–3650） | 热 | tracing reload；清理任务每轮读新值 |
| 指标开关/周期 | `metricsEnabled`、`metricsIntervalSeconds`（1–3600） | 热 | `MetricsService::notify_config_changed` |
| 指标基数/Top/保留 | `metricsRetentionDays`、`metricsMaxIps`、`metricsMaxPaths`、`metricsStoreTopIps`、`metricsStoreTopPaths` | 热（下周期/下次清理） | MetricsService 配置原子量 / store 清理 |
| 实例（热字段） | `name`、`ipWhitelist`、`compressionLevel`、`tunnelToken`、`maxRequestBodyBytes`、`maxConcurrentRequests`、`heartbeatIntervalSeconds`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure` | 热（≤2s）。**4 个请求级 AUTH_OK 缓存字段 `targetTlsInsecure`/`targetConnectTimeoutMs`/`targetResponseHeaderTimeoutMs`/`maxRequestBodyBytes` 实际值变化：服务端 `update_hot` 后 `close_all_clients()`，客户端既有重连取新 AUTH_OK（wire v3 不变；重连窗口可能 503/旧在途终止）；`compressionLevel`/`heartbeatIntervalSeconds` 仍仅连接级，单独变化不得强制断连（K-07/R-95）；`ipWhitelist`/`maxConcurrentRequests`/`name` 不触发重连；`tunnelToken` 仍按既有旧令牌失效/断开旧隧道语义（见 §8.5）** | `ProxyRuntime::update_hot` + `ArcSwap<TunnelRuntimeConfig>`；PATCH 实际 `changed_fields` 判定 + `close_all_clients()` |
| 实例（结构字段） | `proxyPort`、`tunnelPort`、`targetScheme`、`targetHost`、`targetPort` | 仅 stopped 可改；下次 start 生效 | 实例配置持久化/绑定 |
| 实例（期望状态） | `desiredState` | 只读（由 start/stop 驱动，持久化） | 自动恢复 |
| 部署级 | `dataDir`、`staticDir` | 进程启动参数/env / 只读展示；`metricsDbPath` 固定派生 | bootstrap |

> 热生效时限统一 ≤2s（从 PATCH 200 响应返回起算对新请求/新连接/新事件可见）；`logLevel` 在 reload 后对新日志即时生效；`metricsEnabled=false` 由 `notify_config_changed` 立即置快照 disabled 并停止采样。
>
> **CR 澄清（t123/t125）**：4 个请求级 AUTH_OK 字段的热生效实现语义是服务端在 PATCH 实际改变时主动断连并由客户端既有自动重连刷新 AUTH_OK（≤2s；测试容差 2.2s；重连窗口允许短暂 503、旧在途请求按不重试终止；实例 since/token 不变、无 token.rotate 审计）；不是连接内切换，也不改变 `compressionLevel`/`heartbeatIntervalSeconds` 的连接级语义（单独变化不断连）。目标错误按 `TARGET_UNREACHABLE`(1)/`TARGET_CONNECT_TIMEOUT`(2)/`TARGET_RESPONSE_TIMEOUT`(3)/`TARGET_TLS_ERROR`(4)/`TARGET_PROTOCOL_ERROR`(5)/`INTERNAL`(8) 阶段分类；详见 §9.5 与 protocol §6.5/§10。

---

## 13. 测试缝、可执行验证命令与环境

### 13.1 单元/组件测试缝（各 crate 自带 `#[cfg(test)]` / `tests/`）

| 范围 | 测试缝 | 关键用例 |
|---|---|---|
| `httpx-proto` | 纯编解码 | golden hex 向量（每个消息类型 encode→decode roundtrip）；截断/超长/未知类型/负长度/非法 UTF-8/保留 flags；帧头 10 字节边界 |
| `httpx-tls` | 临时目录生成自签；`validate_server_tls_pair`；客户端 connector 构建 | 自签 SAN 含 localhost/127.0.0.1/::1；证书与私钥不匹配报错；`insecure` 不校验证书；有效 PEM 通过 |
| `httpx-tunnel` | `tokio::io::duplex` 内存双向流（无需真实 TLS/端口）：服务端 `accept_tunnel` + 客户端 `run_tunnel` + mock handler | auth 成功/失败/版本错误；REQUEST→RESPONSE 保真（路径/头/体）；SSE 逐块时序；并发乱序；流控窗口（慢消费者时其他流完成）；ABORT 映射；TARGET_RESULT；心跳超时；令牌轮换/关闭；帧上限 |
| `httpx-proxy` | 构造 `ProxyRuntime` + mock `TunnelSession`/直接注入；`tower::ServiceExt::oneshot` 对 Router/Service 发请求；或用真实 `TcpListener`+自签 TLS | 白名单 403 文本；方法 405；413（Content-Length/chunked）；并发上限 503；无客户端 503；502/504 映射；头过滤；路径保真；SSE 桥接与 Drop 取消；指标计数 |
| `httpx-client` | CLI 解析单测；重连退避单测（注入时钟/可中断 sleep）；exit code 映射单测 | 缺参退出 4；退避序列；令牌拒绝→2；TLS 校验失败→3；信号→0 |
| `httpx-metrics` | 计数注册表单测（注入时间/调用埋点后断言 totals/deltas/rates/buckets）；`normalize_path`；SQLite 临时库写入/查询/保留期；队列满丢弃 | 计数口径（AC-101.x）；分桶边界 10ms/10KB/>5s；Top/overflow/沿用；零值不写；无 total；趋势/history；禁用/恢复；并发写读 |
| `httpx-server` | `LoginGuard` 注入 `ManualClock` 的全分支单测（1–4、5、锁定、到期、6–9、10、到期、11–14、15、成功清零、并发、文件非法/删除）；配置校验/补丁单测；原子写/加载；路由鉴权/CSRF 集成（`tower::ServiceExt`）；静态回退 | R-13…R-33、R-86…R-98、R-124 工具；R-114/R-122 分页过滤 |
| `httpx-types` | 校验矩阵/默认值/白名单/IP 归一/序列化字段名 | 字段名 camelCase 与契约一致；范围边界；名称/端口校验；CIDR / IPv6 |

### 13.2 进程级 E2E/验收（`tests/`，TSE/QA 负责）

- 启动真实 `httpx-server`：`scripts/cargo.ps1 build --release --locked` 后运行 `target\release\httpx-server.exe --data-dir <临时目录> --admin-port <空闲> --static-dir <web/out>`；Python 测试用 `subprocess.Popen`，读取启动日志/轮询 `/api/health` 等待就绪；TLS 验证用测试 CA 或信任所有（Python `ssl._create_unverified_context()`）。
- 测试目标服务用 Python stdlib `http.server`/`ThreadingHTTPServer` 或 Rust testkit（echo、延迟、SSE 逐事件、gzip 字节、自签 TLS、计数型非幂等 POST、慢消费者）。
- 客户端：`target\release\httpx-client.exe --server-host 127.0.0.1 --server-port <tunnelPort> --token <token> --insecure`（或 `--tls-ca`）。
- 浏览器 UI 自动化：frontend/QA 可用 Playwright（Node，需安装浏览器）或人工+API 断言；不强制纳入 Rust 测试。E2E 目录布局与用例清单由 TSE `test-plan.md` 决定（`tests/e2e/{auth,config,instances,proxy,ui,security,restart}`、`tests/fixtures/`、`tests/perf/`、`tests/acceptance/`）。

### 13.3 统一验证命令（所有命令在 `D:\proxy\new` 下、PowerShell 执行）

**工具链包装**（WP-00 创建 `scripts/cargo.ps1`，内容等价于）：
```powershell
$env:CARGO_HOME='D:\user\application\.cargo'
$env:RUSTUP_HOME='D:\user\application\.rustup'
$env:Path='D:\user\application\.cargo\bin;' + $env:Path
& 'D:\user\application\.cargo\bin\cargo.exe' @args
exit $LASTEXITCODE
```
**基础校验（WP-00 完成后即可运行）**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 --version
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked
cd web; npm ci; npm run typecheck; npm run build   # 产出 web/out（Node v24.13.0 / npm 11.6.2 已就绪）
```
**模块级**（各 WP 验收用）：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-types
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-tls
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-proto
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-tunnel
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-proxy
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-client
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-metrics
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-server
```
**质量门禁命令（[`quality-gate.md`](./quality-gate.md)，2026-12-20 起立即生效；每个 Rust/前端/脚本 WP 的 SE 评审前必跑并在任务中留痕）**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings
# 前端（进入 web/ 后执行）：
#   npm ci
#   npm run typecheck
#   npm run lint
#   npm run build
```
> 注：① 前端命令在 `web/` 目录执行（`lint` 为 WP-FE-0 交付项，输出零 error 零 warning）；② `clippy ... -- -D warnings` 必须用 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 ...` 子进程形式（PS 5.1 会话内直接 `& .\scripts\cargo.ps1 ... -- -D warnings` 会吞掉 `--`）；③ 2026-12-20 桩基线：fmt exit 0、clippy（官方子进程形式）exit 0（0 warnings）；④ 三签记录与完整清单见 `quality-gate.md` 与 `reviews/`。

**冒烟（WP-11 起可用）**：`powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke.ps1`（启动服务端+客户端+测试目标，验证健康、登录、实例创建/启动、一次代理请求；退出清理进程与临时目录）。
**E2E**（QA 产出后）：`python -m unittest discover -s tests/e2e/auth -v` 等；TSE 在 `test-plan.md` 给出完整命令清单。

> 当前状态（2026-12-20）：WP-00 脚手架已落盘并正在按 t6 评审修复（t15 → t16 复审）；上表命令在对应 WP 完成后可用并须附实际输出/退出码。`cargo`/`npm` 环境事实见 §3.1；质量门禁见 `quality-gate.md`；`next build` 是否要求 `out/` 由 `next.config` 固定。

---

## 14. Wave 2 WBS 摘要（详见 [`wbs-wave2.md`](./wbs-wave2.md)；门禁见 [`quality-gate.md`](./quality-gate.md)）

> **三签门禁（2026-12-20 起立即生效）**：每个 WP/修复任务、每个 review 任务、每个里程碑（M0–M4）与最终验收必须完成 `owner 自检 → SE 代码/架构 review（pass）→ TSE 验证（passed）→ PM 最终签署（approved）`；缺一签不算通过，`completed` 状态不等于通过。审查同时执行 `quality-gate.md` 的 Code Quality Bar（Rust/Next.js/TS/脚本/测试/文档），质量、可读性、注释不达标即使测试通过也不得 pass。当前 M0 未达成（t6 needs_revision → t15 修复 → t16 复审 → TSE → PM）。

| WP | 名称 | 建议 owner | 依赖（WP） | 主要路径 inScope |
|---|---|---|---|---|
| WP-00 | 工程脚手架、cargo 包装脚本、公共 crate 桩 | backend-control | — | 根 `Cargo.toml`、`Cargo.lock`、`.gitignore`、`scripts/cargo.ps1`、`crates/*` 桩、`README.md` 骨架 |
| WP-01 | `httpx-types` 领域/配置/校验/错误/IP 工具 | backend-control | WP-00 | `crates/httpx-types/**` |
| WP-02 | `httpx-tls` 服务端/客户端目标 TLS 助手 | backend-core | WP-00 | `crates/httpx-tls/**` |
| WP-03 | `httpx-proto` HPX3 编解码 | backend-core | WP-00 | `crates/httpx-proto/**` |
| WP-04 | `httpx-metrics` 注册表/快照/SQLite/历史 | backend-control | WP-00, WP-01(可选) | `crates/httpx-metrics/**` |
| WP-05 | `httpx-tunnel` 服务端会话、客户端连接、zstd、流控、目标转发 | backend-core | WP-02, WP-03, WP-04(接口) | `crates/httpx-tunnel/**` |
| WP-06 | `httpx-proxy` 实例代理入口、客户端池、限额、SSE 桥接 | backend-core | WP-01, WP-03, WP-04, WP-05 | `crates/httpx-proxy/**` |
| WP-07 | `httpx-client` 二进制（CLI/重连/退出码） | backend-core | WP-02, WP-05 | `crates/httpx-client/**` |
| WP-08 | `httpx-server` 基础：CLI/bootstrap/管理 TLS/静态托管/日志/关闭 | backend-control | WP-00, WP-01, WP-02 | `crates/httpx-server/**`（main/cli/bootstrap/static/logging） |
| WP-09 | 认证会话 CSRF、登录防护、bans.json 热加载、审计存储 | backend-control | WP-08, WP-01 | `crates/httpx-server/src/auth/**`、`audit*`、`admin/handlers/auth.rs` |
| WP-10 | 配置存储热生效 + 实例管理器（生命周期/自动恢复） | backend-control | WP-01, WP-04, WP-06(接口), WP-08, WP-09 | `crates/httpx-server/src/config_store.rs`、`instances/**` |
| WP-11 | 管理 REST API 汇总、静态/API 路由装配、集成冒烟、README | backend-control | WP-04, WP-06, WP-07, WP-08, WP-09, WP-10 | `crates/httpx-server/src/admin/**`、`scripts/smoke.ps1`、`README.md` |
| WP-FE-0 | Next.js 脚手架、静态导出、API 客户端、登录页、AppShell | frontend | —（按 api-contract） | `web/**` 基础、`login`、`(app)/layout`、`lib/**` |
| WP-FE-1 | 总览 + 实例管理（含表单/令牌面板） | frontend | WP-FE-0 | `web/src/app/(app)/page.tsx`、`instances/**`、`components/instance*` |
| WP-FE-2 | 配置页 + 指标页（含历史趋势/图表） | frontend | WP-FE-0 | `config/**`、`metrics/**`、`components/config*`、`metrics*` |
| WP-FE-3 | 日志 + 审计 + 封禁页 | frontend | WP-FE-0 | `logs/**`、`audit/**`、`bans/**`、`components/log*`、`audit*`、`bans*` |
| WP-QA-AUTH | 鉴权/封禁/配置/实例/前端 E2E 自动化（qa-auth） | qa-auth | WP-08…WP-11, WP-FE-1/2/3, TSE 测试计划 | `tests/e2e/auth/**`、`config/**`、`instances/**`、`ui/**`、`tests/fixtures/**`（协调） |
| WP-QA-PROXY | 数据面/多客户端/断连重连/SSE/压缩/限额/性能 E2E（qa-proxy） | qa-proxy | WP-05…WP-07, WP-11, TSE 测试计划 | `tests/e2e/proxy/**`、`security/**`、`restart/**`、`tests/perf/**` |
| WP-TSE-ACCEPT | 测试计划/验收矩阵/自动化汇总/最终验收报告 | tse | 全部实现与 QA WP | `docs/test-plan.md`、`tests/acceptance/**`、`docs/acceptance-report.md` |

> 详细 WBS（每 WP 的目标、交付、路径、依赖、可执行 verify 命令、验收口径/对应 R）见 `wbs-wave2.md`。

### 14.1 并行推进建议

- **第 1 批（立即并行）**：WP-00（backend-control，先落桩与脚本，最快 1 个提交内）→ 之后 WP-01/02/03/04 可并行；frontend 可立即开始 WP-FE-0（不依赖 Rust）；TSE 进行 `test-plan.md` 与测试基础设施；QA 编写可独立于实现的 API/数据面测试用例与 fixtures。
- **第 2 批**：WP-05（依赖 02/03/04 接口）、WP-08（依赖 00/01/02）、WP-FE-1/2/3（依赖 FE-0）。
- **第 3 批**：WP-06（依赖 05）、WP-09（依赖 08/01）、WP-07（依赖 02/05）。
- **第 4 批**：WP-10（依赖 06 接口/08/09），随后 WP-11 集成与冒烟。
- **第 5 批**：QA E2E 全面执行、TSE 验收矩阵；缺陷回归任务由 PM 按测试报告创建。

---

## 15. 风险登记与缓解

| 风险 | 概率/影响 | 缓解 / 触发器 |
|---|---|---|
| `CARGO_HOME/RUSTUP_HOME` 环境错误导致 `cargo` 不可用 | 高/中（已实测存在） | WP-00 的 `scripts/cargo.ps1` 固定环境；README/所有 verify 命令只用该脚本；PM 简报提示全员 |
| 质量/风格/可读性/注释不达标但测试通过（用户明确禁止放行） | 中/高（交付不可维护、验收被拒） | `quality-gate.md` v1.0：Code Quality Bar（RQ/FE/SC/TQ/DQ 清单）+ 三签门禁（owner 自检 → SE review → TSE 验证 → PM 签署）；SE 对质量项有否决权；不达标按 finding 退回，不得 pass；记录在 `reviews/` |
| Rust 依赖首次编译失败（TLS provider/rusqlite/ring 需要 C 工具链或特性冲突） | 中/高 | WP-00 最小桩先 `cargo check`；WP-02 先只做 rustls+ring 验证；`cargo tree \| Select-String aws-lc` 必须为空；rusqlite bundled 依赖 VS cl.exe（已确认可用）；失败按 §3.2 回退 |
| zstd 每帧 flush 不满足 SSE 延迟/顺序 | 中/高 | WP-05 第一优先实现 `zstd_stream` + 时序单测（AC-58.4/AC-75.1）；不达标立即改专用 codec 线程方案（`zstd::stream` + channel） |
| hyper 客户端对原始 URI/头做隐式规范化 | 中/高 | 自建 `http::Uri` 字符串并写单测验证 `/a/../b`、`%2F` 大小写、`//`、`?` 原样到达目标（AC-67.1）；不使用 `url` crate 解析目标 URL |
| 端口 stop 后 Windows 重绑失败 / 半开残留 | 中/中 | `finish_stop` await accept 任务 drop listener 后才返回；立即重启同端口回归用例（AC-41.1/AC-44.2）；失败时检查 socket2 选项与任务泄漏 |
| 慢 SSE 消费者阻塞同隧道其他请求 | 中/高 | 每流信用窗口 + 有界队列（§9.5）；WP-05 必须有慢消费者并发单测；server `poll_next` 归还窗口的时机严格按 §9.4 |
| `sse.events` 期望 +3 但事件被合并读出 | 中/中 | 测试目标逐事件 flush + 间隔（§9.6 注）；验收以字节为主、块数为辅；api-contract 写明口径 |
| 多 agent 并行写共享文件/接口漂移 | 中/中 | §4.2 路径所有权；共享接口以 §5.4 为准，偏离先消息对方；`httpx-types`/`httpx-metrics` 由 backend-control 尽早落接口；SE 审阅契约变更 |
| 认证/封禁测试耗时与状态互相污染（同一 IP） | 高/中 | 测试用独立 `dataDir`/服务端实例或 `::1` 与 `127.0.0.1` 两 IP；1 分钟真实等待仅一次；10 分钟档用热加载 `bannedUntil` 过期；单元测试用注入时钟；QA 按 `requirements.md` 附录 B |
| 前端需求面广、时间不足 | 中/中 | 轻依赖手写组件；先 FE-0 登录壳与 API 层，再按页面拆 3 WP；验收以 `requirements.md` R-124…R-136 为准；图表自研简单 SVG |
| `audit`/日志写盘 fsync 性能低 | 低/低 | 单管理员低 QPS；必要时仅对审计 fsync、日志 flush；测试量级足够 |
| Next 静态导出路由/深链（`/login` 等）与服务端回退不一致 | 中/中 | FE-0 先构建产物；WP-11 验证静态回退（AC-06.1）；Rust 回退 `index.html`；前端只使用客户端路由，不依赖预渲染每路由 HTML |
| 默认管理员口令弱/公开 | 高/高（安全） | R-33 封禁 + §11.6 部署建议 + 后续改密；在验收报告列为残留风险，不隐瞒 |
| 范围膨胀（通用代理/多目标/WebSocket/SSE 推送/改密） | 中/中 | requirements R-145…R-160 明确非目标/后续；SE 拒绝无 CR 的范围变更 |

---

## 16. 需求 → 模块 / WP 追踪（概览）

| 需求组 | 主要模块 / WP | 关键契约 |
|---|---|---|
| R-01…R-12 交付/部署/静态托管 | WP-00、WP-08、WP-11、WP-FE-0；`httpx-server` bootstrap/static、`httpx-tls` | 本文 §2、§6.1/6.2；`config.md` §2/§6 |
| R-13…R-33 认证/会话/递增封禁/热加载 | WP-09（+WP-01、WP-08） | 本文 §6.3–§6.5；`api-contract.md` §4.1–§4.3、§4.6；`config.md` §5 |
| R-34…R-51 实例生命周期 | WP-10（+WP-06/07、WP-01） | 本文 §8；`api-contract.md` §4.4；`config.md` §4 |
| R-52…R-65 客户端/隧道连接 | WP-02、WP-03、WP-05、WP-07 | `protocol.md` 全文；`config.md` §6；本文 §9.4/9.6 |
| R-66…R-85 代理数据面 | WP-05、WP-06（+WP-02/03/04） | 本文 §9.2/9.5；`api-contract.md` §5；`protocol.md` §5–§7 |
| R-86…R-98 配置全量可管 | WP-01、WP-04、WP-08、WP-10、WP-11、WP-FE-2 | 本文 §7、§12；`config.md` §3/§4；`api-contract.md` §4.5 |
| R-99…R-112 指标 | WP-04（+WP-05/06/11）、WP-FE-2 | 本文 §10.1–§10.3；`api-contract.md` §4.8 |
| R-113…R-117 日志 | WP-08（logging）、WP-11（logs API）、WP-FE-3 | 本文 §10.4；`api-contract.md` §4.9；`config.md` §7 |
| R-118…R-123 审计 | WP-09（audit store）、WP-10/11（事件）、WP-FE-3 | 本文 §6.5、§10.4；`api-contract.md` §4.10 |
| R-124…R-136 前端 | WP-FE-0…3、WP-11（静态托管） | 本文 §10.5；`api-contract.md` 全文 |
| R-137…R-144 非功能/安全/测试/交付 | WP-00、全部 WP、WP-QA-*、WP-TSE-ACCEPT | 本文 §11/§13；`wbs-wave2.md`；`test-plan.md` |
| R-145…R-160 后续/非目标 | 不实现（边界验证） | `requirements.md` §5.L；`protocol.md` §10（不兼容 v2） |

---

*本文 v1.0 完成 t2 架构与接口契约冻结；配套 `protocol.md`、`api-contract.md`、`config.md`、`wbs-wave2.md` 为同一交付。修订须按 `requirements.md` §8 记录。t125 非破坏性内部文档 CR（2026-12-21，依 SE t123 技术裁定）仅澄清 AUTH_OK 连接级快照/4 字段热重连与目标错误阶段分类，不改需求/AC/wire/版本。*