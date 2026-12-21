# tests/perf — qa-proxy 性能参考基线（TC-K01 / R-137，P2）

所有者：qa-proxy（WBS WP-QA-PROXY）；对应 test-plan v1.1 §7.G / §8.11（TC-K01，P2 仅参考不阻断）。真实性能数值结论须在机器空闲时执行后记录；本目录只提供可执行基线、报告格式与功能正确性门禁。

## 1. 入口

```powershell
Set-Location D:\proxy\new
# 前提：release 二进制已构建（httpx-server.exe / httpx-client.exe）
python tests\perf\run_baseline.py --out tests\artifacts\perf-demo\perf --run-id perf-demo --report tests\perf\baseline-report.md
# 或由 run_profile / 验收编排使用的 Node 入口（薄包装，传递相同参数给 Python 实现）：
node tests\perf\baseline.mjs --out tests\artifacts\perf-demo\perf --run-id perf-demo
# unittest 发现入口（跑完整基线，只断言功能正确性）：
python -m unittest discover -s tests/perf -p "test_*.py" -v
python tests\common\runner.py --start-dir tests/perf --tags perf --run-id perf-demo
```

退出码：`0` 基线完成且功能正确性门禁通过；`1` 功能/数据完整性失败或运行错误；`2` 缺少 release 二进制（`PERF_SKIP(env)`，绝不计 PASS）。`--s1-seconds / --s1-concurrency / --s2-count / --warmup` 可调参（默认为 test-plan 口径 15s / 50 / 200 / 100）。

## 2. 场景与判据（test-plan §8.11）

| 场景 | 负载 | 记录 | 参考目标（仅记录，不阻断） |
|---|---|---|---|
| S0 预热 | 顺序 100 × 1 KiB GET `/bytes?n=1024&seed=7` | 不计入结果 | — |
| S1 并发吞吐/延迟 | 50 并发持续 15s，每请求 1 KiB 往返 | total/success/errors/5xx、吞吐 req/s、p50/p95/p99、首条错误样本、RSS | 成功率 100%、无 5xx/连接错误（功能门禁） |
| S2 顺序延迟 | 200 次顺序 1 KiB GET | 成功率、p50/p95/p99 | 成功率 100%（功能门禁） |
| S3 大 Body | 8 MiB 随机体 POST `/hash`（上传+回显）+ 8 MiB 下载 `/bytes?n=8388608&seed=456` | 各自耗时、合计、字节/哈希校验 | 全程校验一致（门禁）；合计 <20s（参考） |
| S4 SSE 附加延迟 | 30 个事件 × 100ms 间隔，目标 `/emits` `tsNs` 与下游到达单调时钟差 | 每事件附加延迟 p50/p95/max、首事件、chunks、字节一致性 | 字节完全一致且 30 块（门禁）；p95 <200ms（参考） |

- **连接模型**：Python stdlib 基准客户端每个请求新建一条到 `proxyPort` 的 TLS 连接（与 architecture K-14 每请求独立目标连接一致）；报告 `parameters.connectionModel` 注明。客户端直连实例 `tunnelPort`（不经中继），MockTarget 为 `tests/fixtures/mock_target.py`（1 KiB 确定性字节、`/hash`、`/sse`）。
- **RSS**：每个场景后采样服务端快照 `process.rssBytes`、服务端与客户端 OS 工作集（Windows `GetProcessMemoryInfo`）；报告 `rss` 含起点/峰值/终点。
- **环境/构建指纹**：`environment` 来自 `harness.collect_env_info`（OS/CPU/Python/Node/cargo/rustc/git/docker 探测），`build` 来自 `harness.build_fingerprint`（二进制 SHA-256/大小、`web/out` 清单、`build.json`）。
- **功能正确性门禁**（决定退出码/`functionalOk`）：S1 无错误/无 5xx 且有成功请求；S2 200/200 成功；S3 上传下载哈希/长度校验均通过；S4 30 个事件、字节逐字节一致；服务端/客户端进程存活且 `/api/health` 200。数值参考项未达标仅标注 `未达标（参考项）` 并在报告给出瓶颈分析提示，不单独判首版失败（AC-137.1–137.2）。

## 3. 产物（`--out` 目录，默认 `<artifacts>/<run-id>/perf/`）

- `report.json`：kind=`perf-baseline`、tc=`TC-K01`、requirements=`["R-137"]`、environment/build/parameters、`scenarios.{S1,S2,S3,S4}`、`rss`、`reference`、`functionalOk`、`processAlive`、`rawSamples`。
- `report.md`：人类可读摘要（含参考项达标/未达标标注）；`--report <path>` 额外复制到指定位置（供 WBS 的 `tests\perf\baseline-report.md` 使用）。
- `samples-s1.csv`、`samples-s2.csv`、`samples-s4-sse-additional-latency.csv`：原始延迟样本（毫秒）。
- `build.json`、`logs/`（server/client stdout/stderr）、`server-data/`（隔离 dataDir）。
- `tests/acceptance/summarize.py` 会把 `perf/report.json` 并入验收报告（仅作补充证据，不改变三签）。

## 4. 文件

| 文件 | 说明 |
|---|---|
| `perf_lib.py` | 基线实现：S1 并发池、S2 顺序、S3 8MiB 校验、S4 增量解析 SSE + 目标 `/emits` 对齐、RSS/环境/构建指纹、报告渲染、进程清理（`finally`） |
| `run_baseline.py` | CLI 入口（Python stdlib），退出码 0/1/2 |
| `baseline.mjs` | Node 24 薄包装：`spawnSync(python, [run_baseline.py, ...args], {stdio:'inherit'})`，供 `tests/acceptance/run_profile.py` 的 perf 步骤与 test-plan §9 的 `node tests/perf/baseline.mjs --out ... --run-id ...` 调用；可用 `PYTHON` 环境变量指定解释器 |
| `test_k01_perf_baseline.py` | unittest 发现入口（TC-K01，tags=`perf,p2`）：调用 `run_baseline.py` 全量运行并校验 `functionalOk` 与 S1–S4 功能门禁；二进制缺失时 `SKIP(env)`（不计 PASS） |

## 5. 注意

- 性能数据对机器背景负载、电源模式、杀软/Defender 扫描敏感：最终报告需在空闲机器上串行执行并记录环境；`logLevel=info` 第一轮为准，若日志成为瓶颈另跑 `logLevel=warn` 对照并同时报告两轮。
- 本基线不修改生产代码、`tests/common`、`tests/fixtures`；P2 参考项最终结论由 TSE/PM 在验收报告中记录。