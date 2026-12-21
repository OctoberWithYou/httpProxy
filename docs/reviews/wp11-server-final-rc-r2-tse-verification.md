# WP-11 最终 RC（R2，C1 修复后）冻结与 TSE 独立最终验证（签 2）

| 项目 | 内容 |
|---|---|
| 验证任务 | `t147`（TSE 独立最终验证，签 2；R2；执行人 `tse2`，attempt 1） |
| 验证对象 | QA-AUTH-C1 修复（t144/t145 pass）后由 t146 用最终源码重建的**新最终 RC 候选（R2）**：`target/release/httpx-server.exe` `6578fa3a…`（未变）、`target/release/httpx-client.exe` **`bfea9af0…`（新）**；源码 HEAD `ec28a24…`（branch `rust-rewrite-admin`）+ 工作区 C1 修复/测试/README 与 QA 校准 |
| 依赖 | t144（修 C1：`crates/httpx-client/src/cli.rs` 预扫描 `normalize_token_arguments` + 新增 `tests/cli_hyphen_token.rs` + README +1 行）；t145（SE pass，无 blocker/high/medium）；t146（`build --release --locked` exit0 83.3s：server 未重编、client 新哈希；官方 smoke exit0 50.8s；release 副本 smoke exit0 2.3s） |
| 依据 | 任务 t147 合同；SE t145 评审 `docs/reviews/wp11-qa-auth-c1-cli-token-se-review.md`；t137 冻结的旧 RC 证据 `docs/reviews/evidence/t137-final-rc/**`（仅作差异基线，**不再用于运行**）；`docs/api-contract.md` §4.9/§4.10、`docs/config.md` §4 |
| 验证日期 | 2026-12-22 02:27–02:50 +08:00（gates 02:29–02:39；release E2E 02:39:14–02:40:11；快照 02:29:56 → 02:38:59 → 02:40:45 → 02:41:04） |
| **结论（TSE 签 2）** | **`passed`**：在 R2 冻结 release 二进制上独立完成全量门禁 + 真实 release 端到端验证（含 **C1 真机**：新 release `httpx-client.exe` 以空格形式 `--token -Cfn9…` 成功连 tunnel、经 HTTPS 代理 200；`--token=`/env 可用；未知选项仍 exit 4）；t137 全量 release 回归 343/343 重跑通过，0 回归；**无 blocker / high / medium findings（0 findings）**。**R2 新最终 RC 已冻结**（§3），供 PM/SE 签新最终 RC、QA-AUTH/QA-PROXY 在新 RC 全量复测与 Java/Docker 最终收尾。 |
| 取代关系 | 本记录冻结的 R2 **取代 t137（PM 2026-12-22 01:52 签 3）的旧最终 RC**（server `6578fa3a…` + client `1dd2ce4a…` 5,802,496B/01:05:19/`1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed`）。原因：QA-AUTH3 在该旧 RC 上发现真实产品缺陷 **QA-AUTH-C1**（`httpx-client.exe --token <TOKEN>` 空格形式对以 `-` 开头的合法签发令牌被 clap 拒收；R-52/AC-52.2；约 1/64 随机令牌）。旧 t137 记录/证据/旧 RC 哈希**历史保留不改**（`docs/reviews/wp11-server-final-rc-tse-verification.md`、`evidence/t137-final-rc/**`）；旧 RC 的 Java/Docker/QA 结果作废并暂缓（旧 t138/t139 QA 已作废）。 |
| 写入范围 | 仅 `docs/reviews/**`：新增本记录、`docs/reviews/evidence/t147-final-rc-r2/**`、`review-log.md` 仅追加 1 行。**未改**任何生产源码/测试/脚本/配置/契约/release 二进制/origin；未运行会改写 release 的命令（`build --release --locked` 为 no-op）。 |
| 不代签 | 仅为 WP-11 R2 新最终 RC 的 **TSE 签 2**；不代签 SE 评审、PM 最终签署、最终验收、QA 全量复测、正式 Java 对比重跑、Docker 实跑。 |

- **PM 最终签署（签 3，R2）：`approved`（2026-12-22 02:50 +08:00）** — C1 修复后新最终 RC（R2）已由 PM 签署并冻结，取代 t137（2026-12-22 01:52）签署的旧最终 RC（client `1dd2ce4a…`）；详见 §10。旧记录/证据历史保留不改写。

---

## 1. 结论摘要（验收项逐条）

| # | 验收项 | 结论 | 关键证据 |
|---|---|---|---|
| 1 | R2 新最终 RC（C1 修复后）冻结身份 + 相对 t137 源码树差异审计（仅允许 C1 三文件 + QA test_logs.py 校准） | **PASS** | §2/§3；`snapshot-initial/after-gates/after-e2e/after-docs(.json/.txt)`、`snapshot-compare-*.txt` |
| 2 | 全量门禁：`test --workspace` 39 套件 **360 passed / 0 failed / 0 ignored**（含 t144 新测试）；`build --release --locked` no-op 哈希不变；官方 `smoke.ps1` exit0；release 副本 smoke exit0；`verify.ps1` exit0；`doc` exit0；0 告警/0 残留 | **PASS** | §4；`gates-results.txt`、`logs/**` |
| 3 | 真实新 release **C1 真机 E2E**（空格形式 `--token <以-开头的43字符令牌>` 连接+HTTPS 代理 200；`--token=`/env 可用；非法用法 exit 4 不吞选项；无 token 泄露） | **PASS** | §5.1；`t147-e2e-results.json` Run D（38 checks）、`e2e-logs/D-*` |
| 4 | 回归：在新冻结副本上复跑 t137 全量 release E2E（343 检查）+ 关键整机（多客户端/令牌轮换/IPv4+IPv6/热字段重连/真实 CTRL_C 优雅关闭）0 回归 | **PASS** | §5.2–5.10；`t147-e2e-results.json`（**381/381 checks PASS**）、`e2e-logs/A|B|C-*` |
| 5 | 证据与结论（`evidence/t147-final-rc-r2/**` + manifest、新记录、review-log 仅追加、取代声明、范围合规、不代签） | **PASS** | §7/§8；`evidence-sha256.txt`（**72 文件 17,883,435B**；7,107B / SHA-256 `2a658913…`） |

**未解决 findings：无（blocker 0 / high 0 / medium 0 / low 0）。**

---

## 2. 相对 t137 冻结树的差异审计（程序化，802 → 803 文件）

基线：`docs/reviews/evidence/t137-final-rc/snapshot-initial.json`（t137 冻结：802 文件 / 56,196,514B / aggregate `b6e0ea93…`）。对比 `evidence/t147-final-rc-r2/snapshot-initial.json`（t147 冻结：**803 文件 / 56,223,145B / aggregate `92a9bf9d…`**）。逐文件（SHA-256, size）比较：**changed 3 / added 1 / missing 0 / 同 SHA 未变 799**。

| 类别 | 路径 | t137 大小 / SHA-256 | R2 大小 / SHA-256 | mtime（R2） | 归属/评审 |
|---|---|---|---|---|---|
| changed | `crates/httpx-client/src/cli.rs` | 22,280 / `35693c386d627a88460f52bb21f6176cd09796980d034873ee7aa7c466211e33` | **39,294 / `85bec280154961e038c9874e32329d1d45401a8fcda4b1ea39fc71bfd05f7394`** | 2026-12-22T02:12:39.878 | **C1 修复（t144）**；与 SE t145 记录一致（+429/−1；`parse_cli` 预扫描 + 3 单测） |
| added | `crates/httpx-client/tests/cli_hyphen_token.rs` | —（不存在） | **5,872 / `d6f9ab54c78f43af5e1514bb1ec2240caeca0afe610bda89824764f935ff6bb2`** | 2026-12-22T02:11:28.163 | **C1 新集成测试（t144）**；2 项解析级测试；与 SE t145 一致 |
| changed | `README.md` | 42,956 / `16b6ac66def87fcaaceeb3ee764190e1614b461127c3157480140fc9cf5327ea` | **43,350 / `a29eb2ca34623e05157d33a10bb83ca09753689f21afc38477b9bf516bd568a0`** | 2026-12-22T02:11:16.352 | **C1 文档 +1 行（t144）**（`--token <TOKEN>` 连字符/`--` 规则；与 SE t145 一致） |
| changed | `tests/e2e/auth/test_logs.py` | 37,233 / `f68059ea01131638cefdc1038a01e2a960cd15b502350c81ce1b15b8de711fa9` | **40,584 / `7441a2ca03f72834ebf27ab1113831d71ee0cd725d205c9565a870c72419fc4c`** | 2026-12-22T01:59:21.095 | **QA 校准（QA-AUTH 测试脚本，非生产源码）**；不在 t144/t145 范围（SE t145 已注明）；`git status` 显示 M；+50/−4 行级测试校准 |

- **其余全部一致**：`crates/**` 96 个旧文件 + 新增 1 个 = 97；`scripts/**` 3 文件 aggregate `b9a741c4…` 不变；`web/src/**`+配置/锁 59/706,609B `9d9d37b0…` 不变；`web/out` **65 文件 / 1,087,962B / aggregate `d6ca7513…`** 不变（=t110/t111/t137 pinned）；根 `Cargo.toml` `e9e5cf77…`、`Cargo.lock` `533503b7…`、`rust-toolchain.toml` `708f6f8b…` 不变（root 组仅 README 变：+394B）。
- **mtime-only 差异 463 项**：全部位于 `tests/e2e/ui/playwright/node_modules/**`，**SHA-256 与 size 与 t137 完全一致**（内容逐字节相同），仅 mtime 变（来自 01:53 的 git 提交/检出 `ec28a24`），不属内容漂移、非产品变更；其余 799 个同 SHA 文件 mtime 也一致。
- **不在快照集合的评审/证据文档**（不参与差异/冻结）：`docs/reviews/**`（t137 旧文档、旧证据、review-log、SE t145 评审、本记录与 t147 证据）。`docs/reviews/evidence/t137-final-rc` 已被 `ec28a24` 提交；t147 新证据目为新增未跟踪。
- **结论**：相对 t137 冻结树仅 **C1 修复三文件（`cli.rs`、`tests/cli_hyphen_token.rs`、`README.md`，均与 SE t145 定稿哈希逐字节一致）+ QA 校准 `tests/e2e/auth/test_logs.py`** 变化；**无其它未评审产品/脚本/配置/契约变化**。server 侧源码零变化（与 server 二进制哈希未变相符）。

**Git 状态**：`new/` HEAD **`ec28a2422bbefc38cf8d02f1d4209a4e4ea60f56`**（2026-12-22 01:53:00 +08:00，`fix: close QA defects, rebuild final RC and record final verification`；branch `rust-rewrite-admin`）。TSE 开始时工作区：`M README.md`、`M crates/httpx-client/src/cli.rs`、`M docs/reviews/review-log.md`（t145 已追加）、`M tests/e2e/auth/test_logs.py`、`?? crates/httpx-client/tests/`（新增测试）、`?? docs/reviews/wp11-qa-auth-c1-cli-token-se-review.md`（SE t145）。TSE 期间仅新增 `?? docs/reviews/evidence/t147-final-rc-r2/`、本记录与 review-log 追加 1 行。`origin` HEAD **`d64ae14ab4fcba4422797012d37c149a50881614`** clean（只读）。

---

## 3. R2 新最终 RC 身份冻结

### 3.1 Release 二进制（独立实算；初始/门禁后/E2E 后/写文档后一致，未被替换或改写）

| 二进制 | 大小（B） | mtime（+08:00） | SHA-256 | 相对 t137 RC |
|---|---|---|---|---|
| `target/release/httpx-server.exe` | **10,036,736** | **2026-12-22T01:05:31.305** | **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`** | **未变**（server 源未改、未重编；非旧 `c280bff6…`） |
| `target/release/httpx-client.exe` | **5,807,104** | **2026-12-22T02:23:51.343** | **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`** | **新哈希**（t137 旧 client `1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed` / 5,802,496B / 01:05:19.509 已被替换；+4,608B，含 C1 修复） |

- 版本标识：`httpx` **0.1.0**（`/api/health` → `{"status":"ok","version":"0.1.0"}`；`httpx-client --version` → `httpx-client 0.1.0`；日志 `version=0.1.0`）。
- **R2 冻结对象**：server `6578fa3a…` + client **`bfea9af0…`** + 下表 803 文件快照（aggregate `92a9bf9d…`）。E2E 以 `evidence/t147-final-rc-r2/frozen-bin/` 逐字节副本运行（复制哈希 = `target/release` = 初始快照身份；E2E 后复核仍一致）；`target/release` 未被改写（哈希+mtime 多次复核不变）。
- 参考（非冻结）：debug server `0b406705…`（16,806,400B，2026-12-21T22:37:37.281）；debug client `dcc191f6…`（9,842,176B，2026-12-22T02:24:54.987，t146 smoke 重建；本 TSE 门禁/smoke 后未变）。

### 3.2 全量快照（803 文件 / 56,223,145 B / aggregate `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`）

口径同 t137（`t147_snapshot.py`）：逐文件 SHA-256+size+mtime；组 aggregate = 相对路径（WindowsPath 排序）逐行 `sha256␠␠size␠␠relpath\n` 再 SHA-256；`web/out` 用生产 java-diff runner 原口径（相对 `web/out`）。

| 组 | 文件数 | 字节数 | aggregate SHA-256 | 与 t137 |
|---|---|---|---|---|
| `crates/**`（9 crate 全量，含各 crate tests；新增 client 集成测试） | **97** | **2,406,108** | `1b4b4eaabec2091baa0826b532e11def3887dadf8339b5d4ab42e336c0457fac` | 96→97；`d27d8eaa…`→ |
| 根 `Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`/`README.md`/`.gitignore`/`.dockerignore` | 6 | 107,574 | `f45402158bedf32fcb6bdba1e22e6b26607fd873a6cf40ab0095115ca95696b2` | README +394B（其余不变） |
| `scripts/**`（cargo.ps1/smoke.ps1/verify.ps1） | 3 | 20,881 | `b9a741c42f0a61631c5ebcf17751cc77cad37b1eaafe5da32679b80a7010232d` | 不变 |
| `web/src/**` + web 配置/锁（package.json、package-lock.json、next.config.ts、tsconfig.json、next-env.d.ts、eslint.config.mjs、web/README.md） | 59 | 706,609 | `9d9d37b083f37b5c8afe2665ddd272312a97d5b7f2e8fdb6dfd1619522ef7073` | 不变 |
| `tests/**` 源码（不含 `tests/artifacts/**`、`__pycache__`、`*.pyc`、`.pytest_cache`；含 QA 校准 `tests/e2e/auth/test_logs.py`） | 573 | 51,894,011 | `5fe4eb7110edc20b17e20a7ead8c211e7180567042fe3cf61ae8ba8e035d130f` | 仅 test_logs.py +3,351B |
| `web/out/**`（静态产物） | **65** | **1,087,962** | **`d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`** | 不变（pinned） |
| **全部** | **803** | **56,223,145** | **`92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`** | 802→803；`b6e0ea93…`→ |

> 未纳入快照：`target/**`、`tests/artifacts/**`、`web/node_modules`、`web/.next`、`docs/reviews/evidence/t147-final-rc-r2/**`（证据目录本身）。

### 3.3 四重快照对比（初始 → 门禁后 → E2E 后 → 写文档后）

| 对比 | 时间（+08:00） | 803 文件 changed/missing/added/mtimeChanged | 组 aggregate | release server/client | origin |
|---|---|---|---|---|---|
| initial → after-gates（test/build/smokes/verify/doc） | 02:29:56.205 → 02:38:59.898 | `[] / [] / [] / []` | 7 组+合计全等 | 未变（`6578fa3a…`/`bfea9af0…`；mtime 01:05:31.305 / 02:23:51.343） | `d64ae14…` clean |
| initial → after-e2e | 02:29:56.205 → 02:40:45.702 | `[] / [] / [] / []` | 全等 | 未变（含 frozen-bin 副本一致） | 同上 |
| initial → after-docs | 02:29:56.205 → 02:41:04.668 | `[] / [] / [] / []` | 全等 | 未变 | 同上 |

证据：`snapshot-initial|after-gates|after-e2e|after-docs(.json/.txt)`、`snapshot-compare-after-gates|after-e2e|after-docs.txt`。

---

## 4. 独立质量门禁（TSE 串行独占；精确命令/耗时/计数/日志）

执行方式：`powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\<step>`（`t147_run.ps1` 记录 exit code/耗时/原始 stdout+stderr 到 `logs/<step>.out.log|err.log`；汇总 `gates-results.txt`）。每步前后 `httpx-server/httpx-client/cargo/rustc` 进程均 NONE。

| 步骤 | 命令 | exit | 耗时 | 结果（日志） |
|---|---|---|---|---|
| 全量运行时 | `scripts\cargo.ps1 test --workspace` | **0** | **206.09s** | **39** 条 `test result:` 行（t137：38）全部 `ok` → **360 passed / 0 failed / 0 ignored**（t137：355；**+5 = t144 新增**：`cli::tests` 3 个单测 [lib 15→18 passed，含 `leading_hyphen_tokens_are_accepted_verbatim_in_space_equals_and_env_forms`/`hyphen_token_scan_never_swallows_option_like_values`/`missing_or_empty_token_stays_usage_error_after_scan`] + 新增集成套件 `tests/cli_hyphen_token.rs` 2 passed（1.09s，`Running tests\cli_hyphen_token.rs` 已确认执行））；stderr 无 warning/error（`logs/test-workspace.out.log/.err.log`） |
| release 复现 | `scripts\cargo.ps1 build --release --locked` | **0** | **2.06s** | `Finished release profile ... in 0.62s`（no-op）；两 release 哈希+mtime 与 3.1 一致（`logs/build-release-locked.err.log`） |
| 官方 smoke | `scripts\smoke.ps1` | **0** | **4.15s** | `HEALTH OK {"status":"ok","version":"0.1.0"}` / `SMOKE STAGE init OK id=05485b10-e7cf-4af8-927e-8952501698b3` / `SMOKE STAGE check OK connectedClients=1 proxyStatus=200` / `SMOKE OK`；debug 二进制未变（server `0b406705…`；client `dcc191f6…`）、临时目录已自清、无残留（`logs/smoke-ps1.out.log/.err.log`） |
| release 副本 smoke | `t147-smoke-release.ps1`（= t136/t146 同法脚本副本，9,134B / SHA-256 `9a804e7ee14b0888a6481b57cc3487ce20589013cb19f80a44946a4c7afd5d8c`：root 固定 `D:\proxy\new`、去 debug build、exe 指向 `target\release`；证据内副本，未改仓库脚本） | **0** | **3.07s** | **真实 R2 release server/client 链路**：`HEALTH OK {"status":"ok","version":"0.1.0"}` / `SMOKE STAGE init OK id=77d9aee1-b752-4867-9239-a304c411e861` / `SMOKE STAGE check OK connectedClients=1 proxyStatus=200` / `SMOKE OK`（`logs/smoke-release.out.log/.err.log`） |
| verify 全量 | `scripts\verify.ps1` | **0** | **246.46s** | `fmt --all -- --check` → `clippy --workspace --all-targets -- -D warnings` → `check --workspace` → `test --workspace` 全过；F-01（`cargo.ps1 --version` → `cargo 1.100.1 (3acc79c0c 2026-11-05)`；`cargo.ps1 check --workspace` exit0）、F-02（子 powershell 内 `& .\scripts\verify.ps1 2>&1 | Select-Object -Last 3` exit0 且 `[verify] OK`）通过；末行 `[verify] OK: all 4 baseline checks + 3 in-process merged-stderr regressions passed.`；全文 **40** 条 `test result:` 行、**363 passed / 0 failed / 0 ignored**（= step 4 全量 360 + F-02 子进程尾 3 条 doc-test）（`logs/verify-ps1.out.log/.err.log`） |
| 文档构建 | `scripts\cargo.ps1 doc --workspace --no-deps` | **0** | **20.23s** | 9 个 crate 文档生成；stderr 0 行 `warning`、无 error（`logs/doc-workspace.out.log/.err.log`） |

- **告警复核**：`test-workspace`、`verify-ps1`、`build-release-locked`、`smoke-ps1`、`smoke-release`、`doc-workspace` 的 out/err 日志检索 `warning`/`^error` 均 0 行。无未解释告警。
- 官方 smoke 为 debug 口径（脚本硬编码 debug 构建/`target\debug`，未改）；release 由独立 **release 副本 smoke**（上表）与 §5 真实 E2E 覆盖。
- 运行后残留：每步结束 `Get-Process` 匹配 `^(httpx-server|httpx-client|cargo|rustc)$` 为空；E2E 后亦为空；`%TEMP%\httpx-smoke-*` 仅剩 2 个 13:02 的既有目录（非本次创建，未动）。

---

## 5. 真实 release E2E（R2 冻结二进制；C1 真机 + 全量回归）

- Harness：`docs/reviews/evidence/t147-final-rc-r2/t147_e2e.py`（143,028B；由 t137 `t137_e2e.py` 复制适配：EV 路径/输出文件名/schema、`EXPECTED_CLIENT`→`bfea9af0…`；**A/B/C 断言逐字未改**；新增 Run D `run_c1()`（C1 真机，38 checks）并加入主循环）。
- 被测二进制：`evidence/t147-final-rc-r2/frozen-bin/httpx-server.exe`（10,036,736B / `6578fa3a…`）、`httpx-client.exe`（5,807,104B / `bfea9af0…`）——从 `target/release` 复制的逐字节副本，复制哈希=源=初始快照身份；E2E 后 `target/release` 与副本再核一致。
- 真实组件：真实 R2 release server 进程 ×4（A/B/C/D 各自全新 data-dir 与随机管理端口；`--data-dir <evidence>/tmp/<tag> --admin-bind 127.0.0.1 --admin-port <free> --static-dir D:\proxy\new\web\out`）；真实 R2 release client 进程（A/B/C：env token + `--tls-ca` 自签校验；D：见 §5.1 三种 token 来源 + 空格形式）；真实 HTTPS 管理面；Python targets（HTTP 回显/慢响应/挂头、自签 HTTPS、静默明文 TCP、拒连端口、192.0.2.1:81 黑洞）；真实 Windows `CTRL_C_EVENT`（`send_ctrl_c.py` helper）。
- 结果：**381 / 381 checks PASS，0 FAIL**，exit 0，墙钟 57.1s（`finishedAt=2026-12-22T02:40:11+08:00`）。分布：A 187、B 57、C 96（= t137 回归 343 含 3 项冻结身份核对）、**D 38**；4 个 server 就绪 1.628 / 1.614 / 1.632 / 1.636s。证据：`t147-e2e-results.json`（逐项 name/ok/detail + observations）、`t147-e2e-run.log`、`t147-e2e-summary.txt`、`t147-e2e-console.log`、`e2e-logs/` **36 文件**（A/B/C 28 + D 8：`D-server.out.log` 5,842B、`D-server.jsonl` 8,498B、`D-audit.jsonl` 1,991B、`D-server.err.log` 0B、`D-client-c1-{space,equals,env,dd}.log`）。

### 5.1 C1 真机 E2E（Run D，核心；新 release server + 新 release client）

| 子项 | 实测（2026-12-22 02:40 左右） | 判定 |
|---|---|---|
| 实例 + 以 `-` 开头的 43 字符合法令牌 | 新建实例 `t147-d-c1`（201，默认签发 token）→ start 200 running；运行中 `PATCH /api/instances/{id}` `{"tunnelToken": "-Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA"}`（QA-AUTH-C1 真实复现令牌：43 字符、base64url `[A-Za-z0-9_-]`、首字符 `-`）→ **200**，响应 `tunnelToken` 逐字节等于该值，`status.state=running`、`since` 不变 | **PASS** |
| PATCH 该令牌的审计 | 恰 2 条新审计且有序：`instance.update` detail `{"changedFields":["tunnelToken"],"tunnelToken":"changed"}` → `instance.token.rotate` detail `{"rotated":true}`；事件 JSON 无明文 token（`D-audit.jsonl` 共 9 条：auth.login.success；instance.create×2 [detail 仅 name/proxyPort/tunnelPort]、instance.start×2、instance.update、instance.token.rotate、instance.stop×2；**均无 token 值**） | **PASS** |
| **空格形式 `--token <令牌>`**（验收核心） | 新 release client 实参：`--server-host 127.0.0.1 --server-port <tunnelPort> --token -Cfn9ummEK9Rv355en8Y2HSZYHpjKBFtNuVuvCbq4LA --insecure --client-id c1-space` → **解析成功、进程存活、`connectedClients=1`**；服务端 `tunnel client authenticated`：`clientId=c1-space, instanceId=<t147-d-c1>, remote_ip=::ffff:127.0.0.1, connected_clients=1`；经该客户端 HTTPS 代理 `GET /ok?c1=space` → **200** 体 `T137-TARGET-OK:GET:/ok`（0.032s）；access 日志 `module=access, method=GET, path=/ok, status=200, blocked=false, aborted=false, client_ip=127.0.0.1`；**客户端日志 525B**：`WARN 已跳过服务端证书校验（不安全，仅用于测试）`(—insecure 预期警告) / `INFO httpx-client 启动 version="0.1.0" server_host=127.0.0.1 server_port=… client_id=c1-space log_level=info insecure=true` / `INFO 连接中` / `INFO TLS 握手完成` / `INFO 认证成功 conn_id=1 target_scheme=Http target_host=127.0.0.1 target_port=… heartbeat_seconds=30 compression_level=12`；**无 `unexpected argument`、无 `error:` 行、无 token 明文** | **PASS** |
| `--token=<令牌>` 形式 | 新 release client `--token=-Cfn9… --insecure --client-id c1-equals` → `connectedClients=2`；`tunnel client authenticated`(c1-equals, connected_clients=2)；客户端日志 527B 含启动+`认证成功 conn_id=2`，无 `unexpected argument`/`error:`/token；随后代理请求 200 | **PASS** |
| env `HTTPPROXY_TUNNEL_TOKEN` 形式 | 新 release client（env 设该连字符令牌、命令行无 `--token`，`--tls-ca <server self-signed cert>` + `--client-id c1-env`）→ `connectedClients=3`；`tunnel client authenticated`(c1-env, connected_clients=3)；日志 469B 含 `认证成功 conn_id=3`，无异常/无 token；三客户端同时在线的代理请求 **200** 正确体 | **PASS** |
| 以 `--` 开头的 43 字符令牌（空格形式，附加） | 第二实例 `t147-d-c1-dd` 显式 `tunnelToken="--Ab0_-0123456789abcdefghijklmnopqrstuvwxyz"`（43 字符、base64url、`--` 开头、服务端令牌形状）create 201 → start 200；空格形式 `--token --Ab0_-… --insecure --client-id c1-dd` → `connectedClients=1`、进程存活、代理 `/ok?c1=dd` **200** 正确体；日志 519B 无 `unexpected argument`/`error:`/token | **PASS** |
| 非法用法 / 不吞选项（AC-52.4）——全部 **exit 4**，无 token 明文 | ① `… --token --target 127.0.0.1:1 --insecure` → **4**，`error: unexpected argument '--target' found`（0.031s）② `… --target 127.0.0.1:1 --token -Cfn9… --insecure` → **4**，`error: unexpected argument '--target' found` ③ `… --schema foo --token -Cfn9… --insecure` → **4**，`error: unexpected argument '--schema' found` ④ `… --host x --token -Cfn9… --insecure` → **4**，`error: unexpected argument '--host' found` ⑤ `… --token --insecure --client-id …` → **4**，`error: a value is required for '--token <TOKEN>' but none was supplied`（`--insecure` 标志未被吞成 token 值） | **PASS** |
| 连字符令牌空格形式确已过 clap 进入 host 校验 | `--server-host "bad host!!" --server-port <tp> --token -Cfn9… --insecure --client-id c1-badhost` → **exit 4**，stderr 为 `参数错误：非法 --server-host: 主机名 "bad host!!" 不能用作 TLS 服务器名（既不是合法 DNS 名也不是 IP 地址）: invalid dns name`（**非** `unexpected argument`，即 token 已被正确识别为值、进入 host 校验）；输出**无 token 明文** | **PASS** |
| `--help` / `--version` 保持 | `--help` exit 0 且输出含 `--token`；`--version` exit 0 → `httpx-client 0.1.0` | **PASS** |
| 无 token 明文泄漏 | 扫描 Run D 的 server **stdout（5,842B）/ `server.log`（8,498B）/ API logs / `audit.jsonl` / API audit**：QA 复现令牌、`--` 令牌、默认 token、口令、会话/CSRF 等全部 **0 命中**；4 个 client 日志（space/equals/env/dd）均无任一令牌明文 | **PASS** |
| Run D 收尾 | 真实 CTRL_C_EVENT（`GENERATE_CTRL_C ok=True err=0 target_pid=21732`）→ **exit 0，0.599s**；进程无残留 | **PASS** |

> C1 修复后的新 client 也在 §5.2 回归中作为真实客户端使用（A/B/C Runs 的 `--tls-ca`+env 路径；确认 C1 预扫描改动未影响既有 token 来源/连接/代理/热重连/轮换行为，0 回归）。

### 5.2 回归（A/B/C；t137 的 343 项检查逐字未改，在新冻结副本上重跑 **343/343 PASS**）

与 t137 相同覆盖，全部通过；R2 实测关键值（`t147-e2e-results.json`）：

| 域 | R2 实测（PASS） |
|---|---|
| **D01** access 三通道 | `/ok` 200：`module=access, level=info, method=GET, path=/ok（无 query）, status=200, duration_ms=16, bytes=22, client_ip=127.0.0.1, blocked=false, aborted=false`；白名单 `/blocked` 403：`status=403, duration_ms=0, bytes=25, blocked=true, aborted=false`；stdout 规范行（access 无后缀）+ server.log 投影=API；query/Authorization/Cookie 标记三通道 0 命中 |
| **D01** auth/debug | 登录成功 info；`127.0.0.2` 连错 5 次 `[401×4, 429 IP_BANNED]`，failed 日志 `failed_count=5 remaining=5 triggered=true permanent=false`，第 6 次正确口令 `429 blocked failed_count=5 retry_after=60`；logout 204+info；debug `api=file=stdout=4` |
| **F-120-01/02** | stdout canonical；8 类实例失败日志含安全 errorCode/field/static reason+instanceId（如 `instance event action=instance.start result=failure errorCode=PORT_IN_USE field=tunnelPort name=t147-a-portfail reason=port_in_use (listener bind failed or port occupied)`；create NAME_CONFLICT/BAD_REQUEST、update VALIDATION_FAILED、delete INSTANCE_RUNNING、stop/update/delete NOT_FOUND）；成功 create/start/update/stop/delete 带 instanceId 三通道 |
| **F-122-01** | startup/TLS/listener/ready 三通道字段（version=0.1.0、实际 data_dir/static_dir、admin_bind=127.0.0.1、admin_port=9209、local_addr=127.0.0.1:9209）；shutdown stdout+JSONL 同字段（data_dir=…\tmp\A、static_dir=D:\proxy\new\web\out）；tunnel listener(port)/authenticated/added-to-pool；EOF `reason=read error`；token 轮换 `reason=closed by server`；rejected `reason=tunnel authentication failed`（warn，无 clientId/connected_clients）；bans reload `record_count=1` / 非法 warn reason / 删除 `record_count=0` + `bans.reload` 审计（system/bans/recordCount、failure reason、deleted） |
| **D02** | PATCH tunnelToken：新增恰 2 审计 `instance.update id9 {changedFields:["tunnelToken"],tunnelToken:"changed"}` → `instance.token.rotate id10 {rotated:true}`；显式 rotate 仅新增 `rotate id11 {rotated:true}`；旧客户端 1.126s（PATCH）/ 1.101s（显式 rotate）退出；audit API/JSONL/logs/stdout 无明文 token |
| **D03** | 409 PORT_IN_USE 审计 `id3` detail `{errorCode:"PORT_IN_USE", field:"tunnelPort", name:"qa-d03-fail-start", reason:"port_in_use (listener bind failed or port occupied)"}`，API 与 audit.jsonl 一致；成功 start/stop detail `{name}` |
| **D04** | logs：`ts=2026-12-21T18:39:34.438Z` → `[ts,ts]` 命中（返回 2 条同 ts）；audit：`id=11, ts=2026-12-21T18:39:33.277Z` → `[ts,ts]` 命中；±1ms 不误含（单毫秒窗 0 条）、双边/单边/宽窗/limit/cursor/倒序/非法 422 保持 |
| **D05** | interval 1↔3 报告 **0.061 / 0.034 / 0.060s**（≤2s）；tick **2.986s / 0.950s**；disable 0.010s（精简 `{enabled:false,ts}`）/ re-enable 0.009s（完整、intervalSeconds=1）；`totals.http.requests` **4→4** 保留 |
| **QA-PROXY-01** | 5 触发（targetTlsInsecure、targetResponseHeaderTimeoutMs、maxRequestBodyBytes 上/下、targetConnectTimeoutMs+compressionLevel）→ immediate connected=0 → 双既有客户端重连 **1.138 / 1.092 / 1.154 / 1.105 / 1.143s**（≤2.2s）；同客户端：`/ok`→200 SELF-SIGNED-OK、`/hang-headers`→**504 0.359s**、POST 3000B→**200 len=3000**、POST 1025B→**413 PAYLOAD_TOO_LARGE**、`/ok`→200；5 负例（compressionLevel/heartbeatIntervalSeconds/ipWhitelist/maxConcurrentRequests/name）+no-op 不断连（5 次采样 connected=2）、无 close 日志、no-op 无审计；审计 10 update / 0 rotate、close 日志 base 3→8；state/since/token 不变 |
| **QA-PROXY-02** | https→静默明文：**502 BAD_GATEWAY 1.057s**、目标 `accepts=1, bytes=298(ClientHello), http_requests=0`；TCP refused：**502 2.115s**；blackhole 192.0.2.1:81（500ms）：**504 GATEWAY_TIMEOUT 0.553s**（真实超时，非 OS 条件项）；响应头超时 300ms：**504 0.359s** |
| **整机** | 静态 8 页逐字节=web/out + 安全头 nosniff/DENY/no-referrer + 无 CORS；RSC 3 项 + 首个 JS（javascript MIME/immutable cache）+ HEAD 200 空体；登录/CSRF/401/403/404/405 抽检；**IPv4 127.0.0.1→200（0.050s）与 IPv6 ::1→200（0.023s）**（IPv6 access `client_ip=::1`）；**POST rotate：两旧客户端 1.094s 内退出（exit 2）、connectedClients→0、实例仍 running/since 不变、旧 token 新客户端 exit=2（0.04s 被拒）、新 token 连接后 IPv4+IPv6 再均 200、`reason="closed by server"`** |
| **真实 OS 信号优雅关闭**（Run A） | 2 实例（`t147-a-main`、`t147-a-two`）desired running 各 1 客户端；在途 `/slow?ms=1500` 到目标后发真实 **CTRL_C_EVENT**（`GENERATE_CTRL_C ok=True err=0 target_pid=39508`）→ **exit 0，总耗时 1.539s**；在途响应 **200 体 `T137-TARGET-OK:GET:/slow`**（1.510s 完成）；`instances.json` 两实例 `desiredState=stopped`；`audit.jsonl` 新增两条 `instance.stop success`（`instance:2ea668ef-…`、`instance:8fed3d9c-…`）；5 端口（admin/main proxy/main tunnel/two proxy/two tunnel）全部可再 bind；进程退出无残留；stdout+server.log `startup: httpx-server 已关闭` 字段齐全（`version=0.1.0, data_dir=…\tmp\A, static_dir=D:\proxy\new\web\out, admin_bind=127.0.0.1, admin_port=9209, local_addr=127.0.0.1:9209`）、`收到退出信号，开始优雅关闭`、`实例并行关闭阶段完成`；Run C 收尾 CTRL_C exit0（0.652s 级） |

**与 t137 行为对照**：所有 343 项回归断言结论一致（全部 PASS）；关键时延同量级（QA-PROXY-01 重连 1.07–1.28s vs t137 1.12–1.28s；QA-PROXY-02 502 ~1.04–1.06s；优雅关闭 1.5–1.6s；黑豹 504 ~0.55–0.56s）。客户端 C1 预扫描改动未引入任何回归。判据/阈值未放宽（A/B/C 断言逐字未改；仅 EV 路径、输出文件名、`EXPECTED_CLIENT` 身份常量与测试实例名前缀 `t137-`→`t147-` 变化）。

---

## 6. 清理、残留与边界说明

- **进程**：门禁（test/build/smokes/verify/doc）与 E2E（A/B/C/D）后 `Get-Process` 查 `httpx-server|httpx-client|cargo|rustc` 均为空（无残留）；E2E 每 run 结束 kill 本 run 客户端、关闭 target/静默/拒连/黑洞监听并停止 server；Run A/B/C/D 收尾均真实 CTRL_C_EVENT exit 0。
- **临时目录**：E2E `tmp/`（A/B/C/D data-dir、bans、audit、logs）在全部检查通过后由 harness 删除（`tmp exists: False`）；`frozen-bin/`、`e2e-logs/`、`logs/` 保留为证据；`__pycache__` 已删；官方 smoke 与 release 副本 smoke 的 `%TEMP%\httpx-smoke-*` 本次自动清理（`%TEMP%` 仅剩 2 个 13:02 的旧目录，非本次创建未动）；验证用一次性探针均即时删除。
- **未改对象**：`crates/**`、`tests/**`、`web/**`、`scripts/**`、根 `Cargo.toml`/`Cargo.lock`/`README.md`/`rust-toolchain.toml`、`docs/requirements.md`、`api-contract.md`、`protocol.md`、`architecture.md`、`config.md`、`test-plan.md`、`target/**`（release 两二进制哈希/mtime 未变；debug 未变）、`origin/**`（只读，HEAD `d64ae14…` clean）。TSE 仅写 `docs/reviews/**`。
- **Git 工作区**：TSE 开始前既有未提交（C1 修复/测试/README、QA 校准 test_logs.py、review-log 的 t145 追加、SE t145 评审）保持原样；TSE 新增 `docs/reviews/evidence/t147-final-rc-r2/` 与本记录、`review-log.md` 仅追加 1 行（195→196 行）。
- **范围边界（未重跑项，有依据）**：
  - **t141 正式 Java 对比重跑、t143 Docker 实跑仍按 captain HOLD 暂缓**（等待 R2 新最终 RC + QA 复测后另派）；**QA-AUTH/QA-PROXY 的 Python 全量真机复测**由 PM 在本 R2 冻结后启动（旧 t138/t139 已作废）；这些不属 t147 范围。Rust `test --workspace` 已覆盖全部 360 项（含 QA 回归 Rust 侧与 t144 新测试）。
  - 官方 `smoke.ps1` 是 debug 口径（脚本未改）；release 由 release 副本 smoke（§4）与 §5 真实 E2E 双重覆盖。
  - 未做故障注入（如强制磁盘写失败触发 persist 失败日志）；API 可达的 create/update/delete/start/stop 失败路径（含 stop NOT_FOUND、start PORT_IN_USE）均已实测三通道核对。
  - 未复跑 SE 的稳定性循环（F-129/F-133 属已关闭项）；本轮单次全量 `test --workspace` 39 套件 360/0/0 通过。
  - 未改动/未覆盖 t137 旧记录与旧证据（历史保留）；旧 RC 二进制与旧证据未被 t147 运行使用（仅作差异基线读取快照 JSON）。
- **透明说明**：无产品失败/无瞬时失败。E2E harness 为 t137 harness 的适配副本（仅身份/路径/Run D 追加，未弱化断言）；Run D 中 `--insecure` 的 `WARN 已跳过服务端证书校验` 为预期警告（验收要求的空格形式带 `--insecure`）；Run D 客户端日志在 server 优雅关闭后出现的退避重试 WARN 属正常断连行为（检查在关闭前执行）。

---

## 7. 证据索引

证据根：`docs/reviews/evidence/t147-final-rc-r2/`（**72 文件，17,883,435 B**；逐文件 SHA-256+size 清单 `evidence-sha256.txt` **7,107 B / SHA-256 `2a65891346fcb85a1c1743fab7c1af203a7700092309cb22fd7e0d73ceaca2c4`**；清单不含自身；`__pycache__` 已删；含 §8 写文档后快照 3 文件）。本记录与 review-log 追加行不在证据目录/manifest 内。

| 类别 | 文件 | 说明 |
|---|---|---|
| 结果/日志 | `t147-e2e-results.json`（90,208B）、`t147-e2e-summary.txt`、`t147-e2e-run.log`（60,733B）、`t147-e2e-console.log` | 381 checks（name/ok/detail）+ `observations`（frozen_bins、runs A/B/C/D、debug_counts、eof/rotate reason、D02/D03/D04/D05、QA-PROXY-01/02、whole_*、shutdown、**C1**） |
| Harness | `t147_e2e.py`（143,028B；t137 适配 + Run D）、`send_ctrl_c.py`（985B，t111 同源）、`t147_snapshot.py`、`t147_snapshot_compare.py`、`t147_run.ps1`、`t147-smoke-release.ps1`（9,134B，`9a804e7e…`，t146 同法 release smoke 脚本副本） | 仅证据目录内脚本；不属产品代码/测试 |
| 快照 | `snapshot-initial.json`（198,851B）/.txt（137,796B）、`snapshot-after-gates.*`、`snapshot-after-e2e.*`、`snapshot-after-docs.*`、`snapshot-compare-after-gates.txt`、`snapshot-compare-after-e2e.txt`、`snapshot-compare-after-docs.txt` | 803 文件全量 SHA-256/size/mtime + 组 aggregate + release/debug 身份 + git/origin |
| 门禁 | `gates-results.txt`（6 步 exit0 记录）、`logs/test-workspace.out.log/.err.log`、`logs/build-release-locked.*`、`logs/smoke-ps1.*`、`logs/smoke-release.*`、`logs/verify-ps1.*`、`logs/doc-workspace.*`（12 文件） | 原始 stdout/stderr、exit code、耗时 |
| E2E 原始日志 | `e2e-logs/`（36 文件）：A（9）、B（8）、C（11）、**D（8）**：`D-server.out.log` 5,842B / `D-server.jsonl` 8,498B / `D-audit.jsonl` 1,991B / `D-server.err.log` 0B / `D-client-c1-space.log` 873B、`D-client-c1-equals.log` 875B、`D-client-c1-env.log` 775B、`D-client-c1-dd.log` 867B | A/B/C 同 t137 结构；D 为 C1 真机原始 server/client 日志与审计 |
| 冻结二进制副本 | `frozen-bin/httpx-server.exe`（10,036,736B）、`frozen-bin/httpx-client.exe`（5,807,104B） | 哈希=3.1 身份；E2E 实际运行对象 |
| Manifest | `evidence-sha256.txt`（7,107B） | 72 文件逐项 SHA-256 + size + relpath（`2a658913…`） |

---

## 8. 写文档后复核（追加式）

- 写本记录前已生成 `snapshot-after-docs` 并对比 `snapshot-initial.json`：`initial_captured=2026-12-22T02:29:56.205+08:00` → `later_captured=2026-12-22T02:41:04.668+08:00`；`files_compared=803 later=803`；**changed=[]、missing=[]、added=[]、mtimeChanged=[]**；7 分组+合计 aggregate 全等（crates `1b4b4eaa…`、root `f4540215…`、scripts `b9a741c4…`、web_src_config `9d9d37b0…`、tests_src `5fe4eb71…`、web_out `d6ca7513…`、all `92a9bf9d…`）；release server/client 哈希、size、mtime 与 3.1 一致；git HEAD `ec28a24…` 不变；origin `d64ae14…` clean=True。证据：`snapshot-after-docs.json/.txt`、`snapshot-compare-after-docs.txt`。
- 本记录与 `review-log.md`（仅追加 1 行）不在 803 文件冻结集合、也不在 `evidence-sha256.txt`（只覆盖 evidence 目录 72 文件）；写文档不改变冻结对象与证据 manifest。证据目录在 manifest 生成后未再修改（复核：72 文件/17,883,435B 与 manifest 7,107B/`2a658913…` 一致）。

## 9. TSE 签 2 结论

**TSE 签 2：`passed`**（C1 修复后 R2 新最终 RC；无未关闭 blocker/high/medium findings，0 findings）。

- **R2 冻结对象**：release server `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`（10,036,736B，2026-12-22T01:05:31.305+08:00，未变）+ release client **`bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（5,807,104B，2026-12-22T02:23:51.343+08:00，新）+ 803 文件快照 aggregate `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`；`web/out` 65 文件/1,087,962B/`d6ca7513…`；git HEAD `ec28a24…`；origin `d64ae14…` clean。
- **取代**：本 R2 冻结取代 t137 于 2026-12-22 01:52 签署（PM 签 3）的旧最终 RC（client `1dd2ce4a…`）；旧记录/证据历史保留。
- **差异**：相对 t137 冻结树仅 `crates/httpx-client/src/cli.rs`（`85bec280…`）、新增 `crates/httpx-client/tests/cli_hyphen_token.rs`（`d6f9ab54…`）、`README.md`（`a29eb2ca…`）——均与 SE t145 定稿一致——+ QA 校准 `tests/e2e/auth/test_logs.py`（`7441a2ca…`）；无其它源码变化。
- **门禁**：`test --workspace` **39 套件 360 passed / 0 failed / 0 ignored**（206.09s；t137 355 + t144 新 5）；`build --release --locked` no-op（2.06s，哈希不变）；`smoke.ps1` exit0（4.15s）；**release 副本 smoke exit0（3.07s，SMOKE OK）**；`verify.ps1` exit0（246.46s）；`doc --workspace --no-deps` exit0（20.23s）；0 告警/0 残留。
- **真实 release E2E**：**381/381 PASS**（57.1s；A/B/C/D 四个全新 data-dir 的真实 R2 server/HTTPS/client）；**C1 真机**：空格形式 `--token -Cfn9…`（43 字符、以 `-` 开头）连接 `connectedClients=1`、HTTPS 代理 200 正确体；`--token=`/env 均可用；`--` 开头的 43 字符令牌空格形式亦可用；`--token --target`/`--target`/`--schema`/`--host`/`--token --insecure` 全部 exit 4、不吞选项、无 token 泄露；连字符令牌空格形式确已过 clap 进入 host 校验；help/version 正常；三通道+client 日志无 token；**t137 全量回归 343/343 PASS**（D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02、多客户端、令牌轮换、IPv4+IPv6、热字段重连、真实 CTRL_C 优雅关闭 1.539s/在途 200/端口释放/审计落盘）0 回归。

**后续（不代签）**：本记录仅完成 R2 新最终 RC 的 TSE 签 2。请 PM/SE 复核并签署 R2 新最终 RC，随后在 R2 上启动 QA-AUTH/QA-PROXY 全量复测（旧 t138/t139 已作废）、正式 Java 对比重跑（t141 仍暂缓待派）、Docker 实跑（t143 仍暂缓待派）与最终三签终验；SE 评审/PM 最终签署/最终验收均未由 TSE 代签。

---

## 10. PM 最终签署（签 3，R2）— C1 修复后新最终 RC

- **PM 独立只读复核（2026-12-22T02:49:25 +08:00）**：独立重算 `target/release/httpx-server.exe` **10,036,736B / 2026-12-22 01:05:31 / SHA-256 `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`**（未变）、`target/release/httpx-client.exe` **5,807,104B / 02:23:51 / `bfea9af08e898d741dcc6d6e80021c1df180114c392b8c9c5fcaccafe8d1bc32`**（新，含 C1 修复；旧 `1dd2ce4a…`/5,802,496B 已被替换）；TSE R2 验证文档 39,540B/`2553f3cae30543b7f3ec9794932d48c20ef718478505652f3986e9da7a268e73`；SE R2 最终复核 29,736B/`06476123f156f27b9490aac64940b284c9030beba57468a138f5f16c3e943c19`；按 `docs/reviews/evidence/t147-final-rc-r2/evidence-sha256.txt` 独立核验 **72/72 文件 SHA-256+size 一致（bad=0/missing=0）**（目录另含 manifest 自身）；`origin` HEAD `d64ae14ab4fcba4422797012d37c149a50881614`、`status --porcelain` 0 行；git HEAD `ec28a24…`，工作区含本次 C1 修复/新测试/README、QA `test_logs.py` 校准与评审/证据文档（待提交）。
- **R2 身份与范围复核**：采信 TSE t147 §2/§8 与 SE t150 逐文件校验：冻结 **803 文件 / 56,223,145B / aggregate `92a9bf9da1de1019ae3f9d096de6003f46434167114d94c253807ab1834d2f4d`**（crates 97/`1b4b4eaa…`、tests 源码 573/`5fe4eb71…`、web/out 65 files/1,087,962B/`d6ca7513…`、scripts/`root` 等未变），写文档后无漂移；相对 t137 冻结树仅 **added 1**（`crates/httpx-client/tests/cli_hyphen_token.rs`）+ **changed 3**（`crates/httpx-client/src/cli.rs`、`README.md`、QA 校准 `tests/e2e/auth/test_logs.py`）、removed 0、same 799；C1 生产文件与 SE t145 定稿逐字节一致，无其它未评审生产变化、无契约/Cargo/scripts/web-out/origin 变动。
- **三签汇总**：SE t145 `pass`（C1 修复：仅 client cli.rs 参数预扫描、测试/README；无 blocker/high/medium；同意重建新最终 RC） + **SE t150 最终复核 `pass`（签 1，同意 PM 签署 R2 新最终 RC）** + TSE t147 `passed`（签 2；0 findings；`test --workspace` **360 passed / 0 failed / 0 ignored**（t137 355 + t144 新 5）、`build --release --locked` no-op 哈希不变、官方 `smoke.ps1` exit0、release 副本 smoke exit0、`verify.ps1` exit0 246.46s、doc exit0；**真实 release E2E 381/381 PASS**：C1 真机 Run D 38/38——新 release client 空格形式 `--token -Cfn9…`（合法 43 字符、以 `-` 开头）成功连接 `connectedClients=1`、HTTPS 代理 200；`--token=`/env 可用；`--` 开头 43 字符令牌可用；`--token --target` 等非法用法 exit4/不吞选项/无 token 泄漏；t137 全量回归 343/343 PASS，0 回归） → **PM `approved`（签 3，2026-12-22 02:50 +08:00）；R2 新最终 RC 三签齐全并冻结**：release server `6578fa3a…`（10,036,736B，未变）+ client `bfea9af0…`（5,807,104B，新）+ 803 文件快照 `92a9bf9d…` + web/out `d6ca7513…`。
- **取代关系与缺陷关闭**：本签署的 **R2 取代 t137（2026-12-22 01:52 PM 签 3）的旧最终 RC**（client `1dd2ce4a…`）——因 QA-AUTH3 在旧最终 RC 全量复测中发现真实产品缺陷 QA-AUTH-C1（`httpx-client.exe --token <TOKEN>` 拒收以 `-` 开头的合法签发令牌；R-52/AC-52.2 P0；约 1/64 随机令牌；`--token=<值>`/env 可绕过），已通过 t144 修复、t145 SE pass、t146 重建、t147 TSE 重冻结复验、t150 SE 最终复核。旧 t137 记录/证据及旧 RC 的 QA/Java/Docker 结果历史保留但不再有效（旧 t138/t139 复测作废；旧 t141/t143 暂缓）。**QA-AUTH-C1 closed**；D01–D05/F-120-01/02/F-122-01/QA-PROXY-01/02/F-129-01/F-133-01 等所有旧修复保持 closed/无回退（TSE 回归 343/343）。
- **接受边界（不阻断）**：接受 TSE t147/SE t150 的披露：官方 smoke 硬编码 debug（release 由独立 release 副本 smoke 与真实 release E2E 覆盖）；E2E harness 4 处口径迭代为 harness 自身修正；SE t145 残余 low/info（`--` 开头合法 43 字符令牌被视为值属固有文法取舍，README 已说明，AC-52.4 短选项不受影响；`VALUE_TAKING_OPTIONS` 手工清单需未来同步）；单机 Windows 11 功能验证；故障注入/小时级清理等仍沿用原 t111/SE 记录边界。
- **与项目最终验收的边界**：本签署仅确认 WP-11 R2 新最终 RC 三签与冻结，**不等于项目最终验收通过**。后续仍必须完成：QA-AUTH（非 UI 144+静态元 8+Playwright 41，校准 logs.spec 3 处 QA 侧旧期望）与 QA-PROXY（129 方法/58 TC+性能基线）在 R2 上的最终全量复测并把旧失败/C1 清零；正式 Java 差分 45 例在 R2 上重跑并 SE/PM 复核签署（JD-05）；Docker 隔离网段首次真实运行；TSE 汇总验收报告与 SE/TSE/PM 最终三签终验；任何后续变化须重新受控记录。
- PM 仅更新本 R2 验证记录（header PM 签署注记与 §10）及 `review-log.md` 索引；未改实现、测试、证据、配置、release 或 origin。旧 t111/t137/t140/t145 等记录历史保留不改写。

*TSE 独立最终验证（签 2，R2）— C1 修复后新最终 RC；`test --workspace` 360 passed、verify/smoke/release smoke/doc exit0、真实 release E2E 381/381 PASS（含 C1 真机 38/38 + 回归 343/343），0 findings。SE 最终复核 t150 pass（签 1）。PM 最终签署（签 3）：approved（2026-12-22 02:50 +08:00）；R2 新最终 RC 三签齐全并冻结（release server `6578fa3a…` + client `bfea9af0…` + 803 文件快照 `92a9bf9d…` + web/out `d6ca7513…`），取代 t137 01:52 签署的旧最终 RC（历史保留）。项目最终验收仍待 R2 上 QA 全量复测、正式 Java 对比重跑、Docker 实跑与最终三签终验。*
