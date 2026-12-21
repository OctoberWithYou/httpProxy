# WP-TSE-JAVADIFF 阶段 A 交接 — Java 基线构建与最小真实 Server+Client 冒烟

- Run ID：`20261221-1350-t104-java-baseline`
- 日期：2026-12-21（Asia/Shanghai）；任务：`t104`（TSE / attempt 1）
- 定位：**仅阶段 A**：只读 `origin` → 临时副本构建旧 Java 基线 → 真实 Server+Client 最小冒烟，供后续阶段 B 与 Rust 正式差分复用。**不是 R-161 最终实跑，不是最终 PASS/门禁结果**（`smoke-result.json` 中 `stage_a_result=BASELINE_SMOKE_OK` 仅指阶段 A 基线可运行）。
- 源基线：`D:\proxy\origin`，HEAD `d64ae14ab4fcba4422797012d37c149a50881614`；前后 `git status --porcelain`/`git diff --stat` 空，`origin_guard.py` **CLEAN**；64 个源码文件复制到 `%TEMP%\httpx-java-diff-20261221-1350-t104\java-origin`（排除 `.git/.gradle/build`），逐文件 SHA-256 见 `copy-manifest-sha256.txt`。
- 最终状态：**Java 基线（旧版）已真实构建并成功冒烟：10/10 checks PASS**（真实 Java Server + Client + 自签 TLS + 真实本地 HTTP 目标，经旧 HTTPS 代理 200 并返回目标 body）。临时副本/缓存/运行目录已清理；可复用产物保留在本目录 `baseline/`。

## 1. 环境版本（详见 `versions-and-origin.txt`）

| 项 | 值 |
|---|---|
| OS | Windows 11 10.0.26200 |
| Java / javac | Oracle GraalVM 21.0.8+12.1（`java version "21.0.8"` / `javac 21.0.8`） |
| Gradle（实际使用） | 系统 `D:\user\application\gradle9\gradle-9.0.0\bin\gradle.bat`，**Gradle 9.0.0**；`GRADLE_USER_HOME` 强制隔离到临时目录（覆盖环境原值 `D:\user\application\phone\gradle`，未写入用户原缓存/未写 origin） |
| Node / Python | Node v24.13.0 / Python 3.13.15 |
| Rust（记录） | rustc 1.100.1 (20ddd0171 2026-11-25) / cargo 1.100.1（经 `CARGO_HOME`/`RUSTUP_HOME` 固定工具链） |
| 副本源 commit | origin HEAD `d64ae14ab4fcba4422797012d37c149a50881614`（副本无 `.git`；`build.gradle` sha256 `4a36cb0478a7e8e47fa01f515ad69acbad47825e5b0d40550fe889e60d2106d8`（见 manifest）；64 文件 SHA-256 全量记录） |

## 2. 构建（临时副本内；origin 零写入）

构建目录：`%TEMP%\httpx-java-diff-20261221-1350-t104\java-origin`（已删除），`GRADLE_USER_HOME=%TEMP%\httpx-java-diff-20261221-1350-t104\gradle-home`，项目缓存 `…\gradle-project-cache`。所有依赖下载与 Gradle 缓存均在临时目录。

关键命令（cwd = 临时副本 `java-origin`）：

```powershell
$env:GRADLE_USER_HOME = "$tmp\gradle-home"
& 'D:\user\application\gradle9\gradle-9.0.0\bin\gradle.bat' --no-daemon --console=plain --project-cache-dir "$tmp\gradle-project-cache" build
# exit 1（156.3s）：仅因 :spotlessJavaCheck FAILED（原基线格式化与 Spotless 8.11.0/google-java-format 不一致；
#   日志：java-build.log）。此前 :compileJava/:jar/:assemble 均成功执行；不是编译失败，未执行 test。
& 'D:\user\application\gradle9\gradle-9.0.0\bin\gradle.bat' --no-daemon --console=plain --project-cache-dir "$tmp\gradle-project-cache" jar
# exit 0（35.4s；:compileJava/:jar UP-TO-DATE）：BUILD SUCCESSFUL；产出 build\libs\httpProxy-1.0-SNAPSHOT.jar 21,157,627 B
```

- **构建产物（可复用，归档于 `baseline/http-proxy.jar`）**：**21,157,627 B / SHA-256 `9fc33d83a141a72844c8e9bc7b7ff15180679c401a6f5808dc4c5ffb859c085a`**；fat jar（`jar` 任务打包 runtimeClasspath，Main-Class `com.httpproxy.HttpProxyApplication`，含 zstd-jni/sqlite-jdbc/log4j2/slf4j 等）。
- **交接要点（构建）**：原 `gradlew.bat` 包装器要求 Gradle **8.4** 下载（临时 GRADLE_USER_HOME 无缓存）；本任务使用系统 Gradle 9.0.0 + 临时 GRADLE_USER_HOME 成功编译。后续 B 若复用 `baseline/http-proxy.jar`，**无需再构建**；若要重建，使用 `gradle … jar`（或 `build -x spotlessCheck`），不要因原基线既有 `spotlessJavaCheck` 格式告警误判编译失败；不要运行 `spotlessApply` 修改 origin/副本用于基线的源码（会改变基线）。依赖下载已成功（Maven Central/plugin portal 可达；缓存已隔离清理）。
- 注意：`gradle build` 全量未运行 `test`（任务图中 `spotlessJavaCheck` 先失败）；本阶段验收是编译 Server+Client + 真实运行冒烟，不声称基线 `gradlew build/test` 全绿。

## 3. 可复用基线文件（`baseline/`）

| 文件 | 大小 | SHA-256 | 说明 |
|---|---|---|---|
| `baseline/http-proxy.jar` | 21,157,627 | `9fc33d83a141a72844c8e9bc7b7ff15180679c401a6f5808dc4c5ffb859c085a` | 原基线构建产物（未改源码） |
| `baseline/keystore.jks` | 2,248 | `d9431cefc9ec799510079389560ba35598652c4dc84ba6e7510a1493f321d16c` | 临时测试 JKS（alias `httpProxyCert`，storepass/keypass `changeit`，RSA 2048，365 天，CN=localhost/OU=Development/O=HttpProxy/L=City/ST=State/C=CN）；仅临时/证据用，勿用于生产 |
| `baseline/ip-whitelist.txt` | 0 | `e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855` | 空文件 → 旧版 `IpWhitelist` **disabled（放行全部）**；origin 默认文件仅允许 `121.15.186.83`，会导致 127.0.0.1 被 403，故临时副本必须覆盖为空/含 127.0.0.1 |
| `baseline/compression-level.txt` | 8 | `d6ee1c2b7dfad4f349d358418e69b3e226581354f911d8292deb7662673266bd` | `level=3\n`（旧版读取 cwd；日志 `压缩级别已更新: 12 -> 3, 窗口=512KB`） |
| `baseline/smoke_driver.py` | 16,489 | `cb7120f9afe033c1e15c5a63bc0f73358d65da2daecbd2b320cc67d2cc854458` | 阶段 A 可复用真实冒烟驱动（Python 3.13 标准库；见 §3.1） |

`keystore.jks` 生成命令（在临时目录/基线准备目录执行；显式 `-storetype JKS`，匹配旧代码 `KeyStore.getInstance("JKS")`）：

```powershell
& "$env:JAVA_HOME\bin\keytool.exe" -genkeypair -alias httpProxyCert -keyalg RSA -keysize 2048 -validity 365 `
  -storetype JKS -keystore keystore.jks -storepass changeit -keypass changeit `
  -dname "CN=localhost, OU=Development, O=HttpProxy, L=City, ST=State, C=CN" -noprompt
```

旧版要求（代码核对 `HttpServerProxy.java`/`Server.java`/`Client.java`）：
- Server 与 HTTPS 入口都在 **当前工作目录** 读取 `keystore.jks`（`JKS`、密码 `changeit`）；HTTPS 代理与隧道共用同一证书。
- Client **无条件信任服务端证书**（trust-all，无 truststore 参数/文件）；TLS 协商 TLSv1.3（本机实测）。
- `ip-whitelist.txt`、`compression-level.txt` 均在 **cwd**；缺失时旧版会创建模板；白名单为空文件 → disabled（放行全部）。
- 运行时 `metrics.log`、`metrics/metrics.db` 等写到 cwd（旧版监控）；本次冒烟运行约 3–5s，未等 10s 首次面板落盘。
- Server 启动顺序：先起 SSL 隧道端口（`Server.start`），HTTPS 入口 `HttpServerProxy.start()` 阻塞在 `Single.waitTcpConnect()` 直到**首个 Client 完成隧道握手**后才真正 `HTTPS Proxy started on port`。必须先启动 Server，再启动 Client，再轮询 HTTPS 就绪日志。

### 3.1 驱动用法（B 可复用）

```powershell
# 临时工作目录自动复制 baseline/ 四件套（jar/keystore/configs）；动态选空闲 https/tcp/target 端口
python D:\proxy\new\docs\reviews\evidence\java-diff\20261221-1350-t104-java-baseline\baseline\smoke_driver.py `
  --baseline-dir D:\proxy\new\docs\reviews\evidence\java-diff\20261221-1350-t104-java-baseline\baseline `
  --work-dir C:\Users\44380\AppData\Local\Temp\<your-run-work-dir> `
  --result-json D:\proxy\new\docs\reviews\evidence\java-diff\<run-id>\smoke-result.json
```

- 驱动 Python 标准库启动本地 HTTP 目标（127.0.0.1 动态端口，确定性 body `JAVA-DIFF-A-TARGET-OK:<method>:<path>` + 记录命中/请求头），依次启动真实 `java -jar http-proxy.jar server <httpsPort> <tcpPort>` 与 `java -jar http-proxy.jar client 127.0.0.1:<tcpPort> http 127.0.0.1:<targetPort>`（cwd=work-dir，清除 HTTP(S)_PROXY/ALL_PROXY/NO_PROXY），等待日志就绪后用 Python `http.client.HTTPSConnection`（未校验证书）经旧 HTTPS 代理发送请求并核验状态/body/目标命中/日志，`finally` 用 `taskkill /PID <own-pid> /T /F` 清理自己的进程并验证端口可重绑、进程退出。`result.json` 记录 checks/命令/端口/日志摘录/日志哈希/清理结果。
- 本次最终运行实际值（最终 `smoke-result.json`）：`httpsProxy=3533`、`tcpTunnel=3534`、`target=3535`；Server PID 33136、Client PID 34196（清理后均 poll=1、https/tcp 端口可重绑）；请求 `GET /smoke`（origin-form）→ **HTTP 200 OK**，body **`JAVA-DIFF-A-TARGET-OK:GET:/smoke`**；目标命中 `GET /smoke`，收到 `X-jd-smoke: t104-java-baseline`（Java HttpClient 还带 h2c Upgrade 头，目标按 HTTP/1.1 正常响应）；耗时约 201.7 ms。
- 命令/参数按旧版真实用法：`java -jar http-proxy.jar server <httpsPort> <tcpPort>`；`java -jar http-proxy.jar client 127.0.0.1:<tcpPort> http 127.0.0.1:<targetPort>`（args: role client、proxyIp:port、schema、targetHost、targetPort）。旧版不需要也不接受额外 profile/config 文件参数。
- 旧版日志关键证据（`smoke/server.log`、`smoke/client.log`）：`SSL Server started on port 3534`；`Client connected from /127.0.0.1 | Protocol: TLSv1.3 | Cipher: TLS_AES_256_GCM_SHA384`；`HTTPS Proxy started on port 3533`；`Received GET request for /smoke`；客户端 `SSL Handshake completed successfully!`、`Protocol: TLSv1.3`、`Server Principal: CN=localhost,...`。清理时 Server 日志的 `Connection reset` 是强制结束 Client 的正常清理伪影，非冒烟失败。

## 4. 阶段 A 发现/对阶段 B 的关键提示

1. **旧 Java HTTPS 代理只接受 origin-form 请求目标**：`HttpSerializer.serializeRequest` 使用 `exchange.getRequestURI().toString()`，Client `HttpClientProxy.buildTargetUrl(path)` 再拼 `schema://targetHost:targetPort + path`。若客户端向旧 HTTPS 代理发送 absolute-form `GET http://127.0.0.1:<target>/smoke HTTP/1.1`，旧服务端把整个绝对 URL 当 path 传给 Client → `http://127.0.0.1:7138http://127.0.0.1:7138/smoke` → `IllegalArgumentException: unsupported URI` → 旧代理返回 **HTTP 500 空体**、目标未命中（首次运行已留存 `first-run-500/` 与 `smoke-result-first-run-500.json`）。改为向旧 HTTPS 代理发送 **origin-form `GET /smoke HTTP/1.1`**（仍为真实 TLS 到旧 HTTPS 代理）后即 200 并通过（最终 `run-a3` 10/10）。**B 的栈驱动必须按旧版真实用法使用 origin-form 驱动 Java（或按差异码另行记录），不得将首次 500 误当环境失败；也不能把 origin-form/absolute-form 的旧行为误判成 Rust 回归**。
2. `gradle build` 在当前工具链会因原基线既有 `spotlessJavaCheck` 格式告警失败（非编译错误）；用 `gradle jar` 成功产出。若 B 复用 `baseline/http-proxy.jar` 可完全跳过构建。
3. 旧版 HTTPS 启动依赖首个 Client 隧道连接；启动/等待顺序必须 Server → Client → 等 `HTTPS Proxy started on port <httpsPort>`；不要先等 HTTPS 再起 Client（会死锁等待）。
4. 临时 keystore 必须 `-storetype JKS`（旧代码 `KeyStore.getInstance("JKS")`）；Client 信任全部证书，无需 truststore。白名单/压缩配置文件必须在 cwd；空白名单=放行全部。不要用 origin 默认 `ip-whitelist.txt`（只允许 `121.15.186.83`）。
5. 清理时按自有 PID `taskkill /T /F` 会令旧 Server 打印 `Connection reset` 异常栈；属清理噪音。需要优雅日志时可在杀掉 Client 前先等若干秒或仅作记录；不影响阶段 A 结论。
6. 本任务**未运行**旧的 `gradle test`/完整 `gradlew build` 全绿，也未做 Rust 对照、45 例矩阵、R-161 报告/最终门禁；这些属后续 B/C 与 PM 流程。原 `origin` 未被写入（只读副本/临时目录中完成全部复制、构建、keytool、运行、日志与清理）。

## 5. 证据索引（均在本目录；哈希见 `evidence-sha256.txt`）

| 路径 | 说明 |
|---|---|
| `baseline/http-proxy.jar`、`keystore.jks`、`ip-whitelist.txt`、`compression-level.txt`、`smoke_driver.py` | 可复用构建产物/临时配置/驱动 |
| `baseline-files.txt`、`evidence-sha256.txt` | 基线/证据 SHA-256 |
| `copy-manifest-sha256.txt`、`copy-meta.txt` | origin 64 文件复制逐字节哈希；源 commit/临时路径记录 |
| `java-build.log` | `gradle build` 完整日志：compile/jar/assemble 成功、`:spotlessJavaCheck FAILED`（exit 1，156.3s） |
| `java-build-jar.log` | `gradle jar` 成功日志（exit 0，35.4s，BUILD SUCCESSFUL） |
| `keytool.log`、`results.txt` | keytool 输出（exit 0）与关键步骤退出码/耗时 |
| `smoke-result.json`、`smoke-run.log`、`smoke/smoke-driver-console.log` | 最终（run-a3）冒烟结果/控制台 10/10 PASS |
| `smoke/server.log`、`smoke/client.log`、`smoke/target-hits.jsonl` | 最终真实 Server/Client 日志与目标命中记录（含 TLSv1.3、转发命中、X-jd-smoke） |
| `smoke/compression-level.txt`、`smoke/ip-whitelist.txt` | 运行 cwd 实际配置副本 |
| `first-run-500/server.log`、`first-run-500/client.log`、`smoke-result-first-run-500.json` | 首次 absolute-form 驱动的旧版 500 诊断（已定位为旧版请求形式要求，非环境/构建失败；保留供 B 参考） |
| `origin-before.txt`、`origin-after.txt`、`origin-guard-before.{log,json}`、`origin-guard-after.{log,json}` | origin HEAD/status/diff 与 `origin_guard.py` CLEAN 前后证据 |
| `versions-and-origin.txt` | OS/Java/Javac/Gradle/Node/Python/Rust/Origin 版本与状态 |

## 6. 清理清单

- Java Server/Client 进程：最终 run-a3 的 PID 33136/34196（及此前 run-a1/a2）由驱动 `taskkill /PID … /T /F` 结束；`Get-Process java` 无残留；端口 3533/3534 清理后可重绑（`smoke-result.json.cleanup.ports_rebindable_after_cleanup` 均 true）。
- 临时目录 `C:\Users\44380\AppData\Local\Temp\httpx-java-diff-20261221-1350-t104`（java-origin 副本、gradle-home、gradle-project-cache、run-a1/a2/a3）在证据归档后删除；本目录保留可复用 jar/keystore/config/driver/logs/JSON（见上方证据索引）。
- `origin`：前后 `origin_guard.py` **CLEAN**、HEAD `d64ae14ab4fcba4422797012d37c149a50881614`、status/diff 空；未在 origin 内运行 gradle/keytool/java 或写任何文件（原 `.gradle`/`build` 未触碰）。
- TSE 写入范围仅 `new/docs/reviews/evidence/java-diff/20261221-1350-t104-java-baseline/**` 与 `%TEMP%\httpx-java-diff-…`；未改 `tests/acceptance/**`、README、模板、生产代码/配置/docs 契约/origin。

*阶段 A 交接完成；R-161 正式差分与最终门禁仍待阶段 B/C。*