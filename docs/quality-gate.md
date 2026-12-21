# Code Quality Bar 与三签评审门禁（立即生效）

| 项目 | 内容 |
|---|---|
| 文档 ID | `QG-HTTPPROXY-RUST-ADMIN` |
| 版本 | v1.0（2026-12-20，立即生效） |
| 作者 / 归属 | SE（架构负责人）牵头；TSE、PM 共同执行 |
| 依据 | 用户 2026-12-20 新增硬性验收要求（经 PM 转达）：**SE、TSE、项目经理三签才算通过**；**必须严格把控质量、代码风格、可读性、注释等内容，由 SE 牵头把关** |
| 上游 | [`requirements.md`](./requirements.md)、[`architecture.md`](./architecture.md)、[`wbs-wave2.md`](./wbs-wave2.md)、[`test-plan.md`](./test-plan.md) |
| 效力 | 与功能需求/验收口径**并列**的强制门禁；功能正确、测试全绿**不能替代**质量评审与三签。自本文件生效起，对本项目全部新增/修改的 Rust、Next.js/TypeScript、脚本、测试、文档及所有任务 review、里程碑（M0–M4）与最终验收立即适用；`origin/` 不在修改范围内（只读） |

> **一句话规则**：任何任务/里程碑/最终验收，没有 `owner 自检 + SE 代码/架构 review（verdict=pass）+ TSE 验证（passed）+ PM 最终签署` 这四段记录（其中 SE、TSE、PM 为三签），一律**不算通过**；缺一签、签的是旧快照、或存在未关闭的 blocker/high/medium finding，均视为未通过。

---

## 1. 三签门禁

### 1.1 四个环节与签名定义

| 顺序 | 环节 | 执行人 | 产出（必须结构化留痕） | 是否三签之一 |
|---|---|---|---|---|
| 0 | **owner 自检（Self-check）** | 实现 owner（编码/前端/脚本/文档作者） | 任务输出中列出：变更文件（inScope）、执行的验证命令与实际结果（`fmt`/`clippy`/`test`/`typecheck`/`lint`/`build`/自测）、质量自检清单勾选、已知限制/未决项、是否触及其他 owner 路径；**不得自评"评审通过"** | 前置必备（不是三签，但缺失则无资格进入 SE 评审） |
| 1 | **SE 代码/架构 review** | SE（架构负责人；不得是本次实现的 owner） | `kind=review` 任务：`verdict = pass \| needs_revision \| reject`；结构化 `findings[]`（id/severity/file/line/problem/requiredFix）；通过项与证据；对应 `new/docs/reviews/<task>-r<round>.md` 记录 | **签 1** |
| 2 | **TSE 验证** | TSE（可按 test-plan 组织/采信 qa-auth、qa-proxy 的独立执行结果，但由 TSE 签署验证结论） | 独立执行/复核的测试命令、环境、结果、失败明细；`acceptanceResults[]`（criterion/status/evidence）、`commandsRun[]`；对需求/AC 的追踪结论；写入任务与 `docs/reviews/` / `docs/acceptance-report.md` | **签 2** |
| 3 | **PM 最终签署** | 项目经理 | 核对前三个环节的记录与最终快照一致、无未关闭 blocker/high/medium、low 项处置明确、`origin` 未改、风险已记录后，在任务/里程碑/验收记录上签署 `pm_final_signoff = approved`（或拒绝并说明） | **签 3** |

- **三签 = SE review pass + TSE 验证通过 + PM 最终签署**。owner 自检是前置必备条件；`owner_self_check` 缺失时不得进入 SE review，更不算通过。
- 任何角色**不得代签**：owner 不能给自己写 SE/TSE/PM 签；SE 编写的文档/方案由 TSE 验证、PM 签署（SE 自检作为 owner 自检，不得给自己 SE review 签）；TSE 不能用"SE 已看过"替代自己的独立验证；PM 不能以"任务已 completed"替代三签。
- AgentTeams 任务状态 `completed` **不等于**门禁通过；门禁结论以 `gate` 记录（review 记录 + 任务结构化字段）为准。

### 1.2 顺序、阻断与适用范围

**标准顺序（不可跳步）**：
```
owner 自检（证据齐全）
   └─▶ SE 代码/架构 review（含质量/可读性/注释/风格）
          ├─ needs_revision / reject ─▶ 修复任务（owner）─▶ 新一轮 SE review（round+1）
          └─ pass ─▶ TSE 验证（独立执行/复核 test-plan 与验收矩阵）
                         ├─ failed ─▶ 修复任务（owner）─▶ SE 对受影响范围复审 ─▶ TSE 重新验证
                         └─ passed ─▶ PM 最终签署
                                        ├─ approved ─▶ 该任务/里程碑/验收"通过"
                                        └─ rejected ─▶ 退回（说明缺哪一签/哪项未满足）
```
- **SE review 未通过前，TSE 验证门不启动**（TSE/QA 可提前准备与开发测试，但不得签署"通过"）；SE review 通过而 TSE 验证失败时，该任务仍未通过，必须修复并由 TSE 复验（若修复改变质量/架构相关代码，SE 需对受影响范围复审）。
- **任何签字只对签字时的代码/文档快照有效**：SE pass 后若又修改了实现/契约/脚本，SE 签与后续 TSE 签失效，需按新快照复审/复验（轮次递增、旧轮记录保留不可篡改）。
- **适用范围（全部强制）**：
  1. 每个编码/修复/脚本/文档 WP 任务（含 WP-00…WP-11、WP-FE-0…3、缺陷修复任务）：owner 自检 → SE review pass → TSE 验证 passed → PM 最终签署。
  2. 每个 `kind=review` 评审任务（含已发生的 t6、待进行的 t7 与后续 t16 及所有 round）：评审人 SE 给出 verdict 并落 review 记录 → TSE 对评审证据/验收口径完整性进行验证（核验评审范围、命令可复现、findings 关闭证据等）→ PM 最终签署关闭；被评任务 owner 的自检记录属于前置材料。
  3. **里程碑 M0–M4**（见 `wbs-wave2.md` §0）：每个里程碑建立独立的 `reviews/milestone-Mn.md` 门禁记录，包含 owner 自检汇总、SE 评审 verdict、TSE 验证结论、PM 签署；缺一签该里程碑不得宣布达成，其后依赖任务不得解锁。
  4. **最终验收**：`docs/acceptance-report.md`（TSE）+ `docs/reviews/final-signoff.md`（三签页）必须有 SE（代码/架构质量结论与残留质量风险）、TSE（验收矩阵与测试结论）、PM（最终验收决定）三方签字；缺一签不得宣称项目通过验收。
  5. 任何"小改动/文档改动/只改注释"同样走对应门禁（可裁剪验证范围，但 SE 质量评审 + TSE 确认 + PM 签署不可省；不允许"先合入后补签"）。
- **不接受的口头/流程替代**：群里说"LGTM"、测试通过截图无命令/结果、`completed` 状态、仅 PM 口头确认、仅 SE 通过、仅 TSE 通过，均不算三签。
- **不得以"时间紧/测试已过/只是注释/后面再补"为理由降低质量门禁**；用户已明确质量、风格、可读性、注释不达标即使测试通过也不能 pass。

### 1.3 退回、修复、复审规则

| 情形 | 处理 |
|---|---|
| SE verdict = `needs_revision` | 评审任务按质量门禁要求以 `failed` 结束（附结构化 findings）；PM/调度创建或流转修复任务（owner）；修复必须覆盖全部 blocker/high/medium findings 并给出逐条关闭证据；之后进入新一轮 review（round+1，新 attempt），不得复用旧评审结论 |
| SE verdict = `reject` | 方向性/架构性不通过（越界、错误方案、严重违背契约）；停止后续验证，回到设计/任务拆分，由 SE 与 PM 重新对齐方案后再实现；旧实现不进入 TSE 验证 |
| TSE 验证 failed | 记录失败用例/缺陷编号/环境证据；PM 建修复任务；修复后先经 SE 对修改范围复审（如涉及行为/接口/质量），再交 TSE 复验；不得由 owner 自行宣布通过 |
| PM 拒绝签署 | 明确指出缺哪一签、哪项 finding 未关闭、哪份证据无效或风险未处置；补齐后重新提交签署 |
| 修复中的新问题 | 新问题按严重级别进入 findings 或新缺陷任务；不允许夹带未评审的大范围重构（超出原 WP inScope 的改动须另立任务/经 SE+PM 同意） |
| 过时/陈旧 attempt | 旧评审/验证结果只对应旧快照；被退回后旧 attempt 不得重贴为新结果；按轮次记录历史，最新结论以最新 round 为准 |
| 任何角色缺席 | 门禁未完成、不算通过；不得由其他角色代签（PM 需在简报中列明阻塞） |

### 1.4 当前生效记录（截至本文件创建时）

| 任务/里程碑 | 被评对象 | owner 自检 | SE review | TSE 验证 | PM 最终签署 | 当前结论 |
|---|---|---|---|---|---|---|
| t6 / M0（round 1） | t4 WP-00 脚手架 | t4 已 completed，但依赖结果未记录自检证据；需在 t15 输出中补齐 | **needs_revision**（t6，F-01 high / F-02 medium / F-03 low）——记录见 `reviews/t6-wp00-r1.md` | 未启动（SE 未通过前不得启动） | 未签署 | **不通过**；待 t15 修复 → t16 复审 → TSE 验证 → PM 签署 |
| t7（FE-0 review） | t5 WP-FE-0 | 由 frontend 在 t5 输出 | 待评审（须按本文件 §2/§3 全量质量检查） | 待 SE pass 后 | 待 | 未通过 |
| M0 里程碑 | WP-00 脚手架 | 同上 | 待 t16 pass | 待 TSE 确认基线/环境验证 | 待 PM 签署 | **未达成**（WP-01…WP-04 按 PM 依赖待 M0 三签后放行） |
| M1–M4、最终验收 | — | — | — | — | — | 均须按本文件执行三签 |

> 记录索引与模板见 `new/docs/reviews/README.md`。任何新评审/验证/签署均在 `new/docs/reviews/` 追加对应记录，并在 `review-log.md` 登记。

---

## 2. Code Quality Bar（通用原则）

以下为所有交付物的底线要求；**违反任一条且未按严重级别处置，SE 必须给出 finding，不得 pass**。

1. **正确性优先，但不以测试全绿替代质量**：行为满足 `requirements.md`/`api-contract.md`/`config.md`/`protocol.md`；边界/错误/安全路径同样正确；测试通过只是必要条件。
2. **无占位、无半成品**：交付范围内不得残留 `TODO`/`FIXME`/`XXX`/`HACK`（除非 SE 书面同意并登记跟进任务）、`todo!()`/`unimplemented!()`、桩函数、写死的 mock/演示数据、空实现、`panic!("not implemented")`、`console.log`/`dbg!` 调试残留、注释掉的死代码、被注释禁用的测试。WP-00 明确为"脚手架桩"的 crate 除外，但后续负责 WP 必须替换成真实实现；PA 交付时不允许仍有桩代码。
3. **无未解释死代码/未使用项**：未使用的模块/函数/类型/导入/依赖/变量一律删除；确需保留（跨 crate 公共 API、协议保留帧等）必须有文档或 why 注释说明用途；`#[allow(dead_code)]`/`eslint-disable` 等只允许最小范围、附原因并记录在评审中。
4. **命名即文档**：名称符合 Rust/TS 惯例与架构/契约术语（`ServerConfig`、`InstanceView`、`ConnectionPool`、`tunnelToken`、`pendingRestart`、`WINDOW_UPDATE` 等）；避免缩写/泛名（`data`、`tmp`、`util2`、`Manager2`、`doStuff`）；布尔用 `is_/has_/should_`；单位入名（`_ms`、`_bytes`、`_seconds`）；与 API/配置字段对应关系可读。
5. **结构与复杂度**：模块/文件职责与 `architecture.md` §4.3 对应；函数短小、单一职责、早返回减少嵌套；避免超长函数（建议 ≤80 行，超过需合理注释/拆分）、重复逻辑（提取到所属 owner 的公共函数/模块）、隐藏全局状态/随意跨层调用；跨 crate 边界不得绕过契约接口。
6. **注释解释"为什么"，不是复述"做什么"**：复杂逻辑（并发/取消/锁顺序/流控信用/原子写/zstd flush/序列化/错误映射/安全校验/超时边界/浏览器状态机/脚本 PS5.1 兼容性等）必须有 why 注释或指向规范章节（如 `protocol.md §8`、`architecture.md §9.5`、AC 编号）；不写"给 x 加 1"式废话；不保留被注释掉的旧代码；注释与代码同步，过时注释按缺陷处理。
7. **公共 API/模块文档注释**：Rust 每个模块有 `//!` 说明职责/不变量/负责 WP；公共类型/函数/trait/字段（非显而易见的）有 `///` 文档（含义、单位、错误、Panics、取消/阻塞语义）；`cargo doc --no-deps` 无警告（新增公共 API 范围）；TS 公共类型/复杂组件导出有 TSDoc 或清晰类型；文档不得误导。
8. **错误处理**：库代码返回类型化错误（`thiserror`/`Result`）；禁止在请求/配置/网络/磁盘输入上使用 `unwrap()`/`expect()`/`panic!()`/索引越界/整数溢出（用 `checked_*`/`saturating_*` 并说明）；`expect` 仅用于已证明不变量并注释；禁止吞错（`let _ =`、空 catch、`unwrap_or_default` 掩盖失败）；错误信息可定位上下文但不泄露秘密/堆栈/内部路径；对客户端映射必须与 `api-contract.md` 错误码一致。
9. **日志与秘密脱敏**：使用 `tracing` 结构化字段（`instance_id`/`request_id`/`status`/`duration_ms` 等）；禁止 `println!`/`dbg!` 作为日志（CLI 用户可见输出除外）；明确禁止在日志/审计/指标/错误/响应/静态产物出现：管理员口令、会话 ID/Cookie、CSRF token、完整 `tunnelToken`、`Authorization`/`Cookie` 值、请求/响应体原文、私钥；引用 `architecture.md` §11.5 列表；日志/审计写入失败的错误语义遵循架构。
10. **测试同样有质量**：测试独立于实现断言契约/AC（不得照抄实现或只测 happy path）；覆盖边界/错误/取消/安全/脱敏；使用临时目录/动态端口/独立 dataDir 隔离；确定性（时间用注入时钟；避免裸 `sleep` 同步；必须等待时说明原因与上限）；清理进程/文件；失败输出可诊断（命令、输入、期望 vs 实际）；不得为通过测试在生产代码开后门；测试代码遵守命名/可读性/注释要求。
11. **依赖与版本一致**：内部依赖方向严格按 `architecture.md` §4.1；外部依赖须有理由且使用 `[workspace.dependencies]` 统一主版本（见 quality finding F-03 及 §4.1 EV-08）；不引入 `reqwest`/aws-lc-rs（除非 SE 批准的 CR）；新增依赖须更新 `Cargo.lock`/`package-lock.json`。
12. **文档与代码同步**：任何行为/字段/API/配置默认值/错误码/协议帧/CLI 退出码/日志模块/脚本用法变化，必须同任务更新对应文档（`api-contract.md`/`config.md`/`protocol.md`/`architecture.md`/`README`/前端 README）；文档与实现不一致按 medium/high finding 处理；不得以代码现状倒逼测试接受未评审的契约漂移。
13. **风格机械检查必须可复现**：所有命令在最终快照上执行并把输出/退出码写入任务证据；不得只贴"通过"而无命令；格式化/lint 工具配置属于仓库交付物（可在 WP-00/WP-11/前端脚手架中配置）。
14. **可读性一票否决项（示例）**：关键并发/流控/错误分支无任何注释；大段复制粘贴；命名晦涩；模块职责混乱；被注释掉的代码/调试残留；大量无解释 `allow`；公共 API 无文档；复杂脚本无帮助/说明——即使功能通过，SE 必须判 needs_revision。

---

## 3. 分语言/交付物 Review Checklist

> 每条给出 ID、检查内容、证据/验证方式与默认严重级别（blocker/high/medium/low 的最终判定见 §4.2）。评审时逐项核对并在 review 记录中写出结论（`OK`/`N/A`/`finding 编号`）。

### 3.1 Rust（后端 crates 与二进制）

| ID | 检查项 | 证据/验证 | 违规默认级别 |
|---|---|---|---|
| RQ-01 | 格式化：`cargo fmt --all -- --check` 通过（零 diff） | 命令退出码 0 | medium |
| RQ-02 | Clippy：`cargo clippy --workspace --all-targets -- -D warnings` 零 warning（含 test targets）；不得有未解释的 `#[allow(...)]`；确需 allow 必须局部、带 `reason = "..."` 并记录 | 命令退出码 0；检查 allow 属性 | medium（未解释 allow/警告）/ high（`-D warnings` 未通过） |
| RQ-03 | 测试：`cargo test --workspace`（或本 crate）通过；新增行为有单元/集成测试覆盖正常、边界、错误、取消/并发/安全脱敏等契约要求；非仅 happy path；无 `#[ignore]` 未说明 | 命令输出与测试清单对照 AC/需求；阅读测试 | high（关键规则无测试）/ medium（测试薄弱） |
| RQ-04 | 无 `unsafe`（除非 SE 书面批准并有 `// SAFETY:` 不变量证明）；无生产路径 `unwrap/expect/panic!/unreachable!` 用于外部输入；`expect` 仅证明不变量并注释；无整数溢出/越界风险 | 检索 `unsafe|unwrap|expect|panic!|todo!|unimplemented!|dbg!` 并逐项审阅；审查边界算术 | high（可触发 panic/UB）/ medium（可证明不变量但无注释） |
| RQ-05 | 错误处理：类型化错误与传播（`?`/上下文）；无吞错、无忽略 `JoinError`/写失败/刷新失败；API 错误码/状态码/消息映射与 `api-contract.md` 一致；代理错误按 §5.2/§6.8 映射；不向客户端泄露堆栈/内部路径 | 阅读代码 + 错误路径测试 | high（错误语义错/吞错致数据错误）；medium（上下文不足） |
| RQ-06 | 文档注释：每个模块 `//!` 说明职责、边界、不变量；所有公开 API 有 `///`（含义/单位/错误/取消/阻塞/Panics）；`cargo doc --no-deps --workspace` 对新增公共 API 无警告；示例/链接有效 | 检查 lib.rs/模块头/公开项；运行 doc（如启用）；评审可读性 | medium（公共 API/复杂模块无文档） |
| RQ-07 | 注释质量：复杂逻辑有"为什么"注释（并发/取消/锁/背压/流控/原子写/zstd flush/错误映射/超时/安全）；注释与代码同步；无废话注释/注释掉的代码/过时注释 | 逐模块阅读，重点审查 §9/§6/§7/§10 实现 | medium（关键逻辑无 why 注释/过时注释）；low（零散） |
| RQ-08 | 命名与结构：命名清晰、符合惯例与契约术语；模块拆分与 `architecture.md` §4.3 一致；函数/文件规模合理；无重复逻辑；无隐藏全局可变状态；依赖注入与所有权清晰 | 阅读 diff/新文件；对照架构模块表 | medium（结构混乱/重复/命名晦涩） |
| RQ-09 | 无死代码/占位：无 `todo!`/`unimplemented!`/`TODO`/`FIXME`/桩/mock/调试输出/注释代码/未使用导入/未使用函数或模块/未使用依赖；保留公共 API 有理由 | `grep` 检索 + `cargo check`/clippy 无 unused；阅读 | medium（未解释死代码/调试残留/占位）；high（交付范围仍为桩/未实现） |
| RQ-10 | 类型与不变量：强类型/新类型避免 ID/单位混淆；配置已校验才使用；数值/字节/超时边界清晰；长度/窗口/令牌计数 overflow 安全；并发状态机状态转换显式 | 阅读类型定义与关键函数 | medium/high（视风险） |
| RQ-11 | 并发/异步正确性：不在 async worker 上阻塞/长 CPU（用 `spawn_blocking`/专用线程）；`std::sync::Mutex` 不跨 `.await`；锁顺序一致；`CancellationToken` 树正确、流 Drop 守卫发 `ABORT`；通道有界；超时/背压按架构；无泄漏 task/端口/文件句柄 | 阅读 + 单测 + 并发/取消测试；对照 §5.3/§9 | high（死锁/任务泄漏/背压破坏/丢取消） |
| RQ-12 | 可观测性与脱敏：`tracing` 结构化、模块名/字段符合架构；日志/审计/指标/错误无秘密（§11.5）；访问日志无 query/体/认证头；错误分类/计数口径正确；默认口令不出现在源码/二进制/配置/前端静态产物（README/文档/测试脚本除外） | 检索秘密标记；审阅日志语句；跑脱敏测试 | high（秘密泄露）/ medium（日志风格/字段错误） |
| RQ-13 | 依赖边界与锁文件：仅使用允许的内部方向；新外部依赖有理由、版本与 `[workspace.dependencies]` 一致；无 aws-lc-rs/reqwest（未批准）；`Cargo.lock` 已更新；`--locked` 可构建 | `cargo metadata`/`cargo tree`、阅读 Cargo.toml/lock、`--locked` 命令 | high（反向/环依赖、未批准重依赖）/ medium（版本漂移） |
| RQ-14 | 文档同步：公共类型/字段名/默认值/校验/错误码/协议帧/配置生效方式与 `api-contract.md`/`config.md`/`protocol.md`/`architecture.md` 一致；变更已同步文档或在任务中提交 CR；无静默漂移 | 对照字段/接口/测试 + diff 文档 | high（契约不一致）/ medium（文档滞后） |
| RQ-15 | 变更范围与提交卫生：只改本 WP `inScope` 路径（跨 owner 文件需对方同意并在输出说明）；不修改 `origin/`；未手改生成物（`Cargo.lock` 由 cargo 生成）；不夹带无关重构/格式大改；任务输出含变更文件与全部验证命令结果 | `git`/文件清单对照 WBS inScope；审阅 diff | high（越界改他人实现/碰 origin）/ medium（夹带无关改动） |

**Rust 质量命令（官方形式，Windows PowerShell 5.1；在 `D:\proxy\new`）**：
```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked
# 可按 WP 范围替换为 -p <crate>；三签证据必须为最终快照上的实际输出/退出码
```
> **PS 5.1 注意**：`clippy ... -- -D warnings` 必须用上面的 `powershell -File scripts\cargo.ps1 ...` 子进程形式（实测在会话内 `& .\scripts\cargo.ps1 ... -- -D warnings` 会因 PowerShell 吞掉 `--` 而把 `-D` 传给 cargo 报 `unexpected argument '-D'`；这不是代码问题，是调用方式问题）。`cargo fmt` 的 `-- --check` 在会话内可工作，但统一用子进程形式最稳。2026-12-20 基线实测：`fmt --all -- --check` exit 0；`clippy --workspace --all-targets -- -D warnings` exit 0（0 warnings）；后续各 WP 必须保持零警告并附带实际输出。

### 3.2 Next.js / TypeScript（`web/`）

| ID | 检查项 | 证据/验证 | 违规默认级别 |
|---|---|---|---|
| FE-01 | TypeScript 严格模式（`strict: true`、无隐式 any、`noUncheckedIndexedAccess` 等合理严格项）；`npm run typecheck` exit 0；无未解释 `@ts-ignore`/大量 `as any`/非空断言滥用 | 命令 + tsconfig + 检索 `any`/`@ts-ignore`/`!` | high（typecheck 失败）/ medium（类型逃逸） |
| FE-02 | Lint：`package.json` 提供 `lint` 脚本（ESLint 或经 SE 同意的等价工具），配置覆盖 TS/React/Next 基本规则，`npm run lint` 零 error 零 warning（或 `--max-warnings=0`）；禁用规则须局部注释说明 | 命令 + lint 配置；检查 disable 注释 | medium（未配置/有警告）/ high（lint 失败或大量禁用） |
| FE-03 | 构建：`npm ci` 可复现；`npm run build` 成功产出 `web/out/index.html` 与 `_next/static/*`；无 SSR/Node 运行时依赖；无外网 CDN/字体/脚本请求；静态导出产物不含默认口令/令牌/会话 | 命令 + 产物检查；`Select-String Liang12123` 为 0 | high（构建失败/静态产物含秘密/需 Node 运行） |
| FE-04 | 类型契约：`src/lib/types.ts` 与 `api-contract.md` 逐字段一致（camelCase、可空、枚举）；API 响应解析/错误信封统一处理；无 `any` 未经批准；无写死假数据/演示数据；不存在的字段不得臆造 | 对照 api-contract 与 DTO；评审 | high（契约不符）/ medium（类型宽松/假数据） |
| FE-05 | 秘密与存储：不硬编码默认口令/token；不在 `localStorage`/`sessionStorage`/IndexedDB/URL 持久化口令、会话、CSRF、令牌；`csrfToken` 仅内存；不使用 `dangerouslySetInnerHTML`；不打印敏感值到 console | 检索 + 浏览器检查 | high（秘密硬编码/持久化敏感值） |
| FE-06 | 数据层：所有 API 调用集中在 `lib/api.ts`（同源相对 `/api`）；变更请求携带 `X-CSRF-Token`；401 统一跳登录/清登录态；错误信封解析到 `details[]`；无散落裸 `fetch`；无被静默吞掉的错误（空 catch） | 阅读 `api.ts` 与页面调用；检索 fetch/console | medium（绕过统一层/吞错） |
| FE-07 | 组件与代码质量：组件/文件职责清晰、命名有意义、props 类型化；无未使用组件/导出/死代码/注释掉的代码/调试残留（`console.log`/`debugger`）；页面不过度臃肿；复杂交互（轮询防重入、倒计时、401 跳转、表单状态、SSE 无但轮询有）有 why 注释；错误/加载/空态处理完整 | 阅读组件/页面；检索 console/debugger/TODO | medium（可读性/死代码/无注释）；high（逻辑错误） |
| FE-08 | 交互与可访问性：中文标签与可访问名称（label/htmlFor）；按钮 loading/disabled 防重复提交；空输入拦截；错误提示不丢表单；危险操作二次确认；轮询/刷新失败显示错误条且保留数据；键盘可操作；不白屏/无未捕获 promise rejection | 阅读 + 浏览器/QA 验证 | medium（可访问性/状态缺陷）/ high（白屏/崩溃） |
| FE-09 | 结构与样式：页面路由/组件目录符合 `architecture.md` §10.5；公共格式化/轮询/错误组件复用；样式组织清晰（全局变量/CSS Modules 等一致）；无无用 CSS；桌面 ≥1366×768 布局不遮挡 | 阅读 + 浏览器尺寸检查 | low/medium |
| FE-10 | 依赖与文档：`package-lock.json` 提交且 `npm ci` 成功；仅声明必要依赖（无多余 UI/图表库）；`web/README` 或根 README 的构建说明与实际一致；无占位页面/`Under construction` | 命令 + 阅读 | medium |

**前端质量命令（在 `D:\proxy\new\web`，PowerShell 5.1）**：
```powershell
npm ci
npm run typecheck
npm run lint        # FE-0 起必须提供；输出零 error 零 warning
npm run build
```
> 若 `lint` 所需包因网络/版本暂不可用，owner 必须在自检输出说明并先经 SE 同意替代静态检查（例如 `tsc --noEmit` + 明确 lint 清单人工检查），不得静默省略。

### 3.3 脚本（PowerShell / Python / 其他工具脚本）

| ID | 检查项 | 证据/验证 | 违规默认级别 |
|---|---|---|---|
| SC-01 | PowerShell 5.1 兼容：`#requires -Version 5.1`（或等效）；不使用 `pwsh` 7 专属参数/语法；经 `powershell -NoProfile -ExecutionPolicy Bypass -File <script>` 可运行；`curl.exe` 等外部依赖已声明 | 子进程实测 + 语法检查 | high（脚本在目标环境不可用） |
| SC-02 | 原生命令 stderr 与错误处理：不得因 `$ErrorActionPreference='Stop'` 把原生命令的 stderr（如 cargo `Finished …`）误判为异常；原生调用局部 `Continue`/等效；`$LASTEXITCODE` 准确透传；会话内 `& script 2>&1` 与子进程两种调用方式都不误报 | 实测成功/失败退出码；回归命令（参考 t6 F-01/F-02） | high（误报/吞退出码） |
| SC-03 | 严格与健壮：`Set-StrictMode -Version Latest`；检查每步 `$LASTEXITCODE`/异常；错误信息带上下文；路径用 `-LiteralPath` 并支持空格/中文；临时文件/目录唯一；端口/进程清理在 `finally`；超时控制；不无限等待 | 阅读 + 异常路径实测 | medium（清理/健壮性） |
| SC-04 | 安全性：脚本内不硬编码口令/token/私钥；不打印敏感值；不执行未校验路径的删除/覆盖（尤其绝不触碰 `origin/`）；不修改他人路径/生产数据；测试脚本仅操作临时目录与自有进程 | 阅读；检索外部路径/删除/RM | high（破坏性/泄密） |
| SC-05 | 可读与文档：脚本头部 Synopsis/Description/示例/参数说明；复杂 PS 兼容性/退出码逻辑有 why 注释；变量/函数命名清晰；无死代码/注释掉的代码/TODO；Python 脚本：类型标注（可行处）、无裸 `except`、资源 `with`/清理、超时、可重复运行 | 阅读 | medium（无说明/难维护）；low（风格） |

### 3.4 测试代码质量（TSE / qa-auth / qa-proxy）

| ID | 检查项 | 证据/验证 | 违规默认级别 |
|---|---|---|---|
| TQ-01 | 断言来自需求/AC/契约（独立 oracle），不复刻实现逻辑；覆盖正常/边界/错误/取消/安全/脱敏；不得为通过而放宽断言或跳过失败用例（skip/xfail 需注明理由并 SE/PM 知情） | 审阅用例与追踪矩阵 | high（弱断言/掩盖失败） |
| TQ-02 | 确定性/隔离：每用例/模块独立 `dataDir`、临时目录、动态端口；清理进程与资源；时间相关用注入时钟或热加载（避免无谓长等待）；等待采用轮询上限而非固定长 sleep；并发用例可重复稳定 | 审阅 + 重复运行 | medium（不稳定/污染） |
| TQ-03 | 可诊断与可复现：失败输出含命令、期望/实际、日志/请求 id；一键入口与文档一致；不依赖未声明环境（Python 包/浏览器驱动需在文档注明安装方式）；测试用证书/夹具集中管理 | 运行失败场景/阅读 | medium |
| TQ-04 | 测试代码风格：命名清晰、结构（fixtures/helpers）合理、无重复拷贝大段逻辑、无调试残留/死代码/空测试；敏感标记（秘密扫描用）仅用于测试夹具；测试本身不泄露真实口令以外的秘密 | 阅读 | low/medium |

### 3.5 文档与评审记录（SE 维护的基线文档、README、test-plan、acceptance-report、reviews）

| ID | 检查项 | 证据/验证 | 违规默认级别 |
|---|---|---|---|
| DQ-01 | 内容准确：命令/字段/默认值/状态码/错误码/路径与实际实现及上游基线一致；示例可执行；无过期链接/章节引用；与 `requirements.md` 的 R/AC 编号可追踪 | 对照实现/测试/README；抽查命令 | high（误导实现/验收）/ medium（局部过期） |
| DQ-02 | 完整性：交付范围内无占位/TODO/"待补"/空章节（明确标注"规划/后续 WP"并可追溯到任务者除外）；变更记录/版本递增；评审记录包含范围快照、三签状态、findings 与关闭证据 | 阅读 + 索引检查 | medium（缺记录/占位） |
| DQ-03 | 可读性：结构清晰（标题层级、表格/清单）、术语一致、中文表述准确、代码块标注语言、避免大段重复；关键决策写理由与影响 | 阅读 | low/medium |
| DQ-04 | 秘密与证据：文档按需可记载默认登录凭据（仅 `README`/`docs` 说明，R-14 允许），但不得把真实测试证据中的会话/令牌/秘密原样贴入公开产物；日志/报告中的秘密须掩码；`origin` 未修改证据随最终验收记录 | 检索 + 对照 | high（泄露秘密）/ medium（证据缺失） |

---

## 4. 严重级别、通过规则与 Verdict

### 4.1 Finding 必填字段（与 AgentTeams 结构一致）
`id`（F-xx，评审内唯一）、`severity`（blocker/high/medium/low）、`file`（仓库相对路径）、`line`（可选但定位类尽量给）、`problem`（现象 + 为什么违反规范/哪个 RQ/AC/§）、`requiredFix`（可执行的修复要求 + 需要的回归验证）。每条 finding 需在复审记录中标注 `resolved: true/false` 与证据；未关闭即阻断 pass。

### 4.2 严重级别定义

| 级别 | 定义（示例） | 是否阻断 pass |
|---|---|---|
| **blocker** | 安全漏洞/秘密泄露；数据损坏/丢失；越权/破坏 `origin` 或他人 inScope；架构方向性错误（依赖反向/环、私自改契约、引入禁用重依赖）；无法构建/运行；核心功能缺失/桩未实现；伪造/跳过测试或证据 | 是 |
| **high** | 功能/契约/错误码/协议/配置默认值/校验与基线不一致；关键需求/AC 无测试或测试弱断言；并发/取消/背压/资源泄漏/确定性缺陷；脚本误报/吞失败（如 t6 F-01）；`-D warnings`/typecheck/build 失败；关键复杂逻辑无注释或公共 API 无文档且影响维护；大量死代码/占位 | 是 |
| **medium** | 可读性/结构/命名/重复逻辑明显不足；why 注释缺失（非关键但复杂）、过时注释；未解释 allow/类型逃逸；日志风格/字段不规范；测试隔离/清理不足；文档局部滞后或占位；可访问性/状态缺陷；未统一的依赖版本 | 是（修复或按 §4.4 记录经 SE+PM 同意的低风险处置；默认必须修复） |
| **low** | 轻微命名/排版/注释措辞/非关键文档润色/可选改进 | 不单独阻断，但需在记录中明确"修复"或"接受（理由）" |

### 4.3 Verdict 定义（SE review）
- **`pass`**：无未关闭的 blocker/high/medium；全部 low 已修复或有明确处置记录；RQ/FE/SC/TQ/DQ 清单逐项核对无遗漏；证据命令在最终快照上真实通过；文档同步完成；范围/所有权合规。**测试通过但质量/可读性/注释不达标 → 不得 pass**。
- **`needs_revision`**：存在可通过修复解决的 blocker/high/medium（含质量项）；给出逐条 findings 与 requiredFix/回归要求；评审任务以 `failed` 结束并流转修复/复审。不得用"先 pass 后补注释/后补测试"。
- **`reject`**：方向性错误、根本违背架构/契约/安全边界、需要重新设计或重做；停止后续验证并退回 SE+PM 对齐方案。
- 评审结论为 `needs_revision`/`reject` 时，**TSE 验证门不启动**（TSE 可继续准备测试资产，但不得签通过）；修复完成并获 SE `pass` 后进入 TSE 验证；TSE 不通过 → 修复 → 必要时 SE 复审 → TSE 复验 → PM 签署。

### 4.4 低风险处置与"不得放水"
- 仅 `low` 级可由 SE 与 PM 共同在评审记录中写明"接受（理由）"，且不得累积成趋势；`medium` 及以上必须修复（不得以"测试已过"豁免）。用户硬性要求下，SE 对质量/可读性/注释的 medium+ finding 具有否决权；PM 不得单独推翻。
- 评审人应亲自阅读 diff/新增文件与关键路径，不得只看测试报告或摘要；对大型实现按模块抽查 + 全量质量命令 + 高风险路径逐行审阅（安全、认证、封禁热加载、实例生命周期、流控/取消、配置校验、脚本退出码）。
- 任何"为了赶进度先通过、质量后补"的请求，评审人应拒绝并在记录中标注。

---

## 5. 三签操作说明（各角色）

### 5.1 Owner 自检（每个 WP/修复任务完成前）
1. 只修改自己 `inScope` 路径；`git`/文件清单确认未碰 `origin/`、未碰他人实现；若确需跨路径已获对方同意并在输出说明。
2. 运行并记录：Rust `fmt`/`clippy -D warnings`/`test`（+按 WP 的 build/`--locked`）；前端 `typecheck`/`lint`/`build`；脚本自测与回归；按 WP verify 命令与冒烟。把**命令与真实输出摘要/退出码**写入任务输出；不得只写"通过"。
3. 对照 §2/§3 自查：无占位/死代码/调试残留；公共 API/模块文档；关键逻辑 why 注释；错误处理/秘密脱敏；测试覆盖；文档同步；依赖边界。
4. 在任务输出写"已知限制/未决项/需要的评审关注点"；等待 SE review，不自行认定通过。

### 5.2 SE 评审（评审任务 owner=SE）
1. 先核对范围与快照：被评任务/attempt、变更文件列表、是否 inScope、origin 未改、是否旧 attempt 重贴。
2. 核对 owner 自检证据是否齐全；不齐 → 直接 needs_revision（要求补齐）或标注缺失（视是否影响判断）。
3. 运行/复核机械检查（或核对 owner 输出与自己在最终快照上的复跑）：`fmt`、`clippy -D warnings`、`test`、前端 `typecheck`/`lint`/`build`、脚本回归；注意使用修正后的官方调用方式（§3.1 注）。
4. 逐项走 §3 对应清单 + §2 原则；重点审阅高风险模块的代码、注释、命名、错误处理、并发/取消、脱敏、文档一致性；不要只读摘要。
5. 输出结构化 findings（含 file/line/requiredFix）与 verdict；`pass` 条件严格按 §4.3；在 `new/docs/reviews/<task>-r<round>.md` 记录；更新 `review-log.md`。
6. `needs_revision`/`reject` → 任务置 failed 并消息 captain/owner；修复后按新 round 复审，旧轮记录保留。

### 5.3 TSE 验证（SE pass 之后）
1. 依据 `test-plan.md` 与验收矩阵，在最终快照上独立执行/复核（可采信 qa-auth/qa-proxy 的原始命令输出与缺陷单，但由 TSE 对结论负责）；记录环境、命令、退出码、通过/失败/未执行与证据位置。
2. 核对 R/AC 覆盖与缺陷关闭；对 P0 核心主链路独立抽检；P2 未达标需明确记录；任何 P0/P1 未解释失败 → 不签通过。
3. 验证结论写入任务 `acceptanceResults[]`/`commandsRun[]` 与 `docs/reviews/`（或 acceptance-report）；若 SE pass 后代码又有改动 → 退回 SE 复审后再验。
4. TSE 验证通过 = 第二签；不代替 PM 最终签署。

### 5.4 PM 最终签署
1. 确认三份材料齐全且对应最终快照：owner 自检、SE `pass` 记录（findings 全部关闭/处置）、TSE `passed` 记录；缺一不签。
2. 确认 `origin/` 未修改、`new/` 外无本项目改动、变更范围符合任务/里程碑、风险与遗留项已登记。
3. 在任务/里程碑/验收记录签署：`pm_final_signoff: approved`（附时间/结论/遗留 low 处置）；写入 `reviews/review-log.md` 与对应 milestone/final-signoff；只有三签齐全才可在简报/验收报告称"通过"。
4. 任一环节不满足 → 拒绝签署并列出缺项，退回对应环节；不得以 PM 权限代签 SE/TSE。

---

## 6. 三签记录模板与存放

### 6.1 存放规则
- 目录：`new/docs/reviews/`（SE 维护索引与评审记录；TSE/PM 可在各自门禁记录中签署；任何签署只追加/更新本人字段，不改他人签字内容）。
- 命名：任务评审 `t<任务号>-<scope>-r<round>.md`（如 `t6-wp00-r1.md`）；里程碑 `milestone-M0.md`…`milestone-M4.md`；最终 `final-signoff.md`；总索引 `review-log.md`。
- 每次 round 新文件或明确分节追加；历史轮次不可删除/改写结论（只能追加后续轮次）。

### 6.2 任务评审记录模板（复制使用）

```markdown
# Review Record — <task-id> · <WP/范围> · round <n>

- 被评审任务：<t4 / WP-00 …>（owner：<name>，attempt：<id>）
- 评审任务：<t6 …>（reviewer：SE，attempt：<id>）
- TSE 验证任务：<id 或 待创建>
- 快照：日期/时间；变更文件清单（或 git 快照标识）；origin 状态：status 空 / HEAD=<sha>
- 适用门禁：quality-gate.md v1.0（三签）

## 1. Owner 自检（前置材料）
- 自检人/任务：…；命令与结果：…（或注明缺失，需补齐）
- 质量自检（RQ/FE/SC/TQ/DQ）摘要：…

## 2. SE 代码/架构 review（签 1）
- Verdict：pass | needs_revision | reject
- 通过项（证据）：…
- Findings：
  | id | severity | file:line | problem | requiredFix | 状态（open/resolved+证据） |
  |---|---|---|---|---|---|
- 质量清单核对：RQ-xx OK/N/A/finding；FE-xx；SC-xx；TQ-xx；DQ-xx
- 评审执行命令与结果：…

## 3. TSE 验证（签 2）
- 结论：passed | failed | not_started（SE 未 pass 前不得开始）
- 验证任务/命令/结果/证据位置/失败项：…

## 4. PM 最终签署（签 3）
- 结论：approved | rejected | pending
- 核对：三签齐全/最终快照一致/无未关闭 blocker-high-medium/low 处置/origin 未改/风险记录
- 签署人/时间/备注：…

## 5. Gate 结论
- overall：PASSED（仅当以上三签齐全且 findings 无阻断）| NOT PASSED（原因）
- 后续任务/轮次：…
```

### 6.3 里程碑/最终验收记录
- `milestone-Mn.md`：列范围（涉及 WP/任务）、owner 自检汇总、SE 对里程碑整体的评审结论（质量/架构/契约一致性）、TSE 对里程碑验收证据的结论、PM 签署；任何 WP 未完成三签的里程碑不得 PASSED。
- `final-signoff.md`：引用 `acceptance-report.md` 与 `review-log.md`；SE 签署"代码/架构质量结论与残留质量风险"、TSE 签署"验收矩阵/测试结论"、PM 签署"最终验收决定"；三者缺一不得宣称通过。

---

## 7. 自动化质量命令与当前基线（2026-12-20）

> 以下命令均在 `D:\proxy\new`、Windows PowerShell 5.1 下执行；Rust 经 `scripts/cargo.ps1`；**官方调用形式是子进程 `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 ...`**（`clippy -- -D warnings` 必须用此形式，原因见 §3.1 注）。证据必须来自最终快照，贴出实际输出/退出码。

| 范围 | 命令 | 当前基线（2026-12-20，WP-00 桩状态） |
|---|---|---|
| Rust 格式 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 fmt --all -- --check` | exit 0 |
| Rust lint | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 clippy --workspace --all-targets -- -D warnings` | exit 0（0 warnings；已实测；工具链 clippy 0.1.100 / rustfmt 1.11.0） |
| Rust 测试 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test --workspace` | 0 tests（桩）；exit 0 |
| Rust 发布构建 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 build --release --locked` | WP 实现到位后必跑；`--locked` 必须通过 |
| 脚手架脚本 | `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify.ps1` | 待 t15 修复 in-process stderr 问题后保持官方形式 exit 0；修复后另需 `& .\scripts\cargo.ps1 ... 2>&1` 回归 |
| 前端 | `cd web; npm ci; npm run typecheck; npm run lint; npm run build` | 由 WP-FE-0 起执行；`lint` 脚本为 FE-0 交付项（见 FE-02） |
| 文档 | SE 按 §3.5 审阅；`review-log.md` 索引核对 | 每次评审/里程碑/验收时更新 |

**给 owner 的建议**：`scripts/verify.ps1`（backend-control 维护）在对应 crate/WP 落地后应逐步纳入 `fmt --check`、`clippy -D warnings`、`test`、前端 `typecheck/lint/build`（由 WP-11/各 owner 扩展时保持官方子进程调用并保留既有步骤）；WD 证据仍以本表命令在最终快照上的直接输出为准。

---

## 8. 生效与变更记录

- 本文件自 2026-12-20 创建起**立即生效**，覆盖已在进行与后续全部 review（t6 的复审 t16、t7 及此后所有 round）、WP 任务、里程碑与最终验收；与 `wbs-wave2.md` 的 DoD/三签门禁、`architecture.md` §1.4/§13.3、`docs/reviews/` 记录配套使用。
- 任何质量标准的放宽/裁剪须由用户明确要求或在评审记录中由 SE+PM 共同记录例外（不得由 owner/TSE 单方决定）；新增检查项由 SE 更新本文件并递增版本号。

| 版本 | 日期 | 作者 | 说明 |
|---|---|---|---|
| v1.0 | 2026-12-20 | SE（架构负责人） | 按用户新增硬性验收要求建立 Code Quality Bar + 三签门禁（owner 自检 → SE review → TSE 验证 → PM 最终签署），覆盖 Rust/Next.js/TS/脚本/测试/文档，纳入 WBS/DoD 与评审记录 |