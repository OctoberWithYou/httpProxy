# 配置、文件布局与运行参数规范

| 项目 | 内容 |
|---|---|
| 文档 ID | `CFG-HTTPPROXY-RUST-ADMIN` |
| 版本 | v1.0（2026-12-20） |
| 修订（CR 澄清） | **t125（2026-12-21，依据 SE t123 技术裁定）**：§4.2/§8/§11 澄清 4 个请求级 AUTH_OK 热字段（`maxRequestBodyBytes`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure`）变更后服务端断连、客户端既有重连取新 AUTH_OK；`compressionLevel`/`heartbeatIntervalSeconds` 仍仅新连接且单独变化不断连；目标 TCP/TLS 阶段错误分类（TCP 超时→504；TCP 已建立后 TLS 握手超时/失败→502）。字段名/默认值/范围不变；不改用户需求/wire。 |
| 作者 / 归属 | SE（t2）；实现 owner：backend-control（服务端配置/存储）、backend-core（客户端 CLI） |
| 上游 | `requirements.md` §4/§6、`architecture.md` §7/§8/§10、`api-contract.md` §4 |
| 说明 | 本文是配置文件格式、字段校验、生效方式、CLI 参数与运维恢复的**唯一落地规范**；字段名与默认值必须与 requirements §4 完全一致。 |

---

## 1. 数据目录与文件布局

`dataDir` 默认 `./data`（相对服务端进程工作目录），可由 `--data-dir <dir>` 或环境变量 `HTTPPROXY_DATA_DIR` 指定；启动时自动创建以下结构（路径均相对 `dataDir`）：

```
<dataDir>/
├─ server.json                 # 服务端可写配置（15 个字段；§3）
├─ instances.json              # 实例配置 + desiredState（§4）
├─ bans.json                   # 登录失败计数/封禁记录（§5；外部编辑热加载）
├─ tls/
│  ├─ self-signed.crt          # 仅当 tlsCertFile/tlsKeyFile 均为 null 时自动生成/复用
│  └─ self-signed.key          # 私钥（PEM PKCS#8）
├─ logs/
│  ├─ server.log               # JSONL 运行日志（当前文件）
│  └─ server.log.1 … .10       # 轮转文件（最多 10 个）
├─ audit/
│  └─ audit.jsonl              # 追加写审计事件（JSONL）
└─ metrics/
   └─ metrics.db               # SQLite（WAL；运行时伴随 metrics.db-wal / metrics.db-shm）
```
- **单进程独占**：同一 `dataDir` 只允许一个服务端进程使用；第二个进程通常因 `adminPort` 绑定失败而退出（§2.3）。不做多进程文件锁（可选实现 `dataDir/server.lock` 仅作提示，不改变语义）。
- **原子写**：`server.json`、`instances.json`、`bans.json`、审计保留期重写、指标清理不涉及整文件重写之外的写入均使用"同目录临时文件 `.<name>.tmp.<pid>.<seq>` → 写入 → `sync_all` → `rename` 覆盖"；不留下半写主文件。目录同步（Unix）可选。
- **编码**：全部 UTF-8（无 BOM）；JSON 允许 UTF-8 原文（中文不强制转义）。
- **不入库**：`data/`、`logs/`、`target/`、`web/.next/`、`web/out/`、`*.db*` 等由 `.gitignore` 忽略（`.gitignore` 由 WP-00 建立）。
- **只读展示**：`GET /api/config` 的 `readOnly`/`effective` 中 `dataDir/staticDir/metricsDbPath` 为规范化绝对路径；`staticDir` 默认 `<cwd>/web/out`，CLI `--static-dir` 覆盖。

---

## 2. 服务端 CLI、环境变量与启动

### 2.1 选项

| 选项 | 环境变量 | 默认 | 说明 |
|---|---|---|---|
| `--data-dir <dir>` | `HTTPPROXY_DATA_DIR` | `./data` | 数据目录；CLI > env > 默认。不存在自动创建；不可写 → 启动失败 |
| `--admin-bind <ip>` | — | 取 `server.json.adminBind`（默认 `0.0.0.0`） | 本次运行覆盖；合法值 IPv4/IPv6 字面量或 `0.0.0.0`/`::`；不改写 `server.json` |
| `--admin-port <port>` | — | 取 `server.json.adminPort`（默认 `9443`） | 1–65535；本次运行覆盖；不改写 `server.json` |
| `--static-dir <dir>` | — | `./web/out`（相对 cwd） | Next.js 导出目录；不存在时不阻止启动（静态页 404，API 正常） |
| `--help` / `-h` | — | — | 输出用法，退出码 0 |
| `--version` / `-V` | — | — | 输出版本，退出码 0 |

- 位置参数、未知选项、缺失选项值、非法端口（非 1–65535 整数）、非法 `adminBind` → stderr 用法说明，退出码 `2`。
- 环境变量 `HTTPPROXY_DATA_DIR` 为空串视为未设置；值为相对路径时相对 cwd。
- 优先级：**CLI > 环境变量（仅 dataDir） > `server.json` > 内置默认**。CLI 的 `--admin-bind/--admin-port/--static-dir/--data-dir` 均只影响本次进程，**不写回** `server.json`；`GET /api/config` 的 `effective` 反映本次实际值，`pendingRestart` 标出 `values` 与 `effective` 的重启字段差异（例如带 `--admin-port` 启动全新目录时：`values.adminPort=9443`，`effective.adminPort=<CLI>`，`pendingRestart` 含 `adminPort`；不带 CLI 重启后恢复 9443）。`--data-dir` 对应 `dataDir` 只读展示；`--static-dir` 对应 `staticDir`。
- `--admin-port 0` 不允许（不是有效端口）；测试请申请空闲端口传入。
- 退出码：`0` 正常退出（含 SIGINT/SIGTERM 优雅关闭）；`1` 启动/运行失败（配置非法、证书错误、管理端口绑定失败、dataDir 不可写等）；`2` 参数/用法错误。启动失败信息输出 stderr（含具体字段/原因），不写敏感信息。

### 2.2 `adminBind` 通配地址的监听规则（重要）

- `adminBind` 为 `0.0.0.0` 或 `::`（通配）时：同时尝试绑定 IPv4 `0.0.0.0:adminPort` 与 IPv6 `[::]:adminPort`（`IPV6_V6ONLY=true`，两 listener 独立）；IPv4 必须成功，IPv6 因系统不支持而失败时允许降级仅 IPv4（日志 warn）。任一成功即服务。**效果**：默认配置下 `127.0.0.1` 与 `::1` 均可访问管理入口（R-20 按 IP 区分测试可用）。
- `adminBind` 为具体 IPv4/IPv6 字面量：仅绑定该地址族/地址的单 listener。
- 实例的 `proxyPort`/`tunnelPort` 一律按上述"双栈通配"规则绑定（无配置项）；任一家族绑定失败（IPv4 必须成功；IPv6 `AddrNotAvailable`/`Unsupported` 可降级）按 `architecture.md` §8.3 处理；端口被其他进程占用 → `PORT_IN_USE`。

### 2.3 启动加载与失败策略（摘要，详见 architecture §2.3/§7/§8）

1. `server.json` 不存在 → 使用默认值运行并在首次启动时写盘（`effective` 为默认/CLI）；存在但 JSON 语法错误/字段类型非法/范围越界/`tlsCertFile` 与 `tlsKeyFile` 不成对或文件无效 → **启动失败退出 1**，不静默覆盖用户文件。
2. `server.json` 缺失字段 → 取默认值补全（不覆盖已有值）；未知字段 → 忽略并 warn（前向兼容）。
3. `instances.json` 不存在 → 空实例列表并写盘；解析/校验失败（重复 id/名称、端口非法或冲突、字段越界、目标非法等）→ **启动失败退出 1**；未知字段忽略并 warn；缺失 `version` 按 1。
4. `bans.json` 不存在 → 创建空文件 `{"version":1,"updatedAt":<now>,"records":[]}`；非法内容 → 以**空记录**启动、保留坏文件、warn（之后 watcher 修复即加载，见 §5.6）；合法内容 → 原样加载（规范化后）。
5. 管理端口绑定失败（被占用，或与某已加载实例端口冲突）→ 启动失败退出 1（错误信息指出端口）。实例端口在加载时已校验与 `adminPort`（effective 与 `values`）不冲突。
6. TLS：配置的 PEM 缺失/不可读/不匹配/非法 → 启动失败退出 1；自动自签文件缺失 → 生成；存在但损坏/不匹配 → 启动失败退出 1（提示删除 `<dataDir>/tls/self-signed.*` 后重试或配置正式 PEM）。
7. 实例自动恢复失败（端口被外部占用等）不使进程退出：该实例保持 stopped + `lastError`，管理入口可用（architecture §8.6）。

---

## 3. 服务端配置 `server.json`

### 3.1 文件格式

`<dataDir>/server.json` 为一个 JSON object，包含 15 个可写字段（平铺，camelCase）；示例（全部默认值）：
```json
{
  "adminBind": "0.0.0.0",
  "adminPort": 9443,
  "tlsCertFile": null,
  "tlsKeyFile": null,
  "sessionTtlSeconds": 43200,
  "logLevel": "info",
  "logRetentionDays": 7,
  "auditRetentionDays": 90,
  "metricsEnabled": true,
  "metricsIntervalSeconds": 10,
  "metricsRetentionDays": 7,
  "metricsMaxIps": 10000,
  "metricsMaxPaths": 1000,
  "metricsStoreTopIps": 100,
  "metricsStoreTopPaths": 100
}
```
- 写盘由 `PATCH /api/config` 触发（原子重写全部 15 字段，固定顺序）；**运行中不监控 `server.json`**（手工修改不热生效，重启后读取；见 R-96）；读取时未知键忽略并 warn。
- 只读项不写入文件：`dataDir`（`effective/runtime`）、`staticDir`、`metricsDbPath`（派生 `<dataDir>/metrics/metrics.db`）、`version`。

### 3.2 字段规范（严格校验；JSON 类型不接受隐式转换）

| 字段 | JSON 类型 | 默认 | 合法范围/规则 | 生效方式 | 失败错误 |
|---|---|---|---|---|---|
| `adminBind` | string | `"0.0.0.0"` | 合法 IPv4/IPv6 字面量，或 `"0.0.0.0"`/`"::"`；不含端口/空白/主机名 | 重启生效 | 422 field=adminBind |
| `adminPort` | integer | `9443` | 1–65535；且不得等于任何已持久化实例（任意状态）的 `proxyPort`/`tunnelPort` | 重启生效 | 422 范围/类型；409 `PORT_CONFLICT`（field=adminPort） |
| `tlsCertFile` | string \| null | `null` | `null` 或非空字符串 ≤1024 字符；与 `tlsKeyFile` 同时为 null 或同时非 null；非 null 时保存前校验：文件存在、可读、合法 PEM 证书、与私钥匹配（路径相对 `dataDir` 或绝对） | 重启生效 | 422 field=tlsCertFile/tlsKeyFile |
| `tlsKeyFile` | string \| null | `null` | 同上（PEM 私钥，PKCS#8/PKCS#1/SEC1 由 rustls-pemfile 支持） | 重启生效 | 422 |
| `sessionTtlSeconds` | integer | `43200` | 10–604800 | 热生效（仅新签发会话） | 422 field=sessionTtlSeconds |
| `logLevel` | string enum | `"info"` | `trace` \| `debug` \| `info` \| `warn` \| `error`（小写精确） | 热生效 | 422 field=logLevel |
| `logRetentionDays` | integer | `7` | 1–365 | 热生效（后续清理轮次） | 422 |
| `auditRetentionDays` | integer | `90` | 1–3650 | 热生效（后续清理轮次） | 422 |
| `metricsEnabled` | boolean | `true` | `true`/`false` | 热生效 ≤2s | 422 |
| `metricsIntervalSeconds` | integer | `10` | 1–3600 | 热生效 ≤2s（下一个周期按新间隔） | 422 |
| `metricsRetentionDays` | integer | `7` | 1–365 | 热生效（下一轮清理） | 422 |
| `metricsMaxIps` | integer | `10000` | 1–1000000 | 热生效（下个周期） | 422 |
| `metricsMaxPaths` | integer | `1000` | 1–1000000 | 热生效（下个周期） | 422 |
| `metricsStoreTopIps` | integer | `100` | 1–10000 | 热生效（下个周期） | 422 |
| `metricsStoreTopPaths` | integer | `100` | 1–10000 | 热生效（下个周期） | 422 |
| `dataDir`（只读） | string | `./data` 绝对化 | 部署级 `--data-dir`/env | 进程启动 | — |
| `staticDir`（只读） | string | `./web/out` 绝对化 | `--static-dir` | 进程启动 | — |
| `metricsDbPath`（只读） | string | `<dataDir>/metrics/metrics.db` | 固定派生 | — | — |
| `version`（只读） | string | 服务端版本 | 构建版本 | — | — |

- **严格 JSON 类型**：整数字段只接受 JSON 数字且为整数（`10.0`、`"10"`、`true`、`null` 非法）；布尔只接受 JSON `true/false`；字符串必须为 JSON string。PATCH 中出现 `null` 仅 `tlsCertFile/tlsKeyFile` 合法（表示清空为自动自签）。
- **tls 成对规则**：最终状态（已有值 + patch）中 `(tlsCertFile==null) == (tlsKeyFile==null)`；不成对 → 422（details 指 tlsCertFile 与 tlsKeyFile）。均为 null → 使用/生成自签（重启时若原来用配置证书，则重启后回到自签文件路径）。
- **路径解析**：相对路径相对 `dataDir`（不是 cwd）；校验/加载时解析；`values` 中保留提交的原始字符串（`effective.tls*` 为启动时实际使用的字符串，可为 null）。路径仅含路径字符串（不读文件内容入配置）；不返回私钥内容。
- **PATCH 校验顺序/原子性**：见 `api-contract.md` §4.5 与 architecture §7.2。错误汇总在 `details[]`；多字段可同时报错；任一错误全部不生效。
- **待重启**：`pendingRestart` 包含 4 个重启字段中 `values[f] != effective[f]` 的项。重启后（无 CLI 覆盖）`effective=values`，清空。`tlsCertFile/tlsKeyFile` 的 `effective` 表示当前进程启动时实际所用的配置（null 表示自签）；因此把 null 改为一对路径后 `pendingRestart` 含两项，重启加载后清空。
- **热生效应用点**：`logLevel` → tracing reload；`metricsEnabled/metricsIntervalSeconds/metricsMaxIps/metricsMaxPaths/metricsStoreTopIps/metricsStoreTopPaths` → MetricsService 重配通知；`metricsRetentionDays/logRetentionDays/auditRetentionDays` → 清理任务读取当前值；`sessionTtlSeconds` → 登录创建会话时读取。全部 ≤2s 对新请求/新周期/新事件生效。
- **CLI 覆盖与 `adminPort` 冲突**：实例端口校验同时对照 `effective.adminPort`（CLI 覆盖或 values）与 `values.adminPort`（待重启值）；`PATCH adminPort` 对照所有实例端口。`--admin-port` 覆盖为一个已被实例配置占用的端口时，管理监听绑定可能抢占/失败：按 §2.2 绑定失败 → 退出 1。

---

## 4. 实例配置 `instances.json`

### 4.1 文件格式

```json
{
  "version": 1,
  "instances": [
    {
      "id": "0b0e7a52-6f6e-4b0a-9d5e-2f0c1a2b3c4d",
      "name": "api-a",
      "proxyPort": 20001,
      "tunnelPort": 20002,
      "targetScheme": "http",
      "targetHost": "127.0.0.1",
      "targetPort": 18080,
      "ipWhitelist": [],
      "tunnelIpWhitelist": [],
      "compressionLevel": 12,
      "tunnelToken": "AQIDBAUGBwgJCgsMDQ4PEBESExQVFhcYGRobHB0eHyA",
      "maxRequestBodyBytes": 67108864,
      "maxConcurrentRequests": 1024,
      "heartbeatIntervalSeconds": 30,
      "targetConnectTimeoutMs": 10000,
      "targetResponseHeaderTimeoutMs": 60000,
      "targetTlsInsecure": false,
      "desiredState": "stopped"
    }
  ]
}
```
- 顶层：`version`（整数，缺省按 1；非 1 → 启动失败或按未知版本报错——本版固定要求能识别 1）、`instances` 数组（按创建顺序）；未知顶层/条目字段忽略并 warn。
- 条目 = `InstanceConfig` 全部字段 + `desiredState`（`"stopped"`|`"running"`）。`status` 不持久化（运行时计算）。
- 写盘由实例 create/update/delete/start/stop/rotate 触发（原子整体重写）；运行中**不监控**该文件（手工修改不热生效，重启读取，R-96）。重启时逐项校验；任何条目非法（含名称重复、端口冲突、与 admin 端口冲突、目标非法、IP 列表非法、数值越界）→ 启动失败退出 1（不静默丢弃）。
- `instances.json` 含明文 `tunnelToken`（需用于认证与展示）；备份/权限按秘密处理（§9）。

### 4.2 实例字段规范

| 字段 | 类型 | 默认（创建省略时） | 合法范围/规则 | 运行中 PATCH |
|---|---|---|---|---|
| `id` | string UUID | 服务端生成 v4 | 只读；不在创建/更新请求体中出现（出现 422） | 只读 |
| `name` | string | 必填 | trim 后 1–64 字符（Unicode 字符数/或 UTF-8 字节 ≤64 与契约一致——**固定：trim 后字符数 1–64**，不允许控制字符）；不区分大小写（ASCII）唯一；重复 → 409 `NAME_CONFLICT` | 热生效（重名检查） |
| `proxyPort` | integer | 必填 | 1–65535；结构字段 | 仅 stopped 可改（运行中改 → 409 `INSTANCE_RUNNING`） |
| `tunnelPort` | integer | 必填 | 1–65535；必须 ≠ `proxyPort`（否则 422，details 指 `tunnelPort`）；结构字段 | 仅 stopped |
| `targetScheme` | string enum | `"http"` | `"http"`\|`"https"`；结构字段 | 仅 stopped |
| `targetHost` | string | 必填 | 1–253 字符；主机名/IPv4/IPv6 字面量；不含空白、`/`、`?`、`#`、`@`、`://`、端口（`:` 仅 IPv6 字面量自身）；结构字段 | 仅 stopped |
| `targetPort` | integer | 必填 | 1–65535；结构字段 | 仅 stopped |
| `ipWhitelist` | string[] | `[]` | 代理入口（proxyPort）来源 IP 白名单：每个元素为单条 IP 或 CIDR（IPv4/IPv6；CIDR 前缀 0–32/128）；服务端规范化：trim → 丢弃空串与 `#` 开头注释项 → 保留其余原文本与顺序；非法项 → 422（details 指 `ipWhitelist`）；规范化后为空 = 默认拒绝（不放行任何来源）；显式 `0.0.0.0`/`0.0.0.0/0` 放行全部 IPv4、`::`/`::/0` 放行全部 IPv6 | 热生效 ≤2s |
| `tunnelIpWhitelist` | string[] | `[]` | 隧道客户端（tunnelPort）来源 IP 白名单：语义、规范化与通配规则同 `ipWhitelist`；非法项 → 422（details 指 `tunnelIpWhitelist`）；规范化后为空 = 默认拒绝（不放行任何隧道客户端）；未命中在 TLS 握手/认证前拒绝并记录含 `client_ip` 的 warn 日志，不计 `connectedClients`；不影响管理入口与 `proxyPort` 的 `ipWhitelist` | 热生效（新隧道连接 ≤2s；不强制断开既有已认证连接） |
| `compressionLevel` | integer | `12` | 1–22 | 热生效（仅新建/重连后的隧道连接采用；K-07；单独变化不断开既有隧道） |
| `tunnelToken` | string | 服务端生成 43 字符 base64url（32 随机字节无填充） | 显式值：16–128 字符，仅 `[A-Za-z0-9_-]`；修改/轮换后旧令牌立即失效并断开旧隧道（architecture §8.5） | 热生效（断开旧隧道） |
| `maxRequestBodyBytes` | integer | `67108864`（64 MiB） | 1024–1073741824（1 GiB） | 热生效（新请求；running PATCH 实际变更后服务端关闭该实例现有隧道，客户端既有重连取新 AUTH_OK，≤2s；详见 §4.2 注） |
| `maxConcurrentRequests` | integer | `1024` | 1–65536 | 热生效（新请求） |
| `heartbeatIntervalSeconds` | integer | `30` | 1–3600 | 基准心跳周期。热生效（新隧道连接/新心跳周期；现有连接保持建连值；连接级，单独变化不断开既有隧道）。实际发送间隔为 `[0.5,1.5] × 该值` 随机 + 随机初始相位，且仅在本端空闲（最近一个间隔内未发送任何帧）时发送；对端死亡判定为 `3 × 该值` 无入站帧（+ 调度宽限） |
| `targetConnectTimeoutMs` | integer | `10000` | 100–600000 | 热生效（新请求；变更后服务端关闭该实例现有隧道，客户端重连取新 AUTH_OK，≤2s）；TCP 建连与后续 TLS 握手共享该总预算（同一 deadline），但错误按阶段分类：TCP 建连超时→`TARGET_CONNECT_TIMEOUT`(2)/504；TCP 已建立后 TLS 握手超时/失败/证书失败→`TARGET_TLS_ERROR`(4)/502 |
| `targetResponseHeaderTimeoutMs` | integer | `60000` | 100–3600000 | 热生效（新请求；变更后服务端关闭该实例现有隧道，客户端重连取新 AUTH_OK，≤2s）；请求发送后等响应头超时→`TARGET_RESPONSE_TIMEOUT`(3)/504 |
| `targetTlsInsecure` | boolean | `false` | `true`/`false` | 热生效（新请求；变更后服务端关闭该实例现有隧道，客户端重连取新 AUTH_OK，≤2s）；仅影响客户端对目标侧的 TLS 校验 |
| `desiredState` | string enum | `"stopped"` | 只读（由 start/stop 驱动）；创建/更新请求体中出现 → 422 | 只读 |
| `status` | object | 运行时 | `{state, since, lastError, connectedClients}`；只读，不在请求体出现 | 只读 |

- **严格类型**同服务端配置（整数必须 JSON integer；布尔必须 bool；枚举精确小写）。
- **名称唯一**：trim 后按 ASCII 小写（或 `to_lowercase` Unicode 小写）比较；判重范围为全部已持久化实例（无论状态）。更新自身名称不算冲突。
- **端口冲突**：`proxyPort`、`tunnelPort` 之间互异；与当前生效 `adminPort`（CLI 覆盖或 values）及 `values.adminPort`（待重启值）不同；与所有其他已持久化实例（任意状态）的 `proxyPort`/`tunnelPort` 不同。违反 → 409 `PORT_CONFLICT`（details 指字段与冲突对象）；同一实例重复端口在字段校验阶段 422。
- **目标校验**：不探测可达性；`targetHost` 允许 `localhost`/域名/IPv4/IPv6（IPv6 可带或不带方括号？**固定：不带方括号**，如 `::1`；实现亦应容忍带方括号并在保存时规范化/拒绝？为确定性：带方括号视为非法 422）。测试用 `127.0.0.1`、`::1`、`localhost`。
- **创建默认值/只读字段处理**：见 `api-contract.md` §4.4；请求体中未知字段/只读字段 → 422。`tunnelToken` 显式提供时须合规，否则 422；缺省自动生成。
- **热字段断连重连语义（t123/t125 CR 澄清；默认值/范围不变）**：`maxRequestBodyBytes`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure` 是**请求级 AUTH_OK 缓存字段**。实例 `running` 时，PATCH **实际改变**其中任一字段的值 → 服务端先热更新运行时配置，再主动关闭该实例现有隧道连接（`close_all_clients()`）；既有客户端进程不退出（token 未变），按既有退避（首等 1s）用同一 `tunnelToken` 自动重连，认证成功后取得含新值的 `SERVER_AUTH_OK`，新请求按新值处理（目标 ≤2s；测试容差 2.2s；本地预期约 1.0–1.3s）。重连窗口内新代理请求可能短暂 `503 NO_CLIENT_CONNECTED`；旧连接在途请求随断连终止（未发头→502；已发头/SSE→异常终止），不自动重试/不重发（R-81）。实例不重启（`state=running`、`since`/`desiredState`/`tunnelToken` 不变；不产生 `instance.token.rotate` 审计；`instance.update` changedFields 按实际变化字段）。no-op PATCH 不触发；仅 `compressionLevel`/`heartbeatIntervalSeconds` 单独变化不得断连（连接级，仅新建/重连后的连接采用新值，既有连接/在途 SSE/大响应保持）；仅 `ipWhitelist`/`tunnelIpWhitelist`/`maxConcurrentRequests`/`name` 变化不触发断连；`tunnelToken` 修改/轮换按既有旧令牌失效+断开旧隧道语义。wire/version=3 不变。
- **目标错误阶段分类（t123/t125 CR 澄清；默认值/范围不变）**：`targetConnectTimeoutMs` 仍是从开始连接计、TCP 建立连接与后续 TLS 握手**共享的同一总预算/deadline**（不新增配置项）：① TCP 尚未 established 且预算耗尽 → `TARGET_CONNECT_TIMEOUT`(2)/`504 GATEWAY_TIMEOUT`；② TCP 端口无监听/拒绝/RST、DNS 解析失败、网络不可达（connect 返回非超时错误）→ `TARGET_UNREACHABLE`(1)/`502 BAD_GATEWAY`；③ TCP 已 established 后 TLS 握手超时（含 `https` 指向明文端口/挂起 TCP 无 ServerHello）、TLS alert/握手 EOF/IO 错误或证书链/主机名校验失败 → `TARGET_TLS_ERROR`(4)/`502 BAD_GATEWAY`（不得归为 504）；默认 10000ms 的 https→明文约 10s 返回 502，配置 1000ms 约 1.0–1.2s 返回 502 且不挂起；④ 请求发出后等待响应头超过 `targetResponseHeaderTimeoutMs` → `TARGET_RESPONSE_TIMEOUT`(3)/`504 GATEWAY_TIMEOUT`；⑤ TCP/TLS 之后的 `hyper` HTTP/1 客户端握手（`http1::handshake`）超时/错误 → Protocol/Internal（`TARGET_PROTOCOL_ERROR`(5) 或 `INTERNAL`(8)）→ `502 BAD_GATEWAY`，不归 TCP connect timeout。详见 protocol §6.5/§10 与 architecture §9.5。
- **PATCH 热/结构规则**：见 `api-contract.md` §4.4。结构字段在 running 时提交不同值 → 整单 409 `INSTANCE_RUNNING`；相同值视为未改；stopped 时可改并在下次 start 生效。所有 PATCH 先整体合并校验再原子应用/落盘。
- **`desiredState` 规则**：创建 `"stopped"`；`start` 成功 → `"running"`；`stop` 成功 → `"stopped"`；`start` 失败保持 `"stopped"`；自动恢复失败保持 `"running"`（下次重启重试/人工 start）；不再通过 PATCH 修改。
- **持久化顺序**：所有变更先校验 → 原子写 `instances.json` 成功 → 提交内存/热更新 → 审计 → 响应成功；写盘失败 → 500 且不改内存（或回滚），不返回成功。`start/stop` 的 `desiredState` 在响应前落盘。

---

## 5. `bans.json`（登录防护持久化文件）

### 5.1 位置与规范格式

`<dataDir>/bans.json`；UTF-8 JSON，pretty 2 空格 + 末尾 `\n`；记录按 `ip` 字符串升序。示例：
```json
{
  "version": 1,
  "updatedAt": "2026-12-20T12:00:00.000Z",
  "records": [
    {
      "ip": "127.0.0.1",
      "failedCount": 5,
      "permanent": false,
      "bannedUntil": "2026-12-20T12:01:00.000Z",
      "updatedAt": "2026-12-20T12:00:00.000Z"
    }
  ]
}
```
- `version`：必须为 `1`（缺失/其他 → 非法）。
- `updatedAt`：顶层 RFC3339 UTC（服务端写入当前时刻；加载时可缺省/忽略）。
- `records`：数组（可空）；无重复 `ip`。
- 记录字段：`ip`（规范 IP 文本：IPv4 点分；IPv6 小写压缩；IPv4-mapped→IPv4）；`failedCount`（整数 1–1,000,000）；`permanent`（bool）；`bannedUntil`（`null` 或 RFC3339 带时区，规范化为 UTC；`permanent=true` 时必须/规范化为 `null`）；`updatedAt`（RFC3339 UTC；服务端写入当前时刻）。
- 未知的额外字段（顶层或记录内）**忽略**（前向兼容），不判非法。

### 5.2 状态派生（读取/判定）

| 条件 | 有效锁定 `active` | `stage`（API） | 备注 |
|---|---|---|---|
| `permanent == true` 或 `failedCount ≥ 15` | 是（永久） | `permanent` | 加载时 `failedCount≥15` 规范化为 `permanent=true, bannedUntil=null` |
| `permanent == false` 且 `bannedUntil != null` 且 `now < bannedUntil` | 是（临时） | `failedCount` 5–9 → `ban_1m`；10–14 → `ban_10m` | 到期时长由阈值固定：5→60s、10→600s（从触发失败处理时刻起算） |
| 否则（未到期/已到期/无有效 `bannedUntil`） | 否 | `failedCount` 1–4 → `counting`；5–9 → `ban_1m`；10–14 → `ban_10m` | 到期后保留累计档位；下次失败基于累计计数继续 |

- 加载/外部编辑可接受任意 `failedCount≥1` 的合法记录（包括 5–9 且 `bannedUntil=null` 表示"已到期但累计 5–9"或不带锁定的累计计数）；服务端自身写入遵循：1–4 与 6–9、11–14 时 `bannedUntil=null`；5 时 `now+60s`；10 时 `now+600s`；≥15 永久 `bannedUntil=null`。
- 临时锁定到期后服务端**不主动改写文件**；到期记录保留原 `bannedUntil`（API `active=false`），直到该 IP 下一次失败（重算 `bannedUntil`/更新 `updatedAt`）或成功登录（删除记录）或外部编辑。

### 5.3 服务端写入时机（全部在登录响应前完成）

- 每次凭据失败计数变化：记录 `failedCount+1`、按阈值设置 `bannedUntil`/`permanent`、`updatedAt=now` → 原子写文件 → 才返回 401/429。
- 触发封禁（第 5/10/15 次失败）：同上并失效该 IP 所有会话 → 审计 → 429。
- 成功登录（非锁定）：删除该 IP 记录 → 原子写文件 → 审计成功 → 建会话 → 200。
- 锁定期内尝试：**不写文件、不改变任何记录**（只审计 `auth.login.blocked`）。
- 写失败 → 500，不宣称成功；内存不出现"已计数但文件未写"的成功响应（先写盘后提交/回滚，见 architecture §6.4）。

### 5.4 外部热加载（运维/测试用）

- 服务端每 **250ms** 读取 `bans.json` 原始字节并与最近已见字节比较；变化时解析校验：
  - **合法**：以文件内容整体替换内存记录（权威），更新 `lastLoadedAt`，≤2s 内对登录/`GET /api/bans` 生效；写审计 `bans.reload`（actor=`system`，result=`success`，detail `{recordCount, changed:true}`）与 info 日志。
  - **非法**（JSON 语法、version≠1、records 非数组、字段类型/范围错、无效/重复 ip、无效时间等）：**保留最近一次有效内存状态**，不覆盖坏文件，写审计 `bans.reload`（result=`failure`，detail `{reason}`）与 warn 日志；相同坏内容不重复告警；文件之后被修复为合法内容 → 自动加载生效。
  - **文件被删除**（运行中）：视为清空所有记录 → 内存清空 → 重建空合法文件 → 审计 `bans.reload`（success，detail `{deleted:true, recordCount:0}`）。
  - 读文件其他错误 → warn（内容变化时），保持现状，下轮重试。
- 服务端自身写入同步更新"已见字节/摘要"，不会被误判为外部修改；自身写入不产生 `bans.reload`。
- 启动时：不存在 → 创建空文件；非法 → 空状态启动 + 保留坏文件 + warn（不产生 `bans.reload` 审计；修复后热加载）；合法 → 加载。
- 文件路径固定 `<dataDir>/bans.json`；不支持配置其他路径。

### 5.5 运维操作示例（手工编辑后保存即可，无需重启）

1. **提前解除临时封禁**：把该 IP 的 `bannedUntil` 改为过去（保持 `failedCount` 以继续累计；之后错误失败从下一档累计，正确登录清零）。
2. **清零某 IP**：删除该 IP 的记录（或整条改为合法结构）→ 下次失败从 1 开始。
3. **永久封禁某 IP**：添加/修改记录 `{"ip":"203.0.113.5","failedCount":15,"permanent":true,"bannedUntil":null,"updatedAt":"<now>"}`（`failedCount` 可 ≥15；加载时规范化为永久）。
4. **手工解除永久封禁**：删除该记录，或改为 `permanent:false` 且 `failedCount<15`、`bannedUntil` 为 `null`/过去。
5. **测试模拟 10 分钟档到期**：触发 10 分钟封禁后，把该记录 `bannedUntil` 改为过去时间保存 → ≤2s 后到期；`failedCount` 保持 10。
- 编辑务必保证整份文件仍是合法 JSON（建议先复制备份；保存时用编辑器原子保存/整文件写入；半写文件会短暂判非法并保留旧状态，修复后自动恢复）。

### 5.6 故障与恢复

| 情形 | 行为 | 恢复 |
|---|---|---|
| 外部写坏 `bans.json` | 保留旧状态、不覆盖坏文件、审计 failure、日志 warn | 修正文件为合法 JSON → ≤2s 自动加载 |
| 启动时 `bans.json` 损坏 | 以空记录启动、保留坏文件、warn | 修正文件后自动加载；或删除文件（运行中删除→清空并重建） |
| 运行中删除 `bans.json` | 清空内存并重建空文件 | 自动 |
| 磁盘满导致写失败 | 登录返回 500，不宣称成功 | 释放空间后重试 |

---

## 6. 客户端 CLI（`httpx-client`）

### 6.1 选项

| 选项 | 环境变量 | 默认 | 说明 |
|---|---|---|---|
| `--server-host <host>` | — | 必填 | 服务端主机名/IP（用于 TCP 连接、TLS SNI 与证书主机名校验） |
| `--server-port <port>` | — | 必填 | 实例 `tunnelPort`（1–65535） |
| `--token <token>` | `HTTPPROXY_TUNNEL_TOKEN` | 必填（二者其一） | 实例 `tunnelToken`；CLI 优先于环境变量；建议用环境变量避免进程列表泄露 |
| `--tls-ca <pem 路径>` | — | 无 | 自定义信任锚（PEM，可多证书）；提供时替换系统根作为服务端证书信任源，仍校验主机名与证书有效期 |
| `--insecure` | — | 关闭 | 跳过服务端证书链与主机名校验（仅测试/自签便利）；启动日志输出明确警告；默认关闭 |
| `--client-id <字符串>` | — | 无 | 0–64 字节可打印字符串；仅用于日志/排障，不要求唯一 |
| `--log-level <level>` | — | `info` | `trace\|debug\|info\|warn\|error`（写 stdout/stderr） |
| `--help` / `-h`、`--version` / `-V` | — | — | 用法/版本，退出码 0 |

- 未知选项、缺必填（`--server-host`/`--server-port`/令牌均无）、非法端口、非法 `--log-level`、`--client-id` 超长 → 输出用法说明，退出码 `4`，不发起连接。
- **无目标参数**（`--target/--schema/--host/--target-host/...` 均属未知选项 → 退出码 4）；目标由服务端 `AUTH_OK` 下发。
- 令牌不出现在日志/帮助/错误信息中（只允许脱敏指纹如 sha256 前 8 位 hex 或 `***`）；不写入任何本地文件。
- 不监听任何本地端口；不提供 GUI/交互提示。

### 6.2 退出码

| 退出码 | 含义 | 是否重试 |
|---|---|---|
| `0` | 正常退出（SIGINT/SIGTERM，≤2s） | — |
| `1` | 其他致命本地错误（如协议版本不兼容 `BAD_VERSION`/`PROTOCOL_ERROR`/`INTERNAL` 拒绝、内部初始化失败） | 否 |
| `2` | 令牌被拒绝（`SERVER_REJECT AUTH_FAILED`，含令牌被轮换/改错/属于其他实例） | 否 |
| `3` | 服务端 TLS 证书/主机名校验失败（未信任自签且未 `--tls-ca`/`--insecure`，或主机名不匹配） | 否 |
| `4` | 参数/用法错误 | 否 |

DNS 失败、TCP 连接被拒/超时、TLS 握手网络错误、已认证后的连接断开/心跳超时/服务端停止、`SERVER_REJECT(INSTANCE_UNAVAILABLE)` → 可重试，不退出，按退避重连。

### 6.3 重连与日志

- 退避（秒）：`1, 2, 4, 8, 16, 30, 30, …`；收到 `SERVER_AUTH_OK` 后重置；退避等待可被退出信号打断立即退出 0。每次重连重新 TCP/TLS/`CLIENT_HELLO` 认证。
- 目标连接复用：客户端到实例固定目标按 `(targetScheme, targetHost, targetPort, targetTlsInsecure)` 维护有界 HTTP/1.1 keep-alive 空闲连接池（每 key 最多 4 条、总上限 8 条、空闲 90s 过期）；顺序请求优先复用同一连接，并发请求各自使用连接；仅当响应完整正常读完（Content-Length/chunked 终止块/无体）、响应允许持久连接（HTTP/1.1 未带 `Connection: close` 或 HTTP/1.0 `keep-alive`）且连接未被关闭时回池；`Connection: close`、响应中途错误/取消/超时、SSE/流式响应一律关闭底层连接不复用；隧道连接结束/周期重连时清空并关闭池中空闲连接；仅当复用的空闲连接在请求尚未派发前不可用时改用新连接发送一次（不重试已发送请求）。HPX3 wire 不变。
- 周期性重连（空闲窗口）：认证成功后为本次连接随机选择生存期 `uniform(2h, 6h)`（避免单条 TLS 长连接寿命过长形成固定指纹）；到期后进入 draining，等待所有在途请求完成且连接连续空闲 2s 后才主动优雅关闭当前连接，短暂随机延迟 `[0, 2s]` 后按正常流程重连（不计失败、不进入退避序列；认证成功后重新随机下一次生存期并重置退避）。draining 期间仍正常接收/处理新请求（不打断在途请求/SSE），持续有流量时重连顺延到下一个空闲窗口；退出信号仍立即打断并退出 0。
- 日志：按行可读文本到 stdout（或 stderr），含 UTC 时间（毫秒）、级别、事件语义：连接中、TLS 握手完成、认证成功、令牌被拒、证书校验失败、断开原因、第 n 次退避重试、正常退出等。不打印请求体、`Authorization`/`Cookie`、完整令牌。
- `--insecure` 启动时打印一次 warn 级别"已跳过服务端证书校验（不安全，仅用于测试）"；未使用时无该警告。
- 信号：`Ctrl+C`（SIGINT）与 Unix SIGTERM → 取消连接/重试等待 → 退出码 0。

### 6.4 示例

```powershell
# 自签服务端 + 测试（不校验证书；会告警）
$env:HTTPPROXY_TUNNEL_TOKEN = '<43字符tunnelToken>'
.\target\release\httpx-client.exe --server-host 127.0.0.1 --server-port 20002 --client-id qa-1 --insecure

# 正式/测试 CA 校验
.\target\release\httpx-client.exe --server-host proxy.example.com --server-port 20002 `
  --tls-ca .\certs\ca.pem --client-id prod-1
```
> 从 `new/` 目录启动服务端时默认 `staticDir=./web/out`；如从其他目录启动请显式 `--static-dir D:\proxy\new\web\out`（或先构建前端并把 `web/out` 放在 cwd 下）。

---

## 7. 日志、审计与指标文件

### 7.1 运行日志（`<dataDir>/logs/server.log`）
- 格式：JSON Lines；每行一个 JSON object：`{"ts":"<UTC RFC3339 毫秒>","level":"info|warn|error|debug|trace","module":"<固定模块名>","message":"<文本>","instanceId":<可选>,"requestId":<可选>,"clientId":<可选>}`；`instanceId` 为 UUID 字符串或省略；`requestId` 为字符串或省略；`clientId` 为字符串或省略。`module` 使用 architecture §5.5 的固定集合（`auth, config, instance, tunnel, proxy, access, client, metrics, storage, admin, audit, startup` 等）。
- 轮转：当前文件 ≥16 MiB 时 `server.log.1…10` 顺序后移，最旧删除；`logRetentionDays` 清理（启动+每小时）删除 mtime 早于 `now − days` 的轮转文件/旧日志（当前活动文件不删）。
- `logLevel`：控制写入的最低级别（默认 info；热更新）；`GET /api/logs` 的 `level` 参数在已记录日志上取最低级别。默认 `info` 即可见启动、登录/封禁、实例、配置、客户端接入/断开、代理访问、热加载、指标存储失败等事件。
- stdout：同时输出人类可读格式（UTC 时间、级别、模块、消息）；测试可重定向。
- 脱敏：日志绝不写入口令、会话 ID、CSRF、完整 tunnelToken、Authorization/Cookie、请求/响应体原文；访问日志只记无 query 的 path、方法、状态、耗时、响应字节、来源 IP、实例 ID；配置更新只记字段名。`--log-level trace` 同样遵守。

### 7.2 审计（`<dataDir>/audit/audit.jsonl`）
- JSON Lines；每行 = `GET /api/audit` 的单个 item（字段 `id`(数字，递增)、`ts`、`actor`、`sourceIp`、`action`、`target`、`result`、`detail`(object)）；追加写 + `sync_data`；启动读取全部行到内存，`next_id = max(id)+1`（空则 1）。
- 保留期：`auditRetentionDays`（默认 90；启动+每小时清理）删除 `ts < now − days` 的事件并原子重写文件（先内存/文件一致；写失败保留旧文件下轮重试）。
- 不可篡改：无更新/删除 API/UI；文件手工删除/截断属运维操作（不在契约保证内）。字段/action/detail 规范见 `api-contract.md` §4.10。

### 7.3 指标（`<dataDir>/metrics/metrics.db`）
- SQLite；WAL；DDL/表/视图/写入规则见 architecture §10.3 与 requirements R-108；`metricsRetentionDays`（默认 7）到期清理四表（写线程每小时至少一次）。数据库不可写时服务仍运行：`storage.writeFailures`/日志错误；恢复可写后新周期继续写。
- 进程停止时排空有界队列后关闭；强制杀进程可能丢最后未落盘周期（不影响已确认配置/审计/封禁）。

---

## 8. TLS 证书与密钥

| 项 | 规则 |
|---|---|
| 配置来源 | `tlsCertFile` + `tlsKeyFile` 均非 null：PEM 证书链（含叶证书，按叶→中间顺序）与 PEM 私钥（PKCS#8/PKCS#1/SEC1，rustls-pemfile 读取）；相对路径相对 `dataDir`，或绝对路径。均 null：使用自动自签 `tls/self-signed.crt` + `tls/self-signed.key`。 |
| 自动生成 | 首次需要时（文件不存在）由 `rcgen`（ring 后端）生成：自签叶证书，SAN `DNS:localhost`、`IP:127.0.0.1`、`IP:::1`；有效期 3650 天；密钥 ECDSA P-256（或 RSA 2048，实现固定并在 README 记录）；PEM 落盘（Unix 私钥权限 0600）。已存在且有效 → 复用。存在但无法解析/配对 → 启动失败（提示删除两文件以重新生成）。 |
| 使用面 | 管理入口、所有实例 `proxyPort`、所有实例 `tunnelPort` 共用同一 `ServerTlsMaterial`（启动时加载）；`tlsCertFile/tlsKeyFile` 保存时校验但不替换运行中材料，重启生效（`pendingRestart`）。管理/代理入口使用不协商 ALPN 的 `acceptor`（保持 HTTP/1.1 服务语义）；隧道入口使用独立的 `tunnel_acceptor`：声明 ALPN `h2`/`http/1.1`（仅降低 TLS 指纹特征，应用层仍为 HPX3 自定义协议，不做 HTTP/2），并显式启用容量 256 的内存会话恢复存储与 TLS 1.3 tickets，支持客户端周期重连后走 session resumption；客户端连接器同样声明 ALPN `h2`/`http/1.1` 并启用有界内存会话恢复缓存（同一 connector 重连复用）。 |
| 校验 | 保存 PATCH 时：文件可读、PEM 解析成功、证书与私钥匹配（构造 rustls `ServerConfig::with_single_cert`）；失败 422。启动时同样校验，失败退出 1。API/日志/审计只暴露路径，不返回私钥/证书内容。 |
| 客户端信任 | 管理台浏览器/测试客户端信任自签证书（或跳过校验）；`httpx-client` 默认系统根，`--tls-ca <PEM>` 替换信任锚，`--insecure` 跳过（告警）。`--server-host` 必须匹配证书 SAN（自签证书默认支持 `localhost`/`127.0.0.1`/`::1`）。 |
| 正式公网部署 | 推荐用公共 CA（如 Let's Encrypt，经外部工具签发/续期后把 fullchain 与 privkey 路径配到 `tlsCertFile/tlsKeyFile`）的 PEM；替换后重启服务端；首版无 ACME/热加载证书（R-150 后续）。 |
| 目标侧 TLS | 客户端到目标的 HTTPS 证书默认用系统信任根校验 `targetHost`；`targetTlsInsecure=true` 仅跳过目标校验（实例配置，热生效新请求；变更后服务端断连重连取新 AUTH_OK）；与隧道/管理证书无关。 |

---

## 9. 备份、恢复、升级与排障

### 9.1 备份（停机或文件系统快照，保证跨文件一致）
- 备份整个 `<dataDir>`：`server.json`、`instances.json`、`bans.json`、`tls/`、`audit/`、`logs/`、`metrics/`（可单独排除 `logs`/`metrics` 若只需配置/安全状态）。
- **敏感内容**：`tls/self-signed.key`（或配置的私钥文件）、`instances.json`（含 `tunnelToken`）、`audit/audit.jsonl`（含 IP/操作记录）按秘密保护；备份加密/访问控制。
- 建议在变更前额外复制 `server.json`/`instances.json`/`bans.json`；原子写已防半写，但人为误编辑仍可从备份恢复。

### 9.2 恢复/灾难处理
1. 停止服务端；用备份覆盖 `<dataDir>` 对应文件（保持同版本；跨版本恢复见 9.3）；确保权限/UTF-8。
2. 若仅 `instances.json` 损坏且无备份：启动会失败并指明条目/字段；可将其改名为 `instances.json.bak` 后启动（视为空列表）再重建实例；或按错误修复 JSON。
3. 若 `server.json` 损坏：修复 JSON 或删除之（重启回到默认值；已有配置需重新设置）。
4. 若 `bans.json` 损坏：修复/删除（运行中删除→清空重建；启动时坏文件→空状态启动）；不影响其他功能。
5. 若 `tls/self-signed.*` 损坏：删除两个文件后重启（自动重新生成；客户端需重新信任/使用 `--insecure`）；或配置正式 PEM。
6. 若 `metrics/metrics.db` 损坏：停止服务端后移走 `metrics/` 目录；重启自动重建空库（历史趋势丢失，不影响配置/业务）；日志/审计可独立保留。
7. 启动失败退出码 1：查看 stderr/`logs/server.log` 最后错误；常见原因：端口被占用、`instances.json` 校验失败、PEM 不匹配、`dataDir` 不可写、`adminPort` 与实例端口冲突。修复后重启；个人排查可临时 `--admin-port` 指定空闲端口（不会修改持久化配置）。

### 9.3 升级与迁移
- 升级：停机 → 备份 → 替换二进制/前端产物 → 启动；`server.json`/`instances.json` 缺失的新字段按默认补全，已有值保留；`version` 变化记入日志。`instances.json` 中未知字段忽略。如未来 `version` 不兼容，启动失败并提示，不静默迁移。
- **不支持**从 origin Java 版本迁移旧 `keystore.jks`/`ip-whitelist.txt`/`compression-level.txt`/旧 `metrics.db`（R-145）；如需迁移请按新格式手工重建（旧白名单条目可作为实例 `ipWhitelist`；旧压缩级别可作为 `compressionLevel`）。

### 9.4 排障速查

| 现象 | 检查 |
|---|---|
| 管理入口打不开 | 进程是否启动（退出码/日志）；`adminBind/adminPort` 是否被 CLI 覆盖；防火墙；是否用了 HTTPS；证书信任（自签） |
| 登录 429 | `GET /api/bans` 看记录与 `bannedUntil`；按 §5.5 调整文件或等待；确认是否共享出口 IP |
| 实例 start 409 `PORT_IN_USE` | `GET /api/instances/{id}` 的 `lastError`；端口是否被其他进程占用；IPv6 降级提示 |
| 代理请求 503 `NO_CLIENT_CONNECTED` | 实例 running 且当前无客户端时会先等待约 3s 重连窗口（客户端接入/重连即可成功）；仍失败时检查 `connectedClients`、客户端是否在运行/认证被拒（客户端退出码 2/3）、`--server-host/port/token`、证书信任 |
| 代理 502/504 | 目标是否可达；`targetScheme/host/port`；`targetConnectTimeoutMs/targetResponseHeaderTimeoutMs`；目标 TLS 信任（`targetTlsInsecure`）；隧道客户端日志 |
| 白名单 403 | 实例 `ipWhitelist` 是否包含来源 IP（注意代理/NAT 后真实来源 IP）；管理入口不受白名单影响 |
| 隧道客户端无法连接 | 实例 `tunnelIpWhitelist` 是否包含客户端出口 IP（日志中搜索“隧道客户端 IP 不在白名单”可见被拒 `client_ip`）；为空时默认拒绝所有隧道客户端；管理入口与代理入口的 `ipWhitelist` 均不影响它 |
| 配置保存后未生效 | 是否"重启生效"字段（看 `pendingRestart`）；是否进程带 CLI 覆盖；是否请求为 422/409（看 `error.details`） |
| 外部改 `bans.json` 不生效 | JSON 是否合法（看审计 `bans.reload` failure/日志）；保存后等待 ≤2s；是否改错 `dataDir` |
| 指标页无数据 | `metricsEnabled`；是否等到首个周期（默认 10s，可设 1 秒验收）；实例筛选；`GET /api/metrics/snapshot` 直接看 |
| 日志/审计页为空 | 是否已登录且请求返回 200；`dataDir` 路径；保留期清理；查看对应文件 |

---

## 10. origin 配置项映射（只读参照）

完整对照表见 `requirements.md` 附录 A.2；要点：origin `httpsPort/tcpPort` → 实例 `proxyPort/tunnelPort`（创建必填）+ `adminPort`；`keystore.jks` → `tlsCertFile/tlsKeyFile`（或自签）；`ip-whitelist.txt` → 实例 `ipWhitelist`；`compression-level.txt` → 实例 `compressionLevel`（默认 12）；`httpproxy.metrics.enabled/interval.seconds/retention.days/maxIps/maxPaths/storeTopIps/storeTopPaths` → 同名新配置（camelCase）；`metrics.file/fileTopIps/fileTopPaths` → 不再存在（R-154 后续）；`metrics.db` → 固定 `<dataDir>/metrics/metrics.db`；log4j2 INFO → `logLevel/logRetentionDays/auditRetentionDays`；心跳 30s 常量 → 实例 `heartbeatIntervalSeconds`。旧文件不被读取。

---

## 11. 验收配置速查（QA 常用）

| 目的 | 设置 |
|---|---|
| 快速看到指标/落库 | `PATCH /api/config {"metricsIntervalSeconds":1}`（范围 1–3600；≤2s 生效） |
| 快速测试会话过期 | `PATCH /api/config {"sessionTtlSeconds":10}` 后新登录；`expiresAt≈now+10s`；到期后 401 |
| 快速心跳/半开检测 | 实例 `heartbeatIntervalSeconds=1`（新建连接生效）；发送间隔随机 `[0.5,1.5]s`、空闲才发，死连接判定约 3s+容差 |
| 快速 SSE 超时/大 Body 测试 | 实例 PATCH `maxRequestBodyBytes=1024`（测 413；变更后等待重连生效）、`maxConcurrentRequests=2`（测 503 `CONCURRENCY_LIMIT`）、`targetResponseHeaderTimeoutMs=300`（测 504；变更后等待重连生效并断言耗时窗口） |
| 白名单拒绝/放行 | 实例 PATCH `ipWhitelist=["10.0.0.0/8"]`（本机 127.0.0.1 → 403）→ 改为 `["127.0.0.1"]` 或 `[]` → ≤2s 放行 |
| 暴露压缩级别 | 实例 PATCH `compressionLevel=22` → 新建客户端连接/重连后请求；指标 `tunnel.compressionLevel=22, window="4MB"` |
| 测试令牌轮换 | `POST /api/instances/{id}/token/rotate`；旧客户端退出码 2；新令牌连接成功 |
| 测试热加载 10 分钟档到期 | 触发 10 分钟封禁 → 改 `bans.json` 中该记录 `bannedUntil` 为过去 → 保存 → ≤2s 后登录/继续错误测试 |
| 用 `--admin-port` 启动测试服务 | `.\target\release\httpx-server.exe --data-dir <tmp> --admin-port <free> --static-dir D:\proxy\new\web\out`；`GET /api/config` 的 `effective.adminPort` 为测试端口、`pendingRestart` 含 `adminPort`（`values` 仍 9443）——属预期 |
| 快速重置某 IP 计数 | 成功登录一次，或编辑/删除 `bans.json` 中该 IP 记录（热加载），或换 `::1`/新 `dataDir` |

---

*config.md v1.0 冻结；字段/默认值/格式变更按 `requirements.md` §8 CR。t125 非破坏性内部文档 CR（2026-12-21，依 SE t123 裁定）仅澄清热字段断连重连与目标错误阶段分类；字段名/默认值/范围不变，不改用户需求/wire。*