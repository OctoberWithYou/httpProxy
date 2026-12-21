# SE 技术裁定 — Java 差分 E2E 预跑 t105：echo 三例 raw `body_sha256` 比较口径

| 项 | 内容 |
|---|---|
| 裁定任务 | `t106`（SE 独立技术裁定；差异口径负责人；PM 转交） |
| 裁定对象 | TSE t105 阶段 B 预跑 `20261221-1418-t105-java-diff-preliminary` 的 JD-M-02 / JD-B-02 / JD-B-05 三个 `REGRESSION` |
| 裁定日期 | 2026-12-21（Asia/Shanghai） |
| 裁定范围 | 仅 echo 类三例 raw response `body_sha256` 比较口径与最小可审计修正；不改生产/测试脚本/矩阵/README/origin；不代签 PM，不改 R-161/JD-03/允许差异集 |
| 输出 | 本文件（`new/docs/reviews/java-diff-echo-oracle-se-ruling.md`，t106 唯一写入）；**不修改** `new/docs/reviews/review-log.md`、`new/docs/test-plan.md`、`tests/**`、`docs/reports/**`、`origin/**` |
| 关联 | requirements.md v1.1 §9.1 R-161/JD-01…JD-05/AC-161.1–161.3；test-plan.md §8.12；t105 预跑产物；PM 将据本裁定修订 t105/后续 TSE 指令 |

## 0. 裁定摘要（结论先行）

1. **同意 TSE 的归类**：JD-M-02、JD-B-02、JD-B-05 的 raw response `body_sha256` 差异是 **oracle/矩阵比较口径误用**（对含动态时间戳且回显客户端各异请求头的 `/echo` JSON 整包做哈希比较），**不是 Rust 产品回归**。两侧 `status`、`echo_method`、`echo_body_len`、`echo_body_sha256`、`echo_host_matches_target`、`target_raw_target`、`resp_content_type_value` 等稳定语义事实全部一致，`rust_expect` 全部满足，`rust_violations=[]`、`missing_facts=[]`；仅有 raw `body_sha256` 一项差异。
2. **TSE 在旧矩阵下判 `REGRESSION` 是忠实执行，不是误报/失职**：旧 `compare` 明确包含 `body_sha256`，且无任何允许差异码覆盖；TSE 未临时放宽，正确交 SE/PM 裁定。旧 t105 产物保持原样（历史、preliminary/notFinal），不得改写。
3. **裁定采用方案 A（仅移除三例的 raw `body_sha256` 比较维度），并强制补齐/保留稳定语义断言**；不采用规范化哈希（B），不新增允许差异码（C）。**这三个 case 经授权修正矩阵并重跑（或作为补充的离线重评）后应判 `CONSISTENT`，不是 `INTENTIONAL_DIFFERENCE`，也不是 `REGRESSION`；不进入 `allowed_differences`。**
4. **不修改 R-161/JD-03/批准的有意差异集**：8 个 `ALLOWED_DIFFERENCES` 不变（不增不减），`evaluate_case()` 分级算法不变，requirements/wbs 不改；只修正 `tests/acceptance/java_diff_e2e.py` 中这三例的 `compare`（及必要的 `rust_expect` 强化、自检）并同步 test-plan §8.12、acceptance README、报告模板的操作口径与证据记录。
5. **影响范围仅这 3 例**：45 例中只有 JD-M-02/JD-B-02/JD-B-05 同时使用 `/echo` 回显并比较 raw `body_sha256`；其余 11 个 `/echo` 用例不比较 raw 哈希，另外 10 个比较 raw `body_sha256` 的用例目标是确定性字节端点（必须保留整包哈希，不得连带削弱）。
6. **对门禁**：t105 预跑是 `PRELIMINARY/NOT_FINAL`（`isFinal=false`、`finalGateStatus=PRELIMINARY_NOT_FINAL`），其 exit 1 不构成最终门禁失败，也不能作为最终通过证据。授权修正后：新预跑预期 **CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0、exit 0**（仍标 PRELIMINARY/NOT_FINAL）；最终阶段 C 必须在最终签收 RC 的 release server/client + 固定 web/out 上全新重跑 45 例，零 REGRESSION/NOT_RUN/BLOCKED、按 JD-04 出正式报告、仍须三签与 PM 签 3，方可通过 JD-05。

## 1. 被审输入与哈希（只读核验）

### 1.1 预跑产物（历史证据，SE 未改写）
根目录 `D:\proxy\new\tests\artifacts\20261221-1418-t105-java-diff-preliminary\java-diff\`。

| 文件（相对产物根） | 大小 | SHA-256（完整） |
|---|---:|---|
| `java-diff-results.json` | 340,473 | `054403aaf219e99741f4366a0d90dc10d3eadf55d23d571ee6396742f386cd58` |
| `java-diff-report.md` | 8,484 | `3852d02e6e1425f4113cb9c3689875308ff3ebca32e148056bee422cfe8f7a19` |
| `transcript.log` | 20,818 | `3f83dee1d7701f24e2b77350dfd57f093e2c9421a0a38077a29f1972f25e401d` |
| `origin-guard-before.json` | 270 | `87073b53511c80877b002f7107b81f2c2117fa99cc338017f199ea3ab6463981` |
| `origin-guard-after.json` | 270 | `8c67540d55aa4dcfcd0f5dbe7c8d6dbaba7cbfa559a8a97f2a0c5413c40d7099` |
| `cases/JD-M-02/JD-M-02-java.json` | 2,122 | `615bfc4c90ad748e1afae423b24863a0bfec877a79db7ba9243c996e11183189` |
| `cases/JD-M-02/JD-M-02-rust.json` | 2,376 | `49ad708dabea2c9211fee539074ea6c1a248164af08d019c8a9eadae618df8b2` |
| `cases/JD-B-02/JD-B-02-java.json` | 2,122 | `14339dc7b789a2433831344be2064de7f17a405407c0a2220a4b5ca85a68c165` |
| `cases/JD-B-02/JD-B-02-rust.json` | 2,370 | `5126b81258afffbca8c41301c3f448bff33c49f9bbd7a0be6d10b966f866fe2c` |
| `cases/JD-B-05/JD-B-05-java.json` | 2,132 | `2f2f419a532886c765430feaa96fbec1da23e82e88761ee0a87efbb833341f7f` |
| `cases/JD-B-05/JD-B-05-rust.json` | 2,388 | `1c0eb8c8f72980a6e194ea461af90fb5b512772fae593fdcb5672dd5436e9a5c` |

产物 `summary`（`java-diff-results.json`）：`runId=20261221-1418-t105-java-diff-preliminary`，`stage="WP-TSE-JAVADIFF stage B (PRELIMINARY run; NOT_FINAL; not R-161 final gate/final acceptance)"`，`preliminary=true`、`notFinal=true`、`isFinal=false`、`finalGateStatus=PRELIMINARY_NOT_FINAL`，`startedAt=2026-12-21T14:17:35+08:00`、`finishedAt=2026-12-21T14:25:10+08:00`，`matrix={totalCases:45, selectedCases:45, notSelected:[]}`，`counts={CONSISTENT:31, INTENTIONAL_DIFFERENCE:11, REGRESSION:3, NOT_RUN:0, BLOCKED(ENV):0}`，`exitCode=1`；`checks=[origin_unchanged_clean_before_and_after:true, own_pids_terminated:true]`。全部 45 例均有 java/rust 观察 JSON 与日志；`origin` 前后 clean、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。

### 1.2 被审实现/文档输入（只读）

| 文件 | 大小 | SHA-256（完整） |
|---|---:|---|
| `tests/fixtures/mock_target.py` | 33,617 | `f21a1a68f9fd38260e967294156da04bbe01f2d09b05b8eadbd3b6f8367a2679` |
| `tests/acceptance/java_diff_e2e.py` | 63,777 | `460a7553ec72e24ee627f52c63b45365c9433641a1a3bb2c6a86f9125142fb19` |
| `tests/acceptance/java_diff_runner.py` | 67,728 | `09f7b1a3c021b20fee634d4ff113ae69897ed9b2669c3ed8ea313b4e699b3ab5` |
| `docs/test-plan.md` | 386,114 | `f6b1fd0fb43055f48a880bd29a9b1f91463c59f1144b5e73acd06fbb9f79f4d3` |
| `tests/acceptance/README.md` | 30,641 | `a49d5671ec4398cfc5cd682701be3746b0e281cd7c750880d5e0f849f6acf147` |
| `docs/reports/java-diff-e2e-report.md` | 17,207 | `977db0aa41a5bdcac2520ffb01724a5e1c288f9ab360f18b2487e46c23aed1d0` |
| `docs/requirements.md` | 270,788 | `71f94d6bc6e03e0dff10deb4a3c698a6fd04869fb99f842de1ac3cdd4f14c8cf` |

## 2. 独立事实核验

### 2.1 三例的原始观察与差异字段（来自各自 java/rust JSON 与结果 JSON，交叉一致）

| 字段 | JD-M-02 Java | JD-M-02 Rust | JD-B-02 Java | JD-B-02 Rust | JD-B-05 Java | JD-B-05 Rust |
|---|---:|---:|---:|---:|---:|---:|
| 输入 | POST `/echo?case=jd-m-02`，`text:hello-java-diff`（15B） | 同左 | POST `/echo?case=jd-b-03`，空体 | 同左 | POST `/echo?case=jd-b-05`，`bytes:8388608:20261221` | 同左 |
| `status` | 200 | 200 | 200 | 200 | 200 | 200 |
| `body_len`（raw 响应） | 463 | 293 | 461 | 268 | 473 | 303 |
| `body_sha256`（raw 响应） | `5c4574ba…d487238` | `c46937f3…cd35d8b7` | `cad1913f…e1d559c` | `a444c0c3…0a809d2` | `d94c4e7b…8acc415` | `4a6aeed2…203d269` |
| `echo_method` | POST | POST | POST | POST | POST | POST |
| `echo_body_len` | 15 | 15 | 0 | 0 | 8,388,608 | 8,388,608 |
| `echo_body_sha256` | `779d2f8e…803a5bbc` | `779d2f8e…803a5bbc` | `e3b0c442…2b855` | `e3b0c442…2b855` | `b1fd002a…a94acb` | `b1fd002a…a94acb` |
| `echo_host` | 127.0.0.1:11098 | 127.0.0.1:11098 | 127.0.0.1:11098 | 127.0.0.1:11098 | 127.0.0.1:11098 | 127.0.0.1:11098 |
| `echo_host_matches_target` | true | true | true | true | true | true |
| `target_raw_target` | `/echo?case=jd-m-02` | 同左 | `/echo?case=jd-b-03` | 同左 | `/echo?case=jd-b-05` | 同左 |
| `resp_content_type_value` | application/json | application/json | application/json | application/json | application/json | application/json |
| `req_user_agent` | `Java-http-client/21.0.8` | `null` | `Java-http-client/21.0.8` | `null` | `Java-http-client/21.0.8` | `null` |
| `differences` | `["body_sha256"]` | — | `["body_sha256"]` | — | `["body_sha256"]` | — |
| `rust_violations` / `missing_facts` | `[]` / `[]` | — | `[]` / `[]` | — | `[]` / `[]` | — |
| `status`（分级） | `REGRESSION`（reason 未列入允许差异的偏差: body_sha256） | — | 同左 | — | 同左 | — |

- 三例 `preliminary=true`、`notFinal=true`、`jdRefs=[JD-01,JD-02,JD-03,JD-04]`、`acRefs=[AC-161.1,AC-161.2]`、`allowed_difference_codes=[]`。上表原始 `body_sha256` 完整值见各 case JSON `observation.facts.body_sha256` 与 `observation.raw.body_sha256`（两者一致）。
- 结果文件 45 例：31 `CONSISTENT` + 11 `INTENTIONAL_DIFFERENCE` + 3 `REGRESSION`；**仅这三例 `differences` 含 `body_sha256`**；三例的 `rust_expect` 均满足（`rust_violations=[]`）。

### 2.2 根因链（源码与实测对照）

1. **Mock target `/echo` 直接把“每请求记录”整对象作为响应 JSON 返回**：`tests/fixtures/mock_target.py:127-146` `record_request()` 构造 `method, rawTarget, path, headers（按收到的原始头顺序/大小写的 [[k,v],…]）, bodyLen, bodySha256, host, acceptEncoding, tsMono=time.monotonic_ns()`；`:362-363` `route=="/echo" → _send_json(sock, method, 200, record)`；`:256-258` `_send_json` 用 `json.dumps(obj, ensure_ascii=True, separators=(",",":"))`（不排序键）。因此 `/echo` 响应体**天然包含动态时间戳与逐请求不同的请求头快照**，不是确定性响应体。
2. **raw 响应 `body_sha256` 是整包的 SHA-256**：`tests/acceptance/java_diff_runner.py:477-521` `response_facts()` 对 `obs.body` 计算 `body_sha256`（L484）；同时解析 echo JSON 得到稳定语义字段 `target_raw_target/echo_method/echo_body_len/echo_body_sha256/req_*/echo_host/echo_host_matches_target`（L501-521）；`:1005-1010` 附近 `raw` 记录也保存整包 `body_len/body_sha256/body_preview`。两侧 `/echo` 响应由目标在不同时刻分别生成（Java 请求约 06:17:49Z，Rust 06:17:54Z 等），`tsMono` 必然不同（`time.monotonic_ns()` 单调递增，哪怕同一客户端重复请求也不等）；**整包哈希按定义不可能相等**。
3. **请求头快照也不同（客户端实现差异，预期且不由路由/代理错误引起）**：`JD-M-02-java.json` 的 `body_preview` 显示 Java 侧目标收到 `headers` 以 `["Connection","Upgrade, HTTP2-Settings"],["Content-Length","15"],["Host","127.0.0.1:11098"],["HTTP2-Settings","AAEAAE…"]…` 开头，且 `req_user_agent="Java-http-client/21.0.8"`；Rust 侧 `body_preview` 为 `[["host","127.0.0.1:11098"],["content-length","15"]]`、`req_user_agent=null`，即 Rust 只发送入站请求实际带有的头（不替客户端发明 `User-Agent`/`Connection`/`HTTP2-Settings`）。JD-B-02/05 同样呈现 Java 头列表比 Rust 多（raw 响应 461 vs 268、473 vs 303 字节）。`headers` 列表被原样回显进 JSON → 字节序列/长度/哈希均不同。该差异属于两个不同 HTTP 客户端栈的请求头生成差异，非服务端/代理回归；既有矩阵专门用 JD-H-01（显式 `User-Agent: jd-agent/1.0` 两侧一致）、JD-H-02、JD-H-05、JD-H-06 检验要求保留的头行为，且全部 `CONSISTENT`。
4. **当前矩阵将 raw 整包哈希列入了这三例的 `compare`**：`tests/acceptance/java_diff_e2e.py:174-176`（JD-M-02 `compare=(status, echo_method, echo_body_len, echo_body_sha256, body_sha256)`）、`:261-263`（JD-B-02 同含 `body_sha256`）、`:269-271`（JD-B-05 `compare=(status, echo_body_len, echo_body_sha256, body_sha256)`，且缺 `echo_method`）。`evaluate_case()`（`:385-416`）：先检查 `rust_expect`（此处全过），再 `diffs=[k for k in compare if java_facts[k]!=rust_facts[k]]`（L404）→ 仅 `body_sha256` 不等；三例 `allowed_differences=()` → 落 L414-416 `未列入允许差异的偏差: body_sha256` → `REGRESSION`。**在旧矩阵/旧判定规则下该结果完全符合程序；错的是 compare 维度的选择，不是评估器执行或 Rust 行为。**
5. **为什么旧矩阵在此处设计错误**：JD-02 要求“请求/响应体保真……断言具体可观察量（状态码、头集合/值、body 字节**或语义**……）”。这三例想验证的是 POST 请求体（含空体/8MiB）经 Rust→隧道→目标后字节保真并能在 echo 响应中得到反映——这由 `echo_method`、`echo_body_len`、`echo_body_sha256` 直接、可重复地验证（两侧三组值全等）；`status`/`resp_content_type_value`/`echo_host_matches_target`/`target_raw_target` 验证响应状态、JSON 可解析与路由/主机；raw 整包哈希被动态 `tsMono` 与客户端特定头污染，**既不能通过也无法检测真正的回显字段损坏**（例如 `echo_body_sha256` 被破坏时 raw 哈希本来就会不同，但同样原因使“正常”也被判错，信噪比为零）。这是 oracle 设计中把“演示/回显对象的非确定性整包序列化”误当成“确定性响应体字节”。

### 2.3 对“是否存在真实产品回归”的排查

- 三例所有稳定业务字段均一致：`status=200`、`echo_method=POST`、`echo_body_len`（15/0/8,388,608）、`echo_body_sha256`（请求体哈希，含 8MiB 逐字节一致）、`echo_host_matches_target=true`、`target_raw_target` 与发送路径一致、`resp_content_type_value=application/json`（响应可 JSON 解析并含 `method/rawTarget/headers/bodyLen/bodySha256/host/tsMono`）。`rust_violations=[]`、`missing_facts=[]`。
- 三例差异仅 `body_sha256`；raw `body_len` 差异（463/293、461/268、473/303）与 `req_user_agent` 差异同源于 Java HttpClient 默认头与 `tsMono`/头列表回显，均不表示 Rust 转发请求体/响应体/方法/路径/状态退化。JD-M-03（PUT /echo 8B）与 JD-M-05（DELETE /echo 空体）不比较 raw 哈希且均 `CONSISTENT`，其 `echo_body_len/sha` 同构；JD-H 系列头行为、JD-B-04 8MiB 响应整包哈希、JD-B-06 gzip 原始+解压哈希均 `CONSISTENT`。
- **未发现 Rust 产品回归证据**。但不把 raw 观察差异“静默删掉”：原始 `body_len/body_sha256/body_preview` 继续保存在 case JSON/报告证据中，并明确标注为 echo 原始诊断元数据、非规范性比较维度；任何稳定语义字段不符仍是 REGRESSION。

## 3. 书面裁定

### 3.1 对三例的最终分类

| case | 旧矩阵（v1.5 历史产物） | 本裁定后的规范分类（修正矩阵并重跑/重评后） | 是否允许差异码 |
|---|---|---|---|
| JD-M-02 | REGRESSION（忠实于旧矩阵；oracle 假阳性） | **CONSISTENT**（语义事实全等、rust_expect 满足；raw 整包哈希差异仅作诊断记录） | 否；不加入 `ALLOWED_DIFFERENCES` |
| JD-B-02 | 同上 | **CONSISTENT** | 否 |
| JD-B-05 | 同上 | **CONSISTENT** | 否 |

- **不是 `INTENTIONAL_DIFFERENCE`**：JD-03 的有意差异用于“新旧产品行为有设计依据地不同”（如 500→502、多客户端等），且须允许差异码/设计依据；此处三例的业务语义一致，raw 哈希差异源于夹具动态字段与客户端附加头，不应记作产品或需求差异，也不应新增差异码或书面豁免。
- **旧 t105 产物保持原样**（`preliminary=true/notFinal=true/exitCode=1/3 REGRESSION`），作为旧矩阵下的真实历史记录；不得在原文件上改判、覆盖或改 `differences`。本裁定只授权 TSE 修改矩阵/口径并通过**新 run-id 的预跑**（或明确标注为补充分析的离线重评，不替代新运行）体现新结果。

### 3.2 方案选择：A（最小），不采用 B/C

- **推荐 A（仅对 echo 三例移除 raw `body_sha256` 比较，保留并强化稳定语义断言）**：精准去除不可比的整包维度；echo 请求体保真仍由 `echo_body_len`+`echo_body_sha256`（及 `echo_method`）严格断言，响应状态/JSON 可解析/host/rawTarget/content-type 以稳定字段断言；不影响其它 42 例特别是确定性端点的 raw 整包哈希比较。改动最小（3 个 `compare` 元组+文档/自检），可审计、不新增任何放行码。
- **不采用 B（对 echo JSON 规范化后比较语义哈希/字段）**：需要在 oracle 中新增规范化规则（剔除 `tsMono`、哪些 header 属“易变”名单等），引入额外代码与版本维护；对 header 回显的规范化容易与 JD-02 头保真检查冲突或掩盖头顺序/重复/丢失问题，也仍需人工定义“稳定字段”。现有 `response_facts()` 已从 echo JSON 解析出直接语义字段，无需再造规范化哈希。若未来需要更强回显结构校验，可作为新增显式字段断言讨论，而非整包哈希规范化。
- **不采用 C（把 `body_sha256` 列入允许差异码）**：允许差异码是按“产品行为有意不同”的语义放行；`body_sha256` 在 echo 三例被污染，但在其它 10 例是关键的逐字节保真 oracle。泛化加入允许集会让任意 echo 响应体损坏（例如丢字段、截断、被改写但未触发已比较字段）被错误标为 `INTENTIONAL_DIFFERENCE` 而逃过回归判定，构成实质放宽并污染 JD-03 批准集；且与“不新增过宽允许差异”的原则相悖。**`ALLOWED_DIFFERENCES` 保持 8 项不变。**
- **不改变 R-161/JD-02/JD-03/JD-05 语义**：R-161 的 JD-02 已接受“body 字节或语义”的具体可观察量断言，JD-03 的“按各用例定义的容差”足以容纳本 oracle 修正；这是 compare 维度纠正，不是新增产品容差/豁免。requirements.md、wbs-wave2.md、允许差异集、`evaluate_case()` 判定算法（包含未允许差异→REGRESSION）均不动；仅更新操作级 test-plan/README/模板/矩阵与自检。

### 3.3 精确允许的矩阵改动（仅这三例）

**修改文件（TSE 经 PM 修订后的 t105/后续任务授权范围）**：`tests/acceptance/java_diff_e2e.py`（仅以下三例 `compare`、必要的稳定 `rust_expect` 强化与自检；不改 `ALLOWED_DIFFERENCES`/`evaluate_case`/其它 case/驱动输入）、`tests/acceptance/java_diff_e2e.py` 的矩阵版本/注释标注；不要求改 `java_diff_runner.py` 的 facts 提取（稳定字段已存在；raw 继续记录）。若 TSE 发现需改 runner 仅限明确保留 raw 诊断的注释/校验且须先报 PM，不能改变比较语义。

| case | 旧 `compare` | 新 `compare`（本裁定要求） | 既有 `rust_expect`（保持） | 新增稳定 `rust_expect`（强化，均可由现有 facts 直接验证） |
|---|---|---|---|---|
| JD-M-02 | `status, echo_method, echo_body_len, echo_body_sha256, body_sha256` | **`status, echo_method, echo_body_len, echo_body_sha256, target_raw_target, echo_host_matches_target, resp_content_type_value`**（移除 `body_sha256`） | `status=200, echo_method="POST", echo_body_len=15` 原样保留 | `target_raw_target="/echo?case=jd-m-02"`、`echo_host_matches_target=true`、`resp_content_type_value="application/json"` |
| JD-B-02 | `status, echo_method, echo_body_len, echo_body_sha256, body_sha256` | **同上**（移除 `body_sha256`） | `status=200, echo_method="POST", echo_body_len=0` 原样保留 | `target_raw_target="/echo?case=jd-b-03"`（当前输入路径；见 §6 命名观察）、`echo_host_matches_target=true`、`resp_content_type_value="application/json"` |
| JD-B-05 | `status, echo_body_len, echo_body_sha256, body_sha256` | **同上**（移除 `body_sha256`；**补 `echo_method`**） | `status=200, echo_body_len=8388608` 原样保留 | **`echo_method="POST"`**、`target_raw_target="/echo?case=jd-b-05"`、`echo_host_matches_target=true`、`resp_content_type_value="application/json"` |

- **强制保持**：上表三例的 `echo_body_len`、`echo_body_sha256`、`echo_method`、`status`、`resp_content_type_value`、`echo_host_matches_target`、`target_raw_target` 比较不得缺失；`rust_expect` 的既有条目及期望值**不得删除、放宽或改弱**（只可新增）；`echo_body_sha256` 仍为 Java/Rust 相等的核心请求体保真断言（空体 `e3b0c442…`、JD-M-02 `779d2f8e…`、JD-B-05 `b1fd002a…` 为下界证据）；如需进一步加固，可把上述固定输入的期望 `echo_body_sha256` 作为新增 `rust_expect` 绝对断言（TSE 从固定输入独立计算并记录，不强制但推荐）。
- **不得加入**：三例不得比较 raw `body_sha256`、raw `body_len`、`req_user_agent`（或其它 Java HttpClient 默认头/客户端生成头）。raw `body_len/body_sha256/body_preview` 继续在 `raw` 观察与 case JSON/报告证据中记录，只从规范性 `compare` 移除；`body_sha256` 仍由 runner 计算供其它 case 与诊断使用。
- **其余 42 例不得改动 compare/rust_expect/allowed**，尤其：
  - 其余 echo 路由用例 **11 例**不比较 raw 哈希、保持原样：JD-M-03、JD-M-05、JD-P-01…05、JD-H-01、JD-H-02、JD-H-05、JD-H-06；
  - 非 echo 且比较 raw `body_sha256` 的 **10 例**必须保留整包哈希（确定性端点）：JD-M-01（`/ok` 10B 固定）、JD-S-01（`/status/201` 固定 body）、JD-S-03（未知路由确定性 JSON）、JD-S-04（`/status/500` 固定 body）、JD-S-05（`/redirect` 固定 body）、JD-B-01（`/empty200`）、JD-B-03（`/status/404` 固定）、JD-B-04（`/bytes` 固定 seed）、JD-B-06（`/gzip` 固定压缩字节+`decoded_body_sha256`）、JD-B-07（`/ok`）。SE 核对 `mock_target.py` 这些端点均无 `tsMono`/请求头回显；改动前后仍比较 raw 哈希（13 例→10 例）。SSE/CONC/ERR/MULTI 等不使用 raw 哈希、保持原样。
- **自检/防回归（TSE 必须补）**：在 `java_diff_e2e.py --self-test`（及如有需要 `selftest.py` 期望统计）新增断言：① 三例 `body_sha256` 不在 `compare`、上述语义字段均在 `compare`；② 其余 10 个非 echo 哈希 case 仍含 `body_sha256`；③ `len(ALLOWED_DIFFERENCES)==8`、`evaluate_case` 未改；④ 用 t105 已保存的 Java/Rust facts 按修正后矩阵重评三例均 `CONSISTENT`（SE 已用相同 facts+建议矩阵模拟：三例 `CONSISTENT`, diffs=[], violations=[], missing=[]）；⑤ 负例：篡改 `echo_body_sha256`→`REGRESSION`（differences 含之）、篡改 `echo_body_len`/`echo_method`/`status`/`echo_host_matches_target` 或缺失事实→`REGRESSION`/missing facts，证明未放宽；⑥ 非 echo 的 raw `body_sha256` 被篡改仍→`REGRESSION`。全部离线自检通过并归档输出。
- 可审计性：TSE 应保留旧 t105 产物与矩阵源码旧哈希，在新预跑/最终报告元数据中记录**新矩阵脚本 SHA-256、裁定文档 ID/哈希（t106, 2026-12-21）、矩阵修订标识**（如更新 `MATRIX_ID`/注释或 `plan` 中的 revision 字段；如改 `MATRIX_ID` 不得改变 schema 兼容性），使“为何这三例不再比较 raw 哈希”可单查到本裁定。

## 4. 需要的文档/测试/证据同步（供 PM 授权 TSE；SE 本任务不改这些文件）

1. **`docs/test-plan.md` §8.12**：
   - §8.12-2 “方法 methods（6）” 与 “请求/响应体 bodies（7）” 两行：注明 echo 类三例（JD-M-02/JD-B-02/JD-B-05）以稳定语义字段比较（status/echo_method/echo_body_len/echo_body_sha256/echo_host_matches_target/rawTarget/content-type），**raw response `body_sha256`/`body_len` 仅记录不复比**；说明原因（mock `/echo` 回显 `tsMono` 与客户端请求头列表；Java HttpClient 与 Rust 客户端默认头不同；整包哈希不可重复）。
   - 在 §8.12-2 表后或 §8.12-4 增加一条“**echo 类 oracle 口径（SE t106 裁定，2026-12-21）**”注记：仅此三例；其余 10 个确定性端点 raw 哈希继续严格比较；`allowed_differences` 仍 8 项、不新增；R-161/JD-02/JD-03 语义不变；并列明矩阵/自检改动范围与三例新期望（CONSISTENT）。
   - §8.12-3（批准差异集）不改。
2. **`tests/acceptance/README.md`**：更新“阶段 B 预跑状态（t105…）”（约 L100-101）与相关矩阵/判定说明：保留 t105 历史数值（31/11/3、exit 1、旧矩阵 oracle 假阳性），记录 SE t106 裁定与修订后的口径/矩阵版本、下一步新预跑/阶段 C 预期（34/11/0/0/0）；说明旧 t105 产物不重写、新预跑仍 PRELIMINARY/NOT_FINAL；`--self-test` 检查数变化如有请同步；不得改历史事实或伪称已通过最终门禁。
3. **`docs/reports/java-diff-e2e-report.md`**（模板，TSE 后续填正式报告）：在逐项对比表/矩阵说明处增加注记：echo 三例 raw `body_len/body_sha256` 仅作观察证据展示、不参与分级；逐项“维度（compare）”按修订后矩阵呈现；报告元数据加入本裁定 ID/矩阵修订/脚本 SHA-256；模板仍是 NOT_RUN 模板时仅加口径注记，不得填造结果。最终正式报告（阶段 C）须在差异/说明中引用本裁定并记录三例 CONSISTENT 的稳定字段对比与原始 raw 哈希差异说明。
4. **`docs/requirements.md` / `docs/wbs-wave2.md`**：**不改**；R-161/JD-03 原文已允许 per-case 容差与“字节或语义”，无需版本变更；不新增/删除批准差异码。若 PM 认为需在 PM 记录/任务简报留痕，由 PM 记录本裁定编号即可。
5. **证据与重跑**：
   - **预跑重验（推荐，由 PM 修订 t105/新任务执行）**：TSE 在修订矩阵+自检通过后，用同版本/同配置做一次全新 `--execute` 预跑（新 run-id、不得覆盖 `20261221-1418-t105-java-diff-preliminary`），归档输出/transcript/case JSON/报告；预期 **45/45 执行、CONSISTENT=34（31+3）、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0、exit 0**，`preliminary=true/notFinal=true/finalGateStatus=PRELIMINARY_NOT_FINAL` 仍保留；`origin` clean、清理 own PIDs；三例 `differences=[]`、`rust_violations=[]`、`missing_facts=[]`、原始 `raw.body_sha256/body_len` 仍可在证据中看到差异（说明清楚）。若新预跑出现任何其它差异（非这三例 raw 哈希或三例任何语义字段/其它 case），按旧/新规则如实记 REGRESSION 并回报，不得放宽。
   - **离线补充重评（可选，仅作审计附录）**：可直接用 t105 已保存 facts + 修订矩阵调用 `evaluate_case` 重评三例为 CONSISTENT（本裁定已独立模拟确认），但须明确标注“基于 t105 预跑观察的离线重评、非新运行、不替代新预跑/阶段 C、不修改旧产物”；不能据此宣布 R-161 通过。
   - **最终阶段 C（JD-05 门禁）**：必须在 PM 指定的最终签收 RC（release `httpx-server`/`httpx-client` 与固定 `web/out` 哈希、最终矩阵脚本/自检版本）上全新重跑全部 45 例并生成正式 `docs/reports/java-diff-e2e-report.md`（按 JD-04：元数据/哈希、逐例对比、分级、证据路径+SHA-256、所有差异解释、origin guard、残余风险）。预期 34 CONSISTENT + 11 INTENTIONAL_DIFFERENCE、**0 REGRESSION、0 NOT_RUN、0 BLOCKED**、exit 0；仍须三签齐全（SE/TSE/PM）与 PM 签 3，JD-05 才算通过。任何 REGRESSION/NOT_RUN/BLOCKED 未关闭（除用户书面豁免）不得通过；预跑/离线重评均不能替代最终 C。
   - 证据建议：新预跑/最终 C 报告列出本裁定文件路径及 SHA-256（本文件定稿后哈希由 TSE 记录；SE 交付时可另提供），并在 `plan.json`/结果元数据标记矩阵 revision；原始 45 例 Java/Rust 日志与题述 `cases/**` 保留可追溯。

## 5. 影响范围核查（45 例）

- 程序化读取 `java_diff_e2e.py`（SHA `460a7553…`）`CASES`：45 例，9 类；**比较 raw `body_sha256` 的共 13 例**：JD-M-01、JD-M-02、JD-S-01、JD-S-03、JD-S-04、JD-S-05、JD-B-01、JD-B-02、JD-B-03、JD-B-04、JD-B-05、JD-B-06、JD-B-07；**命中 `/echo` 路由（含 `/echo/…`、`/echo%2F…`）的共 14 例**：JD-M-02/03/05、JD-P-01…05、JD-H-01/02/05/06、JD-B-02/05。两者交集 **恰好 JD-M-02、JD-B-02、JD-B-05**。
- 其余 11 个 echo 用例不比较 raw 哈希：M-03/M-05 比较 echo_method/len/sha；P-01…05 比较 target_raw_target/status（路径由目标记录回显字段）；H-01/02/05/06 比较各自请求头/回显 host 稳定字段。均 `CONSISTENT`（M-05 等为预期结果）且无需改 compare；其 raw 响应虽也含 tsMono/头列表，但未入 compare，故无同类误报。
- 其余 10 个 raw 哈希用例均为确定性内容/状态端点（见 §3.3），当前全部 `CONSISTENT`；保留 raw 哈希比较以维持 JD-02 对字节保真的严格度，绝不能因本裁定把它们一并移除或加入允许差异。
- SSE（事件序列/计数/时间戳记录/中断）、CONC（all_status_200/all_bodies_correct/distinct_body_count）、ERR（状态映射）、MULTI（连接/重连）等不使用 raw `body_sha256`，无需改 compare；本次裁定不影响其判定/证据。
- 未发现其它 case 存在“echo+raw 哈希”同类误用；若 TSE 在修改/重跑时注意到新增/变更的 case，须先回报 SE/PM 评估，不得自行扩大豁免。

## 6. 观察与残余风险

- **观察（低，非本裁定修改项）**：JD-B-02 定义 `tests/acceptance/java_diff_e2e.py:261` 的请求路径为 `/echo?case=jd-b-03`（与 case id b-02 不一致；两者两侧原始响应与回显 `rawTarget` 均一致地显示 `jd-b-03`，非差异来源）。为保持输入基线/历史可比性，**本次 oracle 修正不要求也不得顺带改该请求路径**；建议 TSE 在单独元数据清理任务（PM 同意）中改为 `jd-b-02` 并同步期望/证据，或在矩阵注释中说明该历史标签。它不影响三例归类/门禁。
- **残余风险**：移除三例 raw 整包哈希后，echo 响应 JSON 中未被稳定字段覆盖的部分（例如 `headers` 列表的完整顺序/额外头、`acceptEncoding` 字段、JSON 键序/空白等）若被 Rust 端意外改动/截断而稳定字段仍正确，将不再由整包哈希捕获。缓解：① `echo_*` facts 仅当响应体可解析为含 `method/bodySha256/rawTarget` 的 JSON 对象才产生，否则 `missing_facts`→REGRESSION；② 状态、content-type、echo_method、请求体长度与 SHA-256（含 8MiB）、echo_host、rawTarget 继续严格比较；③ 请求头行为由专门 JD-H-01/02/05/06 等覆盖（不依赖 echo 整包哈希），gzip/8MiB 响应等字节保真由非 echo 用例原样保留；④ raw `body_len/body_sha256/body_preview` 仍记录，异常可人工审计/作为后续新增显式结构断言依据。SE 认为此残余风险受控且远小于“继续用动态整包哈希制造必然假阳性/掩盖真实语义比较”的问题；若 TSE 最终 C 在三例中发现任何稳定语义字段差异，必须按 REGRESSION 报告，不得以本裁定豁免。
- 本裁定只针对 t105 预跑三例口径；不表示 R-161 已通过、不替代最终 C/三签/PM 签署，不豁免任何其他 REGRESSION/NOT_RUN/BLOCKED。

## 7. SE 独立核验方法摘要（只读，无实现改动）

- 读取 `java-diff-results.json`、`java-diff-report.md`、三例 `JD-{M-02,B-02,B-05}-{java,rust}.json` 与 `transcript.log`/日志；交叉核对 facts/raw/差异/`rust_expect`/`rust_violations`/`missing_facts` 与 summary（31/11/3/0/0、exit 1、preliminary/notFinal）。
- 读取 `tests/fixtures/mock_target.py`（`record_request` L127-146、`_send_json` L256-258、`/echo` L362-363）、`tests/acceptance/java_diff_runner.py`（`response_facts` L477-521）、`tests/acceptance/java_diff_e2e.py`（矩阵 L165-358、`evaluate_case` L385-416、`ALLOWED_DIFFERENCES` L99-109）、`docs/test-plan.md` §8.12、`docs/requirements.md` §9.1、`tests/acceptance/README.md`、报告模板；记录 SHA-256 见 §1。
- 程序化枚举 `CASES` 的 `/echo` 路由与 `body_sha256` compare 交集=三例；读取 45 例结果确认仅三例 `REGRESSION` 且差异仅 `body_sha256`。
- 用保存的 t105 facts 模拟本裁定矩阵（`dataclasses.replace` 三例 `compare`/`rust_expect` 为新值调用未改 `evaluate_case`）：三例均 `CONSISTENT`（`differences=[]`、`rust_violations=[]`、`missing_facts=[]`）；篡改 Rust `echo_body_sha256`→`REGRESSION`（差异含 `echo_body_sha256`）；篡改 `echo_body_len`→`REGRESSION`（rust_expect violation）。证明修正只去除不可比 raw 维度、不放宽真实语义回归。
- 本任务仅新增本裁定文档；未修改任何代码/矩阵/README/test-plan/origin。

## 8. 交付与效力

- **裁定生效**：自本文件落档起，作为 t105 预跑三例 `body_sha256` 差异及后续 TSE 矩阵/文档修订的 SE 书面口径依据；PM 据此修订 t105 范围/指令。TSE 执行前应按 §3.3/§4 最小范围改动、跑离线自检并做新预跑/最终 C；不得把旧 t105 的 3 个 REGRESSION 直接改标签或新增允许差异码。若 PM/用户另有不同书面指示，以用户/PM 正式记录为准并同步文档；SE 未代签 TSE/PM，不宣称 R-161 最终通过。
- **签署**：SE（差异口径负责人），2026-12-21；本文件仅写于 `new/docs/reviews/java-diff-echo-oracle-se-ruling.md`（依 t106 Out of scope，不更新 `review-log.md`，不改其它文件）。