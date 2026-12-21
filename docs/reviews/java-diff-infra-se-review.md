# Review Record — t57 · R-161 Java 差分 E2E 基础设施（t46 + t53）SE 复核

| 项 | 内容 |
|---|---|
| 被评任务 | `t53` 修复 R-161 落档后测试基础设施期望漂移（owner：TSE；仅改 `tests/acceptance/{selftest.py,check_matrix.py,README.md}`）；`t46` Java 差分 E2E 方案/骨架（已由 SE `java-diff-plan-se-notes.md` 对齐复核） |
| 评审任务 | `t57` review（round 1；reviewer：SE；attempt `ad30f339-29ef-4686-accf-47e3c489a46e`） |
| 评审日期 | 2026-12-21（Asia/Shanghai，08:32–08:42） |
| 适用口径 | 权威：`requirements.md` v1.1 §9.1 **R-161/JD-01…JD-05/AC-161.1–AC-161.3**；`wbs-wave2.md` v1.2 WP-TSE-JAVADIFF；`test-plan.md` v1.5 §8.12；SE 以前记录 `docs/reviews/java-diff-plan-se-notes.md`（t53 口径决定） |
| 被评文件（实测大小 / SHA-256 前 16 位） | **`tests/acceptance/selftest.py` 49,860B `8e113ae2ace6f9ba…`**（mtime 08:28:23）；**`tests/acceptance/check_matrix.py` 22,906B `caea96fffd062724…`**（08:28:06）；**`tests/acceptance/README.md` 21,614B `a16e7fd0034ef1fc…`**（08:28:49）。t46 文件未变：`docs/test-plan.md` 386,114B `f6b1fd0fb43055f4…`、`tests/acceptance/java_diff_e2e.py` 61,152B `8a0d503f08b3b8d5…`、`docs/reports/java-diff-e2e-report.md` 17,207B `977db0aa41a5bdca…` |
| 范围/环境 | `origin` status/diff 空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` 未变；SE 仅写 `new/docs/reviews/`（本记录与 review-log）；未改 tests/acceptance、test-plan、requirements、WBS、实现或 origin |

## 1. 结论

- **SE 复核：`verdict = pass`（基础设施阶段可关闭；SE 签通过；未实跑，R-161 仍 NOT_RUN，不构成 R-161/最终验收通过）。**
- t53 修复真实有效：`selftest` 现 **27/27 通过**（Ran 27 tests, OK；原 26 项中唯一失败 `test_check_matrix` 已修复为 requirements v1.1 统计，并新增 `test_check_matrix_r161_supplementary` 含三组负例）；`check_matrix.py` 退出 0 `COVERAGE: OK`，requirements 侧统计 **161/145/P0=63/P1=77/P2=5/L=16/acTotal=487**，主矩阵保持 **matrixRows=160 / firstReleaseRows=144 / boundaryRows=16 / acEndpointsOk=144/144 / owners TSE 29,qa-auth 70,qa-proxy 61 / tcsDefined=137 / tcsReferenced=136** 不变；新增 `validate_supplementary` 对 R-161/JD-01…05/AC-161.1–3 做独立真实校验（失败仅进 `errors`/`supplementary.errors`，不改 matrix/stats）；`java_diff_e2e.py --self-test` 仍 exit 0（45 cases/207 checks），`--preflight` 仍 **exit 2**（骨架态），报告模板仍 NOT_RUN。
- **F-01（low，非阻断，文档计数）**：`tests/acceptance/README.md:9` 仍写 selftest “**26 项**”，而 t53 新增 `test_check_matrix_r161_supplementary` 后实际为 **27 项**（SE 实跑 Ran 27 tests OK）；t53 报告/TSE 消息亦称 26 项，与 README 同源笔误。测试与门禁行为均正确（实际比文档多 1 项且全过），仅 README 计数不准；不阻断基础设施阶段关闭，请 TSE/PM 在下一维护动作将 README 与记录更新为 **27 项**（如 `26 项 → 27 项`，并把新增项/负例列入说明）。其余口径（R-161 未实跑、结构覆盖≠通过、26→实际 27 的说明）见 §3/§4。
- **未实跑声明**：本轮只复核方案/骨架/测试基础设施；未复制/构建 Java、未启动 JVM/Rust/容器；R-161 实跑仍须产品可运行后 PM 另派 A/B/C；报告现为 NOT_RUN 模板，preflight exit 2，不标通过。

## 2. SE 独立实跑证据（`D:\proxy\new`）

| 检查 | 命令 | 实测结果 |
|---|---|---|
| 语法编译 | `python -m compileall -q tests\acceptance` | **exit 0** |
| 自检套件 | `python -m unittest tests.acceptance.selftest` | **exit 0；Ran 27 tests in 12.820s；OK**（t53 前为 Ran 26 FAILED(acTotal 484≠487)；现 27 项全过，含更新后的 `test_check_matrix` 与新增 `test_check_matrix_r161_supplementary` 三个负例） |
| 矩阵覆盖 | `python tests\acceptance\check_matrix.py` | **exit 0**；`matrix_rows=160 first_release_rows=144 boundary_rows=16`；`ac_endpoints_ok=144/144 ac_total=487`；`owners={'TSE': 29, 'qa-auth': 70, 'qa-proxy': 61} tcs_defined=137 tcs_referenced=136`；`supplementary=R-161 ok=True priority=P0 ac_items=AC-161.1,AC-161.2,AC-161.3 jd_rows_found=5/5 ac_coverage=[JD-01:AC-161.3,JD-02:AC-161.1+AC-161.2,JD-03:AC-161.2,JD-04:AC-161.1+AC-161.3,JD-05:AC-161.2] counted_in_main_stats=False note=supplement coverage only, NOT execution/pass`；`COVERAGE: OK` + `NOTE: coverage OK means the matrix is complete; it is NOT a pass verdict for any requirement.` |
| JSON 报告字段（只读核对；`--json-out` 写 `$env:TEMP` 后即删，不入库） | `python tests\acceptance\check_matrix.py --json-out $tmp` | exit 0；JSON：`ok=true errors=[]`；`stats.requirementsTotal=161 firstRelease=145 priorities={P0:63,P1:77,P2:5,L:16} matrixRows=160 firstReleaseRows=144 boundaryRows=16 acEndpointsOk=144 acTotal=487 owners={TSE:29,qa-auth:70,qa-proxy:61} tcsDefined=137 tcsReferenced=136 tcsDefinedButUnreferenced=["TC-K09"]`；`supplementary={requirement:"R-161", ok:true, errors:[], priority:"P0", requirementsAcCount:3, acItems:[AC-161.1,AC-161.2,AC-161.3], jdItems:[JD-01..JD-05], r161RowFound:true, jdRowsFound:[JD-01..JD-05], acCoverage:{JD-01:[AC-161.3],JD-02:[AC-161.1,AC-161.2],JD-03:[AC-161.2],JD-04:[AC-161.1,AC-161.3],JD-05:[AC-161.2]}, inMainMatrix:false, countedInMainStats:false, note:"R-161/JD structural coverage only (not execution/pass); does not enter R-01..R-160 matrix rows or stats"}`；`matrix` 160 行中无 R-161（`matrixHasR161=0`）。（PowerShell 5.1 对该大 JSON 的中文编码显示有乱码不影响 Python 校验；数据字段以上述为准；未写仓库） |
| Java 骨架自检 | `python tests\acceptance\java_diff_e2e.py --self-test` | **exit 0**：`JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=207 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=False` |
| 骨架预检 | `python tests\acceptance\java_diff_e2e.py --preflight` | **exit 2**（预期骨架态；`executor_available=false`，未实跑） |
| 范围/文件 | `Get-FileHash` + origin | 3 文件为 t53 新版本（大小/哈希见头表）；t46 的 test-plan/java_diff_e2e/report 哈希与 t46 一致未变；origin status/diff 空、HEAD=`d64ae14…` 未变；SE 未改实现/测试/计划/需求/WBS/origin |

## 3. 代码/测试核对（t53 修复）

- **selftest.py：期望已按 requirements v1.1 更新且未弱化原断言**
  - `test_check_matrix`（L389-403）：主矩阵断言保留并加强——`matrixRows==160`、`firstReleaseRows==144`、`boundaryRows==16`、`acEndpointsOk==144`、`owners=={TSE:29,qa-auth:70,qa-proxy:61}`、`tcsDefined==137`、`tcsReferenced==136`、`check_matrix.main([])==0`；requirements 侧更新为 `requirementsTotal==161`、`firstRelease==145`、`priorities=={P0:63,P1:77,P2:5,L:16}`、`acTotal==487`。原失败断言 `acTotal==484` 已正确改为 487；原其余 25 项全部保留通过。
  - 新增 `test_check_matrix_r161_supplementary`（L405-486）：验证实际报告 `supplementary.ok/requirement=R-161/priority=P0/requirementsAcCount=3/acItems/JD items/jdRowsFound=5/5/acCoverage 精确映射/inMainMatrix=false/countedInMainStats=false`；`report["matrix"]` 无 R-161 且 len=160；stats 六元组 `(matrixRows 160, firstReleaseRows 144, acEndpointsOk 144, acTotal 487, requirementsTotal 161, firstRelease 145)`；plan 含 `| JD-05 | R-161 子项 |`。
  - **三组真实负例**（在临时目录改副本，不污染仓库）：① 将 plan 的 `| JD-05 | R-161 子项 |` 改为 JD-99 → `ok=false`、`supplementary.ok=false`、errors 含 `missing row for JD-05`，主矩阵仍 160/144、acTotal=487、matrix 无 R-161；② plan 将 `AC-161.3` 全替换为 `AC-161.9`（含范围写法后 161.3 不再覆盖）→ `ok=false`、`supplementary.ok=false`、errors 含 AC-161.3，主矩阵 160、acTotal=487；③ requirements 副本将 `AC-161.3` 替换为 `AC-161.9` → `ok=false`、`supplementary.ok=false`，主矩阵仍 160/144。三组均证明补充校验真实生效、失败只进 errors、不改主矩阵 rows/stats。
- **check_matrix.py：主矩阵范围不变 + 独立补充校验**
  - `validate()` 仍 `expected = R-01..R-160`（L292），`matrix` 只从 expected 构建；`validate_supplementary` 在 `validate()` 末尾调用（返回 `supplementary`，失败仅 `errors.extend`/不改 matrix/stats；已由上述 JSON/负例验证）；`stats` 口径与 t12 一致（L352-…；requirements 侧自然随 v1.1 为 161/145/487）。
  - `validate_supplementary`（L153-277）：requirements 侧校验 R-161 存在、P0、`#### R-161 · …` 段、段内 AC-161.1–3 定义（含紧凑范围 `AC-161.1–AC-161.3` 识别）、parsed ac_count==3、`## 9.1 验收补充 R-161` 标题；test-plan §8.12-0 标题、恰一行 R-161（6 列、P0、主责 TSE、引用 JD-01…05 或范围、AC 覆盖 1..3）、恰五行 JD-01…05（6 列、映射 R-161、主责 TSE、各自期望 AC：JD-01→AC-161.3 / JD-02→AC-161.1+161.2 / JD-03→AC-161.2 / JD-04→AC-161.1+161.3 / JD-05→AC-161.2、无未知 AC、无重复、并集覆盖）；拒绝 R-161 混入主矩阵 rows；返回 `supplementary` 字段完整并明示结构覆盖不等于执行/通过；无 TODO/占位/调试输出；错误消息带 `R-161 supplement:` 前缀。
  - 观察（非 finding）：`_ac_coverage` 将 `AC-161.1–AC-161.3` 等范围视为三项覆盖（与 requirements/test-plan 的紧凑写法一致，负例 2 已证明替换端点会失败）；`tcsDefinedButUnreferenced=["TC-K09"]` 为既有基线（t12/t53 未变），不属 t53 范围。
- **README.md**：新增/更新 check_matrix 说明（主矩阵 R-01…R-160 + 独立 R-161 补充校验、结构通过≠实跑/需求通过）、Java 差分 E2E 章节（45 例、8+4 候选差异码、报告/证据路径、隔离清理、逐字门禁、未实跑声明）、`java_diff_e2e.py --self-test` 45 例/207 checks、NOT_RUN 模板/实跑另派、最终门禁措辞；修改解析规则需同步 selftest 期望的维护提示（L90）。**唯一不准：L9 行首表仍写 selftest “26 项”**，t53 新增测试后实际 27 项（且新增项正是 R-161 补充校验负例）；见 F-01 low。其余 R-161 未实跑/结构覆盖≠通过/门禁措辞均准确。
- **与 t46 一致性**：test-plan v1.5 §8.12（386,114B/`f6b1fd0fb43055f4…`）、java_diff_e2e.py（61,152B/`8a0d503f08b3b8d5…`）、报告模板（17,207B/`977db0aa41a5bdca…`）哈希与 t46 一致未改；SE 先前 `java-diff-plan-se-notes.md` 的 t46 对齐结论继续有效；t53 只改 3 个 tests/acceptance 文件，未改需求/WBS/test-plan/脚本/报告/实现/origin。

## 4. Findings（结构化）

| id | severity | file:line | problem | requiredFix | resolved |
|---|---|---|---|---|---|
| F-01 | **low（非阻断）** | `tests/acceptance/README.md:9`（关联 `tests/acceptance/selftest.py:405` 新增 `test_check_matrix_r161_supplementary`） | README 的 selftest 入口表仍写“**26 项**”，但 t53 在修复 `test_check_matrix` 基础上新增了 `test_check_matrix_r161_supplementary`（含三组负例），当前实际 `Ran 27 tests ... OK`；t53 报告/TSE 消息的“26 项”同源笔误。仅文档计数与实际不符，测试/门禁行为正确且比文档更强（27/27 通过），不阻断基础设施阶段关闭或后续实跑。 | 将 README L9（及任何 26 项表述）更新为 **27 项**，并在说明中列入新增 `test_check_matrix_r161_supplementary`（R-161/JD 补充覆盖及缺 JD-05/缺 AC-161.3/requirements 缺 AC 三负例）；后续维护保持 selftest 实际计数与 README 同步。TSE/PM 在下一维护动作修正即可，无需重开评审。 | false |

**无 medium/high/blocker findings；基础设施阶段 SE 复核通过。**

## 5. 最终验收提醒（不因本轮通过改变）

- t46+t53 仅完成 R-161 方案/矩阵/骨架/报告模板/测试基础设施；**R-161 尚未实跑**（报告 `docs/reports/java-diff-e2e-report.md` 为 NOT_RUN 模板、`java_diff_e2e.py --preflight` exit 2、`javaCopy.commit=null`），不得作为 R-161/最终验收通过证据。
- 最终验收 = 三签齐全（SE/TSE/PM；`docs/reviews/final-signoff.md`）+ Java 差分 E2E 报告无 `REGRESSION`、无 `NOT_RUN`/`BLOCKED`（强制；Rust 可运行产品二进制就绪后由 PM 另派 A/B/C 实跑；Java 基线只读复制临时目录构建运行，origin 只读；产物临时目录或 `tests/artifacts/`；除用户书面豁免并记录风险外不得跳过；无可运行产品不得宣布完成）。
- 允许的有意差异仅 requirements §9.1 JD-03 初始候选集（8 个可观察差异码）+ 4 个 new-only 增强码；候选差异须实测差异真实存在+设计依据+证据，实测一致记 `CONSISTENT`；未列入且未获用户/SE+PM 书面认可一律 `REGRESSION`；不要求 v2/v3 协议互通（R-145）。实跑待 PM 另派，SE 不代签 TSE/PM。

*Review Record t57 · SE · 2026-12-21（R-161 Java 差分 E2E 基础设施 t46+t53 复核，verdict=pass，1 low 非阻断）；仅写 `new/docs/reviews/`（本记录与 `review-log.md`）。*