# SE 独立复审 — Java 差分最终报告/归档 t117 修订（关闭 F-115-01/02/03；t118）

| 项 | 内容 |
|---|---|
| 复审任务 | `t118`（SE 独立复核 TSE `t117` 对 Java 差分最终正式报告/归档的修订；供 PM JD-05 最终门禁） |
| 被复审对象 | TSE `t117`（修订 `docs/reports/java-diff-e2e-report.md` 与证据归档/manifests/失败尝试 README；不重跑、不改正式结果/RC/runner/e2e/允许差异）；前序正式 run `final-20261221-1648-t112`（签 2 TSE passed）；前序 SE t115 `java-diff-final-se-review.md` findings（3 low） |
| 复审人 / 日期 | SE / 2026-12-21（Asia/Shanghai，17:27–17:36） |
| **复审结论** | **`pass`（SE 独立复审通过）**：**F-115-01、F-115-02、F-115-03 三项 low findings 全部 closed**；t117 修订后的正式报告/快照/manifests/provenance/失败尝试归档自洽；正式结果、45 例分类、RC、冻结快照、旧证据、runner/e2e 均未被改变；无新 findings、无证据缺口。**认可修订后正式报告与证据可交 PM 作 JD-05 最终门禁签署（推荐 PM 签 3）；最终验收仍需三签终验（SE/TSE/PM），本复审文件不代签 PM，不宣称项目最终验收已完成。** |
| 输出范围 | 仅新增本文件并追加 `docs/reviews/review-log.md`；未改报告、证据归档/manifests、实现、测试/矩阵/runner、脚本/配置、docs 契约或 origin |

## 0. 复审摘要

- **F-115-01 closed**：正式报告全文不再引用不存在的 `changed-files-sha256.txt`（SE 程序化检索 0 命中）；实际归档清单 `artifacts-written-sha256.txt` 存在、1,805B、**13 条 hash+size 逐项校验全部通过**；报告 §7 明确写为 13 条并列出覆盖（report、runner、矩阵脚本、README、test-plan、review-log、正式结果、provenance、rc-freeze、新/旧报告快照、失败尝试 README、report-data）；报告相关哈希与当前文件一致。
- **F-115-02 closed**：报告 §1 L37、§5 L161、§7 L176 已按实际改为 **三份 JSON（`origin-guard-before.json`/`origin-guard-after.json`/`origin-guard-final.json`）+ 唯一 `origin-guard-final.log`**，明确 before/after 无 `.log`、不伪造补齐；SE 枚举证据目录确认实际恰为该 4 个 origin-guard 文件。cases 实际 **276 文件 = 270 基础（45×6：2 JSON+4 基础日志）+ 6 份额外 multi-client 日志**（JD-MULTI-01 `java-client-second.log`/`rust-client-second.log`、JD-MULTI-02 `java-client-reconnect.log`/`rust-client-reconnect.log`、JD-MULTI-03 `java-client-takeover.log`/`rust-client-takeover.log`，6 份在 evidence 与 artifacts 均存在）；报告 §7 列出的 **顶层 19 文件** 与 SE 实际枚举的 19 个顶层文件逐一相等；19+276=**295 文件**，与证据目录实际计数相等；报告 5 个相对 Markdown 链接全部存在。无缺文件/错误数量。
- **F-115-03 closed**：失败尝试目录新增 `README.md`（6,447B / `7f8045d7c40bc7c99054fcee7a5140c6f025d2feaa6b577908204aea744e3142`），首段明确 **INVALID / NOT_FINAL / 非正式结果**，不得引用 JSON 的 `isFinal=true/formalE2EExecuted=true/finalGateStatus=PENDING` 标签；正文载明实际 **33 CONSISTENT/11 INTENTIONAL_DIFFERENCE/0 REGRESSION/0 NOT_RUN/1 BLOCKED(ENV)/exit2**、JD-B-07 BLOCKED 由 token `-0PlT2Vh…` 经 `--token` argv 被 clap 拒（`unexpected argument '-0'`）、`own_pids_terminated.ok=true` 只代表 184 条 tracked cleanup rc=0、未跟踪自有 `httpx-server.exe` **PID 22460** 列于失败 checks.tasklist 且已由 TSE `taskkill /PID 22460 /T /F` 终止/核实无残留、**正式结果仅 `final-20261221-1648-t112`**、不得作为通过。报告 §6/§7 已补同样说明。失败尝试原 8 份历史 JSON/日志未改（JSON 仍 339,998B/`7a3c5a8f…`；8 份旧文件大小逐一未变；目录仅由 391,387B 增至 397,834B，新增恰为 README 6,447B）；报告确认历史 JSON 的 final 标签对该失败尝试无效。SE t115 后续加固项已登记于 README §5、报告 §6、provenance：`own_pids_terminated` 未来同时要求 `tasklist_related_images_at_end==[]` 或拆 `tracked_cleanup_ok`/`no_related_processes_left`；**t117 未改 runner**（仍 73,053B/`26914db8…`），未静默替换正式 run 证据；正式 run 的 186 条 cleanupRecords 全 rc=0 且 tasklist=[] 未变。
- **正式结果/口径/RC 未变**：正式 `java-diff-results.json` 仍 340,338B / `5cab820f426731548418aeb3b3fb430c19f8905f295e62393a81c939375b8195`（evidence 与 artifacts 相同），transcript 仍 20,768B / `15783ffa94e5e9e7b9d9f1445ef81921a63f2046cd8622aa7581da646cf44f7a`；runId `final-20261221-1648-t112`、45/45、**34 CONSISTENT / 11 INTENTIONAL_DIFFERENCE / 0 REGRESSION / 0 NOT_RUN / 0 BLOCKED(ENV) / exit0**、isFinal=true/formalE2EExecuted=true、cleanupRecords 186 全 rc0、tasklist=[] 均不变。runner/e2e 哈希 `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad`（73,053B）/`8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9`（72,024B）未变；SE 裁定 33,522B/`8818419d…` 未变；RC server `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`（9,878,528B）、client `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`（5,801,984B）与 artifacts pinned 一致；web/out 与 pinned web-out 65 files/1,087,962B/aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`；t111 snapshot 39 文件 changed=[]/missing=[]；旧 t104/t105/t107/t110 manifest 35/293/303/21 全部 bad=0/missing=0；origin clean HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。**无新 findings。**
- **报告/门禁措辞**：报告已加 t117 修订记录（L7）、§6 更正、§7 归档实况、§8 SE 栏“t115 findings → t117 已修订；t118 复审 pending”、页脚“t118 复审 pending / PM JD-05 待签”，未越权宣称 SE pass/最终验收；TSE 签 2 passed 与正式 run 一致。本复审通过后，SE 栏/PM 签署可由 TSE/PM 在最终归档时更新为实际签署状态（非本文件修改范围）。

## 1. 复审材料与哈希（SE 实测）

| 材料 | 大小 / SHA-256 | 核验 |
|---|---|---|
| `docs/reports/java-diff-e2e-report.md`（t117 当前版） | **43,523B / `6ad287c8a2b2fdd692c2b059d42786ed083d1a94895a120029f4c1c8a1e4a8f0`**（mtime 17:24:17） | 当前文件与任务给定一致；与证据 `formal-report-snapshot.md` 逐字节一致 |
| `formal-report-snapshot.md` | 43,523B / `6ad287c8a2b2fdd692c2b059d42786ed083d1a94895a120029f4c1c8a1e4a8f0` | 新报告正式快照，一致 |
| `formal-report-snapshot-pre-t117.md` | 38,215B / `49f67ac3fcd5a655dea66bf4645e24de965aefea2067fb076444d93a20736964` | 修订前旧报告审计快照，哈希与 t115 一致，保留未改 |
| `report-data.json` | 33,286B / `3f2b997824cf1000372eb6ea5fad0ac3ab0718e134f005a9187f8daf40e64544` | 校验通过；`reportRevision` 记录 t117 report 新/旧大小哈希、前后快照名、findingsAddressed F-115-01/02/03、seReviewStatus=t118 pending、仅报告/归档/manifests 修订不重跑 |
| `provenance.txt` | 5,664B；含 t117 追加段 | 新/旧报告哈希、snapshot 相等、report-data、README hash/size、历史失败文件未改、runner/e2e/正式结果/RC 未变、followUpHardening 已记；t117 段与实测一致 |
| `artifacts-written-sha256.txt` | 1,805B；**13 条**（无注释/解析异常） | **13/13 hash+size 全部通过**（t117 快照，校验时点见 §5 注） |
| `evidence-sha256.txt` | 31,953B；**294 条**（清单自身除外；证据目录 295 文件） | **294/294 hash+size 全部通过，bad=0/missing=0** |
| 正式 `java-diff-results.json` | 340,338B / `5cab820f426731548418aeb3b3fb430c19f8905f295e62393a81c939375b8195` | 与 t115 记录一致；evidence==artifacts；未改 |
| 正式 `transcript.log` | 20,768B / `15783ffa94e5e9e7b9d9f1445ef81921a63f2046cd8622aa7581da646cf44f7a` | 与 t115 记录一致；evidence==artifacts；未改 |
| `tests/acceptance/java_diff_e2e.py` | 72,024B / `8ff3f075d90af9296121abe24b3c7d3dd2e540a0927ddb93af73ccf710e16cb9` | 未改（与 t107/t115 一致） |
| `tests/acceptance/java_diff_runner.py` | 73,053B / `26914db811c1ec896e069a1c93a12d1408956926e06554f7adc940f55be307ad` | 未改（与 t115 一致；t117 未改 runner） |
| 旧 SE t115 记录 `docs/reviews/java-diff-final-se-review.md` | 29,459B / `9d603207122b84f561153d5050f5c899604e090330e60f8a4c1187156401f7ea` | 原样保留（mtime 17:15:56，早于 t117 修订；SE 未改写） |
| 失败尝试 README | 6,447B / `7f8045d7c40bc7c99054fcee7a5140c6f025d2feaa6b577908204aea744e3142` | 新增且内容符合 F-115-03 requiredFix |
| 失败尝试 `java-diff-results.json` | 339,998B / `7a3c5a8fea87fd8f3b33b46e2736ba07d7d9ca0fb4b8d1166412bd89ae470af6` | 与 t115 记录一致；历史 JSON 未改 |
| RC server / client | `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa` / 9,878,528B；`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b` / 5,801,984B | target/release 与 artifacts `rust-bin/` 逐一相等；与 t115 一致 |
| web/out 与 artifacts web-out | 各 65 files / 1,087,962B / aggregate `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f` | SE 按 runner `sorted(WindowsPath.rglob)` manifest 独立重算，与 t115 一致 |
| t111 snapshot | 39 文件 vs 当前 changed=[]/missing=[] | 未漂移 |
| artifacts 总数 | 348 文件 / 17,687,388B | 与 t115 记录相同（未变） |
| 证据目录总数 | **295 文件 / 1,114,243B** = 顶层 19 + cases 276 | 与报告 §7 一致 |
| origin | status/diff 空；HEAD=`d64ae14ab4fcba4422797012d37c149a50881614` | clean，未被修改 |

补充：requirements.md（270,788B/`71f94d6b…`）与 wbs-wave2.md（96,638B/`e071840d…`）哈希/mtime 未变，未被 t117 改动。

## 2. Findings 关闭逐项核对

| Finding | 原问题（t115） | t117 修订实测 | 结论 |
|---|---|---|---|
| **F-115-01 low** | 报告 §7 引用不存在的 `changed-files-sha256.txt` | 报告全文该名 0 命中；§7 改指真实 `artifacts-written-sha256.txt`（13 条；hash/size 全部通过；内容逐项对应 report/runner/矩阵/README/test-plan/review-log/正式结果/provenance/rc-freeze/新快照/旧快照/失败 README/report-data）；报告哈希与快照/manifests 同步为 43,523B/`6ad287c8…`；旧报告 49f67ac3 保存于 pre-t117 快照 | **closed** |
| **F-115-02 low** | origin guard `.log` 数量、cases 文件数描述不符 | 报告 L37/L161/L176 改为三份 JSON + 唯一 `origin-guard-final.log`（实际枚举 4 文件一致）；§7 列出顶层 19 文件（SE 枚举逐一相等）；cases 276=45×6 基础 + 6 份额外 multi-client 日志（列名与实际一致，evidence/artifacts 均存在）；19+276=295 实际一致；5 个相对 Markdown 链接全部存在；无缺项/错计 | **closed** |
| **F-115-03 low** | 失败尝试目录无自身无效说明；JSON final 标签与残留 PID/检查语义矛盾；报告未说明 | 新增 README.md（6,447B/`7f8045d7…`）明确 INVALID/NOT_FINAL、不得引用；列真实 33/11/0/0/1 exit2、JD-B-07 clap `-0`、历史 final 标签无效、tracked_cleanup 184 条 vs 未跟踪 PID22460（列于 tasklist）已 taskkill 终止/无残留、正式结果仅 final-20261221-1648-t112、不得作通过；报告 §6/§7 同步说明；旧 8 文件哈希/大小未改（仅新增 README）；runner/e2e 哈希未变；own_pids/half-start 加固记录于 README §5、报告 §6、provenance，未静默改正式证据 | **closed** |

**新 findings：0。**

## 3. 正式结果/证据未改的复核

- 正式结果 JSON 哈希 `5cab820f…` 未变，summary 仍 `runId=final-20261221-1648-t112`、`isFinal=true`、`formalE2EExecuted=true`、counts `{CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、exit0、cleanupRecords 186 全 rc0；tasklist_related_images_at_end=[]。t115 已对全部 45 例用未改 `evaluate_case` 独立重评 34/11/0、90 份 case JSON facts/180 日志/报告 45 行核对；本轮正式结果、transcript、artifacts 总数（348 文件/17,687,388B）与 t115 记录完全一致，且 t117 provenance 声明不改结果/RC/runner/e2e；SE 未发现任何改写。
- 旧 t104（35）、t105（293）、t107（303）、t110（21）evidence manifests 本轮重新逐文件校验：全部 **bad=0/missing=0**；t115 旧复核记录 `9d603207…` 保留原样；旧 t115 报告快照 `49f67ac3…` 保留为 pre-t117 快照。
- 证据目录新增/更新仅限报告副本（新快照、旧快照留存）、manifests/provenance/report-data；cases 仍 276 文件、各文件由新 `evidence-sha256.txt` 覆盖并全部匹配；artifacts 完整未改（348 文件 / 17,687,388B）；RC/pinned/web-out/t111 全一致；origin clean。
- runner/e2e 未改；own_pids 检查未来加固仅登记（README §5/报告 §6/provenance），未改当前 runner，因此不破坏正式 run 哈希；符合“后续加固恰当登记、不静默替换正式证据”的要求。

## 4. 报告文本/门禁核对

- t117 修订版报告结构完整（§0–§8）；L7 修订记录说明仅修订报告引用/数量/失败尝试说明与证据 manifests、不重跑、不改结果/RC/runner/e2e/允许差异；§0 正式结果与摘要仍 34/11/0/0/0、TSE 签 2 passed、SE/PM 待签；§6 范围/限制/不越权仍保留；§7 归档实际清单与上述独立枚举一致；§8 签名表仍准确写 TSE passed、SE t115 findings→t117 修订→t118 复审 pending、PM pending；页脚不宣称最终验收。无越权/虚假陈述。
- SE 复核通过后：**F-115-01/F-115-02/F-115-03 全关闭，t117 修订版正式报告与归档可交 PM 作 JD-05 最终门禁签署（推荐 PM 签 3）**；最终验收仍需三签终验（最终签署文件 `docs/reviews/final-signoff.md` 等 PM 流程），本文件不代签 PM、不代签 TSE、不宣称最终验收已通过。TSE/PM 可在最终归档时把报告 §8 SE 栏与页脚更新为本复审结论（非 SE 本任务写入范围）。

## 5. 说明（append-only review-log 与 t117 manifest 时点）

- SE 在写入本复审记录前校验 t117 的 `artifacts-written-sha256.txt` 13 条（含 `docs/reviews/review-log.md`）**全部匹配**；随后按任务允许仅向 `docs/reviews/review-log.md` 追加 t118 行（append-only，不修改旧行），该文件哈希自然前进。`artifacts-written-sha256.txt` 为 t117 修订时点快照，SE 未改写它；因此在本复审记录落盘后，13 条中仅 `docs/reviews/review-log.md` 一项因追加记录而不再等于 t117 时点哈希，其余 12 项、全部 294 条 `evidence-sha256.txt`、正式结果/cases/RC 等均不变。此属复核日志追加的预期漂移，不构成 t117 证据缺陷或新 finding；如 PM 最终签署要求 manifest 与当前工作区逐字一致，可由 TSE/PM 在最终归档时刷新该行哈希（并同步 provenance 如需要），不涉及任何结果/证据内容变化。
- SE 仅写 `docs/reviews/java-diff-final-se-rereview.md` 与本 `review-log.md` 追加；未改报告、证据/manifests、实现、测试、脚本、配置或 origin。本复审为文档/归档复核，不重跑 45 例、不触发新运行。

## 6. 结论与签署

| 项 | 内容 |
|---|---|
| F-115-01 / F-115-02 / F-115-03 | **全部 closed**（low；详见 §2） |
| 新 findings | **0** |
| 正式结果/证据/RC/冻结/旧记录 | 独立核验未变；34 CONSISTENT / 11 INTENTIONAL_DIFFERENCE / 0 REGRESSION / 0 NOT_RUN / 0 BLOCKED(ENV) / exit0；无产品/证据缺口 |
| **SE t118 复审结论** | **`pass`**：接受 t117 修订后的最终报告（43,523B/`6ad287c8a2b2fdd692c2b059d42786ed083d1a94895a120029f4c1c8a1e4a8f0`）及归档/manifests；关闭 F-115-01/02/03；**认可交 PM 作 JD-05 最终门禁签署（推荐 PM 签 3）**；最终验收仍待三签终验，SE 不代签 PM，不宣称最终验收/项目完成。 |

*SE 独立复审 t118 · 2026-12-21 · 复审 pass（F-115-01/02/03 全 closed；无新 findings；正式结果/RC/冻结未变）；仅写 `docs/reviews/java-diff-final-se-rereview.md` 并追加 `review-log.md`。*