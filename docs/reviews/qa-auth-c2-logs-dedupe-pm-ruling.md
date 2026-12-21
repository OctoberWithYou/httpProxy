# PM 裁定：QA-AUTH-C2 日志页同键去重（R2 期间 QA 观察）

- **日期/裁定人**：2026-12-22（PM）
- **背景**：qa-auth3 在 R2 新最终 RC（release server `6578fa3a…` / client `bfea9af0…` / `web/out` `d6ca7513…`）的 QA-AUTH 全量复测中发现：日志页在启动后会把两条同毫秒的“管理入口 HTTPS 监听已绑定”日志合并成一行（UI 4 行 vs API 5 条 `startup`；分页场景 UI 77 行 vs API 78 条）。两条 API 日志的 `ts`、`level`、`module`、`message`、`instanceId` 等可见字段相同，仅结构化 `local_addr` 不同（IPv4 通配与 IPv6 监听）。根因是 `web/src/components/logs/logsModel.ts` 的 `logItemKey()` 未包含 `local_addr`，`mergeLogItems` 在同页和跨页合并时按该键去重；`LogsFeed` 仅渲染时间/级别/模块/实例/内容列，不显示 `local_addr`。
- **需求核对**：`requirements.md` R-132/AC-132.1–AC-132.4：日志页须可见最近/启动日志行、列齐全、级别清晰、最新在上；登录失败 warn 行可查验；关键字/实例筛选正确、清空恢复；超过一页可加载更多且“追加更早日志且不重复”；空态正确。接口 `/api/logs` 返回所有条目（含结构化字段）。需求未规定 UI 必须逐条显示可见列完全相同的重复感官行，也未要求在日志表展示 `local_addr`。
- **裁定**：按 **B（可接受/预期行为，非本轮产品缺陷）**处理，记作 **QA-AUTH-C2 low-risk UX/observability observation（accepted/deferred）**：
  1. R2 最终 RC 无需因 C2 修改前端或重建；C2 不作为 P0/P1 阻塞项。它不影响已有接口/日志文件/结构化字段（API 仍完整返回两条 distinct 条目，local_addr 可查）。
  2. 授权 qa-auth3 仅校准 QA 自有 `logs.spec.ts` 的断言口径：以“可见内容键去重后的 UI 行数”（如 UI=4 对应 API 5 条中 1 对同键、UI=77 对应 API 78 条中 1 对同键）核对，同时在报告/测试中明确记录 API 原始条数、distinct 条数、去重原因，不能静默弱化；必须保留并加强 keyword 过滤只显示匹配行、清空恢复、实例/级别筛选、加载更多追加更久且可见行无重复、空态等核心断言；不得改生产/前端。
  3. 作为可选后续改进登记：日志页未来可展示 `local_addr`（或在同页保留跨 IPv4/IPv6 的两条监听日志），以改进可观测性；需在后续版本走正常评审/验收，不影响本轮 R2。
- **不予通过为缺陷的原因**：两条事件在 UI 全部展示列上完全相同、同毫秒同文案；AC-132.4 明确要求加载/翻页“不重复”，以可见内容键合并是合理实现；无用户可见日志内容丢失（若用户需要查看两条监听地址，可通过 API/日志文件）；未发现对 P0 功能/错误处理/安全的影响。C2 非 C1 回归，也非旧 D01–D05；旧 R1 的 77-vs-78 初判“实时计数竞态”被 qa-auth3 纠正为确定性的去重行为。
- **记录**：qa-auth3 最终 QA-AUTH R2 报告将 C2 列为“PM 接受的 low 观察（非阻塞）”；R2 TSE/SE/PM 签署记录保持不变（C2 不改 R2 身份与范围；测试脚本校准 `logs.spec.ts`/`test_logs.py` 属 QA 测试侧，不改 release 二进制或生产源码）。本裁定仅 PM 记录，不改生产/测试/证据。

*PM · 2026-12-22 03:05 +08:00*