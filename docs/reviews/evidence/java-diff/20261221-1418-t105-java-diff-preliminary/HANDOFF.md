# WP-TSE-JAVADIFF 阶段 B 预跑交接（PRELIMINARY / NOT_FINAL）

- Run ID：`20261221-1418-t105-java-diff-preliminary`
- 任务：`t105`（TSE，attempt 1）；日期：2026-12-21 14:17:35–14:25:10（Asia/Shanghai）；运行耗时 455.6s
- 属性：**预跑 / PRELIMINARY / NOT_FINAL**；`preliminary=true, notFinal=true, finalGateStatus=PRELIMINARY_NOT_FINAL`。**不是 R-161 最终实跑通过/最终门禁/最终验收**；正式结果须待 WP-11 最终签收构建/最终 RC 后由阶段 C 重跑 45 例并出正式报告；本任务未改 `docs/reports/java-diff-e2e-report.md`、未签 R-161/最终门禁。
- 退出码：**1**（按既有规则：有 3 个 REGRESSION；见 §3，均为 **echo raw `body_sha256` 矩阵/harness 口径问题**，非 Rust 产品回归，已单独上报 PM/SE 等待裁定，未放宽规则/未改矩阵/未 normalization 掩盖）。

## 1. 预跑统计（45/45 实际执行；9 类别全覆盖；NOT_RUN=0，BLOCKED(ENV)=0）

| 状态 | 数量 |
|---|---:|
| CONSISTENT | **31** |
| INTENTIONAL_DIFFERENCE | **11** |
| REGRESSION | **3** |
| NOT_RUN | 0 |
| BLOCKED(ENV) | 0 |

按类别：

| category | CONSISTENT | INTENTIONAL_DIFFERENCE | REGRESSION | 备注 |
|---|---:|---:|---:|---|
| methods | 4 | 1 | 1 | JD-M-06 TRACE（旧 Java 实测 **200 转发** vs Rust 405，`OLD_METHOD_REJECTION`）；JD-M-02 REGRESSION 为 echo raw body_sha（见 §3） |
| path | 5 | 0 | 0 | 含 `%2F`、dot/`..`/`//`、`%20`/`+`、保留字符与查询；全部一致 |
| status | 5 | 0 | 0 | 201/204/404/500/302 一致 |
| headers | 6 | 1 | 0 | JD-H-04 hop-by-hop（旧保留 `X-Remove`）→ `OLD_HEADER_POLICY`；重复头/Set-Cookie/Host 重建/大小写均一致 |
| bodies | 5 | 0 | 2 | 8MiB 响应一致；gzip 原始+解压语义一致；JD-B-02、JD-B-05 REGRESSION 为 echo raw body_sha（见 §3） |
| sse | 4 | 1 | 0 | JD-SSE-01/02/04/05 一致；JD-SSE-03 → `OLD_SSE_ABORT_SEMANTICS` |
| concurrency | 2 | 0 | 0 | 12 并发 /ok 一致；8 并发不同 `/slow`（distinct_body_count=8）一致 |
| target-errors | 0 | 5 | 0 | 全部 `OLD_ERROR_MAPPING_500`（旧 500 或超时返回 200 vs Rust 502/504） |
| multi-client | 0 | 3 | 0 | `NEW_MULTI_CLIENT` ×1；`NEW_DISCONNECT_WAIT` ×2 |

所有 45 例均有双侧观察/分级；完整逐例表见 `java-diff-report.md`/`java-diff-results.json`。

## 2. 版本/固定副本/隔离（结果 JSON metadata 为准）

- **Rust 固定副本（本次实际使用；从 `target\release` 在 run 开始时复制并逐字节校验）**：
  - `httpx-server.exe`：**9,869,312 B**，source mtime `2026-12-21T14:07:21+08:00`，sha256 `2cda9461ab2cda57cb1fae6e4a7d568779875150bf6201a605f238e2b6ed8246`
  - `httpx-client.exe`：**5,801,984 B**，source mtime `2026-12-21T13:10:34+08:00`，sha256 `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`
  - **注意**：t102 并行返修期间 release 二进制曾变化——预跑前探活时见 server `01342cd5…`（9,671,680 B），预跑开始复制时已是 `2cda9461…`（9,869,312 B）；本次预跑全程使用固定副本 `2cda9461…`，与当时源文件 hash 一致（`rustBinaries.*.source_sha256 == pinned_sha256`）；该构建仍属 t102 过程中的预跑对象，**不是 WP-11 最终签收构建**。
- `web/out` 固定副本：65 files / 1,087,962 B / aggregateSha256 `d6ca75130e5c0483536f9a553134d442b2fce3007f7bad650983a3156f1c1b7f`（已复制到 artifacts `web-out/`，传给 Rust server `--static-dir`）。
- Java 基线（阶段 A 产物复用，未重建）：`docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/baseline`：`http-proxy.jar` 21,157,627 B/`9fc33d83a141a72844c8e9bc7b7ff15180679c401a6f5808dc4c5ffb859c085a`；`keystore.jks` 2,248 B/`d9431cef…`；`ip-whitelist.txt` 空；`compression-level.txt` `level=3\n`；源 commit = origin HEAD `d64ae14ab4fcba4422797012d37c149a50881614`。
- 环境：Windows 11（Python 3.13.15）；Java/javac Oracle GraalVM 21.0.8；Gradle 9.0.0；Node v24.13.0；Rust 工具链记录 rustc/cargo 1.100.1；`--execute` 运行使用固定副本，Rust server 每个 case 独立 dataDir/动态 admin+proxy+tunnel 端口，Java 每个 case 独立临时 cwd（复制 A baseline 四件套）；两栈共用同一进程内 `MockTarget`（`tests/fixtures/mock_target.py`，127.0.0.1 动态端口）。
- **origin 隔离**：运行前/后 `origin` HEAD `d64ae14…`、`git status --porcelain`/`diff --stat` 空、`origin_guard.py` before/after 均 exit 0 `CLEAN`（结果 JSON `metadata.origin*`、`origin-guard-{before,after}.json`；`origin-before.txt`/`origin-after.txt`）；未写 origin；未改生产代码/`web`/契约/报告模板/其它 docs。
- **清理**：每 case 自启动 Java server/client（含 multi-client 额外 client）与 Rust server/client 均由自有 PID `taskkill /T /F` 结束；`cleanupRecords` 共 186 条均 rc=0；结束时 `tasklist` 相关镜像为空、`own_pids_terminated` check PASS；`work/` 下 `java-work`、`rust-data` 已删除；`tests/artifacts/<run-id>/java-diff/` 保留固定副本（rust-bin/web-out ~16MB）、cases 日志/观察、结果与 transcript（总 ~17.7MB）；证据轻量归档（~1MB）在 `docs/reviews/evidence/java-diff/<run-id>/`。

## 3. REGRESSION ×3（必须 PM/SE 裁定；均为矩阵/harness 口径，不是 Rust 产品回归）

| case | 实测差异 | Java | Rust | rust_expect / echo 字段 |
|---|---|---|---|---|
| `JD-M-02` POST `/echo?case=jd-m-02` 带 15B 体 | 仅 raw `body_sha256` 不同 | 200，echo_method=POST，echo_body_len=15，echo_body_sha256 一致 | 200，echo_method=POST，echo_body_len=15，echo_body_sha256 一致 | 全部 rust_expect 满足、无 rust_violations；差异维度仅 `body_sha256` |
| `JD-B-02` POST `/echo?case=jd-b-03` 空体 | 仅 raw `body_sha256` 不同 | 200，POST，echo_body_len=0，echo_body_sha256=`e3b0c4…`（空体） | 200，POST，echo_body_len=0，echo_body_sha256=`e3b0c4…` | 同上 |
| `JD-B-05` POST `/echo?case=jd-b-05` 8MiB 体 | 仅 raw `body_sha256` 不同 | 200，echo_body_len=8388608，echo_body_sha256 一致 | 200，echo_body_len=8388608，echo_body_sha256 一致 | 同上；大请求/回显哈希一致 |

- **根因**：`/echo` 的响应体是目标 `TargetState.record_request()` 的 JSON 回显（`method/rawTarget/path/headers/bodyLen/bodySha256/host/acceptEncoding/tsMono`）。① `tsMono` 是每次请求的单调时钟纳秒，必然不同；② `headers` 记录到达目标的全部请求头——旧 Java Client（Java HttpClient）额外加 `Connection: Upgrade, HTTP2-Settings`、`HTTP2-Settings`、`User-Agent: Java-http-client/21.0.8`、`Accept-encoding` 等，Rust client 仅转发原始请求头（`host/content-length/...`），故回显 JSON 的原始字节与长度必然不同（如 JD-M-02 Java body_len=463、Rust 293）。但语义比较字段 `echo_method`/`echo_body_len`/`echo_body_sha256` 及 `status` 全部一致且满足 `rust_expect`；请求体哈希（`echo_body_sha256`）明确一致（8MiB 亦然）。
- **矩阵问题**：这三例的 `compare` 同时包含 `body_sha256`（raw echo JSON 哈希）与 `echo_body_sha256`（请求体哈希）；`body_sha256` 对回显 JSON 而言不是稳定语义量。按既有 JD-03，未列入差异一律 `REGRESSION`，因此预跑如实计 3 REGRESSION、exit=1；**TSE 未改矩阵 compare/未加允许差异/未用 normalization 掩盖**。
- **建议（待 PM/SE 书面裁定，阶段 B 不自行采用）**：将 echo 类用例的 `body_sha256` 从 compare 移除（保留语义化的 `echo_method`/`echo_body_len`/`echo_body_sha256`/`echo_host_matches_target` 等），或明确对 echo JSON 规范化后计算语义哈希，或书面追加允许差异码；并在阶段 C 前同步矩阵/test-plan/报告口径。若维持现状，预跑结果为 3 REGRESSION，不能作为最终门禁通过。
- 证据：`cases/JD-M-02/`、`cases/JD-B-02/`、`cases/JD-B-05/` 的 `*-java.json`/`*-rust.json` 原始观察 + 四份日志；`java-diff-results.json` 中 `observed.{java,rust}.raw.body_preview` 可直接看到 `tsMono`/headers 差异。

## 4. 其余 42 例结果（摘要）

- **CONSISTENT 31**：methods 4（GET/POST/PUT/HEAD 正常及 DELETE? 见逐例；实际 JD-M-01/03/04/05 consistent，JD-M-02 为上述 raw echo）；path 5（JD-P-01…05 全部 rawTarget 一致，含 `%2F` 保留、dot/`..`/`//`、`%20`、`+`、保留字符）；status 5（201/204/404/500/302 + Location/body）；headers 6（普通头、重复 X-Dup `["one","two"]`、重复 Set-Cookie `["a=1","b=2"]`、Host 重建、混合大小写头名 X-MiXeD-Case=`VaLuE`、X-Resp/Content-Type）；bodies 5（空 200、404 文本体、8MiB 响应、gzip 原始字节+解压后语义等价、普通体）；sse 4（5 事件顺序/增量到达/正常结束；mixedcase 旧 Java 缓冲为 Content-Length + Rust 流式 chunked 但比较维度一致记 CONSISTENT，**仅记录 `incremental_delivery` 观察：旧 false / Rust true，未列入该例 compare**；infinite 3 chunks 后客户端 abort；零事件 clean end）；concurrency 2（12 并发 /ok；8 并发不同 /slow id，distinct_body_count=8）；其余 headers/path 见逐例。
- **INTENTIONAL_DIFFERENCE 11**（全部 Rust 满足 rust_expect、无 rust_violations）：
  - `JD-M-06` TRACE：旧 Java 实测仍转发 **200**（非“无响应”）；Rust **405 METHOD_NOT_ALLOWED** → `OLD_METHOD_REJECTION`。
  - `JD-H-04` hop-by-hop：旧 Java 透传 `X-remove:1`（`x_remove_present=true`）；Rust 过滤（false）保留 `x-keep=keep`，无 `connection` 头 → `OLD_HEADER_POLICY`。
  - `JD-SSE-03` /sse/abort：旧 Java `interrupted=false/clean_end=true`、events `["00","01"]`；Rust 200 chunked 流在 2 事件后无终止 chunk 提前 EOF → `interrupted=true`、`events_prefix_len=2` → `OLD_SSE_ABORT_SEMANTICS`（Rust 不伪造 502，流开始后按中断传播）。
  - `JD-ERR-01/02/03/05`：旧 Java 均 **500 空体**；Rust 分别 **502**（close-before-headers/malformed/connect refused/close-mid-body；JD-ERR-05 Rust 状态 502）→ `OLD_ERROR_MAPPING_500`。
  - `JD-ERR-04` timeout：旧 Java 无响应头超时，等待约 8.23s 后返回 **200**；Rust（实例 targetResponseHeaderTimeoutMs=1500）约 1.53s 返回 **504** → `OLD_ERROR_MAPPING_500`。
  - `JD-MULTI-01`：旧 Java 单隧道仅一个活动客户端（第二个 Java client 3s 内未完成握手；`concurrent_two_clients=false`，单客户端请求仍 200）；Rust 双客户端 `connectedClients=2`、两请求 200 → `NEW_MULTI_CLIENT`。
  - `JD-MULTI-02`：断连后旧 Java 请求无 HTTP 响应（connection closed before headers）、新客户端未能恢复（`after_disconnect_status=None, reconnect_recovers=false`）；Rust `connectedClients=0` 后请求 **503 NO_CLIENT_CONNECTED**，新客户端接入后 **200** → `NEW_DISCONNECT_WAIT`。
  - `JD-MULTI-03`：杀掉活动客户端后旧 Java 重连未恢复（false/false）；Rust 新客户端接管，`reconnect_recovers=true/proxy_recovers=true` → `NEW_DISCONNECT_WAIT`。
- **未发现 Rust 违反 rust_expect 或非预期行为（除上述矩阵口径 REGRESSION）；`JD-ERR-05` 实测 Rust=502 符合矩阵预期；`JD-H-02` 重复请求头经 classifier 修复后一致。** 预跑运行于 t102 返修期间 pinned 构建 `2cda9461…`；阶段 C 必须用最终 WP-11 签收构建重跑确认。

## 5. 驱动/工具变更（仅 tests/acceptance/**）

- 新增 `tests/acceptance/java_diff_runner.py`（真实双栈执行引擎）：JavaStack（复用 A baseline；临时 cwd；真实 `java -jar http-proxy.jar server/client`；origin-form HTTPS 请求）、RustStack（固定副本 release server/client、真实 admin HTTPS 登录/实例 create+start、真实 client `--tls-ca`、动态端口/dataDir）、共享 MockTarget、原始 HTTPS 请求（TLS、chunked/Content-Length、SSE 事件时间戳、abort、partial close）、每 case fresh stack、process/PID 清理、origin guard、固定哈希与 PRELIMINARY/NOT_FINAL 结果 JSON/报告/逐例日志证据。
- `tests/acceptance/java_diff_e2e.py`：保留 `--plan/--list-cases/--preflight/--self-test` 与 45 例编号/映射/207 checks（self-test 仍 `JAVA_DIFF_SKELETON_SELFTEST OK ... cases=45 checks=207 ...` exit 0）；新增 `--execute` 及 `--run-id/--out-dir/--rust-server-bin/--rust-client-bin/--web-out/--java-baseline-dir/--cases/--categories/--keep-workdir`；preflight 反映 executor 可用（execution_ready 表示环境就绪，不代表最终通过）；**修复 classifier 缺陷** `_expect_matches`：原对 list/tuple 期望执行 `actual in expected`（membership），导致 JD-H-02/03 之类列表期望（`["one","two"]`、`["a=1","b=2"]`）永不满足；改为 list/tuple 精确相等。这是修复既有 bug、未新增/放宽允许差异；self-test 207 仍通过。
- Driver 自检迭代（非产品问题）：默认不再添加 `Connection: close` 请求头（避免 Rust 正常响应被带 connection 头而误报 JD-H-04；请求合法时由响应 framing 结束）；SSE 200 流无终止 chunk 提前 EOF 标记 `interrupted=true/clean_end=false`（JD-SSE-03 语义正确）；多客户端 JavaStack 补 `client_proc`/stop_process 签名；旧 Java 额外 client 握手等待缩为 3s（旧版单活动隧道实测）。
- `tests/acceptance/README.md`：新增阶段 B 真实执行章节（用法/参数/证据/退出码/清理/已知限制/阶段 C 交接）；历史“骨架/t46/未实跑”描述保留为历史，由新章节标出更新。
- 其它 acceptance selftest/check_matrix/docker_e2e 行为：本次仅动 `java_diff_e2e.py` + 新增 helper + README；已复跑 `java_diff_e2e.py --self-test`（207 checks OK）、`--list-cases`（45 行）、`--preflight`（exit0 ready）；`tests.acceptance.selftest` 与 `check_matrix.py` 结果见预跑收尾记录（若另见 companion log）。

## 6. 阶段 C 重跑交接（待 WP-11 最终签收/最终 RC；不得用本次预跑替代）

1. 等 WP-11 完成返修并通过 SE 最终复核、TSE 最终冻结验证/最终签收（最终 RC）。记录目标 release 二进制与 `web/out` 的 SHA-256/时间；**不要复用本预跑 pinned `2cda9461…` 作为最终结果**。
2. 先解决 §3 矩阵口径（PM/SE 裁定 echo `body_sha256`）；同步 test-plan/requirements（如需要由 SE/PM 更新），矩阵规则不得由执行者临时放宽。
3. 在 `D:\proxy\new` 运行（示例）：
   ```powershell
   python tests\acceptance\java_diff_e2e.py --execute --run-id final-<date> `
     --rust-server-bin D:\proxy\new\target\release\httpx-server.exe `
     --rust-client-bin D:\proxy\new\target\release\httpx-client.exe `
     --web-out D:\proxy\new\web\out `
     --java-baseline-dir D:\proxy\new\docs\reviews\evidence\java-diff\20261221-1350-t104-java-baseline\baseline
   ```
   - 默认 `--out-dir` = `tests/artifacts/<run-id>/java-diff/`；`--cases`/`--categories` 可调试子集（子集未选记 NOT_RUN → exit 2，**不得当最终通过**）。
   - 退出码：0=无 REGRESSION 且无 NOT_RUN/BLOCKED（且仍标 PRELIMINARY/NOT_FINAL，除非阶段 C 流程）；1=有 REGRESSION；2=有 NOT_RUN/BLOCKED/环境阻塞。正式门禁要求 **0 REGRESSION、0 NOT_RUN/BLOCKED**。
   - 结果：`java-diff-results.json`（机器可读、每例双侧 facts/raw/证据路径）、`java-diff-report.md`（预跑/阶段 C 摘要，**不是 docs/reports 最终模板**）、`transcript.log`、`cases/<id>/<id>-{java,rust}.json` + 四份日志、`origin-guard-*.json`、`rust-bin/`、`web-out/`。把最终 run 的轻量证据归档到 `docs/reviews/evidence/java-diff/<final-run-id>/`（保留 artifacts 固定副本路径+SHA）；由 TSE 更新 `docs/reports/java-diff-e2e-report.md`（正式报告）并交 SE 复核差异/PM 最终门禁签署；本预跑目录/README 不自动变最终。
4. 清理：driver 自动删除 `work/java-work`、`work/rust-data` 并 taskkill 自有 PID；若用 `--keep-workdir` 须手工清理。保留 artifacts（~18MB）供审计；阶段 C 后可清理大固定副本并保留证据哈希。
5. 已知限制：Java 旧版只接受 origin-form 请求目标（A 发现；driver 已使用 origin-form）；旧 Java 多客户端/断连行为按真实实测记录；SSE infinite 以每 chunk 作为一个观察事件（不解析 `data:`，该例只比较 streaming/≥3 events）；raw echo `body_sha256` 矩阵问题见 §3；预跑固定副本为 t102 过程中的构建（非最终 RC）；未运行 `gradle test`/完整 `gradlew build`（A 已说明 spotless 既有失败，复用了 A jar）；未执行 Docker/跨版本互通（非目标 R-145）；未更新最终报告/未签最终验收。

## 7. 证据索引

- **轻量归档（本目录，~1MB，文件哈希 `evidence-sha256.txt`）**：`java-diff-results.json`、`java-diff-report.md`、`transcript.log`、`cases/<id>/`（45 例观察 JSON + 日志）、`origin-guard-before/after.json`、`origin-before.txt`、`origin-after.txt`、`preliminary-run.log`、`HANDOFF.md`。
- **完整 artifacts（含固定副本 exe/web-out/work 残留空目录）**：`D:\proxy\new\tests\artifacts\20261221-1418-t105-java-diff-preliminary\java-diff\`（`rust-bin/`、`web-out/`、`java-diff-results.json`、`cases/`、`transcript.log` 等）。
- 阶段 A 基线：`D:\proxy\new\docs\reviews\evidence\java-diff\20261221-1350-t104-java-baseline\baseline\`。
- 驱动/说明：`D:\proxy\new\tests\acceptance\java_diff_e2e.py`、`java_diff_runner.py`、`README.md`（阶段 B 章节）。

*阶段 B 预跑完成；PRELIMINARY / NOT_FINAL；3 个 REGRESSION 为 echo raw body_sha256 矩阵口径问题，待 PM/SE 裁定；无 Rust 产品回归发现；正式 R-161/最终门禁留待阶段 C。*
## 8. 验收自检（t105 收尾）
- python tests\\acceptance\\selftest.py: exit 0, SELFTEST_SUMMARY run=26 failures=0 errors=0 skipped=0, SELFTEST: OK（log: selftest 复制于本目录 t105-acceptance-selftest.log）；\check_matrix.py\: exit 0 COVERAGE: OK（补充校验 R-161 ok=True、不计入主矩阵统计；t105-check-matrix.log）；\java_diff_e2e.py --self-test\: exit 0 45 例/207 checks/preflight_ready=True；\--list-cases\: 45 行/exit 0；\--plan\: exit 0；\--preflight\: exit 0（环境就绪，不代表最终通过）。
- 预跑前后 origin HEAD d64ae14…、status/diff 空、origin_guard exit 0 CLEAN；本轮结束时 Get-Process java count=0、tasklist 无相关镜像；临时 work/java-work 与 work/rust-data 已删；artifacts 仅保留固定副本（rust-bin/web-out）与证据（~17.7MB）；证据轻量归档见 evidence-sha256.txt。
- **按 captain/PM 2026-12-21 指示：保留原始 REGRESSION=3（JD-M-02/JD-B-02/JD-B-05 raw echo body_sha256）诚实结果与根因诊断；t106 SE 独立审查裁定前不修改矩阵 compare/允许差异集、不改记 CONSISTENT/INTENTIONAL_DIFFERENCE；等待 PM/SE 裁定（若批准最小 oracle 修正则由 PM 修订 t105 范围并通知后执行最小修正+复跑）。**
