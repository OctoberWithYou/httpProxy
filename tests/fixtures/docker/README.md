# Docker 隔离网段 E2E 资产（可选增强）

> **当前状态（2026-12-20，t24 修复轮定稿；待 SE t25 round 3 复审）**：环境探测经历 `CLI_MISSING` → `DAEMON_UNREACHABLE` → 评审时 `READY`（docker 29.10.2 / Docker Compose v5.8.1；实时状态以 `python tests/common/docker_env.py --json` 为准）。`docker compose -f tests/fixtures/docker/docker-compose.yml --env-file <tmp>/.env config -q` 静态校验 exit 0（7 个服务、5 个 `internal: true` 网络、无宿主端口、无 privileged/socket，子网与设计一致）。**t12、t18 与 t24 修复轮均未构建镜像、未 `compose up`、未执行场景；无 Docker PASS 记录，Docker 场景不得记为 PASS。** SE t17（round 1）needs_revision → t18 修复 → SE t19（round 2）结论 **needs_revision**：F-01-R（high，exec 探针原始 stdout 泄漏转义 JSON 中 csrfToken）、F-04-R（low，带 `.` 的 run-id 生成非法 Compose 项目名）、F-03-R（low，t20 后文档漂移）、F-06（low，`--results-json` 任意路径）；F-02（`new/.dockerignore`）与 F-05 已 closed。**t24 已修复 F-01-R/F-04-R/F-03-R/F-06（及 down() 遗留查询异常兜底）**：exec 探针原始 stdout/stderr 不再写入 transcript（`compose(..., log_output=False)`），`_redact` 增加转义 JSON 模式；selftest 用真实 probe_tool 同形夹具（含 `text` 字段）经 mocked `subprocess.run` 驱动 `exec_probe()+login()` 全路径，输出 `SELFTEST_F01_TRANSCRIPT: TRANSCRIPT_LEAK_CSRF_ESCAPED=False …` 与 artifacts hits=0；带 `.` 的 run-id 归一为 `-` 并用真实 `docker compose -p … config -q` 验证；`--results-json` 限定 artifacts 根/run_dir 内。**F-02 closed（t20）**：`new/.dockerignore` 2,538 B、27 patterns、SHA-256 `396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b`；t20 实测 raw 505.29 MiB → received 2.89 MiB；SE t19 独立 buildx 探针 180 文件 / 3,195,993 B ≈ 3.05 MiB，必需输入均在、排除目录均不在。**当前 Docker 首次实跑仍 NO-GO**：须 t24 经 SE round 3 复审（t25）pass → TSE 验证 passed → PM 签署后，才由 PM 另派首次实跑（OPEN-19）。Windows 本机套件（`tests/e2e/*` + `tests/common/runner.py`）仍是主验收路径。

## 0. 后台/非交互 CLI 约定（用户 2026-12-20 22:55，强制；QA 复用须知）

- **只用非交互 CLI、全部后台运行**：`docker compose up -d --build`、`down -v --remove-orphans`、`ps`、`logs --no-color --timestamps`、`exec -T <svc> ...`；不 `attach`、不用 `-it`/TTY、不跑前台交互容器。编排器 `docker_e2e.py` 的所有子进程都以 `stdin=subprocess.DEVNULL` 且 Windows 下 `CREATE_NO_WINDOW` 启动（`tests/common/docker_env.py::background_subprocess_kwargs`），不弹控制台窗口。
- **不打开/不占用 Docker Desktop GUI**：脚本只调用 docker CLI，不启动 GUI、不弹前台窗口、不触发交互式登录、不关闭用户已打开的界面；daemon 未就绪时按 `SKIP/BLOCKED(ENV)` 降级（见下），不尝试拉起 GUI。
- **不改 PATH**：`docker_env.find_docker()` 按 `显式参数 > HTTPX_DOCKER_BIN > PATH（只读检查）> 典型安装路径` 定位 `docker.exe`（如 `C:\Program Files\Docker\Docker\resources\bin\docker.exe`）；不要求用户改 PATH/环境变量。
- **自动清理**：`docker_e2e.py` 在 `finally` 中先收集证据，再执行 `down -v --remove-orphans`（若有遗留则以项目 label 复查并有限重试一次），并删除临时令牌 `.env`；`cleanup` 报告写入 `docker-results.json`（`envFileRemoved`、`leftoverContainers`、`leftoverNetworks`、`clean`、`note`）。清理不干净时运行判失败（exit 1），不会假通过。仅 `--keep`（调试）保留工程与 `.env`（写入时尽量 `chmod 0600`），并在 `cleanup.note` 打印手工清理命令：`docker compose -p <project> -f <compose> --env-file <env> down -v --remove-orphans`。
- **凭据脱敏（t17 F-01 + t19 F-01-R 修复）**：`transcript.log` 从不写入探针原始结果——`compose(..., log_output=False)` 用于所有 `exec_probe()` 调用（即 `docker compose exec -T … probe_tool.py …`），只记录已脱敏命令行与 `compose rc=…`（输出占位 `(exec probe output suppressed; see sanitized probe summary)`）；`_log_probe()` 仅写 `_sanitize(result)` 之后的摘要。`_sanitize()` 按字段名掩码 `setCookie`/`Set-Cookie`/`Cookie`/`csrfToken`/`token`/`tunnelToken`/`password`/`Authorization` 等（递归 dict/list/str）；`login()` 以 `log_result=False` 运行探针 → `_remember_login_secrets()` 先登记 Cookie/CSRF → 再 `_log_probe()`。`_redact()` 保留原有模式（`httpx_admin_session=…`、`Set-Cookie:`、`X-CSRF-Token`、`"csrfToken"`/`"password"`、`Bearer …`）与已知秘密集（临时令牌、默认测试口令、登录后 Cookie 值/CSRF），并新增**转义 JSON 模式**（`\"csrfToken\"`、`\"password\"`、`\"tunnelToken\"`、`\"token\"`、`\"X-CSRF-Token\"`），覆盖 probe_tool 的 `text` 响应体内层 JSON；`compose` 命令行、容器日志（`collect_evidence`）、`docker-results.json` 失败消息同样经脱敏。自检回归 `selftest.py::test_docker_transcript_redaction_and_temp_cleanup`：`raw_login` 含真实 probe_tool 输出形状的 `text`（转义 JSON 响应体含 csrfToken）、`headers`、`setCookie`；用 `mock.patch` 驱动 `exec_probe()`+`login()` 完整路径（并覆盖非登录探针），断言 transcript 与整个 `selftest-docker-redact/` 目录不含 Cookie/CSRF（含转义形式）/默认口令/令牌；输出 `SELFTEST_F01: SESSION_COOKIE_LEAKED=False CSRF_LEAKED=False TOKEN_MASKED=True PASSWORD_LEAKED=False`、`SELFTEST_F01_TRANSCRIPT: TRANSCRIPT_LEAK_CSRF_ESCAPED=False TRANSCRIPT_LEAK_CSRF_PLAIN=False TRANSCRIPT_LEAK_COOKIE=False TRANSCRIPT_LEAK_PASSWORD=False TRANSCRIPT_LEAK_TOKEN=False`、`SELFTEST_F01_ARTIFACTS: hits=0 markers=6`；并验证 `.env` 默认清理、`--keep` 例外可强制清理。
- **`.env` 生命周期**：仅在 `up()` 写入本次随机令牌（`t_<hex>_<hex>`，非产品长期凭据），默认在 `down()` 自动删除；`--keep` 时不删除并打印手工清理命令。
- **`--run-id` / 项目名 / `--results-json` 校验（t17 F-04 + t19 F-04-R/F-06 修复）**：`--run-id` 允许字符集 `^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$`（字母数字开头，可含 `.`、`_`、`-`，长度 ≤41，不含 `..`）；Compose 项目名按 `re.sub(r"[^a-z0-9-]+", "-", ("httpx-e2e-" + run_id).lower()).strip("-")[:63].strip("-")` 归一（`.` 与 `_` 等连续非法字符统一成 `-`，首尾字母数字，长度 ≤63；例：`2026.12.20-01` → `httpx-e2e-2026-12-20-01`；run-id 中的 `.` 仅用于 artifacts 目录名）；`run_profile.py` 的 `_safe_run_id` 使用同一白名单。`--run-dir` 与 `--results-json` 解析后必须位于 `HTTPX_ARTIFACTS_DIR`（默认 `tests/artifacts`）内（`--results-json` 允许位于 artifacts 根或本次 run_dir 之下），否则 stderr 提示 + exit 2、不创建目录/不写文件（且在校验失败时不调用 Docker）。自检回归 `selftest.py::test_run_id_validation_and_confinement` 覆盖带 `.` 的 run-id、真实 `docker compose -p <project> … config -q`（及旧非法项目名被拒的反例）、`--results-json` 越界 exit 2。
- **Docker 不可用降级**：`docker_e2e.py` 写 `docker-results.json`（所选场景全部 `status=SKIP`，`message` 含 `SKIP(env): Docker unavailable [LEVEL]`，`degradedReason` 记录原因）并 exit 3（`--allow-degrade` 只把退出码改为 0，记录仍 SKIP）；`run_profile --profile docker` → `overall=DEGRADED_SKIP`、exit 3。**SKIP 永远不算 PASS**。
- **首次实跑前置（F-02 已由 t20 关闭；Docker 首次实跑仍 NO-GO，待 t24 round 3 复审 + 三签）**：`new/.dockerignore` 已由 backend-control（t20）交付并 closed——2,538 B、27 patterns、0 negation、SHA-256 `396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b`；t20 实测构建上下文 raw 505.29 MiB → received 2.89 MiB；SE t19 独立 buildx scratch 探针 180 文件 / 3,195,993 B ≈ 3.05 MiB，`Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`/`crates/**`/`tests/fixtures/mock_target.py`/`tests/fixtures/docker/probe_tool.py`/`tests/common/pki.py` 等必需输入均在，`target/`、`tests/artifacts/`、`data/`、`web/node_modules/`、`web/.next/`、`web/out/`、`**/__pycache__/` 等排除目录均不在上下文中（详见 `docs/reviews/t12-test-infra-review-r2.md` §2/§3）。**当前仍 NO-GO 的原因**：SE t19（round 2）对 tests 资产结论 needs_revision（F-01-R high、F-04-R/F-03-R/F-06 low）；t24 已修复并提交，须 SE round 3 复审（t25）pass → TSE 验证 passed → PM 签署 → 才由 PM 另派首次实跑（OPEN-19）。

## 拓扑（五张隔离的 internal bridge 网络，无宿主端口发布）

| 网络 | 子网 | 成员（静态 IP） | 用途 |
|---|---|---|---|
| `edge_net` | 172.30.1.0/24 | server .10、caller .20 | 代理调用方 → `server:20001`（`proxyPort`） |
| `client_net` | 172.30.2.0/24 | server .10、client-a .21、client-b .22 | 客户端 → `server:20002`（`tunnelPort`） |
| `target_net` | 172.30.3.0/24 | target .10、client-a .21、client-b .22（**server 不接入**） | 客户端 → `target:18080`；证明目标只能经隧道到达 |
| `admin_a_net` | 172.30.11.0/24 | server .10、admin-a .21（172.30.11.21） | 管理 API 来源 IP A（`https://server:9443`） |
| `admin_b_net` | 172.30.12.0/24 | server .10、admin-b .21（172.30.12.21） | 管理 API 来源 IP B |

- 所有网络 `internal: true`：容器只能在同一网络内互通，不允许出网；镜像需在 `compose up --build` 阶段构建/拉取（需要 crates.io、npm/rust 基础镜像与 apt 访问）。
- 同宿主机上的独立子网提供**真实不同来源 IP**：admin-a 的登录失败只计入 172.30.11.21，admin-b（172.30.12.21）不受影响（R-20/R-30/R-33）。
- 调用链：`caller(.20) -> server proxyPort 20001 -> tunnel -> client-a/b -> target:18080`；`caller` 直接 `tcp target:18080` 必须失败（隔离证据）。
- 服务：
  - `server`：`httpx-server --data-dir /data --admin-bind 0.0.0.0 --admin-port 9443 --static-dir /opt/httpx/web/out`（静态目录可不存在，不影响 API）
  - `target`：`mock_target.py --host 0.0.0.0 --port 18080 --control-port 18081`
  - `client-a` / `client-b`：`httpx-client --server-host server --server-port 20002 --insecure --client-id client-* --log-level debug`，令牌经环境变量 `HTTPPROXY_TUNNEL_TOKEN`（`--env-file` 提供）
  - `caller` / `admin-a` / `admin-b`：工具镜像（Python 3.12-slim + `probe_tool.py`），常驻 `sleep infinity`，由宿主 `docker compose exec -T <svc> python /opt/tools/probe_tool.py ...` 驱动

## 文件

| 文件 | 说明 |
|---|---|
| `docker-compose.yml` | 上述 7 个服务 + 5 个网络 + `e2e-data` 卷；构建上下文为 `new/`（`context: ../../..`） |
| `Dockerfile.rust` | `rust:1-slim-bookworm` 构建 `httpx-server`/`httpx-client` → `debian:bookworm-slim` 运行（`--locked`）。Docker 就绪后如出现 tag/依赖问题，按实际锁定并记录 |
| `Dockerfile.tools` | `python:3.12-slim` + `mock_target.py` / `pki.py` / `probe_tool.py` |
| `probe_tool.py` | 容器内探针（纯标准库）：`request --url ... --method ... [--header 'K: V'] --json ...` → JSON `{status, headers, json, text, setCookie, elapsedMs}`；`tcp --host --port` → `{connected, error}`；HTTPS 总是跳过证书校验（自签测试环境） |

编排器位于 `tests/acceptance/docker_e2e.py`，探测位于 `tests/common/docker_env.py`。证据写到 `<artifacts>/<run-id>/docker/`：`transcript.log`（字段级 + 模式级 + 已知值三重脱敏：token/cookie/csrf/password）、`logs/<service>.log`、`compose-ps.txt`；结果为 `<run-id>/docker-results.json`（含 `docker` 状态、`degradedReason`、`cleanup`、每条 `status`/`checks`）。`.env` 不属于归档证据，默认清理；`--keep` 时保留并提示手工清理。

## 命令

```powershell
cd D:\proxy\new

# 1) 探测（exit 0=READY，3=不可用；--allow-degrade 时始终 0）
python tests\common\docker_env.py --json

# 2) 离线计划（不需要 Docker；打印拓扑 + 场景步骤）
python tests\acceptance\docker_e2e.py --plan --run-id docker-plan-1

# 3) 实跑（Docker READY 时构建/启动/执行/取证/清理；不可用时写 SKIP 记录并 exit 3）
python tests\acceptance\docker_e2e.py --scenario all --run-id docker-1
python tests\acceptance\docker_e2e.py --scenario ban --run-id docker-ban --keep   # 调试保留工程

# 4) 通过 profile 运行（不可用时 orchestration.overall = DEGRADED_SKIP，exit 3）
python tests\acceptance\run_profile.py --profile docker --run-id docker-prof-1
```

手动 compose（先设置令牌，16–128 字符 `[A-Za-z0-9_-]`）：

```powershell
$env:HTTPX_E2E_TOKEN = 'docker_manual_token_1234567890'
docker compose -p httpx-e2e-manual -f tests\fixtures\docker\docker-compose.yml up -d --build
docker compose -p httpx-e2e-manual -f tests\fixtures\docker\docker-compose.yml ps
docker compose -p httpx-e2e-manual -f tests\fixtures\docker\docker-compose.yml down -v --remove-orphans
```

清理：编排器 `finally` 中执行 `down -v --remove-orphans`、按项目 label 复查有无遗留容器/网络、删除 `.env`，并把结果写入 `docker-results.json.cleanup`；清理不完整 → 运行失败（exit 1）。`--keep`（仅调试）跳过并在 `cleanup.note` 打印 `docker compose -p httpx-e2e-<runid> ... down -v --remove-orphans` 手工命令。异常中断后的手工清理同上；不要使用 `docker system prune` 等影响其他工程的操作。

## 场景（DOCKER-01…04，补充证据，不替代 Windows 本机验收）

| 场景 | TC | 关联需求 | 断言概要 |
|---|---|---|---|
| `cross` | DOCKER-01 | R-45、R-56、R-66、R-80 | caller 经 `server:20001/ok` 得到 200 `0123456789`（真实跨网段：caller→server→隧道→client→target）；caller 直连 `target:18080` 失败（server 不在 target_net） |
| `disconnect` | DOCKER-02 | R-62、R-63、R-64、R-80 | 两客户端在线 → 停两者 → `connectedClients` 0、实例仍 `running`、`lastError=null`、`since` 不变、代理 503 `NO_CLIENT_CONNECTED` → 启动 client-a → 计数 1、代理恢复 200；再做一轮 stop/start；`since` 始终不变 |
| `multi` | DOCKER-03 | R-57、R-62、R-64 | 两客户端在线时 6 次非幂等 `POST /count` 全部 200 且 `seq` 互异；停 client-b 后余下客户端继续服务 3 次且 `seq` 不重复；重启 client-b 恢复 2 在线 |
| `ban` | DOCKER-04 | R-20、R-30、R-33 | admin-a 错误口令 ×5 得到 `401,401,401,401,429`（第 5 次 `ban.failedCount=5, permanent=false`）；admin-a 正确口令仍 429；admin-b（另一子网）正确口令 200；`GET /api/bans` 仅含 admin-a IP `failedCount=5, active=true, stage=ban_1m`、不含 admin-b IP；caller 数据面请求仍 200 |

**降级语义**：Docker 不可用时 `docker_e2e.py` 为所选场景写 `status="SKIP"`、`message="SKIP(env): Docker unavailable [LEVEL]: ..."` 的 `docker-results.json`，退出码 3（`--allow-degrade` 仅把退出码变 0，记录仍为 SKIP）；`run_profile --profile docker` 的 `overall="DEGRADED_SKIP"`。`summarize.py` 会把 SKIP 计入缺口，不会升级为 PASS。

## 前置条件 / 首次实跑检查清单（环境就绪后执行）

1. Docker Desktop/engine 已启动；`python tests\common\docker_env.py --json` 返回 `available=true, level=READY`（`docker version`、`docker compose version`、`docker network ls` 均成功）。
2. 首次构建可访问 crates.io / Docker Hub / Debian apt；镜像基础 tag（`rust:1-slim-bookworm`、`debian:bookworm-slim`、`python:3.12-slim`）拉取成功；若不可用按实际平台锁定 tag 并记录。
3. Windows 容器模式不可用：需 Linux containers。
4. `new/.dockerignore` 已由 backend-control（t20）落地并 closed（F-02；2,538 B / 27 patterns / SHA-256 396673FA…；t20 与 SE t19 buildx 上下文证据见上）；SE t19 round 2 为 needs_revision（F-01-R/F-04-R/F-03-R/F-06，t24 已修）；待 SE round 3 复审（t25）pass、TSE 验证 passed、PM 签署后才可首次实跑（当前 NO-GO）。
5. 后台/非交互方式运行 `--plan` → `--scenario cross` → `all`（或 `run_profile --profile docker`）；实跑时 `docker_env.py` 必须为 READY；保存 `docker-results.json`、`docker/` 证据与 `cleanup.clean=true`，并在 `docs/reviews/` / 验收报告记录实测结论。
6. 任何 Docker 失败的场景状态为 `FAIL`（不是 SKIP）；仅“Docker 不可用/未就绪”属于环境性 SKIP，并需 SE/PM 知悉；清理不干净判失败。

## 安全注意

- 令牌/会话/Cookie 仅存在于本次临时 `.env`（默认运行结束自动删除）与进程内存；exec 探针原始 stdout/stderr 不入 transcript（`compose(..., log_output=False)`），`transcript.log`、探针结果摘要、compose 命令行、失败消息与容器日志均经 `_sanitize`/`_redact`（字段名、模式级含转义 JSON、已知值）处理后才写出；仍按测试证据管理，不贴入公开文档。
- 容器全部 internal，无宿主端口；`down -v` 会删除本工程卷（`e2e-data`），不影响其他 Docker 工程。
- 质量要求：脚本遵循 `docs/quality-gate.md`（Python 3 类型标注/无裸 except/超时/清理在 finally）；Docker 实跑前该目录资产需经 SE 评审。
