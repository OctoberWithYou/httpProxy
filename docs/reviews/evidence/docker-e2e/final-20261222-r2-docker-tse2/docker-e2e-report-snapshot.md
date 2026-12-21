# Docker 隔离网段 E2E 首次真实执行报告（OPEN-19；DOCKER-01…DOCKER-04；R2 最终 RC）

> **状态：R2 最终 RC 上 Docker 隔离网段 E2E 首次真实执行完成 — `4/4 场景 PASS`（`docker::cross`/`docker::disconnect`/`docker::multi`/`docker::ban`；18/18 子检查 PASS）；`FAIL=0、SKIP=0、BLOCKED=0`；exit=0；真实 `docker compose up -d --build` 构建镜像并运行容器（非 READY/非静态校验/非旧三签）；`cleanup.clean=true`。** 本报告不宣称项目最终验收/最终三签；Docker 场景为**可选增强/补充证据**，不替代 Windows 本机主验收流程，也不改变三签流程（`docs/quality-gate.md`）。
>
> 任务 `t153`（TSE `tse2`，attempt 1，2026-12-22）。权威口径：`docs/test-plan.md` §4.10（Docker 隔离网段 E2E 能力）、`tests/fixtures/docker/README.md`、`tests/acceptance/README.md`。R2 最终 RC 身份（TSE t147 冻结、PM 三签）：release server `6578fa3a…`（10,036,736B）/ client `bfea9af0…`（5,807,104B）/ web-out `d6ca7513…`（65 files/1,087,962B）；`origin` clean `d64ae14…`。

## 0. 结论摘要

| 项 | 结果 |
|---|---|
| Run ID | **`final-20261222-r2-docker-tse2`** |
| 执行命令 | `python tests/acceptance/docker_e2e.py --scenario all --run-id final-20261222-r2-docker-tse2 --up-timeout 2400`（后台/非交互 CLI；`docker_env.py --json` 与 `docker_e2e.py --probe` 均 exit0 READY 后执行） |
| 时间 / 耗时 | 2026-12-22T04:22:27.208+08:00 → 2026-12-22T04:28:50.544+08:00；**383.4s**（`docker-results.json.generatedAt=2026-12-21T20:28:50Z`） |
| 退出码 | **0** |
| Docker / Compose | Docker Engine **29.10.2**（Docker Desktop 4.103.0 (249122)，Linux 容器 `OSType=linux`，`x86_64`，8 CPU，8,300,138,496B 内存，overlayfs）；Docker Compose **v5.8.1**；`docker_env` level=**READY**，`detail=client=29.10.2 server=29.10.2` |
| 真实构建 | `docker compose -p httpx-e2e-20261222-042227-cf89 -f tests/fixtures/docker/docker-compose.yml --env-file <run>/docker/.env up -d --build` → **compose rc=0**（20:22:28Z → 20:28:11Z，**343s**；容器内 `cargo build --release --locked --bin httpx-server --bin httpx-client` `Finished release profile in 3m 35s`）；实际镜像 **`httpx-e2e-rust:local` `sha256:ac9c53c280841361de6d6831459f8b6b2d2b1abd49d85519df72e8aef6736443`**（153,467,098B，created 2026-12-22 04:28:03 +0800）、**`httpx-e2e-tools:local` `sha256:e6ed4774a45045e2140efce0bf0bc880d1f6cd157ab8f9f72da36e29ca853ded`**（177,621,139B，created 04:22:58 +0800） |
| 场景结果 | **4/4 PASS**：`docker::cross`（DOCKER-01，2 checks，1,331.03ms）、`docker::disconnect`（DOCKER-02，7 checks，8,777.95ms）、`docker::multi`（DOCKER-03，3 checks，8,045.21ms）、`docker::ban`（DOCKER-04，6 checks，5,078.87ms）；**18/18 子检查 PASS、0 FAIL、0 SKIP、0 BLOCKED**；`degradedReason=""`，`docker.level=READY` |
| 清理 | `cleanup={kept:false, envFileRemoved:true, leftoverContainers:[], leftoverNetworks:[], clean:true, note:"auto-cleaned (containers+networks+.env)"}`；独立复查：容器 0、网络仅 `bridge/host/none`、卷 0、项目 label 残留 0/0、临时 `.env` 不存在、无自有进程；镜像保留为构建产物（见 §7） |
| 结论 | **真实 PASS（Docker 范围）**：首次在 R2 最终 RC 上真实构建镜像、真实启动 7 服务/5 内部网络隔离拓扑、经 `docker compose exec -T` 驱动全部 4 个既有场景真实通过；无产品缺陷、无资产/脚本缺陷、无环境阻断、无修复（`docker_e2e.py`、compose、Dockerfile、`.dockerignore` 均未改）。仅代表 Docker 可选增强范围，不代签最终验收。 |

## 1. 环境与初始状态（只读探测；后台 CLI，不打开/不操作 Docker Desktop GUI，不停止/不重启 Docker）

| 项 | 值 / 证据 |
|---|---|
| `python tests/common/docker_env.py --json` | exit0；`available=true, level="READY", docker_bin="C:\\Program Files\\Docker\\Docker\\resources\\bin\\docker.exe", docker_version="29.10.2", compose_version="Docker Compose version v5.8.1", detail="client=29.10.2 server=29.10.2", degradation_hint=""`（`docker-env.json`） |
| `python tests/acceptance/docker_e2e.py --probe` | exit0；同上 READY JSON（`docker-probe.json`） |
| `docker version` | Client: Docker Engine - Community 29.10.2（API 1.57，Go 1.27.5，windows/amd64，context `desktop-linux`）；Server: Docker Desktop 4.103.0 (249122)，Engine 29.10.2（`docker-version.txt` / `docker-version.json`） |
| `docker info --format` | `ServerVersion=29.10.2`、`OSType=linux`、`OperatingSystem=Docker Desktop`、`Architecture=x86_64`、`NCPU=8`、`MemTotal=8300138496`、`Driver=overlayfs`（`docker-info.txt`） |
| `docker compose version` | `Docker Compose version v5.8.1`（`docker-compose-version.txt`） |
| 初始镜像（`docker images -a --digests --no-trunc`） | 仅既有 `alpine:3.20`（含多个 mirror 标签）与 `hello-world`（mirror 标签）；**无** `rust:1-slim-bookworm`/`debian:bookworm-slim`/`python:3.12-slim` 基础镜像，**无** `httpx-e2e-rust:local`/`httpx-e2e-tools:local`（`docker-images-before.txt`） |
| 初始容器 / 网络 / 卷 | 容器：无（表头仅）；网络：仅 `bridge/host/none`；卷：无（`docker-containers-before.txt`、`docker-networks-before.txt`、`docker-volumes-before.txt`） |
| `origin` | HEAD `d64ae14ab4fcba4422797012d37c149a50881614`，status clean（只读） |
| 方式 | 仅非交互后台 CLI：`docker compose up -d --build`、`down -v --remove-orphans`、`ps -a`、`logs --no-color --timestamps`、`exec -T`；脚本以 `stdin=DEVNULL`+`CREATE_NO_WINDOW` 启动子进程；不 attach、不用 `-it`/TTY、未打开 Docker Desktop GUI、未停止/重启 Docker、未改 PATH |

## 2. 被测 R2 最终 RC 身份与构建上下文

| 项 | 值 |
|---|---|
| Rust 最终 RC server（host `target/release`） | `httpx-server.exe` **10,036,736B**，mtime `2026-12-22T01:05:31.305+08:00`，SHA-256 **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`**（运行前后一致） |
| Rust 最终 RC client（host `target/release`） | `httpx-client.exe` **5,807,104B**，mtime `2026-12-22T02:23:51.343+08:00`，SHA-256 **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（含 C1 修复；运行前后一致） |
| `web/out` | 65 files / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`（运行前后一致） |
| **实际 Docker 构建源** | Docker build context = `new/`（`.dockerignore` 2,538B/`396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b` 生效）；`Dockerfile.rust` 在 `rust:1-slim-bookworm` 内 `COPY Cargo.toml Cargo.lock rust-toolchain.toml ./` + `COPY crates ./crates` → `cargo build --release --locked --bin httpx-server --bin httpx-client`；`Dockerfile.tools` 为 `python:3.12-slim` + `COPY mock_target.py/pki.py/probe_tool.py`。**构建时构建上下文中的 `crates/**` 与 TSE t147 冻结 R2 源码一致**：97 文件 / 2,406,108B / aggregate `1b4b4eaabec2091baa0826b532e11def3887dadf8339b5d4ab42e336c0457fac`（本报告独立重算 = t147 R2 冻结值）；即 R2 源码在容器内重新编译（`Compiling httpx-client v0.1.0`/`Compiling httpx-server v0.1.0`，见 `build-and-up.log`）。 |
| 构建时 git / 工作区 | 执行时 `new/` HEAD `0f6fc103f86bcf272c15afc3ddc4fbf1539e3664`（其它 owner 在 t151 后提交文档/测试；`crates/**` 与 R2 冻结一致——见上行 aggregate）；`origin` clean `d64ae14…`（`r2-identity-and-assets.json`） |
| Docker 资产（未改） | `tests/acceptance/docker_e2e.py` 44,835B/`d0a3739d3393488f…`；`tests/common/docker_env.py` 9,344B/`8eab0e27…`；`tests/fixtures/docker/docker-compose.yml` 4,552B/`e22c50d4…`；`Dockerfile.rust` 983B/`bc7fc753…`；`Dockerfile.tools` 652B/`cbaa4320…`；`probe_tool.py` 5,464B/`30323634…`；`mock_target.py` 33,617B/`f21a1a68…`；`pki.py` 12,354B/`c24b2537…`（`r2-identity-and-assets.json` 存全量 SHA-256）。**本次未修改任何 Docker 资产/脚本**（一次通过、无资产修复）。 |
| 容器内二进制版本 | `httpx-server 0.1.0`、`httpx-client 0.1.0`（`docker run --rm --network none --entrypoint /bin/sh httpx-e2e-rust:local` 实测）；运行于 Debian GNU/Linux 12 (bookworm)，glibc 2.36；tools 镜像内 Python 3.12.16（`image-binaries.txt`、`image-tools-python.txt`）。容器内二进制的 SHA-256（server `6ad3afa6…`、client `7790b20a…`）与 host release `6578fa3a…`/`bfea9af0…` 不同——这是容器内用 `rust:1-slim-bookworm` 工具链**从同一 R2 源码重新编译**的独立产物（非 host 预编译二进制拷贝），版本号同为 0.1.0；行为由 4 场景/18 子检查实测（Dockerfile 未改）。 |

## 3. 真实构建 / 启动过程（一次完成；无失败尝试、无重跑）

- 命令（外层）：`python tests/acceptance/docker_e2e.py --scenario all --run-id final-20261222-r2-docker-tse2 --up-timeout 2400`；脚本生成临时 `HTTPX_E2E_TOKEN` 与 `tests/artifacts/final-20261222-r2-docker-tse2/docker/.env`（0600），以 `docker compose -p httpx-e2e-20261222-042227-cf89 -f D:\proxy\new\tests\fixtures\docker\docker-compose.yml --env-file …\docker\.env up -d --build` 启动。**`--up-timeout 2400` 仅为首次冷构建（拉基础镜像 + 容器内 cargo build）预留时间；所有场景判据/超时未改**（默认 900s；实际构建+up 343s）。
- `compose up -d --build`：**rc=0**（启动 2026-12-21T20:22:28Z → 2026-12-21T20:28:11Z，343s）。构建日志（`build-and-up.log`，取自脱敏 transcript 的 compose 输出，42,493B）：`rust:1-slim-bookworm`/`debian:bookworm-slim`/`python:3.12-slim` 拉取成功；`cargo build --release --locked` 在容器内 `#31 … Finished release profile [optimized] target(s) in 3m 35s`（`Compiling httpx-types/httpx-proto/httpx-tls/httpx-metrics/httpx-tunnel/httpx-proxy/httpx-client/httpx-server v0.1.0`）；`#19–#22 naming to docker.io/library/httpx-e2e-tools:local`、`#35–#37 naming to docker.io/library/httpx-e2e-rust:local`；`Network … edge_net/client_net/target_net/admin_a_net/admin_b_net Created`、`Volume … e2e-data Created`；**构建输出无 ERROR/warning**（仅依赖名 `thiserror`/`serde_path_to_error` 等含 "error" 字样）。
- `up` 之后脚本轮询 `admin-a` 探针 `https://server:9443/api/health` 至 200；随后 `admin-a` 登录 → 创建并启动实例 `docker-e2e`（proxyPort 20001/tunnelPort 20002/target `target:18080`，显式 `tunnelToken`、heartbeat 5s）→ 等待 `connectedClients==2`（client-a/client-b 容器经 `HTTPPROXY_TUNNEL_TOKEN` 环境变量取临时令牌）。
- 实际镜像（`docker image inspect` 摘要 `docker-images-built-summary.json`）：`httpx-e2e-rust:local` Id `sha256:ac9c53c280841361de6d6831459f8b6b2d2b1abd49d85519df72e8aef6736443`（repo digest 同）、153,467,098B、amd64/linux、5 layers、created 2026-12-22T04:28:03+08:00；`httpx-e2e-tools:local` Id `sha256:e6ed4774a45045e2140efce0bf0bc880d1f6cd157ab8f9f72da36e29ca853ded`、177,621,139B、amd64/linux、8 layers、created 04:22:58+08:00。构建期间 Composure 创建 7 容器（`httpx-e2e-20261222-042227-cf89-{server,target,caller,admin-a,admin-b,client-a,client-b}-1`）。

## 4. 场景逐项结果（真实运行；`docker-results.json.tests`）

| TC / 场景 | 状态 | 耗时 | 子检查 | 实测要点（`checks[]` 摘要） |
|---|---|---|---|---|
| **DOCKER-01** `docker::cross`（R-45、R-56、R-66、R-80） | **PASS** | 1,331.03ms | **2/2** | ① caller 经 `https://server:20001/ok` → **200** 体 `0123456789`（真实跨网段：caller→server→隧道→client→target；client 在 client_net+target_net，server 不在 target_net）；② caller 直连 `target:18080` TCP → `connected=False`，`error=gaierror: [Errno -3] Temporary failure in name resolution`（caller 仅接入 edge_net，无 target 路由/DNS——隔离成立） |
| **DOCKER-02** `docker::disconnect`（R-62、R-63、R-64、R-80） | **PASS** | 8,777.95ms | **7/7** | 两客户端在线（`since=2026-12-21T20:28:15.300Z`）→ `compose stop client-a client-b` → `connectedClients=0`、`state=running`、`lastError=null`、`since` 不变（`2026-12-21T20:28:15.300Z`）→ 代理 `GET /ok` **503** `NO_CLIENT_CONNECTED` → `compose start client-a` → `connectedClients=1` → 代理恢复 **200** → 再第二轮 stop/start client-b，`since` 仍不变 |
| **DOCKER-03** `docker::multi`（R-57、R-62、R-64） | **PASS** | 8,045.21ms | **3/3** | 两客户端在线：6 次非幂等 `POST /count` 全部 **200**，`seq=[1,2,3,4,5,6]` 互异；停 client-b → `connectedClients=1` → 3 次 `POST /count` 全部 **200**，`seq=[7,8,9]` 与首轮不重复；重启 client-b → `connectedClients=2` |
| **DOCKER-04** `docker::ban`（R-20、R-30、R-33） | **PASS** | 5,078.87ms | **6/6** | admin-a（`172.30.11.21`）错误口令 ×5 → `[401,401,401,401,429]`；第 5 次 `ban={ip:'172.30.11.21', failedCount:5, permanent:false}`；admin-a 正确口令仍 **429**；admin-b（`172.30.12.21`，另一子网）正确口令 **200**；admin-b `GET /api/bans` → `record_a={ip:'172.30.11.21', failedCount:5, permanent:false, active:true, stage:'ban_1m', bannedUntil:'2026-12-21T20:29:40.438Z'}`，`record_b_present=False`；admin-a 被封期间 caller 数据面 `GET /ok` 仍 **200** |
| 合计 | **4/4 PASS** | — | **18/18 PASS** | `FAIL=0、SKIP=0、BLOCKED(ENV)=0`；`degradedReason=""`；无失败消息 |

证据（每场景对应 `cases`/`checks` 见 `docker-results.json`；服务日志见 §6）：`docker-results.json`（5,894B / SHA-256 `c3ff845f8276bb09fb637bdfa018052d03bbc401b1d6a2a07faa33c4b91433f3`）顶层 `tests[].checks[]` 保存每项 `name/passed/detail`。

## 5. 隔离 / 无宿主端口 / 网络拓扑验证

- **渲染后 compose 配置**（`docker compose -f tests/fixtures/docker/docker-compose.yml config --format json`，只读、临时 token 仅进程环境；`compose-config-rendered.json`）：**7 服务**（`server, target, caller, admin-a, admin-b, client-a, client-b`）；**5 网络全部 `internal: true`**：`edge_net 172.30.1.0/24`、`client_net 172.30.2.0/24`、`target_net 172.30.3.0/24`、`admin_a_net 172.30.11.0/24`、`admin_b_net 172.30.12.0/24`；**所有服务 `ports` 为空（无任何宿主端口发布）**；`privileged` 无；`network_mode` 无（无 host 网络）；无 `docker.sock`/宿主 socket 挂载（唯一卷为命名卷 `e2e-data`，挂 server `/data`）；审计脚本结果：`port/privileged/host-net/docker-sock violations: []`。静态 compose 文件同审计：`internal: true` ×5、`ports:` 0、`privileged` 0、`docker.sock` 0、`network_mode` 0。
- **运行期 compose ps**（`compose-ps.txt`，由编排器 `finally` 收集）：7 个容器全部为 `httpx-e2e-tools:local`（admin-a/admin-b/caller/target，`sleep infinity` 或 `python /opt/tools/mock_target.py`）与 `httpx-e2e-rust:local`（server `httpx-server --data-dir /data --admin-bind 0.0.0.0 --admin-port 9443 --static-dir /opt/httpx/web/out`；client-a/client-b `httpx-client --server…`）；**`PORTS` 列全部为空**（无宿主端口映射）；所有服务 `Up`。
- **拓扑归属**（compose/渲染配置）：server 接入 edge_net(.1.10)/client_net(.2.10)/admin_a_net(.11.10)/admin_b_net(.12.10)，**不接入 target_net**；client-a/client-b 接入 client_net(.2.21/.2.22)+target_net(.3.21/.3.22)；target 仅 target_net(.3.10)；caller 仅 edge_net(.1.20)；admin-a .11.21 / admin-b .12.21。
- **实测隔离证据**：DOCKER-01 `caller cannot reach target directly` → `connected=False`（gaierror，无路由/DNS）；DOCKER-04 封禁按真实来源 IP 区分 `172.30.11.21`（admin-a 被 429/入 bans）与 `172.30.12.21`（admin-b 200 且不在 bans）——证明 admin 网络源地址隔离与按 IP 封禁；DOCKER-01 代理 200 走 server→tunnel→client→target（server 不在 target_net）。
- **宿主侧无端口**：本次运行前后 `docker ps -a` 无任何宿主端口发布（compose ps PORTS 空；编排器未用 `--publish`/`-P`）；所有探针通过 `docker compose exec -T <svc> python /opt/tools/probe_tool.py …` 在容器内发起。

## 6. 证据归档

**运行 artifacts（编排器直接产出）**：`tests/artifacts/final-20261222-r2-docker-tse2/`
- `docker-results.json`（5,894B / `c3ff845f8276bb09fb637bdfa018052d03bbc401b1d6a2a07faa33c4b91433f3`；`kind=docker-results, runId, generatedAt, docker(READY…), degradedReason="", cleanup{clean:true,…}, tests[4]`）
- `docker/transcript.log`（126,004B / `49de9d388842c530312b7d6e0384ac54b88706a1792674f3d3a1259f2dd40577`；编排器全程脱敏：探针原始 stdout/stderr 不入 transcript，仅脱敏命令/rc/`_sanitize` 摘要/编译输出/容器日志）
- `docker/compose-ps.txt`（1,129B / `14da61a0…`）；`docker/logs/server.log`（10,018B / `79966dd4…`）、`client-a.log`（4,457B / `40de9e45…`）、`client-b.log`（7,987B / `a314a150…`）、`target.log`（140B / `82e7864a…`）、`caller.log`/`admin-a.log`/`admin-b.log`（0B，探针 exec 不写容器 stdout）；`.env` 已删（见 §7）

**证据归档（本目录）**：`docs/reviews/evidence/docker-e2e/final-20261222-r2-docker-tse2/`
- 结果/日志副本：`docker-results.json`（=artifacts 同哈希）、`docker-artifacts/{transcript.log, compose-ps.txt, server.log, client-a.log, client-b.log, target.log, caller.log, admin-a.log, admin-b.log}`（与 artifacts 逐字节相同）
- 构建：`build-and-up.log`（42,493B；compose up -d --build 的脱敏输出，含容器内 `Finished release profile in 3m 35s`、镜像 `naming to`、5 网络+卷创建）、`compose-config-rendered.json`（6,859B；渲染后的 compose 配置，仅以一次性假 token 渲染、不落真实 token）、`docker-images-built-inspect.json`、`docker-images-built-summary.json`、`docker-images-built.txt`
- 环境/前后状态：`docker-env.json`、`docker-probe.json`、`docker-plan.json`（`--plan` 输出）、`docker-version.txt`、`docker-version.json`、`docker-compose-version.txt`、`docker-info.txt`、`docker-images-before.txt`、`docker-images-after.txt`、`docker-containers-before.txt`、`docker-containers-after.txt`、`docker-networks-before.txt`、`docker-networks-after.txt`、`docker-volumes-before.txt`、`docker-volumes-after.txt`
- 镜像内版本：`image-binaries.txt`（server/client `--version`、in-image sha256、Debian 12/glibc 2.36）、`image-tools-python.txt`（Python 3.12.16）
- 身份/审计：`r2-identity-and-assets.json`（R2 release/web-out/origin/git 与 Docker 资产哈希）、`run-exit.txt`（`EXIT=0 ELAPSED_SECONDS=383.4 RUN_ID=… STARTED=… FINISHED=…`）、`docker-e2e-console.log`（编排器 stdout 4 行 PASS 摘要）、`selftest.log`（`python tests/acceptance/selftest.py` exit0；`SELFTEST_SUMMARY: run=26 failures=0 errors=0 skipped=0`；`SELFTEST: OK`；含 F-01 脱敏回归 `TRANSCRIPT_LEAK_*=False`）
- `provenance.txt`、`docker-e2e-report-snapshot.md`（本报告逐字节快照）、`evidence-sha256.txt`（本目录全量清单）

**脱敏/秘密扫描（evidence 与 artifacts）**：对 `docker-results.json`、`transcript.log`、7 个容器日志扫描：默认口令 `Liang12123` 0 命中；临时令牌模式 `t_<24hex>_<12hex>` 0 命中；`docker-results.json` 无口令/无 token-like；`selftest.py` 的 transcript redaction 回归通过（CSRF/Cookie/password/token 均未泄漏）。`compose-config-rendered.json` 用一次性假 token（非运行令牌）渲染。

## 7. 清理与残留（`finally` 自动 + 独立复查）

- **编排器清理结果**（`docker-results.json.cleanup`）：`kept=false`、`envFileRemoved=true`、`leftoverContainers=[]`、`leftoverNetworks=[]`、**`clean=true`**、`note="auto-cleaned (containers+networks+.env)"`；`finally` 执行 `docker compose -p httpx-e2e-20261222-042227-cf89 … down -v --remove-orphans`（`down -v` 删除本工程 e2e-data 卷），按项目 label 复查容器/网络（0 残留），删除临时 `.env`。
- **独立复查（TSE，运行后）**：`docker ps -a` → 仅表头（0 容器）；`docker network ls` → 仅 `bridge, host, none`；`docker volume ls` → 空；按项目 label 过滤容器 0 / 网络 0；`tests/artifacts/final-20261222-r2-docker-tse2/docker/.env` 不存在（`envFileRemoved=true`）；无本次自有进程（`python docker_e2e` 结束；`httpx-server/httpx-client/java/cargo/rustc` 无残留）。
- **保留项**：构建产物镜像 `httpx-e2e-rust:local`（`sha256:ac9c53c2…`，153,467,098B）与 `httpx-e2e-tools:local`（`sha256:e6ed4774…`，177,621,139B）保留于本机 Docker 镜像库（`compose down` 不删除镜像；作为本次构建证据与后续可选复跑加速缓存；不属于项目容器/网络/卷残留）。`docker-images-after.txt` 记录运行后镜像清单（原 alpine/hello-world 镜像未动）。未执行 `docker system prune` 等影响其他工程的操作。
- **未改**：生产 `crates/web/scripts/根 Cargo/契约/requirements/wbs/旧证据/origin/release` 均未改；`origin` 仍 clean `d64ae14…`；host release 两二进制与 web-out 哈希运行前后一致（§2）。仅写 `tests/artifacts/final-20261222-r2-docker-tse2/**`、`docs/reviews/evidence/docker-e2e/final-20261222-r2-docker-tse2/**`、`docs/reports/docker-e2e-report.md`、`docs/reviews/review-log.md`（追加 1 行）、`tests/acceptance/README.md`、`docs/test-plan.md`（状态同步）；`tests/acceptance/docker_e2e.py`、`tests/fixtures/docker/**` 未改（无需资产修复）。

## 8. 缺陷 / 修复 / 阻断

- **产品缺陷：无**（4/4 场景、18/18 子检查真实 PASS，覆盖真实跨网段代理、断连等待/恢复、多客户端/非幂等、按来源 IP 封禁隔离）。
- **资产/编排缺陷：无**（未修改 `docker_e2e.py`、`docker-compose.yml`、Dockerfile、`.dockerignore`、`probe_tool.py`、`mock_target.py`；一次运行成功，无失败尝试/无重跑；无需 inScope 修复）。
- **环境阻断：无**（`docker_env.py --json` READY、probe exit0；基础镜像拉取/容器内 crates 编译/apt 均在本次真实成功）。
- **透明说明**：① `--up-timeout 2400` 仅放宽首次冷构建等待（默认 900s；实际 343s），未改任何场景判据或超时；② 容器内镜像二进制哈希与 host release 哈希不同（容器内从同一 R2 源码重新编译，工具链/环境不同），已如实记录（§2）——被测行为经 18 项检查验证，版本同为 `0.1.0`；③ 本轮只做 1 次正式 `--scenario all`（无重跑）；④ 运行结束后保留构建镜像（§7）。

## 9. 限制与边界

- Docker 隔离网段 E2E 为**可选增强/补充证据**（`docs/test-plan.md` §4.10）：不替代 Windows 本机主验收套件（QA-AUTH/QA-PROXY/Java 差分/Rust 门禁），不改变三签流程；本报告**不宣称项目最终验收**，也不代签 SE/PM。
- 单机单次运行（Docker Desktop 4.103.0 / Engine 29.10.2，Linux 容器）；非多机/多引擎/多架构（镜像 amd64/linux）；未做 Docker 层面的故障注入/性能压测；镜像构建依赖网络拉取基础镜像与 crates.io（本次成功）。
- 本次与 SE 只读复核可并行（未与其交互/未共享写文件）；执行前 R2 QA 两套全量复测（t148/t149）与 t151 Java 差分已完成；未见其它 heavy 测试并行。
- 本报告为 TSE 执行/验证记录；SE 评审与 PM 最终门禁/最终验收按流程另办。

## 10. 结论

**OPEN-19 Docker 隔离网段 E2E 首次真实执行：在 R2 最终 RC 上真实 PASS（Docker 范围）。** 真实 `docker compose up -d --build` 构建 `httpx-e2e-rust:local`（`sha256:ac9c53c2…`，153,467,098B）与 `httpx-e2e-tools:local`（`sha256:e6ed4774…`，177,621,139B），真实启动 7 服务/5 个 internal 网络/无宿主端口拓扑，全部 4 个既有场景（DOCKER-01 cross / DOCKER-02 disconnect / DOCKER-03 multi / DOCKER-04 ban）真实通过（18/18 子检查，exit 0，383.4s），清理完成（`clean=true`、无遗留容器/网络/卷/临时 `.env`、无自有进程）。未改生产/资产/脚本/契约/旧证据/origin/release；无缺陷/阻断。本结论仅覆盖 Docker 可选增强范围；项目最终验收由 PM 按三签流程汇总，另行完成。

*Docker 隔离网段 E2E 首次真实执行报告 · OPEN-19 · run-id `final-20261222-r2-docker-tse2` · R2 最终 RC（server `6578fa3a…` / client `bfea9af0…` / web-out `d6ca7513…`）· 2026-12-22 · TSE t153 · 4/4 PASS · 不宣称最终验收。*