# TSE 验证记录 — WP-02 `httpx-tls`（t29 修复后，SE t30 round 2 pass 快照）

| 项 | 内容 |
|---|---|
| 被验证对象 | **WP-02 `httpx-tls`**：服务端 TLS 材料（PEM 加载/校验、自签生成与复用、`TlsAcceptor`）与客户端/目标 TLS 配置（owner：backend-core） |
| 评审轨迹 | `t9` WP-02 实现 → `t27` SE round 1 `needs_revision`（F-01 medium：自签默认有效期 1975..4096 未按 config 3650 天；F-02 low：README 未记录算法/有效期/恢复策略；F-03 low：损坏/不配对自签错误缺恢复指引；见 [`wp02-httpx-tls-r1.md`](wp02-httpx-tls-r1.md)）→ `t29` repair-round-2 → **`t30` SE round 2 `verdict=pass`**（[`wp02-httpx-tls-r2.md`](wp02-httpx-tls-r2.md)）→ **`t37` TSE 独立验证（本记录；attempt 1，attempt_id `7951d565-b29f-478c-bba5-48b3ca02a70a`）** → PM 最终签署（签 3）**`approved`**（2026-12-21 00:29 +08:00） |
| SE 评审（签 1） | [`wp02-httpx-tls-r2.md`](wp02-httpx-tls-r2.md)（t30 round 2，2026-12-21 00:22:56）：**`verdict=pass`**；t27 F-01/F-02/F-03 全部 **closed**；无新 findings；无回归；WP-02 达到可进入 TSE 独立验证标准。SE 独立复跑：19 tests + 1 doctest passed、fmt/clippy/doc exit 0、tree 无 aws-lc/reqwest、`time 0.3.55` 在树、`Cargo.lock` 36,039 B/157 包/`02ca1b59…` |
| 被验证快照（9 项） | `crates/httpx-tls/Cargo.toml` 1,447 B / `4fde267abe8eff2c1cc9f93ed540ef8afef48d86c96d8f18a32452271a6b16e2`（mtime 00:14:03）；`src/lib.rs` 6,051 B / `e8379fb1b6c08dc96266bca326c250e681d1d4d4592230e85d3b935bc18318c2`（00:15:06）；`src/error.rs` 9,087 B / `2260ac41d72712365152720415732f0f93663f3068dc63270f50c11d8dfbd0bd`（00:14:25）；`src/server.rs` 19,226 B / `3299a47e88eac4703d05056702928a04b89227246fc8d55542aa32cd27878b1e`（00:15:06）；`src/client.rs` 12,230 B / `1d64321a350817b58c64f434362601fcfa615177f1bf23ffc5ddf13ddec2ba3d`（23:53:24，未变）；`tests/tls_helpers.rs` 61,073 B / `6e5f4edd13426f1ce5181cd670a63a006b6c7fb98b73f9aeaab7aac980cedc5a`（00:17:01）；根 `README.md` 24,852 B / `d23e80a6943a9167be80099efca50918dfff0c62a7b6af0c23a933c333b37c3a`（00:15:18）；`Cargo.lock` 36,039 B / `02ca1b59cf892ca863d541baa314a4f33b2e36d7a2f60fe753b3f705560d7f20`（157 个 `name =` 条目；00:14:15）；根 `Cargo.toml` 4,757 B / `1918f5735c84569399377948486dd2aebb565ccf4a8b08a731f8661dad6a2ce7`（22:40:03，未变） |
| 快照冻结核对 | **9/9 大小/SHA-256 与 t29 报告/t30 记录一致**；全部 mtime 早于 t30 评审记录 mtime（00:22:56），**无 t30 后未复审改动**；验证前采集（00:24:35）与验证后复核（00:25:52）**9/9 哈希与字节数一致**（changed=[] missing=[]）；`crates/httpx-tls/` 递归仅 6 文件（无新增/残留文件） |
| `origin` | 验证前后 `git -C D:\proxy\origin status --porcelain` 空、`git diff --stat` 空、`HEAD=d64ae14ab4fcba4422797012d37c149a50881614`（`origin-before.txt` / `origin-after.txt`）；TSE 仅写 `docs/reviews/`（本记录、`review-log.md`、`evidence/t37-wp02/`），未修改 `crates/httpx-tls/**`、`Cargo.lock`、`README.md`、根 `Cargo.toml` 或 `origin` |
| 证据目录 | [`evidence/t37-wp02/`](evidence/t37-wp02/)：`snapshot-sha256.txt`、`pre-snapshot.txt`、`post-snapshot.txt`、`results.txt`、`01-test.stdout.log/.stderr.log`、`02-fmt.*`、`03-clippy.*`、`04-doc.*`、`05-tree.stdout.log`、`05b-tree-normal.stdout.log`、`analysis.txt`、`source-read-01.txt`、`source-read-02.txt`、`origin-before.txt`、`origin-after.txt` |

## 0. 三签状态一览

| 签位 | 角色 | 结论 | 日期 | 依据 |
|---|---|---|---|---|
| 签 1 | SE（代码/架构/质量 review） | **pass** | 2026-12-21 | [`wp02-httpx-tls-r2.md`](wp02-httpx-tls-r2.md)（t30 round 2）：F-01/F-02/F-03 全部 closed，无新 findings，无回归 |
| 签 2 | TSE（独立验证） | **passed** | 2026-12-21 | 本记录 §3：9/9 快照前后一致；`test -p httpx-tls` 19 passed + 1 doctest；fmt/clippy/doc exit 0；tree 无 aws-lc/reqwest、time 0.3.55 仅有效期用途、x509-parser 仅 dev；F-01/F-02/F-03 独立复核通过；origin 未改 |
| 签 3 | PM（最终签署） | **approved** | 2026-12-21 00:29（+08:00） | PM 核对 owner 自检（t29）、SE t30 pass、TSE t37 passed 与最终 9 项快照；独立只读复核 9/9 哈希与字节数一致（`ok=9 bad=0 missing=0`）；`origin` 工作区干净、HEAD 未变；无未关闭 blocker/high/medium finding；TSE 未代签 |
| WP-02 门禁结论 | — | **PASSED（三签齐全，WP-02 正式通过）** | 2026-12-21 00:29（+08:00） | SE pass + TSE passed + PM approved；观察项 O-1/O-2/O-3 为非阻断，按记录承接 WP-11/后续 |

## 1. Owner 自检（t29，前置材料）

- 自检任务 `t29` repair-round-2（owner：backend-core，status=completed）：关闭 t27 round 1 的 F-01（medium）/F-02（low）/F-03（low）；t29 输出列出根因、修复点、文件哈希、命令结果、依赖理由（`time` 0.3 direct 仅用于有效期，SE 预批准；`x509-parser` 仅 dev）。
- **F-01**：`generate_and_store_self_signed` 显式设置 `not_before = now_utc - 5min`、`not_after = now_utc + 3650 days`（`time::OffsetDateTime::now_utc()`；常量 `SELF_SIGNED_VALIDITY_DAYS=3650`、`SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES=5`）；新增 `self_signed_certificate_validity_is_3650_days`（测试 18→19）+ `assert_self_signed_validity`（x509-parser 解析）；`Cargo.toml` 直接声明 `time = "0.3"`；cargo 自动更新 `Cargo.lock`（36,039 B/157 包/`02ca1b59…`）。
- **F-02**：根 `README.md` TLS 证书小节扩为 3 子条目（配置来源与只读校验；自签 ECDSA P-256/PKCS#8/0600 或 ACL/SAN/3650 天/回拨 5 分钟；生成/复用/恢复），其余未动。
- **F-03**：`TlsError::InvalidSelfSigned { cert_path, key_path, reason }`（Display 含两路径、原始原因与“同时删除这两个文件后重试以重新生成…（不会自动覆盖已有文件）”）；`load_or_generate_self_signed` 的 `(Some,Some)` 已存在分支 `map_err` 包装；新增 `assert_self_signed_recovery_guidance` 与 `damaged_self_signed_material_is_never_overwritten` 四情形断言。
- TSE 在本记录 §3 独立复跑命令并逐段阅读实现/测试/README/config 核对，未直接采信 t29 或 t30 文字。

## 2. SE 代码/架构/质量 review（签 1）

- [`wp02-httpx-tls-r2.md`](wp02-httpx-tls-r2.md)（t30 round 2，2026-12-21）：**`verdict=pass`**；F-01/F-02/F-03 全部 closed；无新 findings；无回归；RQ-01…RQ-15 适用项通过。SE 独立复跑：`test -p httpx-tls` exit 0（19 passed + 1 doctest）、fmt/clippy/doc exit 0、tree（aws-lc=0、reqwest=0；rcgen 0.14.12、rustls 0.23.49、ring 0.17.14、tokio-rustls 0.26.6、time 0.3.55；x509-parser 仅 dev）、`Cargo.lock` 36,039 B/157 包/`02ca1b59…`、7 文件哈希与 t29 报告一致；`origin` 未改。
- SE 建议 TSE 复核项：7 文件 + `Cargo.lock` 哈希与 t29 一致、无 t30 后未复审改动；test（19+1）、fmt/clippy/doc、tree；`self_signed_certificate_validity_is_3650_days` 断言与 `damaged_self_signed_material_is_never_overwritten` 指引断言；README TLS 小节；origin 未改；结论写入 TSE 验证记录。本记录 §3 已逐项执行。
- SE 观察（非 finding、不阻断，转述供知悉）：① `server.rs` 模块文档 L12-15 前句列举原始错误类、后句说明包装，措辞略有重复/先后歧义，语义由后句与代码明确；② 共享 `Cargo.lock` 含其他并行 WP 依赖变化，TSE 以届时快照核对；③ `time` 为 crate 专用依赖、SE 预批准，WP-11 收口时可选迁入根 `[workspace.dependencies]`（不强制）。

## 3. TSE 独立验证（签 2）

### 3.1 结论

**TSE 独立验证结论：`passed`（签 2）。** 在 SE t30 pass 覆盖的 WP-02 快照（9 项：7 个 WP-02 相关文件 + `Cargo.lock` + 根 `Cargo.toml`）上，TSE 于 2026-12-21 00:24–00:26（+08:00）独立复跑 `test -p httpx-tls`、fmt、clippy、doc、tree（含 normal 树），并逐项复核 F-01/F-02/F-03 实现、测试断言合理性、README/config 一致性与代码质量。**全部通过，无阻断 finding；9/9 快照前后哈希一致、origin 未改。** 本结论为签 2，不代签 SE/PM；WP-02 须 PM 最终签署（签 3）后方为通过，也不代表任何 R-xx 已通过。

### 3.2 验证环境与快照绑定

- 环境：`D:\proxy\new`，Windows PowerShell 5.1；Rust 命令经官方 `scripts\cargo.ps1` 子进程形式（真实工具链 `D:\user\application\.cargo`/`.rustup`；cargo 1.100.1 工具链，同 M0/t21 环境）；Node/Python 未参与本 WP 验证。
- 快照（9 项，大小/SHA-256/mtime 见首表与 `snapshot-sha256.txt`）：与 t29/t30 记录逐项一致；所有 mtime ≤ 00:17:01 < t30 评审记录 00:22:56；验证后 00:25:52 复核 9/9 未变（`post-snapshot.txt`）；`crates/httpx-tls/` 递归 6 文件无新增。
- `origin`：验证前后 status/diff 空、HEAD `d64ae14ab4fcba4422797012d37c149a50881614` 未变。

### 3.3 独立复跑命令与结果（日志 `docs/reviews/evidence/t37-wp02/`，`results.txt` 汇总）

| 序 | 命令（`D:\proxy\new`） | 退出码 | 实测关键输出 | 证据 |
|---|---|---|---|---|
| 01 | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\cargo.ps1 test -p httpx-tls` | **0** | 集成测试 `Running tests\tls_helpers.rs`：**`running 19 tests` → `19 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.20s`**（含 `self_signed_certificate_validity_is_3650_days ... ok`、`damaged_self_signed_material_is_never_overwritten ... ok`、`self_signed_generation_sans_pkcs8_and_reuse_without_overwrite ... ok`、`partial_self_signed_pair_is_rejected_without_writing ... ok`；原 18 项全部保持通过）；lib unittests `running 0 tests`；Doc-tests `httpx_tls`：**`running 1 test` → `1 passed; 0 failed`（`lib.rs - (line 35) - compile ... ok`）**；无 FAILED/ignored | `01-test.stdout.log` / `.stderr.log` |
| 02 | `... scripts\cargo.ps1 fmt -p httpx-tls -- --check` | **0** | stdout/stderr 均空（无 diff） | `02-fmt.*.log` |
| 03 | `... scripts\cargo.ps1 clippy -p httpx-tls --all-targets -- -D warnings` | **0** | stderr 仅 `Finished dev profile [unoptimized + debuginfo] target(s) in 0.29s`；**0 warning / 0 error** | `03-clippy.stderr.log` |
| 04 | `set "RUSTDOCFLAGS=-D warnings" && ... scripts\cargo.ps1 doc --no-deps -p httpx-tls` | **0** | stderr：`Finished dev profile ... in 0.41s`、`Generated D:\proxy\new\target\doc\httpx_tls\index.html`；**无 warning**（`#![warn(missing_docs)]` 下新增 `InvalidSelfSigned` 变体/字段文档齐全） | `04-doc.stderr.log` |
| 05 | `... scripts\cargo.ps1 tree -p httpx-tls --prefix none` | **0** | 115 行；**`aws-lc` 0 匹配、`reqwest` 0 匹配**；`rcgen v0.14.12`、`rustls v0.23.49`、`ring v0.17.14`、`tokio-rustls v0.26.6`、`rustls-native-certs v0.8.5`、`rustls-pemfile v2.2.0`、`thiserror v2.0.21`、**`time v0.3.55`**、`tokio v1.54.2`（dev；亦经 tokio-rustls 传递）；`x509-parser v0.18.1`（见 05b 仅 dev） | `05-tree.stdout.log` |
| 05b | `... scripts\cargo.ps1 tree -p httpx-tls -e normal --prefix none` | **0** | 49 行；normal 树含 rcgen/rustls/ring/tokio-rustls/rustls-native-certs/rustls-pemfile/thiserror/time/tokio（传递）；**`x509-parser` 不在 normal 树**（仅 dev-dependency）；`aws-lc`/`reqwest` 0 | `05b-tree-normal.stdout.log` |
| — | 日志/源码静态分析（tests 计数、tree 依赖、time 用法、unwrap/TODO/unsafe/PEM 字面量、README vs config 检查） | 0 | `analysis.txt`：`test` 日志 19 集成 + 1 doctest ok、0 failed/ignored；time 仅 `server.rs:299-301` 有效期（+ 测试采集时间）；生产源码 0 处 unwrap/expect/panic/TODO/todo!/unimplemented!/dbg!/println!/eprintln!；`#![forbid(unsafe_code)]` 且 `unsafe {` 0；`#![warn(missing_docs)]`；`BEGIN PRIVATE KEY` 在 src 0 处；`README_CONFIG_CONSISTENCY OK` | `analysis.txt` |

### 3.4 F-01 复核：自签有效期 3650 天（实现 + 测试断言合理性）

- **实现**（`src/server.rs`）：常量 `SELF_SIGNED_VALIDITY_DAYS: i64 = 3650`、`SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES: i64 = 5`（L51-53，带 config.md §8 与 why 注释）；`generate_and_store_self_signed`（L296-301）：
  `let now = time::OffsetDateTime::now_utc(); params.not_before = now - time::Duration::minutes(SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES); params.not_after = now + time::Duration::days(SELF_SIGNED_VALIDITY_DAYS);`
  注释说明 rcgen 默认 1975-01-01..4096-01-01 必须显式覆盖、回拨容忍时钟偏差、仅新生成计算、已有文件复用不重算。该函数**仅**在 `load_or_generate_self_signed` 的 `(None, None)` 分支调用（L165-168，`generated_self_signed=true`）；`(Some, Some)` 已存在分支（L140-151）仅 `validate_and_build(... false)` 校验复用、不写入、不重算；`write_new_file` 用 `OpenOptions::create_new(true)`（L324-359）保证绝不覆盖已有文件；写入失败回滚本次新建文件（L315-319、L350-357）。
- **测试运行**：`self_signed_certificate_validity_is_3650_days` 已在 `test -p httpx-tls` 中实际执行通过（19 passed 之一）；另见 `analysis.txt` 逐名核对。
- **断言合理性审阅**（`tests/tls_helpers.rs` `assert_self_signed_validity` L332-393、测试 L495-533）：
  - 测试紧邻 `load_or_generate_server_tls(None,None,&data_dir)` 前后采集 `time::OffsetDateTime::now_utc().unix_timestamp()`（`captured_before`/`captured_after`），并断言首次 `generated_self_signed == true`；不写死具体日期。
  - 用 `x509_parser::X509Certificate::from_der` 解析证书 DER，要求仅一张证书、无尾随字节；读取 `validity().not_before/not_after` 的 Unix 时间戳。
  - ① `notBefore ≤ captured_after + 300s`（不晚于采集时刻 +5 分钟）；② `notBefore ≥ captured_before - 300s - 120s` 且 `notBefore ≤ captured_after - 300s + 120s`（约等于生成时刻 −5 分钟；**rcgen 默认 1975 年必然失败**）；③ `notAfter > captured_after` 且落在 `[captured_before + 3650d - 120s, captured_after + 3650d + 120s]`（约等于生成时刻 +3650 天；**默认 4096 年必然失败**）；④ `|(notAfter - notBefore) - 3650d| ≤ 1 day`（含 5 分钟回拨）；⑤ 由 `notAfter - 3650d` 还原生成时刻 `generated_at`，断言 `|(generated_at - notBefore) - 300s| ≤ 2s` 且 `generated_at` 在采集窗口 ±120s 内。容差 120s 仅用于调度/时钟抖动，不掩盖默认值错误（1975/4096 偏差约 45–2070 年）；无 flaky 风险。
  - 复用断言：第二次 `load_or_generate_server_tls(None,None,&data_dir)` 断言 `generated_self_signed == false`、cert/key 路径相同、磁盘 cert 与 key 字节逐字节等于复用前、`cert_pem` 完全相同，并再次 `assert_self_signed_validity` → **复用不重写、不刷新有效期**。
- **结论**：F-01 实现、测试断言与运行结果一致，合理且严格；**关闭（closed）**。

### 3.5 F-02 复核：README TLS 小节 ↔ 实现 ↔ `config.md` §8

- `README.md` L208-211（TLS 证书小节，3 子条目，WP-02 已实现）记录：① 配置来源 `tlsCertFile`+`tlsKeyFile` 成对 PEM（PKCS#8/PKCS#1/SEC1）、相对 `dataDir`/绝对路径、只读加载校验、失败不改写；② 自签材料 `<dataDir>/tls/self-signed.{crt,key}`、**固定 ECDSA P-256**（rcgen ring 后端）、私钥 **PKCS#8 PEM**、Unix `0600`/Windows dataDir ACL、SAN `DNS:localhost`/`IP:127.0.0.1`/`IP:::1`、**3650 天**（`notBefore`=生成时 UTC 回拨 5 分钟、`notAfter`=生成时 UTC+3650 天）；③ 生成/复用/恢复：仅两文件都不存在才生成、已存在且合法配对则复用（不重写/不覆盖/不刷新有效期）、仅存其一报错不补写、损坏或不配对报错并提示**同时删除 `self-signed.crt` 与 `self-signed.key` 两个文件后重试重新生成**（不自动覆盖/重建）；三面共用材料 ring/TLS 1.3/1.2/不要求客户端证书。
- 实现核对：`SELF_SIGNED_SAN = ["localhost","127.0.0.1","::1"]`（L37-39）、`KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)`（L276）、`key_pair.serialize_pem()` 为 PKCS#8 PEM（L310-312）、`create_new`+Unix 0600/Windows 注释（L324-342）、`(None,None)` 生成 / `(Some,Some)` 复用 / `(Some,None)|(None,Some)` `PartialSelfSigned`（L140-169）、损坏或不配对 `InvalidSelfSigned` 指引（L140-151，error.rs L103-119）、`build_server_config` ring+TLS1.3/1.2+`with_no_client_auth`（L202-221）——与 README 陈述逐条一致。
- `docs/config.md` §8（L358-368）：「配置来源」PEM 链/私钥格式/相对路径与绝对路径/自签路径；「自动生成」rcgen ring 后端、SAN 三项、有效期 3650 天、密钥 ECDSA P-256（或 RSA 2048，**实现固定并在 README 记录** → README 已记录 ECDSA P-256）、PEM 落盘 Unix 0600、已存在有效复用、存在但无法解析/配对启动失败提示删除两文件；「校验」保存/启动校验与不返回私钥；「使用面」管理/实例代理/隧道共用材料等。README 与 config §8 无冲突；机器核对 13 项全 True（`README_CONFIG_CONSISTENCY OK`，`analysis.txt`）。
- **结论**：F-02 **关闭（closed）**。

### 3.6 F-03 复核：损坏/不配对自签的四情形恢复指引、不泄露 PEM、不覆盖原文件

- **错误类型**（`src/error.rs` L103-119）：新增 `TlsError::InvalidSelfSigned { cert_path, key_path, reason }`，变体/字段文档完整；`#[error(...)]` Display 精确包含：`自签 TLS 材料无效或不匹配（证书 {cert_path}，私钥 {key_path}）: {reason}；请确认这两个文件的来源，或同时删除这两个文件后重试以重新生成自签材料（不会自动覆盖已有文件）`——含两文件路径、原始原因、**同时删除两个文件后重试重新生成**指引与不自动覆盖声明。
- **触发范围**（`src/server.rs` L140-151）：仅 `(Some(cert), Some(key))` 已存在自签分支将 `validate_and_build(... false)` 的错误 `map_err` 包装为 `InvalidSelfSigned`；`reason = err.to_string()`（原始 `InvalidCertificatePem`/`InvalidPrivateKeyPem`/`InvalidMaterial` 等仅含路径/库原因，不含 PEM/私钥；`error.rs` 各变体文档注明不含私钥内容）；配置 PEM 路径的 `validate_server_tls_pair` 不包装，保持字段错误映射；`(Some,None)/(None,Some)` `PartialSelfSigned`、`(None,None)` 生成、写入/回滚路径行为未变。
- **测试运行**：`damaged_self_signed_material_is_never_overwritten` 实际执行通过（19 passed 之一）。测试（`tests/tls_helpers.rs` L600-690）覆盖四情形：A 证书文件损坏（非 PEM，错误保留关键词「不包含任何 PEM 证书」）；B 合法但换成另一对自签私钥（不配对，保留「不匹配」）；C 私钥 PEM 语法损坏（保留「不是有效的 PEM」）；D 合法但换成另一张证书（不匹配）。四情形均调用 `assert_self_signed_recovery_guidance`（L397-432）：断言变体 `InvalidSelfSigned`、两路径与传入路径相等、`reason` 非空、Display 含「自签 TLS 材料无效或不匹配」「同时删除」「重新生成」、`assert_secret_free(err)`；随后断言损坏/不匹配文件及配对另一文件**字节保持原样**（未被覆盖/重建，含 `other_key_bytes`/`other_cert_bytes`/`malformed_key` 等）。
- **静态核对**：生产 `src/*.rs` 中 `BEGIN PRIVATE KEY` 字面量出现 0 处；Display 仅拼接路径与已脱敏原因；`write_new_file` 的 `create_new` 与回滚逻辑保证不覆盖。**结论**：F-03 **关闭（closed）**。

### 3.7 代码质量、依赖与范围抽查

- **代码质量**（`analysis.txt` + `source-read-01/02.txt`）：`src/lib.rs` `#![forbid(unsafe_code)]` 存在、`unsafe {` 0；`#![warn(missing_docs)]` 配合 `RUSTDOCFLAGS=-D warnings` doc exit 0；生产 `src/*.rs` 中 `unwrap()/expect(/panic!(/TODO/FIXME/todo!(/unimplemented!(/dbg!(/println!(/eprintln!(` 非注释命中 **0**；错误全部为 `thiserror` 类型化变体并带文档/原因；模块/函数文档与 why 注释（rcgen 默认有效期覆盖原因、回拨容忍、复用不重算、InvalidSelfSigned 包装原因、create_new 回滚、私钥保护）齐全；命名清晰（`SELF_SIGNED_VALIDITY_DAYS`、`SELF_SIGNED_NOT_BEFORE_SKEW_MINUTES`、`InvalidSelfSigned`、`assert_self_signed_validity`、`assert_self_signed_recovery_guidance`）；无占位/调试残留/被注释代码（`server.rs` 模块文档一处重复措辞属 SE t30 已记录的非阻断观察，语义由后句/代码明确）。
- **依赖边界**：`tree -p httpx-tls`（115 行）与 normal 树（49 行）均 **0 aws-lc / 0 reqwest**；`x509-parser v0.18.1` 仅 dev（normal 树不含，仅测试解析 SAN/有效期）；`time v0.3.55` 在 normal 树且源码仅在 `server.rs:299-301` 用于 `notBefore/notAfter` 计算（测试用 `std::time` 与 `time::OffsetDateTime::now_utc()` 采集时间，无其他业务用途）；`tokio` 为 dev 直接依赖 + 经 tokio-rustls 传递（TLS acceptor 所需），**“无 tokio 泄漏进协议层”不适用于本 crate**；`Cargo.lock` 36,039 B/157 包/`02ca1b59…` 与 t29/t30 一致（cargo 自动更新，TSE 未改）；根 `Cargo.toml` 未变（`1918f573…`）。
- **范围/秘密**：TSE 仅写 `docs/reviews/`；`crates/httpx-tls/**`、`Cargo.lock`、`README.md`、根 `Cargo.toml`、`origin` 均未改（post-snapshot 9/9 一致）；无新增/残留文件；验证过程仅在 `target/` 产生构建/文档产物；测试使用 `TempDir` 内存/临时目录，不绑端口/不访问外网。

### 3.8 Findings 与观察项

- **阻断/需修复 findings：无（0 条）**。WP-02 `httpx-tls` TSE 验证通过。
- **O-1（观察项，非阻断）**：TSE 独立 `tree -p httpx-tls --prefix none` 输出 115 行（SE t30 记录写 116 行，可能为行尾/计数口径差异）；依赖内容一致（rcgen/rustls/ring/tokio-rustls/rustls-native-certs/rustls-pemfile/thiserror/time；x509-parser 仅 dev；aws-lc/reqwest 0），不影响结论。
- **O-2（观察项，非阻断）**：`time` 为 crate 专用直接依赖（SE 预批准，仅有效期用途）；WP-11 收口时可选迁入根 `[workspace.dependencies]`（不强制，README 已注明）。
- **O-3（观察项，非阻断）**：共享 `Cargo.lock` 含其他并行 WP 的依赖变化；本验证绑定的锁文件快照为 36,039 B/157 包/`02ca1b59cf892ca863d541baa314a4f33b2e36d7a2f60fe753b3f705560d7f20`（与 t29/t30 一致）；后续其他 WP 更新锁文件不属于本 WP-02 快照。

### 3.9 证据索引（`new/docs/reviews/evidence/t37-wp02/`）

- `snapshot-sha256.txt`（9 项 SHA-256/大小/mtime，采集 00:24:35）、`pre-snapshot.txt`（与 t30 对比/无更新改动）、`post-snapshot.txt`（00:25:52 9/9 未变）、`origin-before.txt`、`origin-after.txt`。
- `results.txt`；`01-test.stdout.log/.stderr.log`；`02-fmt.stdout.log/.stderr.log`；`03-clippy.stdout.log/.stderr.log`；`04-doc.stdout.log/.stderr.log`；`05-tree.stdout.log`；`05b-tree-normal.stdout.log`。
- `analysis.txt`（测试/tree/time/静态质量/README-config 检查 + 快照复核）；`source-read-01.txt`（README TLS 小节、server.rs 1-70/120-165/265-315、error.rs 90-130）；`source-read-02.txt`（server.rs 160-200/315-372/190-265、config.md §8、tests validity/recovery/damaged 段）。

## 4. PM 最终签署（签 3）

| 项 | 内容 |
|---|---|
| 结论 | **approved（通过）** |
| 核对材料 | owner 自检（t29）+ SE review pass（t30，[`wp02-httpx-tls-r2.md`](wp02-httpx-tls-r2.md)）+ TSE 验证 passed（本记录 §3，t37）；快照 9 项验证前后哈希一致、无 t30 后改动；无阻断 findings；`origin` 未改；O-1/O-2/O-3 为观察项 |
| 签署人/时间/备注 | PM（项目负责人）于 2026-12-21 00:29 +08:00 完成最终签署（签 3）。签署前 PM 独立只读复核：9 项文件当前 SHA-256 与字节数 `9/9` 与 `evidence/t37-wp02/snapshot-sha256.txt` 一致（`bad=0 missing=0`）；`origin` `git status --porcelain` 为空、HEAD=`d64ae14ab4fcba4422797012d37c149a50881614`。TSE 未代签；`review-log.md` 与 WP-02 状态已同步。本次签署仅对上述 9 项快照有效，后续集成/变更须重走相应评审与验证。 |

## 5. Gate 结论

- **overall：PASSED（三签齐全，WP-02 正式通过，2026-12-21 00:29 +08:00）**。按 `quality-gate.md` v1.0：SE `pass`（t30）+ TSE `passed`（t37）+ PM `approved`（签 3）三签齐全，无阻断 findings，`origin` 未改。WP-02 仅覆盖 `httpx-tls` 的 WP 门禁（TLS 材料加载/自签/客户端配置 helpers），不代表 `httpx-server`/`httpx-client` 集成、任何产品需求（R-xx）、Docker 场景或最终验收通过；观察项 O-1/O-2/O-3 按记录承接 WP-11/后续。
- 验证结论：**TSE 独立验证 passed**（无阻断 findings；O-1/O-2/O-3 非阻断）；后续：PM 最终签署（签 3）→ WP-02 达成。
- 本记录仅覆盖 WP-02 `httpx-tls` 的 WP 门禁（tls 材料加载/自签/客户端配置 helpers），不代表 `httpx-server`/`httpx-client` 集成、任何产品需求（R-xx）、Docker 场景或最终验收通过。

*WP-02 `httpx-tls` 三签记录 · SE（签 1：pass，t30）· TSE（签 2：passed，t37）· PM（签 3：approved，2026-12-21 00:29 +08:00）*
