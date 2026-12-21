# WP-11 QA-AUTH D03/D04/D05 修复 SE 独立评审（t129）

> t128（backend-control2 后端修复：失败审计原因 / logs+audit 闭区间 / metricsIntervalSeconds 热更新）作为新 RC 重建、QA 复测、TSE 验证前的 SE 门禁评审。

| 项目 | 内容 |
|---|---|
| 评审任务 | `t129`（SE 独立评审；attempt 1，评审人 `se2`） |
| 评审对象 | t128（完成 21:30:37；7 文件） |
| 依据 | QA-AUTH 最终 RC 非 UI 四套件终轮 `qa-auth-final-20261221-r2` 证据（`tests/artifacts/qa-auth-final-20261221-r2/auth-runner.log` L94–120（D03）/L147–153（D04 logs），`config-runner.log` L32–38（D05））；`docs/requirements.md` R-97/R-120 等；`docs/api-contract.md` §1.4/§4.9/§4.10（L599–620：`instance.start` failure detail = `errorCode`+可读原因不含堆栈；`instance.stop` failure detail ≥`errorCode`；`from/to` 闭区间）；`docs/config.md` §4.2（热更新 ≤2s） |
| 评审日期 | 2026-12-21（21:33–22:15 +08:00） |
| **结论** | **`needs_revision`（findings 退回，不签 pass）**：产品修复 **D03 / D04 / D05 代码与真实 e2e 复核均正确**（SE 侧可视为关闭）；但 t128 新增的 metrics 回归测试 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 存在**确定性缺陷导致的偶发失败**——SE 重复运行 15 次 **4 次失败（约 27%）**，失败点恒为 `crates/httpx-metrics/tests/service_contract.rs:507`（`old 1s cadence must be replaced by the new 3s interval: 36.7–69.0ms`）。该测试是 t128 新增、属于 `test -p httpx-metrics` 与 `test --workspace` 门禁的一部分，会随机阻断 PM/QA/TSE 的验证运行；在关闭前不得签 pass。**唯一阻断项 F-129-01（medium，测试确定性缺陷；仅需改该测试断言，产品代码无需改动）**。 |
| 写入范围 | SE 仅写 `docs/reviews/**`：新增本记录、`review-log.md` 仅追加。未改代码/测试/契约/配置/脚本/release/origin；未运行 `build --release`/`smoke`/`verify`。 |
| 不代签 | 不代签 QA 复测、TSE 验证、PM 最终签署/最终验收。 |

---

## 1. 结论摘要

| 缺陷 | 产品修复复核（SE 独立） | 结论 |
|---|---|---|
| D03 start 失败审计缺可读原因 | `port_in_use_audit_detail(name, field)` 返回 `{name, errorCode:"PORT_IN_USE", field, reason: 静态安全文本}`（reason=`port_in_use (listener bind failed or port occupied)` 51 字符）；`start_entry` 两条失败审计（bind 失败→`failure.field`；`spawn_instance_servers` 失败→`"proxyPort"`）均改用它；成功 start/stop 审计保持 `{"name": ...}`；无底层错误文本/堆栈/源码路径/令牌/私钥/口令/请求体。真实 debug e2e（双栈 `[::]:port` 占位→409）`/api/audit` 与 `audit.jsonl` 同 id 同 detail 含 reason；单测通过。 | **产品侧 closed（SE 复核通过）** |
| D04 logs/audit `from/to` 非闭区间 | 根因：存储 `Utc::now()` 含亚毫秒、序列化只到毫秒。修复：`LogStore::append` 与 `AuditStore::append` 入库前 `trunc_subsecs(3)`；查询保持 `ts < from` / `ts > to` 才排除（即 `from ≤ ts ≤ to` 闭区间）；倒序/limit/cursor/组合过滤/非法时间 422/handlers 解析均未改。两处新单测 + 真实 e2e：`[ts,ts]` 精确命中、±1ms 不误含、单边/双边/亚毫秒边界严格、cursor 翻页不重不漏；两 API 非法 from/to→422。 | **产品侧 closed（SE 复核通过）** |
| D05 `metricsIntervalSeconds` 热更新 >2s | `refresh_snapshot_interval()` 同步刷新 SnapshotSet 顶层 + global + per_instance + system；reporter notify 分支：enabled 且 interval 实际变化→立即 `build_full_snapshot(now,new_interval)` 发布并 `try_enqueue`（等价提前 tick，`build_snapshots` 重置本周期峰值/增量基线/IP/路径，故 delta 不重复计数），`next_tick=now+interval`；interval 未变（re-enable/其它 metrics 字段）只恢复 enabled/刷新 interval 不额外发布样本；disabled 分支只切简化形态/刷新 interval；无轮询/忙等/新锁。实测 1→3 snapshot `intervalSeconds=3` 0.08–0.09s、下一 tick 2.93–2.97s；3→1 0.07–0.08s、下一 tick 0.96s；1s 步长 `[1,1]`；disable/re-enable 0.02s、counters 保留、disabled 流量不计（QA 既有用例）。 | **产品侧 closed（SE 复核通过）** |
| **t128 新增回归测试** | 4 个新单测 + 1 个 Rust e2e 正确、严格、通过；**唯一问题：新 metrics contract 测试 `service_contract.rs::interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks`（L447–612）中 L501–514 的「下一 tick 计时」基线取错（用旧 1s tick 的 `ts` 作 `tick_before`，而 1→3 notify 的立即重建会把 `ts` 推进到当前秒），当首个 1s tick 落在整秒边界前约 30–70ms 时会立即满足 `ts > tick_before`，`first_tick_elapsed`≈36–69ms → 断言 `≥2400ms` 失败。SE 实测 15 次运行 4 次失败。** | **F-129-01 medium（阻断）→ needs_revision** |

**其余**：独立复跑 debug 工具链在冻结的 t128 定稿快照上全部 exit0：workspace **349 passed / 0 failed / 0 ignored**（36 result 行），server 96、metrics 52、tunnel 36、proxy 32；check/fmt/clippy/doc 全 exit0、0 warning——但 `test-metrics`/`workspace` 的单次通过不能覆盖 F-129-01 的偶发性（见 §4.4 证据）。范围核对通过（仅 7 文件、均 in scope；release 旧 `c280…`/`7a05…` 未覆盖；QA 测试/common/fixtures/acceptance/契约/其它 crate/scripts/root Cargo/web/origin 未改；生产新增段零 unwrap/expect/panic/todo/unimplemented/unsafe/TODO/FIXME）。t130（F-122-01）在 t128 完成后自 21:36 起并行改动工作树（store.rs/layer.rs/subscriber.rs/bootstrap.rs/wp11_e2e.rs/listener.rs/tunnel server.rs 等），不属本单；本评审用冻结快照隔离。

---

## 2. 材料、哈希与变更清单

### 2.1 t128（backend-control2，完成 21:30:37，attempt 2；changedPaths 恰 7 文件）

| 文件 | 大小 | SHA-256（t128 定稿） | 相对 t124 基线 diff | 说明 |
|---|---|---|---|---|
| `crates/httpx-server/src/instances/mod.rs` | 106,504 B | `1112f325f12d9d6202bbebfaef8bfdd6f5f3b1783df7506f14ddbe6c27c07f57` | **+55/−2**（4 hunk） | D03：`port_in_use_audit_detail` helper + 2 处 start 失败审计 detail + 1 单测；t124 的 hot-reconnect 逻辑未动（与 t124 定稿 `01f0a424…` 对照） |
| `crates/httpx-server/src/logging/store.rs` | 38,841 B | `47fb500a8abff34aec9b8e4253492b3d2fb111a83859d6d27793e55969fbdb82` | **+114/−1**（3 hunk） | D04：`use chrono::{…, SubsecRound, …}`；`append` 首行 `record.ts = record.ts.trunc_subsecs(3)`；追加 1 个单测（110 行） |
| `crates/httpx-server/src/audit.rs` | 54,578 B | `19ad40348f03cddec54641f6e07794f5e4c16e9845b32822492e394ca68bb6e7` | **+147/−2**（3 hunk） | D04：`SubsecRound` import；`ts: Utc::now().trunc_subsecs(3)`；追加 1 个单测（143 行） |
| `crates/httpx-server/tests/qa_auth_d03_d04_d05.rs`（新增） | 18,838 B | `e1f133c315ab6064ff0e9843ef1acae0cee9f4eaf3ca8b95d70088f9d52b00d5` | 新增（402 行） | 真实 debug e2e：真实 server（`CARGO_BIN_EXE_httpx-server`）+ Python 客户端，覆盖 D03/D04/D05 |
| `crates/httpx-metrics/src/service.rs` | 20,374 B | `fa261b26cf71b2bac7f97b4abd1f58a7c5c22764baed223aead458349ebc4f67` | **+?/−?**（D05 全部 hunk；对照 t124 基线 `6917a9de…`/17,950B） | D05：`refresh_snapshot_interval` 新增；notify 分支 enabled 时 interval 实际变化→立即 `build_full_snapshot`+`try_enqueue`，否则仅恢复 enabled/刷新；disabled 分支用 refresh helper；模块/方法文档同步 |
| `crates/httpx-metrics/tests/service_contract.rs` | 23,878 B | `ff2ae42ba4a97cfe1791967b3d8d7c8540f02e33172afeb47da272e165e6a9f6` | **+167/−0** | 末尾追加 1 个测试 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks`（L447–612）；其余 3 个既有 service 测试未改 |
| `README.md` | 41,658 B | `fad573b1fd5f532de5360e0a1369090220140def5832d8e9588d3e113fac91db` | 相对 t124 定稿 `f299621b…`（40,651B） | t128 说明（docs only） |

**diff 复核**（SE 在临时目录对 t124 基线做 `git diff --no-index`）：
- `store.rs` t124→t128：`@@ -20,5 +20,5 @@`（import chrono 增加 `SubsecRound`）；`@@ -255,4 +255,7 @@`（append 首加 3 行注释+`record.ts = record.ts.trunc_subsecs(3);`）；`@@ -932,3 +935,113 @@`（测试模块末尾追加 110 行）。**无其它改动**。
- `audit.rs` t124→t128：`@@ -14,5 +14,5 @@`（import 增 `SubsecRound`）；`@@ -455,5 +455,7 @@`（`ts: Utc::now().trunc_subsecs(3)`）；`@@ -1302,3 +1304,146 @@`（测试模块末尾追加 143 行）。**无其它改动**。
- `instances/mod.rs` t124→t128：`@@ -229,0 +230,12 @@`（`port_in_use_audit_detail`）；`@@ -1130 +1142,8 @@`（bind 失败审计）；`@@ -1171 +1190 @@`（spawn 失败审计）；`@@ -2601,0 +2621,34 @@`（单测）。**无其它改动**（t124 的 `CLIENT_AUTH_SNAPSHOT_FIELDS`/`patch_inner`/其单测保持）。
- `service_contract.rs`：+167/−0，仅追加新测试（L447 起为 D05 注释；L451 `async fn interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks()`；至 L612）。既有 3 个 service 测试与 trait 未改。

### 2.2 未改/对照（评审时核对）

- **QA 测试**：`tests/e2e/auth/test_audit.py`（含 `test_failed_start_is_audited_with_error_code_and_success_after_release` L490–528、`test_pagination_filters_validation_and_default_limit` L640+）、`tests/e2e/auth/test_logs.py`（L352–371 闭区间、L373–384 非法 422）、`tests/e2e/config/test_config_hot.py`（L94–141 D05、L143+ disabled resume）——最新 mtime 为 QA 自己 20:10:07 的 `QA_AUTH_COVERAGE.md`/更早；t128 未改 QA tests。`tests/common`、`tests/fixtures`、`tests/acceptance` 未改（最新 12-20 22:59 / 12-20 23:46 / 12-21 17:24）。
- **契约/文档**：`requirements.md` 270,788B/`71f94d6b…`；`api-contract.md` 52,911B/`4f575a2c…`；`protocol.md` 54,305B/`c8901646…`；`architecture.md` 191,772B/`1cc6d52f…`；`config.md` 45,315B/`7facb26c…`；`test-plan.md` 403,598B/`e4c7b1d7…`——均与 t127 时一致（mtime 01:06/19:04–19:12，无 t128 改动）。`docs/` 下非 reviews 唯一 19:15 后改动为 QA 的 `docs/reports/qa-auth-report.md`（20:10:24，非 t128）。
- **其它 crate**：`httpx-client/**`、`httpx-proto/**`、`httpx-proxy/**`、`httpx-tunnel/**`、`httpx-types`、`httpx-tls`、`httpx-testkit` 未由 t128 改动（crates mtime 窗口 `(20:41:41, 21:30:40]` 仅上述 5 个 crate 文件）。根 `Cargo.toml` 4,214B/`e9e5cf77…`、`Cargo.lock` 56,651B/`533503b7…`、`scripts/**`、`web/out`（65 文件，最新 09:25:51）未改。
- **旧 RC**：`target/release/httpx-server.exe` 9,878,528B / 15:09:25 / `c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；`httpx-client.exe` 5,801,984B / 13:10:34 / `7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`——**未覆盖**（评审结束时再核一致）。
- **origin**：`git status --short` 空，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（clean）。
- **生产新增无 TODO/占位/unwrap/expect/panic/unsafe**（SE 独立扫描 `#[cfg(test)]` 之前部分）：`service.rs` 1..436、`store.rs` 1..515、`audit.rs` 1..681、`instances/mod.rs` 1..1633 命中数均 **0**（模式 `\.unwrap\(|\.expect\(|panic!|todo!|unimplemented!|\bunsafe\b|TODO|FIXME`）。

### 2.3 QA-AUTH 原始失败证据（D03/D04/D05 来源）

- `auth-runner.log` L94–100：`test_failed_start_is_audited_with_error_code_and_success_after_release` 失败——`AssertionError: failure detail must include a readable reason: {'errorCode': 'PORT_IN_USE', 'field': 'tunnelPort', 'name': 'audit-fail-start'}`（对应 t128 修复）。
- `auth-runner.log` L112–120：`test_pagination_filters_validation_and_default_limit` 失败——`115 not found in [] : from/to are closed intervals: [ts, ts] must include the audit event whose ts equals the bound`。
- `auth-runner.log` L147–153：`test_pagination_and_filters`（logs）失败——`closed interval [ts, ts] must include entries with that exact timestamp`（items=[]）。
- `config-runner.log` L32–38：`test_metrics_interval_hot_and_enabled_disable_resume` 失败——`changing metricsIntervalSeconds again must update intervalSeconds within ≤2s`（`test_config_hot.py:141`；1→3 旧实现约 3.07s）。
- 同轮其它失败 `test_patch_token_emits_update_and_rotate_audits_without_plaintext`（L103–109）属 D02（t119/t121 已处理，t127 复核范围），非本单 D03/D04/D05。

---

## 3. 范围边界与并行改动隔离（t130）

- t128 于 **21:30:37** 完成；SE 于 **21:34:23** 把工作树（此时与 t128 定稿逐文件一致）整体复制到隔离构建目录 `D:\proxy\_se2_t129_verify\src`，并核对 7 个 t128 文件哈希全部匹配后才启动任何构建；同时保存了 t128 最终 `cargo doc`（21:28:51–58）生成的 rustdoc 源页（`%TEMP%\se2-t129\docsrc\*`：instances/mod.rs、logging/store.rs、audit.rs、httpx_metrics/service.rs 等）作为独立可复原来源；94 个 crates 文件的清单（size+SHA-256）存 `%TEMP%\se2-t129\verify-logs\snapshot-manifest.txt`（`3c1e6105243a46678942283360e1fa219114473879ab6aad77ef2c9ae851cc2b`）。
- **t130（F-122-01）自 21:36:07 起并行修改工作树**（不属本单，由 t131 评审）：`httpx-server/src/logging/store.rs`（21:36:07→42,607B）、`logging/layer.rs`、`logging/subscriber.rs`、`bootstrap.rs`、`httpx-proxy/src/listener.rs`、`httpx-tunnel/src/server.rs`、`httpx-server/tests/wp11_e2e.rs`、新增 `tests/qa_f122_structured_fields.rs`、`tunnel/tests/tunnel_e2e.rs`、`README.md`（22:06:14→42,956B）。评审结束时工作树中 `store.rs`/`README.md` 已不等于 t128 定稿；其余 t128 文件（instances/audit/metrics service/新 e2e/service_contract）仍是 t128 定稿。
- **本评审的 7 文件哈希/差异/测试全部以 21:34:23 冻结的 t128 定稿快照为准**（下文行号除注明外均指该快照；`service.rs`/`store.rs`/`audit.rs`/`instances/mod.rs` 在 t128 定稿与 t130 WIP 不同，引用以 t128 为准）。验证副本在跑完并把日志复制到 `%TEMP%\se2-t129\verify-logs\` 后已删除（含 15 次 loop 的 flake 日志）。

---

## 4. 逐项复核与证据

### 4.1 D03 — `instance.start` 失败审计含安全可读原因（closed，SE 复核通过）

- **实现**（`instances/mod.rs` t128 定稿行号）：
  - `instance_failure_reason(code)`（L214–228）：错误码→**静态 `&'static str`** 文案表，`PORT_IN_USE → "port_in_use (listener bind failed or port occupied)"`（51 字符）、`PORT_CONFLICT/NAME_CONFLICT/INSTANCE_RUNNING/NOT_FOUND/VALIDATION_FAILED/BAD_REQUEST/PAYLOAD_TOO_LARGE/INTERNAL_ERROR`→对应静态文案，其余 `"request_failed"`。
  - `port_in_use_audit_detail(name, field)`（L230–240）：`json!({"name": name, "errorCode": "PORT_IN_USE", "field": field, "reason": instance_failure_reason("PORT_IN_USE")})`。**不拼接** `failure.detail`/`error`/OS 消息/堆栈；`name` 为实例名、`field` 为校验后的字段名（`tunnelPort` 或 `proxyPort`）。
  - `start_entry` bind 失败（L1142–1149）：`self.audit(actor, AuditAction::InstanceStart, id, AuditResult::Failure, port_in_use_audit_detail(&config.name, failure.field)).await?;` → 返回 409 `PORT_IN_USE`（原逻辑不变）。
  - `start_entry` `spawn_instance_servers` 失败（L1185–1192）：同 helper、`"proxyPort"`。
  - **成功路径未改**：start 成功审计 `json!({"name": config.name})`（L1250–1257）；`stop_inner` 成功 `{"name": name}`（L1325–1332 / L1499–1506）；`force_finalize_shutdown`（L1571–1577）；`instance.update`/`rotate` 未动。
  - **instance.stop 失败**：现有代码无 `instance.stop` failure 审计调用点（`stop()` 404→只 `log_instance_failure`；persist 失败→`log_instance_failure`+500；审计写失败→返回 Err）。t128 未改该现状；契约 L612 对 stop failure 只要求 `errorCode`、L619 说 start/stop 业务失败记 failure。**属既有（t111 起）行为、非 t128 回归**；本单 acceptance 的「stop 失败若适用同样安全 reason」在此为「不适用（无 failure 审计落点）」，记录为残余观察 R-03（info，供 PM/TSE 知悉）。
- **安全性**：detail 仅静态文案 + 实例名 + 字段名；单测 `port_in_use_start_failure_audit_detail_has_safe_readable_reason`（L2622–2650）断言 name/errorCode/field/reason 非空且 `starts_with("port_in_use")`、序列化不含 `panicked at`/`.rs:`/`Traceback`/`RUST_BACKTRACE`/`PRIVATE KEY`/`Liang12123`/`password=`，并覆盖第二分支 helper；真实 e2e 对 API+jsonl 序列化再查 forbidden。**无堆栈/源码路径/令牌/私钥/口令/请求体**。
- **真实 e2e**（`qa_auth_d03_d04_d05.rs` L141–194；SE 快照独立实跑两次：workspace 与 `-p httpx-server`）：
  - 双栈占位（`AF_INET6`+`IPV6_V6ONLY=0` bind `::`）占 `tunnelPort` → `POST /api/instances/{id}/start` → 409 `PORT_IN_USE`；`/api/audit?action=instance.start` 恰 1 条 `result=failure`、`actor=admin`、`sourceIp` 本机、detail `errorCode=PORT_IN_USE`/`field=tunnelPort`/`name=qa-d03-fail-start`/`reason` 非空；`audit.jsonl` 同 id 同 detail（含相同 reason）；forbidden 全无。
  - 释放端口后 start→200；start 审计 2 条（新 success detail **恰为** `{"name": "qa-d03-fail-start"}`，failure 仍 1 条且带 reason）；stop→200 审计 detail 恰为 `{"name": ...}`；delete→204。
  - SE 实跑打印（工作区与 server 单独两轮一致）：`D03_FAILURE_AUDIT_REASON_OK id=3 errorCode=PORT_IN_USE field=tunnelPort reason_length=51 api_and_audit_jsonl=true`、`D03_SUCCESS_AUDIT_UNCHANGED_OK start_success_detail={name} stop_success_detail={name}`、`... QA_AUTH_D03_D04_D05_OK`。
- 单测实跑：`instances::tests::port_in_use_start_failure_audit_detail_has_safe_readable_reason ... ok`。

**D03 结论：产品修复正确、回归真实有效；SE 侧 closed。**（stop 失败审计落点见 R-03 信息项。）

### 4.2 D04 — `/api/logs` 与 `/api/audit` `from/to` 闭区间（closed，SE 复核通过）

- **根因确认**：`LogRecord.ts`/`AuditEvent.ts` 存储为 `Utc::now()` 全精度、序列化（`rfc3339_millis`）到毫秒；用响应 `ts` 原文回填 `[ts,ts]` 时内部 `.xxxxxx` 大于边界 → 被排他比较排除（QA 证据 L112–120、L147–153）。
- **实现**：
  - `logging/store.rs` L256–259：`append(&self, mut record)` 首行 **`record.ts = record.ts.trunc_subsecs(3);`**（其后才脱敏/分配 seq/入内存环形缓冲/JSONL writer `serde_json::to_string(&record)` —— **内存、文件、API 同一条截断后的记录**）；`LogRecord::now` 未改；文件重载/合并的旧记录本来即毫秒文本（解析为毫秒）。
  - `audit.rs` L453–466：`AuditEvent { ts: Utc::now().trunc_subsecs(3), … }` 在序列化写文件与 push 内存之前构造 → **API、JSONL、内存同值**。
  - **查询保持闭区间**：`record_matches`（store.rs L424–433）仅 `record.ts < from` / `record.ts > to` 才 `false`；`AuditStore::query`（audit.rs L530–539）同样。比较为 `DateTime<Utc>` 精确时刻比较：`from=to=ts` 命中；`ts±1ms` 不误含；亚毫秒输入（如 `.1245`）严格按真实时刻（晚于 `.124`、早于 `.125`）。
  - **未改**：排序（logs `(ts_millis, seq)` 降序；audit `(ts,id)` 降序）、`limit` 默认 100/上限 500、cursor（logs base64url `ts_millis:seq`；audit base64url id，`InvalidCursor`）、`level/q/instanceId/action/result` 组合过滤、非法时间 422（handlers：`api.rs` logs `DateTime::parse_from_rfc3339`→Utc L468–472；`AuditQuery::from_pairs`→`httpx_types::time::parse_rfc3339` L323–333，均未改）、脱敏。
- **新增单测（实跑 ok）**：
  - `logging::store::tests::from_to_closed_interval_matches_serialized_millisecond_ts_and_rejects_neighbours`（store.rs L938–1046）：亚毫秒 `.123900/.124900/.125900` 写入→存 `.123/.124/.125` 且序列化 `...124Z`；`[t,t]` 各命中自身；单边含自身及侧；`ts±1ms` 空；`.1245` 亚毫秒边界严格；闭区间内 `limit=2`+cursor 两页不重不漏。
  - `audit::tests::from_to_closed_interval_matches_serialized_millisecond_ts_and_neighbours`（audit.rs L1307–1449）：真实 `append` 4 条各自用响应 ts 原文 `[ts,ts]` 必含自身且 `event.ts==boundary`；种子 ms 对齐事件验证闭区间/单边/相邻毫秒/亚毫秒/倒序/limit+cursor 两页。SE 实跑两单测 `... ok`。
- **真实 e2e**（`qa_auth_d03_d04_d05.rs` L196–296；SE 实跑打印）：
  - `D04_LOGS_CLOSED_INTERVAL_OK ts=2026-12-21T13:47:36.910Z exact_included=true ts_minus_1ms_excluded=true ts_plus_1ms_excluded=true single_sided_and_limit_ok=true`（workspace 轮；server 轮 ts=13:56:29.318Z 同样全 true）。断言：`[ts,ts]` 含该条且仅同 ts 条；`ts±1ms` 窗口不含该条且仅含该毫秒；`[ts-1ms,ts]`/`[ts,ts+1ms]`/`[ts-1ms,ts+1ms]` 均含、范围不越界；单边 from/to 含自身；`to=ts-500ms` 排除；未来 from/过去 to 空；宽窗口全量降序与全量一致；`limit=2` 前缀一致。
  - `D04_AUDIT_CLOSED_INTERVAL_OK id=6 ts=2026-12-21T13:56:29.316Z exact_included=true neighbours_excluded=true single_sided_ok=true limit_cursor_desc_ok=true`：`[T2,T2]` 含 cid 且仅同 ts；±1ms 排除；单边；未来/过去空；宽窗口 `limit=2` 得到 `all_ids[:2]` 且 `nextCursor` 存在、`cursor` 第 2 页 `all_ids[2:4]`。
  - 非法 `from`/`to` 两 API → **422**（e2e L293–296）。
- 与 QA 断言对齐：`test_audit.py` L669–675（`from=to=all_items[0]["ts"]` 必含该条）与 `test_logs.py` L352–371（`[chosen_ts,chosen_ts]` 非空且全同 ts、from/to 单边、非法 422）均被实现满足；t128 e2e 复现同语义。

**D04 结论：产品修复正确、两 API 一致、既有查询语义保留、回归真实有效；SE 侧 closed。**

### 4.3 D05 — `metricsIntervalSeconds` 热更新 ≤2s（产品 closed；新回归测试确定性缺陷见 §4.4/F-129-01）

- **改动范围**（`metrics/service.rs` t124→t128 diff）：仅
  1. 新增 `refresh_snapshot_interval(set, interval)`（L137–147）：写 `set.interval_seconds`、`set.global.interval_seconds`、`set.per_instance[*].interval_seconds`、`set.system[*].interval_seconds`（即顶层 + `/api/metrics/snapshot` 实际序列化的 global/实例/system `Snapshot`）。
  2. reporter `notified` 分支（L299–339）：`new_settings=config_provider(); apply_settings(...); request_cleanup(); interval=…; shared.interval_seconds.store(interval); next_tick = now + interval`；
     - `!enabled`：读 latest → `enabled=false; ts=now; refresh_snapshot_interval(...)` → 写回（简化形态；不重置 counters）。
     - `enabled` 且 `current.interval_seconds != interval`：**立即 `build_full_snapshot(…, now=epoch_seconds_now(), interval)` → `write_latest` → `try_enqueue(StoreBatch::from_snapshot_set(&set))`**（等价一次提前 tick；新周期从该时刻起，`next_tick` 已在 L305 设为 now+interval）。
     - `enabled` 且 interval 未变（re-enable / 仅限额/保留期变化）：`refreshed=current; enabled=true; refresh_snapshot_interval` → 写回；**不额外发布样本/不推进 ts**。
  3. 文档（模块头 L5–10、`notify_config_changed` L398–404）同步。`notify_config_changed`/`ConfigStore` 调用条件（仅当 metrics 相关字段变化，`config_store.rs`）与 `next_tick` 重排为既有逻辑（diff 未改）。
- **正确性分析**：
  - 周期语义：`build_snapshots`（`registry.rs` L2512–2521 文档与实现）在每次构建时**重置本周期峰值/增量基线/周期 IP/路径表**；提前 tick 取走自上次 tick 起的增量并重置，下一 tick（now+新 interval）取走其后的增量 → 各 `delta` 行对应**互不重叠**的时间窗，`kind='delta'` 的 history/trend 查询（`store.rs` L426–551 `SUM(value) … GROUP BY ts/bucket`）求和结果不重复计数。SE 实跑单测 `service.latest().global.totals["http.requests"]` 在 1→3→1→disable→re-enable 全程保持 `1`（未双计/未清零）。
  - 无忙轮询：notify 分支内无 await/循环；`next_tick` 每次重排到 `now + interval`（interval ≥1s）；`Notify::notify_one` 许可合并、多余通知仅在下一轮消费一次并读取最新配置；select 的 cancel 分支保留。
  - 无死锁/新锁：分支内只做 `config_provider()`（短锁）、`apply_settings`（原子量）、`read_latest/write_latest`（既有 RwLock，克隆后释放）、`build_full_snapshot`（与既有 tick 分支同路径）、`try_enqueue`（非阻塞）。`close()`/shutdown 路径未改；`wait_for_shutdown` 仍等 reporter/sampler。
  - disabled/re-enable：禁用期间 `Metrics::set_enabled(false)`（既有）使采样/计数跳过；恢复时 interval 未变走 `else` 分支恢复 `enabled=true` 且保留原累计 counters；若禁用期间 interval 已变，disabled 通知已刷新 `latest.interval_seconds`，恢复时等值走 `else`，下一 tick 按新周期生成全新快照。QA 既有 `test_metrics_disabled_resume_keeps_counters_with_traffic`（L143+）语义不变（SE 实跑 workspace 全过）。
  - 与契约对照：`config.md` §4.2“热更新 ≤2s”；QA `test_config_hot.py` L137–141 旧失败点（PATCH 1→3 后 snapshot intervalSeconds 等下一次旧周期 ~3.07s）现 **0.07–0.09s** 即更新；`next_tick` 从 notify 起 ~3s/1s（见下）。
  - 已知副作用（非阻断，见 R-02）：若 notify 落在与上一次 tick **同一 epoch 秒**，提前 tick 的 StoreBatch 与上一次 tick **同 `ts`**；`metric_samples` 无唯一键（plain INSERT，仅 `delta` 被查询且窗口互斥→正确）；`ip_usage`/`path_usage`/`error_stats` 为 `INSERT OR REPLACE`（PK 含 `ts`），同秒第二批会覆盖同键旧行（原始 DB 历史表在该过渡秒可能少计先前窗口的同行计数；store.rs 内无任何查询读取这三表，API 快照/历史/趋势不读取它们）。属实现选择的边缘副作用，记录供 PM/TSE 知悉。
- **新增测试**（`service_contract.rs` L447–612，SE 实跑一次通过）：初始 interval=1 等首 tick（totals=1）→ 设 interval=3+notify → 1.5s 内 `latest().interval_seconds==3` 且 `api_value(None)["intervalSeconds"]==3`、`service.interval_seconds()==3`、counters 仍 1 → 等下一 tick（`ts>tick_before`，上限 4.8s）断言 `first_tick_elapsed∈[2.4,5.2]s`、interval 仍 3 → 再等一 tick `step3∈[2,4]s` → 3→1 notify 后 1.5s 内报告 1；下一 tick 后 `step1∈[1,2]s` → disable 后 1.5s 内简化形态（无 totals）→ 300ms 后 re-enable → 1.5s 内 full 形态、counters==1、`http.responseBytes==6`、interval==1 → shutdown 后 `write_failures==0`、`dropped==0`。**覆盖目标完整**，但 L501–514 的计时基线有缺陷（§4.4）。
- **真实 e2e**（`qa_auth_d03_d04_d05.rs` L298–377；SE 两轮实跑打印，括号内为 workspace 轮 / server 轮）：
  - `D05_INTERVAL_1_IMMEDIATE_OK reported_s=0.08`（0.07）；PATCH 到 1 后 snapshot `enabled=true, intervalSeconds=1` ≤2s。
  - `D05_INTERVAL_1_TICKS_OK steps=[1, 1]`（两轮均 `[1,1]`）。
  - `D05_INTERVAL_1_TO_3_OK reported_s=0.08 next_tick_s=2.97 interval_after_tick=3`（0.09 / 2.93）；下一 tick 在 2.4–4.6s 窗口内、按新 3s 周期。
  - `D05_INTERVAL_3_TO_1_OK reported_s=0.08 next_tick_s=0.96`（0.07 / 0.96）；0.5–2.5s 窗口。
  - `D05_DISABLE_REENABLE_OK disable_s=0.02 reenable_s=0.02 counters_preserved=0 interval=1`（两轮一致）：disable 后 snapshot 形态 `{"enabled":false,"ts":…}` ≤2s；sleep 1.2s 后 re-enable，enabled=true+full 形态 0.02s；`totals.http.requests` 与 disable 前相等（不重置）；随后 `QA_AUTH_D03_D04_D05_OK`。
  - 另有 QA `test_config_hot.py` 的 disabled-resume-with-traffic 在 workspace 既有用例中通过（未删除/未弱化）。

**D05 结论：产品实现正确、满足 ≤2s 与周期/计数语义；SE 侧对产品代码 closed。** 但新增回归测试的偶发失败阻断本轮签 pass（F-129-01）。

### 4.4 阻断项 F-129-01（medium）— 新增 metrics 回归测试偶发失败（约 27%）

- **位置**：`crates/httpx-metrics/tests/service_contract.rs` L466–514（断言 L507–510）；文件为 t128 定稿 `ff2ae42b…`（23,878B），当前工作树仍是该版本（t130 未改）。
- **测试逻辑**：
  ```
  L466-474  等首个 1s tick 发布（predicate: interval_seconds==1 && global.totals["http.requests"]==1）
  L475      let tick_before = service.latest().ts;            // 上一次(首个 1s) tick 的 epoch 秒
  L478-487  interval=3; notify; 等到 latest.interval_seconds==3 && api_value.intervalSeconds==3
  L501-504  wait_until_async(… service.latest().ts > tick_before)
  L505      let first_tick_elapsed = changed_at.elapsed();
  L507-510  assert!(first_tick_elapsed >= 2400ms, "old 1s cadence must be replaced by the new 3s interval: …")
  ```
- **缺陷**：1→3 通知处理时，实现（按 D05 设计）**立即** `build_full_snapshot(now=epoch_seconds_now(),3)` 并把 `latest.ts` 置为当前 epoch 秒。`tick_before` 是上一次 1s tick 的 `ts`；若首个 1s tick 落在某个整秒边界前约 25–70ms（`wait_until_async` 每 25ms 轮询，检测+通知+处理延迟可达数十 ms；Windows 定时器粒度放大），则立即重建的 `epoch_seconds_now()` 已进入下一秒 → `latest.ts` 立刻 `> tick_before` → `wait_until_async` 立即返回、`first_tick_elapsed` 约 36–69ms → **L507 断言失败**。产品行为正确（立即重建本应推进 `ts`；真正的下一 tick 仍在 notify 后约 3s），失败纯属**测试把「立即重建的 ts」误当作「下一 tick」**。后续 `step3`/3→1 断言尚未执行即失败。
- **SE 实跑证据**（隔离冻结 t128 快照，编译产物与主工具链同一 target；命令见 §4.6 末尾；期望只运行 1 个测试：`running 1 test … 3 filtered out`）：
  - 单轮主工具链：`test-metrics` 中该测试 ok（9.75s 内 4 个 service_contract 测试全过）；`workspace` 中亦 ok。
  - **重复运行 15 次：11 次 exit0，4 次 exit101**（迭代 6、11、12、13），每次均：
    - `thread 'interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks' panicked at crates\httpx-metrics\tests\service_contract.rs:507:5:`
    - `old 1s cadence must be replaced by the new 3s interval: 64.5421ms`（iter6）/ `63.1547ms`（iter11）/ `36.7479ms`（iter12）/ `68.9554ms`（iter13）；`test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 3 filtered out; finished in 1.18s`。
  - 摘要文件 `%TEMP%\se2-t129\verify-logs\flake-loop\flake-loop-summary.txt`（`9c1170f7…`）；失败日志 `flake-6.log`（`ee8bdfeb…`）、`flake-11.log`（`ba1c24b3…`）、`flake-12.log`（`07a722c4…`）、`flake-13.log`（`2648f6b9…`）；通过日志未保留（摘要逐次记录 exit=0）。
- **影响**：该测试是 `cargo test -p httpx-metrics` 与 `cargo test --workspace` 的一部分；PM 新 RC 验证、QA 全量/复测、TSE 独立验证/Java 重跑若运行 Rust 工具链，可能随机（本轮 4/15）在 `service_contract` 失败并阻断流水线、误判回归。属**新增回归测试的确定性缺陷**（不是产品缺陷，也非“放宽断言”）；测试维护质量属 t128 in-scope 交付。
- **Required fix（仅测试代码；产品实现无需改动）**：在 L487 `reported_three` 之后（或 L497–498 附近）以**立即重建后的 `ts`** 为新基线，再等待真正下一 tick，例如：
  ```
  let ts_after_refresh = service.latest().ts;     // 立即重建的快照 ts（可能 == tick_before 或 tick_before+1）
  let ticked = wait_until_async(Duration::from_millis(4800), || service.latest().ts > ts_after_refresh).await;
  assert!(ticked, "next tick must arrive on the new 3s cadence");
  let first_tick_elapsed = changed_at.elapsed();  // 仍可为 ~3s；断言区间 [~2.4s, ~5.2s]
  ```
  （或把 `first_tick_elapsed` 改为从 `ts_after_refresh` 时刻起算并保持 `[2.4, 4.8]s`；下方 `after_slow_tick`/`ts3` 及后续断言不变）。同时建议同样审视 L520–531 的 `ts3`/`step3` 与 L552–568 的 `ts_after_change`（它们基于“立即重建后的 ts/自动 tick 自己的 ts”，逻辑上无同一边界问题，但建议一并复跑验证）。修复后请 backend-control2 重跑 `test -p httpx-metrics`、`test --workspace`（并在本地**至少重复新测试 15–20 次**确认 0 失败）并交 SE 复核关闭 F-129-01；**无需产品代码返工**。
- **严重级别**：**medium**（阻断签 pass；非 blocker/high：不影响产品行为与正确性，修复面仅测试断言）。

---

## 5. 独立验证（SE 在 21:34:23 冻结的 t128 定稿快照上复跑；仅 debug、offline）

**方法**：`D:\proxy\_se2_t129_verify\src` 为 21:34:23 从工作树复制的隔离只读快照（`Cargo.toml`/`Cargo.lock`/`rust-toolchain.toml`/`crates/**`/`web/out`/`README.md`），7 个 t128 文件哈希逐一核对为 t128 定稿值（§2.1）；94 个 crates 文件 manifest 存 `%TEMP%\se2-t129\verify-logs\snapshot-manifest.txt`。用 `D:\proxy\new\scripts\cargo.ps1`（固定工具链 `D:\user\application\.cargo`/`.rustup`）+ `--offline` 在副本自身 `target` 冷构建（与 `new/target` 隔离、不干扰并行 t130）；先 `build -p httpx-client`（debug，供 e2e 的 `target/debug/httpx-client.exe`），再按下表顺序复跑。跑完已删除副本，日志保存 `%TEMP%\se2-t129\verify-logs\`。

| 步骤 | 命令（workdir=快照根） | exit | 耗时 | 结果 |
|---|---|---|---|---|
| 构建 debug 客户端 | `cargo build -p httpx-client --offline` | 0 | 154.9s | `target/debug/httpx-client.exe` 生成 |
| 工作区全测 | `cargo test --workspace --offline` | 0 | 847.2s | **36 result 行，349 passed / 0 failed / 0 ignored**（t124 基线 344 + 5 新）；含 `QA_AUTH_D03_D04_D05_OK` 与 D05_* 全套、`QA_PROXY_HOT_REALTIME_OK` 等既有回归 |
| server | `cargo test -p httpx-server --offline` | 0 | 420.5s | **96 passed**：lib **89** + main 0 + cli_contract 2 + **qa_auth_d03_d04_d05 1**（9.97s）+ qa_proxy_hot_reconnect 1（30.12s）+ wp11_e2e 3（22.00s）+ doc 0 |
| metrics | `cargo test -p httpx-metrics --offline` | 0 | 110.0s | **52 passed**：7 + 10 + 20 + **service_contract 4**（9.75s，含新测试）+ store_contract 11 + 0 |
| tunnel | `cargo test -p httpx-tunnel --offline` | 0 | 142.8s | **36 passed**：13 + 22 + doctest 1 |
| proxy | `cargo test -p httpx-proxy --offline` | 0 | 104.6s | **32 passed**：10 + 22 + 0 |
| check | `cargo check --workspace --all-targets --offline` | 0 | 146.2s | 0 warning / 0 error |
| fmt | `cargo fmt --all -- --check` | 0 | 6.0s | 无输出 |
| clippy | `cargo clippy --workspace --all-targets --offline -- -D warnings` | 0 | 29.9s | 0 warning / 0 error |
| doc | `RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --offline` | 0 | 91.4s | 0 warning / 0 error |
| **flake 复跑** | 同一测试二进制/命令重复 15 次（见下） | **11×0，4×101** | 每次 ~10.5s（失败时 1.18s 即退出） | **F-129-01：4/15 失败于 service_contract.rs:507** |

- **关键实测输出（SE 快照独立运行）**：
  - 单测：`instances::tests::port_in_use_start_failure_audit_detail_has_safe_readable_reason ... ok`；`logging::store::tests::from_to_closed_interval_matches_serialized_millisecond_ts_and_rejects_neighbours ... ok`；`audit::tests::from_to_closed_interval_matches_serialized_millisecond_ts_and_neighbours ... ok`；`interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks ... ok`（单轮）。
  - e2e（workspace 轮）：`D03_FAILURE_AUDIT_REASON_OK id=3 errorCode=PORT_IN_USE field=tunnelPort reason_length=51 api_and_audit_jsonl=true`；`D04_LOGS_CLOSED_INTERVAL_OK ts=2026-12-21T13:47:36.910Z exact_included=true ts_minus_1ms_excluded=true ts_plus_1ms_excluded=true single_sided_and_limit_ok=true`；`D04_AUDIT_CLOSED_INTERVAL_OK id=6 ts=2026-12-21T13:47:36.905Z exact_included=true neighbours_excluded=true single_sided_ok=true limit_cursor_desc_ok=true`；`D05_INTERVAL_1_IMMEDIATE_OK reported_s=0.08`；`D05_INTERVAL_1_TICKS_OK steps=[1, 1]`；`D05_INTERVAL_1_TO_3_OK reported_s=0.08 next_tick_s=2.97 interval_after_tick=3`；`D05_INTERVAL_3_TO_1_OK reported_s=0.08 next_tick_s=0.96`；`D05_DISABLE_REENABLE_OK disable_s=0.02 reenable_s=0.02 counters_preserved=0 interval=1`；`QA_AUTH_D03_D04_D05_OK`；`test real_debug_d03_failed_start_audit_reason_d04_closed_intervals_d05_metrics_interval_hot ... ok`。
  - server 轮（`-p httpx-server`）同套 e2e 输出（ts 为 13:56:29.x；reported 0.07/0.09/0.07，next_tick 2.93/0.96）同样全过。
- **flake 复跑命令**（每次在快照根执行；`--exact` 只跑该测试）：
  `cargo test -p httpx-metrics --test service_contract --offline interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks -- --exact`
  摘要 `%TEMP%\se2-t129\verify-logs\flake-loop\flake-loop-summary.txt`：`iter 6 exit=101 … panicked at …service_contract.rs:507:5 … 64.5421ms`、`iter 11 … 63.1547ms`、`iter 12 … 36.7479ms`、`iter 13 … 68.9554ms`；其余 11 次 `exit=0`。→ **F-129-01 复现（4/15）**。
- **证据文件哈希**（`%TEMP%\se2-t129\verify-logs\`）：`summary.txt` 1,003B `fddccc95…`；`test-workspace.log` 86,160B `b610363d…`；`test-server.log` 29,754B `d755c5f3…`；`test-metrics.log` 12,870B `a0cc66e4…`；`test-tunnel.log` 8,902B `1575155a…`；`test-proxy.log` 8,330B `a53e7cff…`；`check-workspace-all-targets.log` 12,736B `69f8e5e0…`；`fmt-check.log` 0B `e3b0c442…`；`clippy-workspace-all-targets.log` 2,482B `88ed90e0…`；`doc-workspace-no-deps.log` 4,230B `a36c4536…`；`build-client-debug.log` 10,612B `cd2ec7fe…`；`snapshot-manifest.txt` `3c1e6105…`；flake 日志见 §4.4。另有 `%TEMP%\se2-t129\docsrc\*`（21:28:51–58 的 rustdoc 源页备份）、`%TEMP%\t124-final-instances-mod.rs` 等 t124 基线（用于 diff）。
- **未触碰核对（评审期间/之后）**：`new/target/release` 两 exe 仍 `c280…`（15:09:25）/`7a05…`（13:10:34）——未变；`origin` clean `d64ae14…`；契约/Cargo/scripts/web 未改；SE 写盘仅 `docs/reviews/`（本记录 + review-log 追加）；t130 并行改动（自 21:36 起）非 SE 所为，不计入本评审。

---

## 6. Findings 与残余观察

### 6.1 Findings（须关闭后才能签 pass）

| ID | 级别 | 位置 | 问题 | 要求修复 |
|---|---|---|---|---|
| **F-129-01** | **medium（阻断）** | `crates/httpx-metrics/tests/service_contract.rs` L501–514（断言 L507） | t128 新增测试 `interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 用上一次 1s tick 的 `ts` 作 `tick_before` 等待“下一 tick”；1→3 notify 的**立即重建**会把 `latest.ts` 推进到当前秒，若首个 tick 落在整秒边界前约 25–70ms 则 `ts > tick_before` 立刻为真、`first_tick_elapsed`≈36.7–69.0ms，L507 `≥2400ms` 断言失败。SE 在 t128 定稿快照上重复 15 次 **4 次失败（26.7%）**（iter 6/11/12/13，exit101，均在同一 L507）。产品行为正确（真正下一 tick 仍约 3s），缺陷在测试计时基线；该测试属于 `test -p httpx-metrics`/`test --workspace` 门禁，会随机阻断 PM 重建后的验证运行。 | 仅改该测试：在 `reported_three` 成立后以**立即重建后的 `ts`** 为新基线再等待真正下一 tick（`let ts_after_refresh = service.latest().ts; wait … ts > ts_after_refresh`；`first_tick_elapsed` 从该基线/时刻起算并保持合理区间），其余断言不变；无需改产品代码。修复后重跑 `test -p httpx-metrics`、`test --workspace`，并重复新测试 ≥15–20 次确认 0 失败；交 SE 复核关闭。 |

### 6.2 残余观察（low/info，非阻断，不要求本轮返工）

- **R-01（low/info）— 1→3 提前 tick 与旧 tick 同 epoch 秒的 DB 历史表覆盖**：interval 变更的立即 `build_full_snapshot`+`try_enqueue` 若落在与上一 tick 相同的 epoch 秒（对 1s 周期常见），会向 `metric_samples` 追加同 `ts` 的第二批 `delta` 行（窗口互斥，`SUM … GROUP BY ts/bucket` 正确；仅 `kind='delta'` 被查询）并 `INSERT OR REPLACE` 覆盖 `ip_usage`/`path_usage`/`error_stats` 同 `(ts,role,ip/path/category)` 行——原始 DB 历史表在该过渡秒对同一键只保留第二批（短窗口）计数（轻微少计）；`store.rs` 无任何读取这三表的查询，API 快照/历史/趋势不受影响，`store.stats().write_failures==0`（实跑）。可选后续：当 `now ==` 上次发布 `ts` 时跳过 enqueue 或让 next tick 从下一秒起算；不影响 D05 验收。
- **R-02（info）— `instance.stop` 失败审计既有空缺**：现有代码 `instance.stop` 没有 `failure` 审计调用点（404→仅 log；persist 失败→log_instance_failure+500）；契约 api-contract L612 表列 `instance.stop` 失败 detail ≥`errorCode`。t128 未改该既有行为（非回归、非 D03 范围）；本单「stop 失败若适用」为不适用。可供 PM/TSE 决定是否另立后续单，不影响 D03 关闭。
- **R-03（info）— 工作树已含 t130 并行改动**：t128 定稿后 t130 自 21:36 起改了 `logging/store.rs`、`layer.rs`、`subscriber.rs`、`bootstrap.rs`、`wp11_e2e.rs`、`httpx-proxy/listener.rs`、`httpx-tunnel/server.rs`、`tunnel_e2e.rs`、新增 `qa_f122_structured_fields.rs`、`README.md`；本评审按 21:34:23 冻结快照（t128 定稿哈希）进行，t130 交 t131。若需复核 t128 文件，可据 §3 快照/哈希或 manifest 还原/对照。
- **R-04（info）— 单次工具链通过≠无偶发**：SE 主工具链（含 `test-metrics` 与 `workspace`）单次全过，但 flake 复跑证明新测试单次通过率约 73%；后续 PM/QA/TSE 验证请以修复后的版本为准。

---

## 7. 后续门禁（不代签）

1. **backend-control2（t128 修复 owner）**：按 §4.4 F-129-01 requiredFix 仅修改 `crates/httpx-metrics/tests/service_contract.rs` 的计时基线（产品代码不改）；重跑 `test -p httpx-metrics`、`test --workspace` 并重复新测试 ≥15–20 次确认 0 失败；回报修订文件哈希/测试计数。
2. **SE 复核关闭 F-129-01**：核对修订 diff 仅测试基线、重复运行证据；关闭后本 t129 可改判 pass（产品 D03/D04/D05 已复核通过）。
3. **PM**：待 t129 关闭（以及 t122/t127 结果、t131 等其它门禁）后统一重建 release、冻结新 RC（不复用旧 `c280…/7a05…`）；更新 QA 复测 release。
4. **QA（qa-auth）/TSE**：在新 RC 上复跑 QA-AUTH 非 UI/UI 套件（重点 D03 start 失败审计 reason、D04 logs/audit `[ts,ts]`、D05 1→3 热更新 ≤2s、disabled 恢复计数）与 Rust 工具链；TSE 独立验证/Java 差分重跑；PM 最终验收（三签齐全；本记录仅 SE 签 1 否决/退回）。

---

## 8. 结论

**SE 独立评审结论（t129）：`needs_revision` / findings 退回（不签 pass）。** D03、D04、D05 三项**产品修复**经代码审阅、独立单测、真实 debug e2e 与隔离工具链复跑确认**正确、可关闭（SE 侧）**；范围合规、release/origin/契约/QA 测试未触碰。**唯一阻断项 F-129-01（medium）**：t128 新增的 `crates/httpx-metrics/tests/service_contract.rs::interval_hot_changes_update_snapshot_immediately_and_reschedule_ticks` 因 L501–514 的计时基线假设而偶发失败（SE 重复 15 次失败 4 次，均 `service_contract.rs:507`，`36.7–69.0ms`）；修复仅需调整该测试基线（产品代码无需返工），修复并复跑稳定后交 SE 复核即可关闭。SE 不代签 QA 复测、TSE 验证与 PM 最终验收。