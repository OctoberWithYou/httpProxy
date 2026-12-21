# PM JD-05 最终门禁签署 — R2 最终 RC Java 差分 E2E 正式报告（WP-TSE-JAVADIFF-C-R2）

| 项 | 内容 |
|---|---|
| 门禁对象 | R-161 / JD-01…JD-05 / AC-161.1–AC-161.3（R2 最终 RC）；正式报告 `docs/reports/java-diff-e2e-report.md`（45,629B / SHA-256 `634aafd63af6daa4f41ff171776bc4a5e8e596dde9a1dc3ec1dec88d828f7707`，195 行；= 证据 `formal-report-snapshot.md`；TSE t151 正式版，旧 RC 报告 43,523B/`6ad287c8…` 保存为该证据目录 `formal-report-snapshot-pre-r2.md` 历史保留） |
| 正式运行 | run-id `final-20261222-r2-0410-tse2`；2026-12-22 04:07:07–04:13:34 +08:00，387.0s；最终模式 `preliminary=false / notFinal=false / isFinal=true / formalE2EExecuted=true` |
| 正式结果 | **45/45 例、9 类全覆盖：CONSISTENT=34、INTENTIONAL_DIFFERENCE=11、REGRESSION=0、NOT_RUN=0、BLOCKED(ENV)=0、exit=0**；证据 `docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/**`（299 文件 1,134,542B；`evidence-sha256.txt` 298 条；PM 独立复核 **298/298 hash+size 全通过，bad=0/missing=0**）；artifacts `tests/artifacts/final-20261222-r2-0410-tse2/java-diff/**`（348 文件/17,879,073B） |
| 最终 RC（R2） | release server 10,036,736B / 01:05:31 / `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`；release client 5,807,104B / 02:23:51 / `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`；web/out 65 files / 1,087,962B / `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`；803 文件快照 `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`；origin clean `d64ae14ab4fcba4422797012d37c149a50881614` |
| 三签状态 | **TSE 签 2：`passed`**（t151，2026-12-22；45/45、34/11/0/0/0、exit0）→ **SE 独立复核：`pass`**（t152，2026-12-22；记录 `docs/reviews/java-diff-r2-se-review.md` 29,024B / `75706f7d7425f22214294775ade2d3d95e32ef40bcba007574a01b8c57d56e24`；无 blocker/high/medium）→ **PM JD-05 最终门禁：`approved`（签 3，2026-12-22 04:27 +08:00）** |
| **门禁结论** | **WP-TSE-JAVADIFF R2 最终门禁 `PASSED`；R-161/JD-05 通过（报告门禁）；无 REGRESSION、无 NOT_RUN、无 BLOCKED、允许差异未放宽。** 本记录确认 Java 差分强制门禁在 R2 最终版本上满足；**不等于整个项目最终验收已通过**（仍待 R2 Docker 隔离网段真实运行结果、TSE 最终验收报告与 SE/TSE/PM 最终三签终验）。 |

## 1. PM 独立只读复核（2026-12-22T04:26:41 +08:00）

- 独立重算：正式报告 45,629B/`634aafd6…`；SE 复核记录 29,024B/`75706f7d…`；`docs/reviews/evidence/java-diff/final-20261222-r2-0410-tse2/evidence-sha256.txt` **298/298** 文件 SHA-256+size 匹配（bad=0/missing=0；目录 299 文件 1,134,542B=298 清单 + manifest 自身）；正式结果 JSON 340,710B/`807c3d1cbc7b703189a9f9c394b61454686849cb2bf0b9f1dc2e3096532090b3`（TSE 报告/SE 复核一致），独立解析：`runId=final-20261222-r2-0410-tse2`、`counts={CONSISTENT:34, INTENTIONAL_DIFFERENCE:11, REGRESSION:0, NOT_RUN:0, BLOCKED(ENV):0}`、`exit=0`、`isFinal=true`、`cases=45`，逐例重数 CONSISTENT=34 / INTENTIONAL=11；`origin` 干净（HEAD `d64ae14…`、status 0 行）。
- 核对最终 RC 哈希与 R2 冻结一致；矩阵 `java_diff_e2e.py` 72,024B/`8ff3f075…`、runner `java_diff_runner.py` 73,053B/`26914db8…`、SE t106 裁定 `8818419d…`、允许差异 8 项与判定逻辑未改；旧 t104(35)/t105(293)/t107(303)/t110(21)/t112(294) 证据 manifest 未改写。
- 采信 SE t152 独立复核：用未改 `evaluate_case` 对 45 例 facts 重评 0 不一致；11 项 INTENTIONAL 均既有 6 个允许码、`rust_expect` 全满足、`rust_violations=[]`、`missing_facts=[]`；echo 三例按 SE t106 方案 A 7 稳定字段 CONSISTENT（raw 整包哈希仅诊断）；10 个严格非 echo raw `body_sha256` 例双侧逐一相等；报告 45 行/§4.2 11 行与结果一致；无隐藏 REGRESSION/NOT_RUN/BLOCKED 或放宽口径。

## 2. JD-01…JD-05 最终门禁逐项结论（R2）

| 子项 | 结论 | 依据 |
|---|---|---|
| JD-01 只读隔离与元数据/哈希 | **满足** | Java baseline 仅临时副本运行，origin before/after/final CLEAN `d64ae14…`；R2 release/web-out/源码哈希、baseline jar 21,157,627B/`9fc33d83…`/keystore 2,248B/`d9431cef…`、矩阵/裁定/脚本哈希均有记录；cleanupRecords 186 全 rc=0、`tasklist_related_images_at_end=[]`、无残留；旧证据保留。 |
| JD-02 对比维度 | **满足** | 45/45、9 类全覆盖（methods 6/path 5/status 5/headers 7/bodies 7/sse 5/concurrency 2/target-errors 5/multi-client 3）；真实双栈 Server+Client 各自端到端对同类型本地目标；逐例双侧 JSON/日志齐全。 |
| JD-03 分类与允许差异 | **满足** | 34 CONSISTENT、11 INTENTIONAL_DIFFERENCE（全部既有允许码：OLD_METHOD_REJECTION、OLD_HEADER_POLICY、OLD_SSE_ABORT_SEMANTICS、OLD_ERROR_MAPPING_500×5、NEW_MULTI_CLIENT、NEW_DISCONNECT_WAIT×2；均满足 rust_expect）、0 REGRESSION；允许差异集保持 8、`evaluate_case` 未改；echo 三例按 t106 方案 A；逐例分类与旧 t112 一致 0 回归。 |
| JD-04 报告与证据 | **满足** | R2 正式报告结构/元数据/45 例逐项表/11 项差异依据/证据索引/范围限制完整；SE t152 独立复核 pass；299 文件证据/298 条 manifest 全通过；旧报告快照保留；README/test-plan §8.12 仅状态同步、不越权。 |
| JD-05 最终门禁 | **满足** | TSE 签 2 passed（t151）+ SE 独立复核 pass（t152）+ PM approved（本记录）；无 REGRESSION/NOT_RUN/BLOCKED；在 PM 三签冻结的 R2 最终 RC 上正式执行。 |

## 3. 范围、限制与后续

- 范围限制：单机 Windows 11 功能对比（非跨机/性能 SLA）；旧 Java v2 仅作对照（不要求与新 HPX3 v3 互通，R-145 非目标）；旧 Java origin-form/旧行为仅历史对照；性能不在 R-161 判定（t110 预热校准为探索性参考）；新最终 RC 为 R2（server `6578fa3a…` + client `bfea9af0…` + web/out `d6ca7513…`）。
- R2 取代旧候选：旧 t112/旧 RC（c280…/7a05…）报告仅作历史归档，R1 QA/Java 结果不用于最终判定；PM 此前 R1 的 JD-05 从未签署，本记录是对 R2 的正式门禁签 3。
- 正式报告文件保持 TSE t151 输出（其 §8 仍列 SE/PM 待签为 TSE 历史时点表述）；SE t152 复核记录与本 PM 门禁记录共同补齐三签，不修改已复核报告内容/证据哈希（报告/证据/冻结对象与 SE 复核时一致：SE 复核报告 45,629B/`634aafd6…`）。
- 后续：R2 Docker 隔离网段首次真实运行（正在/由 TSE tse2 执行）完成后，TSE 汇总 `docs/acceptance-report.md` 与 `docs/reviews/final-signoff.md`，经 SE/TSE/PM 最终三签终验；在此之前不得宣称整个项目最终验收完成。
- 本记录仅 PM 写入 `docs/reviews/java-diff-r2-pm-jd05-gate.md` 与 `review-log.md` 索引；未改实现/源码/矩阵/runner/报告/证据/测试/脚本/配置/契约/release/origin。

*PM JD-05 最终门禁签署 · R-161/WP-TSE-JAVADIFF-C-R2 · R2 最终 RC 正式 45 例（34/11/0/0/0, exit0）· TSE t151 passed（签 2）+ SE t152 pass（独立复核）+ PM approved（签 3，2026-12-22 04:27 +08:00）· 门禁 PASSED（项目最终验收仍待 R2 Docker 实跑、TSE 终验报告与最终三签）*