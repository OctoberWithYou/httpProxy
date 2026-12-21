# TSE 最终验证记录 — WP-08 `httpx-server` 基础（重验）+ WP-09 认证/会话/CSRF/封禁/审计（合并树，签 2）

| 项 | 内容 |
|---|---|
| 被验证对象 | **合并树 `httpx-server`**（`crates/httpx-server/**` 31 文件）：**WP-08** 基础（CLI/bootstrap、管理 TLS、静态/RSC 托管、日志脱敏、metrics、优雅关闭）+ **WP-09** 认证/会话/CSRF、登录递增封禁与 `bans.json` 热加载、审计存储（owner：backend-control） |
| 验证性质 | **WP-08 重验（弥补 t83 因 t75 并发写入漂移 failed；t83 历史不改写）+ WP-09 TSE 签 2**；同一冻结合并树、同一 exe；**PM 最终签署（签 3）approved（2026-12-21 11:32 +08:00）——WP-08、WP-09 均三签齐全、Gate PASSED**；TSE 未代签 SE/PM |
| 轨迹 | WP-08：t71→t74→t76→t77 round2 pass→t83 failed（验证期间 t75 漂移）→ WP-09：t75 实现→t86 首轮 F-01 high/F-02 medium/F-03 low→t87 修复→**t88 round2 pass（SE 签 1；F-01/F-02/F-03 closed；无新 findings/回归）**→ **t93 本记录（合并树 TSE 最终验证）**→ **PM 最终签署（签 3，approved；2026-12-21 11:32 +08:00）**；WP-08 原 SE t77 pass 仅对 t77 快照有效，本重验在 t88 已审合并树重新取证 |
| SE 前置 | WP-09 [`wp09-httpx-server-r2.md`](wp09-httpx-server-r2.md)（mtime 11:12:15）：**verdict=pass**；t86 F-01 high/F-02 medium/F-03 low 全部 closed；SE 独立复跑 69 passed（lib 67 + cli_contract 2）、build exe 13,415,936B、check/clippy/doc/fmt --all exit 0；WP-08 原 [`wp08-httpx-server-r2.md`](wp08-httpx-server-r2.md) pass（t77 快照，仅历史范围） |
| **快照冻结（31 文件）** | 初始 11:16:57 自采 `crates/httpx-server/**` 全量：**31 个文件**全部记录 SHA-256/大小/mtime/行数（`evidence/t93-wp08-wp09/snapshot-sha256.txt`、`post-snapshot.txt`）。四份 t87 修复文件与 t88 记录逐项一致：`src/audit.rs` **47,589 B `9995321a4941c286…`**（mtime 11:02:11，1,206 行）、`src/bootstrap.rs` **35,395 B `70f21378b21cbcd2…`**（11:01:01，828 行）、`src/admin/handlers/auth.rs` **53,307 B `fcf49d2d7f0a8e6b…`**（11:05:37，1,402 行）、`src/auth/login_guard.rs` **43,346 B `26fefb1226105ecd…`**（11:01:00，966 行）。其余 27 文件（含 `Cargo.toml` 1,750B/`06ab85a44a52…`、`src/auth/{password,session,bans_file}.rs`、`admin/{middleware,router,static_files,security_headers}.rs`、WP-08 既有模块、`tests/cli_contract.rs` 等）全部记录在 snapshot，**全部 mtime ≤11:05:37 早于 t88 记录 mtime 11:12:15（无 t88 后未复审改动）**。**初始 11:16:57、最终 11:26:06、写文档后复核均为 31/31 未变**（changed=[] missing=[]；最终见 `post-snapshot.txt`/`final-check-after-docs.txt`） |
| 清单/锁/二进制 | 根 `Cargo.toml` 4,757 B/`1918f5735c845693…`（22:40:03）未变；根 `Cargo.lock` **56,635 B/239 包/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`**（mtime 10:45:18，与 t88 一致；含 httpx-client / WP-09 server 依赖边，cargo 自动解析，非手改）；`crates/httpx-server/Cargo.toml` 1,750 B/`06ab85a44a5237f2…` 未变；**`target\debug\httpx-server.exe` 13,415,936 B、mtime 11:05:54、sha256 `795155a7d3ccd17b8397b335387e7f4084c2fd1ced35f494700c290059b52848`**（TSE build 缓存命中后不变；WP-08 回归与 WP-09 E2E 脚本均固定该 EXE 路径，记录其 hash 前后一致，E2E 使用该二进制） |
| `origin` / 写入 | `origin` 前后 status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt`/`origin-after.txt`）；验证窗口内 TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t93-wp08-wp09/**` 含 evidence-only E2E 脚本/临时 TLS 证书/临时 dataDir）；未改 `crates/**`、根 Cargo.toml/Cargo.lock、web、scripts、tests、产品配置、origin；未改写 t83/t86 记录 |
| 证据目录 | [`evidence/t93-wp08-wp09/`](evidence/t93-wp08-wp09/)：`snapshot-sha256.txt`、`post-snapshot.txt`、`context-at-start.txt`、`context-at-end.txt`、`results.txt`、`01-test.*`、`02-build.*`、`03-check-all-targets.*`、`04-fmt-all.*`、`05-clippy.*`、`06-doc.*`、`07-tree-normal.stdout.log`、`analysis.txt`、`source-read-01-auth-handlers.txt`、`source-read-02-bans-failures.txt`、`source-read-03-failure-response.txt`、`source-read-04-audit-query-reload.txt`、`send_ctrl_c.py`、`e2e/run_wp08_regression.py`、`e2e-wp08-run.txt`、`wp08-regression-results.json`、`e2e/wp09_e2e.py`、`e2e-wp09-run.txt`、`wp09-e2e-results.json`、`tmp-wp08-regression/**`、`tmp-wp09/**`（含 `data/audit/audit.jsonl`、`data/bans.json`、`data/logs/server.log`、`stdout-run1/2.log` 等）、`final-check.txt`、`final-check-after-docs.txt`、`origin-before/after.txt` |

## 0. 结论一览（同一冻结合并树）

| 项 | TSE 结论 | 依据 |
|---|---|---|
| **WP-08 `httpx-server` 基础（重验，签 2）** | **passed（合并树重验通过）** | 31/31 快照冻结未变；独立复跑 **69 passed**（lib 67 + cli_contract 2）、build/check/fmt --all/clippy/doc/tree exit 0；真实合并 exe WP-08 回归 E2E **53/53 PASS**（health/安全头/无 CORS、双栈、真实静态/RSC/缺失 RSC 404、缓存/MIME、HEAD/405、未知 API 404、7 种穿越 400、明文 TLS 拒绝、dataDir 产物、慢 TLS/慢头约 10s、256 连接上限、真实 CTRL_C_EVENT 优雅关闭+在途 229,533B 响应完整+最终 metrics 快照/日志 flush/端口释放/无残留）。**弥补 t83 因并发漂移 failed 的验证；t83 历史记录不改写** |
| **WP-09 认证/会话/CSRF/封禁/审计（签 2）** | **passed** | 同一冻结快照；69 tests（含 t87 4 项新测试与全部 WP-09 测试）实跑通过；真实进程 WP-09 E2E **36/36 PASS**：F-01 seeded 过期 id1→启动首清→login/logout 落盘 id2/id3→重启续接 id4/id5（无 id1）；F-02 审计写失败分支单测+代码、真实触发封禁后旧 Cookie 三端点全 401+bans.json 持久化；F-03 脱敏单测+代码；健康/登录/会话/CSRF/logout/audit/bans/递增封禁 5→60s、9→10→600s、14→15 永久（通过持久化未锁记录驱动真实边界）/成功清零/400 不计数不审计/外部热加载 Loaded-Invalid-Deleted 与遗留会话失效/XFF 伪造不绕过/重启旧会话失效/敏感信息不泄漏全部取证；无阻断/高/中 findings |
| PM 最终签署（签 3） | **approved（签 3；2026-12-21 11:32 +08:00）** | PM 独立只读复核 31/31 文件哈希/大小一致、清单无多缺，根 Cargo.toml/Cargo.lock、exe 与 origin 一致（见 §7）；据 t88 + 本记录完成 WP-08 重验与 WP-09 最终签署；**WP-08、WP-09 均三签齐全、Gate PASSED**；TSE 未代签 SE/PM |
| 范围 | **仅 WP-08 + WP-09 合并 server 基础/认证域** | WP-10 真实 PATCH 配置热更新、WP-11 完整代理/隧道/实例 REST 尚未实现，未验证；不宣称完整端到端产品验收（见 §5） |

## 1. 独立工具链（`D:\proxy\new`；`evidence/t93-wp08-wp09/`，`results.txt`）

| 序 | 命令 | 退出码 | 实测结果 |
|---|---|---|---|
| 01 | `scripts\cargo.ps1 test -p httpx-server` | **0** | 17.9s（Finished test 0.56s 缓存命中）；unittests src\lib.rs **67 passed** + src\main.rs 0 + tests\cli_contract.rs **2 passed** + Doc-tests 0 = **69 passed, 0 failed, 0 ignored**；无 warning/error。**t87 4 项新测试实跑 ok**：`audit::tests::cleanup_reopens_file_handle_so_appends_persist_across_rounds_and_restart`、`audit::tests::cleanup_reopen_failure_is_explicit_keeps_state_consistent_and_recovers_next_append`、`admin::handlers::auth::tests::startup_cleanup_then_login_writes_success_audit_to_disk_and_survives_restart`、`admin::handlers::auth::tests::triggered_ban_audit_write_failure_returns_500_but_invalidates_sessions_and_persists_ban`；另含 `auth::login_guard::tests::escalating_failures_60s_600s_permanent_locks_do_not_count_and_success_clears`、`failed_and_locked_logins_return_401_429_with_audit_retry_after_and_session_invalidation`、`watcher_applies_external_edit_audits_and_handles_deletion`、`startup_handles_missing_and_invalid_files_and_watcher_reloads_repairs_and_deletion`、`successful_login_clears_existing_record_and_persists`、`detail_sanitization_redacts_secrets_and_keeps_allowed_paths`、logging 整行脱敏/捕获测试等全部通过（完整名单见 `01-test.stdout.log`/`analysis.txt`） |
| 02 | `scripts\cargo.ps1 build -p httpx-server` | **0** | 1.1s（Finished dev 0.46s 缓存命中）；exe **13,415,936 B / mtime 11:05:54 / sha256 `795155a7…`**，与构建前一致（未重链） |
| 03 | `scripts\cargo.ps1 check -p httpx-server --all-targets` | **0** | 1.2s（Finished dev 0.54s）；无 warning/error |
| 04 | `scripts\cargo.ps1 fmt --all -- --check` | **0** | 1.9s；全工作区无 diff |
| 05 | `scripts\cargo.ps1 clippy -p httpx-server --all-targets -- -D warnings` | **0** | 1.3s；0 warning/0 error |
| 06 | `RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps -p httpx-server` | **0** | 1.2s；Generated `target\doc\httpx_server\index.html`；无 warning/error |
| 07 | `scripts\cargo.ps1 tree -p httpx-server -e normal --prefix none` | **0** | 0.8s；**324 行**；reqwest 0、aws-lc 0、openssl 0、native-tls 0；schannel 1 仅经 rustls-native-certs→httpx-tls；ring/rustls-webpki 为 rustls 依赖；无 httpx-proxy/httpx-client |

## 2. WP-08 重验：真实合并 exe 回归 E2E（53/53 PASS）

命令：`python docs\reviews\evidence\t93-wp08-wp09\e2e\run_wp08_regression.py`（由 t83 的 WP-08 E2E 脚本适配路径；exe 固定 `target\debug\httpx-server.exe` sha256 `795155a7…`）；**exit 0、16s、total=53 passed=53 failed=0**（`wp08-regression-results.json`、`e2e-wp08-run.txt`、`tmp-wp08-regression/**`）。

- **HTTPS 健康/安全头/CORS**：`/api/health` 200 body `{"status":"ok","version":"0.1.0"}`；`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`；带 `Origin: https://evil.example` 无任何 `access-control-*`；OPTIONS/POST `/api/health` 405 无 CORS。
- **双栈**：`--admin-bind 0.0.0.0` 日志绑定 `0.0.0.0:<port>` 与 `[::]:<port>`、无 IPv6 降级告警；`https://[::1]:<port>/api/health` 通过（200）；IPv4 health 200。
- **真实 `web/out` 静态/RSC/缓存/方法**：`/` 9,342B、`/instances` 10,102B、`/logs` 9,844B、`/config` 9,848B、`/metrics` 10,098B、`/instances.html` 10,102B 与磁盘逐字节一致（text/html、path.html/SPA 回退 `no-cache`、安全头齐）；RSC 嵌套 `/instances/__next.!KGFwcCk.instances.__PAGE__.txt`=5,526B、根 `/__next.!KGFwcCk.__PAGE__.txt`=5,154B、`/instances/__next._tree.txt`=318B 均精确 200；3 个缺失 RSC 路径均 404 text/plain 22B「静态资源不存在」且不等于 index；资产 `/_next/static/chunks/1w998bag4a2ul.js` 229,533B 精确 200 + `Cache-Control: public, max-age=31536000, immutable` + text/javascript；HEAD `/` 200 空体 `Content-Length: 9342`；POST `/` 405 `Allow: GET, HEAD`；GET `/api/unknown` 404 JSON NOT_FOUND 不落 index。
- **穿越/明文**：`/../Cargo.toml`、`/%2e%2e/Cargo.toml`、`/..%2fCargo.toml`、`/..%5cCargo.toml`、`/%2e%2e%5cCargo.toml`、`/C:%5cWindows/win.ini`、`/%00` **7/7 均 400** 无 `[workspace]`/`[fonts]` 泄漏、安全头保留；明文 HTTP 到 TLS 端口仅回 7 字节 TLS alert `15030300020232` 后关闭，无 HTTP 响应字节。
- **dataDir 产物**：`server.json`（adminBind 0.0.0.0/adminPort 9443/logLevel info/logRetentionDays 7/metricsEnabled true/sessionTtlSeconds 43200）、`tls/self-signed.crt` 560B PEM、`tls/self-signed.key` 246B EC PEM、`logs/server.log` 5 行/610B（启动与就绪）、`metrics/metrics.db` 4,096B、`audit/audit.jsonl`（存在）、`bans.json`（存在）。
- **慢 TLS/慢头默认约 10s**：半包 ClientHello **9.996s** 关闭（bytes=0）、未完成 HTTP 头 **10.004s** 关闭（bytes=0）；期间正常 health 两次 200（10.2ms/11.6ms）；关闭后 health 200。
- **256 连接上限**：256 个空闲 TCP 占满后第 257 个 HTTPS 请求被 `ConnectionResetError(10054)` 立即拒绝；关闭 1 个后 health 200；全关后 200；日志 `WARN ... max_connections=256`。
- **真实 Windows `CTRL_C_EVENT` 优雅关闭**（`send_ctrl_c.py` console attach helper，非 Force）：helper rc=0；日志「收到退出信号，开始优雅关闭」→「httpx-server 已关闭」；退出码 **0**、信号→退出 **0.883s**；信号前发起 229,533B JS 响应（SO_RCVBUF=4096、信号前不读、信号后 0.35s 再读）→信号后完整 HTTP 200 且逐字节一致；`metrics.db` 4,096B/`1826b4fb…`→**49,152B/`7da0ef77…`**；`logs/server.log` 763B/`92ea0189…`→**1,018B/`d034cccb…`**，末三条 JSONL 完整；端口释放可重绑；`tasklist` 无残留 PID；stderr 0B。
- 日志脱敏：WP-08 整行脱敏由 69 tests 内的 `logging::subscriber::tests::{redacting_line_writer_buffers_full_lines_so_split_writes_cannot_bypass, stdout_capture_redacts_secrets_for_build_subscriber_and_keeps_plain_text, init_logging_with_writer_redacts_global_stdout_secrets}`、`logging::redact::tests::*` 与红线代码覆盖；真机未注入秘密字符串（O-2）。

## 3. WP-09 E2E：真实进程全链路（36/36 PASS；`wp09_e2e.py`、`wp09-e2e-results.json`、`e2e-wp09-run.txt`）

命令：`python docs\reviews\evidence\t93-wp08-wp09\e2e\wp09_e2e.py`；最终 **exit 0、19.5s、total=36 passed=36 failed=0**；exe 同上（13,415,936B/`795155a7…`）；临时 dataDir `tmp-wp09/data`，端口 10785 一轮后同 dataDir 重启（run1 pid 30264/33204 等、run2 pid 33752/25400 等见结果 JSON）；每轮均真实 Ctrl+C helper 退出 0（run1 0.426s、run2 0.431s，`tasklist` 无残留）。**harness 仅调整自身断言 2 轮**（首次 31/36→35/36→36/36）：审计失败 detail 的 `banStage` 实际值为 `1m`/`10m`（API bans 视图 `stage` 才是 `ban_1m`/`ban_10m`）、`/api/audit` 默认按 `(ts,id)` 倒序（最新在前）、CSRF 依契约本应出现在 login/session 成功响应体（不得出现在日志/审计/错误体）；均为 TSE 断言口径修正，非产品缺陷。

### 3.1 F-01（high，原 t86）真实进程证据 — closed

- **预置过期事件**：启动前写 `data/audit/audit.jsonl` 单条 id=1，ts=`2026-09-12T03:23:17.000Z`（100 天前，默认 `auditRetentionDays=90`）；启动真实 exe 后直接读盘 **0 条事件**（旧 id1 已由启动首清删除），`bans.json` 自动生成为规范空（version 1/records[]/updatedAt）。
- **首轮**：登录1（admin/默认密码，来自 127.0.0.1）→200；直接读盘仅 `id=2, action=auth.login.success, actor=admin, sourceIp=127.0.0.1, target=auth, result=success, detail={"username":"admin"}, ts=2026-12-21T03:23:19.777Z`，无 id1；登出（无 CSRF 403 保持会话；带 CSRF 204）→直接读盘 `id=3, action=auth.logout, actor=admin, sourceIp=127.0.0.1, target=auth, result=success, detail={}`，无 id1；登录2→id=4；停止真实进程（helper rc0、exit0）并**同 dataDir 重启**；重启后旧会话 Cookie（登录2）GET session→**401 UNAUTHENTICATED**；磁盘事件保留 `[2,3,4]`；登录3→追加 `id=5 auth.login.success`，最终磁盘 ids **连续 2..29（28 条）**、无 id1。
- **单测/代码边界**：重启后句柄替换/续接、连续多轮 cleanup 后追加落盘、重开失败显式错误+自动恢复、启动首清后登录落盘见 4 项新单测全过（§1）；`audit.rs` `Inner.file: Option<File>`、`append` 重开+write/flush/sync 成功后才推进 id、`cleanup_retention` 原子重写后重开句柄（t88 记录的代码复核与本次 69 tests 一致）。**真机仅覆盖启动首清；小时级周期清理+WP-10 运行期修改保留天数未真机（WP-10 未实现），以单测/代码为据（O-1）**。

### 3.2 F-02（medium）与封禁状态机 — 独立验证

- **真实触发封禁使旧会话失效+持久化（127.0.0.2）**：先正确登录建立会话（session 200）；连续 4 次错误密码→**401 INVALID_CREDENTIALS，failedCount=1..4、remainingAttempts=4..1**；第 5 次错误→**429 IP_BANNED**，`Retry-After: 60`，`ban={ip:"127.0.0.2",failedCount:5,permanent:false,lockedUntil:"2026-12-21T03:25:45.136Z",retryAfterSeconds:60}`；磁盘 `bans.json` 同步记录 `failedCount=5, permanent=false, bannedUntil=lockedUntil`；审计新增 `auth.login.failure`（id12，sourceIp 127.0.0.2，detail `{banStage:"1m", failedCount:5, lockedUntil, triggeredBan:true}`）；旧 Cookie 访问 `/api/auth/session`、`/api/bans`、`/api/audit` **全部 401**。**锁定期**：错误密码与正确密码均 429 IP_BANNED（Retry-After 60），`failedCount` 仍 5、`bannedUntil` 不变（不计数不延长），审计新增两条 `auth.login.blocked`（result=denied，sourceIp 127.0.0.2）。
- **审计写失败下触发封禁仍使旧会话失效+bans 持久化**：真实 FS 故障注入不可行（Windows 已打开 append 句柄属性变更不阻止写）→以**实跑通过的单测** `admin::handlers::auth::tests::triggered_ban_audit_write_failure_returns_500_but_invalidates_sessions_and_persists_ban` + 代码核对：`admin/handlers/auth.rs:184-218` 在 `triggered` 时先 `state.sessions.remove_by_ip(ip)`（纯内存不会失败），再 `audit.append`，写失败返回 500（`internal_error`）；`login_guard` 在返回 Failed(triggered) 前已原子写 `bans.json` 成功并提交内存；故 500 时旧会话已失效、封禁已持久化（O-2，明确真机未注入）。
- **递增边界真机（持久化未锁记录驱动）**：
  - `127.0.0.5` 外部写入 `failedCount=9, permanent=false, bannedUntil=过去时刻` → watcher Loaded → 错误密码 → **failedCount=10**，**429 `Retry-After: 600`**，ban `{failedCount:10, permanent:false, retryAfterSeconds:600, lockedUntil:"...03:34:46.200Z"}`；审计 `auth.login.failure` detail `{banStage:"10m", failedCount:10, triggeredBan:true}`；bans.json `failedCount=10, permanent=false, bannedUntil` 同步。
  - `127.0.0.6` 外部写入 `failedCount=14, permanent=false, bannedUntil=过去时刻` → watcher Loaded → 错误密码 → **failedCount=15**，**429 `IP_BANNED` 无 `Retry-After` 头**，ban `{failedCount:15, permanent:true, lockedUntil:null, retryAfterSeconds:null}`；审计 detail `{banStage:"permanent", failedCount:15, triggeredBan:true}`；bans.json 规范化为 `permanent:true, bannedUntil:null`。
  - **成功登录清零**（127.0.0.7）：两次错误（failedCount 1、2）→正确登录 200 → `bans.json` 中该 IP 记录被移除；再次错误→401 `failedCount=1`（计数重置），审计 `triggeredBan=false`。
  - **6–9 段、60s/600s 到期解锁、锁定期边界及 11–14 段**：由实跑单测 `auth::login_guard::tests::escalating_failures_60s_600s_permanent_locks_do_not_count_and_success_clears`、`failed_and_locked_logins_return_401_429_with_audit_retry_after_and_session_invalidation`（ManualClock 注入）覆盖；**未真实等待 60s/600s**（O-2）。
- `/api/bans` 视图（删除前采样）：含 `127.0.0.2`(failed5)、`127.0.0.3`(permanent15)、`127.0.0.5`(failed10, active true, stage `ban_10m`)、`127.0.0.6`(permanent, active true, stage `permanent`)、`127.0.0.7`(failed1)、`127.0.0.8`(failed1)；每条字段精确 `{ip,failedCount,permanent,bannedUntil,active,stage,updatedAt}` + `lastLoadedAt`。

### 3.3 F-03 脱敏（原 low）+ 敏感信息不泄漏 — 复核

- **单测实跑通过**（69 tests 内）：`logging::redact::tests::{redacts_common_secret_assignments_and_preserves_other_text, redaction_is_stable_for_repeated_or_embedded_keys}`、`logging::subscriber::tests::{redacting_line_writer_buffers_full_lines_so_split_writes_cannot_bypass, stdout_capture_redacts_secrets_for_build_subscriber_and_keeps_plain_text, init_logging_with_writer_redacts_global_stdout_secrets}`、`audit::tests::detail_sanitization_redacts_secrets_and_keeps_allowed_paths`。
- **代码核对**：`logging/redact.rs:7-28` 20 敏感键含 `x-csrf-token`、`tunneltoken`、`csrftoken` 等；`word_start`（L51 注释）允许下划线前缀使 `access_token`/`refresh_token` 中的 `token` 被兜底；`audit.rs:206-225 is_sensitive_detail_key` 规范化（小写去 `-`/`_`）覆盖 `csrfToken/x-csrf-token/access_token/refresh_token/session_token/tunnel_token` 等；测试夹具（audit.rs:1238-1259）确认 `x-csrf-token`/`access_token`/`refresh_token`/`session_token` 均替换为 `***`。
- **真机**：全部响应体（含错误体）、stdout/stderr、`logs/server.log`、`audit/audit.jsonl` 中**不含管理员密码**；5 个会话 ID 不在任何响应体/日志/审计；5 个 CSRF token 不在日志/审计/错误体/非 login·session 成功响应体（契约要求其出现在 login/session 成功响应体）；仅 `***` 类脱敏由单测/代码覆盖，真机未通过 API 注入敏感键日志（O-2）。

### 3.4 认证/会话/CSRF/审计/热加载全链路（均实测）

- **登录 200**：body 仅 `{user:{username:"admin",role:"admin"}, csrfToken:<64 hex>, expiresAt:"2026-12-21T15:23:19.887Z"}`，body 不含 sessionID；`Set-Cookie: httpx_admin_session=<64 hex>; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=43200`（唯一、精确）。
- **会话**：带 Cookie GET `/api/auth/session`→200，`authenticated:true`、csrfToken/expiresAt 与登录一致；无 Cookie→401 `UNAUTHENTICATED`；伪造 64 个 0 的 Cookie→401；登出后旧 Cookie→401；重启后旧 Cookie→401。**过期 Cookie** 由单测（ManualClock 推进至 expiresAt 后 401 并惰性清理）与代码覆盖，未真机等 43200s（O-2）。
- **受保护端点**：带 Cookie `GET /api/bans`→200（records[] + lastLoadedAt）；`GET /api/audit?action=auth.login.success&limit=10`→200 items=[id2] + nextCursor=null；无 Cookie `/api/audit`→401；`GET /api/audit?limit=999`→422 `VALIDATION_FAILED` details `[{field:"limit",message:"limit 必须在 1–500 之间"}]`。
- **CSRF/logout**：`POST /api/auth/logout` 无 CSRF→**403 `CSRF_INVALID`** 且会话仍有效（session 200）；带 Cookie+`x-csrf-token`→**204 空体**，`Set-Cookie: httpx_admin_session=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0`；旧 Cookie→401；审计新增 `auth.logout`（id3）。
- **400 不计数/不审计/不延长**（127.0.0.8）：非法 JSON→400 BAD_REQUEST；缺 password→400 BAD_REQUEST；审计条数不变、`bans.json` 无该 IP；随后首次错误密码→401 `failedCount=1, remainingAttempts=4`（证明 400 未计数）。
- **bans.json 外部热加载（250ms watcher）**：
  - **Loaded**：`127.0.0.3` 已登录持有旧会话→外部原子写入 `failedCount=15, permanent=true` → 约 <1s 审计 `id=24, actor=system, sourceIp=system, target=bans, action=bans.reload, result=success, detail={changed:true,recordCount:6}`；旧 Cookie 的 session/bans/audit **全 401**；该 IP 带伪造 `X-Forwarded-For:198.51.100.77`、`X-Real-IP:198.51.100.78` 正确登录→**429 IP_BANNED**（ban.ip=127.0.0.3、permanent、无 Retry-After），审计 `auth.login.blocked` 的 `sourceIp=127.0.0.3`（TCP peer），**XFF 不绕过封禁**。
  - **Invalid**：将 `bans.json` 原子替换为非法文本 `{ this ...` → 审计 `id=26, bans.reload, result=failure, actor=system, target=bans, detail={reason:"JSON 语法错误: key must be a string at line 1 column 3"}`；坏文件字节保持不变（不被覆盖）；旧内存状态保留：127.0.0.3 正确登录仍 **429 IP_BANNED**；同坏内容只记一次 Invalid。
  - **Deleted**：删除 `bans.json` → 审计 `id=28, bans.reload, result=success, detail={deleted:true,recordCount:0}`；watcher 重建规范空合法文件 `{version:1,updatedAt:...,records:[]}`；旧封禁清除，127.0.0.3 正确登录恢复 **200**。
  - `logs/server.log`（JSONL）有效行并包含「bans.json 外部修改已热加载生效」「bans.json 非法，保留最近有效状态且不覆盖坏文件」「bans.json 被删除，已清空记录并重建空文件」三条标记。
- **审计契约/顺序/字段**：最终 `audit/audit.jsonl` ids 连续 **2..29**（28 条；无 id1）；actions 含 `auth.login.success`、`auth.login.failure`、`auth.login.blocked`、`auth.logout`、`bans.reload`；每条字段齐备（id/ts RFC3339 毫秒 Z/actor/sourceIp/action/target/result∈{success,failure,denied}/detail 对象）；`GET /api/audit?limit=500` 返回 `items` 按 `(ts,id)` **倒序**（与文件顺序相反、id 集合完全一致）、`nextCursor:null`；`GET /api/audit?action=bans.reload&limit=50` 返回 5 条 reload 事件（ids 28,26,24,17,15，倒序），均为 `action=bans.reload`。
- **重启**：run1 停止（exit0/0.426s）→同 dataDir 重启（startup 0.52s）；旧会话 Cookie2→401；事件保留 [2,3,4]，登录3→id5；run2 Ctrl+C helper exit0/0.431s、无残留 `httpx-server.exe`。

## 4. 通过 / 未覆盖 / 限制清单

| 项 | 状态/证据 |
|---|---|
| 快照冻结 31/31、4 项 t87 修复文件哈希、根清单/锁/origin、exe 哈希 | **通过**（§1 表头；`snapshot-sha256.txt`/`post-snapshot.txt`） |
| 工具链 69 passed、build/check/fmt --all/clippy/doc/tree | **通过**（§1） |
| WP-08 回归 E2E（health/双栈/静态/RSC/穿越/明文/dataDir/慢超时/256 连接/真实 Ctrl+C/在途大响应/最终 metrics/日志 flush/端口/无残留） | **通过 53/53**（§2；合并树 exe 重验，t83 历史 failed 不改写） |
| WP-09 F-01 真机：seeded 过期 id1→首清→login/logout 落盘连续 id2/id3→重启续接 id4/id5、无 id1 | **通过**（§3.1）；周期清理/运行期改保留天数未真机 → 单测+代码（O-1） |
| WP-09 F-02：真实触发封禁→旧 Cookie session/bans/audit 全 401+bans.json 持久化；外部 Loaded 锁定→旧会话失效；审计写失败分支 | **真实触发/热加载通过**；审计写失败注入为**单测+代码**（Windows 打开句柄注入不可行，O-2） |
| WP-09 F-03 脱敏 | **单测+代码通过**；真机验证密码/会话/CSRF 不入日志/审计/非会话响应（O-2） |
| 登录/会话/CSRF/logout/audit/bans/400/递增 5→60s、9→10→600s、14→15 永久/成功清零/XFF/热加载 Loaded-Invalid-Deleted | **真机通过**（§3.2–3.4）；6–9 段、11–14 段、60s/600s 到期解锁、过期 Cookie 为单测/注入时钟，未真机等待（O-2） |
| 启动/停止/重启（同 dataDir）真实 Ctrl+C、退出 0、无残留 | **通过**（run1 0.426s、run2 0.431s、退出 0、tasklist 无残留） |
| **未覆盖/范围外** | WP-10 真实 PATCH 配置热更新（`logRetentionDays`/`auditRetentionDays`/`sessionTtlSeconds` 等运行期修改）、WP-11 完整代理/隧道/实例 REST、真实整机产品验收、真实 60s/600s/43200s 等待、真实小时级审计清理、真实 FS 故障注入、真机敏感键日志注入——均未执行/未宣称通过；留待 WP-10/WP-11/QA（O-1/O-2）。不宣称完整端到端产品验收 |

## 5. 观察项与结论

- **O-1（范围限制）**：WP-10/WP-11 尚未实现；本验证覆盖 WP-08 基础回归 + WP-09 认证域全链路；不包含真实配置热更新（PATCH）、实例/客户端/隧道 REST 或整机数据面。周期审计清理/运行期保留期变更、真实 60s/600s 到期与 TTL 过期仅以单元测试/注入时钟+代码核对为据，未真实等待。
- **O-2（注入边界，诚实说明）**：① F-02“审计写失败下触发封禁仍使旧会话失效+bans 持久化”以实跑单测 `triggered_ban_audit_write_failure_returns_500_but_invalidates_sessions_and_persists_ban` + 代码（会话移除在审计前、封禁先持久化）为据；真机仅验证正常审计路径下触发封禁的会话失效+持久化；未在真实进程注入写失败（Windows 已打开句柄变更权限不阻止写，TSE 未破坏数据目录 ACL）。② F-03 键值脱敏（x-csrf-token/access_token/refresh_token/session_token/csrfToken/tunnelToken 等）以单测+代码为据；真机未通过 API 注入敏感键到日志。③ 过期 Cookie 401 以 ManualClock 单测+代码为据，未真机等待 43200s。④ 6–9 段与 11–14 段由单测覆盖；真机用持久化未锁的 9/14 记录真实触发 10→600s 与 15→永久边界，未伪造时间。
- **O-3（harness 迭代，非产品缺陷）**：WP-09 E2E 首次 31/36、第二次 35/36、最终 36/36；修正均为 TSE 断言口径：审计 detail `banStage` 为 `1m`/`10m`（API 视图才是 `ban_1m`/`ban_10m`）、audit API 默认 `(ts,id)` 倒序、CSRF 在 login/session 成功响应体属契约；仅改 evidence 脚本，未改产品/测试/配置。WP-08 回归脚本一次 53/53 PASS。E2E 运行期间临时 dataDir 均在 `evidence/t93-wp08-wp09/tmp-*`，结束后无 `httpx-server.exe` 残留。
- **O-4（日志/审计观察）**：真机 `logs/server.log` 为 JSONL（含 ts/level/module/message）；E2E 以 `--admin-bind 127.0.0.1` 跑 WP-09，WP-08 回归另行验证 `0.0.0.0` 双栈；两套证据共同覆盖。
- **O-5（只读/历史）**：t83（failed 漂移）与 t86（首轮 findings）历史记录不改写；t83 所述漂移为 t75 并发期间未审改动，现 t88 已审合并树稳定（31 文件 mtime ≤11:05:37、验证全程未变）。review-log 他人既有行原生 `|` 列数异常非 t93 引入未改；t93 行（9 列）与变更记录条目（3 列）校验正确。
- **最终结论**：**在同一冻结合并树（31 文件、exe `795155a7…`）上，WP-08 `httpx-server` 基础重验：`passed`（签 2）；WP-09 认证/会话/CSRF/封禁/审计：`passed`（签 2）**。69 tests、工具链 check/fmt --all/clippy/doc/tree、WP-08 回归 53/53、WP-09 E2E 36/36 全部通过；无阻断/高/中 findings；F-01/F-02/F-03 关闭证据齐全；限制见 §4/O-1/O-2。PM 最终签署（签 3）pending；TSE 未代签 SE/PM；不宣称 WP-10/WP-11 或完整端到端产品验收。

## 6. 交付物

- `new/docs/reviews/wp08-wp09-httpx-server-tse-verification.md`（本记录）
- `new/docs/reviews/review-log.md`（追加 t93 行 9 列与变更记录条目 3 列；仅追加，不改他人/历史）
- `new/docs/reviews/evidence/t93-wp08-wp09/**`：`snapshot-sha256.txt`、`post-snapshot.txt`、`context-at-start/end.txt`、`results.txt`、`01-test.*`、`02-build.*`、`03-check-all-targets.*`、`04-fmt-all.*`、`05-clippy.*`、`06-doc.*`、`07-tree-normal.stdout.log`、`analysis.txt`、`source-read-01…04`、`send_ctrl_c.py`、`e2e/run_wp08_regression.py`、`e2e-wp08-run.txt`、`wp08-regression-results.json`、`e2e/wp09_e2e.py`、`e2e-wp09-run.txt`、`wp09-e2e-results.json`、`tmp-wp08-regression/**`、`tmp-wp09/**`、`final-check.txt`、`final-check-after-docs.txt`、`origin-before/after.txt`

## 7. PM 最终签署（签 3）

- **PM 独立只读复核（2026-12-21T11:31:01+08:00）**：按 `evidence/t93-wp08-wp09/snapshot-sha256.txt` 对 `crates/httpx-server/**` 全量逐一 `Get-FileHash -Algorithm SHA256` 并核对字节数 → **ok=31 / bad=0 / missing=0**；实际递归 31 文件与清单一致（extra=0 / absent=0）；4 个 t87 修复文件的哈希/大小与 t88 记录一致（清单行尾 `t87_fixed_match=True` 标注剔除后路径核对无缺）。
- **额外只读核对**：`origin` HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、`status --porcelain` 0 行；根 `Cargo.toml` 4,757B/`1918f5735c845693…`；根 `Cargo.lock` 56,635B/`5bf4805269f343a17757f9250e0682c1a9674a3d97f40a3aadddbb8885fa877b`；`crates/httpx-server/Cargo.toml` 1,750B/`06ab85a44a52…`；`target\debug\httpx-server.exe` 13,415,936B、mtime 11:05:54、SHA-256 `795155a7d3ccd17b8397b335387e7f4084c2fd1ced35f494700c290059b52848`，与 TSE t93 / SE t88 记录一致；无残留 `httpx-server` 进程。
- **三签汇总**：WP-08 `httpx-server` 基础重验：SE t77 `pass`（签 1；原审逻辑，仅对 t77 快照的历史审查；t83 failed 为冻结漂移阻断、不改写）+ TSE t93 `passed`（签 2，在 t88 已审合并树重验）+ PM `approved`（签 3，2026-12-21 11:32 +08:00），**Gate PASSED**。WP-09 认证/会话/CSRF/封禁/审计：SE t88 `pass`（签 1，round 2；F-01/F-02/F-03 全部 closed）+ TSE t93 `passed`（签 2）+ PM `approved`（签 3，2026-12-21 11:32 +08:00），**Gate PASSED**。
- **TSE 结论与范围接受**：接受 TSE 对 69 tests、WP-08 回归 E2E 53/53、WP-09 E2E 36/36、工具链及冻结 31 文件/同一 exe 的独立证据；无阻断/高/中 findings。接受 §4、O-1/O-2 的限制：WP-10 真实 PATCH 配置热更新、WP-11 完整代理/隧道/实例 REST 与真实整机验收尚未实现；周期审计清理、运行期改保留天数、真实 60s/600s 等待、过期 Cookie、审计写失败与敏感键日志的真机注入分别以单测/注入时钟/代码为据。本签 3 仅认证 WP-08 + WP-09 合并 `httpx-server` 冻结 31 文件快照，不表示 WP-10/WP-11 或完整端到端产品通过；后续 WP-10/WP-11/QA 必须验证真实 PATCH、保留期热生效与整机链路。
- **历史保留**：t77 原始 pass、t83 failed（漂移阻断）、t86 首轮 findings 均保留为历史不改写；本签署只更新当前合并树验证记录的签署状态与索引。
- PM 仅更新本验证记录与 `review-log.md` 索引；未改实现、测试、配置、根 Cargo.toml/Cargo.lock、web、scripts、tests 或 origin。

*TSE 最终验证记录 · WP-08 `httpx-server` 基础重验 + WP-09 认证/会话/CSRF/封禁/审计（合并树）· 两者 TSE 签 2：passed · 2026-12-21 · t93 attempt 1（attempt_id f7a00008-5927-4875-b36a-3a52ad453f44）· PM 签 3：approved（2026-12-21 11:32 +08:00，WP-08 重验与 WP-09 均 Gate PASSED）· 仅写 docs/reviews/；WP-10/WP-11 未实现，不在本记录范围*
