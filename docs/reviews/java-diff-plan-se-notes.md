# SE 记录意见 — Java 差分 E2E 方案/骨架（t46）与 R-161 对齐复核 + t53 处置口径

| 项 | 内容 |
|---|---|
| 复核对象 | TSE `t46`：Java 差分 E2E 方案/矩阵/脚本骨架/报告模板（`docs/test-plan.md` v1.5、`tests/acceptance/java_diff_e2e.py`、`tests/acceptance/README.md`、`docs/reports/java-diff-e2e-report.md`） |
| 复核人/日期 | SE，2026-12-21（Asia/Shanghai）；对应 captain/PM 通知与 TSE t46 消息 |
| 权威口径 | `docs/requirements.md` v1.1 §9.1 **R-161 / JD-01…JD-05 / AC-161.1–AC-161.3**（SE CR-JD-01）；`docs/wbs-wave2.md` v1.2 **WP-TSE-JAVADIFF** 与全局 DoD 最终验收门禁；`docs/reviews/wp04-httpx-metrics-r1.md` §5 首次记录 Next RSC 约定（及 t42 同步） |
| 结论 | **方案/骨架与 SE 基线对齐（SE 意见：可接受，无设计阻断）；未实跑，不构成 R-161 通过/最终验收证据。** t53 测试基础设施小修口径见下；t53 完成后由 TSE 复跑 `selftest`/`check_matrix` 真实通过并由 PM/TSE 记录。 |

## 1. 落盘文件与对齐核对（只读；未改这些文件）

| 文件 | 实测大小/哈希（SHA-256 前 16 位） | 对齐核对 |
|---|---|---|
| `docs/test-plan.md` | 386,114B / `f6b1fd0fb43055f4…`（mtime 01:19:50） | 头表 requirements **v1.1**/WBS **v1.2**；新增 §8.12（§8.12-0 R-161 验收补充矩阵；§8.12-1 核心原则；§8.12-2 45 例矩阵；§8.12-3 8 个可观察差异码候选 + 4 个 new-only 码；§8.12-4 分级/退出码；§8.12-5 INFO_ONLY；§8.12-6 入口/报告/证据/实跑清单）；G4 §6.1/DoD §6.2/P5 §11/§8.12 共 5 处统一门禁措辞；**不向 §7 主矩阵追加 R-161 行**（matrix_rows=160、first_release_rows=144、AC endpoints 144/144、137 TC、owners TSE 29/qa-auth 70/qa-proxy 61 保持）；R-161/JD-01…JD-05/AC-161.1–161.3 逐项映射，与 SE requirements v1.1 §9.1/WBS WP-TSE-JAVADIFF 一致 |
| `tests/acceptance/java_diff_e2e.py` | 61,152B / `8a0d503f08b3b8d5…`（01:20:26） | `REQUIREMENT_ID=R-161`；`JD_ITEMS`（JD-01…JD-05）、`AC_ITEMS`（AC-161.1…161.3）；`CATEGORY_JD_AC` 每例映射 R-161+JD/AC；`CASES=45`（JD-M 6/JD-P 5/JD-S 5/JD-H 7/JD-B 7/JD-SSE 5/JD-CONC 2/JD-ERR 5/JD-MULTI 3）；8 个允许差异码仅为**候选**（须实测差异真实+依据+证据，否则 CONSISTENT）+ 4 个 new-only 码/INFO_ONLY 9 项；未列入且未获书面认可一律 REGRESSION；`FINAL_GATE_WORDING` 与 requirements JD-05/WBS 逐字一致；run metadata 只读采集 origin/Rust 二进制/web out/环境 |
| `tests/acceptance/README.md` | 19,800B / `3b83cfffcf1f7713…`（01:20:26） | 入口表 + Java 差分 E2E 章节（R-161/JD/AC、45 例、8+4 候选差异码、报告/证据路径、隔离/清理、逐字门禁 1 处、未实跑声明）；与 requirements JD-04 报告/证据路径一致（`docs/reports/java-diff-e2e-report.md`；`docs/reviews/evidence/java-diff/<run-id>/` 或 `tests/artifacts/<run-id>/java-diff/`） |
| `docs/reports/java-diff-e2e-report.md` | 17,207B / `977db0aa41a5bdca…`（01:16:58） | NOT_RUN 模板，明确“非通过证据”；含元数据/哈希表、JD-01…JD-05/R-161/AC 映射与 9 组→JD-02 维度表、45 行逐项对比表列定义、8+4 差异/new-only 表、回归/阻塞/用户书面豁免、清理与只读隔离、origin 未改前后验证、残余风险与最终门禁核对；与 requirements JD-04/JD-05 一致 |

## 2. SE 只读实跑核对（`D:\proxy\new`）

- `python tests\acceptance\java_diff_e2e.py --self-test` → **exit 0**：`JAVA_DIFF_SKELETON_SELFTEST OK requirement=R-161 cases=45 checks=207 categories=9 jd_items=5 ac_items=3 info_only=9 allowed_diffs=8 new_only=4 preflight_ready=False`（与 t46 报告一致）。
- `--list-cases` → **exit 0、45 行**（覆盖 JD-M/P/S/H/B/SSE/CONC/ERR/MULTI；末三行 JD-MULTI-01/02/03）。
- `--preflight` → **exit 2（预期骨架态）**，输出 `executor_available=false`/未实跑说明；**不构成通过**。
- `python tests\acceptance\check_matrix.py` → **exit 0** `COVERAGE: OK`（主矩阵 R-01…R-160 覆盖完整；owner/tc 计数不变）。
- `python -m unittest tests.acceptance.selftest` → **exit 1**：`Ran 26 tests ... FAILED (failures=1)`；唯一失败 `RunnerAndAcceptanceTest.test_check_matrix`：`AssertionError: 487 != 484`（`assertEqual(stats["acTotal"], 484)`）；其余 25 项通过。根因确认：requirements v1.1 新增 R-161（含 3 个 AC，R-161 为 P0/首版），解析统计变为 requirementsTotal=161、firstRelease=145、P0=63/P1=77/P2=5/L=16、acTotal=487；主矩阵行仍为 160/144、AC endpoints 144/144、137 TC、owners 不变；旧 selftest 期望未同步（不在 t46 inScope，未改）。
- origin 前后 `status --porcelain` 空、`diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614` 未变；未复制/构建 Java、未启动 JVM/Rust/容器、未实跑（非通过证据）。

## 3. SE 对 t53（TSE 小修）的口径决定

1. **主矩阵保持 R-01…R-160 不变**：`check_matrix.py` 的 `expected = R-01..R-160`、矩阵行数 160、first_release_rows 144、AC endpoints 144/144、TC 137、owners 不变；**不把 R-161 追加进 §7 主矩阵/不混入 R-01…R-160 追踪统计**（R-161 是验收补充，其用例为 JD-*，已由 `java_diff_e2e.py` 的 `JD_ITEMS/AC_ITEMS/CATEGORY_JD_AC/JD_COVERAGE` 独立映射，并由 `--self-test` 校验 45 例/207 checks）。
2. **更新 selftest 期望并补独立 R-161 校验**（t53 建议范围，仅测试基础设施）：
   - `tests/acceptance/selftest.py::test_check_matrix`：`acTotal` 期望 `484 → 487`；并显式断言 `requirementsTotal==161`、`firstRelease==145`（以及 priorities P0=63/P1=77/P2=5/L=16，可选但推荐），保留 `matrixRows==160`、`firstReleaseRows==144`、`acEndpointsOk==144`、owners/tcsDefined==137 与 `check_matrix.main([])==0` 断言；
   - `tests/acceptance/check_matrix.py`：docstring/说明更新为“主矩阵校验 R-01…R-161 存在性中 R-01…R-160 行；R-161 为验收补充另行校验”；在 `validate()` 中可增加**不计入主矩阵 stats/rows** 的补充校验（如 `supplemental.required`/`r161Ok`）：requirements 中存在 R-161 且 AC-161.1…AC-161.3 计数/端点齐全；`docs/test-plan.md` §8.12-0 含 R-161 与 JD-01…JD-05/AC-161.1–161.3 映射（若解析过重，可改为检查 test-plan §8.12 文本/§8.12-0 关键锚点 + `java_diff_e2e.py` `--self-test` 已在 selftest 中运行）；失败则 `errors` 报告但**不得改变** `matrixRows/firstReleaseRows/acEndpointsOk/owners/tcsDefined` 统计；`check_matrix.main([])` 仍 exit 0 仅表示覆盖完整，不表示 R-161 实跑通过。
   - 不修改 requirements v1.1 R-161/AC/JD 语义、不改 WBS v1.2/WP-TSE-JAVADIFF、不改 test-plan §7 主矩阵/45 例骨架逻辑（除 t53 必要引用/说明同步）；不把未实跑写成通过。
3. **t53 完成后复核**：SE 或 TSE 复跑 `python -m unittest tests.acceptance.selftest`（期望 26/26 通过，或新增 R-161 校验后为 26+N 全过）、`python tests/acceptance/check_matrix.py`（exit 0，stats 仍 matrix_rows=160/first_release_rows=144/ac_endpoints=144/144/owners/tcs=137，requirementsTotal=161/firstRelease=145/acTotal=487）、`python tests/acceptance/java_diff_e2e.py --self-test`（exit 0，R-161 45 例/207 checks）、`--preflight` 仍 exit 2 未实跑；TSE 将结果写入 t53 记录，PM 确认。t53 是本复审的收尾项，不改变 t46 方案对齐意见（无设计阻断）。

## 4. 最终验收/R-161 提醒（不因 t46/t53 改变）

- t46/t53 仅完成**方案/矩阵/骨架/基础设施**，**R-161 尚未实跑**：`docs/reports/java-diff-e2e-report.md` 当前为 `NOT_RUN` 模板，不得作为通过/完成证据；`preflight` 仍 exit 2。
- 最终验收 = 三签齐全（SE/TSE/PM；`docs/reviews/final-signoff.md`）+ Java 差分 E2E 报告无 `REGRESSION`、无 `NOT_RUN`/`BLOCKED`（强制；实跑于 Rust 可运行产品二进制就绪后由 PM 另派；除用户书面豁免并记录风险外不得跳过）；没有可运行 Rust 产品前不得宣布完成。实跑任务按 WBS WP-TSE-JAVADIFF 建议 A（Java 基线临时构建冒烟，只读复制 origin）→ B（Rust 就绪后双栈差分+证据）→ C（报告/差异评审/最终门禁）；Java 基线必须复制到临时目录构建运行，origin 只读（前后 git status/diff 空、HEAD 不变），产物写临时目录或 `new/tests/artifacts/`。
- 允许有意差异仅限 requirements §9.1 JD-03 初始集（`OLD_ERROR_MAPPING_500`/`OLD_METHOD_REJECTION`/`OLD_PATH_DECODING`/`OLD_HEADER_POLICY`/`OLD_SSE_CONTENT_TYPE_CASE`/`OLD_SSE_ABORT_SEMANTICS`/`NEW_MULTI_CLIENT`/`NEW_DISCONNECT_WAIT`）+ new-only 增强（`NEW_ADMIN_UI`/`NEW_LOGIN_BAN`/`NEW_CONFIG_HOT_RELOAD`/`NEW_METRICS_AUDIT`）；候选须实测+依据+证据，一致记 CONSISTENT；未列入且未获用户/SE+PM 书面认可一律 REGRESSION；不要求 v2/v3 协议互通（R-145）。

*SE 记录意见 · 2026-12-21（t46/t53 对齐复核）；本轮 SE 仅新增本记录并更新 `review-log.md` 变更记录；未改 requirements/WBS/test-plan/tests/实现/origin（原 R-161/WBS 变更由 SE 先前 CR-JD-01/t44 后落档）。*