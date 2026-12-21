# SE 独立评审 — QA-AUTH 真实缺陷修复 t119（D01 日志子系统 / D02 实例令牌审计）

| 项 | 内容 |
|---|---|
| 评审任务 | `t120`（SE 独立评审 backend-control `t119` 对 QA-AUTH 真机缺陷 D01 高（日志子系统）与 D02 中高（实例令牌审计）的修复；供 PM 决定 release 重建/新 RC/QA 复测） |
| 被评对象 | backend-control `t119`；相对 t111 冻结仅 **9 个文件** 变化：`src/logging/layer.rs`、`src/logging/store.rs`、`src/admin/handlers/auth.rs`、`src/admin/middleware.rs`、`src/config_store.rs`、`src/instances/mod.rs`、`src/audit.rs`、`tests/wp11_e2e.rs`、`README.md`；其它 30 个 server/冻结文件、根清单/scripts/web/其它 crate/契约/origin 未变；release 旧 RC 二进制未改（未重建） |
| 评审人 / 日期 | SE / 2026-12-21（Asia/Shanghai，18:26–18:52） |
| **评审结论** | **`findings`（不签 pass；2 项 medium：F-120-01 stdout 日志未规范化模块、F-120-02 实例失败日志缺少原因/错误码；D02 完全 closed；D01 的 API/JSONL 模块、access 结构化字段、auth 事件、debug/warn 级别等主体修复经独立验证通过，但 stdout 一致性及 R-117 实例失败日志两项未闭合）。** 修复后交 SE 复审，再由 PM 重建 release/新 RC、QA 定向/全量复测与 TSE/Java 复验。SE 不代签 PM/TSE；本次评审不等同 WP-11 最终重验/项目最终验收。 |
| 输出范围 | 仅新增本文件并追加 `docs/reviews/review-log.md`；未改实现、测试、脚本、配置、契约、release 或 origin；**未运行 build --release / smoke.ps1**（QA 仍用旧 release；release 哈希复核未变） |

## 0. 摘要

- **D02（实例令牌审计）独立验证完全通过，closed**：PATCH 实例 `tunnelToken` 产生**恰好一条 `instance.update`**（`detail={changedFields:["tunnelToken"], tunnelToken:"changed"}`，非 `"***"`）与**恰好一条 `instance.token.rotate`**（`detail={"rotated":true}`），actor=`admin`/sourceIp=`127.0.0.1`/result=`success`，update id 先于 rotate；旧客户端断开（connectedClients=0、state=running）、新 token 重连成功并经代理 200；显式 rotate 只新增一条 rotate、不新增 update；审计 API/audit.jsonl 均无新旧/轮换 token；`sanitize_detail` 仅对敏感键的**精确字符串 `"changed"`** 放行，其它密码/token/cookie/privateKey 等值仍 `***`。真实 API、文件、单元测试与代码审查一致。无 D02 findings。
- **D01（日志子系统）主体修复通过**：真实 debug 服务器 + 真实目标 + 真实 `httpx-client` 探针确认：
  - **API 与 JSONL 模块已规范化**：实测 modules = `access, admin, auth, config, instance, proxy, startup, tunnel`（都在固定集合；无 `httpx_server::bootstrap` 等 legacy）；`startup`、`auth`、`config`、`instance`、`proxy`、`tunnel` 与 `access` 均出现。
  - **访问日志结构化字段在 API 与 JSONL 一致**：`/ok?token=SECRET_QUERY_MARKER_119&x=1` → GET 200：`module=access, level=info, method=GET, path=/ok, status=200, duration_ms=22, bytes=9, client_ip=127.0.0.1, instanceId=<id>, blocked=false, aborted=false`，message 为 `proxy access method=GET path=/ok status=200 duration_ms=22 bytes=9 client_ip=127.0.0.1 blocked=false aborted=false`；白名单 PATCH 后 `/blocked?secret=SECRET_BLOCK_QUERY` → GET 403：`module=access, bytes=25, blocked=true, aborted=false, status=403, path=/blocked, duration_ms=0`；API 与 `server.log` 两条 access 记录字段一致，query/token/Authorization/Cookie 等标记均未出现在日志 API/文件/审计。
  - **认证与 debug 级别**：成功登录 info（username/client_ip）、失败 warn（username/client_ip/failed_count=1/remaining=4/triggered=false/locked_until=none/permanent=false）、5 次失败封禁后正确口令 429 的 blocked warn（username/client_ip/failed_count=5/locked_until=…/permanent=false/retry_after=60）、热删除 bans.json 后 auth 模块 `bans.json` reload 日志、登出 info（username=admin/client_ip=127.0.0.1）均实测出现且字段完整；PATCH `logLevel=debug` 后 `/api/logs` 与 `?level=debug` 可查到真实 debug 条目（admin login attempt、auth middleware admin request authenticated 等）；`logLevel=warn` 抑制新 info/debug（条数不增），回 `info` 后恢复；错误口令、默认口令、会话 Cookie/CSRF、旧/新/轮换 token 均未泄漏到日志 API/文件/审计。旧 JSONL 通过 `serde(default)` 兼容、查询/分页未改。
- **但 D01 仍有两项 medium 未闭合（不签 pass）**：
  1. **F-120-01（medium）stdout 日志未做模块规范化，API/JSONL/stdout 不一致**：`build_subscriber` 的 stdout `fmt_layer` 仍直接输出 tracing 原始 target；真实探针 stdout 启动日志为 `INFO httpx_server::bootstrap: …`（API/JSONL 为 `startup`），真实代理访问日志 stdout 为 `INFO proxy: proxy access …`（API/JSONL 为 `access`）；仅 `JsonlFileLayer` 调用 `canonical_log_module`。直接违反 t120 验收“固定模块名…API/文件/stdout 一致”及 R-113/R-117/config §7.1 stdout 模块可读性。持久化 API/文件主体已修好，故 severity medium。
  2. **F-120-02（medium）实例生命周期失败日志缺少原因/错误码，且 create/update/delete 失败路径无日志**：R-117 要求实例 create/update/delete/start/stop 成功与失败（含原因/错误码）。真实探针占用双栈端口后 `POST /api/instances/{id}/start` 返回 409，审计有 `instance.start` failure `detail={errorCode:"PORT_IN_USE", field:"proxyPort", name:"t120-fail"}`，但日志（API/文件）仅有 `level=warn, module=instance, message="instance event action=instance.start result=failure"`（无 `PORT_IN_USE`/errorCode/可读原因；实例全部日志中 errorCode 出现=false）。代码审查 `InstanceManager::audit()` 的日志仅拼接 `action`/`result`；create/patch/delete 在进入 audit 前的 422/409 校验失败路径没有 tracing 日志。success 路径日志与 start/stop 失败审计本身正常，故 severity medium。
- **独立工具链**（仅 debug，未触碰 release）：`test -p httpx-server` exit0 → lib **84** + main 0 + cli_contract **2** + `wp11_e2e` **2** + doc 0 = **88 passed**，0 failed/ignored；`test --workspace` exit0 → **335 passed**（34 个 result 行），0 failed/ignored；`check -p httpx-server --all-targets`、`fmt --all -- --check`、`clippy -p httpx-server --all-targets -- -D warnings`、`RUSTDOCFLAGS=-D warnings doc --no-deps -p httpx-server` 全部 exit0（clippy/doc 零告警）；官方 `wp11_e2e` 实跑打印 `D01_LOGS_OK modules=['admin','auth','config','instance','startup'] debug_seen=8 warn_suppressed=True blocked_logged=True`。另 SE 自写独立真实探针覆盖 access/proxy、D02、debug/warn、banned、logout、失败 start、stdout 模块（证据见 §3/§4）。

## 1. 快照与范围（SE 独立采集）

被评快照相对 `docs/reviews/evidence/t111-wp11/snapshot-after-docs.json`（39 文件）**恰 9 文件变更**，其余 30 个快照文件逐字节一致；server 目录仍 34 文件（无新增/缺失）。`README.md` 为允许的文档更新；`Cargo.toml`、`Cargo.lock`、scripts 等未改。

| 变更文件（相对 t111） | 新大小 / SHA-256 / mtime | t111 旧大小 / 哈希前缀 |
|---|---|---|
| `crates/httpx-server/src/logging/layer.rs` | **14,536B / `d65172345cebc63b16a4663aad0e7f62a20b9516f6c9313b5f5b63af3d08cd2a`**（18:07:33） | 3,120B / `5d91ad088012` |
| `crates/httpx-server/src/logging/store.rs` | **33,752B / `554a8b37d6c05d782cae9cccf20f6128d792d2f831878649b0342382e8e75a49`**（17:42:59） | 32,011B / `b2979771085f` |
| `crates/httpx-server/src/admin/handlers/auth.rs` | **55,091B / `d12ced22365d5294b019ca6910e185e7922223eb066acb3bc04a9b9543fd0a5b`**（17:42:27） | 53,365B / `4460a7ba9e99` |
| `crates/httpx-server/src/admin/middleware.rs` | **11,752B / `b298c6068ed9b8b7d5c328ea380e8480e073da4fe5090e85dab97223ccda14d7`**（17:42:36） | 11,583B / `3e82e23d6f8a` |
| `crates/httpx-server/src/config_store.rs` | **52,370B / `8c823c602156aac4d6be87acc5617ae4eec863884f08b0b3ff4abb0d50b19f5d`**（17:42:00） | 52,021B / `8c0d128c6b33` |
| `crates/httpx-server/src/instances/mod.rs` | **93,540B / `0495dfdbd3d93cfe958bc3b49fe0ff9bd00d78067e7c9e9cc1a6cb3989cb7e23`**（17:51:09） | 88,186B / `7ecae142808c` |
| `crates/httpx-server/src/audit.rs` | **48,085B / `c99f00d00c0f1fd2051473fd9c95085b774bc0d380732a3efdfd545e525fb177`**（17:49:35） | 47,589B / `9995321a4941` |
| `crates/httpx-server/tests/wp11_e2e.rs` | **43,361B / `8b905391588fb01e6d7a3ca1e4c8b3fc23390619ab334d6783f7b1d8ee0f5d61`**（17:56:20） | 32,693B / `0f73d6e097b3` |
| `README.md` | **38,603B / `b2b32eefd108734c180302272d04f78b890db4d25b44f779a92ecbbc24b36f6c`**（18:08:09） | 38,328B / `5971dd3c1fec` |

未变（关键清单）：server `Cargo.toml` 1,792B/`bc2d0a4f…`、根 `Cargo.toml` 4,214B/`e9e5cf776733c48e9185246a0629d73974eb11fe99b38fa52f7bbe57ef0305a1`、`Cargo.lock` **56,651B/239/`533503b79db490697f12211d914b6068dc70e810a00a911782817bda65595322`**（mtime 11:44:34）、`scripts/smoke.ps1` 9,207B/`ac9ffefa…`、`scripts/verify.ps1` 7,387B/`2088a43f…`、`src/logging/subscriber.rs`（未改，是 F-120-01 根因所在）、`src/logging/file.rs`/`redact.rs`/`level.rs`/`mod.rs`、admin router/api/state/bootstrap、`lib.rs` 等 30 个 t111 快照文件；`crates/httpx-server` 34 文件，无缺失/新增；其它 crate 最新 mtime 11:09（早于 t119）；`web/out` 65 files/1,087,962B/aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` 未变；requirements 270,788B/`71f94d6b…`、wbs 96,638B/`e071840d…`、test-plan 392,263B/`21769091…`、api-contract 52,911B/`4f575a2c…`、config 40,896B/`4aefa282…`、architecture 186,449B/`38c72679…` 未改（mtime 均早于 t119）。
- **release 未重建/未覆盖（符合 PM 约束）**：`target/release/httpx-server.exe` **9,878,528B / `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`**（15:09:25）；`httpx-client.exe` **5,801,984B / `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`**（13:10:34）——在 SE 测试/探针前后复核均未变。**旧 release 仍包含 D01/D02 缺陷，须修复后由 PM 统一重建/新 RC；不要用旧 release 对 t119 做 QA 通过结论。**
- SE 未运行 `build --release` / `smoke.ps1` / `verify.ps1`；仅运行 debug 目标与 debug 构建。为独立探针运行了 `scripts\cargo.ps1 build -p httpx-server`（debug，exit0），`target\debug\httpx-server.exe` 复核为 16,721,920B / `6e1416517b5a58e5119380aee94027110e58136f4aa8f82493ea2982aebbc85b`（18:12:20，当前 t119 源码 debug 构建）；debug client 既有 `target\debug\httpx-client.exe` 13:02 版本（协议未改）。
- origin：`git -C D:\proxy\origin status --porcelain` 空、`diff --stat` 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`，未被修改。QA-AUTH 的 `tests/artifacts/qa-auth-*` 为 QA 自留证据，非生产源码；SE 未改。

## 2. 独立工具链复跑（仅 debug；日志 `%TEMP%\t120-tests.txt`、`%TEMP%\t120-tools.txt`）

| 命令 | 结果 |
|---|---|
| `scripts\cargo.ps1 test -p httpx-server` | exit **0**；`test result` 5 行：lib **84 passed**（18.38s）+ main 0 + cli_contract **2 passed** + `tests/wp11_e2e.rs` **2 passed**（20.57s）+ doc 0 = **88 passed；0 failed；0 ignored**；wp11_e2e 打印 `D01_LOGS_OK modules=['admin','auth','config','instance','startup'] debug_seen=8 warn_suppressed=True blocked_logged=True`（server 进程 real debug；另有既有 `F103_STREAM_OK` 回归输出） |
| `scripts\cargo.ps1 test --workspace` | exit **0**；34 个 result 行合计 **335 passed；0 failed；0 ignored**（含重新执行 server 88 与其它既有 crate 247；总计两次调用 39 行 423 passed 全部 ok） |
| `scripts\cargo.ps1 check -p httpx-server --all-targets` | exit **0**（Finished dev profile 1.73s） |
| `scripts\cargo.ps1 fmt --all -- --check` | exit **0** |
| `scripts\cargo.ps1 clippy -p httpx-server --all-targets -- -D warnings` | exit **0**；warn/error 行 **0** |
| `RUSTDOCFLAGS=-D warnings scripts\cargo.ps1 doc --no-deps -p httpx-server` | exit **0**；warn/error 行 **0** |
| `scripts\cargo.ps1 build -p httpx-server`（debug；独立探针用） | exit **0**；release 未触碰（见 §1） |
| 生产扫描（changed 7 文件） | 新增/修改生产段无 TODO/占位/panic/unwrap/expect/unsafe；`logging/store.rs` 仅既有 writer 失败 `eprintln!`（按 R-113 向 stderr 报错）及测试段 setup `expect`；`instances/mod.rs`/`middleware.rs` 命中均为测试段（≥1445 / ≥171 行）；`audit.rs`、`auth.rs`、`config_store.rs`、`layer.rs` 生产段零命中 |

## 3. D01 逐项独立核验（R-113/R-116/R-117、api-contract §4.9、config §7.1）

### 3.1 已通过（closed 部分）
- **JSONL/API 模块固定集**：`JsonlFileLayer`（layer.rs:214）调用 `canonical_log_module`；实测 API 与 `server.log` modules 均为 `access/admin/auth/config/instance/proxy/startup/tunnel` 子集；`httpx_server::bootstrap` 不再出现；`proxy` 非 access 事件保留 `proxy`、proxy access 事件→`access`；auth/login_guard→`auth`、config_store→`config`、instances→`instance`、tls/router/admin middleware/handlers→`admin`、logging→`storage`；测试 target 保留（单测与自检通过）。当前生产 tracing 显式/隐式 targets 均被映射（SE 枚举 workspace `target:` 值：admin/auth/config/instance/proxy/storage/tunnel；server 隐式 target 来自 bootstrap/config_store/tls_glue/middleware/router/auth handlers/login_guard/instances/logging 均在映射内）。**注意：仅 JSONL/API；stdout 见 F-120-01。**
- **LogRecord 扩展与兼容**：`method/path/status/duration_ms/bytes/client_ip/blocked/aborted` 均为 `Option` + `#[serde(default, skip_serializing_if=None)]`；`duration_ms`/`client_ip` 显式 rename 保 snake，其余 camelCase；`seq` 仍 `#[serde(skip)]`；旧 JSONL 缺字段可反序列化为 None；内存环形缓冲、JSONL writer、`/api/logs` 使用同一 `LogRecord`；查询过滤/分页/游标逻辑未变；`LogRecord::now` 与文件回退构造补 None。
- **访问日志真实链路（独立探针，debug server + 真实 `httpx-client` + 真实 Python 目标）**：
  - 普通请求：HTTPS 代理 `GET /ok?token=SECRET_QUERY_MARKER_119&x=1`（附 `Authorization: Bearer SECRET_AUTH_MARKER_119`、`Cookie: sid=SECRET_COOKIE_MARKER_119`）→ 200 `PROBE-OK!`（9B）。API/文件 access 记录：`level=info, module=access, method=GET, path=/ok, status=200, duration_ms=22, bytes=9, client_ip=127.0.0.1, instanceId=<实例 UUID>, blocked=false, aborted=false`；message `proxy access method=GET path=/ok status=200 duration_ms=22 bytes=9 client_ip=127.0.0.1 blocked=false aborted=false`。
  - 白名单拦截：PATCH `ipWhitelist=["10.0.0.0/8"]` 后 `GET /blocked?secret=SECRET_BLOCK_QUERY` → 403 `Forbidden: IP not allowed`（25B）。API/文件记录：`module=access, level=info, method=GET, path=/blocked, status=403, duration_ms=0, bytes=25, client_ip=127.0.0.1, blocked=true, aborted=false, instanceId=<id>`；message 同结构可读。
  - API access 记录数 = 文件 access 记录数 = 3（两次 /ok + 一次 /blocked），字段逐项相同；query/auth/cookie/blocked-query 标记在日志 API、`server.log`、审计 API/audit.jsonl 均 0 出现；路径无 query/fragment、控制字符过滤、长度截断（code review）。
  - 说明：`blocked=true` 仅在白名单拒绝时产生；普通目标返回 403 不会误标 blocked；`aborted=true` 路径由 proxy `log_access(..., aborted=true)` 产生并可由 visitor 解析（本探针未触发 aborted=true，代码复核与既有 proxy 测试保留）。
- **认证/生命周期/debug 日志**：
  - login success：`module=auth, level=info, message="admin login success username=admin client_ip=127.0.0.1"`；`middleware.rs:93` 认证成功 debug `target=admin "admin request authenticated username=admin client_ip=127.0.0.1"`（不含 session/token）。
  - login attempt debug：错误登录产生 `module=auth, level=debug, "admin login attempt username=admin client_ip=127.0.0.1"`。
  - login failed warn：`module=auth, level=warn, "admin login failed username=admin client_ip=127.0.0.1 failed_count=1 remaining=4 triggered=false locked_until=none permanent=false"`；错误口令字符串不在日志 API/文件/审计。
  - 5 次失败触发封禁后正确口令：429；日志 `module=auth, level=warn, "admin login blocked username=admin client_ip=127.0.0.1 failed_count=5 locked_until=2026-12-21T10:34:48.250Z permanent=false retry_after=60"`；既有会话被失效（401）；删除 bans.json 后 auth 模块 `bans.json` 热加载日志出现。
  - logout：204；`module=auth, level=info, "admin logout username=admin client_ip=127.0.0.1"`。
  - debug/warn：PATCH `logLevel=debug` 后 API `?level=debug` 有 4 条 debug（含 login attempt、admin request authenticated 等）；PATCH `warn` 后后续 GET 不增加日志条数（info/debug 均抑制）；回 `info` 后日志恢复且 config 更新 info 可见；e2e 自身另验证 warn 抑制/恢复与 logout/blocked。
  - 默认 info 可见：启动 startup、登录成功 auth info、失败/封禁 auth warn、config 更新 info、instance event info、bans reload auth、logout info 均实测可见。
  - 脱敏：默认口令、错误口令、会话 Cookie/CSRF（s1/s4/s5）、旧/新/轮换 token、query/auth/cookie 标记在日志 API/server.log/审计 API/audit.jsonl 均未出现；stdout 也经既有 RedactingMakeWriter 整行脱敏（t119 未改）。
- **配置/实例/bans 其它日志**：config PATCH 成功 `target=config "config updated changed_fields=..."`（仅字段名，不写值）；实例 create/update/成功 start/stop/token rotate 均通过 `audit()` 产生 `instance event action=instance.<...> result=success` info（带 instanceId）；`instance updated changed_fields=...` 也记录；bans reload 既有 info/warn 经 target 映射 auth（含 record_count/reason）。这些均已实测或代码核对——**但实例失败/原因与 stdout 的两项缺口见下。**

### 3.2 Findings（D01 未闭合部分）

| id | severity | 位置 | 问题（实测/代码证据） | requiredFix |
|---|---|---|---|---|
| **F-120-01** | **medium** | `crates/httpx-server/src/logging/subscriber.rs:149-151`（stdout `fmt_layer` 未做规范化）；对照 `logging/layer.rs:24-84,214` | **stdout 仍输出 tracing 原始 target，固定模块格式化只作用于 JSONL/API。** `build_subscriber` 的 fmt 层使用默认事件格式，未接 `canonical_log_module`；SE 独立 stdout 探针：启动日志 stdout 为 `INFO httpx_server::bootstrap: httpx-server …`，而同一事件 JSONL/API 的 `module=startup`；真实代理访问 stdout 为 `INFO proxy: proxy access instance_id=… method=GET path=/ok status=200 duration_ms=19 bytes=9 client_ip=127.0.0.1 blocked=false aborted=false`，而同一访问事件 JSONL/API 的 `module=access`、message 为重新排序的 `proxy access method=GET path=/ok status=200 …`。因此 config §7.1/R-113/R-117 的 stdout “模块、消息”未与持久化/API 使用同一固定模块名；t120 验收明确要求“startup/access/auth/config/instance/admin/storage 等映射合理且 API/文件/stdout 一致”。（auth 因显式 target=`auth` 恰好一致；bootstrap/access 不一致。） | 为 stdout fmt 层提供与 `JsonlFileLayer` 相同的模块规范化：自定义 `FormatEvent`/事件格式化层或前置 Layer，把 `module`/target 输出为 `canonical_log_module(target,message)`（startup/access/auth/config/instance/admin/storage/…），并保持 stdout 人类可读（建议 access stdout 也输出 `module=access` 与含 method/path/status/duration_ms/bytes/client_ip/blocked/aborted 的可读 message，去除原 `proxy`/完整 target 前缀）；不得改变 JSONL/API 现有字段与 stdout 脱敏；新增真实/捕获 stdout 测试覆盖 startup、auth（成功/失败）、access（/ok 与 /blocked）、config/instance，断言 stdout 模块与 API/JSONL 相同、无 legacy target、无秘密；把真实代理访问纳入 e2e 固定回归（当前永久 e2e D01 段只产生 admin/auth/config/instance/startup 模块，未产生 access/proxy，不能捕获此缺陷）。修复后 SE 复审。 |
| **F-120-02** | **medium** | `crates/httpx-server/src/instances/mod.rs:608-629`（`audit()` 日志仅 action/result；create/patch/delete 失败路径无 tracing；`start_entry` 失败 audit 调用 L960/L1001） | **R-117 实例生命周期失败日志未含原因/错误码；create/update/delete 失败无日志。** 真实探针：用双栈 `[::]:port` 占用端口后创建实例并 `POST /api/instances/{id}/start` → 409（断言通过）；审计 `instance.start` failure detail 为 `{"errorCode":"PORT_IN_USE","field":"proxyPort","name":"t120-fail"}`（正确），但对应日志 API/文件仅：`level=warn, module=instance, instanceId=<id>, message="instance event action=instance.start result=failure"`；该实例全部日志（另有 create success info）中 **`PORT_IN_USE`/`errorCode`/原因出现=false**。`InstanceManager::audit()` 的 `map(|_| tracing::{info,warn}!(\"instance event action={} result={}\", action_name, result_name))` 不读取 detail；`start_entry` bind failure 仅经该 helper 输出 warn，stop failure/delete 等亦只此；create/patch/delete 在校验（422/409 如非法字段/端口冲突/运行中删除）阶段直接返回，无任何 instance tracing（代码审阅）。R-117 明确“实例 create/update/delete/start/stop 成功与失败（含原因/错误码）”；因此 D01 的实例必要事件要求未完全闭合。 | 在实例生命周期日志中补齐失败原因/错误码且不泄密：`start`/`stop` 失败日志带 `errorCode`（如 `PORT_IN_USE`）与可读原因/字段（可复用已脱敏的 detail 摘要，仅 errorCode/field/name 等安全字段，不写 token/路径秘密）；`create/update/delete` 的业务失败（422/409/500 校验/冲突/持久化等）至少记录 `module=instance`、`instanceId`（若已存在）、`action=instance.{create,update,delete,start,stop}`、`result=failure`、`errorCode`/原因；成功路径保持现状；避免重复/刷屏，失败日志须默认 info 可见（warn/error）；补真实 API 回归断言 PORT_IN_USE failure 在 `/api/logs` 与 `server.log`（及 stdout 修复后）含 `PORT_IN_USE`/errorCode，另覆盖 create/update/delete 失败各一例；确认不泄露 token/口令。修复后 SE 复审。 |

## 4. D02 逐项独立核验（R-97/R-120、api-contract §4.10）—— closed，无 findings

- **sanitize 边界**（audit.rs:206-264）：`is_sensitive_detail_key` 规范化大小写/去 `-`/`_`，覆盖 password/passwd/token/*token/*password/*secret/session/sessionid/cookie/setcookie/authorization/proxyauthorization/privatekey；敏感键值仅当 `item.as_str()==Some("changed")` 时保留，其它任何值置 `"***"`；非敏感键递归；普通字符串再过 `redact_sensitive`。单测 `detail_sanitization_redacts_secrets_and_keeps_allowed_paths`：`tunnelToken`/`tunnel_token`/`x-csrf-token`/`X-CSRF-Token`/`access_token`/`accessToken`/`refresh_token`/`session_token`/nested.privateKey/cookie → `"***"`；`changedToken:"changed"` 保留；`tlsKeyFile` 路径、`changedFields[0]="tunnelToken"` 保留；`message` 中内联 Authorization/password 被 redact；文件落盘同样无秘密。SE 代码审查确认豁免仅精确 `"changed"` 字符串，不匹配大小写/空白/其它值，不能夹带旧/新令牌或掩码片段。
- **真实 PATCH tunnelToken**（SE 独立探针）：初始 audit `max_id=3`；PATCH `{"tunnelToken":"patched-token-PROBE-0123456789abcdef"}` 200，返回 `tunnelToken=new`；新增事件恰 2 条、target=`instance:<id>`、actor=`admin`、sourceIp=`127.0.0.1`、result=`success`：`id=4 instance.update detail={"changedFields":["tunnelToken"],"tunnelToken":"changed"}`（不是 `"***"`）、`id=5 instance.token.rotate detail={"rotated":true}`；顺序 update→rotate（id 递增）；审计 API 与 `audit.jsonl` 均不含 old/new token。实例状态保持 running；旧客户端被断开（connectedClients 1→0）。
- **新令牌生效**：以新 token 启动第二个真实 `httpx-client` → connectedClients=1；经代理 `GET /ok?after=token` → 200 `PROBE-OK!`；随后 PATCH 白名单（产生一次正常 `instance.update`，changedFields 含 ipWhitelist，用于 access blocked 测试）。
- **显式 rotate 不重复/不漏**：`POST /api/instances/{id}/token/rotate` 200，返回 token3（与 old/new 均不同）；新增审计仅 1 条 `instance.token.rotate`（`id=7, detail={"rotated":true}`），无新增 `instance.update`；累计 update=2（PATCH token + PATCH 白名单）、rotate=2（PATCH token-induced + 显式 rotate）；旧 client2 断开；审计 API/文件均无 token3/old/new。
- **语义无回归**：`patch`/`rotate_token` 的锁（op_lock→topology→persist）顺序、校验→写盘→内存提交→running 时 `update_hot`+`close_all_clients`→释放锁→审计的顺序与 t111 一致（仅新增 token_changed 的第二个 rotate 审计及日志插桩）；`changedFields` 由实际新旧配置差异计算；无变化 PATCH 仍直接返回不审计；显式 rotate 仍单事件。既有实例单测/真实 e2e（88/335 passed）无回归。
- **审计持久化/失败语义**：`AuditStore::append` 仍逐事件追加并 sync_data，成功响应在两次 append 完成后；审计失败仍 500（既有语义）。两次 append 各自同步、无批量事务：若极少数写失败发生在第二次，第一条 update 已落盘、第二次 rotate 失败会使 PATCH 返回 500（此前仅一次 update 审计时不存在“第一条成功第二条失败”窗口）；属磁盘故障边界，正式环境正常路径通过，列为低风险观察而非 finding（见 §5）。

## 5. 观察/残余风险（低级别，不单独作为退回 finding；修复时可一并考虑）

- **D01 stdout 消息格式**：即便只修 module，stdout 默认 fmt 的 access 字段顺序/格式仍与 JSONL 的 `access_message` 不同（stdout 先 `instance_id=... method=...` 再 message；API message 是 `proxy access method=...`），建议 F-120-01 修复时让 stdout 可读格式与 canonical message 对齐或明确文档；至少模块/关键字段一致。
- **永久 e2e 覆盖边界**：`tests/wp11_e2e.rs` 新增 D01 段验证 admin/auth/config/instance/startup 模块、auth 事件、debug/warn、banned、logout、bans reload；但它没有真实代理访问（access/proxy/tunnel）与 stdout 断言，因此未能发现 F-120-01，也未覆盖 instance PORT_IN_USE 失败日志（F-120-02）；建议把 SE 探针场景（/ok 200 与 whitelist /blocked 403、stdout 捕获、PORT_IN_USE 失败日志）固化到永久真实测试，并保留 aborted=true 覆盖（可在 proxy 既有测试/新层单测中验证 `aborted` 字段 true）。
- **模块兜底**：`canonical_log_module` 对未映射 target 返回原样（测试 target 保留是必要的）；当前生产显式/隐式 target 均已映射；未来新增 crate/第三方 tracing target 需同步映射或在写入前兜底归一，避免固定集漂移。
- **sanitize `changed` 豁免范围**：豁免按值精确匹配且作用于所有敏感键（如 password/token/privateKey 的值恰为 `"changed"` 也会保留）；当前 admin 口令非 `"changed"`、token 为随机 43 字符、审计 pass 不记录用户输入口令，未发现可利用泄漏；若希望进一步收紧可仅对契约白名单键（如 `tunnelToken`）保留 `changed`，但非当前阻断项。
- **两次审计追加非原子**：如上，仅极端磁盘写失败时可能 update 成功/rotate 失败且响应 500；后续如需更强事务性可提供 batch append（一次 fsync），非当前契约/阻断项。
- **旧 release**：`c280…`/`7a05…` 在 SE 全程未改，仍含 D01/D02 原缺陷；须待 F-120-01/02 修复并 SE 复审通过后由 PM 统一重建 release、冻结新 RC、QA 定向/全量复测及 TSE/Java 复验（新二进制上 Java 差分最终需按 PM/TSE 决定重跑；旧 t111/t112/t115/t117/t118 历史证据不改写）。
- 旧 JSONL 记录保留其原 module 字符串（历史事实不回溯改写）；新记录按固定模块写；查询/分页/脱敏/文件回退由既有测试与本次 335 passed 验证通过。

## 6. 结论与门禁

| 项 | 状态 |
|---|---|
| D02 实例令牌审计（R-97/R-120） | **closed（SE 独立 API/文件/单元/探针验证通过）** |
| D01 日志子系统（R-113/R-116/R-117） | **主体已修**：JSONL/API 模块固定、access 结构化字段（/ok 200、/blocked 403、无 query/敏感值）、auth 成功/失败/429/blocked/logout、debug 可查、warn 抑制/恢复、bans/config/instance success、脱敏均实测通过；**未闭合 F-120-01（stdout 模块/格式未规范）与 F-120-02（实例失败日志缺少 errorCode/原因；create/update/delete 失败无日志）** |
| 范围/快照/回归 | 仅 9 文件相对 t111 变更；其它 server 30 文件、root/Cargo.lock/scripts/web/其它 crate/契约/origin 未改；release 未覆盖；debug 测试 88/335、check/fmt/clippy/doc 全过；e2e 真实 debug 通过；无新回归 |
| **SE t120 结论** | **`findings`（不签 pass；2 项 medium：F-120-01/F-120-02）**；修复新任务（待 PM 建；backend-control，需允许触及 `logging/subscriber.rs`、`instances/mod.rs` 及相关单测/e2e/README）→ SE 复审 → PM 重建 release/新 RC 冻结 → QA 定向/全量复测 → TSE/Java 复验 → 最终三签；在此之前不得把 t119 视为已通过、不得用旧 release 宣称 D01/D02 已修复；SE 不代签 PM/TSE，不宣称项目最终验收。 |

*SE 独立评审 t120 · 2026-12-21 · D02 closed；D01 主体通过但 F-120-01（stdout 模块不一致）与 F-120-02（实例失败日志缺 errorCode/原因）medium 未闭合 → findings，不签 pass；仅写 `docs/reviews/wp11-qa-defect-repair-se-review.md` 并追加 `review-log.md`；未改实现/测试/脚本/配置/契约/release/origin。*