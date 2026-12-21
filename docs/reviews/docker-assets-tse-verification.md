# TSE 验证记录 — Docker 隔离网段测试资产（t12 / t18 / t20 / t24 修复后，SE t25 round 3 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | Docker 隔离网段测试资产（TSE 所有）：`tests/acceptance/docker_e2e.py`、`tests/acceptance/selftest.py`、`tests/acceptance/README.md`、`tests/fixtures/docker/README.md`、`tests/fixtures/README.md`、`docs/test-plan.md`；以及 `new/.dockerignore`（t20 交付，F-02 closed）。评审轨迹：t17（round 1）needs_revision → t18 修复 → t19（round 2）needs_revision（F-01-R high、F-04-R low、F-03-R low、F-06 low；F-02/F-05 closed）→ t24 修复 → **t25（round 3）`verdict=pass`** |
| SE 评审（签 1） | [`t12-test-infra-review-r3.md`](t12-test-infra-review-r3.md)（t25 round 3，2026-12-20 23:56:24）：F-01-R、F-04-R、F-03-R、F-06 全部 **closed**；F-02/F-05 保持 closed；无新 finding；无回归；**SE 门禁 GO**（Docker 首次实跑仍须 TSE passed + PM 签署后由 PM 另派） |
| TSE 验证任务 | **t28**（verification，attempt 1，attempt_id `664dd69e-0288-49bc-ae38-909845d3e19b`；TSE）；验证窗口 2026-12-21 00:03–00:06（+08:00） |
| 被验证快照（7 项） | `tests/acceptance/docker_e2e.py` 44,835 B / 788 行 / `d0a3739d3393488f6bbabffc44c51c17540fe28765734dd67e3a212caf362b6f`（mtime 23:43:44）；`tests/acceptance/selftest.py` 45,086 B / `779a532f7f8232385b0dfbfea56dc3970991d5697611fbc6b9cc4604944a4751`（23:45:20）；`tests/acceptance/README.md` 10,315 B / `a81c63d4bf22d30b2467c3faa78b1c5c4c10d7d6366086446436ac1398708f5a`（23:46:48）；`tests/fixtures/docker/README.md` 17,553 B / `dae6a2c2269bd459bf43721d5c6450b31b20be8ea71991c6018050479d527dc2`（23:46:48）；`tests/fixtures/README.md` 8,010 B / `80a5903446473dd686cc26b752f2beb9c19189a45d547c5411dac4ac08029f14`（23:46:48）；`docs/test-plan.md` 351,418 B（v1.4）/ `095388a58808f6ef75ba7d0366046caf57c88fd5a0897e95e830cd8d60435df4`（23:47:30）；`.dockerignore` 2,538 B / `396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b`（23:18:20）。**均早于 t25 评审记录 mtime 23:56:24**，无 t25 后未复审改动；验证前（00:03:xx）与验证后（00:06:18）**7/7 哈希与字节数一致**（changed=[] missing=[]） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt` / `origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md` 索引行与证据目录），未修改 `tests/**`、`.dockerignore`、实现、`crates/`、`web/` 或 `origin` |
| 证据目录 | [`evidence/t28-docker/`](evidence/t28-docker/)：`snapshot-sha256.txt`、`pre-snapshot.txt`、`post-snapshot.txt`、`results.txt`、`01-compileall.*`、`02-selftest.*`、`03-check-matrix.*`、`04-origin-guard.*`、`05-docker-env.*`、`06-plan-valid-1.*`、`07-plan-dotted.*`、`08-f01-repro.log`、`repro-f01r.py`、`repro-run/`（脱敏 transcript）、`selftest-artifacts/`、`09-dotted-and-results-json.txt`、`10-static-audit.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签 / 门禁状态一览

| 签位 | 角色 | 状态 | 说明 |
|---|---|---|---|
| 签 1 | SE | **pass**（t25 round 3） | [`t12-test-infra-review-r3.md`](t12-test-infra-review-r3.md)；F-01-R/F-04-R/F-03-R/F-06 closed，F-02/F-05 closed，无新 findings；SE 门禁 GO |
| 签 2 | TSE | **passed**（t28，本记录） | 独立复跑 selftest/check_matrix/origin_guard、F-01 独立复现、dotted run-id、`--results-json` 越界、docker_env READY、plan、`.dockerignore` 与后台 CLI/清理/脱敏静态审计全部通过；无阻断 finding |
| 签 3 | PM | **approved** | 2026-12-21 00:09（+08:00）。PM 核对 owner 自检（t24）、SE t25 pass、TSE t28 passed 与最终 7 项测试资产快照；独立只读复核 7/7 哈希与字节数一致（`ok=7 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding。TSE 未代签 |
| 测试资产门禁 | — | **PASSED（三签齐全，Docker 测试资产正式通过）** | SE pass + TSE passed + PM approved；仅表示测试资产与验证门禁通过，不代表 Docker 场景已实跑 |
| Docker 首次实跑（OPEN-19） | — | **未实跑；未放行执行** | 当前状态：SE t25 pass（GO）+ TSE t28 passed + PM approved 已具备；仍须**产品真实二进制就绪**后由 **PM 另派** OPEN-19 实跑任务。本记录中**未构建项目镜像、未 `compose up`、未启动任何容器、未执行任何 Docker 场景**；Docker PASS 记录为空，DOCKER-01…04 仍只是计划中的补充证据 |

## 1. Owner 自检（t24，前置材料）

- 自检任务 `t24` repair-round-3（owner：TSE；attempt 2 重提，代码/验证与 attempt 1 相同）：关闭 t19 round 2 的 F-01-R（high）/F-04-R（low）/F-03-R（low）/F-06（low），另修 `down()` 遗留查询异常兜底。SE t25 独立复跑与逐路径核对见 t25 记录 §2/§3。
- t24 证据：`tests/artifacts/t24-evidence/{verify1-compileall.log, verify2-selftest.log, verify3-check_matrix.log, verify4-origin_guard.log, fix-repro.txt}`（gitignored 运行证据）；selftest 25/25 OK、F-01 全 False、artifacts hits=0、dotted run-id compose config -q rc=0、越界 `--results-json` rc=2 且不写文件。

## 2. SE 代码/架构/质量 review（签 1）

- [`t12-test-infra-review-r3.md`](t12-test-infra-review-r3.md)（t25 round 3，2026-12-20）：**`verdict=pass`**；t19 的残留 findings 全部 closed（F-01-R high：exec 原始 stdout/stderr 不入 transcript + `log_output=False` + 转义 JSON 模式脱敏 + 真实 probe_tool 形状夹具 mocked 全路径回归；F-04-R low：`compose_project_name` 归一并真实 Compose config 验证；F-03-R low：文档同步；F-06 low：`--results-json` 限定 artifacts 根/run_dir 内）；F-02（`.dockerignore`）与 F-05 保持 closed；无新 findings；无回归。SE 记录 §5 给出 TSE 建议复核项（本次逐项执行）及首次实跑前置条件（t17 §5）。
- 范围核对：t25 记录的被评快照 6 文件 + `.dockerignore` 大小/哈希/行数与当前一致（见上表与 `pre-snapshot.txt`/`post-snapshot.txt`）；`run_profile.py`、`harness.py`、`mock_target.py`、`docker_env.py` 本轮未改（t25 记录；TSE 未发现 t25 后变化）。

## 3. TSE 独立验证（签 2）

### 3.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t25 pass 覆盖的最终测试资产快照上，TSE 独立复跑：compileall、selftest（25/25、F-01 全 False、artifacts 0 hits）、check_matrix、origin_guard、docker_env、`--plan`（合法/带点 run-id）、`--results-json` 越界拒绝，并以**真实 `DockerE2E.login()` + mocked `subprocess.run`** 独立复现 F-01 修复无泄漏；对 `.dockerignore` 做哈希/模式/必需输入静态核对；对后台/非交互 CLI 约定、脱敏/清理报告、文档状态口径作代码与记录核对；7 项资产验证前后哈希一致、`origin` 未改。**无阻断 finding，全部通过。** 本结论仅为签 2，不代签 SE/PM，也不代表 Docker 场景已实跑或任何 R-xx 通过。

### 3.2 独立复跑命令与结果（`D:\proxy\new`；日志 `docs/reviews/evidence/t28-docker/`）

| 序 | 命令 | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `python -m compileall -q tests/common tests/fixtures tests/acceptance` | **0** | 无输出（通过） | `01-compileall.stdout.log/.stderr.log` |
| 02 | `set HTTPX_ARTIFACTS_DIR=D:\proxy\new\docs\reviews\evidence\t28-docker\selftest-artifacts && python tests\acceptance\selftest.py` | **0** | `Ran 25 tests in 32.644s` / `OK`；`SELFTEST_SUMMARY: run=25 failures=0 errors=0 skipped=0`；`SELFTEST: OK`；`SELFTEST_NOTE: Docker reports READY; degraded-path assertion skipped (no containers started by selftest)`；**`SELFTEST_F01: SESSION_COOKIE_LEAKED=False CSRF_LEAKED=False TOKEN_MASKED=True PASSWORD_LEAKED=False`**；**`SELFTEST_F01_TRANSCRIPT: TRANSCRIPT_LEAK_CSRF_ESCAPED=False TRANSCRIPT_LEAK_CSRF_PLAIN=False TRANSCRIPT_LEAK_COOKIE=False TRANSCRIPT_LEAK_PASSWORD=False TRANSCRIPT_LEAK_TOKEN=False`**；**`SELFTEST_F01_ARTIFACTS: hits=0 markers=6 dir=selftest-docker-redact transcript=transcript.log`** | `02-selftest.stdout.log` / `.stderr.log` |
| 03 | `python tests\acceptance\check_matrix.py` | **0** | `requirements=160 first_release=144 ... matrix_rows=160 first_release_rows=144 boundary_rows=16 ac_endpoints_ok=144/144 ac_total=484 owners={'TSE': 29, 'qa-auth': 70, 'qa-proxy': 61} tcs_defined=137 tcs_referenced=136`；`COVERAGE: OK` | `03-check-matrix.stdout.log` |
| 04 | `python tests\acceptance\origin_guard.py` | **0** | `[origin_guard] origin=D:\proxy\origin head=d64ae14ab4fcba4422797012d37c149a50881614 manifest_files=64`；`ORIGIN_GUARD: CLEAN` | `04-origin-guard.stdout.log` |
| 05 | `python tests\common\docker_env.py --json` | **0** | `available=true, level=READY, docker_version=29.10.2, compose_version="Docker Compose version v5.8.1"`；`detail="client=29.10.2 server=29.10.2"`；docker CLI `C:\Program Files\Docker\Docker\resources\bin\docker.exe`；`docker version`/`docker compose version`/`docker network ls` rc=0 | `05-docker-env.stdout.log` |
| 06 | `python tests\acceptance\docker_e2e.py --plan --run-id valid-1` | **0** | 140 行 JSON；`runId=valid-1`；场景 `DOCKER-01…DOCKER-04` 全部存在；`topology` 5 个网络；`notes` 含非交互后台 CLI/不打开 GUI/auto-cleaned 说明；仅离线计划，无 Docker 调用 | `06-plan-valid-1.stdout.log` |
| 07 | `python tests\acceptance\docker_e2e.py --plan --run-id 2026.12.20-01`（带点 run-id） | **0** | 140 行 JSON；`runId=2026.12.20-01`；`composeFile` 指向 `tests/fixtures/docker/docker-compose.yml`；带点 run-id 合法（仅用于 artifacts/runId；项目名由 `compose_project_name` 归一，见 §3.4） | `07-plan-dotted.stdout.log` |
| — | `--results-json <外部临时路径>`（`--plan` 与 `--scenario cross` 两例） | **2** | 两例均 `rc=2`、`file_created=False`；stderr：`docker_e2e: --results-json must stay inside the artifacts root (D:\proxy\new\tests\artifacts) or run dir (D:\proxy\new\tests\artifacts\valid-1); got C:\Users\...\Temp\httpx-t28-outside-…\should-not-exist.json`；校验在任何 Docker probe/执行之前 | `09-dotted-and-results-json.txt` |
| — | `python docs\reviews\evidence\t28-docker\repro-f01r.py`（真实 `DockerE2E.login()` + mocked `subprocess.run`；无 Docker 调用） | **0** | 见 §3.3：`REPRO_RESULT OK`；transcript 中仅脱敏摘要 + `exec probe output suppressed` 占位；artifacts secret_scan 0 hits | `08-f01-repro.log`、`repro-run/docker/transcript.log` |
| — | 静态审计（`.dockerignore` 模式/必需输入/上下文估算 + 后台 CLI/脱敏/清理代码锚点） | **0** | `STATIC_AUDIT OK`；TODO/FIXME/placeholder 扫描 0 命中；见 §3.4/§3.5 | `10-static-audit.txt` |
| — | `docker ps -a --format '{{.Names}}'`（只读，筛选 `httpx`） | 0 | 无任何 `httpx` 容器（TSE 未创建容器；未构建镜像/未 `compose up`） | 本记录 §3.5；命令运行时输出为空 |

`results.txt` 记录 01–07 的 `PY … exit=0` 与耗时；所有命令产出（selftest artifacts、repro-run、日志）均写入 `docs/reviews/evidence/t28-docker/`，未改写 `tests/` 或产品文件。

### 3.3 F-01（F-01-R）独立复现：真实 `DockerE2E.login()` + mocked `subprocess.run`

`repro-f01r.py`（TSE 临时验证脚本，证据目录内）用真实 `tests/acceptance/docker_e2e.py` 的 `DockerE2E.login()` 路径；mock 返回与 `probe_tool.py request` 同形的登录成功 stdout：`{"status":200,"headers":[["Set-Cookie","httpx_admin_session=<COOKIE>; Path=/; HttpOnly; SameSite=Strict"],["Content-Type","application/json"]],"json":{...,"csrfToken":"<CSRF>",...},"text":"{\"user\":...,\"csrfToken\":\"<CSRF>\",...}","setCookie":[...],"elapsedMs":5.0}`（紧凑 JSON；`text` 为转义 JSON 响应体，脚本断言 `\"csrfToken\":\"<CSRF>` 存在于原始 stdout）。无真实 Docker 调用（`subprocess.run` 被 mock，调用计数核对为 1）。

| 检查 | 结果 |
|---|---|
| `LOGIN_STATUS`（200） | **True** |
| `COOKIE_REMEMBERED` / `CSRF_REMEMBERED` | **True / True** |
| `SUBPROCESS_CALLS` | 1 |
| `TRANSCRIPT_LEAK_CSRF_ESCAPED` / `TRANSCRIPT_LEAK_CSRF_PLAIN` | **False / False** |
| `TRANSCRIPT_LEAK_COOKIE` / `TRANSCRIPT_LEAK_PASSWORD` / `TRANSCRIPT_LEAK_TOKEN` | **False / False / False** |
| `HAS_SUPPRESSED_NOTE`（含 `exec probe output suppressed; see sanitized probe summary`） | **True** |
| `HAS_SANITIZED_PROBE`（含 `probe admin-a` 且 `\"csrfToken\":\"***\"`） | **True** |
| `RAW_COMPACT_STDOUT_IN_TRANSCRIPT`（`"elapsedMs":5.0` / `"text":"` 等原始紧凑字段） | **False** |
| `ARTIFACTS_SCAN_HITS`（对整个 `repro-run/` 目录扫描 COOKIE/CSRF/默认测试口令/临时 token 四标记） | **0** |
| `REPRO_RESULT` | **OK** |

证据：`docs/reviews/evidence/t28-docker/08-f01-repro.log`、`repro-f01r.py`、`repro-run/docker/transcript.log`（脱敏后仅含命令行/`compose rc=0` 占位/`probe admin-a` 脱敏摘要）。与 SE t25 独立复现（同样全 False、COOKIE/CSRF remembered、suppressed/sanitized note true）及 selftest 25/25 输出一致；也与 t24 自检（真实 probe_tool 形状夹具 + mocked `exec_probe()+login()` 全路径 + 非登录探针 admin-b）一致。

### 3.4 F-04-R / F-06 与 `.dockerignore` 静态核对

- **F-04-R（dotted run-id / Compose 项目名）**：`compose_project_name` 实测：`2026.12.20-01 → httpx-e2e-2026-12-20-01`、`abc.def → httpx-e2e-abc-def`、`A.B_C-9 → httpx-e2e-a-b-c-9`、`valid-1 → httpx-e2e-valid-1`（均 `^[a-z0-9][a-z0-9-]*$`、≤63）。真实 docker CLI（`C:\Program Files\Docker\Docker\resources\bin\docker.exe`）以临时 `.env` 执行 `docker compose -p <project> -f tests/fixtures/docker/docker-compose.yml --env-file <tmp>/.env config -q`（仅静态解析，无容器/镜像/网络创建）：归一后的 `httpx-e2e-2026-12-20-01` rc=0、`httpx-e2e-abc-def` rc=0；反例旧带点项目 `httpx-e2e-2026.12.20-01` rc=1（`invalid project name ... must consist only of lowercase alphanumeric characters, hyphens, and underscores ...`）。dotted run-id 的 `--plan` exit 0（§3.2 序 07）。证据：`09-dotted-and-results-json.txt`。
- **F-06（`--results-json`）**：§3.2 表 `--plan` 与 `--scenario cross` 越界两例均 rc=2、未创建文件；selftest `test_run_id_validation_and_confinement` 亦覆盖（默认/run_dir 内/artifacts 根内允许、外部 ValueError、main 越界 exit 2）。
- **`.dockerignore`（t20 交付，F-02 保持 closed）**：2,538 B / SHA-256 `396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b`（与 t25 记录、t24 文档一致，未改）；**27 patterns、0 negation、纯 ASCII、LF**；分类覆盖 `target/`、`**/target/`、`.git/`、`.agent-teams/`、`data/`、`web/node_modules/`、`web/.next/`、`web/out/`、`tests/artifacts/`、`artifacts/`、`**/__pycache__/`、`**/*.py[cod]`、pytest/mypy/ruff caches、`**/*.log`、`**/*.db*`、`**/*.sqlite*`、`**/.env`、`**/.env.*`、venv、`*.tsbuildinfo`、`playwright-report/`、`test-results/`、OS 噪声。TSE 静态模式核对（`10-static-audit.txt`）：22 个排除样本（target/.git/.agent-teams/data/node_modules/.next/out/artifacts/__pycache__/*.pyc/*.log/*.db*/.env/.pytest_cache/playwright-report/test-results/*.tsbuildinfo/.venv 等）**全部命中排除**；13 个必需构建输入（`Cargo.toml`、`Cargo.lock`、`rust-toolchain.toml`、`crates/httpx-tls/{Cargo.toml,src/lib.rs}`、`tests/fixtures/mock_target.py`、`tests/fixtures/docker/{probe_tool.py,docker-compose.yml,Dockerfile.rust,Dockerfile.tools}`、`tests/common/pki.py`、`scripts/cargo.ps1`、`web/package.json`）**均不被排除**。TSE 静态估算当前纳入上下文 236 文件 / 4,071,119 B（≈3.88 MiB；仅近似 `.dockerignore` 语义，因 t19 后新增 docs/evidence 等文件，非 buildx 测量）；t20 实测 raw 505.29 MiB → received 2.89 MiB；SE t19 独立 buildx scratch 探针 180 文件 / 3,195,993 B≈3.05 MiB（必需输入均在、排除目录均不在）——`.dockerignore` 本身未变，F-02 证据仍有效。

### 3.5 后台/非交互 CLI、脱敏/清理报告、文档状态核对

- **后台/非交互 CLI 约定**（静态锚点 + selftest `test_docker_background_cli_conventions` 通过，`10-static-audit.txt`）：`docker_env.background_subprocess_kwargs()` 定义（`stdin=subprocess.DEVNULL` + Windows `CREATE_NO_WINDOW`）且用于 docker CLI；`docker_e2e` 仅 `["up","-d","--build"]`、`["down","-v","--remove-orphans"]`、`ps -a`、`logs --no-color --timestamps`、`exec -T`、`config -q`（仅静态）；未出现 `Start-Process`/`Docker Desktop.exe`/`docker desktop` 等 GUI 启动；`find_docker` 仅读 `HTTPX_DOCKER_BIN`/PATH/典型路径，不改 PATH；`--plan` notes 含非交互/不打开 GUI/auto-cleaned 说明。
- **脱敏与清理报告**：`log_output=False` 在 `exec_probe()` 中启用、占位说明存在、转义 JSON 脱敏模式 5 项存在、`cleanup_report` 字段（`envFileRemoved`/`leftoverContainers`/`leftoverNetworks`/`clean`/`note`）存在、`cleanup_env_file()` 与 `cleanup leftovers check failed`/`CLEANUP UNVERIFIED` 兜底存在；selftest 覆盖 `.env` 默认清理/`--keep` 例外/force 清理、transcript + 整个 artifacts 目录 6 markers 0 命中、F-01 全 False。t24 assets 中 `TODO|FIXME|NotImplemented|placeholder` 扫描 **0 命中**。
- **文档状态口径（复核结果）**：`docs/test-plan.md` v1.4（SHA-256 `095388a5…60435df4`，351,418 B）与 `tests/fixtures/docker/README.md`、`tests/fixtures/README.md`、`tests/acceptance/README.md` 已含 **F-02 closed（t20 `.dockerignore` 2,538 B / 27 patterns / SHA-256 396673FA…；t20 raw 505.29 MiB→received 2.89 MiB）**、t24 修复 F-01-R/F-04-R/F-03-R/F-06、**未构建/未实跑/不记 PASS** 等口径；`review-log.md` 已登记 t25 round 3 `verdict=pass`（SE 门禁 GO）。**观察 O-1（非阻断，交接）**：由于 t25 评审只写 `docs/reviews/`、t24 文档定稿于 t25 之前，上述 tests 文档当前仍保留「待 t25 round 3 复审 / Docker 首次实跑仍 NO-GO（待 t25）」的评审前措辞（`docs/test-plan.md` L389/L1304 等、`tests/fixtures/docker/README.md` L3/L15/L93）；t28 的 inScope 仅 `new/docs/reviews/`，TSE **未修改**这些测试资产文件。**权威状态以本记录与 `review-log.md` 为准：SE t25 pass（GO，SE 门禁）→ TSE t28 passed（签 2）→ 仍待 PM 最终签署（签 3）；Docker 首次真实实跑尚未执行，还须产品真实二进制就绪（t17 §5 前置）后由 PM 另派**；建议 PM 签署/放行时同步更新 tests 文档状态行（或另派授权的小文档任务），不得声称已实跑/已三签齐全。
- **未实跑声明**：TSE 在 t28 中仅做离线/静态校验（compileall、selftest、matrix、origin、docker_env 探测、`--plan`、静态 `compose config -q`、mock 登录复现）；**未构建任何项目镜像、未 `compose up`、未创建/启动任何容器或网络、未执行任何 DOCKER-01…04 场景，Docker PASS/FAIL 记录为空**；只读 `docker ps -a` 无 `httpx` 容器残留。

### 3.6 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。Docker 测试资产 TSE 验证通过（签 2）。
- **O-1（观察项，非阻断）**：tests 资产内文档（test-plan v1.4 / docker README / fixtures README / acceptance README）的状态行仍是 t25 评审前措辞（「待 t25 round 3 复审 / NO-GO（待 t25）」），未反映 t25 pass + t28 passed；原因：t25 仅写 reviews、t28 inScope 禁止改 tests 资产。权威状态见本记录 §0 与 `review-log.md`；建议 PM 签署后由 PM/SE 安排更新（不属于本记录阻断项；F-02 closed/t24 修复/未实跑表述本身正确）。
- **O-2（观察项，非阻断）**：TSE 静态上下文估算 236 文件 / 4,071,119 B（≈3.88 MiB）与 SE t19 buildx 实测 180 文件 / 3,195,993 B 的差异来自 t19 之后新增的 docs/reviews/evidence 等文件与近似匹配；`.dockerignore` 本体哈希未变，t20/SE t19 的实测证据仍为权威上下文体积证据。
- **O-3（观察项，非阻断）**：Docker 首次实跑仍须产品真实二进制（httpx-server/httpx-client 非桩）+ `--locked` release 构建成功 + PM 签署后另派；当前 Docker READY 只是环境条件，不代表场景已验证。

### 3.7 证据索引（`new/docs/reviews/evidence/t28-docker/`）

- 快照/范围：`snapshot-sha256.txt`、`pre-snapshot.txt`、`post-snapshot.txt`、`origin-before.txt`、`origin-after.txt`。
- 命令：`results.txt`、`01-compileall.*`、`02-selftest.stdout.log/.stderr.log`、`03-check-matrix.stdout.log`、`04-origin-guard.stdout.log`、`05-docker-env.stdout.log`、`06-plan-valid-1.stdout.log`、`07-plan-dotted.stdout.log`、`09-dotted-and-results-json.txt`、`10-static-audit.txt`。
- F-01 独立复现：`repro-f01r.py`、`08-f01-repro.log`、`repro-run/docker/transcript.log`；selftest 运行目录 `selftest-artifacts/`（gitignored 等价运行证据，位于 evidence 目录内）。

## 4. Gate 结论与后续

- **测试资产三签状态**：SE `pass`（t25，签 1）+ TSE `passed`（t28，签 2）+ PM `approved`（签 3，2026-12-21 00:09 +08:00）三签齐全，**Docker 测试资产门禁 PASSED**。PM 独立只读复核 7/7 哈希与字节数一致（`ok=7 bad=0 missing=0`）、`origin` 未改；本次签署仅对快照清单的 7 项资产有效，后续变更须重走评审/验证。
- **Docker 首次实跑（OPEN-19）**：三签已具备，但**产品真实二进制仍未就绪，首次真实构建/场景实跑尚未执行、仍须由 PM 另派**。届时按 `docker_env.py --json` READY → `--plan` → `--scenario cross` → `--scenario all`/`run_profile --profile docker` 顺序执行（仅 `status=PASS` 且 `checks[]` 全 `passed=true` 且 `cleanup.clean=true` 才记 PASS；`SKIP`/exit 3 不计 PASS；证据 `secret_scan` 0 hits；`down -v --remove-orphans` 后无残留；Docker 仅 DOCKER-01…04 补充证据，不替代 Windows 本机 137 TC/三签）。当前**未构建/未 up/未实跑**，Docker PASS 记录为空。
- 后续：PM 最终签署（签 3）并同步 `review-log.md` 与测试资产文档状态（O-1）→ 待产品二进制/实现就绪后 PM 另派 OPEN-19 首次实跑 → TSE 按实跑结果归档 DOCKER-01…04 证据；本记录不代表任何 R-xx 通过。

*Docker 测试资产三签记录 · SE（签 1：pass，t25）· TSE（签 2：passed，t28）· PM（签 3：approved，2026-12-21 00:09 +08:00）· 未启动任何容器/未构建项目镜像*
