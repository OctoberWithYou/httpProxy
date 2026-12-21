//! 指标注册表契约测试：计数口径（R-101…R-106）、分桶/速率（R-102/R-112）、Top IP/路径与沿用
//! （R-105）、快照结构与实例/全局聚合（R-99/R-100）、禁用与峰值语义。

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

fn assert_all_keys(snapshot: &Snapshot) {
    for key in TOTALS_KEYS {
        assert!(snapshot.totals.contains_key(key), "totals missing {key}");
    }
    for key in DELTA_KEYS {
        assert!(snapshot.deltas.contains_key(key), "deltas missing {key}");
    }
    for source in RATE_SOURCES {
        for (label, _) in RATE_WINDOWS {
            assert!(
                snapshot.rates.contains_key(&format!("{source}@{label}")),
                "rates missing {source}@{label}"
            );
        }
    }
    for metric in TREND_METRICS {
        for (label, _) in TREND_WINDOWS {
            assert!(
                snapshot.trends.contains_key(&format!("{metric}@{label}")),
                "trends missing {metric}@{label}"
            );
        }
    }
    for key in METHOD_KEYS {
        assert!(snapshot.methods.contains_key(key), "methods missing {key}");
    }
    for key in STATUS_CLASS_KEYS {
        assert!(
            snapshot.status_classes.contains_key(key),
            "statusClasses missing {key}"
        );
    }
    for category in ERROR_CATEGORIES {
        assert!(
            snapshot.errors_by_category.contains_key(category),
            "errorsByCategory missing {category}"
        );
    }
    for prefix in LATENCY_BUCKET_PREFIXES {
        for label in LATENCY_BUCKET_LABELS
            .iter()
            .copied()
            .chain(std::iter::once("total"))
        {
            assert!(
                snapshot.buckets.contains_key(&format!("{prefix}.{label}")),
                "buckets missing {prefix}.{label}"
            );
        }
    }
    for prefix in SIZE_BUCKET_PREFIXES {
        for label in SIZE_BUCKET_LABELS
            .iter()
            .copied()
            .chain(std::iter::once("total"))
        {
            let key = format!("{prefix}.{label}");
            assert!(snapshot.buckets.contains_key(&key), "buckets missing {key}");
        }
    }
    for kind in FrameKind::ALL {
        assert!(snapshot
            .tunnel
            .packets_out_by_type
            .contains_key(kind.as_str()));
        assert!(snapshot
            .tunnel
            .packets_in_by_type
            .contains_key(kind.as_str()));
    }
    for key in [
        "requests.inFlight",
        "target.inFlight",
        "tunnel.active",
        "connectedClients",
        "latency.server.maxMs",
        "latency.target.maxMs",
        "duration.targetSse.maxMs",
        "duration.sse.maxMs",
    ] {
        assert!(snapshot.gauges.contains_key(key), "gauges missing {key}");
    }
    for key in ["requests.inFlight", "target.inFlight"] {
        assert!(
            snapshot.gauge_peaks.contains_key(key),
            "gaugePeaks missing {key}"
        );
    }
}

#[test]
fn successful_request_updates_contract_counters_and_per_ip_path_rows() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.instance_state(a, InstanceState::Running, 0, "api-a");
    metrics.request_admitted(a, &meta("127.0.0.1", "/ok", "GET"));
    metrics.request_body_read(a, 0);
    metrics.target_dispatched(a, 0);
    metrics.target_outcome(a, &TargetOutcome::completed(200, 10, 11));
    metrics.request_completed(a, 200, 10, Duration::from_millis(12));

    let set = build(&metrics, 1_000);
    let global = &set.global;
    assert_all_keys(global);
    assert!(global.enabled);
    assert_eq!(global.role, "server");
    assert_eq!(global.ts, 1_000);
    assert_eq!(global.interval_seconds, 10);
    assert_eq!(global.totals["http.requests"], 1);
    assert_eq!(global.totals["requests.completed"], 1);
    assert_eq!(global.totals["requests.failed"], 0);
    assert_eq!(global.totals["http.blocked"], 0);
    assert_eq!(global.totals["http.requestBytes"], 0);
    assert_eq!(global.totals["http.responseBytes"], 10);
    assert_eq!(global.totals["target.requests"], 1);
    assert_eq!(global.totals["target.requestBytes"], 0);
    assert_eq!(global.totals["target.responseBytes"], 10);
    assert_eq!(global.totals["target.failures"], 0);
    assert_eq!(global.totals["errors"], 0);
    assert_eq!(global.methods["GET"], 1);
    assert_eq!(global.status_classes["2xx"], 1);
    assert_eq!(global.status_classes["target.2xx"], 1);
    assert_eq!(global.totals["latency.server.count"], 1);
    assert_eq!(global.totals["latency.server.sumMs"], 12);
    assert_eq!(global.totals["latency.target.count"], 1);
    assert_eq!(global.totals["latency.target.sumMs"], 11);
    // 首周期 deltas 等于累计值中受跟踪的 16 项。
    assert_eq!(global.deltas["http.requests"], 1);
    assert_eq!(global.deltas["requests.completed"], 1);
    assert_eq!(global.deltas["target.requests"], 1);
    assert_eq!(global.deltas["target.responseBytes"], 10);
    assert_eq!(global.deltas["target.failures"], 0);
    assert_eq!(global.deltas["errors"], 0);
    // 分桶：12ms → 50ms；响应 10B → 1KB；请求体 0B → 1KB；目标响应 10B → 1KB。
    assert_eq!(global.buckets["latency.server.50ms"], 1);
    assert_eq!(global.buckets["latency.server.10ms"], 0);
    assert_eq!(global.buckets["latency.server.total"], 1);
    assert_eq!(global.buckets["size.request.1KB"], 1);
    assert_eq!(global.buckets["size.request.total"], 1);
    assert_eq!(global.buckets["size.response.1KB"], 1);
    assert_eq!(global.buckets["size.targetResponse.1KB"], 1);
    assert_eq!(global.buckets["latency.target.50ms"], 1);
    // per-IP / per-path（顺序执行精确归属）。
    assert_eq!(global.ips.len(), 1);
    let ip_row = &global.ips[0];
    assert_eq!(ip_row.ip, "127.0.0.1");
    assert_eq!(
        (
            ip_row.requests,
            ip_row.blocked,
            ip_row.request_bytes,
            ip_row.response_bytes,
            ip_row.errors
        ),
        (1, 0, 0, 10, 0)
    );
    assert_eq!(ip_row.in_flight, 0);
    assert_eq!(global.paths.len(), 1);
    let path_row = &global.paths[0];
    assert_eq!(path_row.path, "/ok");
    assert_eq!(
        (
            path_row.requests,
            path_row.request_bytes,
            path_row.response_bytes,
            path_row.errors
        ),
        (1, 0, 10, 0)
    );
    // gauge。
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(global.gauges["tunnel.active"], 0);
    assert_eq!(global.gauges["connectedClients"], 0);
    assert_eq!(global.gauges["latency.server.maxMs"], 12);
    assert_eq!(global.gauges["latency.target.maxMs"], 11);
    assert_eq!(global.gauge_peaks["requests.inFlight"], 1);
    assert_eq!(global.gauge_peaks["target.inFlight"], 1);
    // 实例摘要。
    assert_eq!(global.instances.len(), 1);
    let summary = &global.instances[0];
    assert_eq!(summary.id, a);
    assert_eq!(summary.name, "api-a");
    assert_eq!(summary.state, InstanceState::Running);
    assert_eq!(summary.totals["http.requests"], 1);
    assert_eq!(summary.totals["tunnel.active"], 0);
    assert_eq!(summary.compression_level, 12);
    assert_eq!(summary.window, "512KB");
    assert_eq!(global.tunnel.compression_level, 12);
    assert_eq!(global.tunnel.window, "512KB");
    // 每实例快照独立且仅含该实例摘要。
    let per = &set.per_instance[&a];
    assert_eq!(per.totals["http.requests"], 1);
    assert_eq!(per.instances.len(), 1);
    assert_eq!(per.instances[0].id, a);
    assert_eq!(per.ips.len(), 1);
    assert!(set.system.is_none());
    assert!(global.process.uptime_seconds > 0);
    assert!(global.process.rss_bytes > 0);
    assert!(global.process.threads >= 1);

    // 第二周期无新事件：deltas 归零；ips/paths 沿用上一周期；totals 保持累计值。
    let second = build(&metrics, 1_010);
    assert_eq!(second.global.totals["http.requests"], 1);
    for key in DELTA_KEYS {
        assert_eq!(second.global.deltas[key], 0, "second period delta {key}");
    }
    assert!(second.global.ips_from_previous_period);
    assert!(second.global.paths_from_previous_period);
    assert_eq!(second.global.ips, global.ips);
    assert_eq!(second.global.paths, global.paths);
    assert_eq!(
        second.global.gauge_peaks["requests.inFlight"], 0,
        "peaks reset per period"
    );
    assert_eq!(second.global.gauges["requests.inFlight"], 0);

    // 第三周期有新请求：不与上一周期冲突，deltas 正确。
    metrics.request_admitted(a, &meta("127.0.0.1", "/ok", "GET"));
    metrics.request_failed(a, Some(503), "no_client", Duration::from_millis(3));
    let third = build(&metrics, 1_020);
    assert_eq!(third.global.totals["http.requests"], 2);
    assert_eq!(third.global.deltas["http.requests"], 1);
    assert_eq!(third.global.deltas["requests.failed"], 1);
    assert!(!third.global.ips_from_previous_period);
    let row = &third.global.ips[0];
    assert_eq!((row.requests, row.response_bytes, row.in_flight), (1, 0, 0));
    assert_eq!(third.global.paths[0].requests, 1);
}

#[test]
fn blocked_requests_only_count_blocked_and_per_ip_blocked() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.request_blocked(a, ip("::ffff:127.0.0.1"));
    metrics.request_blocked(a, ip("10.0.0.5"));
    let set = build(&metrics, 2_000);
    let global = &set.global;
    assert_eq!(global.totals["http.blocked"], 2);
    assert_eq!(global.totals["http.requests"], 0);
    assert_eq!(
        global.totals["requests.completed"] + global.totals["requests.failed"],
        0
    );
    for key in METHOD_KEYS {
        assert_eq!(
            global.methods[key], 0,
            "blocked must not count method {key}"
        );
    }
    for key in STATUS_CLASS_KEYS {
        assert_eq!(
            global.status_classes[key], 0,
            "blocked must not count status {key}"
        );
    }
    assert_eq!(global.totals["target.requests"], 0);
    assert_eq!(global.totals["errors"], 0);
    assert_eq!(global.deltas["http.blocked"], 2);
    assert!(global.paths.is_empty());
    assert_eq!(global.ips.len(), 2);
    let mapped_row = global
        .ips
        .iter()
        .find(|row| row.ip == "127.0.0.1")
        .expect("mapped IPv6 normalizes to IPv4");
    assert_eq!((mapped_row.requests, mapped_row.blocked), (0, 1));
    let other = global
        .ips
        .iter()
        .find(|row| row.ip == "10.0.0.5")
        .expect("second IP row");
    assert_eq!((other.requests, other.blocked), (0, 1));
}

#[test]
fn proxy_rejections_fail_requests_without_counting_errors_or_target() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let cases: [(&str, Option<u16>, &str, &str); 5] = [
        ("no_client", Some(503), "no_client", "5xx"),
        ("too_large", Some(413), "body.too_large", "4xx"),
        ("method", Some(405), "method", "4xx"),
        ("limit", Some(503), "limit.concurrent", "5xx"),
        ("downstream", Some(504), "downstream_closed", "5xx"),
    ];
    for (path, status, category, _class) in cases {
        metrics.request_admitted(a, &meta("127.0.0.1", path, "GET"));
        metrics.request_failed(a, status, category, Duration::from_millis(1));
    }
    let set = build(&metrics, 3_000);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 5);
    assert_eq!(global.totals["requests.failed"], 5);
    assert_eq!(global.totals["requests.completed"], 0);
    assert_eq!(global.status_classes["5xx"], 3);
    assert_eq!(global.status_classes["4xx"], 2);
    assert_eq!(global.status_classes["target.5xx"], 0);
    assert_eq!(global.totals["target.requests"], 0);
    assert_eq!(
        global.totals["errors"], 0,
        "proxy rejection categories never increment errors"
    );
    for category in ERROR_CATEGORIES {
        assert_eq!(
            global.errors_by_category[category], 0,
            "category {category}"
        );
    }
    let ip_row = global
        .ips
        .iter()
        .find(|row| row.ip == "127.0.0.1")
        .expect("ip row");
    assert_eq!(
        (ip_row.requests, ip_row.errors, ip_row.in_flight),
        (5, 0, 0)
    );
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.deltas["requests.failed"], 5);
    assert_eq!(global.deltas["errors"], 0);
}

#[test]
fn unknown_methods_are_counted_as_other_and_get_requests() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.request_admitted(a, &meta("127.0.0.1", "/brew", "BREW"));
    metrics.request_failed(a, Some(405), "method", Duration::from_millis(1));
    metrics.request_admitted(a, &meta("127.0.0.1", "/ok", "GET"));
    metrics.request_completed(a, 200, 2, Duration::from_millis(1));
    metrics.request_admitted(a, &meta("127.0.0.1", "/lower", "get"));
    metrics.request_completed(a, 200, 2, Duration::from_millis(1));
    let set = build(&metrics, 3_100);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 3);
    assert_eq!(global.methods["OTHER"], 2);
    assert_eq!(global.methods["GET"], 1);
    assert_eq!(global.methods["POST"], 0);
    assert_eq!(global.methods.len(), 10);
    assert_eq!(global.status_classes["4xx"], 1);
    assert_eq!(global.status_classes["2xx"], 2);
}

#[test]
fn relayed_target_4xx_5xx_counts_as_completed_with_downstream_and_target_status_classes() {
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.request_admitted(a, &meta("127.0.0.1", "/status/503", "GET"));
    metrics.target_dispatched(a, 0);
    metrics.target_outcome(a, &TargetOutcome::completed(503, 5, 8));
    metrics.request_completed(a, 503, 5, Duration::from_millis(9));
    let set = build(&metrics, 4_000);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 1);
    assert_eq!(global.totals["requests.completed"], 1);
    assert_eq!(global.totals["requests.failed"], 0);
    assert_eq!(global.status_classes["5xx"], 1);
    assert_eq!(global.status_classes["target.5xx"], 1);
    assert_eq!(global.status_classes["4xx"], 0);
    assert_eq!(global.totals["target.requests"], 1);
    assert_eq!(global.totals["target.responseBytes"], 5);
    assert_eq!(global.totals["target.failures"], 0);
    assert_eq!(global.totals["errors"], 0);
    assert_eq!(global.totals["http.responseBytes"], 5);
}

#[test]
fn target_failures_count_exactly_one_error_even_with_target_outcome_and_request_failed() {
    // 路径 A：target_outcome(Failed) 先记错，随后 request_failed("target") 不重复计 errors。
    let metrics = Metrics::enabled();
    let a = id(1);
    metrics.request_admitted(a, &meta("127.0.0.1", "/down", "GET"));
    metrics.target_dispatched(a, 20);
    metrics.target_outcome(a, &TargetOutcome::failed(0, 7));
    metrics.request_failed(a, Some(502), "target", Duration::from_millis(9));
    let set = build(&metrics, 4_100);
    let global = &set.global;
    assert_eq!(global.totals["errors"], 1);
    assert_eq!(global.errors_by_category["target"], 1);
    assert_eq!(global.totals["target.failures"], 1);
    assert_eq!(global.totals["target.requests"], 1);
    assert_eq!(global.totals["target.requestBytes"], 20);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["http.requests"], 1);
    assert_eq!(global.status_classes["5xx"], 1);
    assert_eq!(global.status_classes["target.5xx"], 0);
    assert_eq!(global.deltas["errors"], 1);
    assert_eq!(global.deltas["target.failures"], 1);
    let ip_row = &global.ips[0];
    assert_eq!(
        (ip_row.requests, ip_row.errors, ip_row.in_flight),
        (1, 1, 0)
    );
    assert_eq!(global.gauges["target.inFlight"], 0);

    // 路径 B：没有先行的 target_outcome，request_failed("target") 自己计一次错误。
    metrics.request_admitted(a, &meta("127.0.0.1", "/down2", "GET"));
    metrics.request_failed(a, Some(502), "target", Duration::from_millis(4));
    let set = build(&metrics, 4_110);
    assert_eq!(set.global.totals["errors"], 2);
    assert_eq!(set.global.errors_by_category["target"], 2);
    assert_eq!(set.global.deltas["errors"], 1);

    // 路径 C：只有 target_outcome(Failed)，尚未 request_failed：错误已计入，等后续请求结算。
    metrics.target_dispatched(a, 1);
    metrics.target_outcome(a, &TargetOutcome::failed(0, 2));
    let set = build(&metrics, 4_120);
    assert_eq!(set.global.totals["errors"], 3);
    assert_eq!(set.global.totals["target.failures"], 2);
    assert_eq!(
        set.global.totals["requests.failed"], 2,
        "no request_failed yet"
    );
}

#[test]
fn fault_categories_count_errors_and_non_fault_categories_do_not() {
    let metrics = Metrics::enabled();
    let a = id(1);
    for category in ERROR_CATEGORIES {
        metrics.request_admitted(a, &meta("127.0.0.1", "/err", "GET"));
        metrics.request_failed(a, Some(502), category, Duration::from_millis(1));
    }
    let set = build(&metrics, 4_200);
    let global = &set.global;
    assert_eq!(
        global.totals["requests.failed"],
        ERROR_CATEGORIES.len() as i64
    );
    assert_eq!(global.totals["errors"], ERROR_CATEGORIES.len() as i64);
    for category in ERROR_CATEGORIES {
        assert_eq!(
            global.errors_by_category[category], 1,
            "category {category}"
        );
    }
    assert_eq!(global.ips[0].errors, ERROR_CATEGORIES.len() as i64);

    // 通用 error() 与动态类别。
    metrics.error(Some(a), "custom.dynamic");
    metrics.error(Some(a), "custom.dynamic");
    let set = build(&metrics, 4_210);
    assert_eq!(set.global.errors_by_category["custom.dynamic"], 2);
    assert_eq!(
        set.global.totals["errors"],
        ERROR_CATEGORIES.len() as i64 + 2
    );
    assert_eq!(set.global.deltas["errors"], 2);
}

#[test]
fn system_errors_only_appear_in_global_snapshot_and_use_system_instance_rows() {
    let metrics = Metrics::enabled();
    metrics.error(None, "server.fatal");
    metrics.error(None, "storage.other");
    let set = build(&metrics, 5_000);
    assert_eq!(set.global.totals["errors"], 2);
    assert_eq!(set.global.errors_by_category["server.fatal"], 1);
    assert_eq!(set.global.errors_by_category["storage.other"], 1);
    assert!(set.global.instances.is_empty());
    assert!(set.per_instance.is_empty());
    let system = set.system.as_ref().expect("system snapshot captured");
    assert_eq!(system.totals["errors"], 2);
    assert_eq!(system.errors_by_category["server.fatal"], 1);
    assert!(system.instances.is_empty());
    assert_eq!(set.global.deltas["errors"], 2);
    let second = build(&metrics, 5_010);
    assert_eq!(second.global.totals["errors"], 2);
    assert_eq!(second.global.deltas["errors"], 0);
}

#[test]
fn sse_streams_count_events_bytes_durations_and_aborts_without_server_latency() {
    let metrics = Metrics::enabled();
    let a = id(1);
    // 正常 SSE：3 个事件 × 10B，下游耗时 55ms，目标侧 50ms。
    metrics.request_admitted(a, &meta("127.0.0.1", "/sse", "GET"));
    metrics.target_dispatched(a, 10);
    metrics.target_outcome(a, &TargetOutcome::sse_completed(200, 30, 3, 30, 50));
    metrics.sse_started(a, 200);
    for _ in 0..3 {
        metrics.sse_event(a, 10);
    }
    metrics.sse_completed(a, Duration::from_millis(55));
    let set = build(&metrics, 6_000);
    let global = &set.global;
    assert_eq!(global.totals["http.requests"], 1);
    assert_eq!(global.totals["requests.completed"], 1);
    assert_eq!(global.totals["requests.failed"], 0);
    assert_eq!(global.totals["http.responseBytes"], 30);
    assert_eq!(global.totals["sse.events"], 3);
    assert_eq!(global.totals["sse.bytes"], 30);
    assert_eq!(global.totals["sse.streams.started"], 1);
    assert_eq!(global.totals["sse.streams.completed"], 1);
    assert_eq!(global.totals["sse.streams.aborted"], 0);
    assert_eq!(global.status_classes["2xx"], 1);
    assert_eq!(global.totals["target.sseEvents"], 3);
    assert_eq!(global.totals["target.sseBytes"], 30);
    assert_eq!(global.totals["target.responseBytes"], 30);
    assert_eq!(global.totals["duration.sse.count"], 1);
    assert_eq!(global.totals["duration.sse.sumMs"], 55);
    assert_eq!(global.totals["duration.targetSse.count"], 1);
    assert_eq!(global.totals["duration.targetSse.sumMs"], 50);
    assert_eq!(global.buckets["duration.sse.100ms"], 1);
    assert_eq!(global.buckets["duration.targetSse.50ms"], 1);
    assert_eq!(
        global.buckets["latency.server.total"], 0,
        "SSE must not record latency.server"
    );
    assert_eq!(global.buckets["latency.target.total"], 0);
    assert_eq!(
        global.buckets["size.response.total"], 0,
        "SSE response bytes are not recorded in size.response"
    );
    assert_eq!(global.gauges["requests.inFlight"], 0);
    assert_eq!(global.gauges["target.inFlight"], 0);
    assert_eq!(global.ips[0].response_bytes, 30);
    assert_eq!(global.paths[0].path, "/sse");
    assert_eq!(global.paths[0].response_bytes, 30);

    // SSE 中止：requests.failed+1、sse.streams.aborted+1、errors 不增加、duration.sse 记录。
    metrics.request_admitted(a, &meta("10.0.0.9", "/sse/abort", "GET"));
    metrics.sse_started(a, 200);
    metrics.sse_event(a, 5);
    metrics.sse_aborted(a, Duration::from_millis(20));
    let set = build(&metrics, 6_010);
    let global = &set.global;
    assert_eq!(global.totals["sse.streams.started"], 2);
    assert_eq!(global.totals["sse.streams.aborted"], 1);
    assert_eq!(global.totals["sse.streams.completed"], 1);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["requests.completed"], 1);
    assert_eq!(global.totals["errors"], 0);
    assert_eq!(global.totals["http.responseBytes"], 35);
    assert_eq!(global.totals["sse.events"], 4);
    assert_eq!(global.totals["duration.sse.count"], 2);
    assert_eq!(global.totals["duration.sse.sumMs"], 75);
    assert_eq!(global.buckets["latency.server.total"], 0);
    assert_eq!(global.deltas["sse.events"], 1);
}

#[test]
fn tunnel_frame_wire_and_target_counters_follow_contract() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let b = id(2);
    metrics.instance_state(a, InstanceState::Running, 2, "api-a");
    metrics.instance_state(b, InstanceState::Running, 1, "api-b");
    metrics.set_instance_compression_level(a, 22);
    metrics.set_instance_compression_level(b, 16);
    metrics.tunnel_opened(a);
    metrics.tunnel_frame_out(a, FrameKind::Request, 100);
    metrics.tunnel_frame_in(a, FrameKind::Response, 250);
    metrics.tunnel_frame_out(a, FrameKind::Heartbeat, 0);
    metrics.tunnel_frame_in(a, FrameKind::Heartbeat, 0);
    metrics.tunnel_frame_in(a, FrameKind::SseChunk, 10);
    metrics.tunnel_wire_out(a, 90);
    metrics.tunnel_wire_in(a, 80);
    metrics.target_dispatched(a, 100);
    metrics.target_outcome(a, &TargetOutcome::completed(200, 250, 33));

    let set = build(&metrics, 7_000);
    let global = &set.global;
    assert_eq!(global.totals["tunnel.opens"], 1);
    assert_eq!(global.totals["tunnel.closes"], 0);
    assert_eq!(global.totals["tunnel.packetsOut"], 2);
    assert_eq!(global.totals["tunnel.packetsIn"], 3);
    assert_eq!(global.totals["tunnel.payloadOut"], 100);
    assert_eq!(global.totals["tunnel.payloadIn"], 260);
    assert_eq!(global.totals["tunnel.bytesOut"], 90);
    assert_eq!(global.totals["tunnel.bytesIn"], 80);
    assert_eq!(global.totals["tunnel.heartbeatsOut"], 1);
    assert_eq!(global.totals["tunnel.heartbeatsIn"], 1);
    assert_eq!(global.deltas["tunnel.packetsOut"], 2);
    assert_eq!(global.deltas["tunnel.packetsIn"], 3);
    assert_eq!(global.deltas["tunnel.bytesOut"], 90);
    assert_eq!(global.deltas["tunnel.bytesIn"], 80);
    assert_eq!(global.tunnel.packets_out_by_type["REQUEST"], 1);
    assert_eq!(global.tunnel.packets_out_by_type["HEARTBEAT"], 1);
    assert_eq!(global.tunnel.packets_out_by_type["RESPONSE"], 0);
    assert_eq!(global.tunnel.packets_in_by_type["RESPONSE"], 1);
    assert_eq!(global.tunnel.packets_in_by_type["HEARTBEAT"], 1);
    assert_eq!(global.tunnel.packets_in_by_type["SSE_CHUNK"], 1);
    assert_eq!(global.tunnel.packets_in_by_type.len(), 9);
    assert_eq!(global.gauges["tunnel.active"], 1);
    assert_eq!(global.gauges["connectedClients"], 3);
    // 全局压缩级别取最新登记实例（b: 16 → 2MB）；每实例摘要与快照保持各自值。
    assert_eq!(global.tunnel.compression_level, 16);
    assert_eq!(global.tunnel.window, "2MB");
    let summary_a = global
        .instances
        .iter()
        .find(|item| item.id == a)
        .expect("summary a");
    let summary_b = global
        .instances
        .iter()
        .find(|item| item.id == b)
        .expect("summary b");
    assert_eq!(
        (summary_a.compression_level, summary_a.window.as_str()),
        (22, "4MB")
    );
    assert_eq!(
        (summary_b.compression_level, summary_b.window.as_str()),
        (16, "2MB")
    );
    assert_eq!(summary_b.totals["tunnel.active"], 0);
    assert_eq!(set.per_instance[&b].tunnel.compression_level, 16);
    assert_eq!(set.per_instance[&a].tunnel.window, "4MB");
    assert_eq!(set.per_instance[&a].gauges["connectedClients"], 2);

    metrics.tunnel_closed(a);
    metrics.target_outcome(a, &TargetOutcome::cancelled(200, 5));
    let set = build(&metrics, 7_010);
    assert_eq!(set.global.totals["tunnel.closes"], 1);
    assert_eq!(set.global.gauges["tunnel.active"], 0);
    assert_eq!(set.global.deltas["tunnel.packetsOut"], 0);
    // cancelled 不计失败/错误；target.inFlight 归零。
    assert_eq!(set.global.totals["target.failures"], 0);
    assert_eq!(set.global.totals["errors"], 0);
    assert_eq!(set.global.gauges["target.inFlight"], 0);
    // 取消后 target 侧不再有未结算请求。
    assert_eq!(set.global.totals["tunnel.heartbeatsOut"], 1);
}

#[test]
fn bucket_boundaries_and_maxima_are_recorded_per_prefix() {
    let metrics = Metrics::enabled();
    let a = id(1);
    // 10ms 落 10ms 桶；1024B 落 1KB 桶；5001ms 落 >5s 桶。
    metrics.request_admitted(a, &meta("127.0.0.1", "/one", "POST"));
    metrics.request_body_read(a, 1024);
    metrics.request_completed(a, 200, 1024, Duration::from_millis(10));
    // 100B 请求体落 1KB；1MB 响应落 1MB 桶；11ms 落 50ms 桶；目标 5001ms 落 >5s。
    metrics.request_admitted(a, &meta("127.0.0.1", "/two", "POST"));
    metrics.request_body_read(a, 100);
    metrics.target_dispatched(a, 0);
    metrics.target_outcome(a, &TargetOutcome::completed(200, 1_048_576, 5_001));
    metrics.request_completed(a, 200, 1_048_576, Duration::from_millis(11));
    let set = build(&metrics, 8_000);
    let global = &set.global;
    assert_eq!(global.buckets["latency.server.10ms"], 1);
    assert_eq!(global.buckets["latency.server.50ms"], 1);
    assert_eq!(global.buckets["latency.server.>5s"], 0);
    assert_eq!(global.buckets["latency.server.total"], 2);
    assert_eq!(global.totals["latency.server.count"], 2);
    assert_eq!(global.totals["latency.server.sumMs"], 21);
    assert_eq!(global.gauges["latency.server.maxMs"], 11);
    assert_eq!(global.buckets["size.request.1KB"], 2);
    assert_eq!(global.buckets["size.request.10KB"], 0);
    assert_eq!(global.buckets["size.request.total"], 2);
    assert_eq!(global.buckets["size.response.1KB"], 1);
    assert_eq!(global.buckets["size.response.1MB"], 1);
    assert_eq!(global.buckets["size.response.>1MB"], 0);
    assert_eq!(global.buckets["size.response.total"], 2);
    assert_eq!(global.buckets["size.targetResponse.1MB"], 1);
    assert_eq!(global.buckets["latency.target.>5s"], 1);
    assert_eq!(global.gauges["latency.target.maxMs"], 5_001);
    assert_eq!(global.totals["latency.target.sumMs"], 5_001);

    // 1MB + 1 落 >1MB；5000ms 整落 5s 桶；>5s 仅用于 5001+。
    metrics.request_admitted(a, &meta("127.0.0.1", "/three", "POST"));
    metrics.request_body_read(a, 1_048_577);
    metrics.request_completed(a, 200, 2_048, Duration::from_millis(5_000));
    let set = build(&metrics, 8_010);
    assert_eq!(set.global.buckets["size.request.>1MB"], 1);
    assert_eq!(set.global.buckets["size.response.10KB"], 1);
    assert_eq!(set.global.buckets["latency.server.5s"], 1);
    assert!(
        !set.global.deltas.contains_key("size.request.total"),
        "buckets are cumulative, not deltas"
    );
}

#[test]
fn overflow_limits_cap_memory_keys_and_append_overflow_row_last() {
    let metrics = Metrics::enabled();
    metrics.configure_limits(1, 1, 10, 10);
    let a = id(1);
    for (address, path) in [
        ("10.0.0.1", "/one"),
        ("10.0.0.2", "/two"),
        ("10.0.0.3", "/three"),
    ] {
        metrics.request_admitted(a, &meta(address, path, "GET"));
        metrics.request_completed(a, 200, 1, Duration::from_millis(1));
    }
    let set = build(&metrics, 9_000);
    let global = &set.global;
    assert_eq!(global.ips.len(), 2, "one ordinary + overflow");
    assert_eq!(global.ips[0].ip, "10.0.0.1");
    assert_eq!(global.ips[0].requests, 1);
    assert_eq!(global.ips[0].response_bytes, 1);
    let overflow = global.ips.last().expect("overflow row last");
    assert_eq!(overflow.ip, "__overflow__");
    assert_eq!(overflow.requests, 2);
    assert_eq!(overflow.response_bytes, 2);
    assert_eq!(overflow.in_flight, 0);
    assert_eq!(global.paths.len(), 2);
    assert_eq!(global.paths[0].path, "/one");
    let path_overflow = global.paths.last().expect("path overflow row last");
    assert_eq!(path_overflow.path, "__overflow__");
    assert_eq!(path_overflow.requests, 2);
    assert_eq!(global.totals["http.requests"], 3);

    // blocked 也遵守 IP 基数上限。
    metrics.request_blocked(a, ip("10.0.0.2"));
    metrics.request_blocked(a, ip("10.0.0.3"));
    let set = build(&metrics, 9_010);
    let overflow = set.global.ips.last().expect("overflow row");
    assert_eq!(overflow.ip, "__overflow__");
    assert_eq!(overflow.blocked, 1);
    let ordinary = set
        .global
        .ips
        .iter()
        .find(|row| row.ip == "10.0.0.2")
        .expect("first blocked IP becomes the ordinary row");
    assert_eq!(ordinary.blocked, 1);
    assert_eq!(set.global.totals["http.blocked"], 2);
}

#[test]
fn store_top_limits_truncate_rows_without_creating_overflow_rows() {
    let metrics = Metrics::enabled();
    metrics.configure_limits(10, 10, 1, 1);
    let a = id(1);
    // IP1 /p1 两次请求（最高），IP2 /p2 一次。
    metrics.request_admitted(a, &meta("10.0.0.1", "/p1", "GET"));
    metrics.request_completed(a, 200, 1, Duration::from_millis(1));
    metrics.request_admitted(a, &meta("10.0.0.1", "/p1", "GET"));
    metrics.request_completed(a, 200, 1, Duration::from_millis(1));
    metrics.request_admitted(a, &meta("10.0.0.2", "/p2", "GET"));
    metrics.request_completed(a, 200, 1, Duration::from_millis(1));
    let set = build(&metrics, 9_100);
    assert_eq!(
        set.global.ips.len(),
        1,
        "only top 1 ordinary row; no memory overflow"
    );
    assert_eq!(set.global.ips[0].ip, "10.0.0.1");
    assert_eq!(set.global.ips[0].requests, 2);
    assert_eq!(set.global.paths.len(), 1);
    assert_eq!(set.global.paths[0].path, "/p1");
    assert_eq!(set.global.paths[0].requests, 2);
    assert_eq!(set.global.totals["http.requests"], 3);
}

#[test]
fn empty_period_reuses_previous_non_empty_rows_and_new_period_replaces_them() {
    let metrics = Metrics::enabled();
    let a = id(1);
    // 首周期无任何请求：空数组、fromPrevious=false。
    let empty = build(&metrics, 10_000);
    assert!(empty.global.ips.is_empty());
    assert!(empty.global.paths.is_empty());
    assert!(!empty.global.ips_from_previous_period);
    assert!(!empty.global.paths_from_previous_period);

    metrics.request_admitted(a, &meta("10.0.0.7", "/alpha", "GET"));
    metrics.request_completed(a, 200, 4, Duration::from_millis(1));
    let first = build(&metrics, 10_010);
    assert_eq!(first.global.ips.len(), 1);
    assert_eq!(first.global.paths.len(), 1);
    assert!(!first.global.ips_from_previous_period);
    assert!(!first.global.paths_from_previous_period);
    assert!(!first.per_instance[&a].ips_from_previous_period);

    // 第二周期无请求：沿用第一周期非空行且置 true；每实例快照同样沿用。
    let second = build(&metrics, 10_020);
    assert!(second.global.ips_from_previous_period);
    assert!(second.global.paths_from_previous_period);
    assert_eq!(second.global.ips, first.global.ips);
    assert_eq!(second.global.paths, first.global.paths);
    assert!(second.per_instance[&a].ips_from_previous_period);
    assert_eq!(second.per_instance[&a].ips, first.global.ips);

    // 第三周期有新请求：不再沿用，仅含新周期数据。
    metrics.request_admitted(a, &meta("10.0.0.8", "/beta", "GET"));
    metrics.request_completed(a, 200, 4, Duration::from_millis(1));
    let third = build(&metrics, 10_030);
    assert!(!third.global.ips_from_previous_period);
    assert!(!third.global.paths_from_previous_period);
    assert_eq!(third.global.ips.len(), 1);
    assert_eq!(third.global.ips[0].ip, "10.0.0.8");
    assert_eq!(third.global.ips[0].requests, 1);
    assert_eq!(third.global.paths.len(), 1);
    assert_eq!(third.global.paths[0].path, "/beta");
}

#[test]
fn gauge_peaks_are_read_without_clearing_and_reset_on_each_period() {
    let metrics = Metrics::enabled();
    let a = id(1);
    let b = id(2);
    metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
    metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
    metrics.target_dispatched(a, 0);
    metrics.target_dispatched(a, 0);
    metrics.request_admitted(b, &meta("127.0.0.1", "/b", "GET"));
    metrics.request_admitted(b, &meta("127.0.0.1", "/b", "GET"));
    metrics.request_admitted(b, &meta("127.0.0.1", "/b", "GET"));
    let set = build(&metrics, 11_000);
    // 读取快照不清零：全局 gaugePeaks 跟踪跨实例合计在途的周期峰值（2+3=5）；每实例各自为 2 / 3。
    assert_eq!(set.global.gauges["requests.inFlight"], 5);
    assert_eq!(set.global.gauge_peaks["requests.inFlight"], 5);
    assert_eq!(set.global.gauge_peaks["target.inFlight"], 2);
    assert_eq!(set.per_instance[&a].gauge_peaks["requests.inFlight"], 2);
    assert_eq!(set.per_instance[&b].gauge_peaks["requests.inFlight"], 3);
    assert_eq!(
        set.global.gauges["requests.inFlight"], 5,
        "gaugePeaks read must not modify gauges"
    );
    assert_eq!(
        set.global.gauge_peaks["requests.inFlight"], 5,
        "reading the same snapshot does not clear peaks"
    );

    // 下一周期：仍在途的计数不产生新峰值（无新增在途），peaks 归零；gauges 仍为 5。
    let second = build(&metrics, 11_010);
    assert_eq!(second.global.gauges["requests.inFlight"], 5);
    assert_eq!(second.global.gauge_peaks["requests.inFlight"], 0);
    assert_eq!(second.global.gauge_peaks["target.inFlight"], 0);

    // 在途从 5 升到 6：新峰值 6。
    metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
    let third = build(&metrics, 11_020);
    assert_eq!(third.global.gauges["requests.inFlight"], 6);
    assert_eq!(third.global.gauge_peaks["requests.inFlight"], 6);
}

#[test]
fn global_snapshot_aggregates_instances_and_instance_filter_selects_single() {
    let metrics = Metrics::enabled();
    let a = id(10);
    let b = id(20);
    metrics.instance_state(a, InstanceState::Running, 2, "api-a");
    metrics.instance_state(b, InstanceState::Stopped, 0, "api-b");
    for _ in 0..2 {
        metrics.request_admitted(a, &meta("127.0.0.1", "/a", "GET"));
        metrics.request_completed(a, 200, 3, Duration::from_millis(2));
    }
    metrics.request_admitted(b, &meta("10.0.0.8", "/b", "POST"));
    metrics.request_failed(b, Some(503), "no_client", Duration::from_millis(1));

    let set = build(&metrics, 12_000);
    let global = &set.global;
    assert_eq!(
        global.totals["http.requests"], 3,
        "global sums both instances"
    );
    assert_eq!(global.totals["requests.completed"], 2);
    assert_eq!(global.totals["requests.failed"], 1);
    assert_eq!(global.totals["http.responseBytes"], 6);
    assert_eq!(global.methods["GET"], 2);
    assert_eq!(global.methods["POST"], 1);
    assert_eq!(global.status_classes["2xx"], 2);
    assert_eq!(global.status_classes["5xx"], 1);
    assert_eq!(global.gauges["connectedClients"], 2);
    assert_eq!(global.instances.len(), 2);
    assert_eq!(global.instances[0].id, a);
    assert_eq!(global.instances[1].id, b);
    assert_eq!(global.instances[0].totals["http.requests"], 2);
    assert_eq!(global.instances[1].totals["http.requests"], 1);
    assert_eq!(global.instances[1].totals["requests.failed"], 1);
    assert_eq!(global.instances[0].state, InstanceState::Running);
    assert_eq!(global.instances[1].state, InstanceState::Stopped);
    assert_eq!(global.instances[0].connected_clients, 2);
    // 全局 Top IP/path 合并两实例。
    assert_eq!(global.ips.len(), 2);
    assert_eq!(global.ips[0].ip, "127.0.0.1");
    assert_eq!(global.ips[0].requests, 2);
    assert_eq!(global.paths.len(), 2);
    assert_eq!(global.paths[0].path, "/a");

    // 每实例快照独立（不带另一实例的数据）。
    let per_a = &set.per_instance[&a];
    assert_eq!(per_a.totals["http.requests"], 2);
    assert_eq!(per_a.methods["POST"], 0);
    assert_eq!(per_a.instances.len(), 1);
    assert_eq!(per_a.instances[0].id, a);
    assert_eq!(per_a.ips.len(), 1);
    assert_eq!(per_a.ips[0].ip, "127.0.0.1");
    assert_eq!(per_a.gauges["connectedClients"], 2);
    let per_b = &set.per_instance[&b];
    assert_eq!(per_b.totals["http.requests"], 1);
    assert_eq!(per_b.totals["requests.failed"], 1);
    assert_eq!(per_b.status_classes["5xx"], 1);
    assert_eq!(per_b.instances.len(), 1);
    assert_eq!(per_b.instances[0].id, b);

    // API 选择：无 instanceId → 全局；有 → 该实例；不存在 → None。
    let global_json = set.api_value(None).expect("global api value");
    assert_eq!(global_json["enabled"], true);
    assert_eq!(global_json["role"], "server");
    assert_eq!(global_json["totals"]["http.requests"], 3);
    assert_eq!(global_json["instances"].as_array().map(Vec::len), Some(2));
    let a_json = set.api_value(Some(a)).expect("instance api value");
    assert_eq!(a_json["totals"]["http.requests"], 2);
    assert_eq!(a_json["instances"].as_array().map(Vec::len), Some(1));
    assert!(set.api_value(Some(id(999))).is_none());
    assert!(set.snapshot_for(None).is_some());
    assert!(set.snapshot_for(Some(b)).is_some());

    // 禁用形态：{"enabled":false,"ts":...}，snapshot_for 无快照。
    let mut disabled = set.clone();
    disabled.enabled = false;
    assert_eq!(
        disabled.api_value(None).expect("disabled value"),
        serde_json::json!({"enabled": false, "ts": 12_000})
    );
    assert!(disabled.snapshot_for(None).is_none());
}

#[test]
fn disabled_metrics_ignore_all_events_until_enabled_again() {
    let metrics = Metrics::disabled();
    assert!(!metrics.is_enabled());
    let a = id(1);
    metrics.request_admitted(a, &meta("127.0.0.1", "/off", "GET"));
    metrics.request_body_read(a, 10);
    metrics.target_dispatched(a, 10);
    metrics.target_outcome(a, &TargetOutcome::completed(200, 10, 5));
    metrics.request_completed(a, 200, 10, Duration::from_millis(5));
    metrics.request_blocked(a, ip("127.0.0.1"));
    metrics.sse_started(a, 200);
    metrics.sse_event(a, 10);
    metrics.tunnel_opened(a);
    metrics.tunnel_frame_out(a, FrameKind::Request, 10);
    metrics.tunnel_wire_out(a, 10);
    metrics.error(None, "server.fatal");
    metrics.sample();
    let set = build(&metrics, 13_000);
    for key in TOTALS_KEYS {
        assert_eq!(
            set.global.totals[key], 0,
            "disabled metrics must not count {key}"
        );
    }
    assert!(set.global.ips.is_empty());
    assert!(set.global.paths.is_empty());
    assert!(set
        .global
        .instances
        .iter()
        .all(|item| item.totals.values().all(|value| *value == 0)));
    assert!(set.system.is_none());

    // 恢复启用：从零开始累计新事件，不补记禁用期间流量。
    metrics.set_enabled(true);
    assert!(metrics.is_enabled());
    metrics.request_admitted(a, &meta("127.0.0.1", "/on", "GET"));
    metrics.request_completed(a, 200, 7, Duration::from_millis(1));
    let set = build(&metrics, 13_010);
    assert_eq!(set.global.totals["http.requests"], 1);
    assert_eq!(set.global.totals["http.responseBytes"], 7);
    assert_eq!(set.global.totals["errors"], 0);
}

#[test]
fn rate_sampling_produces_averages_and_request_series_old_to_new() {
    let metrics = Metrics::enabled();
    let a = id(1);
    // 第 1 秒：5 个请求。
    for _ in 0..5 {
        metrics.request_admitted(a, &meta("127.0.0.1", "/r", "GET"));
        metrics.request_completed(a, 200, 10, Duration::from_millis(1));
    }
    metrics.sample();
    // 第 2 秒：再 3 个请求 + 2 个 SSE 事件。
    for _ in 0..3 {
        metrics.request_admitted(a, &meta("127.0.0.1", "/r", "GET"));
        metrics.request_completed(a, 200, 10, Duration::from_millis(1));
    }
    metrics.request_admitted(a, &meta("127.0.0.1", "/sse", "GET"));
    metrics.sse_started(a, 200);
    metrics.sse_event(a, 15);
    metrics.sse_event(a, 15);
    metrics.sse_completed(a, Duration::from_millis(2));
    metrics.sample();
    let set = build(&metrics, 14_000);
    let global = &set.global;
    assert_eq!(global.request_series, vec![5, 4]);
    assert_eq!(global.sse_series, vec![0, 2]);
    assert!((global.rates["http.requests@1s"] - 4.0).abs() < 1e-9);
    assert!((global.rates["http.requests@10s"] - 4.5).abs() < 1e-9);
    assert!((global.rates["http.requests@1m"] - 4.5).abs() < 1e-9);
    assert!((global.rates["sse.events@1s"] - 2.0).abs() < 1e-9);
    assert!((global.rates["sse.bytes@1s"] - 30.0).abs() < 1e-9);
    assert!((global.rates["http.responseBytes@1s"] - 60.0).abs() < 1e-9);
    assert!((global.rates["target.requests@1s"] - 0.0).abs() < 1e-9);
    assert_eq!(global.rates.len(), 27);
    let per = &set.per_instance[&a];
    assert_eq!(per.request_series, vec![5, 4]);
    assert_eq!(per.sse_series, vec![0, 2]);
    assert!((per.rates["http.requests@1s"] - 4.0).abs() < 1e-9);
    // 静默若干秒后速率下降，序列保持 ≤60 项。
    for _ in 0..5 {
        metrics.sample();
    }
    let set = build(&metrics, 14_060);
    assert!((set.global.rates["http.requests@1s"] - 0.0).abs() < 1e-9);
    assert!((set.global.rates["http.requests@10s"] - (9.0 / 7.0)).abs() < 1e-9);
    assert_eq!(set.global.request_series.len(), 7);
    assert_eq!(set.global.request_series.last().copied(), Some(0));
    for _ in 0..70 {
        metrics.sample();
    }
    let set = build(&metrics, 15_000);
    assert_eq!(set.global.request_series.len(), 60);
}

#[test]
fn trends_aux_is_formatted_with_all_keys_and_defaults_zero() {
    let metrics = Metrics::enabled();
    let id_a = id(1);
    let mut aux = SnapshotAux::default();
    aux.trends_global.insert("http.requests@1m".to_owned(), 12);
    aux.trends_global.insert("errors@24h".to_owned(), 3);
    aux.trends_by_instance
        .entry(id_a)
        .or_default()
        .insert("http.requests@1m".to_owned(), 7);
    aux.process = ProcessMetrics {
        uptime_seconds: 42,
        cpu_percent: 1.5,
        rss_bytes: 4096,
        threads: 3,
    };
    aux.storage = StorageMetrics {
        queue_size: 0,
        written: 5,
        dropped: 0,
        last_write_ms: 2,
        write_failures: 0,
        db_path: "D:\\data\\metrics\\metrics.db".to_owned(),
    };
    metrics.instance_state(id_a, InstanceState::Running, 0, "api-a");
    let set = metrics.build_snapshots(16_000, 10, &aux);
    let global = &set.global;
    assert_eq!(global.trends.len(), 20);
    assert_eq!(global.trends["http.requests@1m"], 12);
    assert_eq!(global.trends["errors@24h"], 3);
    assert_eq!(global.trends["http.requests@1h"], 0);
    assert_eq!(global.trends["sse.events@10m"], 0);
    assert_eq!(global.uptime_seconds, 42);
    assert_eq!(global.process.cpu_percent, 1.5);
    assert_eq!(global.process.rss_bytes, 4096);
    assert_eq!(global.process.threads, 3);
    assert_eq!(global.storage.written, 5);
    assert_eq!(global.storage.db_path, "D:\\data\\metrics\\metrics.db");
    let per = &set.per_instance[&id_a];
    assert_eq!(per.trends.len(), 20);
    assert_eq!(per.trends["http.requests@1m"], 7);
    assert_eq!(per.trends["errors@24h"], 0);
    assert_eq!(per.process.uptime_seconds, 42);
}

#[test]
fn instance_ids_follow_registration_order_and_include_metrics_only_instances() {
    let metrics = Metrics::enabled();
    let first = id(3);
    let second = id(1);
    metrics.instance_state(first, InstanceState::Running, 0, "first");
    metrics.instance_state(second, InstanceState::Stopped, 0, "second");
    let third = id(2);
    metrics.request_admitted(third, &meta("127.0.0.1", "/x", "GET"));
    let ids = metrics.instance_ids();
    assert_eq!(ids, vec![first, second, third]);
    metrics.set_instance_compression_level(id(4), 20);
    assert_eq!(metrics.instance_compression_level(id(4)), Some(20));
    assert_eq!(metrics.instance_compression_level(id(99)), None);
    let set = build(&metrics, 17_000);
    assert_eq!(set.global.instances.len(), 4);
    let summary = set
        .global
        .instances
        .iter()
        .find(|item| item.id == id(4))
        .expect("compression-only info instance");
    assert_eq!(summary.compression_level, 20);
    assert_eq!(summary.window, "4MB");
    assert_eq!(summary.name, "");
    // 全局压缩级别取最新登记者（id(4)，20 → 4MB）。
    assert_eq!(set.global.tunnel.compression_level, 20);
    assert_eq!(set.global.tunnel.window, "4MB");
    assert_eq!(set.per_instance[&id(2)].totals["http.requests"], 1);
}
