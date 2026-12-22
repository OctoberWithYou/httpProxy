# 管理 REST API 与数据面 HTTP 契约（v1）

| 项目 | 内容 |
|---|---|
| 文档 ID | `API-HTTPPROXY-ADMIN-V1` |
| 版本 | v1.0（2026-12-20） |
| 作者 / 归属 | SE（t2）；实现 owner：backend-control（管理 API）/ backend-core（数据面） |
| 上游 | `requirements.md` §6（基线）、`architecture.md` §6/§7/§8/§9/§10、`config.md`、`protocol.md` |
| 适用范围 | 管理入口 `https://<adminBind>:<adminPort>/api/*`（同源）；实例 `proxyPort` 的代理数据面（§5） |

> 本文件**冻结** requirements §6 中所有字段名、状态码、错误码与语义，并补齐请求/响应示例、过滤/分页边界与校验细节。实现可以**追加**可选字段（不得改名、删除或改变既有字段语义）；任何语义/字段名变更按 `requirements.md` §8 走 CR。前端 `web/src/lib/types.ts` 必须与本文件一致。

---

## 1. 通用约定

### 1.1 传输与编码
- 仅 HTTPS（管理入口 TLS 1.2/1.3）；HTTP 明文到管理端口无响应。客户端（浏览器/测试）需信任服务端证书（自签场景可跳过校验）。
- Base：同源相对路径 `/api`；无版本前缀。请求/响应 UTF-8 JSON；带请求体的请求设置 `Content-Type: application/json`（服务端可宽容缺失，但体必须是合法 JSON）。响应 `Content-Type: application/json; charset=utf-8`（`204` 与静态资源除外）。
- 管理 JSON 请求体上限 **1 MiB**；超出 → `413` JSON 错误信封 `PAYLOAD_TOO_LARGE`（管理 API 与数据面共用该 code 文本）。
- 不返回任何 CORS 头；不做 JSONP；所有响应（含管理 API、静态、错误）带：`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`。

### 1.2 认证与 CSRF
- 会话 Cookie：`httpx_admin_session=<64 hex>`；属性 `Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=<sessionTtlSeconds>`。登录成功响应 `Set-Cookie`；登出 `Set-Cookie: httpx_admin_session=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0`。
- 公共端点（无需会话）：`POST /api/auth/login`、`GET /api/auth/session`、`GET /api/health`、非 `/api` 静态资源。
- 其余 `/api/*` 一律需要有效会话 → 缺失/无效/过期/已注销：`401 UNAUTHENTICATED` JSON。
- **状态变更方法**（`POST`/`PUT`/`PATCH`/`DELETE`，`POST /api/auth/login` 除外）还需 `X-CSRF-Token: <session.csrfToken>`（来自登录响应或 `GET /api/auth/session`）。判定顺序：**先认证（401）后 CSRF（403）**；有效会话但缺/错 CSRF → `403 CSRF_INVALID`，不产生副作用、不写成功审计。
- 未知 `/api/*`：已认证 → `404 NOT_FOUND` JSON；未认证 → `401 UNAUTHENTICATED`。绝不回退 HTML。
- 已定义路径但方法不符 → `405 METHOD_NOT_ALLOWED`，带 `Allow` 头，体为错误信封（`POST /api/auth/login` 非 POST → `Allow: POST`）。

### 1.3 错误信封与状态码
```json
{
  "error": {
    "code": "VALIDATION_FAILED",
    "message": "请求参数校验失败",
    "details": [
      {"field": "metricsIntervalSeconds", "message": "必须在 1–3600 之间"}
    ]
  }
}
```
- `details` 仅在校验/冲突类错误出现（每项 `field` 用规范字段名或查询参数名；`message` 可读中文）。
- 状态码语义：`400 BAD_REQUEST`（JSON 语法错误/请求体不是对象/不可解析）、`401 UNAUTHENTICATED`、`401 INVALID_CREDENTIALS`（登录凭据错误且未触发封禁）、`403 CSRF_INVALID`、`404 NOT_FOUND`、`405 METHOD_NOT_ALLOWED`、`409 PORT_CONFLICT | PORT_IN_USE | NAME_CONFLICT | INSTANCE_RUNNING`、`413 PAYLOAD_TOO_LARGE`（请求体过大，含管理 API 1 MiB 上限）、`422 VALIDATION_FAILED`、`429 IP_BANNED`、`500 INTERNAL_ERROR`（不泄露堆栈/路径/秘密）。
- 登录 401/429 在错误信封外**额外**带顶层字段（§4.1）。

### 1.4 时间、ID、查询参数与分页
- 时间：UTC RFC3339 字符串，毫秒 3 位 + `Z`（如 `2026-12-20T12:00:00.000Z`）；`ts`（指标）为 epoch 秒整数。解析输入 `from/to` 接受 RFC3339（带 `Z` 或偏移，统一转 UTC）。
- `id`：实例为服务端生成 UUID v4 字符串；审计为十进制整数字符串（`"1"`、`"2"`…）或整数（本契约固定为**数字** `id: 1`，见 §4.10）；日志无 id，用 cursor。
- 列表分页（`/api/logs`、`/api/audit`）：`limit` 默认 `100`，范围 `1..=500`（非整数/越界 → 422，`details[].field="limit"`）；`cursor` 为不透明 base64url 字符串（来自上一响应 `nextCursor`；无效 → 422，`details[].field="cursor"`）；响应 `{"items":[...],"nextCursor":"<string>"|null}`；`nextCursor=null` 表示无更多。分页按 `(时间/序号 倒序)`，在无并发写入的稳定数据上不重不漏。
- `from`/`to`：闭区间；非法时间 → 422（`field="from"/"to"`）。未知查询参数忽略；已知参数非法值一律 422。
- `q`：大小写不敏感子串匹配（Unicode 按小写比较）。

---

## 2. 管理 API 错误码表

| HTTP | `error.code` | 触发场景 | 备注 |
|---|---|---|---|
| 400 | `BAD_REQUEST` | JSON 语法错误；请求体不是 JSON object；缺必需字段导致结构不可解析 | 登录缺字段为 400 不计数 |
| 401 | `UNAUTHENTICATED` | 缺/无效/过期/已注销/因封禁失效的会话 | 未知 `/api/*` 未认证亦此 |
| 401 | `INVALID_CREDENTIALS` | 登录凭据错误且本次未触发封禁 | 附 `failedCount/remainingAttempts` |
| 403 | `CSRF_INVALID` | 有效会话的写请求缺/错 `X-CSRF-Token` | 无副作用 |
| 404 | `NOT_FOUND` | 实例/路由不存在；`?instanceId=` 不存在；历史/快照查询未知实例 | JSON |
| 405 | `METHOD_NOT_ALLOWED` | 路径存在但方法不允许 | 附 `Allow` |
| 409 | `PORT_CONFLICT` | 实例端口或 `adminPort` 与其他监听端口配置冲突 | `details` 指字段 |
| 409 | `PORT_IN_USE` | `start` 时 OS 绑定失败（被外部进程占用） | 实例保持 stopped + lastError |
| 409 | `NAME_CONFLICT` | 实例名称（trim、大小写不敏感）重复 | — |
| 409 | `INSTANCE_RUNNING` | 对 running 实例 PATCH 结构字段 / DELETE | 整单拒绝 |
| 413 | `PAYLOAD_TOO_LARGE` | 管理 JSON 体 >1 MiB | 管理 API；数据面同名 code 见 §5.2 |
| 422 | `VALIDATION_FAILED` | 字段/查询参数 类型、范围、枚举、格式非法；未知/只读字段；无效 cursor | `details[]` 列出字段 |
| 429 | `IP_BANNED` | 登录触发封禁或锁定期内尝试 | 附 `ban`；临时封禁带 `Retry-After` |
| 500 | `INTERNAL_ERROR` | 未预期错误/持久化失败（落盘/审计失败等） | 通用消息；详情仅日志 |

---

## 3. 认证入口一览

| 方法/路径 | 认证 | CSRF | 说明 |
|---|---|---|---|
| `POST /api/auth/login` | 公共 | 否 | 登录（唯一免会话状态变更端点） |
| `GET /api/auth/session` | 公共（校验 Cookie） | — | 当前会话/CSRF 查询 |
| `POST /api/auth/logout` | 会话 | 是 | 注销当前会话 |
| `GET /api/health` | 公共 | — | 健康/版本 |

---

## 4. 资源端点

### 4.1 登录 `POST /api/auth/login`

请求体（`application/json`）：
```json
{"username": "admin", "password": "Liang12123"}
```
- `username`、`password` 必须存在且为字符串；多余字段忽略。JSON 非法/非对象/缺字段/非字符串 → **400 `BAD_REQUEST`**，不计数、不改变封禁状态、不延长锁定。
- 空字符串是合法字符串 → 按凭据错误处理（计失败；R-13 AC-13.2）。用户名/口令均区分大小写、精确匹配。
- 判定基于 TCP 来源 IP（规范化，忽略 `X-Forwarded-For` 等头）。

**成功 `200`**（响应头含 `Set-Cookie: httpx_admin_session=...; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=<TTL>`）：
```json
{
  "user": {"username": "admin", "role": "admin"},
  "csrfToken": "5f0c…64位hex…a9",
  "expiresAt": "2026-12-21T00:00:00.000Z"
}
```
- `expiresAt = 登录成功时刻 + 当前 sessionTtlSeconds`；`csrfToken` 与会话绑定；每次登录新会话/新 token。

**凭据错误、未触发封禁 `401`**：
```json
{
  "error": {"code": "INVALID_CREDENTIALS", "message": "用户名或密码错误"},
  "failedCount": 2,
  "remainingAttempts": 3
}
```
- `failedCount` = 本次失败后的累计次数（1–4、6–9、11–14）；`remainingAttempts = nextThreshold − failedCount`，`nextThreshold` 为 5（n<5）/10（5≤n<10）/15（10≤n<15）。不签发 Cookie。
- 提示统一，不区分用户名或口令错误。

**触发封禁或锁定期内 `429`**（临时封禁示例）：
```json
{
  "error": {"code": "IP_BANNED", "message": "登录失败次数过多，当前 IP 已被封禁"},
  "ban": {
    "ip": "127.0.0.1",
    "failedCount": 5,
    "permanent": false,
    "lockedUntil": "2026-12-20T12:01:00.000Z",
    "retryAfterSeconds": 60
  }
}
```
响应头：`Retry-After: <整数秒 ≥1>`（= `ceil((lockedUntil − now)/1s)`，测试允许 ±1s 取整差）。永久封禁：
```json
{
  "error": {"code": "IP_BANNED", "message": "登录失败次数过多，当前 IP 已被永久封禁"},
  "ban": {"ip": "127.0.0.1", "failedCount": 15, "permanent": true, "lockedUntil": null, "retryAfterSeconds": null}
}
```
永久封禁无 `Retry-After` 要求（建议不返回）。

**行为矩阵（来源 IP 视角）**：

| 当前状态 | 请求 | 结果 | 计数/记录变化 |
|---|---|---|---|
| 未锁定，count∈{0,1,2,3} | 错误凭据 | 401（failedCount=n+1） | n+1；1–4 不封禁 |
| 未锁定，count=4 | 错误凭据 | **429**，1 分钟封禁（`bannedUntil=now+60s`） | 5；`banStage=1m`；失效该 IP 会话 |
| 未锁定，count∈{5..8}（前次已到期） | 错误凭据 | 401（failedCount=n+1） | 6–9 |
| 未锁定，count=9 | 错误凭据 | **429**，10 分钟封禁（`now+600s`） | 10；`banStage=10m`；失效该 IP 会话 |
| 未锁定，count∈{10..13}（已到期） | 错误凭据 | 401 | 11–14 |
| 未锁定，count=14 | 错误凭据 | **429**，永久封禁 | 15；`permanent=true`；失效该 IP 会话 |
| 未锁定（任意 count） | 正确凭据 | **200** | 删除该 IP 记录（清零） |
| 锁定中（临时未到期或永久） | 任意凭据（正确/错误） | **429** `IP_BANNED` | 不变（不计数、不延长、不升级） |
| 锁定中 | 非法 JSON/缺字段 | 400 `BAD_REQUEST` | 不变 |
| 任意 | JSON 语法错误 | 400 | 不变 |

> 第 5/10/15 次失败**本身**返回 429（不是 401）。锁定期内合法 JSON 的任何登录（含正确口令）一律 429；不正确口令不延长 `lockedUntil`。

### 4.2 会话 `GET /api/auth/session` 与登出 `POST /api/auth/logout`

**`GET /api/auth/session`**
- 有效会话 → `200`：
```json
{
  "authenticated": true,
  "user": {"username": "admin", "role": "admin"},
  "csrfToken": "5f0c…64位hex…a9",
  "expiresAt": "2026-12-21T00:00:00.000Z"
}
```
- 无/无效/过期会话 → `401`：`{"error":{"code":"UNAUTHENTICATED","message":"未登录或会话已过期"}}`。

**`POST /api/auth/logout`**（需会话 + `X-CSRF-Token`）
- 成功 → `204`（无体），`Set-Cookie` 清除 Cookie（见 §1.2）；服务端移除该会话（仅当前会话）；其他会话不受影响；审计 `auth.logout`。
- 缺少/错误 CSRF → `403 CSRF_INVALID`（会话仍有效）；未认证 → `401`。

### 4.3 健康 `GET /api/health`

公共，无敏感信息：
```json
{"status": "ok", "version": "0.1.0"}
```
HTTP 200；`version` 非空（来自服务端包版本）。

---

### 4.4 实例 `/api/instances`

#### Instance 对象（全部端点统一外形）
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
  "tunnelIpWhitelist": [],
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
- 字段/类型/默认/校验见 `config.md` §4；所有字段始终出现（`lastError` 为 `null` 或字符串）。`tunnelToken` 在列表、详情、创建、更新、start/stop、rotate 的响应中均完整返回（仅需登录的管理 API；不出现于其他任何地方）。
- `status.state` 稳定值 `"stopped"`/`"running"`；进行中可短暂 `"starting"`/`"stopping"`；`since` 为进入当前状态的 UTC 时间；`lastError` 为最近一次启动失败原因（成功 start/stop 后清空为 null）；`connectedClients` 为已认证在线客户端数（≤2s 反映变化）。
- `desiredState`：`"stopped"`/`"running"`（由 start/stop 驱动，只读持久化）。

#### 端点

| 方法/路径 | 请求体 | 成功 | 说明 |
|---|---|---|---|
| `GET /api/instances` | — | `200 {"items":[Instance,...]}` | 按创建时间升序 |
| `POST /api/instances` | `InstanceCreate` | `201 Instance` | 初始 `status.state="stopped"`、`desiredState="stopped"`、`connectedClients=0`、`since=now` |
| `GET /api/instances/{id}` | — | `200 Instance` | 不存在 404 |
| `PATCH /api/instances/{id}` | `InstancePatch`（部分） | `200 Instance` | 原子校验/应用；规则见下 |
| `DELETE /api/instances/{id}` | — | `204` 无体 | 仅 stopped；running → 409 `INSTANCE_RUNNING` |
| `POST /api/instances/{id}/start` | 无（空体或 `{}` 均可） | `200 Instance`（`state="running"`） | 已 running → 幂等 200；绑定失败 → 409 `PORT_IN_USE` |
| `POST /api/instances/{id}/stop` | 无 | `200 Instance`（`state="stopped"`） | 已 stopped → 幂等 200（`since` 不变） |
| `POST /api/instances/{id}/token/rotate` | 无 | `200 Instance`（新 `tunnelToken`） | running/stopped 均可；旧隧道断开 |

**`POST /api/instances` 请求体**：
- 必填：`name`、`proxyPort`、`tunnelPort`、`targetHost`、`targetPort`。
- 可选（缺省取默认）：`targetScheme`（`"http"`）、`ipWhitelist`（`[]`）、`tunnelIpWhitelist`（`[]`）、`compressionLevel`（`12`）、`tunnelToken`（省略则服务端生成 43 字符 base64url；显式提供按 `config.md` 校验）、`maxRequestBodyBytes`（`67108864`）、`maxConcurrentRequests`（`1024`）、`heartbeatIntervalSeconds`（`30`）、`targetConnectTimeoutMs`（`10000`）、`targetResponseHeaderTimeoutMs`（`60000`）、`targetTlsInsecure`（`false`）。
- 只读/未知字段（`id`、`status`、`desiredState` 等）出现 → 422（`details[].field` 为该键）。JSON 非对象 → 400。
- 字段类型/范围严格校验（§`config.md` §3/§4）：任何一项非法 → 422（`details[]` 可多项），不创建。
- 名称冲突（trim、忽略大小写）→ 409 `NAME_CONFLICT`；端口冲突（互异、与生效 `adminPort`/待重启 `values.adminPort`/其他实例任一端口）→ 409 `PORT_CONFLICT`（details 指字段）。
- 目标不探测：`targetHost` 可暂不可达，创建/启动不连接目标。

**`PATCH /api/instances/{id}`**：
- 部分更新（只提交要改字段；未出现字段不变）；未知/只读字段 → 422；无变化 → 200 返回当前视图（无副作用）。
- 校验全部通过后原子应用；任一失败不产生任何变更（同请求中的合法字段也不生效）。
- 结构字段（`proxyPort`、`tunnelPort`、`targetScheme`、`targetHost`、`targetPort`）：`running` 时若提交了与当前不同的值 → **409 `INSTANCE_RUNNING`**（整单拒绝）；显式提交相同值视为未修改。`stopped` 时可改，下次 start 生效。
- 热字段（`name`、`ipWhitelist`、`tunnelIpWhitelist`、`compressionLevel`、`tunnelToken`、`maxRequestBodyBytes`、`maxConcurrentRequests`、`heartbeatIntervalSeconds`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure`）：`stopped`/`running` 均可改；`running` 时 ≤2s 对新请求/新连接生效。`tunnelToken` 变化时旧隧道立即被服务端断开（见 §4.4.1）。
- `ipWhitelist`/`tunnelIpWhitelist` 规范化：去首尾空白，丢弃空白项与 `#` 开头项，保留其余顺序；非法项 → 422（details 指对应字段）；规范化后 `[]` 表示默认拒绝（`tunnelIpWhitelist` 约束 tunnelPort 隧道客户端来源 IP，拒绝发生在 TLS 握手/认证前并记录 warn 日志；需显式通配如 `0.0.0.0/0`、`::/0` 才放行全部）。
- 名称变更查重 → 409 `NAME_CONFLICT`；端口变更查冲突 → 409 `PORT_CONFLICT`。
- 成功 200 返回完整 `Instance`；审计 `instance.update`（detail `changedFields` 为实际变化字段名数组；`tunnelToken` 只记 `"tunnelToken":"changed"` 或字段名，不含值）。

**`start` 失败响应**（409）：
```json
{"error":{"code":"PORT_IN_USE","message":"实例端口绑定失败","details":[{"field":"tunnelPort","message":"端口 20002 已被占用或无法绑定"}]}}
```
- 实例保持 `status.state="stopped"`、`desiredState="stopped"`、`lastError` 非空；不残留半开监听；审计 `instance.start` result=`failure`、detail `errorCode="PORT_IN_USE"`。释放外部占用后可再次 start 成功。running 时重复 start → 200（不改 `since`/连接）。

**`stop`**：返回 200 时两端口已关闭可重绑、`connectedClients=0`、`state="stopped"`、`desiredState="stopped"`、`lastError=null`；已在途请求最多 3s 宽限后强制中止；幂等。

**`token/rotate`**：生成新 43 字符 base64url 令牌；旧令牌新连接被拒（认证失败，`SERVER_REJECT AUTH_FAILED`）；既有隧道在 ≤2s 内被服务端断开；`connectedClients` 相应变为 0；新令牌立即可用；审计 `instance.token.rotate`（detail 只记 `rotated:true`，不含令牌）。

#### 4.4.1 错误/审计补充
- 404/409/422/401/403 的优先级：认证(401) → CSRF(403) → 资源存在(404) → 请求体语法(400) → 字段/规则校验(422) → 冲突(409) → 业务失败(start 的 409 PORT_IN_USE、running 的 409 INSTANCE_RUNNING)。`DELETE running` 的 `INSTANCE_RUNNING` 在资源存在后判定。
- 审计（成功类）：`instance.create`、`instance.update`、`instance.delete`、`instance.start`、`instance.stop`、`instance.token.rotate`，`actor="admin"`、`sourceIp` 实际来源、`target="instance:<id>"`；`instance.start/stop` 失败亦记 `result="failure"`。

---

### 4.5 服务端配置 `/api/config`

#### `GET /api/config`（需会话）200
```json
{
  "values": {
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
  },
  "effective": {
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
    "metricsStoreTopPaths": 100,
    "dataDir": "D:\\proxy\\new\\data",
    "staticDir": "D:\\proxy\\new\\web\\out",
    "metricsDbPath": "D:\\proxy\\new\\data\\metrics\\metrics.db",
    "version": "0.1.0"
  },
  "pendingRestart": [],
  "applyMode": {
    "adminBind": "restart",
    "adminPort": "restart",
    "tlsCertFile": "restart",
    "tlsKeyFile": "restart",
    "sessionTtlSeconds": "hot",
    "logLevel": "hot",
    "logRetentionDays": "hot",
    "auditRetentionDays": "hot",
    "metricsEnabled": "hot",
    "metricsIntervalSeconds": "hot",
    "metricsRetentionDays": "hot",
    "metricsMaxIps": "hot",
    "metricsMaxPaths": "hot",
    "metricsStoreTopIps": "hot",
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
- `values`：持久化的 15 个可写字段（`server.json`）；`effective`：15 个可写字段的当前运行时值 + 4 个只读部署/版本项；热字段在 `effective == values`；重启生效字段 `effective` 为当前进程实际使用值（可能是 CLI 覆盖值或上次启动时的 values）。
- `pendingRestart`：仅含 `["adminBind","adminPort","tlsCertFile","tlsKeyFile"]` 中 `values[f] != effective[f]` 的字段（按上表顺序）。`pendingRestart` 为空数组当且仅当无待重启差异。
- `applyMode`：固定映射（4 个 `"restart"` + 11 个 `"hot"`）。`readOnly`：四个只读项的同一份值；`dataDir/staticDir/metricsDbPath` 为规范化绝对路径，`version` 为服务端版本。
- 不返回私钥内容/口令/会话/令牌。

#### `PATCH /api/config`（需会话 + CSRF）
- 请求体：JSON object，键为 15 个可写字段的任意子集；值按 `config.md` §3 严格类型/范围。空对象 `{}` → 200 返回当前视图（无变化）。
- 只读键（`dataDir/staticDir/metricsDbPath/version/effective/pendingRestart/applyMode/readOnly`）或任何未知键 → 422 `VALIDATION_FAILED`（`details[].field` 为该键名），整单不生效。
- 字段类型：整数必须 JSON integer（`"10"`/`10.0`/`true`/`null` 等非法，除 `tlsCertFile/tlsKeyFile` 允许 `null`）；布尔必须 JSON bool；`logLevel` 必须精确为 `trace|debug|info|warn|error` 之一；`adminBind` 必须为 IPv4/IPv6 字面量或 `"0.0.0.0"`/`"::"`；`tlsCertFile/tlsKeyFile`：`null` 或非空字符串 ≤1024 字符；两者最终状态必须同时为 null（自动自签）或同时非 null（PEM 配对）——只给一个或最终不成对 → 422（`field` 指向 `tlsCertFile`/`tlsKeyFile`）；两者均非 null 时保存前校验文件存在/可读/为合法 PEM/证书与私钥匹配（相对路径相对 `dataDir`）→ 失败 422（details 指字段，message 说明）。
- 端口冲突：若请求包含 `adminPort` 且新值与当前 `values.adminPort` 不同，则新值不得等于任何已持久化实例（任意状态）的 `proxyPort`/`tunnelPort` → 409 `PORT_CONFLICT`（details field=`adminPort`）。
- 多字段可同时报错：`details` 列出所有非法字段；任一错误 → 整单不生效（不落盘、不部分应用、无成功审计）。
- 成功 200：返回与 `GET /api/config` 同构的视图；成功响应前 `server.json` 已落盘（原子写），热字段 ≤2s 生效（通常立即），重启字段仅在 `values` 中变化并在 `pendingRestart` 中标出；审计 `config.update`（detail：`changedFields` 数组 + 非敏感字段新值；`tlsKeyFile` 仅路径；不含秘密）。无任何字段实际变化时返回 200，不写盘、不写审计、不改变状态。
- 错误示例（422）：
```json
{
  "error": {
    "code": "VALIDATION_FAILED",
    "message": "配置校验失败",
    "details": [
      {"field": "logLevel", "message": "必须是 trace、debug、info、warn、error 之一"},
      {"field": "metricsIntervalSeconds", "message": "必须在 1–3600 之间"}
    ]
  }
}
```
- 字段/默认/范围/生效方式见 `config.md` §3（与 `requirements.md` §4.1 完全一致）。测试重点：AC-87.x、AC-89.x、AC-90.x、AC-91.x、AC-92.x、AC-97.x。

---

### 4.6 封禁记录 `/api/bans`

**`GET /api/bans`**（需会话）200：
```json
{
  "records": [
    {
      "ip": "127.0.0.1",
      "failedCount": 5,
      "permanent": false,
      "bannedUntil": "2026-12-20T12:01:00.000Z",
      "active": true,
      "stage": "ban_1m",
      "updatedAt": "2026-12-20T12:00:00.000Z"
    }
  ],
  "lastLoadedAt": "2026-12-20T12:00:00.000Z"
}
```
- 数据来自当前内存生效的封禁状态（与 `bans.json` 一致；外部合法修改热加载后 ≤2s 反映，`lastLoadedAt` 更新）。
- `active`：按当前时间 `permanent==true || (bannedUntil != null && now < bannedUntil)`。
- `stage`：`counting`（未永久且 failedCount 1–4）、`ban_1m`（failedCount 5–9）、`ban_10m`（10–14）、`permanent`（`permanent==true` 或 failedCount≥15）。临时锁定到期后 `active=false` 但 `stage` 保留累计档位；到期记录的 `bannedUntil` 可保留原值（本契约固定：**保留原 `bannedUntil` 值**，除非后续计数变化时被清零/更新；永久封禁 `bannedUntil=null`）。
- 排序：`failedCount` 降序，同值按 `ip` 字符串升序（字典序）。`records` 可空数组；无记录时 `lastLoadedAt` 仍为最近一次加载/写入时刻。
- 只读：不提供 `POST/PUT/PATCH/DELETE /api/bans`（返回 405/404，不改变记录）。运维通过编辑 `bans.json` 热加载（`config.md` §5）。

---

### 4.7 预留（无）

v1 没有其他管理资源端点；未定义路径按 §1.2 处理。管理 SSE/WebSocket 推送不在 v1（K-08）。

---

### 4.8 指标 `/api/metrics/snapshot` 与 `/api/metrics/history`

#### `GET /api/metrics/snapshot[?instanceId=<uuid>]`（需会话）
- `instanceId` 省略/空：返回全局快照；给出但非合法 UUID → 422 `VALIDATION_FAILED`（`field="instanceId"`）；合法但实例不存在 → 404 `NOT_FOUND`。
- 指标启用时 200（`Content-Type: application/json; charset=utf-8`），完整示例（值仅示意）：
```json
{
  "enabled": true,
  "ts": 1797772800,
  "role": "server",
  "intervalSeconds": 10,
  "uptimeSeconds": 3600,
  "totals": {
    "http.requests": 12, "http.blocked": 1, "http.requestBytes": 2048, "http.responseBytes": 4096,
    "sse.events": 3, "sse.bytes": 30,
    "sse.streams.started": 1, "sse.streams.completed": 1, "sse.streams.aborted": 0,
    "requests.completed": 11, "requests.failed": 1, "requests.durationMs": 420,
    "tunnel.opens": 1, "tunnel.closes": 0, "tunnel.packetsOut": 14, "tunnel.packetsIn": 15,
    "tunnel.bytesOut": 900, "tunnel.bytesIn": 1300, "tunnel.payloadOut": 2600, "tunnel.payloadIn": 4500,
    "tunnel.heartbeatsOut": 2, "tunnel.heartbeatsIn": 2,
    "target.requests": 10, "target.requestBytes": 1024, "target.responseBytes": 4000,
    "target.sseEvents": 3, "target.sseBytes": 30, "target.failures": 0,
    "errors": 0,
    "latency.server.count": 11, "latency.server.sumMs": 420,
    "latency.target.count": 10, "latency.target.sumMs": 300,
    "duration.targetSse.count": 1, "duration.targetSse.sumMs": 50,
    "duration.sse.count": 1, "duration.sse.sumMs": 50
  },
  "deltas": {
    "http.requests": 3, "http.blocked": 0, "http.requestBytes": 512, "http.responseBytes": 1024,
    "sse.events": 0, "sse.bytes": 0, "requests.completed": 3, "requests.failed": 0,
    "tunnel.packetsOut": 4, "tunnel.packetsIn": 4, "tunnel.bytesOut": 120, "tunnel.bytesIn": 160,
    "target.requests": 3, "target.failures": 0, "target.responseBytes": 1024, "errors": 0
  },
  "rates": {
    "http.requests@1s": 0.0, "http.requests@10s": 0.3, "http.requests@1m": 0.2,
    "http.requestBytes@1s": 0.0, "http.requestBytes@10s": 51.2, "http.requestBytes@1m": 34.0,
    "http.responseBytes@1s": 0.0, "http.responseBytes@10s": 102.4, "http.responseBytes@1m": 68.0,
    "sse.events@1s": 0.0, "sse.events@10s": 0.0, "sse.events@1m": 0.0,
    "sse.bytes@1s": 0.0, "sse.bytes@10s": 0.0, "sse.bytes@1m": 0.0,
    "tunnel.bytesOut@1s": 0.0, "tunnel.bytesOut@10s": 12.0, "tunnel.bytesOut@1m": 8.0,
    "tunnel.bytesIn@1s": 0.0, "tunnel.bytesIn@10s": 16.0, "tunnel.bytesIn@1m": 10.0,
    "target.requests@1s": 0.0, "target.requests@10s": 0.3, "target.requests@1m": 0.2,
    "errors@1s": 0.0, "errors@10s": 0.0, "errors@1m": 0.0
  },
  "trends": {
    "http.requests@1m": 12, "http.requests@10m": 12, "http.requests@1h": 12, "http.requests@24h": 12,
    "http.requestBytes@1m": 2048, "http.requestBytes@10m": 2048, "http.requestBytes@1h": 2048, "http.requestBytes@24h": 2048,
    "http.responseBytes@1m": 4096, "http.responseBytes@10m": 4096, "http.responseBytes@1h": 4096, "http.responseBytes@24h": 4096,
    "sse.events@1m": 3, "sse.events@10m": 3, "sse.events@1h": 3, "sse.events@24h": 3,
    "errors@1m": 0, "errors@10m": 0, "errors@1h": 0, "errors@24h": 0
  },
  "requestSeries": [0, 0, 1, 2, 0],
  "sseSeries": [0, 0, 0, 0, 1],
  "gauges": {
    "requests.inFlight": 0, "target.inFlight": 0, "tunnel.active": 1, "connectedClients": 1,
    "latency.server.maxMs": 120, "latency.target.maxMs": 80,
    "duration.targetSse.maxMs": 50, "duration.sse.maxMs": 50
  },
  "gaugePeaks": {"requests.inFlight": 2, "target.inFlight": 1},
  "methods": {"GET": 8, "POST": 2, "PUT": 0, "DELETE": 0, "PATCH": 0, "HEAD": 0, "OPTIONS": 0, "TRACE": 0, "CONNECT": 0, "OTHER": 1},
  "statusClasses": {"1xx": 0, "2xx": 10, "3xx": 0, "4xx": 1, "5xx": 1, "target.1xx": 0, "target.2xx": 9, "target.3xx": 0, "target.4xx": 0, "target.5xx": 1},
  "errorsByCategory": {"target": 0},
  "buckets": {
    "latency.server.10ms": 4, "latency.server.50ms": 5, "latency.server.100ms": 1, "latency.server.500ms": 1, "latency.server.1s": 0, "latency.server.5s": 0, "latency.server.>5s": 0, "latency.server.total": 11,
    "latency.target.10ms": 3, "latency.target.50ms": 5, "latency.target.100ms": 1, "latency.target.500ms": 1, "latency.target.1s": 0, "latency.target.5s": 0, "latency.target.>5s": 0, "latency.target.total": 10,
    "duration.targetSse.10ms": 0, "duration.targetSse.50ms": 1, "duration.targetSse.100ms": 0, "duration.targetSse.500ms": 0, "duration.targetSse.1s": 0, "duration.targetSse.5s": 0, "duration.targetSse.>5s": 0, "duration.targetSse.total": 1,
    "duration.sse.10ms": 0, "duration.sse.50ms": 1, "duration.sse.100ms": 0, "duration.sse.500ms": 0, "duration.sse.1s": 0, "duration.sse.5s": 0, "duration.sse.>5s": 0, "duration.sse.total": 1,
    "size.request.1KB": 10, "size.request.10KB": 1, "size.request.100KB": 0, "size.request.1MB": 0, "size.request.>1MB": 0, "size.request.total": 11,
    "size.response.1KB": 9, "size.response.10KB": 1, "size.response.100KB": 1, "size.response.1MB": 0, "size.response.>1MB": 0, "size.response.total": 11,
    "size.targetResponse.1KB": 8, "size.targetResponse.10KB": 1, "size.targetResponse.100KB": 1, "size.targetResponse.1MB": 0, "size.targetResponse.>1MB": 0, "size.targetResponse.total": 10
  },
  "tunnel": {
    "packetsOutByType": {"REQUEST": 5, "RESPONSE": 6, "SSE_HEAD": 1, "SSE_CHUNK": 3, "SSE_END": 1, "HEARTBEAT": 2, "ABORT": 0, "TARGET_RESULT": 5, "WINDOW_UPDATE": 4},
    "packetsInByType": {"REQUEST": 0, "RESPONSE": 6, "SSE_HEAD": 1, "SSE_CHUNK": 3, "SSE_END": 1, "HEARTBEAT": 2, "ABORT": 0, "TARGET_RESULT": 5, "WINDOW_UPDATE": 0},
    "compressionLevel": 12,
    "window": "512KB"
  },
  "ips": [
    {"ip": "127.0.0.1", "requests": 11, "blocked": 1, "requestBytes": 2048, "responseBytes": 4096, "errors": 0, "inFlight": 0}
  ],
  "ipsFromPreviousPeriod": false,
  "paths": [
    {"path": "/ok", "requests": 11, "requestBytes": 2048, "responseBytes": 4096, "errors": 0}
  ],
  "pathsFromPreviousPeriod": false,
  "instances": [
    {"id": "0b0e7a52-6f6e-4b0a-9d5e-2f0c1a2b3c4d", "name": "api-a", "state": "running", "connectedClients": 1,
     "totals": {"http.requests": 11, "requests.completed": 10, "requests.failed": 1, "http.responseBytes": 4096, "target.requests": 10, "tunnel.active": 1, "errors": 0}}
  ],
  "process": {"uptimeSeconds": 3600, "cpuPercent": 0.8, "rssBytes": 52428800, "threads": 18},
  "storage": {"queueSize": 0, "written": 42, "dropped": 0, "lastWriteMs": 3, "writeFailures": 0, "dbPath": "D:\\proxy\\new\\data\\metrics\\metrics.db"}
}
```
**字段规则/口径**（与 `requirements.md` §6.6 一致，补细化）：
- 顶层字段全部必须出现（除禁用态的简化）；数值类型：`totals/deltas/trends/gauges/gaugePeaks/methods/statusClasses/errorsByCategory/buckets/requestSeries/sseSeries` 中为整数；`rates` 为 number（可小数）；`ts/uptimeSeconds/intervalSeconds` 整数。
- `totals` 键集合 = requirements §6.6 所列（`http.*`、`sse.*`、`requests.*`、`tunnel.*`、`target.*`、`errors`、`latency.server.count/sumMs`、`latency.target.count/sumMs`、`duration.targetSse.count/sumMs`、`duration.sse.count/sumMs`）；所有键始终存在，无数据为 0。
- `deltas` 键集合 = `http.requests, http.blocked, http.requestBytes, http.responseBytes, sse.events, sse.bytes, requests.completed, requests.failed, tunnel.packetsOut, tunnel.packetsIn, tunnel.bytesOut, tunnel.bytesIn, target.requests, target.failures, target.responseBytes, errors`（相对上一汇总周期的增量；重启后首周期相对 0）。
- `rates`：对 9 个源 `http.requests, http.requestBytes, http.responseBytes, sse.events, sse.bytes, tunnel.bytesOut, tunnel.bytesIn, target.requests, errors` × `@1s/@10s/@1m`（共 27 键，始终存在；无样本 0.0）。
- `trends`：对 `http.requests, http.requestBytes, http.responseBytes, sse.events, errors` × `@1m/@10m/@1h/@24h`（20 键，始终存在；无历史 0）。
- `requestSeries`/`sseSeries`：长度 ≤60 的整数数组，旧→新；不足 60 时只含已填充样本（可少于 60；空数据为 `[]`）。
- `gauges` 至少 8 键见例；`gaugePeaks` 至少 `requests.inFlight`、`target.inFlight`（每汇总周期峰值，读取快照不清零；由汇总周期重置）。
- `methods` 始终含 9 个标准方法键 + `OTHER`；`statusClasses` 始终含 10 键。
- `errorsByCategory`：故障类最少集合 `target, tunnel.client, tunnel.receive, tunnel.send, tunnel.heartbeat, tunnel.connection, handle.error, dispatch, server.fatal`（无数据时可省略键或为 0；建议预置为 0）；代理拒绝类（method/body.too_large/limit.concurrent/no_client/downstream_closed）**不**计入。
- `buckets`：前缀 `latency.server / latency.target / duration.targetSse / duration.sse` × `{10ms,50ms,100ms,500ms,1s,5s,>5s,total}`；`size.request / size.response / size.targetResponse` × `{1KB,10KB,100KB,1MB,>1MB,total}`；全部键始终存在（无数据为 0）。
- `tunnel`: `packetsOutByType/packetsInByType` 至少含 `REQUEST, RESPONSE, SSE_HEAD, SSE_CHUNK, SSE_END, HEARTBEAT` + 追加 `ABORT, TARGET_RESULT, WINDOW_UPDATE`（键始终存在，0 亦保留）；`compressionLevel` 为实例当前生效配置级别；**全局快照（无 `instanceId`）固定取"创建顺序最新的实例"的当前配置级别**（无实例时取 `12`），`window` 随之；`instances[]` 可附加每实例 `compressionLevel`/`window` 字段供前端展示；带 `instanceId` 时精确取该实例。；`window` 依 `compressionLevel`：1–12→`512KB`、13–15→`1MB`、16–18→`2MB`、19–22→`4MB`。
- `ips[]`：`{ip, requests, blocked, requestBytes, responseBytes, errors, inFlight}`；排序 `requests` 降序、同值 ip 升序；`__overflow__` 行（若存在）排在最后；每周期最多 `metricsStoreTopIps` 个普通行 + overflow。`paths[]`：`{path, requests, requestBytes, responseBytes, errors}`；排序 `requests` 降序、同值 path 升序；`__overflow__` 最后；最多 `metricsStoreTopPaths` 普通行 + overflow。`ipsFromPreviousPeriod/pathsFromPreviousPeriod`：本周期无新数据且存在最近非空快照时为 `true` 并沿用该快照。
- `instances[]`：全局快照包含每个实例（`state`、`connectedClients` 实时；`totals` 至少含 `http.requests, requests.completed, requests.failed, http.responseBytes, target.requests, tunnel.active, errors`）；带 `instanceId` 时仅含该实例。`totals` 全局 = 各实例之和（系统级错误并入全局 `errors/errorsByCategory`）。
- `process`：`{uptimeSeconds>0, cpuPercent≥0, rssBytes>0, threads≥1}`；进程级，不随 `instanceId` 改变。`storage`：`{queueSize≥0, written≥0, dropped≥0, lastWriteMs≥0, writeFailures≥0, dbPath}`；`written` 只统计成功写入数据库的**真实实例快照**数（每个真实实例每周期计 1；`system` 伪实例行虽以 `instance_id=NULL` 写库但不计入，仅全局 usage 行的事务也不计入）；`lastWriteMs` 为最近成功提交的单个写事务/chunk 的耗时毫秒数（>16 快照分批时取最后一个成功提交的 chunk；失败事务不覆盖、保持上一次成功值）；`storage` 进程级。（2026-12-21 t41/t42 定稿）
- 时间语义：`ts` 为最近一次汇总周期的时间（epoch 秒）；快照在两次汇总之间保持上一周期值；启动后尚未到首个周期时返回零值快照（`ts=启动时刻`、`intervalSeconds` 当前值）。`metricsIntervalSeconds` 变更后 ≤2s 反映到 `intervalSeconds` 及后续 `ts` 步进。
- **禁用态**：`metricsEnabled=false`（≤2s 生效）→ 200：
```json
{"enabled": false, "ts": 1797772810}
```
  （其余字段可省略；恢复启用后返回完整快照，累计计数器不归零。）
- 认证：未登录 401 `UNAUTHENTICATED`。

#### `GET /api/metrics/history`
查询参数：
| 参数 | 必填 | 取值 | 说明 |
|---|---|---|---|
| `metric` | 是 | `http.requests, http.requestBytes, http.responseBytes, sse.events, errors, tunnel.bytesOut, tunnel.bytesIn, target.requests`（至少） | 其他值 → 422（`field="metric"`） |
| `range` | 否 | `1m`\|`10m`\|`1h`\|`24h`，默认 `1h` | 其他 → 422 |
| `instanceId` | 否 | UUID | 非法 UUID → 422（`field="instanceId"`）；不存在 → 404 |
响应 200：
```json
{
  "metric": "http.requests",
  "range": "1h",
  "stepSeconds": 60,
  "points": [
    {"ts": 1797772500, "value": 3},
    {"ts": 1797772560, "value": 0},
    {"ts": 1797772620, "value": 5}
  ]
}
```
- 窗口：`1m`=最近 60s；`10m`=最近 600s；`1h`=3600s；`24h`=86400s；`since = now − window`。`1m`：按原始汇总周期分组（`GROUP BY ts`），`stepSeconds` = 当前 `metricsIntervalSeconds`；`10m/1h/24h`：60s 桶 `ts/60*60`，`stepSeconds=60`；只返回有数据的桶（缺失桶不补 0），`points` 按 `ts` 升序；无数据 `points: []`；`value` 为 `kind='delta'` 之和（整数；JSON number）。
- 未登录 401；DB 不可用/读取失败时返回 200 且 `points: []`（并记录日志/存储失败指标），不 500（若实现选择 500 须在 CR 修改）。

---

### 4.9 日志 `/api/logs`

**`GET /api/logs`**（需会话）查询参数：
| 参数 | 默认 | 取值/语义 | 非法 |
|---|---|---|---|
| `limit` | 100 | 1..=500 | 422（field=limit） |
| `cursor` | — | 上一响应 `nextCursor` 的不透明串 | 422（field=cursor） |
| `level` | 无（全部） | `trace\|debug\|info\|warn\|error`：**最低级别**（返回 ≥ 该级别的事件） | 422（field=level） |
| `q` | — | 大小写不敏感子串，匹配 `message` 或 `module` | — |
| `instanceId` | — | UUID 精确匹配（条目无 `instanceId` 不匹配）；非法 UUID → 422 | 422（field=instanceId） |
| `from` / `to` | — | UTC RFC3339，闭区间，按 `ts` 过滤 | 422（field=from/to） |
响应 200：
```json
{
  "items": [
    {"ts": "2026-12-20T12:00:01.123Z", "level": "info", "module": "auth", "message": "登录成功", "instanceId": null, "requestId": null, "clientId": null}
  ],
  "nextCursor": null
}
```
- 条目字段：`ts`（UTC RFC3339 毫秒）、`level`（小写）、`module`（固定模块名，如 `auth, config, instance, tunnel, proxy, access, client, metrics, storage, admin, audit, startup`）、`message`（已脱敏可读文本）；可选 `instanceId`（UUID 字符串或 null）、`requestId`（字符串或 null）、`clientId`（字符串或 null）——可选字段可省略或为 null，前端兼容两者。
- 排序：按 `(ts, 写入序号)` 倒序（最新在上）。稳定数据上翻页不重不漏（cursor 为不透明串；客户端不得解析）。
- 额外过滤逻辑：`q` 匹配 `message`（小写包含）或 `module`；`level=warn` 仅 warn、error；`level=error` 仅 error。
- 认证 401；参数非法 422；服务端日志存储不可用 → 200 `items: []`（建议）或 500（实现须在 CR 说明；默认 200 空）。

---

### 4.10 审计 `/api/audit`

**`GET /api/audit`**（需会话）查询参数：
| 参数 | 默认 | 取值/语义 | 非法 |
|---|---|---|---|
| `limit` | 100 | 1..=500 | 422（field=limit） |
| `cursor` | — | 上一响应 `nextCursor` | 422（field=cursor） |
| `action` | 无 | 精确匹配固定 action 码（见下表）；未知 → 422（field=action） | 422 |
| `result` | 无 | `success\|failure\|denied`；其他 → 422（field=result） | 422 |
| `q` | — | 大小写不敏感子串，匹配 `action`、`target`、`actor` 或 `detail` 的 JSON 文本 | — |
| `from` / `to` | — | UTC RFC3339 闭区间，按 `ts` | 422 |

响应 200：
```json
{
  "items": [
    {
      "id": 42,
      "ts": "2026-12-20T12:00:00.000Z",
      "actor": "admin",
      "sourceIp": "127.0.0.1",
      "action": "auth.login.success",
      "target": "auth",
      "result": "success",
      "detail": {"username": "admin"}
    }
  ],
  "nextCursor": null
}
```
- 排序：`(ts, id)` 倒序（最新在上）。`nextCursor` 不透明；翻页不重不漏。
- **固定 action 码与 detail 最小要求**：

| action | 触发 | `actor` | `result` | `target` | `detail` 至少含 |
|---|---|---|---|---|---|
| `auth.login.success` | 非锁定状态正确凭据登录成功 | 提交用户名（`admin`） | `success` | `auth` | `{}` 或 `username` |
| `auth.login.failure` | 非锁定状态凭据错误（含触发封禁的那次） | 提交的用户名（去控制字符/截断 64；缺失 `anonymous`） | `failure` | `auth` | `failedCount`；`triggeredBan`(bool)；若触发：`banStage`=`1m`/`10m`/`permanent`、`lockedUntil`（永久为 null） |
| `auth.login.blocked` | 锁定期内被拒的登录尝试（含正确凭据） | 同上 | `denied` | `auth` | `failedCount`、`permanent`、`lockedUntil`（永久 null） |
| `auth.logout` | 登出成功 | `admin` | `success` | `auth` | `{}` |
| `config.update` | 服务端配置 PATCH 实际发生变化 | `admin` | `success` | `config` | `changedFields`（数组）+ 非敏感字段的新值（`tlsKeyFile` 仅路径；不含秘密） |
| `instance.create` | 创建成功 | `admin` | `success` | `instance:<id>` | `name`、`proxyPort`、`tunnelPort`（可含其他非敏感配置摘要） |
| `instance.update` | PATCH 实际发生变化 | `admin` | `success` | `instance:<id>` | `changedFields`（实际变化字段名数组；`tunnelToken` 仅记"changed"） |
| `instance.delete` | 删除成功 | `admin` | `success` | `instance:<id>` | `name`（可含） |
| `instance.start` | 启动成功或失败 | `admin` | `success`/`failure` | `instance:<id>` | 成功：`name`；失败：`errorCode`（如 `PORT_IN_USE`）+ 可读原因（不含堆栈） |
| `instance.stop` | 停止成功或失败 | `admin` | `success`/`failure` | `instance:<id>` | 成功：`name`；失败：`errorCode` |
| `instance.token.rotate` | 令牌轮换（或 PATCH 改令牌） | `admin` | `success` | `instance:<id>` | `rotated: true`（不含新旧令牌） |
| `bans.reload` | 运行中外部修改 `bans.json` 被应用/被拒；运行中删除并重建 | `system` | `success`/`failure` | `bans` | 成功：`recordCount`、可选 `deleted:true`/`changed:true`；失败：`reason` |

- 其他规则：
  - 认证事件的 `sourceIp` 为规范化来源 IP；`config.update`/实例类为执行管理请求的来源 IP；`bans.reload` 的 `sourceIp="system"`。
  - 成功返回的变更/认证操作，其审计事件在响应前已持久化（`GET /api/audit` 紧随响应即可查到）；分页/过滤见上。`PUT/PATCH/DELETE /api/audit` → 405/404，不改变记录。
  - 校验失败（422/409/400）与 CSRF/401 失败**不要求**写审计；成功操作必须写。`instance.start/stop` 的业务失败（409 `PORT_IN_USE` 等）记 `failure`。
  - `detail` 永不包含口令、完整/部分 `tunnelToken`（不得含掩码前后缀可逆信息；只允许"changed/rotated"）、私钥内容、会话/CSRF、Authorization/Cookie、请求体。

---

### 4.11 静态资源与 SPA 回退（非 `/api`）

- `GET`/`HEAD` 非 `/api` 路径：命中 `staticDir` 下文件 → 对应 MIME 与内容；`_next/static/*` 长缓存；否则若 `staticDir/index.html` 存在 → 200 返回 `index.html`（`text/html; charset=utf-8`、`Cache-Control: no-cache`）；不存在 → 404 纯文本错误（不崩溃，API 正常）。路径含 `..`/NUL 或非法编码 → 400/404。方法非 GET/HEAD → 405。
- 静态资源无需认证，不得包含任何实例令牌/口令/会话/审计数据（构建产物静态页面仅壳）；数据全部经 `/api` 登录后获取。

---

## 5. 代理数据面 HTTP 契约（实例 `proxyPort`）

### 5.1 基本语义
- 仅 HTTPS（TLS 1.2/1.3，实例共享服务端证书）；明文 HTTP 到 `proxyPort` 无 HTTP 响应。请求无需管理 Cookie。
- 入口是"HTTPS 入口 + 固定单目标转发"（非标准 HTTP 正向代理）：调用方请求 `https://<host>:<proxyPort><path>?<query>`，实例把原始 path+query 拼到 `targetScheme://targetHost:targetPort` 后经隧道由客户端转发。**`CONNECT` 不支持**；`Host`/绝对 URI authority/`X-Forwarded-*` 不改变目标（R-67/R-68）。
- 支持方法：`GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`（区分大小写；其他含 `CONNECT, TRACE` → 405，不转发）。
- 代理自身错误（白名单 403 除外）为 JSON `Content-Type: application/json; charset=utf-8`：`{"error":{"code":"<CODE>","message":"<可读说明>"}}`（无 `details`）。目标自身返回的任何状态/头/体（含 4xx/5xx/错误体）原样透传，不包装。

### 5.2 状态码/机器码表

| HTTP | `error.code` | 场景 | 附加头/说明 |
|---|---|---|---|
| 403 | （无 JSON） | 来源 IP 未通过实例 `ipWhitelist` | `Content-Type: text/plain`；响应体严格为 `Forbidden: IP not allowed`（无换行；沿用 origin）；不读/不转发请求体、不联系目标；不增加 `http.requests`、只增 `http.blocked` |
| 405 | `METHOD_NOT_ALLOWED` | `CONNECT`/`TRACE`/未知方法 | 附 `Allow: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`；不转发；计入 `http.requests+1`、`requests.failed+1`、状态类 4xx；`methods` 归对应标准方法或 `OTHER` |
| 413 | `PAYLOAD_TOO_LARGE` | 请求体超过实例 `maxRequestBodyBytes`（按 `Content-Length` 或实际读取字节） | 不转发（目标无该请求）；计入 `http.requests+1`、`requests.failed+1`、4xx；`http.requestBytes` 计已读字节（实现固定：仅计成功读完的请求体；超限请求计 0 或已读字节均可——测试不对此断言） |
| 502 | `BAD_GATEWAY` | 目标连接被拒/DNS 失败/目标 TLS 校验失败/目标协议错误/目标在响应头前重置/客户端在响应头前断连/客户端返回 `ABORT(1,4,5,8,9,10)` | 计入 `http.requests+1`、`requests.failed+1`、5xx；按情况计 `target.failures`/`errors[target]` |
| 503 | `NO_CLIENT_CONNECTED` | 实例 running 且等待约 3s 无客户端重连窗口后仍无可用隧道客户端 | 不联系目标；等待期间释放并发名额；计入 `http.requests+1`、`requests.failed+1`、5xx；不计 `errors` 分类 |
| 503 | `CONCURRENCY_LIMIT` | 在途请求数达 `maxConcurrentRequests` | 不读体、不转发；计入 `http.requests+1`、`requests.failed+1`、5xx；不计 `errors` |
| 503 | `SERVICE_UNAVAILABLE` | 实例正在停止（`accepting=false`）期间到达的已建立连接上的新请求 | 可返回该码或直接关闭连接；不计入正常请求统计（停止期间） |
| 504 | `GATEWAY_TIMEOUT` | 目标连接超时（`targetConnectTimeoutMs`）或等待目标响应头超时（`targetResponseHeaderTimeoutMs`） | 计入 `http.requests+1`、`requests.failed+1`、5xx、`target.failures`、`errors[target]` |

- 所有代理错误响应不含堆栈/文件路径/令牌/目标之外的内部信息。目标 4xx/5xx 原样透传时不属于代理错误。
- 响应示例：
```json
{"error":{"code":"NO_CLIENT_CONNECTED","message":"当前没有可用客户端连接"}}
```

### 5.3 请求/响应头规则
- **请求转发前移除**（名称大小写不敏感）：`connection, content-length, expect, host, upgrade, transfer-encoding, proxy-authorization, proxy-connection, keep-alive, te, trailer`，以及 `Connection` 头中逐项列出的头名、HTTP/2 伪头（以 `:` 开头）。其余请求头原样透传（含多值、自定义、`Authorization`、`Cookie`、`Accept-Encoding`、`Content-Type`）。
- **Host**：客户端向目标发送时重写为目标的 authority：`targetHost`（目标端口为 scheme 默认端口：http 80 / https 443）或 `targetHost:targetPort`（非默认端口）；IPv6 字面量加方括号 `[addr]`。绝不透传下游 `Host`。
- 代理**不添加** `X-Forwarded-For/Proto/Host`、`Forwarded`、`Accept-Encoding`、`User-Agent` 等；调用方自带的 `X-Forwarded-*` 原样透传（不用于路由）。
- **响应下发前移除**：`connection, keep-alive, proxy-authenticate, proxy-authorization, te, trailer, transfer-encoding, upgrade`、`Connection` 逐项列出的头、伪头。其余响应头名称/值/多值原样（`Content-Type`、`Content-Encoding`、`Cache-Control`、`ETag`、多条 `Set-Cookie`、`X-*` 等）。
- `Content-Length`/`Transfer-Encoding` 由入口 HTTP 栈按实际消息重建：普通 buffered 响应去掉目标的 `Content-Length` 后由 hyper 按 body 长度设置（**`HEAD`、`204`、`304` 保留目标 `Content-Length`（若有）**）；SSE 响应去掉 `Content-Length`，使用 chunked 传输并在结束时正常终止。代理不自动解压、不自动添加/修改 `Content-Encoding`，不跟随重定向（3xx 原样返回）。
- 目标响应体按原始字节返回（gzip/br/二进制/空体不透明）；请求体按原始字节转发。

### 5.4 SSE 行为
- 判定：目标响应任一 `Content-Type` 值小写后包含 `text/event-stream`（如 `text/event-stream; charset=utf-8`）→ 流式；否则普通整包。
- 响应头（过滤后）在目标头到达后立即下发并 flush；每个数据块到达后立即写出并 flush（不等待流结束）；顺序/字节与目标输出一致；正常结束以合法方式终止下游响应；`targetResponseHeaderTimeoutMs` 只约束到响应头到达，SSE 流总时长不设超时。
- 下游中途断开：取消上游目标请求、终止该流、释放并发名额；目标中途异常断开：下游流终止（不可伪装正常结束）；隧道客户端中途断开：下游流终止；相应指标按 §4.8 口径。
- **`sse.events` 计数**：服务端每写出一个 `SSE_CHUNK` 数据块 +1；`target.sseEvents` 为客户端发出的 `SSE_CHUNK` 帧数；验收目标应逐事件 flush 并留 ≥30–50ms 间隔以确保 3 个事件对应 3 块（若被合并读出，`sse.events` 为实际块数，`sse.bytes` 始终精确）。

### 5.5 目标 HTTPS（`targetScheme="https"`）
- 客户端以 TLS 连接目标（SNI=targetHost，ALPN 可省略/`http/1.1`），默认校验系统信任根 + 主机名（`targetHost`）；失败 → `ABORT(TARGET_TLS_ERROR)` → 下游 502 `BAD_GATEWAY`。
- `targetTlsInsecure=true` 跳过目标证书链/主机名校验（新请求 ≤2s 热生效；`stopped/running` 均可 PATCH）；目标为明文 HTTP 端口但配置为 https → TLS 失败 → 502。

---

## 6. 需求—接口对照（测试直接引用）

| 需求 | 端点/契约章节 | 关键断言语义 |
|---|---|---|
| R-15…R-26 | §4.1；`config.md` §5 | 401/429 序列、failedCount/remainingAttempts/ban 字段、Retry-After、阈值 5/10/15、清零、锁定期 |
| R-17…R-19 | §1.2、§4.2 | 401/403 顺序、会话过期、logout、CSRF |
| R-27…R-30、R-30 | §4.6；`config.md` §5 | bans.json 结构/热加载在 API 的反映、records/stage/active/lastLoadedAt |
| R-35…R-43、R-51 | §4.4 | Instance 外形、默认值、CRUD、start/stop/rotate、错误码、幂等 |
| R-46…R-48 | §4.4 status、§4.5 | 自动恢复后的状态、pendingRestart |
| R-83、R-93…R-95 | §4.4 PATCH、§5.2/5.3 | 白名单 403 文本、压缩/令牌热更新 |
| R-86…R-98 | §4.5、`config.md` §3/§4 | values/effective/pendingRestart/applyMode/readOnly、422 details、409 冲突 |
| R-100…R-111 | §4.8 | snapshot 全字段/口径、enabled=false、计数/分桶/SSE/隧道/top/错误/storage/history |
| R-114、R-117 | §4.9 | 日志查询过滤/分页/字段 |
| R-119…R-122 | §4.10 | 审计 action/detail/过滤/分页/序号 id |
| R-66…R-85 | §5 | 代理成功/错误状态、头体保真、SSE、白名单、405/413/502/503/504 |

---

## 7. 契约变更

- 本文 v1.0 与 `requirements.md` v1.0 同步冻结；后续新增可选字段/端点须在本文追加版本记录并保持向后兼容；改名/删字段/改状态码/改错误码语义按 requirements §8 CR。
- 实现偏差（例如某个无法实现的行为）必须先消息 SE 更新本契约，再改代码；测试以更新后的契约为准，不得仅以代码现状为准。

*API-ADMIN-V1 v1.0 冻结。*