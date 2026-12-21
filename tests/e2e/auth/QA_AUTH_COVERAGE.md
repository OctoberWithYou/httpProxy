# qa-auth 测试资产与覆盖映射（t13 / WP-QA-AUTH-PREP）＋ t113 最终 RC 实测结果（§8）

- 依据：`docs/test-plan.md`（当前 v1.3，§3.1/§3.2 分工、§7 验收矩阵、§8 关键场景、§9 入口）与 `docs/requirements.md` v1.0、`docs/api-contract.md` v1.0、`docs/config.md` v1.0、`docs/protocol.md`。
- 交付范围：`new/tests/e2e/auth/`、`new/tests/e2e/config/`、`new/tests/e2e/instances/`、`new/tests/e2e/ui/`（含 `playwright/` 工程）、`new/tests/e2e/security/`。未修改 `tests/common`、`tests/fixtures`、生产代码或 origin。
- 生成方式：`test_coverage_map.py`（元测试，不启动 server）解析 test-plan §7 矩阵 + `unittest` 发现 + Playwright spec 注释中的 TC 映射，产出 `qa-auth-coverage.json`；本文件由其汇总生成。新增/改名测试后请重跑该元测试并更新本表。
- **t113 执行结果（2026-12-21，冻结 RC `c280bff6…`/`7a05a699…`/`web/out` 65 files 1,087,962B）**：非 UI 4 套件 **144 例：135 PASS / 9 FAIL / 0 SKIP**（9 FAIL 全部归因真实产品缺陷 D01–D05）；Playwright UI 最终全量 **41 例：40 PASS / 1 FAIL / 0 SKIP**（唯一失败 `logs.spec.ts` TC-J08 = D01）；UI 静态 Python 6/6、元测试 2/2（62 主责 TC 全部有落点；57 类 / 150 方法，见 §1 已刷新计数）。**旧冻结 RC 未全部通过，不宣称最终验收通过**；详细结果/缺陷/校准/证据见 §8 与 `docs/reports/qa-auth-report.md`。

## 1. 规模汇总

| 套件 | Python 测试类 | Python 测试方法 | Playwright spec | Playwright 用例 |
|---|---:|---:|---|---:|
| auth/（认证、封禁状态机与持久化、并发、审计、日志、数据目录） | 33 | 89 | — | — |
| config/（配置 API/热生效/重启字段/校验/白名单/持久化） | 10 | 29 | — | — |
| instances/（实例 CRUD/校验/端口/运行中更新/运行状态/恢复） | 9 | 18 | — | — |
| ui/（静态导出/构建文档/spec 清单）+ playwright/ | 3 | 6 | 12 个 spec（见 §3） | 41 |
| security/（管理面安全加固、秘密标记扫描） | 2 | 8 | — | — |
| **合计** | **57** | **150** | **12** | **41** |

- 主责 qa-auth 的需求行：70 行 / **62 个不同 TC**（全部有落点）；协作用例 4 个：TC-A05（R-05）、TC-A06（R-12）、TC-C15（R-48）、TC-K07（R-115）。
- 默认 `runner.py` 发现：**150** 个 Python 用例 = auth 89 + config 29 + instances 18 + ui 6 + security 8（其中 `ban_long` 2 个默认被排除，需 `--run-ban-long`；r2 非 UI 四套件 `--run-ban-long` 实跑 144 例）；`playwright test --list`：**41** 个 UI 用例 / 12 文件（已用 `tsc --noEmit` 严格类型检查通过）。`qa-auth-coverage.json` 于 t113 重跑元测试刷新（`tests/artifacts/qa-auth-final-20261221-r3/qa-auth-final-20261221-r3-meta/.../qa-auth-coverage.json`）。
- 标签：`auth` `ban` `ban_long` `p0` `p1` `config` `hot` `restart` `validation` `instance` `ports` `running_patch` `status` `recovery` `logs` `logs_query` `audit` `persistence` `resilience` `reload` `bans_api` `csrf` `cookie` `logout` `time` `whitelist` `compression` `security` `admin` `secrets` `ui` `static` `build` `inventory` `meta` `coverage` `zero_config` `smoke`。

## 2. 主责 TC → 测试落点（62 个）

| TC | 需求（优先级） | Python 测试类（方法数） | Playwright spec |
|---|---|---|---|
| TC-A02 | R-02 (P0) | `tests/e2e/auth` :: TCA02ZeroConfigStartTest（2） | — |
| TC-A09 | R-09 (P0) | `tests/e2e/auth` :: TCA09DataDirPersistenceTest（5） | — |
| TC-A11 | R-11 (P1) | `tests/e2e/auth` :: TCA11AuthClockTest（2） | — |
| TC-B01 | R-13 (P0), R-149 (后续) | `tests/e2e/auth` :: TCB01FixedAdminTest（3） | — |
| TC-B02 | R-15 (P0) | `tests/e2e/auth` :: TCB02LoginApiTest（4） | — |
| TC-B03 | R-16 (P1) | `tests/e2e/auth` :: TCB03SessionCookieTest（3） | login.spec.ts |
| TC-B04 | R-17 (P0) | `tests/e2e/auth` :: TCB04SessionValidationTest（4） | — |
| TC-B05 | R-18 (P1) | `tests/e2e/auth` :: TCB05LogoutTest（4） | — |
| TC-B06 | R-19 (P1) | `tests/e2e/auth` :: TCB06CsrfTest（4） | — |
| TC-B07 | R-20 (P0), R-21 (P0) | `tests/e2e/auth` :: TCB07FailedCountTest（3） | — |
| TC-B08 | R-22 (P0), R-23 (P0) | `tests/e2e/auth` :: TCB08Ban60sTest（3）<br>`tests/e2e/auth` :: TCB08BanLongExpiryTest（1） | — |
| TC-B09 | R-24 (P0) | `tests/e2e/auth` :: TCB09Accumulation10mTest（3） | — |
| TC-B10 | R-25 (P0) | `tests/e2e/auth` :: TCB10PermanentBanTest（2） | — |
| TC-B11 | R-26 (P0) | `tests/e2e/auth` :: TCB11SuccessClearsTest（2） | — |
| TC-B12 | R-27 (P0) | `tests/e2e/auth` :: TCB12BansFilePersistenceTest（3）<br>`tests/e2e/auth` :: TCB12RestartExpiryLongTest（1） | — |
| TC-B13 | R-28 (P0) | `tests/e2e/auth` :: TCB13ExternalHotReloadTest（5） | — |
| TC-B14 | R-29 (P1) | `tests/e2e/auth` :: TCB14ReloadAnomaliesTest（5） | — |
| TC-B15 | R-30 (P1) | `tests/e2e/auth` :: TCB15BansApiTest（2） | — |
| TC-B16 | R-31 (P0) | `tests/e2e/auth` :: TCB16AuthAuditTest（1） | — |
| TC-B17 | R-32 (P1) | `tests/e2e/config` :: TCB17FixedThresholdsTest（2） | — |
| TC-B18 | R-33 (P1) | `tests/e2e/auth` :: TCB18ConcurrentBanTest（3） | — |
| TC-C01 | R-34 (P0) | `tests/e2e/instances` :: TCC01InstanceModelTest（3） | — |
| TC-C02 | R-35 (P0) | `tests/e2e/instances` :: TCC02InstanceValidationTest（3） | — |
| TC-C03 | R-36 (P0), R-51 (P1) | `tests/e2e/instances` :: TCC03InstanceCrudTest（3） | — |
| TC-C04 | R-37 (P0) | `tests/e2e/instances` :: TCC04PortConflictTest（3） | — |
| TC-C05 | R-38 (P1) | `tests/e2e/instances` :: TCC05TargetValidationTest（2） | — |
| TC-C09 | R-42 (P1) | `tests/e2e/instances` :: TCC09RunningPatchTest（1） | — |
| TC-C10 | R-43 (P1) | `tests/e2e/instances` :: TCC10DeleteInstanceTest（1） | — |
| TC-C14 | R-47 (P1) | `tests/e2e/instances` :: TCC14RuntimeStatusTest（1） | overview.spec.ts |
| TC-F01 | R-157 (后续), R-86 (P0) | `tests/e2e/config` :: TCF01ConfigSurfaceTest（3） | — |
| TC-F02 | R-87 (P0) | `tests/e2e/config` :: TCF02ConfigLifecycleTest（4） | — |
| TC-F03 | R-88 (P0) | — | instances.spec.ts |
| TC-F04 | R-130 (P0), R-89 (P0) | — | config.spec.ts |
| TC-F05 | R-90 (P1) | `tests/e2e/config` :: TCF05HotFieldsTest（4） | config.spec.ts |
| TC-F06 | R-91 (P1) | `tests/e2e/config` :: TCF06RestartFieldsTest（4） | config.spec.ts |
| TC-F07 | R-92 (P1) | `tests/e2e/config` :: TCF07ConfigValidationTest（3） | — |
| TC-F08 | R-93 (P1) | `tests/e2e/config` :: TCF08WhitelistNormalizationTest（2） | instances.spec.ts |
| TC-F09 | R-94 (P1) | `tests/e2e/config` :: TCF09CompressionLevelTest（1） | — |
| TC-F10 | R-96 (P1) | `tests/e2e/config` :: TCF10ExternalConfigEditBoundaryTest（3） | — |
| TC-F11 | R-98 (P1) | `tests/e2e/config` :: TCF11ConfigPersistenceTest（3） | — |
| TC-H01 | R-113 (P0) | `tests/e2e/auth` :: TCH01LogPersistenceTest（5） | — |
| TC-H02 | R-114 (P1) | `tests/e2e/auth` :: TCH02LogQueryTest（1） | — |
| TC-H03 | R-116 (P1) | `tests/e2e/auth` :: TCH03LogLevelHotTest（1） | — |
| TC-H04 | R-117 (P1) | `tests/e2e/auth` :: TCH04KeyEventsTest（1） | — |
| TC-I01 | R-118 (P0) | `tests/e2e/auth` :: TCI01AuditPersistenceTest（3） | — |
| TC-I02 | R-119 (P0) | `tests/e2e/auth` :: TCI02AuthAuditEventsTest（2） | — |
| TC-I03 | R-120 (P0), R-97 (P0) | `tests/e2e/auth` :: TCI03ConfigInstanceAuditTest（3） | — |
| TC-I04 | R-121 (P1) | `tests/e2e/auth` :: TCI04BansReloadAuditTest（1） | — |
| TC-I05 | R-122 (P1) | `tests/e2e/auth` :: TCI05AuditQueryTest（1） | — |
| TC-I06 | R-123 (P1) | `tests/e2e/auth` :: TCI06AuditTimingAndFailureTest（3） | — |
| TC-J01 | R-124 (P0) | `tests/e2e/ui` :: TCJ01StaticExportTest（3） | static.spec.ts |
| TC-J02 | R-125 (P0) | — | login.spec.ts |
| TC-J03 | R-126 (P1) | — | session.spec.ts |
| TC-J04 | R-127 (P0) | — | overview.spec.ts |
| TC-J05 | R-128 (P0) | — | instances.spec.ts |
| TC-J06 | R-129 (P1) | — | instances.spec.ts |
| TC-J07 | R-131 (P0) | — | metrics.spec.ts |
| TC-J08 | R-132 (P0) | — | logs.spec.ts |
| TC-J09 | R-133 (P0) | — | audit.spec.ts |
| TC-J10 | R-134 (P1) | — | bans.spec.ts |
| TC-J11 | R-135 (P1), R-159 (后续) | — | a11y.spec.ts, robustness.spec.ts, session.spec.ts |
| TC-J12 | R-136 (P0) | `tests/e2e/ui` :: TCJ12FrontendBuildDocsTest（2） | — |

## 3. Playwright spec ↔ TC 映射（`tests/e2e/ui/playwright/specs/`）

| spec | 用例数 | 覆盖 TC（文件头注释与 describe 标注） | 要点 |
|---|---:|---|---|
| `a11y.spec.ts` | 3 | TC-J11 | 登录页可访问名称、Tab 到用户名/密码/提交、密码框 Enter 提交成功；配置页 logLevel/metricsEnabled/adminPort 可访问名称、空格切换布尔、下拉选项；1366×768 与 1440×900 无横向溢出、关键按钮可见且在视口内可点（TC-J11、R-159 中文桌面边界）。 |
| `audit.spec.ts` | 3 | TC-J09 | 列齐全、默认倒序、5 类事件行与 API 一致、无编辑/删除控件；result=denied 仅 auth.login.blocked；action=instance.start 仅启动事件；关键字=实例 ID 仅相关行；详情展开/悬浮脱敏且无口令/令牌/私钥/会话/CSRF；新事件刷新可见；>1 页加载更多不重复（TC-J09）。 |
| `bans.spec.ts` | 3 | TC-J10 | 空态、bans.json 热加载说明与刷新按钮；1 次失败（计数中）与 5 次失败触发 1 分钟封禁（封禁中）两行与 API 一致；外部新增永久/已到期记录热加载出现，永久无倒计时、到期显示可尝试；外部删除后刷新消失（TC-J10）。 |
| `config.spec.ts` | 3 | TC-F04, TC-F05, TC-F06 | 15 可编辑 + 4 只读、中文标签/范围说明/当前值/热生效或重启生效徽标、只读无控件、无封禁开关；11 个热字段保存刷新回读与 API 一致且无待重启标记；越界值字段错误且不清空其他字段；adminPort/adminBind/tlsCertFile/tlsKeyFile 保存显示待重启提示、重启到新端口后值生效且徽标恢复（TC-F04、TC-F05、TC-F06）。 |
| `instances.spec.ts` | 6 | TC-F03, TC-F08, TC-J05, TC-J06 | 表格列与 15 字段中文表单/默认值/全字段提交与 API 一致/白名单文本域规范化；端口冲突中文错误不新增；非法端口/CIDR/压缩级别字段级错误且保留输入；运行中结构字段禁用或报"运行中不可修改结构字段"、热字段保存；运行中删除受限、停止后二次确认删除；改隧道端口后新端口监听旧端口拒连；在线客户端数 0↔1；令牌面板等宽显示/复制或降级提示/命令示例/重新生成确认→旧客户端退出码 2、新令牌连接、刷新保持、静态与审计无明文（TC-J05、TC-J06、TC-F03、TC-F08）。 |
| `login.spec.ts` | 4 | TC-A05, TC-B03, TC-J02 | 未登录访问管理路由显示登录页；label/密码框/默认口令扫描；空输入拦截不发请求；4 次错误剩余次数 4→1、第 5 次封禁倒计时提示、锁内正确口令仍拒绝；成功登录刷新保持、document.cookie 读不到会话、存储/DOM/console 无秘密（TC-J02、TC-B03、TC-A05）。 |
| `logs.spec.ts` | 4 | TC-J08 | 启动日志与列齐全/最新在上；登录失败后 warn 行含来源 IP 与失败语义且不含口令；level=error 只含 error 或空态；新日志自动刷新 ≤5s；关键字搜索/清空恢复/空态；实例筛选；>1 页"加载更多"追加更早日志不重复（TC-J08）。 |
| `metrics.spec.ts` | 3 | TC-J07 | 11 个分区标题与空态/刷新；真实流量（含 SSE）后请求数、IP TOP、路径 TOP、隧道/SSE/延迟/错误/运行时/存储与快照一致、人类可读单位；实例筛选只反映单实例并可切回全部；metricsEnabled=false 显示"指标已关闭"、恢复后重新显示；历史趋势切换与自动刷新（TC-J07）。 |
| `overview.spec.ts` | 3 | TC-C14, TC-J04 | 空态 0/0/0 与空态提示；真实实例+客户端+流量后总数/运行中/在线/端口/运行时长/请求数与 API 一致；行内停止/启动、强杀客户端在线数回落、端口占用启动中文错误；刷新按钮与 ≤5s 自动刷新（TC-J04、TC-C14 前端部分）。 |
| `robustness.spec.ts` | 5 | TC-J11 | 逐页记录请求：同源 /api/ 与 /_next/、无外域/无硬编码主机端口；localStorage/sessionStorage/IndexedDB/URL/DOM/console 无口令/会话/CSRF；清 Cookie 后自动跳登录并提示且无受保护数据；route.fulfill 500 与 route.abort 故障注入下可见中文错误+重试/刷新、解除后恢复（TC-J11）。 |
| `session.spec.ts` | 3 | TC-J03, TC-J11 | 7 个导航页面可达/当前项高亮（aria-current 或可见样式）/admin 与退出登录；logout POST 带 CSRF、旧 Cookie 401、后退/直达不显示数据；sessionTtlSeconds=10 过期后自动跳登录并提示、重登恢复（TC-J03、TC-J11）。 |
| `static.spec.ts` | 1 | TC-A05, TC-J01 | 仅 Rust 托管：未登录登录页可达；登录并逐页访问后所有资源同源加载成功、无外网/失败请求/4xx-5xx（排除预期 /api/auth/session 401）、样式表与脚本生效、_next/static 资源实际加载（TC-J01 浏览器 Network、TC-A05）。 |

## 4. 协作用例（qa-auth 协助面）

| TC | 需求 | 落点 | 说明 |
|---|---|---|---|
| TC-A05 | R-05 | `tests/e2e/ui/test_ui_static.py::TCJ01StaticExportTest`、`playwright/specs/static.spec.ts`、`login.spec.ts` | 静态导出产物、Rust 同源托管/SPA/MIME/缓存、无 Node 运行依赖、浏览器 Network 全同源无 404 |
| TC-A06 | R-12 | `tests/e2e/config/test_config_api.py::TCF01ConfigSurfaceTest`（+ `config.spec.ts` 只读 version 展示） | health.version 与 config readOnly.version 一致；配置页只读项展示版本号 |
| TC-C15 | R-48 | `tests/e2e/instances/test_instance_runtime.py::TCC15AdminAvailabilityTest` | 预置 desired running（含 1 个端口被占）重启后 ≤10s 可登录、列表 ≤2s、失败实例 stopped+lastError、其余自动恢复、无客户端时管理面全可用；数据面细节仍由 qa-proxy 主责复验 |
| TC-K07 | R-115/R-14 | `tests/e2e/security/test_secret_scan.py::TCK07SecretScanTest` | 真实 server+client(trace)+代理流量，注入 Authorization/Cookie/JSON body/query/错误口令/会话/CSRF/token 标记，扫描日志 API/文件、审计 API/文件、指标 API、数据目录、静态产物、客户端输出；允许位置仅 instances.json(token) 与 tls/self-signed.key(PRIVATE KEY) |

## 5. 运行方式（在 `D:\proxy\new` 下，PowerShell）

```powershell
# 0) 前置：构建服务端/客户端 + 前端静态导出；Playwright 套件首次安装依赖
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked
Push-Location web; npm ci; npm run build; Pop-Location
Push-Location tests\e2e\ui\playwright; npm ci; Pop-Location

# 1) Python E2E（按套件；runner 默认排除 ban_long）
python tests\common\runner.py --start-dir tests\e2e\auth --run-id qa-auth-auth
python tests\common\runner.py --start-dir tests\e2e\config --run-id qa-auth-config
python tests\common\runner.py --start-dir tests\e2e\instances --run-id qa-auth-instances
python tests\common\runner.py --start-dir tests\e2e\security --run-id qa-auth-security
python tests\common\runner.py --start-dir tests\e2e\ui --run-id qa-auth-ui-static
# 真实等待 60s 的封禁到期用例（串行/夜间/最终验收）
python tests\common\runner.py --start-dir tests\e2e\auth --tags ban_long --run-ban-long --run-id qa-auth-ban-long
# 元测试：覆盖映射 + Playwright spec 清单（不启动 server，可随时运行）
python tests\common\runner.py --tags meta --start-dir tests\e2e\auth --start-dir tests\e2e\ui --run-id qa-auth-meta

# 2) Playwright UI E2E（41 用例；默认 msedge 通道，可用 UI_CHANNEL=chromium 覆盖并安装 chromium）
Set-Location tests\e2e\ui\playwright; npx playwright test; Set-Location ..\..\..\..

# 3) 原生命令（无标签过滤）
python -m unittest discover -s tests\e2e\auth -p "test_*.py" -v
```

环境变量（tests/common/config.py）：`HTTPX_SERVER_BIN`、`HTTPX_CLIENT_BIN`、`HTTPX_WEB_OUT`、`HTTPX_ARTIFACTS_DIR`、`HTTPX_RUN_ID`、`HTTPX_RUN_BAN_LONG`、`HTTPX_DEFAULT_ADMIN_PORT`；Playwright 额外使用 `UI_CHANNEL`（默认 `msedge`）、`PLAYWRIGHT_JSON_OUTPUT`。

## 6. 耗时与环境约束（执行前须知）

- **真实等待 `ban_long`（2 个）**：`TCB08BanLongExpiryTest.test_real_60s_lock_expires_and_allows_login`、`TCB12RestartExpiryLongTest.test_ban_survives_restart_and_unlocks_at_locked_until`（各约 60–65s）；默认被 runner 排除，最终验收须 `--run-ban-long`。
- **会话 TTL 真实等待**（约 11–24s）：`TCB04…test_session_ttl_10_seconds_expires_and_relogin_recovers`、`TCF05…test_session_ttl_hot_applies_only_to_new_logins`、`session.spec.ts` 的过期用例（默认运行，请留足单用例超时：Playwright 全局 120s）。
- **双栈来源 IP**：所有封禁/审计/日志场景以通配地址启动 server（`--admin-bind` 省略 → `0.0.0.0` + `[::]`），被封 IP 固定 `127.0.0.1`，管理核对会话固定来自 `::1`（封禁仅失效本 IP 会话；本机已确认 `::1` 可用）。
- **真实客户端依赖**：部分用例（TC-C05 502、TC-C09、TC-C10、TC-C14、TC-F05 指标计数、TC-F08 行为、TC-F09、TC-H04、TC-K07 及 overview/instances/metrics.spec 等）调用 `harness.skip_if_missing_client` 或明确要求 `httpx-client.exe` 存在；缺失时按 harness 约定记 `SKIP(env)`，**SKIP 永远不算 PASS**，最终验收前必须构建 release 二进制。
- **前端导出依赖**：TC-J01/J12、TC-K07（静态产物扫描）、全部 Playwright spec 需要 `web/out/index.html` 与 `_next/static`；缺失会以明确断言失败而非 skip。Playwright 工程需先在 `tests/e2e/ui/playwright` 执行 `npm ci`，浏览器默认使用系统 Edge（`UI_CHANNEL=msedge`）。
- **Windows 共享读语义**：TC-A09 并发原子读用 `CreateFileW(FILE_SHARE_READ|WRITE|DELETE)` 读取 `bans.json`（普通 `open()` 不共享删除会阻塞 `os.replace`），这是"外部读者与原子写并发"的有效夹具；`icacls /deny Everyone:(W)` 用于不可写目录启动失败用例，测试 `finally`/`addCleanup` 恢复 ACL。**t113 实测补充**：对常驻写入句柄所在的审计/日志文件，`icacls /deny` 不会让已打开句柄的写入失败；审计/日志写失败用例改用 `qa_support.py` 的 `LockFileEx` 强制字节区间锁夹具（`test_audit_storage_failure_returns_500_and_never_claims_success`、`test_log_storage_write_failure_does_not_break_service` 等），实测 login/config/instance 返回 500 `INTERNAL_ERROR` 且无 Cookie、恢复后成功。另：本机 Windows 排除端口段 `9368–9467` 含默认 `adminPort=9443`（`WSAEACCES 10013`），TC-F02 零配置字面 9443 绑定改用等价夹具（`server.json` 预置 15 个默认值仅 `adminPort=<lease>`、无 CLI 端口覆盖；全新 dataDir 仅 `--admin-port` 覆盖仍断言 `values.adminPort==9443`），详见 `docs/reports/qa-auth-report.md` §7。
- **质量扫描**：`tests/acceptance/quality_scan.py --path tests/e2e/{auth,config,instances,ui,security}` → 0 findings（无 `self.skipTest`/`.only`/`.skip`/TODO/空测试）；此前 `test_unwritable_data_dir_fails_startup_with_clear_error` 的 `CONDITIONAL(ENV) skipTest` 已改为确定性 ACL 注入（`harness.deny_write` 失败则测试报错，不跳过）。
- **UI 定位说明**：编写时前端仅完成登录页/AppShell/总览占位（其余页面 WIP），spec 以可访问名称/中文文案正则为主、`[name="field"]`/`#field` 为回退（不依赖未冻结的 `data-testid`）。**t113（WP-QA-AUTH）已按最终页面真实 DOM 完成校准**（`helpers.ts` + 9 个 spec；以及 attempt 2 的 `config.spec.ts` 自动等待、`metrics.spec.ts` 按周期 `ips[]/paths[]` 口径、`test_ui_static.py` 逐路由导出文档、`test_ui_build_docs.py` 表格化文档正则，见 `docs/reports/qa-auth-report.md` §6）；断言口径保持来自 R/AC/契约，未删除用例、未新增 skip/only/fixme、未弱化 P0 断言。

## 7. 断言口径与证据

- 每个用例独立 `dataDir` + 动态端口（`HarnessCase` 自动清理 server/client/MockTarget）；不修改系统时钟、不自动重试状态变更请求；轮询用 `harness.poll_until/wait_until`（≤2s 语义统一给 ≤2s+1~2s 容差），仅 AC 明确要求的 60s 到期做真实等待。
- Python 用例在 `tests/artifacts/<run-id>/` 写证据；`test_coverage_map.py` 写 `qa-auth-coverage.json`；`TCK07SecretScanTest` 写 `secret-scan-evidence.json`（注入类别、扫描表面、允许位置、hits）。
- 执行报告映射：runner 记录 `TC_ID`/`REQUIREMENTS`/`tags`；`TC-J02…J11`、`TC-F03/F04` 等 UI 主责由 Playwright JSON（`tests/e2e/ui/playwright/test-results/results.json`）与 `run_profile.py --profile full/acceptance` 的 `playwright` 步骤产出，TSE 汇总时并入 `report.json`。
- t13 阶段（历史）只交付测试资产与自检证据：`compileall` 通过、`runner.py --list-tags` 发现 148 用例（当时；t113 校准后为 150）、元测试 2/2 PASS、`quality_scan` 0 findings、Playwright `--list` 41 用例 + `tsc --noEmit` 通过，**当时未执行需要 release 二进制的联调用例**。**t113（WP-QA-AUTH，2026-12-21）已在最终冻结 RC 上全量真实执行，结果见 §8 与 `docs/reports/qa-auth-report.md`（存在产品缺陷 D01–D05，旧 RC 未全部通过）。**

## 8. 最终 RC 实测执行结果（t113，2026-12-21）

- **被测冻结 RC**：release `httpx-server.exe` `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`（9,878,528B）、`httpx-client.exe` `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`（5,801,984B）；`web/out` 65 files / 1,087,962B（逐文件清单与 t111 冻结一致）；`origin` 前后 CLEAN `d64ae14…`；`Cargo.lock` `533503b7…`、`package-lock`（web `1f29a880…`、playwright `e2c2a8fe…`）未变。环境：Windows 11 10.0.26200 x64、Python 3.13.15、Node v24.13.0、npm 11.6.2、系统 Edge 159.0.4402.72（msedge 通道）、Playwright 1.66.1。
- **非 UI（`tests/artifacts/qa-auth-final-20261221-r2/`，4 份 `*-runner-results.json` + `*-runner.log`）**：auth **89**（81 PASS / 8 FAIL，含 `--run-ban-long` 真实 60s 用例 2 个实跑 PASS：68.73s、65.03s）、config **29**（28 PASS / 1 FAIL；run-id `…-config-retry`）、instances **18**（18 PASS）、security **8**（8 PASS）→ **合计 144：135 PASS / 9 FAIL / 0 SKIP**。P0 标签用例 88 个：84 PASS / 4 FAIL。
- **9 个非 UI FAIL 全部归因真实产品缺陷**：D01（4）：TC-H01 `test_startup_logs_fields_file_and_order_after_fresh_start`（module `httpx_server::bootstrap`）、TC-H01 `test_failed_login_produces_auth_log_with_source_ip`（无 auth 日志）、TC-H03 `test_debug_log_level_emits_debug_entries`（无 debug 条目）、TC-H04 `test_key_events_and_access_log_are_recorded`（access 日志结构化字段未入 `/api/logs`）；D02（1）：TC-I03 `test_patch_token_emits_update_and_rotate_audits_without_plaintext`；D03（1）：TC-I03 `test_failed_start_is_audited_with_error_code_and_success_after_release`；D04（2）：TC-I05 `test_pagination_filters_validation_and_default_limit`、TC-H02 `test_pagination_and_filters`；D05（1）：TC-F05 `test_metrics_interval_hot_and_enabled_disable_resume`（`metricsIntervalSeconds` 1→3 在 3.0s 轮询内未反映，契约 ≤2s）。
- **Playwright UI（r3 最终全量，`tests/artifacts/qa-auth-final-20261221-r3/`）**：`npm ci` exit 0（package-lock 未变）、`npm run typecheck` exit 0；`npx playwright test`（系统 Edge，workers=1、retries=0）**41 例：40 PASS / 1 FAIL / 0 SKIP / 0 flaky**（JSON `expected 40 / unexpected 1 / skipped 0 / flaky 0`，`duration 467.96s`，命令 exit 1）。唯一 FAIL：`logs.spec.ts:81` TC-J08「触发登录失败后刷新出现含来源 IP 与失败语义的 warn 行…」→ `timed out after 10000ms waiting for failed-login warn row visible` = **D01**（失败证据 `r3/ui-failures-r3-final/logs-TC-J08…/{error-context.md,test-failed-1.png,trace.zip}`）。其余 11 个 spec（a11y 3、audit 3、bans 3、config 3、instances 6、login 4、logs 3/4、metrics 3、overview 3、robustness 5、session 3、static 1）全部通过：含登录错误/封禁提示、导航/退出/会话过期、总览、实例表单/启停/删除/令牌轮换（旧客户端 exit 2、新令牌 connectedClients=1）、配置热字段/重启生效、指标（SSE、实例筛选、关闭/恢复、历史趋势）、日志页其余用例、审计、封禁记录、深链刷新、同源/无外链/无敏感存储。
- **r2 UI 全量首跑（历史，`r2/playwright-results.json`）**：41 例 38 PASS / 3 FAIL（812.55s）：① logs TC-J08 = D01；② `config.spec.ts:182` TC-F04 `no editable control found for config field adminPort`（reload 后 QA 辅助函数未等待客户端组件挂载的时序竞态；失败快照已显示控件/待重启提示）；③ `metrics.spec.ts:49` TC-J07 等待路径 TOP 含 `/a|/b|/ok|/sse` 超时（快照显示总数 5、IP TOP 127.0.0.1、路径 TOP 仅 `/json` 并标「沿用上一周期数据」；`ips[]/paths[]` 按周期重置/沿用最近非空周期是 `api-contract` §4.11 / R-105 契约）。②③ 为 QA 自有测试时序/口径问题，非产品缺陷：attempt 2 校准 `config.spec.ts`（`configControl` 有界自动等待）、`metrics.spec.ts`（接受 `/json` 为真实请求的规范化路径，仍校验 totals==API、IP TOP、路径 TOP 非空）后，定向复跑 config+metrics **6/6 PASS**（63.9s，exit 0），r3 全量 config 3/3、metrics 3/3。r2 的 3 个失败目录与 r3 的 1 个失败目录均原样保留（`r2/ui-failures-r2-final/`、`r3/ui-failures-r3-final/`，含 `SHA256SUMS.txt`）。
- **QA 静态 UI Python + 元测试（attempt 2 补跑，`r3/`）**：`ui-runner-results.json` 首跑 6 例 **4 PASS / 2 FAIL**（t13 旧期望：TC-J12 文档正则不认 Markdown 表格、TC-J01 误要求 `/instances` 等已导出路由返回 `index.html`）；校准 `test_ui_static.py`（按 architecture §6.2 / api-contract §4.11 真实文件优先：各路由=对应 `out/<route>.html` 逐字节 + `no-cache`；未知路由 SPA 回退 `index.html`）与 `test_ui_build_docs.py`（表格/大小写容忍正则；删除超出契约的“文档不得含默认口令”断言——R-13 默认首登凭据公开、AC-14.1 明文豁免说明文档；源码/导出扫描仍执行）后：`ui-rerun-runner-results.json` 5 PASS / 1 FAIL（文档口令断言），`ui-rerun2-runner-results.json` **6 PASS / 0 FAIL**（exit 0）。`meta-runner-results.json` **2 PASS / 0 FAIL**（`qa-auth-coverage.json` 刷新：62 主责 TC、4 协作用例、57 类、150 方法）。
- **合并 TC/R（r2 非 UI + r3 UI 最终全量/静态/元测试；`r3/analysis/tc-matrix.md`、`r-matrix.md`、`merged-summary.json`）**：62 个主责 TC → **54 PASS / 8 FAIL**（FAIL：TC-F05、TC-H01、TC-H02、TC-H03、TC-H04、TC-I03、TC-I05、TC-J08）；78 个 R → **69 PASS / 9 FAIL**（FAIL：R-90、R-97、R-113、R-114、R-116、R-117、R-120、R-122、R-132）；额外非主责执行项 QA-COVERAGE、UI-INVENTORY、SEC-ADMIN（6 例）、TC-C15（协作）、TC-K07（协作 2 例）均 PASS。非 UI 单口径：50 个 TC 中 43 全过，60 个 R 中 52 全过。
- **产品缺陷（PM 已核对 requirements/api-contract/config 后确认为真实缺陷并建修复；旧冻结 RC 未包含修复）**：
  - **D01｜高｜日志子系统**（P0 R-113/R-117、P1 R-116、UI P0 R-132；api-contract §4.9 / config §7.1）：module 非固定集合（`httpx_server::bootstrap`/`proxy`）、access 日志丢结构化字段（无 method/path/status/bytes/client_ip）、认证事件日志全缺（成功/失败/封禁/登出）、debug 级别无条目；非 UI 4 FAIL + Playwright TC-J08 1 FAIL。修复 t119（debug）；SE t120 评审新增 F-120-01（stdout 模块/格式不一致）、F-120-02（实例失败日志缺 errorCode/field/reason）；t121 in_progress。
  - **D02｜中高｜PATCH `/api/instances/{id}` 改 tunnelToken 审计**（P0 R-120/R-97）：实际仅 1 条 `instance.update` 且 `tunnelToken:"***"`；契约要求 `tunnelToken:"changed"` 并另记 `instance.token.rotate {"rotated":true}`。TC-I03 1 FAIL。t119 已修，SE t120 判 D02 closed；未在冻结 RC。
  - **D03｜中｜start 失败审计 detail 缺可读 reason**（P0 R-120/R-97）：detail 仅 `{errorCode:"PORT_IN_USE", field:"tunnelPort", name:…}`。TC-I03 1 FAIL。t128 pending。
  - **D04｜中｜`/api/audit` 与 `/api/logs` 的 `from/to` 非闭区间**（P1 R-122/R-114）：`[ts, ts]` 不包含 ts 等于边界的条目，返回空。TC-I05、TC-H02 各 1 FAIL。t128 pending。
  - **D05｜中｜`metricsIntervalSeconds` 热变更 >2s**（P1 R-90）：PATCH 1→3 在测试 3.0s 轮询内 `snapshot.intervalSeconds` 未变为 3（前轮观测约 3.07s）。TC-F05 1 FAIL。t128 pending。
- **清理/origin**：attempt 2 于 19:53 终止 7 个 QA 历史残留进程（18:56 config 首尝中断遗留 4 个 server + 17:16 早期调查 2 server + 1 client；均指向本任务 artifacts；记录 `r2/analysis/cleanup-httpx-leftovers.txt`）并复核端口释放；r3 运行后 `httpx` 进程 0、Playwright 自启 Edge/node 进程 0（系统原有用户 Edge 未触碰）；RC/锁文件哈希、`web/out` 65 files/1,087,962B、origin CLEAN/HEAD 运行前后一致（`r2/analysis/env-rc-before.txt`、`r3/analysis/final-verification.txt`）。证据总索引见 `docs/reports/qa-auth-report.md` §9。
- **阶段结论**：冻结 RC **未全部通过**（D01–D05 真实产品缺陷；其中 D01/D02/D03 影响 P0 需求）；不宣称全通过、不宣称最终验收通过。修复并重建新 RC 后需复测受影响用例（至少 TC-H01/H02/H03/H04/I03/I05/F05/J08 及 TSE 汇总所需全量）并更新报告。完整报告：`docs/reports/qa-auth-report.md`。

## 9. C1 修复后新最终 RC（R2）全量复测（t148，2026-12-22；§8 为 t113 旧 RC 历史记录，未改写）

- **被测新最终 RC（R2，t146 重建 / t147 冻结）**：release `httpx-server.exe` `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`（10,036,736 B / 2026-12-22 01:05:31.305 +08，与 t136 相同未重编）、`httpx-client.exe` `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`（5,807,104 B / 02:23:51.343，含 QA-AUTH-C1 修复；旧 R1 `1dd2ce4a…`/5,802,496 B 已替换）；`web/out` 65 files / 1,087,962 B（aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`）；`origin` CLEAN `d64ae14ab4fcba4422797012d37c149a50881614`；运行前（02:45:22）后（03:15:52 / 03:23:39）哈希/mtime 一致。环境：Windows 11 10.0.26200 x64、Python 3.13.15、Node v24.13.0、npm 11.6.2、系统 Edge 159.0.4402.72（msedge）、Playwright 1.66.1、TypeScript 5.9.3。新 run-id：`qa-auth-final-r2-20261222`（证据 `tests/artifacts/qa-auth-final-r2-20261222/`，不覆盖旧 r2/r3/R1 目录）。
- **非 UI（4 套件，串行独占；逐用例证据 `qa-auth-final-r2-20261222-{auth,config,instances,security}/`）**：auth **89/89 PASS**（`--run-ban-long`；runner 530.77 s；真实 60s 用例 `test_real_60s_lock_expires_and_allows_login` 64.52 s、`test_ban_survives_restart_and_unlocks_at_locked_until` 64.99 s 实跑 PASS）→ config **29/29 PASS**（133.67 s）→ instances **18/18 PASS**（64.64 s）→ security **8/8 PASS**（30.96 s；含 `TCK07SecretScanTest.test_secret_markers_never_appear_on_any_surface` 10.79 s PASS）。合计 **144/144 PASS、0 FAIL、0 ERROR、0 SKIP**；p0 88/88、p1 56/56；runner exit 全 0、notices/excluded 全空。
- **UI**：静态 Python **6/6 PASS**（`…-ui`，7.59 s，exit 0）；元测试 **2/2 PASS**（`…-meta`，1.30 s；重生成 `qa-auth-coverage.json` 与旧 r3 逐项相同：62 主责 TC、4 协作、57 类）；**Playwright 全量 41/41 PASS**（`…-20261222/playwright-results.json`：expected 41 / unexpected 0 / skipped 0 / flaky 0 / errors []，exit 0，墙钟 297.63 s、JSON duration 295,747.199 ms，03:18:32–03:23:30，12 specs，系统 Edge，workers 1，retries 0；`logs.spec.ts` 4/4 PASS）。
- **合并**（`qa-auth-final-r2-20261222/analysis/{tc-matrix.md,r-matrix.md,merged-summary.json}`）：主责 **62 TC 全部 PASS**；出现需求 **78 R 全部 PASS**；额外非主责执行项 QA-COVERAGE（2 例）、UI-INVENTORY（2 例）、SEC-ADMIN（6 例）、TC-C15（1 例）、TC-K07（2 例）全部 PASS。
- **旧失败/缺陷消除**：t113 旧 RC 的 D01（4 非 UI + `logs.spec` TC-J08）、D02、D03、D04（×2）、D05 共 9+1 失败在 R2 全部 PASS；R1 旧最终 RC 发现的产品缺陷 **QA-AUTH-C1**（client `--token <TOKEN>` 拒绝 `-` 开头的合法 43 字符 base64url 令牌）已在 R2 修复：security 8/8，且 QA 专项真机验证 `analysis/c1-leading-hyphen-token-verify.py` PASS（真实 R2 server + PATCH `tunnelToken=-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA` + 真实 R2 client `--token -Cfn9umm…` 空格形式 → `connectedClients=1` 0.157 s → 代理 `GET /ok` 200 `0123456789`；负向 `--token --target x` exit 4）。
- **QA 自有校准（不弱化/不跳过）**：
  - `tests/e2e/auth/test_logs.py`（t138 期间校准，保留；`7441A2CA03F72834EBF27AB1113831D71EE0CD725D205C9565A870C72419FC4C` / 40,584 B）：日志文本 = `message` + 全部非核心标量结构化字段；新增 `version=0.1.0` / `data_dir` / `static_dir` / `admin_port` / `local_addr`（就绪条目）字段级 pin（F-122-01 三通道契约）。原断言全保留。
  - `tests/e2e/ui/playwright/specs/logs.spec.ts`（最终 `007B13BE92594E5BB9E08B42F7D2ECC35E476D61BC82BB0A4E0A775D34D22785` / 22,648 B；HEAD 原件 `75B4B6AE…`/13,672 B；diff +65/−18，未提交，完整 diff `qa-auth-final-r2-20261222/analysis/logs.spec.ts.diff`）：① level 筛选按真实 `<select id="logs-level">` 选项 `error（错误）及以上` 选择（原 `/^(error|错误)$/i` 选不中）并 pin 值=`error`；② 关键字 `bootstrap`（旧 buggy 模块）→ `startup`（最终固定模块），保留仅匹配行/清空恢复/空态/实例筛选，并新增启动/就绪行、API 结构化字段 pin（启动/就绪 version/data_dir/static_dir/admin_bind/admin_port；就绪+监听 local_addr；TLS `configured_cert/key`）；③ 翻页：新增静默总数 `stableLogTotal()` 快照 + 按产品可见内容键（`logItemKey` 同构的 `visibleLogKey`）比较 UI 行数。**QA-AUTH-C2**：两条同毫秒 IPv4/IPv6 监听启动日志（`管理入口 HTTPS 监听已绑定`，仅不展示的 `local_addr` 不同）在日志表按可见内容键折叠为 1 行（API raw 5→UI 4；raw 78→UI 77；若监听日志相差 1 ms 则不折叠 5/5、78/78），**PM 裁定 accepted/deferred low observation（非阻塞、不改产品、不重建 R2）**，授权按 `UI rows == distinct visible content-key count` 校准期望计数（同时记录 raw/distinct；`docs/reviews/qa-auth-c2-logs-dedupe-pm-ruling.md`）。校准过程历史（`logs-calibcheck{,2,3,4}`、`playwright-r0-pre-c2-*` 39/41、`playwright-r1-pre-comment-clarification-*` 41/41）原样保留。断言未删除/未跳过，核心断言保留并新增。
- **环境限制（同旧报告，如实延续）**：Windows 排除端口段 9368–9467 含默认 9443 → TC-F02 用 `server.json` 预置 15 默认值仅 `adminPort=<leased>`、无 CLI 覆盖的等价夹具（字面 9443 真实绑定未在本机执行）；审计/日志写失败注入用 `LockFileEx` 字节区间锁；端口占位双栈夹具；仅系统 Edge 159、1366×768（a11y 另 1440×900）、zh-CN、自签 CA + `ignoreHTTPSErrors`；未测 Chrome/Firefox/移动端/公网 CA；`retries: 0`、workers 1。security 本轮随机令牌以 `ca` 开头，C1 由专项真机验证确定性覆盖（§5.2 报告）。运行期间 qa-proxy2（t149）全程让行无并发；`new/` HEAD 由 `ec28a242` 前移至 `91db0351`（他人提交 `1a69d19`/`91db035`，仅把运行前已就绪工作区内容入库；release 哈希/mtime 未变）。无未解决产品缺陷。
- **清理/交付卫生**：自制进程 0（httpx server/client 0、自启 msedge/node 0、4 个后台 job 全部 completed；用户原有 Edge root 2832 未触碰）；`origin` CLEAN；未改生产 `crates/**`/`web/**`/`scripts/**`/根 `Cargo.*`/`tests/common`/`tests/fixtures`/`tests/acceptance`/契约/`origin`/`target/release`；写范围：`tests/artifacts/qa-auth-final-r2-20261222/**`、兄弟 `…-logs-calibcheck{,2,3,4}/`、`tests/e2e/ui/playwright/specs/logs.spec.ts`、`docs/reports/qa-auth-final-r2-retest-report.md`、本文件 §9 追加。证据清单 `qa-auth-final-r2-20261222/analysis/evidence-sha256.txt`。
- **阶段结论**：C1 修复后新最终 RC（R2）上 WP-QA-AUTH 全量复测 **全部通过**（非 UI 144/144；静态 6/6；元 2/2；Playwright 41/41；62/62 主责 TC、78/78 R），D01–D05 与 C1 全部消除；QA-AUTH-C2 为 PM 接受的 low observation（非阻塞）。详细见 `docs/reports/qa-auth-final-r2-retest-report.md`。
