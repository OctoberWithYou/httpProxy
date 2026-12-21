# qa-proxy restart 套件

`test_c13_restart_recovery.py` 覆盖 TC-C13（R-46，test-plan §7.C / §8.4 重启恢复），由 qa-proxy 负责。

三个独立测试方法各自启动全新的 server / MockTarget / 客户端，并在同一 `dataDir` + 同一 `adminPort` 上重启真实 `httpx-server.exe`：

1. `test_scenario1_running_instance_recovers_client_reconnects_stopped_stays_stopped`
   - A `desiredState=running` + 在线客户端，B 从未启动（`stopped`）。
   - 优雅停止（`stop_self`，期望退出码 0）后重启：管理入口 ≤10s 可登录；A ≤10s 自动 `running` 且两端口监听；B 保持 `stopped`、端口未监听；原客户端进程（不重启、不改参数）≤35s 自动重连并代理请求 200；重启前后 `instances.json` 的 `desiredState` 与 `GET /api/config.values` 一致。
2. `test_scenario2_port_occupied_recovery_fails_but_admin_and_other_instance_stay_usable`
   - A/B 均已启动（`desiredState=running`），强制终止服务端；重启前外部占用 A 的 `tunnelPort`。
   - 重启后管理入口 ≤10s 可用、列表 ≤2s 返回；B 自动恢复并实际服务代理请求；A 为 `stopped` + `lastError` 非空且 `desiredState` 仍为 `running`，`proxyPort` 不残留半开监听；释放占用后手动 `start` A 成功，新客户端接入后请求 200。
3. `test_scenario3_manually_stopped_instance_stays_stopped_after_restart_and_running_one_recovers`
   - A 手动 `stop`（`desiredState=stopped`），B `running` + 在线客户端；优雅重启后 A 不自动启动且端口未监听，B 自动恢复、原客户端自动重连并 200；配置与 `desiredState` 前后一致；A 仍可手动 `start`。

运行：

```powershell
Set-Location D:\proxy\new
python -m unittest discover -s tests/e2e/restart -p "test_*.py" -v
python tests\common\runner.py --start-dir tests/e2e/restart --tags resilience --run-id qa-proxy-restart
```

说明：`harness.stop_self()` 使用 `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT)` 向新进程组发送优雅退出信号（test-plan OPEN-02，由 TSE 在 G1 验证）；若本机信号注入不可用，场景 1/3 的退出码断言会明确失败并保留服务端日志作为证据。