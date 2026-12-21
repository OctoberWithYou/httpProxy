# httpProxy Rust — 性能参考基线（TC-K01 / R-137，P2）

- runId: `20261221-1819-t114-qa-proxy`  startedAt: 2026-12-21T10:19:05Z  finishedAt: 2026-12-21T10:19:45Z
- 结论: functionalOk=`True`；参考目标全部达标=`True`（数值仅参考，不阻断首版验收）
- 环境: Windows-11-10.0.26200-SP0；CPU 逻辑核 8；Python 3.13.15；Node v24.13.0
- 构建: server sha256=`c280bff650acb046583afc4bed165d47a8d082d00528182a4f133be787f494aa`；client sha256=`7a05a6998dcf19fd8bee43264abb89fe4525666d3187d5ddc3d7cb500e667c7b`
- 参数: 并发 50 × 15.0s；顺序 200；预热 100；连接模型 `new TLS connection to proxyPort per request (Python stdlib client)`

> 说明：环回同机测量；客户端为 Python stdlib 基准驱动器（每请求新建 TLS 连接），结果用于回归对照与容量趋势，不是生产吞吐承诺。

| 场景 | 结果 |
|---|---|
| S1 并发吞吐/延迟 | total=4966 success=4966 errors=0 5xx=0 吞吐=329.36 req/s p50=150.153ms p95=187.912ms p99=207.97ms |
| S2 顺序延迟 | success=200/200 errors=0 p50=13.198ms p95=35.156ms p99=37.102ms |
| S3 8 MiB 大 Body | 上传+回显 0.523s（校验=True） 下载 0.194s（校验=True） 合计 0.717s（参考 <20s） |
| S4 SSE 附加延迟（30 事件×100ms） | status=200 chunks=30/30 bytesExact=True p50=0.287ms p95=0.493ms max=0.662ms（参考 p95 <200ms） |
| RSS（服务端工作集，OS） | 起点=15728640 峰值=71753728 终点=71737344 bytes |
| RSS（客户端工作集，OS） | 起点=8769536 峰值=70934528 终点=70934528 bytes |

## 参考项判定

- S1: 成功率 1.0 → 达标
- S2: 成功率 1.0 → 达标
- S3: 0.717s → 达标
- S4: p95=0.493ms → 达标

原始样本：`S1`=samples-s1.csv，`S2`=samples-s2.csv，`S4`=samples-s4-sse-additional-latency.csv

> 进程存活：{"server": true, "clientAlive": true, "healthOk": true}
