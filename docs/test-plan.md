# httpProxy Rust 重写 + Next.js 管理台 —— 测试策略、验收矩阵与测试基础设施方案

| 项目 | 内容 |
|---|---|
| 文档 ID | `TEST-HTTPPROXY-RUST-ADMIN` |
| 版本 | v1.6（2026-12-21；按 SE t123 技术裁定/PM t125 内部文档 CR 澄清：AUTH_OK 连接级快照下 4 个请求级 AUTH_OK 热字段变更由服务端断连重连生效；TLS 握手超时/失败/证书→502 vs TCP 建连超时→504 阶段边界；更新 R-82/R-84/E17/E19/E20 测试语义（等待重连+耗时断言）与负向/新增回归说明；R-01…R-160 主矩阵/统计、R-161/JD/允许差异定义/requirements 原文不变） |
| 历史版本 | v1.5（2026-12-21；按 requirements v1.1 §9.1 新增 §8.12 Java 差分 E2E 方案/矩阵/报告模板，详见 §12.3）；v1.4（2026-12-20；t24 修复轮关闭 SE t19 round 2 的 F-01-R（high）/F-04-R/F-03-R/F-06；F-02 已由 t20 交付 `new/.dockerignore` 并 closed：2,538 B、27 patterns、SHA-256 `396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b`，t20 实测 raw 505.29 MiB→received 2.89 MiB，SE t19 独立 buildx 探针 180 文件/3,195,993 B≈3.05 MiB、必需输入均在、排除目录均不在；Docker 首次实跑仍 NO-GO，待 t24 round 3 复审（t25）+ TSE 验证 + PM 签署；保留 Windows 本机验收基线） |
| 归属 / 作者 | TSE（任务 `t3`，attempt 1） |
| 唯一需求基线 | [`requirements.md`](./requirements.md) **v1.1**（`REQ-HTTPPROXY-RUST-ADMIN`；2026-12-21 增补 **R-161 / JD-01…JD-05 / AC-161.1–161.3**，R-01…R-160 语义不变） |
| 技术契约/门禁（已同步） | [`architecture.md`](./architecture.md)、[`protocol.md`](./protocol.md)（HPX3 v3）、[`api-contract.md`](./api-contract.md)、[`config.md`](./config.md) v1.0；[`quality-gate.md`](./quality-gate.md) v1.0（Code Quality Bar 与三签门禁）；[`wbs-wave2.md`](./wbs-wave2.md) **v1.2**（含 `WP-TSE-JAVADIFF`） |
| 阶段 | 方案冻结；v1.5 新增「Java 差分 E2E」方案/矩阵/脚本骨架（§8.12；用户 2026-12-21 要求，真实执行待 Rust 产品二进制就绪后由 PM 另派）；t12 测试基础设施与 Docker 隔离网段方案（可探测/可降级，不可用时只记 SKIP）已落地；三签门禁与质量证据已纳入 §6。Docker 资产评审轨迹：t17（round 1）needs_revision → t18 修复 → t19（round 2）needs_revision（F-01-R high：exec 探针原始 stdout 泄漏转义 JSON 中 csrfToken；F-04-R low：带 `.` 的 run-id 生成非法 Compose 项目名；F-03-R low：t20 后文档漂移；F-06 low：`--results-json` 任意路径；F-02 `.dockerignore` 与 F-05 closed；t20 交付 `.dockerignore`）→ **t24 修复轮关闭 F-01-R/F-04-R/F-03-R/F-06（及 down() 遗留查询异常兜底），selftest 25/25 并提交 round 3 复审（t25）**；Docker 首次实跑（OPEN-19）保持 NO-GO，须 t25 SE pass + TSE 验证 + PM 签署后由 PM 另派；矩阵 R 行/TC 映射/主责不变 |
| 读者 | qa-auth、qa-proxy、SE、backend-core、backend-control、frontend、项目经理 |
| 效力 | 本文件规定"测什么、怎么测、谁负责、用什么证据判定"。只细化需求基线，不新增/削弱验收口径；与基线冲突时以基线为准（基线 §8）。 |

> **阅读指引**：§2 策略 → §3 分工 → §4 环境与基础设施 → §5 缺陷与复测 → §6 门禁 → **§7 验收矩阵（R-01…R-160 全量，需求—测试项—负责人）** → §8 关键场景详细设计 → §9 自动化入口规划（含 t12 已落地基础设施入口） → §10 契约同步结果与剩余项 `OPEN-xx` → §11 里程碑 → §12 自检。Docker 隔离网段见 §4.10；三签门禁与质量证据见 §6.3；**Java 差分 E2E（R-161/JD-01…JD-05，新旧版本黑盒对照，M4/最终验收强制）见 §8.12**；R-161 验收补充矩阵与 JD 映射见 §8.12-0，报告模板 `docs/reports/java-diff-e2e-report.md`。
> 约定：测试项编号 `TC-<组><序号>`；待细化项 `OPEN-xx`；需求澄清 `CLAR-xx`；环境项 `ENV-xx`；风险 `RK-xx`。`AC-xx.1–xx.n` 表示该 R 的全部验收口径均纳入该测试项。

---

## 1. 目的、范围与依据

### 1.1 目的

1. 把 `requirements.md` 的 160 条需求（首版 R-01…R-144 共 484 条 AC；边界 R-145…R-160）转成**可执行、可追踪、可复现**的测试项与自动化入口；
2. 明确 TSE、qa-auth、qa-proxy 的职责边界与交接方式，使两名测试在架构/实现落地后可以立即并行开工；
3. 给出测试环境、证书、多端口、隔离、可控目标、故障注入与证据制品的统一方案，避免各自造轮子导致口径不一致；
4. 明确缺陷分级、复测口径、验收门禁与最终验收证据，支撑"P0/P1 全通过、P2 有结论、origin 只读"的完成定义（基线 §8.6）。

### 1.2 依据与效力

| 依据 | 用途 | 效力 |
|---|---|---|
| [`requirements.md`](./requirements.md) v1.0 | R/AC、§4 配置清单、§6 接口与数据形状、§7 Q 表、§9 S1–S10 | **唯一验收基线**；冲突时以它为准 |
| `architecture.md`、`protocol.md`、`api-contract.md`、`config.md`（t2 产出） | 二进制/包名、内部文件布局、协议帧格式与上限、附加字段/错误细节、日志/审计存储格式 | 只细化不改义；落地后 TSE 在 v1.1 同步（见 §10） |
| `origin/` | 仅作历史行为参照（附录 A 映射） | **只读**；不作为测试 oracle；不按旧行为（如 500、trust-all、单客户端）误判新实现 |

- 遇到基线未写明的歧义：按基线 §8.5 的裁决顺序处理，由 TSE 登记 `CLAR-xx` 发给 SE/PM，结论回写 `api-contract.md` 后再固化断言；**不得**在测试脚本里私自选一种解释当验收标准，也不得把歧义直接记为产品缺陷。
- 基线走 CR 变更时（新增 `R-161+`、修改 AC），TSE 同步更新本计划矩阵并递增版本号。

### 1.3 测试范围

**范围内**：

- 首版 R-01…R-144 的全部 AC（P0=62 条、P1=77 条、P2=5 条：R-12、R-85、R-112、R-137、R-140）；
- 边界 R-145…R-160：只验证"未越界/边界行为"（如 CONNECT→405、旧 v2 握手被拒、无用户管理入口、无 `metrics.log`、无 JVM 指标），不要求实现后续能力；
- 交付物：`httpx-server`、`httpx-client`、Next.js 静态导出前端、构建脚本、锁文件、文档、验收证据；
- 部署与运行形态：Windows 11 x64 验收机（必须）、代码与 README 的 Linux 可移植说明（P2 实机验证，可标条件项）。

**范围外**：

- `origin/` 内任何文件（只读校验除外）；不构建/不运行/不格式化 origin；
- 后续/非目标能力本身（R-145…R-160 所述功能）；
- 代替实现人员做架构/模块/代码设计；替实现人员修代码。

### 1.4 术语与结果状态

| 术语 | 含义 |
|---|---|
| TC（测试项） | 本计划最小验收单元，绑定一组 R/AC、一个主责人、一个或多个执行层与入口 |
| 断言类别 | 响应（状态/头/体）、文件（bans.json/配置/日志/审计存储）、SQLite、进程（退出码/存活/端口）、时序、扫描、浏览器 UI |
| 静默收敛（quiesce） | 指标/周期类断言前，轮询至连续两个汇总周期无新变化后再取基线与测量 |
| 轮询判定 | "≤N 秒内"以 50–100ms 间隔轮询直到上限 N 秒（另加 ≤1s 调度余量）；不得以单次 sleep 后采样作为唯一判据 |
| 注入时钟 | 仅供 Rust 单元测试使用的可控时间源（R-142），不暴露为生产 CLI/环境变量/API 开关 |
| 加速到期 | 外部编辑 `bans.json` 把 `bannedUntil` 改到过去并经热加载生效，用于替代真实等待 10 分钟档（基线 AC-24.3、R-28） |

**测试结果状态（矩阵与报告统一取值）**：

| 状态 | 定义 |
|---|---|
| `PASS` | 该 TC 的全部必测断言在记录的环境与构建上通过，证据已归档 |
| `FAIL` | 至少一条必测断言不满足基线，已登记缺陷（`BUG-nnn`）或待登记 |
| `BLOCKED` | 因前置依赖未满足无法执行（构建不可用、契约缺失、环境不可用）；需写明阻塞项与责任方 |
| `NOT RUN` | 尚未执行（须在最终验收前清零或转 `BLOCKED` 并说明） |
| `CONDITIONAL` | 仅适用于明确依赖不可控环境/外部条件的子断言；须写明条件、实测结果与对验收的影响（不得用来掩盖确定性 AC 失败） |
| `NOT MET (P2)` | 仅用于 P2 参考项未达标：记录实测值、瓶颈与是否影响功能验收，不阻断发布（基线 AC-137.2） |

> 判定规则：同一 TC 的必测断言全部通过才记 `PASS`；部分通过记 `FAIL`/`BLOCKED` 并记录已通过项。探索性观察（非 AC）不计入判定，但若发现安全/数据问题按缺陷流程登记。

---

## 2. 测试策略

### 2.1 核心原则

1. **基线驱动、AC 可观察**：每个 TC 引用 R/AC；断言只取基线固定的可观察结果（HTTP 状态/头/体、机器码、文件、SQLite、退出码、API、UI 可见文本/可访问名称）。
2. **分层左移 + 黑盒确认**：状态机、编解码、CIDR、校验、规范化、分桶等先在 Rust 单元测试层用注入时钟/直接输入穷举边界（R-142、R-142.3）；集成后的真实二进制再用黑盒 E2E 确认端到端口径。单元测试通过不能替代 E2E；E2E 通过不豁免单元层应覆盖的边界。
3. **真实组件、最少替身**：只替身"外部目标"（Mock Target）与"网络故障"（可控中继/端口占用器/探针）；被测 `httpx-server`、`httpx-client`、静态前端、真实 TLS、真实文件系统与 SQLite 一律用真实产物。
4. **不改系统时钟、不设后门**：1 分钟档真实等待（≥61s，仅在 `ban_long`/夜间/最终验收串行执行）；10 分钟档只用"外部把 `bannedUntil` 改到过去 + 热加载"加速；绝不为测试给生产代码加可关闭封禁/缩短阈值/伪造时钟的开关（R-32、R-142）。
5. **不依赖未固定细节**：不依赖未文档化的内部文件名、CSS 类名、日志整句文案；用 `error.code`、审计 `action/result/detail` 固定键、日志 `module`（config.md §7.1 固定集合）`+`关键语义词/状态码/路径/实例 ID 等稳定标记断言（实现期通过日志关键字表核对，OPEN-07）。
6. **可复现、可追踪**：每次运行记录构建指纹（提交、二进制 SHA-256、前端产物哈希）、工具版本、OS、端口、dataDir、随机种子、证据目录；失败可用同一命令+种子重放。
7. **独立性**：写实现的人不给自己做验收结论；缺陷修复后由 TSE 或另一名测试按 §5.3 复测；TSE 的自动化脚本同样要经"对自建 Mock/夹具自检"（先证明测试工具本身正确）。
8. **并行不互扰**：qa-auth 与 qa-proxy 各用独立 server 实例、独立 dataDir、独立端口段；封禁类用例严格串行且不共享 127.0.0.1 状态（RK-01）。

### 2.2 测试层次与类型

| 层 | 对象/目的 | 工具与入口 | 编写/执行 | 备注 |
|---|---|---|---|---|
| L0 静态与交付检查 | 构建产物、锁文件、`output:'export'`、源码/产物扫描（外链、硬编码口令/端口）、origin 只读、文档一致性 | TSE 脚本（`tests/scripts/build-fingerprint.ps1`、`tests/acceptance/origin_guard.py`、`tests/common/secret_scan.py`） | TSE | 每次门禁/最终验收 |
| L1 Rust 单元测试 | 封禁状态机（注入时钟 `ManualClock`）、CIDR/白名单、配置校验、HPX3 编解码/边界、请求/响应头策略、路径/方法规范化、指标聚合/分桶、bans.json 编解码与规范化、错误映射 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace --locked`（在 `new/` 下；`scripts/cargo.ps1` 由 WP-00 提供，architecture §13.3） | 开发编写并自测；TSE 审核覆盖清单并运行 | R-142 要求：封禁状态机全分支注入时钟单测；不要求等待真实 10 分钟 |
| L2 Rust 集成测试 | 进程内路由/存储原子性、协议流式编解码/背压、SQLite 写入与视图、Router/CSRF/静态回退 | `scripts/cargo.ps1 test`（`crates/*/tests`、`#[cfg(test)]`） | 开发编写；TSE 运行与抽查 | 不强制内部结构；缺口由 L3 黑盒补 |
| L3 黑盒 E2E | API、配置/持久化、封禁与热加载、实例生命周期、客户端/隧道、代理数据面、指标/日志/审计、故障注入、重启恢复 | **Python 3.13 标准库**（`unittest` + `http.client`/`ssl`/`socket`/`sqlite3`/`subprocess`，无 pip 依赖；architecture §3.1/§13.2）；真实 `httpx-server`/`httpx-client` 二进制；Mock Target；可控中继；TSE runner 标签选择 | **TSE 提供 harness/lib/fixtures/runner；qa-auth、qa-proxy 在 `new/tests/e2e/{auth,config,instances,proxy,security,restart}/` 编写与执行各自 TC** | 主体；所有断言落 `result.json`；UI 辅助的数据/API 检查也在 Python 套件 |
| L4 浏览器 UI E2E | 登录/导航/总览/实例/令牌/配置/指标/日志/审计/封禁/健壮性与可访问性 | Playwright 工程 `new/tests/e2e/ui/playwright/`（Node 24；`package.json`+锁文件；Chromium 或已装 Edge channel，桌面 1366×768+） | qa-auth 编写执行；TSE 提供配置模板与同源/存储/网络捕获工具 | 真实浏览器 + 真实后端；不使用接口 mock 生成业务数据 |
| L5 安全/健壮性/可靠性专项 | 原始 TCP/TLS 探针、HPX3 预认证/认证后畸形帧、半开/RST、慢消费者、强制杀/优雅退出、只读/坏存储注入、秘密扫描、认证/CSRF 矩阵 | TSE 工具（`tests/common/tcp_relay.py`、`pki.py`、探针、`secret_scan.py`；认证后 zstd 帧夹具用 Node 24 内置 zlib 生成 `tests/fixtures/hpx3_fixture.mjs`） | TSE 主责；qa-proxy 协作隧道/数据面探针与半开/取消场景 | 部分用例并入 qa-proxy 的 TC（矩阵标明） |
| L6 性能与容量基线 | 50 并发×15s、200 顺序、8 MiB 往返、SSE 附加延迟 | `tests/perf/baseline.mjs`（Node 24 内置模块，零第三方运行时依赖）+ 报告生成 | TSE 执行；qa-proxy 复核数据面语义 | P2 参考目标：记录数值；成功率 100%/无崩溃为必须（AC-137.1–AC-137.2） |
| L7 人工/文档评审 | README 从干净检出走查、UI 键盘/中文/布局走查、非目标边界确认、文档一致性抽查、验收报告 | 检查单 + 截图/命令证据 | TSE + qa-auth；SE 参与文档一致性答疑 | 评审记录入证据包 |

### 2.3 断言与判定方法

- **响应断言**：状态码、`Content-Type`、错误信封 `error.code`、字段/类型/默认值、`details[].field`、`Allow`、`Retry-After`、`Set-Cookie` 属性。JSON 字段用精确键/值断言；允许的附加字段不导致失败（契约允许"可增不可改名/删字段"）。
- **时序断言**：记录触发时刻与可观察时刻（同一主机单调时钟）；"≤N 秒"判定 = 轮询至 N 秒 + ≤1s 调度余量；封禁时长以响应/文件中的 `lockedUntil` 为准 ±2s；`retryAfterSeconds` 与 `Retry-After` 允许向上取整差 1；`sse` 首事件、心跳/半开、重连上限、stop 宽限（≤3s+1s）、超时映射按各自 AC 数值。
- **指标断言**：先 `quiesce()` 取基线，再产生流量，再等待 totals 收敛（连续两周期稳定且等于期望增量）；`deltas` 只用于单周期场景并先确认无跨周期；SQLite 用独立只读连接在 WAL 下查询；期望值来自 AC-111.1 台账（§8.7）。
- **文件断言**：按 `config.md` §1 固定路径：`<dataDir>/server.json`、`instances.json`、`bans.json`、`tls/self-signed.crt` 与 `self-signed.key`、`logs/server.log`（+轮转 `.1…10`）、`audit/audit.jsonl`、`metrics/metrics.db`（WAL 伴随 `-wal/-shm`）。
- **扫描断言**：按标记串全量扫描指定表面（§8.9），命中即失败；白名单例外按 `architecture.md` §11.5 与 §8.9 明列（`instances.json` 的令牌、TLS 私钥文件自身、需认证实例 API 响应、测试自身文件）。
- **浏览器断言**：以可见中文标签/按钮文字/表格列头/可访问名称（`getByRole`、`getByLabel`）定位；t2 契约未固定 `data-testid` 清单，故可访问名称/中文标签为主，若 frontend 后续在 `web/README.md` 公布 `data-testid` 可作为备用（OPEN-08，G2 校准）。禁止依赖 CSS 类名或 DOM 层级。
- **环境约束**：所有 HTTP 客户端禁用环境代理（Python 标准库 `http.client`/`urllib` 默认不走环境代理，自写连接亦不读取代理变量；Node 侧清空 `HTTP(S)_PROXY/ALL_PROXY`；子进程环境清理同类变量），目标/代理地址一律显式。

### 2.4 风险登记与对策

| 风险 ID | 风险描述 | 后果 | 预防/缓解 | 责任 |
|---|---|---|---|---|
| RK-01 | 封禁测试共享 127.0.0.1 计数/锁定而相互污染（UI、API、并发测试同机） | 假失败、错误计数、误报 | 每个 TC/浏览器 spec 启动独立 server+dataDir+端口，套件内串行；清零手段：成功登录、外部删除/改写 `bans.json`、换新 dataDir；绝不复用被封禁 IP 的服务做无关用例 | qa-auth/TSE |
| RK-02 | 指标周期、SSE、心跳、超时、重连等时间边界抖动 | Flaky、误判 | 最小合法周期（1s/10s TTL/100–300ms 超时）；`quiesce()`；以响应内时刻为准；关键时序重复 3 次；flaky 处理见 §5.3 | TSE/qa-proxy |
| RK-03 | Windows 端口 TIME_WAIT/独占、防火墙弹窗 | 启停"拒绝连接"误判、非回环不可达 | 高位动态端口+租约；stop 返回后立即验证拒绝与重新 bind；默认 `--admin-bind 127.0.0.1`；仅 R-03.1 专门用 `0.0.0.0`+非回环 IP，并登记环境前置（ENV-02） | TSE |
| RK-04 | Rust 工具链/前端依赖/网络不可用或路径不明 | 无法构建，门禁停摆 | **已由 t2 契约定位**：工具链位于 `D:\user\application\.cargo\bin`（rustc/cargo 1.100.1），统一经 `scripts/cargo.ps1` 调用（architecture §3.1/§13.3），不依赖当前 shell 的 PATH/`CARGO_HOME`；Python E2E 用标准库+unittest 无需安装；仅 Playwright 浏览器在 G1 准备（可用已装 Edge channel，OPEN-13）；crates/npm 首次构建可联网 | SE/TSE |
| RK-05 | t2 契约细节未定（协议帧、内部文件、testid、日志关键字）导致返工 | 自动化阻塞/反复改 | §10 OPEN 登记；先做不依赖协议细节的 E2E；协议级/文件级/UI 定位类断言后置并有替代路径 | TSE/SE |
| RK-06 | 半开、强杀、取消时序不可复现 | 无法证明 R-59/R-63/R-76/R-81 | 用可控中继 PAUSE/RST-TO-SERVER 与 `taskkill /F` 精确注入；每种重复 ≥3 次；观察日志/指标辅助确认注入生效 | TSE/qa-proxy |
| RK-07 | 大 Body/慢流/并发造成内存或磁盘压力 | 机器抖动影响其他用例 | 8 MiB 为功能主测；慢消费者期间样本量 ≥10 MiB 且单测串行；监控 RSS；性能用例串行且记录背景负载 | TSE/qa-proxy |
| RK-08 | 秘密扫描误报（`tunnelToken` 合法持久化在 `instances.json`、实例 API 响应；测试参数本身） | 误报缺陷 | §8.9 明确扫描表面与白名单（依 architecture §11.5）；测试脚本/制品不入扫描表面 | TSE |
| RK-09 | 浏览器自签证书、剪贴板权限、下载权限限制 | UI 用例失败 | Playwright `ignoreHTTPSErrors`；clipboard 权限仅授予专门用例并接受可复制降级提示；无下载依赖 | qa-auth |
| RK-10 | 依赖日志精确中文句子导致文案变化即失败 | 误报/维护成本 | 只断言 `module` + 关键语义/机器码/字段（实例 ID、方法、无 query 路径、状态码、`PORT_IN_USE` 等）；日志关键字清单在 OPEN-07 固化 | TSE/qa-auth |
| RK-11 | 验收机存在系统代理/VPN/占用端口 | 请求被代理、端口占用误判 | 客户端禁用环境代理；端口租约+启动前检测；不假设 443/8443/9443 可用（除专用零配置用例外）；外部占用仅由测试自己注入并记录 | TSE |
| RK-12 | 修复引入回归、修复窗口外旧构建混测 | 漏回归/证据失真 | 每次可测构建记录 SHA-256；缺陷关闭前核对修复构建；修复批次后 TSE 跑 smoke+影响面回归；最终 RC 全量重跑 | TSE |

### 2.5 测试设计约束（不得依赖，基线 §8.7）

- 未在 §4/§6/`api-contract.md` 固定的内部文件名、日志精确文案（R-83 白名单体与错误机器码除外）、CSS 类名、实现语言内部结构；
- 未固定的分页游标格式（只把 `nextCursor` 当作不透明值回传）、审计 `id` 的内部生成方式（只要求唯一、有序、重启后递增）、指标内部线程/采样实现；
- `origin` 的旧行为：500 空体、trust-all、单客户端、等待首个客户端、JVM 指标字段、`metrics.log`（见基线附录 A.3）。

### 2.6 需求/契约变更控制

1. 对基线语义的修改走基线 §8.4 CR（提出者写 R/AC、现状、期望、影响；PM 确认；SE 更新基线并递增版本）。
2. 测试发现歧义 → TSE 登记 `CLAR-xx`（编号、R/AC、歧义点、各方理解、SE 答复、影响 TC、结论回写文档），答复前相关断言标 `BLOCKED(CLAR)` 而非 FAIL。
3. 契约文档（t2）新增的附加字段/细节由 TSE 在 v1.1 中转为具体断言或测试缝；不得改变 R/AC 的可观察口径。
4. 新增需求 `R-161+` 追加到矩阵对应组并指定主责，版本递增。

---

## 3. 角色、职责与协作

### 3.1 分工总表（与任务合同一致）

| 角色 | 测试职责 | 本计划交付物 | 不负责 |
|---|---|---|---|
| **TSE** | 测试策略/计划/验收矩阵；测试基础设施与自动化（harness、Mock Target、测试 PKI、可控中继、探针、UI/perf 脚手架、指标对账 oracle、秘密扫描、证据打包、追踪矩阵维护）；自动化入口编排；安全/健壮性/可靠性/性能基线执行；**最终验收**（S1–S10、证据包、验收报告、origin 只读核验）；缺陷仲裁与 CLAR/OPEN 跟踪；FLAG：不替实现做设计、不修产品代码 | 本计划；`new/tests/` 工具与脚本；`report.json/md`；追踪矩阵；验收报告 | 代替开发实现；单方面豁免 P0/P1 |
| **qa-auth** | 组 B 登录/会话/递增封禁/`bans.json` 持久化与热加载；组 C 控制面（实例 CRUD/校验/运行中更新/状态观测/删除）；组 F 配置全量可管与生效语义；组 H 日志（API/级别/关键事件）；组 I 审计；组 J 前端交互与可用性（UI E2E）；组 A 中 R-02/R-09/R-11；R-149/R-157/R-159 边界 | 对应 TC 的自动化脚本、执行记录、缺陷单与复测记录；UI 探索性测试记录 | 数据面/隧道专项 |
| **qa-proxy** | 组 D 无界面客户端/隧道/多客户端/断连重连；组 E 代理数据面语义；组 C 运行时生命周期（启动/停止/端口释放/运行时互斥/隔离/重启恢复/管理面优先/并发串行化/令牌-端口绑定）；组 G 指标数据正确性（流量→快照/SQLite 对账）；R-95 令牌轮换生效；性能场景执行与数据面复核；组 L 数据面边界（CONNECT、Upgrade、旧协议、无 mTLS 等）；**回归套件负责人** | 对应 TC 的自动化脚本、协议/数据面专项记录、性能记录复核、回归清单与结果 | 管理台功能专项 |
| SE / 架构 | 契约文档与 OPEN 裁决、CLAR 答复、变更控制 | 契约澄清结论 | 执行测试/出验收结论 |
| backend-core / backend-control / frontend | 实现、自测（含单元测试）、修复缺陷、提供可测试缝与稳定构建 | 可测构建（附构建指纹）、单元/集成测试、修复说明 | 给自己做最终验收 |
| PM | 里程碑与豁免批准、CR 批准、资源/网络授权协调 | 豁免/变更记录 | 技术设计/执行测试 |

> 组 G（指标）与组 C（生命周期）跨"控制面/数据面"：按上表拆分主责，避免同一 R 两个负责人；协作用例在矩阵备注中写明（如 R-47 主责 qa-auth，数据面计数变化由 qa-proxy 在 TC-D04 中同步验证）。

### 3.2 需求组覆盖归属总表

| 组 | 需求范围 | 主责 | 协作/自动化支持 | 说明 |
|---|---|---|---|---|
| A 交付/入口/静态托管 | R-01…R-12 | **TSE**（R-02、R-09、R-11 主责 qa-auth） | qa-auth 协助 UI/首次使用 | 构建/证书/CLI/退出/静态回退/Windows 由 TSE；首次启动与数据持久化/封禁时钟由 qa-auth |
| B 管理员认证/封禁 | R-13…R-33 | **qa-auth** | TSE：注入时钟单测审核、热加载/并发/轮询 helper；R-14 归 TC-K07（TSE 秘密扫描） | 核心 P0 区，严格串行套件 |
| C 实例模型/生命周期 | R-34…R-51 | 控制面 R-34…38、R-42、R-43、R-47、R-51 → **qa-auth**；运行时 R-39…41、R-44…46、R-48…50 → **qa-proxy** | 互相在对方 TC 中提供交叉确认（如 R-42 热生效后由 qa-proxy 复验转发目标；R-47 计数由 qa-proxy 验证连接变化） | 端口/绑定/并发/重启归 qa-proxy |
| D 客户端/隧道 | R-52…R-65 | **qa-proxy** | TSE：中继、PKI、原始探针；R-95 映射至 TC-D14 | 含令牌修改/轮换驱逐（R-95） |
| E 代理数据面 | R-66…R-85 | **qa-proxy** | TSE：Mock Target 端点、原始 TLS/HTTP 探针、慢消费者与 RSS 采样 | 含 R-146/R-147 边界 |
| F 配置全量可管 | R-86…R-98 | **qa-auth**（R-95 → qa-proxy/TC-D14；R-97 → qa-auth/TC-I03） | TSE：热生效时限/故障注入辅助 | 配置 API 与配置页（R-89/R-130 合并 TC-F04） |
| G 指标 Metrics | R-99…R-112 | R-99…R-106、R-111、R-112 → **qa-proxy**；R-107…R-110 → **TSE** | TSE 提供记账/对账 oracle 与 SQLite 校验；qa-auth 验证指标页（R-131/TC-J07） | 流量类口径归 qa-proxy；存储/历史/队列/故障隔离归 TSE |
| H 日志 | R-113…R-117 | **qa-auth**（R-115 → TSE/TC-K07 秘密扫描） | TSE：秘密标记注入与扫描 | 日志页 R-132 在 J |
| I 审计 | R-118…R-123 | **qa-auth** | TSE：秘密扫描、故障注入 harness | 含 R-97 映射 TC-I03 |
| J Next.js 管理前端 | R-124…R-136 | **qa-auth** | TSE：构建/静态产物/同源/无外链/秘密扫描支持；R-130 合并 TC-F04 | 全 UI E2E + 可访问性 |
| K 非功能/安全/测试性/交付 | R-137…R-144 | **TSE**（R-140 并入 TC-A01；R-141 并入 TC-A10；R-156 → qa-proxy/TC-K08） | qa-proxy：性能/数据面安全场景执行与复核；qa-auth：R-138 页面可见项协助 | R-14/R-115/R-160 并入 TC-K07 |
| L 后续/非目标边界 | R-145…R-160 | 见 §7.L 逐条 | — | 仅边界验证 |

### 3.3 工作流与交接

1. **TSE 先交付基础设施**（§4、§9）：Mock Target、PKI 生成、端口租约、进程管理、轮询/静默 helper、原始探针、对账 oracle、Playwright 配置模板、运行脚本与 `result.json` 模板。工具先对自建样例自检（例如 Mock Target 自测端点、PKI 自测握手）后交付。
2. **开发交付可测构建**：开发提交后提供构建指纹（二进制/前端产物哈希、提交号、已知限制）。TSE 跑 `smoke`（TC-K09：S1–S4 主干 + 环境预检）；通过后公告"可测版本 build-X"，qa-auth/qa-proxy 才开始写结果；失败则退回并给出阻断缺陷。
3. **测试编写与执行**：qa-auth/qa-proxy 按 §7 领取 TC，用例脚本与结果落 `new/tests/` 与 `artifacts/<run-id>/`；每个 TC 产出 `result.json`（tc、R、build、verdict、断言列表、证据路径、缺陷号）。TSE 审核断言是否忠实于 AC（防止放水或过严），并维护矩阵汇总。
4. **缺陷路由**：功能缺陷登记给对应实现 owner（数据面 backend-core / 控制面 backend-control / 前端 frontend），抄送 TSE；按 §5 模板与分级。歧义不记缺陷，转 `CLAR-xx`；契约缺失转 `OPEN-xx`。
5. **修复窗口与复测**：实现修复后进入"待复测"，由 TSE 或另一名测试（交叉复测：qa-auth 的缺陷可由 qa-proxy 复测，反之亦然；基础环境/安全类由 TSE 复测）按 §5.3 执行；通过后关闭并更新矩阵。
6. **状态同步**：每完成一轮执行，qa-auth/qa-proxy 向 TSE 提交"TC 结果清单 + 缺陷清单 + 阻塞项"；TSE 汇总给 PM（进度、覆盖率、风险、OPEN 关闭情况、豁免请求）。具体同步频率听 PM 安排，不改变分工。

### 3.4 并行与工作量安排（建议）

- **端口段约定**（仅约定，不强制）：qa-auth 动态端口倾向 21000–29999，qa-proxy 30000–39999，管理端口 ephemeral 41000+；由端口租约统一分配避免撞车。
- **并行**：两人各起独立 server 进程；封禁/指标/性能等对时序或全局状态敏感的套件各自串行；UI 套件与 API 套件可在不同 server 上并行。
- **探索性测试**（两名测试各承担、TSE 汇总）：qa-auth——全部页面键盘走查、弱网/刷新/退避、表单非法值组合、连续登出登录；qa-proxy——随机畸形请求、20 轮启停、并发乱序、长 SSE、慢消费者、客户端反复强杀。探索发现按缺陷流程登记，不替代 TC。

---

### 3.5 三签门禁下的角色顺序（quality-gate.md v1.0，立即生效）

- **三签 = SE 代码/架构 review（verdict=pass）+ TSE 验证（passed）+ PM 最终签署（approved）**；owner 自检（Self-check）是进入评审的前置必备材料。任何 WP/修复/脚本/文档任务、每个 review 任务、里程碑 M0–M4、最终验收均须走完 `owner 自检 → SE review pass → TSE 验证 passed → PM 签署`，**缺一签不得算通过**；AgentTeams 任务 `completed` ≠ 门禁通过；口头确认/截图/仅一方同意均无效。
- **顺序不可跳**：SE review 未 pass 前 TSE 验证门不启动（TSE/QA 可提前准备测试资产与编写用例，但不得签“通过”）；评审任务（含 t6/t7/t16）也须 TSE 核验评审证据/范围/命令可复现性后签署验证结论，再由 PM 签署关闭。
- **签字只对签字时的快照有效**：SE pass 后若实现/契约/脚本又有改动，SE 签与后续 TSE 签失效，须退回 SE 复审后再由 TSE 复验；旧轮记录保留不可篡改。
- **TSE 在门禁中的职责**（quality-gate §5.3）：在最终快照上独立执行/复核 test-plan 与验收矩阵（可采信 qa-auth/qa-proxy 的原始命令与缺陷单，但结论由 TSE 负责）；提交 `acceptanceResults[]`/`commandsRun[]`（实际命令、退出码、证据位置）；核对 SE pass 后代码有无再改动、质量命令证据（Rust fmt/clippy `-D warnings`/test/build；前端 `npm ci`/typecheck/lint/build；脚本回归；测试代码 TQ-01…TQ-04）；任何 P0/P1 未解释失败不得签通过；P2 记录结论；写入 `docs/reviews/` 与 `docs/acceptance-report.md`。TSE 验证通过仅为第二签，不代替 PM 最终签署。
- **qa-auth / qa-proxy**：测试代码同样受 quality-gate TQ-01…TQ-04 约束（断言独立来自 R/AC/契约、覆盖边界/错误/取消/安全/脱敏、独立 dataDir/动态端口/清理、确定性轮询而非长 sleep、失败可诊断、命名/结构/必要注释清晰、无占位或跳过用例；skip/xfail 必须注明理由并让 SE/PM 知情）；SE 对测试质量的 finding 按 blocker/high/medium 阻断 pass。测试准备可先于 SE pass 进行，但验收结论以三签为准。
- **归档**：`docs/reviews/<task>-r<round>.md`、`docs/reviews/milestone-M0.md…M4`、`docs/reviews/final-signoff.md`、`docs/reviews/review-log.md`、`docs/acceptance-report.md`（最终报告必须含三签栏位；缺签不得标注 PASSED）。

## 4. 测试环境与基础设施

### 4.1 验收机与工具链现状（2026-12-20 实测，作为最终验收报告环境基线）

| 项 | 现状 | 备注 |
|---|---|---|
| OS | Microsoft Windows 11 家庭版 中文版，10.0.26200（x64） | 最终报告记录 `winver`/BuildNumber；R-10/R-141 验收平台 |
| Node / 包管理 | Node v24.13.0；npm 11.6.2（产品前端按 architecture K-17/§10.5 使用 **npm + `web/package-lock.json`**、Next.js 16；pnpm 虽可用但不作为前端构建链） | 前端构建 + Playwright 运行期（仅构建/测试用，生产管理台不依赖 Node）；Node 24 内置 `zlib` zstd 可用于 HPX3 认证后帧夹具 |
| Python | 3.13.15；标准库 `unittest`/`http.client`/`ssl`（OpenSSL 3.0.21）/`sqlite3`（SQLite 3.50.4）/`socket`/`subprocess` 作为 E2E harness；已装 `cryptography 51.0.1` 仅用于测试 PKI 生成（architecture §3.1/§13.2 推荐 stdlib + unittest，**不需要 pytest/httpx/zstandard**） | `tests/e2e/**` 零 pip 依赖；`tests/e2e/ui/playwright`（Playwright）为唯一 npm dev 依赖 |
| SQLite CLI | `D:\user\application\phone\android-sdk\platform-tools\sqlite3.exe` 可用 | 测试主用 Python `sqlite3`，CLI 作独立复核 |
| Rust | **已由 architecture §3.1 定位**：`rustc 1.100.1 (20ddd0171 2026-11-25)`、`cargo 1.100.1`，工具链 `stable-x86_64-pc-windows-msvc`，实际在 `D:\user\application\.cargo\bin`、`D:\user\application\.rustup`；本机环境变量 `CARGO_HOME/RUSTUP_HOME` 指向不存在的 `D:\user\application\rust\...` 且 cargo 不在 PATH → **所有 Rust 命令经 `new/scripts/cargo.ps1`**（强制设置 `CARGO_HOME=D:\user\application\.cargo`、`RUSTUP_HOME=D:\user\application\.rustup`、`PATH` 后转调 cargo；由 WP-00 提供） | VS2022 MSVC 可用；`rusqlite bundled`、`ring` 可编译；避免 aws-lc-rs（无 cmake/nasm） |
| 浏览器 | Microsoft Edge（`C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe`）已安装；Chrome 未安装 | Playwright 用锁定版本 Chromium 或 `channel: 'msedge'`（优先 Edge channel 免下载；在 `tests/e2e/ui/playwright/README` 记录） |
| Git | 2.55.0.windows.3 | origin 只读校验 |
| 其他 | 无 k6/autocannon；性能脚本用 Node 24 内置模块（或锁定的 `autocannon`，如安装获批） | 压测脚本自研可控，避免额外服务 |

> 环境预检脚本（`new/tests/scripts/preflight.ps1`，TSE 提供）：检查端口空闲（9443 及默认端口）、经 `scripts/cargo.ps1` 取 cargo/rustc 版本、node/npm/python 版本、kill 残留测试进程、清理过期临时目录、校验代理变量、确认 `HTTPX_*` 路径与 `scripts/cargo.ps1` 存在；输出 `env.json` 入证据包。

### 4.2 测试资产布局（规划）

> 落位 **`new/tests/`**（architecture §4 已把 `tests/**` 划归 TSE/qa-auth/qa-proxy；Cargo workspace 在 `new/` 根，`crates/*` 为产品代码，`tests/` 不属于任何 crate）。`docs/test-plan.md`、`docs/acceptance-report.md` 归 TSE；测试资产不属于产品实现；`artifacts/`、`tests/e2e/ui/playwright/node_modules/`、缓存一律不入库（G1 核对 `.gitignore`，OPEN-15）。

```
new/tests/
├─ README.md                      # 如何跑各入口、标签说明、环境变量、故障注入 helper 用法
├─ common/                        # TSE 维护的公共 harness（qa-auth/qa-proxy/TSE 共用；WBS 的 tests/common）
│  ├─ config.py                   # 路径/环境变量解析（唯一适配点，见 §9.1）
│  ├─ harness.py                  # 进程夹具/端口租约/artifacts/登录/轮询/原子写/快照 quiesce
│  ├─ http_raw.py                 # 标准库 http.client/ssl/socket：TLS 客户端、原始 HTTP/1.1 收发
│  ├─ pki.py                      # 测试 CA/叶证书/过期/错配/损坏材料（cryptography），见 §4.4
│  ├─ probes.py                   # HPX3 预认证原始帧构造、TLS 版本矩阵、畸形 HTTP、恶意隧道连接
│  ├─ metrics_oracle.py           # 指标台账/对账 helper，见 §8.7
│  ├─ secret_scan.py              # 秘密扫描，见 §8.9
│  └─ runner.py                   # 标签装饰器 @tag("auth","p0",...) 与按标签选择执行
├─ e2e/                           # Python 3.13 stdlib + unittest（零 pip 依赖）
│  ├─ auth/  config/  instances/  ui/  security/      # qa-auth（管理面/UI 数据检查）
│  ├─ proxy/  restart/                                # qa-proxy（数据面/断连重连/重启/性能场景）
│  └─ ui/playwright/              # Playwright 工程（Node）：package.json + package-lock.json、
│                                 # playwright.config.ts、specs/{login,session,overview,instances,config,metrics,logs,audit,bans,robustness,static}.spec.ts
├─ fixtures/                      # 共享夹具（WBS tests/fixtures）：mock_target.py（可控目标，见 §4.5）、
│  │                              # tcp_relay.py（可控中继，见 §4.6）、hpx3_fixture.mjs（Node 24 内置 zlib zstd
│  │                              # 构造认证后非法帧）、golden/（固定输入/期望哈希）
├─ perf/                          # baseline.mjs、sse_latency.mjs（Node 内置模块，零第三方依赖）
├─ acceptance/                    # run_profile.py（编排）、summarize.py（report.json/md）、
│                                 # check_matrix.py（160/48 覆盖校验）、origin_guard.py、secret_scan 入口
├─ scripts/                       # preflight.ps1、build-fingerprint.ps1、verify-origin.ps1
└─ artifacts/                     # 运行输出（gitignore），按 <run-id>/<TC>/ 分目录
```

> 与 architecture §4 / WBS 目录的关系：Python 套件按 WBS 放入 `tests/e2e/{auth,config,instances,proxy,security,restart,ui}`；`tests/common/`、`tests/fixtures/`、`tests/perf/`、`tests/acceptance/` 同名对齐；Playwright 工程作为 qa-auth `tests/e2e/ui/**` 下的 Node 子工程（TSE 提供配置模板与捕获工具）。路径所有权见 architecture §4.2：测试不改生产代码，发现缺陷走缺陷流程。

### 4.3 进程、端口与数据隔离

- **每个 TC（或 module fixture）独立 server**：二进制为 `new/target/release/httpx-server.exe`（由 `scripts/cargo.ps1 build --release --locked` 产出）；启动参数 `--data-dir <tmp>/<run>/<tc>/data --admin-port <lease> --admin-bind 127.0.0.1 --static-dir <abs new/web/out>`（或 cwd=`new/` 用默认 `./web/out`）；需要实例的用例通过 API 创建实例（`proxyPort`/`tunnelPort` 由 `port_allocator` 向 OS 申请空闲端口后释放再分配，冲突重试）。除零配置/默认视图用例外，**不使用 9443/443/8443** 默认端口。
- **CLI 覆盖与 `pendingRestart`（config.md §2.1/§11）**：测试普遍用 `--admin-port <lease>` 启动全新目录时 `values.adminPort=9443`、`effective.adminPort=<lease>`、`pendingRestart` 含 `"adminPort"`（契约预期，不是缺陷）。因此：AC-87.1 的"全新启动 `pendingRestart=[]`"用例须**不带** `--admin-port/--admin-bind` 覆盖运行（唯一占用默认 9443 的串行用例，preflight 确认空闲，仅 `--data-dir` 与 `--static-dir`）；其余用例接受初始 `pendingRestart` 差异，并在断言中按 `values` vs `effective` 精确计算。
- **端口租约**：`port_allocator` 以文件锁/单进程集中分配 + 申请即探测；已分配端口记录在 `artifacts/<run>/ports.json`；worker 间不共享端口；测试结束校验全部释放（失败仅告警并记录）。
- **进程管理**：记录 PID、命令行、启动时刻、日志路径；stdout/stderr 重定向到 `artifacts/<run>/<tc>/server.stdout.log` / `server.stderr.log`（客户端同理）；teardown 顺序：尝试优雅停止 → 超时 `taskkill /T /F` → 校验端口释放；异常退出保留现场（配置、dataDir 副本、日志）。
- **数据隔离**：每个 TC 独立 `dataDir`（默认跑完删除，失败或 `--keep-artifacts` 时保留）；不共享 `bans.json`、配置、SQLite；目录名含用例 ID 与随机后缀；用例间不依赖执行顺序（`ban_long` 串行套件内部除外，需显式声明）。
- **环境变量隔离**：子进程默认清除 `HTTP_PROXY/HTTPS_PROXY/ALL_PROXY/NO_PROXY` 等代理变量（仅 `HTTPPROXY_DATA_DIR`、`HTTPPROXY_TUNNEL_TOKEN` 在专门用例中注入）；Python 测试客户端直接 `http.client.HTTPSConnection`/自写 socket，不读取代理环境；Node 测试清空同类变量；Playwright 不配置全局代理；防止宿主机代理/VPN 截获 loopback 请求。
- **多源 IP（R-20/AC-20.1、R-33、R-83）**：按 config.md §2.2，`adminBind` 为通配 `0.0.0.0`/`::` 时绑定 **IPv4 `0.0.0.0:adminPort` + IPv6 `[::]:adminPort`（`IPV6_V6ONLY=true`）** 两个独立 listener，实例端口同样双栈通配 → 默认配置下 `127.0.0.1` 与 `::1` 均可作为独立来源 IP 访问同一服务端（AC-20.1 用 `127.0.0.1` 与 `::1`；AC-20.4 的 IPv4-mapped 归一由 `httpx-types::net` 单测 + 若可达的 mapped 连接补充）。测试时管理/实例端口不要用 `--admin-bind 127.0.0.1`（会只监听 IPv4）对需要 ::1 的用例；多 IP 用例使用默认通配或显式确保双栈。若某环境 IPv6 不可用，记录 `CONDITIONAL(环境)` 并由 TSE 用 `127.0.0.2` 源地址方案替代并写明。
- **共享宿主机测试**：性能/慢消费者/大 Body/并发用例标 `heavy`，串行执行；任何用例不得依赖公网；`127.0.0.1` 以外的访问仅用于 R-03.1 非回环可达性（取本机活动网卡 IP；若防火墙拦截，登记 ENV-02 由 TSE 协调放行或记录条件项）。

### 4.4 TLS 证书、信任与 PKI 方案

- **测试 PKI 生成器**（`tests/common/pki.py`，用已装 `cryptography 51.0.1`，仅生成到 `artifacts`/临时目录，不入库私钥）：
  | 材料 | 内容/用途 |
  |---|---|
  | `ca.pem` / `ca.key` | 测试根 CA（仅测试信任；不安装进系统根） |
  | `server-good.pem/.key` | 叶证书 SAN：`DNS:localhost`、`IP:127.0.0.1`、`IP:::1`；用于 `tlsCertFile/tlsKeyFile` 正例与 `httpx-client --tls-ca ca.pem --server-host localhost` 正例 |
  | `server-localhost-only.pem/.key` | SAN 仅 `DNS:localhost`；用于"主机名不匹配 → 客户端退出码 3"（连接 `127.0.0.1` 或 `--server-host 127.0.0.1`） |
  | `target-good.pem/.key` | Mock Target HTTPS 端口叶证书（测试 CA 签发，系统不信任）→ 默认 `targetTlsInsecure=false` 校验失败 502；热改 `true` 后 200 |
  | `expired.pem/.key` | 已过期叶证书（若实现要求证书有效期校验则启动/握手失败；客户端校验失败 → 退出码 3） |
  | `mismatch.pem` + `server-good.key` | 证书与私钥不匹配 → 配置保存 422 / 启动失败（R-04、R-91） |
  | `corrupted.pem`、缺失文件 | 解析失败/重启启动失败明确报错、非静默回退 |
  - **契约规则（config.md §8，已固定）**：自定义 PEM 证书链按叶→中间顺序（根可选）；私钥 PEM 支持 PKCS#8 / PKCS#1 / SEC1；`tlsCertFile/tlsKeyFile` 相对路径相对 `dataDir` 或绝对路径；测试生成的材料用 ECDSA P-256（或 RSA 2048）PKCS#8，覆盖证书链（CA + 叶）与单叶两种形态；保存时/启动时校验可读、可解析、配对（`with_single_cert`）。
- **默认自签证书（R-04.1）**：固定路径 `<dataDir>/tls/self-signed.crt` 与 `self-signed.key`（PEM，ECDSA P-256 或 RSA 2048 由实现固定并在 README 记录；PKCS#8）；读取 `.crt` 计算 DER SHA-256 指纹，TLS 握手抓对端证书指纹须一致；SAN 含 `DNS:localhost`、`IP:127.0.0.1`、`IP:::1`，有效期 3650 天。HTTPS 测试客户端用"不校验 + 指纹核对"或把该 PEM 作为信任锚；`httpx-client` 对自动自签默认应失败退出码 3（AC-53.1），`--insecure` 成功；`--tls-ca ca.pem` 正例用 `server-good` 配置（测试 CA 签发）。自签文件损坏/不配对 → 启动失败退出码 1 并提示（配置 §2.3）。
- **三面共用证书**（R-04/R-91.2）：管理入口、实例 `proxyPort`、`tunnelPort` 握手出示同一证书指纹（自定义 PEM 场景）；保存配置→`pendingRestart`→重启→三面均为新指纹。
- **浏览器**：Playwright `ignoreHTTPSErrors: true`（仅测试态），不修改系统信任库；不依赖 `--ignore-certificate-errors` 全局参数。
- **私有材料管理**：测试 CA 私钥/服务端私钥仅存在临时目录；证据包与报告不粘贴私钥内容；秘密扫描中的 `PRIVATE KEY` 检查排除产品自己的 `<dataDir>/tls/self-signed.key` 与配置的 `tlsKeyFile` 文件本身（它们按设计含 PEM 私钥），只检查 API/日志/审计/指标/静态产物/错误响应。

### 4.5 可控目标服务（Mock Target）规格

独立测试进程（建议 Python `asyncio` 手写 HTTP/1.1 原始解析，避免框架自动加头/解压/改写），监听三个地址：

- `127.0.0.1:<targetPort>`（HTTP 主端口，实例 `targetPort` 指向它）；
- `127.0.0.1:<targetTlsPort>`（HTTPS，`target-good` 测试 CA 叶证书，`targetScheme=https` 场景）；
- `127.0.0.1:<controlPort>`（仅测试用的控制 API，**不经过代理**，不计入指标）。

**解析要求**：保留原始 request-target（含大小写/重复斜杠/`%2F`/空 query `?`）、请求行方法原文、头部原始顺序与重复项（如两条 `X-Multi`、两条 `Set-Cookie` 响应）、请求体原始字节；响应按脚本逐字节写出并 flush；支持 chunked 响应/无 Content-Length 的流式响应；支持 RST（`SO_LINGER=0`）。

**控制 API**：`GET /health`；`GET /stats`（每路由命中计数、并发峰值、最近请求的方法/原始 target/头部列表/body 长度与 SHA-256、目标侧观测的连接数与对端关闭事件、每个 gate 的放行状态）；`POST /reset`；`POST /release?gate=<name>`；`GET /emits`（SSE 各事件实际写出时刻，`time.monotonic_ns`，用于首事件延迟断言）；`POST /config`（设置 gate/延迟）。

**路由表（`/__test` 以外的普通路径；测试用 `__test` 命名空间，避免与业务路径混淆）**：

| 路由 | 方法 | 行为 | 主要用途 |
|---|---|---|---|
| `/ok` | GET | 200，固定 10 字节体 `0123456789`，`X-Target: ok` | 基本转发、计数口径 |
| `/a` | GET | 200，恰好 100 字节体（`A`×100），`Content-Type: text/plain` | AC-111.1 台账 |
| `/b` | POST | 200，恰好 20 字节体；回显收到体长/SHA | AC-111.1 台账（请求体 50 字节） |
| `/echo` | 任意 | 200 JSON：`method`、`rawTarget`、`headers`（有序二元组列表）、`bodyLen`、`bodySha256`、`acceptEncoding`、`host` | 路径/方法/头/体保真、开放代理 |
| `/bytes?n=&seed=` | GET | 200 `application/octet-stream`，确定性伪随机 n 字节（`random.Random(seed).randbytes(n)`，期望哈希由测试端同算法计算） | 响应保真、大 Body 下载、空/压缩体之外的二进制 |
| `/hash` | POST | 200 JSON `{len, sha256, headHex, tailHex}` | 大 Body 上传校验 |
| `/status/<code>?body=&ct=` | GET | 指定状态码与体；`/redirect`=302+`Location`；`/cookies`=200 + 自定义头 `X-Resp` + 两条 `Set-Cookie`；`/hop`=响应含 `Connection: X-Remove` + `X-Remove: 1`、`Keep-Alive`、`Upgrade`、`Proxy-Authenticate`、自定义头 `X-Keep` | 响应状态/头保真、目标 4xx/5xx 透传 |
| `/gzip` | GET | 200，`Content-Encoding: gzip` + 预生成 gzip 字节（请求不带 `Accept-Encoding` 也返回；记录收到的 `Accept-Encoding`） | 不透明传输/不自动解压/不自加 AE |
| `/br` `/deflate` | GET | 同上，对应编码字节 | R-72 编码族 |
| `/empty200` `/204` `/304` | GET | 空体 200 / 无体 204 / 304（保留 ETag） | 空体语义 |
| `/sse` (`?events=3&gapMs=60&gate=`） | GET | `Content-Type: text/event-stream; charset=utf-8`；立刻写头与各事件并 flush；每事件恰 10 字节（`data: 00\n\n`、`data: 01\n\n`、`data: 02\n\n` 各 10 字节：`data: `(6)+两位序号+`\n\n`(2)；测试端与目标共用同一常量）；默认事件间隔 ≥50ms（契约建议 30–50ms，保证 3 事件对应 3 个 `SSE_CHUNK`/`sse.events=3`）；支持"写事件 1 后等待 gate/延迟再写后续"；正常结束以 HTTP/1.1 chunked 终止块 | SSE 时序、结束、指标、压缩 |
| `/sse/mixedcase` | GET | `Content-Type: Text/Event-Stream` 触发流式 | R-75.2 大小写 |
| `/sse/infinite` | GET | 持续产出（默认每事件 64 KiB，间隔可配），直到对端关闭或 release；记录写失败/对端关闭时刻 | 慢消费者、取消、限额占用 |
| `/sse/abort` | GET | 发 2 个事件后强制 RST/关闭底层连接 | 目标异常结束（R-76.2） |
| `/json` | GET | `application/json` 200 完整响应 | 非 SSE 整包对照 |
| `/slow?ms=` | GET | 等待 ms（不阻塞其它连接）后 200 固定体；支持按请求参数延迟实现乱序 | 并发乱序、限额、宽限 |
| `/hang` / `/hang-headers` | GET | 收到请求后阻塞直到控制端口 release/测试断开（`/hang-headers` 不写任何响应头） | 在途请求/停止宽限、响应头超时 504、派发后杀客户端 |
| `/release-hang`（控制端口） | POST | 释放所有阻塞请求 | 清理 |
| `/count` | POST | 非幂等：每次 `seq += 1` 返回 JSON `{seq, len, sha256}`（`Cache-Control: no-store`） | 多客户端不广播/不重试、并发唯一序号 |
| `/sse-count` | GET | 类似 `/count` 的 SSE 版本：流开始时分配 seq 并作为事件发出 | 并发 SSE 关联 |
| `/close-before-headers` | GET | 读完请求后不写任何字节直接 RST | 502 目标失败（响应头前） |
| `/malformed` | GET | 写出非法 HTTP 响应字节后关闭 | 畸形响应 → 502 |
| `/close-mid-body` | GET | 200 + 大 `Content-Length`，写一部分体后 RST | 响应体中途截断（不可伪装成功） |
| `/delay-body?ms=` | GET | 200 + Content-Length，发一半体后 sleep 再发剩余 | 响应体传输中断场景配合 |
| `/slow-upload?ms=` | POST | 逐步慢读请求体并记录读到的字节与停止时刻 | 取消传播/413 不读取过量 |

> 说明：表中 `/a`（100B）、`/b`（请求体 50B/响应 20B）、`/sse`（3 事件×10B=30B，默认间隔 60ms）的精确字节与 AC-111.1 台账对应；api-contract §5.4 明确 `sse.events` 按下游写出的 `SSE_CHUNK` 块计数，故目标逐事件 flush 且留间隔是 3 事件=3 块的前提；`/blocked` 不落在目标上（白名单拦截发生在入口，目标计数应不变）。所有目标数据面计数通过控制端口读取，**不经过 `proxyPort`**，避免污染被测指标。

### 4.6 网络故障注入与原始探针

| 组件 | 能力 | 用于 |
|---|---|---|
| `tcp_relay.py`（每个客户端可配一个） | 监听本地端口 → 透明转发到实例 `tunnelPort`（TLS 原样透传，字节计数/帧突发计数）；控制：`PAUSE`（双向停止转发=静默半开）、`FREEZE_S2C`/`FREEZE_C2S`、`RST_TO_SERVER`（`SO_LINGER=0` 关闭，模拟 RST）、`CLOSE_BOTH`（FIN）；`GET /stats` 返回各方向字节/突发数 | 心跳半开检测（R-59）、客户端强杀/断连（R-63/R-81）、多客户端分发归属观测（R-62 两客户端各经中继，处理量>0）、旧令牌连接失败 |
| 进程强杀器 | Windows `TerminateProcess`/`taskkill /T /F /PID`（客户端、服务端、残留清理） | 强杀客户端/服务端、R-08.3、R-63.1、R-81 |
| 优雅信号助手 | 服务端/客户端均监听 `tokio::signal::ctrl_c`（Windows Ctrl+C/Ctrl+Break；architecture §2.4、config.md §6.3）。自动化用 `ctypes` 调 `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid)`（子进程以 `CREATE_NEW_PROCESS_GROUP` 启动，且继承/新建控制台），或等价控制台助手；TSE 在 G1 验证对真实二进制有效（OPEN-02） | R-08、R-60.4、客户端退出码 0 |
| 端口占用器 | 绑定并监听指定端口（IPv4/IPv6），独占模式；释放接口 | R-40、R-44、R-46.3、R-91.3、R-127.5 |
| 原始 TLS/HTTP 探针（Python ssl+socket） | 明文到 TLS 端口、TLS 版本矩阵（min=max=1.2/1.3 成功；1.0/1.1 失败）、随机字节/错 ClientHello、畸形请求行、超大头部、慢速半包、原始机读请求（absolute-form、重复头、chunked 请求体）、原始响应解析（保留重复头/边界） | R-03、R-66、R-67、R-68、R-69、R-138、R-139 |
| 隧道原始探针（HPX3 v3，protocol.md 已固定） | 预认证明文：通用帧头 10 字节 = `u8 type + u8 flags + u32 streamId + u32 length`（大端）；`CLIENT_HELLO` type `0x20`、streamId=0、flags=0，payload = `bytes(4)"HPX3" + u16(3) + u8(1) + bstr(token) + bstr(clientId)`，总长 ≤512；`SERVER_AUTH_OK` `0x21` ≤1024、`SERVER_REJECT` `0x22` ≤512。原始探针可：发错魔数/错版本/`0x01` 作为首帧/超长 length（如 `0xFFFFFFFF` 不分配）/保留 flags/非零 streamId/截断帧/10s 不发送完整 HELLO/旧 Java `HPX2` 前缀；**合法 `CLIENT_HELLO` 后读取明文 `SERVER_AUTH_OK`** 解析 `targetScheme/targetHost/targetPort/compressionLevel/heartbeatIntervalSeconds/maxRequestBodyBytes/…`（用于连接级配置断言）。认证后帧位于 zstd 流内：由 `tests/fixtures/hpx3_fixture.mjs`（Node 24 `zlib.zstdCompressSync`）压缩构造未知 type/超限 length/保留 flags/重复 streamId 等帧 → 服务端应关闭该隧道、移出在线、进程存活 | R-54.4、R-139.1、R-139.3、R-145、R-58/R-94（连接级压缩级别）、R-59（连接级心跳） |
| 慢消费者 | 原始 TLS socket 读响应头+首事件后停止读取（缩小接收缓冲），期间目标持续产出 ≥10 MiB；采样 `process.rssBytes` 与 OS 工作集 | R-77、R-65.3 读循环不被阻塞（配合并发快请求） |

### 4.7 时钟、时间加速与容忍表

| 场景 | 方法 | 判定容忍 | 备注 |
|---|---|---|---|
| 1 分钟封禁触发与到期（R-22/R-24.1/R-26.2 等） | **真实等待**：轮询至 `lockedUntil+1s` 再请求；仅 `ban_long` 套件 | `lockedUntil` ≈ 第 5 次响应完成时刻 + 60s（±2s）；`Retry-After` 与 `retryAfterSeconds` 一致（±1 向上取整） | 可用一次完整 S2 长流程复用 60s 等待；夜间/最终验收执行 |
| 10 分钟封禁（R-24/R-25） | 外部把 `bans.json` 中该记录 `bannedUntil` 改为过去（保持 `failedCount`）→ 100ms 轮询热加载生效（≤2s） | 热加载 ≤2s(+1s)；记录仍保留累计档位 `active=false` | 不真实等待 600s、不改系统时钟（基线 AC-24.3 授权） |
| 永久封禁（R-25） | 计数序列 11–14 → 15；无需等待 | 同 AC-25.1–AC-25.4 | 结束后外部删记录/清零恢复 |
| 状态机全分支（R-142.3） | Rust 单元测试注入时钟：每个边界前后 1ms/1s，锁定内尝试不计数不延长、成功清零、重启持久化由集成覆盖 | 精确（确定性时钟） | 不依赖 E2E 时间 |
| 会话 TTL（R-17.3） | `PATCH sessionTtlSeconds=10`（最小值）→ 新登录 → 等待过期（轮询 `expiresAt`/实际时间 + 余量） | `expiresAt` ≈ 登录时刻 + 新 TTL（±1s） | 既有会话保持原到期 |
| 心跳（R-59） | 实例 `heartbeatIntervalSeconds=1`（**连接级参数**：在建立客户端连接前设置/创建实例时设置；改后仅新隧道连接生效，protocol §10/architecture K-07；**t123/t125 CR：仅修改 heartbeatIntervalSeconds 不得强制断开既有隧道；既有连接保持建连值，新客户端/重连后的新连接采用新值**）；空闲 5s；半开用中继 PAUSE | 半开移除 ≤ 2×1+2 = 4s；正常 FIN ≤2s | 新客户端随后可连；可用原始 `CLIENT_HELLO`→`SERVER_AUTH_OK` 核对协商值 |
| 重连（R-60.2） | 服务端重启（实例 `desiredState=running`） | 客户端 ≤35s 内恢复且请求成功 | 退避序列容忍少量抖动 |
| 目标超时与阶段边界（R-82/R-84；t123/t125 CR） | `targetResponseHeaderTimeoutMs=300` 对 `/hang-headers`（PATCH 后须等待重连生效）；`targetConnectTimeoutMs` 小值（如 200ms）对不可达/黑洞 TCP 地址；`https` 目标指向仅 accept 不回 ServerHello 的明文/挂起端口（配置 `targetConnectTimeoutMs=1000` 与默认 10000ms 条件项） | 响应头超时 **504 GATEWAY_TIMEOUT**（约 0.3–2s；等待重连后同客户端进程新请求）；**TCP 尚未 established** 的建连超时→**504**（若 OS 立即返回拒绝/不可达而非超时→**502** 并记录实际，条件项）；**TCP 已 established 后 TLS 握手超时/失败/证书失败→502 BAD_GATEWAY**（`TARGET_TLS_ERROR`；1000ms 约 1.0–1.2s、≤4s；默认 10000ms 约 10s 返回 502 不挂起；明文 handler 收到 0 HTTP 请求）；TCP 拒连/DNS/不可达→**502**；总预算为 TCP+TLS 共享 `targetConnectTimeoutMs` 同一 deadline | 10.255.255.1/黑洞可达性依赖环境标条件项；证据记录实际耗时与阶段；不得把 TLS 握手超时判作 504 或降低 AC-84.3 |
| stop 宽限（R-41.2） | 目标 `/hang` 在途时 stop | stop 响应 ≤3s+1s；随后端口拒绝 | 在途请求以错误/中断结束 |
| 指标周期（R-90.3、R-100…） | `metricsIntervalSeconds=1`；最小步进 1s | 新 `ts` 步进约 1s；≤3s 内可观察 | `quiesce()` 后取基线 |
| 热生效（R-90/R-93/R-95 等） | 保存成功后 50–100ms 轮询 | ≤2s(+≤1s 余量) | 从响应成功时刻起算 |
| 实例热字段：请求级 vs 连接级（R-42/R-58/R-59/R-84/R-94；t123/t125 CR） | **请求级（新请求 ≤2s 生效）**：`name`、`ipWhitelist`、`tunnelToken`（旧隧道被断开 ≤2s；旧令牌立即失效/需新令牌）、`maxRequestBodyBytes`、`maxConcurrentRequests`、`targetConnectTimeoutMs`、`targetResponseHeaderTimeoutMs`、`targetTlsInsecure`。其中 **4 个 AUTH_OK 缓存字段** `maxRequestBodyBytes`/`targetConnectTimeoutMs`/`targetResponseHeaderTimeoutMs`/`targetTlsInsecure` 在 running PATCH **实际值变化**时：服务端 `update_hot` 后主动关闭该实例既有隧道（`close_all_clients()`），既有客户端进程不退出、按既有退避（首等 1s）用同一 token 自动重连，认证成功后取新 `SERVER_AUTH_OK` 并按新值重建转发器/编解码上限；**验证必须等待重连**（`connectedClients` 恢复/重试新请求；PATCH 200 后 ≤2.2s 内同客户端进程新请求成功并记录实测耗时）；重连窗口内允许短暂 503 `NO_CLIENT_CONNECTED`、旧连接在途请求按断连/不重试终止（不要求窗口内每次请求 200）；实例不重启（state=running、since/desiredState/token 不变、不产生 token.rotate 审计、instance.update changedFields=实际变化字段）。**连接级（architecture K-07 / protocol §9–§10）**：`compressionLevel`、`heartbeatIntervalSeconds` 由新隧道连接的 `SERVER_AUTH_OK` 下发，既有隧道保持建连值；**仅这两字段单独 PATCH 时必须不触发断连**（connectedClients 不跌、在途 SSE/大响应不中断，仅新建/重连后连接采用新值）。`ipWhitelist`/`maxConcurrentRequests`/`name` 变化不触发断连；no-op PATCH 不触发；`tunnelToken` 按既有立即失效+断开旧隧道（自动重连旧客户端 AUTH_FAILED 退出 2，符合 R-95）。 | 连接级字段以“新客户端/重连后的新隧道 + 原始 `SERVER_AUTH_OK` 字段 + 快照 `tunnel.compressionLevel`（实例当前配置值）”验证；请求级字段用**同一客户端进程**在等待重连恢复后的新请求验证并打印耗时；4 个 AUTH_OK 字段以重连后新 AUTH_OK/新上限/新超时/新 TLS 行为的可观察结果验证；负向用例：仅 `compressionLevel`、仅 `heartbeatIntervalSeconds`、仅 `ipWhitelist`、仅 `maxConcurrentRequests`、仅 `name`、no-op PATCH 均不强制断连。 | 不把“既有连接内切换级别/AUTH_OK”作为期望；重连后自然升级；旧测试“PATCH 后立即在同一旧连接请求并只判 504”属假通过（旧 5000ms 快照仍会拖到 5s），E20 必须等待重连并断言耗时窗口（见 §8.6/§8.7 R-82/R-84/R-85 行）。 |
| 保留期清理（R-108.4 / H01 / I06） | **日志/审计**：清理任务在启动时+每小时（config.md §7.1/§7.2）→ 停止服务端、预置旧 mtime 的轮转日志文件/旧 `ts` 的审计事件行后重启，验证清理（当前日志文件不删；审计文件原子重写）。**指标**：写线程每小时清理四表（architecture §10.3），首个周期是否立即清理由实现决定（G1 验证）：`metricsRetentionDays=1` + 直连 SQLite 插入 `ts=now-2d` 旧行（四表），启动后观察一个写周期；若首周期不触发，则需运行至清理或由 SE/PM 接受在报告中标注"保留期清理未在测试窗口内实测（代码评审+单测佐证）"（OPEN-10） | 旧行/旧文件过期项删除、新数据保留、业务不中断 | 不等待真实小时级窗口；按契约"启动+每小时"或"写线程每小时" |
| 延迟/大小分桶（R-102） | 目标是可控的固定延迟/字节数；桶边界用单元测试精确覆盖（10/50/100/500/1000/5000ms；1024/10240/102400/1048576B） | E2E 选远离边界的值（如 5B、2048B）；边界值由单测 | 避免调度抖动导致跨桶误判 |

### 4.8 证据与制品

- `artifacts/<run-id>/`：`env.json`、`build.json`（git 提交/二进制 SHA-256/前端导出目录哈希/依赖版本/Node/Rust/Python/OS 版本）、`ports.json`、`report.json`、`report.md`；
- `artifacts/<run-id>/<TC>/`：`result.json`（tc、R、build、verdict、assertions[{ac, expected, actual, passed, at}]、defects[]、duration）、`steps.log`、`requests.jsonl`（脱敏：Authorization/Cookie/password 不回写）、`responses/`（失败时保存关键响应）、`server.stdout.log`/`server.stderr.log`、`client-*.log`、失败时 `data/` 快照（bans.json、配置、日志/审计文件、metrics.db 副本）、UI 的 `trace.zip`/截图/console 日志；
- 证据保留策略：失败必留；通过默认仅留结果与摘要（`--keep-artifacts` 全留）；最终验收运行全留并归档；大文件（8 MiB payload 等）不落库，仅落哈希；
- 脱敏：测试中使用的真实默认口令只出现在测试脚本请求构造处与说明文档；证据中不粘贴密码/会话/完整令牌（实例 API 响应摘录可保留但最终报告脱敏）。

### 4.9 依赖与可复现

- **Python（L3/L5）**：仅标准库（`unittest`、`http.client`、`urllib.parse`、`ssl`、`socket`、`sqlite3`、`subprocess`、`threading`、`concurrent.futures`、`hashlib`、`gzip`、`json`、`tempfile`、`ctypes`）；无 `requirements.txt`/pip 安装步骤。`tests/common/pki.py` 使用本机已装的 `cryptography 51.0.1` 生成测试证书（若未来环境无该库，可改用 Node 24/`openssl` 预生成；仅 PKI 工具用，不影响 E2E 主流程）。
- **Node（L4/L5 夹具/L6）**：Playwright 以 `tests/e2e/ui/playwright/package.json` + `package-lock.json` 固定 devDependency（安装一次，浏览器可用已装 Edge channel `channel: 'msedge'` 或 `npx playwright install chromium`）；`tests/fixtures/hpx3_fixture.mjs` 用 Node 24 内置 `node:zlib` 的 zstd（用于认证后压缩帧夹具）；`tests/perf/*.mjs` 用内置 `http`/`https`/`worker_threads`/`perf_hooks`，零第三方依赖。
- **产品构建依赖**：Rust 首次构建拉取 crates.io（`Cargo.lock` 锁定）；前端 `cd new/web; npm ci; npm run build`（`web/package-lock.json` 锁定，architecture §3.1/§13.3）。网络仅在首次构建/安装 Playwright 时使用；运行期测试不访问公网。
- **PowerShell**：验收机只有 Windows PowerShell 5.1（无 pwsh 7）；所有脚本用 `powershell -NoProfile -ExecutionPolicy Bypass -File <脚本>` 调用；Rust 统一经 `scripts\cargo.ps1`（不依赖当前 shell 的 `CARGO_HOME/RUSTUP_HOME/PATH`）。手工 HTTPS 探测用 `curl.exe -sk`（本机 curl 8.23.0 可用；README 示例以 WBS 为准，不依赖 PowerShell 7 的 `-SkipCertificateCheck`）。
- **制品忽略**：`tests/artifacts/`、`tests/e2e/ui/playwright/node_modules/`、Playwright 浏览器缓存不入库；由 WP-00 的 `.gitignore` 增补（G1 核对，OPEN-15）。

---

### 4.10 Docker 隔离网段 E2E 能力（可选增强；Windows 本机方案保留且为主验收路径）

**定位与当前探测状态（2026-12-20，t24 定稿）**：用户授权 TSE 启动本地 Docker 做隔离网段系统级 E2E。探测时间线：`CLI_MISSING` → `DAEMON_UNREACHABLE` → `READY`（client=server 29.10.2，Docker Compose v5.8.1；实时以 `docker_env.py --json` 为准，daemon 曾因安装器 headless 验证短暂重启而波动）。`docker compose -f tests/fixtures/docker/docker-compose.yml --env-file <tmp>/.env config -q` 静态校验 exit 0（7 服务、5 个 `internal: true` 网络、无宿主端口、无 privileged/socket，子网符合设计）。**t12、t18 与 t24 均只做静态/计划/离线自检，未构建镜像、未 `compose up`、未执行任何场景；无 Docker PASS 记录，Docker 场景不得记 PASS。** 评审轨迹：SE t17（round 1）needs_revision（F-01/F-02/F-03/F-04/F-05）→ t18 修复 F-01/F-03/F-04/F-05 + 后台/非交互 CLI 约定，t20（backend-control）交付 `new/.dockerignore` 关闭 F-02 → **SE t19（round 2）结论 needs_revision**：F-01-R（high，`compose()` 在 exec_probe 返回前把 `docker compose exec` 的原始 stdout 写入 transcript；probe_tool 的 `text` 字段是转义 JSON 响应体，含 `\"csrfToken\"`，原 CSRF 正则与 `_secrets` 均未覆盖）、F-04-R（low，带 `.` 的 run-id 生成非法 Compose 项目名）、F-03-R（low，t20 后文档漂移）、F-06（low，`--results-json` 任意路径）；F-02、F-05 closed。**t24 修复轮已关闭 F-01-R/F-04-R/F-03-R/F-06（含 down() 遗留查询异常兜底）**：详见下节约定与 `docs/reviews/t12-test-infra-review-r2.md`；修复后须由 SE round 3 复审（t25）pass → TSE 验证 passed → PM 签署，才由 PM 另派首次实跑（OPEN-19）。**当前 Docker 首次实跑仍 NO-GO，不得启动容器/构建镜像；Windows 本机 160 条矩阵不受影响。**

**R2 首次真实执行结果（2026-12-22，t153；覆盖上方 t24「未构建/未实跑/NO-GO」历史状态）**：在 R2 最终 RC（release server `6578fa3a…` 10,036,736B、client `bfea9af0…` 5,807,104B、web/out 65/1,087,962B/aggregate `d6ca7513…`）上由 TSE 以未改的 `docker_e2e.py`（44,835B/`d0a3739d…`）/`docker-compose.yml`（4,552B/`e22c50d4…`）/Dockerfile/`.dockerignore` 真实执行 `python tests/acceptance/docker_e2e.py --scenario all --run-id final-20261222-r2-docker-tse2 --up-timeout 2400`（04:22:27–04:28:50 +08:00，**383.4s，exit 0**）：`docker_env.py --json`/`--probe` READY（Docker Engine 29.10.2 / Docker Desktop 4.103.0 / Compose v5.8.1，Linux 容器）；真实 `compose -p httpx-e2e-20261222-042227-cf89 … up -d --build` rc=0（构建+启动 343s；容器内 `cargo build --release --locked` 3m35s；实际镜像 `httpx-e2e-rust:local` `sha256:ac9c53c280841361de6d6831459f8b6b2d2b1abd49d85519df72e8aef6736443` 153,467,098B、`httpx-e2e-tools:local` `sha256:e6ed4774a45045e2140efce0bf0bc880d1f6cd157ab8f9f72da36e29ca853ded` 177,621,139B）；**DOCKER-01 cross（2/2）、DOCKER-02 disconnect（7/7）、DOCKER-03 multi（3/3）、DOCKER-04 ban（6/6）全部 PASS：4/4 场景、18/18 子检查，0 FAIL/0 SKIP/0 BLOCKED**；`cleanup.clean=true`（down -v --remove-orphans；leftoverContainers/Networks=[]；临时 `.env` 已删）；独立复查：容器 0/网络仅 bridge·host·none/卷 0/项目 label 残留 0/0/无自有进程；origin clean `d64ae14…`、host release 哈希未变；构建上下文 `crates/**` aggregate `1b4b4eaa…` = t147 R2 冻结。报告 `docs/reports/docker-e2e-report.md`；证据 `docs/reviews/evidence/docker-e2e/final-20261222-r2-docker-tse2/`（docker-results.json、build-and-up.log、compose-config-rendered.json、镜像 inspect/summary、前后状态、日志副本、provenance、evidence-sha256.txt）与 `tests/artifacts/final-20261222-r2-docker-tse2/`。Docker 仍为**可选增强/补充证据**，不替代 Windows 本机主验收、不改变三签流程；不宣称项目最终验收。

**后台/非交互 CLI 约定（用户 2026-12-20 22:55，强制；Docker 实跑任务与 qa-auth/qa-proxy 复用均适用）**

- **只走非交互 CLI、全部后台运行**：`docker compose up -d --build`、`down -v --remove-orphans`、`ps`、`logs --no-color --timestamps`、`exec -T <svc> ...`；不 `attach`、不使用 `-it`/TTY、不运行前台交互容器。`docker_e2e.py` 与 `docker_env.py` 的所有 Docker 子进程以 `stdin=subprocess.DEVNULL` + Windows `CREATE_NO_WINDOW` 启动（`background_subprocess_kwargs()`），不弹控制台窗口。
- **不打开/不占用 Docker Desktop GUI**：脚本只调用 docker CLI，不启动 GUI、不弹前台窗口/交互登录、不关闭用户已打开的界面；daemon 未就绪时只做 `SKIP/BLOCKED(ENV)` 降级，不尝试拉起 GUI 或等待登录。
- **不改 PATH**：`docker_env.find_docker()` 按 `显式参数 > HTTPX_DOCKER_BIN > PATH（只读检查）> 典型安装路径` 定位 `docker.exe`（例如 `C:\Program Files\Docker\Docker\resources\bin\docker.exe`）；不要求用户修改 PATH 或环境变量。
- **自动清理**：`docker_e2e.py` 的 `finally` 先收集证据，再 `down -v --remove-orphans`，按项目 label 复查遗留容器/网络（有遗留则有限重试一次），并删除临时令牌 `.env`；清理结果写 `docker-results.json.cleanup`（`envFileRemoved`/`leftoverContainers`/`leftoverNetworks`/`clean`/`note`）。清理不完整 → 运行判失败（exit 1），不假通过；仅 `--keep`（调试）保留工程与 `.env` 并打印手工清理命令（`.env` 写入时尽量 `0600`）。
- **凭据脱敏（F-01 + F-01-R 修复）**：`exec_probe()` 调用 `compose(..., log_output=False)`——`docker compose exec -T … probe_tool.py …` 的**原始 stdout/stderr 永不写入 transcript**，compose 仅记录已脱敏的命令行与 `compose rc=…`（输出占位 `(exec probe output suppressed; see sanitized probe summary)`）；探针结果统一只在 `exec_probe()` 内用 `_sanitize(result)` 后经 `_log_probe()` 写入（`login()` 以 `log_result=False` 运行 → `_remember_login_secrets()` 先登记 Cookie/CSRF → 再 `_log_probe()`；其它探针由 `exec_probe()` 在返回前记录）。`_sanitize()` 按字段名掩码 `setCookie`/`Set-Cookie`/`Cookie`/`csrfToken`/`token`/`tunnelToken`/`password`/`Authorization` 等（递归 dict/list/str）；`_redact()` 保留既有模式（`httpx_admin_session=…`、`Set-Cookie:`、`X-CSRF-Token`、`"csrfToken"`/`"password"`、`Bearer …`）与已知秘密集（临时令牌、默认测试口令、登录后 Cookie 值/CSRF），并新增**转义 JSON 形式模式**（`\"csrfToken\"`、`\"password\"`、`\"tunnelToken\"`、`\"token\"`、`\"X-CSRF-Token\"`）覆盖 `text` 响应体内层 JSON；`compose` 命令行、容器日志（`collect_evidence`）、`docker-results.json` 失败消息同样经脱敏。自检回归 `selftest.py::test_docker_transcript_redaction_and_temp_cleanup` 使用真实 probe_tool 同形夹具（`text` 转义 JSON 响应体含 csrfToken、`headers`、`setCookie`）并以 mocked `subprocess.run` 驱动 `exec_probe()+login()` 完整路径（另覆盖非登录探针），输出 `SELFTEST_F01: SESSION_COOKIE_LEAKED=False CSRF_LEAKED=False TOKEN_MASKED=True PASSWORD_LEAKED=False`、`SELFTEST_F01_TRANSCRIPT: TRANSCRIPT_LEAK_CSRF_ESCAPED=False TRANSCRIPT_LEAK_CSRF_PLAIN=False TRANSCRIPT_LEAK_COOKIE=False TRANSCRIPT_LEAK_PASSWORD=False TRANSCRIPT_LEAK_TOKEN=False`、`SELFTEST_F01_ARTIFACTS: hits=0 markers=6`。
- **`--run-id` / 项目名 / `--results-json` 校验（F-04 + F-04-R/F-06 修复）**：`--run-id` 允许 `^[A-Za-z0-9][A-Za-z0-9._-]{0,40}$`（字母数字开头，可含 `.`、`_`、`-`，长度 ≤41，不含 `..`）；Compose 项目名经 `re.sub(r"[^a-z0-9-]+", "-", ("httpx-e2e-" + run_id).lower()).strip("-")[:63].strip("-")` 归一（`.`、`_` 等连续非法字符→单个 `-`，首尾字母数字，≤63；例 `2026.12.20-01` → `httpx-e2e-2026-12-20-01`；run-id 中的 `.` 仅用于 artifacts 目录名）；`run_profile.py` 的 `_safe_run_id` 使用同一白名单。`--run-dir` 与 `--results-json` 解析后必须位于 `HTTPX_ARTIFACTS_DIR` 内（`--results-json` 允许 artifacts 根或本次 run_dir 之下；越界 → stderr + exit 2，不建目录/不写文件/不调用 Docker）。自检回归 `selftest.py::test_run_id_validation_and_confinement`：带 `.` 的 run-id 项目名正则/长度、真实 `docker compose -p <project> … config -q`（及旧带点项目名被 Compose 拒绝的反例）、`--results-json` 越界 exit 2 且不写文件。
- **F-02 已关闭（t20，backend-control）；Docker 首次实跑仍 NO-GO（待 t25）**：`new/.dockerignore` 已交付并 closed——2,538 B、27 patterns、0 negation、SHA-256 `396673fa27ec1e25dbed10fb012083375c22eed297c9ad48511e1370ba851c0b`；t20 实测构建上下文 raw 505.29 MiB → received 2.89 MiB；SE t19 独立 buildx scratch 探针 180 文件 / 3,195,993 B ≈ 3.05 MiB，`Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`/`crates/**`/`tests/fixtures/mock_target.py`/`tests/fixtures/docker/probe_tool.py`/`tests/common/pki.py` 等必需构建输入均在，`target/`、`tests/artifacts/`、`data/`、`web/node_modules/`、`web/.next/`、`web/out/`、`**/__pycache__/` 等运行期/证据目录均不在上下文中（证据见 `docs/reviews/t12-test-infra-review-r2.md` §2/§3）。**当前仍 NO-GO 的原因**：SE t19（round 2）对 tests 资产结论 needs_revision（F-01-R high、F-04-R/F-03-R/F-06 low）；t24 已修复并提交 round 3 复审（t25），须 SE pass → TSE 验证 passed → PM 签署后由 PM 另派首次实跑（OPEN-19）。
- **降级**：Docker 不可用时 `docker_e2e.py` 仍写 `docker-results.json`（所选场景全 `SKIP`，`degradedReason` 记录原因）并 exit 3；`--allow-degrade` 只改退出码为 0，记录仍 SKIP；`run_profile --profile docker` → `overall=DEGRADED_SKIP`、exit 3。SKIP 永不计 PASS。

**能力组件（t12 已落地）**

| 组件 | 作用 |
|---|---|
| `tests/common/docker_env.py` | `probe_docker()` 分级探测：`READY` / `CLI_MISSING` / `DAEMON_UNREACHABLE` / `PERMISSION_DENIED` / `COMPOSE_MISSING` / `DAEMON_ERROR`；`require_docker()`；CLI `--json`（exit 0 READY / 3 不可用）。不自动安装/启动 Docker |
| `tests/fixtures/docker/` | `docker-compose.yml`（五隔离网络 + 7 服务）、`Dockerfile.rust`（构建 `httpx-server`/`httpx-client`）、`Dockerfile.tools`（Python stdlib 工具镜像）、`probe_tool.py`（容器内 HTTP(S)/TCP 探针）、`README.md`（拓扑/命令/前置/清理/安全） |
| `tests/acceptance/docker_e2e.py` | `--probe`、`--plan`（离线）、`--scenario all`（或 `cross`/`disconnect`/`multi`/`ban`）、`--keep`、`--allow-degrade`；仅非交互后台 CLI（`up -d --build`/`down -v --remove-orphans`/`ps`/`logs`/`exec -T`，`stdin=DEVNULL`+`CREATE_NO_WINDOW`）；`finally` 自动清理容器/网络/临时 `.env` 并复查（清理不完整判失败，`--keep` 仅调试）；证据写 `artifacts/<run>/docker/`（transcript 字段级+模式级+已知值三重脱敏、各服务日志、compose ps）；结果写 `docker-results.json`（含 `cleanup`；不可用时全部 `SKIP`，exit 3）；`--run-id` 白名单/项目名 ≤63/`--run-dir` 限定 artifacts 根内（非法 exit 2） |
| `tests/acceptance/run_profile.py` | `--profile docker`（仅 Docker 场景；不可用时 `overall=DEGRADED_SKIP`、exit 3）；其他 profile 可用 `--with-docker` 追加（降级记 SKIP，不影响本机结果） |
| `tests/acceptance/summarize.py` | 读取 `docker-results.json`；SKIP 计为缺口，不会升级为 PASS；Docker 记录不在 Windows 本机验收矩阵的 137 个 TC 内，仅作补充证据 |

**隔离网络拓扑（全部 `internal: true`，无宿主端口发布；静态 IP 确定来源 IP）**

| 网络 | 子网 | 成员 | 验证用途 |
|---|---|---|---|
| `edge_net` | 172.30.1.0/24 | server `172.30.1.10`、caller `172.30.1.20` | caller → `https://server:20001` 代理入口 |
| `client_net` | 172.30.2.0/24 | server `.10`、client-a `.21`、client-b `.22` | 客户端 → `server:20002` 隧道端口（经真实跨网段 TLS） |
| `target_net` | 172.30.3.0/24 | target `.10`、client-a `.21`、client-b `.22`（**server 不接入**） | 目标只能由客户端经隧道访问；caller 直连 target 必须失败 |
| `admin_a_net` | 172.30.11.0/24 | server `.10`、admin-a `172.30.11.21` | 管理 API 来源 IP A |
| `admin_b_net` | 172.30.12.0/24 | server `.10`、admin-b `172.30.12.21` | 管理 API 来源 IP B（与 A 独立计数/封禁） |

- 调用链：`caller → server proxyPort(20001) → HPX3 隧道 → client-a/b → target:18080`；`server ↔ client-a/b` 在 `client_net`，`server ↔ admin-a/b` 分别在 `admin_a_net`/`admin_b_net`，`caller ↔ server` 在 `edge_net`。所有探针通过 `docker compose exec -T <service> python /opt/tools/probe_tool.py ...` 在容器内发起，宿主不发布任何端口。
- 服务：`server`（真实 `httpx-server` 镜像，`--data-dir /data --admin-bind 0.0.0.0 --admin-port 9443 --static-dir /opt/httpx/web/out`）、`target`（`mock_target.py --host 0.0.0.0 --port 18080 --control-port 18081`）、`client-a`/`client-b`（真实 `httpx-client`，`--server-host server --server-port 20002 --insecure --client-id client-*`，令牌经 `--env-file` 的 `HTTPPROXY_TUNNEL_TOKEN`，与实例显式 `tunnelToken` 一致）、`caller`/`admin-a`/`admin-b`（工具镜像常驻，供 exec 探针）。

**系统级场景（Docker 实跑时作为补充证据；不替代 Windows 本机 TC 结果）**

| 场景/记录 TC | 关联需求 | 隔离网段下的断言概要 |
|---|---|---|
| `cross` / `DOCKER-01` | R-45、R-56、R-66、R-80 | caller 经 `server:20001/ok` 得 200 `0123456789`（真实跨网段：caller→server→隧道→client→target）；caller 直连 `target:18080` TCP 失败（server 不接入 target_net，证明目标不经隧道不可达） |
| `disconnect` / `DOCKER-02` | R-62、R-63、R-64、R-80 | 两客户端在线 → `compose stop client-a client-b` → 轮询 `connectedClients=0`、实例仍 `running`、`lastError=null`、`since` 不变 → caller 代理请求 503 `NO_CLIENT_CONNECTED` → `compose start client-a` → 计数 1、代理恢复 200；再 stop/start client-b 一轮；`since` 始终不变 |
| `multi` / `DOCKER-03` | R-57、R-62、R-64 | 两客户端在线时 6 次非幂等 `POST /count` 全部 200 且 `seq` 互异；停 client-b 后余下客户端继续服务 3 次且 `seq` 不重复；重启 client-b 恢复 2 在线 |
| `ban` / `DOCKER-04` | R-20、R-30、R-33 | admin-a（172.30.11.21）错误口令 ×5 → `401,401,401,401,429`（第 5 次 `ban.failedCount=5, permanent=false`）；admin-a 正确口令仍 429；admin-b（172.30.12.21）正确口令 200；admin-b 查 `GET /api/bans` 仅见 admin-a IP（`failedCount=5, active=true, stage=ban_1m`）不见 admin-b IP；caller 数据面请求仍 200（管理封禁不影响数据面） |

**生命周期、清理与证据**：`docker_e2e.py --scenario all --run-id <id>` 生成临时 `HTTPX_E2E_TOKEN` 与 `<run>/docker/.env`，`compose -p httpx-e2e-<runid> up -d --build` → 健康轮询（admin-a 探针）→ 经 admin-a API 创建并启动实例（proxyPort 20001/tunnelPort 20002/target `target:18080`，显式 `tunnelToken`）→ 等待两客户端在线 → 逐场景执行并记录 `checks[]` → 收集 `docker compose ps`、每服务 `logs --timestamps`、脱敏 `transcript.log` → `finally` 执行 `down -v --remove-orphans`（仅 `--keep` 时保留工程供调试）。证据目录 `<artifacts>/<run-id>/docker/`；结果 `docker-results.json` 含 `docker` 探测状态、`degradedReason`、每条 `status`（PASS/FAIL/SKIP）与失败明细。

**复用入口与目录约定（qa-auth / qa-proxy）**

- 入口：`python tests\common\docker_env.py --json`（探测）；`python tests\acceptance\docker_e2e.py --plan --run-id <id>`（离线计划，不依赖 daemon）；`python tests\acceptance\docker_e2e.py --scenario ban --run-id <id>`（qa-auth：来源 IP 隔离封禁/跨网段管理入口）；`... --scenario cross|disconnect|multi`（qa-proxy：跨网段数据面/多客户端/断连重连）；`python tests\acceptance\run_profile.py --profile docker --run-id <id>`。
- 目录/所有权：Docker 资产位于 `tests/fixtures/docker/`（TSE 协调，QA 可提交增量需求，不直接改 compose 以免并行冲突）；探测在 `tests/common/docker_env.py`；编排/场景在 `tests/acceptance/docker_e2e.py`；证据 `tests/artifacts/<run>/docker/` 与 `docker-results.json`。QA 的 Windows 本机用例目录（`tests/e2e/{auth,config,instances,ui,security,proxy,restart}`、`tests/perf`）与 `tests/common`/`tests/fixtures` 所有权、时序不变；Docker 场景不写入这些目录，也不改变 Windows 套件的默认 tag/运行方式。
- 降级：Docker 不可用时 `docker_e2e.py` 为所选场景写 `status=SKIP`（`message` 含 `SKIP(env): Docker unavailable [LEVEL]`）并 exit 3（`--allow-degrade` 仅改退出码为 0，记录仍 SKIP）；`run_profile --profile docker` → `overall=DEGRADED_SKIP`、exit 3；普通 Windows profile 的 `--with-docker` 把该步骤记 SKIP 并在报告中注明，绝不记 PASS、不影响 Windows 本机步骤的结论。QA 若在自己的用例里调用 `docker_env.probe_docker()`，不可用时应 `SKIP(env)` 并记录理由（SE/PM 知情）。

**前置条件与首次实跑检查（Docker 环境就绪后）**：① Docker Engine/Desktop 已启动且为 Linux containers，`docker version`、`docker compose version`、`docker network ls` 均成功（`docker_env` 返回 `READY`）；② 首次 `compose up --build` 需拉取 `rust:1-slim-bookworm`、`debian:bookworm-slim`、`python:3.12-slim` 及 crates.io/apt 依赖（必要时按实际平台锁定镜像 tag 并更新资产）；③ `--plan` 通过后依次实跑 `cross` → `all`，归档 `docker-results.json` 与 `docker/` 证据；④ Docker 场景 FAIL 记 FAIL（不是 SKIP），仅“Docker 不可用/未就绪”属环境性 SKIP；⑤ 实跑前 Docker 资产需经 SE 评审，结果纳入 `docs/reviews/` 与最终验收报告（作为条件项/补充项，不改变三签流程）。

## 5. 缺陷管理、分级与复测

### 5.1 严重级别（SEV）定义

| 级别 | 名称 | 判定标准（满足任一） | 典型示例 | 放行规则 |
|---|---|---|---|---|
| **S0** | 阻断 | 服务端/客户端无法启动或崩溃/挂死；核心主链路不可用且无绕行；数据丢失/损坏/半写；安全边界被突破（未认证可访问受保护 API/数据、CSRF 或会话绕过、跨会话/跨实例越权、秘密明文泄露到日志/审计/静态产物、开放代理、CONNECT 被转发）；P0 验收项直接失败且无替代路径 | 零配置启动失败；管理员凭据泄露在静态 JS；`bans.json` 被自身写坏；任意 Host 改变转发目标；代理线程 panic 导致进程退出 | **必须修复并通过复测**；未关闭不得进入最终验收 |
| **S1** | 严重 | P0 AC 失败但有临时绕行；P1 中的安全/数据一致性/持久化/并发/热生效/错误映射/资源释放错误；端口泄漏、半开连接不回收、请求重复执行、SSE 字节/顺序损坏 | 第 10 次失败未返回 429；锁定期正确口令签发会话；热字段需重启才生效；旧令牌仍可连接；并发计数丢失；413 仍转发目标；503 不返回；重启后配置丢失 | 必须修复并通过复测（P1 如需豁免须 PM 书面批准并记录风险） |
| **S2** | 一般 | P1 AC 失败但不影响主链路数据/安全；P2 参考目标未达标但有说明；可复现的 UI 交互/可访问性/错误提示缺陷；日志/审计字段缺漏但不泄密 | 审计 detail 少字段；日志级别过滤偏差；分页重复；趋势图不刷新；键盘不可达 | P0/P1 关联的 S2 必须修复或 PM 豁免；P2 仅记录 |
| **S3** | 轻微 | 文案错别字、样式瑕疵、提示语不够清晰、不影响语义的显示问题、非关键可访问性改进 | 单位空格、按钮对齐 | 记录；可延期，不阻断发布 |

- **需求优先级 ≠ 缺陷级别**：P0 需求的缺陷至少 S1（影响主链路/安全/数据的为 S0）；P1 需求的缺陷至少 S2（影响数据/安全/并发的升为 S1）；P2 需求缺陷一般为 S2/S3，不阻断发布（基线 AC-137.2）。
- **非缺陷**：需求歧义（转 `CLAR`）、契约未定（转 `OPEN`）、测试脚本/环境问题（修正脚本/环境并留痕，不计产品缺陷）、基线明确排除的行为（R-145…R-160 非目标、origin 旧行为）。
- 缺陷定级争议由 TSE 初裁，SE 提供需求解释，PM 终裁；定级调整须在缺陷单记录理由。

### 5.2 缺陷单字段与生命周期

**缺陷单（`BUG-<nnn>`）必填字段**：标题（现象+条件）；关联 R/AC 与 TC ID；级别 S0–S3；发现构建（`build.json` 指纹）；环境（OS/端口/dataDir/客户端版本）；前置条件与最小复现步骤/命令/脚本；期望 vs 实际（贴关键响应/日志/文件片段，脱敏）；可复现率（如 3/3、1/5）与证据路径；初判归属（数据面/控制面/前端/契约歧义/环境）；报告人/经办人；状态历史。

**状态流转**：

```
New（已提交）
 ├─ Triaged（TSE/开发确认：级别、归属、是否重复/非缺陷/需补充信息）
 │    ├─ Rejected（非缺陷/需求变更）→ 记录理由，需求类转 CLAR/CR
 │    └─ Accepted → In Progress（实现修复）
 │                    └─ Fixed（开发声明修复，附提交/构建指纹与变更说明）
 │                         └─ Ready for Retest（TSE/交叉测试领取）
 │                               ├─ Reopened（复测失败/回归失败，同一 BUG 续记，不新建）
 │                               └─ Verified/Closed（复测通过，附证据与构建指纹）
 ├─ Deferred（延期）→ 必须 PM 豁免/记录风险与计划版本（仅限 P1/S3、P2 等允许项）
 └─ Duplicate（指向主 BUG）
```

- 严重级别/优先级字段在 Triaged 时由 TSE 确认；实现方不得自行降级或关闭缺陷；只有 TSE（或 TSE 指定的复测人）可标 `Verified/Closed`。
- 一个缺陷修复后若发现同根因的其它场景，追加到同一缺陷的复测清单，不拆多个"看似已关闭"的单子。

### 5.3 复测口径（Retest Protocol）

1. **构建核对**：复测必须记录新的构建指纹（二进制 SHA-256/前端产物哈希/提交号），且与修复说明一致；不得在旧构建或来源不明产物上复测。
2. **原用例**：用与缺陷单相同或更严格的参数重跑原 TC／最小复现脚本；确定性缺陷 1 次即判，时序/并发类（半开、取消、重连、指标周期）**连续 3 次**通过方可关闭；同时核对期望来自 R/AC 原文。
3. **边界扩展**：按根因补测相邻边界（如第 5 次触发修复后补测第 10/15 次、清零、锁定期不延长；热生效修复后补测运行中原子性、重启保持、SSE 不损坏）。
4. **回归**：按 §5.4 影响面映射跑相关回归标签；涉及公共模块（会话/CSRF/配置校验/指标/日志/审计/端口管理）时至少跑 `smoke` + 所属组 P0 子集；若影响跨组（如配置改动影响数据面），双方负责人共同确认。
5. **证据**：复测结果条目写入原缺陷单与 TC 的 `result.json`（修复构建、断言、证据路径、次数）；通过→`Closed`；失败→`Reopened` 并附新证据与新构建，不重开新单（除非根因不同）。
6. **Flaky 处理**：同一 TC 在相同构建上无代码变更出现"通过/失败"不稳定 → 标记 `FLAKY`，隔离进独立列表；不得直接记通过。由 TSE 分析（脚本/环境/产品时序）；产品侧根因按缺陷登记；脚本问题修正后需连续 5 次通过才移出隔离；任何 flaky 不得在最终验收中计为 PASS，除非根因已定位、修复并复测通过。
7. **修复批次**：同一构建内修复的多个缺陷集中复测；TSE 在每批修复后先跑 `smoke` 确认无阻断回归，再通知测试复测各自缺陷。

### 5.4 变更影响与回归映射

| 变更区域（示例） | 必跑回归标签/TC |
|---|---|
| 登录/会话/CSRF/封禁/`bans.json` | `auth`、`ban`、`ban_long`（最终验收/夜间）、TC-B01…B18、TC-I02、TC-I04、TC-I06、TC-K07、`smoke` 中登录相关 |
| 配置模型/校验/热生效 | `config`、TC-F01…F11、TC-K07、TC-A04、TC-C09、TC-E18、TC-D07、TC-D14、TC-G05（指标开关/周期）、TC-H03 |
| 实例生命周期/端口 | `instance`、`proxy` 中启停/503 场景、TC-C06…C17、TC-E15、`smoke` |
| 隧道协议/客户端/压缩/心跳/重连 | `tunnel`、`proxy`、TC-D01…D14、TC-E08/E10…E16、TC-G06、TC-K03、`smoke` |
| 代理请求/响应/头/体/错误映射 | `proxy` 全量、TC-E01…E20、TC-G03…G09 |
| 指标/日志/审计/存储 | `metrics`、`logs`、`audit`、TC-G01…G14、TC-H01…H04、TC-I01…I06、TC-K07 |
| 前端/静态导出 | `ui` 全量、TC-J01…J12、TC-F04、TC-A05/A06、TC-K07 |
| 公共依赖/构建配置 | 全量 `smoke` + 对应层单测 + 夜间全量；重建指纹 |
| 任意修复后 | `smoke` + 受影响 TC + 缺陷复测清单；RC 前全量重跑 |

---

## 6. 验收门禁与完成定义（DoD）

### 6.1 门禁

| 门禁 | 进入条件 | 主要活动 | 退出条件（Exit；均须三签齐全，见 §6.3） | 责任 |
|---|---|---|---|---|
| **G0 方案就绪** | t1 基线冻结 | TSE 编写本计划、矩阵、OPEN 清单；自检 160 覆盖；t12 落地测试基础设施 | 产物：`test-plan.md`（v1.0→v1.2）、矩阵 160/160、OPEN 登记、`tests/common`+`tests/fixtures`+`tests/acceptance` 自检通过（`selftest.py` 25/25、`check_matrix.py` exit 0、`origin_guard.py` CLEAN）；门禁：owner 自检 → SE 评审 pass → TSE 验证 passed → PM 签署（`docs/reviews/`） | TSE 执行/验证；SE 评审；PM 签署 |
| **G1 契约同步/基础设施就绪** | t2 契约文档落盘（已完成）；t12 基础设施就绪 | TSE 在 1 轮内 diff 契约并同步（v1.1/v1.2）；搭建/自检 harness 与夹具；确认工具链（`scripts\cargo.ps1`）；开发产出可运行单元测试与构建 | OPEN 全部有结论/明确动作；`scripts\cargo.ps1 test --workspace --locked` 可执行；`selftest.py`、`check_matrix.py`、`origin_guard.py` 通过；`preflight` 通过；**该阶段/相关 WP 的三签齐全**（`quality-gate.md`） | TSE 验证；SE 评审；PM 签署 |
| **G2 冒烟可测** | 三端可构建、可运行；owner 自检与 SE 质量评审 pass | TSE 跑 `scripts\smoke.ps1` 与 `run_profile --profile smoke`（S1–S4 主干 + 环境预检）；首轮探索性测试；缺陷首登记；质量命令基线（fmt/clippy `-D warnings`/test/build、前端 `npm ci`/typecheck/lint/build） | smoke 全绿（或仅剩不阻断探索的 S2/S3）；公告可测构建指纹；无开放 S0；质量命令在最终快照通过；**SE 评审 pass + TSE 验证 passed + PM 签署** | TSE 验证；SE 评审；PM 签署 |
| **G3 功能候选 RC** | 各开发声明功能完成（P0/P1 实现 + 自测），相关 WP 已完成三签 | qa-auth：B、C-控制面、F、H、I、J、A 分配项全量；qa-proxy：D、E、C-运行时、G 流量类、回归、性能场景；TSE：K、G 存储类、安全/可靠性/秘密扫描/UI 辅助；`run_profile --profile full --with-quality` | RC 报告：P0 用例 100% 执行、P1 ≥95% 执行；开放 S0/S1=0；所有失败已定位为缺陷或 CLAR；性能基线已记录；质量门禁无未关闭 blocker/high/medium；**SE 对 RC 代码质量 verdict=pass + TSE 验证 passed + PM 签署** | TSE 汇总/验证；SE 评审；PM 签署；qa-auth/qa-proxy 执行 |
| **G4 最终验收** | RC 修复批次复测完成；全量回归候选；SE 对最终快照质量评审 pass；**Rust 产品可运行二进制就绪且 Java 差分 E2E（R-161/JD-01…JD-05）实跑任务已完成** | `run_profile --profile acceptance --with-quality --run-id final-<date>`：全量重跑（含 `ban_long` 实等 60s、UI 全量、安全/可靠性/性能基线）；干净环境构建走查；origin 只读核验；**Java 差分 E2E（§8.12；`tests\acceptance\java_diff_e2e.py` 45 例矩阵；实跑由 PM 另派任务完成并归档 `docs/reports/java-diff-e2e-report.md`、`java-diff-results.json` 及证据 `docs/reviews/evidence/java-diff/<run-id>/` 或 `tests/artifacts/<run-id>/java-diff/`）**；验收报告与追踪矩阵；三签页 | §6.2 DoD 全部满足（含 R-161：`REGRESSION=0` 且 `NOT_RUN/BLOCKED=0`）且 **最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）**；缺签、未实跑、报告含未关闭 REGRESSION/NOT_RUN/BLOCKED 只能记“未通过/待签”，不得宣称通过或完成 | TSE 验证并签署；SE 签署质量结论并复核 INTENTIONAL_DIFFERENCE 口径；PM 在最终签署前核对 Java 差分门禁并最终签署 |

### 6.2 最终验收完成定义（DoD，对齐基线 §8.6 与 AC-144.1–AC-144.3）

- [ ] **R-01…R-144 每条**在追踪矩阵中有映射 TC 与最终结果（PASS/FAIL/BLOCKED/NOT RUN/CONDITIONAL/NOT MET(P2) 及说明）；无"未执行"的 P0/P1（除 PM 书面豁免）；P0 全部 PASS；P1 全部 PASS 或有 PM 书面豁免并记录风险；
- [ ] P2（R-12、R-85、R-112、R-137、R-140）均有明确结论并记录实测/理由；未达标不隐去；
- [ ] 开放缺陷中 S0/S1 为 0；S2 已清零或有 PM 豁免；S3 清单与计划；
- [ ] R-145…R-160 边界验证逐条有结论（不实现非目标、边界行为正确）；
- [ ] 验收主链路 S1–S10（TC-K09）端到端通过并留有证据；
- [ ] 单元测试（`cargo test --workspace --locked`）全部通过，覆盖清单（封禁状态机注入时钟全分支、白名单、帧编解码/边界、配置校验、指标聚合/路径规范化、头/路径过滤）经 TSE 核对；前端构建与锁文件复现通过；
- [ ] `git -C origin status --porcelain` 为空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`、origin 文件哈希清单与 t1/t3 记录一致；`new/` 之外无本项目改动；
- [ ] `new/docs/` 含 `requirements.md`、`architecture.md`、`protocol.md`、`api-contract.md`、`config.md`、`test-plan.md`，根 `README.md` 齐备，字段/端点/默认值与基线一致（抽查）；
- [ ] 验收报告（建议 `new/docs/acceptance-report.md`，TSE 编写）含：关键命令、构建指纹、环境（Windows 版本、Rust/Node/Python 版本、硬件/背景负载）、环境/版本信息、矩阵结果汇总、缺陷与豁免清单、性能数据、证据位置、未解决风险与条件项说明；
- [ ] 证据包完整可复现：`report.json/md`、各 TC `result.json`、失败/修复复测证据、秘密扫描结果、origin 哈希校验、性能原始摘要；
- [ ] **三签门禁（quality-gate.md v1.0）**：每个 WP/修复/脚本/文档任务与每个里程碑均已完成 owner 自检 → SE review（verdict=pass）→ TSE 验证（passed）→ PM 最终签署；`docs/reviews/milestone-M0.md…M4`、`review-log.md` 记录完整；最终 `docs/reviews/final-signoff.md` 的 SE（代码/架构质量结论与残留风险）、TSE（验收矩阵/测试结论）、PM（最终验收决定）三签齐全且针对同一最终快照；**缺一签、签的是旧快照、或存在未关闭 blocker/high/medium finding，均不得标记通过**；
- [ ] **代码质量证据（最终快照实际命令+退出码+输出，见 §6.3 与 quality-gate §7）**：Rust `fmt --check`、`clippy --workspace --all-targets -- -D warnings`、`test --workspace --locked`、`build --release --locked`；前端 `npm ci` → `typecheck` → `lint` → `build`；脚本回归（`scripts\verify.ps1` 官方子进程形式及 in-process `2>&1` 回归）；`quality_scan.py` 与人工审阅确认测试代码 TQ-01…TQ-04、无占位/桩/调试残留/被注释的测试；文档与实现一致；SE pass 后代码无未复审改动；
- [ ] **测试运行诚实性**：最终验收运行无 SKIP 用例（环境缺失的 SKIP 不得计为通过）；`report.json` 显示 P0/P1 无未解释 FAIL/PARTIAL/NOT RUN；P2 项（含 R-137 性能参考、R-112、R-12、R-85、R-140）逐项有结论（通过/未达标/未验证+理由）；Docker 可选场景若环境未就绪，按 `OPEN-19` 记 `SKIP/BLOCKED(ENV)` 并在报告列为条件项，不得写成已验证通过；
- [ ] **Java 差分 E2E（R-161/JD-01…JD-05/AC-161.1–AC-161.3；requirements v1.1 §9.1、WBS v1.2 `WP-TSE-JAVADIFF`；最终验收强制门禁，见 §8.12）**：在最终 RC 构建（Rust 可运行产品二进制 Server+Client 与涉及登录/前端时的 `web/out` 就绪）上由 PM 另派任务完成实跑并归档：报告 `docs/reports/java-diff-e2e-report.md`（或 `docs/acceptance-report.md` 独立章节+独立附件，须可追溯）、`java-diff-results.json`、`java-diff-report.md`、`cases/<JD-id>-{java,rust}.json`、日志、元数据哈希（origin HEAD、Java 副本 commit、Rust 二进制/web/out SHA-256、环境版本）；逐项结果为 CONSISTENT 或 INTENTIONAL_DIFFERENCE（**仅限 JD-03 批准候选集**——8 个可观察差异码 + 4 个 new-only 增强码——且须实测差异真实存在、附设计依据 R/K/§ + 实测证据；实测一致记 CONSISTENT；新增其他有意差异须经 SE 评估 + PM 书面记录，不得执行时临时放宽），**零 REGRESSION、零 NOT_RUN/BLOCKED（ENV）**（NOT_RUN/BLOCKED 不计通过；除用户书面豁免并记录风险外最终门禁不接受）；Java 基线只在只读复制的临时工作目录/`tests/artifacts/<run-id>/java-baseline` 构建/运行（Gradle 缓存/keystore/日志/data/输出均临时目录或 artifacts，finally 清理并保留证据副本），`origin` 前后 `git status`/`diff`/HEAD + `origin_guard` CLEAN（AC-161.3）；不要求旧 v2/新 v3 跨版本互通（R-145）；新增管理前端/登录封禁/配置热加载/指标审计等 new-only 增强只作 `INFO_ONLY` 说明、不得误报为回归；差分结论写入验收报告与三签材料；**最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）**；不替代三签、Windows 本机 137 TC 或 Docker 补充证据；未实跑/未出报告/含未关闭 REGRESSION 或未运行项 → 最终验收不得通过、不得宣布完成；
- [ ] `docs/acceptance-report.md` 含三签栏位（SE/TSE/PM、结论、日期、版本/哈希），三签齐全且与 `final-signoff.md` 一致；`docs/reviews/review-log.md` 已追加最终验收记录。

---

### 6.3 三签门禁与质量证据（quality-gate.md v1.0，立即生效；与功能验收并列强制）

> 依据用户 2026-12-20 新增硬性验收要求与 [`quality-gate.md`](./quality-gate.md) v1.0：**SE、TSE、项目经理三签才算通过；必须严格把控质量、代码风格、可读性、注释等内容，SE 牵头把关**。功能正确、测试全绿不能替代质量评审与三签；任何 WP/里程碑/最终验收缺少任一签字均不得标记通过。若 SE 后续更新 quality-gate 版本，以最新版为准，TSE 同步本计划、`run_profile --with-quality` 与报告栏位。

**1) 四段记录与不可跳步的顺序**

```
owner 自检（变更文件/命令与真实退出码/质量自检清单/已知限制；不得自评评审通过）
  → SE 代码/架构 review（verdict=pass|needs_revision|reject；结构化 findings；新快照需复审）
    → TSE 验证（在最终快照上独立执行/复核本计划与矩阵；acceptanceResults[]/commandsRun[]；passed|failed）
      → PM 最终签署（核对三份材料与快照一致、无未关闭 blocker/high/medium、low 已处置、origin 未改、风险记录；approved|rejected）
```

- 标准顺序不可跳步：**SE review 未 pass 前 TSE 验证门不启动**（可提前准备/编写测试资产，但不得签通过）；评审任务（含 t6/t7/t16 等）也须 TSE 核验评审证据/范围/命令可复现后签验证结论，再由 PM 签署关闭。
- 签字只对签字时的快照有效：SE pass 后实现/契约/脚本再有改动 → SE 签与后续 TSE 签失效，退回 SE 复审后 TSE 复验；轮次递增、旧记录保留不可篡改。
- 任一方缺席 → 门禁未完成、不算通过，不得代签；PM 需在简报列明阻塞。AgentTeams `completed`、口头 LGTM、截图无命令、仅一方同意均不算三签。
- 适用范围：全部编码/修复/脚本/文档 WP、每个 review 任务、里程碑 M0–M4、最终验收；任何“小改动/只改注释”同样走对应门禁（可裁剪范围，不可省签）。

**2) TSE 验证材料（quality-gate §5.3；本计划与 `tests/acceptance/` 对应实现）**

| 要求 | 本计划/工具对应 |
|---|---|
| 在最终快照上独立执行/复核 `test-plan.md` 与验收矩阵；可采信 qa-auth/qa-proxy 原始命令与缺陷单，但结论由 TSE 负责 | `run_profile.py --profile acceptance --with-quality --run-id final-<date>`；`summarize.py` → `report.json/md`（按 TC→R 聚合，SKIP/PARTIAL/NOT RUN 均计缺口）；`check_matrix.py --results report.json --strict-results` |
| `acceptanceResults[]`/`commandsRun[]` 写实际命令+退出码+证据位置 | `orchestration.json`（各步骤命令/退出码/日志）、`build.json`（二进制/前端产物哈希+gitHead）、`quality.json`、`preflight.json`、`origin-guard.json`、`logs/`、`runner-results.json` |
| 核对 SE pass 后代码有无再改动（有则退回 SE 复审） | 对比 `build.json` 中的二进制/前端聚合哈希、`gitHead`/文件清单与 SE 评审记录快照；不一致即退回 |
| 核对质量命令证据（Rust fmt/clippy `-D warnings`/test/build；前端 `npm ci`/typecheck/lint/build；脚本回归） | `run_profile --with-quality` 执行并行集到 `quality.json`；`quality_scan.py` + `runner-results.json` 的 SKIP 扫描；以 SE quality-gate 最新命令为准 |
| P0/P1 未解释失败不得签通过；P2 记录结论 | `report.md` 首版未 PASS 清单；P2 项逐条记录；缺陷单/豁免须 PM 书面记录 |
| 写入 `docs/reviews/`、`review-log.md`、`docs/acceptance-report.md`（最终由 TSE 签署） | 最终验收报告三签栏位（下表）；自动化报告只写 `NOT_SIGNED`/待签，不代签 |

**3) 质量证据清单（机械检查 + 人工审阅；命令以 quality-gate.md §7 为准）**

| 维度 | 检查/命令（`new/` 下、PowerShell 5.1、Rust 经 `scripts\cargo.ps1` 子进程形式） | 证据位置 |
|---|---|---|
| Rust 格式 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check` | `quality.json` + `logs/quality_rust_fmt.log` |
| Rust lint | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings` | `quality.json` + 日志 |
| Rust 测试 | `... scripts\cargo.ps1 test --workspace --locked` | `quality.json` + 日志 |
| Rust 发布构建 | `... scripts\cargo.ps1 build --release --locked`（`--locked` 必须通过） | `quality.json`、`build.json` |
| 脚本回归 | `scripts\verify.ps1` 官方子进程形式；`& .\scripts\cargo.ps1 ... 2>&1` in-process 回归（t6 F-01/F-02）；脚本自测 | `quality.json`/验收报告 |
| 前端（`web/` 存在后） | `npm ci` → `npm run typecheck` → `npm run lint` → `npm run build`；静态产物无默认口令/外链、被 Rust 同源托管 | `quality.json` + 日志 + `web/out` 哈希 |
| 测试代码质量（TQ-01…TQ-04） | 断言独立来自 R/AC/契约；覆盖边界/错误/取消/安全/脱敏；独立 dataDir/动态端口/清理；确定性轮询上限；失败可诊断；命名/结构/注释清晰；无占位/空测试/被注释测试；`python tests\acceptance\quality_scan.py [--results runner-results.json]`；SE/TSE 人工审阅 | `quality-scan.json`、评审记录、`docs/reviews/` |
| 文档/实现一致 | 字段/端点/默认值/错误码/退出码/日志模块/脚本用法与实现及基线一致；README/test-plan/验收报告无过期/占位 | 评审记录、抽查清单 |
| origin 只读 | `python tests\acceptance\origin_guard.py`（git status/HEAD/diff + 64 文件 SHA-256 清单） | `origin-guard.json` |

> 机械命令只是底线：**可读性、结构、命名、why 注释、错误处理、并发/取消/流控注释、公共 API 文档、无死代码/调试残留**由 SE 人工审阅（quality-gate §2/§3）；测试代码同样适用。medium 及以上 finding 必须修复；low 需明确处置；不得以“时间紧/测试已过”降低质量门禁。

**4) 最终验收报告三签栏位（`docs/acceptance-report.md` + `docs/reviews/final-signoff.md`；缺签不得标记通过）**

| 签位 | 角色 | 必须写明 | 结论取值 |
|---|---|---|---|
| 签 1 | SE（代码/架构质量） | 质量评审结论、findings 关闭情况、残留质量风险、对应快照（版本/哈希）、日期 | `pass`（`needs_revision`/`reject` 时不得进入验收通过） |
| 签 2 | TSE（验收矩阵/测试结论） | P0/P1/P2 与边界结论、未解释失败/缺口、质量证据核对结果、快照一致性、命令与证据位置、日期 | `passed` / `failed` |
| 签 3 | PM（最终验收决定） | 三签齐全与快照一致、风险/豁免/遗留项、origin 未改、决定与日期 | `approved` / `rejected` |

- 最终结论仅在**三签齐全且针对同一最终快照**时为 `PASSED`；任何缺签、旧快照、未关闭 blocker/high/medium → 写 `NOT PASSED` 或“待签”，不得在简报/验收报告中宣称通过。
- 自动化 `summarize.py` 生成的 `report.md` 三签栏位固定输出为 `pending/-`，`signoff.status=NOT_SIGNED`；**不得**由脚本或 TSE 代填 SE/PM 签字。

## 7. 验收矩阵（需求—测试项—负责人）

> - 覆盖规则：R-01…R-160 **每条一行**；"验证要点"括注的 `AC-xx.1–xx.n` 表示该 R 的全部验收口径均纳入本测试项；R-145…R-160 无 AC，按基线"边界"列验证要点。
> - 主责唯一；协作者在要点或 §3.2 说明。`自动化层`：L1/L2=Cargo 测试，L3=unittest E2E，L4=Playwright UI，L5=专项探针/注入，L0/L7=静态/评审，L6=性能；每个 TC 的具体脚本名在 TSE 的 v1.1 与测试代码中落位（见 §9）。
> - 任何"未执行/阻塞/条件通过"最终必须在矩阵结果列中写明原因，不得留空。

### 7.A 交付物、部署入口与同源静态托管（R-01…R-12）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-01 | P0 | TC-A01 交付物与干净构建 | AC-01.1–AC-01.3：三子工程+统一构建说明；按 README 从干净副本构建成功；运行不依赖 JVM、管理台生产不依赖 Node；`git -C origin status --porcelain` 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、origin 哈希清单一致（并行见 R-140/R-143） | TSE | L0/L7：`build-fingerprint.ps1` + `origin_guard.py` + README 走查 |
| R-02 | P0 | TC-A02 零配置首次启动 | AC-02.1–AC-02.3：全新空 `dataDir` ≤10s `/api/health` 200；无实例/客户端可登录、实例空列表、配置默认、指标/日志/审计页不报错；自动生成 `server.json`、`bans.json`（`records:[]`）与 TLS 材料；不读 origin 的 `ip-whitelist.txt`/`compression-level.txt`/`keystore.jks` | qa-auth | L3 `run_suite --tags smoke` + L4 页面空态 |
| R-03 | P0 | TC-A03 管理入口仅 HTTPS 与可达 | AC-03.1–AC-03.4：`0.0.0.0` 绑定下经非回环 IP 建立 TLS 访问登录页/health；明文 HTTP 到管理端口无任何 HTTP 响应；仅 TLS1.2/1.3（1.0/1.1 失败）；改 `adminPort` 保存重启后新端口 HTTPS、旧端口不再监听 | TSE | L5 原始 TLS/明文探针 `run_suite --tags security` |
| R-04 | P1 | TC-A04 TLS 证书与默认自签 | AC-04.1–AC-04.4：自签位于 `<dataDir>/tls/self-signed.crt` 与 `self-signed.key`（PEM、SAN localhost/127.0.0.1/::1），三面握手成功且与落盘 `.crt` 指纹一致；自建 CA 合法 PEM（证书链叶→中间、私钥 PKCS#8/PKCS#1/SEC1、相对 `dataDir` 或绝对路径）保存成功、重启三面出新证书；只填其一出 422；API/日志/审计/页面仅有路径无私钥内容/`PRIVATE KEY`；损坏/缺失证书启动失败明确报错；边界 R-150：共用证书、无 ACME/明文重定向端口 | TSE | L3/L5 `run_suite --tags security` + `tests/common/pki.py` |
| R-05 | P0 | TC-A05 静态导出与同源托管 | AC-05.1–AC-05.4：`output:'export'` 产物含 `index.html`/`_next/static/*`、无 Node 服务端产物；仅 Rust 进程（无 Node 运行）加载完整登录页/JS/CSS 无 404/网络失败；全部资源请求同源；`staticDir` 错/空时 API 与登录仍可用、静态明确 404/占位不崩溃 | TSE（协作 qa-auth） | L0 产物检查 + L3 静态语义 + L5 浏览器 Network（QA 协助） |
| R-06 | P1 | TC-A06 SPA 回退/静态 MIME/API 隔离/health | AC-06.1–AC-06.4：各前端路由直连 GET 不带 Cookie 返回 200 且为 index.html 内容、带 Cookie 刷新不 404/白屏；`GET /api/does-not-exist` 已认证 404 JSON `NOT_FOUND`、未认证 401 JSON；.js→`text/javascript; charset=utf-8`、.css→`text/css; charset=utf-8`、.html→`text/html; charset=utf-8`、.svg/.png/.ico 对应 MIME；`_next/static/*` 带 `Cache-Control: public, max-age=31536000, immutable`，index/回退 `no-cache`；`index.html` 不存在时静态 404 纯文本且 API 正常；`GET /api/health` 公共 200 `{status:"ok",version}` 无敏感信息；（R-12 版本见 TC-A06） | TSE | L3 `run_suite --tags security`（HTTP 原始响应） |
| R-07 | P1 | TC-A07 启动参数与配置优先级 | AC-07.1–AC-07.4：`--help`/`--version` 退出码 0；未知选项/缺值/非法端口/非法 `--admin-bind` 退出码 2 且 stderr 用法；不可用目录/非法 `server.json` 启动失败退出码 1；`--data-dir/--admin-port/--static-dir` 生效且 `effective` 一致；缺 `server.json`/缺 `adminPort` 旧文件按默认补全；CLI 不污染 `server.json`（再次不带 CLI 回到持久化值）；`HTTPPROXY_DATA_DIR` 无 CLI 生效且 CLI 优先 | TSE | L3 `run_suite --tags smoke`（CLI 组） |
| R-08 | P1 | TC-A08 优雅退出与端口释放 | AC-08.1–AC-08.3：运行中（含运行实例+在线客户端）发退出信号（`tokio::signal::ctrl_c` 监听 Ctrl+C/Ctrl+Break，architecture §2.4）≤10s 退出码 0；管理/实例端口不可连且可立即重绑；退出前最后一次成功配置/实例变更重启仍在；审计/日志保留退出前最后事件；强杀后重启配置不损坏、正常启动，不丢已确认写入 | TSE | L3/L5 进程夹具 + 信号助手（OPEN-02） |
| R-09 | P0 | TC-A09 数据目录、持久化与原子写 | AC-09.1–AC-09.4：成功 PATCH 配置/实例、start/stop、登录失败计数后立即强杀重启仍生效；并发外部读 `bans.json` 永不看到半截 JSON（完整旧版或新版）；`dataDir` 不存在自动创建、不可写启动失败明确报错；黑盒固定 `<dataDir>/bans.json`、`<dataDir>/metrics/metrics.db`；非 bans 配置文件路径以 config.md §1/§7 为准（已固定） | qa-auth（协作 TSE 原子读/坏目录注入） | L3 `run_suite --tags resilience,config` |
| R-10 | P1 | TC-A10 平台与 Windows 路径/编码 | AC-10.1–AC-10.2：Windows 11 x64 干净检出构建三端并跑通 §9 主链路；README 给出 Linux 构建运行命令；路径/重命名/端口释放/信号使用跨平台抽象（代码评审）；`dataDir`/`--static-dir` 含中文与空格时功能正常；bans/配置/日志 UTF-8 合法（R-141，AC-141.1–AC-141.2）；Linux 实机为 P2 条件项 | TSE | L3/L5 `run_suite --tags resilience` + L7 评审 |
| R-11 | P1 | TC-A11 时间与封禁时钟 | AC-11.1–AC-11.3：任意 API 时间 RFC3339 带 `Z`、与实际操作偏差合理；1 分钟封禁后立即重启，未到 `lockedUntil` 仍 429、到点无需操作即可登录 200；前端剩余时间与 `Retry-After`/`retryAfterSeconds` 一致（±1s）；全部时间以服务端 `lockedUntil`/`expiresAt` 为准 | qa-auth | L3 `run_suite --tags ban` + L4 Playwright（倒计时） |
| R-12 | P2 | TC-A06（版本与健康） | AC-12.1–AC-12.2：`/api/health` 返回 `{"status":"ok","version":"<非空>"}` 无需认证、无额外敏感信息；启动日志含同一版本；指标/审计/日志页面页脚或配置页可见版本号 | TSE（协作 qa-auth UI 可见性） | L3 + L4；P2 结论记录 |

### 7.B 管理员认证、会话与递增封禁（R-13…R-33）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-13 | P0 | TC-B01 固定管理员与无用户管理入口 | AC-13.1–AC-13.3：全新 dataDir 后 `admin/Liang12123` 登录 200 建会话；`Admin/ADMIN`/首尾空格/口令大小写变体/空用户名/空口令均按凭据错误计数 401；不存在用户创建/删除/改密/改名端点（404/405），配置项与前端无入口（R-149 边界：无注册/改密/多用户/SSO/MFA/验证码/找回） | qa-auth | L3 `run_suite --tags auth` + L4 `login.spec` |
| R-14 | P1 | TC-K07 秘密扫描（凭据存储与不泄露） | AC-14.1–AC-14.3：全量扫描 `dataDir` 文本文件（排除按设计含 PEM 私钥的 TLS 私钥文件本身）、审计/日志 API、`staticDir`、浏览器页面源码/存储无 `Liang12123`（测试脚本/说明文档除外）；登录成功/失败响应、审计、日志无请求体 `password` 值；管理 API 无口令哈希/明文字段 | TSE | L5 扫描 `secret_scan.py`（用例含认证、trace 级别） |
| R-15 | P0 | TC-B02 登录接口与状态码 | AC-15.1–AC-15.4：正确凭据 200 含 `user.username="admin"`、随机 `csrfToken`（每次不同）、`expiresAt`≈now+TTL、`Set-Cookie`；错误凭据 401 `INVALID_CREDENTIALS` 含 `failedCount`/`remainingAttempts` 不签发 Cookie；非法 JSON/空体/缺字段/类型错误 400 `BAD_REQUEST` 且计数不变；`GET /api/auth/login` 405 + `Allow: POST` | qa-auth | L3 `run_suite --tags auth` |
| R-16 | P1 | TC-B03 会话 Cookie 属性与随机性 | AC-16.1–AC-16.3：`Set-Cookie` 含 `httpx_admin_session=<64 hex>`、`HttpOnly`、`Secure`、`SameSite=Strict`、`Path=/`、`Max-Age=<TTL>`；`csrfToken` 为 64 hex 随机串；同账号两次登录 SID 与 csrf 不同且两会话同时可用；会话 ID 不出现在 URL/响应体/日志/审计/指标与文件；`document.cookie` 读不到会话 Cookie | qa-auth | L3 `run_suite --tags auth` + L4 `login.spec` |
| R-17 | P0 | TC-B04 会话校验、过期与重启失效 | AC-17.1–AC-17.4：无 Cookie 访问 `/api/instances`、`/api/config`、`/api/metrics/snapshot`、`/api/logs`、`/api/audit`、`/api/bans` 均 401 JSON `UNAUTHENTICATED` 无业务数据；有效 Cookie `/api/auth/session` 返回 csrf 与登录一致、伪造/篡改 Cookie 401；`sessionTtlSeconds=10` 新登录 `expiresAt`≈now+10s、到期后受保护请求 401 可重登恢复；重启后旧 Cookie 401、重登正常 | qa-auth | L3 `run_suite --tags auth` |
| R-18 | P1 | TC-B05 登出 | AC-18.1–AC-18.4：登录后带 `X-CSRF-Token` logout → 204 无体、清 Cookie（置空 `Max-Age=0`）、旧 Cookie 访问 session/instances 均 401；A/B 两会话注销 A 后 B 仍可用；缺/错 CSRF 的 logout 403 `CSRF_INVALID` 且会话仍有效；未登录 logout 401；审计 `auth.logout` | qa-auth | L3 `run_suite --tags auth` |
| R-19 | P1 | TC-B06 CSRF 防护 | AC-19.1–AC-19.4：登录后不带/带错 `X-CSRF-Token` 调用 `POST /api/instances/{id}/start`、`PATCH /api/config`、`DELETE /api/instances/{id}` 均 403 `CSRF_INVALID`，配置/实例/审计无成功副作用，带正确头成功；另一会话 csrf 或伪造值 403；仅 CSRF 头无有效会话 401（认证优先）；跨站表单（SameSite=Strict 不下发 Cookie）无法改状态；GET/HEAD/OPTIONS 不要求 CSRF | qa-auth | L3 `run_suite --tags auth` 全端点矩阵（§8.3）+ L4 跨站页 |
| R-20 | P0 | TC-B07 失败计数与 IP 归属 | AC-20.1–AC-20.4（与 R-21 同套件）：IP A 错 1 次 → A `failedCount=1`；IP B 错 1 次 → B=1 且 A 仍 1；"错用户名/对的口令"与"对用户名/错口令"响应除计数外同构且均 +1；`X-Forwarded-For: 198.51.100.9` 不改变归属；`bans.json` 键为规范化 IP（IPv4-mapped→IPv4、`::1` 小写压缩） | qa-auth | L3 `run_suite --tags ban`（串行；多源 IP 见 §4.3/OPEN-09）+ L1 归一单测 |
| R-21 | P0 | TC-B07（续）失败 1–4 次提示 | AC-21.1–AC-21.2：连续 4 次错误状态序列 `401,401,401,401`，`failedCount` 1→4，`remainingAttempts` 4→1，每次 401 `INVALID_CREDENTIALS` 不签发 Cookie；第 4 次后立刻正确登录 200，再错一次 → `failedCount=1`、`remainingAttempts=4` | qa-auth | L3 `run_suite --tags ban` |
| R-22 | P0 | TC-B08 第 5 次→60s 封禁与锁定期 | AC-22.1–AC-22.4：5 次错误序列严格 `401,401,401,401,429`；第 5 次响应含 `ban{ip,failedCount:5,permanent:false,lockedUntil,retryAfterSeconds}` 且 `lockedUntil`≈完成时刻+60s（±2s），`retryAfterSeconds` 1–60 与 `Retry-After` 头一致（±1）；锁定期内正确凭据 429 无 Cookie/`user`/`csrfToken`，错误凭据 429 且 `lockedUntil` 完全相同不延长；`lockedUntil` 后（+1s）正确凭据 200（真实等待，`ban_long`） | qa-auth | L3 `run_suite --tags ban`；到期项 `run_suite --tags ban_long --run-ban-long`（串行/夜间/最终） |
| R-23 | P0 | TC-B08（续）锁定期不计数不延长 | AC-23.1–AC-23.3：1 分钟锁内连续 10 次混合尝试（正确/错用户名/错口令）全部 429；`bans.json` 与 `GET /api/bans` `failedCount=5`、`bannedUntil` 不变；`Retry-After` 单调不增；不产生会话 Cookie；每次 429 生成一条 `auth.login.blocked`（result=`denied`）不含口令；锁定期内非法 JSON 仍 400 不计数不影响封禁 | qa-auth | L3 `run_suite --tags ban` |
| R-24 | P0 | TC-B09 累计与 10 分钟档 | AC-24.1–AC-24.4：记录 `bannedUntil` 后外部改到过去+热加载 → `active=false`；再错 4 次 401 `failedCount` 6,7,8,9、`remainingAttempts` 4,3,2,1；第 10 次 429 `failedCount=10,permanent=false,lockedUntil≈+600s`、`Retry-After` ≤600；锁内正确凭据 429；再次改过去+热加载后正确登录 200 清零（或再错 → 401 `failedCount=11,remainingAttempts=4`，与 R-25 衔接）；6–9 之间成功登录清零后从 1 重计 | qa-auth | L3 `run_suite --tags ban` + L1 注入时钟状态机 |
| R-25 | P0 | TC-B10 第 15 次→永久封禁 | AC-25.1–AC-25.4：10 分钟档到期（热加载加速）后错 11–14 次 401 `failedCount` 11–14、`remaining` 4..1；第 15 次 429 `permanent=true,lockedUntil=null,retryAfterSeconds=null`、`failedCount=15`；其后连续 5 次混合尝试全 429 无会话、计数仍 15；重启后仍 429 `permanent=true`；外部删除/改写记录+热加载 → 正确 200、再错从 1 计 | qa-auth | L3 `run_suite --tags ban` + L1 注入时钟 |
| R-26 | P0 | TC-B11 成功登录清零 | AC-26.1–AC-26.4：4 次失败→正确 200→`GET /api/bans` 与 `bans.json` 无该 IP 记录→再错 `failedCount=1`；9 次失败（含 1 分钟到期后累计）→成功 200 清除→再错=1；IP A 清零不影响 IP B；`auth.login.success` 含来源 IP 按序出现；200 返回时 `bans.json` 已更新 | qa-auth | L3 `run_suite --tags ban` + L1 注入时钟 |
| R-27 | P0 | TC-B12 `bans.json` 持久化/规范/重启保持 | AC-27.1–AC-27.6：第 1 次失败后文件 `version=1`、`updatedAt` RFC3339、记录 `{ip:"127.0.0.1",failedCount:1,permanent:false,bannedUntil:null}`；第 5/10/15 次响应时文件已含 `failedCount=5/10/15`、`bannedUntil≈+60s/+600s` 或 `permanent=true,bannedUntil=null`；2 次失败重启后仍 2，再错 3 次触发 1 分钟档；1 分钟封禁重启后到期前 429、到点自动可登录；标准 JSON 解析、清零后记录移除；手工写入 `permanent:true` 记录启动即 429 permanent | qa-auth | L3 `run_suite --tags ban` + L1 文件编解码单测 |
| R-28 | P0 | TC-B13 `bans.json` 外部热加载 | AC-28.1–AC-28.6：运行中外部加 `127.0.0.1 failedCount=15 permanent=true` → ≤2s `GET /api/bans` 出现 `active=true,stage=permanent` 且正确凭据 429 permanent；外部删除或改 `bannedUntil` 为过去 → ≤2s 可登录、`active=false`（或消失）；外部改 `failedCount=4` → ≤2s 后再错 1 次触发 1 分钟封禁；改 7（无 bannedUntil）→ 下一次 8（401）、再 9（401）、再 10 触发 10 分钟；自身连续失败/封禁/清零后文件与 API 一致、不翻倍/不回退/无重复 `bans.reload` 生效事件；外部合法修改审计 `bans.reload`（actor=`system`, result=`success`, detail 记录数）并有日志 | qa-auth | L3 `run_suite --tags ban`（外部原子写文件+轮询 ≤2s） |
| R-29 | P1 | TC-B14 热加载异常/删除/启动缺失 | AC-29.1–AC-29.5：有记录时写 `{not json` → ≤2s 状态不变仍 429、进程存活、日志 warn 与审计 `bans.reload` failure（detail `{reason}`，相同坏内容不重复告警）、坏文件未被改写；修复合法 → ≤2s 生效（success `{recordCount,changed:true}`）；运行中删除 → ≤2s 清空、原封禁 IP 可登录、`GET /api/bans` 空、重建合法空 JSON、审计 `bans.reload` success detail `{deleted:true,recordCount:0}`；以非法文件（`records` 非数组等）启动 → 正常启动、`/api/bans` 空、修复后免重启加载；`failedCount=0`/非法 ip/重复 ip/非法时间任一存在 → 整份非法保留旧状态，不部分应用；未知额外字段忽略不判非法（§6.5） | qa-auth | L3 `run_suite --tags ban` |
| R-30 | P1 | TC-B15 封禁查询 API | AC-30.1–AC-30.3：1 次/5 次/10 次到期后/15 次时 `failedCount`/`permanent`/`bannedUntil`/`active`/`stage`（counting/ban_1m/ban_10m/permanent；到期 `active=false` 保留档位且按契约保留原 `bannedUntil` 值）与派生规则一致、`lastLoadedAt` 为最近成功加载/写入时刻；外部热加载后 ≤2s 反映且 `lastLoadedAt` 更新；按 `failedCount` 降序再 `ip` 升序；空记录 200 `records:[]`；未登录 401；无修改/删除封禁的 API（404/405） | qa-auth | L3 `run_suite --tags ban` |
| R-31 | P0 | TC-B16 认证与封禁审计联动 | AC-31.1–AC-31.2：序列 成功登录→错误登录→触发封禁→锁内被拒→登出 → `GET /api/audit` 有 `auth.login.success`、`auth.login.failure`×2（普通 + 触发，detail 含 `failedCount/triggeredBan/banStage/lockedUntil`）、`auth.login.blocked`（`denied`）、`auth.logout` 各一条且字段符合 R-119、无口令/会话 ID；触发封禁的失败只记一条 `auth.login.failure`（`failure`）不重复记 blocked；响应前可查（并入 TC-I02/I06 口径） | qa-auth | L3 `run_suite --tags auth,audit` |
| R-32 | P1 | TC-B17 固定阈值不可配置 | AC-32.1–AC-32.2：`GET /api/config` 的 `values` 恰为 15 个可写字段、`readOnly` 恰为 4 个只读项，无封禁阈值/时长/开关；PATCH 未知字段 422；`server.json`、实例配置、前端配置页、环境变量、CLI 均无封禁开关；修改配置不影响 5/10/15 触发点与 60s/600s/永久；不存在关闭封禁的路径 | qa-auth | L3 `run_suite --tags config,auth` + L0 字段清单扫描 |
| R-33 | P1 | TC-B18 并发计数原子性与封禁影响范围 | AC-33.1–AC-33.3：未封禁 IP 并发 4 次错误 → 4×401 最终 `failedCount=4` 无丢失/重复；清零后并发 8 次错误 → 恰 4×401+4×429、最终 `failedCount=5`、`bannedUntil` 仅设置一次（≈+60s 不延长）；审计 `auth.login.failure` 5 条 + `auth.login.blocked` 3 条；IP A 已登录会话在其第 5 次失败后访问 `/api/instances` → 401，来自 IP B 的会话仍 200；A 被封禁期间 A 的实例代理/隧道流量照常（协作 TC-E01/E18/C06） | qa-auth（协作 qa-proxy 数据面不受影响） | L3 `run_suite --tags ban`（并发线程同一 IP）+ L1 原子计数单测 |

### 7.C 实例模型、配置校验与生命周期（R-34…R-51）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-34 | P0 | TC-C01 实例模型与双端口表征 | AC-34.1–AC-34.3：创建后 GET 返回 `proxyPort`/`tunnelPort` 与请求一致且互不相等、`status.state="stopped"`、`desiredState="stopped"`、`connectedClients=0`，两端口均不可连接；启动后 proxyPort 提供 HTTPS 代理入口、tunnelPort 接受 TLS 客户端；停止后同时关闭；`id` 不可改（422）、列表按创建顺序稳定 | qa-auth（协作 qa-proxy 端口可达性） | L3 `run_suite --tags instance` |
| R-35 | P0 | TC-C02 实例字段默认值与校验 | AC-35.1–AC-35.4：仅 `name/proxyPort/tunnelPort/targetHost/targetPort` 创建 201，其余默认值逐项核对（compressionLevel=12、maxRequestBodyBytes=67108864、maxConcurrentRequests=1024、heartbeatIntervalSeconds=30、targetConnectTimeoutMs=10000、targetResponseHeaderTimeoutMs=60000、targetTlsInsecure=false、ipWhitelist=[]、targetScheme="http"、tunnelToken 43 字符 base64url）；非法 `name`/端口（0、65536、"abc"、1.5）/`targetHost`/`targetPort`/`targetScheme`/`compressionLevel`/`maxConcurrentRequests`/`ipWhitelist`/`tunnelToken` 均 422 且 `details[].field` 指明、实例数不变；只读/未知字段 422；名称仅空白/大小写不同 409 `NAME_CONFLICT`，更新自身名称不受影响 | qa-auth | L3 `run_suite --tags instance` + L1 校验单测 |
| R-36 | P0 | TC-C03 CRUD/持久化/资源外形 | AC-36.1–AC-36.4（含 R-51 AC-51.1–AC-51.3）：创建 201 完整实例→详情→PATCH 改 `name`/`ipWhitelist`→列表反映→重启仍为新值；POST 201/PATCH、start、stop、rotate 200/DELETE 204 且随后 GET 404，状态码与 `Content-Type` 一致、204 无体；不存在 id 的 GET/PATCH/DELETE/start/stop/rotate 均 404 `NOT_FOUND` JSON；列表 `{"items":[...]}` 按创建升序；创建/详情/列表对象字段值与类型一致（含 `tunnelToken`、`id`、`desiredState`、`status{state,since,lastError,connectedClients}`）；无 `password`/`csrfToken`/`session` 字段；各变更可在 `/api/audit` 查到对应事件（细则 TC-I03） | qa-auth | L3 `run_suite --tags instance` |
| R-37 | P0 | TC-C04 端口冲突与唯一性 | AC-37.1–AC-37.4：创建 `proxyPort=20001,tunnelPort=20002` 后再用 20001 或 20002 创建 → 409 `PORT_CONFLICT`；改 `adminPort=20001` → 409 `PORT_CONFLICT`；单实例 `proxyPort==tunnelPort` → 422 `VALIDATION_FAILED`（`details` 指向 tunnelPort）且不创建；已停止实例端口仍不可被其他实例配置占用，删除后可复用；`--admin-port 20001` 覆盖启动时创建 `proxyPort=20001` → 409，不带覆盖且持久化 `adminPort≠20001` 可成功；`adminPort` 与实例端口冲突时不产生修改 | qa-auth | L3 `run_suite --tags instance` + L1 端口唯一性单测 |
| R-38 | P1 | TC-C05 目标校验与"不探测" | AC-38.1–AC-38.2：`targetHost=127.0.0.1,targetPort=<无监听>` 创建+启动成功 `running`（不探测目标），一次代理请求→502 `BAD_GATEWAY`（协作 TC-E17 复核）；`targetHost` 为 `https://example.com`/`example.com/path`/`a b`/空 与 `targetScheme=ftp` → 422；`localhost`/`::1`/`127.0.0.1` 合法 | qa-auth（协作 qa-proxy 复核 502） | L3 `run_suite --tags instance,proxy` |
| R-39 | P0 | TC-C06 启动就绪、不等客户端、幂等 | AC-39.1–AC-39.4：无客户端 start 200 `state="running"`、`since` 更新、`connectedClients=0`；proxyPort HTTPS 请求可达并得 503 `NO_CLIENT_CONNECTED`（非拒连/挂起）；tunnelPort 可完成 TLS 握手；start 返回时两端口均已可连接；running 再 start 幂等 200、不重绑/不改 `since`/不影响隧道且无地址占用；重启自动恢复同样不等客户端（协作 TC-C13） | qa-proxy | L3 `run_suite --tags instance,proxy` |
| R-40 | P1 | TC-C07 启动失败原子性 | AC-40.1–AC-40.3：外部进程占用实例 `tunnelPort` 后 start → 409 `PORT_IN_USE`（`details` 指明端口）、`state="stopped"`、`desiredState="stopped"`、`lastError` 非空；`proxyPort` 未被占用（其他进程可立即绑定）；释放后再 start → 200 running；对称占用 `proxyPort`、两端口均占用同样 409 无残留监听；不影响其他 running 实例与管理面；审计 `instance.start` result=`failure`（含 `errorCode=PORT_IN_USE`） | qa-proxy | L3 `run_suite --tags instance` + 端口占用器 |
| R-41 | P0 | TC-C08 停止、在途宽限、端口释放 | AC-41.1–AC-41.5：有在线客户端/空闲隧道时 stop → 200 `state="stopped"`、`connectedClients=0`、`since` 更新、`desiredState="stopped"`、`lastError` 清空；返回后立即连接两端口被拒（连接失败非 503），立即再 start 同端口成功；目标 `/hang` 在途时 stop：≤3s+1s 返回 200、该请求错误/中断结束、端口已释放；stopped 再 stop 幂等 200 且 `since` 不变；stop 不影响其他实例/管理面，客户端进程不崩溃并在重新 start 后自动恢复（R-60）；审计 `instance.stop`；`desiredState=stopped` 持久化重启不自动启动 | qa-proxy | L3 `run_suite --tags instance`（Mock Target `/hang`） |
| R-42 | P1 | TC-C09 运行中更新：热字段与结构字段 | AC-42.1–AC-42.4：running PATCH `{name:"n2",ipWhitelist:["127.0.0.1"]}` → 200 新值、≤2s 新请求按新白名单；PATCH `{name:"n3",targetPort:<新>}` → 409 `INSTANCE_RUNNING`，`name`/`targetPort` 均未变且代理仍转发旧目标；显式提交相同值的结构字段允许通过；stop 后 PATCH 目标 → 200、start 后转发到新目标（协作 qa-proxy 复核）；running PATCH 只读（`id`/`status`/`desiredState`）或未知字段 → 422 无任何变更；同请求冷热混合时原子（任一项非法/结构冲突则全部不生效，AC-92.4） | qa-auth（协作 qa-proxy 验证转发目标） | L3 `run_suite --tags instance,config` |
| R-43 | P1 | TC-C10 删除实例 | AC-43.1–AC-43.3：running DELETE → 409 `INSTANCE_RUNNING`、仍 running 继续服务、重启仍存在；stop 后 DELETE → 204、GET 404、列表不含、重启不复活、端口可被新实例使用；删除后该实例 ID 的历史审计/指标仍可查（历史保留），审计新增 `instance.delete` | qa-auth | L3 `run_suite --tags instance` |
| R-44 | P1 | TC-C11 运行时端口互斥与释放 | AC-44.1–AC-44.3：外部占用任一实例端口 start 失败（TC-C07）；释放后 start 成功；stop 后外部监听者立即绑定该端口成功；删除后同端口新建实例并 start 成功；管理入口运行期间任何实例无法占用生效 `adminPort`（含 CLI 覆盖值，R-37.4） | qa-proxy | L3 `run_suite --tags instance` + 端口占用器 |
| R-45 | P0 | TC-C12 多实例独立与故障隔离 | AC-45.1–AC-45.3：同时运行 3 实例（不同目标标识、各自客户端）→ 各 proxyPort 由对应目标响应无错配、`connectedClients` 各自准确；停止/删除/令 A 启动失败时 B、C 连续请求全成功、管理 API 正常、A 客户端断开不影响 B/C 计数；A 的令牌不能连 B 的 tunnelPort（协作 TC-C17） | qa-proxy | L3 `run_suite --tags proxy`（3 实例夹具） |
| R-46 | P1 | TC-C13 重启恢复期望状态与客户端重连 | AC-46.1–AC-46.4：A start、B 未 start；重启服务端 ≤10s A 自动 running 且两端口可连、B 仍 stopped 端口未监听；A 的客户端（保持运行）自动重连，A 恢复后代理请求成功无需人工操作；重启前外部占用 A 的 tunnelPort → 重启后管理入口正常可用、B 正常、A `stopped`+`lastError` 非空、`desiredState` 仍 `running`，释放后手动 start 成功；对 A stop 后重启不再自动启动；优雅重启前后 `desiredState`/配置一致 | qa-proxy | L3 `run_suite --tags resilience`（重启夹具+客户端进程保持） |
| R-47 | P1 | TC-C14 运行状态可观察 | AC-47.1–AC-47.3：客户端 A、B 先后连接同实例 `connectedClients` 依次 1、2（≤2s）；kill A 后 ≤2s 变 1；stop 后 0；start 成功 `lastError=null,state="running"`；stop 后 `state="stopped",connectedClients=0`；启动失败后 `state="stopped",lastError≠null`；前端列表/详情显示的状态、连接数、`lastError` 与 `GET /api/instances/{id}` 一致（刷新后一致）；`since` 为进入当前稳定状态 UTC 时间 | qa-auth（协作 qa-proxy 提供客户端连接/强杀） | L3 `run_suite --tags instance,proxy` + L4 `overview.spec`/`instances.spec` |
| R-48 | P1 | TC-C15 管理入口优先，恢复不阻塞 | AC-48.1–AC-48.2：预置多个 `desiredState=running` 实例（≥1 个端口被外部占用）启动服务端 → ≤10s 管理入口可登录；API 2s 内返回实例列表（失败实例 stopped+lastError，其余 running 或恢复中）；不出现管理入口迟迟不可连；无任何客户端时管理入口、登录、配置、指标、日志、审计、实例启停全部可用 | qa-proxy（协作 qa-auth 登录/API 可用性） | L3 `run_suite --tags resilience` |
| R-49 | P1 | TC-C16 生命周期操作并发串行化 | AC-49.1–AC-49.3：同实例并发 10 个 start → 全部 200（幂等）或部分 409，最终仅一个监听者、GET running、两端口可服务、后续无端口冲突错误；并发交替 start/stop → 所有响应为已定义状态码，结束后 `GET.state` 与实际端口监听一致（running⇔两端口可连；stopped⇔两端口拒连），随后确定性 start/stop 成功；running 时并发 DELETE+stop → 要么 DELETE 409 且实例仍在，要么 stop 成功后 DELETE 204；无 500/半删除/端口泄漏 | qa-proxy | L3 `run_suite --tags instance`（线程并发） |
| R-50 | P1 | TC-C17 实例与隧道令牌绑定 | AC-50.1–AC-50.3：用 B 的令牌连 A 的 tunnelPort → 被拒/断开、A `connectedClients` 不增、客户端退出码 2（R-61）；用 A 的令牌成功；随机/空令牌连任一实例 → 被拒、实例仍 running、计数不变、日志/审计记录失败（不含令牌明文）；轮换 A 令牌后旧在线隧道断开、旧令牌新连接被拒、B 的在线客户端与令牌不受影响（细则 TC-D03/D14） | qa-proxy | L3 `run_suite --tags tunnel` |
| R-51 | P1 | TC-C03（资源外形与响应一致） | AC-51.1–AC-51.3：创建/详情/列表/更新/启停/rotate 的实例对象外形一致：全部可配置字段（含 `tunnelToken`）+ `id`/`desiredState`/`status{state,since,lastError,connectedClients}`；时间 UTC RFC3339、数值 number、布尔 boolean；POST 201、其余 200、DELETE 204、`Content-Type: application/json`（204 除外）；`GET /api/instances` 为 `{"items":[...]}`；对象不含 `password`/`csrfToken`/`session` 等字段；`tunnelToken` 仅出现在需认证的实例 API 响应中 | qa-auth | L3 `run_suite --tags instance` |

### 7.D 无界面客户端与隧道连接（R-52…R-65，含 R-95 轮换生效）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-52 | P0 | TC-D01 无界面 CLI 与参数 | AC-52.1–AC-52.4：独立 Rust 可执行、无 GUI/窗口/托盘/交互提示；`--help` 退出码 0 列出 `--server-host/--server-port/--token/--tls-ca/--insecure/--client-id/--log-level/--help/--version`；缺 `--server-host` 或 `--server-port` 退出码 4 不发起连接；给定参数即连接，日志可重定向，前台运行至信号；仅 `HTTPPROXY_TUNNEL_TOKEN` 可认证且 `--token` 优先；`--target/--schema/--host` 等未知参数退出码 4；边界 R-151：交付物仅 CLI 二进制、无 GUI 库/窗口 | qa-proxy | L3 `run_suite --tags tunnel`（子进程退出码/日志捕获）+ L0 二进制检查 |
| R-53 | P1 | TC-D02 隧道 TLS 与客户端证书校验 | AC-53.1–AC-53.4：默认自签实例、客户端不带 `--tls-ca`/`--insecure` → ≤10s 退出码 3，日志含证书校验失败原因，`connectedClients` 不增；`--tls-ca ca.pem --server-host localhost`（证书 SAN 匹配）→ 认证成功计数 1；`--insecure` 成功且首屏"不安全/跳过校验"警告；仅含 localhost 的证书配 `--server-host 127.0.0.1` → 退出码 3；TLS1.2/1.3 可握手；边界 R-158：无需客户端证书（无 mTLS 要求）即可连接 | qa-proxy | L3 `run_suite --tags tunnel` + `tests/common/pki.py` + L5 版本探针 |
| R-54 | P1 | TC-D03 隧道令牌认证与拒绝 | AC-54.1–AC-54.4：错误/空令牌/他实例令牌连接 → ≤2s 被拒断开、`connectedClients` 不变、目标未收到任何请求、实例仍 running；客户端错误令牌 ≤10s 退出码 2、日志明确令牌被拒且不打印完整令牌；正确令牌 → 认证成功日志、`connectedClients` ≤2s +1、此后请求才可能被处理；未完成认证发送业务帧被忽略/断开（协议探针，协作 TC-K03） | qa-proxy（协作 TSE 协议探针） | L3 `run_suite --tags tunnel`；L5 原始帧按 protocol.md v3（已固定） |
| R-55 | P1 | TC-D04 在线客户端注册与计数 | AC-55.1–AC-55.2：两客户端不同 `--client-id` 连接同实例 `connectedClients` 依次 1、2；日志含对应 client-id 与 已认证/已连接 语义；断开后计数回落；认证成功到计入在线 ≤2s；`client-id` 不唯一/不影响分发 | qa-proxy | L3 `run_suite --tags tunnel` |
| R-56 | P0 | TC-D05 目标仅由服务端配置 | AC-56.1–AC-56.3：同一客户端命令格式分别连实例 A（目标 T1）/B（T2）→ 经 A 的请求只到 T1、经 B 只到 T2；A 停止→PATCH 新 `targetPort`→start（客户端不重启不改参数）→ 重连后新请求到新目标、旧目标不再收到；客户端帮助/日志无 target/schema/目标地址类参数，本地无法改变目标；边界 R-152：无本地目标映射/路由/插件参数 | qa-proxy | L3 `run_suite --tags tunnel,proxy` |
| R-57 | P0 | TC-D06 单隧道多路复用与乱序 | AC-57.1–AC-57.3：单客户端单隧道并发 30 请求（目标对第 i 个延迟 `(30-i)*20ms` 回显 i）→ 全部返回各自 i 与 200，允许乱序，无错配；并发 10 普通请求 + 2 个 SSE → 普通请求快速成功、两 SSE 各自完整有序专属事件；目标实际收到请求数 = 发出数，每请求恰转发一次不重发 | qa-proxy | L3 `run_suite --tags proxy`（`/echo` `/slow` `/sse`） |
| R-58 | P1 | TC-D07 zstd 压缩、级别与窗口 | AC-58.1–AC-58.4：默认级别 12，1 MiB 可压缩请求/响应 SHA-256 一致，`tunnel.bytesOut < tunnel.payloadOut`（入方向同理），指标 level=12/window=512KB；设级别 1 与 22 均正常转发内容一致；级别为**隧道连接级**（architecture K-07/protocol §9）：PATCH 后新建客户端/重连的新隧道在 `SERVER_AUTH_OK.compressionLevel` 取新级别，指标 level/window 同步（22→window `4MB`），既有隧道保持建连级别；SSE 进行中 PATCH 12→3：该流继续逐事件完整到达、字节/顺序不变、无断流（旧连接保持 12），新连接按新级别工作；目标先发事件 1 后阻塞 2s 发事件 2 → 下游在事件 1 产出后 ≤1s 收到（压缩不引入批处理延迟） | qa-proxy | L3 `run_suite --tags proxy`（时间戳来自控制端口 `/emits` 与客户端接收时刻） |
| R-59 | P1 | TC-D08 心跳与死连接检测 | AC-59.1–AC-59.3：实例 `heartbeatIntervalSeconds=1`（连接级：建连前设置，`SERVER_AUTH_OK` 协商，新连接生效）空闲：约 1s 的多个心跳帧被双方记录/计数、`connectedClients` 稳定、空闲 5s 不掉线；中继在认证后 `PAUSE`（半开）→ 服务端 ≤2×1+2s（4s）内移出在线、实例仍 running、代理请求转 503、日志/指标含心跳/连接错误；新客户端随后可连；心跳帧不导致目标多收请求 | qa-proxy（TSE 中继） | L3 `run_suite --tags tunnel,resilience` + `tcp_relay.py` |
| R-60 | P1 | TC-D09 客户端自动重连与退避 | AC-60.1–AC-60.4：先启动客户端（实例未 start/服务端未启动）→ 日志显示失败并按 1,2,4,8,16,30,30…（可加少量抖动）退避重试；随后 start 实例/启动服务端 → 在退避窗口内自动认证成功、`connectedClients=1`、无需重启客户端；服务端重启（实例自动恢复）→ 客户端 ≤35s 自动重连且数据面成功；实例 stop→start → 客户端日志断开/重试不退出、start 后自动恢复；客户端收到 Ctrl+C/SIGTERM → ≤2s 退出码 0、日志记录正常退出，服务端 ≤2s（FIN）减少 `connectedClients`；认证成功后重置退避；不可重试错误不重连（退出码 2/3/4） | qa-proxy | L3 `run_suite --tags tunnel,resilience`（日志时间戳解析退避） |
| R-61 | P1 | TC-D09（续）客户端退出码与日志 | AC-61.1–AC-61.3：退出码矩阵：错误令牌→2；自签未信任→3；缺/未知参数→4；SIGINT→0（其他致命本地错误→1，可诱导时验证，否则代码评审记录）；连接被拒场景持续运行 ≥5s 不退出，日志出现多次不同时间重试记录与退避间隔；日志按行可读、每行含 UTC 时间、级别、事件语义（连接中/已连接/认证成功/被拒绝/断开/重试中/退出），`--log-level` 生效；trace/debug 日志不含完整令牌、`Authorization`/`Cookie` 头值 | qa-proxy | L3 `run_suite --tags tunnel`（各退出条件子进程） |
| R-62 | P1 | TC-D10 多客户端与请求分发 | AC-62.1–AC-62.3：两客户端在线（不同 client-id，各经独立中继）顺序 20 个普通请求 → 全部 200、目标收到恰好 20 次；两客户端各自处理数之和为 20 且均 >0（用两中继的服务器→客户端方向字节/突发增量归属）；策略均衡（不全部压给一个）；断开一个后新请求由另一个成功处理、`connectedClients` 2→1、无丢失/重复；非幂等 `/count` 20 并发 → 20 个互不相同 seq、总数=20；已交给失败客户端不重派（R-81） | qa-proxy | L3 `run_suite --tags proxy`（每客户端一中继） |
| R-63 | P0 | TC-D11 客户端断连：实例不退出、503 等待 | AC-63.1–AC-63.4：单客户端成功请求一次→强杀客户端 → ≤2s `connectedClients=0`、实例仍 `running`、两端口仍监听；紧接代理请求 ≤2s 得 503 `NO_CLIENT_CONNECTED`（非拒连/挂起）；离线保持 ≥10s：仍 running、`lastError=null`、tunnelPort 可新 TLS 握手、管理 API 正常；两客户端杀一个 → 另一个继续全部成功、计数减 1；无异步重启/重绑，日志记录断开事件与原因 | qa-proxy | L3 `run_suite --tags proxy`（`taskkill /F` 客户端） |
| R-64 | P0 | TC-D12 新客户端接入即恢复（≥3 轮） | AC-64.1–AC-64.3：强杀客户端 1 → 503 → 启动全新客户端 2（同端口同令牌）→ `connectedClients=1` → 下一次代理 200 且目标收到请求；实例 `since` 未变（未重启）；重复三轮每轮恢复成功、无端口/状态异常、最终计数与存活客户端数一致；旧客户端（自动重连模式）在实例保持 running、自身进程未重启下被服务端移出后能自动重新认证并恢复（与 R-60 联动） | qa-proxy | L3 `run_suite --tags proxy`（3 轮循环） |
| R-65 | P1 | TC-D13 客户端安全与运行约束 | AC-65.1–AC-65.3：`--insecure` 时首屏明确不安全警告、默认无；全程日志（含 debug/trace）与临时文件无完整令牌明文；进程不打开任何监听端口（`Get-NetTCPConnection` 按 PID/日志验证）；不使用 GUI 库；目标 `/slow?ms=3000` 阻塞一个请求时另一快速请求 ≤1s 完成且心跳不中断（读循环不被单请求阻塞） | qa-proxy | L3 `run_suite --tags tunnel,proxy` + L0 二进制/端口检查 |
| R-95 | P1 | TC-D14 令牌读取、修改、轮换与旧隧道驱逐 | AC-95.1–AC-95.3：running 实例有旧令牌客户端在线时 rotate → 200 新 43 字符令牌；≤2s `connectedClients=0`、旧客户端 ≤10s 退出码 2；旧令牌新连被拒（退出码 2）；新令牌连接成功并恢复请求；PATCH 非法（`abc`/非法字符/过长）→ 422 原令牌与在线客户端不受影响；PATCH 合法自定义（如 24 字符）→ 200 新令牌生效、旧隧道断开；rotate 与 PATCH 改令牌均在审计记 `instance.token.rotate`（detail 仅 `rotated:true`，不含新旧令牌；PATCH 同时改其它字段另记 `instance.update.changedFields`）；服务端日志/审计/指标 API/前端静态 JS 无令牌明文（实例 API 响应除外）；仅影响该实例（B 不受影响） | qa-proxy | L3 `run_suite --tags tunnel,instance` + L5 `secret_scan.py` |

### 7.E 代理数据面语义（R-66…R-85）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-66 | P0 | TC-E01 代理入口仅 HTTPS 与独立管理 | AC-66.1–AC-66.3：实例 running 时以信任证书的 HTTPS 客户端访问 `https://127.0.0.1:<proxyPort>/...` 成功；向 proxyPort 发明文 HTTP 无任何 HTTP 响应；不带任何管理 Cookie 正常转发；管理入口封禁该 IP 时其代理请求照常工作（R-33）；TLS1.2/1.3 可连、TLS1.0/1.1 不可用；管理入口与代理入口相互独立 | qa-proxy | L3 `run_suite --tags proxy` + L5 原始明文/TLS 版本探针 |
| R-67 | P0 | TC-E02 单目标转发、路径保真与防开放代理 | AC-67.1–AC-67.4：`/echo%2F1//a/../b?x=%20&x=2&y=` 目标收到的 raw request-target 逐字符一致（`%2F`、`%20` 大小写、重复 `x`、空值、点段/双斜杠保留）；absolute-form `GET https://evil.example:444/abs/path?q=1`（Host 为代理或 evil）只转发 `/abs/path?q=1` 到配置目标、绝不连 `evil.example:444`、目标回显 Host 为配置目标 authority；`Host: evil.example`+`X-Forwarded-Host: evil.example` 仍到配置目标、代理不自造 `X-Forwarded-*`；目标连接日志/控制 API 确认仅连 `127.0.0.1:T`；边界 R-147：无多目标/路径前缀/Host 路由，§4.2 无此类字段 | qa-proxy | L3 `run_suite --tags proxy` + L5 原始 TLS 请求构造（`/echo` 控制 API） |
| R-68 | P0 | TC-E03 方法支持与 CONNECT 拒绝 | AC-68.1–AC-68.3：GET/HEAD/POST/PUT/PATCH/DELETE/OPTIONS 逐一请求 `/echo` → 目标收到方法与请求一致、200、响应体语义正确（HEAD 无体）；`CONNECT evil.example:443 HTTP/1.1` → 405 JSON `METHOD_NOT_ALLOWED`、目标未收到任何请求/连接；`TRACE`、`BREW` 同样 405；405 带 `Allow: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS` 与 JSON 信封；边界 R-146：绝不建立任意目标 TCP 隧道，非开放代理 | qa-proxy | L3 `run_suite --tags proxy` + L5 原始请求（CONNECT/TRACE/BREW） |
| R-69 | P0 | TC-E04 请求体完整接收、保真与缓冲 | AC-69.1–AC-69.3：1 MiB 随机二进制 POST → 目标收到 SHA-256 一致、`Content-Length` 正确、方法/路径保留；chunked（无 Content-Length）任意分块二进制 → 解码后字节完全一致；空体（POST `Content-Length: 0`、无体 GET）目标收到长度 0；请求体大小正确计入 `http.requestBytes`（与 TC-G03 对账）；首版整包接收不流式上传（目标在体未完整接收前不应先收到请求，按契约验证） | qa-proxy | L3 `run_suite --tags proxy`（原始 chunked 发送 + `/hash` `/echo`） |
| R-70 | P1 | TC-E05 请求头转发策略 | AC-70.1–AC-70.3：`X-Custom: a`、多值 `X-Multi: 1`/`X-Multi: 2`、`Authorization: Bearer t` 原样到达；`Connection: X-Hop`+`X-Hop: drop`、`Proxy-Connection`、`Keep-Alive`、`Upgrade: websocket`、`TE: trailers`、`Proxy-Authorization` 均不达目标（另：`connection/content-length/expect/host/upgrade/transfer-encoding/keep-alive/te/trailer` 及 HTTP/2 伪头、Connection 逐项头一律移除）；`Host` 重写为目标 authority（非默认端口 `host:port`；默认端口 80/443 省略端口的规则由单测/绑定 80 条件用例覆盖）；其余头原样透传不增删改值（`Content-Length`/`Transfer-Encoding` 由 HTTP 栈重建）；代理不新增 `X-Forwarded-For/Proto/Host` 等（调用方自带的 XFF 原样透传） | qa-proxy | L3 `run_suite --tags proxy`（`/echo` 回显有序头列表）+ L1 头策略单测 |
| R-71 | P0 | TC-E06 响应状态码与响应头保真 | AC-71.1–AC-71.4：目标返回 201、302（`Location`，不自动跟随）、404、503 + `X-Resp: v` + 两条 `Set-Cookie: a=1`/`b=2` → 下游状态码/`Location`/`X-Resp`/两条 `Set-Cookie` 原样；gzip 响应的 `Content-Encoding: gzip` 与逐字节一致，不自动解压、不增删编码，目标回显 `Accept-Encoding` 证明代理未擅自添加；响应 hop-by-hop（`Connection: X-Remove`+`X-Remove`、`Keep-Alive`、`Upgrade`、`Proxy-Authenticate`、`Proxy-Authorization`、`TE`、`Trailer`、`Transfer-Encoding`、`Connection` 列出的头、HTTP/2 伪头）下游均不收到，其余头（`Cache-Control`/`ETag`/`X-*` 等）原样；`HEAD` 响应无体、状态与头正确 | qa-proxy | L3 `run_suite --tags proxy` + L5 原始响应解析（保留重复头/边界） |
| R-72 | P0 | TC-E07 响应体字节保真 | AC-72.1–AC-72.3：256 KiB 随机二进制（含 `0x00/0xFF`）逐字节一致（SHA-256 相等）；`204 No Content`、`304 Not Modified`（无体）与空体 200 状态/无体语义正确不凭空产生体；gzip 字节 SHA-256 与目标输出一致且可被标准 gzip 解码还原；br/deflate 同样不透明（`/br` `/deflate`）；不做字符集/换行转换 | qa-proxy | L3 `run_suite --tags proxy` |
| R-73 | P1 | TC-E08 大 Body 往返（8 MiB） | AC-73.1–AC-73.2：默认 `maxRequestBodyBytes=64 MiB` 下发送 8 MiB 随机体到 `/hash` → 目标报告长度 8 MiB 且哈希等于发送值；目标返回 8 MiB 随机体（`/bytes?n=8388608`）→ 下游 SHA-256 一致；紧接一个小请求正常成功；服务端/客户端进程存活、无异常内存增长（记录 RSS） | qa-proxy | L3 `run_suite --tags proxy,heavy`（串行） |
| R-74 | P1 | TC-E09 请求体超限 413 | AC-74.1–AC-74.2：`maxRequestBodyBytes=1024`：1024 字节 POST 正常转发；1025 字节（带 Content-Length）→ 413 JSON `PAYLOAD_TOO_LARGE`、目标计数不变；chunked 发 2048 字节 → 413、目标计数不变（入口停止读取/关闭避免无限读取）；413 后同实例后续正常请求成功、实例仍 running、并发名额不泄漏；指标 `http.requests`+1、`requests.failed`+1、`statusClasses["4xx"]`+1、`target.requests` 不变；请求体未被传给客户端/目标 | qa-proxy | L3 `run_suite --tags proxy`（原始 chunked 发送 + 监控目标统计） |
| R-75 | P0 | TC-E10 SSE 首包、逐事件与正常结束 | AC-75.1–AC-75.3：目标发头+事件 1 后阻塞 2s 再发事件 2、3 并结束 → 下游在事件 1 产出后 ≤1s 已可读到事件 1（响应头/首包未等流结束）；全部事件拼接字节与目标输出逐字节一致、顺序一致；`text/event-stream; charset=UTF-8` 与 `Text/Event-Stream` 均触发流式，`application/json` 不触发（整包）；正常结束后下游读到合法结束（chunked 终止块或等价）无悬挂；5s 持续 SSE 在 `targetResponseHeaderTimeoutMs=200` 下不被 504 中断（超时只约束响应头到达前）；含 `event:/data:/id:/retry:/注释/空行/跨块 UTF-8` 的原样顺序 | qa-proxy | L3 `run_suite --tags proxy`（`/sse`、`/sse/mixedcase`、`/emits` 时间戳） |
| R-76 | P1 | TC-E11 SSE 中断、取消传播与指标 | AC-76.1–AC-76.4：目标无限发 SSE，下游读 2 个事件后主动断开 → ≤2s 目标侧检测关闭/写失败并停止；`sse.streams.aborted`+1、`requests.failed`+1、在途数回落；目标发 2 事件后强制 RST → 下游 ≤2s 观察到流异常终止、不误计 completed；SSE 中途强杀客户端进程 → 下游 ≤5s 观察到流终止、实例仍 running、其他请求/新客户端恢复（R-63/R-64）；正常结束 SSE：`started`/`completed` 各 +1、`aborted` 不变、事件数与字节数与目标输出一致 | qa-proxy | L3 `run_suite --tags proxy`（`/sse/infinite`、`/sse/abort`、强杀/中继 RST） |
| R-77 | P1 | TC-E12 慢消费者不阻塞其他请求、内存有界 | AC-77.1–AC-77.2：下游对持续 SSE 暂停读取 5s（目标期间产出 ≥10 MiB），同时发 3 个普通请求 → 均在 ≤5s 成功；服务端/客户端进程存活，期间与之后 RSS 不随产出量线性增长（记录基线/峰值/恢复值，阈值见 §8.6/OPEN-11；出现单调增长接近产出量级即失败）；恢复读取或下游断开后系统恢复：断开流被取消（R-76），并发名额释放，新 SSE 正常 | qa-proxy（TSE 提供慢消费者工具/RSS 采样） | L3/L5 `run_suite --tags proxy,heavy`（串行） |
| R-78 | P1 | TC-E13 并发请求正确性（50 混合） | AC-78.1–AC-78.2：单实例单客户端并发 50：30 个 1 KiB–256 KiB 随机 body（`/echo` 或 `/hash`）、10 个延迟乱序（`/slow` 回显 ID）、10 个 SSE 各 5 个事件 → 全部成功、每个响应的 ID/哈希/事件与自身请求对应、无串流/截断/5xx/重置；结束后再普通请求成功、`connectedClients` 与实例状态正常、`requests.inFlight` 回落 0 | qa-proxy | L3 `run_suite --tags proxy,heavy`（串行） |
| R-79 | P1 | TC-E14 并发上限快速 503 | AC-79.1–AC-79.3：`maxConcurrentRequests=2`，目标对 `/slow?ms=1500` 阻塞：同时发 2 个 `/slow`（最终 200）并立即发第 3 个 → 第 3 个 ≤1s 内 503 JSON `CONCURRENCY_LIMIT`，目标只收到 2 次 `/slow`；两个完成后新请求 200；实例 A 触顶时实例 B 正常；A `requests.inFlight` 峰值=2；长 SSE 占用名额、结束后名额释放（`requests.inFlight` 回落）；拒绝计入 `http.requests`+`requests.failed`+5xx 不计 `target.requests` | qa-proxy | L3 `run_suite --tags proxy` |
| R-80 | P0 | TC-E15 无在线客户端快速 503 | AC-80.1–AC-80.3：running 且 `connectedClients==0` 时 GET/POST 代理请求 → ≤2s 503 JSON `NO_CLIENT_CONNECTED`、`Content-Type: application/json; charset=utf-8`、错误信封；目标未收到任何请求；实例仍 running、两端口仍监听；返回后启动并认证客户端 → 下一次请求 200、之前的 503 不会被补发；指标 `http.requests`+1、`requests.failed`+1、`statusClasses["5xx"]`+1、`target.requests` 不变 | qa-proxy | L3 `run_suite --tags proxy` |
| R-81 | P0 | TC-E16 派发后客户端断连：502/流终止、不重派 | AC-81.1–AC-81.3：目标 `/hang` 收到请求后不响应，经中继/目标统计确认客户端已接收该请求后强杀该客户端 → 下游 ≤5s 收到 502 JSON `BAD_GATEWAY`；目标计数为 1（无重发）；`requests.inFlight` 回落；另一在线客户端未收到该重试请求；SSE 已发响应头与事件 1 后强杀客户端 → 下游流 ≤5s 异常终止（错误/截断，不是正常结束）、`sse.streams.aborted`+1；两客户端仅杀一个：另一个的在途与新请求全部成功、被中断者 502、无重复执行 | qa-proxy | L3 `run_suite --tags proxy`（`/hang` `/sse` `/count` + 中继归属） |
| R-82 | P1 | TC-E17 目标错误分类映射与超时（含 TCP/TLS 阶段边界，t123/t125 CR） | AC-82.1–AC-82.4：目标端口无监听、TCP RST/拒绝、DNS 失败、网络不可达（connect 非超时错误）→ 502 `BAD_GATEWAY`（`TARGET_UNREACHABLE`/Abort1）；`/hang-headers` + `targetResponseHeaderTimeoutMs=300`（PATCH 后等待重连生效）→ 下游约 0.3–2s 内 504 `GATEWAY_TIMEOUT`（`TARGET_RESPONSE_TIMEOUT`/Abort3）；`targetConnectTimeoutMs=200` + 黑洞地址（如 10.255.255.1，视环境）→ **TCP 尚未 established** 的建连超时 504 `GATEWAY_TIMEOUT`（`TARGET_CONNECT_TIMEOUT`/Abort2），若 OS 立即报错（拒绝/DNS/不可达，非超时）则 502 并记录实际（条件子项）；**`https` 目标实际为明文端口/仅 accept 不回 ServerHello 的挂起 TLS 目标 → 在 `targetConnectTimeoutMs` 预算内返回 502 `BAD_GATEWAY` 不挂起**（`TARGET_TLS_ERROR`/Abort4；配置 1000ms 约 1.0–1.2s、≤4s；默认 10000ms 约 10s 返回 502；目标明文 handler 收到 0 HTTP 请求；不得用 504 替代 502）；TCP 已 established 后 TLS 握手超时/证书链或主机名校验失败/TLS alert/握手 EOF/IO 错误 → 502 `TARGET_TLS_ERROR`；总预算为 TCP+TLS 共享 `targetConnectTimeoutMs` 同一 deadline（不新增配置项/不改默认值）；TCP/TLS 之后的 `hyper::client::conn::http1::handshake` 超时/错误 → Protocol/Internal（Abort5/8）→ 502（不归 TCP connect timeout）；目标返回 503+自定义体 → 原样透传 503 与体，`requests.completed`+1、`target.5xx`+1、`target.failures` 不增；目标 https 自签 `targetTlsInsecure=false` → 502，PATCH true 等待重连后 ≤2s（容差 2.2s）同客户端进程新请求 200；目标 200+SSE 头后挂起 3s（header timeout 300）→ 流不被 504 中断、后续事件正常到达；响应头后目标断开：普通响应下游中止/截断不可伪装完整成功，SSE 终止（R-76）；502/504 计 `requests.failed`、`target.failures`/对应错误类、5xx；目标 4xx/5xx 不计失败 | qa-proxy | L3 `run_suite --tags proxy`（Mock Target `/hang-headers` `/close-before-headers` `/malformed` `/close-mid-body`；TLS 哑目标仅 accept 不回 ServerHello） |
| R-83 | P1 | TC-E18 IP 白名单执行、热生效与作用域 | AC-83.1–AC-83.4：`ipWhitelist=["10.0.0.0/8"]` 时 127.0.0.1 经 proxyPort → 403、`Content-Type: text/plain`、体严格 `Forbidden: IP not allowed`、目标未收到请求、不读取/转发请求体；`["127.0.0.0/8","::1"]`、`["127.0.0.1","# c",""]` 命中 127.0.0.1；`["127.0.0.2"]` 不放行源 127.0.0.1；从 `::1` 或加入 127.0.0.1 后放行；running PATCH 为 10/8 → ≤2s 新请求 403，再 PATCH `[]` → ≤2s 恢复 200，全程不重启实例；同一时刻管理入口从 127.0.0.1 不受白名单影响、tunnelPort 接受客户端不受影响；计 `http.blocked` 与 per-IP `blocked`、写日志，不记 `http.requests`/`methods`/`statusClasses`/`target.*` | qa-proxy | L3 `run_suite --tags proxy`（多源 IP 见 §4.3/OPEN-09）+ L1 CIDR 单测 |
| R-84 | P1 | TC-E19 目标 HTTPS 与 targetTlsInsecure（含 4 字段热重连/阶段边界，t123/t125 CR） | AC-84.1–AC-84.3：自签 HTTPS 目标默认 → 502 `BAD_GATEWAY`；PATCH `targetTlsInsecure=true` **实际变化**→服务端关闭旧隧道；**等待 `connectedClients` 恢复 1/重试新请求，PATCH 200 后 ≤2.2s 内同客户端进程同请求 200 且内容正确、SSE 正常**（记录重连耗时；重连窗口内 503/旧在途终止允许，不要求窗口内每次请求 200；实例保持 running、since/token 不变、不产生 token.rotate 审计）；受信任证书目标（系统信任测试 CA，条件项）→ 默认即成功；**`targetScheme=https` 目标实际为明文端口（或挂起不回 ServerHello 的目标）→ 在 `targetConnectTimeoutMs` 预算内返回 502 `BAD_GATEWAY`、不挂起**（配置 1000ms 约 1.0–1.2s、≤4s；默认 10000ms 约 10s；`targetPlainRequestsSeen=0`、实例 running、客户端仍运行；**不得用 504 替代 502 或降低 AC-84.3**）；TCP 尚未 established 的建连超时→504（`TARGET_CONNECT_TIMEOUT`，与 TLS 阶段区分见 R-82 行）；TCP 拒连/DNS/不可达→502 `TARGET_UNREACHABLE`；TCP 已 established 后 TLS 握手超时/失败/证书链或主机名校验失败/TLS alert/握手 EOF/IO 错误→502 `TARGET_TLS_ERROR`；响应头等待超时→504 `TARGET_RESPONSE_TIMEOUT`；`hyper` HTTP/1 client handshake 超时/错误→Protocol/Internal（5/8）→502；总预算为 TCP+TLS 共享 `targetConnectTimeoutMs` 同一 deadline；SNI/主机名校验按 `targetHost`（测试 CA 叶 SAN 匹配时成功、不匹配时 502）；HTTPS 目标普通/SSE/错误映射与 HTTP 一致；`maxRequestBodyBytes`/`targetConnectTimeoutMs`/`targetResponseHeaderTimeoutMs` 热重连回归与负向说明见 §8.6。 | qa-proxy（TSE 提供 TLS Mock Target） | L3 `run_suite --tags proxy`（`targetTlsPort`；E19 两方法保留原 502/时间断言并在新 RC 复测） |
| R-85 | P2 | TC-E20 代理错误格式与不泄露内部信息 | AC-85.1–AC-85.3：触发 6 类代理错误 `NO_CLIENT_CONNECTED`(503)、`CONCURRENCY_LIMIT`(503)、`METHOD_NOT_ALLOWED`(405+Allow)、`PAYLOAD_TOO_LARGE`(413)、`BAD_GATEWAY`(502)、`GATEWAY_TIMEOUT`(504)（白名单 403 为固定纯文本例外）→ 状态码、`Content-Type: application/json; charset=utf-8`、`error.code`/`error.message` 合法 JSON、无 `stack`/`panicked at`/源文件路径；目标自定义 500 JSON/文本体原样到达（不被替换）；任何代理错误体/头不含 `tunnelToken`、管理员会话、CSRF 或目标主机配置之外内部信息；P2 结论记录；**E20 热字段子项（t123/t125 CR）**：`test_six_proxy_error_envelopes…` 中 PATCH `targetResponseHeaderTimeoutMs`（如 5000→300）后**必须等待重连**（`connectedClients=1`/重试新请求）再请求 `/hang-headers?maxWaitMs=10000`，断言 **504 `GATEWAY_TIMEOUT` 且耗时约 0.3–2s**（≤~2s；旧 5000ms AUTH_OK 快照会拖到 5s，禁止只判 504 假通过）；不得把旧连接快照返回的 504 记为热字段通过 | qa-proxy | L3 `run_suite --tags proxy` |

### 7.F 配置全量可管与生效语义（R-86…R-98）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-86 | P0 | TC-F01 配置清单唯一来源、全量可管 | AC-86.1–AC-86.3：§4.1 的 15 个可写服务端字段全部出现在 `GET /api/config`、可被 `PATCH` 修改并出现在前端配置页（TC-F04 执行 UI 部分）；4 个只读项出现且不可改；§4.2 除只读 `id`/`status`/`desiredState` 外全部字段可经创建/编辑 API 与前端表单设置并回读一致（TC-F03）；清单外字段提交 → 422 无修改；不存在仅存在于环境变量/CLI/代码常量的服务端业务配置；边界 R-157：§4.1 无远程外发/告警配置项 | qa-auth | L3 `run_suite --tags config` + L4 `config.spec` + L0 字段清单扫描 |
| R-87 | P0 | TC-F02 配置 GET/PATCH、pendingRestart、原子性 | AC-87.1–AC-87.5：全新启动 `values` 等于 §4.1 默认值，`applyMode` 中 `adminBind/adminPort/tlsCertFile/tlsKeyFile` 为 `restart`、其余 11 项 `hot`，`pendingRestart=[]`，`readOnly` 含 4 项；`PATCH {logLevel:"debug",metricsIntervalSeconds:1}` → 200 与随后 GET 的 `values` 为新值、`pendingRestart` 仍空、热生效；`PATCH {adminPort:<新空闲>}` → 200 `values` 新、`effective` 旧、`pendingRestart` 含 `adminPort`，无 CLI 重启后 `effective` 新、该标志消失；`PATCH {logLevel:"debug",adminPort:0}` → 422 原子（`logLevel` 仍原值、`details` 含 `adminPort`）；未登录 GET/PATCH 401、PATCH 缺 CSRF 403；PATCH 只读键/`effective`/`pendingRestart`/`applyMode`/`readOnly`/未知键 422 | qa-auth | L3 `run_suite --tags config` + L1 配置校验单测 |
| R-88 | P0 | TC-F03 实例配置经前端全量可管 | AC-88.1–AC-88.4：打开创建表单 15 个可配置字段均有可见中文标签输入控件（有默认值者预填）；填写全部字段提交 → 列表/详情值与提交一致、`GET /api/instances/{id}` 同名字段对应；非法端口/CIDR/`compressionLevel` → 对应字段错误、表单不关闭、其他输入保留；运行中编辑：结构字段禁用或提交后显示"运行中不可修改结构字段"错误，热字段保存成功并刷新；只读 `id/status/desiredState` 展示；409 冲突显示中文可读提示 | qa-auth | L4 Playwright `instances.spec`（+ API 复核） |
| R-89 | P0 | TC-F04 配置页覆盖全部项（含 R-130） | AC-89.1–AC-89.4 与 AC-130.1–AC-130.5：配置页分区列出 15 个可编辑控件 + 4 个只读展示（合适控件：文本/数字/布尔/枚举），每项中文标签/说明/范围/当前生效值与"热生效/重启生效"徽标；默认值与 API 一致；逐项修改保存并刷新回读与 `GET /api/config` 一致（含 `tlsCertFile/tlsKeyFile` 合法 PEM 路径、`adminBind`/`adminPort`）；`adminPort` 保存后显示"待重启生效"/"需重启"提示，重启后新端口打开页面值生效且徽标恢复；越界值（`metricsIntervalSeconds=0`、`logLevel="verbose"`）显示对应字段错误、后端值不变、其他字段不被清空；`logLevel=debug`+`metricsIntervalSeconds=1` 保存成功提示、刷新显示新值、无待重启标记；只读 4 项可见且无编辑控件 | qa-auth | L4 Playwright `config.spec`（+ API 复核） |
| R-90 | P1 | TC-F05 热生效字段及 ≤2s 时限 | AC-90.1–AC-90.4：`sessionTtlSeconds=10` 后新登录 `expiresAt`≈now+10s（既有会话原到期不变）；`logLevel="debug"` 后 ≤2s 产生 debug 日志可 `GET /api/logs?level=debug` 查到，改回 `info` 后新 debug 不再出现；`metricsIntervalSeconds=1` 后 ≤3s 快照 `ts` 以约 1s 步进、`intervalSeconds=1`，改回较大值步进随之变化；`metricsEnabled=false` 后 ≤2s 快照 `enabled:false` 且不再新增采样/落库，改回 `true` ≤2s 恢复且计数器不复位；保留期类字段保存后按新值生效（清理按新值，见 TC-G12/G14） | qa-auth（协作 TSE：指标/日志侧观测） | L3 `run_suite --tags config` |
| R-91 | P1 | TC-F06 重启生效字段语义与失败行为 | AC-91.1–AC-91.3：PATCH `adminPort` 新空闲端口 → 旧端口仍服务直至重启，重启后仅新端口提供管理入口、`pendingRestart=[]`；配置合法新证书/私钥 PEM → 保存 200、`pendingRestart` 含 `tlsCertFile`/`tlsKeyFile`，重启后管理入口/实例代理/隧道三面出示新证书；保存后重启前删除证书文件或占用新管理端口 → 重启进程非零退出并说明失败字段（不回退旧值静默运行），修复后重启成功；CLI 覆盖 `admin-bind/admin-port` 时 `effective` 为 CLI 值、`pendingRestart` 仍标出差异 | qa-auth（协作 TSE：证书指纹/端口探针） | L3 `run_suite --tags config` + `tests/common/pki.py` + 端口占用器 |
| R-92 | P1 | TC-F07 配置校验规则与错误模型 | AC-92.1–AC-92.4：对 §4.1 每个数值字段测下界-1、上界+1、非数字字符串、小数/布尔误用 → 422 且 `details[].field` 正确（实例数值字段同规则由 TC-C02 覆盖）；`{"logLevel":"verbose","metricsIntervalSeconds":0,"metricsEnabled":"yes"}` → 422 且 `details` 至少含 3 个字段错误、全部不生效；非法 JSON `{` → 400 `BAD_REQUEST`，合法 JSON 类型错误 → 422，均为 JSON 错误信封；实例 PATCH 同时含合法热字段与非法字段 → 422 原子（热字段也不生效）；整数/布尔/枚举严格类型（"10"、10.5、null、true 误用、枚举大小写）；`tlsCertFile/tlsKeyFile` 允许 null 且需成对存在；错误响应无部分写入 | qa-auth | L3 `run_suite --tags config` + L1 校验单测（边界穷举） |
| R-93 | P1 | TC-F08 白名单配置规范化、原子性与前端 | AC-93.1–AC-93.3：PATCH `["10.0.0.0/8","127.0.0.1","# 本地"]` → 200 回读 `["10.0.0.0/8","127.0.0.1"]`、本机请求放行；PATCH `["127.0.0.1","10.0.0.0/99"]` → 422 且原白名单继续生效（之前放行/拒绝行为不变）；前端多行文本 `127.0.0.1\n# c\n10.0.0.0/8` 保存 → API 存储/回读 `["127.0.0.1","10.0.0.0/8"]`、生效正确；数组元素不接受逗号拼接多条；单项首尾空白 trim、空白项与 `#` 注释丢弃、有效条目保持原文本与顺序（仅去重/不改写 CIDR）；规范化后为空=关闭白名单 | qa-auth | L3 `run_suite --tags config` + L1 CIDR 单测 + L4 `instances.spec` |
| R-94 | P1 | TC-F09 压缩级别配置校验与热生效 | AC-94.1–AC-94.3：running PATCH `compressionLevel=22` → 200；≤2s 指标/实例视图 level 22、window `4MB`；按连接级语义（architecture K-07）新建客户端/重连后原始 `SERVER_AUTH_OK.compressionLevel=22` 且请求成功、内容可还原一致（既有隧道保持建连级别；线缆内容由 TC-D07 复核）；PATCH `0`/`23`/`"fast"`/`12.5` → 422 原级别不变；进行中 SSE 在该 PATCH 后继续完整到达（旧连接按原级别，同 AC-58.3）；前端数字输入与范围提示（TC-F03） | qa-auth（协作 qa-proxy 线缆/指标） | L3 `run_suite --tags config,proxy`（TC-D07） |
| R-96 | P1 | TC-F10 非 bans 配置文件的外部修改边界 | AC-96.1–AC-96.3：运行中手工把 `instances.json` 改成非法 JSON → 进程不崩溃、`GET /api/instances` 仍返回原有效配置、后续 API 修改成功并写出合法文件；停止服务端后把 `server.json` 改成非法 JSON 再启动 → 非零退出并明确报错；修复后启动成功且数据仍在；旧版 `server.json` 删除 `logLevel` 与 `metricsStoreTopIps` → 启动按默认 `info`/`100` 补全且 `GET /api/config` 可见；运行中手改其他配置文件不保证热生效、不污染内存 | qa-auth | L3 `run_suite --tags config,resilience` |
| R-97 | P0 | TC-I03 配置与实例变更审计（见 7.I） | AC-97.1–AC-97.3：`config.update`、`instance.create/update/delete/start/stop/token.rotate` 每类成功操作各有一条 `success`、`actor="admin"`、`sourceIp` 实际、`target` 正确；`PATCH {"logLevel":"debug"}` 的 detail 含 `logLevel` 与新值 `debug`，不含令牌/口令/私钥；端口被占用致 start 失败 → `instance.start` result=`failure`、detail 含 `PORT_IN_USE`；失败/成功均在响应前写入（细则 §7.I） | qa-auth | L3 `run_suite --tags config,audit` |
| R-98 | P1 | TC-F11 配置持久化与重启保持 | AC-98.1–AC-98.3：修改若干服务端字段（热+重启项）与实例字段后重启 → `GET /api/config` 的 `values`、`GET /api/instances` 全部与重启前一致、热字段按新值生效；仅含部分字段的旧 `server.json` 启动 → 缺失字段取默认、已有字段不被覆盖；API 保存成功到立即强杀再重启 → 已保存值仍在（原子落盘，与 TC-A09 联动） | qa-auth（协作 TSE 强杀 harness） | L3 `run_suite --tags config,resilience` |

### 7.G 指标 Metrics（R-99…R-112）

> 指标类断言统一先 `quiesce()` 取基线；口径详见 §8.7。`metricsIntervalSeconds` 在测试中设为 `1`（合法最小值）；除专门验证禁用外保持 `metricsEnabled=true`。

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-99 | P0 | TC-G01 指标采集范围与全局/实例维度 | AC-99.1–AC-99.3：快照包含 §6.6 全部信息域（totals/deltas/rates/trends/requestSeries/sseSeries/gauges/gaugePeaks/methods/statusClasses/errorsByCategory/buckets/tunnel/ips/paths/instances/process/storage）；每个运行实例在 `instances[]` 有独立条目（`id,name,state,connectedClients,totals`）；两实例产生不同流量后：全局快照 `http.requests` = 两者之和，`?instanceId=A` 只统计 A（B 请求不计入，`instances` 仅 A）；`metricsEnabled=false` 时请求照常成功（TC-G14） | qa-proxy | L3 `run_suite --tags metrics`（2 实例夹具） |
| R-100 | P0 | TC-G02 快照 API 结构与过滤 | AC-100.1–AC-100.3：默认启动后 `GET /api/metrics/snapshot` 200 `enabled:true,role:"server"`，§6.6 全部顶层字段存在且类型正确（空数据时数组空/计数 0，不缺失）；带存在 `instanceId` 仅返回该实例维度（`totals` 只统计该实例、`instances` 仅该实例、`process/storage` 仍进程级）；非法 UUID → 422 `VALIDATION_FAILED`；合法 UUID 但不存在 → 404 `NOT_FOUND`；未登录 401；禁用后快照为 `{"enabled":false,"ts":<now>}`，恢复后再次包含全部字段 | qa-proxy | L3 `run_suite --tags metrics` |
| R-101 | P0 | TC-G03 请求计数口径（六条台账） | AC-101.1–AC-101.6：① 成功 GET `/ok`（目标 10 字节）：`http.requests`+1、`requests.completed`+1、`requests.failed`+0、`http.blocked`+0、`statusClasses["2xx"]`+1、`target.requests`+1、`methods["GET"]`+1、`http.responseBytes`+10、`ips` 来源 IP 行 requests+1/responseBytes+10、`paths` `/ok` 行 requests+1；② 白名单拦截一次：`http.blocked`+1、`http.requests` 不变、`methods/statusClasses/target.requests` 不变、per-IP `blocked`+1；③ 无客户端请求：`http.requests`+1、`requests.failed`+1、`completed` 不变、`statusClasses["5xx"]`+1、`target.requests` 不变；④ 一次 413：`http.requests`+1、`requests.failed`+1、`statusClasses["4xx"]`+1、`target.requests` 不变；⑤ 目标 503 被中继：`http.requests`+1、`completed`+1、`failed` 不变、`statusClasses["5xx"]`+1、`target.requests`+1、`target.5xx`+1、`target.failures` 不变；⑥ 正常 SSE（3 事件 30 字节）：`http.requests`+1、`completed`+1、`sse.streams.started`+1、`completed`+1、`sse.events`+3、`sse.bytes`+30、`http.responseBytes`+30、`target.sseEvents`+3、`target.sseBytes`+30 | qa-proxy | L3 `run_suite --tags metrics`（§8.7 台账；Mock Target `/ok` `/sse` `/slow`） |
| R-102 | P1 | TC-G04 延迟与大小分桶 | AC-102.1–AC-102.3：一次成功普通请求后 `latency.server.total`+1、恰有一个 `latency.server.*` 桶 +1、`buckets["latency.server.total"]` 与各桶之和一致；`size.request.total`/`size.response.total` +1 且按体大小落桶；`latency.target.total`+1；目标响应 5 字节、请求体 2048 字节 → `size.response` 落 `1KB` 桶、`size.request` 落 `10KB` 桶；`latency.server.maxMs`/`latency.target.maxMs` 可读且 ≥0；SSE 正常结束 → `duration.sse.total`+1、`duration.targetSse.total`+1、`latency.server.total` 不因该 SSE 增加；桶阈值/标签（[10,50,100,500,1000,5000]ms、[1024,10240,102400,1048576]B、`>5s`/`>1MB`）由 L1 单测穷举边界；桶为进程生命周期累计、重启归零（R-112） | qa-proxy（阈值由 L1 单测佐证） | L3 `run_suite --tags metrics` + L1 分桶单测 |
| R-103 | P1 | TC-G05 SSE 指标 | AC-103.1–AC-103.3：正常 SSE（3 事件）同 AC-101.6，结束后 `sse.streams.aborted` 不变、`sse.events=3`、`sse.bytes=30`、`target.sseEvents=3`、`target.sseBytes=30`；下游中途断开：`started`+1、`aborted`+1、`completed` 不变、`requests.failed`+1、`requests.completed` 不变；同时保持 1 条长 SSE 未结束：`started - completed - aborted = 1`，结束后差值归 0；`sseSeries` 最近 ≤60 个 1 秒增量（旧→新）末段出现对应事件计数；平均每流事件数 = `sse.events / sse.streams.started`（started=0 时为 0）；每流最多计一次 aborted | qa-proxy | L3 `run_suite --tags metrics,proxy`（SSE 夹具） |
| R-104 | P1 | TC-G06 隧道指标 | AC-104.1–AC-104.4：无客户端 `tunnel.opens=0, active=0`；一个客户端认证成功 `tunnel.opens`+1、`tunnel.active=1`、`instances[].connectedClients=1`；断开后 `closes`+1、`active=0`；经其完成一次普通请求：`packetsOutByType.REQUEST`+1、`packetsInByType.RESPONSE`+1、`bytesOut>0, bytesIn>0, payloadOut>0, payloadIn>0`；一次 SSE 至少出现 `SSE_HEAD`/`SSE_CHUNK`/`SSE_END` 的收发计数（服务端出站为 REQUEST 等、入站记 `packetsInByType`；客户端出站按 protocol §13 映射记入 `packetsInByType` 对应键）；等待心跳间隔后 `heartbeatsOut/In` 增加；令牌错误连接不增加 `tunnel.opens`；`tunnel.active = opens - closes ≥0`；快照 `tunnel.compressionLevel`/`window` 为实例当前生效配置级别（全局快照按 api-contract 取任一/最近实例配置，带 `instanceId` 精确；连接级协商值用原始 `SERVER_AUTH_OK` 验证）；`tunnel.bytes*` 为 zstd 线上实际字节、`payload*` 为业务帧载荷（HEARTBEAT payload 0），`packets*ByType` 至少 6 键并追加 ABORT/TARGET_RESULT/WINDOW_UPDATE | qa-proxy | L3 `run_suite --tags metrics,tunnel` |
| R-105 | P1 | TC-G07 Top IP/路径、规范化、基数保护 | AC-105.1–AC-105.4：请求 `/users/123`、`/users/456`、`/users/abc`、`/items/42?x=1` → `paths[]` 出现 `/users/#`(requests=2)、`/users/abc`(1)、`/items/#`(1，query 不参与)；`metricsMaxPaths=1` 且请求 3 个不同路径 → `paths[]` 最多 1 个普通行 + `__overflow__` 行且 `__overflow__.requests≥2`、`__overflow__` 排最后；`metricsStoreTopPaths=1`、`metricsMaxPaths=10` 请求 3 个路径 → 最多 1 个 Top 行（无内存溢出）；`metricsMaxIps`/`metricsStoreTopIps` 同规则；一个汇总周期无任何新请求 → 下一周期 `ipsFromPreviousPeriod=true`（此前非空）且沿用行不变、该周期 `ip_usage` 不新增行；`pathsFromPreviousPeriod` 同理；未知方法 `BREW`(405)+`GET`：`http.requests`+2、`methods["OTHER"]`+1、`methods["GET"]`+1；标准方法大写原样，其余归 `OTHER`；排序 requests 降序、同值键升序；路径规范化（空→`/`、纯数字段→`#`、控制字符→`?`、总长截断 128、百分号编码保留）由 L1 单测穷举 | qa-proxy（规范规则由 L1 单测佐证） | L3 `run_suite --tags metrics` + L1 路径规范化单测 |
| R-106 | P1 | TC-G08 错误分类指标 | AC-106.1–AC-106.3：目标不可达一次 → `errors` 与 `errorsByCategory["target"]` 均 +1、`target.failures`+1、`requests.failed`+1；请求处理中强杀客户端 → `errors` 增加且 `target` 或 `tunnel.*` 至少一类增加、无 panic 退出；`errors` 总数 = 各分类之和（含 `server.fatal/handle.error/dispatch/tunnel.client/tunnel.receive/tunnel.send/tunnel.heartbeat/tunnel.connection/target`）；成功请求不增加 `errors`；代理主动拒绝（白名单/413/并发/无客户端）不要求计入 `errorsByCategory`；每类可在快照 `errorsByCategory` 与 SQLite `error_stats` 看到 | qa-proxy | L3 `run_suite --tags metrics,proxy` |
| R-107 | P1 | TC-G11 进程与存储健康指标（+边界 R-154/R-155） | AC-107.1–AC-107.3：`process{uptimeSeconds>0,cpuPercent≥0,rssBytes>0,threads≥1}` 合理；`storage.dbPath` = `<dataDir>/metrics/metrics.db` 规范化路径；正常运行若干周期 `storage.written` 增加（单位=成功写入的**实例快照批次数**，每实例每周期 1）、`dropped=0`、`lastWriteMs≥0`、`writeFailures=0`、`queueSize≥0`（队列容量 64）；将 metrics 存储置为不可写（目录替换为同名文件/只读）→ `writeFailures` 或日志错误增加、代理请求仍成功、管理入口仍可用、可恢复（细则 TC-G14）；边界 R-154：不生成 `metrics.log`、不导入旧 `metrics.db`、不读取 JVM 系统属性；边界 R-155：不要求 JVM 堆/GC/类加载字段（以四字段替代） | TSE | L3 `run_suite --tags metrics,resilience` |
| R-108 | P1 | TC-G12 SQLite 四表两视图、写入内容、保留期 | AC-108.1–AC-108.4：`metricsIntervalSeconds=1`，完成 AC-101.1 请求并等待 ≤1s+3s：标准 SQLite 客户端打开 `metrics.db`（WAL、可并发读）：四表存在且列/主键/索引至少符合 R-108/architecture §10.3（`metric_samples` 追加 `instance_id TEXT`、索引 `(name,ts)/(ts)/(kind,ts)/(instance_id,kind,ts)`；`ip_usage/path_usage/error_stats` 保持全局主键；另有 `v_requests_10s` 视图）；`metric_samples` 按实例写行（`role='server'`），`ip_usage/path_usage/error_stats` 写全局聚合行；`metric_samples` 中 `kind='delta' AND name='http.requests'` 的 `SUM(value)` = 请求数；存在 `kind='bucket'`，有非零速率时存在 `kind='rate'`；不存在 `kind='total'` 的行；不存在 `value=0` 的行；`ip_usage`/`path_usage` 含对应行；`kind` 仅取 `delta/gauge/gaugePeak/rate/bucket/count`，`role="server"`；写入内容覆盖至少列出的 delta/gauge/gaugePeak/rate/bucket/count 名称与 dim；`SELECT bucket, role, requests FROM v_requests_1m` 与 `v_metric_1m` 可执行并查到分钟桶；重启后旧数据仍在、新周期追加；`metricsRetentionDays=1` 并直连 SQLite 向四表插入 `ts=now-2d` 旧行 → 写线程清理（每小时；首个写周期是否立即触发在 G1 确认，OPEN-10）后旧行被删、新行保留；沿用上一周期快照的 `ip_usage/path_usage` 不重复写；`error_stats` 写各周期非零错误分类；值 0 跳过、不写 `kind='total'`；清理四表同一节奏、不阻塞业务 | TSE | L3 `run_suite --tags metrics`（sqlite3 独立连接 + 直写旧行） |
| R-109 | P1 | TC-G13 趋势聚合与历史查询 API | AC-109.1–AC-109.3：快照 `trends` 对 `http.requests,http.requestBytes,http.responseBytes,sse.events,errors` 各含 `@1m/@10m/@1h/@24h`（最近 60/600/3600/86400s 历史 `kind='delta'` 同 name 之和；实例维度按 api-contract）；产生请求（interval=1）等 ≥2 周期：`trends["http.requests@1m"] ≥ 实际请求数`；`GET /api/metrics/history?metric=http.requests&range=1m` 的 `points` 非空、升序、`sum(value) ≥ 实际请求数`、`stepSeconds=1`；`range=10m` → `stepSeconds=60` 且桶 `ts` 为 60 的倍数；`range` 默认 `1h`；支持至少 `http.requests,http.requestBytes,http.responseBytes,sse.events,errors,tunnel.bytesOut,tunnel.bytesIn,target.requests`；`metric=nope` 或 `range=2h` → 422；非法 `instanceId`（非 UUID）→ 422、合法但不存在 → 404；`instanceId` 过滤只含该实例；无数据 `points:[]`；DB 不可用/读取失败 → 200 `points:[]` 并记日志/失败指标（api-contract §4.8）；未登录 401；重启后仍能查到重启前桶数据；持续写入时历史 API 合理时间返回 | TSE | L3 `run_suite --tags metrics`（SQLite 结果与 API 交叉核对） |
| R-110 | P1 | TC-G14 指标异步、有界队列、禁用与故障隔离 | AC-110.1–AC-110.3：SQLite 不可写（目录变文件/只读）→ 请求仍 200、`storage.writeFailures` 或日志错误增加、队列不无限阻塞业务；恢复可写后新周期可落库；`metricsEnabled=false` 持续 3 个原周期：`metric_samples` 最大 `ts` 不再增长、代理请求与管理 API 正常、快照 `enabled:false`；改回 `true` 后 ≤2s 恢复且新样本出现；关闭前 `http.requests=N`，关闭期间完成 1 次代理请求，重新启用后首个周期仍为 N（停用期间不采集、计数器未重置），再完成 1 次请求下个周期 N+1；历史库保留但停用期间不新增；队列有界容量 64（`sync_channel(64)`）满时丢弃新快照并 `storage.dropped`+1，不阻塞业务；写线程每批最多 16 个实例快照、失败 rollback 下批重连，`written` 按实例快照批次数计；指标采集不阻塞代理主链路 | TSE | L3 `run_suite --tags metrics,resilience`（故障注入 + 直接查 SQLite） |
| R-111 | P0 | TC-G09 指标端到端对账（AC-111 台账） | AC-111.1–AC-111.3：全新 `dataDir`、`metricsIntervalSeconds=10`（保证各操作落在同一汇总周期，§8.7）、一个 running 实例 + 在线客户端；按 §8.7 台账依序产生：成功 GET `/a`（响应 100B）、成功 POST `/b`（请求体 50B/响应 20B）、SSE `/sse`（3 事件×10B=30B、事件间隔 60ms、正常结束）、白名单拦截的 GET `/blocked`、无客户端时一次请求（停客户端→请求→恢复客户端）；等待 ≥2 汇总周期后快照各字段增量与台账完全一致（`http.requests/completed/requestBytes/responseBytes/sse.*/target.*/ips/paths` 等），`tunnel` 帧计数相应增加；SQLite `SUM(value)`（按 kind/name）与快照增量一致（`delta` 的 http.requests/requestBytes/responseBytes/sse.events/errors 等）；前端“指标”页对应数值与快照一致（±1 刷新周期，协作 TC-J07） | qa-proxy（TSE 提供 `metrics_oracle.py` 台账对账） | L3 `run_suite --tags metrics`（串行，Mock Target `/a` `/b` `/sse`） |
| R-112 | P2 | TC-G10 速率、迷你序列、重启归零 | AC-112.1–AC-112.2：以约 5 次/秒恒定速率发请求 5 秒 → `rates["http.requests@10s"]` 在 2–8 之间（采样精度内），`requestSeries` 长度 ≤60 且末尾若干项非零；静默 3 个周期后速率下降；服务端重启后首次快照 `totals.http.requests` 从 0 开始（仅重启后流量），`trends["http.requests@1m"]` 仍含重启前历史增量，`rates` 从 0 平滑上升；`requestSeries/sseSeries` 旧→新 ≤60；`deltas` 为相对上一汇总周期增量（重启后首周期相对 0）；P2 结果与实测记录 | qa-proxy | L3 `run_suite --tags metrics,p2` |

### 7.H 日志（R-113…R-117）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-113 | P0 | TC-H01 日志持久化、格式与保留 | AC-113.1–AC-113.4：全新启动后 `GET /api/logs` 可查到 ≥1 条 `info` 启动日志（含版本/数据目录/管理入口信息、不含秘密）；触发实例启动、登录失败、客户端断开 → ≤2s 日志 API 出现对应 `module` 与关键词条目、字段完整（`ts/level/module/message`，可选 `instanceId/requestId/clientId`）、时间倒序；重启服务端后重启前日志仍可查、`<dataDir>/logs/server.log`（JSONL）存在；轮转 `server.log.1…10`（当前 ≥16 MiB 时后移、最旧删除）由专门用例验证；`logLevel=warn` 时 info 不再新增但历史可查；日志写出 ≤2s 可查（启动从文件尾部加载内存环形缓冲 20,000 条）；持久化失败（只读/目录变文件）不崩溃并向 stderr 报错、不阻塞业务（协作 TC-K02/故障注入）；日志存储不可用时 `GET /api/logs` 200 `items:[]`（contract 默认） | qa-auth | L3 `run_suite --tags logs` |
| R-114 | P1 | TC-H02 日志查询 API | AC-114.1–AC-114.3：产生 ≥5 条日志后 `limit=2` 返回 2 条且 `nextCursor` 非空；带该 cursor 下一页与第一页无交集；持续翻页至 `nextCursor=null` 覆盖全部（稳定数据上不重不漏）；`level=warn` 只含 warn/error（最低级别语义 `trace<debug<info<warn<error`）；`q=<关键词>` 对 `message` 与 `module` 大小写不敏感子串命中；`instanceId=<id>` 只返回该实例；`from/to` UTC RFC3339 闭区间有效；结果按时间倒序（同毫秒按写入顺序倒序）；`limit=0/501/abc`、`from=notatime`、`level=verbose`、`instanceId` 非 UUID、无效 cursor → 422（`details[].field` 对应参数）；未知查询参数忽略；未登录 401 | qa-auth | L3 `run_suite --tags logs` |
| R-115 | P1 | TC-K07 秘密扫描（日志/审计/指标脱敏） | AC-115.1–AC-115.3：执行成功登录、失败登录、获取实例令牌、用令牌连接客户端、经代理发送带 `Authorization: Bearer SECRET-AUTH-MARKER` 与 `Cookie: sid=SECRET-COOKIE-MARKER` 的请求、JSON 体含 `SECRET-BODY-MARKER`、query 带 `token=SECRET-QUERY-MARKER`；等待落盘后全量搜索日志/审计/指标 API 输出与 `dataDir` 下文本文件：`Liang12123`、当前会话 ID、`csrfToken`、完整 `tunnelToken`、四个 `SECRET-*-MARKER` 均不出现（实例 API 返回令牌、测试自身文件、`instances.json` 持久化令牌按 architecture §11.5 除外）；认证失败日志/审计中用户名为提交值但口令不出现；可使用不可逆掩码指纹；`logLevel=trace`（及客户端 `--log-level trace`）重复检查仍全部通过；HTTP 头值与请求/响应体原文不落日志/审计/指标 | TSE（协作 qa-auth 提供认证/配置场景、qa-proxy 提供代理流量场景） | L5 `secret_scan.py`（标记注入 + 多表面扫描）+ L3 `run_suite --tags security` |
| R-116 | P1 | TC-H03 日志级别配置与热生效 | AC-116.1–AC-116.3：PATCH `logLevel=warn` → ≤2s 后触发一次成功普通请求不新增 info 级访问日志；改回 `info` → ≤2s 后新请求重新产生 info 日志；PATCH `debug` → 2s 内产生 ≥1 条 debug 日志可在 `GET /api/logs?level=debug` 查到、不泄露 R-115 秘密；非法 `verbose` → 422 原级别仍有效；启动时级别取自持久化配置；客户端 `--log-level` 生效在 TC-D09 验证 | qa-auth | L3 `run_suite --tags logs` |
| R-117 | P1 | TC-H04 关键事件必记日志与访问日志 | AC-117.1–AC-117.3：依次：启动→登录成功→错误登录→触发封禁→热加载外部 `bans.json`→创建/启动实例→客户端认证失败与成功→1 次成功代理请求→1 次白名单拦截请求→stop/delete 实例→登出；`GET /api/logs?limit=500` 逐类找到对应条目（至少含登录/封禁、`bans.json`、实例 ID、clientId/客户端、实例启动/停止、方法名与路径、状态码；`module` 按契约集合）；访问日志路径不含查询串（或查询值掩码）、不含请求/响应体与认证头；响应字节与状态码与真实请求一致；正常 info/异常 warn/error 在默认 `info` 级别可见（无需 debug） | qa-auth | L3 `run_suite --tags logs` |

### 7.I 审计（R-118…R-123）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-118 | P0 | TC-I01 审计范围、字段、追加持久化 | AC-118.1–AC-118.3：执行登录成功、实例创建、配置更新后 `GET /api/audit` 每条事件含 `id`（数字整数，唯一递增，重启后 `max(id)+1`）、`ts`（UTC RFC3339 毫秒）、`actor`、`sourceIp`、`action`、`target`、`result`（`success/failure/denied`）、`detail`（JSON 对象）8 字段；存储 `<dataDir>/audit/audit.jsonl` 追加写+sync；登录成功 `actor="admin"`、`sourceIp` 实际、`detail` 为对象；重启后原审计仍可查、顺序稳定，新事件追加在后（id/ts 更大）；对 `/api/audit` 的 `PUT/PATCH/DELETE` 返回 405（或 404）不改记录；前端无编辑/删除审计控件（TC-J09）；认证失败 actor 为提交的用户名（截断 64、去控制字符，缺失 `anonymous`），系统事件 `actor="system"`/`sourceIp="system"` 或 null；审计只增不改；保留期 `auditRetentionDays`：启动时+每小时清理 `ts < now − days` 的事件并原子重写文件，只删过期事件不影响新事件（测试：预置旧事件行后重启验证） | qa-auth | L3 `run_suite --tags audit` |
| R-119 | P0 | TC-I02 认证类审计事件 | AC-119.1–AC-119.3：序列 成功登录→错误登录→第 5 次触发封禁→锁定期正确凭据被拒→到期后登录成功→登出：`GET /api/audit?action=auth.login.failure` 倒序含 2 条（普通 `triggeredBan=false`；触发 `triggeredBan=true,banStage="1m",failedCount=5`）；`auth.login.blocked` 1 条（`result="denied"`、`permanent=false`、`lockedUntil` 非空）；`auth.login.success` 2 条；`auth.logout` 1 条；失败事件 `detail.failedCount` 等于响应体；永久封禁后的 blocked `permanent=true,lockedUntil=null`；`banStage` 覆盖 `1m/10m/permanent`；`target="auth"`；全部认证审计不含口令/Cookie/会话 ID/CSRF token | qa-auth | L3 `run_suite --tags audit` + `-m ban` |
| R-120 | P0 | TC-I03 实例/配置类审计事件（含 R-97 映射） | AC-120.1–AC-120.4 与 AC-97.1–AC-97.3：依次成功执行 config PATCH、实例 create、update、start、stop、token rotate、delete → `GET /api/audit` 每类各一条 `success`（action：`config.update/instance.create/instance.update/instance.delete/instance.start/instance.stop/instance.token.rotate`），`actor="admin"`、`sourceIp` 实际、`target` 为 `config` 或 `instance:<id>`；`instance.update` detail `changedFields` 为实际变化字段名数组（如 `{"compressionLevel":22,"name":"x"}` 两者均出现；`tunnelToken` 只记 `"changed"`；PATCH 改令牌另记 `instance.token.rotate` detail `{rotated:true}`）；`config.update` detail 含 `changedFields` + 非敏感字段新值（`tlsKeyFile` 仅路径；敏感仅变更）；`instance.start/stop` 成功 detail 含 `name`，失败含 `errorCode`（如 `PORT_IN_USE`）与可读原因；端口被占用 start 失败 → `instance.start` `result="failure"`、`detail.errorCode="PORT_IN_USE"`；422 校验失败不强制审计；任何审计不含完整 `tunnelToken`、`PRIVATE KEY` 内容、口令；响应前写入（TC-I06） | qa-auth | L3 `run_suite --tags audit,config,instance` |
| R-121 | P1 | TC-I04 `bans.json` 热加载审计 | AC-121.1–AC-121.3：外部把合法文件由 0 条改为 1 条永久记录 → ≤2s `GET /api/audit?action=bans.reload` 出现 1 条 `actor="system"`、`sourceIp="system"`、`target="bans"`、`result="success"`、detail 记录数 ≥1；外部写非法 JSON → ≤2s 出现 `result="failure"` 的 `bans.reload`；服务端自身因登录失败/成功写文件不产生 `bans.reload`（含连续失败、清零、触发封禁全流程后审计无新增 bans.reload）；启动首次加载不要求产生；detail 不含其他敏感信息 | qa-auth | L3 `run_suite --tags audit,ban` |
| R-122 | P1 | TC-I05 审计查询 API | AC-122.1–AC-122.3：产生 ≥5 条审计后 `limit=2` 翻页：各页无重复、并集为全部、`nextCursor` 终止为 null、所有条目按时间/id 倒序；`action=auth.login.failure`、`result=denied`、`q=<实例 id>` 各只返回匹配条目；`from/to` 区间过滤正确；`q` 对 `action/target/actor/detail` 序列化文本大小写不敏感；非法 `limit`/`result`/`from`/未知 action → 422；未登录 401；默认 `limit=100` 最大 500；分页在稳定数据上不重不漏 | qa-auth | L3 `run_suite --tags audit` |
| R-123 | P1 | TC-I06 审计写入时机、失败语义与不可篡改 | AC-123.1–AC-123.3：每次成功 API 调用返回后立即（无等待）`GET /api/audit?limit=500` 必能找到对应事件（detail 与响应一致，覆盖认证/配置/实例/热加载）；连续 20 个混合操作后重启 → 审计事件数 ≥ 操作对应数、无缺失/乱序（id/ts 单调）、顺序稳定；审计查询 `DELETE/PUT/PATCH` → 405/404 记录不变；已写入事件不被服务端自身重写清除（保留期清理除外）；审计持久化失败（`audit/audit.jsonl` 追加+sync 失败；注入方式见 OPEN-10，如 ACL 拒绝写/目录变文件）→ 该操作返回 500 `INTERNAL_ERROR` 且不对外宣称成功：登录不签发会话/不返回 200；配置/实例变更按 architecture §6.5 不回滚已执行变更但绝不返回 2xx，日志记录审计失败；保留期清理只删过期事件、不影响新事件与查询一致性 | qa-auth（TSE 提供故障注入） | L3 `run_suite --tags audit,resilience` |

### 7.J Next.js 管理前端（R-124…R-136）

> 浏览器 E2E 统一使用 Playwright（桌面 1366×768 为基线视口，另抽查 1440×900），定位优先使用可见中文标签/按钮文字/表头/可访问名称（`getByRole`/`getByLabel`）；`data-testid` 以契约公布清单为准备用（OPEN-08）。每个 spec 使用独立 server/dataDir/端口；UI 登录封禁测试不与其它用例共享 127.0.0.1 状态。

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-124 | P0 | TC-J01 前端技术形态、静态导出与离线资源 | AC-124.1–AC-124.3：Next.js 应用，`next.config` 配置 `output: 'export'`；文档化构建命令产出静态目录，内含 HTML/JS/CSS/图片/字体，不存在 `server.js`/`standalone`/API routes/ISR/SSR 等 Node 服务端运行产物；断开外网（阻止所有非本机请求）由 Rust 托管访问：页面/样式/脚本/字体全部加载成功，浏览器 Network 无外部域请求；生产产物由 Rust 直接服务，不启动 `next start`/`next dev`/Node 进程时功能完整；不引用外网 CDN/在线字体/远程脚本 | qa-auth（协作 TSE 构建产物/静态扫描） | L0 产物检查 + L4 `static.spec` + L5 Network 记录 |
| R-125 | P0 | TC-J02 登录页与 UI 登录流程 | AC-125.1–AC-125.5：未登录访问 `/`、`/instances`、`/logs` 等显示登录页（或重定向 `/login`）；页面源码/静态 JS 不含管理员默认口令；含可见中文/可访问标签"用户名""密码"输入框（密码框 `type="password"`，不回显明文）、"登录"按钮；提交调用 `POST /api/auth/login`（相对路径）且提交中禁用重复提交；正确 `admin/Liang12123` → 跳转总览、刷新仍登录（顶部显示 `admin`）、`document.cookie` 读不到会话 Cookie；连续 4 次错误经 UI：每次显示错误提示与剩余次数（4→1）、不白屏；第 5 次提交显示封禁 1 分钟提示与剩余时间（mm:ss 或秒）或"已永久封禁"及"封禁期间即使密码正确也无法登录"说明、不崩溃不跳转、封禁期间正确口令仍显示封禁提示；密码不入 console/缓存/DOM 属性/localStorage；空用户名或空密码在 UI 层拦截、不发登录请求、`GET /api/bans` 计数不变 | qa-auth | L4 Playwright `login.spec`（独立 server；监听 `/api/auth/login` 请求计数） |
| R-126 | P1 | TC-J03 登录态、导航与退出 | AC-126.1–AC-126.3：登录后所有管理页面一致导航：至少"总览""实例""配置""指标""日志""审计""封禁"及当前用户 `admin` 与"退出登录"；当前页有可见高亮（`aria-current` 或可见样式状态）；点击"退出登录"调用 `POST /api/auth/logout`（带 CSRF 头）→ 清登录态回登录页；退出后浏览器前进/后退或直接访问 `/instances` 不显示已登录数据（重定向/登录页）；旧 Cookie 直接调 API 得 401；任意 API 返回 401（会话过期/被登出/其它失效，用 `sessionTtlSeconds=10` 等待过期或另一会话/文件使当前会话失效）→ 前端清空登录态跳登录页、不弹原始 JSON 错误页/不白屏；新登录后正常 | qa-auth | L4 Playwright `session.spec` |
| R-127 | P0 | TC-J04 总览页 | AC-127.1–AC-127.5：全新无实例：实例总数 0、运行中 0、在线客户端 0、友好空态、无 JS 异常/错误弹窗；创建并启动实例 A、连一个客户端后刷新：实例总数 1、运行中 1、在线客户端 1，列表显示名称、`proxyPort`/`tunnelPort`、状态"运行中"、连接数 1；运行时长与请求速率/累计请求数/错误摘要可见并与 API 一致；点击 A"停止"：状态已停止、运行中计数减 1、连接数 0，列表与 API 一致；再"启动"恢复；强杀客户端后 ≤5s（自动刷新）或点刷新：在线客户端总数/实例行连接数 0、实例仍运行中；端口被外部占用时在总览启动 → 可见中文错误（含端口占用含义/`PORT_IN_USE`）、实例仍已停止；刷新按钮与自动刷新周期 ≤5s | qa-auth | L4 Playwright `overview.spec`（+ API 对照） |
| R-128 | P0 | TC-J05 实例管理页 | AC-128.1–AC-128.6：`/instances` 表格列至少：名称、ID（可截断/复制）、代理端口、隧道端口、目标（scheme://host:port）、状态（已停止/运行中/启动中/停止中）、在线客户端数、操作（启动/停止/编辑/删除/查看令牌）；"新建实例"表单含 R-88 全部字段与合理默认值/提示、5 个必填标识；通过 UI 填全部字段新建成功提示、表格新行各列与填写一致、刷新仍在、API 同配置；点击"启动" ≤5s 内显示"运行中"（可短暂"启动中"）、在线客户端 0；点击"停止"显示"已停止"、状态与 API 一致；与已有实例冲突端口 → 显示"端口冲突/PORT_CONFLICT"类中文错误、列表未新增；非法字段 → 字段级错误可见、已填内容保留；运行中"删除"不可直接成功（禁用并提示先停止，或 409 提示），停止后删除出现二次确认、确认后行消失且刷新不再出现；编辑已停止实例隧道端口保存 → 表格新端口、启动后实际监听新端口、旧端口拒连；运行中实例在线客户端数在连接/断开后 ≤5s（自动刷新或操作后刷新）与 API 一致；操作成功有成功提示并刷新 | qa-auth | L4 Playwright `instances.spec`（+ 客户端进程/API 复核） |
| R-129 | P1 | TC-J06 令牌面板展示、复制与再生成 | AC-129.1–AC-129.3：登录后打开实例 A 令牌/接入面板：显示完整 `tunnelToken`（等宽字体）与 `GET /api/instances/A` 一致；"复制"按钮可用（剪贴板写入成功，或环境受限时出现降级提示）；可复制客户端命令示例含可达主机提示/占位符、`--server-port <tunnelPort>`、`--token <tunnelToken>` 及自签提示 `--insecure` 或 `--tls-ca`；点"重新生成令牌"有二次确认（说明旧客户端断开），确认后显示新令牌（≠旧值、43 字符）并提示旧令牌失效；旧令牌客户端 ≤10s 退出码 2；新令牌客户端连接成功 `connectedClients=1`；刷新仍显示新令牌；未登录静态页面/JS 不含任何实例令牌；审计 `instance.token.rotate` 不含新旧令牌明文；页面/HTML 不泄露到公开可复制区域以外的未认证内容 | qa-auth | L4 Playwright `instances.spec`（令牌用例；clipboard 权限按需授予）+ L3 客户端进程/审计核对 |
| R-130 | P0 | TC-F04 配置页交互（见 7.F） | AC-130.1–AC-130.5：同 TC-F04（配置页 15 可写 + 4 只读、徽标/待重启提示、保存/刷新/错误校验/只读不可编辑） | qa-auth | L4 Playwright `config.spec` |
| R-131 | P0 | TC-J07 指标页 | AC-131.1–AC-131.5：`/metrics` 至少含分区"概览/请求/趋势/延迟/SSE/隧道/IP TOP/路径 TOP/错误/运行时/存储"（标题/区块可见）；数值与 `GET /api/metrics/snapshot` 一致（刷新后同一周期内比较，允许 ±1 刷新周期）；`process`（运行时长/内存/CPU/线程）与 `storage`（已写/丢弃/写入耗时/路径）可见；显示人类可读单位（B/KB/MB/GB、/s、ms/s）；支持实例筛选下拉（"全部实例"+各实例，调用 `instanceId`）与刷新按钮（可自动 ≤5s）；产生 3 次不同路径请求并刷新 → 请求总数 ≥3、IP TOP 出现 `127.0.0.1`、路径 TOP 出现规范化路径、隧道区显示在线连接/帧计数/压缩级别/压缩率、SSE 区发起 SSE 后显示事件数与字节；两实例分别有流量时切到实例 A：请求总数只反映 A（少于全部）、切回为合计；`metricsEnabled=false` 并刷新/等待自动刷新 → 显示"指标已关闭"提示，恢复 `true` 后重新显示数据；历史趋势区产生数据等 ≥2 周期后显示非空趋势（列表/图表/数值任一），切换范围（1m/10m/1h/24h 或指标）仍显示对应数据；无数据时显示 0/空态；页面值来自 API，无写死演示数据 | qa-auth | L4 Playwright `metrics.spec`（+ API 对照） |
| R-132 | P0 | TC-J08 日志页 | AC-132.1–AC-132.4：`/logs` 表格/列表列至少：时间（本地时区可读）、级别、模块、实例（可选）、内容；默认时间倒序最新在上，打开可见最近启动日志、列齐全、级别标签清晰；提供级别筛选（全部/trace/debug/info/warn/error 最低级别）、关键字搜索框、实例筛选、刷新按钮（可自动 ≤5s）；触发一次登录失败后刷新出现含来源 IP 与失败/封禁语义的 warn 行且不含口令文本；`level=error` 筛选只含 error 或空态；关键字唯一词只显示匹配行、清空恢复、实例筛选只显示该实例日志；日志量超过一页时"加载更多"/翻页追加更早日志且不重复；空结果显示"暂无日志"类空态；加载中/错误状态可见；后端已脱敏；新日志刷新或自动刷新后可见 | qa-auth | L4 Playwright `logs.spec`（+ API 对照） |
| R-133 | P0 | TC-J09 审计页 | AC-133.1–AC-133.4：`/audit` 表格/列表列至少：时间、操作者、来源 IP、动作（中文标签或机器码+说明）、对象、结果（成功/失败/拒绝）、详情；默认时间倒序；提供动作筛选、结果筛选、关键字搜索、刷新按钮（可自动 ≤5s）；依次执行登录成功、错误登录、创建实例、启动实例、修改配置后打开/刷新：可见对应 5 类事件行，各列与 `GET /api/audit` 一致、倒序；结果筛选"拒绝/denied"只显示 `auth.login.blocked` 行；动作筛选 `instance.start` 只显示启动事件；关键字搜索实例 ID 只显示相关行；详情可展开/悬浮查看脱敏 detail，不出现口令/完整令牌/私钥/会话/CSRF；页面无编辑/删除审计控件；新事件发生后刷新可见；超过一页可加载更早事件且不重复 | qa-auth | L4 Playwright `audit.spec`（+ API 对照） |
| R-134 | P1 | TC-J10 封禁记录页 | AC-134.1–AC-134.3：`/bans` 展示当前内存生效记录（来自 `GET /api/bans`）：列至少 IP、累计失败次数、状态（计数中/1 分钟封禁中/10 分钟封禁中/永久封禁/已到期或"可尝试"等清晰中文，依据 `active`/`permanent`/`stage`）、封禁到期时间（本地时间）或剩余时间、更新时间；说明文案指出"外部修改 `bans.json` 会被自动热加载"；提供刷新按钮并支持自动刷新 ≤5s；无记录显示空态与说明；制造 1 次失败与触发 1 分钟封禁后刷新：出现两行（或对应 IP 行）状态分别为计数中/封禁中、失败次数与到期时间与 API 一致；永久封禁显示"永久封禁"且无倒计时；外部向 `bans.json` 添加合法记录 → ≤2s+5s 内（自动或手动刷新）出现该行且状态正确；删除后刷新行消失 | qa-auth | L4 Playwright `bans.spec`（+ API 对照 + 外部改文件） |
| R-135 | P1 | TC-J11 前端健壮性、可访问性与同源约束（+R-159） | AC-135.1–AC-135.4：浏览器 Network 中所有请求（页面导航除外）URL 均为当前 origin 的相对 `/api/...` 或 `_next/...`，无跨域/外网请求（记录每个请求并断言）；无硬编码主机/端口；登录后检查 `localStorage`/`sessionStorage`/`IndexedDB` 与 URL：无口令、无会话 ID、无 CSRF token（允许非敏感 UI 偏好）；无效/过期会话打开页面自动跳登录并提示、不显示受保护数据；停后端或让 API 返回 500 时页面显示可见中文错误提示（含重试/刷新）不白屏，恢复后可重试成功；全中文文案；核心表单控件有 `<label>`/可访问名称、Tab 聚焦、Enter/空格触发、键盘操作；桌面 1366×768 及以上布局不遮挡关键操作（关键按钮可点击可见）；无未捕获 console error（网络失败场景除外）；无未捕获异常导致崩溃；边界 R-159：仅要求中文桌面（≥1366×768），不要求 i18n/换肤/移动端布局 | qa-auth（协作 TSE 提供 Network/存储捕获模板） | L4 Playwright `robustness.spec` + `a11y.spec`（axe 可选，锁定依赖） |
| R-136 | P0 | TC-J12 前端构建、部署与运行文档 | AC-136.1–AC-136.3：前端目录含锁文件（`package-lock.json`/`pnpm-lock.yaml`）与 `build` 脚本（Next.js 静态导出）；README 或 docs 说明 Node/pnpm/npm 版本要求、安装依赖、构建命令、产物目录（默认与 Rust `staticDir=./web/out` 对齐或由 `--static-dir` 指定）、"构建后由 Rust 同源托管、无需 Node 运行时"部署方式；API 基址为相对路径、无构建期硬编码主机端口；按文档在干净环境（仅 Node/包管理器，无外网运行依赖）执行安装+构建成功、产物含 `index.html` 与 `_next/static`；默认参数或文档参数启动 Rust 服务端管理台完整可用（登录/各页面）、浏览器无 404；产物中检索无写死 `localhost:3000`/固定管理端口/外网 API 域名，前端代码不含默认管理员口令 | qa-auth（协作 TSE 干净环境构建复核） | L0/L7 文档与产物检查 + L3 启动检查 + L4 页面 |

### 7.K 非功能、安全、测试性与交付（R-137…R-144，含横切 TC-K07/K08/K09）

| 需求 | 级别 | 测试项 | 验证要点（对应 AC 全范围） | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-137 | P2 | TC-K01 性能与容量参考基线 | AC-137.1–AC-137.2（参考目标，不阻断发布）：loopback 参考机（Windows 验收机、release 构建、单实例单客户端、目标为本地回显服务）：① 50 并发持续 15s、每请求 1 KiB 往返：成功率 100%、无 5xx/连接错误；② 顺序 200 次 1 KiB GET 全部成功；③ 8 MiB 上传+回显与 8 MiB 下载各一次总耗时参考 <20s；④ SSE 首事件相对目标产出的附加延迟参考 <200ms；报告记录成功率、p50/p95/p99、吞吐 req/s、SSE 附加延迟、内存峰值；**成功率 100% 且无内存溢出/进程崩溃/数据损坏为必须**；数值目标仅参考标注，未达标记录瓶颈与是否影响功能验收，不单独判失败（除非错误率>0、数据损坏或崩溃） | TSE（qa-proxy 复核数据面语义） | L6 `perf/baseline.mjs`（记录构建指纹/硬件/背景负载） |
| R-138 | P1 | TC-K02 基础安全响应头与默认错误处理 | AC-138.1–AC-138.2：管理入口所有 HTTP 响应（静态页、API、错误）带 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`（或 CSP `frame-ancestors 'none'`）、`Referrer-Policy: no-referrer`；请求 `/`、`/api/health`、任一 API 错误响应（401/404/422）逐一核对；触发内部错误路径（如不可写存储导致 500，见 TC-I06/G14）→ 响应为 JSON 错误信封 `INTERNAL_ERROR`、通用说明、不含 `panicked at`/`.rs:` 行号/堆栈/密钥，且不返回 HTML 给 API 客户端；日志有详情供排障；api-contract §1.1：管理入口**不返回任何 CORS 头**（无 `Access-Control-Allow-Origin/Allow-Credentials` 等） | TSE | L3/L5 `run_suite --tags security` + 故障注入 |
| R-139 | P1 | TC-K03 畸形输入、帧边界与长度炸弹（+R-145 边界） | AC-139.1–AC-139.3：原始 TCP 向 `tunnelPort` 发送随机字节/非法握手/声明超大长度的帧/非法帧类型 → 连接被拒或关闭、服务端存活、`connectedClients` 不增加、实例仍 running、随后正常客户端可连；未认证连接发业务帧被忽略/断开（R-54.4）；向 `proxyPort`/管理入口发送畸形请求行、超大头部（hyper 默认约 64 KiB/100 headers 或实现配置；记录实际阈值）、错误 TLS ClientHello、慢速半包 → 4xx（如 431/400）/握手失败/连接关闭，进程与其他请求不受影响；正常 8 MiB 请求不受帧上限误伤（TC-E08 联动）；按 protocol.md §4/§11：10 字节帧头 `type+flags+streamId+length`（大端），预认证 `CLIENT_HELLO`/`SERVER_REJECT` ≤512、`SERVER_AUTH_OK` ≤1024，认证后 `REQUEST` ≤`64 KiB + maxRequestBodyBytes`（硬上限 `1 GiB + 64 KiB`）、`RESPONSE` 首帧 `64 KiB + headers`/后续 ≤65536、`SSE_CHUNK` 1..65536、`ABORT` ≤259、`TARGET_RESULT` 精确 40、`WINDOW_UPDATE` 精确 4；先读 10 字节头并按 type 校验上限再分配；预认证 10s 超时、单连接最多一次 `CLIENT_HELLO`；认证后未知 type/保留 flags/重复活跃 REQUEST/截断/非法 UTF-8 → 关闭该隧道并移出在线；畸形/超限帧立即错误关闭该隧道并移出在线集合、不 OOM/panic、日志记录错误分类；边界 R-145：旧 Java v2 `HPX2` 握手/旧帧（固定旧协议字节）连接新 `tunnelPort` 被拒绝/关闭且实例不受影响，文档明确新旧不兼容，不将 Java 互通列为通过条件 | TSE（qa-proxy 协作协议夹具与 `/hang` 场景） | L5 原始探针 `run_suite --tags security,boundary`（帧夹具按 protocol.md v3） |
| R-140 | P2 | TC-A01（锁文件与可复现构建） | AC-140.1–AC-140.2：仓库存在 `Cargo.lock` 与前端锁文件；按锁文件命令（`cargo build --release --locked`、`npm ci`/`pnpm install --frozen-lockfile`）在全新缓存环境构建成功（允许联网拉取已锁定依赖，OPEN-13）；两次构建版本号一致、产物可运行；构建不依赖本机预装的非声明工具；依赖版本在 `architecture.md`/README 说明；P2 结论记录 | TSE | L0 `build-fingerprint.ps1` |
| R-141 | P1 | TC-A10（Windows 文件/端口/信号验收） | AC-141.1–AC-141.2：Windows 上 `bans.json` 外部修改热加载 ≤2s；`dataDir` 路径含中文与空格时一切功能正常（服务端/客户端/登录/实例/日志/指标/审计/封禁）；stop 后立即 start 同端口成功（多次重复）；Ctrl+C 优雅退出码 0 且日志落盘；`dataDir/logs/`、`bans.json`、配置 JSON 均合法 UTF-8；无换行符/路径分隔符导致的功能异常；客户端在含中文/空格路径目录运行（二进制所在/日志重定向）正常 | TSE | L3 `run_suite --tags resilience`（中文/空格临时目录夹具） |
| R-142 | P1 | TC-K04 可测试性与测试缝 | AC-142.1–AC-142.3：Rust 单元测试至少覆盖（architecture §13.1 测试缝清单）：封禁状态机（`LoginGuard` + 注入 `ManualClock` 验证 1min/10min/永久/清零/锁定不计数不延长/并发/文件非法与删除）、白名单 IP/CIDR、`httpx-proto` golden 向量与帧边界、配置校验、指标聚合与路径规范化、路径/头过滤、`httpx-client` CLI/退避/退出码映射、TLS 自签 SAN/配对校验；集成/E2E 通过真实二进制 + 临时 `dataDir` + 动态空闲端口 + 自签证书/`--tls-ca`/`--insecure` 完成；`README`/`docs` 列出 `scripts\cargo.ps1 test --workspace --locked`、`scripts\cargo.ps1 build --release --locked`、前端构建（`npm ci; npm run build`）、启动 server/client 示例命令；按文档可运行全部 Rust 测试并通过（TSE 核对测试名/覆盖映射清单）；QA 按文档 3 条命令内启动服务端+客户端并用独立 dataDir 隔离多个用例、无需人工点击；单元测试证明注入时钟下状态机全部分支，E2E 不依赖修改系统时钟；生产策略值无测试后门开关（源码检索 + 配置/CLI/环境枚举确认）；不要求等待真实 10 分钟（用热加载改 `bannedUntil` 到过去或注入时钟单测） | TSE | L1 `cargo test --workspace --locked` + L0 文档/源码核对 + L3 三条命令走查 |
| R-143 | P1 | TC-K05 文档交付与一致性（+R-153 边界） | AC-143.1–AC-143.2：`new/docs/` 存在 `requirements.md`、`architecture.md`、`protocol.md`、`api-contract.md`、`config.md`、`test-plan.md`（WBS 另含 `wbs-wave2.md`，最终验收提交 `acceptance-report.md`）；根 `new/README.md` 含项目结构、构建命令（服务端/客户端/前端，经 `scripts\cargo.ps1` 与 `npm ci`）、首次启动与默认登录、TLS 证书配置（含正式证书部署建议）、数据目录/备份/恢复、客户端用法与退出码、常见故障排查、测试命令；文档字段名/端点/默认值与基线 §4/§6 一致（TSE/SE 抽查对照表）；按 README 从干净检出走通：构建→启动→登录→创建实例→启动客户端→首个代理请求；边界 R-153：文档明确单机单进程部署、无集群/HA/多节点同步/分布式限流或会话共享 | TSE | L7 文档对照检查单 + 干净副本走查 |
| R-144 | P0 | TC-K06 验收证据、追踪矩阵与 origin 只读 | AC-144.1–AC-144.3：最终验收提交覆盖 R-01…R-144 的需求—用例—结果追踪矩阵（TSE 维护：本计划 §7 + 执行结果）与可复现命令证据；每个 R 有映射用例与执行结果（通过/失败/未执行+说明），P0 全部通过；P2 未通过标"未达标/未验证"及理由不隐去；所有新增/修改文件位于 `new/`（`.agent-teams/` 除外）；`git -C origin status --porcelain` 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、origin 文件哈希清单一致；`new/` 之外无本项目改动；验收报告列出关键命令、版本、环境（Windows 版本、Rust/Node/Python 版本、硬件/背景负载）与日志证据位置 | TSE | L0 `origin_guard.py` + `report.json/md` 生成 + 人工核对 |

**横切测试项（无独立 R 行，被多处引用）**

| 测试项 | 级别 | 验证要点 | 主责 | 入口 |
|---|---|---|---|---|
| TC-K07 秘密扫描与秘密生命周期 | P1 | 同 R-14/R-115 行；覆盖全部表面（`GET /api/logs` 全部分页、`GET /api/audit` 全部分页、`/api/metrics/snapshot` 及各过滤、代理/管理错误响应、`dataDir` 下文本文件、`logs/`、审计存储、`staticDir`、浏览器存储/DOM/console、客户端日志含 trace/debug），分别在默认 `info`、`logLevel=trace`、`--log-level trace` 下执行；标记串每次运行唯一化（防缓存/历史残留）；白名单仅限：需认证的实例 API 响应、`instances.json` 中按设计持久化的 `tunnelToken`（architecture §11.5 已允许）、测试脚本自身；边界 R-160：代理不存储/不展示请求/响应体原文、无抓包/解密/体查看文件或页面（配合 HTTPS 目标下明文标记不出现在日志/审计/指标/存储中） | TSE | `secret_scan.py` + `run_suite --tags security` |
| TC-K08 非目标边界：无限速/重试/缓存/改写/外发 | P3 边界 | R-156：首版仅有实例并发上限（R-79）、请求体上限（R-74）、目标连接/响应头超时（R-82）、白名单（R-83）、登录封禁（R-20…R-33）；§4.1/§4.2 与前端无按 IP/路径限速、配额、熔断、自动重试、缓存、响应压缩/改写、WAF 配置项；行为验证：代理层突发请求不被限速拒绝（在并发上限内全部成功）、目标失败不触发熔断/重试（`/count` 每次只执行一次）、响应不被缓存或改写（重复请求到达目标、字节与目标一致）、不自动添加 `Accept-Encoding`/不压缩响应；文档未宣称这些能力 | qa-proxy | L3 `run_suite --tags boundary` + L0 字段/文档扫描 |
| TC-K09 验收主链路 S1–S10 冒烟/最终验收编排 | P0（聚合） | 按基线 §9 编排 S1–S10 十条端到端链路（每条为一条独立脚本/报告条目，跨组复用对应 TC 的断言）：S1 零配置启动与 HTTPS 管理入口；S2 递增封禁全流程（含真实 60s 到期与文件加速）；S3 `bans.json` 热加载异常；S4 实例生命周期+无界面客户端+数据面（含断连 3 轮恢复）；S5 配置全量可管；S6 指标/日志/审计+秘密检索；S7 管理台完整前端流程；S8 重启与持久化；S9 安全边界；S10 异常与健壮性。`smoke` 标签跑 S1–S4 主干子集（约 10 分钟内）用于门禁 G2；最终验收 G4 跑 S1–S10 全量并留证 | TSE（qa-auth/qa-proxy 执行各组子链路） | `scripts/run-profile.ps1 -Profile smoke`（或 `-Profile acceptance`）；结果并入 `report.json` |

### 7.L 后续与非目标：边界验证（R-145…R-160，首版不交付其能力）

> 基线说明：以下 16 条不作为首版通过条件，但必须验证"不越界/边界行为正确"并在最终验收逐条给出结论。

| 需求 | 阶段 | 测试项 | 边界验证要点 | 主责 | 自动化层 / 入口 |
|---|---|---|---|---|---|
| R-145 | 非目标 | TC-K03（边界） | 新服务端不接受 Java v2 客户端（`HPX2` 握手/旧 zstd 帧/JSON+Base64 旧版）：旧握手连接新 `tunnelPort` 被拒绝/关闭且不影响实例（并入 R-139 探针）；新客户端不连接 Java 服务端（文档/参数范围确认）；不读取/不迁移 origin 的 `keystore.jks`/`ip-whitelist.txt`/`compression-level.txt`/旧 `metrics.db`（零配置启动后 dataDir 无相关产物、行为不受 cwd 中这些文件影响）；文档明确"新旧不兼容"；不将 Java 互通列为任何首版测试通过条件 | TSE | L5 原始探针 + L7 文档检查 |
| R-146 | 非目标 | TC-E03（边界） | `CONNECT` 一律 405（R-68），绝不建立到任意目标的 TCP 隧道；目标/任意主机无新连接；不是开放代理；绝对 URI 任意主机只取 path+query 到配置目标（R-67） | qa-proxy | L3/L5（同 TC-E03） |
| R-147 | 非目标 | TC-E02（边界） | 每实例只有唯一固定 `targetScheme/targetHost/targetPort`，无路径前缀改写、无 Host 路由表、无多上游负载均衡；§4.2/前端配置无此类字段 | qa-proxy | L3 + L0 字段扫描（同 TC-E02） |
| R-148 | 非目标 | TC-L01 非目标边界：Upgrade/WebSocket 不透传 | 带 `Upgrade: websocket`/`Connection: Upgrade` 的请求不会进入双向隧道模式；`Upgrade`/`Connection` 相关头按 R-70 剥离，可被当作普通 HTTP/1.1 请求转发（目标通常返回普通响应或 400/426）；客户端不会观察到 WebSocket 会话建立（无代理转发的 101 Switching Protocols 双向透传）；服务端稳定不崩溃；其余普通 HTTP 功能正常 | qa-proxy | L3/L5 `run_suite --tags boundary`（原始请求 `/upgrade` 场景） |
| R-149 | 后续 | TC-B01（边界） | 首版固定唯一 `admin/Liang12123`，无注册/改密/多用户/RBAC/SSO/OIDC/MFA/验证码/找回口令；API/配置/前端不存在这些入口（探测常见端点 404/405、配置无字段、UI 无入口）；默认凭据按 R-13 验收 | qa-auth | L3 探测 + L4 UI 检查（同 TC-B01） |
| R-150 | 后续 | TC-A04（边界） | 三面共用服务端 PEM 或自动自签；无 ACME 客户端/无每实例独立证书字段；不另开明文 HTTP 自动跳转端口（向管理/代理端口发明文 HTTP 无 HTTP 响应）；不存在 ACME/重定向端点验收项 | TSE | L3/L5（同 TC-A04） |
| R-151 | 非目标 | TC-D01（边界） | 客户端仅为无界面 CLI 二进制；无 GUI/托盘/移动端/安装器/自动更新；不链接 GUI 库（产物导入/子系统检查与运行观察） | qa-proxy | L0/L3（同 TC-D01） |
| R-152 | 非目标 | TC-D05（边界） | 客户端不提供本地目标/路由/插件参数或配置文件语义；`--help` 与运行日志无 target/schema/目标地址类参数；改客户端本地无法改变目标 | qa-proxy | L3（同 TC-D05） |
| R-153 | 非目标 | TC-K05（边界） | 文档明确单机单进程；无集群/高可用/多节点配置同步/分布式限流/会话共享的配置、端点或宣称；所有验收在单进程完成 | TSE | L7（同 TC-K05） |
| R-154 | 后续 | TC-G11（边界） | 首版不生成 `metrics.log` 文本面板；不导入旧 `metrics.db`；不读取 `-Dhttpproxy.metrics.*` JVM 属性（以 §4.1 配置为准）；历史写入新 `<dataDir>/metrics/metrics.db` | TSE | L3 文件/行为检查（同 TC-G11） |
| R-155 | 非目标 | TC-G11（边界） | 以 Rust `process.uptimeSeconds/cpuPercent/rssBytes/threads` 替代 JVM 指标；不要求 `heapUsedMb`/`gcCount` 等旧字段（快照/历史不出现 JVM 专属必填字段，文档不承诺） | TSE | L3（同 TC-G11） |
| R-156 | 后续 | TC-K08（边界） | 首版仅有并发上限/请求体上限/目标超时/白名单/登录封禁；无限速、配额、熔断、自动重试、缓存、响应压缩/改写、WAF 的配置项或行为；不自动重试（R-62/R-81）、不缓存、不改写/不压缩响应体（R-71/R-72） | qa-proxy | L3 + L0（同 TC-K08） |
| R-157 | 后续 | TC-F01（边界） | 无日志/指标/审计远程外发（syslog/OTLP）、告警、通知（邮件/webhook/短信）配置项与行为；§4.1 无外发/告警字段；仅本地持久化 + 管理 API/前端展示（R-113/R-118 本地功能通过即可） | qa-auth | L3 + L0（同 TC-F01） |
| R-158 | 后续 | TC-D02（边界） | 代理入口认证 = IP 白名单（可选）+ TLS；隧道认证 = TLS 服务端证书校验 + 实例 `tunnelToken`；不要求/不支持客户端证书（mTLS）；不要求代理入口 mTLS；文档说明无 mTLS | qa-proxy | L3（同 TC-D02） |
| R-159 | 后续 | TC-J11（边界） | 首版中文桌面管理台（≥1366×768）验收即可；不要求 i18n/换肤/手机布局 | qa-auth | L4（同 TC-J11） |
| R-160 | 非目标 | TC-K07（边界） | 代理不终止目标 TLS 内容做中间人解密；不存储/不展示请求/响应体原文（日志仅元数据，R-115）；不提供抓包/解密工具或体查看页面；`dataDir` 无请求/响应体持久化文件；HTTPS 目标下的明文标记不出现在日志/审计/指标/存储 | TSE | L5 扫描 + L7 检查（同 TC-K07） |

---

## 8. 关键场景详细设计（可执行口径）

> 以下为高复杂度/高价值场景的步骤级设计，直接对应 §7 的 TC。简单直白的 AC 以 §7 验证要点为准。所有脚本与 helper 名称为规划名，TSE 在 `new/tests/` 落地；断言中的等待一律 `poll_until` 轮询而非固定 sleep（除明确的真实等待 60s 档）。

### 8.0 公共夹具与 helper 约定（Python 3.13 标准库 `unittest`）

> `tests/common/harness.py` 提供；用例继承 `unittest.TestCase` 并用 `@tag("auth","p0")`（`tests/common/runner.py`）声明标签。HTTPS 用 `ssl.SSLContext`（测试环境不校验证书，或载入 `dataDir/tls/self-signed.crt`/测试 CA 做指纹与信任核对）+ `http.client.HTTPSConnection`；原始 HTTP/1.1 用 `socket`+`ssl` 直接收发；**不读取系统/环境代理**；HTTP 重定向不自动跟随（`http.client` 本身不跟随）。

```python
# 每个 TC 的夹具（简化，stdlib）
class BanFlowTest(unittest.HarnessCase):
    @tag("auth", "ban", "p0", "ban_long")          # ban_long 默认排除，--run-ban-long 时执行
    def test_b08_fifth_failure_ban_1m(self):
        srv = self.start_server(data_dir=self.tmp/"data", admin_port=self.lease_port(),
                                admin_bind="127.0.0.1", static_dir=self.web_out)  # 真实二进制；日志/退出码可观测
        api = self.admin_api(srv)                  # 不校验证书或信任自签 PEM；Cookie/CSRF 由 helper 维护
        sess = api.login("admin", "Liang12123")    # 保存 Set-Cookie + csrfToken（仅内存）
        inst = api.post_json("/api/instances", {"name": "t", "proxyPort": self.lease_port(),
                            "tunnelPort": self.lease_port(), "targetHost": "127.0.0.1",
                            "targetPort": self.mock_target.port}).json()
        api.post_json(f"/api/instances/{inst['id']}/start")
        cli = self.start_client(server_port=inst["tunnelPort"], token=inst["tunnelToken"],
                                host="127.0.0.1", insecure=True)   # stdout/stderr 入 artifacts
```

- `raw_login(user, pwd, src="127.0.0.1", headers=None)`：用 `http.client.HTTPSConnection(host, port, context=unverified_ctx, source_address=(src, 0))` 直接发送 `POST /api/auth/login`；不自动重试/跟随；返回 `status/json/headers(set-cookie,retry-after)`。
- `poll_until(fn, timeout, interval=0.05)`：返回 `(ok, last_value)`，超时输出最后状态；时间断言的"可观察时刻"= 第一次返回真的轮询时刻。
- `write_bans_atomic(records, updated_at=None)`：在同目录写临时文件 + `os.replace` 覆盖 `<dataDir>/bans.json`（UTF-8；`{"version":1,"updatedAt":...,"records":[...]}`，pretty 2 空格/末尾换行可选；外部文件允许缺省 `updatedAt` 但建议带全）。
- `write_raw(path, bytes)`：用于非法 JSON/坏文件/删除场景，写入后记录 `t0` 与字节用于"未被改写"断言。
- `phase_audit(sess, since_id=None)`：按阶段切分审计断言（审计 `id` 为递增整数，可按 `since_id` 取新事件）。
- `quiesce(sess)`：见 §8.7。
- 浏览器端 `new_page()`：Playwright `browser.newContext({ ignoreHTTPSErrors: true, viewport: { width: 1366, height: 768 }, locale: 'zh-CN' })`，挂载 console/pageerror/request 收集器。
- 进程终止：`proc.kill()`/`taskkill /F /T /PID`；优雅信号见 §4.6（OPEN-02）。

### 8.1 封禁状态机 E2E（TC-B07…TC-B11、TC-B18；R-20…R-26、R-33）

**环境**：专用 server（独立 `dataDir`，`--admin-bind 127.0.0.1`，唯一 `adminPort`，`--static-dir` 可省略）；本套件内**只有该用例**访问 127.0.0.1 到此 server；浏览器/其他套件不得共用。HTTP 源地址显式 `127.0.0.1`。时间以响应 `ban.lockedUntil` 与本地 `time.monotonic()` 比对，不读系统时钟改时。每个阶段开始前状态基线：`GET /api/bans` 中 127.0.0.1 不存在（用上一阶段结束的成功登录清零，或外部写入空记录热加载后核对）。

**阶段 P1：1–4 次失败与提示（TC-B07）**

1. 连续 4 次 `raw_login("admin", "wrong-password")`：期望状态序列 `[401,401,401,401]`；每次 `error.code="INVALID_CREDENTIALS"`；`failedCount=[1,2,3,4]`；`remainingAttempts=[4,3,2,1]`；无 `Set-Cookie`。
2. 对照两次（可并入计数）：`("wrong-user","Liang12123")` 与 `("admin","wrong-password")` 的 401 响应体除计数字段外同构（同 code、同 message 语义），两者均使 `failedCount` +1。
3. 每次失败后**立即**读 `bans.json`：`version=1`、`updatedAt` RFC3339 `Z`（毫秒 3 位）、存在 `{ip:"127.0.0.1", failedCount:n, permanent:false, bannedUntil:null}`（1–4 及 6–9、11–14 的服务端写入 `bannedUntil=null`）；`GET /api/bans` 对应记录 `active=false, stage="counting"`；`records` 按 `ip` 升序、pretty JSON。
4. 第 4 次后立刻正确登录 `("admin","Liang12123")` → 200，`user.username="admin"`、`csrfToken`、`expiresAt`、`Set-Cookie` 属性齐全；随即 `GET /api/bans` 无该 IP 记录且 `bans.json` 已移除；再错 1 次 → 401 `failedCount=1, remainingAttempts=4`。
5. 审计（本阶段起点之后）：`auth.login.failure` 次数 = 错误登录次数（含触发前），每条 detail `failedCount` 与响应一致、`triggeredBan=false`；`auth.login.success` 含来源 IP；无口令/会话。

**阶段 P2：第 5 次→429、60s 封禁、锁定期与到期（TC-B08）**

1. 清零基线后连续 5 次错误（`raw_login`）：状态序列严格 `[401,401,401,401,429]`；第 5 次 `error.code="IP_BANNED"`，`ban={ip:"127.0.0.1", failedCount:5, permanent:false, lockedUntil:<RFC3339 Z>, retryAfterSeconds:<int 1..60>}`；记录第 5 次响应完成时刻 `t5`；`|parse(lockedUntil) - t5| ≤ 2s` 且约 60s；`Retry-After` 头存在、为整数，`|Retry-After - retryAfterSeconds| ≤ 1`；响应无 `Set-Cookie`、无 `user`、无 `csrfToken`。
2. 响应返回后立即读 `bans.json`：`failedCount=5, permanent=false, bannedUntil=lockedUntil`（同一时刻）；`GET /api/bans`：`active=true, stage="ban_1m"`，`lastLoadedAt` 已更新。
3. 锁定期内混合 10 次尝试：`admin/正确口令` ×4、`wrong-user/任意` ×2、`admin/错误口令` ×4 → 全部 429 `IP_BANNED`；每次响应 `ban.failedCount=5`、`ban.permanent=false`、`ban.lockedUntil` 与第 5 次**完全相同**；`Retry-After` 存在、整数、随真实时间单调不增；正确凭据不产生 `Set-Cookie`/`user`/`csrfToken`。
4. 上述每次 429 后核对 `GET /api/bans`：`failedCount=5`、`bannedUntil` 不变；`bans.json` 不变（同值）。审计本阶段：`auth.login.failure` 恰 5 条（第 5 条 `triggeredBan=true, banStage="1m", failedCount=5, lockedUntil` 非空）；锁定期 10 次全部为 `auth.login.blocked`（`result="denied"`, `detail.failedCount=5, permanent=false, lockedUntil` 非空），无额外 failure；第 5 次不重复记 blocked。
5. 锁定期内发一次非法 JSON（如 `{"username": 1}` 或 `{`）→ 400 `BAD_REQUEST`，不计数、不延长、不新增 blocked 审计。
6. 轮询等待至 `lockedUntil + 1s`（真实等待，`ban_long` 标记；期间可做其他只读核对）→ 正确凭据 → 200；`GET /api/bans` 该 IP 记录消失、`bans.json` 移除；审计 `auth.login.success` 出现。（AC-22.4 / AC-26 清零）

**阶段 P3：累计 6–9 与第 10 次→600s（TC-B09）**

1. 清零基线后 5 次错误 → 第 5 次 429（`lockedUntil=L1`, `failedCount=5`）。等待（或直接）确认已进入锁定期。
2. **加速到期**：`write_bans_atomic` 把记录改为 `{ip:"127.0.0.1", failedCount:5, permanent:false, bannedUntil:<now-2s>, updatedAt:<now>}`；100ms 轮询 `GET /api/bans`，`≤2s(+1s)` 内 `active=false`、`stage="ban_1m"`、`lastLoadedAt` 更新（按契约到期记录保留该过去的 `bannedUntil` 原值）；审计新增 `bans.reload`（success, actor=system, details `{recordCount:1, changed:true}`）；此时不触发 `auth.login.failure`。
3. 再错 4 次 → `[401,401,401,401]`，`failedCount=[6,7,8,9]`，`remainingAttempts=[4,3,2,1]`（未封禁）；每次失败后服务端写入的 `bans.json` 记录 `bannedUntil:null`（清除已过期旧时刻，config.md §5.2）、`permanent:false`。
4. 第 10 次错 → 429 `IP_BANNED`，`ban.failedCount=10, permanent=false, lockedUntil≈t10+600s`（±2s）、`retryAfterSeconds ≤ 600` 且 1..600、`Retry-After` 整数与其一致（±1）；`bans.json` 立即反映；`GET /api/bans active=true, stage="ban_10m"`。
5. 锁定期内正确凭据 → 429（不签发会话/无 Cookie），计数仍 10、`lockedUntil` 不变。
6. **再次加速到期**：外部把 `bannedUntil` 改为过去（`failedCount=10` 保持）→ ≤2s `active=false, stage="ban_10m"`（保留过去时刻原值；服务端不主动改写，直到下次失败/成功/外部编辑）。
7. 分支 A（清零）：正确凭据 → 200；记录清除；再错 → `failedCount=1, remainingAttempts=4`。分支 B（续累计，进入 P4 或单独从 10 档起步）：再错 → 401 `failedCount=11, remainingAttempts=4`。
8. AC-24.4：在 failedCount=6–9 的任一状态（重置后单独走到该档）成功登录 → 200 清零 → 再错 `failedCount=1`（覆盖 6–9 任意时刻清零；至少取 6 与 9 两点）。

**阶段 P4：11–14 与第 15 次→永久（TC-B10）**

1. 从 10 档到期状态（`failedCount=10`, `active=false`，由加速到期得到）继续：错 11、12、13、14 → 各 401，`failedCount=11..14`、`remainingAttempts=4,3,2,1`。
2. 第 15 次错 → 429 `IP_BANNED`，`ban={ip:"127.0.0.1", failedCount:15, permanent:true, lockedUntil:null, retryAfterSeconds:null}`；不要求 `Retry-After`；`bans.json` 立即为 `{failedCount:15, permanent:true, bannedUntil:null}`；`GET /api/bans active=true, stage="permanent"`。
3. 立即 5 次混合（正确/错误凭据）→ 全 429 `IP_BANNED`、`permanent=true`、`lockedUntil=null`、`retryAfterSeconds=null`、无会话 Cookie；`failedCount` 保持 15；审计每次 `auth.login.blocked` `permanent=true, lockedUntil=null`。
4. 重启服务端（优雅停止 + 用同 dataDir 启动；或强杀+启动）→ 正确凭据仍 429 `permanent=true, failedCount=15`；`bans.json` 仍为该记录；审计 blocked 历史仍在。
5. 运维恢复：`write_bans_atomic` 删除该 IP 记录（`records: []`）→ ≤2s `GET /api/bans` 无记录 → 正确凭据 200 → 再错 1 次 → 401 `failedCount=1, remainingAttempts=4`。另测“改为 `permanent:false, failedCount:2, bannedUntil:null`”：≤2s 后可登录，错一次变 3。
6. 校验 §6.5 规范化：外部写 `{failedCount:15, permanent:false, bannedUntil:null}` → 加载后视为 `permanent=true`（不判非法）；`{failedCount:15, permanent:true}` 正常。

**单元层映射（R-142.3，由开发实现、TSE 核对测试名与覆盖；architecture §6.4/§13.1）**：`LoginGuard` + 注入 `ManualClock` 断言：`now < bannedUntil` 锁定、`now == bannedUntil` 解锁；触发点 5→+60s、10→+600s、15→permanent；锁定期尝试（对/错凭据）不改变计数/到期且不写文件；成功清零（含 5/10 及 6–9/11–14 到期保留记录）；并发计数原子性；`parse_bans`：`version≠1`、`records` 非数组、`failedCount` 非整数/＜1/＞1,000,000、非法 IP、重复 IP、非法时间 → 整份拒绝；`failedCount≥15 & permanent=false` 规范化；`permanent=true` 强制 `bannedUntil=null`；未知字段忽略；`attempt()` 内先成功写盘再对外可见（写失败返回错误、不产生"已计数未落盘"的成功响应）。

**多 IP（TC-B07 AC-20.1/20.4、TC-B18 AC-33.2）**：用两个独立 server 不能代替“同 server 两 IP”。按 config.md §2.2，服务端以通配地址（默认 `0.0.0.0`/`::`，测试启动时不传 `--admin-bind 127.0.0.1`）同时绑定 IPv4 `0.0.0.0` 与 IPv6 `[::]`（`IPV6_V6ONLY=true`），故 **A=`127.0.0.1`、B=`::1`** 访问同一 server 为两个独立来源 IP。A 错 1 次 → A=1；B 错 1 次 → B=1、A 仍 1；A 成功清零不影响 B；A 被封禁时 B 仍可登录且 B 的既有会话 200；`bans.json` 中 B 的键为规范文本 `::1`。IPv4-mapped（`::ffff:127.0.0.1` 归一为 `127.0.0.1`）由 `httpx-types::net` 单测 + 代码评审覆盖（如能构造 mapped 连接则加 E2E 补充）；若环境 IPv6 被禁用（`--admin-bind` 降级告警仅 IPv4），该子项标 `CONDITIONAL(ENV)` 并用源地址 `127.0.0.2` 方案或报请 SE，不得直接删项或标 PASS。

### 8.2 `bans.json` 持久化、热加载与异常（TC-B12、TC-B13、TC-B14、TC-A09；R-27…R-30、R-09）

**通用断言手法**：每次外部写入用原子替换；写入完成时刻 `t0` 起算，100ms 轮询 `GET /api/bans` 与审计，要求 ≤2s（另加 ≤1s 余量）可观察；同时以文件字节校验未被服务端改写（非法场景）。

| 子场景 | 步骤 | 断言 |
|---|---|---|
| 自写规范（R-27.1–27.2） | 依次制造 1、5、10、15 次档位 | 每次响应返回后立刻读文件：结构、`version/updatedAt/ip/failedCount/permanent/bannedUntil/updatedAt` 与 §6.5/config.md §5.1 一致（`version` 必须为 1；`failedCount` 1..1,000,000 整数；`permanent` bool；`records` 按 ip 字符串升序；pretty 2 空格+末尾换行；记录级 `updatedAt`）；`bannedUntil≈触发时刻+60s/+600s`；永久 `bannedUntil:null`；标准 `json.loads` 可解析 |
| 计数重启保持（R-27.3） | 失败 2 次 → 优雅重启 → `GET /api/bans` 仍 2 → 再错 3 次 | 第 3 次后返回 429，`failedCount=5`、`lockedUntil≈now+60s`（累计不丢） |
| 封禁重启保持（R-27.4、R-11.2） | 触发 1 分钟封禁 → 立即重启 → `bannedUntil-1s` 正确凭据 429 → `bannedUntil+1s` 正确凭据 | 429 期间 `lockedUntil` 与文件一致；到点后 200（无需操作） |
| 启动加载（R-27.6） | 停止服务 → 手写合法记录 `{ip:"127.0.0.1", failedCount:15, permanent:true, bannedUntil:null, updatedAt:now}` → 启动 | 正确凭据立即 429 `permanent=true, failedCount=15`；`GET /api/bans` 显示；审计不要求启动 reload |
| 外部永久新增（R-28.1） | 运行中外部加 `{ip:"127.0.0.1", failedCount:15, permanent:true, bannedUntil:null, updatedAt:<now>}` 记录 | ≤2s `/api/bans` 出现 `active=true, stage="permanent"`；正确凭据 429 `permanent=true`；`bans.reload` success（actor=system, sourceIp=system, target=bans, detail `{recordCount, changed:true}`）；日志 info |
| 外部减少/过去到期（R-28.2） | 已有封禁记录 → 外部删除或把 `bannedUntil` 改为过去且 `permanent:false` | ≤2s 正确凭据 200（若计数仍高，后续失败按累计规则）；`/api/bans` 记录 `active=false` 或消失；`lastLoadedAt` 更新 |
| 外部计数 4（R-28.3） | 写 `failedCount:4, bannedUntil:null` → 等热加载 → 错 1 次 | ≤2s 后第一次错误即 429（触发 60s，`failedCount=5`） |
| 外部计数 7（R-28.4） | 写 `failedCount:7, bannedUntil:null, permanent:false` → 热加载 → 连续错误 | 8 → 401，9 → 401，10 → 429 `failedCount=10, lockedUntil≈+600s` |
| 自我写入不误判（R-28.5） | 连续：错 4 → 成功清零 → 错 5（触发）→ 解锁后成功清零（可借加速）；期间读 `/api/bans` 与文件 | API 与文件始终一致、无计数翻倍/回退；审计无重复/多余 `bans.reload`；进程日志无 reload 循环 |
| 非法 JSON（R-29.1–29.2） | 有封禁记录时外部写 `{not json`（记录文件坏内容 `bad_bytes`）→ 等 >2s → 检查（可再等 1s 确认不重复告警） | 进程存活；`/api/bans` 仍为修改前状态；被封 IP 正确凭据仍 429；日志 warn + 审计 `bans.reload` `result="failure"`、detail `{reason}`（相同坏内容仅告警/审计一次，watcher 250ms 轮询）；文件字节仍等于 `bad_bytes`（未被改写）；随后写回合法空/原内容 → ≤2s 生效，审计 success reload |
| 运行中删除（R-29.3） | 有记录时 `os.remove(bans.json)` | ≤2s 原封禁 IP 正确凭据 200、`/api/bans records:[]`、文件被重建为合法空 JSON（`records:[]`、`version:1`）、审计 `bans.reload` success（actor=system, detail `{deleted:true, recordCount:0}`）与 info 日志；再错 1 次 → 401 `failedCount=1`（不是 429） |
| 启动时非法（R-29.4） | 停止服务；写 `{"version":1,"updatedAt":"...","records":"oops"}`（`bad_bytes`）→ 启动 | 进程正常启动、health 200、登录 200、`/api/bans records:[]`、文件保持 `bad_bytes` 未覆盖；告警日志；修复为合法 1 条记录 → ≤2s 生效免重启 |
| 混合非法条目（R-29.5） | 先制造有效记录（如 1 次失败或外部封禁）→ 外部写含 `failedCount:0` 或 `ip:"999.1.1.1"` 或重复 ip 或非法时间的 records（其余条目合法）→ 等待 → 检查 | 整份判非法：保留旧状态（旧封禁仍 429/旧计数不变），不部分应用；失败 reload 审计 `{reason}`；进程存活。逐类测试（0、负、小数、字符串、>1,000,000、非法 IP、重复 IP、`version≠1`、`records` 非数组/缺、非法 `updatedAt`/`bannedUntil`、缺 `permanent`/非 bool） |
| 未知字段与规范化（§6.5/config.md §5.1–5.2） | 合法记录加未知顶层/记录字段；`{failedCount:15,permanent:false}`；`{failedCount:7,permanent:false,bannedUntil:null}` | 未知字段忽略不判非法且能加载；`failedCount≥15 & permanent=false` 加载后规范化 `permanent=true, bannedUntil=null`；5–9 且 `bannedUntil=null` 视为已到期累计（`active=false, stage=ban_1m`），下次失败按累计规则（→8、9、10→封禁） |
| 原子读（R-09.2） | 背景 8 个读线程紧循环读取 `bans.json` 并 `json.loads`；主线程连续 20 次失败/清零/封禁/外部原子替换交替 | 读者 0 次解析错误、0 次 FileNotFound（原子替换窗口不存在空档）；读到内容总是完整旧版或新版；服务端不崩溃 |
| 损坏可见性 | 上述所有非法场景同时检查：API 不泄露文件内容/堆栈，错误仍为 JSON 信封 | — |

> 注（已由 t2 契约固定）：运行中删除并重建的审计为 `bans.reload` success、detail `{deleted:true, recordCount:0}`；非法内容为 `bans.reload` failure、detail `{reason}`；合法外部修改为 success、detail `{recordCount, changed:true}`；启动首次加载不产生 `bans.reload`；自身写入不产生 `bans.reload`（api-contract §4.10、config.md §5.4、architecture §6.4）。

### 8.3 会话、Cookie、CSRF 与认证优先矩阵（TC-B02…TC-B06、TC-B18；R-15…R-19、R-33）

**端点集合**（保护类）：`GET /api/instances`、`GET /api/instances/{id}`、`GET /api/config`、`GET /api/metrics/snapshot`、`GET /api/metrics/history?metric=http.requests`、`GET /api/logs`、`GET /api/audit`、`GET /api/bans`；写类：`POST /api/instances`、`PATCH /api/instances/{id}`、`DELETE /api/instances/{id}`、`POST /api/instances/{id}/start`、`.../stop`、`.../token/rotate`、`PATCH /api/config`、`POST /api/auth/logout`。

| 行 \ 列 | 无 Cookie + 无 CSRF | 无/坏 Cookie + 有 CSRF | 有效会话 | 有效会话 + 缺 CSRF（仅写类） | 有效会话 + 错/他人 CSRF（仅写类） | 有效会话 + 正确 CSRF（仅写类） |
|---|---|---|---|---|---|---|
| 读类 GET | 401 `UNAUTHENTICATED` JSON，无业务字段 | 401（认证优先） | 200 正常 | 不适用（GET 不要求） | 不适用 | — |
| 写类 POST/PATCH/DELETE | 401 | 401（不是 403） | — | 403 `CSRF_INVALID`，资源/配置/审计无成功副作用 | 403，同上 | 正常 2xx/4xx（按业务校验） |
| 已登出后的旧 Cookie | — | — | 401 | — | — | — |
| 过期（TTL=10s 后）旧 Cookie | — | — | 401 | — | — | — |
| 伪造/篡改 Cookie 值 | 401 | 401 | — | — | — | — |

**补充断言**：

- 403/401 响应均为 `Content-Type: application/json; charset=utf-8` 错误信封；无 HTML 回退；`error.details` 若出现按错误模型。写类 CSRF 失败后通过 `GET` 与审计确认无成功事件、无状态变更。
- 会话（api-contract §1.2/§4.1/§4.2）：SID 为 64 hex、CSRF 为 64 hex；两次登录 SID 不同、CSRF 不同且可同时使用；Cookie 属性逐项解析（`httponly`、`secure`、`samesite=strict`、`path=/`、`max-age=sessionTtlSeconds`）；`GET /api/auth/session` 的 `csrfToken` 与登录响应一致；登出 `204` 无体且 `Set-Cookie: httpx_admin_session=; Path=/; HttpOnly; Secure; SameSite=Strict; Max-Age=0`，旧 Cookie 401，另一会话不受影响，审计 `auth.logout`。
- 会话 ID / CSRF 不出现于响应体（除约定的 `csrfToken` 字段）、URL、日志、审计、指标（并入 TC-K07 扫描）。
- 跨站表单（AC-19.4）：Playwright 在测试用“另一 origin”页面（如 `http://127.0.0.1:<alt>/` 或 `data:`/第二个静态端口）构造 `<form method="POST" action="https://127.0.0.1:<adminPort>/api/instances">` 提交（浏览器对 Secure/Strict Cookie 不下发），断言无新实例、无成功审计；同时验证管理入口**不返回任何 CORS 头**（api-contract §1.1）。表单不能发 `X-CSRF-Token` 自定义头，跨站写双保险。
- 封禁使会话失效（R-33.2）：从 IP A 登录拿到会话 A；从 IP B 登录拿到会话 B；A 在该服务第 5 次错误后，用会话 A 访问 `/api/instances` → 401；会话 B → 200；A 重新登录（锁内）→ 429 不签发。
- 并发（R-33.1）：线程屏障同时发 4 次错误（未封禁）→ 4×401、最终 count=4；清零（成功登录或外部清空热加载）后屏障同时发 8 次错误 → 恰 4×401 + 4×429，最终 count=5，`bannedUntil` 只按一次触发设置（`|lockedUntil - 触发时刻| ≤ 2s` 且不随第 6–8 个请求延伸）；审计 `auth.login.failure` 5 条、`auth.login.blocked` 3 条；再分组重复 3 次以排除调度偶然。

### 8.4 实例生命周期、端口与并发串行化（TC-C01…TC-C17；R-34…R-51）

| 场景 | 步骤要点 | 关键断言 |
|---|---|---|
| 创建与初始态（C01/C02） | 仅 5 必填 POST → 201；GET 详情/列表；探测两端口 | 默认值全对；`stopped/desiredState=stopped/connectedClients=0`；两端口 connect 被拒；列表按创建顺序 |
| 端口规则（C04/C11） | 占用、相等、与 `adminPort` 冲突、CLI 覆盖、停止/删除后复用 | 409 `PORT_CONFLICT`/422 `VALIDATION_FAILED`/`--admin-port` 覆盖参与冲突；先外部 bind 后 start → 409 `PORT_IN_USE` 且另一端口不残留监听（另一端口 connect 被拒）；释放后 start 200 |
| 启动就绪（C06） | 无客户端 start，立即探测两端口与代理请求 | start 返回即 running、两端口 TLS 可握手（或 tunnelPort TCP 可连）、`since` 更新、代理 503 `NO_CLIENT_CONNECTED` ≤2s；重复 start 200 且 `since`/在线数/隧道不变 |
| 启动失败原子（C07） | 端口占用器分别占 tunnelPort、proxyPort、两者；start；查状态/审计/另一端口 | 409 `PORT_IN_USE`（details 指端口）；state stopped、desiredState stopped、`lastError` 非空；未占端口可被外部立即 bind；失败审计 `instance.start` failure `PORT_IN_USE`；其他实例/管理面正常；释放后再 start 200 |
| 停止宽限（C08） | 客户端在线经 `/hang` 发起在途请求（目标确认已收到）→ 调 stop → 计时 | stop 返回 ≤4s（3s 宽限+1s）；下游该请求以错误/中断结束；返回后两端口 TCP 连接被拒（`ConnectionRefusedError`，不是 503）；`connectedClients=0,state=stopped,desiredState=stopped,lastError=null,since` 更新；立即 start 同端口成功；客户端不崩溃并在重 start 后恢复（R-60）；审计 `instance.stop`；stopped 再 stop 200 且 `since` 不变 |
| 运行中 PATCH（C09） | running：`{name:"n2",ipWhitelist:["127.0.0.1"]}`；`{name:"n3",targetPort:new}`；含相同结构值+热字段；非法/只读/未知混合；stopped 改 target | 前者 200 且白名单 ≤2s 生效；结构变化 409 `INSTANCE_RUNNING` 且 name 未变、转发仍到旧目标；相同结构值允许；原子无部分生效（422 或 409 时原值全保留）；stop 后改目标 200，start 后新请求到新目标（Mock Target `/echo` 区分目标端口） |
| 删除（C10） | running DELETE；stop 后 DELETE；重启；复用端口；查历史指标/审计 | running 409 `INSTANCE_RUNNING` 且仍服务；stop 后 204、GET 404、列表不含、重启不复活、端口可给新实例；该实例 ID 的历史审计（可 `q=<id>`）与历史指标（若有）仍可查；新增 `instance.delete` 审计 |
| 状态可观察（C14） | 客户端 A/B 先后经中继连接 → 轮询 `GET /api/instances/{id}`；kill A；stop；启动失败场景 | `connectedClients` 1→2（≤2s）、kill 后 ≤2s→1、stop 后 0；`lastError` 成功 start/stop 清空、失败非空；`since` 变化语义；UI 对照由 TC-J04/J05 |
| 多实例隔离（C12） | 3 实例 A/B/C 各自目标与客户端；停 A/删 A/使 A 启动失败/杀 A 客户端 | B、C 连续请求全 200 且目标标识各自正确；A 计数变化不影响 B/C；管理 API 正常；A 令牌连 B 拒（C17） |
| 重启恢复（C13） | 场景 1：A running+客户端存活、B stopped → 优雅重启；场景 2：重启前外部占用 A.tunnelPort；场景 3：stop A 后重启 | 管理入口 ≤10s 可登录、列表 2s 内返回；A 自动 running 两端口可连 ≤10s、B stopped；客户端 ≤35s 自动重连且 A 恢复后请求 200；场景 2：A stopped+lastError、desiredState 仍 `running`，B 及其他可用，释放后手动 start 200；场景 3：A 保持 stopped；`desiredState`/配置一致 |
| 管理面优先（C15） | 预置多个 desired running（含 1 个占用端口）→ 启动；计时 health/login/list | ≤10s 可登录；列表 2s 内返回且失败实例 stopped+lastError、其余 running/恢复中；全程管理入口可连 |
| 并发串行化（C16） | ① 10 线程同时 start 同 id；② 20 轮并发 start/stop（交替、各 4–6 线程）；③ running 时 DELETE+stop 并发；各重复 3 次 | ① 全 200 或 409，最终 running 且两端口可用、无后续端口冲突；② 所有响应 ∈ {200,409,404} 等已定义码，无 500；结束后 `GET.state` 与真实监听一致（running⇔两端口 TLS 可握手，stopped⇔两端口拒连）；随后确定性 stop/start 成功；③ 终态只有两种：DELETE 409+实例仍在+仍 running，或 stop 后 DELETE 204+已删；无半删除/端口泄漏 |

> 端口监听判定 helper：`tcp_refused(port)`（`socket.connect_ex` 返回拒绝/超时以外失败）与 `tls_handshake_ok(port)`（信任测试证书或关闭校验）；对 "running ⇔ 两端口可连" 用轮询至稳定（给实现 ≤2s 收敛），最终一致性断言。

### 8.5 隧道、客户端、多客户端与断连重连（TC-D03、TC-D06…TC-D12、TC-D14；R-54、R-57、R-59…R-64、R-81、R-95）

**夹具**：每客户端经独立 `tcp_relay.py` 连接 `tunnelPort`（relay 控制端口记录 `c2s_bytes`、`s2c_bytes`、突发行数）；`client` 进程 stdout/stderr 入证据。Mock Target `/hang`、`/sse/infinite`、`/count`、`/echo` 支撑断言。

| 场景 | 操作 | 断言 |
|---|---|---|
| 多路复用（D06/AC-57.1–57.3） | 单客户端单隧道并发 30 个 `GET /slow?ms=(30-i)*20&id=i`；再并发 10 普通 + 2 `/sse?events=5` | 30 个响应各自 id=i、200，允许完成顺序不同；10 普通全成功，两 SSE 各自 5 个专属事件完整有序；控制端口 `/stats` 各路由命中数 = 请求数（无重发、无漏发） |
| 压缩（D07/AC-58.1–58.4，**连接级**） | ① level 12：1 MiB 可压缩文本 POST→回显，响应 1 MiB 可压缩体；读快照 `tunnel`；② PATCH level=22（再 1）后**新建客户端/重连**（旧客户端保持旧级别），并用原始 `CLIENT_HELLO` 探针解析新连接 `SERVER_AUTH_OK.compressionLevel`；读快照 level/window；③ 长 SSE 进行中 PATCH 12→3：旧连接（12）继续、新连接（3）正常；④ `/sse?events=2&gapMs=2000` 记录目标 emit 时刻与下游接收时刻 | ① 入/出 SHA-256 一致；`tunnel.bytesOut < payloadOut`、`bytesIn < payloadIn`；实例指标 `compressionLevel=12, window="512KB"`；② 内容一致；新连接 `SERVER_AUTH_OK.compressionLevel` 与 PATCH 值一致（22→`window="4MB"`），快照 `tunnel.compressionLevel` 为实例当前配置值，压缩率合理；既有连接不断开、仍按建连级别工作（不要求旧连接中途换级，见 architecture K-07）；③ SSE 事件字节/顺序与目标输出完全一致、不断流，新连接独立工作；④ 事件 1 下游到达时间 − 目标写出时间 ≤1s |
| 心跳空闲（D08/AC-59.1、59.3） | 创建实例（或连接前 PATCH）`heartbeatIntervalSeconds=1`（连接级）；单客户端连接后空闲 5s；读快照与日志 | `tunnel.heartbeatsOut/In` 各增长（约每秒 1 次，HEARTBEAT payload 0）；`connectedClients` 保持 1；不因空闲掉线；目标 `/stats` 无请求增加 |
| 半开检测（D08/AC-59.2） | 客户端经 relay 认证成功后 relay `PAUSE`（双向静默；不 FIN/RST）；开始计时至 `t0`；轮询 `connectedClients`；发代理请求；随后恢复 relay 或换新客户端 | ≤2×1+2=4s 内 `connectedClients` 从 1→0、实例仍 running；期间/之后代理请求 ≤2s 返回 503 `NO_CLIENT_CONNECTED`；日志/指标出现心跳/连接错误类（`errorsByCategory.tunnel.*` 或日志）；新客户端可正常连接认证。重复 3 次 |
| 自动重连（D09/AC-60.1–60.4） | ① 先启动客户端（实例未 start）→ 等 ≥5s → start 实例；② 服务端重启（desired running）；③ stop→等 2s→start；④ 客户端 Ctrl+C/SIGTERM | ① 日志连接失败并按退避重试（时间戳差近似 1,2,4,8…，允许抖动），start 后在退避窗口内认证成功 `connectedClients=1`；② 服务端重启后 ≤35s 内重连且代理请求成功；③ 期间客户端不退出，start 后自动恢复；④ 退出码 0、≤2s、日志记录正常退出，服务端 `connectedClients` ≤2s 降 1（FIN） |
| 多客户端分发（D10/AC-62.1–62.3） | 两客户端 A/B 各经 relay 在线；顺序 20 个 `/count` POST；读两 relay 统计；断开 B；再来 5 个请求；恢复后 20 并发 `/count` | 20 个全部 200；目标 `/stats /count` 命中 20（总 seq 20）；A、B relay 的 `s2c_bytes` 均增加（各处理 ≥1），增量份额之和对应 20；B 断开后新请求只经 A 成功、`connectedClients` 2→1、总命中 +5；并发 20 得到 20 个互异 seq，总命中 = 40（无重派/无广播） |
| 断连不退实例（D11/AC-63.1–63.4） | 单客户端成功一次 → `taskkill /F` 客户端（或 relay `RST_TO_SERVER`）→ 计时；随后 10s 离线；发代理请求；探测 tunnelPort | ≤2s `connectedClients` 0、状态 running、两端口仍监听；代理请求 ≤2s 得 503 `NO_CLIENT_CONNECTED`（非拒连/不挂起）；离线 >10s 仍 running、`lastError=null`、`tunnelPort` 可新 TLS 握手、管理 API 正常；日志含断开事件与原因；`since` 不变 |
| 新客户端恢复 3 轮（D12/AC-64.1–64.3） | 循环 3 轮：杀当前客户端 → 确认 503 → 启新客户端（同端口同令牌）→ 确认 count=1 → 代理请求 | 每轮恢复后 200、目标命中 +1；实例 `since` 不变；无端口/状态异常；存活客户端数与 `connectedClients` 一致；自动重连模式旧客户端被服务端移除后自行重新认证并恢复（不重启进程） |
| 派发后断连（E16/AC-81.1–81.3） | 两客户端 A/B 在线；A 经 relay 发 `/hang`（目标确认已收到）→ 杀 A；观察下游；B 侧 relay 统计；再测 SSE：`/sse/infinite` 已发头与事件 1 后杀处理它的客户端 | 下游 ≤5s 收到 502 `BAD_GATEWAY`；`/hang` 命中=1、B 的 relay 无该请求（不重派）；`requests.inFlight` 回落；SSE 下游 ≤5s 异常终止（读错误/截断而非正常终止）、`sse.streams.aborted`+1；B 的在途/新请求全部成功；无重复执行（`/count` seq 不重复） |
| 令牌轮换（D14/R-95） | running 实例 + 旧令牌客户端在线（可经 relay 观测）；`POST .../token/rotate`；旧令牌起新客户端；新令牌起客户端；再 PATCH 自定义合法/非法令牌 | rotate 200 新 43 字符 base64url；≤2s `connectedClients=0`、旧客户端 ≤10s 退出码 2（或 relay 观察到被关闭后进程退出 2）；旧令牌新客户端退出码 2；新令牌成功并 200；PATCH 非法 422 原在线客户端不受影响；PATCH 合法自定义令牌 200 旧隧道断开、新令牌生效；B 实例不受影响；审计 `instance.token.rotate` 无令牌明文；日志/指标/静态 JS 无令牌（TC-K07） |
| 客户端运行约束（D13/AC-65.1–65.3） | `--insecure` 首屏日志；默认模式；`Get-NetTCPConnection -OwningProcess <pid>`；目标 `/slow?ms=3000` 与 `/ok` 并发 | `--insecure` 首屏警告存在、默认无；日志（trace/debug）无完整令牌与 Authorization/Cookie 值；客户端 PID 无 LISTEN 状态端口；慢请求在途时快请求 ≤1s 完成、心跳计数继续增长 |

> 强制终止实现：优先 `taskkill /F /T /PID <pid>`（或 Python `proc.kill()`）；优雅终止客户端/服务端用 `ctypes.windll.kernel32.GenerateConsoleCtrlEvent(CTRL_C_EVENT/CTRL_BREAK_EVENT, pid)`（子进程以 `CREATE_NEW_PROCESS_GROUP` 启动且共用一个控制台，见 OPEN-02 G1 验证）；验证退出码用 `proc.returncode`（0 正常；客户端 2/3/4 不可重试；`winerror` 由 helper 解析）。

### 8.6 代理数据面：编码保真、SSE、限流、慢消费者与错误映射（TC-E02…TC-E20）

**原始请求通道**：`tests/common/http_raw.py` 的 `raw_https(port, payload_bytes, timeout)` 用标准库 `ssl`+`socket` 建 TLS（测试 CA 信任或关闭校验）发送逐字节构造的 HTTP/1.1 请求并读原始响应字节；用于 absolute-form、重复头、chunked 请求体、CONNECT/TRACE/BREW、畸形请求与响应头重复保留，以及**含 `..` 点段/`%2F` 的路径**（标准库 `http.client` 不会规范化 request-target；为防任何客户端规范化，路径保真用例统一走 `raw_https`）。常规请求用 `http.client.HTTPSConnection` 封装（不跟随重定向、不自动重试、不读取代理环境）。

| 场景 | 步骤/输入 | 断言（对应 AC） |
|---|---|---|
| 路径保真（E02） | 原始 TLS 发送 `GET /echo%2F1//a/../b?x=%20&x=2&y= HTTP/1.1` + Host 代理；目标 `/echo` 回显 rawTarget；另测 `%2f` 小写、`/a/b/`、`/a?`（空 query）、`/a?x=1&x=2&y=` | 目标 `rawTarget` 与入站 raw target 逐字符相等（AC-67.1）；方法/路径保留（AC-69.1） |
| 防开放代理（E02） | ① `GET https://evil.example:444/abs/path?q=1 HTTP/1.1` + `Host: evil.example`；② `Host: evil.example` + `X-Forwarded-Host: evil.example` + 无 absolute-form；③ 正常请求带 `X-Forwarded-For: 1.2.3.4` | ① 目标收到 `rawTarget="/abs/path?q=1"`、Host=配置目标 authority；未连接 evil（目标 `/stats` 命中；evil 不可达不影响结果）；② 仍到配置目标、目标 host=配置目标 authority、目标头列表无代理新增的 `X-Forwarded-*`；③ 原样透传调用方 XFF，不新增（AC-67.2–67.4、AC-70.3） |
| 方法矩阵（E03） | 分别 GET/HEAD/POST/PUT/PATCH/DELETE/OPTIONS `/echo`；CONNECT `evil.example:443 HTTP/1.1`；TRACE；BREW | 7 方法 200 且目标回显方法一致；HEAD 下游无体、保留目标 `Content-Length`/`Content-Type`；CONNECT/TRACE/BREW → 405 JSON `METHOD_NOT_ALLOWED` + `Allow: GET, HEAD, POST, PUT, PATCH, DELETE, OPTIONS`；目标 `/stats` 对上述拒绝请求无新增命中、无新连接（AC-68.1–68.3） |
| 请求体（E04） | ① 1 MiB 随机二进制 POST `/hash`；② 原始 chunked：`POST /hash`，分块 `5\r\n<bytes>\r\n...0\r\n\r\n`（含 0x00/0xFF）；③ POST `Content-Length: 0` 与无体 GET `/echo`；④ 读快照 `http.requestBytes` | ① `/hash` 的 len/sha256 与发送一致；`/echo` 的 Content-Length=1 MiB；② 解码后字节一致；③ 体长 0；④ 请求字节按实际读取量累计（AC-69.3） |
| 请求头（E05） | 原始请求带 `X-Custom: a`、两条 `X-Multi`、`Authorization: Bearer t`、`Connection: X-Hop`、`X-Hop: drop`、`Proxy-Connection: keep-alive`、`Keep-Alive: timeout=5`、`Upgrade: websocket`、`TE: trailers`、`Proxy-Authorization: x`、`X-Forwarded-For: 9.9.9.9`、`Cookie: a=b`、`Accept-Encoding: gzip`、`Content-Type: application/json` → `/echo` | 目标头列表**名称按 HTTP 语义大小写不敏感比对**（hyper 可能小写化名称，值/多值保持原样）：包含 X-Custom、两条 X-Multi、Authorization 原值、调用方 XFF/Cookie/Accept-Encoding/Content-Type 原样；不含 `connection/content-length/expect/host/upgrade/transfer-encoding/proxy-authorization/proxy-connection/keep-alive/te/trailer` 与 Connection 列出的 X-Hop、伪头；Host=目标 authority（非默认端口 `host:port`，IPv6 方括号）；无代理自造 XFF/X-Forwarded-Proto/User-Agent/Accept-Encoding（AC-70.1–70.3、api-contract §5.3） |
| 响应保真（E06/E07） | `/status/201`、`/redirect`(302)、`/status/404`、`/status/503?body=custom`、`/cookies`、`/hop`、`/gzip`、`/br`、`/deflate`、`/bytes?n=262144`、`/empty200`、`/204`、`/304`、HEAD `/echo` | 状态码/Location/X-Resp/两条 Set-Cookie/X-Keep 原样；302 不被跟随；`/hop` 的 hop-by-hop 下游不出现；`/gzip` 的 `Content-Encoding` 与字节 SHA-256 与原文件一致（不自动解压），目标回显 `Accept-Encoding` 为空（未自加）；256 KiB 随机字节 SHA-256 一致；204/304/空 200 无体；HEAD 无体且头正确（AC-71.1–71.4、72.1–72.3） |
| 大 Body（E08） | `POST /hash` 8 MiB 随机体（`/bytes?n=8388608&seed=…` 作对照响应体）；随后小请求 | 上传 len=8388608、sha256 一致；下载 8 MiB sha256 一致；小请求 200；服务端/客户端存活，记录前后 RSS 无异常（AC-73.1–73.2） |
| 413 边界（E09） | 实例 `maxRequestBodyBytes=1024`：POST 1024B → `/echo`；POST 1025B（Content-Length）；原始 chunked 发送 2048B；之后正常请求；读快照 | 1024B 转发成功；1025B → 413 JSON `PAYLOAD_TOO_LARGE`；chunked 2048B → 413；目标 `/stats` 无对应新增命中；后续 200、实例 running；快照增量 `http.requests+1, requests.failed+1, statusClasses["4xx"]+1, target.requests+0`（为失败请求各自计）；**不对 413 的 `http.requestBytes` 断言**（contract 允许计 0 或已读字节）；客户端连接未被污染（AC-74.1–74.2） |
| SSE 首包与结束（E10） | `/sse?events=3&gapMs=2000`（事件 1 立即写，随后等 2000ms 再事件 2/3 并结束）；`Content-Type` 变体 `/sse/mixedcase`；`/json`；长 SSE 5s（`/sse?events=5&gapMs=1000`）且实例 `targetResponseHeaderTimeoutMs=200`；默认间隔 60ms 的 `/sse?events=3` 用于 3 事件=3 块计数 | 从控制端口 `/emits` 取事件 1 写出时刻 `e1` 与测试端读到事件 1 的时刻 `d1`：`d1-e1 ≤1s`；读到事件 1 时流未结束（响应头已到）；拼接字节与目标输出（`data: 00\n\n` 等 10 字节/事件，逐事件 flush、间隔 60ms）逐字节一致；mixedcase 为流式（首事件及时），json 整包；正常结束读取到终止（无悬挂）；5s 长 SSE 不 504、全部事件到达；`content-length` 被移除并使用 chunked，结束后正常终止（AC-75.1–75.3、api-contract §5.4） |
| SSE 异常与指标（E11） | ① `/sse/infinite` 下游读 2 事件后关闭 socket；② `/sse/abort`（2 事件后 RST）；③ `/sse/infinite` 中途 `taskkill /F` 客户端；④ 正常 `/sse?events=3` | ① ≤2s 控制端口显示目标写失败/对端关闭，`sse.streams.aborted+1`、`requests.failed+1`、inFlight 回落；② 下游 ≤2s 读错误/提前 EOF，不记 completed；③ 下游 ≤5s 流终止、实例 running、`connectedClients` 回落；恢复后新客户端新 SSE 正常；④ started/completed 各 +1、aborted 不变、events/bytes 与目标输出一致（AC-76.1–76.4） |
| 慢消费者（E12） | 下游 TLS socket 读响应头与事件 1 后停止读取（`SO_RCVBUF` 调小）；目标 `/sse/infinite?size=65536&intervalMs=0` 持续产出 ≥10 MiB（5s）；期间发 3 个普通 `/ok`；采样 `process.rssBytes` 与 OS 工作集（前/中/后）；恢复读取或断开后新 SSE | 3 个普通请求均 ≤5s 成功；进程存活；RSS 有界：建议判定 `峰值RSS − 基线RSS ≤ 64 MiB` 且不随目标产出量线性增长（≥10 MiB 产出期间增长应受背压限制；该数值阈值为**建议值，待 SE/架构确认后固化 OPEN-11**，先记录原始值）；下游断开后流取消（aborted+1）、名额释放、新 SSE 正常（AC-77.1–77.2） |
| 并发 50（E13） | `ThreadPoolExecutor(50)`：30 个 `POST /hash` 体 1 KiB–256 KiB 随机（每请求随机 seed，期望 sha 本地算）；10 个 `/slow?ms=(10-i)*30&id=i`；10 个 `/sse?events=5&id=i`；完成后普通请求；读快照 | 50 个全部成功；`/hash` 响应对应各自 sha；`/slow` 回显 id 正确；每个 SSE 仅含自己 id 的 5 个事件且有序；无截断/错配/5xx；之后普通请求 200、`connectedClients`/instance 正常、`requests.inFlight=0`（AC-78.1–78.2） |
| 并发上限（E14） | `maxConcurrentRequests=2`；同时发 2 个 `/slow?ms=1500`；立即发第 3 个 `/ok`（或 `/slow`）；记录第 3 个耗时；查目标 `/stats`；完成后正常请求；另开实例 B 并发验证；长 SSE 占名额后结束 | 第 3 个 ≤1s 内 503 JSON `CONCURRENCY_LIMIT`，`/slow` 命中=2（第 3 个未达目标/客户端）；两个完成后新请求 200；B 不受影响；峰值 `requests.inFlight=2`；SSE 流占用名额至结束、结束后回落；指标 `http.requests+1, requests.failed+1, 5xx+1, target.requests+0`（AC-79.1–79.3） |
| 无客户端 503（E15） | running 无客户端：GET `/ok` 与 POST `/echo`（带体）；量耗时；读目标 `/stats`；随后认证客户端再请求 | 两者 ≤2s 返回 503 JSON `NO_CLIENT_CONNECTED`、`Content-Type: application/json; charset=utf-8`；目标命中 0；实例 running、两端口监听；客户端上线后下一请求 200，旧 503 不补发；指标对应 +1（AC-80.1–80.3） |
| 目标错误（E17） | ① 实例指向无监听端口 → 请求；② `/hang-headers` + `targetResponseHeaderTimeoutMs=300`（PATCH 后等待重连）；③ 目标 `/status/503` 带自定义体；④ 自签 HTTPS 目标默认 vs PATCH `targetTlsInsecure=true`（实际变化→等待重连/connectedClients 恢复，≤2.2s 内同 client 进程新请求 200）；⑤ `/sse?events=2&gapMs=3000` + header timeout 300（PATCH 后等待重连）；⑥ `/close-before-headers`、`/malformed`、`/close-mid-body`；⑦ TCP 黑洞地址 + `targetConnectTimeoutMs=200`（条件项）；⑧ `https` 目标指向仅 accept 不回 ServerHello 的明文/挂起端口（`targetConnectTimeoutMs=1000` 与默认 10000ms 条件项） | ① 502 `BAD_GATEWAY`；② 约 0.3–2s 内 504 `GATEWAY_TIMEOUT`（响应头超时独立按 `targetResponseHeaderTimeoutMs` 从请求发送起算；PATCH 后须等待重连生效并记录耗时；旧 5000ms 快照拖到 5s 不能通过）；③ 下游原样 503+自定义体，指标 `completed+1, target.5xx+1, target.failures` 不变；④ 默认 502，PATCH 后等待重连（≤2.2s 容差）同客户端进程新请求 200/SSE 正常、实例 since/token 不变；⑤ 流不被 504、事件 2 到达；⑥ 502（响应头前），`/close-mid-body` 下游截断/错误而非正常完整结束；⑦ TCP 尚未 established 的建连超时→504；若 OS 立即报错（拒绝/DNS/不可达，非超时）→502 并记录环境原因（条件项）；⑧ TCP 已 established 后 TLS 握手超时/失败→**502 `BAD_GATEWAY`**（`targetPlainRequestsSeen=0`、不挂起；1000ms 约 1.0–1.2s、≤4s；默认约 10s 返回 502）；TCP 拒连/DNS/不可达→502 `TARGET_UNREACHABLE`；证书/alert/EOF→502 `TARGET_TLS_ERROR`；`hyper` http1 handshake 超时/错误→502 Protocol/Internal；总预算为 TCP+TLS 共享 `targetConnectTimeoutMs` 同一 deadline；错误类计数/`requests.failed`/`target.failures`/5xx 按 R-82 口径（AC-82.1–82.4） |
| 白名单（E18） | 实例 `ipWhitelist=["10.0.0.0/8"]` → 源 127.0.0.1 请求（带体）；改 `["127.0.0.0/8","::1"]`；`["127.0.0.1","# c",""]`；`["127.0.0.2"]`；从 `::1`；running PATCH 10/8 与 `[]`；同时管理入口登录与隧道客户端连接 | 10/8：403 `text/plain` 体严格 `Forbidden: IP not allowed`、目标命中 0、请求体不达目标；其余列表按规则命中/拒绝；PATCH 后 ≤2s 生效（403↔200）无需重启；管理入口与 tunnelPort 不受白名单影响；指标 `http.blocked+1`、per-IP `blocked+1`，`http.requests/methods/statusClasses/target.*` 不变（AC-83.1–83.4） |
| 代理错误格式（E20） | 汇总触发 6 类错误（503 无客户端、503 并发、405、413、502、504）+ 白名单 403 + 目标自定义 500 JSON/文本；**热字段重连/耗时子项（t123/t125 CR）**：初始 5000ms 在线客户端 PATCH `targetResponseHeaderTimeoutMs=300` → 等待 connectedClients 恢复 1/新请求后请求 `/hang-headers?maxWaitMs=10000`；覆盖 `targetTlsInsecure`、`maxRequestBodyBytes` 调大/调小、`targetConnectTimeoutMs` 的热重连；负向仅 `compressionLevel` / `heartbeatIntervalSeconds` / `ipWhitelist` / `maxConcurrentRequests` / `name` 及 no-op PATCH | 状态/CT/`error.code`/`error.message` 合法 JSON（白名单除外）；无 `stack`/`panicked at`/`.rs:`/文件路径/令牌/会话/CSRF；目标 500 体原样透传（AC-85.1–85.3，P2）；E20 的 PATCH header timeout 后**必须等待重连**再断言 504 且耗时约 0.3–2s（≤~2s；旧 5000ms 快照拖至 5s 不能假通过）；`maxRequestBodyBytes` 1024→4096 等重连后 POST ~3000B 成功、再降 1024 等重连后 1025B→413 `PAYLOAD_TOO_LARGE`；仅 compression/heartbeat/ipWhitelist/maxConcurrentRequests/name 或 no-op 不强制断连（connectedClients 不跌/在途 SSE 不中断） |
| 热字段重连与负向回归（新增/扩展；R-42/R-82/R-84/E19/E20；t123/t125 CR） | ① `targetTlsInsecure`：自签 HTTPS 默认 502，PATCH true（实际变化）→ 等重连（connectedClients 恢复/重试）后同客户端进程新请求（≤2.2s）200/SSE 正常，记录 elapsed、同 client PID 存活；② `targetResponseHeaderTimeoutMs`：初始 5000ms，在线客户端 PATCH 300ms → 等重连后 `/hang-headers?maxWaitMs=10000` → 504 且耗时约 0.3–2s（旧 5000ms 快照→5s，必须区分）；③ `maxRequestBodyBytes`：1024 连接客户端，PATCH 4096 → 等重连后 POST ~3000B 成功；PATCH 降 1024 → 等重连后 POST 1025B → 413 `PAYLOAD_TOO_LARGE`；核对客户端 codec/服务端会话新上限；④ `targetConnectTimeoutMs`：单测/重连后 AUTH_OK 证明变化触发 close 且新值生效（真实慢/黑洞 TCP 为条件项；TCP 超时仍 504）；⑤ 负向：仅 PATCH `compressionLevel` 或仅 `heartbeatIntervalSeconds` → 不得 close（connectedClients 保持/不跌、进行中的 SSE/大响应不中断；新连接才用新值，K-07/R-95）；仅 `ipWhitelist`/`maxConcurrentRequests`/`name`、no-op PATCH 不触发 close；`tunnelToken` 修改/rotate 仍按既有旧令牌失效/断开且需新 token；⑥ 审计/状态：`instance.update` changedFields 正确、无多余 `instance.token.rotate`、state=running、since/token 不变；多客户端全部重连恢复；重连窗口无死循环/高 CPU | 4 字段均以“PATCH 200 后 `connectedClients` 恢复 1 + 同客户端进程新请求成功 ≤2.2s”验证并打印实测耗时；重连窗口 503 `NO_CLIENT_CONNECTED`/旧在途 502 或异常终止允许（不要求窗口内每次成功、不得假通过）；仅 compression/heartbeat 等负向用例 connectedClients 不跌且在途流不中断；E19 原 502/时间断言保留；`test_six_proxy_error_envelopes…` 更新为等待重连+耗时窗口（约 0.3–2s，不能只判 504）。 |

### 8.7 指标对账 oracle 与 SQLite 校验（TC-G03…TC-G14；R-99…R-112）

**采样时序约定**

```python
def quiesce(api, timeout=30):
    """轮询快照直到连续两个不同 ts 的周期 totals 完全不变，返回最新快照作基线。"""
    last = None; stable = 0; prev_ts = None
    while stable < 2:
        s = api.get("/api/metrics/snapshot").json()
        if s.get("enabled") is True:
            if prev_ts is not None and s["ts"] != prev_ts:
                if last is not None and s["totals"] == last:
                    stable += 1
                else:
                    stable = 0
            prev_ts = s["ts"]; last = s["totals"]
        time.sleep(0.2)
    return api.get("/api/metrics/snapshot").json()

def wait_settled(api, baseline, expected_min_delta, timeout=10):
    """等待 totals 的 http.requests 增量达到期望并连续两个周期不再变化。"""
    ...
```

- 除专门验证周期行为的用例外，指标测试实例设 `metricsIntervalSeconds=1`（短周期快速收敛）；**TC-G09（R-111）** 为让 `ips/paths` 等周期重置型数据落在同一周期，实例设 `metricsIntervalSeconds=10`（≥各次操作总耗时 + 余量）：先 `quiesce()`，在某个新周期开始后立即依次执行台账操作（总时长应 <1s 量级），然后等待 ≥2 个汇总周期（AC-111.1 要求）再读快照与 SQLite。若某次操作意外跨周期，重新 quiesce 后整组重跑（记录重试次数，不修改期望）。
- `totals` 为进程生命周期累计，重启归零（R-112）；`deltas` 为相对上一周期；SQLite 只写 delta 等非零样本，故 **SQLite `SUM(value)`（kind='delta'）= 对应周期 totals 增量之和**（跨周期可累加核对）。
- 客户端响应体字节只计 **响应体**（不含状态行/头）；SSE 的 `http.responseBytes` 为事件字节总和；请求体字节按实际读取量。
- 每个台账操作之间不插入其它代理请求；管理 API、指标查询不产生被统计流量；Mock Target 的控制端口调用不经过代理。

**AC-111.1 台账（R-111 硬对账表；操作按序执行，增量为相对基线的 `totals` 差）**

| # | 操作（经代理） | 期望增量（精确值；未列项应保持不变） |
|---|---|---|
| 0 | 基线：全新 dataDir、interval=10s 实例 running、1 在线客户端、`quiesce()` | 取 `totals_before`、SQLite 空/清零后基线 |
| 1 | `GET /a`（目标 200，100 字节体） | `http.requests +1`；`requests.completed +1`；`requests.failed +0`；`http.blocked +0`；`http.responseBytes +100`；`methods["GET"] +1`；`statusClasses["2xx"] +1`；`target.requests +1`；`ips` 中 `127.0.0.1` 行 `requests +1`、`responseBytes +100`；`paths` 中 `/a` 行 `requests +1` |
| 2 | `POST /b`（请求体 50 字节，目标 200，响应体 20 字节） | `http.requests +1`；`requests.completed +1`；`http.requestBytes +50`；`http.responseBytes +20`；`methods["POST"] +1`；`statusClasses["2xx"] +1`；`target.requests +1`；`target.requestBytes +50`；`target.responseBytes +20`；`ips.127.0.0.1.requests +1`、`ips.127.0.0.1.requestBytes +50`、`responseBytes +20`；`paths /b requests +1` |
| 3 | `GET /sse`（`text/event-stream`，3 个事件各 10 字节共 30 字节、间隔 60ms 逐事件 flush，正常结束） | `http.requests +1`；`requests.completed +1`；`requests.failed +0`；`sse.streams.started +1`；`sse.streams.completed +1`；`sse.streams.aborted +0`；`sse.events +3`；`sse.bytes +30`；`http.responseBytes +30`；`target.requests +1`；`target.sseEvents +3`；`target.sseBytes +30`；`paths /sse requests +1`；`statusClasses["2xx"] +1`（`sse_started` 计状态类，architecture §10.1） |
| 4 | `GET /blocked`（白名单拦截，目标不命中） | `http.blocked +1`；`http.requests +0`；`requests.completed/failed +0`；`methods`、`statusClasses`、`target.requests` 不变；`ips.127.0.0.1.blocked +1`；`paths` 无 `/blocked` 行 |
| 5 | 停客户端（等 `connectedClients=0`）→ `GET /ok` → 恢复客户端 | `http.requests +1`；`requests.failed +1`；`requests.completed +0`；`statusClasses["5xx"] +1`；`target.requests +0`；`ips.127.0.0.1.requests +1`（该请求进入了入口处理）；`paths /ok requests +1` |
| 6 | 追加校验（不改变 1–5 的期望）：`tunnel` 帧计数随每次经隧道请求相应增加（REQUEST/RESPONSE/SSE_*），且 `tunnel.bytesOut/In`、`payloadOut/In` 增长 | 见 TC-G06/TC-D07 的单独断言；台账行 1–5 中每请求 `tunnel.packetsOutByType.REQUEST` 至少 +1、`RESPONSE`（或 SSE 三件套）相应 +1 |

> 说明：行 1–5 的期望取自 AC-111.1 表。由 R-101/§6.6 衍生的附加断言已由 t2 契约固定并纳入上表：行 1 `target.responseBytes +100` 与行 3 的 `statusClasses["2xx"] +1`、行 5 的 `ips/paths` 计入 503 失败请求（`request_admitted` 时即累加 per-IP/per-path 的 `requests`，见 architecture §10.1 埋点说明）；`sse_started` 计状态类；行 4 白名单仅记 `http.blocked`/per-IP `blocked`，不计 `ips/paths` 的 `requests`。`gaugePeaks` 为每周期峰值、**读取快照不清零、由汇总周期重置**（api-contract §4.8）。若实测与上述冲突按缺陷/CLAR 处理，不擅自放宽上表硬项。

**SQLite 校验（TC-G12，独立全新 dataDir、interval=1s；可与 TC-G09 分开运行）**

```sql
-- 结构
SELECT name, type FROM sqlite_master WHERE type IN ('table','view');
PRAGMA table_info('metric_samples'); PRAGMA index_list('metric_samples');
PRAGMA table_info('ip_usage'); PRAGMA table_info('path_usage'); PRAGMA table_info('error_stats');
PRAGMA journal_mode;  -- wal
-- 写入内容（按 AC-108.1）
SELECT kind, name, dim, value, ts FROM metric_samples WHERE ts >= :since ORDER BY ts, kind, name, dim;
SELECT SUM(value) FROM metric_samples WHERE kind='delta' AND name='http.requests';           -- = 请求数
SELECT COUNT(*) FROM metric_samples WHERE kind='total';                                      -- 0
SELECT COUNT(*) FROM metric_samples WHERE value = 0;                                         -- 0
SELECT DISTINCT kind FROM metric_samples;                -- ⊆ {delta,gauge,gaugePeak,rate,bucket,count}
SELECT DISTINCT role FROM metric_samples;                -- {'server'}
SELECT * FROM ip_usage WHERE ts >= :since; SELECT * FROM path_usage WHERE ts >= :since;
SELECT * FROM error_stats WHERE ts >= :since;
SELECT bucket, role, requests FROM v_requests_1m ORDER BY bucket DESC LIMIT 5;
SELECT bucket, role, name, value FROM v_metric_1m ORDER BY bucket DESC LIMIT 10;
```

- **必须存在**（architecture §10.3 精确 DDL 为契约基线）：四表及列/主键；`metric_samples(ts,role,kind,name,dim,value,instance_id)` + 索引 `(name,ts)`、`(ts)`、`(kind,ts)`、`(instance_id,kind,ts)`；`ip_usage(ts,role,ip,requests,blocked,request_bytes,response_bytes,errors,in_flight, PRIMARY KEY(ts,role,ip))`；`path_usage(ts,role,path,requests,request_bytes,response_bytes,errors, PRIMARY KEY(ts,role,path))`；`error_stats(ts,role,category,count, PRIMARY KEY(ts,role,category))`；视图 `v_requests_1m`、`v_metric_1m`（另有附加 `v_requests_10s`）。写入：`metric_samples` 按实例写行（`role='server'`，`instance_id=实例 UUID`；系统级可 NULL）；`ip_usage/path_usage/error_stats` 写**全局聚合行**（`role='server'`，保持 origin 主键）；`kind='delta'` 至少覆盖 `http.requests, http.blocked, http.requestBytes, http.responseBytes, sse.events, sse.bytes, requests.completed, requests.failed, tunnel.packetsOut, tunnel.packetsIn, tunnel.bytesOut, tunnel.bytesIn, target.requests, target.failures, target.responseBytes, errors`（dim=NULL，值非零才写）；`kind='gauge'`/`gaugePeak` 非零行；`kind='rate'` name 去 `@`、dim ∈ {`1s`,`10s`,`1m`}；`kind='bucket'` name 为前缀（如 `latency.server`、`size.request`）、dim 为桶标签（含 `total`）；`kind='count'` 覆盖 `http.method`（name=`http.method`, dim=方法）、`http.statusClass`（dim 含 `target.*`）、`tunnel.packetsOut/packetsIn`（dim=帧类型名）；错误分类只写 `error_stats`（`metric_samples` 不再重复写 error count）；`value==0` 跳过；**禁止 `kind='total'`**；`tunnel.packetsOut/In` 的 delta 为总帧数、分类型只在 `kind='count'`（避免键冲突）。
- 并发可读：测试用独立 `sqlite3.connect(f"file:{path}?mode=ro", uri=True, timeout=5)` 在服务端持续写入时读取成功（WAL）；重启服务端后旧数据仍在、新周期追加（AC-108.3）。
- 保留期（AC-108.4）：`PATCH metricsRetentionDays=1`；直连 SQLite 向四表各插入 `ts = now - 2*86400` 的旧行与 `ts = now` 的新行（`ip_usage/path_usage/error_stats` 需要匹配主键的新行）；写线程按"每小时"清理四表（`ts < now − days*86400`，architecture §10.3）。G1 验证首个写周期是否即触发清理：是则等待 ≤2 个周期断言旧行删除、新行保留；若首个周期不触发，则记录为时间窗口限制项（`CONDITIONAL(时间)`）并请 SE/PM 确认是否以"单测 + 代码评审 + 报告标注未在 E2E 实测"闭环（OPEN-10）。清理不得阻塞业务；清理后新周期继续追加。
- 存储故障（TC-G14/R-110）：数据库固定 `<dataDir>/metrics/metrics.db`（WAL；旁有 `-wal/-shm`）；运行中把 `<dataDir>/metrics` 目录替换为同名文件、或对 `metrics.db` 设只读/ACL 拒绝写 → 触发写周期 → `storage.writeFailures` 增加（或日志 error）、`storage.dropped` 仅在队列满时增加、请求仍 200、快照/管理 API 可用；恢复目录/权限后下一写周期落库成功（`written` 继续增长、`writeFailures` 不再增长）。若 Windows 打开句柄导致无法替换目录，则改用 `icacls <file> /deny <user>:(W)` 类 ACL 注入并记录实际采用方法（OPEN-10，G1 固化并写入 `tests/common/README`）。

### 8.8 浏览器 UI E2E 设计（TC-J01…TC-J12、TC-F04；R-124…R-136）

**前端契约事实（architecture §10.5 / K-17，已固定，供用例对齐）**：Next.js 16 App Router + React 19 + TS，`output: 'export'`，`web/package-lock.json` + `npm ci && npm run build` 产出 `web/out`；路由 `/login`（无 AppShell）、`/`（总览）、`/instances`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans`；**不设动态路由段**（实例详情/编辑用页面内 state 或 `?id=`，`/instances/<id>` 仅由 Rust SPA 回退返回 `index.html`）；`AuthContext` 仅内存保存 `csrfToken`（不写 localStorage/sessionStorage/IndexedDB/URL）；任意 API 401 → 清状态并 `router.replace('/login')`；轮询 `usePolling(fn, deps, 5000)`：总览/实例/指标/日志/审计/封禁默认 **5000ms** 自动刷新 + 手动刷新，配置页不轮询；登录 429 由服务端 `ban.retryAfterSeconds`/`lockedUntil` 本地倒计时、不自动重试提交；退出登录调 `POST /api/auth/logout`（带 CSRF）后回 `/login`；复制按钮 `navigator.clipboard` 失败给出降级提示；文案全中文、控件用 `<label htmlFor>`/可访问名称；**t2 契约未固定 `data-testid`**（若 frontend 在 `web/README.md` 增补，可作为备用定位）。

**Playwright 配置模板**：`new/tests/e2e/ui/playwright/playwright.config.ts`；`use: { baseURL: process.env.UI_BASE_URL, ignoreHTTPSErrors: true, viewport: { width: 1366, height: 768 }, locale: 'zh-CN', trace: 'retain-on-failure', screenshot: 'only-on-failure', channel: process.env.UI_CHANNEL }`（`UI_CHANNEL=msedge` 用已装 Edge，或安装 Chromium）；每个 spec 前由 `globalSetup`/fixture 启动独立 server（动态 adminPort、独立 dataDir、`--static-dir <abs new/web/out>`）并生成 `baseURL`；spec 内通过 API helper（Python/Node 均可，建议 Node fetch 或由 fixture 预置）做**测试数据布置/核对**（允许用 API 造数据，但被验收的交互必须经 UI 完成并被断言）；UI 不以 route mock 伪造业务数据（仅故障注入用例对单端点 `route.fulfill(status=500)` 或 `abort` 模拟服务故障，并在用例中注明）。

**spec 划分与要点**

| spec | 覆盖 TC | 主要流程与断言要点 | 特别处理 |
|---|---|---|---|
| `login.spec.ts` | TC-J02、TC-B03（document.cookie）、TC-A05（未登录静态可达） | 未登录直达 `/`、`/instances`、`/logs` 显示登录页；页面源码/JS 无 `Liang12123`；标签"用户名""密码"（`getByLabel`），密码 `type=password`；4 次错误提示与剩余次数 4→1；第 5 次封禁提示含 mm:ss 或秒；锁内正确口令仍显示封禁提示不跳转；空输入提交不产生 `POST /api/auth/login` 请求（监听 request 事件计数）且 `GET /api/bans` 计数不变；成功登录跳总览、刷新仍登录、顶部 `admin`；`document.cookie` 不含会话；`localStorage/sessionStorage` 无口令 | 该 spec 专用 server；封禁 60s **不等待到期**（只断言锁内行为）；错误次数从服务端独立核对并与 UI 文案对应（`failedCount` 4 后第 5 次 429） |
| `session.spec.ts` | TC-J03、TC-J11（401 跳转） | 登录后逐项点击 7 个导航（总览/实例/配置/指标/日志/审计/封禁）均打开对应页面、无 404/白屏、当前项高亮（`aria-current` 或可见标记）、右上 `admin` 与"退出登录"；点击退出 → 回登录页；`page.goBack()`/直达 `/instances` 无已登录数据；旧 Cookie API 401；将实例 `sessionTtlSeconds` PATCH 为 10 → 新登录 → 等 `expiresAt` 过期后点击刷新/操作 → 跳登录页并提示、无原始 JSON 错误页 | 过期场景用新会话（旧会话保持原到期），等待约 10–12s 轮询 UI；后端返回 401 的捕获可由过期自然触发，不 mock |
| `overview.spec.ts` | TC-J04（R-127）、TC-C14（R-47 前端部分） | 空态（0/0/0、空列表、无错误）；经 API 建实例+启动+客户端上线 → 刷新/等自动刷新 → 总数 1、运行中 1、在线 1、行显示名称/两端口/运行中/连接数 1、uptime/请求统计与 API 一致；点击行内停止 → 已停止/运行中 0/连接 0、API 一致；再启动恢复；强杀客户端 → ≤5s 自动或点刷新后在线 0、仍运行中；外部占用 tunnelPort 后点启动 → 可见中文错误（含端口占用语义/`PORT_IN_USE`）、仍已停止 | client 进程由 fixture 管理；端口占用器由测试进程持有；每次操作后同时断言 UI 与 API |
| `instances.spec.ts` | TC-J05、TC-J06（含 R-129）、TC-F03、TC-F08（UI 文本域） | 表格列齐全（名称、ID 短显示+复制、代理端口、隧道端口、目标、状态、在线客户端、操作）；新建表单 15 字段可见中文标签/默认值/必填提示（`tunnelToken` 可留空自动生成，`ipWhitelist` 为文本域每行或逗号分隔，前端提交规范化后的数组与数字）；填全部字段提交 → 成功提示、新行一致、刷新仍在、API 同配置；冲突端口提交 → 中文冲突错误、无新行；非法端口/CIDR/compressionLevel → 字段级错误、表单不关闭、其它输入保留；running 时结构字段禁用并提示"需先停止实例"或保存提示"运行中不可修改结构字段"、热字段（白名单/压缩级别）保存成功并刷新；运行中删除禁用或提示、停止后删除出现确认 → 确认后行消失；编辑已停止实例 tunnelPort → 表格新值、启动后实际监听新端口/旧端口拒连；在线客户端数随连接/断开 ≤5s/刷新更新；令牌面板显示与 API 一致、复制（`context.grantPermissions(['clipboard-read','clipboard-write'])` 读剪贴板相等；若产品给出降级提示则记录为可接受）、命令示例含 `--server-port`、正确端口、`--token`、`--insecure`/`--tls-ca` 提示；重新生成确认 → 新令牌 43 字符 ≠ 旧、旧令牌客户端 ≤10s 退出码 2、新令牌连接 `connectedClients=1`、刷新显示新令牌；未登录 GET 静态页/JS 搜索令牌字符串不存在 | 运行中/停止状态切换用 UI 按钮完成并轮询；客户端进程 fixture 记录退出码；剪贴板权限按用例授予，不污染其它 spec |
| `config.spec.ts` | TC-F04、TC-F05（UI 部分）、TC-F06（重启项） | 15 个可写字段控件 + 4 个只读项可见、中文标签、说明/范围、当前值与 API 一致、每项生效方式徽标（热生效/重启生效）；逐项修改保存 → 成功提示、刷新回读与 API 一致（字符串/数字/布尔/枚举控件类型正确；`tlsCertFile/tlsKeyFile` 填放在 `dataDir` 下的合法 PEM 相对路径——契约规定相对路径相对 `dataDir`；`adminBind` 合法字面量/`0.0.0.0`/`::` 等）；`logLevel=debug`+`metricsIntervalSeconds=1` 保存 → 新值生效、刷新显示、无待重启标记；`adminPort=<新空闲>` 保存 → 成功且该项显示"待重启生效"、API `pendingRestart` 含 `adminPort`、旧端口仍可用；**重启服务端（不带 CLI 覆盖）** → 以新 adminPort 打开页面、该项值新端口、徽标恢复；`metricsIntervalSeconds=0`、`logLevel=verbose` 保存 → 对应字段错误、后端值不变、其它字段不清空；只读 4 项无编辑控件 | 重启迁移 baseURL 用专用 fixture；若初始以 `--admin-port <lease>` 启动，初始 API `pendingRestart` 含 `adminPort` 属契约预期（config.md §11），UI 应显示待重启；重启后改由新端口（不带覆盖）访问，徽标消失。`tlsCertFile/tlsKeyFile` 保存后重启需重新打开新端口并核对证书指纹（协作 TSE 探针），可与 API 测试互补；不修改宿主机系统信任 |
| `metrics.spec.ts` | TC-J07、TC-G09（AC-111.3） | 11 个分区标题可见；无数据时 0/空态；生成流量后刷新：请求总数/响应字节等与同周期快照一致（若跨周期允许读两次快照取相同 `ts` 的对照；或停流量 quiesce 后比较）；IP TOP 含 `127.0.0.1`、路径 TOP 含规范化路径、隧道区（在线/帧/级别/压缩率）、SSE 区（事件/字节）、延迟/错误/运行时/存储区（已写/丢弃/耗时/路径）可见；两实例各自流量 → 切实例 A 后总数只反映 A、切回"全部实例"为合计；`metricsEnabled=false` → 页面显示"指标已关闭"（刷新或等自动刷新 ≤5s）→ 恢复 true 重新显示数据；等 ≥2 周期后趋势区非空、切换 1m/10m/1h/24h 或指标显示相应数据；单位为人类可读 | 数值对照以 `quiesce()` 后的快照为准（允许 UI 滞后一个刷新周期）；禁止写死：改动流量后数值变化 |
| `logs.spec.ts` | TC-J08 | 打开即见启动日志行、列（时间/级别/模块/实例(可选)/内容）齐全、最新在上；触发一次登录失败（API 制造以精确定位，UI 只负责查看/筛选）→ 刷新出现含来源 IP 与失败/封禁语义的 warn 行、不含口令；`level=error` 筛选仅 error 或空态；关键字唯一词只显示匹配行、清空恢复；实例筛选只显示该实例；加载更多/翻页追加更早且不重复（用 API 造 >1 页日志）；空结果显示"暂无日志"类空态；新日志刷新可见 | 触发事件允许 API 制造（被测为展示/筛选/分页）；断言 UI 行内容与 `GET /api/logs` 对照 |
| `audit.spec.ts` | TC-J09 | 用 API 依序产生登录成功、错误登录、创建实例、启动实例、修改配置；打开/刷新 `/audit` 可见 5 类事件行、列（时间/操作者/来源 IP/动作/对象/结果/详情）与 API 一致、倒序；结果筛选"拒绝/denied"仅 `auth.login.blocked` 行；动作筛选 `instance.start` 仅启动事件；关键字=实例 ID 仅相关行；展开/悬浮详情见脱敏 detail，无口令/完整令牌/私钥/会话/CSRF；无编辑/删除按钮；新事件刷新可见；超过一页可加载更早且不重复 | 先触发 `auth.login.blocked`（先 4 次错+第 5 次 429 后，锁内再错 1 次产生 blocked 事件；或外部写入封禁记录热加载后错一次登录）——注意专用 server/IP 隔离 |
| `bans.spec.ts` | TC-J10 | 空态 + "外部修改 `bans.json` 会被自动热加载"说明；制造 1 次失败与触发 1 分钟封禁 → 刷新后行/状态（计数中/1 分钟封禁中）与 `GET /api/bans` 一致、失败次数与到期时间一致；外部写永久记录（或从 10/15 档驱动）→ ≤2s+5s 内（自动刷新或点刷新）出现"永久封禁"行且无倒计时；删除外部记录后刷新行消失；有刷新按钮/自动刷新 ≤5s | 用独立 server；1 分钟锁内只做展示，不等待到期；到期展示（active=false 可尝试/已到期）可借助外部把 `bannedUntil` 改到过去+热加载后刷新验证 |
| `robustness.spec.ts` | TC-J11、TC-J03（401） | 逐页访问记录全部请求 URL：除导航文档外均为当前 origin 的 `/api/...`/`_next/...`，无跨域/外网；同时设置 `page.route('**/*', ...)` 统计/阻断任何非当前 origin 请求并断言 0；登录后读 `localStorage/sessionStorage/IndexedDB` 与 `location.href`：无口令/会话 ID/CSRF；过期或清 Cookie 后操作 → 跳登录页有提示、无受保护数据；停后端（或路由 abort `/api/**`）→ 页面显示可见中文错误+重试/刷新入口不白屏，恢复后重试成功；对单 API `route.fulfill(status=500)` → 可见错误提示；键盘：登录页 Tab 到用户名/密码/登录、Enter 提交成功；配置页空格切换布尔、Enter 保存、下拉可用；所有核心输入有可访问名称（`getByRole/getByLabel` 成功）；1366×768 与 1440×900 下关键按钮 `isVisible` 且在视口内可点击（无遮挡）；console/pageerror 收集器：除预期网络失败用例外无未捕获错误；全中文文案抽查 | 失败注入用 route 时须在用例名与报告注明"故障注入"；不修改业务响应数据 |

**通用规则**：每个 spec 结束时输出 `result.json`（用例级）与 trace/screenshot（失败）；`document.cookie`、storage、Network 检查用 `page.evaluate` 与 `page.on('request')`；文本断言用可访问名称/正则（如 `/剩余|尝试/`、`/封禁/`、`/待重启/`、`/指标已关闭/`、`/暂无/`），不锁具体标点/整句。UI 轮询自动刷新 5000ms（architecture §10.5），等待自动刷新用 `expect.poll(..., timeout=6000)`（≤5s 要求 +1s 余量）；操作成功后应即时 `reload()`，不等待轮询。

### 8.9 安全、健壮性与秘密扫描（TC-K02、TC-K03、TC-K07；R-138、R-139、R-14、R-115、R-160）

**9.1 秘密标记与注入路径（TC-K07）**

每个标记带本次运行随机后缀（如 `SECRET-AUTH-<runid>`）便于溯源；标记只出现在请求/期望的测试输入里。注入顺序：管理员登录（成功+失败）→ 打开实例详情读取 `tunnelToken` → 客户端用该令牌连接（`--log-level trace`）→ 经代理发送请求：`Authorization: Bearer <AUTH>`、`Cookie: sid=<COOKIE>`、JSON 体 `{"marker":"<BODY>"}`、URL `?token=<QUERY>`（路径用唯一段便于日志匹配）→ 触发白名单拦截一次 → 读快照/日志/审计（全部分页）→ 停止并采集表面。再在服务端 `logLevel=trace` 与客户端 `--log-level trace` 下重复一次。

| 表面 | 采集方式 | 禁止出现的秘密（全部不得以明文出现） |
|---|---|---|
| 日志 API | `GET /api/logs` 全部分页（`limit=500`+cursor），各种 `level`/`q` | 管理员口令 `Liang12123`、会话 ID/Cookie 值、`csrfToken`、完整 `tunnelToken`、AUTH/COOKIE/BODY/QUERY 标记、`PRIVATE KEY` |
| 日志文件 | `<dataDir>/logs/server.log` 及轮转 `server.log.1…10`（JSONL，逐行解析/文本扫描） | 同上 |
| 审计 API/存储 | `GET /api/audit` 全部分页 + `<dataDir>/audit/audit.jsonl` | 同上（另：detail 不含完整令牌/私钥/口令） |
| 指标 API | `GET /api/metrics/snapshot`（全局+按实例）、`/api/metrics/history`、`GET /api/bans` | 同上（指标标签/路径/query 不得带 QUERY 标记；路径统计去 query） |
| 管理 API 响应 | 除允许项外的全部响应体/头（错误响应、health、auth/session 等） | 口令/会话 ID（除 Cookie 载体）/CSRF（除登录/session 约定字段）/完整实例令牌（除需认证的实例 API 响应） |
| 数据目录文本文件 | 遍历 `dataDir` 下所有文件做文本扫描（JSON/JSONL 逐文件；SQLite 以 `strings`/逐页读取或按 ASCII 标记在库内查询；`<dataDir>/tls/self-signed.key` 及配置的 `tlsKeyFile` **仅从 `PRIVATE KEY`/私钥内容检查中排除**，仍检查其中是否混入其它标记） | `Liang12123`、会话 ID、CSRF、四个请求标记、`PRIVATE KEY`（`self-signed.key`/配置的 `tlsKeyFile` 自身除外）；完整令牌：`instances.json` 中按设计持久化的 `tunnelToken` 与 `<dataDir>/tls/*.key` 按 architecture §11.5 属允许位置（报告中单列），其余文件（日志/审计/指标库/配置无关文件）不得出现 |
| 静态产物 | 遍历 `staticDir` 全部文件 + 登录页/各页初始 HTML/JS | `Liang12123`、任何实例 `tunnelToken`、会话/CSRF、私钥 |
| 浏览器运行时 | `document.cookie`（会话不可见）、`localStorage`/`sessionStorage`/`IndexedDB`、`location.href`、页面文本/属性、console 消息（登录页输入口令后） | 口令、会话 ID（cookie 可见性）、CSRF、令牌 |
| 客户端输出 | stdout/stderr 日志（含 `--log-level trace`/`debug`）、其创建的任何临时文件 | 完整 `tunnelToken`、AUTH/COOKIE 值、请求体标记 |
| 代理/管理错误响应 | 6 类代理错误 + 4xx/5xx 管理错误 | 令牌/会话/CSRF/堆栈/源路径/内部配置 |

**允许例外（仅以下，architecture §11.5 已固定，须在报告中写明位置与理由）**：需认证的实例 API 响应（`tunnelToken`）；`instances.json` 中按 R-98 持久化的 `tunnelToken`；`<dataDir>/tls/self-signed.key`（或配置的 `tlsKeyFile`）文件自身含 PEM 私钥；测试脚本/测试夹具与证据中保存的测试输入；登录响应/session 的 `csrfToken` 字段与 `Set-Cookie` 头（协议载体）；客户端 `--token`/环境变量入参（进程参数可见性由 README 建议用环境变量降低）。
**额外断言**：认证失败日志/审计中 `actor`/用户名字段为提交值（脱敏控制字符、截断 64），但不含口令；允许掩码指纹（如前 4 位+`***`），不可由日志还原完整令牌；`GET /api/logs?q=<标记>` 不应返回含标记的日志（若日志有脱敏占位则不命中）。

**9.2 原始探针矩阵（TC-K03、TC-K02、TC-A03、TC-D02）**

| 探针 | 目标端口 | 输入 | 期望 |
|---|---|---|---|
| 明文到 TLS | admin / proxyPort | `GET / HTTP/1.1\r\nHost: x\r\n\r\n` 原始 TCP；另发合法 HTTP 请求后读 1s | 无任何 HTTP 响应（连接关闭/复位/超时且无 `HTTP/` 字节）；进程存活，随后 TLS 正常 |
| TLS 版本 | admin / proxyPort / tunnelPort | `ssl.SSLContext` 分别 min=max=TLSv1_2、TLSv1_3（成功）；max=TLSv1_1 / TLSv1（失败）；默认握手记录协商版本 | 仅 1.2/1.3 成功；旧版本握手失败；证书为 R-04 证书 |
| 坏 TLS | admin / proxyPort / tunnelPort | 随机 200 字节；截断 ClientHello；超大 ClientHello（>64 KiB） | 握手失败/连接关闭；进程存活、内存无异常；其他连接正常；日志有错误类别（若有） |
| 畸形 HTTP 行 | proxyPort / admin | `GARBAGE\r\n\r\n`、`GET\r\n\r\n`、超长请求行（>16 KiB 或实现上限）、含 NUL | 4xx 或直接关闭；无 5xx 堆栈；进程与其他请求不受影响 |
| 超大头部 | proxyPort / admin | 单头 > 实现上限、头数量过多（hyper 默认约 64 KiB/100 headers 或实现配置；先逐级探测记录实际阈值） | 413/431/400 或关闭，进程不崩溃；正常请求随后成功 |
| 管理 API 体上限 | admin | `POST /api/instances`（或 PATCH config）发送 >1 MiB JSON 体（合法结构） | 413 JSON `PAYLOAD_TOO_LARGE` 错误信封（api-contract §1.1）；无状态变更；未登录时仍先 401（先认证后解析/限额的边界以实测记录，不强制） |
| 半包/慢速 | proxyPort / admin | 逐字节慢速发送请求头 5s（慢速发送完整有效请求）与发送一半后停 5s | 半包超时后关闭/4xx；不影响其他连接；慢速完整请求按实现超时策略处理（不要求必然成功，但不得挂死进程） |
| 隧道随机/错握手 | tunnelPort | 随机字节；错误魔数（非 `HPX3`）；错误版本（≠3）；认证方式≠1；旧 Java v2 的 `HPX2` 前缀（TLS 上旧 8 字节握手）；首帧发 `0x01`（非 `CLIENT_HELLO`）；预认证帧 `length>512`（如 `0xFFFFFFFF`，不得分配）；保留 flags≠0/streamId≠0；截断的 `CLIENT_HELLO`；连接后 10s 不发送完整 `CLIENT_HELLO`（超时关闭，不发 REJECT 也可） | 被拒/关闭（可尽力 `SERVER_REJECT`）；`connectedClients` 不增；实例 running；目标无请求；随后正常客户端可连 |
| 隧道帧攻击 | tunnelPort（预认证纯 Python；认证后经 `hpx3_fixture.mjs` 在 zstd 流内构造） | 按 `protocol.md`：未知 type、每类型超限 length（`REQUEST` > `64 KiB + maxRequestBodyBytes`、`RESPONSE`/`SSE_CHUNK` >65536、控制帧超限、`ABORT` >259、`TARGET_RESULT` ≠40、`WINDOW_UPDATE` ≠4）、保留 flags、`END_STREAM` 用于非 `RESPONSE`、错误 streamId/流控违规；未认证发业务帧；截断帧；非法 UTF-8 `bstr`；headers 条数/长度越界；若可构造 zstd 高压缩比"解压炸弹"在读取后触发校验并关闭（解码缓冲有界） | 立即协议错误关闭该隧道、移出在线、不 OOM/panic、日志记录错误类别；正常 8 MiB 请求不受帧上限误伤（TC-E08）；畸形后新客户端可连 |
| 500 内部错误不泄露 | admin | 通过审计/存储故障注入触发（TC-I06/G14） | JSON `INTERNAL_ERROR`、无 `panicked at`/`.rs:`/堆栈/密钥；日志有详情；服务不死 |
| 安全头 | admin | GET `/`、`/api/health`、401/404/422/431 错误、静态 404 占位 | 均含 `X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`（或 CSP `frame-ancestors 'none'`）、`Referrer-Policy: no-referrer`；API 错误为 JSON 非 HTML；**不返回任何 CORS 头**（api-contract §1.1） |

### 8.10 可靠性、重启与故障注入（TC-A08、TC-A09、TC-C13、TC-G14、TC-H01、TC-I06、TC-K04；R-08、R-09、R-46、R-98、R-107、R-110、R-113、R-123）

| 场景 | 注入方式 | 期望 |
|---|---|---|
| 优雅退出（R-08.1–08.2） | 运行实例+在线客户端+有挂起 SSE；发送退出信号（服务端监听 `tokio::signal::ctrl_c`，Windows Ctrl+C/Ctrl+Break；测试用 `GenerateConsoleCtrlEvent(CTRL_C_EVENT/CTRL_BREAK_EVENT)` + 新进程组，OPEN-02 G1 验证） | ≤10s 退出码 0；stdout/日志含优雅关闭记录；所有端口（admin/代理/隧道）退出后不可连且可立即被外部绑定；最后一次成功的配置/实例 PATCH、审计、日志在重启后仍在（日志/审计含退出前最后事件） |
| 强制杀（R-08.3、R-98.3、R-09.1） | `TerminateProcess` 服务端（模拟崩溃，不发信号）；在每次成功 API 返回后立即杀：循环 10–20 次（PATCH 交替值、创建/启动/停止、失败计数）→ 重启同一 dataDir | 重启正常启动（无需人工修复）；`server.json`/`instances.json`/`bans.json` 可解析且为最后一次成功写入值；已确认写入不丢（bans 失败计数、审计事件、配置）；最多丢失未落盘异步指标/日志尾部；SQLite 可打开不损坏（WAL 恢复） |
| 数据目录不可写/坏路径（R-09.3、R-04.4、R-96.2） | 启动前：`dataDir` 路径指向一个普通文件（或 ACL 拒绝写）；或 `server.json`/`instances.json` 写非法 JSON；或配置的证书文件缺失/损坏/不配对；或 `tls/self-signed.*` 损坏 | 进程**退出码 1** 且 stderr/日志有明确错误（点名字段/路径/原因）；不静默改用默认值或用错误证书运行；修复后启动成功、数据仍在（参数/用法错误退出码 2，配置/证书/绑定失败退出码 1，见 config.md §2.1） |
| 运行中损坏非 bans 配置（R-96.1） | 运行中把 `instances.json` 覆写为非法 JSON；随后经 API PATCH 实例 | 进程不崩溃、`GET /api/instances` 仍返回内存有效配置；API 后续成功修改并以合法 JSON 覆盖文件；无需重启 |
| 运行中 `bans.json` 异常 | 见 §8.2 | 进程存活、状态保留/按契约清空 |
| 指标存储故障（R-107.3、R-110.1） | 运行中把 `<dataDir>/metrics/metrics.db` 设为不可写（ACL 拒绝写/只读）或把 `<dataDir>/metrics` 目录替换为同名文件（若句柄允许）→ 等 1–2 个写周期 → 恢复 | 代理请求 200、管理 API/快照可用；`storage.writeFailures` 或日志 error 增加、队列不无限阻塞；恢复后新周期写入成功（`written` 增长、`writeFailures` 停增）；不崩溃 |
| 日志存储故障（R-113 持久化失败） | 运行中把 `<dataDir>/logs/server.log` 设为不可写（ACL/只读）或把 `<dataDir>/logs` 目录替换为同名文件（若句柄允许）→ 触发日志 → 恢复 | 服务不崩溃、stderr 报错；代理/管理 API 正常；恢复后日志继续写入；`GET /api/logs` 可用（内存环形缓冲 20,000 条；日志文件不可用时默认返回 200 `items:[]` 或内存中已有条目，按 api-contract §4.9 默认非 500） |
| 审计存储故障（R-123） | 运行中使 `<dataDir>/audit/audit.jsonl` 追加写失败（ACL 拒绝写/只读；或目录被替换，若常驻 File 句柄允许）；随后尝试登录、PATCH 配置、创建实例 | 失败操作返回 500 `INTERNAL_ERROR` 且不宣称成功：登录先写审计后建会话 → 不签发 `Set-Cookie`/不返回 200/不建会话；配置/实例按 architecture §6.5 不回滚已执行变更但绝不返回 2xx；bans 计数/封禁仍按 Guard 已写文件生效（若登录路径走到 Guard），日志记录审计失败；恢复存储后操作成功并落审计。若 Windows 上常驻句柄导致无法注入，改用 ACL 拒绝写并在报告记录实际方法（OPEN-10） |
| 指标禁用/恢复（R-110.2–110.3） | PATCH `metricsEnabled=false` 持续 3 个原周期，期间完成 1 次代理请求；改回 true；再 1 次请求 | 禁用 ≤2s 后快照 `enabled:false`、`metric_samples` 最大 `ts` 不增、历史不新增；代理与管理正常；恢复 ≤2s 后重新采样落库；`http.requests` 停用前 N → 启用首周期仍 N（停用期间不采集、不归零）→ 再请求后下周期 N+1 |
| 重启恢复与客户端（R-46） | 见 §8.4 | 见 §8.4 |
| 日志/审计保留清理（启动时+每小时） | 停服务端；在 `<dataDir>/logs/` 放置 mtime 早于 `now − logRetentionDays` 的轮转文件 `server.log.1` 等（当前 `server.log` 也放旧内容作对照）；在 `<dataDir>/audit/audit.jsonl` 追加一条 `ts=now−2d` 的旧事件（`auditRetentionDays=1` 时过期）与一条新事件 → 启动（或等小时任务） | 旧轮转日志被删、当前活动文件不因保留策略删除；旧审计事件从内存与文件移除（文件原子重写，新事件保留、id 连续无需回退）；查询一致、业务正常（OPEN-10 在 G1 固化 helper） |
| 指标保留清理（写线程每小时） | 停服务端；`metricsRetentionDays=1`；直连 SQLite 向四表插入 `ts=now−2d` 旧行与 `ts=now` 新行 → 启动并等写周期 | 首周期若触发清理：旧行删除、新行保留、四表一致；若首周期不触发（实现每小时首轮才清理）→ 记录为 `CONDITIONAL(时间)` 并按 OPEN-10 由 SE/PM 确认以单测+评审闭环或在报告中注明未在 E2E 窗口实测 |

> Windows 注入注意：架构规定审计以常驻 `File` 追加写、日志 writer 持文件、SQLite 持 DB/WAL 句柄，目录被打开时可能无法重命名/替换；首选 **ACL 拒绝写**（`icacls <文件> /deny "<用户>:(W)"`，测试结束用 `/remove:d` 恢复）或文件只读属性；目录→同名文件仅在句柄允许时使用。TSE 在 G1 阶段写出 `deny_write(path)`/`allow_write(path)` helper 并验证对三类存储均生效，结论写入 `tests/common/README` 与 OPEN-10，qa-auth 直接复用。

### 8.11 性能与容量基线（TC-K01；R-137，P2）

- **前置**：release 构建的 `httpx-server`/`httpx-client`（`scripts\cargo.ps1 build --release --locked`；记录 profile/构建命令与二进制 SHA-256）；验收机空闲（记录背景 CPU/内存、电源模式、Windows 版本、CPU 型号/核数/内存）；loopback；单实例单客户端（`maxConcurrentRequests` 默认 1024、`compressionLevel` 默认 12）；Mock Target 最小回显端点（1 KiB 固定体，预生成、不逐请求分配随机数）；客户端直连（不经中继以免引入测试中继瓶颈）；压测脚本 `node tests/perf/baseline.mjs`（Node 24 内置模块；Windows PowerShell 5.1 直接调用 `node.exe`）。
- **预热**：顺序 100 个 1 KiB 请求（不计入结果）。
- **S1 并发吞吐/延迟**：50 并发（50 个独立连接或按实现限制的连接复用模型，报告注明）持续 15s，每请求 1 KiB 往返；统计 total/success/error(超时/连接重置/非 200)/5xx、p50/p95/p99、吞吐 req/s、期间/结束 RSS；记录 15s 内完成请求总数与错误样本首条。
- **S2 顺序延迟**：200 次顺序 1 KiB GET；成功率 100%；p50/p95。
- **S3 大 Body**：8 MiB 上传+回显（`/hash`）一次耗时；8 MiB 下载（`/bytes?n=8388608`）一次耗时；分别与"上传+回显+下载合计"记录，对照参考 `<20s`。
- **S4 SSE 附加延迟**：目标按固定间隔产出 30 个带唯一 id 的事件（如间隔 100ms）；控制端口 `/emits` 记录每个事件 `monotonic_ns` 写出时刻；测试端记录每个事件 `monotonic_ns` 到达时刻（同机时钟）；每事件 `附加延迟 = 到达 - 写出`，报告 p50/p95/max；对照参考 `<200ms`。另记首事件（相对请求发出/目标写出）供 TC-E10 使用（其判据 ≤1s）。
- **报告**：`artifacts/<run>/perf/report.json` + `report.md`：环境、构建指纹、场景参数、total/success/fail、p50/p95/p99、吞吐、bytes、SSE 附加延迟、RSS 起点/峰值/终点、原始样本 CSV 路径。结论按 AC-137.1–137.2：成功率 100% 且无 5xx/连接错误、无 OOM/崩溃/数据损坏为必须；数值参考目标未达标注"未达标（参考项）"并给瓶颈分析与对功能验收的影响，不单独判首版失败。
- **注意**：压测对客户端/服务端/目标的日志量会显著增加（`info` 访问日志逐请求）；保持默认 `logLevel=info` 记录第一轮；如日志成为瓶颈可另跑 `logLevel=warn` 对照并同时报告两轮（不得只报快的一轮）。

### 8.12 Java 差分 E2E（R-161 / JD-01…JD-05 / AC-161.1–AC-161.3；用户 2026-12-21 新增验收要求，M4/最终验收前强制门禁；实跑待 PM 另派）

> **依据与定位**：PM 2026-12-21 转达用户新增验收要求——「Rust 版本完成后，要再跑 E2E，并与原 Java 版本做对比」。SE 已落档：[`requirements.md`](./requirements.md) **v1.1** 按 §8 追加 **R-161（P0 · 首版/最终验收强制 · 用户已确认 2026-12-21）**，位于 **§9.1「验收补充 R-161（JD）· Java 基线差分 E2E」**（JD-01…JD-05、AC-161.1–161.3；**R-01…R-160 编号/语义/原矩阵不变**）；[`wbs-wave2.md`](./wbs-wave2.md) **v1.2** 新增 **`WP-TSE-JAVADIFF`**（owner tse；方案/骨架先行、真实执行待 Rust 可运行产品后 PM 另派）。本节为 TSE 落地的**方案、45 例可执行对比矩阵与脚本骨架**；**真实双栈执行**（构建/运行 Java 基线 + Rust 产品、采集逐项结果并填写报告）待 Rust 可运行产品二进制就绪后由 **PM 另派实跑任务** 完成，当前只落计划/矩阵/骨架/报告模板（不启动任何进程、不构建 Java、不写 `origin`，不得标通过/完成）。本门禁与 R-01…R-160/三签/Windows 本机 137 TC/Docker 补充证据并行，不替代它们。
>
> **口径与文件**：权威口径 `requirements.md v1.1 §9.1`；任务口径 `wbs-wave2.md v1.2 WP-TSE-JAVADIFF`；矩阵/判定器 `tests/acceptance/java_diff_e2e.py`（`--plan/--dry-run/--list-cases/--preflight/--self-test`；`--execute` 栈驱动在实跑任务实现）；报告模板 **`docs/reports/java-diff-e2e-report.md`**（TSE 定稿；最终可采用 `docs/acceptance-report.md` 独立章节 + 独立附件，须引用模板/结果 JSON，路径可追溯）；证据归档 **`docs/reviews/evidence/java-diff/<run-id>/`** 或 **`tests/artifacts/<run-id>/java-diff/`**（原始日志可在大产物目录，报告引用路径+SHA-256）；TSE 只维护 `test-plan.md`/`tests/acceptance/java_diff_e2e.py`/`tests/acceptance/README.md`/`docs/reports/` 模板，不改 SE 所有的 requirements/WBS。

#### 8.12-0 R-161 验收补充矩阵（唯一新增 R；不改变 §7 主矩阵与 check_matrix 统计）

> R-161 不在 §7 的 `| R-` 主矩阵表内追加行：§7 主矩阵/TC/主责统计保持不变（`matrix_rows=160`、`first_release_rows=144`、`ac_endpoints_ok=144/144`、`owners TSE 29 / qa-auth 70 / qa-proxy 61`、`tcs_defined=137 / tcs_referenced=136`）。**注意（t46 实测）**：SE 已在 `requirements.md` v1.1 追加 R-161（3 条 AC：AC-161.1–161.3），因此未改动的 `check_matrix.py` 输出中 requirements 侧统计变为 `requirements=161 first_release=145 priorities P0=63/P1=77/P2=5/L=16 ac_total=487`（比原 484 多 R-161 的 3 条 AC；`COVERAGE: OK` exit 0）；同时 `tests/acceptance/selftest.py::test_check_matrix` 仍断言 `acTotal=484`，导致当前 selftest 25 项中 1 项失败（`487 != 484`）。t46 inScope 仅 test-plan/java_diff_e2e.py/README/docs/reports，**未改 check_matrix.py 或 selftest.py**；已报 PM/SE，建议另派小修任务更新 selftest 期望（并决定是否把 R-161 纳入 check_matrix 专门校验，例如补充矩阵校验而不混入 R-01…R-160 追踪）。R-161 当前由本补充矩阵 + `java_diff_e2e.py` 维度映射/自检 + 实跑报告/门禁覆盖。

| R / JD 子项 | 优先级/阶段 | 验收口径（AC） | 测试/证据（JD-* 映射与产物） | 主责 | 说明 |
|---|---|---|---|---|---|
| **R-161** Java 基线差分 E2E | P0 · 首版/最终验收强制（唯一新增验收补充 R） | AC-161.1–AC-161.3 | JD-01…JD-05；`java_diff_e2e.py` 45 例（JD-M/P/S/H/B/SSE/CONC/ERR/MULTI）；报告 `docs/reports/java-diff-e2e-report.md`；证据 `docs/reviews/evidence/java-diff/<run-id>/` 或 `tests/artifacts/<run-id>/java-diff/` | TSE（SE 复核差异口径；PM 最终签署；实跑由 PM 另派） | 来源 requirements v1.1 §9.1；最终验收强制门禁；未实跑/未出报告不得宣布完成 |
| JD-01 | R-161 子项 | AC-161.3 | 只读复制 `origin` 到临时工作目录/`tests/artifacts/<run-id>/java-baseline` 构建/运行 Java；Gradle 缓存/keystore/日志/data/输出均临时目录或 artifacts；finally 清理并保留证据副本；origin 前后 git status/diff/HEAD + `origin_guard` CLEAN；Rust 独立新 dataDir/动态空闲端口；记录 OS/Java/Gradle/Node/Rust 版本、origin HEAD/副本 commit、Rust 二进制与 web/out SHA-256 | TSE | 运行级约束；`collect_run_metadata()`/报告 §1/§5/§6 |
| JD-02 | R-161 子项 | AC-161.1、AC-161.2 | JD-02 对比维度至少覆盖：方法/状态码、大小写头名/值、重复头、请求/响应体保真、空响应/HEAD/204/404、大请求/大响应（含压缩行为：解压后语义等价与大小/压缩差异）、SSE 顺序/时延/结束、并发、目标错误映射（拒绝/连接失败/响应头超时/中途断开）、多客户端连接/断开/重连；每维度固定输入、可重复、断言具体可观察量 | TSE | 45 例逐例映射 JD-02 维度 + R-161 + AC-161.1–161.2（脚本 `CATEGORY_JD_AC` 与 `--plan --json`） |
| JD-03 | R-161 子项 | AC-161.2 | 分级 `CONSISTENT` / `INTENTIONAL_DIFFERENCE`（仅批准候选集或经用户/SE+PM 书面追加；须实测差异真实存在 + 设计依据 R/K/§ + 实测证据；一致则 CONSISTENT；new-only 增强不得误报回归）/ `REGRESSION`（未列入允许集且未获书面认可一律按 REGRESSION）/ `NOT_RUN` / `BLOCKED(ENV)`（不计通过，最终门禁不接受除用户书面豁免并记录风险外）；新增其他有意差异须 SE 评估 + PM 书面记录，执行时不得临时放宽 | TSE（SE 复核） | `evaluate_case()` 判定器 + 自检；报告 §3/§4 |
| JD-04 | R-161 子项 | AC-161.1、AC-161.3 | 报告至少含：运行元数据与哈希、用例清单与 JD/R 映射、逐项对比表（用例 ID、维度、旧 Java 观察、Rust 观察、分级、差异说明/设计依据、证据路径+SHA-256）、所有差异解释、回归/阻塞项与决定、origin 未修改验证、残余风险与豁免（如有须用户书面）；证据归档可追溯 | TSE | 模板 `docs/reports/java-diff-e2e-report.md`（实跑填写；当前 NOT_RUN 模板，非通过证据） |
| JD-05 | R-161 子项 | AC-161.2 | **最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）**；未实跑、未出报告或含未关闭 REGRESSION/NOT_RUN/BLOCKED → 最终验收不得通过/不得宣布完成；豁免仅用户书面作出并记录风险，SE/TSE/PM 不得自行豁免 | TSE/SE/PM | 见 §6.1 G4、§6.2 DoD、§11 P5 |

#### 8.12-1 核心原则（用户 5 点要求逐条落实）

| 要求 | 本计划/骨架落实 |
|---|---|
| ① Java 基线在只读复制的临时工作目录构建/运行，`origin` 保持干净；Rust 新版运行新目录 | `origin/` 永不写入：实跑任务把 `origin` 只读复制到临时目录（`%TEMP%/httpx-java-diff-<run>/java-origin` 或 `new/tests/artifacts/<run-id>/java-baseline/`，排除 `.git/.gradle/build`），只在**临时副本**内 `keytool` 生成测试 `keystore.jks`（alias `httpProxyCert`、storepass `changeit`）、写空 `ip-whitelist.txt`/显式 `compression-level.txt`、`GRADLE_USER_HOME=<temp>/gradle-home`、`gradle --no-daemon` 构建并运行 Java Server/Client（cwd=临时目录；`metrics.log`/`metrics/`/日志均在临时目录）；Rust 用 `new/` 的 release `httpx-server.exe`/`httpx-client.exe` + `tests/artifacts/<run-id>/java-diff/rust-data-*` 新 `dataDir`/动态端口；前后 `git status --porcelain`、`HEAD`、`git diff --stat`、`origin_guard.py` 核对未改；`finally` 清理进程树/临时副本/缓存（`--keep` 仅调试并提示手工清理）；骨架 `--preflight` 只读探测（不写任何东西） |
| ② 各自完整 Server+Client 对接同一类本地目标做黑盒 E2E；不要求跨版本互通 | Java 栈 = `java -jar <jar> server <httpsPort> <tcpPort>` + `java -jar <jar> client 127.0.0.1:<tcpPort> http 127.0.0.1:<targetPort>`（旧 v2 隧道；Server 启动等待首个 TCP 隧道连接）；Rust 栈 = `httpx-server`（管理 API 登录/创建/启动实例，target `127.0.0.1:<targetPort>`，客户端令牌显式）+ `httpx-client`（新 v3 HPX3）；目标统一为 `tests/fixtures/mock_target.py`（同一路由/确定性字节；每例前 reset/隔离）；两栈互不连接（v2↔v3 不互通是有意差异，R-145 非目标；不测跨版本组合） |
| ③ 可执行对比矩阵 | `tests/acceptance/java_diff_e2e.py` 内 `CASES`（**45 例**，`SCHEMA=httpx.java-diff-matrix.v1`，`REQUIREMENT_ID=R-161`）：方法、路径/查询/编码、状态码、大小写/普通/重复/hop-by-hop 头、请求/响应体（空体/HEAD/204/404/8MiB/gzip）、SSE 顺序/时延记录/增量/结束/中断、并发、目标错误/超时/中途断开、多客户端断连重连；每例声明 `driver`、请求、`compare`、`rust_expect`、`allowed_differences`，并映射 `R-161`、JD-01…JD-04、AC-161.1–161.2；`--plan`/`--dry-run`/`--list-cases` 输出完整可审矩阵，`evaluate_case()` 为可执行判定器（`--self-test` 207 检查） |
| ④ 输出逐项结果（一致/有意差异/回归）+ 原因 + 证据路径 | 每例 record：`requirement/id/category/jdRefs/acRefs/status(CONSISTENT/INTENTIONAL_DIFFERENCE/REGRESSION/NOT_RUN/BLOCKED(ENV))/reason/differences/rust_violations/java_facts/rust_facts/evidence`；报告 `docs/reports/java-diff-e2e-report.md` 逐项对比表 + `java-diff-results.json` + `java-diff-report.md` + `cases/<JD-id>-{java,rust}.json` + 日志（`java-build.log`/`java-server.log`/`java-client.log`/`rust-server.log`/`rust-client.log`/`transcript.log`）+ 元数据哈希 + `origin-before/after.txt`；证据路径+SHA-256；`NOT_RUN/BLOCKED(ENV)` 永不计 PASS |
| ⑤ 新增功能只作说明不作回归；先落方案/骨架，实跑另派；M4/最终验收强制；临时文件全清理 | 旧版不存在的管理前端/登录封禁/配置热加载/实例管理/指标历史/审计等列为 `INFO_ONLY` 并标注 new-only 码 `NEW_ADMIN_UI`/`NEW_LOGIN_BAN`/`NEW_CONFIG_HOT_RELOAD`/`NEW_METRICS_AUDIT`（9 项，不进入 compare、不误报回归）；多客户端/断连重连在 JD-MULTI 作有意改进对比（`NEW_MULTI_CLIENT`/`NEW_DISCONNECT_WAIT`）；骨架只提供 `--plan/--dry-run/--list-cases/--preflight/--self-test`（不启动栈、不标通过）；实跑由 PM 在 Rust 可运行产品就绪后另派；§6.1 G4/§6.2 DoD/§11 P5 已纳入强制门禁；清理要求见 1) 与实跑任务清单 |

#### 8.12-2 矩阵总览（45 例；完整定义以 `java_diff_e2e.py` 的 `CASES` 为准，`--list-cases --json` / `--plan --json-out` 导出）

| 组（例数） | 用例 ID | 覆盖内容（compare 维度要点） | 期望分级（候选；实测为准） |
|---|---|---|---|
| 方法 methods（6） | JD-M-01…05：GET `/ok`、POST `/echo`、PUT `/echo`、HEAD `/ok`、DELETE `/echo`；JD-M-06：TRACE（未知/非白名单方法） | 状态、回显 method/body 长度与 sha256、HEAD 无体、X-Target；未知方法新契约 405。**echo 类 JD-M-02 以稳定语义字段比较（status/echo_method/echo_body_len/echo_body_sha256/target_raw_target/echo_host_matches_target/resp_content_type_value）；raw response `body_sha256`/`body_len` 仅记录证据、不复比（见下方 echo oracle 注记）** | 01–04 一致为期望（02 按稳定语义 oracle 判 CONSISTENT，不比较 raw `body_sha256`；见注记）；05 允许 `OLD_METHOD_REJECTION`（旧不支持时）；06 允许 `OLD_METHOD_REJECTION`（旧抛错/断连 → 新 405） |
| 路径/查询/编码 path（5） | JD-P-01 `/echo/a/b?x=1&y=two`；02 `/echo/a%2Fb?q=%E4%B8%AD%E6%96%87`；03 `/echo/dot/a/../b//c?empty=`；04 `/echo/a%20b?q=a+b`；05 `/echo?q=%26%3D%25&raw=%2f%2F` | 目标侧 `rawTarget`（逐字符保真）、状态；Rust 期望保留原始 `%xx`、点段、`//`、空 query | 01 一致；02–05 允许 `OLD_PATH_DECODING`（旧 `getRequestURI().getPath()` 解码/归一 → 新 raw 保真，R-67 有意改进） |
| 状态码 status（5） | JD-S-01 `/status/201`；02 `/204`；03 未知路由 404 JSON；04 `/status/500` 透传；05 `/redirect?to=/ok`（302，不跟随） | 状态、body len/sha256、Location | 一致（201/204/404/500/302 与体） |
| 头 headers（7） | JD-H-01 普通请求头（X-JD-Test、User-Agent）；02 重复请求头 X-Dup×2；03 `/cookies` 两条 Set-Cookie；04 `/hop` hop-by-hop 过滤；05 伪造 Host 被目标侧重建；**06 `X-MiXeD-Case: VaLuE` 大小写头名/值不区分大小写查得同值**；**07 `/cookies` 响应头名大小写不敏感查询与值保真（X-Resp/Content-Type）** | 目标观察到头部值/重复值、Set-Cookie 列表、X-Keep 保留与 X-Remove/Connection 移除、echo_host_matches_target；大小写头名/值与响应头值 | 01/02/03/05/06/07 一致为期望；04 允许 `OLD_HEADER_POLICY`（旧固定过滤 → 新按 Connection 逐项过滤，R-70/R-71；Rust 期望 X-Keep=keep、X-Remove/Connection 均不存在） |
| 请求/响应体 bodies（7） | JD-B-01 `/empty200` 空 200；02 POST `/echo` 空请求体（历史输入 `/echo?case=jd-b-03`，保持不改名）；03 `/status/404` 自定义文本体；04 `/bytes?n=8388608&seed=20261221` 8MiB 响应；05 POST `/echo` 8MiB 请求体；06 `/gzip`（Content-Encoding + 原始字节 + **解压后语义等价 decoded_body_sha256**）；07 `/ok` 普通体仅一份 | 状态、body len/sha256、echo_body_len/sha256、content_encoding、decoded_body_sha256；HEAD/空体/204 无体；隧道 zstd 内部实现仅记录耗时/大小差异。**echo 类 JD-B-02/B-05 以稳定语义字段比较（status/echo_method/echo_body_len/echo_body_sha256/target_raw_target/echo_host_matches_target/resp_content_type_value）；raw response `body_sha256`/`body_len` 仅记录证据、不复比（见下方 echo oracle 注记）；B-01/03/04/06/07 确定性非 echo 端点仍严格比较 raw `body_sha256`** | 全部一致为期望（02/05 按稳定语义 oracle 判 CONSISTENT；见注记）；8MiB 例 `read_timeout` 180–240s；gzip 保留 Content-Encoding/原始字节且解压后语义等价 |
| SSE（5） | JD-SSE-01 `/sse?events=5&gapMs=80`（顺序/时延/增量到达/正常结束）；02 `/sse/mixedcase` `Text/Event-Stream`；03 `/sse/abort` 目标中断；04 `/sse/infinite` 流式观察 + 客户端中断；05 `/sse?events=0` 零事件 | events 列表/数量/顺序、`clean_end`、`incremental_delivery`、每事件到达时间戳（ms，记录/阈值参考）、中断前事件数/中断标志 | 01/05 一致；02 允许 `OLD_SSE_CONTENT_TYPE_CASE`（旧大小写敏感 → 新 R-75 大小写不敏感及时流式）；03 允许 `OLD_SSE_ABORT_SEMANTICS`（Rust 期望 2 事件后中断传播）；04 流式观察同理（如实测中断表现有差异按 `OLD_SSE_ABORT_SEMANTICS` 评审） |
| 并发 concurrency（2） | JD-CONC-01 12 并发 GET `/ok`；02 8 并发 `/slow?ms=120&id=…`（不同查询） | 全部 200、全部体正确、不同响应体数量；每请求状态/体/错误/耗时记录 | 一致（两栈均应正确并发，无串包/截断） |
| 目标错误/超时映射 target-errors（5） | JD-ERR-01 `/close-before-headers`；02 `/malformed`；03 指向未监听端口（连接被拒）；04 `/slow?ms=8000` 超过 Rust 目标超时（示例 `rust_target_timeout_ms=1500`，实跑按契约配置）；**05 `/close-mid-body` 响应中途断开** | 代理入口返回状态；Rust 期望：连接/读失败 502、超时 504（R-82/api-contract 错误信封）；旧 Java 通常 500 空体 | 均允许 `OLD_ERROR_MAPPING_500`（旧 500 空体 → 新 502/504，有意差异）；Rust 未达 502/504 或中断传播不符契约即 REGRESSION（ERR-05 若已开始流式下发则以中断传播为准，实跑须按契约/SE 评审） |
| 多客户端/断连重连 multi-client（3） | JD-MULTI-01 两个客户端同时在线并均能服务；02 全部客户端断开 → 请求 503 等待 → 新客户端接入恢复；03 杀掉活动客户端 → 新客户端接管恢复 | 并发两客户端/请求成功、断连后状态（新 503 `NO_CLIENT_CONNECTED`）、实例保持 running、重连恢复、代理恢复 200 | 均允许 `NEW_MULTI_CLIENT` / `NEW_DISCONNECT_WAIT`（旧单客户端/断连不可用 → 新多客户端、实例不退出并等待，R-57/R-62/R-63/R-64 有意改进）；Rust 未恢复即 REGRESSION |
| **合计 45 例** | JD-M 6 + JD-P 5 + JD-S 5 + JD-H 7 + JD-B 7 + JD-SSE 5 + JD-CONC 2 + JD-ERR 5 + JD-MULTI 3 = **45** | 维度映射：R-161；JD-01/JD-02/JD-03/JD-04；AC-161.1–AC-161.2（JD-01/JD-05/AC-161.3 为运行级，见 §8.12-0） | 候选差异码仅列于 §8.12-3；未列入且未获书面认可的偏差一律 REGRESSION |

> **echo 类 oracle 口径（SE t106 裁定，2026-12-21；矩阵修订 `r161-echo-oracle-plan-a-20261221`，方案 A）**：仅 **JD-M-02、JD-B-02、JD-B-05** 三例（`/echo` 回显且旧 compare 含 raw response `body_sha256`）按方案 A 修正：三例 compare 统一为 `status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value`，移除 raw 整包 `body_sha256` 比较；保留既有 `rust_expect` 并补强稳定期望（`echo_method="POST"`、`target_raw_target` 分别为 `/echo?case=jd-m-02` / `/echo?case=jd-b-03`（历史输入保持）/ `/echo?case=jd-b-05`、`echo_host_matches_target=true`、`resp_content_type_value="application/json"`，并加固定输入 `echo_body_sha256` 绝对值；B-05 补 `echo_method`）。`raw body_len/body_sha256/body_preview` 仍保存在观察证据/诊断中，仅不参与这三例规范分级。原因：mock `/echo` 的 `record_request()` 回显 JSON 包含每请求变化的 `tsMono` 与到达目标的 headers（Java HttpClient 默认附 `Connection: Upgrade, HTTP2-Settings`/`HTTP2-Settings`/`User-Agent: Java-http-client/...` 等，Rust 仅转发入站实际头），两侧整包 raw JSON 哈希必不可能相等；SE t106 独立裁定（[`java-diff-echo-oracle-se-ruling.md`](reviews/java-diff-echo-oracle-se-ruling.md)，SHA-256 `8818419d2630546b897830b98091d568750295f7f0425ce32e073b9bd0bf8cdc`）确认属 oracle/矩阵比较口径误用、**不是 Rust 产品回归**；旧 t105 在旧矩阵下判 REGRESSION 为忠实执行、旧产物保留不改写。修正矩阵并经新预跑后三例规范分类为 **CONSISTENT**（非 INTENTIONAL_DIFFERENCE，不进入允许差异集）。**其余 42 例 compare/rust_expect/allowed 全部不变**：10 个确定性非 echo 端点（JD-M-01、JD-S-01/S-03/S-04/S-05、JD-B-01/B-03/B-04/B-06/B-07）仍严格比较 raw `body_sha256`（13 例→10 例）；其余 11 个 echo 用例本来就不比较 raw 哈希、不动；`ALLOWED_DIFFERENCES` 仍 **8 项**、不新增；`evaluate_case()` 判定逻辑、R-161/JD-02/JD-03/JD-05、requirements/wbs、§8.12-3 允许差异表均不改。自检新增 echo 三例语义 compare/稳定 rust_expect、10 个确定性 raw 哈希保留、ALLOWED_DIFFERENCES=8、t105 保存 facts 离线重评 CONSISTENT、篡改/缺失 facts 仍 REGRESSION 等强制断言。

#### 8.12-3 批准的有意差异候选集（requirements v1.1 §9.1 JD-03；SE 裁定 2026-12-21）

> 以下仅为**允许**为 `INTENTIONAL_DIFFERENCE` 的**候选集**：**须实测确认差异真实存在并附设计依据（R/K/§）+ 实测证据**；若实测一致则记 `CONSISTENT`；若新行为违反既定 R（非允许项）仍为 `REGRESSION`；新增其他有意差异须先经 **SE 评估 + PM 书面记录**加入批准集并更新矩阵/差异码，**不得执行时临时放宽**。

| 差异码 | 原因/设计依据（以新契约为准） | 候选用例（实测为准） |
|---|---|---|
| `OLD_ERROR_MAPPING_500` | 旧 Java 目标失败统一 500 空体 → Rust 按 R-82/api-contract：连接/读失败 502、超时 504（`TARGET_ERROR`/`TARGET_TIMEOUT` 错误信封） | JD-ERR-01…05 |
| `OLD_METHOD_REJECTION` | 旧 Java 未知/非白名单方法抛错或无 HTTP 响应 → Rust 按 R-68/K-03 返回 405 | JD-M-05（旧不支持 DELETE 时）、JD-M-06 |
| `OLD_PATH_DECODING` | 旧 Java 用 `getRequestURI().getPath()` 解码/归一路径 → Rust 按 R-67 保留 raw target（`%xx`、点段、`//`、空 query） | JD-P-02…05 |
| `OLD_HEADER_POLICY` | 旧 Java 固定头过滤列表 → Rust 按 R-70/R-71 过滤 Connection 逐项 hop-by-hop 头并保留端到端头 | JD-H-04 |
| `OLD_SSE_CONTENT_TYPE_CASE` | 旧 Java SSE 判定对 Content-Type 大小写敏感 → Rust 按 R-75 大小写不敏感并逐事件 flush | JD-SSE-02 |
| `OLD_SSE_ABORT_SEMANTICS` | 旧 Java 对 SSE 中断/取消传播与收尾语义不同 → Rust 按 R-77/R-78 传播中断 | JD-SSE-03（04 如实测有差异） |
| `NEW_MULTI_CLIENT` | 旧 Java 单隧道单客户端 → Rust 多客户端连接与分发（R-57/R-62） | JD-MULTI-01 |
| `NEW_DISCONNECT_WAIT` | 旧 Java 客户端断连后不可用/不自动恢复 → Rust 实例不退出、503 等待新客户端并在接入后恢复（R-62/R-63/R-64） | JD-MULTI-02、03 |

**new-only 增强码（旧版不存在；只作说明、不作回归，不进入 compare、不得误报为回归）**：

| new-only 码 | 内容 | 处置 |
|---|---|---|
| `NEW_ADMIN_UI` | 管理前端（Next.js 总览/实例/配置/指标/日志/审计/封禁页面）与实例管理 API | `INFO_ONLY`；只说明，不比较，不作回归 |
| `NEW_LOGIN_BAN` | 公网 HTTPS 管理入口/登录/会话/CSRF/401/429、按 IP 递增封禁与 bans.json 持久化/热加载 | `INFO_ONLY`；只说明，不比较，不作回归 |
| `NEW_CONFIG_HOT_RELOAD` | 服务端 15 可写+4 只读配置全量可管/热生效/重启语义、实例运行中热字段可改 | `INFO_ONLY`；只说明，不比较，不作回归 |
| `NEW_METRICS_AUDIT` | 指标快照/totals/gaugePeaks/直方图/SQLite 历史趋势、日志/审计查询/页面/脱敏/保留 | `INFO_ONLY`；只说明，不比较，不作回归 |

> 未列入上表且未获用户/SE+PM 书面认可的偏差一律 `REGRESSION`（交 SE/PM 评审）。`allowed_differences` 存在但两边实际一致 → 记 `CONSISTENT`；所有差异必须有解释与证据，不得只给结论。

#### 8.12-4 结果分级与门禁判定

- `CONSISTENT`：`compare` 全部维度 java==rust 且 Rust 满足 `rust_expect`；`INTENTIONAL_DIFFERENCE`：有差异、差异属于该例 `allowed_differences`（JD-03 批准候选集）且 Rust 满足 `rust_expect`（记录差异码+设计依据+实测证据）；`REGRESSION`：Rust 未满足 `rust_expect`、缺少比较事实、或出现未允许差异（或违反既定 R）；`NOT_RUN`/`BLOCKED(ENV)`：未执行/环境缺失（Java 基线无法构建/启动、Rust 可运行产品未就绪等；**永不计 PASS**，须报 PM/SE）。
- 退出码（实跑任务实现并遵守）：`0` 全部 CONSISTENT/INTENTIONAL_DIFFERENCE；`1` 任一 REGRESSION；`2` 存在 NOT_RUN/BLOCKED(ENV)（含骨架态/产品未就绪）。最终验收（G4/M4）要求 **REGRESSION=0 且 NOT_RUN/BLOCKED=0**（除用户书面豁免并记录风险外）——报告/结果 JSON 归档并在 `docs/acceptance-report.md` 与三签材料引用；差分门禁未过不得宣称最终通过或完成。
- 范围声明：行为期望来自 `requirements.md` v1.1、J/K/R 与 t2 契约（R-67/R-68/R-70/R-71/R-72/R-75/R-77/R-78/R-82/R-145 等）；**不改变 R-01…R-160 主矩阵/137 TC/check_matrix 统计**。Java 基线仅作黑盒对照（不以其 500、trust-all、单客户端等旧行为为 oracle 误判新实现）。
- **echo 类 oracle 口径（SE t106 裁定，2026-12-21）**：见 §8.12-2 注记。仅 JD-M-02/JD-B-02/JD-B-05 三例使用稳定语义 compare（不含 raw `body_sha256`），三例 `raw body_len/body_sha256/body_preview` 仅作观察证据/诊断、不参与分级；10 个确定性非 echo 端点 raw `body_sha256` 仍严格比较；`ALLOWED_DIFFERENCES` 仍 8 项、不新增；`evaluate_case()` 与 R-161/JD-02/JD-03/JD-05 语义不变；旧 t105 结果保留不改写，新预跑/最终阶段 C 按修订矩阵执行。

#### 8.12-5 `INFO_ONLY`（旧版不存在的新功能：只说明、不作回归，不进入 compare）

管理前端（Next.js 总览/实例/配置/指标/日志/审计/封禁页面；`NEW_ADMIN_UI`）；公网 HTTPS 管理入口与登录/会话/CSRF/401/429 提示（`NEW_LOGIN_BAN`）；按来源 IP 递增封禁与 `bans.json` 原子持久化/热加载（`NEW_LOGIN_BAN`）；服务端 15 可写+4 只读配置项与热/重启语义、实例热字段可改（`NEW_CONFIG_HOT_RELOAD`）；实例管理 API/自动恢复/令牌轮换（`NEW_ADMIN_UI`）；指标快照/totals/gaugePeaks/直方图/SQLite 历史趋势（`NEW_METRICS_AUDIT`）；日志/审计查询/页面/脱敏/保留（`NEW_METRICS_AUDIT`）；多客户端细粒度指标（多客户端/断连重连仅在 JD-MULTI 作有意改进对比）；旧 Java v2 互通/旧配置迁移（R-145 非目标：不同版本不互通，各栈只与自身版本配对）。完整 9 项见脚本 `INFO_ONLY`。

#### 8.12-6 入口、产物与实跑任务清单（骨架已落地；实跑另派）

- 已落地（离线，`D:\proxy\new`）：`python tests\acceptance\java_diff_e2e.py --self-test`（矩阵完整性 + R-161/JD/AC 映射 + 分类器判定 + 元数据/门禁自检；当前 `JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=207 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=False`，exit 0）；`--plan`（别名 `--dry-run`）`[--run-id …] [--json-out …]`（计划+矩阵摘要+R-161/JD 覆盖+批准差异集+元数据/哈希+只读预检，exit 0）；`--list-cases [--json]`；`--preflight`（只读探测 java/keytool/gradle/JAVA_HOME/`origin` 副本工具/`httpx-server`/`httpx-client`/MockTarget；骨架态 `executor_available=false`、`ready=false` → exit 2，**不假称可实跑**）。
- 产物/证据布局：报告模板 **`docs/reports/java-diff-e2e-report.md`**（实跑填写；可换 `docs/acceptance-report.md` 独立章节+附件但须引用模板/结果 JSON）；工作证据 `tests/artifacts/<run-id>/java-diff/{java-diff-results.json, plan.json, transcript.log, java-build.log, java-server.log, java-client.log, rust-server.log, rust-client.log, cases/<JD-id>-java.json, cases/<JD-id>-rust.json, origin-before.txt, origin-after.txt}`；最终归档 `docs/reviews/evidence/java-diff/<run-id>/`（或保留在 `tests/artifacts/<run-id>/java-diff/`，报告引用路径+SHA-256）。Java 临时副本在 `%TEMP%/httpx-java-diff-<run>/` 或 `tests/artifacts/<run-id>/java-baseline/`，默认全部删除（`--keep` 仅调试并记录手工清理）。
- 元数据/哈希（`collect_run_metadata()` 骨架已实现只读采集；实跑任务补齐执行时值）：origin HEAD/status/diff、Java 副本内 `git rev-parse HEAD`（副本源 commit）、Rust 二进制 SHA-256、`web/out` 文件数/字节数/聚合 SHA-256、环境版本（OS/Java/Gradle/Node/npm/Rust/Python）——写入报告 §1 与 `plan.json`/结果 JSON；AC-161.3 的 origin 未改验证（git status/diff/HEAD + `origin_guard` 前后）随报告一起归档。
- 实跑任务待办（PM 在 Rust 可运行产品就绪后另派）：实现 `--execute` 与 drivers（`http` 30、`http_parallel` 2、`sse` 5、`target_error` 5、`multi_client` 3）；Java 临时副本复制/keytool/隔离 Gradle 构建/启动与优雅关闭；Rust 栈启动（`start_server`/AdminApi/`start_client`）与目标超时配置；SSE 流式读取（逐事件到达顺序/时间戳/结束/中断）、8MiB/并发/超时/中途断开；结果与证据落盘并按模板出报告；`run_profile`/最终验收接入；实跑前确认 SE 落档（requirements v1.1 §9.1 / WBS v1.2）与 `origin` 干净；实跑后由 TSE 出报告、SE 复核 `INTENTIONAL_DIFFERENCE` 是否在 JD-03 允许集/追加认可、PM 在最终签署前核对无 REGRESSION/无 NOT_RUN/BLOCKED。
- **当前状态（2026-12-21，t46）**：仅方案/矩阵/骨架/报告模板落地；**未执行实跑**（未复制/构建 Java、未启动 JVM/Rust 栈或容器、未写 `origin`、`javaCopy.commit=null`）；`--preflight` 只读探测到 java/keytool/gradle 可用且 `target/release/httpx-{server,client}.exe` 文件存在（可能为 WP-00 桩，产品就绪由实跑任务/PM 确认）；不得标通过/完成。

- **最终 RC 正式执行结果（2026-12-21，t112；覆盖上方 t46 “未实跑/骨架”历史状态）**：最终 RC（release server `c280bff6…`、client `7a05a699…`、web/out `d6ca7513…`，与 TSE t111 冻结 39 项一致）上以修订矩阵 `r161-echo-oracle-plan-a-20261221` 正式重跑 **45/45**（run-id `final-20261221-1648-t112`，356.3s，exit0，`preliminary=false/notFinal=false/isFinal=true`）：**CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0**；11 项均既有批准差异码且 rust_expect 满足；origin before/after CLEAN、自有进程清理完成。正式报告见 `docs/reports/java-diff-e2e-report.md`（TSE 签 2 passed；SE 独立复核与 PM JD-05 最终门禁签署 pending，本状态不宣称最终验收）；证据 `docs/reviews/evidence/java-diff/final-20261221-1648-t112/`。R-161/JD/允许差异（仍 8 项）/evaluate_case/§8.12-3 定义未变。
- **R2 最终 RC（C1 修复后）正式重跑结果（2026-12-22，t151；取代 t112 旧 RC 结果）**：R2（release server `6578fa3a…` 10,036,736B、client `bfea9af0…` 5,807,104B（C1 修复后新 client）、web/out 65 files/1,087,962B/aggregate `d6ca7513…`；TSE t147 冻结 R2 身份）上以未改的修订矩阵 `r161-echo-oracle-plan-a-20261221`、未改 runner `java_diff_runner.py`（73,053B/`26914db8…`）与旧 Java baseline 临时副本正式重跑 **45/45**（run-id `final-20261222-r2-0410-tse2`，04:07:07–04:13:34，387.0s，exit0，`preliminary=false/notFinal=false/isFinal=true/formalE2EExecuted=true`）：**CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0**；11 项均既有批准差异码（实际引用 6 个码：OLD_METHOD_REJECTION×1、OLD_HEADER_POLICY×1、OLD_SSE_ABORT_SEMANTICS×1、OLD_ERROR_MAPPING_500×5、NEW_MULTI_CLIENT×1、NEW_DISCONNECT_WAIT×2）且 rust_expect 全满足（rust_violations=[]、missing_facts=[]）；10 个严格 raw `body_sha256` 例双侧相等；echo 三例按 SE t106 方案 A 7 字段 CONSISTENT；逐例分类与旧 t112（旧 RC）一致（0 状态变化、0 回归）；origin before/after/final CLEAN、cleanupRecords 186 全 rc=0、tasklist_related_images_at_end=[]。正式报告见 `docs/reports/java-diff-e2e-report.md`（R2 版 45,629B / `634aafd63af6daa4f41ff171776bc4a5e8e596dde9a1dc3ec1dec88d828f7707`；TSE 签 2 passed；SE 独立复核 t152 待派 / PM JD-05 最终门禁签署 pending，本状态不宣称最终验收）；证据 `docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/`、完整 artifacts `tests/artifacts/final-20261222-r2-0410-tse2/java-diff/`。R-161/JD/允许差异（仍 8 项）/evaluate_case/§8.12-3 定义未变；矩阵脚本 `java_diff_e2e.py` 72,024B/`8ff3f075…`、runner 73,053B/`26914db8…`、SE 裁定 `8818419d…` 均未改；旧 t112 旧 RC 报告快照已保存于新证据 `formal-report-snapshot-pre-r2.md`（43,523B/`6ad287c8a2b2fdd692c2b059d42786ed083d1a94895a120029f4c1c8a1e4a8f0`）；旧证据 t104–t112 保留不改写（manifest bad=0）。旧 t112 结果（旧 RC `c280bff6…`/`7a05a699…`）已过期、历史保留不改写。旧 t141 未执行（已停用）。
- **t125 CR 交叉引用（2026-12-21，依据 SE t123 技术裁定）**：R-82/R-84/TC-E17/TC-E19/TC-E20 的热字段断连重连与 TCP/TLS 阶段边界语义见 §4.7 与 §8.6（t125 修订）；这些条目不属于 §8.12 R-161 Java 差分 45 例/JD/允许差异定义，§8.12 的 45 例矩阵、允许差异 8 项与 R-161 判定保持不变。


## 9. 自动化测试入口规划（Rust 与 Next.js 落地后可执行；对齐 architecture §13.3 与 WBS）

### 9.1 唯一适配点：`new/tests/common/config.py` 环境变量

| 变量 | 默认值（t2 契约已固定） | 用途 |
|---|---|---|
| `HTTPX_SERVER_BIN` | `<new>/target/release/httpx-server.exe` | 被测服务端真实二进制（`scripts\cargo.ps1 build --release --locked` 产出） |
| `HTTPX_CLIENT_BIN` | `<new>/target/release/httpx-client.exe` | 被测客户端真实二进制 |
| `HTTPX_WEB_OUT` | `<new>/web/out` | Next.js 静态导出目录（默认 `staticDir=./web/out` 相对 cwd；测试显式传绝对路径更稳） |
| `HTTPX_ARTIFACTS_DIR` | `<new>/tests/artifacts/<runId>` | 证据输出根 |
| `HTTPX_KEEP_ARTIFACTS` | `0`（失败必留；`1` 全留） | 通过用例是否保留 dataDir 快照 |
| `HTTPX_RUN_BAN_LONG` | `0`（runner `--run-ban-long` 开启） | 是否执行真实等待 60s 的封禁到期用例（标签 `ban_long`） |
| `HTTPX_GRACEFUL_SIGNAL` | `console_ctrl`（G1 验证后定稿，OPEN-02） | 优雅退出/Ctrl+C 注入方式 |
| `HTTPX_UI_CHANNEL` | `msedge`（或 `chromium`，按 Playwright 配置） | Playwright 浏览器通道；用已装 Edge 可免下载 |
| `HTTPX_DEFAULT_ADMIN_PORT` | `9443` | 仅默认视图/零配置用例使用（不带 `--admin-port`）；运行前由 preflight 确认空闲 |
| `HTTPX_REPO_ROOT` | 由 `config.py` 位置推导（`tests/common/config.py` 的上两级 = `new/`） | 定位二进制、静态目录、`scripts\cargo.ps1` |
| 进程环境 | 清除 `HTTP_PROXY/HTTPS_PROXY/ALL_PROXY/NO_PROXY`；仅专门用例注入 `HTTPPROXY_DATA_DIR`/`HTTPPROXY_TUNNEL_TOKEN` | 防宿主机代理/VPN 干扰；隔离环境变量用例 |
| `HTTPX_DOCKER_BIN` | 空（自动查找：PATH → 典型安装路径） | 可选 Docker CLI 位置（`docker_env.probe_docker`） |
| `HTTPX_ORIGIN_DIR` | `D:\proxy\origin` | origin 只读校验目标（`origin_guard.py`） |

> 默认值取自 architecture §4/§13.3 与 config.md §2.1；若实现期路径变化只改 `config.py`/环境变量，不改用例断言。

### 9.2 入口命令总表（在 `D:\proxy\new` 下、Windows PowerShell 5.1 执行）

| 入口 | 命令（示例） | 覆盖范围 | 执行/负责 | 何时运行 |
|---|---|---|---|---|
| Rust 单测/集成 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace --locked` | L1/L2：封禁状态机（`ManualClock`）、CIDR、配置校验、HPX3 编解码/边界/长度炸弹、头策略、路径规范化、指标聚合/分桶、bans 编解码、TLS 助手、客户端 CLI/退避/退出码 | 开发编写自测；TSE 运行并核对 architecture §13.1 覆盖清单 | 每个可测构建；门禁 G1/G2/G4 |
| 构建+指纹 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked`；`cd web; npm ci; npm run typecheck; npm run build`；`powershell -NoProfile -ExecutionPolicy Bypass -File tests\scripts\build-fingerprint.ps1 -RunId <id>` | 三端产物、锁文件（`Cargo.lock`、`web/package-lock.json`）、`web/out`、SHA-256 写 `build.json` | TSE/开发 | 每次测试运行前；AC-140 复现构建（两次构建哈希/版本核对） |
| 环境预检 | `powershell -NoProfile -ExecutionPolicy Bypass -File tests\scripts\preflight.ps1` | 经 `scripts\cargo.ps1` 取 cargo/rustc 版本、node/npm/python 版本、端口空闲（9443 等）、代理变量、残留进程、路径（`HTTPX_*`、`scripts\cargo.ps1`） | TSE | 每次运行前 |
| 产品冒烟（WBS WP-11） | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\smoke.ps1` | 启服务端+客户端+测试目标，验证健康/登录/实例创建启动/一次代理请求；退出清理 | 开发/backend-control 提供；TSE 复核 | G1/G2 及修复批次 |
| 冒烟套件 | `python tests\common\runner.py --tags smoke --run-id <id>` | TC-K09 的 S1–S4 主干最小集（启动/登录/封禁基础/实例 start→503→客户端上线→200→断连 503→新客户端恢复→stop/start/基础 UI 登录与总览） | TSE（结果公告给全员） | 每个可测构建；修复批次后；G2 门禁 |
| 认证/封禁 | `python tests\common\runner.py --tags auth,ban --run-id <id>`；到期：`python tests\common\runner.py --tags ban_long --run-ban-long --run-id <id>`（串行） | TC-B01…B18、TC-I02/I04/I06（认证/封禁相关）、TC-A11、TC-K07（部分） | qa-auth（TSE 提供 ban 时钟单测审核与并发/热加载 helper） | 每 RC；`ban_long` 夜间/最终验收 |
| 控制面/配置/日志/审计 | `python tests\common\runner.py --tags instance,config --run-id <id>`；`--tags logs,audit` | TC-C01…C05、C09、C10、C14、TC-F01…F11、TC-H01…H04、TC-I01…I06 | qa-auth | 每 RC |
| 数据面/隧道/运行时 | `python tests\common\runner.py --tags proxy,tunnel --run-id <id>`；`--tags resilience` | TC-D01…D14、TC-E01…E20、TC-C06…C08、C11…C13、C15…C17、TC-L01、TC-K08 | qa-proxy | 每 RC |
| 指标/日志/审计（数据类） | `python tests\common\runner.py --tags metrics --run-id <id>`；`--tags logs,audit` | TC-G01…G10（qa-proxy 流量类）；TC-G11…G14（TSE 存储/历史/故障隔离）；H/I（qa-auth） | qa-proxy / TSE / qa-auth 按 §3.2 | 每 RC |
| 安全/健壮性/可靠性 | `python tests\common\runner.py --tags security --run-id <id>`；`--tags resilience`；`python tests\common\secret_scan.py --artifacts <dir> ...`（可由 security 用例调用，也可最终验收单独重跑） | TC-K02/K03/K07、TC-A03/A04/A08/A09/A10、TC-I06、TC-G14、TC-D08、TC-E11/E12 等 | TSE 主责；qa-proxy 协作 | 每 RC；最终验收 |
| 边界 | `python tests\common\runner.py --tags boundary --run-id <id>` | TC-K08、TC-L01、R-145 探针、R-149/R-157 等探测项 | qa-proxy / TSE | 每 RC；最终逐条结论 |
| 原生套件直跑（WBS 命令） | `python -m unittest discover -s tests/e2e/auth -p "test_*.py" -v`（config/instances/ui/security 同理，qa-auth）；`python -m unittest discover -s tests/e2e/proxy -p "test_*.py" -v`、`... -s tests/e2e/restart ...`（qa-proxy） | 按目录运行全部用例（等效 `--tags <目录域>`，含 `ban_long` 若在该目录） | qa-auth / qa-proxy | 单模块调试与每 RC |
| UI E2E（Playwright） | `cd tests\e2e\ui\playwright; npm ci; npx playwright test`（可设 `UI_CHANNEL=msedge`；首次若用 Chromium：`npx playwright install chromium`） | TC-J01…J12、TC-F03/F04、R-125/R-126 等浏览器交互 | qa-auth（TSE 提供配置/捕获模板） | 每 RC；最终验收 |
| 性能基线 | `node tests\perf\baseline.mjs --out tests\artifacts\<id>\perf --run-id <id>` | TC-K01（R-137 参考基线；Node 24 内置模块） | TSE（qa-proxy 复核） | RC 候选与最终验收（机器空闲时串行） |
| 矩阵覆盖检查 | `python tests\acceptance\check_matrix.py` | 核对 R-01…R-160 每行有测试项/负责人/结果列；AC 首尾引用完整；失败退出非 0 | TSE | 每次计划/报告变更；最终 |
| 汇总/编排 | `python tests\acceptance\run_profile.py --profile smoke --run-id <id>`（`p0` / `full` / `acceptance`）；`python tests\acceptance\summarize.py --run-id <id>` | 按 Profile 顺序编排 preflight→(unit)→run_suite→Playwright→perf→secret scan→汇总 `report.json/md`→origin 校验 | TSE | 门禁 G2/G3/G4 |
| origin 只读 | `powershell -NoProfile -ExecutionPolicy Bypass -File tests\scripts\verify-origin.ps1` | `git -C origin status --porcelain` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`、origin 文件 SHA-256 清单一致 | TSE | 每轮汇总；最终验收 |
| P2 结论 | `python tests\common\runner.py --tags p2 --run-id <id>`；性能见上 | R-12、R-85、R-112、R-137、R-140 | TSE / qa-proxy / qa-auth | 最终验收汇总 |

**Profile 定义（规划；`run_profile.py` 实现）**

| Profile | 包含 | 预计时长（参考） | 退出码规则 |
|---|---|---|---|
| `smoke` | preflight + `--tags smoke`（S1–S4 主干最小集）+ 基础 UI 登录/总览冒烟（若前端产物可用）+ `scripts\smoke.ps1` | ≤10 分钟目标 | 任一选中 TC `FAIL`/`ERROR`/`BLOCKED` → 非 0 |
| `p0` | 全部 `p0` 标签用例（默认不含 `ban_long`，除非 `--run-ban-long`）+ P0 UI spec + secret scan | 约 20–40 分钟（视修复轮次/机器） | 任一 P0 `FAIL`/`BLOCKED`/开放 S0/S1 → 非 0 |
| `full` | 全部 E2E 标签（含 P1/P2/边界，默认不含 `ban_long`）+ 全部 UI spec + secret scan | 约 40–70 分钟 + UI | 任一 P0/P1 `FAIL`/`BLOCKED` 或开放 S0/S1 → 非 0；P2 `NOT MET` 不导致非 0 但写入报告 |
| `acceptance` | `full` + `ban_long`（真实等待 60s 到期链路）+ 全量性能基线 + origin 校验 + 证据归档 | 约 1–1.5 小时 + 性能 | 同 `full`，且 DoD 未满足项以清单输出（由 TSE 判定验收结论） |
| `docker` | `docker_e2e.py --scenario all` → summarize（可选增强；不可用时 `overall=DEGRADED_SKIP`、exit 3，记录全为 SKIP，绝非 PASS） | 视镜像拉取/构建耗时 | 仅 Docker 隔离网段场景；不替代 Windows 本机 profile；不可用 → exit 3（DEGRADED_SKIP） |

> 说明：时长为规划估计，以实际为准；`ban_long` 串行真实等待 ≥61s 的链路建议按 S2 合并成一次长流程（减少重复等待）并单列耗时。`run_profile.py` 负责单个步骤非零退出时仍生成汇总（不丢结果）。

**t12 已落地入口（2026-12-20，可直接运行；不依赖产品二进制）**

| 入口 | 命令（`D:\proxy\new`、PowerShell 5.1） | 说明/退出码 |
|---|---|---|
| 基础设施自检 | `python tests\acceptance\selftest.py` | 25 项离线自检（配置/端口/HTTP(S) 客户端/MockTarget 全路由/SSE 时序/PKI 信任链/中继 PAUSE-RST/HPX3 编码/秘密扫描/指标 oracle/runner 标签/矩阵校验/汇总/质量扫描/origin 守卫/编排 dry-run/Docker 降级/**F-01 transcript 脱敏与 `.env` 清理回归 / F-04 run-id 校验与目录约束 / 后台非交互 CLI 约定**/HarnessCase 清理）；`SELFTEST: OK`（25/25，0 failures/errors/skipped；Docker 不可用时额外实测 SKIP/exit 3 降级路径） |
| 矩阵覆盖 | `python tests\acceptance\check_matrix.py` | 160 行、144 首版行、AC 端点 144/144、484 AC、主责 TSE 29/qa-auth 70/qa-proxy 61、137 TC 定义；exit 0=覆盖完整（非全通过）；`--results report.json --strict-results` 用于最终缺口门禁 |
| origin 只读 | `python tests\acceptance\origin_guard.py [--json-out ...]` | git status/HEAD/diff + `tests/acceptance/origin_manifest.json`（64 文件 SHA-256）；exit 0 CLEAN / 1 MODIFIED |
| 结果汇总 | `python tests\acceptance\summarize.py --run-id <id>` | 读 `runner-results.json`/`docker-results.json`/`result.json` → `report.json`+`report.md`（三签栏位全为待签、`signoff.status=NOT_SIGNED`）；`--require-covered`/`--fail-on-fail` 可选门禁 |
| 编排骨架 | `python tests\acceptance\run_profile.py --profile smoke`（或 `p0`/`full`/`acceptance`/`docker`）`--run-id <id> [--dry-run] [--with-unit] [--with-quality] [--with-docker] [--run-ban-long]` | 缺二进制 preflight 阻塞 exit 2；`--dry-run` 始终 0 且不标 PASS；`--with-quality` 并行集 Rust fmt/clippy `-D warnings`/test/build、前端 `npm ci`/typecheck/lint/build、`quality_scan.py` 到 `quality.json`；acceptance 追加 `check_matrix --strict-results` |
| 测试质量预检 | `python tests\acceptance\quality_scan.py [--results runner-results.json]` | 启发式扫描 `tests/e2e`、`tests/perf`：跳过装饰器/`skipTest`/空测试/TODO/仅跑(`only`,`skip`,`fixme`)/SKIPPED 结果；exit 0/1；仅辅助，人工审阅仍必需（TQ-01…TQ-04） |
| Docker 探测/计划/实跑 | `python tests\common\docker_env.py --json`；`python tests\acceptance\docker_e2e.py --plan --run-id <id>`；`python tests\acceptance\docker_e2e.py --scenario all --run-id <id>` | 见 §4.10；仅非交互后台 CLI、不打开 GUI、不改 PATH、自动清理；`--plan` 离线 exit 0；不可用时实跑写 SKIP 记录并 exit 3；`--run-id`/`--run-dir`/`--results-json` 非法或越界 exit 2；exec 原始 stdout 不入 transcript；**当前仍 NO-GO**：F-02 已 closed（t20）；F-01-R/F-04-R/F-03-R/F-06 已由 t24 修复，待 SE round 3 复审（t25）pass + TSE 验证 + PM 签署后由 PM 另派首次实跑 |
| Java 差分 E2E（骨架，R-161） | `python tests\acceptance\java_diff_e2e.py --plan`（别名 `--dry-run`）`--run-id java-diff-plan`；`--list-cases [--json]`；`--preflight`；`--self-test`（当前骨架支持计划/矩阵/只读预检/自检/元数据采集；`--preflight` 在骨架态 `executor_available=false` 恒 exit 2，不假称可实跑） | 见 §8.12：R-161/JD-01…JD-05/AC-161.1–161.3；45 例（JD-M/P/S/H/B/SSE/CONC/ERR/MULTI）；结果分级 CONSISTENT/INTENTIONAL_DIFFERENCE/REGRESSION + NOT_RUN/BLOCKED(ENV)；报告模板 `docs/reports/java-diff-e2e-report.md`；证据 `docs/reviews/evidence/java-diff/<run-id>/` 或 `tests/artifacts/<run-id>/java-diff/`；真实 `--execute`/栈驱动/`run_profile` 接入由产品二进制就绪后 PM 另派的实跑任务实现并验证 |
| 证据包 | `<artifacts>/<run-id>/` | `preflight.json`、`build.json`、`runner-results.json`、`docker-results.json`、`report.json/md`、`orchestration.json`、`quality.json/quality-scan.json`、`origin-guard.json`、`logs/`、`perf/`、`docker/`；所有 artifacts 均在 `tests/artifacts/`（gitignored） |

### 9.3 结果数据模型与汇总

```jsonc
// artifacts/<run-id>/<TC>/result.json（每个 TC 一份；runner 在 unittest 结束后生成/合并）
{
  "tc": "TC-B08", "requirements": ["R-22", "R-23"], "verdict": "PASS",   // PASS|FAIL|BLOCKED|NOT RUN|CONDITIONAL|NOT MET (P2)
  "runId": "20261220-2212-ab12", "build": "sha256:…/webout:…", "executedBy": "qa-auth",
  "startedAt": "2026-12-20T14:00:00Z", "durationMs": 61234,
  "assertions": [{"ac": "AC-22.1", "expected": "…", "actual": "…", "passed": true}],
  "defects": ["BUG-001"], "evidence": ["steps.log", "responses/…", "data/bans.json"], "notes": ""
}
```

- `tests/common/runner.py` 用 `unittest` 的 `TestResult`/`addResult` 收集每个测试结果（不依赖 pytest/xmlrunner），按 `@tag` 选择/排除；每个用例把断言明细写入 `result.json`（`tests/common/report.py`）；Playwright 用内置 JSON reporter；`tests/acceptance/summarize.py` 归并为 `report.json`（汇总 + R→TC→结果）与 `report.md`；TSE 最终验收据此生成 `docs/acceptance-report.md`。
- `R` 级结果聚合：某 R 的全部映射 TC 为 `PASS` → `PASS`；任一 `FAIL` → `FAIL`；否则 `BLOCKED`/`CONDITIONAL`/`NOT RUN` 取最严重并注明；P2 允许 `NOT MET (P2)`。
- 缺陷计数：从缺陷台账（`BUG-nnn`）汇总开放 S0/S1/S2/S3；修复批次后由 TSE 更新。
- 失败/阻塞的 `result.json` 必须带证据路径与原因；`check_matrix.py` 在最终验收前要求 R-01…R-144 每行结果非空。

**t12 落地后的汇总口径（以实际脚本为准）**：`runner.py` 写 `runner-results.json`（记录 `id/tc/requirements/tags/status/durationMs/message`）；`summarize.py` 按 TC→R 聚合并生成 `report.json/md`。只有 `PASS` 计为通过：同一 TC 任一记录 FAIL → FAIL；有 SKIP 或部分记录 → PARTIAL；全部记录 PASS → PASS；无记录 → NOT RUN；R 由映射 TC 聚合。`report.md` 固定包含“三签栏位”但全部为 `pending/-`、`signoff.status=NOT_SIGNED`，不代签；最终验收结论须由 SE/TSE/PM 在 `docs/reviews/final-signoff.md` 完成。Docker 记录（`DOCKER-01…04`）来自 `docker-results.json`，不在本机 137 TC 矩阵内，仅作补充证据；Docker 不可用时为 `SKIP` 并计入缺口提示，不会升级为 PASS。

### 9.4 自动化对契约的依赖（已同步，剩余实现期项见 §10）

- **入口/路径类（OPEN-01/03/06/13 已关闭）**：二进制、静态目录、数据文件布局、TLS 材料、PowerShell 5.1/`scripts\cargo.ps1`/`curl.exe` 已固定，`tests/common/config.py` 直接采用；G1 只做“harness 对真实二进制”的自检与 helper 落地。
- **协议/存储格式类（OPEN-04/05/14/18 已关闭）**：HPX3 v3 帧头/类型/上限/预认证明文/认证后 zstd、日志/审计/指标存储格式与清理节奏、审计 detail 键、指标口径与规范化均已固定；探针与 SQL 断言可直接实现。仍需 G1 实测的只有注入/信号/阈值类（OPEN-02/10/11）与前端定位（OPEN-08/17）。
- **环境类（OPEN-12/15）**：默认 9443/非回环可达的防火墙前置、`.gitignore` 补充 `tests/artifacts/` 与 Playwright `node_modules`，在 G1 核对。
- 未关闭项影响的断言保持 `BLOCKED(OPEN-xx)` 仅限其具体子断言，其余照常执行。

### 9.5 “三条命令”启动走查（R-142.2）

TSE 按 `new/README.md` 在干净副本上走查并记录实际输出（先按 README 构建：`scripts\cargo.ps1 build --release --locked` 与 `cd web; npm ci; npm run build`）：① 启动服务端（`.\target\release\httpx-server.exe --data-dir <独立临时目录> --admin-port <端口> --static-dir <path\web\out>`，或 README 等价命令，cwd=`new/`）；② 启动客户端（`$env:HTTPPROXY_TUNNEL_TOKEN='<token>'; .\target\release\httpx-client.exe --server-host 127.0.0.1 --server-port <tunnelPort> --client-id qa-1 --insecure`，或 `--tls-ca <ca.pem>` 等价）；③ 发出一个 HTTPS 代理请求（`curl.exe -sk https://127.0.0.1:<proxyPort>/...`；本机 curl 8.23.0 可用，不依赖 PowerShell 7 的 `-SkipCertificateCheck`）。创建实例/取得令牌等前置由 README 的 API/管理台步骤完成；记录命令原文、cwd、环境变量、首次输出、成功标志、清理方式。若 README 的构建命令未计入“三条命令”，以 WBS/WP-11 `scripts\smoke.ps1` 作为等价一键走查补充证据。

---

## 10. 契约同步结果与剩余待确认项（OPEN）

> 2026-12-20 晚 SE 的 t2 契约（`architecture.md`、`protocol.md`、`api-contract.md`、`config.md`、`wbs-wave2.md`）已落盘，TSE 已将其事实同步进本计划 v1.1；v1.2 进一步纳入 `quality-gate.md` v1.0（三签/质量门禁）、`wbs-wave2.md` v1.1 与 Docker 隔离网段能力（t12）。下表逐项给出状态、已固化的结论或剩余待确认点。已关闭项不再阻塞对应断言；标注「部分关闭/实现期核对」的项由 TSE 在 G1/G2 用真实二进制/浏览器验证并关闭，未关闭前仅其具体子断言标 `BLOCKED(OPEN-xx)`；`OPEN-19` 为 Docker 实跑环境阻塞项（不影响 Windows 本机基线），`OPEN-20` 为质量门禁持续对齐项。

| ID | 状态 | t2 结论（已固化） / 剩余待确认 | 影响的 TC | 关闭时点 / 责任 |
|---|---|---|---|---|
| OPEN-01 | **已关闭** | 仓库根 `new/`：Cargo workspace（`crates/httpx-types,httpx-tls,httpx-proto,httpx-tunnel,httpx-proxy,httpx-client,httpx-metrics,httpx-server,httpx-testkit`）+ `web/`（Next.js 16、npm+`package-lock.json`，产物 `web/out`）+ `tests/`（Python stdlib+unittest；`tests/common` 公共 harness、`tests/e2e/{auth,config,instances,ui,security,proxy,restart}`、`tests/fixtures`、`tests/perf`、`tests/acceptance`）；二进制 `new/target/release/httpx-server.exe`、`httpx-client.exe`；`scripts/cargo.ps1`、`scripts/verify.ps1`、`scripts/smoke.ps1` 由 WP-00/WP-11 提供 | 全部入口、A01/A05/A07/K04 | 已关闭（§9 默认值已固化） |
| OPEN-02 | 部分关闭（G1 验证） | 已定：服务端/客户端用 `tokio::signal::ctrl_c` 处理 Ctrl+C/Ctrl+Break；退出码：server 0 优雅/1 启动或运行失败/2 参数错误；client 0 信号/1 其他致命或协议不兼容/2 令牌被拒/3 TLS 校验失败/4 参数错误；网络失败不退出并按 1,2,4,8,16,30s 退避（config.md §2.1/§6.2、architecture §2.4）。剩余：TSE 用 `GenerateConsoleCtrlEvent`+新进程组对真实二进制验证退出码 0 与端口释放；客户端 Ctrl+C 同理 | TC-A08、D09（R-60.4）、K03 | G1；TSE |
| OPEN-03 | **已关闭** | config.md §1/§7：`<dataDir>/server.json`、`instances.json`、`bans.json`、`tls/self-signed.crt` 与 `self-signed.key`、`logs/server.log`（+`.1…10`，JSONL，单文件 16 MiB 轮转、保留 10 个、内存环形缓冲 20,000 条）、`audit/audit.jsonl`（JSONL 追加+sync）、`metrics/metrics.db`（WAL；`-wal/-shm`）；`instances.json` 形如 `{"version":1,"instances":[...]}`；`server.json` 15 字段平铺；日志 module 固定集合（`auth, config, instance, tunnel, proxy, access, client, metrics, storage, admin, audit, startup` 等）；`metricsIntervalSeconds` 变更 ≤2s 反映到 `intervalSeconds` 与后续 `ts` | A04/A09/B12/F10/G11/G12/H01/I06/K02 | 已关闭 |
| OPEN-04 | **已关闭** | protocol.md v3：magic `HPX3` + version 3；预认证明文 `CLIENT_HELLO(0x20, payload≤512)`、`SERVER_AUTH_OK(0x21, ≤1024)`、`SERVER_REJECT(0x22, ≤512)`；通用帧头 10 字节（`u8 type,u8 flags,u32 streamId,u32 length` 大端，payload 上限按类型先校验再分配）；认证后 zstd 双向流内 `REQUEST(0x01)`、`RESPONSE(0x02)`、`SSE_HEAD(0x03)`、`SSE_CHUNK(0x04)`、`SSE_END(0x05)`、`HEARTBEAT(0x06)`、`ABORT(0x07)`、`TARGET_RESULT(0x08)`、`WINDOW_UPDATE(0x09)`；上限：REQUEST `64 KiB+maxRequestBodyBytes`（硬上限 `1 GiB+64 KiB`）、RESPONSE 首帧 `64 KiB+headers`/后续≤65536、SSE_CHUNK 1..65536、ABORT≤259、TARGET_RESULT 40、WINDOW_UPDATE 4；预认证 10s 超时、单连接最多一次 HELLO；每流信用窗口初始 1 MiB、`maxChunkBytes=65536`；`SERVER_AUTH_OK` 下发目标/compressionLevel/heartbeatIntervalSeconds/maxRequestBodyBytes/超时/targetTlsInsecure；旧 `HPX2` 不兼容并被关闭 | D03/D06/D07/D08、K03、E08/E10/E11/E12 | 已关闭（探针夹具 G1 按此实现） |
| OPEN-05 | **已关闭** | api-contract 已固定：未知 `/api/*` 未认证 401、已认证 404；已知路径错方法 405+`Allow`；管理 JSON 体 >1 MiB → 413 `PAYLOAD_TOO_LARGE`；管理入口不返回任何 CORS 头；`GET /api/bans` 到期保留原 `bannedUntil`；`bans.reload`：合法修改 success `{recordCount,changed:true}`、非法 failure `{reason}`、删除重建 success `{deleted:true,recordCount:0}`；PATCH 改 `tunnelToken` 记 `instance.token.rotate {rotated:true}`，其它字段变更记 `instance.update.changedFields`；`config.update` detail `changedFields`+非敏感新值；`gaugePeaks` 读取不清零、汇总周期重置；`storage.written` 单位=实例快照批次数；全局 `tunnel.compressionLevel` 取任一/最近实例配置、`instanceId` 精确；`history` 非法 UUID 422/不存在 404/DB 失败 200 `[]`；日志存储不可用默认 200 `[]`；`logs/audit` 无效 cursor/非法枚举/UUID 均 422；审计 action 全表与 detail 键固定；审计失败不回滚已执行变更但绝不返回 2xx；静态 `_next/static/*` immutable、index/回退 no-cache、缺失 index 404 纯文本、MIME 固定；SSE `sse.events` 按 `SSE_CHUNK` 块数、目标逐事件 flush；413 的 `http.requestBytes` 不断言；R-111 衍生字段按 architecture §10.1（`sse_started` 计状态类、admitted 即计 ips/paths `requests`、`target.responseBytes` 计入） | 多个 B/C/G/H/I/F 用例 | 已关闭 |
| OPEN-06 | **已关闭** | config.md §8：自签 `tls/self-signed.crt` 与 `self-signed.key`（PEM，SAN `DNS:localhost,IP:127.0.0.1,IP:::1`，3650 天，ECDSA P-256 或 RSA 2048 实现固定并记 README，PKCS#8）；自定义 PEM 证书链叶→中间（根可选）、私钥 PKCS#8/PKCS#1/SEC1；相对路径相对 `dataDir` 或绝对；保存/启动校验配对（`with_single_cert`）；`--tls-ca` 替换系统根为信任锚、仍校验主机名与有效期；`--insecure` 跳过并告警；`tlsCertFile/tlsKeyFile` 成对，只填一个 422 | A04/D02/E19/F06/F07 | 已关闭 |
| OPEN-07 | 部分关闭（G2 核对） | 已定：`LoginGuard` 持 `Arc<dyn Clock>`，单测用 `ManualClock` 全分支；各 crate 测试缝清单见 architecture §13.1（`httpx-proto` golden/截断/超限、`httpx-tunnel` duplex、`httpx-proxy` oneshot/真实 TLS、`httpx-metrics` 注入时间/临时库/队列、`httpx-server` LoginGuard/配置/路由/静态回退）；日志 module 固定集合；审计 detail 固定键（api-contract §4.10）。剩余：开发实现后 TSE 在 G2 核对测试名/覆盖映射清单并汇总稳定日志关键字表（`tests/acceptance/log_keywords.md`）供断言使用（只依赖 module+语义关键词，不锁整句） | B16/H01/H02/H04/I02/I03/I04/K04 | G2；开发+TSE |
| OPEN-08 | 部分关闭（G2 校准） | 已定（architecture §10.5）：Next.js 16 App Router、`/login` 与 `/`、`/instances`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans`；无动态路由段（`/instances/<id>` 仅 SPA 回退）；`AuthContext` 内存 CSRF；401→`router.replace('/login')`；`usePolling` 默认 5000ms；429 倒计时用服务端 `retryAfterSeconds/lockedUntil`；复制失败降级提示；全中文 + `<label>`/可访问名称。未定：`data-testid` 清单（t2 未要求）→ 以可访问名称/中文标签为主；若 frontend 在 `web/README.md` 补充则作为备用。TSE/qa-auth 在 G2 用真实页面校准并写入 `tests/e2e/ui/playwright/README.md` | J02–J11、F03/F04 | G2；qa-auth+TSE |
| OPEN-09 | **已关闭** | config.md §2.2：`adminBind` 为通配 `0.0.0.0`/`::` 时同时绑定 IPv4 `0.0.0.0` 与 IPv6 `[::]`（`IPV6_V6ONLY=true`）两 listener；实例 `proxyPort/tunnelPort` 一律双栈通配；默认下 `127.0.0.1` 与 `::1` 均可访问管理与实例端口；IPv4-mapped 归一由 `httpx-types::net` 单测覆盖；测试多 IP 用 `127.0.0.1` vs `::1`（多 IP 用例启动 server 时不传 `--admin-bind 127.0.0.1`） | B07/B18/E18/A03 | 已关闭 |
| OPEN-10 | 部分关闭（G1 注入验证） | 已定：审计 `audit/audit.jsonl` 常驻 `File` 追加+flush+`sync_data`；日志 JSONL writer 专用线程；SQLite WAL/`busy_timeout=5000`/写线程队列 64；日志与审计保留清理在**启动+每小时**（可预置过期审计行/旧 mtime 轮转日志后重启验证；当前日志文件不删）；指标保留清理在写线程**每小时**（首周期是否立即触发待实现确认）；测试可直连 SQLite 插入旧行；注入可用 `icacls /deny` ACL 或只读属性（目录替换可能因句柄失败）。剩余：TSE 在 G1 实现并验证 `deny_write/allow_write` helper，固化到 `tests/common/README`；若指标保留清理无法在测试窗口触发，按 §8.10 记 `CONDITIONAL(时间)` 并报 SE/PM 确认闭环方式 | G12/G14/I06/H01/K02 | G1；TSE |
| OPEN-11 | 部分关闭（G2 阈值确认） | 已定：release 构建 `scripts\cargo.ps1 build --release --locked`；Node 24 内置模块可跑压测；验收机事实见 §4.1。剩余：慢消费者 RSS 有界判定阈值（建议 `峰值−基线 ≤64 MiB` 且不随 ≥10 MiB 产出线性增长）由 SE/架构在 G2 前确认；压测连接模型（每请求新连接由客户端转发器实现：architecture K-14 每请求独立 TCP/TLS → 报告注明）与背景负载要求由 TSE 在性能报告记录 | E12、K01 | G2；SE/TSE |
| OPEN-12 | 部分关闭（环境预检） | 默认 `9443` 的默认视图用例需空闲（preflight 检查；串行执行）；`adminBind=0.0.0.0` 下非回环可达（AC-03.1）取本机活动网卡 IP 访问；若 Windows 防火墙拦截，由 TSE 在 G2 前处理（放行测试二进制/端口或与 PM 确认记 `CONDITIONAL(环境)` 并报备）；`--admin-port` 覆盖与实例端口冲突按 R-37.4 验证 | A02/A03/A07/C04 | G2；TSE |
| OPEN-13 | **已关闭** | Rust：`rustc 1.100.1`/`cargo 1.100.1`（`stable-x86_64-pc-windows-msvc`）实际位于 `D:\user\application\.cargo\bin`、`.rustup`；`CARGO_HOME=D:\user\application\.cargo`、`RUSTUP_HOME=D:\user\application\.rustup`；统一经 `scripts\cargo.ps1`（不依赖当前 shell 错误的环境变量/PATH）；仅 Windows PowerShell 5.1（无 pwsh 7）→ `powershell -NoProfile -ExecutionPolicy Bypass -File`；`curl.exe` 8.23.0 可用 → 手工 HTTPS 探测用 `curl.exe -sk`（不依赖 PowerShell 7 `-SkipCertificateCheck`）；Python E2E 仅用标准库+unittest（无 pip 安装）；`cryptography 51.0.1` 已装仅用于 PKI 生成；Node 24/npm 11.6.2 已装；crates.io/npm 可达，首次构建拉依赖；仅 Playwright 浏览器在 G1 准备（优先 `channel:'msedge'` 免下载，否则 `npx playwright install chromium`） | 全部构建与 L1/L3/L4 入口 | 已关闭（G1 仅准备 Playwright） |
| OPEN-14 | **已关闭** | architecture §11.5 秘密清单：`tunnelToken` 允许出现在 `instances.json`（明文持久化）、需认证的实例 API 响应、客户端 `--token`/环境变量与 AUTH 握手；禁止日志/审计/指标/静态产物/代理错误/URL；TLS 私钥仅 PEM/`tls/self-signed.key`（或配置的 `tlsKeyFile`）自身允许；管理员口令仅以 Argon2id PHC 常量存在于源码/二进制，不落盘明文；`--token` 会出现在进程列表，README 推荐环境变量 | K07（R-14/R-115/R-95/R-160） | 已关闭 |
| OPEN-15 | 部分关闭（G1 核对） | 已定（architecture §4.2）：`tests/**`、`docs/test-plan.md`、`docs/acceptance-report.md` 归 TSE/qa-auth/qa-proxy；`.gitignore` 由 WP-00 建（`target/`、`web/.next/`、`web/out/`、`data/`、`*.log`、`*.db` 等）；验收报告路径 `docs/acceptance-report.md`；证据归档 `tests/artifacts/<final-run>/`。剩余：TSE 在 G1 核对 `.gitignore` 包含 `tests/artifacts/`、`tests/e2e/ui/playwright/node_modules/` 与浏览器缓存；测试资产入库策略由 PM 确认 | K06、R-144 | G1；TSE/PM |
| OPEN-16 | **已关闭** | `version` 来自 `env!("CARGO_PKG_VERSION")`（architecture §6.6）；`--version/-V`、`/api/health.version`、启动日志、`GET /api/config` 只读 `version` 同源；前端页面展示版本由 TC-A06/J07 等核对一致 | A06、D01、K05、R-12 | 已关闭 |
| OPEN-17 | 部分关闭（G2 校准） | 已定（architecture §10.5）：任意 API 401 → 清 AuthContext 状态并 `router.replace('/login')`；自动刷新 5000ms；轮询失败显示非阻塞错误条并保留上次数据（401 除外）；网络错误/5xx 抛可读错误；配置页不轮询、保存/重载时刷新；操作成功后即时 `reload()`。剩余：停后端/单端点 500 的错误横幅与"重试/刷新"控件的实际文案/位置由 qa-auth 在 G2 以真实页面校准（用正则/role 定位，写进 Playwright README） | J03/J04/J11、A06 | G2；qa-auth |
| OPEN-18 | **已关闭** | `gaugePeaks` 每汇总周期峰值、读取快照不清零、周期重置；`storage.written`=成功写入的实例快照批次数（每实例每周期 1）；队列容量 64、每批≤16 实例快照；`deltas` 与 SQLite `kind='delta'` 同源（非零才写）；带 `instanceId` 返回该实例 per-instance 快照（`instances[]` 仅该实例，`ips/paths` 仅该实例口径由 per-instance 指标构建）；`history` 支持 8 个 metric（可扩展）；`trends` 按 `kind='delta'` 窗口求和、无数据为 0；首个汇总周期前返回零值快照（`ts=启动时刻`、`intervalSeconds` 当前值）；`requestSeries/sseSeries` 长度 ≤60 旧→新；`errorsByCategory` 故障类集合固定（`target,tunnel.client,tunnel.receive,tunnel.send,tunnel.heartbeat,tunnel.connection,handle.error,dispatch,server.fatal`），代理拒绝类不计入 | G02/G03/G06/G09/G12/G13/G14 | 已关闭 |
| OPEN-19 | 环境就绪·评审修复中（round 3 待复审）·待实跑（不阻断 Windows 基线） | Docker 隔离网段实跑：探测 `CLI_MISSING` → `DAEMON_UNREACHABLE` → 评审时 `READY`（docker 29.10.2 / Compose v5.8.1；实时以 `docker_env.py --json` 为准）；`compose config -q` 静态校验通过（7 服务、5 internal 网络、无宿主端口）。**t12/t18/t24 均未构建镜像/未 `compose up`/未实跑容器；无 Docker PASS 记录，Docker 场景不得记 PASS。** F-02 closed：t20 交付 `new/.dockerignore`（2,538 B、27 patterns、SHA-256 `396673FA…`；t20 实测 raw 505.29 MiB→received 2.89 MiB；SE t19 独立 buildx 探针 180 文件/3,195,993 B≈3.05 MiB，必需输入均在、排除目录均不在）；F-05 closed。**SE t19（round 2）结论 needs_revision**：F-01-R（high）、F-04-R/F-03-R/F-06（low）→ **t24 已修复**（exec 探针原始 stdout 不入 transcript + 转义 JSON 模式脱敏 + 真实 probe_tool 夹具 mocked 全路径 selftest；`.`/`_` 归一项目名并用真实 `docker compose -p … config -q` 验证；文档同步；`--results-json` 限定 artifacts 根/run_dir 内；down() 遗留查询异常兜底），selftest 25/25，输出 `SELFTEST_F01_TRANSCRIPT: TRANSCRIPT_LEAK_CSRF_ESCAPED=False …`、`SELFTEST_F01_ARTIFACTS: hits=0`。后续：SE round 3 复审（t25）pass → TSE 验证 passed → PM 签署 → PM 另派首次实跑（先 `--probe` READY、`--plan`、`--scenario cross` 再 `all`/`--profile docker`；仅 PASS 记 PASS，SKIP exit 3 不算通过；Docker 仅补充证据；实跑遵守 §4.10 后台/非交互 CLI 约定与 t17 记录 §5 前置清单；建议首次用纯字母数字连字符 run-id 如 `docker-smoke-20261220`） | DOCKER-01…04（§4.10）；不改变 Windows 本机 137 TC 矩阵 | t24 已修（TSE）；待 SE t25 复审、TSE 验证、PM 签署并另派实跑 |
| OPEN-20 | 已同步（随 SE 版本持续对齐） | `quality-gate.md` v1.0 已发布：三签（owner 自检 → SE review pass → TSE 验证 passed → PM 最终签署）、Code Quality Bar、RQ/FE/SC/TQ/DQ 清单、机械命令（Rust fmt/clippy `-D warnings`/test/build；前端 `npm ci`/typecheck/lint/build；脚本回归）、测试代码 TQ-01…TQ-04、记录模板与 `docs/reviews/` 归档。本计划 v1.2 §3.5/§6.3/§6.2/§9 已同步；`run_profile --with-quality` 与 `quality_scan.py` 按其 §7/§3.4 对齐（命令映射标注“provisional，以 SE 最新 quality-gate 为准”）。若 SE 更新 quality-gate 版本，TSE 同步命令、报告三签栏位与验收证据清单 | 全部 WP/评审/里程碑/最终验收；K02/K04/K06 | 持续（版本更新时同步）；SE/TSE/PM |

> 截止 v1.4：共 20 项。**10 项已关闭**（OPEN-01/03/04/05/06/09/13/14/16/18）；**8 项部分关闭/实现期核对**（OPEN-02/07/08/10/11/12/15/17），已收敛为具体动作，由 TSE 在 G1/G2 关闭并记录在 `tests/acceptance/open-log.md`；**OPEN-19** 为 Docker 首次实跑前置：评审时 READY；t12/t18/t24 仅静态/计划/离线自检，未构建/未实跑；F-02 已由 t20 交付 `new/.dockerignore` 并 closed（2,538 B/27 patterns/SHA-256 396673FA…；t20 raw 505.29 MiB→received 2.89 MiB；SE t19 buildx 探针 180 文件≈3.05 MiB）；SE t19（round 2）needs_revision（F-01-R high、F-04-R/F-03-R/F-06 low），t24 已修复并提交 round 3 复审（t25）；须 t25 SE pass + TSE 验证 + PM 签署后由 PM 另派实跑；Docker 场景只在实跑 PASS 时记 PASS，当前不得记 PASS，不阻断 Windows 本机基线；**OPEN-20** 为 quality-gate 同步/持续对齐项（v1.0 已同步）。若实现/测试发现契约缺口，按 §2.6 走 `CLAR-xx`，由 SE 更新契约后 TSE 再同步本表。

---

## 11. 里程碑、工作顺序与退出标准

| 阶段 | 触发 | 主要活动 | 交付/退出标准 | 责任 |
|---|---|---|---|---|
| P0 方案冻结 | t1 完成 | 本计划 v1.0、矩阵 160/160、OPEN 登记、自检 | 本文件提交（t3 完成） | TSE |
| P1 契约同步与基础设施 | t2 契约落盘（已完成）；t12 基础设施（已完成） | TSE：按 §10 关闭/收敛 OPEN；落地 `tests/common/` harness、`tests/fixtures/` 共享夹具、`tests/acceptance/` 校验/汇总/编排（t12）；Docker 拓扑/探测/降级（可选）；准备 Playwright（`tests/e2e/ui/playwright`，优先 Edge channel）；开发：WP-00 `scripts/cargo.ps1`/`scripts/verify.ps1` 与各 crate 桩；WP-11 `scripts/smoke.ps1` | test-plan v1.2；`selftest.py` 25/25；`check_matrix.py` exit 0；`origin_guard.py` CLEAN；`scripts\cargo.ps1 test --workspace --locked` 可执行；preflight 通过；基础设施 WP 的**三签齐全**（owner 自检→SE pass→TSE passed→PM 签署） | TSE 验证 + SE 评审 + PM 签署 |
| P2 可测构建与冒烟 | 三端可构建可运行（WBS WP-00…WP-11/WP-FE 首批） | TSE 跑 `scripts\smoke.ps1` 与 `run_profile.py --profile smoke`（S1–S4 主干）；qa-auth/qa-proxy 在 `tests/e2e/{...}` 编写各自 TC 脚本与探索；首轮缺陷登记与分级 | smoke 通过或仅剩非阻断；可测构建指纹公告；无开放 S0；harness 在真实二进制上跑通 | TSE、qa-auth、qa-proxy |
| P3 RC1 全量功能测试 | 开发声明 P0/P1 实现完成 | qa-auth：B、C 控制面、F、H、I、J、A 分配项 + UI 全量；qa-proxy：D、E、C 运行时、G 流量类、回归、性能场景；TSE：K、G 存储/历史/隔离、安全/可靠性/秘密扫描、UI 辅助；每日汇总缺陷与覆盖率 | P0 用例 100% 执行；P1 ≥95% 执行；开放 S0/S1=0；失败均定位为缺陷或 CLAR；性能基线有数据 | qa-auth、qa-proxy、TSE |
| P4 修复批次与复测 | 开发提交修复构建 | TSE 先跑 `smoke` + 影响面回归；原测试人/交叉复测按 §5.3；RC2 重跑受影响 TC + P0 全量 | 所有 S0/S1 关闭；缺陷复测证据齐全；无 flaky 计 PASS | TSE（复测分配/仲裁）、qa-auth、qa-proxy |
| P5 最终验收 | RC 修复完成、机器空闲；SE 对最终快照质量评审 pass；**Rust 可运行产品二进制就绪；Java 差分 E2E（R-161）实跑任务完成** | `python tests\acceptance\run_profile.py --profile acceptance --with-quality --run-id final-<date>`：全量 E2E（含 `ban_long` 真实等待）+ 全量 UI + 安全/可靠性/秘密扫描 + 性能基线 + 干净环境构建走查 + origin 校验；`check_matrix --strict-results`；**Java 差分 E2E（§8.12；PM 另派实跑，`docs/reports/java-diff-e2e-report.md` + `java-diff-results.json` 无 REGRESSION、无 NOT_RUN/BLOCKED(ENV)，Java 基线只读复制临时目录构建/运行并清理，origin 未改）**；生成 `report.json/md`、`docs/acceptance-report.md`；`docs/reviews/final-signoff.md` 三签（SE 质量结论并复核有意差异 / TSE 验收结论 / PM 最终决定，含日期、版本/哈希） | §6.2 DoD 全部满足（含 R-161 Java 差分门禁）；**最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）**；缺签或差分门禁未过只能记“未通过/待签”；证据包归档；TSE 签署验证结论，SE/PM 各自签署 | TSE 验证并签署；SE 质量签署并复核 INTENTIONAL_DIFFERENCE；PM 最终签署；qa-auth/qa-proxy 提供各自最终结果；PM 另派 Java 差分实跑任务 |

**关键路径与依赖提醒**：

- t2 已解决此前的 ENV-01/OPEN-13（Rust 工具链定位、PowerShell 5.1、curl.exe、Python stdlib 方案）；P1 当前的关键路径是 **WP-00 脚手架/`scripts\cargo.ps1` → TSE harness（`tests/common`）→ WP-11 `scripts\smoke.ps1`**，以及 Playwright 浏览器准备（优先已装 Edge channel）。
- 协议级探针（TC-K03 的 HPX3 帧、R-145 旧 v2）按 OPEN-04 已可实现；文件级/日志审计类按 OPEN-03 固定路径；性能 RSS 阈值待 OPEN-11 在 G2 确认；Windows 故障注入/信号类按 OPEN-02/10 在 G1 验证 helper 后固化，不阻塞其他用例编写。
- **三签门禁（quality-gate.md v1.0）**：所有 WP/评审/里程碑/最终验收必须 owner 自检 → SE review pass → TSE 验证 passed → PM 最终签署；SE pass 前 TSE 验证门不启动（可先准备测试）；签字只对签字快照有效；最终 `docs/reviews/final-signoff.md` 缺一签不得宣称通过。TSE 在当前 M0（t6 needs_revision → t15 修复 → t16 复审 pass）与 t7 完成后按 quality-gate §5.3 独立验证；测试代码遵循 TQ-01…TQ-04。
- **t12 已交付**：`tests/common/`（harness/http_raw/pki/probes/runner/run_suite/metrics_oracle/secret_scan/docker_env）、`tests/fixtures/`（mock_target/tcp_relay/hpx3_fixture.mjs/docker/）、`tests/acceptance/`（check_matrix/summarize/run_profile/origin_guard+manifest/quality_scan/docker_e2e/selftest/README）；QA 可在 `tests/e2e/{auth,config,instances,ui,security,proxy,restart}` 按 `tests/common/README.md` 模板并行编写；Docker 实跑为条件项（OPEN-19），环境就绪前不得记 PASS。- 封禁 1 分钟档真实到期（`ban_long`）只在 P3/夜间与 P5 最终验收跑；日常回归用注入时钟单测 + 加速到期（10 分钟档）+ 不等到期的锁定期行为断言保持快速反馈。
- WBS 对应工作包：WP-QA-AUTH（qa-auth，`tests/e2e/auth|config|instances|ui|security`）、WP-QA-PROXY（qa-proxy，`tests/e2e/proxy|restart`、`tests/perf`）、WP-TSE-ACCEPT（TSE，`tests/common`、`tests/fixtures`、`tests/acceptance`、本计划与 `docs/acceptance-report.md`）。

---

## 12. 本计划自检与变更记录

### 12.1 覆盖自检（TSE 用脚本对 `requirements.md` 与本文矩阵逐行核对，2026-12-20）

| 检查项 | 结果 |
|---|---|
| 需求基线 R 编号总数 | 160（首版 R-01…R-144：P0=62、P1=77、P2=5；边界 R-145…R-160：16） |
| 矩阵 R 行数 | **160**（R-01…R-160 各一行，无重复、无缺号、无多余行；每行 6 列结构合法） |
| 首版 AC 覆盖 | 144/144 个 R 的 AC 全范围在矩阵行中以 `AC-xx.1–AC-xx.n` 标注（首尾端点与基线 484 条 AC 的逐 R 数量一致：`AC-xx.1` 与 `AC-xx.<n>` 均出现，0 缺失） |
| 主责分布（按矩阵"主责"列首个责任人） | TSE 29 条、qa-auth 70 条、qa-proxy 61 条，合计 160；无无主需求 |
| 测试项数量 | 137 个 TC（A11、B18、C17、D14、E20、F11、G14、H4、I6、J12、K9、L1）；横切 TC-K07/K08/K09 与各 R 行交叉引用 |
| 表格结构 | 全部 Markdown 表格列数一致（脚本检查 45 个表头块，0 个错列）；已修正单元格内裸竖线与旧编号引用笔误 |
| 职责边界 | qa-auth：登录/封禁/配置/实例控制面/日志/审计/前端交互；qa-proxy：代理数据面/隧道/多客户端/断连重连/运行时生命周期/指标流量口径/回归；TSE：方案/自动化与工具/安全可靠与性能基线/最终验收（§3） |
| 契约同步（v1.1） | 已同步 `architecture.md`/`protocol.md`/`api-contract.md`/`config.md`：二进制与路径、Py stdlib+unittest harness、PowerShell 5.1/`scripts\cargo.ps1`/`curl.exe`、HPX3 v3 帧头/类型/上限、连接级 `compressionLevel`/`heartbeatIntervalSeconds`、自签证书与 PEM 规则、audit/log/metrics 存储与清理、`bans.reload`/`instance.token.rotate`/`changedFields` 审计细节、到期保留 `bannedUntil`、`gaugePeaks` 语义、`history` 错误语义、`static` 缓存/MIME/404、SSE 块计数与 60ms 间隔、R-111 衍生字段；OPEN 10 项关闭、8 项收敛为 G1/G2 动作（§10） |
| 环境/证书/多端口/隔离 | §4.1–§4.9：验收机现状（含 Rust 真实工具链路径）、`tests/` 目录（对齐 WBS：`tests/common`、`tests/e2e/{...}`、`tests/fixtures`、`tests/perf`、`tests/acceptance`）、独立进程/端口租约/双栈多源 IP、测试 PKI 与自签/CA/错配/过期/损坏、Mock Target 路由表、可控中继与 HPX3 原始探针、时间加速表、证据制品、依赖与可复现 |
| 功能/安全/异常/可靠性/性能/UI | §7 全量矩阵 + §8.1–§8.11 详细设计（封禁状态机、热加载/异常/原子、会话/CSRF 矩阵、生命周期/端口、隧道/多客户端/断连重连、数据面保真/SSE/限流/慢消费者/错误映射、指标 oracle/SQLite、UI E2E、安全探针/秘密扫描、重启/故障注入、性能基线） |
| 缺陷分级/复测/门禁 | §5（S0–S3、生命周期、复测口径、flaky、回归映射、缺陷单字段）+ §6（G0–G4、DoD） |
| 自动化入口 | §9：`scripts\cargo.ps1 test/build`、`tests\common\runner.py --tags`、`python -m unittest discover`（WBS 原生命令）、Playwright、`tests/perf/baseline.mjs`、`secret_scan.py`、`run_profile.py`/`summarize.py`/`check_matrix.py`、报告 schema、三条命令走查 |
| t12 基础设施落地（v1.2，v1.3/t24 增补） | `tests/common`（config/http_raw/pki/harness/probes/metrics_oracle/secret_scan/runner/run_suite/docker_env + README）、`tests/fixtures`（mock_target 30+ 路由/控制 API、tcp_relay 四向控制、hpx3_fixture.mjs、docker/ 五网络拓扑+Dockerfile+probe_tool+README）、`tests/acceptance`（check_matrix/summarize/run_profile/origin_guard+origin_manifest.json 64 文件/quality_scan/docker_e2e/selftest/README）；`python tests\acceptance\selftest.py` **25/25 OK**；`check_matrix.py` exit 0（160 行、144 首版、AC 端点 144/144、137 TC）；`origin_guard.py` CLEAN；`compileall` 通过。v1.3 增补：t18 修复 F-01/F-03/F-04/F-05 与后台 CLI 约定；F-02 `.dockerignore` 后续由 t20 交付并 closed；t24 增补见下行 |
| Docker 隔离网段（v1.2–v1.4） | 探测 `CLI_MISSING` → `DAEMON_UNREACHABLE` → 评审时 `READY`（docker 29.10.2 / Compose v5.8.1；实时以 `docker_env.py` 为准）；`compose config -q` 静态校验通过（7 服务、5 internal 网络、无宿主端口/privileged/socket）；t12/t18/t24 均**未构建镜像/未 up/未实跑，不记 PASS**；后台/非交互 CLI 约定已写入 §4.10/README/编排器与 selftest；**F-02 closed**：t20 交付 `new/.dockerignore`（2,538 B、27 patterns、SHA-256 `396673FA…`；t20 raw 505.29 MiB→received 2.89 MiB；SE t19 buildx 探针 180 文件/3,195,993 B≈3.05 MiB）；SE t19（round 2）needs_revision（F-01-R high、F-04-R/F-03-R/F-06 low）→ **t24 已修复**（见下行）；当前 Docker 首次实跑仍 NO-GO，待 SE round 3 复审（t25）+ TSE 验证 + PM 签署后由 PM 另派 |
| t18 修复轮（t17 findings，v1.3） | F-01：`docker_e2e.py` 登录探针 `log_result=False` → `_remember_login_secrets()` 登记 → `_log_probe()` 记录，`_sanitize` 字段级 + `_redact` 模式级/已知秘密（Cookie/CSRF/默认测试口令/临时 token）三层脱敏，compose 命令行/输出、容器日志、探针摘要、结果失败消息均脱敏；`.env` 由 `down()` 自动删除（`--keep` 例外可强制清理）；selftest `test_docker_transcript_redaction_and_temp_cleanup` 输出 `SELFTEST_F01: SESSION_COOKIE_LEAKED=False CSRF_LEAKED=False TOKEN_MASKED=True PASSWORD_LEAKED=False`、`SELFTEST_F01_ARTIFACTS: hits=0`。F-03：fixtures README / test-plan 状态与标准库措辞统一（README 状态：实时以 docker_env.py 为准；t12 仅静态/计划校验、未构建/未 up/未实跑、不记 PASS）。F-04：`validate_run_id`/`resolve_run_dir`/项目名 ≤63/`run_profile` 校验 + selftest `test_run_id_validation_and_confinement`。F-05：`harness.py`/`mock_target.py` best-effort teardown 注释。F-02 `new/.dockerignore` 当时不在 t18 范围，后由 backend-control t20 交付并 closed。selftest 25/25 OK（t19 round 2 发现 F-01-R/F-04-R 残留，见 t24 行） |
| t24 修复轮（t19 round 2 findings，v1.4） | **F-01-R（high）**：`compose(..., log_output=False)`——所有 `exec_probe()` 的 `docker compose exec -T … probe_tool.py …` 原始 stdout/stderr 不再写入 transcript（仅脱敏命令行 + `compose rc=…` + 占位 `(exec probe output suppressed; see sanitized probe summary)`）；探针结果只在 `_log_probe()` 经 `_sanitize(result)` 写入（login 先 `_remember_login_secrets` 再记录；其它探针由 `exec_probe()` 返回前记录）。`_redact()` 新增转义 JSON 模式（`\\"csrfToken\\"`、`\\"password\\"`、`\\"tunnelToken\\"`、`\\"token\\"`、`\\"X-CSRF-Token\\"`）并保留原有模式/已知秘密。selftest `raw_login` 增加真实 probe_tool 形状的 `text`（转义 JSON 响应体含 csrfToken）、`headers`、`setCookie`，用 mocked `subprocess.run` 驱动 `exec_probe()+login()` 全路径（另覆盖非登录探针），输出 `SELFTEST_F01: SESSION_COOKIE_LEAKED=False CSRF_LEAKED=False TOKEN_MASKED=True PASSWORD_LEAKED=False`、`SELFTEST_F01_TRANSCRIPT: TRANSCRIPT_LEAK_CSRF_ESCAPED=False TRANSCRIPT_LEAK_CSRF_PLAIN=False TRANSCRIPT_LEAK_COOKIE=False TRANSCRIPT_LEAK_PASSWORD=False TRANSCRIPT_LEAK_TOKEN=False`、`SELFTEST_F01_ARTIFACTS: hits=0 markers=6`。**F-04-R**：`compose_project_name()` 将 `.`/`_` 等非法字符归一为 `-`、首尾裁剪、≤63（`2026.12.20-01` → `httpx-e2e-2026-12-20-01`）；selftest 以真实 `docker compose -p … config -q` 验证 dotted run-id（并验证旧带点项目名被拒）。**F-03-R**：docker/fixtures/acceptance README 与 test-plan 统一为 t20 F-02 closed 证据（2,538 B、27 patterns、SHA-256 396673FA…；t20 raw 505.29 MiB→received 2.89 MiB；SE t19 buildx 180 文件≈3.05 MiB）、t19 round 2 needs_revision、t24 修复待 t25 复审、当前仍 NO-GO。**F-06**：`resolve_results_path()` 限定 `--results-json` 在 run_dir 或 artifacts 根内，越界 stderr + exit 2 且不写文件；selftest 覆盖越界 exit 2。**另**：`down()` 对 `_cleanup_leftovers()` 自身异常兜底（记 `cleanup leftovers check failed`、`clean=false`，不再从 finally 冒出遮蔽原始异常/阻断结果写出）。selftest 25/25 OK；compileall/check_matrix/origin_guard 通过；**未启动/构建任何容器** |
| Java 差分 E2E（v1.5 骨架，t46；R-161/JD 对齐） | 已按 SE 落档对齐 `requirements.md` v1.1 §9.1 **R-161/JD-01…JD-05/AC-161.1–AC-161.3** 与 `wbs-wave2.md` v1.2 `WP-TSE-JAVADIFF`：§8.12 重写为 R-161 验收补充矩阵（JD-01…JD-05 → AC/维度/产物，不改变 §7 主矩阵 160 行/144 首版/484 AC/137 TC 统计）+ 45 例矩阵（新增 JD-H-06/07 大小写头名/值、JD-ERR-05 响应中途断开、JD-B-06 gzip decoded_body_sha256、JD-SSE-01 incremental_delivery/timestamps）+ 8 个批准候选差异码 + 4 个 new-only 增强码（NEW_ADMIN_UI/NEW_LOGIN_BAN/NEW_CONFIG_HOT_RELOAD/NEW_METRICS_AUDIT）+ `INFO_ONLY` 9 项 + 结果分级/候选集实测要求（一致记 CONSISTENT、未列入且未获书面认可一律 REGRESSION、新增须 SE 评估+PM 书面记录）+ 隔离/清理/元数据哈希（origin HEAD、Java 副本 commit、Rust 二进制/web out SHA-256、环境版本）/证据路径 + 实跑任务清单；§6.1 G4/§6.2 DoD/§11 P5/§8.12 逐字采用 SE 最终门禁措辞（三签齐全 + Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED；强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）；`tests/acceptance/java_diff_e2e.py`：`--self-test` → `JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=207 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=False` exit 0；`--plan`/`--dry-run` exit 0（含 R-161 块、JD 覆盖、批准差异集、只读元数据/哈希）；`--preflight` exit 2（骨架 `executor_available=false`）；新增 `docs/reports/java-diff-e2e-report.md` 报告模板（NOT_RUN，非通过证据，含 JD-01…05/逐项对比表/差异清单/origin 未改/清理/签署栏）；`tests/acceptance/README.md` 同步；**未实跑**（未复制/构建 Java、未启动 JVM/Rust/容器、未写 origin）；未改 requirements/WBS/实现/其他测试资产；t46 交付待 SE/PM 复核 |
| origin 只读 | 本任务仅新增/修改 `new/docs/test-plan.md`；`git -C origin status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`、`git diff --stat` 为空（交付报告附实测） |

### 12.2 本计划不做什么（边界声明）

- 不定义/不替代 `architecture.md`、`protocol.md`、`api-contract.md`、`config.md`；本文出现的字段名、端点、状态码、路径、文件格式全部取自 `requirements.md` v1.0 与 t2 契约 v1.0，剩余 `OPEN` 项待 G1/G2 验证后由 TSE 关闭。
- 不规定具体实现（线程/异步模型、crate 内部、Next.js 组件实现细节），只规定可观察验收方法与测试基础设施选型。
- Mock Target、可控中继、PKI 生成器、oracle、扫描器、runner 属于 TSE 的测试工具（`new/tests/common`、`tests/fixtures` 等），不属于产品交付物；自 G1 起由 TSE 落地并自检，qa-auth/qa-proxy 按 §3.1 参与各自套件。

### 12.3 变更记录

| 版本 | 日期 | 作者 | 说明 |
|---|---|---|---|
| v1.0 | 2026-12-20 | TSE（t3, attempt 1） | 初版：基于 requirements v1.0 的测试策略、160 条需求—测试项—负责人矩阵（137 个 TC）、环境/证书/端口隔离/测试工具方案、缺陷分级与复测、门禁与 DoD、关键场景详细设计、自动化入口规划、OPEN-01…OPEN-18 待细化项登记 |
| v1.1 | 2026-12-20 | TSE（t3, attempt 1） | 同步 t2 契约（architecture/protocol/api-contract/config/wbs）：harness 改为 Python 3.13 stdlib+unittest、目录对齐 `tests/common` 与 WBS `tests/e2e/*`、Playwright 置于 `tests/e2e/ui/playwright`；命令改 PowerShell 5.1 + `scripts\cargo.ps1`/`curl.exe`；固化 HPX3 v3 帧头/类型/上限、连接级 compressionLevel/heartbeat、自签与 PEM 规则、审计/日志/指标存储与清理细节、`bans.reload`/`token rotate`/`changedFields`、到期保留 `bannedUntil`、`gaugePeaks` 读不清零、`history`/日志错误语义、静态缓存/MIME/404、SSE 块计数与 60ms 间隔、R-111 衍生字段；修正 SSE 事件示例为 10 字节 `data: 00\n\n` 与旧 TC 引用笔误；OPEN 10 项关闭、其余 8 项收敛为 G1/G2 动作 |
| v1.2 | 2026-12-20 | TSE（t3/t12） | 纳入用户新增硬性要求与 t12 落地：① Docker 隔离网段 E2E 能力（可选增强；保留 Windows 本机基线）——§4.10 拓扑/场景/生命周期/证据/降级/QA 复用入口，OPEN-19 记录环境 `CLI_MISSING→DAEMON_UNREACHABLE→READY`、`compose config -q` 静态校验通过、t12 未实跑（不记 PASS）、待 PM 另派实跑；② 三签门禁与质量证据（quality-gate.md v1.0）——§3.5 角色顺序、§6.1 G0–G4 三签退出条件、§6.2 DoD 增补、§6.3 四段记录/TSE 验证材料/质量命令/报告三签栏位/缺签不得通过；③ §9 增补 t12 已落地入口（selftest/check_matrix/origin_guard/summarize/run_profile/quality_scan/docker_env/docker_e2e）、`HTTPX_DOCKER_BIN`/`HTTPX_ORIGIN_DIR`、docker profile 与 `--with-quality/--with-unit/--with-docker`；④ §10 追加 OPEN-19/20 并更新计数（20 项：10 关闭、8 部分关闭、1 环境阻塞、1 质量对齐）；⑤ §11/§12 同步里程碑与自检；矩阵 R 行、TC 映射、主责分布不变 |
| v1.3 | 2026-12-20 | TSE（t12 资产补充；t18 修复轮定稿） | ① 用户 22:55 要求：新增 Docker 后台/非交互 CLI 强制约定（§4.10：仅 `compose up -d`/`down`/`ps`/`logs`/`exec -T`；`stdin=DEVNULL`+`CREATE_NO_WINDOW`；不打开/不占用 Docker Desktop GUI、不弹前台窗口/交互登录；不改 PATH，经 `HTTPX_DOCKER_BIN`/典型路径定位；容器/网络/临时 `.env` 自动清理并校验；文档/README/编排器同步）；② SE t17 评审反馈：F-01 `docker_e2e.py` transcript 三层脱敏（`_sanitize` 字段级 + `_redact` 模式级/已知秘密含默认测试口令）+ `.env` 生命周期/清理校验 + selftest 回归；F-03 README/汇总行状态与措辞修正；F-04 `--run-id` 白名单/项目名 ≤63/`--run-dir` 限定 artifacts 根（`docker_e2e.py` 与 `run_profile.py`）+ selftest 回归；F-05 `harness.py`/`mock_target.py` 清理路径 why 注释；F-02 `new/.dockerignore` 为根文件、不属 TSE tests 所有权，已记入 §4.10/OPEN-19 待 backend-control/PM 修复任务；selftest 22→25 项；矩阵 R 行/TC 映射/主责不变。t18 定稿补：F-01 登录探针改为 `log_result=False` → `_remember_login_secrets()` 登记 Cookie/CSRF → `_log_probe()` 记录脱敏摘要（先登记后记录）；selftest 回归显式输出 `SELFTEST_F01: SESSION_COOKIE_LEAKED=False CSRF_LEAKED=False TOKEN_MASKED=True PASSWORD_LEAKED=False` 并全目录扫描 artifacts `hits=0`；F-02 `.dockerignore` 明确由 backend-control 独立任务 t20 处理，不在 t18 范围；Docker 首次实跑仍 NO-GO 直至 t19 复审/三签 |
| v1.4 | 2026-12-20 | TSE（t24 修复轮，round 3） | 关闭 SE t19 round 2（`t12-test-infra-review-r2.md`）对 tests 资产的残留：① F-01-R（high）：`docker_e2e.py` 的 `compose()` 增加 `log_output: bool = True`，`exec_probe()` 以 `log_output=False` 调用（exec 探针原始 stdout/stderr 不入 transcript）；`_redact()` 新增转义 JSON 模式（`\\"csrfToken\\"`/`\\"password\\"`/`\\"tunnelToken\\"`/`\\"token\\"`/`\\"X-CSRF-Token\\"`）并保留既有模式/已知秘密；selftest 以真实 probe_tool `text` 转义 JSON 夹具 + mocked `subprocess.run` 驱动 `exec_probe()+login()` 全路径（并覆盖非登录探针与整个 artifacts 目录 secret_scan），输出 `TRANSCRIPT_LEAK_CSRF_ESCAPED=False`、cookie/password/token 均 False、`SELFTEST_F01_ARTIFACTS: hits=0 markers=6`；docker/README 同步。② F-04-R：`compose_project_name()` 归一 `.`/`_` 为 `-`（≤63、首尾字母数字），run-id 白名单仍允许 `.`（仅用于 artifacts 目录）；selftest 以真实 `docker compose -p <project> config -q` 验证带点 run-id（及旧项目名反例）。③ F-03-R：test-plan v1.4、docker/README、fixtures/README、acceptance/README 同步「F-02 已由 t20 交付并 closed（2,538 B、27 patterns、SHA-256 396673FA…；t20 raw 505.29 MiB→received 2.89 MiB；SE t19 buildx 探针 180 文件/3,195,993 B≈3.05 MiB，必需输入均在、排除目录均不在）；F-01-R/F-04-R/F-03-R/F-06 由 t24 修复；待 t25 round 3 复审 + TSE 验证 + PM 签署后 OPEN-19 才 GO；当前仍 NO-GO」；删除 docker/README「尚未创建」矛盾表述。④ F-06：`resolve_results_path()` 将 `--results-json` 约束在 run_dir 或 artifacts 根内（越界 stderr+exit 2，不写文件）；selftest 覆盖越界 exit 2。⑤ 另修：`down()` 遗留查询异常兜底（`clean=false`，不遮蔽原始异常/不阻断结果写出）。selftest 25/25 OK；未启动/构建容器；矩阵 R 行/TC 映射/主责不变 |
| v1.5 | 2026-12-21 | TSE（t46；PM 转达用户新增验收要求；SE 已落档 requirements v1.1 R-161/§9.1 与 WBS v1.2 WP-TSE-JAVADIFF） | 新增 **§8.12 Java 差分 E2E（R-161 / JD-01…JD-05 / AC-161.1–AC-161.3）**：§8.12-0 R-161 验收补充矩阵（唯一新增验收补充 R；JD-01…JD-05→AC/产物；§7 主矩阵 160 行/首版 144/AC 端点 144/144/137 TC/主责统计不变（requirements v1.1 新增 R-161 后 check_matrix requirements 侧统计为 161/145/P0=63/AC total 487，selftest 的旧断言需另派小修，见 §8.12-0））；JD-02 全部维度 45 例（新增 JD-H-06/07 大小写头名/值、JD-ERR-05 目标响应中途断开、JD-B-06 gzip 解压后语义等价、JD-SSE-01 增量到达/时间戳记录）；JD-03 8 个批准候选差异码 + 4 个 new-only 增强码（NEW_ADMIN_UI/NEW_LOGIN_BAN/NEW_CONFIG_HOT_RELOAD/NEW_METRICS_AUDIT）与 9 项 INFO_ONLY；候选差异须实测存在+依据+证据，一致记 CONSISTENT，新增须 SE 评估+PM 书面记录，未列入且未获书面认可一律 REGRESSION；NOT_RUN/BLOCKED(ENV) 不计通过；JD-04 报告模板 `docs/reports/java-diff-e2e-report.md` 与证据归档 `docs/reviews/evidence/java-diff/<run-id>/` 或 `tests/artifacts/<run-id>/java-diff/`；JD-01 只读复制 origin 到临时目录构建/运行、finally 清理、origin 前后 git+origin_guard、Rust 新 dataDir/动态端口、元数据/哈希（origin HEAD、Java 副本 commit、Rust 二进制/web out SHA-256、环境版本）；JD-05 最终门禁逐字采用 SE 措辞（**最终验收 = 三签齐全（SE/TSE/PM；docs/reviews/final-signoff.md）+ Java 差分 E2E 报告无 REGRESSION、无 NOT_RUN/BLOCKED（强制；实跑于产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过；没有可运行 Rust 产品前不得宣布完成）**），并同步 §6.1 G4/§6.2 DoD/§9 入口/§11 P5；`tests/acceptance/java_diff_e2e.py` 骨架升级（`REQUIREMENT_ID=R-161`、45 例、JD/AC 映射、分类器/元数据/门禁自检 207 检查、`--dry-run` 别名、`collect_run_metadata()`）；新增报告模板与 README 同步；**未实跑/不标通过**；t46 不改实现/其他测试资产/origin |
| v1.6 | 2026-12-21 | TSE（t125；依据 SE t123 技术裁定/PM 批准非破坏性内部文档 CR） | 澄清 AUTH_OK 仍为连接级快照；4 个请求级 AUTH_OK 缓存字段（`targetTlsInsecure`/`targetConnectTimeoutMs`/`targetResponseHeaderTimeoutMs`/`maxRequestBodyBytes`）running PATCH 实际变化时由服务端断连、既有客户端自动重连取新 AUTH_OK（≤2s，测试容差 2.2s；窗口内可能 503、旧在途终止/不重试）；`compressionLevel`/`heartbeatIntervalSeconds` 仅连接级、单独变化不得断连；`ipWhitelist`/`maxConcurrentRequests`/`name` 不强制断连；目标错误阶段边界：TCP 建连超时→504、TCP 已建立后 TLS 握手超时/失败/证书失败→502、TCP 拒连/DNS/不可达→502、响应头超时→504、hyper http1 handshake→Protocol/Internal→502（总预算仍 targetConnectTimeoutMs）；更新 §4.7 R-82/R-84 与 §8.6 E17/E19/E20 测试语义（等待重连+耗时窗口、新增 maxRequestBodyBytes/targetResponseHeaderTimeoutMs/targetConnectTimeoutMs 回归与负向说明）；requirements 原文/R-161/§8.12/主矩阵不变；详见 `docs/reviews/qa-proxy-defect-doc-cr.md` |
