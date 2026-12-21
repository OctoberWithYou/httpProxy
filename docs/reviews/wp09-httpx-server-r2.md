# Review Record — t88 · WP-09 认证/封禁/审计 SE 评审 · round 2（t87 修复轮）

| 项 | 内容 |
|---|---|
| 被评任务 | `t87` repair-round-2（修复 `t75` WP-09，针对 t86 findings F-01 high / F-02 medium / F-03 low；owner：backend-control，status=completed；仅改 4 个 server 源文件：audit.rs、admin/handlers/auth.rs、auth/login_guard.rs、bootstrap.rs） |
| 评审任务 | `t88` review round 2（kind=review；reviewer：SE；attempt `efe12fe7-0f3e-4a1d-9fdb-ac6ddeeb6628`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，11:10–11:22） |
| 适用门禁 | `quality-gate.md` v1.0；architecture §6.3–§6.5、config.md §5、api-contract §4.1–§4.3/§4.6/§4.10、WBS WP-09、R-113…R-117/R-138/R-139 |
| 被评快照（相对 t86 仅 4 文件变更，评审期间哈希未变） | **变更（4）**：`src/audit.rs` **47,589B `9995321a4941c286…`**（1,206 行，11:02:11）、`src/bootstrap.rs` **35,395B `70f21378b21cbcd2…`**（828 行，11:01:01）、`src/admin/handlers/auth.rs` **53,307B `fcf49d2d7f0a8e6b…`**（1,402 行，11:05:37）、`src/auth/login_guard.rs` **43,346B `26fefb1226105ecd…`**（966 行，11:01:00）。**未变**：`src/auth/password.rs` `f02fd7969fb1…`、`session.rs` `d562aa0817ee…`、`bans_file.rs` `e4ae77fea128…`、`admin/middleware.rs` `f35e35b30234…`、`admin/router.rs` `c92504fa0665…`、`state.rs` `1a33b6704905…`、`tls_glue.rs` `51265deaf013…`、`lib.rs` `813bb4f8d30f…`、WP-08 既有模块与 `tests/cli_contract.rs` `2ab776ad8563…`；`Cargo.toml` 1,750B/`06ab85a44a52…` 未变。共享 `Cargo.lock` **56,635B/239/`5bf4805269f343a1…`**（与 t86 一致）；root `Cargo.toml` 4,757B/`1918f5735c845693…` 未变；`origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/` |

## 1. 结论

- **SE review（round 2）：`verdict = pass`（签 1 通过）。** t86 的 **F-01 high、F-02 medium、F-03 low 全部 closed**；无新 findings；无回归；WP-09 可进入合并树 TSE 独立验证（TSE 仍需真实进程复验 F-01/F-02、真实信号关闭、静态/RSC/安全头等）。
- **F-01（high）closed —— cleanup_retention 重写后句柄已替换/可恢复，新审计事件落盘且重启续接**
  - `audit.rs:380-394` `Inner.file: Option<File>` + `open_append(path)`（create+append）。`append`（449-484）：若 `inner.file.is_none()` 先按当前 `self.path` 重开（失败显式 `AuditError::File`），随后 write_all+flush+sync_data，成功后才 push 内存/next_id+=1；含测试注入写失败路径不变。`cleanup_retention`（568-622）：removed==0 且句柄缺失时补开；`atomic_write` 成功后**立即 `open_append(&self.path)` 得到新句柄替换 `inner.file`**，再更新 `inner.events=kept`；若重开失败：`inner.file=None`、`inner.events=kept`（与磁盘已重写为 kept 一致）、显式返回 `AuditError::File`，下一次 append/cleanup 自动按当前路径重开恢复——绝不静默写旧句柄；`atomic_write` 失败时旧内存/旧文件保持原状；`next_id` 从不回收。
  - **SE 独立证据**：运行测试后检查既有 temp 产物 `httpx-server-audit-retention-*`：最近 3 个均为 **lines=2 ids=2,3**（t86 时为 lines=1 ids=2）——cleanup 后 append 的新事件已实际写入当前 `audit.jsonl`。新测试全过：`cleanup_reopens_file_handle_so_appends_persist_across_rounds_and_restart`（append id1→cleanup 删→append id2 后直接读盘含 id2 无 id1；drop/reopen next_id=3、query 含 id2、再 append id3；第二轮 cleanup 再 append id4 落盘；再 reopen next_id=5、id5 落盘）、`cleanup_reopen_failure_is_explicit_keeps_state_consistent_and_recovers_next_append`（注入重开失败→AuditError::File、内存 len=0 与磁盘 kept 一致、next_id 不回收、下一次 append 自动重开写 id2 落盘、reopen next_id=3）、`admin::handlers::auth::tests::startup_cleanup_then_login_writes_success_audit_to_disk_and_survives_restart`（seed 旧 id1→cleanup(7)→真实 AppState/router 登录 200→磁盘含 auth.login.success id2 无 id1→reopen next_id=3/query 含成功、append id3 落盘）。t87 另报告真实进程 E2E（seed 100 天前 id1→启动首清删除→login/logout 落盘 id2/id3→重启 login 落盘 id4 保留 id3 无旧 id1）；TSE 须独立复跑真实进程补验。
- **F-02（medium）closed —— 触发封禁/锁定/外部热加载均可失效对应 IP 会话，不再依赖审计成功**
  - `handlers/auth.rs:176-227` `LoginAttempt::Failed { triggered, .. }`：**triggered 时在构造/写入审计之前无条件 `state.sessions.remove_by_ip(ip).await`**（纯内存不会失败）；审计失败仍 `return internal_error()`（500），但旧会话已失效；审计成功返回 429 IP_BANNED/ban/Retry-After 或 401 语义不变。`LoginAttempt::Blocked { ban }`（228+）同样先 `sessions.remove_by_ip(ip).await` 再审计（已封禁 IP 任何尝试清除遗留会话）。
  - `auth/login_guard.rs:278-289` 新增 `locked_ips()`（当前时钟下永久或 now<bannedUntil 的 IP）；`start_bans_watcher`（490+）新增 `sessions: SessionStore` 参数，`BanReloadOutcome::Loaded` 时 `for ip in guard.locked_ips().await { sessions.remove_by_ip(ip).await; }`（外部热加载新增/更新的锁定 IP 立即失效其遗留会话），其余 Unchanged/Deleted/Invalid/ReadError 行为与审计不变；`bootstrap.rs:425` 创建共享 `sessions` 并传入 AppState 与 `start_bans_watcher`（:476-480）。
  - **SE 独立证据**：新测试 `admin::handlers::auth::tests::triggered_ban_audit_write_failure_returns_500_but_invalidates_sessions_and_persists_ban` 通过（审计写失败下第 5 次失败登录返回 500，但旧 Cookie 访问 session/bans/audit 全 401；bans.json 记录 failedCount=5 + 60s 锁定）；`failed_and_locked_logins_return_401_429_with_audit_retry_after_and_session_invalidation` 原正常 5/10/15 回归通过；login_guard watcher 测试通过（含 sessions 接入）。
- **F-03（low）closed —— sanitize_detail 敏感键规范化覆盖变体**
  - `audit.rs:206-230` `is_sensitive_detail_key` 改为对 key 小写并去 `-`/`_` 归一，匹配 password/passwd/token 或任意 `*token`（含 `x-csrf-token`→xcsrftoken、`access_token`、`refresh_token`、`session_token`、`csrfToken`、`tunnelToken`）、任意 `*password`、任意 `*secret`、session/sessionid/cookie/setcookie/authorization/proxyauthorization、含 privatekey；命中键值替换 `***`；其余键字符串仍经 `redact_sensitive` 文本兜底；`tlsKeyFile`/`tlsCertFile` 仍保留（契约允许）。现 WP-09 handler 的 detail 本身不含秘密；防御纵深缺口已补。单测/原有 sanitize 测试通过；TSE 可加 x-csrf-token/access_token/refresh_token 键值断言复核。
- **其余核对（无回归）**：password（PHC 无生产明文、总是 Argon2+常量时间用户名+&）、session（CSPRNG 32B ID/CSRF、Cookie 属性、CSRF 常量时间、过期/按 IP 移除）、middleware/router（auth 外层 401 优先 403、csrf 仅非安全方法、protected 路由、安全头）、login/guard 状态机（1–4/5→60s/6–9/10→600s/11–14/15 永久、锁定期不计数不延长、成功清零、并发串行、先原子写盘后提交、reload 非法保留/去重/修复/删除重建/自写不回环、250ms watcher 审计）、audit 其余（fsync 成功后才入内存/id++、query 过滤分页/游标、cleanup 原子重写、脱敏）、bootstrap 接线/PeerIp（TCP peer 不信 XFF）/关闭背景任务；WP-08 既有 37 测试与行为保留（lib 67 = 原 63 + 4 新；cli 2）。

## 2. SE 独立实跑（`D:\proxy\new`，官方 `scripts\cargo.ps1`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 测试 | `... test -p httpx-server` | exit 0；unittests src\lib.rs **67 passed**（17.92s；t86 时 63，+4 新）+ src\main.rs 0 + tests\cli_contract.rs **2 passed**（0.24s）+ doc 0 = **69 passed, 0 failed, 0 ignored**（与 t87 报告/PM 通知一致） |
| 构建 | `... build -p httpx-server` | exit 0；`target\debug\httpx-server.exe` **13,415,936B**（11:05:54） |
| check | `check -p httpx-server --all-targets` | exit 0，0 warning/error 行 |
| clippy | `clippy -p httpx-server --all-targets -- -D warnings` | exit 0，0 warning/error 行 |
| doc | `RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-server` | exit 0，0 warning/error 行 |
| fmt | `fmt --all -- --check` | exit 0 |
| 审计产物（F-01 独立证据） | 运行测试后检查 `%TEMP%\httpx-server-audit-retention-*` 最近 3 个目录的 audit.jsonl | 均为 **lines=2 ids=2,3**（t86 时为 lines=1 ids=2）→ cleanup 后 append 的 id3 已真实落盘 |
| 新测试实跑通过 | 见 §1 | `audit::tests::cleanup_reopens_file_handle_so_appends_persist_across_rounds_and_restart`、`audit::tests::cleanup_reopen_failure_is_explicit_keeps_state_consistent_and_recovers_next_append`、`admin::handlers::auth::tests::startup_cleanup_then_login_writes_success_audit_to_disk_and_survives_restart`、`admin::handlers::auth::tests::triggered_ban_audit_write_failure_returns_500_but_invalidates_sessions_and_persists_ban` 等均 ok；原 `failed_and_locked_logins...` 等 63 项保持通过 |
| 快照/共享 | Get-FileHash + origin + manifests | 相对 t86 仅 4 文件变更（哈希见头表）；其余文件未变；Cargo.lock 56,635B/239/5bf4805269f3…、server Cargo.toml 1,750B/06ab85a44a52…、root Cargo.toml 4,757B/1918f5735c84… 未变；origin status/diff 空、HEAD=d64ae14… 未变；SE 仅写 docs/reviews |
| 真实进程 E2E | t87 报告：seed 100 天前事件 id1→启动首清删除→login 200/logout 204→磁盘 id2 login.success、id3 logout、无 id1→force stop 重启同 dataDir→login 200→磁盘出现 id4、保留 id3、无旧 id1、login.success 2 条 | SE 本轮未独立复跑真实进程 E2E（读代码+新测试+temp 产物独立确认 F-01）；TSE 必须按 §3 独立真实进程补验 |

## 3. 观察/交接（非阻断，供 TSE）

- **TSE 必测真实进程（合并树可一并验 WP-08 漂移 + WP-09）**：
  1. **F-01**：在临时 dataDir/audit/audit.jsonl 预置 ts 早于 auditRetentionDays（默认 90，可用旧时间）的事件 id1→启动真实 `httpx-server.exe`（启动首清触发重写）→ HTTPS 登录 200/登出 204→直接读盘确认 audit.jsonl 含新 auth.login.success/auth.logout 事件且 id 连续（无 id1）；结束进程后用同 dataDir 重启→再登录，磁盘出现新 id、保留上次事件、无旧 id1、next_id 续接；周期清理触发后（可缩短 retention/等待或单元覆盖）同样验证。归档磁盘内容/日志。
  2. **F-02**：真实进程/集成注入审计写失败（如将 audit 文件/目录置只读或单测注入）→5 次失败登录触发封禁→响应 500 但原 Cookie 访问 `/api/auth/session`、`/api/bans`、`/api/audit` 全 401；bans.json 记录 failedCount=5/bannedUntil（+60s）、随后正确口令仍 429 IP_BANNED；正常 API（无失败注入）5/10/15 封禁、429 Retry-After/ban、旧会话失效回归。另验证外部编辑 bans.json 新增锁定 IP → watcher 热加载（≤~250ms+）后该 IP 旧 Cookie 401；删除 bans.json 清空记录并重建空文件、非法保留旧状态/坏文件并审计 Invalid。
  3. **认证/会话/CSRF/安全**：t86 的 t75 E2E 全量重跑（health 200；login JSON→200+Set-Cookie 属性+csrf 64hex/expiresAt/无 sessionID body；带 Cookie GET session 200/无 Cookie 401；带 Cookie audit/bans；logout 无 CSRF 403、带 Cookie+CSRF 204 清 Cookie、旧 Cookie 401；dataDir 生成 bans.json/audit/audit.jsonl）；重启后会话失效；伪造/过期 Cookie 401；伪造 X-Forwarded-For 不能绕过 IP 封禁/锁定；400 不计数不审计不延长；密码/会话/CSRF 不进入日志/审计/错误/响应体；默认口令明文仅测试源码（扫描）；日志脱敏/访问日志。
  4. **F-03**：审计 detail 脱敏键 `x-csrf-token`、`access_token`、`refresh_token`、`tlsKeyFile` 保留等断言（单测或真实路径）；确保正常审计 detail 不含敏感值。
  5. **WP-08 回归 + 工具链/快照**：health/静态/RSC/未知 API 404/三安全头/无 CORS/日志整行脱敏/优雅关闭顺序（真实 Ctrl+C/SIGTERM：退出 0、在途完成、最终 metrics 快照、日志 flush、端口释放）；69 tests（lib67+cli2）、build、check、fmt --all、clippy -D warnings、doc、tree（t86 时 324 行无禁用依赖）；快照哈希（4 变更/其余未变）、Cargo.lock 56,635B/239/5bf48052…、root Cargo.toml/origin；合并树 WP-08 漂移快照重验可一并记录。
- **真实进程 E2E 证据**：t87 报告已给 F-01 真实进程 E2E 结果（id1 删除→id2/id3 落盘→重启 id4）；SE 未独立复跑真实进程，但新测试+temp 产物（lines=2 ids=2,3）+代码审查独立确认。
- **设计边界（既有观察，仍适用）**：`AuditStore::open` 对已有损坏行 Parse 使启动 fail-closed；崩溃时 append 半行可能导致下次启动 Parse 失败，可后续评估截断恢复；audit append/login persist 仍为 tokio Mutex 内同步 I/O（单管理员低 QPS 可接受，性能压测记录）；登录失败 actor=用户提交 username（去控制字符/截 64）若误填口令入 username 仍可能入审计（R-115 指 password 字段；业务/前端避免）；`--token` 等其它 WP 观察不赘述。
- **代码质量**：audit 新代码 `Option<File>` 分支处理显式（None 重开失败→AuditError::File，不静默写旧句柄）；测试注入 `fail_next_reopen` 仅 cfg(test)；login_guard watcher 新参数 `sessions` 同步更新所有调用点（bootstrap/router tests 等 69 tests 通过）；clippy/doc 零告警。

## 4. Gate 记录（WP-09 / t88）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 修复（backend-control，t87） | 已提供 | 仅改 audit.rs/bootstrap.rs/handlers/auth.rs/login_guard.rs 4 文件；报告 F-01/F-02/F-03 修复 + 新测试 + 真实进程 E2E；SE 独立复跑 69 passed（lib67+cli2）、build/check/clippy/doc/fmt --all exit0；temp audit 产物 lines=2 ids=2,3 独立确认 F-01；快照 4 变更/其余未变、lock/root/origin 未变 |
| SE review（t88，签 1） | **pass（round 2）** | t86 F-01 high（cleanup 后重开/替换句柄、失败显式可恢复、磁盘落盘+重启续接回归）、F-02 medium（triggered 审计前无条件 remove_by_ip、Blocked 同、watcher Loaded 清理锁定 IP 会话、审计失败注入测试）、F-03 low（键规范化全覆盖）全部 closed；无新 findings；无回归；可进入合并树 TSE 独立验证 |
| TSE 验证（签 2） | **待进行** | PM 另建（合并树可一并验 WP-08 漂移 + WP-09）：按 §3 真实进程 F-01/F-02、认证/会话/CSRF/XFF/脱敏/日志、bans 热加载/删除重建、真实信号优雅关闭、静态/RSC/安全头、69 tests+工具链/快照/lock/origin；通过后 PM 签署 |
| PM 最终签署（签 3） | **pending** | 待 TSE passed |
| Gate 结论 | **SE review PASS（round 2）；WP-09 三签未齐全** | 不代签 TSE/PM；SE 仅写 `new/docs/reviews/`（本记录+review-log），未改实现/测试/Cargo.lock/origin |

*Review Record t88 · SE · 2026-12-21（WP-09 round 2，verdict=pass；t86 F-01 high/F-02 medium/F-03 low 全 closed；无新 findings）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*