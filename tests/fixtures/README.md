# tests/fixtures — 共享夹具（Mock Target / 可控中继 / HPX3 帧 / Docker 拓扑）

所有权：TSE 协调；qa-auth / qa-proxy 可直接复用并提出增量需求。**不要破坏已文档化的路由、控制 API 与统计字段**（多个套件并行使用）。Python 夹具只使用标准库（`mock_target.py` 仅在 `tls=True` 且未提供证书时调用 `tests/common/pki.py` 生成自签证书，该生成器使用本机已安装的 `cryptography`）；`hpx3_fixture.mjs` 需要 Node 24 内置 zlib zstd。

## 1. `mock_target.py` — 可控目标

```python
import sys
from pathlib import Path
sys.path[:0] = [str(Path("tests/common").resolve()), str(Path("tests/fixtures").resolve())]
from mock_target import MockTarget

target = MockTarget(tls=True).start()      # tls=True 自动生成自签证书（pki.py）；也可传 tls_certfile/tls_keyfile
target.port, target.tls_port, target.control_port
target.stats(); target.reset(); target.release("hang"); target.emits(); target.hits(); target.stop()
```

独立进程（容器/手工调试）：`python tests\fixtures\mock_target.py --port 18080 --control-port 18081 [--tls-self-signed --tls-port 18443]`，启动后 stdout 打印一行 `{"event":"listening",...}`。

### 路由

| 路由 | 行为（测试断言依据） |
|---|---|
| `/ok` | 200，体 `0123456789`（10B），`X-Target: ok` |
| `/a`、`/b` | `/a` 200 体 100×`A`；`/b` 200 体 20×`B`（AC-111.1 台账） |
| `/echo`（含 `/echo%2F…`、`/echo/…` 变体） | 200 JSON：`method`、`rawTarget`（逐字符原样）、`headers`（有序 `[k,v]` 列表，保留重复）、`bodyLen`、`bodySha256`、`host`、`acceptEncoding`、`path` |
| `/hash` | 200 JSON `{len, sha256, headHex, tailHex}` |
| `/bytes?n=&seed=`、`/binary` | 确定性伪随机字节（`random.Random(seed).randbytes(n)`，默认 n=1024，上限 64 MiB） |
| `/gzip` `/br` `/deflate` | 200 + 对应 `Content-Encoding` 的不透明字节（gzip 为 `httpx-gzip-payload-`×64 的 gzip 字节，可标准解码） |
| `/redirect`、`/cookies`、`/hop` | 302+`Location`；200+`X-Resp: v`+两条 `Set-Cookie: a=1/b=2`；200+`Connection: X-Remove`、`X-Remove`、`Keep-Alive`、`Upgrade`、`Proxy-Authenticate`、`X-Keep` |
| `/status/<code>?body=&ct=` | 指定状态码/体/Content-Type（默认 `status-<code>`、text/plain） |
| `/empty200` `/204` `/304` `/json` | 空体 200 / 无体 204 / 304+ETag / `{"ok":true,"json":true}` |
| `/sse?events=3&gapMs=60&id=sse&gate=&startDelayMs=` | `text/event-stream; charset=utf-8`，chunked；每事件 10 字节 `data: 0N\n\n`，逐事件 flush；默认间隔 60ms（保证 3 事件=3 个 `SSE_CHUNK`）；`gate` 在第 1 个事件后等待放行；正常以 `0\r\n\r\n` 结束 |
| `/sse/mixedcase` | 同 `/sse`，`Content-Type: Text/Event-Stream` |
| `/sse/infinite?size=65536&intervalMs=0&id=` | 无限 chunked 事件，直到对端断开/停止；对端关闭记录到 `closedEvents` |
| `/sse/abort`、`/sse-count` | 2 个事件后 RST；分配 `seq` 的 SSE 流 |
| `/slow?ms=&id=` | 线程内睡眠（不阻塞其他连接），返回 `slow:<id>` |
| `/hang`、`/hang-headers?gate=hang&maxWaitMs=30000` | 读完请求后阻塞在 gate，放行后 200 `released` |
| `/count`、`/counter` | 非幂等自增 `seq`，返回 `{seq, len, sha256}` + `Cache-Control: no-store` |
| `/close-before-headers`、`/malformed`、`/close-mid-body`、`/delay-body?ms=`、`/slow-upload?ms=` | 响应头前 RST / 非法响应字节 / 声明 Content-Length=1000 但 100B 后 RST / 先发 10B 停顿再发 10B / 慢速读取请求体 |
| 其他 | 404 JSON `{"error":"not_found","rawTarget":...}` |

### 控制 API（独立 `control_port`，不经过代理/不计指标）

`GET /health`、`GET /stats`（`hits`, `totalRequests`, `requests`（最近 500 条完整记录）, `connections`, `active`, `maxActive`, `emits`, `closedEvents`, `countSeq`, `gates`）、`GET /emits`；`POST /reset`、`POST /release?gate=hang`、`POST /gate/reset?name=hang`、`POST /config {"release":[...]}`、`POST /stop`。

> 直接 HTTP 调控制端口：`http_raw.http_get(target.control_port, "/stats")`（`http_raw` 对 `scheme="http"` 默认；`http_get` 即明文 HTTP）。**不要通过被测 `proxyPort` 访问控制口**。

## 2. `tcp_relay.py` — 可控透明 TCP 中继（TLS 透传）

```python
from tcp_relay import TcpRelay
relay = TcpRelay("127.0.0.1", tunnel_port).start()   # 或 TcpRelay(target_port=...).start()
client = start_client(server_port=relay.port, token=..., insecure=True)
relay.pause(); relay.resume()             # 双向静默（半开链路，R-59）
relay.freeze_s2c(True/False)              # 仅冻结 服务端→客户端（或恢复）
relay.freeze_c2s(True/False)              # 仅冻结 客户端→服务端
relay.rst_to_server()                     # 对所有连接双腿 RST（模拟客户端猝死，R-63/R-81）
relay.close_all()                         # FIN 优雅关闭
relay.stats()  # c2s_bytes, s2c_bytes, c2s_bursts, s2c_bursts, total_connections, active, peak_active, paused, s2c_frozen, c2s_frozen, port
relay.reset_stats(); relay.stop()
```

用途：半开心跳检测（`pause` 后轮询 `connectedClients`）；多客户端分发归属（每客户端一个 relay，比较 `s2c_bytes`/`s2c_bursts` 增量，R-62）；不复用产品日志即可定位请求由哪个客户端处理。

## 3. `hpx3_fixture.mjs` — 认证后 zstd 帧夹具（Node 24）

读取 stdin JSON：`{"frames":[{"type":1,"flags":0,"streamId":1,"payloadHex":"00ff","lengthOverride":4294967295}], "rawHex":"可选已编码明文"}`，输出 `{"zstdHex","rawHex","frameCount","node"}`。压缩使用 `zlib.zstdCompressSync`（Node ≥22.15；本机 v24.13.0）。Python 调用：`probes.encode_post_auth_frames([...])`。用于 `probe_tunnel_auth` 之外需要向已认证隧道注入非法/超限/保留 flags 帧的健壮性测试（R-139）——真实握手后发送该 zstd 流。

## 4. `docker/` — 可选隔离网段拓扑

见 [`docker/README.md`](docker/README.md)：compose 五网络拓扑、Dockerfile、`probe_tool.py`、后台/非交互 CLI 约定与设计说明。**状态（t24/t19 round 2 后）**：评审时探测为 READY（docker 29.10.2 / Docker Compose v5.8.1；实时以 `docker_env.py` 为准）；t12/t18/t24 仅做静态/计划校验（`compose config -q` 通过），**未构建镜像、未 `compose up`、未实跑容器场景，Docker 场景不得记为 PASS**。Docker 属可选补充能力（`OPEN-19`）：**F-02 已 closed**——t20 交付 `new/.dockerignore`（2,538 B、27 patterns、SHA-256 `396673FA…`；t20 实测 raw 505.29 MiB → received 2.89 MiB；SE t19 独立 buildx 探针 180 文件 / 3,195,993 B ≈ 3.05 MiB，必需输入均在、排除目录均不在）；F-05 closed；SE t19（round 2）结论 needs_revision（F-01-R high、F-04-R/F-03-R/F-06 low），**t24 已修复 F-01-R/F-04-R/F-03-R/F-06 并提交 round 3 复审（t25）**；须 SE pass → TSE 验证 passed → PM 签署后，才由 PM 另派首次实跑（**当前 Docker 首次实跑仍 NO-GO，不要启动容器**）；Windows 本机套件仍是主验收路径。

**Docker 运行约束（用户 22:55）**：所有 Docker 操作只走非交互 CLI、容器与网络全部后台运行（`docker compose up -d` / `down` / `ps` / `logs` / `exec -T`），脚本以 `stdin=DEVNULL` + Windows `CREATE_NO_WINDOW` 调用；**不打开/不占用 Docker Desktop GUI，不弹前台窗口或交互登录**；`docker.exe` 经 `HTTPX_DOCKER_BIN` 或典型安装路径定位，不改 PATH；容器/网络/临时 `.env` 由脚本在 `finally` 自动清理并校验无遗留（`--keep` 仅调试例外并提示手工清理命令）。

## 5. 变更约定

- 新增路由/控制字段向后兼容；不要修改既有路由的字节/状态语义（AC-111 台账依赖 `/a` 100B、`/b` 20B、`/sse` 10B/事件）。
- 所有测试日志/断言中的秘密仅限测试标记（如 `SECRET-AUTH-<runid>`），不得写入真实凭据或长期令牌。
