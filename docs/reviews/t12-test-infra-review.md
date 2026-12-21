# Review Record — t17 · t12 测试基础设施与 Docker 隔离网段资产（SE 架构/质量评审）· round 1

| 项 | 内容 |
|---|---|
| 被评审任务 | `t12` WP-TSE-TESTKIT 测试基础设施、共享夹具与验收矩阵编排（owner：TSE，status=completed） |
| 评审任务 | `t17`（SE 架构/质量评审，round 1；reviewer：SE，attempt `d4c34984-3f16-4c9b-a50e-433b9d45bef4`） |
| 评审日期 | 2026-12-20 |
| 适用门禁 | [`quality-gate.md`](../quality-gate.md) v1.0（Code Quality Bar TQ-01…TQ-04/DQ + 三签：owner 自检 → SE review → TSE 验证 → PM 最终签署）；Docker 实跑与 QA 复用前置门禁 |
| 被评快照 | `new/tests/common/**`、`new/tests/fixtures/**`（含 `tests/fixtures/docker/**`）、`new/tests/acceptance/**`、`new/docs/test-plan.md` v1.2；`tests/artifacts/**` 为运行证据（gitignored，不属交付源码）。未修改任何测试资产/生产代码/脚本文档（本评审只新增本记录与 `review-log.md` 行） |
| `origin` 状态 | 评审前后 `git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`；`origin_guard.py` → `ORIGIN_GUARD: CLEAN`（manifest 64 文件） |

## 1. 结论摘要

- **SE 评审结论：`needs_revision`（退回修复；暂不具备进入 Docker 实跑的条件，NO-GO for first real Docker run）。**
- 测试基础设施**主体质量良好**：目录/所有权符合 WBS（仅 `tests/common`、`tests/fixtures`、`tests/acceptance`、`docs/test-plan.md` 变更，无生产代码/`origin` 改动）；离线自检 22/22 通过、验收矩阵 160 行/AC 端点 144/144 完整、`origin_guard` CLEAN、无 TODO/FIXME/调试残留/`shell=True`/危险 Docker 选项；compose 拓扑（7 服务、5 个 `internal: true` 网络、无宿主端口发布、无 privileged/socket 挂载、令牌仅经临时 env 注入）经 `docker compose config -q` 与渲染配置核对**符合安全边界设计**。
- **阻断/需修复项（Docker 首次实跑前必须关闭）**：
  1. **F-01（high）** `tests/acceptance/docker_e2e.py` 的 transcript 脱敏缺口：登录成功探针的原始响应（含 `Set-Cookie` 会话 Cookie 与 `csrfToken`）在 `exec_probe()` 记录日志时尚未加入 `_secrets`，导致明文写入 `docker/transcript.log`；同时 compose 命令行里的默认管理员口令（测试输入）未脱敏；临时 `.env` 令牌文件在 teardown 后仍留在 artifacts。已用隔离复现脚本实证（`SESSION_COOKIE_LEAKED=True`、`CSRF_LEAKED=True`、`TOKEN_MASKED=True`）。与 README「transcript.log（已脱敏 token/cookie/csrf）」承诺不符，必须先修并补回归测试。
  2. **F-02（medium）** 缺少 `new/.dockerignore`：构建上下文为整个 `new/`（含 `target/`、`tests/artifacts/` 证据、`data/`、`web/node_modules` 等），首次 `compose up --build` 会向 Docker daemon 传输/索引大量无关文件并把运行期/测试证据数据纳入构建上下文（即使 Dockerfile 只 `COPY` 指定路径）。需在首次实跑前加 `.dockerignore` 并记录上下文体积。
- **需同步修正（不单独阻断但本批一并修）**：
  3. **F-03（low）** Docker 状态文档漂移：`tests/fixtures/README.md:72` 仍写「当前验收机 Docker daemon 不可用」；`docs/test-plan.md:1296` 汇总行仍写 OPEN-19「当前 `DAEMON_UNREACHABLE`」，与 §4.10/OPEN-19 行/t12 收尾复测 `READY` 矛盾。统一为「READY（29.10.2 / Compose v5.8.1）；未构建镜像/未实跑；场景待实跑不得记 PASS」。
  4. **F-04（low）** `docker_e2e.py` 的 `--run-id` 未校验即用于 Compose 项目名（`lower().replace("_","-")`）与 `artifacts_root / run_id` 路径；非法字符/超长/`..` 可致 Compose 失败或写出 artifacts 根目录。建议按 `[A-Za-z0-9][A-Za-z0-9._-]{0,40}` 校验并 `resolve()` 后确认位于 artifacts 根下。
  5. **F-05（low）** `tests/common/harness.py:859`、`tests/fixtures/mock_target.py:721` 的清理路径 `except Exception: pass` 无 why 注释（`probe_tool.py:98` 已有注释）；按 quality-gate「不吞错/解释原因」补一句 best-effort teardown 注释（不阻断）。
- **修复后路径**：TSE 修复 F-01…F-05 → 更新自检/回归证据 → 提交 **t12 round 2** 由 SE 复审（新建 `t12-test-infra-review-r2.md` 或等价新轮记录，不覆盖本记录）→ TSE 验证 → PM 最终签署；之后才可执行首次真实 Docker 构建/实跑（OPEN-19 实跑任务）。**本记录结论仅针对 t12 测试基础设施/Docker 资产，不代表任何产品需求通过；Docker 场景仍为补充证据，不替代 Windows 本机验收。**

## 2. 评审方法、范围与实测证据

- 评审方式：静态阅读（`tests/fixtures/docker/*` 全文、`docker_env.py`、`docker_e2e.py` 全文、`config.py`、`tests/common/README.md`、`tests/fixtures/README.md`、`tests/acceptance/README.md`、`test-plan.md` §4.10/OPEN 表、关键代码片段抽查）+ 模式扫描（危险 Docker 键、TODO/FIXME、`shell=True`/`eval`、SSL 校验关闭点、密码字面量、静默 except、调试残留、类型标注/模块文档统计）+ 离线自检/校验命令 + 隔离复现脚本（临时目录，不写入测试资产）。
- 实测命令与结果（均在 `D:\proxy\new`、Windows PowerShell 5.1；selftest 使用 `HTTPX_ARTIFACTS_DIR` 指向系统临时目录，评审后已删除）：

| 检查 | 结果 |
|---|---|
| `python tests\acceptance\selftest.py` | `SELFTEST_SUMMARY: run=22 failures=0 errors=0 skipped=0`；`SELFTEST: OK`；exit 0（MockTarget/Relay/PKI/probe/secret_scan/metrics_oracle/matrix/summarize/orchestrator dry-run/origin_guard/quality_scan 等 22 项；因 Docker READY，selftest 自动跳过 degraded 断言并注明） |
| `python tests\acceptance\check_matrix.py` | `requirements=160 first_release=144 ... matrix_rows=160 ... ac_endpoints_ok=144/144 ac_total=484 owners={'TSE':29,'qa-auth':70,'qa-proxy':61} tcs_defined=137 ... COVERAGE: OK`；exit 0；输出明确「coverage OK ≠ pass verdict」 |
| `python tests\acceptance\origin_guard.py` | `head=d64ae14ab4fcba4422797012d37c149a50881614 manifest_files=64`；`ORIGIN_GUARD: CLEAN`；exit 0 |
| `python tests\acceptance\quality_scan.py` | `no test targets found yet (tests/e2e and tests/perf not populated); nothing to scan`；`QUALITY_SCAN: OK scanned_files=0 findings=0`（注意：quality_scan 只扫描 QA 用例目录，不覆盖 `tests/common`/`fixtures`/`acceptance` 基础设施本身；本评审以人工审阅 + selftest 覆盖） |
| `python tests\common\docker_env.py --json` | `available=true, level=READY`，`docker_version=29.10.2`，`compose_version=Docker Compose version v5.8.1`，`client=29.10.2 server=29.10.2`；exit 0（评审时 Docker 已就绪；t12 未构建/未启动容器） |
| `python tests\acceptance\docker_e2e.py --plan --run-id se-t17-plan` | exit 0；输出拓扑（5 网络、server 不接入 target_net、场景 cross/disconnect/multi/ban 步骤）；无落盘副作用（仅 stdout） |
| `docker compose -p httpx-e2e-se-t17 -f tests\fixtures\docker\docker-compose.yml --env-file <tmp>\.env config -q` + `config --services` + 渲染配置扫描 | exit 0；服务 7 个（server, client-b, target, admin-a, admin-b, caller, client-a）；渲染配置中 `internal: true` ×5；`published:`/`host_ip:`/`privileged`/`docker.sock`/`mode: host` 均无命中；未执行 `build`/`up`（仅静态校验） |
| 模式扫描（t12 Python/MJS） | 无 `shell=True`/`os.system`/`eval`/`exec`/`pickle`/`yaml.load`；无 `TODO/FIXME/XXX/HACK` 业务标记（仅 `quality_scan.py` 自己的检测正则）；`CERT_NONE`/`check_hostname=False` 仅出现在 `http_raw.py` 的显式 `verify=False` 测试 helper（docstring 说明用于自签场景）与 `probe_tool.py`（docstring 说明容器内自签）；`Liang12123` 仅 `config.py`（测试输入常量，注明 R-14/R-115）与 `selftest.py` 的扫描夹具；静默 `except Exception: pass` 仅 3 处清理路径（见 F-05） |
| 脱敏缺口隔离复现（临时脚本，仅调用 `docker_e2e.DockerE2E._log`/`_redact`，不启动 Docker） | `SESSION_COOKIE_LEAKED= True`、`CSRF_LEAKED= True`、`TOKEN_MASKED= True`：登录探针结果中的 `httpx_admin_session` 值与 `csrfToken` 在 transcript 中明文存在（详见 F-01） |

- 代码规模与可读性抽查：`tests/common` 14 个模块（`harness.py` 906 行、`http_raw.py` 663 行、`probes.py` 346 行、`pki.py` 325 行、`runner.py` 257 行、`metrics_oracle.py` 210 行、`docker_env.py` 207 行、`config.py` 181 行、`secret_scan.py` 128 行等），`tests/fixtures`（`mock_target.py` 797 行、`tcp_relay.py` 294 行、`hpx3_fixture.mjs`、`docker/probe_tool.py` 141 行），`tests/acceptance`（`selftest.py` 512 行、`run_profile.py` 352 行、`summarize.py` 334 行、`check_matrix.py` 288 行、`docker_e2e.py` 549 行、`origin_guard.py` 150 行、`quality_scan.py` 128 行）。所有模块有模块 docstring、`from __future__ import annotations`、类型标注（抽查 34 个模块均有；公共函数多数有返回类型）；关键设计（Windows loopback 2s、双栈来源 IP、pendingRestart 预期、Docker 降级语义、清理注意事项）有 why 注释；未发现调试残留/注释掉的代码。

## 3. 逐项评审结论

### 3.1 目录、所有权与 SE 契约

| 检查项 | 结论 | 说明/证据 |
|---|---|---|
| 变更范围与所有权（WBS WP-QA-AUTH/WP-QA-PROXY/WP-TSE-ACCEPT、architecture §4.2） | **通过** | 交付在 `tests/common`、`tests/fixtures`、`tests/acceptance`、`docs/test-plan.md`；`tests/artifacts/**` 为 gitignored 运行产物（含 t12 证据/dry-run）；无生产代码（`crates/`、`web/`）、脚本、[`docs/reviews/`] 编辑；未改 `origin/`。QA 用例目录 `tests/e2e/*`、`tests/perf/*` 未被 t12 占用 |
| 公共 harness 与 architecture/api-contract/config/protocol 对齐 | **通过（抽查）** | `probes.py` 帧类型/魔数/上限与 `protocol.md` v3 一致（`HPX3`、version 3、0x20–0x22、0x01–0x09、header 10B、MAX_CHUNK 65536、INITIAL_WINDOW 1048576）；`config.py` 路径/环境变量与 architecture §3.1/§13.3 对齐；`http_raw.AdminApi` 自动 Cookie+CSRF 与 `api-contract.md` §1.2 对齐；`docker_env.probe_docker` 分级/退出码与 README 对齐；`hpx3_fixture.mjs` 依赖 Node 24 内置 zstd（实测 Node v24.13.0）；`pki.py` 可选 `cryptography` 已优雅降级（容器工具镜像未装 cryptography，仅当 mock target 请求 TLS 自签时不可用，见 §4 待验证项） |
| 三签/质量门禁对齐 | **通过** | `acceptance/README.md`、`summarize.py` 明确只 PASS 算通过、SKIP/PARTIAL/NOT RUN 为缺口；`signoff.status="NOT_SIGNED"`、签位 pending，自动化不代签；`run_profile --profile acceptance` 骨架不自动签；`quality_scan.py` 为启发式并注明人工评审必需；`test-plan.md` §6 已纳入三签门禁（OPEN-20 已同步） |
| 测试目录/文档所有权 | **通过（附文档修正 F-03）** | `tests/common/README.md`、`tests/fixtures/README.md`、`tests/acceptance/README.md`、`docker/README.md` 均声明所有权与复用约定；`tests/fixtures/README.md` 与 test-plan 汇总行 Docker 状态漂移见 F-03 |

### 3.2 `tests/common`（公共 harness）

| 维度 | 结论 | 依据 |
|---|---|---|
| 结构与职责 | **通过** | 14 模块职责单一：`config`（路径/环境）、`harness`（进程/端口/轮询/原子写/权限故障/清理）、`http_raw`（HTTP+TLS/原始报文/AdminApi）、`pki`（测试 PKI）、`probes`（HPX3 原始探针/zstd 夹具）、`metrics_oracle`（AC111 台账/SQLite）、`secret_scan`（UTF-8/UTF-16LE/URL 编码扫描）、`runner`/`run_suite`（tag/结果 JSON）、`docker_env`（Docker 分级探测）；README 有 QA 复制模板、环境变量表、7 类常用写法、环境注意点 |
| 正确性/自检 | **通过** | selftest 22/22 通过：MockTarget、中继 pause/resume/stats、PKI bundle/trust、HPX3 probe 编码、secret_scan、metrics_oracle、runner tag 选择、matrix、summarize 合成结果、origin_guard、quality_scan、docker probe/degradation、orchestrator dry-run、HarnessCase 生命周期等 |
| 清理/异常/边界 | **基本通过（F-05 low）** | `HarnessCase.tearDown` 逆序强杀进程树/停止 fixture；Windows `taskkill /F /T` + POSIX SIGKILL；`tcp_refused` 默认 4s 兼容 Windows loopback；`quiesce` 轮询稳定周期；`seed/stop/release` 清理；`except Exception: pass` 仅在 teardown/close 清理，两处无 why 注释见 F-05；`http_raw` TLS 校验开关显式（默认测试 helper `verify=False` 面向自签，`verify=True`+`cafile` 可严格校验，文档已说明） |
| 可读性/类型/注释 | **通过** | 模块 docstring + 类型标注 + 关键 why 注释（Windows loopback 2s、双栈来源 IP、pendingRestart、Docker 降级）；无 TODO/调试残留；长文件（harness 906 行）按区段组织、命名清晰，未见不可读堆砌 |
| 秘密/安全 | **通过** | `DEFAULT_ADMIN_PASSWORD` 仅测试输入常量并注明 R-14/R-115；secret_scan 支持编码变形；没有真实长期令牌/私钥/生产口令写入测试资产（测试 PKI 为运行时生成） |

### 3.3 `tests/fixtures`（共享夹具）

| 维度 | 结论 | 依据 |
|---|---|---|
| Mock Target | **通过** | 路由表与 `tests/fixtures/README.md` 一致（`/ok`、`/a`、`/b`、`/echo` 原始 rawTarget 保真、`/hash`、`/bytes`、`/gzip|br|deflate` 不透明字节、`/cookies`、`/hop`、`/status/<code>`、空体/204/304、`/sse*` 逐事件 flush 60ms 默认、无限流/abort、`/slow`、`/hang` gate、`/count` 非幂等、`/close-before-headers`、`/malformed`、`/delay-body`、`/slow-upload`）；独立 control_port 不经过代理；selftest 覆盖 echo/chunked、hang release/abrupt close、SSE/control API、TLS/版本 |
| TCP 中继 | **通过** | `TcpRelay` pause/resume/freeze_s2c/freeze_c2s/rst_to_server/close_all/stats；selftest `RelayTest` 通过；docstring 明确用于半开/客户端归属定位 |
| HPX3 夹具 | **通过** | Node 24 `zlib.zstdCompressSync` 生成认证后 zstd 帧（含 lengthOverride 负例）；与 `probes.encode_post_auth_frames` 对接；Node 版本要求已文档化 |
| Docker 夹具文档/状态 | **需修正（F-03 low）** | `tests/fixtures/README.md:72` 仍称 Docker daemon 不可用，过期；其余路由/控制 API/变更约定清晰。另 README 第 3 行「只使用标准库（cryptography 仅用于 pki.py）」措辞略矛盾但已说明 `cryptography` 仅 pki 使用，可一并改写 |
| 可读性/注释/安全 | **通过** | 模块 docstring/路由表/控制 API/线程模型说明完整；`except Exception: pass` 仅 stop/close 清理（F-05）；mock_target 不含真实秘密；测试路由上限/超时/线程安全设计（ThreadingMixIn、stop_event、gate）合理 |

### 3.4 `tests/acceptance`（验收编排/矩阵/汇总）

| 维度 | 结论 | 依据 |
|---|---|---|
| 矩阵校验 | **通过** | `check_matrix.py`：160 行/首版 144/边界 16、AC 端点 144/144、AC 总数 484、TSE29/qa-auth70/qa-proxy61、137 TC 定义/136 引用（1 个未引用以实际输出为准），输出 `COVERAGE: OK` 并声明不等同通过 |
| 汇总口径 | **通过** | `summarize.py`：仅 PASS 算通过；FAIL→FAIL、SKIP/PARTIAL→PARTIAL/NOT RUN；`firstReleaseGaps`；`signoff` 固定 `NOT_SIGNED`/pending；report 中明确三签在 `reviews/final-signoff.md`；不代签 |
| run_profile | **通过（抽查）** | profiles smoke/p0/full/acceptance/docker；`docker` profile 不可用 `DEGRADED_SKIP` exit 3；`--with-docker` 降级记 SKIP 不影响本机；`--with-quality` 对齐 quality-gate §7 命令（标注 provisional）；`--dry-run` 不执行不标 PASS；selftest 覆盖 dry-run 编排 |
| origin_guard | **通过** | git status/HEAD/diff + 64 文件 SHA-256 manifest；实测 `ORIGIN_GUARD: CLEAN`；`--update-manifest` 属授权重新基线操作（文档注明） |
| quality_scan | **通过（范围注记）** | 仅扫描 tests/e2e、tests/perf（当前 0 findings，因 QA 目录尚未落用例）；不覆盖 common/fixtures/acceptance 自身；本评审以人工+selftest 覆盖；建议后续可把 `tests/common` 等纳入自检但非阻断 |
| Docker 探测/降级 | **通过** | `docker_env.py` 分级 READY/CLI_MISSING/DAEMON_UNREACHABLE/PERMISSION_DENIED/COMPOSE_MISSING/DAEMON_ERROR，超时/FileNotFound/OSError 处理，exit 0/3、`--allow-degrade` 仍不改结果；`docker_e2e.py` 不可用时 `_degraded_records` 全 SKIP、exit 3、绝不 PASS；场景异常/异常结果置 FAIL，不伪 PASS；`docker-results.json` 标明 degradedReason |
| Docker 编排器 `docker_e2e.py` | **需修复（F-01 high、F-04 low）** | 生命周期 `up --build`→健康轮询→API/探针→场景→`finally` 收集证据+`down -v --remove-orphans`（`--keep` 例外）设计合理；4 场景断言来自契约（跨网段 200/直连失败、断连 0→running→503→恢复→`since` 不变、多客户端 `/count` 唯一、admin-a 5 次 401/429+admin-b 200+bans 只含 admin-a IP+数据面仍 200）；异常捕获置 FAIL；但 transcript 脱敏时序缺陷 F-01、run-id 校验 F-04 必须在首次实跑前修 |
| selftest | **通过** | 离线 22 项覆盖基础设施全链路；明确不启动产品二进制、不标需求通过；Docker READY 时跳过降级断言并注明（合理） |

### 3.5 `docs/test-plan.md` v1.2（§4.10 Docker 隔离网段 + 三签/质量同步）

| 检查项 | 结论 | 说明 |
|---|---|---|
| §4.10 定位/拓扑/场景/生命周期/降级/复用入口 | **通过** | Docker 定位为可选增强/补充证据，不替代 Windows 本机 137 TC 主验收；拓扑表与 compose 静态一致（5 internal 网络/静态 IP/7 服务/无宿主端口）；DOCKER-01…04 断言与编排器一致；不可用降级 SKIP、不记 PASS；OPEN-19 明确 t12 未构建/未实跑、不得记 PASS；QA 复用入口与目录所有权清晰 |
| OPEN-19（Docker 实跑环境） | **通过（状态需同步 F-03）** | OPEN-19 行与 §4.10 已更新为收尾复测 READY（29.10.2 / Compose v5.8.1）/静态校验通过/待实跑；但 §10 汇总行仍写 DAEMON_UNREACHABLE（F-03） |
| OPEN-20（quality-gate 同步） | **通过** | 已同步三签、质量命令、报告三签栏位、TQ-01…04；注明随 SE 版本对齐 |
| 可读性/一致性 | **基本通过（F-03 low）** | 结构清晰、表格完整、与 architecture/protocol/api/config 同步良好；仅 Docker 状态残留矛盾需修 |

### 3.6 Docker 隔离网段资产（compose / Dockerfile / probe / 文档）

| 检查项 | 结论 | 依据/说明 |
|---|---|---|
| 拓扑正确性 | **通过** | compose 7 服务：`server`(edge/client/admin_a/admin_b) ✓；`target`(target_net only) ✓；`caller`(edge_net only) ✓；`admin-a`(admin_a_net)、`admin-b`(admin_b_net) ✓；`client-a/b`(client_net + target_net) ✓；server 不接入 target_net（只能经隧道到目标）；admin-a/b 不同 /24 真实来源 IP（172.30.11.21/12.21）；固定 IP 与子网无冲突（首次实跑前仍需核对宿主/现有 Docker 网络无 172.30.x 占用） |
| 网络隔离/无宿主暴露 | **通过** | 5 个网络全部 `driver: bridge` + `internal: true`；compose 无 `ports:`/`expose:`/`network_mode: host`/`privileged`/`cap_add`/`devices`/`pid`/`ipc`/docker.sock 挂载；仅命名卷 `e2e-data:/data`；渲染配置扫描 `published:`/`host_ip:`/`privileged`/`docker.sock` 无命中；探针全部经 `docker compose exec -T` 容器内发起 |
| 凭据/秘密边界 | **通过（编排器脱敏见 F-01）** | compose 无硬编码令牌/口令；`HTTPX_E2E_TOKEN` 必须经 `--env-file`/环境提供（`${HTTPX_E2E_TOKEN:?…}` 缺失即失败），`docker_e2e` 用 `secrets.token_hex` 生成 39 字符 `[A-Za-z0-9_-]` 临时令牌并同时作为实例 `tunnelToken`；client 经 `HTTPPROXY_TUNNEL_TOKEN` 环境变量注入；无镜像内嵌秘密；`probe_tool.py --insecure` 仅测试工具且 docstring 说明；**唯一问题**是编排器把登录响应/默认测试口令写入未充分脱敏的 transcript 及 `.env` 残留（F-01） |
| Dockerfile.rust | **基本通过（首次实跑核对项）** | 多阶段：`rust:1-slim-bookworm` 构建 `--release --locked --bin httpx-server --bin httpx-client`（上下文 `new/`）→ `debian:bookworm-slim` + `ca-certificates` 运行；运行时镜像不包含 `web/out` 静态前端，Docker 场景不覆盖 UI（README 已注明 staticDir 可不存在；补充证据范围需在实跑报告注明）；浮动 tag `rust:1-slim-bookworm` 未固定 digest，需在首次实跑核对镜像内 rustc/cargo ≥1.100（workspace `rust-version=1.100` 与 Cargo manifest lints 依赖）并记录实际版本/必要时固定 tag；构建依赖网络（Docker Hub/crates.io/apt）且受 `.dockerignore` 缺失影响（F-02） |
| Dockerfile.tools | **基本通过（限制注记）** | `python:3.12-slim` + `mock_target.py`/`pki.py`/`probe_tool.py` 纯标准库；`pki.py` 的 `cryptography` 在工具镜像中不存在（优雅降级），因此 Docker 内 `mock_target --tls-self-signed` 不可用；当前 compose target 不启用 TLS，不影响 DOCKER-01…04；后续若要在 Docker 内测 TLS 目标需安装 cryptography 或改用挂载证书（列入待验证/后续） |
| probe_tool.py | **通过** | 纯 stdlib、HTTP/HTTPS/TCP 两类探针、超时、网络错误转 JSON 数据不抛 traceback、HTTPS 跳过校验已注释用途；输出含 headers/setCookie/text（测试需要），与编排器脱敏缺陷关联见 F-01；无持久化/外联/host 端口 |
| 编排器生命周期/清理 | **通过（F-01/F-04 相关项需修）** | `up` 生成临时 `.env`、`compose -p httpx-e2e-<runid> up -d --build`、健康轮询 120s；`finally` 收集 `compose ps`/各服务 `logs --timestamps`（写入前调用 `_redact`）并 `down -v --remove-orphans`；`--keep` 跳过 down 并打印工程名；`compose()` 超时/非零码处理；场景异常→FAIL，整体编排异常→未完成场景全 FAIL；Docker 不可用→SKIP（exit 3），`--allow-degrade` 仍 SKIP；`results-json` 可指定但仍受 run-id 问题影响（F-04）；`.env` 令牌与镜像本地 tag 残留说明见 F-01/§4 |
| 文档/易用性 | **基本通过（F-03 修正）** | `tests/fixtures/docker/README.md` 拓扑/命令/场景/降级/安全/清理/前置检查完整；`tests/fixtures/README.md` 与 test-plan 汇总行状态漂移见 F-03；README line 86「transcript 已脱敏」当前与实现不符，随 F-01 修复后才成立 |

## 4. 结构化 Findings（需修复/回应）

| id | severity | file:line | problem | requiredFix | 状态 |
|---|---|---|---|---|---|
| F-01 | **high** | `tests/acceptance/docker_e2e.py:171-180`（`exec_probe` 日志）、`183-198`（`login` 在日志之后才 `_secrets.add`）、`135/218`（`.env`）、`148-150`；`tests/fixtures/docker/README.md:33,86` | **transcript 脱敏存在时序缺口 + 测试凭据残留**：`exec_probe()` 在 `_log("probe …", json.dumps(result)[:800])` 时，登录成功响应包含 `Set-Cookie: httpx_admin_session=…`、响应头与 `json.csrfToken`；这些值在 `exec_probe` 返回之后才由 `login()` 加入 `_secrets`，因此该行 transcript 已把会话 Cookie 与 CSRF token 明文落盘（评审隔离复现：`SESSION_COOKIE_LEAKED=True`、`CSRF_LEAKED=True`、仅 token 被掩码）。另外 `compose()` 记录完整命令行，登录探针的 `--json {"username":"admin","password":"Liang12123"}` 中默认测试口令未加入 `_secrets` → transcript 明文含该口令；临时 `.env` 含本次 `HTTPX_E2E_TOKEN`，`down` 后仍留在 `artifacts/<run>/docker/.env`（`--keep` 时工程仍在运行）。与 README 宣称的「transcript.log（已脱敏 token/cookie/csrf）」及 quality-gate DQ-04/TQ 秘密边界不符；首次真实 Docker 运行会产生不当留存的会话凭据证据，且后续 QA 复用编排器会继承该缺陷。 | ① 日志前脱敏：不要记录登录探针的原始响应；对探针结果做结构化清洗（丢弃/掩码 `setCookie`、`set-cookie`、`headers` 中 Set-Cookie、`json.csrfToken`、`json.user` 之外敏感字段），或先提取 cookie/csrf 加入 `_secrets` 再写日志；`_redact` 增加模式掩码（`httpx_admin_session=[^;\\s]+`、`"csrfToken"\\s*:\\s*"[^"]+"`、`password` 字段值）。② 把测试用默认口令/错误口令加入脱敏集合，或日志中隐藏 `--json` 登录请求体。③ `.env`：`down` 成功后删除（`--keep` 时保留但显式提示并尽量限制权限）；退出结果注明。④ 新增自检/单测：构造含 Cookie/CSRF/password 的登录探针结果，断言 `transcript.log` 中不出现会话 ID、csrfToken、`Liang12123`，且 `_secrets` 里的 token 仍被掩码；并在 selftest 中跑该回归。修复后更新 README 声明与证据示例。 | open |
| F-02 | **medium** | `new/.dockerignore`（缺失）；`tests/fixtures/docker/Dockerfile.rust:6-10`、`Dockerfile.tools:9-11`；`docker-compose.yml:28-30,36-37` | **缺少 `.dockerignore`，Docker 构建上下文为整个 `new/`**：根目录无 `.dockerignore`；`target/`（可能数百 MB–数 GB 构建产物）、`tests/artifacts/`（含 transcript/日志/测试证据）、`data/`（运行期数据/封禁/指标库）、`web/node_modules`、`web/.next`、`__pycache__`、`*.log`/`*.db` 等全部进入构建上下文，即使 Dockerfile 只 `COPY` 指定路径，也会使首次 `--build` 的上下文传输/索引变慢甚至失败，并把无关运行期/证据数据暴露给 Docker daemon 构建上下文。 | 在 `new/.dockerignore`（或 Dockerfile 同名 `.dockerignore`，但 compose 两个 Dockerfile 共用 `new/` 上下文，建议根级）添加明确排除项，至少：`target/`、`.git/`、`.agent-teams/`、`data/`、`web/node_modules/`、`web/.next/`、`web/out/`、`tests/artifacts/`、`**/__pycache__/`、`*.py[cod]`、`*.log`、`*.db*`、`.env`、`.pytest_cache/`、`playwright-report/`、`test-results/`；保留 `Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`crates/**`、`tests/fixtures/mock_target.py`、`tests/fixtures/docker/probe_tool.py`、`tests/common/pki.py`。首次实跑前用 `docker build` 输出/`docker system df` 或构建上下文日志确认上下文大小合理；如需变更根文件所有权由 TSE 与 backend-control 对齐（仅新增/维护 `.dockerignore`，不改生产代码）。 | open |
| F-03 | **low** | `tests/fixtures/README.md:72`；`docs/test-plan.md:1296`（OPEN 汇总行）；可选 `tests/fixtures/README.md:3` | **Docker 状态文档漂移**：`tests/fixtures/README.md` 仍写「当前验收机 Docker daemon 不可用；Docker 实跑未验证」；test-plan §10 汇总行仍写 OPEN-19「当前 `DAEMON_UNREACHABLE`」，而 §4.10 与 OPEN-19 行已记录收尾复测 `READY`（29.10.2 / Compose 5.8.1）、静态校验通过、未构建/未实跑、待实跑不得记 PASS。两处矛盾会误导 QA/PM 对 Docker 能力与门禁的判断；`tests/fixtures/README.md:3`「只使用标准库（cryptography 仅用于 pki.py）」措辞自相矛盾。 | 统一更新为：「评审时探测 READY（docker 29.10.2 / Compose v5.8.1）；t12 仅静态/计划校验，未构建镜像/未 compose up/未执行场景；Docker 场景不得记 PASS，待 SE 评审修复通过后由 PM 另派实跑（OPEN-19）」。`fixtures/README` 同步更新 §4 段状态；顺带澄清「除 pki.py 可选依赖 cryptography 外仅用标准库」。 | open |
| F-04 | **low** | `tests/acceptance/docker_e2e.py:133,498-499`（及 `:135,218`） | `--run-id` 未校验即拼接 compose 项目名与 artifacts 路径：`project = ("httpx-e2e-" + cfg.run_id).lower().replace("_","-")`，`run_dir = cfg.artifacts_root / run_id`。含空格/斜杠/`.` 开头/超长的 run-id 会使 Compose 项目名非法或把结果写到 artifacts 根之外（如 `..\\..` 路径）；虽为本地测试工具，属边界/清理卫生问题。 | 在 `docker_e2e.main`/`DockerE2E.__init__` 对 run_id 做白名单校验/规范化（建议 `^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$`，不合法即报错退出，清晰提示）；`project` 仅保留 `[a-z0-9-]` 且长度 ≤63、以字母数字开头；`run_dir.resolve()` 必须位于 `cfg.artifacts_root.resolve()` 之下（`--run-dir` 同样校验或仅允许显式安全路径）。补 selftest 边界用例（非法 run-id 拒绝）。 | open |
| F-05 | **low** | `tests/common/harness.py:859`；`tests/fixtures/mock_target.py:721` | 清理路径 `except Exception: pass` 无 why 注释（`probe_tool.py:98` 有注释）。虽为 best-effort teardown/stop 且不应掩盖原始断言失败，但 quality-gate「不吞错/解释原因」与 TQ 可读性要求应有明确说明；当前读者无法判断是疏忽还是有意忽略。 | 在两处 `except Exception:` 前加注释说明「best-effort cleanup during teardown/stop; never mask the original test failure；保留原断言异常」；不要求改变清理行为或引入日志噪声（可按需 debug 记录）。 | open |

**处置规则**：F-01（high）与 F-02（medium）为阻断项，必须在首次 Docker 实跑前修复并复审；F-03/F-04/F-05 本批一并修/回应；任一 blocker/high/medium 未关闭，SE 不签 `pass`，Docker 实跑任务不得启动。

## 5. Docker 实跑前置条件与首次实跑检查清单（OPEN-19 / OPEN-20）

> 本评审时 `docker_env.py --json` 返回 READY（client/server 29.10.2，Compose v5.8.1），但**按 PM 安排 t12 未构建镜像/未 `compose up`/未运行任何场景；Docker 场景当前无 PASS 记录，不得记为已验证**。以下为首次实跑前必须逐项确认的条件。

### 5.1 进入实跑的前置条件（全部满足才启动）

1. **评审门禁**：F-01、F-02 关闭（F-03…F-05 修复/回应）；SE 对修复后的 t12 资产 review `pass`；TSE 验证（自检/回归/静态命令）`passed`；PM 最终签署；OPEN-19 实跑任务由 PM 正式分派（TSE/qa 执行，SE 复核证据）。**未完成不得 `docker compose up`。**
2. **产品构建就绪**：`httpx-server`/`httpx-client` 已由 WP-05…WP-11 实现为真实可运行二进制（非桩；含管理登录/实例/隧道/客户端/代理数据面/封禁等 Docker 场景所需能力）；在最终快照上 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked` 成功；`Cargo.lock` 与成员 `Cargo.toml` 一致并提交；`web/out` 构建与否不影响 Docker API 场景（Docker 镜像不含前端；UI 验收走 Windows 本机，不在 Docker 证据范围）。
3. **Docker 环境**：`python tests\common\docker_env.py --json` → `available=true, level=READY`；Linux containers（不是 Windows containers）；Docker Engine 磁盘余量足够（Rust 构建镜像 + 2 个本地镜像 + 5 网络 + 卷）；可访问 Docker Hub / crates.io / Debian apt（首次构建拉取 `rust:1-slim-bookworm`、`debian:bookworm-slim`、`python:3.12-slim`、crates 依赖、ca-certificates）；网络代理/公司网络限制已处理。
4. **Dockerfile/镜像版本核对**：首次构建前/中检查 `rust:1-slim-bookworm` 实际 rustc/cargo ≥ 1.100（`rust-version = "1.100"`、Cargo manifest lints `unused_workspace_dependencies`）；若镜像版本较低/浮动变化，记录实际版本并固定合适 tag/digest（按 README 备注与 SE 批准记录，不改产品语义）；`Dockerfile.rust` 的 `cargo build --release --locked` 在本地等价命令先通过；`.dockerignore` 已生效（上下文不含 `target/` 等）。
5. **网络与宿主冲突检查**：确认宿主/现有 Docker 网络/路由未占用 `172.30.1.0/24`、`172.30.2.0/24`、`172.30.3.0/24`、`172.30.11.0/24`、`172.30.12.0/24`（`docker network ls`/`docker network inspect`、`route print`/`ip route`）；如冲突须先与 SE/TSE 调整 compose 子网并同步文档，不得带冲突运行。
6. **串行与工程隔离**：Docker 实跑一次只跑一个工程（镜像 tag `httpx-e2e-rust:local`/`httpx-e2e-tools:local` 为共享本地 tag），使用唯一 `run-id`；不与其它自动化/手工 compose 工程并发；开始前记录 `docker ps -a`/`docker volume ls`/`docker network ls` 基线（便于核对清理）。
7. **产物/磁盘/超时**：预留首次构建与 `--up-timeout 900` 的等待预算；artifacts 目录可写且空间足够；不把真实长期凭据放入环境；仅使用编排器生成的临时 `HTTPX_E2E_TOKEN`。

### 5.2 首次实跑执行与取证清单

1. **静态预检**：`python tests\common\docker_env.py --json`（READY）；`python tests\acceptance\docker_e2e.py --plan --run-id docker-plan-<date>`（exit 0）；`docker compose -p <tmp-project> -f tests\fixtures\docker\docker-compose.yml --env-file <tmp>\.env config -q`（exit 0，7 服务/5 internal/无 published/privileged/socket）；记录实际 `docker version`/`docker compose version` 与镜像 tag。
2. **小步实跑**：先 `--scenario cross --run-id docker-cross-<date>`（验证镜像构建、网络、健康、基础跨网段链路），再 `--scenario all --run-id docker-all-<date>`，最后 `python tests\acceptance\run_profile.py --profile docker --run-id docker-prof-<date>`；每次记录实际命令、退出码、开始/结束时间（`--scenario ban` 需在 5 次失败后的 60s 活跃窗口内完成 `GET /api/bans` 的 active=true 断言，避免环境卡顿导致误 FAIL）。
3. **场景判定**：仅 `docker-results.json` 中 `status="PASS"` 且 `checks[]` 全部 `passed=true` 才记 PASS；任何 scenario 异常/断言失败=`FAIL`；Docker 不可用/未就绪=`SKIP`（exit 3，环境性降级，不计 PASS）；DOCKER-01…04 记录 id/tc/requirements 与 README/test-plan 一致；Docker 结果只是补充证据，不改变 Windows 本机验收矩阵与三签结论。
4. **证据与秘密扫描**：归档 `artifacts/<run>/docker/transcript.log`、`logs/<service>.log`、`compose-ps.txt`、`docker-results.json`、`orchestration*.json`；对证据目录运行 `python tests\common\secret_scan.py --marker <本次 token/cookie 标记>`（或等价扫描）确认**无**会话 Cookie/CSRF/`HTTPPROXY_TUNNEL_TOKEN`/默认测试口令明文；检查 F-01 修复后的 transcript 仅含掩码；确认 `.env` 已删除或 `--keep` 明确提示；证据按测试产物管理，不贴入公开文档。
5. **清理核对**：`docker compose -p httpx-e2e-<runid> ps -a` 无残留；`docker network ls` 无 `httpx-e2e-*` 默认网络残留；`docker volume ls` 无 `httpx-e2e-*` 卷；`down -v --remove-orphans` 已执行（或 `--keep` 已登记手工清理）；记录本地镜像 `httpx-e2e-rust:local`/`httpx-e2e-tools:local` 是否保留/删除策略；确认无遗留进程/端口占用。
6. **结果归档与门禁**：把实际执行的命令、退出码、四项场景结果（PASS/FAIL/SKIP）、失败明细、镜像/工具链版本、清理证据写入 t12 修复/实跑记录与 `test-plan` OPEN-19 更新；由 TSE 验证、PM 签署；如出现产品侧失败，按缺陷单分派 owner 修复并回归，不得把 Docker FAIL 隐藏为 SKIP；如出现环境性不可用，记录 SKIP/BLOCKED(ENV)，Docker 场景不计 PASS，Windows 本机验收继续作为最终门禁依据。
7. **实跑范围已知限制（需在报告注明，不计为已验证）**：Docker 场景仅覆盖 `cross`/`disconnect`/`multi`/`ban` 四个系统级补充场景；不覆盖 UI/Next.js 静态前端（镜像未含 `web/out`）、目标 HTTPS/自签校验（tools 镜像无 cryptography，当前 target 为明文 HTTP）、大 Body/SSE 深度时序、指标/日志/审计页面完整校验、重启自动恢复等（均由 Windows 本机 test-plan 137 TC 覆盖）；临时令牌/会话为一次性测试凭据，不得复用为任何真实凭据。

### 5.3 OPEN-19 / OPEN-20 状态（本评审时点）

- **OPEN-19（Docker 隔离网段实跑）**：环境探测 READY（29.10.2 / Compose v5.8.1）；静态校验 `compose config -q` exit 0、7 服务/5 internal、无宿主端口；`--plan`/`--probe` 可用；**未构建镜像、未 `compose up`、未执行场景 → Docker 无 PASS 记录**。本评审结论 **NO-GO**（F-01/F-02 等修复并经复审/TSE 验证/PM 签署后，由 PM 另派实跑）。不阻断 Windows 本机主验收路径。
- **OPEN-20（quality-gate 同步）**：TSE 已将三签/质量门禁纳入 test-plan v1.2 与 `run_profile --with-quality`/`quality_scan.py`/`summarize.py`（签位固定 pending/NOT_SIGNED）；随 SE quality-gate 版本持续对齐。本评审按 `quality-gate.md` v1.0 执行并登记 `reviews/review-log.md`。

## 6. Gate 记录（t12 / t17）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（TSE，t12） | 已提供（t12 完成报告 + `tests/artifacts/t12-evidence` 自检日志；selftest 22/22 OK） | 本评审独立复跑 selftest/check_matrix/origin_guard/compose config 确认 |
| SE 代码/架构/质量 review（t17，签 1） | **needs_revision（不通过）** | F-01 high、F-02 medium 阻断；F-03/F-04/F-05 low 同批修；本记录即评审结论 |
| TSE 验证（签 2） | 待 t12 round 2 修复后 | 需附 F-01 脱敏回归、F-02 `.dockerignore` 上下文证据、F-03/F-04/F-05 关闭证据、selftest/静态校验复跑结果 |
| PM 最终签署（签 3） | pending | 待复审 pass + TSE 验证通过后签署；当前**不具备进入 Docker 实跑的条件（NO-GO）** |
| Gate 结论 | **NOT PASSED（needs_revision）** | 修复后新建 `t12-test-infra-review-r2.md`（round 2）复审；历史记录不覆盖 |

*评审记录 t17 · SE · 2026-12-20；本评审未修改 `new/tests/**`、`new/crates/**`、`new/web/**`、`new/scripts/**` 或 `origin/**`。*