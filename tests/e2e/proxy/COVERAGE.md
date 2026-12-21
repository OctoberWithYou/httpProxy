# qa-proxy 覆盖映射（TC → 需求 → 自动化落点）

由 `python tests/e2e/proxy/check_coverage.py --write-coverage tests/e2e/proxy/COVERAGE.md` 生成。
数据源：`docs/test-plan.md` §7 验收矩阵中主责为 `qa-proxy` 的行（55 个 TC / 61 行，含 6 个边界 R），
外加本 WP 协作的协议/数据面安全与性能探针（TC-K03、TC-K07、TC-K01）。

- 覆盖 TC：58 个（自有 55 + 协作 3）；测试方法：129 个
- 运行入口：`python tests/common/runner.py --tags proxy,tunnel,instance,metrics,resilience,security,boundary,perf --run-id <id>`；或分目录 `python -m unittest discover -s tests/e2e/proxy -p "test_*.py" -v`、`-s tests/e2e/restart`、`python tests/perf/run_baseline.py --report tests/perf/baseline-report.md`
- 断言纪律：每个用例使用独立 dataDir/动态端口/MockTarget 或脚本化原始源；轮询 `poll_until/wait_*` 而非固定 sleep（仅 AC 明确要求的等待/对齐窗口除外）；不修改 `tests/common`、`tests/fixtures` 或生产代码。

## 1. 矩阵自有 TC（docs/test-plan.md §7 owner=qa-proxy）

| TC | 矩阵需求（级别） | 测试类（文件） | 测试方法 |
|---|---|---|---|
| TC-C06 | R-39 (P0) | `TestC06StartReady` (test_c_runtime_lifecycle.py:30) | `test_start_ready_without_client_and_idempotent` |
| TC-C07 | R-40 (P1) | `TestC07StartFailureAtomicity` (test_c_runtime_lifecycle.py:83) | `test_start_fails_atomically_on_tunnel_port_conflict_and_other_instance_unaffected`<br>`test_start_fails_when_proxy_port_or_both_ports_occupied` |
| TC-C08 | R-41 (P0) | `TestC08StopAndGrace` (test_c_runtime_lifecycle.py:185) | `test_stop_aborts_inflight_within_grace_releases_ports_and_client_recovers` |
| TC-C11 | R-44 (P1) | `TestC11PortExclusionAndReuse` (test_c_runtime_lifecycle.py:275) | `test_external_listener_blocks_start_then_stop_frees_ports_for_external_bind`<br>`test_delete_then_recreate_same_ports_and_admin_port_conflict` |
| TC-C12 | R-45 (P0) | `TestC12MultiInstanceIsolation` (test_c_runtime_lifecycle.py:354) | `test_three_instances_isolated_under_stop_delete_failure_and_client_kill` |
| TC-C13 | R-46 (P1) | `TestC13RestartRecovery` (test_c13_restart_recovery.py:26) | `test_scenario1_running_instance_recovers_client_reconnects_stopped_stays_stopped`<br>`test_scenario2_port_occupied_recovery_fails_but_admin_and_other_instance_stay_usable`<br>`test_scenario3_manually_stopped_instance_stays_stopped_after_restart_and_running_one_recovers` |
| TC-C15 | R-48 (P1) | `TestC15ManagementPriority` (test_c_runtime_lifecycle.py:421) | `test_admin_available_within_10s_while_one_desired_running_instance_fails_recovery` |
| TC-C16 | R-49 (P1) | `TestC16ConcurrentLifecycle` (test_c_runtime_lifecycle.py:500) | `test_ten_concurrent_starts_produce_one_listener_and_all_defined_codes`<br>`test_alternating_concurrent_start_stop_ends_consistent_and_recovers`<br>`test_concurrent_delete_and_stop_has_only_two_legal_outcomes` |
| TC-C17 | R-50 (P1) | `TestC17InstanceTokenBinding` (test_d_tunnel_auth.py:430) | `test_tokens_bound_to_instance_and_rotation_only_affects_that_instance` |
| TC-D01 | R-52 (P0), R-151 (非目标) | `TestD01HeadlessCli` (test_d_cli_tls.py:30) | `test_help_version_lists_required_options_without_target_or_gui_options`<br>`test_usage_errors_exit_4_quickly_without_connecting`<br>`test_env_token_authenticates_and_cli_token_takes_precedence` |
| TC-D02 | R-53 (P1), R-158 (后续) | `TestD02TunnelTls` (test_d_cli_tls.py:126) | `test_untrusted_exits_3_ca_trust_succeeds_and_hostname_mismatch_exits_3`<br>`test_insecure_warns_tls12_tls13_work_and_no_client_certificate_is_required` |
| TC-D03 | R-54 (P1) | `TestD03TokenAuth` (test_d_tunnel_auth.py:54) | `test_auth_ok_fields_and_bad_tokens_rejected_without_counting`<br>`test_wrong_token_exits_2_redacted_and_correct_token_logs_auth_success` |
| TC-D04 | R-55 (P1) | `TestD04ClientRegistry` (test_d_tunnel_auth.py:154) | `test_two_clients_register_count_and_logging_then_disconnect_decrements`<br>`test_duplicate_client_id_allowed_and_does_not_affect_distribution` |
| TC-D05 | R-56 (P0), R-152 (非目标) | `TestD05TargetServerSide` (test_d_tunnel_auth.py:203) | `test_client_cannot_choose_target_and_reconnect_uses_new_server_target` |
| TC-D06 | R-57 (P0) | `TestD06Multiplex` (test_d_multiplex.py:69) | `test_thirty_concurrent_slow_requests_share_one_tunnel_without_mixups`<br>`test_ten_normal_requests_and_two_sse_streams_interleaved_on_one_tunnel` |
| TC-D07 | R-58 (P1) | `TestD07Compression` (test_d_multiplex.py:150)<br>`TestD07ConnectionLevelNegative` (test_e_hot_field_reconnect.py:60) | `test_default_level_12_upload_and_download_compress_with_metrics`<br>`test_levels_1_and_22_roundtrip_identically_and_connection_level_renegotiation`<br>`test_inflight_sse_survives_compression_patch_and_new_connection_uses_new_level`<br>`test_sse_first_event_latency_not_batched_by_compression`<br>`test_compression_level_only_patch_keeps_tunnel_and_inflight_sse`<br>`test_heartbeat_interval_only_patch_keeps_existing_tunnel`<br>`test_noop_patch_does_not_reconnect_or_write_audit` |
| TC-D08 | R-59 (P1) | `TestD08Heartbeat` (test_d_heartbeat_reconnect.py:31) | `test_idle_heartbeats_keep_client_online_for_five_seconds_without_target_requests`<br>`test_half_open_link_detected_within_4s_three_times_then_new_client_recovers` |
| TC-D09 | R-60 (P1), R-61 (P1) | `TestD09ReconnectAndExitCodes` (test_d_heartbeat_reconnect.py:133) | `test_backoff_while_instance_down_then_auto_connects_when_instance_starts`<br>`test_instance_stop_start_client_stays_alive_and_recovers`<br>`test_ctrl_break_exits_0_within_2s_and_server_count_drops`<br>`test_ctrl_break_during_backoff_exits_0_immediately`<br>`test_exit_code_matrix_and_structured_debug_logs_without_secrets` |
| TC-D10 | R-62 (P1) | `TestD10MultiClientDistribution` (test_d_heartbeat_reconnect.py:351) | `test_two_clients_balanced_dispatch_failover_and_no_duplicate_dispatch` |
| TC-D11 | R-63 (P0) | `TestD11ClientDisconnect` (test_d_heartbeat_reconnect.py:433) | `test_kill_client_instance_stays_running_503_and_recovers_ports_offline_10s`<br>`test_two_clients_kill_one_other_continues_without_duplicates` |
| TC-D12 | R-64 (P0) | `TestD12NewClientRecovery` (test_d_heartbeat_reconnect.py:529) | `test_three_rounds_kill_client_new_client_recovers_same_instance`<br>`test_auto_reconnecting_client_recovers_after_server_removal_without_process_restart` |
| TC-D13 | R-65 (P1) | `TestD13ClientRuntimeConstraints` (test_d_cli_tls.py:209) | `test_insecure_warning_present_by_default_absent_without_flag`<br>`test_trace_logs_never_contain_token_or_request_secrets_and_client_listens_nowhere`<br>`test_slow_request_in_flight_does_not_block_fast_request_or_heartbeats` |
| TC-D14 | R-95 (P1) | `TestD14TokenRotation` (test_d_tunnel_auth.py:264) | `test_rotate_disconnects_old_client_rejects_old_token_and_keeps_other_instance`<br>`test_patch_custom_token_and_combined_update_rotates_and_audits_changed_fields` |
| TC-E01 | R-66 (P0) | `TestE01HttpsOnlyEntry` (test_e_http_semantics.py:36) | `test_https_forwarding_without_cookie_plaintext_silent_and_tls_versions`<br>`test_proxy_keeps_working_when_source_ip_is_banned_on_admin_entry` |
| TC-E02 | R-67 (P0), R-147 (非目标) | `TestE02SingleTargetAndPathFidelity` (test_e_http_semantics.py:110) | `test_raw_request_target_with_encoded_slashes_dot_segments_and_queries_is_preserved`<br>`test_absolute_form_host_and_forwarded_headers_do_not_change_target_or_add_headers` |
| TC-E03 | R-68 (P0), R-146 (非目标) | `TestE03Methods` (test_e_http_semantics.py:219) | `test_supported_method_matrix_forwarded_with_expected_semantics`<br>`test_connect_trace_and_unknown_methods_are_405_without_target_contact` |
| TC-E04 | R-69 (P0) | `TestE04RequestBodies` (test_e_http_semantics.py:285) | `test_binary_1mib_post_preserved_with_correct_content_length`<br>`test_chunked_binary_request_decoded_and_forwarded_faithfully`<br>`test_empty_bodies_zero_bytes_and_request_not_forwarded_before_body_complete` |
| TC-E05 | R-70 (P1) | `TestE05RequestHeaders` (test_e_http_semantics.py:395) | `test_request_header_filter_and_preservation`<br>`test_no_forwarding_or_accept_encoding_headers_are_invented_by_proxy` |
| TC-E06 | R-71 (P0) | `TestE06ResponseStatusAndHeaders` (test_e_http_semantics.py:478) | `test_status_location_duplicate_cookies_and_hop_by_hop_response_headers`<br>`test_gzip_is_opaque_with_content_encoding_and_proxy_adds_no_accept_encoding` |
| TC-E07 | R-72 (P0) | `TestE07ResponseBodies` (test_e_http_semantics.py:558) | `test_binary_256k_bytes_identical_and_no_line_ending_or_charset_conversion`<br>`test_empty_body_statuses_and_opaque_br_deflate_gzip_encodings` |
| TC-E08 | R-73 (P1) | `TestE08LargeBody8MiB` (test_e_limits_sse.py:35) | `test_8mib_upload_hash_matches_and_small_request_follows`<br>`test_8mib_download_sha_matches_and_small_request_follows` |
| TC-E09 | R-74 (P1) | `TestE09RequestLevelMaxBody` (test_e_hot_field_reconnect.py:249)<br>`TestE09PayloadTooLarge` (test_e_limits_sse.py:108) | `test_max_request_body_bytes_hot_patch_reconnects_and_refreshes_tunnel_codec`<br>`test_1024_ok_1025_and_chunked_2048_rejected_413_without_target_contact` |
| TC-E10 | R-75 (P0) | `TestE10SseTimingAndFraming` (test_e_limits_sse.py:173) | `test_first_event_not_delayed_until_stream_end_and_exact_bytes`<br>`test_byte_exact_normal_end_mixedcase_streams_and_json_is_buffered`<br>`test_long_sse_survives_short_response_header_timeout`<br>`test_rich_sse_fields_comments_multiline_and_utf8_split_across_chunks` |
| TC-E11 | R-76 (P1) | `TestE11SseAbortAndMetrics` (test_e_limits_sse.py:284) | `test_downstream_disconnect_cancels_upstream_and_counts_aborted`<br>`test_target_rst_after_events_terminates_downstream_abnormally_not_completed`<br>`test_killing_client_mid_sse_terminates_downstream_and_new_client_recovers`<br>`test_normal_sse_counts_started_completed_events_and_bytes` |
| TC-E12 | R-77 (P1) | `TestE12SlowConsumer` (test_e_limits_sse.py:465) | `test_paused_sse_consumer_does_not_block_normal_requests_and_memory_stays_bounded` |
| TC-E13 | R-78 (P1) | `TestE13Concurrent50` (test_e_limits_sse.py:582) | `test_fifty_concurrent_mixed_requests_no_corruption_or_cross_talk` |
| TC-E14 | R-79 (P1) | `TestE14ConcurrencyLimit` (test_e_limits_sse.py:674) | `test_third_concurrent_request_rejected_fast_target_untouched_and_instance_isolated`<br>`test_long_sse_holds_slot_until_end_then_releases` |
| TC-E15 | R-80 (P0) | `TestE15NoClient503` (test_e_limits_sse.py:810) | `test_no_client_get_and_post_fast_503_with_metrics_and_late_client_recovery` |
| TC-E16 | R-81 (P0) | `TestE16PostDispatchDisconnect` (test_e_limits_sse.py:868) | `test_kill_assigned_client_after_hang_dispatch_returns_502_once_without_replay`<br>`test_kill_assigned_client_mid_sse_terminates_downstream_with_aborted_metric`<br>`test_kill_one_client_other_inflight_slow_request_still_succeeds` |
| TC-E17 | R-82 (P1) | `TestE17RequestLevelHotTimeouts` (test_e_hot_field_reconnect.py:331)<br>`TestE17TargetErrors` (test_e_target_errors.py:31) | `test_response_header_timeout_hot_patch_reconnects_and_uses_300ms`<br>`test_connect_timeout_hot_patch_reconnects_and_new_auth_ok_advertises_value`<br>`test_unreachable_target_returns_502_and_counts_target_failure`<br>`test_target_503_with_custom_body_passes_through_and_counts_completed`<br>`test_response_header_timeout_returns_504_and_metrics`<br>`test_sse_after_headers_is_not_cut_by_response_header_timeout`<br>`test_connect_timeout_against_blackhole_is_504_or_immediate_os_502`<br>`test_close_before_headers_malformed_and_close_mid_body_are_not_faked_as_success` |
| TC-E18 | R-83 (P1) | `TestE18NonReconnectHotFields` (test_e_hot_field_reconnect.py:192)<br>`TestE18IpWhitelist` (test_e_target_errors.py:221) | `test_name_whitelist_and_max_concurrency_patches_do_not_disconnect`<br>`test_rules_cidr_comments_ipv6_hot_patch_and_scope`<br>`test_blocked_request_metrics_and_target_isolation_then_hot_reenable` |
| TC-E19 | R-84 (P1) | `TestE19TargetHttps` (test_e_target_errors.py:352) | `test_self_signed_https_target_rejected_by_default_then_allowed_with_insecure_patch`<br>`test_https_scheme_pointing_to_plaintext_target_port_returns_502_without_hanging`<br>`test_https_to_plaintext_default_10s_timeout_returns_502` |
| TC-E20 | R-85 (P2) | `TestE20ErrorFormat` (test_e_target_errors.py:509) | `test_six_proxy_error_envelopes_are_json_without_stack_paths_or_secrets`<br>`test_target_custom_500_bodies_pass_through_and_whitelist_403_is_plain_text_exception` |
| TC-G01 | R-99 (P0) | `TestG01MetricsDimensions` (test_g_metrics_snapshot.py:158) | `test_two_instances_global_is_sum_and_instance_filter_only_counts_that_instance` |
| TC-G02 | R-100 (P0) | `TestG02SnapshotApi` (test_g_metrics_snapshot.py:260) | `test_fresh_snapshot_has_all_fields_types_and_zero_defaults`<br>`test_instance_filter_validation_auth_disabled_and_restore` |
| TC-G03 | R-101 (P0) | `TestG03RequestLedgers` (test_g_metrics_ledger.py:54) | `test_ledger1_success_get_ok`<br>`test_ledger2_success_post_b`<br>`test_ledger6_normal_sse_counts_events_bytes_and_streams`<br>`test_ledger4_whitelist_block_counts_only_blocked`<br>`test_ledger5_no_client_503_counts_admitted_failed_and_per_ip_path`<br>`test_ledger3_413_counts_4xx_failed_and_no_target` |
| TC-G04 | R-102 (P1) | `TestG04Buckets` (test_g_metrics_ledger.py:269) | `test_latency_size_and_sse_duration_bucket_accounting` |
| TC-G05 | R-103 (P1) | `TestG05SseMetrics` (test_g_metrics_ledger.py:356) | `test_normal_inflight_and_aborted_sse_stream_metrics` |
| TC-G06 | R-104 (P1) | `TestG06TunnelMetrics` (test_g_metrics_ledger.py:441) | `test_tunnel_metrics_lifecycle_frames_heartbeats_and_negotiation` |
| TC-G07 | R-105 (P1) | `TestG07TopAndNormalization` (test_g_metrics_ledger.py:577) | `test_path_normalization_methods_sorting_and_previous_period_carryover`<br>`test_max_paths_and_store_top_paths_cardinality_with_overflow_row_last`<br>`test_max_ips_and_store_top_ips_cardinality_across_ipv4_ipv6_sources` |
| TC-G08 | R-106 (P1) | `TestG08ErrorMetrics` (test_g_metrics_ledger.py:716) | `test_errors_only_for_faults_sum_matches_and_client_kill_counts_tunnel_or_target` |
| TC-G09 | R-111 (P0) | `TestG09Ac111Ledger` (test_g_metrics_reconcile.py:35) | `test_ac111_ledger_snapshot_and_sqlite_sum` |
| TC-G10 | R-112 (P2) | `TestG10RatesSeriesRestart` (test_g_metrics_reconcile.py:263) | `test_rates_track_five_per_second_and_decay_after_quiet_with_bounded_series`<br>`test_restart_resets_totals_rates_and_buckets_but_keeps_trends_and_history` |
| TC-K08 | R-156 (后续) | `TestK08NoExtraFeatures` (test_k_lo_boundaries.py:41) | `test_no_rate_limit_quota_retry_cache_compression_rewrite_or_waf_config_or_behaviour` |
| TC-L01 | R-148 (非目标) | `TestL01UpgradeNotTunneled` (test_k_lo_boundaries.py:131) | `test_upgrade_websocket_request_is_plain_http_not_101_bidirectional_tunnel` |

## 2. 协作探针与性能（主责 TSE，qa-proxy 提供数据面/协议/性能执行）

| TC | 需求 | 测试类（文件） | 测试方法 |
|---|---|---|---|
| TC-K01 | R-137 | `TestK01PerfBaseline` (test_k01_perf_baseline.py:28) | `test_perf_baseline_functional_correctness_and_reports` |
| TC-K03 | R-139 | `TestK03ProtocolProbes` (test_k03_protocol_probes.py:31) | `test_preauth_malformed_handshakes_are_closed_without_counting_or_crashing`<br>`test_incomplete_hello_and_silent_connection_are_closed_at_handshake_timeout`<br>`test_postauth_malformed_frames_close_only_that_tunnel_and_server_survives`<br>`test_malformed_http_on_proxy_port_yields_4xx_or_close_and_normal_traffic_continues` |
| TC-K07 | R-115 | `TestK07ProxySecretHygiene` (test_k07_proxy_secrets.py:31) | `test_proxy_markers_do_not_leak_into_logs_audit_metrics_files_errors_or_client_output` |

## 3. 文件布局与覆盖重点

| 文件 | 覆盖 TC / 场景 |
|---|---|
| `tests/e2e/proxy/test_c_runtime_lifecycle.py` | C06 启动就绪不等客户端/幂等；C07 启动失败原子性+审计；C08 在途宽限/端口释放/客户端恢复；C11 端口互斥/复用/adminPort 冲突；C12 三实例隔离；C15 管理入口优先/恢复不阻塞；C16 并发 start/stop/delete 串行化 |
| `tests/e2e/proxy/test_d_cli_tls.py` | D01 无界面 CLI/参数/退出码 4/环境令牌优先/PE CUI 子系统；D02 隧道 TLS（未信任退出 3、--tls-ca、主机名不匹配、--insecure 告警、TLS1.2/1.3、无 mTLS）；D13 trace 日志脱敏/无监听端口/慢请求不阻塞+心跳 |
| `tests/e2e/proxy/test_d_tunnel_auth.py` | C17 令牌-实例绑定/轮换仅影响本实例；D03 SERVER_AUTH_OK 字段/错令牌/空令牌/他实例令牌/未认证业务帧/退出码 2；D04 注册计数+client-id 日志+重复 id；D05 目标仅服务端配置/重连后新目标/无 target 参数；D14 rotate/PATCH 自定义令牌/非法 422/审计无明文/旧隧道驱逐 |
| `tests/e2e/proxy/test_d_multiplex.py` | D06 单隧道 30 并发乱序 + 10 普通+2 SSE 无错配/不重发；D07 zstd 级别 1/12/22、连接级协商、PATCH 连接保持、在途 SSE 完整、首事件 ≤1s、压缩率与 level/window 指标 |
| `tests/e2e/proxy/test_d_heartbeat_reconnect.py` | D08 心跳空闲/半开链路 ≤4s×3 轮；D09 退避 1,2,4 时间戳、自动重连、stop/start 存活、Ctrl+Break 退出 0、退出码矩阵、结构化日志；D10 两客户端均衡分发/故障转移/并发非幂等唯一；D11 强杀后仍 running+503+离线 10s+日志；D12 三轮新客户端恢复/旧客户端自动恢复 |
| `tests/e2e/proxy/test_e_http_semantics.py` | E01 仅 HTTPS/无 Cookie/明文静默/TLS 版本/管理入口封禁不影响代理；E02 raw target 保真/绝对 URI/Host 注入不改变目标/无多目标字段；E03 七方法/CONNECT TRACE BREW 405+Allow；E04 1 MiB 二进制/chunked/空体/缓冲后转发/requestBytes；E05 请求头过滤与保真；E06 状态/Location/重复 Set-Cookie/hop-by-hop/HEAD/gzip+不新增 Accept-Encoding；E07 256 KiB 二进制/204/304/空 200/br/deflate |
| `tests/e2e/proxy/test_e_limits_sse.py` | E08 8 MiB 上传/下载+RSS；E09 413 边界 1024/1025/chunked+台账；E10 SSE 首包 ≤1s/字节保真/混合大小写/长流不被 504/富事件跨块 UTF-8；E11 SSE 下游断开取消目标/目标 RST/强杀客户端/正常计数；E12 慢消费者 5s+内存有界+恢复；E13 并发 50 混合；E14 并发上限 503/SSE 占槽/实例隔离；E15 无客户端 503 台账；E16 派发后断连 502 不重派/SSE 终止/另一客户端在途成功 |
| `tests/e2e/proxy/test_e_target_errors.py` | E17 目标不可达 502/503 透传/响应头超时 504（5000→300 重连耗时窗口）/黑洞连接（TCP 超时 504、仅即时 OS 错误 502）/响应头后长流/头前 RST 与畸形/mid-body 不伪装成功；E18 白名单 CIDR/注释/IPv6/热生效 ≤2s/作用域/blocked 指标=0 请求；E19 自签 HTTPS 目标 502→insecure 热 PATCH 重连 ≤2.2s 200+SSE/https 对明文端口 1000ms 与默认 10000ms 均 502 BAD_GATEWAY；E20 六类代理错误信封无内部信息/头超时热 PATCH 等重连后 0.25–2.0s 504/目标自定义 500 原样/403 纯文本例外 |
| `tests/e2e/proxy/test_e_hot_field_reconnect.py` | SE t123 请求级热字段断连重连回归：E09 maxRequestBodyBytes 1024→4096→1024（双客户端重连、3000B 成功、1025B/3000B→413）；E17 targetResponseHeaderTimeoutMs 5000→300（重连后 0.25–2.0s 504）与 targetConnectTimeoutMs 10000→300（重连 + AUTH_OK 探针前后值 10000→300）；负向：D07 仅 compressionLevel（在途 SSE 完整）/heartbeatIntervalSeconds/no-op PATCH 不强制断连且新连接取新值，E18 仅 name/ipWhitelist/maxConcurrentRequests 不强制断连；token 修改/rotate 仍断连并记 rotate 审计由 TC-D14 既有方法覆盖 |
| `tests/e2e/proxy/test_g_metrics_snapshot.py` | G01 两实例全局=实例和/instanceId 过滤/tunnel 最新实例级别；G02 快照全字段类型与零值/非法 UUID 422/不存在 404/未登录 401/禁用启用还原不补记 |
| `tests/e2e/proxy/test_g_metrics_ledger.py` | G03 六条台账逐条（成功 GET/白名单/413/503 透传由 E17/无客户端/SSE）；G04 延迟/大小/SSE 时长分桶；G05 正常/在途/中断 SSE 指标与序列；G06 隧道 opens/closes/帧类型/字节/心跳/错令牌不计/level-window；G07 路径规范化/方法 OTHER/排序/前周期沿用/maxPaths maxIps overflow/storeTop；G08 errors 分类与总和一致/客户端被杀 |
| `tests/e2e/proxy/test_g_metrics_reconcile.py` | G09 AC-111 单周期台账：快照 totals 精确增量+ips/paths+tunnel 帧+SQLite SUM(delta) 对账与卫生检查；G10 P2 速率约 5 req/s/序列 ≤60/静默衰减/重启归零而 trends 与 SQLite 历史保留 |
| `tests/e2e/proxy/test_k03_protocol_probes.py` | K03（协作）预认证畸形/超大 length/旧 HPX2/空 hello、10s 未完整 hello 超时、认证后未知 type/保留 flags/零长 SSE_CHUNK/长度不符/长度炸弹/超长 ABORT、代理口畸形 HTTP → 4xx 或关闭且服务不崩溃 |
| `tests/e2e/proxy/test_k07_proxy_secrets.py` | K07（协作）trace 级别代理流量 AUTH/COOKIE/BODY/QUERY 标记不进入日志 API/日志文件/审计/指标/配置/数据目录/客户端日志/代理错误；令牌仅允许在 instances.json |
| `tests/e2e/proxy/test_k_lo_boundaries.py` | K08 无速率限制/配额/熔断/自动重试/缓存/响应压缩改写/WAF 的配置与行为；L01 Upgrade/WebSocket 不升级 101 双向隧道 |
| `tests/e2e/restart/test_c13_restart_recovery.py` | C13 场景 1：running+客户端自动重连、stopped 不启动、desiredState/config 一致；场景 2：端口被占恢复失败保持 desiredState=running+lastError，管理入口/B 正常，释放后手动 start；场景 3：手动 stop 后重启不自动启动 |
| `tests/perf/test_k01_perf_baseline.py` + `tests/perf/run_baseline.py` / `perf_lib.py` / `baseline.mjs` | K01（协作、P2 参考）S1 50 并发×15s、S2 顺序 200、S3 8 MiB 上传+下载、S4 SSE 30×100ms 附加延迟；report.json/md + CSV；仅功能正确性阻断，数值参考项记录 |

## 4. 环境条件项与契约边界说明（不作为默认失败）

- R-84 `受信任证书目标（系统信任测试 CA，条件项）→ 默认即成功`：测试环境不安装测试根 CA 到 Windows 系统信任库，默认路径以自签 HTTPS 目标 502 + `targetTlsInsecure=true` 热生效覆盖；SNI/主机名校验在无法注入系统信任根时只做不匹配即失败的间接验证，已在 TC-E19 说明。
- R-82 `targetConnectTimeoutMs=200 + 黑洞地址`：按契约接受 504（超时）或 OS 立即报错下的 502 并记录实际结果（TC-E17）。
- R-111 `target.responseBytes` 在 SSE 行（行 3）未被 AC-111.1 表格显式列出：TC-G09 对 `target.responseBytes` 增量接受 120（仅普通响应）或 150（含 SSE 事件字节），其余所有列出的 totals/ips/paths/tunnel/SQLite 字段精确断言；如需固定口径由 SE/ TSE 在契约中确认。
- 心跳半开/停止宽限等时间断言带实现/调度容差（4.4s、4.0s 等）；所有等待优先轮询，固定 sleep 仅用于 AC 明确要求的静默窗口（离线 10s、慢消费者 5s、R-111 对齐到 10s 周期）。
- 这些测试资产为「先行编写」：当前阶段只验证 Python 编译通过与 unittest/runner 发现；真实执行与缺陷复测由 PM 另建的 WP-QA-PROXY 验证任务在联调后完成。

## 5. 真实执行记录（追加；不改上矩阵与旧记录）

- **t114 旧 RC**（`c280bff6…/7a05a699…`，121 方法）：118 PASS / 3 FAIL / 0 SKIP；失败为 TC-D14（D02 PATCH token 缺 rotate 审计）与 TC-E19 两方法（QA-PROXY-01/02）；详见 `docs/reports/qa-proxy-report.md` 与 `tests/artifacts/20261221-1819-t114-qa-proxy/`。
- **t149 R2 新最终 RC**（2026-12-22，run-id `20261222-0245-t149-qa-proxy-r2`；server `6578fa3a…`/10,036,736B、client `bfea9af0…`/5,807,104B、web/out `d6ca7513…`、origin clean `d64ae14…`；快照 == t147 冻结 803 文件/`92a9bf9d…`）：**129 方法 / 62 类 / 58 TC → 129 PASS / 0 FAIL / 0 SKIP / 0 ERROR**，runner exit 0，830.1s（03:44:11→03:58:02 +08）；p0 44/44、p1 78/78、p2 5/5；旧 t114 的 3 个 FAIL 方法全部 PASS。
- **t149 QA 自有校准（唯一测试改动）**：`test_k07_proxy_secrets.py` +9 行（注释 + 在 `make_instance` 前 `self.enable_fast_metrics(api, 1)`；未改/未删任何断言）。原因：K07 需 per-instance 指标快照，但默认 `metricsIntervalSeconds=10` 时首个聚合 tick 约在启动后 10.05–10.65s 才创建条目，而 `_proxy_support.snapshot(api, iid)` 只等 8s → 未改测试 4 次实测 FAIL/PASS/FAIL/FAIL 的时序竞态；校准 K07 3/3 PASS，干净全量 129/129 PASS。原失败证据在 `tests/artifacts/20261222-0245-t149-qa-proxy-r2/logs/run-01-pre-k07-calibration/`。详见 `docs/reports/qa-proxy-final-r2-retest-report.md`。

