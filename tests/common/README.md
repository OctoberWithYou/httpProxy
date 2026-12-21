# tests/common — 公共测试 harness（TSE 维护，qa-auth / qa-proxy / TSE 共用）

本目录实现 [`docs/test-plan.md`](../../docs/test-plan.md) v1.2 §4/§9 的公共测试能力。**只使用 Python 3.13 标准库**（`cryptography` 仅用于 `pki.py` 生成测试证书，本机已安装），不依赖 pytest/httpx/requests。所有权：TSE；QA 只在自己的 `tests/e2e/{auth,config,instances,ui,security,proxy,restart}/` 与 `tests/perf/` 内编写用例，需要扩展公共能力时先与 TSE 协调，避免破坏并行中的套件。

## 1. 快速开始（QA 用例模板）

把下面模板复制到 `tests/e2e/auth/test_example.py`（目录名按你的 WP 职责选择）：

```python
"""TC-B08: the 5th bad login triggers a 60s ban (R-22)."""
import sys
import unittest
from pathlib import Path

TESTS = Path(__file__).resolve().parents[3] / "tests"   # new/tests (auth -> e2e -> tests)
sys.path[:0] = [str(TESTS / "common"), str(TESTS / "fixtures")]

import harness                 # noqa: E402
import http_raw                # noqa: E402
import runner                  # noqa: E402


@runner.tag("auth", "ban", "p0")
class LoginBanSmokeTest(harness.HarnessCase):
    TC_ID = "TC-B08"
    REQUIREMENTS = ("R-22", "R-23")

    def test_fifth_failure_bans_for_60s(self):
        server = self.start_server()                     # leased admin port + isolated dataDir
        api = self.api_for(server)                       # logged-in AdminApi (cookie + CSRF)
        # Use the shared mock target + real client when you need data-plane traffic:
        target = self.start_target()
        inst = api.post("/api/instances", json_body={
            "name": "t", "proxyPort": self.ports.lease(), "tunnelPort": self.ports.lease(),
            "targetHost": "127.0.0.1", "targetPort": target.port,
        }).json()
        api.post(f"/api/instances/{inst['id']}/start")
        # ... assertions with self.assertStatus / self.assertErrorEnvelope ...
```

运行：

```powershell
# 在 D:\proxy\new 下
python tests\common\runner.py --tags auth,ban --run-id demo-1
python -m unittest discover -s tests/e2e/auth -p "test_*.py" -v   # WBS 原生命令（无标签过滤）
```

- 每个测试**独立** `dataDir` + 动态端口；`HarnessCase` 在 `tearDown` 自动强杀已启动的 server/client/MockTarget。
- 建议每个测试类只启动一个 server；测试间需要清零封禁时用“成功登录 / 外部原子改写 bans.json / 新 dataDir”，不要复用被锁 IP 的服务做无关用例。
- 用例里出现产品二进制缺失时：`self.skip_if_missing_server()` 等价于调用 `harness.skip_if_missing_server()` → 记为 `SKIP(env)`；**SKIP 永远不算 PASS**，最终验收运行必须零 SKIP。

## 2. 模块速查

| 模块 | 提供什么 |
|---|---|
| `config.py` | `load_config(run_id=None)` → `Config`（路径、二进制、run_id、artifacts）；`HTTPX_*` 环境变量覆盖；`DEFAULT_ADMIN_USER/PASSWORD`（测试输入） |
| `harness.py` | `start_server()` / `start_client()`、`ServerHandle`/`ProcessHandle`、`PortAllocator`/`lease_port`/`free_dual_stack_port`、`poll_until`/`wait_until`/`WaitTimeout`、`tcp_refused`/`tcp_connectable`/`tls_handshake_ok`、`atomic_write_*`/`write_bans_atomic`、`deny_write`/`allow_write`（ACL 故障注入）、`clean_env`、`collect_env_info`、`build_fingerprint`、`run_command`、`quiesce`、`HarnessCase`、`skip_if_missing_server/client` |
| `http_raw.py` | 标准库 HTTP/1.1+TLS 客户端：`request/http_request/https_request/http_get/https_get`、`raw_tcp_exchange`/`raw_tls_exchange`/`plaintext_probe`/`tls_version_handshake`/`tls_peer_cert_der`、`build_request_bytes`/`chunked_body`、`HttpResponse`（保留重复头、`set_cookie`、`error_code()`）、`AdminApi`（自动 Cookie + CSRF，`login/login_ok/logout/get/post/patch/put/delete/snapshot/instances/audit/logs`） |
| `pki.py` | `write_bundle(dir)` 生成 test CA / server-good（含 SAN localhost,127.0.0.1,::1）/ localhost-only / target-good / expired / mismatch / corrupted；`fingerprint_pem/fingerprint_file`；`generate_self_signed`；CLI：`python tests\common\pki.py --out <dir>` |
| `probes.py` | HPX3 v3 原始探针：`frame`、`client_hello_frame`、`parse_auth_ok`、`probe_tunnel_auth(port, token)`（解密 SERVER_AUTH_OK 得到 target/compressionLevel/heartbeat/…）、`raw_tls_send_collect`、负例生成器（错魔数/版本/flags/超大 length/旧 HPX2/未认证业务帧）、`encode_post_auth_frames()`（Node 24 zstd 夹具） |
| `secret_scan.py` | `scan_bytes/scan_file/scan_tree`（UTF-8/UTF-16LE/URL 编码检测）、CLI `--marker --path [--exclude/--exclude-glob] --json-out`（exit 0 干净 / 1 命中） |
| `metrics_oracle.py` | `AC111_LEDGER`、`numeric_delta/demand_delta/wait_for_totals`、`quiesce`、SQLite 只读助手 `sqlite_rows/sqlite_scalar/sqlite_sum_delta/sqlite_audit` |
| `runner.py`（别名 `run_suite.py`） | `@tag(...)`、`select_tests`、标签过滤、`RecordingTextResult`、`runner-results.json`；`--tags a,b`（OR）、`--exclude-tags`、`--run-ban-long`、`--start-dir`、`--list-tags`；退出码 0 全过 / 1 有失败 / 5 未选中任何用例 |
| `docker_env.py` | `probe_docker()` → `DockerStatus(level=READY|CLI_MISSING|DAEMON_UNREACHABLE|PERMISSION_DENIED|COMPOSE_MISSING|DAEMON_ERROR)`；`require_docker()`；CLI `--json`（exit 0 READY / 3 不可用） |

`tests/fixtures/`（`mock_target.py`、`tcp_relay.py`、`hpx3_fixture.mjs`、`docker/`）见 [`../fixtures/README.md`](../fixtures/README.md)。

## 3. 环境变量（test-plan §9.1）

| 变量 | 默认 | 说明 |
|---|---|---|
| `HTTPX_SERVER_BIN` / `HTTPX_CLIENT_BIN` | `new/target/release/httpx-server.exe` / `httpx-client.exe` | 真实二进制路径 |
| `HTTPX_WEB_OUT` | `new/web/out` | 前端导出目录（`--static-dir`） |
| `HTTPX_ARTIFACTS_DIR` | `new/tests/artifacts` | 运行证据根（<root>/<run-id>/） |
| `HTTPX_RUN_ID` | 自动生成 | runner / summarize 共享的 run id |
| `HTTPX_KEEP_ARTIFACTS` | `0` | `1` 时保留通过用例数据（失败现场始终保留日志/证据） |
| `HTTPX_RUN_BAN_LONG` | `0` | `1` 或 `--run-ban-long` 时包含真实 60s 等待用例 |
| `HTTPX_GRACEFUL_SIGNAL` | `console_ctrl` | 优雅退出注入方式（OPEN-02 由 TSE 在 G1 验证） |
| `HTTPX_DEFAULT_ADMIN_PORT` | `9443` | 仅默认视图/零配置用例使用（不带 `--admin-port`） |
| `HTTPX_DOCKER_BIN` | 自动查找 | Docker CLI 位置（可选能力） |
| `HTTPX_ORIGIN_DIR` | `D:\proxy\origin` | origin 只读校验目标 |

## 4. 常用写法

```python
# 1) 登录失败 / 封禁流程（不自动跟随、不重试）
resp = api.login(username="admin", password="wrong")          # 401/429 不抛异常
assert resp.status == 401 and resp.json()["error"]["code"] == "INVALID_CREDENTIALS"
resp = api.login()                                             # 默认 admin / 测试口令；200 时保存 cookie+csrf

# 2) 另一来源 IP（需服务器以通配地址监听：start_server(admin_bind=None)）
api6 = server.new_api(host="::1")                                # 或 AdminApi(port, host="::1")
api6.login_ok()

# 3) 原始 HTTPS 请求（absolute-form / 重复头 / 带 .. 的路径保真）
raw = http_raw.build_request_bytes("GET", "/echo%2F1//a/../b?x=1", [("Host", "evil.example")])
reply = http_raw.raw_tls_exchange("127.0.0.1", proxy_port, raw, recv_timeout=1.5)

# 4) 建实例/启停/对齐契约字段
inst = api.post("/api/instances", json_body={...}).json()
api.post(f"/api/instances/{inst['id']}/start")

# 5) 写封禁文件热加载（外部原子写）
harness.write_bans_atomic(server.path("bans.json"), [{"ip": "127.0.0.1", "failedCount": 5,
                        "permanent": False, "bannedUntil": "<RFC3339 past>"}])

# 6) 启动客户端（经可控中继观测/注入半开）
from tcp_relay import TcpRelay
relay = TcpRelay("127.0.0.1", inst["tunnelPort"]).start()
client = self.start_client(server_port=relay.port, token=inst["tunnelToken"], client_id="qa-1", insecure=True)
relay.pause(); relay.resume(); relay.rst_to_server(); relay.stats()

# 7) HPX3 连接级参数探针（server-good 证书场景可用 cafile=...，自签用 verify=False 或 insecure 等价）
info = probes.probe_tunnel_auth(inst["tunnelPort"], inst["tunnelToken"], client_id="probe")
assert info["ok"] and info["auth"]["compressionLevel"] == 22

# 8) 指标收敛（等待连续两个周期 totals 不变）
snap = harness.quiesce(api, timeout=30)

# 9) 故障注入（不可写存储）；无论断言成败都在 finally 恢复权限
harness.deny_write(server.path("audit", "audit.jsonl"))
try:
    ...  # 期望 500 INTERNAL_ERROR 等
finally:
    harness.allow_write(server.path("audit", "audit.jsonl"))
```

**断言纪律（TQ-01…TQ-04）**：断言必须来自 R/AC/契约原文而不是实现；覆盖边界/错误/取消/安全/脱敏；不要用固定长 `sleep` 同步（用 `poll_until` + 上限；仅封禁真实到期等 AC 明确要求的等待除外）；不要为通过而放宽断言或跳过失败用例；失败信息带上期望 vs 实际。

## 5. 结果与报告

`runner.py` 写 `<artifacts>/<run-id>/runner-results.json`（每条记录 `id/tc/requirements/tags/status(PASS|FAIL|SKIP)/durationMs/message`）。`tests/acceptance/summarize.py` 按 test-plan §7 的 `TC→R` 映射汇总为 `report.json` / `report.md`（只有 PASS 才算通过；SKIP/PARTIAL/NOT RUN 均计为缺口；仅供验收参考，**自动化汇总不等于验收通过**）。自检入口：`python tests\acceptance\selftest.py`。

## 6. 已知环境注意点

- **Windows loopback 拒绝连接约需 2s**：`tcp_refused()` 默认超时 4s；测试“端口已关闭”请用 `harness.tcp_refused(...)` 或 `wait_until`，不要用 0.5s 直接 `connect_ex`。
- 服务端默认 `adminBind=0.0.0.0` 为 IPv4+IPv6 双栈；`--admin-bind 127.0.0.1` 只监听 IPv4。需要 `127.0.0.1` 与 `::1` 两个来源 IP 的用例请 `start_server(admin_bind=None)`。
- CLI 覆盖 `--admin-port <lease>` 时 `pendingRestart` 初始含 `"adminPort"` 是契约预期（config.md §11）；只有不带覆盖的默认视图用例才期望 `pendingRestart=[]`。
- Docker 是可选的隔离网段增强；不可用时 `docker_env.probe_docker()` 返回明确 `level`，相关用例应记录 `SKIP(env)` 而不是 PASS。Docker 运行约束（用户 22:55）：只允许非交互 CLI、后台运行（`docker compose up -d`/`down`/`ps`/`logs`/`exec -T`；脚本用 `stdin=DEVNULL` + `CREATE_NO_WINDOW`）；不打开/不占用 Docker Desktop GUI、不弹前台窗口/交互登录；`docker.exe` 经 `HTTPX_DOCKER_BIN` 或典型安装路径定位（`find_docker`，只读 PATH 不修改）；容器/网络/临时 `.env` 由 `docker_e2e.py` 在 `finally` 自动清理并校验。详见 [`../fixtures/docker/README.md`](../fixtures/docker/README.md) 与 test-plan §4.10。
- 质量门禁：任何“通过”需按 `docs/quality-gate.md` 完成 owner 自检 → SE review pass → TSE 验证 → PM 签署；测试代码质量项为 TQ-01…TQ-04。
