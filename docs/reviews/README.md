# 评审记录目录（`new/docs/reviews/`）

本目录是 [`quality-gate.md`](../quality-gate.md) 三签门禁的**正式留痕**：任何任务 review、里程碑（M0–M4）与最终验收的 owner 自检、SE 评审（verdict）、TSE 验证、PM 最终签署均在此追加记录；未在此留痕或三签不全者不算通过。

## 文件约定

| 文件 | 用途 | 维护者 |
|---|---|---|
| `review-log.md` | 总索引：任务/轮次/被评对象/四段状态/当前结论/后续任务 | SE 追加；TSE/PM 可在对应记录中签署 |
| `t<task>-<scope>-r<round>.md` | 单任务评审记录（如 `t6-wp00-r1.md`、`t16-wp00-r2.md`、`t7-fe0-r1.md`） | SE 创建并写评审；TSE/PM 在对应分节追加签署 |
| `milestone-M0.md` … `milestone-M4.md` | 里程碑三签门禁记录 | SE 汇总；TSE/PM 签署 |
| `final-signoff.md` | 最终验收三签页（引用 `docs/acceptance-report.md`） | SE/TSE/PM 签署 |

## 规则（摘要，完整见 `quality-gate.md`）

1. 流程顺序固定：**owner 自检 → SE 代码/架构 review（verdict）→ TSE 验证 → PM 最终签署**；SE 未 `pass` 前 TSE 不得签通过；任一签缺失、针对旧快照、或存在未关闭 blocker/high/medium finding → **不通过**。
2. 三签 = **SE review pass + TSE 验证 passed + PM 最终签署**；owner 自检为前置必备，不得代签/自签（SE 编写的文档由 TSE 验证、PM 签署，SE 自检不算 SE 评审签）。
3. 只对签字时的最终快照有效；修复/改动后按新 round 复审/复验；历史轮次记录保留、不覆盖结论。
4. Findings 用统一结构：`id / severity(blocker|high|medium|low) / file / line / problem / requiredFix`；复审需给出逐条关闭证据。
5. 质量/可读性/注释/风格问题与功能缺陷同等对待；测试全绿不能替代 SE 质量评审；不达标即使测试通过也不得 `pass`（详见 `quality-gate.md` §2–§4）。
6. 评审过程只读被评代码与 `origin/`；评审记录写入本目录（不修改实现者代码；不改 `origin/`）。

## 记录模板

见 `quality-gate.md` §6.2（任务评审）与 §6.3（里程碑/最终验收）。最小结构：被评/评审任务与快照 → Owner 自检 → SE review（verdict + 通过项 + findings + 清单核对 + 命令证据）→ TSE 验证（结论 + 命令/证据）→ PM 最终签署 → Gate 结论（仅三签齐全且无阻断时为 PASSED）。

## 当前索引（详见 `review-log.md`）

| 评审 | 被评对象 | Owner 自检 | SE review | TSE 验证 | PM 最终签署 | 结论 |
|---|---|---|---|---|---|---|
| [t6 / M0 round 1](./t6-wp00-r1.md) | t4 WP-00 脚手架 | 待 t15 输出补齐 | **needs_revision**（F-01 high / F-02 medium / F-03 low） | 未启动（SE 未 pass） | 未签署 | **NOT PASSED**；待 t15 修复 → t16 复审 → TSE → PM |
| t7 round 1（FE-0） | t5 WP-FE-0 | 待 t5 输出 | 待评审（按 quality-gate 全量检查） | 待 SE pass 后 | 待 | 未通过 |
| M0 里程碑 | WP-00 脚手架 | 同上 | 待 t16 pass | 待 TSE 确认 | 待 PM 签署 | 未达成 |