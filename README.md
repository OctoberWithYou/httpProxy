# HTTP Proxy

基于 Java 的 HTTPS 正向代理服务器，支持 SSL/TLS 加密、IP 白名单热加载、SSE 流式响应。

## 功能特性

- **HTTPS 正向代理**：代理客户端 HTTPS 请求到目标服务器
- **SSL/TLS 加密**：客户端与服务端通过 SSL 长连接通信，保证数据安全
- **自定义二进制协议**：隧道内不再使用 Gson/JSON，请求/响应体按原始字节传输，去掉 Base64 膨胀
- **zstd 流式压缩**：双向各一条持续 zstd 流（level 由 `compression-level.txt` 热加载，默认 12），逐帧 flush，不引入批处理延迟
- **带宽优化**：发送端提前过滤 hop-by-hop/受限头，SSE 读缓冲放大到 16KB
- **IP 白名单**：支持单 IP 和 CIDR 格式，配置文件热加载（每 10 秒轮询）
- **SSE 协议支持**：完整支持 Server-Sent Events 流式响应
- **心跳机制**：TCP Keep-Alive + 应用层心跳（30 秒），防止连接断开
- **HTTP/2 兼容**：自动过滤 HTTP/2 伪头部，兼容 HTTP/1.1 客户端

> **版本兼容**：隧道协议为 v2（二进制 + zstd），与旧版本不兼容。Server 与 Client 必须同时升级。

## 架构说明

```
┌─────────────┐      SSL 长连接       ┌─────────────┐      HTTP/HTTPS      ┌─────────────┐
│   Client    │◄────────────────────►│    Server   │◄────────────────────►│  Target     │
│ (本地服务)   │     TCP 8443         │  (代理服务)  │     Port 443         │  (API服务)  │
└─────────────┘                       └─────────────┘                      └─────────────┘
```

**组件说明：**

- **Client**：部署在目标服务附近，接收代理请求并转发到本地服务
- **Server**：代理服务器，接收外部请求并通过 SSL 长连接转发给 Client
- **通信协议**：明文握手 + 双向持续 zstd 流 + 自定义二进制帧

## 快速开始

### 1. 生成 SSL 证书

```bash
# 生成自签名证书
keytool -genkeypair -alias httpProxyCert -keyalg RSA -keysize 2048 -validity 365 \
  -keystore keystore.jks -storepass changeit -keypass changeit \
  -dname "CN=localhost, OU=Development, O=HttpProxy, L=City, ST=State, C=CN"
```

### 2. 配置 IP 白名单

编辑 `ip-whitelist.txt`：

```
# IP 白名单配置文件
# 支持单 IP 和 CIDR 格式
# 修改后自动生效（每 10 秒轮询）

121.15.186.83
192.168.1.0/24
10.0.0.100
```

### 3. 启动服务

**服务端（代理服务器）：**

```bash
# 默认端口（HTTPS: 443, TCP: 8443）
java -jar http-proxy.jar server

# 指定端口
java -jar http-proxy.jar server 8444 8443

# 指定端口
java -jar http-proxy.jar server 8444 8443
```

**客户端（连接代理）：**

```bash
# 连接代理服务器，转发到本地服务
java -jar http-proxy.jar client proxy-server:8443 http localhost 8080
```

### 4. 使用代理

配置客户端使用代理：

```bash
# Claude Code 配置
export HTTPS_PROXY="https://proxy-server:443"

# 或在配置文件中
ANTHROPIC_BASE_URL="https://proxy-server:443/apps/anthropic"
```

## 配置说明

### IP 白名单配置 (`ip-whitelist.txt`)

| 格式 | 示例 | 说明 |
|------|------|------|
| 单 IP | `192.168.1.100` | 只允许该 IP |
| CIDR | `192.168.1.0/24` | 允许整个网段 |
| IPv6 | `::1` | IPv6 地址 |

**特性：**
- 热加载：修改文件后最多 10 秒自动生效
- 注释：以 `#` 开头的行会被忽略
- 文件位置：当前工作目录
- 启动时文件不存在会自动创建空模板（允许所有 IP）；运行中删除则保留当前规则
- 禁用：文件为空或不存在时允许所有 IP

### 端口说明

| 端口 | 默认值 | 说明 |
|------|--------|------|
| HTTPS 端口 | 443 | 代理入口，接收外部 HTTPS 请求 |
| TCP 端口 | 8443 | SSL 长连接端口，Client 连接此端口 |

### 压缩级别配置 (`compression-level.txt`)

与 `ip-whitelist.txt` 一样按工作目录读取，修改后 **10 秒内自动生效**：

```text
# 范围 1-22，越高压缩比越好、CPU 越高
level=22
```

| level | zstd 窗口 | 说明 |
|-------|-----------|------|
| 1-12 | 512KB | 默认区间，CPU/带宽平衡 |
| 13-15 | 1MB | 更高压缩比 |
| 16-18 | 2MB | 压缩比更高，CPU 更高 |
| 19-22 | 4MB | 最省带宽，CPU 最高 |

- 文件位置：当前工作目录；启动时文件不存在会自动创建 `level=22` 模板
- 创建失败时使用默认 `12`；非法/越界值告警并保留当前级别。
- 热更新会对活动隧道在 zstd 帧边界重开压缩流，无需重启；接收端已开启 continuous 模式。
- 两端各自读取本机配置，level 可以不同；zstd 解压不依赖压缩级别。
- 轮询间隔可用 `-Dhttpproxy.compression.reload.seconds=10` 调整。
- 监控面板的隧道区会显示当前 `level` 与窗口。

## 项目结构

```
src/main/java/com/httpproxy/
├── HttpProxyApplication.java    # 启动入口
├── HttpServerProxy.java         # HTTPS 代理服务
├── Server.java                  # SSL TCP 服务端
├── Client.java                  # SSL TCP 客户端
├── ForwardRequestHandler.java   # 请求转发处理器
├── HttpClientProxy.java         # HTTP 客户端（请求本地服务）
├── IpWhitelist.java             # IP 白名单管理（热加载）
├── Single.java                  # 启动同步工具
├── protocol/
│   ├── TunnelHandshake.java     # v2 明文握手
│   ├── FrameType.java           # 帧类型
│   ├── FrameCodec.java          # 帧编解码
│   ├── BinaryReader.java        # varint/字符串/头读取
│   └── BinaryWriter.java        # varint/字符串/头写入
├── pojo/
│   ├── Packet.java              # 隧道帧对象
│   ├── HttpRequestRecord.java   # HTTP 请求记录
│   └── HttpResponseRecord.java  # HTTP 响应记录（含 SSE）
└── util/
    ├── SocketProtocol.java      # zstd 流 + 帧读写
    ├── HttpSerializer.java      # 二进制序列化
    └── HeaderPolicy.java        # 发送端头过滤策略
```

## 协议说明

### v2 握手

连接建立后先发 8 字节明文握手，不压缩：

```
+--------+---------+-------------+----------+
| magic  | version | compression | reserved |
| 4B HPX2| 1B (1)  | 1B (1=zstd) | 2B       |
+--------+---------+-------------+----------+
```

握手完成后，双方各自把输入/输出流包进一条**持续 zstd 流**（level 从 `compression-level.txt` 热加载，默认 12；窗口随 level 放大，
`closeFrameOnFlush=false` 让字典跨帧保留）；每帧写完立即 flush，接收端可马上解出该帧。

### 二进制帧

```
+---------+--------+------------------+------------------+---------+
| type(1B)| flags  | sessionId(varint)| payloadLen(varint)| payload |
+---------+--------+------------------+------------------+---------+
```

- `type`：`REQUEST(1)` / `RESPONSE(2)` / `SSE_HEAD(3)` / `SSE_CHUNK(4)` / `SSE_END(5)` / `HEARTBEAT(6)`
- 心跳帧只有 `type + flags` 两个字节，线上不携带 sessionId 与长度
- 字符串/字节数组编码为 `1 字节存在标记 + varint 长度 + 内容`，保留 null 与空值的区别
- 请求/响应体直接放原始字节，不做 Base64

### 心跳包

`type = HEARTBEAT(6)`，sessionId 固定为 `-1`（仅内存语义），用于保持连接活跃。

### 带宽参考

`BandwidthTest` 以旧 JSON + Base64 报文为基线，当前测试结果：

| 场景 | 旧协议 | v2 | 比例 |
|------|--------|----|------|
| 100 个典型 SSE 事件 | 23.5KB | 2.6KB | ~11% |
| 100KB JSON 请求 | 133KB | 5.0KB | ~4% |
| 64KB 不可压缩二进制 | 87.5KB | 65.6KB | ~75% |

## 开发指南

### 构建项目

```bash
./gradlew build
```

### 运行测试

```bash
./gradlew test
```

### 生成证书

```bash
keytool -exportcert -alias httpProxyCert -keystore keystore.jks -file cert.cer
```

## 安全说明

- **SSL 加密**：所有代理通信通过 SSL/TLS 加密
- **IP 白名单**：防止未授权访问，配置热加载
- **快速拒绝**：IP 不匹配时立即返回 403，不读取请求体
- **TCP Keep-Alive**：操作系统级别的连接保活

## 日志配置

日志级别配置在 `src/main/resources/log4j2.xml`：

```xml
<Logger name="com.httpproxy" level="INFO" additivity="false">
```

**日志输出示例：**

```
2026-04-29 10:22:21.879 [pool-3-thread-1] INFO  Server - Client connected from /121.15.186.83
2026-04-29 10:22:26.522 [pool-2-thread-1] INFO  IpWhitelist - IP matched: 121.15.186.83
2026-04-29 10:52:21.702 [heartbeat-/121.15.186.83] INFO  Server - Heartbeat sent to /121.15.186.83
```

## 监控指标

监控模块位于 `com.httpproxy.monitor`，分实时面板和历史趋势两层。

### 实时面板 `metrics.log`

每 10 秒原子覆盖一次，中文分区展示，适合：

```bash
watch -n 1 cat metrics.log
```

面板包含请求量/速率/延迟分桶、1m/10m/1h/24h 趋势、SSE、隧道压缩率、IP Top、路径 Top、错误分类、JVM、存储健康度。
服务端文件展示请求/SSE 指标，客户端文件展示目标端指标。

### 历史趋势 `metrics/metrics.db`

SQLite 每 10 秒异步写入一批数据，默认保留 7 天。数据库默认放在当前目录的 `metrics/` 文件夹（自动创建），实时面板 `metrics.log` 仍在根目录方便 `watch`。历史数据**以 delta（周期增量）为主**：不再重复写入累计 totals，趋势统一按 delta 聚合；当前值为 0 的指标直接跳过，以控制数据库体积。

主要表：

| 表 | 用途 |
|---|---|
| `metric_samples` | delta/速率/gauge/分桶时间序列（不写累计 totals，零值跳过） |
| `ip_usage` | 每周期 Top N + overflow 的 IP 用量 |
| `path_usage` | 每周期 Top N + overflow 的路径用量 |
| `error_stats` | 错误分类计数 |

`metric_samples` 建有 `(kind, ts)` 复合索引，1m/10m/1h/24h 的 `kind='delta' AND ts>=?` 窗口查询可直接命中。内置视图：`v_requests_1m`、`v_metric_1m`。

常用趋势查询：

```sql
-- 每分钟请求数（最近 60 分钟）
SELECT bucket, requests FROM v_requests_1m ORDER BY bucket DESC LIMIT 60;

-- 任意指标的一分钟聚合（例如隧道出向字节）
SELECT bucket, value FROM v_metric_1m
WHERE role = 'server' AND name = 'tunnel.bytesOut'
ORDER BY bucket DESC LIMIT 60;

-- IP 请求趋势
SELECT ts / 60 * 60 AS bucket, ip, SUM(requests) AS requests
FROM ip_usage
GROUP BY bucket, ip
ORDER BY bucket DESC, requests DESC
LIMIT 50;

-- 错误分类趋势
SELECT ts / 60 * 60 AS bucket, category, SUM(count) AS count
FROM error_stats
GROUP BY bucket, category
ORDER BY bucket DESC;
```

### 配置

| 系统属性 | 默认值 | 说明 |
|---|---|---|
| `httpproxy.metrics.enabled` | `true` | 是否启用监控 |
| `httpproxy.metrics.interval.seconds` | `10` | 面板/落库周期 |
| `httpproxy.metrics.file` | `metrics.log` | 实时面板文件 |
| `httpproxy.metrics.db` | `metrics/metrics.db` | SQLite 文件（目录自动创建） |
| `httpproxy.metrics.retention.days` | `7` | 历史保留天数 |
| `httpproxy.metrics.maxIps` | `10000` | 内存中 IP 基数上限 |
| `httpproxy.metrics.maxPaths` | `1000` | 内存中路径基数上限 |
| `httpproxy.metrics.storeTopIps` | `100` | 每周期落库 IP 数 |
| `httpproxy.metrics.storeTopPaths` | `100` | 每周期落库路径数 |
| `httpproxy.metrics.fileTopIps` | `10` | 面板展示 IP 数 |
| `httpproxy.metrics.fileTopPaths` | `10` | 面板展示路径数 |

示例：

```bash
java -Dhttpproxy.metrics.interval.seconds=10 \
     -Dhttpproxy.metrics.file=metrics-server.log \
     -Dhttpproxy.metrics.db=metrics/metrics-server.db \
     -jar http-proxy.jar server
```

### 性能约束

- 业务线程只做 `LongAdder`/`AtomicLong` 自增和当前周期 map 查找；
- 1 秒采样线程与 10 秒汇总/趋势查询线程拆成两个独立调度器，趋势查询不会延迟采样；
- SQLite 写入独立线程 + 有界队列（满则丢弃并计数），不会阻塞主链路；
- per-IP/per-path 只保留当前周期，上限溢出归入 `__overflow__`；本周期为空而沿用最近一次非空快照时，面板会标注「最近一次非空快照」，且不会重复落库；
- 方法维度只保留标准 HTTP 方法，其余归入 `OTHER`，避免基数无界增长。

监控输出文件与数据库已在 `.gitignore` 中忽略，不会提交。

## 常见问题

### 1. 连接断开

检查心跳日志是否正常输出（每 30 秒一次）。如果没有，可能是防火墙或 NAT 超时。

### 2. IP 白名单不生效

检查 `ip-whitelist.txt` 格式，确保没有多余的空格或注释符号。

### 3. SSE 响应异常

确认 `Content-Type: text/event-stream` 头正确传递。

## License

MIT