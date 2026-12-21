# WP-11 最终 RC（R2，C1 修复后）与 TSE t147 最终验证 — SE 最终复核（签 1，t150）

> 三签门禁中的 **SE 最终复核/签 1（R2）**：对 C1 修复（t144/t145）后由 t146 重建、TSE t147 冻结并签 2 passed 的新最终 RC **R2** 做独立复核，确认其相对 t137 冻结树仅含 SE 已 pass 的 C1 修复（cli.rs / 新增 tests/cli_hyphen_token.rs / README）与 QA 校准 tests/e2e/auth/test_logs.py、无未评审产品变更、TSE 证据/门禁/真机 C1 与回归可信；供 PM 签署 R2 新最终 RC 与后续 QA 全量复测。

| 项目 | 内容 |
|---|---|
| 复核任务 | `t150`（SE 最终复核/签 1；attempt 1，评审人 `se2`） |
| 复核对象 | **R2 新最终 RC**：`target/release/httpx-server.exe` **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`**（10,036,736B，2026-12-22 01:05:31，未变）+ `target/release/httpx-client.exe` **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（5,807,104B，02:23:51，新；含 C1 修复，取代旧 `1dd2ce4a…`/5,802,496B）+ 803 文件源码/资源快照 aggregate **`92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`**；git HEAD `ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56`（branch `rust-rewrite-admin`）；origin `d64ae14ab4fcba4422797012d37c149a50881614` clean。**R2 取代 t137（01:52 PM 签 3）旧最终 RC**；旧记录/证据历史保留。 |
| 依据 | TSE t147 记录 `docs/reviews/wp11-server-final-rc-r2-tse-verification.md`（SE 通读的 TSE 验证版 39,540B / `2553f3cae30543b7f3ec9794932d48c20ef718478505652f3986e9da7a268e73`，206 行；评审末段 PM 在该文档追加 header 签署注记 + §10「PM 最终签署（签 3，R2）：approved 2026-12-22 02:50」→ 现 45,583B / `3BD08D589795753C53CA754E8BFBF57A7D929FDE21652370EA0ABBE813E57716` / 222 行，TSE §1–§9 内容未变）；TSE R2 证据 `docs/reviews/evidence/t147-final-rc-r2/**`（72 文件/17,883,435B；`evidence-sha256.txt` 7,107B/`2a658913…`，72/72 通过）；对照基线 t137 快照 `docs/reviews/evidence/t137-final-rc/**`（历史保留）；SE t145 评审 `docs/reviews/wp11-qa-auth-c1-cli-token-se-review.md`（30,861B/`415FD0F5…`，pass）；SE t140 复核 `wp11-server-final-rc-se-review.md`（旧 RC R1 签 1） |
| 复核日期 | 2026-12-22（02:44–03:00 +08:00）；**只读**核对（hash/git/日志解析/证据）；未运行 build --release/smoke/verify/test --workspace、未启动 httpx-server；仅写 `docs/reviews/**` |
| **结论** | **`pass`（SE 签 1 通过；无 blocker/high/medium findings；R-01 low 文书观察非阻断）**：**同意 PM 依据三签门禁签署 R2 新最终 RC**。R2 身份与 TSE t147 记录/证据一致（SE 独立实算）；803 文件快照与当前工作树逐文件一致（803/803）；相对 t137 冻结树**仅 added 1（`crates/httpx-client/tests/cli_hyphen_token.rs`）+ changed 3（`cli.rs`、`README.md`、QA `tests/e2e/auth/test_logs.py`）、removed 0、same 799**，C1 三文件与 SE t145 定稿逐字节一致；TSE t147 门禁（`test --workspace` **360 passed**、verify 363、smoke/release smoke、build no-op、doc）、**真实 release C1 真机 E2E（Run D 38/38：空格形式 `--token -Cfn9…` 连接成功 + HTTPS 代理 200、无泄漏）** 与回归 **343/343 PASS（总 381/381）** 均成立；**QA-AUTH-C1 closed**，D01–D05/F-120-01/02/F-122-01/QA-PROXY-01/02/F-129-01/F-133-01 等旧修复无回退。 |

---

## 1. 复核结论摘要

| 复核项 | 结论 | 依据 |
|---|---|---|
| R2 冻结身份：release server/client、web/out、803 快照 aggregate、origin clean 与 TSE 记录/证据一致且现盘未变 | **通过** | §2 |
| TSE t147 记录 TSE 验证部分（39,540B/`2553f3ca…`/206 行；评审末段 PM 追加 §10 签署后现 45,583B/`3BD08D58…`/222 行）与证据 manifest（7,107B/`2a658913…`，**72/72**）完整；SE 独立核验 | **通过** | §2 |
| 相对 t137 冻结树差异：仅 C1 三文件（=SE t145）+ QA `tests/e2e/auth/test_logs.py`；无其它生产/测试/脚本/配置/契约变化 | **通过**（SE 程序化 diff：added 1 / changed 3 / removed 0 / same 799） | §3 |
| C1 修复边界与 SE t145 审阅一致（哈希逐字节相同；预扫描仅接受合法 base64url 令牌、不吞未知选项、exit4/优先级/脱敏保持） | **通过** | §4 |
| TSE t147 门禁、C1 真机 E2E（Run D 38/38）、t137 全量回归（343/343）、总 381/381；无 findings | **通过（SE 复核证据/日志；未重复实测；只读）** | §5 |
| 缺陷关闭映射：QA-AUTH-C1 closed；D01–D05/F-120/F-122/QA-PROXY-01/02/F-129-01/F-133-01 保持 closed、无回退 | **通过** | §6 |
| 新 findings | **无 blocker/high/medium**；R-01（low 文书：TSE R2 记录 §3.1「参考（非冻结）」debug 行数值过时，非冻结对象、不影响结论）；R-02–R-05 info | §7 |

---

## 2. 材料哈希与独立核对（SE 只读实算）

### 2.1 R2 Release 二进制（当前盘上，SE 实算）

| 对象 | 大小（B） | mtime（+08:00） | SHA-256 | 状态 |
|---|---|---|---|---|
| `target/release/httpx-server.exe` | **10,036,736** | 2026-12-22 01:05:31 | **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`** | 与 t137 相同（server 源未变、未重编） |
| `target/release/httpx-client.exe` | **5,807,104** | 2026-12-22 02:23:51 | **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`** | **新**；取代 `1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed`（5,802,496B/01:05:19） |
| `evidence/t147-final-rc-r2/frozen-bin/httpx-server.exe` | 10,036,736 | — | `6578fa3a…` | = release；E2E 运行对象 |
| `evidence/t147-final-rc-r2/frozen-bin/httpx-client.exe` | 5,807,104 | — | `bfea9af0…` | = release；E2E 运行对象 |

- 与 TSE 记录 §3.1、`snapshot-initial/after-gates/after-e2e/after-docs` 的 release 对象及 `t147-e2e-results.json` 的 `frozen_bins`（source=frozen_copy=expected）一致。

### 2.2 TSE t147 记录与证据 manifest（SE 实算）

| 材料 | 实测 | TSE 记录 | 一致 |
|---|---|---|---|
| `docs/reviews/wp11-server-final-rc-r2-tse-verification.md` | **TSE 验证版（SE 通读）：39,540B / `2553f3cae30543b7f3ec9794932d48c20ef718478505652f3986e9da7a268e73` / 206 行**；评审末段 PM 追加 header 注记 + §10（PM 签 3）→ 现 45,583B / `3BD08D589795753C53CA754E8BFBF57A7D929FDE21652370EA0ABBE813E57716` / 222 行（§1–§9 未变） | §1/§9（TSE 签 2）+ §10（PM 签 3） | ✓ |
| `evidence/t147-final-rc-r2/evidence-sha256.txt` | 7,107B / `2a65891346fcb85a1c1743fab7c1af203a7700092309cb22fd7e0d73ceaca2c4` | 7,107B/`2a658913…` | ✓ |
| manifest 逐项校验（`hash  size  relpath`；SHA-256+size，SE 独立计算） | **72/72 通过、0 失败** | 72 文件/17,883,435B | ✓ |
| 证据目录 | 73 文件/17,890,542B = 72 清单文件 17,883,435B + manifest 7,107B（清单不含自身） | §7 同 | ✓ |
| `t147-e2e-results.json` | `total=381, passed=381, failed=0`；381 checks 全 `ok=true`（SE 解析） | §5：381/381 | ✓ |
| `logs/test-workspace.out.log`（SE 解析） | 39 条 `test result:` 行 → **360 passed / 0 failed / 0 ignored**；含 3 新单测（`leading_hyphen_tokens_…`、`hyphen_token_scan_…`、`missing_or_empty_token_…`）与 2 新集成（`binary_accepts_leading_hyphen_tokens_in_space_form_past_clap`、`binary_keeps_usage_errors_for_option_like_token_values_and_unknown_arguments`）均 ok；`test-workspace.err.log` 含 `Running tests\cli_hyphen_token.rs`（证实集成套件已执行）；err 中 `warning`/`^error` 行 0（仅 Compiling/Finished/Running 构建行） | §4：39 套件 360 passed | ✓ |
| `logs/verify-ps1.out.log`（SE 解析） | exit0 246.46s；**40** 条 `test result:` 行合计 **363 passed / 0 failed**（=360 + F-02 子进程 3 条 doc-test）；`[verify] OK` ×2；warning/error 行 0 | §4：40 行 363 | ✓ |
| `logs/smoke-ps1.out.log` / `logs/smoke-release.out.log` | 各 173B，含 `SMOKE OK`；smoke exit0 4.15s（debug 口径）/ release 副本 smoke exit0 3.07s | §4 | ✓ |
| `logs/build-release-locked.err.log` / `logs/doc-workspace.err.log` | 含 `Finished`；doc 警告 0 | exit0 2.06s / 20.23s | ✓ |
| `gates-results.txt` | 6 步全 exit0：test-workspace 206.09s、build-release-locked 2.06s、smoke-ps1 4.15s、smoke-release 3.07s、verify-ps1 246.46s、doc-workspace 20.23s | §4 | ✓ |
| 三重 `snapshot-compare-after-*.txt` | 每次 `files_compared=803 later=803`；`changed=[] missing=[] added=[] mtimeChanged=[]`；7 组+合计 aggregate 全等；release 哈希/mtime 不变；origin clean | §3.3 | ✓ |

### 2.3 803 文件快照（TSE 冻结值 + SE 独立比对）

- `snapshot-after-docs.txt`：`capturedAt=2026-12-22T02:41:04.668+08:00 gitHead=ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56 branch=rust-rewrite-admin originHead=d64ae14ab4fcba4422797012d37c149a50881614 originClean=True`；release server `6578fa3a…`/10,036,736B/01:05:31.305；client `bfea9af0…`/5,807,104B/02:23:51.343。
- 组 aggregate：crates **97** / 2,406,108B / `1b4b4eaabec2091baa0826b532e11def3887dadf8339b5d4ab42e336c0457fac`；root 6 / 107,574B / `f45402158bedf32fcb6bdba1e22e6b26607fd873a6cf40ab0095115ca95696b2`；scripts 3 / 20,881B / `b9a741c42f0a61631c5ebcf17751cc77cad37b1eaafe5da32679b80a7010232d`（不变）；web_src_config 59 / 706,609B / `9d9d37b083f37b5c8afe2665ddd272312a97d5b7f2e8fdb6dfd1619522ef7073`（不变）；tests_src 573 / 51,894,011B / `5fe4eb7110edc20b17e20a7ead8c211e7180567042fe3cf61ae8ba8e035d130f`；web_out 65 / 1,087,962B / **`d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`**（=pinned，不变）；**all 803 / 56,223,145B / `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`**。
- **SE 独立把当前工作树 803 文件逐文件 SHA-256+size 与 `snapshot-after-docs.json` 比较（02:45:43）：checked ok=803、changed=0、missing=0** → R2 冻结快照与当时工作树一致，未被 TSE 验证/写文档破坏。**（时点说明）** 此后 02:48:19 QA 修改了 `tests/e2e/ui/playwright/specs/logs.spec.ts`（R2 快照内 13,672B/`75b4b6ae…` mtime 12-21 18:02:08 → 现 18,377B/`6b6c2c1c…`），且 02:50:02 起出现 httpx-server 进程（QA 在 R2 上启动全量复测）——属 **R2 冻结（02:41:04）之后的 QA 测试活动**，不在 R2 冻结快照/t147 证据内，不改变 R2 冻结对象与 SE 结论；SE 未触碰该文件（详见 §7 R-06）。
- 快照 JSON：`snapshot-after-docs.json` 198,851B/`931de7cc…`；`snapshot-initial.json` 198,851B/`cfe0a2d3…`。

### 2.4 Git / origin / 历史保留

- `new/`：HEAD `ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56`；`git status --short`：`M README.md`、`M crates/httpx-client/src/cli.rs`、`M docs/reviews/review-log.md`、`M tests/e2e/auth/test_logs.py`、`?? crates/httpx-client/tests/`、`?? docs/reviews/evidence/t147-final-rc-r2/`、`?? docs/reviews/wp11-qa-auth-c1-cli-token-se-review.md`、`?? docs/reviews/wp11-server-final-rc-r2-tse-verification.md`——除 C1 三文件 + QA `test_logs.py` + 评审/证据文档外无其它未提交改动。**（02:49 复核末段补充）** QA 随后（02:48:19）又修改了 `tests/e2e/ui/playwright/specs/logs.spec.ts`（git status 新增 `M`；见 §2.3/§7 R-06）——为 R2 冻结后的 QA 测试脚本活动，非 t144/t147 冻结内容，不改变 R2 身份。
- `origin`：`git status --short` 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` clean（未改）。
- **t137 旧最终 RC 历史保留**：`docs/reviews/wp11-server-final-rc-tse-verification.md` 56,768B/`F1A0DFB2…`（01:51 勘误版）；`docs/reviews/evidence/t137-final-rc/**` 62 文件/17,801,150B（`evidence-sha256.txt` 6,018B/`ee81333c…` 未变）；旧记录/旧证据未被改写。
- 评审前 `review-log.md` 761,447B/`753c9051…`（209 行拆分 / 208 CRLF / anchor=1；含 SE t145 两行与 TSE t147 一行；SE t145 行仍完整）。

---

## 3. 相对 t137 冻结树的变更范围（SE 程序化 diff）

SE 直接比较 `evidence/t137-final-rc/snapshot-after-docs.json`（802 文件）与 `evidence/t147-final-rc-r2/snapshot-after-docs.json`（803 文件）的逐文件 `size|sha256|group`：

| 类别 | 路径 | t137 | R2 | 归属 |
|---|---|---|---|---|
| **added** | `crates/httpx-client/tests/cli_hyphen_token.rs` | — | 5,872B / `d6f9ab54c78f43af5e1514bb1ec2240caeca0afe610bda89824764f935ff6bb2` | **C1 新集成测试（t144）**，= SE t145 定稿 |
| **changed** | `crates/httpx-client/src/cli.rs` | 22,280B / `35693c38…` | **39,294B / `85bec280154961e038c9874e32329d1d45401a8fcda4b1ea39fc71bfd05f7394`** | **C1 修复（t144）**，= SE t145 定稿 |
| **changed** | `README.md` | 42,956B / `16b6ac66…` | **43,350B / `a29eb2ca34623e05157d33a10bb83ca09753689f21afc38477b9bf516bd568a0`** | **C1 文档 +1 行（t144）**，= SE t145 定稿 |
| **changed** | `tests/e2e/auth/test_logs.py` | 37,233B / `f68059ea…` | **40,584B / `7441a2ca03f72834ebf27ab1113831d71ee0cd725d205c9565a870c72419fc4c`** | **QA 校准**（QA-AUTH 测试脚本，非生产源码；不在 t144/t145 范围；SE 未评审其内容） |
| removed | — | — | **0** | — |
| same（size+sha 相同） | 799 文件 | | | 含 server 侧全部源码、其余 crates、scripts、web/src+配置、web/out、根 Cargo/lock/toolchain、其余 tests |

- **SE 结论**：内容变化仅上述 4 项；`crates/**` 由 96→97（仅新增测试文件）；`web/out` 65/1,087,962B/`d6ca7513…` 不变；`scripts/**` 3 文件 `b9a741c4…` 不变；`web/src`+配置 59/`9d9d37b0…` 不变；根 `Cargo.toml` 4,214B/`e9e5cf77…`、`Cargo.lock` 56,651B/`533503b7…`、`rust-toolchain.toml` 285B/`708f6f8b…` 不变（root 组仅 README +394B）；契约六件套哈希未改（requirements `71f94d6b…`、api-contract `4f575a2c…`、protocol `c8901646…`、architecture `1cc6d52f…`、config `7facb26c…`、test-plan `e4c7b1d7…`）；origin clean。
- **TSE 报告另列 mtime-only 463 项**（全部在 `tests/e2e/ui/playwright/node_modules/**`，SHA-256/size 与 t137 相同，来自 git checkout `ec28a24`）。SE 的 diff 仅按内容（size+sha）比较，未发现内容漂移；mtime-only 不影响冻结内容。
- **无其它未评审的产品/脚本/配置/契约变化**；server 侧源码零变化与 server 二进制哈希未变相符。

---

## 4. C1 修复边界复核（与 SE t145 一致）

- R2 中 C1 三文件哈希与 SE t145 评审终稿**逐字节相同**：`cli.rs` 39,294B/`85bec280…`（02:12:39）；`tests/cli_hyphen_token.rs` 5,872B/`d6f9ab54…`（02:11:28）；`README.md` 43,350B/`a29eb2ca…`（02:11:16）。t145 之后无再编辑。
- t145 已逐项审阅并独立验证（debug）：`space_form_token_value`（base64url 字符集；单 `-` 16..=128 与 `MIN/MAX_TOKEN_BYTES`/`token_format_valid` 一致；`--` 开头仅精确 43 字符服务端令牌形状；其它不改写）＋ `normalize_token_arguments`（选项位置精确 `--token` + 令牌形状下一参数 → `--token=<值>` 逐字节保真；`--` 之后/非 UTF-8/带值选项值槽/`--token=<值>` 不触碰；`VALUE_TAKING_OPTIONS` 与 `Cli` 5 个带值字段一致）；仅 `parse_cli` L245–247 一处生产改动（+429/−1）；`resolve_token`/`from_cli`/`Debug`（`***`）未改；不吞未知/已知选项、AC-52.4 保持 exit4、无 token 泄漏。SE t145 独立结果：`test -p httpx-client` **20 passed**（lib 18 含 3 新单测 + integration 2 新）、check/fmt/clippy/doc exit0 0 warning；21 项二进制探针 + 启动探针全符合预期。
- 本 R2 最终复核中，**TSE t147 以真实 R2 release 二进制**再次验证 C1 真机行为（§5 Run D）：空格形式 `--token -Cfn9…` 连接并代理 200、`--token=`/env 等效、`--` 开头 43 字符令牌空格形式亦可用、非法用法 exit4 不吞选项、无 token 泄漏——与 t145 解析级/探针结论一致。**C1 修复边界未超出 t145 审阅范围。**

---

## 5. TSE t147 验证内容复核（读记录 + 只读解析证据；SE 未重复实测）

SE 通读 TSE R2 记录（206 行）并独立解析关键证据日志：

- **§1 验收项**：5 项全 PASS；**0 findings**（blocker/high/medium/low 均 0）。
- **§4 门禁（TSE 串行独占）**：`test --workspace` exit0 **206.09s** → 39 条 `test result:` 行 **360 passed / 0 failed / 0 ignored**（t137 355 + t144 新 5；SE 独立解析一致；`test-workspace.err.log` 含 `Running tests\cli_hyphen_token.rs`，2 个二进制集成测试名均 ok；3 个新单测名均 ok；err warning/error 0）；`build --release --locked` exit0 2.06s（no-op，release 哈希/mtime 不变）；`smoke.ps1` exit0 4.15s（`SMOKE OK`；官方脚本仍 debug 口径）；**release 副本 smoke exit0 3.07s（`SMOKE OK`，真实 R2 release server/client 链路）**；`verify.ps1` exit0 246.46s（`[verify] OK`；40 条 result 行 363 passed = 360+3）；`doc --workspace --no-deps` exit0 20.23s（0 warning）；无残留进程。
- **§5 真实 release E2E**：`t147-e2e-results.json` `total=381 passed=381 failed=0`（SE 解析）；381 checks 全 `ok=true`（SE 复核 0 个失败）；**Run D（C1 真机）38 项**（checks 343–380 的 `D_C1 ...` 行）逐项 PASS：
  - 实例 `t147-d-c1` 签发/运行中 PATCH `tunnelToken=-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA` → 200 逐字节保真、running/since 不变；审计恰 2 条（update changedFields + rotate rotated:true），无明文 token。
  - **空格形式 `--token -Cfn9…` 新 release client：解析成功、进程存活、`connectedClients=1`、tunnel authenticated、经 HTTPS 代理 `/ok` 200 正确体**（`observations.C1.space_form`: connectedClients=1、proxy_status=200、proxy_body=`T137-TARGET-OK:GET:/ok`、proxy_elapsed_s=0.032、client_log_bytes=525）；access 日志 module=access/status=200/blocked=false/aborted=false；client 日志无 `unexpected argument`/`error:`/token 明文。
  - `--token=<连字符令牌>` 形式：`connectedClients=2`、认证/代理 200、日志无异常/无泄漏（`equals_form` connectedClients=2）；env `HTTPPROXY_TUNNEL_TOKEN` 形式：`connectedClients=3`、认证/代理 200（`env_form` connectedClients=3）；`--` 开头 43 字符令牌空格形式：第二实例连接成功、代理 200（`dd_leading_space_form` connectedClients=1、proxy_status=200）。
  - 非法用法：`--token --target`、`--target …`、`--schema …`、`--host …`、`--token --insecure` 全部 **exit 4**（`unexpected argument '--target'/'--schema'/'--host'` 或 `a value is required for '--token <TOKEN>'`；`observations.C1.invalid_usages` rc=4，token_leaked=false）；`--server-host "bad host!!"` + 连字符令牌空格形式 → exit 4 为 host 校验错误（证明已过 clap）；`--help` exit0 含 `--token`；`--version` exit0；Run D server 三通道 + audit + 4 个 client 日志均无 token 明文；真实 CTRL_C 优雅关闭 exit0。
- **§5.2 回归（A/B/C；t137 的 343 项检查）**：**343/343 PASS**；覆盖/关键值见记录 §5.2：D01（access 三通道 `/ok` 200、白名单 `/blocked` 403、auth 连续失败 429/IP_BANNED/第 6 次 blocked/429、logout、debug api=file=stdout=4）、F-120-01/02（stdout canonical；8 类实例失败安全 reason + 成功 instanceId）、F-122-01（startup/TLS/listener/ready/shutdown 字段；tunnel auth/EOF `read error`/rotate `closed by server`/rejected；bans reload record_count=1/非法/删除）、D02（PATCH token → 2 条审计 update+rotate；显式 rotate 仅 1 条；旧客户端 1.126s/1.101s 退出；无明文）、D03（409 PORT_IN_USE 审计 detail errorCode+field+static reason，API/JSONL 一致）、D04（logs/audit [ts,ts] 命中、±1ms 不误含、单边/limit/cursor/422）、D05（1↔3 报告 0.061/0.034/0.060s、tick 2.986s/0.950s、disable 0.010s/re-enable 0.009s、counters 4→4）、QA-PROXY-01（5 触发重连 1.092–1.154s ≤2.2s + 行为验证 + 5 负例+no-op 不断连 + 审计 10 update/0 rotate + close 日志 +5）、QA-PROXY-02（https→静默明文 502 BAD_GATEWAY 1.057s 目标 0 HTTP；TCP refused 502 2.115s；blackhole 504 0.553s；响应头超时 504 0.359s）、整机（静态 8 路由逐字节=web/out、安全头、无 CORS、RSC/JS、IPv4+IPv6 200、rotate 两旧客户端 1.094s 退出/旧 token 被拒/新 token 连接后 IPv4+IPv6 再 200、真实 CTRL_C_EVENT 退出 0 1.539s、在途 200、instances.json desired→stopped、audit 落盘、5 端口释放、shutdown 字段）。
- **§6 清理/边界**：无残留进程；临时 dir 自清；未改任何源码/脚本/配置/契约/release/origin；t141 Java / t143 Docker 仍按 HOLD；QA 全量在 PM 签署 R2 后启动；官方 smoke debug 口径透明说明。
- **§8/§9**：写文档后快照相等；TSE 签 2 **passed**，0 未解决 findings。

**TSE t147 验证复核结论：记录、冻结、门禁、C1 真机与回归证据相互一致，成立。**

---

## 6. 缺陷关闭映射（全部 closed，无回退）

| 缺陷/项 | 关闭历史 | R2 重新验证证据 | 状态 |
|---|---|---|---|
| **QA-AUTH-C1**（`--token <TOKEN>` 拒绝 `-` 开头合法令牌） | t144 修复（cli.rs 预扫描 + 2 集成 + 3 单测 + README）→ **SE t145 pass**（R-01 low 非阻断） | t146 重建 R2 release；**t147 Run D 38/38 真机**：空格形式连字符令牌连接 + 代理 200、equals/env 可用、`--` 开头 43 字符可用、非法用法 exit4、无泄漏；`test --workspace` 360 含 5 新测试 | **closed / fixed in R2** |
| D01 日志子系统 | t119/t121→t122 closed | t147 回归 D01 全 PASS（access 三通道、auth/429/blocked/logout、debug 4/4/4、无泄密） | closed，无回退 |
| D02 token 审计 | t119→t122 closed | t147 D02 PASS（update+rotate 审计、无明文、旧客户端退出） | closed，无回退 |
| D03 start 失败审计 reason | t128→t129 产品侧 closed | t147 D03 PASS（409 PORT_IN_USE detail 三要素+API/JSONL 一致） | closed，无回退 |
| D04 logs/audit 闭区间 | t128→t129 closed | t147 D04 PASS（[ts,ts] 命中、±1ms 不误含、单边/limit/cursor/422） | closed，无回退 |
| D05 metricsIntervalSeconds 热更新 | t128→t129 closed；测试确定性 t132/t134→t135 pass | t147 D05 PASS（1↔3 报告 ≤2s、tick 2.986/0.950s、计数保留）；`test --workspace` 含 metrics 52 | closed，无回退 |
| F-120-01 stdout canonical | t121→t122 closed | t147 回归 F-120-01 PASS（canonical module/格式） | closed，无回退 |
| F-120-02 实例失败日志安全字段 | t121→t122；t130 补成功 instanceId | t147 F-120-02 PASS（8 类失败安全 reason + 成功 instanceId） | closed，无回退 |
| F-122-01 非 access 日志字段/tunnel reason/bans | t130→t131 pass | t147 F-122-01 PASS（startup/shutdown 字段、tunnel reason、bans reload） | closed，无回退 |
| QA-PROXY-01 请求级热字段断连重连 | t124→t127 pass | t147 C_QA-PROXY-01 PASS（5 触发重连 1.092–1.154s、负例/no-op 不断连、审计 10/0） | closed，无回退 |
| QA-PROXY-02 TLS/TCP 错误分类 | t124→t127 pass | t147 C_QA-PROXY-02 PASS（502/504 分类与耗时） | closed，无回退 |
| F-129-01 / F-133-01 metrics 测试确定性 | t132/t134→t133/t135 pass | `test --workspace` 360 passed（含 metrics 52 与 service_contract 4）；本 R2 未改 metrics 测试 | closed，无回退 |
| t129 D03/D04/D05 产品修复 | t135 closed | t147 回归 D03/D04/D05 全 PASS | closed，无回退 |
| t125 文档 CR / t126 QA tests | t127 pass | 契约哈希未变；QA 测试脚本仅 `test_logs.py` 校准（非生产） | closed |
| 旧最终 RC（t137 签 3：server `6578fa3a…` + client `1dd2ce4a…`） | — | **被 R2 取代**（旧 client 含 C1 缺陷）；旧记录/证据保留；旧 QA/Java/Docker 结果作废并暂缓 | superseded |

- 360 passed 覆盖全部 Rust 套件（含 `qa_auth_d03_d04_d05`、`qa_f122_structured_fields`、`qa_f122_shutdown_fields`、`qa_proxy_hot_reconnect`、`wp11_e2e` 等）；t147 回归 E2E 343/343 与 t137 逐项一致（0 回归），C1 改动只影响 client 参数预扫描且已由 Run D 与回归双向验证。

---

## 7. 残余观察与新 findings

**新 findings：无 blocker / high / medium。**

- **R-01（low，文书观察，非阻断）**：TSE R2 记录 §3.1 第 62 行「参考（非冻结）」写 debug server `0b406705…`（16,806,400B，22:37:37.281）、debug client `dcc191f6…`（9,842,176B，02:24:54.987，t146 smoke 重建；本 TSE 门禁/smoke 后未变）。但快照显示：`snapshot-initial.json` 为 server `0b406705…`/16,806,400B/22:37:37 & client `dcc191f6…`/9,842,176B/02:24:54.987（与文字一致），而 `snapshot-after-gates/after-e2e/after-docs.json`（及现盘 `target/debug/httpx-server.exe`、`target/debug/httpx-client.exe`）为 debug server **`1c5e712e…`/16,801,792B/22:52:46.098**、debug client **`00fb3e55…`/9,846,784B/02:31:07.403**（TSE 门禁 `test --workspace`/smoke 过程重建 debug 二进制所致）。该行明确为「参考（非冻结）」，**不影响 R2 冻结对象（release server/client + 803 文件快照）、门禁结果、Run D 真机 E2E 381/381 或 TSE 结论**；建议 TSE 勘误该参考行，或 PM 在签署记录中注明以快照值为准（与 t140 对 t137 记录 R-01 同类，属文档性）。
- **R-02（info）**：`tests/e2e/auth/test_logs.py`（37,233→40,584B，`7441a2ca…`）为 QA-AUTH 测试脚本校准（+50/−4 行级，按 TSE 记录），非生产源码，不在 t144/t145 范围、SE 未评审其内容；它已纳入 R2 冻结快照，由 QA 在 R2 全量复测中验证自身脚本；不影响客户端/服务端产品行为。
- **R-03（info）**：TSE 报告 463 项 mtime-only 变化全在 `tests/e2e/ui/playwright/node_modules/**`（SHA-256/size 与 t137 相同，git checkout 造成）；SE 内容比对确认 same=799（含未变文件），不属内容漂移。
- **R-04（info，范围/流程）**：SE 本轮为只读复核（hash/git/日志解析），未重复运行 `test --workspace`/verify/smoke/E2E（遵循合同，避免干扰 QA/PM）；产品/测试语义由 TSE t147 独立实跑 + SE t145 对 C1 的独立 debug 验证（同哈希）支撑。QA-AUTH/QA-PROXY 在新 RC R2 上的全量 Python 复测、正式 Java 对比重跑（t141 仍 HOLD）、Docker 实跑（t143 仍 HOLD）与最终验收尚待 PM 安排/由相应角色完成；SE 不代签。
- **R-05（info，取代/历史）**：t137 签 3 的旧 RC（client `1dd2ce4a…`）已被 R2 取代；旧记录（t137 文档 56,768B/`F1A0DFB2…`）与旧证据（62 文件）历史保留未改写；旧 RC 上的 QA/Java/Docker 结果作废并暂缓。
- **R-06（info，R2 冻结后的 QA 活动，非 RC 内容）**：SE 02:45:43 完成 803/803 比对之后，QA 于 **02:48:19** 修改 `tests/e2e/ui/playwright/specs/logs.spec.ts`（R2 快照内 13,672B/`75b4b6ae…` → 现 18,377B/`6b6c2c1c…`），并于 **02:50:02** 起在 R2 上启动 httpx-server 进程（QA-AUTH/QA-PROXY 全量复测开始）。该修改**不在 R2 冻结快照（02:41:04）及 t147 evidence manifest 内**，不改变 R2 冻结身份与 SE 结论；属 QA 校准 UI 测试脚本（与 `test_logs.py` 同类，非生产源码）。SE 未触碰；PM 签署 R2 时以 t147 冻结对象（803 文件快照）为准；QA 复测结果按 QA 流程记录。

---

## 8. 复核方法摘要（可重复，只读）

1. 实算 `target/release` 两二进制与 `frozen-bin` 的 SHA-256/size/mtime → 与 TSE 记录 §3.1、四份快照 release 对象、`t147-e2e-results.json.observations.frozen_bins` 一致。
2. 核对 TSE R2 文档 TSE 验证版 39,540B/`2553f3ca…`/206 行（通读；评审末段 PM 在同一文档追加 header 注记 + §10 签署 → 现 45,583B/`3BD08D58…`/222 行，§1–§9 未改）；`evidence-sha256.txt` 7,107B/`2a658913…` 逐项 SHA-256+size → **72/72**；目录 73 文件 17,890,542B = 72 清单 17,883,435B + manifest 7,107B。
3. **程序化 diff** t137 `snapshot-after-docs.json`（802）vs R2 `snapshot-after-docs.json`（803），按 size|sha256 → added 1 / changed 3 / removed 0 / same 799（内容与 §3 一致）。
4. **SE 独立把当前工作树 803 文件逐个 SHA-256+size 与 R2 `snapshot-after-docs.json` 比较（02:45:43）→ 803/803 一致、0 changed、0 missing**（之后 02:48:19 QA 修改 `tests/e2e/ui/playwright/specs/logs.spec.ts` 属 R2 冻结后 QA 活动，见 R-06；冻结快照本身未变）。
5. 解析 R2 门禁日志：`test-workspace.out.log` 39 条 result 行合计 360 passed/0 failed/0 ignored（含 3 新单测 + 2 新集成测试行均 ok；err 日志含 `Running tests\cli_hyphen_token.rs`）；`verify-ps1.out.log` 40 条 363 passed、`[verify] OK`；`smoke-ps1.out.log`/`smoke-release.out.log` 含 `SMOKE OK`；build/doc 日志 Finished 且 doc 0 warning；`gates-results.txt` 6 步 exit0。
6. 解析 `t147-e2e-results.json`：total=381/passed=381/failed=0，381 checks 全 ok；Run D 行（`D_C1 ...`）逐项 PASS；`observations.C1`（space_form connectedClients=1/proxy_status=200/body 正确/0.032s/525B；equals=2；env=3；dd=1；invalid_usages rc=4/token_leaked=false）。
7. 读取三重 `snapshot-compare-after-*.txt`（changed/missing/added/mtimeChanged 空；组 aggregate 全等；release 不变；origin clean）；`snapshot-after-docs.txt` 头部（capturedAt/gitHead/originClean/release 身份）。
8. `git status`/HEAD、origin clean；核对契约/Cargo/lock/rust-toolchain/scripts/web/out 哈希未变；确认 t137 旧文档/旧证据与 SE t145 文档仍在、哈希未改；review-log 状态（761,447B/`753c9051…`，含 t145/t147 行）。
9. **未运行** build/release/smoke/verify/test --workspace 或 httpx-server；未改实现/测试/证据/release/origin；仅写 `docs/reviews/**`。

---

## 9. 最终 SE 复核结论（签 1，R2）

**SE 最终复核结论（t150）：`pass`（SE 签 1 通过）。同意 PM 依据三签门禁签署 R2 新最终 RC。**

- **R2 冻结对象**：release server `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`（10,036,736B/2026-12-22 01:05:31，未变）+ release client **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（5,807,104B/02:23:51，新；含 C1 修复）+ **803 文件快照 aggregate `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`**（56,223,145B；web/out 65/1,087,962B/`d6ca7513…`；HEAD `ec28a24…`；origin `d64ae14…` clean）。
- **范围**：相对 t137 冻结树仅 `cli.rs`（`85bec280…`）、新增 `tests/cli_hyphen_token.rs`（`d6f9ab54…`）、`README.md`（`a29eb2ca…`）——均与 SE t145 评审定稿逐字节一致——以及 QA 校准 `tests/e2e/auth/test_logs.py`（`7441a2ca…`，非生产）；removed 0、same 799；无其它生产/测试/脚本/配置/契约变化。
- **TSE t147 验证成立**：`test --workspace` 39 套件 **360 passed**、verify 363 passed、build no-op、官方 smoke 与 release 副本 smoke 均 `SMOKE OK`、doc exit0 0 警告；真实 release E2E **381/381 PASS**（**C1 真机 Run D 38/38**：空格形式 `--token -Cfn9…` 连接+代理 200、equals/env 可用、`--` 开头 43 字符可用、非法用法 exit4 不吞选项、无泄漏；**回归 343/343 PASS**）；0 findings。
- **缺陷状态**：**QA-AUTH-C1 closed（fixed in R2）**；D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02、F-129-01/F-133-01、t129 D03/D04/D05、t125/t126 等全部 closed、无回退；旧 RC（t137 签 3，client `1dd2ce4a…`）被 R2 取代且历史保留。
- **残余**：仅 R-01 low 文书（debug 参考行过时，非冻结对象）+ R-02～R-05 info，均不阻断。
- **后续**：PM 签署 R2 新最终 RC（SE 签 1 pass；TSE 签 2 passed 于 t147）后，QA-AUTH/QA-PROXY 在 R2 上全量复测（旧 RC 结果作废）、正式 Java 对比重跑与 Docker 实跑按 PM 安排恢复、最终三签终验；SE 不代签 PM/最终验收。本记录仅新增于 `docs/reviews/`，`review-log.md` 仅追加。

---

## 10. 复核后记（追加式，2026-12-22 02:51+08:00）

复核末段（SE 完成只读核对并写入本记录与 review-log 之后）发生以下与 R2 相关的流程性更新；SE 已再次只读核对并记录（不改变 §1–§9 结论）：

1. **PM 最终签署 R2（签 3）**：PM 在 `wp11-server-final-rc-r2-tse-verification.md` header 增加注记（现 L15）并在文末追加 **§10「PM 最终签署（签 3，R2）— C1 修复后新最终 RC」**：PM 独立只读复核（2026-12-22T02:49:25 +08:00）实算 release server `6578fa3a…`/10,036,736B/01:05:31、client `bfea9af0…`/5,807,104B/02:23:51；采信 TSE t147 §2/§8 与 SE t150 逐文件校验；三签汇总（SE t150 签 1 pass + TSE t147 签 2 passed + PM approved）；**PM 最终签署（签 3）：`approved`（2026-12-22 02:50 +08:00）**；R2 三签齐全并冻结；旧 t137 RC 被取代、旧记录/证据历史保留不改写；PM 未改实现/测试/证据/配置/release/origin。文档由 39,540B/`2553f3ca…`/206 行 → **45,583B / `3BD08D589795753C53CA754E8BFBF57A7D929FDE21652370EA0ABBE813E57716` / 222 行**（02:49:47；TSE §1–§9 验证内容未变、标题行号整体 +2；§10 为 PM 签署内容，不属 TSE 签 2）。`review-log.md` 由 PM 追加签署行（change log 02:50 行）→ 现 **777,885B / `ECED342E017C897A400B5C017D8B80FAC119134CD25379A5D82E3BB77423462F`**（02:50:00；SE 的 t145 两行与 t150 两行仍完整，anchor 唯一）。**SE 复核：PM §10 所引 R2 身份/范围/TSE 数据与 SE 独立核对一致；SE 签 1 pass 的意图为同意 PM 签署 R2，PM 签署已生效，R2 三签齐全并冻结。**
2. **R2 冻结后的 QA 活动**（§7 R-06）：02:48:19 QA 修改 `tests/e2e/ui/playwright/specs/logs.spec.ts`（R2 快照 13,672B/`75b4b6ae…` → 现 18,377B/`6b6c2c1c…`）；02:50:02 起出现 httpx-server 进程（QA 在 R2 上启动全量复测）。**不在 R2 冻结快照（02:41:04）/t147 证据内**，不改变已冻结 R2 身份与三签；QA 复测结果按 QA 流程记录。
3. **本记录文件哈希**：SE 原始版 29,736B/`06476123F156F27B9490AAC64940B284C9030BEBA57468A138F5F16C3E943C19`；本追加后（含 R-06、时点说明及本后记）的最终大小/SHA-256 见 review-log 的 t150 补充行所记。
4. 边界：SE 不代签 PM/最终验收；上述 PM 签署为 PM 自身权限/记录；R2 冻结之后任何源码/配置/冻结对象变化须重新受控记录，不属本次 SE 复核范围。