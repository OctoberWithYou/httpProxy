# Review Record — t74 · WP-08 `httpx-server` 基础 SE 评审 · round 1

| 项 | 内容 |
|---|---|
| 被评任务 | `t71` WP-08 `httpx-server` 基础（owner：backend-control，status=completed；`new/crates/httpx-server/**` 22 文件 + `Cargo.lock`） |
| 评审任务 | `t74` review round 1（kind=review；reviewer：SE；attempt `8f2a0c3c-5595-492c-85a9-089e7aa3ecb1`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，09:53–10:20） |
| 适用门禁 | `quality-gate.md` v1.0；`architecture.md` §2/§6.1/§6.2/§6.5/§10.4、`config.md` §3、`api-contract`、`requirements.md` R-02…R-08/R-113/R-115/R-116/R-138/R-139/R-141、WBS WP-08 |
| 被评快照（22 文件 + 共享 Cargo.lock；评审期间哈希未变） | `Cargo.toml` 1,637B `12768fe6ca39e45e…`；`src/bootstrap.rs` 16,821B `5cafa8e5a92a4454…`；`src/cli.rs` 6,941B `29176656f4044d13…`；`src/config_store.rs` 14,443B `7f4eca0894355a8d…`；`src/lib.rs` 492B `ec8153d2c8edad44…`；`src/main.rs` 782B `0e1ff62927fb5ffd…`；`src/state.rs` 2,104B `710c1c05216416ff…`；`src/tls_glue.rs` 5,244B `b45c99aecd5ccde7…`；`src/admin/mod.rs` 346B `7c85d14e8ac1c685…`；`src/admin/router.rs` 8,933B `98766278be07af5b…`；`src/admin/security_headers.rs` 2,290B `d29e8fe9a88d19a5…`；`src/admin/static_files.rs` 26,157B `5399f0b37eeecafe…`；`src/logging/file.rs` 10,479B `736492d09793832c…`；`src/logging/layer.rs` 3,120B `5d91ad088012b060…`；`src/logging/level.rs` 3,050B `931d7a8ad48fa81b…`；`src/logging/mod.rs` 897B `bca173d9cf9a09c5…`；`src/logging/redact.rs` 6,503B `6c130fe95ab70a6c…`；`src/logging/store.rs` 30,305B `5264dd19c8ab5086…`；`src/logging/subscriber.rs` 7,650B `ec948b1b148f4a7e…`；`src/util/atomic_file.rs` 7,163B `0b30ea287fe3f23b…`；`src/util/mod.rs` 169B `f444603af07c481a…`；`tests/cli_contract.rs` 3,161B `2ab776ad85634bb8…`。共享 `Cargo.lock` 50,958B/215 name/`37f773e4ddccb766…`（与 t71 声明一致；SE 未改） |
| 环境/范围 | `origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/`；未改 `crates/httpx-server/**`、`Cargo.lock`、root `Cargo.toml`、其他实现/测试/origin |

## 1. 结论

- **SE review（round 1）：`verdict = needs_revision`（不通过；4 项 medium findings，必须修复后由 SE 复审 → TSE → PM，不可直接进入 TSE/三签）。**
- 已核实通过的部分（详见 §2/§4）：CLI/优先级/退出码、`config_store` 启动读取/默认初始化/补全/非法失败不改原文件、TLS 胶水调用 httpx-tls、静态托管（真实文件优先、RSC 点分路径泛化映射、缺失 `*__next.*` 直接 404 不回退、`path.html`→`index.html`、防穿越、MIME/缓存/HEAD/405）、安全头/未知 `/api` 404 骨架、socket2 双栈（IPv4 优先 + IPv6 可降级；显式单栈）、日志环形缓冲/查询过滤分页/轮转/文件回退/有界队列/丢弃计数/写入失败隔离、atomic_file、无 TODO 占位/无外部输入 panic/unsafe、6 处诊断 eprintln 合规；`test -p httpx-server` **27 lib + 2 cli_contract = 29 passed**、build 产出 debug exe 11,574,272B、fmt --all/check/clippy `-D warnings`/doc 全 exit 0、tree 295 行 socket2 为直接依赖（0 reqwest/aws-lc/openssl）。
- **但存在以下必须修复的 WP-08 基础性缺陷（F-01…F-04，均 medium）**：

### F-01（medium）stdout 日志层绕过脱敏：`password=...`/`Authorization`/`Cookie` 等秘密原样输出到 stdout（违反 R-115 / architecture §10.4）
- **位置**：`new/crates/httpx-server/src/logging/subscriber.rs:59-65,75-78`（`fmt::layer().with_writer(stdout).with_ansi(false)` 直接挂到 registry）；对比 `logging/store.rs:218-219` 只在 `LogStore::append` 对 `record.message` 调 `redact_sensitive`；`logging/layer.rs:76-93` 把原始 `visitor.message` 交给 store，stdout fmt 层则自行格式化原始 tracing 事件。
- **问题**：`init_logging`（生产）把未脱敏的 tracing 事件写 stdout（服务管理器/控制台日志）；只有内存缓冲、JSONL 与查询输出经过 `redact_sensitive`。t71 自己的测试 `logging::subscriber::tests::log_level_reload_filters_events_and_jsonl_layer_preserves_fields`（subscriber.rs:101-103）就向 `tracing::info!` 传入 `"visible-info password=SECRETPW"`，但 `build_subscriber(..., std::io::sink)` 丢弃了 stdout 输出，测试只断言 store 中没有 `SECRETPW`，因此 stdout 泄漏未被发现。R-115（P1）明确要求任意级别日志及持久化文件中 admin 口令/Wookie/csrfToken/tunnelToken/Authorization/Cookie 等不得以明文出现；architecture §10.4 要求输出前 redact 兜底。同样，`tracing::info!(token = "...")` 等字段也会由默认 fmt 层原样打印（store/layer 虽丢弃未知字段，stdout 仍输出）。这是防御性脱敏承诺的实际缺口，不是仅测试缺口。
- **requiredFix**：让 stdout 输出同样经过脱敏（例如自定义格式化层/`MakeWriter` 包装：整事件格式化为文本后、或按完整行缓冲后调用 `redact_sensitive` 再写 stdout，不能对 fmt 分块写入的中间片段逐块脱敏，以免 `pass` 与 `word=` 被分块绕过；同时只输出允许的字段或对整行做兜底）；新增使用可捕获 `MakeWriter`（内存缓冲/Vec）对 `build_subscriber`/`init_logging` 输出断言的测试：`password=SECRETPW`、`token="..."`、`Authorization: Bearer ...`、`Cookie: ...` 等秘密在 stdout 输出中不得出现，而普通文本仍输出；保留 store/JSONL/查询脱敏断言。建议同时把 Cookie/Set-Cookie 多值（`; ` 分隔）纳入兜底并加测试；不得以“业务代码不应传秘密”为由关闭 stdout 兜底（R-115 是绝对要求）。

### F-02（medium）优雅关闭顺序与设计相反：listener 与 MetricsService 共用 `process_cancel`，收到信号即先停指标服务，再等待在途请求
- **位置**：`new/crates/httpx-server/src/bootstrap.rs:239-245`（`process_cancel` 创建，`MetricsService::start(..., process_cancel.child_token())`）、`:271-276`（listener 也传 `process_cancel.child_token()`）、`:301-317`（注释声称“停止接受新连接/等待在途管理请求（≤5s）…再停止后台清理/指标任务…最后 flush 日志”，但 `:303 process_cancel.cancel()` 同时取消 metrics 子令牌，`:304-309` 才 drain listeners，`:313 metrics.shutdown()` 此时指标服务早已收到取消）。
- **问题**：违反 architecture §2.4/WBS WP-08“停止接受新连接→等待在途请求（≤5s 宽限）→停止 MetricsService→flush/关闭日志”的关闭顺序。WP-08 当前仅 health/static，指标服务被取消对这两个端点表现不明显；但 WP-11 将把 `/api/metrics/*` 等 API 挂到同一 Router/AppState，在 5s 宽限内仍在途的请求会看到 metrics 服务已开始/完成关闭（最终快照入队、store 关闭、调度停止），状态不一致；而且 `metrics.shutdown()` 的位置失去“排在 drain 之后”的意义。base 生命周期契约需在 WP-08 就正确。
- **requiredFix**：拆分取消令牌：为管理 listener 使用独立 `listener_cancel`（如 `let listener_cancel = CancellationToken::new();`，spawn 时传其 child/克隆），收到信号后先 `listener_cancel.cancel()` 并 await listener drain（保留 ≤6s 外层超时/内部 5s 宽限），完成后再 `process_cancel.cancel()`（metrics）并 `metrics.shutdown()`/等待 `is_stopped()`，再取消 retention、flush/shutdown 日志；保留 `process_cancel` 仅给 MetricsService（或清晰的父子关系）。新增测试/可测试辅助证明：在途管理请求在 drain 期间仍可访问 metrics 状态且 metrics 最终快照在 drain 之后落盘（可注入慢请求/测试 Router 或提取 shutdown 编排函数）；TSE 必须用真实信号端到端验证。

### F-03（medium）管理入口 TLS 握手/HTTP 读路径无超时与连接上限，慢速/半包连接可无限占用任务与内存（违反 R-139 / AC-139.2）
- **位置**：`new/crates/httpx-server/src/tls_glue.rs:64-86`（`connections.spawn(serve_connection(...))` 无并发上限；accept 循环只受 cancel 控制）、`:107-114`（`acceptor.accept(tcp_stream).await` 没有 timeout，也不与 cancel 竞争）、`:117`（`http1::Builder::new().serve_connection(io, service)` 未设置 `header_read_timeout`/更严格头限制）。
- **问题**：客户端建立 TCP 后不发 TLS ClientHello 或只发部分字节，`serve_connection` 永久停在 `acceptor.accept().await`，每个连接持有 task + TLS 缓冲；发送慢速 HTTP 头也缺少显式读取超时（hyper 默认无 `header_read_timeout`）。攻击者可无限发起连接使 admin 入口内存/任务无界增长，违反 R-139（P1：管理入口面对非法 TLS 握手/超大头部/半包/慢速连接不得无限占用内存）与 AC-139.2；同时慢 TLS 握手连接会使优雅关闭在 drain 阶段卡满 5s 才 `abort_all`。t71 手动 smoke 只验证了明文 HTTP 立即握手失败（7 字节 TLS alert 后关闭），未覆盖慢/半包连接。此缺口在公网 HTTPS 管理口属于基础健壮性问题。
- **requiredFix**：为 TLS 握手增加超时（如 10s）且与 cancel 竞争（`tokio::select!`/timeout 包住 `acceptor.accept`，失败/超时 debug 记录并关闭）；为 hyper HTTP/1 设置 `header_read_timeout`（如 10s/与合理上限一致）并显式保留/校验头大小上限（`max_buf_size`/`max_headers`），必要时加连接并发上限（如 `Arc<Semaphore>`）防资源耗尽；超时/非法 TLS/慢头连接关闭不得影响其他连接。新增单测/集成测试：原始 TCP 连接发送部分 ClientHello 后挂起，连接在超时内被关闭且 server task 释放；原始 TLS 连接建立后慢速/不完整 HTTP 头被超时关闭；同时正常 `/api/health` 仍 200；TSE 端到端复验并记录阈值。

### F-04（medium）`logRetentionDays` 配置未真正生效：启动时先按硬编码 7 天删除旧轮转日志；每小时任务固定启动时值，热更新不生效
- **位置**：`new/crates/httpx-server/src/logging/store.rs:166-168,178-179`（`LogStore::open`/`open_with_rotation` 无条件 `cleanup_rotated_logs(&log_dir, DEFAULT_LOG_RETENTION_DAYS, now)`，`DEFAULT_LOG_RETENTION_DAYS=7` 在 file.rs:20）；`bootstrap.rs:214` 调用 `LogStore::open`，`:220` 之后才用 `values.log_retention_days` 清理；`bootstrap.rs:283-295` 每小时 retention task 把 `retention_days` 捕获为启动时快照，之后不再读取配置。
- **问题**：config.md §3 `logRetentionDays` 默认 7、范围 1–365，并要求“热生效（后续清理轮次）”。当用户配置 >7（如 30/365）以保留更多历史日志时，启动阶段 `LogStore::open` 已按默认 7 天把 7–30/365 天前的 `server.log.N` 轮转文件永久删除，随后 bootstrap 以配置值再清理已无意义；这是可复现的数据保留配置失效。另 WP-10 实现 PATCH 热更新 `logRetentionDays` 后，本任务已捕获的 `let retention_days = values.log_retention_days` 不会改变，后续每小时清理仍按旧值，热生效不成立（WP-10 虽会扩展 ConfigStore，但此处闭包/任务结构需现在修正或在 bootstrap 提供动态读取接口，否则 WP-10 必须改 WP-08 代码）。
- **requiredFix**：`LogStore::open*` 不应以硬编码默认值删除日志（改为由调用方传入 retention_days，或 open 不做清理、由 bootstrap 在配置加载后用 `cleanup_retention(values.log_retention_days, now)` 执行首次清理；测试 open 行为相应调整）；每小时清理任务改为每轮从 ConfigStore/配置 provider（或 WP-10 的更新通知/handle）读取当前 `logRetentionDays`，而不是一次性捕获；新增回归：存在 mtime 为 10 天前的 `server.log.1` 时，配置 `logRetentionDays=30` 启动后文件仍保留、配置 `=7` 或 `=1` 时按规则删除；热更新后下一清理轮次按新值生效（或为 WP-10 留下可验证的更新路径）。TSE 补启动与热更新保留期用例。

**没有 blocker；以上 4 项 medium 需修复并复审。** 其余核对通过项、非阻断观察见 §3/§4。

## 2. SE 独立验证（`D:\proxy\new`，官方 `scripts\cargo.ps1`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 单元/合约测试 | `... scripts\cargo.ps1 test -p httpx-server` | exit 0；unittests src\lib.rs **27 passed**（0.12s）、src\main.rs 0 tests、tests\cli_contract.rs **2 passed**（0.22s）、doc 0；合计 **29 passed, 0 failed, 0 ignored**（与 t71 声明一致） |
| 构建 | `... scripts\cargo.ps1 build -p httpx-server` | exit 0（dev Finished 0.40s）；`target\debug\httpx-server.exe` **11,574,272B**（mtime 09:49:21，与 t71 声明一致）；`target\release\httpx-server.exe` 为旧产物（23:02，不在本次验证范围） |
| 格式 | `... scripts\cargo.ps1 fmt --all -- --check` | exit 0 |
| clippy | `... clippy -p httpx-server --all-targets -- -D warnings` | exit 0，warning/error 0 |
| 文档 | `RUSTDOCFLAGS=-D warnings` + `... doc --no-deps -p httpx-server` | exit 0 |
| 依赖树 | `... tree -p httpx-server -e normal --prefix none` | **295 行**；`socket2` 2 行（直接依赖 + tokio 传递）；reqwest/aws-lc/openssl 0；`socket2 = "0.6"` 在 Cargo.toml 带理由注释（README 允许 crate 专用依赖） |
| 快照/共享 | `Get-ChildItem crates\httpx-server -Recurse -File` + Get-FileHash + Cargo.lock + origin | 22 文件（Cargo.toml + src 20 rs 含 admin/logging/util 子模块 + tests/cli_contract.rs）；评审期间哈希未变；Cargo.lock 50,958B/215/`37f773e4ddccb766…` 与 t71 一致；origin status/diff 空、HEAD=`d64ae14…` 未变；SE 未改实现/测试/Cargo.lock/origin |
| 源码扫描 | `TODO|FIXME|todo!|unimplemented!|dbg!|println!|eprintln!|unsafe` 等 | 无 TODO/FIXME/todo!/unimplemented!/dbg!/println!；`unsafe` 无；6 处 eprintln：main.rs:20（启动失败退出前 stderr）、static_files.rs:238（读文件失败诊断）、file.rs:193（写失败）、store.rs:189/238/244（writer 启动失败/队列满丢弃/序列化失败）——均诊断/告警用途且不含秘密/用户数据，合规；`#![forbid(unsafe_code)]`+`#![warn(missing_docs)]` |
| 手工/运行态 | t71 报告的手动 smoke（--help/--version/exit2/exit1、HTTPS health 200、3 安全头、无 CORS、明文 TLS alert 7B、dataDir 落盘） | SE 未重复启动进程 smoke（审阅报告+代码+合约测试；TSE 必须独立端到端复跑含信号优雅关闭）；t71 明确手动 smoke 用 `Stop-Process -Force` 收尾，Ctrl+C/SIGTERM 优雅关闭**无端到端实测证据** → 这是验证缺口（不是仅 TSE 建议，F-02 修复后 TSE 必须真实信号验证） |

## 3. 已核对通过项（非 findings）

- **CLI**：clap Parser；`--data-dir`（CLI > 非空 env `HTTPPROXY_DATA_DIR` > ./data；空/全空白 env 视为未设置）、`--admin-bind` IP 字面量校验、`--admin-port` 1–65535、`--static-dir`；`--help/-h`、`--version/-V` exit 0；未知/缺值/0/65536/abc/主机名/带端口/空白 bind exit 2；main 用 `error.exit_code()`，bootstrap 错误 stderr+exit 1；CLI 覆盖不写回 server.json（指针/pending_restart 验证）。
- **config_store 骨架**：缺失→默认 `ServerConfig` 原子写盘并追加换行；已有合法→**不重写原始字节**、缺失字段 serde 默认补全、未知键收集 warnings（前向兼容）；顶层非 object/JSON 语法/类型/范围/TLS 成对性（`validate_server_config`）失败→`ConfigError::Invalid`（exit 1）且不改原文件；有效 admin bind/port/TLS 路径从 values/CLI override 计算，effective 与 values 分离；metrics_db_path=<dataDir>/metrics/metrics.db、static_dir 运行时路径、started_at；`metrics_settings` 投影 7 项；完整 PATCH/热更新留给 WP-10（未越界实现）。
- **bootstrap 启动顺序**：resolve 路径（相对 cwd 绝对化，未规范化不存在路径）→ 建 dataDir/tls/logs/audit/metrics → config → LogStore open → init_logging（reload handle）→ warnings warn/启动 info → TLS load/generate（失败即致命、不回退不覆盖）→ MetricsService::start → AppState/Router → socket2 bind（IPv4 必须成功；IPv6 失败 warning 降级；显式 IP 单栈；`set_only_v6(true)`；listen 1024；nonblocking；port 0 测试取实际端口）→ spawn serve_admin_listener → retention 任务 → 等待信号 → 关闭（见 F-02）。TLS init_crypto/load_or_generate_server_tls 用 httpx-tls；serve_admin_listener accept→TlsAcceptor→hyper HTTP/1 serve_connection(TokioIo<TlsStream>, TowerToHyperService(Router))；明文/握手失败 debug 后关闭不写 HTTP 字节；cancel 后停止 accept、在途 graceful_shutdown、5s 宽限后 abort_all。
- **static_files（26KB/652 行）**：仅 GET/HEAD（resolve 与 serve 双重 405；serve 设置 `Allow: GET, HEAD`）；raw_path 用 `uri().path()`（不含 query）；percent-decode 后拒绝 NUL、`\`、`:`、`..` 段与非法编码→400；跳过空段/`.`；canonicalize root + 逐级 canonicalize + `starts_with(root_canonical)` 防目录穿越/符号链接逃逸；根不存在/非目录/空目录/无 index→404 纯文本不暴露路径；真实文件优先（直接存在的点分文件优先）→目录 index.html→RSC→path.html→根 index.html SPA；RSC：仅当末段 `__next.<seg>.<rest>.txt` 时把末段 `__next.` 后 `.txt` 前内容按 `.` 分段映射为 `<prefix>/__next.<seg>/<...>/<last>.txt`（目录名泛化不写死；实际核对 `web/out` 布局：`instances/__next.!KGFwcCk/instances/__PAGE__.txt`、`logs/__next._tree.txt`、根 `__next.!KGFwcCk/__PAGE__.txt` 等均匹配；`_tree.txt` 无内部点由真实文件优先命中，缺失 `__next.*` 由 `requests_next` 判定直接 404 不回退 index）；path.html→index.html/目录 index/根 index 为 SPA fallback；MIME 覆盖 js/mjs/css/html/htm/json/svg/ico/txt + mime_guess 回退 octet-stream；`/assets/*` 与 `/_next/static/*` `public, max-age=31536000, immutable`，index/SPA/path.html fallback `no-cache`；HEAD 空体保留 Content-Length；读失败 500 通用消息（stderr 记录详情）；单元/路由测试覆盖正常、HEAD、SPA、RSC 泛化/缺 404、穿越、405、只读中间件安全头等。
- **router/security_headers**：`GET /api/health` → 200 `{"status":"ok","version":"0.1.0"}`；`/api`、`/api/*` 未匹配 → 404 JSON 错误信封（NOT_FOUND/API 路由不存在）；其余走静态；最外层 `security_headers` 给所有响应（含 404/405/错误）`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`；不设任何 CORS；health 无认证为 WP-08 预期（认证属 WP-09/10/11，未越界）。
- **logging（除 F-01/F-04 外）**：LogRecord camelCase（ts 毫秒 Z/level/module/message/instanceId/requestId/clientId，seq skip）；LogStore 20k 环形缓冲（RwLock/Mutex poison 恢复）、seq 单调、Append 脱敏；查询 limit 默认 100/1–500 非法 InvalidLimit、cursor base64url(ts:seq) 非法 InvalidCursor、level 最低、q 大小写不敏感 message/module、instanceId 精确、from/to 闭区间、`(ts,seq)` 降序、nextCursor 取第 limit 项；内存候选不足一页回退读全部轮转文件（时间顺序）+按 record_identity 计数去重（内存优先）；查询返回前再脱敏；错误映射 field()；文件 writer 专用线程 + sync_channel 8192 有界，满则 false→dropped_lines+首条/每千条 stderr 告警，不阻塞业务；序列化失败计数；轮转阈值 16MiB/10 个、写前按大小轮转、.1…N 顺序后移最旧删除；每条 write_all+newline+flush；写失败 stderr 一次并 state=None，下次重试 open 不退出；flush FIFO ack 5s 有界；shutdown FIFO 排空+join 幂等；启动加载已有日志尾部到内存；query 只读到有效轮转/当前文件；保留清理仅删 mtime 早于 cutoff 的 `server.log.N`（当前文件不删，retention_days.max(1)）——但存在 F-04；subscriber：registry+reloadable LevelFilter+fmt stdout+JsonlFileLayer；reload Handle 同时过滤两层，测试验证拒绝隐藏级别/切换后 debug 出现/升级 error 后 warn 隐藏/字段映射/JSONL 字段/ts 毫秒 Z；redact：键表 16 个长键优先、词首判定、`:`/`=`、引号、Bearer/Basic、分隔符；单测覆盖常见赋值/JSON/认证头等（F-01 补 stdout 与多值 Cookie 加固）。
- **util/atomic_file**：同目录隐藏临时文件（pid+nanos+counter）→write_all→sync_all→rename（覆盖）→失败清理临时文件不替换旧目标；read 缺失 Ok(None)/非 UTF-8 InvalidUtf8（错误只含路径不含内容）；单测创建父目录/覆盖/无残留/失败保留旧文件/无效 UTF8。

## 4. 观察项（非阻断，供修复轮/TSE）

- **信号优雅关闭无端到端实测**：t71 手动 smoke 用 `Stop-Process -Force`，未实测 Ctrl+C/SIGTERM 真实进程退出码 0、in-flight 请求完成、metrics 最终快照/日志落盘、监听端口释放；F-02 修复后 TSE 必须覆盖（Windows 上可用控制台 Ctrl+C 事件或等效方式；Unix SIGTERM；记录退出码与耗时）。这不是 TSE 可选项。
- **日志文件回退查询同步读全部日志文件**：`LogStore::query` 在调用线程同步读最多 10×16MiB 文件（候选不足一页时）；WP-11 接入 API 时应评估放到 `spawn_blocking`/限制每次读量；当前不作为 WP-08 finding，但 TSE 性能/并发查询时注意阻塞 worker 风险。
- **保留期任务热更新接口**：F-04 requiredFix 需同时为 WP-10 PATCH `logRetentionDays` 留出动态读取路径；否则 WP-10 必须回头改 bootstrap。另 `logLevel` 已有 reload handle，metrics provider 通过 `ConfigStore` 克隆读共享 RwLock（WP-10 更新 values 后生效）；retention 与它们不一致需修。
- **慢连接/DoS 与 TUI**：F-03 修复后建议在文档/配置记录握手/头超时与连接上限常量（如与 tunneling 10s 对齐），TSE 用原始 TCP/TLS 半包/慢头验证；不要仅在测试里依赖 hyper 默认值。
- **明文 HTTP 探测**：serve_connection 在 TLS 握手失败直接关闭（不写 HTTP 字节）已实现；t71 实测 7 字节 TLS alert 后关闭；TSE 复验并记录 HTTP client 的 handshake 错误/无 body。
- **R-115 兜底边界**：除 F-01 stdout 外，`redact_sensitive` 对带引号转义/多值 Cookie（`a=1; b=SECRET`）/非 ASCII 键等是尽力而为；业务代码仍不得传秘密（architecture §10.4 第一原则）；修复 stdout 时顺带加强多值 Cookie/Set-Cookie 脱敏并加用例。
- **t71 手动 smoke 与配置目录副作用**：t71 在临时目录验证产生 server.json/tls/logs/metrics.db(+wal/shm)/audit；TSE 需用新临时目录复跑并检查文件布局/权限/无明文秘密；`--static-dir` 默认 `./web/out` 相对 cwd，TSE 从 new 根启动验证 `/`、`/config`、`/instances`、RSC 导航与 404 不回退。
- **未越界项**：完整 PATCH/认证/CSRF/业务 API 属 WP-09/10/11，本轮不要求；`/api/health` 无认证与未知 API 404 为 WP-08 合同骨架预期。

## 5. Gate 记录（WP-08 / t74）

| 环节 | 状态 | 说明 |
|---|---|---|
| owner 自检（backend-control，t71） | 已提供（部分端到端缺口） | 22 文件 + Cargo.lock；报告 29 tests、debug exe 11,574,272B、fmt --all/clippy/doc/tree/manual smoke；SE 独立复跑 29 passed、build/fmt/clippy/doc exit 0、tree 295/socket2 直接、lock 50,958B/215/37f773e4；手动 smoke 以 Stop-Process -Force 收尾，信号优雅关闭未端到端实测（TSE 必测） |
| SE review（t74，签 1） | **needs_revision（failed）** | 4 项 medium：F-01 stdout 日志未脱敏（R-115）；F-02 listener/metrics 共令牌致关闭顺序相反；F-03 管理入口 TLS 握手/HTTP 读无超时/连接无上限（R-139）；F-04 logRetentionDays 启动默认 7 天先删旧日志 + 每小时任务固定启动值、热更新不生效。修复并 SE 复审通过前不得进入 TSE 签 2 |
| 修复轮 | **待建** | 建议修复仅限 `crates/httpx-server/**`（+必要测试/文档说明），不得改 origin/其他 WP；每项 finding 需补回归测试（stdout 脱敏捕获输出；关闭顺序可测编排/慢请求；慢 TLS/半包超时与并发上限；>7 天保留配置与热更新清理）；SE 复审通过后再交 TSE |
| TSE 验证（签 2） | **待进行（修复后）** | 必测：真实进程 Ctrl+C/SIGTERM 优雅关闭（退出码 0、in-flight 完成、metrics 最终快照/日志落盘、端口释放/降级）；F-01 stdout 无秘密；F-03 半包 TLS/慢 HTTP 连接超时关闭且 health 不受影响；F-04 保留期配置/热更新；真实 HTTPS health/static/RSC/security headers/无 CORS；明文探测；双栈/IPv6 降级（若环境支持）；dataDir 副作用；origin 未改 |
| PM 最终签署（签 3） | **pending** | 待修复 → SE pass → TSE passed |
| Gate 结论 | **SE review NOT PASSED（needs_revision，round 1）；WP-08 三签未具备** | 本记录为 SE 签 1 否决；不代签 TSE/PM；SE 仅写 `new/docs/reviews/`（本记录+review-log），未改实现/测试/依赖/Cargo.lock/origin |

*Review Record t74 · SE · 2026-12-21（WP-08 round 1，verdict=needs_revision；F-01…F-04 medium）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*