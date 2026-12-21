//! F-01 / F-02 回归测试：`RequestCtx` 令牌化归属、跨汇总周期完成、target/SSE 错误一致性，
//! 以及运行中禁用指标后 in-flight/target.in-flight/tunnel.active/active 栈的结构性回收。

use std::net::IpAddr;
use std::time::Duration;

use httpx_metrics::*;
use uuid::Uuid;

fn ip(text: &str) -> IpAddr {
    text.parse().expect("test IP literal")
}

fn id(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

fn meta(address: &str, path: &str, method: &str) -> RequestMeta {
    RequestMeta::new(ip(address), path, method)
}

fn build(metrics: &Metrics, ts: i64) -> SnapshotSet {
    metrics.build_snapshots(ts, 10, &SnapshotAux::default())
}

fn find_ip<'a>(snapshot: &'a Snapshot, address: &str) -> &'a IpUsageRow {
    snapshot
        .ips
        .iter()
        .find(|row| row.ip == address)
        .unwrap_or_else(|| panic!("missing IP row {address}: {:?}", snapshot.ips))
}

fn find_path<'a>(snapshot: &'a Snapshot, path: &str) -> &'a PathUsageRow {
    snapshot
        .paths
        .iter()
        .find(|row| row.path == path)
        .unwrap_or_else(|| panic!("missing path row {path}: {:?}", snapshot.paths))
}

fn complete_alpha(metrics: &Metrics, ctx: &RequestCtx) {
    metrics.target_outcome_ctx(ctx, &TargetOutcome::completed(200, 111, 3));
    metrics.request_completed_ctx(ctx, 200, 111, Duration::from_millis(4));
}

fn fail_beta(metrics: &Metrics, ctx: &RequestCtx) {
    metrics.target_outcome_ctx(ctx, &TargetOutcome::failed(0, 6));
    metrics.request_failed_ctx(ctx, Some(502), "target", Duration::from_millis(7));
}

fn assert_interleaved_completion(alpha_first: bool) {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    let ctx_a = metrics.request_admitted(a, &meta("10.0.0.1", "/alpha", "GET"));
    let ctx_b = metrics.request_admitted(a, &meta("10.0.0.2", "/beta", "POST"));
    assert!(ctx_a.is_tracked() && ctx_b.is_tracked());
    assert_eq!(ctx_a.instance_id(), a);
    assert_eq!(ctx_b.instance_id(), a);

    // 请求体读取用令牌交错进行：A=100B、B=200B；之后完成顺序可任意（A 先或 B 先）。
    metrics.request_body_read_ctx(&ctx_a, 100);
    metrics.request_body_read_ctx(&ctx_b, 200);
    metrics.target_dispatched(a, 10);
    metrics.target_dispatched(a, 20);
    if alpha_first {
        complete_alpha(&metrics, &ctx_a);
        fail_beta(&metrics, &ctx_b);
    } else {
        fail_beta(&metrics, &ctx_b);
        complete_alpha(&metrics, &ctx_a);
    }
    let ts = if alpha_first { 1_000 } else { 1_010 };
    let set = build(&metrics, ts);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 2);
    assert_eq!(global.totals["requests.completed"], 1);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["http.requestBytes"], 300);
    assert_eq!(global.totals["http.responseBytes"], 111);
    assert_eq!(global.totals["target.requests"], 2);
    assert_eq!(global.totals["target.requestBytes"], 30);
    assert_eq!(global.totals["target.responseBytes"], 111);
    assert_eq!(global.totals["target.failures"], 1);
    assert_eq!(global.totals["errors"], 1);
    assert_eq!(global.errors_by_category["target"], 1);
    assert_eq!(global.status_classes["2xx"], 1);
    assert_eq!(global.status_classes["5xx"], 1);
    assert_eq!(global.status_classes["target.2xx"], 1);
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(global.gauge_peaks["requests.inFlight"], 2);
    assert_eq!(global.gauge_peaks["target.inFlight"], 2);

    assert_eq!(global.ips.len(), 2);
    let alpha_ip = find_ip(global, "10.0.0.1");
    assert_eq!(
        (
            alpha_ip.requests,
            alpha_ip.request_bytes,
            alpha_ip.response_bytes,
            alpha_ip.errors,
            alpha_ip.in_flight
        ),
        (1, 100, 111, 0, 0),
        "A's response bytes/inFlight must be attributed to A's IP row (alpha_first={alpha_first})"
    );
    let beta_ip = find_ip(global, "10.0.0.2");
    assert_eq!(
        (
            beta_ip.requests,
            beta_ip.request_bytes,
            beta_ip.response_bytes,
            beta_ip.errors,
            beta_ip.in_flight
        ),
        (1, 200, 0, 1, 0),
        "B's target error/inFlight must be attributed to B's IP row (alpha_first={alpha_first})"
    );
    assert_eq!(global.paths.len(), 2);
    let alpha_path = find_path(global, "/alpha");
    assert_eq!(
        (
            alpha_path.requests,
            alpha_path.request_bytes,
            alpha_path.response_bytes,
            alpha_path.errors
        ),
        (1, 100, 111, 0)
    );
    let beta_path = find_path(global, "/beta");
    assert_eq!(
        (
            beta_path.requests,
            beta_path.request_bytes,
            beta_path.response_bytes,
            beta_path.errors
        ),
        (1, 200, 0, 1)
    );
    let per = &set.per_instance[&a];
    assert_eq!(per.totals["http.requests"], 2);
    assert_eq!(per.gauges["requests.inFlight"], 0);
    assert_eq!(per.gauges["target.inFlight"], 0);
    assert_eq!(find_ip(per, "10.0.0.1").response_bytes, 111);
    assert_eq!(find_ip(per, "10.0.0.2").errors, 1);
    assert_eq!(find_ip(per, "10.0.0.1").errors, 0);
}

#[test]
fn ctx_tokens_attribute_interleaved_completions_to_their_own_ip_and_path_rows() {
    assert_interleaved_completion(true);
    assert_interleaved_completion(false);
}

#[test]
fn ctx_target_error_credits_match_request_id_when_outcomes_and_terminals_interleave() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let ctx_a = metrics.request_admitted(a, &meta("10.0.0.1", "/fail-a", "GET"));
    let ctx_b = metrics.request_admitted(a, &meta("10.0.0.2", "/fail-b", "GET"));
    metrics.target_dispatched(a, 10);
    metrics.target_dispatched(a, 20);
    // 两个 target 失败先以 B、A 顺序到达并各计一次错误/额度；随后终态以 A、B 顺序到达（与额度顺序
    // 相反）。按请求序号匹配额度，每个请求的错误都只计一次，且归属于各自 IP/path。
    metrics.target_outcome_ctx(&ctx_b, &TargetOutcome::failed(0, 5));
    metrics.target_outcome_ctx(&ctx_a, &TargetOutcome::failed(0, 6));
    metrics.request_failed_ctx(&ctx_a, Some(502), "target", Duration::from_millis(7));
    metrics.request_failed_ctx(&ctx_b, Some(502), "target", Duration::from_millis(8));
    let set = build(&metrics, 1_020);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 2);
    assert_eq!(global.totals["requests.failed"], 2);
    assert_eq!(global.totals["requests.completed"], 0);
    assert_eq!(global.totals["target.failures"], 2);
    assert_eq!(global.totals["errors"], 2);
    assert_eq!(global.errors_by_category["target"], 2);
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(find_ip(global, "10.0.0.1").errors, 1);
    assert_eq!(find_ip(global, "10.0.0.2").errors, 1);
    assert_eq!(find_path(global, "/fail-a").errors, 1);
    assert_eq!(find_path(global, "/fail-b").errors, 1);
    for row in &global.ips {
        assert_eq!(row.in_flight, 0);
    }
}

#[test]
fn ctx_completion_after_snapshot_reinserts_rows_in_new_period_without_mutating_old_snapshot() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    let ctx_a = metrics.request_admitted(a, &meta("10.0.0.1", "/slow-ok", "GET"));
    let ctx_b = metrics.request_admitted(a, &meta("10.0.0.2", "/slow-err", "POST"));
    let first = build(&metrics, 2_000);
    let baseline_totals = first.global.totals.clone();
    assert_eq!(first.global.totals["http.requests"], 2);
    assert_eq!(first.global.gauges["requests.inFlight"], 2);
    for (address, path) in [("10.0.0.1", "/slow-ok"), ("10.0.0.2", "/slow-err")] {
        let ip_row = find_ip(&first.global, address);
        assert_eq!(
            (
                ip_row.requests,
                ip_row.request_bytes,
                ip_row.response_bytes,
                ip_row.errors,
                ip_row.in_flight
            ),
            (1, 0, 0, 0, 1),
            "period-1 snapshot keeps the request in flight"
        );
        assert_eq!(find_path(&first.global, path).requests, 1);
    }
    assert_eq!(first.global.deltas["http.requests"], 2);

    // 快照换表后（新周期）才发生 body read / target 结果 / 终态：当前周期表已不含这两个 key。
    metrics.request_body_read_ctx(&ctx_a, 70);
    metrics.target_dispatched(a, 70);
    metrics.target_outcome_ctx(&ctx_a, &TargetOutcome::completed(200, 123, 3));
    metrics.request_completed_ctx(&ctx_a, 200, 123, Duration::from_millis(4));
    metrics.target_dispatched(a, 5);
    metrics.target_outcome_ctx(&ctx_b, &TargetOutcome::failed(0, 2));
    metrics.request_failed_ctx(&ctx_b, Some(502), "target", Duration::from_millis(3));

    // 旧快照对象不被新周期完成事件污染。
    assert_eq!(first.global.gauges["requests.inFlight"], 2);
    for (address, path) in [("10.0.0.1", "/slow-ok"), ("10.0.0.2", "/slow-err")] {
        let ip_row = find_ip(&first.global, address);
        assert_eq!(
            (
                ip_row.requests,
                ip_row.request_bytes,
                ip_row.response_bytes,
                ip_row.errors,
                ip_row.in_flight
            ),
            (1, 0, 0, 0, 1),
            "old snapshot {address} must keep its period-1 values"
        );
        assert_eq!(find_path(&first.global, path).response_bytes, 0);
        assert_eq!(find_path(&first.global, path).errors, 0);
    }

    let second = build(&metrics, 2_010);
    let global = &second.global;
    assert_eq!(global.totals["http.requests"], 2);
    assert_eq!(global.totals["requests.completed"], 1);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["http.requestBytes"], 70);
    assert_eq!(global.totals["http.responseBytes"], 123);
    assert_eq!(global.totals["target.requests"], 2);
    assert_eq!(global.totals["target.requestBytes"], 75);
    assert_eq!(global.totals["target.responseBytes"], 123);
    assert_eq!(global.totals["target.failures"], 1);
    assert_eq!(global.totals["errors"], 1);
    assert_eq!(global.errors_by_category["target"], 1);
    // 第二周期 delta 只含第二周期发生的事件；http.requests 在谱系上第一周期已计入，本周期无新接纳。
    assert_eq!(global.deltas["http.requests"], 0);
    assert_eq!(global.deltas["http.requestBytes"], 70);
    assert_eq!(global.deltas["requests.completed"], 1);
    assert_eq!(global.deltas["requests.failed"], 1);
    assert_eq!(global.deltas["target.requests"], 2);
    assert_eq!(global.deltas["target.responseBytes"], 123);
    assert_eq!(global.deltas["target.failures"], 1);
    assert_eq!(global.deltas["errors"], 1);
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(global.gauge_peaks["requests.inFlight"], 0);
    assert_eq!(global.gauge_peaks["target.inFlight"], 1);
    assert!(!global.ips_from_previous_period);
    assert!(!global.paths_from_previous_period);

    // 新周期按令牌 IP/path 重新插入行：requests=0，但响应字节/错误/inFlight 递减结果可见。
    let ok_ip = find_ip(global, "10.0.0.1");
    assert_eq!(
        (
            ok_ip.requests,
            ok_ip.request_bytes,
            ok_ip.response_bytes,
            ok_ip.errors,
            ok_ip.in_flight
        ),
        (0, 70, 123, 0, 0)
    );
    let err_ip = find_ip(global, "10.0.0.2");
    assert_eq!(
        (
            err_ip.requests,
            err_ip.request_bytes,
            err_ip.response_bytes,
            err_ip.errors,
            err_ip.in_flight
        ),
        (0, 0, 0, 1, 0)
    );
    let ok_path = find_path(global, "/slow-ok");
    assert_eq!(
        (
            ok_path.requests,
            ok_path.request_bytes,
            ok_path.response_bytes,
            ok_path.errors
        ),
        (0, 70, 123, 0)
    );
    let err_path = find_path(global, "/slow-err");
    assert_eq!(
        (
            err_path.requests,
            err_path.request_bytes,
            err_path.response_bytes,
            err_path.errors
        ),
        (0, 0, 0, 1)
    );

    let per = &second.per_instance[&a];
    assert_eq!(per.gauges["requests.inFlight"], 0);
    assert_eq!(find_ip(per, "10.0.0.1").response_bytes, 123);
    assert_eq!(find_ip(per, "10.0.0.2").errors, 1);
    assert_eq!(
        baseline_totals["http.requests"], 2,
        "first snapshot totals preserved separately"
    );
}

#[test]
fn sse_aborted_with_target_outcome_aborted_counts_target_error_once_per_ip_and_path() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let ctx = metrics.request_admitted(a, &meta("10.0.0.5", "/events", "GET"));
    metrics.target_dispatched(a, 10);
    metrics.sse_started(a, 200);
    metrics.sse_event_ctx(&ctx, 20);
    metrics.sse_event_ctx(&ctx, 30);
    metrics.target_outcome_ctx(&ctx, &TargetOutcome::aborted(200, 50, 2, 50, 40));
    metrics.sse_aborted_ctx(&ctx, Duration::from_millis(45));
    let set = build(&metrics, 3_000);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 1);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["requests.completed"], 0);
    assert_eq!(global.totals["errors"], 1);
    assert_eq!(global.errors_by_category["target"], 1);
    assert_eq!(global.totals["target.failures"], 1);
    assert_eq!(global.totals["target.sseEvents"], 2);
    assert_eq!(global.totals["target.sseBytes"], 50);
    assert_eq!(global.totals["sse.streams.started"], 1);
    assert_eq!(global.totals["sse.streams.aborted"], 1);
    assert_eq!(global.totals["sse.streams.completed"], 0);
    assert_eq!(global.totals["sse.events"], 2);
    assert_eq!(global.totals["sse.bytes"], 50);
    assert_eq!(global.totals["http.responseBytes"], 50);
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);

    let ip_row = find_ip(global, "10.0.0.5");
    assert_eq!(
        (
            ip_row.requests,
            ip_row.request_bytes,
            ip_row.response_bytes,
            ip_row.errors,
            ip_row.in_flight
        ),
        (1, 0, 50, 1, 0),
        "target error and SSE response bytes must be visible on the request's IP row exactly once"
    );
    let path_row = find_path(global, "/events");
    assert_eq!(
        (
            path_row.requests,
            path_row.request_bytes,
            path_row.response_bytes,
            path_row.errors
        ),
        (1, 0, 50, 1)
    );
    assert_eq!(global.deltas["errors"], 1);
}

#[test]
fn legacy_target_outcome_aborted_then_sse_aborted_matches_ctx_error_attribution() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let _ctx = metrics.request_admitted(a, &meta("10.0.0.5", "/events", "GET"));
    metrics.target_dispatched(a, 10);
    metrics.sse_started(a, 200);
    metrics.sse_event(a, 20);
    metrics.sse_event(a, 30);
    metrics.target_outcome(a, &TargetOutcome::aborted(200, 50, 2, 50, 40));
    metrics.sse_aborted(a, Duration::from_millis(45));
    let set = build(&metrics, 3_010);
    let global = &set.global;
    assert_eq!(global.totals["errors"], 1);
    assert_eq!(global.errors_by_category["target"], 1);
    assert_eq!(global.totals["target.failures"], 1);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["sse.streams.aborted"], 1);
    assert_eq!(global.totals["http.responseBytes"], 50);
    assert_eq!(find_ip(global, "10.0.0.5").errors, 1);
    assert_eq!(find_ip(global, "10.0.0.5").response_bytes, 50);
    assert_eq!(find_ip(global, "10.0.0.5").in_flight, 0);
    assert_eq!(find_path(global, "/events").errors, 1);
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
}

#[test]
fn sse_aborted_without_target_failure_does_not_invent_errors() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let ctx = metrics.request_admitted(a, &meta("10.0.0.6", "/events", "GET"));
    metrics.sse_started(a, 200);
    metrics.sse_event_ctx(&ctx, 15);
    metrics.sse_aborted_ctx(&ctx, Duration::from_millis(10));
    let set = build(&metrics, 3_020);
    let global = &set.global;
    assert_eq!(global.totals["errors"], 0);
    assert_eq!(global.errors_by_category["target"], 0);
    assert_eq!(global.totals["target.failures"], 0);
    assert_eq!(global.totals["sse.streams.aborted"], 1);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(find_ip(global, "10.0.0.6").errors, 0);
    assert_eq!(find_path(global, "/events").errors, 0);
    assert_eq!(global.gauges["requests.inFlight"], 0);
}

#[test]
fn disabled_mid_flight_completions_reconcile_gauges_and_do_not_collect_measurements() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.instance_state(a, InstanceState::Running, 1, "api-a");
    let ctx1 = metrics.request_admitted(a, &meta("10.0.0.1", "/one", "GET"));
    let ctx2 = metrics.request_admitted(a, &meta("10.0.0.2", "/two", "POST"));
    let ctx3 = metrics.request_admitted(a, &meta("10.0.0.3", "/sse", "GET"));
    metrics.request_body_read_ctx(&ctx1, 5);
    metrics.request_body_read_ctx(&ctx2, 6);
    metrics.target_dispatched(a, 10);
    metrics.target_dispatched(a, 20);
    metrics.target_dispatched(a, 30);
    metrics.tunnel_opened(a);
    metrics.sse_started(a, 200);
    let baseline = build(&metrics, 4_000);
    assert_eq!(baseline.global.gauges["requests.inFlight"], 3);
    assert_eq!(baseline.global.gauges["target.inFlight"], 3);
    assert_eq!(baseline.global.gauges["tunnel.active"], 1);
    assert_eq!(baseline.global.totals["tunnel.opens"], 1);
    assert_eq!(baseline.global.totals["tunnel.closes"], 0);
    assert_eq!(baseline.global.totals["sse.streams.started"], 1);
    for address in ["10.0.0.1", "10.0.0.2", "10.0.0.3"] {
        assert_eq!(find_ip(&baseline.global, address).in_flight, 1);
    }

    // Disable metrics while all three requests/targets/tunnel are in flight.
    metrics.set_enabled(false);
    assert!(!metrics.is_enabled());
    // request #1: target completed + downstream completed during disabled.
    metrics.target_outcome_ctx(&ctx1, &TargetOutcome::completed(200, 40, 2));
    metrics.request_completed_ctx(&ctx1, 200, 50, Duration::from_millis(3));
    // request #2: target failed + downstream request_failed(target) during disabled.
    metrics.target_outcome_ctx(&ctx2, &TargetOutcome::failed(0, 1));
    metrics.request_failed_ctx(&ctx2, Some(502), "target", Duration::from_millis(2));
    // request #3: target aborted + SSE aborted during disabled.
    metrics.target_outcome_ctx(&ctx3, &TargetOutcome::aborted(200, 10, 1, 10, 2));
    metrics.sse_event_ctx(&ctx3, 10);
    metrics.sse_aborted_ctx(&ctx3, Duration::from_millis(3));
    // Tunnel opened before disable is closed during disabled.
    metrics.tunnel_closed(a);
    metrics.set_enabled(true);
    assert!(metrics.is_enabled());

    let after = build(&metrics, 4_010);
    let global = &after.global;
    assert_eq!(
        global.gauges["requests.inFlight"], 0,
        "request in-flight must be drained while disabled"
    );
    assert_eq!(
        global.gauges["target.inFlight"], 0,
        "target in-flight must be drained while disabled"
    );
    assert_eq!(
        global.gauges["tunnel.active"], 0,
        "opens/closes must stay symmetric through disabled close"
    );
    assert_eq!(global.gauge_peaks["requests.inFlight"], 0);
    assert_eq!(global.gauge_peaks["target.inFlight"], 0);
    assert_eq!(
        global.totals["tunnel.closes"], 1,
        "only structural tunnel.closes increments while disabled"
    );
    assert_eq!(baseline.global.totals["tunnel.closes"], 0);
    for key in TOTALS_KEYS {
        if key == "tunnel.closes" {
            continue;
        }
        assert_eq!(
            global.totals[key], baseline.global.totals[key],
            "disabled period must not collect total {key}"
        );
    }
    for key in DELTA_KEYS {
        assert_eq!(
            global.deltas[key], 0,
            "disabled period must not increase delta {key}"
        );
    }
    assert_eq!(global.errors_by_category["target"], 0);
    // 禁用期只发生结构性回收（实际数据增量为 0）：不创建零占位行，本周期视为无数据 → R-105 沿用
    // 上一非空（基线）Top 行并置 *FromPreviousPeriod=true，previous 不被全零表覆盖。沿用行是基线时刻
    // 的历史冻结快照（inFlight=1），与实时 gauges=0 分属 Top 行沿用语义与 gauge 语义（SE t42 认可）。
    assert_eq!(
        global.ips, baseline.global.ips,
        "disabled structural-only period must reuse the previous non-empty Top IP rows"
    );
    assert_eq!(
        global.paths, baseline.global.paths,
        "disabled structural-only period must reuse the previous non-empty Top path rows"
    );
    assert!(global.ips_from_previous_period);
    assert!(global.paths_from_previous_period);
    for row in &global.ips {
        assert_eq!(
            row.in_flight, 1,
            "reused baseline rows keep the historical snapshot inFlight value"
        );
    }
    let per = &after.per_instance[&a];
    assert_eq!(per.gauges["requests.inFlight"], 0);
    assert_eq!(per.gauges["target.inFlight"], 0);
    assert_eq!(per.gauges["tunnel.active"], 0);
    assert_eq!(per.ips, baseline.per_instance[&a].ips);
    assert_eq!(per.paths, baseline.per_instance[&a].paths);
    assert!(per.ips_from_previous_period);
    assert!(per.paths_from_previous_period);

    // After re-enable, a new request is tracked and attributed normally; the reused historical Top rows
    // do not mask the new period's real Top rows.
    let ctx4 = metrics.request_admitted(a, &meta("10.0.0.4", "/new", "GET"));
    assert!(ctx4.is_tracked());
    metrics.request_body_read_ctx(&ctx4, 10);
    metrics.target_dispatched(a, 10);
    metrics.target_outcome_ctx(&ctx4, &TargetOutcome::completed(200, 20, 2));
    metrics.request_completed_ctx(&ctx4, 200, 20, Duration::from_millis(3));
    let third = build(&metrics, 4_020);
    let global = &third.global;
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(global.gauges["tunnel.active"], 0);
    assert_eq!(
        global.totals["http.requests"],
        baseline.global.totals["http.requests"] + 1
    );
    assert_eq!(
        global.totals["requests.completed"],
        baseline.global.totals["requests.completed"] + 1
    );
    assert_eq!(
        global.totals["requests.failed"],
        baseline.global.totals["requests.failed"]
    );
    assert_eq!(global.totals["errors"], baseline.global.totals["errors"]);
    assert_eq!(
        global.totals["http.requestBytes"],
        baseline.global.totals["http.requestBytes"] + 10
    );
    assert_eq!(
        global.totals["http.responseBytes"],
        baseline.global.totals["http.responseBytes"] + 20
    );
    assert_eq!(
        global.totals["target.requests"],
        baseline.global.totals["target.requests"] + 1
    );
    assert_eq!(
        global.totals["target.responseBytes"],
        baseline.global.totals["target.responseBytes"] + 20
    );
    assert_eq!(global.deltas["http.requests"], 1);
    assert_eq!(global.deltas["http.requestBytes"], 10);
    assert_eq!(global.deltas["http.responseBytes"], 20);
    assert_eq!(global.deltas["requests.completed"], 1);
    assert_eq!(global.deltas["requests.failed"], 0);
    assert_eq!(global.deltas["target.requests"], 1);
    assert_eq!(global.deltas["target.responseBytes"], 20);
    assert_eq!(global.deltas["errors"], 0);
    assert_eq!(
        global.ips.len(),
        1,
        "only the post-enable request row is present: {:?}",
        global.ips
    );
    let fresh_ip = find_ip(global, "10.0.0.4");
    assert_eq!(
        (
            fresh_ip.requests,
            fresh_ip.request_bytes,
            fresh_ip.response_bytes,
            fresh_ip.errors,
            fresh_ip.in_flight
        ),
        (1, 10, 20, 0, 0)
    );
    assert_eq!(global.paths.len(), 1);
    assert_eq!(find_path(global, "/new").response_bytes, 20);
    assert_eq!(find_path(global, "/new").errors, 0);
}

#[test]
fn legacy_disabled_completions_reconcile_state_and_next_legacy_request_is_attributed_correctly() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    let _ctx1 = metrics.request_admitted(a, &meta("10.0.0.1", "/legacy-one", "GET"));
    let _ctx2 = metrics.request_admitted(a, &meta("10.0.0.2", "/legacy-two", "GET"));
    metrics.target_dispatched(a, 10);
    metrics.target_dispatched(a, 20);
    metrics.tunnel_opened(a);
    let baseline = build(&metrics, 5_000);
    assert_eq!(baseline.global.gauges["requests.inFlight"], 2);
    assert_eq!(baseline.global.gauges["target.inFlight"], 2);
    assert_eq!(baseline.global.gauges["tunnel.active"], 1);

    metrics.set_enabled(false);
    // Legacy completion path while disabled: pops the active stack LIFO, structurally drains gauges,
    // and records no measurement counters/errors.
    metrics.target_outcome(a, &TargetOutcome::failed(0, 1));
    metrics.target_outcome(a, &TargetOutcome::cancelled(200, 1));
    metrics.request_completed(a, 200, 50, Duration::from_millis(2));
    metrics.request_failed(a, Some(502), "target", Duration::from_millis(2));
    metrics.tunnel_closed(a);
    metrics.sse_aborted(a, Duration::from_millis(1));
    metrics.set_enabled(true);

    let after = build(&metrics, 5_010);
    let global = &after.global;
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(global.gauges["tunnel.active"], 0);
    assert_eq!(global.totals["tunnel.closes"], 1);
    for key in TOTALS_KEYS {
        if key == "tunnel.closes" {
            continue;
        }
        assert_eq!(
            global.totals[key], baseline.global.totals[key],
            "legacy disabled completion must not collect total {key}"
        );
    }
    for key in DELTA_KEYS {
        assert_eq!(
            global.deltas[key], 0,
            "legacy disabled completion must not increase delta {key}"
        );
    }
    assert_eq!(global.errors_by_category["target"], 0);
    // Legacy disabled structural recovery also has no actual data delta → same R-105 previous-period
    // reuse as the ctx path (baseline rows are frozen snapshots; gauges above are already 0).
    assert_eq!(
        global.ips, baseline.global.ips,
        "legacy disabled structural-only period must reuse the previous non-empty Top IP rows"
    );
    assert_eq!(
        global.paths, baseline.global.paths,
        "legacy disabled structural-only period must reuse the previous non-empty Top path rows"
    );
    assert!(global.ips_from_previous_period);
    assert!(global.paths_from_previous_period);

    // New legacy sequential request after re-enable: active stack must be empty so attribution is clean.
    let _ctx3 = metrics.request_admitted(a, &meta("10.0.0.9", "/fresh", "GET"));
    metrics.request_body_read(a, 7);
    metrics.target_dispatched(a, 7);
    metrics.target_outcome(a, &TargetOutcome::completed(200, 9, 1));
    metrics.request_completed(a, 200, 9, Duration::from_millis(2));
    let third = build(&metrics, 5_020);
    let global = &third.global;
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(
        global.totals["http.requests"],
        baseline.global.totals["http.requests"] + 1
    );
    assert_eq!(
        global.totals["requests.completed"],
        baseline.global.totals["requests.completed"] + 1
    );
    assert_eq!(global.totals["http.requestBytes"], 7);
    assert_eq!(global.totals["http.responseBytes"], 9);
    assert_eq!(
        global.ips.len(),
        1,
        "only the fresh legacy request row is present: {:?}",
        global.ips
    );
    let fresh_ip = find_ip(global, "10.0.0.9");
    assert_eq!(
        (
            fresh_ip.requests,
            fresh_ip.request_bytes,
            fresh_ip.response_bytes,
            fresh_ip.errors,
            fresh_ip.in_flight
        ),
        (1, 7, 9, 0, 0)
    );
    assert_eq!(global.paths.len(), 1);
    assert_eq!(find_path(global, "/fresh").request_bytes, 7);
    assert_eq!(find_path(global, "/fresh").response_bytes, 9);
}

#[test]
fn untracked_ctx_from_disabled_admission_is_noop_even_after_re_enable() {
    let metrics = Metrics::disabled();
    let a = id(1);
    let ctx = metrics.request_admitted(a, &meta("10.0.0.1", "/off", "GET"));
    assert!(!ctx.is_tracked());
    assert_eq!(ctx.instance_id(), a);
    metrics.set_enabled(true);
    metrics.request_body_read_ctx(&ctx, 10);
    metrics.target_outcome_ctx(&ctx, &TargetOutcome::failed(0, 1));
    metrics.request_failed_ctx(&ctx, Some(502), "target", Duration::from_millis(1));
    metrics.request_completed_ctx(&ctx, 200, 5, Duration::from_millis(1));
    metrics.sse_event_ctx(&ctx, 5);
    metrics.sse_completed_ctx(&ctx, Duration::from_millis(1));
    metrics.sse_aborted_ctx(&ctx, Duration::from_millis(1));
    let set = build(&metrics, 6_000);
    for key in TOTALS_KEYS {
        assert_eq!(
            set.global.totals[key], 0,
            "untracked ctx must not contribute total {key}"
        );
    }
    for key in DELTA_KEYS {
        assert_eq!(
            set.global.deltas[key], 0,
            "untracked ctx must not contribute delta {key}"
        );
    }
    assert!(set.global.ips.is_empty());
    assert!(set.global.paths.is_empty());
    assert!(
        set.per_instance.is_empty(),
        "untracked admissions must not create instance state"
    );
    assert_eq!(set.global.gauges["requests.inFlight"], 0);
    assert_eq!(set.global.gauges["target.inFlight"], 0);

    // A tracked request on the same handle after re-enable is collected normally.
    let ctx_new = metrics.request_admitted(a, &meta("10.0.0.2", "/on", "GET"));
    assert!(ctx_new.is_tracked());
    metrics.request_body_read_ctx(&ctx_new, 3);
    metrics.target_dispatched(a, 3);
    metrics.target_outcome_ctx(&ctx_new, &TargetOutcome::completed(200, 4, 1));
    metrics.request_completed_ctx(&ctx_new, 200, 4, Duration::from_millis(2));
    let set = build(&metrics, 6_010);
    assert_eq!(set.global.totals["http.requests"], 1);
    assert_eq!(set.global.totals["requests.completed"], 1);
    assert_eq!(set.global.totals["http.requestBytes"], 3);
    assert_eq!(set.global.totals["http.responseBytes"], 4);
    assert_eq!(set.global.gauges["requests.inFlight"], 0);
    assert_eq!(set.global.ips.len(), 1);
    assert_eq!(find_ip(&set.global, "10.0.0.2").response_bytes, 4);
    assert_eq!(set.global.errors_by_category["target"], 0);
}

#[test]
fn zero_measurement_cross_period_terminals_reuse_previous_non_empty_top_rows() {
    #[derive(Clone, Copy)]
    enum ZeroDeltaTerminal {
        Completed204,
        Head200ZeroBytes,
        NonFaultFailed405,
        SseCompletedZeroBytes,
        SseAbortedZeroBytes,
    }

    for terminal in [
        ZeroDeltaTerminal::Completed204,
        ZeroDeltaTerminal::Head200ZeroBytes,
        ZeroDeltaTerminal::NonFaultFailed405,
        ZeroDeltaTerminal::SseCompletedZeroBytes,
        ZeroDeltaTerminal::SseAbortedZeroBytes,
    ] {
        let label = match terminal {
            ZeroDeltaTerminal::Completed204 => "204 completed zero bytes",
            ZeroDeltaTerminal::Head200ZeroBytes => "HEAD/200 completed zero bytes",
            ZeroDeltaTerminal::NonFaultFailed405 => "non-fault failed(405) zero bytes",
            ZeroDeltaTerminal::SseCompletedZeroBytes => "SSE completed zero bytes/events",
            ZeroDeltaTerminal::SseAbortedZeroBytes => "SSE aborted zero bytes/events",
        };
        let metrics = Metrics::enabled();
        let a = id(1);
        metrics.instance_state(a, InstanceState::Running, 0, "api-a");
        let ctx = metrics.request_admitted(a, &meta("10.0.0.7", "/zero", "GET"));
        let baseline = build(&metrics, 8_000);
        assert_eq!(baseline.global.totals["http.requests"], 1, "{label}");
        assert_eq!(baseline.global.gauges["requests.inFlight"], 1, "{label}");
        let baseline_ip = find_ip(&baseline.global, "10.0.0.7");
        assert_eq!(
            (
                baseline_ip.requests,
                baseline_ip.request_bytes,
                baseline_ip.response_bytes,
                baseline_ip.errors,
                baseline_ip.in_flight
            ),
            (1, 0, 0, 0, 1),
            "{label}: baseline Top row"
        );
        assert_eq!(find_path(&baseline.global, "/zero").requests, 1, "{label}");
        assert!(!baseline.global.ips_from_previous_period, "{label}");
        assert!(!baseline.global.paths_from_previous_period, "{label}");

        // 快照换表后仅发生一次零字节终态：当前周期没有 requests/requestBytes/responseBytes/errors
        // 等实际数据增量（只有结构性的 in_flight 递减）。不得留下全零占位行。
        match terminal {
            ZeroDeltaTerminal::Completed204 => {
                metrics.request_completed_ctx(&ctx, 204, 0, Duration::from_millis(1));
            }
            ZeroDeltaTerminal::Head200ZeroBytes => {
                metrics.request_completed_ctx(&ctx, 200, 0, Duration::from_millis(1));
            }
            ZeroDeltaTerminal::NonFaultFailed405 => {
                metrics.request_failed_ctx(&ctx, Some(405), "method", Duration::from_millis(1));
            }
            ZeroDeltaTerminal::SseCompletedZeroBytes => {
                metrics.sse_started(a, 200);
                metrics.sse_completed_ctx(&ctx, Duration::from_millis(1));
            }
            ZeroDeltaTerminal::SseAbortedZeroBytes => {
                metrics.sse_started(a, 200);
                metrics.sse_aborted_ctx(&ctx, Duration::from_millis(1));
            }
        }

        let second = build(&metrics, 8_010);
        let global = &second.global;
        assert!(
            global.ips_from_previous_period,
            "{label}: zero-delta period must reuse previous Top IP rows"
        );
        assert!(
            global.paths_from_previous_period,
            "{label}: zero-delta period must reuse previous Top path rows"
        );
        assert_eq!(
            global.ips, baseline.global.ips,
            "{label}: reused Top IP rows must equal the previous non-empty snapshot"
        );
        assert_eq!(
            global.paths, baseline.global.paths,
            "{label}: reused Top path rows must equal the previous non-empty snapshot"
        );
        assert_eq!(global.ips[0].requests, 1, "{label}");
        assert_eq!(
            global.ips[0].in_flight, 1,
            "{label}: reused baseline row is a frozen historical snapshot"
        );
        assert_eq!(
            global.gauges["requests.inFlight"], 0,
            "{label}: live gauge still reflects completion"
        );
        let per = &second.per_instance[&a];
        assert_eq!(per.ips, baseline.per_instance[&a].ips, "{label}");
        assert_eq!(per.paths, baseline.per_instance[&a].paths, "{label}");
        assert!(per.ips_from_previous_period, "{label}");
        assert!(per.paths_from_previous_period, "{label}");
        assert_eq!(per.gauges["requests.inFlight"], 0, "{label}");
        assert_eq!(global.totals["http.requests"], 1, "{label}");
        assert_eq!(global.totals["http.responseBytes"], 0, "{label}");
        assert_eq!(global.totals["errors"], 0, "{label}");
        assert_eq!(global.deltas["http.requests"], 0, "{label}");
        assert_eq!(global.deltas["http.responseBytes"], 0, "{label}");
        assert_eq!(global.deltas["errors"], 0, "{label}");
        match terminal {
            ZeroDeltaTerminal::Completed204 | ZeroDeltaTerminal::Head200ZeroBytes => {
                assert_eq!(global.totals["requests.completed"], 1, "{label}");
                assert_eq!(global.totals["requests.failed"], 0, "{label}");
                assert_eq!(global.deltas["requests.completed"], 1, "{label}");
                assert_eq!(global.deltas["requests.failed"], 0, "{label}");
                assert_eq!(global.status_classes["2xx"], 1, "{label}");
            }
            ZeroDeltaTerminal::NonFaultFailed405 => {
                assert_eq!(global.totals["requests.completed"], 0, "{label}");
                assert_eq!(global.totals["requests.failed"], 1, "{label}");
                assert_eq!(global.deltas["requests.completed"], 0, "{label}");
                assert_eq!(global.deltas["requests.failed"], 1, "{label}");
                assert_eq!(global.status_classes["4xx"], 1, "{label}");
            }
            ZeroDeltaTerminal::SseCompletedZeroBytes => {
                assert_eq!(global.totals["requests.completed"], 1, "{label}");
                assert_eq!(global.totals["requests.failed"], 0, "{label}");
                assert_eq!(global.totals["sse.streams.started"], 1, "{label}");
                assert_eq!(global.totals["sse.streams.completed"], 1, "{label}");
                assert_eq!(global.totals["sse.streams.aborted"], 0, "{label}");
                assert_eq!(global.totals["sse.events"], 0, "{label}");
                assert_eq!(global.deltas["requests.completed"], 1, "{label}");
            }
            ZeroDeltaTerminal::SseAbortedZeroBytes => {
                assert_eq!(global.totals["requests.completed"], 0, "{label}");
                assert_eq!(global.totals["requests.failed"], 1, "{label}");
                assert_eq!(global.totals["sse.streams.started"], 1, "{label}");
                assert_eq!(global.totals["sse.streams.completed"], 0, "{label}");
                assert_eq!(global.totals["sse.streams.aborted"], 1, "{label}");
                assert_eq!(global.totals["sse.events"], 0, "{label}");
                assert_eq!(global.deltas["requests.failed"], 1, "{label}");
            }
        }

        // previous 必须仍是基线非空表，未被零占位覆盖：下一个真正无事件的周期仍沿用同一基线 Top 行。
        let third = build(&metrics, 8_020);
        assert_eq!(
            third.global.ips, baseline.global.ips,
            "{label}: previous non-empty Top IP rows must survive zero-delta periods"
        );
        assert!(third.global.ips_from_previous_period, "{label}");
        assert_eq!(
            third.global.paths, baseline.global.paths,
            "{label}: previous non-empty Top path rows must survive zero-delta periods"
        );
        assert!(third.global.paths_from_previous_period, "{label}");
        for key in DELTA_KEYS {
            assert_eq!(
                third.global.deltas[key], 0,
                "{label}: empty period delta {key}"
            );
        }
    }
}
