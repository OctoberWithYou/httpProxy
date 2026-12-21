# WP-11 修复后最终 RC 冻结与 TSE 独立最终验证（签 2）

| 项目 | 内容 |
|---|---|
| 验证任务 | `t137`（TSE 独立最终验证，签 2；执行人 `tse2`，attempt 1） |
| 验证对象 | WP-11 修复后由 t136 用最终源码重建的 **新最终 RC 候选**：`target/release/httpx-server.exe` `6578fa3a…`、`target/release/httpx-client.exe` `1dd2ce4a…`；源码 HEAD `4168bff7…`（branch `rust-rewrite-admin`） |
| 依赖 | t136（`build --release --locked` exit0 99.4s + 官方 smoke exit0 + release 副本 smoke exit0）；SE t131（F-122-01 pass）/ t135（F-133-01 pass → F-129-01 closed → t129 D03/D04/D05 产品修复可合并）；旧 RC `c280bff6…`/`7a05a699…` 已过期被替换 |
| 依据 | 任务 t137 合同；`docs/reviews/wp11-f122-01-log-fields-se-review.md`、`wp11-f133-01-test-jitter-se-review.md`；`docs/api-contract.md` §4.9/§4.10、`docs/config.md` §4；t111 证据格式与 `t111_e2e.py`/`send_ctrl_c.py`（复用其模式，所有断言按已修复的新行为独立重写） |
| 验证日期 | 2026-12-22 01:10–01:50 +08:00（gates 01:14–01:23；release E2E 01:36:22–01:37:15；快照 01:14:47 → 01:23:27 → 01:37:38 → 写文档后见 §8） |
| **结论（TSE 签 2）** | **`passed`**：在冻结的新最终 RC 候选 release 二进制上独立完成全量门禁 + 真实 release 端到端验证；**无 blocker / high / medium findings**（0 findings）；全部回归关闭点（D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02）与关键整机行为逐项 PASS。**新最终 RC 候选身份已冻结**（§2），供 PM 最终签署与 QA 全量复测、正式 Java 对比重跑、Docker 实跑作为冻结对象。 |
| 写入范围 | 仅 `docs/reviews/**`：新增本记录、`docs/reviews/evidence/t137-final-rc/**`、`review-log.md` 仅追加 1 行。**未改**任何生产源码/测试/脚本/配置/契约/release 二进制/origin；未运行会改写 release 的命令（`build --release --locked` 为 no-op）。 |
| 不代签 | 本记录仅为 WP-11 新最终 RC 的 **TSE 签 2**；不代签 SE 评审/PM 最终签署/最终验收/QA 全量复测/正式 Java 对比/Docker 实跑。后续仍待 PM 签署最终 RC，并启动 QA 全量复测、正式 Java 对比重跑、Docker 实跑与最终三签终验。 |

- **PM 最终签署（签 3）：`approved`（2026-12-22 01:52 +08:00）** — 新最终 RC 已由 PM 签署并冻结；详见 §10。

---

## 1. 结论摘要（验收项逐条）

| # | 验收项 | 结论 | 关键证据 |
|---|---|---|---|
| 1 | 新最终 RC 身份冻结（release server/client、全量源码/资源清单、manifest/aggregate、前后不变、origin clean） | **PASS** | §2；`snapshot-initial/after-gates/after-e2e(.json/.txt)`、`snapshot-compare-after-gates.txt`、`snapshot-compare-after-e2e.txt`、`evidence-sha256.txt` |
| 2 | 独立质量门禁（`test --workspace` 355 passed；`build --release --locked` 哈希不变；`smoke.ps1` exit0；`verify.ps1`/check/fmt/clippy/doc exit0；无未解释告警；无残留进程） | **PASS** | §3；`logs/test-workspace.*`、`logs/build-release-locked.*`、`logs/smoke-ps1.*`、`logs/verify-ps1.*`、`logs/doc-workspace.*`、`gates-results.txt` |
| 3 | 真实 release 独立 E2E：D01、F-120-01/02、F-122-01、D02、D03、D04、D05、QA-PROXY-01、QA-PROXY-02 | **PASS** | §4/§5；`t137-e2e-results.json`（343/343 PASS）、`t137-e2e-run.log`、`e2e-logs/**` |
| 4 | 关键整机回归：真实 release 登录/CSRF/实例启停/客户端断连重连/令牌轮换/IPv4+IPv6/静态页面/RSC/安全头无 CORS/真实 OS 信号优雅关闭 | **PASS** | §5.10；`e2e-logs/A-*`、`A-server.out.log`、`A-server.jsonl`、`A-audit.jsonl`、`t137-e2e-results.json` |
| 5 | 证据与结论（证据归档 + manifest、本记录、review-log 仅追加、范围合规、不代签） | **PASS** | §7/§8；`evidence-sha256.txt`（61 文件 17,795,132B，manifest SHA-256 `ee81333c…`）；`review-log.md` 末尾追加 1 行 |

**未解决 findings：无（blocker 0 / high 0 / medium 0 / low 0）。** 观察与说明见 §6（均非产品缺陷）。

---

## 2. 新最终 RC 身份冻结

### 2.1 Release 二进制（独立实算，t136 重建后；初始/门禁后/E2E 后/写文档后一致，未被替换或改写）

| 二进制 | 大小（B） | mtime（+08:00） | SHA-256 | 说明 |
|---|---|---|---|---|
| `target/release/httpx-server.exe` | **10,036,736** | **2026-12-22T01:05:31.305** | **`6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`** | **不是**旧 `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`（9,878,528B）；与 t136 报告一致 |
| `target/release/httpx-client.exe` | **5,802,496** | **2026-12-22T01:05:19.509** | **`1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed`** | 与 t136 报告一致；旧 `7a05a699…`（5,801,984B）已被替换 |

- 版本标识：`httpx` **0.1.0**（`/api/health` → `{"status":"ok","version":"0.1.0"}`；日志 `version=0.1.0`）。
- 冻结对象定义：**server `6578fa3a…` + client `1dd2ce4a…` + 下表 802 文件快照（aggregate `b6e0ea93…`）**。E2E 以 `evidence/t137-final-rc/frozen-bin/` 中的逐字节副本运行（复制后哈希 = `target/release` = 初始快照身份；E2E 结束复核两者仍一致）；未修改 `target/release`。
- 参考（仅记录，不作为冻结对象）：debug 二进制仍为 server `0b406705…`（16,806,400B，2026-12-21T22:37:37.281）、client `50938851…`（9,820,160B，2026-12-22T01:06:53.763）；门禁 `test`/`smoke` 后未变。

### 2.2 全量快照（802 文件 / 56,196,514 B / aggregate `b6e0ea93200a07f71082ce18d08201cf7fee76f0fd2710f40e22cf56fe0114e2`）

TSE 口径（`t137_snapshot.py`）：逐文件 SHA-256 + size + mtime（ms）；组 aggregate = 按相对路径（WindowsPath 排序，与生产 java-diff runner manifest 排序一致）逐行 `sha256␠␠size␠␠relpath\n` 再 SHA-256。`web/out` 用 runner 原口径（相对 `web/out` 的 relpath）→ 复现 t110/t111 pinned。

| 组 | 文件数 | 字节数 | aggregate SHA-256 |
|---|---|---|---|
| `crates/**`（全部 crate：client/metrics/proto/proxy/server/testkit/tls/tunnel/types，含各 crate tests） | 96 | 2,383,222 | `d27d8eaab522d744e4c628e465fc9370c6bb3bf178f05eca9716d57741317ce0` |
| 根文件 `Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`/`README.md`/`.gitignore`/`.dockerignore` | 6 | 107,180 | `ece7759581d0f92d877343d0d9bdf750d8344d2738e30c081c0befc8fef93b73` |
| `scripts/**`（cargo.ps1/smoke.ps1/verify.ps1） | 3 | 20,881 | `b9a741c42f0a61631c5ebcf17751cc77cad37b1eaafe5da32679b80a7010232d` |
| `web/src/**` + web 配置/锁（package.json、package-lock.json、next.config.ts、tsconfig.json、next-env.d.ts、eslint.config.mjs、web/README.md） | 59 | 706,609 | `9d9d37b083f37b5c8afe2665ddd272312a97d5b7f2e8fdb6dfd1619522ef7073` |
| `tests/**` 源码（不含 `tests/artifacts/**`、`__pycache__`、`*.pyc`、`.pytest_cache`） | 573 | 51,890,660 | `6ae3ea8d8aede79ee23a7a4eff294b5a804935fd176706231711a7d54dc1001b` |
| `web/out/**`（静态产物） | **65** | **1,087,962** | **`d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`**（= t110/t111 pinned） |
| **全部** | **802** | **56,196,514** | **`b6e0ea93200a07f71082ce18d08201cf7fee76f0fd2710f40e22cf56fe0114e2`** |

关键文件（来自 `snapshot-initial.json`；完整逐文件 SHA-256/大小/mtime 见 `snapshot-initial.txt` 与同 JSON）：

| 文件 | 大小 | SHA-256 |
|---|---|---|
| `crates/httpx-server/src/bootstrap.rs` | 44,004 | `a49ff1b2512167b50b8120a15be78da3371bdd35ad4391bae8dfcd140433f3a2` |
| `crates/httpx-server/src/logging/layer.rs` | 22,001 | `8132aa1b71476ce354981520f05346b123b181a77af7e8999632345c92b6e0e7` |
| `crates/httpx-server/src/logging/store.rs` | 42,847 | `bf1f601a697ef9b62831d94e4ed564d86291966a8e6d73e3d0169a0fb455fde3` |
| `crates/httpx-server/src/logging/subscriber.rs` | 39,957 | `3b17d49916a0bad3f58b922e566a22b95c49b7b24230ad6d97b4bb48090f5ece` |
| `crates/httpx-server/src/instances/mod.rs` | 106,504 | `1112f325f12d9d6202bbebfaef8bfdd6f5f3b1783df7506f14ddbe6c27c07f57` |
| `crates/httpx-server/src/audit.rs` | 54,578 | `19ad40348f03cddec54641f6e07794f5e4c16e9845b32822492e394ca68bb6e7` |
| `crates/httpx-server/src/admin/handlers/auth.rs` | 55,091 | `d12ced22365d5294b019ca6910e185e7922223eb066acb3bc04a9b9543fd0a5b` |
| `crates/httpx-server/src/admin/handlers/api.rs` | 17,814 | `af15c6d7577c964c3b2ae986e4dfd90f032e02a0a1ce42ef1dcd16d471209452` |
| `crates/httpx-server/src/config_store.rs` | 52,370 | `8c823c602156aac4d6be87acc5617ae4eec863884f08b0b3ff4abb0d50b19f5d` |
| `crates/httpx-proxy/src/listener.rs` | 31,379 | `ec8131826d71b2beb8675bf8baf553fa6ddc9fab573443693df72d9d5e3ed40d` |
| `crates/httpx-tunnel/src/server.rs` | 92,373 | `d7e549cd45ce451040397e652823f7e5a0619d1dc86b069a1ab63047bffd5c37` |
| `crates/httpx-metrics/src/service.rs` | 20,374 | `fa261b26cf71b2bac7f97b4abd1f58a7c5c22764baed223aead458349ebc4f67` |
| `crates/httpx-metrics/tests/service_contract.rs`（t134 定稿） | 25,610 | `0c8a845f8a889ffc042e4af5946bc8f518c06328dfa8a49fc291671ede1f598c` |
| `crates/httpx-server/tests/qa_auth_d03_d04_d05.rs` | 18,838 | `e1f133c315ab6064ff0e9843ef1acae0cee9f4eaf3ca8b95d70088f9d52b00d5` |
| `crates/httpx-server/tests/qa_f122_structured_fields.rs` | 21,404 | `528d4123778d4625d9a923d9842153b56c40595955852655c4ba2cfa45409fe8` |
| `crates/httpx-server/tests/qa_proxy_hot_reconnect.rs` | 28,253 | `66067d2f18ea2d966cc75d0f991b4a499d7bbf23f191ff079b555a370c79789b` |
| 根 `Cargo.toml` / `Cargo.lock` | 4,214 / 56,651 | `e9e5cf776733c48e9185246a0629d73974eb11fe99b38fa52f7bbe57ef0305a1` / `533503b79db490697f12211d914b6068dc70e810a00a911782817bda65595322` |
| `rust-toolchain.toml` / `README.md` | 285 / 42,956 | `708f6f8b161efa3178b5da28f5fe82b34b90d91728c6fcabbdaf22e3e91beec6` / `16b6ac66def87fcaaceeb3ee764190e1614b461127c3157480140fc9cf5327ea` |
| `scripts/cargo.ps1` / `smoke.ps1` / `verify.ps1` | 4,287 / 9,207 / 7,387 | `6ebbb4209210d8141d9457bfa84a95cc292c8e0a4dc111d17c7c750aef19fcdb` / `ac9ffefa66d63d090113deda22d8fd87c836a030be55ffa1569142a330d00c26` / `2088a43f7e8e84795d32ea82d230265506455514f5e6a5de1224c19c0ec7fa35` |
| `web/package.json` / `package-lock.json` / `next.config.ts` / `tsconfig.json` | 673 / 219,808 / 388 / 957 | `02b8f1561ab9225cad841f11d79158ee13909e1e819c13133e416b4c0f741b2a` / `1f29a880caa47c92b3f041e8eefc05b7172300ff50e43f00ac2566240c51911d` / `bd6e55bd0e9b92c402f84bb888904a787d637adedf0b083eb955ef7d455e84a1` / `b7e5696e8048bd0b5a05efa0dfea8fdbb83f2f8ac824e62273c08d781628eab0` |

> 未包含于快照：`target/**`、`tests/artifacts/**`（18k+ 历史产物）、`web/node_modules`、`web/.next`、`docs/reviews/evidence/t137-final-rc/**` 自身（证据目录）。`crates/**` 全量 96 文件含各 crate `Cargo.toml`、源码、Rust 集成测试。

### 2.3 Git / origin / 未提交状态（快照实测）

- `new/`：branch `rust-rewrite-admin`，HEAD **`4168bff779005d91861879d59e5e9c6839999088`**（`docs: record SE review pass for F-122-01 log fields`）。
- 初始（TSE 开始前既有、非 t137 产生）未提交项：` M crates/httpx-metrics/tests/service_contract.rs`（t134 定稿，+14/−5，SE t135 已 pass；已纳入冻结快照）；` M docs/reviews/review-log.md`（t135 已追加行）；`?? docs/reviews/wp11-f129-01-flaky-test-se-review.md`、`?? docs/reviews/wp11-f133-01-test-jitter-se-review.md`（SE 评审记录）。t137 期间仅新增 `?? docs/reviews/evidence/t137-final-rc/`、本记录与 review-log 追加 1 行。
- `origin`：HEAD **`d64ae14ab4fcba4422797012d37c149a50881614`**，`git status --porcelain` 为空（clean）；TSE 全程只读，未改 origin。

### 2.4 三重快照对比（初始 → 门禁后 → release E2E 后；写文档后再复核见 §8）

| 对比 | 时间（+08:00） | 802 文件 changed / missing / added / mtimeChanged | release server/client 哈希+mtime | origin |
|---|---|---|---|---|
| 初始 → 门禁后（test/build/smoke/verify/doc） | 01:14:47.893 → 01:23:27.571 | `[] / [] / [] / []`（8 组 aggregate 全等） | 未变（`6578fa3a…`/`1dd2ce4a…`，mtime 01:05:31.305 / 01:05:19.509） | `d64ae14…` clean=True |
| 初始 → release E2E 后 | 01:14:47.893 → 01:37:38.135 | `[] / [] / [] / []`（8 组 aggregate 全等） | 未变（含 frozen-bin 副本一致） | `d64ae14…` clean=True |

证据：`snapshot-initial.json/.txt`、`snapshot-after-gates.json/.txt`、`snapshot-after-e2e.json/.txt`、`snapshot-compare-after-gates.txt`、`snapshot-compare-after-e2e.txt`。

---

## 3. 独立质量门禁（TSE 串行独占执行；精确命令/耗时/计数/日志）

执行方式：`powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\<step>`（`t137_run.ps1` 逐字记录 exit code/耗时/原始 stdout+stderr 到 `logs/<step>.out.log|err.log`），结果表 `gates-results.txt`。运行前后 `httpx-server/httpx-client/cargo/rustc` 进程均为 NONE。

| 步骤 | 命令 | exit | 耗时 | 结果（日志） |
|---|---|---|---|---|
| 全量运行时 | `scripts\cargo.ps1 test --workspace` | **0** | **147.39s** | **38** 条 `test result:` 行全部 `ok` → **355 passed / 0 failed / 0 ignored**；stderr 无 `warning`/`error` 行（`logs/test-workspace.out.log/.err.log`） |
| release 复现 | `scripts\cargo.ps1 build --release --locked` | **0** | **1.03s** | `Finished release profile ... in 0.37s`（no-op）；两 release 哈希+mtime 与 2.1 完全一致（`logs/build-release-locked.err.log`） |
| 官方 smoke | `scripts\smoke.ps1` | **0** | **4.06s** | `HEALTH OK {"status":"ok","version":"0.1.0"}` / `SMOKE STAGE init OK id=030b2e62-2416-4927-a892-aaa85694723b` / `SMOKE STAGE check OK connectedClients=1 proxyStatus=200` / `SMOKE OK`；debug 二进制未变、临时目录已自清、无残留（`logs/smoke-ps1.out.log/.err.log`） |
| verify 全量 | `scripts\verify.ps1` | **0** | **238.27s** | 步骤 `fmt --all -- --check` → `clippy --workspace --all-targets -- -D warnings` → `check --workspace` → `test --workspace` 全部通过；回归 F-01（`cargo.ps1 --version` → `cargo 1.100.1 (3acc79c0c 2026-11-05)`；`cargo.ps1 check --workspace` exit0）、F-02（子 powershell 内 `& .\scripts\verify.ps1 2>&1 | Select-Object -Last 3` exit0 且输出 `[verify] OK`）通过；末行 `[verify] OK: all 4 baseline checks + 3 in-process merged-stderr regressions passed.`；全文 39 条 `test result:` 行、358 passed / 0 failed / 0 ignored（step 4 全量 355 + F-02 子进程尾部 3 条 doc-test；无其它）。（`logs/verify-ps1.out.log/.err.log`） |
| 文档构建 | `scripts\cargo.ps1 doc --workspace --no-deps` | **0** | **32.33s** | 9 个 crate 文档生成；stderr 0 行 `warning`；无 error（`logs/doc-workspace.out.log/.err.log`） |

- **告警复核**：对 `test-workspace`、`verify-ps1`、`build-release-locked`、`smoke-ps1`、`doc-workspace` 的 out/err 日志检索 `warning`/`^error`：均为 0 行（verify stdout 的 `test result: ok` 无 failed）。无未解释告警。
- **官方 smoke 透明说明**：`scripts/smoke.ps1` 硬编码 `cargo build -p httpx-server -p httpx-client`（debug）并运行 `target\debug\httpx-*.exe`，**不直接覆盖 `target/release`**（与 t136 说明一致；脚本未改）。本记录不依赖它作 release 证据：§4/§5 的独立 E2E 直接以 `target/release` 的逐字节冻结副本（哈希=快照）运行真实 server/client/HTTPS/target。
- **F-129/F-133（测试稳定性）**：`crates/httpx-metrics/tests/service_contract.rs` 为 t134 定稿（`0c8a845f…` 25,610B，+14/−5 有界容差+注释；产品 `httpx-metrics/src/service.rs` 未改 `fa261b26…`）。本轮 `test --workspace` 单次全量运行 **355 passed / 0 failed / 0 ignored**，含 `httpx-metrics` 全部 52 项（service_contract 4 项）与 `qa_auth_d03_d04_d05`、`qa_f122_structured_fields`、`qa_proxy_hot_reconnect` 等 QA 回归；未出现瞬时失败（SE t135 已 85/85 复验稳定性）。
- 运行后残留检查：每步结束 `Get-Process` 匹配 `^(httpx-server|httpx-client|cargo|rustc)$` 为空；E2E 后亦为空；`%TEMP%\httpx-smoke-*` 仅剩 2 个 13:02 的既有目录（非本次创建，未动）。

---

## 4. 真实 release 独立 E2E 总览

- Harness：`docs/reviews/evidence/t137-final-rc/t137_e2e.py`（Python 3 stdlib；仅写 `docs/reviews/evidence/t137-final-rc/**`；证据运行日志 `t137-e2e-run.log`、结果 `t137-e2e-results.json`、摘要 `t137-e2e-summary.txt`、控制台 `t137-e2e-console.log`）。
- 被测二进制：`evidence/t137-final-rc/frozen-bin/httpx-server.exe` / `httpx-client.exe`（E2E 启动前从 `target/release` 复制；复制前后 SHA-256 均 = `6578fa3a…` / `1dd2ce4a…`；E2E 后 `target/release` 与副本哈希再核一致）。**不是 debug 二进制**。
- 真实组件：真实 release server 进程 ×3（A/B/C，各自全新 data-dir 与随机管理端口，互不共享状态；`--data-dir <evidence>/tmp/<tag> --admin-bind 127.0.0.1 --admin-port <free> --static-dir D:\proxy\new\web\out`）；真实 release client 进程（`--server-host 127.0.0.1 --server-port <tunnel> --tls-ca <server self-signed cert> --client-id <id> --log-level info`，token 经 `HTTPPROXY_TUNNEL_TOKEN`）；真实 HTTPS 管理面（自签证书，客户端校验）；Python stdout/exec 目标（HTTP 回显/慢响应/挂头、HTTPS 自签、静默明文 TCP、拒连端口、192.0.2.1:81 黑洞）；真实 Windows `CTRL_C_EVENT`（复用 `send_ctrl_c.py`，独立 helper 进程 `AttachConsole`+`GenerateConsoleCtrlEvent`）。
- 结果：**343 / 343 checks PASS，0 FAIL**；exit 0；墙钟 50.3s（`finishedAt=2026-12-22T01:37:15+08:00`）。分布：Run A（core-logs）187、Run B（audit-metrics）57、Run C（proxy/whole）96、冻结身份核对 3。服务就绪 1.625 / 1.622 / 1.617s。
- 三通道判定口径（与 t130/SE 测试同源、独立实现）：每条被检日志在 `/api/logs`（内存 API）找到记录后，(a) 断言 stdout 存在 `' <canonical module>: <message><safe field suffix>'` 的规范行（access 行无后缀，要求整行以 access 字段结尾；非 access 行后缀字段名/顺序/值与 API 同名同值），(b) 断言 `logs/server.log` JSONL 存在投影（module/message/level + 可选安全字段 + access 字段）与 API 逐键相等的行；(c) 每个场景再对 stdout、server.log、API 日志、audit 原文做秘密/标记扫描。
- 证据日志：`e2e-logs/` 28 文件（A/B/C `-server.out.log`、`-server.err.log`、`-server.jsonl`（运行末尾 server.log 副本）、`-audit.jsonl`、各 client 日志；A/C `-server.err.log` 为 0 字节）；最终运行日志 `t137-e2e-run.log`。

**Harness 自校说明（透明）**：最终 pass 前的迭代仅修正证据 harness 自身的断言口径/清理逻辑（非产品变更）：① access 行 stdout 为 `INFO  access: proxy access method=…`（内联字段、**无**结构化后缀；harness 初始误按非 access 加 `instanceId=` 后缀）；② 首档封禁阈值为 `failed_count==5`（401×4 → 第 5 次 429 `IP_BANNED`；harness 初始只发 3 次）；③ `failed_count=5` 失败日志 `remaining=5`（下一档阈值 10 的剩余；初始误断言 0）；④ 静默监听器 `PLAIN_STOP` 需跨 run 复位。修正后全量重跑一次通过 **343/343**；中间产物已随每次运行重建，最终证据仅对应最终一次运行（01:36:22–01:37:15）。

---

## 5. 逐项 E2E 证据（全部为真实 release，TSE 独立断言）

> 以下 PASS 名称均可在 `t137-e2e-results.json` 的 `checks[]` 按名检索（含 detail）；原始日志在 `e2e-logs/`。

### 5.1 D01 日志子系统（canonical module / access 字段 / 认证 / debug / 无泄密 / 三通道）

| 子项 | 结果 | 实测（最终运行） |
|---|---|---|
| canonical module：startup/access/auth/tunnel/instance 等不再输出原始 target | **PASS** | stdout 无 ` httpx_server::` 原始 target 行；`/api/logs`：startup 记录 `module=startup`（启动/TLS/监听/就绪/关闭/退出信号）、access 记录 `module=access`、auth 记录 `module=auth`、tunnel 记录 `module=tunnel`、instance 记录 `module=instance`；`A_stdout canonical modules only` PASS |
| `/ok` 200 访问日志（带 `?token=SECRET_QUERY_ABC&x=1`、`Authorization: Bearer SECRET_AUTH_XYZ`、`Cookie: sid=SECRET_COOKIE_XYZ`） | **PASS** | 代理返回 200 体 `T137-TARGET-OK:GET:/ok`（22B）；目标回显收到 Authorization/Cookie 转发（未被剥）；API 记录：`module=access, level=info, method=GET, path=/ok（无 query）, status=200, duration_ms=19, bytes=22, client_ip=127.0.0.1, blocked=false, aborted=false`；message 精确等于 `proxy access method=GET path=/ok status=200 duration_ms=19 bytes=22 client_ip=127.0.0.1 blocked=false aborted=false`；stdout 规范行 `INFO  access: proxy access … blocked=false aborted=false` 整行结尾（无后缀）；server.log 投影相等。`SECRET_QUERY_ABC`/`SECRET_AUTH_XYZ`/`SECRET_COOKIE_XYZ`/`token=` 在三通道均 0 命中（`A_D01 access record canonical…`、`A_D01 access message…`、`A_access_ok: stdout/server.log`） |
| 白名单 `/blocked` 403 访问日志 | **PASS** | PATCH `ipWhitelist=['10.0.0.0/8']`（200，既有隧道不断：connectedClients 保持 1、无 close_all_clients 日志）→ 请求 `/blocked?token=SECRET_QUERY_ABC` → 403 体 `Forbidden: IP not allowed`（25B）；API：`module=access, method=GET, path=/blocked, status=403, duration_ms=0, bytes=25, client_ip=127.0.0.1, blocked=true, aborted=false`；message 内联字段精确；stdout/server.log 三通道一致；随后 PATCH 回 `['127.0.0.1']`，同客户端 ≤2.5s 恢复 200（实测即时；`A_D01 access blocked record…`、`A_access_blocked`、`A_hot whitelist restore…`） |
| auth 成功 | **PASS** | API：`module=auth, level=info, message="admin login success username=admin client_ip=127.0.0.1"`；stdout ` auth: admin login success …`、server.log 投影相等（`A_auth login success record…`、`A_auth_login_success`） |
| auth 失败（触发封禁） | **PASS** | 来源 `127.0.0.2` 连续 5 次错误口令：状态 `[401 INVALID_CREDENTIALS ×4, 429 IP_BANNED]`；第 5 次日志 `module=auth, level=warn, message="admin login failed username=admin client_ip=127.0.0.2 failed_count=5 remaining=5 triggered=true locked_until=… permanent=false"`；三通道一致（`A_auth_login_failed`） |
| auth 429 blocked | **PASS** | 被封 IP 第 6 次即使正确口令 → `429 IP_BANNED`；日志 `module=auth, level=warn, message="admin login blocked username=admin client_ip=127.0.0.2 failed_count=5 locked_until=… permanent=false retry_after=60"`；三通道一致（`A_auth_login_blocked`） |
| auth logout | **PASS** | 第二会话 `POST /api/auth/logout` → 204；日志 `module=auth, level=info, message="admin logout username=admin client_ip=127.0.0.1"`；三通道一致；登出后该会话 GET config → 401（`A_auth_logout`） |
| debug 模式确有 debug | **PASS** | PATCH `logLevel=debug` 200（effective=debug）→ 新登录产生 `level=debug, module=auth, message="admin login attempt username=admin client_ip=127.0.0.1"`；三通道计数 **api=4 / file=4 / stdout=4**（`A_D01 debug record…`、`A_D01 debug mode produces…`）；随后恢复 `logLevel=info` 200 |
| 三通道一致无秘密 | **PASS** | 对 stdout / server.log / API logs（关闭前抓取 82 条）/ audit.jsonl / API audit（31 条）扫描：默认口令 `Liang12123`、会话 Cookie 值、CSRF、初始/轮换/显式 rotate 隧道 token、错误 token、错误口令串、3 个查询/头标记 → **全 0 命中**（`A_three-channel`、`A_audit` PASS） |

### 5.2 F-120-01 / F-120-02（stdout 模块一致；实例失败日志安全 errorCode/field/reason；成功/失败行为）

- **F-120-01**：stdout 规范格式 `{UTC ms} {LEVEL:<5} {canonical module}: {message}{safe suffix}` 在 §5.1 与 §5.3–5.4 所有被检记录上逐条断言通过（不再出现 `INFO proxy: proxy access` / `INFO proxy: tunnel …` 旧模块；目标 `httpx_server::bootstrap` → `startup`、`httpx_server::auth::login_guard` → `auth`、`httpx_server::instances` → `instance`）。
- **F-120-02**（Run A；每条均断言 module=instance、level=warn、message 结构 `instance event action=instance.<x> result=failure errorCode=<CODE> field=<f> name=<n> reason=<static>`，含 `instanceId` 的经 stdout 后缀 `instanceId=<uuid>`、API `instanceId`、server.log 投影三通道一致；无栈/源码路径/口令/token 泄漏）：

| 失败动作 | API 触发 → 状态/码 | 失败日志（实测 message） | 三通道 |
|---|---|---|---|
| create（重名） | 同名不同端口 → 409 `NAME_CONFLICT` | `instance event action=instance.create result=failure errorCode=NAME_CONFLICT field=name name=t137-a-main reason=name_conflict (instance name already exists)`（无 instanceId） | PASS |
| create（非法 JSON） | `{bad-json` → 400 `BAD_REQUEST` | `…action=instance.create result=failure errorCode=BAD_REQUEST field=parse name=- reason=bad_request (malformed or structurally invalid request body)` | PASS |
| update（坏类型） | PATCH `{"proxyPort":"not-a-number"}` → 422 `VALIDATION_FAILED` | `…action=instance.update result=failure errorCode=VALIDATION_FAILED field=proxyPort name=- reason=validation_failed (request validation error)` + instanceId | PASS |
| delete（运行中） | DELETE 运行实例 → 409 `INSTANCE_RUNNING` | `…action=instance.delete result=failure errorCode=INSTANCE_RUNNING field=id name=- reason=instance_running (operation requires stopped instance)` + instanceId | PASS |
| start（端口占用） | 双栈 `[::]:port` 占用 tunnelPort → 409 `PORT_IN_USE` | `…action=instance.start result=failure errorCode=PORT_IN_USE field=tunnelPort name=t137-a-portfail reason=port_in_use (listener bind failed or port occupied)` + instanceId；实例保持 stopped/desired stopped、lastError 非空；释放占用后 delete 204 | PASS |
| stop（不存在） | POST 随机 UUID/stop → 404 `NOT_FOUND` | `…action=instance.stop result=failure errorCode=NOT_FOUND field=stop name=- reason=not_found (instance does not exist)` + instanceId | PASS |
| delete（不存在） | DELETE 随机 UUID → 404 | `…action=instance.delete result=failure errorCode=NOT_FOUND field=delete name=- reason=not_found (instance does not exist)` + instanceId | PASS |
| update（不存在） | PATCH 随机 UUID → 404 | `…action=instance.update result=failure errorCode=NOT_FOUND field=update name=- reason=not_found (instance does not exist)` + instanceId | PASS |

- **实例成功日志含 instanceId**：`instance event action=instance.<create|start|update|stop|delete> result=success` 均带 `instanceId=<uuid>`（stdout 后缀 + API `instanceId` + server.log 投影一致；create/start/update 主实例、stop/delete 临时实例均逐条断言）。成功行为回归：create 201 → start 200 running → stop 200 stopped（connectedClients=0）→ delete 204；PATCH `compressionLevel=15` 200 且既有客户端不断（`A_inst_*_success`、`A_create/start/stop/delete temp…`）。

### 5.3 F-122-01（startup/ready/shutdown 字段；tunnel 认证/断开 reason/拒绝；bans reload；instance 成功 instanceId）

| 子项 | 结果 | 实测（三通道；startup/TLS/listener/ready 为 stdout+API+server.log；shutdown 为 stdout+server.log，API 已随退出关闭） |
|---|---|---|
| `httpx-server 启动`（startup, info） | **PASS** | `version=0.1.0`；`data_dir=<实际 evidence\tmp\A 路径>`；`static_dir=D:\proxy\new\web\out`；`admin_bind=127.0.0.1`；`admin_port=9469`；该事件不含 local_addr/configured_cert（`A_startup`） |
| `TLS 材料已就绪`（startup, info） | **PASS** | `configured_cert=false, configured_key=false`（自签生成）；三通道（`A_tls`） |
| `管理入口 HTTPS 监听已绑定`（startup, info） | **PASS** | `local_addr=127.0.0.1:9469`；三通道（`A_listener`） |
| `httpx-server 就绪`（startup, info） | **PASS** | `version=0.1.0` + 实际 data_dir/static_dir + `admin_bind=127.0.0.1` + `admin_port=9469` + `local_addr=127.0.0.1:9469`；三通道（`A_ready`） |
| `tunnel listener started`（tunnel, info） | **PASS** | `instanceId=<main>`、`port=<tunnelPort>`（9883）；三通道（`A_tunnel_listener`） |
| `tunnel client authenticated`（tunnel, info） | **PASS** | `instanceId=<main>, clientId=a-main, remote_ip=::ffff:127.0.0.1, connected_clients=1`；三通道（`A_tunnel_authenticated`） |
| `tunnel client added to pool`（proxy, info） | **PASS** | `instanceId=<main>, connected_clients=1`；三通道（`A_tunnel_added_pool`） |
| 断开（客户端进程被终止 → EOF/读错误） | **PASS** | `tunnel client disconnected`（tunnel, info）：`instanceId, clientId=a-main, remote_ip=::ffff:127.0.0.1, connected_clients=0, reason="read error"`；三通道（`A_tunnel_disconnected_eof`） |
| 断开（服务端 token 轮换 close_all_clients） | **PASS** | `tunnel client disconnected`：`clientId=a-rot, connected_clients=0, reason="closed by server"`；三通道（`A_tunnel_disconnected_rotate`） |
| 拒绝（错误 token 的真实客户端） | **PASS** | `tunnel client rejected`（tunnel, warn）：`instanceId, remote_ip, reason="tunnel authentication failed"`，无 clientId/connected_clients；三通道（`A_tunnel_rejected`）；错误 token 客户端 exit≠0 |
| bans.json 外部修改（合法） | **PASS** | `module=auth, level=info, message="bans.json 外部修改已热加载生效", record_count=1`（无 reason）；三通道（`A_bans_reload_ok`）；audit `bans.reload` success：actor=system、sourceIp=system、target=bans、detail `{changed:true, recordCount:1}` |
| bans.json 非法 | **PASS** | `module=auth, level=warn, message="bans.json 非法，保留最近有效状态且不覆盖坏文件", reason="JSON 语法错误: key must be a string at line 1 column 2"`（无 record_count）；三通道（`A_bans_reload_invalid`）；audit `bans.reload` failure detail.reason 非空 |
| bans.json 被删除 | **PASS** | `module=auth, level=info, message="bans.json 被删除，已清空记录并重建空文件", record_count=0`（无 reason）；三通道（`A_bans_deleted`） |
| 优雅关闭 `httpx-server 已关闭`（startup, info） | **PASS** | server.log：`version=0.1.0, data_dir=<tmp\A>, static_dir=D:\proxy\new\web\out, admin_bind=127.0.0.1, admin_port=9469, local_addr=127.0.0.1:9469`；stdout 同字段规范行（`A_shutdown log fields`、`A_shutdown log stdout canonical`）；另 `收到退出信号，开始优雅关闭`（startup）与 `实例并行关闭阶段完成`（startup）在 stdout+server.log 存在 |
| 三通道一致无秘密 | **PASS** | 同 §5.1 全量扫描：A 的 stdout（13,989B）/server.log（19,410B，96 行）/API logs（关闭前 82 条）/audit.jsonl/API audit（31 条）均无 token/口令/会话/CSRF/标记 |

### 5.4 D02 令牌审计（PATCH tunnelToken → update changed + rotate rotated:true；显式 rotate 仅 rotate；无明文）

Run B（真实 release，实例 `t137-b-main` running + 真实 client）：
- **PATCH tunnelToken**（`t137-PatchToken-0123456789abcdef_ABCDEFG`）：200、running/desired running/since 不变、connectedClients 立即 0；旧客户端进程 1.073s 内退出（重连用旧 token 被拒）；新 token 客户端连接成功并经代理 `/ok` 200。
- 新增审计恰 **2** 条（按 id 升序）：`id=9 instance.update` detail `{"changedFields":["tunnelToken"],"tunnelToken":"changed"}` → `id=10 instance.token.rotate` detail `{"rotated":true}`（update 先于 rotate；detail 仅 changed/rotated，无任何 token 值）。没有任何其它新审计。
- **显式 `POST /api/instances/{id}/token/rotate`**：200 新 token；已有客户端 1.098s 内退出、connectedClients→0；新增审计恰 **1** 条：`id=11 instance.token.rotate` detail `{"rotated":true}`（**无** `instance.update`）；新 token 客户端连接成功。
- **无明文 token**：PATCH 后与显式 rotate 后分别对 `/api/audit?limit=500` 原文、`audit/audit.jsonl` 原文、`/api/logs`、stdout、server.log 扫描旧/新/rotate 后 token → 全 0 命中（`B_D02 …` 各检查 PASS；`OBS["D02"]={patch_disconnect_s:1.073, explicit_rotate_disconnect_s:1.098, update_id:9, rotate_id:10}`）。

### 5.5 D03 start 失败审计 detail（errorCode + 可读 reason）

Run B：占双栈 `[::]:port` 后 `POST /api/instances/{id}/start` → **409 `PORT_IN_USE`**（错误体 `details[].field=tunnelPort`）；`/api/audit?action=instance.start` 中该实例恰 1 条 failure：`actor=admin, sourceIp=127.0.0.1, target=instance:<id>, result=failure, detail={"errorCode":"PORT_IN_USE","field":"tunnelPort","name":"qa-d03-fail-start","reason":"port_in_use (listener bind failed or port occupied)"}`；无 `panicked at`/`.rs:`/`Traceback`/`RUST_BACKTRACE`/`PRIVATE KEY`/口令。`audit/audit.jsonl` 同 `id=3` 行 detail 完全一致。释放占用后重试 start 200 → 新增 success 审计 detail **恰为 `{"name":"qa-d03-fail-start"}`**（failure 事件保留）；stop 200 → success 审计 detail **恰为 `{"name":"qa-d03-fail-start"}`**；delete 204（`B_D03 …` 全 PASS）。

### 5.6 D04 `/api/logs` 与 `/api/audit` from/to 精确闭区间

Run B（条目 ts 原文回填，URL 编码）：
- `/api/logs`：取最新条目 `ts=2026-12-21T17:36:44.768Z`。`[ts,ts]` 命中该条（返回 2 条同 ts，全部 `ts==T`）；`[T-1ms,T]`、`[T,T+1ms]`、`[T-1ms,T+1ms]` 均含该条且返回条目全部落在窗口内；`[T-1ms,T-1ms]` 与 `[T+1ms,T+1ms]` 均 0 条且不误含（`after_n=0, before_n=0`）；单边 `from=T` 含且全部 `>=T`、`to=T` 含且全部 `<=T`；未来 `from=T+1h` 与久远 `to=T-1h` 均空；宽窗口 `[T±1h]` 返回全部日志且顺序与全量一致；`limit=2` 保持倒序 top-2。非法 `from=not-a-time` → 422 `VALIDATION_FAILED`。
- `/api/audit`：取最新事件 `id=11, ts=2026-12-21T17:36:43.605Z`。`[ts,ts]` 含该 id（返回 1 条）；±1ms 三窗口含边界且全部在窗内；`ts±1ms` 单毫秒窗口不含（`after_n=0, before_n=0`）；单边 from/to 含且方向正确；未来/久远空；`limit=2` 首页 id 序列 = 全量 ids[:2] 且带 `nextCursor`，cursor 次页 = ids[2:4]；非法 `to=not-a-time` → 422 `VALIDATION_FAILED`。
- 证据：`B_D04 logs …` / `B_D04 audit …` 共 14 项 PASS；`OBS["D04_logs_ts"]`、`OBS["D04_audit_ts"]`、`OBS["D04_audit_id"]`。

### 5.7 D05 `metricsIntervalSeconds` 1↔3 热生效 + 周期步进 + disable/enable 计数保留

Run B（`/api/metrics/snapshot` 实测；`OBS["D05"]`）：

| 步骤 | 实测 | 判定 |
|---|---|---|
| PATCH `metricsIntervalSeconds=1` → values/effective=1；snapshot `enabled=true, intervalSeconds=1` | **0.06s**（≤2s） | PASS |
| 1s 节奏：3 个不同 `ts`（1797874605→1797874606→1797874607），步长 `[1,1]`（1..2s） | PASS | PASS |
| PATCH 1→3 → snapshot `intervalSeconds=3` | **0.061s**（≤2s） | PASS |
| 1→3 后下一 tick（`ts` 前进） | **2.987s**（2.4–4.6s 窗口；tick 后 `intervalSeconds=3`） | PASS |
| PATCH 3→1 → snapshot `intervalSeconds=1` | **0.032s**（≤2s） | PASS |
| 3→1 后下一 tick | **0.982s**（0.5–2.5s 窗口） | PASS |
| 真实代理流量计入 `totals.http.requests`（3 次 `/ok` + 前序，共 4） | 4 | PASS |
| PATCH `metricsEnabled=false` → 精简 `{enabled:false, ts}` | **0.010s** | PASS |
| PATCH `metricsEnabled=true` → 完整形态、`intervalSeconds=1`、`totals.http.requests` 仍为 4（disable 前 4 → re-enable 后 4，未重置） | **0.009s** | PASS |

### 5.8 QA-PROXY-01 请求级 AUTH_OK 热字段（既有客户端自动重连 ≤2s 取新值；非触发字段不断连）

Run C：实例 `t137-c-hot`（`targetScheme=https` 自签目标、`targetTlsInsecure=false`、`maxRequestBodyBytes=1024`、`targetConnectTimeoutMs=1000`、`targetResponseHeaderTimeoutMs=5000`、`compressionLevel=12`、`heartbeatIntervalSeconds=30`、`maxConcurrentRequests=1024`、`ipWhitelist=[]`），2 个既有真实 release client 进程（`c-hot-a`/`c-hot-b`，同一 token）。`since0=2026-12-21T17:37:02.652Z`。

| 触发 PATCH（运行中） | PATCH 后即时 connected / 双客户端重连耗时 | 同客户端随后行为 | 审计 / 断连日志 |
|---|---|---|---|
| `targetTlsInsecure: false→true` | 0 → **1.190s** 双客户端重连 | 同客户端 `/ok` → **200 `SELF-SIGNED-OK-0123456789`**（补齐：变更前严格自签目标为 **502 BAD_GATEWAY** 且 2 客户端保持在线） | 1×`instance.update changedFields=['targetTlsInsecure']`；1×close_all_clients 日志 |
| `targetResponseHeaderTimeoutMs: 5000→300` | 0 → **1.276s** | 同客户端 `/hang-headers` → **504 GATEWAY_TIMEOUT，0.355s**（0.2–2.0s；旧快照为 5s） | 1×update `['targetResponseHeaderTimeoutMs']`；1×close 日志 |
| `maxRequestBodyBytes: 1024→4096` | 0 → **1.201s** | 同客户端 POST `/echo` 3000B → **200 `{"len":3000}`** | 1×update `['maxRequestBodyBytes']`；1×close 日志 |
| `maxRequestBodyBytes: 4096→1024` | 0 → **1.119s** | 同客户端 POST `/echo` 1025B → **413 `PAYLOAD_TOO_LARGE`** | 1×update `['maxRequestBodyBytes']`；1×close 日志 |
| `targetConnectTimeoutMs: 1000→1500` + `compressionLevel: 16`（混合） | 0 → **1.147s** | 同客户端 `/ok` → **200** | 1×update `['compressionLevel','targetConnectTimeoutMs']`；1×close 日志 |

- 重连耗时均 ≤2.2s 容差（任务口径 ≤2s 容忍客户端既有 1s 首等退避；实测 1.119–1.276s）；PATCH 返回时 `tunnelToken`/`status.state=running`/`status.since=since0`/`desiredState=running` 均不变；`state/since` 最终不变；**0 条** `instance.token.rotate` 审计（请求级热字段不产生 rotate）；`close_all_clients` 日志 base=3 → 8（5 次触发各恰 +1）。
- **不断连负例**（既有客户端保持 2 连接、5 次采样 0.06s 间隔全为 2、无 close 日志、客户端进程存活、1×`instance.update` 正确 changedFields）：`compressionLevel=15`、`heartbeatIntervalSeconds=20`、`ipWhitelist=['127.0.0.1']`、`maxConcurrentRequests=512`、`name='t137-c-hot-renamed'`；**no-op** PATCH `{"targetTlsInsecure":true}`（值已 true）：不改变、不断连、**无审计**、无 close 日志、`/ok` 仍 200。
- 最终不变量：state running、since=since0、desired running、token 不变、connectedClients=2、两客户端进程存活；审计 `instance.update=10`（5 触发 + 5 负例，no-op 0）、`instance.token.rotate=0`；close 日志恰 5 次新增。

### 5.9 QA-PROXY-02 错误分类（https→静默明文 / TCP 拒绝 / TCP 黑洞 / 响应头超时）

| 场景（Run C） | 实测 | 判定 |
|---|---|---|
| **HTTPS 目标 → 只 accept/读 ClientHello 不回复的明文端口**，`targetConnectTimeoutMs=1000` | `/plaintext-probe?x=1` → **502 `BAD_GATEWAY`（非 504）**，耗时 **1.035s**（0.8–4.0s）；静默目标 `accepts=1, bytes=298(TLS ClientHello), http_requests=0`（零 HTTP）；实例仍 running、connectedClients=1、客户端存活 | **PASS** |
| TCP 拒绝（bind 未 listen 端口，`targetConnectTimeoutMs=8000`） | → **502 `BAD_GATEWAY`**，**2.066s**（<6s，未拖到大预算） | **PASS** |
| TCP 黑洞 `192.0.2.1:81`（TEST-NET-1），`targetConnectTimeoutMs=500` | → **504 `GATEWAY_TIMEOUT`**，**0.564s**（0.3–3.0s）；**非**“OS 立即 unreachable 502”条件项（本机真实走超时 504）；客户端仍存活 | **PASS** |
| 响应头超时 300ms（见 §5.8 触发 2） | `/hang-headers` → **504 `GATEWAY_TIMEOUT`**，**0.355s**（新设置生效，非旧 5000ms） | **PASS** |

证据：`OBS["QA_PROXY_02_https_to_plaintext"]={status:502,code:BAD_GATEWAY,elapsed_s:1.035,target:{accepts:1,bytes:298,http_requests:0}}`、`OBS["QA_PROXY_02_refused"]={502,BAD_GATEWAY,2.066}`、`OBS["QA_PROXY_02_tcp_blackhole"]={504,GATEWAY_TIMEOUT,0.564,condition:null}`。

### 5.10 关键整机回归（真实 release）

| 子项 | 实测 | 判定 |
|---|---|---|
| 管理员登录（默认 admin / 口令；真实 HTTPS 自签校验）+ CSRF | 登录 200（Set-Cookie `HttpOnly; Secure; SameSite=Strict`；返回 csrfToken）；认证但缺 CSRF → 403；错 CSRF / 支持方法校验：DELETE config → 405 JSON + `Allow: GET,HEAD,PATCH`；未认证 GET config/DELETE config/未知 API → 401（无 Allow）；认证后未知 API → 404 JSON；公共 POST /api/health → 405 + `Allow: GET,HEAD` | **PASS** |
| 静态页面（8 路由）逐字节等于 `web/out/*.html`、`text/html`、安全头（`X-Content-Type-Options: nosniff`、`X-Frame-Options: DENY`、`Referrer-Policy: no-referrer`）、无 `Access-Control-*` | `/`、`/login`、`/instances`、`/config`、`/metrics`、`/logs`、`/audit`、`/bans` 全部 200 且逐字节一致；`/api/health`（带 Origin: https://evil.example）无 CORS 头 200；OPTIONS 预检非 200 且无 CORS | **PASS** |
| RSC/静态资源抽检 | `/instances/__next.!KGFwcCk.instances.__PAGE__.txt` 200 逐字节等于对应 out 文件；缺失 RSC → 404 非 SPA；`/instances/__next._tree.txt` 200 逐字节；首个 `_next/static/chunks/*.js` 200 逐字节、`javascript` MIME、`Cache-Control: public, max-age=31536000, immutable`；HEAD `/` 200 空体 | **PASS** |
| 实例创建/启动/真实 client 连接 | 201 → start 200 running → 真实 release client（`--tls-ca` 校验自签证书）连接 connectedClients=1 → 经隧道代理 `/ok` 200；stop 200 stopped/connectedClients=0；delete 204 | **PASS** |
| 真实 IPv4 `127.0.0.1` + IPv6 `::1` HTTPS 转发 | `ipWhitelist=[]` 热改（不断连）：`https://127.0.0.1:<proxy>/ok` → **200**（0.044s）；`https://[::1]:<proxy>/ok` → **200**（0.019s）；access 日志含 `client_ip=::1, status=200, blocked=false`（IPv6 来源可见） | **PASS** |
| 令牌轮换（整机） | `POST /token/rotate` → 200 新 token（≠旧）；两个既有真实客户端均退出、connectedClients→0，总耗时 **1.084s**（≤2.2s）；实例保持 running、since 不变；旧 token 新客户端 exit≠0（0.02s 被拒）；新 token 客户端连接后 IPv4+IPv6 代理请求再次均 200；`tunnel client disconnected … reason="closed by server"` | **PASS** |
| 真实 OS 信号优雅关闭（Run A；2 实例 desired running + 在途请求） | 关前 `instances.json`：`t137-a-main`、`t137-a-two` 均 `desiredState=running`，两实例各 connectedClients=1（`a-new` 用轮换后 token；`a-two`）；在途 `/slow?ms=1500` 已到目标后发送真实 **CTRL_C_EVENT**（helper 输出 `GENERATE_CTRL_C ok=True err=0 target_pid=10776`）：**exit 0，总耗时 1.613s**（≤15s 预算）；在途请求 **200 体 `T137-TARGET-OK:GET:/slow`**（1.511s 完成）；`instances.json` 两实例均 `desiredState=stopped`；`audit.jsonl` 新增两条 `instance.stop success`（两实例 target 均覆盖）；端口释放：admin=`true`、main proxy/tunnel=`true`、two proxy/tunnel=`true`（5/5 可再 bind）；进程已退出无残留；`httpx-server 已关闭` 三字段组齐全（stdout+server.log），`收到退出信号，开始优雅关闭` 与 `实例并行关闭阶段完成` 落盘/落 stdout；客户端随后清理。另 Run C 收尾真实 CTRL_C_EVENT 同样 exit 0（0.652s） | **PASS** |
| 客户端断连后实例不退出/等待新客户端 | 客户端被终止 → connectedClients→0，实例仍 running；新真实客户端以有效 token 连入恢复 connectedClients=1 并代理 200；多次 start/stop 幂等 | **PASS** |
| 持久化 | 运行中外部修改/删除 `bans.json` 热加载见 §5.3；`instances.json` 关前 desired running、关后 desired stopped（§2/§5.10）；rotate 后新 token 可启动新客户端、旧 token 拒绝（§5.4/§5.10） | **PASS** |

---

## 6. 清理、残留与边界说明

- **进程**：门禁与 E2E 全流程后 `Get-Process` 查 `httpx-server|httpx-client|cargo|rustc` 均为空（无残留）；E2E harness 每个 run 结束 kill 本 run 客户端、关闭 target/静默/拒连/黑洞测试监听并 `stop_server`；Run A 主服务经真实 CTRL_C_EVENT 优雅退出，Run B/C 收尾同样 CTRL_C_EVENT exit 0。
- **临时目录**：E2E `tmp/` 数据目录（A/B/C 的 data-dir、bans、audit、logs）在 **全检查通过后由 harness 删除**（`tmp exists: False`）；`frozen-bin/` 与 `e2e-logs/` 保留作证据；官方 smoke 的 `%TEMP%\httpx-smoke-*` 本次自动清理，`%TEMP%` 的 2 个 13:02 旧目录非本次创建未动；没有其它临时脚本残留（验证用一次性探针均即时删除）。
- **未改对象**：`crates/**`、`tests/**`、`web/**`、`scripts/**`、根 `Cargo.toml`/`Cargo.lock`/`README.md`/`rust-toolchain.toml`、`docs/requirements.md`、`api-contract.md`、`protocol.md`、`architecture.md`、`config.md`、`test-plan.md`、`target/**`（release 两二进制哈希/mtime 未变）、`origin/**`（只读，HEAD `d64ae14…` clean）。TSE 仅写 `docs/reviews/**`。
- **Git 工作区**：初始 4 项既有未提交（`crates/httpx-metrics/tests/service_contract.rs`、`docs/reviews/review-log.md`、两份 SE 评审 md）为 t134/t135 定稿状态，TSE 未改；新增 `docs/reviews/evidence/t137-final-rc/` 与本记录；`review-log.md` 仅追加 1 行（t137）。
- **范围边界（未重跑项，有依据）**：
  - QA Python 全量真机套件（`tests/e2e/**` 18k+ artifacts 历史套件）、正式 Java 对比重跑、Docker 实跑 **不属 t137 范围**（合同：本任务为新最终 RC 的 TSE 签 2；这些由 PM 在签署后启动 QA 全量复测/Java 重跑/Docker 实跑）。TSE 的 Rust 全量 `test --workspace` 已覆盖全部 355 项（含 QA 回归 Rust 侧：`qa_auth_d03_d04_d05`、`qa_f122_structured_fields`、`qa_f122_shutdown_fields`、`qa_proxy_hot_reconnect`、`wp11_e2e` 等）。
  - `target/debug` 下官方 `smoke.ps1` 运行的是 debug 二进制（脚本硬编码；未改脚本）；release 覆盖由本记录 §4/§5 独立 E2E 提供（真实 `target/release` 副本）。
  - 未做故障注入（如强制磁盘写失败以触发 stop/start 的 persist 失败日志）；本次对 API 可达的 create/update/delete/start/stop 失败路径（含 `stop` 的 NOT_FOUND、`start` 的 PORT_IN_USE）均已实测并三通道核对。
  - 未复跑 SE 的 85 次稳定性循环（属 F-133-01 已关闭的 SE 复审证据）；本轮单次全量 `test --workspace` 355/0/0 通过，并已在 §3 如实记录。
- **透明异常说明**：无产品失败/无瞬时失败。唯一“异常”是 TSE harness 自身口径迭代（见 §4 末尾），均已在最终一次运行前修正，非产品缺陷、非源码/契约变更。

---

## 7. 证据索引

证据根：`docs/reviews/evidence/t137-final-rc/`（**61 文件，17,795,132 B**；逐文件 SHA-256+size 清单 `evidence-sha256.txt` **6,018 B / SHA-256 `ee81333c95d2d8dfb96d437ff98c09d643dfddd428ba539e4141b3c0b850995d`**；清单不含自身；`__pycache__` 已删；含 §8 的写文档后快照 3 文件）。本记录、review-log 追加行不在证据目录/manifest 内。

| 类别 | 文件 | 说明 |
|---|---|---|
| 结果/日志 | `t137-e2e-results.json`（78,432B）、`t137-e2e-summary.txt`、`t137-e2e-run.log`（53,712B）、`t137-e2e-console.log` | 343 checks（name/ok/detail）与 `observations`（frozen_bins、runs、D02/D03/D04/D05、QA-PROXY-01/02、whole_*、shutdown、debug_counts 等） |
| Harness | `t137_e2e.py`（124,581B）、`send_ctrl_c.py`（985B，t111 同源 helper 副本）、`t137_snapshot.py`、`t137_snapshot_compare.py`、`t137_run.ps1` | 仅证据目录内脚本；不属产品代码/测试 |
| 快照 | `snapshot-initial.json`（198,597B）/.txt（137,625B）、`snapshot-after-gates.*`、`snapshot-after-e2e.*`、`snapshot-after-docs.*`、`snapshot-compare-after-gates.txt`、`snapshot-compare-after-e2e.txt`、`snapshot-compare-after-docs.txt` | 802 文件全量 SHA-256/size/mtime + 组 aggregate + release/debug 身份 + git/origin；后 3 文件为写文档后复核 |
| 门禁 | `gates-results.txt`、`logs/test-workspace.out.log/.err.log`、`logs/build-release-locked.*`、`logs/smoke-ps1.*`、`logs/verify-ps1.*`、`logs/doc-workspace.*` | 原始 stdout/stderr、exit code、耗时（5 步） |
| E2E 原始日志 | `e2e-logs/A-server.out.log`、`A-server.err.log`、`A-server.jsonl`、`A-audit.jsonl`、`A-client-*.log`；B、C 同构（共 28 文件） | A：13,989B stdout / 19,410B JSONL / 7,112B audit；B：6,902 / 9,860 / 3,662；C：21,890 / 31,376 / 5,733；三 run `-server.err.log` 均 0B |
| 冻结二进制副本 | `frozen-bin/httpx-server.exe`（10,036,736B）、`frozen-bin/httpx-client.exe`（5,802,496B） | 哈希=2.1 身份；E2E 实际运行对象 |
| Manifest | `evidence-sha256.txt` | 61 文件逐项 SHA-256 + size + relpath（6,018B；`ee81333c…`） |

---

## 8. 写文档后复核（追加式）

- 本记录（已写入）与 `review-log.md` 追加行在证据定稿后复核（写本记录后已运行 `t137_snapshot.py snapshot-after-docs` + `t137_snapshot_compare.py snapshot-initial.json snapshot-after-docs.json`）：`initial_captured=2026-12-22T01:14:47.893+08:00` → `later_captured=2026-12-22T01:40:39.132+08:00`；`files_compared=802 later=802`；**changed=[]、missing=[]、added=[]、mtimeChanged=[]**；7 个分组+合计（8 行）aggregate 全等（crates `d27d8eaa…`、root `ece77595…`、scripts `b9a741c4…`、web_src_config `9d9d37b0…`、tests_src `6ae3ea8d…`、web_out `d6ca7513…`、all `b6e0ea93…`）；release server/client 哈希、size、mtime 与 2.1 完全一致；git HEAD `4168bff7…` 不变；origin `d64ae14…` clean=True。证据：`snapshot-after-docs.json/.txt`、`snapshot-compare-after-docs.txt`。
- 本记录与 `review-log.md`（仅追加 1 行）均不在 802 文件冻结集合内，也不在 `evidence-sha256.txt`（只覆盖 evidence 目录 61 文件）；因此写文档不会改变冻结对象与证据 manifest。证据目录在 manifest 生成后未再修改（复核：61 文件/17,795,132B 与 manifest 6,018B/`ee81333c…` 一致）。

## 9. TSE 签 2 结论

**TSE 签 2：`passed`**（WP-11 修复后新最终 RC 候选；无未关闭 blocker/high/medium findings，0 findings）。

- 冻结对象：release server `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`（10,036,736B，2026-12-22T01:05:31.305+08:00）+ release client `1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed`（5,802,496B，2026-12-22T01:05:19.509+08:00）+ 802 文件源码/资源快照 aggregate `b6e0ea93200a07f71082ce18d08201cf7fee76f0fd2710f40e22cf56fe0114e2`；`web/out` 65 文件/1,087,962B/`d6ca7513…`；git HEAD `4168bff7…`；origin `d64ae14…` clean。
- 门禁：`test --workspace` 355 passed/0 failed/0 ignored（147.39s）；`build --release --locked` no-op（1.03s，哈希不变）；`smoke.ps1` exit0（4.06s，SMOKE OK，debug 口径已说明）；`verify.ps1` exit0（238.27s）；`doc --workspace --no-deps` exit0（32.33s）；0 告警/0 残留。
- 真实 release E2E：**343/343 PASS**（50.3s；A/B/C 三个全新 data-dir 的真实 server/HTTPS/client 运行）；D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02 与整机回归（IPv4+IPv6、令牌轮换、真实 CTRL_C_EVENT 优雅关闭 1.613s/在途 200/端口释放/审计落盘）全部通过。

**后续（不代签）**：本记录仅完成 TSE 签 2。请 PM 据此签署新最终 RC 并启动 QA 全量复测、正式 Java 对比重跑、Docker 实跑与最终三签终验；SE 评审/PM 最终签署/最终验收均未由 TSE 代签。

---

## 10. PM 最终签署（签 3）— 修复后新最终 RC

- **PM 独立只读复核（2026-12-22T01:43–01:51 +08:00）**：独立重算 `target/release/httpx-server.exe` **10,036,736B / 2026-12-22 01:05:31 / SHA-256 `6578fa3a5b28d54ec453a9ad55ec19b6c490921c53fdb20cb1c2fd99b80e6881`**、`target/release/httpx-client.exe` **5,802,496B / 01:05:19 / `1dd2ce4a66fa713054a2dcf250ffe60d14e621536bcf6188e05192a3bcb1a4ed`**，与 t136 报告、t137 四份快照的 release 对象、frozen-bin 副本及 SE t140 复核一致，已替换旧 `c280…`/`7a05…`；根 `Cargo.toml` 4,214B/`e9e5cf77…`、`Cargo.lock` 56,651B/`533503b7…`、`README.md` 42,956B/`16b6ac66…` 未变；`origin` HEAD `d64ae14ab4fcba4422797012d37c149a50881614`、`status --porcelain` 0 行。
- **文档/证据复核**：TSE verification `docs/reviews/wp11-server-final-rc-tse-verification.md` 51,588B/`c849e8a0d36f0bbb8e7106fe0f417ca5cd603253ec601703b7cc13486b3fe1ae`；SE 最终复核 `docs/reviews/wp11-server-final-rc-se-review.md` 31,749B/`d1e91fabeebe307c742c33f49d4ad72ea92ef1011480ccb63973acbd146f9310`；PM 按 `docs/reviews/evidence/t137-final-rc/evidence-sha256.txt` 独立核验 **61/61 文件 SHA-256+size 一致（bad=0/missing=0）**（目录另含 manifest 自身）；按 t137 §8 与 SE t140 复核，冻结 802 文件源码/资源快照 56,196,514B、aggregate `b6e0ea93200a07f71082ce18d08201cf7fee76f0fd2710f40e22cf56fe0114e2`（含 `crates/**` 96 文件、`web/out` 65 文件/1,087,962B/aggregate `d6ca7513…`、测试源码 573 文件等）在写文档后无漂移，SE 已逐文件复核当前树 802/802 一致、crates 96/96 对 t134 快照一致（无未评审产品/测试变更）。
- **三签汇总**：SE 修复评审：t127 `pass`（QA-PROXY-01/02、t125 文档 CR、t126 QA 测试）、t129/t135 产品 D03/D04/D05 复核通过并关闭 F-133-01→F-129-01→t129、t131 `pass`（F-122-01 日志字段）；历史 t122 `pass` 已关闭 F-120-01/02/D02，D01 主体及后续修复经多次复核；**SE 最终复核 t140 `pass`（签 1，同意签署新最终 RC）**。TSE t137 `passed`（签 2；0 findings；全量 `test --workspace` 355 passed/0 failed/0 ignored，`build --release --locked` no-op 哈希不变，官方 `smoke.ps1` exit0（debug 口径）、release 副本 smoke exit0、`verify.ps1` exit0、doc exit0；独立真实 release E2E **343/343 PASS**，含 D01–D05、F-120-01/02、F-122-01、QA-PROXY-01/02、IPv4+IPv6、令牌轮换、真实 `CTRL_C_EVENT` 优雅关闭 1.613s/在途 200/端口释放/审计落盘）。→ **PM `approved`（签 3，2026-12-22 01:52 +08:00）；WP-11 修复后新最终 RC 三签齐全，最终 RC 冻结**：`httpx-server.exe` `6578fa3a…`（10,036,736B）+ `httpx-client.exe` `1dd2ce4a…`（5,802,496B）+ 802 文件快照 `b6e0ea93…` + `web/out` `d6ca7513…`。
- **接受的范围与观察（不阻断）**：接受 TSE §6 边界（单机 Windows 11 功能验证、官方 `smoke.ps1` 硬编码 debug 但 release 由 t136 release 副本 smoke 与 t137 frozen-bin E2E 覆盖、E2E harness 自修 4 处口径均非产品变更、故障注入仅覆盖 API 可达失败路径、小时级保留清理等仍以原 t111/SE 记录边界为准）。SE t140 的 R-01 low 文书观察：TSE §2.1“参考（仅记录）”的 debug server 行值因 `smoke.ps1` 重建 debug 而变（现盘 `1c5e712e…`/16,801,792B/22:52:46），debug 非冻结对象，快照对象为 release+源码；PM 签署以 release 身份与 t137 四份快照/当前树校验为准，不因此改写 TSE 历史结论，仍建议 TSE 后续勘误该参考行。R-02/R-03/R-04 为已披露的范围说明。
- **与项目最终验收的边界**：本签署确认 WP-11 修复后新最终 RC 的三签与冻结，**不等于项目最终验收通过**。后续仍必须完成：QA-AUTH（非 UI 144 例/静态元 8/Playwright 41）与 QA-PROXY（129 方法/58 TC + 性能基线）在新最终 RC 上的全量复测并确认旧失败全部清零、正式 Java 差分 E2E 在新最终 RC 上重跑并出正式报告且无 REGRESSION/NOT_RUN/BLOCKED、Docker 隔离网段真实实跑、TSE 汇总验收报告与 SE/TSE/PM 最终三签终验；任何后续修复/配置变化须重新受控记录。
- PM 仅更新本验证记录（header PM sign note 与 §10）及 `review-log.md` 索引；未改实现、测试、脚本、配置、审查证据、release 或 origin。历史 t111/t119/t127/t129/t131/t135/t137 等记录与旧 RC 历史保留不改写。

*TSE 独立最终验证（签 2）— 修复后新最终 RC 候选；`test --workspace` 355 passed、官方 smoke/verify/doc exit0、独立真实 release E2E 343/343 PASS，无 findings。SE 最终复核 t140 pass（签 1）。PM 最终签署（签 3）：approved（2026-12-22 01:52 +08:00），新最终 RC 三签齐全并冻结（release server `6578fa3a…` + client `1dd2ce4a…` + 802 文件快照 `b6e0ea93…` + web/out `d6ca7513…`）；项目最终验收仍待 QA 全量复测、正式 Java 对比重跑、Docker 实跑与最终三签终验。*
