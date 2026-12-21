# Java 差分 E2E 正式执行摘要（最终 RC 正式 E2E；SE 复核/PM JD-05 签署待完成）

- runId: `final-20261222-r2-0410-tse2`
- 生成时间: 2026-12-22T04:13:34+08:00
- 运行属性: **final RC formal E2E（preliminary=false, notFinal=false, isFinal=true, formalE2EExecuted=true）；finalGateStatus=FINAL_E2E_EXECUTED_PENDING_SE_REVIEW_AND_PM_SIGNOFF**（正式报告见 docs/reports/java-diff-e2e-report.md；待 SE 复核/PM 签署）
- 退出码: **0**（0=无 REGRESSION 且无 NOT_RUN/BLOCKED；1=有 REGRESSION；2=阻塞/未运行；正式 E2E 已符合 0 REGRESSION/NOT_RUN/BLOCKED，仍待 SE 复核 + PM JD-05 最终门禁签署，不代签最终验收）

## 统计

| 状态 | 数量 |
|---|---:|
| CONSISTENT | 34 |
| INTENTIONAL_DIFFERENCE | 11 |
| REGRESSION | 0 |
| NOT_RUN | 0 |
| BLOCKED(ENV) | 0 |

## 逐例

| case | category | status | reason / differences | evidence |
|---|---|---|---|---|
| JD-M-01 | methods | CONSISTENT | 全部比较维度一致 | cases/JD-M-01/JD-M-01-java.json / -rust.json |
| JD-M-02 | methods | CONSISTENT | 全部比较维度一致 | cases/JD-M-02/JD-M-02-java.json / -rust.json |
| JD-M-03 | methods | CONSISTENT | 全部比较维度一致 | cases/JD-M-03/JD-M-03-java.json / -rust.json |
| JD-M-04 | methods | CONSISTENT | 全部比较维度一致 | cases/JD-M-04/JD-M-04-java.json / -rust.json |
| JD-M-05 | methods | CONSISTENT | 全部比较维度一致 | cases/JD-M-05/JD-M-05-java.json / -rust.json |
| JD-M-06 | methods | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_METHOD_REJECTION]: 旧 Java 对未知/非白名单方法抛错或无 HTTP 响应；Rust 按 R-68 返回 405，属有意改进 | cases/JD-M-06/JD-M-06-java.json / -rust.json |
| JD-P-01 | path | CONSISTENT | 全部比较维度一致 | cases/JD-P-01/JD-P-01-java.json / -rust.json |
| JD-P-02 | path | CONSISTENT | 全部比较维度一致 | cases/JD-P-02/JD-P-02-java.json / -rust.json |
| JD-P-03 | path | CONSISTENT | 全部比较维度一致 | cases/JD-P-03/JD-P-03-java.json / -rust.json |
| JD-P-04 | path | CONSISTENT | 全部比较维度一致 | cases/JD-P-04/JD-P-04-java.json / -rust.json |
| JD-P-05 | path | CONSISTENT | 全部比较维度一致 | cases/JD-P-05/JD-P-05-java.json / -rust.json |
| JD-S-01 | status | CONSISTENT | 全部比较维度一致 | cases/JD-S-01/JD-S-01-java.json / -rust.json |
| JD-S-02 | status | CONSISTENT | 全部比较维度一致 | cases/JD-S-02/JD-S-02-java.json / -rust.json |
| JD-S-03 | status | CONSISTENT | 全部比较维度一致 | cases/JD-S-03/JD-S-03-java.json / -rust.json |
| JD-S-04 | status | CONSISTENT | 全部比较维度一致 | cases/JD-S-04/JD-S-04-java.json / -rust.json |
| JD-S-05 | status | CONSISTENT | 全部比较维度一致 | cases/JD-S-05/JD-S-05-java.json / -rust.json |
| JD-H-01 | headers | CONSISTENT | 全部比较维度一致 | cases/JD-H-01/JD-H-01-java.json / -rust.json |
| JD-H-02 | headers | CONSISTENT | 全部比较维度一致 | cases/JD-H-02/JD-H-02-java.json / -rust.json |
| JD-H-03 | headers | CONSISTENT | 全部比较维度一致 | cases/JD-H-03/JD-H-03-java.json / -rust.json |
| JD-H-04 | headers | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_HEADER_POLICY]: 旧 Java 固定头过滤列表；Rust 按 R-70/R-71 过滤 Connection 逐项 hop-by-hop 头（X-Remove/Keep-Alive/Upgrade/Proxy-Authenticate 等）并保留端到端头，属有意改进 | cases/JD-H-04/JD-H-04-java.json / -rust.json |
| JD-H-05 | headers | CONSISTENT | 全部比较维度一致 | cases/JD-H-05/JD-H-05-java.json / -rust.json |
| JD-H-06 | headers | CONSISTENT | 全部比较维度一致 | cases/JD-H-06/JD-H-06-java.json / -rust.json |
| JD-H-07 | headers | CONSISTENT | 全部比较维度一致 | cases/JD-H-07/JD-H-07-java.json / -rust.json |
| JD-B-01 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-01/JD-B-01-java.json / -rust.json |
| JD-B-02 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-02/JD-B-02-java.json / -rust.json |
| JD-B-03 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-03/JD-B-03-java.json / -rust.json |
| JD-B-04 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-04/JD-B-04-java.json / -rust.json |
| JD-B-05 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-05/JD-B-05-java.json / -rust.json |
| JD-B-06 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-06/JD-B-06-java.json / -rust.json |
| JD-B-07 | bodies | CONSISTENT | 全部比较维度一致 | cases/JD-B-07/JD-B-07-java.json / -rust.json |
| JD-SSE-01 | sse | CONSISTENT | 全部比较维度一致 | cases/JD-SSE-01/JD-SSE-01-java.json / -rust.json |
| JD-SSE-02 | sse | CONSISTENT | 全部比较维度一致 | cases/JD-SSE-02/JD-SSE-02-java.json / -rust.json |
| JD-SSE-03 | sse | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_SSE_ABORT_SEMANTICS]: 旧 Java 对 SSE 中断/取消的传播与收尾语义与 Rust 新契约（R-77/R-78）不同；以 Rust 合约与合理性测试为准，记录为有意差异 | cases/JD-SSE-03/JD-SSE-03-java.json / -rust.json |
| JD-SSE-04 | sse | CONSISTENT | 全部比较维度一致 | cases/JD-SSE-04/JD-SSE-04-java.json / -rust.json |
| JD-SSE-05 | sse | CONSISTENT | 全部比较维度一致 | cases/JD-SSE-05/JD-SSE-05-java.json / -rust.json |
| JD-CONC-01 | concurrency | CONSISTENT | 全部比较维度一致 | cases/JD-CONC-01/JD-CONC-01-java.json / -rust.json |
| JD-CONC-02 | concurrency | CONSISTENT | 全部比较维度一致 | cases/JD-CONC-02/JD-CONC-02-java.json / -rust.json |
| JD-ERR-01 | target-errors | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | cases/JD-ERR-01/JD-ERR-01-java.json / -rust.json |
| JD-ERR-02 | target-errors | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | cases/JD-ERR-02/JD-ERR-02-java.json / -rust.json |
| JD-ERR-03 | target-errors | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | cases/JD-ERR-03/JD-ERR-03-java.json / -rust.json |
| JD-ERR-04 | target-errors | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | cases/JD-ERR-04/JD-ERR-04-java.json / -rust.json |
| JD-ERR-05 | target-errors | INTENTIONAL_DIFFERENCE | 有意差异 [OLD_ERROR_MAPPING_500]: 旧 Java 目标失败统一 500 空体；Rust 按 R-82/api-contract 映射 502（连接/读失败）或 504（超时），属有意改进 | cases/JD-ERR-05/JD-ERR-05-java.json / -rust.json |
| JD-MULTI-01 | multi-client | INTENTIONAL_DIFFERENCE | 有意差异 [NEW_MULTI_CLIENT]: 旧 Java 为单隧道单客户端；Rust 支持多客户端连接与分发（R-57/R-62），属有意改进 | cases/JD-MULTI-01/JD-MULTI-01-java.json / -rust.json |
| JD-MULTI-02 | multi-client | INTENTIONAL_DIFFERENCE | 有意差异 [NEW_DISCONNECT_WAIT]: 旧 Java 客户端断连后服务不可用/不自动恢复；Rust 实例不退出、请求 503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64），属有意改进 | cases/JD-MULTI-02/JD-MULTI-02-java.json / -rust.json |
| JD-MULTI-03 | multi-client | INTENTIONAL_DIFFERENCE | 有意差异 [NEW_DISCONNECT_WAIT]: 旧 Java 客户端断连后服务不可用/不自动恢复；Rust 实例不退出、请求 503 NO_CLIENT_CONNECTED 等待并在新客户端接入后恢复（R-62/R-63/R-64），属有意改进 | cases/JD-MULTI-03/JD-MULTI-03-java.json / -rust.json |

## 证据与交接

- 机器可读结果: `D:\proxy\new\tests\artifacts\final-20261222-r2-0410-tse2\java-diff\java-diff-results.json`
- 每例观察: `D:\proxy\new\tests\artifacts\final-20261222-r2-0410-tse2\java-diff\cases/<case-id>/<case-id>-{java,rust}.json` 与同目录四份日志
- 原始终端日志: `D:\proxy\new\tests\artifacts\final-20261222-r2-0410-tse2\java-diff\transcript.log`
- 证据目录: `D:\proxy\new\tests\artifacts\final-20261222-r2-0410-tse2\java-diff`

> FINAL RC formal E2E executed：本摘要来自最终 RC 冻结副本的正式 45 例执行；正式报告为 docs/reports/java-diff-e2e-report.md；JD-05 最终门禁仍须 SE 独立复核 + PM 最终签署，TSE 不代签最终验收。
